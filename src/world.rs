//! The world as the game sees it: the generator's world (`worldgen`) at half size (decided 2026-12-08).
//!
//! Every length and height halves: the island is about 1,560 km across (a quarter of the area), Everest stands
//! 110.6 km and St. Helens 31.9 km (12.5 times real), the canyon is about 22 km deep, and the rivers, lakes,
//! landmarks, the Rim Sea and the Cloudwall are half as big. Things built at human scale keep their real size:
//! trees, plants, houses, the ruined fort, the player, and the bridge's deck width (so the Bridge City is half as
//! long, with about half the houses).
//!
//! It is done by looking the generator's full-size world up at twice the distance and halving the heights and
//! distances that come back. The generator itself is unchanged (its tests still check the full-size world), so
//! the half-size world has exactly the same shapes.

use crate::city::Lot;
use crate::worldgen::borders::BridgeSite;
use crate::worldgen::features::{DryCreek, Fall, NaturalArch, Needle, Oasis, Outpost, PlateauEdge, RockDome, SinkholeOasis, TerraceLake, Terraces};
use crate::worldgen::terrain as full;
pub use crate::worldgen::terrain::{Sample, ShadowPeak};

/// The world's scale against the generator's full-size world.
pub const S: f64 = 0.5;
/// One design-map pixel, in metres.
pub const METRES_PER_PX: f64 = full::METRES_PER_PX * S;
/// The Cloudwall's distance from the centre, the invisible barrier before it, and how far land can reach.
pub const CLOUD_R: f64 = full::CLOUD_R * S;
pub const WALL_R: f64 = full::WALL_R * S;
pub const LAND_R: f64 = full::LAND_R * S;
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
    fn half_size_world() {
        let t = Terrain::new();
        // the summits are half as tall, and still exactly where they should be
        let ev = t.height(t.everest.0, t.everest.1);
        assert!((ev - EVEREST_M).abs() < 10.0, "Everest {ev}");
        assert!((EVEREST_M - 110_612.5).abs() < 1.0);
        // the same spot as in the full-size world, at half the distance and half the height
        let (x, z) = (-450_000.0, 260_000.0);
        assert_eq!(t.height(x, z), t.full().height(x * 2.0, z * 2.0) * 0.5);
        let (s, f) = (t.sample(x, z), t.full().sample(x * 2.0, z * 2.0));
        assert_eq!((s.region, s.h, s.shore), (f.region, f.h * 0.5, f.shore * 0.5));
        // the deck keeps its width; the bridge is half as long, and so is its city
        assert_eq!(t.bridge.half_w, t.full().bridge.half_w);
        assert!((t.bridge.half_len - t.full().bridge.half_len * 0.5).abs() < 1e-9);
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
        assert!(n > nf * 0.4 && n < nf * 0.6, "{n} houses (full size {nf})");
        assert!(t.city.iter().all(|l| t.bridge.deck_at(l.x, l.z).is_some()));
        // the island is about 1,560 km across
        assert!((LAND_R - full::LAND_R / 2.0).abs() < 1.0);
        assert!(t.place_name(0.0, CLOUD_R * 0.6).0 == "Rim Sea");
    }
}
