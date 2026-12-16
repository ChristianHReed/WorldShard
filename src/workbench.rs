//! The workbench (stage 7 of the terrain editor plan, first pass, 2026-12-14): an empty plot apart from the world
//! where builds are made in 10 cm cubes, then saved as assets. A saved asset can take the place of one of the
//! game's models everywhere (`voxprops` in the game draws it instead).
//!
//! The plot is 32 × 32 m and 40 m tall (first pass), kept in chunks of 16 × 16 × 16 cubes, only those with
//! something in them. Tools: add, remove and paint a cube or a ball of cubes (mirrored across the middle if asked),
//! a box between two corners, a fill of one colour's connected cubes with another, and starting from any model as
//! cubes. Builds save as "WSVB" files (palette and runs), assets as "WSAS" (name, the model it replaces, what it
//! is made of, whether it sways, then the build).

use std::collections::{HashMap, HashSet};

use crate::meshgen::MeshData;
use crate::voxbuild::{self, VoxBuild};

/// Cube size (metres).
pub const CELL: f32 = 0.1;
/// The plot in cubes: x and z from -HALF to HALF - 1, y from 0 to HEIGHT - 1.
pub const HALF: i32 = 160;
pub const HEIGHT: i32 = 400;
const S: i32 = 16;

pub type ChunkKey = (i32, i32, i32);

/// What a tool does to the cubes it covers.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Op {
    Add(u32),
    Remove,
    Paint(u32),
}

/// The plot's cubes (each 0, air, or an sRGB colour + 1 as in `voxbuild`).
#[derive(Clone, Default)]
pub struct Bench {
    pub chunks: HashMap<ChunkKey, Vec<u32>>,
    /// chunks changed since the game last drew them
    pub dirty: HashSet<ChunkKey>,
}

fn inside(x: i32, y: i32, z: i32) -> bool {
    (-HALF..HALF).contains(&x) && (0..HEIGHT).contains(&y) && (-HALF..HALF).contains(&z)
}

fn split(x: i32, y: i32, z: i32) -> (ChunkKey, usize) {
    let k = (x.div_euclid(S), y.div_euclid(S), z.div_euclid(S));
    let (i, j, l) = (x.rem_euclid(S), y.rem_euclid(S), z.rem_euclid(S));
    (k, ((l * S + j) * S + i) as usize)
}

impl Bench {
    pub fn get(&self, x: i32, y: i32, z: i32) -> u32 {
        let (k, i) = split(x, y, z);
        self.chunks.get(&k).map_or(0, |c| c[i])
    }

    pub fn set(&mut self, x: i32, y: i32, z: i32, v: u32) {
        if !inside(x, y, z) {
            return;
        }
        let (k, i) = split(x, y, z);
        if v == 0 {
            let Some(c) = self.chunks.get_mut(&k) else { return };
            if c[i] != 0 {
                c[i] = 0;
                self.dirty.insert(k);
                if c.iter().all(|&v| v == 0) {
                    self.chunks.remove(&k);
                }
            }
            return;
        }
        let c = self.chunks.entry(k).or_insert_with(|| vec![0; (S * S * S) as usize]);
        if c[i] != v {
            c[i] = v;
            self.dirty.insert(k);
        }
    }

    /// How many cubes are solid.
    pub fn solid(&self) -> usize {
        self.chunks.values().map(|c| c.iter().filter(|&&v| v != 0).count()).sum()
    }

    fn apply(&mut self, x: i32, y: i32, z: i32, op: Op) {
        match op {
            Op::Add(c) => self.set(x, y, z, c),
            Op::Remove => self.set(x, y, z, 0),
            Op::Paint(c) => {
                if self.get(x, y, z) != 0 {
                    self.set(x, y, z, c);
                }
            }
        }
    }

    /// A cube of `size` cubes a side (or a ball that wide) round `at`, mirrored across x = 0 with `mirror`.
    pub fn shape(&mut self, at: [i32; 3], size: i32, ball: bool, op: Op, mirror: bool) {
        let size = size.clamp(1, 64);
        let lo = -(size - 1) / 2;
        let r2 = (size as f32 / 2.0).powi(2);
        let mut cells = Vec::new();
        for dz in lo..lo + size {
            for dy in lo..lo + size {
                for dx in lo..lo + size {
                    if ball {
                        let c = |d: i32| d as f32 - lo as f32 - (size as f32 - 1.0) / 2.0;
                        if c(dx) * c(dx) + c(dy) * c(dy) + c(dz) * c(dz) > r2 {
                            continue;
                        }
                    }
                    cells.push([at[0] + dx, at[1] + dy, at[2] + dz]);
                }
            }
        }
        for p in &cells {
            self.apply(p[0], p[1], p[2], op);
            if mirror {
                self.apply(-1 - p[0], p[1], p[2], op);
            }
        }
    }

    /// Every cube in the box between two corners (both in it).
    pub fn fill_box(&mut self, a: [i32; 3], b: [i32; 3], op: Op, mirror: bool) {
        let (lo, hi) = ([0, 1, 2].map(|k| a[k].min(b[k])), [0, 1, 2].map(|k| a[k].max(b[k])));
        // (at most a few million cubes)
        if (hi[0] - lo[0] + 1) as i64 * (hi[1] - lo[1] + 1) as i64 * (hi[2] - lo[2] + 1) as i64 > 4_000_000 {
            return;
        }
        for z in lo[2]..=hi[2] {
            for y in lo[1]..=hi[1] {
                for x in lo[0]..=hi[0] {
                    self.apply(x, y, z, op);
                    if mirror {
                        self.apply(-1 - x, y, z, op);
                    }
                }
            }
        }
    }

    /// The cubes joined to `at` (faces touching) that have its colour, given `colour` instead (at most `limit`).
    pub fn fill_colour(&mut self, at: [i32; 3], colour: u32, limit: usize) -> usize {
        let from = self.get(at[0], at[1], at[2]);
        if from == 0 || from == colour {
            return 0;
        }
        let mut stack = vec![at];
        let mut n = 0;
        while let Some(p) = stack.pop() {
            if n >= limit || self.get(p[0], p[1], p[2]) != from {
                continue;
            }
            self.set(p[0], p[1], p[2], colour);
            n += 1;
            for d in [[1, 0, 0], [-1, 0, 0], [0, 1, 0], [0, -1, 0], [0, 0, 1], [0, 0, -1]] {
                stack.push([p[0] + d[0], p[1] + d[1], p[2] + d[2]]);
            }
        }
        n
    }

    /// The first cube a ray (from and along, in metres from the plot's middle at its floor) meets, and the face
    /// it comes in by; or the floor (the cube under it, face up). Within `max` metres.
    pub fn ray(&self, from: [f64; 3], dir: [f64; 3], max: f64) -> Option<([i32; 3], [i32; 3])> {
        let c = CELL as f64;
        let l = (dir[0] * dir[0] + dir[1] * dir[1] + dir[2] * dir[2]).sqrt();
        if l < 1e-9 {
            return None;
        }
        let d = dir.map(|v| v / l);
        let p = from.map(|v| v / c);
        let mut cell = p.map(|v| v.floor() as i32);
        let step = d.map(|v| if v > 0.0 { 1 } else { -1 });
        let delta = d.map(|v| if v.abs() < 1e-12 { f64::INFINITY } else { 1.0 / v.abs() });
        let mut next = [0, 1, 2].map(|k| {
            if d[k] > 0.0 {
                (cell[k] as f64 + 1.0 - p[k]) * delta[k]
            } else {
                (p[k] - cell[k] as f64) * delta[k]
            }
        });
        let mut normal = [0, 0, 0];
        let limit = max / c;
        let mut t = 0.0;
        while t <= limit {
            if cell[1] < 0 && normal[1] == 1 {
                return Some((cell, normal));
            }
            if self.get(cell[0], cell[1], cell[2]) != 0 {
                return Some((cell, normal));
            }
            let k = if next[0] < next[1] && next[0] < next[2] { 0 } else if next[1] < next[2] { 1 } else { 2 };
            t = next[k];
            next[k] += delta[k];
            cell[k] += step[k];
            normal = [0, 0, 0];
            normal[k] = -step[k];
        }
        None
    }

    /// One chunk's faces (metres from the plot's middle at its floor).
    pub fn chunk_mesh(&self, k: ChunkKey) -> Option<MeshData> {
        let c = self.chunks.get(&k)?;
        let b = VoxBuild { cell: CELL, origin: [k.0 * S, k.1 * S, k.2 * S], dims: [S as usize; 3], cells: c.clone() };
        let m = voxbuild::mesh(&b);
        (!m.indices.is_empty()).then_some(m)
    }

    /// The plot's cubes as one build (just round what is there), cubes from the plot's middle at its floor.
    pub fn to_build(&self) -> Option<VoxBuild> {
        let (mut lo, mut hi) = ([i32::MAX; 3], [i32::MIN; 3]);
        for (k, c) in &self.chunks {
            for (i, &v) in c.iter().enumerate() {
                if v == 0 {
                    continue;
                }
                let i = i as i32;
                let p = [k.0 * S + i % S, k.1 * S + (i / S) % S, k.2 * S + i / (S * S)];
                for a in 0..3 {
                    lo[a] = lo[a].min(p[a]);
                    hi[a] = hi[a].max(p[a]);
                }
            }
        }
        if lo[0] > hi[0] {
            return None;
        }
        let dims = [0, 1, 2].map(|a| (hi[a] - lo[a] + 1) as usize);
        let mut cells = vec![0u32; dims[0] * dims[1] * dims[2]];
        for (k, c) in &self.chunks {
            for (i, &v) in c.iter().enumerate() {
                if v == 0 {
                    continue;
                }
                let i = i as i32;
                let p = [k.0 * S + i % S - lo[0], k.1 * S + (i / S) % S - lo[1], k.2 * S + i / (S * S) - lo[2]];
                cells[(p[2] as usize * dims[1] + p[1] as usize) * dims[0] + p[0] as usize] = v;
            }
        }
        Some(VoxBuild { cell: CELL, origin: lo, dims, cells })
    }

    /// Put a build on the plot (its own origin at the plot's middle, on the floor), after clearing it. Builds of
    /// other cube sizes are scaled to 10 cm.
    pub fn load(&mut self, b: &VoxBuild) {
        self.dirty.extend(self.chunks.keys().copied());
        self.chunks.clear();
        let f = (b.cell / CELL).round().max(1.0) as i32;
        for z in 0..b.dims[2] {
            for y in 0..b.dims[1] {
                for x in 0..b.dims[0] {
                    let v = b.at(x as i64, y as i64, z as i64);
                    if v == 0 {
                        continue;
                    }
                    let p = [(b.origin[0] + x as i32) * f, (b.origin[1] + y as i32) * f, (b.origin[2] + z as i32) * f];
                    for dz in 0..f {
                        for dy in 0..f {
                            for dx in 0..f {
                                self.set(p[0] + dx, p[1] + dy, p[2] + dz, v);
                            }
                        }
                    }
                }
            }
        }
    }

    pub fn clear(&mut self) {
        self.dirty.extend(self.chunks.keys().copied());
        self.chunks.clear();
    }
}

// --- files ---

/// A build as a file ("WSVB" version 1): cube size, origin, size, the colours used, then runs of (length u16,
/// colour u16: 0 air, k + 1 the k-th colour) through the cubes x fastest, then y, then z.
pub fn build_to_bytes(b: &VoxBuild) -> Vec<u8> {
    let mut palette: Vec<u32> = Vec::new();
    let mut index: HashMap<u32, u16> = HashMap::new();
    let mut runs: Vec<(u16, u16)> = Vec::new();
    for &v in &b.cells {
        let k = if v == 0 {
            0
        } else {
            *index.entry(v).or_insert_with(|| {
                palette.push(v);
                palette.len().min(65_535) as u16
            })
        };
        match runs.last_mut() {
            Some((n, c)) if *c == k && *n < u16::MAX => *n += 1,
            _ => runs.push((1, k)),
        }
    }
    let mut o = Vec::with_capacity(48 + palette.len() * 4 + runs.len() * 4);
    o.extend_from_slice(b"WSVB");
    o.extend_from_slice(&1u32.to_le_bytes());
    o.extend_from_slice(&b.cell.to_le_bytes());
    for v in b.origin {
        o.extend_from_slice(&v.to_le_bytes());
    }
    for d in b.dims {
        o.extend_from_slice(&(d as u32).to_le_bytes());
    }
    o.extend_from_slice(&(palette.len() as u32).to_le_bytes());
    for c in &palette {
        o.extend_from_slice(&c.to_le_bytes());
    }
    o.extend_from_slice(&(runs.len() as u32).to_le_bytes());
    for (n, c) in runs {
        o.extend_from_slice(&n.to_le_bytes());
        o.extend_from_slice(&c.to_le_bytes());
    }
    o
}

/// A build from its file; also returns how many bytes it took.
pub fn build_from_bytes(b: &[u8]) -> Result<(VoxBuild, usize), String> {
    let u32_at = |o: usize| -> Result<u32, String> { Ok(u32::from_le_bytes(b.get(o..o + 4).ok_or("cut short")?.try_into().unwrap())) };
    let u16_at = |o: usize| -> Result<u16, String> { Ok(u16::from_le_bytes(b.get(o..o + 2).ok_or("cut short")?.try_into().unwrap())) };
    if b.get(0..4) != Some(b"WSVB") {
        return Err("not a WorldShard build".into());
    }
    if u32_at(4)? != 1 {
        return Err("an unknown build version".into());
    }
    let cell = f32::from_bits(u32_at(8)?);
    let origin = [u32_at(12)? as i32, u32_at(16)? as i32, u32_at(20)? as i32];
    let dims = [u32_at(24)? as usize, u32_at(28)? as usize, u32_at(32)? as usize];
    let total = dims[0].checked_mul(dims[1]).and_then(|v| v.checked_mul(dims[2])).filter(|&v| v <= 64_000_000).ok_or("too big")?;
    if !(0.01..=10.0).contains(&cell) {
        return Err("a strange cube size".into());
    }
    let np = u32_at(36)? as usize;
    let mut o = 40;
    let mut palette = Vec::with_capacity(np.min(65_535));
    for _ in 0..np {
        palette.push(u32_at(o)?);
        o += 4;
    }
    let nr = u32_at(o)? as usize;
    o += 4;
    let mut cells = Vec::with_capacity(total);
    for _ in 0..nr {
        let (n, c) = (u16_at(o)? as usize, u16_at(o + 2)? as usize);
        o += 4;
        let v = if c == 0 { 0 } else { *palette.get(c - 1).ok_or("a colour not in the list")? };
        if cells.len() + n > total {
            return Err("too many cubes".into());
        }
        cells.extend(std::iter::repeat_n(v, n));
    }
    if cells.len() != total {
        return Err("too few cubes".into());
    }
    Ok((VoxBuild { cell, origin, dims, cells }, o))
}

/// What a thing is made of (for breaking; first pass).
pub const STUFFS: [&str; 5] = ["Wood", "Stone", "Plant", "Soil", "Metal"];

/// A saved asset: its name, the model it takes the place of (if any), what it is made of, whether it sways in
/// the wind, and its build.
#[derive(Clone, Debug, PartialEq)]
pub struct Asset {
    pub name: String,
    pub replaces: Option<u16>,
    pub stuff: u8,
    pub sway: bool,
    pub build: VoxBuild,
}

/// An asset as a file ("WSAS" version 1).
pub fn asset_to_bytes(a: &Asset) -> Vec<u8> {
    let mut o = Vec::new();
    o.extend_from_slice(b"WSAS");
    o.extend_from_slice(&1u32.to_le_bytes());
    let name = a.name.as_bytes();
    let n = name.len().min(200);
    o.extend_from_slice(&(n as u16).to_le_bytes());
    o.extend_from_slice(&name[..n]);
    o.extend_from_slice(&a.replaces.unwrap_or(u16::MAX).to_le_bytes());
    o.push(a.stuff);
    o.push(a.sway as u8);
    o.extend_from_slice(&build_to_bytes(&a.build));
    o
}

pub fn asset_from_bytes(b: &[u8]) -> Result<Asset, String> {
    if b.get(0..4) != Some(b"WSAS") {
        return Err("not a WorldShard asset".into());
    }
    if b.get(4..8) != Some(&1u32.to_le_bytes()[..]) {
        return Err("an unknown asset version".into());
    }
    let n = u16::from_le_bytes(b.get(8..10).ok_or("cut short")?.try_into().unwrap()) as usize;
    let name = String::from_utf8_lossy(b.get(10..10 + n).ok_or("cut short")?).into_owned();
    let o = 10 + n;
    let r = u16::from_le_bytes(b.get(o..o + 2).ok_or("cut short")?.try_into().unwrap());
    let stuff = *b.get(o + 2).ok_or("cut short")?;
    let sway = *b.get(o + 3).ok_or("cut short")? != 0;
    let (build, _) = build_from_bytes(&b[o + 4..])?;
    Ok(Asset { name, replaces: (r != u16::MAX).then_some(r), stuff, sway, build })
}

/// A build in cubes twice the size: a big cube is solid if any of its eight are, in their commonest colour.
pub fn halve(b: &VoxBuild) -> VoxBuild {
    let lo = b.origin.map(|v| v.div_euclid(2));
    let hi = [0, 1, 2].map(|k| (b.origin[k] + b.dims[k] as i32 - 1).div_euclid(2));
    let dims = [0, 1, 2].map(|k| (hi[k] - lo[k] + 1).max(1) as usize);
    let mut cells = vec![0u32; dims[0] * dims[1] * dims[2]];
    for z in 0..dims[2] {
        for y in 0..dims[1] {
            for x in 0..dims[0] {
                let mut seen: [(u32, u8); 8] = [(0, 0); 8];
                let mut used = 0;
                for d in 0..8 {
                    let p = [(lo[0] + x as i32) * 2 + (d & 1), (lo[1] + y as i32) * 2 + ((d >> 1) & 1), (lo[2] + z as i32) * 2 + ((d >> 2) & 1)];
                    let v = b.at((p[0] - b.origin[0]) as i64, (p[1] - b.origin[1]) as i64, (p[2] - b.origin[2]) as i64);
                    if v == 0 {
                        continue;
                    }
                    match seen[..used].iter_mut().find(|s| s.0 == v) {
                        Some(s) => s.1 += 1,
                        None => {
                            seen[used] = (v, 1);
                            used += 1;
                        }
                    }
                }
                if let Some(best) = seen[..used].iter().max_by_key(|s| s.1) {
                    cells[(z * dims[1] + y) * dims[0] + x] = best.0;
                }
            }
        }
    }
    VoxBuild { cell: b.cell * 2.0, origin: lo, dims, cells }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tools_add_remove_paint_mirror_box_and_fill() {
        let mut b = Bench::default();
        let red = voxbuild::pack([1.0, 0.0, 0.0]);
        let blue = voxbuild::pack([0.0, 0.0, 1.0]);
        b.shape([10, 5, 0], 3, false, Op::Add(red), true);
        assert_eq!(b.solid(), 54);
        assert_eq!(b.get(10, 5, 0), red);
        assert_eq!(b.get(-11, 5, 0), red, "mirrored");
        b.shape([10, 5, 0], 1, false, Op::Remove, false);
        assert_eq!(b.get(10, 5, 0), 0);
        b.shape([10, 5, 0], 3, false, Op::Paint(blue), false);
        assert_eq!(b.get(11, 5, 0), blue);
        assert_eq!(b.get(10, 5, 0), 0, "paint adds nothing");
        // a ball is rounder than its cube
        let mut ball = Bench::default();
        ball.shape([0, 20, 0], 9, true, Op::Add(red), false);
        assert!(ball.solid() > 250 && ball.solid() < 729);
        // a box, and one colour's joined cubes filled with another
        let mut bx = Bench::default();
        bx.fill_box([0, 0, 0], [3, 2, 1], Op::Add(red), false);
        assert_eq!(bx.solid(), 24);
        bx.set(9, 0, 0, red);
        assert_eq!(bx.fill_colour([0, 0, 0], blue, 1000), 24);
        assert_eq!(bx.get(9, 0, 0), red, "not joined");
        // nothing outside the plot
        bx.set(HALF, 0, 0, red);
        bx.set(0, -1, 0, red);
        assert_eq!(bx.solid(), 25);
        // removing the last cube of a chunk lets the chunk go
        let mut one = Bench::default();
        one.set(100, 100, 100, red);
        one.set(100, 100, 100, 0);
        assert!(one.chunks.is_empty() && !one.dirty.is_empty());
    }

    #[test]
    fn rays_find_cubes_and_the_floor() {
        let mut b = Bench::default();
        let red = voxbuild::pack([1.0, 0.0, 0.0]);
        b.set(0, 0, 0, red);
        // straight down onto the cube: its top face
        let (c, n) = b.ray([0.05, 2.0, 0.05], [0.0, -1.0, 0.0], 10.0).unwrap();
        assert_eq!((c, n), ([0, 0, 0], [0, 1, 0]));
        // from the side
        let (c, n) = b.ray([2.0, 0.05, 0.05], [-1.0, 0.0, 0.0], 10.0).unwrap();
        assert_eq!((c, n), ([0, 0, 0], [1, 0, 0]));
        // missing it: the floor (the cube under it, face up)
        let (c, n) = b.ray([1.05, 2.0, 1.05], [0.0, -1.0, 0.0], 10.0).unwrap();
        assert_eq!((c, n), ([10, -1, 10], [0, 1, 0]));
        assert!(b.ray([0.0, 2.0, 0.0], [0.0, 1.0, 0.0], 10.0).is_none());
    }

    #[test]
    fn builds_and_assets_are_kept_in_files() {
        let mut b = Bench::default();
        let red = voxbuild::pack([1.0, 0.0, 0.0]);
        let green = voxbuild::pack([0.0, 0.6, 0.1]);
        b.fill_box([-5, 0, -5], [4, 30, 4], Op::Add(red), false);
        b.shape([0, 32, 0], 11, true, Op::Add(green), false);
        let build = b.to_build().unwrap();
        assert_eq!(build.origin, [-5, 0, -5]);
        assert_eq!(build.solid(), b.solid());
        let bytes = build_to_bytes(&build);
        assert!(bytes.len() < build.cells.len(), "runs are smaller than the cubes: {} for {}", bytes.len(), build.cells.len());
        assert_eq!(build_from_bytes(&bytes).unwrap().0, build);
        let a = Asset { name: "Red post".into(), replaces: Some(3), stuff: 0, sway: true, build: build.clone() };
        let back = asset_from_bytes(&asset_to_bytes(&a)).unwrap();
        assert_eq!(back, a);
        assert!(asset_from_bytes(&asset_to_bytes(&a)[..30]).is_err());
        assert!(build_from_bytes(b"WSVB").is_err());
        // back on the plot: the same cubes
        let mut c = Bench::default();
        c.load(&build);
        assert_eq!(c.solid(), b.solid());
        assert_eq!(c.get(0, 32, 0), green);
        // coarser copies for drawing far off
        let h = halve(&build);
        assert_eq!(h.cell, 0.2);
        assert!(h.solid() * 8 >= build.solid() && h.solid() < build.solid());
        assert!(c.chunk_mesh((0, 0, 0)).is_some());
    }

    #[test]
    fn a_model_comes_onto_the_plot_as_cubes() {
        let m = crate::meshgen::model_data(0);
        let v = voxbuild::voxelize(&m, CELL);
        let mut b = Bench::default();
        b.load(&v);
        assert!(b.solid() > 1000, "{}", b.solid());
        // standing on the floor, round the middle
        let build = b.to_build().unwrap();
        assert!(build.origin[1] >= -2 && build.origin[0] < 0 && build.origin[2] < 0);
    }
}
