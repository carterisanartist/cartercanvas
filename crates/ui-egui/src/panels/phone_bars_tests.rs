//! The phone layout's bottom bars and canvas chips.

use egui::{Event, Pos2};

use super::*;

const SCREEN: egui::Vec2 = vec2(1200.0, 800.0);

fn app() -> PhotocraftApp {
    let mut app = PhotocraftApp::new(photocraft_engine::Session::new(), crate::Services::default());
    app.set_compact(true);
    app.ui.touch = true;
    app
}

fn context() -> egui::Context {
    let ctx = egui::Context::default();
    PhotocraftApp::setup_context(&ctx, crate::theme::ThemeKind::ALL[0]);
    ctx
}

fn frame(app: &mut PhotocraftApp, ctx: &egui::Context, time: f64, events: Vec<Event>) {
    let mut out =
        ctx.run_ui(egui::RawInput { time: Some(time), events, screen_rect: Some(Rect::from_min_size(Pos2::ZERO, SCREEN)), ..Default::default() }, |ui| {
            phone_bars(app, ui);
            phone_overlays(app, ui.ctx());
        });
    out.textures_delta.clear();
}

fn press(pos: Pos2, pressed: bool) -> Event {
    Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() }
}

fn tap(app: &mut PhotocraftApp, ctx: &egui::Context, time: f64, pos: Pos2) {
    frame(app, ctx, time, vec![Event::PointerMoved(pos), press(pos, true)]);
    frame(app, ctx, time + 0.05, vec![press(pos, false)]);
    frame(app, ctx, time + 0.1, vec![]);
}

/// The strip's tool-sized buttons from its last pass, left to right: the tool slots, then Quick
/// Mask and Edit Toolbar.
fn strip_buttons(ctx: &egui::Context) -> Vec<Rect> {
    let mut rects: Vec<Rect> = ctx.viewport(|v| {
        v.prev_pass
            .widgets
            .layers()
            .flat_map(|(_, w)| w.iter())
            .filter(|w| w.rect.size() == egui::Vec2::splat(TOOL_BUTTON) && w.sense.senses_click())
            .map(|w| w.rect)
            .collect()
    });
    rects.sort_by(|a, b| a.left().total_cmp(&b.left()));
    rects.dedup();
    rects
}

fn slot_position(tool: Tool) -> usize {
    visible_sections(&[]).iter().flatten().position(|(_, slot)| slot.contains(&tool)).unwrap()
}

fn flyout_open(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp::<(usize, Rect)>(egui::Id::unique("phone-tool-flyout"))).is_some()
}

fn layer_shown(ctx: &egui::Context, area: &str) -> bool {
    ctx.viewport(|v| v.prev_pass.widgets.layers().any(|(layer, w)| layer.id == egui::Id::unique(area) && !w.is_empty()))
}

#[test]
fn the_phone_layout_is_the_compact_layout_on_a_touch_screen() {
    let mut app = PhotocraftApp::new(photocraft_engine::Session::new(), crate::Services::default());
    assert!(!phone(&app));
    app.set_compact(true);
    assert!(!phone(&app), "a narrow desktop window keeps its pointer-sized chrome");
    app.ui.touch = true;
    assert!(phone(&app));
    app.set_compact(false);
    assert!(!phone(&app), "an iPad is touch but not compact");
}

#[test]
fn every_icon_the_bars_draw_exists() {
    for name in TABS.iter().map(|t| t.0).chain([ZOOM_ICON, QUICK_MASK_ICON, MORE_ICON, PANELS_ICON]) {
        assert!(icons::exists(name), "{name} would draw as a blank square");
    }
}

#[test]
fn the_strip_has_every_visible_tool_slot_then_quick_mask_and_edit_toolbar() {
    let mut app = app();
    let ctx = context();
    frame(&mut app, &ctx, 0.0, vec![]);
    frame(&mut app, &ctx, 0.1, vec![]);
    let slots = visible_sections(&[]).iter().map(Vec::len).sum::<usize>();
    let buttons = strip_buttons(&ctx);
    assert_eq!(buttons.len(), slots + 2, "{buttons:?}");
    let bars_top = SCREEN.y - phone_bars_height();
    assert!(buttons.iter().all(|r| r.top() > bars_top && r.bottom() < bars_top + 1.0 + TOOL_ROW), "the tool row holds them");
    assert!(buttons[0].left() > CHIPS_W, "the colour chips come first");
}

#[test]
fn a_tap_picks_a_tool_and_a_long_press_offers_its_other_tools() {
    let mut app = app();
    let ctx = context();
    frame(&mut app, &ctx, 0.0, vec![]);
    frame(&mut app, &ctx, 0.1, vec![]);
    let brush = strip_buttons(&ctx)[slot_position(Tool::Brush)].center();
    tap(&mut app, &ctx, 1.0, brush);
    assert_eq!(app.ui.tool, Tool::Brush);
    assert!(!flyout_open(&ctx), "a tap doesn't open the flyout");

    frame(&mut app, &ctx, 2.0, vec![Event::PointerMoved(brush), press(brush, true)]);
    assert!(!flyout_open(&ctx));
    frame(&mut app, &ctx, 2.4, vec![]);
    assert!(flyout_open(&ctx), "held past the long-press time");
    frame(&mut app, &ctx, 2.45, vec![press(brush, false)]);
    frame(&mut app, &ctx, 2.5, vec![]);
    assert!(flyout_open(&ctx), "the release that ends the hold leaves it open");

    let menu = ctx.memory(|m| m.area_rect(egui::Id::unique("phone-tool-flyout").with("area"))).expect("flyout area");
    assert!(menu.bottom() <= brush.y, "the flyout opens above the strip");
    let pencil = pos2(menu.center().x, menu.top() + 4.0 + FLYOUT_ROW * 1.5);
    tap(&mut app, &ctx, 3.0, pencil);
    assert_eq!(app.ui.tool, Tool::Pencil);
    assert!(!flyout_open(&ctx));
    tap(&mut app, &ctx, 4.0, strip_buttons(&ctx)[slot_position(Tool::Eraser)].center());
    assert_eq!(app.ui.tool, Tool::Eraser);
    tap(&mut app, &ctx, 5.0, strip_buttons(&ctx)[slot_position(Tool::Brush)].center());
    assert_eq!(app.ui.tool, Tool::Pencil, "the slot remembers the tool last picked in it");
}

#[test]
fn a_press_that_scrolls_the_strip_is_not_a_long_press() {
    let mut app = app();
    let ctx = context();
    frame(&mut app, &ctx, 0.0, vec![]);
    frame(&mut app, &ctx, 0.1, vec![]);
    let brush = strip_buttons(&ctx)[slot_position(Tool::Brush)].center();
    frame(&mut app, &ctx, 1.0, vec![Event::PointerMoved(brush), press(brush, true)]);
    frame(&mut app, &ctx, 1.1, vec![Event::PointerMoved(brush - vec2(40.0, 0.0))]);
    frame(&mut app, &ctx, 1.6, vec![]);
    assert!(!flyout_open(&ctx));
    frame(&mut app, &ctx, 1.7, vec![press(brush - vec2(40.0, 0.0), false)]);
    assert!(!flyout_open(&ctx));
}

#[test]
fn panel_tabs_open_and_close_the_sheet() {
    let mut app = app();
    let ctx = context();
    frame(&mut app, &ctx, 0.0, vec![]);
    let w = SCREEN.x / TABS.len() as f32;
    let tab = |i: usize| pos2(w * i as f32 + w / 2.0, SCREEN.y - TAB_ROW / 2.0);
    let index = |group: Group| TABS.iter().position(|t| matches!(t.2, Sheet::Group(g) if g == group)).unwrap();
    tap(&mut app, &ctx, 1.0, tab(index(Group::Layers)));
    assert!(crate::panel_docking::rail_on(&app, Group::Layers));
    assert!(crate::panel_docking::sheet_open(&app));
    tap(&mut app, &ctx, 2.0, tab(index(Group::Color)));
    assert!(crate::panel_docking::rail_on(&app, Group::Color) && !crate::panel_docking::rail_on(&app, Group::Layers), "one sheet at a time");
    tap(&mut app, &ctx, 3.0, tab(index(Group::Color)));
    assert!(!crate::panel_docking::sheet_open(&app), "the open group's tab closes the sheet");
}

#[test]
fn adjust_and_properties_tabs_each_open_their_own_panel() {
    let mut app = app();
    app.run("file.new", serde_json::json!({"width": 64, "height": 64})).unwrap();
    let ctx = context();
    frame(&mut app, &ctx, 0.0, vec![]);
    let w = SCREEN.x / TABS.len() as f32;
    let tab = |i: usize| pos2(w * i as f32 + w / 2.0, SCREEN.y - TAB_ROW / 2.0);
    let index = |name: &str| TABS.iter().position(|t| matches!(t.2, Sheet::Panel(p) if p == name)).unwrap();
    assert!(!TABS.iter().any(|t| matches!(t.2, Sheet::Group(Group::Navigator))), "pinch and the zoom chip stand in for Navigator");
    tap(&mut app, &ctx, 1.0, tab(index("adjustments")));
    assert!(crate::panel_docking::sheet_shows(&app, "adjustments"), "Adjust opens the Adjustments panel");
    tap(&mut app, &ctx, 2.0, tab(index("properties")));
    assert!(crate::panel_docking::sheet_shows(&app, "properties"), "Properties switches the open sheet to its own panel");
    assert!(!crate::panel_docking::sheet_shows(&app, "adjustments"));
    tap(&mut app, &ctx, 3.0, tab(index("properties")));
    assert!(!crate::panel_docking::sheet_open(&app), "the tab of the panel shown closes the sheet");
}

#[test]
fn colour_chips_pick_swap_and_reset_the_colours() {
    let mut app = app();
    let ctx = context();
    frame(&mut app, &ctx, 0.0, vec![]);
    let chips = Rect::from_min_size(pos2(0.0, SCREEN.y - phone_bars_height() + 1.0), vec2(CHIPS_W, TOOL_ROW));
    app.session.tools.foreground = [1.0, 0.0, 0.0, 1.0];
    app.session.tools.background = [0.0, 0.0, 1.0, 1.0];

    tap(&mut app, &ctx, 1.0, pos2(chips.right() - 12.0, chips.top() + 12.0));
    assert_eq!(app.session.tools.foreground, [0.0, 0.0, 1.0, 1.0], "the arrow swaps the colours");
    assert_eq!(app.session.tools.background, [1.0, 0.0, 0.0, 1.0]);

    let c = chips.center();
    tap(&mut app, &ctx, 2.0, pos2(c.x - 7.0, c.y - 5.0));
    let picker = |app: &PhotocraftApp| app.ui.dialogs.last().and_then(|d| d.fields.get("__colorPicker")).and_then(|v| v.as_str()).map(str::to_owned);
    assert_eq!(picker(&app).as_deref(), Some("foreground"));
    app.ui.dialogs.clear();
    tap(&mut app, &ctx, 3.0, pos2(c.x + 12.0, c.y + 12.0));
    assert_eq!(picker(&app).as_deref(), Some("background"));
    app.ui.dialogs.clear();

    frame(&mut app, &ctx, 4.0, vec![Event::PointerMoved(c), press(c, true)]);
    frame(&mut app, &ctx, 4.4, vec![]);
    frame(&mut app, &ctx, 4.45, vec![press(c, false)]);
    frame(&mut app, &ctx, 4.5, vec![]);
    assert!(app.ui.dialogs.is_empty(), "the release that ends the hold doesn't open the picker");
    let menu = ctx.memory(|m| m.area_rect(egui::Id::unique("phone-color-menu").with("area"))).expect("colour menu");
    tap(&mut app, &ctx, 5.0, pos2(menu.center().x, menu.top() + 4.0 + FLYOUT_ROW * 1.5));
    assert_eq!(app.session.tools.foreground[..3], [0.0, 0.0, 0.0], "Default Colors");
    assert_eq!(app.session.tools.background[..3], [1.0, 1.0, 1.0]);
    assert!(ctx.data(|d| d.get_temp::<bool>(egui::Id::unique("phone-color-menu"))).is_none(), "picking closes the menu");
}

#[test]
fn the_zoom_chip_fits_the_image_and_gives_way_to_the_sheet() {
    let mut app = app();
    let ctx = context();
    app.run("file.new", json!({"width": 4000, "height": 3000})).unwrap();
    app.last_canvas_rect = Rect::from_min_max(pos2(0.0, 80.0), pos2(SCREEN.x, SCREEN.y - phone_bars_height()));
    let index = app.session.active_index().unwrap();
    app.ui.views[index].zoom = 2.0;
    app.ui.views[index].fit_pending = false;
    frame(&mut app, &ctx, 0.0, vec![]);
    frame(&mut app, &ctx, 0.1, vec![]);
    let chip = ctx.memory(|m| m.area_rect(egui::Id::unique("phone-zoom-chip"))).expect("zoom chip");
    assert!(app.last_canvas_rect.contains_rect(chip), "inside the canvas: {chip:?}");
    tap(&mut app, &ctx, 1.0, chip.center());
    // Fit waits for the canvas layout, which this test doesn't draw.
    assert!(app.ui.views[index].fit_pending, "a tap fits the image on screen");

    crate::panel_docking::rail_click(&mut app, Group::Layers);
    frame(&mut app, &ctx, 2.0, vec![]);
    assert!(!layer_shown(&ctx, "phone-zoom-chip"), "the sheet covers the canvas's foot");
}

/// On the Home screen (no document laid out a canvas yet) a long error wraps inside the screen
/// above the tabs, rather than running off the edge from the 800 × 600 default canvas rect.
#[test]
fn a_long_message_on_the_home_screen_wraps_inside_the_screen() {
    let mut app = app();
    let ctx = context();
    app.ui.status = "command `file.closeAll` is not available right now: no document open. Open a photo or create a new canvas first, then try again.".into();
    app.ui.status_error = true;
    frame(&mut app, &ctx, 0.0, vec![]);
    frame(&mut app, &ctx, 0.1, vec![]);
    let chip = ctx.memory(|m| m.area_rect(egui::Id::unique("phone-message-chip"))).expect("message chip");
    assert!(chip.left() >= 0.0 && chip.right() <= SCREEN.x, "inside the {}-point screen: {chip:?}", SCREEN.x);
    assert!(chip.bottom() <= SCREEN.y - phone_bars_height() + 0.5, "above the phone's bottom bars: {chip:?}");
    assert!(chip.height() > 30.0, "wrapped onto more lines: {chip:?}");
}

#[test]
fn status_messages_show_for_a_while_and_a_tap_dismisses_them() {
    let mut app = app();
    let ctx = context();
    app.last_canvas_rect = Rect::from_min_max(pos2(0.0, 80.0), pos2(SCREEN.x, SCREEN.y - phone_bars_height()));
    app.ui.status = "Saved".into();
    frame(&mut app, &ctx, 0.0, vec![]);
    assert!(layer_shown(&ctx, "phone-message-chip"));
    frame(&mut app, &ctx, MESSAGE_SECONDS + 0.5, vec![]);
    assert!(!layer_shown(&ctx, "phone-message-chip"), "a message goes after a few seconds");

    app.ui.status = "Couldn't save: disk full".into();
    app.ui.status_error = true;
    frame(&mut app, &ctx, 10.0, vec![]);
    frame(&mut app, &ctx, 10.0 + MESSAGE_SECONDS + 0.5, vec![]);
    assert!(layer_shown(&ctx, "phone-message-chip"), "errors stay longer");
    let chip = ctx.memory(|m| m.area_rect(egui::Id::unique("phone-message-chip"))).expect("message chip");
    tap(&mut app, &ctx, 15.0, chip.center());
    frame(&mut app, &ctx, 15.2, vec![]);
    assert!(!layer_shown(&ctx, "phone-message-chip"), "a tap dismisses it");
}

#[test]
fn the_sheet_lifts_the_image_above_it_and_closing_it_puts_it_back() {
    let mut s = photocraft_engine::Session::new();
    s.execute("file.new", serde_json::json!({"width": 400, "height": 300})).unwrap();
    let mut h = egui_kittest::Harness::builder().with_size(vec2(440.0, 900.0)).with_max_steps(64).build_eframe(|cc| {
        PhotocraftApp::setup_context(&cc.egui_ctx, Default::default());
        let mut app = PhotocraftApp::new(s, crate::Services::default());
        app.set_compact(true);
        app.ui.touch = true;
        app
    });
    h.run_steps(6);
    assert!(phone(h.state()));
    let before = h.state().ui.views[0].center;
    assert_eq!(h.state().ui.views[0].sheet_lift, 0.0);
    crate::panel_docking::rail_click(h.state_mut(), Group::Layers);
    h.run_steps(6);
    let top = crate::panel_docking::sheet_top(h.state()).unwrap();
    let view = h.state().ui.views[0].clone();
    assert!(view.sheet_lift > 50.0, "the sheet at {top} covers the canvas bottom: {}", view.sheet_lift);
    assert!(view.center[1] > before[1], "the image moved up on screen: {before:?} → {:?}", view.center);
    crate::panel_docking::rail_click(h.state_mut(), Group::Layers);
    h.run_steps(6);
    let view = h.state().ui.views[0].clone();
    assert_eq!(view.sheet_lift, 0.0);
    assert!((view.center[0] - before[0]).abs() < 1e-3 && (view.center[1] - before[1]).abs() < 1e-3, "{before:?} → {:?}", view.center);
}

/// Home over an open document (the touch bar's Home button) is the Home Screen, not the editor:
/// no tool strip, panel tabs or zoom chip, as with nothing open. Back at the document they return.
#[test]
fn home_over_an_open_document_hides_the_tools_and_the_zoom_chip() {
    let mut s = photocraft_engine::Session::new();
    s.execute("file.new", serde_json::json!({"width": 400, "height": 300})).unwrap();
    let mut h = egui_kittest::Harness::builder().with_size(vec2(440.0, 900.0)).with_max_steps(64).build_eframe(|cc| {
        PhotocraftApp::setup_context(&cc.egui_ctx, Default::default());
        let mut app = PhotocraftApp::new(s, crate::Services::default());
        app.set_compact(true);
        app.ui.touch = true;
        app
    });
    h.run_steps(6);
    assert!(!strip_buttons(&h.ctx).is_empty() && layer_shown(&h.ctx, "phone-zoom-chip"), "the editor shows its tools");
    h.state_mut().ui.chrome.home = Some(1);
    h.run_steps(6);
    assert!(home_over_documents(h.state_mut()));
    assert!(strip_buttons(&h.ctx).is_empty(), "no tool strip on Home");
    assert!(!layer_shown(&h.ctx, "phone-zoom-chip"), "no zoom chip on Home");
    assert_eq!(h.state().session.documents().len(), 1, "the document stays open behind Home");
    h.state_mut().ui.chrome.home = None;
    h.run_steps(6);
    assert!(!strip_buttons(&h.ctx).is_empty() && layer_shown(&h.ctx, "phone-zoom-chip"), "back at the document");
}

fn posed(pose: &crate::duo::Pose, document: bool) -> egui_kittest::Harness<'static, PhotocraftApp> {
    let mut s = photocraft_engine::Session::new();
    if document {
        s.execute("file.new", serde_json::json!({"width": 400, "height": 300})).unwrap();
    }
    let (size, scene) = (pose.size, pose.scene.clone());
    let mut h = egui_kittest::Harness::builder().with_size(size).with_max_steps(64).build_eframe(move |cc| {
        PhotocraftApp::setup_context(&cc.egui_ctx, Default::default());
        let mut app = PhotocraftApp::new(s, crate::Services::default());
        app.set_theme(&cc.egui_ctx, crate::theme::ThemeKind::Carterware);
        app.set_touch(&cc.egui_ctx, true);
        crate::duo::set_scene(&cc.egui_ctx, scene);
        app.set_compact(crate::duo::compact_in(&cc.egui_ctx, size.x, size.y));
        app
    });
    let [top, left, bottom, right] = crate::duo::clear_insets(&h.ctx, pose.size, pose.insets);
    h.input_mut().safe_area_insets = Some(egui::SafeAreaInsets(egui::epaint::MarginF32 { left, right, top, bottom }));
    h.run_steps(8);
    h
}

/// The visible parts of the clickable widgets drawn last frame.
fn clickable(ctx: &egui::Context) -> Vec<Rect> {
    ctx.viewport(|v| {
        v.prev_pass
            .widgets
            .layers()
            .flat_map(|(_, w)| w.iter())
            .filter(|w| w.sense.senses_click() && w.visible && w.interact_rect.is_positive())
            .map(|w| w.interact_rect)
            .collect()
    })
}

fn clear_of_hardware(ctx: &egui::Context, name: &str) {
    let scene = crate::duo::scene(ctx);
    let content = ctx.content_rect();
    for r in clickable(ctx) {
        // The Home Screen's backdrop spans both sides of a fold.
        if r.width() >= content.width() - 2.0 && r.height() > content.height() / 2.0 {
            continue;
        }
        let r = r.shrink(1.0);
        if let Some(fold) = scene.fold {
            assert!(!r.intersects(fold), "{name}: {r:?} crosses the fold {fold:?}");
        }
        for o in &scene.occlusions {
            assert!(!r.intersects(*o), "{name}: {r:?} sits under the hardware {o:?}");
        }
    }
}

#[test]
fn duo_poses_keep_the_editor_clear_of_the_hardware() {
    use crate::duo::BarEdge;
    use crate::panel_docking::{CANVAS, last_bodies, probe::panel_rect};
    for pose in crate::duo::poses() {
        let name = pose.name;
        let mut h = posed(&pose, true);
        let ctx = h.ctx.clone();
        let content = ctx.content_rect();
        let canvas = panel_rect(&ctx, CANVAS).unwrap_or_else(|| panic!("{name}: no canvas"));
        assert!(content.expand(0.5).contains_rect(canvas), "{name}: canvas {canvas:?} leaves {content:?}");
        clear_of_hardware(&ctx, name);
        if phone(h.state()) {
            let tools = strip_buttons(&ctx);
            assert!(!tools.is_empty(), "{name}: no tools");
            match pose.scene.edge {
                BarEdge::Left => assert!(tools.iter().all(|t| t.right() <= canvas.left() + 0.5), "{name}: tools left of the canvas"),
                BarEdge::Right => assert!(tools.iter().all(|t| t.left() >= canvas.right() - 0.5), "{name}: tools right of the canvas"),
                _ => assert!(tools.iter().all(|t| t.top() >= canvas.bottom() - 0.5), "{name}: tools under the canvas"),
            }
        }
        let Some(fold) = crate::duo::fold(&ctx) else {
            if name == "inner-portrait" {
                let layers = panel_rect(&ctx, "layers").expect("layers");
                assert!(layers.top() >= canvas.bottom() - 0.5, "{name}: the dock stacks under the canvas");
            }
            continue;
        };
        let bodies = last_bodies(&ctx);
        assert!(bodies.len() > 1, "{name}: the dock shows across the fold");
        for (id, body) in bodies.iter().filter(|(id, _)| id != CANVAS) {
            assert!(!body.shrink(1.0).intersects(fold), "{name}: {id} crosses the fold");
            assert!(body.bottom() <= content.bottom() + 0.5, "{name}: {id} {body:?} runs off {content:?}");
            if !crate::duo::book(fold) {
                assert!(body.bottom() <= content.bottom() - phone_bars_height() + 0.5, "{name}: {id} {body:?} runs under the bars");
            }
        }
        crate::panel_docking::rail_click(h.state_mut(), Group::Layers);
        h.run_steps(8);
        assert!(crate::panel_docking::sheet_open(h.state()), "{name}: the sheet opens");
        let sheet = panel_rect(&ctx, "layers").expect("sheet");
        assert!(!sheet.shrink(1.0).intersects(fold) && !sheet.intersects(canvas.shrink(1.0)), "{name}: the sheet {sheet:?} has its own side");
        assert_eq!(h.state().ui.views[0].sheet_lift, 0.0);
        clear_of_hardware(&ctx, name);
    }
}

#[test]
fn duo_home_keeps_clear_of_the_hardware() {
    for pose in crate::duo::poses() {
        let h = posed(&pose, false);
        clear_of_hardware(&h.ctx, pose.name);
    }
}
