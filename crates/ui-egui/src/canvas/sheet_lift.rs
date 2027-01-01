//! The phone layout's panel sheet covers the bottom of the canvas. While it is open the camera
//! moves the image up by half the covered height, so the view's centre sits in the middle of the
//! canvas left showing, and closing the sheet moves it back down. A fit while the sheet is open
//! fits the image into the part showing.

use super::{Rect, View, ViewXform, vec2};
use crate::PhotocraftApp;

/// How far, in screen points, the primary canvas `rect` lifts its image: half of what the sheet
/// covers on the phone layout, none anywhere else.
pub(super) fn wanted(app: &PhotocraftApp, rect: Rect) -> f32 {
    if !crate::panels::phone(app) {
        return 0.0;
    }
    if app.ui.compact_sheet.is_some_and(|[x, y, width, height]| {
        let sheet = Rect::from_min_size(egui::pos2(x, y), vec2(width, height));
        width < rect.width() * 0.75 || !sheet.shrink(1.0).intersects(rect)
    }) {
        // A sheet on one side of a fold leaves the canvas on the other side showing.
        return 0.0;
    }
    lift_under(rect, crate::panel_docking::sheet_top(app))
}

/// Half the height of `rect` below a sheet whose top is at `sheet_top`.
pub(super) fn lift_under(rect: Rect, sheet_top: Option<f32>) -> f32 {
    let Some(top) = sheet_top.filter(|top| top.is_finite()) else { return 0.0 };
    let height = rect.height();
    if !height.is_finite() || height <= 0.0 {
        return 0.0;
    }
    (rect.bottom() - top).clamp(0.0, height) / 2.0
}

/// Moves `view` by the change between the lift `wanted` and the one it holds. `fitted`: the view
/// has just been fitted, centred on the whole canvas, so no lift is in it yet.
pub(super) fn apply(view: &mut View, xf: ViewXform, ppp: f32, wanted: f32, fitted: bool) {
    let applied = if fitted || !view.sheet_lift.is_finite() { 0.0 } else { view.sheet_lift };
    let change = wanted - applied;
    if change.abs() >= 0.01 {
        // The image moves up on screen: the camera centre moves down the document.
        let d = xf.unmap_vec(vec2(0.0, -change)) / (view.zoom / ppp);
        if !d.is_finite() {
            return;
        }
        view.center[0] -= d.x;
        view.center[1] -= d.y;
    }
    view.sheet_lift = wanted;
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::pos2;

    fn xf(view: &View, rotation: f32) -> ViewXform {
        ViewXform { rect: Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 800.0)), zoom: view.zoom, center: view.center, flip: false, rotation, aspect: 1.0 }
    }

    #[test]
    fn the_lift_is_half_what_the_sheet_covers() {
        let rect = Rect::from_min_max(pos2(0.0, 100.0), pos2(400.0, 900.0));
        assert_eq!(lift_under(rect, None), 0.0);
        assert_eq!(lift_under(rect, Some(500.0)), 200.0);
        assert_eq!(lift_under(rect, Some(950.0)), 0.0, "a sheet below the canvas covers none of it");
        assert_eq!(lift_under(rect, Some(0.0)), 400.0, "at most the whole canvas");
        assert_eq!(lift_under(rect, Some(f32::NAN)), 0.0);
        assert_eq!(lift_under(Rect::NOTHING, Some(10.0)), 0.0);
    }

    #[test]
    fn opening_and_closing_the_sheet_moves_the_image_up_and_back() {
        let mut view = View { zoom: 2.0, center: [500.0, 400.0], ..Default::default() };
        // 100 points at zoom 2 on a 1× display is 50 document pixels.
        let x = xf(&view, 0.0);
        apply(&mut view, x, 1.0, 100.0, false);
        assert_eq!(view.center, [500.0, 450.0], "the image sits higher on screen");
        let x = xf(&view, 0.0);
        apply(&mut view, x, 1.0, 100.0, false);
        assert_eq!(view.center, [500.0, 450.0], "a lift already applied is not applied again");
        let x = xf(&view, 0.0);
        apply(&mut view, x, 1.0, 0.0, false);
        assert_eq!(view.center, [500.0, 400.0], "closing the sheet puts it back");
    }

    #[test]
    fn a_fit_under_the_sheet_takes_the_lift_again() {
        let mut view = View { zoom: 1.0, center: [500.0, 400.0], ..Default::default() };
        let x = xf(&view, 0.0);
        apply(&mut view, x, 1.0, 60.0, false);
        view.center = [500.0, 400.0];
        let x = xf(&view, 0.0);
        apply(&mut view, x, 1.0, 60.0, true);
        assert_eq!(view.center, [500.0, 460.0]);
    }

    #[test]
    fn a_rotated_view_lifts_along_the_screen() {
        let mut view = View { zoom: 1.0, center: [0.0, 0.0], ..Default::default() };
        let x = xf(&view, 90.0);
        apply(&mut view, x, 1.0, 10.0, false);
        let shown = xf(&view, 90.0).map_vec(vec2(view.center[0], view.center[1]));
        assert!((shown.x).abs() < 1e-3 && (shown.y - 10.0).abs() < 1e-3, "{shown:?}");
    }
}
