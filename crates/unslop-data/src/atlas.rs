//! Single `512x512` `RGBA8` Micro-Atlas sprite sheet (`32x32` tiles, 16x16 =
//! 256 max tiles = `1,048,576` bytes = 1.0 MB).
//!
//! Caches to `<dir>/atlas.rgba` + `<dir>/atlas.json`. Supports optional real
//! PNG icon decoding with box downscaling, and generates crisp deterministic
//! geometric monogram badges offline. Call [`MicroAtlas::take_pixels`] after
//! uploading to the GPU to immediately release the CPU pixel buffer.

use std::collections::HashMap;
use std::fs::{self, File};
use std::io::BufReader;
use std::path::Path;

use serde::{Deserialize, Serialize};
use unslop_proto::PositionPref;

use crate::catalog::{StaticGameData, STAT_SHARD_ROWS};
use crate::DataError;

pub const ATLAS_SIZE: usize = 512;
pub const TILE_SIZE: usize = 32;
pub const TILES_PER_ROW: usize = ATLAS_SIZE / TILE_SIZE; // 16
pub const MAX_TILES: usize = TILES_PER_ROW * TILES_PER_ROW; // 256
pub const ATLAS_BYTES: usize = ATLAS_SIZE * ATLAS_SIZE * 4; // 1,048,576 bytes (1.0 MB)

/// Normalized UV coordinates `[0.0, 1.0]` for a tile in the Micro-Atlas.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct AtlasUv {
    pub u0: f32,
    pub v0: f32,
    pub u1: f32,
    pub v1: f32,
}

impl AtlasUv {
    pub fn from_tile_index(index: usize) -> Self {
        let col = (index % TILES_PER_ROW) as f32;
        let row = (index / TILES_PER_ROW) as f32;
        let step = 1.0 / TILES_PER_ROW as f32;
        // Half-texel inset prevents linear filtering bleed across neighbors.
        let half_texel = 0.5 / ATLAS_SIZE as f32;
        Self {
            u0: col * step + half_texel,
            v0: row * step + half_texel,
            u1: (col + 1.0) * step - half_texel,
            v1: (row + 1.0) * step - half_texel,
        }
    }
}

/// JSON-serialized UV lookup manifest stored alongside `atlas.rgba`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct AtlasManifest {
    pub patch: String,
    pub champions: HashMap<i32, AtlasUv>,
    pub perks: HashMap<i32, AtlasUv>,
    pub spells: HashMap<i32, AtlasUv>,
}

/// Compiled `512x512` `RGBA8` sprite sheet and UV lookup index.
#[derive(Debug, Clone)]
pub struct MicroAtlas {
    pub manifest: AtlasManifest,
    pixels: Option<Vec<u8>>,
}

impl MicroAtlas {
    /// Load an existing atlas from disk if valid, otherwise build a fresh one
    /// from `data` (using cached `.png` files in `cache_dir` if present) and
    /// best-effort persist it to `cache_dir`.
    pub fn load_or_build(data: &StaticGameData, cache_dir: &Path) -> Self {
        if let Ok(existing) = Self::load_from_disk(cache_dir) {
            if existing.manifest.patch == data.patch {
                return existing;
            }
        }
        let atlas = Self::build_from_catalog(data, Some(cache_dir));
        let _ = atlas.save_to_disk(cache_dir);
        atlas
    }

    /// Generate the sprite sheet from `StaticGameData`. If `png_dir` is given,
    /// attempts to decode `<png_dir>/champions/<key>.png`,
    /// `<png_dir>/perks/<id>.png`, and `<png_dir>/spells/<key>.png`, falling
    /// back to crisp anti-aliased deterministic geometric badges.
    pub fn build_from_catalog(data: &StaticGameData, png_dir: Option<&Path>) -> Self {
        let mut pixels = vec![0u8; ATLAS_BYTES];
        let mut manifest = AtlasManifest {
            patch: data.patch.clone(),
            ..Default::default()
        };
        let mut next_tile = 0usize;

        // 1. Champions
        for champ in &data.champions {
            if next_tile >= MAX_TILES {
                break;
            }
            let tile_idx = next_tile;
            next_tile += 1;
            let loaded = png_dir
                .map(|d| d.join("champions").join(format!("{}.png", champ.key)))
                .and_then(|p| decode_and_downscale_png(&p).ok());

            match loaded {
                Some(tile_rgba) => blit_tile(&mut pixels, tile_idx, &tile_rgba),
                None => {
                    let base = role_color(champ.primary_role());
                    let glyph = monogram_from_name(champ.name);
                    let tile = render_badge_tile(base, glyph, champ.id as u32, BadgeShape::RoundedSquare);
                    blit_tile(&mut pixels, tile_idx, &tile);
                }
            }
            manifest
                .champions
                .insert(champ.id, AtlasUv::from_tile_index(tile_idx));
        }

        // 2. Rune Trees + Perks
        for tree in data.rune_trees {
            // Tree icon itself (indexed in `perks` map by tree style ID).
            if next_tile < MAX_TILES {
                let tile_idx = next_tile;
                next_tile += 1;
                let glyph = monogram_from_name(tree.name);
                let tile = render_badge_tile(tree.color, glyph, tree.id as u32, BadgeShape::Diamond);
                blit_tile(&mut pixels, tile_idx, &tile);
                manifest
                    .perks
                    .insert(tree.id, AtlasUv::from_tile_index(tile_idx));
            }

            // Keystones + 3 minor rows
            let all_perks = tree
                .keystones
                .iter()
                .chain(tree.rows.iter().flat_map(|r| r.perks.iter()));
            for perk in all_perks {
                if next_tile >= MAX_TILES || manifest.perks.contains_key(&perk.id) {
                    continue;
                }
                let tile_idx = next_tile;
                next_tile += 1;
                let loaded = png_dir
                    .map(|d| d.join("perks").join(format!("{}.png", perk.id)))
                    .and_then(|p| decode_and_downscale_png(&p).ok());

                match loaded {
                    Some(tile_rgba) => blit_tile(&mut pixels, tile_idx, &tile_rgba),
                    None => {
                        let glyph = monogram_from_name(perk.short_name);
                        let tile = render_badge_tile(tree.color, glyph, perk.id as u32, BadgeShape::Circle);
                        blit_tile(&mut pixels, tile_idx, &tile);
                    }
                }
                manifest
                    .perks
                    .insert(perk.id, AtlasUv::from_tile_index(tile_idx));
            }
        }

        // 3. Unique Stat Shards
        for row in &STAT_SHARD_ROWS {
            for shard in row {
                if next_tile >= MAX_TILES || manifest.perks.contains_key(&shard.id) {
                    continue;
                }
                let tile_idx = next_tile;
                next_tile += 1;
                let glyph = monogram_from_name(shard.short);
                let tile = render_badge_tile([148, 162, 184], glyph, shard.id as u32, BadgeShape::Hexagon);
                blit_tile(&mut pixels, tile_idx, &tile);
                manifest
                    .perks
                    .insert(shard.id, AtlasUv::from_tile_index(tile_idx));
            }
        }

        // 4. Summoner Spells
        for spell in data.spells {
            if next_tile >= MAX_TILES {
                break;
            }
            let tile_idx = next_tile;
            next_tile += 1;
            let loaded = png_dir
                .map(|d| d.join("spells").join(format!("{}.png", spell.key)))
                .and_then(|p| decode_and_downscale_png(&p).ok());

            match loaded {
                Some(tile_rgba) => blit_tile(&mut pixels, tile_idx, &tile_rgba),
                None => {
                    let glyph = monogram_from_name(spell.name);
                    let tile = render_badge_tile(spell.color, glyph, spell.id as u32, BadgeShape::RoundedSquare);
                    blit_tile(&mut pixels, tile_idx, &tile);
                }
            }
            manifest
                .spells
                .insert(spell.id, AtlasUv::from_tile_index(tile_idx));
        }

        Self {
            manifest,
            pixels: Some(pixels),
        }
    }

    pub fn uv_for_champion(&self, champ_id: i32) -> Option<AtlasUv> {
        self.manifest.champions.get(&champ_id).copied()
    }

    pub fn uv_for_perk(&self, perk_id: i32) -> Option<AtlasUv> {
        self.manifest.perks.get(&perk_id).copied()
    }

    pub fn uv_for_spell(&self, spell_id: i32) -> Option<AtlasUv> {
        self.manifest.spells.get(&spell_id).copied()
    }

    /// Borrow the raw `512x512` `RGBA8` pixel buffer if not yet dropped.
    pub fn pixels(&self) -> Option<&[u8]> {
        self.pixels.as_deref()
    }

    /// Take ownership of the CPU-side `RGBA8` pixel buffer so it can be uploaded
    /// to the GPU and immediately dropped from RAM.
    pub fn take_pixels(&mut self) -> Option<Vec<u8>> {
        self.pixels.take()
    }

    /// Persist `atlas.rgba` and `atlas.json` to `dir`.
    pub fn save_to_disk(&self, dir: &Path) -> Result<(), DataError> {
        let Some(pixels) = &self.pixels else {
            return Ok(());
        };
        if pixels.len() != ATLAS_BYTES {
            return Err(DataError::InvalidAtlasSize {
                expected: ATLAS_BYTES,
                actual: pixels.len(),
            });
        }
        fs::create_dir_all(dir)?;
        fs::write(dir.join("atlas.rgba"), pixels)?;
        let json = serde_json::to_vec(&self.manifest)?;
        fs::write(dir.join("atlas.json"), json)?;
        Ok(())
    }

    /// Load `atlas.rgba` and `atlas.json` from `dir`.
    pub fn load_from_disk(dir: &Path) -> Result<Self, DataError> {
        let pixels = fs::read(dir.join("atlas.rgba"))?;
        if pixels.len() != ATLAS_BYTES {
            return Err(DataError::InvalidAtlasSize {
                expected: ATLAS_BYTES,
                actual: pixels.len(),
            });
        }
        let json = fs::read(dir.join("atlas.json"))?;
        let manifest: AtlasManifest = serde_json::from_slice(&json)?;
        Ok(Self {
            manifest,
            pixels: Some(pixels),
        })
    }
}

fn blit_tile(atlas: &mut [u8], tile_index: usize, tile: &[u8; TILE_SIZE * TILE_SIZE * 4]) {
    let tx = (tile_index % TILES_PER_ROW) * TILE_SIZE;
    let ty = (tile_index / TILES_PER_ROW) * TILE_SIZE;
    for y in 0..TILE_SIZE {
        let src_off = y * TILE_SIZE * 4;
        let dst_off = ((ty + y) * ATLAS_SIZE + tx) * 4;
        atlas[dst_off..dst_off + TILE_SIZE * 4].copy_from_slice(&tile[src_off..src_off + TILE_SIZE * 4]);
    }
}

fn role_color(role: PositionPref) -> [u8; 3] {
    match role {
        PositionPref::Top => [212, 96, 84],
        PositionPref::Jungle => [76, 186, 118],
        PositionPref::Middle => [102, 136, 232],
        PositionPref::Bottom => [226, 178, 78],
        PositionPref::Utility => [74, 192, 204],
        PositionPref::Fill | PositionPref::Unselected => [150, 158, 174],
    }
}

fn monogram_from_name(name: &str) -> [char; 2] {
    let mut chars = name
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_uppercase());
    let first = chars.next().unwrap_or('?');
    let second = chars.next().unwrap_or(' ');
    [first, second]
}

#[derive(Clone, Copy)]
enum BadgeShape {
    RoundedSquare,
    Circle,
    Diamond,
    Hexagon,
}

fn render_badge_tile(
    base: [u8; 3],
    glyph: [char; 2],
    seed: u32,
    shape: BadgeShape,
) -> [u8; TILE_SIZE * TILE_SIZE * 4] {
    let mut tile = [0u8; TILE_SIZE * TILE_SIZE * 4];
    // Subtle deterministic hue shift so neighbors in the same role look distinct.
    let shift = ((seed.wrapping_mul(37)) % 29) as i16 - 14;
    let r_base = (base[0] as i16 + shift).clamp(24, 240) as f32;
    let g_base = (base[1] as i16 + shift / 2).clamp(24, 240) as f32;
    let b_base = (base[2] as i16 - shift / 2).clamp(24, 240) as f32;

    for y in 0..TILE_SIZE {
        for x in 0..TILE_SIZE {
            let fx = (x as f32 + 0.5) - 16.0;
            let fy = (y as f32 + 0.5) - 16.0;
            let dist = match shape {
                BadgeShape::RoundedSquare => sd_rounded_box(fx, fy, 13.5, 13.5, 5.5),
                BadgeShape::Circle => (fx * fx + fy * fy).sqrt() - 14.0,
                BadgeShape::Diamond => (fx.abs() + fy.abs()) * 0.72 - 10.6,
                BadgeShape::Hexagon => sd_hex(fx, fy, 12.8),
            };
            let alpha = (0.5 - dist).clamp(0.0, 1.0);
            if alpha <= 0.0 {
                continue;
            }
            // Soft top-left highlight and darker inner rim.
            let grad = 1.0 - (fy / 32.0) * 0.30;
            let rim = if dist > -1.8 { 0.78 } else { 1.0 };
            let r = (r_base * grad * rim).clamp(0.0, 255.0) as u8;
            let g = (g_base * grad * rim).clamp(0.0, 255.0) as u8;
            let b = (b_base * grad * rim).clamp(0.0, 255.0) as u8;

            let idx = (y * TILE_SIZE + x) * 4;
            tile[idx] = r;
            tile[idx + 1] = g;
            tile[idx + 2] = b;
            tile[idx + 3] = (alpha * 255.0) as u8;
        }
    }

    // Crisp 5x7 monogram glyph centered in tile (scaled 2x for 32x32 legibility).
    if glyph[1] == ' ' {
        draw_glyph_5x7(&mut tile, glyph[0], 11, 9, 2);
    } else {
        draw_glyph_5x7(&mut tile, glyph[0], 6, 10, 2);
        draw_glyph_5x7(&mut tile, glyph[1], 17, 10, 2);
    }

    tile
}

fn sd_rounded_box(px: f32, py: f32, bx: f32, by: f32, r: f32) -> f32 {
    let qx = px.abs() - bx + r;
    let qy = py.abs() - by + r;
    let out = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt();
    let inside = qx.max(qy).min(0.0);
    out + inside - r
}

fn sd_hex(px: f32, py: f32, r: f32) -> f32 {
    let ax = px.abs();
    let ay = py.abs();
    (ax * 0.866_025_4 + ay * 0.5).max(ay) - r
}

fn draw_glyph_5x7(tile: &mut [u8; TILE_SIZE * TILE_SIZE * 4], ch: char, ox: usize, oy: usize, scale: usize) {
    let rows = glyph_5x7(ch);
    for (ry, &bits) in rows.iter().enumerate() {
        for rx in 0..5 {
            if (bits >> (4 - rx)) & 1 == 1 {
                for sy in 0..scale {
                    for sx in 0..scale {
                        let px = ox + rx * scale + sx;
                        let py = oy + ry * scale + sy;
                        if px < TILE_SIZE && py < TILE_SIZE {
                            let idx = (py * TILE_SIZE + px) * 4;
                            tile[idx] = 248;
                            tile[idx + 1] = 248;
                            tile[idx + 2] = 252;
                            tile[idx + 3] = 255;
                        }
                    }
                }
            }
        }
    }
}

fn glyph_5x7(ch: char) -> [u8; 7] {
    match ch {
        'A' => [0b01110, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001],
        'B' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10001, 0b10001, 0b11110],
        'C' => [0b01111, 0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b01111],
        'D' => [0b11110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b11110],
        'E' => [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b11111],
        'F' => [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b10000],
        'G' => [0b01111, 0b10000, 0b10000, 0b10111, 0b10001, 0b10001, 0b01110],
        'H' => [0b10001, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001],
        'I' => [0b01110, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
        'J' => [0b00111, 0b00010, 0b00010, 0b00010, 0b10010, 0b10010, 0b01100],
        'K' => [0b10001, 0b10010, 0b10100, 0b11000, 0b10100, 0b10010, 0b10001],
        'L' => [0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b11111],
        'M' => [0b10001, 0b11011, 0b10101, 0b10001, 0b10001, 0b10001, 0b10001],
        'N' => [0b10001, 0b11001, 0b10101, 0b10011, 0b10001, 0b10001, 0b10001],
        'O' => [0b01110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
        'P' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10000, 0b10000, 0b10000],
        'Q' => [0b01110, 0b10001, 0b10001, 0b10001, 0b10101, 0b10010, 0b01101],
        'R' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10100, 0b10010, 0b10001],
        'S' => [0b01111, 0b10000, 0b10000, 0b01110, 0b00001, 0b00001, 0b11110],
        'T' => [0b11111, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100],
        'U' => [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
        'V' => [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01010, 0b00100],
        'W' => [0b10001, 0b10001, 0b10001, 0b10101, 0b10101, 0b11011, 0b10001],
        'X' => [0b10001, 0b10001, 0b01010, 0b00100, 0b01010, 0b10001, 0b10001],
        'Y' => [0b10001, 0b10001, 0b01010, 0b00100, 0b00100, 0b00100, 0b00100],
        'Z' => [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b10000, 0b11111],
        '0' => [0b01110, 0b10001, 0b10011, 0b10101, 0b11001, 0b10001, 0b01110],
        '1' => [0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
        '2' => [0b01110, 0b10001, 0b00001, 0b00110, 0b01000, 0b10000, 0b11111],
        '3' => [0b11110, 0b00001, 0b00001, 0b01110, 0b00001, 0b00001, 0b11110],
        '4' => [0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010],
        '5' => [0b11111, 0b10000, 0b11110, 0b00001, 0b00001, 0b10001, 0b01110],
        '6' => [0b01110, 0b10000, 0b10000, 0b11110, 0b10001, 0b10001, 0b01110],
        '7' => [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b01000, 0b01000],
        '8' => [0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110],
        '9' => [0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00001, 0b01110],
        _ => [0b01110, 0b10001, 0b00010, 0b00100, 0b00100, 0b00000, 0b00100],
    }
}

/// Decode a PNG file and box-downscale it into a `32x32` RGBA8 tile.
fn decode_and_downscale_png(path: &Path) -> Result<[u8; TILE_SIZE * TILE_SIZE * 4], DataError> {
    let file = File::open(path)?;
    let mut decoder = png::Decoder::new(BufReader::new(file));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info()?;
    let mut buf = vec![0u8; reader.output_buffer_size()];
    let info = reader.next_frame(&mut buf)?;
    let bytes = &buf[..info.buffer_size()];
    let w = info.width as usize;
    let h = info.height as usize;

    let mut rgba_src = vec![0u8; w * h * 4];
    match info.color_type {
        png::ColorType::Rgba => rgba_src.copy_from_slice(&bytes[..w * h * 4]),
        png::ColorType::Rgb => {
            for i in 0..(w * h) {
                rgba_src[i * 4] = bytes[i * 3];
                rgba_src[i * 4 + 1] = bytes[i * 3 + 1];
                rgba_src[i * 4 + 2] = bytes[i * 3 + 2];
                rgba_src[i * 4 + 3] = 255;
            }
        }
        png::ColorType::GrayscaleAlpha => {
            for i in 0..(w * h) {
                let g = bytes[i * 2];
                let a = bytes[i * 2 + 1];
                rgba_src[i * 4] = g;
                rgba_src[i * 4 + 1] = g;
                rgba_src[i * 4 + 2] = g;
                rgba_src[i * 4 + 3] = a;
            }
        }
        png::ColorType::Grayscale => {
            for i in 0..(w * h) {
                let g = bytes[i];
                rgba_src[i * 4] = g;
                rgba_src[i * 4 + 1] = g;
                rgba_src[i * 4 + 2] = g;
                rgba_src[i * 4 + 3] = 255;
            }
        }
        png::ColorType::Indexed => {}
    }

    let mut out = [0u8; TILE_SIZE * TILE_SIZE * 4];
    for dy in 0..TILE_SIZE {
        let y0 = dy * h / TILE_SIZE;
        let y1 = ((dy + 1) * h / TILE_SIZE).max(y0 + 1).min(h);
        for dx in 0..TILE_SIZE {
            let x0 = dx * w / TILE_SIZE;
            let x1 = ((dx + 1) * w / TILE_SIZE).max(x0 + 1).min(w);
            let mut sum = [0u32; 4];
            let mut count = 0u32;
            for sy in y0..y1 {
                for sx in x0..x1 {
                    let sidx = (sy * w + sx) * 4;
                    sum[0] += rgba_src[sidx] as u32;
                    sum[1] += rgba_src[sidx + 1] as u32;
                    sum[2] += rgba_src[sidx + 2] as u32;
                    sum[3] += rgba_src[sidx + 3] as u32;
                    count += 1;
                }
            }
            let didx = (dy * TILE_SIZE + dx) * 4;
            if count > 0 {
                out[didx] = (sum[0] / count) as u8;
                out[didx + 1] = (sum[1] / count) as u8;
                out[didx + 2] = (sum[2] / count) as u8;
                out[didx + 3] = (sum[3] / count) as u8;
            }
        }
    }
    Ok(out)
}
