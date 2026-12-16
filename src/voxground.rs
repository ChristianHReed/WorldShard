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
    /// Lite quality (first pass): coarse soon, but still the voxel ground (dug ground is drawn by it).
    pub const LITE: Detail = Detail { near: [8.0, 20.0, 60.0], tiles: 1, cap: 250.0 };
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
    /// the water's level here (NaN where there is none), and whether it runs (a river)
    water: f32,
    river: bool,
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
                    Look { n, c: [c[0], c[1], c[2]], uv, soil: [soil[0], soil[1], soil[2]], water: s.water.map_or(f32::NAN, |w| w as f32), river: s.river }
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
        // (the water's level over a grid cell is the highest of its four corners', as the terrain draws it)
        let water = [a.water, b.water, c.water, d.water].iter().copied().filter(|w| !w.is_nan()).fold(f32::NAN, f32::max);
        let river = [a, b, c, d].iter().any(|p| p.river && !p.water.is_nan());
        Look { n: [n[0] / l, n[1] / l, n[2] / l], c: mix(a.c, b.c, c.c, d.c), uv: [if near.uv[0] < 0.0 { near.uv[0] } else { uv0 }, uv1], soil: near.soil, water, river }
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
    /// the water at rest over it (the sea, lakes and rivers), in columns: drawn see-through
    pub water: Option<MeshData>,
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

/// One column's side facing a neighbour: where it stands above the neighbour (`lo` to `hi`, metres; empty when
/// it doesn't), its skirt at the chunk's edge (`skirt` metres below the lower of the two tops; 0 inside the
/// chunk), its top cube's colour and the soil's.
#[derive(Clone, Copy, PartialEq)]
struct Side {
    lo: f64,
    hi: f64,
    skirt: f64,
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

/// Builds one chunk of voxel ground (with at most `cap` steps: see [`cube_for`]); a dug one from its cubes.
pub fn build(t: &Terrain, cache: &mut Cache, key: VKey, cap: f64, dug: &Dug) -> VChunk {
    let dug_mesh = dug.mesh(&key);
    let (x0, z0) = key.corner();
    let s = key.size();
    let (cx, cz) = key.centre();
    // heights a quarter of the chunk beyond it all round (for the columns next to it, however big its cubes)
    let lat = Lattice::new(t, cache, [x0 - s * 0.25, z0 - s * 0.25, x0 + s * 1.25, z0 + s * 1.25], [x0, z0, x0 + s, z0 + s]);
    // (a dug chunk is drawn from its cubes; its water at rest from its columns as they were, in 10 cm cubes)
    let c = if dug_mesh.is_some() { key.cell() } else { cube_for(&key, lat.relief(), cap) };
    let n = (s / c).round() as usize;
    // the columns' heights (in cubes), with one more column all round
    let g = n + 2;
    // (where the editor has sculpted, its heights; see `sculpt`)
    let edited = dug.edits.touches([x0 - c, z0 - c, x0 + s + c, z0 + s + c]);
    let height_of = |x: f64, z: f64| if edited { dug.edits.height_at(x, z).unwrap_or_else(|| lat.height(x, z)) } else { lat.height(x, z) };
    let mut hh = vec![0i32; g * g];
    for j in 0..g {
        for i in 0..g {
            let (x, z) = (x0 + (i as f64 - 0.5) * c, z0 + (j as f64 - 0.5) * c);
            hh[j * g + i] = (height_of(x, z) / c).round() as i32;
        }
    }
    let hc = |i: usize, j: usize| hh[(j + 1) * g + i + 1];
    // each column's look: its top cube's colour and the soil's, rounded so near colours merge
    let mut top_key = vec![0u32; n * n];
    let mut soil_key = vec![0u32; n * n];
    for j in 0..n {
        for i in 0..n {
            let (px, pz) = (x0 + (i as f64 + 0.5) * c, z0 + (j as f64 + 0.5) * c);
            let lk = lat.look(px, pz);
            let painted = if edited { dug.edits.paint_at(px, pz) } else { None };
            top_key[j * n + i] = match painted {
                Some(gnd) => quantise(painted_colour(gnd, px, pz)),
                None => quantise(lk.c),
            };
            soil_key[j * n + i] = quantise(lk.soil);
        }
    }
    let mut out = Mesher { m: MeshData::default(), cx, cz };
    // the ground's look at a point; where sculpted, its slope from the sculpted heights
    let look_at = |x: f64, z: f64| {
        let mut lk = lat.look(x, z);
        if edited && dug.edits.height_at(x, z).is_some() {
            let st = c.max(0.4);
            let (dx, dz) = ((height_of(x + st, z) - height_of(x - st, z)) / (2.0 * st), (height_of(x, z + st) - height_of(x, z - st)) / (2.0 * st));
            let l = (dx * dx + 1.0 + dz * dz).sqrt();
            lk.n = [(-dx / l) as f32, (1.0 / l) as f32, (-dz / l) as f32];
        }
        lk
    };
    let water = water_mesh(&lat, &hh, x0, z0, c, n, cx, cz, edited.then_some(&dug.edits));
    if let Some(m) = dug_mesh {
        return VChunk { key, centre: [cx, cz], mesh: Some(m), water };
    }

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
        let lo = hn.min(h) as f64 * c;
        Some(Side { lo, hi: h as f64 * c, skirt: if edge { skirt } else { 0.0 }, top: top_key[j * n + i], soil: soil_key[j * n + i] })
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
                // the top cube in the ground's colour, soil or rock below it; lit half as the ground's slope, so a
                // hillside of steps reads as a hillside. The skirt is lit as the ground (it only shows through the
                // hairline cracks between chunks, which then don't show).
                let lk = look_at(if di != 0 { plane } else { (b0m + b1m) / 2.0 }, if di != 0 { (b0m + b1m) / 2.0 } else { plane });
                let side_n = {
                    let v = [nrm[0] * 0.6, lk.n[1], nrm[2] * 0.6];
                    let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt().max(1e-6);
                    [v[0] / l, v[1] / l, v[2] / l]
                };
                let split = (sd.hi - c).max(sd.lo);
                let bands = [
                    (split, sd.hi, sd.top, side_n, lk.uv),
                    (sd.lo, split, sd.soil, side_n, [0.0f32, 0.6]),
                    (sd.lo - sd.skirt, sd.lo, sd.top, lk.n, lk.uv),
                ];
                for (lo, hi, colour, face_n, uv) in bands {
                    if hi - lo < 1e-6 {
                        continue;
                    }
                    let ps = match (di, dj) {
                        (1, _) => [[plane, lo, b0m], [plane, hi, b0m], [plane, hi, b1m], [plane, lo, b1m]],
                        (-1, _) => [[plane, lo, b0m], [plane, lo, b1m], [plane, hi, b1m], [plane, hi, b0m]],
                        (_, 1) => [[b0m, lo, plane], [b1m, lo, plane], [b1m, hi, plane], [b0m, hi, plane]],
                        _ => [[b0m, lo, plane], [b0m, hi, plane], [b1m, hi, plane], [b1m, lo, plane]],
                    };
                    out.quad(ps, [face_n; 4], colour_of(colour), [uv; 4]);
                }
                b = b1;
            }
        }
    }
    VChunk { key, centre: [cx, cz], mesh: (!out.m.is_empty()).then_some(out.m), water }
}

/// A painted ground type's colour (linear) at a point: its own, a little varied cube to cube.
fn painted_colour(g: u8, x: f64, z: f64) -> [f32; 3] {
    let c = crate::sculpt::GROUNDS[(g as usize).min(crate::sculpt::GROUNDS.len() - 1)].1;
    let h = ((x * 12.9898 + z * 78.233).sin() * 43758.5453).fract().abs() as f32;
    let v = 0.94 + 0.12 * h;
    let l = lin3([c[0] * v, c[1] * v, c[2] * v]);
    [l[0], l[1], l[2]]
}

/// The generator's tops of a finest chunk's 40 × 40 columns (metres, not rounded): where the editor starts from.
pub(crate) fn generated_tops(t: &Terrain, cache: &mut Cache, key: VKey) -> Vec<f32> {
    let (x0, z0) = key.corner();
    let s = key.size();
    let lat = Lattice::new(t, cache, [x0 - 1.0, z0 - 1.0, x0 + s + 1.0, z0 + s + 1.0], [x0, z0, x0 + s, z0 + s]);
    let mut v = Vec::with_capacity(N0 * N0);
    for j in 0..N0 {
        for i in 0..N0 {
            v.push(lat.height(x0 + (i as f64 + 0.5) * C0, z0 + (j as f64 + 0.5) * C0) as f32);
        }
    }
    v
}

/// The water's level is rounded to the finest cubes (10 cm) whatever the chunk's cubes, so the water is level
/// across chunks of every size.
fn water_top(level: f32) -> f64 {
    (level as f64 / C0).round() * C0
}

/// The water at rest over a chunk's columns (`hh`: their tops in cubes of `c`, with one more all round): a
/// column of water wherever the water's level is above the ground, its top merged into rectangles of one level
/// (at most 16 columns across, so its colour can follow the depth), and its side wherever it stands above what
/// is next to it (the steps of a river, water over a drop). The colour and the uv (how deep, how fast it runs)
/// are the terrain's water's, so it looks the same (the water shader's world-water mode).
#[allow(clippy::too_many_arguments)]
#[allow(clippy::too_many_arguments)]
fn water_mesh(lat: &Lattice, hh: &[i32], x0: f64, z0: f64, c: f64, n: usize, cx: f64, cz: f64, edits: Option<&crate::sculpt::Edits>) -> Option<MeshData> {
    let g = n + 2;
    // each column's water top (metres; NaN where there is none), with one more column all round
    let mut wt = vec![f64::NAN; g * g];
    let mut river = vec![false; g * g];
    for j in 0..g {
        for i in 0..g {
            let (x, z) = (x0 + (i as f64 - 0.5) * c, z0 + (j as f64 - 0.5) * c);
            let lk = lat.look(x, z);
            // (the editor's water in place of the generator's, where it was edited)
            let (level, run) = match edits.and_then(|e| e.water_at(x, z)) {
                Some((w, _)) if w == crate::sculpt::DRAINED => (f32::NAN, false),
                Some((w, f)) => (w, f),
                None => (lk.water, lk.river),
            };
            if !level.is_nan() {
                let top = water_top(level);
                if top > hh[j * g + i] as f64 * c + 1e-6 {
                    wt[j * g + i] = top;
                    river[j * g + i] = run;
                }
            }
        }
    }
    if (1..=n).all(|j| (1..=n).all(|i| wt[j * g + i].is_nan())) {
        return None;
    }
    let colour = |x: f64, z: f64, level: f64, run: bool| {
        let depth = (level - lat.height(x, z)).max(0.0) as f32;
        let lake = level > 0.5;
        let col = lin3(if lake { crate::meshgen::lake_colour(depth) } else { crate::meshgen::sea_colour(depth) });
        ([col[0], col[1], col[2], 1.0], [depth, if run { 0.45 } else { 0.0 }])
    };
    let mut out = Mesher { m: MeshData::default(), cx, cz };
    let at = |i: usize, j: usize| (j + 1) * g + i + 1;
    // the tops
    let mut done = vec![false; n * n];
    for j in 0..n {
        for i in 0..n {
            let w = wt[at(i, j)];
            if done[j * n + i] || w.is_nan() {
                continue;
            }
            let same = |a: usize, b: usize| !done[b * n + a] && wt[at(a, b)] == w;
            let mut i1 = i + 1;
            while i1 < n && i1 - i < 16 && same(i1, j) {
                i1 += 1;
            }
            let mut j1 = j + 1;
            'rows: while j1 < n && j1 - j < 16 {
                for a in i..i1 {
                    if !same(a, j1) {
                        break 'rows;
                    }
                }
                j1 += 1;
            }
            for b in j..j1 {
                done[b * n + i..b * n + i1].fill(true);
            }
            let (xa, xb, za, zb) = (x0 + i as f64 * c, x0 + i1 as f64 * c, z0 + j as f64 * c, z0 + j1 as f64 * c);
            let run = river[at(i, j)];
            let ps = [[xa, w, za], [xa, w, zb], [xb, w, zb], [xb, w, za]];
            let b0 = out.m.positions.len();
            let looks = ps.map(|p| colour(p[0], p[2], w, run));
            for (k, p) in ps.iter().enumerate() {
                out.m.positions.push([(p[0] - cx) as f32, p[1] as f32, (p[2] - cz) as f32]);
                out.m.normals.push([0.0, 1.0, 0.0]);
                out.m.colors.push(looks[k].0);
                out.m.uvs.push(looks[k].1);
            }
            let b0 = b0 as u32;
            out.m.indices.extend_from_slice(&[b0, b0 + 1, b0 + 2, b0, b0 + 2, b0 + 3]);
        }
    }
    // the sides: where the water stands above what is next to it (water or ground)
    for (di, dj) in [(1i64, 0i64), (-1, 0), (0, 1), (0, -1)] {
        let nrm = [di as f32, 0.0, dj as f32];
        for j in 0..n {
            for i in 0..n {
                let w = wt[at(i, j)];
                if w.is_nan() {
                    continue;
                }
                let (ni, nj) = ((i as i64 + 1 + di) as usize, (j as i64 + 1 + dj) as usize);
                let next = wt[nj * g + ni];
                let ground_here = hh[at(i, j)] as f64 * c;
                let below = if next.is_nan() { hh[nj * g + ni] as f64 * c } else { next };
                let lo = below.max(ground_here);
                if lo >= w - 1e-6 {
                    continue;
                }
                let plane_x = x0 + (i as f64 + if di == 1 { 1.0 } else { 0.0 }) * c;
                let plane_z = z0 + (j as f64 + if dj == 1 { 1.0 } else { 0.0 }) * c;
                let (xa, xb) = (x0 + i as f64 * c, x0 + (i + 1) as f64 * c);
                let (za, zb) = (z0 + j as f64 * c, z0 + (j + 1) as f64 * c);
                let ps = match (di, dj) {
                    (1, _) => [[plane_x, lo, za], [plane_x, w, za], [plane_x, w, zb], [plane_x, lo, zb]],
                    (-1, _) => [[plane_x, lo, za], [plane_x, lo, zb], [plane_x, w, zb], [plane_x, w, za]],
                    (_, 1) => [[xa, lo, plane_z], [xb, lo, plane_z], [xb, w, plane_z], [xa, w, plane_z]],
                    _ => [[xa, lo, plane_z], [xa, w, plane_z], [xb, w, plane_z], [xb, lo, plane_z]],
                };
                let (col, uv) = colour((xa + xb) / 2.0, (za + zb) / 2.0, w, river[at(i, j)]);
                out.quad(ps, [nrm; 4], col, [[2.0, uv[1]]; 4]);
            }
        }
    }
    (!out.m.is_empty()).then_some(out.m)
}

// ── digging ──

/// Cubes (10 cm) to a side of a finest chunk.
const N0: usize = 40;
/// The finest cube (metres).
const C0: f64 = 0.1;
/// How deep the ground can be dug below a chunk's lowest column (cubes: 3 m).
const DIG_CUBES: i32 = 30;
/// How far a dug chunk's skirts hang below the tops of the undug ground next to it (cubes).
const DUG_SKIRT: i32 = 4;

/// A finest chunk (4 m, 10 cm cubes) that has been dug: every cube in it, from `DIG_CUBES` below its lowest column
/// up to its highest, as bits, and how its columns looked before.
#[derive(Clone)]
pub struct DugChunk {
    y0: i32,
    ny: i32,
    bits: Vec<u64>,
    /// the columns' tops before digging (cubes), with one more column all round
    hh: Vec<i32>,
    top: Vec<u32>,
    soil: Vec<u32>,
    nrm: Vec<[f32; 3]>,
    uv: Vec<[f32; 2]>,
    /// counts up each time it is dug, so the game knows to build it again
    pub gen: u32,
}

impl DugChunk {
    fn new(t: &Terrain, cache: &mut Cache, key: VKey, edits: &crate::sculpt::Edits) -> DugChunk {
        let (x0, z0) = key.corner();
        let s = key.size();
        let lat = Lattice::new(t, cache, [x0 - 1.0, z0 - 1.0, x0 + s + 1.0, z0 + s + 1.0], [x0, z0, x0 + s, z0 + s]);
        let g = N0 + 2;
        let mut hh = vec![0i32; g * g];
        for j in 0..g {
            for i in 0..g {
                let (x, z) = (x0 + (i as f64 - 0.5) * C0, z0 + (j as f64 - 0.5) * C0);
                hh[j * g + i] = (edits.height_at(x, z).unwrap_or_else(|| lat.height(x, z)) / C0).round() as i32;
            }
        }
        let (mut top, mut soil, mut nrm, mut uv) = (Vec::with_capacity(N0 * N0), Vec::with_capacity(N0 * N0), Vec::with_capacity(N0 * N0), Vec::with_capacity(N0 * N0));
        let (mut lo, mut hi) = (i32::MAX, i32::MIN);
        for j in 0..N0 {
            for i in 0..N0 {
                let (px, pz) = (x0 + (i as f64 + 0.5) * C0, z0 + (j as f64 + 0.5) * C0);
                let lk = lat.look(px, pz);
                top.push(match edits.paint_at(px, pz) {
                    Some(gnd) => quantise(painted_colour(gnd, px, pz)),
                    None => quantise(lk.c),
                });
                soil.push(quantise(lk.soil));
                nrm.push(lk.n);
                uv.push(lk.uv);
                let h = hh[(j + 1) * g + i + 1];
                lo = lo.min(h);
                hi = hi.max(h);
            }
        }
        let y0 = lo - DIG_CUBES;
        let ny = (hi - y0).max(1);
        let mut ch = DugChunk { y0, ny, bits: vec![0u64; (N0 * N0 * ny as usize).div_ceil(64)], hh, top, soil, nrm, uv, gen: 0 };
        for j in 0..N0 {
            for i in 0..N0 {
                for y in y0..ch.h(i, j) {
                    let b = ch.idx(i, j, y);
                    ch.bits[b / 64] |= 1 << (b % 64);
                }
            }
        }
        ch
    }
    fn idx(&self, i: usize, j: usize, y: i32) -> usize {
        (j * N0 + i) * self.ny as usize + (y - self.y0) as usize
    }
    /// Is the cube at (i, j) in the chunk, `y` cubes up from sea level, solid?
    pub fn solid(&self, i: usize, j: usize, y: i32) -> bool {
        if y < self.y0 {
            return true;
        }
        if y >= self.y0 + self.ny {
            return false;
        }
        let b = self.idx(i, j, y);
        self.bits[b / 64] >> (b % 64) & 1 == 1
    }
    /// Take a cube out (true if there was one).
    fn clear(&mut self, i: usize, j: usize, y: i32) -> bool {
        if !self.solid(i, j, y) || y < self.y0 {
            return false;
        }
        let b = self.idx(i, j, y);
        self.bits[b / 64] &= !(1 << (b % 64));
        true
    }
    /// The column's top before digging (cubes).
    fn h(&self, i: usize, j: usize) -> i32 {
        self.hh[(j + 1) * (N0 + 2) + i + 1]
    }
    /// The same, for the column next to the chunk too (i, j from -1 to N0).
    fn hb(&self, i: i64, j: i64) -> i32 {
        self.hh[((j + 1) as usize) * (N0 + 2) + (i + 1) as usize]
    }
    /// The cube's colour key: the top cube of a column in the ground's colour, the rest soil.
    fn colour(&self, i: usize, j: usize, y: i32) -> u32 {
        if y == self.h(i, j) - 1 {
            self.top[j * N0 + i]
        } else {
            self.soil[j * N0 + i]
        }
    }
}

/// Every chunk of ground that has been dug.
#[derive(Default, Clone)]
pub struct Dug {
    pub chunks: std::collections::HashMap<VKey, DugChunk>,
    /// the editor's sculpting and painting (see `sculpt`); its running count and changed squares also tell of digs
    pub edits: crate::sculpt::Edits,
}

/// What a dig took out: each cube's middle (world metres) and colour (linear), and the chunks it changed.
#[derive(Default)]
pub struct Carved {
    pub cubes: Vec<([f64; 3], [f32; 3])>,
    pub chunks: Vec<VKey>,
}

/// The finest cube a coordinate (metres) is in, counted from the world's middle.
fn cube_of(v: f64) -> i64 {
    (v / C0).floor() as i64
}

/// The finest chunk a column of cubes is in, and the column's place in it.
fn locate(gi: i64, gj: i64) -> (VKey, usize, usize) {
    let n = N0 as i64;
    (VKey { level: 0, ix: gi.div_euclid(n), iz: gj.div_euclid(n) }, gi.rem_euclid(n) as usize, gj.rem_euclid(n) as usize)
}

impl Dug {
    /// Dig out the cubes whose middles are within `r` of `centre` (world metres). Every chunk it reaches (and the
    /// ones a cube further) becomes diggable the first time. Digging only takes cubes away, so the same digs in any
    /// order leave the same ground.
    pub fn carve(&mut self, t: &Terrain, cache: &mut Cache, centre: [f64; 3], r: f64) -> Carved {
        let (i0, i1) = (cube_of(centre[0] - r) - 1, cube_of(centre[0] + r) + 1);
        let (j0, j1) = (cube_of(centre[2] - r) - 1, cube_of(centre[2] + r) + 1);
        let (y0, y1) = ((((centre[1] - r) / C0).floor() as i32), (((centre[1] + r) / C0).floor() as i32));
        let n = N0 as i64;
        let mut out = Carved::default();
        for kz in j0.div_euclid(n)..=j1.div_euclid(n) {
            for kx in i0.div_euclid(n)..=i1.div_euclid(n) {
                let k = VKey { level: 0, ix: kx, iz: kz };
                let edits = &self.edits;
                self.chunks.entry(k).or_insert_with(|| DugChunk::new(t, cache, k, edits));
                out.chunks.push(k);
            }
        }
        for gj in j0..=j1 {
            for gi in i0..=i1 {
                let (k, i, j) = locate(gi, gj);
                let ch = self.chunks.get_mut(&k).expect("made diggable above");
                for y in y0..=y1 {
                    let p = [(gi as f64 + 0.5) * C0, (y as f64 + 0.5) * C0, (gj as f64 + 0.5) * C0];
                    let d = ((p[0] - centre[0]).powi(2) + (p[1] - centre[1]).powi(2) + (p[2] - centre[2]).powi(2)).sqrt();
                    if d > r || y <= ch.y0 {
                        continue;
                    }
                    let colour = ch.colour(i, j, y);
                    if ch.clear(i, j, y) {
                        let c = colour_of(colour);
                        out.cubes.push((p, [c[0], c[1], c[2]]));
                    }
                }
            }
        }
        for k in &out.chunks {
            if let Some(ch) = self.chunks.get_mut(k) {
                ch.gen += 1;
            }
        }
        self.edits.rev += 1;
        self.edits.changed.push((self.edits.rev, [centre[0] - r - C0, centre[2] - r - C0, centre[0] + r + C0, centre[2] + r + C0]));
        out
    }

    /// Is the finest cube at (x, y, z) (world metres) solid? None where its chunk hasn't been dug.
    pub fn solid(&self, x: f64, y: f64, z: f64) -> Option<bool> {
        let (k, i, j) = locate(cube_of(x), cube_of(z));
        Some(self.chunks.get(&k)?.solid(i, j, (y / C0).floor() as i32))
    }

    /// The top of the ground in the column at (x, z), at or below `from_y`, where its chunk has been dug (None
    /// where it hasn't): what to stand on.
    pub fn ground(&self, x: f64, z: f64, from_y: f64) -> Option<f64> {
        let (k, i, j) = locate(cube_of(x), cube_of(z));
        let Some(ch) = self.chunks.get(&k) else {
            // sculpted but not dug: the sculpted top, in cubes
            return self.edits.height_at(x, z).map(|h| (h / C0).round() * C0);
        };
        let mut y = ((from_y / C0).floor() as i32).min(ch.y0 + ch.ny);
        while y >= ch.y0 {
            if ch.solid(i, j, y) {
                return Some((y + 1) as f64 * C0);
            }
            y -= 1;
        }
        Some(ch.y0 as f64 * C0)
    }

    /// The bottom of a hole dug in the column at (x, z): None where nothing has been dug out of its top.
    pub fn dug_ground(&self, x: f64, z: f64) -> Option<f64> {
        let (k, i, j) = locate(cube_of(x), cube_of(z));
        let ch = self.chunks.get(&k)?;
        let h = ch.h(i, j);
        if ch.solid(i, j, h - 1) {
            return None;
        }
        self.ground(x, z, (h - 1) as f64 * C0)
    }

    /// The changes count of a finest chunk (0 if it hasn't been dug).
    pub fn gen(&self, k: &VKey) -> u32 {
        self.chunks.get(k).map_or(0, |c| c.gen)
    }

    /// The mesh of a dug chunk (positions from its middle), or None if it hasn't been dug.
    pub fn mesh(&self, key: &VKey) -> Option<MeshData> {
        let ch = self.chunks.get(key)?;
        let (x0, z0) = key.corner();
        let (cx, cz) = key.centre();
        let n = N0 as i64;
        let (bi, bj) = (key.ix * n, key.iz * n);
        // solidity of any cube by the chunk (i, j from -1 to N0). Next to ground that hasn't been dug, the faces
        // go a few cubes below its top (skirts).
        let solid = |i: i64, y: i32, j: i64, face: bool| -> bool {
            if (0..n).contains(&i) && (0..n).contains(&j) {
                return ch.solid(i as usize, j as usize, y);
            }
            let (k, a, b) = locate(bi + i, bj + j);
            match self.chunks.get(&k) {
                Some(nb) => nb.solid(a, b, y),
                None => y < ch.hb(i, j) - if face { DUG_SKIRT } else { 0 },
            }
        };
        let mut ylo = ch.y0;
        for (dx, dz) in [(1i64, 0i64), (-1, 0), (0, 1), (0, -1)] {
            if let Some(nb) = self.chunks.get(&VKey { level: 0, ix: key.ix + dx, iz: key.iz + dz }) {
                ylo = ylo.min(nb.y0);
            }
        }
        let yhi = ch.y0 + ch.ny;
        let mut out = Mesher { m: MeshData::default(), cx, cz };
        let up = [0.0f32, 1.0, 0.0];
        let soil_uv = [0.0f32, 0.6];
        // flat faces: up and down, one layer at a time
        let mut mask = vec![0u64; N0 * N0];
        for y in ylo..yhi {
            for (dy, plane) in [(1i32, (y + 1) as f64 * C0), (-1, y as f64 * C0)] {
                let mut any = false;
                for j in 0..N0 {
                    for i in 0..N0 {
                        let s = ch.solid(i, j, y) && !ch.solid(i, j, y + dy);
                        // (the top cube's top keeps the ground's slope for its light: a flag in the key)
                        mask[j * N0 + i] = if s {
                            any = true;
                            let top = dy == 1 && y == ch.h(i, j) - 1;
                            ch.colour(i, j, y) as u64 | (top as u64) << 32
                        } else {
                            0
                        };
                    }
                }
                if !any {
                    continue;
                }
                for (a0, a1, b0, b1, key) in greedy(&mut mask, N0, N0) {
                    let (xa, xb, za, zb) = (x0 + a0 as f64 * C0, x0 + a1 as f64 * C0, z0 + b0 as f64 * C0, z0 + b1 as f64 * C0);
                    let col = colour_of(key as u32);
                    let top = key >> 32 & 1 == 1;
                    let (nr, uv) = if top { (ch.nrm[b0 * N0 + a0], ch.uv[b0 * N0 + a0]) } else { (up, soil_uv) };
                    if dy == 1 {
                        out.quad([[xa, plane, za], [xa, plane, zb], [xb, plane, zb], [xb, plane, za]], [nr; 4], col, [uv; 4]);
                    } else {
                        out.quad([[xa, plane, za], [xb, plane, za], [xb, plane, zb], [xa, plane, zb]], [[0.0, -1.0, 0.0]; 4], col, [soil_uv; 4]);
                    }
                }
            }
        }
        // upright faces: across x, then across z, one slice at a time (a runs along the slice, b up)
        let rows = (yhi - ylo) as usize;
        let mut mask = vec![0u64; N0 * rows];
        for (dx, dz) in [(1i64, 0i64), (-1, 0), (0, 1), (0, -1)] {
            let nrm = [dx as f32, 0.0, dz as f32];
            for slice in 0..n {
                let mut any = false;
                for b in 0..rows {
                    let y = ylo + b as i32;
                    for a in 0..n {
                        let (i, j) = if dx != 0 { (slice, a) } else { (a, slice) };
                        let s = solid(i, y, j, false) && !solid(i + dx, y, j + dz, true);
                        mask[b * N0 + a as usize] = if s {
                            any = true;
                            ch.colour(i as usize, j as usize, y) as u64
                        } else {
                            0
                        };
                    }
                }
                if !any {
                    continue;
                }
                let plane = if dx == 1 {
                    x0 + (slice + 1) as f64 * C0
                } else if dx == -1 {
                    x0 + slice as f64 * C0
                } else if dz == 1 {
                    z0 + (slice + 1) as f64 * C0
                } else {
                    z0 + slice as f64 * C0
                };
                for (a0, a1, b0, b1, key) in greedy(&mut mask, N0, rows) {
                    let (lo, hi) = ((ylo + b0 as i32) as f64 * C0, (ylo + b1 as i32) as f64 * C0);
                    let col = colour_of(key as u32);
                    let (p0, p1) = if dx != 0 { (z0 + a0 as f64 * C0, z0 + a1 as f64 * C0) } else { (x0 + a0 as f64 * C0, x0 + a1 as f64 * C0) };
                    let ps = match (dx, dz) {
                        (1, _) => [[plane, lo, p0], [plane, hi, p0], [plane, hi, p1], [plane, lo, p1]],
                        (-1, _) => [[plane, lo, p0], [plane, lo, p1], [plane, hi, p1], [plane, hi, p0]],
                        (_, 1) => [[p0, lo, plane], [p1, lo, plane], [p1, hi, plane], [p0, hi, plane]],
                        _ => [[p0, lo, plane], [p0, hi, plane], [p1, hi, plane], [p1, lo, plane]],
                    };
                    out.quad(ps, [nrm; 4], col, [soil_uv; 4]);
                }
            }
        }
        (!out.m.is_empty()).then_some(out.m)
    }
}

/// The fewest rectangles of one key in a mask (`na` across, `nb` down; 0 is empty), clearing it as it goes:
/// (a0, a1, b0, b1, key), end-exclusive.
fn greedy(mask: &mut [u64], na: usize, nb: usize) -> Vec<(usize, usize, usize, usize, u64)> {
    let mut out = Vec::new();
    for b in 0..nb {
        let mut a = 0;
        while a < na {
            let k = mask[b * na + a];
            if k == 0 {
                a += 1;
                continue;
            }
            let mut a1 = a + 1;
            while a1 < na && mask[b * na + a1] == k {
                a1 += 1;
            }
            let mut b1 = b + 1;
            'rows: while b1 < nb {
                for aa in a..a1 {
                    if mask[b1 * na + aa] != k {
                        break 'rows;
                    }
                }
                b1 += 1;
            }
            for bb in b..b1 {
                mask[bb * na + a..bb * na + a1].fill(0);
            }
            out.push((a, a1, b, b1, k));
            a = a1;
        }
    }
    out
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
            let ch = build(&t, &mut Cache::default(), k, Detail::FULL.cap, &Dug::default());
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
                // (skirts are upright but carry the ground's normal: lit as the ground)
                let upright = cr[1].abs() < 1e-6 * (cr[0].abs() + cr[2].abs()).max(1e-12);
                if upright && nn[1] > 0.9 {
                    continue;
                }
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
                    let ch = build(&t, &mut cache, *k, detail.cap, &Dug::default());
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

#[cfg(test)]
mod dig_tests {
    use super::*;

    #[test]
    fn digging_takes_cubes_out_and_you_stand_in_the_hole() {
        let t = Terrain::new();
        let mut cache = Cache::default();
        let mut dug = Dug::default();
        let (x, z) = crate::meshgen::spawn_point();
        let (x, z) = (x + 1.37, z - 2.11);
        let top = top_at(&t, 0, x, z);
        assert!(dug.ground(x, z, top + 1.0).is_none() && dug.dug_ground(x, z).is_none());
        // four blows straight down, each on the bottom of the hole so far
        let mut litres = 0;
        for _ in 0..4 {
            let bottom = dug.ground(x, z, top + 1.0).unwrap_or(top);
            let c = dug.carve(&t, &mut cache, [x, bottom, z], 0.45);
            assert!(!c.cubes.is_empty() && !c.chunks.is_empty());
            litres += c.cubes.len();
        }
        let bottom = dug.ground(x, z, top + 1.0).unwrap();
        assert!(top - bottom > 1.0, "hole {:.2} m deep", top - bottom);
        assert_eq!(dug.dug_ground(x, z), Some(bottom));
        // a 10 cm cube is a litre: four balls of 0.45 m, overlapping, are a few hundred litres
        assert!((300..1600).contains(&litres), "{litres} litres");
        // the same digs again change nothing
        let again = dug.carve(&t, &mut cache, [x, top, z], 0.45);
        assert!(again.cubes.is_empty());
        // ground beside the hole is untouched
        assert_eq!(dug.dug_ground(x + 1.5, z), None);
        // it can't be dug below its bottom layer
        for _ in 0..60 {
            let b = dug.ground(x, z, top + 1.0).unwrap();
            dug.carve(&t, &mut cache, [x, b, z], 0.45);
        }
        let floor = dug.ground(x, z, top + 1.0).unwrap();
        assert!(top - floor < 4.6 && top - floor > 2.5, "floor {:.2} below", top - floor);
    }

    #[test]
    fn a_dug_chunk_is_closed_and_wound_right() {
        let t = Terrain::new();
        let mut cache = Cache::default();
        let mut dug = Dug::default();
        let (x, z) = crate::meshgen::spawn_point();
        // a hole right on a chunk's corner: four chunks dug, each drawn
        let (cx, cz) = ((x / 4.0).floor() * 4.0, (z / 4.0).floor() * 4.0);
        let top = top_at(&t, 0, cx, cz);
        let c = dug.carve(&t, &mut cache, [cx, top, cz], 0.6);
        assert!(c.chunks.len() >= 4);
        for k in &c.chunks {
            let m = dug.mesh(k).expect("faces");
            for q in m.indices.chunks(3) {
                let [a, b, cc] = [q[0], q[1], q[2]].map(|v| m.positions[v as usize]);
                let (u, v) = ([b[0] - a[0], b[1] - a[1], b[2] - a[2]], [cc[0] - a[0], cc[1] - a[1], cc[2] - a[2]]);
                let cr = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
                let nn = m.normals[q[0] as usize];
                assert!(cr[0] * nn[0] + cr[1] * nn[1] + cr[2] * nn[2] > 0.0);
            }
            // the hole's floor and walls are there: faces below the ground's top
            assert!(m.positions.iter().any(|p| (p[1] as f64) < top - 0.3));
        }
        // a chunk that wasn't dug has no mesh of its own here
        assert!(dug.mesh(&VKey::of(0, cx + 20.0, cz)).is_none());
        // and building it goes the dug way
        let k = c.chunks[0];
        let b = build(&t, &mut cache, k, Detail::FULL.cap, &dug);
        assert_eq!(b.mesh.map(|m| m.triangle_count()), dug.mesh(&k).map(|m| m.triangle_count()));
    }
}

#[cfg(test)]
mod water_tests {
    use super::*;

    #[test]
    fn the_sea_lies_level_over_the_voxel_ground() {
        let t = Terrain::new();
        let mut cache = Cache::default();
        // the beach of the water test: a 20 m chunk reaching into the sea
        let k = VKey::of(1, -304_617.0 - 18.0, 255_613.0 + 18.0);
        let ch = build(&t, &mut cache, k, Detail::FULL.cap, &Dug::default());
        let w = ch.water.expect("the sea");
        let tops: Vec<f32> = w.positions.iter().zip(&w.normals).filter(|(_, n)| n[1] > 0.5).map(|(p, _)| p[1]).collect();
        assert!(!tops.is_empty() && tops.iter().all(|&y| y.abs() < 1e-4), "the sea's top at 0 m");
        assert_eq!(w.positions.len(), w.uvs.len());
        // inland, no water
        let (sx, sz) = crate::meshgen::spawn_point();
        assert!(build(&t, &mut cache, VKey::of(0, sx, sz), Detail::FULL.cap, &Dug::default()).water.is_none());
    }
}
