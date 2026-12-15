//! Triângulos do terreno agrupados pela direção para onde olham, como o `ModelQuadFacing` do Sodium.
//!
//! O terreno é desenhado com `cull_mode: Back`: uma face cuja frente aponta para longe do olho nunca aparece. Quando
//! o olho está atrás do plano de TODAS as faces de um grupo (por exemplo, abaixo da face de cima mais baixa da
//! seção), o grupo inteiro fica de costas e nem precisa ir para a placa. A imagem é a mesma; a placa deixa de
//! processar os vértices e os triângulos descartados (perto de metade das faces alinhadas de uma seção vista de
//! fora). Ajuda principalmente placas fracas, onde o terreno é o limite.
//!
//! A ordem dentro de cada grupo é a original (partição estável), então faces coplanares que se sobrepõem (a
//! camada da grama por cima da lateral) continuam saindo na mesma ordem.

use crate::mesh::Geometry;

/// Grupos: as seis direções na ordem do `EnumFacing` (baixo, cima, norte, sul, oeste, leste) e, por último, os
/// triângulos fora dos eixos (plantas em X, fluidos inclinados), sempre desenhados.
pub const GRUPOS: usize = 7;
pub const SEM_EIXO: usize = 6;

/// Folga do teste do plano, em blocos. Conservadora: só esconde o grupo com o olho claramente atrás dele, o que
/// cobre o arredondamento de `f32` em coordenadas grandes.
const FOLGA: f32 = 0.125;

/// Faixas de índices de uma geometria agrupada e o plano de corte de cada direção.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Faces {
    /// Quantidade de índices de cada grupo; os grupos vêm em sequência, na ordem de `GRUPOS`.
    pub conta: [u32; GRUPOS],
    /// Por direção: o plano mais atrás do grupo (o menor para as positivas, o maior para as negativas). O olho
    /// do lado de trás dele vê o grupo inteiro de costas.
    pub plano: [f32; 6],
}

impl Faces {
    /// Se algum triângulo do grupo `g` pode estar de frente para o olho.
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

    /// Faixas (início, contagem) dos índices a desenhar, relativas ao começo da geometria, com os grupos
    /// visíveis vizinhos juntos numa faixa só. No máximo 4 faixas (7 grupos alternando).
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

/// Grupo de um triângulo pela normal geométrica (frente anti-horária, a do pipeline): uma das seis direções se ela
/// estiver alinhada a um eixo, senão `SEM_EIXO`. Devolve também a coordenada do plano no eixo.
fn grupo(a: [f32; 3], b: [f32; 3], c: [f32; 3]) -> (usize, f32) {
    let u = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
    let v = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
    let n = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
    let m = n[0].abs().max(n[1].abs()).max(n[2].abs());
    if m <= 0.0 {
        return (SEM_EIXO, 0.0);
    }
    // Alinhado: as outras duas componentes desprezíveis perto da maior.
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

/// Reordena os triângulos de `geo` por grupo (estável) e devolve as faixas. Os vértices não mudam.
pub fn agrupar(geo: &mut Geometry) -> Faces {
    // Negativas (pares) guardam o maior plano; positivas, o menor.
    let mut plano = [f32::NEG_INFINITY, f32::INFINITY, f32::NEG_INFINITY, f32::INFINITY, f32::NEG_INFINITY, f32::INFINITY];
    let mut conta = [0u32; GRUPOS];
    let tris = geo.indices.len() / 3;
    let mut de = Vec::with_capacity(tris);
    for t in geo.indices.chunks_exact(3) {
        let p = |i: u32| geo.vertices[i as usize].pos;
        let (g, coord) = grupo(p(t[0]), p(t[1]), p(t[2]));
        if g != SEM_EIXO {
            // Positivas (ímpares): o menor plano; negativas: o maior.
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

    /// Cubo unitário em `o` com as faces anti-horárias vistas de fora (a convenção do terreno).
    fn cubo(geo: &mut Geometry, o: [f32; 3]) {
        let [x, y, z] = o;
        let faces = [
            [[x, y, z], [x + 1.0, y, z], [x + 1.0, y, z + 1.0], [x, y, z + 1.0]],                         // baixo
            [[x, y + 1.0, z], [x, y + 1.0, z + 1.0], [x + 1.0, y + 1.0, z + 1.0], [x + 1.0, y + 1.0, z]], // cima
            [[x, y, z], [x, y + 1.0, z], [x + 1.0, y + 1.0, z], [x + 1.0, y, z]],                         // norte
            [[x, y, z + 1.0], [x + 1.0, y, z + 1.0], [x + 1.0, y + 1.0, z + 1.0], [x, y + 1.0, z + 1.0]], // sul
            [[x, y, z], [x, y, z + 1.0], [x, y + 1.0, z + 1.0], [x, y + 1.0, z]],                         // oeste
            [[x + 1.0, y, z], [x + 1.0, y + 1.0, z], [x + 1.0, y + 1.0, z + 1.0], [x + 1.0, y, z + 1.0]], // leste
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
        // As normais dos grupos batem com as direções do mesher (DIRS).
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
        // Acima, ao sul e a leste: cima, sul e leste.
        let olho = [5.0, 5.0, 5.0];
        let vis: Vec<usize> = (0..6).filter(|&g| f.visivel(g, olho)).collect();
        assert_eq!(vis, vec![1, 3, 5]);
        // Encostado na face de cima (dentro da folga): ela ainda conta como visível.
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
        // Olho entre dois cubos afastados: todas as direções têm faces de frente, uma faixa só com tudo.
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
        // Duas faces de cima coplanares (a segunda por cima, como a camada da grama) e um quad em X de planta.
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
        // Cima: a camada de baixo antes da de cima, como na malha original.
        assert_eq!(&geo.indices[..12], &antes[6..18]);
        assert_eq!(&geo.indices[12..], &antes[..6]);
        // Olho embaixo: o grupo de cima some, o quad em X continua.
        let mut fx = Vec::new();
        f.faixas([0.5, -3.0, 0.5], |a, n| fx.push((a, n)));
        assert_eq!(fx, vec![(12, 6)]);
    }

    /// A convenção da malha de verdade: uma pedra sozinha tem cada face no grupo da sua direção, com o plano dela.
    /// A garantia que importa: nenhum triângulo de frente para o olho fica fora das faixas. Vale para a malha
    /// de verdade (blocos variados, com o sentido dos cantos que o mesher usa) e olhos em volta e dentro dela.
    #[test]
    fn faixas_nunca_pulam_triangulo_de_frente_na_malha_real() {
        let t = crate::blocks::BlockTable::new();
        let mut p = crate::mesh::Padded::new(0xF0);
        // Pedra, folhas, laje, escada, tocha, grama alta, cerca e vidro.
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
        // Triângulo de área zero vai para o grupo sempre desenhado.
        geo.quad_fixed([[1.0, 1.0, 1.0]; 4].map(v));
        let f = agrupar(&mut geo);
        assert_eq!(f.conta[SEM_EIXO], 6);
    }
}
