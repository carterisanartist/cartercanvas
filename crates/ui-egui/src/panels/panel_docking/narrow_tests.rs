//! The narrow touch layout (an iPad in portrait): a narrower dock whose groups other than
//! Layers and Properties start collapsed, without changing the saved workspace.

use super::*;

fn touch_app() -> (PhotocraftApp, egui::Context) {
    let mut app = PhotocraftApp::new(photocraft_engine::Session::new(), Default::default());
    let ctx = egui::Context::default();
    app.ui.theme = crate::theme::ThemeKind::Carterware;
    app.ui.panels.history = true;
    app.set_touch(&ctx, true);
    (app, ctx)
}

/// The outer dock column's width as drawn.
fn dock_width(layout: &Layout<String>) -> Option<f32> {
    match layout.root.as_ref()? {
        Node::Split { second, .. } => match second.as_ref() {
            Node::Dock { columns, .. } => columns.first().map(|column| column.width),
            _ => None,
        },
        _ => None,
    }
}

fn shown_collapsed(app: &PhotocraftApp) -> std::collections::HashSet<String> {
    collapsed_members(app, &shown_layout(app))
}

#[test]
fn a_narrow_touch_window_keeps_layers_and_properties_open_in_a_narrower_dock() {
    let (mut app, _ctx) = touch_app();
    let wide = default_width(app.ui.theme.is_pro());
    fit_narrow(&mut app, 1147.0);
    assert!(!app.ui.narrow, "an iPad in landscape keeps the full dock");
    assert!(shown_collapsed(&app).is_empty());
    assert_eq!(dock_width(&shown_layout(&app)), Some(wide));

    let generation = app.ui.docking_generation;
    fit_narrow(&mut app, 860.0);
    assert!(app.ui.narrow);
    assert_ne!(app.ui.docking_generation, generation, "the dock lays itself out again");
    let collapsed = shown_collapsed(&app);
    for panel in ["swatches", "color", "history"] {
        assert!(collapsed.contains(panel), "{panel} shows only its tab strip: {collapsed:?}");
    }
    for panel in ["layers", "properties", "adjustments"] {
        assert!(!collapsed.contains(panel), "{panel} stays open: {collapsed:?}");
    }
    assert_eq!(dock_width(&shown_layout(&app)), Some(NARROW_DOCK_WIDTH));
    assert_eq!(dock_width(&legacy(&app)), Some(wide), "the workspace keeps the wide width");
    assert!(app.ui.dock.collapsed.is_empty(), "nothing saved as collapsed");

    fit_narrow(&mut app, 1147.0);
    assert!(!app.ui.narrow);
    assert!(shown_collapsed(&app).is_empty(), "turning back to landscape opens them again");
    assert_eq!(dock_width(&shown_layout(&app)), Some(wide));
}

#[test]
fn only_the_touch_layout_narrows_and_the_phone_layout_never_does() {
    let mut app = PhotocraftApp::new(photocraft_engine::Session::new(), Default::default());
    fit_narrow(&mut app, 700.0);
    assert!(!app.ui.narrow, "a narrow desktop window keeps its dock");
    let (mut app, _ctx) = touch_app();
    app.set_compact(true);
    fit_narrow(&mut app, 400.0);
    assert!(!app.ui.narrow, "the phone layout has its sheet instead");
    app.set_compact(false);
    fit_narrow(&mut app, f32::NAN);
    assert!(!app.ui.narrow);
}

#[test]
fn a_group_opened_in_the_narrow_layout_stays_open_and_the_wide_layout_inherits_nothing() {
    let (mut app, _ctx) = touch_app();
    fit_narrow(&mut app, 860.0);
    app.run("window.panel.group", json!({"panel": "color", "operation": "expand"})).unwrap();
    let collapsed = shown_collapsed(&app);
    assert!(!collapsed.contains("color") && !collapsed.contains("swatches"), "the tapped group opens: {collapsed:?}");
    assert!(collapsed.contains("history"), "the others stay collapsed: {collapsed:?}");
    assert!(app.ui.docking_collapsed.is_empty(), "the narrow collapse is not saved: {:?}", app.ui.docking_collapsed);
    let workspace = app.ui.docking.clone().unwrap();
    assert_eq!(dock_width(&workspace.layout), Some(default_width(app.ui.theme.is_pro())), "the saved column keeps its width");
    assert_eq!(dock_width(&shown_layout(&app)), Some(NARROW_DOCK_WIDTH), "and draws narrow");

    fit_narrow(&mut app, 1147.0);
    assert!(shown_collapsed(&app).is_empty(), "every group is open in landscape");
}

#[test]
fn a_group_collapsed_on_purpose_in_the_narrow_layout_stays_collapsed_when_wide() {
    let (mut app, _ctx) = touch_app();
    fit_narrow(&mut app, 860.0);
    app.run("window.panel.group", json!({"panel": "layers", "operation": "collapse"})).unwrap();
    app.run("window.panel.group", json!({"panel": "history", "operation": "collapse"})).unwrap();
    fit_narrow(&mut app, 1147.0);
    let collapsed = shown_collapsed(&app);
    assert!(collapsed.contains("layers") && collapsed.contains("history"), "{collapsed:?}");
    assert!(!collapsed.contains("color"), "{collapsed:?}");
}

#[test]
fn the_rail_and_window_menu_open_a_narrowed_group() {
    let (mut app, _ctx) = touch_app();
    fit_narrow(&mut app, 860.0);
    assert!(app.ui.dock.is_collapsed(Group::Color));
    crate::dock::rail_click(&mut app, Group::Color, true);
    assert!(!app.ui.dock.is_collapsed(Group::Color), "a rail tap opens it");
    assert!(app.ui.dock.is_collapsed(Group::History));
    crate::dock::reveal(&mut app, Group::History);
    assert!(!app.ui.dock.is_collapsed(Group::History), "Window › History opens it");
    assert!(app.ui.dock.collapsed.is_empty());
}

#[test]
fn a_dragged_dock_width_is_kept_in_the_narrow_layout() {
    let (mut app, _ctx) = touch_app();
    fit_narrow(&mut app, 860.0);
    set_dock_width(&mut app, 340.0);
    assert_eq!(dock_width(&shown_layout(&app)), Some(340.0));
}

/// A rendered frame's RGBA pixels.
struct Pixels {
    width: u32,
    data: Vec<u8>,
}

impl Pixels {
    fn get(&self, x: u32, y: u32) -> [u8; 4] {
        let at = (y as usize * self.width as usize + x as usize) * 4;
        self.data.get(at..at + 4).and_then(|p| p.try_into().ok()).unwrap_or([0; 4])
    }

    fn height(&self) -> u32 {
        (self.data.len() / 4 / self.width.max(1) as usize) as u32
    }
}

/// Renders `draw` in a touch-layout harness `width` × 900 points wide, in the Carterware theme.
fn render_touch(width: f32, draw: impl FnMut(&mut egui::Ui, &mut PhotocraftApp) + 'static) -> (Pixels, crate::theme::Tokens) {
    let mut draw = draw;
    let (mut app, _) = touch_app();
    app.run("file.new", json!({"width": 400, "height": 300})).unwrap();
    let mut ready = false;
    let mut h = egui_kittest::Harness::builder().with_size(egui::vec2(width, 900.0)).wgpu().build_ui_state(
        move |ui, app: &mut PhotocraftApp| {
            if !ready {
                PhotocraftApp::setup_context(ui.ctx(), crate::theme::ThemeKind::Carterware);
                app.set_touch(ui.ctx(), true);
                ready = true;
                return;
            }
            draw(ui, app);
        },
        app,
    );
    h.run_steps(6);
    let tokens = crate::theme::Tokens::get(&h.ctx);
    let image = h.render().unwrap();
    (Pixels { width: image.width(), data: image.into_raw() }, tokens)
}

#[test]
fn the_gap_between_the_canvas_and_the_dock_is_the_dock_colour() {
    let _gpu = photocraft_testkit::gpu_lock();
    let (image, t) = render_touch(860.0, |ui, app| crate::panels::dock_area(app, ui));
    let ppp = image.width as f32 / 860.0;
    // Inside the harness's margin, everything is painted.
    let inset = (12.0 * ppp) as u32;
    let height = image.height();
    let clear = (inset..height - inset).flat_map(|y| (inset..image.width - inset).map(move |x| (x, y))).filter(|&(x, y)| image.get(x, y)[3] < 255).count();
    assert_eq!(clear, 0, "nothing shows the window's clear colour between the canvas and the dock");
    let dock = t.dock.to_array();
    let seam = (0..image.width).filter(|&x| image.get(x, (450.0 * ppp) as u32) == dock).count();
    assert!(seam > 0, "the seam is painted in the dock colour {dock:?}");
}

#[test]
fn a_touch_options_bar_fades_where_more_options_scroll_in() {
    let _gpu = photocraft_testkit::gpu_lock();
    let width = 600.0;
    let (image, t) = render_touch(width, |ui, app| crate::panels::options_bar(app, ui));
    let ppp = image.width as f32 / width;
    let height = super::super::options_bar::options_bar_height(false, false) * ppp;
    let chrome = t.chrome.to_array();
    let close = |p: [u8; 4]| p.iter().zip(chrome).all(|(a, b)| a.abs_diff(b) <= 12);
    // The bar is the opaque strip at the top of the harness's margin.
    let middle = (image.width / 2, (0..image.height()).find(|&y| image.get(image.width / 2, y)[3] == 255).unwrap_or(0));
    let right = (middle.0..image.width).take_while(|&x| image.get(x, middle.1)[3] == 255).last().unwrap_or(0);
    // The scroll viewport ends inside the bar's 10 point margin; its last point is the fade's
    // far end, close to the bar's colour all the way down.
    let x = right - (11.0 * ppp) as u32;
    let rows = (middle.1 + 2)..(middle.1 + height as u32 - (6.0 * ppp) as u32);
    let content = rows.clone().map(|y| image.get(x - (40.0 * ppp) as u32, y)).filter(|p| !close(*p)).count();
    assert!(content > 0, "options run under the right edge at this width");
    let edge = rows.map(|y| image.get(x, y)).filter(|p| !close(*p)).count();
    assert_eq!(edge, 0, "the clipped options fade out at the right edge");
}

#[test]
fn a_workspace_applied_in_the_narrow_layout_is_narrowed_too() {
    let (mut app, _ctx) = touch_app();
    fit_narrow(&mut app, 860.0);
    let panels = crate::state::Panels { navigator: true, history: false, ..app.ui.panels.clone() };
    crate::dock::apply(&mut app, &json!({"panels": panels, "dock": {}}));
    assert!(app.ui.panels.navigator, "the workspace was applied");
    assert!(app.ui.narrow);
    assert!(app.ui.dock.is_collapsed(Group::Navigator) && app.ui.dock.is_collapsed(Group::Color));
    assert!(!app.ui.dock.is_collapsed(Group::Layers));
}
