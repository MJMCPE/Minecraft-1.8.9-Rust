//! Android build of the client: the same code as `mc-client` (its `main.rs` is included here as the crate root),
//! started by the NativeActivity through `android_main` instead of the binary's `main`.
//!
//! The desktop code finds its folders through `HOME`/`XDG_*`; on Android they point to the app's private storage.
//! It plays by touch (on-screen joystick and buttons, `mc-client/src/touch.rs`); a USB or Bluetooth keyboard and
//! mouse also work.

#![allow(dead_code)]

include!("../../mc-client/src/main.rs");

#[cfg(target_os = "android")]
#[no_mangle]
fn android_main(android: winit::platform::android::activity::AndroidApp) {
    if let Some(dir) = android.internal_data_path() {
        // Still single-threaded here (nothing else has started yet).
        std::env::set_var("HOME", &dir);
        std::env::set_var("XDG_DATA_HOME", dir.join("data"));
    }
    set_android_app(android);
    main();
}
