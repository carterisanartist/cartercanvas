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

/// The card-layout themes float Properties over the canvas; on a phone that card would cover
/// it, so the compact layout leaves it out and the rail opens Properties in the sheet.
#[test]
fn compact_layout_keeps_the_properties_card_off_the_canvas() {
    let mut app = app();
    app.ui.theme = crate::theme::ThemeKind::Carterware;
    let wide = legacy(&app);
    assert!(wide.floating.iter().any(|window| window.id == PROPERTIES_WINDOW && window.contains(&"properties".to_owned())), "the wide layout floats the card");
    app.set_compact(true);
    assert!(compact_presented(legacy(&app)).floating.is_empty(), "nothing over the phone's canvas");
    rail_click(&mut app, Group::Properties);
    assert!(shown_in_sheet(&app, "properties"), "the rail opens Properties in the sheet");
    let shown = compact_presented(app.ui.docking.clone().unwrap().layout);
    assert!(shown.floating.iter().all(|window| window.id != PROPERTIES_WINDOW));
    assert!(shown.floating.iter().any(|window| window.contains(&"properties".to_owned())));
    rail_click(&mut app, Group::Properties);
    assert!(sheet(&app).is_empty());
}

/// With no document open the floating Properties card has nothing to show and would cover the
/// Home Screen's buttons, so it is left out until a document opens; the workspace keeps it.
#[test]
fn the_properties_card_waits_for_a_document() {
    let mut app = app();
    app.ui.theme = crate::theme::ThemeKind::Carterware;
    let card = |layout: &Layout<String>| layout.floating.iter().any(|window| window.id == PROPERTIES_WINDOW);
    assert!(card(&legacy(&app)), "the workspace has the card");
    assert!(!card(&shown_layout(&app)), "no card over the Home Screen");
    app.run("file.new", json!({"width": 200, "height": 150})).unwrap();
    assert!(card(&shown_layout(&app)), "the card is back with a document");
    app.run("file.close", json!({"save": false})).unwrap();
    assert!(!card(&shown_layout(&app)));
}

/// On a tablet the touch layout docks Properties with the other groups instead of floating the
/// card over the canvas; without touch the card floats again.
#[test]
fn touch_layout_docks_properties_with_the_other_groups() {
    let mut app = app();
    let ctx = egui::Context::default();
    app.ui.theme = crate::theme::ThemeKind::Carterware;
    let generation = app.ui.docking_generation;
    app.set_touch(&ctx, true);
    assert!(crate::theme::touch(&ctx) && app.ui.touch);
    assert_ne!(app.ui.docking_generation, generation, "the dock lays itself out again");
    let layout = legacy(&app);
    assert!(layout.floating.is_empty(), "nothing floats over the canvas: {:?}", layout.floating);
    assert!(in_dock_column(&layout, "properties") && in_dock_column(&layout, "adjustments"));
    assert!(in_dock_column(&layout, "layers"));
    app.set_touch(&ctx, false);
    assert!(!crate::theme::touch(&ctx));
    assert!(legacy(&app).floating.iter().any(|window| window.id == PROPERTIES_WINDOW), "the desktop card is back");
}

#[test]
fn the_sheet_spans_the_dock_area_bottom() {
    let area = egui::Rect::from_min_max(egui::pos2(40.0, 100.0), egui::pos2(400.0, 900.0));
    let [x, y, width, height] = sheet_rect(area);
    assert_eq!((x, width), (46.0, 348.0));
    assert_eq!(y + height, 894.0);
    assert_eq!(height, 440.0, "55% of the 800 point area");
    // A short area still fits the sheet inside it.
    let short = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(300.0, 150.0));
    let [_, y, _, height] = sheet_rect(short);
    assert!(y >= 0.0 && height <= 138.0, "{y} {height}");
}
