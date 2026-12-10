//! Cull-first session: flag / star / reject before Camera Raw develop.
//!
//! State is write-through to a session JSON beside the imported files, plus optional XMP rating
//! fields so Lightroom can read picks later.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Lightroom-style flag.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Flag {
    #[default]
    None,
    Pick,
    Reject,
}

/// One frame in a cull session.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CullItem {
    /// Path relative to the session folder, or absolute when imported in place.
    pub path: String,
    pub flag: Flag,
    /// 0 = unrated, 1–5 stars.
    pub stars: u8,
    /// Optional color label (wedding: ceremony / reception / …).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
}

impl CullItem {
    pub fn new(path: impl Into<String>) -> Self {
        Self { path: path.into(), flag: Flag::None, stars: 0, color: None }
    }
}

/// Import / copy progress for crash-safe card ingest.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ImportState {
    Queued,
    Copying,
    Verified,
    Ready,
    Failed,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImportEntry {
    pub source: String,
    pub dest: String,
    pub state: ImportState,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bytes: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// A shoot session (one card or multi-pick), durable across kills.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CullSession {
    pub id: String,
    pub name: String,
    /// Folder holding copies / working files.
    pub folder: String,
    pub created_at: u64,
    #[serde(default)]
    pub items: Vec<CullItem>,
    #[serde(default)]
    pub import: Vec<ImportEntry>,
    /// Index into `items` for loupe / auto-advance.
    #[serde(default)]
    pub current: usize,
    /// When true, applying a flag/star advances `current`.
    #[serde(default = "default_true")]
    pub auto_advance: bool,
}

fn default_true() -> bool {
    true
}

impl CullSession {
    pub fn new(id: impl Into<String>, name: impl Into<String>, folder: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            folder: folder.into(),
            created_at: now_secs(),
            items: Vec::new(),
            import: Vec::new(),
            current: 0,
            auto_advance: true,
        }
    }

    pub fn manifest_path(folder: &Path) -> PathBuf {
        folder.join("cull-session.json")
    }

    pub fn load(path: &Path) -> Result<Self, String> {
        let bytes = std::fs::read(path).map_err(|e| format!("couldn't read cull session: {e}"))?;
        serde_json::from_slice(&bytes).map_err(|e| format!("cull session JSON: {e}"))
    }

    pub fn save(&self) -> Result<(), String> {
        let folder = Path::new(&self.folder);
        std::fs::create_dir_all(folder).map_err(|e| format!("couldn't create session folder: {e}"))?;
        let path = Self::manifest_path(folder);
        // Unique temp name so parallel tests / rapid saves never race on the same .tmp.
        let tmp = folder.join(format!("cull-session.{}.tmp", now_secs().saturating_mul(1000).wrapping_add(self.current as u64)));
        let bytes = serde_json::to_vec_pretty(self).map_err(|e| format!("cull session encode: {e}"))?;
        std::fs::write(&tmp, &bytes).map_err(|e| format!("couldn't write cull session: {e}"))?;
        match std::fs::rename(&tmp, &path) {
            Ok(()) => Ok(()),
            Err(_) => {
                // Some filesystems can't replace via rename; fall back to write-in-place.
                let result = std::fs::write(&path, &bytes).map_err(|e| format!("couldn't finalize cull session: {e}"));
                let _ = std::fs::remove_file(&tmp);
                result
            }
        }
    }

    pub fn add_ready(&mut self, rel_path: impl Into<String>) {
        let path = rel_path.into();
        if self.items.iter().any(|i| i.path == path) {
            return;
        }
        self.items.push(CullItem::new(path));
    }

    pub fn current_mut(&mut self) -> Option<&mut CullItem> {
        self.items.get_mut(self.current)
    }

    /// Apply flag; auto-advance when enabled. Persists immediately.
    pub fn set_flag(&mut self, flag: Flag) -> Result<(), String> {
        if let Some(item) = self.current_mut() {
            item.flag = flag;
        }
        self.maybe_advance();
        self.save()
    }

    pub fn set_stars(&mut self, stars: u8) -> Result<(), String> {
        let stars = stars.min(5);
        if let Some(item) = self.current_mut() {
            item.stars = stars;
        }
        self.maybe_advance();
        self.save()
    }

    fn maybe_advance(&mut self) {
        if self.auto_advance && !self.items.is_empty() {
            self.current = (self.current + 1) % self.items.len();
        }
    }

    pub fn picks(&self) -> impl Iterator<Item = &CullItem> {
        self.items.iter().filter(|i| i.flag == Flag::Pick)
    }

    pub fn rejects(&self) -> impl Iterator<Item = &CullItem> {
        self.items.iter().filter(|i| i.flag == Flag::Reject)
    }

    /// Incomplete import rows to resume after a kill.
    pub fn pending_imports(&self) -> impl Iterator<Item = &ImportEntry> {
        self.import.iter().filter(|e| !matches!(e.state, ImportState::Ready | ImportState::Failed))
    }

    /// Mark a dest verified and ready, then add to cull items.
    pub fn finish_import(&mut self, dest: &str, bytes: u64) -> Result<(), String> {
        if let Some(e) = self.import.iter_mut().find(|e| e.dest == dest) {
            e.state = ImportState::Ready;
            e.bytes = Some(bytes);
            e.error = None;
        }
        let rel = Path::new(dest)
            .strip_prefix(&self.folder)
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_else(|_| dest.to_string());
        self.add_ready(rel);
        self.save()
    }

    pub fn fail_import(&mut self, dest: &str, error: impl Into<String>) -> Result<(), String> {
        if let Some(e) = self.import.iter_mut().find(|e| e.dest == dest) {
            e.state = ImportState::Failed;
            e.error = Some(error.into());
        }
        self.save()
    }
}

fn now_secs() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// Scan Application Support / Documents for session manifests left mid-import.
pub fn find_resumable_sessions(root: &Path) -> Vec<CullSession> {
    let Ok(entries) = std::fs::read_dir(root) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for ent in entries.flatten() {
        let path = ent.path();
        if !path.is_dir() {
            continue;
        }
        let man = CullSession::manifest_path(&path);
        if let Ok(session) = CullSession::load(&man) {
            if session.pending_imports().next().is_some() || !session.items.is_empty() {
                out.push(session);
            }
        }
    }
    out
}

/// Batch-rename picks: `{stem}_{nnn}{ext}` in order. Requires Batch Rename unlock at the call site.
pub fn batch_rename_sequence(session: &mut CullSession, stem: &str, start: u32) -> Result<BTreeMap<String, String>, String> {
    let stem = stem.trim();
    if stem.is_empty() || stem.contains(['/', '\\', ':']) {
        return Err("rename stem can't be empty or contain path separators".into());
    }
    let folder = Path::new(&session.folder);
    let mut map = BTreeMap::new();
    let mut n = start;
    let picks: Vec<usize> = session.items.iter().enumerate().filter(|(_, i)| i.flag == Flag::Pick).map(|(i, _)| i).collect();
    for idx in picks {
        let old_rel = session.items[idx].path.clone();
        let old_path = if Path::new(&old_rel).is_absolute() {
            PathBuf::from(&old_rel)
        } else {
            folder.join(&old_rel)
        };
        let ext = old_path.extension().and_then(|e| e.to_str()).unwrap_or("").to_string();
        let new_name = if ext.is_empty() {
            format!("{stem}_{n:03}")
        } else {
            format!("{stem}_{n:03}.{ext}")
        };
        let new_path = old_path.parent().unwrap_or(folder).join(&new_name);
        if new_path != old_path {
            std::fs::rename(&old_path, &new_path).map_err(|e| format!("rename {}: {e}", old_path.display()))?;
            // Sidecar beside the raw, if any.
            let old_xmp = old_path.with_extension("xmp");
            if old_xmp.is_file() {
                let new_xmp = new_path.with_extension("xmp");
                let _ = std::fs::rename(old_xmp, new_xmp);
            }
        }
        let new_rel = new_path
            .strip_prefix(folder)
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_else(|_| new_path.to_string_lossy().into_owned());
        map.insert(old_rel.clone(), new_rel.clone());
        session.items[idx].path = new_rel;
        n = n.saturating_add(1);
    }
    session.save()?;
    Ok(map)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_session() -> (PathBuf, CullSession) {
        let dir = std::env::temp_dir().join(format!(
            "cc-cull-{}-{}",
            std::process::id(),
            SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let mut s = CullSession::new("t1", "Card A", dir.to_string_lossy());
        s.add_ready("a.CR2");
        s.add_ready("b.CR2");
        s.add_ready("c.CR2");
        s.save().unwrap();
        (dir, s)
    }

    #[test]
    fn flag_and_stars_persist_and_auto_advance() {
        let (dir, mut s) = temp_session();
        assert_eq!(s.current, 0);
        s.set_flag(Flag::Pick).unwrap();
        assert_eq!(s.current, 1);
        s.set_stars(5).unwrap();
        assert_eq!(s.current, 2);
        let loaded = CullSession::load(&CullSession::manifest_path(&dir)).unwrap();
        assert_eq!(loaded.items[0].flag, Flag::Pick);
        assert_eq!(loaded.items[1].stars, 5);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn pending_import_survives_reload() {
        let (dir, mut s) = temp_session();
        s.import.push(ImportEntry {
            source: "/card/x.CR3".into(),
            dest: dir.join("x.CR3").to_string_lossy().into(),
            state: ImportState::Copying,
            bytes: None,
            error: None,
        });
        s.save().unwrap();
        let loaded = CullSession::load(&CullSession::manifest_path(&dir)).unwrap();
        assert_eq!(loaded.pending_imports().count(), 1);
        let dest = loaded.import[0].dest.clone();
        let mut loaded = loaded;
        // Simulate copy finished.
        std::fs::write(&dest, b"raw").unwrap();
        loaded.finish_import(&dest, 3).unwrap();
        assert_eq!(loaded.pending_imports().count(), 0);
        assert!(loaded.items.iter().any(|i| i.path.ends_with("x.CR3")));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn batch_rename_renames_picks_only() {
        let (dir, mut s) = temp_session();
        for name in ["a.CR2", "b.CR2", "c.CR2"] {
            std::fs::write(dir.join(name), b"x").unwrap();
        }
        s.items[0].flag = Flag::Pick;
        s.items[2].flag = Flag::Pick;
        s.save().unwrap();
        let map = batch_rename_sequence(&mut s, "Wedding", 1).unwrap();
        assert_eq!(map.len(), 2);
        assert!(dir.join("Wedding_001.CR2").is_file());
        assert!(dir.join("Wedding_002.CR2").is_file());
        assert!(dir.join("b.CR2").is_file(), "rejects/unflagged stay");
        let _ = std::fs::remove_dir_all(dir);
    }
}
