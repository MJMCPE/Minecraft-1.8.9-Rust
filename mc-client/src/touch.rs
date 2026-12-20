//! Touch controls: the Android APK is played without a keyboard or mouse.
//!
//! On the game screen there is an analog stick (left corner, wherever the finger touches), jump, sneak, sprint,
//! attack and use buttons (right corner) and a row at the top (drop, inventory, chat, camera, pause). Dragging a finger
//! on the rest of the screen looks around; a quick tap uses/places and holding still breaks/attacks, as in Pocket Edition.
//! Tapping on the hotbar picks the slot.
//!
//! With a screen open (menus, inventory, chat) the finger becomes the mouse: tapping clicks. In the inventory, holding still is the
//! right button (takes half the stack) and dragging is the left button drag. A "Keyboard" button opens the Android
//! keyboard and the "X" closes the inventory or the chat (the same as Esc or Android's Back).
//!
//! This module only decides: it receives the touches and returns [`Saida`]s, which `game.rs` applies through the same paths as the
//! keyboard and mouse. Screen coordinates in GUI pixels (the `ScaledResolution` size).
//!
//! On PC, `MINE_RS_TOUCH=1` turns the controls on and the left mouse button plays the role of a finger (for testing).

use std::time::{Duration, Instant};

use mc_render::ui::UiBatch;

/// Holding still therefore becomes the right button (inventory) or continuous attack (world).
pub const SEGURAR: Duration = Duration::from_millis(350);
/// Up to this distance (GUI pixels) the finger still counts as stationary.
pub const PARADO: f32 = 6.0;
/// Analog stick radius in GUI pixels.
pub const RAIO: f32 = 26.0;
/// Buttons on the right and in the top row.
const B: f32 = 30.0;
const M: f32 = 4.0;
const TOPO_W: f32 = 30.0;
const TOPO_H: f32 = 16.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Botao {
    Pular,
    Agachar,
    Correr,
    Atacar,
    Usar,
    Soltar,
    Inventario,
    Chat,
    Camera,
    Pausa,
    /// Only with a screen open: opens/closes the Android keyboard.
    Teclado,
    /// Only with the inventory or chat open: Esc.
    Fechar,
}

impl Botao {
    fn rotulo(self) -> &'static str {
        match self {
            Botao::Pular => "Pular",
            Botao::Agachar => "Agachar",
            Botao::Correr => "Correr",
            Botao::Atacar => "Atacar",
            Botao::Usar => "Usar",
            Botao::Soltar => "Soltar",
            Botao::Inventario => "Inv",
            Botao::Chat => "Chat",
            Botao::Camera => "F5",
            Botao::Pausa => "II",
            Botao::Teclado => "Teclado",
            Botao::Fechar => "X",
        }
    }
}

/// What the game does with the touches.
#[derive(Clone, Debug, PartialEq)]
pub enum Saida {
    /// Turn the camera; in "mouse pixels" (the game applies the options' sensitivity).
    Olhar(f32, f32),
    /// In-game mouse button, in LWJGL's code (-100 left, -99 right), pressed or released.
    BotaoJogo(i32, bool),
    /// Tap on a key button (inventory, chat, drop, camera, pause, close).
    Tecla(Botao),
    /// Opens or closes the Android keyboard.
    Teclado,
    /// Slot da hotbar.
    Slot(u8),
    /// The finger as the GUI mouse: position in GUI pixels.
    Mouse(f32, f32),
    /// GUI click: 0 left, 1 right; pressed or released.
    Clique(u8, bool),
}

/// Which screen the touch is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Modo {
    /// Playing, with no screen open.
    Jogo,
    /// Menu, chat or loading screen: the finger is the mouse.
    Menu { fechar: bool },
    /// Inventory or another container: tapping is the left button, holding is the right.
    Inventario,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ret {
    pub x0: f32,
    pub y0: f32,
    pub x1: f32,
    pub y1: f32,
}

impl Ret {
    fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Ret { x0: x, y0: y, x1: x + w, y1: y + h }
    }
    pub fn contem(&self, p: (f32, f32)) -> bool {
        p.0 >= self.x0 && p.0 < self.x1 && p.1 >= self.y0 && p.1 < self.y1
    }
}

/// Position of each control on a screen of `w`x`h` GUI pixels.
pub fn layout(w: f32, h: f32, modo: Modo) -> Vec<(Botao, Ret)> {
    match modo {
        Modo::Jogo => {
            let col1 = w - M - B;
            let col2 = col1 - M - B;
            let lin1 = h - M - B;
            let lin2 = lin1 - M - B;
            let lin3 = lin2 - M - B;
            let mut v = vec![
                (Botao::Pular, Ret::new(col1, lin1, B, B)),
                (Botao::Agachar, Ret::new(col2, lin1, B, B)),
                (Botao::Usar, Ret::new(col1, lin2, B, B)),
                (Botao::Atacar, Ret::new(col2, lin2, B, B)),
                (Botao::Correr, Ret::new(col1, lin3, B, B)),
            ];
            let topo = [Botao::Pausa, Botao::Camera, Botao::Chat, Botao::Inventario, Botao::Soltar];
            for (i, b) in topo.into_iter().enumerate() {
                v.push((b, Ret::new(w - (i as f32 + 1.0) * (TOPO_W + 2.0) - M + 2.0, M, TOPO_W, TOPO_H)));
            }
            v
        }
        Modo::Menu { .. } | Modo::Inventario => {
            let fechar = matches!(modo, Modo::Inventario | Modo::Menu { fechar: true });
            let tw = 46.0;
            let mut v = vec![(Botao::Teclado, Ret::new(w - M - tw, M, tw, TOPO_H))];
            if fechar {
                v.push((Botao::Fechar, Ret::new(w - 2.0 * M - tw - TOPO_H, M, TOPO_H, TOPO_H)));
            }
            v
        }
    }
}

/// Area where the finger becomes the analog stick: the left third of the screen, below the top strip.
pub fn zona_analogico(w: f32, h: f32) -> Ret {
    Ret { x0: 0.0, y0: h * 0.3, x1: w * 0.38, y1: h }
}

/// Hotbar: 182x22 at the bottom center, 20 px slots (`GuiIngame.renderTooltip`).
pub fn hotbar(w: f32, h: f32) -> Ret {
    let cx = (w / 2.0).floor();
    Ret { x0: cx - 91.0, y0: h - 22.0, x1: cx + 91.0, y1: h }
}

/// Where the analog stick is drawn with no finger.
pub fn analogico_parado(w: f32, h: f32) -> (f32, f32) {
    let _ = w;
    (M + RAIO + 10.0, h - M - RAIO - 10.0)
}

/// Analog stick directions (the walk keys).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Direcoes {
    pub frente: bool,
    pub tras: bool,
    pub esquerda: bool,
    pub direita: bool,
    /// Pushed to the edge forward: sprints (like double W).
    pub correr: bool,
}

/// Directions for the analog stick displaced `(dx, dy)` GUI pixels from the center (y down).
pub fn direcoes(dx: f32, dy: f32) -> Direcoes {
    let len = (dx * dx + dy * dy).sqrt();
    if len < RAIO * 0.3 {
        return Direcoes::default();
    }
    let (nx, ny) = (dx / len, dy / len);
    // 0.38 ≈ sin(22.5°): eight equal directions.
    let frente = ny < -0.38;
    Direcoes {
        frente,
        tras: ny > 0.38,
        esquerda: nx < -0.38,
        direita: nx > 0.38,
        correr: frente && ny < -0.92 && len >= RAIO * 0.95,
    }
}

#[derive(Clone, Debug)]
enum Papel {
    Analogico { centro: (f32, f32), pos: (f32, f32) },
    Botao(Botao),
    Olhar { inicio: Instant, origem: (f32, f32), ultimo: (f32, f32), andou: bool, atacando: bool },
    Hotbar,
    /// GUI finger (the mouse). `apertado`: the left click was already sent; `direito`: the hold already became a right click.
    Gui { inicio: Instant, origem: (f32, f32), apertado: bool, direito: bool },
    /// A finger that does nothing (a second finger on a screen, or one left over from a screen switch).
    Nada,
}

#[derive(Clone, Debug)]
struct Dedo {
    id: u64,
    papel: Papel,
}

pub struct Toque {
    /// Controls on (Android, or `MINE_RS_TOUCH=1` on PC).
    pub ativo: bool,
    /// On PC, the mouse plays the finger's role.
    pub emular_mouse: bool,
    dedos: Vec<Dedo>,
    saidas: Vec<Saida>,
    pub direcoes: Direcoes,
    pub pulando: bool,
    pub agachado: bool,
    pub correndo: bool,
    /// Android keyboard open (requested by us).
    pub teclado: bool,
    /// Android: the last one to move was a real mouse (USB/Bluetooth), not the finger. The mouse is captured as on
    /// PC and the buttons disappear, unless "Touch screen" is on in Controls.
    pub mouse: bool,
    modo: Option<Modo>,
    /// Button held right now (to draw pressed).
    segurados: Vec<Botao>,
}

impl Toque {
    pub fn new(ativo: bool, emular_mouse: bool) -> Self {
        Toque {
            ativo,
            emular_mouse,
            dedos: Vec::new(),
            saidas: Vec::new(),
            direcoes: Direcoes::default(),
            pulando: false,
            agachado: false,
            correndo: false,
            teclado: false,
            mouse: false,
            modo: None,
            segurados: Vec::new(),
        }
    }

    /// On on Android; on PC only with `MINE_RS_TOUCH=1`.
    pub fn do_ambiente() -> Self {
        let pc = std::env::var("MINE_RS_TOUCH").is_ok_and(|v| v == "1");
        Toque::new(cfg!(target_os = "android") || pc, pc && !cfg!(target_os = "android"))
    }

    pub fn drenar(&mut self) -> Vec<Saida> {
        std::mem::take(&mut self.saidas)
    }

    /// The screen changed (opened the inventory, returned to the game...): releases everything that was pressed.
    pub fn trocar_modo(&mut self, modo: Modo) {
        if self.modo == Some(modo) {
            return;
        }
        let antes = self.modo.replace(modo);
        if antes.is_none() {
            return;
        }
        for d in &mut self.dedos {
            match d.papel {
                Papel::Olhar { atacando: true, .. } => self.saidas.push(Saida::BotaoJogo(-100, false)),
                Papel::Botao(Botao::Atacar) => self.saidas.push(Saida::BotaoJogo(-100, false)),
                Papel::Botao(Botao::Usar) => self.saidas.push(Saida::BotaoJogo(-99, false)),
                Papel::Gui { apertado: true, .. } => self.saidas.push(Saida::Clique(0, false)),
                _ => {}
            }
            d.papel = Papel::Nada;
        }
        self.direcoes = Direcoes::default();
        self.pulando = false;
        self.segurados.clear();
        if modo != Modo::Jogo {
            // Does sneaking stay on with the inventory open? In Java the keys are released (unPressAllKeys).
            self.agachado = false;
        }
    }

    pub fn modo(&self) -> Option<Modo> {
        self.modo
    }

    /// A finger touched `p` (GUI pixels).
    pub fn comecou(&mut self, id: u64, p: (f32, f32), tela: (f32, f32), agora: Instant) {
        self.dedos.retain(|d| d.id != id);
        let modo = self.modo.unwrap_or(Modo::Jogo);
        let (w, h) = tela;
        if let Some((b, _)) = layout(w, h, modo).into_iter().find(|(_, r)| r.contem(p)) {
            self.apertar(b);
            self.dedos.push(Dedo { id, papel: Papel::Botao(b) });
            return;
        }
        let papel = match modo {
            Modo::Jogo => {
                if hotbar(w, h).contem(p) {
                    let slot = ((p.0 - hotbar(w, h).x0 - 1.0) / 20.0).clamp(0.0, 8.0) as u8;
                    self.saidas.push(Saida::Slot(slot));
                    Papel::Hotbar
                } else if zona_analogico(w, h).contem(p) && !self.dedos.iter().any(|d| matches!(d.papel, Papel::Analogico { .. })) {
                    Papel::Analogico { centro: p, pos: p }
                } else {
                    Papel::Olhar { inicio: agora, origem: p, ultimo: p, andou: false, atacando: false }
                }
            }
            Modo::Menu { .. } | Modo::Inventario => {
                if self.dedos.iter().any(|d| matches!(d.papel, Papel::Gui { .. })) {
                    Papel::Nada
                } else {
                    self.saidas.push(Saida::Mouse(p.0, p.1));
                    let apertado = matches!(modo, Modo::Menu { .. });
                    if apertado {
                        // Menus: presses right away, so sliders and lists follow the finger.
                        self.saidas.push(Saida::Clique(0, true));
                    }
                    Papel::Gui { inicio: agora, origem: p, apertado, direito: false }
                }
            }
        };
        self.dedos.push(Dedo { id, papel });
    }

    /// Finger `id` moved to `p`.
    pub fn moveu(&mut self, id: u64, p: (f32, f32)) {
        let Some(d) = self.dedos.iter_mut().find(|d| d.id == id) else { return };
        match &mut d.papel {
            Papel::Analogico { centro, pos } => {
                *pos = p;
                let (dx, dy) = (p.0 - centro.0, p.1 - centro.1);
                self.direcoes = direcoes(dx, dy);
            }
            Papel::Olhar { origem, ultimo, andou, .. } => {
                let (dx, dy) = (p.0 - ultimo.0, p.1 - ultimo.1);
                *ultimo = p;
                if !*andou && dist(*origem, p) > PARADO {
                    *andou = true;
                }
                // GUI pixels become "mouse pixels" of a scale-4 screen (a common phone): the same drag
                // turns the same angle at any resolution.
                self.saidas.push(Saida::Olhar(dx * 4.0, dy * 4.0));
            }
            Papel::Gui { origem, apertado, direito, .. } => {
                self.saidas.push(Saida::Mouse(p.0, p.1));
                if !*apertado && !*direito && dist(*origem, p) > PARADO {
                    // Inventory: dragging is the left-button drag, from where the finger touched.
                    *apertado = true;
                    self.saidas.push(Saida::Mouse(origem.0, origem.1));
                    self.saidas.push(Saida::Clique(0, true));
                    self.saidas.push(Saida::Mouse(p.0, p.1));
                }
            }
            _ => {}
        }
    }

    /// Finger `id` left the screen (or the system cancelled the touch).
    pub fn terminou(&mut self, id: u64, agora: Instant) {
        let Some(i) = self.dedos.iter().position(|d| d.id == id) else { return };
        let d = self.dedos.remove(i);
        match d.papel {
            Papel::Analogico { .. } => self.direcoes = Direcoes::default(),
            Papel::Botao(b) => self.soltar(b),
            Papel::Olhar { inicio, andou, atacando, .. } => {
                if atacando {
                    self.saidas.push(Saida::BotaoJogo(-100, false));
                } else if !andou && agora.duration_since(inicio) < SEGURAR {
                    // Quick tap in the world: use/place.
                    self.saidas.push(Saida::BotaoJogo(-99, true));
                    self.saidas.push(Saida::BotaoJogo(-99, false));
                }
            }
            Papel::Gui { apertado, direito, .. } => {
                if apertado {
                    self.saidas.push(Saida::Clique(0, false));
                } else if !direito {
                    self.saidas.push(Saida::Clique(0, true));
                    self.saidas.push(Saida::Clique(0, false));
                }
            }
            Papel::Hotbar | Papel::Nada => {}
        }
    }

    /// Called every frame: the stationary finger becomes continuous attack (world) or right button (inventory).
    pub fn tick(&mut self, agora: Instant) {
        for d in &mut self.dedos {
            match &mut d.papel {
                Papel::Olhar { inicio, andou: false, atacando, .. } if !*atacando && agora.duration_since(*inicio) >= SEGURAR => {
                    *atacando = true;
                    self.saidas.push(Saida::BotaoJogo(-100, true));
                }
                Papel::Gui { inicio, apertado: false, direito, origem } if !*direito && agora.duration_since(*inicio) >= SEGURAR => {
                    *direito = true;
                    self.saidas.push(Saida::Mouse(origem.0, origem.1));
                    self.saidas.push(Saida::Clique(1, true));
                    self.saidas.push(Saida::Clique(1, false));
                }
                _ => {}
            }
        }
    }

    fn apertar(&mut self, b: Botao) {
        self.segurados.push(b);
        match b {
            Botao::Pular => self.pulando = true,
            Botao::Agachar => self.agachado = !self.agachado,
            Botao::Correr => self.correndo = !self.correndo,
            Botao::Atacar => self.saidas.push(Saida::BotaoJogo(-100, true)),
            Botao::Usar => self.saidas.push(Saida::BotaoJogo(-99, true)),
            Botao::Teclado => self.saidas.push(Saida::Teclado),
            Botao::Soltar | Botao::Inventario | Botao::Chat | Botao::Camera | Botao::Pausa | Botao::Fechar => {
                self.saidas.push(Saida::Tecla(b))
            }
        }
    }

    fn soltar(&mut self, b: Botao) {
        if let Some(i) = self.segurados.iter().position(|&s| s == b) {
            self.segurados.remove(i);
        }
        match b {
            Botao::Pular => self.pulando = self.segurados.contains(&Botao::Pular),
            Botao::Atacar => self.saidas.push(Saida::BotaoJogo(-100, false)),
            Botao::Usar => self.saidas.push(Saida::BotaoJogo(-99, false)),
            _ => {}
        }
    }

    /// Draws the current screen's controls on top of everything.
    /// `digitando`: text of the focused field. With the phone keyboard open, it covers the bottom of the screen (the
    /// chat field, the menu ones): the text appears in a strip at the top.
    pub fn desenhar(&self, ui: &mut UiBatch, w: f32, h: f32, digitando: Option<&str>) {
        let Some(modo) = self.modo else { return };
        if let (true, Some(t)) = (self.teclado, digitando) {
            let lw = (w - 2.0 * M).min(300.0);
            let r = Ret::new((w - lw) / 2.0, M + TOPO_H + 3.0, lw, 14.0);
            caixa(ui, r, 0xD0_00_00_00);
            let t = format!("{t}_");
            // Long text: shows the end (where you type).
            let mut ini = 0;
            while ui.text_width(&t[ini..]) > lw - 6.0 && ini < t.len() {
                ini += t[ini..].chars().next().map_or(1, char::len_utf8);
            }
            ui.text(r.x0 + 3.0, r.y0 + 3.0, &t[ini..], 0xFF_FF_FF_FF, true);
        }
        for (b, r) in layout(w, h, modo) {
            let ligado = self.segurados.contains(&b)
                || (b == Botao::Agachar && self.agachado)
                || (b == Botao::Correr && self.correndo)
                || (b == Botao::Teclado && self.teclado);
            let fundo = if ligado { 0xA0_FF_FF_FF } else { 0x70_00_00_00 };
            caixa(ui, r, fundo);
            let texto = if ligado { 0xFF_FF_FF_A0 } else { 0xFF_FF_FF_FF };
            // A wide label (Sneak) shrinks to fit in the button.
            let rot = b.rotulo();
            let tw = ui.text_width(rot);
            let k = ((r.x1 - r.x0 - 4.0) / tw).min(1.0);
            let x = (r.x0 + r.x1) / 2.0 - tw * k / 2.0;
            let y = (r.y0 + r.y1) / 2.0 - 4.0 * k;
            ui.text_scaled(x, y, rot, texto, true, k);
        }
        if modo == Modo::Jogo {
            let (centro, pos) = self
                .dedos
                .iter()
                .find_map(|d| match d.papel {
                    Papel::Analogico { centro, pos } => Some((centro, pos)),
                    _ => None,
                })
                .unwrap_or_else(|| {
                    let c = analogico_parado(w, h);
                    (c, c)
                });
            let base = Ret { x0: centro.0 - RAIO, y0: centro.1 - RAIO, x1: centro.0 + RAIO, y1: centro.1 + RAIO };
            caixa(ui, base, 0x50_00_00_00);
            let (mut dx, mut dy) = (pos.0 - centro.0, pos.1 - centro.1);
            let len = (dx * dx + dy * dy).sqrt();
            if len > RAIO {
                dx *= RAIO / len;
                dy *= RAIO / len;
            }
            let k = 9.0;
            let pino = Ret { x0: centro.0 + dx - k, y0: centro.1 + dy - k, x1: centro.0 + dx + k, y1: centro.1 + dy + k };
            caixa(ui, pino, if len > 0.0 { 0xC0_FF_FF_FF } else { 0x90_C0_C0_C0 });
        }
    }
}

fn dist(a: (f32, f32), b: (f32, f32)) -> f32 {
    ((a.0 - b.0).powi(2) + (a.1 - b.1).powi(2)).sqrt()
}

/// Box with a light 1 px border.
fn caixa(ui: &mut UiBatch, r: Ret, fundo: u32) {
    let (x0, y0, x1, y1) = (r.x0.round() as i32, r.y0.round() as i32, r.x1.round() as i32, r.y1.round() as i32);
    crate::gui::rect(ui, x0, y0, x1, y1, fundo);
    let borda = 0x90_FF_FF_FF;
    crate::gui::rect(ui, x0, y0, x1, y0 + 1, borda);
    crate::gui::rect(ui, x0, y1 - 1, x1, y1, borda);
    crate::gui::rect(ui, x0, y0 + 1, x0 + 1, y1 - 1, borda);
    crate::gui::rect(ui, x1 - 1, y0 + 1, x1, y1 - 1, borda);
}

#[cfg(test)]
mod tests {
    use super::*;

    const TELA: (f32, f32) = (600.0, 270.0);

    fn t0() -> Instant {
        Instant::now()
    }

    fn jogo() -> Toque {
        let mut t = Toque::new(true, false);
        t.trocar_modo(Modo::Jogo);
        t
    }

    fn centro_de(b: Botao, modo: Modo) -> (f32, f32) {
        let (_, r) = layout(TELA.0, TELA.1, modo).into_iter().find(|(x, _)| *x == b).unwrap();
        ((r.x0 + r.x1) / 2.0, (r.y0 + r.y1) / 2.0)
    }

    #[test]
    fn analogico_anda_nas_oito_direcoes() {
        assert_eq!(direcoes(0.0, 0.0), Direcoes::default());
        assert_eq!(direcoes(2.0, -3.0), Direcoes::default(), "zona morta");
        let d = direcoes(0.0, -20.0);
        assert!(d.frente && !d.tras && !d.esquerda && !d.direita && !d.correr);
        assert!(direcoes(0.0, -RAIO).correr, "empurrado até a borda corre");
        let d = direcoes(15.0, -15.0);
        assert!(d.frente && d.direita && !d.correr);
        let d = direcoes(-20.0, 0.0);
        assert!(d.esquerda && !d.frente && !d.tras);
        let d = direcoes(0.0, 20.0);
        assert!(d.tras && !d.frente);
    }

    #[test]
    fn dedo_no_canto_esquerdo_vira_analogico() {
        let mut t = jogo();
        let agora = t0();
        t.comecou(1, (60.0, 200.0), TELA, agora);
        t.moveu(1, (60.0, 180.0));
        assert!(t.direcoes.frente);
        t.terminou(1, agora);
        assert_eq!(t.direcoes, Direcoes::default());
        assert!(t.drenar().is_empty(), "andar não clica nem gira");
    }

    #[test]
    fn arrastar_no_mundo_olha_e_tocar_usa() {
        let mut t = jogo();
        let agora = t0();
        t.comecou(2, (400.0, 100.0), TELA, agora);
        t.moveu(2, (410.0, 95.0));
        assert_eq!(t.drenar(), vec![Saida::Olhar(40.0, -20.0)]);
        t.terminou(2, agora);
        assert!(t.drenar().is_empty(), "arrasto não usa item");

        t.comecou(3, (400.0, 100.0), TELA, agora);
        t.terminou(3, agora + Duration::from_millis(100));
        assert_eq!(t.drenar(), vec![Saida::BotaoJogo(-99, true), Saida::BotaoJogo(-99, false)]);
    }

    #[test]
    fn segurar_parado_no_mundo_quebra() {
        let mut t = jogo();
        let agora = t0();
        t.comecou(4, (400.0, 100.0), TELA, agora);
        t.tick(agora + Duration::from_millis(100));
        assert!(t.drenar().is_empty());
        t.tick(agora + SEGURAR);
        assert_eq!(t.drenar(), vec![Saida::BotaoJogo(-100, true)]);
        t.tick(agora + SEGURAR * 2);
        assert!(t.drenar().is_empty(), "aperta uma vez só");
        t.terminou(4, agora + SEGURAR * 3);
        assert_eq!(t.drenar(), vec![Saida::BotaoJogo(-100, false)]);
    }

    #[test]
    fn botoes_do_jogo() {
        let mut t = jogo();
        let agora = t0();
        t.comecou(1, centro_de(Botao::Pular, Modo::Jogo), TELA, agora);
        assert!(t.pulando);
        t.terminou(1, agora);
        assert!(!t.pulando);

        t.comecou(1, centro_de(Botao::Agachar, Modo::Jogo), TELA, agora);
        t.terminou(1, agora);
        assert!(t.agachado, "agachar alterna");
        t.comecou(1, centro_de(Botao::Agachar, Modo::Jogo), TELA, agora);
        t.terminou(1, agora);
        assert!(!t.agachado);

        t.comecou(1, centro_de(Botao::Atacar, Modo::Jogo), TELA, agora);
        t.terminou(1, agora);
        assert_eq!(t.drenar(), vec![Saida::BotaoJogo(-100, true), Saida::BotaoJogo(-100, false)]);

        t.comecou(1, centro_de(Botao::Inventario, Modo::Jogo), TELA, agora);
        t.terminou(1, agora);
        assert_eq!(t.drenar(), vec![Saida::Tecla(Botao::Inventario)]);
    }

    #[test]
    fn hotbar_escolhe_o_slot() {
        let mut t = jogo();
        let hb = hotbar(TELA.0, TELA.1);
        t.comecou(1, (hb.x0 + 5.0, hb.y0 + 10.0), TELA, t0());
        t.comecou(2, (hb.x1 - 5.0, hb.y0 + 10.0), TELA, t0());
        assert_eq!(t.drenar(), vec![Saida::Slot(0), Saida::Slot(8)]);
    }

    #[test]
    fn varios_dedos_ao_mesmo_tempo() {
        let mut t = jogo();
        let agora = t0();
        t.comecou(1, (60.0, 200.0), TELA, agora);
        t.comecou(2, (400.0, 100.0), TELA, agora);
        t.comecou(3, centro_de(Botao::Pular, Modo::Jogo), TELA, agora);
        t.moveu(1, (60.0, 170.0));
        t.moveu(2, (405.0, 100.0));
        assert!(t.direcoes.frente && t.pulando);
        assert_eq!(t.drenar(), vec![Saida::Olhar(20.0, 0.0)]);
    }

    #[test]
    fn menu_clica_na_hora() {
        let mut t = Toque::new(true, false);
        t.trocar_modo(Modo::Menu { fechar: false });
        let agora = t0();
        t.comecou(1, (300.0, 120.0), TELA, agora);
        t.moveu(1, (310.0, 120.0));
        t.terminou(1, agora);
        assert_eq!(
            t.drenar(),
            vec![Saida::Mouse(300.0, 120.0), Saida::Clique(0, true), Saida::Mouse(310.0, 120.0), Saida::Clique(0, false)]
        );
        // A second finger does not click.
        t.comecou(1, (300.0, 120.0), TELA, agora);
        t.comecou(2, (100.0, 100.0), TELA, agora);
        assert_eq!(t.drenar(), vec![Saida::Mouse(300.0, 120.0), Saida::Clique(0, true)]);
    }

    #[test]
    fn inventario_toque_segurar_e_arrastar() {
        let mut t = Toque::new(true, false);
        t.trocar_modo(Modo::Inventario);
        let agora = t0();
        // Toque: esquerdo.
        t.comecou(1, (300.0, 120.0), TELA, agora);
        t.terminou(1, agora + Duration::from_millis(80));
        assert_eq!(t.drenar(), vec![Saida::Mouse(300.0, 120.0), Saida::Clique(0, true), Saida::Clique(0, false)]);
        // Hold: right, and releasing afterward does not click again.
        t.comecou(1, (300.0, 120.0), TELA, agora);
        t.tick(agora + SEGURAR);
        t.terminou(1, agora + SEGURAR * 2);
        assert_eq!(
            t.drenar(),
            vec![Saida::Mouse(300.0, 120.0), Saida::Mouse(300.0, 120.0), Saida::Clique(1, true), Saida::Clique(1, false)]
        );
        // Drag: presses the left button where it touched.
        t.comecou(1, (300.0, 120.0), TELA, agora);
        t.moveu(1, (320.0, 120.0));
        t.terminou(1, agora);
        assert_eq!(
            t.drenar(),
            vec![
                Saida::Mouse(300.0, 120.0),
                Saida::Mouse(320.0, 120.0),
                Saida::Mouse(300.0, 120.0),
                Saida::Clique(0, true),
                Saida::Mouse(320.0, 120.0),
                Saida::Clique(0, false)
            ]
        );
    }

    #[test]
    fn trocar_de_tela_solta_o_que_estava_apertado() {
        let mut t = jogo();
        let agora = t0();
        t.comecou(1, (60.0, 200.0), TELA, agora);
        t.moveu(1, (60.0, 170.0));
        t.comecou(2, centro_de(Botao::Atacar, Modo::Jogo), TELA, agora);
        t.drenar();
        t.trocar_modo(Modo::Inventario);
        assert_eq!(t.direcoes, Direcoes::default());
        assert_eq!(t.drenar(), vec![Saida::BotaoJogo(-100, false)]);
        // The leftover finger does nothing when it leaves.
        t.terminou(1, agora);
        t.terminou(2, agora);
        assert!(t.drenar().is_empty());
    }

    #[test]
    fn botoes_da_tela_aberta() {
        let mut t = Toque::new(true, false);
        t.trocar_modo(Modo::Menu { fechar: false });
        let l = layout(TELA.0, TELA.1, Modo::Menu { fechar: false });
        assert!(l.iter().any(|(b, _)| *b == Botao::Teclado));
        assert!(!l.iter().any(|(b, _)| *b == Botao::Fechar));
        assert!(layout(TELA.0, TELA.1, Modo::Inventario).iter().any(|(b, _)| *b == Botao::Fechar));
        t.comecou(1, centro_de(Botao::Teclado, Modo::Menu { fechar: false }), TELA, t0());
        assert_eq!(t.drenar(), vec![Saida::Teclado]);
    }

    #[test]
    fn controles_cabem_na_menor_tela() {
        // Smallest GUI screen in the game: 320x240. Nothing overlaps or goes off screen, and the buttons do not cover the hotbar.
        for &(w, h) in &[(320.0, 240.0), (480.0, 270.0), (600.0, 270.0), (341.0, 256.0)] {
            let l = layout(w, h, Modo::Jogo);
            let hb = hotbar(w, h);
            for (i, (_, a)) in l.iter().enumerate() {
                assert!(a.x0 >= 0.0 && a.y0 >= 0.0 && a.x1 <= w && a.y1 <= h, "{w}x{h}: fora da tela");
                assert!(a.x1 <= hb.x0 || a.x0 >= hb.x1 || a.y1 <= hb.y0, "{w}x{h}: cobre a hotbar");
                for (_, b) in &l[i + 1..] {
                    let sobrepoe = a.x0 < b.x1 && b.x0 < a.x1 && a.y0 < b.y1 && b.y0 < a.y1;
                    assert!(!sobrepoe, "{w}x{h}: botões sobrepostos");
                }
            }
            // The hotbar has priority over the analog stick zone; the idle analog stick cannot cover it.
            let (ax, _) = analogico_parado(w, h);
            assert!(ax + RAIO <= hb.x0, "{w}x{h}: analógico em cima da hotbar");
        }
    }
}
