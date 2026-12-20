//! Android: FPS without the screen cap when VSync is off.
//!
//! wgpu 24 on GL (EGL) only offers `Fifo` and never calls `eglSwapInterval(0)`: with VSync OFF and FPS "Unlimited" the
//! game was stuck at the screen rate (120 FPS on a 120 Hz phone). On Vulkan the Android loader only sets
//! interval 0 with `Mailbox`; when the surface does not offer that mode wgpu falls back to `Fifo` and the cap returns (Adreno
//! on a test phone still at 120). Here the `ANativeWindow` gets `setSwapInterval(0)` directly (the same thing the
//! Android EGL does in `eglSwapInterval(0)` and Vulkan does with `Mailbox`), on any backend, after every
//! `surface.configure`, because wgpu recreates the surface or swapchain and they go back to interval 1.
//!
//! Even with interval 0 Android does not show more frames than the screen rate and holds the game waiting for a free
//! image (Mali-G720 on `Mailbox` still at 120). So the renderer receives the screen rate ([`taxa_tela`]) and, with
//! VSync OFF, draws without waiting and only copies the newest frame to the screen at its pace.

use std::sync::atomic::{AtomicU64, Ordering};

/// `ANativeWindow` from `system/window.h` (stable since Android 1.6; the NDK only exposes the opaque pointer).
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

/// Last renderer `configuracoes` already handled and its VSync (0 = none).
static FEITO: AtomicU64 = AtomicU64::new(0);

/// Called every frame; only acts when the surface was reconfigured or VSync changed.
pub fn aplicar(r: &mut mc_render::Renderer, vsync: bool) {
    let chave = (r.configuracoes << 1) | vsync as u64;
    if FEITO.swap(chave, Ordering::Relaxed) == chave {
        return;
    }
    let Some(app) = crate::android_app() else { return };
    r.set_taxa_tela(taxa_tela(&app));
    if ((r.configuracoes << 1) | vsync as u64) != chave {
        // `set_taxa_tela` reconfigured the surface: the interval is set on the next frame.
        return;
    }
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

/// Highest refresh rate (Hz) among the screen's modes (`Display.getSupportedModes`, Android 6+), or the current one. The
/// highest and not the current one: with a variable rate the screen may be at 60 Hz when read and go up to 120 in the game.
fn taxa_tela(app: &winit::platform::android::activity::AndroidApp) -> Option<f32> {
    use jni::objects::{JObject, JObjectArray};
    let vm = unsafe { jni::JavaVM::from_raw(app.vm_as_ptr() as *mut jni::sys::JavaVM).ok()? };
    let mut env = vm.attach_current_thread_permanently().ok()?;
    let activity = unsafe { JObject::from_raw(app.activity_as_ptr() as jni::sys::jobject) };
    let r = (|| -> jni::errors::Result<f32> {
        let wm = env.call_method(&activity, "getWindowManager", "()Landroid/view/WindowManager;", &[])?.l()?;
        let tela = env.call_method(&wm, "getDefaultDisplay", "()Landroid/view/Display;", &[])?.l()?;
        let mut hz = env.call_method(&tela, "getRefreshRate", "()F", &[])?.f()?;
        let modos = JObjectArray::from(env.call_method(&tela, "getSupportedModes", "()[Landroid/view/Display$Mode;", &[])?.l()?);
        for i in 0..env.get_array_length(&modos)? {
            let m = env.get_object_array_element(&modos, i)?;
            hz = hz.max(env.call_method(&m, "getRefreshRate", "()F", &[])?.f()?);
            env.delete_local_ref(m)?;
        }
        env.delete_local_ref(modos)?;
        env.delete_local_ref(tela)?;
        env.delete_local_ref(wm)?;
        Ok(hz)
    })();
    if r.is_err() {
        let _ = env.exception_clear();
    }
    r.ok()
}
