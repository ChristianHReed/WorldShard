//! Box voxels: a Rust port of the voxel engine's `voxelcore.ts` (v0.1.0).
//!
//! A voxel here is a BOX of whole cubes, not a fixed cube. Mesh -> small cubes -> runs of one colour merged
//! into long boxes (poles, planks, roof courses). Only faces open to the air are meshed (greedy rectangles).
//! Damage carves a block out: boxes split at its edges, and the cut-out part is returned to throw as debris.
//!
//! Input mesh: triangle list, 6 floats a vertex: x, y, z, r, g, b (colours 0..1).
//! Output mesh: triangle list, 7 floats a vertex: x, y, z, r, g, b, a.
//!
//! The port follows the TypeScript line for line (same loops, same order, same JavaScript rounding), so it
//! gives the same boxes and faces as the original; `tests` checks that against the JS engine's own output.

use super::{js_hypot3, js_round, OrderedMap, Rng};

/// A box of whole cubes, end-exclusive (`x0 <= i < x1`), with its colour key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VBox {
    pub x0: i32,
    pub y0: i32,
    pub z0: i32,
    pub x1: i32,
    pub y1: i32,
    pub z1: i32,
    pub c: i32,
}

/// A voxel model: a grid of cubes of size `u` starting at (ox, oy, oz), as merged boxes.
#[derive(Clone, Debug)]
pub struct Model {
    /// cube size
    pub u: f64,
    pub ox: f64,
    pub oy: f64,
    pub oz: f64,
    pub nx: usize,
    pub ny: usize,
    pub nz: usize,
    pub boxes: Vec<VBox>,
    /// cube cell numbers facing open air (where a blow can land)
    pub surface: Vec<i32>,
    pub cubes: usize,
}

/// Options for [`voxelize`].
#[derive(Clone, Debug, Default)]
pub struct VoxelOpts {
    /// a fixed grid (else it fits the mesh)
    pub origin: Option<[f64; 3]>,
    pub dims: Option<[usize; 3]>,
    /// fill each column between its lowest and highest cube (walls, rocks)
    pub solid: bool,
    /// colour steps per channel; fewer = longer boxes (default 7)
    pub steps: Option<i32>,
}

/// Where a model stands: a turn about y, then a scale.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placement {
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub yaw: f64,
    pub scale: f64,
}

impl Placement {
    pub const HERE: Placement = Placement { x: 0.0, y: 0.0, z: 0.0, yaw: 0.0, scale: 1.0 };
    pub fn new(x: f64, y: f64, z: f64, yaw: f64) -> Self {
        Placement { x, y, z, yaw, scale: 1.0 }
    }
}

fn q(v: f64, steps: i32) -> i32 {
    js_round(v.clamp(0.0, 1.0) * steps as f64) as i32
}

/// A colour packed in one int (0 = empty). 6 bits per channel at most.
pub fn encode(r: f64, g: f64, b: f64, steps: i32) -> i32 {
    1 + ((q(r, steps) << 12) | (q(g, steps) << 6) | q(b, steps))
}

/// The colour a key stands for (0..1 each).
pub fn decode(k: i32, steps: i32) -> [f64; 3] {
    let v = k - 1;
    let s = steps as f64;
    [((v >> 12) & 63) as f64 / s, ((v >> 6) & 63) as f64 / s, (v & 63) as f64 / s]
}

/// Sample a triangle list (6 floats a vertex) into cubes of size `u`; each cube takes its majority colour, and
/// runs are greedy-merged into boxes.
pub fn voxelize(tris: &[f64], u: f64, o: &VoxelOpts) -> Model {
    const S: usize = 6;
    let steps = o.steps.unwrap_or(7);
    let (ox, oy, oz, nx, ny, nz);
    if let (Some(origin), Some(dims)) = (o.origin, o.dims) {
        (ox, oy, oz) = (origin[0], origin[1], origin[2]);
        (nx, ny, nz) = (dims[0], dims[1], dims[2]);
    } else {
        let mut a = [f64::INFINITY; 3];
        let mut b = [f64::NEG_INFINITY; 3];
        let mut i = 0;
        while i + S <= tris.len() {
            for k in 0..3 {
                a[k] = a[k].min(tris[i + k]);
                b[k] = b[k].max(tris[i + k]);
            }
            i += S;
        }
        if !a[0].is_finite() {
            a = [0.0; 3];
            b = [u; 3];
        }
        (ox, oy, oz) = (a[0], a[1], a[2]);
        nx = ((b[0] - a[0]) / u).floor() as usize + 1;
        ny = ((b[1] - a[1]) / u).floor() as usize + 1;
        nz = ((b[2] - a[2]) / u).floor() as usize + 1;
    }
    let total = nx * ny * nz;
    let mut col = vec![0i32; total];
    let mut votes = vec![0u8; total];
    let mut mark = |x: f64, y: f64, z: f64, key: i32| {
        let i = ((x - ox) / u).floor();
        let j = ((y - oy) / u).floor();
        let k = ((z - oz) / u).floor();
        if i < 0.0 || j < 0.0 || k < 0.0 || i >= nx as f64 || j >= ny as f64 || k >= nz as f64 {
            return;
        }
        let c = (j as usize * nz + k as usize) * nx + i as usize;
        if votes[c] == 0 {
            // majority vote keeps edges crisp
            col[c] = key;
            votes[c] = 1;
        } else if col[c] == key {
            if votes[c] < 255 {
                votes[c] += 1;
            }
        } else {
            votes[c] -= 1;
        }
    };
    let mut t = 0;
    while t + S * 3 <= tris.len() {
        let p = |n: usize| [tris[t + n * S], tris[t + n * S + 1], tris[t + n * S + 2]];
        let (a, b, c) = (p(0), p(1), p(2));
        let key = encode(tris[t + 3], tris[t + 4], tris[t + 5], steps);
        let e = js_hypot3(b[0] - a[0], b[1] - a[1], b[2] - a[2])
            .max(js_hypot3(c[0] - b[0], c[1] - b[1], c[2] - b[2]))
            .max(js_hypot3(a[0] - c[0], a[1] - c[1], a[2] - c[2]));
        // (no cap: a long triangle gets as many samples as it needs)
        let n = 1.0f64.max((e / (u * 0.4)).ceil()) as usize;
        for i in 0..=n {
            for j in 0..=(n - i) {
                let (pp, r) = (i as f64 / n as f64, j as f64 / n as f64);
                mark(
                    a[0] + (b[0] - a[0]) * pp + (c[0] - a[0]) * r,
                    a[1] + (b[1] - a[1]) * pp + (c[1] - a[1]) * r,
                    a[2] + (b[2] - a[2]) * pp + (c[2] - a[2]) * r,
                    key,
                );
            }
        }
        t += S * 3;
    }
    if o.solid {
        for k in 0..nz {
            for i in 0..nx {
                let (mut lo, mut hi) = (-1i64, -1i64);
                for j in 0..ny {
                    if col[(j * nz + k) * nx + i] != 0 {
                        if lo < 0 {
                            lo = j as i64;
                        }
                        hi = j as i64;
                    }
                }
                if lo < 0 {
                    continue;
                }
                let d = decode(col[(hi as usize * nz + k) * nx + i], steps);
                let inner = encode(d[0] * 0.82, d[1] * 0.82, d[2] * 0.82, steps);
                for j in lo as usize..hi as usize {
                    let c = (j * nz + k) * nx + i;
                    if col[c] == 0 {
                        col[c] = inner;
                    }
                }
            }
        }
    }
    from_cells(&col, u, [ox, oy, oz], [nx, ny, nz], true)
}

/// A model straight from a grid of colour keys (0 = empty, index `(y*nz + z)*nx + x`), greedy-merged into
/// boxes. This is how anything that is already cells (terrain, a world chunk, edited voxels) becomes the same
/// kind of model `voxelize` makes. `surface: false` skips the open-air surface list (only `blow` needs it).
pub fn from_cells(col: &[i32], u: f64, origin: [f64; 3], dims: [usize; 3], surface: bool) -> Model {
    let [ox, oy, oz] = origin;
    let [nx, ny, nz] = dims;
    let total = nx * ny * nz;
    let boxes = merge(col, nx, ny, nz);
    let cubes = col[..total].iter().filter(|&&c| c != 0).count();
    let mut m = Model { u, ox, oy, oz, nx, ny, nz, boxes, surface: Vec::new(), cubes };
    if !surface {
        return m;
    }
    let occ = fill_occ(nx, ny, nz, &m.boxes);
    let air = outside(&occ, nx, ny, nz);
    let mut surf = Vec::new();
    let (inx, iny, inz) = (nx as i64, ny as i64, nz as i64);
    for j in 0..ny {
        for k in 0..nz {
            for i in 0..nx {
                let c = (j * nz + k) * nx + i;
                let (ii, jj, kk) = (i as i64, j as i64, k as i64);
                if occ[c] != 0
                    && (open(&air, inx, iny, inz, ii + 1, jj, kk)
                        || open(&air, inx, iny, inz, ii - 1, jj, kk)
                        || open(&air, inx, iny, inz, ii, jj + 1, kk)
                        || open(&air, inx, iny, inz, ii, jj - 1, kk)
                        || open(&air, inx, iny, inz, ii, jj, kk + 1)
                        || open(&air, inx, iny, inz, ii, jj, kk - 1))
                {
                    surf.push(c as i32);
                }
            }
        }
    }
    m.surface = surf;
    m
}

/// greedy merge: along x, then z, then y
fn merge(col: &[i32], nx: usize, ny: usize, nz: usize) -> Vec<VBox> {
    let mut used = vec![0u8; nx * ny * nz];
    let mut boxes = Vec::new();
    for y in 0..ny {
        for z in 0..nz {
            for x in 0..nx {
                let i = (y * nz + z) * nx + x;
                let c = col[i];
                if c == 0 || used[i] != 0 {
                    continue;
                }
                let mut x1 = x + 1;
                while x1 < nx && col[i + (x1 - x)] == c && used[i + (x1 - x)] == 0 {
                    x1 += 1;
                }
                let mut z1 = z + 1;
                'grow: while z1 < nz {
                    for xx in x..x1 {
                        let j = (y * nz + z1) * nx + xx;
                        if col[j] != c || used[j] != 0 {
                            break 'grow;
                        }
                    }
                    z1 += 1;
                }
                let mut y1 = y + 1;
                'up: while y1 < ny {
                    for zz in z..z1 {
                        for xx in x..x1 {
                            let j = (y1 * nz + zz) * nx + xx;
                            if col[j] != c || used[j] != 0 {
                                break 'up;
                            }
                        }
                    }
                    y1 += 1;
                }
                for yy in y..y1 {
                    for zz in z..z1 {
                        for xx in x..x1 {
                            used[(yy * nz + zz) * nx + xx] = 1;
                        }
                    }
                }
                boxes.push(VBox {
                    x0: x as i32,
                    y0: y as i32,
                    z0: z as i32,
                    x1: x1 as i32,
                    y1: y1 as i32,
                    z1: z1 as i32,
                    c,
                });
            }
        }
    }
    boxes
}

fn fill_occ(nx: usize, ny: usize, nz: usize, boxes: &[VBox]) -> Vec<u8> {
    let mut occ = vec![0u8; nx * ny * nz];
    for b in boxes {
        for y in b.y0..b.y1 {
            for z in b.z0..b.z1 {
                let r = (y as usize * nz + z as usize) * nx;
                occ[r + b.x0 as usize..r + b.x1 as usize].fill(1);
            }
        }
    }
    occ
}

/// Empty cubes the open air reaches (sealed hollows are not "outside"). Everything above a column's highest
/// solid cube is air straight away; the flood then only walks the few empty cubes below that (overhangs,
/// rooms, hollows), so a chunk of plain ground costs one pass instead of a flood through all of its air.
fn outside(occ: &[u8], nx: usize, ny: usize, nz: usize) -> Vec<u8> {
    let l = nx * nz;
    let mut air = vec![0u8; occ.len()];
    let mut top = vec![-1i64; l];
    for c in 0..l {
        let mut t = -1i64;
        for y in (0..ny).rev() {
            if occ[y * l + c] != 0 {
                t = y as i64;
                break;
            }
        }
        top[c] = t;
        for y in (t + 1) as usize..ny {
            air[y * l + c] = 1;
        }
    }
    let mut stack: Vec<usize> = Vec::with_capacity(1 << 12);
    let push = |air: &mut Vec<u8>, stack: &mut Vec<usize>, c: usize| {
        if occ[c] == 0 && air[c] == 0 {
            air[c] = 1;
            stack.push(c);
        }
    };
    // seeds: the grid's open sides, and the empty cubes beside a column's air (below the neighbour's top)
    for z in 0..nz {
        for x in 0..nx {
            let c = z * nx + x;
            let t = top[c];
            if x == 0 || z == 0 || x == nx - 1 || z == nz - 1 {
                let mut y = 0i64;
                while y <= t {
                    push(&mut air, &mut stack, y as usize * l + c);
                    y += 1;
                }
            }
            let mut hi = t;
            if x > 0 {
                hi = hi.max(top[c - 1]);
            }
            if x < nx - 1 {
                hi = hi.max(top[c + 1]);
            }
            if z > 0 {
                hi = hi.max(top[c - nx]);
            }
            if z < nz - 1 {
                hi = hi.max(top[c + nx]);
            }
            let mut y = t + 1;
            while y <= hi {
                let i = y as usize * l + c;
                if x > 0 {
                    push(&mut air, &mut stack, i - 1);
                }
                if x < nx - 1 {
                    push(&mut air, &mut stack, i + 1);
                }
                if z > 0 {
                    push(&mut air, &mut stack, i - nx);
                }
                if z < nz - 1 {
                    push(&mut air, &mut stack, i + nx);
                }
                y += 1;
            }
        }
    }
    // the bottom layer is open too
    for x in 0..nx {
        for z in 0..nz {
            push(&mut air, &mut stack, z * nx + x);
        }
    }
    while let Some(c) = stack.pop() {
        let x = c % nx;
        let z = (c / nx) % nz;
        let y = c / l;
        if x > 0 {
            push(&mut air, &mut stack, c - 1);
        }
        if x < nx - 1 {
            push(&mut air, &mut stack, c + 1);
        }
        if z > 0 {
            push(&mut air, &mut stack, c - nx);
        }
        if z < nz - 1 {
            push(&mut air, &mut stack, c + nx);
        }
        if y > 0 {
            push(&mut air, &mut stack, c - l);
        }
        if y < ny - 1 {
            push(&mut air, &mut stack, c + l);
        }
    }
    air
}

fn open(air: &[u8], nx: i64, ny: i64, nz: i64, x: i64, y: i64, z: i64) -> bool {
    x < 0 || y < 0 || z < 0 || x >= nx || y >= ny || z >= nz || air[((y * nz + z) * nx + x) as usize] == 1
}

/// Cut a block (in cube coords, end-exclusive) out of `boxes` IN PLACE. Boxes it touches split at its edges
/// (a long plank becomes two planks). Returns the removed boxes to throw as debris.
pub fn carve(boxes: &mut Vec<VBox>, x0: i32, y0: i32, z0: i32, x1: i32, y1: i32, z1: i32) -> Vec<VBox> {
    let mut keep = Vec::with_capacity(boxes.len() + 6);
    let mut gone = Vec::new();
    for &b in boxes.iter() {
        let (ix0, ix1) = (b.x0.max(x0), b.x1.min(x1));
        let (iy0, iy1) = (b.y0.max(y0), b.y1.min(y1));
        let (iz0, iz1) = (b.z0.max(z0), b.z1.min(z1));
        if ix0 >= ix1 || iy0 >= iy1 || iz0 >= iz1 {
            keep.push(b);
            continue;
        }
        let c = b.c;
        gone.push(VBox { x0: ix0, y0: iy0, z0: iz0, x1: ix1, y1: iy1, z1: iz1, c });
        if b.x0 < ix0 {
            keep.push(VBox { x0: b.x0, x1: ix0, y0: b.y0, y1: b.y1, z0: b.z0, z1: b.z1, c });
        }
        if ix1 < b.x1 {
            keep.push(VBox { x0: ix1, x1: b.x1, y0: b.y0, y1: b.y1, z0: b.z0, z1: b.z1, c });
        }
        if b.z0 < iz0 {
            keep.push(VBox { x0: ix0, x1: ix1, y0: b.y0, y1: b.y1, z0: b.z0, z1: iz0, c });
        }
        if iz1 < b.z1 {
            keep.push(VBox { x0: ix0, x1: ix1, y0: b.y0, y1: b.y1, z0: iz1, z1: b.z1, c });
        }
        if b.y0 < iy0 {
            keep.push(VBox { x0: ix0, x1: ix1, y0: b.y0, y1: iy0, z0: iz0, z1: iz1, c });
        }
        if iy1 < b.y1 {
            keep.push(VBox { x0: ix0, x1: ix1, y0: iy1, y1: b.y1, z0: iz0, z1: iz1, c });
        }
    }
    *boxes = keep;
    gone
}

/// A deterministic blow: the same (seed, k) always cuts the same place, so every client agrees on the damage.
/// `hash(a, b, c)` must return 0..1. It lands high on the outside. Returns the removed boxes.
pub fn blow(m: &Model, boxes: &mut Vec<VBox>, seed: f64, k: f64, hash: &dyn Fn(f64, f64, f64) -> f64, size: f64) -> Vec<VBox> {
    if m.surface.is_empty() {
        return Vec::new();
    }
    let h = |a: f64| hash(seed * 131.0 + k, a, 77.0);
    let (mut best, mut by) = (-1i64, -1i64);
    for t in 0..3 {
        let c = m.surface[(h(t as f64) * m.surface.len() as f64).floor() as usize] as i64;
        let y = c / (m.nx * m.nz) as i64;
        if y > by {
            by = y;
            best = c;
        }
    }
    let cx = best % m.nx as i64;
    let cz = (best / m.nx as i64) % m.nz as i64;
    let big = m.nx.max(m.ny).max(m.nz) as f64;
    let base = 2.0f64.max(js_round(big * size * (0.7 + 0.6 * h(5.0))));
    let s = |a: f64| 1.0f64.max(js_round(base * (0.7 + 0.6 * h(6.0 + a)))) as i64;
    let (sx, sy, sz) = (s(0.0), s(1.0), s(2.0));
    let (x0, y0, z0) = (cx - (sx >> 1), by - (sy >> 1), cz - (sz >> 1));
    carve(boxes, x0 as i32, y0 as i32, z0 as i32, (x0 + sx) as i32, (y0 + sy) as i32, (z0 + sz) as i32)
}

/// A growing vertex list: 7 floats a vertex (x, y, z, r, g, b, a).
#[derive(Clone, Debug, Default)]
pub struct Out {
    pub data: Vec<f32>,
}

impl Out {
    pub fn new() -> Self {
        Out { data: Vec::with_capacity(7 * 6 * 256) }
    }
    pub fn clear(&mut self) {
        self.data.clear();
    }
    pub fn vert(&mut self, x: f64, y: f64, z: f64, r: f64, g: f64, b: f64, a: f64) {
        self.data.extend_from_slice(&[x as f32, y as f32, z as f32, r as f32, g as f32, b as f32, a as f32]);
    }
    /// two triangles from four corners (12 floats)
    pub fn quad(&mut self, c: &[f64; 12], r: f64, g: f64, b: f64, a: f64) {
        self.vert(c[0], c[1], c[2], r, g, b, a);
        self.vert(c[3], c[4], c[5], r, g, b, a);
        self.vert(c[6], c[7], c[8], r, g, b, a);
        self.vert(c[0], c[1], c[2], r, g, b, a);
        self.vert(c[6], c[7], c[8], r, g, b, a);
        self.vert(c[9], c[10], c[11], r, g, b, a);
    }
    pub fn verts(&self) -> usize {
        self.data.len() / 7
    }
    pub fn floats(&self) -> &[f32] {
        &self.data
    }
}

/// Mesh only the faces open to the air, merged into the fewest rectangles, placed in the world (yaw about y).
/// Every quad is wound counter-clockwise seen from outside, so back faces can be culled. `beyond(x, y, z)` says
/// whether a cube just outside the grid (in this model's cube coordinates) is solid. A world cut into chunks
/// passes the neighbouring chunks here, so faces pressed against a neighbour's solid cubes (the chunk seams) are
/// not meshed. Without it, everything outside the grid is open air.
pub fn faces(
    m: &Model,
    boxes: &[VBox],
    out: &mut Out,
    at: &Placement,
    alpha: f64,
    steps: i32,
    beyond: Option<&dyn Fn(i32, i32, i32) -> bool>,
) {
    let (nx, ny, nz, u) = (m.nx, m.ny, m.nz, m.u);
    let sc = at.scale;
    let air = outside(&fill_occ(nx, ny, nz, boxes), nx, ny, nz);
    let (c, sn) = (at.yaw.cos(), at.yaw.sin());
    let mut quad = [0.0f64; 12];
    let place = |quad: &mut [f64; 12], k: usize, x: i32, y: i32, z: i32| {
        let lx = (m.ox + x as f64 * u) * sc;
        let lz = (m.oz + z as f64 * u) * sc;
        quad[k * 3] = at.x + lx * c + lz * sn;
        quad[k * 3 + 1] = at.y + (m.oy + y as f64 * u) * sc;
        quad[k * 3 + 2] = at.z - lx * sn + lz * c;
    };
    // 1. every open cube face, grouped by the plane it lies in (axis, side, layer), with its colour
    let dims = [nx as i32, ny as i32, nz as i32];
    let mut planes: OrderedMap<i32, Vec<i32>> = OrderedMap::new();
    let (mut lo, mut hi, mut probe) = ([0i32; 3], [0i32; 3], [0i32; 3]);
    for bx in boxes {
        lo = [bx.x0, bx.y0, bx.z0];
        hi = [bx.x1, bx.y1, bx.z1];
        for f in 0..6 {
            let ax = f >> 1;
            let plus = f & 1 == 0;
            if ax == 1 && !plus && bx.y0 == 0 {
                continue; // underneath is never seen
            }
            let (pa, pb) = ((ax + 1) % 3, (ax + 2) % 3);
            let na = dims[pa];
            let layer = if plus { hi[ax] } else { lo[ax] };
            let key = f as i32 * 4096 + layer;
            probe[ax] = if plus { hi[ax] } else { lo[ax] - 1 };
            for b in lo[pb]..hi[pb] {
                for a in lo[pa]..hi[pa] {
                    probe[pa] = a;
                    probe[pb] = b;
                    let [px, py, pz] = probe;
                    let ex = if px < 0 || py < 0 || pz < 0 || px >= dims[0] || py >= dims[1] || pz >= dims[2] {
                        match beyond {
                            Some(f) => !f(px, py, pz),
                            None => true,
                        }
                    } else {
                        air[((py * dims[2] + pz) * dims[0] + px) as usize] == 1
                    };
                    if !ex {
                        continue;
                    }
                    let list = planes.get_or_insert_with(key, Vec::new);
                    list.push(b * na + a);
                    list.push(bx.c);
                }
            }
        }
    }
    let _ = (lo, hi);
    // 2. each plane merged into the fewest rectangles of one colour, across box edges: a flat field of one colour
    // is one quad however many boxes it is made of
    let mut mk: Vec<i32> = Vec::new();
    let mut pt = [0i32; 3];
    for (&key, list) in planes.iter() {
        let f = key / 4096;
        let layer = key % 4096;
        let ax = (f >> 1) as usize;
        let plus = f & 1 == 0;
        let (pa, pb) = ((ax + 1) % 3, (ax + 2) % 3);
        let (na, nb) = (dims[pa], dims[pb]);
        let need = (na * nb) as usize;
        if mk.len() < need {
            mk.resize(need, 0);
        }
        let (mut a0, mut a9, mut b0, mut b9) = (na, 0, nb, 0);
        let mut n = 0;
        while n < list.len() {
            let i = list[n];
            let (a, b) = (i % na, i / na);
            mk[i as usize] = list[n + 1];
            a0 = a0.min(a);
            a9 = a9.max(a);
            b0 = b0.min(b);
            b9 = b9.max(b);
            n += 2;
        }
        for b in b0..=b9 {
            for a in a0..=a9 {
                let k = mk[(b * na + a) as usize];
                if k == 0 {
                    continue;
                }
                let mut a1 = a + 1;
                while a1 <= a9 && mk[(b * na + a1) as usize] == k {
                    a1 += 1;
                }
                let mut b1 = b + 1;
                'row: while b1 <= b9 {
                    for aa in a..a1 {
                        if mk[(b1 * na + aa) as usize] != k {
                            break 'row;
                        }
                    }
                    b1 += 1;
                }
                for bb in b..b1 {
                    mk[(bb * na + a) as usize..(bb * na + a1) as usize].fill(0);
                }
                // corners go +a then +b: counter-clockwise from the + side, so a - face takes them the other way
                for qn in 0..4usize {
                    let j = if plus { qn } else { (4 - qn) & 3 };
                    pt[ax] = layer;
                    pt[pa] = if j == 1 || j == 2 { a1 } else { a };
                    pt[pb] = if j >= 2 { b1 } else { b };
                    place(&mut quad, qn, pt[0], pt[1], pt[2]);
                }
                let [cr, cg, cb] = decode(k, steps);
                out.quad(&quad, cr, cg, cb, alpha);
            }
        }
    }
}

// ── debris ──

/// One flying box piece.
#[derive(Clone, Debug)]
pub struct DebrisBit {
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub vx: f64,
    pub vy: f64,
    pub vz: f64,
    pub ay: f64,
    pub ax: f64,
    pub az: f64,
    pub wy: f64,
    pub wx: f64,
    pub wz: f64,
    pub hx: f64,
    pub hy: f64,
    pub hz: f64,
    pub r: f64,
    pub g: f64,
    pub b: f64,
    pub a: f64,
    pub age: f64,
    pub life: f64,
    pub still: bool,
}

const FACE_Q: [[usize; 4]; 6] = [[1, 3, 7, 5], [0, 4, 6, 2], [2, 6, 7, 3], [0, 1, 5, 4], [4, 5, 7, 6], [0, 2, 3, 1]];

/// Flying, bouncing, fading box pieces. Give it a ground-height function. Call `step(dt)` then `mesh()`.
pub struct Debris {
    pub bits: Vec<DebrisBit>,
    pub out: Out,
    pub ground: Box<dyn Fn(f64, f64) -> f64 + Send + Sync>,
    pub max: usize,
    pub gravity: f64,
    pub rng: Rng,
}

impl Debris {
    pub fn new(ground: Box<dyn Fn(f64, f64) -> f64 + Send + Sync>, max: usize, gravity: f64) -> Self {
        Debris { bits: Vec::new(), out: Out::new(), ground, max, gravity, rng: Rng::new(0x5eed) }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn throw_box(
        &mut self,
        x: f64,
        y: f64,
        z: f64,
        from_x: f64,
        from_z: f64,
        hx: f64,
        hy: f64,
        hz: f64,
        rgba: [f64; 4],
        speed: f64,
        life: Option<f64>,
    ) {
        let life = life.unwrap_or_else(|| self.rng.range(3.2, 5.2));
        if self.bits.len() >= self.max {
            self.bits.drain(0..40.min(self.bits.len()));
        }
        let (mut dx, mut dz) = (x - from_x, z - from_z);
        let mut d = dx.hypot(dz);
        if d == 0.0 {
            d = 1.0;
        }
        dx /= d;
        dz /= d;
        let out = self.rng.range(0.6, 2.4) * speed;
        let long = 1.0f64.max(hx.max(hy).max(hz) / 1e-4f64.max(hx.min(hy).min(hz)) / 2.0);
        let r = &mut self.rng;
        let vx = dx * out + r.range(-0.8, 0.8) * speed;
        let vz = dz * out + r.range(-0.8, 0.8) * speed;
        let vy = r.range(1.4, 4.2) * speed;
        let (ay, ax, az) = (r.range(0.0, 6.3), r.range(0.0, 6.3), r.range(0.0, 6.3));
        let (wy, wx, wz) = (r.range(-9.0, 9.0) / long, r.range(-9.0, 9.0) / long, r.range(-9.0, 9.0));
        self.bits.push(DebrisBit {
            x,
            y,
            z,
            hx,
            hy,
            hz,
            r: rgba[0],
            g: rgba[1],
            b: rgba[2],
            a: rgba[3],
            vx,
            vz,
            vy,
            ay,
            ax,
            az,
            wy,
            wx,
            wz,
            age: 0.0,
            life,
            still: false,
        });
    }

    /// Throw removed boxes (from carve/blow) as debris; big boxes become a few chunks; `want` caps the count.
    pub fn throw_boxes(&mut self, m: &Model, removed: &[VBox], at: &Placement, want: f64, speed: f64, steps: i32) {
        let sc = at.scale;
        struct P {
            x: f64,
            y: f64,
            z: f64,
            hx: f64,
            hy: f64,
            hz: f64,
            c: i32,
        }
        let mut pieces = Vec::new();
        for b in removed {
            let (dx, dy, dz) = ((b.x1 - b.x0) as f64, (b.y1 - b.y0) as f64, (b.z1 - b.z0) as f64);
            let cl = |n: f64| 3.0f64.min(1.0f64.max(js_round(n / 5.0))) as i32;
            let (px, py, pz) = (cl(dx), cl(dy), cl(dz));
            for i in 0..px {
                for j in 0..py {
                    for k in 0..pz {
                        let x0 = b.x0 as f64 + (dx * i as f64 / px as f64).floor();
                        let x1 = b.x0 as f64 + (dx * (i + 1) as f64 / px as f64).floor();
                        let y0 = b.y0 as f64 + (dy * j as f64 / py as f64).floor();
                        let y1 = b.y0 as f64 + (dy * (j + 1) as f64 / py as f64).floor();
                        let z0 = b.z0 as f64 + (dz * k as f64 / pz as f64).floor();
                        let z1 = b.z0 as f64 + (dz * (k + 1) as f64 / pz as f64).floor();
                        pieces.push(P {
                            x: (x0 + x1) / 2.0,
                            y: (y0 + y1) / 2.0,
                            z: (z0 + z1) / 2.0,
                            hx: (x1 - x0) / 2.0,
                            hy: (y1 - y0) / 2.0,
                            hz: (z1 - z0) / 2.0,
                            c: b.c,
                        });
                    }
                }
            }
        }
        if pieces.is_empty() {
            return;
        }
        let keep = 1.0f64.min(want / pieces.len() as f64);
        let grow = 1.8f64.min((1.0 / keep).cbrt());
        let (c, sn, u) = (at.yaw.cos(), at.yaw.sin(), m.u);
        for p in pieces {
            if self.rng.next() > keep {
                continue;
            }
            let lx = m.ox + p.x * u;
            let lz = m.oz + p.z * u;
            let col = decode(p.c, steps);
            let j = self.rng.range(0.94, 1.06);
            let spd = speed * self.rng.range(0.7, 1.3);
            self.throw_box(
                at.x + (lx * c + lz * sn) * sc,
                at.y + (m.oy + p.y * u) * sc,
                at.z + (-lx * sn + lz * c) * sc,
                at.x,
                at.z,
                p.hx * u * sc * grow,
                p.hy * u * sc * grow,
                p.hz * u * sc * grow,
                [col[0] * j, col[1] * j, col[2] * j, 1.0],
                spd,
                None,
            );
        }
    }

    pub fn step(&mut self, dt: f64, water_y: f64) {
        if dt <= 0.0 {
            return;
        }
        let gravity = self.gravity;
        let ground = &self.ground;
        self.bits.retain_mut(|b| {
            b.age += dt;
            if b.age >= b.life {
                return false;
            }
            if !b.still {
                b.vy -= gravity * dt;
                b.x += b.vx * dt;
                b.y += b.vy * dt;
                b.z += b.vz * dt;
                b.ay += b.wy * dt;
                b.ax += b.wx * dt;
                b.az += b.wz * dt;
                let mut g = ground(b.x, b.z);
                let wet = g < water_y;
                if wet {
                    g = water_y - 0.04;
                }
                let low = g + b.hx.max(b.hy).max(b.hz) * 0.8;
                if b.y < low {
                    b.y = low;
                    if wet {
                        b.vx *= 0.2;
                        b.vz *= 0.2;
                        b.vy = -0.4;
                        b.life = b.life.min(b.age + 0.5);
                    } else if b.vy.abs() < 1.2 {
                        b.still = true;
                        b.vx = 0.0;
                        b.vy = 0.0;
                        b.vz = 0.0;
                        b.wy = 0.0;
                        b.wx = 0.0;
                        b.wz = 0.0;
                    } else {
                        b.vy = -b.vy * 0.4;
                        b.vx *= 0.65;
                        b.vz *= 0.65;
                        b.wy *= 0.6;
                        b.wx *= 0.6;
                        b.wz *= 0.6;
                    }
                }
            }
            true
        });
    }

    /// All pieces as one triangle list (7 floats a vertex), shrinking away over their last 0.8 s.
    pub fn mesh(&mut self) -> &Out {
        self.out.clear();
        let mut q = [0.0f64; 12];
        let mut cr = [0.0f64; 24];
        for b in &self.bits {
            let left = b.life - b.age;
            let k = if left < 0.8 { (left / 0.8).max(0.0) } else { 1.0 };
            if k <= 0.02 {
                continue;
            }
            let (cy, sy, cx, sx, cz, sz) = (b.ay.cos(), b.ay.sin(), b.ax.cos(), b.ax.sin(), b.az.cos(), b.az.sin());
            for i in 0..8 {
                let mut px = if i & 1 != 0 { 1.0 } else { -1.0 } * b.hx * k;
                let mut py = if i & 2 != 0 { 1.0 } else { -1.0 } * b.hy * k;
                let mut pz = if i & 4 != 0 { 1.0 } else { -1.0 } * b.hz * k;
                let mut t = px * cz - py * sz;
                py = px * sz + py * cz;
                px = t;
                t = py * cx - pz * sx;
                pz = py * sx + pz * cx;
                py = t;
                t = px * cy + pz * sy;
                pz = -px * sy + pz * cy;
                px = t;
                cr[i * 3] = b.x + px;
                cr[i * 3 + 1] = b.y + py;
                cr[i * 3 + 2] = b.z + pz;
            }
            for f in FACE_Q {
                for j in 0..4 {
                    q[j * 3] = cr[f[j] * 3];
                    q[j * 3 + 1] = cr[f[j] * 3 + 1];
                    q[j * 3 + 2] = cr[f[j] * 3 + 2];
                }
                self.out.quad(&q, b.r, b.g, b.b, b.a);
            }
        }
        &self.out
    }
}
