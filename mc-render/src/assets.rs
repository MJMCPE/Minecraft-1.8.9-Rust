//! Reading the player's 1.8.9 jar and assembling the block atlas.

use image::RgbaImage;
use mc_world::mesh::ATLAS_COLS;

pub use crate::resources::Jar;

pub(crate) const TILE: u32 = 16;

/// Maximum size of an atlas tile (32 columns x 128 px = 4096 px on a side, 64 MiB).
pub const MAX_TILE: u32 = 128;

/// RGBA atlas with all mipmap levels (from the whole tile down to 1 px per texture).
pub struct AtlasImage {
    pub size: u32,
    /// Side of each tile in pixels (16 in the default game; 32, 64, 128 with HD packs).
    pub tile: u32,
    pub levels: Vec<Vec<u8>>,
}

fn missing_tile(tile: u32) -> RgbaImage {
    let half = (tile / 2).max(1);
    RgbaImage::from_fn(tile, tile, |x, y| {
        if (x / half + y / half) % 2 == 0 {
            image::Rgba([248, 0, 248, 255])
        } else {
            image::Rgba([0, 0, 0, 255])
        }
    })
}

/// Virtual texture "@path:x,y,w,h+x,y,w,h": cutouts of `textures/<path>.png`
/// stacked vertically (texture coordinates at 64 px wide), sampled at `tile` px.
fn virtual_tile(jar: &mut Jar, spec: &str, tile: u32) -> Option<RgbaImage> {
    let (path, rects) = spec.rsplit_once(':')?;
    let img = jar.texture(path)?;
    let k = img.width() as f32 / 64.0;
    let rects: Vec<[u32; 4]> = rects
        .split('+')
        .filter_map(|r| {
            let v: Vec<u32> = r.split(',').filter_map(|n| n.parse().ok()).collect();
            (v.len() == 4).then(|| [v[0], v[1], v[2], v[3]])
        })
        .collect();
    let total_h: u32 = rects.iter().map(|r| r[3]).sum::<u32>().max(1);
    let mut out = RgbaImage::new(tile, tile);
    for py in 0..tile {
        let mut sy = py as f32 * total_h as f32 / tile as f32;
        let mut rect = *rects.first()?;
        for r in &rects {
            if sy < r[3] as f32 {
                rect = *r;
                break;
            }
            sy -= r[3] as f32;
        }
        for px in 0..tile {
            let sx = rect[0] as f32 + px as f32 * rect[2] as f32 / tile as f32;
            let syy = rect[1] as f32 + sy;
            let p = img.get_pixel(((sx * k) as u32).min(img.width() - 1), ((syy * k) as u32).min(img.height() - 1));
            out.put_pixel(px, py, *p);
        }
    }
    Some(out)
}

/// A block's image as it came from the pack (without shrinking): animated strips become only the first
/// frame (the top square), and `virtual_tile` already comes out at `tile` px.
fn raw_tile(jar: &mut Jar, name: &str, tile: u32) -> Option<RgbaImage> {
    if let Some(spec) = name.strip_prefix('@') {
        return virtual_tile(jar, spec, tile);
    }
    let img = jar.texture(&format!("blocks/{name}"))?;
    let w = img.width().max(1);
    if img.height() > w {
        return Some(image::imageops::crop_imm(&img, 0, 0, w, w).to_image());
    }
    Some(img)
}

/// Brings the image to the tile size: nearest-neighbor upscaling (like the game's filter),
/// downscaling by average when the pack exceeds the atlas maximum.
fn fit_tile(img: RgbaImage, tile: u32) -> RgbaImage {
    let w = img.width().max(1);
    if w == tile && img.height() == tile {
        return img;
    }
    if w > tile {
        return image::imageops::resize(&img, tile, tile, image::imageops::FilterType::Triangle);
    }
    RgbaImage::from_fn(tile, tile, |x, y| *img.get_pixel(x * w / tile, (y * img.height().max(1) / tile).min(img.height() - 1)))
}

/// A block texture at the atlas size (`tile` px) by the name used in the block table.
pub fn block_tile(jar: &mut Jar, name: &str, tile: u32) -> Option<RgbaImage> {
    Some(fit_tile(raw_tile(jar, name, tile)?, tile))
}

/// Tile side for these `names`: the largest texture, in a power of 2 between 16 and `MAX_TILE`.
pub fn tile_size_for(jar: &mut Jar, names: &[String]) -> u32 {
    let widest = names
        .iter()
        .filter_map(|n| match n.strip_prefix('@') {
            // Virtual texture: the cutouts are at 64 px wide; each px is worth width/64 of the pack.
            Some(spec) => spec.rsplit_once(':').and_then(|(p, _)| jar.texture(p)).map(|i| (i.width() / 4).max(1)),
            None => jar.texture(&format!("blocks/{n}")).map(|i| i.width()),
        })
        .max()
        .unwrap_or(TILE);
    widest.next_power_of_two().clamp(TILE, MAX_TILE)
}

/// Builds the atlas with `names` (index = position in the vector). Also returns those that were missing.
pub fn build_atlas(jar: &mut Jar, names: &[String]) -> Result<(AtlasImage, Vec<String>), String> {
    let cols = ATLAS_COLS;
    if names.len() > (cols * cols) as usize {
        return Err(format!("{} texturas não cabem no atlas", names.len()));
    }
    let tile = tile_size_for(jar, names);
    let size = cols * tile;
    let mut base = vec![0u8; (size as usize) * (size as usize) * 4];
    let mut missing = Vec::new();
    for (i, name) in names.iter().enumerate() {
        let img = block_tile(jar, name, tile).unwrap_or_else(|| {
            missing.push(name.clone());
            missing_tile(tile)
        });
        let (cx, cy) = ((i as u32 % cols) * tile, (i as u32 / cols) * tile);
        for py in 0..tile {
            let o = (((cy + py) * size + cx) * 4) as usize;
            let row = &img.as_raw()[(py * tile * 4) as usize..((py + 1) * tile * 4) as usize];
            base[o..o + (tile * 4) as usize].copy_from_slice(row);
        }
    }

    // 2x2 average mipmaps: the textures are aligned to powers of 2, so nothing leaks between them.
    let mut levels = vec![base];
    let mut s = size;
    while s > cols {
        let prev = levels.last().unwrap();
        let n = s / 2;
        let mut next = vec![0u8; (n * n * 4) as usize];
        for y in 0..n {
            for x in 0..n {
                for c in 0..4 {
                    let at = |dx: u32, dy: u32| prev[(((2 * y + dy) * s + 2 * x + dx) * 4 + c) as usize] as u32;
                    next[((y * n + x) * 4 + c) as usize] = ((at(0, 0) + at(1, 0) + at(0, 1) + at(1, 1)) / 4) as u8;
                }
            }
        }
        levels.push(next);
        s = n;
    }
    Ok((AtlasImage { size, tile, levels }, missing))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fit_tile_scales_nearest_and_averages_down() {
        let img = RgbaImage::from_fn(2, 2, |x, y| image::Rgba([(x * 100) as u8, (y * 100) as u8, 0, 255]));
        let up = fit_tile(img.clone(), 8);
        assert_eq!(up.dimensions(), (8, 8));
        assert_eq!(up.get_pixel(0, 0).0, [0, 0, 0, 255]);
        assert_eq!(up.get_pixel(3, 3).0, [0, 0, 0, 255]);
        assert_eq!(up.get_pixel(4, 0).0, [100, 0, 0, 255]);
        assert_eq!(up.get_pixel(7, 7).0, [100, 100, 0, 255]);
        let down = fit_tile(RgbaImage::from_pixel(8, 8, image::Rgba([10, 20, 30, 255])), 4);
        assert_eq!(down.dimensions(), (4, 4));
        assert_eq!(down.get_pixel(1, 1).0, [10, 20, 30, 255]);
    }

    /// Folder pack with 16 and 64 tiles: the atlas goes to 64 px per tile and the small ones are upscaled.
    #[test]
    fn atlas_grows_with_hd_tiles() {
        let d = std::env::temp_dir().join(format!("mine-rs-atlas-{}", std::process::id()));
        let tex = d.join("assets/minecraft/textures/blocks");
        std::fs::create_dir_all(&tex).unwrap();
        std::fs::write(d.join("pack.mcmeta"), br#"{"pack":{"pack_format":1,"description":"t"}}"#).unwrap();
        let mut png = |name: &str, w: u32, color: [u8; 4]| {
            let img = RgbaImage::from_pixel(w, w, image::Rgba(color));
            img.save(tex.join(format!("{name}.png"))).unwrap();
        };
        png("pequena", 16, [255, 0, 0, 255]);
        png("grande", 64, [0, 255, 0, 255]);
        let mut jar = Jar::from_packs(&[d.clone()]);
        let names: Vec<String> = ["pequena", "grande", "falta"].iter().map(|s| s.to_string()).collect();
        let (atlas, missing) = build_atlas(&mut jar, &names).unwrap();
        assert_eq!((atlas.tile, atlas.size), (64, 64 * ATLAS_COLS));
        assert_eq!(missing, vec!["falta".to_string()]);
        // 64 px -> 1 px: seven levels (64, 32, 16, 8, 4, 2, 1 per tile).
        assert_eq!(atlas.levels.len(), 7);
        let px = |x: u32, y: u32| {
            let o = ((y * atlas.size + x) * 4) as usize;
            [atlas.levels[0][o], atlas.levels[0][o + 1], atlas.levels[0][o + 2]]
        };
        assert_eq!(px(10, 10), [255, 0, 0]);
        assert_eq!(px(64 + 63, 63), [0, 255, 0]);
        // Last level: one pixel per tile (the tile's average).
        let last = atlas.levels.last().unwrap();
        assert_eq!(&last[0..3], &[255, 0, 0]);
        assert_eq!(&last[4..7], &[0, 255, 0]);
        // Without the packet (empty stack) everything is missing and the atlas goes back to 16 px.
        jar.set_packs(&[]);
        let (atlas, missing) = build_atlas(&mut jar, &names).unwrap();
        assert_eq!((atlas.tile, missing.len()), (16, 3));
        let _ = std::fs::remove_dir_all(d);
    }
}
