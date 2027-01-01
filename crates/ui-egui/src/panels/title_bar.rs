use super::{PhotocraftApp, Sense, Tokens, icons, theme, vec2, widgets};

// ----------------------------------------------------------------------------- title bar

/// The app's top bar: brand mark, menus, the document title and the workspace controls. With
/// [`PhotocraftApp::custom_titlebar`] (Windows and Linux) it is also the window's title bar, as in
/// Photoshop on Windows: the caption buttons take its ends (`titlebar`). With the system
/// title bar (Windows and Linux, `system_title_bar`) the OS draws its own icon and title, so the
/// in-app bar shows menus and workspace controls only: no brand mark, no centred title.
pub fn title_bar(app: &mut PhotocraftApp, ui: &mut egui::Ui) {
    let t = Tokens::get(ui.ctx());
    let custom = app.custom_titlebar;
    let system = system_title_bar(app);
    // The caption buttons' room at each end (`titlebar`); a side with buttons has no margin.
    let (caption_left, caption_right) = crate::titlebar::reserved(app, ui.ctx());
    let left = if cfg!(target_os = "macos") && app.integrated_titlebar {
        78
    } else if caption_left > 0.0 {
        0
    } else {
        10
    };
    let right = if caption_right > 0.0 { 0 } else { 10 };
    let bar = egui::Panel::top("title_bar")
        .exact_size(crate::titlebar::bar_height(
            app,
            ui.ctx(),
            if theme::touch(ui.ctx()) {
                TOUCH_BAR
            } else if t.pro {
                32.0
            } else {
                38.0
            },
        ))
        .frame(egui::Frame::NONE.fill(t.chrome).inner_margin(egui::Margin { left, right, top: 0, bottom: 0 }))
        .show(ui, |ui| {
            let full = ui.max_rect();
            // Only the free gap between the menus and the far-end controls drags the window: a
            // press on a menu title must open the menu, never move the window. The gap is last
            // frame's, as the menus are laid out after this.
            let span_id = ui.scope_id().with("titledrag-span");
            let (gap_l, gap_r) = ui.ctx().data(|d| d.get_temp::<(f32, f32)>(span_id)).unwrap_or((full.right(), full.right()));
            let gap = egui::Rect::from_x_y_ranges(gap_l.max(full.left())..=gap_r.min(full.right()).max(gap_l), full.y_range());
            ui.ctx().data_mut(|d| d.insert_temp(crate::titlebar::modal_drag_area_id(), gap));
            let drag = ui.interact(gap, ui.scope_id().with("titledrag"), Sense::click_and_drag());
            if drag.drag_started_by(egui::PointerButton::Primary) {
                crate::titlebar::start_os_move(ui.ctx());
            }
            if drag.double_clicked() {
                let max = ui.ctx().input(|i| i.viewport().maximized.unwrap_or(false));
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Maximized(!max));
            }
            // Preferences › Interface › Show File Name In Title: with it off the bar keeps the
            // app name and the unsaved dot, since the tabs already name the file (#5037).
            let show_name = app.session.prefs().interface.show_file_name_in_title;
            let title = app
                .session
                .active()
                .map(|d| format!("{}{}", if show_name { d.doc.name.as_str() } else { crate::i18n::product_name() }, if d.is_dirty() { "  •" } else { "" }))
                .unwrap_or_else(|| crate::i18n::product_name().into());
            // The menus and the far-end controls are laid out first; the title is centred in
            // whatever room is left between them (`free`, left to right: menus then controls, or
            // controls then menus in a right-to-left UI), shortened or dropped rather than drawn
            // over them.
            let rtl = crate::direction::is_rtl();
            let mut free = (full.left(), full.right());
            crate::direction::horizontal_centered(ui, |ui| {
                // The menus start beside the caption buttons at their end, if it has any.
                let lead = if rtl { caption_right } else { caption_left };
                if lead > 0.0 {
                    ui.add_space(lead + 4.0);
                }
                if !system {
                    if theme::touch(ui.ctx()) && !app.session.documents().is_empty() {
                        touch_home(app, ui);
                    } else {
                        let side = if t.pro { 18.0 } else { 20.0 };
                        let (mark, _) = ui.allocate_exact_size(vec2(side, side), Sense::hover());
                        crate::brand::paint_mark(ui, mark);
                    }
                    ui.add_space(6.0);
                }
                // With the macOS menu bar the menus are at the top of the screen instead. Either way
                // this is the menus' inner edge, facing the title.
                let menus_end = if app.services.native_menu.is_some() {
                    if rtl { ui.cursor().right() } else { ui.cursor().left() }
                } else {
                    crate::menus::menu_bar(app, ui)
                };
                // The menu bar takes the whole row, so the far-end group gets its own rect: from
                // the menus to the bar's end, or to the caption buttons.
                let group = if rtl {
                    let left_edge = if caption_left > 0.0 { full.left() + caption_left + 4.0 } else { full.left() };
                    egui::Rect::from_min_max(egui::pos2(left_edge, full.top()), egui::pos2((menus_end - TITLE_GAP).max(left_edge), full.bottom()))
                } else {
                    let right_edge = if caption_right > 0.0 { full.right() - caption_right - 4.0 } else { full.right() };
                    egui::Rect::from_min_max(egui::pos2((menus_end + TITLE_GAP).min(right_edge), full.top()), egui::pos2(right_edge, full.bottom()))
                };
                let mut group_ui = ui.new_child(egui::UiBuilder::new().max_rect(group).layout(crate::direction::trailing()));
                let controls_end = if theme::touch(ui.ctx()) {
                    let ui = &mut group_ui;
                    touch_actions(app, ui);
                    if rtl { ui.min_rect().right() } else { ui.min_rect().left() }
                } else {
                    let ui = &mut group_ui;
                    ui.spacing_mut().item_spacing.x = 6.0;
                    let mut ws = app.ui.workspace.clone();
                    let options = crate::workspace_ui::switcher_options(app);
                    let opts: Vec<(String, &str)> = options.iter().map(|(k, l)| (k.clone(), l.as_str())).collect();
                    // A narrow bar drops what is also in a menu, the theme toggle first
                    // (Preferences), then search (Edit › Search), and narrows the switcher
                    // (Window › Workspace) before anything runs over.
                    let room = ui.available_width();
                    let icons_shown: u8 = if room >= WORKSPACE_MIN + 2.0 * ICON_SLOT {
                        2
                    } else if room >= WORKSPACE_MIN + ICON_SLOT {
                        1
                    } else {
                        0
                    };
                    let ws_width = (room - f32::from(icons_shown) * ICON_SLOT - 6.0).clamp(WORKSPACE_MIN, 130.0);
                    if room >= WORKSPACE_MIN && widgets::dropdown(ui, "workspace", tl!("Workspace"), &mut ws, &opts, ws_width) {
                        app.ui.workspace = ws;
                        crate::menus::apply_workspace(app);
                    }
                    if icons_shown >= 1
                        && icons::button(ui, "search", 28.0, app.ui.palette_open, &crate::shortcuts::tip_label(app, "Search commands", "edit.search")).clicked()
                    {
                        app.ui.palette_open = !app.ui.palette_open;
                    }
                    let (theme_icon, appearance_label) = match app.session.prefs().interface.appearance_mode {
                        photocraft_engine::prefs::AppearanceMode::Auto => ("monitor", tl!("Auto")),
                        photocraft_engine::prefs::AppearanceMode::Dark => ("moon", tl!("Dark")),
                        photocraft_engine::prefs::AppearanceMode::Light => ("sun", tl!("Light")),
                    };
                    let appearance_tip = format!("{}: {}", tl!("Appearance Mode"), appearance_label);
                    if icons_shown >= 2 {
                        let button = icons::button(ui, theme_icon, 28.0, false, &appearance_tip);
                        if button.clicked() {
                            crate::prefs_ui::cycle_appearance(app, ui.ctx());
                        }
                        button.context_menu(|ui| crate::prefs_ui::appearance_context_menu(app, ui));
                    }
                    if rtl { ui.min_rect().right() } else { ui.min_rect().left() }
                };
                free = if rtl { (controls_end, menus_end) } else { (menus_end, controls_end) };
            });
            ui.ctx().data_mut(|d| d.insert_temp(span_id, free));
            if system {
                return;
            }
            // A right-to-left document name in display order (the OS title keeps the logical text),
            // in a left-to-right line: "— PhotoCraft" stays after the name, at the right.
            let title = crate::bidi_text::visual_ltr(&title).into_owned();
            let font = theme::medium(13.0);
            let galley = ui.painter().layout_no_wrap(title.clone(), font.clone(), t.text_dim);
            if let Some(x) = title_x(full.center().x, free.0, free.1, galley.size().x) {
                ui.painter().galley(egui::pos2(x, full.center().y - galley.size().y / 2.0), galley, t.text_dim);
            } else if free.1 - free.0 > 140.0 {
                // Too narrow for the whole name: show the start of it, elided, in the free gap
                // next to the menus. A gap that can only hold a stub stays empty: the home screen
                // and the document itself already carry the name.
                let avail = free.1 - free.0 - 2.0 * TITLE_GAP;
                let mut job = egui::text::LayoutJob::simple_singleline(title, font, t.text_dim);
                job.wrap = egui::text::TextWrapping::truncate_at_width(avail);
                let g = ui.painter().layout_job(job);
                let x = if rtl { free.1 - TITLE_GAP - g.size().x } else { free.0 + TITLE_GAP };
                ui.painter().galley(egui::pos2(x, full.center().y - g.size().y / 2.0), g, t.text_dim);
            }
        });
    if custom {
        crate::titlebar::caption_buttons(app, ui, bar.response.rect);
    }
}

/// Whether the window shows the system's title bar instead of the app drawing its own: Windows
/// and Linux with Preferences › Interface › System Title Bar. macOS always has system decorations,
/// but keeps the in-app brand mark and centred title, so it never counts as system mode here; nor
/// does the web build (the browser tab has no document title), nor an embedder or the snapshot
/// example that never turned the preference on.
pub fn system_title_bar(app: &PhotocraftApp) -> bool {
    !app.custom_titlebar && app.session.prefs().interface.system_title_bar && !cfg!(any(target_os = "macos", target_arch = "wasm32"))
}

/// The OS window title: the active document's name suffixed with the app name (a `*` prefix
/// marks unsaved changes, like the `•` in the app-drawn title), or just the app name with no
/// document open. With Preferences › Interface › Show File Name In Title off, the file name
/// drops out and only the app name (and the `*`) remains (#5037).
pub fn window_title(app: &PhotocraftApp) -> String {
    if !app.session.prefs().interface.show_file_name_in_title {
        return format!("{}{}", if app.session.active().is_some_and(|d| d.is_dirty()) { "*" } else { "" }, crate::i18n::product_name());
    }
    let name = crate::i18n::product_name();
    app.session.active().map(|d| format!("{}{} \u{2014} {name}", if d.is_dirty() { "*" } else { "" }, d.doc.name)).unwrap_or_else(|| name.into())
}

/// Keep the OS window title (and the taskbar / Alt-Tab entry) on the active file. Sends
/// `ViewportCommand::Title` only when the title changed since the last frame.
pub fn sync_window_title(app: &mut PhotocraftApp, ctx: &egui::Context) {
    let want = window_title(app);
    if app.last_window_title != want {
        app.last_window_title = want.clone();
        ctx.send_viewport_cmd(egui::ViewportCommand::Title(want));
    }
}

/// The touch layout's bar height and its action buttons' size (points).
const TOUCH_BAR: f32 = 44.0;
const TOUCH_BUTTON: f32 = 36.0;

/// The touch layout's far-end actions, from the end inwards: Share (where the platform has a
/// share sheet), Redo, Undo and Search. They stand in for the workspace switcher and the
/// appearance toggle, which stay in Window › Workspace and Preferences.
pub(super) const TOUCH_ACTIONS: [(&str, &str, &str); 4] =
    [("share", "file.share", "Share"), ("redo-2", "edit.redo", "Redo"), ("undo-2", "edit.undo", "Undo"), ("search", "edit.search", "Search commands")];

/// The touch layout's way back to Home with a document open, where the brand mark sits otherwise:
/// a touch screen has no options-bar Home button and a phone shows a lone document without a tab,
/// so nothing else leads there. Home opens over the documents, which stay open; tapping it again
/// returns to them.
fn touch_home(app: &mut PhotocraftApp, ui: &mut egui::Ui) {
    let n = app.session.documents().len();
    let on = app.ui.chrome.shows_home(n, app.session.prefs().general.auto_show_home_screen);
    let tip = if on { tl!("Back to the document") } else { tl!("Home") };
    if icons::button_with_icon_size(ui, "house", TOUCH_BUTTON, 20.0, on, tip).clicked() {
        app.ui.chrome.home = if on { None } else { Some(n) };
    }
}

fn touch_actions(app: &mut PhotocraftApp, ui: &mut egui::Ui) {
    ui.spacing_mut().item_spacing.x = 4.0;
    let mut chosen = None;
    let editing = !app.session.documents().is_empty();
    for (icon, id, tip) in TOUCH_ACTIONS {
        if id == "file.share" && app.services.share.is_none() {
            continue;
        }
        // Home has nothing to undo, redo or share. Those buttons come back with a document.
        if !editing && id != "edit.search" {
            continue;
        }
        let on = id == "edit.search" && app.ui.palette_open;
        let tip = crate::shortcuts::tip_label(app, tip, id);
        let enabled = crate::menus::is_enabled(app, id);
        let clicked = ui.add_enabled_ui(enabled, |ui| icons::button_with_icon_size(ui, icon, TOUCH_BUTTON, 20.0, on, &tip)).inner.clicked();
        if clicked {
            chosen = Some(id);
        }
    }
    match chosen {
        Some("edit.search") => app.ui.palette_open = !app.ui.palette_open,
        Some(id) => {
            let ctx = ui.ctx().clone();
            if let Err(e) = crate::menus::invoke(app, &ctx, id, serde_json::json!({})) {
                app.ui.status = e;
                app.ui.status_error = true;
            }
        }
        None => {}
    }
}

/// Minimum space kept between the window title and the menus or controls beside it.
const TITLE_GAP: f32 = 16.0;

/// The workspace switcher's narrowest width, and one 28 pt title-bar icon with its spacing.
const WORKSPACE_MIN: f32 = 90.0;

const ICON_SLOT: f32 = 34.0;

/// Left edge for a title `width` wide: centred on `center` when it fits in the free gap from
/// `left` to `right` (the menus' and the controls' facing edges, whichever side each is on),
/// else slid into that gap; None when the gap is too small for the whole title.
pub(super) fn title_x(center: f32, left: f32, right: f32, width: f32) -> Option<f32> {
    let (lo, hi) = (left + TITLE_GAP, right - TITLE_GAP - width);
    if !(lo.is_finite() && hi.is_finite() && width.is_finite()) || hi < lo {
        return None;
    }
    if !center.is_finite() {
        return Some(lo);
    }
    Some((center - width / 2.0).clamp(lo, hi))
}

#[cfg(test)]
mod touch_tests {
    use super::*;
    use egui_kittest::kittest::Queryable;

    fn harness(app: PhotocraftApp, touch: bool) -> egui_kittest::Harness<'static, PhotocraftApp> {
        let mut h = egui_kittest::Harness::builder().with_size(egui::vec2(900.0, 120.0)).build_ui_state(
            |ui, app| {
                // The brand fonts are installed a pass after `setup_context`.
                if ui.ctx().fonts(|f| f.families().contains(&egui::FontFamily::Name("semibold".into()))) {
                    title_bar(app, ui);
                }
            },
            app,
        );
        PhotocraftApp::setup_context(&h.ctx, crate::theme::ThemeKind::Carterware);
        theme::set_touch(&h.ctx, touch);
        h.run_steps(4);
        h
    }

    /// On a touch screen the bar holds one menu button and finger-sized actions (Search, Undo,
    /// Redo and, with a share sheet, Share) instead of the desktop's menu titles, workspace
    /// switcher and appearance toggle.
    #[test]
    fn touch_bar_has_one_menu_button_and_touch_actions() {
        let mut app = PhotocraftApp::new(photocraft_engine::Session::new(), crate::Services::default());
        app.run("file.new", serde_json::json!({"width": 16, "height": 16})).unwrap();
        let desk = harness(app, false);
        assert!(desk.query_by_label("File").is_some() && desk.query_by_label("Workspace").is_some());
        assert!(desk.query_by_label_contains("Undo").is_none());
        drop(desk);

        let mut app = PhotocraftApp::new(photocraft_engine::Session::new(), crate::Services::default());
        app.run("file.new", serde_json::json!({"width": 16, "height": 16})).unwrap();
        app.services.share = Some(Box::new(|_: &str| Ok(())));
        let mut h = harness(app, true);
        assert!(h.query_by_label("File").is_none() && h.query_by_label("Workspace").is_none(), "no desktop menu titles or switcher");
        h.get_by_label("Menus");
        for name in ["Search commands", "Undo", "Redo", "Share"] {
            let button = h.get_by_label_contains(name);
            let size = button.rect().size();
            assert!(size.x >= TOUCH_BUTTON && size.y >= TOUCH_BUTTON, "{name}: {size:?}");
        }
        // Nothing to undo yet; painting makes Undo live, and tapping it undoes.
        assert!(egui_kittest::kittest::NodeT::accesskit_node(&h.get_by_label_contains("Undo")).is_disabled());
        h.state_mut().run("paint.bucket", serde_json::json!({"x": 0, "y": 0, "color": "#ff0000"})).unwrap();
        h.run_steps(2);
        let before = h.state().session.active().map(|d| d.doc.clone());
        h.get_by_label_contains("Undo").click();
        h.run_steps(2);
        assert_ne!(h.state().session.active().map(|d| d.doc.clone()), before, "Undo ran");
        assert!(!h.state().ui.status_error, "{}", h.state().ui.status);
        h.get_by_label_contains("Search commands").click();
        h.run_steps(2);
        assert!(h.state().ui.palette_open);
    }

    /// With a document open, the touch bar's first button leads Home and back; the open documents
    /// stay open. With nothing open Home is already showing, so the brand mark sits there instead.
    #[test]
    fn touch_bar_leads_home_and_back_with_a_document_open() {
        let empty = harness(PhotocraftApp::new(photocraft_engine::Session::new(), crate::Services::default()), true);
        assert!(empty.query_by_label("Home").is_none(), "no Home button with nothing open");
        drop(empty);

        let mut app = PhotocraftApp::new(photocraft_engine::Session::new(), crate::Services::default());
        app.run("file.new", serde_json::json!({"width": 16, "height": 16})).unwrap();
        let desk = harness(app, false);
        assert!(desk.query_by_label("Home").is_none(), "the desktop keeps its options-bar Home button");
        drop(desk);

        let mut app = PhotocraftApp::new(photocraft_engine::Session::new(), crate::Services::default());
        app.run("file.new", serde_json::json!({"width": 16, "height": 16})).unwrap();
        let mut h = harness(app, true);
        let size = h.get_by_label("Home").rect().size();
        assert!(size.x >= TOUCH_BUTTON && size.y >= TOUCH_BUTTON, "{size:?}");
        h.get_by_label("Home").click();
        h.run_steps(2);
        let shown = |h: &mut egui_kittest::Harness<'static, PhotocraftApp>| {
            let app = h.state_mut();
            let n = app.session.documents().len();
            app.ui.chrome.shows_home(n, true)
        };
        assert!(shown(&mut h), "Home opens over the document");
        assert_eq!(h.state().session.documents().len(), 1, "the document stays open");
        h.get_by_label("Back to the document").click();
        h.run_steps(2);
        assert!(!shown(&mut h), "tapping again returns to the document");
    }

    /// Without a share sheet the touch bar leaves Share out rather than showing a dead button.
    #[test]
    fn touch_bar_omits_share_without_a_share_sheet() {
        let mut app = PhotocraftApp::new(photocraft_engine::Session::new(), crate::Services::default());
        app.run("file.new", serde_json::json!({"width": 16, "height": 16})).unwrap();
        let h = harness(app, true);
        assert!(h.query_by_label_contains("Share").is_none());
        h.get_by_label_contains("Undo");
    }

    /// Home keeps Search and leaves Undo, Redo and Share off until a document is open.
    #[test]
    fn touch_home_bar_hides_edit_actions_until_a_document_is_open() {
        let app = PhotocraftApp::new(photocraft_engine::Session::new(), crate::Services { photos: true, ..Default::default() });
        let h = harness(app, true);
        h.get_by_label_contains("Search commands");
        assert!(h.query_by_label_contains("Undo").is_none());
        assert!(h.query_by_label_contains("Redo").is_none());
        assert!(h.query_by_label_contains("Share").is_none());
    }
}
