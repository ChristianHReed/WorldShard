//! The Terrain Diffusion base (see `tools/diffusion/README.md`): how far the learned ground's large shapes sit
//! above or below the generator's own noise ground, on a coarse grid. The generator adds it to its noise ground,
//! so the land takes the learned ranges, valleys and drainage while keeping each region's own fine detail, and
//! every landmark still goes on top. With no data (an empty file) there is no change.
//!
//! File (`data/base-delta.bin`, made by `cargo run --release --bin diffusion_delta`): the bytes `WSDB`, then
//! little-endian u32 width and height, f64 metres per cell, f64 origin x and z (full-size metres), then
//! width × height i16 metres (full size), rows north to south (z), columns west to east (x).

pub struct BaseDelta {
    w: usize,
    h: usize,
    cell: f64,
    ox: f64,
    oz: f64,
    data: Vec<i16>,
}

const MAGIC: &[u8; 4] = b"WSDB";

impl BaseDelta {
    /// The delta built into the game, if there is one.
    pub fn built_in() -> Option<BaseDelta> {
        BaseDelta::parse(include_bytes!("../../data/base-delta.bin"))
    }

    pub fn parse(b: &[u8]) -> Option<BaseDelta> {
        if b.len() < 36 || &b[0..4] != MAGIC {
            return None;
        }
        let u32_at = |i: usize| u32::from_le_bytes(b[i..i + 4].try_into().unwrap()) as usize;
        let f64_at = |i: usize| f64::from_le_bytes(b[i..i + 8].try_into().unwrap());
        let (w, h) = (u32_at(4), u32_at(8));
        let (cell, ox, oz) = (f64_at(12), f64_at(20), f64_at(28));
        let body = &b[36..];
        if w == 0 || h == 0 || body.len() < w * h * 2 || cell <= 0.0 {
            return None;
        }
        let data = body.chunks_exact(2).take(w * h).map(|c| i16::from_le_bytes([c[0], c[1]])).collect();
        Some(BaseDelta { w, h, cell, ox, oz, data })
    }

    /// Writes the file format above.
    pub fn to_bytes(w: usize, h: usize, cell: f64, ox: f64, oz: f64, data: &[i16]) -> Vec<u8> {
        let mut b = Vec::with_capacity(36 + data.len() * 2);
        b.extend_from_slice(MAGIC);
        b.extend_from_slice(&(w as u32).to_le_bytes());
        b.extend_from_slice(&(h as u32).to_le_bytes());
        for v in [cell, ox, oz] {
            b.extend_from_slice(&v.to_le_bytes());
        }
        for v in data {
            b.extend_from_slice(&v.to_le_bytes());
        }
        b
    }

    /// Metres to add at a full-size world point (bilinear; 0 off the grid).
    pub fn at(&self, wx: f64, wz: f64) -> f64 {
        let fx = (wx - self.ox) / self.cell - 0.5;
        let fz = (wz - self.oz) / self.cell - 0.5;
        if fx < 0.0 || fz < 0.0 || fx >= (self.w - 1) as f64 || fz >= (self.h - 1) as f64 {
            return 0.0;
        }
        let (i, j) = (fx as usize, fz as usize);
        let (tx, tz) = (fx - i as f64, fz - j as f64);
        let v = |i: usize, j: usize| self.data[j * self.w + i] as f64;
        let a = v(i, j) * (1.0 - tx) + v(i + 1, j) * tx;
        let b = v(i, j + 1) * (1.0 - tx) + v(i + 1, j + 1) * tx;
        a * (1.0 - tz) + b * tz
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_back_what_it_writes() {
        let data: Vec<i16> = (0..12).map(|k| k * 10).collect();
        let b = BaseDelta::to_bytes(4, 3, 1000.0, -2000.0, -1500.0, &data);
        let d = BaseDelta::parse(&b).unwrap();
        // cell centres hold their values; between them it blends
        assert!((d.at(-2000.0 + 1500.0, -1500.0 + 500.0) - 10.0).abs() < 1e-9);
        assert!((d.at(-2000.0 + 1000.0, -1500.0 + 1000.0) - (0.0 + 10.0 + 40.0 + 50.0) / 4.0).abs() < 1e-9);
        assert_eq!(d.at(1.0e7, 0.0), 0.0);
        assert!(BaseDelta::parse(&[]).is_none());
    }
}
