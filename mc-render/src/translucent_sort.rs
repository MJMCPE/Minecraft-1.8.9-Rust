//! Order of each section's translucent quads (ice, stained glass, water, slime), like the game's
//! `RenderChunk.resortTransparency` / `WorldRenderer.sortQuads`: within the section, the quad farthest from the
//! eye is drawn first. Without it the order is the mesh assembly order, and with alpha blending a back face
//! drawn afterward covers the one in front (the "checkerboard" on ice and glass).

use glam::Vec3;
use mc_world::mesh::{Geometry, Vertex};

/// An eye that moved more than this (squared, in blocks) since the last order asks for another (`RenderGlobal`: 1 block).
pub const RESORT_DIST2: f32 = 1.0;

/// Sections reordered per frame, the nearest first (`RenderGlobal` does 15 per movement).
pub const RESORT_POR_QUADRO: usize = 15;

/// CPU copy of a section's translucent layer, to reorder the indices when the eye moves.
pub struct Ordenavel {
    /// Center of each quad (average of the 6 indices: the exact center of a parallelogram).
    centros: Vec<Vec3>,
    /// Indices as they came out of the mesh, 6 per quad.
    indices: Vec<u32>,
    /// Eye of the last order.
    pub olho: Vec3,
}

impl Ordenavel {
    /// `None` if the indices do not come in groups of 6 (geometry that is not quads: stays in mesh order).
    pub fn new(g: &Geometry) -> Option<Self> {
        if g.indices.is_empty() || g.indices.len() % 6 != 0 {
            return None;
        }
        let centros = g.indices.chunks_exact(6).map(|q| centro(&g.vertices, q)).collect();
        Some(Self { centros, indices: g.indices.clone(), olho: Vec3::splat(f32::NAN) })
    }

    /// Does it need another order for eye `eye`?
    pub fn velha(&self, eye: Vec3) -> bool {
        !(self.olho.distance_squared(eye) <= RESORT_DIST2)
    }

    /// Indices back to front seen from `eye` (into the scratch's `out`, returned).
    pub fn ordenar<'r>(&mut self, eye: Vec3, r: &'r mut Rascunho) -> &'r [u32] {
        self.olho = eye;
        r.dist.clear();
        r.dist.extend(self.centros.iter().map(|c| c.distance_squared(eye)));
        r.ordem.clear();
        r.ordem.extend(0..self.centros.len() as u32);
        let d = &r.dist;
        // Stable: quads at the same distance keep the mesh order and do not flicker between one order and another.
        r.ordem.sort_by(|&a, &b| d[b as usize].total_cmp(&d[a as usize]));
        r.out.clear();
        for &q in r.ordem.iter() {
            let i = q as usize * 6;
            r.out.extend_from_slice(&self.indices[i..i + 6]);
        }
        &r.out
    }
}

/// Vectors reused between orders (no allocation per section every frame).
#[derive(Default)]
pub struct Rascunho {
    dist: Vec<f32>,
    ordem: Vec<u32>,
    out: Vec<u32>,
}

fn centro(v: &[Vertex], q: &[u32]) -> Vec3 {
    let soma = q.iter().fold(Vec3::ZERO, |s, &i| s + Vec3::from(v[i as usize].pos));
    soma / q.len() as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    fn quad_em(g: &mut Geometry, y: f32) {
        let v = |x: f32, z: f32| Vertex { pos: [x, y, z], ..bytemuck::Zeroable::zeroed() };
        g.quad_fixed([v(0.0, 0.0), v(0.0, 1.0), v(1.0, 1.0), v(1.0, 0.0)]);
    }

    #[test]
    fn longe_primeiro_e_vira_quando_o_olho_passa_para_o_outro_lado() {
        let mut g = Geometry::default();
        quad_em(&mut g, 0.0); // quad 0, bottom
        quad_em(&mut g, 1.0); // quad 1, top
        let mut s = Ordenavel::new(&g).unwrap();
        let mut r = Rascunho::default();

        // Eye above: the bottom one (quad 0, vertices 0..4) comes first.
        let out = s.ordenar(Vec3::new(0.5, 5.0, 0.5), &mut r);
        assert_eq!(out, &[0, 1, 2, 0, 2, 3, 4, 5, 6, 4, 6, 7]);

        // Eye below: the top one first.
        let out = s.ordenar(Vec3::new(0.5, -5.0, 0.5), &mut r);
        assert_eq!(out, &[4, 5, 6, 4, 6, 7, 0, 1, 2, 0, 2, 3]);
    }

    #[test]
    fn centro_exato_com_a_diagonal_trocada() {
        let mut g = Geometry::default();
        let v = |x: f32, z: f32| Vertex { pos: [x, 0.0, z], ..bytemuck::Zeroable::zeroed() };
        let mut a = v(0.0, 0.0);
        a.light[2] = 0; // different occlusion forces the 1-3 diagonal in `quad`
        let mut c = v(1.0, 1.0);
        c.light[2] = 0;
        let mut b = v(0.0, 1.0);
        b.light[2] = 255;
        let mut d = v(1.0, 0.0);
        d.light[2] = 255;
        g.quad([a, b, c, d]);
        let s = Ordenavel::new(&g).unwrap();
        assert!(s.centros[0].distance(Vec3::new(0.5, 0.0, 0.5)) < 1e-6);
    }

    #[test]
    fn so_reordena_depois_de_andar_um_bloco() {
        let mut g = Geometry::default();
        quad_em(&mut g, 0.0);
        let mut s = Ordenavel::new(&g).unwrap();
        assert!(s.velha(Vec3::ZERO), "nunca ordenado");
        let mut r = Rascunho::default();
        s.ordenar(Vec3::ZERO, &mut r);
        assert!(!s.velha(Vec3::new(0.9, 0.0, 0.0)));
        assert!(s.velha(Vec3::new(1.1, 0.0, 0.0)));
    }

    #[test]
    fn indices_fora_de_grupos_de_6_ficam_de_fora() {
        let g = Geometry { vertices: vec![bytemuck::Zeroable::zeroed(); 3], indices: vec![0, 1, 2] };
        assert!(Ordenavel::new(&g).is_none());
        assert!(Ordenavel::new(&Geometry::default()).is_none());
    }
}
