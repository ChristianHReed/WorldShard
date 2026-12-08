//! Smooth look, voxel logic: a Rust port of the voxel engine's `shellcore.ts` (v0.1.0).
//!
//! A whole thing draws as its own smooth triangles. Underneath, it is also a set of pieces: the surface cut by a
//! grid of big cubes, each cube keeping the real (clipped) surface inside it, so a slope stays one clean slope.
//! A blow splits the big pieces near it into halves (eight cubes), again and again down to the smallest size,
//! and knocks off the smallest pieces inside it. Pieces near a blow end up medium, far ones stay big. The cut is
//! closed with flat coloured caps where the thing's stuff meets a knocked-off cube, and whatever is no longer
//! joined to the ground falls. Knocked-off pieces fly as rigid triangle chunks, and a chunk that lands hard
//! splits in two along its long side.
//!
//! One addition to the original: a shell's vertices may carry `extra` floats after x, y, z, r, g, b, a (the
//! game passes texture coordinates u, v). Cutting carries them along like the colour, so a broken textured
//! model keeps its texture. Caps (the flat faces that close a cut) get -1 in every extra float, meaning "no
//! texture, use the colour". With no extras everything is exactly the engine's 7-float format.

use super::core::Placement;
use super::{js_hypot2, js_hypot3, js_round, OrderedMap, OrderedSet, Rng};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, OnceLock};

/// floats per vertex in the engine's own format (x, y, z, r, g, b, a)
pub const V: usize = 7;

/// where a thing stands: yaw about y, then scale
pub type Place = Placement;

// ── cutting surfaces ──

/// Keep the part of a polygon on one side of a plane (axis, value); `keep_low` keeps what is at or below it.
/// Every float of a vertex (colour, texture coordinates) is carried along the cut.
pub fn clip_poly(poly: &[Vec<f64>], axis: usize, at: f64, keep_low: bool) -> Vec<Vec<f64>> {
    let n = poly.len();
    let mut out = Vec::with_capacity(n + 2);
    for i in 0..n {
        let a = &poly[i];
        let b = &poly[(i + 1) % n];
        let da = if keep_low { at - a[axis] } else { a[axis] - at };
        let db = if keep_low { at - b[axis] } else { b[axis] - at };
        if da >= 0.0 {
            out.push(a.clone());
        }
        if (da >= 0.0) != (db >= 0.0) {
            let t = da / (da - db);
            let mut m: Vec<f64> = a.iter().zip(b.iter()).map(|(x, y)| x + (y - x) * t).collect();
            m[axis] = at;
            out.push(m);
        }
    }
    out
}

/// add a polygon to a triangle list as a fan (dropping slivers)
fn fan(poly: &[Vec<f64>], into: &mut Vec<f64>) {
    for i in 1..poly.len().saturating_sub(1) {
        let (a, b, c) = (&poly[0], &poly[i], &poly[i + 1]);
        let (ux, uy, uz) = (b[0] - a[0], b[1] - a[1], b[2] - a[2]);
        let (vx, vy, vz) = (c[0] - a[0], c[1] - a[1], c[2] - a[2]);
        let (cx, cy, cz) = (uy * vz - uz * vy, uz * vx - ux * vz, ux * vy - uy * vx);
        if cx * cx + cy * cy + cz * cz < 1e-12 {
            continue;
        }
        for p in [a, b, c] {
            into.extend_from_slice(p);
        }
    }
}

/// one vertex of a triangle list, as its own vector
fn vtx(tris: &[f64], o: usize, st: usize) -> Vec<f64> {
    tris[o..o + st].to_vec()
}

/// The part of every triangle (stride `st`) inside a box.
#[allow(clippy::too_many_arguments)]
pub fn clip_to_box(tris: &[f64], st: usize, x0: f64, y0: f64, z0: f64, x1: f64, y1: f64, z1: f64) -> Vec<f64> {
    let mut out = Vec::new();
    let lim = [[x0, x1], [y0, y1], [z0, z1]];
    let mut t = 0;
    while t + st * 3 <= tris.len() {
        let (mut ok, mut within) = (true, true);
        let mut ax = 0;
        while ax < 3 && ok {
            let (p, q, r) = (tris[t + ax], tris[t + st + ax], tris[t + st * 2 + ax]);
            let lo = p.min(q).min(r);
            let hi = p.max(q).max(r);
            if hi < lim[ax][0] || lo > lim[ax][1] {
                ok = false;
            } else if lo < lim[ax][0] || hi > lim[ax][1] {
                within = false;
            }
            ax += 1;
        }
        if !ok {
            t += st * 3;
            continue;
        }
        if within {
            // wholly inside: nothing to clip
            out.extend_from_slice(&tris[t..t + st * 3]);
            t += st * 3;
            continue;
        }
        let mut poly = vec![vtx(tris, t, st), vtx(tris, t + st, st), vtx(tris, t + st * 2, st)];
        let mut ax = 0;
        while ax < 3 && poly.len() >= 3 {
            poly = clip_poly(&poly, ax, lim[ax][0], false);
            if poly.len() >= 3 {
                poly = clip_poly(&poly, ax, lim[ax][1], true);
            }
            ax += 1;
        }
        if poly.len() >= 3 {
            fan(&poly, &mut out);
        }
        t += st * 3;
    }
    out
}

/// the part of every triangle on one side of a plane
fn clip_to_half(tris: &[f64], st: usize, axis: usize, at: f64, keep_low: bool) -> Vec<f64> {
    let mut out = Vec::new();
    let mut t = 0;
    while t + st * 3 <= tris.len() {
        let poly = clip_poly(&[vtx(tris, t, st), vtx(tris, t + st, st), vtx(tris, t + st * 2, st)], axis, at, keep_low);
        if poly.len() >= 3 {
            fan(&poly, &mut out);
        }
        t += st * 3;
    }
    out
}

// ── pieces ──

/// A piece of a thing: the surface inside one cube of the grid (corner x, y, z and size s).
#[derive(Debug)]
pub struct Piece {
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub s: f64,
    /// its triangles, in the shell's stride
    pub t: Vec<f64>,
    /// (cached) the triangles to draw, and only the ones seen while whole (for things with hidden parts)
    f: OnceLock<Vec<f32>>,
    fl: OnceLock<Vec<f32>>,
}

impl Piece {
    pub fn new(x: f64, y: f64, z: f64, s: f64, t: Vec<f64>) -> Self {
        Piece { x, y, z, s, t, f: OnceLock::new(), fl: OnceLock::new() }
    }
}

/// The eight half-size cubes of a piece (only the ones with surface in them).
pub fn split(p: &Piece, st: usize) -> Vec<Arc<Piece>> {
    let h = p.s / 2.0;
    let mut out = Vec::new();
    for i in 0..2 {
        for j in 0..2 {
            for k in 0..2 {
                let (x, y, z) = (p.x + i as f64 * h, p.y + j as f64 * h, p.z + k as f64 * h);
                let t = clip_to_box(&p.t, st, x, y, z, x + h, y + h, z + h);
                if !t.is_empty() {
                    out.push(Arc::new(Piece::new(x, y, z, h, t)));
                }
            }
        }
    }
    out
}

/// A smallest-cube cell as one number (cells -512..511 each way).
pub fn cell_key(i: i64, j: i64, k: i64) -> i64 {
    ((i + 512) * 1024 + (j + 512)) * 1024 + (k + 512)
}

fn un_key(key: i64) -> [i64; 3] {
    [key.div_euclid(1_048_576) - 512, key.div_euclid(1024).rem_euclid(1024) - 512, key.rem_euclid(1024) - 512]
}

fn floor_i(v: f64) -> i64 {
    v.floor() as i64
}

/// One solid piece of a built thing (a stud, a sheet of drywall, an axle, a tyre), in the thing's own space: a
/// middle `c`, three unit axes, half sizes `h` along them, and a shape `k`: 0 box, 1 cylinder (round across a
/// and b, long along n), 2 ellipsoid. `rgb` is its colour (0..1). Pieces later in a list win where they overlap.
#[derive(Clone, Debug)]
pub struct Stuff {
    pub c: [f64; 3],
    pub a: [f64; 3],
    pub b: [f64; 3],
    pub n: [f64; 3],
    pub h: [f64; 3],
    pub k: u8,
    pub rgb: [f64; 3],
}

/// Which tiny cubes (a third of the smallest piece, or all of it for big things) are inside the thing, and what
/// colour its stuff is there.
pub struct Sol {
    /// tiny cubes across one smallest piece (3, or fewer for big things, to keep the grid small)
    pub sub: i64,
    pub g: f64,
    pub ox: f64,
    pub oy: f64,
    pub oz: f64,
    pub nx: i64,
    pub ny: i64,
    pub nz: i64,
    /// the same at the size of the smallest pieces, and the lowest layer (the ground)
    pub cs: Vec<u8>,
    pub cnx: i64,
    pub cny: i64,
    pub cnz: i64,
    pub cx0: i64,
    pub cy0: i64,
    pub cz0: i64,
    pub minj: i64,
    kind: SolKind,
}

enum SolKind {
    /// from a flood of the open air round the skin; colours by palette index (2 bytes a tiny cube)
    Grid { solid: Vec<u8>, col: Vec<u8>, pal: Vec<i32> },
    /// everything under a surface (ground), worked out on demand
    Field(Field),
    /// from the solid pieces a built thing is made of, looked up on demand
    Built { bucket: HashMap<i64, Vec<usize>>, vol: Vec<Stuff>, pad: Vec<[f64; 3]>, cols: Vec<i32>, sm: f64 },
}

impl Sol {
    /// The stuff in tiny cube (i, j, k): 0 none, else 0x1000000 + its colour as 0xRRGGBB.
    pub fn at(&self, i: i64, j: i64, k: i64) -> i32 {
        match &self.kind {
            SolKind::Grid { solid, col, pal } => {
                if i < 0 || j < 0 || k < 0 || i >= self.nx || j >= self.ny || k >= self.nz {
                    return 0;
                }
                let q = ((j * self.nz + k) * self.nx + i) as usize;
                let c = col[q] as usize;
                if solid[q] != 0 {
                    0x0100_0000 | (pal[c * 3] << 16) | (pal[c * 3 + 1] << 8) | pal[c * 3 + 2]
                } else {
                    0
                }
            }
            SolKind::Field(f) => {
                let g = self.g;
                let (x, y, z) = (self.ox + (i as f64 + 0.5) * g, self.oy + (j as f64 + 0.5) * g, self.oz + (k as f64 + 0.5) * g);
                if x < 0.0 || z < 0.0 || x > f.side || z > f.side || y < 0.0 {
                    return 0;
                }
                let h = f.height(x, z);
                if y > h {
                    return 0;
                }
                let c = if h - y <= g { f.colour(x, z) } else { f.soil };
                0x0100_0000
                    | ((js_round(c[0] * 255.0) as i32) << 16)
                    | ((js_round(c[1] * 255.0) as i32) << 8)
                    | js_round(c[2] * 255.0) as i32
            }
            SolKind::Built { bucket, vol, pad, cols, sm } => {
                let g = self.g;
                let (x, y, z) = (self.ox + (i as f64 + 0.5) * g, self.oy + (j as f64 + 0.5) * g, self.oz + (k as f64 + 0.5) * g);
                let Some(b) = bucket.get(&cell_key(floor_i(x / sm), floor_i(y / sm), floor_i(z / sm))) else {
                    return 0;
                };
                for &n in b.iter().rev() {
                    let (p, h) = (&vol[n], &pad[n]);
                    let (dx, dy, dz) = (x - p.c[0], y - p.c[1], z - p.c[2]);
                    let s = (dx * p.a[0] + dy * p.a[1] + dz * p.a[2]) / h[0];
                    let t = (dx * p.b[0] + dy * p.b[1] + dz * p.b[2]) / h[1];
                    let w = (dx * p.n[0] + dy * p.n[1] + dz * p.n[2]) / h[2];
                    let inside = match p.k {
                        0 => s.abs() <= 1.0 && t.abs() <= 1.0 && w.abs() <= 1.0,
                        1 => s * s + t * t <= 1.0 && w.abs() <= 1.0,
                        _ => s * s + t * t + w * w <= 1.0,
                    };
                    if inside {
                        return cols[n];
                    }
                }
                0
            }
        }
    }
}

/// (An addition to the engine) a thing whose inside is everything under a surface over a square: a patch of
/// ground. The surface is two triangles over the square (corners (0, 0), (side, 0), (0, side), (side, side),
/// split (a, c, b) and (b, c, d) as the terrain is drawn); its top layer (a tiny cube deep) has the surface's
/// colour, and below it is `soil`. Its inside is worked out on demand, so it costs no grid.
#[derive(Clone, Debug)]
pub struct Field {
    /// the surface's heights at the four corners, in the thing's own space
    pub h: [f64; 4],
    pub side: f64,
    /// the surface's colours at the corners (0..1)
    pub top: [[f64; 3]; 4],
    pub soil: [f64; 3],
}

fn tri_interp(a: f64, b: f64, c: f64, d: f64, u: f64, w: f64) -> f64 {
    if u + w <= 1.0 {
        a + u * (b - a) + w * (c - a)
    } else {
        d + (1.0 - u) * (c - d) + (1.0 - w) * (b - d)
    }
}

impl Field {
    /// The surface's height at (x, z), own space.
    pub fn height(&self, x: f64, z: f64) -> f64 {
        let (u, w) = (x / self.side, z / self.side);
        tri_interp(self.h[0], self.h[1], self.h[2], self.h[3], u, w)
    }
    fn colour(&self, x: f64, z: f64) -> [f64; 3] {
        let (u, w) = (x / self.side, z / self.side);
        let t = &self.top;
        [0, 1, 2].map(|c| tri_interp(t[0][c], t[1][c], t[2][c], t[3][c], u, w).clamp(0.0, 1.0))
    }
}

/// Everything a kind of thing needs: its surface, the big pieces it starts as, and the smallest piece it breaks
/// to. `look` is what is drawn while it is whole: the surface without the parts nobody can see, like the studs
/// inside a wall (those triangles carry alpha 0 in `base`; once it breaks they are drawn only near a hole).
/// `vol`, when given, is what the thing is made of: then hollows (rooms, wall cavities, a cab) stay empty,
/// instead of every closed space counting as solid.
pub struct Shell {
    pub base: Vec<f64>,
    pub look: Vec<f64>,
    pub pieces: Vec<Arc<Piece>>,
    pub smin: f64,
    pub lo: [f64; 3],
    pub hi: [f64; 3],
    pub vol: Option<Vec<Stuff>>,
    pub hidden: bool,
    /// floats a vertex: 7 + extra
    pub stride: usize,
    /// (an addition to the engine) the colour of the thing's inside (0..1), in place of its skin's colour a
    /// little darker: the ground is soil under the grass. Set it before the shell is first hurt or prepared.
    pub inside: Option<[f64; 3]>,
    /// (an addition to the engine) its inside is everything under a surface (see [`Field`]): set it before the
    /// shell is first hurt or prepared.
    pub field: Option<Field>,
    sol: OnceLock<Sol>,
}

/// A shell from a triangle list in voxelize's format: x, y, z, r, g, b (and `extra` more floats a vertex, such
/// as texture coordinates), in the thing's own space. `smin` is the smallest piece; the first cut is a grid of
/// cubes 8x that (three halvings above it). `hid` flags triangles nobody sees while the thing is whole.
pub fn shell_of(tris: &[f64], extra: usize, smin: f64, vol: Option<Vec<Stuff>>, hid: Option<&[u8]>) -> Shell {
    let is = 6 + extra;
    let st = V + extra;
    let mut base = Vec::with_capacity(tris.len() / is * st);
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    let mut i = 0;
    while i + is <= tris.len() {
        base.extend_from_slice(&tris[i..i + 6]);
        let hidden = hid.map_or(false, |h| h.get(i / (is * 3)).copied().unwrap_or(0) != 0);
        base.push(if hidden { 0.0 } else { 1.0 });
        base.extend_from_slice(&tris[i + 6..i + is]);
        for a in 0..3 {
            lo[a] = lo[a].min(tris[i + a]);
            hi[a] = hi[a].max(tris[i + a]);
        }
        i += is;
    }
    let look = if hid.is_some() {
        let mut l = Vec::new();
        let mut t = 0;
        while t + st * 3 <= base.len() {
            if base[t + 6] != 0.0 {
                l.extend_from_slice(&base[t..t + st * 3]);
            }
            t += st * 3;
        }
        l
    } else {
        base.clone()
    };
    let s0 = smin * 8.0;
    let mut part: OrderedMap<i64, Vec<f64>> = OrderedMap::new();
    let mut t = 0;
    while t + st * 3 <= base.len() {
        let mut l = [f64::INFINITY; 3];
        let mut h = [f64::NEG_INFINITY; 3];
        for k in 0..3 {
            for a in 0..3 {
                l[a] = l[a].min(base[t + st * k + a]);
                h[a] = h[a].max(base[t + st * k + a]);
            }
        }
        let i0 = l.map(|q| floor_i(q / s0));
        let i1 = h.map(|q| floor_i(q / s0));
        let tri = &base[t..t + st * 3];
        let one = i0 == i1;
        for i in i0[0]..=i1[0] {
            for j in i0[1]..=i1[1] {
                for k in i0[2]..=i1[2] {
                    let into = part.get_or_insert_with(cell_key(i, j, k), Vec::new);
                    if one {
                        // (a triangle wholly in one cube goes in as it is)
                        into.extend_from_slice(tri);
                    } else {
                        let (x, y, z) = (i as f64 * s0, j as f64 * s0, k as f64 * s0);
                        into.extend(clip_to_box(tri, st, x, y, z, x + s0, y + s0, z + s0));
                    }
                }
            }
        }
        t += st * 3;
    }
    let mut pieces = Vec::new();
    for (&key, t) in part.iter() {
        if !t.is_empty() {
            let [i, j, k] = un_key(key);
            pieces.push(Arc::new(Piece::new(i as f64 * s0, j as f64 * s0, k as f64 * s0, s0, t.clone())));
        }
    }
    Shell { base, look, pieces, smin, lo, hi, vol, hidden: hid.is_some(), stride: st, inside: None, field: None, sol: OnceLock::new() }
}

/// Work out a shell's inside now (else it is done on its first hit, which then takes a while).
pub fn prepare(shell: &Shell) {
    solid_of(shell);
}

/// a palette of up to 255 colours (index 0 is "none"), as the JS engine keeps it
struct Pal {
    pal: Vec<i32>,
    ix: HashMap<i32, u8>,
}

impl Pal {
    fn colour(&mut self, r: i32, g: i32, b: i32) -> u8 {
        let key = (r << 16) | (g << 8) | b;
        if let Some(&n) = self.ix.get(&key) {
            return n;
        }
        let n = if self.pal.len() / 3 < 256 { self.pal.len() / 3 } else { 0 };
        if n != 0 {
            self.pal.extend_from_slice(&[r, g, b]);
            self.ix.insert(key, n as u8);
            return n as u8;
        }
        // (an addition to the engine: where the JS gives 0, black, once 255 colours are in use, this takes the
        // nearest colour it has; textured models can have hundreds)
        let mut best = (i32::MAX, 0usize);
        for (i, c) in self.pal.chunks_exact(3).enumerate().skip(1) {
            let d = (c[0] - r).pow(2) + (c[1] - g).pow(2) + (c[2] - b).pow(2);
            if d < best.0 {
                best = (d, i);
            }
        }
        best.1 as u8
    }
}

/// The inside of a shell, found by flooding the open air around its skin (made once, when it is first hurt).
pub fn solid_of(shell: &Shell) -> &Sol {
    shell.sol.get_or_init(|| match (&shell.field, &shell.vol) {
        (Some(f), _) => field_of(shell, f),
        (None, Some(vol)) => built_of(shell, vol),
        (None, None) => flooded_of(shell),
    })
}

/// The inside of a patch of ground (see [`Field`]): looked up on demand, like a built thing's; only the grid of
/// smallest cubes (for what holds what up) is made.
fn field_of(shell: &Shell, f: &Field) -> Sol {
    let (sm, lo, hi) = (shell.smin, shell.lo, shell.hi);
    let sub: i64 = 3;
    let g = sm / sub as f64;
    let ox = (lo[0] / sm).floor() * sm - sm;
    let oy = (lo[1] / sm).floor() * sm - sm;
    let oz = (lo[2] / sm).floor() * sm - sm;
    let cnx = ((hi[0] - ox) / sm).ceil() as i64 + 2;
    let cny = ((hi[1] - oy) / sm).ceil() as i64 + 2;
    let cnz = ((hi[2] - oz) / sm).ceil() as i64 + 2;
    let mut sol = Sol {
        sub,
        g,
        ox,
        oy,
        oz,
        nx: cnx * sub,
        ny: cny * sub,
        nz: cnz * sub,
        cs: Vec::new(),
        cnx,
        cny,
        cnz,
        cx0: js_round(ox / sm) as i64,
        cy0: js_round(oy / sm) as i64,
        cz0: js_round(oz / sm) as i64,
        minj: cny,
        kind: SolKind::Field(f.clone()),
    };
    let mut cs = vec![0u8; (cnx * cny * cnz) as usize];
    let mut minj = cny;
    for j in 0..cny {
        for k in 0..cnz {
            for i in 0..cnx {
                let mut any = false;
                'find: for a in 0..sub {
                    for b in 0..sub {
                        for c in 0..sub {
                            if sol.at(i * sub + a, j * sub + b, k * sub + c) != 0 {
                                any = true;
                                break 'find;
                            }
                        }
                    }
                }
                if any {
                    cs[((j * cnz + k) * cnx + i) as usize] = 1;
                    minj = minj.min(j);
                }
            }
        }
    }
    sol.cs = cs;
    sol.minj = minj;
    sol
}

fn flooded_of(shell: &Shell) -> Sol {
    let (b, sm, lo, hi, st) = (&shell.base, shell.smin, shell.lo, shell.hi, shell.stride);
    // up to three tiny cubes across a smallest piece, so cut faces follow thin trunks and stalks closely; bigger
    // things use two or one, to keep the grid under 2.5M cubes (5 MB)
    let vol = ((hi[0] - lo[0] + 2.0 * sm) * (hi[1] - lo[1] + 2.0 * sm) * (hi[2] - lo[2] + 2.0 * sm)) / sm.powi(3);
    let sub: i64 = if vol * 27.0 <= 2.5e6 {
        3
    } else if vol * 8.0 <= 2.5e6 {
        2
    } else {
        1
    };
    let g = sm / sub as f64;
    let ox = (lo[0] / sm).floor() * sm - sm;
    let oy = (lo[1] / sm).floor() * sm - sm;
    let oz = (lo[2] / sm).floor() * sm - sm;
    let nx = ((hi[0] - ox) / g).ceil() as i64 + 3;
    let ny = ((hi[1] - oy) / g).ceil() as i64 + 3;
    let nz = ((hi[2] - oz) / g).ceil() as i64 + 3;
    let total = (nx * ny * nz) as usize;
    let mut skin = vec![0u8; total];
    let mut col = vec![0u8; total];
    let mut pal = Pal { pal: vec![0, 0, 0], ix: HashMap::new() };
    let mut t = 0;
    while t + st * 3 <= b.len() {
        let d = |p: usize, q: usize| js_hypot3(b[t + p] - b[t + q], b[t + p + 1] - b[t + q + 1], b[t + p + 2] - b[t + q + 2]);
        let longest = d(st, 0).max(d(st * 2, st)).max(d(0, st * 2));
        let n = 1.0f64.max(120.0f64.min((longest / (g * 0.4)).ceil())) as usize;
        let key_col = (js_round(b[t + 3] * 255.0) as i32, js_round(b[t + 4] * 255.0) as i32, js_round(b[t + 5] * 255.0) as i32);
        for i in 0..=n {
            for j in 0..=(n - i) {
                let (p, q) = (i as f64 / n as f64, j as f64 / n as f64);
                let at = |a: usize| b[t + a] + (b[t + st + a] - b[t + a]) * p + (b[t + st * 2 + a] - b[t + a]) * q;
                let (x, y, z) = (at(0), at(1), at(2));
                let ii = ((x - ox) / g).floor();
                let jj = ((y - oy) / g).floor();
                let kk = ((z - oz) / g).floor();
                if ii < 0.0 || jj < 0.0 || kk < 0.0 || ii >= nx as f64 || jj >= ny as f64 || kk >= nz as f64 {
                    continue;
                }
                let qq = ((jj as i64 * nz + kk as i64) * nx + ii as i64) as usize;
                if skin[qq] != 0 {
                    continue;
                }
                skin[qq] = 1;
                col[qq] = pal.colour(key_col.0, key_col.1, key_col.2);
            }
        }
        t += st * 3;
    }
    // what the open air reaches is outside; the skin and the hollow it closes in are the stuff of the thing
    let mut air = vec![0u8; total];
    let mut stack: Vec<usize> = Vec::with_capacity(1 << 12);
    let idx = |x: i64, y: i64, z: i64| ((y * nz + z) * nx + x) as usize;
    let push = |air: &mut Vec<u8>, stack: &mut Vec<usize>, q: usize| {
        if skin[q] != 0 || air[q] != 0 {
            return;
        }
        air[q] = 1;
        stack.push(q);
    };
    for y in 0..ny {
        for z in 0..nz {
            push(&mut air, &mut stack, idx(0, y, z));
            push(&mut air, &mut stack, idx(nx - 1, y, z));
        }
    }
    for y in 0..ny {
        for x in 0..nx {
            push(&mut air, &mut stack, idx(x, y, 0));
            push(&mut air, &mut stack, idx(x, y, nz - 1));
        }
    }
    for z in 0..nz {
        for x in 0..nx {
            push(&mut air, &mut stack, idx(x, 0, z));
            push(&mut air, &mut stack, idx(x, ny - 1, z));
        }
    }
    while let Some(q) = stack.pop() {
        let q = q as i64;
        let (x, z, y) = (q % nx, (q / nx) % nz, q / (nx * nz));
        if x > 0 {
            push(&mut air, &mut stack, idx(x - 1, y, z));
        }
        if x < nx - 1 {
            push(&mut air, &mut stack, idx(x + 1, y, z));
        }
        if z > 0 {
            push(&mut air, &mut stack, idx(x, y, z - 1));
        }
        if z < nz - 1 {
            push(&mut air, &mut stack, idx(x, y, z + 1));
        }
        if y > 0 {
            push(&mut air, &mut stack, idx(x, y - 1, z));
        }
        if y < ny - 1 {
            push(&mut air, &mut stack, idx(x, y + 1, z));
        }
    }
    let mut solid = vec![0u8; total];
    let mut darker: HashMap<u8, u8> = HashMap::new();
    let inside = shell
        .inside
        .map(|c| pal.colour(js_round(c[0] * 255.0) as i32, js_round(c[1] * 255.0) as i32, js_round(c[2] * 255.0) as i32));
    for k in 0..nz {
        for i in 0..nx {
            for j in 0..ny {
                let q = idx(i, j, k);
                if air[q] != 0 {
                    continue;
                }
                solid[q] = 1;
                if skin[q] != 0 {
                    continue;
                }
                if let Some(c) = inside {
                    col[q] = c;
                    continue;
                }
                // inside: the colour of the nearest skin above it (else below), a little darker
                let mut src: Option<usize> = None;
                let mut y = j + 1;
                while y < ny && src.is_none() {
                    if skin[idx(i, y, k)] != 0 {
                        src = Some(idx(i, y, k));
                    }
                    y += 1;
                }
                let mut y = j - 1;
                while y >= 0 && src.is_none() {
                    if skin[idx(i, y, k)] != 0 {
                        src = Some(idx(i, y, k));
                    }
                    y -= 1;
                }
                let Some(src) = src else { continue };
                let c = col[src];
                let d = match darker.get(&c) {
                    Some(&d) => d,
                    None => {
                        let ci = c as usize;
                        let (r, gg, bb) = (pal.pal[ci * 3], pal.pal[ci * 3 + 1], pal.pal[ci * 3 + 2]);
                        let d = pal.colour(
                            js_round(r as f64 * 0.78) as i32,
                            js_round(gg as f64 * 0.78) as i32,
                            js_round(bb as f64 * 0.78) as i32,
                        );
                        darker.insert(c, d);
                        d
                    }
                };
                col[q] = d;
            }
        }
    }
    let cnx = (nx as f64 / sub as f64).ceil() as i64;
    let cny = (ny as f64 / sub as f64).ceil() as i64;
    let cnz = (nz as f64 / sub as f64).ceil() as i64;
    let mut cs = vec![0u8; (cnx * cny * cnz) as usize];
    let mut minj = cny;
    for k in 0..nz {
        for i in 0..nx {
            for j in 0..ny {
                if solid[idx(i, j, k)] != 0 {
                    let cj = j / sub;
                    cs[((cj * cnz + k / sub) * cnx + i / sub) as usize] = 1;
                    minj = minj.min(cj);
                }
            }
        }
    }
    Sol {
        sub,
        g,
        ox,
        oy,
        oz,
        nx,
        ny,
        nz,
        cs,
        cnx,
        cny,
        cnz,
        cx0: js_round(ox / sm) as i64,
        cy0: js_round(oy / sm) as i64,
        cz0: js_round(oz / sm) as i64,
        minj,
        kind: SolKind::Grid { solid, col, pal: pal.pal },
    }
}

/// The inside of a built thing, from the solid pieces it is made of (no flood, so a room or a wall cavity stays
/// hollow). Tiny cubes are a third of the smallest piece, and are looked up on demand, so a whole house costs
/// only its list of pieces sorted into smallest-cube buckets. A piece thinner than a tiny cube (drywall, sheet
/// metal) still fills one layer of them.
fn built_of(shell: &Shell, vol: &[Stuff]) -> Sol {
    let (sm, lo, hi) = (shell.smin, shell.lo, shell.hi);
    let sub: i64 = 3;
    let g = sm / sub as f64;
    let e = g * 0.51;
    let ox = (lo[0] / sm).floor() * sm - sm;
    let oy = (lo[1] / sm).floor() * sm - sm;
    let oz = (lo[2] / sm).floor() * sm - sm;
    let cnx = ((hi[0] - ox) / sm).ceil() as i64 + 2;
    let cny = ((hi[1] - oy) / sm).ceil() as i64 + 2;
    let cnz = ((hi[2] - oz) / sm).ceil() as i64 + 2;
    let (nx, ny, nz) = (cnx * sub, cny * sub, cnz * sub);
    let (cx0, cy0, cz0) = (js_round(ox / sm) as i64, js_round(oy / sm) as i64, js_round(oz / sm) as i64);
    // each piece, padded to at least a tiny cube thick, into the buckets its bounds reach
    let pad: Vec<[f64; 3]> = vol.iter().map(|p| p.h.map(|v| v.max(e))).collect();
    let mut bucket: HashMap<i64, Vec<usize>> = HashMap::new();
    for (n, p) in vol.iter().enumerate() {
        let h = pad[n];
        let (mut l, mut u) = ([0i64; 3], [0i64; 3]);
        for ax in 0..3 {
            let r = p.a[ax].abs() * h[0] + p.b[ax].abs() * h[1] + p.n[ax].abs() * h[2];
            l[ax] = floor_i((p.c[ax] - r) / sm);
            u[ax] = floor_i((p.c[ax] + r) / sm);
        }
        for i in l[0]..=u[0] {
            for j in l[1]..=u[1] {
                for k in l[2]..=u[2] {
                    bucket.entry(cell_key(i, j, k)).or_default().push(n);
                }
            }
        }
    }
    let pack = |c: &[f64; 3]| {
        0x0100_0000
            | ((js_round(c[0] * 255.0) as i32) << 16)
            | ((js_round(c[1] * 255.0) as i32) << 8)
            | js_round(c[2] * 255.0) as i32
    };
    let cols: Vec<i32> = vol.iter().map(|p| pack(&p.rgb)).collect();
    let keys: Vec<i64> = bucket.keys().copied().collect();
    let mut sol = Sol {
        sub,
        g,
        ox,
        oy,
        oz,
        nx,
        ny,
        nz,
        cs: vec![0u8; (cnx * cny * cnz) as usize],
        cnx,
        cny,
        cnz,
        cx0,
        cy0,
        cz0,
        minj: cny,
        kind: SolKind::Built { bucket, vol: vol.to_vec(), pad, cols, sm },
    };
    let mut cs = vec![0u8; (cnx * cny * cnz) as usize];
    let mut minj = cny;
    for key in keys {
        let ci = un_key(key);
        let (i, j, k) = (ci[0] - cx0, ci[1] - cy0, ci[2] - cz0);
        if i < 0 || j < 0 || k < 0 || i >= cnx || j >= cny || k >= cnz {
            continue;
        }
        let mut any = false;
        'find: for a in 0..sub {
            for b in 0..sub {
                for c in 0..sub {
                    if sol.at(i * sub + a, j * sub + b, k * sub + c) != 0 {
                        any = true;
                        break 'find;
                    }
                }
            }
        }
        if any {
            cs[((j * cnz + k) * cnx + i) as usize] = 1;
            minj = minj.min(j);
        }
    }
    sol.cs = cs;
    sol.minj = minj;
    sol
}

/// push one vertex (x, y, z, colour, alpha 1) in a shell's stride; extra floats are -1 ("no texture")
fn push_cap_vertex(out: &mut Vec<f64>, st: usize, p: [f64; 3], r: f64, g: f64, b: f64) {
    out.extend_from_slice(&[p[0], p[1], p[2], r, g, b, 1.0]);
    for _ in V..st {
        out.push(-1.0);
    }
}

/// The flat faces that close the cut: wherever the thing's stuff meets a smallest cube that has been knocked off.
fn caps_of(
    shell: &Shell,
    cut: &OrderedSet<i64>,
    out: &mut Vec<f64>,
    keys: &[i64],
    only: Option<&dyn Fn(i64, i64, i64) -> bool>,
) {
    let sol = solid_of(shell);
    let (sm, g, s, st) = (shell.smin, sol.g, sol.sub, shell.stride);
    let dims = [sol.nx, sol.ny, sol.nz];
    let origin = [sol.ox, sol.oy, sol.oz];
    let o = origin.map(|v| js_round(v / g) as i64);
    for &key in keys {
        let ci = un_key(key);
        for axis in 0..3 {
            for dir in [-1i64, 1] {
                let mut nc = ci;
                nc[axis] += dir;
                if cut.contains(&cell_key(nc[0], nc[1], nc[2])) || only.is_some_and(|f| !f(nc[0], nc[1], nc[2])) {
                    continue;
                }
                // the neighbour's layer of tiny cubes next to the cut, and the shared plane
                let layer = if dir > 0 { (ci[axis] + 1) * s - o[axis] } else { ci[axis] * s - 1 - o[axis] };
                let plane = (if dir > 0 { ci[axis] + 1 } else { ci[axis] }) as f64 * sm;
                let (ta, tb) = ((axis + 1) % 3, (axis + 2) % 3);
                let mut base = [0i64; 3];
                base[ta] = ci[ta] * s - o[ta];
                base[tb] = ci[tb] * s - o[tb];
                for b in 0..s {
                    let mut a = 0;
                    while a < s {
                        let mut idx = [0i64; 3];
                        idx[axis] = layer;
                        idx[ta] = base[ta] + a;
                        idx[tb] = base[tb] + b;
                        if (0..3).any(|n| idx[n] < 0 || idx[n] >= dims[n]) {
                            a += 1;
                            continue;
                        }
                        let m = sol.at(idx[0], idx[1], idx[2]);
                        if m == 0 {
                            a += 1;
                            continue;
                        }
                        let (r, gg, bb) = ((m >> 16) & 255, (m >> 8) & 255, m & 255);
                        let mut a1 = a + 1; // along a run of the same stuff
                        while a1 < s {
                            idx[ta] = base[ta] + a1;
                            if idx[ta] >= dims[ta] || sol.at(idx[0], idx[1], idx[2]) != m {
                                break;
                            }
                            a1 += 1;
                        }
                        let u0 = ci[ta] as f64 * sm + (a as f64 * sm) / s as f64;
                        let u1 = ci[ta] as f64 * sm + (a1 as f64 * sm) / s as f64;
                        let w0 = ci[tb] as f64 * sm + (b as f64 * sm) / s as f64;
                        let w1 = w0 + sm / s as f64;
                        let corner = |u: f64, w: f64| {
                            let mut c = [0.0; 3];
                            c[axis] = plane;
                            c[ta] = u;
                            c[tb] = w;
                            c
                        };
                        let (pa, pb, pc, pd) = (corner(u0, w0), corner(u1, w0), corner(u1, w1), corner(u0, w1));
                        let (fr, fg, fb) = (r as f64 / 255.0, gg as f64 / 255.0, bb as f64 / 255.0);
                        for p in [pa, pb, pc, pa, pc, pd] {
                            push_cap_vertex(out, st, p, fr, fg, fb);
                        }
                        a = a1;
                    }
                }
            }
        }
    }
}

/// A piece as a solid chunk of the thing: its own bit of the real surface (curves and slants stay as they are),
/// closed by flat sides where it was cut out of the thing's stuff. So a broken-off piece of a round bale is a
/// wedge with a curved back, not a cube. (In the shell's stride.)
pub fn chunk_of(shell: &Shell, p: &Piece) -> Vec<f64> {
    let sol = solid_of(shell);
    let (g, st) = (sol.g, shell.stride);
    let dims = [sol.nx, sol.ny, sol.nz];
    let origin = [sol.ox, sol.oy, sol.oz];
    let corner0 = [p.x, p.y, p.z];
    let n = 1i64.max(js_round(p.s / g) as i64);
    let mut out = p.t.clone();
    // (hidden parts of a built thing are part of the chunk too)
    let mut i = 6;
    while i < out.len() {
        out[i] = 1.0;
        i += st;
    }
    for axis in 0..3 {
        for dir in [-1i64, 1] {
            let (ta, tb) = ((axis + 1) % 3, (axis + 2) % 3);
            let plane = corner0[axis] + if dir > 0 { p.s } else { 0.0 };
            let start = [0, 1, 2].map(|k| js_round((corner0[k] - origin[k]) / g) as i64);
            let mut idx = [0i64; 3];
            idx[axis] = start[axis] + if dir > 0 { n - 1 } else { 0 }; // the piece's own layer along this side
            for b in 0..n {
                let mut a = 0;
                while a < n {
                    idx[ta] = start[ta] + a;
                    idx[tb] = start[tb] + b;
                    let m = if (0..3).all(|k| idx[k] >= 0 && idx[k] < dims[k]) { sol.at(idx[0], idx[1], idx[2]) } else { 0 };
                    if m == 0 {
                        a += 1;
                        continue;
                    }
                    let (r, gg, bb) = ((m >> 16) & 255, (m >> 8) & 255, m & 255);
                    let mut a1 = a + 1;
                    while a1 < n {
                        idx[ta] = start[ta] + a1;
                        if idx[ta] >= dims[ta] || sol.at(idx[0], idx[1], idx[2]) != m {
                            break;
                        }
                        a1 += 1;
                    }
                    let u0 = corner0[ta] + a as f64 * g;
                    let u1 = corner0[ta] + a1 as f64 * g;
                    let w0 = corner0[tb] + b as f64 * g;
                    let w1 = w0 + g;
                    let c = |u: f64, w: f64| {
                        let mut v = [0.0; 3];
                        v[axis] = plane;
                        v[ta] = u;
                        v[tb] = w;
                        v
                    };
                    let (pa, pb, pc, pd) = (c(u0, w0), c(u1, w0), c(u1, w1), c(u0, w1));
                    let (fr, fg, fb) = (r as f64 / 255.0, gg as f64 / 255.0, bb as f64 / 255.0);
                    for v in [pa, pb, pc, pa, pc, pd] {
                        push_cap_vertex(&mut out, st, v, fr, fg, fb);
                    }
                    a = a1;
                }
            }
        }
    }
    out
}

// ── a breakable thing ──

const NEIGHBOURS: [[i64; 3]; 6] = [[1, 0, 0], [-1, 0, 0], [0, 1, 0], [0, -1, 0], [0, 0, 1], [0, 0, -1]];

/// One thing that can be hurt: the pieces it has left and the cut so far. Positions are in its own space; place
/// it with a [`Place`] when drawing.
pub struct Breakable {
    pub shell: Arc<Shell>,
    pub pieces: Vec<Arc<Piece>>,
    pub cut: OrderedSet<i64>,
    /// the caps of each cut cube, kept between surfaces; cubes whose caps may have changed
    caps: OrderedMap<i64, Vec<f32>>,
    stale: OrderedSet<i64>,
    /// big cubes (8x the smallest) at or next to a hole: hidden parts are drawn there
    open: HashSet<i64>,
    pub blows: u32,
    /// after collapse(): the faces (own space) that close the falling part where it was cut off, to fall with it
    pub fall_caps: Vec<f64>,
}

impl Breakable {
    pub fn new(shell: Arc<Shell>) -> Self {
        let pieces = shell.pieces.clone();
        Breakable {
            shell,
            pieces,
            cut: OrderedSet::new(),
            caps: OrderedMap::new(),
            stale: OrderedSet::new(),
            open: HashSet::new(),
            blows: 0,
            fall_caps: Vec::new(),
        }
    }

    pub fn whole(&self) -> bool {
        self.blows == 0
    }

    fn add_cut(&mut self, key: i64) -> bool {
        if !self.cut.insert(key) {
            return false;
        }
        self.stale.insert(key);
        let [i, j, k] = un_key(key);
        if self.shell.hidden {
            let (bi, bj, bk) = (i.div_euclid(8), j.div_euclid(8), k.div_euclid(8));
            for a in -1..=1 {
                for b in -1..=1 {
                    for c in -1..=1 {
                        self.open.insert(cell_key(bi + a, bj + b, bk + c));
                    }
                }
            }
        }
        for [a, b, c] in NEIGHBOURS {
            self.stale.insert(cell_key(i + a, j + b, k + c));
        }
        true
    }

    /// Knock out a ball of radius `r` around (cx, cy, cz) (see `blow_in`).
    pub fn blow(&mut self, cx: f64, cy: f64, cz: f64, r: f64) -> Vec<Arc<Piece>> {
        let inside = move |x: f64, y: f64, z: f64| (x - cx).powi(2) + (y - cy).powi(2) + (z - cz).powi(2) <= r * r;
        self.blow_in([cx - r, cy - r, cz - r], [cx + r, cy + r, cz + r], &inside)
    }

    /// Knock out any shape: `inside` says whether a point (own space) is in it, and lo..hi bound it. Big pieces
    /// that reach into the bounds are halved down to the smallest size; the smallest ones whose middle is inside
    /// are returned (to throw). Every smallest cube with its middle inside joins the cut, whether it had surface
    /// or not, so the hole is closed with caps.
    pub fn blow_in(&mut self, lo: [f64; 3], hi: [f64; 3], inside: &dyn Fn(f64, f64, f64) -> bool) -> Vec<Arc<Piece>> {
        let (sm, st) = (self.shell.smin, self.shell.stride);
        let mut keep = Vec::new();
        let mut gone = Vec::new();
        let mut todo = self.pieces.clone();
        let mut i = 0;
        while i < todo.len() {
            let p = todo[i].clone();
            i += 1;
            if p.x > hi[0] || p.x + p.s < lo[0] || p.y > hi[1] || p.y + p.s < lo[1] || p.z > hi[2] || p.z + p.s < lo[2] {
                keep.push(p);
                continue;
            }
            if p.s > sm * 1.01 {
                todo.extend(split(&p, st));
                continue;
            }
            if inside(p.x + p.s / 2.0, p.y + p.s / 2.0, p.z + p.s / 2.0) {
                gone.push(p);
            } else {
                keep.push(p);
            }
        }
        self.pieces = keep;
        let mut any = !gone.is_empty();
        for i in floor_i(lo[0] / sm)..=floor_i(hi[0] / sm) {
            for j in floor_i(lo[1] / sm)..=floor_i(hi[1] / sm) {
                for k in floor_i(lo[2] / sm)..=floor_i(hi[2] / sm) {
                    if inside((i as f64 + 0.5) * sm, (j as f64 + 0.5) * sm, (k as f64 + 0.5) * sm)
                        && self.add_cut(cell_key(i, j, k))
                    {
                        any = true;
                    }
                }
            }
        }
        if any {
            self.blows += 1;
        }
        gone
    }

    /// Whatever is no longer joined to the ground (the lowest layer of the thing) through uncut stuff falls: those
    /// pieces are taken off and returned, and their cubes join the cut.
    pub fn collapse(&mut self) -> Vec<Arc<Piece>> {
        let shell = self.shell.clone();
        let sol = solid_of(&shell);
        let sm = shell.smin;
        let (cs, cnx, cny, cnz, cx0, cy0, cz0) = (&sol.cs, sol.cnx, sol.cny, sol.cnz, sol.cx0, sol.cy0, sol.cz0);
        let cut = &self.cut;
        let cut_at = |i: i64, j: i64, k: i64| cut.contains(&cell_key(i + cx0, j + cy0, k + cz0));
        let at3 = |i: i64, j: i64, k: i64| ((j * cnz + k) * cnx + i) as usize;
        let mut reached = vec![0u8; cs.len()];
        let mut stack: Vec<usize> = Vec::new();
        let push = |reached: &mut Vec<u8>, stack: &mut Vec<usize>, i: i64, j: i64, k: i64| {
            if i < 0 || j < 0 || k < 0 || i >= cnx || j >= cny || k >= cnz {
                return;
            }
            let q = at3(i, j, k);
            if cs[q] != 0 && reached[q] == 0 && !cut_at(i, j, k) {
                reached[q] = 1;
                stack.push(q);
            }
        };
        for k in 0..cnz {
            for i in 0..cnx {
                push(&mut reached, &mut stack, i, sol.minj, k);
            }
        }
        while let Some(q) = stack.pop() {
            let q = q as i64;
            let (i, k, j) = (q % cnx, (q / cnx) % cnz, q / (cnx * cnz));
            push(&mut reached, &mut stack, i + 1, j, k);
            push(&mut reached, &mut stack, i - 1, j, k);
            push(&mut reached, &mut stack, i, j + 1, k);
            push(&mut reached, &mut stack, i, j - 1, k);
            push(&mut reached, &mut stack, i, j, k + 1);
            push(&mut reached, &mut stack, i, j, k - 1);
        }
        let mut falling = Vec::new();
        let mut keep = Vec::new();
        for p in &self.pieces {
            let i0 = js_round(p.x / sm) as i64 - cx0;
            let j0 = js_round(p.y / sm) as i64 - cy0;
            let k0 = js_round(p.z / sm) as i64 - cz0;
            let n = 1i64.max(js_round(p.s / sm) as i64);
            let (mut held, mut any) = (false, false);
            let mut j = j0;
            while j < j0 + n && !held {
                let mut k = k0;
                while k < k0 + n && !held {
                    for i in i0..i0 + n {
                        if i < 0 || j < 0 || k < 0 || i >= cnx || j >= cny || k >= cnz {
                            continue;
                        }
                        let q = at3(i, j, k);
                        if reached[q] != 0 {
                            held = true;
                            break;
                        }
                        if cs[q] != 0 && !cut_at(i, j, k) {
                            any = true;
                        }
                    }
                    k += 1;
                }
                j += 1;
            }
            // (a piece with none of the thing in it, only skin on its edge, goes with what it touches: it stays)
            if !held && any {
                falling.push(p.clone());
            } else {
                keep.push(p.clone());
            }
        }
        self.fall_caps.clear();
        if falling.is_empty() {
            return falling;
        }
        let falls = |i: i64, j: i64, k: i64| {
            let (i, j, k) = (i - cx0, j - cy0, k - cz0);
            if i < 0 || j < 0 || k < 0 || i >= cnx || j >= cny || k >= cnz {
                return false;
            }
            let q = at3(i, j, k);
            cs[q] != 0 && reached[q] == 0
        };
        let keys: Vec<i64> = self.cut.iter().copied().collect();
        let mut fc = Vec::new();
        caps_of(&shell, &self.cut, &mut fc, &keys, Some(&falls));
        self.fall_caps = fc;
        let mut fell = Vec::new();
        for k in 0..cnz {
            for j in 0..cny {
                for i in 0..cnx {
                    let q = at3(i, j, k);
                    if cs[q] != 0 && reached[q] == 0 {
                        fell.push(cell_key(i + cx0, j + cy0, k + cz0));
                    }
                }
            }
        }
        for key in fell {
            self.add_cut(key);
        }
        self.pieces = keep;
        falling
    }

    /// What is in the box of half-size r around a point (own space): 0 none of the thing's stuff (as first
    /// built), 1 some that is still there, 2 only stuff that has been cut away.
    pub fn stuff_near(&self, x: f64, y: f64, z: f64, r: f64) -> u8 {
        let sol = solid_of(&self.shell);
        let (g, sm) = (sol.g, self.shell.smin);
        let i0 = 0i64.max(floor_i((x - r - sol.ox) / g));
        let i1 = (sol.nx - 1).min(floor_i((x + r - sol.ox) / g));
        let j0 = 0i64.max(floor_i((y - r - sol.oy) / g));
        let j1 = (sol.ny - 1).min(floor_i((y + r - sol.oy) / g));
        let k0 = 0i64.max(floor_i((z - r - sol.oz) / g));
        let k1 = (sol.nz - 1).min(floor_i((z + r - sol.oz) / g));
        let mut any = 0u8;
        for j in j0..=j1 {
            for k in k0..=k1 {
                for i in i0..=i1 {
                    if sol.at(i, j, k) == 0 {
                        continue;
                    }
                    let key = cell_key(
                        floor_i((sol.ox + (i as f64 + 0.5) * g) / sm),
                        floor_i((sol.oy + (j as f64 + 0.5) * g) / sm),
                        floor_i((sol.oz + (k as f64 + 0.5) * g) / sm),
                    );
                    if !self.cut.contains(&key) {
                        return 1;
                    }
                    any = 2;
                }
            }
        }
        any
    }

    /// Is the smallest cube around a point (own space) still there?
    pub fn holds(&self, x: f64, y: f64, z: f64) -> bool {
        let sm = self.shell.smin;
        !self.cut.contains(&cell_key(floor_i(x / sm), floor_i(y / sm), floor_i(z / sm)))
    }

    /// The surface to draw, in its own space (the shell's stride): the smooth triangles while whole, else the
    /// pieces plus the caps.
    pub fn surface(&mut self) -> Vec<f32> {
        let (pieces, caps) = self.surface_parts();
        let mut out = pieces;
        out.extend(caps);
        out
    }

    /// Like `surface`, but the pieces (the thing's own, maybe textured, surface) and the caps (flat colour) apart,
    /// so a game can draw them with different materials.
    pub fn surface_parts(&mut self) -> (Vec<f32>, Vec<f32>) {
        if self.whole() {
            return (self.shell.look.iter().map(|&v| v as f32).collect(), Vec::new());
        }
        // caps: only the cut cubes whose neighbourhood changed are worked out again
        let stale: Vec<i64> = self.stale.iter().copied().collect();
        for key in stale {
            if !self.cut.contains(&key) {
                self.caps.remove(&key);
                continue;
            }
            let mut c = Vec::new();
            caps_of(&self.shell, &self.cut, &mut c, &[key], None);
            self.caps.insert(key, c.iter().map(|&v| v as f32).collect());
        }
        self.stale.clear();
        let (s0, hidden, st) = (self.shell.smin * 8.0, self.shell.hidden, self.shell.stride);
        let mut out = Vec::new();
        for p in &self.pieces {
            let f = p.f.get_or_init(|| {
                let mut f: Vec<f32> = p.t.iter().map(|&v| v as f32).collect();
                if hidden {
                    let mut i = 6;
                    while i < f.len() {
                        f[i] = 1.0;
                        i += st;
                    }
                }
                f
            });
            let near_hole = self.open.contains(&cell_key(
                floor_i(p.x / s0 + 1e-6),
                floor_i(p.y / s0 + 1e-6),
                floor_i(p.z / s0 + 1e-6),
            ));
            if !hidden || near_hole {
                out.extend_from_slice(f);
                continue;
            }
            let fl = p.fl.get_or_init(|| {
                let mut l = Vec::new();
                let mut t = 0;
                while t + st * 3 <= p.t.len() {
                    if p.t[t + 6] != 0.0 {
                        l.extend(p.t[t..t + st * 3].iter().map(|&v| v as f32));
                    }
                    t += st * 3;
                }
                l
            });
            out.extend_from_slice(fl);
        }
        let mut caps = Vec::new();
        for c in self.caps.values() {
            caps.extend_from_slice(c);
        }
        (out, caps)
    }
}

/// A triangle list (own space, stride `st`) placed in the world.
pub fn place(src: &[f32], st: usize, at: &Place) -> Vec<f32> {
    let (c, sn, s) = (at.yaw.cos(), at.yaw.sin(), at.scale);
    let n = src.len() - src.len() % st;
    let mut out = vec![0.0f32; n];
    let mut i = 0;
    while i + st <= n {
        let (lx, lz) = (src[i] as f64 * s, src[i + 2] as f64 * s);
        out[i] = (at.x + lx * c + lz * sn) as f32;
        out[i + 1] = (at.y + src[i + 1] as f64 * s) as f32;
        out[i + 2] = (at.z - lx * sn + lz * c) as f32;
        out[i + 3..i + st].copy_from_slice(&src[i + 3..i + st]);
        i += st;
    }
    out
}

/// A world point into a thing's own space.
pub fn to_local(at: &Place, x: f64, y: f64, z: f64) -> [f64; 3] {
    let (c, sn, s) = (at.yaw.cos(), at.yaw.sin(), at.scale);
    let (dx, dz) = (x - at.x, z - at.z);
    [(dx * c - dz * sn) / s, (y - at.y) / s, (dx * sn + dz * c) / s]
}

// ── pieces in flight ──

/// the first 7 floats of each vertex (flying pieces are drawn with their colours only)
fn to7(t: &[f64], st: usize) -> Vec<f64> {
    if st == V {
        return t.to_vec();
    }
    let mut out = Vec::with_capacity(t.len() / st * V);
    let mut i = 0;
    while i + st <= t.len() {
        out.extend_from_slice(&t[i..i + V]);
        i += st;
    }
    out
}

/// a piece as a solid cube of its size, in the colour that covers most of its surface (7 floats a vertex)
fn cube_of(p: &Piece, st: usize) -> Vec<f64> {
    let t = &p.t;
    let mut area: OrderedMap<(u64, u64, u64), f64> = OrderedMap::new();
    let mut i = 0;
    while i + st * 3 <= t.len() {
        let (ux, uy, uz) = (t[i + st] - t[i], t[i + st + 1] - t[i + 1], t[i + st + 2] - t[i + 2]);
        let (vx, vy, vz) = (t[i + st * 2] - t[i], t[i + st * 2 + 1] - t[i + 1], t[i + st * 2 + 2] - t[i + 2]);
        let a = js_hypot3(uy * vz - uz * vy, uz * vx - ux * vz, ux * vy - uy * vx);
        let k = (t[i + 3].to_bits(), t[i + 4].to_bits(), t[i + 5].to_bits());
        *area.get_or_insert_with(k, || 0.0) += a;
        i += st * 3;
    }
    let (mut best, mut most) = ((1.0, 1.0, 1.0), -1.0);
    for (k, &a) in area.iter() {
        if a > most {
            most = a;
            best = (f64::from_bits(k.0), f64::from_bits(k.1), f64::from_bits(k.2));
        }
    }
    let (r, g, b) = best;
    let e = p.s * 0.02;
    let (x0, y0, z0, x1, y1, z1) = (p.x + e, p.y + e, p.z + e, p.x + p.s - e, p.y + p.s - e, p.z + p.s - e);
    let mut out = Vec::with_capacity(36 * V);
    let mut q = |a: [f64; 3], b2: [f64; 3], c: [f64; 3], d: [f64; 3]| {
        for v in [a, b2, c, a, c, d] {
            out.extend_from_slice(&[v[0], v[1], v[2], r, g, b, 1.0]);
        }
    };
    q([x1, y0, z0], [x1, y1, z0], [x1, y1, z1], [x1, y0, z1]);
    q([x0, y0, z0], [x0, y0, z1], [x0, y1, z1], [x0, y1, z0]);
    q([x0, y1, z0], [x0, y1, z1], [x1, y1, z1], [x1, y1, z0]);
    q([x0, y0, z0], [x1, y0, z0], [x1, y0, z1], [x0, y0, z1]);
    q([x0, y0, z1], [x1, y0, z1], [x1, y1, z1], [x0, y1, z1]);
    q([x0, y0, z0], [x0, y1, z0], [x1, y1, z0], [x1, y0, z0]);
    out
}

/// One chunk in flight.
#[derive(Clone, Debug)]
pub struct Bit {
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
    /// the surface, around its own middle (7 floats a vertex), and how far it reaches from there
    pub t: Vec<f32>,
    pub r: f64,
    pub age: f64,
    pub life: f64,
    pub still: bool,
    /// how many times it has split
    pub gen: u32,
    /// (an addition to the engine) what it is made of, for gathering; set from [`Chunks::tag`] when made, and
    /// passed on when it splits
    pub tag: u8,
    /// a lump that falls whole: the parts (in its own frame, like t) it breaks into when it hits the ground
    pub parts: Option<Vec<Vec<f32>>>,
    /// a stalk that topples: half its length (it lies along its own y), and the foot it turns on once down
    pub stick: Option<f64>,
    pub px: Option<f64>,
    pub pz: Option<f64>,
    /// what it is and how much of it, for a game to read (pieces it splits into keep the name, share the amount)
    pub src: Option<String>,
    pub amt: Option<f64>,
}

impl Bit {
    fn tris(&self) -> i64 {
        (self.t.len() / V / 3) as i64
    }
}

/// turn a vector by a flying piece's turn (roll, pitch, then yaw)
fn turn(b: &Bit, x: f64, y: f64, z: f64) -> [f64; 3] {
    let (cy, sy, cx, sx, cz, sz) = (b.ay.cos(), b.ay.sin(), b.ax.cos(), b.ax.sin(), b.az.cos(), b.az.sin());
    let (mut x, mut y, mut z) = (x, y, z);
    let mut t = x * cz - y * sz;
    y = x * sz + y * cz;
    x = t;
    t = y * cx - z * sx;
    z = y * sx + z * cx;
    y = t;
    t = x * cy + z * sy;
    z = -x * sy + z * cy;
    x = t;
    [x, y, z]
}

/// How thrown pieces are shaped (see [`Chunks::throw_pieces`]).
pub enum Cubes<'a> {
    /// just the bit of smooth surface each holds
    No,
    /// each as a solid cube of its own size in its main colour
    Plain,
    /// each as a solid chunk shaped like the thing (its real surface, closed by flat cut sides)
    Shell(&'a Shell),
}

/// Flying chunks of smooth surface. They bounce, settle and fade; one that lands hard splits in two across its
/// long side (up to three times). `ground(x, z)` is the floor; below `water_y` they sink and go.
pub struct Chunks {
    pub bits: Vec<Bit>,
    /// (an addition) the tag the next bits made get
    pub tag: u8,
    pub tris: i64,
    pub ground: Box<dyn Fn(f64, f64) -> f64 + Send + Sync>,
    pub water_y: f64,
    pub max_bits: usize,
    pub max_tris: i64,
    pub gravity: f64,
    pub rng: Rng,
}

impl Chunks {
    pub fn new(ground: Box<dyn Fn(f64, f64) -> f64 + Send + Sync>, water_y: f64, max_bits: usize, max_tris: i64, gravity: f64) -> Self {
        Chunks { bits: Vec::new(), tag: 0, tris: 0, ground, water_y, max_bits, max_tris, gravity, rng: Rng::new(0xc4u64 << 32 | 0x5eed) }
    }

    /// Throw pieces (own space, the shell's stride `st`) from where a thing stands; `want` caps how many go (the
    /// ones that do grow to match). See [`Cubes`] for their shape.
    #[allow(clippy::too_many_arguments)]
    pub fn throw_pieces(&mut self, pieces: &[Arc<Piece>], st: usize, at: &Place, want: f64, speed: f64, life: Option<f64>, cubes: Cubes) {
        if pieces.is_empty() {
            return;
        }
        let keep = 1.0f64.min(want / pieces.len() as f64);
        let grow = 1.7f64.min((1.0 / keep).cbrt());
        let (c, sn, s) = (at.yaw.cos(), at.yaw.sin(), at.scale);
        for p0 in pieces {
            if self.rng.next() > keep || p0.t.is_empty() {
                continue;
            }
            let t = match cubes {
                Cubes::Plain => cube_of(p0, st),
                Cubes::Shell(sh) => to7(&chunk_of(sh, p0), st),
                Cubes::No => to7(&p0.t, st),
            };
            let n = t.len() / V;
            if n == 0 {
                continue;
            }
            let mut w = vec![0.0f32; t.len()];
            let (mut mx, mut my, mut mz) = (0.0f64, 0.0f64, 0.0f64);
            let mut i = 0;
            while i < t.len() {
                let (lx, lz) = (t[i] * s, t[i + 2] * s);
                w[i] = (at.x + lx * c + lz * sn) as f32;
                w[i + 1] = (at.y + t[i + 1] * s) as f32;
                w[i + 2] = (at.z - lx * sn + lz * c) as f32;
                for k in 3..V {
                    w[i + k] = t[i + k] as f32;
                }
                mx += w[i] as f64;
                my += w[i + 1] as f64;
                mz += w[i + 2] as f64;
                i += V;
            }
            mx /= n as f64;
            my /= n as f64;
            mz /= n as f64;
            let mut r = 0.0f64;
            let mut i = 0;
            while i < w.len() {
                w[i] = ((w[i] as f64 - mx) * grow) as f32;
                w[i + 1] = ((w[i + 1] as f64 - my) * grow) as f32;
                w[i + 2] = ((w[i + 2] as f64 - mz) * grow) as f32;
                r = r.max((w[i] as f64).abs()).max((w[i + 1] as f64).abs()).max((w[i + 2] as f64).abs());
                i += V;
            }
            let spd = speed * self.rng.range(0.7, 1.3);
            self.fling(w, mx, my, mz, at.x, at.z, r, spd, life);
        }
    }

    /// Let pieces (own space, stride `st`) fall as ONE lump that breaks apart where it hits the ground: into
    /// clusters about `cluster` across, which can split again if they land hard. `extra` is more surface (own
    /// space, stride `st`) to carry, such as the faces that close the cut; `solid_of` makes each piece a solid
    /// chunk of that shell (`chunk_of`). `spin` tips it as it falls.
    #[allow(clippy::too_many_arguments)]
    pub fn drop(
        &mut self,
        pieces: &[Arc<Piece>],
        st: usize,
        at: &Place,
        cluster: f64,
        spin: f64,
        extra: &[f64],
        solid_of: Option<&Shell>,
        life: Option<f64>,
    ) {
        let life = life.unwrap_or_else(|| self.rng.range(4.0, 5.5));
        if pieces.is_empty() && extra.is_empty() {
            return;
        }
        let (c, sn, s) = (at.yaw.cos(), at.yaw.sin(), at.scale);
        let mut groups: OrderedMap<i64, Vec<f64>> = OrderedMap::new();
        let add = |groups: &mut OrderedMap<i64, Vec<f64>>, src: &[f64], from: usize, to: usize, key: i64| {
            let g = groups.get_or_insert_with(key, Vec::new);
            let mut i = from;
            while i < to {
                let (lx, lz) = (src[i] * s, src[i + 2] * s);
                g.extend_from_slice(&[
                    at.x + lx * c + lz * sn,
                    at.y + src[i + 1] * s,
                    at.z - lx * sn + lz * c,
                    src[i + 3],
                    src[i + 4],
                    src[i + 5],
                    src[i + 6],
                ]);
                i += st;
            }
        };
        let key_at = |x: f64, y: f64, z: f64| cell_key(floor_i(x / cluster), floor_i(y / cluster), floor_i(z / cluster));
        // with `solid_of`, each piece goes as a solid chunk of the thing (its surface plus flat sides where cut)
        for p in pieces {
            let t = match solid_of {
                Some(sh) => chunk_of(sh, p),
                None => p.t.clone(),
            };
            add(&mut groups, &t, 0, t.len(), key_at(p.x + p.s / 2.0, p.y + p.s / 2.0, p.z + p.s / 2.0));
        }
        let mut i = 0;
        while i + st * 3 <= extra.len() {
            let k = key_at(
                (extra[i] + extra[i + st] + extra[i + st * 2]) / 3.0,
                (extra[i + 1] + extra[i + st + 1] + extra[i + st * 2 + 1]) / 3.0,
                (extra[i + 2] + extra[i + st + 2] + extra[i + st * 2 + 2]) / 3.0,
            );
            add(&mut groups, extra, i, i + st * 3, k);
            i += st * 3;
        }
        let (mut n, mut mx, mut my, mut mz) = (0usize, 0.0f64, 0.0f64, 0.0f64);
        for g in groups.values() {
            let mut i = 0;
            while i < g.len() {
                mx += g[i];
                my += g[i + 1];
                mz += g[i + 2];
                n += 1;
                i += V;
            }
        }
        if n == 0 {
            return;
        }
        mx /= n as f64;
        my /= n as f64;
        mz /= n as f64;
        let mut parts: Vec<Vec<f32>> = Vec::new();
        let mut t: Vec<f32> = Vec::with_capacity(n * V);
        let mut r = 0.0f64;
        for g in groups.values() {
            let mut f: Vec<f32> = g.iter().map(|&v| v as f32).collect();
            let mut i = 0;
            while i < f.len() {
                f[i] = (f[i] as f64 - mx) as f32;
                f[i + 1] = (f[i + 1] as f64 - my) as f32;
                f[i + 2] = (f[i + 2] as f64 - mz) as f32;
                r = r.max((f[i] as f64).abs()).max((f[i + 1] as f64).abs()).max((f[i + 2] as f64).abs());
                i += V;
            }
            t.extend_from_slice(&f);
            parts.push(f);
        }
        let tris = (n / 3) as i64;
        self.make_room(tris);
        self.tris += tris;
        let rng = &mut self.rng;
        let (vx, vz) = (rng.range(-0.2, 0.2), rng.range(-0.2, 0.2));
        let (wy, wx, wz) = (rng.range(-0.3, 0.3) * spin, rng.range(-1.0, 1.0) * spin, rng.range(-1.0, 1.0) * spin);
        self.bits.push(Bit {
            tag: self.tag,
            x: mx,
            y: my,
            z: mz,
            t,
            r,
            vx,
            vz,
            vy: 0.0,
            ay: 0.0,
            ax: 0.0,
            az: 0.0,
            wy,
            wx,
            wz,
            age: 0.0,
            life,
            still: false,
            gen: 0,
            parts: if parts.len() > 1 { Some(parts) } else { None },
            stick: None,
            px: None,
            pz: None,
            src: None,
            amt: None,
        });
    }

    /// A cut stalk (triangles in world space, 7 floats a vertex, standing from `bottom` to `top`) topples: it
    /// drops until its foot meets the ground, then turns over on its foot, faster as it goes, and lies down. It
    /// stays lying for `life` seconds.
    pub fn topple(&mut self, t: &[f32], bottom: [f64; 3], top: [f64; 3], life: Option<f64>, push: f64) {
        let life = life.unwrap_or_else(|| self.rng.range(14.0, 20.0));
        let (dx, dy, dz) = (top[0] - bottom[0], top[1] - bottom[1], top[2] - bottom[2]);
        let l = js_hypot3(dx, dy, dz);
        if l < 1e-4 || t.is_empty() {
            return;
        }
        let (mx, my, mz) = ((top[0] + bottom[0]) / 2.0, (top[1] + bottom[1]) / 2.0, (top[2] + bottom[2]) / 2.0);
        // its own frame: the stalk's line becomes +y (turn = roll az about z, then pitch ax about x, then yaw ay)
        let yaw = dx.atan2(dz);
        let lean = (dy / l).clamp(-1.0, 1.0).acos();
        let (cy, sy, cx, sx) = ((-yaw).cos(), (-yaw).sin(), (-lean).cos(), (-lean).sin());
        let mut f = vec![0.0f32; t.len()];
        let mut i = 0;
        while i + V <= t.len() {
            let (mut x, mut y, mut z) = (t[i] as f64 - mx, t[i + 1] as f64 - my, t[i + 2] as f64 - mz);
            let mut q = x * cy + z * sy; // undo the yaw
            z = -x * sy + z * cy;
            x = q;
            q = y * cx - z * sx; // undo the lean
            z = y * sx + z * cx;
            y = q;
            f[i] = x as f32;
            f[i + 1] = y as f32;
            f[i + 2] = z as f32;
            f[i + 3..i + V].copy_from_slice(&t[i + 3..i + V]);
            i += V;
        }
        // it goes over the way it leans, or a random way if it stands straight
        let way = if lean > 0.03 { yaw } else { self.rng.range(0.0, std::f64::consts::PI * 2.0) };
        let tris = (t.len() / V / 3) as i64;
        self.make_room(tris);
        self.tris += tris;
        let wx = self.rng.range(0.4, 1.2) * push;
        self.bits.push(Bit {
            tag: self.tag,
            x: mx,
            y: my,
            z: mz,
            t: f,
            r: l / 2.0,
            vx: 0.0,
            vy: 0.0,
            vz: 0.0,
            ay: way,
            ax: lean.max(0.04),
            az: 0.0,
            wy: 0.0,
            wx,
            wz: 0.0,
            age: 0.0,
            life,
            still: false,
            gen: 3,
            parts: None,
            stick: Some(l / 2.0),
            px: None,
            pz: None,
            src: None,
            amt: None,
        });
    }

    /// a toppling stalk, one step: see topple
    fn step_stick(&self, b: &mut Bit, dt: f64, ground: f64) {
        let h = b.stick.unwrap_or(0.0);
        let (sa, ca) = (b.ay.sin(), b.ay.cos());
        if b.px.is_none() {
            // falling until the foot is down
            b.vy -= self.gravity * dt;
            b.y += b.vy * dt;
            b.ax += b.wx * dt;
            let foot = b.y - h * b.ax.cos();
            if foot > ground {
                return;
            }
            b.px = Some(b.x - h * b.ax.sin() * sa);
            b.pz = Some(b.z - h * b.ax.sin() * ca);
            b.vy = 0.0;
        }
        // turning over on the foot like a falling rod: angular speed grows with sin of the angle
        b.wx += ((3.0 * self.gravity) / (4.0 * h)) * b.ax.sin() * dt;
        b.ax += b.wx * dt;
        let flat = std::f64::consts::FRAC_PI_2 - 0.2f64.min(0.02 / h); // a little short of flat: its thickness
        if b.ax >= flat {
            b.ax = flat;
            b.still = true;
            b.wx = 0.0;
        }
        b.x = b.px.unwrap_or(b.x) + h * b.ax.sin() * sa;
        b.z = b.pz.unwrap_or(b.z) + h * b.ax.sin() * ca;
        b.y = ground + h * b.ax.cos() + 0.01;
    }

    /// the lowest point of a bit as it is turned now (sampled, for big lumps)
    fn lowest(b: &Bit) -> f64 {
        let n = b.t.len() / V;
        let step = 1usize.max(n / 400) * V;
        let mut lo = f64::INFINITY;
        let mut i = 0;
        while i < b.t.len() {
            let o = turn(b, b.t[i] as f64, b.t[i + 1] as f64, b.t[i + 2] as f64);
            lo = lo.min(o[1]);
            i += step;
        }
        lo
    }

    /// a lump hits the ground: it becomes its parts, each going on from where it is, a little apart
    fn shatter(&mut self, b: &Bit, out: &mut Vec<Bit>) {
        let parts = b.parts.as_ref().map(|p| p.len()).unwrap_or(0);
        for p in b.parts.iter().flatten() {
            let n = p.len() / V;
            if n == 0 {
                continue;
            }
            let mut w = vec![0.0f32; p.len()];
            let (mut cx, mut cy, mut cz, mut r) = (0.0f64, 0.0f64, 0.0f64, 0.0f64);
            let mut i = 0;
            while i < p.len() {
                let o = turn(b, p[i] as f64, p[i + 1] as f64, p[i + 2] as f64);
                w[i] = o[0] as f32;
                w[i + 1] = o[1] as f32;
                w[i + 2] = o[2] as f32;
                w[i + 3..i + V].copy_from_slice(&p[i + 3..i + V]);
                cx += o[0];
                cy += o[1];
                cz += o[2];
                i += V;
            }
            cx /= n as f64;
            cy /= n as f64;
            cz /= n as f64;
            let mut i = 0;
            while i < w.len() {
                w[i] = (w[i] as f64 - cx) as f32;
                w[i + 1] = (w[i + 1] as f64 - cy) as f32;
                w[i + 2] = (w[i + 2] as f64 - cz) as f32;
                r = r.max((w[i] as f64).abs()).max((w[i + 1] as f64).abs()).max((w[i + 2] as f64).abs());
                i += V;
            }
            // (already turned, so it starts unturned)
            let mut out2 = js_hypot2(cx, cz);
            if out2 == 0.0 {
                out2 = 1.0;
            }
            let rng = &mut self.rng;
            let push = rng.range(0.4, 1.4);
            let vy = rng.range(0.8, 2.2);
            let (wy, wx, wz) = (rng.range(-4.0, 4.0), rng.range(-4.0, 4.0), rng.range(-4.0, 4.0));
            let life = rng.range(3.0, 4.5);
            out.push(Bit {
                tag: b.tag,
                x: b.x + cx,
                y: b.y + cy,
                z: b.z + cz,
                t: w,
                r,
                vx: b.vx * 0.3 + (cx / out2) * push,
                vz: b.vz * 0.3 + (cz / out2) * push,
                vy,
                ay: 0.0,
                ax: 0.0,
                az: 0.0,
                wy,
                wx,
                wz,
                age: 0.0,
                life,
                still: false,
                gen: 1,
                parts: None,
                stick: None,
                px: None,
                pz: None,
                src: b.src.clone(),
                amt: b.amt.map(|a| a / parts as f64),
            });
        }
    }

    fn make_room(&mut self, tris: i64) {
        if self.tris + tris > self.max_tris || self.bits.len() >= self.max_bits {
            // the ones with the least time left give way
            self.bits.sort_by(|a, b| (a.life - a.age).total_cmp(&(b.life - b.age)));
            let mut drop = 0;
            while drop < self.bits.len() && (self.tris + tris > self.max_tris || self.bits.len() - drop >= self.max_bits) {
                self.tris -= self.bits[drop].tris();
                drop += 1;
            }
            self.bits.drain(0..drop);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn fling(&mut self, t: Vec<f32>, x: f64, y: f64, z: f64, from_x: f64, from_z: f64, r: f64, speed: f64, life: Option<f64>) {
        let tris = (t.len() / V / 3) as i64;
        if self.tris + tris > self.max_tris || self.bits.len() >= self.max_bits {
            // the ones with the least time left give way
            self.bits.sort_by(|a, b| (a.life - a.age).total_cmp(&(b.life - b.age)));
            let drop = 120.min(self.bits.len());
            for b in &self.bits[..drop] {
                self.tris -= b.tris();
            }
            self.bits.drain(0..drop);
        }
        let (mut dx, mut dz) = (x - from_x, z - from_z);
        let mut d = js_hypot2(dx, dz);
        if d == 0.0 {
            d = 1.0;
        }
        let rng = &mut self.rng;
        let out = rng.range(0.6, 2.4) * speed;
        dx /= d;
        dz /= d;
        self.tris += tris;
        let vx = dx * out + rng.range(-0.8, 0.8) * speed;
        let vz = dz * out + rng.range(-0.8, 0.8) * speed;
        let vy = rng.range(1.4, 4.2) * speed;
        let (ay, ax, az) = (rng.range(0.0, 6.3), rng.range(0.0, 6.3), rng.range(0.0, 6.3));
        let (wy, wx, wz) = (rng.range(-7.0, 7.0), rng.range(-7.0, 7.0), rng.range(-7.0, 7.0));
        let life = life.unwrap_or_else(|| rng.range(3.2, 5.2));
        self.bits.push(Bit {
            tag: self.tag,
            x,
            y,
            z,
            t,
            r,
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
            gen: 0,
            parts: None,
            stick: None,
            px: None,
            pz: None,
            src: None,
            amt: None,
        });
    }

    /// split a chunk in two across its long side
    fn break_bit(&mut self, b: &Bit, out: &mut Vec<Bit>) -> bool {
        let t: Vec<f64> = b.t.iter().map(|&v| v as f64).collect();
        let mut lo = [f64::INFINITY; 3];
        let mut hi = [f64::NEG_INFINITY; 3];
        let mut i = 0;
        while i < t.len() {
            for a in 0..3 {
                lo[a] = lo[a].min(t[i + a]);
                hi[a] = hi[a].max(t[i + a]);
            }
            i += V;
        }
        let mut axis = 0;
        for a in 1..3 {
            if hi[a] - lo[a] > hi[axis] - lo[axis] {
                axis = a;
            }
        }
        let mid = (lo[axis] + hi[axis]) / 2.0;
        let halves = [clip_to_half(&t, V, axis, mid, true), clip_to_half(&t, V, axis, mid, false)];
        if halves[0].len() < V * 3 || halves[1].len() < V * 3 {
            return false;
        }
        for (i, h) in halves.iter().enumerate() {
            let n = h.len() / V;
            let (mut mx, mut my, mut mz, mut r) = (0.0f64, 0.0f64, 0.0f64, 0.0f64);
            let mut k = 0;
            while k < h.len() {
                mx += h[k];
                my += h[k + 1];
                mz += h[k + 2];
                k += V;
            }
            mx /= n as f64;
            my /= n as f64;
            mz /= n as f64;
            let mut w = vec![0.0f32; h.len()];
            let mut k = 0;
            while k < h.len() {
                w[k] = (h[k] - mx) as f32;
                w[k + 1] = (h[k + 1] - my) as f32;
                w[k + 2] = (h[k + 2] - mz) as f32;
                for c in 3..V {
                    w[k + c] = h[k + c] as f32;
                }
                r = r.max((w[k] as f64).abs()).max((w[k + 1] as f64).abs()).max((w[k + 2] as f64).abs());
                k += V;
            }
            let off = turn(b, mx, my, mz);
            self.tris += (h.len() / V / 3) as i64;
            let sign = if i == 1 { 1.0 } else { -1.0 };
            let rng = &mut self.rng;
            let vx = b.vx + sign * rng.range(0.3, 1.2);
            let vz = b.vz - sign * rng.range(0.3, 1.2);
            let (wy, wx) = (rng.range(-8.0, 8.0), rng.range(-8.0, 8.0));
            let mut nb = b.clone();
            nb.t = w;
            nb.r = r;
            nb.x = b.x + off[0];
            nb.y = b.y + off[1];
            nb.z = b.z + off[2];
            nb.vx = vx;
            nb.vz = vz;
            nb.vy = b.vy.abs() * 0.5;
            nb.wy = wy;
            nb.wx = wx;
            nb.gen = b.gen + 1;
            nb.amt = b.amt.map(|a| a / 2.0);
            out.push(nb);
        }
        true
    }

    pub fn step(&mut self, dt: f64) {
        if dt <= 0.0 {
            return;
        }
        let bits = std::mem::take(&mut self.bits);
        let mut next: Vec<Bit> = Vec::with_capacity(bits.len());
        for mut b in bits {
            b.age += dt;
            if b.age >= b.life {
                self.tris -= b.tris();
                continue;
            }
            if b.stick.is_some_and(|s| s != 0.0) && !b.still {
                let g = (self.ground)(b.x, b.z);
                self.step_stick(&mut b, dt, g);
                next.push(b);
                continue;
            }
            if !b.still {
                b.vy -= self.gravity * dt;
                b.x += b.vx * dt;
                b.y += b.vy * dt;
                b.z += b.vz * dt;
                b.ay += b.wy * dt;
                b.ax += b.wx * dt;
                b.az += b.wz * dt;
                let mut ground = (self.ground)(b.x, b.z);
                let wet = ground < self.water_y;
                if wet {
                    ground = self.water_y - 0.04;
                }
                if b.parts.is_some() {
                    // a lump: it breaks up where its lowest point meets the ground
                    if b.y + Self::lowest(&b) <= ground {
                        self.shatter(&b, &mut next);
                        continue;
                    }
                    next.push(b);
                    continue;
                }
                let low = ground + b.r * 0.6;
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
                        if b.vy.abs() > 2.2 && b.r > 0.05 && b.gen < 3 && b.t.len() / V >= 6 && self.tris < self.max_tris - 600 {
                            let mut halves = Vec::new();
                            if self.break_bit(&b, &mut halves) {
                                self.tris -= b.tris();
                                for mut h in halves {
                                    h.vy = -h.vy;
                                    next.push(h);
                                }
                                continue;
                            }
                        }
                        b.vy = -b.vy * 0.4;
                        b.vx *= 0.65;
                        b.vz *= 0.65;
                        b.wy *= 0.6;
                        b.wx *= 0.6;
                        b.wz *= 0.6;
                    }
                }
            }
            next.push(b);
        }
        self.bits = next;
    }

    /// Every chunk in flight, placed and turned, shrinking as it fades (7 floats a vertex).
    /// (an addition: gathering) Takes the pieces lying still within `reach` of (x, z) and no more than a couple of
    /// metres above or below `y`, and gives each one's tag and how far it reaches from its middle.
    pub fn collect(&mut self, x: f64, y: f64, z: f64, reach: f64) -> Vec<(u8, f64)> {
        let mut got = Vec::new();
        let mut tris = 0i64;
        self.bits.retain(|b| {
            let near = b.still && (b.x - x).hypot(b.z - z) < reach + b.r && (b.y - y).abs() < 2.0 + b.r;
            if near {
                got.push((b.tag, b.r));
                tris += (b.t.len() / V / 3) as i64;
            }
            !near
        });
        self.tris -= tris;
        got
    }

    pub fn mesh(&self) -> Vec<f32> {
        let n: usize = self.bits.iter().map(|b| b.t.len()).sum();
        let mut d = vec![0.0f32; n];
        let mut j = 0;
        for b in &self.bits {
            let left = b.life - b.age;
            let k = if left < 0.8 { (left / 0.8).max(0.0) } else { 1.0 };
            let mut i = 0;
            while i < b.t.len() {
                let o = turn(b, b.t[i] as f64 * k, b.t[i + 1] as f64 * k, b.t[i + 2] as f64 * k);
                d[j] = (b.x + o[0]) as f32;
                d[j + 1] = (b.y + o[1]) as f32;
                d[j + 2] = (b.z + o[2]) as f32;
                d[j + 3..j + V].copy_from_slice(&b.t[i + 3..i + V]);
                j += V;
                i += V;
            }
        }
        d
    }
}
