//! Captura do mouse no jogo (`MouseHelper.grabMouseCursor` do 1.8.9).
//!
//! O LWJGL prende o cursor e o devolve ao centro da janela; os cliques chegam sempre, onde quer que o mouse "ande".
//! O winit não trava o cursor no X11 (`CursorGrabMode::Locked` não existe lá): sobra o `Confined`, em que o cursor
//! escondido continua andando pela janela. No Windows o `Locked` existe (um `ClipCursor` de 1 px, que o `set_grab`
//! põe no centro) e nenhuma das duas proteções abaixo entra; se ele falhar, o `Confined` cai na volta ao centro.
//!
//! No X11, um clique com o cursor escondido em cima de outra janela (a faixa de uma dock que se esconde, um painel,
//! um aviso) é entregue pelo servidor X como evento "core" da captura, que o winit não lê: o aperto ou a soltura
//! some. Olhando para baixo o cursor escondido para na borda de baixo, onde ficam as docks: a fireball no chão não
//! saía, o bloco falhava e o ataque ficava "preso" (a soltura perdida).
//! Duas proteções, as duas como o GLFW faz no modo de cursor desativado:
//!
//! - [`fora_do_miolo`]: sem trava de verdade, o cursor volta ao centro antes de chegar perto de qualquer borda;
//! - [`Captura::botao_cru`]: no X11, com o mouse capturado, os botões vêm do dispositivo (XInput2 cru), que não
//!   depende da janela debaixo do cursor.

/// Botão esquerdo no código do LWJGL (`Mouse.getEventButton() - 100`): direito -99, meio -98, laterais -97 e -96.
pub const MOUSE_ESQUERDO: i32 = -100;

/// Fração da janela, para cada lado do centro, em que o cursor escondido pode andar antes de voltar ao centro. Um
/// evento de movimento nunca anda um quarto da janela de uma vez, então o cursor não alcança a borda.
const MIOLO: f64 = 0.25;

/// O cursor escondido saiu do miolo da janela e precisa voltar ao centro.
pub fn fora_do_miolo(pos: (f64, f64), tamanho: (u32, u32)) -> bool {
    let (w, h) = (tamanho.0 as f64, tamanho.1 as f64);
    (pos.0 - w / 2.0).abs() > w * MIOLO || (pos.1 - h / 2.0).abs() > h * MIOLO
}

/// Botão do protocolo X (o `detail` do `XI_RawButtonPress`) no código do LWJGL (`Mouse.getEventButton() - 100`).
/// 4 a 7 são a roda (que continua vindo pelo evento da janela) e não entram.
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

/// Como o mouse está capturado nesta plataforma.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Captura {
    /// A janela é do X11 (só lá os botões crus valem; no Windows e no Wayland a janela recebe todos os cliques).
    pub x11: bool,
    /// O `CursorGrabMode::Locked` funcionou: o sistema segura o cursor e não é preciso devolvê-lo ao centro.
    pub travado: bool,
    /// Já chegou um botão cru: o dispositivo manda os botões, então com o mouse capturado eles valem no lugar dos da
    /// janela (os dois chegam para o mesmo clique; ler os dois contaria o clique em dobro).
    crus: bool,
    /// Botões que o jogo está vendo apertados desde a captura (bit n = código -100 + n). O X manda cada botão cru mais
    /// de uma vez (pelo dispositivo e pelo ponteiro mestre, e por cada dispositivo que aperte o mesmo botão): só a
    /// primeira descida e a primeira subida valem.
    apertados: u8,
}

impl Captura {
    /// Um botão do dispositivo (`DeviceEvent::Button`): o código do LWJGL dele quando o jogo deve tratar o evento.
    /// None fora do X11, para a roda, sem o mouse capturado e para as repetições do mesmo aperto ou da mesma soltura.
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

    /// O clique da janela que capturou o mouse: o botão continua apertado, e a soltura dele vem pelo dispositivo.
    pub fn capturou_com(&mut self, lw: i32) {
        if (MOUSE_ESQUERDO..MOUSE_ESQUERDO + 8).contains(&lw) {
            self.apertados |= 1u8 << (lw - MOUSE_ESQUERDO);
        }
    }

    /// A captura começou ou acabou: nenhum botão conta como apertado.
    pub fn soltar_botoes(&mut self) {
        self.apertados = 0;
    }

    /// Com o mouse capturado, os botões do jogo vêm do dispositivo e os eventos de botão da janela são ignorados.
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
        // A faixa da dock escondida (y 1077 de 1080) e as bordas ficam muito além do miolo.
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
        // O X entrega o mesmo botão pelo dispositivo e pelo ponteiro mestre: descida, descida, subida, subida.
        let mut c = Captura { x11: true, ..Default::default() };
        let eventos = [(true, Some(-100)), (true, None), (false, Some(-100)), (false, None), (true, Some(-100)), (false, Some(-100))];
        for (apertou, esperado) in eventos {
            assert_eq!(c.botao_cru(1, apertou, true), esperado, "apertou {apertou}");
        }
        // Dois botões ao mesmo tempo não se misturam (o direito segurado enquanto o esquerdo clica).
        assert_eq!(c.botao_cru(3, true, true), Some(-99));
        assert_eq!(c.botao_cru(1, true, true), Some(-100));
        assert_eq!(c.botao_cru(1, false, true), Some(-100));
        assert_eq!(c.botao_cru(3, false, true), Some(-99));
    }

    #[test]
    fn soltura_do_clique_que_capturou_vem_pelo_dispositivo() {
        // O aperto que captura o mouse é o da janela (ainda não havia captura); a soltura já vem crua e tem que
        // chegar ao jogo, senão o botão ficaria preso.
        let mut c = Captura { x11: true, ..Default::default() };
        assert_eq!(c.botao_cru(3, true, false), None);
        c.soltar_botoes();
        c.capturou_com(-99);
        assert_eq!(c.botao_cru(3, false, true), Some(-99));
        assert_eq!(c.botao_cru(3, false, true), None);
        // Uma soltura sem aperto conhecido (botão segurado ao fechar uma tela) não entra.
        c.soltar_botoes();
        assert_eq!(c.botao_cru(1, false, true), None);
    }
}
