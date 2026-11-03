//! The Adjustments panel on a touch screen: named, finger-sized tiles instead of the icon grid.

use super::*;
use egui_kittest::{Harness, kittest::Queryable};

fn harness(touch: bool) -> Harness<'static, PhotocraftApp> {
    let mut session = photocraft_engine::Session::new();
    session.execute("file.new", json!({"width": 64, "height": 64, "background": "white"})).unwrap();
    let app = PhotocraftApp::new(session, crate::Services::default());
    let mut h = Harness::builder().with_size(vec2(400.0, 900.0)).build_ui_state(|ui, app: &mut PhotocraftApp| adjustments_grid(app, ui), app);
    PhotocraftApp::setup_context(&h.ctx, crate::theme::ThemeKind::ALL[0]);
    crate::theme::set_touch(&h.ctx, touch);
    h.run_steps(3);
    h
}

fn layer_count(h: &Harness<'_, PhotocraftApp>) -> usize {
    h.state().session.active().unwrap().doc.layers.len()
}

#[test]
fn touch_lists_every_adjustment_by_name_in_finger_sized_tiles() {
    let h = harness(true);
    for (_, items) in properties::TOUCH_ADJUSTMENTS {
        for &(_, _, name) in items.iter() {
            let tile = h.get_by_role_and_label(egui::accesskit::Role::Button, name);
            assert!(tile.rect().height() >= 44.0, "{name} is a finger-sized target");
        }
    }
    for name in ["Auto Tone", "Auto Contrast", "Auto Color"] {
        assert!(h.query_by_role_and_label(egui::accesskit::Role::Button, name).is_some(), "{name} is a one-tap fix");
    }
}

/// In a scrolling panel the right column stays clear of the floating scroll bar, which would
/// otherwise draw over the tiles and cut off their edge.
#[test]
fn tiles_stay_clear_of_the_scroll_bar() {
    let mut session = photocraft_engine::Session::new();
    session.execute("file.new", json!({"width": 64, "height": 64, "background": "white"})).unwrap();
    let app = PhotocraftApp::new(session, crate::Services::default());
    let mut h = Harness::builder().with_size(vec2(400.0, 300.0)).build_ui_state(
        |ui, app: &mut PhotocraftApp| {
            egui::ScrollArea::vertical().show(ui, |ui| adjustments_grid(app, ui));
        },
        app,
    );
    PhotocraftApp::setup_context(&h.ctx, crate::theme::ThemeKind::ALL[0]);
    crate::theme::set_touch(&h.ctx, true);
    h.run_steps(3);
    let scroll = h.ctx.global_style().spacing.scroll;
    assert!(scroll.floating, "touch scroll bars float over the content");
    let right = h.get_by_role_and_label(egui::accesskit::Role::Button, "Auto Contrast").rect().right();
    let content_right = 400.0 - h.ctx.global_style().spacing.window_margin.right as f32;
    assert!(right as f32 <= content_right - scroll.floating_width, "the tile ends at {right}, under the bar");
}

#[test]
fn a_tapped_tile_adds_that_adjustment_layer() {
    let mut h = harness(true);
    let before = layer_count(&h);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Brightness/Contrast").click();
    h.run_steps(2);
    assert_eq!(layer_count(&h), before + 1);
    let s = h.state().session.active().unwrap();
    let layer = s.doc.layer(s.active_layer.unwrap()).unwrap();
    assert!(matches!(layer.content, LayerContent::Adjustment(_)), "the new layer is an adjustment");
}

#[test]
fn auto_tone_is_one_undoable_step_on_the_image() {
    let mut h = harness(true);
    let before = layer_count(&h);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Auto Tone").click();
    h.run_steps(2);
    assert_eq!(layer_count(&h), before, "Auto Tone edits the layer, it adds none");
    assert_eq!(h.state().session.active().unwrap().history.undo_label(), Some("Auto Tone"), "Auto Tone can be undone");
}

#[test]
fn a_pointer_keeps_the_compact_icon_grid() {
    let h = harness(false);
    assert!(h.query_by_label("Add an adjustment").is_some());
    assert!(h.query_by_role_and_label(egui::accesskit::Role::Button, "Auto Tone").is_none());
}
