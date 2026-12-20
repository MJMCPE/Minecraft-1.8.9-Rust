//! Mouse capture in game (1.8.9's `MouseHelper.grabMouseCursor`).
//!
//! LWJGL grabs the cursor and returns it to the window center; clicks always arrive, wherever the mouse "moves".
//! winit does not lock the cursor on X11 (`CursorGrabMode::Locked` does not exist there): that leaves `Confined`, in which the hidden
//! cursor keeps moving around the window. On Windows `Locked` exists (a 1 px `ClipCursor`, which `set_grab`
//! puts at the center) and neither of the two safeguards below applies; if it fails, `Confined` falls back to the return to center.
//!
//! On X11, a click with the hidden cursor over another window (the strip of a hiding dock, a panel,
//! a notification) is delivered by the X server as a "core" event of the grab, which winit does not read: the press or release
//! is lost. Looking down, the hidden cursor stops at the bottom edge, where the docks are: the fireball on the ground did not
//! fire, the block failed and the attack got "stuck" (the lost release).
//! Two safeguards, both as GLFW does in disabled-cursor mode:
//!
//! - [`fora_do_miolo`]: without a real lock, the cursor returns to the center before getting near any edge;
//! - [`Captura::botao_cru`]: on X11, with the mouse captured, buttons come from the device (raw XInput2), which does not
//!   depend on the window under the cursor.

/// Left button in LWJGL's code (`Mouse.getEventButton() - 100`): right -99, middle -98, side buttons -97 and -96.
pub const MOUSE_ESQUERDO: i32 = -100;

/// Fraction of the window, on each side of the center, in which the hidden cursor may move before returning to the center. A
/// motion event never moves a quarter of the window at once, so the cursor does not reach the edge.
const MIOLO: f64 = 0.25;

/// The hidden cursor left the middle of the window and must return to the center.
pub fn fora_do_miolo(pos: (f64, f64), tamanho: (u32, u32)) -> bool {
    let (w, h) = (tamanho.0 as f64, tamanho.1 as f64);
    (pos.0 - w / 2.0).abs() > w * MIOLO || (pos.1 - h / 2.0).abs() > h * MIOLO
}

/// X protocol button (the `detail` of `XI_RawButtonPress`) in LWJGL's code (`Mouse.getEventButton() - 100`).
/// 4 to 7 are the wheel (which still arrives through the window event) and are not included.
fn botao_x11(botao: u32) -> Option<i32> {
    Some(match botao {
        1 => MOUSE_ESQUERDO,
        2 => MOUSE_ESQUERDO + 2,
        3 => MOUSE_ESQUERDO + 1,
        8 => MOUSE_ESQUERDO + 3,
        9 => MOUSE_ESQUERDO + 4,
        _ => return None,
    })
}

/// How the mouse is captured on this platform.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Captura {
    /// The window is X11 (only there do raw buttons apply; on Windows and Wayland the window receives all clicks).
    pub x11: bool,
    /// `CursorGrabMode::Locked` worked: the system holds the cursor and there is no need to return it to the center.
    pub travado: bool,
    /// A raw button has arrived: the device sends the buttons, so with the mouse captured they count in place of the window's
    /// (both arrive for the same click; reading both would count the click twice).
    crus: bool,
    /// Buttons the game sees as pressed since the capture (bit n = code -100 + n). X sends each raw button more
    /// than once (through the device and the master pointer, and for each device that presses the same button): only the
    /// first press and first release count.
    apertados: u8,
}

impl Captura {
    /// A device button (`DeviceEvent::Button`): its LWJGL code when the game should handle the event.
    /// None outside X11, for the wheel, without the mouse captured and for repeats of the same press or release.
    pub fn botao_cru(&mut self, botao: u32, apertou: bool, capturado: bool) -> Option<i32> {
        if !self.x11 {
            return None;
        }
        self.crus = true;
        let lw = botao_x11(botao)?;
        let bit = 1u8 << (lw - MOUSE_ESQUERDO);
        if !capturado || (self.apertados & bit != 0) == apertou {
            return None;
        }
        self.apertados ^= bit;
        Some(lw)
    }

    /// The click in the window that captured the mouse: the button stays pressed, and its release comes through the device.
    pub fn capturou_com(&mut self, lw: i32) {
        if (MOUSE_ESQUERDO..MOUSE_ESQUERDO + 8).contains(&lw) {
            self.apertados |= 1u8 << (lw - MOUSE_ESQUERDO);
        }
    }

    /// The capture started or ended: no button counts as pressed.
    pub fn soltar_botoes(&mut self) {
        self.apertados = 0;
    }

    /// With the mouse captured, the game's buttons come from the device and the window's button events are ignored.
    pub fn botoes_do_dispositivo(&self, capturado: bool) -> bool {
        capturado && self.x11 && self.crus
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cursor_volta_ao_centro_antes_da_borda() {
        let t = (1920, 1029);
        assert!(!fora_do_miolo((960.0, 514.5), t));
        assert!(!fora_do_miolo((960.0 + 479.0, 514.5 - 257.0), t));
        // The hidden dock strip (y 1077 of 1080) and the edges are far beyond the middle.
        assert!(fora_do_miolo((960.0, 1002.0), t));
        assert!(fora_do_miolo((960.0, 780.0), t));
        assert!(fora_do_miolo((1450.0, 514.5), t));
        assert!(fora_do_miolo((0.0, 0.0), t));
    }

    #[test]
    fn botoes_crus_do_x11_no_codigo_do_lwjgl() {
        let mut c = Captura { x11: true, ..Default::default() };
        assert_eq!(c.botao_cru(1, true, true), Some(-100));
        assert_eq!(c.botao_cru(3, true, true), Some(-99));
        assert_eq!(c.botao_cru(2, true, true), Some(-98));
        assert_eq!(c.botao_cru(8, true, true), Some(-97));
        assert_eq!(c.botao_cru(9, true, true), Some(-96));
        for roda in 4..=7 {
            assert_eq!(c.botao_cru(roda, true, true), None);
        }
    }

    #[test]
    fn botoes_do_dispositivo_so_no_x11_capturado_e_depois_do_primeiro_cru() {
        let mut c = Captura { x11: true, ..Default::default() };
        assert!(!c.botoes_do_dispositivo(true), "antes do primeiro botão cru a janela continua valendo");
        assert_eq!(c.botao_cru(1, true, false), None, "sem captura o botão cru não entra no jogo");
        assert!(c.botoes_do_dispositivo(true));
        assert!(!c.botoes_do_dispositivo(false), "com tela aberta os cliques são os da janela");
        let mut fora = Captura::default();
        assert_eq!(fora.botao_cru(1, true, true), None);
        assert!(!fora.botoes_do_dispositivo(true), "fora do X11 nunca");
    }

    #[test]
    fn botao_cru_repetido_conta_uma_vez() {
        // X delivers the same button through the device and the master pointer: down, down, up, up.
        let mut c = Captura { x11: true, ..Default::default() };
        let eventos = [(true, Some(-100)), (true, None), (false, Some(-100)), (false, None), (true, Some(-100)), (false, Some(-100))];
        for (apertou, esperado) in eventos {
            assert_eq!(c.botao_cru(1, apertou, true), esperado, "apertou {apertou}");
        }
        // Two buttons at the same time do not get mixed up (right held while left clicks).
        assert_eq!(c.botao_cru(3, true, true), Some(-99));
        assert_eq!(c.botao_cru(1, true, true), Some(-100));
        assert_eq!(c.botao_cru(1, false, true), Some(-100));
        assert_eq!(c.botao_cru(3, false, true), Some(-99));
    }

    #[test]
    fn soltura_do_clique_que_capturou_vem_pelo_dispositivo() {
        // The press that captures the mouse is the window's (there was no capture yet); the release already comes raw and has to
        // reach the game, otherwise the button would stay stuck.
        let mut c = Captura { x11: true, ..Default::default() };
        assert_eq!(c.botao_cru(3, true, false), None);
        c.soltar_botoes();
        c.capturou_com(-99);
        assert_eq!(c.botao_cru(3, false, true), Some(-99));
        assert_eq!(c.botao_cru(3, false, true), None);
        // A release with no known press (button held while closing a screen) is not included.
        c.soltar_botoes();
        assert_eq!(c.botao_cru(1, false, true), None);
    }
}
