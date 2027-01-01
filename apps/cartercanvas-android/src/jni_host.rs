//! The JNI entry points of `com.carterware.cartercanvas.Native`, and the host callbacks that call
//! back into the Java `HostServices` object. Every entry point runs on the main thread, takes the
//! handle `create` returned and catches panics so none unwinds into the Java VM.
#![allow(unsafe_code)]

use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;

use cartercanvas_ios::callbacks::{Callbacks, CcHostCallbacks, DialogKind};
use cartercanvas_ios::host::{Host, SurfaceTarget, Viewport};
use cartercanvas_ios::services::Dirs;
use cartercanvas_ios::unlocks::{self, Unlock};
use cartercanvas_ios::logging;
use egui::{Event, Modifiers};
use jni::objects::{GlobalRef, JByteArray, JClass, JDoubleArray, JObject, JString, JValue};
use jni::sys::{JNI_FALSE, JNI_TRUE, jboolean, jdouble, jfloat, jint, jlong};
use jni::{JNIEnv, JavaVM};
use ndk::native_window::NativeWindow;

use crate::{keys, touch};

/// The app behind the Java handle. Fields drop in order: the host (and its surface) before the
/// window it draws into, and both before the Java object its callbacks reach.
struct App {
    host: Host,
    window: Option<NativeWindow>,
    _java: Box<JavaHost>,
}

/// The Java `HostServices` object the callbacks call.
struct JavaHost {
    vm: JavaVM,
    services: GlobalRef,
}

impl JavaHost {
    /// Call into Java on the current (main, so attached) thread. A thrown exception is logged and
    /// cleared so it never stays pending in the VM.
    fn call<R>(&self, name: &str, f: impl FnOnce(&mut JNIEnv, &JObject) -> jni::errors::Result<R>) -> Option<R> {
        let mut env = match self.vm.get_env() {
            Ok(env) => env,
            Err(e) => {
                log::error!("{name}: no Java environment on this thread: {e}");
                return None;
            }
        };
        let r = f(&mut env, self.services.as_obj());
        if env.exception_check().unwrap_or(false) {
            let _ = env.exception_describe();
            let _ = env.exception_clear();
        }
        r.map_err(|e| log::warn!("{name}: {e}")).ok()
    }

    fn of(user_data: *mut c_void) -> Option<&'static JavaHost> {
        // SAFETY: `user_data` is the `JavaHost` boxed in `App`, which outlives the `Host` (and so
        // every callback the host makes); callbacks only come from the main thread.
        (!user_data.is_null()).then(|| unsafe { &*user_data.cast::<JavaHost>() })
    }
}

fn c_str<'a>(p: *const c_char) -> Option<&'a str> {
    if p.is_null() {
        return None;
    }
    // SAFETY: the Rust host passes NUL-terminated strings that live for the call.
    unsafe { CStr::from_ptr(p) }.to_str().ok()
}

fn guard<R>(name: &str, fallback: R, f: impl FnOnce() -> R) -> R {
    match catch_unwind(AssertUnwindSafe(f)) {
        Ok(r) => r,
        Err(payload) => {
            let msg = payload.downcast_ref::<&str>().map(|s| (*s).to_string()).or_else(|| payload.downcast_ref::<String>().cloned()).unwrap_or_default();
            log::error!("{name} panicked: {msg}");
            fallback
        }
    }
}

fn with_app<R>(handle: jlong, name: &str, fallback: R, f: impl FnOnce(&mut App) -> R) -> R {
    if handle == 0 {
        return fallback;
    }
    // SAFETY: `handle` came from `create` and hasn't been destroyed; calls come from one thread.
    let app = unsafe { &mut *(handle as *mut App) };
    guard(name, fallback, || f(app))
}

fn string(env: &mut JNIEnv, s: &JString) -> Option<String> {
    if s.is_null() {
        return None;
    }
    env.get_string(s).ok().map(Into::into)
}

fn flag(b: jboolean) -> bool {
    b != JNI_FALSE
}

// ---- logcat -------------------------------------------------------------------------------

#[link(name = "log")]
unsafe extern "C" {
    fn __android_log_write(prio: c_int, tag: *const c_char, text: *const c_char) -> c_int;
}

fn logcat(level: log::Level, line: &str) {
    let prio = match level {
        log::Level::Error => 6,
        log::Level::Warn => 5,
        log::Level::Info => 4,
        log::Level::Debug => 3,
        log::Level::Trace => 2,
    };
    let Ok(text) = CString::new(line.replace('\0', "")) else { return };
    // SAFETY: both strings are NUL-terminated and live for the call.
    unsafe { __android_log_write(prio, c"CarterCanvas".as_ptr(), text.as_ptr()) };
}

// ---- host callbacks (Rust → Java) ---------------------------------------------------------

fn jstring<'a>(env: &mut JNIEnv<'a>, s: &str) -> jni::errors::Result<JString<'a>> {
    env.new_string(s.replace('\0', ""))
}

extern "C" fn cb_file_dialog(user_data: *mut c_void, id: u64, kind: u32, json: *const c_char) {
    let Some(java) = JavaHost::of(user_data) else { return };
    let json = c_str(json).unwrap_or("{}").to_owned();
    java.call("fileDialog", |env, obj| {
        let json = jstring(env, &json)?;
        env.call_method(obj, "fileDialog", "(JILjava/lang/String;)V", &[JValue::Long(id as jlong), JValue::Int(kind as jint), JValue::Object(&json)])?;
        Ok(())
    });
}

extern "C" fn cb_open_url(user_data: *mut c_void, url: *const c_char) -> bool {
    let (Some(java), Some(url)) = (JavaHost::of(user_data), c_str(url)) else { return false };
    java.call("openUrl", |env, obj| {
        let url = jstring(env, url)?;
        env.call_method(obj, "openUrl", "(Ljava/lang/String;)Z", &[JValue::Object(&url)])?.z()
    })
    .unwrap_or(false)
}

extern "C" fn cb_clipboard_set_image(user_data: *mut c_void, width: u32, height: u32, rgba: *const u8, len: usize) -> bool {
    let Some(java) = JavaHost::of(user_data) else { return false };
    if rgba.is_null() || (width as usize).checked_mul(height as usize).and_then(|n| n.checked_mul(4)) != Some(len) {
        return false;
    }
    // SAFETY: the Rust host passes `len` bytes that live for the call.
    let bytes = unsafe { std::slice::from_raw_parts(rgba, len) };
    java.call("clipboardSetImage", |env, obj| {
        let pixels = env.byte_array_from_slice(bytes)?;
        let (w, h) = (jint::try_from(width).unwrap_or(0), jint::try_from(height).unwrap_or(0));
        env.call_method(obj, "clipboardSetImage", "(II[B)Z", &[JValue::Int(w), JValue::Int(h), JValue::Object(&pixels)])?.z()
    })
    .unwrap_or(false)
}

extern "C" fn cb_clipboard_get_image(user_data: *mut c_void, sink: *mut c_void) {
    let Some(java) = JavaHost::of(user_data) else { return };
    let Some(bytes) = java.call("clipboardImage", |env, obj| {
        let array = env.call_method(obj, "clipboardImage", "()[B", &[])?.l()?;
        if array.is_null() {
            return Ok(None);
        }
        env.convert_byte_array(JByteArray::from(array)).map(Some)
    }) else {
        return;
    };
    let Some(bytes) = bytes else { return };
    let (Some(head), Some(pixels)) = (bytes.get(..8), bytes.get(8..)) else { return };
    let w = u32::from_be_bytes([head[0], head[1], head[2], head[3]]);
    let h = u32::from_be_bytes([head[4], head[5], head[6], head[7]]);
    cartercanvas_ios::ffi::cc_image_sink_put(sink, w, h, pixels.as_ptr(), pixels.len());
}

fn call_string(user_data: *mut c_void, method: &'static str, value: *const c_char) {
    let (Some(java), Some(value)) = (JavaHost::of(user_data), c_str(value)) else { return };
    java.call(method, |env, obj| {
        let value = jstring(env, value)?;
        env.call_method(obj, method, "(Ljava/lang/String;)V", &[JValue::Object(&value)])?;
        Ok(())
    });
}

fn call_int(user_data: *mut c_void, method: &'static str, value: u32) {
    let Some(java) = JavaHost::of(user_data) else { return };
    java.call(method, |env, obj| {
        env.call_method(obj, method, "(I)V", &[JValue::Int(value as jint)])?;
        Ok(())
    });
}

extern "C" fn cb_clipboard_set_text(user_data: *mut c_void, text: *const c_char) {
    call_string(user_data, "clipboardSetText", text);
}

extern "C" fn cb_set_keyboard(user_data: *mut c_void, kind: u32) {
    call_int(user_data, "setKeyboard", kind);
}

extern "C" fn cb_haptic(user_data: *mut c_void, kind: u32) {
    call_int(user_data, "haptic", kind);
}

extern "C" fn cb_share_file(user_data: *mut c_void, path: *const c_char) {
    call_string(user_data, "shareFile", path);
}

extern "C" fn cb_request_paste(user_data: *mut c_void) {
    let Some(java) = JavaHost::of(user_data) else { return };
    java.call("requestPaste", |env, obj| {
        env.call_method(obj, "requestPaste", "()V", &[])?;
        Ok(())
    });
}

extern "C" fn cb_save_to_photos(user_data: *mut c_void, path: *const c_char) {
    call_string(user_data, "saveToPhotos", path);
}

extern "C" fn cb_store(user_data: *mut c_void, action: u32) {
    call_int(user_data, "store", action);
}

fn callback_table(java: &JavaHost) -> CcHostCallbacks {
    CcHostCallbacks {
        user_data: std::ptr::from_ref(java).cast_mut().cast(),
        file_dialog: Some(cb_file_dialog),
        open_url: Some(cb_open_url),
        clipboard_set_image: Some(cb_clipboard_set_image),
        clipboard_get_image: Some(cb_clipboard_get_image),
        clipboard_set_text: Some(cb_clipboard_set_text),
        set_keyboard: Some(cb_set_keyboard),
        haptic: Some(cb_haptic),
        share_file: Some(cb_share_file),
        request_paste: Some(cb_request_paste),
        save_to_photos: Some(cb_save_to_photos),
        store: Some(cb_store),
    }
}

// ---- the Java `Native` class (Java → Rust) ------------------------------------------------

fn window_from_surface(env: &mut JNIEnv, surface: &JObject) -> Option<NativeWindow> {
    if surface.is_null() {
        return None;
    }
    // SAFETY: `surface` is a live `android.view.Surface` for this call; `from_surface` acquires
    // its own reference to the window, released when the `NativeWindow` drops.
    unsafe { NativeWindow::from_surface(env.get_raw().cast(), surface.as_raw().cast()) }
}

fn target(window: &NativeWindow) -> SurfaceTarget {
    SurfaceTarget::AndroidWindow(window.ptr().as_ptr().cast())
}

fn control(env: &mut JNIEnv, port: jint, token: &JString) -> Option<(u16, String)> {
    let port = u16::try_from(port).ok().filter(|p| *p != 0)?;
    let token = string(env, token).filter(|t| !t.is_empty())?;
    if let Err(e) = photocraft_automation::security::validate_token(&token) {
        log::error!("control server off: {e}");
        return None;
    }
    Some((port, token.to_ascii_lowercase()))
}

/// Start the app drawing into `surface`. Returns 0 on failure (the reason is in logcat).
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_carterware_cartercanvas_Native_create<'l>(
    mut env: JNIEnv<'l>,
    _class: JClass<'l>,
    services: JObject<'l>,
    surface: JObject<'l>,
    width_px: jint,
    height_px: jint,
    scale: jfloat,
    config_dir: JString<'l>,
    documents_dir: JString<'l>,
    control_port: jint,
    control_token: JString<'l>,
) -> jlong {
    logging::set_sink(logcat);
    let (Some(config), Some(documents)) = (string(&mut env, &config_dir), string(&mut env, &documents_dir)) else { return 0 };
    let control = control(&mut env, control_port, &control_token);
    let Some(window) = window_from_surface(&mut env, &surface) else {
        log::error!("CarterCanvas couldn't start: no window");
        return 0;
    };
    let (Ok(vm), Ok(services)) = (env.get_java_vm(), env.new_global_ref(&services)) else { return 0 };
    guard("create", 0, || {
        let dirs = Dirs { config: PathBuf::from(config), documents: PathBuf::from(documents) };
        logging::install(&dirs.config);
        let (w, h) = (u32::try_from(width_px).unwrap_or(1).max(1), u32::try_from(height_px).unwrap_or(1).max(1));
        log::info!("CarterCanvas {} starting on Android: {w}×{h} px @{scale}x", env!("CARGO_PKG_VERSION"));
        let java = Box::new(JavaHost { vm, services });
        let callbacks = Callbacks::new(callback_table(&java));
        let viewport = Viewport { width_px: w, height_px: h, scale, insets: [0.0; 4] };
        match Host::new(target(&window), viewport, dirs, callbacks, control) {
            Ok(host) => Box::into_raw(Box::new(App { host, window: Some(window), _java: java })) as jlong,
            Err(e) => {
                log::error!("CarterCanvas couldn't start: {e}");
                0
            }
        }
    })
}

/// Save the tool memory and free the app. `handle` is invalid afterwards.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_carterware_cartercanvas_Native_destroy(_env: JNIEnv, _class: JClass, handle: jlong) {
    if handle == 0 {
        return;
    }
    // SAFETY: `handle` came from `create` and is destroyed once.
    let mut app = unsafe { Box::from_raw(handle as *mut App) };
    guard("destroy", (), || app.host.shutdown());
    drop(app);
}

/// The view has a (new) window: draw into it.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_carterware_cartercanvas_Native_surfaceCreated<'l>(
    mut env: JNIEnv<'l>,
    _class: JClass<'l>,
    handle: jlong,
    surface: JObject<'l>,
    width_px: jint,
    height_px: jint,
    scale: jfloat,
    top: jfloat,
    left: jfloat,
    bottom: jfloat,
    right: jfloat,
) {
    let window = window_from_surface(&mut env, &surface);
    with_app(handle, "surfaceCreated", (), |app| {
        app.host.detach_window();
        app.window = None;
        let Some(window) = window else {
            log::error!("surfaceCreated: no window");
            return;
        };
        let viewport = Viewport {
            width_px: u32::try_from(width_px).unwrap_or(1).max(1),
            height_px: u32::try_from(height_px).unwrap_or(1).max(1),
            scale,
            insets: [top, left, bottom, right],
        };
        match app.host.attach_window(target(&window), viewport) {
            Ok(()) => app.window = Some(window),
            Err(e) => log::error!("surfaceCreated: {e}"),
        }
    });
}

/// The view's window is going away: stop drawing into it.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_carterware_cartercanvas_Native_surfaceDestroyed(_env: JNIEnv, _class: JClass, handle: jlong) {
    with_app(handle, "surfaceDestroyed", (), |app| {
        app.host.detach_window();
        app.window = None;
    });
}

/// The view changed size, density or system-bar insets (points: top, left, bottom, right).
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_carterware_cartercanvas_Native_resize(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
    width_px: jint,
    height_px: jint,
    scale: jfloat,
    top: jfloat,
    left: jfloat,
    bottom: jfloat,
    right: jfloat,
) {
    let (Ok(width_px), Ok(height_px)) = (u32::try_from(width_px), u32::try_from(height_px)) else { return };
    with_app(handle, "resize", (), |app| app.host.resize(Viewport { width_px, height_px, scale, insets: [top, left, bottom, right] }));
}

/// A Choreographer tick (`System.nanoTime()` seconds). Returns bit 1 when a frame was drawn and
/// bit 2 when a text field wants the keyboard.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_carterware_cartercanvas_Native_frame(_env: JNIEnv, _class: JClass, handle: jlong, timestamp: jdouble) -> jint {
    with_app(handle, "frame", 0, |app| {
        let r = app.host.frame(timestamp);
        jint::from(r.drew) | (jint::from(r.wants_keyboard) << 1)
    })
}

/// Touch and stylus samples, [`touch::FIELDS`] doubles each.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_carterware_cartercanvas_Native_touches<'l>(env: JNIEnv<'l>, _class: JClass<'l>, handle: jlong, data: JDoubleArray<'l>) {
    if data.is_null() {
        return;
    }
    let len = env.get_array_length(&data).ok().and_then(|n| usize::try_from(n).ok()).unwrap_or(0).min(touch::FIELDS * touch::MAX_SAMPLES);
    if len == 0 {
        return;
    }
    let mut buf = vec![0.0; len];
    if env.get_double_array_region(&data, 0, &mut buf).is_err() {
        return;
    }
    let touches = touch::parse(&buf);
    with_app(handle, "touches", (), |app| app.host.input().touches(&touches));
}

/// A mouse pointer or a hovering stylus at (x, y) points; `active` false when it left.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_carterware_cartercanvas_Native_hover(_env: JNIEnv, _class: JClass, handle: jlong, x: jfloat, y: jfloat, active: jboolean) {
    with_app(handle, "hover", (), |app| app.host.input().hover(x, y, flag(active)));
}

/// A mouse button (0 primary, 1 secondary, 2 middle).
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_carterware_cartercanvas_Native_pointerButton(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
    x: jfloat,
    y: jfloat,
    button: jint,
    pressed: jboolean,
) {
    let Ok(button) = u32::try_from(button) else { return };
    with_app(handle, "pointerButton", (), |app| app.host.input().pointer_button(x, y, button, flag(pressed)));
}

/// Mouse-wheel or touchpad scrolling, in points.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_carterware_cartercanvas_Native_scroll(_env: JNIEnv, _class: JClass, handle: jlong, dx: jfloat, dy: jfloat) {
    with_app(handle, "scroll", (), |app| app.host.input().scroll(dx, dy));
}

/// A hardware key went down or up; `text` is what it types (may be null). Returns whether the app
/// used it, so the host passes unknown keys on to the system.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_carterware_cartercanvas_Native_key<'l>(
    mut env: JNIEnv<'l>,
    _class: JClass<'l>,
    handle: jlong,
    code: jint,
    pressed: jboolean,
    meta: jint,
    repeat: jboolean,
    text: JString<'l>,
) -> jboolean {
    let text = string(&mut env, &text);
    let used = with_app(handle, "key", false, |app| {
        let modifiers = keys::modifiers(meta);
        let input = app.host.input();
        input.set_modifiers(modifiers);
        let key = keys::key(code);
        let pressed = flag(pressed);
        if let Some(key) = key {
            input.push(Event::Key { key, physical_key: Some(key), pressed, repeat: flag(repeat), modifiers });
        }
        let typed = pressed && text.as_deref().is_some_and(|t| keys::types_text(meta, t));
        if typed && let Some(t) = text {
            input.push(Event::Text(t));
        }
        key.is_some() || typed
    });
    if used { JNI_TRUE } else { JNI_FALSE }
}

/// Text from the on-screen keyboard or voice typing; "\n" is the keyboard's Return key.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_carterware_cartercanvas_Native_text<'l>(mut env: JNIEnv<'l>, _class: JClass<'l>, handle: jlong, text: JString<'l>) {
    let Some(text) = string(&mut env, &text) else { return };
    with_app(handle, "text", (), |app| {
        let input = app.host.input();
        // Return on the on-screen keyboard is a key with no physical key, which tells a dialog it
        // finishes the field rather than confirming the dialog.
        if text == "\n" {
            for pressed in [true, false] {
                input.push(Event::Key { key: egui::Key::Enter, physical_key: None, pressed, repeat: false, modifiers: Modifiers::NONE });
            }
        } else if !text.is_empty() {
            input.push(Event::Text(text));
        }
    });
}

/// The on-screen keyboard's delete key, `count` times.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_carterware_cartercanvas_Native_deleteBackward(_env: JNIEnv, _class: JClass, handle: jlong, count: jint) {
    let count = count.clamp(0, 256);
    with_app(handle, "deleteBackward", (), |app| {
        let input = app.host.input();
        for _ in 0..count {
            for pressed in [true, false] {
                input.push(Event::Key { key: egui::Key::Backspace, physical_key: Some(egui::Key::Backspace), pressed, repeat: false, modifiers: Modifiers::NONE });
            }
        }
    });
}

/// A message for the status line from the host: Save to Photos finished (`ok`), or why not.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_carterware_cartercanvas_Native_notice<'l>(mut env: JNIEnv<'l>, _class: JClass<'l>, handle: jlong, ok: jboolean, text: JString<'l>) {
    let Some(text) = string(&mut env, &text) else { return };
    with_app(handle, "notice", (), |app| app.host.notice(flag(ok), text));
}

/// The system hid the on-screen keyboard by itself.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_carterware_cartercanvas_Native_keyboardHidden(_env: JNIEnv, _class: JClass, handle: jlong) {
    with_app(handle, "keyboardHidden", (), |app| app.host.keyboard_hidden());
}

/// The clipboard's text, answering `requestPaste`.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_carterware_cartercanvas_Native_paste<'l>(mut env: JNIEnv<'l>, _class: JClass<'l>, handle: jlong, text: JString<'l>) {
    let Some(text) = string(&mut env, &text) else { return };
    with_app(handle, "paste", (), |app| app.host.input().push(Event::Paste(text)));
}

fn dialog_kind(kind: jint) -> Option<DialogKind> {
    Some(match kind {
        0 => DialogKind::OpenOne,
        1 => DialogKind::OpenMany,
        2 => DialogKind::Folder,
        3 => DialogKind::Save,
        4 => DialogKind::PhotosOne,
        5 => DialogKind::PhotosMany,
        _ => return None,
    })
}

/// The host's answer to file dialog `id`: a JSON array of paths, or null for Cancel.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_carterware_cartercanvas_Native_fileDialogAnswer<'l>(
    mut env: JNIEnv<'l>,
    _class: JClass<'l>,
    handle: jlong,
    id: jlong,
    kind: jint,
    paths_json: JString<'l>,
) {
    let json = string(&mut env, &paths_json);
    let id = id as u64;
    with_app(handle, "fileDialogAnswer", (), |app| {
        let Some(kind) = dialog_kind(kind) else {
            app.host.dialog_failed(id, "the picker answered with an unknown kind".into());
            return;
        };
        match json.as_deref().map(serde_json::from_str::<Vec<String>>) {
            None => app.host.answer_dialog(id, kind, None),
            Some(Ok(paths)) => app.host.answer_dialog(id, kind, Some(paths)),
            Some(Err(e)) => app.host.dialog_failed(id, format!("the file picker's answer couldn't be read: {e}")),
        }
    });
}

/// A file dialog the host couldn't show (`message` says why).
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_carterware_cartercanvas_Native_fileDialogFailed<'l>(mut env: JNIEnv<'l>, _class: JClass<'l>, handle: jlong, id: jlong, message: JString<'l>) {
    let message = string(&mut env, &message).unwrap_or_else(|| "the file picker isn't available".into());
    with_app(handle, "fileDialogFailed", (), |app| app.host.dialog_failed(id as u64, message));
}

/// Open files the system handed over (a JSON array of paths): Open with, Share to CarterCanvas.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_carterware_cartercanvas_Native_openPaths<'l>(mut env: JNIEnv<'l>, _class: JClass<'l>, handle: jlong, paths_json: JString<'l>) {
    let Some(json) = string(&mut env, &paths_json) else { return };
    with_app(handle, "openPaths", (), |app| match serde_json::from_str::<Vec<String>>(&json) {
        Ok(paths) => app.host.open_paths(paths),
        Err(e) => log::warn!("openPaths: {e}"),
    });
}

/// The activity resumed (true) or paused (false).
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_carterware_cartercanvas_Native_setFocused(_env: JNIEnv, _class: JClass, handle: jlong, focused: jboolean) {
    with_app(handle, "setFocused", (), |app| app.host.set_focused(flag(focused)));
}

/// The app is going to the background: flushes autosaves.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_carterware_cartercanvas_Native_background(_env: JNIEnv, _class: JClass, handle: jlong) {
    with_app(handle, "background", (), |app| app.host.will_background());
}

/// The system is low on memory (`onTrimMemory`).
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_carterware_cartercanvas_Native_memoryWarning(_env: JNIEnv, _class: JClass, handle: jlong) {
    with_app(handle, "memoryWarning", (), |app| app.host.memory_warning());
}

/// Whether any open document has unsaved changes.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_carterware_cartercanvas_Native_hasUnsaved(_env: JNIEnv, _class: JClass, handle: jlong) -> jboolean {
    if with_app(handle, "hasUnsaved", false, |app| app.host.has_unsaved_work()) { JNI_TRUE } else { JNI_FALSE }
}

/// Play Billing says an unlock is (or isn't) owned.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_carterware_cartercanvas_Native_setUnlock<'l>(mut env: JNIEnv<'l>, _class: JClass<'l>, product_id: JString<'l>, unlocked: jboolean) {
    let Some(id) = string(&mut env, &product_id) else { return };
    guard("setUnlock", (), || {
        if let Some(u) = Unlock::from_product_id(&id) {
            unlocks::set_unlocked(u, flag(unlocked));
        }
    });
}

/// A product's localized price from Play Billing.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_carterware_cartercanvas_Native_setUnlockPrice<'l>(mut env: JNIEnv<'l>, _class: JClass<'l>, product_id: JString<'l>, price: JString<'l>) {
    let (Some(id), Some(price)) = (string(&mut env, &product_id), string(&mut env, &price)) else { return };
    guard("setUnlockPrice", (), || {
        unlocks::update_store(|s| {
            if let Some(i) = Unlock::from_product_id(&id).and_then(|u| Unlock::ALL.iter().position(|x| *x == u)) {
                if let Some(slot) = s.prices.get_mut(i) {
                    *slot = Some(price);
                }
            } else if id == unlocks::product::GALLERY_CREDIT {
                s.gallery_price = Some(price);
            }
        });
    });
}

/// The gallery credits the host has on record.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_carterware_cartercanvas_Native_setGalleryCredits(_env: JNIEnv, _class: JClass, credits: jint) {
    guard("setGalleryCredits", (), || unlocks::set_gallery_credits(u32::try_from(credits).unwrap_or(0)));
}

/// The gallery credits left after the app spent some, for the host to keep.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_carterware_cartercanvas_Native_galleryCredits(_env: JNIEnv, _class: JClass) -> jint {
    guard("galleryCredits", 0, || jint::try_from(unlocks::store().gallery_credits).unwrap_or(jint::MAX))
}

/// A purchase or restore started (true) or the store is idle again.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_carterware_cartercanvas_Native_storeBusy(_env: JNIEnv, _class: JClass, busy: jboolean) {
    guard("storeBusy", (), || {
        unlocks::update_store(|s| {
            s.busy = flag(busy);
            if s.busy {
                s.message = None;
            }
        });
    });
}

/// What the store has to say (purchase done, cancelled, failed); null clears it.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_carterware_cartercanvas_Native_storeMessage<'l>(mut env: JNIEnv<'l>, _class: JClass<'l>, message: JString<'l>) {
    let text = string(&mut env, &message);
    guard("storeMessage", (), || {
        unlocks::update_store(|s| {
            s.busy = false;
            s.message = text;
        });
    });
}

/// eframe links winit, whose Android backend requires an activity glue with this entry point.
/// CarterCanvas runs in its own Java Activity, so a `NativeActivity` never starts it.
#[unsafe(no_mangle)]
fn android_main(_app: winit::platform::android::activity::AndroidApp) {
    log::error!("CarterCanvas runs in its Java activity, not a NativeActivity");
}
