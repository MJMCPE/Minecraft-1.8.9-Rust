// Windows: no console window in the final executable (see `winapp`).
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

// The whole game is in `main.rs`, which the `mc-android` crate also includes for the APK.
include!("main.rs");
