//! Terrain triangles grouped by the direction they face, like Sodium's `ModelQuadFacing`.
//!
//! The terrain is drawn with `cull_mode: Back`: a face whose front points away from the eye never shows. When
//! the eye is behind the plane of ALL the faces of a group (for example, below the lowest top face of the
//! section), the whole group faces away and does not even need to go to the card. The image is the same; the card stops
//! processing the discarded vertices and triangles (close to half of a section's axis-aligned faces seen from
//! outside). Helps mainly weak cards, where the terrain is the limit.
//!
//! The order inside each group is the original (stable partition), so overlapping coplanar faces (the grass
//! layer over the side) keep coming out in the same order.

use crate::mesh::Geometry;

/// Groups: the six directions in `EnumFacing` order (down, up, north, south, west, east) and, last, the
/// off-axis triangles (X plants, sloped fluids), always drawn.
pub const GRUPOS: usize = 7;
pub const SEM_EIXO: usize = 6;

/// Plane test slack, in blocks. Conservative: only hides the group with the eye clearly behind it, which
/// covers `f32` rounding at large coordinates.
const FOLGA: f32 = 0.125;

/// Index ranges of a grouped geometry and the cut plane of each direction.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Faces {
    /// Number of indices of each group; the groups come in sequence, in `GRUPOS` order.
    pub conta: [u32; GRUPOS],
    /// Per direction: the group's rearmost plane (the smallest for the positive ones, the largest for the negative). An eye
    /// behind it sees the whole group facing away.
    pub plano: [f32; 6],
}

impl Faces {
    /// Whether some triangle of group `g` can face the eye.
    #[inline]
    pub fn visivel(&self, g: usize, olho: [f32; 3]) -> bool {
        if g == SEM_EIXO {
            return true;
        }
        let eixo = [1, 1, 2, 2, 0, 0][g];
        if g % 2 == 1 {
            olho[eixo] > self.plano[g] - FOLGA
        } else {
            olho[eixo] < self.plano[g] + FOLGA
        }
    }

    /// Ranges (start, count) of the indices to draw, relative to the start of the geometry, with neighboring visible
    /// groups joined in a single range. At most 4 ranges (7 alternating groups).
    pub fn faixas(&self, olho: [f32; 3], mut f: impl FnMut(u32, u32)) {
        let (mut inicio, mut aberta) = (0u32, None::<u32>);
        for g in 0..GRUPOS {
            let n = self.conta[g];
            if n > 0 && self.visivel(g, olho) {
                aberta.get_or_insert(inicio);
            } else if n > 0 {
                if let Some(a) = aberta.take() {
                    f(a, inicio - a);
                }
            }
            inicio += n;
        }
        if let Some(a) = aberta {
            f(a, inicio - a);
        }
    }
}

/// Group of a triangle by its geometric normal (counter-clockwise front, the pipeline's): one of the six directions if it
/// is aligned to an axis, otherwise `SEM_EIXO`. Also returns the plane's coordinate on the axis.
fn grupo(a: [f32; 3], b: [f32; 3], c: [f32; 3]) -> (usize, f32) {
    let u = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
    let v = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
    let n = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
    let m = n[0].abs().max(n[1].abs()).max(n[2].abs());
    if m <= 0.0 {
        return (SEM_EIXO, 0.0);
    }
    // Aligned: the other two components negligible next to the largest.
    let tol = m * 1e-4;
    for (eixo, base) in [(1usize, 0usize), (2, 2), (0, 4)] {
        let outros = [(eixo + 1) % 3, (eixo + 2) % 3];
        if n[eixo].abs() == m && outros.iter().all(|&o| n[o].abs() <= tol) {
            let g = base + usize::from(n[eixo] > 0.0);
            return (g, a[eixo]);
        }
    }
    (SEM_EIXO, 0.0)
}

/// Reorders the triangles of `geo` by group (stable) and returns the ranges. The vertices do not change.
pub fn agrupar(geo: &mut Geometry) -> Faces {
    // Negative (even) ones keep the largest plane; positive, the smallest.
    let mut plano = [f32::NEG_INFINITY, f32::INFINITY, f32::NEG_INFINITY, f32::INFINITY, f32::NEG_INFINITY, f32::INFINITY];
    let mut conta = [0u32; GRUPOS];
    let tris = geo.indices.len() / 3;
    let mut de = Vec::with_capacity(tris);
    for t in geo.indices.chunks_exact(3) {
        let p = |i: u32| geo.vertices[i as usize].pos;
        let (g, coord) = grupo(p(t[0]), p(t[1]), p(t[2]));
        if g != SEM_EIXO {
            // Positive (odd): the smallest plane; negative: the largest.
            plano[g] = if g % 2 == 1 { plano[g].min(coord) } else { plano[g].max(coord) };
        }
        conta[g] += 3;
        de.push(g as u8);
    }
    let mut inicio = [0u32; GRUPOS];
    for g in 1..GRUPOS {
        inicio[g] = inicio[g - 1] + conta[g - 1];
    }
    let mut novo = vec![0u32; geo.indices.len()];
    for (t, &g) in geo.indices.chunks_exact(3).zip(&de) {
        let i = inicio[g as usize] as usize;
        novo[i..i + 3].copy_from_slice(t);
        inicio[g as usize] += 3;
    }
    geo.indices = novo;
    Faces { conta, plano }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh::Vertex;

    fn v(pos: [f32; 3]) -> Vertex {
        Vertex { pos, uv: [0.0; 2], color: [255; 4], light: [255; 4] }
    }

    /// Unit cube at `o` with counter-clockwise faces seen from outside (the terrain convention).
    fn cubo(geo: &mut Geometry, o: [f32; 3]) {
        let [x, y, z] = o;
        let faces = [
            [[x, y, z], [x + 1.0, y, z], [x + 1.0, y, z + 1.0], [x, y, z + 1.0]],                         // down
            [[x, y + 1.0, z], [x, y + 1.0, z + 1.0], [x + 1.0, y + 1.0, z + 1.0], [x + 1.0, y + 1.0, z]], // up
            [[x, y, z], [x, y + 1.0, z], [x + 1.0, y + 1.0, z], [x + 1.0, y, z]],                         // north
            [[x, y, z + 1.0], [x + 1.0, y, z + 1.0], [x + 1.0, y + 1.0, z + 1.0], [x, y + 1.0, z + 1.0]], // south
            [[x, y, z], [x, y, z + 1.0], [x, y + 1.0, z + 1.0], [x, y + 1.0, z]],                         // west
            [[x + 1.0, y, z], [x + 1.0, y + 1.0, z], [x + 1.0, y + 1.0, z + 1.0], [x + 1.0, y, z + 1.0]], // east
        ];
        for f in faces {
            geo.quad_fixed(f.map(v));
        }
    }

    fn normal_de_fora(f: usize) -> [f32; 3] {
        crate::mesh::DIRS[f].map(|c| c as f32)
    }

    #[test]
    fn cada_face_do_cubo_cai_no_seu_grupo() {
        let mut geo = Geometry::default();
        cubo(&mut geo, [10.0, 64.0, -5.0]);
        let f = agrupar(&mut geo);
        assert_eq!(f.conta, [6, 6, 6, 6, 6, 6, 0]);
        assert_eq!(f.plano, [64.0, 65.0, -5.0, -4.0, 10.0, 11.0]);
        // The group normals match the mesher's directions (DIRS).
        for g in 0..6 {
            let t = &geo.indices[g * 6..g * 6 + 3];
            let (gg, _) = grupo(geo.vertices[t[0] as usize].pos, geo.vertices[t[1] as usize].pos, geo.vertices[t[2] as usize].pos);
            assert_eq!(gg, g, "normal {:?}", normal_de_fora(g));
        }
    }

    #[test]
    fn olho_fora_do_cubo_ve_so_as_faces_do_seu_lado() {
        let mut geo = Geometry::default();
        cubo(&mut geo, [0.0, 0.0, 0.0]);
        let f = agrupar(&mut geo);
        // Above, to the south and to the east: up, south and east.
        let olho = [5.0, 5.0, 5.0];
        let vis: Vec<usize> = (0..6).filter(|&g| f.visivel(g, olho)).collect();
        assert_eq!(vis, vec![1, 3, 5]);
        // Touching the top face (within the slack): it still counts as visible.
        assert!(f.visivel(1, [0.5, 0.9, 0.5]));
        assert!(!f.visivel(1, [0.5, 0.8, 0.5]));
    }

    #[test]
    fn faixas_juntam_grupos_vizinhos_e_cobrem_so_os_visiveis() {
        let mut geo = Geometry::default();
        cubo(&mut geo, [0.0, 0.0, 0.0]);
        let f = agrupar(&mut geo);
        let mut fx = Vec::new();
        f.faixas([5.0, 5.0, 5.0], |a, n| fx.push((a, n)));
        assert_eq!(fx, vec![(6, 6), (18, 6), (30, 6)]);
        // Eye between two distant cubes: every direction has front-facing faces, a single range with everything.
        let mut geo = Geometry::default();
        cubo(&mut geo, [0.0, 0.0, 0.0]);
        cubo(&mut geo, [10.0, 10.0, 10.0]);
        let f = agrupar(&mut geo);
        fx.clear();
        f.faixas([5.0, 5.0, 5.0], |a, n| fx.push((a, n)));
        assert_eq!(fx, vec![(0, 72)]);
    }

    #[test]
    fn ordem_dentro_do_grupo_e_preservada_e_fora_do_eixo_sempre_vai() {
        let mut geo = Geometry::default();
        // Two coplanar top faces (the second on top, like the grass layer) and an X-plant quad.
        let cima = |geo: &mut Geometry, u: f32| {
            geo.quad_fixed([[0.0, 1.0, 0.0], [0.0, 1.0, 1.0], [1.0, 1.0, 1.0], [1.0, 1.0, 0.0]].map(|p| Vertex { uv: [u; 2], ..v(p) }))
        };
        geo.quad_fixed([[0.0, 0.0, 0.0], [1.0, 0.0, 1.0], [1.0, 1.0, 1.0], [0.0, 1.0, 0.0]].map(v));
        cima(&mut geo, 0.25);
        cima(&mut geo, 0.75);
        let antes = geo.indices.clone();
        let f = agrupar(&mut geo);
        assert_eq!(f.conta[1], 12);
        assert_eq!(f.conta[SEM_EIXO], 6);
        // Up: the bottom layer before the top one, as in the original mesh.
        assert_eq!(&geo.indices[..12], &antes[6..18]);
        assert_eq!(&geo.indices[12..], &antes[..6]);
        // Eye below: the top group vanishes, the X quad stays.
        let mut fx = Vec::new();
        f.faixas([0.5, -3.0, 0.5], |a, n| fx.push((a, n)));
        assert_eq!(fx, vec![(12, 6)]);
    }

    /// The real mesh convention: a lone stone has each face in its direction's group, with its plane.
    /// The guarantee that matters: no triangle facing the eye is left out of the ranges. Holds for the real mesh
    /// (varied blocks, with the corner order the mesher uses) and eyes around and inside it.
    #[test]
    fn faixas_nunca_pulam_triangulo_de_frente_na_malha_real() {
        let t = crate::blocks::BlockTable::new();
        let mut p = crate::mesh::Padded::new(0xF0);
        // Stone, leaves, slab, stairs, torch, tall grass, fence and glass.
        for (i, st) in [1u16 << 4, 18 << 4, 44 << 4, 53 << 4, 50 << 4 | 5, 31 << 4 | 1, 85 << 4, 20 << 4].into_iter().enumerate() {
            let i = i as i32;
            p.blocks[crate::mesh::Padded::idx(2 + 2 * (i % 4), 4 + 3 * (i / 4), 7)] = st;
            p.blocks[crate::mesh::Padded::idx(2 + 2 * (i % 4), 5 + 3 * (i / 4), 7)] = st;
        }
        let origin = [16, 32, 48];
        let m = crate::mesh::mesh_section(&p, origin, &t);
        let mut checados = 0;
        for (geo, f) in [&m.opaque, &m.cutout_mipped, &m.cutout].into_iter().zip(m.faces) {
            let Some(f) = f else { continue };
            assert_eq!(f.conta.iter().sum::<u32>() as usize, geo.indices.len());
            for ox in (-4..=20).step_by(3) {
                for oy in (-4..=20).step_by(3) {
                    for oz in (-4..=20).step_by(3) {
                        let olho = [origin[0] as f32 + ox as f32 + 0.3, origin[1] as f32 + oy as f32 + 0.6, origin[2] as f32 + oz as f32 + 0.45];
                        let mut dentro = vec![false; geo.indices.len() / 3];
                        f.faixas(olho, |a, n| dentro[a as usize / 3..(a + n) as usize / 3].iter_mut().for_each(|d| *d = true));
                        for (k, tri) in geo.indices.chunks_exact(3).enumerate() {
                            if dentro[k] {
                                continue;
                            }
                            let [a, b, c] = [tri[0], tri[1], tri[2]].map(|i| geo.vertices[i as usize].pos);
                            let u = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
                            let v = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
                            let n = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
                            let d = n[0] * (olho[0] - a[0]) + n[1] * (olho[1] - a[1]) + n[2] * (olho[2] - a[2]);
                            assert!(d <= 0.0, "triângulo {k} de frente para {olho:?} ficou de fora (grupo pulado)");
                            checados += 1;
                        }
                    }
                }
            }
        }
        assert!(checados > 1000, "o teste precisa pular bastante coisa para valer: {checados}");
        assert!(m.faces[0].is_some() && m.faces[1].is_some(), "SOLID e CUTOUT_MIPPED agrupados");
    }

    #[test]
    fn geometria_vazia_ou_degenerada() {
        let mut geo = Geometry::default();
        let f = agrupar(&mut geo);
        assert_eq!(f.conta, [0; GRUPOS]);
        let mut n = 0;
        f.faixas([0.0; 3], |_, _| n += 1);
        assert_eq!(n, 0);
        // A zero-area triangle goes to the always-drawn group.
        geo.quad_fixed([[1.0, 1.0, 1.0]; 4].map(v));
        let f = agrupar(&mut geo);
        assert_eq!(f.conta[SEM_EIXO], 6);
    }
}
