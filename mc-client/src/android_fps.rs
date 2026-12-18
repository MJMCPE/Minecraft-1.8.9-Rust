//! Android: FPS sem o teto da tela quando o VSync está desligado.
//!
//! O wgpu 24 no GL (EGL) só oferece `Fifo` e nunca chama `eglSwapInterval(0)`: com VSync OFF e FPS "Ilimitado" o
//! jogo ficava preso na taxa da tela (120 FPS num celular de 120 Hz). No Vulkan o carregador do Android só põe o
//! intervalo 0 com `Mailbox`; quando a superfície não oferece esse modo o wgpu cai no `Fifo` e o teto volta (Adreno
//! do Poco F7 Pro ainda em 120). Aqui o `ANativeWindow` recebe `setSwapInterval(0)` direto (o mesmo que o EGL do
//! Android faz no `eglSwapInterval(0)` e o Vulkan no `Mailbox`), em qualquer backend, depois de cada
//! `surface.configure`, porque o wgpu recria a superfície ou o swapchain e eles voltam ao intervalo 1.
//!
//! Mesmo com o intervalo 0 o Android não mostra mais quadros que a taxa da tela e segura o jogo esperando uma imagem
//! livre (Mali-G720 em `Mailbox` ainda em 120). Por isso o renderer recebe a taxa da tela ([`taxa_tela`]) e, com o
//! VSync OFF, desenha sem esperar e só copia o quadro mais novo para a tela no ritmo dela.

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
pub fn aplicar(r: &mut mc_render::Renderer, vsync: bool) {
    let chave = (r.configuracoes << 1) | vsync as u64;
    if FEITO.swap(chave, Ordering::Relaxed) == chave {
        return;
    }
    let Some(app) = crate::android_app() else { return };
    r.set_taxa_tela(taxa_tela(&app));
    if ((r.configuracoes << 1) | vsync as u64) != chave {
        // `set_taxa_tela` reconfigurou a superfície: o intervalo é posto no próximo quadro.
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

/// Maior taxa de atualização (Hz) entre os modos da tela (`Display.getSupportedModes`, Android 6+), ou a atual. A
/// maior e não a atual: com a taxa variável a tela pode estar em 60 Hz na hora da leitura e subir para 120 no jogo.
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
