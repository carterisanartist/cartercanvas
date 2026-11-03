//! Preferences a phone or tablet starts with that differ from the desktop's, applied once per
//! install (a marker in the config folder records which set was applied), after the saved
//! preferences load. Someone who changes one of them back keeps their choice.

use std::path::Path;

use photocraft_ui_egui::{PhotocraftApp, Tool};
use serde_json::json;

/// Bump when a new set is added below; each install applies the sets it hasn't seen.
const VERSION: u32 = 1;

const MARKER: &str = "touch-defaults";

/// Applies the sets newer than the install's marker and records the newest.
pub fn apply(app: &mut PhotocraftApp, config: &Path) {
    launch_tool(app);
    let marker = config.join(MARKER);
    let seen = std::fs::read_to_string(&marker).ok().and_then(|s| s.trim().parse::<u32>().ok()).unwrap_or(0);
    if seen >= VERSION {
        return;
    }
    if seen < 1 {
        // Every iPhone photo is Display P3 (and screenshots often have no profile): asking a
        // colour-management question on each open or paste stops beginners cold and stalls the
        // open behind a dialog. Keep the picture's own profile, as the dialog's default would.
        let values = json!({
            "colorSettings.askOnMismatch": false,
            "colorSettings.askOnPaste": false,
            "colorSettings.askOnMissing": false,
        });
        if let Err(e) = app.run("prefs.set", json!({ "values": values })) {
            log::warn!("touch defaults: {e}");
            return;
        }
    }
    if let Err(e) = std::fs::write(&marker, VERSION.to_string()) {
        log::warn!("touch defaults marker {}: {e}", marker.display());
    }
}

/// Every launch: a Type tool left selected last time starts as the Move tool. The first tap on
/// a photo just opened would otherwise drop a text box on it and raise the keyboard.
fn launch_tool(app: &mut PhotocraftApp) {
    if app.ui.tool.is_type() {
        app.ui.tool = Tool::Move;
        app.ui.remember_group_tool();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn color_settings(app: &PhotocraftApp) -> serde_json::Value {
        app.session.prefs_value()["colorSettings"].clone()
    }

    #[test]
    fn a_new_install_opens_photos_without_colour_questions_and_a_later_change_sticks() {
        let dir = std::env::temp_dir().join(format!("cc-touch-defaults-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut app = PhotocraftApp::new(photocraft_engine::Session::new(), photocraft_ui_egui::Services::default());
        assert_eq!(color_settings(&app)["askOnMismatch"], true, "the desktop default asks");
        apply(&mut app, &dir);
        let c = color_settings(&app);
        assert_eq!((c["askOnMismatch"].clone(), c["askOnPaste"].clone(), c["askOnMissing"].clone()), (json!(false), json!(false), json!(false)));
        assert_eq!(std::fs::read_to_string(dir.join(MARKER)).unwrap(), VERSION.to_string());

        // Turned back on in Color Settings: the next launch leaves it alone.
        app.run("prefs.set", json!({"path": "colorSettings.askOnMismatch", "value": true})).unwrap();
        apply(&mut app, &dir);
        assert_eq!(color_settings(&app)["askOnMismatch"], true);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_type_tool_left_selected_starts_as_move_and_other_tools_stay() {
        let dir = Path::new("/nonexistent/cartercanvas-config");
        let mut app = PhotocraftApp::new(photocraft_engine::Session::new(), photocraft_ui_egui::Services::default());
        for tool in [Tool::Type, Tool::VerticalType, Tool::HorizontalTypeMask] {
            app.ui.tool = tool;
            apply(&mut app, dir);
            assert_eq!(app.ui.tool, Tool::Move, "{tool:?}");
        }
        app.ui.tool = Tool::Brush;
        apply(&mut app, dir);
        assert_eq!(app.ui.tool, Tool::Brush, "a painting tool is kept");
    }

    #[test]
    fn an_unwritable_config_folder_still_applies_the_defaults() {
        let mut app = PhotocraftApp::new(photocraft_engine::Session::new(), photocraft_ui_egui::Services::default());
        apply(&mut app, Path::new("/nonexistent/cartercanvas-config"));
        assert_eq!(color_settings(&app)["askOnMismatch"], false);
    }
}
