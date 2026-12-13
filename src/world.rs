//! The world as the game sees it: the generator's world (`worldgen`) at a quarter size (half on 2026-12-08, a
//! quarter on 2026-12-13).
//!
//! Every length and height is a quarter of the generator's: the island is about 780 km across, Everest stands
//! 55.3 km and St. Helens 15.9 km (6.25 times real), the canyon is about 11 km deep, and the rivers, lakes,
//! landmarks, the Rim Sea and the Cloudwall are a quarter as big. Things built at human scale keep their real
//! size: trees, plants, houses, the farm, the ruined fort, the standing stones, the player, and the bridge's deck
//! width (so the Bridge City is a quarter as long, with about a fifth of the full-size world's houses).
//!
//! It is done by looking the generator's full-size world up at four times the distance and scaling the heights
//! and distances that come back by `S`. The generator itself is unchanged (its tests still check the full-size
//! world), so the smaller world has exactly the same shapes.

use crate::city::Lot;
use crate::worldgen::borders::BridgeSite;
use crate::worldgen::features::{DryCreek, Fall, NaturalArch, Needle, Oasis, Outpost, PlateauEdge, PlateauFall, RockDome, SeasonalBasin, SinkholeOasis, StandingStones, TerraceLake, Terraces};
use crate::worldgen::terrain as full;
pub use crate::worldgen::terrain::{Sample, ShadowPeak};

/// The world's scale against the generator's full-size world.
pub const S: f64 = 0.25;
/// One design-map pixel, in metres.
pub const METRES_PER_PX: f64 = full::METRES_PER_PX * S;
/// The Cloudwall's distance from the centre, the invisible barrier before it, and how far land can reach.
pub const CLOUD_R: f64 = full::CLOUD_R * S;
pub const WALL_R: f64 = full::WALL_R * S;
pub const LAND_R: f64 = full::LAND_R * S;

/// Whether land (the island, or one of the islands out in the Rim Sea) can be within `margin` metres of (x, z):
/// beyond, there is only open sea.
pub fn land_near(x: f64, z: f64, margin: f64) -> bool {
    x.hypot(z) <= LAND_R + margin || crate::worldgen::isles::ISLE_SPOTS.iter().any(|&(ix, iz, reach)| (x - ix * S).hypot(z - iz * S) <= reach * S + margin)
}
/// The summits.
pub const EVEREST_M: f64 = full::EVEREST_M * S;
pub const ST_HELENS_M: f64 = full::ST_HELENS_M * S;

/// A design-map pixel position in world metres.
pub fn to_world(mx: f64, my: f64) -> (f64, f64) {
    let (x, z) = full::to_world(mx, my);
    (x * S, z * S)
}

/// World metres to a design-map pixel position.
pub fn to_map(wx: f64, wz: f64) -> (f64, f64) {
    full::to_map(wx / S, wz / S)
}

/// The tall range peaks: position and height.
pub fn range_peak_spots() -> [(f64, f64, f64); 10] {
    full::range_peak_spots().map(|(x, z, h)| (x * S, z * S, h * S))
}

/// The world, sampled anywhere in metres (see the module notes).
pub struct Terrain {
    full: full::Terrain,
    /// The summits.
    pub everest: (f64, f64),
    pub helens: (f64, f64),
    /// The bridge across the Great Canyon (its deck keeps its real width) and the city on it.
    pub bridge: BridgeSite,
    pub city: Vec<Lot>,
    /// The Southeast farm's levelled ground height (see `crate::models::farm`).
    pub farm_y: f64,
    /// Landmarks.
    pub outpost: Outpost,
    pub terraces: Option<Terraces>,
    pub oases: Vec<Oasis>,
    pub needles: Vec<Needle>,
    pub rock_domes: Vec<RockDome>,
    pub dry_creeks: Vec<DryCreek>,
    pub plateau_edge: Option<PlateauEdge>,
    pub sinkhole_oases: Vec<SinkholeOasis>,
    pub natural_arch: Option<NaturalArch>,
    pub plateau_fall: Option<PlateauFall>,
    pub seasonal_basin: Option<SeasonalBasin>,
    /// (built at human size: only its place is scaled)
    pub standing_stones: Option<StandingStones>,
}

impl Default for Terrain {
    fn default() -> Self {
        Self::new()
    }
}

impl Terrain {
    pub fn new() -> Terrain {
        let full = full::Terrain::new();
        let p = |(x, z): (f64, f64)| (x * S, z * S);
        let b = &full.bridge;
        let bridge = BridgeSite {
            centre: p(b.centre),
            axis: b.axis,
            half_len: b.half_len * S,
            span_half: b.span_half * S,
            // (built at human scale: the deck keeps its width)
            half_w: b.half_w,
            deck_y: b.deck_y * S,
            spring_half: b.spring_half * S,
            spring_y: b.spring_y * S,
        };
        // the houses laid out along the half-length deck, at their real size
        let city = crate::city::layout(&bridge);
        let o = &full.outpost;
        let outpost = Outpost { x: o.x * S, z: o.z * S, y: o.y * S, facing: o.facing };
        let terraces = full.terraces.as_ref().map(|tr| Terraces {
            lakes: tr.lakes.iter().map(|l| TerraceLake { x: l.x * S, z: l.z * S, r: l.r * S, level: l.level * S, step: l.step * S }).collect(),
            falls: tr.falls.iter().map(|f| Fall { lip: p(f.lip), dir: f.dir, width: f.width * S, top: f.top * S, bottom: f.bottom * S }).collect(),
            start: p(tr.start),
            dir: tr.dir,
            len: tr.len * S,
        });
        let oases = full.oases.iter().map(|o| Oasis { x: o.x * S, z: o.z * S, r: o.r * S, floor: o.floor * S }).collect();
        let needles = full.needles.iter().map(|n| Needle { x: n.x * S, z: n.z * S, r: n.r * S, top: n.top * S }).collect();
        let rock_domes = full.rock_domes.iter().map(|dm| RockDome { x: dm.x * S, z: dm.z * S, r: dm.r * S, top: dm.top * S, seed: dm.seed, blocky: dm.blocky }).collect();
        let dry_creeks = full
            .dry_creeks
            .iter()
            .map(|c| DryCreek::new(c.points.iter().copied().map(p).collect(), c.width * S, c.depth * S, c.seed))
            .collect();
        let plateau_edge = full.plateau_edge.as_ref().map(|e| PlateauEdge {
            start: p(e.start),
            end: p(e.end),
            downhill: e.downhill,
            drop: e.drop * S,
            reach: e.reach * S,
            cliff_width: e.cliff_width * S,
            seed: e.seed,
        });
        let sinkhole_oases = full
            .sinkhole_oases
            .iter()
            .map(|o| SinkholeOasis { x: o.x * S, z: o.z * S, r: o.r * S, rim: o.rim * S, depth: o.depth * S, seed: o.seed })
            .collect();
        let natural_arch = full.natural_arch.as_ref().map(|a| NaturalArch {
            x: a.x * S,
            z: a.z * S,
            axis: a.axis,
            span: a.span * S,
            pillar_r: a.pillar_r * S,
            height: a.height * S,
            thickness: a.thickness * S,
            depth: a.depth * S,
            base: a.base * S,
            seed: a.seed,
        });
        let plateau_fall = full.plateau_fall.as_ref().map(|pf| PlateauFall {
            fall: Fall { lip: p(pf.fall.lip), dir: pf.fall.dir, width: pf.fall.width * S, top: pf.fall.top * S, bottom: pf.fall.bottom * S },
            upper: (pf.upper.0 * S, pf.upper.1 * S, pf.upper.2 * S),
            lower: (pf.lower.0 * S, pf.lower.1 * S, pf.lower.2 * S),
            gorge: pf.gorge * S,
        });
        let seasonal_basin = full.seasonal_basin.as_ref().map(|b| SeasonalBasin { x: b.x * S, z: b.z * S, r: b.r * S, depth: b.depth * S, rim: b.rim * S, seed: b.seed });
        let standing_stones = full.standing_stones.as_ref().map(|st| StandingStones { x: st.x * S, z: st.z * S, seed: st.seed });
        let farm_y = full.height(crate::models::farm::AT.0 / S, crate::models::farm::AT.1 / S) * S;
        Terrain {
            everest: p(full.everest),
            helens: p(full.helens),
            bridge,
            city,
            farm_y,
            outpost,
            terraces,
            oases,
            needles,
            rock_domes,
            dry_creeks,
            plateau_edge,
            sinkhole_oases,
            natural_arch,
            plateau_fall,
            seasonal_basin,
            standing_stones,
            full,
        }
    }

    /// The generator's full-size world (for tools that check it).
    pub fn full(&self) -> &full::Terrain {
        &self.full
    }

    /// Ground height (metres; negative is the sea floor).
    pub fn height(&self, wx: f64, wz: f64) -> f64 {
        self.levelled(wx, wz, self.full.height(wx / S, wz / S) * S)
    }

    /// The farm's ground is levelled to one height, easing back into the land round it.
    fn levelled(&self, wx: f64, wz: f64, h: f64) -> f64 {
        let (fx, fz) = crate::models::farm::AT;
        let (dx, dz) = (wx - fx, wz - fz);
        if dx.abs() > crate::models::farm::FADE || dz.abs() > crate::models::farm::FADE {
            return h;
        }
        let w = crate::models::farm::level_weight(dx, dz);
        h + (self.farm_y - h) * w
    }

    /// Everything about a spot: heights, water levels and the distance to the shore in this world's metres.
    pub fn sample(&self, wx: f64, wz: f64) -> Sample {
        let mut s = self.full.sample(wx / S, wz / S);
        s.h = self.levelled(wx, wz, s.h * S);
        s.water = s.water.map(|w| w * S);
        s.shore *= S;
        s
    }

    /// How far the canyon has cut down here (0 outside it).
    pub fn canyon_cut(&self, wx: f64, wz: f64) -> f64 {
        self.full.canyon_cut(wx / S, wz / S) * S
    }

    /// Region weights that change gently across the borders (sums to 1).
    pub fn region_mix_soft(&self, wx: f64, wz: f64) -> [f64; 6] {
        self.full.region_mix_soft(wx / S, wz / S)
    }

    /// How much each region owns a spot; sums to 1.
    pub fn region_mix(&self, wx: f64, wz: f64) -> [f64; 6] {
        self.full.region_mix(wx / S, wz / S)
    }

    /// Region name and description for a spot, as shown on the banner.
    pub fn place_name(&self, wx: f64, wz: f64) -> (&'static str, &'static str) {
        self.full.place_name(wx / S, wz / S)
    }

    /// How much the big peaks shade a point from light coming from direction `l` (0..1).
    pub fn giant_shadow(&self, p: [f64; 3], l: [f64; 3]) -> f64 {
        self.full.giant_shadow([p[0] / S, p[1] / S, p[2] / S], l)
    }

    /// Simple shapes of every big peak, for their long shadows.
    pub fn shadow_peaks(&self) -> Vec<ShadowPeak> {
        self.full
            .shadow_peaks()
            .into_iter()
            .map(|sp| ShadowPeak { x: sp.x * S, z: sp.z * S, spire_m: sp.spire_m * S, spire_r: sp.spire_r * S, body_m: sp.body_m * S, body_r: sp.body_r * S, body_p: sp.body_p })
            .collect()
    }

    /// The rivers' courses as lines (world metres) from their source to the coast, for the map.
    pub fn river_lines(&self) -> Vec<Vec<(f64, f64)>> {
        self.full
            .rivers
            .iter()
            .map(|rv| {
                let p = &rv.path;
                let n = (1..p.pts.len()).take_while(|&k| p.s[k] <= p.coast_s).count() + 1;
                p.pts[..n.min(p.pts.len())].iter().map(|&(x, z)| (x * S, z * S)).collect()
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quarter_size_world() {
        assert_eq!(S, 0.25);
        let t = Terrain::new();
        // the summits are a quarter as tall, and still exactly where they should be
        let ev = t.height(t.everest.0, t.everest.1);
        assert!((ev - EVEREST_M).abs() < 10.0, "Everest {ev}");
        assert!((EVEREST_M - 55_306.25).abs() < 1.0);
        // the same spot as in the full-size world, at a quarter of the distance and of the height
        let (x, z) = (-225_000.0, 130_000.0);
        assert_eq!(t.height(x, z), t.full().height(x / S, z / S) * S);
        let (s, f) = (t.sample(x, z), t.full().sample(x / S, z / S));
        assert_eq!((s.region, s.h, s.shore), (f.region, f.h * S, f.shore * S));
        // the deck keeps its width; the bridge is a quarter as long, and so is its city
        assert_eq!(t.bridge.half_w, t.full().bridge.half_w);
        assert!((t.bridge.half_len - t.full().bridge.half_len * S).abs() < 1e-9);
        assert_eq!(t.rock_domes.len(), t.full().rock_domes.len());
        assert!(t.rock_domes.iter().zip(&t.full().rock_domes).all(|(half, full)| {
            half.x == full.x * S
                && half.z == full.z * S
                && half.r == full.r * S
                && half.top == full.top * S
                && half.seed == full.seed
                && half.blocky == full.blocky
        }));
        assert_eq!(t.dry_creeks.len(), t.full().dry_creeks.len());
        assert!(t.dry_creeks.iter().zip(&t.full().dry_creeks).all(|(half, full)| {
            half.points.iter().zip(&full.points).all(|(half, full)| half.0 == full.0 * S && half.1 == full.1 * S)
                && half.width == full.width * S
                && half.depth == full.depth * S
                && half.seed == full.seed
        }));
        let edge = t.plateau_edge.as_ref().unwrap();
        let full_edge = t.full().plateau_edge.as_ref().unwrap();
        assert_eq!(edge.start, (full_edge.start.0 * S, full_edge.start.1 * S));
        assert_eq!(edge.end, (full_edge.end.0 * S, full_edge.end.1 * S));
        assert_eq!(edge.downhill, full_edge.downhill);
        assert_eq!(edge.drop, full_edge.drop * S);
        assert_eq!(edge.reach, full_edge.reach * S);
        assert_eq!(edge.cliff_width, full_edge.cliff_width * S);
        assert_eq!(edge.seed, full_edge.seed);
        assert_eq!(t.sinkhole_oases.len(), t.full().sinkhole_oases.len());
        assert!(t.sinkhole_oases.iter().zip(&t.full().sinkhole_oases).all(|(half, full)| {
            half.x == full.x * S && half.z == full.z * S && half.r == full.r * S && half.rim == full.rim * S && half.depth == full.depth * S && half.seed == full.seed
        }));
        let arch = t.natural_arch.as_ref().unwrap();
        let full_arch = t.full().natural_arch.as_ref().unwrap();
        assert_eq!((arch.x, arch.z), (full_arch.x * S, full_arch.z * S));
        assert_eq!(arch.axis, full_arch.axis);
        assert_eq!(arch.span, full_arch.span * S);
        assert_eq!(arch.pillar_r, full_arch.pillar_r * S);
        assert_eq!(arch.height, full_arch.height * S);
        assert_eq!(arch.thickness, full_arch.thickness * S);
        assert_eq!(arch.depth, full_arch.depth * S);
        assert_eq!(arch.base, full_arch.base * S);
        assert_eq!(arch.seed, full_arch.seed);
        let (n, nf) = (t.city.len() as f64, t.full().city.len() as f64);
        // (a little under a quarter: the city leaves room at each end of a shorter deck)
        assert!(n > nf * S * 0.6 && n < nf * S * 1.2, "{n} houses (full size {nf})");
        assert!(t.city.iter().all(|l| t.bridge.deck_at(l.x, l.z).is_some()));
        // the island is about 780 km across
        assert!((LAND_R - full::LAND_R * S).abs() < 1.0);
        assert!(t.place_name(0.0, CLOUD_R * 0.6).0 == "Rim Sea");
    }
}

#[cfg(test)]
mod southwest_tests {
    use super::*;

    #[test]
    fn the_flower_basin_holds_a_lake_in_a_meadow() {
        let t = Terrain::new();
        let b = t.seasonal_basin.as_ref().expect("the basin is placed");
        let mid = t.sample(b.x, b.z);
        assert!(mid.water.is_some() && mid.h < mid.water.unwrap(), "a lake in the middle");
        let ring = t.sample(b.x + b.r * 0.6, b.z);
        assert!(ring.water.is_none() && ring.bloom > 0.5, "flowers round it: bloom {}", ring.bloom);
        let out = t.height(b.x + b.r * 2.0, b.z);
        assert!(mid.h < out - 3.0, "a hollow: middle {:.1} m, outside {:.1} m", mid.h, out);
        println!("basin at ({:.0}, {:.0}) r {:.0} m, lake {:.1} m, middle {:.1} m, rim {:.1} m", b.x, b.z, b.r, mid.water.unwrap(), mid.h, out);
    }

    #[test]
    fn plateau_fall_drops_clear_into_its_pool() {
        let t = Terrain::new();
        let pf = t.plateau_fall.as_ref().expect("the fall is placed");
        let f = &pf.fall;
        let at = |a: f64| (f.lip.0 + f.dir.0 * a, f.lip.1 + f.dir.1 * a);
        let up = t.sample(pf.upper.0, pf.upper.1);
        assert_eq!(up.water, Some(f.top), "the spring pool");
        let low = t.sample(pf.lower.0, pf.lower.1);
        assert_eq!(low.water, Some(f.bottom), "the plunge pool");
        assert!(f.top - f.bottom > 100.0 * S, "a tall fall: {:.1} m", f.top - f.bottom);
        // the ground just behind the lip is at the top, and just in front of it far below (the water falls clear)
        let (bx, bz) = at(-3.0);
        assert!((t.height(bx, bz) - f.top).abs() < 3.0, "lip at {:.1}, top {:.1}", t.height(bx, bz), f.top);
        for a in [4.0, 10.0, 20.0] {
            let (x, z) = at(a);
            assert!(t.height(x, z) < f.bottom + 1.0, "{a} m out the ground is {:.1}, the pool {:.1}", t.height(x, z), f.bottom);
        }
        println!("fall: lip ({:.0}, {:.0}), top {:.1} m, bottom {:.1} m", f.lip.0, f.lip.1, f.top, f.bottom);
        // the start is well away from the fall and its pools, on dry ground on the bench below the scarp, and the
        // fall is in view when a new game starts (facing the peaks)
        let (sx, sz) = crate::meshgen::spawn_point();
        let to_lip = (f.lip.0 - sx).hypot(f.lip.1 - sz);
        assert!(to_lip > 600.0 * S && to_lip < 2_400.0 * S, "the start is {to_lip:.0} m from the lip");
        assert!((pf.lower.0 - sx).hypot(pf.lower.1 - sz) > 600.0 * S, "the start by the plunge pool");
        assert!(t.sample(sx, sz).water.is_none(), "the start is in water");
        let ground = t.height(sx, sz);
        assert!(ground < f.top - 30.0 * S && ground > 0.0, "the start is at {ground:.1} m, the plateau {:.1} m", f.top);
        let facing = (-sx).atan2(sz);
        let to_fall = (f.lip.0 - sx).atan2(-(f.lip.1 - sz));
        let turn = (to_fall - facing + std::f64::consts::PI).rem_euclid(std::f64::consts::TAU) - std::f64::consts::PI;
        assert!(turn > 0.1 && turn < 0.7, "the fall is {:.0} degrees to the right of the start's view", turn.to_degrees());
    }

    #[test]
    fn the_standing_stones_stand_on_even_ground() {
        let t = Terrain::new();
        let st = t.standing_stones.as_ref().expect("the stones are placed");
        let h0 = t.height(st.x, st.z);
        for k in 0..8 {
            let a = k as f64 / 8.0 * std::f64::consts::TAU;
            let h = t.height(st.x + a.cos() * 16.0, st.z + a.sin() * 16.0);
            assert!((h - h0).abs() < 3.0, "uneven: {:.1} vs {:.1}", h, h0);
        }
        let m = crate::landmarks::stones_mesh(st, &|x, z| t.height(x, z));
        assert!(m.indices.len() / 3 > 100 && m.indices.len() / 3 < 1000, "{}", m.indices.len() / 3);
        assert!(t.sample(st.x, st.z).water.is_none());
        let ps = crate::places::places(&t);
        for name in ["The Flower Basin", "The Standing Stones", "Plateau Fall"] {
            assert!(ps.iter().any(|p| p.name == name), "{name} on the map");
        }
        println!("stones at ({:.0}, {:.0}), ground {:.1} m", st.x, st.z, h0);
    }
}
#[cfg(test)]
mod view_spots {
    /// Prints the views the smoke test uses for the new Southwest places (full-size metres, as it takes them).
    #[test]
    #[ignore]
    fn southwest_views() {
        let t = super::Terrain::new();
        let pf = t.plateau_fall.as_ref().unwrap();
        let f = &pf.fall;
        // on the bench below, looking back up at the fall
        let (x, z) = (f.lip.0 + f.dir.0 * 140.0, f.lip.1 + f.dir.1 * 140.0);
        let yaw = (-f.dir.0).atan2(f.dir.1);
        println!("fall: x {:.0} z {:.0} y {:.0} yaw {:.3}", x * 2.0, z * 2.0, (t.height(x, z) + 6.0) * 2.0, yaw);
        let b = t.seasonal_basin.as_ref().unwrap();
        let (x, z) = (b.x + b.r * 1.15, b.z + b.r * 0.2);
        let yaw = (b.x - x).atan2(-(b.z - z));
        println!("basin: x {:.0} z {:.0} y {:.0} yaw {:.3}", x * 2.0, z * 2.0, (t.height(x, z) + 9.0) * 2.0, yaw);
        let st = t.standing_stones.as_ref().unwrap();
        let (x, z) = (st.x + 30.0, st.z + 22.0);
        let yaw = (st.x - x).atan2(-(st.z - z));
        println!("stones: x {:.0} z {:.0} y {:.0} yaw {:.3}", x * 2.0, z * 2.0, (t.height(x, z) + 4.0) * 2.0, yaw);
        let a = t.natural_arch.as_ref().unwrap();
        let (x, z) = (a.x - a.axis.1 * 9_000.0, a.z + a.axis.0 * 9_000.0);
        let yaw = (a.x - x).atan2(-(a.z - z));
        println!("arch: x {:.0} z {:.0} y {:.0} yaw {:.3}", x * 2.0, z * 2.0, (t.height(x, z) + 300.0) * 2.0, yaw);
    }
}

#[cfg(test)]
mod isle_tests {
    use super::*;
    use crate::lod;
    use crate::worldgen::isles::{Kind, ISLE_SPOTS};

    #[test]
    fn the_islands_stand_out_in_the_sea() {
        let t = Terrain::new();
        let isles = &t.full().isles.list;
        assert_eq!(isles.len(), 5);
        let places = crate::places::places(&t);
        for (i, &(x, z, reach)) in isles.iter().zip(ISLE_SPOTS.iter()) {
            // the quick list of where they are matches them
            assert_eq!((i.x, i.z, i.reach()), (x, z, reach), "{}", i.name);
            let (cx, cz) = (i.x * S, i.z * S);
            // 200-300 km off the coast (a quarter size), on the grid, with open sea between
            let r = cx.hypot(cz);
            assert!(r > LAND_R && r < crate::maptiles::GRID_HALF, "{} at {:.0} km", i.name, r / 1000.0);
            let mid = ((cx + cx * LAND_R / r) * 0.5, (cz + cz * LAND_R / r) * 0.5);
            assert!(t.sample(mid.0, mid.1).water.is_some(), "open sea between {} and the island", i.name);
            // just past its reach, toward the island, nothing can be there
            let gap = (r - reach * S - 2_000.0) / r;
            assert!(land_near(cx, cz, 0.0) && !land_near(cx * gap, cz * gap, 0.0), "{}", i.name);
            // a fast-travel place on dry land, named for it
            let p = places.iter().find(|p| p.name == i.name).unwrap_or_else(|| panic!("no place for {}", i.name));
            let s = t.sample(p.x, p.z);
            assert!(s.water.is_none() && s.h > 2.0, "{}: place in water or at {:.1} m", i.name, s.h);
            assert_eq!(t.place_name(p.x, p.z).0, i.name);
            assert_eq!(s.region, i.region);
            // well out from it, the open sea
            let far = t.sample(cx + i.r * S * 2.5, cz);
            assert!(far.water.is_some() && far.h < -20.0, "{}: {:.0} m out past it", i.name, far.h);
        }
        let by = |k: Kind| isles.iter().find(|i| i.kind == k).unwrap();
        let mid_h = |k: Kind| {
            let i = by(k);
            (t.sample(i.x * S, i.z * S), t.height(i.x * S, i.z * S))
        };
        // Ember Isle: a tall cone with lava glowing in its crater
        let (s, _) = mid_h(Kind::Ember);
        assert!(s.glow > 0.5, "Ember Isle's crater glows: {}", s.glow);
        let e = by(Kind::Ember);
        let shoulder = t.height(e.x * S + e.r * S * 0.08, e.z * S);
        assert!(shoulder > 2_000.0 * S, "Ember Isle's cone: {shoulder:.0} m");
        // Hammerfall and Sunreef: a lagoon in the middle
        for k in [Kind::Crater, Kind::Atoll] {
            let (s, h) = mid_h(k);
            assert!(s.water == Some(0.0) && h < -2.0, "{}'s lagoon: {h:.1} m", by(k).name);
        }
        // Sunreef is low; Frostholm and Mistwood are high
        let top = |k: Kind| {
            let i = by(k);
            let mut m = f64::MIN;
            for a in 0..36 {
                for f in [0.2, 0.4, 0.6, 0.8] {
                    let an = a as f64 / 36.0 * std::f64::consts::TAU;
                    m = m.max(t.height(i.x * S + an.cos() * i.r * S * f, i.z * S + an.sin() * i.r * S * f));
                }
            }
            m
        };
        assert!(top(Kind::Atoll) < 60.0, "Sunreef {:.0} m", top(Kind::Atoll));
        // tall enough to stand out from the sea (made taller after the quarter size left them low)
        assert!(top(Kind::Frost) > 1_200.0 && top(Kind::Mist) > 1_100.0, "Frostholm {:.0} m, Mistwood {:.0} m", top(Kind::Frost), top(Kind::Mist));
        // Hammerfall's ring: cliffs a few hundred metres high, steep on the way up from the sea
        let h = by(Kind::Crater);
        let (mut rim, mut climb) = (f64::MIN, 0.0f64);
        let a = 0.6 + std::f64::consts::PI; // across from the gap to the sea
        let mut prev = None;
        for k in 0..400 {
            let d = h.r * S * (0.3 + 1.0 * k as f64 / 400.0);
            let g = t.height(h.x * S + a.cos() * d, h.z * S + a.sin() * d);
            rim = rim.max(g);
            if let Some(p) = prev {
                climb = climb.max((p - g) / (h.r * S / 400.0));
            }
            prev = Some(g);
        }
        assert!(rim > 400.0 && climb > 0.8, "Hammerfall's rim {rim:.0} m, steepest {climb:.2}");
        // Frostholm: snow on its upper slopes, little green
        let f = by(Kind::Frost);
        let (mut land, mut white) = (0, 0);
        for a in 0..72 {
            for k in 1..10 {
                let an = a as f64 / 72.0 * std::f64::consts::TAU;
                let s = t.sample(f.x * S + an.cos() * f.r * S * k as f64 / 10.0, f.z * S + an.sin() * f.r * S * k as f64 / 10.0);
                if s.water.is_none() && s.h > 2.0 {
                    land += 1;
                    white += (s.col.iter().all(|&c| c > 0.75)) as i32;
                }
            }
        }
        assert!(white * 8 > land, "Frostholm's snow: {white} of {land}");
        // Frostholm's sea stacks stand out of the water
        let f = by(Kind::Frost);
        assert!(!f.stacks.is_empty());
        let standing = f.stacks.iter().filter(|&&(sx, sz, _, _)| t.height((f.x + sx) * S, (f.z + sz) * S) > 10.0).count();
        assert!(standing >= f.stacks.len() / 2, "{standing} of {} stacks stand", f.stacks.len());
    }

    #[test]
    fn far_chunks_over_an_island_are_not_open_sea() {
        let t = Terrain::new();
        let i = &t.full().isles.list[2];
        let (cx, cz) = (i.x * S, i.z * S);
        let keys = lod::select([cx, 2_000.0, cz], 2_000.0);
        let over = keys.iter().filter(|k| k.distance_to(cx, cz) == 0.0).collect::<Vec<_>>();
        assert!(!over.is_empty() && over.iter().all(|k| !k.ocean_only()));
        // and one far from any land is
        let k = lod::select([cx, 2_000.0, cz], 2_000.0).into_iter().find(|k| k.distance_to(cx, cz) > 400_000.0 && k.distance_to(0.0, 0.0) > LAND_R + 1.0);
        if let Some(k) = k {
            assert!(k.ocean_only() || crate::worldgen::isles::ISLE_SPOTS.iter().any(|&(x, z, r)| k.distance_to(x * S, z * S) <= r * S));
        }
    }

    /// Prints each island's top and how much of its land is snow, bare rock or green (run with --nocapture).
    #[test]
    #[ignore]
    fn isle_look() {
        let t = Terrain::new();
        for i in &t.full().isles.list {
            let (cx, cz, r) = (i.x * S, i.z * S, i.r * S * 1.3);
            let (mut n, mut top, mut snow, mut rock, mut green, mut steep) = (0, f64::MIN, 0, 0, 0, 0);
            let step = 150.0;
            let mut z = -r;
            while z < r {
                let mut x = -r;
                while x < r {
                    let s = t.sample(cx + x, cz + z);
                    if s.water.is_none() && s.h > 2.0 {
                        n += 1;
                        top = top.max(s.h);
                        let [cr, cg, cb] = s.col;
                        if cr > 0.75 && cg > 0.75 && cb > 0.75 {
                            snow += 1;
                        } else if cg > cr * 1.08 && cg > cb * 1.08 {
                            green += 1;
                        } else {
                            rock += 1;
                        }
                        let h2 = t.height(cx + x + 30.0, cz + z);
                        if ((h2 - s.h) / 30.0).abs() > 0.6 {
                            steep += 1;
                        }
                    }
                    x += step;
                }
                z += step;
            }
            // a top-down picture: ground colour with light from the north-west
            let px = 300usize;
            let mut img = Vec::with_capacity(px * px * 3);
            for j in 0..px {
                for k in 0..px {
                    let (x, z) = (cx - r + 2.0 * r * k as f64 / px as f64, cz - r + 2.0 * r * j as f64 / px as f64);
                    let s = t.sample(x, z);
                    let d = 2.0 * r / px as f64;
                    let (hx, hz) = (t.height(x + d, z) - t.height(x - d, z), t.height(x, z + d) - t.height(x, z - d));
                    let shade = if s.water.is_some() { 1.0 } else { (1.0 - (hx + hz) / (2.0 * d) * 1.5).clamp(0.35, 1.4) };
                    for c in s.col {
                        img.push(((c as f64) * shade * 255.0).clamp(0.0, 255.0) as u8);
                    }
                }
            }
            let mut f = format!("P6 {px} {px} 255\n").into_bytes();
            f.extend(img);
            std::fs::write(format!("/tmp/isle-{}.ppm", i.name.replace(' ', "-")), f).unwrap();
            let p = |k: i32| 100.0 * k as f64 / n.max(1) as f64;
            println!("{:<11} top {:>5.0} m  land {:>6.0} km²  snow {:>3.0}%  rock {:>3.0}%  green {:>3.0}%  steep {:>3.0}%", i.name, top, n as f64 * step * step / 1e6, p(snow), p(rock), p(green), p(steep));
        }
    }
}
