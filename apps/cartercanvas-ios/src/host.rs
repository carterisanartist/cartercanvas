//! Runs `PhotocraftApp` on the host's `CAMetalLayer` or Android window: one egui pass per
//! display-link (or Choreographer) tick when something changed, painted with egui-wgpu.

use std::ffi::c_void;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use eframe::App as _;
use eframe::egui_wgpu::{self, RenderState, WgpuConfiguration, WgpuSetup};
use eframe::wgpu;
use egui::{Pos2, Rect, ViewportId, ViewportInfo, vec2};
use photocraft_engine::Session;
use photocraft_ui_egui::theme::ThemeKind;
use photocraft_ui_egui::{FileDialogAnswer, PhotocraftApp};

use crate::callbacks::{Callbacks, DialogKind, Keyboard};
use crate::input::InputState;
use crate::services::{self, Dirs, OsInbox, PendingDialogs};

/// What the host draws into.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SurfaceTarget {
    /// A `CAMetalLayer` (iPhone, iPad, Mac).
    MetalLayer(*mut c_void),
    /// An `ANativeWindow` (Android), holding a reference the Android host releases only after
    /// [`Host::detach_window`] or dropping the host.
    AndroidWindow(*mut c_void),
}

/// The GPU APIs wgpu may use on this platform.
fn backends() -> wgpu::Backends {
    if cfg!(target_os = "android") { wgpu::Backends::VULKAN | wgpu::Backends::GL } else { wgpu::Backends::METAL }
}

/// The view's size and scale, from the host.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Viewport {
    pub width_px: u32,
    pub height_px: u32,
    /// Device pixels per point (`UIScreen.scale`, or the layer's `contentsScale`).
    pub scale: f32,
    /// Safe-area insets in points (notch, home indicator, rounded corners).
    pub insets: [f32; 4],
}

impl Viewport {
    fn size_points(&self) -> egui::Vec2 {
        let s = if self.scale.is_finite() && self.scale > 0.0 { self.scale } else { 1.0 };
        vec2(self.width_px as f32 / s, self.height_px as f32 / s)
    }
}

/// Wakeups asked for between frames, from any thread (background jobs finishing, timers).
#[derive(Default)]
struct Wakeup {
    at: Option<Instant>,
}

/// What a frame did, for the host.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FrameResult {
    /// A frame was drawn.
    pub drew: bool,
    /// A text field has keyboard focus, so the on-screen keyboard should show.
    pub wants_keyboard: bool,
}

pub struct Host {
    ctx: egui::Context,
    app: PhotocraftApp,
    frame: eframe::Frame,
    target: SurfaceTarget,
    /// `None` while the Android host has no window (the app is in the background).
    surface: Option<wgpu::Surface<'static>>,
    surface_config: wgpu::SurfaceConfiguration,
    rs: RenderState,
    viewport: Viewport,
    input: InputState,
    epoch: Option<f64>,
    wakeup: Arc<Mutex<Wakeup>>,
    needs_frame: bool,
    callbacks: Callbacks,
    dialogs: PendingDialogs,
    inbox: OsInbox,
    keyboard: Keyboard,
    /// The widget that owned the keyboard last frame.
    ime_owner: Option<egui::Id>,
    /// A field the system hid the keyboard from ([`Host::keyboard_hidden`]); the keyboard stays
    /// down for it until the next tap.
    held_off: Option<egui::Id>,
    focused: bool,
    surface_lost: bool,
    /// Screenshot requests waiting for a frame that could be drawn.
    screenshots: Vec<egui::ScreenshotCallback>,
    /// Folders the engine asked to show in the Files app (Reveal).
    shell_urls: std::sync::mpsc::Receiver<String>,
    /// Running on a Mac ([`Host::set_desktop`]).
    desktop: bool,
    /// The other screen's picture, kept until the document changes.
    viewer: photocraft_ui_egui::viewer::ViewerCache,
}

impl Host {
    /// Set up wgpu on `target`, the engine, and the app. `target` must outlive the host (or, on
    /// Android, last until [`Host::detach_window`]).
    /// `control` turns on the localhost JSON-lines control server (port, token) for automation.
    pub fn new(target: SurfaceTarget, viewport: Viewport, dirs: Dirs, callbacks: Callbacks, control: Option<(u16, String)>) -> Result<Self, String> {
        photocraft_ui_egui::type_tool::warm_fonts();
        let mut config = WgpuConfiguration::default();
        if let WgpuSetup::CreateNew(create) = &mut config.wgpu_setup {
            create.instance_descriptor.backends = backends();
            create.power_preference = wgpu::PowerPreference::HighPerformance;
        }
        photocraft_ui_egui::gpu_canvas::use_adapter_limits(&mut config.wgpu_setup);
        let instance = pollster::block_on(config.wgpu_setup.new_instance());
        let surface = crate::ffi::surface_from_target(&instance, target)?;
        let rs =
            pollster::block_on(RenderState::create(&config, &instance, Some(&surface), egui_wgpu::RendererOptions::default())).map_err(|e| e.to_string())?;
        let surface_config = surface_configuration(&surface, &rs, viewport)?;
        surface.configure(&rs.device, &surface_config);
        log::info!("wgpu adapter: {:?}, surface format {:?}", rs.adapter.get_info().name, rs.target_format);

        let ctx = egui::Context::default();
        ctx.set_embed_viewports(true);
        let wakeup: Arc<Mutex<Wakeup>> = Arc::default();
        let wake = wakeup.clone();
        ctx.set_request_repaint_callback(move |info| {
            let at = Instant::now() + info.delay.min(Duration::from_secs(3600));
            let mut w = wake.lock().unwrap_or_else(PoisonError::into_inner);
            w.at = Some(w.at.map_or(at, |old| old.min(at)));
        });

        let dialogs = PendingDialogs::default();
        let inbox = OsInbox::default();
        let services = services::ios(&callbacks, &dirs, &dialogs, &inbox);
        let services = if control.is_some() { services::with_automation(services, &dirs.documents) } else { services };
        PhotocraftApp::install_type_reset_hooks(&ctx);
        crate::brand::install();
        photocraft_ui_egui::theme::set_auto_zoom(touch_zoom(viewport.size_points()));
        PhotocraftApp::setup_context(&ctx, ThemeKind::Carterware);
        let mut app = PhotocraftApp::new(Session::new(), services);
        crate::defaults::apply(&mut app, &dirs.config);
        app.background_jobs = true;
        app.set_theme(&ctx, ThemeKind::Carterware);
        app.set_touch(&ctx, true);
        app.perf.gpu_info.set_adapter(&rs.adapter.get_info());
        let api = format!("{:?}", rs.adapter.get_info().backend).to_ascii_lowercase();
        app.perf.gpu_info.preference = api.clone();
        app.perf.gpu_info.selected = api;
        app.set_wgpu(rs.clone());
        if let Some((port, token)) = control {
            app = app.with_control(crate::control_server::start(port, token, ctx.clone()));
        }

        let mut frame = eframe::Frame::_new_kittest();
        frame.wgpu_render_state = Some(rs.clone());
        let input = InputState::new(app.stylus.feed.clone());
        Ok(Self {
            ctx,
            app,
            frame,
            target,
            surface: Some(surface),
            surface_config,
            rs,
            viewport,
            input,
            epoch: None,
            wakeup,
            needs_frame: true,
            callbacks,
            dialogs,
            inbox,
            keyboard: Keyboard::Hidden,
            ime_owner: None,
            held_off: None,
            focused: true,
            surface_lost: false,
            screenshots: Vec::new(),
            shell_urls: photocraft_engine::shell_open::connect(),
            desktop: false,
            viewer: photocraft_ui_egui::viewer::ViewerCache::default(),
        })
    }

    pub fn input(&mut self) -> &mut InputState {
        self.needs_frame = true;
        &mut self.input
    }

    pub fn resize(&mut self, viewport: Viewport) {
        if viewport != self.viewport {
            self.viewport = viewport;
            photocraft_ui_egui::theme::set_auto_zoom(auto_zoom_for(viewport.size_points(), self.desktop));
            self.surface_config.width = viewport.width_px.max(1);
            self.surface_config.height = viewport.height_px.max(1);
            if let Some(surface) = &self.surface {
                surface.configure(&self.rs.device, &self.surface_config);
            }
            self.needs_frame = true;
        }
    }

    /// The scene's bar edge, fold and covered areas, in the view's points.
    pub fn set_scene(&mut self, edge: u32, rects: &[f32]) {
        let scene = photocraft_ui_egui::duo::Scene::from_report(edge, rects);
        if photocraft_ui_egui::duo::set_scene(&self.ctx, scene) {
            self.ctx.request_repaint();
            self.needs_frame = true;
        }
    }

    /// The Android host has a new window (created after the app returns to the foreground or the
    /// old one was replaced): draw into it from now on.
    pub fn attach_window(&mut self, target: SurfaceTarget, viewport: Viewport) -> Result<(), String> {
        self.surface = None;
        self.target = target;
        self.viewport = viewport;
        self.surface_config.width = viewport.width_px.max(1);
        self.surface_config.height = viewport.height_px.max(1);
        photocraft_ui_egui::theme::set_auto_zoom(auto_zoom_for(viewport.size_points(), self.desktop));
        let surface = crate::ffi::surface_from_target(&self.rs.instance, target)?;
        surface.configure(&self.rs.device, &self.surface_config);
        self.surface = Some(surface);
        self.surface_lost = false;
        self.needs_frame = true;
        Ok(())
    }

    /// The Android host's window is going away: stop drawing until [`Host::attach_window`]. The
    /// host may release the window once this returns.
    pub fn detach_window(&mut self) {
        self.surface = None;
        self.surface_lost = false;
    }

    /// Whether there is a surface to draw into.
    pub fn has_window(&self) -> bool {
        self.surface.is_some()
    }

    /// The iPad app on a Mac (`desktop`): the desktop layout, controls at their desktop size and
    /// mouse-sized hit areas; back to the touch layout otherwise.
    pub fn set_desktop(&mut self, desktop: bool) {
        self.desktop = desktop;
        photocraft_ui_egui::theme::set_auto_zoom(auto_zoom_for(self.viewport.size_points(), desktop));
        self.app.set_touch(&self.ctx, !desktop);
        self.ctx.request_repaint();
        self.needs_frame = true;
    }

    pub fn set_focused(&mut self, focused: bool) {
        self.focused = focused;
        self.needs_frame = true;
    }

    /// The system hid the on-screen keyboard by itself (the iPad's hide-keyboard key, another
    /// screen taking the keyboard, a hardware keyboard attaching). A focused field lets go, so its
    /// value commits and a later tap on it shows the keyboard again; type on the canvas keeps its
    /// caret and gets the keyboard back on the next tap.
    pub fn keyboard_hidden(&mut self) {
        if self.keyboard == Keyboard::Hidden {
            return;
        }
        self.keyboard = Keyboard::Hidden;
        self.held_off = self.ime_owner;
        self.ctx.memory_mut(|m| {
            if let Some(id) = m.focused() {
                m.surrender_focus(id);
            }
        });
        self.ctx.request_repaint();
        self.needs_frame = true;
    }

    /// A message from the host for the status line (the phone's message chip): Save to Photos
    /// finished, or why it couldn't.
    pub fn notice(&mut self, ok: bool, text: String) {
        self.app.ui.status = text;
        self.app.ui.status_error = !ok;
        self.ctx.request_repaint();
        self.needs_frame = true;
    }

    /// The host's answer to file dialog `id`: chosen paths, or `None` for Cancel.
    pub fn answer_dialog(&mut self, id: u64, kind: DialogKind, paths: Option<Vec<String>>) {
        self.dialogs.answer(id, services::dialog_answer(kind, paths));
        self.needs_frame = true;
    }

    /// A file dialog the host couldn't show.
    pub fn dialog_failed(&mut self, id: u64, message: String) {
        self.dialogs.answer(id, Some(FileDialogAnswer::Unavailable(message)));
        self.needs_frame = true;
    }

    /// Files the OS handed us (Files app, share sheet).
    pub fn open_paths(&mut self, paths: Vec<String>) {
        self.inbox.open(paths);
        self.ctx.request_repaint();
        self.needs_frame = true;
    }

    pub fn has_unsaved_work(&self) -> bool {
        self.app.has_unsaved_work()
    }

    /// The open document for the other screen. `None` on Home.
    pub fn viewer_picture(&mut self) -> Option<(String, u32, u32, std::sync::Arc<Vec<u8>>)> {
        self.app.viewer_picture(&mut self.viewer)
    }

    /// The app is going to the background: write every unsaved change to crash recovery, so being
    /// ended there loses nothing. The next launch reopens those documents.
    pub fn will_background(&mut self) {
        match photocraft_ui_egui::prefs_ui::save_unsaved_now(&mut self.app) {
            Ok(n) => log::info!("background: {n} unsaved document(s) kept for recovery"),
            Err(e) => log::error!("background: unsaved work couldn't be kept: {e}"),
        }
        self.focused = false;
        self.needs_frame = true;
    }

    /// Memory is short: drop what can be rebuilt (GPU caches, thumbnails, egui's text caches).
    pub fn memory_warning(&mut self) {
        log::warn!("memory warning");
        self.ctx.memory_mut(|m| m.caches = Default::default());
        self.ctx.forget_all_images();
        self.ctx.request_repaint();
        self.needs_frame = true;
    }

    pub fn shutdown(&mut self) {
        self.app.on_exit();
    }

    fn due(&mut self, now: Instant) -> bool {
        let mut w = self.wakeup.lock().unwrap_or_else(PoisonError::into_inner);
        match w.at {
            Some(at) if at <= now => {
                w.at = None;
                true
            }
            _ => false,
        }
    }

    /// One display-link tick at `timestamp` (seconds, `CACurrentMediaTime`, the clock of
    /// `UITouch.timestamp`). Runs an egui pass and paints only when something changed.
    pub fn frame(&mut self, timestamp: f64) -> FrameResult {
        let now = Instant::now();
        if self.surface.is_none() {
            return FrameResult { drew: false, wants_keyboard: self.keyboard != Keyboard::Hidden };
        }
        let due = self.due(now);
        if !(self.needs_frame || due || self.input.waiting() || self.surface_lost) {
            return FrameResult { drew: false, wants_keyboard: self.keyboard != Keyboard::Hidden };
        }
        self.needs_frame = false;
        if self.surface_lost {
            self.recreate_surface();
        }
        let epoch = *self.epoch.get_or_insert(timestamp);
        let mut raw = self.raw_input(timestamp, timestamp - epoch);
        if raw.events.iter().any(is_press) {
            self.held_off = None;
        }
        self.app.raw_input_hook(&self.ctx, &mut raw);
        let ctx = self.ctx.clone();
        // Layout policy uses the view's points. UI zoom shrinks the egui rect, and the inner
        // display must still open the regular layout.
        let view = self.viewport.size_points();
        let (app, frame) = (&mut self.app, &mut self.frame);
        let output = ctx.run_ui(raw, |ui| {
            // The root Ui spans the whole screen; the app's panels stay clear of the Dynamic
            // Island, the rounded corners and the home indicator.
            let content = ui.ctx().content_rect();
            app.set_compact(photocraft_ui_egui::duo::compact_in(ui.ctx(), view.x, view.y));
            app.logic(ui.ctx(), frame);
            ui.scope_builder(egui::UiBuilder::new().max_rect(content), |ui| app.ui(ui, frame));
        });
        self.platform_output(&output.platform_output);
        let mut screenshots = std::mem::take(&mut self.screenshots);
        for vp in output.viewport_output.values() {
            for command in &vp.commands {
                match command {
                    egui::ViewportCommand::Screenshot(callback) => screenshots.push(callback.clone()),
                    egui::ViewportCommand::RequestPaste => self.callbacks.request_paste(),
                    _ => {}
                }
            }
        }
        if let Some(vp) = output.viewport_output.get(&ViewportId::ROOT) {
            if vp.repaint_delay.is_zero() {
                self.needs_frame = true;
            } else if vp.repaint_delay < Duration::from_secs(3600) {
                let at = now + vp.repaint_delay;
                let mut w = self.wakeup.lock().unwrap_or_else(PoisonError::into_inner);
                w.at = Some(w.at.map_or(at, |old| old.min(at)));
            }
        }
        while let Ok(url) = self.shell_urls.try_recv() {
            if let Err(e) = self.callbacks.open_url(&url) {
                log::warn!("show in Files: {e}");
            }
        }
        for kind in std::mem::take(&mut self.input.haptics) {
            self.callbacks.haptic(kind);
        }
        let primitives = self.ctx.tessellate(output.shapes, output.pixels_per_point);
        let mut textures = output.textures_delta;
        self.paint(output.pixels_per_point, &primitives, &mut textures, screenshots);
        FrameResult { drew: true, wants_keyboard: self.keyboard != Keyboard::Hidden }
    }

    fn raw_input(&mut self, now: f64, time: f64) -> egui::RawInput {
        // The host measures in UIKit points; egui's points are those divided by the UI zoom
        // (Interface › UI Scale, enlarged for touch by `touch_zoom`).
        let zoom = ui_zoom(self.ctx.zoom_factor());
        let size = self.viewport.size_points() / zoom;
        let rect = Rect::from_min_size(Pos2::ZERO, size);
        let mut raw = egui::RawInput { screen_rect: Some(rect), ..Default::default() };
        let insets = photocraft_ui_egui::duo::clear_insets(&self.ctx, self.viewport.size_points(), self.viewport.insets);
        let [top, left, bottom, right] = insets.map(|v| v / zoom);
        raw.safe_area_insets = Some(egui::SafeAreaInsets(egui::epaint::MarginF32 { left, right, top, bottom }));
        raw.viewports.insert(
            ViewportId::ROOT,
            ViewportInfo {
                native_pixels_per_point: Some(self.viewport.scale),
                inner_rect: Some(rect),
                outer_rect: Some(rect),
                monitor_size: Some(size),
                focused: Some(self.focused),
                fullscreen: Some(true),
                ..Default::default()
            },
        );
        raw.max_texture_side = Some(self.rs.device.limits().max_texture_dimension_2d as usize);
        raw.time = Some(time);
        raw.predicted_dt = 1.0 / 120.0;
        raw.events = self.input.take_events(now).into_iter().map(|e| to_ui_points(e, zoom)).collect();
        raw.focused = self.focused;
        raw.system_theme = Some(egui::Theme::Dark);
        raw
    }

    fn platform_output(&mut self, out: &egui::PlatformOutput) {
        for command in &out.commands {
            match command {
                egui::OutputCommand::CopyText(text) => self.callbacks.clipboard_set_text(text),
                egui::OutputCommand::CopyImage(image) => {
                    let rgba: Vec<u8> = image.pixels.iter().flat_map(|c| c.to_srgba_unmultiplied()).collect();
                    if let Err(e) = self.callbacks.clipboard_set_image(image.size[0] as u32, image.size[1] as u32, &rgba) {
                        log::warn!("copy image: {e}");
                    }
                }
                egui::OutputCommand::OpenUrl(open) => {
                    if let Err(e) = self.callbacks.open_url(&open.url) {
                        log::warn!("open {}: {e}", open.url);
                    }
                }
                egui::OutputCommand::TextSelectionSettled(_) => {}
            }
        }
        let ime = out.ime.as_ref();
        self.ime_owner = ime.map(|i| i.owner);
        self.held_off = still_held_off(self.held_off, self.ime_owner);
        let wants = ime.is_some() && self.held_off.is_none();
        let lines = ime.is_some_and(|i| self.app.ui.text_edit.is_some() || multiline_field(i.rect, i.cursor_rect));
        let keyboard = keyboard_for(wants, photocraft_ui_egui::field_wheel::numeric_focus(&self.ctx), lines);
        if keyboard != self.keyboard {
            self.keyboard = keyboard;
            self.callbacks.set_keyboard(keyboard);
        }
    }

    fn recreate_surface(&mut self) {
        self.surface = None;
        match crate::ffi::surface_from_target(&self.rs.instance, self.target) {
            Ok(surface) => {
                surface.configure(&self.rs.device, &self.surface_config);
                self.surface = Some(surface);
                self.surface_lost = false;
            }
            Err(e) => log::error!("recreate surface: {e}"),
        }
    }

    fn paint(&mut self, ppp: f32, primitives: &[egui::ClippedPrimitive], textures: &mut egui::TexturesDelta, screenshots: Vec<egui::ScreenshotCallback>) {
        let rs = &self.rs;
        let screen = egui_wgpu::ScreenDescriptor { size_in_pixels: [self.surface_config.width, self.surface_config.height], pixels_per_point: ppp };
        let mut encoder = rs.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("cartercanvas frame") });
        let user_buffers = {
            let mut renderer = rs.renderer.write();
            for (id, deltas) in textures.set.drain() {
                for delta in deltas {
                    renderer.update_texture(&rs.device, &rs.queue, id, &delta);
                }
            }
            renderer.update_buffers(&rs.device, &rs.queue, &mut encoder, primitives, &screen)
        };
        let frame = match self.surface.as_ref().map(|s| (s, s.get_current_texture())) {
            None => None,
            Some((_, wgpu::CurrentSurfaceTexture::Success(f))) => Some(f),
            Some((surface, wgpu::CurrentSurfaceTexture::Suboptimal(f))) => {
                surface.configure(&rs.device, &self.surface_config);
                Some(f)
            }
            Some((_, wgpu::CurrentSurfaceTexture::Lost)) => {
                self.surface_lost = true;
                None
            }
            Some((surface, other)) => {
                log::warn!("surface: {other:?}");
                surface.configure(&rs.device, &self.surface_config);
                self.needs_frame = true;
                None
            }
        };
        let Some(frame) = frame else {
            rs.queue.submit(user_buffers.into_iter().chain([encoder.finish()]));
            self.screenshots.extend(screenshots);
            self.needs_frame = true;
            return;
        };
        let view = frame.texture.create_view(&wgpu::TextureViewDescriptor::default());
        {
            let renderer = rs.renderer.read();
            let pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("egui"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color { r: 0.035, g: 0.016, b: 0.024, a: 1.0 }), store: wgpu::StoreOp::Store },
                    depth_slice: None,
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            renderer.render(&mut pass.forget_lifetime(), primitives, &screen);
        }
        let can_copy = self.surface_config.usage.contains(wgpu::TextureUsages::COPY_SRC);
        if !screenshots.is_empty() && !can_copy {
            log::error!("screenshot: this GPU can't copy the screen");
        }
        let readback = (!screenshots.is_empty() && can_copy).then(|| Readback::copy(&rs.device, &mut encoder, &frame.texture));
        rs.queue.submit(user_buffers.into_iter().chain([encoder.finish()]));
        if let Some(readback) = readback {
            match readback.image(&rs.device, frame.texture.format()) {
                Ok(image) => {
                    let image = Arc::new(image);
                    for callback in screenshots {
                        callback.complete(image.clone());
                    }
                    self.ctx.request_repaint();
                }
                Err(e) => log::error!("screenshot: {e}"),
            }
        }
        rs.queue.present(frame);
        let mut renderer = rs.renderer.write();
        for id in textures.free.drain() {
            renderer.free_texture(&id);
        }
    }
}

/// The UI zoom for a view of `view` points: 1 on a Mac ([`Host::set_desktop`]), else
/// [`touch_zoom`].
pub fn auto_zoom_for(view: egui::Vec2, desktop: bool) -> f32 {
    if desktop { 1.0 } else { touch_zoom(view) }
}

/// Interface › UI Scale › Auto on a touch screen: every control a little larger than on the
/// desktop on a phone-sized view, and larger again on an iPad-sized one, so buttons, rows and
/// fields meet finger sizes while keeping their proportions. `view` is the view in UIKit points.
pub fn touch_zoom(view: egui::Vec2) -> f32 {
    if view.x.min(view.y) >= TABLET_SHORT_SIDE { TABLET_ZOOM } else { PHONE_ZOOM }
}

/// A view at least this wide and tall (points) is an iPad's full screen or a large window on one.
const TABLET_SHORT_SIDE: f32 = 700.0;
const TABLET_ZOOM: f32 = 1.2;
const PHONE_ZOOM: f32 = 1.1;

/// The on-screen keyboard for a frame where a text field `wants` it: `numeric` for a value field,
/// `lines` where Return starts a new line.
fn keyboard_for(wants: bool, numeric: bool, lines: bool) -> Keyboard {
    match (wants, numeric, lines) {
        (false, ..) => Keyboard::Hidden,
        (true, true, _) => Keyboard::Numbers,
        (true, false, true) => Keyboard::Lines,
        (true, false, false) => Keyboard::Text,
    }
}

/// Whether a text field at `field` with its caret at `caret` shows several lines: taller than two
/// and a half lines of its text.
fn multiline_field(field: Rect, caret: Rect) -> bool {
    let line = caret.height();
    line.is_finite() && line > 0.0 && field.height() > 2.5 * line
}

/// The field the keyboard stays down for, after a frame where `owner` has the text cursor. A field
/// that takes focus back by itself (the command palette's search refocuses every frame) stays
/// held off; only another field taking the cursor, or a tap ([`is_press`]), lets the keyboard
/// come back.
fn still_held_off(held_off: Option<egui::Id>, owner: Option<egui::Id>) -> Option<egui::Id> {
    match (held_off, owner) {
        (Some(held), Some(owner)) if held != owner => None,
        _ => held_off,
    }
}

/// A finger or pointer going down: a tap that may be asking for the keyboard again.
fn is_press(event: &egui::Event) -> bool {
    matches!(event, egui::Event::Touch { phase: egui::TouchPhase::Start, .. } | egui::Event::PointerButton { pressed: true, .. })
}

/// egui's zoom factor, or 1 where it isn't a usable number.
fn ui_zoom(zoom: f32) -> f32 {
    if zoom.is_finite() && zoom > 0.0 { zoom } else { 1.0 }
}

/// An input event from the host (UIKit points) in egui's points, at UI zoom `zoom`.
fn to_ui_points(event: egui::Event, zoom: f32) -> egui::Event {
    let zoom = ui_zoom(zoom);
    if zoom == 1.0 {
        return event;
    }
    let p = |pos: Pos2| Pos2::new(pos.x / zoom, pos.y / zoom);
    match event {
        egui::Event::PointerMoved(pos) => egui::Event::PointerMoved(p(pos)),
        egui::Event::PointerButton { pos, button, pressed, modifiers } => egui::Event::PointerButton { pos: p(pos), button, pressed, modifiers },
        egui::Event::Touch { device_id, id, phase, pos, force } => egui::Event::Touch { device_id, id, phase, pos: p(pos), force },
        egui::Event::MouseWheel { source, unit: egui::MouseWheelUnit::Point, delta, phase, modifiers } => {
            egui::Event::MouseWheel { source, unit: egui::MouseWheelUnit::Point, delta: delta / zoom, phase, modifiers }
        }
        other => other,
    }
}

fn surface_configuration(surface: &wgpu::Surface<'_>, rs: &RenderState, viewport: Viewport) -> Result<wgpu::SurfaceConfiguration, String> {
    let mut config =
        surface.get_default_config(&rs.adapter, viewport.width_px.max(1), viewport.height_px.max(1)).ok_or("the window isn't supported by this GPU adapter")?;
    config.format = rs.target_format;
    config.view_formats = vec![rs.target_format];
    config.present_mode = wgpu::PresentMode::Fifo;
    config.desired_maximum_frame_latency = 1;
    // Screenshots (the control channel's, View › Screenshot) copy the presented frame.
    let caps = surface.get_capabilities(&rs.adapter);
    config.usage = wgpu::TextureUsages::RENDER_ATTACHMENT | (caps.usages & wgpu::TextureUsages::COPY_SRC);
    Ok(config)
}

/// A frame copied into a mappable buffer, rows padded to wgpu's copy alignment.
struct Readback {
    buffer: wgpu::Buffer,
    width: u32,
    height: u32,
    padded_row: u32,
}

impl Readback {
    fn copy(device: &wgpu::Device, encoder: &mut wgpu::CommandEncoder, texture: &wgpu::Texture) -> Self {
        let (width, height) = (texture.width(), texture.height());
        let padded_row = (width * 4).div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT) * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("screenshot"),
            size: u64::from(padded_row) * u64::from(height),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        encoder.copy_texture_to_buffer(
            texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(padded_row), rows_per_image: Some(height) },
            },
            wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
        );
        Self { buffer, width, height, padded_row }
    }

    /// Wait for the copy and convert it to an egui image (the surface is BGRA or RGBA, 8 bits).
    fn image(self, device: &wgpu::Device, format: wgpu::TextureFormat) -> Result<egui::ColorImage, String> {
        let slice = self.buffer.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |r| {
            let _ = tx.send(r);
        });
        device.poll(wgpu::PollType::wait_indefinitely()).map_err(|e| e.to_string())?;
        rx.recv().map_err(|e| e.to_string())?.map_err(|e| e.to_string())?;
        let bgra = matches!(format, wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Bgra8UnormSrgb);
        let mut rgba = Vec::with_capacity(self.width as usize * self.height as usize * 4);
        {
            let data = slice.get_mapped_range().map_err(|e| e.to_string())?;
            for row in data.chunks_exact(self.padded_row as usize) {
                for px in row[..self.width as usize * 4].chunks_exact(4) {
                    if bgra {
                        rgba.extend_from_slice(&[px[2], px[1], px[0], 255]);
                    } else {
                        rgba.extend_from_slice(&[px[0], px[1], px[2], 255]);
                    }
                }
            }
        }
        self.buffer.unmap();
        Ok(egui::ColorImage::from_rgba_unmultiplied([self.width as usize, self.height as usize], &rgba))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn value_fields_open_the_numbers_keyboard() {
        assert_eq!(keyboard_for(false, false, false), Keyboard::Hidden);
        assert_eq!(keyboard_for(false, true, false), Keyboard::Hidden, "a stale value-field focus shows nothing");
        assert_eq!(keyboard_for(false, false, true), Keyboard::Hidden);
        assert_eq!(keyboard_for(true, false, false), Keyboard::Text);
        assert_eq!(keyboard_for(true, true, false), Keyboard::Numbers);
        assert_eq!(keyboard_for(true, true, true), Keyboard::Numbers, "a value field never takes new lines");
        assert_eq!(keyboard_for(true, false, true), Keyboard::Lines);
        assert_eq!(
            [Keyboard::Hidden as u32, Keyboard::Text as u32, Keyboard::Numbers as u32, Keyboard::Lines as u32],
            [0, 1, 2, 3],
            "cartercanvas.h's CC_KEYBOARD_*"
        );
    }

    #[test]
    fn a_field_refocusing_itself_keeps_the_keyboard_down() {
        let (search, other) = (egui::Id::unique("search"), egui::Id::unique("other"));
        assert_eq!(still_held_off(Some(search), None), Some(search), "the field let go of focus");
        assert_eq!(still_held_off(Some(search), Some(search)), Some(search), "and took it back by itself");
        assert_eq!(still_held_off(Some(search), Some(other)), None, "another field gets the keyboard");
        assert_eq!(still_held_off(None, Some(other)), None);
    }

    #[test]
    fn several_lines_tall_fields_take_new_lines() {
        let caret = Rect::from_min_size(Pos2::new(10.0, 10.0), vec2(1.0, 14.0));
        assert!(!multiline_field(Rect::from_min_size(Pos2::ZERO, vec2(200.0, 22.0)), caret), "a one-line field");
        assert!(multiline_field(Rect::from_min_size(Pos2::ZERO, vec2(200.0, 64.0)), caret), "four rows");
        assert!(!multiline_field(Rect::from_min_size(Pos2::ZERO, vec2(200.0, 64.0)), Rect::NOTHING), "no caret yet");
        assert!(!multiline_field(Rect::from_min_size(Pos2::ZERO, vec2(200.0, 64.0)), Rect::from_min_size(Pos2::ZERO, vec2(1.0, f32::NAN))));
    }

    #[test]
    fn only_a_finger_or_button_going_down_asks_for_the_keyboard_again() {
        let touch = |phase| egui::Event::Touch { device_id: egui::TouchDeviceId(1), id: egui::TouchId(1), phase, pos: Pos2::ZERO, force: None };
        assert!(is_press(&touch(egui::TouchPhase::Start)));
        assert!(!is_press(&touch(egui::TouchPhase::Move)));
        assert!(!is_press(&touch(egui::TouchPhase::End)));
        let button = |pressed| egui::Event::PointerButton { pos: Pos2::ZERO, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE };
        assert!(is_press(&button(true)));
        assert!(!is_press(&button(false)));
        assert!(!is_press(&egui::Event::Text("a".into())));
    }

    #[test]
    fn a_mac_gets_the_desktop_size_whatever_the_window() {
        for view in [vec2(1440.0, 900.0), vec2(600.0, 500.0), vec2(1032.0, 1376.0)] {
            assert_eq!(auto_zoom_for(view, true), 1.0, "{view:?}");
            assert_eq!(auto_zoom_for(view, false), touch_zoom(view), "{view:?}");
        }
    }

    #[test]
    fn touch_zoom_follows_the_views_short_side() {
        assert_eq!(touch_zoom(vec2(440.0, 956.0)), PHONE_ZOOM, "iPhone portrait");
        assert_eq!(touch_zoom(vec2(956.0, 440.0)), PHONE_ZOOM, "iPhone landscape");
        assert_eq!(touch_zoom(vec2(1032.0, 1376.0)), TABLET_ZOOM, "iPad Pro 13");
        assert_eq!(touch_zoom(vec2(744.0, 1133.0)), TABLET_ZOOM, "iPad mini");
        assert_eq!(touch_zoom(vec2(320.0, 1376.0)), PHONE_ZOOM, "Slide Over");
        assert_eq!(touch_zoom(vec2(0.0, 0.0)), PHONE_ZOOM, "not laid out yet");
        assert!(photocraft_ui_egui::theme::AUTO_ZOOM_RANGE.contains(&TABLET_ZOOM) && photocraft_ui_egui::theme::AUTO_ZOOM_RANGE.contains(&PHONE_ZOOM));
    }

    #[test]
    fn host_points_become_ui_points_at_the_zoom() {
        let m = egui::Modifiers::NONE;
        let near = |a: Pos2, b: Pos2| (a - b).length() < 1e-4;
        let egui::Event::PointerMoved(pos) = to_ui_points(egui::Event::PointerMoved(Pos2::new(120.0, 60.0)), 1.2) else { panic!("still a move") };
        assert!(near(pos, Pos2::new(100.0, 50.0)), "{pos:?}");
        let press = egui::Event::PointerButton { pos: Pos2::new(24.0, 48.0), button: egui::PointerButton::Primary, pressed: true, modifiers: m };
        let egui::Event::PointerButton { pos, button, pressed, .. } = to_ui_points(press, 1.2) else { panic!("still a press") };
        assert!(near(pos, Pos2::new(20.0, 40.0)) && button == egui::PointerButton::Primary && pressed, "{pos:?}");
        let touch = egui::Event::Touch {
            device_id: egui::TouchDeviceId(1),
            id: egui::TouchId(7),
            phase: egui::TouchPhase::Move,
            pos: Pos2::new(33.0, 66.0),
            force: None,
        };
        let egui::Event::Touch { pos, .. } = to_ui_points(touch, 1.1) else { panic!("still a touch") };
        assert!((pos.x - 30.0).abs() < 1e-4 && (pos.y - 60.0).abs() < 1e-4);
        let wheel = egui::Event::MouseWheel {
            source: egui::MouseWheelSource::Unknown,
            unit: egui::MouseWheelUnit::Point,
            delta: vec2(12.0, -24.0),
            phase: egui::TouchPhase::Move,
            modifiers: m,
        };
        let egui::Event::MouseWheel { delta, .. } = to_ui_points(wheel, 1.2) else { panic!("still a wheel") };
        assert!((delta - vec2(10.0, -20.0)).length() < 1e-4);
        // An unusable zoom leaves the event as it came; events without a position pass through.
        assert_eq!(to_ui_points(egui::Event::PointerMoved(Pos2::new(5.0, 5.0)), f32::NAN), egui::Event::PointerMoved(Pos2::new(5.0, 5.0)));
        assert_eq!(to_ui_points(egui::Event::Zoom(1.5), 1.2), egui::Event::Zoom(1.5));
    }
}
