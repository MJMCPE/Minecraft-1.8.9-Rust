use std::collections::HashMap;
use std::sync::Arc;

use glam::{Mat4, Vec3, Vec4};
use mc_world::mesh::{Geometry, MeshData, Vertex};
use wgpu::util::DeviceExt;
use winit::window::Window;

use crate::skygeo::{SkyBlend, SkyDraw, SkyTex, SkyVertex};
use crate::ui::{UiBatch, UiVertex, UI_H, UI_SIZE};
use crate::AtlasImage;

const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;

const SHADER: &str = r#"
struct Globals {
    view_proj: mat4x4<f32>,
    // rgb = fog color (gamma), w = 0
    fog_color: vec4<f32>,
    // x = start, y = end, z = density, w = mode (0 linear, 1 exp)
    fog: vec4<f32>,
    camera: vec4<f32>,
    // width, height, GUI scale
    screen: vec4<f32>,
    // EntityRenderer.updateLightmap: index = sky * 16 + block (rgb in gamma)
    lightmap: array<vec4<f32>, 256>,
    // Far terrain ("LOD distance" option): xy = player column.
    lod: vec4<f32>,
    // Columns drawn by the near terrain, on a 65 x 65 grid around `lod.xy` (bit z * 65 + x).
    near_mask: array<vec4<u32>, 34>,
};
@group(0) @binding(0) var<uniform> g: Globals;
@group(0) @binding(1) var tex: texture_2d<f32>;
@group(0) @binding(2) var samp: sampler;

struct VsIn {
    @location(0) pos: vec3<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) color: vec4<f32>,
    @location(3) light: vec4<f32>,
};
struct VsOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
    @location(2) wpos: vec3<f32>,
    // Damage/flash tint: rgb already times the light map and the blend alpha (`setBrightness`).
    @location(3) ov: vec4<f32>,
};

// GL_LINEAR over the 16x16 lightmap (u = block, v = sky), like the game's texture unit 1.
fn light_at(sky: f32, blk: f32) -> vec3<f32> {
    let s = clamp(sky, 0.0, 15.0);
    let b = clamp(blk, 0.0, 15.0);
    let s0 = floor(s);
    let b0 = floor(b);
    let s1 = min(s0 + 1.0, 15.0);
    let b1 = min(b0 + 1.0, 15.0);
    let fs = s - s0;
    let fb = b - b0;
    let a = mix(g.lightmap[u32(s0) * 16u + u32(b0)].rgb, g.lightmap[u32(s0) * 16u + u32(b1)].rgb, fb);
    let c = mix(g.lightmap[u32(s1) * 16u + u32(b0)].rgb, g.lightmap[u32(s1) * 16u + u32(b1)].rgb, fb);
    return mix(a, c, fs);
}

fn fog_mix(rgb: vec3<f32>, dist: f32, fog: vec4<f32>, fog_rgb: vec3<f32>) -> vec3<f32> {
    if (fog.w < 0.0) {
        return rgb;
    }
    var f = 1.0;
    if (fog.w < 0.5) {
        f = clamp((fog.y - dist) / (fog.y - fog.x), 0.0, 1.0);
    } else {
        f = clamp(exp(-fog.z * dist), 0.0, 1.0);
    }
    return mix(fog_rgb, rgb, f);
}

@vertex
fn vs_main(v: VsIn) -> VsOut {
    var o: VsOut;
    o.clip = g.view_proj * vec4<f32>(v.pos, 1.0);
    o.uv = v.uv;
    // Everything in gamma space, like fixed-function OpenGL: texture * vertex color * light map.
    o.color = vec4<f32>(v.color.rgb * light_at(v.light.x * 15.0, v.light.y * 15.0) * v.light.z, v.color.a);
    o.wpos = v.pos;
    // light.w: bit 7 = white (otherwise red); low 7 bits = blend alpha * 127.
    let w = round(v.light.w * 255.0);
    let white = w >= 128.0;
    let a = select(w, w - 128.0, white) / 127.0;
    let lm = light_at(v.light.x * 15.0, v.light.y * 15.0);
    o.ov = vec4<f32>(select(vec3<f32>(1.0, 0.0, 0.0), vec3<f32>(1.0), white) * lm * a, a);
    return o;
}

fn shade(i: VsOut) -> vec4<f32> {
    return shade_texel(i, textureSample(tex, samp, i.uv));
}

fn shade_texel(i: VsOut, t: vec4<f32>) -> vec4<f32> {
    // lerp(texture x color, tint color, a) x light: the light is already in `color` and in `ov`.
    let c = vec4<f32>(t.rgb * i.color.rgb * (1.0 - i.ov.a) + i.ov.rgb, t.a * i.color.a);
    // GL_NV_fog_distance (radial): 3D distance to the eye.
    return vec4<f32>(fog_mix(c.rgb, length(i.wpos - g.camera.xyz), g.fog, g.fog_color.rgb), c.a);
}

@fragment
fn fs_cutout(i: VsOut) -> @location(0) vec4<f32> {
    let c = shade(i);
    if (c.a < 0.1) {
        discard;
    }
    return vec4<f32>(c.rgb, 1.0);
}

// SOLID: `EntityRenderer.renderWorldPass` turns off the alpha test. Without `discard`, the depth test
// runs before shading and culls what is hidden.
@fragment
fn fs_solid_block(i: VsOut) -> @location(0) vec4<f32> {
    return vec4<f32>(shade(i).rgb, 1.0);
}

// CUTOUT: the same cutout, but `setBlurMipmap(false, false)`: only level 0 of the texture.
@fragment
fn fs_cutout_block_nomip(i: VsOut) -> @location(0) vec4<f32> {
    let c = shade_texel(i, textureSampleLevel(tex, samp, i.uv, 0.0));
    if (c.a <= 0.5) {
        discard;
    }
    return vec4<f32>(c.rgb, 1.0);
}

// CUTOUT_MIPPED: `alphaFunc(GREATER, 0.5)` do `EntityRenderer.renderWorld`.
// Entities and the hand keep the 0.1 threshold (`fs_cutout`).
@fragment
fn fs_cutout_block(i: VsOut) -> @location(0) vec4<f32> {
    let c = shade(i);
    if (c.a <= 0.5) {
        discard;
    }
    return vec4<f32>(c.rgb, 1.0);
}

// Far terrain: disappears where the near terrain draws the column (no double strip or hole at the edge).
fn near_drawn(p: vec3<f32>) -> bool {
    let c = vec2<i32>(floor(p.xz / 16.0)) - vec2<i32>(g.lod.xy) + vec2<i32>(32, 32);
    if (c.x < 0 || c.y < 0 || c.x > 64 || c.y > 64) {
        return false;
    }
    let i = u32(c.y * 65 + c.x);
    let w = g.near_mask[i / 128u][(i / 32u) % 4u];
    return ((w >> (i % 32u)) & 1u) != 0u;
}

@fragment
fn fs_far(i: VsOut) -> @location(0) vec4<f32> {
    if (near_drawn(i.wpos)) {
        discard;
    }
    return vec4<f32>(shade(i).rgb, 1.0);
}

// Far water: like the near one (`fs_translucent`), with the same cutout.
@fragment
fn fs_far_water(i: VsOut) -> @location(0) vec4<f32> {
    if (near_drawn(i.wpos)) {
        discard;
    }
    return shade(i);
}

// Particles: blend with cutout at 1/255 (`alphaFunc(GREATER, 0.003921569)`).
@fragment
fn fs_particle(i: VsOut) -> @location(0) vec4<f32> {
    let c = shade(i);
    if (c.a < 0.003921569) {
        discard;
    }
    return c;
}

@fragment
fn fs_translucent(i: VsOut) -> @location(0) vec4<f32> {
    return shade(i);
}

// Sky/cloud/rain geometry: eye-relative positions, one matrix per draw.
struct Obj {
    mvp: mat4x4<f32>,
    model: mat4x4<f32>,
    color: vec4<f32>,
    // fog parameters (w < 0 turns it off)
    fog: vec4<f32>,
    // x = alpha test (> 0.1)
    flags: vec4<f32>,
};
@group(1) @binding(0) var<uniform> obj: Obj;

struct SkyIn {
    @location(0) pos: vec3<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) color: vec4<f32>,
};
struct SkyOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
    @location(2) rel: vec3<f32>,
};

@vertex
fn vs_skygeo(v: SkyIn) -> SkyOut {
    var o: SkyOut;
    o.clip = obj.mvp * vec4<f32>(v.pos, 1.0);
    o.uv = v.uv;
    o.color = v.color * obj.color;
    o.rel = (obj.model * vec4<f32>(v.pos, 1.0)).xyz;
    return o;
}

@fragment
fn fs_skygeo(i: SkyOut) -> @location(0) vec4<f32> {
    let c = textureSample(tex, samp, i.uv) * i.color;
    if (obj.flags.x > 0.5 && c.a < 0.1) {
        discard;
    }
    return vec4<f32>(fog_mix(c.rgb, length(i.rel), obj.fog, g.fog_color.rgb), c.a);
}

struct UiIn {
    @location(0) pos: vec2<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) color: vec4<f32>,
};
struct UiOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
};

@vertex
fn vs_ui(v: UiIn) -> UiOut {
    var o: UiOut;
    let p = v.pos * g.screen.z;
    o.clip = vec4<f32>(p.x / g.screen.x * 2.0 - 1.0, 1.0 - p.y / g.screen.y * 2.0, 0.0, 1.0);
    o.uv = v.uv;
    // The GUI blends in gamma space (non-sRGB texture and target), like the original game.
    o.color = v.color;
    return o;
}

// misc/vignette stored with luminance in alpha: the output is luminance x color, for ZERO, ONE_MINUS_SRC_COLOR.
@fragment
fn fs_vignette(i: UiOut) -> @location(0) vec4<f32> {
    let l = textureSample(tex, samp, i.uv).a;
    return vec4<f32>(l * i.color.rgb, 1.0);
}

@fragment
fn fs_ui(i: UiOut) -> @location(0) vec4<f32> {
    let c = textureSample(tex, samp, i.uv) * i.color;
    if (c.a < 0.01) {
        discard;
    }
    return c;
}

@vertex
fn vs_overlay(@location(0) pos: vec2<f32>) -> @builtin(position) vec4<f32> {
    return vec4<f32>(pos, 0.0, 1.0);
}

@fragment
fn fs_overlay() -> @location(0) vec4<f32> {
    return vec4<f32>(1.0, 1.0, 1.0, 1.0);
}
"#;

pub struct Camera {
    pub eye: Vec3,
    /// Degrees, Minecraft convention (0 = +Z, grows clockwise).
    pub yaw: f32,
    /// Degrees, positive looks down.
    pub pitch: f32,
    pub fov_deg: f32,
    /// In blocks.
    pub view_distance: f32,
    /// Full view matrix (bob, damage, third person); `None` = eye + yaw/pitch.
    pub view: Option<Mat4>,
    /// The sky view: the same camera with the origin at the player's eye (without the position in the world); `None` = only the rotations
    /// do yaw/pitch.
    pub sky_view: Option<Mat4>,
}

impl Camera {
    /// The view the sky, clouds and rain are drawn in (`renderSky` uses the world modelview). Without the full
    /// view, `orientCamera`'s rotations (pitch on X and yaw + 180 on Y): unlike a `look_to` with Y
    /// up, they do not degenerate when looking straight up or down (the sky used to "jump" position at the nadir).
    pub fn sky_view(&self) -> Mat4 {
        self.sky_view.unwrap_or_else(|| Mat4::from_rotation_x(self.pitch.to_radians()) * Mat4::from_rotation_y((self.yaw + 180.0).to_radians()))
    }

    pub fn forward(&self) -> Vec3 {
        let (y, p) = (self.yaw.to_radians(), self.pitch.to_radians());
        Vec3::new(-y.sin() * p.cos(), -p.sin(), y.cos() * p.cos())
    }

    /// Right on the screen (for texts facing the camera).
    pub fn right(&self) -> Vec3 {
        let y = self.yaw.to_radians();
        Vec3::new(-y.cos(), 0.0, -y.sin())
    }
}

/// Sky and light of the moment (colors in gamma, like the game's fixed-function OpenGL).
#[derive(Clone)]
pub struct Sky {
    /// `glClearColor` and fog color (`EntityRenderer.updateFogColor`).
    pub fog_color: [f32; 3],
    /// World fog (`setupFog(0)`): start, end, density, mode (0 linear, 1 exp).
    pub fog_world: [f32; 4],
    /// Sky fog (`setupFog(-1)`).
    pub fog_sky: [f32; 4],
    /// `EntityRenderer.lightmapColors`: index = sky * 16 + block.
    pub lightmap: [[u8; 3]; 256],
}

impl Default for Sky {
    fn default() -> Self {
        Self { fog_color: [0.0; 3], fog_world: [0.0, 1.0, 0.0, 0.0], fog_sky: [0.0, 1.0, 0.0, 0.0], lightmap: [[255; 3]; 256] }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Tex {
    Blocks,
    Ui,
    Custom(u32),
}

/// Geometry assembled every frame (entities, names, selection).
pub struct DrawItem {
    pub tex: Tex,
    pub geo: Geometry,
    pub translucent: bool,
}

/// First-person hand/item (`EntityRenderer.renderHand`): geometry already in camera
/// space, drawn over the world with depth cleared and its own projection.
pub struct HandPass {
    pub proj: Mat4,
    pub models: Vec<DrawItem>,
    /// `ItemRenderer.renderOverlays` after the hand: without a depth test (`depthFunc(519)`).
    pub overlays: Vec<DrawItem>,
}

pub struct Frame<'a> {
    pub cam: &'a Camera,
    pub hand: Option<&'a HandPass>,
    pub sky: &'a Sky,
    /// Before the terrain: sky and, with the eye below 128, the clouds.
    pub sky_draws: &'a [SkyDraw],
    /// Rain and snow (after the solid, before the translucent).
    pub weather_draws: &'a [SkyDraw],
    /// After everything: clouds when the eye is at 128 or above.
    pub late_draws: &'a [SkyDraw],
    pub models: &'a [DrawItem],
    /// Entities with additive blending `blendFunc(SRC_ALPHA, ONE)` (lightning, TNT flash): no depth write.
    pub additive: &'a [DrawItem],
    /// Name labels: faint background and text without a depth test (`disableDepth`), after everything in the world.
    pub overlay: &'a [DrawItem],
    /// `models` items (the player itself in third person) whose opaque part is drawn again after
    /// `overlay`: the body covers the depthless texts behind it (holograms and names).
    pub front: std::ops::Range<usize>,
    /// Particles (`EffectRenderer`) per instance, in order: `translucent` = layer without depth write.
    pub particles: &'a crate::ParticleBatch,
    pub ui: &'a UiBatch,
    pub gui_scale: f32,
    pub crosshair: bool,
    /// 3D model inside a screen (inventory player, enchanting book).
    pub gui_models: Option<&'a GuiModels>,
    /// Sections the camera reaches (`culling`); `None` draws all that pass the frustum and range.
    pub visible: Option<&'a crate::SectionSet>,
    /// "LOD distance" option: with it, the near terrain draws the mask's columns and the far one the rest.
    pub far: Option<&'a FarFrame>,
}

/// Far terrain in the frame.
#[derive(Clone, Copy)]
pub struct FarFrame {
    /// Player column (center of the mask).
    pub center: (i32, i32),
    /// Columns the near terrain draws: bit `z * 65 + x` of the 65 x 65 grid starting at `center - 32`.
    pub mask: [u32; 136],
    /// Far terrain range, in blocks.
    pub distance: f32,
}

impl FarFrame {
    pub fn new(center: (i32, i32), distance: f32) -> Self {
        Self { center, mask: [0; 136], distance }
    }

    pub fn set(&mut self, cx: i32, cz: i32) {
        let (x, z) = (cx - self.center.0 + 32, cz - self.center.1 + 32);
        if (0..65).contains(&x) && (0..65).contains(&z) {
            let i = (z * 65 + x) as usize;
            self.mask[i / 32] |= 1 << (i % 32);
        }
    }

    pub fn contains(&self, cx: i32, cz: i32) -> bool {
        let (x, z) = (cx - self.center.0 + 32, cz - self.center.1 + 32);
        if !(0..65).contains(&x) || !(0..65).contains(&z) {
            return false;
        }
        let i = (z * 65 + x) as usize;
        self.mask[i / 32] & (1 << (i % 32)) != 0
    }
}

/// Far terrain block on the GPU.
struct FarTile {
    /// Opaque part and water (translucent).
    parts: [Option<Part>; 2],
    min: Vec3,
    max: Vec3,
}

/// 3D geometry drawn in the middle of the GUI: between the `0..at` and `at..` indices of the `UiBatch`, with its own
/// projection (`proj`), cleared depth and, if present, a `glViewport` in window pixels (x, y, w, h,
/// with y from the top).
pub struct GuiModels {
    pub at: u32,
    pub proj: Mat4,
    pub viewport: Option<[f32; 4]>,
    pub models: Vec<DrawItem>,
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Globals {
    view_proj: [[f32; 4]; 4],
    fog_color: [f32; 4],
    fog: [f32; 4],
    camera: [f32; 4],
    screen: [f32; 4],
    lightmap: [[f32; 4]; 256],
    lod: [f32; 4],
    near_mask: [[u32; 4]; 34],
}

/// Per-draw uniform of the sky (a 256-byte slot each).
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct ObjUniform {
    mvp: [[f32; 4]; 4],
    model: [[f32; 4]; 4],
    color: [f32; 4],
    fog: [f32; 4],
    flags: [f32; 4],
    _pad: [f32; 20],
}

const OBJ_SLOTS: usize = 64;

/// Bit of the custom texture id that asks for additive blending (`mc-client::mobs::ADDITIVE`).
pub const ADDITIVE: u32 = 1 << 30;

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct SkyKey {
    blend: u8,
    depth_test: bool,
    depth_write: bool,
    color_write: bool,
}

/// A layer of a section in the big buffers (`arena`).
#[derive(Clone, Copy)]
struct Part {
    v: crate::arena::Slice,
    i: crate::arena::Slice,
    /// Groups by face direction (`mc_world::faces`): the draw skips those facing away from the eye.
    faces: Option<mc_world::faces::Faces>,
}

/// Section layers: SOLID, CUTOUT_MIPPED, CUTOUT and TRANSLUCENT.
#[derive(Default)]
struct SectionGpu {
    parts: [Option<Part>; 4],
    /// Copy of the TRANSLUCENT layer to reorder the quads when the eye moves (`resortTransparency`).
    ordem: Option<Box<crate::translucent_sort::Ordenavel>>,
}

/// `DrawIndexedIndirectArgs`: count, instances, first index, base vertex, first instance.
fn draw_args(p: &Part) -> [u32; 5] {
    [p.i.len, 1, p.i.start, p.v.start, 0]
}

/// The draws of a part with only the face groups that may face `eye` (Sodium's
/// `ModelQuadFacing`); without groups or without an eye, the whole part.
fn draw_args_olho(p: &Part, olho: Option<[f32; 3]>, out: &mut Vec<[u32; 5]>) {
    match (&p.faces, olho) {
        (Some(f), Some(olho)) => f.faixas(olho, |a, n| out.push([n, 1, p.i.start + a, p.v.start, 0])),
        _ => out.push(draw_args(p)),
    }
}

/// Range of a geometry within the batch: indices from `first`, vertices added to `base`.
#[derive(Clone, Copy)]
struct FrameGeom {
    first: u32,
    base: i32,
    count: u32,
}

/// Vertices and indices of all the frame's dynamic geometries, uploaded at once.
#[derive(Default)]
struct Lote {
    verts: Vec<Vertex>,
    indices: Vec<u32>,
}

impl Lote {
    /// Appends the geometry to the batch; `None` if it is empty (as before, nothing is drawn).
    fn push(&mut self, g: &Geometry) -> Option<FrameGeom> {
        if g.is_empty() {
            return None;
        }
        let geo = FrameGeom { first: self.indices.len() as u32, base: self.verts.len() as i32, count: g.indices.len() as u32 };
        self.verts.extend_from_slice(&g.vertices);
        self.indices.extend_from_slice(&g.indices);
        Some(geo)
    }

    fn push_all(&mut self, items: &[DrawItem]) -> Vec<(Tex, bool, FrameGeom)> {
        items.iter().filter_map(|m| self.push(&m.geo).map(|g| (m.tex, m.translucent, g))).collect()
    }
}

/// Minimum size of the frame buffers.
const FRAME_BUF_MIN: u64 = 64 * 1024;

/// Buffer the frame reuses: only recreated (at double the size) when the contents do not fit.
struct FrameBuf {
    buf: wgpu::Buffer,
    cap: u64,
    usage: wgpu::BufferUsages,
}

impl FrameBuf {
    fn new(device: &wgpu::Device, usage: wgpu::BufferUsages) -> Self {
        Self { buf: Self::alloc(device, FRAME_BUF_MIN, usage), cap: FRAME_BUF_MIN, usage }
    }

    fn alloc(device: &wgpu::Device, size: u64, usage: wgpu::BufferUsages) -> wgpu::Buffer {
        device.create_buffer(&wgpu::BufferDescriptor { label: Some("quadro"), size, usage: usage | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false })
    }

    /// Writes `bytes` at the start of the buffer, growing first if it does not fit.
    fn upload(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, bytes: &[u8]) {
        let need = bytes.len() as u64;
        if need == 0 {
            return;
        }
        if need > self.cap {
            self.cap = need.max(self.cap * 2);
            self.buf = Self::alloc(device, self.cap, self.usage);
        }
        queue.write_buffer(&self.buf, 0, bytes);
    }
}

/// Range (start and size in bytes) of a region of the frame's geometry buffer.
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
struct Regiao {
    ini: u64,
    len: u64,
}

impl Regiao {
    /// The buffer slice, or `None` if the region is empty: `Buffer::slice` panics on an empty range.
    fn slice<'a>(&self, buf: &'a wgpu::Buffer) -> Option<wgpu::BufferSlice<'a>> {
        (self.len > 0).then(|| buf.slice(self.ini..self.ini + self.len))
    }
}

/// Where each dynamic geometry of the frame landed in the `GeoBuf`. It is local to `render`, never state of the
/// `Renderer`.
#[derive(Clone, Copy, Default)]
struct GeoQuadro {
    sky: Regiao,
    mesh_v: Regiao,
    mesh_i: Regiao,
    ui_v: Regiao,
    ui_i: Regiao,
    particulas: Regiao,
}

/// Each region starts aligned to 16 bytes (wgpu requires 4 for vertex, index and instance).
const GEO_ALINHA: u64 = 16;

/// Lays the regions out in sequence, each aligned; returns the ranges and the total size (a multiple of 16).
fn dispor_regioes(tamanhos: [u64; 6]) -> ([Regiao; 6], u64) {
    let alinha = |n: u64| n.div_ceil(GEO_ALINHA) * GEO_ALINHA;
    let mut fim = 0;
    let regioes = tamanhos.map(|len| {
        let r = Regiao { ini: fim, len };
        fim = alinha(fim + len);
        r
    });
    (regioes, fim)
}

/// Copies each source to its region of `dst`, only writing and in order (the `write_buffer_with` window is
/// write-combined memory: it is not read from).
fn preencher_regioes(dst: &mut [u8], regioes: &[Regiao; 6], fontes: &[&[u8]; 6]) {
    for (r, src) in regioes.iter().zip(fontes) {
        dst[r.ini as usize..(r.ini + r.len) as usize].copy_from_slice(src);
    }
}

/// A single buffer for the frame's dynamic geometry (sky, meshes, GUI, particle instances), written with
/// ONE upload per frame: each wgpu `write_buffer` creates its own staging, barriers and a GPU copy.
struct GeoBuf {
    buf: wgpu::Buffer,
    cap: u64,
    /// Reused by the path without a mapped window (`write_buffer_with` returned `None`), to avoid allocating per frame.
    reserva: Vec<u8>,
}

/// New `GeoBuf` capacity: the same if the total fits, otherwise double (or the total, if double is not enough).
fn capacidade_geo(cap: u64, total: u64) -> u64 {
    if total > cap { total.max(cap * 2) } else { cap }
}

impl GeoBuf {
    fn new(device: &wgpu::Device) -> Self {
        Self { buf: Self::alloc(device, FRAME_BUF_MIN), cap: FRAME_BUF_MIN, reserva: Vec::new() }
    }

    fn alloc(device: &wgpu::Device, size: u64) -> wgpu::Buffer {
        device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("geometria do quadro"),
            size,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        })
    }

    /// Grows (to double) if the total does not fit, writes the six sources into a single window and returns the ranges.
    /// Order: sky, mesh vertices and indices, GUI vertices and indices, particle instances.
    fn enviar(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, fontes: [&[u8]; 6]) -> GeoQuadro {
        let (regioes, total) = dispor_regioes(fontes.map(|s| s.len() as u64));
        let [sky, mesh_v, mesh_i, ui_v, ui_i, particulas] = regioes;
        let geo = GeoQuadro { sky, mesh_v, mesh_i, ui_v, ui_i, particulas };
        let Some(tam) = wgpu::BufferSize::new(total) else { return geo };
        let cap = capacidade_geo(self.cap, total);
        if cap != self.cap {
            self.cap = cap;
            self.buf = Self::alloc(device, self.cap);
        }
        match queue.write_buffer_with(&self.buf, 0, tam) {
            Some(mut janela) => preencher_regioes(&mut janela, &regioes, &fontes),
            None => {
                self.reserva.clear();
                self.reserva.resize(total as usize, 0);
                preencher_regioes(&mut self.reserva, &regioes, &fontes);
                queue.write_buffer(&self.buf, 0, &self.reserva);
            }
        }
        geo
    }
}

struct CustomTex {
    texture: wgpu::Texture,
    bind_group: wgpu::BindGroup,
    hand_bind_group: wgpu::BindGroup,
    gui_bind_group: wgpu::BindGroup,
    size: (u32, u32),
}

/// GUI atlas size (px) from the RGBA: `UI_SIZE` x `UI_H` times the HD scale factor.
fn ui_dims(rgba: &[u8]) -> (u32, u32) {
    let k = ((rgba.len() / 4) as f64 / (UI_SIZE as f64 * UI_H as f64)).sqrt().round().max(1.0) as u32;
    (UI_SIZE * k, UI_H * k)
}

fn make_texture(device: &wgpu::Device, queue: &wgpu::Queue, label: &str, w: u32, h: u32, levels: &[Vec<u8>], tex_format: wgpu::TextureFormat) -> wgpu::Texture {
    let t = device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        mip_level_count: levels.len() as u32,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: tex_format,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    for (level, data) in levels.iter().enumerate() {
        let (lw, lh) = ((w >> level).max(1), (h >> level).max(1));
        queue.write_texture(
            wgpu::TexelCopyTextureInfo { texture: &t, mip_level: level as u32, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
            data,
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(4 * lw), rows_per_image: Some(lh) },
            wgpu::Extent3d { width: lw, height: lh, depth_or_array_layers: 1 },
        );
    }
    t
}

/// Presentation since the last read ([`Renderer::tirar_info_tela`]), for F3.
#[derive(Clone, Copy, Debug, Default)]
pub struct InfoTela {
    /// Screen rate received in [`Renderer::set_taxa_tela`].
    pub hz: Option<f32>,
    pub desacoplado: bool,
    /// Images delivered to the screen (`present`).
    pub apresentados: u32,
    /// Time spent waiting for a free screen image, summed and the worst case.
    pub espera_total: std::time::Duration,
    pub espera_max: std::time::Duration,
}

impl InfoTela {
    fn contar(&mut self, espera: std::time::Duration) {
        self.apresentados += 1;
        self.espera_total += espera;
        self.espera_max = self.espera_max.max(espera);
    }
}

/// Pace of the copy to the screen in decoupled mode ([`Renderer::set_taxa_tela`]).
struct Desacoplado {
    /// When to copy the next frame to the screen.
    proximo: std::time::Instant,
    /// End of the previous frame (measures how long a frame lasts).
    ultimo: std::time::Instant,
}

pub struct Renderer {
    surface: wgpu::Surface<'static>,
    /// Off-screen target. `MINE_RS_FORA_DA_TELA` ([`Renderer::sem_tela`]): on the high-performance GPU, without
    /// presenting (benchmark on the hidden display with the real GPU). In decoupled mode the frame is also
    /// drawn here. `None` = draws on the window's surface.
    offscreen: Option<wgpu::Texture>,
    /// `MINE_RS_FORA_DA_TELA`: there is no surface, only the `offscreen`.
    sem_tela: bool,
    /// Android with VSync OFF: Android does not deliver more frames to the screen than its rate and holds the game waiting for
    /// a free swapchain image (120 FPS on a 120 Hz phone even in `Mailbox`). Here the game draws to the
    /// `offscreen` without waiting and copies the newest frame to the surface once per screen refresh.
    desacoplado: Option<Desacoplado>,
    /// The surface accepts receiving the copy (`COPY_DST`); condition of the decoupled mode.
    sup_copy_dst: bool,
    vsync: bool,
    /// Screen refresh period ([`Renderer::set_taxa_tela`]); without it the decoupled mode does not turn on.
    periodo_tela: Option<std::time::Duration>,
    info_tela: InfoTela,
    /// Wait for the screen image in the current frame (direct mode).
    espera_tela: std::time::Duration,
    /// Submits still on the GPU in off-screen mode: at most 2, like `desired_maximum_frame_latency`.
    inflight: std::collections::VecDeque<wgpu::SubmissionIndex>,
    /// Test in off-screen mode: the next frame is read back from the GPU and saved to this PNG.
    pub pedido_print: Option<std::path::PathBuf>,
    /// Time the last `render` stood waiting for the GPU (surface texture or old submit), for the profile.
    pub espera_gpu: std::time::Duration,
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: wgpu::SurfaceConfiguration,
    depth: wgpu::TextureView,
    cutout: wgpu::RenderPipeline,
    solid_blocks: wgpu::RenderPipeline,
    cutout_blocks: wgpu::RenderPipeline,
    cutout_nomip_blocks: wgpu::RenderPipeline,
    translucent_blocks: wgpu::RenderPipeline,
    translucent: wgpu::RenderPipeline,
    /// `blendFunc(1, 1)` of the glow layers (eyes, creeper charge); texture id with the `ADDITIVE` bit.
    additive: wgpu::RenderPipeline,
    particles: crate::particle_pass::ParticlePass,
    particle_nodepth: wgpu::RenderPipeline,
    label_nodepth: wgpu::RenderPipeline,
    /// `blendFunc(770, 1)` with `doPolygonOffset(-3, -3)` (TNT, lightning): `Frame.additive`.
    additive_alpha: wgpu::RenderPipeline,
    ui_pipeline: wgpu::RenderPipeline,
    ui_vignette: wgpu::RenderPipeline,
    overlay: wgpu::RenderPipeline,
    globals: wgpu::Buffer,
    hand_globals: wgpu::Buffer,
    gui_globals: wgpu::Buffer,
    bgl: wgpu::BindGroupLayout,
    nearest: wgpu::Sampler,
    nearest_clamp: wgpu::Sampler,
    mipmapped: wgpu::Sampler,
    /// Side of each block atlas tile (16 in the default game).
    atlas_tile: u32,
    /// GUI atlas scale factor (1 = 2048 px; 2 and 4 for HD packs).
    ui_scale: u32,
    /// Goes up on every GUI atlas swap (resource reload): what was written afterward has to come back.
    ui_generation: u32,
    blocks_bg: wgpu::BindGroup,
    blocks_hand_bg: wgpu::BindGroup,
    blocks_gui_bg: wgpu::BindGroup,
    blocks_tex: wgpu::Texture,
    ui_tex: wgpu::Texture,
    ui_format: wgpu::TextureFormat,
    ui_bg: wgpu::BindGroup,
    custom: HashMap<u32, CustomTex>,
    next_custom: u32,
    crosshair: wgpu::Buffer,
    shader: wgpu::ShaderModule,
    sky_layout: wgpu::PipelineLayout,
    sky_pipes: HashMap<SkyKey, wgpu::RenderPipeline>,
    sky_bgs: HashMap<SkyTex, wgpu::BindGroup>,
    repeat: wgpu::Sampler,
    obj_buf: wgpu::Buffer,
    obj_bg: wgpu::BindGroup,
    /// Dynamic geometry of the frame (entities, particles, hand, GUI): persistent buffers and the current batch.
    geo_buf: GeoBuf,
    mesh_lote: Lote,
    sky_lote: Vec<SkyVertex>,
    sections: HashMap<(i32, i32, i32), SectionGpu>,
    far_tiles: HashMap<(i32, i32), FarTile>,
    far_blocks: wgpu::RenderPipeline,
    far_water_blocks: wgpu::RenderPipeline,
    /// Vertices and indices of all sections, and the arguments of the frame's indirect draws.
    sec_vb: crate::arena::Pool,
    sec_ib: crate::arena::Pool,
    /// Scratch space for the translucent reordering, reused between frames.
    ordem_tmp: (crate::translucent_sort::Rascunho, Vec<((i32, i32, i32), f32)>),
    indirect: FrameBuf,
    /// `Features::MULTI_DRAW_INDIRECT`: a whole layer in one command; without it, one `draw_indexed` per section.
    multi_draw: bool,
    pub adapter_name: String,
    /// What F3 shows in place of `GL_VENDOR`/`GL_RENDERER`/`GL_VERSION`.
    pub adapter_info: wgpu::AdapterInfo,
    /// Goes up on every `surface.configure` (Android/GL: the game reapplies swap interval 0 after each one).
    pub configuracoes: u64,
    /// Sections with a mesh drawn in the last frame (F3's `C:`).
    pub drawn_sections: std::cell::Cell<usize>,
    present_modes: Vec<wgpu::PresentMode>,
}

fn create_depth(device: &wgpu::Device, w: u32, h: u32) -> wgpu::TextureView {
    device
        .create_texture(&wgpu::TextureDescriptor {
            label: Some("depth"),
            size: wgpu::Extent3d { width: w.max(1), height: h.max(1), depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: DEPTH,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        })
        .create_view(&Default::default())
}

fn crosshair_vertices(w: u32, h: u32) -> [[f32; 2]; 12] {
    let (sx, sy) = (2.0 / w.max(1) as f32, 2.0 / h.max(1) as f32);
    let rect = |hw: f32, hh: f32| {
        let (x, y) = (hw * sx, hh * sy);
        [[-x, -y], [x, -y], [x, y], [-x, -y], [x, y], [-x, y]]
    };
    let a = rect(9.0, 1.0);
    let b = rect(1.0, 9.0);
    [a[0], a[1], a[2], a[3], a[4], a[5], b[0], b[1], b[2], b[3], b[4], b[5]]
}

/// Frustum planes (clip z from 0 to w).
fn frustum_planes(m: &Mat4) -> [Vec4; 5] {
    let r = [m.row(0), m.row(1), m.row(2), m.row(3)];
    [r[3] + r[0], r[3] - r[0], r[3] + r[1], r[3] - r[1], r[2]]
}

/// Box inside the frustum (or touching the planes' faces).
pub fn aabb_visible(planes: &[Vec4; 5], min: Vec3, max: Vec3) -> bool {
    planes.iter().all(|p| {
        let v = Vec3::new(
            if p.x >= 0.0 { max.x } else { min.x },
            if p.y >= 0.0 { max.y } else { min.y },
            if p.z >= 0.0 { max.z } else { min.z },
        );
        p.truncate().dot(v) + p.w >= 0.0
    })
}

/// Off-screen mode target: same format and size as the surface.
fn create_offscreen(device: &wgpu::Device, config: &wgpu::SurfaceConfiguration) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some("fora_da_tela"),
        size: wgpu::Extent3d { width: config.width.max(1), height: config.height.max(1), depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: config.format,
        // COPY_SRC: the tests' capture (`pedido_print`) reads the image back from the GPU.
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &config.view_formats,
    })
}

impl Renderer {
    pub async fn new(window: Arc<Window>, atlas: &AtlasImage, ui_rgba: &[u8]) -> Result<Self, String> {
        let size = window.inner_size();
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
            // DX12: Windows (outside it the flag finds no adapter). `WGPU_BACKEND=vulkan|dx12|gl` forces one.
            backends: wgpu::Backends::from_env().unwrap_or(wgpu::Backends::VULKAN | wgpu::Backends::GL | wgpu::Backends::DX12),
            ..Default::default()
        });
        let surface = instance.create_surface(window).map_err(|e| e.to_string())?;
        let offscreen = std::env::var_os("MINE_RS_FORA_DA_TELA").is_some();
        let sem_tela = offscreen;
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                compatible_surface: if offscreen { None } else { Some(&surface) },
                force_fallback_adapter: false,
            })
            .await
            .ok_or("nenhuma GPU compatível")?;
        let info = adapter.get_info();
        let adapter_name = format!("{} ({:?})", info.name, info.backend);
        let (device, queue) = adapter
            .request_device(
                &wgpu::DeviceDescriptor {
                    label: Some("mc"),
                    required_features: adapter.features() & wgpu::Features::MULTI_DRAW_INDIRECT,
                    // Section buffers at whatever size the GPU accepts (the default is 256 MB).
                    required_limits: wgpu::Limits { max_buffer_size: adapter.limits().max_buffer_size, ..wgpu::Limits::downlevel_defaults().using_resolution(adapter.limits()) },
                    memory_hints: wgpu::MemoryHints::Performance,
                },
                None,
            )
            .await
            .map_err(|e| e.to_string())?;

        let caps = if offscreen {
            wgpu::SurfaceCapabilities {
                formats: vec![wgpu::TextureFormat::Rgba8UnormSrgb],
                present_modes: vec![wgpu::PresentMode::Immediate],
                alpha_modes: vec![wgpu::CompositeAlphaMode::Opaque],
                usages: wgpu::TextureUsages::RENDER_ATTACHMENT,
            }
        } else {
            surface.get_capabilities(&adapter)
        };
        // The game draws without gamma correction (`ui_format`, the non-sRGB view of the sRGB surface). Without views of another
        // format (GLES: the Android emulator and phones without Vulkan), the surface is already the non-sRGB one.
        let sem_vistas = !adapter.get_downlevel_capabilities().flags.contains(wgpu::DownlevelFlags::SURFACE_VIEW_FORMATS);
        let format = if sem_vistas {
            caps.formats.iter().copied().find(|f| !f.is_srgb()).unwrap_or(caps.formats[0])
        } else {
            caps.formats.iter().copied().find(|f| f.is_srgb()).unwrap_or(caps.formats[0])
        };
        let ui_format = format.remove_srgb_suffix();
        // MINE_RS_TETO_TELA=1: turns off the decoupled mode (goes back to drawing directly on the surface).
        let sup_copy_dst = cfg!(target_os = "android")
            && !offscreen
            && caps.usages.contains(wgpu::TextureUsages::COPY_DST)
            && std::env::var_os("MINE_RS_TETO_TELA").is_none();
        let config = wgpu::SurfaceConfiguration {
            usage: if sup_copy_dst { wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_DST } else { wgpu::TextureUsages::RENDER_ATTACHMENT },
            format,
            width: size.width.max(1),
            height: size.height.max(1),
            // Without vsync and without blocking when the window is covered.
            present_mode: [wgpu::PresentMode::Mailbox, wgpu::PresentMode::Immediate]
                .into_iter()
                .find(|m| caps.present_modes.contains(m))
                .unwrap_or(wgpu::PresentMode::Fifo),
            alpha_mode: caps.alpha_modes[0],
            view_formats: if ui_format != format { vec![ui_format] } else { vec![] },
            desired_maximum_frame_latency: 2,
        };
        let offscreen = if offscreen {
            Some(create_offscreen(&device, &config))
        } else {
            surface.configure(&device, &config);
            None
        };
        let depth = create_depth(&device, config.width, config.height);

        let blocks_tex = make_texture(&device, &queue, "atlas", atlas.size, atlas.size, &atlas.levels, wgpu::TextureFormat::Rgba8Unorm);
        let (ui_w, ui_h) = ui_dims(ui_rgba);
        let ui_tex = make_texture(&device, &queue, "ui", ui_w, ui_h, &[ui_rgba.to_vec()], wgpu::TextureFormat::Rgba8Unorm);

        let mipmapped = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("blocos"),
            mag_filter: wgpu::FilterMode::Nearest,
            min_filter: wgpu::FilterMode::Nearest,
            mipmap_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        // GL_REPEAT is OpenGL's default for entity textures (the guardian beam goes past 0..1).
        let nearest = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("nearest"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            ..Default::default()
        });
        // `"clamp": true` in .mcmeta (`misc/shadow`): GL_CLAMP, so the shadow does not repeat outside the block.
        let nearest_clamp = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("nearest_clamp"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            ..Default::default()
        });

        let globals_buffer = |label: &str| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: std::mem::size_of::<Globals>() as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        let globals = globals_buffer("globals");
        let hand_globals = globals_buffer("globals da mão");
        let gui_globals = globals_buffer("globals dos modelos da GUI");
        let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("world"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let bind_with = |g: &wgpu::Buffer, t: &wgpu::Texture, s: &wgpu::Sampler| {
            let view = t.create_view(&Default::default());
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: None,
                layout: &bgl,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: g.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&view) },
                    wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(s) },
                ],
            })
        };
        let bind = |t: &wgpu::Texture, s: &wgpu::Sampler| bind_with(&globals, t, s);
        let blocks_bg = bind(&blocks_tex, &mipmapped);
        let blocks_hand_bg = bind_with(&hand_globals, &blocks_tex, &nearest);
        let blocks_gui_bg = bind_with(&gui_globals, &blocks_tex, &nearest);
        let ui_bg = bind(&ui_tex, &nearest);

        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("mc"), source: wgpu::ShaderSource::Wgsl(SHADER.into()) });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("world"), bind_group_layouts: &[&bgl], push_constant_ranges: &[] });
        let vertex_layout = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<Vertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x2, 2 => Unorm8x4, 3 => Unorm8x4],
        };
        let ui_layout = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<UiVertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32x2, 2 => Unorm8x4],
        };
        let depth_state = |write: bool, compare: wgpu::CompareFunction| wgpu::DepthStencilState {
            format: DEPTH,
            depth_write_enabled: write,
            depth_compare: compare,
            stencil: Default::default(),
            bias: Default::default(),
        };
        let pipeline_cull = |target: wgpu::TextureFormat,
                             vs: &str,
                             fs: &str,
                             buffers: &[wgpu::VertexBufferLayout],
                             blend: Option<wgpu::BlendState>,
                             depth: Option<wgpu::DepthStencilState>,
                             cull_mode: Option<wgpu::Face>| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(fs),
                layout: Some(&layout),
                vertex: wgpu::VertexState { module: &shader, entry_point: Some(vs), compilation_options: Default::default(), buffers },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(fs),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState { format: target, blend, write_mask: wgpu::ColorWrites::ALL })],
                }),
                primitive: wgpu::PrimitiveState { cull_mode, ..Default::default() },
                depth_stencil: depth,
                multisample: Default::default(),
                multiview: None,
                cache: None,
            })
        };
        let pipeline_for = |target: wgpu::TextureFormat, vs: &str, fs: &str, buffers: &[wgpu::VertexBufferLayout], blend: Option<wgpu::BlendState>, depth: Option<wgpu::DepthStencilState>| {
            pipeline_cull(target, vs, fs, buffers, blend, depth, None)
        };
        // Terrain layers: `GlStateManager.enableCull` in renderWorldPass (back faces do not appear).
        let terrain = |fs: &str, buffers: &[wgpu::VertexBufferLayout], blend: Option<wgpu::BlendState>, depth: wgpu::DepthStencilState| {
            pipeline_cull(ui_format, "vs_main", fs, buffers, blend, Some(depth), Some(wgpu::Face::Back))
        };
        // The world is also drawn in gamma space (non-sRGB target), like fixed-function OpenGL.
        let pipeline = |vs: &str, fs: &str, buffers: &[wgpu::VertexBufferLayout], blend: Option<wgpu::BlendState>, depth: wgpu::DepthStencilState| {
            pipeline_for(ui_format, vs, fs, buffers, blend, Some(depth))
        };
        let always = wgpu::CompareFunction::Always;
        let cutout = pipeline("vs_main", "fs_cutout", &[vertex_layout.clone()], None, depth_state(true, wgpu::CompareFunction::LessEqual));
        let solid_blocks = terrain("fs_solid_block", &[vertex_layout.clone()], None, depth_state(true, wgpu::CompareFunction::LessEqual));
        let far_blocks = terrain("fs_far", &[vertex_layout.clone()], None, depth_state(true, wgpu::CompareFunction::LessEqual));
        let far_water_blocks = terrain("fs_far_water", &[vertex_layout.clone()], Some(wgpu::BlendState::ALPHA_BLENDING), depth_state(false, wgpu::CompareFunction::LessEqual));
        let cutout_blocks = terrain("fs_cutout_block", &[vertex_layout.clone()], None, depth_state(true, wgpu::CompareFunction::LessEqual));
        let cutout_nomip_blocks = terrain("fs_cutout_block_nomip", &[vertex_layout.clone()], None, depth_state(true, wgpu::CompareFunction::LessEqual));
        let translucent_blocks = terrain("fs_translucent", &[vertex_layout.clone()], Some(wgpu::BlendState::ALPHA_BLENDING), depth_state(false, wgpu::CompareFunction::LessEqual));
        let translucent = pipeline(
            "vs_main",
            "fs_translucent",
            &[vertex_layout.clone()],
            Some(wgpu::BlendState::ALPHA_BLENDING),
            depth_state(false, wgpu::CompareFunction::LessEqual),
        );
        let additive = pipeline(
            "vs_main",
            "fs_translucent",
            &[vertex_layout.clone()],
            Some(wgpu::BlendState {
                color: wgpu::BlendComponent { src_factor: wgpu::BlendFactor::One, dst_factor: wgpu::BlendFactor::One, operation: wgpu::BlendOperation::Add },
                alpha: wgpu::BlendComponent { src_factor: wgpu::BlendFactor::One, dst_factor: wgpu::BlendFactor::One, operation: wgpu::BlendOperation::Add },
            }),
            depth_state(false, wgpu::CompareFunction::LessEqual),
        );
        let particles = crate::particle_pass::ParticlePass::new(&device, &format!("{SHADER}{}", crate::particle_pass::WGSL), &bgl, ui_format, DEPTH);
        let particle_nodepth = pipeline(
            "vs_main",
            "fs_particle",
            &[vertex_layout.clone()],
            Some(wgpu::BlendState::ALPHA_BLENDING),
            depth_state(false, wgpu::CompareFunction::LessEqual),
        );
        // `renderLivingLabel` with `disableDepth`: the background and faint text show through the blocks.
        let label_nodepth = pipeline(
            "vs_main",
            "fs_particle",
            &[vertex_layout.clone()],
            Some(wgpu::BlendState::ALPHA_BLENDING),
            depth_state(false, wgpu::CompareFunction::Always),
        );
        // `blendFunc(770, 1)`: adds the color times the alpha; the depth offset of TNT's `doPolygonOffset(-3, -3)`.
        let additive_alpha = pipeline(
            "vs_main",
            "fs_particle",
            &[vertex_layout.clone()],
            Some(wgpu::BlendState {
                color: wgpu::BlendComponent { src_factor: wgpu::BlendFactor::SrcAlpha, dst_factor: wgpu::BlendFactor::One, operation: wgpu::BlendOperation::Add },
                alpha: wgpu::BlendComponent::OVER,
            }),
            wgpu::DepthStencilState { bias: wgpu::DepthBiasState { constant: -3, slope_scale: -3.0, clamp: 0.0 }, ..depth_state(false, wgpu::CompareFunction::LessEqual) },
        );
        let ui_pipeline = pipeline_for(ui_format, "vs_ui", "fs_ui", &[ui_layout.clone()], Some(wgpu::BlendState::ALPHA_BLENDING), None);
        // tryBlendFuncSeparate(0, 769, 1, 0): the background times 1 - source color; the target's alpha stays.
        let multiply = wgpu::BlendState {
            color: wgpu::BlendComponent { src_factor: wgpu::BlendFactor::Zero, dst_factor: wgpu::BlendFactor::OneMinusSrc, operation: wgpu::BlendOperation::Add },
            alpha: wgpu::BlendComponent { src_factor: wgpu::BlendFactor::Zero, dst_factor: wgpu::BlendFactor::One, operation: wgpu::BlendOperation::Add },
        };
        let ui_vignette = pipeline_for(ui_format, "vs_ui", "fs_vignette", &[ui_layout], Some(multiply), None);

        // Crosshair that inverts the background color.
        let invert = wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::OneMinusDst,
            dst_factor: wgpu::BlendFactor::OneMinusSrc,
            operation: wgpu::BlendOperation::Add,
        };
        let overlay = pipeline(
            "vs_overlay",
            "fs_overlay",
            &[wgpu::VertexBufferLayout { array_stride: 8, step_mode: wgpu::VertexStepMode::Vertex, attributes: &wgpu::vertex_attr_array![0 => Float32x2] }],
            Some(wgpu::BlendState { color: invert, alpha: wgpu::BlendComponent::OVER }),
            depth_state(false, always),
        );
        let crosshair = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("mira"),
            contents: bytemuck::cast_slice(&crosshair_vertices(config.width, config.height)),
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        });

        let repeat = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("repeat"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            ..Default::default()
        });
        let obj_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("obj"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: true, min_binding_size: wgpu::BufferSize::new(std::mem::size_of::<ObjUniform>() as u64) },
                count: None,
            }],
        });
        let obj_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("obj"),
            size: (OBJ_SLOTS * std::mem::size_of::<ObjUniform>()) as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let obj_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("obj"),
            layout: &obj_bgl,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding { buffer: &obj_buf, offset: 0, size: wgpu::BufferSize::new(std::mem::size_of::<ObjUniform>() as u64) }),
            }],
        });
        let sky_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("sky"), bind_group_layouts: &[&bgl, &obj_bgl], push_constant_ranges: &[] });
        // 1x1 white texture for what has no texture.
        let white = make_texture(&device, &queue, "branco", 1, 1, &[vec![255, 255, 255, 255]], wgpu::TextureFormat::Rgba8Unorm);
        let mut sky_bgs = HashMap::new();
        sky_bgs.insert(SkyTex::White, bind(&white, &repeat));

        let sec_vb = crate::arena::Pool::new(&device, "secoes_v", std::mem::size_of::<Vertex>() as u64, wgpu::BufferUsages::VERTEX, 1 << 20, device.limits().max_buffer_size);
        let sec_ib = crate::arena::Pool::new(&device, "secoes_i", 4, wgpu::BufferUsages::INDEX, 3 << 19, device.limits().max_buffer_size);
        let indirect = FrameBuf::new(&device, wgpu::BufferUsages::INDIRECT);
        let multi_draw = device.features().contains(wgpu::Features::MULTI_DRAW_INDIRECT);
        Ok(Self {
            shader,
            sky_layout,
            sky_pipes: HashMap::new(),
            sky_bgs,
            repeat,
            obj_buf,
            obj_bg,
            geo_buf: GeoBuf::new(&device),
            mesh_lote: Lote::default(),
            sky_lote: Vec::new(),
            surface,
            offscreen,
            sem_tela,
            desacoplado: None,
            sup_copy_dst,
            vsync: false,
            periodo_tela: None,
            info_tela: InfoTela::default(),
            espera_tela: std::time::Duration::ZERO,
            inflight: std::collections::VecDeque::new(),
            espera_gpu: std::time::Duration::ZERO,
            pedido_print: None,
            device,
            queue,
            config,
            depth,
            cutout,
            solid_blocks,
            cutout_blocks,
            cutout_nomip_blocks,
            translucent_blocks,
            translucent,
            additive,
            particles,
            particle_nodepth,
            label_nodepth,
            additive_alpha,
            ui_pipeline,
            ui_vignette,
            overlay,
            globals,
            hand_globals,
            gui_globals,
            bgl,
            nearest,
            nearest_clamp,
            mipmapped,
            atlas_tile: atlas.tile,
            ui_scale: (ui_w / UI_SIZE).max(1),
            ui_generation: 0,
            blocks_bg,
            blocks_hand_bg,
            blocks_gui_bg,
            blocks_tex,
            ui_tex,
            ui_format,
            ui_bg,
            custom: HashMap::new(),
            next_custom: 1,
            crosshair,
            sections: HashMap::new(),
            ordem_tmp: Default::default(),
            far_tiles: HashMap::new(),
            far_blocks,
            far_water_blocks,
            sec_vb,
            sec_ib,
            indirect,
            multi_draw,
            adapter_name,
            adapter_info: info.clone(),
            configuracoes: 1,
            drawn_sections: std::cell::Cell::new(0),
            present_modes: caps.present_modes.clone(),
        })
    }

    pub fn size(&self) -> (u32, u32) {
        (self.config.width, self.config.height)
    }

    /// Presentation mode in use (F3 shows it: on Android it says whether VSync OFF became `Mailbox` or fell back to `Fifo`).
    pub fn present_mode(&self) -> wgpu::PresentMode {
        self.config.present_mode
    }

    /// Decoupled mode is on (F3 shows it next to the presentation mode).
    pub fn desacoplado(&self) -> bool {
        self.desacoplado.is_some()
    }

    /// Reads and zeroes the presentation numbers (F3 reads once per second).
    pub fn tirar_info_tela(&mut self) -> InfoTela {
        let hz = self.periodo_tela.map(|p| 1.0 / p.as_secs_f32());
        let i = std::mem::take(&mut self.info_tela);
        InfoTela { hz, desacoplado: self.desacoplado.is_some(), ..i }
    }

    /// Screen refresh rate in Hz (Android: the highest the device offers). `None` or outside 20..=1000
    /// turns off the decoupled mode.
    pub fn set_taxa_tela(&mut self, hz: Option<f32>) {
        let p = hz.filter(|h| h.is_finite() && (20.0..=1000.0).contains(h)).map(|h| std::time::Duration::from_secs_f64(1.0 / h as f64));
        if p != self.periodo_tela {
            self.periodo_tela = p;
            self.ajustar_desacoplado();
        }
    }

    /// Turns on decoupled mode with VSync OFF when the surface accepts the copy and the screen rate is known.
    fn ajustar_desacoplado(&mut self) {
        let on = !self.vsync && self.sup_copy_dst && self.periodo_tela.is_some() && !self.sem_tela;
        if on == self.desacoplado.is_some() {
            return;
        }
        if on {
            self.offscreen = Some(create_offscreen(&self.device, &self.config));
            let agora = std::time::Instant::now();
            self.desacoplado = Some(Desacoplado { proximo: agora, ultimo: agora });
        } else {
            self.offscreen = None;
            self.desacoplado = None;
        }
        // One more image in the swapchain: an early copy does not wait for the screen to release another.
        self.config.desired_maximum_frame_latency = if on { 3 } else { 2 };
        self.configuracoes += 1;
        self.surface.configure(&self.device, &self.config);
    }

    /// Decoupled mode: copies the `offscreen` (the frame that was just submitted) to the surface and presents,
    /// at most once per screen refresh. The frames between one copy and the next do not show, but the image
    /// shown is always the newest.
    fn apresentar_copia(&mut self) {
        let Some(periodo) = self.periodo_tela else { return };
        let Some(d) = &mut self.desacoplado else { return };
        let agora = std::time::Instant::now();
        let quadro = agora.saturating_duration_since(d.ultimo);
        d.ultimo = agora;
        // Copies at the frame closest to the scheduled time (the next one would already pass it).
        if agora + quadro / 2 < d.proximo {
            return;
        }
        let Some(tex) = &self.offscreen else { return };
        let fr = match self.surface.get_current_texture() {
            Ok(fr) => fr,
            Err(wgpu::SurfaceError::Lost | wgpu::SurfaceError::Outdated) => {
                self.configuracoes += 1;
                self.surface.configure(&self.device, &self.config);
                return;
            }
            Err(_) => return,
        };
        let esperou = agora.elapsed();
        self.espera_gpu += esperou;
        self.info_tela.contar(esperou);
        let s = fr.texture.size();
        let (w, h) = (s.width.min(tex.width()), s.height.min(tex.height()));
        let mut enc = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("copia_tela") });
        enc.copy_texture_to_texture(tex.as_image_copy(), fr.texture.as_image_copy(), wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 });
        self.queue.submit([enc.finish()]);
        fr.present();
        let depois = std::time::Instant::now();
        // A bit faster than the screen (never leaves a refresh without a new frame); if the image took a while to leave, the
        // screen had not released yet: restarts the count from now.
        let passo = periodo.mul_f64(0.995);
        if let Some(d) = &mut self.desacoplado {
            let p = d.proximo + passo;
            d.proximo = if esperou > std::time::Duration::from_millis(2) || p < depois { depois + passo } else { p };
        }
    }

    /// Turns vsync on/off (`Display.setVSyncEnabled`): Fifo with, Mailbox/Immediate without.
    pub fn set_vsync(&mut self, on: bool) {
        self.vsync = on;
        self.ajustar_desacoplado();
        let mode = if on {
            wgpu::PresentMode::Fifo
        } else {
            [wgpu::PresentMode::Mailbox, wgpu::PresentMode::Immediate]
                .into_iter()
                .find(|m| self.present_modes.contains(m))
                .unwrap_or(wgpu::PresentMode::Fifo)
        };
        if self.config.present_mode != mode && !self.sem_tela {
            self.config.present_mode = mode;
            { self.configuracoes += 1; self.surface.configure(&self.device, &self.config) };
        }
    }

    pub fn resize(&mut self, w: u32, h: u32) {
        if w == 0 || h == 0 {
            return;
        }
        self.config.width = w;
        self.config.height = h;
        if let Some(t) = &mut self.offscreen {
            *t = create_offscreen(&self.device, &self.config);
        }
        if !self.sem_tela {
            self.configuracoes += 1;
            self.surface.configure(&self.device, &self.config);
        }
        self.depth = create_depth(&self.device, w, h);
        self.queue.write_buffer(&self.crosshair, 0, bytemuck::cast_slice(&crosshair_vertices(w, h)));
    }

    /// Rewrites a block atlas tile (all mipmaps), like `TextureUtil.uploadTextureMipmap`
    /// of the animated textures.
    pub fn write_atlas_tile(&mut self, tile: u16, levels: &[Vec<u8>]) {
        for (level, rgba) in levels.iter().enumerate() {
            let (x, y, size) = crate::anim::tile_rect(tile, level as u32, self.atlas_tile);
            self.queue.write_texture(
                wgpu::TexelCopyTextureInfo { texture: &self.blocks_tex, mip_level: level as u32, origin: wgpu::Origin3d { x, y, z: 0 }, aspect: wgpu::TextureAspect::All },
                rgba,
                wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(4 * size), rows_per_image: Some(size) },
                wgpu::Extent3d { width: size, height: size, depth_or_array_layers: 1 },
            );
        }
    }

    /// Writes an RGBA rectangle to the GUI atlas (icons, font pages). Logical coordinates
    /// (the `UI_SIZE` grid); with an HD atlas the image is upscaled by the scale factor.
    pub fn write_ui(&mut self, x: u32, y: u32, w: u32, h: u32, rgba: &[u8]) {
        let k = self.ui_scale;
        let scaled;
        let (rgba, w, h) = if k > 1 {
            let (nw, nh) = (w * k, h * k);
            let mut out = Vec::with_capacity((nw * nh * 4) as usize);
            for py in 0..nh {
                for px in 0..nw {
                    let o = (((py / k) * w + px / k) * 4) as usize;
                    out.extend_from_slice(&rgba[o..o + 4]);
                }
            }
            scaled = out;
            (scaled.as_slice(), nw, nh)
        } else {
            (rgba, w, h)
        };
        self.queue.write_texture(
            wgpu::TexelCopyTextureInfo { texture: &self.ui_tex, mip_level: 0, origin: wgpu::Origin3d { x: x * k, y: y * k, z: 0 }, aspect: wgpu::TextureAspect::All },
            rgba,
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(4 * w), rows_per_image: Some(h) },
            wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        );
    }

    /// GUI atlas factor (physical px per logical px).
    pub fn ui_scale(&self) -> u32 {
        self.ui_scale
    }

    pub fn ui_generation(&self) -> u32 {
        self.ui_generation
    }

    /// Writes RGBA to the GUI atlas in physical px (without upscaling): `x, y` are logical, `w, h` physical.
    pub fn write_ui_physical(&mut self, x: u32, y: u32, w: u32, h: u32, rgba: &[u8]) {
        let k = self.ui_scale;
        self.queue.write_texture(
            wgpu::TexelCopyTextureInfo { texture: &self.ui_tex, mip_level: 0, origin: wgpu::Origin3d { x: x * k, y: y * k, z: 0 }, aspect: wgpu::TextureAspect::All },
            rgba,
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(4 * w), rows_per_image: Some(h) },
            wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        );
    }

    /// Swaps the block and GUI atlases (resource reload): rebuilds textures and bind groups.
    pub fn replace_atlases(&mut self, atlas: &AtlasImage, ui_rgba: &[u8]) {
        let (ui_w, ui_h) = ui_dims(ui_rgba);
        self.blocks_tex = make_texture(&self.device, &self.queue, "atlas", atlas.size, atlas.size, &atlas.levels, wgpu::TextureFormat::Rgba8Unorm);
        self.ui_tex = make_texture(&self.device, &self.queue, "ui", ui_w, ui_h, &[ui_rgba.to_vec()], wgpu::TextureFormat::Rgba8Unorm);
        self.atlas_tile = atlas.tile;
        self.ui_scale = (ui_w / UI_SIZE).max(1);
        self.ui_generation += 1;
        let bind = |g: &wgpu::Buffer, t: &wgpu::Texture, s: &wgpu::Sampler| {
            let view = t.create_view(&Default::default());
            self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: None,
                layout: &self.bgl,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: g.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&view) },
                    wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(s) },
                ],
            })
        };
        self.blocks_bg = bind(&self.globals, &self.blocks_tex, &self.mipmapped);
        self.blocks_hand_bg = bind(&self.hand_globals, &self.blocks_tex, &self.nearest);
        self.blocks_gui_bg = bind(&self.gui_globals, &self.blocks_tex, &self.nearest);
        self.ui_bg = bind(&self.globals, &self.ui_tex, &self.nearest);
    }

    /// Size of a custom texture.
    pub fn custom_size(&self, id: u32) -> Option<(u32, u32)> {
        self.custom.get(&id).map(|t| t.size)
    }

    /// Rewrites a whole custom texture (same size as at creation).
    pub fn update_texture(&mut self, id: u32, rgba: &[u8]) {
        let Some(t) = self.custom.get(&id) else { return };
        let (w, h) = t.size;
        if rgba.len() != (w * h * 4) as usize {
            return;
        }
        self.queue.write_texture(
            wgpu::TexelCopyTextureInfo { texture: &t.texture, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
            rgba,
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(4 * w), rows_per_image: Some(h) },
            wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        );
    }

    /// Custom texture (skins, entities). Returns the id to use in `Tex::Custom`.
    pub fn create_texture(&mut self, w: u32, h: u32, rgba: &[u8]) -> u32 {
        self.create_texture_clamp(w, h, rgba, false)
    }

    /// Like `create_texture`; `clamp` = `"clamp": true` from the .mcmeta (the sampling does not repeat the edges).
    pub fn create_texture_clamp(&mut self, w: u32, h: u32, rgba: &[u8], clamp: bool) -> u32 {
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("custom"),
            size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        self.queue.write_texture(
            wgpu::TexelCopyTextureInfo { texture: &texture, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
            rgba,
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(4 * w), rows_per_image: Some(h) },
            wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        );
        let view = texture.create_view(&Default::default());
        let sampler = if clamp { &self.nearest_clamp } else { &self.nearest };
        let bind = |g: &wgpu::Buffer| {
            self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: None,
                layout: &self.bgl,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: g.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&view) },
                    wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(sampler) },
                ],
            })
        };
        let (bind_group, hand_bind_group, gui_bind_group) = (bind(&self.globals), bind(&self.hand_globals), bind(&self.gui_globals));
        let id = self.next_custom;
        self.next_custom += 1;
        self.custom.insert(id, CustomTex { texture, bind_group, hand_bind_group, gui_bind_group, size: (w, h) });
        id
    }

    pub fn texture_size(&self, id: u32) -> Option<(u32, u32)> {
        self.custom.get(&id).map(|t| t.size)
    }

    pub fn remove_texture(&mut self, id: u32) {
        if let Some(t) = self.custom.remove(&id) {
            t.texture.destroy();
        }
    }

    /// Projection x camera view.
    fn view_proj(&self, cam: &Camera) -> Mat4 {
        self.view_proj_to(cam, cam.view_distance)
    }

    fn view_proj_to(&self, cam: &Camera, distance: f32) -> Mat4 {
        let aspect = self.config.width as f32 / self.config.height as f32;
        // farPlaneDistance * sqrt(2), like the EntityRenderer.
        let far = distance * std::f32::consts::SQRT_2;
        let proj = Mat4::perspective_rh(cam.fov_deg.to_radians(), aspect, 0.05, far);
        let view = cam.view.unwrap_or_else(|| Mat4::look_to_rh(cam.eye, cam.forward(), Vec3::Y));
        proj * view
    }

    /// Camera frustum planes (those of `render`), for the client's `culling`.
    pub fn cam_planes(&self, cam: &Camera) -> [Vec4; 5] {
        frustum_planes(&self.view_proj(cam))
    }

    /// Draws a geometry from the frame's batch; `base` carries the indices to its vertices.
    fn draw_mesh<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>, g: &FrameGeom, geo: &GeoQuadro) {
        let (Some(v), Some(i)) = (geo.mesh_v.slice(&self.geo_buf.buf), geo.mesh_i.slice(&self.geo_buf.buf)) else {
            // Geometry with a count but no data in the batch: mismatch between the ranges and `g.count`.
            debug_assert!(g.count == 0, "geometria do lote sem região de malha");
            return;
        };
        pass.set_vertex_buffer(0, v);
        pass.set_index_buffer(i, wgpu::IndexFormat::Uint32);
        pass.draw_indexed(g.first..g.first + g.count, g.base, 0..1);
    }

    pub fn upload(&mut self, key: (i32, i32, i32), mesh: MeshData) {
        self.remove(key);
        let mut s = SectionGpu::default();
        for (n, g) in [&mesh.opaque, &mesh.cutout_mipped, &mesh.cutout, &mesh.translucent].into_iter().enumerate() {
            if !g.is_empty() {
                s.parts[n] = self.put_part(g);
                if let (Some(p), Some(f)) = (s.parts[n].as_mut(), mesh.faces.get(n).copied().flatten()) {
                    p.faces = Some(f);
                }
            }
        }
        if s.parts[3].is_some() {
            s.ordem = crate::translucent_sort::Ordenavel::new(&mesh.translucent).map(Box::new);
        }
        if s.parts.iter().any(Option::is_some) {
            self.sections.insert(key, s);
        }
    }

    fn put_part(&mut self, g: &Geometry) -> Option<Part> {
        let v = self.sec_vb.put(&self.device, &self.queue, bytemuck::cast_slice(&g.vertices))?;
        match self.sec_ib.put(&self.device, &self.queue, bytemuck::cast_slice(&g.indices)) {
            Some(i) => Some(Part { v, i, faces: None }),
            None => {
                self.sec_vb.release(v);
                None
            }
        }
    }

    fn free_section(&mut self, s: SectionGpu) {
        for p in s.parts.into_iter().flatten() {
            self.sec_vb.release(p.v);
            self.sec_ib.release(p.i);
        }
    }

    /// Reorders back to front the translucent quads of the nearest sections whose last-order eye
    /// is more than a block away (`RenderGlobal.setupTerrain` + `resortTransparency`), writing the indices into the
    /// same piece of the buffer.
    fn reordenar_translucidos(&mut self, eye: Vec3) {
        use crate::translucent_sort::RESORT_POR_QUADRO;
        let (mut r, mut velhas) = std::mem::take(&mut self.ordem_tmp);
        velhas.clear();
        let centro = |k: &(i32, i32, i32)| Vec3::new(k.0 as f32 * 16.0 + 8.0, k.1 as f32 * 16.0 + 8.0, k.2 as f32 * 16.0 + 8.0);
        velhas.extend(
            self.sections
                .iter()
                .filter(|(_, s)| s.ordem.as_ref().is_some_and(|o| o.velha(eye)))
                .map(|(k, _)| (*k, centro(k).distance_squared(eye))),
        );
        if velhas.len() > RESORT_POR_QUADRO {
            velhas.select_nth_unstable_by(RESORT_POR_QUADRO, |a, b| a.1.total_cmp(&b.1));
            velhas.truncate(RESORT_POR_QUADRO);
        }
        for (k, _) in &velhas {
            let Some(s) = self.sections.get_mut(k) else { continue };
            let (Some(o), Some(p)) = (s.ordem.as_mut(), s.parts[3].as_ref()) else { continue };
            let out = o.ordenar(eye, &mut r);
            debug_assert_eq!(out.len() as u32, p.i.len);
            self.queue.write_buffer(&self.sec_ib.buf, p.i.start as u64 * 4, bytemuck::cast_slice(out));
        }
        self.ordem_tmp = (r, velhas);
    }

    pub fn remove(&mut self, key: (i32, i32, i32)) {
        if let Some(s) = self.sections.remove(&key) {
            self.free_section(s);
        }
    }

    pub fn remove_column(&mut self, cx: i32, cz: i32) {
        let keys: Vec<_> = self.sections.keys().filter(|k| (k.0, k.2) == (cx, cz)).copied().collect();
        for k in keys {
            self.remove(k);
        }
    }

    pub fn clear(&mut self) {
        let keys: Vec<_> = self.sections.keys().copied().collect();
        for k in keys {
            self.remove(k);
        }
    }

    pub fn section_count(&self) -> usize {
        self.sections.len()
    }

    /// Far terrain of block `key` (replaces the previous one; empty geometry only removes).
    /// Far terrain of block `key`: opaque part and water (replaces the previous one; all empty only removes).
    pub fn upload_far(&mut self, key: (i32, i32), opaque: &Geometry, water: &Geometry) {
        self.remove_far(key);
        if opaque.is_empty() && water.is_empty() {
            return;
        }
        let (mut min, mut max) = (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN));
        for v in opaque.vertices.iter().chain(&water.vertices) {
            let p = Vec3::from(v.pos);
            min = min.min(p);
            max = max.max(p);
        }
        let parts = [opaque, water].map(|g| if g.is_empty() { None } else { self.put_part(g) });
        if parts.iter().any(Option::is_some) {
            self.far_tiles.insert(key, FarTile { parts, min, max });
        }
    }

    pub fn remove_far(&mut self, key: (i32, i32)) {
        if let Some(t) = self.far_tiles.remove(&key) {
            for p in t.parts.into_iter().flatten() {
                self.sec_vb.release(p.v);
                self.sec_ib.release(p.i);
            }
        }
    }

    pub fn clear_far(&mut self) {
        let keys: Vec<_> = self.far_tiles.keys().copied().collect();
        for k in keys {
            self.remove_far(k);
        }
    }

    pub fn far_count(&self) -> usize {
        self.far_tiles.len()
    }

    /// Far terrain quadrilaterals on the GPU (opaque + water), for the `[stats]`.
    pub fn far_quads(&self) -> usize {
        self.far_tiles.values().flat_map(|t| t.parts.iter().flatten()).map(|p| p.i.len as usize / 6).sum()
    }

    fn gui_bind_group(&self, t: Tex) -> Option<&wgpu::BindGroup> {
        match t {
            Tex::Blocks => Some(&self.blocks_gui_bg),
            Tex::Ui => None,
            Tex::Custom(id) => self.custom.get(&id).map(|c| &c.gui_bind_group),
        }
    }

    fn hand_bind_group(&self, t: Tex) -> Option<&wgpu::BindGroup> {
        match t {
            Tex::Blocks => Some(&self.blocks_hand_bg),
            Tex::Ui => None,
            Tex::Custom(id) => self.custom.get(&id).map(|c| &c.hand_bind_group),
        }
    }

    /// Sky texture (sun, moon, clouds, End sky, rain and snow), with repeat and no filter.
    pub fn set_sky_texture(&mut self, tex: SkyTex, w: u32, h: u32, rgba: &[u8]) {
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("ceu"),
            size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        self.queue.write_texture(
            wgpu::TexelCopyTextureInfo { texture: &texture, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
            rgba,
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(4 * w), rows_per_image: Some(h) },
            wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        );
        let view = texture.create_view(&Default::default());
        let bg = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &self.bgl,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: self.globals.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&view) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&self.repeat) },
            ],
        });
        self.sky_bgs.insert(tex, bg);
    }

    fn sky_pipeline(&mut self, k: SkyKey) {
        if self.sky_pipes.contains_key(&k) {
            return;
        }
        let blend = match k.blend {
            0 => None,
            1 => Some(wgpu::BlendState {
                color: wgpu::BlendComponent { src_factor: wgpu::BlendFactor::SrcAlpha, dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha, operation: wgpu::BlendOperation::Add },
                alpha: wgpu::BlendComponent { src_factor: wgpu::BlendFactor::One, dst_factor: wgpu::BlendFactor::Zero, operation: wgpu::BlendOperation::Add },
            }),
            _ => Some(wgpu::BlendState {
                color: wgpu::BlendComponent { src_factor: wgpu::BlendFactor::SrcAlpha, dst_factor: wgpu::BlendFactor::One, operation: wgpu::BlendOperation::Add },
                alpha: wgpu::BlendComponent { src_factor: wgpu::BlendFactor::One, dst_factor: wgpu::BlendFactor::Zero, operation: wgpu::BlendOperation::Add },
            }),
        };
        let layout = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<SkyVertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x2, 2 => Float32x4],
        };
        let p = self.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("ceu"),
            layout: Some(&self.sky_layout),
            vertex: wgpu::VertexState { module: &self.shader, entry_point: Some("vs_skygeo"), compilation_options: Default::default(), buffers: &[layout] },
            fragment: Some(wgpu::FragmentState {
                module: &self.shader,
                entry_point: Some("fs_skygeo"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: self.ui_format,
                    blend,
                    write_mask: if k.color_write { wgpu::ColorWrites::ALL } else { wgpu::ColorWrites::empty() },
                })],
            }),
            primitive: wgpu::PrimitiveState { cull_mode: None, ..Default::default() },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH,
                depth_write_enabled: k.depth_write,
                depth_compare: if k.depth_test { wgpu::CompareFunction::LessEqual } else { wgpu::CompareFunction::Always },
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: Default::default(),
            multiview: None,
            cache: None,
        });
        self.sky_pipes.insert(k, p);
    }

    fn bind_group(&self, t: Tex) -> Option<&wgpu::BindGroup> {
        match t {
            Tex::Blocks => Some(&self.blocks_bg),
            Tex::Ui => Some(&self.ui_bg),
            Tex::Custom(id) => self.custom.get(&id).map(|c| &c.bind_group),
        }
    }

    /// Draws a frame. Only returns an error when it cannot continue.
    pub fn render(&mut self, f: &Frame) -> Result<(), String> {
        let cam = f.cam;
        self.reordenar_translucidos(cam.eye);
        let aspect = self.config.width as f32 / self.config.height as f32;
        let vp = match f.far {
            Some(ff) => self.view_proj_to(cam, cam.view_distance.max(ff.distance + 64.0)),
            None => self.view_proj(cam),
        };
        let sky = f.sky;
        let mut lightmap = [[0f32; 4]; 256];
        for (o, c) in lightmap.iter_mut().zip(sky.lightmap.iter()) {
            *o = [c[0] as f32 / 255.0, c[1] as f32 / 255.0, c[2] as f32 / 255.0, 1.0];
        }
        let g = Globals {
            view_proj: vp.to_cols_array_2d(),
            fog_color: [sky.fog_color[0], sky.fog_color[1], sky.fog_color[2], 1.0],
            fog: sky.fog_world,
            camera: [cam.eye.x, cam.eye.y, cam.eye.z, 0.0],
            screen: [self.config.width as f32, self.config.height as f32, f.gui_scale, 0.0],
            lightmap,
            lod: f.far.map_or([0.0; 4], |ff| [ff.center.0 as f32, ff.center.1 as f32, 1.0, 0.0]),
            near_mask: f.far.map_or([[0; 4]; 34], |ff| bytemuck::cast(ff.mask)),
        };
        self.queue.write_buffer(&self.globals, 0, bytemuck::bytes_of(&g));
        if let Some(h) = f.hand {
            // Without fog and with the camera at the origin: the geometry already comes in camera space.
            let hg = Globals {
                view_proj: h.proj.to_cols_array_2d(),
                fog: [1.0e6, 2.0e6, 0.0, 0.0],
                camera: [0.0; 4],
                ..g
            };
            self.queue.write_buffer(&self.hand_globals, 0, bytemuck::bytes_of(&hg));
        }
        if let Some(gm) = f.gui_models {
            // Like the hand: without fog, the geometry already comes in screen space.
            let gg = Globals { view_proj: gm.proj.to_cols_array_2d(), fog: [1.0e6, 2.0e6, 0.0, 0.0], camera: [0.0; 4], ..g };
            self.queue.write_buffer(&self.gui_globals, 0, bytemuck::bytes_of(&gg));
        }

        // Sky draws: one uniform slot and one vertex buffer per draw.
        let rot_view = cam.sky_view();
        let all: Vec<(u8, &SkyDraw)> = f
            .sky_draws
            .iter()
            .map(|d| (0u8, d))
            .chain(f.weather_draws.iter().map(|d| (1u8, d)))
            .chain(f.late_draws.iter().map(|d| (2u8, d)))
            .filter(|(_, d)| !d.verts.is_empty())
            .take(OBJ_SLOTS)
            .collect();
        let mut objs: Vec<ObjUniform> = Vec::with_capacity(all.len());
        for (_, d) in &all {
            let p = Mat4::perspective_rh(cam.fov_deg.to_radians(), aspect, 0.05, cam.view_distance * d.far_mul);
            let fog = if !d.fog {
                [0.0, 1.0, 0.0, -1.0]
            } else if d.far_mul == 2.0 {
                sky.fog_sky
            } else {
                sky.fog_world
            };
            objs.push(ObjUniform {
                mvp: (p * rot_view * d.model).to_cols_array_2d(),
                model: d.model.to_cols_array_2d(),
                color: [1.0; 4],
                fog,
                flags: [d.alpha_test as u32 as f32, 0.0, 0.0, 0.0],
                _pad: [0.0; 20],
            });
        }
        if !objs.is_empty() {
            self.queue.write_buffer(&self.obj_buf, 0, bytemuck::cast_slice(&objs));
        }
        let keys: Vec<SkyKey> = all
            .iter()
            .map(|(_, d)| SkyKey {
                blend: match d.blend {
                    SkyBlend::Opaque => 0,
                    SkyBlend::Alpha => 1,
                    SkyBlend::Additive => 2,
                },
                depth_test: d.depth_test,
                depth_write: d.depth_write,
                color_write: d.color_write,
            })
            .collect();
        for k in &keys {
            self.sky_pipeline(*k);
        }
        // Sky vertices in a single batch; each draw keeps its first vertex.
        self.sky_lote.clear();
        let sky_first: Vec<u32> = all
            .iter()
            .map(|(_, d)| {
                let first = self.sky_lote.len() as u32;
                self.sky_lote.extend_from_slice(&d.verts);
                first
            })
            .collect();

        let espera = std::time::Instant::now();
        let frame = match &self.offscreen {
            Some(_) => None,
            None => match self.surface.get_current_texture() {
                Ok(fr) => Some(fr),
                Err(wgpu::SurfaceError::Lost | wgpu::SurfaceError::Outdated) => {
                    { self.configuracoes += 1; self.surface.configure(&self.device, &self.config) };
                    return Ok(());
                }
                Err(wgpu::SurfaceError::Timeout) => return Ok(()),
                Err(e) => return Err(e.to_string()),
            },
        };
        self.espera_gpu = espera.elapsed();
        self.espera_tela = self.espera_gpu;
        let view = wgpu::TextureViewDescriptor { format: Some(self.ui_format), ..Default::default() };
        let target = match (&frame, &self.offscreen) {
            (Some(fr), _) => fr.texture.create_view(&view),
            (None, Some(t)) => t.create_view(&view),
            (None, None) => return Ok(()),
        };

        let planes = frustum_planes(&vp);
        let max_d2 = (cam.view_distance + 24.0).powi(2);
        let center = |k: &(i32, i32, i32)| Vec3::new(k.0 as f32 * 16.0 + 8.0, k.1 as f32 * 16.0 + 8.0, k.2 as f32 * 16.0 + 8.0);
        let mut visible: Vec<(&(i32, i32, i32), &SectionGpu)> = self
            .sections
            .iter()
            .filter(|(k, _)| {
                let c = center(k);
                let d = c - cam.eye;
                let near = match f.far {
                    Some(ff) => ff.contains(k.0, k.2),
                    None => d.x * d.x + d.z * d.z <= max_d2,
                };
                near && f.visible.map_or(true, |v| v.contains(*k)) && aabb_visible(&planes, c - Vec3::splat(8.0), c + Vec3::splat(8.0))
            })
            .collect();
        self.drawn_sections.set(visible.len());
        // Indirect draw arguments: SOLID, CUTOUT_MIPPED and CUTOUT front to back (the depth test
        // culls what is behind), TRANSLUCENT back to front.
        visible.sort_by(|a, b| center(a.0).distance_squared(cam.eye).total_cmp(&center(b.0).distance_squared(cam.eye)));
        // Up to 4 strips per opaque layer of each section (`Faces::faixas`): reserved at once, without growing.
        let mut args: Vec<[u32; 5]> = Vec::with_capacity(visible.len() * 14);
        let mut layers = [(0u32, 0u32); 4];
        // Without a shaderpack the terrain vertices do not move on the GPU: the group facing away from the eye stays entirely facing away.
        let olho = Some(cam.eye.to_array());
        for (n, layer) in layers.iter_mut().enumerate() {
            let first = args.len() as u32;
            if n < 3 {
                for p in visible.iter().filter_map(|(_, s)| s.parts[n].as_ref()) {
                    draw_args_olho(p, olho, &mut args);
                }
            } else {
                args.extend(visible.iter().rev().filter_map(|(_, s)| s.parts[n].as_ref()).map(draw_args));
            }
            *layer = (first, args.len() as u32 - first);
        }
        // Far terrain: the opaque after the near layers, front to back; the water before the near one,
        // back to front.
        let (mut far_layer, mut far_water) = ((0u32, 0u32), (0u32, 0u32));
        {
            if let Some(ff) = f.far {
                let reach = (ff.distance + 96.0).powi(2);
                let eye = cam.eye;
                let mut tiles: Vec<(f32, &FarTile)> = self
                    .far_tiles
                    .values()
                    .filter_map(|t| {
                        let c = (t.min + t.max) * 0.5;
                        let d = Vec3::new(c.x - eye.x, 0.0, c.z - eye.z).length_squared();
                        (d <= reach && aabb_visible(&planes, t.min, t.max)).then_some((d, t))
                    })
                    .collect();
                tiles.sort_by(|a, b| a.0.total_cmp(&b.0));
                let first = args.len() as u32;
                args.extend(tiles.iter().filter_map(|(_, t)| t.parts[0].as_ref()).map(draw_args));
                far_layer = (first, args.len() as u32 - first);
                let first = args.len() as u32;
                args.extend(tiles.iter().rev().filter_map(|(_, t)| t.parts[1].as_ref()).map(draw_args));
                far_water = (first, args.len() as u32 - first);
            }
        }
        self.indirect.upload(&self.device, &self.queue, bytemuck::cast_slice(&args));

        // Frame geometry (entities, texts, hand and GUI) in a single batch: one upload per buffer, before drawing.
        let lote = &mut self.mesh_lote;
        lote.verts.clear();
        lote.indices.clear();
        let dynamic = lote.push_all(f.models);
        let glow = lote.push_all(f.additive);
        let overlay = lote.push_all(f.overlay);
        let front = lote.push_all(f.models.get(f.front.clone()).unwrap_or_default());
        let hand = f.hand.map(|h| (lote.push_all(&h.models), lote.push_all(&h.overlays)));
        let gui = f.gui_models.map(|gm| lote.push_all(&gm.models)).unwrap_or_default();
        let ui_count = f.ui.indices.len() as u32;
        // A single upload for sky, meshes, GUI and particle instances (the ranges only hold in this `render`).
        let geo = self.geo_buf.enviar(
            &self.device,
            &self.queue,
            [
                bytemuck::cast_slice(&self.sky_lote),
                bytemuck::cast_slice(&self.mesh_lote.verts),
                bytemuck::cast_slice(&self.mesh_lote.indices),
                bytemuck::cast_slice(&f.ui.vertices),
                bytemuck::cast_slice(&f.ui.indices),
                bytemuck::cast_slice(&f.particles.instances),
            ],
        );
        self.particles.upload(&self.queue, f.particles);

        let mut enc = self.device.create_command_encoder(&Default::default());
        {
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("mundo"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color { r: sky.fog_color[0] as f64, g: sky.fog_color[1] as f64, b: sky.fog_color[2] as f64, a: 1.0 }), store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.depth,
                    depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Store }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            // A whole terrain layer: the big buffers and one indirect draw (or one draw_indexed per section).
            let terrain = |pass: &mut wgpu::RenderPass, layer: usize| {
                let (first, count) = match layer {
                    0..=3 => layers[layer],
                    4 => far_layer,
                    _ => far_water,
                };
                if count == 0 {
                    return;
                }
                pass.set_vertex_buffer(0, self.sec_vb.buf.slice(..));
                pass.set_index_buffer(self.sec_ib.buf.slice(..), wgpu::IndexFormat::Uint32);
                if self.multi_draw {
                    pass.multi_draw_indexed_indirect(&self.indirect.buf, first as u64 * 20, count);
                } else {
                    for a in &args[first as usize..(first + count) as usize] {
                        pass.draw_indexed(a[2]..a[2] + a[0], a[3] as i32, 0..1);
                    }
                }
            };

            let sky_pass = |pass: &mut wgpu::RenderPass, which: u8| {
                for (n, (w, d)) in all.iter().enumerate() {
                    if *w != which {
                        continue;
                    }
                    let Some(bg) = self.sky_bgs.get(&d.tex) else { continue };
                    pass.set_pipeline(&self.sky_pipes[&keys[n]]);
                    pass.set_bind_group(0, bg, &[]);
                    pass.set_bind_group(1, &self.obj_bg, &[(n * std::mem::size_of::<ObjUniform>()) as u32]);
                    let first = sky_first[n];
                    if let Some(v) = geo.sky.slice(&self.geo_buf.buf) {
                        pass.set_vertex_buffer(0, v);
                        pass.draw(first..first + d.verts.len() as u32, 0..1);
                    }
                }
            };
            sky_pass(&mut pass, 0);

            pass.set_bind_group(0, &self.blocks_bg, &[]);
            pass.set_pipeline(&self.solid_blocks);
            terrain(&mut pass, 0);
            pass.set_pipeline(&self.cutout_blocks);
            terrain(&mut pass, 1);
            pass.set_pipeline(&self.cutout_nomip_blocks);
            terrain(&mut pass, 2);
            if far_layer.1 > 0 {
                pass.set_pipeline(&self.far_blocks);
                terrain(&mut pass, 4);
            }
            pass.set_pipeline(&self.cutout);
            for (tex, translucent, g) in &dynamic {
                if !translucent {
                    if let Some(bg) = self.bind_group(*tex) {
                        pass.set_bind_group(0, bg, &[]);
                        self.draw_mesh(&mut pass, g, &geo);
                    }
                }
            }

            // Particles: after the entities and before the water, layer by layer (like EffectRenderer).
            if let Some(inst) = geo.particulas.slice(&self.geo_buf.buf) {
                for d in &f.particles.draws {
                    if let Some(bg) = self.bind_group(d.tex) {
                        self.particles.draw(&mut pass, d, bg, inst);
                    }
                }
            }

            sky_pass(&mut pass, 1);

            // Translucents back to front: far water first.
            if far_water.1 > 0 {
                pass.set_pipeline(&self.far_water_blocks);
                pass.set_bind_group(0, &self.blocks_bg, &[]);
                terrain(&mut pass, 5);
            }
            pass.set_pipeline(&self.translucent_blocks);
            pass.set_bind_group(0, &self.blocks_bg, &[]);
            terrain(&mut pass, 3);
            for (tex, translucent, g) in &dynamic {
                if *translucent {
                    // Additive layers: the `ADDITIVE` bit (1 << 30) in the custom texture id.
                    let (add, tex) = match *tex {
                        Tex::Custom(id) if id & ADDITIVE != 0 => (true, Tex::Custom(id & !ADDITIVE)),
                        t => (false, t),
                    };
                    if let Some(bg) = self.bind_group(tex) {
                        pass.set_pipeline(if add { &self.additive } else { &self.translucent });
                        pass.set_bind_group(0, bg, &[]);
                        self.draw_mesh(&mut pass, g, &geo);
                    }
                }
            }

            sky_pass(&mut pass, 2);

            for (list, pipe) in [(&glow, &self.additive_alpha), (&overlay, &self.label_nodepth)] {
                pass.set_pipeline(pipe);
                for (tex, _, g) in list {
                    if let Some(bg) = self.bind_group(*tex) {
                        pass.set_bind_group(0, bg, &[]);
                        self.draw_mesh(&mut pass, g, &geo);
                    }
                }
            }
            // The same geometry with LessEqual passes only where the body is closest: the depthless texts
            // behind it vanish and what is in front (already with lower depth) stays.
            if !overlay.is_empty() {
                pass.set_pipeline(&self.cutout);
                for (tex, translucent, g) in &front {
                    if !translucent {
                        if let Some(bg) = self.bind_group(*tex) {
                            pass.set_bind_group(0, bg, &[]);
                            self.draw_mesh(&mut pass, g, &geo);
                        }
                    }
                }
            }

            if f.crosshair && f.hand.is_none() {
                // The crosshair pipeline asks for group 0 even without a texture: nothing guarantees another draw set it.
                pass.set_bind_group(0, &self.blocks_bg, &[]);
                pass.set_pipeline(&self.overlay);
                pass.set_vertex_buffer(0, self.crosshair.slice(..));
                pass.draw(0..12, 0..1);
            }

        }
        if let Some((geoms, overlays)) = &hand {
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("mão"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
                })],
                // GlStateManager.clear(256): the hand does not go into the blocks.
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.depth,
                    depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Store }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            for want in [false, true] {
                pass.set_pipeline(if want { &self.translucent } else { &self.cutout });
                for (tex, translucent, g) in geoms {
                    if *translucent == want {
                        if let Some(bg) = self.hand_bind_group(*tex) {
                            pass.set_bind_group(0, bg, &[]);
                            self.draw_mesh(&mut pass, g, &geo);
                        }
                    }
                }
            }
            pass.set_pipeline(&self.particle_nodepth);
            for (tex, _, g) in overlays {
                if let Some(bg) = self.hand_bind_group(*tex) {
                    pass.set_bind_group(0, bg, &[]);
                    self.draw_mesh(&mut pass, g, &geo);
                }
            }
            // The crosshair belongs to the GUI: it comes after the hand.
            if f.crosshair {
                // With nothing of the hand drawn (pieces still loading) group 0 was not set in this pass.
                pass.set_bind_group(0, &self.blocks_hand_bg, &[]);
                pass.set_pipeline(&self.overlay);
                pass.set_vertex_buffer(0, self.crosshair.slice(..));
                pass.draw(0..12, 0..1);
            }
        }
        if ui_count > 0 {
            // The GUI uses the frame target's view (same descriptor): no other per frame.
            let gui_pass = |enc: &mut wgpu::CommandEncoder, range: std::ops::Range<u32>| {
                // The slices are taken before the pass: with no GUI data, an empty pass is not opened.
                let bufs = geo.ui_v.slice(&self.geo_buf.buf).zip(geo.ui_i.slice(&self.geo_buf.buf));
                debug_assert!(range.is_empty() || bufs.is_some(), "lote da GUI sem região de vértices ou índices");
                let Some((v, i)) = bufs.filter(|_| !range.is_empty()) else { return };
                let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("gui"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &target,
                        resolve_target: None,
                        ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                });
                pass.set_bind_group(0, &self.ui_bg, &[]);
                pass.set_vertex_buffer(0, v);
                pass.set_index_buffer(i, wgpu::IndexFormat::Uint32);
                // The vignette in the middle of the batch goes with its own blending.
                match f.ui.vignette.clone().filter(|v| v.start >= range.start && v.end <= range.end) {
                    Some(v) => {
                        pass.set_pipeline(&self.ui_pipeline);
                        pass.draw_indexed(range.start..v.start, 0, 0..1);
                        pass.set_pipeline(&self.ui_vignette);
                        pass.draw_indexed(v.clone(), 0, 0..1);
                        pass.set_pipeline(&self.ui_pipeline);
                        pass.draw_indexed(v.end..range.end, 0, 0..1);
                    }
                    None => {
                        pass.set_pipeline(&self.ui_pipeline);
                        pass.draw_indexed(range, 0, 0..1);
                    }
                }
            };
            match f.gui_models {
                Some(gm) => {
                    let at = gm.at.min(ui_count);
                    gui_pass(&mut enc, 0..at);
                    let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                        label: Some("modelos da gui"),
                        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                            view: &target,
                            resolve_target: None,
                            ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
                        })],
                        // GuiAchievement/GuiScreen clear the depth beforehand; the model tests against itself.
                        depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                            view: &self.depth,
                            depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Store }),
                            stencil_ops: None,
                        }),
                        timestamp_writes: None,
                        occlusion_query_set: None,
                    });
                    if let Some([x, y, w, h]) = gm.viewport {
                        let (sw, sh) = (self.config.width as f32, self.config.height as f32);
                        let (x0, y0) = (x.clamp(0.0, sw), y.clamp(0.0, sh));
                        let (x1, y1) = ((x + w).clamp(0.0, sw), (y + h).clamp(0.0, sh));
                        // The GUI scale guarantees a 320x240 screen, so Java's viewport fits in the window;
                        // the clipping only avoids the wgpu error in a tiny window.
                        if x1 > x0 && y1 > y0 {
                            pass.set_viewport(x0, y0, x1 - x0, y1 - y0, 0.0, 1.0);
                        }
                    }
                    for want in [false, true] {
                        pass.set_pipeline(if want { &self.translucent } else { &self.cutout });
                        for (tex, translucent, g) in &gui {
                            if *translucent == want {
                                if let Some(bg) = self.gui_bind_group(*tex) {
                                    pass.set_bind_group(0, bg, &[]);
                                    self.draw_mesh(&mut pass, g, &geo);
                                }
                            }
                        }
                    }
                    drop(pass);
                    gui_pass(&mut enc, at..ui_count);
                }
                None => gui_pass(&mut enc, 0..ui_count),
            }
        }
        let print = match (&self.offscreen, self.pedido_print.take()) {
            (Some(tex), Some(path)) => {
                let (w, h) = (self.config.width.max(1), self.config.height.max(1));
                let row = (w * 4).div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT) * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
                let buf = self.device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("print"),
                    size: (row * h) as u64,
                    usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                    mapped_at_creation: false,
                });
                enc.copy_texture_to_buffer(
                    tex.as_image_copy(),
                    wgpu::TexelCopyBufferInfo { buffer: &buf, layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: Some(h) } },
                    wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
                );
                Some((buf, path, w, h, row))
            }
            _ => None,
        };
        let idx = self.queue.submit([enc.finish()]);
        if let Some((buf, path, w, h, row)) = print {
            buf.slice(..).map_async(wgpu::MapMode::Read, |_| {});
            let _ = self.device.poll(wgpu::Maintain::Wait);
            let data = buf.slice(..).get_mapped_range();
            let mut rgba = Vec::with_capacity((w * h * 4) as usize);
            for y in 0..h as usize {
                let start = y * row as usize;
                rgba.extend_from_slice(&data[start..start + w as usize * 4]);
            }
            drop(data);
            buf.unmap();
            // Writes alongside and renames: whoever waits for the PNG never sees a half-written file.
            let tmp = path.with_extension("parcial");
            let r = image::save_buffer_with_format(&tmp, &rgba, w, h, image::ColorType::Rgba8, image::ImageFormat::Png).map_err(|e| e.to_string());
            if let Err(e) = r.and_then(|_| mc_world::replace::replace_file(&tmp, &path).map_err(|e| e.to_string())) {
                eprintln!("print {}: {e}", path.display());
            }
        }
        match frame {
            Some(fr) => {
                self.info_tela.contar(self.espera_tela);
                fr.present()
            }
            None => {
                if self.desacoplado.is_some() {
                    self.apresentar_copia();
                }
                // Without presenting, nothing holds the CPU back: waits for the submit from two frames ago, like the surface queue.
                self.inflight.push_back(idx);
                let espera = std::time::Instant::now();
                while self.inflight.len() > 2 {
                    if let Some(old) = self.inflight.pop_front() {
                        let _ = self.device.poll(wgpu::Maintain::WaitForSubmissionIndex(old));
                    }
                }
                self.espera_gpu += espera.elapsed();
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{dispor_regioes, draw_args_olho, preencher_regioes, Part, Regiao, SHADER};

    /// The ranges become draws at the part's position inside the arena (first index and base vertex).
    #[test]
    fn faixas_das_faces_caem_na_posicao_da_parte_na_arena() {
        use crate::arena::Slice;
        use mc_world::faces::Faces;
        // Grouped cube: 6 indices per group, one-block planes at (0, 0, 0).
        let faces = Faces { conta: [6, 6, 6, 6, 6, 6, 0], plano: [0.0, 1.0, 0.0, 1.0, 0.0, 1.0] };
        let p = Part { v: Slice { start: 1000, len: 24 }, i: Slice { start: 5000, len: 36 }, faces: Some(faces) };
        let mut out = Vec::new();
        // From above, from the south and from the east: groups 1, 3 and 5.
        draw_args_olho(&p, Some([5.0, 5.0, 5.0]), &mut out);
        assert_eq!(out, [[6, 1, 5006, 1000, 0], [6, 1, 5018, 1000, 0], [6, 1, 5030, 1000, 0]]);
        out.clear();
        // Without an eye (shaderpack) or without groups: the whole part.
        draw_args_olho(&p, None, &mut out);
        let inteira = Part { faces: None, ..p };
        draw_args_olho(&inteira, Some([5.0, 5.0, 5.0]), &mut out);
        assert_eq!(out, [[36, 1, 5000, 1000, 0]; 2]);
    }

    #[test]
    fn regioes_alinhadas_em_sequencia_sem_sobrepor() {
        let (r, total) = dispor_regioes([10, 0, 32, 5, 17, 1]);
        assert_eq!(r[0], Regiao { ini: 0, len: 10 });
        assert_eq!(r[1], Regiao { ini: 16, len: 0 });
        assert_eq!(r[2], Regiao { ini: 16, len: 32 });
        assert_eq!(r[3], Regiao { ini: 48, len: 5 });
        assert_eq!(r[4], Regiao { ini: 64, len: 17 });
        assert_eq!(r[5], Regiao { ini: 96, len: 1 });
        assert_eq!(total, 112);
        for x in r {
            assert_eq!(x.ini % 16, 0);
        }
    }

    #[test]
    fn capacidade_geo_cresce_ao_dobro_ou_ao_total() {
        assert_eq!(super::capacidade_geo(100, 0), 100);
        assert_eq!(super::capacidade_geo(100, 100), 100);
        assert_eq!(super::capacidade_geo(100, 101), 200);
        assert_eq!(super::capacidade_geo(100, 200), 200);
        assert_eq!(super::capacidade_geo(100, 5000), 5000);
    }

    #[test]
    fn regioes_todas_vazias_somam_zero() {
        let (r, total) = dispor_regioes([0; 6]);
        assert_eq!(total, 0);
        assert!(r.iter().all(|x| x.len == 0 && x.ini == 0));
    }

    #[test]
    fn preencher_poe_cada_fonte_na_sua_faixa() {
        let a = [1u8; 10];
        let b: [u8; 0] = [];
        let c = [3u8; 32];
        let d = [4u8; 5];
        let e = [5u8; 17];
        let g = [6u8; 4];
        let fontes: [&[u8]; 6] = [&a, &b, &c, &d, &e, &g];
        let (r, total) = dispor_regioes(fontes.map(|s| s.len() as u64));
        let mut dst = vec![0xEEu8; total as usize];
        preencher_regioes(&mut dst, &r, &fontes);
        for (reg, src) in r.iter().zip(fontes) {
            assert_eq!(&dst[reg.ini as usize..(reg.ini + reg.len) as usize], src);
        }
        // The alignment hole is not touched.
        assert_eq!(dst[10], 0xEE);
    }

    fn camera(yaw: f32, pitch: f32) -> super::Camera {
        super::Camera { eye: glam::Vec3::ZERO, yaw, pitch, fov_deg: 70.0, view_distance: 128.0, view: None, sky_view: None }
    }

    #[test]
    fn visao_do_ceu_e_a_do_olhar_fora_do_nadir() {
        // Away from the poles, orientCamera's rotations are the same look_to as before: the sky of someone looking forward
        // did not change.
        for (yaw, pitch) in [(0.0, 0.0), (37.0, 20.0), (-140.0, -65.0), (275.0, 80.0)] {
            let c = camera(yaw, pitch);
            let antes = glam::Mat4::look_to_rh(glam::Vec3::ZERO, c.forward(), glam::Vec3::Y);
            assert!(c.sky_view().abs_diff_eq(antes, 1e-5), "yaw {yaw} pitch {pitch}");
        }
    }

    #[test]
    fn visao_do_ceu_nao_pula_olhando_reto_para_baixo_ou_para_cima() {
        // look_to with Y up degenerated at the nadir and zenith (forward parallel to Y): the sky switched
        // position depending on the yaw. Now the matrix is finite and turns along with the yaw, degree by degree.
        for pitch in [90.0f32, -90.0] {
            let mut anterior = camera(0.0, pitch).sky_view();
            for yaw in 1..=360 {
                let m = camera(yaw as f32, pitch).sky_view();
                assert!(m.is_finite(), "yaw {yaw} pitch {pitch}");
                // The sun (up in the world) is in front of or behind the camera, never to the side.
                let cima = m.transform_vector3(glam::Vec3::Y);
                assert!((cima.z.abs() - 1.0).abs() < 1e-5, "yaw {yaw} pitch {pitch}: {cima:?}");
                // One degree of yaw turns the sky one degree (0.0175 rad), without a jump.
                let leste = (m.transform_vector3(glam::Vec3::X) - anterior.transform_vector3(glam::Vec3::X)).length();
                assert!((leste - 1.0f32.to_radians()).abs() < 1e-3, "yaw {yaw} pitch {pitch}: {leste}");
                anterior = m;
            }
        }
    }

    /// Body of a WGSL function (from `fn name(` to the first `}`).
    fn corpo(nome: &str) -> &'static str {
        let inicio = SHADER.find(&format!("fn {nome}(")).expect("função no shader");
        let resto = &SHADER[inicio..];
        &resto[..resto.find('}').unwrap() + 1]
    }

    #[test]
    fn limiares_de_recorte_como_o_alphafunc_do_java() {
        // Blocks: GREATER 0.5 (passes if alpha > 0.5). Entities and hand: GREATER 0.1.
        assert!(corpo("fs_cutout_block").contains("c.a <= 0.5"));
        // SOLID does not test alpha.
        assert!(!corpo("fs_solid_block").contains("discard"));
        // CUTOUT: no mipmap, same threshold.
        assert!(corpo("fs_cutout_block_nomip").contains("textureSampleLevel") && corpo("fs_cutout_block_nomip").contains("c.a <= 0.5"));
        assert!(corpo("fs_cutout").contains("c.a < 0.1"));
    }
}
