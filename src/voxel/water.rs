//! Port of the voxel engine's water (`farm/water.ts`, from the engine's farm demo; MIT, see `src/voxel/LICENSE`).
//!
//! Water as a cellular fluid on a grid. Each open cell holds an amount of water from 0 to 1 (a full cell). Only
//! cells that may still move are looked at (the `active` set): water at rest costs nothing, and an edit wakes the
//! water next to it. A step moves water down into an open cell below, then spreads what cannot fall to the open
//! side cells that hold less, so a dug hole next to the pond fills and the pond levels out. Water never flows up,
//! which is enough for holes dug below the water line. Total water is kept.
//!
//! The port is exact: the tests run the same worlds as `tools/water-golden.mjs` runs through the JS original and
//! check the water, cell for cell, and the mesh, float for float. Where the JS keeps a `Map` or `Set` (whose
//! order shows in the mesh), this keeps an [`OrderedMap`] or [`OrderedSet`] with the same order.
//!
//! The world is asked about cells through a function passed to each call (`occ(I, J, K)`: 0 empty, 2 or 4
//! something you can walk through, anything else solid), so the world can change between steps.

use super::core::Out;
use super::{js_round, OrderedMap, OrderedSet};

/// How much of the world the water sees.
#[derive(Clone, Copy, Debug)]
pub struct Grid {
    pub n: i64,
    pub ny: i64,
    pub u: f64,
    pub y0: f64,
    pub x0: f64,
    pub z0: f64,
}

/// Is a cell open (empty, or something you can walk through)? `occ` answers for cells inside the grid.
pub type Occ<'a> = &'a dyn Fn(i64, i64, i64) -> u8;

const SPREAD: f64 = 0.005; // side flow needs at least this difference (of a cell); smaller ones settle
const LEVEL_EVERY: u64 = 4; // steps between levelling the pools that are moving
const FILM: f64 = 0.04; // less than this does not spread over a floor (no endless thin film)
const MAX_CELLS: usize = 6000; // per step, so a big flood spreads its cost over frames

/// How the fluid behaves. The defaults are the engine's water; WorldShard's lava (an addition) is thicker and
/// slower.
#[derive(Clone, Copy, Debug)]
pub struct Params {
    pub spread: f64,
    pub level_every: u64,
    pub film: f64,
    pub max_cells: usize,
    /// falling speed, metres a second (the engine's 3)
    pub speed: f64,
}

impl Default for Params {
    fn default() -> Self {
        Params { spread: SPREAD, level_every: LEVEL_EVERY, film: FILM, max_cells: MAX_CELLS, speed: 3.0 }
    }
}
const SIDES: [(i64, i64); 4] = [(1, 0), (-1, 0), (0, 1), (0, -1)];

pub struct Water {
    pub g: Grid,
    /// water per cell, by cell index (J * N + K) * N + I
    pub lvl: OrderedMap<i64, f64>,
    pub active: OrderedSet<i64>,
    /// cells that fell this step or last: their faces are drawn as falling water
    pub falling: OrderedSet<i64>,
    /// the mesh needs remaking
    pub changed: bool,
    acc: f64,
    steps: u64,
    pub nn: i64,
    pub params: Params,
    /// (while meshing a big zone) every cell's water in a plain array, NaN where there is none, so looking cells
    /// up is quick; the same answers as the map
    dense: Option<Vec<f64>>,
}

impl Water {
    pub fn new(g: Grid) -> Water {
        Water { g, lvl: OrderedMap::new(), active: OrderedSet::new(), falling: OrderedSet::new(), changed: true, acc: 0.0, steps: 0, nn: g.n * g.n, params: Params::default(), dense: None }
    }

    pub fn idx(&self, i: i64, j: i64, k: i64) -> i64 {
        (j * self.g.n + k) * self.g.n + i
    }
    pub fn open(&self, occ: Occ, i: i64, j: i64, k: i64) -> bool {
        let Grid { n, ny, .. } = self.g;
        if i < 0 || k < 0 || i >= n || k >= n || j < 0 || j >= ny {
            return false; // the world's edge holds water in
        }
        let o = occ(i, j, k);
        o == 0 || o == 2 || o == 4
    }
    pub fn at(&self, i: i64, j: i64, k: i64) -> f64 {
        self.get(self.idx(i, j, k))
    }
    fn get(&self, i: i64) -> f64 {
        if let Some(d) = &self.dense {
            return if i < 0 || i as usize >= d.len() || d[i as usize].is_nan() { 0.0 } else { d[i as usize] };
        }
        self.lvl.get(&i).copied().unwrap_or(0.0)
    }
    fn has(&self, i: i64) -> bool {
        if let Some(d) = &self.dense {
            return i >= 0 && (i as usize) < d.len() && !d[i as usize].is_nan();
        }
        self.lvl.contains_key(&i)
    }
    /// (I, J, K) of a cell index (for indices the water holds, which are never negative)
    fn ijk(&self, i: i64) -> (i64, i64, i64) {
        let n = self.g.n;
        (i % n, i / self.nn, (i / n) % n)
    }

    /// fill the open cells of a column from `j0` up to the height `y` (metres)
    pub fn fill_column(&mut self, occ: Occ, i: i64, k: i64, j0: i64, y: f64) {
        let top = (y - self.g.y0) / self.g.u;
        let mut j = j0;
        while (j as f64) < top {
            if self.open(occ, i, j, k) {
                let ix = self.idx(i, j, k);
                self.lvl.insert(ix, (top - j as f64).min(1.0));
            }
            j += 1;
        }
        self.changed = true;
    }

    /// wake the water in and around a region of cells (end-exclusive) after an edit
    pub fn wake(&mut self, r: [i64; 6]) {
        let Grid { n, ny, .. } = self.g;
        for j in (r[1] - 1).max(0)..=(ny - 1).min(r[4]) {
            for k in (r[2] - 1).max(0)..=(n - 1).min(r[5]) {
                for i in (r[0] - 1).max(0)..=(n - 1).min(r[3]) {
                    let ix = self.idx(i, j, k);
                    if self.has(ix) {
                        self.active.insert(ix);
                    }
                }
            }
        }
    }

    /// Something solid now fills a region: the water in it is pushed out, up onto the cells above (so a block
    /// dropped into the pond raises it a little rather than deleting water).
    pub fn displace(&mut self, occ: Occ, r: [i64; 6]) {
        for j in r[1]..r[4] {
            for k in r[2]..r[5] {
                for i in r[0]..r[3] {
                    let ix = self.idx(i, j, k);
                    let w = self.get(ix);
                    if w == 0.0 || self.open(occ, i, j, k) {
                        continue;
                    }
                    self.lvl.remove(&ix);
                    let mut jj = r[4]; // the first open cell above the region, filled up as far as it takes
                    let mut left = w;
                    while left > 1e-4 && jj < self.g.ny && self.open(occ, i, jj, k) {
                        let jx = self.idx(i, jj, k);
                        let h = self.get(jx);
                        let m = left.min(1.0 - h);
                        if m > 0.0 {
                            self.lvl.insert(jx, h + m);
                            self.active.insert(jx);
                            left -= m;
                        }
                        jj += 1;
                    }
                }
            }
        }
        self.wake(r);
        self.changed = true;
    }

    /// advance by `dt` seconds; water falls about 3 m/s whatever the cell size. Returns true when anything moved
    pub fn update(&mut self, occ: Occ, dt: f64) -> bool {
        if self.active.is_empty() {
            if !self.falling.is_empty() {
                self.falling.clear();
                self.changed = true;
            }
            return false;
        }
        let rate = self.params.speed / self.g.u; // steps per second
        self.acc = (self.acc + dt * rate).min(4.0);
        let mut moved = false;
        while self.acc >= 1.0 {
            self.acc -= 1.0;
            if self.step(occ) {
                moved = true;
            }
        }
        moved
    }

    /// one step over the active cells
    pub fn step(&mut self, occ: Occ) -> bool {
        let n = self.g.n;
        let nn = self.nn;
        let mut list: Vec<i64> = self.active.iter().copied().collect();
        self.active = OrderedSet::new();
        // the lowest first, so a column drains from the bottom and does not leave gaps
        list.sort();
        let mut fell: OrderedSet<i64> = OrderedSet::new();
        let mut moved = false;
        let mut count = 0usize;
        // (the JS `touch`: the water around a changed cell may move now)
        fn touch(next: &mut OrderedSet<i64>, lvl: &OrderedMap<i64, f64>, i: i64, n: i64, nn: i64) {
            next.insert(i);
            for d in [-1, 1, -n, n, -nn, nn] {
                if lvl.contains_key(&(i + d)) {
                    next.insert(i + d);
                }
            }
        }
        for &i in &list {
            count += 1;
            if count > self.params.max_cells {
                self.active.insert(i);
                continue;
            }
            let mut w = self.get(i);
            if w == 0.0 {
                continue;
            }
            let (ci, cj, ck) = self.ijk(i);
            // 1. down
            let down_open = self.open(occ, ci, cj - 1, ck);
            if down_open {
                let b = i - nn;
                let h = self.get(b);
                if h < 1.0 {
                    let m = w.min(1.0 - h);
                    self.lvl.insert(b, h + m);
                    w -= m;
                    fell.insert(b);
                    moved = true;
                    if w < 1e-4 {
                        self.lvl.remove(&i);
                        w = 0.0;
                    } else {
                        self.lvl.insert(i, w);
                    }
                    touch(&mut self.active, &self.lvl, b, n, nn);
                    touch(&mut self.active, &self.lvl, i, n, nn);
                    if w == 0.0 {
                        continue;
                    }
                }
            }
            // 2. sideways, on a floor (solid or full water below)
            if down_open && self.get(i - nn) < 0.999 {
                continue;
            }
            if w < self.params.film {
                // a film: it only runs off an edge, where it can fall
                for (dx, dz) in SIDES {
                    let (ii, kk) = (ci + dx, ck + dz);
                    let j = self.idx(ii, cj, kk);
                    if !self.open(occ, ii, cj, kk) || self.has(j) || !self.open(occ, ii, cj - 1, kk) || self.get(j - nn) >= 0.999 {
                        continue;
                    }
                    self.lvl.insert(j, w);
                    self.lvl.remove(&i);
                    touch(&mut self.active, &self.lvl, j, n, nn);
                    touch(&mut self.active, &self.lvl, i, n, nn);
                    moved = true;
                    w = 0.0;
                    break;
                }
                if w == 0.0 {
                    continue;
                }
                // otherwise films gather into the neighbouring film that holds most, so a puddle forms instead
                let mut best = -1i64;
                let mut bw = w;
                for (dx, dz) in SIDES {
                    let j = self.idx(ci + dx, cj, ck + dz);
                    let h = self.get(j);
                    if h > 0.0 && (h > bw || (h == bw && j > i)) && self.surface(occ, j) {
                        best = j;
                        bw = h;
                    }
                }
                if best >= 0 {
                    let v = self.get(best) + w;
                    self.lvl.insert(best, v);
                    self.lvl.remove(&i);
                    touch(&mut self.active, &self.lvl, best, n, nn);
                    touch(&mut self.active, &self.lvl, i, n, nn);
                    moved = true;
                }
                continue;
            }
            let mut lower = 0usize;
            let mut nb = [0i64; 4];
            let mut nw = [0f64; 4];
            for (dx, dz) in SIDES {
                let (ii, kk) = (ci + dx, ck + dz);
                if !self.open(occ, ii, cj, kk) {
                    continue;
                }
                let j = self.idx(ii, cj, kk);
                let h = self.get(j);
                // (a dry cell over a drop counts as holding a little, so even a film runs over the edge)
                if w - h > self.params.spread {
                    nb[lower] = j;
                    nw[lower] = if h > 0.0 || !self.open(occ, ii, cj - 1, kk) || self.get(j - nn) >= 0.999 { h } else { 1e-9 };
                    lower += 1;
                }
            }
            if lower == 0 {
                continue;
            }
            // a dry neighbour only gets water if its share is no film (or the water would spread thin, gather, spread...)
            if w / (lower as f64 + 1.0) < self.params.film {
                let mut k = 0;
                for s in 0..lower {
                    if nw[s] > 0.0 {
                        nb[k] = nb[s];
                        nw[k] = nw[s];
                        k += 1;
                    }
                }
                lower = k;
                if lower == 0 {
                    continue;
                }
            }
            let mut given = 0.0;
            for s in 0..lower {
                let m = (w - nw[s]) / (lower as f64 + 1.0);
                self.lvl.insert(nb[s], (if nw[s] > 1e-6 { nw[s] } else { 0.0 }) + m);
                given += m;
                touch(&mut self.active, &self.lvl, nb[s], n, nn);
            }
            w -= given;
            self.lvl.insert(i, w);
            touch(&mut self.active, &self.lvl, i, n, nn);
            moved = true;
        }
        if self.falling.iter().any(|i| !fell.contains(i)) {
            self.changed = true;
        }
        self.falling = fell;
        self.steps += 1;
        if self.steps % self.params.level_every == 0 && self.level(occ) {
            moved = true;
        }
        if moved {
            self.changed = true;
        }
        moved
    }

    /// a cell on top of a body of water that rests on something (ground, or full water)
    fn surface(&self, occ: Occ, i: i64) -> bool {
        let w = self.get(i);
        if w == 0.0 || self.has(i + self.nn) {
            return false;
        }
        let (ci, cj, ck) = self.ijk(i);
        !self.open(occ, ci, cj - 1, ck) || self.get(i - self.nn) >= 0.999
    }

    /// Side flow alone evens a pool out only slowly (it spreads like heat). So every few steps each pool surface
    /// that is moving (its cells side by side in one layer) is made flat at once, keeping its water. Returns true
    /// when anything changed.
    fn level(&mut self, occ: Occ) -> bool {
        let n = self.g.n;
        let mut seen = std::collections::HashSet::new();
        let mut any = false;
        // (the JS walks the active set while adding to it; the cells it adds are pool cells already seen, which
        // it then skips, so walking a copy and adding them after gives the same water and the same order)
        let starts: Vec<i64> = self.active.iter().copied().collect();
        for s in starts {
            if seen.contains(&s) || !self.surface(occ, s) {
                continue;
            }
            let mut comp = vec![s];
            seen.insert(s);
            let (mut sum, mut lo, mut hi) = (0.0, f64::INFINITY, f64::NEG_INFINITY);
            let mut c = 0;
            while c < comp.len() {
                let i = comp[c];
                let w = self.get(i);
                sum += w;
                lo = lo.min(w);
                hi = hi.max(w);
                for d in [1, -1, n, -n] {
                    let j = i + d;
                    if seen.contains(&j) || !self.has(j) {
                        continue;
                    }
                    if ((j % n) - (i % n)).abs() > 1 {
                        continue; // (wrapped round a row)
                    }
                    if !self.surface(occ, j) {
                        continue;
                    }
                    seen.insert(j);
                    comp.push(j);
                }
                c += 1;
            }
            if hi - lo < 1e-4 || comp.len() < 2 || sum / (comp.len() as f64) < self.params.film {
                continue; // (films gather on their own)
            }
            let avg = sum / comp.len() as f64;
            for &i in &comp {
                self.lvl.insert(i, avg);
                self.active.insert(i);
            }
            any = true;
            self.changed = true;
        }
        any
    }

    /// The water's surface (7 floats a vertex): a top where nothing wet is above, sides where it stands higher than
    /// an open neighbour, a bottom under falling water. Colour carries the face normal (as n * 0.5 + 0.5) and alpha
    /// is 1 - how fast it flows, for the water shader. Tops of the same height merge along x.
    pub fn mesh(&mut self, occ: Occ) -> Vec<f32> {
        self.mesh_skipping(occ, &|_, _, _| false)
    }

    /// Like [`Water::mesh`], leaving out the tops of the cells `skip(I, J, K)` names (an addition to the engine:
    /// WorldShard draws the sea's top as a separate surface that waves move).
    pub fn mesh_skipping(&mut self, occ: Occ, skip: &dyn Fn(i64, i64, i64) -> bool) -> Vec<f32> {
        self.mesh_where(occ, skip, &|_, _, _| true)
    }

    /// Like [`Water::mesh_skipping`], drawing only the cells `keep(I, J, K)` names (an addition: WorldShard draws
    /// water at rest with the world's own surface, and only what has moved as voxels).
    pub fn mesh_where(&mut self, occ: Occ, skip: &dyn Fn(i64, i64, i64) -> bool, keep: &dyn Fn(i64, i64, i64) -> bool) -> Vec<f32> {
        let list: Vec<(i64, f64)> = self.lvl.iter().map(|(&i, &w)| (i, w)).collect();
        self.mesh_list(occ, skip, keep, &list)
    }

    /// The mesh of just the cells listed (with their water), for a zone that knows which cells moved (the
    /// faces are the same; only their order can differ from the engine's).
    pub fn mesh_of(&mut self, occ: Occ, skip: &dyn Fn(i64, i64, i64) -> bool, cells: &[i64], dense: Vec<f64>) -> (Vec<f32>, Vec<f64>) {
        let list: Vec<(i64, f64)> = cells.iter().filter_map(|&i| dense.get(i as usize).copied().filter(|w| !w.is_nan()).map(|w| (i, w))).collect();
        self.dense = Some(dense);
        let out = self.mesh_list(occ, skip, &|_, _, _| true, &list);
        (out, self.dense.take().unwrap_or_default())
    }

    /// Every cell's water in a plain array (NaN where there is none), for quick looking up.
    pub fn dense(&self, mut d: Vec<f64>) -> Vec<f64> {
        d.clear();
        d.resize((self.nn * self.g.ny) as usize, f64::NAN);
        for (&i, &w) in self.lvl.iter() {
            if i >= 0 && (i as usize) < d.len() {
                d[i as usize] = w;
            }
        }
        d
    }

    fn mesh_list(&mut self, occ: Occ, skip: &dyn Fn(i64, i64, i64) -> bool, keep: &dyn Fn(i64, i64, i64) -> bool, list: &[(i64, f64)]) -> Vec<f32> {
        let nn = self.nn;
        let Grid { n, u, x0, y0, z0, .. } = self.g;
        let mut out = Out::new();
        let mut tops: Vec<f64> = Vec::new();
        let q = |v: f64| js_round(v * 64.0) / 64.0;
        for &(i, w) in list {
            let (ci, cj, ck) = self.ijk(i);
            if !keep(ci, cj, ck) {
                continue;
            }
            let fall = self.falling.contains(&i);
            let flow = if fall { 0.9 } else { 0.0 };
            let above = self.get(i + nn);
            let h = if above > 0.0 { 1.0 } else { w };
            let xa = x0 + ci as f64 * u;
            let xb = xa + u;
            let ya = y0 + cj as f64 * u;
            let za = z0 + ck as f64 * u;
            let zb = za + u;
            let yb = ya + h * u;
            if above == 0.0 && self.open(occ, ci, cj + 1, ck) && !skip(ci, cj, ck) {
                tops.extend_from_slice(&[cj as f64, ck as f64, q(w), ci as f64, if fall { 1.0 } else { 0.0 }]);
            }
            // sides that show: an open neighbour holding less (a waterfall's sides, a pool's edge in the air)
            let side = |ii: i64, kk: i64| -> f64 {
                let j = self.idx(ii, cj, kk);
                let o = self.get(j);
                if o >= h - 0.03 {
                    return -1.0; // (looked at first: it is cheaper than asking the world)
                }
                let oh = if self.has(j + nn) { 1.0 } else { o };
                if oh < h - 0.03 && self.open(occ, ii, cj, kk) {
                    ya + oh * u
                } else {
                    -1.0
                }
            };
            let a = 1.0 - flow;
            let b = side(ci + 1, ck);
            if b >= 0.0 {
                out.quad(&[xb, b, za, xb, yb, za, xb, yb, zb, xb, b, zb], 1.0, 0.5, 0.5, a);
            }
            let b = side(ci - 1, ck);
            if b >= 0.0 {
                out.quad(&[xa, b, za, xa, b, zb, xa, yb, zb, xa, yb, za], 0.0, 0.5, 0.5, a);
            }
            let b = side(ci, ck + 1);
            if b >= 0.0 {
                out.quad(&[xa, b, zb, xb, b, zb, xb, yb, zb, xa, yb, zb], 0.5, 0.5, 1.0, a);
            }
            let b = side(ci, ck - 1);
            if b >= 0.0 {
                out.quad(&[xa, b, za, xa, yb, za, xb, yb, za, xb, b, za], 0.5, 0.5, 0.0, a);
            }
            if !self.has(i - nn) && self.open(occ, ci, cj - 1, ck) {
                out.quad(&[xa, ya, za, xb, ya, za, xb, ya, zb, xa, ya, zb], 0.5, 0.0, 0.5, a);
            }
        }
        // tops: sorted by layer, row, height (in 64ths), falling, then x, and merged into runs along x
        let nt = tops.len() / 5;
        let nf = n as f64;
        let mut keys: Vec<f64> = (0..nt)
            .map(|k| ((tops[k * 5] * nf + tops[k * 5 + 1]) * 130.0 + js_round(tops[k * 5 + 2] * 64.0) * 2.0 + tops[k * 5 + 4]) * nf + tops[k * 5 + 3])
            .collect();
        keys.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let mut s = 0;
        while s < nt {
            let k0 = keys[s];
            let i0 = k0 % nf;
            let rest = (k0 - i0) / nf;
            let mut i1 = i0 + 1.0;
            let mut e = s + 1;
            while e < nt && keys[e] == k0 + (i1 - i0) {
                i1 += 1.0;
                e += 1;
            }
            let wf = rest % 130.0;
            let jk = (rest - wf) / 130.0;
            let k = jk % nf;
            let j = (jk - k) / nf;
            let f = wf % 2.0;
            let w = (wf - f) / 128.0;
            let y = y0 + (j + w) * u;
            let (xa, xb, za) = (x0 + i0 * u, x0 + i1 * u, z0 + k * u);
            let zb = za + u;
            out.quad(&[xa, y, za, xa, y, zb, xb, y, zb, xb, y, za], 0.5, 1.0, 0.5, if f != 0.0 { 0.1 } else { 1.0 });
            s = e;
        }
        self.changed = false;
        out.floats().to_vec()
    }

    /// total water, in cells (for tests: it should not change)
    pub fn volume(&self) -> f64 {
        self.lvl.values().sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn golden() -> HashMap<String, Vec<f64>> {
        let text = include_str!("testdata/water-golden.txt");
        let mut m = HashMap::new();
        let mut lines = text.lines();
        while let (Some(name), Some(vals)) = (lines.next(), lines.next()) {
            let v = vals.split_whitespace().map(|x| x.parse::<f64>().unwrap()).collect();
            m.insert(name.trim_start_matches('#').to_string(), v);
        }
        m
    }

    struct World {
        n: i64,
        occ: Vec<u8>,
    }
    impl World {
        fn new(n: i64, ny: i64, g: impl Fn(i64, i64) -> i64) -> World {
            let mut occ = vec![0u8; (n * ny * n) as usize];
            for k in 0..n {
                for i in 0..n {
                    for j in 0..ny.min(g(i, k)) {
                        occ[((j * n + k) * n + i) as usize] = 1;
                    }
                }
            }
            World { n, occ }
        }
        fn set(&mut self, r: [i64; 6], v: u8) {
            for j in r[1]..r[4] {
                for k in r[2]..r[5] {
                    for i in r[0]..r[3] {
                        self.occ[((j * self.n + k) * self.n + i) as usize] = v;
                    }
                }
            }
        }
        fn at(&self) -> impl Fn(i64, i64, i64) -> u8 + '_ {
            move |i, j, k| self.occ[((j * self.n + k) * self.n + i) as usize]
        }
    }

    fn check(g: &HashMap<String, Vec<f64>>, name: &str, w: &Water) {
        let mut l = Vec::new();
        for (&i, &v) in w.lvl.iter() {
            l.push(i as f64);
            l.push(v);
        }
        assert_eq!(&l, &g[&format!("{name}.lvl")], "{name}: water");
        let a: Vec<f64> = w.active.iter().map(|&i| i as f64).collect();
        assert_eq!(&a, &g[&format!("{name}.active")], "{name}: active");
        let f: Vec<f64> = w.falling.iter().map(|&i| i as f64).collect();
        assert_eq!(&f, &g[&format!("{name}.falling")], "{name}: falling");
    }
    fn check_mesh(g: &HashMap<String, Vec<f64>>, name: &str, m: &[f32]) {
        let want = &g[name];
        assert_eq!(m.len(), want.len(), "{name}: mesh size");
        for (k, (a, b)) in m.iter().zip(want).enumerate() {
            assert_eq!(*a as f64, *b, "{name}: float {k}");
        }
    }
    fn grid(n: i64, ny: i64, u: f64) -> Grid {
        Grid { n, ny, u, x0: 0.5, y0: -1.0, z0: 2.0 }
    }

    #[test]
    fn pond_trench_and_block_match_the_engine() {
        let g = golden();
        let (n, ny, u) = (12, 10, 0.5);
        let gh = |i: i64, k: i64| {
            let d = ((i - 4) as f64).hypot((k - 4) as f64);
            if d < 4.0 { 2 + d.floor() as i64 } else { 6 }
        };
        let mut wd = World::new(n, ny, gh);
        let mut w = Water::new(grid(n, ny, u));
        for k in 0..n {
            for i in 0..n {
                if gh(i, k) as f64 * u - 1.0 < 1.6 {
                    w.fill_column(&wd.at(), i, k, gh(i, k), 1.6);
                }
            }
        }
        check(&g, "pond.filled", &w);
        check_mesh(&g, "pond.mesh0", &w.mesh(&wd.at()));
        for _ in 0..30 {
            w.step(&wd.at());
        }
        check(&g, "pond.30", &w);
        let r = [7, 3, 3, 12, 6, 5];
        wd.set(r, 0);
        w.wake(r);
        for _ in 0..12 {
            w.step(&wd.at());
        }
        check(&g, "pond.dug12", &w);
        check_mesh(&g, "pond.mesh12", &w.mesh(&wd.at()));
        let mut steps = 0;
        while !w.active.is_empty() && steps < 600 {
            w.step(&wd.at());
            steps += 1;
        }
        assert_eq!(steps as f64, g["pond.settle"][0]);
        check(&g, "pond.end", &w);
        check_mesh(&g, "pond.mesh", &w.mesh(&wd.at()));
        assert_eq!(w.volume(), g["pond.volume"][0]);
        let rb = [3, 2, 3, 5, 5, 5];
        wd.set(rb, 1);
        w.displace(&wd.at(), rb);
        check(&g, "block.displaced", &w);
        for _ in 0..60 {
            w.step(&wd.at());
        }
        check(&g, "block.60", &w);
        check_mesh(&g, "block.mesh", &w.mesh(&wd.at()));
        assert_eq!(w.volume(), g["block.volume"][0]);
    }

    #[test]
    fn water_falls_off_a_shelf_like_the_engine() {
        let g = golden();
        let (n, ny, u) = (10, 10, 0.25);
        let wd = World::new(n, ny, |i, _| if i < 4 { 7 } else { 1 });
        let mut w = Water::new(grid(n, ny, u));
        for k in 0..n {
            for i in 0..2 {
                w.fill_column(&wd.at(), i, k, 7, -1.0 + 9.0 * u);
            }
        }
        w.wake([0, 0, 0, n, ny, n]); // (filled water rests until something wakes it)
        for _ in 0..3 {
            w.step(&wd.at());
        }
        check(&g, "fall.3", &w);
        let m = w.mesh(&wd.at());
        check_mesh(&g, "fall.mesh3", &m);
        // (water in the air shows its underside)
        assert!(m.chunks(7).any(|v| v[4] == 0.0), "a face looking down");
        for _ in 0..5 {
            w.step(&wd.at());
        }
        check(&g, "fall.8", &w);
        check_mesh(&g, "fall.mesh8", &w.mesh(&wd.at()));
        for _ in 0..40 {
            w.update(&wd.at(), 0.05);
        }
        check(&g, "fall.update", &w);
        check_mesh(&g, "fall.mesh", &w.mesh(&wd.at()));
        assert_eq!(w.volume(), g["fall.volume"][0]);
    }

    #[test]
    fn films_gather_and_run_off_like_the_engine() {
        let g = golden();
        let (n, ny, u) = (8, 6, 0.5);
        let wd = World::new(n, ny, |i, _| if i >= 6 { 0 } else { 2 });
        let mut w = Water::new(grid(n, ny, u));
        let idx = |i: i64, j: i64, k: i64| (j * n + k) * n + i;
        for (c, v) in [((2, 2, 2), 0.03), ((3, 2, 2), 0.035), ((5, 2, 5), 0.02), ((1, 2, 6), 0.2)] {
            w.lvl.insert(idx(c.0, c.1, c.2), v);
            w.active.insert(idx(c.0, c.1, c.2));
        }
        for s in 0..3 {
            w.step(&wd.at());
            check(&g, &format!("film.{s}"), &w);
        }
        let mut steps = 0;
        while !w.active.is_empty() && steps < 300 {
            w.step(&wd.at());
            steps += 1;
        }
        assert_eq!(steps as f64, g["film.settle"][0]);
        check(&g, "film.end", &w);
        check_mesh(&g, "film.mesh", &w.mesh(&wd.at()));
    }
}
