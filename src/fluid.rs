//! The voxel water and lava in a zone around the player (first pass, 2026-12-08).
//!
//! The zone is a grid of 0.5 m cells, a few dozen metres across, that moves with the player. In it the engine's
//! cellular water ([`crate::voxel::water`], an exact port) runs: water falls, spreads, fills dug holes and levels
//! out. Additions for WorldShard:
//! - **Edges held at their level.** The sea, lakes and rivers go on beyond the zone, so the cells on its edge are
//!   kept at the level of the water there: a hole dug from the shore fills from the whole sea, not just the few
//!   cells inside the zone. Where the level differs along the edge (a river runs downhill), water comes in at the
//!   high edge and leaves at the low one, so rivers keep flowing through the zone.
//! - **Lava** is a second fluid, thicker and much slower, kept at its level at the edges the same way. Where lava
//!   touches water, the lava hardens to rock and the water boils away.
//! - **Waves** ([`Waves`]): a wave field over the sea around the player. Gentle swells come in from the open sea,
//!   slow and steepen in the shallows, and where a crest runs up past the shore it washes water onto the land,
//!   where the cellular water takes it (into dug holes, or back down to the sea).
//!
//! Positions in the zone are local: x and z from the zone's corner (`Spec::x0`, `z0` in world metres), y is the
//! world height.

use std::collections::HashSet;

use crate::voxel::water::{Grid, Params, Water};

/// Cell size, metres.
pub const U: f64 = 0.5;
/// The zone's corner snaps to this (metres), so it moves in steps.
pub const SNAP: f64 = 8.0;
/// Lava runs this much slower than water.
pub const LAVA_SPEED: f64 = 0.12;

/// What the zone needs to know about a column of the world.
#[derive(Clone, Copy, Debug, Default)]
pub struct Column {
    /// ground height (metres), dug holes included
    pub ground: f64,
    /// the water's level here, if any (sea, lake or river)
    pub water: Option<f64>,
    /// open sea (waves come in over it)
    pub sea: bool,
    /// running water (a river): it moves from the start
    pub flowing: bool,
    /// the lava's level here, if any
    pub lava: Option<f64>,
}

/// Where the zone is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spec {
    /// world position of the zone's corner (metres)
    pub x0: f64,
    pub z0: f64,
    /// columns per side
    pub n: i64,
    /// the bottom of the zone (world height) and its height in cells
    pub y0: f64,
    pub ny: i64,
}

impl Spec {
    /// A zone of `n` columns centred near (x, z), reaching from `below` metres under `ground_y` to `above` over it.
    pub fn around(x: f64, z: f64, ground_y: f64, n: i64, below: f64, above: f64) -> Spec {
        let half = n as f64 * U / 2.0;
        let snap = |v: f64| ((v - half) / SNAP).round() * SNAP;
        let y0 = ((ground_y - below) / U).floor() * U;
        Spec { x0: snap(x), z0: snap(z), n, y0, ny: ((below + above) / U).ceil() as i64 }
    }
    /// The world position of a column's middle.
    pub fn column_xz(&self, i: i64, k: i64) -> (f64, f64) {
        (self.x0 + (i as f64 + 0.5) * U, self.z0 + (k as f64 + 0.5) * U)
    }
    /// How far (metres) the player at (x, z) is from the middle; the game moves the zone past a quarter of it.
    pub fn off_centre(&self, x: f64, z: f64) -> f64 {
        let half = self.n as f64 * U / 2.0;
        (x - self.x0 - half).abs().max((z - self.z0 - half).abs())
    }
}

/// Events for the game: rock made, water boiled, water washed up.
#[derive(Default, Debug, Clone)]
pub struct Events {
    /// cells (I, J, K) turned to rock since last asked
    pub rock: Vec<(i64, i64, i64)>,
    pub steam: u32,
    pub washed: f64,
}

/// What the zone (and the waves round it) need from the terrain, worked out once on coarse grids so a new zone
/// costs a few milliseconds: the ground as drawn (from the terrain's 8 m grid, the same triangles the finest
/// chunks draw), and the water, sea, river and lava every 4 m.
pub struct Sampler {
    /// world corner and size (metres) of what it covers
    x0: f64,
    z0: f64,
    /// the 8 m grid: corner index and size
    gi: i64,
    gk: i64,
    gn: i64,
    hts: Vec<f64>,
    /// the 4 m grid
    fx0: f64,
    fz0: f64,
    fn_: i64,
    flags: Vec<Flag>,
}

#[derive(Clone, Copy, Default)]
struct Flag {
    water: Option<f64>,
    sea: bool,
    river: bool,
    glow: f32,
}

const FLAG: f64 = 4.0;

impl Sampler {
    /// Covering the square from (x0, z0), `size` metres across.
    pub fn new(t: &crate::worldgen::Terrain, x0: f64, z0: f64, size: f64) -> Sampler {
        let cell = crate::meshgen::finest_cell();
        let o = -crate::lod::ROOT_SIZE / 2.0;
        let gi = ((x0 - o) / cell).floor() as i64;
        let gk = ((z0 - o) / cell).floor() as i64;
        let gn = (size / cell).ceil() as i64 + 2;
        let mut hts = Vec::with_capacity((gn * gn) as usize);
        for k in 0..gn {
            for i in 0..gn {
                hts.push(t.height(o + (gi + i) as f64 * cell, o + (gk + k) as f64 * cell));
            }
        }
        let fn_ = (size / FLAG).ceil() as i64 + 2;
        let (fx0, fz0) = (x0 - FLAG / 2.0, z0 - FLAG / 2.0);
        let mut flags = Vec::with_capacity((fn_ * fn_) as usize);
        for k in 0..fn_ {
            for i in 0..fn_ {
                let s = t.sample(fx0 + i as f64 * FLAG, fz0 + k as f64 * FLAG);
                flags.push(Flag { water: s.water, sea: s.water.is_some_and(|l| l.abs() < 0.01) && !s.river && !s.canyon, river: s.river, glow: s.glow });
            }
        }
        Sampler { x0, z0, gi, gk, gn, hts, fx0, fz0, fn_, flags }
    }

    /// The ground as the finest chunks draw it.
    pub fn ground(&self, x: f64, z: f64) -> f64 {
        let cell = crate::meshgen::finest_cell();
        let o = -crate::lod::ROOT_SIZE / 2.0;
        let (gx, gz) = ((x - o) / cell - self.gi as f64, (z - o) / cell - self.gk as f64);
        let (i, k) = (gx.floor().clamp(0.0, (self.gn - 2) as f64), gz.floor().clamp(0.0, (self.gn - 2) as f64));
        let (u, w) = ((gx - i).clamp(0.0, 1.0), (gz - k).clamp(0.0, 1.0));
        let (i, k) = (i as i64, k as i64);
        let h = |a: i64, b: i64| self.hts[(b * self.gn + a) as usize];
        crate::meshgen::tri_interp(h(i, k), h(i + 1, k), h(i, k + 1), h(i + 1, k + 1), u, w)
    }

    fn flag(&self, x: f64, z: f64) -> Flag {
        let i = (((x - self.fx0) / FLAG).round() as i64).clamp(0, self.fn_ - 1);
        let k = (((z - self.fz0) / FLAG).round() as i64).clamp(0, self.fn_ - 1);
        self.flags[(k * self.fn_ + i) as usize]
    }

    /// A column at (x, z), standing on `ground` (as drawn, dug holes included).
    pub fn column(&self, x: f64, z: f64, ground: f64) -> Column {
        let f = self.flag(x, z);
        let water = f.water.filter(|&l| l > ground);
        Column {
            ground,
            water,
            sea: f.sea && water.is_some(),
            flowing: f.river && water.is_some(),
            // glowing lava lies half a metre deep over the ground (as drawn)
            lava: (f.glow > 0.03 && water.is_none()).then_some(ground + 0.5),
        }
    }

    /// The still sea's depth at (x, z) (0 or less where it isn't open sea), for the waves.
    pub fn sea_depth(&self, x: f64, z: f64) -> f64 {
        let f = self.flag(x, z);
        if !f.sea {
            return -1.0;
        }
        f.water.unwrap_or(0.0) - self.ground(x, z)
    }

    /// The world corner it starts from.
    pub fn corner(&self) -> (f64, f64) {
        (self.x0, self.z0)
    }
}

/// All the columns of a zone: `dug(x, z)` gives the ground where it has been dug (None elsewhere).
pub fn columns(sm: &Sampler, spec: &Spec, dug: &dyn Fn(f64, f64) -> Option<f64>) -> Vec<Column> {
    let n = spec.n;
    let mut out = Vec::with_capacity((n * n) as usize);
    for k in 0..n {
        for i in 0..n {
            let (x, z) = spec.column_xz(i, k);
            let g = dug(x, z).unwrap_or_else(|| sm.ground(x, z));
            out.push(sm.column(x, z, g));
        }
    }
    out
}

pub struct Zone {
    pub spec: Spec,
    pub cols: Vec<Column>,
    pub water: Water,
    pub lava: Water,
    /// hardened lava: solid cells, by cell index
    pub rock: HashSet<i64>,
    /// columns on the edge with water or lava to hold
    edges: Vec<usize>,
    /// water and lava let in and out at the edges (cells), for tests
    pub inflow: f64,
    pub outflow: f64,
    pub waves: Option<Waves>,
    pub events: Events,
    /// columns where the water or lava has moved (drawn as voxels; the rest is drawn by the world's surface)
    pub touched: HashSet<i64>,
}

/// Is the cell solid for the water (or the lava): under the ground, rock, or the other fluid.
fn solid(spec: &Spec, cols: &[Column], rock: &HashSet<i64>, other: &Water, i: i64, j: i64, k: i64) -> u8 {
    let c = &cols[(k * spec.n + i) as usize];
    if spec.y0 + (j as f64 + 0.5) * U < c.ground {
        return 1;
    }
    let ix = (j * spec.n + k) * spec.n + i;
    if rock.contains(&ix) || other.lvl.get(&ix).is_some_and(|&v| v > 0.0) {
        return 1;
    }
    0
}

impl Zone {
    /// A zone over `cols` (n * n columns, row by row along x), filled with water and lava up to their levels.
    pub fn new(spec: Spec, cols: Vec<Column>) -> Zone {
        assert_eq!(cols.len() as i64, spec.n * spec.n);
        let grid = Grid { n: spec.n, ny: spec.ny, u: U, y0: spec.y0, x0: 0.0, z0: 0.0 };
        let mut water = Water::new(grid);
        let mut lava = Water::new(grid);
        lava.params = Params { speed: 3.0 * LAVA_SPEED, film: 0.2, spread: 0.03, ..Params::default() };
        let n = spec.n;
        let rock = HashSet::new();
        let empty = Water::new(grid);
        // lava first (water then flows round it)
        for k in 0..n {
            for i in 0..n {
                let c = cols[(k * n + i) as usize];
                if let Some(l) = c.lava {
                    let j0 = Self::floor_cell(&spec, &c);
                    let occ = |i: i64, j: i64, k: i64| solid(&spec, &cols, &rock, &empty, i, j, k);
                    lava.fill_column(&occ, i, k, j0, l);
                }
            }
        }
        for k in 0..n {
            for i in 0..n {
                let c = cols[(k * n + i) as usize];
                if let Some(l) = c.water {
                    let j0 = Self::floor_cell(&spec, &c);
                    let occ = |i: i64, j: i64, k: i64| solid(&spec, &cols, &rock, &lava, i, j, k);
                    water.fill_column(&occ, i, k, j0, l);
                }
            }
        }
        // (water and lava at rest cost nothing, and are drawn by the world's own surfaces; they move when
        // something disturbs them)
        let edges = (0..n * n)
            .filter(|&c| {
                let (i, k) = (c % n, c / n);
                (i == 0 || k == 0 || i == n - 1 || k == n - 1) && (cols[c as usize].water.is_some() || cols[c as usize].lava.is_some())
            })
            .map(|c| c as usize)
            .collect();
        Zone { spec, cols, water, lava, rock, edges, inflow: 0.0, outflow: 0.0, waves: None, events: Events::default(), touched: HashSet::new() }
    }

    /// The first open cell of a column.
    fn floor_cell(spec: &Spec, c: &Column) -> i64 {
        (((c.ground - spec.y0) / U - 0.5).ceil() as i64).max(0)
    }

    pub fn col(&self, i: i64, k: i64) -> &Column {
        &self.cols[(k * self.spec.n + i) as usize]
    }

    /// The ground changed (dug) in columns i0..i1, k0..k1 (end-exclusive): the water and lava next to it move.
    pub fn set_ground(&mut self, i: i64, k: i64, ground: f64) {
        let n = self.spec.n;
        if i < 0 || k < 0 || i >= n || k >= n {
            return;
        }
        let old = self.cols[(k * n + i) as usize].ground;
        self.cols[(k * n + i) as usize].ground = ground;
        self.touched.insert(k * n + i);
        let r = [i, 0, k, i + 1, self.spec.ny, k + 1];
        self.water.wake(r);
        self.lava.wake(r);
        // (cells now inside the ground lose their water: it is pushed up)
        let (spec, cols, rock) = (self.spec, &self.cols, &self.rock);
        let lava = &self.lava;
        let occ = |i: i64, j: i64, k: i64| solid(&spec, cols, rock, lava, i, j, k);
        self.water.displace(&occ, r);
        // a column under the sea, a lake or a river dug deeper is held at the water's level from now on, like the
        // zone's edges: that water goes on beyond what is simulated, and over a shallow bed (less than half a cell
        // deep) there are no cells of it to run into the hole
        let c = (k * n + i) as usize;
        if self.cols[c].water.is_some() && ground < old && !self.edges.contains(&c) {
            self.edges.push(c);
        }
        self.water.changed = true;
        self.lava.changed = true;
    }

    /// Run for `dt` seconds.
    pub fn step(&mut self, dt: f64) {
        let spec = self.spec;
        {
            let (cols, rock, lava) = (&self.cols, &self.rock, &self.lava);
            let occ = |i: i64, j: i64, k: i64| solid(&spec, cols, rock, lava, i, j, k);
            self.water.update(&occ, dt);
        }
        {
            let (cols, rock, water) = (&self.cols, &self.rock, &self.water);
            let occ = |i: i64, j: i64, k: i64| solid(&spec, cols, rock, water, i, j, k);
            self.lava.update(&occ, dt);
        }
        self.hold_edges();
        self.contact();
        let n = self.spec.n;
        let nn = n * n;
        for &c in self.water.active.iter().chain(self.lava.active.iter()) {
            self.touched.insert(c % nn);
        }
        for &c in self.water.falling.iter() {
            self.touched.insert(c % nn);
        }
        if self.waves.is_some() {
            let mut w = self.waves.take().unwrap();
            w.step(dt);
            self.wash(&w, dt);
            self.waves = Some(w);
        }
    }

    /// Keep the edge columns at their levels: fill up what is missing, take away what is over.
    fn hold_edges(&mut self) {
        let spec = self.spec;
        let n = spec.n;
        for e in 0..self.edges.len() {
            let c = self.edges[e];
            let col = self.cols[c];
            let (i, k) = (c as i64 % n, c as i64 / n);
            for lava in [false, true] {
                let Some(level) = (if lava { col.lava } else { col.water }) else { continue };
                let top = (level - spec.y0) / U;
                let j0 = Self::floor_cell(&spec, &col);
                let (cols, rock) = (&self.cols, &self.rock);
                let (f, other) = if lava { (&mut self.lava, &self.water) } else { (&mut self.water, &self.lava) };
                let mut changed = false;
                for j in j0..spec.ny {
                    if solid(&spec, cols, rock, other, i, j, k) != 0 {
                        continue;
                    }
                    let want = (top - j as f64).clamp(0.0, 1.0);
                    let ix = f.idx(i, j, k);
                    let have = f.lvl.get(&ix).copied().unwrap_or(0.0);
                    if (want - have).abs() < 1e-3 {
                        if j as f64 > top {
                            break;
                        }
                        continue;
                    }
                    if want > have {
                        self.inflow += want - have;
                    } else {
                        self.outflow += have - want;
                    }
                    if want > 0.0 {
                        f.lvl.insert(ix, want);
                    } else {
                        f.lvl.remove(&ix);
                    }
                    changed = true;
                }
                if changed {
                    f.wake([i, 0, k, i + 1, spec.ny, k + 1]);
                    f.changed = true;
                }
            }
        }
    }

    /// Lava touching water hardens to rock; the water boils away.
    fn contact(&mut self) {
        let n = self.spec.n;
        let ny = self.spec.ny;
        let nn = n * n;
        let mut look: Vec<i64> = self.lava.active.iter().copied().collect();
        // lava next to water that moved
        for &w in self.water.active.iter() {
            for d in [-1, 1, -n, n, -nn, nn] {
                if self.lava.lvl.contains_key(&(w + d)) {
                    look.push(w + d);
                }
            }
        }
        let mut hard = Vec::new();
        for c in look {
            if !self.lava.lvl.contains_key(&c) || self.rock.contains(&c) {
                continue;
            }
            let (i, j, k) = (c % n, c / nn, (c / n) % n);
            let mut wet = None;
            for (di, dj, dk) in [(1, 0, 0), (-1, 0, 0), (0, 1, 0), (0, -1, 0), (0, 0, 1), (0, 0, -1)] {
                let (a, b, e) = (i + di, j + dj, k + dk);
                if a < 0 || b < 0 || e < 0 || a >= n || b >= ny || e >= n {
                    continue;
                }
                let w = (b * n + e) * n + a;
                if self.water.lvl.get(&w).is_some_and(|&v| v > 0.0) {
                    wet = Some(w);
                    break;
                }
            }
            if let Some(w) = wet {
                hard.push((c, w, (i, j, k)));
            }
        }
        for (c, w, ijk) in hard {
            if self.rock.contains(&c) {
                continue;
            }
            self.lava.lvl.remove(&c);
            self.water.lvl.remove(&w);
            self.rock.insert(c);
            self.events.rock.push(ijk);
            self.events.steam += 1;
            let (i, j, k) = ijk;
            let r = [i - 1, j - 1, k - 1, i + 2, j + 2, k + 2];
            self.water.wake(r);
            self.lava.wake(r);
            self.water.changed = true;
            self.lava.changed = true;
        }
    }

    /// Where a crest runs up past the shore, water washes onto the land.
    fn wash(&mut self, w: &Waves, dt: f64) {
        let spec = self.spec;
        let n = spec.n;
        let mut add = Vec::new();
        for k in 0..n {
            for i in 0..n {
                let c = self.cols[(k * n + i) as usize];
                if !c.sea {
                    continue;
                }
                let Some(level) = c.water else { continue };
                let (x, z) = ((i as f64 + 0.5) * U, (k as f64 + 0.5) * U);
                let (eta, vel) = w.at(x, z);
                if eta <= 0.02 || vel <= 0.0 {
                    continue;
                }
                let crest = level + eta;
                for (di, dk) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                    let (a, b) = (i + di, k + dk);
                    if a < 0 || b < 0 || a >= n || b >= n {
                        continue;
                    }
                    let nc = self.cols[(b * n + a) as usize];
                    if nc.sea || nc.ground >= crest || nc.ground < level - 0.05 {
                        continue;
                    }
                    // as much as the crest stands over the land, a little each step
                    let amount = ((crest - nc.ground) / U * 2.0 * dt).min(0.08);
                    add.push((a, b, nc.ground, amount));
                }
            }
        }
        for (a, b, ground, amount) in add {
            let j = (((ground - spec.y0) / U - 0.5).ceil() as i64).max(0);
            if j >= spec.ny {
                continue;
            }
            let (cols, rock, lava) = (&self.cols, &self.rock, &self.lava);
            if solid(&spec, cols, rock, lava, a, j, b) != 0 {
                continue;
            }
            let ix = self.water.idx(a, j, b);
            let have = self.water.lvl.get(&ix).copied().unwrap_or(0.0);
            let put = amount.min(1.0 - have);
            if put <= 0.0 {
                continue;
            }
            self.water.lvl.insert(ix, have + put);
            self.water.wake([a, j, b, a + 1, j + 1, b + 1]);
            self.water.active.insert(ix);
            self.water.changed = true;
            self.touched.insert(b * n + a);
            self.events.washed += put;
        }
    }

    /// The water's mesh (7 floats a vertex, local x and z, world y), leaving out the sea's top where the waves
    /// draw it.
    pub fn water_mesh(&mut self) -> Vec<f32> {
        let spec = self.spec;
        let grid = self.solid_grid(false);
        let occ = |i: i64, j: i64, k: i64| grid[((j * spec.n + k) * spec.n + i) as usize];
        let cols = &self.cols;
        let waves = self.waves.is_some();
        let skip = |i: i64, _j: i64, k: i64| waves && cols[(k * spec.n + i) as usize].sea;
        if self.water.lvl.is_empty() || self.touched.is_empty() {
            self.water.changed = false;
            return Vec::new();
        }
        let dense = self.water.dense(Vec::new());
        let cells = Self::showing(&dense, &self.touched, self.spec);
        self.water.mesh_of(&occ, &skip, &cells, dense).0
    }

    /// What is solid to the water (or the lava), cell by cell, for meshing.
    fn solid_grid(&self, for_lava: bool) -> Vec<u8> {
        let s = self.spec;
        let (n, ny) = (s.n, s.ny);
        let mut g = vec![0u8; (n * n * ny) as usize];
        for k in 0..n {
            for i in 0..n {
                let ground = self.cols[(k * n + i) as usize].ground;
                for j in 0..ny {
                    if s.y0 + (j as f64 + 0.5) * U >= ground {
                        break;
                    }
                    g[((j * n + k) * n + i) as usize] = 1;
                }
            }
        }
        for &c in &self.rock {
            g[c as usize] = 1;
        }
        let other = if for_lava { &self.water } else { &self.lava };
        for (&c, &v) in other.lvl.iter() {
            if v > 0.0 && c >= 0 && (c as usize) < g.len() {
                g[c as usize] = 1;
            }
        }
        g
    }

    /// The cells of the touched columns that can show a face: from each column's top down to the first cell
    /// boxed in by full water (or anything but open air) on every side; below that nothing shows.
    fn showing(d: &[f64], touched: &HashSet<i64>, spec: Spec) -> Vec<i64> {
        let (n, ny) = (spec.n, spec.ny);
        let nn = n * n;
        let mut cols: Vec<i64> = touched.iter().copied().collect();
        cols.sort();
        let has = |c: i64| c >= 0 && (c as usize) < d.len() && !d[c as usize].is_nan();
        let full = |c: i64| has(c) && d[c as usize] >= 0.97;
        let mut out = Vec::new();
        for &col in &cols {
            let (i, k) = (col % n, col / n);
            let mut j = ny - 1;
            // down to the water
            while j >= 0 && !has(j * nn + col) {
                j -= 1;
            }
            while j >= 0 {
                let c = j * nn + col;
                if !has(c) {
                    // (air under water: falling water, or a gap; keep looking below)
                    j -= 1;
                    continue;
                }
                out.push(c);
                let boxed = full(c)
                    && full(c + nn).then_some(()).is_some()
                    && [(1, 0), (-1, 0), (0, 1), (0, -1)].iter().all(|&(di, dk)| {
                        let (a, b) = (i + di, k + dk);
                        a < 0 || b < 0 || a >= n || b >= n || full(c + di + dk * n) || !has(c + di + dk * n)
                    });
                if boxed {
                    break;
                }
                j -= 1;
            }
        }
        out
    }

    /// The lava's mesh, the same way.
    pub fn lava_mesh(&mut self) -> Vec<f32> {
        let spec = self.spec;
        let grid = self.solid_grid(true);
        let occ = |i: i64, j: i64, k: i64| grid[((j * spec.n + k) * spec.n + i) as usize];
        if self.lava.lvl.is_empty() || self.touched.is_empty() {
            self.lava.changed = false;
            return Vec::new();
        }
        let dense = self.lava.dense(Vec::new());
        let cells = Self::showing(&dense, &self.touched, self.spec);
        self.lava.mesh_of(&occ, &|_, _, _| false, &cells, dense).0
    }

    /// Hardened lava's faces open to the air (6 floats a vertex: x y z (local x, z; world y) and the face's
    /// normal), two triangles a face.
    pub fn rock_mesh(&self) -> Vec<f32> {
        let spec = self.spec;
        let (n, ny) = (spec.n, spec.ny);
        let mut out = Vec::new();
        for &c in &self.rock {
            let (i, j, k) = (c % n, c / (n * n), (c / n) % n);
            let (x0, y0, z0) = (i as f64 * U, spec.y0 + j as f64 * U, k as f64 * U);
            for (d, nrm) in [((1, 0, 0), [1.0, 0.0, 0.0]), ((-1, 0, 0), [-1.0, 0.0, 0.0]), ((0, 1, 0), [0.0, 1.0, 0.0]), ((0, -1, 0), [0.0, -1.0, 0.0]), ((0, 0, 1), [0.0, 0.0, 1.0]), ((0, 0, -1), [0.0, 0.0, -1.0])] {
                let (a, b, e) = (i + d.0, j + d.1, k + d.2);
                let inside = a >= 0 && b >= 0 && e >= 0 && a < n && b < ny && e < n;
                if inside && (self.rock.contains(&((b * n + e) * n + a)) || spec.y0 + (b as f64 + 0.5) * U < self.cols[(e * n + a) as usize].ground) {
                    continue;
                }
                // the face's four corners, counter-clockwise from outside
                let (cx, cy, cz) = (x0 + U / 2.0, y0 + U / 2.0, z0 + U / 2.0);
                let nv: [f64; 3] = nrm;
                let (t1, t2) = if nv[1].abs() > 0.5 { ([1.0, 0.0, 0.0], [0.0, 0.0, 1.0]) } else if nv[0].abs() > 0.5 { ([0.0, 0.0, 1.0], [0.0, 1.0, 0.0]) } else { ([0.0, 1.0, 0.0], [1.0, 0.0, 0.0]) };
                let h = U / 2.0;
                let corner = |s: f64, t: f64| [cx + nv[0] * h + (t1[0] * s + t2[0] * t) * h, cy + nv[1] * h + (t1[1] * s + t2[1] * t) * h, cz + nv[2] * h + (t1[2] * s + t2[2] * t) * h];
                let mut q = [corner(-1.0, -1.0), corner(1.0, -1.0), corner(1.0, 1.0), corner(-1.0, 1.0)];
                // wind them to face along the normal
                let e1 = [q[1][0] - q[0][0], q[1][1] - q[0][1], q[1][2] - q[0][2]];
                let e2 = [q[2][0] - q[0][0], q[2][1] - q[0][1], q[2][2] - q[0][2]];
                let cr = [e1[1] * e2[2] - e1[2] * e2[1], e1[2] * e2[0] - e1[0] * e2[2], e1[0] * e2[1] - e1[1] * e2[0]];
                if cr[0] * nv[0] + cr[1] * nv[1] + cr[2] * nv[2] < 0.0 {
                    q.reverse();
                }
                for v in [q[0], q[1], q[2], q[0], q[2], q[3]] {
                    out.extend_from_slice(&[v[0] as f32, v[1] as f32, v[2] as f32, nv[0] as f32, nv[1] as f32, nv[2] as f32]);
                }
            }
        }
        out
    }

    /// Carry over what moved in an older zone (water and lava in its touched columns, and rock) where the two
    /// overlap, so moving the zone doesn't undo a flood or refill a drained hole.
    pub fn carry_from(&mut self, old: &Zone) {
        let (a, b) = (self.spec, old.spec);
        let di = ((b.x0 - a.x0) / U).round() as i64;
        let dk = ((b.z0 - a.z0) / U).round() as i64;
        let dj = ((b.y0 - a.y0) / U).round() as i64;
        let (on, nn) = (b.n, a.n);
        let map = |c: i64| -> Option<i64> {
            let (i, j, k) = (c % on + di, c / (on * on) + dj, (c / on) % on + dk);
            (i >= 0 && k >= 0 && j >= 0 && i < nn && k < nn && j < a.ny).then_some((j * nn + k) * nn + i)
        };
        for &col in &old.touched {
            let (i, k) = (col % on + di, col / on + dk);
            if i < 0 || k < 0 || i >= nn || k >= nn {
                continue;
            }
            // clear the new column, then copy the old one's cells
            for j in 0..a.ny {
                let c = (j * nn + k) * nn + i;
                self.water.lvl.remove(&c);
                self.lava.lvl.remove(&c);
            }
            self.touched.insert(k * nn + i);
        }
        for (fluid, src) in [(0, &old.water), (1, &old.lava)] {
            for (&c, &v) in src.lvl.iter() {
                if !old.touched.contains(&(c % (on * on))) {
                    continue;
                }
                if let Some(m) = map(c) {
                    let f = if fluid == 0 { &mut self.water } else { &mut self.lava };
                    f.lvl.insert(m, v);
                    f.active.insert(m);
                }
            }
        }
        for &c in &old.rock {
            if let Some(m) = map(c) {
                self.rock.insert(m);
                self.water.lvl.remove(&m);
                self.lava.lvl.remove(&m);
            }
        }
        self.water.changed = true;
        self.lava.changed = true;
    }

    /// Hardened lava from a save: the cell at a world point is rock.
    pub fn add_rock(&mut self, x: f64, y: f64, z: f64) {
        let s = self.spec;
        let (i, j, k) = (((x - s.x0) / U).floor() as i64, ((y - s.y0) / U).floor() as i64, ((z - s.z0) / U).floor() as i64);
        if i < 0 || j < 0 || k < 0 || i >= s.n || j >= s.ny || k >= s.n {
            return;
        }
        let c = (j * s.n + k) * s.n + i;
        self.rock.insert(c);
        self.water.lvl.remove(&c);
        self.lava.lvl.remove(&c);
        self.touched.insert(k * s.n + i);
    }

    /// The world position of a cell's middle.
    pub fn cell_world(&self, i: i64, j: i64, k: i64) -> [f64; 3] {
        let s = self.spec;
        [s.x0 + (i as f64 + 0.5) * U, s.y0 + (j as f64 + 0.5) * U, s.z0 + (k as f64 + 0.5) * U]
    }

    /// Water in a column above a height (cells), for tests.
    pub fn water_in(&self, i: i64, k: i64) -> f64 {
        (0..self.spec.ny).map(|j| self.water.at(i, j, k)).sum()
    }
    pub fn lava_in(&self, i: i64, k: i64) -> f64 {
        (0..self.spec.ny).map(|j| self.lava.at(i, j, k)).sum()
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Waves
// ---------------------------------------------------------------------------------------------------------------

const G: f64 = 9.81;
/// The wave speed stops growing past this depth (metres), so the steps can stay big.
const DEEP: f64 = 3.0;
/// Width of the band at the field's edge where the swell comes in and waves going out die away (metres).
const BAND: f64 = 10.0;
/// The swells: wavelength (m), height of a crest over the still water (m), turn off the main direction (radians),
/// phase. Together they stay under a metre from trough to crest.
const SWELLS: [(f64, f64, f64, f64); 3] = [(14.0, 0.16, 0.0, 0.0), (21.0, 0.11, 0.25, 1.7), (9.0, 0.06, -0.4, 4.1)];

/// A wave field over the sea round the player: the surface height `eta` over the still water, node by node, moved
/// on by the shallow-water wave equation (waves slow down and steepen where it shoals), fed with swells at its edge.
pub struct Waves {
    /// nodes per side and their spacing (metres)
    pub n: i64,
    pub dx: f64,
    /// the first node's position, local to the zone's corner (metres)
    pub x0: f64,
    pub z0: f64,
    /// wave speed squared per node (0: dry land, which waves bounce off)
    c2: Vec<f64>,
    pub eta: Vec<f64>,
    vel: Vec<f64>,
    /// the way the swells come in (unit vector, x and z)
    pub dir: [f64; 2],
    pub t: f64,
    /// the swells' speed (metres a second), matched to the field's so they enter cleanly
    c_in: f64,
}

impl Waves {
    /// A field of `n` x `n` nodes `dx` apart, its first node at (x0, z0) local to the zone. `depth(x, z)` gives the
    /// still sea's depth there (0 or less on land).
    pub fn new(n: i64, dx: f64, x0: f64, z0: f64, depth: impl Fn(f64, f64) -> f64) -> Waves {
        let mut c2 = vec![0.0; (n * n) as usize];
        let (mut gx, mut gz, mut wet, mut dsum) = (0.0, 0.0, 0usize, 0.0);
        let d_at = |i: i64, k: i64| depth(x0 + i as f64 * dx, z0 + k as f64 * dx);
        let mut d = vec![0.0; (n * n) as usize];
        for k in 0..n {
            for i in 0..n {
                d[(k * n + i) as usize] = d_at(i, k);
            }
        }
        for k in 0..n {
            for i in 0..n {
                let v = d[(k * n + i) as usize];
                if v > 0.02 {
                    c2[(k * n + i) as usize] = G * v.min(DEEP);
                    wet += 1;
                    dsum += v.min(DEEP);
                    // which way it shoals: towards less depth
                    if i > 0 && i < n - 1 && k > 0 && k < n - 1 {
                        gx += d[(k * n + i + 1) as usize] - d[(k * n + i - 1) as usize];
                        gz += d[((k + 1) * n + i) as usize] - d[((k - 1) * n + i) as usize];
                    }
                }
            }
        }
        // the swells run up the slope (towards the shore), or with the wind over open water
        let l = gx.hypot(gz);
        let dir = if l > 1e-6 { [-gx / l, -gz / l] } else { [0.95, 0.31] };
        let c_in = (G * if wet > 0 { dsum / wet as f64 } else { DEEP }).sqrt();
        Waves { n, dx, x0, z0, c2, eta: vec![0.0; (n * n) as usize], vel: vec![0.0; (n * n) as usize], dir, t: 0.0, c_in }
    }

    /// The incoming swell at a point (local metres) and time.
    fn swell(&self, x: f64, z: f64, t: f64) -> f64 {
        let mut s = 0.0;
        for (len, amp, turn, ph) in SWELLS {
            let k = std::f64::consts::TAU / len;
            let (c, sn) = (turn.cos(), turn.sin());
            let (dx, dz) = (self.dir[0] * c - self.dir[1] * sn, self.dir[0] * sn + self.dir[1] * c);
            s += amp * (k * (dx * x + dz * z) - k * self.c_in * t + ph).sin();
        }
        s
    }

    /// Move the waves on by `dt` seconds (in steps small enough to stay steady).
    pub fn step(&mut self, dt: f64) {
        let c_max = (G * DEEP).sqrt();
        let h = 0.4 * self.dx / c_max;
        let steps = (dt / h).ceil().max(1.0) as usize;
        let h = dt / steps as f64;
        for _ in 0..steps {
            self.t += h;
            self.sub(h);
        }
    }

    fn sub(&mut self, h: f64) {
        let n = self.n;
        let inv = 1.0 / (self.dx * self.dx);
        let size = (n - 1) as f64 * self.dx;
        for k in 0..n {
            for i in 0..n {
                let c = (k * n + i) as usize;
                let c2 = self.c2[c];
                if c2 == 0.0 {
                    continue;
                }
                let mut f = 0.0;
                for (di, dk) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                    let (a, b) = (i + di, k + dk);
                    if a < 0 || b < 0 || a >= n || b >= n {
                        continue;
                    }
                    let o = (b * n + a) as usize;
                    let co = self.c2[o];
                    if co == 0.0 {
                        continue; // land: the wave bounces off
                    }
                    f += 0.5 * (c2 + co) * (self.eta[o] - self.eta[c]);
                }
                // a little loss everywhere, more where it is very shallow (the wave breaks)
                let depth = c2 / G;
                let damp = 0.15 + if depth < 0.4 { (0.4 - depth) * 6.0 } else { 0.0 };
                self.vel[c] += h * (f * inv - damp * self.vel[c]);
            }
        }
        for k in 0..n {
            for i in 0..n {
                let c = (k * n + i) as usize;
                if self.c2[c] == 0.0 {
                    continue;
                }
                self.eta[c] = (self.eta[c] + h * self.vel[c]).clamp(-0.6, 0.6);
                // the band at the edge: the swell comes in, faded to nothing at the very edge (to meet the still
                // sea drawn beyond), and what runs out is soaked up
                let (x, z) = (i as f64 * self.dx, k as f64 * self.dx);
                let edge = x.min(z).min(size - x).min(size - z);
                if edge < BAND {
                    let s = edge / BAND;
                    let ramp = s * s * (3.0 - 2.0 * s);
                    let want = self.swell(self.x0 + x, self.z0 + z, self.t) * ramp;
                    let pull = (1.0 - s) * 0.25;
                    self.eta[c] += (want - self.eta[c]) * pull;
                    self.vel[c] *= 1.0 - pull * 0.5;
                }
            }
        }
    }

    /// The surface height over the still water and how fast it rises at a point (local metres), by bilinear blend.
    pub fn at(&self, x: f64, z: f64) -> (f64, f64) {
        let n = self.n;
        let gx = ((x - self.x0) / self.dx).clamp(0.0, (n - 1) as f64 - 1e-9);
        let gz = ((z - self.z0) / self.dx).clamp(0.0, (n - 1) as f64 - 1e-9);
        let (i, k) = (gx.floor() as i64, gz.floor() as i64);
        let (u, v) = (gx - i as f64, gz - k as f64);
        let get = |a: &Vec<f64>, i: i64, k: i64| a[(k.min(n - 1) * n + i.min(n - 1)) as usize];
        let blend = |a: &Vec<f64>| {
            get(a, i, k) * (1.0 - u) * (1.0 - v) + get(a, i + 1, k) * u * (1.0 - v) + get(a, i, k + 1) * (1.0 - u) * v + get(a, i + 1, k + 1) * u * v
        };
        (blend(&self.eta), blend(&self.vel))
    }

    /// The still sea's depth at a node (up to 3 m: deeper reads as 3).
    pub fn depth(&self, i: i64, k: i64) -> f64 {
        self.c2[(k * self.n + i) as usize] / G
    }

    /// Is the node wet (sea)?
    pub fn wet(&self, i: i64, k: i64) -> bool {
        self.c2[(k * self.n + i) as usize] > 0.0
    }

    /// The sea's surface as a grid mesh around `level` (positions local to the zone's corner, world y; one vertex
    /// per node, two triangles per square whose corners are all wet): (positions, normals, indices).
    pub fn mesh(&self, level: f64) -> (Vec<[f32; 3]>, Vec<[f32; 3]>, Vec<u32>) {
        let n = self.n;
        let mut pos = Vec::with_capacity((n * n) as usize);
        let mut nor = Vec::with_capacity((n * n) as usize);
        for k in 0..n {
            for i in 0..n {
                let c = (k * n + i) as usize;
                let e = |a: i64, b: i64| self.eta[(b.clamp(0, n - 1) * n + a.clamp(0, n - 1)) as usize];
                let (sx, sz) = ((e(i + 1, k) - e(i - 1, k)) / (2.0 * self.dx), (e(i, k + 1) - e(i, k - 1)) / (2.0 * self.dx));
                let l = (sx * sx + 1.0 + sz * sz).sqrt();
                pos.push([(self.x0 + i as f64 * self.dx) as f32, (level + self.eta[c]) as f32, (self.z0 + k as f64 * self.dx) as f32]);
                nor.push([(-sx / l) as f32, (1.0 / l) as f32, (-sz / l) as f32]);
            }
        }
        let mut ix = Vec::new();
        for k in 0..n - 1 {
            for i in 0..n - 1 {
                if !(self.wet(i, k) && self.wet(i + 1, k) && self.wet(i, k + 1) && self.wet(i + 1, k + 1)) {
                    continue;
                }
                let a = (k * n + i) as u32;
                let (b, c, d) = (a + 1, a + n as u32, a + n as u32 + 1);
                ix.extend_from_slice(&[a, c, b, b, c, d]);
            }
        }
        (pos, nor, ix)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(n: i64) -> Spec {
        Spec { x0: 1000.0, z0: -500.0, n, y0: -4.0, ny: 16 }
    }

    /// A beach: the shore at x = 8 m (i = 16); the sand rises gently inland and the sea floor shelves down to 3 m.
    fn beach(n: i64) -> Vec<Column> {
        (0..n * n)
            .map(|c| {
                let x = (c % n) as f64 * U + U / 2.0;
                if x < 8.0 {
                    Column { ground: (8.0 - x) * 0.06, ..Default::default() }
                } else {
                    Column { ground: -((x - 8.0) * 0.4).min(3.0).max(0.1), water: Some(0.0), sea: true, ..Default::default() }
                }
            })
            .collect()
    }

    #[test]
    fn a_hole_dug_from_the_shore_fills_from_the_whole_sea() {
        let n = 32;
        let mut z = Zone::new(spec(n), beach(n));
        let v0 = z.water.volume();
        // a hole 1.5 m deep and a trench out to the sea
        for k in 12..20 {
            for i in 6..12 {
                z.set_ground(i, k, -1.5);
            }
        }
        // (through the shallows too, where the sea is only a hand deep)
        for k in 15..17 {
            for i in 12..19 {
                z.set_ground(i, k, -1.0);
            }
        }
        for _ in 0..1500 {
            z.step(1.0 / 30.0);
        }
        // the hole stands at sea level (cells from -1.5 to 0: three cells)
        let hole = z.water_in(9, 16);
        assert!((hole - 3.0).abs() < 0.1, "water in the hole: {hole} cells");
        // more water than the zone held: it came in at the sea's edge
        assert!(z.water.volume() > v0 + 40.0, "{} -> {}", v0, z.water.volume());
        assert!(z.inflow > 40.0);
        // the sea out at the edge is still at its level
        assert!((z.water_in(n - 1, 5) - 6.0).abs() < 0.01, "{}", z.water_in(n - 1, 5));
    }

    /// A trench dug from dry land only a metre into the sea, where the sea is less than half a cell deep (so it
    /// holds no cells), still fills: the dug sea columns fill from the water round them, and the trench from
    /// them. (The game's water test does this at a real beach.)
    #[test]
    fn a_trench_dug_just_into_the_shallows_fills() {
        let n = 32;
        // a flat shore: the sea is a hand deep for 4 m out (x 8 to 12 m), then shelves down
        let cols = beach(n)
            .into_iter()
            .enumerate()
            .map(|(c, col)| {
                let x = (c as i64 % n) as f64 * U + U / 2.0;
                if col.water.is_some() {
                    Column { ground: -((x - 12.0) * 0.4).clamp(0.1, 3.0), ..col }
                } else {
                    col
                }
            })
            .collect();
        let mut z = Zone::new(spec(n), cols);
        assert_eq!(z.water_in(18, 16), 0.0);
        // a trench 1.5 m deep from x = 4 m to 9.5 m (a metre and a half into the sea)
        for k in 15..17 {
            for i in 8..19 {
                z.set_ground(i, k, -1.5);
            }
        }
        for _ in 0..600 {
            z.step(1.0 / 30.0);
        }
        // the trench's dry-land end stands at sea level (three cells), fed by the sea
        let end = z.water_in(9, 16);
        assert!((end - 3.0).abs() < 0.2, "water at the trench's end: {end} cells");
        assert!(z.inflow > 10.0, "inflow {}", z.inflow);
    }

    #[test]
    fn a_river_keeps_flowing_and_fills_a_side_channel() {
        let n = 32;
        // a channel along z, its bed falling 1.6 m over the zone, the water a metre deep
        let cols: Vec<Column> = (0..n * n)
            .map(|c| {
                let (i, k) = (c % n, c / n);
                let bed = 2.0 - k as f64 * 0.05;
                if (12..20).contains(&i) {
                    Column { ground: bed, water: Some(bed + 1.0), flowing: true, ..Default::default() }
                } else {
                    Column { ground: bed + 2.5, ..Default::default() }
                }
            })
            .collect();
        let mut z = Zone::new(Spec { y0: -2.0, ny: 16, ..spec(n) }, cols);
        // at rest it costs nothing (and the world draws it)
        z.step(1.0 / 30.0);
        assert!(z.water.active.is_empty() && z.touched.is_empty());
        // a channel dug off the side
        for k in 14..17 {
            for i in 20..26 {
                let bed = 2.0 - k as f64 * 0.05;
                z.set_ground(i, k, bed);
            }
        }
        for _ in 0..900 {
            z.step(1.0 / 30.0);
        }
        assert!(z.water_in(24, 15) > 1.0, "side channel: {}", z.water_in(24, 15));
        // once stirred, the river runs through the zone: water keeps coming in upstream and going out downstream
        let (i0, o0) = (z.inflow, z.outflow);
        assert!(!z.water.active.is_empty(), "the river is still running");
        for _ in 0..300 {
            z.step(1.0 / 30.0);
        }
        assert!(z.inflow - i0 > 1.0 && z.outflow - o0 > 1.0, "in {} out {}", z.inflow - i0, z.outflow - o0);
        // what moved is drawn as voxels; the rest of the river is left to the world's surface
        assert!(z.touched.contains(&(15 * n + 24)));
        let m = z.water_mesh();
        assert!(!m.is_empty());
    }

    #[test]
    fn lava_runs_slowly_and_hardens_where_it_meets_water() {
        let n = 32;
        // a flat floor; lava held at the west edge, a pond at the east
        let cols: Vec<Column> = (0..n * n)
            .map(|c| {
                let i = c % n;
                let mut col = Column { ground: 0.0, ..Default::default() };
                if i < 2 {
                    col.lava = Some(0.9);
                }
                if i >= 24 {
                    col.ground = -1.0;
                    col.water = Some(0.5);
                }
                col
            })
            .collect();
        let mut lava_zone = Zone::new(spec(n), cols.clone());
        // water from the same edge, for comparison
        let wcols: Vec<Column> = cols.iter().map(|c| Column { water: c.lava.or(c.water), lava: None, ..*c }).collect();
        let mut water_zone = Zone::new(spec(n), wcols);
        // (both stirred by digging the floor next to the edge a little lower)
        for k in 0..n {
            lava_zone.set_ground(2, k, -0.01);
            water_zone.set_ground(2, k, -0.01);
        }
        for _ in 0..90 {
            lava_zone.step(1.0 / 30.0);
            water_zone.step(1.0 / 30.0);
        }
        let reach = |z: &Zone, f: &dyn Fn(&Zone, i64, i64) -> f64| (0..n).filter(|&i| f(z, i, 16) > 0.05).max().unwrap_or(0);
        let lr = reach(&lava_zone, &|z, i, k| z.lava_in(i, k));
        let wr = reach(&water_zone, &|z, i, k| z.water_in(i, k));
        assert!(lr < wr, "lava reached column {lr}, water {wr} in 3 s");
        for _ in 0..9000 {
            lava_zone.step(1.0 / 30.0);
            if !lava_zone.rock.is_empty() {
                break;
            }
        }
        assert!(!lava_zone.rock.is_empty(), "lava met the pond and hardened");
        assert!(lava_zone.events.steam > 0 && !lava_zone.events.rock.is_empty());
        // rock is solid to both
        let &c = lava_zone.rock.iter().next().unwrap();
        assert!(!lava_zone.water.lvl.contains_key(&c) && !lava_zone.lava.lvl.contains_key(&c));
    }

    #[test]
    fn waves_come_in_gently_and_wash_up_the_beach() {
        let n = 32;
        let mut z = Zone::new(spec(n), beach(n));
        // waves over a 48 m field centred on the zone, 1 m apart; the sea floor shelves up to the beach at x = 8 m
        let wf = Waves::new(49, 1.0, -16.0, -16.0, |x, _z| if x < 8.0 { (x - 8.0) * 0.06 } else { ((x - 8.0) * 0.4).min(3.0).max(0.1) });
        assert!(wf.dir[0] < -0.9, "swells run towards the beach (-x): {:?}", wf.dir);
        z.waves = Some(wf);
        let mut hi: f64 = 0.0;
        for s in 0..1800 {
            z.step(1.0 / 30.0);
            if s > 300 {
                let w = z.waves.as_ref().unwrap();
                hi = hi.max(w.eta.iter().fold(0.0f64, |m, &e| m.max(e.abs())));
                assert!(w.eta.iter().all(|e| e.is_finite()));
            }
        }
        let w = z.waves.as_ref().unwrap();
        let shore: Vec<String> = (20..30).map(|i| format!("{:.2}", w.eta[(24 * w.n + i) as usize])).collect();
        println!("crest {hi:.2} m; washed {:.2}; near the shore: {}", z.events.washed, shore.join(" "));
        assert!(hi > 0.08 && hi < 0.6, "highest crest {hi} m");
        // the field near the shore moves
        let moving = (0..w.n).filter(|&i| w.wet(i, 24) && w.eta[(24 * w.n + i) as usize].abs() > 0.01).count();
        assert!(moving > 5, "{moving}");
        assert!(z.events.washed > 0.5, "washed up: {}", z.events.washed);
        // what washed up is on the land side, in cells over the beach
        let wet_land = (0..16).filter(|&i| z.water_in(i, 16) > 0.0).count();
        assert!(wet_land > 0);
        let (pos, nor, ix) = w.mesh(0.0);
        // the sea's top is left to the wave surface; the mesh still has water's sides and the wash
        let m = z.water_mesh();
        assert!(m.chunks(7).all(|v| !(v[4] == 1.0 && v[3] == 0.5 && v[5] == 0.5 && v[0] > 8.5)), "no flat sea tops");
        assert_eq!(pos.len(), 49 * 49);
        assert_eq!(nor.len(), pos.len());
        assert!(!ix.is_empty() && ix.len() % 6 == 0);
    }

    #[test]
    fn moving_the_zone_keeps_what_moved_and_rock_has_faces() {
        let n = 32;
        let mut z = Zone::new(spec(n), beach(n));
        for k in 12..20 {
            for i in 6..12 {
                z.set_ground(i, k, -1.5);
            }
        }
        for k in 15..17 {
            for i in 12..19 {
                z.set_ground(i, k, -1.0);
            }
        }
        for _ in 0..600 {
            z.step(1.0 / 30.0);
        }
        let hole = z.water_in(9, 16);
        assert!(hole > 2.5);
        z.add_rock(z.spec.x0 + 6.2, 1.2, z.spec.z0 + 3.2);
        // a zone 4 m east and 1 m lower, over the same beach (its columns shifted to match)
        let s2 = Spec { x0: z.spec.x0 + 4.0, y0: z.spec.y0 - 1.0, ny: 18, ..z.spec };
        let cols2: Vec<Column> = (0..n * n)
            .map(|c| {
                let (i, k) = (c % n + 8, c / n);
                if i < n { z.cols[(k * n + i) as usize] } else { beach(n)[(k * n + n - 1) as usize] }
            })
            .collect();
        let mut z2 = Zone::new(s2, cols2);
        z2.carry_from(&z);
        assert!((z2.water_in(1, 16) - z.water_in(9, 16)).abs() < 1e-9, "the hole's water came along");
        assert!(z2.touched.contains(&(16 * n + 1)));
        assert_eq!(z2.rock.len(), 1);
        let rock = z2.rock_mesh();
        // a lone rock cube in the air: six faces of two triangles
        assert_eq!(rock.len(), 6 * 6 * 6);
        let m = z2.water_mesh();
        assert!(!m.is_empty());
    }

    #[test]
    fn zone_snaps_and_measures_off_centre() {
        let s = Spec::around(1003.0, -497.0, 12.0, 96, 10.0, 8.0);
        assert_eq!((s.x0 % SNAP, s.z0 % SNAP), (0.0, 0.0));
        assert!(s.off_centre(1003.0, -497.0) < SNAP);
        assert_eq!(s.ny, 36);
        assert!(s.y0 <= 2.0 && s.y0 > 1.4);
        let (x, z) = s.column_xz(0, 0);
        assert_eq!((x, z), (s.x0 + 0.25, s.z0 + 0.25));
    }
}
