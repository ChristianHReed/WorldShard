//! The map screen: a top-down picture of the world, drawn in square tiles at any zoom (from the whole world out to
//! the Cloudwall, down to a couple of kilometres across), and the grid used to name places on it.
//!
//! Tiles form a quadtree: level 0 is one tile covering `ROOT_HALF` metres either side of the centre; each level
//! splits a tile into four. A tile is `TILE_PX` pixels square, worked out a few rows at a time so the game doesn't
//! stutter while the page waits for it.

use crate::world::{Terrain, CLOUD_R, LAND_R, S};

/// Half the width of the whole map (past the Cloudwall's tallest towers), metres.
pub const ROOT_HALF: f64 = 12_000_000.0 * S;
/// A tile's width in pixels.
pub const TILE_PX: usize = 256;
/// The finest level: about 2.9 m a pixel.
pub const MAX_LEVEL: u32 = 13;

/// The grid (first pass, 2026-12-08; squares halved with the world and the grid taken out to the Cloudwall on
/// 2026-12-13): 50 km squares over the whole bowl, 110 by 110, their columns lettered west to east A to Z, then AA
/// to AZ, BA and on to DF (as spreadsheet columns are), and their rows numbered 1 to 110 north to south. Each is
/// split into 10 x 10 squares of 5 km numbered 0–9 west to east, then north to south. "BD56-37" is 50 km square
/// BD56, then 3 east and 7 south inside it. The centre of the island is the north-west corner of BD56.
pub const GRID_STEP: f64 = 200_000.0 * S;
pub const GRID_N: i64 = 110;
pub const GRID_HALF: f64 = GRID_STEP * GRID_N as f64 / 2.0;

/// A column's letters: A..Z, then AA..AZ, BA.. (0 is A, 26 is AA, 109 is DF).
pub fn grid_col(c: i64) -> String {
    let l = |k: i64| (b'A' + k as u8) as char;
    if c < 26 {
        l(c).to_string()
    } else {
        format!("{}{}", l(c / 26 - 1), l(c % 26))
    }
}

/// The grid square a spot is in ("BD56-37"), or None beyond the Cloudwall.
pub fn grid_ref(x: f64, z: f64) -> Option<String> {
    let (gx, gz) = (x + GRID_HALF, z + GRID_HALF);
    let (c, r) = ((gx / GRID_STEP).floor() as i64, (gz / GRID_STEP).floor() as i64);
    if !(0..GRID_N).contains(&c) || !(0..GRID_N).contains(&r) {
        return None;
    }
    let sub = |v: f64, n: i64| (((v - n as f64 * GRID_STEP) / (GRID_STEP / 10.0)).floor() as i64).clamp(0, 9);
    Some(format!("{}{}-{}{}", grid_col(c), r + 1, sub(gx, c), sub(gz, r)))
}

/// What the page needs to lay the tiles and the grid out, as JSON.
pub fn info_json() -> String {
    format!(
        "{{\"root\":{ROOT_HALF:.0},\"tile\":{TILE_PX},\"max\":{MAX_LEVEL},\"gridHalf\":{GRID_HALF:.0},\"gridStep\":{GRID_STEP:.0},\"gridN\":{GRID_N},\"cloud\":{CLOUD_R:.0}}}"
    )
}

/// The world square a tile covers: west and north edges, and width (metres).
pub fn tile_bounds(level: u32, i: u32, j: u32) -> (f64, f64, f64) {
    let size = 2.0 * ROOT_HALF / (1u64 << level) as f64;
    (-ROOT_HALF + i as f64 * size, -ROOT_HALF + j as f64 * size, size)
}

/// A tile's key, "level/i/j".
pub fn tile_key(level: u32, i: u32, j: u32) -> String {
    format!("{level}/{i}/{j}")
}

/// Reads a tile key; None if it isn't one.
pub fn parse_key(k: &str) -> Option<(u32, u32, u32)> {
    let mut p = k.trim().split('/').map(|v| v.parse::<u32>().ok());
    let (l, i, j) = (p.next()??, p.next()??, p.next()??);
    (l <= MAX_LEVEL && i < (1 << l) && j < (1 << l) && p.next().is_none()).then_some((l, i, j))
}

/// A stronger key colour per region, so the regions stand apart on the map.
const TINT: [[f32; 3]; 6] = [
    [0.62, 0.64, 0.72],
    [0.95, 0.62, 0.32],
    [0.56, 0.80, 0.34],
    [0.14, 0.40, 0.22],
    [0.92, 0.84, 0.40],
    [0.30, 0.58, 0.52],
];
const CLOUD: [f32; 3] = [0.92, 0.93, 0.95];
const DECK: [f32; 3] = [0.86, 0.82, 0.72];
const ROOF: [[f32; 3]; 4] = [[0.62, 0.25, 0.18], [0.55, 0.22, 0.16], [0.68, 0.34, 0.22], [0.48, 0.30, 0.24]];
const STONE: [f32; 3] = [0.42, 0.40, 0.37];
const RIVER: [f32; 3] = [0.20, 0.50, 0.66];

fn mix(a: [f32; 3], b: [f32; 3], f: f32) -> [f32; 3] {
    [a[0] + (b[0] - a[0]) * f, a[1] + (b[1] - a[1]) * f, a[2] + (b[2] - a[2]) * f]
}

fn smooth(e0: f64, e1: f64, v: f64) -> f32 {
    let t = ((v - e0) / (e1 - e0)).clamp(0.0, 1.0);
    (t * t * (3.0 - 2.0 * t)) as f32
}

/// A steady pseudo-random value 0..1 for a cell of the world.
fn hash(ix: i64, iz: i64) -> f32 {
    let mut h = (ix as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (iz as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F);
    h ^= h >> 29;
    h = h.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    h ^= h >> 32;
    (h & 0xFFFF) as f32 / 65535.0
}

/// Smooth noise 0..1 at a scale of `cell` metres.
fn noise(x: f64, z: f64, cell: f64) -> f32 {
    let (fx, fz) = (x / cell, z / cell);
    let (ix, iz) = (fx.floor() as i64, fz.floor() as i64);
    let (tx, tz) = ((fx - ix as f64) as f32, (fz - iz as f64) as f32);
    let (sx, sz) = (tx * tx * (3.0 - 2.0 * tx), tz * tz * (3.0 - 2.0 * tz));
    let a = hash(ix, iz) + (hash(ix + 1, iz) - hash(ix, iz)) * sx;
    let b = hash(ix, iz + 1) + (hash(ix + 1, iz + 1) - hash(ix, iz + 1)) * sx;
    a + (b - a) * sz
}

/// One tile of the map, worked out a few rows at a time.
pub struct MapTile {
    pub level: u32,
    pub i: u32,
    pub j: u32,
    /// The finished picture (empty until done).
    pub rgba: Vec<u8>,
    /// Pixels per sample, samples per side (with a ring outside the tile, for the shading at its edges), and how
    /// many rows of samples are done.
    k: usize,
    ns: usize,
    rows: usize,
    /// Per sample: height (the water's surface over water), colour, and whether it is water or cloud (unshaded).
    h: Vec<f64>,
    col: Vec<[f32; 3]>,
    flat: Vec<bool>,
}

impl MapTile {
    pub fn new(level: u32, i: u32, j: u32) -> MapTile {
        // coarse tiles are mostly sea and cheap: a sample a pixel; finer ones a sample every two pixels
        let k = if level <= 3 { 1 } else { 2 };
        let ns = TILE_PX / k + 3;
        MapTile { level, i, j, rgba: Vec::new(), k, ns, rows: 0, h: vec![0.0; ns * ns], col: vec![[0.0; 3]; ns * ns], flat: vec![false; ns * ns] }
    }

    pub fn key(&self) -> String {
        tile_key(self.level, self.i, self.j)
    }

    pub fn done(&self) -> bool {
        !self.rgba.is_empty()
    }

    /// Metres per pixel.
    pub fn mpp(&self) -> f64 {
        tile_bounds(self.level, self.i, self.j).2 / TILE_PX as f64
    }

    /// Where sample (a, b) lies: samples sit on the edges of every k-th pixel, with one ring outside the tile.
    fn sample_xz(&self, a: usize, b: usize) -> (f64, f64) {
        let (x0, z0, _) = tile_bounds(self.level, self.i, self.j);
        let step = self.mpp() * self.k as f64;
        (x0 + (a as f64 - 1.0) * step, z0 + (b as f64 - 1.0) * step)
    }

    /// Work out up to `rows` more rows of samples; the picture is made once they are all done.
    pub fn build_rows(&mut self, t: &Terrain, rows: usize) {
        if self.done() {
            return;
        }
        let end = (self.rows + rows).min(self.ns);
        let spacing = self.mpp() * self.k as f64;
        for b in self.rows..end {
            for a in 0..self.ns {
                let (x, z) = self.sample_xz(a, b);
                let (h, c, flat) = look(t, x, z, spacing);
                let o = b * self.ns + a;
                self.h[o] = h;
                self.col[o] = c;
                self.flat[o] = flat;
            }
        }
        self.rows = end;
        if self.rows >= self.ns {
            self.compose();
            self.overlay(t);
            // (the samples aren't needed any more)
            self.h = Vec::new();
            self.col = Vec::new();
            self.flat = Vec::new();
        }
    }

    /// Shade each sample by its slope (light from the north-west), then blend the samples across the pixels.
    fn compose(&mut self) {
        let (ns, k) = (self.ns, self.k);
        let spacing = self.mpp() * k as f64;
        let mut lit = vec![[0.0f32; 3]; ns * ns];
        for b in 0..ns {
            for a in 0..ns {
                let o = b * ns + a;
                if self.flat[o] {
                    lit[o] = self.col[o];
                    continue;
                }
                let (a0, a1, b0, b1) = (a.saturating_sub(1), (a + 1).min(ns - 1), b.saturating_sub(1), (b + 1).min(ns - 1));
                let dx = (self.h[b * ns + a1] - self.h[b * ns + a0]) / ((a1 - a0).max(1) as f64 * spacing);
                let dz = (self.h[b1 * ns + a] - self.h[b0 * ns + a]) / ((b1 - b0).max(1) as f64 * spacing);
                let shade = (1.0 + (dx + dz).clamp(-4.0, 4.0) * 0.45).clamp(0.5, 1.45) as f32;
                let c = self.col[o];
                lit[o] = [c[0] * shade, c[1] * shade, c[2] * shade];
            }
        }
        let n = TILE_PX;
        let mut rgba = vec![255u8; n * n * 4];
        for py in 0..n {
            let fv = (py as f64 + 0.5) / k as f64 + 1.0;
            let (b0, tv) = (fv.floor() as usize, (fv - fv.floor()) as f32);
            for px in 0..n {
                let fu = (px as f64 + 0.5) / k as f64 + 1.0;
                let (a0, tu) = (fu.floor() as usize, (fu - fu.floor()) as f32);
                let (c00, c10, c01, c11) = (lit[b0 * ns + a0], lit[b0 * ns + a0 + 1], lit[(b0 + 1) * ns + a0], lit[(b0 + 1) * ns + a0 + 1]);
                let c = mix(mix(c00, c10, tu), mix(c01, c11, tu), tv);
                let o = (py * n + px) * 4;
                for ch in 0..3 {
                    rgba[o + ch] = (c[ch].clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
                }
            }
        }
        self.rgba = rgba;
    }

    /// Things too fine to show sample by sample: rivers (when narrower than a few pixels), the bridge and its city,
    /// the ruined fort.
    fn overlay(&mut self, t: &Terrain) {
        let (x0, z0, size) = tile_bounds(self.level, self.i, self.j);
        let mpp = self.mpp();
        let near = |x: f64, z: f64, r: f64| x + r > x0 && x - r < x0 + size && z + r > z0 && z - r < z0 + size;
        if mpp > 40.0 {
            for p in t.river_lines() {
                for k in 1..p.len() {
                    if near(p[k].0, p[k].1, 50_000.0) {
                        self.line(p[k - 1], p[k], 0.0, RIVER, 0.85);
                    }
                }
            }
        }
        let b = &t.bridge;
        let [a, e] = b.ends();
        if near(b.centre.0, b.centre.1, b.half_len + 1000.0) {
            self.line(a, e, 2.0 * b.half_w, DECK, 1.0);
            if mpp < 15.0 {
                for lot in &t.city {
                    if !near(lot.x, lot.z, 20.0) {
                        continue;
                    }
                    let kind = &crate::city::BUILDINGS[lot.kind as usize % crate::city::BUILDINGS.len()];
                    self.rect((lot.x, lot.z), kind.w, kind.l, lot.rot as f64, ROOF[(lot.look as usize) % 4]);
                }
            }
        }
        // the Southeast farm: its fields, yard, buildings and track
        let (fx, fz) = crate::models::farm::AT;
        if mpp < 15.0 && near(fx, fz, 120.0) {
            use crate::models::farm::{BARN, GARDEN, HOUSE, MELON, TRACK, TRACK_W, WHEAT, YARD};
            let at = |x: f32, z: f32| (fx + x as f64, fz + z as f64);
            for (r, c) in [(YARD, [0.55, 0.45, 0.33]), (WHEAT, [0.86, 0.72, 0.33]), (MELON, [0.30, 0.50, 0.22]), (GARDEN, [0.42, 0.30, 0.20]), (HOUSE, [0.72, 0.60, 0.36]), (BARN, [0.66, 0.55, 0.33])] {
                let (cx, cz) = at((r.0 + r.2) / 2.0, (r.1 + r.3) / 2.0);
                self.rect((cx, cz), (r.2 - r.0) as f64, (r.3 - r.1) as f64, 0.0, c);
            }
            for w in TRACK.windows(2) {
                self.line(at(w[0].0, w[0].1), at(w[1].0, w[1].1), TRACK_W as f64, [0.62, 0.52, 0.36], 1.0);
            }
        }
        let o = &t.outpost;
        if near(o.x, o.z, 200.0) {
            // the fort keeps its real size: walls 90 m square
            if mpp < 30.0 {
                // (`facing` is the way the gatehouse faces, a unit vector)
                let (fx, fz) = o.facing;
                let corner = |u: f64, v: f64| (o.x + u * fx - v * fz, o.z + u * fz + v * fx);
                let cs = [corner(-45.0, -45.0), corner(45.0, -45.0), corner(45.0, 45.0), corner(-45.0, 45.0)];
                for k in 0..4 {
                    self.line(cs[k], cs[(k + 1) % 4], 6.0, STONE, 1.0);
                }
                // the keep's shell in the middle
                self.rect((o.x, o.z), 20.0, 20.0, fz.atan2(fx), STONE);
            } else {
                self.line((o.x - 45.0, o.z), (o.x + 45.0, o.z), 90.0, STONE, 1.0);
            }
        }
    }

    /// World metres to this tile's pixels.
    fn to_px(&self, x: f64, z: f64) -> (f64, f64) {
        let (x0, z0, _) = tile_bounds(self.level, self.i, self.j);
        let mpp = self.mpp();
        ((x - x0) / mpp, (z - z0) / mpp)
    }

    fn blend(&mut self, px: i64, py: i64, c: [f32; 3], alpha: f32) {
        let n = TILE_PX as i64;
        if px < 0 || py < 0 || px >= n || py >= n {
            return;
        }
        let o = ((py * n + px) * 4) as usize;
        for ch in 0..3 {
            let old = self.rgba[o + ch] as f32 / 255.0;
            self.rgba[o + ch] = ((old + (c[ch] - old) * alpha).clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
        }
    }

    /// A line `width` metres wide (at least a pixel).
    fn line(&mut self, a: (f64, f64), b: (f64, f64), width: f64, c: [f32; 3], alpha: f32) {
        let (pa, pb) = (self.to_px(a.0, a.1), self.to_px(b.0, b.1));
        let len = (pb.0 - pa.0).hypot(pb.1 - pa.1);
        let w = (width / self.mpp()).max(1.0);
        let n = TILE_PX as f64;
        if pa.0.max(pb.0) < -w || pa.1.max(pb.1) < -w || pa.0.min(pb.0) > n + w || pa.1.min(pb.1) > n + w {
            return;
        }
        // stamp a square of the line's width every half pixel along it
        let steps = (len * 2.0).ceil().clamp(1.0, 20_000.0) as usize;
        let half = (w / 2.0).max(0.5);
        let mut last = (i64::MIN, i64::MIN);
        for s in 0..=steps {
            let f = s as f64 / steps as f64;
            let (x, y) = (pa.0 + (pb.0 - pa.0) * f, pa.1 + (pb.1 - pa.1) * f);
            let (cx, cy) = (x.floor() as i64, y.floor() as i64);
            if (cx, cy) == last {
                continue;
            }
            last = (cx, cy);
            let r = (half - 0.5).ceil() as i64;
            for dy in -r..=r {
                for dx in -r..=r {
                    self.blend(cx + dx, cy + dy, c, alpha);
                }
            }
        }
    }

    /// A filled rectangle `w` by `l` metres round `centre`, turned by `rot` (radians, about the up axis).
    fn rect(&mut self, centre: (f64, f64), w: f64, l: f64, rot: f64, c: [f32; 3]) {
        let (cs, sn) = (rot.cos(), rot.sin());
        let mpp = self.mpp();
        let (pcx, pcy) = self.to_px(centre.0, centre.1);
        let r = ((w.hypot(l) / 2.0) / mpp).ceil() as i64 + 1;
        for dy in -r..=r {
            for dx in -r..=r {
                let (px, py) = (pcx.floor() as i64 + dx, pcy.floor() as i64 + dy);
                // the pixel's centre in the building's own frame
                let (wx, wz) = ((px as f64 + 0.5) - pcx, (py as f64 + 0.5) - pcy);
                let (wx, wz) = (wx * mpp, wz * mpp);
                let (u, v) = (wx * cs - wz * sn, wx * sn + wz * cs);
                if u.abs() <= w / 2.0 + mpp * 0.3 && v.abs() <= l / 2.0 + mpp * 0.3 {
                    self.blend(px, py, c, 1.0);
                }
            }
        }
    }
}

/// How a spot looks from straight above: its height for the shading (the water's surface over water), its
/// colour, and whether it is left unshaded (water, cloud). `spacing` is the distance between samples, so finer
/// detail (the forest canopy) only shows where it can be seen.
fn look(t: &Terrain, x: f64, z: f64, spacing: f64) -> (f64, [f32; 3], bool) {
    let r = x.hypot(z);
    // the Cloudwall, and nothing but cloud beyond it
    let cloud = smooth(CLOUD_R - 60_000.0 * S, CLOUD_R + 60_000.0 * S, r + (noise(x, z, 90_000.0) as f64 - 0.5) * 120_000.0 * S);
    if cloud >= 1.0 {
        let billow = 0.86 + 0.14 * noise(x, z, 40_000.0) + 0.04 * noise(x, z, 9_000.0);
        return (0.0, [CLOUD[0] * billow, CLOUD[1] * billow, CLOUD[2] * billow], true);
    }
    // the open Rim Sea, far from any land, is deep water
    let s = if r > LAND_R + 300_000.0 && !crate::world::land_near(x, z, 0.0) { None } else { Some(t.sample(x, z)) };
    let (h, mut c, flat) = match s {
        None => (0.0, water(2_000.0 * S), true),
        Some(s) => {
            if let Some(level) = s.water {
                let mut c = water(level - s.h);
                if s.glow > 0.0 {
                    c = mix(c, [0.95, 0.35, 0.08], s.glow.min(1.0));
                }
                (level, c, true)
            } else {
                let mut c = s.col;
                if !s.canyon && s.glow == 0.0 {
                    // each region's key colour, a little stronger than on the ground
                    let w = t.region_mix_soft(x, z);
                    let mut tint = [0.0f32; 3];
                    for (k, wk) in w.iter().enumerate() {
                        for ch in 0..3 {
                            tint[ch] += *wk as f32 * TINT[k][ch];
                        }
                    }
                    let snowy = (s.col[0] + s.col[1] + s.col[2] > 2.6) as u8 as f32;
                    c = mix(c, tint, 0.16 * (1.0 - snowy));
                }
                if s.glow > 0.0 {
                    c = mix(c, [0.98, 0.42, 0.10], s.glow.min(1.0));
                }
                // forest: darker, and a mottled canopy where single crowns can be told apart
                if s.forest > 0.05 {
                    let f = s.forest.min(1.0);
                    let crowns = if spacing < 12.0 { noise(x, z, 6.0) } else { 0.5 };
                    let d = 1.0 - f * (0.16 + 0.22 * (crowns - 0.5));
                    c = mix([c[0] * d, c[1] * d, c[2] * d], [0.16, 0.34, 0.16], f * 0.25);
                }
                // the canyon darkens with depth
                if s.canyon {
                    let d = 1.0 - 0.45 * (-s.h / (45_000.0 * S)).clamp(0.0, 1.0) as f32;
                    c = [c[0] * d, c[1] * d, c[2] * d];
                }
                let h = if s.canyon { s.h } else { s.h.max(0.0) };
                (h, c, false)
            }
        }
    };
    if cloud > 0.0 {
        c = mix(c, CLOUD, cloud);
    }
    (h, c, flat || cloud > 0.5)
}

/// Water's colour by its depth: turquoise in the shallows, deep blue far down.
fn water(depth: f64) -> [f32; 3] {
    let shallow = [0.22, 0.64, 0.64];
    let mid = [0.11, 0.40, 0.58];
    let deep = [0.05, 0.17, 0.36];
    let a = smooth(0.0, 12.0, depth);
    let b = smooth(12.0, 1_500.0 * S, depth);
    mix(mix(shallow, mid, a), deep, b)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build(t: &Terrain, l: u32, i: u32, j: u32) -> MapTile {
        let mut m = MapTile::new(l, i, j);
        while !m.done() {
            m.build_rows(t, 7);
        }
        m
    }

    #[test]
    fn grid_names_squares() {
        // the centre of the island is the north-west corner of BD56 (55 squares east and south of the grid's corner)
        assert_eq!(GRID_STEP, 50_000.0);
        assert_eq!(grid_ref(0.0, 0.0).as_deref(), Some("BD56-00"));
        assert_eq!(grid_ref(-1.0, -1.0).as_deref(), Some("BC55-99"));
        assert_eq!(grid_ref(-GRID_HALF + 0.35 * GRID_STEP, -GRID_HALF + 0.72 * GRID_STEP).as_deref(), Some("A1-37"));
        assert_eq!(grid_ref(GRID_HALF - 1.0, GRID_HALF - 1.0).as_deref(), Some("DF110-99"));
        assert_eq!(grid_ref(GRID_HALF + 1.0, 0.0), None);
        assert_eq!((grid_col(25), grid_col(26), grid_col(51), grid_col(52)), ("Z".into(), "AA".into(), "AZ".into(), "BA".into()));
        // the whole island, and the whole sea out to the Cloudwall, is on the grid
        let t = Terrain::new();
        assert!(grid_ref(t.everest.0, t.everest.1).is_some());
        assert!(LAND_R < GRID_HALF && CLOUD_R < GRID_HALF);
        for k in 0..16 {
            let a = k as f64 / 16.0 * std::f64::consts::TAU;
            assert!(grid_ref(a.cos() * CLOUD_R, a.sin() * CLOUD_R).is_some());
        }
    }

    #[test]
    fn keys_round_trip() {
        assert_eq!(parse_key(&tile_key(5, 17, 3)), Some((5, 17, 3)));
        assert_eq!(parse_key("2/4/0"), None);
        assert_eq!(parse_key("14/0/0"), None);
        assert_eq!(parse_key("x"), None);
        let (x0, z0, s) = tile_bounds(1, 1, 0);
        assert_eq!((x0, z0, s), (0.0, -ROOT_HALF, ROOT_HALF));
    }

    #[test]
    fn whole_world_shows_island_sea_and_cloud() {
        let t = Terrain::new();
        let m = build(&t, 0, 0, 0);
        assert_eq!(m.rgba.len(), TILE_PX * TILE_PX * 4);
        let px = |x: f64, z: f64| {
            let (u, v) = m.to_px(x, z);
            let o = ((v as usize) * TILE_PX + u as usize) * 4;
            [m.rgba[o], m.rgba[o + 1], m.rgba[o + 2]]
        };
        // cloud in the corners, sea between, snow on Everest
        let c = px(-ROOT_HALF + 10_000.0, -ROOT_HALF + 10_000.0);
        assert!(c.iter().all(|&v| v > 200), "corner {c:?}");
        let sea = px(0.0, CLOUD_R * 0.7);
        assert!(sea[2] > sea[0] + 30, "sea {sea:?}");
        let ev = px(t.everest.0, t.everest.1);
        assert!(ev.iter().all(|&v| v > 150), "Everest {ev:?}");
    }

    #[test]
    fn close_up_shows_the_bridge_city() {
        let t = Terrain::new();
        // the finest tile over the middle of the bridge
        let (bx, bz) = t.bridge.centre;
        let n = 1u32 << MAX_LEVEL;
        let size = 2.0 * ROOT_HALF / n as f64;
        let (i, j) = (((bx + ROOT_HALF) / size) as u32, ((bz + ROOT_HALF) / size) as u32);
        let m = build(&t, MAX_LEVEL, i, j);
        let roofs = m.rgba.chunks(4).filter(|p| ROOF.iter().any(|r| (p[0] as f32 - r[0] * 255.0).abs() < 2.0 && (p[1] as f32 - r[1] * 255.0).abs() < 2.0)).count();
        assert!(roofs > 200, "{roofs} roof pixels");
        assert!(m.mpp() < 6.0);
    }
}
