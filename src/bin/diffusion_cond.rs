//! Writes the island as Terrain Diffusion's coarse conditioning map (`tools/diffusion/generate.py` reads it).
//!
//! The grid is in the game's own (half-size) metres, one cell per 23,040 m (the 90 m model's conditioning cell:
//! 256 pixels of 90 m), covering the island and some sea round it. Each cell is the mean ground height over the
//! cell, without the landmarks and the giants (they go back on top of the new ground), clamped to Earth's range.
//!
//! Output: `<dir>/cond.f32` (little-endian f32, rows north to south (z), columns west to east (x)) and
//! `<dir>/cond.json`.
use std::io::Write;
use worldshard::world::{Terrain, LAND_R, S};

/// Metres per conditioning cell (the 90 m model: 256 pixels a cell).
const CELL: f64 = 23_040.0;

fn main() -> std::io::Result<()> {
    let dir = std::env::args().nth(1).unwrap_or_else(|| "tools/diffusion/out".into());
    std::fs::create_dir_all(&dir)?;
    let t = Terrain::new();
    // the island and about 120 km of sea round it, in whole cells, centred on the map's middle
    let n = ((LAND_R + 120_000.0) * 2.0 / CELL).ceil() as usize;
    let origin = -(n as f64) * CELL / 2.0;
    let mut out = Vec::with_capacity(n * n);
    let (mut lo, mut hi) = (f64::MAX, f64::MIN);
    for row in 0..n {
        for col in 0..n {
            let (x0, z0) = (origin + col as f64 * CELL, origin + row as f64 * CELL);
            let mut sum = 0.0;
            const K: usize = 6;
            for a in 0..K {
                for b in 0..K {
                    let (x, z) = (x0 + (a as f64 + 0.5) / K as f64 * CELL, z0 + (b as f64 + 0.5) / K as f64 * CELL);
                    // the regions' ground without its landmarks and giants (they go back on top)
                    sum += t.full().noise_base(x / S, z / S) * S;
                }
            }
            let h = (sum / (K * K) as f64).clamp(-4_000.0, 6_000.0);
            lo = lo.min(h);
            hi = hi.max(h);
            out.push(h as f32);
        }
    }
    let mut f = std::fs::File::create(format!("{dir}/cond.f32"))?;
    for v in &out {
        f.write_all(&v.to_le_bytes())?;
    }
    let json = format!(
        "{{\"cells\": {n}, \"cell_m\": {CELL}, \"origin_x\": {origin}, \"origin_z\": {origin}, \"units\": \"game (half-size) metres\", \"min\": {lo:.1}, \"max\": {hi:.1}}}\n"
    );
    std::fs::write(format!("{dir}/cond.json"), json)?;
    eprintln!("conditioning: {n} x {n} cells of {:.2} km, heights {lo:.0} to {hi:.0} m", CELL / 1000.0);
    Ok(())
}
