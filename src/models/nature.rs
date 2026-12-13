//! Trees, bushes, rocks and small plants. Spruce, oak, birch, wheat, meadow tufts and flowers are the asset
//! rules' own (section 8 and 9); the rest are made in the same style (first pass).

use super::pal::*;
use super::{add3, norm, noise, scale3, ModelData, Rand, Rgb, Tris, V3};

/// A tall spruce: a bare lower trunk, then eight ragged tiers that shrink to a spike (≈7.4 m × `tall`).
pub fn spruce(seed: u32, tall: f32) -> ModelData {
    let mut r = Rand::new(seed);
    let (mut bark, mut t) = (Tris::new(), Tris::new());
    let h = 7.4 * tall;
    bark.cylinder(1, [0.0, 0.7 * tall, 0.0], 0.17, 1.6 * tall, 8, TRUNK, TRUNK);
    // the trunk carries on up inside the tiers
    bark.tube([0.0, 1.4 * tall, 0.0], [0.0, h - 1.0 * tall, 0.0], 0.15, 0.05, 6, TRUNK);
    let cols = [SPRUCE_A, SPRUCE_B, SPRUCE_C];
    let tiers = 8;
    for i in 0..tiers {
        let f = i as f32 / tiers as f32;
        let y = 1.1 * tall + f * (h - 2.3 * tall);
        let rad = (1.6 * (1.0 - f) + 0.28) * (0.88 + r.next() * 0.24) * tall;
        let c = cols[r.below(3)];
        let mut rr = Rand::new(seed.wrapping_mul(31).wrapping_add(i));
        t.cone(0.0, y, 0.0, rad, (1.5 - f * 0.45) * tall, 8, c, &mut || 0.745 + rr.next() * 0.51);
    }
    t.cone(0.0, h - 1.3 * tall, 0.0, 0.3, 1.4 * tall, 6, SPRUCE_TIP, &mut || 1.0);
    ModelData::of(vec![("Bark", bark), ("Needles", t)])
}

fn oak_leaf(lat: f32, lon: f32) -> Rgb {
    if lat < 0.3 {
        if lon < 0.5 {
            OAK_C
        } else {
            OAK_D
        }
    } else if lat < 0.65 {
        OAK_A
    } else {
        OAK_B
    }
}

/// An oak: a stout trunk with one side branch, a main crown and four smaller lobes, darker underneath.
pub fn oak(seed: u32) -> ModelData {
    let mut r = Rand::new(seed);
    let (mut bark, mut leaf) = (Tris::new(), Tris::new());
    bark.cylinder(1, [0.0, 1.2, 0.0], 0.26, 2.4, 8, TRUNK, TRUNK);
    let a = r.next() * std::f32::consts::TAU;
    bark.tube([0.0, 1.7, 0.0], [a.cos() * 1.0, 2.5, a.sin() * 1.0], 0.12, 0.07, 6, TRUNK);
    bark.tube([0.0, 2.3, 0.0], [0.0, 3.4, 0.0], 0.2, 0.12, 6, TRUNK);
    leaf.ellipsoid([0.0, 3.2, 0.0], [1.7, 1.35, 1.6], r.next() * 3.0, 14, &mut oak_leaf, false);
    for _ in 0..4 {
        let a = r.next() * std::f32::consts::TAU;
        let d = 0.9 + r.next() * 0.4;
        let (sx, sy, sz) = (0.9 + r.next() * 0.3, 0.8, 0.9 + r.next() * 0.3);
        let y = 2.8 + r.next() * 0.9;
        leaf.ellipsoid([a.cos() * d, y, a.sin() * d], [sx, sy, sz], 0.0, 10, &mut oak_leaf, false);
    }
    ModelData::of(vec![("Bark", bark), ("Leaves", leaf)])
}

/// A white birch: one to three thin stems that lean apart and wander, black bark marks, side branches and leaves
/// in small clusters at the branch ends.
pub fn birch(seed: u32, stems: usize) -> ModelData {
    let mut r = Rand::new(seed);
    let (mut bark, mut leaf) = (Tris::new(), Tris::new());
    let lc = |r: &mut Rand| {
        let v = r.next();
        if v < 0.35 {
            BIRCH_LEAF_A
        } else if v < 0.62 {
            BIRCH_LEAF_B
        } else if v < 0.9 {
            BIRCH_LEAF_C
        } else {
            BIRCH_GOLD
        }
    };
    let cluster = |leaf: &mut Tris, r: &mut Rand, p: V3, s: f32| {
        let (main, top) = (lc(r), lc(r));
        let yaw = r.next() * 3.0;
        leaf.ellipsoid(p, [s, s * 0.75, s], yaw, 8, &mut |lat, _| if lat < 0.4 { top } else { main }, false);
        for _ in 0..2 {
            let a = r.next() * std::f32::consts::TAU;
            let c = lc(r);
            let q = [p[0] + a.cos() * s * 0.7, p[1] - s * (0.2 + r.next() * 0.4), p[2] + a.sin() * s * 0.7];
            leaf.ellipsoid(q, [s * 0.6, s * 0.5, s * 0.6], 0.0, 6, &mut |_, _| c, false);
        }
    };
    for k in 0..stems {
        let a0 = k as f32 / stems as f32 * std::f32::consts::TAU + r.next() * 0.8;
        let lean = if stems > 1 { 0.22 + r.next() * 0.15 } else { 0.06 + r.next() * 0.12 };
        let off = if stems > 1 { 0.1 } else { 0.0 };
        let mut p: V3 = [a0.cos() * off, -0.2, a0.sin() * off];
        let mut dir = norm([a0.cos() * lean, 1.0, a0.sin() * lean]);
        let n = 13 + r.below(4);
        let seg = 0.42 * (0.9 + r.next() * 0.2) * if stems > 1 { 0.92 } else { 1.0 };
        for i in 0..n {
            dir = norm([dir[0] + (r.next() - 0.5) * 0.3, dir[1], dir[2] + (r.next() - 0.5) * 0.3]);
            if dir[1] < 0.65 {
                dir = norm([dir[0] * 0.7, 0.8, dir[2] * 0.7]);
            }
            let q = add3(p, scale3(dir, seg));
            let ra = 0.1 - 0.06 * i as f32 / n as f32;
            let rb = 0.1 - 0.06 * (i + 1) as f32 / n as f32;
            let c = if r.next() < 0.25 { BIRCH_GREY } else { BIRCH };
            bark.tube_open(p, q, ra, rb, 5, c);
            if i > 0 && r.next() < 0.45 {
                // a thin dark mark round the stem
                let t0 = 0.2 + r.next() * 0.5;
                let m0 = add3(p, scale3(dir, seg * t0));
                bark.tube_open(m0, add3(m0, scale3(dir, 0.09)), ra + 0.012, ra + 0.012, 5, BIRCH_MARK);
            }
            if i as f32 >= n as f32 * 0.45 && r.next() < 0.55 {
                let b = r.next() * std::f32::consts::TAU;
                let bd = norm([dir[0] * 0.4 + b.cos(), 0.45 + r.next() * 0.4, dir[2] * 0.4 + b.sin()]);
                let bl = 0.4 + r.next() * 0.5;
                let e = add3(q, scale3(bd, bl));
                bark.tube_open(q, e, 0.04, 0.03, 4, BIRCH_GREY);
                let s = 0.3 + r.next() * 0.18;
                cluster(&mut leaf, &mut r, e, s);
            }
            p = q;
        }
        let s = 0.45 + r.next() * 0.15;
        cluster(&mut leaf, &mut r, p, s);
    }
    ModelData::of(vec![("Bark", bark), ("Leaves", leaf)])
}

/// An old, crooked tree of the dark forest and the swamp (same style): a thick trunk that wanders, three big
/// limbs and many crown lobes. About `h` metres tall.
pub fn old_tree(seed: u32, h: f32) -> ModelData {
    let mut r = Rand::new(seed);
    let (mut bark, mut leaf) = (Tris::new(), Tris::new());
    let s = h / 10.2;
    let mut p: V3 = [0.0, -0.2, 0.0];
    let mut dir = norm([0.15, 1.0, 0.05]);
    let mut rad = 0.55 * s;
    for _ in 0..7 {
        dir = norm([dir[0] + (r.next() - 0.5) * 0.45, 1.0, dir[2] + (r.next() - 0.5) * 0.45]);
        let q = add3(p, scale3(dir, 1.0 * s));
        bark.tube(p, q, rad, rad * 0.93, 8, if r.next() < 0.3 { BARK_DARK } else { TRUNK });
        rad *= 0.93;
        p = q;
    }
    // roots
    for k in 0..4 {
        let a = k as f32 * 1.57 + r.next() * 0.6;
        bark.tube([0.0, 0.6 * s, 0.0], [a.cos() * 1.3 * s, -0.1, a.sin() * 1.3 * s], 0.32 * s, 0.1 * s, 6, TRUNK);
    }
    let dark = |lat: f32, lon: f32| -> Rgb { super::shade(oak_leaf(lat, lon), 0.85) };
    for k in 0..3 {
        let a = k as f32 * 2.1 + r.next() * 0.7;
        let from = [p[0] * 0.8, p[1] - 1.5 * s, p[2] * 0.8];
        let mid = [from[0] + a.cos() * 2.2 * s, from[1] + 1.6 * s, from[2] + a.sin() * 2.2 * s];
        let end = [mid[0] + a.cos() * 1.8 * s, mid[1] + 1.4 * s, mid[2] + a.sin() * 1.8 * s];
        bark.tube(from, mid, 0.3 * s, 0.2 * s, 6, TRUNK);
        bark.tube(mid, end, 0.2 * s, 0.1 * s, 6, TRUNK);
        for _ in 0..3 {
            let c = [end[0] + (r.next() - 0.5) * 2.0 * s, end[1] + (r.next() - 0.2) * 1.2 * s, end[2] + (r.next() - 0.5) * 2.0 * s];
            let rr = (1.3 + r.next() * 0.6) * s;
            leaf.ellipsoid(c, [rr, rr * 0.75, rr], r.next() * 3.0, 10, &mut |la, lo| dark(la, lo), false);
        }
    }
    leaf.ellipsoid([p[0], p[1] + 0.6 * s, p[2]], [2.4 * s, 1.6 * s, 2.3 * s], 0.0, 14, &mut |la, lo| dark(la, lo), false);
    // a ring of lobes round the crown, hanging a little lower
    for k in 0..7 {
        let a = k as f32 / 7.0 * std::f32::consts::TAU + r.next() * 0.5;
        let d = (2.2 + r.next() * 0.8) * s;
        let c = [p[0] + a.cos() * d, p[1] - (0.4 + r.next() * 0.8) * s, p[2] + a.sin() * d];
        let rr = (1.2 + r.next() * 0.5) * s;
        leaf.ellipsoid(c, [rr, rr * 0.8, rr], r.next() * 3.0, 10, &mut |la, lo| dark(la, lo), false);
    }
    ModelData::of(vec![("Bark", bark), ("Leaves", leaf)])
}

/// A dead tree: a bare grey trunk and crooked limbs, no leaves. About `h` metres tall.
pub fn dead_tree(seed: u32, h: f32) -> ModelData {
    let mut r = Rand::new(seed);
    let mut bark = Tris::new();
    let n = 9;
    let segl = h / n as f32;
    let mut p: V3 = [0.0, -0.2, 0.0];
    let mut dir: V3 = [0.0, 1.0, 0.0];
    let r0 = 0.04 * h;
    for i in 0..n {
        dir = norm([dir[0] + (r.next() - 0.5) * 0.25, 1.0, dir[2] + (r.next() - 0.5) * 0.25]);
        let q = add3(p, scale3(dir, segl));
        let (ra, rb) = (r0 * (1.0 - i as f32 / n as f32 * 0.8), r0 * (1.0 - (i + 1) as f32 / n as f32 * 0.8));
        bark.tube(p, q, ra, rb, 7, if r.next() < 0.25 { BARK_DARK } else { BARK_GREY });
        if i >= 3 && r.next() < 0.6 {
            let a = r.next() * std::f32::consts::TAU;
            let bl = (0.5 + r.next() * 0.5) * h * 0.22;
            let bd = norm([a.cos(), 0.5 + r.next() * 0.6, a.sin()]);
            let e = add3(q, scale3(bd, bl));
            bark.tube(q, e, ra * 0.45, ra * 0.12, 5, BARK_GREY);
            if r.next() < 0.5 {
                let b = a + (r.next() - 0.5) * 1.6;
                let e2 = add3(e, scale3(norm([b.cos(), 0.7, b.sin()]), bl * 0.5));
                bark.tube(e, e2, ra * 0.12, ra * 0.05, 4, BARK_GREY);
            }
        }
        p = q;
    }
    ModelData::of(vec![("Bark", bark)])
}

/// A leafy bush (with flowers if asked): a cluster of lobes about 1.5 m tall.
pub fn bush(seed: u32, flowers: bool) -> ModelData {
    let mut r = Rand::new(seed);
    let (mut leaf, mut bloom, mut bark) = (Tris::new(), Tris::new(), Tris::new());
    bark.tube([0.0, 0.0, 0.0], [0.05, 0.5, 0.0], 0.06, 0.04, 5, TRUNK);
    for k in 0..6 {
        let a = k as f32 * 1.05 + r.next() * 0.6;
        let d = if k == 0 { 0.0 } else { 0.45 + r.next() * 0.25 };
        let c = [a.cos() * d, 0.75 + r.next() * 0.3 - d * 0.35, a.sin() * d];
        let s = 0.5 + r.next() * 0.25;
        leaf.ellipsoid(c, [s, s * 0.8, s], r.next() * 3.0, 10, &mut oak_leaf, false);
        if flowers {
            for _ in 0..7 {
                let b = r.next() * std::f32::consts::TAU;
                let up = r.next() * 0.9;
                let q = [c[0] + b.cos() * s * (1.0 - up * 0.5), c[1] + up * s * 0.8, c[2] + b.sin() * s * (1.0 - up * 0.5)];
                let col = if r.next() < 0.5 { PINK } else { DAISY };
                bloom.ellipsoid(q, [0.06, 0.04, 0.06], 0.0, 6, &mut |_, _| col, false);
            }
        }
    }
    let mut parts = vec![("Bark", bark), ("Leaves", leaf)];
    if flowers {
        parts.push(("Plant", bloom));
    }
    ModelData::of(parts)
}

/// A boulder: a lumpy, flattened ball of grey stone with lichen on its upper side. About 2.2 m tall.
pub fn rock(seed: u32) -> ModelData {
    let mut r = Rand::new(seed);
    let mut t = Tris::new();
    let (w, h, d) = (1.6 + r.next() * 0.5, 1.15, 1.3 + r.next() * 0.4);
    let sd = seed as f32;
    t.lump([0.0, h * 0.85, 0.0], [w, h, d], 14, 0.32, sd, &mut |lat, lon| {
        let n = noise(lat * 9.0, lon * 23.0, sd + 5.0);
        if lat < 0.35 && n > 0.62 {
            LICHEN
        } else if lat > 0.75 && n > 0.5 {
            MOSS
        } else if n < 0.33 {
            ROCK_B
        } else if n > 0.7 {
            ROCK_C
        } else {
            ROCK_A
        }
    });
    // a smaller stone leaning on it
    let a = r.next() * std::f32::consts::TAU;
    t.lump([a.cos() * w * 0.9, 0.35, a.sin() * d * 0.9], [0.6, 0.45, 0.5], 10, 0.3, sd + 9.0, &mut |_, lon| if lon < 0.5 { ROCK_A } else { ROCK_B });
    ModelData::of(vec![("Stone", t)])
}

/// A fern: fronds arching out from one crown, each a midrib with paired leaflets. About 3 m in its own units
/// (placed at a fifth of that).
pub fn fern(seed: u32) -> ModelData {
    let mut r = Rand::new(seed);
    let mut t = Tris::new();
    let fronds = 9;
    for k in 0..fronds {
        let a = k as f32 / fronds as f32 * std::f32::consts::TAU + r.next() * 0.5;
        let (ca, sa) = (a.cos(), a.sin());
        let lenf = 2.4 + r.next() * 0.6;
        let rise = 0.9 + r.next() * 0.5;
        let col = if r.next() < 0.5 { TUFT_A } else { TUFT_B };
        let at = |s: f32| -> V3 {
            let out = s * lenf;
            [ca * out, rise * 2.0 * s * (1.0 - s * 0.75) * lenf * 1.1 + 0.05, sa * out]
        };
        let n = 10;
        for i in 0..n {
            let (s0, s1) = (i as f32 / n as f32, (i + 1) as f32 / n as f32);
            let (p0, p1) = (at(s0), at(s1));
            t.prism(p0, p1, 0.03, 0.025, a, TUFT_B, false);
            // a pair of leaflets, longest in the middle of the frond
            let w = 0.42 * (1.0 - (s0 * 2.0 - 0.9).abs()).max(0.15);
            for side in [-1.0f32, 1.0] {
                let tip = [p0[0] - sa * w * side + ca * 0.1, p0[1] - 0.02, p0[2] + ca * w * side + sa * 0.1];
                t.tri(p0, p1, tip, col);
            }
        }
    }
    ModelData::of(vec![("Plant", t)])
}

/// A big-leaved plant (a dock): broad leaves on stalks from one crown, and a seed spike. About 3.6 m in its own
/// units (placed at a quarter of that).
pub fn big_plant(seed: u32) -> ModelData {
    let mut r = Rand::new(seed);
    let mut t = Tris::new();
    for k in 0..7 {
        let a = k as f32 * 0.9 + r.next() * 0.4;
        let (ca, sa) = (a.cos(), a.sin());
        let l = 2.0 + r.next() * 0.8;
        let base = [ca * 0.2, 0.0, sa * 0.2];
        let mid = [ca * l * 0.35, 1.3 + r.next() * 0.6, sa * l * 0.35];
        t.prism(base, mid, 0.06, 0.05, a, LEAF_B, false);
        let tip = [ca * l, mid[1] + 0.4 - r.next() * 0.9, sa * l];
        let w = 0.55 + r.next() * 0.2;
        let side = |f: f32, s: f32| -> V3 {
            let p = super::lerp3(mid, tip, f);
            [p[0] - sa * w * s, p[1] + 0.12, p[2] + ca * w * s]
        };
        let col = if r.next() < 0.5 { LEAF_A } else { LEAF_B };
        t.quad(mid, side(0.4, 1.0), side(0.75, 0.7), tip, col);
        t.quad(mid, tip, side(0.75, -0.7), side(0.4, -1.0), super::shade(col, 0.9));
    }
    t.prism([0.0, 0.0, 0.0], [0.1, 3.5, 0.05], 0.05, 0.02, 0.0, hex_rust(), true);
    ModelData::of(vec![("Plant", t)])
}

fn hex_rust() -> Rgb {
    super::hex(0x8a5a32)
}

/// Lily pads round a flower, for still water. About 0.25 m tall, 1.2 m across.
pub fn lily(seed: u32) -> ModelData {
    let mut r = Rand::new(seed);
    let mut t = Tris::new();
    for k in 0..6 {
        let a = k as f32 * 1.05 + r.next() * 0.5;
        let d = if k == 0 { 0.0 } else { 0.35 + r.next() * 0.2 };
        let (cx, cz) = (a.cos() * d, a.sin() * d);
        let rad = 0.18 + r.next() * 0.1;
        let notch = r.next() * std::f32::consts::TAU;
        let n = 12;
        for j in 0..n {
            let a0 = notch + 0.35 + j as f32 / n as f32 * (std::f32::consts::TAU - 0.7);
            let a1 = notch + 0.35 + (j + 1) as f32 / n as f32 * (std::f32::consts::TAU - 0.7);
            t.tri([cx, 0.02, cz], [cx + a1.cos() * rad, 0.02, cz + a1.sin() * rad], [cx + a0.cos() * rad, 0.02, cz + a0.sin() * rad], if j % 3 == 0 { LEAF_B } else { LEAF_A });
        }
    }
    // the flower: two rings of pointed petals
    for (ring, (rr, up)) in [(0.12f32, 0.1f32), (0.08, 0.16)].iter().enumerate() {
        for k in 0..8 {
            let a = k as f32 / 8.0 * std::f32::consts::TAU + ring as f32 * 0.4;
            let tip = [a.cos() * rr, *up + 0.08, a.sin() * rr];
            let l = [(a - 0.3).cos() * rr * 0.4, 0.06, (a - 0.3).sin() * rr * 0.4];
            let rgt = [(a + 0.3).cos() * rr * 0.4, 0.06, (a + 0.3).sin() * rr * 0.4];
            t.tri(l, tip, rgt, if ring == 0 { DAISY } else { PINK });
        }
    }
    t.prism([0.0, 0.05, 0.0], [0.0, 0.25, 0.0], 0.03, 0.02, 0.0, EYE, true);
    ModelData::of(vec![("Plant", t)])
}

/// A flower as the meadow's: a stem, five petals round an eye, tilted a little.
fn flower(t: &mut Tris, r: &mut Rand, x: f32, z: f32, h: f32, f: Rgb, size: f32) {
    let lean = (0.02 + r.next() * 0.05) * size;
    let a = r.next() * std::f32::consts::TAU;
    let (tx, tz) = (x + a.cos() * lean, z + a.sin() * lean);
    let big = if f == CLOVER { 0.035 } else { 0.045 + r.next() * 0.02 } * size;
    let tilt = 0.25;
    let spin = r.next() * 2.0;
    t.prism([x, 0.0, z], [tx, h, tz], 0.006 * size, 0.005 * size, spin, TUFT_B, false);
    let ring = |k: f32, rr: f32| -> V3 {
        let q = k / 5.0 * std::f32::consts::TAU + a;
        [tx + q.cos() * rr, h + q.sin() * rr * tilt + 0.004 * size, tz + q.sin() * rr]
    };
    let eye = [tx, h + 0.016 * size, tz];
    for k in 0..5 {
        let k = k as f32;
        let (tip, l, rr) = (ring(k + 0.5, big), ring(k, big * 0.45), ring(k + 1.0, big * 0.45));
        t.tri(eye, l, tip, f);
        t.tri(eye, tip, rr, f);
    }
    let eye_col = if f == DAISY || f == CORNFLOWER { EYE } else { EYE_DARK };
    t.prism([tx, h + 0.004 * size, tz], eye, 0.013 * size, 0.005 * size, a, eye_col, false);
}

/// Flowers: a group (several stems in drifts of one colour) or a single stem. `size` scales the flower heads so
/// they read at the scale the model is placed at (its own units are about four times life size).
pub fn flowers(seed: u32, group: bool, colour: Rgb) -> ModelData {
    let mut r = Rand::new(seed);
    let mut t = Tris::new();
    let size = 4.0;
    let n = if group { 9 } else { 2 };
    for k in 0..n {
        let a = k as f32 * 2.4 + r.next();
        let d = if k == 0 { 0.0 } else { (0.15 + r.next() * 0.35) * if group { 1.0 } else { 0.4 } };
        let h = (0.2 + r.next() * 0.28) * size * 0.5;
        flower(&mut t, &mut r, a.cos() * d, a.sin() * d, h, colour, size);
        // leaves at the foot
        let b = r.next() * std::f32::consts::TAU;
        blade(&mut t, a.cos() * d, a.sin() * d, h * 0.35, b.cos() * 0.08, b.sin() * 0.08, 0.02, TUFT_A);
    }
    ModelData::of(vec![("Plant", t)])
}

/// A blade of grass: two crossed tapering strips (4 triangles), from (x, 0, z) leaning (dx, dz) to height h.
#[allow(clippy::too_many_arguments)]
pub fn blade(t: &mut Tris, x: f32, z: f32, h: f32, dx: f32, dz: f32, w: f32, c: Rgb) {
    let (tx, tz) = (x + dx, z + dz);
    let (mx, mz, my) = (x + dx * 0.4, z + dz * 0.4, h * 0.55);
    for (ax, az) in [(w, 0.0), (0.0, w)] {
        t.tri([x - ax, 0.0, z - az], [x + ax, 0.0, z + az], [mx + ax * 0.6, my, mz + az * 0.6], c);
        t.tri([x - ax, 0.0, z - az], [mx + ax * 0.6, my, mz + az * 0.6], [tx, h, tz], c);
    }
}

/// A grass clump: tufts of 3 to 5 single blades. `wispy` is thinner and more open; `tall` taller. Built at about
/// twice life size (it is placed at around half scale).
pub fn grass(seed: u32, tall: bool, wispy: bool) -> ModelData {
    let mut r = Rand::new(seed);
    let mut t = Tris::new();
    let tufts = if wispy { 4 } else { 6 };
    let cols = [TUFT_A, TUFT_B, TUFT_C, TUFT_D];
    for k in 0..tufts {
        let a = k as f32 * 2.3 + r.next();
        let d = if k == 0 { 0.0 } else { 0.08 + r.next() * if wispy { 0.3 } else { 0.18 } };
        let (x, z) = (a.cos() * d, a.sin() * d);
        let n = 3 + r.below(3);
        let hh = (0.24 + r.next() * 0.24) * if tall { 1.6 } else { 1.0 } * 1.8;
        let c = cols[r.below(4)];
        for b in 0..n {
            let q = b as f32 / n as f32 * std::f32::consts::TAU + r.next() * 0.8;
            let h = hh * (0.6 + r.next() * 0.5);
            let lean = h * (0.15 + r.next() * if wispy { 0.55 } else { 0.35 });
            let w = (0.014 + r.next() * 0.008) * if wispy { 0.7 } else { 1.0 };
            let col = if r.next() < 0.3 { cols[r.below(4)] } else { c };
            blade(&mut t, x + q.cos() * 0.02, z + q.sin() * 0.02, h, q.cos() * lean, q.sin() * lean, w, col);
        }
    }
    ModelData::of(vec![("Plant", t)])
}

/// A clump of clover: low trefoil leaves on short stalks and a few purple heads. Built at about 2.5 times life
/// size.
pub fn clover(seed: u32) -> ModelData {
    let mut r = Rand::new(seed);
    let mut t = Tris::new();
    for k in 0..14 {
        let a = k as f32 * 2.4 + r.next();
        let d = r.next() * 0.45;
        let (x, z) = (a.cos() * d, a.sin() * d);
        let h = 0.12 + r.next() * 0.18;
        t.prism([x, 0.0, z], [x, h, z], 0.012, 0.01, 0.0, TUFT_B, false);
        let col = if r.next() < 0.5 { TUFT_A } else { TUFT_C };
        for l in 0..3 {
            let q = l as f32 / 3.0 * std::f32::consts::TAU + a;
            let tip = [x + q.cos() * 0.11, h + 0.01, z + q.sin() * 0.11];
            let left = [x + (q - 0.6).cos() * 0.07, h + 0.02, z + (q - 0.6).sin() * 0.07];
            let right = [x + (q + 0.6).cos() * 0.07, h + 0.02, z + (q + 0.6).sin() * 0.07];
            t.tri([x, h, z], left, tip, col);
            t.tri([x, h, z], tip, right, col);
        }
        if k % 4 == 0 {
            t.prism([x, h, z], [x, h + 0.14, z], 0.012, 0.01, 0.0, TUFT_B, false);
            t.ellipsoid([x, h + 0.18, z], [0.045, 0.055, 0.045], 0.0, 6, &mut |_, _| CLOVER, false);
        }
    }
    ModelData::of(vec![("Plant", t)])
}

/// Mushrooms: a few caps on stems (`shelf` false), or bracket fungus in shelves on a rotten stump (`shelf`).
pub fn mushrooms(seed: u32, shelf: bool) -> ModelData {
    let mut r = Rand::new(seed);
    let (mut t, mut wood) = (Tris::new(), Tris::new());
    if shelf {
        wood.cylinder(1, [0.0, 0.2, 0.0], 0.16, 0.4, 8, BARK_DARK, TRUNK);
        for k in 0..5 {
            let a = k as f32 * 1.3 + r.next() * 0.4;
            let y = 0.08 + k as f32 * 0.07;
            let c = [a.cos() * 0.17, y, a.sin() * 0.17];
            let col = if k % 2 == 0 { super::hex(0xf0a030) } else { super::hex(0xf6c84a) };
            t.ellipsoid(c, [0.11, 0.025, 0.08], -a, 8, &mut |_, _| col, false);
        }
        ModelData::of(vec![("Bark", wood), ("Fungus", t)])
    } else {
        for k in 0..4 {
            let a = k as f32 * 1.7 + r.next();
            let d = if k == 0 { 0.0 } else { 0.06 + r.next() * 0.08 };
            let (x, z) = (a.cos() * d, a.sin() * d);
            let h = 0.12 + r.next() * 0.14;
            t.prism([x, 0.0, z], [x, h, z], 0.018, 0.015, 0.0, super::hex(0xeee4d0), false);
            let cap = if r.next() < 0.6 { super::hex(0xa0603a) } else { super::hex(0xc4884e) };
            let rr = 0.05 + r.next() * 0.04;
            t.ellipsoid([x, h, z], [rr, rr * 0.55, rr], 0.0, 8, &mut |lat, _| if lat < 0.5 { cap } else { super::hex(0xe8dcc4) }, false);
        }
        ModelData::of(vec![("Fungus", t)])
    }
}

/// A pebble: a flattened round stone, or a squarish one. About 0.1 m tall.
pub fn pebble(seed: u32, square: bool) -> ModelData {
    let mut r = Rand::new(seed);
    let mut t = Tris::new();
    let col = [ROCK_A, ROCK_B, ROCK_C][r.below(3)];
    if square {
        let a = r.next();
        t.obox([0.0, 0.06, 0.0], [a.cos(), 0.08, a.sin()], [0.0, 1.0, 0.0], [-a.sin(), 0.0, a.cos()], [0.09, 0.06, 0.07], col);
    } else {
        t.lump([0.0, 0.045, 0.0], [0.09, 0.05, 0.07], 8, 0.15, seed as f32, &mut |lat, _| if lat < 0.4 { super::shade(col, 1.08) } else { col });
    }
    ModelData::of(vec![("Stone", t)])
}
