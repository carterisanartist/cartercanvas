use super::*;

fn png(w: u32, h: u32, rgb: [u8; 3]) -> Vec<u8> {
    let px: Vec<u8> = (0..w * h).flat_map(|_| [rgb[0], rgb[1], rgb[2], 255]).collect();
    let img = photocraft_codecs::Image::from_raw(w, h, photocraft_codecs::ChannelLayout::Rgba, photocraft_codecs::SampleType::U8, px).unwrap();
    photocraft_codecs::encode(&img, photocraft_codecs::Format::Png, &Default::default()).unwrap()
}

fn app_with(dir: Option<&Path>) -> PhotocraftApp {
    let services = crate::Services {
        thumbnail_dir: dir.map(Path::to_path_buf),
        import: Some(Box::new(|name, bytes, opts| {
            photocraft_io::import_with_options(name, bytes, opts).map(|r| (r.document, r.warnings)).map_err(|e| e.to_string())
        })),
        ..Default::default()
    };
    PhotocraftApp::new(photocraft_engine::Session::new(), services)
}

/// Waits for the background writer (a few seconds at most).
fn wait_for(file: &Path) -> bool {
    for _ in 0..200 {
        if file.exists() {
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(25));
    }
    false
}

#[test]
fn thumbnail_names_are_stable_hashes_that_never_reveal_the_path() {
    let dir = Path::new("/thumbs");
    let a = file_for(dir, "/Users/someone/Secret Project/plan.psd");
    assert_eq!(a, file_for(dir, "/Users/someone/Secret Project/plan.psd"), "the same file, the same thumbnail");
    assert_ne!(a, file_for(dir, "/Users/someone/Secret Project/plan2.psd"));
    let name = a.file_name().unwrap().to_string_lossy().into_owned();
    assert!(!name.contains("plan") && !name.contains("Secret") && name.ends_with(".png"), "{name}");
    assert_eq!(name.len(), 16 + 4);
}

#[test]
fn a_stored_thumbnail_reads_back_as_the_same_picture() {
    let image = egui::ColorImage::new([3, 2], vec![egui::Color32::from_rgb(200, 10, 30); 6]);
    let back = decode(&encode(&image).unwrap()).unwrap();
    assert_eq!(back.size, [3, 2]);
    assert_eq!(back.pixels[0], egui::Color32::from_rgb(200, 10, 30));
    assert!(decode(b"not a png").is_none(), "garbage is no thumbnail, not a crash");
    assert!(decode(&png(4 * SIDE + 1, 1, [0, 0, 0])).is_none(), "an outsized file isn't one of ours");
}

/// Opening a file stores a small picture of it for the Home screen; taking it off Recent
/// deletes the picture.
#[test]
fn opening_a_file_stores_its_picture_and_removing_it_from_recent_deletes_it() {
    let tmp = tempfile::tempdir().unwrap();
    let thumbs = tmp.path().join("Thumbnails");
    let photo = tmp.path().join("beach.png");
    let bytes = png(640, 480, [20, 120, 220]);
    std::fs::write(&photo, &bytes).unwrap();
    let path = photo.to_string_lossy().into_owned();
    let mut app = app_with(Some(&thumbs));
    app.open_bytes_from("beach.png", &bytes, Some(&path)).unwrap();
    let file = file_for(&thumbs, &path);
    assert!(wait_for(&file), "the thumbnail is written");
    let ctx = egui::Context::default();
    let (_, size) = app.recent_thumbnail(&ctx, &path).expect("the Home screen finds it");
    assert_eq!(size, egui::vec2(SIDE as f32, 240.0), "longest side {SIDE}, aspect kept");
    let stored = read_thumbnail(&file).unwrap();
    let c = stored.pixels[stored.pixels.len() / 2];
    assert!(c.r().abs_diff(20) <= 2 && c.g().abs_diff(120) <= 2 && c.b().abs_diff(220) <= 2, "{c:?}");
    app.remove_recent(&path);
    assert!(!file.exists(), "removed from Recent, the picture goes too");
    assert!(app.recent_thumbnail(&ctx, &path).is_none());
}

#[test]
fn clearing_recent_files_deletes_every_picture() {
    let tmp = tempfile::tempdir().unwrap();
    let thumbs = tmp.path().join("Thumbnails");
    let mut app = app_with(Some(&thumbs));
    let mut files = Vec::new();
    for name in ["a.png", "b.png"] {
        let path = tmp.path().join(name).to_string_lossy().into_owned();
        app.open_bytes_from(name, &png(8, 8, [1, 2, 3]), Some(&path)).unwrap();
        files.push(file_for(&thumbs, &path));
    }
    assert!(files.iter().all(|f| wait_for(f)));
    app.clear_recent();
    assert!(files.iter().all(|f| !f.exists()));
}

/// A file pushed off the end of the list (Recent File List Contains) loses its picture.
#[test]
fn a_file_that_falls_off_recent_loses_its_picture() {
    let tmp = tempfile::tempdir().unwrap();
    let thumbs = tmp.path().join("Thumbnails");
    let mut app = app_with(Some(&thumbs));
    app.session.prefs.edit(|p| p.file_handling.recent_file_count = 1);
    let first = tmp.path().join("first.png").to_string_lossy().into_owned();
    app.open_bytes_from("first.png", &png(8, 8, [1, 2, 3]), Some(&first)).unwrap();
    assert!(wait_for(&file_for(&thumbs, &first)));
    let second = tmp.path().join("second.png").to_string_lossy().into_owned();
    app.open_bytes_from("second.png", &png(8, 8, [1, 2, 3]), Some(&second)).unwrap();
    assert!(wait_for(&file_for(&thumbs, &second)));
    assert!(!file_for(&thumbs, &first).exists());
}

#[test]
fn without_a_thumbnail_folder_nothing_is_written_or_shown() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("x.png").to_string_lossy().into_owned();
    let mut app = app_with(None);
    app.open_bytes_from("x.png", &png(8, 8, [1, 2, 3]), Some(&path)).unwrap();
    assert!(app.recent_thumbnail(&egui::Context::default(), &path).is_none());
    assert_eq!(std::fs::read_dir(tmp.path()).unwrap().count(), 0);
}
