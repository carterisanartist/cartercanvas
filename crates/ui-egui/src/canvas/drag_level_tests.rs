//! A Move drag seen zoomed out composites its frames at the mip level the canvas shows
//! (`textures::drag_level`), and the release draws every level at full resolution again.

use super::*;
use crate::state::Tool;
use serde_json::json;

#[test]
fn drag_levels_follow_the_zoom() {
    for (zoom, level) in [(4.0, 0), (1.0, 0), (0.99, 0), (0.5, 1), (0.3, 1), (0.25, 2), (0.2, 2), (0.125, 3), (0.01, 3)] {
        assert_eq!(textures::drag_level(zoom), level, "zoom {zoom}");
    }
    for zoom in [0.0, -0.5, f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        assert_eq!(textures::drag_level(zoom), 0, "zoom {zoom}");
    }
}

fn render_state() -> Option<eframe::egui_wgpu::RenderState> {
    match std::panic::catch_unwind(|| egui_kittest::wgpu::create_render_state(crate::gpu_canvas::wgpu_setup(), Default::default())) {
        Ok(rs) => Some(rs),
        Err(error) => {
            if std::env::var_os("PHOTOCRAFT_REQUIRE_GPU_TESTS").is_some() {
                std::panic::resume_unwind(error);
            }
            eprintln!("skipping reduced drag frames: no GPU adapter");
            None
        }
    }
}

#[test]
fn a_zoomed_out_move_drag_draws_reduced_frames_and_the_release_draws_full_resolution() {
    let _guard = photocraft_testkit::gpu_lock();
    let Some(rs) = render_state() else { return };
    let mut app = PhotocraftApp::new(photocraft_engine::Session::new(), Default::default());
    app.set_wgpu(rs);
    app.run("file.new", json!({"width": 1024, "height": 768, "background": "#336699"})).unwrap();
    app.run("layer.new.layer", json!({})).unwrap();
    app.run("select.rect", json!({"x": 100, "y": 100, "width": 200, "height": 100})).unwrap();
    app.run("edit.fill", json!({"color": "#cc8844"})).unwrap();
    app.run("select.deselect", json!({})).unwrap();
    app.ui.tool = Tool::Move;
    app.ui.extras.snap = false;
    app.ui.view.show.smart_guides = false;
    let ctx = egui::Context::default();
    let visible = DRect::new(0, 0, 1024, 768);
    let gpu = app.gpu.clone().unwrap();
    let id = app.session.active().unwrap().doc.id.0;
    assert!(textures::ensure_gpu_at(&mut app, &ctx, 0, visible, 0.25));
    assert_eq!(gpu.reduced_level(id), 0, "no drag");

    let m = egui::Modifiers::NONE;
    tool_event(&mut app, ToolEvent::Down { x: 200.0, y: 150.0, pressure: 1.0 }, m);
    for (x, y) in [(260.0, 190.0), (301.0, 213.0)] {
        tool_event(&mut app, ToolEvent::Move { x, y, pressure: 1.0 }, m);
        assert!(textures::ensure_gpu_at(&mut app, &ctx, 0, visible, 0.25));
        assert_eq!(gpu.reduced_level(id), 2, "a frame at 25% draws level 2");
        let stale = gpu.reduced_stale(id).unwrap();
        assert!(stale.contains_rect(&photocraft_geom::Rect::new(100, 100, 300, 200)), "{stale:?} holds where the layer was");
        assert!(app.perf.last_refresh_px <= stale.width() as u64 * stale.height() as u64, "{} px", app.perf.last_refresh_px);
    }
    tool_event(&mut app, ToolEvent::Up { x: 301.0, y: 213.0 }, m);
    assert!(textures::ensure_gpu_at(&mut app, &ctx, 0, visible, 0.25));
    assert_eq!((gpu.reduced_level(id), gpu.reduced_stale(id)), (0, None), "the release draws full resolution");

    // Every pixel matches a fresh composite of the moved layer.
    let (doc, key) = display_doc(&mut app, 0);
    assert_eq!(key, 0, "the plain document after the release");
    let reference = doc.id.0 ^ (1u64 << 60);
    let (display, _) = canvas_display(&app, &doc, None);
    gpu.upload_composite(reference, &doc, display.as_deref());
    let (_, _, shown) = gpu.read_texels(id).unwrap();
    let (_, _, want) = gpu.read_texels(reference).unwrap();
    let bad = shown.iter().zip(&want).position(|(a, b)| a.iter().zip(b).any(|(a, b)| (a - b).abs() > 2.0 / 255.0));
    assert_eq!(bad.map(|i| (i % 1024, i / 1024)), None, "full-resolution canvas after the release");
}
