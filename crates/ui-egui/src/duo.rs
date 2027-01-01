//! iPhone Duo layout: the side rail, the fold and the areas the cameras cover.
//!
//! A host reports what the system says about the scene with [`set_scene`]. Where the system
//! places its bars on a side, the rail takes that side and sits in the column the system keeps
//! for its own bars. Without a report, the rail follows the scene's size. Nothing here reads a
//! device name or an interface orientation.

use egui::{Context, Id, LayerId, Order, Pos2, Rect, Ui, UiBuilder, Vec2, pos2, vec2};

/// Width of the rail when it is taken out of the content, in UI points.
pub const RAIL_W: f32 = 76.0;

/// The most covered areas kept from one report.
pub const MAX_OCCLUSIONS: usize = 8;

/// The narrowest pane a fold may leave on either side.
const MIN_PANE: f32 = 80.0;

/// Where the system puts its bars.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BarEdge {
    /// The host doesn't know: the scene's size decides.
    #[default]
    Unknown,
    /// Horizontal bars.
    Horizontal,
    Left,
    Right,
}

impl BarEdge {
    /// The host's code: 0 unknown, 1 horizontal, 2 left, 3 right.
    pub fn from_code(code: u32) -> Self {
        match code {
            1 => Self::Horizontal,
            2 => Self::Left,
            3 => Self::Right,
            _ => Self::Unknown,
        }
    }
}

/// What the system reports about the scene, in the view's points.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Scene {
    pub edge: BarEdge,
    /// The active fold.
    pub fold: Option<Rect>,
    /// Where the system would lay out its vertical bar.
    pub bar: Option<Rect>,
    /// Areas covered by a camera or the status cluster.
    pub occlusions: Vec<Rect>,
}

fn usable(r: Rect) -> bool {
    r.is_finite() && r.width() > 1.0 && r.height() > 1.0
}

impl Scene {
    /// A host's report: `rects` holds x, y, width and height for the fold, then the bar, then
    /// each covered area. An empty rectangle is absent.
    pub fn from_report(edge: u32, rects: &[f32]) -> Self {
        let mut all = rects.as_chunks::<4>().0.iter().map(|&[x, y, w, h]| Rect::from_min_size(pos2(x, y), vec2(w, h)));
        let fold = all.next().filter(|r| usable(*r));
        let bar = all.next().filter(|r| usable(*r));
        let occlusions = all.filter(|r| usable(*r)).take(MAX_OCCLUSIONS).collect();
        Self { edge: BarEdge::from_code(edge), fold, bar, occlusions }
    }

    fn scaled(&self, zoom: f32) -> Self {
        let s = |r: Rect| Rect::from_min_max((r.min.to_vec2() / zoom).to_pos2(), (r.max.to_vec2() / zoom).to_pos2());
        Self { edge: self.edge, fold: self.fold.map(s), bar: self.bar.map(s), occlusions: self.occlusions.iter().copied().map(s).collect() }
    }
}

/// A measured iPhone Duo pose, for previews and tests.
#[derive(Clone, Debug, PartialEq)]
pub struct Pose {
    pub name: &'static str,
    pub size: Vec2,
    /// Top, left, bottom, right.
    pub insets: [f32; 4],
    pub scene: Scene,
}

/// The iPhone Duo's poses as its simulator reports them.
pub fn poses() -> Vec<Pose> {
    let r = |x: f32, y: f32, w: f32, h: f32| Rect::from_min_size(pos2(x, y), vec2(w, h));
    let pose = |name, size, insets, edge, fold, occlusions| Pose { name, size, insets, scene: Scene { edge, fold, bar: None, occlusions } };
    let outer = vec![r(399.67, 29.33, 37.0, 37.0), r(382.0, 0.0, 84.0, 170.0)];
    let inner_l = vec![r(867.0, 0.0, 84.0, 120.0)];
    let inner_p = vec![r(535.0, 0.0, 134.0, 82.0)];
    vec![
        pose("outer", vec2(466.0, 678.0), [0.0, 0.0, 34.0, 84.0], BarEdge::Right, None, outer),
        pose("outer-landscape", vec2(678.0, 466.0), [0.0, 84.0, 34.0, 0.0], BarEdge::Left, None, vec![r(29.33, 29.33, 37.0, 37.0), r(0.0, 0.0, 84.0, 82.0)]),
        pose(
            "outer-landscape-flipped",
            vec2(678.0, 466.0),
            [0.0, 0.0, 34.0, 84.0],
            BarEdge::Right,
            None,
            vec![r(611.67, 399.67, 37.0, 37.0), r(594.0, 384.0, 84.0, 82.0)],
        ),
        pose("inner", vec2(951.0, 669.0), [0.0, 0.0, 34.0, 84.0], BarEdge::Right, None, inner_l.clone()),
        pose("inner-portrait", vec2(669.0, 951.0), [82.0, 0.0, 34.0, 0.0], BarEdge::Horizontal, None, inner_p.clone()),
        pose("book", vec2(951.0, 669.0), [0.0, 0.0, 34.0, 84.0], BarEdge::Right, Some(r(455.5, 0.0, 40.0, 669.0)), inner_l),
        pose("laptop", vec2(669.0, 951.0), [82.0, 0.0, 34.0, 0.0], BarEdge::Horizontal, Some(r(0.0, 455.5, 669.0, 40.0)), inner_p),
        pose("split-left", vec2(470.0, 669.0), [0.0, 84.0, 34.0, 0.0], BarEdge::Left, None, Vec::new()),
        pose("split-right", vec2(470.0, 669.0), [0.0, 0.0, 34.0, 84.0], BarEdge::Right, None, vec![r(386.0, 0.0, 84.0, 120.0)]),
    ]
}

fn scene_id() -> Id {
    Id::unique("duo-scene")
}

fn zoom(ctx: &Context) -> f32 {
    let z = ctx.zoom_factor();
    if z.is_finite() && z > 0.0 { z } else { 1.0 }
}

/// Record the host's report. Returns whether it changed.
pub fn set_scene(ctx: &Context, mut scene: Scene) -> bool {
    scene.fold = scene.fold.filter(|r| usable(*r));
    scene.bar = scene.bar.filter(|r| usable(*r));
    scene.occlusions.retain(|r| usable(*r));
    scene.occlusions.truncate(MAX_OCCLUSIONS);
    ctx.add_plugin(FoldPlugin);
    ctx.data_mut(|d| {
        let slot = d.get_temp_mut_or_default::<Scene>(scene_id());
        let changed = *slot != scene;
        if changed {
            *slot = scene;
        }
        changed
    })
}

/// The report as the host gave it, in the view's points.
pub fn reported(ctx: &Context) -> Scene {
    ctx.data(|d| d.get_temp::<Scene>(scene_id())).unwrap_or_default()
}

/// The report in UI points.
pub fn scene(ctx: &Context) -> Scene {
    reported(ctx).scaled(zoom(ctx))
}

/// Set only the fold, in the view's points.
pub fn set_fold(ctx: &Context, fold: Option<Rect>) {
    let mut s = reported(ctx);
    s.fold = fold;
    set_scene(ctx, s);
}

/// The active fold in UI points.
pub fn fold(ctx: &Context) -> Option<Rect> {
    scene(ctx).fold
}

/// Side rail by size alone: a short portrait (the outer display, and other short phones) or a
/// short landscape. A tall portrait, including the inner display held upright, keeps the bars.
/// `width` and `height` are the view's points.
pub fn rail(width: f32, height: f32) -> bool {
    if !width.is_finite() || !height.is_finite() || width < 1.0 || height < 1.0 {
        return false;
    }
    let short_portrait = height >= width && height < 740.0 && width < 540.0;
    // Inner landscape is about 669 pt tall, shorter than an iPad on its side.
    let short_landscape = width > height && height < 700.0;
    short_portrait || short_landscape
}

/// The phone layout stays on when the scene is narrow, short, or a rail pose.
pub fn compact(width: f32, height: f32) -> bool {
    width < 600.0 || height < 520.0 || rail(width, height)
}

/// [`compact`] for a scene the host reported on.
pub fn compact_in(ctx: &Context, width: f32, height: f32) -> bool {
    let s = reported(ctx);
    // A fold lays the phone layout out across its two sides.
    if s.fold.is_some() {
        return true;
    }
    match s.edge {
        BarEdge::Unknown => compact(width, height),
        BarEdge::Horizontal => width < 600.0 || height < 520.0,
        BarEdge::Left | BarEdge::Right => true,
    }
}

/// The side rail of this frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rail {
    /// On the left edge.
    pub left: bool,
    /// The whole column, painted as chrome.
    pub column: Rect,
    /// The part of the column clear of the camera and the status cluster.
    pub controls: Rect,
    /// The content beside the rail.
    pub stage: Rect,
}

/// The rail for content laid out in `content`, or `None` when the bars stay horizontal.
pub fn rail_for(ctx: &Context, content: Rect) -> Option<Rail> {
    rail_on(ctx, content, false)
}

/// [`rail_for`], on the left when `left_by_default` and the system names no side. A side the
/// system names stays where the hardware puts it in either reading direction.
pub fn rail_on(ctx: &Context, content: Rect, left_by_default: bool) -> Option<Rail> {
    if !usable(content) {
        return None;
    }
    let s = scene(ctx);
    let view = ctx.viewport_rect();
    let z = zoom(ctx);
    let left = match s.edge {
        BarEdge::Horizontal => return None,
        BarEdge::Left => true,
        BarEdge::Right => false,
        BarEdge::Unknown => {
            if !rail(view.width() * z, view.height() * z) {
                return None;
            }
            left_by_default
        }
    };
    let inset = if left { content.left() - view.left() } else { view.right() - content.right() };
    let system = s.edge != BarEdge::Unknown;
    let (column, stage) = if system && inset >= 48.0 {
        // The system already keeps a column for its bars: the rail lives in it.
        let column = if left {
            Rect::from_min_max(view.min, pos2(content.left(), view.bottom()))
        } else {
            Rect::from_min_max(pos2(content.right(), view.top()), view.max)
        };
        (column, content)
    } else {
        let w = RAIL_W.min(content.width() * 0.3);
        if left {
            (
                Rect::from_min_max(content.min, pos2(content.left() + w, content.bottom())),
                Rect::from_min_max(pos2(content.left() + w, content.top()), content.max),
            )
        } else {
            (
                Rect::from_min_max(pos2(content.right() - w, content.top()), content.max),
                Rect::from_min_max(content.min, pos2(content.right() - w, content.bottom())),
            )
        }
    };
    let mut top = column.top().max(content.top());
    let mut bottom = column.bottom().min(content.bottom());
    if let Some(bar) = s.bar.filter(|b| b.intersects(column) && b.height() >= 120.0) {
        top = top.max(bar.top());
        bottom = bottom.min(bar.bottom());
    } else if system && top <= view.top() + 0.5 {
        // Clear of the rounded corner.
        top += 16.0 / z;
    }
    let span = Rect::from_min_max(pos2(column.left(), top), pos2(column.right(), bottom.max(top)));
    let controls = clear_span(span, &s.occlusions);
    Some(Rail { left, column, controls, stage })
}

/// The longest stretch of `column` that no covered area crosses.
fn clear_span(column: Rect, occlusions: &[Rect]) -> Rect {
    let mut cuts: Vec<(f32, f32)> = occlusions
        .iter()
        .filter(|o| {
            let hit = o.intersect(column);
            hit.width() > 1.0 && hit.height() > 1.0
        })
        .map(|o| (o.top().max(column.top()), o.bottom().min(column.bottom())))
        .collect();
    cuts.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut best = (column.top(), column.top());
    let mut at = column.top();
    for (a, b) in cuts.into_iter().chain([(column.bottom(), column.bottom())]) {
        if a - at > best.1 - best.0 {
            best = (at, a);
        }
        at = at.max(b);
    }
    if best.1 - best.0 < 1.0 {
        return column;
    }
    Rect::from_min_max(pos2(column.left(), best.0), pos2(column.right(), best.1))
}

/// A child of `ui` that may draw outside the content, in the rail's column.
pub fn child(ui: &mut Ui, rect: Rect, salt: &str) -> Ui {
    let mut c = ui.new_child(UiBuilder::new().id_salt(salt).max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
    c.set_clip_rect(rect);
    c
}

/// Safe-area insets (top, left, bottom, right, in view points) grown so the content clears the
/// covered areas that reach into it. The rail's own column is left to the rail.
pub fn clear_insets(ctx: &Context, size: Vec2, insets: [f32; 4]) -> [f32; 4] {
    let s = reported(ctx);
    let [mut top, mut left, mut bottom, mut right] = insets;
    if !size.is_finite() || !insets.iter().all(|v| v.is_finite()) {
        return insets;
    }
    for o in &s.occlusions {
        let content = Rect::from_min_max(pos2(left, top), pos2(size.x - right, size.y - bottom));
        let hit = o.intersect(content);
        if hit.width() <= 1.0 || hit.height() <= 1.0 {
            continue;
        }
        // The edge that gives up the least.
        let edges = [(o.bottom() - content.top(), 0), (content.bottom() - o.top(), 1), (o.right() - content.left(), 2), (content.right() - o.left(), 3)];
        let Some(&(_, edge)) = edges.iter().min_by(|a, b| a.0.total_cmp(&b.0)) else { continue };
        match edge {
            0 => top = top.max(o.bottom()),
            1 => bottom = bottom.max(size.y - o.top()),
            2 => left = left.max(o.right()),
            _ => right = right.max(size.x - o.left()),
        }
    }
    if size.x - left - right < 160.0 || size.y - top - bottom < 160.0 {
        return insets;
    }
    [top, left, bottom, right]
}

/// Split `area` around a fold. `None` when the fold does not cross `area` or leaves a pane too
/// small to use. The first pane is the left or the top one.
pub fn split_around_fold(area: Rect, fold: Rect) -> Option<(Rect, Rect)> {
    if !usable(area) || !usable(fold) {
        return None;
    }
    let hit = area.intersect(fold);
    if hit.width() < 1.0 || hit.height() < 1.0 {
        return None;
    }
    if fold.height() >= fold.width() {
        let left = Rect::from_min_max(area.min, pos2(hit.left(), area.bottom()));
        let right = Rect::from_min_max(pos2(hit.right(), area.top()), area.max);
        (left.width() >= MIN_PANE && right.width() >= MIN_PANE).then_some((left, right))
    } else {
        let top = Rect::from_min_max(area.min, pos2(area.right(), hit.top()));
        let bottom = Rect::from_min_max(pos2(area.left(), hit.bottom()), area.max);
        (top.height() >= MIN_PANE && bottom.height() >= MIN_PANE).then_some((top, bottom))
    }
}

/// The two panes of `area` while a fold crosses it.
pub fn panes(ctx: &Context, area: Rect) -> Option<(Rect, Rect)> {
    fold(ctx).and_then(|f| split_around_fold(area, f))
}

/// Two panels sharing `pane`: side by side when both fit, else one over the other.
pub fn pair(pane: Rect, least: f32) -> (Rect, Rect) {
    let c = pane.center();
    if pane.width() >= 2.0 * least {
        (Rect::from_min_max(pane.min, pos2(c.x, pane.bottom())), Rect::from_min_max(pos2(c.x, pane.top()), pane.max))
    } else {
        (Rect::from_min_max(pane.min, pos2(pane.right(), c.y)), Rect::from_min_max(pos2(pane.left(), c.y), pane.max))
    }
}

/// Where a title centred over `bar` goes: over the first pane of a book fold.
pub fn title_center(ctx: &Context, bar: Rect) -> Pos2 {
    match panes(ctx, ctx.content_rect()) {
        Some((first, _)) if bar.left() < first.right() && bar.right() > first.right() => pos2(first.center().x, bar.center().y),
        _ => bar.center(),
    }
}

/// The fold runs top to bottom, like a book.
pub fn book(fold: Rect) -> bool {
    fold.height() >= fold.width()
}

/// Where a dialog or a single screen goes: the left pane of a book fold, the lower pane of a
/// laptop fold, else all of `area`.
pub fn dialog_area(ctx: &Context, area: Rect) -> Rect {
    let Some(f) = fold(ctx) else { return area };
    match split_around_fold(area, f) {
        Some((first, second)) => {
            if book(f) {
                first
            } else {
                second
            }
        }
        None => area,
    }
}

/// The pane of `area` nearest `at`, or `area` without a fold.
pub fn pane_near(ctx: &Context, area: Rect, at: Pos2) -> Rect {
    match panes(ctx, area) {
        Some((a, b)) => {
            if a.distance_sq_to_pos(at) <= b.distance_sq_to_pos(at) {
                a
            } else {
                b
            }
        }
        None => area,
    }
}

/// A modal centred in the dialog area.
pub fn modal(ctx: &Context, id: Id) -> egui::Modal {
    let content = ctx.content_rect();
    let area = dialog_area(ctx, content);
    let offset = area.center() - content.center();
    egui::Modal::new(id).area(egui::Modal::default_area(id).anchor(egui::Align2::CENTER_CENTER, offset))
}

/// A window kept in the dialog area while a fold is active.
pub fn window<'a>(ctx: &Context, window: egui::Window<'a>) -> egui::Window<'a> {
    let content = ctx.content_rect();
    let area = dialog_area(ctx, content);
    if area == content { window } else { window.constrain_to(area) }
}

/// How far a floating `rect` moves to sit inside `pane`.
fn shift_into(rect: Rect, pane: Rect) -> Vec2 {
    let axis = |lo: f32, hi: f32, plo: f32, phi: f32| {
        if hi - lo >= phi - plo || lo < plo {
            plo - lo
        } else if hi > phi {
            phi - hi
        } else {
            0.0
        }
    };
    vec2(axis(rect.left(), rect.right(), pane.left(), pane.right()), axis(rect.top(), rect.bottom(), pane.top(), pane.bottom()))
}

/// Keeps egui's menus and popups on one side of the fold.
struct FoldPlugin;

impl egui::Plugin for FoldPlugin {
    fn debug_name(&self) -> &'static str {
        "duo-fold"
    }

    fn on_end_pass(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let moved_id = Id::unique("duo-moved-popups");
        let before: Vec<LayerId> = ctx.data(|d| d.get_temp(moved_id)).unwrap_or_default();
        let content = ctx.content_rect();
        let Some(f) = fold(&ctx) else {
            if !before.is_empty() {
                for l in before {
                    ctx.set_transform_layer(l, egui::emath::TSTransform::IDENTITY);
                }
                ctx.data_mut(|d| d.remove::<Vec<LayerId>>(moved_id));
            }
            return;
        };
        let popups: Vec<Id> = ctx.viewport(|v| v.this_pass.layers.values().flat_map(|l| l.open_popups.iter().copied()).collect());
        let mut moved = Vec::new();
        for id in popups {
            let layer = LayerId::new(Order::Foreground, id);
            let Some(rect) = ctx.memory(|m| m.area_rect(id)) else { continue };
            if !usable(rect) || !rect.intersects(f) {
                continue;
            }
            let pane = pane_near(&ctx, content, rect.center());
            if pane == content {
                continue;
            }
            let by = shift_into(rect, pane);
            if by != Vec2::ZERO {
                ctx.set_transform_layer(layer, egui::emath::TSTransform::from_translation(by));
                moved.push(layer);
            }
        }
        for l in before {
            if !moved.contains(&l) {
                ctx.set_transform_layer(l, egui::emath::TSTransform::IDENTITY);
            }
        }
        ctx.data_mut(|d| d.insert_temp(moved_id, moved));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect::from_min_size(pos2(x, y), vec2(w, h))
    }

    fn pass(ctx: &Context, size: Vec2, insets: [f32; 4], mut f: impl FnMut(&mut Ui)) {
        let [top, left, bottom, right] = insets;
        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
            safe_area_insets: Some(egui::SafeAreaInsets(egui::epaint::MarginF32 { left, right, top, bottom })),
            ..Default::default()
        };
        let mut out = ctx.run_ui(raw, |ui| f(ui));
        out.textures_delta.clear();
    }

    #[test]
    fn duo_poses_pick_rail_or_bars() {
        assert!(rail(466.0, 678.0), "outer portrait");
        assert!(rail(678.0, 466.0), "outer landscape");
        assert!(!rail(669.0, 951.0), "inner portrait keeps bars");
        assert!(rail(951.0, 669.0), "inner landscape");
        assert!(!rail(440.0, 956.0), "classic tall phone keeps bars");
        assert!(rail(956.0, 440.0), "classic phone landscape");
        assert!(!rail(1024.0, 768.0), "iPad landscape keeps bars");
        assert!(compact(678.0, 466.0), "outer landscape stays the phone layout");
        assert!(!compact(669.0, 951.0), "inner portrait can open the regular layout");
        assert!(compact(951.0, 669.0), "inner landscape uses the rail layout");
    }

    #[test]
    fn a_fold_splits_the_area_and_a_flat_display_does_not() {
        let area = r(0.0, 0.0, 951.0, 669.0);
        let hinge = r(455.5, 0.0, 40.0, 669.0);
        let (a, b) = split_around_fold(area, hinge).expect("fold crosses the scene");
        assert_eq!(a.right(), hinge.left());
        assert_eq!(b.left(), hinge.right());
        assert!(split_around_fold(area, r(1000.0, 0.0, 20.0, 10.0)).is_none());
        assert!(split_around_fold(area, r(20.0, 0.0, 40.0, 669.0)).is_none(), "a sliver is no pane");
    }

    #[test]
    fn the_system_rail_takes_its_column_below_the_camera() {
        let ctx = Context::default();
        let camera = r(382.0, 0.0, 84.0, 170.0);
        assert!(set_scene(&ctx, Scene { edge: BarEdge::Right, occlusions: vec![camera], ..Default::default() }));
        pass(&ctx, vec2(466.0, 678.0), [0.0, 0.0, 34.0, 84.0], |ui| {
            let content = ui.ctx().content_rect();
            let rail = rail_for(ui.ctx(), content).expect("rail");
            assert!(!rail.left);
            assert_eq!(rail.stage, content, "the rail takes nothing from the content");
            assert_eq!(rail.column.left(), 382.0);
            assert_eq!(rail.controls.top(), 170.0);
            assert_eq!(rail.controls.bottom(), 644.0);
        });
        set_scene(&ctx, Scene { edge: BarEdge::Left, ..Default::default() });
        pass(&ctx, vec2(470.0, 669.0), [0.0, 84.0, 34.0, 0.0], |ui| {
            let rail = rail_for(ui.ctx(), ui.ctx().content_rect()).expect("rail");
            assert!(rail.left && rail.column.right() == 84.0);
        });
        set_scene(&ctx, Scene { edge: BarEdge::Horizontal, ..Default::default() });
        pass(&ctx, vec2(956.0, 440.0), [0.0; 4], |ui| assert!(rail_for(ui.ctx(), ui.ctx().content_rect()).is_none()));
    }

    #[test]
    fn reports_are_checked_and_follow_the_zoom() {
        let s = Scene::from_report(3, &[455.5, 0.0, 40.0, 669.0, 0.0, 0.0, 0.0, 0.0, f32::NAN, 0.0, 10.0, 10.0, 867.0, 0.0, 84.0, 120.0, 1.0]);
        assert_eq!(s.edge, BarEdge::Right);
        assert_eq!(s.fold, Some(r(455.5, 0.0, 40.0, 669.0)));
        assert!(s.bar.is_none());
        assert_eq!(s.occlusions, vec![r(867.0, 0.0, 84.0, 120.0)]);
        assert_eq!(Scene::from_report(9, &[]), Scene::default());
        let ctx = Context::default();
        set_scene(&ctx, s);
        ctx.set_zoom_factor(2.0);
        pass(&ctx, vec2(475.5, 334.5), [0.0; 4], |ui| assert_eq!(fold(ui.ctx()), Some(r(227.75, 0.0, 20.0, 334.5))));
    }

    #[test]
    fn an_active_camera_moves_the_content_below_it() {
        let ctx = Context::default();
        set_scene(&ctx, Scene { edge: BarEdge::Right, occlusions: vec![r(867.0, 0.0, 84.0, 120.0), r(677.0, 21.0, 58.0, 37.0)], ..Default::default() });
        assert_eq!(clear_insets(&ctx, vec2(951.0, 669.0), [0.0, 0.0, 34.0, 84.0]), [58.0, 0.0, 34.0, 84.0]);
    }

    #[test]
    fn dialogs_and_menus_stay_off_the_fold() {
        let ctx = Context::default();
        let hinge = r(455.5, 0.0, 40.0, 669.0);
        set_fold(&ctx, Some(hinge));
        let mut dialog = Rect::NOTHING;
        let popup = Id::unique("menu");
        for _ in 0..3 {
            pass(&ctx, vec2(951.0, 669.0), [0.0; 4], |ui| {
                dialog = modal(ui.ctx(), Id::unique("dialog")).show(ui.ctx(), |ui| ui.label("Save changes?")).response.rect;
                egui::Popup::new(popup, ui.ctx().clone(), pos2(440.0, 100.0), LayerId::background()).open(true).show(|ui| {
                    ui.set_width(160.0);
                    ui.label("Menu item");
                });
            });
        }
        assert!(dialog.right() <= hinge.left(), "{dialog:?}");
        let layer = LayerId::new(Order::Foreground, popup);
        let rect = ctx.memory(|m| m.area_rect(popup)).expect("popup");
        let t = ctx.layer_transform_to_global(layer).expect("moved");
        assert!(!(t * rect).intersects(hinge.shrink(0.5)), "{:?}", t * rect);
        set_fold(&ctx, None);
        pass(&ctx, vec2(951.0, 669.0), [0.0; 4], |_| {});
        assert!(ctx.layer_transform_to_global(layer).is_none());
    }
}
