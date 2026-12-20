//! Visibility graph of a 16x16x16 section (the game's `VisGraph` and `SetVisibility`).
//!
//! An air path connects two faces of the section; `RenderGlobal.setupTerrain` only
//! crosses a section through connected face pairs, so sections hidden behind
//! a whole block do not enter the draw list. Faces in `EnumFacing` order.

use std::collections::VecDeque;

use crate::blocks::BlockTable;

pub const DOWN: usize = 0;
pub const UP: usize = 1;
pub const NORTH: usize = 2;
pub const SOUTH: usize = 3;
pub const WEST: usize = 4;
pub const EAST: usize = 5;

/// Opposite face: the pairs are 0-1 (down, up), 2-3 (north, south) and 4-5 (west, east).
#[inline]
pub fn opposite(face: usize) -> usize {
    face ^ 1
}

/// Block that blocks the view in the graph: full opaque cube (`isOpaqueCube`).
#[inline]
pub fn is_opaque(t: &BlockTable, state: u16) -> bool {
    t.get(state).full_opaque
}

/// Connected face pairs (6x6 bits, `SetVisibility`): bit `a + b * 6` holds for the pair (a, b).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SetVisibility(u64);

impl SetVisibility {
    /// All pairs connected, or none (`setAllVisible`).
    pub fn all(visible: bool) -> Self {
        Self(if visible { (1 << 36) - 1 } else { 0 })
    }

    /// Turns the pair (a, b) on or off in both directions.
    pub fn set(&mut self, a: usize, b: usize, visible: bool) {
        self.put(a + b * 6, visible);
        self.put(b + a * 6, visible);
    }

    fn put(&mut self, bit: usize, on: bool) {
        if on {
            self.0 |= 1 << bit;
        } else {
            self.0 &= !(1 << bit);
        }
    }

    /// Connects all the pairs of `faces` (bit mask), including each face with itself (`setManyVisible`).
    pub fn set_many(&mut self, faces: u8) {
        for a in 0..6 {
            for b in 0..6 {
                if faces >> a & 1 != 0 && faces >> b & 1 != 0 {
                    self.set(a, b, true);
                }
            }
        }
    }

    pub fn is_visible(&self, a: usize, b: usize) -> bool {
        self.0 >> (a + b * 6) & 1 != 0
    }
}

/// Opaque blocks of a section and the flood fill through the air, like the game's `VisGraph`.
pub struct VisGraph {
    /// Opaque or already visited (the game's `BitSet`). Index = x | z << 4 | y << 8.
    seen: Vec<bool>,
    opaque: usize,
}

/// Index of a local block (x, y, z in 0..16), with the same layout as the game.
#[inline]
fn index(x: i32, y: i32, z: i32) -> usize {
    (x | z << 4 | y << 8) as usize
}

/// Faces of the section on which the block (index) lies on the edge.
fn edge_faces(i: usize) -> u8 {
    let (x, y, z) = (i & 15, i >> 8 & 15, i >> 4 & 15);
    let mut f = 0;
    if x == 0 {
        f |= 1 << WEST;
    } else if x == 15 {
        f |= 1 << EAST;
    }
    if y == 0 {
        f |= 1 << DOWN;
    } else if y == 15 {
        f |= 1 << UP;
    }
    if z == 0 {
        f |= 1 << NORTH;
    } else if z == 15 {
        f |= 1 << SOUTH;
    }
    f
}

/// Block's neighbor through the face, inside the section (`None` on the edge).
fn neighbor(i: usize, face: usize) -> Option<usize> {
    let (x, y, z) = (i & 15, i >> 8 & 15, i >> 4 & 15);
    match face {
        DOWN => (y > 0).then(|| i - 256),
        UP => (y < 15).then(|| i + 256),
        NORTH => (z > 0).then(|| i - 16),
        SOUTH => (z < 15).then(|| i + 16),
        WEST => (x > 0).then(|| i - 1),
        _ => (x < 15).then(|| i + 1),
    }
}

/// Indices of the edge blocks, in the game's order (x, then y, then z).
fn boundary() -> impl Iterator<Item = usize> {
    (0..16)
        .flat_map(|x| (0..16).flat_map(move |y| (0..16).map(move |z| (x, y, z))))
        .filter(|&(x, y, z)| [x, y, z].iter().any(|&c| c == 0 || c == 15))
        .map(|(x, y, z)| index(x, y, z))
}

impl VisGraph {
    pub fn new() -> Self {
        Self { seen: vec![false; 4096], opaque: 0 }
    }

    /// Marks the local block (x, y, z) as opaque (`func_178606_a`).
    pub fn set_opaque(&mut self, x: i32, y: i32, z: i32) {
        let i = index(x, y, z);
        if !self.seen[i] {
            self.seen[i] = true;
            self.opaque += 1;
        }
    }

    /// Visibility between faces (`computeVisibility`). With fewer than 256 opaque blocks, everything is visible.
    pub fn compute_visibility(&mut self) -> SetVisibility {
        if self.opaque < 256 {
            return SetVisibility::all(true);
        }
        if self.opaque == 4096 {
            return SetVisibility::all(false);
        }
        let mut out = SetVisibility::default();
        for i in boundary() {
            if !self.seen[i] {
                let faces = self.flood(i);
                out.set_many(faces);
            }
        }
        out
    }

    /// Faces the air reaches from block (x, y, z) (`func_178609_b`), even if the block is opaque.
    pub fn facings_from(&mut self, x: i32, y: i32, z: i32) -> u8 {
        self.flood(index(x, y, z))
    }

    /// Breadth-first flood fill from `start`, through the unvisited blocks (`func_178604_a`).
    fn flood(&mut self, start: usize) -> u8 {
        let mut faces = 0u8;
        let mut queue = VecDeque::from([start]);
        self.seen[start] = true;
        while let Some(i) = queue.pop_front() {
            faces |= edge_faces(i);
            for face in 0..6 {
                if let Some(n) = neighbor(i, face) {
                    if !self.seen[n] {
                        self.seen[n] = true;
                        queue.push_back(n);
                    }
                }
            }
        }
        faces
    }
}

impl Default for VisGraph {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Wall of 256 opaque blocks on the x = 8 plane: splits the section into a west side and an east side.
    fn wall() -> VisGraph {
        let mut g = VisGraph::new();
        for y in 0..16 {
            for z in 0..16 {
                g.set_opaque(8, y, z);
            }
        }
        g
    }

    #[test]
    fn parede_separa_o_lado_oeste_do_leste() {
        let v = wall().compute_visibility();
        // Each side connects its own faces (including with down, up, north and south, which both touch).
        assert!(v.is_visible(WEST, WEST) && v.is_visible(WEST, UP) && v.is_visible(WEST, SOUTH));
        assert!(v.is_visible(EAST, EAST) && v.is_visible(EAST, NORTH) && v.is_visible(EAST, DOWN));
        assert!(!v.is_visible(WEST, EAST), "a parede corta o caminho entre oeste e leste");
    }

    #[test]
    fn faces_a_partir_do_olho() {
        let mut g = wall();
        let oeste = 1 << WEST | 1 << UP | 1 << DOWN | 1 << NORTH | 1 << SOUTH;
        assert_eq!(g.facings_from(2, 5, 5), oeste);
        let mut g = wall();
        let leste = 1 << EAST | 1 << UP | 1 << DOWN | 1 << NORTH | 1 << SOUTH;
        assert_eq!(g.facings_from(12, 5, 5), leste);
    }

    #[test]
    fn poucos_opacos_deixam_tudo_visivel() {
        let mut g = VisGraph::new();
        g.set_opaque(3, 3, 3);
        assert_eq!(g.compute_visibility(), SetVisibility::all(true));
    }

    #[test]
    fn bolsao_fechado_nao_liga_faces() {
        // Everything opaque except two blocks in the middle: the air does not reach the edge.
        let mut g = VisGraph::new();
        for i in 0..4096 {
            let (x, y, z) = (i & 15, i >> 8 & 15, i >> 4 & 15);
            if !((x == 5 || x == 6) && y == 5 && z == 5) {
                g.set_opaque(x, y, z);
            }
        }
        assert_eq!(g.compute_visibility(), SetVisibility::default());
    }

    #[test]
    fn cheia_de_opacos_nao_liga_nada() {
        let mut g = VisGraph::new();
        for y in 0..16 {
            for z in 0..16 {
                for x in 0..16 {
                    g.set_opaque(x, y, z);
                }
            }
        }
        assert_eq!(g.compute_visibility(), SetVisibility::all(false));
    }
}
