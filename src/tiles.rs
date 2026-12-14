//! Tiled loading (first pass, 2026-12-08).
//!
//! The world is cut into 200 m tiles (the finest terrain chunk, and the voxel ground's tiles). What gets loaded is worked out again only when
//! the player crosses into another tile, turns past a step or climbs past a step (a [`Stamp`]), not every frame,
//! and always from the middle of the player's tile, so the choice stays the same while they walk about in it.
//!
//! Full detail goes only where it can be seen:
//! - the tiles around the player are always finest (they are walked on);
//! - land in front of the player is detailed as before;
//! - land behind the player, or hidden behind nearer ground (the [`Horizon`]), is drawn coarser, so it costs far
//!   less to build and draw. It is still there, so turning round or climbing never shows a hole: it is refined
//!   as it comes into view, while the coarse land stays up until the detailed land is ready.
//!
//! What is in view is built first, so the game can show the world as soon as that is done.

use std::collections::HashMap;
use std::f64::consts::{PI, TAU};

use crate::lod::{self, NodeKey, MAX_LEVEL};
use crate::world::Terrain;

/// A tile's side, in metres: the finest terrain chunk.
pub const TILE: f64 = crate::voxground::TILE;
/// Land nearer than this (from the middle of the player's tile) is always as detailed as in front.
pub const ALWAYS_NEAR: f64 = 2.0 * TILE;
/// How much closer land behind the player has to be before it splits into finer chunks.
pub const BEHIND: f64 = 0.3;
/// The same for land hidden behind nearer ground.
pub const HIDDEN: f64 = 0.3;
/// The view is worked out again every time the player turns this far.
pub const TURN_STEP: f64 = PI / 8.0;
/// ... or climbs or drops this far.
pub const CLIMB_STEP: f64 = 24.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Tile {
    pub ix: i64,
    pub iz: i64,
}

impl Tile {
    pub fn at(x: f64, z: f64) -> Tile {
        Tile { ix: (x / TILE).floor() as i64, iz: (z / TILE).floor() as i64 }
    }
    pub fn centre(&self) -> (f64, f64) {
        ((self.ix as f64 + 0.5) * TILE, (self.iz as f64 + 0.5) * TILE)
    }
}

/// When the loaded set has to be worked out again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stamp {
    pub tile: Tile,
    pub turn: i64,
    pub climb: i64,
    pub flight: i64,
}

/// Where the player looks from: `yaw` as the game keeps it (forward is (sin yaw, -cos yaw)), `half_fov` the
/// horizontal half-angle of the view in radians.
#[derive(Clone, Copy, Debug)]
pub struct Eye {
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub above: f64,
    pub yaw: f64,
    pub half_fov: f64,
}

impl Eye {
    pub fn stamp(&self) -> Stamp {
        // flying: a step for every doubling of the height over the ground
        let flight = if self.above > 40.0 { (self.above / 40.0).log2().floor() as i64 + 1 } else { 0 };
        Stamp {
            tile: Tile::at(self.x, self.z),
            turn: (self.yaw.rem_euclid(TAU) / TURN_STEP).round() as i64 % (TAU / TURN_STEP).round() as i64,
            climb: (self.y / CLIMB_STEP).floor() as i64,
            flight,
        }
    }
    /// The eye moved to the middle of its tile and its turn step, so everything worked out from it stays the
    /// same until the stamp changes.
    pub fn settled(&self) -> Eye {
        let s = self.stamp();
        let (x, z) = s.tile.centre();
        Eye { x, z, yaw: s.turn as f64 * TURN_STEP, ..*self }
    }
    fn angle_to(&self, x: f64, z: f64) -> f64 {
        // the same sense as yaw: forward is (sin a, -cos a)
        (x - self.x).atan2(self.z - z)
    }
    /// The range of directions a square covers seen from the eye, as (centre, half width), or None when the eye
    /// is inside it or right next to it.
    fn span(&self, k: &NodeKey) -> Option<(f64, f64)> {
        let (x0, z0) = k.corner();
        self.span_of(x0, z0, k.size())
    }
    fn span_of(&self, x0: f64, z0: f64, s: f64) -> Option<(f64, f64)> {
        let dx = (x0 - self.x).max(self.x - (x0 + s)).max(0.0);
        let dz = (z0 - self.z).max(self.z - (z0 + s)).max(0.0);
        if dx.hypot(dz) < 0.25 * s.min(TILE) + 1.0 {
            return None;
        }
        let mid = self.angle_to(x0 + s / 2.0, z0 + s / 2.0);
        let mut w: f64 = 0.0;
        for (x, z) in [(x0, z0), (x0 + s, z0), (x0, z0 + s), (x0 + s, z0 + s)] {
            w = w.max(wrap(self.angle_to(x, z) - mid).abs());
        }
        Some((mid, w))
    }
    /// Is any of the square within the view (plus `margin` radians each side)?
    pub fn sees(&self, k: &NodeKey, margin: f64) -> bool {
        let (x0, z0) = k.corner();
        self.sees_square(x0, z0, k.size(), margin)
    }
    /// The same for any square: corner (x0, z0) and side `s`.
    pub fn sees_square(&self, x0: f64, z0: f64, s: f64, margin: f64) -> bool {
        match self.span_of(x0, z0, s) {
            None => true,
            Some((mid, w)) => wrap(mid - self.yaw).abs() <= self.half_fov + margin + w,
        }
    }
}

/// An angle brought into -PI..PI.
fn wrap(a: f64) -> f64 {
    let a = a.rem_euclid(TAU);
    if a > PI {
        a - TAU
    } else {
        a
    }
}

/// How high the ground rises over a square, roughly (sampled on a 5 x 5 grid, plus a margin). Used only to
/// decide how detailed to draw it, so a wrong guess costs detail, never a hole.
pub fn top_of(t: &Terrain, k: &NodeKey) -> f64 {
    let (x0, z0) = k.corner();
    let s = k.size();
    let mut top = f64::MIN;
    for j in 0..5 {
        for i in 0..5 {
            top = top.max(t.height(x0 + s * i as f64 / 4.0, z0 + s * j as f64 / 4.0));
        }
    }
    top.max(0.0) + 0.04 * s + 10.0
}

/// The ground around the eye, as the steepest slope (rise over distance) seen so far in each direction, out to
/// each of a series of distances.
pub struct Horizon {
    eye: [f64; 3],
    bins: usize,
    dists: Vec<f64>,
    /// `bins` rows of `dists.len()` running maxima
    slope: Vec<f32>,
    /// directions worked out so far
    filled: usize,
}

impl Horizon {
    pub const BINS: usize = 96;

    /// Works the whole horizon out at once.
    pub fn new(t: &Terrain, eye: [f64; 3], reach: f64) -> Horizon {
        let mut h = Horizon::start(eye, reach);
        h.fill(t, Self::BINS);
        h
    }

    /// An empty horizon, to be filled a few directions a frame with [`Horizon::fill`] (so a new one never
    /// holds up a frame).
    pub fn start(eye: [f64; 3], reach: f64) -> Horizon {
        let mut dists = Vec::new();
        let mut d = 48.0;
        while d < reach {
            dists.push(d);
            d *= 1.22;
        }
        let slope = vec![f32::MIN; Self::BINS * dists.len()];
        Horizon { eye, bins: Self::BINS, dists, slope, filled: 0 }
    }

    /// Works out up to `n` more directions; true once all are done.
    pub fn fill(&mut self, t: &Terrain, n: usize) -> bool {
        let eye = self.eye;
        let nd = self.dists.len();
        let end = (self.filled + n).min(self.bins);
        for b in self.filled..end {
            let a = (b as f64 + 0.5) / self.bins as f64 * TAU;
            let (dx, dz) = (a.sin(), -a.cos());
            let mut m = f64::MIN;
            for i in 0..nd {
                let d = self.dists[i];
                let h = t.height(eye[0] + dx * d, eye[2] + dz * d).max(0.0);
                m = m.max((h - eye[1]) / d);
                self.slope[b * nd + i] = m as f32;
            }
        }
        self.filled = end;
        self.done()
    }

    pub fn done(&self) -> bool {
        self.filled >= self.bins
    }

    pub fn eye(&self) -> [f64; 3] {
        self.eye
    }

    /// The steepest ground in bin `b` nearer than `d`.
    fn block(&self, b: usize, d: f64) -> f64 {
        let n = self.dists.partition_point(|&x| x < d);
        if n == 0 {
            return f64::MIN;
        }
        self.slope[b * self.dists.len() + n - 1] as f64
    }

    /// True when all of the square, up to `top`, is below the ground in front of it in every direction it covers.
    pub fn hides(&self, k: &NodeKey, top: f64) -> bool {
        let e = Eye { x: self.eye[0], y: self.eye[1], z: self.eye[2], above: 0.0, yaw: 0.0, half_fov: 0.0 };
        let Some((mid, w)) = e.span(k) else { return false };
        let dn = k.distance_to(self.eye[0], self.eye[2]);
        if dn < ALWAYS_NEAR {
            return false;
        }
        let need = (top - self.eye[1]) / dn;
        // only ground clearly in front of the square can hide it
        let front = dn * 0.85;
        let per = TAU / self.bins as f64;
        let (a0, a1) = (mid - w, mid + w);
        let (b0, b1) = ((a0 / per).floor() as i64, (a1 / per).floor() as i64);
        for b in b0..=b1 {
            let b = b.rem_euclid(self.bins as i64) as usize;
            if need >= self.block(b, front) {
                return false;
            }
        }
        true
    }
}

/// What has been worked out about squares that doesn't change: how high the ground rises over them.
#[derive(Default)]
pub struct Tops(HashMap<NodeKey, f32>);

impl Tops {
    pub fn get(&mut self, t: &Terrain, k: &NodeKey) -> f64 {
        if self.0.len() > 20_000 {
            self.0.clear();
        }
        *self.0.entry(*k).or_insert_with(|| top_of(t, k) as f32) as f64
    }
}

/// The chunks to load for an eye, nearest first, those in view before the rest; and how many are in view.
/// `horizon` (when given) makes land hidden behind nearer ground coarse too.
pub fn select(t: &Terrain, eye: &Eye, k_split: f64, view: f64, horizon: Option<&Horizon>, tops: &mut Tops) -> (Vec<NodeKey>, usize) {
    let far = lod::view_distance_with(eye.above, view);
    let up = eye.above.max(0.0);
    let margin = TURN_STEP * 0.5 + 0.1;
    let mut out = Vec::new();
    let mut stack = vec![NodeKey::ROOT];
    while let Some(k) = stack.pop() {
        if k.beyond_cloudwall() {
            continue;
        }
        let flat = k.distance_to(eye.x, eye.z);
        let d = flat.hypot(up);
        if d > far {
            continue;
        }
        let split = if k.level >= MAX_LEVEL || k.ocean_only() {
            false
        } else if lod::over_a_peak(&k) {
            // the giants' outlines stay sharp, but only where they can be seen
            eye.sees(&k, margin)
        } else {
            let mut f = k_split;
            if flat > ALWAYS_NEAR && d >= f * BEHIND * k.size() {
                // (only asked when it could make a difference)
                if !eye.sees(&k, margin) {
                    f *= BEHIND;
                } else if let Some(h) = horizon {
                    if d < f * k.size() && h.hides(&k, tops.get(t, &k)) {
                        f *= HIDDEN;
                    }
                }
            }
            d < f * k.size()
        };
        if split {
            stack.extend_from_slice(&k.children());
        } else {
            out.push(k);
        }
    }
    let dist = |k: &NodeKey| k.distance_to(eye.x, eye.z);
    out.sort_by(|a, b| dist(a).partial_cmp(&dist(b)).unwrap().then(b.level.cmp(&a.level)));
    // in view first (keeping nearest first within each)
    let (mut seen, rest): (Vec<NodeKey>, Vec<NodeKey>) = out.into_iter().partition(|k| eye.sees(k, 0.1));
    let n = seen.len();
    seen.extend(rest);
    (seen, n)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::meshgen::spawn_point;

    fn covers_once(keys: &[NodeKey], x: f64, z: f64) -> usize {
        keys.iter()
            .filter(|k| {
                let (x0, z0) = k.corner();
                let s = k.size();
                x >= x0 && x < x0 + s && z >= z0 && z < z0 + s
            })
            .count()
    }

    fn eye_at(t: &Terrain, x: f64, z: f64, yaw: f64) -> Eye {
        let y = crate::meshgen::ground_under(t, x, z, 1e9) + 1.7;
        Eye { x, y, z, above: 1.7, yaw, half_fov: 0.9 }
    }

    #[test]
    fn stamp_changes_only_on_crossing_turning_or_climbing() {
        let e = Eye { x: 1180.0, y: 50.0, z: -250.0, above: 1.7, yaw: 0.3, half_fov: 0.9 };
        let s = e.stamp();
        assert_eq!(Eye { x: 1190.0, z: -240.0, yaw: 0.31, y: 51.0, ..e }.stamp(), s);
        assert_ne!(Eye { x: 1230.0, ..e }.stamp(), s, "crossed into the next tile");
        assert_ne!(Eye { yaw: 0.3 + TURN_STEP, ..e }.stamp(), s);
        assert_ne!(Eye { y: 50.0 + CLIMB_STEP, ..e }.stamp(), s);
        // a full turn is the same as none
        assert_eq!(Eye { yaw: 0.3 + TAU, ..e }.stamp(), s);
        let c = e.settled();
        assert_eq!(c.stamp(), s);
        assert_eq!((c.x, c.z), (5.5 * TILE, -1.5 * TILE));
    }

    #[test]
    fn view_cone_matches_the_way_the_player_faces() {
        let e = Eye { x: 0.0, y: 10.0, z: 0.0, above: 1.7, yaw: 0.0, half_fov: 0.6 };
        // forward is -z for yaw 0
        let ahead = NodeKey { level: 12, ix: 2048, iz: 2045 };
        let behind = NodeKey { level: 12, ix: 2048, iz: 2050 };
        assert!(ahead.centre().1 < -10_000.0 && behind.centre().1 > 10_000.0);
        assert!(e.sees(&ahead, 0.0));
        assert!(!e.sees(&behind, 0.0));
        let turned = Eye { yaw: PI, ..e };
        assert!(turned.sees(&behind, 0.0) && !turned.sees(&ahead, 0.0));
        // facing +x (yaw 90 degrees)
        let right = NodeKey { level: 12, ix: 2051, iz: 2047 };
        assert!(Eye { yaw: PI / 2.0, ..e }.sees(&right, 0.0));
    }

    /// The selection still covers the ground exactly once everywhere, keeps the tiles round the player finest,
    /// and costs less than the old one, which drew everything as if it were in front.
    #[test]
    fn selection_covers_once_and_saves_work() {
        let t = Terrain::new();
        let (x, z) = spawn_point();
        let mut tops = Tops::default();
        for yaw in [0.0, 1.7, 3.5] {
            let eye = eye_at(&t, x, z, yaw).settled();
            let h = Horizon::new(&t, [eye.x, eye.y, eye.z], 200_000.0);
            let (keys, n_view) = select(&t, &eye, 1.0, lod::DEFAULT_VIEW, Some(&h), &mut tops);
            let old = lod::select_kv([eye.x, eye.y, eye.z], eye.above, 1.0, lod::DEFAULT_VIEW);
            let lv = |v: &[NodeKey]| (0..=MAX_LEVEL).map(|l| v.iter().filter(|k| k.level == l).count()).collect::<Vec<_>>();
            println!("yaw {yaw}: {} chunks, {n_view} in view (was {})\n  new {:?}\n  old {:?}", keys.len(), old.len(), lv(&keys), lv(&old));
            assert!(keys.len() < old.len() * 9 / 10, "yaw {yaw}: {} chunks (was {})", keys.len(), old.len());
            // behind the player the land is coarser: fewer chunks there than before
            let behind = |v: &[NodeKey]| v.iter().filter(|k| k.size() >= 1024.0 && k.size() <= 32_768.0 && !eye.sees(k, 0.1)).count();
            // (about half to three fifths: 55% on the scarp, 61% at the start on the bench below it)
            assert!(behind(&keys) * 3 <= behind(&old) * 2, "behind: {} (was {})", behind(&keys), behind(&old));
            assert!(n_view > 0 && n_view < keys.len());
            for k in &keys[..n_view] {
                assert!(eye.sees(k, 0.1));
            }
            for &(px, pz) in &[(x, z), (x + 300.0, z - 1000.0), (x - 150_000.0, z + 90_000.0), (x + 40_000.0, z), (x, z + 7000.0)] {
                assert_eq!(covers_once(&keys, px, pz), 1, "at {px},{pz}");
            }
            for dx in [-1.0, 0.0, 1.0] {
                for dz in [-1.0, 0.0, 1.0] {
                    let (px, pz) = (eye.x + dx * TILE, eye.z + dz * TILE);
                    let k = keys.iter().find(|k| covers_once(&[**k], px, pz) == 1).unwrap();
                    assert_eq!(k.level, MAX_LEVEL, "tile around the player at {dx},{dz}");
                }
            }
        }
    }

    /// From down in a valley, ground behind a ridge is hidden; from high up nothing much is.
    #[test]
    fn horizon_hides_ground_behind_a_ridge() {
        let t = Terrain::new();
        // a flat world-sized check with made-up squares is not possible, so check on the real terrain: a square
        // far beyond a high ridge seen from low ground, and the same square from far above
        let (x, z) = spawn_point();
        let eye = eye_at(&t, x, z, 0.0);
        let h = Horizon::new(&t, [eye.x, eye.y, eye.z], 200_000.0);
        let mut hidden = 0;
        let mut total = 0;
        for l in [12u8, 13, 14] {
            let s = NodeKey { level: l, ix: 0, iz: 0 }.size();
            for a in 0..16 {
                let ang = a as f64 / 16.0 * TAU;
                let (px, pz) = (x + ang.sin() * s * 4.0, z - ang.cos() * s * 4.0);
                let o = -lod::ROOT_SIZE / 2.0;
                let k = NodeKey { level: l, ix: ((px - o) / s) as u32, iz: ((pz - o) / s) as u32 };
                total += 1;
                if h.hides(&k, top_of(&t, &k)) {
                    hidden += 1;
                }
            }
        }
        let high = Horizon::new(&t, [eye.x, eye.y + 10_000.0, eye.z], 200_000.0);
        let mut hidden_high = 0;
        for l in [12u8, 13, 14] {
            let s = NodeKey { level: l, ix: 0, iz: 0 }.size();
            for a in 0..16 {
                let ang = a as f64 / 16.0 * TAU;
                let (px, pz) = (x + ang.sin() * s * 4.0, z - ang.cos() * s * 4.0);
                let o = -lod::ROOT_SIZE / 2.0;
                let k = NodeKey { level: l, ix: ((px - o) / s) as u32, iz: ((pz - o) / s) as u32 };
                if high.hides(&k, top_of(&t, &k)) {
                    hidden_high += 1;
                }
            }
        }
        println!("hidden from the spawn: {hidden} of {total}; from 10 km up: {hidden_high}");
        assert!(hidden_high <= hidden);
        assert_eq!(hidden_high, 0);
    }
}
