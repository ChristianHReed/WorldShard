//! The world's things, made with the voxel engine's builders (a port of the Wildgames voxel-engine farm:
//! `farm/farm-scene.ts` and `farm/structures.ts`), following `world-design/voxel-asset-rules.md`.
//!
//! Every model is a list of parts; each part is a plain triangle list with a colour per triangle (sRGB). The
//! game draws a part as its smooth triangles while it is whole and the breakage engine cuts it into grid-sized
//! pieces where it is hit. Units are metres, y is up, a model stands on y = 0 with its front toward +z.

pub mod build;
pub mod farm;
pub mod nature;

/// A point, and an sRGB colour (0..1).
pub type V3 = [f32; 3];
pub type Rgb = [f32; 3];

pub const fn hex(h: u32) -> Rgb {
    [((h >> 16) & 255) as f32 / 255.0, ((h >> 8) & 255) as f32 / 255.0, (h & 255) as f32 / 255.0]
}

/// Small deterministic random numbers (mulberry32, as the TypeScript engine), so a model is the same every run.
pub struct Rand(u32);

impl Rand {
    pub fn new(seed: u32) -> Self {
        Rand(seed)
    }
    pub fn next(&mut self) -> f32 {
        self.0 = self.0.wrapping_add(0x6d2b_79f5);
        let mut t = self.0;
        t = (t ^ (t >> 15)).wrapping_mul(t | 1);
        t ^= t.wrapping_add((t ^ (t >> 7)).wrapping_mul(t | 61));
        ((t ^ (t >> 14)) as f64 / 4_294_967_296.0) as f32
    }
    /// A whole number from 0 to n - 1.
    pub fn below(&mut self, n: usize) -> usize {
        ((self.next() * n as f32) as usize).min(n.saturating_sub(1))
    }
    pub fn pick<T: Copy>(&mut self, v: &[T]) -> T {
        v[self.below(v.len())]
    }
}

/// Value noise, 0..1.
pub fn noise(x: f32, z: f32, seed: f32) -> f32 {
    let h = |i: f32, j: f32| {
        let s = (i * 127.1 + j * 311.7 + seed * 74.7).sin() * 43_758.547;
        s - s.floor()
    };
    let (i, j) = (x.floor(), z.floor());
    let (fx, fz) = (x - i, z - j);
    let (sx, sz) = (fx * fx * (3.0 - 2.0 * fx), fz * fz * (3.0 - 2.0 * fz));
    (h(i, j) * (1.0 - sx) + h(i + 1.0, j) * sx) * (1.0 - sz) + (h(i, j + 1.0) * (1.0 - sx) + h(i + 1.0, j + 1.0) * sx) * sz
}

pub fn shade(c: Rgb, f: f32) -> Rgb {
    [(c[0] * f).min(1.0), (c[1] * f).min(1.0), (c[2] * f).min(1.0)]
}

pub fn mix(a: Rgb, b: Rgb, f: f32) -> Rgb {
    [a[0] + (b[0] - a[0]) * f, a[1] + (b[1] - a[1]) * f, a[2] + (b[2] - a[2]) * f]
}

fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn len(a: V3) -> f32 {
    (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt()
}
pub fn norm(a: V3) -> V3 {
    let l = len(a).max(1e-9);
    [a[0] / l, a[1] / l, a[2] / l]
}
pub fn lerp3(a: V3, b: V3, t: f32) -> V3 {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
}
pub fn add3(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
pub fn scale3(a: V3, f: f32) -> V3 {
    [a[0] * f, a[1] * f, a[2] * f]
}

/// Boxes are pulled in by this much on every side, so a box from 0 to 0.3 m fills exactly three 10 cm cells.
const EPS: f32 = 0.001;

/// Collects triangles (x, y, z, r, g, b per vertex). A quad stays one quad however big it is: the breakage engine
/// samples long triangles as finely as they need, and a thing only turns into small pieces where it is broken.
#[derive(Default, Clone)]
pub struct Tris {
    pub a: Vec<f32>,
}

impl Tris {
    pub fn new() -> Self {
        Tris::default()
    }
    pub fn tri(&mut self, p: V3, q: V3, r: V3, c: Rgb) {
        for v in [p, q, r] {
            self.a.extend_from_slice(&[v[0], v[1], v[2], c[0], c[1], c[2]]);
        }
    }
    /// p0..p3 in order round the quad.
    pub fn quad(&mut self, p0: V3, p1: V3, p2: V3, p3: V3, c: Rgb) {
        self.tri(p0, p1, p2, c);
        self.tri(p0, p2, p3, c);
    }
    /// A box turned any way: middle c, unit axes a, b, n and half sizes h along them.
    pub fn obox(&mut self, c: V3, a: V3, b: V3, n: V3, h: V3, col: Rgb) {
        let p = |i: f32, j: f32, k: f32| -> V3 { [0, 1, 2].map(|x| c[x] + a[x] * h[0] * i + b[x] * h[1] * j + n[x] * h[2] * k) };
        self.quad(p(-1., -1., -1.), p(1., -1., -1.), p(1., 1., -1.), p(-1., 1., -1.), col);
        self.quad(p(-1., -1., 1.), p(1., -1., 1.), p(1., 1., 1.), p(-1., 1., 1.), col);
        self.quad(p(-1., -1., -1.), p(1., -1., -1.), p(1., -1., 1.), p(-1., -1., 1.), col);
        self.quad(p(-1., 1., -1.), p(1., 1., -1.), p(1., 1., 1.), p(-1., 1., 1.), col);
        self.quad(p(-1., -1., -1.), p(-1., 1., -1.), p(-1., 1., 1.), p(-1., -1., 1.), col);
        self.quad(p(1., -1., -1.), p(1., 1., -1.), p(1., 1., 1.), p(1., -1., 1.), col);
    }
    /// A beam of square section `w` from a to b (any direction), its sides squared to the world's up.
    pub fn beam(&mut self, a: V3, b: V3, w: f32, d: f32, col: Rgb) {
        let dir = sub(b, a);
        let l = len(dir);
        if l < 1e-6 {
            return;
        }
        let n = scale3(dir, 1.0 / l);
        let up = if n[1].abs() > 0.95 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] };
        let s = norm(cross(n, up));
        let u = cross(s, n);
        self.obox(lerp3(a, b, 0.5), s, u, n, [w / 2.0 - EPS, d / 2.0 - EPS, l / 2.0], col);
    }
    /// An upright box from (x0, y0, z0) to (x1, y1, z1); `top` colours its top face.
    #[allow(clippy::too_many_arguments)]
    pub fn bx(&mut self, x0: f32, y0: f32, z0: f32, x1: f32, y1: f32, z1: f32, c: Rgb, top: Rgb) {
        let (x0, y0, z0, x1, y1, z1) = (x0.min(x1) + EPS, y0.min(y1) + EPS, z0.min(z1) + EPS, x0.max(x1) - EPS, y0.max(y1) - EPS, z0.max(z1) - EPS);
        self.quad([x0, y1, z0], [x1, y1, z0], [x1, y1, z1], [x0, y1, z1], top);
        self.quad([x0, y0, z0], [x1, y0, z0], [x1, y0, z1], [x0, y0, z1], c);
        self.quad([x0, y0, z0], [x1, y0, z0], [x1, y1, z0], [x0, y1, z0], c);
        self.quad([x0, y0, z1], [x1, y0, z1], [x1, y1, z1], [x0, y1, z1], c);
        self.quad([x0, y0, z0], [x0, y0, z1], [x0, y1, z1], [x0, y1, z0], c);
        self.quad([x1, y0, z0], [x1, y0, z1], [x1, y1, z1], [x1, y1, z0], c);
    }
    /// An ellipsoid turned by `yaw` about y; the colour is picked per facet from (latitude 0..1 from the top,
    /// longitude 0..1). `pole_x` puts the poles on the x axis.
    #[allow(clippy::too_many_arguments)]
    pub fn ellipsoid(&mut self, c: V3, r: V3, yaw: f32, seg: usize, col: &mut dyn FnMut(f32, f32) -> Rgb, pole_x: bool) {
        let nl = (seg >> 1).max(4);
        let (cy, sy) = (yaw.cos(), yaw.sin());
        let p = |i: usize, j: usize| -> V3 {
            let th = i as f32 / nl as f32 * std::f32::consts::PI;
            let ph = j as f32 / seg as f32 * std::f32::consts::TAU;
            let (lx, ly, lz) = if pole_x {
                (r[0] * th.cos(), r[1] * th.sin() * ph.cos(), r[2] * th.sin() * ph.sin())
            } else {
                (r[0] * th.sin() * ph.cos(), r[1] * th.cos(), r[2] * th.sin() * ph.sin())
            };
            [c[0] + lx * cy + lz * sy, c[1] + ly, c[2] - lx * sy + lz * cy]
        };
        for i in 0..nl {
            for j in 0..seg {
                let k = col((i as f32 + 0.5) / nl as f32, (j as f32 + 0.5) / seg as f32);
                self.tri(p(i, j), p(i + 1, j), p(i + 1, j + 1), k);
                self.tri(p(i, j), p(i + 1, j + 1), p(i, j + 1), k);
            }
        }
    }
    /// A lumpy ball: an ellipsoid whose radius wanders by `rough` (0..1) with a seeded noise; colours as above.
    #[allow(clippy::too_many_arguments)]
    pub fn lump(&mut self, c: V3, r: V3, seg: usize, rough: f32, seed: f32, col: &mut dyn FnMut(f32, f32) -> Rgb) {
        let nl = (seg >> 1).max(4);
        let p = |i: usize, j: usize| -> V3 {
            let th = i as f32 / nl as f32 * std::f32::consts::PI;
            let ph = (j % seg) as f32 / seg as f32 * std::f32::consts::TAU;
            let d = [th.sin() * ph.cos(), th.cos(), th.sin() * ph.sin()];
            let k = 1.0 + rough * (noise(d[0] * 1.7 + 3.0, d[2] * 1.7 + d[1] * 1.3 + 3.0, seed) - 0.5) * 2.0;
            [c[0] + d[0] * r[0] * k, c[1] + d[1] * r[1] * k, c[2] + d[2] * r[2] * k]
        };
        for i in 0..nl {
            for j in 0..seg {
                let k = col((i as f32 + 0.5) / nl as f32, (j as f32 + 0.5) / seg as f32);
                self.tri(p(i, j), p(i + 1, j), p(i + 1, j + 1), k);
                self.tri(p(i, j), p(i + 1, j + 1), p(i, j + 1), k);
            }
        }
    }
    /// A cylinder along an axis (0 x, 1 y, 2 z), centred on c.
    #[allow(clippy::too_many_arguments)]
    pub fn cylinder(&mut self, axis: usize, c: V3, r: f32, length: f32, seg: usize, side: Rgb, cap: Rgb) {
        let pt = |t: f32, a: f32, rr: f32| -> V3 {
            let (u, v) = (a.cos() * rr, a.sin() * rr);
            match axis {
                0 => [c[0] + t, c[1] + u, c[2] + v],
                1 => [c[0] + u, c[1] + t, c[2] + v],
                _ => [c[0] + u, c[1] + v, c[2] + t],
            }
        };
        let h = length / 2.0;
        for j in 0..seg {
            let a0 = j as f32 / seg as f32 * std::f32::consts::TAU;
            let a1 = (j + 1) as f32 / seg as f32 * std::f32::consts::TAU;
            self.quad(pt(-h, a0, r), pt(-h, a1, r), pt(h, a1, r), pt(h, a0, r), side);
            self.tri(pt(-h, 0.0, 0.0), pt(-h, a0, r), pt(-h, a1, r), cap);
            self.tri(pt(h, 0.0, 0.0), pt(h, a0, r), pt(h, a1, r), cap);
        }
    }
    /// A tapered tube from a to b (radius ra at a, rb at b), any direction, closed at both ends.
    pub fn tube(&mut self, a: V3, b: V3, ra: f32, rb: f32, seg: usize, c: Rgb) {
        let d = sub(b, a);
        let l = len(d).max(1e-6);
        let w = scale3(d, 1.0 / l);
        let h = if w[1].abs() < 0.9 { [0.0, 1.0, 0.0] } else { [1.0, 0.0, 0.0] };
        let e1 = norm(cross(w, h));
        let e2 = cross(w, e1);
        let ring = |o: V3, r: f32, t: f32| -> V3 { [0, 1, 2].map(|k| o[k] + (t.cos() * e1[k] + t.sin() * e2[k]) * r) };
        for j in 0..seg {
            let t0 = j as f32 / seg as f32 * std::f32::consts::TAU;
            let t1 = (j + 1) as f32 / seg as f32 * std::f32::consts::TAU;
            self.quad(ring(a, ra, t0), ring(a, ra, t1), ring(b, rb, t1), ring(b, rb, t0), c);
            self.tri(a, ring(a, ra, t0), ring(a, ra, t1), c);
            self.tri(b, ring(b, rb, t0), ring(b, rb, t1), c);
        }
    }
    /// A tapered tube with open ends (for stems made of several pieces, where the ends are hidden).
    pub fn tube_open(&mut self, a: V3, b: V3, ra: f32, rb: f32, seg: usize, c: Rgb) {
        let d = sub(b, a);
        let l = len(d).max(1e-6);
        let w = scale3(d, 1.0 / l);
        let h = if w[1].abs() < 0.9 { [0.0, 1.0, 0.0] } else { [1.0, 0.0, 0.0] };
        let e1 = norm(cross(w, h));
        let e2 = cross(w, e1);
        let ring = |o: V3, r: f32, t: f32| -> V3 { [0, 1, 2].map(|k| o[k] + (t.cos() * e1[k] + t.sin() * e2[k]) * r) };
        for j in 0..seg {
            let t0 = j as f32 / seg as f32 * std::f32::consts::TAU;
            let t1 = (j + 1) as f32 / seg as f32 * std::f32::consts::TAU;
            self.quad(ring(a, ra, t0), ring(a, ra, t1), ring(b, rb, t1), ring(b, rb, t0), c);
        }
    }
    /// A thin prism of three sides from a to b (radius ra at a, rb at b), turned by `spin`; a cap at b if asked.
    #[allow(clippy::too_many_arguments)]
    pub fn prism(&mut self, a: V3, b: V3, ra: f32, rb: f32, spin: f32, c: Rgb, cap: bool) {
        let p = |o: V3, rr: f32, k: usize| -> V3 {
            let q = spin + k as f32 * std::f32::consts::TAU / 3.0;
            [o[0] + q.cos() * rr, o[1], o[2] + q.sin() * rr]
        };
        for k in 0..3 {
            let (pa, pb, pc, pd) = (p(a, ra, k), p(a, ra, k + 1), p(b, rb, k + 1), p(b, rb, k));
            self.tri(pa, pb, pc, c);
            self.tri(pa, pc, pd, c);
        }
        if cap {
            self.tri(p(b, rb, 0), p(b, rb, 1), p(b, rb, 2), c);
        }
    }
    /// An upright cone (base at y0); `ragged` gives each spoke's radius as a share of r (1 for a round cone).
    #[allow(clippy::too_many_arguments)]
    pub fn cone(&mut self, cx: f32, y0: f32, cz: f32, r: f32, h: f32, seg: usize, c: Rgb, ragged: &mut dyn FnMut() -> f32) {
        for j in 0..seg {
            let a0 = j as f32 / seg as f32 * std::f32::consts::TAU;
            let a1 = (j + 1) as f32 / seg as f32 * std::f32::consts::TAU;
            let k = ragged();
            let pa = [cx + a0.cos() * r * k, y0, cz + a0.sin() * r * k];
            let pb = [cx + a1.cos() * r * k, y0, cz + a1.sin() * r * k];
            self.tri(pa, pb, [cx, y0 + h, cz], c);
            self.tri(pa, pb, [cx, y0, cz], c);
        }
    }
    /// A flat ring of `n` sides round (cx, cz) at height y, from radius r0 to r1 (a disc when r0 is 0).
    #[allow(clippy::too_many_arguments)]
    pub fn disc(&mut self, cx: f32, y: f32, cz: f32, r0: f32, r1: f32, n: usize, c: Rgb) {
        for j in 0..n {
            let a0 = j as f32 / n as f32 * std::f32::consts::TAU;
            let a1 = (j + 1) as f32 / n as f32 * std::f32::consts::TAU;
            let p = |a: f32, r: f32| [cx + a.cos() * r, y, cz + a.sin() * r];
            if r0 <= 0.0 {
                self.tri([cx, y, cz], p(a1, r1), p(a0, r1), c);
            } else {
                self.quad(p(a0, r0), p(a0, r1), p(a1, r1), p(a1, r0), c);
            }
        }
    }
    /// Appends another builder's triangles, turned by `yaw` about y and moved by `at`.
    pub fn place(&mut self, o: &Tris, at: V3, yaw: f32) {
        let (c, s) = (yaw.cos(), yaw.sin());
        for v in o.a.chunks_exact(6) {
            let (x, z) = (v[0] * c + v[2] * s, -v[0] * s + v[2] * c);
            self.a.extend_from_slice(&[x + at[0], v[1] + at[1], z + at[2], v[3], v[4], v[5]]);
        }
    }
    pub fn triangle_count(&self) -> usize {
        self.a.len() / 18
    }
}

/// One part of a model, ready for drawing and breaking: its triangles (three vertices each), a flat normal per
/// triangle and an sRGB colour per vertex.
#[derive(Default, Clone)]
pub struct PartData {
    /// The material it is drawn with (see `crate::meshgen::MODELS`).
    pub name: &'static str,
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub srgb: Vec<[f32; 3]>,
    pub indices: Vec<u32>,
}

impl PartData {
    pub fn from_tris(name: &'static str, t: &Tris) -> Self {
        let mut p = PartData { name, ..Default::default() };
        for tri in t.a.chunks_exact(18) {
            let v = |k: usize| -> V3 { [tri[k * 6], tri[k * 6 + 1], tri[k * 6 + 2]] };
            let n = cross(sub(v(1), v(0)), sub(v(2), v(0)));
            if len(n) < 1e-12 {
                continue;
            }
            let n = norm(n);
            for k in 0..3 {
                p.indices.push(p.positions.len() as u32);
                p.positions.push(v(k));
                p.normals.push(n);
                p.srgb.push([tri[k * 6 + 3], tri[k * 6 + 4], tri[k * 6 + 5]]);
            }
        }
        p
    }
    /// Highest point (the model's height when it stands on y = 0).
    pub fn top(&self) -> f32 {
        self.positions.iter().fold(0.0f32, |m, p| m.max(p[1]))
    }
}

/// A finished model: its parts, in the order `MODELS` names their materials.
#[derive(Default, Clone)]
pub struct ModelData {
    pub parts: Vec<PartData>,
}

impl ModelData {
    pub fn of(parts: Vec<(&'static str, Tris)>) -> Self {
        ModelData { parts: parts.iter().map(|(n, t)| PartData::from_tris(n, t)).collect() }
    }
    pub fn height(&self) -> f32 {
        self.parts.iter().fold(0.0f32, |m, p| m.max(p.top()))
    }
    pub fn triangle_count(&self) -> usize {
        self.parts.iter().map(|p| p.indices.len() / 3).sum()
    }
}

/// The palette from the asset rules (and the farm), plus the medieval additions (first pass).
pub mod pal {
    use super::{hex, Rgb};
    pub const GRASS_A: Rgb = hex(0x6aa84f);
    pub const SOIL: Rgb = hex(0x6b4a2f);
    pub const FURROW: Rgb = hex(0x553a24);
    pub const PATH: Rgb = hex(0xa4895f);
    pub const GRAVEL: Rgb = hex(0x9a9384);
    pub const STONE: Rgb = hex(0x8a8680);
    pub const ROOF_A: Rgb = hex(0x8e2f25);
    pub const ROOF_B: Rgb = hex(0x7a271f);
    pub const GLASS: Rgb = hex(0x2c4a6b);
    pub const SHUTTER: Rgb = hex(0x2f5e3a);
    pub const DOOR: Rgb = hex(0x6e4428);
    pub const WOOD: Rgb = hex(0x9c7046);
    pub const WOOD_DARK: Rgb = hex(0x6d4c30);
    pub const TRUNK: Rgb = hex(0x6b4a2e);
    pub const OAK_A: Rgb = hex(0x4f8f3a);
    pub const OAK_B: Rgb = hex(0x3f7a30);
    pub const OAK_C: Rgb = hex(0x6aa646);
    pub const OAK_D: Rgb = hex(0x5c9c3c);
    pub const BIRCH: Rgb = hex(0xece8dc);
    pub const BIRCH_MARK: Rgb = hex(0x2b2b2b);
    pub const BIRCH_GREY: Rgb = hex(0xbdb9ad);
    pub const BIRCH_LEAF_A: Rgb = hex(0x97bf4e);
    pub const BIRCH_LEAF_B: Rgb = hex(0xb4c85a);
    pub const BIRCH_LEAF_C: Rgb = hex(0x78a944);
    pub const BIRCH_GOLD: Rgb = hex(0xd6b847);
    pub const SPRUCE_A: Rgb = hex(0x22472c);
    pub const SPRUCE_B: Rgb = hex(0x2b5634);
    pub const SPRUCE_C: Rgb = hex(0x1b3a25);
    pub const SPRUCE_TIP: Rgb = hex(0x3b6a3a);
    pub const STALK: Rgb = hex(0xb9a04a);
    pub const STALK_LOW: Rgb = hex(0x8e8a3e);
    pub const HEAD_A: Rgb = hex(0xe3bb4f);
    pub const HEAD_B: Rgb = hex(0xd3a53a);
    pub const HEAD_C: Rgb = hex(0xefd27c);
    pub const HEAD_D: Rgb = hex(0xc99a36);
    pub const HEAD_GREEN: Rgb = hex(0xb8b35a);
    pub const VINE: Rgb = hex(0x3f7d2b);
    pub const LEAF_A: Rgb = hex(0x4e9a34);
    pub const LEAF_B: Rgb = hex(0x3b7f28);
    pub const MELON_DARK: Rgb = hex(0x285a1c);
    pub const MELON_LIGHT: Rgb = hex(0x77a84d);
    pub const FLOWER: Rgb = hex(0xf2d43a);
    pub const HAY: Rgb = hex(0xd9b54c);
    pub const HAY_END: Rgb = hex(0xc49a35);
    pub const STRAW_A: Rgb = hex(0xe6c766);
    pub const STRAW_B: Rgb = hex(0xb88f37);
    pub const TUFT_A: Rgb = hex(0x5fa03c);
    pub const TUFT_B: Rgb = hex(0x4c8c33);
    pub const TUFT_C: Rgb = hex(0x7ab44d);
    pub const TUFT_D: Rgb = hex(0x93c25c);
    pub const DAISY: Rgb = hex(0xf5f2e6);
    pub const BUTTERCUP: Rgb = hex(0xf3cd30);
    pub const CLOVER: Rgb = hex(0xa46fd2);
    pub const POPPY: Rgb = hex(0xd9412c);
    pub const CORNFLOWER: Rgb = hex(0x5b7ddb);
    pub const PINK: Rgb = hex(0xe98bb6);
    pub const EYE: Rgb = hex(0xf0b51e);
    pub const EYE_DARK: Rgb = hex(0x3d2c1c);
    // medieval timber and stone (first pass)
    pub const OAK_BEAM: Rgb = hex(0x4a3524);
    pub const PLASTER: Rgb = hex(0xe8dcc0);
    pub const PLASTER_B: Rgb = hex(0xd9c9a3);
    pub const ASHLAR: Rgb = hex(0x9a948a);
    pub const ASHLAR_B: Rgb = hex(0x857f76);
    pub const MORTAR: Rgb = hex(0x6c675f);
    pub const SHINGLE: Rgb = hex(0x6f5a43);
    pub const SHINGLE_B: Rgb = hex(0x5d4a37);
    pub const TILE: Rgb = hex(0xa4553a);
    pub const TILE_B: Rgb = hex(0x8c4630);
    pub const SLATE: Rgb = hex(0x4f5560);
    pub const SLATE_B: Rgb = hex(0x434852);
    pub const THATCH: Rgb = hex(0xb89a5a);
    pub const THATCH_B: Rgb = hex(0x9e8048);
    pub const IRON: Rgb = hex(0x3a3a3d);
    pub const BARK_GREY: Rgb = hex(0x7d776c);
    pub const BARK_DARK: Rgb = hex(0x4b3a2b);
    pub const MOSS: Rgb = hex(0x5f7a3a);
    pub const ROCK_A: Rgb = hex(0x8b877e);
    pub const ROCK_B: Rgb = hex(0x77736b);
    pub const ROCK_C: Rgb = hex(0x9c978c);
    pub const LICHEN: Rgb = hex(0xa3a46a);
    pub const CABBAGE: Rgb = hex(0x7fa85e);
    pub const CABBAGE_B: Rgb = hex(0x5e8a45);
}

#[cfg(test)]
mod tests {
    use crate::meshgen::{model_data, MODELS};

    #[test]
    fn every_model_builds_with_its_parts() {
        let mut report = Vec::new();
        for (m, info) in MODELS.iter().enumerate() {
            let d = model_data(m as u16);
            let names: Vec<&str> = d.parts.iter().map(|p| p.name).collect();
            assert_eq!(names, info.parts, "{}: parts", info.name);
            assert!(d.triangle_count() > 0, "{} is empty", info.name);
            for p in &d.parts {
                assert!(!p.indices.is_empty(), "{}: part {} is empty", info.name, p.name);
                assert!(p.positions.iter().all(|q| q.iter().all(|v| v.is_finite())), "{}: bad point", info.name);
            }
            let h = d.height();
            report.push(format!("{:<20} {:>7} tris  {:>6.2} m (table {:.2})", info.name, d.triangle_count(), h, info.height));
        }
        println!("{}", report.join("\n"));
    }

    #[test]
    fn heights_match_the_table() {
        for (m, info) in MODELS.iter().enumerate() {
            let h = model_data(m as u16).height();
            assert!((h - info.height).abs() <= 0.15 * info.height.max(0.3), "{}: built {:.2} m, table says {:.2}", info.name, h, info.height);
        }
    }
}

#[cfg(test)]
mod export {
    use crate::meshgen::{farm_things, model_data, MODELS};
    use std::io::Write;

    fn put(out: &mut Vec<f32>, d: &super::ModelData, at: [f32; 3], rot: f32, scale: f32) {
        let (c, s) = (rot.cos(), rot.sin());
        for p in &d.parts {
            for (i, q) in p.positions.iter().enumerate() {
                let (x, y, z) = (q[0] * scale, q[1] * scale, q[2] * scale);
                out.extend_from_slice(&[x * c + z * s + at[0], y + at[1], -x * s + z * c + at[2]]);
                out.extend_from_slice(&p.srgb[i]);
            }
        }
    }

    /// Writes every model's triangles (and the farm laid out) for tools/render_models.py to draw.
    #[test]
    #[ignore]
    fn export_models() {
        std::fs::create_dir_all("/tmp/models").unwrap();
        let save = |name: &str, v: &[f32]| {
            let mut f = std::fs::File::create(format!("/tmp/models/{name}.bin")).unwrap();
            for x in v {
                f.write_all(&x.to_le_bytes()).unwrap();
            }
        };
        for (m, info) in MODELS.iter().enumerate() {
            let mut v = Vec::new();
            put(&mut v, &model_data(m as u16), [0.0; 3], 0.0, 1.0);
            save(info.name, &v);
        }
        let (fx, fz) = crate::models::farm::AT;
        let mut v = Vec::new();
        let mut cache = std::collections::HashMap::new();
        for (x, z, rot, scale, m) in farm_things(true) {
            let d = cache.entry(m).or_insert_with(|| model_data(m));
            put(&mut v, d, [(x - fx) as f32, 0.0, (z - fz) as f32], rot, scale);
        }
        save("_farm", &v);
        println!("farm_y {:.2}", crate::world::Terrain::new().farm_y);
    }
}

#[cfg(test)]
mod farm_cost {
    #[test]
    #[ignore]
    fn farm_triangles() {
        use crate::meshgen::{farm_things, model_data, MODELS};
        for fine in [true, false] {
            let mut by: std::collections::BTreeMap<&str, (usize, usize)> = Default::default();
            let mut cache = std::collections::HashMap::new();
            for (_, _, _, _, m) in farm_things(fine) {
                if !fine && crate::meshgen::blades_only_fine(m) {
                    continue;
                }
                let n = *cache.entry(m).or_insert_with(|| model_data(m).triangle_count());
                let k = MODELS[m as usize].name.split('_').next().unwrap();
                let e = by.entry(k).or_default();
                e.0 += 1;
                e.1 += n;
            }
            let total: usize = by.values().map(|v| v.1).sum();
            println!("fine {fine}: {total} triangles: {by:?}");
        }
    }
}
