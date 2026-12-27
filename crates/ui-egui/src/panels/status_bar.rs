use super::{PhotocraftApp, RichText, Tokens, label, vec2, widgets};

// ----------------------------------------------------------------------------- status bar

/// The status bar's height and the height of the controls in it (zoom field, Fit), which leaves
/// them an even margin above and below inside the bar (#2823).
pub fn status_bar_heights(t: &Tokens) -> (f32, f32) {
    if t.pro { (24.0, 18.0) } else { (30.0, 22.0) }
}

pub fn status_bar(app: &mut PhotocraftApp, ui: &mut egui::Ui) {
    let t = Tokens::get(ui.ctx());
    egui::Panel::bottom("status_bar")
        .exact_size(status_bar_heights(&t).0)
        .frame(egui::Frame::NONE.fill(t.chrome).inner_margin(egui::Margin::symmetric(10, 0)))
        .show(ui, |ui| crate::fold_layout::with_controls(ui, app.ui.fold, |ui| {
            let control_h = status_bar_heights(&t).1;
            // Read from the right in a right-to-left UI, with the trailing group at the left.
            crate::direction::horizontal_centered(ui, |ui| {
                if t.pro {
                    crate::chrome_ui::status_bar_pro(app, ui);
                    // Background job progress with Cancel, at the far end (#210).
                    ui.with_layout(crate::direction::trailing(), |ui| {
                        crate::jobs_ui::status_progress(app, ui);
                        crate::background_redraw::status(app, ui);
                        crate::chrome_ui::render_path_status(app, ui);
                    });
                    return;
                }
                let trailing_id = ui.scope_id().with("status-trailing-width");
                let reserve = ui.data(|d| d.get_temp::<f32>(trailing_id)).unwrap_or(0.0);
                if let (Some(st), Some(i)) = (app.session.active(), app.session.active_index()) {
                    let (w, h, mode, bits, layers) =
                        (st.doc.size.width, st.doc.size.height, crate::canvas::mode_label(&st.doc), st.doc.depth.bits(), st.doc.layer_count());
                    let mut pct = app.ui.views[i].zoom * 100.0;
                    if widgets::compact_wrapping_value_field(ui, &mut pct, crate::zoom_levels::percent_range(&app.ui.views[i]), "%", vec2(78.0, control_h))
                        .accessible_name(tl!("Zoom"))
                        .changed()
                    {
                        app.ui.views[i].zoom = crate::zoom_levels::clamp(pct / 100.0, app.ui.views[i].doc_size);
                        app.ui.views[i].zoom_animating = false;
                        app.ui.views[i].zoom_anchor = None;
                        app.ui.views[i].fit_pending = false;
                    }
                    // On a narrow (phone) bar the facts that don't fit before the trailing
                    // controls are left out, last first, instead of running under them.
                    let facts = [
                        crate::i18n::fmt(tl!("{mode} Color · {bits} bit"), &[("mode", mode), ("bits", &bits.to_string())]),
                        format!("{w} × {h} px"),
                        crate::i18n::trn(crate::i18n::current(), layers as u64, "{n} layer", "{n} layers"),
                    ];
                    for fact in facts {
                        if !separated_fits(ui, &fact, reserve) {
                            break;
                        }
                        widgets::vline(ui, 16.0);
                        label(ui, &fact);
                    }
                } else {
                    label(ui, tl!("No document"));
                }
                let room = ui.available_width() - reserve - separator_w(ui);
                if !app.ui.status.is_empty() && room >= MIN_STATUS_W {
                    widgets::vline(ui, 16.0);
                    let is_err = app.ui.status_error || app.ui.status.starts_with("Couldn");
                    let text = RichText::new(&app.ui.status).color(if is_err { t.warning } else { t.text_faint });
                    ui.allocate_ui_with_layout(vec2(room, control_h), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        ui.add(egui::Label::new(text).truncate());
                    });
                }
                ui.with_layout(crate::direction::trailing(), |ui| {
                    if app.session.active().is_some()
                        && !t.pro
                        && widgets::compact_button(ui, tl!("Fit"), control_h).clicked()
                        && let Some(i) = app.session.active_index()
                    {
                        app.ui.views[i].fit_pending = true;
                    }
                    if app.session.has_jobs() {
                        ui.add_space(6.0);
                        crate::jobs_ui::status_progress(app, ui);
                    }
                    crate::background_redraw::status(app, ui);
                    crate::chrome_ui::render_path_status(app, ui);
                    let used = ui.min_rect().width() + ui.spacing().item_spacing.x;
                    if (used - reserve).abs() > 0.5 {
                        ui.data_mut(|d| d.insert_temp(trailing_id, used));
                        ui.ctx().request_repaint();
                    }
                });
            });
        }));
}

/// Narrower than this, a status message is left out rather than truncated to a few letters.
const MIN_STATUS_W: f32 = 60.0;

/// The width a separator (`widgets::vline`) takes with the spacing on both sides of it.
fn separator_w(ui: &egui::Ui) -> f32 {
    9.0 + 2.0 * ui.spacing().item_spacing.x
}

/// Whether a separator and `text` still fit in the row, leaving `reserve` for the trailing group.
fn separated_fits(ui: &egui::Ui, text: &str, reserve: f32) -> bool {
    let font = egui::TextStyle::Body.resolve(ui.style());
    let w = ui.painter().layout_no_wrap(text.to_owned(), font, egui::Color32::PLACEHOLDER).size().x;
    w + separator_w(ui) <= ui.available_width() - reserve
}
