//! Application-owned panel IDs and commands around the shared docking workspace.
//!
//! craft-ui draws the window's panels and the canvas as one layout: a horizontal split of the
//! protected `canvas` panel and a dock at the logical end edge. Until the first docking
//! operation the layout is built each frame from the native dock's state (`crate::dock`), so its
//! groups, tab order, selection, heights and collapse follow that state; from then on
//! `app.ui.docking` holds a craft-ui [`Workspace`]. The layout, hidden panels and their return
//! places, and the lock are craft-ui's; PhotoCraft keeps the panel registry, the collapsed custom
//! groups and where a floated panel docks back.

use crate::dock::Group;
use craft_ui::docking::{
    Action, Column, DockCommand, DockHeights, FloatSpace, Floating, Layout, Location, Node, PanelState, Permissions, Placement, Side, Target, Zone,
};
use craft_ui::layout::{SplitAxis, SplitSize};
use serde_json::{Map, Value, json};

use crate::PhotocraftApp;

/// The saved arrangement: layout, hidden panels with their return places, and the lock.
pub(crate) type Workspace = craft_ui::docking::Workspace<String>;

type Returns = std::collections::BTreeMap<String, Location<String>>;

const PANELS: &[(&str, &str, Group)] = &[
    ("color", "Color", Group::Color),
    ("swatches", "Swatches", Group::Color),
    ("gradients", "Gradients", Group::Color),
    ("patterns", "Patterns", Group::Color),
    ("properties", "Properties", Group::Properties),
    ("adjustments", "Adjustments", Group::Properties),
    ("character", "Character", Group::Character),
    ("paragraph", "Paragraph", Group::Character),
    ("navigator", "Navigator", Group::Navigator),
    ("histogram", "Histogram", Group::Navigator),
    ("info", "Info", Group::Navigator),
    ("history", "History", Group::History),
    ("actions", "Actions", Group::History),
    ("layerComps", "Layer Comps", Group::History),
    ("layers", "Layers", Group::Layers),
    ("channels", "Channels", Group::Layers),
    ("paths", "Paths", Group::Layers),
    ("brushes", "Brushes", Group::Brushes),
];

/// PhotoCraft's wording of craft-ui's docking labels, translated through `tl!`. The others keep
/// craft-ui's English.
const DOCK_LABELS: &[(&str, &str)] = &[
    ("dock.float", "Float Panel"),
    ("dock.close", "Close Panel"),
    ("dock.movePanelTo", "Group with"),
    ("dock.panels", "Panels"),
    ("dock.resize", "Resize panels"),
    ("dock.resizeWindow", "Resize panel window"),
    ("dock.closeGroup", "Close Tab Group"),
    ("dock.floatGroup", "Float Tab Group"),
];

/// Where a panel floats when a command gives no rect: craft-ui places it 24 points inside this
/// area, at (400, 140) on the window.
const FLOAT_AREA: egui::Rect = egui::Rect::from_min_max(egui::pos2(376.0, 116.0), egui::pos2(1400.0, 900.0));
const FLOAT_SIZE: egui::Vec2 = egui::vec2(300.0, 400.0);

/// The dock's least tab width on a touch screen: wider than any panel's name, so no tab
/// shrinks below its natural width (a narrower name keeps its own).
const TOUCH_MIN_TAB_WIDTH: f32 = 400.0;

/// The touch layout in a window narrower than this (points) is narrow: an iPad in portrait
/// (860 points on the largest), but not an 11-inch one in landscape (995).
const NARROW_TOUCH_WIDTH: f32 = 960.0;

/// The dock column's default width in the narrow touch layout, which leaves the canvas most of
/// the screen.
const NARROW_DOCK_WIDTH: f32 = 260.0;

/// The groups the narrow touch layout keeps open: the ones every edit needs.
const NARROW_OPEN: [Group; 2] = [Group::Layers, Group::Properties];

fn area_id() -> egui::Id {
    egui::Id::unique("photocraft-panel-docking")
}

#[cfg(test)]
fn bodies_id() -> egui::Id {
    area_id().with("bodies")
}

/// The body of each panel drawn last frame, the canvas included (screen points).
#[cfg(test)]
pub(crate) fn last_bodies(ctx: &egui::Context) -> Vec<(String, egui::Rect)> {
    ctx.data(|data| data.get_temp::<Vec<(String, egui::Rect)>>(bodies_id())).unwrap_or_default()
}

/// The panel that holds the document area. It never moves, floats, closes or takes tabs, and
/// docks and frames open beside it.
pub(crate) const CANVAS: &str = "canvas";

/// Every other panel may move, float and close; the workspace lock limits them all.
fn permissions(id: &String) -> Permissions {
    if id == CANVAS { Permissions { accepts_splits: true, ..Permissions::PROTECTED } } else { Permissions::default() }
}

/// The width of the dock column in a layout built from the native dock.
fn default_width(pro: bool) -> f32 {
    if pro { 290.0 } else { 300.0 }
}

/// The window id of the Studio themes' floating Properties group in a layout built each frame:
/// the same every time, with the top bit set, where craft-ui's fresh ids never reach.
const PROPERTIES_WINDOW: u64 = (1 << 63) | 0x5052_4f50;

/// The canvas beside `dock`, which is `width` wide, at the logical end edge.
fn with_canvas(dock: Node<String>, width: f32) -> Node<String> {
    Node::Split {
        axis: SplitAxis::Horizontal,
        size: SplitSize::FixedSecond(width),
        first: Box::new(Node::Tabs { panels: vec![CANVAS.to_owned()], active: 0 }),
        second: Box::new(dock),
    }
}

/// A layout saved before the canvas joined it, beside the canvas as it was beside the document
/// area. Layouts that hold the canvas are returned unchanged.
fn beside_canvas(mut layout: Layout<String>) -> Layout<String> {
    if !layout.panels().iter().any(|p| p.as_str() == CANVAS) {
        layout.root = Some(match layout.root.take() {
            Some(root) => with_canvas(root, default_width(false)),
            None => Node::Tabs { panels: vec![CANVAS.to_owned()], active: 0 },
        });
    }
    layout
}

fn docked(layout: &Layout<String>) -> Layout<String> {
    Layout { root: layout.root.clone(), floating: Vec::new() }
}

pub(crate) fn normalize(raw: &str) -> Option<&'static str> {
    PANELS.iter().find(|(id, label, _)| id.eq_ignore_ascii_case(raw.trim()) || label.eq_ignore_ascii_case(raw.trim())).map(|p| p.0)
}

fn registered(id: &str) -> bool {
    id == CANVAS || normalize(id) == Some(id)
}

pub(crate) fn valid(layout: &Layout<String>) -> bool {
    layout.validate().is_ok() && layout.panels().iter().all(|id| registered(id)) && docked(layout).contains(&CANVAS.to_owned())
}

/// craft-ui's checks plus PhotoCraft's registry, for the layout and every hidden panel.
pub(crate) fn valid_workspace(workspace: &Workspace) -> bool {
    workspace.validate().is_ok()
        && valid(&workspace.layout)
        && workspace.saved.as_ref().is_none_or(valid)
        && workspace.hidden.iter().all(|(id, at)| registered(id) && at.anchor.as_deref().is_none_or(registered))
}

/// Read a saved `docking` workspace and where its floating panels dock back. Anything else,
/// such as the bare layouts written before workspaces, gives `None`: the native dock's default.
pub(crate) fn load(saved: &Value) -> Option<(Workspace, Returns)> {
    let docking = saved.get("docking").filter(|v| v.get("layout").is_some())?;
    let mut workspace: Workspace = serde_json::from_value(docking.clone()).ok()?;
    workspace.layout = beside_canvas(workspace.layout);
    workspace.saved = workspace.saved.map(beside_canvas);
    let mut returns: Returns = saved.get("dockingReturns").and_then(|v| serde_json::from_value(v.clone()).ok()).unwrap_or_default();
    returns.retain(|panel, at| registered(panel) && at.floating.is_none() && floats(&workspace.layout, panel));
    valid_workspace(&workspace).then_some((workspace, returns))
}

/// The saved `docking` workspace is from a newer version than craft-ui reads.
pub(crate) fn newer(saved: &Value) -> bool {
    saved.get("docking").and_then(|docking| docking.get("version")).and_then(Value::as_u64).is_some_and(|version| version > u64::from(Workspace::VERSION))
}

fn legacy(app: &PhotocraftApp) -> Layout<String> {
    legacy_layout(app, false)
}

/// The native dock's arrangement as a craft-ui layout: the canvas beside one dock column of the
/// shown groups, top to bottom, with their tab order, selected tab and user-set heights. The
/// Studio themes float Properties over the canvas's top right corner, except in the touch
/// layout, which docks it with the other groups. `all` includes the groups that are not shown,
/// with every tab.
fn legacy_layout(app: &PhotocraftApp, all: bool) -> Layout<String> {
    let pro = app.ui.theme.is_pro();
    let card = !pro && !app.ui.touch;
    let mut groups = Vec::new();
    let mut floating = Vec::new();
    for group in app.ui.dock.order().into_iter().filter(|g| all || g.shown(&app.ui.panels)) {
        let labels = group.tabs(pro);
        let visible = if all { group.tabs(pro).iter().copied().enumerate().collect() } else { app.ui.dock.visible_tabs(group, pro) };
        let panels: Vec<String> = visible.iter().filter_map(|(_, label)| normalize(label).map(str::to_owned)).collect();
        if panels.is_empty() {
            continue;
        }
        let selected = *group.tab_mut(&mut app.ui.dock_tabs.clone());
        let active = labels.get(selected).and_then(|label| normalize(label)).and_then(|id| panels.iter().position(|p| p == id)).unwrap_or(0);
        if group == Group::Properties && card {
            floating.push(Floating::single(panels, active, studio_properties_rect(app)).with_id(PROPERTIES_WINDOW));
            continue;
        }
        let height = app.ui.dock.heights.contains_key(&group).then(|| app.ui.dock.height(group));
        groups.push(craft_ui::docking::Group { height, ..craft_ui::docking::Group::new(panels, active) });
    }
    let (columns, width) = if groups.is_empty() { (Vec::new(), 0.0) } else { (vec![Column::new(groups, default_width(pro))], default_width(pro)) };
    Layout { root: Some(with_canvas(Node::Dock { side: Side::End, columns }, width)), floating }
}

/// Where the Studio themes' Properties card floats: inside the canvas's top right corner.
fn studio_properties_rect(app: &PhotocraftApp) -> [f32; 4] {
    let (width, height) = (320.0, 440.0);
    let canvas = app.last_canvas_rect;
    if canvas.is_positive() && canvas.width() > width + 24.0 {
        [canvas.right() - width - 12.0, canvas.top() + 44.0, width, height]
    } else {
        [120.0, 160.0, width, height]
    }
}

/// The native dock as a workspace: its shown panels, and where each hidden one goes back.
fn legacy_workspace(app: &PhotocraftApp) -> Workspace {
    let layout = legacy(app);
    let hidden = migration_hidden(app, &layout);
    Workspace { hidden, ..Workspace::new(layout) }
}

/// The workspace commands change: the customized one, or the native dock's. The lock is the
/// Lock Workspace preference.
fn workspace_of(app: &PhotocraftApp) -> Result<Workspace, String> {
    let mut workspace = match &app.ui.docking {
        Some(workspace) if !valid_workspace(workspace) => return Err("saved panel layout is invalid; reset the workspace first".into()),
        Some(workspace) => workspace.clone(),
        None => legacy_workspace(app),
    };
    workspace.locked = app.session.prefs().workspace_locked;
    Ok(workspace)
}

fn commit(app: &mut PhotocraftApp, workspace: Workspace, mut returns: Returns) {
    returns.retain(|panel, _| floats(&workspace.layout, panel));
    app.ui.docking = Some(workspace);
    app.ui.docking_returns = returns;
    app.ui.panels.dock = true;
    sync_visibility(app);
}

fn floats(layout: &Layout<String>, panel: &str) -> bool {
    layout.floating.iter().any(|window| window.contains(&panel.to_owned()))
}

// Native collapse flags remain app-owned. An intact native tab group keeps its collapsed
// presentation when the workspace first becomes customizable; mixed custom groups are expanded.
fn collapsed_members(app: &PhotocraftApp, layout: &Layout<String>) -> std::collections::HashSet<String> {
    let mut collapsed: std::collections::HashSet<String> = app.ui.docking_collapsed.iter().cloned().collect();
    for group in layout.root.iter().flat_map(tree_groups).filter(|group| group.minimized) {
        collapsed.extend(group.panels);
    }
    for panels in root_groups(layout) {
        let group = panels.first().and_then(|id| PANELS.iter().find(|p| p.0 == id)).map(|p| p.2);
        if let Some(group) = group.filter(|group| app.ui.dock.is_collapsed(*group)) {
            let pro = app.ui.theme.is_pro();
            let native: Vec<_> = app.ui.dock.visible_tabs(group, pro).iter().filter_map(|(_, name)| normalize(name)).collect();
            if panels.len() == native.len() && panels.iter().all(|panel| native.contains(&panel.as_str())) {
                collapsed.extend(panels.iter().cloned());
            }
        }
    }
    collapsed
}

fn first_root(layout: &Layout<String>, except: &str) -> Option<String> {
    docked(layout).panels().into_iter().find(|p| p.as_str() != except && p.as_str() != CANVAS).cloned()
}

/// Show `panel` if it is not in the layout: a closed panel at its recorded place, one never laid
/// out where the native dock puts it ([`default_place`]).
fn ensure(app: &PhotocraftApp, workspace: &mut Workspace, panel: &str) -> Result<(), String> {
    if workspace.layout.contains(&panel.to_owned()) {
        return Ok(());
    }
    if workspace.hidden.iter().any(|(id, _)| id == panel) {
        let anchor = first_root(&workspace.layout, panel);
        return workspace.set_visible(panel.to_owned(), true, anchor, permissions).map_err(|e| e.to_string());
    }
    let action = default_place(app, &workspace.layout, panel);
    workspace.apply(action, permissions).map(drop).map_err(|e| e.to_string())
}

/// Where the native dock shows `panel` in `layout`: a tab of its group, before the next of the
/// group's tabs; else a new group of the dock column, above the next native group there or below
/// the one before it; else where craft-ui opens a panel.
fn default_place(app: &PhotocraftApp, layout: &Layout<String>, panel: &str) -> Action<String> {
    let open = Action::Open { panel: panel.to_owned(), anchor: None };
    let Some(group) = PANELS.iter().find(|p| p.0 == panel).map(|p| p.2) else { return open };
    let pro = app.ui.theme.is_pro();
    let tabs: Vec<&str> = app.ui.dock.ordered_tabs(group, pro).iter().filter_map(|(_, label)| normalize(label)).collect();
    if let Some(mate) = tabs.iter().find(|id| layout.contains(&id.to_string())) {
        let members = group_members(layout, mate);
        let after = tabs.iter().position(|id| *id == panel).map_or(&[][..], |at| &tabs[at + 1..]);
        let before = after.iter().find(|id| members.iter().any(|m| m == *id)).map(|id| id.to_string());
        return Action::OpenAt { panel: panel.to_owned(), anchor: mate.to_string(), placement: Placement::Tab { before } };
    }
    let order = app.ui.dock.order();
    let Some(at) = order.iter().position(|g| *g == group) else { return open };
    let docked = |g: &Group| PANELS.iter().filter(|p| p.2 == *g).map(|p| p.0).find(|id| in_dock_column(layout, id));
    let new_group =
        |anchor: &str, below: bool| Action::OpenAt { panel: panel.to_owned(), anchor: anchor.to_owned(), placement: Placement::Group { below, height: None } };
    if let Some(anchor) = order[at + 1..].iter().find_map(docked) {
        new_group(anchor, false)
    } else if let Some(anchor) = order[..at].iter().rev().find_map(docked) {
        new_group(anchor, true)
    } else {
        open
    }
}

/// The panel a command names, if any.
fn command_panel(command: &DockCommand<String>) -> Option<&String> {
    use craft_ui::docking::{DockOperation, UiDock};
    match command {
        DockCommand::Move { panel, .. }
        | DockCommand::Float { panel, .. }
        | DockCommand::Dock { panel, .. }
        | DockCommand::Activate { panel }
        | DockCommand::Close { panel }
        | DockCommand::CloseGroup { panel }
        | DockCommand::CloseOthers { panel }
        | DockCommand::Minimize { panel, .. }
        | DockCommand::Iconic { panel, .. }
        | DockCommand::Window { panel, .. } => Some(panel),
        DockCommand::UiDock(UiDock::Operation(
            DockOperation::Open { panel }
            | DockOperation::Activate { panel }
            | DockOperation::Close { panel }
            | DockOperation::Float { panel, .. }
            | DockOperation::Move { panel, .. },
        )) => Some(panel),
        DockCommand::Layout { action: Action::Activate { panel } } | DockCommand::UiDock(UiDock::Action { action: Action::Activate { panel } }) => Some(panel),
        _ => None,
    }
}

/// Commands that bring their panel to the front.
fn reveals(command: &DockCommand<String>) -> bool {
    use craft_ui::docking::{DockOperation, UiDock};
    matches!(
        command,
        DockCommand::Activate { .. }
            | DockCommand::Layout { action: Action::Activate { .. } }
            | DockCommand::UiDock(
                UiDock::Operation(DockOperation::Open { .. } | DockOperation::Activate { .. }) | UiDock::Action { action: Action::Activate { .. } }
            )
    )
}

/// Commands that close their panel, so a hidden one is not shown first.
fn closes(command: &DockCommand<String>) -> bool {
    use craft_ui::docking::{DockOperation, UiDock};
    matches!(
        command,
        DockCommand::Close { .. }
            | DockCommand::CloseGroup { .. }
            | DockCommand::CloseOthers { .. }
            | DockCommand::UiDock(UiDock::Operation(DockOperation::Close { .. }))
    )
}

pub(crate) fn command(app: &mut PhotocraftApp, id: &str, params: &Value) -> Option<Result<Value, String>> {
    if id == "window.panel.group" {
        return Some(group_command(app, params));
    }
    if let Some(panel) = id.strip_prefix("window.panel.").or_else(|| id.strip_prefix("window.toggle.")).and_then(normalize) {
        if app.ui.docking.is_none() && panel != "brushes" && !app.ui.compact {
            return None;
        }
        let layout = app.ui.docking.as_ref().map(|workspace| &workspace.layout);
        let showing = layout.is_some_and(|layout| layout.contains(&panel.to_string()));
        let show = match params.get("show").or_else(|| params.get("on")) {
            // The compact layout shows only the sheet: a panel docked out of sight is not shown.
            None if app.ui.compact => !(in_sheet(app, panel) && layout.is_some_and(|layout| panel_active(layout, panel))),
            None => !showing || layout.is_some_and(|layout| !panel_active(layout, panel) || collapsed_members(app, layout).contains(panel)),
            Some(value) => match value.as_bool() {
                Some(show) => show,
                None => return Some(Err("show must be a boolean".into())),
            },
        };
        if app.ui.compact {
            return Some(if show { open_sheet(app, panel) } else { close_sheet(app) });
        }
        let id = if show { "window.panel.activate" } else { "window.panel.close" };
        return Some(dock_command(app, id, &json!({"panel": panel})));
    }
    if app.ui.compact
        && matches!(id, "window.panel" | "window.panel.activate")
        && let Some(panel) = params.get("panel").and_then(Value::as_str).and_then(normalize)
    {
        return Some(open_sheet(app, panel));
    }
    let id = match id {
        "window.panel" if app.ui.docking.is_some() => "window.panel.activate",
        #[cfg(target_arch = "wasm32")]
        "window.panel.window" => return Some(Err("floating panels stay in the page on the web".into())),
        id if DockCommand::<String>::IDS.contains(&id) => id,
        _ => return None,
    };
    Some(dock_command(app, id, params))
}

pub(crate) fn checked(app: &PhotocraftApp, id: &str) -> Option<bool> {
    let workspace = app.ui.docking.as_ref()?;
    let panel = id.strip_prefix("window.panel.").or_else(|| id.strip_prefix("window.toggle.")).and_then(normalize)?;
    Some(workspace.layout.contains(&panel.to_string()))
}

/// Parse a docking command id and its params as craft-ui's [`DockCommand`] and run it. Panels
/// may be named by id or label, and `onto` stands for `anchor`.
fn dock_command(app: &mut PhotocraftApp, id: &str, params: &Value) -> Result<Value, String> {
    let mut fields = match params {
        Value::Null => Map::new(),
        Value::Object(fields) => fields.clone(),
        _ => return Err("params must be an object".into()),
    };
    if let Some(onto) = fields.remove("onto") {
        fields.entry("anchor").or_insert(onto);
    }
    for key in ["panel", "anchor", "before", "target"] {
        match fields.get(key) {
            None | Some(Value::Null) => {}
            Some(value) => {
                // Docks and frames open beside the canvas, so it may be an anchor or a target.
                let canvas = key != "panel" && value.as_str().is_some_and(|raw| raw.trim().eq_ignore_ascii_case(CANVAS));
                let panel = if canvas { Some(CANVAS) } else { value.as_str().and_then(normalize) };
                let panel = panel.ok_or_else(|| format!("{key} must name a registered panel"))?;
                fields.insert(key.into(), json!(panel));
            }
        }
    }
    fields.insert("command".into(), json!(id));
    let command: DockCommand<String> = serde_json::from_value(Value::Object(fields)).map_err(|error| error.to_string())?;
    run(app, command)
}

/// UI output and automation share this atomic dispatcher: everything applies, or nothing.
fn run(app: &mut PhotocraftApp, command: DockCommand<String>) -> Result<Value, String> {
    if command.is_app_owned() {
        return app_owned(app, command);
    }
    if let DockCommand::Lock { locked } = command {
        let on = locked.unwrap_or(!app.session.prefs().workspace_locked);
        app.session.prefs.edit(|p| p.workspace_locked = on);
        if let Some(workspace) = app.ui.docking.as_mut() {
            workspace.locked = on;
        }
        return Ok(json!({"locked": on}));
    }
    let mut workspace = workspace_of(app)?;
    let mut returns = app.ui.docking_returns.clone();
    let panel = command_panel(&command).cloned();
    // A hidden panel a command moves is shown first, as the Window menu shows it.
    if let Some(panel) = panel.as_ref().filter(|_| !closes(&command)) {
        ensure(app, &mut workspace, panel)?;
    }
    let space = FloatSpace::new(FLOAT_AREA);
    let rtl = crate::direction::is_rtl();
    let closed = match &command {
        DockCommand::Dock { panel, anchor: None, side: None, zone: None, group: false, column: false, .. } if dock_back(&mut workspace, &returns, panel)? => {
            Vec::new()
        }
        DockCommand::Float { panel, x, y, width, height, group: false, column: false } => {
            if let Ok(location) = workspace.layout.location(panel)
                && location.floating.is_none()
            {
                returns.insert(panel.clone(), location);
            }
            let sized = DockCommand::Float {
                panel: panel.clone(),
                x: *x,
                y: *y,
                width: width.or(Some(FLOAT_SIZE.x)),
                height: height.or(Some(FLOAT_SIZE.y)),
                group: false,
                column: false,
            };
            sized.apply(&mut workspace, rtl, &space, permissions).map_err(|e| e.to_string())?
        }
        DockCommand::Window { panel, native } if native.unwrap_or(true) => {
            if workspace.layout.floating.iter().any(|window| window.id == PROPERTIES_WINDOW && window.contains(panel)) {
                return Err("the Properties card stays over the canvas; float the panel out of it first".into());
            }
            if let Ok(location) = workspace.layout.location(panel)
                && location.floating.is_none()
            {
                returns.insert(panel.clone(), location);
            }
            command.apply(&mut workspace, rtl, &space, permissions).map_err(|e| e.to_string())?
        }
        command => command.apply(&mut workspace, rtl, &space, permissions).map_err(|e| e.to_string())?,
    };
    if !valid_workspace(&workspace) {
        return Err("docking action contains an unknown panel".into());
    }
    let reveal = panel.filter(|_| reveals(&command));
    if let Some(panel) = &reveal
        && workspace.layout.panel_state(panel) != PanelState::Front
    {
        // A minimized window opens again; where nothing is minimized the action is refused.
        let _ = workspace.apply(Action::SetMinimized { panel: panel.clone(), minimized: false }, permissions);
    }
    commit(app, workspace, returns);
    if let Some(panel) = &reveal {
        if let Some((_, _, group)) = PANELS.iter().find(|p| p.0 == panel) {
            app.ui.dock.set_collapsed(*group, false);
        }
        app.ui.docking_reveal = Some(panel.clone());
        reveal_group(app, panel);
    }
    let layout = app.ui.docking.as_ref().map(|workspace| &workspace.layout);
    Ok(json!({"panel": command_panel(&command), "layout": layout, "closed": closed}))
}

/// Return a floating panel to where it floated from, if that place is still in the dock.
fn dock_back(workspace: &mut Workspace, returns: &Returns, panel: &String) -> Result<bool, String> {
    let Some(location) = returns.get(panel).filter(|_| floats(&workspace.layout, panel)) else { return Ok(false) };
    if workspace.locked {
        return Err("workspace is locked".into());
    }
    let docked = Layout { root: workspace.layout.root.clone(), floating: Vec::new() };
    if location.anchor.as_ref().is_some_and(|anchor| !docked.contains(anchor)) {
        return Ok(false);
    }
    let mut layout = workspace.layout.clone();
    layout.apply(Action::Close { panel: panel.clone() }).map_err(|e| e.to_string())?;
    if layout.restore(panel.clone(), location).is_err() || !valid(&layout) {
        return Ok(false);
    }
    workspace.layout = layout;
    Ok(true)
}

/// Named workspaces and Reset are PhotoCraft's (Window › Workspace).
fn app_owned(app: &mut PhotocraftApp, command: DockCommand<String>) -> Result<Value, String> {
    let (id, params) = match command {
        DockCommand::Workspace { name } => ("window.workspace.select", json!({"name": name})),
        DockCommand::NewWorkspace { name } => ("window.workspace.newWorkspace", json!({"name": name})),
        DockCommand::DeleteWorkspace { name } => ("window.workspace.deleteWorkspace", json!({"name": name})),
        DockCommand::ResetWorkspace {} => {
            crate::menus::apply_workspace(app);
            return Ok(json!({"workspace": app.ui.workspace}));
        }
        _ => return Err("not a workspace command".into()),
    };
    crate::workspace_ui::menu(app, id, &params).unwrap_or_else(|| Err(format!("`{id}` is not available")))
}

/// Draw the layout, the canvas included, in the space `ui` has left: the customized workspace,
/// else the native dock's arrangement.
pub(crate) fn show(app: &mut PhotocraftApp, ui: &mut egui::Ui) {
    let area = area_id();
    let changed_workspace = ui.ctx().data_mut(|data| {
        let previous = data.get_temp::<u64>(area.with("generation"));
        data.insert_temp(area.with("generation"), app.ui.docking_generation);
        previous.is_some_and(|generation| generation != app.ui.docking_generation)
    });
    if changed_workspace {
        craft_ui::docking::cancel_drag::<String>(ui.ctx(), area);
    }
    if app.ui.docking.as_ref().is_some_and(|workspace| !valid_workspace(workspace)) {
        app.ui.docking = None;
        app.ui.docking_returns.clear();
        let message = "Invalid panel layout; restored the default dock";
        app.ui.status = tl!(message).into();
    }
    if let Some(width) = ui.ctx().data_mut(|data| data.remove_temp::<f32>(crate::panels::dock_width_id())) {
        let range = crate::panels::dock_width_range(ui.ctx().content_rect().width());
        set_dock_width(app, width.clamp(*range.start(), *range.end()));
    }
    native_dock_width(app, ui.ctx());
    if app.ui.compact {
        fit_sheet(app, ui.ctx(), ui.max_rect());
    }
    fit_narrow(app, ui.ctx().content_rect().width());
    let layout = shown_layout(app);
    let collapsed = collapsed_members(app, &layout);
    let layout = presented(layout, &collapsed);
    let full = ui.max_rect();
    let documents = app.session.documents().len();
    let home = app.jobs.opens.is_empty() && app.ui.chrome.shows_home(documents, app.session.prefs().general.auto_show_home_screen);
    let fold = ui.ctx().data(|d| d.get_temp::<(egui::Rect, egui::Rect)>(fold_layout_id())).filter(|_| app.ui.compact);
    let (layout, split) = if let Some(panes) = fold {
        (fold_presented(app, ui.ctx(), layout, panes.1), Some(panes))
    } else if app.ui.compact || !app.ui.touch {
        (layout, None)
    } else if home {
        // The Home Screen takes the whole area where the dock would be stacked or folded.
        let (layout, split) = duo_presented(ui.ctx(), full, layout);
        (if split.is_some() { compact_presented(layout) } else { layout }, None)
    } else {
        duo_presented(ui.ctx(), full, layout)
    };
    let collapsed = if fold.is_some() { collapsed_members(app, &layout) } else { collapsed };
    let fillers = fillers(&layout);
    let reveal = app.ui.docking_reveal.take();
    let t = crate::theme::Tokens::get(ui.ctx());
    // The gaps between the canvas and the dock's groups show the dock, not the window's clear
    // colour (a black seam on iOS, transparency in captures).
    match fold {
        Some((canvas, controls)) => {
            ui.painter().rect_filled(canvas, 0.0, t.dock);
            ui.painter().rect_filled(controls, 0.0, t.dock);
        }
        None => {
            ui.painter().rect_filled(ui.max_rect(), 0.0, t.dock);
        }
    }
    let locked = app.session.prefs().workspace_locked;
    let mut style = craft_ui::docking::DockStyle::from_ui(ui);
    style.tab_height = if t.pro { 28.0 } else { 40.0 };
    style.min_pane = 0.0;
    style.background = t.card;
    (style.tab_background, style.active_background) = tab_backgrounds(&t);
    style.text = t.text;
    style.inactive_text = t.text_dim;
    style.border = egui::Stroke::new(1.0, t.card_border);
    style.accent = t.accent;
    style.right_to_left = crate::direction::is_rtl();
    style.new_dock_zones = true;
    if crate::theme::touch(ui.ctx()) {
        // No hover shows a cut tab's name on a touch screen: tabs keep their whole names and
        // the ones that don't fit go to the overflow menu.
        style.min_tab_width = TOUCH_MIN_TAB_WIDTH;
    }
    let style = style.localized(|key| DOCK_LABELS.iter().find(|(k, _)| *k == key).map(|(_, english)| tl!(english).to_string()));
    let mut dock = craft_ui::docking::DockArea::new(area)
        .locked(locked)
        .auto_collapse_iconic(app.session.prefs().workspace.auto_collapse_icon_panels)
        .input_blocked(modal_open(app, ui.ctx()));
    if let Some(panel) = &reveal {
        dock = dock.raise_panel(panel.clone());
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        dock = dock.native_input_hook(native_input_hook(ui.ctx()));
    }
    let mut commands = Vec::new();
    let strip = style.tab_height;
    let card: std::collections::HashSet<String> =
        layout.floating.iter().filter(|window| window.id == PROPERTIES_WINDOW).flat_map(|window| window.panels().cloned()).collect();
    #[cfg(test)]
    ui.ctx().data_mut(|data| data.insert_temp(bodies_id(), Vec::<(String, egui::Rect)>::new()));
    // The panel windows' passes, inside this call, note their keyboard focus again.
    keyboard_focus(ui.ctx()).lock().unwrap_or_else(|e| e.into_inner()).clear();
    let mut lower = None;
    if let Some((canvas, below)) = split {
        #[cfg(test)]
        ui.ctx().data_mut(|data| data.get_temp_mut_or_default::<Vec<(String, egui::Rect)>>(bodies_id()).push((CANVAS.to_owned(), canvas)));
        let mut top = crate::duo::child(ui, canvas, "duo-canvas");
        crate::panels::canvas_panel(app, &mut top);
        lower = Some(crate::duo::child(ui, below, "duo-dock"));
    }
    let host = lower.as_mut().unwrap_or(ui);
    let mut output = dock.show_customized(
        host,
        &layout,
        &style,
        |id| PANELS.iter().find(|p| p.0 == id).map(|p| tl!(p.1).to_string()).unwrap_or_else(|| id.clone()),
        permissions,
        |id| {
            if id == CANVAS {
                craft_ui::docking::PanelLimits { min: egui::vec2(200.0, 120.0), ..Default::default() }
            } else if collapsed.contains(id) {
                craft_ui::docking::PanelLimits { min: egui::vec2(220.0, 0.0), max: egui::vec2(1_000_000.0, 0.0) }
            } else if fold.is_some() {
                craft_ui::docking::PanelLimits { min: egui::vec2(160.0, 40.0), ..Default::default() }
            } else {
                // The native group's smallest height, tab strip included.
                let height = PANELS.iter().find(|p| p.0 == id).map_or(80.0, |p| p.2.min_height() - strip);
                craft_ui::docking::PanelLimits { min: egui::vec2(220.0, height), ..Default::default() }
            }
        },
        &mut PanelContent { app, collapsed: &collapsed, fillers: &fillers, card: &card, strip, commands: &mut commands },
    );
    if let Some(error) = output.error.take() {
        app.ui.status = error.to_string();
    }
    #[cfg(not(target_arch = "wasm32"))]
    open_window_drops(app, ui.ctx(), std::mem::take(&mut output.window_files));
    // Keys pressed in a floating panel's own OS window run the main window's shortcuts.
    let forwarded = std::mem::take(&mut output.forwarded_events);
    crate::shortcuts::handle_forwarded(app, ui.ctx(), forwarded, output.forwarded_modifiers.unwrap_or_default());
    let mut actions = output.actions;
    if split.is_some() {
        // The stacked dock's columns are this pose's: their sizes and moves stay out of the workspace.
        actions.retain(|a| {
            !matches!(
                a,
                Action::ResizeColumn { .. } | Action::ResizeIconic { .. } | Action::SetIconic { .. } | Action::MoveColumn { .. } | Action::ResizeSplit { .. }
            )
        });
    }
    if fold.is_some() {
        // The fold's dock is a view of the workspace: its tabs switch and its groups fold away,
        // and dragging a panel out opens it as the sheet.
        let docked = layout.root.is_some();
        actions.retain_mut(|a| match a {
            Action::Activate { panel } if docked => {
                ui.ctx().data_mut(|d| d.insert_temp(fold_layout_id().with("tab"), panel.clone()));
                true
            }
            Action::Float { panel, .. } | Action::MovePanel { panel, to: Target::Float { .. } } | Action::MoveGroup { panel, to: Target::Float { .. } }
                if docked =>
            {
                commands.push(("window.panel.activate", json!({"panel": panel})));
                false
            }
            Action::MoveFloating { .. } => false,
            Action::SetMinimized { .. } | Action::Close { .. } | Action::CloseGroup { .. } | Action::CloseWindow { .. } => true,
            _ => !docked,
        });
        if !actions.is_empty() || !commands.is_empty() {
            keep_wide(app);
        }
    }
    pin_group_heights(ui.ctx(), &layout, &mut actions);
    for action in actions {
        let result = match action {
            // A dock group minimizes as PhotoCraft's collapsed group, which the native dock's
            // collapse also sets.
            Action::SetMinimized { panel, minimized } if in_dock_column(&layout, &panel) => {
                group_command(app, &json!({"panel": panel, "operation": if minimized {"collapse"} else {"expand"}}))
            }
            action => app.run("window.panel.layout", json!({"action": action})),
        };
        if let Err(error) = result {
            app.ui.status = error;
        }
    }
    for (id, params) in commands {
        if let Err(error) = app.run(id, params) {
            app.ui.status = error;
        }
    }
}

/// A modal dialog or workspace is open. egui's `Modal` blocks input only in the window it shows
/// in, so the floating panels' own OS windows are blocked meanwhile (`DockArea::input_blocked`).
/// The app's dialogs count from the frame they open; any other egui modal (a format's options,
/// a job's progress) from the frame after it first shows.
pub(crate) fn modal_open(app: &PhotocraftApp, ctx: &egui::Context) -> bool {
    !app.ui.dialogs.is_empty()
        || app.ui.layers_panel_dialog.is_some()
        || app.discard.is_some()
        || app.camera_raw.is_some()
        || crate::distort_ui::modal_workspace(app).is_some()
        || !ctx.memory(|memory| memory.is_above_modal_layer(egui::LayerId::background()))
}

/// The viewports of the floating windows that may have OS windows of their own. Where egui
/// embeds viewports, and on the web, every floating window stays in the main window.
pub(crate) fn native_viewports(app: &PhotocraftApp, ctx: &egui::Context) -> Vec<egui::ViewportId> {
    #[cfg(not(target_arch = "wasm32"))]
    if !ctx.embed_viewports()
        && let Some(workspace) = &app.ui.docking
    {
        return workspace
            .layout
            .floating
            .iter()
            .filter(|window| window.id != PROPERTIES_WINDOW)
            .map(|window| craft_ui::docking::DockArea::<String>::window_viewport(area_id(), window.id))
            .collect();
    }
    let _ = (app, ctx);
    Vec::new()
}

/// The main window's `raw_input_hook` rewrites that floating panels' own windows need too:
/// Ctrl+click is a secondary click on macOS. Each window keeps its own press state.
#[cfg(not(target_arch = "wasm32"))]
fn native_input_hook(ctx: &egui::Context) -> impl FnMut(&egui::Context, &mut egui::RawInput) + Send + 'static {
    type Clicks = std::sync::Arc<std::sync::Mutex<std::collections::HashMap<egui::ViewportId, crate::control_click::ControlClick>>>;
    let clicks = ctx.data_mut(|data| data.get_temp_mut_or_default::<Clicks>(area_id().with("control-click")).clone());
    move |_, raw| {
        let mut clicks = clicks.lock().unwrap_or_else(|e| e.into_inner());
        clicks.entry(raw.viewport_id).or_default().normalize(&mut raw.events, photocraft_engine::APPLE_KEYS);
    }
}

/// The floating panels' own windows where a widget had keyboard focus in their last pass.
type KeyboardFocus = std::sync::Arc<std::sync::Mutex<std::collections::HashSet<egui::ViewportId>>>;

fn keyboard_focus(ctx: &egui::Context) -> KeyboardFocus {
    ctx.data_mut(|data| data.get_temp_mut_or_default::<KeyboardFocus>(area_id().with("keyboard-focus")).clone())
}

/// Another of the app's windows has the keyboard, by this frame's viewport infos: `Some(true)`
/// when it is a floating panel's own window and one of its widgets has keyboard focus.
pub(crate) fn other_window_keyboard(ctx: &egui::Context) -> Option<bool> {
    let window = ctx.input(|i| i.raw.viewports.iter().find(|(id, info)| **id != egui::ViewportId::ROOT && info.focused == Some(true)).map(|(id, _)| *id))?;
    Some(keyboard_focus(ctx).lock().unwrap_or_else(|e| e.into_inner()).contains(&window))
}

/// Files dropped on a floating panel's own OS window open as documents, as files dropped on the
/// main window away from the canvas and the tab strip do, and the main window comes forward.
#[cfg(not(target_arch = "wasm32"))]
fn open_window_drops(app: &mut PhotocraftApp, ctx: &egui::Context, windows: Vec<craft_ui::docking::WindowFiles<String>>) {
    let dropped: Vec<egui::DroppedFileHandle> = windows.into_iter().flat_map(|window| window.dropped).collect();
    if !dropped.is_empty() {
        app.open_dropped(ctx, dropped, None);
        ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Focus);
    }
}

/// A divider drag pins the other open groups of its column at the heights they show, so groups
/// still at their defaults, which give way to the filler, don't shift while one is resized. The
/// last open group fills the column and stays unpinned.
fn pin_group_heights(ctx: &egui::Context, layout: &Layout<String>, actions: &mut Vec<Action<String>>) {
    use craft_ui::docking::{DockArea, Hit};
    let resized: Vec<String> = actions.iter().filter_map(|a| if let Action::ResizeGroup { panel, .. } = a { Some(panel.clone()) } else { None }).collect();
    if resized.is_empty() {
        return;
    }
    let hits = DockArea::<String>::hit_rects(ctx, area_id());
    let mut pins = Vec::new();
    let mut pending: Vec<&Node<String>> = layout.root.iter().collect();
    while let Some(node) = pending.pop() {
        match node {
            Node::Split { first, second, .. } => pending.extend([first.as_ref(), second.as_ref()]),
            Node::Dock { columns, .. } => {
                for column in columns.iter().filter(|c| c.groups.iter().any(|g| g.panels.first().is_some_and(|p| resized.contains(p)))) {
                    let open: Vec<_> = column.groups.iter().filter(|g| !g.minimized).collect();
                    for group in open.iter().take(open.len().saturating_sub(1)).filter(|g| g.height.is_none()) {
                        let Some(first) = group.panels.first().filter(|p| !resized.contains(p)) else { continue };
                        let top = hits
                            .iter()
                            .filter(|(hit, _)| matches!(hit, Hit::Tab(p) | Hit::DragBar(p) if group.panels.contains(p)))
                            .map(|(_, rect)| rect.top())
                            .reduce(f32::min);
                        let bottom =
                            hits.iter().find(|(hit, _)| *hit == Hit::Divider(craft_ui::docking::Divider::Group(first.clone()))).map(|(_, r)| r.center().y);
                        if let (Some(top), Some(bottom)) = (top, bottom) {
                            pins.push(Action::ResizeGroup { panel: first.clone(), height: Some(bottom - top) });
                        }
                    }
                }
            }
            _ => {}
        }
    }
    actions.splice(0..0, pins);
}

/// `ui.set {dockWidth}`: the width of the end dock's outer column.
fn set_dock_width(app: &mut PhotocraftApp, width: f32) {
    let Ok(mut workspace) = workspace_of(app) else { return };
    let outer = match workspace.layout.root.as_ref() {
        Some(Node::Split { second, .. }) => match second.as_ref() {
            Node::Dock { columns, .. } => columns.first().map(|column| (column.width, column.groups.iter().flat_map(|g| g.panels.first()).next().cloned())),
            _ => None,
        },
        _ => None,
    };
    let Some((current, Some(panel))) = outer else { return };
    if current == width {
        return;
    }
    workspace.locked = false;
    if workspace.apply(Action::ResizeColumn { panel, width }, permissions).is_ok() {
        workspace.locked = app.session.prefs().workspace_locked;
        let returns = app.ui.docking_returns.clone();
        commit(app, workspace, returns);
    }
}

/// A dock width saved by earlier versions is in egui's remembered memory under the `dock` side
/// panel's id. The default layout's column takes it once, after the canvas has been laid out so
/// the Studio Properties card keeps its place.
fn native_dock_width(app: &mut PhotocraftApp, ctx: &egui::Context) {
    let id = crate::panels::panel_state_id(ctx, "dock");
    let Some(state) = ctx.data_mut(|data| data.get_persisted::<egui::PanelState>(id)) else { return };
    if app.ui.docking.is_none() && !app.last_canvas_rect.is_positive() {
        return;
    }
    ctx.data_mut(|data| data.remove::<egui::PanelState>(id));
    let pro = app.ui.theme.is_pro();
    let range = crate::panels::dock_width_range(ctx.content_rect().width());
    let width = state.size().x;
    if app.ui.docking.is_none() && width.is_finite() && (width - default_width(pro)).abs() >= 1.0 {
        set_dock_width(app, width.clamp(*range.start(), *range.end()));
    }
}

/// A tab group's strip and its active tab. Studio themes leave the strip transparent over the
/// dock's card; a floating group has no card behind it, so the canvas showed through its titles
/// (#4509). The active tab is the card; where the strip is the card's colour too, it takes the
/// accent tint, or it would only differ from the others by a slightly brighter title.
fn tab_backgrounds(t: &crate::theme::Tokens) -> (egui::Color32, egui::Color32) {
    let strip = if t.tab_strip.a() == 0 { t.card } else { t.tab_strip };
    let active = if strip == t.card { t.card.blend(t.accent_soft) } else { t.card };
    (strip, active)
}

/// `layout` as drawn: a dock group whose panels are all collapsed shows only its tab strip.
fn presented(mut layout: Layout<String>, collapsed: &std::collections::HashSet<String>) -> Layout<String> {
    let mut pending: Vec<&mut Node<String>> = layout.root.iter_mut().collect();
    while let Some(node) = pending.pop() {
        match node {
            Node::Split { first, second, .. } => pending.extend([first.as_mut(), second.as_mut()]),
            Node::Dock { columns, .. } => {
                for group in columns.iter_mut().flat_map(|c| c.groups.iter_mut()) {
                    group.minimized |= group.panels.iter().all(|id| collapsed.contains(id));
                }
            }
            _ => {}
        }
    }
    layout
}

/// `layout` as the compact layout draws it: the canvas alone, under the floating sheet. The
/// docked panels, and the Studio themes' Properties card (which would cover a phone's canvas;
/// the rail opens Properties in the sheet instead), keep their places for when the window is
/// wide again.
fn compact_presented(layout: Layout<String>) -> Layout<String> {
    let floating = layout.floating.into_iter().filter(|window| window.id != PROPERTIES_WINDOW).collect();
    Layout { root: Some(Node::Tabs { panels: vec![CANVAS.to_owned()], active: 0 }), floating }
}

/// The workspace's layout as it is shown: the compact layout's presentation, and no Properties
/// card while no document is open.
fn shown_layout(app: &PhotocraftApp) -> Layout<String> {
    let layout = match &app.ui.docking {
        Some(workspace) => workspace.layout.clone(),
        None => legacy(app),
    };
    let layout = if app.ui.compact {
        compact_presented(layout)
    } else if app.ui.narrow {
        narrow_presented(layout, default_width(app.ui.theme.is_pro()))
    } else {
        layout
    };
    if app.session.documents().is_empty() { without_properties_card(layout) } else { layout }
}

/// `layout` as the narrow touch layout draws it: dock columns still at the default width
/// (`default`) narrow to [`NARROW_DOCK_WIDTH`]. A width the user dragged to is kept, and the
/// workspace keeps the default for when the window is wide again.
fn narrow_presented(mut layout: Layout<String>, default: f32) -> Layout<String> {
    let mut pending: Vec<&mut Node<String>> = layout.root.iter_mut().collect();
    while let Some(node) = pending.pop() {
        match node {
            Node::Split { first, second, size, .. } => {
                if let SplitSize::FixedSecond(width) = size
                    && matches!(second.as_ref(), Node::Dock { .. })
                    && (*width - default).abs() < 0.5
                {
                    *width = NARROW_DOCK_WIDTH;
                }
                pending.extend([first.as_mut(), second.as_mut()]);
            }
            Node::Dock { columns, .. } => {
                for column in columns.iter_mut().filter(|column| (column.width - default).abs() < 0.5) {
                    column.width = NARROW_DOCK_WIDTH;
                }
            }
            _ => {}
        }
    }
    layout
}

/// A portrait touch view narrower than this (view points) stacks the dock under the canvas:
/// beside it the dock would take half the width.
const STACKED_VIEW_WIDTH: f32 = 720.0;

/// The share of the dock area the stacked dock takes.
const STACKED_SHARE: f32 = 0.42;

/// `layout` for a fold or a narrow portrait touch view. A fold gives the canvas one side and the
/// dock the other; a narrow portrait view puts the dock under the canvas in two columns. The
/// workspace itself is unchanged.
fn duo_presented(ctx: &egui::Context, area: egui::Rect, mut layout: Layout<String>) -> (Layout<String>, Option<(egui::Rect, egui::Rect)>) {
    let Some(Node::Split { axis: SplitAxis::Horizontal, first, second, .. }) = layout.root.as_ref() else { return (layout, None) };
    let (Node::Tabs { panels, .. }, Node::Dock { side, columns }) = (first.as_ref(), second.as_ref()) else { return (layout, None) };
    if panels.len() != 1 || panels.first().is_none_or(|p| p != CANVAS) || columns.is_empty() || !area.is_finite() {
        return (layout, None);
    }
    let fold = crate::duo::fold(ctx);
    let panes = fold.and_then(|f| crate::duo::split_around_fold(area, f));
    let view = ctx.viewport_rect().size() * ctx.zoom_factor();
    let stacked = match (fold, panes) {
        (Some(f), Some(panes)) if !crate::duo::book(f) => Some(panes),
        (Some(_), Some((left, right))) => {
            let (canvas, dock) = if crate::direction::is_rtl() { (right, left) } else { (left, right) };
            let width = (dock.width() / columns.len() as f32).max(1.0);
            let columns = columns.iter().cloned().map(|c| Column { width, ..c }).collect();
            layout.root = Some(Node::Dock { side: *side, columns });
            return (layout, Some((canvas, dock)));
        }
        _ if view.x < STACKED_VIEW_WIDTH && view.y > view.x && area.height() >= 400.0 => {
            let height = (area.height() * STACKED_SHARE).max(200.0);
            let seam = area.bottom() - height;
            Some((egui::Rect::from_min_max(area.min, egui::pos2(area.right(), seam - 2.0)), egui::Rect::from_min_max(egui::pos2(area.left(), seam), area.max)))
        }
        _ => None,
    };
    let Some((canvas, below)) = stacked else { return (layout, None) };
    let groups: Vec<_> = columns.iter().flat_map(|c| c.groups.iter().cloned()).map(|g| craft_ui::docking::Group { height: None, ..g }).collect();
    if groups.is_empty() {
        return (layout, None);
    }
    layout.root = Some(Node::Dock { side: Side::End, columns: stacked_columns(groups, below.width()) });
    (layout, Some((canvas, below)))
}

/// Dock groups filling `width`: two columns when there is room for them.
fn stacked_columns(groups: Vec<craft_ui::docking::Group<String>>, width: f32) -> Vec<Column<String>> {
    let open: Vec<usize> = groups.iter().enumerate().filter(|(_, g)| !g.minimized).map(|(i, _)| i).collect();
    if width >= 440.0 && open.len() >= 2 {
        let cut = open.get(open.len() / 2).copied().unwrap_or(groups.len() / 2);
        let mut head = groups;
        let tail = head.split_off(cut.min(head.len()));
        let half = width / 2.0;
        // Columns run from the end edge inwards.
        vec![Column::new(tail, half), Column::new(head, half)]
    } else {
        vec![Column::new(groups, width)]
    }
}

/// Turns the narrow touch layout on or off for a window `window_width` points wide.
fn fit_narrow(app: &mut PhotocraftApp, window_width: f32) {
    app.set_narrow(app.ui.touch && !app.ui.compact && window_width.is_finite() && window_width < NARROW_TOUCH_WIDTH);
}

/// The panels of the groups the narrow touch layout shows collapsed.
fn narrowed_panel(app: &PhotocraftApp, panel: &str) -> bool {
    PANELS.iter().any(|(id, _, group)| *id == panel && app.ui.dock.narrowed.contains(group))
}

/// `layout` without the floating Properties card. With no document open it has no properties to
/// show and would only cover the Home Screen; the workspace keeps it for the next document.
fn without_properties_card(mut layout: Layout<String>) -> Layout<String> {
    layout.floating.retain(|window| window.id != PROPERTIES_WINDOW);
    layout
}

/// The compact layout's sheet in the dock area `area`: its full width, over a little more than
/// the bottom half, room for an adjustment's Properties (at least 200 points tall, at most 520).
fn sheet_rect(area: egui::Rect) -> [f32; 4] {
    const MARGIN: f32 = 6.0;
    let height = (area.height() * 0.55).clamp(200.0_f32.min(area.height() - 2.0 * MARGIN), 520.0).max(0.0);
    [area.left() + MARGIN, area.bottom() - MARGIN - height, (area.width() - 2.0 * MARGIN).max(0.0), height]
}

/// The canvas's and the controls' sides of a fold across `area`: the controls take the side
/// beside the rail, or the lower side of a laptop fold.
pub(crate) fn fold_panes(ctx: &egui::Context, area: egui::Rect, rail_left: Option<bool>) -> Option<(egui::Rect, egui::Rect)> {
    let fold = crate::duo::fold(ctx)?;
    let (first, second) = crate::duo::split_around_fold(area, fold)?;
    let left = rail_left.unwrap_or_else(|| crate::duo::reported(ctx).edge == crate::duo::BarEdge::Left);
    Some(if crate::duo::book(fold) && left { (second, first) } else { (first, second) })
}

fn fold_layout_id() -> egui::Id {
    egui::Id::unique("duo-fold-layout")
}

/// Where [`show`] puts the canvas and the panels while a fold is active.
pub(crate) fn set_fold_layout(ctx: &egui::Context, panes: Option<(egui::Rect, egui::Rect)>) {
    ctx.data_mut(|d| match panes {
        Some(p) => {
            d.insert_temp(fold_layout_id(), p);
        }
        None => d.remove::<(egui::Rect, egui::Rect)>(fold_layout_id()),
    });
}

/// The panels on a fold's control side: the open sheet, else the workspace's dock.
fn fold_presented(app: &PhotocraftApp, ctx: &egui::Context, mut layout: Layout<String>, pane: egui::Rect) -> Layout<String> {
    layout.root = None;
    if !layout.floating.is_empty() {
        return layout;
    }
    let dock = match &app.ui.docking {
        Some(workspace) => workspace.layout.clone(),
        None => legacy(app),
    };
    let collapsed = collapsed_members(app, &dock);
    let dock = presented(dock, &collapsed);
    let mut groups = Vec::new();
    let mut pending: Vec<&Node<String>> = dock.root.iter().collect();
    while let Some(node) = pending.pop() {
        match node {
            Node::Split { first, second, .. } => pending.extend([second.as_ref(), first.as_ref()]),
            Node::Dock { columns, .. } => {
                groups.extend(columns.iter().flat_map(|c| c.groups.iter().cloned()).map(|g| craft_ui::docking::Group { height: None, ..g }));
            }
            _ => {}
        }
    }
    if !groups.is_empty() {
        let tab = ctx.data(|d| d.get_temp::<String>(fold_layout_id().with("tab")));
        let mut columns = stacked_columns(groups, pane.width());
        for column in &mut columns {
            fit_fold_column(column, pane.height(), tab.as_deref());
        }
        layout.root = Some(Node::Dock { side: Side::End, columns });
    }
    layout
}

/// Shares a fold column's `height` among its groups. A column too short for them shows them as
/// one group of tabs, on `tab` when it holds it.
fn fit_fold_column(column: &mut Column<String>, height: f32, tab: Option<&str>) {
    const ROOMY: f32 = 170.0;
    let open = column.groups.iter().filter(|g| !g.minimized).count();
    if open > 1 && height < ROOMY * open as f32 {
        let mut groups = std::mem::take(&mut column.groups).into_iter();
        let mut merged: Vec<craft_ui::docking::Group<String>> = Vec::new();
        let mut rest = Vec::new();
        for group in &mut groups {
            if group.minimized {
                rest.push(group);
            } else {
                merged.push(group);
            }
        }
        let Some(mut last) = merged.pop() else { return };
        let shown = last.panels.get(last.active).cloned();
        let mut panels: Vec<String> = merged.into_iter().flat_map(|g| g.panels).collect();
        panels.append(&mut last.panels);
        let active = tab.and_then(|t| panels.iter().position(|p| p == t)).or_else(|| shown.and_then(|s| panels.iter().position(|p| *p == s))).unwrap_or(0);
        rest.push(craft_ui::docking::Group { panels, active, height: None, ..last });
        column.groups = rest;
        return;
    }
    let closed = column.groups.len() - open;
    let room = (height - 16.0 - 40.0 * closed as f32).max(0.0);
    // The last open group takes the most.
    let share = room / (open as f32 + 0.4);
    let mut left = open;
    for group in column.groups.iter_mut().filter(|g| !g.minimized) {
        left -= 1;
        group.height = (left > 0 && share > 0.0).then_some(share);
    }
}

/// The sheet while a fold crosses `area`: the whole control side.
fn folded_sheet_rect(ctx: &egui::Context, area: egui::Rect) -> [f32; 4] {
    let panes = ctx.data(|d| d.get_temp::<(egui::Rect, egui::Rect)>(fold_layout_id())).or_else(|| fold_panes(ctx, area, None));
    let Some((_, pane)) = panes else { return sheet_rect(area) };
    let r = pane.shrink(6.0);
    [r.left(), r.top(), r.width().max(0.0), r.height().max(0.0)]
}

/// Keeps the sheet on the dock area `area` as it changes (rotation, Split View, the keyboard).
fn fit_sheet(app: &mut PhotocraftApp, ctx: &egui::Context, area: egui::Rect) {
    let sheet = folded_sheet_rect(ctx, area);
    if !sheet.iter().all(|v| v.is_finite()) || app.ui.compact_sheet == Some(sheet) {
        return;
    }
    let moved = app.ui.compact_sheet.replace(sheet).is_some();
    if !moved || sheet_panels(app).is_empty() {
        return;
    }
    keep_wide(app);
    for panel in sheet_panels(app).into_iter().take(1) {
        let [x, y, width, height] = sheet;
        // A floating window's group is the sheet's tabs.
        if let Err(error) = dock_command(app, "window.panel.float", &json!({"panel": panel, "group": true, "x": x, "y": y, "width": width, "height": height})) {
            app.ui.status = error;
        }
    }
}

/// The panels in floating windows, the Studio themes' Properties card aside: the compact
/// layout's sheet.
fn sheet_panels(app: &PhotocraftApp) -> Vec<String> {
    app.ui
        .docking
        .as_ref()
        .map(|workspace| workspace.layout.floating.iter().filter(|window| window.id != PROPERTIES_WINDOW).flat_map(|window| window.panels().cloned()).collect())
        .unwrap_or_default()
}

/// The compact layout's sheet holds a panel.
/// The top of the compact layout's sheet in screen points while it is open: the highest of its
/// windows inside the app's viewport (a minimized one shows only its title bar and is left out).
pub(crate) fn sheet_top(app: &PhotocraftApp) -> Option<f32> {
    if !app.ui.compact {
        return None;
    }
    app.ui
        .docking
        .as_ref()?
        .layout
        .floating
        .iter()
        .filter(|window| window.id != PROPERTIES_WINDOW && !window.minimized && window.native.is_none())
        .map(|window| window.rect[1])
        .filter(|top| top.is_finite())
        .min_by(f32::total_cmp)
}

pub(crate) fn sheet_open(app: &PhotocraftApp) -> bool {
    app.ui.compact && !sheet_panels(app).is_empty()
}

/// The compact layout's sheet holds `panel`.
fn in_sheet(app: &PhotocraftApp, panel: &str) -> bool {
    sheet_panels(app).iter().any(|p| p == panel)
}

/// Opens `panel` with its tab group's shown tabs in the compact layout's sheet, its tab
/// selected. The panels the sheet held go back to their dock places, out of sight until the
/// window is wide again.
fn open_sheet(app: &mut PhotocraftApp, panel: &str) -> Result<Value, String> {
    keep_wide(app);
    let tabs = sheet_tabs(app, panel);
    for other in sheet_panels(app).into_iter().filter(|p| !tabs.contains(&p.as_str())) {
        close_sheet_panel(app, &other)?;
    }
    let [x, y, width, height] = app.ui.compact_sheet.unwrap_or_else(|| sheet_rect(FLOAT_AREA));
    let result = dock_command(app, "window.panel.float", &json!({"panel": panel, "x": x, "y": y, "width": width, "height": height}))?;
    for tab in tabs.iter().filter(|tab| **tab != panel) {
        dock_command(app, "window.panel.move", &json!({"panel": tab, "anchor": panel, "zone": "tab"}))?;
    }
    dock_command(app, "window.panel.activate", &json!({"panel": panel}))?;
    app.ui.docking_reveal = Some(panel.to_owned());
    Ok(result)
}

/// `panel` and the other tabs its group shows in the wide layout, in the group's order.
fn sheet_tabs(app: &PhotocraftApp, panel: &str) -> Vec<&'static str> {
    let Some(group) = PANELS.iter().find(|p| p.0 == panel).map(|p| p.2) else { return Vec::new() };
    let layout = match app.ui.compact_wide.as_ref().map_or(&app.ui.docking, |wide| &wide.docking) {
        Some(workspace) => workspace.layout.clone(),
        None => legacy(app),
    };
    PANELS.iter().filter(|p| p.2 == group && (p.0 == panel || layout.contains(&p.0.to_owned()))).map(|p| p.0).collect()
}

/// Takes `panel` out of the compact layout's sheet: back to its dock place, or hidden when it
/// has none.
fn close_sheet_panel(app: &mut PhotocraftApp, panel: &str) -> Result<Value, String> {
    dock_command(app, "window.panel.dock", &json!({"panel": panel})).or_else(|_| dock_command(app, "window.panel.close", &json!({"panel": panel})))
}

/// Closes the compact layout's sheet, its panels back to their dock places.
fn close_sheet(app: &mut PhotocraftApp) -> Result<Value, String> {
    keep_wide(app);
    for panel in sheet_panels(app) {
        close_sheet_panel(app, &panel)?;
    }
    Ok(Value::Null)
}

/// Sets the wide layout aside before the compact layout first rearranges the panels.
fn keep_wide(app: &mut PhotocraftApp) {
    if app.ui.compact_wide.is_none() {
        app.ui.compact_wide = Some(crate::state::WideLayout {
            docking: app.ui.docking.clone(),
            returns: app.ui.docking_returns.clone(),
            collapsed: app.ui.docking_collapsed.clone(),
        });
    }
}

impl PhotocraftApp {
    /// Switches the phone layout ([`crate::state::UiState::compact`]) on or off. An embedder
    /// sets it from its window's size class. The wide layout comes back as it was before the
    /// compact one opened its sheets.
    pub fn set_compact(&mut self, on: bool) {
        if self.ui.compact == on {
            return;
        }
        self.ui.compact = on;
        self.ui.compact_sheet = None;
        if !on && let Some(wide) = self.ui.compact_wide.take() {
            self.ui.docking = wide.docking;
            self.ui.docking_returns = wide.returns;
            self.ui.docking_collapsed = wide.collapsed;
            self.ui.docking_generation = self.ui.docking_generation.wrapping_add(1);
        }
    }

    /// The phone layout is on ([`Self::set_compact`]).
    pub fn compact(&self) -> bool {
        self.ui.compact
    }

    /// Switches the touch layout ([`crate::state::UiState::touch`]) on or off for `ctx`: an
    /// embedder on a touch screen turns it on once, before the first frame.
    pub fn set_touch(&mut self, ctx: &egui::Context, on: bool) {
        crate::theme::set_touch(ctx, on);
        if self.ui.touch != on {
            self.ui.touch = on;
            self.ui.docking_generation = self.ui.docking_generation.wrapping_add(1);
        }
    }

    /// Switches the narrow touch layout ([`crate::state::UiState::narrow`]) on or off. On, the
    /// shown groups other than Layers and Properties show collapsed to their tab strips (a tap
    /// opens one); off, the ones still collapsed that way open again.
    pub(crate) fn set_narrow(&mut self, on: bool) {
        if self.ui.narrow == on {
            return;
        }
        self.ui.narrow = on;
        let groups = if on {
            // A group the user collapsed in a customized workspace is collapsed already.
            let custom: Vec<Group> = self.ui.docking_collapsed.iter().filter_map(|id| PANELS.iter().find(|p| p.0 == id.as_str()).map(|p| p.2)).collect();
            let panels = &self.ui.panels;
            self.ui.dock.order().into_iter().filter(|g| !NARROW_OPEN.contains(g) && g.shown(panels) && !custom.contains(g)).collect()
        } else {
            Vec::new()
        };
        self.ui.dock.narrow(groups);
        self.ui.docking_generation = self.ui.docking_generation.wrapping_add(1);
    }
}

/// The panels of each dock column's last open group, which fills the column.
fn fillers(layout: &Layout<String>) -> std::collections::HashSet<String> {
    let mut out = std::collections::HashSet::new();
    let mut pending: Vec<&Node<String>> = layout.root.iter().collect();
    while let Some(node) = pending.pop() {
        match node {
            Node::Split { first, second, .. } => pending.extend([first.as_ref(), second.as_ref()]),
            Node::Dock { columns, .. } => {
                for column in columns {
                    out.extend(column.groups.iter().rev().find(|g| !g.minimized).into_iter().flat_map(|g| g.panels.iter().cloned()));
                }
            }
            _ => {}
        }
    }
    out
}

fn body(app: &mut PhotocraftApp, ui: &mut egui::Ui, id: &str) {
    let Some((_, label, group)) = PANELS.iter().find(|p| p.0 == id) else { return };
    let pro = crate::theme::Tokens::get(ui.ctx()).pro;
    let Some(tab) = group.tabs(pro).iter().position(|name| name == label) else { return };
    // The native group's selected tab is this panel while its body draws, so a custom group
    // holding several of the group's panels keeps the selection `sync_visibility` chose.
    let shown = std::mem::replace(group.tab_mut(&mut app.ui.dock_tabs), tab);
    if group.scrolls_itself(tab) {
        ui.set_min_height(ui.available_height().max(0.0));
        crate::panels::dock_body(app, ui, *group, tab);
    } else {
        crate::panels::offer_color_field_fill(ui, pro, *group, tab);
        // No scroll fade: it darkens real colours, swatches and previews at the edge (#2726).
        ui.spacing_mut().scroll.fade.strength = 0.0;
        egui::ScrollArea::vertical()
            .id_salt(("shared-panel-body", id))
            .auto_shrink([false, false])
            .show(ui, |ui| crate::panels::dock_body(app, ui, *group, tab));
    }
    let selected = *group.tab_mut(&mut app.ui.dock_tabs);
    if selected == tab {
        *group.tab_mut(&mut app.ui.dock_tabs) = shown;
    } else if let Some(label) = group.tabs(pro).get(selected) {
        let _ = app.run("window.panel.activate", json!({"panel":label}));
    }
}

/// Where tests find panels and docking controls as drawn last frame.
#[cfg(test)]
pub(crate) mod probe {
    use super::*;
    use craft_ui::docking::{DockArea, Hit};
    use egui::Rect;

    pub(crate) fn hit_rect(ctx: &egui::Context, hit: &Hit<String>) -> Option<Rect> {
        DockArea::<String>::hit_rects(ctx, area_id()).into_iter().find(|(drawn, _)| drawn == hit).map(|(_, rect)| rect)
    }

    pub(crate) fn tab_rect(ctx: &egui::Context, panel: &str) -> Option<Rect> {
        hit_rect(ctx, &Hit::Tab(panel.to_owned()))
    }

    /// The body of `panel`, when it is its group's selected tab.
    pub(crate) fn panel_rect(ctx: &egui::Context, panel: &str) -> Option<Rect> {
        last_bodies(ctx).into_iter().find(|(id, _)| id == panel).map(|(_, rect)| rect)
    }

    /// The panels of the tab group holding `panel`, in tab order.
    pub(crate) fn group_of(app: &PhotocraftApp, panel: &str) -> Vec<String> {
        let layout = app.ui.docking.as_ref().map_or_else(|| legacy(app), |workspace| workspace.layout.clone());
        group_members(&layout, panel)
    }

    /// The tab group holding `panel`: its tab strip and its selected panel's body.
    pub(crate) fn group_rect(app: &PhotocraftApp, ctx: &egui::Context, panel: &str) -> Option<Rect> {
        let members = group_of(app, panel);
        let strip = DockArea::<String>::hit_rects(ctx, area_id()).into_iter().filter_map(|(hit, rect)| match hit {
            Hit::Tab(p) | Hit::DragBar(p) | Hit::Border(p) | Hit::Overflow(p) => members.contains(&p).then_some(rect),
            _ => None,
        });
        let bodies = last_bodies(ctx).into_iter().filter_map(|(id, rect)| members.contains(&id).then_some(rect));
        strip.chain(bodies).reduce(|a, b| a.union(b))
    }

    /// [`group_rect`] of the first panel of the native `group` that is laid out.
    pub(crate) fn native_group_rect(app: &PhotocraftApp, ctx: &egui::Context, group: Group) -> Option<Rect> {
        PANELS.iter().filter(|p| p.2 == group).find_map(|p| group_rect(app, ctx, p.0))
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod compact_tests;

#[cfg(test)]
mod narrow_tests;

#[cfg(test)]
#[cfg(not(target_arch = "wasm32"))]
mod native_tests;

/// Return positions for panels already hidden in a legacy workspace.
fn migration_hidden(app: &PhotocraftApp, visible: &Layout<String>) -> Vec<(String, Location<String>)> {
    let full = legacy_layout(app, true);
    PANELS
        .iter()
        .filter(|(id, _, _)| !visible.contains(&id.to_string()))
        .filter_map(|(id, _, _)| full.location(&id.to_string()).ok().map(|at| ((*id).to_owned(), at)))
        .collect()
}

/// A tab group of a layout tree.
struct TabGroup {
    panels: Vec<String>,
    active: usize,
    /// In a dock column, where craft-ui minimizes it to its tab strip.
    dock: bool,
    minimized: bool,
}

/// The tab groups of a tree, top to bottom: frames, each accordion entry, and each dock
/// column's groups.
fn tree_groups(root: &Node<String>) -> Vec<TabGroup> {
    let mut out = Vec::new();
    let mut pending = vec![root];
    while let Some(node) = pending.pop() {
        match node {
            Node::Split { first, second, .. } => pending.extend([second.as_ref(), first.as_ref()]),
            Node::Tabs { panels, active } => out.push(TabGroup { panels: panels.clone(), active: *active, dock: false, minimized: false }),
            Node::Stack { entries } => out.extend(entries.iter().map(|e| TabGroup { panels: vec![e.panel.clone()], active: 0, dock: false, minimized: false })),
            Node::Dock { columns, .. } => out.extend(columns.iter().flat_map(|c| &c.groups).map(|g| TabGroup {
                panels: g.panels.clone(),
                active: g.active,
                dock: true,
                minimized: g.minimized,
            })),
            _ => {}
        }
    }
    out
}

/// The tab group holding `panel` in a tree; an accordion entry is a group of its own.
fn tree_group(root: &Node<String>, panel: &str) -> Option<Vec<String>> {
    tree_groups(root).into_iter().find(|group| group.panels.iter().any(|id| id == panel)).map(|group| group.panels)
}

/// Is `panel` in a group of a docked dock column?
fn in_dock_column(layout: &Layout<String>, panel: &str) -> bool {
    layout.root.iter().flat_map(tree_groups).any(|group| group.dock && group.panels.iter().any(|id| id == panel))
}

fn group_members(layout: &Layout<String>, panel: &str) -> Vec<String> {
    layout.root.iter().chain(layout.floating.iter().map(|window| &window.root)).find_map(|root| tree_group(root, panel)).unwrap_or_default()
}

fn reveal_group(app: &mut PhotocraftApp, panel: &str) {
    if let Some(workspace) = &app.ui.docking {
        let members = group_members(&workspace.layout, panel);
        app.ui.docking_collapsed.retain(|id| !members.contains(id));
        for id in members {
            if let Some((_, _, group)) = PANELS.iter().find(|p| p.0 == id) {
                app.ui.dock.set_collapsed(*group, false);
            }
        }
    }
}

pub(crate) fn rail_on(app: &PhotocraftApp, group: Group) -> bool {
    if app.ui.compact {
        return PANELS.iter().any(|p| p.2 == group && in_sheet(app, p.0));
    }
    app.ui.docking.as_ref().is_some_and(|workspace| {
        let layout = &workspace.layout;
        let collapsed = collapsed_members(app, layout);
        PANELS.iter().filter(|p| p.2 == group).any(|p| layout.contains(&p.0.to_owned()) && !collapsed.contains(p.0))
    })
}

/// The compact layout's sheet shows `panel` as its selected tab.
pub(crate) fn sheet_shows(app: &PhotocraftApp, panel: &str) -> bool {
    app.ui.compact && in_sheet(app, panel) && app.ui.docking.as_ref().is_some_and(|workspace| panel_active(&workspace.layout, panel))
}

/// A phone tab for one panel rather than a group: opens the sheet on `panel` (or switches the
/// open sheet to it), or closes the sheet when it already shows `panel`.
pub(crate) fn sheet_toggle(app: &mut PhotocraftApp, panel: &str) {
    let result = if sheet_shows(app, panel) {
        close_sheet(app)
    } else if in_sheet(app, panel) {
        dock_command(app, "window.panel.activate", &json!({"panel": panel}))
    } else {
        open_sheet(app, panel)
    };
    if let Err(error) = result {
        app.ui.status = error;
    }
}

pub(crate) fn rail_click(app: &mut PhotocraftApp, group: Group) {
    if app.ui.compact {
        let shown = PANELS.iter().find(|p| p.2 == group && in_sheet(app, p.0)).map(|p| p.0);
        let result = match shown {
            Some(_) => close_sheet(app),
            None => match group.tabs(app.ui.theme.is_pro()).get(*group.tab_mut(&mut app.ui.dock_tabs)).and_then(|label| normalize(label)) {
                Some(panel) => open_sheet(app, panel),
                None => return,
            },
        };
        if let Err(error) = result {
            app.ui.status = error;
        }
        return;
    }
    let Some(workspace) = app.ui.docking.as_ref() else { return };
    let layout = &workspace.layout;
    let floating = PANELS.iter().filter(|p| p.2 == group).any(|p| floats(layout, p.0));
    let existing = PANELS.iter().find(|p| p.2 == group && layout.contains(&p.0.to_owned())).map(|p| p.0);
    let panel = existing.or_else(|| group.tabs(app.ui.theme.is_pro()).get(*group.tab_mut(&mut app.ui.dock_tabs)).and_then(|label| normalize(label)));
    if let Some(panel) = panel {
        let result = if existing.is_some() && rail_on(app, group) {
            if floating {
                group_command(app, &json!({"panel": panel, "operation":"close"}))
            } else {
                group_command(app, &json!({"panel": panel, "operation":"collapse"}))
            }
        } else {
            dock_command(app, "window.panel.activate", &json!({"panel":panel}))
        };
        if let Err(error) = result {
            app.ui.status = error;
        }
    }
}

/// The docked tab groups, top to bottom, without the canvas.
fn root_groups(layout: &Layout<String>) -> Vec<Vec<String>> {
    layout.root.iter().flat_map(tree_groups).map(|group| group.panels).filter(|panels| !panels.iter().any(|id| id == CANVAS)).collect()
}

/// `window.panel.group {panel, operation}`: PhotoCraft's commands for a panel's whole group.
fn group_command(app: &mut PhotocraftApp, params: &Value) -> Result<Value, String> {
    let panel = params.get("panel").and_then(Value::as_str).and_then(normalize).ok_or("panel must name a registered panel")?;
    let operation = params.get("operation").and_then(Value::as_str).ok_or("operation is required")?;
    if app.session.prefs().workspace_locked {
        return Err("workspace is locked".into());
    }
    let mut workspace = workspace_of(app)?;
    let members = group_members(&workspace.layout, panel);
    if members.is_empty() {
        return Err("panel is hidden".into());
    }
    let mut collapsed = collapsed_members(app, &workspace.layout);
    match operation {
        "close" => {
            workspace.apply(Action::CloseGroup { panel: panel.to_owned() }, permissions).map_err(|e| e.to_string())?;
            collapsed.retain(|id| !members.contains(id));
        }
        "collapse" => collapsed.extend(members.iter().cloned()),
        "expand" => collapsed.retain(|id| !members.contains(id)),
        "move" => {
            if params.get("anchor").and_then(Value::as_str).and_then(normalize).is_some_and(|anchor| members.iter().any(|id| id == anchor)) {
                return Err("group cannot be moved into itself".into());
            }
            let mut params = params.clone();
            params["group"] = json!(true);
            if let Some(fields) = params.as_object_mut() {
                fields.remove("operation");
            }
            let before = (app.ui.docking.clone(), app.ui.docking_returns.clone());
            dock_command(app, "window.panel.move", &params)?;
            workspace = workspace_of(app)?;
            if let Err(error) = workspace.apply(Action::Activate { panel: panel.to_owned() }, permissions) {
                (app.ui.docking, app.ui.docking_returns) = before;
                sync_visibility(app);
                return Err(error.to_string());
            }
        }
        "up" | "down" => {
            let groups = root_groups(&workspace.layout);
            let index = groups.iter().position(|g| g.contains(&panel.to_owned())).ok_or("floating groups cannot move within the dock")?;
            let neighbor = if operation == "up" { index.checked_sub(1) } else { index.checked_add(1).filter(|i| *i < groups.len()) };
            let anchor = neighbor.and_then(|i| groups.get(i)).and_then(|g| g.first()).ok_or("group is already at the edge")?;
            let zone = if operation == "up" { Zone::Top } else { Zone::Bottom };
            let placement = Placement::for_zone(&workspace.layout, anchor, zone, crate::direction::is_rtl()).map_err(|e| e.to_string())?;
            workspace
                .apply_all(
                    [
                        Action::MoveGroup { panel: panel.to_owned(), to: Target::At { anchor: anchor.clone(), placement } },
                        Action::Activate { panel: panel.to_owned() },
                    ],
                    permissions,
                )
                .map_err(|e| e.to_string())?;
        }
        _ => return Err("operation must be close, collapse, expand, move, up or down".into()),
    }
    // The narrow touch layout's collapse is a view of the window, not the workspace's; a group
    // collapsed on purpose stays collapsed in a wide window too.
    if operation == "collapse" {
        app.ui.dock.narrowed.retain(|group| !PANELS.iter().any(|(id, _, g)| g == group && members.iter().any(|m| m == id)));
    }
    collapsed.retain(|id| !narrowed_panel(app, id));
    let returns = app.ui.docking_returns.clone();
    commit(app, workspace, returns);
    app.ui.docking_collapsed = collapsed.into_iter().collect();
    // Native collapse flags must not re-collapse a custom group after explicit expansion.
    if operation == "expand" || operation == "move" {
        reveal_group(app, panel);
    }
    Ok(json!({"layout": app.ui.docking.as_ref().map(|workspace| &workspace.layout)}))
}

pub(crate) struct LegacyUpdate {
    workspace: Workspace,
    clear_collapse: Vec<Group>,
}

/// Validate and stage the legacy controls before ui.set commits any fields.
pub(crate) fn prepare_legacy_update(
    app: &PhotocraftApp,
    request: &Value,
    panels: Option<&crate::state::Panels>,
    tabs: Option<&crate::state::DockTabs>,
    dock: Option<&crate::dock::DockLayout>,
    pro: bool,
) -> Result<Option<LegacyUpdate>, String> {
    let Some(current) = &app.ui.docking else { return Ok(None) };
    if panels.is_none() && tabs.is_none() && dock.is_none() {
        return Ok(None);
    }
    if !valid_workspace(current) {
        return Err("invalid panel layout; reset the workspace first".into());
    }
    // A legacy flat-column replacement cannot represent arbitrary custom splits. Reject it
    // explicitly instead of accepting a command whose requested order/height is ignored.
    if let Some(dock) = dock
        && (dock.order != app.ui.dock.order || dock.heights != app.ui.dock.heights)
    {
        return Err("dock order/heights cannot replace a customized layout; use window.panel.layout".into());
    }
    if app.session.prefs().workspace_locked {
        return Err("workspace is locked".into());
    }
    let clear_collapse: Vec<_> =
        dock.map(|d| Group::ALL.into_iter().filter(|g| d.is_collapsed(*g) != app.ui.dock.is_collapsed(*g)).collect()).unwrap_or_default();
    if !clear_collapse.is_empty()
        && root_groups(&current.layout).iter().any(|ids| {
            let groups: std::collections::HashSet<_> = ids.iter().filter_map(|id| PANELS.iter().find(|p| p.0 == id).map(|p| p.2)).collect();
            groups.len() > 1
        })
    {
        return Err("legacy collapse settings cannot replace mixed custom groups; use window.panel.group".into());
    }
    let mut workspace = current.clone();
    workspace.locked = false;
    for group in Group::ALL {
        let visibility = request.get("panels").and_then(|p| p.get(group.key())).and_then(Value::as_bool);
        let selected = request.get("dockTabs").and_then(|p| p.get(group.key())).is_some();
        let group_panels: Vec<_> = PANELS.iter().filter(|p| p.2 == group).collect();
        for &&(id, label, _) in &group_panels {
            let explicitly_hidden = dock.is_some_and(|d| d.hidden_tabs.get(&group).is_some_and(|names| names.iter().any(|name| name == label)));
            let explicitly_shown = dock.is_some() && !explicitly_hidden;
            if visibility == Some(false) || explicitly_hidden {
                workspace.set_visible(id.to_owned(), false, None, permissions).map_err(|e| e.to_string())?;
            } else if visibility == Some(true) || explicitly_shown {
                ensure(app, &mut workspace, id)?;
            }
        }
        if selected {
            let tabs = tabs.ok_or("dockTabs is missing")?;
            let index = match group {
                Group::Color => tabs.color,
                Group::Properties => tabs.properties,
                Group::Character => tabs.character,
                Group::Navigator => tabs.navigator,
                Group::History => tabs.history,
                Group::Layers => tabs.layers,
                Group::Brushes => tabs.brushes,
            };
            let id = group.tabs(pro).get(index).and_then(|label| normalize(label)).ok_or("dockTabs index is outside the panel group")?;
            if visibility == Some(false) {
                return Err("cannot select a tab in a hidden group".into());
            }
            ensure(app, &mut workspace, id)?;
            workspace.apply(Action::Activate { panel: id.to_owned() }, permissions).map_err(|e| e.to_string())?;
        }
    }
    Ok(Some(LegacyUpdate { workspace, clear_collapse }))
}

pub(crate) fn commit_legacy_update(app: &mut PhotocraftApp, update: LegacyUpdate, request: &Value) {
    for group in update.clear_collapse {
        let ids: Vec<_> = PANELS.iter().filter(|p| p.2 == group).map(|p| p.0).collect();
        app.ui.docking_collapsed.retain(|id| !ids.contains(&id.as_str()));
    }
    let returns = app.ui.docking_returns.clone();
    commit(app, update.workspace, returns);
    for group in Group::ALL {
        if request.get("dockTabs").and_then(|p| p.get(group.key())).is_some()
            || request.get("panels").and_then(|p| p.get(group.key())).and_then(Value::as_bool) == Some(true)
        {
            let ids: Vec<_> = PANELS.iter().filter(|p| p.2 == group).map(|p| p.0).collect();
            app.ui.docking_collapsed.retain(|id| !ids.contains(&id.as_str()));
            app.ui.dock.set_collapsed(group, false);
        }
    }
}

struct PanelContent<'a> {
    app: &'a mut PhotocraftApp,
    collapsed: &'a std::collections::HashSet<String>,
    fillers: &'a std::collections::HashSet<String>,
    /// The panels of the Studio themes' Properties card, which stays over the canvas.
    card: &'a std::collections::HashSet<String>,
    /// The tab strip's height, which the native groups' heights include.
    strip: f32,
    commands: &'a mut Vec<(&'static str, Value)>,
}

fn panel_menu(app: &mut PhotocraftApp, ui: &mut egui::Ui, panel: &str) {
    match panel {
        "layers" => {
            crate::layer_row_ui::panel_menu(app, ui);
            ui.separator();
        }
        "swatches" => {
            crate::swatches_ui::panel_menu(app, ui);
            ui.separator();
        }
        "color" => {
            crate::color_panel_ui::panel_menu(app, ui);
            ui.separator();
        }
        "history" => {
            crate::history_menu_ui::panel_menu(app, ui);
            ui.separator();
        }
        "brushSettings" | "brush_settings" => {
            crate::brush_panel::panel_menu(app, ui);
            ui.separator();
        }
        "actions" | "Actions" => {
            crate::actions::panel_menu(app, ui);
            ui.separator();
        }
        "histogram" => {
            crate::histogram_panel::panel_menu(app, ui);
            ui.separator();
        }
        _ => {}
    }
}

impl craft_ui::docking::DockContent<String> for PanelContent<'_> {
    fn body(&mut self, ui: &mut egui::Ui, id: &String) {
        #[cfg(test)]
        ui.ctx().data_mut(|data| data.get_temp_mut_or_default::<Vec<(String, egui::Rect)>>(bodies_id()).push((id.clone(), ui.max_rect())));
        if id == CANVAS {
            crate::panels::canvas_panel(self.app, ui);
            return;
        }
        let viewport = ui.ctx().viewport_id();
        if viewport != egui::ViewportId::ROOT && ui.memory(|m| m.focused().is_some()) {
            keyboard_focus(ui.ctx()).lock().unwrap_or_else(|e| e.into_inner()).insert(viewport);
        }
        // A window too small for the dock squeezes its column below the panels' minimum width,
        // which their layouts do not take.
        if !self.collapsed.contains(id) && ui.available_width() >= 200.0 {
            let pro = crate::theme::Tokens::get(ui.ctx()).pro;
            ui.spacing_mut().item_spacing.y = if pro { 0.0 } else { 6.0 };
            egui::Frame::NONE.inner_margin(crate::widgets::body_margin(pro)).show(ui, |ui| body(self.app, ui, id));
        }
    }
    fn dock_heights(&self, id: &String) -> Option<DockHeights> {
        let group = PANELS.iter().find(|p| p.0 == id)?.2;
        let body = |height: f32| (height - self.strip).max(0.0);
        let fill = if self.fillers.contains(id) { body(group.preferred_fill()).max(1.0) } else { 0.0 };
        Some(DockHeights::new(body(group.default_height())).compact(body(group.compact_height())).fill(fill))
    }
    fn panel_menu(&mut self, ui: &mut egui::Ui, id: &String) {
        panel_menu(self.app, ui, id);
    }
    fn allow_native(&self, id: &String) -> bool {
        !self.card.contains(id)
    }
    fn group_header_width(&self, _panels: &[String], _active: &String, _floating: bool, _strip_width: f32) -> f32 {
        28.0
    }
    fn group_header(&mut self, ui: &mut egui::Ui, panels: &[String], active: &String, floating: bool) {
        let collapsed = panels.iter().all(|id| self.collapsed.contains(id));
        let locked = self.app.session.prefs().workspace_locked;
        let resp = crate::icons::button(ui, "ellipsis", ui.available_height().min(28.0), false, tl!("Panel menu"));
        egui::Popup::menu(&resp).show(|ui| {
            ui.set_min_width(180.0);
            panel_menu(self.app, ui, active);
            if ui.add_enabled(!locked, egui::Button::new(if collapsed { tl!("Expand Panel Group") } else { tl!("Collapse Panel Group") })).clicked() {
                self.commands.push(("window.panel.group", json!({"panel":active,"operation":if collapsed {"expand"} else {"collapse"}})));
                ui.close();
            }
            if ui.add_enabled(!locked, egui::Button::new(if floating { tl!("Dock Panel") } else { tl!("Float Panel") })).clicked() {
                self.commands.push((if floating { "window.panel.dock" } else { "window.panel.float" }, json!({"panel":active})));
                ui.close();
            }
            if !floating {
                let groups = self.app.ui.docking.as_ref().map(|workspace| root_groups(&workspace.layout)).unwrap_or_default();
                let index = groups.iter().position(|g| g.contains(active));
                for (operation, label, enabled) in
                    [("up", tl!("Move Group Up"), index.is_some_and(|i| i > 0)), ("down", tl!("Move Group Down"), index.is_some_and(|i| i + 1 < groups.len()))]
                {
                    if ui.add_enabled(!locked && enabled, egui::Button::new(label)).clicked() {
                        self.commands.push(("window.panel.group", json!({"panel":active,"operation":operation})));
                        ui.close();
                    }
                }
            }
            ui.separator();
            if ui.add_enabled(!locked, egui::Button::new(tl!("Close Tab Group"))).clicked() {
                self.commands.push(("window.panel.group", json!({"panel":active,"operation":"close"})));
                ui.close();
            }
        });
    }
}

pub(crate) fn sync_visibility(app: &mut PhotocraftApp) {
    if let Some(workspace) = &app.ui.docking {
        let layout = &workspace.layout;
        if !valid(layout) {
            return;
        }
        let pro = app.ui.theme.is_pro();
        for group in Group::ALL {
            *group.shown_mut(&mut app.ui.panels) = PANELS.iter().filter(|p| p.2 == group).any(|p| layout.contains(&p.0.to_owned()));
            for (index, label) in group.tabs(pro).iter().enumerate() {
                if let Some(id) = normalize(label) {
                    if layout.contains(&id.to_owned()) {
                        app.ui.dock.show_tab(group, index, pro);
                    } else {
                        app.ui.dock.hide_tab(group, index, pro);
                    }
                }
            }
            let previous = *group.tab_mut(&mut app.ui.dock_tabs);
            if !group.tabs(pro).get(previous).and_then(|name| normalize(name)).is_some_and(|id| panel_active(layout, id))
                && let Some(selected) = group.tabs(pro).iter().position(|name| normalize(name).is_some_and(|id| panel_active(layout, id)))
            {
                *group.tab_mut(&mut app.ui.dock_tabs) = selected;
            }
        }
    }
}

/// Is `panel` the selected tab of its group (or an accordion entry)?
fn panel_active(layout: &Layout<String>, panel: &str) -> bool {
    layout
        .root
        .iter()
        .chain(layout.floating.iter().map(|window| &window.root))
        .flat_map(tree_groups)
        .find(|group| group.panels.iter().any(|id| id == panel))
        .is_some_and(|group| group.panels.get(group.active).is_some_and(|id| id == panel))
}
