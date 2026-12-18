//! Android: FPS sem o teto da tela quando o VSync está desligado.
//!
//! O wgpu 24 no GL (EGL) só oferece `Fifo` e nunca chama `eglSwapInterval(0)`: com VSync OFF e FPS "Ilimitado" o
//! jogo ficava preso na taxa da tela (120 FPS num celular de 120 Hz). No Vulkan o carregador do Android só põe o
//! intervalo 0 com `Mailbox`; quando a superfície não oferece esse modo o wgpu cai no `Fifo` e o teto volta (Adreno
//! do Poco F7 Pro ainda em 120). Aqui o `ANativeWindow` recebe `setSwapInterval(0)` direto (o mesmo que o EGL do
//! Android faz no `eglSwapInterval(0)` e o Vulkan no `Mailbox`), em qualquer backend, depois de cada
//! `surface.configure`, porque o wgpu recria a superfície ou o swapchain e eles voltam ao intervalo 1.

use std::sync::atomic::{AtomicU64, Ordering};

/// `ANativeWindow` de `system/window.h` (estável desde o Android 1.6; a NDK só expõe o ponteiro opaco).
#[repr(C)]
struct NativeWindow {
    magic: i32,
    version: i32,
    reserved: [*mut std::ffi::c_void; 4],
    inc_ref: *const std::ffi::c_void,
    dec_ref: *const std::ffi::c_void,
    flags: u32,
    min_swap_interval: i32,
    max_swap_interval: i32,
    xdpi: f32,
    ydpi: f32,
    oem: [isize; 4],
    set_swap_interval: Option<unsafe extern "C" fn(*mut NativeWindow, i32) -> i32>,
}

/// `ANDROID_NATIVE_WINDOW_MAGIC` = '_wnd'.
const MAGIC: i32 = ((b'_' as i32) << 24) | ((b'w' as i32) << 16) | ((b'n' as i32) << 8) | (b'd' as i32);

/// Último `configuracoes` do renderer já tratado e o VSync dele (0 = nenhum).
static FEITO: AtomicU64 = AtomicU64::new(0);

/// Chamado a cada quadro; só age quando a superfície foi reconfigurada ou o VSync mudou.
pub fn aplicar(r: &mc_render::Renderer, vsync: bool) {
    let chave = (r.configuracoes << 1) | vsync as u64;
    if FEITO.swap(chave, Ordering::Relaxed) == chave {
        return;
    }
    let Some(app) = crate::android_app() else { return };
    let Some(janela) = app.native_window() else { return };
    let p = janela.ptr().as_ptr() as *mut NativeWindow;
    unsafe {
        let w = &*p;
        if w.magic != MAGIC {
            return;
        }
        let intervalo = if vsync { 1 } else { 0 }.clamp(w.min_swap_interval, w.max_swap_interval.max(w.min_swap_interval));
        if let Some(f) = w.set_swap_interval {
            f(p, intervalo);
        }
    }
}
