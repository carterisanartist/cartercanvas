//! File › Open from Photos…, Place from Photos… and Save to Photos: what they ask the platform
//! for, what they do with the answer, and where they're offered.

use std::cell::RefCell;
use std::rc::Rc;

use crate::file_dialog::{FileDialogAnswer, FileDialogRequest, fake};
use crate::{PhotocraftApp, Services};

fn png(w: u32, h: u32) -> Vec<u8> {
    let px: Vec<u8> = (0..w * h).flat_map(|i| [(i % 251) as u8, 90, 160, 255]).collect();
    let img = photocraft_codecs::Image::from_raw(w, h, photocraft_codecs::ChannelLayout::Rgba, photocraft_codecs::SampleType::U8, px).unwrap();
    photocraft_codecs::encode(&img, photocraft_codecs::Format::Png, &Default::default()).unwrap()
}

fn menu_ids(app: &PhotocraftApp) -> Vec<String> {
    crate::menus::menu_items(app).into_iter().map(|i| i.id).collect()
}

#[test]
fn open_from_photos_opens_every_picked_picture() {
    let tmp = tempfile::tempdir().unwrap();
    let paths: Vec<String> = ["IMG_0001.png", "IMG_0002.png"]
        .iter()
        .map(|name| {
            let p = tmp.path().join(name);
            std::fs::write(&p, png(12, 8)).unwrap();
            p.to_string_lossy().into_owned()
        })
        .collect();
    let (show, asked) = fake(vec![Some(FileDialogAnswer::Paths(paths.clone()))]);
    let services = Services {
        photos: true,
        file_dialog: Some(show),
        import: Some(Box::new(|name, bytes, opts| {
            photocraft_io::import_with_options(name, bytes, opts).map(|r| (r.document, r.warnings)).map_err(|e| e.to_string())
        })),
        ..Default::default()
    };
    let mut app = PhotocraftApp::new(photocraft_engine::Session::new(), services);
    app.background_jobs = false;
    let ctx = egui::Context::default();
    crate::menus::invoke(&mut app, &ctx, "file.openFromPhotos", serde_json::json!({})).unwrap();
    app.poll_file_dialog(&ctx, None);
    assert_eq!(asked.borrow().as_slice(), [FileDialogRequest::Photos { multiple: true }]);
    let names: Vec<_> = app.session.documents().iter().map(|d| d.doc.name.clone()).collect();
    assert_eq!(names, ["IMG_0001.png", "IMG_0002.png"], "{}", app.ui.status);
    assert_eq!(app.ui.recent_files.first(), paths.last(), "picked pictures go to Recent like any opened file");
}

#[test]
fn cancelling_the_photo_picker_changes_nothing() {
    let (show, _) = fake(vec![None]);
    let mut app = PhotocraftApp::new(photocraft_engine::Session::new(), Services { photos: true, file_dialog: Some(show), ..Default::default() });
    let ctx = egui::Context::default();
    crate::menus::invoke(&mut app, &ctx, "file.openFromPhotos", serde_json::json!({})).unwrap();
    app.poll_file_dialog(&ctx, None);
    assert!(app.session.documents().is_empty());
    assert!(!app.ui.status_error, "{}", app.ui.status);
}

#[test]
fn place_from_photos_adds_the_picture_as_a_layer_in_free_transform() {
    let tmp = tempfile::tempdir().unwrap();
    let pic = tmp.path().join("IMG_0042.png");
    std::fs::write(&pic, png(16, 10)).unwrap();
    let (show, asked) = fake(vec![Some(FileDialogAnswer::Paths(vec![pic.to_string_lossy().into_owned()]))]);
    let mut app = PhotocraftApp::new(photocraft_engine::Session::new(), Services { photos: true, file_dialog: Some(show), ..Default::default() });
    app.run("file.new", serde_json::json!({"width": 64, "height": 48})).unwrap();
    let layers = app.session.active().unwrap().doc.layers.len();
    let ctx = egui::Context::default();
    assert!(crate::menus::is_enabled(&app, "file.placeFromPhotos"));
    crate::menus::invoke(&mut app, &ctx, "file.placeFromPhotos", serde_json::json!({})).unwrap();
    app.poll_file_dialog(&ctx, None);
    assert_eq!(asked.borrow().as_slice(), [FileDialogRequest::Photos { multiple: false }], "one picture");
    assert!(!app.ui.status_error, "{}", app.ui.status);
    assert_eq!(app.session.active().unwrap().doc.layers.len(), layers + 1, "a new layer");
    assert!(app.ui.transform.is_some(), "ready to size and position");
    assert!(!crate::menus::is_enabled(&app, "file.placeFromPhotos"), "not again until the transform is done");
}

#[test]
fn save_to_photos_exports_a_picture_and_hands_it_to_the_library() {
    let handed: Rc<RefCell<Vec<String>>> = Rc::default();
    let log = handed.clone();
    let save: crate::ShareFn = Box::new(move |path| {
        log.borrow_mut().push(path.to_string());
        Ok(())
    });
    let mut app = PhotocraftApp::new(photocraft_engine::Session::new(), Services { save_to_photos: Some(save), ..Default::default() });
    let ctx = egui::Context::default();
    assert!(!crate::menus::is_enabled(&app, "file.saveToPhotos"), "nothing to save yet");
    app.run("file.new", serde_json::json!({"width": 32, "height": 24, "name": "Sunset.psd"})).unwrap();
    assert!(crate::menus::is_enabled(&app, "file.saveToPhotos"));
    crate::menus::invoke(&mut app, &ctx, "file.saveToPhotos", serde_json::json!({})).unwrap();
    let handed = handed.borrow();
    let [path] = handed.as_slice() else { panic!("one picture handed over: {handed:?}") };
    assert!(path.ends_with("Sunset.png"), "named after the document, as a PNG by default: {path}");
    let bytes = std::fs::read(path).unwrap();
    let img = photocraft_codecs::decode(&bytes).unwrap();
    assert_eq!((img.width(), img.height()), (32, 24));
    assert!(app.ui.status.contains("Saving Sunset.png to Photos"), "{}", app.ui.status);
}

#[test]
fn a_library_that_refuses_the_picture_reports_an_error() {
    let save: crate::ShareFn = Box::new(|_| Err("the photo library is unavailable".into()));
    let mut app = PhotocraftApp::new(photocraft_engine::Session::new(), Services { save_to_photos: Some(save), ..Default::default() });
    app.run("file.new", serde_json::json!({"width": 8, "height": 8})).unwrap();
    let err = crate::menus::invoke(&mut app, &egui::Context::default(), "file.saveToPhotos", serde_json::json!({})).unwrap_err();
    assert!(err.contains("unavailable"), "{err}");
}

#[test]
fn photo_commands_are_offered_only_where_there_is_a_photo_library() {
    let mut app = PhotocraftApp::new(photocraft_engine::Session::new(), Services::default());
    let ids = menu_ids(&app);
    for id in ["file.openFromPhotos", "file.placeFromPhotos", "file.saveToPhotos"] {
        assert!(!ids.iter().any(|i| i == id), "{id} is hidden on a desktop");
    }
    let err = app.open_from_photos().unwrap_err();
    assert!(err.contains("photo library"), "{err}");
    let err = crate::export_dialog::save_to_photos(&mut app).unwrap_err();
    assert!(err.contains("photo library"), "{err}");

    let save: crate::ShareFn = Box::new(|_| Ok(()));
    let app = PhotocraftApp::new(photocraft_engine::Session::new(), Services { photos: true, save_to_photos: Some(save), ..Default::default() });
    let ids = menu_ids(&app);
    let at = |id: &str| ids.iter().position(|i| i == id).unwrap_or_else(|| panic!("{id} is offered"));
    assert_eq!(at("file.openFromPhotos"), at("file.open") + 1, "right under Open…");
    assert_eq!(at("file.placeFromPhotos"), at("file.placeEmbedded") + 1, "right under Place Embedded…");
    assert!(at("file.saveToPhotos") > at("file.openFromPhotos"), "with the save and share commands");
}
