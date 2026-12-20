//! Which sections to draw, like the game's `RenderGlobal.setupTerrain`: a BFS
//! from the eye's section that only passes through faces connected by air
//! (`SetVisibility`), inside the frustum and the draw range.
//!
//! A section with no entry in `vis` (no mesh yet, or no blocks) counts as fully
//! visible, so nothing vanishes while the mesh has not arrived. The game's `setupTerrain`
//! treats sections without a mesh the same way when they are air.

use std::collections::{HashMap, VecDeque};

use glam::{Vec3, Vec4};
use mc_render::{aabb_visible, Camera, SectionSet};
use mc_world::blocks::BlockTable;
use mc_world::visgraph::{is_opaque, opposite, SetVisibility, VisGraph, NORTH};
use mc_world::World;

type Key = (i32, i32, i32);

/// Step of each face, in `EnumFacing` order (down, up, north, south, west, east).
const STEP: [[i32; 3]; 6] = [[0, -1, 0], [0, 1, 0], [0, 0, -1], [0, 0, 1], [-1, 0, 0], [1, 0, 0]];

/// What the BFS reads from the client scene.
pub struct Scene<'a> {
    pub world: &'a World,
    /// Visibility of the sections with a mesh (`MeshData::visibility`).
    pub vis: &'a HashMap<Key, SetVisibility>,
    pub table: &'a BlockTable,
    pub cam: &'a Camera,
    /// Camera frustum planes (`Renderer::cam_planes`).
    pub planes: [Vec4; 5],
    /// `thirdPersonView == 2`: the game flips the look direction when choosing the face that leaves the list.
    pub rear_view: bool,
    /// Spectator: with the eye inside an opaque block, the BFS stops using visibility.
    pub spectator: bool,
}

/// Queue item: the section, the face it entered through (`None` in the seed) and the faces already used on the path.
struct Entry {
    key: Key,
    from: Option<usize>,
    path: u8,
}

fn center(k: Key) -> Vec3 {
    Vec3::new(k.0 as f32 * 16.0 + 8.0, k.1 as f32 * 16.0 + 8.0, k.2 as f32 * 16.0 + 8.0)
}

/// `EnumFacing.getFacingFromVector`: the face with the largest dot product (a tie goes to the first).
fn facing_from(v: Vec3) -> usize {
    let mut best = NORTH;
    let mut best_dot = f32::from_bits(1);
    for (face, d) in STEP.iter().enumerate() {
        let dot = v.x * d[0] as f32 + v.y * d[1] as f32 + v.z * d[2] as f32;
        if dot > best_dot {
            best_dot = dot;
            best = face;
        }
    }
    best
}

/// Section visibility graph, read from the world (`RenderChunk.rebuildChunk`).
/// Reads the section directly (without looking up the column for every block); a missing section is just air.
fn section_graph(sc: &Scene, key: Key) -> VisGraph {
    let mut g = VisGraph::new();
    let Some(sec) = sc.world.columns.get(&(key.0, key.2)).and_then(|c| c.sections.get(key.1 as usize)).and_then(|s| s.as_ref()) else { return g };
    for y in 0..16 {
        for z in 0..16 {
            for x in 0..16 {
                if is_opaque(sc.table, sec.blocks[mc_world::chunk::Section::index(x, y, z)]) {
                    g.set_opaque(x, y, z);
                }
            }
        }
    }
    g
}

/// Sections to draw (`renderInfos` of `setupTerrain`), already with the frustum and range check.
/// All on a grid around the camera (no hash): loaded columns are read once per frame.
pub fn visible_sections(sc: &Scene) -> SectionSet {
    let cam = sc.cam;
    // The same range `render` uses to draw: the BFS is never shorter than the drawing.
    let max_d2 = (cam.view_distance + 24.0).powi(2);
    let in_range = |k: Key| {
        let d = center(k) - cam.eye;
        d.x * d.x + d.z * d.z <= max_d2
    };
    let in_frustum = |k: Key| aabb_visible(&sc.planes, center(k) - Vec3::splat(8.0), center(k) + Vec3::splat(8.0));
    let vis_of = |k: Key| sc.vis.get(&k).copied().unwrap_or(SetVisibility::all(true));

    let eye = cam.eye.floor();
    let (ex, ey, ez) = (eye.x as i32, eye.y as i32, eye.z as i32);
    let start: Key = (ex >> 4, ey >> 4, ez >> 4);
    // The grid covers the whole range (section center up to view + 24 from the eye).
    let r = ((cam.view_distance + 24.0) / 16.0).ceil() as i32 + 2;
    let mut out = SectionSet::new(start.0, start.2, r);
    let mut marked = SectionSet::new(start.0, start.2, r);
    let (x0, z0, w) = out.bounds();
    let mut columns = vec![false; (w * w) as usize];
    for dx in 0..w {
        for dz in 0..w {
            columns[(dx * w + dz) as usize] = sc.world.columns.contains_key(&(x0 + dx, z0 + dz));
        }
    }
    let loaded = |k: Key| (0..16).contains(&k.1) && out.column(k.0, k.2).is_some_and(|c| columns[c]);
    let mut queue: VecDeque<Entry> = VecDeque::new();
    // `renderChunksMany` is on by default in the game.
    let mut many = true;

    if loaded(start) {
        let mut g = section_graph(sc, start);
        let mut faces = g.facings_from(ex & 15, ey & 15, ez & 15);
        if faces.count_ones() == 1 {
            let look = if sc.rear_view { -cam.forward() } else { cam.forward() };
            faces &= !(1 << opposite(facing_from(look)));
        }
        if faces == 0 && !sc.spectator {
            // Eye in a closed cave: only its own section.
            let mut only = out;
            only.insert(start);
            return only;
        }
        if sc.spectator && is_opaque(sc.table, sc.world.block(ex, ey, ez)) {
            many = false;
        }
        marked.insert(start);
        queue.push_back(Entry { key: start, from: None, path: 0 });
    } else {
        // Eye section without data: seed in all columns on the top (or bottom) row, like the game.
        let row = if ey > 0 { 15 } else { 0 };
        let mut seeds: Vec<Key> = sc.world.columns.keys().map(|&(cx, cz)| (cx, row, cz)).filter(|&k| in_range(k) && in_frustum(k) && loaded(k)).collect();
        seeds.sort();
        for k in seeds {
            marked.insert(k);
            queue.push_back(Entry { key: k, from: None, path: 0 });
        }
    }

    let mut found = Vec::new();
    while let Some(e) = queue.pop_front() {
        found.push(e.key);
        // The section's visibility is read once, not per face.
        let vis = (many && e.from.is_some()).then(|| vis_of(e.key));
        for face in 0..6 {
            // No going back along the path: the face opposite to one already used does not enter.
            if many && e.path & (1 << opposite(face)) != 0 {
                continue;
            }
            // Only leaves through the face the section connects to the entry one.
            if let (Some(v), Some(from)) = (vis, e.from) {
                if !v.is_visible(opposite(from), face) {
                    continue;
                }
            }
            let s = STEP[face];
            let n: Key = (e.key.0 + s[0], e.key.1 + s[1], e.key.2 + s[2]);
            if !loaded(n) || !in_range(n) || !marked.insert(n) || !in_frustum(n) {
                continue;
            }
            queue.push_back(Entry { key: n, from: Some(face), path: e.path | 1 << face });
        }
    }
    for k in found {
        out.insert(k);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use mc_world::chunk::Section;
    use mc_world::ChunkData;

    fn stone(pocket: bool) -> Box<Section> {
        let mut s = Box::new(Section::empty(true));
        for b in s.blocks.iter_mut() {
            *b = 1 << 4;
        }
        if pocket {
            // Pocket of two air blocks in the middle: does not reach the section edge.
            s.blocks[Section::index(5, 5, 5)] = 0;
            s.blocks[Section::index(6, 5, 5)] = 0;
        }
        s
    }

    /// Loaded column of only air: one empty section (with none, `apply` would unload the column).
    fn air_column(w: &mut World, cx: i32, cz: i32) {
        w.apply(ChunkData { x: cx, z: cz, full: true, mask: 1, sections: vec![(0, Box::new(Section::empty(true)))], biomes: None });
    }

    fn cam(eye: Vec3) -> Camera {
        Camera { eye, yaw: 0.0, pitch: 0.0, fov_deg: 70.0, view_distance: 64.0, view: None, sky_view: None }
    }

    /// Columns (0,0) and (2,0) only air; (1,0) entirely stone. With the rest of the world not loaded,
    /// the x = 1 wall is the only path.
    fn wall_world() -> (World, HashMap<Key, SetVisibility>) {
        let mut w = World::new(true);
        air_column(&mut w, 0, 0);
        air_column(&mut w, 2, 0);
        let sections = (0..16).map(|y| (y, stone(false))).collect();
        w.apply(ChunkData { x: 1, z: 0, full: true, mask: 0xFFFF, sections, biomes: None });
        // Stone sections have null visibility; air ones have no entry (everything visible).
        let vis = (0..16).map(|y| ((1, y, 0), SetVisibility::default())).collect();
        (w, vis)
    }

    #[test]
    fn parede_de_pedra_bloqueia_a_passagem() {
        let (w, vis) = wall_world();
        let table = BlockTable::new();
        let c = cam(Vec3::new(4.5, 20.5, 8.5));
        let sc = Scene { world: &w, vis: &vis, table: &table, cam: &c, planes: [Vec4::W; 5], rear_view: false, spectator: false };
        let got = visible_sections(&sc);
        assert!(got.contains(&(0, 1, 0)), "a seção do olho sempre entra");
        assert!(got.contains(&(1, 1, 0)), "a parede entra na lista, mas não deixa passar");
        assert!(!got.contains(&(2, 1, 0)), "nada atrás da parede");
    }

    #[test]
    fn olho_em_bolsao_fechado_so_desenha_a_propria_secao() {
        let mut w = World::new(true);
        w.apply(ChunkData { x: 0, z: 0, full: true, mask: 1 << 1, sections: vec![(1, stone(true))], biomes: None });
        air_column(&mut w, 1, 0);
        let table = BlockTable::new();
        let vis = HashMap::new();
        // Eye in the pocket (block 5,5,5 of section (0,1,0)): no face reached, only the section.
        let c = cam(Vec3::new(5.5, 21.5, 5.5));
        let sc = Scene { world: &w, vis: &vis, table: &table, cam: &c, planes: [Vec4::W; 5], rear_view: false, spectator: false };
        let got = visible_sections(&sc);
        assert!(got.len() == 1 && got.contains(&(0, 1, 0)));
    }

    #[test]
    fn seccao_sem_dados_e_toda_visivel() {
        // Loaded column with no section (air) and no entry in `vis`: the BFS goes through.
        let mut w = World::new(true);
        air_column(&mut w, 0, 0);
        air_column(&mut w, 1, 0);
        let table = BlockTable::new();
        let vis = HashMap::new();
        let c = cam(Vec3::new(4.5, 20.5, 8.5));
        let sc = Scene { world: &w, vis: &vis, table: &table, cam: &c, planes: [Vec4::W; 5], rear_view: false, spectator: false };
        let got = visible_sections(&sc);
        assert!(got.contains(&(1, 1, 0)));
        assert!(got.contains(&(1, 0, 0)));
    }
}
