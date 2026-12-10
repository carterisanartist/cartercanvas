//! iOS platform services for `PhotocraftApp`: files through the host's document picker,
//! crash-safe writes inside the app container (and folders the user granted), the pasteboard,
//! preferences, brush presets, and crash-recovery autosaves.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use photocraft_codecs::{ChannelLayout, EncodeOptions, Image};
use photocraft_doc::Document;
use photocraft_format::RecoveryStore;
use photocraft_ui_egui::{FileDialogAnswer, FileDialogReply, FileDialogRequest, OsEvent, Recoverable, Services};
use serde_json::json;

use crate::callbacks::{Callbacks, DialogKind};

/// Where the app keeps its files, from the host (`cc_create`).
#[derive(Clone, Debug)]
pub struct Dirs {
    /// Application Support/CarterCanvas: preferences, presets, recovery.
    pub config: PathBuf,
    /// The app's Documents folder (shown in the Files app): the default save location.
    pub documents: PathBuf,
}

impl Dirs {
    pub fn prefs_file(&self) -> PathBuf {
        self.config.join("preferences.json")
    }
    pub fn presets(&self) -> PathBuf {
        self.config.join("Presets")
    }
    pub fn recovery(&self) -> PathBuf {
        self.config.join("Recovery")
    }
    /// The Home screen's recent-file pictures: Library/Caches (the system may clear it when the
    /// device runs short of space, and it isn't backed up), beside the config folder in
    /// Library/Application Support.
    pub fn thumbnails(&self) -> PathBuf {
        let library = self.config.parent().and_then(Path::parent).filter(|l| l.file_name().is_some_and(|n| n == "Library"));
        library.map_or_else(|| self.config.join("Thumbnails"), |l| l.join("Caches").join("Thumbnails"))
    }
}

/// File dialogs waiting for the host's answer, by request id.
#[derive(Clone, Default)]
pub struct PendingDialogs {
    next: Rc<RefCell<u64>>,
    replies: Rc<RefCell<HashMap<u64, FileDialogReply>>>,
}

impl PendingDialogs {
    fn insert(&self, reply: FileDialogReply) -> u64 {
        let mut next = self.next.borrow_mut();
        *next += 1;
        self.replies.borrow_mut().insert(*next, reply);
        *next
    }

    /// Answer request `id`; `None` is Cancel. An unknown id (answered twice) is ignored.
    pub fn answer(&self, id: u64, answer: Option<FileDialogAnswer>) {
        let reply = self.replies.borrow_mut().remove(&id);
        if let Some(reply) = reply {
            reply.send(answer);
        }
    }
}

/// Files the OS asked us to open (Files app, share sheet, "Open in"), drained by the app.
#[derive(Clone, Default)]
pub struct OsInbox(Rc<RefCell<Vec<OsEvent>>>);

impl OsInbox {
    pub fn open(&self, paths: Vec<String>) {
        if !paths.is_empty() {
            self.0.borrow_mut().push(OsEvent::Open(paths));
        }
    }
}

fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    photocraft_format::atomic_write(path, bytes).map_err(|e| e.to_string())
}

fn write_atomic_progress(path: &Path, bytes: &[u8], progress: &dyn Fn(f32)) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    photocraft_format::atomic_write_progress(path, bytes, progress).map_err(|e| e.to_string())
}

/// The share of a save's progress bar that encoding fills; writing the file fills the rest.
const ENCODE_SHARE: f32 = 0.85;

/// A save on a worker thread: encode, then write crash-safely. Cancelling while encoding leaves
/// the target untouched; once writing starts the save can't be cancelled.
fn save_file(
    doc: &Document,
    path: &str,
    settings: &photocraft_ui_egui::ExportSettings,
    ctl: &photocraft_ui_egui::jobs_ui::SaveCtl,
) -> Result<Vec<String>, String> {
    save_through(doc, path, settings, ctl, |path, bytes, progress| write_atomic_progress(Path::new(path), bytes, progress))
}

/// Encodes `doc` for `path` and hands the bytes to `write` (with its share of the progress).
fn save_through(
    doc: &Document,
    path: &str,
    settings: &photocraft_ui_egui::ExportSettings,
    ctl: &photocraft_ui_egui::jobs_ui::SaveCtl,
    write: impl Fn(&str, &[u8], &dyn Fn(f32)) -> Result<(), String>,
) -> Result<Vec<String>, String> {
    ctl.progress(0.0, "Encoding");
    let opts = settings.io_options();
    let cancelled = || ctl.check().is_err();
    let progress = |f: f32| ctl.progress(f * ENCODE_SHARE, "");
    let interrupt = photocraft_raster::Interrupt::new(&cancelled, &progress);
    let r = photocraft_io::export_with(doc, path, &opts, &interrupt).map_err(|e| e.to_string())?;
    ctl.commit()?;
    ctl.progress(ENCODE_SHARE, "Writing");
    write(path, &r.bytes, &|f| ctl.progress(ENCODE_SHARE + (0.99 - ENCODE_SHARE) * f, ""))?;
    ctl.progress(1.0, "");
    Ok(r.warnings)
}

/// Gives the control channel (`app.open`, `app.save`, file-taking commands) file access below the
/// app's Documents folder, which the Files app shows. Only the developer control server asks for
/// it; without it those requests fail closed.
pub fn with_automation(mut services: Services, documents: &Path) -> Services {
    let workspace = match photocraft_automation::AuthorizedWorkspace::new(Some(documents), Some(documents)) {
        Ok(workspace) => workspace,
        Err(error) => {
            log::error!("automation file access off: {error}");
            return services;
        }
    };
    let file_name = |path: &str| Path::new(path).file_name().and_then(|name| name.to_str()).unwrap_or(path).to_string();
    let read = workspace.clone();
    services.automation_read = Some(Box::new(move |path: &str| {
        let bytes = read.read(path).map_err(|error| error.to_string())?;
        Ok((file_name(path), bytes))
    }));
    let write = workspace.clone();
    services.automation_write = Some(Box::new(move |path: &str, bytes: &[u8]| write.write(path, bytes).map_err(|error| error.to_string())));
    let open = workspace.clone();
    services.automation_open_pcraft = Some(Box::new(move |path: &str| {
        let opened = open.open_pcraft(path).map_err(|error| error.to_string())?;
        Ok(opened.map(|doc| (file_name(path), doc)))
    }));
    services.automation_save =
        Some(Arc::new(move |doc: &Document, path: &str, settings: &photocraft_ui_egui::ExportSettings, ctl: &photocraft_ui_egui::jobs_ui::SaveCtl| {
            save_through(doc, path, settings, ctl, |path, bytes, _| workspace.write(path, bytes).map_err(|error| error.to_string()))
        }));
    services.automation_authorize = Some(photocraft_automation::workspace::authorize_desktop_engine_step);
    services.automation_command = Some(Box::new(|id: &str, params: &serde_json::Value| {
        photocraft_automation::workspace::authorize_desktop_engine_command(id, params).map_err(|error| error.to_string())
    }));
    services
}

/// Whether `a` and `b` reach the same file (same device and inode).
fn same_file(a: &str, b: &str) -> bool {
    use std::os::unix::fs::MetadataExt;
    match (std::fs::metadata(a), std::fs::metadata(b)) {
        (Ok(a), Ok(b)) => a.dev() == b.dev() && a.ino() == b.ino(),
        _ => false,
    }
}

/// The JSON the host receives with a file dialog request, and the dialog kind.
pub fn dialog_request(request: &FileDialogRequest, documents: &Path) -> (DialogKind, String) {
    match request {
        FileDialogRequest::Open { multiple, initial_dir, extensions } => {
            (if *multiple { DialogKind::OpenMany } else { DialogKind::OpenOne }, json!({ "extensions": extensions, "initialDir": initial_dir }).to_string())
        }
        FileDialogRequest::Folder { initial_dir } => (DialogKind::Folder, json!({ "initialDir": initial_dir }).to_string()),
        FileDialogRequest::Save { suggested } => {
            let path = Path::new(suggested);
            let name = path.file_name().map_or_else(|| suggested.clone(), |n| n.to_string_lossy().into_owned());
            // A document's own folder when it has one we can write to, else Documents.
            let folder = path.parent().filter(|p| p.is_absolute() && p.is_dir()).map_or_else(|| documents.to_path_buf(), Path::to_path_buf);
            (DialogKind::Save, json!({ "suggested": name, "folder": folder.to_string_lossy(), "documents": documents.to_string_lossy() }).to_string())
        }
        // The host copies the picked originals into Documents › Photos, where the documents
        // opened from them keep working (Open Recent, Save beside them) after the picker is gone.
        FileDialogRequest::Photos { multiple } => (
            if *multiple { DialogKind::PhotosMany } else { DialogKind::PhotosOne },
            json!({ "folder": documents.join(PHOTOS_FOLDER).to_string_lossy() }).to_string(),
        ),
    }
}

/// The folder in Documents that pictures picked from the photo library are copied into.
pub const PHOTOS_FOLDER: &str = "Photos";

/// The app's answer for what the host picked: `paths` (`None` = cancelled).
pub fn dialog_answer(kind: DialogKind, paths: Option<Vec<String>>) -> Option<FileDialogAnswer> {
    let mut paths = paths.filter(|p| !p.is_empty())?;
    Some(match kind {
        DialogKind::OpenOne | DialogKind::OpenMany | DialogKind::PhotosOne | DialogKind::PhotosMany => FileDialogAnswer::Paths(paths),
        DialogKind::Folder => FileDialogAnswer::FolderTo(paths.swap_remove(0)),
        DialogKind::Save => FileDialogAnswer::SaveTo(paths.swap_remove(0)),
    })
}

type SharedRecovery = Rc<RefCell<Option<RecoveryStore>>>;

fn with_store<R>(store: &SharedRecovery, f: impl FnOnce(&mut RecoveryStore) -> R) -> Result<R, String> {
    let mut slot = store.try_borrow_mut().map_err(|_| "crash recovery is busy".to_string())?;
    Ok(f(slot.as_mut().ok_or("no recovery folder")?))
}

/// Background incremental autosaves into `dir`, listed again after a crash or a kill.
fn recovery_services(dir: PathBuf) -> Services {
    if let Err(e) = std::fs::create_dir_all(&dir) {
        log::error!("recovery folder {}: {e}", dir.display());
    }
    let recover_dir = dir.clone();
    let store: SharedRecovery = Rc::new(RefCell::new(Some(RecoveryStore::new(dir))));
    let (s1, s2, s4, s5) = (store.clone(), store.clone(), store.clone(), store.clone());
    Services {
        autosave: Some(Box::new(move |doc: &Arc<Document>, revision: u64, path: Option<&str>| {
            with_store(&s1, |s| s.autosave_checked(doc, revision, path.map(str::to_string)))?
        })),
        autosave_results: Some(Box::new(move || with_store(&s4, |s| s.take_completed()).unwrap_or_default())),
        flush_autosaves: Some(Box::new(move || with_store(&s5, RecoveryStore::flush).unwrap_or_default())),
        discard_autosave: Some(Box::new(move |id: u64| {
            let _ = with_store(&s2, |s| s.discard(id));
        })),
        recover: Some(Box::new(move || {
            photocraft_format::list_recovery(&recover_dir)
                .into_iter()
                .map(|e| Recoverable {
                    key: e.info.key.clone(),
                    name: e.info.document_name.clone(),
                    path: e.info.original_path.clone(),
                    load: Box::new(move || photocraft_format::recover(&e).map_err(|e| e.to_string())),
                })
                .collect()
        })),
        adopt_autosave: Some(Box::new(move |id: u64, key: &str| {
            let _ = with_store(&store, |s| s.adopt(id, key));
        })),
        ..Default::default()
    }
}

thread_local! {
    /// The host callbacks for [`haptic_beep`], which `Services::beep` takes as a plain `fn()`.
    static BEEP: RefCell<Option<Callbacks>> = const { RefCell::new(None) };
}

/// Preferences › General › Beep When Done: a success haptic (iOS apps have no alert beep).
fn haptic_beep() {
    BEEP.with(|b| {
        if let Some(cb) = b.borrow().as_ref() {
            cb.haptic(1);
        }
    });
}

/// Everything `PhotocraftApp` needs from the platform.
pub fn ios(callbacks: &Callbacks, dirs: &Dirs, dialogs: &PendingDialogs, inbox: &OsInbox) -> Services {
    BEEP.with(|b| *b.borrow_mut() = Some(callbacks.clone()));
    for dir in [&dirs.config, &dirs.documents, &dirs.presets()] {
        if let Err(e) = std::fs::create_dir_all(dir) {
            log::error!("{}: {e}", dir.display());
        }
    }
    let documents = dirs.documents.clone();
    let prefs_read = dirs.prefs_file();
    let prefs_write = dirs.prefs_file();
    let (dialog_cb, url_cb, set_cb, get_cb, share_cb) = (callbacks.clone(), callbacks.clone(), callbacks.clone(), callbacks.clone(), callbacks.clone());
    let photos_cb = callbacks.clone();
    let has_photos = callbacks.has_file_dialog();
    let dialogs = dialogs.clone();
    let inbox = inbox.clone();
    Services {
        import: Some(Box::new(|name: &str, bytes: &[u8], opts: &photocraft_io::ImportOptions| {
            photocraft_io::import_with_options(name, bytes, opts).map(|r| (r.document, r.warnings)).map_err(|e| e.to_string())
        })),
        export: Some(Box::new(|doc: &Document, path: &str, settings: &photocraft_ui_egui::ExportSettings| {
            photocraft_io::export(doc, path, &settings.io_options()).map(|r| (r.bytes, r.warnings)).map_err(|e| e.to_string())
        })),
        save_file: Some(Arc::new(save_file)),
        file_dialog: Some(Box::new(move |request: FileDialogRequest, _parent: Option<&eframe::Frame>, reply: FileDialogReply| {
            let (kind, json) = dialog_request(&request, &documents);
            let id = dialogs.insert(reply);
            if !dialog_cb.file_dialog(id, kind, &json) {
                dialogs.answer(id, Some(FileDialogAnswer::Unavailable("This build has no file picker.".into())));
            }
        })),
        write: Some(Box::new(|path: &str, bytes: &[u8]| write_atomic(Path::new(path), bytes))),
        file_stamp: Some(Box::new(|path: &str| {
            let meta = std::fs::metadata(path).ok()?;
            Some(photocraft_ui_egui::FileStamp { len: meta.len(), modified: meta.modified().ok() })
        })),
        same_file: Some(Box::new(same_file)),
        encode_png: Some(Box::new(|w, h, rgba| {
            let img = Image::from_u8(w, h, ChannelLayout::Rgba, rgba.to_vec()).map_err(|e| e.to_string())?;
            photocraft_codecs::encode(&img, photocraft_codecs::Format::Png, &EncodeOptions::default()).map_err(|e| e.to_string())
        })),
        open_url: Some(Box::new(move |url: &str| url_cb.open_url(url))),
        share: Some(Box::new(move |path: &str| if share_cb.share_file(path) { Ok(()) } else { Err("this build has no share sheet".into()) })),
        photos: has_photos,
        thumbnail_dir: Some(dirs.thumbnails()),
        save_to_photos: callbacks.has_save_to_photos().then(|| -> photocraft_ui_egui::ShareFn {
            Box::new(move |path: &str| if photos_cb.save_to_photos(path) { Ok(()) } else { Err("this build can't save to Photos".into()) })
        }),
        system_quits: true,
        beep: Some(haptic_beep),
        clipboard_set_image: Some(Box::new(move |w: u32, h: u32, px: &[u8]| set_cb.clipboard_set_image(w, h, px))),
        clipboard_get_image: Some(Box::new(move || get_cb.clipboard_get_image())),
        clipboard_unreadable: Some(Box::new(|| false)),
        load_prefs: Some(Box::new(move || std::fs::read_to_string(&prefs_read).ok())),
        save_prefs: Some(Box::new(move |text: &str| write_atomic(&prefs_write, text.as_bytes()))),
        append_text: Some(Box::new(|path: &str, text: &str| {
            use std::io::Write;
            let mut f = std::fs::OpenOptions::new().create(true).append(true).open(path).map_err(|e| e.to_string())?;
            f.write_all(text.as_bytes()).map_err(|e| e.to_string())
        })),
        os_events: Some(Box::new(move || std::mem::take(&mut *inbox.0.borrow_mut()))),
        preset_store: Some(photocraft_engine::preset_store::open_dir_async(dirs.presets())),
        ..recovery_services(dirs.recovery())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn save_request_suggests_documents_for_untitled() {
        let docs = std::env::temp_dir();
        let (kind, json) = dialog_request(&FileDialogRequest::Save { suggested: "Untitled-1.psd".into() }, &docs);
        assert_eq!(kind, DialogKind::Save);
        let v: serde_json::Value = serde_json::from_str(&json).unwrap_or_default();
        assert_eq!(v["suggested"], "Untitled-1.psd");
        assert_eq!(v["folder"], docs.to_string_lossy().as_ref());
    }

    #[test]
    fn recent_pictures_live_in_the_caches_folder() {
        let dirs = Dirs {
            config: PathBuf::from("/var/mobile/Containers/Data/Application/X/Library/Application Support/CarterCanvas"),
            documents: PathBuf::from("/var/mobile/Containers/Data/Application/X/Documents"),
        };
        assert_eq!(dirs.thumbnails(), PathBuf::from("/var/mobile/Containers/Data/Application/X/Library/Caches/Thumbnails"));
        let odd = Dirs { config: PathBuf::from("/tmp/cc-config"), documents: PathBuf::from("/tmp/cc-docs") };
        assert_eq!(odd.thumbnails(), PathBuf::from("/tmp/cc-config/Thumbnails"), "outside a container, beside the config");
    }

    #[test]
    fn photo_library_picks_land_in_documents_and_answer_paths() {
        let docs = std::env::temp_dir();
        for (multiple, want) in [(false, DialogKind::PhotosOne), (true, DialogKind::PhotosMany)] {
            let (kind, json) = dialog_request(&FileDialogRequest::Photos { multiple }, &docs);
            assert_eq!(kind, want);
            let v: serde_json::Value = serde_json::from_str(&json).unwrap_or_default();
            assert_eq!(v["folder"], docs.join(PHOTOS_FOLDER).to_string_lossy().as_ref());
        }
        let picked = vec!["/d/Photos/IMG_0001.HEIC".to_string(), "/d/Photos/IMG_0002.JPG".to_string()];
        assert_eq!(dialog_answer(DialogKind::PhotosMany, Some(picked.clone())), Some(FileDialogAnswer::Paths(picked)));
        assert_eq!(dialog_answer(DialogKind::PhotosOne, Some(vec![])), None, "nothing picked is Cancel");
        assert_eq!(dialog_answer(DialogKind::PhotosOne, None), None);
        assert_eq!([DialogKind::PhotosOne as u32, DialogKind::PhotosMany as u32], [4, 5], "cartercanvas.h's CC_DIALOG_PHOTOS_*");
    }

    /// App Store builds update through the App Store only (review guideline 2.5.2), and the
    /// privacy manifest declares no network use: the app never checks for updates itself.
    #[test]
    fn the_ios_app_never_checks_for_updates() {
        let root = std::env::temp_dir().join(format!("cc-services-{}", std::process::id()));
        let dirs = Dirs { config: root.join("config"), documents: root.join("documents") };
        let callbacks = crate::callbacks::Callbacks::new(crate::callbacks::CcHostCallbacks {
            user_data: std::ptr::null_mut(),
            file_dialog: None,
            open_url: None,
            clipboard_set_image: None,
            clipboard_get_image: None,
            clipboard_set_text: None,
            set_keyboard: None,
            haptic: None,
            share_file: None,
            request_paste: None,
            save_to_photos: None,
            store: None,
        });
        let services = ios(&callbacks, &dirs, &PendingDialogs::default(), &OsInbox::default());
        assert!(services.check_updates.is_none());
        assert!(services.automation_read.is_none() && services.automation_write.is_none(), "file access only with the control server");
        let app = photocraft_ui_egui::PhotocraftApp::new(photocraft_engine::Session::new(), services);
        assert!(app.session.updates.check.is_none());
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn control_file_access_stays_in_documents() {
        let root = std::env::temp_dir().join(format!("cc-automation-{}", std::process::id()));
        let documents = root.join("Documents");
        std::fs::create_dir_all(&documents).unwrap();
        std::fs::write(documents.join("art.png"), b"png bytes").unwrap();
        std::fs::write(root.join("secret.txt"), b"secret").unwrap();
        let mut services = with_automation(Services::default(), &documents);

        let read = services.automation_read.as_mut().unwrap();
        assert_eq!(read("art.png").unwrap(), ("art.png".to_string(), b"png bytes".to_vec()));
        let absolute = documents.join("art.png");
        assert_eq!(read(absolute.to_str().unwrap()).unwrap().1, b"png bytes", "an absolute path inside Documents");
        assert!(read("../secret.txt").is_err());
        assert!(read(root.join("secret.txt").to_str().unwrap()).is_err(), "nothing outside Documents");

        let write = services.automation_write.as_mut().unwrap();
        write("out.bin", b"x").unwrap();
        assert_eq!(std::fs::read(documents.join("out.bin")).unwrap(), b"x");
        assert!(write("../escape.bin", b"x").is_err());
        assert!(!root.join("escape.bin").exists());

        let authorize = services.automation_command.as_ref().unwrap();
        assert!(authorize("file.new", &json!({"width": 10, "height": 10})).is_ok());
        assert!(authorize("file.place", &json!({"path": "/etc/hosts"})).is_err(), "file paths go through app.open, not commands");
        assert!(services.automation_authorize.is_some(), "actions check every nested step");
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn answers_map_to_the_dialog_kind() {
        assert_eq!(dialog_answer(DialogKind::Save, Some(vec!["/a/b.psd".into()])), Some(FileDialogAnswer::SaveTo("/a/b.psd".into())));
        assert_eq!(dialog_answer(DialogKind::Folder, Some(vec!["/a".into()])), Some(FileDialogAnswer::FolderTo("/a".into())));
        assert_eq!(
            dialog_answer(DialogKind::OpenMany, Some(vec!["/x.png".into(), "/y.png".into()])),
            Some(FileDialogAnswer::Paths(vec!["/x.png".into(), "/y.png".into()]))
        );
        assert_eq!(dialog_answer(DialogKind::OpenOne, Some(Vec::new())), None);
        assert_eq!(dialog_answer(DialogKind::OpenOne, None), None);
    }
}
