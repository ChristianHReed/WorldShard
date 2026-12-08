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
