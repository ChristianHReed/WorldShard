//! Times what the first view costs to build (native, release): `cargo run --release --example loadbench`.
use std::time::Instant;
use worldshard::lod;
use worldshard::meshgen::{self, GRASS_CELL, PROP_CELL, DETAIL_CELL};
use worldshard::worldgen::terrain::Terrain;

fn cells(x: f64, z: f64, cell: f64, r: f64) -> Vec<(i64, i64)> {
    let n = (r / cell).ceil() as i64 + 1;
    let (ci, cj) = ((x / cell).floor() as i64, (z / cell).floor() as i64);
    let mut v = Vec::new();
    for j in cj - n..=cj + n {
        for i in ci - n..=ci + n {
            let (cx, cz) = ((i as f64 + 0.5) * cell, (j as f64 + 0.5) * cell);
            if (cx - x).hypot(cz - z) <= r + cell * 0.71 {
                v.push((i, j));
            }
        }
    }
    v
}

fn main() {
    let t0 = Instant::now();
    let t = Terrain::new();
    println!("terrain made: {:.0} ms", t0.elapsed().as_secs_f64() * 1e3);
    if std::env::args().any(|a| a == "beach") {
        // land a few metres from the open sea, near the Southwest beach scene, facing the sea
        let (bx, bz) = (-1218486.0, 1022431.0);
        let mut best = None;
        for r in 0..200 {
            for a in 0..32 {
                let ang = a as f64 / 32.0 * std::f64::consts::TAU;
                let (x, z) = (bx + ang.cos() * r as f64 * 10.0, bz + ang.sin() * r as f64 * 10.0);
                let s = t.sample(x, z);
                if s.water.is_none() && s.h > 0.3 && s.h < 1.5 && !s.river {
                    // the sea within 12 m, in some direction
                    for b in 0..16 {
                        let bb = b as f64 / 16.0 * std::f64::consts::TAU;
                        let (sx, sz) = (x + bb.sin() * 10.0, z - bb.cos() * 10.0);
                        let s2 = t.sample(sx, sz);
                        if s2.water == Some(0.0) && !s2.river && meshgen::drawn_height(&t, sx, sz) < -0.6 {
                            best = Some((x, z, bb, s.h));
                            break;
                        }
                    }
                }
                if best.is_some() { break; }
            }
            if best.is_some() { break; }
        }
        println!("beach spot: {best:?}");
        return;
    }
    if std::env::args().any(|a| a == "costs") {
        let (x, z) = meshgen::spawn_point();
        let a = Instant::now();
        let mut acc = 0.0;
        for i in 0..10000 { acc += t.height(x + i as f64 * 0.5, z); }
        let h = a.elapsed().as_secs_f64() * 1e6 / 10000.0;
        let a = Instant::now();
        for i in 0..10000 { acc += t.sample(x + i as f64 * 0.5, z).h; }
        let s = a.elapsed().as_secs_f64() * 1e6 / 10000.0;
        let a = Instant::now();
        for i in 0..10000 { acc += meshgen::drawn_height(&t, x + i as f64 * 0.5, z); }
        let d = a.elapsed().as_secs_f64() * 1e6 / 10000.0;
        println!("height {h:.1} us, sample {s:.1} us, drawn_height {d:.1} us ({acc:.0})");
        return;
    }
    if std::env::args().any(|a| a == "water") {
        use worldshard::fluid::{self, Spec, Zone, Waves};
        // a beach, a river and lava (found by searching the terrain), each with a zone of 96 columns (48 m)
        let find = |want: &dyn Fn(&worldshard::worldgen::terrain::Sample) -> bool| {
            for r in 0..4000 {
                let a = r as f64 * 2.399;
                let d = 3000.0 + r as f64 * 350.0;
                let (x, z) = (a.cos() * d, a.sin() * d);
                if want(&t.sample(x, z)) { return Some((x, z)); }
            }
            None
        };
        let spots = [
            ("beach", Some((-1218496.0, 1022480.0))),
            ("river", Some((-1058754.0, 33900.0))),
            ("lava", find(&|s| s.glow > 0.5)),
        ];
        for (name, spot) in spots {
            let Some((x, z)) = spot else { println!("{name}: none found"); continue };
            let g = meshgen::drawn_height(&t, x, z);
            let a = Instant::now();
            let spec = Spec::around(x, z, g.max(0.0), 96, 4.0, 8.0);
            let sm = fluid::Sampler::new(&t, spec.x0 - 24.0, spec.z0 - 24.0, 96.0);
            let sampled = a.elapsed().as_secs_f64() * 1e3;
            let cols = fluid::columns(&sm, &spec, &|_, _| None);
            let sea = cols.iter().filter(|c| c.sea).count();
            let mut zone = Zone::new(spec, cols);
            let made = a.elapsed().as_secs_f64() * 1e3;
            let a = Instant::now();
            let (sx, sz) = (spec.x0, spec.z0);
            let wv = Waves::new(97, 1.0, -24.0, -24.0, |lx, lz| sm.sea_depth(sx + lx, sz + lz));
            let wet = (0..97 * 97).filter(|&c| wv.wet(c % 97, c / 97)).count();
            if wet > 0 { zone.waves = Some(wv); }
            let wm = a.elapsed().as_secs_f64() * 1e3;
            println!("   sampled {sampled:.1} ms, zone {made:.1} ms, waves {wm:.1} ms ({wet} wet nodes)");
            // stir it: dig a 4 x 4 m hole in the middle
            for k in 40..48 { for i in 40..48 { let g = zone.col(i, k).ground; zone.set_ground(i, k, g - 1.5); } }
            let a = Instant::now();
            for _ in 0..60 { zone.step(1.0 / 60.0); }
            let ms = a.elapsed().as_secs_f64() * 1e3 / 60.0;
            println!("   touched {} columns", zone.touched.len());
            let a = Instant::now();
            let m = zone.water_mesh();
            let l = zone.lava_mesh();
            let mesh = a.elapsed().as_secs_f64() * 1e3;
            println!("{name} at ({x:.0}, {z:.0}): zone made {made:.0} ms ({sea} sea columns); a frame {ms:.2} ms ({} water cells, {} active; {} lava, {} active); meshes {mesh:.1} ms, {} + {} verts", zone.water.lvl.len(), zone.water.active.len(), zone.lava.lvl.len(), zone.lava.active.len(), m.len() / 7, l.len() / 7);
        }
        return;
    }
    if std::env::args().any(|a| a == "places") {
        use worldshard::tiles::{self, Eye, Horizon, Tops};
        let mut tops = Tops::default();
        for p in worldshard::places::places(&t) {
            let y = meshgen::ground_under(&t, p.x, p.z, 1e9) + 1.7;
            let mut line = format!("{:28}", p.name);
            for yaw in [0.0, 2.1, 4.2] {
                let eye = Eye { x: p.x, y, z: p.z, above: 1.7, yaw, half_fov: 0.9 }.settled();
                let a = Instant::now();
                let h = Horizon::new(&t, [eye.x, eye.y, eye.z], 400_000.0);
                let hm = a.elapsed().as_secs_f64() * 1e3;
                let a = Instant::now();
                let (with, nv) = tiles::select(&t, &eye, 0.8, lod::DEFAULT_VIEW, Some(&h), &mut tops);
                let sm = a.elapsed().as_secs_f64() * 1e3;
                let (without, _) = tiles::select(&t, &eye, 0.8, lod::DEFAULT_VIEW, None, &mut tops);
                let old = lod::select_kv([eye.x, eye.y, eye.z], 1.7, 0.8, lod::DEFAULT_VIEW);
                line += &format!(" | {}->{}->{} ({nv} in view; horizon {hm:.0} ms, select {sm:.0} ms)", old.len(), without.len(), with.len());
            }
            println!("{line}");
        }
        return;
    }
    let (x, z) = meshgen::spawn_point();
    let y = meshgen::ground_under(&t, x, z, 1e9) + 1.7;
    for (name, k, view, pr, dr, gr) in [("full", 1.0, lod::DEFAULT_VIEW, 520.0, 44.0, 56.0), ("phone", 0.8, lod::DEFAULT_VIEW, 320.0, 30.0, 40.0), ("lite", 0.6, 2_600_000.0, 200.0, 0.0, 0.0)] {
        let s = Instant::now();
        let keys = lod::select_kv([x, y, z], 1.7, k, view);
        let sel = s.elapsed().as_secs_f64() * 1e3;
        let s = Instant::now();
        let (mut tris, mut fine, mut fine_ms) = (0usize, 0usize, 0.0);
        for key in &keys {
            let a = Instant::now();
            let c = meshgen::build_chunk(&t, *key);
            if key.level == lod::MAX_LEVEL { fine += 1; fine_ms += a.elapsed().as_secs_f64() * 1e3; }
            tris += c.terrain.map_or(0, |m| m.triangle_count()) + c.water.map_or(0, |m| m.triangle_count());
        }
        let chunks = s.elapsed().as_secs_f64() * 1e3;
        let s = Instant::now();
        let pc = cells(x, z, PROP_CELL, pr);
        let np: usize = pc.iter().map(|&(i, j)| meshgen::prop_placements(&t, i, j).len()).sum();
        let props = s.elapsed().as_secs_f64() * 1e3;
        let s = Instant::now();
        let dc = cells(x, z, DETAIL_CELL, dr);
        let nd: usize = dc.iter().map(|&(i, j)| meshgen::detail_placements(&t, i, j).len()).sum();
        let detail = s.elapsed().as_secs_f64() * 1e3;
        let s = Instant::now();
        let gc = cells(x, z, GRASS_CELL, gr);
        let ng: usize = gc.iter().filter_map(|&(i, j)| meshgen::grass_cell(&t, i, j)).map(|m| m.triangle_count()).sum();
        let grass = s.elapsed().as_secs_f64() * 1e3;
        println!("{name}: select {sel:.1} ms; {} chunks ({fine} finest, {fine_ms:.0} ms of it) {chunks:.0} ms, {tris} tris; props {} cells {np} things {props:.0} ms; detail {} cells {nd} {detail:.0} ms; grass {} cells {ng} tris {grass:.0} ms", keys.len(), pc.len(), dc.len(), gc.len());
        if name == "phone" {
            for l in 0..=lod::MAX_LEVEL {
                let ks: Vec<_> = keys.iter().filter(|k| k.level == l).collect();
                if ks.is_empty() { continue; }
                let a = Instant::now();
                let (mut tt, mut tw, mut sea) = (0, 0, 0);
                for k in &ks { let c = meshgen::build_chunk(&t, **k); tt += c.terrain.as_ref().map_or(0, |m| m.triangle_count()); tw += c.water.as_ref().map_or(0, |m| m.triangle_count()); if c.terrain.is_none() { sea += 1; } }
                println!("   level {l:2} ({:>9.0} m): {:3} chunks, {sea:3} sea only, {tt:6} land tris, {tw:6} water tris, {:5.0} ms", ks[0].size(), ks.len(), a.elapsed().as_secs_f64() * 1e3);
            }
        }
    }
}

#[allow(dead_code)]
fn places_check() {}
