//! The port against the original: `testdata/golden.txt` holds test meshes and what the JS voxel engine
//! (tools/voxel-engine/dist) gives for them, written by `node tools/voxel-golden.mjs`. Each test runs the same
//! calls here and checks every box, face and piece matches.

use super::core::{blow, carve, faces, from_cells, voxelize, Out, Placement, VBox, VoxelOpts};
use super::shell::{chunk_of, prepare, shell_of, Breakable, Chunks, Cubes, Stuff};
use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

fn golden() -> &'static HashMap<String, Vec<f64>> {
    static G: OnceLock<HashMap<String, Vec<f64>>> = OnceLock::new();
    G.get_or_init(|| {
        let text = include_str!("testdata/golden.txt");
        let mut map = HashMap::new();
        let mut lines = text.lines();
        while let Some(name) = lines.next() {
            let name = name.strip_prefix('#').expect("section name");
            let nums = lines.next().unwrap_or("");
            let v = nums.split_whitespace().map(|s| s.parse::<f64>().expect("number")).collect();
            map.insert(name.to_string(), v);
        }
        map
    })
}

fn g(name: &str) -> &'static [f64] {
    golden().get(name).unwrap_or_else(|| panic!("no golden section {name}"))
}

fn boxes_flat(b: &[VBox]) -> Vec<f64> {
    b.iter().flat_map(|b| [b.x0, b.y0, b.z0, b.x1, b.y1, b.z1, b.c].map(|v| v as f64)).collect()
}

/// every number matches (to `tol`, relative above 1)
fn same(name: &str, got: &[f64], tol: f64) {
    let want = g(name);
    assert_eq!(got.len(), want.len(), "{name}: {} numbers, the JS engine gives {}", got.len(), want.len());
    let mut worst = (0.0f64, 0usize);
    for (i, (a, b)) in got.iter().zip(want).enumerate() {
        let d = (a - b).abs() / b.abs().max(1.0);
        if d > worst.0 {
            worst = (d, i);
        }
    }
    assert!(
        worst.0 <= tol,
        "{name}: number {} is {} here and {} in the JS engine (off by {:e})",
        worst.1,
        got[worst.1],
        want[worst.1],
        worst.0
    );
}

fn same_f32(name: &str, got: &[f32], tol: f64) {
    let v: Vec<f64> = got.iter().map(|&x| x as f64).collect();
    same(name, &v, tol);
}

fn hash(a: f64, b: f64, c: f64) -> f64 {
    let s = (a * 12.9898 + b * 78.233 + c * 37.719).sin() * 43758.5453;
    s - s.floor()
}

#[test]
fn pole_voxels_faces_and_blow_match_the_js_engine() {
    let m = voxelize(g("pole.in"), 0.05, &VoxelOpts::default());
    same("pole.model", &[m.nx as f64, m.ny as f64, m.nz as f64, m.cubes as f64, m.ox, m.oy, m.oz], 0.0);
    same("pole.boxes", &boxes_flat(&m.boxes), 0.0);
    same("pole.surface", &m.surface.iter().map(|&v| v as f64).collect::<Vec<_>>(), 0.0);
    let mut o = Out::new();
    faces(&m, &m.boxes, &mut o, &Placement::HERE, 1.0, 7, None);
    same_f32("pole.faces", o.floats(), 0.0);
    let mut left = m.boxes.clone();
    let gone = blow(&m, &mut left, 42.0, 0.0, &hash, 0.15);
    same("pole.blow.gone", &boxes_flat(&gone), 0.0);
    same("pole.blow.left", &boxes_flat(&left), 0.0);
    let mut h = Out::new();
    faces(&m, &left, &mut h, &Placement::HERE, 1.0, 7, None);
    same_f32("pole.blow.faces", h.floats(), 0.0);
}

#[test]
fn hut_solid_fill_placement_beyond_and_carve_match_the_js_engine() {
    let m = voxelize(g("hut.in"), 0.1, &VoxelOpts { solid: true, ..Default::default() });
    same("hut.model", &[m.nx as f64, m.ny as f64, m.nz as f64, m.cubes as f64, m.ox, m.oy, m.oz], 0.0);
    same("hut.boxes", &boxes_flat(&m.boxes), 0.0);
    same("hut.surface", &m.surface.iter().map(|&v| v as f64).collect::<Vec<_>>(), 0.0);
    let mut o = Out::new();
    let at = Placement { x: 3.0, y: 0.5, z: -2.0, yaw: 0.4, scale: 1.5 };
    let beyond = |x: i32, _y: i32, _z: i32| x < 0;
    faces(&m, &m.boxes, &mut o, &at, 0.8, 7, Some(&beyond));
    // (a turn uses sin and cos, which can differ from V8's in the last bit)
    same_f32("hut.faces", o.floats(), 1e-6);
    let mut left = m.boxes.clone();
    let gone = carve(&mut left, 3, 0, -1, 9, 6, 4);
    same("hut.carve.gone", &boxes_flat(&gone), 0.0);
    same("hut.carve.left", &boxes_flat(&left), 0.0);
    let mut h = Out::new();
    faces(&m, &left, &mut h, &Placement::HERE, 1.0, 7, None);
    same_f32("hut.carve.faces", h.floats(), 0.0);
}

#[test]
fn cells_with_a_cave_match_the_js_engine() {
    let cells: Vec<i32> = g("cells.in").iter().map(|&v| v as i32).collect();
    let m = from_cells(&cells, 0.25, [10.0, -1.0, 4.0], [12, 8, 10], true);
    same("cells.boxes", &boxes_flat(&m.boxes), 0.0);
    same("cells.surface", &m.surface.iter().map(|&v| v as f64).collect::<Vec<_>>(), 0.0);
    let mut o = Out::new();
    faces(&m, &m.boxes, &mut o, &Placement::HERE, 1.0, 7, None);
    same_f32("cells.faces", o.floats(), 0.0);
}

fn pieces_flat(p: &[Arc<super::shell::Piece>]) -> Vec<f64> {
    p.iter().flat_map(|p| [p.x, p.y, p.z, p.s, p.t.len() as f64]).collect()
}

#[test]
fn tree_shell_breaks_and_falls_like_the_js_engine() {
    let sh = Arc::new(shell_of(g("tree.in"), 0, 0.1, None, None));
    same("tree.pieces", &pieces_flat(&sh.pieces), 0.0);
    let all: Vec<f64> = sh.pieces.iter().flat_map(|p| p.t.iter().copied()).collect();
    same("tree.pieces.t", &all, 1e-12);
    prepare(&sh);
    let mut b = Breakable::new(sh.clone());
    let gone = b.blow(0.1, 0.8, 0.05, 0.22);
    same("tree.blow.gone", &pieces_flat(&gone), 0.0);
    same("tree.blow.cut", &b.cut.iter().map(|&k| k as f64).collect::<Vec<_>>(), 0.0);
    same_f32("tree.blow.surface", &b.surface(), 0.0);
    same(
        "tree.near",
        &[
            b.stuff_near(0.0, 0.5, 0.0, 0.05) as f64,
            b.stuff_near(0.1, 0.8, 0.05, 0.05) as f64,
            b.stuff_near(3.0, 3.0, 3.0, 0.1) as f64,
            b.stuff_near(0.0, 2.1, 0.0, 0.1) as f64,
            b.holds(0.1, 0.8, 0.05) as u8 as f64,
            b.holds(0.0, 0.3, 0.0) as u8 as f64,
        ],
        0.0,
    );
    let slab = |_x: f64, y: f64, _z: f64| (1.0..=1.2).contains(&y);
    let gone2 = b.blow_in([-0.4, 1.0, -0.4], [0.4, 1.2, 0.4], &slab);
    same("tree.slab.gone", &pieces_flat(&gone2), 0.0);
    let falling = b.collapse();
    same("tree.collapse.falling", &pieces_flat(&falling), 0.0);
    same("tree.collapse.fallcaps", &b.fall_caps, 1e-12);
    same_f32("tree.collapse.surface", &b.surface(), 0.0);
    assert!(!falling.is_empty(), "the crown falls once the trunk is cut through");
    same("tree.chunk", &chunk_of(&sh, &falling[0]), 1e-12);
}

#[test]
fn built_wall_keeps_its_stud_bays_like_the_js_engine() {
    let v = g("wall.vol");
    let vol: Vec<Stuff> = v
        .chunks(19)
        .map(|p| Stuff {
            c: [p[0], p[1], p[2]],
            a: [p[3], p[4], p[5]],
            b: [p[6], p[7], p[8]],
            n: [p[9], p[10], p[11]],
            h: [p[12], p[13], p[14]],
            k: p[15] as u8,
            rgb: [p[16], p[17], p[18]],
        })
        .collect();
    let sh = Arc::new(shell_of(g("wall.in"), 0, 0.1, Some(vol), None));
    let mut b = Breakable::new(sh);
    b.blow(0.45, 0.5, 0.1, 0.2);
    same_f32("wall.blow.surface", &b.surface(), 0.0);
    same(
        "wall.near",
        &[
            b.stuff_near(0.1, 0.5, 0.1, 0.03) as f64,
            b.stuff_near(0.45, 0.5, 0.1, 0.03) as f64,
            b.stuff_near(0.6, 0.15, 0.1, 0.02) as f64,
        ],
        0.0,
    );
}

/// Texture coordinates ride along every cut: the same tree with (u, v) on each vertex breaks into the same
/// pieces, its pieces' u, v are the plane's (here u = x, v = y), and caps carry -1 ("no texture").
#[test]
fn extra_floats_ride_along_cuts_and_caps_say_no_texture() {
    let t6 = g("tree.in");
    let mut t8 = Vec::with_capacity(t6.len() / 6 * 8);
    for v in t6.chunks(6) {
        t8.extend_from_slice(v);
        t8.extend_from_slice(&[v[0], v[1]]);
    }
    let plain = Arc::new(shell_of(t6, 0, 0.1, None, None));
    let uv = Arc::new(shell_of(&t8, 2, 0.1, None, None));
    assert_eq!(uv.stride, 9);
    assert_eq!(plain.pieces.len(), uv.pieces.len());
    let mut a = Breakable::new(plain);
    let mut b = Breakable::new(uv);
    a.blow(0.1, 0.8, 0.05, 0.22);
    b.blow(0.1, 0.8, 0.05, 0.22);
    let (pa, ca) = a.surface_parts();
    let (pb, cb) = b.surface_parts();
    assert_eq!(pa.len() / 7, pb.len() / 9, "same piece triangles");
    assert_eq!(ca.len() / 7, cb.len() / 9, "same caps");
    for (va, vb) in pa.chunks(7).zip(pb.chunks(9)) {
        assert_eq!(&va[..7], &vb[..7]);
        // u, v were x, y before the cut; linear, so still x, y after it
        assert!((vb[7] - vb[0]).abs() < 1e-5 && (vb[8] - vb[1]).abs() < 1e-5, "uv rides the cut: {vb:?}");
    }
    for vb in cb.chunks(9) {
        assert_eq!((vb[7], vb[8]), (-1.0, -1.0), "caps carry no texture");
    }
}

/// The flying pieces: thrown chunks fly, land and settle on the ground, a falling crown breaks up where it
/// hits, and everything fades out in time.
#[test]
fn chunks_fly_settle_shatter_and_fade() {
    let sh = Arc::new(shell_of(g("tree.in"), 0, 0.1, None, None));
    let mut b = Breakable::new(sh.clone());
    let at = Placement::new(5.0, 0.0, -3.0, 0.3);
    let gone = b.blow(0.1, 0.8, 0.05, 0.22);
    let mut ch = Chunks::new(Box::new(|_x, _z| 0.0), f64::NEG_INFINITY, 1500, 60000, 11.0);
    ch.throw_pieces(&gone, sh.stride, &at, 30.0, 1.5, Some(6.0), Cubes::Shell(&sh));
    assert!(!ch.bits.is_empty(), "pieces fly");
    b.blow_in([-0.4, 1.0, -0.4], [0.4, 1.2, 0.4], &|_x, y, _z| (1.0..=1.2).contains(&y));
    let falling = b.collapse();
    let fc = b.fall_caps.clone();
    ch.drop(&falling, sh.stride, &at, 0.5, 1.1, &fc, Some(&sh), Some(8.0));
    let lumps = ch.bits.iter().filter(|b| b.parts.is_some()).count();
    assert_eq!(lumps, 1, "the crown falls as one lump");
    for _ in 0..240 {
        ch.step(1.0 / 60.0);
    }
    assert!(ch.bits.iter().all(|b| b.parts.is_none()), "the lump broke up on landing");
    assert!(ch.bits.iter().all(|b| b.y > -0.5), "nothing falls through the ground");
    let m = ch.mesh();
    assert_eq!(m.len() % 21, 0);
    assert!(m.chunks(7).all(|v| v.iter().all(|x| x.is_finite())));
    let tris: i64 = ch.bits.iter().map(|b| (b.t.len() / 21) as i64).sum();
    assert_eq!(tris, ch.tris, "the triangle count is kept right");
    for _ in 0..900 {
        ch.step(1.0 / 60.0);
    }
    assert!(ch.bits.is_empty(), "all faded after their life");
    assert_eq!(ch.tris, 0);
}

/// (Additions: gathering) Pieces carry the tag set when they were made, also when they split, and pieces lying
/// still near a point can be picked up, keeping the triangle count right.
#[test]
fn pieces_keep_their_tag_and_can_be_picked_up() {
    let sh = Arc::new(shell_of(g("tree.in"), 0, 0.1, None, None));
    let mut b = Breakable::new(sh.clone());
    let at = Placement::new(5.0, 0.0, -3.0, 0.3);
    let gone = b.blow(0.1, 0.8, 0.05, 0.22);
    let mut ch = Chunks::new(Box::new(|_x, _z| 0.0), f64::NEG_INFINITY, 1500, 60000, 11.0);
    ch.tag = 3;
    ch.throw_pieces(&gone, sh.stride, &at, 30.0, 1.5, Some(60.0), Cubes::Shell(&sh));
    b.blow_in([-0.4, 1.0, -0.4], [0.4, 1.2, 0.4], &|_x, y, _z| (1.0..=1.2).contains(&y));
    let falling = b.collapse();
    let fc = b.fall_caps.clone();
    ch.drop(&falling, sh.stride, &at, 0.5, 1.1, &fc, Some(&sh), Some(60.0));
    for _ in 0..600 {
        ch.step(1.0 / 60.0);
    }
    assert!(ch.bits.iter().all(|b| b.tag == 3), "split pieces keep the tag");
    let still = ch.bits.iter().filter(|b| b.still).count();
    assert!(still > 0, "some lie still");
    let before = ch.bits.len();
    let got = ch.collect(5.0, 0.0, -3.0, 6.0);
    assert!(!got.is_empty() && got.iter().all(|&(t, r)| t == 3 && r > 0.0));
    assert_eq!(ch.bits.len(), before - got.len());
    let tris: i64 = ch.bits.iter().map(|b| (b.t.len() / 21) as i64).sum();
    assert_eq!(tris, ch.tris, "the triangle count is kept right");
    // nothing is picked up far away
    assert!(ch.collect(500.0, 0.0, 500.0, 2.0).is_empty());
}
