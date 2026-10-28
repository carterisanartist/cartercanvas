//! The compact (phone) layout: panels open one tab group at a time as a sheet, and the wide
//! layout comes back untouched.

use super::*;

fn app() -> PhotocraftApp {
    PhotocraftApp::new(photocraft_engine::Session::new(), Default::default())
}

fn sheet(app: &PhotocraftApp) -> Vec<String> {
    sheet_panels(app)
}

fn shown_in_sheet(app: &PhotocraftApp, panel: &str) -> bool {
    app.ui.docking.as_ref().is_some_and(|workspace| floats(&workspace.layout, panel) && panel_active(&workspace.layout, panel))
}

#[test]
fn window_menu_opens_a_panel_with_its_group_as_the_only_sheet() {
    let mut app = app();
    app.set_compact(true);
    app.run("window.panel.layers", json!({})).unwrap();
    assert!(sheet(&app).contains(&"layers".to_owned()));
    assert!(shown_in_sheet(&app, "layers"));

    app.run("window.panel.swatches", json!({})).unwrap();
    let tabs = sheet(&app);
    assert!(["color", "swatches", "gradients", "patterns"].iter().all(|tab| tabs.contains(&(*tab).to_owned())), "{tabs:?}");
    assert!(!tabs.contains(&"layers".to_owned()), "one sheet at a time: {tabs:?}");
    assert!(shown_in_sheet(&app, "swatches"), "the chosen tab is selected");

    // Another tab of the open sheet is selected, not closed.
    app.run("window.panel.color", json!({})).unwrap();
    assert!(shown_in_sheet(&app, "color"));
    // The selected tab again closes the sheet.
    app.run("window.panel.color", json!({})).unwrap();
    assert!(sheet(&app).is_empty());
    assert!(lay_panels(&app).contains(&"color".to_owned()), "closed sheets go back to the dock");
}

fn lay_panels(app: &PhotocraftApp) -> Vec<String> {
    app.ui.docking.as_ref().map(|workspace| workspace.layout.panels().into_iter().cloned().collect()).unwrap_or_default()
}

#[test]
fn rail_toggles_the_sheet() {
    let mut app = app();
    app.set_compact(true);
    rail_click(&mut app, Group::Layers);
    assert!(rail_on(&app, Group::Layers));
    rail_click(&mut app, Group::Color);
    assert!(rail_on(&app, Group::Color) && !rail_on(&app, Group::Layers));
    rail_click(&mut app, Group::Color);
    assert!(!rail_on(&app, Group::Color));
    assert!(sheet(&app).is_empty());
}

#[test]
fn leaving_the_compact_layout_restores_the_wide_one() {
    let mut app = app();
    app.run("window.panel.move", json!({"panel":"history", "anchor":"layers"})).unwrap();
    let wide = app.ui.docking.clone();
    let returns = app.ui.docking_returns.clone();
    app.set_compact(true);
    app.run("window.panel.layers", json!({})).unwrap();
    app.run("window.panel.properties", json!({})).unwrap();
    app.run("window.panel.properties", json!({})).unwrap();
    app.set_compact(false);
    assert_eq!(app.ui.docking, wide);
    assert_eq!(app.ui.docking_returns, returns);
    assert!(app.ui.compact_wide.is_none());
}

#[test]
fn the_compact_layout_never_saves_its_sheet() {
    let mut app = app();
    let ctx = egui::Context::default();
    app.set_compact(true);
    app.run("window.panel.layers", json!({})).unwrap();
    let before = app.session.prefs().panel_layout.clone();
    crate::dock::persist(&mut app, &ctx);
    assert_eq!(app.session.prefs().panel_layout, before);
}

#[test]
fn compact_presentation_draws_only_the_canvas_and_the_sheet() {
    let mut app = app();
    app.set_compact(true);
    app.run("window.panel.layers", json!({})).unwrap();
    let layout = compact_presented(app.ui.docking.clone().unwrap().layout);
    assert_eq!(layout.root, Some(Node::Tabs { panels: vec![CANVAS.to_owned()], active: 0 }));
    assert!(layout.floating.iter().any(|window| window.contains(&"layers".to_owned())));
}

#[test]
fn the_sheet_spans_the_dock_area_bottom() {
    let area = egui::Rect::from_min_max(egui::pos2(40.0, 100.0), egui::pos2(400.0, 900.0));
    let [x, y, width, height] = sheet_rect(area);
    assert_eq!((x, width), (46.0, 348.0));
    assert_eq!(y + height, 894.0);
    assert!((200.0..=480.0).contains(&height));
    // A short area still fits the sheet inside it.
    let short = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(300.0, 150.0));
    let [_, y, _, height] = sheet_rect(short);
    assert!(y >= 0.0 && height <= 138.0, "{y} {height}");
}
