//! Places you can fast-travel to, and the island map drawn for the
//! in-game map screen.

use crate::meshgen::spawn_point;
use crate::worldgen::island::{pol, REGIONS};
use crate::world::{Terrain, S};

/// A named place on the map.
#[derive(Clone, Debug)]
pub struct Place {
    pub name: String,
    pub sub: String,
    pub x: f64,
    pub z: f64,
}

/// The places list: the start, each region, and the two giants' summits.
pub fn places(t: &Terrain) -> Vec<Place> {
    let mut out = Vec::new();
    let (sx, sz) = spawn_point();
    out.push(Place { name: "Start".into(), sub: "Southwest grasslands, facing the peaks".into(), x: sx, z: sz });
    for (k, g) in REGIONS.iter().enumerate() {
        if let Some((x, z)) = region_spot(t, k, g.centre) {
            out.push(Place { name: g.name.into(), sub: g.desc.into(), x, z });
        }
    }
    out.push(Place { name: "Mount Everest".into(), sub: "The summit".into(), x: t.everest.0, z: t.everest.1 });
    let (hx, hz) = helens_rim(t);
    out.push(Place { name: "Mount St. Helens".into(), sub: "The crater rim".into(), x: hx, z: hz });
    let (bx, bz) = t.bridge.from_deck(0.0, 0.0);
    out.push(Place { name: "The Bridge City".into(), sub: "Midway across the Great Canyon".into(), x: bx, z: bz });
    // landmarks
    let o = &t.outpost;
    out.push(Place { name: "Ruined Outpost".into(), sub: "Before the gate, on the bridge's Southeast approach".into(), x: o.x + o.facing.0 * 62.0, z: o.z + o.facing.1 * 62.0 });
    if let Some(tr) = &t.terraces {
        // beside the first waterfall's lip, on the step above it
        let f = &tr.falls[0];
        let (sx, sz) = (-f.dir.1, f.dir.0);
        out.push(Place { name: "The Terrace Lakes".into(), sub: "At the top of the first waterfall".into(), x: f.lip.0 - f.dir.0 * 25.0 + sx * 70.0, z: f.lip.1 - f.dir.1 * 25.0 + sz * 70.0 });
    }
    if let Some((x, z)) = needles_spot(t) {
        out.push(Place { name: "The Needles".into(), sub: "Rock spires on an islet off the South coast".into(), x, z });
    }
    if let Some(oa) = t.oases.first() {
        out.push(Place { name: "Oasis".into(), sub: "Water in the Northeast's dune sea".into(), x: oa.x + oa.r * 1.6, z: oa.z });
    }
    if let Some(dm) = t.rock_domes.first() {
        out.push(Place { name: "The Three Sisters".into(), sub: "Three sandstone domes above the grasslands".into(), x: dm.x, z: dm.z });
    }
    if let Some(dm) = t.rock_domes.get(3) {
        out.push(Place { name: "Lone Sentinel".into(), sub: "A lone sandstone dome on the open plain".into(), x: dm.x, z: dm.z });
    }
    if let Some(pf) = &t.plateau_fall {
        // on the plateau beside the spring pool, looking over the lip
        let f = &pf.fall;
        let (sx, sz) = (-f.dir.1, f.dir.0);
        out.push(Place {
            name: "Plateau Fall".into(),
            sub: "A waterfall off the grassland scarp".into(),
            x: f.lip.0 - f.dir.0 * 30.0 + sx * 40.0,
            z: f.lip.1 - f.dir.1 * 30.0 + sz * 40.0,
        });
    } else if let Some(edge) = &t.plateau_edge {
        let lip = ((edge.start.0 + edge.end.0) * 0.5, (edge.start.1 + edge.end.1) * 0.5);
        out.push(Place {
            name: "Plateau Fall".into(),
            sub: "A sharp grassland scarp above the dry creek".into(),
            x: lip.0 - edge.downhill.0 * 160.0,
            z: lip.1 - edge.downhill.1 * 160.0,
        });
    }
    if let Some(b) = &t.seasonal_basin {
        out.push(Place { name: "The Flower Basin".into(), sub: "A seasonal lake in a meadow of wild flowers".into(), x: b.x + b.r * 0.6, z: b.z });
    }
    if let Some(st) = &t.standing_stones {
        out.push(Place { name: "The Standing Stones".into(), sub: "An old ring of stones below the Three Sisters".into(), x: st.x + 30.0, z: st.z + 10.0 });
    }
    if let Some(creek) = t.dry_creeks.first() {
        if let Some(&(x, z)) = creek.points.get(creek.points.len() / 2) {
            out.push(Place { name: "Dry Creek Bend".into(), sub: "Follow the meandering channel toward the coast".into(), x, z });
        }
    }
    for (k, oasis) in t.sinkhole_oases.iter().enumerate() {
        let name = if k == 0 { "Dune Sinkhole" } else { "Badlands Sinkhole" };
        out.push(Place { name: name.into(), sub: "A deep pool ringed by a steep desert hollow".into(), x: oasis.x + oasis.r * 1.4, z: oasis.z });
    }
    if let Some(arch) = &t.natural_arch {
        out.push(Place { name: "The Windcut Arch".into(), sub: "A natural stone bridge above the badlands".into(), x: arch.x, z: arch.z });
    }
    // the islands out in the Rim Sea
    for i in &t.full().isles.list {
        if let Some((x, z)) = isle_spot(t, i) {
            out.push(Place { name: i.name.into(), sub: i.desc.into(), x, z });
        }
    }
    out
}

/// A spot on one of the outer islands: on dry, gentle ground on its side facing the main island (so you look back
/// toward the peaks), a little way in from the shore.
fn isle_spot(t: &Terrain, i: &crate::worldgen::isles::Isle) -> Option<(f64, f64)> {
    let (cx, cz) = (i.x * S, i.z * S);
    let toward = (-cz).atan2(-cx);
    for k in 0..36 {
        // toward the main island first, then turning either way
        let a = toward + (k / 2) as f64 * 0.17 * if k % 2 == 0 { 1.0 } else { -1.0 };
        let rim = i.outline(a) * S;
        for f in [0.8, 0.7, 0.88, 0.6, 0.93] {
            let (x, z) = (cx + a.cos() * rim * f, cz + a.sin() * rim * f);
            let s = t.sample(x, z);
            let steep = (t.height(x + 6.0, z) - t.height(x - 6.0, z)).abs() + (t.height(x, z + 6.0) - t.height(x, z - 6.0)).abs();
            if s.water.is_none() && s.h > 2.0 && s.glow == 0.0 && steep < 4.0 {
                return Some((x, z));
            }
        }
    }
    None
}

/// A spot on the Needles' islet, clear of the spires, looking at them.
fn needles_spot(t: &Terrain) -> Option<(f64, f64)> {
    let c = t.needles.first()?;
    for k in 0..48 {
        let a = k as f64 / 48.0 * std::f64::consts::TAU;
        for d in [2_400.0, 3_200.0, 4_000.0, 1_600.0].map(|d| d * S) {
            let (x, z) = (c.x + a.cos() * d, c.z + a.sin() * d);
            let s = t.sample(x, z);
            if s.water.is_none() && s.h > 2.0 && s.h < 40.0 && t.needles.iter().all(|nd| (x - nd.x).hypot(z - nd.z) > nd.r * 2.5) {
                return Some((x, z));
            }
        }
    }
    None
}

/// A walkable spot well inside a region: along its centre line, on dry
/// land that belongs to it, not too high or steep.
fn region_spot(t: &Terrain, k: usize, centre_deg: f64) -> Option<(f64, f64)> {
    let mut fallback = None;
    for step in 0..40 {
        // from the middle of the region outward, then inward
        let r = if step % 2 == 0 { 210.0 + step as f64 * 4.0 } else { 210.0 - step as f64 * 4.0 };
        for off in [0.0, 6.0, -6.0, 12.0, -12.0] {
            let (mx, my) = pol(centre_deg + off, r);
            let (x, z) = crate::world::to_world(mx, my);
            let s = t.sample(x, z);
            if s.water.is_some() || s.h < 5.0 || s.glow > 0.0 || s.region as usize != k || s.shore < 20_000.0 * S {
                continue;
            }
            let slope = (t.height(x + 20.0, z) - t.height(x - 20.0, z)).abs() + (t.height(x, z + 20.0) - t.height(x, z - 20.0)).abs();
            if s.h < 3_000.0 * S && slope < 12.0 {
                return Some((x, z));
            }
            fallback.get_or_insert((x, z));
        }
    }
    fallback
}

/// The highest point of St. Helens' crater rim.
fn helens_rim(t: &Terrain) -> (f64, f64) {
    let (cx, cz) = t.helens;
    let mut best = (f64::MIN, cx, cz);
    for a in 0..72 {
        let ang = a as f64 / 72.0 * std::f64::consts::TAU;
        for k in 0..12 {
            let d = (4_000.0 + k as f64 * 1_500.0) * S;
            let (x, z) = (cx + ang.cos() * d, cz + ang.sin() * d);
            let h = t.height(x, z);
            if h > best.0 {
                best = (h, x, z);
            }
        }
    }
    (best.1, best.2)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_region_has_a_place_on_dry_land() {
        let t = Terrain::new();
        let ps = places(&t);
        assert_eq!(ps.len(), 1 + REGIONS.len() + 16 + 5, "{:?}", ps.iter().map(|p| &p.name).collect::<Vec<_>>());
        let sisters = ps.iter().find(|p| p.name == "The Three Sisters").unwrap();
        let sentinel = ps.iter().find(|p| p.name == "Lone Sentinel").unwrap();
        let fall = ps.iter().find(|p| p.name == "Plateau Fall").unwrap();
        let creek = ps.iter().find(|p| p.name == "Dry Creek Bend").unwrap();
        let arch = ps.iter().find(|p| p.name == "The Windcut Arch").unwrap();
        assert!(ps.iter().any(|p| p.name == "Dune Sinkhole"));
        assert!(ps.iter().any(|p| p.name == "Badlands Sinkhole"));
        assert_eq!((sisters.x, sisters.z), (t.rock_domes[0].x, t.rock_domes[0].z));
        assert_eq!((sentinel.x, sentinel.z), (t.rock_domes[3].x, t.rock_domes[3].z));
        // beside the spring pool above the lip, on dry ground
        let f = &t.plateau_fall.as_ref().unwrap().fall;
        assert!((fall.x - f.lip.0).hypot(fall.z - f.lip.1) < 80.0);
        let s = t.sample(fall.x, fall.z);
        assert!(s.water.is_none() && s.h > f.top - 3.0, "{:.1} vs top {:.1}", s.h, f.top);
        assert_eq!((creek.x, creek.z), t.dry_creeks[0].points[t.dry_creeks[0].points.len() / 2]);
        assert_eq!((arch.x, arch.z), (t.natural_arch.as_ref().unwrap().x, t.natural_arch.as_ref().unwrap().z));
        for p in &ps[1..1 + REGIONS.len()] {
            let s = t.sample(p.x, p.z);
            assert!(s.water.is_none() && s.h > 0.0, "{} at {:.0},{:.0}", p.name, p.x, p.z);
        }
    }
}
