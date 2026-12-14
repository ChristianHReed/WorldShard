//! Voxel ground (first pass, 2026-12-13): the ground near the player as voxels, in 200 m tiles.
//!
//! The world is cut into 200 m tiles, 25 to a side of a 5 km grid square. The tiles round the player are drawn
//! as voxel ground: columns of cubes standing on the ground the terrain draws (its 8 m triangles, as
//! `meshgen::drawn_height`), the top cube of each column in the ground's own colour, soil or rock under it. The
//! cubes are 10 cm next to the player and bigger further off, in four steps, each in chunks of its own size:
//!
//! | level | chunk | cube | columns |
//! |---|---|---|---|
//! | 0 | 4 m (the voxel engine's chunk) | 10 cm | 40 × 40 |
//! | 1 | 20 m | 25 cm | 80 × 80 |
//! | 2 | 100 m | 1 m | 100 × 100 |
//! | 3 | 200 m (a tile) | 2.5 m | 80 × 80 |
//!
//! Each chunk is one mesh: the tops merged into the fewest rectangles of one height and colour, and a side
//! wherever a column stands above its neighbour (merged along their runs). Hidden faces are never made, and
//! every face is wound counter-clockwise from outside, so back faces can be culled. Skirts along each chunk's
//! edges hide the cracks between chunks of different cube sizes, and between the voxel ground and the smooth
//! land beyond it. The tops keep the ground's smooth slope for their light, so hills are still shaded as hills.
//!
//! Everything here is in the game's metres (the quarter-size world).

use crate::meshgen::{finest_cell, ground_look, lin3, tri_interp, MeshData};
use crate::world::Terrain;

/// The side of a tile (metres).
pub const TILE: f64 = 200.0;
/// Each level's chunk side and cube size (metres).
pub const LEVELS: [(f64, f64); 4] = [(4.0, 0.1), (20.0, 0.25), (100.0, 1.0), (200.0, 2.5)];
/// How far each level's skirts hang below its edges (metres).
const SKIRT: [f64; 4] = [0.4, 1.2, 3.0, 12.0];
/// Colour steps per channel (sRGB): near colours become one, so flat ground merges into big faces.
const COLOUR_STEPS: f32 = 24.0;

/// One chunk of voxel ground: its level and where it is (in chunks of its level's size from the world's middle).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct VKey {
    pub level: u8,
    pub ix: i64,
    pub iz: i64,
}

impl VKey {
    pub fn size(&self) -> f64 {
        LEVELS[self.level as usize].0
    }
    pub fn cell(&self) -> f64 {
        LEVELS[self.level as usize].1
    }
    /// Columns to a side.
    pub fn n(&self) -> usize {
        (self.size() / self.cell()).round() as usize
    }
    /// The corner with the smallest x and z.
    pub fn corner(&self) -> (f64, f64) {
        (self.ix as f64 * self.size(), self.iz as f64 * self.size())
    }
    pub fn centre(&self) -> (f64, f64) {
        let (x, z) = self.corner();
        let h = self.size() / 2.0;
        (x + h, z + h)
    }
    /// The chunk of `level` that (x, z) is in.
    pub fn of(level: u8, x: f64, z: f64) -> VKey {
        let s = LEVELS[level as usize].0;
        VKey { level, ix: (x / s).floor() as i64, iz: (z / s).floor() as i64 }
    }
    /// The chunks of the next finer level that make up this one.
    pub fn children(&self) -> Vec<VKey> {
        if self.level == 0 {
            return Vec::new();
        }
        let lv = self.level - 1;
        let k = (self.size() / LEVELS[lv as usize].0).round() as i64;
        let mut v = Vec::with_capacity((k * k) as usize);
        for j in 0..k {
            for i in 0..k {
                v.push(VKey { level: lv, ix: self.ix * k + i, iz: self.iz * k + j });
            }
        }
        v
    }
    /// Do the two chunks' squares overlap?
    pub fn overlaps(&self, o: &VKey) -> bool {
        let ((ax, az), (bx, bz)) = (self.corner(), o.corner());
        let (sa, sb) = (self.size(), o.size());
        let e = 1e-6;
        ax < bx + sb - e && bx < ax + sa - e && az < bz + sb - e && bz < az + sa - e
    }
    /// Distance across the ground from (x, z) to the nearest point of the chunk (0 inside it).
    pub fn distance_to(&self, x: f64, z: f64) -> f64 {
        let (x0, z0) = self.corner();
        let s = self.size();
        let dx = (x0 - x).max(x - (x0 + s)).max(0.0);
        let dz = (z0 - z).max(z - (z0 + s)).max(0.0);
        dx.hypot(dz)
    }
}

/// The tile (x, z) is in.
pub fn tile_of(x: f64, z: f64) -> (i64, i64) {
    ((x / TILE).floor() as i64, (z / TILE).floor() as i64)
}

/// The square of tiles drawn as voxel ground: the player's tile and `r` tiles all round it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Zone {
    pub tx: i64,
    pub tz: i64,
    pub r: i64,
}

impl Zone {
    pub fn around(x: f64, z: f64, r: i64) -> Zone {
        let (tx, tz) = tile_of(x, z);
        Zone { tx, tz, r }
    }
    /// Its square: x0, z0, x1, z1.
    pub fn rect(&self) -> [f64; 4] {
        let (a, b) = ((self.tx - self.r) as f64 * TILE, (self.tz - self.r) as f64 * TILE);
        let (c, d) = ((self.tx + self.r + 1) as f64 * TILE, (self.tz + self.r + 1) as f64 * TILE);
        [a, b, c, d]
    }
    pub fn holds(&self, k: &VKey) -> bool {
        let [a, b, c, d] = self.rect();
        let (x, z) = k.centre();
        x > a && x < c && z > b && z < d
    }
}

/// How near the player each cube size is used: a chunk takes the next finer cubes while its nearest point is
/// closer than `near[level - 1]` (metres, counting the player's height above the ground).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Detail {
    pub near: [f64; 3],
    /// tiles round the player's own (1: a square of 3 × 3 tiles, 600 m across)
    pub tiles: i64,
    /// the most steps (columns across × cubes of rise) a chunk may have: steeper chunks take bigger cubes
    pub cap: f64,
}

impl Detail {
    /// Computers and iPads (first pass): 10 cm cubes within 20 m, 25 cm within 50 m, 1 m within 200 m.
    pub const FULL: Detail = Detail { near: [20.0, 50.0, 200.0], tiles: 1, cap: 600.0 };
    /// Phones (first pass): the same square, coarser sooner.
    pub const PHONE: Detail = Detail { near: [14.0, 36.0, 120.0], tiles: 1, cap: 400.0 };
}

/// The chunks to draw round (x, z), nearest first: each tile of the zone, split into finer chunks near the player.
pub fn select(zone: &Zone, x: f64, z: f64, above: f64, d: &Detail) -> Vec<VKey> {
    let mut out = Vec::new();
    let mut stack = Vec::new();
    for tz in zone.tz - zone.r..=zone.tz + zone.r {
        for tx in zone.tx - zone.r..=zone.tx + zone.r {
            stack.push(VKey { level: 3, ix: tx, iz: tz });
        }
    }
    while let Some(k) = stack.pop() {
        let dist = k.distance_to(x, z).hypot(above.max(0.0));
        if k.level > 0 && dist < d.near[k.level as usize - 1] {
            stack.extend(k.children());
        } else {
            out.push(k);
        }
    }
    out.sort_by(|a, b| a.distance_to(x, z).total_cmp(&b.distance_to(x, z)).then(a.cmp(b)));
    out
}

/// One point of the terrain's 8 m grid, as the terrain draws it.
#[derive(Clone, Copy, Debug)]
struct Look {
    n: [f32; 3],
    /// linear colour
    c: [f32; 3],
    /// ground detail: sand, rock
    uv: [f32; 2],
    /// what is under the top cube (linear)
    soil: [f32; 3],
}

/// The terrain's 8 m grid points already worked out, shared by the chunks built one after another (neighbouring
/// chunks share their edge points, and the finer chunks the coarser ones' points).
#[derive(Default)]
pub struct Cache {
    h: std::collections::HashMap<(i64, i64), f64>,
    look: std::collections::HashMap<(i64, i64), Look>,
}

impl Cache {
    /// Forget everything once it holds more than `max` points.
    pub fn trim(&mut self, max: usize) {
        if self.h.len() + self.look.len() > max {
            self.h.clear();
            self.look.clear();
        }
    }
    pub fn len(&self) -> usize {
        self.h.len() + self.look.len()
    }
}

/// The terrain's 8 m grid: heights over one rectangle and looks over another (inside it).
struct Lattice {
    /// the heights' first point and how many each way
    hi0: i64,
    hj0: i64,
    hni: usize,
    /// the looks' first point and how many each way
    i0: i64,
    j0: i64,
    ni: usize,
    nj: usize,
    cell: f64,
    o: f64,
    h: Vec<f64>,
    look: Vec<Look>,
}

impl Lattice {
    /// Heights over `hb` (x0, z0, x1, z1), looks over `lb`.
    fn new(t: &Terrain, cache: &mut Cache, hb: [f64; 4], lb: [f64; 4]) -> Lattice {
        let cell = finest_cell();
        let o = -crate::lod::ROOT_SIZE / 2.0;
        let span = |b: [f64; 4]| {
            let (i0, j0) = (((b[0] - o) / cell).floor() as i64, ((b[1] - o) / cell).floor() as i64);
            let (i1, j1) = (((b[2] - o) / cell).floor() as i64 + 1, ((b[3] - o) / cell).floor() as i64 + 1);
            (i0, j0, (i1 - i0 + 1) as usize, (j1 - j0 + 1) as usize)
        };
        let (li0, lj0, lni, lnj) = span(lb);
        let (hi0, hj0, hni, hnj) = span(hb);
        // (the heights reach one point past the looks all round, for their slopes)
        let (hi0, hj0) = (hi0.min(li0 - 1), hj0.min(lj0 - 1));
        let hni = (hni as i64).max(li0 + lni as i64 + 1 - hi0) as usize;
        let hnj = (hnj as i64).max(lj0 + lnj as i64 + 1 - hj0) as usize;
        let mut h = vec![0.0; hni * hnj];
        for j in 0..hnj {
            for i in 0..hni {
                let (gi, gj) = (hi0 + i as i64, hj0 + j as i64);
                h[j * hni + i] = *cache.h.entry((gi, gj)).or_insert_with(|| t.height(o + gi as f64 * cell, o + gj as f64 * cell));
            }
        }
        let hg = |i: i64, j: i64| h[((j - hj0) as usize) * hni + (i - hi0) as usize];
        let mut look = Vec::with_capacity(lni * lnj);
        for j in 0..lnj as i64 {
            for i in 0..lni as i64 {
                let (gi, gj) = (li0 + i, lj0 + j);
                let lk = *cache.look.entry((gi, gj)).or_insert_with(|| {
                    let (x, z) = (o + gi as f64 * cell, o + gj as f64 * cell);
                    let s = t.sample(x, z);
                    let (n, c, uv) = ground_look(&s, hg(gi - 1, gj), hg(gi + 1, gj), hg(gi, gj - 1), hg(gi, gj + 1), cell);
                    let rocky = uv[1] > 0.5;
                    let soil = if rocky { [0.47, 0.44, 0.40] } else { crate::breakage::soil_colour(&s) };
                    let soil = lin3([soil[0] as f32, soil[1] as f32, soil[2] as f32]);
                    Look { n, c: [c[0], c[1], c[2]], uv, soil: [soil[0], soil[1], soil[2]] }
                });
                look.push(lk);
            }
        }
        Lattice { hi0, hj0, hni, i0: li0, j0: lj0, ni: lni, nj: lnj, cell, o, h, look }
    }

    /// How far the ground rises across the looks' rectangle (metres).
    fn relief(&self) -> f64 {
        let (mut lo, mut hi) = (f64::MAX, f64::MIN);
        for j in self.j0..self.j0 + self.nj as i64 {
            for i in self.i0..self.i0 + self.ni as i64 {
                let h = self.hgt(i, j);
                lo = lo.min(h);
                hi = hi.max(h);
            }
        }
        hi - lo
    }

    fn hgt(&self, i: i64, j: i64) -> f64 {
        self.h[((j - self.hj0) as usize) * self.hni + (i - self.hi0) as usize]
    }

    /// The ground at (x, z) as the terrain's triangles draw it.
    fn height(&self, x: f64, z: f64) -> f64 {
        let (gx, gz) = ((x - self.o) / self.cell, (z - self.o) / self.cell);
        let (i, j) = (gx.floor(), gz.floor());
        let (u, w) = (gx - i, gz - j);
        let (i, j) = (i as i64, j as i64);
        tri_interp(self.hgt(i, j), self.hgt(i + 1, j), self.hgt(i, j + 1), self.hgt(i + 1, j + 1), u, w)
    }

    /// The ground's look at (x, z), between the grid's points.
    fn look(&self, x: f64, z: f64) -> Look {
        let (gx, gz) = ((x - self.o) / self.cell, (z - self.o) / self.cell);
        let (fi, fj) = (gx.floor(), gz.floor());
        let (u, w) = ((gx - fi) as f32, (gz - fj) as f32);
        let i = ((fi as i64 - self.i0).clamp(0, self.ni as i64 - 2)) as usize;
        let j = ((fj as i64 - self.j0).clamp(0, self.nj as i64 - 2)) as usize;
        let at = |a: usize, b: usize| &self.look[b * self.ni + a];
        let (a, b, c, d) = (at(i, j), at(i + 1, j), at(i, j + 1), at(i + 1, j + 1));
        let mix = |p: [f32; 3], q: [f32; 3], r: [f32; 3], s: [f32; 3]| {
            let mut o = [0f32; 3];
            for k in 0..3 {
                o[k] = (p[k] * (1.0 - u) + q[k] * u) * (1.0 - w) + (r[k] * (1.0 - u) + s[k] * u) * w;
            }
            o
        };
        let n = mix(a.n, b.n, c.n, d.n);
        let l = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt().max(1e-6);
        let uv0 = (a.uv[0] * (1.0 - u) + b.uv[0] * u) * (1.0 - w) + (c.uv[0] * (1.0 - u) + d.uv[0] * u) * w;
        let uv1 = (a.uv[1] * (1.0 - u) + b.uv[1] * u) * (1.0 - w) + (c.uv[1] * (1.0 - u) + d.uv[1] * u) * w;
        // (the canyon's rock beds and the ground beside them don't blend: the nearest point's says)
        let near = [a, b, c, d][(u > 0.5) as usize + 2 * (w > 0.5) as usize];
        Look { n: [n[0] / l, n[1] / l, n[2] / l], c: mix(a.c, b.c, c.c, d.c), uv: [if near.uv[0] < 0.0 { near.uv[0] } else { uv0 }, uv1], soil: near.soil }
    }
}

/// Linear light to its step (0..=COLOUR_STEPS) in sRGB, for 4096 levels of light.
fn steps_lut() -> &'static [u8; 4096] {
    static LUT: std::sync::OnceLock<[u8; 4096]> = std::sync::OnceLock::new();
    LUT.get_or_init(|| {
        let mut l = [0u8; 4096];
        for (i, v) in l.iter_mut().enumerate() {
            *v = ((i as f32 / 4095.0).powf(1.0 / 2.2) * COLOUR_STEPS).round() as u8;
        }
        l
    })
}

/// A colour (linear) rounded to `COLOUR_STEPS` per channel in sRGB: its key.
fn quantise(c: [f32; 3]) -> u32 {
    let lut = steps_lut();
    let q = |v: f32| lut[(v.clamp(0.0, 1.0) * 4095.0) as usize] as u32;
    q(c[0]) << 16 | q(c[1]) << 8 | q(c[2])
}

/// The colour (linear) a key stands for.
fn colour_of(key: u32) -> [f32; 4] {
    let d = |q: u32| (q as f32 / COLOUR_STEPS).powf(2.2);
    [d(key >> 16 & 255), d(key >> 8 & 255), d(key & 255), 1.0]
}

/// A built chunk: where its middle is, and its mesh (positions from the middle; None if it has no faces).
pub struct VChunk {
    pub key: VKey,
    pub centre: [f64; 2],
    pub mesh: Option<MeshData>,
}

struct Mesher {
    m: MeshData,
    cx: f64,
    cz: f64,
}

impl Mesher {
    /// A quad with corners in counter-clockwise order from its front.
    fn quad(&mut self, p: [[f64; 3]; 4], n: [[f32; 3]; 4], c: [f32; 4], uv: [[f32; 2]; 4]) {
        let b = self.m.positions.len() as u32;
        for k in 0..4 {
            self.m.positions.push([(p[k][0] - self.cx) as f32, p[k][1] as f32, (p[k][2] - self.cz) as f32]);
            self.m.normals.push(n[k]);
            self.m.colors.push(c);
            self.m.uvs.push(uv[k]);
        }
        self.m.indices.extend_from_slice(&[b, b + 1, b + 2, b, b + 2, b + 3]);
    }
}

/// One column's side facing a neighbour: from `lo` to `hi` (metres), its top cube's colour and the soil's.
#[derive(Clone, Copy, PartialEq)]
struct Side {
    lo: f64,
    hi: f64,
    top: u32,
    soil: u32,
}

/// Cube sizes a chunk may take (metres); each chunk uses those that divide its side.
const CUBES: [f64; 19] = [0.1, 0.2, 0.25, 0.4, 0.5, 0.8, 1.0, 2.0, 2.5, 4.0, 5.0, 8.0, 10.0, 20.0, 25.0, 40.0, 50.0, 100.0, 200.0];

/// The cube size for a chunk of `key`'s level whose ground rises `relief` metres across it: its level's own, or
/// bigger where the ground is steep, so it has at most `cap` steps (columns across times cubes of rise).
pub fn cube_for(key: &VKey, relief: f64, cap: f64) -> f64 {
    let size = key.size();
    let fits = |c: f64| ((size / c).round() - size / c).abs() < 1e-9;
    // (at least four columns across: the heights round a chunk reach a quarter of it)
    let mut best = size / 4.0;
    for &c in CUBES.iter().filter(|&&c| c >= key.cell() - 1e-9 && c <= size / 4.0 + 1e-9 && fits(c)) {
        best = c;
        if (size / c) * (relief / c).max(1.0) <= cap {
            break;
        }
    }
    best
}

/// Builds one chunk of voxel ground (with at most `cap` steps: see [`cube_for`]).
pub fn build(t: &Terrain, cache: &mut Cache, key: VKey, cap: f64) -> VChunk {
    let (x0, z0) = key.corner();
    let s = key.size();
    let (cx, cz) = key.centre();
    // heights a quarter of the chunk beyond it all round (for the columns next to it, however big its cubes)
    let lat = Lattice::new(t, cache, [x0 - s * 0.25, z0 - s * 0.25, x0 + s * 1.25, z0 + s * 1.25], [x0, z0, x0 + s, z0 + s]);
    let c = cube_for(&key, lat.relief(), cap);
    let n = (s / c).round() as usize;
    // the columns' heights (in cubes), with one more column all round
    let g = n + 2;
    let mut hh = vec![0i32; g * g];
    for j in 0..g {
        for i in 0..g {
            let (x, z) = (x0 + (i as f64 - 0.5) * c, z0 + (j as f64 - 0.5) * c);
            hh[j * g + i] = (lat.height(x, z) / c).round() as i32;
        }
    }
    let hc = |i: usize, j: usize| hh[(j + 1) * g + i + 1];
    // each column's look: its top cube's colour and the soil's, rounded so near colours merge
    let mut top_key = vec![0u32; n * n];
    let mut soil_key = vec![0u32; n * n];
    for j in 0..n {
        for i in 0..n {
            let lk = lat.look(x0 + (i as f64 + 0.5) * c, z0 + (j as f64 + 0.5) * c);
            top_key[j * n + i] = quantise(lk.c);
            soil_key[j * n + i] = quantise(lk.soil);
        }
    }
    let mut out = Mesher { m: MeshData::default(), cx, cz };
    let look_at = |x: f64, z: f64| lat.look(x, z);

    // the tops: the fewest rectangles of one height and colour
    let mut done = vec![false; n * n];
    for j in 0..n {
        for i in 0..n {
            if done[j * n + i] {
                continue;
            }
            let (h, k) = (hc(i, j), top_key[j * n + i]);
            let same = |a: usize, b: usize| hc(a, b) == h && top_key[b * n + a] == k;
            let mut i1 = i + 1;
            while i1 < n && !done[j * n + i1] && same(i1, j) {
                i1 += 1;
            }
            let mut j1 = j + 1;
            'rows: while j1 < n {
                for a in i..i1 {
                    if done[j1 * n + a] || !same(a, j1) {
                        break 'rows;
                    }
                }
                j1 += 1;
            }
            for b in j..j1 {
                done[b * n + i..b * n + i1].fill(true);
            }
            let y = h as f64 * c;
            let (xa, xb) = (x0 + i as f64 * c, x0 + i1 as f64 * c);
            let (za, zb) = (z0 + j as f64 * c, z0 + j1 as f64 * c);
            // counter-clockwise from above: (xa, za), (xa, zb), (xb, zb), (xb, za)
            let ps = [[xa, y, za], [xa, y, zb], [xb, y, zb], [xb, y, za]];
            let ls = ps.map(|p| look_at(p[0], p[2]));
            out.quad(ps, ls.map(|l| l.n), colour_of(k), ls.map(|l| l.uv));
        }
    }

    // the sides: wherever a column stands above its neighbour, and all along the chunk's edges (the skirts)
    let skirt = SKIRT[key.level as usize].max(c * 2.0);
    let side_of = |i: usize, j: usize, ni: i64, nj: i64, edge: bool| -> Option<Side> {
        let h = hc(i, j);
        let hn = hh[((j as i64 + 1 + nj) as usize) * g + (i as i64 + 1 + ni) as usize];
        if hn >= h && !edge {
            return None;
        }
        let lo = if edge { hn.min(h) as f64 * c - skirt } else { hn as f64 * c };
        Some(Side { lo, hi: h as f64 * c, top: top_key[j * n + i], soil: soil_key[j * n + i] })
    };
    // (direction, its normal; along which axis the faces of a row run)
    for (di, dj) in [(1i64, 0i64), (-1, 0), (0, 1), (0, -1)] {
        let nrm = [di as f32, 0.0, dj as f32];
        for a in 0..n {
            // a runs across the faces' direction; b along the run
            let mut b = 0;
            while b < n {
                let (i, j) = if di != 0 { (a, b) } else { (b, a) };
                let edge = (di == 1 && i == n - 1) || (di == -1 && i == 0) || (dj == 1 && j == n - 1) || (dj == -1 && j == 0);
                let Some(sd) = side_of(i, j, di, dj, edge) else {
                    b += 1;
                    continue;
                };
                let mut b1 = b + 1;
                while b1 < n {
                    let (i2, j2) = if di != 0 { (a, b1) } else { (b1, a) };
                    if side_of(i2, j2, di, dj, edge) != Some(sd) {
                        break;
                    }
                    b1 += 1;
                }
                // the face's plane and its run
                let (b0m, b1m) = if di != 0 { (z0 + b as f64 * c, z0 + b1 as f64 * c) } else { (x0 + b as f64 * c, x0 + b1 as f64 * c) };
                let plane = if di == 1 {
                    x0 + (a + 1) as f64 * c
                } else if di == -1 {
                    x0 + a as f64 * c
                } else if dj == 1 {
                    z0 + (a + 1) as f64 * c
                } else {
                    z0 + a as f64 * c
                };
                // the top cube in the ground's colour, soil or rock below it
                let split = (sd.hi - c).max(sd.lo);
                let bands = [(split, sd.hi, sd.top, 0.0f32), (sd.lo, split, sd.soil, 0.6)];
                for (lo, hi, colour, rock) in bands {
                    if hi - lo < 1e-6 {
                        continue;
                    }
                    let ps = match (di, dj) {
                        (1, _) => [[plane, lo, b0m], [plane, hi, b0m], [plane, hi, b1m], [plane, lo, b1m]],
                        (-1, _) => [[plane, lo, b0m], [plane, lo, b1m], [plane, hi, b1m], [plane, hi, b0m]],
                        (_, 1) => [[b0m, lo, plane], [b1m, lo, plane], [b1m, hi, plane], [b0m, hi, plane]],
                        _ => [[b0m, lo, plane], [b0m, hi, plane], [b1m, hi, plane], [b1m, lo, plane]],
                    };
                    let uv = if rock > 0.0 { [0.0, rock] } else { look_at(ps[0][0], ps[0][2]).uv };
                    out.quad(ps, [nrm; 4], colour_of(colour), [uv; 4]);
                }
                b = b1;
            }
        }
    }
    VChunk { key, centre: [cx, cz], mesh: (!out.m.is_empty()).then_some(out.m) }
}

/// The height of the voxel ground's top at (x, z) for a chunk of `level` (metres): the ground as the terrain
/// draws it, rounded to the level's cubes.
pub fn top_at(t: &Terrain, level: u8, x: f64, z: f64) -> f64 {
    let c = LEVELS[level as usize].1;
    let (cx, cz) = (((x / c).floor() + 0.5) * c, ((z / c).floor() + 0.5) * c);
    (crate::meshgen::drawn_height(t, cx, cz) / c).round() * c
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn levels_nest_in_tiles_and_grid_squares() {
        // tiles fit the 5 km grid squares exactly, and each level's chunks fit the next
        assert_eq!((5_000.0 / TILE).fract(), 0.0);
        assert_eq!(LEVELS[3].0, TILE);
        for w in LEVELS.windows(2) {
            assert_eq!((w[1].0 / w[0].0).fract(), 0.0);
        }
        for (size, cell) in LEVELS {
            assert!(((size / cell).round() - size / cell).abs() < 1e-9);
        }
        let k = VKey { level: 3, ix: -3, iz: 7 };
        let kids = k.children();
        assert_eq!(kids.len(), 4);
        assert!(kids.iter().all(|c| k.overlaps(c) && c.level == 2));
        assert_eq!(kids[0].children().len(), 25);
        assert_eq!(VKey::of(0, -0.05, 3.99), VKey { level: 0, ix: -1, iz: 0 });
    }

    #[test]
    fn select_covers_the_zone_once_finest_near_the_player() {
        let (x, z) = (1_234.5, -875.3);
        let zone = Zone::around(x, z, 1);
        let keys = select(&zone, x, z, 1.7, &Detail::FULL);
        // the chunks cover the zone's square exactly, without overlapping
        let area: f64 = keys.iter().map(|k| k.size() * k.size()).sum();
        let [a, b, c, d] = zone.rect();
        assert!((area - (c - a) * (d - b)).abs() < 1e-3, "{area}");
        for (n, k) in keys.iter().enumerate() {
            assert!(zone.holds(k));
            assert!(keys[n + 1..].iter().all(|o| !o.overlaps(k)));
        }
        // the player's own chunk is 10 cm cubes, and it comes first
        assert_eq!(keys[0], VKey::of(0, x, z));
        assert!(keys.iter().filter(|k| k.distance_to(x, z) > 200.0).all(|k| k.level >= 2));
        assert!(keys.iter().any(|k| k.level == 3) && keys.iter().filter(|k| k.level == 0).all(|k| k.distance_to(x, z) < 50.0));
        // high up, nothing fine
        assert!(select(&zone, x, z, 300.0, &Detail::FULL).iter().all(|k| k.level == 3));
    }

    #[test]
    fn the_ground_stands_where_the_terrain_draws_it() {
        let t = Terrain::new();
        let (sx, sz) = crate::meshgen::spawn_point();
        for level in 0..4u8 {
            let k = VKey::of(level, sx, sz);
            let ch = build(&t, &mut Cache::default(), k, Detail::FULL.cap);
            let m = ch.mesh.expect("faces");
            assert_eq!(m.positions.len(), m.uvs.len());
            assert_eq!(m.indices.len() % 6, 0);
            // every top is within a cube (and the rounding) of the drawn ground under it
            let c = k.size() / 40.0;
            let mut tops = 0;
            for q in m.indices.chunks(6) {
                let p = q[..3].iter().map(|&v| m.positions[v as usize]).collect::<Vec<_>>();
                if m.normals[q[0] as usize][1] > 0.3 && p.iter().all(|v| v[1] == p[0][1]) {
                    let (x, z) = ((p[0][0] + p[2][0]) as f64 / 2.0 + ch.centre[0], (p[0][2] + p[2][2]) as f64 / 2.0 + ch.centre[1]);
                    let drawn = crate::meshgen::drawn_height(&t, x, z);
                    assert!((p[0][1] as f64 - drawn).abs() < c * 0.5 + 0.06 + 8.0 * c, "level {level}: top {} drawn {drawn:.2}", p[0][1]);
                    tops += 1;
                }
            }
            assert!(tops > 0);
            // faces wound counter-clockwise from outside: each triangle's normal agrees with the one it carries
            for q in m.indices.chunks(3) {
                let [a, b, cc] = [q[0], q[1], q[2]].map(|v| m.positions[v as usize]);
                let (u, v) = ([b[0] - a[0], b[1] - a[1], b[2] - a[2]], [cc[0] - a[0], cc[1] - a[1], cc[2] - a[2]]);
                let cr = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
                let nn = m.normals[q[0] as usize];
                assert!(cr[0] * nn[0] + cr[1] * nn[1] + cr[2] * nn[2] > 0.0, "level {level}: a face wound the wrong way");
            }
        }
        assert!((top_at(&t, 0, sx, sz) - crate::meshgen::drawn_height(&t, sx, sz)).abs() < 0.1);
    }
}

#[cfg(test)]
mod measure {
    use super::*;

    /// How many chunks and triangles the voxel ground takes round each fast-travel place, and how long it takes
    /// to build (run with --ignored --nocapture).
    #[test]
    #[ignore]
    fn voxel_ground_cost() {
        let t = Terrain::new();
        let mut places = crate::places::places(&t);
        let (sx, sz) = crate::meshgen::spawn_point();
        places.retain(|p| !p.name.contains("summit"));
        println!("{:<28} {:>5} {:>5} {:>5} {:>5} {:>9} {:>8} {:>7}", "place", "L0", "L1", "L2", "L3", "triangles", "build ms", "max ms");
        let mut spots: Vec<(String, f64, f64)> = vec![("start".into(), sx, sz)];
        spots.extend(places.iter().take(14).map(|p| (p.name.to_string(), p.x, p.z)));
        for detail in [Detail::FULL, Detail::PHONE] {
            for (name, x, z) in &spots {
                let zone = Zone::around(*x, *z, detail.tiles);
                let keys = select(&zone, *x, *z, 1.7, &detail);
                let mut per = [0usize; 4];
                let mut per_t = [0usize; 4];
                let mut cache = Cache::default();
                let (mut tris, mut tot, mut max) = (0usize, 0.0f64, 0.0f64);
                for k in &keys {
                    let t0 = std::time::Instant::now();
                    let ch = build(&t, &mut cache, *k, detail.cap);
                    let ms = t0.elapsed().as_secs_f64() * 1000.0;
                    tot += ms;
                    max = max.max(ms);
                    per[k.level as usize] += 1;
                    let n = ch.mesh.map_or(0, |m| m.triangle_count());
                    tris += n;
                    per_t[k.level as usize] += n;
                }
                println!("{:<28} {:>5} {:>5} {:>5} {:>5} {:>9} {:>8.0} {:>7.1}  by level {:?}", name.chars().take(28).collect::<String>(), per[0], per[1], per[2], per[3], tris, tot, max, per_t);
            }
            println!();
        }
    }
}

#[cfg(test)]
mod views {
    /// Where to look at the voxel ground (prints the places' positions; run with --ignored --nocapture).
    #[test]
    #[ignore]
    fn voxel_views() {
        let t = crate::world::Terrain::new();
        let (sx, sz) = crate::meshgen::spawn_point();
        println!("start {sx:.0} {sz:.0}");
        for p in crate::places::places(&t) {
            println!("{} {:.0} {:.0} ground {:.0}", p.name, p.x, p.z, crate::meshgen::drawn_height(&t, p.x, p.z));
        }
    }
}
