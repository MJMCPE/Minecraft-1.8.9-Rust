// Windows: sem janela de console no executável final (veja `winapp`).
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

// O jogo inteiro está em `main.rs`, que o crate `mc-android` também inclui para o APK.
include!("main.rs");
