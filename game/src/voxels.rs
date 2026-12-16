//! The voxel ground in the game (first pass, 2026-12-13; the chunks themselves are `worldshard::voxground`).
//!
//! Round the player, their 200 m tile and the tiles next to it are drawn as voxel ground: 10 cm cubes close by,
//! bigger further off. Chunks are built a few milliseconds a frame, nearest first. Once every chunk in the square
//! is built, the smooth land leaves the square out: its 200 m chunks there are hidden, and any bigger chunk that
//! reaches into it skips the square as it draws. Until then the voxel chunks wait hidden, so the ground never
//! shows a hole or two grounds at once. Flying high, the voxel ground goes and the smooth land is drawn
//! everywhere. `?vox=0` in the page address turns it off.
//!
//! (2026-12-14, stage 2) The water at rest (the sea, lakes and rivers) is drawn with the voxel ground too, in
//! columns over it, and the world's flat water leaves the square out as the land does.

use std::collections::{HashMap, HashSet};

use bevy::light::NotShadowCaster;
use bevy::prelude::*;

use worldshard::meshgen;
use worldshard::voxground::{self, Cache, VKey, Zone};

use crate::breaking::Breakage;
use crate::{now_ms, page_set_text, switched_off, to_mesh, Anchor, GameWorld, Mats, Player, Quality, Streamer};

/// Higher than this over the ground, no voxel ground (back below `ABOVE_ON`).
const ABOVE_OFF: f64 = 300.0;
const ABOVE_ON: f64 = 250.0;

#[derive(Resource, Default)]
pub struct VoxGround {
    chunks: HashMap<VKey, Entity>,
    want: Vec<VKey>,
    zone: Option<Zone>,
    /// the square the smooth land leaves out (every chunk in it is built): x0, z0, x1, z1
    pub active: Option<[f64; 4]>,
    stamp: Option<(VKey, i64, Zone)>,
    on: bool,
    cache: Cache,
    /// (for the page) built, wanted, triangles
    shown: (usize, usize),
    tris: HashMap<VKey, usize>,
    /// the ground's changes (digs, sculpting, painting) already looked at, and the squares still to build again:
    /// the finest chunks at once, the coarser at most twice a second
    seen_rev: u64,
    fine_rects: Vec<[f64; 4]>,
    coarse_rects: Vec<[f64; 4]>,
    last_coarse: f64,
}

fn inside(r: &[f64; 4], x0: f64, z0: f64, x1: f64, z1: f64) -> bool {
    x0 >= r[0] - 1e-6 && z0 >= r[1] - 1e-6 && x1 <= r[2] + 1e-6 && z1 <= r[3] + 1e-6
}

#[allow(clippy::too_many_arguments)]
pub fn stream_voxels(
    mut commands: Commands,
    mut assets: ResMut<Assets<Mesh>>,
    w: Res<GameWorld>,
    mats: Res<Mats>,
    pl: Res<Player>,
    q: Res<Quality>,
    st: Res<Streamer>,
    mut vg: ResMut<VoxGround>,
    mut vis: Query<&mut Visibility>,
    mut off: Local<Option<bool>>,
    time: Res<Time>,
    bk: Res<Breakage>,
) {
    let t = &w.0;
    let switched = *off.get_or_insert_with(|| switched_off("vox"));
    let detail = q.vox.filter(|_| !switched);
    let above = (pl.y - meshgen::ground_under(t, pl.x, pl.z, pl.y)).max(0.0);
    vg.on = detail.is_some() && if vg.on { above < ABOVE_OFF } else { above < ABOVE_ON };

    // what to draw: worked out again on moving into another 4 m chunk, or climbing
    if let (true, Some(d)) = (vg.on, detail) {
        let zone = Zone::around(pl.x, pl.z, d.tiles);
        let stamp = (VKey::of(0, pl.x, pl.z), (above / 4.0) as i64, zone);
        if vg.stamp != Some(stamp) {
            vg.stamp = Some(stamp);
            vg.want = voxground::select(&zone, pl.x, pl.z, above, &d);
            vg.zone = Some(zone);
        }
    } else if vg.stamp.is_some() || vg.zone.is_some() {
        vg.stamp = None;
        vg.want.clear();
        vg.zone = None;
    }

    // build what is missing, nearest first, a few milliseconds a frame (more behind the loading screen, and a
    // fifth of the frame when frames are slow anyway)
    let budget = if st.ready { (time.delta_secs_f64() * 1000.0 * 0.2).clamp(4.0, 30.0) } else { 40.0 };
    let cap = detail.map_or(voxground::Detail::FULL.cap, |d| d.cap);
    let t0 = now_ms();
    let want = std::mem::take(&mut vg.want);
    let mut changed = false;
    // the ground changed (dug, sculpted, painted) since it was last looked at: the chunks over it are built again
    // in place this frame (the old one goes as the new one comes), the finest at once, the coarser at most twice
    // a second
    if bk.ground.edits.rev != vg.seen_rev {
        let seen = vg.seen_rev;
        let rects: Vec<[f64; 4]> = bk.ground.edits.changed.iter().filter(|(r, _)| *r > seen).map(|(_, q)| *q).collect();
        vg.fine_rects.extend(rects.iter().copied());
        vg.coarse_rects.extend(rects);
        vg.seen_rev = bk.ground.edits.rev;
    }
    let fine = std::mem::take(&mut vg.fine_rects);
    let coarse = if !vg.coarse_rects.is_empty() && now_ms() - vg.last_coarse > 500.0 {
        vg.last_coarse = now_ms();
        std::mem::take(&mut vg.coarse_rects)
    } else {
        Vec::new()
    };
    let hit = |k: &VKey, rs: &[[f64; 4]]| {
        let (x0, z0) = k.corner();
        let s = k.size();
        rs.iter().any(|r| x0 < r[2] && x0 + s > r[0] && z0 < r[3] && z0 + s > r[1])
    };
    let want_set: HashSet<VKey> = want.iter().copied().collect();
    let redo: HashSet<VKey> = vg.chunks.keys().filter(|k| want_set.contains(k) && if k.level == 0 { hit(k, &fine) } else { hit(k, &coarse) }).copied().collect();
    for k in &redo {
        if let Some(e) = vg.chunks.remove(k) {
            commands.entity(e).despawn();
        }
    }
    for k in &want {
        if vg.chunks.contains_key(k) {
            continue;
        }
        if now_ms() - t0 > budget && !redo.contains(k) {
            continue;
        }
        let ch = voxground::build(t, &mut vg.cache, *k, cap, &bk.ground);
        let shown_now = vg.active.is_some_and(|r| {
            let (x0, z0) = k.corner();
            inside(&r, x0, z0, x0 + k.size(), z0 + k.size())
        });
        let e = commands.spawn((Anchor { x: ch.centre[0], y: 0.0, z: ch.centre[1] }, Transform::default(), if shown_now { Visibility::Inherited } else { Visibility::Hidden })).id();
        let tris = ch.mesh.as_ref().map_or(0, |m| m.triangle_count());
        if let Some(m) = ch.mesh {
            let (mesh, aabb) = to_mesh(m);
            commands.spawn((Mesh3d(assets.add(mesh)), MeshMaterial3d(mats.voxel.clone()), aabb, ChildOf(e)));
        }
        if let Some(m) = ch.water {
            let (mesh, aabb) = to_mesh(m);
            commands.spawn((Mesh3d(assets.add(mesh)), MeshMaterial3d(mats.vwater.clone()), aabb, NotShadowCaster, ChildOf(e)));
        }
        vg.chunks.insert(*k, e);
        vg.tris.insert(*k, tris);
        changed = true;
    }
    vg.want = want;

    // drop what is no longer wanted once what replaces it is built (and anything outside the square once all of
    // the square is built)
    let wanted: HashSet<VKey> = vg.want.iter().copied().collect();
    let all_built = vg.want.iter().all(|k| vg.chunks.contains_key(k));
    let zone = vg.zone;
    let stale: Vec<VKey> = vg
        .chunks
        .keys()
        .copied()
        .filter(|k| !wanted.contains(k))
        .filter(|k| all_built || (zone.is_some_and(|z| z.holds(k)) && vg.want.iter().filter(|w| w.overlaps(k)).all(|w| vg.chunks.contains_key(w))))
        .collect();
    for k in stale {
        if let Some(e) = vg.chunks.remove(&k) {
            commands.entity(e).despawn();
        }
        vg.tris.remove(&k);
        changed = true;
    }
    let active = if all_built { zone.map(|z| z.rect()) } else { vg.active };
    if active != vg.active || changed {
        vg.active = active;
        // the voxel chunks show inside the square; the smooth land's chunks wholly inside it hide
        for (k, &e) in &vg.chunks {
            let (x0, z0) = k.corner();
            let s = k.size();
            let show = active.is_some_and(|r| inside(&r, x0, z0, x0 + s, z0 + s));
            if let Ok(mut v) = vis.get_mut(e) {
                v.set_if_neq(if show { Visibility::Inherited } else { Visibility::Hidden });
            }
        }
    }
    // (the smooth land's chunks come and go too, so this is looked at every frame)
    for (k, &e) in st.land.iter().chain(st.water.iter()) {
        let (x0, z0) = k.corner();
        let s = k.size();
        let hide = vg.active.is_some_and(|r| inside(&r, x0, z0, x0 + s, z0 + s));
        if let Ok(mut v) = vis.get_mut(e) {
            v.set_if_neq(if hide { Visibility::Hidden } else { Visibility::Inherited });
        }
    }
    vg.cache.trim(300_000);

    let shown = (vg.want.iter().filter(|k| vg.chunks.contains_key(k)).count(), vg.want.len());
    if shown != vg.shown {
        vg.shown = shown;
        let tris: usize = vg.tris.values().sum();
        page_set_text("wsVox", &format!("{}/{} built, {} triangles, {}", shown.0, shown.1, tris, if vg.active.is_some() { "shown" } else { "waiting" }));
    }
}
