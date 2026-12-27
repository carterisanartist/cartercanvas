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

/// The bottom bars: the tool strip over the panel tabs.
pub fn phone_bars(app: &mut PhotocraftApp, ui: &mut egui::Ui) {
    let t = Tokens::get(ui.ctx());
    egui::Panel::bottom("phone-bars").exact_size(phone_bars_height()).resizable(false).frame(egui::Frame::NONE.fill(t.chrome)).show(ui, |ui| {
        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
        let full = ui.max_rect();
        ui.painter().hline(full.x_range(), full.top() + 0.5, Stroke::new(1.0, t.separator));
        // A partial fold splits the bar. Keep the tools and tabs on the larger side of the crease.
        let clear = crate::fold_layout::clear_of_fold(full, app.ui.fold);
        let tools = Rect::from_min_size(pos2(clear.left(), clear.top() + 1.0), vec2(clear.width(), TOOL_ROW));
        let tabs = Rect::from_min_max(pos2(clear.left(), tools.bottom()), clear.max);
        ui.scope_builder(UiBuilder::new().max_rect(tools), |ui| tool_strip(app, ui, &t));
        ui.scope_builder(UiBuilder::new().max_rect(tabs), |ui| tab_bar(app, ui, &t));
    });
}

/// The chips over the canvas `canvas` (last laid out by the document area): zoom at the
/// bottom-right, the latest status message at the bottom-left. Both give way to the sheet.
pub fn phone_overlays(app: &mut PhotocraftApp, ctx: &egui::Context) {
    let canvas = app.last_canvas_rect;
    if !phone(app) || crate::panel_docking::sheet_open(app) || !canvas.is_finite() || canvas.width() < 120.0 || canvas.height() < 80.0 {
        return;
    }
    let t = Tokens::get(ctx);
    let zoom_w = if home_over_documents(app) { 0.0 } else { zoom_chip(app, ctx, &t, canvas) };
    message_chip(app, ctx, &t, canvas, zoom_w);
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
    color_chips(app, ui, t, chips);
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
            tool_flyout(app, ui, t, slot, *button, flyout_id);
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
fn tool_flyout(app: &mut PhotocraftApp, ui: &mut egui::Ui, t: &Tokens, slot: &[Tool], button: Rect, flyout_id: egui::Id) {
    let font = egui::FontId::proportional(15.0);
    let label_w = slot.iter().map(|it| ui.painter().layout_no_wrap(tl!(it.label()).to_string(), font.clone(), t.text).size().x).fold(0.0f32, f32::max);
    let screen = ui.ctx().content_rect();
    let width = (label_w + 64.0).max(200.0).min(screen.width() - 16.0);
    let x = button.center().x.clamp(screen.left() + 8.0 + width / 2.0, (screen.right() - 8.0 - width / 2.0).max(screen.left() + 8.0 + width / 2.0));
    let area = egui::Area::new(flyout_id.with("area")).order(egui::Order::Foreground).pivot(Align2::CENTER_BOTTOM).fixed_pos(pos2(x, button.top() - 6.0)).show(
        ui.ctx(),
        |ui| {
            egui::Frame::popup(ui.style()).inner_margin(egui::Margin::same(4)).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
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
        },
    );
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
fn color_chips(app: &mut PhotocraftApp, ui: &mut egui::Ui, t: &Tokens, rect: Rect) {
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
        color_menu(app, ui, t, rect, menu_id);
    }
}

fn chip_command(app: &mut PhotocraftApp, id: &str) {
    if let Err(error) = app.run(id, json!({})) {
        app.ui.status = error;
        app.ui.status_error = true;
    }
}

/// The colour chips' long-press menu.
fn color_menu(app: &mut PhotocraftApp, ui: &mut egui::Ui, t: &Tokens, chips: Rect, menu_id: egui::Id) {
    let items: [(&str, &str); 4] =
        [("Swap Colors", "swap"), ("Default Colors", "default"), ("Foreground Color…", "foreground"), ("Background Color…", "background")];
    let font = egui::FontId::proportional(15.0);
    let width = 220.0;
    let screen = ui.ctx().content_rect();
    let x = chips.left().clamp(screen.left() + 8.0, (screen.right() - 8.0 - width).max(screen.left() + 8.0));
    let area = egui::Area::new(menu_id.with("area")).order(egui::Order::Foreground).pivot(Align2::LEFT_BOTTOM).fixed_pos(pos2(x, chips.top() - 6.0)).show(
        ui.ctx(),
        |ui| {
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
        },
    );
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
