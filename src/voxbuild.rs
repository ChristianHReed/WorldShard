//! Voxel builds (stage 3 of the terrain editor plan, first pass, 2026-12-14): a model as cubes.
//!
//! Every model in the game is made in code with the voxel engine's builders as triangles (`crate::models`). A
//! voxel build is the same model as cubes on a grid (10 cm by default): each cube a triangle passes through takes
//! that triangle's colour, and what the outside can't reach is filled solid, so a build is solid all through like
//! the voxel ground. These are the starting builds the designer remakes in the editor's workbench (stage 7).
//!
//! A build is drawn as voxels: faces only where a cube meets air the outside can reach, merged per plane into the
//! fewest rectangles of one colour (as the voxel ground is), wound counter-clockwise from outside.

use crate::meshgen::{lin3, tint_factor, MeshData, Tint};
use crate::models::ModelData;

/// The cube sizes a build is drawn with (metres), nearest first, and how far from the player each reaches.
pub const LODS: [f32; 4] = [0.1, 0.2, 0.4, 0.8];
pub const LOD_NEAR: [f64; 3] = [10.0, 25.0, 60.0];
/// A build of more cubes than this at a size is made at the next size up instead (big houses, old trees: their
/// 10 cm builds take a quarter of a second).
const MAX_CUBES: f64 = 350_000.0;

/// Is model `m` drawn as a voxel build? Trees, bushes, boulders, buildings and the farm's things are; the thin
/// plants (grass, flowers, ferns, clover, mushrooms, pebbles, crops, the meadow) stay single stalks, as the asset
/// rules have them, and the farm's levelled ground is the voxel ground's.
pub fn is_build(m: u16) -> bool {
    m <= 19 || (40..=57).contains(&m)
}

/// The cube size (index into `LODS`) for a thing `dist` metres from the player.
pub fn lod_for(dist: f64) -> u8 {
    LOD_NEAR.iter().position(|&d| dist < d).unwrap_or(LOD_NEAR.len()) as u8
}

/// The finest cube size a model is built at (see `MAX_CUBES`).
pub fn min_lod(m: &ModelData) -> u8 {
    let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
    for p in m.parts.iter().flat_map(|p| p.positions.iter()) {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    let vol = (0..3).map(|k| (hi[k] - lo[k]).max(0.1) as f64).product::<f64>();
    (0..LODS.len()).find(|&i| vol / (LODS[i] as f64).powi(3) <= MAX_CUBES).unwrap_or(LODS.len() - 1) as u8
}

/// A model drawn as cubes of `LODS[lod]` (at least its `min_lod`), its colours shifted by `tint` as its parts'
/// materials shift them.
pub fn build_mesh(m: &ModelData, lod: u8, tint: Tint) -> MeshData {
    let lod = lod.max(min_lod(m)).min(LODS.len() as u8 - 1);
    let mut tinted = m.clone();
    for p in &mut tinted.parts {
        let f = tint_factor(p.name, tint);
        if f != [1.0, 1.0, 1.0] {
            for c in &mut p.srgb {
                *c = [c[0] * f[0], c[1] * f[1], c[2] * f[2]];
            }
        }
    }
    mesh(&voxelize(&tinted, LODS[lod as usize]))
}

/// A model as cubes: `dims` cubes of `cell` metres from `origin` (the corner with the smallest x, y, z, in cubes
/// from the model's own origin); each cube 0 (air) or its sRGB colour + 1 (8 bits a channel).
#[derive(Clone, Debug, PartialEq)]
pub struct VoxBuild {
    pub cell: f32,
    pub origin: [i32; 3],
    pub dims: [usize; 3],
    pub cells: Vec<u32>,
}

pub fn pack(srgb: [f32; 3]) -> u32 {
    let q = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u32;
    (q(srgb[0]) << 16 | q(srgb[1]) << 8 | q(srgb[2])) + 1
}

/// The colour (linear) of a cube's value.
fn unpack(v: u32) -> [f32; 4] {
    let c = v - 1;
    let f = |s: u32| (s & 255) as f32 / 255.0;
    let l = lin3([f(c >> 16), f(c >> 8), f(c)]);
    [l[0], l[1], l[2], 1.0]
}

impl VoxBuild {
    fn idx(&self, x: usize, y: usize, z: usize) -> usize {
        (z * self.dims[1] + y) * self.dims[0] + x
    }
    /// The cube at (x, y, z) in the build's own cubes (0 outside it).
    pub fn at(&self, x: i64, y: i64, z: i64) -> u32 {
        if x < 0 || y < 0 || z < 0 || x >= self.dims[0] as i64 || y >= self.dims[1] as i64 || z >= self.dims[2] as i64 {
            return 0;
        }
        self.cells[self.idx(x as usize, y as usize, z as usize)]
    }
    /// How many cubes are solid.
    pub fn solid(&self) -> usize {
        self.cells.iter().filter(|&&v| v != 0).count()
    }
}

/// Turns a model into cubes of `cell` metres.
pub fn voxelize(m: &ModelData, cell: f32) -> VoxBuild {
    let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
    for p in m.parts.iter().flat_map(|p| p.positions.iter()) {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    if lo[0] > hi[0] {
        return VoxBuild { cell, origin: [0; 3], dims: [0; 3], cells: Vec::new() };
    }
    // one cube of air all round, for the outside's flood
    let origin = [0, 1, 2].map(|k| (lo[k] / cell).floor() as i32 - 1);
    let dims = [0, 1, 2].map(|k| ((hi[k] / cell).floor() as i32 + 2 - origin[k]) as usize);
    let mut b = VoxBuild { cell, origin, dims, cells: vec![0; dims[0] * dims[1] * dims[2]] };
    // each triangle marks the cubes it passes through (points on it no further apart than a third of a cube)
    for part in &m.parts {
        for tri in part.indices.chunks_exact(3) {
            let v = [0, 1, 2].map(|k| part.positions[tri[k] as usize]);
            let colour = pack(part.srgb[tri[0] as usize]);
            let edge = |a: [f32; 3], c: [f32; 3]| ((a[0] - c[0]).powi(2) + (a[1] - c[1]).powi(2) + (a[2] - c[2]).powi(2)).sqrt();
            let longest = edge(v[0], v[1]).max(edge(v[1], v[2])).max(edge(v[2], v[0]));
            let steps = ((longest / (cell / 3.0)).ceil() as usize).max(1);
            for i in 0..=steps {
                for j in 0..=steps - i {
                    let (a, c) = (i as f32 / steps as f32, j as f32 / steps as f32);
                    let p = [0, 1, 2].map(|k| v[0][k] + (v[1][k] - v[0][k]) * a + (v[2][k] - v[0][k]) * c);
                    let q = [0, 1, 2].map(|k| ((p[k] / cell).floor() as i32 - origin[k]) as usize);
                    let n = b.idx(q[0], q[1], q[2]);
                    if b.cells[n] == 0 {
                        b.cells[n] = colour;
                    }
                }
            }
        }
    }
    // the outside's air, flooded in from the corner; what it can't reach is inside, filled with the colour of the
    // nearest cube below it (or beside it)
    let mut outside = vec![false; b.cells.len()];
    let mut stack = vec![(0usize, 0usize, 0usize)];
    outside[0] = true;
    while let Some((x, y, z)) = stack.pop() {
        for (dx, dy, dz) in [(1i64, 0i64, 0i64), (-1, 0, 0), (0, 1, 0), (0, -1, 0), (0, 0, 1), (0, 0, -1)] {
            let (nx, ny, nz) = (x as i64 + dx, y as i64 + dy, z as i64 + dz);
            if nx < 0 || ny < 0 || nz < 0 || nx >= dims[0] as i64 || ny >= dims[1] as i64 || nz >= dims[2] as i64 {
                continue;
            }
            let n = b.idx(nx as usize, ny as usize, nz as usize);
            if !outside[n] && b.cells[n] == 0 {
                outside[n] = true;
                stack.push((nx as usize, ny as usize, nz as usize));
            }
        }
    }
    for z in 0..dims[2] {
        for x in 0..dims[0] {
            let mut last = 0;
            for y in 0..dims[1] {
                let n = b.idx(x, y, z);
                if b.cells[n] != 0 {
                    last = b.cells[n];
                } else if !outside[n] {
                    b.cells[n] = if last != 0 { last } else { pack([0.4, 0.35, 0.3]) };
                }
            }
        }
    }
    b
}

/// The build's faces (positions in metres from the model's own origin), only where a cube meets the outside's air.
pub fn mesh(b: &VoxBuild) -> MeshData {
    let mut m = MeshData::default();
    let [nx, ny, nz] = b.dims.map(|d| d as i64);
    let c = b.cell;
    let o = b.origin.map(|v| v as f32 * c);
    // (air inside a build is filled, so any air next to a cube is the outside's)
    let mut quad = |p: [[f32; 3]; 4], n: [f32; 3], col: [f32; 4]| {
        let base = m.positions.len() as u32;
        for q in p {
            m.positions.push([o[0] + q[0] * c, o[1] + q[1] * c, o[2] + q[2] * c]);
            m.normals.push(n);
            m.colors.push(col);
            m.uvs.push([0.0, 0.0]);
        }
        m.indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    };
    // for each axis and side: slices across it, a mask of faces in each, merged into rectangles
    for axis in 0..3usize {
        let (ua, va) = ((axis + 1) % 3, (axis + 2) % 3);
        let dims = [nx, ny, nz];
        let (nu, nv) = (dims[ua] as usize, dims[va] as usize);
        for side in [1i64, -1] {
            let mut mask = vec![0u32; nu * nv];
            for s in 0..dims[axis] {
                let mut any = false;
                for v in 0..nv {
                    for u in 0..nu {
                        let mut p = [0i64; 3];
                        p[axis] = s;
                        p[ua] = u as i64;
                        p[va] = v as i64;
                        let here = b.at(p[0], p[1], p[2]);
                        let mut q = p;
                        q[axis] += side;
                        let f = if here != 0 && b.at(q[0], q[1], q[2]) == 0 { here } else { 0 };
                        mask[v * nu + u] = f;
                        any |= f != 0;
                    }
                }
                if !any {
                    continue;
                }
                let plane = (s + (side == 1) as i64) as f32;
                for v in 0..nv {
                    let mut u = 0;
                    while u < nu {
                        let k = mask[v * nu + u];
                        if k == 0 {
                            u += 1;
                            continue;
                        }
                        let mut u1 = u + 1;
                        while u1 < nu && mask[v * nu + u1] == k {
                            u1 += 1;
                        }
                        let mut v1 = v + 1;
                        'rows: while v1 < nv {
                            for uu in u..u1 {
                                if mask[v1 * nu + uu] != k {
                                    break 'rows;
                                }
                            }
                            v1 += 1;
                        }
                        for vv in v..v1 {
                            mask[vv * nu + u..vv * nu + u1].fill(0);
                        }
                        let corner = |uu: usize, vv: usize| {
                            let mut p = [0f32; 3];
                            p[axis] = plane;
                            p[ua] = uu as f32;
                            p[va] = vv as f32;
                            p
                        };
                        let mut n = [0f32; 3];
                        n[axis] = side as f32;
                        // counter-clockwise from outside: (u, v) runs right-handed about the axis
                        let ps = if side == 1 {
                            [corner(u, v), corner(u1, v), corner(u1, v1), corner(u, v1)]
                        } else {
                            [corner(u, v), corner(u, v1), corner(u1, v1), corner(u1, v)]
                        };
                        quad(ps, n, unpack(k));
                        u = u1;
                    }
                }
            }
        }
    }
    m
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_box_becomes_a_solid_block_with_six_faces() {
        let mut t = crate::models::Tris::default();
        t.bx(0.0, 0.0, 0.0, 1.0, 0.5, 0.3, [0.5, 0.4, 0.3], [0.5, 0.4, 0.3]);
        let md = ModelData::of(vec![("Box", t)]);
        let b = voxelize(&md, 0.1);
        // 10 x 5 x 3 cubes, solid all through (filled inside)
        assert!((140..=280).contains(&b.solid()), "{} cubes", b.solid());
        let m = mesh(&b);
        // a box's faces merge into one rectangle a side
        assert_eq!(m.indices.len() / 6, 6, "{} quads", m.indices.len() / 6);
        for q in m.indices.chunks(3) {
            let [a, bb, c] = [q[0], q[1], q[2]].map(|v| m.positions[v as usize]);
            let (u, v) = ([bb[0] - a[0], bb[1] - a[1], bb[2] - a[2]], [c[0] - a[0], c[1] - a[1], c[2] - a[2]]);
            let cr = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
            let n = m.normals[q[0] as usize];
            assert!(cr[0] * n[0] + cr[1] * n[1] + cr[2] * n[2] > 0.0, "wound the wrong way");
        }
    }

    #[test]
    fn builds_are_cheaper_further_off() {
        assert_eq!((lod_for(3.0), lod_for(12.0), lod_for(40.0), lod_for(500.0)), (0, 1, 2, 3));
        // a spruce: finer near, and far off no dearer than its smooth model
        let md = crate::meshgen::model_data(8);
        let tris: Vec<usize> = (0..4).map(|l| build_mesh(&md, l, Tint::Normal).triangle_count()).collect();
        assert!(tris.windows(2).all(|w| w[0] > w[1]), "{tris:?}");
        assert!(tris[3] < md.triangle_count() * 2, "{tris:?}");
        // a big house starts at 20 cm
        let house = crate::meshgen::model_data(47);
        assert!(min_lod(&house) >= 1);
        assert!(is_build(8) && is_build(47) && !is_build(27) && !is_build(71));
        // the dark forest's spruce is darker
        let dark = build_mesh(&md, 3, Tint::Dark);
        let sum = |m: &MeshData| m.colors.iter().map(|c| c[0] + c[1] + c[2]).sum::<f32>() / m.colors.len() as f32;
        assert!(sum(&dark) < sum(&build_mesh(&md, 3, Tint::Normal)));
    }

    /// How many cubes and faces each model takes as a build (run with --ignored --nocapture).
    #[test]
    #[ignore]
    fn builds_cost() {
        for m in 0..crate::meshgen::MODELS.len() as u16 {
            let md = crate::meshgen::model_data(m);
            let t0 = std::time::Instant::now();
            let b10 = voxelize(&md, 0.1);
            let ms = t0.elapsed().as_secs_f64() * 1000.0;
            let t10 = mesh(&b10).triangle_count();
            let t20 = mesh(&voxelize(&md, 0.2)).triangle_count();
            let t40 = mesh(&voxelize(&md, 0.4)).triangle_count();
            let t80 = mesh(&voxelize(&md, 0.8)).triangle_count();
            println!("{:>3} {:<14} model {:>6}  10cm {:>7} cubes {:>7} tris ({:>4.0} ms)  20cm {:>6}  40cm {:>6}  80cm {:>5}", m, crate::meshgen::MODELS[m as usize].name, md.triangle_count(), b10.solid(), t10, ms, t20, t40, t80);
        }
    }
}
