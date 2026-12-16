//! The editor's edits to the ground (stage 4 of the terrain editor plan, first pass, 2026-12-14): sculpted heights
//! and painted ground types, kept per finest chunk (4 m, 10 cm columns) and drawn by the voxel ground in place of
//! the generator's (`voxground`). An edited chunk keeps exactly what was made, whatever the generator does later.
//!
//! Brushes: raise, lower, smooth, flatten (to the height where the stroke began) and paint a ground type, each
//! with a radius and a strength, falling off smoothly to the brush's edge. Stage 6: water (fill to a level,
//! drain, draw a stream) per column, and things: placed (`Thing`) and the generator's taken away (cleared
//! circles). Edits are saved per 200 m tile (`to_bytes`/`from_bytes`): the tile, each edited chunk's heights,
//! paint and water, then the things placed and the circles cleared.

use std::collections::HashMap;

use crate::meshgen::{Placement, Tint};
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
/// `GROUNDS[k]`); its water, if any has been edited (empty, or each column's: `WATER_AS_MADE`, `DRAINED`, or the
/// water's top in metres), and whether that water flows (1) or lies still (0).
#[derive(Clone, Debug, PartialEq, Default)]
pub struct ChunkEdit {
    pub h: Vec<f32>,
    pub paint: Vec<u8>,
    pub water: Vec<f32>,
    pub flow: Vec<u8>,
}

/// A column's water as the generator made it.
pub const WATER_AS_MADE: f32 = f32::NAN;
/// A column drained of water.
pub const DRAINED: f32 = f32::NEG_INFINITY;

/// A thing placed with the editor: a model, where it stands (world metres; on the ground, raised by `lift`), its
/// turn (radians) and size.
#[derive(Clone, Debug, PartialEq)]
pub struct Thing {
    pub model: u16,
    pub x: f64,
    pub z: f64,
    pub lift: f32,
    pub yaw: f32,
    pub scale: f32,
}

/// What a tile holds besides its chunks: things placed, and circles (x, z, radius) the generator's things were
/// taken away from.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct TileThings {
    pub placed: Vec<Thing>,
    pub cleared: Vec<[f64; 3]>,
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
    /// water to this level (metres) over the ground below it
    Fill(f32),
    /// no water
    Drain,
    /// a stream: a shallow bed with flowing water in it
    Stream,
}

/// Every edit, and what changed since the game last looked (a running count and the squares, x0 z0 x1 z1).
#[derive(Clone, Default)]
pub struct Edits {
    pub chunks: HashMap<VKey, ChunkEdit>,
    pub things: HashMap<(i64, i64), TileThings>,
    pub rev: u64,
    pub changed: Vec<(u64, [f64; 4])>,
    /// changes the trees, rocks and other things stand on or are (the editor's, not digging): squares
    pub props_rev: u64,
    pub props_changed: Vec<(u64, [f64; 4])>,
}

/// Everything the editor can take back (undo).
#[derive(Clone, Default)]
pub struct Snapshot {
    pub chunks: HashMap<VKey, ChunkEdit>,
    pub things: HashMap<(i64, i64), TileThings>,
}

fn tile_at(x: f64, z: f64) -> (i64, i64) {
    ((x / TILE).floor() as i64, (z / TILE).floor() as i64)
}

/// The voxel ground's top for a column top (it is drawn in 10 cm cubes).
fn cube_top(h: f64) -> f64 {
    (h / C).round() * C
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

    /// The water edited at (x, z), where it has been: its top (or `DRAINED`) and whether it flows.
    pub fn water_at(&self, x: f64, z: f64) -> Option<(f32, bool)> {
        if self.chunks.is_empty() {
            return None;
        }
        let (k, n) = locate(x, z);
        let c = self.chunks.get(&k)?;
        let w = *c.water.get(n)?;
        (!w.is_nan()).then(|| (w, c.flow[n] == 1))
    }

    fn ensure(&mut self, t: &Terrain, cache: &mut Cache, k: VKey) -> &mut ChunkEdit {
        self.chunks.entry(k).or_insert_with(|| ChunkEdit { h: crate::voxground::generated_tops(t, cache, k), paint: vec![0; N * N], ..Default::default() })
    }

    fn props_moved(&mut self, rect: [f64; 4]) {
        self.props_rev += 1;
        self.props_changed.push((self.props_rev, rect));
        if self.props_changed.len() > 4096 {
            self.props_changed.drain(..2048);
        }
    }

    /// What the editor can take back to.
    pub fn snapshot(&self) -> Snapshot {
        Snapshot { chunks: self.chunks.clone(), things: self.things.clone() }
    }

    /// Back to a snapshot; returns the one replaced. (The caller marks what changed.)
    pub fn restore(&mut self, s: Snapshot) -> Snapshot {
        Snapshot { chunks: std::mem::replace(&mut self.chunks, s.chunks), things: std::mem::replace(&mut self.things, s.things) }
    }

    /// Mark a tile's ground and things as changed (drawn again).
    pub fn mark_tile(&mut self, tile: (i64, i64)) {
        let (x0, z0) = (tile.0 as f64 * TILE, tile.1 as f64 * TILE);
        let r = [x0, z0, x0 + TILE, z0 + TILE];
        self.rev += 1;
        self.changed.push((self.rev, r));
        self.props_moved(r);
    }

    /// Place a thing at (x, z).
    pub fn place(&mut self, thing: Thing) {
        let r = [thing.x - 1.0, thing.z - 1.0, thing.x + 1.0, thing.z + 1.0];
        self.things.entry(tile_at(thing.x, thing.z)).or_default().placed.push(thing);
        self.props_moved(r);
    }

    /// Is any placed thing within `d` metres of (x, z)?
    pub fn placed_near(&self, x: f64, z: f64, d: f64) -> bool {
        let t = tile_at(x, z);
        (-1..=1).any(|a| (-1..=1).any(|b| self.things.get(&(t.0 + a, t.1 + b)).is_some_and(|tt| tt.placed.iter().any(|p| (p.x - x).hypot(p.z - z) < d))))
    }

    /// Take away the things within `r` of (x, z): those placed, and the generator's (a cleared circle), where
    /// `allowed` lets the tile be edited.
    pub fn erase(&mut self, x: f64, z: f64, r: f64, allowed: &dyn Fn((i64, i64)) -> bool) -> bool {
        let tile = tile_at(x, z);
        if !allowed(tile) {
            return false;
        }
        let t = tile_at(x, z);
        for a in -1..=1 {
            for b in -1..=1 {
                let k = (t.0 + a, t.1 + b);
                if !allowed(k) {
                    continue;
                }
                if let Some(tt) = self.things.get_mut(&k) {
                    tt.placed.retain(|p| (p.x - x).hypot(p.z - z) > r);
                }
            }
        }
        let tt = self.things.entry(tile).or_default();
        // (a circle inside one already there adds nothing)
        if !tt.cleared.iter().any(|c| (c[0] - x).hypot(c[1] - z) + r <= c[2]) {
            tt.cleared.retain(|c| (c[0] - x).hypot(c[1] - z) + c[2] > r);
            tt.cleared.push([x, z, r]);
        }
        self.props_moved([x - r, z - r, x + r, z + r]);
        true
    }

    /// Is (x, z) in a circle the generator's things were taken away from?
    pub fn cleared_at(&self, x: f64, z: f64) -> bool {
        if self.things.is_empty() {
            return false;
        }
        let t = tile_at(x, z);
        (-1..=1).any(|a| (-1..=1).any(|b| self.things.get(&(t.0 + a, t.1 + b)).is_some_and(|tt| tt.cleared.iter().any(|c| (c[0] - x).hypot(c[1] - z) <= c[2]))))
    }

    /// A cell's placements (from the generator; the cell's centre is (cx, cz), `half` its half width) as edited:
    /// those taken away get size 0 (so each keeps its place in the list), each stands on the sculpted ground, and,
    /// with `add`, the things placed in the cell come after them.
    pub fn edit_placements(&self, t: &Terrain, list: &mut Vec<Placement>, cx: f64, cz: f64, half: f64, add: bool) {
        if self.chunks.is_empty() && self.things.is_empty() {
            return;
        }
        let near = self.touches([cx - half, cz - half, cx + half, cz + half]);
        for p in list.iter_mut() {
            let (x, z) = (cx + p.pos[0] as f64, cz + p.pos[2] as f64);
            if self.cleared_at(x, z) {
                p.scale = 0.0;
            } else if near {
                if let Some(h) = self.height_at(x, z) {
                    p.pos[1] = cube_top(h) as f32;
                }
            }
        }
        if !add {
            return;
        }
        let (a, b) = (tile_at(cx - half, cz - half), tile_at(cx + half - 1e-6, cz + half - 1e-6));
        for tz in a.1..=b.1 {
            for tx in a.0..=b.0 {
                let Some(tt) = self.things.get(&(tx, tz)) else { continue };
                for th in &tt.placed {
                    if th.x < cx - half || th.x >= cx + half || th.z < cz - half || th.z >= cz + half {
                        continue;
                    }
                    let g = self.height_at(th.x, th.z).map_or_else(|| crate::meshgen::drawn_height(t, th.x, th.z), cube_top);
                    list.push(Placement { model: th.model, pos: [(th.x - cx) as f32, (g + th.lift as f64) as f32, (th.z - cz) as f32], rot: th.yaw, scale: th.scale, tint: Tint::Normal });
                }
            }
        }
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
        // smoothing reads the heights as they were before this dab (only the chunks under the brush)
        let before: Option<Edits> = (brush == Brush::Smooth).then(|| Edits { chunks: keys.iter().map(|k| (*k, self.chunks[k].clone())).collect(), ..Default::default() });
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
                    if matches!(brush, Brush::Fill(_) | Brush::Drain | Brush::Stream) && ch.water.is_empty() {
                        ch.water = vec![WATER_AS_MADE; N * N];
                        ch.flow = vec![0; N * N];
                    }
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
                        // still water up to the level wherever the ground is below it
                        Brush::Fill(level) => {
                            if w > 0.35 && h < level as f64 {
                                ch.water[n] = level;
                                ch.flow[n] = 0;
                            }
                        }
                        Brush::Drain => {
                            if w > 0.35 {
                                ch.water[n] = DRAINED;
                                ch.flow[n] = 0;
                            }
                        }
                        // the bed is cut once (up to 45 cm deep in the middle), the water 12 cm below the bank
                        Brush::Stream => {
                            if w > 0.2 && ch.flow[n] != 1 {
                                ch.h[n] = (h - 0.45 * w) as f32;
                                ch.water[n] = (h - 0.12) as f32;
                                ch.flow[n] = 1;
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
        // (the things there stand on the new ground; paint moves nothing)
        if !matches!(brush, Brush::Paint(_)) {
            self.props_moved(rect);
        }
        Some(rect)
    }

    /// A tile's edits as a file ("WSTE" version 3): the tile, then each edited 4 m chunk: its column and row in the
    /// tile, what it holds (1: paint, 2: water), its lowest top (f32 metres), each column's top in centimetres above
    /// that (u16), what is painted on each column if painted, and, if its water was edited, each column's water
    /// (0 as made, 1 still, 2 flowing, 3 drained), the lowest top and each top in centimetres above it; then the
    /// things placed (model u16, x and z in the tile in 1/320 m u16, lift in cm i16, turn u16, size u8) and the
    /// circles cleared (x, z u16 as before; radius in cm u16).
    pub fn to_bytes(&self, tile: (i64, i64)) -> Vec<u8> {
        let per = (TILE / 4.0) as i64;
        let mut keys: Vec<&VKey> = self.chunks.keys().filter(|k| (k.ix.div_euclid(per), k.iz.div_euclid(per)) == tile).collect();
        keys.sort();
        let mut b = Vec::with_capacity(28 + keys.len() * (7 + N * N * 3));
        b.extend_from_slice(b"WSTE");
        b.extend_from_slice(&3u32.to_le_bytes());
        b.extend_from_slice(&(tile.0 as i32).to_le_bytes());
        b.extend_from_slice(&(tile.1 as i32).to_le_bytes());
        b.extend_from_slice(&(keys.len() as u32).to_le_bytes());
        let cms = |b: &mut Vec<u8>, v: &[f32]| {
            let base = v.iter().copied().filter(|h| h.is_finite()).fold(f32::MAX, f32::min);
            let base = if base == f32::MAX { 0.0 } else { base };
            b.extend_from_slice(&base.to_le_bytes());
            for h in v {
                let cm = if h.is_finite() { ((h - base) * 100.0).round().clamp(0.0, 65_535.0) as u16 } else { 0 };
                b.extend_from_slice(&cm.to_le_bytes());
            }
        };
        for k in keys {
            let c = &self.chunks[k];
            let painted = c.paint.iter().any(|&p| p != 0);
            let watered = c.water.iter().any(|w| !w.is_nan());
            b.push(k.ix.rem_euclid(per) as u8);
            b.push(k.iz.rem_euclid(per) as u8);
            b.push(painted as u8 | (watered as u8) << 1);
            cms(&mut b, &c.h);
            if painted {
                b.extend_from_slice(&c.paint);
            }
            if watered {
                for (w, f) in c.water.iter().zip(&c.flow) {
                    b.push(if w.is_nan() { 0 } else if *w == DRAINED { 3 } else if *f == 1 { 2 } else { 1 });
                }
                cms(&mut b, &c.water);
            }
        }
        let empty = TileThings::default();
        let tt = self.things.get(&tile).unwrap_or(&empty);
        let (x0, z0) = (tile.0 as f64 * TILE, tile.1 as f64 * TILE);
        let local = |v: f64, o: f64| ((v - o) * 320.0).round().clamp(0.0, 65_535.0) as u16;
        b.extend_from_slice(&(tt.placed.len() as u32).to_le_bytes());
        for th in &tt.placed {
            b.extend_from_slice(&th.model.to_le_bytes());
            b.extend_from_slice(&local(th.x, x0).to_le_bytes());
            b.extend_from_slice(&local(th.z, z0).to_le_bytes());
            b.extend_from_slice(&((th.lift * 100.0).round().clamp(-32_768.0, 32_767.0) as i16).to_le_bytes());
            b.extend_from_slice(&((th.yaw.rem_euclid(std::f32::consts::TAU) / std::f32::consts::TAU * 65_536.0) as u32 as u16).to_le_bytes());
            b.push(((th.scale - 0.25) / 2.75 * 255.0).round().clamp(0.0, 255.0) as u8);
        }
        b.extend_from_slice(&(tt.cleared.len() as u32).to_le_bytes());
        for c in &tt.cleared {
            b.extend_from_slice(&local(c[0], x0).to_le_bytes());
            b.extend_from_slice(&local(c[1], z0).to_le_bytes());
            b.extend_from_slice(&((c[2] * 100.0).round().clamp(0.0, 65_535.0) as u16).to_le_bytes());
        }
        b
    }

    /// Puts a tile's edits (from `to_bytes`, version 1, 2 or 3) in place of whatever this tile had. Returns the
    /// tile.
    pub fn from_bytes(&mut self, b: &[u8]) -> Result<(i64, i64), String> {
        let rd = |o: usize| -> Result<[u8; 4], String> { b.get(o..o + 4).and_then(|s| s.try_into().ok()).ok_or_else(|| "cut short".to_string()) };
        let byte = |o: usize| -> Result<u8, String> { b.get(o).copied().ok_or_else(|| "cut short".to_string()) };
        let u16_at = |o: usize| -> Result<u16, String> { Ok(u16::from_le_bytes([byte(o)?, byte(o + 1)?])) };
        if b.get(0..4) != Some(b"WSTE") {
            return Err("not a WorldShard tile".into());
        }
        let version = u32::from_le_bytes(rd(4)?);
        if !(1..=3).contains(&version) {
            return Err("an unknown tile version".into());
        }
        let tile = (i32::from_le_bytes(rd(8)?) as i64, i32::from_le_bytes(rd(12)?) as i64);
        let count = u32::from_le_bytes(rd(16)?) as usize;
        let per = (TILE / 4.0) as i64;
        let cms = |o: &mut usize| -> Result<Vec<f32>, String> {
            let base = f32::from_le_bytes(rd(*o)?);
            *o += 4;
            let mut v = Vec::with_capacity(N * N);
            for _ in 0..N * N {
                v.push(base + u16_at(*o)? as f32 / 100.0);
                *o += 2;
            }
            Ok(v)
        };
        // (read whole before anything is replaced)
        let mut got = Vec::with_capacity(count);
        let mut o = 20;
        for _ in 0..count {
            let (ci, cj) = (byte(o)? as i64, byte(o + 1)? as i64);
            o += 2;
            let mut c = ChunkEdit::default();
            let (painted, watered) = if version == 1 {
                for _ in 0..N * N {
                    c.h.push(f32::from_le_bytes(rd(o)?));
                    o += 4;
                }
                (true, false)
            } else {
                let what = byte(o)?;
                o += 1;
                c.h = cms(&mut o)?;
                (what & 1 != 0, what & 2 != 0)
            };
            c.paint = if painted {
                let p = b.get(o..o + N * N).ok_or("cut short")?.to_vec();
                o += N * N;
                p
            } else {
                vec![0; N * N]
            };
            if watered {
                let kinds = b.get(o..o + N * N).ok_or("cut short")?.to_vec();
                o += N * N;
                let tops = cms(&mut o)?;
                c.water = kinds.iter().zip(&tops).map(|(k, t)| match k {
                    1 | 2 => *t,
                    3 => DRAINED,
                    _ => WATER_AS_MADE,
                }).collect();
                c.flow = kinds.iter().map(|&k| (k == 2) as u8).collect();
            }
            if ci >= per || cj >= per {
                return Err("a chunk outside its tile".into());
            }
            got.push((VKey { level: 0, ix: tile.0 * per + ci, iz: tile.1 * per + cj }, c));
        }
        let (x0, z0) = (tile.0 as f64 * TILE, tile.1 as f64 * TILE);
        let mut tt = TileThings::default();
        if version >= 3 {
            let n = u32::from_le_bytes(rd(o)?) as usize;
            o += 4;
            for _ in 0..n {
                let model = u16_at(o)?;
                let x = x0 + u16_at(o + 2)? as f64 / 320.0;
                let z = z0 + u16_at(o + 4)? as f64 / 320.0;
                let lift = i16::from_le_bytes([byte(o + 6)?, byte(o + 7)?]) as f32 / 100.0;
                let yaw = u16_at(o + 8)? as f32 / 65_536.0 * std::f32::consts::TAU;
                let scale = 0.25 + byte(o + 10)? as f32 / 255.0 * 2.75;
                o += 11;
                if (model as usize) < crate::meshgen::MODELS.len() {
                    tt.placed.push(Thing { model, x, z, lift, yaw, scale });
                }
            }
            let n = u32::from_le_bytes(rd(o)?) as usize;
            o += 4;
            for _ in 0..n {
                tt.cleared.push([x0 + u16_at(o)? as f64 / 320.0, z0 + u16_at(o + 2)? as f64 / 320.0, u16_at(o + 4)? as f64 / 100.0]);
                o += 6;
            }
        }
        self.chunks.retain(|k, _| (k.ix.div_euclid(per), k.iz.div_euclid(per)) != tile);
        self.chunks.extend(got);
        if tt.placed.is_empty() && tt.cleared.is_empty() {
            self.things.remove(&tile);
        } else {
            self.things.insert(tile, tt);
        }
        self.mark_tile(tile);
        Ok(tile)
    }

    /// Takes a tile's edits away (back to the ground and things as generated).
    pub fn clear_tile(&mut self, tile: (i64, i64)) {
        let per = (TILE / 4.0) as i64;
        let before = self.chunks.len();
        self.chunks.retain(|k, _| (k.ix.div_euclid(per), k.iz.div_euclid(per)) != tile);
        let had_things = self.things.remove(&tile).is_some();
        if self.chunks.len() != before || had_things {
            self.mark_tile(tile);
        }
    }

    /// Whether a tile has edits.
    pub fn has_tile(&self, tile: (i64, i64)) -> bool {
        let per = (TILE / 4.0) as i64;
        self.things.get(&tile).is_some_and(|tt| !tt.placed.is_empty() || !tt.cleared.is_empty()) || self.chunks.keys().any(|k| (k.ix.div_euclid(per), k.iz.div_euclid(per)) == tile)
    }

    /// The tiles that have edits.
    pub fn tiles(&self) -> Vec<(i64, i64)> {
        let per = (TILE / 4.0) as i64;
        let mut v: Vec<(i64, i64)> = self.chunks.keys().map(|k| (k.ix.div_euclid(per), k.iz.div_euclid(per))).collect();
        v.extend(self.things.iter().filter(|(_, tt)| !tt.placed.is_empty() || !tt.cleared.is_empty()).map(|(t, _)| *t));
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
    fn water_and_things_are_edited_and_kept() {
        let t = Terrain::new();
        let mut cache = Cache::default();
        let mut e = Edits::default();
        // (the middle of the start's tile, so everything below is in the one tile)
        let (sx, sz) = crate::meshgen::spawn_point();
        let tile = crate::voxground::tile_of(sx, sz);
        let (x, z) = ((tile.0 as f64 + 0.5) * TILE, (tile.1 as f64 + 0.5) * TILE);
        let any = |_: &VKey| true;
        let ground = e.height_at(x, z).unwrap_or_else(|| crate::meshgen::drawn_height(&t, x, z));
        // a pond: fill to 1 m above the ground; a drained patch beside it; a stream further on
        e.dab(&t, &mut cache, Brush::Fill(ground as f32 + 1.0), x, z, 3.0, 1.0, &any);
        let (w, flows) = e.water_at(x, z).unwrap();
        assert!((w as f64 - ground - 1.0).abs() < 1e-3 && !flows);
        e.dab(&t, &mut cache, Brush::Drain, x + 8.0, z, 1.5, 1.0, &any);
        assert_eq!(e.water_at(x + 8.0, z).unwrap().0, DRAINED);
        let bank = e.height_at(x - 8.0, z).unwrap_or_else(|| crate::meshgen::drawn_height(&t, x - 8.0, z));
        e.dab(&t, &mut cache, Brush::Stream, x - 8.0, z, 1.5, 1.0, &any);
        let (sw, sf) = e.water_at(x - 8.0, z).unwrap();
        assert!(sf && e.height_at(x - 8.0, z).unwrap() < sw as f64 && (sw as f64) < bank);
        // (a second dab doesn't cut the bed deeper)
        let bed = e.height_at(x - 8.0, z).unwrap();
        e.dab(&t, &mut cache, Brush::Stream, x - 8.0, z, 1.5, 1.0, &any);
        assert_eq!(e.height_at(x - 8.0, z).unwrap(), bed);
        // things: two placed, then one erased with the generator's things round it
        let rev = e.props_rev;
        e.place(Thing { model: 0, x: x + 3.0, z: z + 3.0, lift: 0.0, yaw: 1.0, scale: 1.2 });
        e.place(Thing { model: 2, x: x + 30.0, z: z + 3.0, lift: 0.5, yaw: 4.0, scale: 0.8 });
        assert!(e.props_rev > rev && e.placed_near(x + 3.5, z + 3.0, 1.0) && !e.placed_near(x + 10.0, z, 1.0));
        let yes = |_: (i64, i64)| true;
        assert!(e.erase(x + 30.0, z + 3.0, 4.0, &yes));
        assert!(!e.placed_near(x + 30.0, z + 3.0, 1.0) && e.cleared_at(x + 31.0, z + 3.0) && !e.cleared_at(x + 40.0, z));
        assert!(!e.erase(x, z, 4.0, &|_| false));
        // a cell's placements: the taken away keep their place with size 0; the placed come after
        let (cx, cz) = (x + 3.0, z + 3.0);
        let mut list = vec![
            Placement { model: 1, pos: [27.0, 0.0, 0.0], rot: 0.0, scale: 1.0, tint: Tint::Normal },
            Placement { model: 1, pos: [-3.0, 0.0, -3.0], rot: 0.0, scale: 1.0, tint: Tint::Normal },
        ];
        e.edit_placements(&t, &mut list, cx, cz, 32.0, true);
        assert_eq!(list[0].scale, 0.0);
        assert!((list[1].pos[1] as f64 - cube_top(ground)).abs() < 0.11, "on the ground: {} {}", list[1].pos[1], ground);
        assert_eq!(list.len(), 3);
        assert!(list[2].model == 0 && list[2].pos[0].abs() < 1e-3 && (list[2].scale - 1.2).abs() < 1e-6);
        // all of it kept in the tile file
        assert!(e.has_tile(tile));
        let file = e.to_bytes(tile);
        let mut back = Edits::default();
        assert_eq!(back.from_bytes(&file), Ok(tile));
        let (bw, bf) = back.water_at(x, z).unwrap();
        assert!((bw - w).abs() < 0.006 && !bf);
        assert_eq!(back.water_at(x + 8.0, z).unwrap().0, DRAINED);
        assert!(back.water_at(x - 8.0, z).unwrap().1);
        let tt = &back.things[&tile];
        let orig = &e.things[&tile];
        assert_eq!(tt.placed.len(), orig.placed.len());
        assert_eq!(tt.cleared.len(), orig.cleared.len());
        let (a, b) = (&tt.placed[0], &orig.placed[0]);
        assert!(a.model == b.model && (a.x - b.x).abs() < 0.01 && (a.z - b.z).abs() < 0.01 && (a.yaw - b.yaw).abs() < 0.001 && (a.scale - b.scale).abs() < 0.006);
        assert!((tt.cleared[0][2] - orig.cleared[0][2]).abs() < 0.01);
        // undo: back to a snapshot
        let snap = back.snapshot();
        back.clear_tile(tile);
        assert!(!back.has_tile(tile));
        back.restore(snap);
        assert!(back.has_tile(tile));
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

    #[test]
    fn the_voxel_ground_draws_the_water_filled_and_drained() {
        let t = Terrain::new();
        let mut cache = Cache::default();
        let mut dug = crate::voxground::Dug::default();
        // dry ground at the start: no water, then a pond filled 1 m deep
        let (x, z) = crate::meshgen::spawn_point();
        let k = VKey::of(0, x, z);
        assert!(crate::voxground::build(&t, &mut cache, k, crate::voxground::Detail::FULL.cap, &dug).water.is_none());
        let ground = crate::meshgen::drawn_height(&t, x, z);
        dug.edits.dab(&t, &mut cache, Brush::Lower, x, z, 3.0, 0.8, &|_| true);
        dug.edits.dab(&t, &mut cache, Brush::Fill(ground as f32 + 0.2), x, z, 3.0, 1.0, &|_| true);
        let w = crate::voxground::build(&t, &mut cache, k, crate::voxground::Detail::FULL.cap, &dug).water.expect("the pond");
        let top = w.positions.iter().map(|p| p[1] as f64).fold(f64::MIN, f64::max);
        assert!((top - (ground + 0.2)).abs() < 0.11, "water at {top:.2}, ground {ground:.2}");
        // drained again
        dug.edits.dab(&t, &mut cache, Brush::Drain, x, z, 5.0, 1.0, &|_| true);
        assert!(crate::voxground::build(&t, &mut cache, k, crate::voxground::Detail::FULL.cap, &dug).water.is_none());
    }
}
