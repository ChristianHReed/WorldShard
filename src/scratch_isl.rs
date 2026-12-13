#[cfg(test)]
mod t {
    use crate::world::*;
    #[test]
    #[ignore]
    fn render_isles() {
        let t = Terrain::new();
        for i in &t.full().isles.list {
            let (cx, cz, r) = (i.x * S, i.z * S, i.r * S);
            const N: usize = 360;
            let half = r * 1.6;
            let step = 2.0 * half / N as f64;
            let mut img = format!("P6\n{N} {N}\n255\n").into_bytes();
            let (mut hmax, mut land) = (f64::MIN, 0usize);
            for j in 0..N {
                for k in 0..N {
                    let (x, z) = (cx - half + k as f64 * step, cz - half + j as f64 * step);
                    let s = t.sample(x, z);
                    let hx = t.height(x + step, z);
                    let water = s.water.map_or(false, |w| s.h < w);
                    let shade = if water { 1.0 } else { (1.0 - (hx - s.h) / (step * 0.8)).clamp(0.5, 1.4) as f32 };
                    let c = if water { let d = ((s.water.unwrap() - s.h) / 60.0).clamp(0.0, 1.0) as f32; [0.4 - 0.3 * d, 0.75 - 0.45 * d, 0.8 - 0.3 * d] } else { s.col };
                    for ch in 0..3 { img.push(((c[ch] * shade + s.glow * [1.0, 0.4, 0.1][ch]).clamp(0.0, 1.0) * 255.0) as u8); }
                    if !water { land += 1; hmax = hmax.max(s.h); }
                }
            }
            std::fs::write(format!("/tmp/isl/r-{}.ppm", i.name.replace(' ', "-")), img).unwrap();
            println!("{}: highest {:.0} m, land {:.0} km², place name at middle {:?}", i.name, hmax, land as f64 * step * step / 1e6, t.place_name(cx, cz));
        }
    }
}
