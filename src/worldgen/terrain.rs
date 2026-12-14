//! The full-size world: the island at the size of Australia, sampled at any
//! point in metres. The shapes, regions and colours come from the design map
//! (`island.rs`); this file scales them up, gives Mount Everest and Mount
//! St. Helens their real heights, and adds the ground-level detail that the
//! map is too coarse to show.
//!
//! World space: metres, +x east, +z south, y up, island centre at (0, 0).

use super::borders::{BorderPath, BridgeSite, Canyon, River, ABUTMENT_BLEND, ABUTMENT_R, DECK_HALF_W};
use super::features::{
    needle_height, DryCreek, Fall, NaturalArch, Needle, Oasis, Outpost, PlateauEdge, PlateauFall, RockDome, SeasonalBasin, SinkholeOasis, StandingStones,
    Tableland, Terraces,
};
use super::island::*;
use super::isles::{IsleSpot, Isles, Kind as IsleKind};
use super::noise::{angd, lerp, sm, Rng};

/// Metres per design-map pixel. Chosen so the island's land area equals
/// Australia's (7,688,287 km²): the map island covers 378,277 px².
pub const METRES_PER_PX: f64 = 4508.0;
/// Australia's area, km².
pub const AUSTRALIA_KM2: f64 = 7_688_287.0;
/// Width of a round island with that area (≈ 3,129 km).
pub const ISLAND_WIDTH: f64 = 3_128_700.0;
/// The Cloudwall: three island widths of sea from the shore
/// (mean shore radius ≈ 1,554 km, + 3 × 3,129 km).
pub const CLOUD_R: f64 = 10_940_000.0;
/// The invisible barrier in front of the Cloudwall (until late game).
pub const WALL_R: f64 = CLOUD_R - 40_000.0;
/// Nothing but open sea beyond this distance from the centre.
pub const LAND_R: f64 = 480.0 * METRES_PER_PX;

/// The two central peaks: 25 times their real heights (8,849 m and
/// 2,549 m), so they tower over an island the size of Australia and can be
/// seen from anywhere on it.
pub const PEAK_SCALE: f64 = 25.0;
pub const EVEREST_M: f64 = PEAK_SCALE * 8849.0;
pub const ST_HELENS_M: f64 = PEAK_SCALE * 2549.0;

/// How far Everest's mountain mass spreads, relative to the first version
/// (the designer's choice: a snowy core about 20–25% smaller in area, so
/// the regions get more room). The peaks keep their heights.
pub const CORE: f64 = 0.87;

// Shapes of the giants, metres. The spire and St. Helens' cone are scaled
// when the world is built so the summits land exactly on the heights above.
pub const EV_SPIRE_R: f64 = 60_000.0 * CORE;
pub const EV_MASSIF_M: f64 = 85_000.0;
pub const EV_MASSIF_R: f64 = 220_000.0 * CORE;
/// Shape of Everest's body: higher = steeper edge, less long apron.
pub const EV_MASSIF_P: f64 = 1.6;
pub const HEL_R: f64 = 55_000.0;
const HEL_CRATER_R: f64 = 11_000.0;
/// The range of lesser mountains around the giants.
const RANGE_R: f64 = 260_000.0 * CORE;
const CLIFF_M: f64 = 600.0;

pub fn to_map(wx: f64, wz: f64) -> (f64, f64) {
    (CX + wx / METRES_PER_PX, CY + wz / METRES_PER_PX)
}
pub fn to_world(mx: f64, my: f64) -> (f64, f64) {
    ((mx - CX) * METRES_PER_PX, (my - CY) * METRES_PER_PX)
}

/// Lava painted on the design map: dark crust and glowing core (map pixels).
pub struct Lava {
    pub crust: Vec<f32>,
    pub core: Vec<f32>,
}

impl Lava {
    fn at(arr: &[f32], mx: f64, my: f64) -> f64 {
        // bilinear, so the flows have smooth edges at full size
        let (fx, fy) = (mx - 0.5, my - 0.5);
        let (x0, y0) = (fx.floor(), fy.floor());
        let (tx, ty) = (fx - x0, fy - y0);
        let g = |x: i64, y: i64| -> f64 {
            if x < 0 || y < 0 || x >= MW as i64 || y >= MH as i64 {
                0.0
            } else {
                arr[y as usize * MW + x as usize] as f64
            }
        };
        let (x0, y0) = (x0 as i64, y0 as i64);
        lerp(lerp(g(x0, y0), g(x0 + 1, y0), tx), lerp(g(x0, y0 + 1), g(x0 + 1, y0 + 1), tx), ty)
    }
    pub fn crust_at(&self, mx: f64, my: f64) -> f64 {
        Self::at(&self.crust, mx, my)
    }
    pub fn core_at(&self, mx: f64, my: f64) -> f64 {
        Self::at(&self.core, mx, my)
    }
}

/// The lava flows (the designer's choice: they pour from Mount St. Helens).
/// They leave through the crater's open north side as one flow, then split
/// and run north-east across the Northeast to the sea, staying north of the
/// Great Canyon.
/// One lava flow's line on the map: a cubic curve from `p0` to `p3`,
/// wandering from side to side, stopping at the coast.
fn lava_line(isl: &Island, p: [(f64, f64); 4], ph: f64, wander: f64) -> Vec<(f64, f64)> {
    let n = &isl.noise;
    let bez = |t: f64| -> (f64, f64) {
        let u = 1.0 - t;
        let (a, b, c, d) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
        (a * p[0].0 + b * p[1].0 + c * p[2].0 + d * p[3].0, a * p[0].1 + b * p[1].1 + c * p[2].1 + d * p[3].1)
    };
    let mut pts = Vec::new();
    let mut t = 0.0;
    let mut last = bez(0.0);
    while t < 1.0 {
        // step about 3 px along the curve
        let mut t2 = t + 0.002;
        while t2 < 1.0 && {
            let q = bez(t2);
            (q.0 - last.0).hypot(q.1 - last.1) < 3.0
        } {
            t2 += 0.002;
        }
        t = t2;
        let (x, y) = bez(t.min(1.0));
        // the flows wander in long bends and shorter wiggles
        let (dx, dy) = (x - last.0, y - last.1);
        let dl = dx.hypot(dy).max(1e-9);
        let wob = wander * (9.0 * n.n2(t * 4.0, ph) + 3.0 * n.n2(t * 18.0, ph + 3.0)) * sm(0.03, 0.25, t);
        let (wx, wy) = (x - dy / dl * wob, y + dx / dl * wob);
        last = (x, y);
        if t > 0.12 && isl.land_at(wx, wy) < 0.035 {
            break;
        }
        pts.push((wx, wy));
    }
    pts
}

/// The lava flows (the designer's choice: they pour from St. Helens'
/// breach), in the Northeast's lava fields. Three main flows of different
/// lengths, curving and splitting into branches; only some reach the sea.
fn build_lava(isl: &Island) -> Lava {
    let n = &isl.noise;
    let mut flows: Vec<Vec<(f64, f64)>> = Vec::new();
    // two main flows leave the breach in different directions...
    // (first bend, end direction, end radius, phase)
    let mains = [((HX - 14.0, HY - 60.0), -55.0, 452.0, 1.3), ((HX + 16.0, HY - 48.0), -41.0, 390.0, 8.7)];
    for &(p1, a0, re, ph) in &mains {
        let pts = lava_line(isl, [(HX, HY - 5.0), p1, pol(a0 + 7.0, re * 0.45), pol(a0, re)], ph, 1.7);
        if pts.len() > 10 {
            flows.push(pts);
        }
    }
    // ...and split into branches of different lengths: (which main flow,
    // where along it they split, end direction, end radius, phase)
    let branches = [(0usize, 0.5, -59.0, 318.0, 2.2), (1, 0.38, -35.5, 268.0, 9.9), (1, 0.62, -47.0, 448.0, 4.4)];
    for &(m, at, a0, re, ph) in &branches {
        let Some(main) = flows.get(m) else { continue };
        let k = ((main.len() as f64 * at) as usize).clamp(1, main.len() - 1);
        let start = main[k];
        let (dx, dy) = (main[k].0 - main[k - 1].0, main[k].1 - main[k - 1].1);
        let dl = dx.hypot(dy).max(1e-9);
        let end = pol(a0, re);
        let mid = pol(a0 + 4.0, (re + ((start.0 - CX).hypot(start.1 - CY))) / 2.0);
        let pts = lava_line(isl, [start, (start.0 + dx / dl * 22.0, start.1 + dy / dl * 22.0), mid, end], ph, 1.2);
        if pts.len() > 6 {
            flows.push(pts);
        }
    }
    let mut lava = Lava { crust: vec![0.0; MW * MH], core: vec![0.0; MW * MH] };
    let stamp = |arr: &mut Vec<f32>, x: f64, y: f64, rad: f64| {
        let r2 = rad * rad;
        let (y0, y1) = ((y - rad).floor() as i64, (y + rad) as i64);
        let (x0, x1) = ((x - rad).floor() as i64, (x + rad) as i64);
        for yy in y0..=y1 {
            for xx in x0..=x1 {
                let d2 = (xx as f64 - x).powi(2) + (yy as f64 - y).powi(2);
                if d2 > r2 || xx < 0 || yy < 0 || xx >= MW as i64 || yy >= MH as i64 {
                    continue;
                }
                let k = yy as usize * MW + xx as usize;
                let t = (1.0 - d2.sqrt() / rad * 0.5) as f32;
                if t > arr[k] {
                    arr[k] = t;
                }
            }
        }
    };
    for (fi, pts) in flows.iter().enumerate() {
        let len = pts.len() as f64;
        let main = fi < mains.len();
        for (k, &(x, y)) in pts.iter().enumerate() {
            let kf = k as f64;
            let f = kf / len;
            // broader lobes here and there, and a wide toe at the end
            let lobe = 5.0 * n.n2(kf / 7.0, fi as f64 * 3.1).max(0.0);
            let toe = 1.0 + 0.35 * sm(0.9, 1.0, f);
            let w = ((if main { 3.0 + 6.0 * f } else { 2.5 + 4.0 * f }) + 2.0 * n.n2(kf / 5.0, x / 50.0) + lobe) * toe;
            stamp(&mut lava.crust, x, y, w.max(2.0));
            if n.n2(kf / 4.0, len + fi as f64) <= 0.25 {
                stamp(&mut lava.core, x, y, 0.8 + 1.4 * f);
            }
        }
    }
    lava
}

/// The giants' range (the designer's choice: peaks just under each giant).
/// Each entry: which giant it stands around (0 Everest, 1 St. Helens),
/// bearing from that giant in degrees (0 = east, 90 = south), distance
/// in km, and the summit height in km. None stand between the two giants,
/// so each giant keeps a clear view of the other.
const RANGE_PEAKS: [(usize, f64, f64, f64); 10] = [
    (0, 95.0, 330.0, 176.0),
    (0, 145.0, 300.0, 192.0),
    (0, 195.0, 360.0, 160.0),
    (0, 245.0, 310.0, 199.0),
    (0, 295.0, 380.0, 168.0),
    (0, 345.0, 320.0, 154.0),
    (1, 330.0, 125.0, 51.0),
    (1, 5.0, 140.0, 54.0),
    (1, 60.0, 115.0, 47.0),
    (1, 120.0, 135.0, 41.0),
];
/// Ridges joining the range peaks (indexes into RANGE_PEAKS): a chain around
/// each giant, and a long, lower one from Everest's chain to St. Helens'.
const RANGE_RIDGES: [(usize, usize); 9] = [(0, 1), (1, 2), (2, 3), (3, 4), (4, 5), (6, 7), (7, 8), (8, 9), (0, 9)];

/// One peak of the giants' range: a steep spire on a broad body.
#[derive(Clone, Copy, Debug)]
pub struct RangePeak {
    pub x: f64,
    pub z: f64,
    /// target summit height, metres
    pub target: f64,
    pub spire_m: f64,
    pub spire_r: f64,
    pub body_m: f64,
    pub body_r: f64,
}

/// A ridge line between two range peaks: high at the ends, dipping to a
/// saddle in the middle.
#[derive(Clone, Copy, Debug)]
pub struct Ridge {
    pub a: (f64, f64),
    pub b: (f64, f64),
    pub ha: f64,
    pub hb: f64,
    pub saddle: f64,
}

impl Ridge {
    fn height_at(&self, x: f64, z: f64) -> f64 {
        let (dx, dz) = (self.b.0 - self.a.0, self.b.1 - self.a.1);
        let t = (((x - self.a.0) * dx + (z - self.a.1) * dz) / (dx * dx + dz * dz)).clamp(0.0, 1.0);
        let (cx, cz) = (self.a.0 + dx * t, self.a.1 + dz * t);
        let d = (x - cx).hypot(z - cz);
        let along = self.ha + (self.hb - self.ha) * t;
        let hr = self.saddle + (along - self.saddle) * (2.0 * t - 1.0).powi(2);
        let w = (0.45 * CORE * hr).max(4_000.0);
        if d > 4.0 * w {
            return 0.0;
        }
        hr * (-(d / w).powf(1.4)).exp()
    }
}

/// Where the range peaks stand (world metres) and their summit heights:
/// fixed by the design, so level-of-detail code can use them without a
/// `Terrain`.
pub fn range_peak_spots() -> [(f64, f64, f64); 10] {
    let giants = [to_world(EX, EY), to_world(HX, HY)];
    RANGE_PEAKS.map(|(g, bearing, km, top_km)| {
        let a = bearing.to_radians();
        let km = if g == 0 { km * CORE } else { km };
        (giants[g].0 + a.cos() * km * 1000.0, giants[g].1 + a.sin() * km * 1000.0, top_km * 1000.0)
    })
}

/// Samples along the light's path past each peak when finding its shadow
/// (the terrain shader uses the same number).
pub const SHADOW_STEPS: usize = 14;

/// A big peak's simple shape: a spire on a body.
#[derive(Clone, Copy, Debug)]
pub struct ShadowPeak {
    pub x: f64,
    pub z: f64,
    pub spire_m: f64,
    pub spire_r: f64,
    pub body_m: f64,
    pub body_r: f64,
    pub body_p: f64,
}

impl ShadowPeak {
    pub fn top(&self, d: f64) -> f64 {
        self.spire_m * (-d / self.spire_r).exp() + self.body_m * (-(d / self.body_r).powf(self.body_p)).exp()
    }
    /// Beyond this distance from its axis the peak is too low to matter.
    pub fn reach(&self) -> f64 {
        (3.0 * self.spire_r).max(if self.body_m > 0.0 { 1.6 * self.body_r } else { 0.0 })
    }
}

/// A Northwest lake: centre and radius in metres, and its water level.
#[derive(Clone, Copy, Debug)]
pub struct Lake {
    pub x: f64,
    pub z: f64,
    pub r: f64,
    pub level: f64,
}

/// Field patchwork colours for the Southeast.
const FIELD_COLS: [[f64; 3]; 6] = [
    [198.0, 196.0, 110.0],
    [222.0, 204.0, 128.0],
    [148.0, 170.0, 86.0],
    [186.0, 168.0, 100.0],
    [170.0, 190.0, 96.0],
    [210.0, 214.0, 140.0],
];

/// How much farther (map pixels) the ground's colours and forests take to
/// change across a border than its landforms do: the transition zones.
const SOFT_PX: f64 = 7.0;

/// Makes region weights change over a shorter distance (power `p`), so
/// each region's landform and colour stay distinct up to its border.
fn sharpen(w: &mut [f64; 6], p: i32) {
    let mut sum = 0.0;
    for v in w.iter_mut() {
        *v = v.powi(p);
        sum += *v;
    }
    if sum > 0.0 {
        for v in w.iter_mut() {
            *v /= sum;
        }
    }
}

/// Everything known about one spot of ground.
#[derive(Clone, Copy, Debug, Default)]
pub struct Sample {
    /// Ground height, metres (negative = sea floor).
    pub h: f64,
    /// Ground colour, sRGB 0–1.
    pub col: [f32; 3],
    /// Lava glow 0–1, forest cover 0–1, wetness 0–1.
    pub glow: f32,
    pub forest: f32,
    pub wet: f32,
    /// Dominant region (index into `REGIONS`), and whether it is farmland.
    pub region: u8,
    pub field: bool,
    /// Water surface over this spot (sea level 0, or a lake's level).
    pub water: Option<f64>,
    /// Distance to the shore in metres (negative out at sea), roughly.
    pub shore: f64,
    /// On a Southeast field edge (hedgerows grow there).
    pub hedge: bool,
    /// Slow patchiness (about −1..1, a few hundred metres across), for
    /// grouping things: boulder fields, copses, flower drifts, mushroom rings.
    pub patch: f32,
    /// Inside the Great Canyon (dry, though far below the sea).
    pub canyon: bool,
    /// In a river.
    pub river: bool,
    /// How sandy and how rocky the ground is (0–1), for the ground detail
    /// drawn close up (grass where it is neither).
    pub sand: f32,
    pub rock: f32,
    /// Around St. Helens: how much ash and broken lava covers the ground.
    pub ash: f32,
    /// The greenery around an oasis (0–1).
    pub oasis: f32,
    /// A clearing in the South's forest (0–1).
    pub clearing: f32,
    /// A rocky outcrop in the Southwest's grass (0–1).
    pub tor: f32,
    /// Which part of the Northeast: 0 lava fields, 1 badlands, 2 dune sea.
    pub ne_zone: u8,
    /// Where two regions meet: the other region, and how much of it is here
    /// (0–0.5), so their plants mix in a transition zone.
    pub region2: u8,
    pub mix2: f32,
    /// A flower meadow (0–1): wild flowers grow thick here.
    pub bloom: f32,
}

/// The seeded, full-size world.
pub struct Terrain {
    pub island: Island,
    pub lava: Lava,
    pub lakes: Vec<Lake>,
    /// The islands out in the Rim Sea (see `isles.rs`).
    pub isles: Isles,
    /// The summits in world metres, and the heights of Everest's spire and
    /// St. Helens' cone (set so the summits are exactly EVEREST_M / ST_HELENS_M).
    pub everest: (f64, f64),
    pub helens: (f64, f64),
    pub ev_spire_m: f64,
    pub hel_m: f64,
    /// The giants' range: peaks just under each giant, joined by ridges.
    pub peaks: Vec<RangePeak>,
    pub ridges: Vec<Ridge>,
    /// The deep canyon between the Northeast and Southeast.
    pub canyon: Canyon,
    /// Rivers on the lowland borders.
    pub rivers: Vec<River>,
    /// The bridge city across the canyon.
    pub bridge: BridgeSite,
    /// The bridge city's buildings, sorted along the deck.
    pub city: Vec<crate::city::Lot>,
    /// Tablelands, the Southwest and Northeast landforms, the Needles, the
    /// Terrace Lakes and the ruined outpost (see `features.rs`).
    pub tablelands: Vec<Tableland>,
    pub rock_domes: Vec<RockDome>,
    pub dry_creeks: Vec<DryCreek>,
    pub plateau_edge: Option<PlateauEdge>,
    /// The waterfall off the plateau edge, with its spring pool and plunge pool.
    pub plateau_fall: Option<PlateauFall>,
    /// The Southwest's seasonal lake and flower meadow, in a shallow hollow.
    pub seasonal_basin: Option<SeasonalBasin>,
    /// A ring of standing stones below the Three Sisters.
    pub standing_stones: Option<StandingStones>,
    pub oases: Vec<Oasis>,
    pub sinkhole_oases: Vec<SinkholeOasis>,
    pub natural_arch: Option<NaturalArch>,
    pub needles: Vec<Needle>,
    pub terraces: Option<Terraces>,
    pub outpost: Outpost,
    /// Off while the world is being set up (the border features are
    /// measured from the land without them).
    features: bool,
}

/// Map-space measurements for one spot.
struct MapPt {
    x: f64,
    y: f64,
    r: f64,
    deg: f64,
    l: f64,
}

impl Terrain {
    pub fn new() -> Terrain {
        let island = Island::new();
        let lava = build_lava(&island);
        let canyon = Canyon::new(&island, CANYON_BORDER);
        let mut t = Terrain {
            island,
            lava,
            lakes: Vec::new(),
            isles: Isles::new(),
            everest: to_world(EX, EY),
            helens: to_world(HX, HY),
            ev_spire_m: 0.0,
            hel_m: 0.0,
            peaks: Vec::new(),
            ridges: Vec::new(),
            canyon,
            rivers: Vec::new(),
            bridge: BridgeSite { centre: (0.0, 0.0), axis: (1.0, 0.0), half_len: 0.0, span_half: 0.0, half_w: DECK_HALF_W, deck_y: 0.0, spring_half: 0.0, spring_y: 0.0 },
            features: false,
            city: Vec::new(),
            tablelands: Vec::new(),
            rock_domes: Vec::new(),
            dry_creeks: Vec::new(),
            plateau_edge: None,
            plateau_fall: None,
            seasonal_basin: None,
            standing_stones: None,
            oases: Vec::new(),
            sinkhole_oases: Vec::new(),
            natural_arch: None,
            needles: Vec::new(),
            terraces: None,
            outpost: Outpost { x: 0.0, z: 0.0, y: f64::NAN, facing: (1.0, 0.0) },
        };
        // two tablelands that link regions (first pass): one astride the
        // South / Southwest river, one at the Northwest / North pass
        for (k, r, rad, top, seed) in [(3usize, 205.0, 26.0, 700.0, 3.0), (5, 255.0, 20.0, 950.0, 11.0)] {
            let (mx, my) = pol(t.island.border_angle(k, r), r);
            let (x, z) = to_world(mx, my);
            t.tablelands.push(Tableland { x, z, r: rad * METRES_PER_PX, top, seed });
        }
        t.rivers = RIVER_BORDERS.iter().map(|&k| River::new(&t.island, k)).collect();
        // a stream winding through the middle of the South's forest
        let isl = &t.island;
        let stream = River::stream(isl, 10, 128.0, 0.22, |r| 88.0 + 5.0 * isl.noise.n2(r / 45.0, 4.4));
        t.rivers.push(stream);
        // the giants' range: place the peaks and ridges, then size each
        // peak's spire so its summit lands near its target height
        t.peaks = range_peak_spots()
            .iter()
            .enumerate()
            .map(|(i, &(x, z, target))| {
                // Everest's range is drawn in with it
                let k = if RANGE_PEAKS[i].0 == 0 { CORE } else { 1.0 };
                RangePeak { x, z, target, spire_m: 0.0, spire_r: 0.25 * target * k, body_m: 0.25 * target, body_r: 0.7 * target * k }
            })
            .collect();
        t.ridges = RANGE_RIDGES
            .iter()
            .map(|&(i, j)| {
                let (a, b) = (t.peaks[i], t.peaks[j]);
                Ridge { a: (a.x, a.z), b: (b.x, b.z), ha: 0.5 * a.target, hb: 0.5 * b.target, saddle: 0.3 * a.target.min(b.target) }
            })
            .collect();
        // size the giants so their summits hit the target heights (Everest
        // and its range lean on each other a little, so settle them together)
        let (ex, ez) = t.everest;
        for _ in 0..3 {
            t.size_range_peaks(0..6);
            t.ev_spire_m += EVEREST_M - t.height_no_lakes(ex, ez);
        }
        let rim: Vec<(f64, f64)> = (0..48)
            .flat_map(|a| (0..20).map(move |k| (a, k)))
            .map(|(a, k)| {
                let ang = a as f64 / 48.0 * std::f64::consts::TAU;
                let d = 5_000.0 + k as f64 * 4_000.0;
                (t.helens.0 + ang.cos() * d, t.helens.1 + ang.sin() * d)
            })
            .collect();
        let (mut lo, mut hi) = (0.0, 200_000.0);
        for _ in 0..24 {
            t.hel_m = (lo + hi) / 2.0;
            let top = rim.iter().map(|&(x, z)| t.height_no_lakes(x, z)).fold(f64::MIN, f64::max);
            if top < ST_HELENS_M {
                lo = t.hel_m;
            } else {
                hi = t.hel_m;
            }
        }
        t.hel_m = (lo + hi) / 2.0;
        t.size_range_peaks(6..10);
        t.size_range_peaks(6..10);
        // Northwest lakes (same placement as the design map)
        let mut r2 = Rng::new(991);
        let mut tries = 0;
        while tries < 400 && t.lakes.len() < 9 {
            tries += 1;
            let (mx, my) = pol(186.0 + r2.next() * 50.0, 130.0 + r2.next() * 200.0);
            if t.island.land_at(mx, my) < 0.06 {
                continue;
            }
            let (x, z) = to_world(mx, my);
            let r = (5.0 + r2.next() * 8.0) * METRES_PER_PX * 1.1;
            // water level: a little under the lowest point of the shore
            let mut level = f64::MAX;
            for k in 0..24 {
                let a = k as f64 / 24.0 * std::f64::consts::TAU;
                let (sx, sz) = (x + a.cos() * r * 1.3, z + a.sin() * r * 0.8);
                level = level.min(t.height_no_lakes(sx, sz));
            }
            t.lakes.push(Lake { x, z, r, level: level - 2.0 });
        }
        // a small lake out on the Southwest's grass (first pass)
        {
            let (x, z) = { let (mx, my) = pol(161.0, 252.0); to_world(mx, my) };
            let r = 2_600.0;
            let mut level = f64::MAX;
            for k in 0..24 {
                let a = k as f64 / 24.0 * std::f64::consts::TAU;
                level = level.min(t.height_no_lakes(x + a.cos() * r * 1.3, z + a.sin() * r * 0.8));
            }
            t.lakes.push(Lake { x, z, r, level: level - 1.5 });
        }
        // oases in the Northeast's dune sea: a hollow a little below the
        // lowest dune around it
        let mut oases = Vec::new();
        for (deg, rp, r) in [(-12.0, 268.0, 850.0), (-17.0, 372.0, 650.0)] {
            // well inland (move in toward the centre if the coast is near)
            let mut rp: f64 = rp;
            while rp > 150.0 && { let (mx, my) = pol(deg, rp); t.island.land_at(mx, my) < 0.12 } {
                rp -= 4.0;
            }
            let (x, z) = { let (mx, my) = pol(deg, rp); to_world(mx, my) };
            let mut low = f64::MAX;
            for k in 0..24 {
                let a = k as f64 / 24.0 * std::f64::consts::TAU;
                low = low.min(t.height_no_lakes(x + a.cos() * r * 3.0, z + a.sin() * r * 3.0));
            }
            oases.push(Oasis { x, z, r, floor: low - 12.0 });
        }
        t.oases = oases;
        // Steep sinkhole oases in the Northeast's dune sea and badlands.
        for (deg, desired_r, r, depth, seed, zone) in [(-14.0, 294.0, 1_100.0, 175.0, 23.8, 2usize), (-32.0, 322.0, 1_350.0, 210.0, 42.6, 1usize)] {
            let (mx, my) = (0..60)
                .find_map(|k| {
                    let rp = desired_r - k as f64 * 3.0;
                    if rp < 170.0 {
                        return None;
                    }
                    let (mx, my) = pol(deg, rp);
                    let mut weights = [0.0; 6];
                    t.island.region_weights(deg, mx, my, &mut weights);
                    let (x, z) = to_world(mx, my);
                    let zones = t.ne_zones_at(x, z);
                    (t.island.land_at(mx, my) > 0.12 && weights[1] > 0.7 && zones[zone] > 0.5).then_some((mx, my))
                })
                .expect("Northeast has land in the dune sea and badlands for the sinkholes");
            let (x, z) = to_world(mx, my);
            let mut rim_sum = 0.0;
            let mut rim_n = 0;
            for k in 0..32 {
                let a = k as f64 / 32.0 * std::f64::consts::TAU;
                let (sx, sz) = (x + a.cos() * r * 2.2, z + a.sin() * r * 2.2);
                let p = t.map_pt(sx, sz);
                let mut weights = [0.0; 6];
                t.island.region_weights(p.deg, p.x, p.y, &mut weights);
                if t.island.land_at(p.x, p.y) > 0.0 && weights[1] > 0.7 {
                    rim_sum += t.height_no_lakes(sx, sz);
                    rim_n += 1;
                }
            }
            let rim = if rim_n > 0 { rim_sum / rim_n as f64 } else { t.height_no_lakes(x, z) + depth };
            t.sinkhole_oases.push(SinkholeOasis { x, z, r, rim, depth, seed });
        }
        // the Needles: rock spires on an islet off the South coast, and in
        // the sea around it
        {
            let (ix, iy, _) = t.island.islets[4];
            let (cx, cz) = to_world(ix, iy);
            let mut rn = Rng::new(4_409);
            for k in 0..8 {
                let a = rn.next() * std::f64::consts::TAU;
                let d = if k == 0 { 0.0 } else { 1_200.0 + rn.next() * 4_800.0 };
                let top = if k == 0 { 380.0 } else { 140.0 + rn.next() * 210.0 };
                t.needles.push(Needle { x: cx + a.cos() * d, z: cz + a.sin() * d, r: 70.0 + top * 0.22, top });
            }
        }
        // rock domes in the Southwest grasslands, including the Three
        // Sisters cluster and the Lone Sentinel as the fourth dome
        let placements = [
            (146.0, 232.0, 2_100.0, 720.0, 0.10),
            (146.7, 232.2, 1_850.0, 650.0, 0.50),
            (145.4, 232.5, 1_700.0, 590.0, 0.85),
            (164.0, 292.0, 1_800.0, 850.0, 0.65),
            (137.0, 190.0, 1_100.0, 520.0, 0.15),
            (153.0, 190.0, 900.0, 470.0, 0.80),
            (170.0, 207.0, 1_050.0, 560.0, 0.45),
            (137.0, 241.0, 1_250.0, 620.0, 0.90),
            (155.0, 252.0, 850.0, 480.0, 0.25),
            (171.0, 264.0, 1_000.0, 540.0, 0.60),
            (140.0, 286.0, 1_400.0, 700.0, 0.35),
            (151.0, 307.0, 1_200.0, 650.0, 0.80),
            (170.0, 324.0, 900.0, 570.0, 0.10),
            (138.0, 337.0, 1_100.0, 610.0, 0.70),
            (158.0, 349.0, 1_300.0, 680.0, 0.40),
        ];
        let mut rd_rng = Rng::new(18_507);
        for (k, &(deg, rp, radius, top, blocky)) in placements.iter().enumerate() {
            let jitter = if k < 3 { 0.35 } else { 2.0 };
            let radial_jitter = if k < 3 { 0.45 } else { 7.0 };
            let valid = |deg: f64, rp: f64| {
                let (mx, my) = pol(deg, rp);
                let mut weights = [0.0; 6];
                t.island.region_weights(deg, mx, my, &mut weights);
                (t.island.land_at(mx, my) > 0.10 && weights[4] > 0.7).then_some((mx, my))
            };
            let spot = (0..24).find_map(|_| {
                let candidate_deg = deg + (rd_rng.next() - 0.5) * 2.0 * jitter;
                let candidate_rp = rp + (rd_rng.next() - 0.5) * 2.0 * radial_jitter;
                valid(candidate_deg, candidate_rp)
            });
            let (mx, my) = spot.unwrap_or_else(|| {
                (180..=360)
                    .step_by(2)
                    .flat_map(|candidate_rp| {
                        (135..=172).map(move |candidate_deg| (candidate_deg as f64, candidate_rp as f64))
                    })
                    .find_map(|(candidate_deg, candidate_rp)| valid(candidate_deg, candidate_rp))
                    .expect("Southwest has land for the rock dome placements")
            });
            let (x, z) = to_world(mx, my);
            let size = 0.94 + 0.12 * rd_rng.next();
            let height = 0.97 + 0.06 * rd_rng.next();
            let blockiness = (blocky + (rd_rng.next() - 0.5) * 0.12).clamp(0.0, 1.0);
            t.rock_domes.push(RockDome { x, z, r: radius * size, top: top * height, seed: rd_rng.next() * 100.0, blocky: blockiness });
        }
        // The primary dry creek starts in the inner Southwest, crosses the
        // starting grasslands, and bends toward the coast.
        let creek_map = [
            (150.0, 185.0),
            (146.0, 202.0),
            (151.0, 220.0),
            (150.0, 235.0),
            (157.0, 250.0),
            (164.0, 274.0),
            (160.0, 298.0),
            (152.0, 321.0),
            (149.0, 344.0),
            (156.0, 366.0),
        ];
        let creek_points = creek_map
            .iter()
            .map(|&(deg, r)| {
                let (mx, my) = pol(deg, r);
                to_world(mx, my)
            })
            .collect();
        t.dry_creeks.push(DryCreek::new(creek_points, 30.0, 5.5, 31.7));

        // A short scarp beside the starting approach; its lower side faces
        // southwest and drops toward the creek.
        let (mx, my) = pol(150.0, 232.0);
        let (cx, cz) = to_world(mx, my);
        let a = 150.0_f64.to_radians();
        let tangent = (-a.sin(), a.cos());
        let half_len = 7_000.0;
        t.plateau_edge = Some(PlateauEdge {
            start: (cx - tangent.0 * half_len, cz - tangent.1 * half_len),
            end: (cx + tangent.0 * half_len, cz + tangent.1 * half_len),
            downhill: (a.cos(), a.sin()),
            drop: 240.0,
            reach: 7_000.0,
            cliff_width: 180.0,
            seed: 8.3,
        });
        // The seasonal basin: a broad shallow hollow on even ground in the
        // middle Southwest, clear of the domes and the dry creek.
        {
            let creek: Vec<(f64, f64)> = t.dry_creeks.iter().flat_map(|c| c.points.iter().copied()).collect();
            let mut best: Option<(f64, f64, f64, f64)> = None;
            for k in 0..15 {
                for j in 0..9 {
                    let (deg, rp) = (148.0 + k as f64, 284.0 + j as f64 * 4.0);
                    let (mx, my) = pol(deg, rp);
                    let mut w = [0.0; 6];
                    t.island.region_weights(deg, mx, my, &mut w);
                    if t.island.land_at(mx, my) < 0.12 || w[4] < 0.75 {
                        continue;
                    }
                    let (x, z) = to_world(mx, my);
                    let clear = t.rock_domes.iter().all(|dm| (x - dm.x).hypot(z - dm.z) > dm.r * 2.0 + 4_000.0)
                        && creek.iter().all(|&(cx, cz)| (x - cx).hypot(z - cz) > 6_000.0);
                    if !clear {
                        continue;
                    }
                    let hs: Vec<f64> = (0..12)
                        .map(|a| {
                            let a = a as f64 / 12.0 * std::f64::consts::TAU;
                            t.height_no_lakes(x + a.cos() * 900.0, z + a.sin() * 900.0)
                        })
                        .collect();
                    let lo = hs.iter().cloned().fold(f64::MAX, f64::min);
                    let hi = hs.iter().cloned().fold(f64::MIN, f64::max);
                    // flattest ground nearest the asked-for spot (155°, r 300)
                    let score = (hi - lo) + 0.3 * ((deg - 155.0).abs() * 4.0 + (rp - 300.0).abs());
                    if best.is_none_or(|b| score < b.0) {
                        best = Some((score, x, z, lo));
                    }
                }
            }
            if let Some((_, x, z, rim)) = best {
                t.seasonal_basin = Some(SeasonalBasin { x, z, r: 900.0, depth: 14.0, rim, seed: 12.9 });
            }
        }
        // A ring of standing stones on the flattest ground just outside the
        // Three Sisters (the first dome), facing the plain.
        if let Some(dm) = t.rock_domes.first() {
            let mut best: Option<(f64, f64, f64)> = None;
            for k in 0..24 {
                let a = k as f64 / 24.0 * std::f64::consts::TAU;
                for f in [1.7, 2.0, 2.4] {
                    let (x, z) = (dm.x + a.cos() * dm.r * f, dm.z + a.sin() * dm.r * f);
                    if t.rock_domes.iter().any(|o| (x - o.x).hypot(z - o.z) < o.r * 1.5) {
                        continue;
                    }
                    let h0 = t.height_no_lakes(x, z);
                    let slope = (0..6)
                        .map(|b| {
                            let b = b as f64 / 6.0 * std::f64::consts::TAU;
                            (t.height_no_lakes(x + b.cos() * 40.0, z + b.sin() * 40.0) - h0).abs()
                        })
                        .fold(0.0, f64::max);
                    if best.is_none_or(|bs| slope < bs.0) {
                        best = Some((slope, x, z));
                    }
                }
            }
            if let Some((_, x, z)) = best {
                t.standing_stones = Some(StandingStones { x, z, seed: 3.7 });
            }
        }
        // A broad, high arch in the Northeast badlands, with its feet set
        // into the existing ground and the opening clear beneath the crown.
        let (mx, my) = pol(-35.0, 300.0);
        let (x, z) = to_world(mx, my);
        let a = 38.0_f64.to_radians();
        let axis = (a.cos(), a.sin());
        let span = 24_000.0;
        let left = (x - axis.0 * span * 0.5, z - axis.1 * span * 0.5);
        let right = (x + axis.0 * span * 0.5, z + axis.1 * span * 0.5);
        let base = (t.height_no_lakes(left.0, left.1) + t.height_no_lakes(right.0, right.1)) * 0.5;
        t.natural_arch = Some(NaturalArch {
            x,
            z,
            axis,
            span,
            pillar_r: 2_600.0,
            height: 2_100.0,
            thickness: 480.0,
            depth: 3_600.0,
            base,
            seed: 51.4,
        });
        // the Terrace Lakes: on low Northwest ground clear of its big lakes,
        // stepping down away from the North's range
        'find: for deg in (196..=234).rev().step_by(3) {
            for rp in (165..=285).step_by(12) {
                let (deg, rp) = (deg as f64, rp as f64);
                let start = { let (mx, my) = pol(deg, rp); to_world(mx, my) };
                let toward = { let (mx, my) = pol(deg - 30.0, rp + 25.0); to_world(mx, my) };
                let (dx, dz) = (toward.0 - start.0, toward.1 - start.1);
                let dl = dx.hypot(dz);
                let tr = Terraces::new(start, (dx / dl, dz / dl));
                let ok = tr.lakes.iter().all(|lk| {
                    let (mx, my) = to_map(lk.x, lk.z);
                    t.island.land_at(mx, my) > 0.08
                        && t.island.region_at(to_map_deg(mx, my), mx, my) == 5
                        && t.height_no_lakes(lk.x, lk.z) < 120.0
                        && t.lakes.iter().all(|l| ((lk.x - l.x) / 1.3).hypot((lk.z - l.z) / 0.8) > l.r * 1.3 + 14_000.0)
                });
                if ok {
                    t.terraces = Some(tr);
                    break 'find;
                }
            }
        }
        // where the land really meets the sea along the canyon and the rivers
        // (the coastline's noise moves it a few km from the map's outline):
        // the canyon must end, and its natural wall stand, short of the
        // nearest point of the shore anywhere across its width
        let shore = t.real_shore(&t.canyon.path, &[-35_000.0, -17_500.0, 0.0, 17_500.0, 35_000.0]);
        t.canyon.path.coast_s = shore;
        for i in 0..t.rivers.len() {
            let shore = t.real_shore(&t.rivers[i].path, &[0.0]);
            t.rivers[i].path.coast_s = shore;
        }
        // rivers: their water falls steadily from the central range to the sea
        for i in 0..t.rivers.len() {
            let ground: Vec<f64> = t.rivers[i].path.pts.iter().map(|&(x, z)| t.height_no_lakes(x, z)).collect();
            t.rivers[i].set_levels(&ground);
        }
        // the bridge city at the canyon's midway point: its deck is level
        // with the higher rim, and each end stands on flattened ground
        let ((cx, cz), (tx, tz)) = t.canyon.path.at(t.canyon.mid_s);
        let axis = (-tz, tx);
        let span_half = t.canyon.half_width(t.canyon.mid_s);
        let half_len = span_half + 1_500.0;
        let rim = |sgn: f64| t.height_no_lakes(cx + axis.0 * sgn * (span_half + 2_500.0), cz + axis.1 * sgn * (span_half + 2_500.0));
        let deck_y = rim(1.0).max(rim(-1.0)).max(5.0) + 20.0;
        t.bridge = BridgeSite { centre: (cx, cz), axis, half_len, span_half, half_w: DECK_HALF_W, deck_y, spring_half: span_half * 0.8, spring_y: deck_y - 8_000.0 };
        t.features = true;
        // The water at Plateau Fall: a spring pool on the plateau behind the
        // lip, a short run to the edge, the fall, and a plunge pool in a
        // gorge cut back into the scarp (first pass).
        if let Some(edge) = &t.plateau_edge {
            let dl = edge.downhill.0.hypot(edge.downhill.1);
            let down = (edge.downhill.0 / dl, edge.downhill.1 / dl);
            // the scarp is centred on the start: the fall is 900 m along it (450 m on the half-size island), to the
            // start's right, so the start isn't at its foot
            let along_scarp = -900.0;
            let mid = ((edge.start.0 + edge.end.0) * 0.5 - down.1 * along_scarp, (edge.start.1 + edge.end.1) * 0.5 + down.0 * along_scarp);
            // find the face: the steepest drop on a line across the scarp, then
            // its top (the lip) and its foot
            let along = |a: f64| (mid.0 + down.0 * a, mid.1 + down.1 * a);
            let hs: Vec<(f64, f64)> = (0..=900)
                .map(|k| {
                    let a = -900.0 + k as f64 * 2.0;
                    let p = along(a);
                    (a, t.height_no_lakes(p.0, p.1))
                })
                .collect();
            let steep = (0..hs.len() - 1).max_by(|&i, &j| (hs[i].1 - hs[i + 1].1).total_cmp(&(hs[j].1 - hs[j + 1].1))).unwrap_or(450);
            let mut top_i = steep;
            while top_i > 0 && hs[top_i - 1].1 - hs[top_i].1 > 0.3 {
                top_i -= 1;
            }
            let mut foot_i = steep + 1;
            while foot_i + 1 < hs.len() && hs[foot_i].1 - hs[foot_i + 1].1 > 0.3 {
                foot_i += 1;
            }
            let lip_a = hs[top_i].0 - 2.0;
            let foot_a = hs[foot_i].0 - lip_a;
            let at = |a: f64| along(lip_a + a);
            let lip = at(0.0);
            let spring = at(-60.0);
            let top = t.height_no_lakes(spring.0, spring.1) - 1.2;
            let foot = at(foot_a + 30.0);
            let bottom = t.height_no_lakes(foot.0, foot.1) - 0.8;
            let pool = at(foot_a + 30.0);
            t.plateau_fall = Some(PlateauFall {
                fall: Fall { lip, dir: down, width: 24.0, top, bottom },
                upper: (spring.0, spring.1, 32.0),
                lower: (pool.0, pool.1, 40.0),
                gorge: foot_a + 30.0,
            });
        }
        // the great arch springs from the walls 8 km below the deck
        let mut x = 0.0;
        while x < span_half {
            if t.height_no_lakes(cx + axis.0 * x, cz + axis.1 * x) >= t.bridge.spring_y {
                break;
            }
            x += 50.0;
        }
        t.bridge.spring_half = x;
        t.city = crate::city::layout(&t.bridge);
        // the ruined outpost beside the Southeast approach to the bridge
        let ends = t.bridge.ends();
        let (bcx, bcz) = t.bridge.centre;
        let se = ends
            .into_iter()
            .find(|&(ex, ez)| {
                let (ox, oz) = (ex - bcx, ez - bcz);
                let l = ox.hypot(oz);
                t.sample(ex + ox / l * 3_000.0, ez + oz / l * 3_000.0).region == 2
            })
            .unwrap_or(ends[0]);
        let (ox, oz) = (se.0 - bcx, se.1 - bcz);
        let l = ox.hypot(oz);
        let (ux, uz) = (ox / l, oz / l);
        // at the foot of the approach ramp, a little off to the side
        let (px, pz) = (se.0 + ux * 5_200.0 - uz * 900.0, se.1 + uz * 5_200.0 + ux * 900.0);
        let (fx, fz) = (se.0 - px, se.1 - pz);
        let fl = fx.hypot(fz);
        t.outpost = Outpost { x: px, z: pz, y: f64::NAN, facing: (fx / fl, fz / fl) };
        t.outpost.y = t.height_no_lakes(px, pz);
        t
    }

    /// Set the spires of some range peaks so their summits are at their targets.
    fn size_range_peaks(&mut self, which: std::ops::Range<usize>) {
        for i in which {
            let pk = self.peaks[i];
            let h = self.height_no_lakes(pk.x, pk.z);
            self.peaks[i].spire_m = (pk.spire_m + pk.target - h).max(0.15 * pk.target);
        }
    }

    fn map_pt(&self, wx: f64, wz: f64) -> MapPt {
        let (x, y) = to_map(wx, wz);
        let (dx, dy) = (x - CX, y - CY);
        let r = dx.hypot(dy);
        let deg = dy.atan2(dx) / D2R;
        let l = self.island.land_value(x, y, r, deg);
        MapPt { x, y, r, deg, l }
    }

    /// Rough distance to the shore in metres (positive inland).
    fn shore_dist(p: &MapPt) -> f64 {
        p.l * coast_r(p.deg) * METRES_PER_PX
    }

    /// The landform of each region, in metres above the sea (before the
    /// coast, the region-border ridgelines and the central mountains).
    fn region_relief(&self, k: usize, p: &MapPt, x: f64, z: f64) -> f64 {
        let n = &self.island.noise;
        match k {
            // North, rock mines: high, rugged, knife-edged rock mountains
            // with deep narrow canyons
            0 => {
                let r = n.ridged(x / 16_000.0 + 11.0, z / 16_000.0, 5);
                let crags = n.ridged(x / 3_000.0, z / 3_000.0 + 7.0, 4);
                let canyon = (1.0 - n.n2(x / 9_000.0 - 3.0, z / 9_000.0 + 1.0).abs()).powi(10);
                1200.0 + 3800.0 * r.powf(2.2) + 700.0 * (crags - 0.45) * (0.4 + r) - 900.0 * canyon
            }
            // Northeast, lava flows and desert, in three parts: lava fields
            // of cones and broken, hummocky flows in the north; badlands of
            // stepped mesas and gullied, terraced hills in the middle; and a
            // sea of tall dunes in the south, by the canyon
            1 => {
                let [lv, bd, du] = self.ne_zones(p, x, z);
                let base = 700.0 + 200.0 * n.fbm(x / 40_000.0, z / 40_000.0 + 3.0, 3);
                let mut h = 0.0;
                if lv > 0.0 {
                    let c = n.fbm(x / 6_000.0 + 13.0, z / 6_000.0 - 2.0, 2);
                    let cones = sm(0.32, 0.52, c).powi(2) * 750.0;
                    let hummock = 40.0 * (n.ridged(x / 1_800.0 + 5.0, z / 1_800.0, 3) - 0.45) + 9.0 * (n.ridged(x / 220.0, z / 220.0 - 3.0, 2) - 0.45);
                    h += lv * (base + 80.0 + cones + hummock);
                }
                if bd > 0.0 {
                    let m = n.fbm(x / 14_000.0 - 4.0, z / 14_000.0, 4);
                    let mesas = sm(0.03, 0.04, m) * 380.0 + sm(0.17, 0.178, m) * 300.0 + sm(0.3, 0.306, m) * 220.0;
                    let hills = n.ridged(x / 5_000.0 - 2.0, z / 5_000.0 + 6.0, 4);
                    let steps = (hills * 6.0).floor() / 6.0 + sm(0.75, 1.0, (hills * 6.0).fract()) / 6.0;
                    let gully = (1.0 - n.n2(x / 900.0 + 1.0, z / 900.0).abs()).powi(8) * 70.0 + (1.0 - n.n2(x / 260.0, z / 260.0 + 4.0).abs()).powi(10) * 25.0;
                    h += bd * (base - 50.0 + mesas + 300.0 * steps - gully);
                }
                if du > 0.0 {
                    let u = x * 0.8 + z * 0.6;
                    let wave = (u / 1500.0 + 2.5 * n.n2(x / 5_000.0, z / 5_000.0)) * std::f64::consts::PI;
                    let dunes = (1.0 - wave.sin().abs()).powf(1.5) * (130.0 + 60.0 * n.n2(x / 9_000.0, z / 9_000.0));
                    // smaller dunes riding on the big ones, crests across the wind
                    let u2 = x * 0.75 - z * 0.66;
                    let wave2 = (u2 / 320.0 + 1.6 * n.n2(x / 1_400.0 + 3.0, z / 1_400.0)) * std::f64::consts::PI;
                    let ripples = (1.0 - wave2.sin().abs()).powi(2) * 28.0;
                    h += du * (base - 80.0 + dunes + ripples);
                }
                h
            }
            // Southeast, mid forest with fields: soft rolling green hills
            // (with a broad, open valley across its middle where the fields are)
            2 => {
                let v = self.se_valley(p, x, z);
                180.0 - 110.0 * v + (160.0 * n.fbm(x / 8_000.0 + 5.0, z / 8_000.0, 4) + 50.0 * n.fbm(x / 2_000.0, z / 2_000.0 - 9.0, 3)) * (1.0 - 0.7 * v)
            }
            // South, dark forest: steep, tall wooded hills and deep ravines
            3 => {
                let r = n.ridged(x / 9_000.0 - 7.0, z / 9_000.0 + 3.0, 4);
                let ravine = (1.0 - n.n2(x / 4_000.0 + 2.0, z / 4_000.0).abs()).powi(6);
                500.0 + 1400.0 * r.powf(1.4) - 300.0 * ravine
            }
            // Southwest, grasslands: flat open plains with lone, steep-sided
            // rock domes rising out of them
            4 => {
                let b = n.fbm(x / 12_000.0 + 2.0, z / 12_000.0, 3);
                let dome = sm(0.42, 0.47, b) * (260.0 + 120.0 * n.n2(x / 3_000.0, z / 3_000.0));
                // low rolling hills in places, and small rocky outcrops
                let hills = 70.0 * (n.fbm(x / 7_000.0 + 9.0, z / 7_000.0, 3) + 0.2).max(0.0);
                let tor = self.sw_tor(x, z) * (16.0 + 10.0 * n.n2(x / 240.0, z / 240.0));
                110.0 + 12.0 * n.fbm(x / 9_000.0 - 1.0, z / 9_000.0, 3) + dome + hills + tor
            }
            // Northwest, lakes and swampy forest: flat, low wetland
            _ => 25.0 + 6.0 * n.fbm(x / 3_000.0 + 8.0, z / 3_000.0, 3),
        }
    }

    /// The Northeast's parts at a spot: weights (lava fields, badlands,
    /// dune sea) by direction, with wandering edges.
    pub fn ne_zones_at(&self, wx: f64, wz: f64) -> [f64; 3] {
        let p = self.map_pt(wx, wz);
        self.ne_zones(&p, wx, wz)
    }

    fn ne_zones(&self, p: &MapPt, wx: f64, wz: f64) -> [f64; 3] {
        let n = &self.island.noise;
        let zd = p.deg + 6.0 * n.fbm(wx / 140_000.0 + 3.0, wz / 140_000.0, 3) + 2.0 * n.n2(wx / 30_000.0, wz / 30_000.0 + 5.0);
        let lava = sm(-35.5, -39.5, zd);
        let dunes = sm(-25.5, -21.5, zd);
        [lava, (1.0 - lava - dunes).max(0.0), dunes]
    }

    /// The Southeast's open valley (0–1), a broad band across its middle.
    fn se_valley(&self, p: &MapPt, wx: f64, wz: f64) -> f64 {
        let r = p.r + 14.0 * self.island.noise.fbm(wx / 120_000.0 + 2.0, wz / 120_000.0, 3);
        sm(135.0, 170.0, r) * (1.0 - sm(255.0, 295.0, r))
    }

    /// The Southwest's small rocky outcrops (0–1).
    fn sw_tor(&self, wx: f64, wz: f64) -> f64 {
        sm(0.5, 0.58, self.island.noise.fbm(wx / 1_100.0 + 31.0, wz / 1_100.0, 2))
    }

    /// Ash and broken lava ground around St. Helens (0–1), spread farther
    /// downwind to the north-east.
    pub fn ash_at(&self, wx: f64, wz: f64) -> f64 {
        let (dx, dz) = (wx - self.helens.0, wz - self.helens.1);
        // along the north-east axis (east, north) and across it
        let (u, v) = (dx * 0.6 - dz * 0.8, dx * 0.8 + dz * 0.6);
        let dn = ((u - 30_000.0) / 210_000.0).hypot(v / 150_000.0);
        if dn > 1.3 {
            return 0.0;
        }
        let n = &self.island.noise;
        sm(1.0, 0.55, dn + 0.14 * n.fbm(wx / 40_000.0 + 2.0, wz / 40_000.0, 3))
    }

    /// Headland cliffs (0–1) at a spot: where the coast juts out, except
    /// along the east-coast cliffs and the Northwest's marshes.
    fn headland_cliff(&self, p: &MapPt, nw: f64) -> f64 {
        sm(0.35, 0.7, headland(p.deg)) * (1.0 - cliff_w(p.deg)) * (1.0 - nw) * sm(150.0, 220.0, p.r)
    }

    /// Ground height on land, metres (before lakes).
    fn land_height(&self, p: &MapPt, wx: f64, wz: f64) -> f64 {
        let n = &self.island.noise;
        let shore = Self::shore_dist(p);
        let (d1, d2) = ((wx - self.everest.0).hypot(wz - self.everest.1), (wx - self.helens.0).hypot(wz - self.helens.1));
        // each region's landform, rising from low coasts
        let inland = sm(0.0, 45_000.0, shore);
        let mut wr = [0.0; 6];
        self.island.region_weights(p.deg, p.x, p.y, &mut wr);
        sharpen(&mut wr, 4);
        let mut h = 1.2;
        for (k, &w) in wr.iter().enumerate() {
            if w > 0.0 {
                h += w * inland * self.region_relief(k, p, wx, wz);
            }
        }
        // mountain ranges along the North / Northeast and Northwest / North
        // borders, from the central range out to the coast
        if p.r > 95.0 {
            for k in RANGE_BORDERS {
                let pd = (angd(p.deg - self.island.border_angle(k, p.r)) * D2R * p.r).abs();
                if pd < 32.0 {
                    let core = (-(pd / 9.0).powf(1.6)).exp();
                    let crest = 0.55 + 0.45 * n.ridged(wx / 18_000.0 + 7.0 * k as f64, wz / 18_000.0, 4);
                    let peaks = n.ridged(wx / 6_000.0 + 2.0, wz / 6_000.0 - 1.0, 4) - 0.45;
                    h += core * (3_400.0 * crest + 1_400.0 * peaks) * sm(95.0, 130.0, p.r) * sm(0.0, 25_000.0, shore) * (1.0 - 0.85 * pass_dip(k, p.r));
                }
            }
        }
        // tablelands linking regions
        for tb in &self.tablelands {
            h = tb.lift(n, wx, wz, h);
        }
        for dm in &self.rock_domes {
            h = dm.lift(n, wx, wz, h);
        }
        if let Some(b) = &self.seasonal_basin {
            h = b.shape(n, wx, wz, h);
        }
        // a range of lesser mountains around the giants
        let mask = ((-(d1 / RANGE_R).powf(1.6)).exp() + 0.35 * (-(d2 / 110_000.0).powf(1.6)).exp()).min(1.0);
        if mask > 0.002 {
            let r = n.ridged(wx / 45_000.0 - 21.0, wz / 45_000.0 + 8.0, 5);
            let range = 2200.0 + 8000.0 * r.powf(1.6) + 1500.0 * (n.ridged(wx / 12_000.0 + 5.0, wz / 12_000.0, 4) - 0.45);
            h += mask * range * sm(6_000.0, 30_000.0, d1) * sm(12_000.0, 70_000.0, d2) * inland;
        }
        // Mount Everest (a broad massif and a steep summit spire) and the
        // peaks of the giants' range around both giants, ribbed with ridges
        let mut big = 0.0;
        let mut summit_fade = sm(1_500.0, 12_000.0, d1);
        if d1 < 900_000.0 {
            big += self.ev_spire_m * (-(d1 / EV_SPIRE_R)).exp() + EV_MASSIF_M * (-(d1 / EV_MASSIF_R).powf(EV_MASSIF_P)).exp();
        }
        let mut peaks = 0.0;
        for pk in &self.peaks {
            let d = (wx - pk.x).hypot(wz - pk.z);
            if d < 5.0 * pk.body_r {
                peaks += pk.spire_m * (-(d / pk.spire_r)).exp() + pk.body_m * (-(d / pk.body_r).powf(1.6)).exp();
                summit_fade = summit_fade.min(sm(1_000.0, 0.2 * pk.spire_r, d));
            }
        }
        // ridges join the range peaks; where a peak stands higher, the peak wins
        let mut ridge: f64 = 0.0;
        if peaks > 0.0 || d1 < 1_200_000.0 {
            let (wob_x, wob_z) = (n.n2(wx / 90_000.0 + 7.0, wz / 90_000.0), n.n2(wx / 90_000.0, wz / 90_000.0 - 3.0));
            for r in &self.ridges {
                let wob = 0.5 * r.saddle;
                ridge = ridge.max(r.height_at(wx + wob * wob_x, wz + wob * wob_z));
            }
            if ridge > 0.0 {
                ridge *= 0.82 + 0.36 * (n.ridged(wx / 14_000.0 + 2.0, wz / 14_000.0 - 5.0, 4) - 0.45);
            }
        }
        big += peaks.max(ridge);
        if big > 0.0 {
            h += big + (n.ridged(wx / 9_000.0 + 40.0, wz / 9_000.0, 5) - 0.45) * 0.06 * big * summit_fade;
        }
        // Mount St. Helens: a volcanic cone with its crater breached to the north
        if d2 < 400_000.0 {
            let cone = (-(d2 / HEL_R)).exp();
            let crater = (-(d2 / HEL_CRATER_R).powf(2.6)).exp();
            let ang = (wz - self.helens.1).atan2(wx - self.helens.0).to_degrees();
            let north = (-(angd(ang + 90.0) / 35.0).powi(2)).exp();
            let breach = north * (-(d2 / (2.4 * HEL_CRATER_R)).powi(2)).exp();
            h += self.hel_m * (cone - 0.4 * crater - 0.25 * breach).max(0.0);
        }
        // ash fields and broken, hummocky lava ground around St. Helens
        let ash = self.ash_at(wx, wz);
        if ash > 0.0 {
            h += ash * (60.0 * (n.ridged(wx / 2_500.0 + 3.0, wz / 2_500.0, 3) - 0.45) + 14.0 * (n.ridged(wx / 300.0, wz / 300.0 + 8.0, 2) - 0.45)) * sm(0.0, 4_000.0, shore);
        }
        // white cliffs along the east coast: sheer walls of varying height
        let cw = cliff_w(p.deg) * sm(230.0, 300.0, p.r);
        if cw > 0.0 {
            let tall = CLIFF_M * (1.0 + 0.9 * n.fbm(wx / 30_000.0 + 4.0, wz / 30_000.0, 3)).clamp(0.3, 1.7);
            h += cw * tall * sm(0.0, 140.0, shore + 60.0 * n.n2(wx / 900.0, wz / 900.0));
        }
        // headlands stand as cliffs
        let hc = self.headland_cliff(p, wr[5]);
        if hc > 0.0 {
            let tall = 170.0 * (1.0 + 0.7 * n.fbm(wx / 25_000.0 + 8.0, wz / 25_000.0, 3)).clamp(0.4, 1.8) * (0.55 + 0.45 * sm(-0.3, 0.3, n.n2(wx / 2_500.0 - 6.0, wz / 2_500.0)));
            // (the headland's top falls back to the land behind it)
            h += hc * tall * sm(0.0, 110.0, shore + 50.0 * n.n2(wx / 700.0, wz / 700.0)) * (1.0 - sm(2_500.0, 14_000.0, shore));
        }
        // lava flows run in shallow channels
        let crust = self.lava.crust_at(p.x, p.y);
        if crust > 0.0 {
            h -= 18.0 * sm(0.0, 0.3, crust);
        }
        // small bumps underfoot (none at the summits)
        h += (5.0 * n.fbm(wx / 700.0 - 3.3, wz / 700.0 + 9.1, 3) + 0.8 * n.fbm(wx / 110.0 + 1.9, wz / 110.0, 2))
            * sm(0.0, 3000.0, shore)
            * sm(300.0, 3000.0, d1);
        // the Needles' islet: low rock, with the spires standing on it
        if let Some(nd) = self.needles.first() {
            let d = (wx - nd.x).hypot(wz - nd.z);
            if d < 30_000.0 {
                h = lerp(h, 14.0 + 10.0 * n.n2(wx / 1_500.0, wz / 1_500.0), sm(30_000.0, 18_000.0, d));
            }
        }
        if let Some(nh) = needle_height(&self.needles, wx, wz) {
            h = h.max(nh);
        }
        // oases in the dune sea, and the Terrace Lakes
        for oa in &self.oases {
            h = oa.shape(wx, wz, h);
        }
        for oa in &self.sinkhole_oases {
            h = oa.shape(n, wx, wz, h);
        }
        if let Some(tr) = &self.terraces {
            h = tr.shape(n, wx, wz, h);
        }
        if self.features {
            h = self.border_features(p, wx, wz, h);
        }
        if let Some(arch) = &self.natural_arch {
            h = arch.lift(n, wx, wz, h);
        }
        h
    }

    /// The canyon (with its sea wall and the bridge's flattened ends) and
    /// the rivers, cut into the land.
    fn border_features(&self, p: &MapPt, wx: f64, wz: f64, h: f64) -> f64 {
        let n = &self.island.noise;
        let mut h = h;
        let b = &self.bridge;
        for (ex, ez) in b.ends() {
            let d = (wx - ex).hypot(wz - ez);
            if d < ABUTMENT_BLEND {
                h = lerp(h, b.deck_y - 1.0, sm(ABUTMENT_BLEND, ABUTMENT_R, d));
            }
        }
        h = self.outpost.pad(wx, wz, h);
        if let Some((d, s)) = self.canyon.path.nearest(wx, wz, p.r) {
            h += self.canyon.sea_wall(d, s);
            h -= self.canyon.carve(n, wx, wz, d, s);
        }
        for rv in &self.rivers {
            if let Some((d, s)) = rv.locate(n, wx, wz, p.r) {
                h = rv.cut(h, d, s);
            }
        }
        if let Some(edge) = &self.plateau_edge {
            h = edge.lower(n, wx, wz, h);
        }
        if let Some(pf) = &self.plateau_fall {
            h = pf.shape(n, wx, wz, h);
        }
        for creek in &self.dry_creeks {
            h = creek.lower(n, wx, wz, h);
        }
        h
    }

    /// The first distance along `path` where the ground (without the
    /// canyon and rivers) drops into the sea, nearest of the lines run
    /// `offsets` metres to either side of the path.
    fn real_shore(&self, path: &BorderPath, offsets: &[f64]) -> f64 {
        let end = *path.s.last().unwrap_or(&path.coast_s);
        let mut best = end;
        for &off in offsets {
            let mut s = (path.coast_s - 60_000.0).max(0.0);
            let mut wet = 0;
            while s < end {
                let ((x, z), (dx, dz)) = path.at(s);
                if self.height_no_lakes(x - dz * off, z + dx * off) < 0.0 {
                    wet += 1;
                    if wet == 3 {
                        best = best.min(s - 500.0);
                        break;
                    }
                } else {
                    wet = 0;
                }
                s += 250.0;
            }
        }
        best
    }

    /// How far the canyon has cut down here (0 outside it).
    pub fn canyon_cut(&self, wx: f64, wz: f64) -> f64 {
        let p = self.map_pt(wx, wz);
        match self.canyon.path.nearest(wx, wz, p.r) {
            Some((d, s)) => self.canyon.carve(&self.island.noise, wx, wz, d, s),
            None => 0.0,
        }
    }

    /// The river water level here, if a river runs here.
    fn river_water(&self, p: &MapPt, wx: f64, wz: f64) -> Option<f64> {
        for rv in &self.rivers {
            if let Some((d, s)) = rv.locate(&self.island.noise, wx, wz, p.r) {
                if d < rv.half_width(s) * 1.3 && s < rv.path.coast_s + 3_000.0 {
                    return Some(rv.level_at(s));
                }
            }
        }
        None
    }

    /// A sea stack (a rock pillar standing in the sea off the cliffs): its
    /// height here, if there is one.
    fn sea_stack(&self, p: &MapPt, wx: f64, wz: f64, shore: f64) -> Option<f64> {
        let needle = needle_height(&self.needles, wx, wz);
        if needle.is_some() {
            return needle;
        }
        let off = -shore;
        if !(60.0..4_000.0).contains(&off) {
            return None;
        }
        let mut cw = cliff_w(p.deg) * sm(230.0, 300.0, p.r);
        if cw <= 0.0 && sm(0.35, 0.7, headland(p.deg)) > 0.0 {
            let mut wr = [0.0; 6];
            self.island.region_weights(p.deg, p.x, p.y, &mut wr);
            cw = 0.3 * self.headland_cliff(p, wr[5]);
        }
        if cw <= 0.0 || !(60.0..4_000.0).contains(&off) {
            return None;
        }
        const CELL: f64 = 700.0;
        let (ci, cj) = ((wx / CELL).floor() as i64, (wz / CELL).floor() as i64);
        let mut best: Option<f64> = None;
        for dj in -1..=1 {
            for di in -1..=1 {
                let mut r = Rng::new(((ci + di) as u64).wrapping_mul(73_856_093) ^ ((cj + dj) as u64).wrapping_mul(19_349_663) ^ 0x5eed);
                if r.next() > 0.28 {
                    continue;
                }
                let sx = ((ci + di) as f64 + 0.2 + 0.6 * r.next()) * CELL;
                let sz = ((cj + dj) as f64 + 0.2 + 0.6 * r.next()) * CELL;
                let rad = 50.0 + 100.0 * r.next();
                let top = CLIFF_M * (0.25 + 0.75 * r.next()) * cw;
                let d = (wx - sx).hypot(wz - sz);
                let v = top * sm(rad * 1.2, rad * 0.8, d) - 2.0;
                if v > 0.0 {
                    best = Some(best.map_or(v, |b: f64| b.max(v)));
                }
            }
        }
        best
    }

    /// The ground of an outer island (or its slope under the sea) at a spot out at sea.
    fn isle_spot(&self, wx: f64, wz: f64, floor: f64) -> Option<IsleSpot<'_>> {
        self.isles.near(wx, wz)?.spot(&self.island.noise, wx, wz, floor)
    }

    /// An outer island's look at a spot: fills the sample and gives its colour (0–255). Each island has its own
    /// ground and the plants of the region it lies off (first pass).
    fn isle_sample(&self, sp: &IsleSpot, wx: f64, wz: f64, s: &mut Sample) -> [f64; 3] {
        let n = &self.island.noise;
        let i = sp.isle;
        s.h = sp.h;
        s.shore = sp.inside;
        s.region = i.region;
        s.region2 = i.region;
        s.mix2 = 0.0;
        s.patch = n.fbm(wx / 220.0 + 41.0, wz / 220.0 - 17.0, 2) as f32;
        if sp.h < 0.6 || sp.lagoon {
            // the sea round it, or its lagoon: pale sand in the shallows, darker deeper down
            s.water = Some(0.0);
            let t = sm(0.0, if sp.lagoon { 400.0 } else { 3000.0 }, -sp.h);
            return [lerp(220.0, 120.0, t), lerp(210.0, 130.0, t), lerp(168.0, 120.0, t)];
        }
        let var = 1.0 + 0.07 * n.fbm(wx / 2_500.0 + 11.0, wz / 2_500.0, 3) + 0.03 * n.n2(wx / 180.0, wz / 180.0 + 4.0);
        let beach = sm(0.03 * i.r, 0.004 * i.r, sp.inside);
        let mix = |a: [f64; 3], b: [f64; 3], t: f64| [lerp(a[0], b[0], t), lerp(a[1], b[1], t), lerp(a[2], b[2], t)];
        let lush = sm(0.25, 0.75, n.fbm(wx / 6_000.0 - 3.0, wz / 6_000.0 + 8.0, 3) + 0.5);
        let c = match i.kind {
            IsleKind::Frost => {
                // mostly bare grey rock with a little moss low down, snowfields over the upper slopes
                let low = sm(0.16, 0.05, sp.h / (i.top + 150.0));
                let ground = mix([124.0, 128.0, 134.0], [104.0, 120.0, 92.0], (1.0 - sp.steep) * lush * low * 0.7);
                let snow = sm(0.1, 0.24, sp.h / (i.top + 150.0) + 0.05 * n.fbm(wx / 1_800.0, wz / 1_800.0 + 21.0, 3)) * (1.0 - sp.steep * 0.6);
                s.rock = (sp.steep * 1.2).max(0.6).min(1.0) as f32;
                s.forest = (0.06 * (1.0 - snow) * (1.0 - sp.steep) * lush * low) as f32;
                s.wet = 0.2;
                mix(mix(ground, [236.0, 240.0, 244.0], snow), [118.0, 116.0, 112.0], beach)
            }
            IsleKind::Ember => {
                // basalt and ash on the cone, a little green on the lower slopes, black sand beaches, and
                // glowing lava in the crater
                let cone = sm(i.r * 0.6, i.r * 0.2, (wx - i.x).hypot(wz - i.z));
                let ground = mix([44.0, 40.0, 40.0], [96.0, 92.0, 88.0], cone * 0.8);
                let green = (1.0 - cone) * lush * (1.0 - sp.steep) * 0.6;
                s.ne_zone = 0;
                s.ash = (cone * 0.7) as f32;
                s.rock = (0.4 + sp.steep * 0.6).min(1.0) as f32;
                s.sand = beach as f32;
                s.forest = (green * 0.15) as f32;
                if sp.crater > 0.0 {
                    s.glow = sm(0.6, 1.0, sp.crater) as f32;
                }
                let c = mix(mix(ground, [86.0, 100.0, 66.0], green), [36.0, 34.0, 34.0], beach);
                mix(c, [200.0, 90.0, 30.0], sm(0.6, 1.0, sp.crater))
            }
            IsleKind::Crater => {
                // grass on the ring's top, cracked grey stone in its cliffs
                let cliff = sp.steep.max(sm(0.4, 0.9, 1.0 - sp.rel) * 0.4);
                s.rock = cliff.min(1.0) as f32;
                s.sand = (beach * 0.6) as f32;
                s.forest = (0.18 * (1.0 - cliff) * lush) as f32;
                let c = mix([120.0, 138.0, 82.0], [146.0, 144.0, 134.0], cliff);
                mix(c, [200.0, 192.0, 168.0], beach)
            }
            IsleKind::Atoll => {
                // white sand all round, green further in
                let sand = sm(0.25 * i.r, 0.05 * i.r, sp.inside).max(beach);
                s.sand = sand as f32;
                s.forest = (0.3 * (1.0 - sand)) as f32;
                mix([126.0, 164.0, 92.0], [232.0, 224.0, 196.0], sand)
            }
            IsleKind::Mist => {
                // deep green and moss, dark rock where it is too steep for trees, dark sand at the shore
                s.rock = (sp.steep * 1.1).min(1.0) as f32;
                s.forest = (0.85 * (1.0 - sp.steep)) as f32;
                s.wet = 0.55;
                let c = mix(mix([50.0, 90.0, 54.0], [68.0, 108.0, 62.0], lush), [82.0, 88.0, 82.0], sp.steep);
                mix(c, [96.0, 92.0, 80.0], beach)
            }
        };
        [c[0] * var, c[1] * var, c[2] * var]
    }

    fn sea_floor(shore: f64) -> f64 {
        let off = -shore; // metres out to sea
        if off < 10_000.0 {
            -(1.0 + off * 0.02)
        } else {
            -(201.0 + (off - 10_000.0) * 0.05).min(4000.0)
        }
    }

    fn height_no_lakes(&self, wx: f64, wz: f64) -> f64 {
        let p = self.map_pt(wx, wz);
        if p.l <= 0.0 {
            let shore = Self::shore_dist(&p);
            let floor = Self::sea_floor(shore);
            if let Some(sp) = self.isle_spot(wx, wz, floor) {
                return sp.h;
            }
            return match self.sea_stack(&p, wx, wz, shore) {
                Some(top) => top.max(floor),
                None => floor,
            };
        }
        self.land_height(&p, wx, wz)
    }

    /// The lake a spot is in (or near), with its scaled distance (1 = shore).
    fn lake_at(&self, wx: f64, wz: f64) -> Option<(&Lake, f64)> {
        for lk in &self.lakes {
            let dd = ((wx - lk.x) / 1.3).hypot((wz - lk.z) / 0.8) / lk.r;
            if dd < 1.15 {
                return Some((lk, dd));
            }
        }
        None
    }

    fn apply_lake(h: f64, lk: &Lake, dd: f64) -> f64 {
        if dd >= 1.0 {
            return h;
        }
        let bed = lk.level - 2.0 - 22.0 * (1.0 - dd * dd);
        let t = sm(1.0, 0.85, dd);
        h.min(lerp(h, bed, t))
    }

    /// Ground height in metres.
    /// How much the two giant peaks shade the point (x, y, z) from a light
    /// in direction `l` (toward the light): 0 = lit, 1 = fully shaded. The
    /// same sum as the terrain shader (haze.wgsl), so the player's own light
    /// matches the shadows drawn on the land.
    pub fn giant_shadow(&self, p: [f64; 3], l: [f64; 3]) -> f64 {
        let len = (l[0] * l[0] + l[1] * l[1] + l[2] * l[2]).sqrt().max(1e-9);
        let l = [l[0] / len, l[1] / len, l[2] / len];
        let lh2 = (l[0] * l[0] + l[2] * l[2]).max(1e-6);
        let lhl = lh2.sqrt();
        let mut shade: f64 = 0.0;
        for sp in self.shadow_peaks() {
            let t_mid = ((sp.x - p[0]) * l[0] + (sp.z - p[2]) * l[2]) / lh2;
            if t_mid <= 0.0 {
                continue;
            }
            // how far the light's path passes beside the peak
            let (ax, az) = (p[0] + l[0] * t_mid - sp.x, p[2] + l[2] * t_mid - sp.z);
            if ax.hypot(az) > sp.reach() {
                continue;
            }
            let r = sp.reach() / lhl;
            let (t0, t1) = ((t_mid - r).max(3000.0), t_mid + r);
            let mut worst = f64::MIN;
            for i in 0..SHADOW_STEPS {
                let t = t0 + (t1 - t0) * (i as f64 + 0.5) / SHADOW_STEPS as f64;
                let q = [p[0] + l[0] * t, p[1] + l[1] * t, p[2] + l[2] * t];
                worst = worst.max(sp.top((q[0] - sp.x).hypot(q[2] - sp.z)) - q[1]);
            }
            let soft = 400.0 + 0.004 * t_mid;
            shade = shade.max(sm(-soft, soft, worst));
        }
        shade
    }

    /// Simple shapes of every big peak (the giants and their range), for
    /// working out the long shadows they cast. The terrain shader gets the
    /// same list.
    pub fn shadow_peaks(&self) -> Vec<ShadowPeak> {
        let mut v = vec![
            ShadowPeak { x: self.everest.0, z: self.everest.1, spire_m: self.ev_spire_m, spire_r: EV_SPIRE_R, body_m: EV_MASSIF_M, body_r: EV_MASSIF_R, body_p: EV_MASSIF_P },
            ShadowPeak { x: self.helens.0, z: self.helens.1, spire_m: self.hel_m, spire_r: HEL_R, body_m: 0.0, body_r: 1.0, body_p: 1.0 },
        ];
        v.extend(self.peaks.iter().map(|pk| ShadowPeak { x: pk.x, z: pk.z, spire_m: pk.spire_m, spire_r: pk.spire_r, body_m: pk.body_m, body_r: pk.body_r, body_p: 1.6 }));
        v
    }

    pub fn height(&self, wx: f64, wz: f64) -> f64 {
        let h = self.height_no_lakes(wx, wz);
        match self.lake_at(wx, wz) {
            Some((lk, dd)) => Self::apply_lake(h, lk, dd),
            None => h,
        }
    }

    /// Height, colour and ground type for one spot.
    pub fn sample(&self, wx: f64, wz: f64) -> Sample {
        let p = self.map_pt(wx, wz);
        let n = &self.island.noise;
        let shore = Self::shore_dist(&p);
        let mut s = Sample { shore, ..Default::default() };
        let (mut cr, mut cg, mut cb);
        if p.l > 0.0 {
            let mut h = self.land_height(&p, wx, wz);
            let (x, y) = (p.x, p.y);
            let mut wr = [0.0; 6];
            self.island.region_weights(p.deg, x, y, &mut wr);
            sharpen(&mut wr, 2);
            // the ground's colour and the forests change more gently across
            // a border: a transition zone where one region gives way to the next
            let mut ws = [0.0; 6];
            self.island.region_weights_b(p.deg, x, y, SOFT_PX, &mut ws);
            let (mut fd, mut f0, mut f1, mut f2) = (0.0, 0.0, 0.0, 0.0);
            cr = 0.0;
            cg = 0.0;
            cb = 0.0;
            let (mut best, mut bw) = (0usize, 0.0);
            for (q, g) in REGIONS.iter().enumerate() {
                let wq = ws[q];
                if wq > 0.0 {
                    cr += wq * g.col[0];
                    cg += wq * g.col[1];
                    cb += wq * g.col[2];
                    f0 += wq * g.fcol[0];
                    f1 += wq * g.fcol[1];
                    f2 += wq * g.fcol[2];
                    fd += wq * g.forest;
                }
                if wr[q] > bw {
                    bw = wr[q];
                    best = q;
                }
            }
            s.region = best as u8;
            let (mut r2, mut w2) = (best, 0.0);
            for (q, &wq) in ws.iter().enumerate() {
                if q != best && wq > w2 {
                    (r2, w2) = (q, wq);
                }
            }
            s.region2 = r2 as u8;
            s.mix2 = w2.min(0.5) as f32;
            s.patch = n.fbm(wx / 220.0 + 41.0, wz / 220.0 - 17.0, 2) as f32;
            // colour variation at map scale and at walking scale
            let patch = 1.0
                + 0.07 * n.fbm(x / 45.0 + 3.0, y / 45.0, 3)
                + 0.06 * n.fbm(wx / 2500.0 + 11.0, wz / 2500.0, 3)
                + 0.03 * n.n2(wx / 180.0, wz / 180.0 + 4.0);
            cr *= patch;
            cg *= patch;
            cb *= patch;
            macro_rules! mix {
                ($c:expr, $t:expr) => {{
                    let (c, t): ([f64; 3], f64) = ($c, $t);
                    cr += (c[0] - cr) * t;
                    cg += (c[1] - cg) * t;
                    cb += (c[2] - cb) * t;
                }};
            }
            // the North's highlands are bare grey rock (rock mines), in
            // layered bands, with lichen on the lower slopes
            mix!([128.0, 125.0, 122.0], wr[0] * sm(700.0, 1600.0, h) * 0.75);
            if wr[0] > 0.05 && h > 600.0 {
                let band = (h / 140.0 + 3.0 * n.n2(wx / 4_000.0, wz / 4_000.0 + 6.0)).sin();
                mix!(if band > 0.0 { [150.0, 146.0, 140.0] } else { [98.0, 96.0, 96.0] }, wr[0] * 0.22 * band.abs());
                mix!([120.0, 128.0, 92.0], wr[0] * 0.3 * sm(0.25, 0.5, s.patch as f64) * (1.0 - sm(2_200.0, 3_200.0, h)));
            }
            // the Northeast: dark basalt and grey ash in the lava fields,
            // thin bands of red, cream and purple-grey rock in the badlands,
            // golden sand in the dune sea
            let mut ne = [0.0; 3];
            if wr[1] > 0.05 {
                ne = self.ne_zones(&p, wx, wz);
                mix!([86.0, 76.0, 72.0], wr[1] * ne[0] * 0.72);
                mix!([128.0, 118.0, 110.0], wr[1] * ne[0] * 0.3 * sm(0.2, 0.5, s.patch as f64));
                if ne[1] > 0.02 {
                    const BANDS: [[f64; 3]; 4] = [[196.0, 112.0, 78.0], [226.0, 198.0, 158.0], [150.0, 104.0, 104.0], [212.0, 150.0, 98.0]];
                    let b = ((h / 24.0 + 1.5 * n.n2(wx / 2_000.0 + 9.0, wz / 2_000.0)).rem_euclid(4.0)) as usize;
                    mix!(BANDS[b.min(3)], wr[1] * ne[1] * 0.8);
                }
                mix!([234.0, 204.0, 146.0], wr[1] * ne[2] * 0.6);
                s.ne_zone = if ne[0] >= ne[1] && ne[0] >= ne[2] { 0 } else if ne[1] >= ne[2] { 1 } else { 2 };
            }
            // the Southwest: golden dry patches among the green, and grey
            // rock where the small outcrops break through
            mix!([196.0, 182.0, 104.0], wr[4] * 0.35 * sm(-0.1, 0.25, n.fbm(wx / 1_800.0 + 5.0, wz / 1_800.0, 2)));
            if wr[4] > 0.05 {
                let tor = wr[4] * self.sw_tor(wx, wz);
                mix!([156.0, 150.0, 136.0], tor * 0.8);
                s.tor = tor as f32;
                s.rock = s.rock.max(tor as f32);
            }
            // the Northwest: dark peat and mud
            mix!([70.0, 66.0, 48.0], wr[5] * 0.3 * sm(0.1, 0.35, s.patch as f64) * (1.0 - sm(900.0, 1_500.0, h)));
            // high ground: tan, then grey rock, then snow (by height)
            mix!([176.0, 160.0, 118.0], sm(2200.0, 3600.0, h) * 0.85);
            mix!([150.0, 146.0, 140.0], sm(3400.0, 4700.0, h));
            // on the giants and their range: darker rock higher up, snow in
            // broad fields broken by bare rock ribs, whiter toward the tops
            let mut snow = sm(4900.0, 5700.0, h + 300.0 * n.n2(wx / 3000.0, wz / 3000.0));
            if h > 6_000.0 {
                mix!([112.0, 108.0, 108.0], 0.55 * sm(8_000.0, 24_000.0, h));
                let fields = sm(-0.2, 0.15, n.fbm(wx / 22_000.0 + 31.0, wz / 22_000.0, 3) + (h - 6_000.0) / 45_000.0);
                let ribs = sm(0.6, 0.8, n.ridged(wx / 6_000.0 + 17.0, wz / 6_000.0, 3)) * (1.0 - sm(40_000.0, 90_000.0, h));
                snow *= fields * (1.0 - 0.85 * ribs);
            }
            // St. Helens: grey ash and black lava where snow would be, with
            // only a little dirty snow near the top
            let ash = self.ash_at(wx, wz);
            snow *= 1.0 - ash * 0.92 * (1.0 - sm(45_000.0, 58_000.0, h));
            mix!([236.0, 241.0, 250.0], snow);
            if ash > 0.0 {
                mix!([112.0, 106.0, 104.0], ash * 0.85);
                mix!([50.0, 46.0, 48.0], ash * 0.62 * sm(0.2, 0.45, n.fbm(wx / 6_000.0 + 7.0, wz / 6_000.0, 3)));
                mix!([156.0, 148.0, 142.0], ash * 0.25 * sm(0.3, 0.6, s.patch as f64));
                s.ash = ash as f32;
                s.rock = s.rock.max((ash * 0.55) as f32);
            }
            // St. Helens' crater
            let d2 = (x - HX).hypot(y - HY);
            mix!([58.0, 46.0, 42.0], 0.75 * (-(d2 / 11.0).powi(2)).exp());
            // white cliffs along the east coast, layered
            let cw = cliff_w(p.deg) * sm(230.0, 300.0, p.r) * (1.0 - sm(400.0, 2500.0, shore));
            if cw > 0.0 {
                let layer = (h / 45.0 + n.n2(wx / 2_000.0, wz / 2_000.0)).sin();
                let c = if layer > 0.6 { [196.0, 190.0, 176.0] } else { [230.0, 226.0, 214.0] };
                mix!(c, cw * 0.85);
                s.rock = s.rock.max((cw * sm(30.0, 90.0, h)) as f32);
            }
            // headland cliffs, in each region's rock, layered
            let hc = self.headland_cliff(&p, wr[5]) * (1.0 - sm(300.0, 1_500.0, shore));
            if hc > 0.0 {
                const ROCK: [[f64; 3]; 6] = [
                    [150.0, 146.0, 140.0],
                    [196.0, 128.0, 92.0],
                    [228.0, 224.0, 212.0],
                    [116.0, 108.0, 96.0],
                    [206.0, 176.0, 128.0],
                    [120.0, 116.0, 100.0],
                ];
                let mut rc = [0.0; 3];
                for (k, w) in ws.iter().enumerate() {
                    for c in 0..3 {
                        rc[c] += w * ROCK[k][c];
                    }
                }
                let layer = (h / 30.0 + n.n2(wx / 1_500.0, wz / 1_500.0 + 2.0)).sin();
                let k = if layer > 0.5 { 0.82 } else { 1.0 };
                mix!([rc[0] * k, rc[1] * k, rc[2] * k], hc * sm(6.0, 30.0, h) * 0.9);
                s.rock = s.rock.max((hc * sm(20.0, 60.0, h)) as f32);
            }
            // ground detail: sand, rock (grass where neither)
            s.sand = s.sand.max((wr[1] * ne[2]) as f32);
            s.rock = s.rock.max((wr[0] * sm(700.0, 1_600.0, h) * 0.8 + wr[1] * (0.5 * ne[0] + 0.7 * ne[1])).min(1.0) as f32);
            s.rock = s.rock.max((sm(3_400.0, 4_700.0, h) * (1.0 - snow)) as f32);
            // shores: beaches of each region's sand or stones, darker where wet
            let bay = 1.0 + 1.3 * sm(-0.2, -0.7, headland(p.deg));
            let beach = sm((320.0 + 200.0 * n.n2(wx / 1_500.0, wz / 1_500.0 + 3.0)) * bay, 40.0, shore) * sm(14.0, 4.0, h) * (1.0 - cw);
            if beach > 0.0 {
                const SHORE: [[f64; 3]; 6] = [
                    [150.0, 146.0, 138.0],
                    [74.0, 68.0, 66.0],
                    [224.0, 206.0, 150.0],
                    [120.0, 112.0, 96.0],
                    [232.0, 218.0, 172.0],
                    [108.0, 102.0, 76.0],
                ];
                let mut bc = [0.0; 3];
                for (k, w) in wr.iter().enumerate() {
                    for c in 0..3 {
                        bc[c] += w * SHORE[k][c];
                    }
                }
                mix!(bc, beach);
                mix!([bc[0] * 0.68, bc[1] * 0.68, bc[2] * 0.7], beach * sm(1.6, 0.4, h));
                s.sand = s.sand.max((beach * (wr[1] + wr[2] + wr[4])) as f32);
                s.rock = s.rock.max((beach * (wr[0] + wr[3]) * 0.7) as f32);
            }
            // the Great Canyon: walls of coloured rock in bands, dark old
            // rock in the inner gorge
            let cut = if self.features { self.canyon_cut(wx, wz) } else { 0.0 };
            if cut > 0.0 {
                s.canyon = true;
                const STRATA: [[f64; 3]; 5] = [
                    [184.0, 104.0, 70.0],
                    [214.0, 190.0, 150.0],
                    [166.0, 92.0, 64.0],
                    [198.0, 140.0, 96.0],
                    [150.0, 120.0, 104.0],
                ];
                let band = ((h / 1_150.0) + 0.6 * n.n2(wx / 20_000.0, wz / 20_000.0 + 2.0)).rem_euclid(5.0) as usize;
                let c = if h < -32_000.0 { [86.0, 78.0, 84.0] } else { STRATA[band.min(4)] };
                let t = sm(0.0, 300.0, cut);
                mix!(c, t);
                s.rock = s.rock.max(t as f32);
            }
            // rivers: gravel banks at the water's edge
            if self.features {
                if let Some(lv) = self.river_water(&p, wx, wz) {
                    mix!([150.0, 140.0, 112.0], 0.6 * sm(lv + 3.0, lv + 0.5, h));
                    if h < lv {
                        s.water = Some(lv);
                        s.river = true;
                    }
                }
            }
            // forest: the map's forests, broken up into woods and clearings
            // the Southeast: its fields lie in the open valley, its woods
            // thicken toward the coast
            let coastal = 1.0 - sm(30_000.0, 90_000.0, shore);
            let valley = if ws[2] > 0.02 { self.se_valley(&p, wx, wz) } else { 0.0 };
            let fd = (fd + ws[2] * (0.5 * coastal - 0.35 * valley)).clamp(0.0, 1.0);
            let fine = n.fbm(wx / 3200.0 - 8.0, wz / 3200.0 + 2.0, 3);
            // (in a transition zone the woods thin out gradually)
            let tw = 0.07 + 0.5 * s.mix2 as f64;
            let fm_map = sm(1.0 - fd - tw, 1.0 - fd + tw, n.fbm(x / 60.0, y / 60.0, 3) * 1.4 + 0.5);
            // the South's forest opens into clearings here and there
            let clearing = ws[3] * sm(0.28, 0.4, n.fbm(wx / 2_600.0 + 23.0, wz / 2_600.0 - 4.0, 3));
            let fm = (fm_map * sm(-0.35, 0.05, fine + fd * 0.6 - 0.3))
                * (1.0 - sm(2600.0, 3400.0, h))
                * sm(60.0, 400.0, shore)
                * (1.0 - sm(0.0, 300.0, cut))
                * (1.0 - 0.92 * clearing)
                * (1.0 - ash);
            s.forest = fm as f32;
            s.clearing = clearing as f32;
            mix!([128.0, 148.0, 74.0], clearing * 0.55);
            // Southeast farmland: real-size fields
            let fw = wr[2] * (1.0 - fm) * (1.0 - sm(1200.0, 1800.0, h)) * sm(300.0, 1500.0, shore)
                * sm(-0.25, -0.05, n.fbm(x / 110.0 + 9.0, y / 110.0, 2) - 0.4 * valley)
                * (0.15 + 0.85 * valley)
                * (1.0 - coastal)
                * (1.0 - ash)
                * (1.0 - sm(0.0, 300.0, cut));
            if fw > 0.01 {
                let u = wx * 0.88 + wz * 0.47;
                let v = -wx * 0.47 + wz * 0.88;
                let (cu, cv) = ((u / 420.0).floor(), (v / 290.0).floor());
                let hv = n.perm((n.perm((cu as i64 & 255) as usize) as usize + (cv as i64 & 255) as usize) & 511) as f64 / 255.0;
                let (fu, fv) = (u / 420.0 - cu, v / 290.0 - cv);
                let fk = sm(0.12, 0.35, fw);
                mix!(FIELD_COLS[((hv * 6.0).floor() as usize) % 6], fk * 0.95);
                if fu < 0.025 || fv < 0.035 {
                    mix!([72.0, 90.0, 48.0], fk * 0.8);
                    s.hedge = fk > 0.5;
                }
                s.field = fk > 0.5;
            }
            if fm > 0.0 {
                mix!([f0, f1, f2], fm * 0.85);
                // the South's forest floor: patches of fallen leaves
                mix!([78.0, 62.0, 40.0], wr[3] * fm * 0.3 * sm(0.0, 0.35, s.patch as f64));
            }
            // beaches
            let sand = (1.0 - sm(25.0, 220.0, shore)) * (1.0 - sm(3.0, 9.0, h)) * (1.0 - cw);
            mix!([228.0, 216.0, 170.0], sand * 0.8);
            // Northwest marsh: map-scale damp ground and walking-scale pools
            let pw = wr[5] * (1.0 - sm(900.0, 1500.0, h)) * sm(200.0, 2000.0, shore);
            if pw > 0.02 {
                mix!([92.0, 118.0, 96.0], pw * 0.22);
                let pn = n.fbm(wx / 650.0 + 70.0, wz / 650.0, 3);
                let pool = sm(0.22, 0.27, pn) * pw;
                let edge = (sm(0.16, 0.22, pn) - sm(0.22, 0.27, pn)) * pw;
                mix!([70.0, 92.0, 74.0], edge * 0.6);
                mix!([92.0, 128.0, 132.0], pool * 0.92);
                s.wet = s.wet.max(pool as f32);
            }
            // lakes
            if let Some((lk, dd)) = self.lake_at(wx, wz) {
                h = Self::apply_lake(h, lk, dd);
                if dd < 1.05 {
                    s.water = Some(lk.level);
                }
                let t = 1.0 - sm(0.9, 1.08, dd);
                mix!([170.0, 168.0, 130.0], t);
                s.wet = s.wet.max(t as f32);
            }
            // the Needles' islet: low rock and grass, no forest; its spires bare rock
            if let Some(nd) = self.needles.first() {
                let d = (wx - nd.x).hypot(wz - nd.z);
                if d < 30_000.0 {
                    let w = sm(30_000.0, 18_000.0, d);
                    s.forest *= (1.0 - w) as f32;
                    s.clearing = s.clearing.max(w as f32);
                    mix!([150.0, 156.0, 112.0], w * 0.5);
                }
            }
            if let Some(nh) = needle_height(&self.needles, wx, wz) {
                if nh >= h - 1.0 && nh > 20.0 {
                    let layer = (h / 45.0).sin();
                    mix!(if layer > 0.6 { [196.0, 190.0, 176.0] } else { [222.0, 218.0, 206.0] }, 0.95);
                    s.rock = 1.0;
                    s.forest = 0.0;
                }
            }
            // oases: water, and green around it
            for oa in &self.oases {
                let g = oa.green(wx, wz);
                if g > 0.0 {
                    mix!([104.0, 140.0, 62.0], g * 0.85);
                    mix!([176.0, 168.0, 124.0], sm(oa.r * 1.25, oa.r * 1.02, (wx - oa.x).hypot(wz - oa.z)));
                    s.oasis = s.oasis.max(g as f32);
                    s.sand *= 1.0 - g as f32;
                    if let Some(lv) = oa.water(wx, wz) {
                        s.water = Some(lv);
                    }
                }
            }
            // sinkhole pools at the bottom of their steep walls, with
            // vegetation concentrated around the rim
            for oa in &self.sinkhole_oases {
                let g = oa.green(n, wx, wz);
                if g > 0.0 {
                    mix!([104.0, 140.0, 62.0], g * 0.9);
                    s.oasis = s.oasis.max(g as f32);
                    s.sand *= 1.0 - g as f32;
                    s.wet = s.wet.max(g as f32 * 0.35);
                }
                if let Some(lv) = oa.water(n, wx, wz) {
                    if h < lv {
                        s.water = Some(lv);
                        s.wet = 1.0;
                    }
                }
            }
            // the seasonal lake and the flower meadow round it
            if let Some(b) = &self.seasonal_basin {
                let bl = b.bloom(n, wx, wz);
                if bl > 0.0 {
                    mix!([92.0, 148.0, 64.0], bl * 0.6);
                    s.bloom = s.bloom.max(bl as f32);
                    s.forest *= 1.0 - bl as f32;
                    s.wet = s.wet.max(bl as f32 * 0.3);
                }
                if let Some(lv) = b.water(n, wx, wz) {
                    if h < lv {
                        s.water = Some(lv);
                        s.wet = 1.0;
                    }
                }
            }
            // Plateau Fall's pools and the run to the lip
            if let Some(pf) = &self.plateau_fall {
                if let Some(lv) = pf.water(wx, wz) {
                    if h < lv {
                        s.water = Some(lv);
                        s.wet = 1.0;
                    }
                }
            }
            if let Some(arch) = &self.natural_arch {
                let rock = arch.rocky(n, wx, wz);
                if rock > 0.0 {
                    mix!([136.0, 113.0, 82.0], rock * 0.85);
                    s.rock = s.rock.max(rock as f32);
                    s.forest *= 1.0 - rock as f32;
                }
            }
            // the Terrace Lakes: rocky step edges, the lakes and their streams
            if let Some(tr) = &self.terraces {
                let rk = tr.rocky(wx, wz);
                if rk > 0.0 {
                    mix!([132.0, 128.0, 116.0], rk * 0.85);
                    s.rock = s.rock.max(rk as f32);
                }
                if let Some(lv) = tr.water(wx, wz) {
                    if h < lv {
                        s.water = Some(lv);
                        mix!([150.0, 150.0, 120.0], 0.5);
                    }
                }
            }
            // Northeast lava
            let crust = self.lava.crust_at(x, y);
            let core = self.lava.core_at(x, y);
            if crust > 0.0 {
                let edge = sm(0.0, 0.25, crust + 0.08 * n.n2(wx / 900.0, wz / 900.0));
                mix!([52.0, 40.0, 34.0], edge * 0.92);
            }
            if core > 0.0 {
                let c = sm(0.05, 0.45, core + 0.1 * n.n2(wx / 400.0 + 3.0, wz / 400.0));
                mix!([200.0, 90.0, 30.0], c);
                s.glow = c as f32;
            }
            if h < 0.6 && s.water.is_none() && !s.canyon {
                s.water = Some(0.0);
            }
            s.h = h;
        } else if let Some(sp) = self.isle_spot(wx, wz, Self::sea_floor(shore)) {
            [cr, cg, cb] = self.isle_sample(&sp, wx, wz, &mut s);
        } else {
            s.h = Self::sea_floor(shore);
            let stack = self.sea_stack(&p, wx, wz, shore).filter(|&top| top > s.h);
            if let Some(top) = stack.filter(|&top| top > 0.5) {
                // a sea stack: the cliffs' white rock, in layers
                s.h = top;
                let layer = (top / 45.0).sin();
                let c = if layer > 0.6 { [196.0, 190.0, 176.0] } else { [230.0, 226.0, 214.0] };
                (cr, cg, cb) = (c[0], c[1], c[2]);
                s.rock = 1.0;
            } else {
                if let Some(top) = stack {
                    s.h = top;
                }
                let t = sm(0.0, 3000.0, -shore);
                cr = lerp(214.0, 120.0, t);
                cg = lerp(204.0, 130.0, t);
                cb = lerp(160.0, 120.0, t);
                s.water = Some(0.0);
            }
        }
        s.col = [(cr / 255.0).clamp(0.0, 1.0) as f32, (cg / 255.0).clamp(0.0, 1.0) as f32, (cb / 255.0).clamp(0.0, 1.0) as f32];
        s
    }

    /// Region weights that change gently across the borders (sums to 1).
    pub fn region_mix_soft(&self, wx: f64, wz: f64) -> [f64; 6] {
        let p = self.map_pt(wx, wz);
        let mut ws = [0.0; 6];
        self.island.region_weights_b(p.deg, p.x, p.y, SOFT_PX, &mut ws);
        ws
    }

    /// How much each region (index into `REGIONS`) owns a spot; sums to 1.
    pub fn region_mix(&self, wx: f64, wz: f64) -> [f64; 6] {
        let p = self.map_pt(wx, wz);
        let mut wr = [0.0; 6];
        self.island.region_weights(p.deg, p.x, p.y, &mut wr);
        sharpen(&mut wr, 2);
        wr
    }

    /// Region name and description for a spot, as shown on the banner.
    pub fn place_name(&self, wx: f64, wz: f64) -> (&'static str, &'static str) {
        let (mx, my) = to_map(wx, wz);
        if let Some(i) = self.isles.near(wx, wz) {
            if self.island.land_at(mx, my) <= 0.0 && (wx - i.x).hypot(wz - i.z) < i.r * 1.6 {
                return (i.name, i.desc);
            }
        }
        if self.island.land_at(mx, my) <= 0.0 && wx.hypot(wz) > 100_000.0 {
            return ("Rim Sea", "The bowl of water around the island");
        }
        let h = self.height(wx, wz);
        if (mx - EX).hypot(my - EY) < 40.0 && h > 40_000.0 {
            return ("Mount Everest", "The highest peak on the shard");
        }
        if (mx - HX).hypot(my - HY) < 30.0 && h > 15_000.0 {
            return ("Mount St. Helens", "The volcano beside Everest");
        }
        if let Some(dh) = self.bridge.deck_at(wx, wz) {
            if dh > h - 50.0 {
                return ("The Bridge City", "A city stretched across the canyon");
            }
        }
        if (wx - self.outpost.x).hypot(wz - self.outpost.z) < 450.0 {
            return ("Ruined Outpost", "An old fort on the road to the bridge");
        }
        if let Some(tr) = &self.terraces {
            if tr.lakes.iter().any(|lk| (wx - lk.x).hypot(wz - lk.z) < lk.step + 2_500.0) {
                return ("The Terrace Lakes", "Lakes stepping down in waterfalls");
            }
        }
        if self.needles.first().is_some_and(|nd| (wx - nd.x).hypot(wz - nd.z) < 12_000.0) {
            return ("The Needles", "Rock spires off the South coast");
        }
        if self.seasonal_basin.as_ref().is_some_and(|b| (wx - b.x).hypot(wz - b.z) < b.r * 1.3) {
            return ("The Flower Basin", "A seasonal lake in a meadow of wild flowers");
        }
        if self.standing_stones.as_ref().is_some_and(|st| (wx - st.x).hypot(wz - st.z) < 400.0) {
            return ("The Standing Stones", "An old ring of stones below the Three Sisters");
        }
        if self.plateau_fall.as_ref().is_some_and(|pf| (wx - pf.fall.lip.0).hypot(wz - pf.fall.lip.1) < 600.0) {
            return ("Plateau Fall", "A waterfall off the grassland scarp");
        }
        if self.natural_arch.as_ref().is_some_and(|a| (wx - a.x).hypot(wz - a.z) < a.span * 0.6 + a.pillar_r * 2.0) {
            return ("The Windcut Arch", "A natural stone arch above the badlands");
        }
        if self.sinkhole_oases.iter().any(|oa| (wx - oa.x).hypot(wz - oa.z) < oa.r * 2.5) {
            return ("The Sunken Oases", "Deep pools in the Northeast badlands");
        }
        if self.oases.iter().any(|oa| (wx - oa.x).hypot(wz - oa.z) < oa.r * 3.5) {
            return ("Oasis", "Water in the dune sea");
        }
        if self.canyon_cut(wx, wz) > 3_000.0 {
            return ("The Great Canyon", "Between the Northeast and the Southeast");
        }
        let deg = (my - CY).atan2(mx - CX) / D2R;
        let g = &REGIONS[self.island.region_at(deg, mx, my)];
        (g.name, g.desc)
    }
}

impl Default for Terrain {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn southwest_rock_domes_are_placed_on_southwest_land() {
        let t = Terrain::new();
        assert_eq!(t.rock_domes.len(), 15);
        for dome in &t.rock_domes {
            let p = t.map_pt(dome.x, dome.z);
            let mut weights = [0.0; 6];
            t.island.region_weights(p.deg, p.x, p.y, &mut weights);
            assert!(t.island.land_at(p.x, p.y) > 0.0);
            assert!(weights[4] > 0.7);
            let h = t.height(dome.x, dome.z);
            let ring = t.height(dome.x + dome.r * 2.2, dome.z);
            assert!(h > ring + 100.0, "dome at {},{} rises from {ring} to {h}", dome.x, dome.z);
        }
    }

    #[test]
    fn southwest_creek_and_plateau_fall_are_placed_on_land() {
        let t = Terrain::new();
        assert_eq!(t.dry_creeks.len(), 1);
        let creek = &t.dry_creeks[0];
        assert!((15.0..=40.0).contains(&creek.width));
        assert!((2.0..=8.0).contains(&creek.depth));
        for &(x, z) in &creek.points {
            let p = t.map_pt(x, z);
            let mut weights = [0.0; 6];
            t.island.region_weights(p.deg, p.x, p.y, &mut weights);
            assert!(t.island.land_at(p.x, p.y) > 0.0, "creek point at {x},{z} is not on land");
            assert!(weights[4] > 0.7, "creek point at {x},{z} is not in the Southwest");
        }

        let edge = t.plateau_edge.as_ref().unwrap();
        let mid = ((edge.start.0 + edge.end.0) * 0.5, (edge.start.1 + edge.end.1) * 0.5);
        let high = (mid.0 - edge.downhill.0 * 500.0, mid.1 - edge.downhill.1 * 500.0);
        let low = (mid.0 + edge.downhill.0 * 500.0, mid.1 + edge.downhill.1 * 500.0);
        let p = t.map_pt(mid.0, mid.1);
        let mut weights = [0.0; 6];
        t.island.region_weights(p.deg, p.x, p.y, &mut weights);
        assert!(t.island.land_at(p.x, p.y) > 0.0 && weights[4] > 0.7);
        assert!(t.height(high.0, high.1) > t.height(low.0, low.1) + 80.0);
        // the bench below stays dry land, above the sea
        assert!(t.height(low.0, low.1) > 20.0 && t.sample(low.0, low.1).water.is_none(), "{}", t.height(low.0, low.1));
    }

    #[test]
    fn northeast_sinkholes_and_arch_are_landmarks_on_land() {
        let t = Terrain::new();
        assert_eq!(t.sinkhole_oases.len(), 2);
        for (k, oasis) in t.sinkhole_oases.iter().enumerate() {
            let p = t.map_pt(oasis.x, oasis.z);
            let mut weights = [0.0; 6];
            t.island.region_weights(p.deg, p.x, p.y, &mut weights);
            assert!(t.island.land_at(p.x, p.y) > 0.0 && weights[1] > 0.7);
            let zones = t.ne_zones_at(oasis.x, oasis.z);
            assert!(zones[if k == 0 { 2 } else { 1 }] > 0.5);
            assert!((150.0..=250.0).contains(&oasis.depth));
            let sample = t.sample(oasis.x, oasis.z);
            assert_eq!(sample.water, Some(oasis.level()));
            assert!(sample.h < oasis.level() - 10.0);
            assert!(oasis.green(&t.island.noise, oasis.x + oasis.r * 1.5, oasis.z) > 0.8);
        }

        let arch = t.natural_arch.as_ref().unwrap();
        let p = t.map_pt(arch.x, arch.z);
        let mut weights = [0.0; 6];
        t.island.region_weights(p.deg, p.x, p.y, &mut weights);
        assert!(t.island.land_at(p.x, p.y) > 0.0 && weights[1] > 0.7);
        let left = (arch.x - arch.axis.0 * arch.span * 0.5, arch.z - arch.axis.1 * arch.span * 0.5);
        let right = (arch.x + arch.axis.0 * arch.span * 0.5, arch.z + arch.axis.1 * arch.span * 0.5);
        assert!(t.height(left.0, left.1) > arch.base + arch.spring() - 100.0);
        assert!(t.height(right.0, right.1) > arch.base + arch.spring() - 100.0);
    }

    #[test]
    fn island_area_matches_australia() {
        let isl = Island::new();
        let mut land = 0usize;
        for y in 0..MH {
            for x in 0..MW {
                if isl.land_at(x as f64 + 0.5, y as f64 + 0.5) > 0.0 {
                    land += 1;
                }
            }
        }
        let km2 = land as f64 * (METRES_PER_PX / 1000.0).powi(2);
        assert!((km2 / AUSTRALIA_KM2 - 1.0).abs() < 0.01, "island area {km2} km²");
    }

    #[test]
    fn everest_shades_the_land_behind_it() {
        let t = Terrain::new();
        let (ex, ez) = t.everest;
        // low evening sun in the west: east of Everest is in its shadow,
        // far west of it (beyond its range) is lit, and the summit is always lit
        let sun = [-1.0, 0.15, 0.0];
        let east = [ex + 300_000.0, t.height(ex + 300_000.0, ez) + 2.0, ez];
        let west = [ex - 900_000.0, t.height(ex - 900_000.0, ez) + 2.0, ez];
        let top = [ex, EVEREST_M + 10.0, ez];
        assert!(t.giant_shadow(east, sun) > 0.9);
        assert!(t.giant_shadow(west, sun) < 0.1);
        assert!(t.giant_shadow(top, sun) < 0.1);
        // high noon: no long shadows
        assert!(t.giant_shadow(east, [0.0, 1.0, 0.1]) < 0.1);
    }

    #[test]
    fn peaks_have_their_heights() {
        let t = Terrain::new();
        let (ex, ez) = to_world(EX, EY);
        let ev = t.height(ex, ez);
        assert!((ev - EVEREST_M).abs() < 15.0, "Everest {ev}");
        // Everest is the highest point anywhere (its range included)
        let mut top: f64 = 0.0;
        for j in -90..=90 {
            for i in -90..=90 {
                top = top.max(t.height(ex + i as f64 * 8000.0, ez + j as f64 * 8000.0));
            }
        }
        assert!(top <= EVEREST_M + 1.0, "higher than Everest: {top}");
        // nothing on the island is higher than Everest; St. Helens' rim is its real height
        let (hx, hz) = to_world(HX, HY);
        // St. Helens: highest point of the volcano (within 20 map px of its centre)
        let mut hel: f64 = 0.0;
        for j in -40..=40 {
            for i in -40..=40 {
                let (di, dj) = (i as f64 * 0.5, j as f64 * 0.5);
                if di.hypot(dj) <= 20.0 {
                    hel = hel.max(t.height(hx + di * METRES_PER_PX, hz + dj * METRES_PER_PX));
                }
            }
        }
        assert!((hel - ST_HELENS_M).abs() < 300.0, "St. Helens {hel}");
    }

    #[test]
    fn range_peaks_just_under_the_giants() {
        let t = Terrain::new();
        for (k, pk) in t.peaks.iter().enumerate() {
            // the highest point near each range peak
            let mut top: f64 = 0.0;
            for j in -6..=6 {
                for i in -6..=6 {
                    top = top.max(t.height(pk.x + i as f64 * 2_000.0, pk.z + j as f64 * 2_000.0));
                }
            }
            if k < 6 {
                assert!((150_000.0..=EVEREST_M - 15_000.0).contains(&top), "Everest's range peak {k}: {top}");
            } else {
                assert!((40_000.0..ST_HELENS_M - 5_000.0).contains(&top), "St. Helens' range peak {k}: {top}");
            }
        }
    }

    #[test]
    fn sea_out_to_the_cloudwall() {
        let t = Terrain::new();
        assert!(t.height(CLOUD_R * 0.5, 0.0) < -1000.0);
        assert!(CLOUD_R - 1_554_000.0 > 2.95 * ISLAND_WIDTH);
    }
}
