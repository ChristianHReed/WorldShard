//! The voxel water, lava and waves round the player (first pass, 2026-12-08): the game side of `src/fluid.rs`.
//!
//! A zone of 0.5 m cells follows the player, moving in 8 m steps once they are a quarter of the way off its
//! middle (what moved in the old zone comes along). Water and lava at rest are drawn by the world's own surfaces;
//! what moves (into dug holes, washed up by the waves, a stirred river, lava running into a hole) is drawn as
//! voxels, with the water shader's look (see `haze.wesl`, water modes). Round the player the flat sea gives way
//! to the waves' surface.
//!
//! Test hook: setting `localStorage["worldshard-water-test"]` digs a trench from the player to the nearest water
//! in the zone and reports what ran in to `window.wsWater`.

use bevy::prelude::*;
use bevy::camera::primitives::Aabb;
use bevy::light::NotShadowCaster;

use worldshard::breakage::patch_corner;
use worldshard::fluid::{self, Sampler, Spec, Waves, Zone, U};
use worldshard::meshgen::{self, MeshData};

use crate::breaking::{self, Breakage};
use crate::{now_ms, page_get, page_set_text, to_mesh, Anchor, GameWorld, GroundMaterial, Player, Quality};

/// How far below and above the ground under the player (or the water's level) the zone reaches (metres).
const BELOW: f64 = 4.0;
const ABOVE: f64 = 8.0;
/// Wave nodes are this far apart (metres).
const WAVE_DX: f64 = 1.0;
const TEST_KEY: &str = "worldshard-water-test";

/// The materials the water draws with (copies of the terrain's, set to a water mode in `sky_and_light`).
#[derive(Resource)]
pub struct WaterMats {
    /// voxel water (mode 1)
    pub voxel: Handle<GroundMaterial>,
    /// the waves' surface (mode 4)
    pub waves: Handle<GroundMaterial>,
    /// voxel lava (mode 3, like the world's lava)
    pub lava: Handle<GroundMaterial>,
    /// hardened lava (drawn like dug ground)
    pub rock: Handle<GroundMaterial>,
}

#[derive(Resource, Default)]
pub struct WaterZone {
    pub zone: Option<Zone>,
    /// the parent everything is drawn under (anchored at the zone's corner)
    root: Option<Entity>,
    water_e: Option<Entity>,
    lava_e: Option<Entity>,
    rock_e: Option<Entity>,
    waves_e: Option<Entity>,
    /// the waves' field in world metres (x0, z0, x1, z1): the world's flat sea leaves it out
    pub wave_rect: Option<[f64; 4]>,
    since_mesh: f32,
    wave_frame: u32,
    rock_drawn: usize,
    test: String,
    test_t: f64,
    /// the water's own time since the test's trench was dug (seconds)
    test_sim: f64,
    test_spot: Option<(i64, i64)>,
    /// the test trench's spots (world x, z)
    trench: Vec<[f64; 2]>,
}

/// The ground as drawn at (x, z), or the bottom of a hole dug there.
fn ground_at(bk: &Breakage, sm: &Sampler, x: f64, z: f64) -> f64 {
    dug_at(bk, sm, x, z).unwrap_or_else(|| sm.ground(x, z))
}

/// The bottom of a hole dug in the column at (x, z), or None where nothing near has been dug. A column takes the
/// deepest the hole goes across it (its middle and four points round it), so a narrow trench that runs on the
/// slant still joins up for the water, which only runs between columns side by side.
fn dug_at(bk: &Breakage, sm: &Sampler, x: f64, z: f64) -> Option<f64> {
    let mut deepest: Option<f64> = None;
    for (ox, oz) in [(0.0, 0.0), (-0.2, -0.2), (0.2, -0.2), (-0.2, 0.2), (0.2, 0.2)] {
        let drawn = sm.ground(x + ox, z + oz);
        if let Some(g) = breaking::dug_ground(bk, x + ox, z + oz, drawn) {
            let d = g - drawn;
            deepest = Some(deepest.map_or(d, |e: f64| e.min(d)));
        }
    }
    deepest.map(|d| sm.ground(x, z) + d)
}

fn zone_n(q: &Quality) -> i64 {
    match q.name {
        "full" => 96,
        "phone" => 64,
        _ => 48,
    }
}

/// Builds a zone round the player, and its waves.
fn make_zone(t: &worldshard::worldgen::Terrain, bk: &Breakage, pl: &Player, q: &Quality) -> Zone {
    let n = zone_n(q);
    let wave_n = if q.name == "lite" { 0 } else { n + 1 };
    let size = n as f64 * U;
    // (the sampler covers the waves' field too: twice the zone, centred on it)
    let probe = Spec::around(pl.x, pl.z, 0.0, n, BELOW, ABOVE);
    let sm = Sampler::new(t, probe.x0 - size / 2.0, probe.z0 - size / 2.0, size * 2.0);
    let feet = ground_at(bk, &sm, pl.x, pl.z);
    // reach down to the water too when it is below the feet (a beach, a river bank)
    let col = sm.column(pl.x, pl.z, feet);
    let low = col.water.map_or(feet, |l| l.min(feet));
    let mut spec = Spec::around(pl.x, pl.z, low, n, BELOW, ABOVE + (feet - low).max(0.0));
    spec.ny = spec.ny.min(64);
    let cols = fluid::columns(&sm, &spec, &|x, z| dug_at(bk, &sm, x, z));
    let mut zone = Zone::new(spec, cols);
    // lava hardened earlier (saved)
    for e in bk.edits().iter().filter(|e| e.kind == 2) {
        zone.add_rock(e.p[0], e.p[1], e.p[2]);
    }
    // holes dug earlier: the water next to them may run in
    for c in 0..n * n {
        let (i, k) = (c % n, c / n);
        let (x, z) = spec.column_xz(i, k);
        if dug_at(bk, &sm, x, z).is_some() {
            let g = zone.col(i, k).ground;
            zone.set_ground(i, k, g);
        }
    }
    if wave_n > 0 {
        let (x0, z0) = (-size / 2.0, -size / 2.0);
        // (n + 1 nodes a metre apart: twice the zone's width, centred on it)
        let w = Waves::new(wave_n, WAVE_DX, x0, z0, |lx, lz| sm.sea_depth(spec.x0 + lx, spec.z0 + lz));
        if (0..w.n * w.n).any(|c| w.wet(c % w.n, c / w.n)) {
            zone.waves = Some(w);
        }
    }
    zone
}

/// The engine's water mesh (7 floats a vertex: position, the face normal as colour, 1 - how fast it runs) as a
/// mesh; `colour` gives the lava its glow instead.
fn fluid_mesh(f: &[f32], colour: Option<[f32; 4]>) -> MeshData {
    let mut m = MeshData::default();
    for (k, v) in f.chunks_exact(7).enumerate() {
        m.positions.push([v[0], v[1], v[2]]);
        m.normals.push([v[3] * 2.0 - 1.0, v[4] * 2.0 - 1.0, v[5] * 2.0 - 1.0]);
        m.colors.push(colour.unwrap_or([v[3], v[4], v[5], v[6]]));
        m.indices.push(k as u32);
    }
    m
}

fn rock_mesh(f: &[f32]) -> MeshData {
    let mut m = MeshData::default();
    // dark basalt, rough (the ground shader's rock detail)
    let c = [0.012, 0.011, 0.010, 1.0];
    for (k, v) in f.chunks_exact(6).enumerate() {
        m.positions.push([v[0], v[1], v[2]]);
        m.normals.push([v[3], v[4], v[5]]);
        m.colors.push(c);
        m.uvs.push([0.0, 1.0]);
        m.indices.push(k as u32);
    }
    m
}

fn wave_mesh(w: &Waves) -> MeshData {
    let (pos, nor, ix) = w.mesh(0.0);
    let mut m = MeshData { positions: pos, normals: nor, indices: ix, ..default() };
    for k in 0..w.n {
        for i in 0..w.n {
            let d = w.depth(i, k) as f32;
            m.colors.push(meshgen::lin3(meshgen::sea_colour(d)));
            m.uvs.push([d, 0.0]);
        }
    }
    m
}

/// Puts a mesh under the zone's root (or replaces the one there).
#[allow(clippy::too_many_arguments)]
fn show(commands: &mut Commands, meshes: &mut Assets<Mesh>, root: Entity, slot: &mut Option<Entity>, data: MeshData, mat: &Handle<GroundMaterial>, shadow: bool) {
    if data.is_empty() {
        if let Some(e) = slot.take() {
            commands.entity(e).despawn();
        }
        return;
    }
    let (mesh, aabb) = to_mesh(data);
    let h = meshes.add(mesh);
    match slot {
        Some(e) => {
            commands.entity(*e).insert((Mesh3d(h), aabb));
        }
        None => {
            let mut ec = commands.spawn((Mesh3d(h), MeshMaterial3d(mat.clone()), aabb, Transform::default(), Visibility::default(), ChildOf(root)));
            if !shadow {
                ec.insert(NotShadowCaster);
            }
            *slot = Some(ec.id());
        }
    }
}

/// Moves the zone with the player, feeds it the digging, runs it and draws what moved.
#[allow(clippy::too_many_arguments)]
pub fn run_water(
    time: Res<Time>,
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    w: Res<GameWorld>,
    mut pl: ResMut<Player>,
    q: Res<Quality>,
    mut bk: ResMut<Breakage>,
    wm: Res<WaterMats>,
    mut wz: ResMut<WaterZone>,
) {
    let t = &w.0;
    let dug: Vec<(i64, i64)> = std::mem::take(&mut bk.dug);
    let ground = meshgen::ground_under(t, pl.x, pl.z, pl.y);
    let wz = &mut *wz;
    // none when flying high: nothing near enough to move
    if pl.y - ground > 60.0 {
        if let Some(r) = wz.root.take() {
            commands.entity(r).despawn();
        }
        *wz = WaterZone { test: std::mem::take(&mut wz.test), ..default() };
        return;
    }

    // a new zone when the player has walked a quarter of the way off the middle (or there is none)
    let need = wz.zone.as_ref().is_none_or(|z| z.spec.off_centre(pl.x, pl.z) > z.spec.n as f64 * U / 4.0);
    if need {
        let start = now_ms();
        let mut z = make_zone(t, &bk, &pl, &q);
        if let Some(old) = &wz.zone {
            z.carry_from(old);
        }
        info!(
            "WorldShard water zone at ({:.0}, {:.0}): {} columns, {} water cells, {} lava, waves {}, made in {:.0} ms",
            z.spec.x0,
            z.spec.z0,
            z.spec.n * z.spec.n,
            z.water.lvl.len(),
            z.lava.lvl.len(),
            z.waves.is_some(),
            now_ms() - start
        );
        if let Some(r) = wz.root.take() {
            commands.entity(r).despawn();
        }
        let root = commands.spawn((Anchor { x: z.spec.x0, y: 0.0, z: z.spec.z0 }, Transform::default(), Visibility::default())).id();
        wz.root = Some(root);
        wz.water_e = None;
        wz.lava_e = None;
        wz.rock_e = None;
        wz.waves_e = None;
        wz.rock_drawn = usize::MAX;
        wz.since_mesh = 1.0;
        let size = z.spec.n as f64 * U;
        wz.wave_rect = z.waves.as_ref().map(|w| {
            let (x0, z0) = (z.spec.x0 + w.x0, z.spec.z0 + w.z0);
            let s = (w.n - 1) as f64 * w.dx;
            [x0, z0, x0 + s, z0 + s]
        });
        let _ = size;
        wz.zone = Some(z);
    }
    let Some(root) = wz.root else { return };
    // the water test, once its trench is dug, runs the water two seconds a frame: the smoke test's software
    // rendering can take ten seconds a frame or more, and the game's clock gives at most a quarter of a second
    let testing = wz.test_spot.is_some() && wz.test_t > 0.0;
    let Some(z) = wz.zone.as_mut() else { return };

    // ground dug (or put back) here: the columns over those patches
    if !dug.is_empty() {
        let sm_size = z.spec.n as f64 * U;
        let sm = Sampler::new(t, z.spec.x0, z.spec.z0, sm_size);
        for k in dug {
            let (px, pz, c) = patch_corner(k);
            let (i0, k0) = (((px - z.spec.x0) / U).floor() as i64, ((pz - z.spec.z0) / U).floor() as i64);
            let m = (c / U).round() as i64;
            for kk in k0.max(0)..(k0 + m).min(z.spec.n) {
                for ii in i0.max(0)..(i0 + m).min(z.spec.n) {
                    let (x, zz) = z.spec.column_xz(ii, kk);
                    z.set_ground(ii, kk, ground_at(&bk, &sm, x, zz));
                }
            }
        }
    }

    // in steps of at most a tenth of a second, so the water keeps its pace when frames are slow (up to half a
    // second a frame)
    let stepped = if testing { 2.0 } else { (time.delta_secs() as f64).min(0.5) };
    let mut left = stepped;
    while left > 1e-9 {
        let h = left.min(0.1);
        z.step(h);
        left -= h;
    }
    // lava hardened: saved
    for (i, j, k) in std::mem::take(&mut z.events.rock) {
        bk.record_rock(z.cell_world(i, j, k));
    }

    // draw: what moved, a few times a second (more often on bigger screens); the waves every frame or two
    wz.since_mesh += time.delta_secs();
    let every = if q.name == "full" { 0.1 } else { 0.25 };
    if wz.since_mesh >= every && (z.water.changed || z.lava.changed) {
        wz.since_mesh = 0.0;
        let wmesh = z.water_mesh();
        show(&mut commands, &mut meshes, root, &mut wz.water_e, fluid_mesh(&wmesh, None), &wm.voxel, false);
        let lmesh = z.lava_mesh();
        show(&mut commands, &mut meshes, root, &mut wz.lava_e, fluid_mesh(&lmesh, Some([2.6, 0.75, 0.1, 1.0])), &wm.lava, false);
    }
    if z.rock.len() != wz.rock_drawn {
        wz.rock_drawn = z.rock.len();
        show(&mut commands, &mut meshes, root, &mut wz.rock_e, rock_mesh(&z.rock_mesh()), &wm.rock, true);
    }
    wz.wave_frame += 1;
    let wave_every = if q.name == "full" { 1 } else { 2 };
    if let Some(w) = &z.waves {
        if wz.wave_frame % wave_every == 0 {
            show(&mut commands, &mut meshes, root, &mut wz.waves_e, wave_mesh(w), &wm.waves, false);
        }
    }

    water_test(&mut wz.test, &mut wz.test_t, &mut wz.test_sim, stepped, &mut wz.test_spot, &mut wz.trench, z, &mut bk, &mut pl);
}

/// The test hook: dig a real trench (as the player would) from the player to the nearest water, look along it,
/// and once it is dug and the water has had ten seconds of its own time (frames can be slow, as in the smoke
/// test's software rendering), report what ran in.
#[allow(clippy::too_many_arguments)]
fn water_test(test: &mut String, t0: &mut f64, sim: &mut f64, stepped: f64, spot: &mut Option<(i64, i64)>, trench: &mut Vec<[f64; 2]>, z: &mut Zone, bk: &mut Breakage, pl: &mut Player) {
    let key = page_get(TEST_KEY).unwrap_or_default();
    if !key.is_empty() && key != *test {
        *test = key;
        let n = z.spec.n;
        // the nearest column holding water at rest
        let (pi, pk) = (((pl.x - z.spec.x0) / U) as i64, ((pl.z - z.spec.z0) / U) as i64);
        let near = (0..n * n).filter(|&c| z.cols[c as usize].water.is_some()).min_by_key(|&c| {
            let (i, k) = (c % n, c / n);
            (i - pi).pow(2) + (k - pk).pow(2)
        });
        *spot = None;
        if let Some(c) = near {
            let (wx, wz) = z.spec.column_xz(c % n, c / n);
            let (dx, dz) = (wx - pl.x, wz - pl.z);
            let len = dx.hypot(dz).max(0.1);
            // from a metre ahead of the player to a metre into the water, every 0.6 m
            let (ux, uz) = (dx / len, dz / len);
            let steps = (len / 0.6).ceil() as i64;
            trench.clear();
            for s in 0..=steps {
                let d = 1.0 + len * s as f64 / steps as f64;
                bk.dig_queue.push([pl.x + ux * d, pl.z + uz * d]);
                trench.push([pl.x + ux * d, pl.z + uz * d]);
            }
            // look along it, down a little
            pl.yaw = dx.atan2(-dz);
            pl.pitch = -0.45;
            // report where the trench starts (a metre ahead)
            let (sx, sz) = (pl.x + dx / len * 1.2, pl.z + dz / len * 1.2);
            *spot = Some((((sx - z.spec.x0) / U) as i64, ((sz - z.spec.z0) / U) as i64));
            *t0 = 0.0;
            info!("WorldShard water test: digging {} spots to the water {:.1} m away", steps + 1, len);
        } else {
            page_set_text("wsWater", "{\"water\":false}");
        }
    }
    // report ten of the water's seconds after the digging is done (or after two minutes at most)
    if let Some((i, k)) = *spot {
        if *t0 == 0.0 {
            if bk.dig_queue.is_empty() {
                *t0 = now_ms();
                *sim = 0.0;
            }
            return;
        }
        *sim += stepped;
        if *sim >= 10.0 || now_ms() - *t0 > 120_000.0 {
            *spot = None;
            let w = z.waves.as_ref();
            let crest = w.map_or(0.0, |w| w.eta.iter().fold(0.0f64, |m, &e| m.max(e.abs())));
            // how many of the trench's spots (on land: not in the sea) have water in them now
            let (mut wet, mut dry_land) = (0, 0);
            for p in trench.iter() {
                let (a, b) = (((p[0] - z.spec.x0) / U) as i64, ((p[1] - z.spec.z0) / U) as i64);
                if a < 0 || b < 0 || a >= z.spec.n || b >= z.spec.n || z.col(a, b).water.is_some() {
                    continue;
                }
                dry_land += 1;
                if z.water_in(a, b) > 0.1 {
                    wet += 1;
                }
            }
            let rep = format!(
                "{{\"water\":true,\"secs\":{:.1},\"wet\":{wet},\"of\":{dry_land},\"filled\":{:.2},\"ground\":{:.2},\"touched\":{},\"inflow\":{:.1},\"washed\":{:.2},\"waves\":{},\"crest\":{:.2},\"rock\":{}}}",
                *sim,
                z.water_in(i, k),
                z.col(i.clamp(0, z.spec.n - 1), k.clamp(0, z.spec.n - 1)).ground,
                z.touched.len(),
                z.inflow,
                z.events.washed,
                w.is_some(),
                crest,
                z.rock.len()
            );
            info!("WorldShard water test: {rep}");
            page_set_text("wsWater", &rep);
        }
    }
}
