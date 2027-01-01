//! The Home screen on a phone or tablet: one big button for the thing most people came to do
//! (edit a photo from the library, or start a canvas where there's no library), the other ways
//! in beside it, and recent work as pictures to tap. It scrolls rather than clipping when the
//! screen is short (landscape phone, keyboard up), and holds no hover-only controls: long-press a
//! recent picture for Remove from Recent and Clear Recent Files.

use super::start_screen::{home_title, start_screen_drop_hint};
use super::{PhotocraftApp, Rect, Sense};

/// The column is this wide at most (a tablet), and the screen's width less the margins on a phone.
const MAX_WIDTH: f32 = 520.0;

/// Least space between the screen's edges and the column.
const MARGIN: f32 = 16.0;

/// Height of the big Photos (or New) button and of the row of buttons under it.
const PRIMARY_H: f32 = 64.0;
const SECONDARY_H: f32 = 50.0;

/// Space between buttons and between recent pictures.
const GAP: f32 = 12.0;

/// Smallest recent picture, so a name under it stays readable and the tap target generous.
const TILE_MIN: f32 = 96.0;

/// Height of the name under a recent picture.
const TILE_NAME_H: f32 = 24.0;

/// Recent pictures listed (three rows on a phone).
const RECENT: usize = 9;

/// What the Home screen's buttons ask for.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Action {
    Photos,
    Files,
    New,
    /// A blank canvas at this pixel size, from the library side of a wide Home.
    Sized(u32, u32),
}

pub(super) fn touch_home(app: &mut PhotocraftApp, ui: &mut egui::Ui, area: Rect) {
    let mut action = None;
    match split_home(ui.ctx(), area) {
        // A fold, or a wide screen: the ways in on one side, recent work on the other.
        Some((first, second)) => {
            let short = first.height() < 420.0;
            column(ui, first, "touch-home", false, |ui, width| action = column_contents(app, ui, width, false, short));
            column(ui, second, "touch-home-recent", false, |ui, width| {
                if let Some(chosen) = recent_contents(app, ui, width, 0.0, true) {
                    action = Some(chosen);
                }
            });
        }
        None => column(ui, area, "touch-home", true, |ui, width| action = column_contents(app, ui, width, true, false)),
    }
    let asked = match action {
        Some(Action::Photos) => app.open_from_photos(),
        Some(Action::Files) => app.open_dialog_file(),
        Some(Action::New) => {
            let fields = app.new_document_fields();
            app.ui.open_dialog(crate::state::DialogKind::NewDocument, fields);
            Ok(serde_json::Value::Null)
        }
        Some(Action::Sized(width, height)) => app.run("file.new", serde_json::json!({ "width": width, "height": height })),
        None => Ok(serde_json::Value::Null),
    };
    if let Err(e) = asked {
        app.ui.status = e;
        app.ui.status_error = true;
    }
}

fn column(ui: &mut egui::Ui, area: Rect, salt: &str, center: bool, contents: impl FnOnce(&mut egui::Ui, f32)) {
    let width = MAX_WIDTH.min(area.width() - 2.0 * MARGIN).max(0.0);
    let height_id = ui.scope_id().with((salt, "height"));
    let last_height: f32 = ui.ctx().data(|d| d.get_temp(height_id)).unwrap_or(0.0);
    ui.scope_builder(egui::UiBuilder::new().max_rect(area), |ui| {
        ui.set_clip_rect(ui.clip_rect().intersect(area));
        egui::ScrollArea::vertical().id_salt(salt).auto_shrink([false, false]).show(ui, |ui| {
            // A phone centres the column when it fits. A fold starts each side at the top, so
            // the two halves read as one screen rather than two floating cards.
            let margin = if area.height() < 420.0 { 8.0 } else { MARGIN };
            let lead = if center { ((area.height() - last_height) / 2.0).max(margin) } else { margin.max(12.0) };
            ui.add_space(lead);
            let column = ui.horizontal(|ui| {
                ui.add_space(((area.width() - width) / 2.0).max(0.0));
                ui.vertical(|ui| {
                    ui.set_width(width);
                    contents(ui, width);
                })
                .response
                .rect
                .height()
            });
            ui.add_space(margin);
            let h = column.inner;
            if (h - last_height).abs() > 0.5 {
                ui.ctx().data_mut(|d| d.insert_temp(height_id, h));
                ui.ctx().request_repaint();
            }
        });
    });
}

fn column_contents(app: &mut PhotocraftApp, ui: &mut egui::Ui, width: f32, with_recent: bool, short: bool) -> Option<Action> {
    let t = crate::theme::Tokens::get(ui.ctx());
    let photos = app.services.photos;
    let mut action = None;
    ui.vertical_centered(|ui| {
        let title = home_title(ui, width);
        let (r, resp) = ui.allocate_exact_size(title.title.size(), egui::Sense::hover());
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, title.title.text()));
        ui.painter().galley(r.min, title.title, t.text);
        ui.add_space(6.0);
        let subtitle = if photos {
            tl!("Edit a photo, start something new, or pick up where you left off.")
        } else {
            tl!("Create a new document or open an existing file.")
        };
        ui.add(egui::Label::new(egui::RichText::new(subtitle).color(t.text_dim).size(15.0)).wrap());
    });
    ui.add_space(if short { 12.0 } else { 22.0 });
    let (primary, row): (_, &[(Action, &str, &str)]) = if photos {
        (
            (Action::Photos, "image", tl!("Choose a Photo"), tl!("From your photo library")),
            &[(Action::Files, "folder-open", tl!("Files")), (Action::New, "file-plus", tl!("New Canvas"))],
        )
    } else {
        ((Action::New, "file-plus", tl!("New document…"), tl!("A blank canvas at any size")), &[(Action::Files, "folder-open", tl!("Open…"))])
    };
    let (kind, icon, label, detail) = primary;
    let (primary_h, secondary_h) = if short { (56.0, 44.0) } else { (PRIMARY_H, SECONDARY_H) };
    if big_button(ui, icon, label, Some(detail), egui::vec2(width, primary_h), true).clicked() {
        action = Some(kind);
    }
    ui.add_space(GAP);
    let n = row.len().max(1) as f32;
    let each = ((width - GAP * (n - 1.0)) / n).max(0.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = GAP;
        for (kind, icon, label) in row {
            if big_button(ui, icon, label, None, egui::vec2(each, secondary_h), false).clicked() {
                action = Some(*kind);
            }
        }
    });
    ui.add_space(if short { 8.0 } else { 14.0 });
    ui.vertical_centered(|ui| {
        let hint = if photos {
            std::borrow::Cow::Borrowed(tl!("Files has your PSDs and other documents. You can also drag a picture in from another app."))
        } else {
            start_screen_drop_hint(app)
        };
        ui.add(egui::Label::new(egui::RichText::new(hint).color(t.text_faint).size(12.5)).wrap());
    });
    if with_recent && let Some(chosen) = recent_contents(app, ui, width, 26.0, false) {
        action = Some(chosen);
    }
    action
}

/// A fold, or a screen wider than it is tall and at least 640 pt across: start on the left,
/// recent work on the right. A phone held upright stays one column.
fn split_home(ctx: &egui::Context, area: Rect) -> Option<(Rect, Rect)> {
    if let Some(panes) = crate::duo::panes(ctx, area) {
        return Some(panes);
    }
    if area.width() < 640.0 || area.width() <= area.height() {
        return None;
    }
    let mid = area.center().x;
    Some((
        Rect::from_min_max(area.min, egui::pos2(mid, area.max.y)),
        Rect::from_min_max(egui::pos2(mid, area.min.y), area.max),
    ))
}

fn recent_contents(app: &mut PhotocraftApp, ui: &mut egui::Ui, width: f32, gap: f32, beside: bool) -> Option<Action> {
    let show_recent = app.session.prefs().interface.show_home_recent_files;
    let recent: Vec<String> =
        if cfg!(target_arch = "wasm32") || !show_recent { Vec::new() } else { app.ui.recent_files.iter().take(RECENT).cloned().collect() };
    let mut links_gap = gap;
    let mut action = None;
    if !recent.is_empty() {
        ui.add_space(gap);
        recent_grid(app, ui, &recent, width);
        links_gap = 26.0;
    } else if beside {
        // The other side of a fold is the library. Until something has been opened, it offers
        // the canvas sizes people start with, so the screen is not a caption in an empty half.
        let t = crate::theme::Tokens::get(ui.ctx());
        ui.add_space(8.0);
        ui.label(egui::RichText::new(tl!("Start a canvas")).color(t.text).size(18.0).strong());
        ui.add_space(8.0);
        for (label, detail, canvas_w, canvas_h) in [
            (tl!("Square"), tl!("1080 × 1080"), 1080, 1080),
            (tl!("Story"), tl!("1080 × 1920"), 1080, 1920),
            (tl!("Photo"), tl!("1080 × 1350"), 1080, 1350),
        ] {
            if big_button(ui, "file-plus", label, Some(detail), egui::vec2(width, 56.0), false).clicked() {
                action = Some(Action::Sized(canvas_w, canvas_h));
            }
            ui.add_space(8.0);
        }
        ui.add_space(4.0);
        ui.add(egui::Label::new(egui::RichText::new(tl!("Photos and canvases you open show up here.")).color(t.text_dim).size(15.0)).wrap());
        links_gap = 26.0;
    }
    ui.add_space(links_gap);
    crate::links::link_row(app, ui);
    action
}

/// A large rounded button: an icon and a label (and on the primary button a line of detail
/// under it), sized for a thumb.
fn big_button(ui: &mut egui::Ui, icon: &str, label: &str, detail: Option<&str>, size: egui::Vec2, primary: bool) -> egui::Response {
    let t = crate::theme::Tokens::get(ui.ctx());
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    if !ui.is_rect_visible(rect) {
        return resp;
    }
    let (fill, fg) = if primary { (t.primary_bg, t.primary_text) } else { (t.field, t.text) };
    let fill = if resp.is_pointer_button_down_on() {
        fill.gamma_multiply(0.8)
    } else if resp.hovered() && !crate::theme::touch(ui.ctx()) {
        fill.gamma_multiply(0.92)
    } else {
        fill
    };
    let stroke = if primary { egui::Stroke::NONE } else { egui::Stroke::new(1.0, t.field_border) };
    ui.painter().rect(rect, t.radius_lg, fill, stroke, egui::StrokeKind::Inside);
    let font = crate::theme::semibold(if primary { 17.0 } else { 15.0 });
    let name = ui.painter().layout_no_wrap(label.to_string(), font, fg);
    let icon_side = if primary { 26.0 } else { 20.0 };
    match detail {
        Some(detail) => {
            let small = crate::tab_strip::elided(ui, detail, egui::FontId::proportional(12.5), fg.gamma_multiply(0.8), (rect.width() - 76.0).max(0.0));
            let at = Rect::from_center_size(egui::pos2(rect.left() + 34.0, rect.center().y), egui::vec2(icon_side, icon_side));
            crate::icons::paint(ui, at, icon, icon_side, fg);
            let x = rect.left() + 62.0;
            let total = name.size().y + 2.0 + small.size().y;
            let top = rect.center().y - total / 2.0;
            let small_y = top + name.size().y + 2.0;
            ui.painter().galley(egui::pos2(x, top), name, fg);
            ui.painter().galley(egui::pos2(x, small_y), small, fg);
        }
        None => {
            let total = icon_side + 8.0 + name.size().x;
            let left = rect.center().x - total.min(rect.width() - 16.0) / 2.0;
            let at = Rect::from_min_size(egui::pos2(left, rect.center().y - icon_side / 2.0), egui::vec2(icon_side, icon_side));
            crate::icons::paint(ui, at, icon, icon_side, fg);
            ui.painter().galley(egui::pos2(at.right() + 8.0, rect.center().y - name.size().y / 2.0), name, fg);
        }
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// The column count and picture side for recent work `width` points wide: as many pictures of
/// at least [`TILE_MIN`] as fit, two to four a row.
pub(super) fn grid(width: f32) -> (usize, f32) {
    let cols = (((width + GAP) / (TILE_MIN + GAP)).floor() as usize).clamp(2, 4);
    let side = ((width - GAP * (cols as f32 - 1.0)) / cols as f32).max(1.0);
    (cols, side)
}

/// Recent work as a grid of pictures; tap to open, long-press (or right-click) for Remove from
/// Recent and Clear Recent Files.
fn recent_grid(app: &mut PhotocraftApp, ui: &mut egui::Ui, recent: &[String], width: f32) {
    let t = crate::theme::Tokens::get(ui.ctx());
    ui.label(egui::RichText::new(tl!("Recent")).font(crate::theme::semibold(15.0)).color(t.text));
    ui.add_space(8.0);
    let (cols, side) = grid(width);
    let mut open = None;
    let mut remove = None;
    let mut clear = false;
    for row in recent.chunks(cols) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = GAP;
            for path in row {
                let resp = recent_tile(app, ui, path, side);
                if resp.clicked() {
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
        });
        ui.add_space(GAP);
    }
    if clear {
        app.clear_recent();
    } else if let Some(path) = remove {
        app.remove_recent(&path);
    } else if let Some(path) = open {
        let name = crate::file_open::display_name(&path);
        // A file deleted in the Files app leaves a picture that can't open: take it off rather
        // than leave it there to fail again.
        if !cfg!(target_arch = "wasm32") && !std::path::Path::new(&path).exists() {
            app.remove_recent(&path);
            app.ui.status = crate::i18n::fmt(tl!("{name} is no longer on this device, so it was taken off Recent."), &[("name", &name)]);
            app.ui.status_error = true;
        } else if let Err(e) = app.open_path(&path) {
            app.open_failed(&name, &e);
        }
    }
}

/// One recent file: its picture filling a rounded square (or its kind, when no picture was
/// stored), with the name under it.
fn recent_tile(app: &mut PhotocraftApp, ui: &mut egui::Ui, path: &str, side: f32) -> egui::Response {
    let t = crate::theme::Tokens::get(ui.ctx());
    let name = crate::file_open::display_name(path);
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(side, side + TILE_NAME_H), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &name));
    if !ui.is_rect_visible(rect) {
        return resp;
    }
    let pic = Rect::from_min_size(rect.min, egui::vec2(side, side));
    ui.painter().rect(pic, t.radius_lg, t.field, egui::Stroke::new(1.0, t.field_border), egui::StrokeKind::Inside);
    match app.recent_thumbnail(ui.ctx(), path) {
        Some((tex, size)) => {
            egui::Image::from_texture(egui::load::SizedTexture::new(tex, size)).uv(cover_uv(size)).corner_radius(t.radius_lg).paint_at(ui, pic);
        }
        None => {
            let icon = Rect::from_center_size(pic.center() - egui::vec2(0.0, 10.0), egui::vec2(32.0, 32.0));
            crate::icons::paint(ui, icon, "file", 30.0, t.text_dim);
            let ext = std::path::Path::new(path).extension().map(|e| e.to_string_lossy().to_uppercase()).unwrap_or_default();
            if !ext.is_empty() {
                let g = crate::tab_strip::elided(ui, &ext, crate::theme::semibold(12.0), t.text_dim, side - 12.0);
                ui.painter().galley(egui::pos2(pic.center().x - g.size().x / 2.0, icon.bottom() + 6.0), g, t.text_dim);
            }
        }
    }
    if resp.is_pointer_button_down_on() {
        ui.painter().rect_filled(pic, t.radius_lg, t.pressed.gamma_multiply(0.5));
    }
    let g = crate::tab_strip::elided(ui, &name, egui::FontId::proportional(12.5), t.text, side);
    ui.painter().galley(egui::pos2(rect.center().x - g.size().x / 2.0, pic.bottom() + 5.0), g, t.text);
    resp.on_hover_text(path)
}

/// The part of a `size` picture that fills a square without stretching: its centre square.
pub(super) fn cover_uv(size: egui::Vec2) -> Rect {
    let (w, h) = (size.x.max(1.0), size.y.max(1.0));
    if w >= h {
        let k = h / w;
        Rect::from_min_max(egui::pos2((1.0 - k) / 2.0, 0.0), egui::pos2((1.0 + k) / 2.0, 1.0))
    } else {
        let k = w / h;
        Rect::from_min_max(egui::pos2(0.0, (1.0 - k) / 2.0), egui::pos2(1.0, (1.0 + k) / 2.0))
    }
}
