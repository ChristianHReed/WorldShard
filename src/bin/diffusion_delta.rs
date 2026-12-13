//! Turns Terrain Diffusion's ground (`tools/diffusion/out/base.i16`, from `tools/diffusion/generate.py`) into the
//! delta the generator adds to its noise ground (`data/base-delta.bin`, read by `src/worldgen/basemap.rs`): for
//! each cell, the learned ground minus the noise ground averaged over the cell, in full-size metres. On the sea it
//! is 0, so the coast stays the island's own.
//!
//! Each region keeps its own character: the difference is scaled and capped by region (`GAIN`, `CAP`), so the
//! learned ground reshapes the North's mountains freely but only rolls the grasslands and fields a little, and
//! leaves the Northwest's wetland flat (first pass).
use worldshard::worldgen::basemap::BaseDelta;
use worldshard::world::{Terrain, S};

/// Reads a number from a flat JSON object (enough for base.json).
fn num(json: &str, key: &str) -> f64 {
    let k = format!("\"{key}\"");
    let at = json.find(&k).unwrap_or_else(|| panic!("{key} missing from base.json")) + k.len();
    let rest = json[at..].trim_start().trim_start_matches(':').trim_start();
    let end = rest.find([',', '}', '\n']).unwrap_or(rest.len());
    rest[..end].trim().parse().unwrap_or_else(|_| panic!("{key} is not a number"))
}

/// How much of the learned difference each region takes (North, Northeast, Southeast, South, Southwest,
/// Northwest), and the most it can move the ground there (full-size metres; approached smoothly). First pass,
/// from each region's own relief: rugged mountains, mesas and dunes, soft hills and fields, steep wooded hills,
/// plains with domes, low wetland.
const GAIN: [f64; 6] = [0.6, 0.25, 0.1, 0.3, 0.1, 0.0];
const CAP: [f64; 6] = [2500.0, 500.0, 150.0, 600.0, 150.0, 1.0];

/// The difference as a region takes it: scaled, then capped smoothly.
fn shaped(d: f64, w: &[f64; 6]) -> f64 {
    (0..6).map(|k| w[k] * CAP[k] * (GAIN[k] * d / CAP[k]).tanh()).sum()
}

fn main() -> std::io::Result<()> {
    let dir = std::env::args().nth(1).unwrap_or_else(|| "tools/diffusion/out".into());
    let out = std::env::args().nth(2).unwrap_or_else(|| "data/base-delta.bin".into());
    let json = std::fs::read_to_string(format!("{dir}/base.json"))?;
    let (w, h) = (num(&json, "width") as usize, num(&json, "height") as usize);
    let mpp = num(&json, "metres_per_px");
    let (ox, oz) = (num(&json, "origin_x"), num(&json, "origin_z"));
    let raw = std::fs::read(format!("{dir}/base.i16"))?;
    assert_eq!(raw.len(), w * h * 2, "base.i16 is not {w} x {h}");
    let base: Vec<f64> = raw.chunks_exact(2).map(|c| i16::from_le_bytes([c[0], c[1]]) as f64).collect();

    let t = Terrain::new();
    let full = t.full();
    // two learned pixels a cell, in full-size metres
    const K: usize = 2;
    let (cw, ch) = (w / K, h / K);
    let cell = mpp * K as f64 / S;
    let (fox, foz) = (ox / S, oz / S);
    let mut data = Vec::with_capacity(cw * ch);
    let (mut lo, mut hi, mut land) = (f64::MAX, f64::MIN, 0usize);
    for j in 0..ch {
        for i in 0..cw {
            let mut learned = 0.0;
            for b in 0..K {
                for a in 0..K {
                    learned += base[(j * K + b) * w + i * K + a];
                }
            }
            let learned = learned / (K * K) as f64 / S;
            let (x0, z0) = (fox + i as f64 * cell, foz + j as f64 * cell);
            let mut noise = 0.0;
            let mut on_land = 0;
            const N: usize = 4;
            for b in 0..N {
                for a in 0..N {
                    let (x, z) = (x0 + (a as f64 + 0.5) / N as f64 * cell, z0 + (b as f64 + 0.5) / N as f64 * cell);
                    noise += full.noise_base(x, z);
                    on_land += (full.land_at_world(x, z)) as usize;
                }
            }
            let noise = noise / (N * N) as f64;
            let w = full.region_mix_soft(x0 + cell * 0.5, z0 + cell * 0.5);
            let d = if on_land == N * N { shaped((learned - noise).clamp(-12_000.0, 12_000.0), &w) } else { 0.0 };
            if on_land == N * N {
                land += 1;
                lo = lo.min(d);
                hi = hi.max(d);
            }
            data.push(d.round() as i16);
        }
    }
    std::fs::write(&out, BaseDelta::to_bytes(cw, ch, cell, fox, foz, &data))?;
    eprintln!("{out}: {cw} x {ch} cells of {:.0} m (full size), {land} on land, delta {lo:.0} to {hi:.0} m", cell);
    Ok(())
}
