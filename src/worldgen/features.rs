//! Landforms and landmarks placed by design (first pass, from the
//! designer's picks after a map review): two tablelands that link regions,
//! oases, sinkholes and a natural arch in the Northeast, rock domes, a
//! plateau scarp and a dry creek in the Southwest, the Needles off the South
//! coast, the Terrace Lakes stepping down in waterfalls in the Northwest,
//! and a ruined outpost on the Bridge City's Southeast approach. All in world
//! metres.

use super::noise::{sm, Noise};

fn lerp(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}

/// A raised tableland: ground lower than its top is lifted to it, with an
/// escarpment at the edge.
pub struct Tableland {
    pub x: f64,
    pub z: f64,
    pub r: f64,
    pub top: f64,
    pub seed: f64,
}

impl Tableland {
    pub fn lift(&self, n: &Noise, wx: f64, wz: f64, h: f64) -> f64 {
        let (dx, dz) = (wx - self.x, wz - self.z);
        let d = dx.hypot(dz);
        if d > self.r * 1.25 {
            return h;
        }
        let a = dz.atan2(dx);
        let edge = self.r * (1.0 + 0.16 * n.n2(a.cos() * 1.7 + self.seed, a.sin() * 1.7 - self.seed));
        let w = sm(edge, edge - 1_600.0, d);
        if w <= 0.0 {
            return h;
        }
        let top = self.top + 60.0 * n.fbm(wx / 7_000.0 + self.seed, wz / 7_000.0, 3);
        if top > h {
            h + (top - h) * w
        } else {
            h
        }
    }

    /// How much of the tableland's flat top a spot is on (0–1).
    pub fn on_top(&self, wx: f64, wz: f64) -> f64 {
        sm(self.r * 1.1, self.r * 0.85, (wx - self.x).hypot(wz - self.z))
    }
}

/// A steep-sided rock dome rising from the Southwest grasslands.
pub struct RockDome {
    pub x: f64,
    pub z: f64,
    pub r: f64,
    pub top: f64,
    pub seed: f64,
    pub blocky: f64,
}

impl RockDome {
    pub fn lift(&self, n: &Noise, wx: f64, wz: f64, h: f64) -> f64 {
        let (dx, dz) = (wx - self.x, wz - self.z);
        let d = dx.hypot(dz);
        if d > self.r * 1.25 {
            return h;
        }
        let a = dz.atan2(dx);
        let edge = self.r * (1.0 + 0.14 * n.n2(a.cos() * 1.7 + self.seed, a.sin() * 1.7 - self.seed));
        let t = (d / edge).clamp(0.0, 1.0);
        let rounded = sm(1.0, 0.58, t);
        let stepped = (rounded * 5.0).floor() / 5.0;
        let profile = lerp(rounded, stepped, self.blocky.clamp(0.0, 1.0));
        if self.top > h {
            h + (self.top - h) * profile
        } else {
            h
        }
    }
}

/// A meandering dry channel cut into the Southwest grasslands.
pub struct DryCreek {
    pub points: Vec<(f64, f64)>,
    /// Full channel width, in metres.
    pub width: f64,
    /// Maximum depth below the surrounding ground, in metres.
    pub depth: f64,
    pub seed: f64,
    bounds: Option<(f64, f64, f64, f64)>,
}

impl DryCreek {
    pub fn new(points: Vec<(f64, f64)>, width: f64, depth: f64, seed: f64) -> DryCreek {
        let bounds: Option<(f64, f64, f64, f64)> = points.iter().fold(None, |bounds, &(x, z)| {
            Some(match bounds {
                Some((min_x, min_z, max_x, max_z)) => (min_x.min(x), min_z.min(z), max_x.max(x), max_z.max(z)),
                None => (x, z, x, z),
            })
        });
        DryCreek { points, width, depth, seed, bounds }
    }

    /// Lower the ground within the channel; the banks fade back to the
    /// unmodified terrain.
    pub fn lower(&self, n: &Noise, wx: f64, wz: f64, h: f64) -> f64 {
        let Some((min_x, min_z, max_x, max_z)) = self.bounds else {
            return h;
        };
        let margin = self.width.max(0.0);
        if wx < min_x - margin || wx > max_x + margin || wz < min_z - margin || wz > max_z + margin || self.points.len() < 2 {
            return h;
        }

        let mut nearest = f64::MAX;
        for pair in self.points.windows(2) {
            let (ax, az) = pair[0];
            let (dx, dz) = (pair[1].0 - ax, pair[1].1 - az);
            let len2 = dx * dx + dz * dz;
            if len2 <= 1e-9 {
                continue;
            }
            let t = (((wx - ax) * dx + (wz - az) * dz) / len2).clamp(0.0, 1.0);
            nearest = nearest.min((wx - ax - dx * t).hypot(wz - az - dz * t));
        }

        let bank = 0.5 * self.width.max(0.0) * (1.0 + 0.18 * n.n2(wx / 110.0 + self.seed, wz / 110.0 - self.seed));
        if bank <= 0.0 || nearest >= bank {
            return h;
        }
        let cut = self.depth.max(0.0) * (1.0 - sm(0.55, 1.0, nearest / bank));
        h - cut
    }
}

/// A short, noise-wandered plateau edge with a steep drop on its lower side.
pub struct PlateauEdge {
    pub start: (f64, f64),
    pub end: (f64, f64),
    /// Unit direction from the high side toward the lowered side.
    pub downhill: (f64, f64),
    pub drop: f64,
    /// How far the lowered bench reaches from the lip.
    pub reach: f64,
    /// Width of the sharp transition at the lip.
    pub cliff_width: f64,
    pub seed: f64,
}

impl PlateauEdge {
    pub fn lower(&self, n: &Noise, wx: f64, wz: f64, h: f64) -> f64 {
        let (dx, dz) = (self.end.0 - self.start.0, self.end.1 - self.start.1);
        let len2 = dx * dx + dz * dz;
        if len2 <= 1e-9 {
            return h;
        }
        let t = (((wx - self.start.0) * dx + (wz - self.start.1) * dz) / len2).clamp(0.0, 1.0);
        let end_fade = sm(0.0, 0.08, t) * (1.0 - sm(0.92, 1.0, t));
        if end_fade <= 0.0 {
            return h;
        }

        let down_len = self.downhill.0.hypot(self.downhill.1);
        if down_len <= 1e-9 {
            return h;
        }
        let down = (self.downhill.0 / down_len, self.downhill.1 / down_len);
        let side = (wx - self.start.0) * down.0 + (wz - self.start.1) * down.1;
        let wobble = 260.0 * n.n2(t * 3.0 + self.seed, self.seed - 4.0);
        let across = side - wobble;
        let face = sm(-self.cliff_width * 0.5, self.cliff_width * 0.5, across);
        let bench = 1.0 - sm(self.reach, self.reach + self.cliff_width * 8.0, across);
        let lowered = h - self.drop.max(0.0) * face * bench * end_fade;
        // the bench never sinks below the sea: it keeps a little of the land's
        // own rise and fall above a floor of FLOOR metres (and ground already
        // below the floor isn't lowered at all)
        const FLOOR: f64 = 24.0;
        if lowered >= FLOOR {
            lowered
        } else if h > FLOOR {
            lowered.max(FLOOR + (h - FLOOR) * 0.12)
        } else {
            h
        }
    }
}

/// A broad, shallow hollow in the grasslands that holds a seasonal lake in its
/// lowest part and a dense flower meadow round it (first pass: the lake is
/// always there).
pub struct SeasonalBasin {
    pub x: f64,
    pub z: f64,
    /// Radius of the hollow.
    pub r: f64,
    /// How far its middle sits below the land round it.
    pub depth: f64,
    /// Ground height at its rim (the land it is pressed into).
    pub rim: f64,
    pub seed: f64,
}

impl SeasonalBasin {
    /// Share of the radius the lake covers.
    const LAKE: f64 = 0.36;

    fn edge(&self, n: &Noise, wx: f64, wz: f64) -> f64 {
        let a = (wz - self.z).atan2(wx - self.x);
        self.r * (1.0 + 0.12 * n.n2(a.cos() * 1.6 + self.seed, a.sin() * 1.6 - self.seed))
    }

    pub fn level(&self) -> f64 {
        self.rim - self.depth * 0.72
    }

    /// Presses the hollow into the land: a gentle dish, deepest in the middle.
    pub fn shape(&self, n: &Noise, wx: f64, wz: f64, h: f64) -> f64 {
        let d = (wx - self.x).hypot(wz - self.z);
        let e = self.edge(n, wx, wz);
        if d > e * 1.25 {
            return h;
        }
        let dish = self.rim - self.depth * (1.0 - (d / e).min(1.0).powi(2));
        let h = lerp(h, dish.min(h), sm(e * 1.25, e * 0.85, d));
        let lake = e * Self::LAKE;
        if d < lake {
            h.min(self.level() - 0.4 - 2.2 * (1.0 - (d / lake).powi(2)))
        } else {
            h
        }
    }

    pub fn water(&self, n: &Noise, wx: f64, wz: f64) -> Option<f64> {
        ((wx - self.x).hypot(wz - self.z) < self.edge(n, wx, wz) * Self::LAKE).then(|| self.level())
    }

    /// The flower meadow round the lake (0–1): densest in a ring inside the rim.
    pub fn bloom(&self, n: &Noise, wx: f64, wz: f64) -> f64 {
        let d = (wx - self.x).hypot(wz - self.z);
        let e = self.edge(n, wx, wz);
        sm(e * Self::LAKE, e * (Self::LAKE + 0.08), d) * (1.0 - sm(e * 0.95, e * 1.2, d))
    }
}

/// A ring of standing stones (built at human size: they are not scaled with
/// the half-size world).
pub struct StandingStones {
    pub x: f64,
    pub z: f64,
    pub seed: f64,
}

impl StandingStones {
    /// Radius of the ring, metres.
    pub const RING: f64 = 14.0;
    pub const COUNT: usize = 13;
}

/// A waterfall pouring off the plateau edge: a spring pool on top behind the
/// lip, the fall, and a plunge pool at the foot of the scarp.
pub struct PlateauFall {
    pub fall: Fall,
    /// The spring pool above (middle and radius) and the plunge pool below.
    pub upper: (f64, f64, f64),
    pub lower: (f64, f64, f64),
    /// How far the gorge runs out from the lip to the foot of the scarp.
    pub gorge: f64,
}

impl PlateauFall {
    /// Cuts the gorge below the lip (so the water falls clear), the two pools
    /// and the notch the water runs through.
    pub fn shape(&self, n: &Noise, wx: f64, wz: f64, h: f64) -> f64 {
        let mut h = h;
        let f = &self.fall;
        // the gorge: in front of the lip, down to the plunge pool's shore
        let (a, b) = ((wx - f.lip.0) * f.dir.0 + (wz - f.lip.1) * f.dir.1, (wx - f.lip.0) * -f.dir.1 + (wz - f.lip.1) * f.dir.0);
        if a > -2.0 && a < self.gorge + 40.0 {
            let half = f.width * 1.3 + a * 0.18 + 6.0 * n.n2(a / 40.0 + 3.0, 1.7);
            let wall = sm(half + 8.0, half, b.abs());
            let into = sm(-2.0, 3.0, a) * (1.0 - sm(self.gorge, self.gorge + 40.0, a));
            h = lerp(h, h.min(f.bottom + 0.3), wall * into);
        }
        for (k, &(px, pz, r)) in [self.upper, self.lower].iter().enumerate() {
            let d = (wx - px).hypot(wz - pz) * (1.0 + 0.1 * n.n2((wx - px) / r * 1.3 + k as f64 * 5.0, (wz - pz) / r * 1.3));
            if d < r * 1.6 {
                let level = if k == 0 { f.top } else { f.bottom };
                // ground above the water eases down to a shore just above it, then the pool's bed
                h = lerp(h, h.min(level + 0.3), sm(r * 1.6, r * 1.05, d));
                if d < r {
                    h = h.min(level - 0.6 - 3.5 * (1.0 - (d / r).powi(2)));
                }
            }
        }
        // the notch at the lip: the water runs from the spring pool to the edge
        let (ux, uz) = (self.upper.0, self.upper.1);
        let (ax, az) = (wx - ux, wz - uz);
        let (dx, dz) = (f.lip.0 - ux, f.lip.1 - uz);
        let l2 = dx * dx + dz * dz;
        let t = ((ax * dx + az * dz) / l2).clamp(0.0, 1.0);
        let off = (ax - dx * t).hypot(az - dz * t);
        if off < f.width {
            h = h.min(lerp(h, f.top - 0.4, sm(f.width, f.width * 0.5, off)));
        }
        h
    }

    pub fn water(&self, wx: f64, wz: f64) -> Option<f64> {
        let f = &self.fall;
        if (wx - self.upper.0).hypot(wz - self.upper.1) < self.upper.2 {
            return Some(f.top);
        }
        if (wx - self.lower.0).hypot(wz - self.lower.1) < self.lower.2 {
            return Some(f.bottom);
        }
        // the short run from the spring pool to the lip
        let (ux, uz) = (self.upper.0, self.upper.1);
        let (dx, dz) = (f.lip.0 - ux, f.lip.1 - uz);
        let l2 = dx * dx + dz * dz;
        let t = (((wx - ux) * dx + (wz - uz) * dz) / l2).clamp(0.0, 1.0);
        let off = (wx - ux - dx * t).hypot(wz - uz - dz * t);
        (off < f.width * 0.5 && t < 0.98).then_some(f.top)
    }
}

/// An oasis in the dune sea: a hollow with a pool and green around it.
pub struct Oasis {
    pub x: f64,
    pub z: f64,
    /// Radius of the pool.
    pub r: f64,
    /// The hollow's floor, a little above the water.
    pub floor: f64,
}

impl Oasis {
    const BASIN: f64 = 3.4;

    pub fn level(&self) -> f64 {
        self.floor - 1.5
    }

    fn dist(&self, wx: f64, wz: f64) -> f64 {
        (wx - self.x).hypot(wz - self.z)
    }

    pub fn shape(&self, wx: f64, wz: f64, h: f64) -> f64 {
        let d = self.dist(wx, wz);
        let rb = self.r * Self::BASIN;
        if d > rb * 1.5 {
            return h;
        }
        let mut h = lerp(h, self.floor, sm(rb * 1.5, rb * 0.55, d));
        let lv = self.level();
        if d < self.r * 1.15 {
            let shore = lerp(lv + 0.2, self.floor, sm(self.r, self.r * 1.15, d));
            h = h.min(shore);
        }
        if d < self.r {
            h = h.min(lv - 0.5 - 6.0 * (1.0 - (d / self.r).powi(2)));
        }
        h
    }

    /// Palms, grass and reeds around the water (0–1).
    pub fn green(&self, wx: f64, wz: f64) -> f64 {
        sm(self.r * 2.8, self.r * 1.25, self.dist(wx, wz))
    }

    pub fn water(&self, wx: f64, wz: f64) -> Option<f64> {
        (self.dist(wx, wz) < self.r).then(|| self.level())
    }
}

/// A deep, steep-walled oasis with a green ring around its pool.
pub struct SinkholeOasis {
    pub x: f64,
    pub z: f64,
    /// Radius of the pool.
    pub r: f64,
    /// Typical elevation around the sinkhole's rim.
    pub rim: f64,
    /// Depth from the rim to the basin floor.
    pub depth: f64,
    pub seed: f64,
}

impl SinkholeOasis {
    pub fn level(&self) -> f64 {
        self.rim - self.depth - 1.5
    }

    fn edge_radius(&self, n: &Noise, wx: f64, wz: f64) -> f64 {
        let a = (wz - self.z).atan2(wx - self.x);
        self.r * (1.0 + 0.08 * n.n2(a.cos() * 1.8 + self.seed, a.sin() * 1.8 - self.seed))
    }

    pub fn shape(&self, n: &Noise, wx: f64, wz: f64, h: f64) -> f64 {
        let d = (wx - self.x).hypot(wz - self.z);
        let edge = self.edge_radius(n, wx, wz);
        if d > edge * 1.5 {
            return h;
        }

        let floor = self.rim - self.depth;
        let wall = sm(edge * 1.3, edge * 0.82, d);
        let mut h = if floor < h { lerp(h, floor, wall) } else { h };
        if d < edge * 0.72 {
            let pool_bed = floor - 6.0 - 14.0 * (1.0 - (d / (edge * 0.72)).powi(2));
            h = h.min(pool_bed);
        }
        h
    }

    /// Green vegetation concentrated around the sinkhole rim (0–1).
    pub fn green(&self, n: &Noise, wx: f64, wz: f64) -> f64 {
        let d = (wx - self.x).hypot(wz - self.z);
        let edge = self.edge_radius(n, wx, wz);
        sm(edge * 0.82, edge * 1.15, d) * (1.0 - sm(edge * 1.8, edge * 2.2, d))
    }

    pub fn water(&self, n: &Noise, wx: f64, wz: f64) -> Option<f64> {
        ((wx - self.x).hypot(wz - self.z) < self.edge_radius(n, wx, wz) * 0.72).then(|| self.level())
    }
}

/// A natural stone arch with two raised pillars and an open span.
pub struct NaturalArch {
    pub x: f64,
    pub z: f64,
    /// Unit direction between the two pillars.
    pub axis: (f64, f64),
    /// Distance between pillar centres.
    pub span: f64,
    pub pillar_r: f64,
    /// Height from the ground reference to the crown.
    pub height: f64,
    pub thickness: f64,
    pub depth: f64,
    /// Ground elevation beneath the arch.
    pub base: f64,
    pub seed: f64,
}

impl NaturalArch {
    pub fn spring(&self) -> f64 {
        self.height * 0.58
    }

    /// Raise the two pillars while leaving the span between them untouched.
    pub fn lift(&self, n: &Noise, wx: f64, wz: f64, h: f64) -> f64 {
        let axis_len = self.axis.0.hypot(self.axis.1);
        if axis_len <= 1e-9 {
            return h;
        }
        let axis = (self.axis.0 / axis_len, self.axis.1 / axis_len);
        let mut best = h;
        for side in [-1.0, 1.0] {
            let cx = self.x + axis.0 * self.span * 0.5 * side;
            let cz = self.z + axis.1 * self.span * 0.5 * side;
            let (dx, dz) = (wx - cx, wz - cz);
            let d = dx.hypot(dz);
            if d > self.pillar_r * 1.25 {
                continue;
            }
            let a = dz.atan2(dx);
            let edge = self.pillar_r * (1.0 + 0.12 * n.n2(a.cos() * 1.7 + self.seed, a.sin() * 1.7 - self.seed));
            let profile = sm(1.0, 0.54, d / edge);
            let top = self.base + self.spring() + 80.0 * n.n2(wx / 1_500.0 + self.seed, wz / 1_500.0 - self.seed);
            if top > best {
                best += (top - best) * profile;
            }
        }
        best
    }

    /// Rock coverage of the two pillars (0–1), for terrain colouring.
    pub fn rocky(&self, n: &Noise, wx: f64, wz: f64) -> f64 {
        let axis_len = self.axis.0.hypot(self.axis.1);
        if axis_len <= 1e-9 {
            return 0.0;
        }
        let axis = (self.axis.0 / axis_len, self.axis.1 / axis_len);
        let mut best: f64 = 0.0;
        for side in [-1.0, 1.0] {
            let cx = self.x + axis.0 * self.span * 0.5 * side;
            let cz = self.z + axis.1 * self.span * 0.5 * side;
            let (dx, dz) = (wx - cx, wz - cz);
            let d = dx.hypot(dz);
            if d > self.pillar_r * 1.25 {
                continue;
            }
            let a = dz.atan2(dx);
            let edge = self.pillar_r * (1.0 + 0.12 * n.n2(a.cos() * 1.7 + self.seed, a.sin() * 1.7 - self.seed));
            best = best.max(sm(edge * 1.12, edge * 0.72, d));
        }
        best
    }
}

/// One rock spire of the Needles.
pub struct Needle {
    pub x: f64,
    pub z: f64,
    pub r: f64,
    pub top: f64,
}

/// The tallest spire top at a spot, if any (fluted, sheer-sided columns).
pub fn needle_height(needles: &[Needle], wx: f64, wz: f64) -> Option<f64> {
    let mut best: Option<f64> = None;
    for nd in needles {
        let (dx, dz) = (wx - nd.x, wz - nd.z);
        let d = dx.hypot(dz);
        if d > nd.r * 1.3 {
            continue;
        }
        let a = dz.atan2(dx);
        let re = nd.r * (1.0 + 0.14 * (6.0 * a + nd.top * 0.01).sin() + 0.06 * (13.0 * a).sin());
        let w = sm(re, re * 0.62, d);
        if w > 0.0 {
            let top = nd.top * (0.93 + 0.07 * (1.0 - d / re).max(0.0)) * w;
            best = Some(best.map_or(top, |b: f64| b.max(top)));
        }
    }
    best
}

/// A lake of the Terrace Lakes.
#[derive(Clone, Copy, Debug)]
pub struct TerraceLake {
    pub x: f64,
    pub z: f64,
    pub r: f64,
    pub level: f64,
    /// Radius of the step it sits on (its lip faces the next lake).
    pub step: f64,
}

/// A waterfall from one terrace lake's outflow down to the next lake.
#[derive(Clone, Copy, Debug)]
pub struct Fall {
    /// The lip, and the unit direction the water falls toward.
    pub lip: (f64, f64),
    pub dir: (f64, f64),
    pub width: f64,
    pub top: f64,
    pub bottom: f64,
}

/// Lakes stepping down a broad shoulder of land, each on its own step,
/// joined by short outflow streams that pour over the step's lip into the
/// next lake as a waterfall.
pub struct Terraces {
    pub lakes: Vec<TerraceLake>,
    pub falls: Vec<Fall>,
    pub start: (f64, f64),
    pub dir: (f64, f64),
    pub len: f64,
}

/// From a lake's edge to its step's lip (where the outflow stream runs).
const MARGIN: f64 = 700.0;
const CHANNEL_W: f64 = 38.0;

impl Terraces {
    pub fn new(start: (f64, f64), dir: (f64, f64)) -> Terraces {
        let radii = [1_400.0, 1_900.0, 1_600.0, 2_300.0];
        let levels = [205.0, 152.0, 103.0, 58.0];
        let mut lakes = Vec::new();
        let mut falls = Vec::new();
        let mut c = start;
        for k in 0..4 {
            lakes.push(TerraceLake { x: c.0, z: c.1, r: radii[k], level: levels[k], step: radii[k] + MARGIN });
            if k < 3 {
                let lip = (c.0 + dir.0 * (radii[k] + MARGIN), c.1 + dir.1 * (radii[k] + MARGIN));
                falls.push(Fall { lip, dir, width: 70.0 + 18.0 * k as f64, top: levels[k], bottom: levels[k + 1] });
                let step = radii[k] + MARGIN + radii[k + 1];
                c = (c.0 + dir.0 * step, c.1 + dir.1 * step);
            }
        }
        let last = lakes[3];
        let len = (last.x - start.0) * dir.0 + (last.z - start.1) * dir.1;
        Terraces { lakes, falls, start, dir, len }
    }

    /// Along and across the chain from its first lake.
    fn local(&self, wx: f64, wz: f64) -> (f64, f64) {
        let (dx, dz) = (wx - self.start.0, wz - self.start.1);
        (dx * self.dir.0 + dz * self.dir.1, -dx * self.dir.1 + dz * self.dir.0)
    }

    /// Near enough to change anything.
    pub fn near(&self, wx: f64, wz: f64) -> bool {
        let (u, v) = self.local(wx, wz);
        u > -8_000.0 && u < self.len + 8_000.0 && v.abs() < 10_000.0
    }

    /// The broad shoulder the steps sit on, falling from the top lake to
    /// the bottom one (always below the steps).
    fn ramp(&self, u: f64, v: f64) -> (f64, f64) {
        let t = ((u + 3_000.0) / (self.len + 6_000.0)).clamp(0.0, 1.0);
        let top = lerp(self.lakes[0].level - 70.0, self.lakes[3].level - 40.0, t);
        let w = sm(8_000.0, 3_500.0, v.abs()) * sm(-7_000.0, -2_500.0, u) * (1.0 - sm(self.len + 2_500.0, self.len + 7_000.0, u));
        (top, w)
    }

    /// The ground with the shoulder, the steps, the lakes and the outflow
    /// streams.
    pub fn shape(&self, n: &Noise, wx: f64, wz: f64, h: f64) -> f64 {
        if !self.near(wx, wz) {
            return h;
        }
        let (u, v) = self.local(wx, wz);
        let (rt, rw) = self.ramp(u, v);
        let mut best = if rt > h { h + (rt - h) * rw } else { h };
        let base = best;
        for (k, lk) in self.lakes.iter().enumerate() {
            let (dx, dz) = (wx - lk.x, wz - lk.z);
            let d = dx.hypot(dz);
            if d > lk.step * 1.25 {
                continue;
            }
            // the lip toward the next lake is sheer; elsewhere the step's
            // edge is a rocky slope that wanders a little
            let toward = if k < 3 { ((dx * self.dir.0 + dz * self.dir.1) / d.max(1.0)).max(0.0).powi(40) } else { 0.0 };
            let a = dz.atan2(dx);
            let edge_r = lk.step * (1.0 + 0.1 * (1.0 - toward) * n.n2(a.cos() * 1.3 + k as f64 * 5.0, a.sin() * 1.3));
            let slope = lerp(240.0, 16.0, toward);
            let top = lk.level + 6.0 + 2.0 * n.n2(wx / 400.0, wz / 400.0 + k as f64);
            let w = sm(edge_r, edge_r - slope, d);
            if top > base {
                best = best.max(base + (top - base) * w);
            }
        }
        // the lakes' beds and the outflow streams to the lips
        for (k, lk) in self.lakes.iter().enumerate() {
            if self.behind_lip(k, wx, wz) {
                continue;
            }
            let d = (wx - lk.x).hypot(wz - lk.z);
            if d < lk.r * 1.15 {
                let shore = lerp(lk.level + 0.2, best, sm(lk.r, lk.r * 1.15, d));
                best = best.min(shore);
            }
            if d < lk.r {
                best = best.min(lk.level - 0.6 - 9.0 * (1.0 - (d / lk.r).powi(2)));
            }
            if k < 3 {
                if let Some(bed) = self.channel_bed(k, wx, wz) {
                    best = best.min(bed);
                }
            }
        }
        best
    }

    /// On the upper side of the lip that pours into lake `k` (so on the step
    /// above it, which the lake must not cut into).
    fn behind_lip(&self, k: usize, wx: f64, wz: f64) -> bool {
        k > 0 && {
            let f = &self.falls[k - 1];
            (wx - f.lip.0) * self.dir.0 + (wz - f.lip.1) * self.dir.1 < 0.0
        }
    }

    /// The bed of lake `k`'s outflow stream at a spot, if it is in it.
    fn channel_bed(&self, k: usize, wx: f64, wz: f64) -> Option<f64> {
        let lk = &self.lakes[k];
        let (dx, dz) = (wx - lk.x, wz - lk.z);
        let along = dx * self.dir.0 + dz * self.dir.1;
        let across = (-dx * self.dir.1 + dz * self.dir.0).abs();
        let wob = 14.0 * ((along / 90.0).sin());
        let across = (across - wob).abs();
        (along > lk.r * 0.7 && along < lk.step + 3.0 && across < CHANNEL_W * 1.4).then(|| {
            let t = (across / (CHANNEL_W * 1.4)).min(1.0);
            lk.level - 1.6 * (1.0 - t * t) + 2.0 * sm(0.75, 1.0, t)
        })
    }

    /// The water surface at a spot (a lake, or an outflow stream).
    pub fn water(&self, wx: f64, wz: f64) -> Option<f64> {
        if !self.near(wx, wz) {
            return None;
        }
        for (k, lk) in self.lakes.iter().enumerate() {
            if (wx - lk.x).hypot(wz - lk.z) < lk.r * 1.02 && !self.behind_lip(k, wx, wz) {
                return Some(lk.level);
            }
            if k < 3 && self.channel_bed(k, wx, wz).is_some_and(|b| b < lk.level) {
                return Some(lk.level);
            }
        }
        None
    }

    /// How rocky a spot is: the steps' edges and the cliffs under the falls.
    pub fn rocky(&self, wx: f64, wz: f64) -> f64 {
        if !self.near(wx, wz) {
            return 0.0;
        }
        let mut r: f64 = 0.0;
        for lk in &self.lakes {
            let d = (wx - lk.x).hypot(wz - lk.z);
            r = r.max(sm(lk.step - 320.0, lk.step - 60.0, d) * sm(lk.step + 120.0, lk.step, d));
        }
        r
    }
}

/// The ruined outpost: a square fort, long abandoned, beside the approach
/// to the bridge.
#[derive(Clone, Copy, Debug)]
pub struct Outpost {
    pub x: f64,
    pub z: f64,
    /// The level of the ground it stands on.
    pub y: f64,
    /// Unit direction its gate faces (toward the bridge).
    pub facing: (f64, f64),
}

impl Outpost {
    /// (240 m at full size: 120 m in the half-size world the game draws, so the fort, built at real size,
    /// still stands on level ground)
    pub const PAD: f64 = 240.0;

    /// The ground levelled for the fort.
    pub fn pad(&self, wx: f64, wz: f64, h: f64) -> f64 {
        if self.y.is_nan() {
            return h;
        }
        let d = (wx - self.x).hypot(wz - self.z);
        lerp(h, self.y, sm(Self::PAD * 2.4, Self::PAD, d))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::worldgen::noise::Rng;

    #[test]
    fn rock_domes_only_raise_and_blockiness_steps_the_slope() {
        let mut rng = Rng::new(7);
        let n = Noise::new(&mut rng);
        let dome = RockDome { x: 0.0, z: 0.0, r: 100.0, top: 280.0, seed: 3.0, blocky: 0.0 };
        assert_eq!(dome.lift(&n, 0.0, 0.0, 10.0), 280.0);
        assert_eq!(dome.lift(&n, 130.0, 0.0, 10.0), 10.0);
        assert_eq!(dome.lift(&n, 0.0, 0.0, 300.0), 300.0);
        let smooth = dome.lift(&n, 75.0, 0.0, 10.0);
        let blocky = RockDome { blocky: 1.0, ..dome }.lift(&n, 75.0, 0.0, 10.0);
        assert!(smooth >= 10.0 && blocky >= 10.0);
        assert_ne!(smooth, blocky);
    }

    #[test]
    fn dry_creek_only_lowers_its_meandering_channel() {
        let mut rng = Rng::new(12);
        let n = Noise::new(&mut rng);
        let creek = DryCreek::new(vec![(0.0, 0.0), (100.0, 0.0), (150.0, 50.0)], 30.0, 6.0, 2.0);
        let h = 40.0;
        assert!((creek.lower(&n, 50.0, 0.0, h) - (h - 6.0)).abs() < 1e-9);
        assert!(creek.lower(&n, 100.0, 0.0, h) <= h);
        assert_eq!(creek.lower(&n, 50.0, 40.0, h), h);
        assert_eq!(creek.lower(&n, 0.0, 0.0, -10.0), -16.0);
    }

    #[test]
    fn plateau_edge_carves_a_limited_sharp_drop() {
        let mut rng = Rng::new(13);
        let n = Noise::new(&mut rng);
        let edge = PlateauEdge {
            start: (-5_000.0, 0.0),
            end: (5_000.0, 0.0),
            downhill: (0.0, 1.0),
            drop: 180.0,
            reach: 4_000.0,
            cliff_width: 180.0,
            seed: 3.0,
        };
        let h = 240.0;
        assert_eq!(edge.lower(&n, 0.0, -1_000.0, h), h);
        assert!(edge.lower(&n, 0.0, 500.0, h) < h - 170.0);
        assert_eq!(edge.lower(&n, 0.0, 8_000.0, h), h);
        assert!(edge.lower(&n, 0.0, 500.0, h) <= h);
    }

    #[test]
    fn sinkhole_oasis_has_a_deep_pool_and_green_rim() {
        let mut rng = Rng::new(14);
        let n = Noise::new(&mut rng);
        let oasis = SinkholeOasis { x: 0.0, z: 0.0, r: 1_000.0, rim: 300.0, depth: 160.0, seed: 5.0 };
        let h = 300.0;
        assert!(oasis.shape(&n, 0.0, 0.0, h) < oasis.level() - 10.0);
        assert_eq!(oasis.water(&n, 0.0, 0.0), Some(oasis.level()));
        assert_eq!(oasis.green(&n, 0.0, 0.0), 0.0);
        assert!(oasis.green(&n, 1_500.0, 0.0) > 0.9);
        assert_eq!(oasis.shape(&n, 3_000.0, 0.0, h), h);
    }

    #[test]
    fn natural_arch_raises_pillars_but_keeps_its_gap_open() {
        let mut rng = Rng::new(15);
        let n = Noise::new(&mut rng);
        let arch = NaturalArch {
            x: 0.0,
            z: 0.0,
            axis: (1.0, 0.0),
            span: 2_000.0,
            pillar_r: 400.0,
            height: 2_200.0,
            thickness: 500.0,
            depth: 1_200.0,
            base: 300.0,
            seed: 7.0,
        };
        assert!(arch.lift(&n, -1_000.0, 0.0, 300.0) > 1_500.0);
        assert_eq!(arch.lift(&n, 0.0, 0.0, 300.0), 300.0);
        assert_eq!(arch.lift(&n, 0.0, 4_000.0, 300.0), 300.0);
    }

    #[test]
    fn terraces_step_down_into_each_other() {
        let mut rng = Rng::new(3);
        let n = Noise::new(&mut rng);
        let t = Terraces::new((0.0, 0.0), (0.8, 0.6));
        for (k, f) in t.falls.iter().enumerate() {
            // just above the lip: the upper step; just past it: the next lake
            let before = (f.lip.0 - f.dir.0 * 60.0 - f.dir.1 * 200.0, f.lip.1 - f.dir.1 * 60.0 + f.dir.0 * 200.0);
            let past = (f.lip.0 + f.dir.0 * 40.0, f.lip.1 + f.dir.1 * 40.0);
            let hb = t.shape(&n, before.0, before.1, 25.0);
            let hp = t.shape(&n, past.0, past.1, 25.0);
            assert!(hb > t.lakes[k].level + 2.0, "step {k}: {hb}");
            assert!(hp < t.lakes[k + 1].level, "below fall {k}: {hp}");
            assert_eq!(t.water(past.0, past.1), Some(t.lakes[k + 1].level));
            // the outflow stream reaches the lip
            let ch = (f.lip.0 - f.dir.0 * 20.0, f.lip.1 - f.dir.1 * 20.0);
            assert_eq!(t.water(ch.0, ch.1), Some(f.top), "stream {k}");
        }
        // each lake holds water
        for lk in &t.lakes {
            assert!(t.shape(&n, lk.x, lk.z, 25.0) < lk.level - 5.0);
        }
    }
}
