//! CarterCanvas for Android.
//!
//! The Java host (`android/`) owns the Activity, the `SurfaceView`, the system pickers, the share
//! sheet and Play Billing. This crate runs the same [`cartercanvas_ios::host::Host`] the iPhone
//! and iPad app uses, on a Vulkan (or GL) surface made from the view's `ANativeWindow`, and turns
//! Android touches, stylus samples and key events into the host's input ([`keys`], [`touch`]).
//! The JNI entry points the Java `Native` class declares are in `jni_host`.

#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]

pub mod keys;
pub mod touch;

#[cfg(target_os = "android")]
mod jni_host;
