//! Pictures of recent files for the Home screen. When a file is opened or saved, a small PNG of
//! the document as the canvas shows it is written to the host's thumbnail folder
//! (`Services::thumbnail_dir`) in the background; the Home screen reads it back the next time it
//! lists the file, so reopening work is a tap on the picture rather than a hunt through names.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use crate::PhotocraftApp;

/// Longest side of a stored thumbnail, in pixels: sharp on a 3× phone screen at the Home
/// screen's tile size.
pub const SIDE: u32 = 320;

/// Largest thumbnail file read back; anything bigger isn't one of ours.
const MAX_FILE: u64 = 4 << 20;

/// The Home screen's thumbnail textures, by file path.
#[derive(Default)]
pub struct RecentThumbs {
    /// `None`: no thumbnail on disk (looked for once per change).
    textures: HashMap<String, Option<egui::TextureHandle>>,
    /// Paths whose thumbnail a background write just replaced; their textures reload.
    fresh: Arc<Mutex<Vec<String>>>,
}

/// The thumbnail file for `path` in `dir`: a stable hash of the path (FNV-1a, the same in every
/// build), so the folder never holds names from the user's disk.
pub fn file_for(dir: &Path, path: &str) -> PathBuf {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in path.as_bytes() {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    dir.join(format!("{h:016x}.png"))
}

/// PNG bytes of `image` (straight alpha).
fn encode(image: &egui::ColorImage) -> Result<Vec<u8>, String> {
    let [w, h] = image.size;
    let mut px = Vec::with_capacity(w.saturating_mul(h).saturating_mul(4));
    for c in &image.pixels {
        px.extend_from_slice(&c.to_srgba_unmultiplied());
    }
    let w = u32::try_from(w).map_err(|_| "thumbnail too wide")?;
    let h = u32::try_from(h).map_err(|_| "thumbnail too tall")?;
    let img = photocraft_codecs::Image::from_raw(w, h, photocraft_codecs::ChannelLayout::Rgba, photocraft_codecs::SampleType::U8, px)
        .map_err(|e| e.to_string())?;
    photocraft_codecs::encode(&img, photocraft_codecs::Format::Png, &photocraft_codecs::EncodeOptions::default()).map_err(|e| e.to_string())
}

/// A stored thumbnail as an image, or `None` when it's missing or unreadable.
fn decode(bytes: &[u8]) -> Option<egui::ColorImage> {
    let img = photocraft_codecs::decode_as(photocraft_codecs::Format::Png, bytes).ok()?;
    let (w, h) = (img.width() as usize, img.height() as usize);
    if w == 0 || h == 0 || w > 4 * SIDE as usize || h > 4 * SIDE as usize {
        return None;
    }
    let rgba = img.to_rgba8();
    (rgba.len() == w * h * 4).then(|| egui::ColorImage::from_rgba_unmultiplied([w, h], &rgba))
}

/// Writes `png` to `file` through a temporary name, so a half-written thumbnail is never read.
#[cfg(not(target_arch = "wasm32"))]
fn write_atomic(file: &Path, png: &[u8]) -> std::io::Result<()> {
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = file.with_extension("png.part");
    std::fs::write(&tmp, png)?;
    std::fs::rename(&tmp, file)
}

impl PhotocraftApp {
    /// Records how the document at `path` looks (the open document with that path, else the
    /// active one) as its Home screen thumbnail. The render and the write run in the background.
    pub(crate) fn remember_thumbnail(&mut self, path: &str) {
        let Some(dir) = self.services.thumbnail_dir.clone() else { return };
        let docs = self.session.documents();
        let Some(st) = docs.iter().find(|st| st.path.as_deref() == Some(path)).or_else(|| self.session.active()) else { return };
        let doc = st.doc.clone();
        let (display, _) = crate::canvas::canvas_display(self, &doc, None);
        let file = file_for(&dir, path);
        let fresh = self.recent_thumbs.fresh.clone();
        let path = path.to_string();
        self.recent_thumbs.textures.remove(&path);
        let job = move || {
            let image = crate::canvas::display_image(display.as_deref(), &photocraft_compose::thumbnail_buffer(&doc, SIDE));
            match encode(&image) {
                Ok(png) => {
                    #[cfg(not(target_arch = "wasm32"))]
                    if let Err(e) = write_atomic(&file, &png) {
                        log::warn!("recent thumbnail {}: {e}", file.display());
                        return;
                    }
                    #[cfg(target_arch = "wasm32")]
                    let _ = (&file, png);
                    fresh.lock().unwrap_or_else(PoisonError::into_inner).push(path);
                }
                Err(e) => log::warn!("recent thumbnail: {e}"),
            }
        };
        #[cfg(not(target_arch = "wasm32"))]
        {
            let _ = std::thread::Builder::new().name("recent-thumbnail".into()).spawn(job);
        }
        #[cfg(target_arch = "wasm32")]
        job();
    }

    /// The Home screen picture of the recent file at `path` and its size, if one was stored.
    pub(crate) fn recent_thumbnail(&mut self, ctx: &egui::Context, path: &str) -> Option<(egui::TextureId, egui::Vec2)> {
        let dir = self.services.thumbnail_dir.as_deref()?;
        {
            let mut fresh = self.recent_thumbs.fresh.lock().unwrap_or_else(PoisonError::into_inner);
            for p in fresh.drain(..) {
                self.recent_thumbs.textures.remove(&p);
            }
        }
        if let Some(t) = self.recent_thumbs.textures.get(path) {
            return t.as_ref().map(sized);
        }
        let file = file_for(dir, path);
        let image = read_thumbnail(&file);
        let tex = image.map(|img| ctx.load_texture(format!("recent-thumb-{}", file.display()), img, egui::TextureOptions::LINEAR));
        let shown = tex.as_ref().map(sized);
        self.recent_thumbs.textures.insert(path.to_string(), tex);
        shown
    }

    /// Drops the stored picture of `path` (taken off the recent list).
    pub(crate) fn forget_thumbnail(&mut self, path: &str) {
        self.recent_thumbs.textures.remove(path);
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(dir) = &self.services.thumbnail_dir {
            let _ = std::fs::remove_file(file_for(dir, path));
        }
    }
}

fn sized(t: &egui::TextureHandle) -> (egui::TextureId, egui::Vec2) {
    (t.id(), t.size_vec2())
}

#[cfg(not(target_arch = "wasm32"))]
fn read_thumbnail(file: &Path) -> Option<egui::ColorImage> {
    let len = std::fs::metadata(file).ok()?.len();
    if len > MAX_FILE {
        return None;
    }
    decode(&std::fs::read(file).ok()?)
}

#[cfg(target_arch = "wasm32")]
fn read_thumbnail(_file: &Path) -> Option<egui::ColorImage> {
    None
}

#[cfg(test)]
mod tests;
