//! The editor's edits to the ground (stage 4 of the terrain editor plan, first pass, 2026-12-14): sculpted heights
//! and painted ground types, kept per finest chunk (4 m, 10 cm columns) and drawn by the voxel ground in place of
//! the generator's (`voxground`). An edited chunk keeps exactly what was made, whatever the generator does later.
//!
//! Brushes: raise, lower, smooth, flatten (to the height where the stroke began) and paint a ground type, each
//! with a radius and a strength, falling off smoothly to the brush's edge. Edits are saved per 200 m tile
//! (`to_bytes`/`from_bytes`): the tile, then each edited chunk's heights and paint.

use std::collections::HashMap;

use crate::voxground::{Cache, VKey, TILE};
use crate::world::Terrain;

/// Columns (10 cm) to a side of a finest chunk, and their size.
const N: usize = 40;
const C: f64 = 0.1;

/// The ground types a brush paints (first pass): name and colour (sRGB).
pub const GROUNDS: [(&str, [f32; 3]); 9] = [
    ("Grass", [0.42, 0.62, 0.30]),
    ("Dry grass", [0.70, 0.66, 0.38]),
    ("Sand", [0.86, 0.79, 0.58]),
    ("Rock", [0.52, 0.50, 0.47]),
    ("Snow", [0.93, 0.95, 0.97]),
    ("Soil", [0.42, 0.30, 0.20]),
    ("Mud", [0.30, 0.25, 0.18]),
    ("Path", [0.64, 0.54, 0.37]),
    ("Ash", [0.30, 0.29, 0.29]),
];

/// One finest chunk as edited: each column's top (metres) and what is painted on it (0: as generated; k + 1:
/// `GROUNDS[k]`).
#[derive(Clone, Debug, PartialEq)]
pub struct ChunkEdit {
    pub h: Vec<f32>,
    pub paint: Vec<u8>,
}

/// A brush.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Brush {
    Raise,
    Lower,
    Smooth,
    /// towards this height (metres)
    Flatten(f32),
    /// a ground type (index into `GROUNDS`)
    Paint(u8),
}

/// Every edit, and what changed since the game last looked (a running count and the squares, x0 z0 x1 z1).
#[derive(Clone, Default)]
pub struct Edits {
    pub chunks: HashMap<VKey, ChunkEdit>,
    pub rev: u64,
    pub changed: Vec<(u64, [f64; 4])>,
}

fn locate(x: f64, z: f64) -> (VKey, usize) {
    let k = VKey::of(0, x, z);
    let (x0, z0) = k.corner();
    let i = (((x - x0) / C).floor() as usize).min(N - 1);
    let j = (((z - z0) / C).floor() as usize).min(N - 1);
    (k, j * N + i)
}

impl Edits {
    /// The edited column's top at (x, z) (metres), where it has been edited.
    pub fn height_at(&self, x: f64, z: f64) -> Option<f64> {
        if self.chunks.is_empty() {
            return None;
        }
        let (k, n) = locate(x, z);
        self.chunks.get(&k).map(|c| c.h[n] as f64)
    }

    /// The ground type painted at (x, z), where one has been.
    pub fn paint_at(&self, x: f64, z: f64) -> Option<u8> {
        if self.chunks.is_empty() {
            return None;
        }
        let (k, n) = locate(x, z);
        self.chunks.get(&k).and_then(|c| (c.paint[n] > 0).then(|| c.paint[n] - 1))
    }

    /// Does any edited chunk overlap the square?
    pub fn touches(&self, r: [f64; 4]) -> bool {
        !self.chunks.is_empty()
            && self.chunks.keys().any(|k| {
                let (x0, z0) = k.corner();
                x0 < r[2] && x0 + 4.0 > r[0] && z0 < r[3] && z0 + 4.0 > r[1]
            })
    }

    fn ensure(&mut self, t: &Terrain, cache: &mut Cache, k: VKey) -> &mut ChunkEdit {
        self.chunks.entry(k).or_insert_with(|| ChunkEdit { h: crate::voxground::generated_tops(t, cache, k), paint: vec![0; N * N] })
    }

    /// One dab of a brush at (x, z): `radius` metres, `strength` (metres a dab for raise and lower; how far
    /// towards the target for smooth and flatten, 0 to 1). Only chunks `allowed` says may be edited are. Returns
    /// the square it changed.
    #[allow(clippy::too_many_arguments)]
    pub fn dab(&mut self, t: &Terrain, cache: &mut Cache, brush: Brush, x: f64, z: f64, radius: f64, strength: f64, allowed: &dyn Fn(&VKey) -> bool) -> Option<[f64; 4]> {
        let r = radius.max(C);
        let rect = [x - r, z - r, x + r, z + r];
        let keys: Vec<VKey> = {
            let (a, b) = (VKey::of(0, rect[0], rect[1]), VKey::of(0, rect[2], rect[3]));
            let mut v = Vec::new();
            for iz in a.iz..=b.iz {
                for ix in a.ix..=b.ix {
                    let k = VKey { level: 0, ix, iz };
                    if allowed(&k) {
                        v.push(k);
                    }
                }
            }
            v
        };
        if keys.is_empty() {
            return None;
        }
        for &k in &keys {
            self.ensure(t, cache, k);
        }
        let fall = |d: f64| {
            let u = (d / r).clamp(0.0, 1.0);
            1.0 - u * u * (3.0 - 2.0 * u)
        };
        // smoothing reads the heights as they were before this dab
        let before = if brush == Brush::Smooth { Some(self.clone()) } else { None };
        let step = (r / 8.0).max(C);
        for k in &keys {
            let (x0, z0) = k.corner();
            for j in 0..N {
                for i in 0..N {
                    let (cx, cz) = (x0 + (i as f64 + 0.5) * C, z0 + (j as f64 + 0.5) * C);
                    let d = (cx - x).hypot(cz - z);
                    if d > r {
                        continue;
                    }
                    let w = fall(d);
                    let n = j * N + i;
                    let avg = before.as_ref().map(|b| {
                        let mut s = 0.0;
                        let mut cnt = 0.0;
                        for (dx, dz) in [(-step, 0.0), (step, 0.0), (0.0, -step), (0.0, step)] {
                            if let Some(h) = b.height_at(cx + dx, cz + dz) {
                                s += h;
                                cnt += 1.0;
                            }
                        }
                        if cnt > 0.0 {
                            s / cnt
                        } else {
                            b.height_at(cx, cz).unwrap_or(0.0)
                        }
                    });
                    let ch = self.chunks.get_mut(k).expect("made above");
                    let h = ch.h[n] as f64;
                    match brush {
                        Brush::Raise => ch.h[n] = (h + strength * w) as f32,
                        Brush::Lower => ch.h[n] = (h - strength * w) as f32,
                        Brush::Smooth => ch.h[n] = (h + (avg.unwrap_or(h) - h) * (strength * w).min(1.0)) as f32,
                        Brush::Flatten(target) => ch.h[n] = (h + (target as f64 - h) * (strength * w).min(1.0)) as f32,
                        Brush::Paint(g) => {
                            if w > 0.35 {
                                ch.paint[n] = g + 1;
                            }
                        }
                    }
                }
            }
        }
        self.rev += 1;
        self.changed.push((self.rev, rect));
        if self.changed.len() > 4096 {
            self.changed.drain(..2048);
        }
        Some(rect)
    }

    /// A tile's edits as a file ("WSTE" version 2): the tile, then each edited 4 m chunk: its column and row in the
    /// tile, whether it is painted, its lowest top (f32 metres), each column's top in centimetres above that (u16),
    /// and, if painted, what is painted on each column.
    pub fn to_bytes(&self, tile: (i64, i64)) -> Vec<u8> {
        let per = (TILE / 4.0) as i64;
        let mut keys: Vec<&VKey> = self.chunks.keys().filter(|k| (k.ix.div_euclid(per), k.iz.div_euclid(per)) == tile).collect();
        keys.sort();
        let mut b = Vec::with_capacity(20 + keys.len() * (7 + N * N * 3));
        b.extend_from_slice(b"WSTE");
        b.extend_from_slice(&2u32.to_le_bytes());
        b.extend_from_slice(&(tile.0 as i32).to_le_bytes());
        b.extend_from_slice(&(tile.1 as i32).to_le_bytes());
        b.extend_from_slice(&(keys.len() as u32).to_le_bytes());
        for k in keys {
            let c = &self.chunks[k];
            let painted = c.paint.iter().any(|&p| p != 0);
            b.push(k.ix.rem_euclid(per) as u8);
            b.push(k.iz.rem_euclid(per) as u8);
            b.push(painted as u8);
            let base = c.h.iter().copied().fold(f32::MAX, f32::min);
            b.extend_from_slice(&base.to_le_bytes());
            for h in &c.h {
                let cm = ((h - base) * 100.0).round().clamp(0.0, 65_535.0) as u16;
                b.extend_from_slice(&cm.to_le_bytes());
            }
            if painted {
                b.extend_from_slice(&c.paint);
            }
        }
        b
    }

    /// Puts a tile's edits (from `to_bytes`, version 1 or 2) in place of whatever this tile had. Returns the tile.
    pub fn from_bytes(&mut self, b: &[u8]) -> Result<(i64, i64), String> {
        let rd = |o: usize| -> Result<[u8; 4], String> { b.get(o..o + 4).and_then(|s| s.try_into().ok()).ok_or_else(|| "cut short".to_string()) };
        let byte = |o: usize| -> Result<u8, String> { b.get(o).copied().ok_or_else(|| "cut short".to_string()) };
        if b.get(0..4) != Some(b"WSTE") {
            return Err("not a WorldShard tile".into());
        }
        let version = u32::from_le_bytes(rd(4)?);
        if version != 1 && version != 2 {
            return Err("an unknown tile version".into());
        }
        let tile = (i32::from_le_bytes(rd(8)?) as i64, i32::from_le_bytes(rd(12)?) as i64);
        let count = u32::from_le_bytes(rd(16)?) as usize;
        let per = (TILE / 4.0) as i64;
        // (read whole before anything is replaced)
        let mut got = Vec::with_capacity(count);
        let mut o = 20;
        for _ in 0..count {
            let (ci, cj) = (byte(o)? as i64, byte(o + 1)? as i64);
            o += 2;
            let mut h = Vec::with_capacity(N * N);
            let painted = if version == 1 {
                for _ in 0..N * N {
                    h.push(f32::from_le_bytes(rd(o)?));
                    o += 4;
                }
                true
            } else {
                let painted = byte(o)? != 0;
                let base = f32::from_le_bytes(rd(o + 1)?);
                o += 5;
                for _ in 0..N * N {
                    let cm = u16::from_le_bytes([byte(o)?, byte(o + 1)?]);
                    h.push(base + cm as f32 / 100.0);
                    o += 2;
                }
                painted
            };
            let paint = if painted {
                let p = b.get(o..o + N * N).ok_or("cut short")?.to_vec();
                o += N * N;
                p
            } else {
                vec![0; N * N]
            };
            if ci >= per || cj >= per {
                return Err("a chunk outside its tile".into());
            }
            got.push((VKey { level: 0, ix: tile.0 * per + ci, iz: tile.1 * per + cj }, ChunkEdit { h, paint }));
        }
        self.chunks.retain(|k, _| (k.ix.div_euclid(per), k.iz.div_euclid(per)) != tile);
        self.chunks.extend(got);
        let (x0, z0) = (tile.0 as f64 * TILE, tile.1 as f64 * TILE);
        self.rev += 1;
        self.changed.push((self.rev, [x0, z0, x0 + TILE, z0 + TILE]));
        Ok(tile)
    }

    /// Takes a tile's edits away (back to the ground as generated).
    pub fn clear_tile(&mut self, tile: (i64, i64)) {
        let per = (TILE / 4.0) as i64;
        let before = self.chunks.len();
        self.chunks.retain(|k, _| (k.ix.div_euclid(per), k.iz.div_euclid(per)) != tile);
        if self.chunks.len() != before {
            let (x0, z0) = (tile.0 as f64 * TILE, tile.1 as f64 * TILE);
            self.rev += 1;
            self.changed.push((self.rev, [x0, z0, x0 + TILE, z0 + TILE]));
        }
    }

    /// Whether a tile has edits.
    pub fn has_tile(&self, tile: (i64, i64)) -> bool {
        let per = (TILE / 4.0) as i64;
        self.chunks.keys().any(|k| (k.ix.div_euclid(per), k.iz.div_euclid(per)) == tile)
    }

    /// The tiles that have edits.
    pub fn tiles(&self) -> Vec<(i64, i64)> {
        let per = (TILE / 4.0) as i64;
        let mut v: Vec<(i64, i64)> = self.chunks.keys().map(|k| (k.ix.div_euclid(per), k.iz.div_euclid(per))).collect();
        v.sort();
        v.dedup();
        v
    }
}

/// The tile a tile file is for (from its header).
pub fn tile_of_file(b: &[u8]) -> Option<(i64, i64)> {
    if b.get(0..4) != Some(b"WSTE") {
        return None;
    }
    let rd = |o: usize| -> Option<i32> { Some(i32::from_le_bytes(b.get(o..o + 4)?.try_into().ok()?)) };
    Some((rd(8)? as i64, rd(12)? as i64))
}

/// A tile's name (first pass): its 5 km grid square, then its column and row in it (00–24), e.g. "BD56-37/07-12".
pub fn tile_name(tile: (i64, i64)) -> String {
    let (x, z) = ((tile.0 as f64 + 0.5) * TILE, (tile.1 as f64 + 0.5) * TILE);
    let sq = crate::maptiles::grid_ref(x, z).unwrap_or_else(|| "?".into());
    let per = (5_000.0 / TILE) as i64;
    let col = tile.0.rem_euclid(per);
    let row = tile.1.rem_euclid(per);
    format!("{sq}/{col:02}-{row:02}")
}

// --- base64 (the editor's drafts in the page's storage) ---

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

pub fn b64_encode(b: &[u8]) -> String {
    let mut s = String::with_capacity(b.len().div_ceil(3) * 4);
    for c in b.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for k in 0..4 {
            if k <= c.len() {
                s.push(B64[(n >> (18 - 6 * k) & 63) as usize] as char);
            } else {
                s.push('=');
            }
        }
    }
    s
}

pub fn b64_decode(s: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(s.len() / 4 * 3);
    let (mut acc, mut bits) = (0u32, 0);
    for ch in s.bytes() {
        if ch == b'=' {
            break;
        }
        let v = B64.iter().position(|&c| c == ch)? as u32;
        acc = acc << 6 | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits & 255) as u8);
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn brushes_raise_lower_flatten_and_paint() {
        let t = Terrain::new();
        let mut cache = Cache::default();
        let mut e = Edits::default();
        let (x, z) = crate::meshgen::spawn_point();
        let before = crate::meshgen::drawn_height(&t, x, z);
        let any = |_: &VKey| true;
        for _ in 0..10 {
            e.dab(&t, &mut cache, Brush::Raise, x, z, 3.0, 0.2, &any);
        }
        let up = e.height_at(x, z).unwrap();
        assert!((up - before - 2.0).abs() < 0.15, "raised {:.2} m", up - before);
        // the brush falls off to its edge
        let edge = e.height_at(x + 2.8, z).unwrap();
        assert!(edge - before < 0.3);
        for _ in 0..20 {
            e.dab(&t, &mut cache, Brush::Flatten(before as f32), x, z, 3.0, 0.5, &any);
        }
        assert!((e.height_at(x, z).unwrap() - before).abs() < 0.05);
        e.dab(&t, &mut cache, Brush::Paint(2), x, z, 1.0, 1.0, &any);
        assert_eq!(e.paint_at(x, z), Some(2));
        assert_eq!(e.paint_at(x + 5.0, z), None);
        // only what is allowed changes
        let far = |k: &VKey| k.ix > 1_000_000;
        assert!(e.dab(&t, &mut cache, Brush::Raise, x, z, 3.0, 1.0, &far).is_none());
        // saved and loaded back the same
        let tile = crate::voxground::tile_of(x, z);
        let bytes = e.to_bytes(tile);
        let mut back = Edits::default();
        assert_eq!(back.from_bytes(&bytes), Ok(tile));
        let inside: Vec<_> = e.chunks.keys().filter(|k| crate::voxground::tile_of(k.corner().0 + 1.0, k.corner().1 + 1.0) == tile).collect();
        assert_eq!(back.chunks.len(), inside.len());
        for k in inside {
            // (heights to the centimetre)
            assert_eq!(back.chunks[k].paint, e.chunks[k].paint);
            assert!(back.chunks[k].h.iter().zip(&e.chunks[k].h).all(|(a, b)| (a - b).abs() <= 0.006));
        }
        assert!(back.from_bytes(b"nope").is_err());
        assert!(tile_name(tile).contains('/'));
    }

    #[test]
    fn tile_files_keep_the_edits() {
        let t = Terrain::new();
        let mut cache = Cache::default();
        let mut e = Edits::default();
        let (x, z) = crate::meshgen::spawn_point();
        let any = |_: &VKey| true;
        for _ in 0..6 {
            e.dab(&t, &mut cache, Brush::Raise, x, z, 6.0, 0.3, &any);
        }
        e.dab(&t, &mut cache, Brush::Paint(3), x + 2.0, z, 2.0, 1.0, &any);
        let tile = crate::voxground::tile_of(x, z);
        assert_eq!(e.tiles(), vec![tile]);
        assert!(e.has_tile(tile) && !e.has_tile((tile.0 + 1, tile.1)));
        let file = e.to_bytes(tile);
        assert_eq!(tile_of_file(&file), Some(tile));
        let mut back = Edits::default();
        assert_eq!(back.from_bytes(&file).unwrap(), tile);
        assert_eq!(back.chunks.len(), e.chunks.len());
        for (k, c) in &e.chunks {
            let d = &back.chunks[k];
            assert_eq!(c.paint, d.paint);
            for (a, b) in c.h.iter().zip(&d.h) {
                assert!((a - b).abs() <= 0.006, "{a} {b}");
            }
        }
        // (unpainted chunks leave their paint out: smaller than version 1's 8 KB a chunk)
        assert!(file.len() < e.chunks.len() * 4_900, "{} bytes for {} chunks", file.len(), e.chunks.len());
        // replacing a tile drops what it had; clearing it takes it back to the ground as generated
        let rev = back.rev;
        back.clear_tile(tile);
        assert!(back.chunks.is_empty() && back.rev > rev);
        assert!(back.from_bytes(&file[..file.len() - 3]).is_err() && back.chunks.is_empty());
    }

    #[test]
    fn base64_round_trips() {
        for n in 0..40 {
            let b: Vec<u8> = (0..n).map(|i| (i * 37 + 11) as u8).collect();
            assert_eq!(b64_decode(&b64_encode(&b)).unwrap(), b);
        }
        assert_eq!(b64_encode(b"Man"), "TWFu");
        assert_eq!(b64_encode(b"Ma"), "TWE=");
    }

    #[test]
    fn the_voxel_ground_stands_where_it_was_sculpted() {
        let t = Terrain::new();
        let mut cache = Cache::default();
        let mut dug = crate::voxground::Dug::default();
        let (x, z) = crate::meshgen::spawn_point();
        let before = crate::meshgen::drawn_height(&t, x, z);
        for _ in 0..5 {
            dug.edits.dab(&t, &mut cache, Brush::Raise, x, z, 2.0, 0.6, &|_| true);
        }
        let top = dug.ground(x, z, before + 50.0).unwrap();
        assert!(top - before > 2.5, "stood {:.2} m up", top - before);
        // the chunk's tops reach the raised ground
        let k = VKey::of(0, x, z);
        let m = crate::voxground::build(&t, &mut cache, k, crate::voxground::Detail::FULL.cap, &dug).mesh.unwrap();
        let highest = m.positions.iter().map(|p| p[1] as f64).fold(f64::MIN, f64::max);
        assert!(highest > before + 2.5);
        // and digging there starts from the raised ground
        let c = dug.carve(&t, &mut cache, [x, top, z], 0.45);
        assert!(!c.cubes.is_empty());
        assert!(dug.ground(x, z, top + 1.0).unwrap() < top - 0.2);
    }
}
