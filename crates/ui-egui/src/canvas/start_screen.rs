use super::tabs::{open_on_double_click, paint_dots};
use super::{PhotocraftApp, Rect, Sense};

/// The Home screen's card is this wide when the canvas has room, and as wide as the canvas when it doesn't.
const HOME_CARD_WIDTH: f32 = 460.0;

/// Least space between a narrow canvas's edges and the Home screen's card.
const HOME_CARD_MARGIN: f32 = 12.0;

/// Least width of each of the Home screen's New document and Open buttons.
const HOME_BUTTON_WIDTH: f32 = 190.0;

/// Space between the Home screen's two buttons.
const HOME_BUTTON_GAP: f32 = 12.0;

pub(super) fn start_screen(app: &mut PhotocraftApp, ui: &mut egui::Ui) {
    let t = crate::theme::Tokens::get(ui.ctx());
    let area = ui.available_rect_before_wrap();
    paint_dots(ui, area, app.session.prefs().interface.show_canvas_dots);
    open_on_double_click(app, ui, area);
    // A phone or tablet gets the touch Home screen: Photos first, recent work as pictures.
    if app.ui.compact || app.ui.touch || app.services.photos {
        super::home_touch::touch_home(app, ui, area);
        return;
    }
    // File › Open Recent, newest first (on the web there are no paths to reopen).
    let show_recent = app.session.prefs().interface.show_home_recent_files;
    let recent: Vec<String> =
        if cfg!(target_arch = "wasm32") || !show_recent { Vec::new() } else { app.ui.recent_files.iter().take(HOME_RECENT).cloned().collect() };
    let recent_h = if recent.is_empty() { 0.0 } else { 34.0 + recent.len() as f32 * HOME_RECENT_ROW };
    // A tiling window manager can give the canvas less room than the card wants: shrink the card
    // to fit, and stack the buttons when they don't fit side by side.
    // A phone has no keyboard to press the shortcuts on.
    let (new_label, open_label) = if app.ui.compact {
        (tl!("New document…").to_string(), tl!("Open…").to_string())
    } else {
        (crate::shortcuts::command_label(app, "New document…", "file.new"), crate::shortcuts::command_label(app, "Open…", "file.open"))
    };
    let card_width = HOME_CARD_WIDTH.min(area.width() - 2.0 * HOME_CARD_MARGIN).max(0.0);
    let title = home_title(ui, card_width);
    let button_width = HOME_BUTTON_WIDTH.max(crate::widgets::button_width(ui, &[&new_label, &open_label]));
    let side_by_side = 2.0 * button_width + HOME_BUTTON_GAP <= card_width;
    // Stacked buttons take one more row.
    let stacked_h = if side_by_side { 0.0 } else { 44.0 };
    let stacked_title_h = if title.stacked { title.by.size().y + 2.0 } else { 0.0 };
    let card = Rect::from_center_size(area.center(), egui::vec2(card_width, 330.0 + recent_h + stacked_h + stacked_title_h));
    ui.scope_builder(egui::UiBuilder::new().max_rect(card), |ui| {
        ui.vertical_centered(|ui| {
            show_home_title(ui, title, card.width());
            ui.add_space(6.0);
            ui.add(egui::Label::new(egui::RichText::new(tl!("Create a new document or open an existing file.")).color(t.text_dim).size(14.0)).wrap());
            ui.add_space(22.0);
            let (mut new_clicked, mut open_clicked) = (false, false);
            if side_by_side {
                ui.horizontal(|ui| {
                    ui.add_space(((card.width() - 2.0 * button_width - HOME_BUTTON_GAP) / 2.0).max(0.0));
                    ui.spacing_mut().item_spacing.x = HOME_BUTTON_GAP;
                    new_clicked = crate::widgets::primary_button(ui, &new_label, button_width).clicked();
                    open_clicked = crate::widgets::secondary_button(ui, &open_label, button_width).clicked();
                });
            } else {
                new_clicked = crate::widgets::primary_button(ui, &new_label, button_width).clicked();
                ui.add_space(HOME_BUTTON_GAP);
                open_clicked = crate::widgets::secondary_button(ui, &open_label, button_width).clicked();
            }
            if new_clicked {
                let fields = app.new_document_fields();
                app.ui.open_dialog(crate::state::DialogKind::NewDocument, fields);
            }
            if open_clicked {
                let _ = app.open_dialog_file();
            }
            ui.add_space(22.0);
            let msg = start_screen_drop_hint(app);
            let g = ui.painter().layout_no_wrap(msg.to_string(), egui::FontId::proportional(12.5), t.text_faint);
            if g.size().x + 24.0 <= card.width() {
                ui.horizontal(|ui| {
                    ui.add_space(((card.width() - g.size().x - 24.0) / 2.0).max(0.0));
                    let (r, _) = ui.allocate_exact_size(egui::vec2(18.0, 18.0), Sense::hover());
                    crate::icons::paint(ui, r, "image", 15.0, t.text_faint);
                    ui.label(egui::RichText::new(msg).color(t.text_faint));
                });
            } else {
                ui.add(egui::Label::new(egui::RichText::new(msg).color(t.text_faint)).wrap());
            }
            if !recent.is_empty() {
                ui.add_space(22.0);
                home_recent(app, ui, &recent);
            }
            ui.add_space(26.0);
            crate::links::discord_button(app, ui, 190.0);
            ui.add_space(10.0);
            crate::links::link_row(app, ui);
        });
    });
}

/// Paints the Home title and its byline, centred in a column `width` points wide.
pub(super) fn show_home_title(ui: &mut egui::Ui, title: HomeTitle, width: f32) {
    let t = crate::theme::Tokens::get(ui.ctx());
    let HomeTitle { title, by, stacked } = title;
    let name = |resp: egui::Response, text: &str| resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, text));
    if stacked {
        let (r, resp) = ui.allocate_exact_size(title.size(), Sense::hover());
        name(resp, title.text());
        ui.painter().galley(r.min, title, t.text);
        let (r2, resp) = ui.allocate_exact_size(by.size(), Sense::hover());
        name(resp, by.text());
        ui.painter().galley(r2.min, by, t.text_faint);
    } else {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            let total = title.size().x + by.size().x + HOME_TITLE_GAP;
            ui.add_space(((width - total) / 2.0).max(0.0));
            let (r, resp) = ui.allocate_exact_size(title.size(), Sense::hover());
            name(resp, title.text());
            let by_h = by.size().y;
            ui.painter().galley(r.min, title, t.text);
            ui.add_space(HOME_TITLE_GAP);
            let (r2, resp) = ui.allocate_exact_size(egui::vec2(by.size().x, r.height()), Sense::hover());
            name(resp, by.text());
            ui.painter().galley(egui::pos2(r2.left(), r.bottom() - by_h - 8.0), by, t.text_faint);
        });
    }
}

/// The Home screen title's full size, and the least it shrinks to before the byline moves below it.
const HOME_TITLE_SIZE: f32 = 38.0;
const HOME_TITLE_MIN_SIZE: f32 = 28.0;

/// Space between the title and its byline when they share a row.
const HOME_TITLE_GAP: f32 = 10.0;

/// The Home screen's title and byline, laid out for the card's width.
pub(super) struct HomeTitle {
    pub(super) title: std::sync::Arc<egui::Galley>,
    pub(super) by: std::sync::Arc<egui::Galley>,
    /// The byline sits under the title rather than beside it.
    pub(super) stacked: bool,
}

/// Lays the title out at full size when it fits beside its byline; otherwise shrinks it
/// (down to [`HOME_TITLE_MIN_SIZE`]) to fit, and if it still doesn't, puts the byline under it
/// and shrinks the title to the card's width. A phone is narrower than the full-size row.
pub(super) fn home_title(ui: &egui::Ui, width: f32) -> HomeTitle {
    let t = crate::theme::Tokens::get(ui.ctx());
    let painter = ui.painter();
    let layout = |size: f32| painter.layout_no_wrap(tl!("PhotoCraft").into(), crate::theme::semibold(size), t.text);
    let by = painter.layout_no_wrap(tl!("open source").into(), egui::FontId::proportional(13.0), t.text_faint);
    let full = layout(HOME_TITLE_SIZE);
    let beside = width - by.size().x - HOME_TITLE_GAP;
    let title_w = full.size().x.max(1.0);
    if title_w <= beside {
        return HomeTitle { title: full, by, stacked: false };
    }
    let fit = HOME_TITLE_SIZE * beside / title_w;
    if fit >= HOME_TITLE_MIN_SIZE {
        return HomeTitle { title: layout(fit.floor()), by, stacked: false };
    }
    let alone = (HOME_TITLE_SIZE * width / title_w).floor().clamp(12.0, HOME_TITLE_SIZE);
    HomeTitle { title: layout(alone), by, stacked: true }
}

/// A phone's or tablet's window is the whole screen, so its hint leads with Files; Wayland has no
/// native file drops (winit 0.30, #386), so the hint offers File › Open and paste.
pub(super) fn start_screen_drop_hint(app: &PhotocraftApp) -> std::borrow::Cow<'static, str> {
    if app.ui.compact || app.ui.touch {
        tl!("Open a photo or PSD from Files, or drag one in from another app.").into()
    } else if app.services.is_wayland {
        crate::i18n::fmt(tl!("Use File › Open, or paste a copied image with {paste}."), &[("paste", &crate::notices::paste_hint(app))]).into()
    } else {
        tl!("Drop an image or PSD anywhere to open it.").into()
    }
}

/// Recent files listed on the Home screen.
const HOME_RECENT: usize = 6;

/// Height of one Home-screen recent-file row.
const HOME_RECENT_ROW: f32 = 30.0;

/// The Home screen's "Recent" list: file name, its folder on the right, click to open. The
/// hovered row shows a × that takes it off the list, and right-click offers Remove from Recent
/// and Clear Recent Files (#2691).
fn home_recent(app: &mut PhotocraftApp, ui: &mut egui::Ui, recent: &[String]) {
    let t = crate::theme::Tokens::get(ui.ctx());
    let width = 380.0;
    ui.horizontal(|ui| {
        // Line the heading up with the file icons.
        ui.add_space(((ui.available_width() - width) / 2.0).max(0.0) + 8.0);
        ui.label(egui::RichText::new(tl!("Recent")).font(crate::theme::semibold(12.5)).color(t.text_dim));
    });
    ui.add_space(4.0);
    let mut open = None;
    let mut remove = None;
    let mut clear = false;
    for path in recent {
        let name = crate::file_open::display_name(path);
        let folder = std::path::Path::new(path).parent().map(|d| d.to_string_lossy().into_owned()).unwrap_or_default();
        let (row, resp) = ui.allocate_exact_size(egui::vec2(width, HOME_RECENT_ROW), Sense::click());
        // The × sits on top of the row, so the row counts as hovered while the pointer is on it.
        let hovered = ui.rect_contains_pointer(row);
        if hovered {
            ui.painter().rect_filled(row, t.radius_sm, t.hover);
        }
        let close = Rect::from_center_size(egui::pos2(row.right() - 16.0, row.center().y), egui::vec2(22.0, 22.0));
        let right = if hovered { close.left() - 4.0 } else { row.right() - 10.0 };
        let icon = Rect::from_center_size(egui::pos2(row.left() + 16.0, row.center().y), egui::vec2(16.0, 16.0));
        crate::icons::paint(ui, icon, "file", 14.0, t.text_dim);
        let x = row.left() + 32.0;
        let name_g = crate::tab_strip::elided(ui, &name, egui::FontId::proportional(12.5), t.text, 170.0);
        let name_w = name_g.size().x;
        ui.painter().galley(egui::pos2(x, row.center().y - name_g.size().y / 2.0), name_g, t.text);
        let folder_max = (right - (x + name_w + 14.0)).max(0.0);
        if folder_max > 20.0 && !folder.is_empty() {
            let fg = crate::tab_strip::elided(ui, &folder, egui::FontId::proportional(11.5), t.text_faint, folder_max);
            ui.painter().galley(egui::pos2(right - fg.size().x, row.center().y - fg.size().y / 2.0), fg, t.text_faint);
        }
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &name));
        let resp = resp.on_hover_text(path).on_hover_cursor(egui::CursorIcon::PointingHand);
        if hovered {
            let x = ui.interact(close, resp.id.with("remove"), Sense::click());
            let label = crate::i18n::fmt(tl!("Remove {name} from Recent"), &[("name", &name)]);
            x.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &label));
            let color = crate::icons::button_chrome(ui, close, false, x.hovered());
            crate::icons::paint(ui, close, "x", 12.0, color);
            if x.on_hover_text(tl!("Remove from Recent")).clicked() {
                remove = Some(path.clone());
            }
        }
        if resp.clicked() && remove.is_none() {
            open = Some(path.clone());
        }
        resp.context_menu(|ui| {
            if ui.button(tl!("Remove from Recent")).clicked() {
                remove = Some(path.clone());
                ui.close();
            }
            if ui.button(tl!("Clear Recent Files")).clicked() {
                clear = true;
                ui.close();
            }
        });
    }
    if clear {
        app.clear_recent();
    } else if let Some(path) = remove {
        app.remove_recent(&path);
    }
    if let Some(path) = open
        && let Err(e) = app.open_path(&path)
    {
        app.open_failed(&crate::file_open::display_name(&path), &e);
    }
}
