//! The phone layout: on a phone-sized touch screen (the compact layout with touch input) the
//! toolbar column and the panel rail give the canvas the whole width and become two strips along
//! the bottom, within thumb reach: the tools, which scroll sideways (a long press opens a slot's
//! other tools above it), and the panel tabs, each of which opens the compact layout's sheet.
//! The status bar gives way to a zoom chip over the canvas (a tap fits the image) and to a
//! message chip that shows the latest status message for a few seconds.

use egui::{Align2, Color32, Rect, Sense, Stroke, StrokeKind, UiBuilder, pos2, vec2};
use serde_json::json;

use super::toolbar::{slot_tool, visible_sections};
use super::{PhotocraftApp, Tokens, Tool, c32, icons};
use crate::dock::Group;

/// The phone layout is on: the compact layout with touch input.
pub fn phone(app: &PhotocraftApp) -> bool {
    app.ui.compact && app.ui.touch
}

const TOOL_ROW: f32 = 54.0;
const TOOL_BUTTON: f32 = 44.0;
const TAB_ROW: f32 = 50.0;
const CHIPS_W: f32 = 58.0;
const FLYOUT_ROW: f32 = 44.0;
/// How long a press is held before it opens a flyout or the colour menu.
const HOLD: f64 = 0.35;
/// How far a held press may move and still count as held rather than as a scroll.
const HOLD_SLOP: f32 = 8.0;
/// How long a status message stays up; errors stay longer.
const MESSAGE_SECONDS: f64 = 4.0;
const ERROR_SECONDS: f64 = 7.0;

const ZOOM_ICON: &str = "scan";
const QUICK_MASK_ICON: &str = "square-dashed";
const MORE_ICON: &str = "ellipsis";
const PANELS_ICON: &str = "panels-top-left";

/// What a phone tab opens in the sheet.
#[derive(Clone, Copy)]
enum Sheet {
    /// A panel group, on its last selected tab.
    Group(Group),
    /// One panel (by its docking id), whatever tab its group was left on.
    Panel(&'static str),
}

/// The panel tabs, in the order a phone reaches for them. Adjust has its own tab: it is what
/// most people open a photo to do. Navigator has none: pinching and the zoom chip do its job.
const TABS: [(&str, &str, Sheet); 6] = [
    ("layers", "Layers", Sheet::Group(Group::Layers)),
    ("wand-sparkles", "Adjust", Sheet::Panel("adjustments")),
    ("sliders-horizontal", "Properties", Sheet::Panel("properties")),
    ("palette", "Color", Sheet::Group(Group::Color)),
    ("brush", "Brushes", Sheet::Group(Group::Brushes)),
    ("clock", "History", Sheet::Group(Group::History)),
];

/// The height of the bottom bars: the tool strip, a hairline and the panel tabs.
pub fn phone_bars_height() -> f32 {
    1.0 + TOOL_ROW + TAB_ROW
}

const RAIL_TAB: f32 = 42.0;
const RAIL_CHIPS: f32 = 48.0;

/// How many panel tabs the rail shows in `height`: the rest go to its Panels menu.
fn rail_tab_slots(height: f32) -> usize {
    let room = (height - RAIL_CHIPS).max(0.0) * 0.42;
    let slots = (room / RAIL_TAB).floor() as usize;
    slots.clamp(1, TABS.len())
}

/// The side rail used where the system keeps its bars on a side (iPhone Duo) and on short
/// scenes: colours at the top, the tools scrolling under them, and the panel tabs at the bottom.
pub fn phone_rail(app: &mut PhotocraftApp, ui: &mut egui::Ui, rail: &crate::duo::Rail) {
    let t = Tokens::get(ui.ctx());
    let mut column = crate::duo::child(ui, rail.column, "phone-rail");
    let ui = &mut column;
    ui.spacing_mut().item_spacing = vec2(0.0, 2.0);
    ui.painter().rect_filled(rail.column, 0.0, t.chrome);
    let edge = if rail.left { rail.column.right() } else { rail.column.left() };
    ui.painter().vline(edge, rail.column.y_range(), Stroke::new(1.0, t.separator));
    let full = rail.controls;
    if full.height() < TOOL_BUTTON {
        return;
    }
    let chips_w = CHIPS_W.min(full.width());
    let chips = Rect::from_min_size(pos2(full.center().x - chips_w / 2.0, full.top() + 2.0), vec2(chips_w, RAIL_CHIPS.min(full.height())));
    color_chips(app, ui, &t, chips, Some(rail.left));
    let slots = rail_tab_slots(full.height());
    let tabs_h = (slots as f32 * RAIL_TAB).min((full.bottom() - chips.bottom()).max(0.0));
    let tabs = Rect::from_min_max(pos2(full.left(), full.bottom() - tabs_h), full.max);
    let tools = Rect::from_min_max(pos2(full.left() + 2.0, chips.bottom() + 2.0), pos2(full.right() - 2.0, (tabs.top() - 2.0).max(chips.bottom() + 2.0)));
    if tools.height() >= TOOL_BUTTON * 0.75 {
        let mut strip = crate::duo::child(ui, tools, "phone-rail-strip");
        rail_tools(app, &mut strip, &t, rail.left);
    }
    if tabs_h >= 24.0 {
        let mut bar = crate::duo::child(ui, tabs, "phone-rail-tabs");
        rail_tabs(app, &mut bar, &t, slots, rail.left);
    }
}

fn rail_tools(app: &mut PhotocraftApp, ui: &mut egui::Ui, t: &Tokens, left: bool) {
    let strip = ui.max_rect();
    let flyout_id = egui::Id::unique("phone-tool-flyout");
    let last_tool_id = egui::Id::unique("phone-rail-tool-shown");
    let tool_changed = ui.data(|d| d.get_temp::<Tool>(last_tool_id)) != Some(app.ui.tool);
    ui.data_mut(|d| d.insert_temp(last_tool_id, app.ui.tool));
    let sections = visible_sections(&app.session.prefs().toolbar.hidden);
    let mut flyout_request: Option<(usize, Rect)> = None;
    let mut slots: Vec<(usize, Vec<Tool>, Rect)> = Vec::new();
    let scrolled = egui::ScrollArea::vertical()
        .id_salt("phone-rail-tools")
        .auto_shrink([false, false])
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
        .show(ui, |ui| {
            ui.set_width(strip.width());
            ui.with_layout(egui::Layout::top_down(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.add_space(4.0);
                for (si, section) in sections.iter().enumerate() {
                    if si > 0 {
                        rail_divider(ui, t);
                    }
                    for (slot_index, slot) in section {
                        let resp = tool_button(app, ui, t, *slot_index, slot, flyout_id);
                        if tool_changed && slot.contains(&app.ui.tool) {
                            resp.scroll_to_me(Some(egui::Align::Center));
                        }
                        if slot.len() > 1 && (held(ui, &resp) || resp.secondary_clicked()) {
                            flyout_request = Some((*slot_index, resp.rect));
                        }
                        slots.push((*slot_index, slot.clone(), resp.rect));
                    }
                }
                rail_divider(ui, t);
                let quick_mask = app.session.active().is_some_and(|s| s.doc.quick_mask.is_some());
                let tip = if quick_mask { tl!("Edit in Standard Mode") } else { tl!("Edit in Quick Mask Mode") };
                if icons::button_with_icon_size_tip(ui, QUICK_MASK_ICON, TOOL_BUTTON, 22.0, quick_mask, tip, false).clicked() {
                    let ctx = ui.ctx().clone();
                    let _ = crate::menus::invoke(app, &ctx, "select.editInQuickMaskMode", json!({}));
                }
                if icons::button_with_icon_size_tip(ui, MORE_ICON, TOOL_BUTTON, 22.0, false, tl!("Edit Toolbar…"), false).clicked() {
                    let ctx = ui.ctx().clone();
                    let _ = crate::menus::invoke(app, &ctx, "edit.toolbar", json!({}));
                }
                ui.add_space(4.0);
            });
        });
    rail_fades(ui, t, strip, scrolled.state.clamped_offset().y, scrolled.content_size.y, scrolled.inner_rect.height());
    if let Some((slot_index, anchor)) = flyout_request {
        if let Some((_, slot, _)) = slots.iter().find(|s| s.0 == slot_index) {
            let shown = slot_tool(ui, app.ui.tool, slot, egui::Id::unique(("tool-slot", slot_index)));
            if shown != app.ui.tool {
                crate::tool_memory::select(app, shown);
            }
        }
        ui.data_mut(|d| d.insert_temp(flyout_id, (slot_index, anchor)));
    }
    if let Some((slot_index, _)) = ui.data(|d| d.get_temp::<(usize, Rect)>(flyout_id))
        && let Some((_, slot, button)) = slots.iter().find(|s| s.0 == slot_index)
    {
        if strip.intersect(*button).height() < button.height() * 0.5 {
            ui.data_mut(|d| d.remove::<(usize, Rect)>(flyout_id));
        } else {
            tool_flyout(app, ui, t, slot, *button, flyout_id, Some(left));
        }
    }
}

fn rail_divider(ui: &mut egui::Ui, t: &Tokens) {
    ui.add_space(3.0);
    let (r, _) = ui.allocate_exact_size(vec2(26.0, 1.0), Sense::hover());
    ui.painter().hline(r.x_range(), r.center().y, Stroke::new(1.0, t.separator));
    ui.add_space(3.0);
}

fn rail_fades(ui: &egui::Ui, t: &Tokens, strip: Rect, offset: f32, content: f32, visible: f32) {
    const FADE: f32 = 18.0;
    let clear = Color32::from_rgba_premultiplied(0, 0, 0, 0);
    let fade = |r: Rect, top: Color32, bottom: Color32| {
        let mut mesh = egui::Mesh::default();
        mesh.colored_vertex(r.left_top(), top);
        mesh.colored_vertex(r.right_top(), top);
        mesh.colored_vertex(r.right_bottom(), bottom);
        mesh.colored_vertex(r.left_bottom(), bottom);
        mesh.add_triangle(0, 1, 2);
        mesh.add_triangle(0, 2, 3);
        ui.painter().add(egui::Shape::mesh(mesh));
    };
    if offset > 1.0 {
        fade(Rect::from_min_size(strip.min, vec2(strip.width(), FADE)), t.chrome, clear);
    }
    if offset + visible < content - 1.0 {
        fade(Rect::from_min_max(pos2(strip.left(), strip.bottom() - FADE), strip.max), clear, t.chrome);
    }
}

fn tab_on(app: &PhotocraftApp, sheet: Sheet) -> bool {
    match sheet {
        Sheet::Group(group) => crate::panel_docking::rail_on(app, group),
        Sheet::Panel(panel) => crate::panel_docking::sheet_shows(app, panel),
    }
}

fn tab_click(app: &mut PhotocraftApp, sheet: Sheet) {
    match sheet {
        Sheet::Group(group) => crate::panel_docking::rail_click(app, group),
        Sheet::Panel(panel) => crate::panel_docking::sheet_toggle(app, panel),
    }
}

fn rail_tabs(app: &mut PhotocraftApp, ui: &mut egui::Ui, t: &Tokens, slots: usize, left: bool) {
    let rect = ui.max_rect();
    ui.painter().hline(rect.x_range(), rect.top() + 0.5, Stroke::new(1.0, t.separator));
    let slots = slots.clamp(1, TABS.len());
    let h = rect.height() / slots as f32;
    let overflow = slots < TABS.len();
    let direct = if overflow { slots - 1 } else { slots };
    let menu_id = egui::Id::unique("phone-rail-panels");
    let slot_rect = |i: usize| Rect::from_min_size(pos2(rect.left(), rect.top() + h * i as f32), vec2(rect.width(), h));
    let paint = |ui: &egui::Ui, r: Rect, resp: &egui::Response, icon: &str, on: bool| {
        let pill = Rect::from_center_size(r.center(), vec2(44.0f32.min(r.width() - 4.0).max(0.0), (r.height() - 6.0).max(0.0)));
        if on {
            ui.painter().rect_filled(pill, 10.0, t.accent_soft);
        } else if resp.is_pointer_button_down_on() {
            ui.painter().rect_filled(pill, 10.0, t.pressed);
        }
        icons::paint(ui, Rect::from_center_size(r.center(), vec2(22.0, 22.0)), icon, 20.0, if on { t.accent_text } else { t.text_dim });
    };
    for (i, (icon, name, sheet)) in TABS.iter().take(direct).enumerate() {
        let r = slot_rect(i);
        let resp = ui.interact(r, ui.scope_id().with(("phone-rail-tab", i)), Sense::click());
        let on = tab_on(app, *sheet);
        paint(ui, r, &resp, icon, on);
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, tl!(*name)));
        if resp.clicked() {
            tab_click(app, *sheet);
        }
    }
    if !overflow {
        return;
    }
    let rest = TABS.get(direct..).unwrap_or_default();
    let r = slot_rect(direct);
    let resp = ui.interact(r, ui.scope_id().with("phone-rail-more"), Sense::click());
    let open_tab = rest.iter().find(|(_, _, sheet)| tab_on(app, *sheet));
    let mut open = ui.data(|d| d.get_temp::<bool>(menu_id)).unwrap_or(false);
    paint(ui, r, &resp, open_tab.map_or(PANELS_ICON, |tab| tab.0), open_tab.is_some() || open);
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, open, tl!("Panels")));
    if resp.clicked() {
        open = !open;
    }
    if open {
        let width = 200.0;
        let height = rest.len() as f32 * FLYOUT_ROW + 10.0;
        let area = menu_area(ui.ctx(), menu_id.with("area"), r, vec2(width, height), Some(left)).show(ui.ctx(), |ui| {
            egui::Frame::popup(ui.style()).inner_margin(egui::Margin::same(4)).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                for (icon, name, sheet) in rest {
                    let (row, ir) = ui.allocate_exact_size(vec2(width - 8.0, FLYOUT_ROW), Sense::click());
                    let on = tab_on(app, *sheet);
                    if on {
                        ui.painter().rect_filled(row, t.radius_sm, t.accent_soft);
                    } else if ir.is_pointer_button_down_on() {
                        ui.painter().rect_filled(row, t.radius_sm, t.pressed);
                    }
                    let ink = if on { t.accent_text } else { t.icon };
                    icons::paint(ui, Rect::from_center_size(pos2(row.left() + 22.0, row.center().y), vec2(22.0, 22.0)), icon, 20.0, ink);
                    ui.painter().text(
                        pos2(row.left() + 44.0, row.center().y),
                        Align2::LEFT_CENTER,
                        tl!(*name),
                        egui::FontId::proportional(15.0),
                        if on { t.accent_text } else { t.text },
                    );
                    ir.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, tl!(*name)));
                    if ir.clicked() {
                        tab_click(app, *sheet);
                        open = false;
                    }
                }
            });
        });
        let outside = ui.input(|i| i.pointer.any_pressed() && i.pointer.press_origin().is_some_and(|p| !area.response.rect.contains(p) && !r.contains(p)));
        if outside || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            open = false;
        }
    }
    ui.data_mut(|d| d.insert_temp(menu_id, open));
}

/// A menu beside its button on the rail, or over it on the bottom bars, kept on the button's
/// side of a fold.
fn menu_area(ctx: &egui::Context, id: egui::Id, button: Rect, size: egui::Vec2, rail_left: Option<bool>) -> egui::Area {
    let content = ctx.content_rect();
    let pane = crate::duo::pane_near(ctx, content, button.center());
    let bounds = pane.shrink(8.0);
    let want = match rail_left {
        Some(true) => pos2(button.right() + 10.0, button.center().y - size.y / 2.0),
        Some(false) => pos2(button.left() - 10.0 - size.x, button.center().y - size.y / 2.0),
        None => pos2(button.center().x - size.x / 2.0, button.top() - 6.0 - size.y),
    };
    let x = want.x.min(bounds.right() - size.x).max(bounds.left());
    let y = want.y.min(bounds.bottom() - size.y).max(bounds.top());
    egui::Area::new(id).order(egui::Order::Foreground).fixed_pos(pos2(x, y))
}

/// The bottom bars: the tool strip over the panel tabs.
pub fn phone_bars(app: &mut PhotocraftApp, ui: &mut egui::Ui) {
    let t = Tokens::get(ui.ctx());
    egui::Panel::bottom("phone-bars").exact_size(phone_bars_height()).resizable(false).frame(egui::Frame::NONE.fill(t.chrome)).show(ui, |ui| {
        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
        let full = ui.max_rect();
        ui.painter().hline(full.x_range(), full.top() + 0.5, Stroke::new(1.0, t.separator));
        let tools = Rect::from_min_size(pos2(full.left(), full.top() + 1.0), vec2(full.width(), TOOL_ROW));
        let tabs = Rect::from_min_max(pos2(full.left(), tools.bottom()), full.max);
        ui.scope_builder(UiBuilder::new().max_rect(tools), |ui| tool_strip(app, ui, &t));
        ui.scope_builder(UiBuilder::new().max_rect(tabs), |ui| tab_bar(app, ui, &t));
    });
}

/// The phone editor across a fold: the title and options bars over the canvas on one side, the
/// panels and the bottom bars on the other.
pub fn folded_editor(app: &mut PhotocraftApp, ui: &mut egui::Ui, (canvas_pane, control_pane): (Rect, Rect), idle: bool, tabbed_in: bool, bars: bool) {
    let ctx = ui.ctx().clone();
    let area = ui.max_rect();
    let mut main = crate::duo::child(ui, canvas_pane, "duo-main");
    if app.ui.panels.menu_bar {
        super::title_bar(app, &mut main);
    }
    if idle {
        // The Home Screen lays itself out across both sides.
        let top = main.available_rect_before_wrap().top();
        if control_pane.top() < top {
            let backdrop = crate::prefs_ui::pasteboard_color(app).unwrap_or(Tokens::get(&ctx).canvas);
            ui.painter().rect_filled(Rect::from_min_max(control_pane.min, pos2(control_pane.right(), top)), 0.0, backdrop);
        }
        let mut home = crate::duo::child(ui, Rect::from_min_max(pos2(area.left(), top), area.max), "duo-home");
        super::dock_area(app, &mut home);
        return;
    }
    if app.ui.panels.options_bar || tabbed_in {
        super::options_bar(app, &mut main);
    }
    let mut controls = crate::duo::child(ui, control_pane, "duo-controls");
    if bars && (app.ui.panels.toolbar || tabbed_in) {
        phone_bars(app, &mut controls);
    }
    let panes = (main.available_rect_before_wrap(), controls.available_rect_before_wrap());
    crate::panel_docking::set_fold_layout(&ctx, Some(panes));
    let mut both = crate::duo::child(ui, area, "duo-fold");
    super::dock_area(app, &mut both);
    crate::panel_docking::set_fold_layout(&ctx, None);
}

/// The chips over the canvas `canvas` (last laid out by the document area): zoom at the
/// bottom-right, the latest status message at the bottom-left. Both give way to the sheet.
pub fn phone_overlays(app: &mut PhotocraftApp, ctx: &egui::Context) {
    let canvas = app.last_canvas_rect;
    // Across a fold the sheet has its own side.
    let covered = crate::panel_docking::sheet_open(app) && crate::duo::fold(ctx).is_none();
    if !phone(app) || covered || !canvas.is_finite() || canvas.width() < 120.0 || canvas.height() < 80.0 {
        return;
    }
    let t = Tokens::get(ctx);
    let zoom_pane = crate::duo::pane_near(ctx, canvas, canvas.right_bottom());
    let message_pane = crate::duo::pane_near(ctx, canvas, canvas.left_bottom());
    let zoom_w = if home_over_documents(app) { 0.0 } else { zoom_chip(app, ctx, &t, zoom_pane) };
    message_chip(app, ctx, &t, message_pane, if zoom_pane == message_pane { zoom_w } else { 0.0 });
}

/// The Home Screen is open over documents that stay open behind it (the touch bar's Home button
/// or the options bar's).
pub fn home_over_documents(app: &mut PhotocraftApp) -> bool {
    let n = app.session.documents().len();
    n > 0 && app.ui.chrome.shows_home(n, app.session.prefs().general.auto_show_home_screen)
}

// ----------------------------------------------------------------------------- tool strip

fn tool_strip(app: &mut PhotocraftApp, ui: &mut egui::Ui, t: &Tokens) {
    let rect = ui.max_rect();
    let rtl = crate::direction::is_rtl();
    let chips =
        if rtl { Rect::from_min_max(pos2(rect.right() - CHIPS_W, rect.top()), rect.max) } else { Rect::from_min_size(rect.min, vec2(CHIPS_W, rect.height())) };
    color_chips(app, ui, t, chips, None);
    let divider_x = if rtl { chips.left() } else { chips.right() };
    ui.painter().vline(divider_x, rect.y_range().shrink(12.0), Stroke::new(1.0, t.separator));
    let strip = if rtl {
        Rect::from_min_max(rect.min, pos2(chips.left() - 1.0, rect.bottom()))
    } else {
        Rect::from_min_max(pos2(chips.right() + 1.0, rect.top()), rect.max)
    };
    let flyout_id = egui::Id::unique("phone-tool-flyout");
    let last_tool_id = egui::Id::unique("phone-tool-shown");
    let tool_changed = ui.data(|d| d.get_temp::<Tool>(last_tool_id)) != Some(app.ui.tool);
    ui.data_mut(|d| d.insert_temp(last_tool_id, app.ui.tool));
    let sections = visible_sections(&app.session.prefs().toolbar.hidden);
    let mut slots: Vec<(usize, Vec<Tool>, Rect)> = Vec::new();
    let mut flyout_request: Option<(usize, Rect)> = None;
    let scrolled = ui
        .scope_builder(UiBuilder::new().max_rect(strip), |ui| {
            egui::ScrollArea::horizontal().id_salt("phone-tools").scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden).show(ui, |ui| {
                ui.set_height(strip.height());
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    ui.add_space(6.0);
                    for (si, section) in sections.iter().enumerate() {
                        if si > 0 {
                            strip_divider(ui, t);
                        }
                        for (slot_index, slot) in section {
                            let resp = tool_button(app, ui, t, *slot_index, slot, flyout_id);
                            if tool_changed && slot.contains(&app.ui.tool) {
                                resp.scroll_to_me(Some(egui::Align::Center));
                            }
                            if slot.len() > 1 && (held(ui, &resp) || resp.secondary_clicked()) {
                                flyout_request = Some((*slot_index, resp.rect));
                            }
                            slots.push((*slot_index, slot.clone(), resp.rect));
                        }
                    }
                    strip_divider(ui, t);
                    let quick_mask = app.session.active().is_some_and(|s| s.doc.quick_mask.is_some());
                    let tip = if quick_mask { tl!("Edit in Standard Mode") } else { tl!("Edit in Quick Mask Mode") };
                    if icons::button_with_icon_size_tip(ui, QUICK_MASK_ICON, TOOL_BUTTON, 22.0, quick_mask, tip, false).clicked() {
                        let ctx = ui.ctx().clone();
                        let _ = crate::menus::invoke(app, &ctx, "select.editInQuickMaskMode", json!({}));
                    }
                    if icons::button_with_icon_size_tip(ui, MORE_ICON, TOOL_BUTTON, 22.0, false, tl!("Edit Toolbar…"), false).clicked() {
                        let ctx = ui.ctx().clone();
                        let _ = crate::menus::invoke(app, &ctx, "edit.toolbar", json!({}));
                    }
                    ui.add_space(6.0);
                });
            })
        })
        .inner;
    edge_fades(ui, t, strip, scrolled.state.clamped_offset().x, scrolled.content_size.x, scrolled.inner_rect.width());
    if let Some((slot_index, anchor)) = flyout_request {
        if let Some((_, slot, _)) = slots.iter().find(|s| s.0 == slot_index) {
            // Holding a tool selects the tool it shows, as a tap would.
            let shown = slot_tool(ui, app.ui.tool, slot, egui::Id::unique(("tool-slot", slot_index)));
            if shown != app.ui.tool {
                crate::tool_memory::select(app, shown);
            }
        }
        ui.data_mut(|d| d.insert_temp(flyout_id, (slot_index, anchor)));
    }
    if let Some((slot_index, _)) = ui.data(|d| d.get_temp::<(usize, Rect)>(flyout_id))
        && let Some((_, slot, button)) = slots.iter().find(|s| s.0 == slot_index)
    {
        // Follow the button as the strip scrolls; close once it scrolls out of sight.
        if strip.intersect(*button).width() < button.width() * 0.5 {
            ui.data_mut(|d| d.remove::<(usize, Rect)>(flyout_id));
        } else {
            tool_flyout(app, ui, t, slot, *button, flyout_id, None);
        }
    }
}

/// A hairline between tool sections.
fn strip_divider(ui: &mut egui::Ui, t: &Tokens) {
    ui.add_space(4.0);
    let (r, _) = ui.allocate_exact_size(vec2(1.0, 26.0), Sense::hover());
    ui.painter().vline(r.center().x, r.y_range(), Stroke::new(1.0, t.separator));
    ui.add_space(4.0);
}

/// One tool slot: shows the slot's current or last-used tool (the same memory as the toolbar's
/// slot), a tap selects it.
fn tool_button(app: &mut PhotocraftApp, ui: &mut egui::Ui, t: &Tokens, slot_index: usize, slot: &[Tool], flyout_id: egui::Id) -> egui::Response {
    let key = egui::Id::unique(("tool-slot", slot_index));
    let tool = slot_tool(ui, app.ui.tool, slot, key);
    let selected = slot.contains(&app.ui.tool);
    let resp = icons::button_with_icon_size_tip(ui, icons::tool_icon(tool), TOOL_BUTTON, 22.0, selected, tl!(tool.label()), false);
    if slot.len() > 1 {
        super::paint_toolbar_flyout_indicator(ui, t, &resp);
    }
    // The release that ends a long press is a click too; it leaves the flyout open.
    let flyout_here = ui.data(|d| d.get_temp::<(usize, Rect)>(flyout_id)).is_some_and(|(open, _)| open == slot_index);
    if resp.clicked() && !flyout_here {
        crate::tool_memory::select(app, tool);
    }
    if resp.double_clicked() && tool == Tool::Hand {
        let _ = app.run("view.fitOnScreen", json!({}));
    }
    if resp.double_clicked() && tool == Tool::Zoom {
        let _ = app.run("view.actualPixels", json!({}));
    }
    resp
}

/// The press on `resp` has been held for [`HOLD`] without moving off (a scroll isn't a hold).
/// Before then it asks for a repaint at the moment the hold completes.
fn held(ui: &egui::Ui, resp: &egui::Response) -> bool {
    if !resp.is_pointer_button_down_on() {
        return false;
    }
    let (seconds, moved) = ui.input(|i| {
        let seconds = i.pointer.press_start_time().map(|t0| i.time - t0);
        let moved = i.pointer.press_origin().zip(i.pointer.hover_pos()).map_or(0.0, |(a, b)| a.distance(b));
        (seconds, moved)
    });
    let Some(seconds) = seconds else { return false };
    if moved > HOLD_SLOP {
        return false;
    }
    if seconds < HOLD {
        ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(HOLD - seconds));
        return false;
    }
    true
}

/// A slot's tools in a menu over its button, with touch-sized rows; a tap picks one.
fn tool_flyout(app: &mut PhotocraftApp, ui: &mut egui::Ui, t: &Tokens, slot: &[Tool], button: Rect, flyout_id: egui::Id, rail_left: Option<bool>) {
    let font = egui::FontId::proportional(15.0);
    let label_w = slot.iter().map(|it| ui.painter().layout_no_wrap(tl!(it.label()).to_string(), font.clone(), t.text).size().x).fold(0.0f32, f32::max);
    let screen = crate::duo::pane_near(ui.ctx(), ui.ctx().content_rect(), button.center());
    let width = (label_w + 64.0).max(200.0).min(screen.width() - 16.0).max(80.0);
    let rows = slot.len() as f32 * FLYOUT_ROW;
    let height = (rows + 10.0).min((screen.height() - 16.0).max(FLYOUT_ROW + 10.0));
    let area = menu_area(ui.ctx(), flyout_id.with("area"), button, vec2(width, height), rail_left).show(ui.ctx(), |ui| {
        egui::Frame::popup(ui.style()).inner_margin(egui::Margin::same(4)).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            egui::ScrollArea::vertical().max_height(height - 10.0).min_scrolled_height(height - 10.0).show(ui, |ui| {
                for &item in slot {
                    let (r, ir) = ui.allocate_exact_size(vec2(width - 8.0, FLYOUT_ROW), Sense::click());
                    let current = item == app.ui.tool;
                    if current {
                        ui.painter().rect_filled(r, t.radius_sm, t.accent_soft);
                    } else if ir.is_pointer_button_down_on() {
                        ui.painter().rect_filled(r, t.radius_sm, t.pressed);
                    }
                    let ink = if current { t.accent_text } else { t.icon };
                    icons::paint(ui, Rect::from_center_size(pos2(r.left() + 22.0, r.center().y), vec2(22.0, 22.0)), icons::tool_icon(item), 20.0, ink);
                    ui.painter().text(
                        pos2(r.left() + 44.0, r.center().y),
                        Align2::LEFT_CENTER,
                        tl!(item.label()),
                        font.clone(),
                        if current { t.accent_text } else { t.text },
                    );
                    ir.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, current, tl!(item.label())));
                    if ir.clicked() {
                        crate::tool_memory::select(app, item);
                        ui.data_mut(|d| d.remove::<(usize, Rect)>(flyout_id));
                    }
                }
            });
        });
    });
    let pressed_outside =
        ui.input(|i| i.pointer.any_pressed() && i.pointer.press_origin().is_some_and(|p| !area.response.rect.contains(p) && !button.contains(p)));
    if pressed_outside || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
        ui.data_mut(|d| d.remove::<(usize, Rect)>(flyout_id));
    }
}

/// Fades at the strip's ends where more tools are scrolled out of sight.
/// `offset` is the scroll offset from the left (in either direction), `content` and `visible`
/// the content's and the view's widths.
pub(super) fn edge_fades(ui: &egui::Ui, t: &Tokens, strip: Rect, offset: f32, content: f32, visible: f32) {
    const FADE: f32 = 22.0;
    let left = offset > 1.0;
    let right = offset + visible < content - 1.0;
    let p = ui.painter();
    let clear = Color32::from_rgba_premultiplied(0, 0, 0, 0);
    let fade = |r: Rect, from_left: bool| {
        let mut mesh = egui::Mesh::default();
        let (a, b) = if from_left { (t.chrome, clear) } else { (clear, t.chrome) };
        mesh.colored_vertex(r.left_top(), a);
        mesh.colored_vertex(r.right_top(), b);
        mesh.colored_vertex(r.right_bottom(), b);
        mesh.colored_vertex(r.left_bottom(), a);
        mesh.add_triangle(0, 1, 2);
        mesh.add_triangle(0, 2, 3);
        p.add(egui::Shape::mesh(mesh));
    };
    if left {
        fade(Rect::from_min_size(strip.min, vec2(FADE, strip.height())), true);
    }
    if right {
        fade(Rect::from_min_max(pos2(strip.right() - FADE, strip.top()), strip.max), false);
    }
}

// ----------------------------------------------------------------------------- colour chips

/// The foreground colour over the background one, as two round chips: a tap on either opens the
/// Color Picker for it, the arrow swaps them, and a long press offers Swap and Default Colors.
fn color_chips(app: &mut PhotocraftApp, ui: &mut egui::Ui, t: &Tokens, rect: Rect, rail_left: Option<bool>) {
    const R: f32 = 12.0;
    let c = rect.center();
    let fg = pos2(c.x - 7.0, c.y - 5.0);
    let bg = pos2(c.x + 7.0, c.y + 7.0);
    let p = ui.painter();
    let dot = |center: egui::Pos2, color: Color32| {
        p.circle_filled(center, R, color);
        p.circle_stroke(center, R - 0.5, Stroke::new(1.0, t.text.gamma_multiply(0.9)));
        p.circle_stroke(center, R + 0.5, Stroke::new(1.0, t.field_border));
    };
    dot(bg, c32(app.session.tools.background));
    p.circle_filled(fg, R + 2.0, t.chrome);
    dot(fg, c32(app.session.tools.foreground));
    let swap = Rect::from_min_size(pos2(rect.right() - 22.0, rect.top() + 5.0), vec2(20.0, 14.0));
    crate::widgets::swap_arrow::paint(p, swap.min, t.icon);

    let resp = ui.interact(rect, ui.scope_id().with("phone-color-chips"), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tl!("Foreground and background colors")));
    let menu_id = egui::Id::unique("phone-color-menu");
    if held(ui, &resp) {
        ui.data_mut(|d| d.insert_temp(menu_id, true));
    }
    let menu_open = ui.data(|d| d.get_temp::<bool>(menu_id)).unwrap_or(false);
    if resp.clicked() && !menu_open {
        let at = resp.interact_pointer_pos().unwrap_or(fg);
        if swap.expand(6.0).contains(at) {
            chip_command(app, "tools.swapColors");
        } else if at.distance(fg) <= R + 2.0 || at.distance(bg) > R + 2.0 {
            crate::color_picker_ui::open(app, "foreground");
        } else {
            crate::color_picker_ui::open(app, "background");
        }
    }
    if menu_open {
        color_menu(app, ui, t, rect, menu_id, rail_left);
    }
}

fn chip_command(app: &mut PhotocraftApp, id: &str) {
    if let Err(error) = app.run(id, json!({})) {
        app.ui.status = error;
        app.ui.status_error = true;
    }
}

/// The colour chips' long-press menu.
fn color_menu(app: &mut PhotocraftApp, ui: &mut egui::Ui, t: &Tokens, chips: Rect, menu_id: egui::Id, rail_left: Option<bool>) {
    let items: [(&str, &str); 4] =
        [("Swap Colors", "swap"), ("Default Colors", "default"), ("Foreground Color…", "foreground"), ("Background Color…", "background")];
    let font = egui::FontId::proportional(15.0);
    let width = 220.0;
    let size = vec2(width, items.len() as f32 * FLYOUT_ROW + 10.0);
    let anchor = if rail_left.is_some() { chips } else { Rect::from_min_size(chips.min, vec2(width, chips.height())) };
    let area = menu_area(ui.ctx(), menu_id.with("area"), anchor, size, rail_left).show(ui.ctx(), |ui| {
        egui::Frame::popup(ui.style()).inner_margin(egui::Margin::same(4)).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for (label, action) in items {
                let (r, ir) = ui.allocate_exact_size(vec2(width - 8.0, FLYOUT_ROW), Sense::click());
                if ir.is_pointer_button_down_on() {
                    ui.painter().rect_filled(r, t.radius_sm, t.pressed);
                }
                ui.painter().text(pos2(r.left() + 12.0, r.center().y), Align2::LEFT_CENTER, tl!(label), font.clone(), t.text);
                ir.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tl!(label)));
                if ir.clicked() {
                    ui.data_mut(|d| d.remove::<bool>(menu_id));
                    match action {
                        "swap" => chip_command(app, "tools.swapColors"),
                        "default" => chip_command(app, "tools.defaultColors"),
                        other => {
                            crate::color_picker_ui::open(app, other);
                        }
                    }
                }
            }
        });
    });
    let pressed_outside =
        ui.input(|i| i.pointer.any_pressed() && i.pointer.press_origin().is_some_and(|p| !area.response.rect.contains(p) && !chips.contains(p)));
    if pressed_outside || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
        ui.data_mut(|d| d.remove::<bool>(menu_id));
    }
}

// ----------------------------------------------------------------------------- panel tabs

/// The panel tabs: icon over label, spread over the width; a tap opens that panel group in the
/// sheet, or closes the sheet when the group is already in it.
fn tab_bar(app: &mut PhotocraftApp, ui: &mut egui::Ui, t: &Tokens) {
    let rect = ui.max_rect();
    let rtl = crate::direction::is_rtl();
    let w = rect.width() / TABS.len() as f32;
    let font = egui::FontId::proportional(10.5);
    for (i, (icon, name, sheet)) in TABS.iter().enumerate() {
        let slot = if rtl { TABS.len() - 1 - i } else { i };
        let r = Rect::from_min_size(pos2(rect.left() + w * slot as f32, rect.top()), vec2(w, rect.height()));
        let resp = ui.interact(r, ui.scope_id().with(("phone-tab", i)), Sense::click());
        let on = match sheet {
            Sheet::Group(group) => crate::panel_docking::rail_on(app, *group),
            Sheet::Panel(panel) => crate::panel_docking::sheet_shows(app, panel),
        };
        let pill = Rect::from_center_size(pos2(r.center().x, r.top() + 17.0), vec2(48.0f32.min(w - 6.0), 26.0));
        if on {
            ui.painter().rect_filled(pill, 13.0, t.accent_soft);
        } else if resp.is_pointer_button_down_on() {
            ui.painter().rect_filled(pill, 13.0, t.pressed);
        }
        let ink = if on { t.accent_text } else { t.text_dim };
        icons::paint(ui, Rect::from_center_size(pill.center(), vec2(20.0, 20.0)), icon, 19.0, ink);
        let label = tl!(*name);
        let galley = ui.painter().layout(label.to_string(), font.clone(), if on { t.text } else { t.text_dim }, w - 4.0);
        let text_pos = pos2(r.center().x - galley.size().x / 2.0, pill.bottom() + 3.0);
        ui.painter().galley(text_pos, galley, t.text);
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, label));
        if resp.clicked() {
            match sheet {
                Sheet::Group(group) => crate::panel_docking::rail_click(app, *group),
                Sheet::Panel(panel) => crate::panel_docking::sheet_toggle(app, panel),
            }
        }
    }
}

// ----------------------------------------------------------------------------- overlays

/// The zoom chip at the canvas's bottom-right: the zoom level; a tap fits the image on screen.
/// Returns its width (0 when no document is open).
fn zoom_chip(app: &mut PhotocraftApp, ctx: &egui::Context, t: &Tokens, canvas: Rect) -> f32 {
    let Some(zoom) = app.session.active_index().and_then(|i| app.ui.views.get(i)).map(|v| v.zoom) else { return 0.0 };
    if !zoom.is_finite() {
        return 0.0;
    }
    let text = format!("{}%", crate::canvas::fmt_zoom(zoom * 100.0));
    let mut tapped = false;
    let area = egui::Area::new(egui::Id::unique("phone-zoom-chip"))
        .order(egui::Order::Middle)
        .pivot(Align2::RIGHT_BOTTOM)
        .fixed_pos(canvas.right_bottom() - vec2(10.0, 10.0))
        .show(ctx, |ui| {
            let font = egui::FontId::proportional(13.0);
            let galley = ui.painter().layout_no_wrap(text.clone(), font, t.text);
            let size = vec2(galley.size().x + 40.0, 30.0);
            let (r, resp) = ui.allocate_exact_size(size, Sense::click());
            let fill = if resp.is_pointer_button_down_on() { t.pressed } else { t.chrome.gamma_multiply(0.92) };
            ui.painter().rect_filled(r, 15.0, fill);
            ui.painter().rect_stroke(r, 15.0, Stroke::new(1.0, t.card_border), StrokeKind::Inside);
            icons::paint(ui, Rect::from_center_size(pos2(r.left() + 16.0, r.center().y), vec2(16.0, 16.0)), ZOOM_ICON, 15.0, t.icon);
            ui.painter().galley(pos2(r.left() + 28.0, r.center().y - galley.size().y / 2.0), galley, t.text);
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, crate::i18n::fmt(tl!("Zoom {zoom}, fit on screen"), &[("zoom", &text)])));
            tapped = resp.clicked();
        });
    if tapped && let Err(error) = app.run("view.fitOnScreen", json!({})) {
        app.ui.status = error;
        app.ui.status_error = true;
    }
    area.response.rect.width()
}

/// The latest status message at the canvas's bottom-left, for a few seconds after it changes
/// (longer for errors); a tap dismisses it.
fn message_chip(app: &mut PhotocraftApp, ctx: &egui::Context, t: &Tokens, canvas: Rect, zoom_w: f32) {
    let seen_id = egui::Id::unique("phone-message-seen");
    let now = ctx.input(|i| i.time);
    let (seen, since) = ctx.data(|d| d.get_temp::<(String, f64)>(seen_id)).unwrap_or_default();
    let since = if seen == app.ui.status {
        since
    } else {
        ctx.data_mut(|d| d.insert_temp(seen_id, (app.ui.status.clone(), now)));
        now
    };
    let error = app.ui.status_error || app.ui.status.starts_with("Couldn");
    let shown_for = if error { ERROR_SECONDS } else { MESSAGE_SECONDS };
    let age = now - since;
    if app.ui.status.is_empty() || age >= shown_for {
        return;
    }
    ctx.request_repaint_after(std::time::Duration::from_secs_f64(shown_for - age));
    // Never wider than the screen, whatever the canvas rect says.
    let max_w = (canvas.width() - zoom_w - 30.0).min(ctx.content_rect().width() - 20.0).max(80.0);
    let mut dismissed = false;
    egui::Area::new(egui::Id::unique("phone-message-chip"))
        .order(egui::Order::Middle)
        .pivot(Align2::LEFT_BOTTOM)
        .fixed_pos(canvas.left_bottom() + vec2(10.0, -10.0))
        .show(ctx, |ui| {
            let font = egui::FontId::proportional(13.0);
            let ink = if error { t.warning } else { t.text };
            let galley = ui.painter().layout(app.ui.status.clone(), font, ink, max_w - 24.0);
            let size = vec2(galley.size().x + 24.0, (galley.size().y + 14.0).max(30.0));
            let (r, resp) = ui.allocate_exact_size(size, Sense::click());
            ui.painter().rect_filled(r, 15.0f32.min(size.y / 2.0), t.chrome.gamma_multiply(0.92));
            ui.painter().rect_stroke(r, 15.0f32.min(size.y / 2.0), Stroke::new(1.0, if error { t.warning } else { t.card_border }), StrokeKind::Inside);
            ui.painter().galley(pos2(r.left() + 12.0, r.center().y - galley.size().y / 2.0), galley, ink);
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, app.ui.status.clone()));
            dismissed = resp.clicked();
        });
    if dismissed {
        ctx.data_mut(|d| d.insert_temp(seen_id, (app.ui.status.clone(), f64::NEG_INFINITY)));
    }
}

#[cfg(test)]
#[path = "phone_bars_tests.rs"]
mod tests;
