//! The small medieval farm in the Southeast fields (grid square P14, first pass): a thatched farmhouse and barn
//! round a yard with a well and a cart, haystacks, a fenced wheat field and melon patch, a kitchen garden, a
//! track down to the open fields, meadow round it all, and woods behind (north) and to the west.
//!
//! Local frame: metres from the farm's centre, x east, z south; the house stands at the origin facing south.

use super::pal::*;
use super::{noise, Rand, Rgb};

/// Where the farm is (world metres): flat open ground north of the Southeast marker, given on the full-size map so
/// it stays in the same place at any world size (the farm itself keeps its real size).
pub const AT_FULL: (f64, f64) = (819_848.0, 472_940.0);
pub const AT: (f64, f64) = (AT_FULL.0 * crate::world::S, AT_FULL.1 * crate::world::S);
/// Ground within this distance is levelled to the farm's height; it eases back to the land by `FADE`.
pub const FLAT: f64 = 62.0;
pub const FADE: f64 = 100.0;

/// The fenced field: wheat to the north of the gap, melons to the south.
pub const FIELD: (f32, f32, f32, f32) = (9.0, -13.0, 27.0, 13.0);
pub const WHEAT: (f32, f32, f32, f32) = (10.0, -12.0, 26.0, 0.0);
pub const MELON: (f32, f32, f32, f32) = (10.0, 4.0, 22.0, 12.0);
pub const GARDEN: (f32, f32, f32, f32) = (-9.0, 11.0, -3.0, 17.0);
pub const YARD: (f32, f32, f32, f32) = (-25.0, 3.0, 7.0, 10.0);
/// The farmhouse (10 × 6 m) and barn (12 × 8 m) footprints, with their eaves.
pub const HOUSE: (f32, f32, f32, f32) = (-5.6, -3.6, 5.6, 3.6);
pub const BARN: (f32, f32, f32, f32) = (-23.8, -6.6, -10.2, 2.6);
/// The track from the yard to the open fields (a line of points, 1.9 m wide).
pub const TRACK: [(f32, f32); 6] = [(-1.0, 9.0), (1.0, 20.0), (5.0, 32.0), (6.0, 46.0), (3.0, 60.0), (0.0, 80.0)];
pub const TRACK_W: f32 = 1.9;

/// One thing the farm puts down: which kind (see `Kind`), where (local metres), its turn and size.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Item {
    pub kind: Kind,
    pub x: f32,
    pub z: f32,
    pub rot: f32,
    pub scale: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    House,
    Barn,
    Well,
    Haystack,
    Cart,
    Fence,
    /// one of the four wheat patches
    Wheat(u8),
    Melon(u8),
    Garden(u8),
    /// meadow: only where the grid is 10 cm
    Meadow(u8),
    /// the yard, track and field soil, laid over the levelled ground
    Ground,
    Spruce(u8),
    Oak(u8),
    Birch(u8),
}

fn inr(x: f32, z: f32, r: (f32, f32, f32, f32), m: f32) -> bool {
    x >= r.0 - m && x < r.2 + m && z >= r.1 - m && z < r.3 + m
}

fn seg_dist(px: f32, pz: f32, a: (f32, f32), b: (f32, f32)) -> f32 {
    let (dx, dz) = (b.0 - a.0, b.1 - a.1);
    let t = (((px - a.0) * dx + (pz - a.1) * dz) / (dx * dx + dz * dz).max(1e-6)).clamp(0.0, 1.0);
    (px - a.0 - dx * t).hypot(pz - a.1 - dz * t)
}

pub fn on_track(x: f32, z: f32) -> bool {
    TRACK.windows(2).any(|w| seg_dist(x, z, w[0], w[1]) < TRACK_W / 2.0 + 0.1)
}

/// Woods behind the farm (north) and to its west, with ragged edges.
pub fn in_woods(x: f32, z: f32) -> bool {
    let edge = (noise(x * 0.08, z * 0.08, 71.0) - 0.5) * 8.0;
    let r = x.hypot(z);
    r < 78.0 && ((z < -22.0 + edge && x < 40.0 + edge) || (x < -34.0 + edge && z < 30.0 + edge))
}

/// Ground the farm covers with something of its own (buildings, yard, track, fields, garden): no wild plants
/// there.
pub fn covered(x: f32, z: f32) -> bool {
    inr(x, z, FIELD, 0.5) || inr(x, z, YARD, 0.5) || inr(x, z, GARDEN, 0.5) || inr(x, z, HOUSE, 0.6) || inr(x, z, BARN, 0.6) || on_track(x, z) || haystack_spots().iter().any(|&(a, b)| (x - a).hypot(z - b) < 2.0)
}

/// Open grass round the farm (the meadow), within the levelled ground and outside the woods.
pub fn meadow_ground(x: f32, z: f32) -> bool {
    !covered(x, z) && !in_woods(x, z) && x.hypot(z) < 34.0
}

fn haystack_spots() -> [(f32, f32); 3] {
    [(-28.5, -1.0), (-30.0, 5.0), (-27.0, 10.5)]
}

/// Everything the farm puts down, in local metres. `fine` is true where the grid is 10 cm (the meadow's blades
/// and flowers exist only there).
pub fn items(fine: bool) -> Vec<Item> {
    let mut out = Vec::new();
    let mut put = |kind: Kind, x: f32, z: f32, rot: f32, scale: f32| out.push(Item { kind, x, z, rot, scale });
    put(Kind::Ground, 0.0, 0.0, 0.0, 1.0);
    put(Kind::House, 0.0, 0.0, 0.0, 1.0);
    put(Kind::Barn, -17.0, -2.0, 0.0, 1.0);
    put(Kind::Well, -6.0, 6.2, 0.4, 1.0);
    put(Kind::Cart, 4.2, 6.8, 2.6, 1.0);
    for (k, (x, z)) in haystack_spots().into_iter().enumerate() {
        put(Kind::Haystack, x, z, k as f32 * 1.7, 0.9 + 0.1 * k as f32);
    }
    // the fence round the field, 2 m at a time, with a gate gap on the side toward the yard
    let (x0, z0, x1, z1) = FIELD;
    let mut x = x0;
    while x < x1 - 0.1 {
        put(Kind::Fence, x, z0, 0.0, 1.0);
        put(Kind::Fence, x, z1, 0.0, 1.0);
        x += 2.0;
    }
    let mut z = z0;
    while z < z1 - 0.1 {
        // (a fence segment runs along +x: turned a quarter it runs along -z, so it starts 2 m further south)
        // the gate: the segment between the wheat and the melons, on the side toward the yard
        let gate = z >= WHEAT.3 && z + 2.0 <= MELON.1 + 0.01;
        if !gate {
            put(Kind::Fence, x0, z + 2.0, std::f32::consts::FRAC_PI_2, 1.0);
        }
        put(Kind::Fence, x1, z + 2.0, std::f32::consts::FRAC_PI_2, 1.0);
        z += 2.0;
    }
    let mut r = Rand::new(4040);
    // wheat in 2 m patches; rows stay aligned (patches turn only by half a turn)
    let (wx0, wz0, wx1, wz1) = WHEAT;
    let mut z = wz0 + 1.0;
    while z < wz1 {
        let mut x = wx0 + 1.0;
        while x < wx1 {
            let rot = if r.next() < 0.5 { 0.0 } else { std::f32::consts::PI };
            put(Kind::Wheat(r.below(4) as u8), x, z, rot, 1.0);
            x += 2.0;
        }
        z += 2.0;
    }
    let (mx0, mz0, mx1, mz1) = MELON;
    let mut z = mz0 + 1.0;
    while z < mz1 {
        let mut x = mx0 + 1.0;
        while x < mx1 {
            put(Kind::Melon(r.below(3) as u8), x, z, if r.next() < 0.5 { 0.0 } else { std::f32::consts::PI }, 1.0);
            x += 2.0;
        }
        z += 2.0;
    }
    let (gx0, gz0, gx1, gz1) = GARDEN;
    let mut z = gz0 + 1.0;
    while z < gz1 {
        let mut x = gx0 + 1.0;
        while x < gx1 {
            put(Kind::Garden(r.below(2) as u8), x, z, 0.0, 1.0);
            x += 2.0;
        }
        z += 2.0;
    }
    if fine {
        // meadow where it is open and the meadow noise is high (four patches, each turned a quarter at random)
        let mut z = -33.0;
        while z < 34.0 {
            let mut x = -33.0;
            while x < 34.0 {
                let open = [(-0.9, -0.9), (0.9, -0.9), (-0.9, 0.9), (0.9, 0.9), (0.0, 0.0)].iter().filter(|&&(dx, dz)| meadow_ground(x + dx, z + dz)).count();
                if open >= 4 && noise(x * 0.12, z * 0.12, 51.0) > 0.5 {
                    put(Kind::Meadow(r.below(4) as u8), x, z, r.below(4) as f32 * std::f32::consts::FRAC_PI_2, 1.0);
                }
                x += 2.0;
            }
            z += 2.0;
        }
    }
    // the woods: a jittered 4.5 m grid with a quarter left empty; spruce about half, birch a third, oak the rest
    let mut z = -80.0;
    while z < 80.0 {
        let mut x = -80.0;
        while x < 80.0 {
            let (jx, jz) = (x + r.next() * 3.6, z + r.next() * 3.6);
            let (pick, skip, s) = (r.next(), r.next(), 0.85 + r.next() * 0.35);
            let yaw = r.next() * std::f32::consts::TAU;
            if skip > 0.25 && in_woods(jx, jz) && !covered(jx, jz) {
                let kind = if pick < 0.48 {
                    Kind::Spruce(r.below(5) as u8)
                } else if pick < 0.78 {
                    Kind::Birch(r.below(2) as u8)
                } else {
                    Kind::Oak(r.below(3) as u8)
                };
                put(kind, jx, jz, yaw, s);
            }
            x += 4.5;
        }
        z += 4.5;
    }
    out
}

/// The flat ground cover: the yard (packed earth), the track, the field's soil in 30 cm rows (soil and furrow),
/// the garden's soil, and a gravel apron before the barn doors.
pub fn ground_rects() -> Vec<(f32, f32, f32, f32, Rgb)> {
    let mut v = Vec::new();
    let earth = super::mix(PATH, SOIL, 0.35);
    let (x0, z0, x1, z1) = YARD;
    v.push((x0, z0, x1, z1, earth));
    v.push((-20.0, 2.6, -14.0, 3.0, GRAVEL));
    for (rx0, rz0, rx1, rz1) in [WHEAT, MELON] {
        let wheat = (rx0, rz0) == (WHEAT.0, WHEAT.1);
        let mut z = rz0;
        let mut k = 0;
        while z < rz1 - 0.01 {
            let c = match (wheat, k % 2) {
                (true, 0) => super::mix(STALK, HEAD_B, 0.5),
                (true, _) => super::mix(STALK_LOW, HEAD_D, 0.4),
                (false, 0) => SOIL,
                _ => FURROW,
            };
            v.push((rx0, z, rx1, (z + 0.3).min(rz1), c));
            z += 0.3;
            k += 1;
        }
    }
    let (gx0, gz0, gx1, gz1) = GARDEN;
    v.push((gx0, gz0, gx1, gz1, SOIL));
    v
}

/// How strongly the ground at local (x, z) is levelled to the farm's height (1 inside, easing to 0).
pub fn level_weight(dx: f64, dz: f64) -> f64 {
    let d = dx.abs().max(dz.abs()).max(dx.hypot(dz) * 0.85);
    if d <= FLAT {
        1.0
    } else if d >= FADE {
        0.0
    } else {
        let t = (d - FLAT) / (FADE - FLAT);
        1.0 - t * t * (3.0 - 2.0 * t)
    }
}

/// Colour of grass at the farm (the asset rules' three greens by noise), for anything that wants it.
pub fn grass_colour(x: f32, z: f32) -> Rgb {
    let n = noise(x * 0.25, z * 0.25, 9.0);
    if n < 0.38 {
        super::hex(0x5b9a43)
    } else if n > 0.68 {
        super::hex(0x7bb85a)
    } else {
        GRASS_A
    }
}

/// The ground cover as one model (placed at the farm's centre): the rectangles above and the track as a strip.
pub fn ground_model() -> super::ModelData {
    let mut t = super::Tris::new();
    for (x0, z0, x1, z1, c) in ground_rects() {
        t.quad([x0, 0.03, z0], [x0, 0.03, z1], [x1, 0.03, z1], [x1, 0.03, z0], c);
    }
    let track = super::mix(PATH, SOIL, 0.15);
    let mut r = Rand::new(77);
    for w in TRACK.windows(2) {
        let (a, b) = (w[0], w[1]);
        let l = (b.0 - a.0).hypot(b.1 - a.1);
        let (dx, dz) = ((b.0 - a.0) / l, (b.1 - a.1) / l);
        let (nx, nz) = (-dz * TRACK_W / 2.0, dx * TRACK_W / 2.0);
        let n = (l / 1.0).ceil() as usize;
        for k in 0..n {
            let (f0, f1) = (k as f32 / n as f32, ((k + 1) as f32 / n as f32 + 0.02).min(1.0));
            let p = |f: f32, s: f32| [a.0 + (b.0 - a.0) * f + nx * s, 0.035, a.1 + (b.1 - a.1) * f + nz * s];
            let c = super::shade(track, 0.94 + r.next() * 0.1);
            t.quad(p(f0, -1.0), p(f1, -1.0), p(f1, 1.0), p(f0, 1.0), c);
            // the grass strip down the middle, between the wheel ruts
            let g = grass_colour(a.0, a.1);
            t.quad(p(f0, -0.18), p(f1, -0.18), p(f1, 0.18), p(f0, 0.18), super::shade(g, 0.9));
        }
    }
    super::ModelData::of(vec![("Ground", t)])
}
