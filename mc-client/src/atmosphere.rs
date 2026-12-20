//! Client atmosphere: connects the world (biomes, time, weather, block at the eye) to the sky, fog,
//! cloud and light map computations of `mc_render::sky` (ported from WorldProvider/World/
//! EntityRenderer da 1.8.9).

use mc_render::sky::{self, Effects, FogIn, FogMode, Medium, SkyWorld};
use glam::{Mat4, Vec3};
use mc_render::skygeo::{cloud_draws, sky_draws, weather_draws, CloudFrame, SkyFrame, WeatherFrame, WeatherWorld};
use mc_render::{Sky, SkyDraw};
use mc_world::blocks::BlockTable;
use mc_world::chunk::Section;
use mc_world::World;

use crate::rain::{add_rain_particles, RainFx};

/// Everything `sky::lightmap` reads: dimension, time, rain, thunder, lightning, flicker, gamma, night vision and the `pt`.
type ChaveLuz = (i32, i64, u32, u32, i32, u32, u32, Option<i32>, u32);

fn chave_luz(w: &SkyWorld, flicker: f32, gamma: f32, night_vision: Option<i32>, pt: f32) -> ChaveLuz {
    // No `..`: a new field in SkyWorld breaks the build and forces a decision on whether it goes into the key.
    // `flat` is not included: the light map does not read it.
    let SkyWorld { dimension, time, flat: _, rain, thunder, lightning } = *w;
    // `pt` only matters for night vision that still flickers (<= 200 ticks); otherwise the map does not depend on it.
    let pt = if matches!(night_vision, Some(t) if t <= 200) { pt.to_bits() } else { 0 };
    (dimension, time, rain.to_bits(), thunder.to_bits(), lightning, flicker.to_bits(), gamma.to_bits(), night_vision, pt)
}

/// Input for one frame.
pub struct FrameIn {
    /// Tick fraction (partialTicks).
    pub pt: f32,
    /// Player's feet, already interpolated.
    pub feet: [f64; 3],
    /// Tick position (not interpolated): `entity.posX/Y/Z`.
    pub pos: [f64; 3],
    pub eye_height: f64,
    pub yaw: f32,
    pub pitch: f32,
    pub render_distance: i32,
    /// "LOD distance" option on: end of the world fog in blocks (0 = the render distance).
    pub lod_far: f32,
    pub fancy: bool,
    /// Clouds option: 0 off, 1 fast, 2 fancy.
    pub clouds: i32,
    pub gamma: f32,
    pub fx: Effects,
}

pub struct FrameOut {
    pub sky: Sky,
    pub sky_draws: Vec<SkyDraw>,
    /// Rain and snow (`renderRainSnow`).
    pub weather_draws: Vec<SkyDraw>,
    pub late_draws: Vec<SkyDraw>,
}

/// The loaded world as seen by `renderRainSnow`.
struct Ww<'a>(&'a World);

impl WeatherWorld for Ww<'_> {
    fn biome(&self, x: i32, z: i32) -> u8 {
        self.0.biome_at(x, z)
    }

    fn precipitation_height(&self, x: i32, z: i32) -> i32 {
        self.0.precipitation_height(x, z)
    }

    /// `getLightFromNeighborsFor` (without the rule for blocks that look at their neighbors), raw chunk light.
    fn light(&self, x: i32, y: i32, z: i32) -> (u8, u8) {
        if !(0..256).contains(&y) {
            return (if self.0.has_sky { 15 } else { 0 }, 0);
        }
        let Some(col) = self.0.columns.get(&(x >> 4, z >> 4)) else { return (0, 0) };
        match &col.sections[(y >> 4) as usize] {
            Some(s) => {
                let l = s.light(Section::index(x & 15, y & 15, z & 15));
                (l >> 4, l & 15)
            }
            None => (if self.0.has_sky { 15 } else { 0 }, 0),
        }
    }
}

pub struct Atmosphere {
    /// Player's OptiFine: fog, sky, clouds and rain disabled.
    pub vis: crate::visuals::Visuals,
    pub world: SkyWorld,
    /// Cached sky color blend: (position, radius, `World.biome_rev`) -> color.
    blend: Option<((i32, i32, i32, i32, u32), i32)>,
    /// Light map of the last frame with the key of the inputs that generated it (only changes on the tick, not per frame).
    lm: Option<(ChaveLuz, [[u8; 3]; 256])>,
    flicker: f32,
    flicker_d: f32,
    fog1: f32,
    fog2: f32,
    cloud_ticks: i32,
    /// `EntityRenderer.rendererUpdateCount`.
    renderer_ticks: i32,
    rng: u64,
    /// `EntityRenderer.rainSoundCounter`.
    rain_sound_counter: i32,
}

impl Default for Atmosphere {
    fn default() -> Self {
        Self { vis: Default::default(), world: SkyWorld { time: 6000, ..Default::default() }, blend: None, lm: None, flicker: 0.0, flicker_d: 0.0, fog1: 0.0, fog2: 0.0, cloud_ticks: 0, renderer_ticks: 0, rng: 0x2545F4914F6CDD1D, rain_sound_counter: 0 }
    }
}

impl Atmosphere {
    /// New world (join or dimension change).
    pub fn reset(&mut self, dimension: i32) {
        self.world = SkyWorld { dimension, time: self.world.time, ..Default::default() };
        self.blend = None;
    }

    /// Only for the test mode without a server: already stabilized brightness of the spot under open sky.
    pub fn open_sky_for_test(&mut self) {
        self.fog1 = 1.0;
        self.fog2 = 1.0;
    }

    pub fn set_time(&mut self, time: i64) {
        self.world.time = time.abs();
    }

    /// `S2BPacketChangeGameState` (NetHandlerPlayClient.handleChangeGameState).
    pub fn game_state(&mut self, reason: u8, value: f32) {
        // ofWeather:false / mod_weather: rain and thunder stay at 0 (even the sky does not darken).
        if !self.vis.weather {
            self.world.rain = 0.0;
            self.world.thunder = 0.0;
            return;
        }
        match reason {
            1 => self.world.rain = 0.0,
            2 => self.world.rain = 1.0,
            7 => self.world.rain = value,
            8 => self.world.thunder = value,
            _ => {}
        }
    }

    fn random(&mut self) -> f64 {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 7;
        self.rng ^= self.rng << 17;
        (self.rng >> 11) as f64 / (1u64 << 53) as f64
    }

    /// One tick of `EntityRenderer.updateRenderer` (torch flicker, fog brightness) and
    /// de `RenderGlobal.updateClouds`.
    pub fn tick(&mut self, world: &World, feet: [f64; 3], render_distance: i32) {
        let (a, b, c) = (self.random(), self.random(), self.random());
        let d = self.random();
        self.flicker_d = (self.flicker_d as f64 + (a - b) * c * d) as f32;
        self.flicker_d = (self.flicker_d as f64 * 0.9) as f32;
        self.flicker += (self.flicker_d - self.flicker) * 1.0;
        self.renderer_ticks = self.renderer_ticks.wrapping_add(1);
        self.fog2 = self.fog1;
        let (x, y, z) = (feet[0].floor() as i32, feet[1].floor() as i32, feet[2].floor() as i32);
        if crate::test_world::ceu_ligado() {
            return;
        }
        let f3 = self.world.light_table()[Self::light_at(world, x, y, z, self.world.skylight_subtracted(1.0)) as usize];
        let f4 = render_distance as f32 / 32.0;
        let f2 = f3 * (1.0 - f4) + f4;
        self.fog1 += (f2 - self.fog1) * 0.1;
        self.cloud_ticks += 1;
    }

    /// `EntityRenderer.addRainParticles`, right after the tick's `++rendererUpdateCount`.
    pub fn rain_fx(&mut self, world: &World, table: &BlockTable, feet: [f64; 3], fancy: bool, setting: i32) -> Vec<RainFx> {
        if !(self.vis.rain && self.vis.weather) {
            return Vec::new();
        }
        let tick = self.renderer_ticks;
        let strength = self.world.rain_strength();
        add_rain_particles(world, table, tick, feet, strength, fancy, setting, &mut self.rain_sound_counter)
    }

    /// `World.getLightFromNeighbors` without the rule for blocks that look at their neighbors.
    fn light_at(world: &World, x: i32, y: i32, z: i32, subtracted: i32) -> i32 {
        if !(0..256).contains(&y) {
            return 15;
        }
        let Some(col) = world.columns.get(&(x >> 4, z >> 4)) else { return 0 };
        match &col.sections[(y >> 4) as usize] {
            Some(s) => {
                let l = s.light(Section::index(x & 15, y & 15, z & 15)) as i32;
                let (sky, blk) = (l >> 4, l & 15);
                blk.max(if world.has_sky { sky - subtracted } else { 0 }).clamp(0, 15)
            }
            None => 15 - subtracted.min(15),
        }
    }

    /// `ActiveRenderInfo.getBlockAtEntityViewpoint`.
    fn medium_at(world: &World, p: [f64; 3]) -> Medium {
        let mat = |s: u16| match s >> 4 {
            8 | 9 => Medium::Water,
            10 | 11 => Medium::Lava,
            _ => Medium::Air,
        };
        let (x, y, z) = (p[0].floor() as i32, p[1].floor() as i32, p[2].floor() as i32);
        let s = world.block(x, y, z);
        let m = mat(s);
        if m != Medium::Air {
            let meta = (s & 15) as i32;
            let lh = ((if meta >= 8 { 0 } else { meta }) + 1) as f32 / 9.0 - 0.11111111;
            if p[1] >= (y + 1) as f64 - lh as f64 {
                return mat(world.block(x, y + 1, z));
            }
        }
        m
    }

    /// `sky::lightmap` only when some input changed: time, weather and flicker advance on the tick, so most frames reuse it.
    fn lightmap(&mut self, gamma: f32, night_vision: Option<i32>, pt: f32) -> [[u8; 3]; 256] {
        let chave = chave_luz(&self.world, self.flicker, gamma, night_vision, pt);
        if let Some((k, lm)) = &self.lm {
            if *k == chave {
                return *lm;
            }
        }
        let lm = sky::lightmap(&self.world, self.flicker, gamma, night_vision, pt);
        self.lm = Some((chave, lm));
        lm
    }

    /// Everything the renderer needs in this frame.
    pub fn frame(&mut self, world: &World, i: &FrameIn) -> FrameOut {
        let w = self.world;
        let pt = i.pt;
        let eye = [i.feet[0], i.feet[1] + i.eye_height, i.feet[2]];
        let angle = w.celestial_angle(pt);
        // World.getSkyColorBody: the block at the entity's feet (posX, posY, posZ), not the eye's.
        let (bx, by, bz) = (i.feet[0].floor() as i32, i.feet[1].floor() as i32, i.feet[2].floor() as i32);
        let radius = sky::sky_blend_radius(i.render_distance, i.fancy);
        let key = (bx, by, bz, radius, world.biome_rev);
        let rgb = match self.blend {
            Some((k, c)) if k == key => c,
            _ => {
                let c = sky::sky_blend_color(bx, by, bz, radius, &|x, z| world.biome_at(x, z));
                self.blend = Some((key, c));
                c
            }
        };
        let sky_color = w.sky_color(angle, rgb, pt);
        let medium = Self::medium_at(world, eye);
        let far = (i.render_distance * 16) as f32;
        let fog_color = sky::update_fog_color(&FogIn {
            w: &w,
            pt,
            render_distance_chunks: i.render_distance,
            look: sky::look_vector(i.pitch, i.yaw),
            sky: sky_color,
            medium,
            fx: i.fx,
            smooth_brightness: self.fog2 + (self.fog1 - self.fog2) * pt,
            eye_y: i.feet[1],
        });
        // ofFogType:3 removes the air fog (blindness remains).
        let vis = self.vis;
        let fog_medium = medium;
        let no_fog = !vis.fog && fog_medium == Medium::Air && i.fx.blindness.is_none();
        let enc = |m: FogMode| match m {
            _ if no_fog => [0.0, 0.0, 0.0, -1.0],
            FogMode::Linear { start, end } => [start, end, 0.0, 0.0],
            FogMode::Exp { density } => [0.0, 1.0, density, 1.0],
        };
        let (ex, ez) = (i.feet[0] as i32, i.feet[2] as i32);
        let sky = Sky {
            fog_color,
            fog_world: enc(sky::setup_fog(0, far.max(i.lod_far), &w, fog_medium, &i.fx, ex, ez)),
            fog_sky: enc(sky::setup_fog(-1, far, &w, fog_medium, &i.fx, ex, ez)),
            lightmap: self.lightmap(i.gamma, i.fx.night_vision, pt),
        };

        let mut sky_list = Vec::new();
        let mut late = Vec::new();
        if i.render_distance >= 4 {
            sky_list = sky_draws(&SkyFrame {
                dimension: w.dimension,
                surface: w.is_surface(),
                sky_colored: w.is_sky_colored(),
                sky_color,
                angle,
                rain: w.rain_strength(),
                star_brightness: w.star_brightness(angle),
                moon_phase: w.moon_phase(),
                sunrise: w.sunrise_colors(angle),
                eye_above_horizon: eye[1] - w.horizon(),
            });
            // OptiFine: dome (with the sunset strip and the bottom plane), sun and moon, stars.
            use mc_render::skygeo::{SkyBlend, SkyTex};
            sky_list.retain(|d| match (d.tex, d.blend) {
                (SkyTex::Sun | SkyTex::Moon, _) => vis.sun_moon,
                (SkyTex::White, SkyBlend::Additive) => vis.stars,
                (SkyTex::White, _) => vis.sky,
                _ => true,
            });
            if i.clouds != 0 && vis.clouds && w.is_surface() {
                let c = cloud_draws(&CloudFrame {
                    mode: i.clouds as u8,
                    color: w.cloud_color(angle),
                    eye_y: i.feet[1] as f32,
                    cloud_height: w.cloud_height(),
                    ticks: (self.cloud_ticks as f32 + pt) as f64,
                    x: i.feet[0],
                    z: i.feet[2],
                });
                if eye[1] < 128.0 {
                    sky_list.extend(c);
                } else {
                    late = c;
                }
            }
        }
        let mut weather = if !(vis.rain && vis.weather) { Vec::new() } else { weather_draws(
            &WeatherFrame { strength: w.rain_strength(), fancy: i.fancy, ticks: self.renderer_ticks, pt, pos: i.pos, feet: i.feet, lightmap: &sky.lightmap },
            &Ww(world),
        ) };
        // `orientCamera` ends with `translate(0, -eyeHeight, 0)`: Java's world, sky and clouds
        // have their origin at the feet and the camera at eye height.
        let shift = Mat4::from_translation(Vec3::new(0.0, -i.eye_height as f32, 0.0));
        for d in sky_list.iter_mut().chain(late.iter_mut()).chain(weather.iter_mut()) {
            d.model = shift * d.model;
        }
        FrameOut { sky, sky_draws: sky_list, weather_draws: weather, late_draws: late }
    }
}

#[cfg(test)]
mod testes_luz {
    use super::*;

    fn sorteio(s: &mut u64) -> u64 {
        *s ^= *s << 13;
        *s ^= *s >> 7;
        *s ^= *s << 17;
        *s
    }

    fn f(s: &mut u64) -> f32 {
        (sorteio(s) % 10_000) as f32 / 10_000.0
    }

    /// Random state; returns (atmosphere, gamma, night vision, pt).
    fn estado(s: &mut u64) -> (Atmosphere, f32, Option<i32>, f32) {
        let mut a = Atmosphere::default();
        a.world.dimension = (sorteio(s) % 3) as i32 - 1;
        a.world.time = (sorteio(s) % 100_000) as i64;
        a.world.rain = f(s);
        a.world.thunder = f(s);
        a.world.lightning = (sorteio(s) % 3) as i32;
        a.flicker = f(s) * 2.0 - 1.0;
        let nv = [None, Some(0), Some(100), Some(200), Some(201), Some(500)][(sorteio(s) % 6) as usize];
        (a, f(s) * 4.0, nv, f(s))
    }

    #[test]
    fn cache_igual_ao_recalculo_em_mil_estados() {
        let mut s = 0x9E3779B97F4A7C15u64;
        for _ in 0..1500 {
            let (mut a, gama, nv, pt) = estado(&mut s);
            let esperado = sky::lightmap(&a.world, a.flicker, gama, nv, pt);
            assert_eq!(a.lightmap(gama, nv, pt), esperado, "primeira (erro de cache)");
            assert_eq!(a.lightmap(gama, nv, pt), esperado, "repetição (acerto)");
            // different pt: can only be reused if the map does not depend on it.
            let pt2 = f(&mut s);
            assert_eq!(a.lightmap(gama, nv, pt2), sky::lightmap(&a.world, a.flicker, gama, nv, pt2));
            // One field at a time: each one has to invalidate the cache.
            a.world.time += 6000;
            assert_eq!(a.lightmap(gama, nv, pt), sky::lightmap(&a.world, a.flicker, gama, nv, pt));
            a.world.rain = 1.0 - a.world.rain;
            assert_eq!(a.lightmap(gama, nv, pt), sky::lightmap(&a.world, a.flicker, gama, nv, pt));
            a.world.thunder = 1.0 - a.world.thunder;
            assert_eq!(a.lightmap(gama, nv, pt), sky::lightmap(&a.world, a.flicker, gama, nv, pt));
            a.world.lightning = 2 - a.world.lightning;
            assert_eq!(a.lightmap(gama, nv, pt), sky::lightmap(&a.world, a.flicker, gama, nv, pt));
            a.world.dimension = if a.world.dimension == 1 { 0 } else { 1 };
            assert_eq!(a.lightmap(gama, nv, pt), sky::lightmap(&a.world, a.flicker, gama, nv, pt));
            a.flicker += 0.37;
            assert_eq!(a.lightmap(gama, nv, pt), sky::lightmap(&a.world, a.flicker, gama, nv, pt));
            assert_eq!(a.lightmap(gama + 0.5, nv, pt), sky::lightmap(&a.world, a.flicker, gama + 0.5, nv, pt));
            assert_eq!(a.lightmap(gama, Some(50), pt), sky::lightmap(&a.world, a.flicker, gama, Some(50), pt));
        }
    }

    #[test]
    fn pt_so_entra_na_chave_com_visao_noturna_piscando() {
        let w = SkyWorld::default();
        assert_eq!(chave_luz(&w, 0.0, 1.0, None, 0.2), chave_luz(&w, 0.0, 1.0, None, 0.8));
        assert_eq!(chave_luz(&w, 0.0, 1.0, Some(201), 0.2), chave_luz(&w, 0.0, 1.0, Some(201), 0.8));
        assert_ne!(chave_luz(&w, 0.0, 1.0, Some(200), 0.2), chave_luz(&w, 0.0, 1.0, Some(200), 0.8));
    }
}
