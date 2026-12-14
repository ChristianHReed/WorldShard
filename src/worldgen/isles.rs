//! The islands out in the Rim Sea (first pass, 2026-12-13): five islands of their own kinds, 200–300 km off the
//! coast at a quarter size, one off each side of the main island but the Southwest.
//!
//! - Frostholm (off the North): cold and windswept, bare rock, snowfields and moss, cliffs with sea stacks.
//! - Ember Isle (off the Northeast): a young volcano, a cone with glowing lava in its crater, black sand beaches.
//! - Hammerfall (off the Southeast): a ring of cliffs round a flooded crater lagoon, from when Thor's hammer broke
//!   the Earth; cracked slabs of rock.
//! - Sunreef (off the South): low and warm, white sand round a lagoon, opening to the sea on one side.
//! - Mistwood (off the Northwest): always raining, steep and deeply cut, with inlets and thick wet forest.
//!
//! Their ground is Terrain Diffusion's detailed stage (one height every 90 m at a quarter size: `data/islands/`,
//! made by `tools/islands/prepare.py` from the patches picked on the `islands-gen` branch), cut to each island's own
//! outline and scaled to its own height. Frostholm, Hammerfall and Mistwood were made about two and a half times
//! taller on 2026-12-13, after the quarter size left them low from the sea (Frostholm about 1.5 km in the game,
//! Mistwood 1.4 km, Hammerfall's cliffs up to 600 m). Their landmarks (Ember Isle's cone, the two lagoons, Frostholm's stacks) are
//! the game's own, on top.
//!
//! Everything here is in the generator's full-size metres, like the rest of `worldgen` (the game's world is a quarter
//! of that: `world::S`). The relief files' pixels are 90 m in the game, so 360 m here.

use super::noise::{lerp, sm, Noise, Rng};
use std::f64::consts::TAU;

/// A relief pixel, in full-size metres (90 m at a quarter size).
const RELIEF_M: f64 = 360.0;
/// How far out to sea the island's slope reaches before it is lost in the sea floor (full-size metres).
pub const SHELF: f64 = 60_000.0;

/// What sort of island it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Frost,
    Ember,
    Crater,
    Atoll,
    Mist,
}

/// An island's relief from Terrain Diffusion: 0..1, a square of `n` pixels centred on the island.
pub struct Relief {
    n: usize,
    data: Vec<u16>,
}

impl Relief {
    /// Reads a relief file ("WSIS", side, metres a pixel, then u16 rows).
    pub fn parse(b: &[u8]) -> Option<Relief> {
        if b.len() < 12 || &b[0..4] != b"WSIS" {
            return None;
        }
        let n = u32::from_le_bytes(b[4..8].try_into().ok()?) as usize;
        if b.len() != 12 + n * n * 2 {
            return None;
        }
        let data = b[12..].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        Some(Relief { n, data })
    }

    /// The relief at (lx, lz) metres from the island's middle (bilinear; 0 off the square).
    pub fn at(&self, lx: f64, lz: f64) -> f64 {
        let half = self.n as f64 * 0.5;
        let fx = lx / RELIEF_M + half - 0.5;
        let fz = lz / RELIEF_M + half - 0.5;
        if fx < 0.0 || fz < 0.0 || fx >= (self.n - 1) as f64 || fz >= (self.n - 1) as f64 {
            return 0.0;
        }
        let (i, j) = (fx as usize, fz as usize);
        let (u, v) = (fx - i as f64, fz - j as f64);
        let g = |i: usize, j: usize| self.data[j * self.n + i] as f64 / 65535.0;
        lerp(lerp(g(i, j), g(i + 1, j), u), lerp(g(i, j + 1), g(i + 1, j + 1), u), v)
    }
}

/// One island.
pub struct Isle {
    pub name: &'static str,
    pub desc: &'static str,
    pub kind: Kind,
    /// Its middle and size (full-size metres): the outline's mean radius.
    pub x: f64,
    pub z: f64,
    pub r: f64,
    /// The region whose plants grow on it (the region it lies off; index into `REGIONS`).
    pub region: u8,
    /// How high its relief reaches above its coast (full-size metres; Ember Isle's cone stands higher).
    pub top: f64,
    /// For a ring island (Hammerfall, Sunreef): the lagoon's radius as a share of `r`, its depth, and the bearing
    /// of the gap to the sea (radians, 0 east, pi/2 south).
    pub lagoon: Option<(f64, f64, f64)>,
    /// The outline: wobbles (amplitude, phase) for 2 to 6 lobes, a long axis (stretch, bearing), and inlets
    /// (bearing, how far in as a share of the radius, how much they wind, in radians).
    waves: [(f64, f64); 5],
    stretch: (f64, f64),
    inlets: Vec<(f64, f64, f64)>,
    /// Sea stacks off its cliffs (x, z full-size metres from its middle, radius, height).
    pub stacks: Vec<(f64, f64, f64, f64)>,
    relief: Option<Relief>,
}

/// What an island makes of a spot: the ground, and how far inside the coast it is.
pub struct IsleSpot<'a> {
    pub isle: &'a Isle,
    pub h: f64,
    /// Metres inside the coast (negative out at sea), roughly.
    pub inside: f64,
    /// In the lagoon (or its gap to the sea).
    pub lagoon: bool,
    /// The relief there (0..1), how steep the ground is (0..1), and for Ember Isle how near the crater (0..1).
    pub rel: f64,
    pub steep: f64,
    pub crater: f64,
}

impl Isle {
    #[allow(clippy::too_many_arguments)]
    fn new(name: &'static str, desc: &'static str, kind: Kind, at: (f64, f64), r: f64, region: u8, top: f64, seed: u64, relief: &[u8]) -> Isle {
        let mut rng = Rng::new(seed);
        let mut waves = [(0.0, 0.0); 5];
        for (k, w) in waves.iter_mut().enumerate() {
            *w = ((0.02 + rng.next() * 0.07) / ((k + 2) as f64 / 2.0), rng.next() * TAU);
        }
        let (stretch, inlets, lagoon) = match kind {
            // long east to west, with fjords
            Kind::Frost => ((1.7, 0.0), (0..4).map(|_| (rng.next() * TAU, 0.45 + rng.next() * 0.2, 0.08)).collect(), None),
            // three lobes cut by steep inlets
            Kind::Mist => ((1.15, rng.next() * TAU), (0..5).map(|_| (rng.next() * TAU, 0.5 + rng.next() * 0.2, 0.08)).collect(), None),
            // a ring round a lagoon, open to the south-east
            Kind::Crater => ((1.0, 0.0), Vec::new(), Some((0.5, 160.0, 0.6))),
            // a low ring of sand round a shallow lagoon, open to the south-west
            Kind::Atoll => ((1.1, 0.4), Vec::new(), Some((0.6, 24.0, 2.2))),
            Kind::Ember => ((1.0, 0.0), Vec::new(), None),
        };
        let mut isle = Isle { name, desc, kind, x: at.0, z: at.1, r, region, top, lagoon, waves, stretch, inlets, stacks: Vec::new(), relief: Relief::parse(relief) };
        if kind == Kind::Frost {
            // sea stacks off the cliffs, a few hundred metres (a quarter of that in the game) out
            for k in 0..9 {
                let a = rng.next() * TAU;
                let out = isle.outline(a) + 600.0 + rng.next() * 1_600.0;
                isle.stacks.push((a.cos() * out, a.sin() * out, 120.0 + rng.next() * 160.0, 160.0 + rng.next() * 200.0 + 40.0 * (k % 3) as f64));
            }
        }
        isle
    }

    /// The outline's radius (full-size metres) at bearing `a`.
    pub fn outline(&self, a: f64) -> f64 {
        let mut f = 1.0;
        for (k, &(amp, ph)) in self.waves.iter().enumerate() {
            f += amp * ((k + 2) as f64 * a + ph).cos();
        }
        let (s, ax) = self.stretch;
        let (c, sn) = ((a - ax).cos(), (a - ax).sin());
        f *= 1.0 / ((c / s.sqrt()).powi(2) + (sn * s.sqrt()).powi(2)).sqrt();
        if self.kind == Kind::Mist {
            f *= 1.0 + 0.16 * (3.0 * a + 1.0).cos();
        }
        self.r * f
    }

    /// How far (metres) a spot is outside the island's inlets: negative inside one. An inlet winds in from the coast,
    /// narrowing as it goes.
    fn inlet_gap(&self, lx: f64, lz: f64) -> f64 {
        let mut best = f64::MAX;
        for &(b, depth, w) in &self.inlets {
            let mut prev: Option<(f64, f64, f64)> = None;
            for k in 0..=24 {
                let t = k as f64 / 24.0;
                let rho = self.r * lerp(1.25, 1.0 - depth, t);
                let a = b + w * 1.6 * (t * 5.0 + b * 3.0).sin() * t;
                let (px, pz) = (a.cos() * rho, a.sin() * rho);
                let width = self.r * lerp(0.06, 0.012, t);
                if let Some((qx, qz, qw)) = prev {
                    // distance to this stretch of the inlet's middle line, less its width there
                    let (dx, dz) = (px - qx, pz - qz);
                    let u = (((lx - qx) * dx + (lz - qz) * dz) / (dx * dx + dz * dz)).clamp(0.0, 1.0);
                    let d = (lx - qx - dx * u).hypot(lz - qz - dz * u) - lerp(qw, width, u);
                    best = best.min(d);
                }
                prev = Some((px, pz, width));
            }
        }
        best
    }

    /// How far out its ground reaches (its middle to the end of its shelf).
    pub fn reach(&self) -> f64 {
        self.r * 1.9 + SHELF
    }

    /// The ground at (wx, wz), if the island (or its slope under the sea) is there; `floor` is the open sea floor.
    pub fn spot(&self, n: &Noise, wx: f64, wz: f64, floor: f64) -> Option<IsleSpot<'_>> {
        let (lx, lz) = (wx - self.x, wz - self.z);
        let rho = lx.hypot(lz);
        if rho > self.reach() {
            return None;
        }
        let a = lz.atan2(lx);
        // a ragged coast: the outline wobbles at a few kilometres and a few hundred metres
        let wob = self.r * (0.05 * n.fbm(wx / 9_000.0 + 7.0, wz / 9_000.0, 3) + 0.015 * n.n2(wx / 1_400.0, wz / 1_400.0 - 5.0));
        let inside = (self.outline(a) + wob - rho).min(self.inlet_gap(lx, lz) + wob * 0.3);
        let rel = self.relief.as_ref().map_or(0.5, |rf| rf.at(lx, lz));
        // the slope of the relief, for cliffs and bare rock
        let steep = self.relief.as_ref().map_or(0.0, |rf| {
            let e = 2.0 * RELIEF_M;
            ((rf.at(lx + e, lz) - rf.at(lx - e, lz)).hypot(rf.at(lx, lz + e) - rf.at(lx, lz - e)) * 6.0).min(1.0)
        });
        // the sea round it: a slope from the shore down to the open sea floor
        let shelf = -4.0 + inside.min(0.0) * 0.12;
        let mut spot = IsleSpot { isle: self, h: shelf.max(floor), inside, lagoon: false, rel, steep, crater: 0.0 };
        let coast = match self.kind {
            Kind::Frost => 0.12,
            Kind::Ember => 0.25,
            // steep: Hammerfall's ring is cliffs, outside and in
            Kind::Crater => 0.045,
            Kind::Atoll => 0.2,
            Kind::Mist => 0.14,
        } * self.r;
        let land = sm(0.0, coast, inside);
        // the shore: from the sea's edge up to the island's own ground over a beach's width
        let shore = |base: f64| lerp(-4.0, base, sm(0.0, 0.02 * self.r, inside));
        let mut h = match self.kind {
            Kind::Frost => shore(30.0) + land * (self.top * rel.powf(1.2) + 120.0),
            Kind::Mist => shore(20.0) + land * (self.top * rel.powf(0.9) + 60.0),
            Kind::Ember => {
                // the cone, its crater, and the broken ground round it
                let cone = (1.0 - rho / (0.6 * self.r)).max(0.0).powf(1.6) * 4_000.0;
                let crater_r = 0.06 * self.r;
                let pit = sm(crater_r * 1.15, crater_r * 0.6, rho);
                spot.crater = pit;
                shore(20.0) + land * (self.top * rel + cone) - pit * 700.0
            }
            Kind::Crater | Kind::Atoll => {
                let (lr, depth, gap) = self.lagoon.unwrap();
                let inner = rho - lr * self.outline(a) + wob * 0.6;
                let ring = sm(0.0, coast, inner);
                // the gap to the sea
                let d = (a - gap + std::f64::consts::PI).rem_euclid(TAU) - std::f64::consts::PI;
                let cut = sm(0.12, 0.05, d.abs()) * sm(lr * self.r * 0.7, lr * self.r * 1.05, rho);
                let crest = if self.kind == Kind::Crater { 1_600.0 * rel + 800.0 } else { self.top * rel + 30.0 };
                let edge = land.min(ring);
                if self.kind == Kind::Crater {
                    // the ring's faces are cliffs (bare rock), its top grass
                    spot.steep = spot.steep.max(sm(0.03, 0.2, edge) * sm(0.97, 0.75, edge));
                }
                let ground = shore(16.0) + edge * crest;
                let water = sm(0.0, coast * 0.5, -inner).max(cut).min(1.0);
                if water > 0.3 && inside > 0.0 {
                    spot.lagoon = true;
                }
                lerp(ground, -depth, water * sm(-coast, 0.0, inside))
            }
        };
        if inside < 0.0 {
            h = shelf;
        }
        // the stacks
        for &(sx, sz, sr, st) in &self.stacks {
            let d = (lx - sx).hypot(lz - sz);
            if d < sr {
                let k = sm(sr, sr * 0.8, d);
                h = h.max(lerp(shelf, st + 30.0 * n.n2(wx / 60.0, wz / 60.0), k));
            }
        }
        spot.h = h.max(floor);
        Some(spot)
    }
}

/// All the islands.
pub struct Isles {
    pub list: Vec<Isle>,
}

/// The islands' middles and reach (full-size metres), for the parts of the game that only need to know where open
/// sea is (the terrain's far chunks). Kept in step with `Isles::new` by a test.
pub const ISLE_SPOTS: [(f64, f64, f64); 5] = [
    (-97_996.0, -2_806_288.0, 136_000.0),
    (2_014_964.0, -1_259_088.0, 155_000.0),
    (2_499_376.0, 812_096.0, 174_000.0),
    (-496_632.0, 2_816_552.0, 117_000.0),
    (-2_283_796.0, -1_599_132.0, 193_000.0),
];

impl Isles {
    pub fn new() -> Isles {
        // (the places, sizes and heights at a quarter size are a quarter of these)
        let list = vec![
            Isle::new("Frostholm", "A cold, windswept island of bare rock and snow", Kind::Frost, (-97_996.0, -2_806_288.0), 40_000.0, 0, 6_000.0, 101, include_bytes!("../../data/islands/frostholm.bin")),
            Isle::new("Ember Isle", "A young volcano with black sand beaches", Kind::Ember, (2_014_964.0, -1_259_088.0), 50_000.0, 1, 500.0, 202, include_bytes!("../../data/islands/ember-isle.bin")),
            Isle::new("Hammerfall", "A ring of cliffs round a flooded crater", Kind::Crater, (2_499_376.0, 812_096.0), 60_000.0, 2, 400.0, 303, include_bytes!("../../data/islands/hammerfall.bin")),
            Isle::new("Sunreef", "White sand round a warm lagoon", Kind::Atoll, (-496_632.0, 2_816_552.0), 30_000.0, 3, 100.0, 404, include_bytes!("../../data/islands/sunreef.bin")),
            Isle::new("Mistwood", "A rain-soaked island of steep forest and inlets", Kind::Mist, (-2_283_796.0, -1_599_132.0), 70_000.0, 5, 5_600.0, 505, include_bytes!("../../data/islands/mistwood.bin")),
        ];
        Isles { list }
    }

    /// The island whose ground or slope is at (wx, wz), if any.
    pub fn near(&self, wx: f64, wz: f64) -> Option<&Isle> {
        self.list.iter().find(|i| (wx - i.x).hypot(wz - i.z) < i.reach())
    }
}

impl Default for Isles {
    fn default() -> Self {
        Isles::new()
    }
}
