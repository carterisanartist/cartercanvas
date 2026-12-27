//! Keep an image editor usable on an iPhone Duo fold.
//!
//! The document stays on the viewing side. Tool options, the title, and the status stay with
//! the canvas. Tool strips and panels move to the working side, clear of the crease.

use egui::{Pos2, Rect, vec2};

/// Smallest side a control cluster may keep after the fold is taken out.
const MIN_SIDE: f32 = 160.0;

/// The two sides of an active fold that crosses `area`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FoldSides {
    /// Left of a vertical fold, or above a horizontal one.
    pub first: Rect,
    /// Right of a vertical fold, or below a horizontal one.
    pub second: Rect,
    pub fold: Rect,
    pub vertical: bool,
}

/// `area` with the fold removed, using the larger remaining piece when both sides can hold
/// controls. Returns `area` when there is no fold, the fold misses `area`, or neither side is
/// wide or tall enough.
pub fn clear_of_fold(area: Rect, fold: Option<[f32; 4]>) -> Rect {
    let Some(sides) = sides(area, fold) else { return area };
    pick_side(area, sides.first, sides.second, sides.vertical)
}

/// Where the document and its options stay: the leading side of a vertical fold, or the upper
/// side of a horizontal one, when that side can hold the canvas.
pub fn canvas_rect(area: Rect, fold: Option<[f32; 4]>) -> Rect {
    let Some(sides) = sides(area, fold) else { return area };
    let span = |r: Rect| if sides.vertical { r.width() } else { r.height() };
    if span(sides.first) >= MIN_SIDE {
        sides.first
    } else if span(sides.second) >= MIN_SIDE {
        sides.second
    } else {
        area
    }
}

/// Where controls go while the fold is active: the trailing side of a vertical fold, or the
/// lower side of a horizontal one, when that side can hold a control cluster.
pub fn control_rect(area: Rect, fold: Option<[f32; 4]>) -> Rect {
    let Some(sides) = sides(area, fold) else { return area };
    let span = |r: Rect| if sides.vertical { r.width() } else { r.height() };
    if span(sides.second) >= MIN_SIDE {
        sides.second
    } else if span(sides.first) >= MIN_SIDE {
        sides.first
    } else {
        area
    }
}

/// The sides of `area` split by `fold`, or `None` when the fold is absent or misses `area`.
pub fn sides(area: Rect, fold: Option<[f32; 4]>) -> Option<FoldSides> {
    let fold = fold_rect(fold)?;
    let hit = area.intersect(fold);
    if !hit.is_positive() || hit.width() < 1.0 && hit.height() < 1.0 {
        return None;
    }
    if fold.width() <= fold.height() {
        let first = Rect::from_min_max(area.min, Pos2::new(hit.left().min(area.right()), area.bottom()));
        let second = Rect::from_min_max(Pos2::new(hit.right().max(area.left()), area.top()), area.max);
        Some(FoldSides { first, second, fold: hit, vertical: true })
    } else {
        let first = Rect::from_min_max(area.min, Pos2::new(area.right(), hit.top().min(area.bottom())));
        let second = Rect::from_min_max(Pos2::new(area.left(), hit.bottom().max(area.top())), area.max);
        Some(FoldSides { first, second, fold: hit, vertical: false })
    }
}

/// Draws `add` inside [`control_rect`] when the fold crosses this bar, and leaves the bar's
/// background across the crease.
pub fn with_controls<R>(ui: &mut egui::Ui, fold: Option<[f32; 4]>, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    scope(ui, control_rect(ui.max_rect(), fold), add)
}

/// Draws `add` on the canvas side of the fold, so tool options and document status stay with
/// the image.
pub fn with_canvas<R>(ui: &mut egui::Ui, fold: Option<[f32; 4]>, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    scope(ui, canvas_rect(ui.max_rect(), fold), add)
}

fn scope<R>(ui: &mut egui::Ui, clear: Rect, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    if clear == ui.max_rect() || !clear.is_positive() {
        add(ui)
    } else {
        ui.scope_builder(egui::UiBuilder::new().max_rect(clear).layout(*ui.layout()), add).inner
    }
}

fn fold_rect(fold: Option<[f32; 4]>) -> Option<Rect> {
    let [x, y, w, h] = fold?;
    if ![x, y, w, h].iter().all(|v| v.is_finite()) || w <= 0.0 || h <= 0.0 {
        return None;
    }
    Some(Rect::from_min_size(Pos2::new(x, y), vec2(w, h)))
}

fn pick_side(area: Rect, a: Rect, b: Rect, vertical_fold: bool) -> Rect {
    let span = |r: Rect| if vertical_fold { r.width() } else { r.height() };
    let a_ok = span(a) >= MIN_SIDE;
    let b_ok = span(b) >= MIN_SIDE;
    match (a_ok, b_ok) {
        (true, true) if span(b) > span(a) => b,
        (true, _) => a,
        (false, true) => b,
        (false, false) => area,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area() -> Rect {
        Rect::from_min_size(Pos2::ZERO, vec2(800.0, 600.0))
    }

    #[test]
    fn no_fold_leaves_the_area() {
        assert_eq!(clear_of_fold(area(), None), area());
        assert_eq!(clear_of_fold(area(), Some([10.0, 10.0, 0.0, 40.0])), area());
    }

    #[test]
    fn a_vertical_fold_keeps_the_wider_side() {
        let cleared = clear_of_fold(area(), Some([300.0, 0.0, 40.0, 600.0]));
        assert_eq!(cleared, Rect::from_min_max(Pos2::new(340.0, 0.0), Pos2::new(800.0, 600.0)));
    }

    #[test]
    fn a_horizontal_fold_keeps_the_taller_side() {
        let cleared = clear_of_fold(area(), Some([0.0, 100.0, 800.0, 30.0]));
        assert_eq!(cleared, Rect::from_min_max(Pos2::new(0.0, 130.0), Pos2::new(800.0, 600.0)));
    }

    #[test]
    fn a_fold_that_misses_the_area_is_ignored() {
        assert_eq!(clear_of_fold(area(), Some([900.0, 0.0, 20.0, 600.0])), area());
    }

    #[test]
    fn a_side_narrower_than_a_control_cluster_does_not_win() {
        let cleared = clear_of_fold(area(), Some([40.0, 0.0, 20.0, 600.0]));
        assert_eq!(cleared.left(), 60.0);
        assert_eq!(cleared.right(), 800.0);
    }

    #[test]
    fn controls_prefer_the_trailing_or_lower_side() {
        let vertical = control_rect(area(), Some([300.0, 0.0, 40.0, 600.0]));
        assert_eq!(vertical.left(), 340.0);
        let horizontal = control_rect(area(), Some([0.0, 280.0, 800.0, 30.0]));
        assert_eq!(horizontal.top(), 310.0);
        assert_eq!(control_rect(area(), None), area());
    }

    #[test]
    fn the_canvas_keeps_the_leading_or_upper_side() {
        let vertical = canvas_rect(area(), Some([300.0, 0.0, 40.0, 600.0]));
        assert_eq!(vertical.right(), 300.0);
        let horizontal = canvas_rect(area(), Some([0.0, 280.0, 800.0, 30.0]));
        assert_eq!(horizontal.bottom(), 280.0);
    }
}
