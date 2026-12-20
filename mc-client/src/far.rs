//! "LOD distance" option (not in the original game): the columns the client receives become summaries
//! (`FarColumn`), stored on disk per server and dimension, and the simplified terrain made from them is drawn
//! beyond the render distance. On a server only what has already been received shows up.
//!
//! Disk: `<data>/lod/<server>/<dimension>/r.<x>.<z>.bin`, a region of 32 x 32 compressed columns.

use std::collections::{HashMap, HashSet};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};

use mc_render::Renderer;
use mc_world::blocks::BlockTable;
use mc_world::chunk::Column;
use mc_world::lod::{mesh_far_tile, FarColumn, FarMesh, FAR_COLUMN_BYTES, FAR_TILE};
use mc_world::World;

type Col = (i32, i32);

const REGION: i32 = 32;
/// Version 2: vertical spans, water and canopy per column (version 1 regions are ignored).
const MAGIC: &[u8; 8] = b"LZLOD\x002\x00";
/// Columns sent to be summarized and far blocks requested per frame.
const SUMMARIZE_BUDGET: usize = 32;
const MESH_BUDGET: usize = 6;
const SAVE_EVERY: Duration = Duration::from_secs(30);

enum Done {
    Region { world: u32, key: Col, cols: Vec<(Col, FarColumn)> },
    Tile { world: u32, key: Col, want: (i32, u32), mesh: FarMesh },
    Summary { world: u32, key: Col, col: FarColumn },
}

pub struct Far {
    /// Folder of the current world (server + dimension); `None` without a world.
    dir: Option<PathBuf>,
    /// Changes on every world switch: results from old jobs are discarded.
    world: u32,
    cols: HashMap<Col, Arc<FarColumn>>,
    /// World columns that changed and have not been summarized yet.
    pending: HashSet<Col>,
    /// Regions requested from disk and those that already came back.
    requested: HashSet<Col>,
    loaded: HashSet<Col>,
    /// Regions with new columns to write.
    dirty: HashSet<Col>,
    /// Far blocks on the GPU: (step, data revision).
    tiles: HashMap<Col, (i32, u32)>,
    rev: HashMap<Col, u32>,
    in_flight: HashSet<Col>,
    tx: mpsc::Sender<Done>,
    rx: mpsc::Receiver<Done>,
    last_save: Instant,
    /// Last sweep of the blocks (player column, range, render distance) and whether anything changed since.
    scanned: Option<(Col, i32, i32)>,
    changed: bool,
    last_scan: Instant,
    active: bool,
}

impl Default for Far {
    fn default() -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            dir: None,
            world: 0,
            cols: HashMap::new(),
            pending: HashSet::new(),
            requested: HashSet::new(),
            loaded: HashSet::new(),
            dirty: HashSet::new(),
            tiles: HashMap::new(),
            rev: HashMap::new(),
            in_flight: HashSet::new(),
            tx,
            rx,
            last_save: Instant::now(),
            scanned: None,
            changed: false,
            last_scan: Instant::now(),
            active: false,
        }
    }
}

fn region_of(c: Col) -> Col {
    (c.0.div_euclid(REGION), c.1.div_euclid(REGION))
}

fn tile_of(c: Col) -> Col {
    (c.0.div_euclid(FAR_TILE), c.1.div_euclid(FAR_TILE))
}

/// World folder: server address (safe name) and `<dimension>_<x>_<z>` of the spawn point.
pub fn world_dir(base: &Path, server: &str, dimension: i32, spawn: (i32, i32)) -> PathBuf {
    let name: String = server.trim().to_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() || c == '.' || c == '-' { c } else { '_' }).collect();
    let name = if name.is_empty() { "_".to_string() } else { name };
    base.join("lod").join(name).join(format!("{dimension}_{}_{}", spawn.0, spawn.1))
}

fn region_path(dir: &Path, r: Col) -> PathBuf {
    dir.join(format!("r.{}.{}.bin", r.0, r.1))
}

fn read_region(path: &Path, r: Col) -> Vec<(Col, FarColumn)> {
    let mut out = Vec::new();
    let Ok(raw) = std::fs::read(path) else { return out };
    let mut data = Vec::new();
    if flate2::read::ZlibDecoder::new(&raw[..]).read_to_end(&mut data).is_err() || !data.starts_with(MAGIC) {
        return out;
    }
    let present = &data[MAGIC.len()..];
    if present.len() < 1024 {
        return out;
    }
    let mut at = MAGIC.len() + 1024;
    for (i, &p) in present[..1024].iter().enumerate() {
        if p == 0 {
            continue;
        }
        let Some(c) = data.get(at..at + FAR_COLUMN_BYTES).and_then(FarColumn::from_bytes) else { break };
        at += FAR_COLUMN_BYTES;
        out.push(((r.0 * REGION + i as i32 % REGION, r.1 * REGION + i as i32 / REGION), c));
    }
    out
}

fn write_region(path: &Path, r: Col, cols: &[(Col, Arc<FarColumn>)]) -> std::io::Result<()> {
    let mut slots: Vec<Option<&FarColumn>> = vec![None; 1024];
    for (c, col) in cols {
        let (x, z) = (c.0 - r.0 * REGION, c.1 - r.1 * REGION);
        slots[(z * REGION + x) as usize] = Some(col);
    }
    let mut data = MAGIC.to_vec();
    data.extend(slots.iter().map(|s| s.is_some() as u8));
    for c in slots.iter().flatten() {
        c.to_bytes(&mut data);
    }
    let mut enc = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::fast());
    enc.write_all(&data)?;
    let bytes = enc.finish()?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, bytes)?;
    mc_world::replace::replace_file(&tmp, path)
}

impl Far {
    /// World switch (join, change dimension, leave): writes what is missing and forgets the rest.
    pub fn set_world(&mut self, dir: Option<PathBuf>, renderer: Option<&mut Renderer>) {
        if self.dir == dir && dir.is_some() {
            return;
        }
        self.save(false);
        let (tx, rx) = (self.tx.clone(), std::mem::replace(&mut self.rx, mpsc::channel().1));
        *self = Self { dir, world: self.world.wrapping_add(1), tx, rx, ..Default::default() };
        if let Some(r) = renderer {
            r.clear_far();
        }
    }

    /// The world column changed (arrived, received a block): the summary is rebuilt on the next `update`.
    pub fn column_changed(&mut self, cx: i32, cz: i32) {
        if self.active {
            self.pending.insert((cx, cz));
        }
    }

    pub fn active(&self) -> bool {
        self.active
    }

    pub fn tile_count(&self) -> usize {
        self.tiles.len()
    }

    fn touch(&mut self, c: Col) {
        let mut seen = [(i32::MAX, i32::MAX); 9];
        let mut n = 0;
        // A block's walls use the neighboring columns: the surrounding blocks change too.
        for dz in -1..=1 {
            for dx in -1..=1 {
                let t = tile_of((c.0 + dx, c.1 + dz));
                if !seen[..n].contains(&t) {
                    seen[n] = t;
                    n += 1;
                    *self.rev.entry(t).or_insert(0) += 1;
                }
            }
        }
        self.changed = true;
    }

    /// Writes the dirty regions already read from disk (the others are requested and written later, without losing the old one).
    pub fn save(&mut self, wait: bool) {
        self.last_save = Instant::now();
        let Some(dir) = self.dir.clone() else { return };
        let mut jobs = Vec::new();
        let dirty: Vec<Col> = self.dirty.iter().copied().collect();
        for r in dirty {
            if !self.loaded.contains(&r) && region_path(&dir, r).exists() {
                self.request(r);
                continue;
            }
            self.dirty.remove(&r);
            let cols: Vec<(Col, Arc<FarColumn>)> = (0..REGION * REGION)
                .filter_map(|i| {
                    let c = (r.0 * REGION + i % REGION, r.1 * REGION + i / REGION);
                    self.cols.get(&c).map(|col| (c, col.clone()))
                })
                .collect();
            jobs.push((region_path(&dir, r), r, cols));
        }
        if jobs.is_empty() {
            return;
        }
        let run = move || {
            for (path, r, cols) in jobs {
                if let Err(e) = write_region(&path, r, &cols) {
                    eprintln!("LOD: não gravei {}: {e}", path.display());
                }
            }
        };
        if wait {
            run();
        } else {
            std::thread::spawn(run);
        }
    }

    fn request(&mut self, r: Col) {
        let Some(dir) = &self.dir else { return };
        if !self.requested.insert(r) {
            return;
        }
        let (path, tx, world) = (region_path(dir, r), self.tx.clone(), self.world);
        rayon::spawn(move || {
            let cols = read_region(&path, r);
            let _ = tx.send(Done::Region { world, key: r, cols });
        });
    }

    /// One step per frame: summarizes new columns, reads regions, builds and sends far blocks.
    /// `distance` and `render` in chunks; `distance` 0 turns it off (and deletes the blocks from the GPU).
    pub fn update(&mut self, world: &World, table: &Arc<BlockTable>, pc: Col, distance: i32, render: i32, mut renderer: Option<&mut Renderer>) {
        if distance <= 0 || self.dir.is_none() {
            if self.active {
                self.save(false);
                self.active = false;
                self.tiles.clear();
                self.scanned = None;
                if let Some(r) = renderer.as_deref_mut() {
                    r.clear_far();
                }
            }
            return;
        }
        if !self.active {
            // Just turned on: everything already loaded goes in.
            self.active = true;
            self.pending.extend(world.columns.keys().copied());
        }
        // 1. Summaries of the world columns.
        // The sweep is of the whole column: it goes to the workers with a copy of the sections.
        let take: Vec<Col> = self.pending.iter().copied().take(SUMMARIZE_BUDGET).collect();
        for c in take {
            self.pending.remove(&c);
            let Some(col) = world.columns.get(&c) else { continue };
            let copy = Column { sections: col.sections.clone(), biomes: col.biomes.clone() };
            let (tx, table, w) = (self.tx.clone(), table.clone(), self.world);
            rayon::spawn(move || {
                let _ = tx.send(Done::Summary { world: w, key: c, col: FarColumn::summarize(&copy, &table) });
            });
        }
        // 2. Disk regions within range.
        let rr = distance / REGION + 1;
        let pr = region_of(pc);
        for dz in -rr..=rr {
            for dx in -rr..=rr {
                self.request((pr.0 + dx, pr.1 + dz));
            }
        }
        // 3. Resultados.
        while let Ok(d) = self.rx.try_recv() {
            match d {
                Done::Region { world: w, key, cols } if w == self.world => {
                    self.loaded.insert(key);
                    for (c, col) in cols {
                        // What came from the server in this session is worth more than the disk.
                        if !self.cols.contains_key(&c) {
                            self.cols.insert(c, Arc::new(col));
                            self.touch(c);
                        }
                    }
                }
                Done::Summary { world: w, key, col } if w == self.world => {
                    if self.cols.get(&key).is_some_and(|old| **old == col) {
                        continue;
                    }
                    self.cols.insert(key, Arc::new(col));
                    self.dirty.insert(region_of(key));
                    self.touch(key);
                }
                Done::Tile { world: w, key, want, mesh } if w == self.world => {
                    self.in_flight.remove(&key);
                    if let Some(r) = renderer.as_deref_mut() {
                        r.upload_far(key, &mesh.opaque, &mesh.translucent);
                    }
                    self.tiles.insert(key, want);
                    self.changed = true;
                }
                _ => {}
            }
        }
        // 4. Blocks that are missing or changed (sweep when the player changes column or every 1/4 s with changes).
        let scan_key = (pc, distance, render);
        if self.scanned == Some(scan_key) && !(self.changed && self.last_scan.elapsed() >= Duration::from_millis(250)) {
            self.maybe_save();
            return;
        }
        self.scanned = Some(scan_key);
        self.changed = false;
        self.last_scan = Instant::now();
        let pt = tile_of(pc);
        let tr = distance / FAR_TILE + 2;
        let mut wanted: HashSet<Col> = HashSet::new();
        let mut jobs: Vec<(i64, Col, (i32, u32))> = Vec::new();
        for tz in pt.1 - tr..=pt.1 + tr {
            for tx in pt.0 - tr..=pt.0 + tr {
                let key = (tx, tz);
                let (c0x, c0z) = (tx * FAR_TILE, tz * FAR_TILE);
                // Distance (in chunks) from the column closest to the block to the player.
                let nx = pc.0.clamp(c0x, c0x + FAR_TILE - 1) - pc.0;
                let nz = pc.1.clamp(c0z, c0z + FAR_TILE - 1) - pc.1;
                if nx * nx + nz * nz > distance * distance {
                    continue;
                }
                // Block entirely inside the near terrain (loaded and in the circle), and also the surrounding columns (the
                // edge walls come from the inner blocks): nothing to draw.
                let mut all_near = true;
                let mut any = false;
                for z in c0z - 1..=c0z + FAR_TILE {
                    for x in c0x - 1..=c0x + FAR_TILE {
                        let inside = (c0x..c0x + FAR_TILE).contains(&x) && (c0z..c0z + FAR_TILE).contains(&z);
                        any |= inside && self.cols.contains_key(&(x, z));
                        let (dx, dz) = (x - pc.0, z - pc.1);
                        all_near &= dx * dx + dz * dz <= render * render && world.columns.contains_key(&(x, z));
                    }
                }
                if !any || all_near {
                    continue;
                }
                wanted.insert(key);
                let fx = (pc.0 - (c0x + FAR_TILE / 2)) as i64;
                let fz = (pc.1 - (c0z + FAR_TILE / 2)) as i64;
                let d2 = fx * fx + fz * fz;
                // 1-block cells nearby (where the server sends few chunks, the far terrain starts right against
                // the near one), larger with the distance from the column closest to the block.
                let near2 = nx * nx + nz * nz;
                let step = match near2 {
                    0..=64 => 1,
                    65..=256 => 2,
                    257..=1024 => 4,
                    _ => 8,
                };
                let want = (step, self.rev.get(&key).copied().unwrap_or(0));
                if self.tiles.get(&key) != Some(&want) && !self.in_flight.contains(&key) {
                    jobs.push((d2, key, want));
                }
            }
        }
        let gone: Vec<Col> = self.tiles.keys().filter(|k| !wanted.contains(k)).copied().collect();
        for k in gone {
            self.tiles.remove(&k);
            if let Some(r) = renderer.as_deref_mut() {
                r.remove_far(k);
            }
        }
        jobs.sort_by_key(|j| j.0);
        if jobs.len() > MESH_BUDGET {
            // Work is left over: the next sweep does not wait for the player to move.
            self.changed = true;
            self.last_scan = Instant::now() - Duration::from_millis(250);
        }
        for (_, key, want) in jobs.into_iter().take(MESH_BUDGET) {
            let (c0x, c0z) = (key.0 * FAR_TILE, key.1 * FAR_TILE);
            let mut part: HashMap<Col, Arc<FarColumn>> = HashMap::new();
            for z in c0z - 1..=c0z + FAR_TILE {
                for x in c0x - 1..=c0x + FAR_TILE {
                    if let Some(c) = self.cols.get(&(x, z)) {
                        part.insert((x, z), c.clone());
                    }
                }
            }
            self.in_flight.insert(key);
            let (tx, table, w) = (self.tx.clone(), table.clone(), self.world);
            rayon::spawn(move || {
                let get = |x: i32, z: i32| part.get(&(x, z)).map(|c| &**c);
                let mesh = mesh_far_tile(c0x, c0z, want.0, &table, &get);
                let _ = tx.send(Done::Tile { world: w, key, want, mesh });
            });
        }
        self.maybe_save();
    }

    fn maybe_save(&mut self) {
        if !self.dirty.is_empty() && self.last_save.elapsed() >= SAVE_EVERY {
            self.save(false);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn regiao_ida_e_volta_no_disco() {
        let dir = std::env::temp_dir().join(format!("mine-rs-lod-teste-{}", std::process::id()));
        let mut a = FarColumn::default();
        a.cells[3].n = 1;
        a.cells[3].spans[0] = mc_world::lod::Span { bottom: 70, top: 77, top_state: 1 << 4, fill_state: 1 << 4 };
        let mut b = FarColumn::default();
        b.cells[255].water = 12;
        let r = (-1, 2);
        let cols = vec![((-32, 64), Arc::new(a.clone())), ((-1, 95), Arc::new(b.clone()))];
        let path = region_path(&dir, r);
        write_region(&path, r, &cols).unwrap();
        let mut back = read_region(&path, r);
        back.sort_by_key(|(c, _)| *c);
        assert_eq!(back, vec![((-32, 64), a.clone()), ((-1, 95), b)]);
        // Second write over the same file (on Windows a plain rename fails).
        a.cells[3].n = 2;
        let cols2 = vec![((-32, 64), Arc::new(a.clone()))];
        write_region(&path, r, &cols2).unwrap();
        assert_eq!(read_region(&path, r), vec![((-32, 64), a)]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn pasta_por_servidor_e_dimensao() {
        let p = world_dir(Path::new("/x"), "Play.Example.com:25565", -1, (12, -340));
        assert_eq!(p, PathBuf::from("/x/lod/play.example.com_25565/-1_12_-340"));
    }
}
