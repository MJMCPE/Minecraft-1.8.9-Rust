//! Per-instance particles: the client sends one instance per `EntityFX` (interpolated center, size,
//! UV, color, light) and the vertex shader builds the square with the camera vectors of `ActiveRenderInfo`
//! (`rotationX/XZ/Z/YZ/XY`), with the same computations and the same vertex order as `renderParticle`.

use std::ops::Range;

use crate::renderer::Tex;

/// A frame's particle.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct ParticleInstance {
    /// `interpPos` already added: center of the square in the world.
    pub pos: [f32; 3],
    /// Half side (`0.1 * particleScale`).
    pub size: f32,
    /// u0, u1, v0, v1.
    pub uv: [f32; 4],
    pub color: [u8; 4],
    /// Sky, block (0..255 = 0..15), 255, 0: like `Vertex::light`.
    pub light: [u8; 4],
    /// Bit 0: mirrored UV (icon particles: `EntityDiggingFX`, `EntityBreakingFX`).
    pub flags: u32,
}

pub const MIRRORED: u32 = 1;

/// Span of instances with the same texture, in `EffectRenderer.renderParticles` order.
#[derive(Clone, Debug)]
pub struct ParticleDraw {
    pub tex: Tex,
    /// Layer with alpha (`translucent`): no depth write.
    pub translucent: bool,
    pub range: Range<u32>,
}

/// The frame's particles.
#[derive(Default)]
pub struct ParticleBatch {
    /// `rotationX`, `rotationZ`, `rotationYZ`, `rotationXY`, `rotationXZ`.
    pub rot: [f32; 5],
    pub instances: Vec<ParticleInstance>,
    pub draws: Vec<ParticleDraw>,
}

/// Vertex shader, appended to the world shader (uses `VsOut`, `light_at` and the `fs_particle` from there).
pub const WGSL: &str = r#"
struct ParticleCam {
    // rotationX, rotationZ, rotationYZ, rotationXY
    a: vec4<f32>,
    // rotationXZ
    b: vec4<f32>,
};
@group(1) @binding(1) var<uniform> pcam: ParticleCam;

struct ParticleIn {
    @location(0) pos: vec3<f32>,
    @location(1) size: f32,
    @location(2) uv: vec4<f32>,
    @location(3) color: vec4<f32>,
    @location(4) light: vec4<f32>,
    @location(5) flags: u32,
};

@vertex
fn vs_particle(@builtin(vertex_index) vi: u32, p: ParticleIn) -> VsOut {
    // The two triangles of `quad_fixed`: 0 1 2, 0 2 3.
    var corners = array<u32, 6>(0u, 1u, 2u, 0u, 2u, 3u);
    let k = corners[vi];
    let s = p.size;
    let rx = pcam.a.x * s;
    let rz = pcam.a.y * s;
    let ryz = pcam.a.z * s;
    let rxy = pcam.a.w * s;
    let rxz = pcam.b.x * s;
    // (-rx - ryz, -rxz, -rz - rxy), (-rx + ryz, rxz, -rz + rxy), (rx + ryz, rxz, rz + rxy), (rx - ryz, -rxz, rz - rxy)
    var off: vec3<f32>;
    if (k == 0u) {
        off = vec3<f32>(-rx - ryz, -rxz, -rz - rxy);
    } else if (k == 1u) {
        off = vec3<f32>(-rx + ryz, rxz, -rz + rxy);
    } else if (k == 2u) {
        off = vec3<f32>(rx + ryz, rxz, rz + rxy);
    } else {
        off = vec3<f32>(rx - ryz, -rxz, rz - rxy);
    }
    let pos = p.pos + off;
    let mirrored = (p.flags & 1u) != 0u;
    let left = k < 2u;
    let u = select(select(p.uv.x, p.uv.y, mirrored), select(p.uv.y, p.uv.x, mirrored), left);
    let v = select(p.uv.z, p.uv.w, k == 0u || k == 3u);

    var o: VsOut;
    o.clip = g.view_proj * vec4<f32>(pos, 1.0);
    o.uv = vec2<f32>(u, v);
    o.color = vec4<f32>(p.color.rgb * light_at(p.light.x * 15.0, p.light.y * 15.0) * p.light.z, p.color.a);
    o.wpos = pos;
    o.ov = vec4<f32>(0.0);
    return o;
}
"#;

/// Camera and the two pipelines (with and without depth write).
pub struct ParticlePass {
    with_depth: wgpu::RenderPipeline,
    no_depth: wgpu::RenderPipeline,
    cam: wgpu::Buffer,
    cam_bg: wgpu::BindGroup,
}

impl ParticlePass {
    /// `shader`: the world shader with `WGSL` at the end; `world` = group 0 layout.
    pub fn new(device: &wgpu::Device, shader: &str, world: &wgpu::BindGroupLayout, target: wgpu::TextureFormat, depth: wgpu::TextureFormat) -> Self {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("partículas"), source: wgpu::ShaderSource::Wgsl(shader.into()) });
        let cam_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("câmera das partículas"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
                count: None,
            }],
        });
        let cam = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("câmera das partículas"),
            size: 32,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let cam_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &cam_bgl,
            entries: &[wgpu::BindGroupEntry { binding: 1, resource: cam.as_entire_binding() }],
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("partículas"), bind_group_layouts: &[world, &cam_bgl], push_constant_ranges: &[] });
        let attrs = wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32, 2 => Float32x4, 3 => Unorm8x4, 4 => Unorm8x4, 5 => Uint32];
        let pipeline = |write: bool| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("partículas"),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some("vs_particle"),
                    compilation_options: Default::default(),
                    buffers: &[wgpu::VertexBufferLayout {
                        array_stride: std::mem::size_of::<ParticleInstance>() as u64,
                        step_mode: wgpu::VertexStepMode::Instance,
                        attributes: &attrs,
                    }],
                },
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some("fs_particle"),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState { format: target, blend: Some(wgpu::BlendState::ALPHA_BLENDING), write_mask: wgpu::ColorWrites::ALL })],
                }),
                primitive: Default::default(),
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: depth,
                    depth_write_enabled: write,
                    depth_compare: wgpu::CompareFunction::LessEqual,
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: Default::default(),
                multiview: None,
                cache: None,
            })
        };
        Self { with_depth: pipeline(true), no_depth: pipeline(false), cam, cam_bg }
    }

    /// Uploads the frame's camera (before the pass). The instances go in the frame's geometry buffer, in a single upload.
    pub fn upload(&mut self, queue: &wgpu::Queue, b: &ParticleBatch) {
        if b.instances.is_empty() {
            return;
        }
        let r = b.rot;
        let cam: [f32; 8] = [r[0], r[1], r[2], r[3], r[4], 0.0, 0.0, 0.0];
        queue.write_buffer(&self.cam, 0, bytemuck::cast_slice(&cam));
    }

    /// One span; `bg` is group 0 of its texture and `instances` the range of the frame's instances.
    pub fn draw<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>, d: &ParticleDraw, bg: &'a wgpu::BindGroup, instances: wgpu::BufferSlice<'a>) {
        if d.range.is_empty() {
            return;
        }
        pass.set_pipeline(if d.translucent { &self.no_depth } else { &self.with_depth });
        pass.set_bind_group(0, bg, &[]);
        pass.set_bind_group(1, &self.cam_bg, &[]);
        pass.set_vertex_buffer(0, instances);
        pass.draw(0..6, d.range.clone());
    }
}
