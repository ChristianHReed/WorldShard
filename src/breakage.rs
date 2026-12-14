//! Breaking the world's things (trees, rocks, plants) with the voxel engine: the engine-independent part.
//!
//! A kind of thing (a model) becomes a [`Shell`] once, from its parts' triangles: each vertex carries its
//! texture coordinates, which part it belongs to and its normal, so the broken thing is drawn with the same
//! textures and shading as the whole one ("smooth until broken"). Each triangle's colour (used for the flat
//! faces that close a cut, and for flying pieces) comes from its texture where it is, times the material tint.
//! The game picks a thing with [`ray_hit`], knocks a ball out of it, and draws [`broken_meshes`].

use crate::meshgen::MeshData;
use crate::voxel::shell::{shell_of, to_local, Breakable, Place, Shell};

/// Extra floats a vertex carries through the cuts: u, v, part, nx, ny, nz.
pub const EXTRA: usize = 6;
/// Floats a vertex in a prop shell: x, y, z, r, g, b, a and the extras.
pub const STRIDE: usize = 7 + EXTRA;

/// A small copy of a texture, for the colour of each triangle (sRGB bytes, RGBA).
#[derive(Clone, Debug)]
pub struct TexSample {
    pub w: usize,
    pub h: usize,
    pub rgba: Vec<u8>,
    /// the average colour of its solid (not cut-out) pixels, 0..1
    pub avg: [f32; 3],
}

impl TexSample {
    /// Shrinks an RGBA image (sRGB bytes, `w` x `h`) to at most `n` x `n` by averaging blocks.
    pub fn from_rgba(data: &[u8], w: usize, h: usize, n: usize) -> TexSample {
        let (sw, sh) = (w.clamp(1, n), h.clamp(1, n));
        let mut rgba = vec![0u8; sw * sh * 4];
        let mut tot = [0f64; 3];
        let mut cnt = 0f64;
        for y in 0..sh {
            for x in 0..sw {
                let (x0, x1) = (x * w / sw, ((x + 1) * w / sw).max(x * w / sw + 1));
                let (y0, y1) = (y * h / sh, ((y + 1) * h / sh).max(y * h / sh + 1));
                let mut s = [0u32; 4];
                let mut solid = [0u32; 3];
                let mut ns = 0u32;
                let mut n = 0u32;
                for yy in y0..y1.min(h) {
                    for xx in x0..x1.min(w) {
                        let p = &data[(yy * w + xx) * 4..(yy * w + xx) * 4 + 4];
                        for c in 0..4 {
                            s[c] += p[c] as u32;
                        }
                        if p[3] >= 128 {
                            for c in 0..3 {
                                solid[c] += p[c] as u32;
                            }
                            ns += 1;
                        }
                        n += 1;
                    }
                }
                let n = n.max(1);
                let o = (y * sw + x) * 4;
                // a block's colour is its solid pixels' colour (cut-out pixels carry junk colours)
                for c in 0..3 {
                    rgba[o + c] = if ns > 0 { (solid[c] / ns) as u8 } else { (s[c] / n) as u8 };
                }
                rgba[o + 3] = (s[3] / n) as u8;
                if ns > 0 {
                    for c in 0..3 {
                        tot[c] += solid[c] as f64;
                    }
                    cnt += ns as f64;
                }
            }
        }
        let avg = if cnt > 0.0 { [0, 1, 2].map(|c| (tot[c] / cnt / 255.0) as f32) } else { [0.5; 3] };
        TexSample { w: sw, h: sh, rgba, avg }
    }

    /// The colour at texture coordinates (repeating), 0..1; where the texture is cut out, its average colour.
    pub fn colour(&self, uv: [f32; 2]) -> [f32; 3] {
        let fx = uv[0] - uv[0].floor();
        let fy = uv[1] - uv[1].floor();
        let x = ((fx * self.w as f32) as usize).min(self.w - 1);
        let y = ((fy * self.h as f32) as usize).min(self.h - 1);
        let p = &self.rgba[(y * self.w + x) * 4..(y * self.w + x) * 4 + 4];
        if p[3] < 128 {
            return self.avg;
        }
        [p[0] as f32 / 255.0, p[1] as f32 / 255.0, p[2] as f32 / 255.0]
    }
}

/// One part of a model (a primitive: bark, leaves, a wall...), as the game loaded it.
pub struct PartMesh<'a> {
    pub positions: &'a [[f32; 3]],
    pub normals: Option<&'a [[f32; 3]]>,
    pub uvs: Option<&'a [[f32; 2]]>,
    pub indices: &'a [u32],
    /// the material's colour (0..1, sRGB), multiplied with the texture
    pub tint: [f32; 3],
    pub tex: Option<&'a TexSample>,
    /// sRGB colour per vertex (models made with `crate::models`), used in place of a texture
    pub colors: Option<&'a [[f32; 3]]>,
}

/// A model's triangles in the shell's input format: x, y, z, r, g, b, u, v, part, nx, ny, nz a vertex.
pub fn prop_triangles(parts: &[PartMesh]) -> Vec<f64> {
    let mut out = Vec::new();
    for (pi, p) in parts.iter().enumerate() {
        for tri in p.indices.chunks_exact(3) {
            let ix = [tri[0] as usize, tri[1] as usize, tri[2] as usize];
            if ix.iter().any(|&i| i >= p.positions.len()) {
                continue;
            }
            let uv = |i: usize| p.uvs.and_then(|u| u.get(i).copied()).unwrap_or([0.0, 0.0]);
            let mid = [
                (uv(ix[0])[0] + uv(ix[1])[0] + uv(ix[2])[0]) / 3.0,
                (uv(ix[0])[1] + uv(ix[1])[1] + uv(ix[2])[1]) / 3.0,
            ];
            let tex = match p.colors {
                Some(c) if ix.iter().all(|&i| i < c.len()) => [0, 1, 2].map(|k| (c[ix[0]][k] + c[ix[1]][k] + c[ix[2]][k]) / 3.0),
                _ => p.tex.map_or([1.0; 3], |t| t.colour(mid)),
            };
            // (rounded to 1/32: textures give hundreds of colours, and the engine keeps 255)
            let col = [0, 1, 2].map(|c| ((tex[c] * p.tint[c]).clamp(0.0, 1.0) as f64 * 32.0).round() / 32.0);
            // a flat normal, for parts without their own
            let (a, b, c) = (p.positions[ix[0]], p.positions[ix[1]], p.positions[ix[2]]);
            let u = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
            let v = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
            let flat = normalize([u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]]);
            for &i in &ix {
                let q = p.positions[i];
                let n = p.normals.and_then(|n| n.get(i).copied()).unwrap_or(flat);
                let t = uv(i);
                out.extend_from_slice(&[q[0] as f64, q[1] as f64, q[2] as f64, col[0], col[1], col[2]]);
                out.extend_from_slice(&[t[0] as f64, t[1] as f64, pi as f64, n[0] as f64, n[1] as f64, n[2] as f64]);
            }
        }
    }
    out
}

/// The smallest piece a model breaks into (in its own units): about a fortieth of its height, from 8 to 30 cm.
pub fn smin_for(height: f32) -> f64 {
    (height as f64 / 40.0).clamp(0.08, 0.3)
}

/// A model as a shell, ready to break.
pub fn prop_shell(parts: &[PartMesh], smin: f64) -> Shell {
    shell_of(&prop_triangles(parts), EXTRA, smin, None, None)
}

fn normalize(v: [f32; 3]) -> [f32; 3] {
    let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if l > 1e-12 {
        [v[0] / l, v[1] / l, v[2] / l]
    } else {
        [0.0, 1.0, 0.0]
    }
}

/// sRGB (0..1) to linear light, for vertex colours.
pub fn srgb_to_linear(c: f32) -> f32 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn flat_normal(t: &[f32], st: usize) -> [f32; 3] {
    let (a, b, c) = (&t[0..3], &t[st..st + 3], &t[st * 2..st * 2 + 3]);
    let u = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
    let v = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
    normalize([u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]])
}

/// What to draw for a broken thing, in its own space: each part's surface (with its texture coordinates and
/// normals, for the part's own material) and the caps that close the cuts (flat, coloured, with flat normals).
pub fn broken_meshes(pieces: &[f32], caps: &[f32], nparts: usize) -> (Vec<MeshData>, MeshData) {
    let st = STRIDE;
    let mut parts: Vec<MeshData> = (0..nparts).map(|_| MeshData::default()).collect();
    for t in pieces.chunks_exact(st * 3) {
        let pi = t[9].round();
        if pi < 0.0 || pi as usize >= nparts {
            continue;
        }
        let m = &mut parts[pi as usize];
        let flat = flat_normal(t, st);
        for v in t.chunks_exact(st) {
            m.indices.push(m.positions.len() as u32);
            m.positions.push([v[0], v[1], v[2]]);
            let n = [v[10], v[11], v[12]];
            let l = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
            m.normals.push(if l > 1e-6 { [n[0] / l, n[1] / l, n[2] / l] } else { flat });
            m.uvs.push([v[7], v[8]]);
            m.colors.push([srgb_to_linear(v[3]), srgb_to_linear(v[4]), srgb_to_linear(v[5]), 1.0]);
        }
    }
    let mut cap = MeshData::default();
    for t in caps.chunks_exact(st * 3) {
        let n = flat_normal(t, st);
        for v in t.chunks_exact(st) {
            cap.indices.push(cap.positions.len() as u32);
            cap.positions.push([v[0], v[1], v[2]]);
            cap.normals.push(n);
            cap.colors.push([srgb_to_linear(v[3]), srgb_to_linear(v[4]), srgb_to_linear(v[5]), 1.0]);
        }
    }
    (parts, cap)
}

/// Flying pieces (7 floats a vertex) as one mesh with flat normals and vertex colours.
pub fn debris_mesh(t7: &[f32]) -> MeshData {
    let mut m = MeshData::default();
    for t in t7.chunks_exact(21) {
        let n = flat_normal(t, 7);
        for v in t.chunks_exact(7) {
            m.indices.push(m.positions.len() as u32);
            m.positions.push([v[0], v[1], v[2]]);
            m.normals.push(n);
            m.colors.push([srgb_to_linear(v[3]), srgb_to_linear(v[4]), srgb_to_linear(v[5]), 1.0]);
        }
    }
    m
}

/// Where a ray (world space, `dir` a unit vector) first meets what is left of a thing, within `reach` metres:
/// the distance along the ray and the point in the thing's own space. It steps through the thing's bounds a
/// half of its smallest piece at a time, asking the engine whether stuff is still there.
pub fn ray_hit(b: &Breakable, at: &Place, from: [f64; 3], dir: [f64; 3], reach: f64) -> Option<(f64, [f64; 3])> {
    let sh = &b.shell;
    let s = at.scale;
    let o = to_local(at, from[0], from[1], from[2]);
    let (c, sn) = (at.yaw.cos(), at.yaw.sin());
    let d = [(dir[0] * c - dir[2] * sn) / s, dir[1] / s, (dir[0] * sn + dir[2] * c) / s];
    // the ray's span inside the thing's bounds (a smallest piece of margin all round)
    let (mut t0, mut t1) = (0.0f64, reach);
    for a in 0..3 {
        let (lo, hi) = (sh.lo[a] - sh.smin, sh.hi[a] + sh.smin);
        if d[a].abs() < 1e-12 {
            if o[a] < lo || o[a] > hi {
                return None;
            }
            continue;
        }
        let (mut ta, mut tb) = ((lo - o[a]) / d[a], (hi - o[a]) / d[a]);
        if ta > tb {
            std::mem::swap(&mut ta, &mut tb);
        }
        t0 = t0.max(ta);
        t1 = t1.min(tb);
        if t0 > t1 {
            return None;
        }
    }
    let step = sh.smin * 0.5 * s;
    let mut t = t0;
    while t <= t1 {
        let p = [o[0] + d[0] * t, o[1] + d[1] * t, o[2] + d[2] * t];
        if b.stuff_near(p[0], p[1], p[2], sh.smin * 0.5) == 1 {
            return Some((t, p));
        }
        t += step;
    }
    None
}

/// Ground heights on a small square grid around a point, so flying pieces can land without asking the whole
/// world (bilinear between samples; clamped at the edges).
#[derive(Clone, Debug)]
pub struct HeightGrid {
    pub x0: f64,
    pub z0: f64,
    pub step: f64,
    pub n: usize,
    pub h: Vec<f32>,
}

impl HeightGrid {
    /// `n` x `n` samples `step` apart, centred on (cx, cz); heights from `f`, less `base`.
    pub fn new(cx: f64, cz: f64, n: usize, step: f64, base: f64, f: impl Fn(f64, f64) -> f64) -> Self {
        let half = (n - 1) as f64 * step / 2.0;
        let (x0, z0) = (cx - half, cz - half);
        let mut h = Vec::with_capacity(n * n);
        for j in 0..n {
            for i in 0..n {
                h.push((f(x0 + i as f64 * step, z0 + j as f64 * step) - base) as f32);
            }
        }
        HeightGrid { x0, z0, step, n, h }
    }

    /// The height at (x, z), in the same frame as `new`'s heights (less `base`).
    pub fn height(&self, x: f64, z: f64) -> f64 {
        let fx = ((x - self.x0) / self.step).clamp(0.0, (self.n - 1) as f64);
        let fz = ((z - self.z0) / self.step).clamp(0.0, (self.n - 1) as f64);
        let (i, j) = ((fx as usize).min(self.n - 2), (fz as usize).min(self.n - 2));
        let (u, v) = (fx - i as f64, fz - j as f64);
        let at = |i: usize, j: usize| self.h[j * self.n + i] as f64;
        let a = at(i, j) * (1.0 - u) + at(i + 1, j) * u;
        let b = at(i, j + 1) * (1.0 - u) + at(i + 1, j + 1) * u;
        a * (1.0 - v) + b * v
    }
}

// ── dug ground ──

/// How far a dug patch goes below its lowest corner (metres).
pub const PATCH_DEPTH: f64 = 3.0;
/// The smallest piece of dug ground (metres).
pub const PATCH_SMIN: f64 = 0.25;

/// Where patches are counted from: the terrain's root corner before 2026-12-13 (on the same 8 m grid as now), so
/// the patches in saves keep their numbers.
const PATCH_ORIGIN: f64 = -16_777_216.0;

/// Which patch of ground a point is in. Patches are the finest terrain cells (8 m), so a patch is cut from the
/// same two triangles the ground is drawn with there, and looks exactly like the ground round it.
pub fn patch_of(x: f64, z: f64) -> (i64, i64) {
    let (cell, o) = (crate::meshgen::finest_cell(), PATCH_ORIGIN);
    (((x - o) / cell).floor() as i64, ((z - o) / cell).floor() as i64)
}

/// A patch's corner (smallest x and z) in world metres, and its side.
pub fn patch_corner(p: (i64, i64)) -> (f64, f64, f64) {
    let (cell, o) = (crate::meshgen::finest_cell(), PATCH_ORIGIN);
    (o + p.0 as f64 * cell, o + p.1 as f64 * cell, cell)
}

/// Linear light to sRGB (0..1).
pub fn linear_to_srgb(c: f32) -> f32 {
    if c <= 0.003_130_8 {
        c * 12.92
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    }
}

/// What the ground is made of under its surface (sRGB 0..1), as a first pass: rock in rocky places, the
/// canyon and the heights; sand where it is sandy; else brown soil.
pub fn soil_colour(s: &crate::world::Sample) -> [f64; 3] {
    if s.canyon || s.rock >= 0.5 || s.h > 4200.0 * crate::world::S {
        [0.47, 0.44, 0.40]
    } else if s.sand > 0.5 {
        [0.72, 0.62, 0.45]
    } else {
        [0.40, 0.29, 0.19]
    }
}

/// A patch of ground as a breakable shell, in its own frame: x and z from its corner, y from `PATCH_DEPTH`
/// below its lowest corner (`at` places it). The top is the terrain's two triangles with their colours,
/// normals and ground detail; the sides and bottom close it (hidden until a hole reaches them), and its
/// inside is soil.
pub fn ground_patch(t: &crate::world::Terrain, p: (i64, i64)) -> (Shell, Place) {
    use crate::meshgen::ground_look;
    let (x0, z0, cell) = patch_corner(p);
    let h = |x: f64, z: f64| t.height(x, z);
    let corner = |i: f64, j: f64| {
        let (x, z) = (x0 + i * cell, z0 + j * cell);
        let s = t.sample(x, z);
        let (n, c, uv) = ground_look(&s, h(x - cell, z), h(x + cell, z), h(x, z - cell), h(x, z + cell), cell);
        (s.h, n, c, uv)
    };
    let cs = [corner(0.0, 0.0), corner(1.0, 0.0), corner(0.0, 1.0), corner(1.0, 1.0)];
    let base = cs.iter().map(|c| c.0).fold(f64::INFINITY, f64::min) - PATCH_DEPTH;
    let pos = [[0.0, cs[0].0 - base, 0.0], [cell, cs[1].0 - base, 0.0], [0.0, cs[2].0 - base, cell], [cell, cs[3].0 - base, cell]];
    let mid = t.sample(x0 + cell / 2.0, z0 + cell / 2.0);
    let soil = soil_colour(&mid);
    let mut tris = Vec::new();
    let mut hid = Vec::new();
    // the top: (a, c, b) and (b, c, d), as the terrain chunks draw it
    for tri in [[0usize, 2, 1], [1, 2, 3]] {
        for k in tri {
            let (_, n, c, uv) = cs[k];
            let q = pos[k];
            let srgb = [linear_to_srgb(c[0]), linear_to_srgb(c[1]), linear_to_srgb(c[2])];
            tris.extend_from_slice(&[q[0], q[1], q[2], srgb[0] as f64, srgb[1] as f64, srgb[2] as f64]);
            tris.extend_from_slice(&[uv[0] as f64, uv[1] as f64, 0.0, n[0] as f64, n[1] as f64, n[2] as f64]);
        }
        hid.push(0u8);
    }
    // the sides and the bottom (part 1), facing out
    let mut quad = |a: [f64; 3], b: [f64; 3], c: [f64; 3], d: [f64; 3], n: [f64; 3]| {
        for q in [a, b, c, a, c, d] {
            tris.extend_from_slice(&[q[0], q[1], q[2], soil[0], soil[1], soil[2], 0.0, 0.0, 1.0, n[0], n[1], n[2]]);
        }
        hid.extend_from_slice(&[1, 1]);
    };
    let low = |q: [f64; 3]| [q[0], 0.0, q[2]];
    let [a, b, c, d] = pos;
    quad(a, b, low(b), low(a), [0.0, 0.0, -1.0]);
    quad(d, c, low(c), low(d), [0.0, 0.0, 1.0]);
    quad(c, a, low(a), low(c), [-1.0, 0.0, 0.0]);
    quad(b, d, low(d), low(b), [1.0, 0.0, 0.0]);
    quad(low(a), low(b), low(d), low(c), [0.0, -1.0, 0.0]);
    let mut shell = shell_of(&tris, EXTRA, PATCH_SMIN, None, Some(&hid));
    // its inside: everything under the two triangles, the top layer the ground's colour, soil below
    let top = [0, 1, 2, 3].map(|k| {
        let c = cs[k].2;
        [linear_to_srgb(c[0]) as f64, linear_to_srgb(c[1]) as f64, linear_to_srgb(c[2]) as f64]
    });
    shell.field = Some(crate::voxel::shell::Field { h: [pos[0][1], pos[1][1], pos[2][1], pos[3][1]], side: cell, top, soil });
    (shell, Place { x: x0, y: base, z: z0, yaw: 0.0, scale: 1.0 })
}

/// A dug patch's meshes, in its own frame: the ground still on top (for the terrain's own material: colours
/// as linear light, its ground detail in uv) and everything flat (the cut faces and any side or bottom a hole
/// shows), coloured.
pub fn patch_meshes(pieces: &[f32], caps: &[f32]) -> (MeshData, MeshData) {
    let st = STRIDE;
    let mut top = MeshData::default();
    let mut flat = MeshData::default();
    for t in pieces.chunks_exact(st * 3).chain(caps.chunks_exact(st * 3)) {
        let n = flat_normal(t, st);
        let ground = t[9].round() == 0.0;
        let m = if ground { &mut top } else { &mut flat };
        for v in t.chunks_exact(st) {
            m.indices.push(m.positions.len() as u32);
            m.positions.push([v[0], v[1], v[2]]);
            m.colors.push([srgb_to_linear(v[3]), srgb_to_linear(v[4]), srgb_to_linear(v[5]), 1.0]);
            if ground {
                let q = [v[10], v[11], v[12]];
                let l = (q[0] * q[0] + q[1] * q[1] + q[2] * q[2]).sqrt();
                m.normals.push(if l > 1e-6 { [q[0] / l, q[1] / l, q[2] / l] } else { n });
                m.uvs.push([v[7], v[8]]);
            } else {
                m.normals.push(n);
            }
        }
    }
    (top, flat)
}

/// Where to stand in a dug patch: the top of what is left in the column at (x, z), scanning down from
/// `from_y` (world metres; the ground's own height if the column is whole there). None where the column is
/// dug out to the patch's bottom.
pub fn patch_ground(b: &Breakable, at: &Place, x: f64, z: f64, from_y: f64) -> Option<f64> {
    let (lx, lz) = (x - at.x, z - at.z);
    let sm = b.shell.smin;
    let step = sm / 3.0;
    let mut y = from_y - at.y;
    if b.holds(lx, y - 0.02, lz) && b.stuff_near(lx, y - step * 0.5, lz, step * 0.4) == 1 {
        return Some(from_y);
    }
    while y > 0.0 {
        y -= step;
        if b.stuff_near(lx, y, lz, step * 0.4) == 1 {
            return Some(at.y + y + step * 0.5);
        }
    }
    None
}

/// Step along a ray (world space, unit `dir`) until `solid` says a point is inside something: the distance and
/// the point. `step` sets how finely it looks.
pub fn march(from: [f64; 3], dir: [f64; 3], reach: f64, step: f64, solid: impl Fn([f64; 3]) -> bool) -> Option<(f64, [f64; 3])> {
    let mut t = 0.0;
    while t <= reach {
        let p = [from[0] + dir[0] * t, from[1] + dir[1] * t, from[2] + dir[2] * t];
        if solid(p) {
            return Some((t, p));
        }
        t += step;
    }
    None
}

// ---------------------------------------------------------------------------------------------------------------
// Gathering and tools (first pass, 2026-12-08)
// ---------------------------------------------------------------------------------------------------------------

/// What a thing is made of, for gathering (the save keeps wood, stone and soil in that order).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stuff {
    Wood = 0,
    Stone = 1,
    Soil = 2,
}

impl Stuff {
    pub const ALL: [Stuff; 3] = [Stuff::Wood, Stuff::Stone, Stuff::Soil];
    pub fn name(self) -> &'static str {
        ["Wood", "Stone", "Soil"][self as usize]
    }
    /// From a flying piece's tag (1 + the stuff; 0 is untagged).
    pub fn from_tag(tag: u8) -> Option<Stuff> {
        Stuff::ALL.get((tag as usize).checked_sub(1)?).copied()
    }
    pub fn tag(self) -> u8 {
        self as u8 + 1
    }
}

/// The tools to hand. Until there is crafting the player starts with all three.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Tool {
    #[default]
    Hands,
    Axe,
    Pick,
    Shovel,
}

impl Tool {
    pub const ALL: [Tool; 4] = [Tool::Hands, Tool::Axe, Tool::Pick, Tool::Shovel];
    pub fn name(self) -> &'static str {
        ["Hands", "Axe", "Pick", "Shovel"][self as usize]
    }
    /// What it is made for.
    pub fn best_for(self) -> Option<Stuff> {
        match self {
            Tool::Hands => None,
            Tool::Axe => Some(Stuff::Wood),
            Tool::Pick => Some(Stuff::Stone),
            Tool::Shovel => Some(Stuff::Soil),
        }
    }
    /// The next one along (the Tool button cycles through them).
    pub fn next(self) -> Tool {
        Tool::ALL[(self as usize + 1) % Tool::ALL.len()]
    }
}

/// How big a blow is, as a share of a full one: the right tool full size, another tool a little less, bare
/// hands much less (so hands work, and tools are faster).
pub fn blow_scale(tool: Tool, stuff: Stuff) -> f64 {
    match tool.best_for() {
        None => 0.6,
        Some(s) if s == stuff => 1.0,
        Some(_) => 0.8,
    }
}

/// Litres of stuff in a piece that reaches `r` metres from its middle: a rough guess, a third of the cube round
/// it, and at least one.
pub fn piece_litres(r: f64) -> u64 {
    ((2.0 * r).powi(3) * 0.33 * 1000.0).round().max(1.0) as u64
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::voxel::shell::{prepare, Breakable};
    use std::sync::Arc;

    /// a box part with outward normals and uv = (x, z)
    fn box_part(x0: f32, y0: f32, z0: f32, x1: f32, y1: f32, z1: f32) -> (Vec<[f32; 3]>, Vec<[f32; 3]>, Vec<[f32; 2]>, Vec<u32>) {
        let c = |i: usize| [if i & 1 != 0 { x1 } else { x0 }, if i & 2 != 0 { y1 } else { y0 }, if i & 4 != 0 { z1 } else { z0 }];
        let faces: [([usize; 4], [f32; 3]); 6] = [
            ([1, 3, 7, 5], [1.0, 0.0, 0.0]),
            ([0, 4, 6, 2], [-1.0, 0.0, 0.0]),
            ([2, 6, 7, 3], [0.0, 1.0, 0.0]),
            ([0, 1, 5, 4], [0.0, -1.0, 0.0]),
            ([4, 5, 7, 6], [0.0, 0.0, 1.0]),
            ([0, 2, 3, 1], [0.0, 0.0, -1.0]),
        ];
        let (mut p, mut n, mut uv, mut ix) = (vec![], vec![], vec![], vec![]);
        for (f, nn) in faces {
            let b = p.len() as u32;
            for &k in &f {
                let q = c(k);
                p.push(q);
                n.push(nn);
                uv.push([q[0], q[2]]);
            }
            ix.extend_from_slice(&[b, b + 1, b + 2, b, b + 2, b + 3]);
        }
        (p, n, uv, ix)
    }

    fn tex() -> TexSample {
        // 4 x 4: left half red, right half green; one cut-out pixel
        let mut d = Vec::new();
        for y in 0..4 {
            for x in 0..4 {
                if x == 3 && y == 3 {
                    d.extend_from_slice(&[0, 0, 255, 0]);
                } else if x < 2 {
                    d.extend_from_slice(&[255, 0, 0, 255]);
                } else {
                    d.extend_from_slice(&[0, 255, 0, 255]);
                }
            }
        }
        TexSample::from_rgba(&d, 4, 4, 64)
    }

    #[test]
    fn texture_colours_repeat_and_skip_cut_outs() {
        let t = tex();
        assert_eq!(t.colour([0.1, 0.1]), [1.0, 0.0, 0.0]);
        assert_eq!(t.colour([0.6, 0.1]), [0.0, 1.0, 0.0]);
        assert_eq!(t.colour([1.1, 2.1]), [1.0, 0.0, 0.0], "repeats");
        let a = t.colour([0.9, 0.9]); // the cut-out pixel: the average of the solid ones
        assert!((a[0] - 8.0 / 15.0).abs() < 0.01 && (a[1] - 7.0 / 15.0).abs() < 0.01 && a[2] == 0.0, "{a:?}");
        // shrinking keeps the halves
        let mut big = Vec::new();
        for _y in 0..128 {
            for x in 0..128 {
                big.extend_from_slice(if x < 64 { &[200, 10, 10, 255] } else { &[10, 200, 10, 255] });
            }
        }
        let s = TexSample::from_rgba(&big, 128, 128, 16);
        assert_eq!((s.w, s.h), (16, 16));
        assert!(s.colour([0.2, 0.5])[0] > 0.7 && s.colour([0.8, 0.5])[1] > 0.7);
    }

    /// A two-part "tree" (a trunk and a crown box) becomes a shell; a ray finds its trunk at the right distance;
    /// a blow and a cut through the trunk break it, the crown falls, and the broken meshes keep each part's
    /// texture coordinates and normals, with coloured caps.
    #[test]
    fn a_prop_is_picked_broken_and_drawn_by_parts() {
        let t = tex();
        let trunk = box_part(-0.2, 0.0, -0.2, 0.2, 2.0, 0.2);
        let crown = box_part(-1.0, 2.0, -1.0, 1.0, 3.5, 1.0);
        let parts = [
            PartMesh { positions: &trunk.0, normals: Some(&trunk.1), uvs: Some(&trunk.2), indices: &trunk.3, tint: [0.5, 0.5, 0.5], tex: Some(&t), colors: None },
            PartMesh { positions: &crown.0, normals: Some(&crown.1), uvs: Some(&crown.2), indices: &crown.3, tint: [1.0, 1.0, 1.0], tex: None, colors: None },
        ];
        let tris = prop_triangles(&parts);
        assert_eq!(tris.len(), 2 * 12 * 3 * 12, "two boxes, 12 triangles each, 12 floats a vertex");
        let smin = smin_for(3.5);
        assert!((0.08..=0.3).contains(&smin));
        let sh = Arc::new(prop_shell(&parts, 0.1));
        assert_eq!(sh.stride, STRIDE);
        prepare(&sh);
        let mut b = Breakable::new(sh.clone());
        // standing 5 m from a tree turned a quarter, scaled 1.5, looking at its trunk 1 m up
        let at = Place { x: 100.0, y: 20.0, z: -40.0, yaw: std::f64::consts::FRAC_PI_2, scale: 1.5 };
        let (d, p) = ray_hit(&b, &at, [95.0, 21.5, -40.0], [1.0, 0.0, 0.0], 10.0).expect("the trunk is hit");
        assert!((d - (5.0 - 0.2 * 1.5)).abs() < 0.12, "hit at {d} m, the trunk's face is 4.7 m away");
        assert!(p[1] > 0.9 && p[1] < 1.1, "1 m up the trunk in its own space: {p:?}");
        assert!(ray_hit(&b, &at, [95.0, 21.5, -40.0], [0.0, 0.0, 1.0], 10.0).is_none(), "looking away misses");
        assert!(ray_hit(&b, &at, [95.0, 21.5, -40.0], [1.0, 0.0, 0.0], 4.0).is_none(), "out of reach");
        // knock a hole in the trunk, then cut it through: the crown falls
        let gone = b.blow(p[0], p[1], p[2], 0.15);
        assert!(!gone.is_empty());
        b.blow_in([-0.5, 1.2, -0.5], [0.5, 1.4, 0.5], &|_x, y, _z| (1.2..=1.4).contains(&y));
        let falling = b.collapse();
        assert!(!falling.is_empty(), "the crown falls");
        assert!(!b.fall_caps.is_empty());
        let (pieces, caps) = b.surface_parts();
        let (meshes, cap) = broken_meshes(&pieces, &caps, 2);
        assert!(!meshes[0].positions.is_empty(), "the trunk's stump is drawn");
        assert!(meshes[1].positions.is_empty(), "the crown fell");
        assert!(meshes[0].positions.iter().all(|p| p[1] <= 1.45), "the stump stands below the cut");
        // uv stays (x, z) on every surface after the cuts, and normals are unit length
        for (p, uv) in meshes[0].positions.iter().zip(&meshes[0].uvs) {
            assert!((uv[0] - p[0]).abs() < 1e-4 && (uv[1] - p[2]).abs() < 1e-4);
        }
        for n in &meshes[0].normals {
            assert!(((n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt() - 1.0).abs() < 1e-4);
        }
        assert!(!cap.positions.is_empty(), "the cut is closed");
        assert_eq!(cap.positions.len(), cap.colors.len());
        // cap colours are the thing's stuff: inside, the engine takes the skin above (here partly the white
        // crown's underside) a little darker; the trunk's own skin is red or green at half (linear light)
        assert!(cap.colors.iter().all(|c| c.iter().all(|v| (0.0..=1.0).contains(v))));
        assert!(cap.colors.iter().any(|c| c[2] == 0.0 && (c[0] > 0.0 || c[1] > 0.0) && c[0] <= srgb_to_linear(0.5) + 1e-3));
        let dm = debris_mesh(&b.surface().chunks_exact(STRIDE).flat_map(|v| v[..7].to_vec()).collect::<Vec<_>>());
        assert_eq!(dm.positions.len() % 3, 0);
    }

    /// A dug patch matches the terrain round it exactly (the same corner colours, normals and ground detail as
    /// the finest terrain chunk's vertices), digs into soil, and you stand at the bottom of the hole.
    #[test]
    fn a_patch_of_ground_matches_the_terrain_and_digs_into_soil() {
        let t = crate::world::Terrain::new();
        let (sx, sz) = crate::meshgen::spawn_point();
        let p = patch_of(sx, sz);
        let (x0, z0, cell) = patch_corner(p);
        assert!(x0 <= sx && sx < x0 + cell && z0 <= sz && sz < z0 + cell);
        assert!((cell - 8.0).abs() < 1e-9, "patches are the finest 8 m cells");
        // the finest terrain chunk that holds the patch, and its vertex at the patch's corner
        let ground = crate::meshgen::ground_under(&t, sx, sz, f64::INFINITY);
        let key = crate::lod::select([sx, ground + 2.0, sz], 2.0)
            .into_iter()
            .find(|k| {
                let (kx, kz) = k.corner();
                (k.size() / crate::lod::chunk_n(k) as f64 - cell).abs() < 1e-9 && kx <= x0 && x0 < kx + k.size() && kz <= z0 && z0 < kz + k.size()
            })
            .expect("a finest chunk under the player");
        let chunk = crate::meshgen::build_chunk(&t, key).terrain.expect("land");
        let (cx, cz) = key.centre();
        let vi = chunk
            .positions
            .iter()
            .position(|q| ((q[0] as f64 + cx) - x0).abs() < 1e-3 && ((q[2] as f64 + cz) - z0).abs() < 1e-3)
            .expect("the corner vertex");
        let (shell, at) = ground_patch(&t, p);
        let sh = Arc::new(shell);
        // the whole patch draws as the two triangles, and its corner looks like the chunk's vertex
        let mut b = Breakable::new(sh.clone());
        let (pieces, caps) = b.surface_parts();
        assert!(caps.is_empty());
        let (top, flat) = patch_meshes(&pieces, &caps);
        assert_eq!(top.positions.len(), 6, "two triangles while whole");
        assert!(flat.positions.is_empty(), "sides and bottom hidden while whole");
        let k = top.positions.iter().position(|q| q[0].abs() < 1e-6 && q[2].abs() < 1e-6).expect("corner a");
        assert!(((top.positions[k][1] as f64 + at.y) - chunk.positions[vi][1] as f64).abs() < 1e-3, "same height");
        for c in 0..3 {
            assert!((top.colors[k][c] - chunk.colors[vi][c]).abs() < 2e-3, "same colour {:?} {:?}", top.colors[k], chunk.colors[vi]);
            assert!((top.normals[k][c] - chunk.normals[vi][c]).abs() < 1e-4, "same normal");
        }
        assert_eq!(top.uvs[k], chunk.uvs[vi], "same ground detail");
        // dig a hole in the middle: soil inside, and you stand lower
        let surface = crate::meshgen::drawn_height(&t, x0 + 4.0, z0 + 4.0);
        assert!((patch_ground(&b, &at, x0 + 4.0, z0 + 4.0, surface).unwrap() - surface).abs() < 1e-9, "whole: on the surface");
        let lp = [4.0, surface - at.y, 4.0];
        for _ in 0..3 {
            let g = patch_ground(&b, &at, x0 + 4.0, z0 + 4.0, surface).unwrap_or(at.y);
            b.blow(lp[0], g - at.y, lp[2], 0.6);
        }
        let deep = patch_ground(&b, &at, x0 + 4.0, z0 + 4.0, surface).expect("still ground under the hole");
        assert!(deep < surface - 1.0, "the hole is over a metre deep: {} below", surface - deep);
        assert!(patch_ground(&b, &at, x0 + 0.5, z0 + 0.5, crate::meshgen::drawn_height(&t, x0 + 0.5, z0 + 0.5)).is_some());
        let (pieces, caps) = b.surface_parts();
        let (top, flat) = patch_meshes(&pieces, &caps);
        assert!(top.positions.len() > 6 && !flat.positions.is_empty());
        let soil = soil_colour(&t.sample(x0 + 4.0, z0 + 4.0)).map(|v| srgb_to_linear(v as f32));
        let soily = flat.colors.iter().filter(|c| (0..3).all(|i| (c[i] - soil[i]).abs() < 0.01)).count();
        assert!(soily * 2 > flat.colors.len(), "most of the hole's faces are soil ({soily} of {})", flat.colors.len());
        // a ray down into the hole meets its bottom, not the old surface
        let hit = march([x0 + 4.0, surface + 3.0, z0 + 4.0], [0.0, -1.0, 0.0], 10.0, 0.05, |q| {
            b.stuff_near(q[0] - at.x, q[1] - at.y, q[2] - at.z, 0.03) == 1
        })
        .expect("hits the bottom");
        assert!(hit.1[1] < surface - 1.0);
    }

    /// A textured thing with far more than 255 colours still gets coloured cut faces, not black ones.
    #[test]
    fn many_colours_never_make_black_cuts() {
        let mut d = Vec::new();
        for y in 0..64u32 {
            for x in 0..64u32 {
                d.extend_from_slice(&[(x * 4) as u8, (y * 4) as u8, ((x + y) * 2) as u8 | 1, 255]);
            }
        }
        let t = TexSample::from_rgba(&d, 64, 64, 64);
        let (p, n, uv, ix) = box_part(0.0, 0.0, 0.0, 1.0, 2.0, 1.0);
        // texture coordinates spread over the whole texture, many to a face
        let uv: Vec<[f32; 2]> = uv.iter().enumerate().map(|(i, q)| [q[0] * 0.9 + (i as f32 * 0.37) % 1.0, q[1] * 0.9 + (i as f32 * 0.61) % 1.0]).collect();
        let mut pos = Vec::new();
        let mut nn = Vec::new();
        let mut uu = Vec::new();
        let mut ii = Vec::new();
        // split each face into a 12 x 12 grid of small quads, each its own colour
        for f in ix.chunks(6) {
            let (a, b, c) = (p[f[0] as usize], p[f[1] as usize], p[f[2] as usize]);
            let dd = p[f[5] as usize];
            for gy in 0..12 {
                for gx in 0..12 {
                    let at = |u: f32, v: f32| [0, 1, 2].map(|k| a[k] + (b[k] - a[k]) * u + (dd[k] - a[k]) * v);
                    let (u0, v0, u1, v1) = (gx as f32 / 12.0, gy as f32 / 12.0, (gx + 1) as f32 / 12.0, (gy + 1) as f32 / 12.0);
                    let base = pos.len() as u32;
                    for q in [at(u0, v0), at(u1, v0), at(u1, v1), at(u0, v1)] {
                        pos.push(q);
                        nn.push(n[f[0] as usize]);
                        uu.push([(gx as f32 + 0.5) / 12.0 + uv[f[0] as usize][0] * 0.0, (gy as f32 + 0.5) / 12.0 * 0.97 + (f[0] as f32 * 0.013)]);
                    }
                    ii.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
                }
            }
            let _ = c;
        }
        let parts = [PartMesh { positions: &pos, normals: Some(&nn), uvs: Some(&uu), indices: &ii, tint: [1.0; 3], tex: Some(&t), colors: None }];
        let sh = Arc::new(prop_shell(&parts, 0.1));
        prepare(&sh);
        let mut b = Breakable::new(sh);
        b.blow(0.5, 1.0, 0.0, 0.4);
        let (_, caps) = b.surface_parts();
        let (_, cap) = broken_meshes(&[], &caps, 1);
        assert!(!cap.colors.is_empty());
        let black = cap.colors.iter().filter(|c| c[0] + c[1] + c[2] < 1e-6).count();
        assert_eq!(black, 0, "{black} of {} cut-face vertices are black", cap.colors.len());
    }

    #[test]
    fn height_grid_is_bilinear_and_clamped() {
        let g = HeightGrid::new(10.0, -5.0, 9, 2.0, 100.0, |x, z| 100.0 + x * 0.5 - z * 0.25);
        assert!((g.height(10.0, -5.0) - (5.0 + 1.25)).abs() < 1e-6);
        assert!((g.height(11.3, -4.1) - (11.3 * 0.5 + 4.1 * 0.25)).abs() < 1e-5);
        // beyond the grid: its edge
        assert!((g.height(1000.0, -5.0) - (18.0 * 0.5 + 1.25)).abs() < 1e-5);
    }

    #[test]
    fn tools_cut_their_own_stuff_best_and_hands_work_slowest() {
        for stuff in Stuff::ALL {
            let best = Tool::ALL.iter().copied().max_by(|a, b| blow_scale(*a, stuff).total_cmp(&blow_scale(*b, stuff))).unwrap();
            assert_eq!(best.best_for(), Some(stuff));
            assert!(blow_scale(Tool::Hands, stuff) > 0.0);
            assert!(Tool::ALL.iter().all(|&t| blow_scale(Tool::Hands, stuff) <= blow_scale(t, stuff)));
            assert_eq!(Stuff::from_tag(stuff.tag()), Some(stuff));
        }
        assert_eq!(Stuff::from_tag(0), None);
        assert_eq!(Tool::Shovel.next(), Tool::Hands);
        assert_eq!(piece_litres(0.0), 1);
        assert_eq!(piece_litres(0.5), 330);
    }

}
