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
    let [x, y, width, height] = sheet_rect_clear(area, None);
    assert_eq!((x, width), (46.0, 348.0));
    assert_eq!(y + height, 894.0);
    assert_eq!(height, 440.0, "55% of the 800 point area");
    // A short area still fits the sheet inside it.
    let short = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(300.0, 150.0));
    let [_, y, _, height] = sheet_rect_clear(short, None);
    assert!(y >= 0.0 && height <= 138.0, "{y} {height}");
    // A vertical fold keeps the sheet on the wider side of the crease.
    let folded = sheet_rect_clear(area, Some([180.0, 100.0, 36.0, 800.0]));
    assert!(folded[0] >= 216.0, "sheet starts past the fold: {folded:?}");
}

#[test]
fn a_vertical_fold_puts_the_dock_past_the_crease() {
    let area = egui::Rect::from_min_max(egui::pos2(0.0, 80.0), egui::pos2(860.0, 640.0));
    let layout = Layout { root: Some(with_canvas(Node::Tabs { panels: vec!["layers".into()], active: 0 }, 300.0)), floating: Vec::new() };
    let folded = fold_presented(layout, area, Some([410.0, 0.0, 36.0, 700.0]), false);
    let Some(Node::Split { axis, size, first, second }) = folded.root else { panic!("fold split") };
    assert_eq!(axis, SplitAxis::Horizontal);
    assert_eq!(size, SplitSize::FixedSecond(860.0 - 446.0));
    assert!(matches!(first.as_ref(), Node::Tabs { panels, .. } if panels == &["canvas".to_owned()]));
    assert!(matches!(second.as_ref(), Node::Tabs { panels, .. } if panels == &["layers".to_owned()]));
}

#[test]
fn a_landscape_dock_area_splits_at_the_vertical_fold() {
    let area = egui::Rect::from_min_max(egui::pos2(50.0, 90.0), egui::pos2(820.0, 540.0));
    let layout = Layout { root: Some(with_canvas(Node::Tabs { panels: vec!["layers".into()], active: 0 }, 300.0)), floating: Vec::new() };
    let folded = fold_presented(layout.clone(), area, Some([414.0, 0.0, 36.0, 608.0]), false);
    assert_ne!(folded.root, layout.root, "landscape fold should resplit the dock");
}

#[test]
fn a_horizontal_fold_puts_the_dock_below_the_crease() {
    let area = egui::Rect::from_min_max(egui::pos2(0.0, 70.0), egui::pos2(600.0, 820.0));
    let layout = Layout { root: Some(with_canvas(Node::Tabs { panels: vec!["layers".into()], active: 0 }, 300.0)), floating: Vec::new() };
    let folded = fold_presented(layout, area, Some([0.0, 400.0, 600.0, 36.0]), false);
    let Some(Node::Split { axis, size, first, second }) = folded.root.clone() else { panic!("fold split") };
    assert_eq!(axis, SplitAxis::Vertical);
    assert_eq!(size, SplitSize::FixedSecond(820.0 - 436.0));
    assert!(matches!(first.as_ref(), Node::Tabs { panels, .. } if panels == &["canvas".to_owned()]));
    assert!(!matches!(second.as_ref(), Node::Dock { .. }));
    folded.validate().expect("a fold layout stays valid");
}

#[test]
fn a_dock_below_a_horizontal_fold_is_unwrapped() {
    let area = egui::Rect::from_min_max(egui::pos2(0.0, 70.0), egui::pos2(600.0, 820.0));
    let dock = Node::Dock {
        side: Side::End,
        columns: vec![craft_ui::docking::Column::new(
            vec![craft_ui::docking::Group { panels: vec!["layers".into()], active: 0, minimized: false, height: None }],
            300.0,
        )],
    };
    let layout = Layout { root: Some(with_canvas(dock, 300.0)), floating: Vec::new() };
    let folded = fold_presented(layout, area, Some([0.0, 400.0, 600.0, 36.0]), false);
    folded.validate().expect("unwrapped panels below the crease");
    let Some(Node::Split { second, .. }) = folded.root else { panic!("fold split") };
    assert!(matches!(second.as_ref(), Node::Tabs { panels, .. } if panels == &["layers".to_owned()]));
}

#[test]
fn a_folded_editor_puts_layers_in_front_of_the_other_panels() {
    let area = egui::Rect::from_min_max(egui::pos2(0.0, 70.0), egui::pos2(600.0, 820.0));
    let dock = Node::Tabs { panels: vec!["color".into(), "layers".into(), "properties".into()], active: 0 };
    let layout = Layout { root: Some(with_canvas(dock, 300.0)), floating: Vec::new() };
    let folded = fold_presented(layout, area, Some([0.0, 400.0, 600.0, 36.0]), false);
    let Some(Node::Split { second, .. }) = folded.root else { panic!("fold split") };
    assert!(matches!(second.as_ref(), Node::Tabs { panels, active: 0 } if panels.first().map(String::as_str) == Some("layers")));
}
