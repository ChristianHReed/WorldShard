//! Turns Terrain Diffusion's ground (`tools/diffusion/out/base.i16`, from `tools/diffusion/generate.py`) into the
//! delta the generator adds to its noise ground (`data/base-delta.bin`, read by `src/worldgen/basemap.rs`): for
//! each cell, the learned ground minus the noise ground averaged over the cell, in full-size metres. On the sea it
//! is 0, so the coast stays the island's own.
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
            let d = if on_land == N * N { (learned - noise).clamp(-12_000.0, 12_000.0) } else { 0.0 };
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
