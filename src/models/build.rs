//! Medieval timber and stone buildings and the things round them (first pass, in the asset rules' way: every
//! piece is a real piece at its real size — posts, rails, braces, infill panels, courses of stone, rows of
//! shingles or tiles — so a break shows what a wall is made of). Fronts face +z.

use super::pal::*;
use super::{mix, noise, shade, ModelData, Rand, Rgb, Tris, V3};

/// What a roof is covered with.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Roof {
    /// split-wood shingles (city houses)
    Shingle,
    /// red-brown clay tiles (city houses)
    Tile,
    /// grey stone slate (towers and big buildings)
    Slate,
    /// straw thatch (the farm)
    Thatch,
}

/// A stone wall in the x-y plane at z (its outer face toward +z when `out` is 1, -z when -1), from x0 to x1 and
/// y0 to y1, `t` thick: a core box with each course of stone drawn on the outer face (running bond).
#[allow(clippy::too_many_arguments)]
fn stone_wall_x(st: &mut Tris, x0: f32, x1: f32, y0: f32, y1: f32, z: f32, out: f32, t: f32, seed: u32) {
    let zi = z - out * t;
    st.bx(x0, y0, z.min(zi), x1, y1, z.max(zi), MORTAR, ASHLAR);
    courses(st, x0, x1, y0, y1, seed, &mut |a, b, ya, yb, c| {
        let zf = z + out * 0.012;
        if out > 0.0 {
            st_quad(a, b, ya, yb, zf, c)
        } else {
            st_quad(b, a, ya, yb, zf, c)
        }
    });
}

/// The same for a wall in the z-y plane at x (outer face toward +x when `out` is 1).
#[allow(clippy::too_many_arguments)]
fn stone_wall_z(st: &mut Tris, z0: f32, z1: f32, y0: f32, y1: f32, x: f32, out: f32, t: f32, seed: u32) {
    let xi = x - out * t;
    st.bx(x.min(xi), y0, z0, x.max(xi), y1, z1, MORTAR, ASHLAR);
    let mut faces: Vec<([V3; 4], Rgb)> = Vec::new();
    courses(st, z0, z1, y0, y1, seed, &mut |a, b, ya, yb, c| {
        let xf = x + out * 0.012;
        let q = if out > 0.0 { [[xf, ya, b], [xf, ya, a], [xf, yb, a], [xf, yb, b]] } else { [[xf, ya, a], [xf, ya, b], [xf, yb, b], [xf, yb, a]] };
        faces.push((q, c));
        None
    });
    for (q, c) in faces {
        st.quad(q[0], q[1], q[2], q[3], c);
    }
}

fn st_quad(a: f32, b: f32, ya: f32, yb: f32, z: f32, c: Rgb) -> Option<([V3; 4], Rgb)> {
    Some(([[a, ya, z], [b, ya, z], [b, yb, z], [a, yb, z]], c))
}

/// Lays courses of stone over a face from u0 to u1, y0 to y1: blocks 0.3 m tall and 0.4–0.8 m long, each a shade
/// of its own with a mortar joint round it; `put` returns the quad to draw for a block (or draws it itself).
fn courses(st: &mut Tris, u0: f32, u1: f32, y0: f32, y1: f32, seed: u32, put: &mut dyn FnMut(f32, f32, f32, f32, Rgb) -> Option<([V3; 4], Rgb)>) {
    let mut r = Rand::new(seed);
    let mut y = y0;
    let mut row = 0;
    while y < y1 - 0.05 {
        let yb = (y + 0.3).min(y1);
        let mut u = u0 + if row % 2 == 1 { 0.0 } else { -0.2 };
        while u < u1 {
            let l = 0.4 + r.next() * 0.4;
            let (a, b) = (u.max(u0) + 0.012, (u + l).min(u1) - 0.012);
            if b > a + 0.05 {
                let c = mix(ASHLAR, ASHLAR_B, r.next()) ;
                let c = shade(c, 0.92 + r.next() * 0.16);
                if let Some((q, c)) = put(a, b, y + 0.012, yb - 0.012, c) {
                    st.quad(q[0], q[1], q[2], q[3], c);
                }
            }
            u += l;
        }
        y = yb;
        row += 1;
    }
}

/// A timber-framed wall in the x-y plane at z, outer face toward `out`: an infill panel (plaster), and oak posts,
/// a sill, a middle rail, a head plate and corner braces standing a little proud of it. `holes` are the openings
/// (x0, x1, y0, y1) where no infill is put.
#[allow(clippy::too_many_arguments)]
fn timber_wall_x(wood: &mut Tris, fill: &mut Tris, x0: f32, x1: f32, y0: f32, y1: f32, z: f32, out: f32, plaster: Rgb, holes: &[(f32, f32, f32, f32)]) {
    let t = 0.18;
    let zi = z - out * t;
    let (za, zb) = (z.min(zi) + 0.02, z.max(zi) - 0.02);
    // infill, in panels between the posts, leaving the openings
    let posts = posts_along(x0, x1);
    for k in 1..posts.len() {
        let (pa, pb) = (posts[k - 1] + 0.08, posts[k] - 0.08);
        let mut ys = vec![y0 + 0.2, (y0 + y1) / 2.0 - 0.06, (y0 + y1) / 2.0 + 0.06, y1 - 0.2];
        ys.dedup();
        for (ya, yb) in [(ys[0], ys[1]), (ys[2], ys[3])] {
            if yb <= ya {
                continue;
            }
            let cut = holes.iter().find(|h| h.0 < pb && h.1 > pa && h.2 < yb && h.3 > ya);
            if let Some(h) = cut {
                // infill round the opening only
                for (a, b, c, d) in [(pa, pb, ya, h.2.max(ya)), (pa, pb, h.3.min(yb), yb), (pa, h.0.max(pa), ya, yb), (h.1.min(pb), pb, ya, yb)] {
                    if b - a > 0.02 && d - c > 0.02 {
                        fill.bx(a, c, za, b, d, zb, plaster, plaster);
                    }
                }
            } else {
                fill.bx(pa, ya, za, pb, yb, zb, plaster, plaster);
            }
        }
    }
    let (zo0, zo1) = (z.min(zi) - 0.01, z.max(zi) + 0.01);
    for &p in &posts {
        wood.bx(p - 0.08, y0, zo0, p + 0.08, y1, zo1, OAK_BEAM, OAK_BEAM);
    }
    for (ya, yb) in [(y0, y0 + 0.2), ((y0 + y1) / 2.0 - 0.06, (y0 + y1) / 2.0 + 0.06), (y1 - 0.2, y1)] {
        // rails stop at openings
        let mut a = x0;
        let mut spans = Vec::new();
        let mut cuts: Vec<&(f32, f32, f32, f32)> = holes.iter().filter(|h| h.2 < yb && h.3 > ya).collect();
        cuts.sort_by(|p, q| p.0.partial_cmp(&q.0).unwrap());
        for h in cuts {
            spans.push((a, h.0));
            a = h.1;
        }
        spans.push((a, x1));
        for (sa, sb) in spans {
            if sb - sa > 0.05 {
                wood.bx(sa, ya, zo0, sb, yb, zo1, OAK_BEAM, OAK_BEAM);
            }
        }
    }
    // corner braces (from the sill near each end up to the post)
    let zm = (zo0 + zo1) / 2.0;
    let h = y1 - y0;
    if x1 - x0 > 1.8 && holes.iter().all(|o| o.0 > x0 + 1.1) {
        wood.beam([x0 + 0.1, y0 + 0.2, zm], [x0 + 1.0, y0 + h * 0.5 - 0.06, zm], 0.14, 0.16, OAK_BEAM);
    }
    if x1 - x0 > 1.8 && holes.iter().all(|o| o.1 < x1 - 1.1) {
        wood.beam([x1 - 0.1, y0 + 0.2, zm], [x1 - 1.0, y0 + h * 0.5 - 0.06, zm], 0.14, 0.16, OAK_BEAM);
    }
}

/// Posts every 1.1 m or so, at both ends.
fn posts_along(a: f32, b: f32) -> Vec<f32> {
    let n = ((b - a) / 1.1).round().max(1.0) as usize;
    (0..=n).map(|k| a + 0.08 + (b - a - 0.16) * k as f32 / n as f32).collect()
}

/// Turns a wall built along x into one along z: (x, y, z) -> (z', y, x') with the outer face toward +x or -x.
fn swap_xz(t: &Tris) -> Tris {
    let mut o = Tris::new();
    for v in t.a.chunks_exact(18) {
        // swapping x and z mirrors the triangle: put it back the right way round
        let p = |k: usize| [v[k * 6 + 2], v[k * 6 + 1], v[k * 6]];
        let c = [v[3], v[4], v[5]];
        o.tri(p(0), p(2), p(1), c);
    }
    o
}

/// A window: dark panes in a frame, a sill and a shutter each side; centred at (x, y) on the face z (out ±1).
fn window(wood: &mut Tris, x: f32, y: f32, z: f32, out: f32, w: f32, h: f32, shutters: bool) {
    let zf = z + out * 0.02;
    let (za, zb) = (zf.min(z - out * 0.14), zf.max(z - out * 0.14));
    wood.bx(x - w / 2.0, y - h / 2.0, za, x + w / 2.0, y + h / 2.0, zb, GLASS, GLASS);
    // frame and a mullion
    let fz = (z - out * 0.02, z + out * 0.05);
    let (fa, fb) = (fz.0.min(fz.1), fz.0.max(fz.1));
    for (x0, x1, y0, y1) in [
        (x - w / 2.0 - 0.06, x + w / 2.0 + 0.06, y - h / 2.0 - 0.08, y - h / 2.0),
        (x - w / 2.0 - 0.06, x + w / 2.0 + 0.06, y + h / 2.0, y + h / 2.0 + 0.06),
        (x - w / 2.0 - 0.06, x - w / 2.0, y - h / 2.0, y + h / 2.0),
        (x + w / 2.0, x + w / 2.0 + 0.06, y - h / 2.0, y + h / 2.0),
        (x - 0.025, x + 0.025, y - h / 2.0, y + h / 2.0),
    ] {
        wood.bx(x0, y0, fa, x1, y1, fb, OAK_BEAM, OAK_BEAM);
    }
    if shutters {
        let sz = (z + out * 0.02, z + out * 0.06);
        for s in [-1.0f32, 1.0] {
            let xa = x + s * (w / 2.0 + 0.08);
            let xb = xa + s * w / 2.0;
            wood.bx(xa.min(xb), y - h / 2.0, sz.0.min(sz.1), xa.max(xb), y + h / 2.0, sz.0.max(sz.1), SHUTTER, SHUTTER);
        }
    }
}

/// A plank door with iron straps, at x (centre) on the face z.
fn door(wood: &mut Tris, x: f32, y0: f32, z: f32, out: f32, w: f32, h: f32) {
    let za = z - out * 0.1;
    let zb = z + out * 0.03;
    let n = (w / 0.18).round() as usize;
    for k in 0..n {
        let a = x - w / 2.0 + w * k as f32 / n as f32;
        let c = if k % 2 == 0 { DOOR } else { shade(DOOR, 0.9) };
        wood.bx(a + 0.005, y0, za.min(zb), a + w / n as f32 - 0.005, y0 + h, za.max(zb), c, c);
    }
    for y in [y0 + 0.3, y0 + h - 0.35] {
        let zs = z + out * 0.05;
        wood.bx(x - w / 2.0, y, zs.min(zb), x + w / 2.0 - 0.1, y + 0.06, zs.max(zb), IRON, IRON);
    }
    // the frame
    let (fa, fb) = ((z - out * 0.05).min(z + out * 0.06), (z - out * 0.05).max(z + out * 0.06));
    wood.bx(x - w / 2.0 - 0.12, y0, fa, x - w / 2.0, y0 + h + 0.12, fb, OAK_BEAM, OAK_BEAM);
    wood.bx(x + w / 2.0, y0, fa, x + w / 2.0 + 0.12, y0 + h + 0.12, fb, OAK_BEAM, OAK_BEAM);
    wood.bx(x - w / 2.0 - 0.12, y0 + h, fa, x + w / 2.0 + 0.12, y0 + h + 0.14, fb, OAK_BEAM, OAK_BEAM);
}

/// A gable roof over x0..x1 × z0..z1 with its ridge along x at height `ridge`, eaves at `eave`; the covering
/// in rows, gable boards, and the gable ends filled (in `gable` colour, timber-framed or stone).
#[allow(clippy::too_many_arguments)]
fn gable_roof(roof: &mut Tris, wood: &mut Tris, x0: f32, x1: f32, z0: f32, z1: f32, eave: f32, ridge: f32, kind: Roof, seed: u32) {
    let mut r = Rand::new(seed);
    let zc = (z0 + z1) / 2.0;
    let (ov, gov) = (if kind == Roof::Thatch { 0.55 } else { 0.4 }, 0.3);
    let run = (z1 - z0) / 2.0;
    let pitch = (ridge - eave) / run;
    let (xa, xb) = (x0 - gov, x1 + gov);
    let thick = match kind {
        Roof::Thatch => 0.35,
        _ => 0.06,
    };
    // the deck (boards under the covering)
    for side in [-1.0f32, 1.0] {
        let ze = zc + side * (run + ov);
        let ye = ridge - (run + ov) * pitch;
        let n_up = [0.0, 1.0, 0.0];
        let _ = n_up;
        let (pa, pb, pc, pd) = ([xa, ye, ze], [xb, ye, ze], [xb, ridge, zc], [xa, ridge, zc]);
        if side > 0.0 {
            wood.quad(pa, pb, pc, pd, WOOD_DARK);
            wood.quad(pa, pd, pc, pb, WOOD_DARK);
        } else {
            wood.quad(pa, pd, pc, pb, WOOD_DARK);
            wood.quad(pa, pb, pc, pd, WOOD_DARK);
        }
        // the covering in rows from the eave up
        let slope_len = (run + ov) * (1.0 + pitch * pitch).sqrt();
        let row = match kind {
            Roof::Shingle => 0.2,
            Roof::Tile => 0.28,
            Roof::Slate => 0.16,
            Roof::Thatch => 0.45,
        };
        let nrows = (slope_len / row).ceil() as usize;
        // a point on the slope: s along x (0..1 of xa..xb), d down the slope from the ridge (m), lift off the deck
        let at = |u: f32, d: f32, lift: f32| -> V3 {
            let f = d / slope_len;
            let z = zc + side * (run + ov) * f;
            let y = ridge - (run + ov) * pitch * f;
            // the slope's outward normal
            let nl = (1.0 + pitch * pitch).sqrt();
            [u, y + lift / nl, z + side * pitch * lift / nl]
        };
        for k in 0..nrows {
            let d1 = slope_len - k as f32 * row;
            let d0 = (d1 - row * 1.35).max(0.0);
            let lift = thick + 0.015 * (k % 2) as f32;
            match kind {
                Roof::Tile => {
                    // barrel tiles: a ridge every 0.25 m, light on the crest and dark in the trough
                    let n = ((xb - xa) / 0.25).ceil() as usize;
                    for j in 0..n {
                        let ua = xa + (xb - xa) * j as f32 / n as f32;
                        let ub = xa + (xb - xa) * (j + 1) as f32 / n as f32;
                        let um = (ua + ub) / 2.0;
                        let c = shade(mix(TILE, TILE_B, r.next()), 0.95 + r.next() * 0.1);
                        let (q0, q1, q2, q3) = (at(ua, d1, lift), at(um, d1, lift + 0.06), at(um, d0, lift + 0.06), at(ua, d0, lift));
                        let (q4, q5) = (at(ub, d1, lift), at(ub, d0, lift));
                        tri_out(roof, q0, q1, q2, q3, side, shade(c, 0.88));
                        tri_out(roof, q1, q4, q5, q2, side, c);
                    }
                }
                _ => {
                    let seg = match kind {
                        Roof::Shingle => 0.22,
                        Roof::Slate => 0.3,
                        _ => 0.9,
                    };
                    let n = ((xb - xa) / seg).ceil() as usize;
                    for j in 0..n {
                        let ua = xa + (xb - xa) * j as f32 / n as f32 + if kind == Roof::Thatch { 0.0 } else { 0.006 };
                        let ub = xa + (xb - xa) * (j + 1) as f32 / n as f32 - if kind == Roof::Thatch { 0.0 } else { 0.006 };
                        let base = match kind {
                            Roof::Shingle => mix(SHINGLE, SHINGLE_B, r.next()),
                            Roof::Slate => mix(SLATE, SLATE_B, r.next()),
                            _ => mix(THATCH, THATCH_B, noise(ua * 1.3, d1 * 2.0, seed as f32)),
                        };
                        let c = shade(base, 0.93 + r.next() * 0.12);
                        let lip = if kind == Roof::Thatch { 0.0 } else { 0.025 };
                        tri_out(roof, at(ua, d1, lift + lip), at(ub, d1, lift + lip), at(ub, d0, lift), at(ua, d0, lift), side, c);
                        // the lip at the row's foot
                        tri_out(roof, at(ua, d1, 0.0), at(ub, d1, 0.0), at(ub, d1, lift + lip), at(ua, d1, lift + lip), side, shade(c, 0.7));
                    }
                }
            }
        }
    }
    // the ridge: a roll of straw for thatch, a capping otherwise
    match kind {
        Roof::Thatch => roof.cylinder(0, [(xa + xb) / 2.0, ridge + thick * 0.8, zc], 0.28, xb - xa, 8, THATCH_B, THATCH_B),
        Roof::Tile => roof.cylinder(0, [(xa + xb) / 2.0, ridge + 0.09, zc], 0.11, xb - xa, 6, TILE_B, TILE_B),
        _ => roof.bx(xa, ridge, zc - 0.12, xb, ridge + 0.12, zc + 0.12, shade(if kind == Roof::Slate { SLATE } else { SHINGLE_B }, 0.85), shade(if kind == Roof::Slate { SLATE } else { SHINGLE_B }, 0.85)),
    }
    // barge (rake) boards along each gable edge
    for x in [xa, xb] {
        for side in [-1.0f32, 1.0] {
            let ze = zc + side * (run + ov);
            let ye = ridge - (run + ov) * pitch;
            wood.beam([x, ye, ze], [x, ridge, zc], 0.05, 0.22, WOOD_DARK);
        }
    }
}

/// A quad on a roof slope whose outside is toward +z (side 1) or -z (side -1).
fn tri_out(t: &mut Tris, a: V3, b: V3, c: V3, d: V3, side: f32, col: Rgb) {
    if side > 0.0 {
        t.quad(a, d, c, b, col);
    } else {
        t.quad(a, b, c, d, col);
    }
}

/// The triangle of wall under each gable end (x = x0 and x = x1), from `eave` to `ridge`.
#[allow(clippy::too_many_arguments)]
fn gable_ends(wood: &mut Tris, fill: &mut Tris, x0: f32, x1: f32, z0: f32, z1: f32, eave: f32, ridge: f32, plaster: Rgb) {
    let zc = (z0 + z1) / 2.0;
    for (x, out) in [(x0, -1.0f32), (x1, 1.0)] {
        let xi = x - out * 0.18;
        for xx in [x, xi] {
            let (a, b, c) = ([xx, eave, z0], [xx, eave, z1], [xx, ridge, zc]);
            if (xx == x) == (out > 0.0) {
                fill.tri(a, c, b, plaster);
            } else {
                fill.tri(a, b, c, plaster);
            }
        }
        // a king post and two struts
        let xo = x + out * 0.02;
        wood.beam([xo, eave, zc], [xo, ridge, zc], 0.16, 0.16, OAK_BEAM);
        wood.beam([xo, eave, z0 + 0.1], [xo, eave + (ridge - eave) * 0.55, zc - 0.1], 0.12, 0.16, OAK_BEAM);
        wood.beam([xo, eave, z1 - 0.1], [xo, eave + (ridge - eave) * 0.55, zc + 0.1], 0.12, 0.16, OAK_BEAM);
    }
}

/// A stone chimney stack at (x, z), from the ground to `top`.
fn chimney(st: &mut Tris, x: f32, z: f32, top: f32, seed: u32) {
    let w = 0.45;
    stone_wall_x(st, x - w, x + w, 0.0, top, z + w, 1.0, 2.0 * w, seed);
    st.bx(x - w - 0.06, top - 0.18, z - w - 0.06, x + w + 0.06, top, z + w + 0.06, ASHLAR_B, ASHLAR_B);
    st.bx(x - 0.2, top, z - 0.2, x + 0.2, top + 0.02, z + 0.2, hex_soot(), hex_soot());
}

fn hex_soot() -> Rgb {
    super::hex(0x2a2522)
}

/// One of the Bridge City's houses (and the farmhouse): `w` wide along its front (x), `l` deep (z), `storeys`
/// tall. The ground storey is stone (`stone_ground`) or timber-framed on a stone plinth; storeys above are
/// timber-framed with plaster infill and jettied out over the street; a steep gable roof (pitch 1.1) with its
/// ridge along the front, and a chimney. Stands on y = 0.
pub fn house(w: f32, l: f32, storeys: usize, stone_ground: bool, roof: Roof, plaster: Rgb, seed: u32) -> ModelData {
    let mut r = Rand::new(seed);
    let (mut wood, mut fill, mut st, mut cover) = (Tris::new(), Tris::new(), Tris::new(), Tris::new());
    let (x0, x1, z0, z1) = (-w / 2.0, w / 2.0, -l / 2.0, l / 2.0);
    let ground_h = if storeys == 1 { 2.6 } else { 3.0 };
    let upper_h = 2.8;
    let jetty = 0.3;
    // plinth
    stone_wall_x(&mut st, x0 - 0.05, x1 + 0.05, 0.0, 0.45, z1 + 0.05, 1.0, l + 0.1, seed);
    // ground storey
    let door_x = x0 + w * (0.3 + 0.4 * r.next());
    let door_w = 1.0;
    let mut y = 0.45;
    let gy1 = ground_h;
    if stone_ground {
        let t = 0.4;
        stone_wall_x(&mut st, x0, x1, y, gy1, z1, 1.0, t, seed + 1);
        stone_wall_x(&mut st, x0, x1, y, gy1, z0, -1.0, t, seed + 2);
        stone_wall_z(&mut st, z0 + t, z1 - t, y, gy1, x1, 1.0, t, seed + 3);
        stone_wall_z(&mut st, z0 + t, z1 - t, y, gy1, x0, -1.0, t, seed + 4);
        door(&mut wood, door_x, y, z1, 1.0, door_w, 2.0);
        // an arched stone opening for the door
        st.bx(door_x - door_w / 2.0 - 0.15, y + 2.0, z1 - 0.01, door_x + door_w / 2.0 + 0.15, y + 2.3, z1 + 0.05, ASHLAR_B, ASHLAR_B);
        let wx = if door_x > 0.0 { x0 + w * 0.25 } else { x1 - w * 0.25 };
        if w > 3.5 {
            window(&mut wood, wx, y + 1.4, z1, 1.0, 0.7, 0.8, false);
        }
        window(&mut wood, 0.0, y + 1.4, z0, -1.0, 0.7, 0.8, false);
    } else {
        let wx = if door_x > 0.0 { x0 + w * 0.25 } else { x1 - w * 0.25 };
        let holes_front = [(door_x - door_w / 2.0, door_x + door_w / 2.0, y, y + 2.0), (wx - 0.45, wx + 0.45, y + 1.0, y + 1.9)];
        let holes_front: Vec<_> = if w > 3.5 { holes_front.to_vec() } else { holes_front[..1].to_vec() };
        timber_wall_x(&mut wood, &mut fill, x0, x1, y, gy1, z1, 1.0, plaster, &holes_front);
        door(&mut wood, door_x, y, z1 - 0.06, 1.0, door_w, 2.0);
        if w > 3.5 {
            window(&mut wood, wx, y + 1.45, z1 - 0.06, 1.0, 0.7, 0.75, true);
        }
        timber_wall_x(&mut wood, &mut fill, x0, x1, y, gy1, z0, -1.0, plaster, &[(-0.4, 0.4, y + 1.0, y + 1.9)]);
        window(&mut wood, 0.0, y + 1.45, z0 + 0.06, -1.0, 0.7, 0.75, true);
        side_walls(&mut wood, &mut fill, x0, x1, z0, z1, y, gy1, plaster, &[]);
    }
    y = gy1;
    // upper storeys, jettied at the front
    let mut front = z1;
    for s in 1..storeys {
        let y1 = y + upper_h;
        // joist ends carrying the jetty
        let nj = (w / 0.5) as usize;
        for k in 0..=nj {
            let x = x0 + 0.1 + (w - 0.2) * k as f32 / nj as f32;
            wood.bx(x - 0.07, y - 0.18, front - 0.4, x + 0.07, y, front + jetty, OAK_BEAM, OAK_BEAM);
        }
        front += jetty;
        let nwin = ((w - 0.6) / 1.6).floor().max(1.0) as usize;
        let wins: Vec<f32> = (0..nwin).map(|k| x0 + w * (k as f32 + 0.5) / nwin as f32).collect();
        let holes: Vec<_> = wins.iter().map(|&x| (x - 0.4, x + 0.4, y + 0.9, y + 1.95)).collect();
        timber_wall_x(&mut wood, &mut fill, x0, x1, y, y1, front, 1.0, plaster, &holes);
        for &x in &wins {
            window(&mut wood, x, y + 1.42, front - 0.06, 1.0, 0.68, 0.95, s % 2 == 1);
        }
        let back_holes = [(-0.4, 0.4, y + 0.9, y + 1.95)];
        timber_wall_x(&mut wood, &mut fill, x0, x1, y, y1, z0, -1.0, plaster, &back_holes);
        window(&mut wood, 0.0, y + 1.42, z0 + 0.06, -1.0, 0.68, 0.95, false);
        side_walls(&mut wood, &mut fill, x0, x1, z0, front, y, y1, plaster, if l > 5.0 { &[0.0] } else { &[] });
        // floor boards (seen when the wall is opened)
        wood.bx(x0 + 0.1, y - 0.06, z0 + 0.1, x1 - 0.1, y, front - 0.1, WOOD, WOOD);
        y = y1;
    }
    // the roof over the top storey's footprint
    let depth = front - z0;
    let run = depth / 2.0;
    let ridge = y + run * 1.1;
    gable_ends(&mut wood, &mut fill, x0, x1, z0, front, y, ridge, plaster);
    gable_roof(&mut cover, &mut wood, x0, x1, z0, front, y, ridge, roof, seed + 7);
    // a chimney on one side, through the roof
    let cx = if door_x > 0.0 { x0 + 0.7 } else { x1 - 0.7 };
    chimney(&mut st, cx, z0 + depth * 0.35, ridge + 0.6, seed + 9);
    ModelData::of(vec![("Stone", st), ("Timber", wood), ("Plaster", fill), ("Roof", cover)])
}

/// The two side walls (x0 and x1) of a timber storey, with windows at the given z offsets from the middle.
#[allow(clippy::too_many_arguments)]
fn side_walls(wood: &mut Tris, fill: &mut Tris, x0: f32, x1: f32, z0: f32, z1: f32, y0: f32, y1: f32, plaster: Rgb, wins: &[f32]) {
    let zc = (z0 + z1) / 2.0;
    for (x, out) in [(x1, 1.0f32), (x0, -1.0)] {
        let (mut w, mut f) = (Tris::new(), Tris::new());
        // build along x in a frame where x' = z and the face is at z' = x, then swap the axes
        let holes: Vec<_> = wins.iter().map(|&o| (zc + o - 0.35, zc + o + 0.35, y0 + 0.9, y0 + 1.9)).collect();
        timber_wall_x(&mut w, &mut f, z0 + 0.18, z1 - 0.18, y0, y1, x, out, plaster, &holes);
        for &o in wins {
            window(&mut w, zc + o, y0 + 1.4, x - out * 0.06, out, 0.6, 0.85, false);
        }
        wood.a.extend_from_slice(&swap_xz(&w).a);
        fill.a.extend_from_slice(&swap_xz(&f).a);
    }
}

/// A square stone tower of `storeys` (3 m each) with arrow slits, a corbelled parapet and a slate spire.
pub fn tower(w: f32, storeys: usize, seed: u32) -> ModelData {
    let (mut st, mut wood, mut cover) = (Tris::new(), Tris::new(), Tris::new());
    let h = storeys as f32 * 3.0;
    let t = 0.6;
    let (x0, x1, z0, z1) = (-w / 2.0, w / 2.0, -w / 2.0, w / 2.0);
    stone_wall_x(&mut st, x0, x1, 0.0, h, z1, 1.0, t, seed);
    stone_wall_x(&mut st, x0, x1, 0.0, h, z0, -1.0, t, seed + 1);
    stone_wall_z(&mut st, z0 + t, z1 - t, 0.0, h, x1, 1.0, t, seed + 2);
    stone_wall_z(&mut st, z0 + t, z1 - t, 0.0, h, x0, -1.0, t, seed + 3);
    door(&mut wood, 0.0, 0.0, z1 + 0.01, 1.0, 1.0, 2.1);
    for s in 1..storeys {
        let y = s as f32 * 3.0 + 1.2;
        // slits: dark recesses on alternate faces
        let k = s % 2;
        let (sx, sz) = if k == 0 { (0.0, z1 + 0.01) } else { (x1 + 0.01, 0.0) };
        if k == 0 {
            st.bx(sx - 0.08, y, sz - 0.05, sx + 0.08, y + 0.9, sz + 0.005, hex_soot(), hex_soot());
            st.bx(sx - 0.08, y, z0 - 0.005, sx + 0.08, y + 0.9, z0 + 0.05, hex_soot(), hex_soot());
        } else {
            st.bx(sx - 0.05, y, sz - 0.08, sx + 0.005, y + 0.9, sz + 0.08, hex_soot(), hex_soot());
            st.bx(x0 - 0.005, y, sz - 0.08, x0 + 0.05, y + 0.9, sz + 0.08, hex_soot(), hex_soot());
        }
    }
    // corbels and a parapet that stands out from the walls
    let o = 0.25;
    for k in 0..12 {
        let f = (k as f32 + 0.5) / 12.0;
        let u = x0 + w * f;
        st.bx(u - 0.12, h - 0.4, z1, u + 0.12, h, z1 + o, ASHLAR_B, ASHLAR_B);
        st.bx(u - 0.12, h - 0.4, z0 - o, u + 0.12, h, z0, ASHLAR_B, ASHLAR_B);
        st.bx(x1, h - 0.4, u - 0.12, x1 + o, h, u + 0.12, ASHLAR_B, ASHLAR_B);
        st.bx(x0 - o, h - 0.4, u - 0.12, x0, h, u + 0.12, ASHLAR_B, ASHLAR_B);
    }
    stone_wall_x(&mut st, x0 - o, x1 + o, h, h + 1.0, z1 + o, 1.0, 0.35, seed + 4);
    stone_wall_x(&mut st, x0 - o, x1 + o, h, h + 1.0, z0 - o, -1.0, 0.35, seed + 5);
    stone_wall_z(&mut st, z0 - o + 0.35, z1 + o - 0.35, h, h + 1.0, x1 + o, 1.0, 0.35, seed + 6);
    stone_wall_z(&mut st, z0 - o + 0.35, z1 + o - 0.35, h, h + 1.0, x0 - o, -1.0, 0.35, seed + 7);
    // a slate spire, in rows
    let rise = if storeys > 6 { 5.0 } else { 4.0 };
    let base = h + 0.3;
    let half = w / 2.0 + 0.1;
    let mut r = Rand::new(seed + 11);
    let rows = 26;
    for k in 0..rows {
        let (f0, f1) = (k as f32 / rows as f32, (k + 1) as f32 / rows as f32);
        let (h0, h1) = (half * (1.0 - f0), half * (1.0 - f1));
        let (y0, y1) = (base + rise * f0, base + rise * f1);
        for side in 0..4 {
            let c = shade(mix(SLATE, SLATE_B, r.next()), 0.92 + r.next() * 0.14);
            let rot = |x: f32, z: f32| -> (f32, f32) {
                match side {
                    0 => (x, z),
                    1 => (z, -x),
                    2 => (-x, -z),
                    _ => (-z, x),
                }
            };
            let p = |x: f32, y: f32, z: f32| -> V3 {
                let (a, b) = rot(x, z);
                [a, y, b]
            };
            cover.quad(p(-h0, y0, h0 + 0.02), p(h0, y0, h0 + 0.02), p(h1, y1 + 0.03, h1 + 0.02), p(-h1, y1 + 0.03, h1 + 0.02), c);
        }
    }
    cover.prism([0.0, base + rise - 0.1, 0.0], [0.0, base + rise + 1.2, 0.0], 0.05, 0.02, 0.0, IRON, true);
    // floors inside, every storey
    for s in 1..storeys {
        wood.bx(x0 + t, s as f32 * 3.0 - 0.1, z0 + t, x1 - t, s as f32 * 3.0, z1 - t, WOOD, WOOD);
    }
    ModelData::of(vec![("Stone", st), ("Timber", wood), ("Roof", cover)])
}

/// A spoked wooden wheel of radius `r` on an axle along x at (x, r, z).
fn wheel(t: &mut Tris, x: f32, z: f32, r: f32) {
    let n = 12;
    for k in 0..n {
        let (a0, a1) = (k as f32 / n as f32 * std::f32::consts::TAU, (k + 1) as f32 / n as f32 * std::f32::consts::TAU);
        let p = |a: f32, rr: f32| [x, r + a.sin() * rr, z + a.cos() * rr];
        t.beam(p(a0, r - 0.04), p(a1, r - 0.04), 0.08, 0.1, WOOD_DARK);
        // an iron tyre
        t.beam(p(a0, r), p(a1, r), 0.09, 0.03, IRON);
    }
    for k in 0..8 {
        let a = k as f32 / 8.0 * std::f32::consts::TAU;
        t.beam([x, r, z], [x, r + a.sin() * (r - 0.06), z + a.cos() * (r - 0.06)], 0.035, 0.035, WOOD);
    }
    t.cylinder(0, [x, r, z], 0.1, 0.18, 8, WOOD_DARK, IRON);
}

/// A cart: a plank bed with side boards and, with `four` wheels, a wagon (the Bridge City's), else a two-wheeled
/// farm cart with shafts resting on the ground.
pub fn cart(four: bool) -> ModelData {
    let mut t = Tris::new();
    let (hw, hl) = (0.75, if four { 1.7 } else { 1.1 });
    let wr = if four { 0.45 } else { 0.6 };
    let bed = wr + 0.15;
    // the bed: planks along z
    let n = 7;
    for k in 0..n {
        let a = -hw + 2.0 * hw * k as f32 / n as f32;
        let c = if k % 2 == 0 { WOOD } else { shade(WOOD, 0.9) };
        t.bx(a + 0.005, bed, -hl, a + 2.0 * hw / n as f32 - 0.005, bed + 0.05, hl, c, c);
    }
    for x in [-hw + 0.1, hw - 0.1] {
        t.bx(x - 0.06, bed - 0.12, -hl, x + 0.06, bed, hl, WOOD_DARK, WOOD_DARK);
    }
    // side and end boards on stakes
    for s in [-1.0f32, 1.0] {
        for y in [bed + 0.1, bed + 0.32] {
            t.bx(s * hw - 0.03, y, -hl, s * hw + 0.03, y + 0.16, hl, WOOD, WOOD);
        }
        let stakes = if four { 4 } else { 3 };
        for k in 0..stakes {
            let z = -hl + 0.1 + (2.0 * hl - 0.2) * k as f32 / (stakes - 1) as f32;
            t.bx(s * hw - 0.05, bed - 0.1, z - 0.04, s * hw + 0.05, bed + 0.55, z + 0.04, WOOD_DARK, WOOD_DARK);
        }
        t.bx(-hw, bed + 0.1, s * hl - 0.03, hw, bed + 0.42, s * hl + 0.03, WOOD, WOOD);
    }
    if four {
        for z in [-hl + 0.45, hl - 0.45] {
            t.bx(-hw - 0.1, wr - 0.05, z - 0.05, hw + 0.1, wr + 0.05, z + 0.05, WOOD_DARK, WOOD_DARK);
            for x in [-hw - 0.12, hw + 0.12] {
                wheel(&mut t, x, z, wr);
            }
        }
        // the pole
        t.beam([0.0, wr, hl - 0.4], [0.0, 0.5, hl + 1.6], 0.08, 0.08, WOOD_DARK);
    } else {
        t.bx(-hw - 0.1, wr - 0.05, -0.05, hw + 0.1, wr + 0.05, 0.05, WOOD_DARK, WOOD_DARK);
        for x in [-hw - 0.12, hw + 0.12] {
            wheel(&mut t, x, 0.0, wr);
        }
        // shafts down to the ground in front, a prop at the back
        for x in [-0.45f32, 0.45] {
            t.beam([x, bed - 0.05, -hl + 0.2], [x * 1.1, 0.05, hl + 1.8], 0.07, 0.08, WOOD_DARK);
        }
        t.beam([0.0, bed, -hl + 0.1], [0.0, 0.0, -hl - 0.1], 0.07, 0.07, WOOD_DARK);
    }
    ModelData::of(vec![("Timber", t)])
}

/// A plank crate with corner battens, about 1 m.
pub fn crate_box() -> ModelData {
    let mut t = Tris::new();
    let s = 0.5;
    t.bx(-s + 0.02, 0.0, -s + 0.02, s - 0.02, 1.0, s - 0.02, WOOD, WOOD);
    for k in 0..5 {
        let y = k as f32 * 0.2;
        for (x0, z0, x1, z1) in [(-s, s - 0.02, s, s), (-s, -s, s, -s + 0.02), (-s, -s, -s + 0.02, s), (s - 0.02, -s, s, s)] {
            let c = if k % 2 == 0 { WOOD } else { shade(WOOD, 0.88) };
            t.bx(x0, y + 0.01, z0, x1, y + 0.19, z1, c, c);
        }
    }
    for (x, z) in [(-s, -s), (s, -s), (s, s), (-s, s)] {
        t.bx(x - 0.04, 0.0, z - 0.04, x + 0.04, 1.02, z + 0.04, WOOD_DARK, WOOD_DARK);
    }
    t.bx(-s, 0.98, -s, s, 1.04, s, shade(WOOD, 0.95), shade(WOOD, 0.95));
    ModelData::of(vec![("Timber", t)])
}

/// The farm's barn: `w` × `l`, timber frame clad in upright boards, big double doors in the front gable side,
/// thatched.
pub fn barn(w: f32, l: f32, seed: u32) -> ModelData {
    let mut r = Rand::new(seed);
    let (mut wood, mut st, mut cover, mut fill) = (Tris::new(), Tris::new(), Tris::new(), Tris::new());
    let (x0, x1, z0, z1) = (-w / 2.0, w / 2.0, -l / 2.0, l / 2.0);
    let wall = 3.4;
    stone_wall_x(&mut st, x0 - 0.05, x1 + 0.05, 0.0, 0.4, z1 + 0.05, 1.0, l + 0.1, seed);
    let doors = (-1.6, 1.6);
    // posts and girts
    for &(x, z) in &[(x0, z0), (x1, z0), (x1, z1), (x0, z1)] {
        wood.bx(x - 0.12, 0.4, z - 0.12, x + 0.12, wall, z + 0.12, OAK_BEAM, OAK_BEAM);
    }
    // boards: upright, 0.25 m, each its own shade; battens over the joints
    let board = |t: &mut Tris, r: &mut Rand, a: f32, b: f32, z: f32, out: f32, gap: Option<(f32, f32)>| {
        let n = ((b - a) / 0.25).ceil() as usize;
        for k in 0..n {
            let (ua, ub) = (a + (b - a) * k as f32 / n as f32, a + (b - a) * (k + 1) as f32 / n as f32);
            if let Some((g0, g1)) = gap {
                if ub > g0 && ua < g1 {
                    continue;
                }
            }
            let c = shade(mix(WOOD, WOOD_DARK, 0.35 + r.next() * 0.4), 0.95 + r.next() * 0.1);
            let (za, zb) = ((z - out * 0.04).min(z), (z - out * 0.04).max(z));
            t.bx(ua + 0.004, 0.4, za, ub - 0.004, wall, zb, c, c);
        }
    };
    board(&mut wood, &mut r, x0, x1, z1, 1.0, Some(doors));
    board(&mut wood, &mut r, x0, x1, z0, -1.0, None);
    let mut side = Tris::new();
    board(&mut side, &mut r, z0, z1, x1, 1.0, None);
    let mut side2 = Tris::new();
    board(&mut side2, &mut r, z0, z1, x0, -1.0, None);
    wood.a.extend_from_slice(&swap_xz(&side).a);
    wood.a.extend_from_slice(&swap_xz(&side2).a);
    // the double doors, ajar a little, with a cross brace each
    for (a, b, swing) in [(doors.0, 0.0, -0.25f32), (0.0, doors.1, 0.2)] {
        let n = 6;
        for k in 0..n {
            let (ua, ub) = (a + (b - a) * k as f32 / n as f32, a + (b - a) * (k + 1) as f32 / n as f32);
            let c = shade(WOOD, 0.85 + r.next() * 0.1);
            let dz = swing * ((ua + ub) / 2.0 - if swing < 0.0 { a } else { b }).abs() / (b - a);
            wood.bx(ua + 0.004, 0.4, z1 + dz - 0.04, ub - 0.004, 3.0, z1 + dz + 0.01, c, c);
        }
        let zb = z1 + 0.04 + swing.max(0.0) * 0.5;
        wood.beam([a + 0.1, 0.55, zb], [b - 0.1, 2.85, zb], 0.14, 0.05, OAK_BEAM);
    }
    wood.bx(doors.0 - 0.15, 3.0, z1 - 0.05, doors.1 + 0.15, 3.25, z1 + 0.06, OAK_BEAM, OAK_BEAM);
    let ridge = wall + l / 2.0 * 1.05;
    gable_ends(&mut wood, &mut fill, x0, x1, z0, z1, wall, ridge, shade(WOOD, 0.8));
    gable_roof(&mut cover, &mut wood, x0, x1, z0, z1, wall, ridge, Roof::Thatch, seed + 3);
    // hay inside, seen through the doors
    st.bx(x0 + 0.4, 0.4, z0 + 0.4, x1 - 0.4, 0.42, z1 - 0.4, shade(HAY, 0.8), shade(HAY, 0.8));
    fill.bx(x0 + 0.6, 0.42, z0 + 0.5, x0 + w * 0.35, 2.2, z0 + l * 0.6, HAY, HAY_END);
    ModelData::of(vec![("Stone", st), ("Timber", wood), ("Plaster", fill), ("Roof", cover)])
}

/// A stone well: a round wall of courses, two posts, a roller with a rope and bucket, under a little shingle
/// roof.
pub fn well(seed: u32) -> ModelData {
    let mut r = Rand::new(seed);
    let (mut st, mut wood, mut cover) = (Tris::new(), Tris::new(), Tris::new());
    let (ri, ro) = (0.55, 0.85);
    let n = 14;
    for row in 0..3 {
        let (y0, y1) = (row as f32 * 0.28, row as f32 * 0.28 + 0.28);
        for k in 0..n {
            let off = if row % 2 == 1 { 0.5 } else { 0.0 };
            let (a0, a1) = ((k as f32 + off) / n as f32 * std::f32::consts::TAU, (k as f32 + off + 0.94) / n as f32 * std::f32::consts::TAU);
            let c = shade(mix(ASHLAR, ASHLAR_B, r.next()), 0.92 + r.next() * 0.16);
            let p = |a: f32, rr: f32, y: f32| [a.cos() * rr, y, a.sin() * rr];
            st.quad(p(a0, ro, y0), p(a0, ro, y1), p(a1, ro, y1), p(a1, ro, y0), c);
            st.quad(p(a0, ri, y0), p(a1, ri, y0), p(a1, ri, y1), p(a0, ri, y1), shade(c, 0.7));
            st.quad(p(a0, ri, y1), p(a1, ri, y1), p(a1, ro, y1), p(a0, ro, y1), shade(c, 1.05));
        }
    }
    st.disc(0.0, 0.1, 0.0, 0.0, ri, 12, super::hex(0x1d2a33));
    for x in [-0.75f32, 0.75] {
        wood.bx(x - 0.07, 0.0, -0.07, x + 0.07, 2.1, 0.07, OAK_BEAM, OAK_BEAM);
    }
    wood.cylinder(0, [0.0, 1.55, 0.0], 0.09, 1.5, 8, WOOD, WOOD_DARK);
    wood.beam([0.0, 1.5, 0.0], [0.0, 0.75, 0.0], 0.015, 0.015, super::hex(0xb9a275));
    wood.cylinder(1, [0.0, 0.6, 0.0], 0.13, 0.28, 8, WOOD_DARK, WOOD_DARK);
    gable_roof(&mut cover, &mut wood, -0.85, 0.85, -0.7, 0.7, 2.05, 2.75, Roof::Shingle, seed + 1);
    ModelData::of(vec![("Stone", st), ("Timber", wood), ("Roof", cover)])
}

/// A haystack as they were built by hand: a round stack round a pole, swelling out and drawn in to a cone, its
/// straw in uneven courses, tied down with ropes weighted with stones.
pub fn haystack(seed: u32) -> ModelData {
    let mut r = Rand::new(seed);
    let (mut t, mut wood) = (Tris::new(), Tris::new());
    let rows = 14;
    let prof = |f: f32| -> (f32, f32) {
        // (radius, height) up the stack
        let y = f * 3.6;
        let rr = if f < 0.55 { 1.35 + 0.25 * (f / 0.55 * std::f32::consts::PI).sin() } else { 1.35 * (1.0 - (f - 0.55) / 0.45).powf(0.9) + 0.03 };
        (rr, y)
    };
    let n = 18;
    for k in 0..rows {
        let (f0, f1) = (k as f32 / rows as f32, (k + 1) as f32 / rows as f32);
        let ((r0, y0), (r1, y1)) = (prof(f0), prof(f1));
        for j in 0..n {
            let (a0, a1) = (j as f32 / n as f32 * std::f32::consts::TAU, (j + 1) as f32 / n as f32 * std::f32::consts::TAU);
            let c = shade(mix(STRAW_A, STRAW_B, noise(j as f32 * 0.7, k as f32 * 1.3, seed as f32)), 0.9 + r.next() * 0.15);
            let p = |a: f32, rr: f32, y: f32| [a.cos() * rr, y, a.sin() * rr];
            let bulge = 1.0 + 0.04 * r.next();
            t.quad(p(a0, r0, y0), p(a0, r1 * bulge, y1), p(a1, r1 * bulge, y1), p(a1, r0, y0), c);
        }
    }
    t.disc(0.0, 0.01, 0.0, 0.0, 1.35, 18, STRAW_B);
    wood.prism([0.0, 3.0, 0.0], [0.0, 4.2, 0.0], 0.05, 0.04, 0.0, WOOD_DARK, true);
    // ropes over the top with a stone at each end
    for k in 0..3 {
        let a = k as f32 / 3.0 * std::f32::consts::PI + r.next() * 0.3;
        let pts: Vec<V3> = (0..=12)
            .map(|i| {
                let f = i as f32 / 12.0 * 2.0 - 1.0;
                let (rr, y) = prof(0.55 + 0.45 * (1.0 - f.abs()));
                let rr = (rr + 0.04) * f.signum();
                [a.cos() * rr, y + 0.03, a.sin() * rr]
            })
            .collect();
        for w in pts.windows(2) {
            wood.beam(w[0], w[1], 0.025, 0.025, super::hex(0x8a7a55));
        }
        for end in [pts[0], pts[12]] {
            let (rr, y) = (prof(0.5).0 + 0.08, prof(0.45).1);
            let d = (end[0] * end[0] + end[2] * end[2]).sqrt().max(0.01);
            let q = [end[0] / d * rr, y, end[2] / d * rr];
            wood.beam(end, q, 0.025, 0.025, super::hex(0x8a7a55));
            t.lump([q[0], q[1] - 0.15, q[2]], [0.12, 0.1, 0.12], 6, 0.2, k as f32, &mut |_, _| ROCK_A);
        }
    }
    ModelData::of(vec![("Straw", t), ("Timber", wood)])
}

/// 2 m of fence along +x from x = 0: a post at each end, two rails at 0.4 and 0.8 m (the asset rules').
pub fn fence() -> ModelData {
    let mut t = Tris::new();
    for x in [0.0f32, 1.88] {
        t.bx(x, -0.1, -0.06, x + 0.12, 1.1, 0.06, WOOD, WOOD_DARK);
    }
    for y in [0.4f32, 0.8] {
        t.bx(0.0, y, -0.03, 2.0, y + 0.12, 0.05, WOOD_DARK, WOOD_DARK);
    }
    ModelData::of(vec![("Timber", t)])
}

/// 2 × 2 m of wheat (the asset rules'): single stalks, each a thin three-sided stem with an ear on top, leaning a
/// little; height, lean and colour from noise at (cx, cz) so patches join up; a row left empty makes tramlines.
/// 13 triangles a stalk.
pub fn wheat(cx: f32, cz: f32) -> ModelData {
    let mut r = Rand::new((cx * 131.0 + cz * 71.0 + 9999.0).floor() as i64 as u32);
    let mut t = Tris::new();
    let heads = [HEAD_D, HEAD_B, HEAD_A, HEAD_A, HEAD_C];
    let n = 16;
    let step = 2.0 / n as f32;
    for gk in 1..n {
        for gi in 0..n {
            let count = if r.next() < 0.55 { 2 } else { 1 };
            for _ in 0..count {
                let x = -1.0 + (gi as f32 + 0.15 + r.next() * 0.7) * step;
                let z = -1.0 + (gk as f32 + 0.15 + r.next() * 0.7) * step;
                let (wx, wz) = (cx + x, cz + z);
                let nh = noise(wx * 0.6, wz * 0.6, 17.0);
                let n2 = noise(wx * 2.5, wz * 2.5, 23.0);
                let mut h = 0.78 + nh * 0.32 + (r.next() - 0.5) * 0.12;
                if r.next() < 0.015 {
                    h -= 0.3;
                }
                if r.next() < 0.06 {
                    h += 0.1;
                }
                let lean = 0.04 + r.next() * 0.07;
                let dir = noise(wx * 0.3, wz * 0.3, 29.0) * 2.5 + r.next() * 1.2;
                let spin = r.next() * 2.0;
                let (tx, tz) = (x + dir.cos() * lean, z + dir.sin() * lean);
                let head = if nh < 0.3 && r.next() < 0.5 { HEAD_GREEN } else { heads[((n2 * 2.2 + r.next() * 2.2) as usize).min(4)] };
                let ear = 0.13 + r.next() * 0.06;
                let (hx, hz) = (x + (tx - x) * ((h - ear) / h), z + (tz - z) * ((h - ear) / h));
                let stalk = if r.next() < 0.3 { STALK_LOW } else { STALK };
                t.prism([x, 0.0, z], [hx, h - ear, hz], 0.009, 0.007, spin, stalk, false);
                t.prism([hx, h - ear, hz], [tx, h, tz], 0.015, 0.007, spin, head, true);
            }
        }
    }
    ModelData::of(vec![("Plant", t)])
}

/// 2 × 2 m of meadow (the asset rules'): grass in tufts of single blades and flowers in drifts of one colour.
/// Only drawn where the grid is 10 cm.
pub fn meadow(cx: f32, cz: f32) -> ModelData {
    let mut r = Rand::new((cx * 197.0 + cz * 53.0 + 4242.0).floor() as i64 as u32);
    let mut t = Tris::new();
    let tufts = [TUFT_A, TUFT_B, TUFT_C, TUFT_D];
    let flowers = [DAISY, BUTTERCUP, POPPY, CLOVER, CORNFLOWER, PINK];
    for gk in 0..20 {
        for gi in 0..20 {
            let (x0, z0) = (-1.0 + gi as f32 * 0.1, -1.0 + gk as f32 * 0.1);
            let (wx, wz) = (cx + x0 + 0.05, cz + z0 + 0.05);
            let m = noise(wx * 0.35, wz * 0.35, 31.0);
            let fl = noise(wx * 0.8, wz * 0.8, 37.0);
            let hue = noise(wx * 0.18, wz * 0.18, 41.0);
            let v = r.next();
            let (x, z) = (x0 + 0.02 + r.next() * 0.06, z0 + 0.02 + r.next() * 0.06);
            if v < 0.06 + 0.22 * m {
                let n = 3 + r.below(3);
                let hh = 0.12 + r.next() * (0.12 + 0.25 * m);
                let c = tufts[r.below(4)];
                for b in 0..n {
                    let a = b as f32 / n as f32 * std::f32::consts::TAU + r.next() * 0.8;
                    let h = hh * (0.6 + r.next() * 0.5);
                    let lean = h * (0.15 + r.next() * 0.35);
                    let w = 0.007 + r.next() * 0.004;
                    let col = if r.next() < 0.3 { tufts[r.below(4)] } else { c };
                    super::nature::blade(&mut t, x + a.cos() * 0.01, z + a.sin() * 0.01, h, a.cos() * lean, a.sin() * lean, w, col);
                }
            } else if v < 0.06 + 0.22 * m + 0.24 * fl * fl {
                let h = 0.2 + r.next() * 0.28;
                let f = flowers[((hue * 5.5 + (r.next() - 0.5) * 1.4 + 0.5).max(0.0) as usize % 6).min(5)];
                flower_stem(&mut t, &mut r, x, z, h, f);
            }
        }
    }
    ModelData::of(vec![("Plant", t)])
}

fn flower_stem(t: &mut Tris, r: &mut Rand, x: f32, z: f32, h: f32, f: Rgb) {
    let lean = 0.02 + r.next() * 0.05;
    let a = r.next() * std::f32::consts::TAU;
    let (tx, tz) = (x + a.cos() * lean, z + a.sin() * lean);
    let big = if f == CLOVER { 0.035 } else { 0.045 + r.next() * 0.02 };
    t.prism([x, 0.0, z], [tx, h, tz], 0.006, 0.005, r.next() * 2.0, TUFT_B, false);
    let ring = |k: f32, rr: f32| -> V3 {
        let q = k / 5.0 * std::f32::consts::TAU + a;
        [tx + q.cos() * rr, h + q.sin() * rr * 0.25 + 0.004, tz + q.sin() * rr]
    };
    let eye = [tx, h + 0.016, tz];
    for k in 0..5 {
        let k = k as f32;
        t.tri(eye, ring(k, big * 0.45), ring(k + 0.5, big), f);
        t.tri(eye, ring(k + 0.5, big), ring(k + 1.0, big * 0.45), f);
    }
    t.prism([tx, h + 0.004, tz], eye, 0.013, 0.005, a, if f == DAISY || f == CORNFLOWER { EYE } else { EYE_DARK }, false);
}

/// 2 × 2 m of watermelons (the asset rules'): two plants, each sending out single vines with lobed leaves, the
/// odd flower, and striped melons lying by some vines.
pub fn melons(seed: u32) -> ModelData {
    let mut r = Rand::new(seed);
    let (mut t, mut fruit) = (Tris::new(), Tris::new());
    for (rx, rz) in [(-0.45f32, -0.5f32), (0.45, 0.5)] {
        let vines = 5 + r.below(3);
        let m1 = r.below(vines);
        let m2 = if r.next() < 0.6 { r.below(vines) as i32 } else { -1 };
        t.cone(rx, 0.0, rz, 0.035, 0.05, 6, VINE, &mut || 1.0);
        for v in 0..vines {
            let mut a = v as f32 / vines as f32 * std::f32::consts::TAU + (r.next() - 0.5) * 0.6;
            let (mut x, mut z) = (rx, rz);
            let steps = 6 + r.below(6);
            for k in 0..steps {
                a += (r.next() - 0.5) * 0.7;
                let nx = (x + a.cos() * 0.1).clamp(-0.98, 0.98);
                let nz = (z + a.sin() * 0.1).clamp(-0.98, 0.98);
                t.prism([x, 0.012, z], [nx, 0.012, nz], 0.008 - k as f32 * 0.0003, 0.008 - (k + 1) as f32 * 0.0003, a, VINE, false);
                x = nx;
                z = nz;
                if k % 2 == 1 || r.next() < 0.3 {
                    let la = a + if r.next() < 0.5 { 1.0 } else { -1.0 } * (0.6 + r.next() * 0.6);
                    let s = 0.09 + r.next() * 0.06;
                    let c = if r.next() < 0.5 { LEAF_A } else { LEAF_B };
                    melon_leaf(&mut t, &mut r, x, z, la, s, c);
                }
                if r.next() < 0.07 {
                    t.prism([x, 0.012, z], [x, 0.07, z], 0.012, 0.022, a, FLOWER, true);
                }
            }
            if v == m1 || v as i32 == m2 {
                let big = 0.85 + r.next() * 0.3;
                let side = a + std::f32::consts::FRAC_PI_2;
                let c = [x + side.cos() * 0.22 * big, 0.2 * big, z + side.sin() * 0.22 * big];
                fruit.ellipsoid(c, [0.32 * big, 0.2 * big, 0.21 * big], -a, 16, &mut |_, lon| if (lon * 8.0) as i32 % 2 == 1 { MELON_DARK } else { MELON_LIGHT }, true);
            }
        }
    }
    ModelData::of(vec![("Plant", t), ("Fruit", fruit)])
}

fn melon_leaf(t: &mut Tris, r: &mut Rand, x: f32, z: f32, a: f32, s: f32, c: Rgb) {
    let y = 0.05 + r.next() * 0.05;
    let mid = [x + a.cos() * s * 0.3, y, z + a.sin() * s * 0.3];
    t.prism([x, 0.015, z], mid, 0.004, 0.003, a, VINE, false);
    for k in -2i32..=2 {
        let q = a + k as f32 * 0.55;
        let lenk = s * if k == 0 { 1.0 } else if k.abs() == 1 { 0.85 } else { 0.6 };
        let w = 0.22;
        let tip = [mid[0] + q.cos() * lenk, y + lenk * 0.12, mid[2] + q.sin() * lenk];
        let l = [mid[0] + (q - w).cos() * lenk * 0.55, y + lenk * 0.06, mid[2] + (q - w).sin() * lenk * 0.55];
        let rr = [mid[0] + (q + w).cos() * lenk * 0.55, y + lenk * 0.06, mid[2] + (q + w).sin() * lenk * 0.55];
        t.tri(mid, l, tip, c);
        t.tri(mid, tip, rr, c);
    }
}

/// 2 × 2 m of kitchen garden (same style): three rows of cabbages on ridged soil, with a row of beans up poles.
pub fn garden(seed: u32) -> ModelData {
    let mut r = Rand::new(seed);
    let (mut t, mut wood) = (Tris::new(), Tris::new());
    for row in 0..3 {
        let z = -0.65 + row as f32 * 0.65;
        // the ridge of soil the row grows in
        t.bx(-1.0, 0.0, z - 0.2, 1.0, 0.07, z + 0.2, FURROW, SOIL);
        if row == 2 {
            for k in 0..5 {
                let x = -0.8 + k as f32 * 0.4;
                wood.beam([x, 0.0, z - 0.1], [x + 0.05, 1.7, z], 0.03, 0.03, WOOD);
                wood.beam([x, 0.0, z + 0.1], [x + 0.05, 1.7, z], 0.03, 0.03, WOOD);
                for j in 0..9 {
                    let y = 0.2 + j as f32 * 0.17;
                    let a = r.next() * std::f32::consts::TAU;
                    let c = if r.next() < 0.5 { LEAF_A } else { LEAF_B };
                    let p = [x + a.cos() * 0.08, y, z + a.sin() * 0.08];
                    t.tri(p, [p[0] + a.cos() * 0.12, p[1] + 0.05, p[2] + a.sin() * 0.12], [p[0] + (a + 0.8).cos() * 0.1, p[1] - 0.02, p[2] + (a + 0.8).sin() * 0.1], c);
                }
            }
            continue;
        }
        for k in 0..4 {
            let x = -0.75 + k as f32 * 0.5 + (r.next() - 0.5) * 0.06;
            let s = 0.15 + r.next() * 0.05;
            t.ellipsoid([x, 0.07 + s * 0.7, z], [s, s * 0.85, s], r.next() * 3.0, 8, &mut |lat, _| if lat < 0.5 { CABBAGE } else { CABBAGE_B }, false);
            // outer leaves, open round the head
            for j in 0..5 {
                let a = j as f32 / 5.0 * std::f32::consts::TAU + r.next();
                let p = [x, 0.09, z];
                let tip = [x + a.cos() * s * 2.0, 0.18 + r.next() * 0.08, z + a.sin() * s * 2.0];
                let side = [x + (a + 0.5).cos() * s * 1.5, 0.12, z + (a + 0.5).sin() * s * 1.5];
                let side2 = [x + (a - 0.5).cos() * s * 1.5, 0.12, z + (a - 0.5).sin() * s * 1.5];
                t.tri(p, side2, tip, CABBAGE_B);
                t.tri(p, tip, side, CABBAGE_B);
            }
        }
    }
    ModelData::of(vec![("Plant", t), ("Timber", wood)])
}

/// Flat ground cover laid just over level ground: a list of (x0, z0, x1, z1, colour) rectangles in rows.
pub fn ground_cover(rects: &[(f32, f32, f32, f32, Rgb)]) -> ModelData {
    let mut t = Tris::new();
    for &(x0, z0, x1, z1, c) in rects {
        t.quad([x0, 0.03, z0], [x0, 0.03, z1], [x1, 0.03, z1], [x1, 0.03, z0], c);
    }
    ModelData::of(vec![("Ground", t)])
}

#[allow(dead_code)]
fn unused(_: Rgb) -> Rgb {
    PLASTER_B
}
