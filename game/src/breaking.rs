//! Breaking trees, rocks, bushes and houses with the voxel engine: smooth until broken.
//!
//! Turn on Break (the button, or B on a keyboard), then tap or click something within reach. A ball is
//! knocked out of it where you aim and the pieces fly; whatever is no longer joined to the ground falls
//! whole and breaks apart where it lands. A broken thing is drawn from its pieces with its own textures, and
//! its cuts are closed with flat faces in the colour of its stuff. Tap the ground and you dig: the 8 m patch
//! there becomes a shell of the same two triangles the terrain draws (so it looks the same), with soil
//! under its grass, and you can walk down into the hole. (First pass: broken things mend once you leave the
//! area, and nothing is gathered yet; gathering comes in its own phase.)
//!
//! Every blow is kept as an edit (to the millimetre) and saved; things and patches near the player are put
//! back the same way from their edits when they come back into view, and after a reload.
//!
//! The engine work (shells, picking, the meshes to draw) is in the `worldshard` library (`breakage` and
//! `voxel`), where it is tested; this module only connects it to the game.

use std::collections::HashMap;
use std::sync::Arc;

use bevy::camera::visibility::NoFrustumCulling;
use bevy::light::NotShadowCaster;
use bevy::mesh::{Indices, VertexAttributeValues};
use bevy::prelude::*;

use worldshard::breakage::{
    broken_meshes, debris_mesh, ground_patch, march, patch_corner, patch_ground, patch_meshes, patch_of, prop_shell, ray_hit, smin_for, HeightGrid,
    PartMesh, TexSample, STRIDE,
};
use worldshard::fluid;
use worldshard::meshgen::{self, model, PropKind, Tint, MODELS, PROP_CELL};
use worldshard::save::{Edit, MAX_EDITS};
use worldshard::voxel::shell::{prepare, Breakable, Chunks, Cubes, Place, Shell};
use worldshard::worldgen::Terrain;

use crate::{now_ms, page_get, page_set_text, plant_material, to_mesh, Anchor, FlyButton, GameWorld, GroundMaterial, Mats, ModelAssets, Plants, Player, Quality};

/// How far you can reach to break something (metres).
const REACH: f64 = 9.0;
/// The ball one blow knocks out (radius, metres).
const BLOW_R: f64 = 0.35;
/// The ball one dig takes out of the ground (radius, metres).
const DIG_R: f64 = 0.45;
/// Dug patches kept at most; the farthest are let go (their edits stay, to put them back).
const MAX_PATCHES: usize = 256;
/// Dug patches this near are put back from their edits; farther than `PATCH_KEEP` they are let go.
const PATCH_RESTORE: f64 = 48.0;
const PATCH_KEEP: f64 = 160.0;
/// The page key the smoke test sets to break the nearest tree.
const TEST_KEY: &str = "worldshard-break-test";
/// The page key the smoke test sets to dig a hole in front of the player.
const DIG_KEY: &str = "worldshard-dig-test";

/// A small copy of each texture, kept when its mipmaps are made, for the colours of cut faces and pieces.
#[derive(Resource, Default)]
pub struct TexSamples(pub HashMap<AssetId<Image>, TexSample>);

/// Whether taps and clicks break things.
#[derive(Resource, Default)]
pub struct BreakMode {
    pub on: bool,
}

/// One part (bark, leaves, a wall...) of a thing spawned in a near cell: which cell, and which of its things.
#[derive(Component, Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct PropPart {
    pub cell: (i64, i64),
    pub index: u32,
}

type Key = ((i64, i64), u32);

/// What an edit changed: a thing in a cell, or a patch of ground.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum Thing {
    Prop(Key),
    Ground((i64, i64)),
}

struct Broken {
    b: Breakable,
    model: u16,
    tint: Tint,
    at: Place,
    entity: Option<Entity>,
    dirty: bool,
}

/// A dug patch of ground.
struct Patch {
    b: Breakable,
    at: Place,
    /// how high its ground goes (the terrain leaves out its square up to here)
    top: f64,
    entity: Option<Entity>,
    dirty: bool,
}

/// The pieces in flight, in a frame around `origin` (so they stay precise far from the island's centre).
struct Flying {
    chunks: Chunks,
    origin: [f64; 3],
    entity: Entity,
    mesh: Handle<Mesh>,
}

#[derive(Resource, Default)]
pub struct Breakage {
    shells: HashMap<u16, Arc<Shell>>,
    broken: HashMap<Key, Broken>,
    patches: HashMap<(i64, i64), Patch>,
    patch_mat: Option<Handle<GroundMaterial>>,
    flying: Option<Flying>,
    /// screen points tapped while Break is on, waiting to be carried out
    taps: Vec<Vec2>,
    /// touches (and the mouse, as u64::MAX) that went down: where and when
    press: HashMap<u64, (Vec2, f64)>,
    caps_mat: Option<Handle<StandardMaterial>>,
    /// a whole model needs hiding (something new broke)
    hide: bool,
    test: String,
    dig_test: String,
    /// every blow so far, in order (saved), and each thing's blows
    edits: Vec<Edit>,
    index: HashMap<Thing, Vec<usize>>,
    restore_wait: f32,
    /// patches dug (or put back) since the water last looked: their ground changed
    pub dug: Vec<(i64, i64)>,
    /// spots (world x, z) to dig straight down at, a few a frame (the water test's trench)
    pub dig_queue: Vec<[f64; 2]>,
}

impl Breakage {
    /// Starting from a save's edits.
    pub fn with_edits(edits: Vec<Edit>) -> Self {
        let mut b = Breakage::default();
        for e in edits {
            // (kind 2, hardened lava, is the water's: see water.rs)
            if e.kind <= 1 {
                let thing = if e.kind == 0 { Thing::Prop(((e.a, e.b), e.c as u32)) } else { Thing::Ground((e.a, e.b)) };
                b.index.entry(thing).or_default().push(b.edits.len());
            }
            b.edits.push(e);
        }
        b
    }

    /// Every blow so far, for the save.
    pub fn edits(&self) -> &[Edit] {
        &self.edits
    }

    fn record(&mut self, thing: Thing, p: [f64; 3], r: f64) {
        if self.edits.len() >= MAX_EDITS {
            return;
        }
        let (kind, a, b, c) = match thing {
            Thing::Prop(((i, j), k)) => (0, i, j, k as i64),
            Thing::Ground((i, j)) => (1, i, j, 0),
        };
        self.index.entry(thing).or_default().push(self.edits.len());
        self.edits.push(Edit { kind, a, b, c, p, r });
    }

    /// A cell of lava hardened to rock (kind 2), at its middle (world metres).
    pub fn record_rock(&mut self, p: [f64; 3]) {
        if self.edits.len() < MAX_EDITS {
            self.edits.push(Edit { kind: 2, a: 0, b: 0, c: 0, p: p.map(Edit::snap), r: fluid::U });
        }
    }

    /// The dug patches' own ground material, once there is one.
    pub fn patch_material(&self) -> Option<&Handle<GroundMaterial>> {
        self.patch_mat.as_ref()
    }
}

/// Where to stand at (x, z): the ground, the bridge deck, or the bottom of a hole dug there.
pub fn stand(bk: &Breakage, t: &Terrain, x: f64, z: f64, y: f64) -> f64 {
    let g = meshgen::stand_height(t, x, z, y);
    let Some(pa) = bk.patches.get(&patch_of(x, z)) else { return g };
    let drawn = meshgen::drawn_height(t, x, z);
    if pa.b.whole() || (g - drawn).abs() > 0.05 {
        return g; // (on the bridge deck, not the ground)
    }
    patch_ground(&pa.b, &pa.at, x, z, drawn).unwrap_or(pa.at.y)
}

/// The ground at (x, z) where it has been dug (the bottom of the hole), or None where it hasn't. `drawn` is the
/// ground as the terrain draws it there.
pub fn dug_ground(bk: &Breakage, x: f64, z: f64, drawn: f64) -> Option<f64> {
    let pa = bk.patches.get(&patch_of(x, z))?;
    if pa.b.whole() {
        return None;
    }
    Some(patch_ground(&pa.b, &pa.at, x, z, drawn).unwrap_or(pa.at.y))
}

/// The squares the terrain leaves out round the player (the nearest 16 dug patches that are drawn), from the
/// player's position, how high each goes, and how many.
pub fn hole_rects(bk: &Breakage, px: f64, pz: f64) -> ([Vec4; 16], [Vec4; 4], usize) {
    let mut near: Vec<(f64, (i64, i64), f64)> = bk
        .patches
        .iter()
        .filter(|(_, pa)| pa.entity.is_some())
        .map(|(&k, pa)| {
            let (x0, z0, c) = patch_corner(k);
            ((x0 + c / 2.0 - px).hypot(z0 + c / 2.0 - pz), k, pa.top)
        })
        .collect();
    near.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut rects = [Vec4::ZERO; 16];
    let mut tops = [Vec4::ZERO; 4];
    let n = near.len().min(16);
    for (i, &(_, k, top)) in near.iter().take(16).enumerate() {
        let (x0, z0, c) = patch_corner(k);
        rects[i] = Vec4::new((x0 - px) as f32, (z0 - pz) as f32, (x0 + c - px) as f32, (z0 + c - pz) as f32);
        tops[i / 4][i % 4] = top as f32;
    }
    (rects, tops, n)
}

/// Break on and off, and taps (quick touches or clicks that don't drag) while it is on.
#[allow(clippy::too_many_arguments)]
pub fn break_input(
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    touches: Res<Touches>,
    windows: Query<&Window>,
    ui: Query<&Interaction>,
    pressed: Query<(&Interaction, &FlyButton), Changed<Interaction>>,
    mut mode: ResMut<BreakMode>,
    mut bk: ResMut<Breakage>,
) {
    for (i, b) in &pressed {
        if *i == Interaction::Pressed && *b == FlyButton::Break {
            mode.on = !mode.on;
        }
    }
    if keys.just_pressed(KeyCode::KeyB) {
        mode.on = !mode.on;
    }
    let now = time.elapsed_secs_f64();
    let ui_busy = ui.iter().any(|i| *i != Interaction::None);
    const MOUSE: u64 = u64::MAX;
    let cursor = windows.iter().next().and_then(|w| w.cursor_position());
    if mouse.just_pressed(MouseButton::Left) && !ui_busy {
        if let Some(c) = cursor {
            bk.press.insert(MOUSE, (c, now));
        }
    }
    if mouse.just_released(MouseButton::Left) {
        if let (Some((p0, t0)), Some(c)) = (bk.press.remove(&MOUSE), cursor) {
            if mode.on && (c - p0).length() < 6.0 && now - t0 < 0.45 {
                bk.taps.push(c);
            }
        }
    }
    for t in touches.iter_just_pressed() {
        if !ui_busy {
            bk.press.insert(t.id(), (t.position(), now));
        }
    }
    for t in touches.iter_just_released() {
        if let Some((p0, t0)) = bk.press.remove(&t.id()) {
            if mode.on && (t.position() - p0).length() < 14.0 && now - t0 < 0.4 {
                bk.taps.push(t.position());
            }
        }
    }
    for t in touches.iter_just_canceled() {
        bk.press.remove(&t.id());
    }
}

/// A part's arrays, if its mesh is still on the CPU side.
fn part_arrays(mesh: &Mesh) -> Option<(Vec<[f32; 3]>, Option<Vec<[f32; 3]>>, Option<Vec<[f32; 2]>>, Vec<u32>)> {
    let pos = match mesh.try_attribute(Mesh::ATTRIBUTE_POSITION).ok()? {
        VertexAttributeValues::Float32x3(v) => v.clone(),
        _ => return None,
    };
    let nrm = match mesh.try_attribute(Mesh::ATTRIBUTE_NORMAL) {
        Ok(VertexAttributeValues::Float32x3(v)) => Some(v.clone()),
        _ => None,
    };
    let uv = match mesh.try_attribute(Mesh::ATTRIBUTE_UV_0) {
        Ok(VertexAttributeValues::Float32x2(v)) => Some(v.clone()),
        _ => None,
    };
    let idx: Vec<u32> = match mesh.try_indices() {
        Ok(Indices::U16(v)) => v.iter().map(|&i| i as u32).collect(),
        Ok(Indices::U32(v)) => v.clone(),
        Err(_) => (0..pos.len() as u32).collect(),
    };
    Some((pos, nrm, uv, idx))
}

/// A model's shell, made the first time it is hit (and kept while the game runs).
fn shell_for(
    bk: &mut Breakage,
    m: u16,
    ma: &ModelAssets,
    meshes: &Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    cache: &mut HashMap<(&'static str, Tint), Handle<StandardMaterial>>,
    samples: &TexSamples,
) -> Option<Arc<Shell>> {
    if let Some(s) = bk.shells.get(&m) {
        return Some(s.clone());
    }
    let info = &MODELS[m as usize];
    let handles = ma.parts[m as usize].as_ref()?;
    let mut arrays = Vec::new();
    for (k, &part) in info.parts.iter().enumerate() {
        let mesh = meshes.get(&handles[k])?;
        let (pos, nrm, uv, idx) = part_arrays(mesh)?;
        let mh = plant_material(cache, materials, ma, part, Tint::Normal);
        let (tint, tex) = match materials.get(&mh) {
            Some(mm) => {
                let c = mm.base_color.to_srgba();
                ([c.red, c.green, c.blue], mm.base_color_texture.as_ref().map(|h| h.id()))
            }
            None => ([1.0; 3], None),
        };
        arrays.push((pos, nrm, uv, idx, tint, tex));
    }
    let parts: Vec<PartMesh> = arrays
        .iter()
        .map(|(pos, nrm, uv, idx, tint, tex)| PartMesh {
            positions: pos,
            normals: nrm.as_deref(),
            uvs: uv.as_deref(),
            indices: idx,
            tint: *tint,
            tex: tex.and_then(|id| samples.0.get(&id)),
        })
        .collect();
    let start = now_ms();
    let shell = prop_shell(&parts, smin_for(info.height));
    prepare(&shell);
    info!(
        "WorldShard shell for {}: {} pieces at {:.0} cm, made in {:.0} ms",
        info.name,
        shell.pieces.len(),
        shell.smin * 100.0,
        now_ms() - start
    );
    let s = Arc::new(shell);
    bk.shells.insert(m, s.clone());
    Some(s)
}

/// What one strike did.
struct Strike {
    model: u16,
    fell: usize,
    flew: usize,
    blows: u32,
}

/// The flying pieces, set up around `at` if none are in the air (else the frame they are in).
fn flying_frame<'a>(
    bk: &'a mut Breakage,
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    t: &Terrain,
    q: &Quality,
    pl: &Player,
    at: [f64; 3],
) -> &'a mut Flying {
    let caps_mat = caps_material(bk, materials);
    let fresh = bk.flying.as_ref().is_none_or(|f| f.chunks.bits.is_empty());
    if fresh {
        // ground heights 48 m round the spot, relative to it; and the water, if any
        // (what you stand on: the bridge deck too, so a house there breaks onto it)
        let grid = Arc::new(HeightGrid::new(at[0], at[2], 49, 1.0, at[1], |x, z| meshgen::stand_height(t, x, z, at[1] + 2.0)));
        let water = t.sample(at[0], at[2]).water.map_or(f64::NEG_INFINITY, |w| w - at[1]);
        let (cx, cz) = (at[0], at[2]);
        let g2 = grid.clone();
        let ground = Box::new(move |x: f64, z: f64| g2.height(cx + x, cz + z));
        let (bits, tris) = if q.name == "full" { (1500, 60_000) } else { (500, 18_000) };
        let chunks = Chunks::new(ground, water, bits, tris, 11.0);
        let anchor = Anchor { x: at[0], y: at[1], z: at[2] };
        let tf = Transform::from_xyz((at[0] - pl.x) as f32, at[1] as f32, (at[2] - pl.z) as f32);
        match bk.flying.as_mut() {
            Some(f) => {
                f.chunks = chunks;
                f.origin = at;
                commands.entity(f.entity).insert((anchor, tf));
            }
            None => {
                // a stand-in mesh until the first pieces fly
                let (mesh, _) = to_mesh(debris_mesh(&[0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0, 0.01, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0, 0.0, 0.0, 0.01, 1.0, 1.0, 1.0, 1.0]));
                let mesh = meshes.add(mesh);
                let entity = commands
                    .spawn((anchor, tf, Visibility::Hidden, Mesh3d(mesh.clone()), MeshMaterial3d(caps_mat), NotShadowCaster, NoFrustumCulling))
                    .id();
                bk.flying = Some(Flying { chunks, origin: at, entity, mesh });
            }
        }
    }
    bk.flying.as_mut().expect("set up above")
}

fn caps_material(bk: &mut Breakage, materials: &mut Assets<StandardMaterial>) -> Handle<StandardMaterial> {
    bk.caps_mat
        .get_or_insert_with(|| {
            materials.add(StandardMaterial {
                base_color: Color::WHITE,
                perceptual_roughness: 0.92,
                reflectance: 0.15,
                double_sided: true,
                cull_mode: None,
                ..default()
            })
        })
        .clone()
}

/// Hit the first thing a ray (world space, unit `dir`) meets within reach: knock a ball out of it, throw the
/// pieces, and let whatever is no longer held up fall.
#[allow(clippy::too_many_arguments)]
fn strike(
    bk: &mut Breakage,
    pt: &mut Plants,
    ma: &ModelAssets,
    samples: &TexSamples,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    commands: &mut Commands,
    t: &Terrain,
    q: &Quality,
    pl: &Player,
    from: [f64; 3],
    dir: [f64; 3],
) -> Option<Strike> {
    let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    // the ground along the ray (dug patches as they are now)
    let ground = march(from, dir, REACH, 0.05, |p| match bk.patches.get(&patch_of(p[0], p[2])) {
        Some(pa) => pa.b.stuff_near(p[0] - pa.at.x, p[1] - pa.at.y, p[2] - pa.at.z, 0.04) == 1,
        None => p[1] <= meshgen::drawn_height(t, p[0], p[2]),
    });
    let ground_t = ground.map_or(f64::INFINITY, |g| g.0);
    // things whose rough bounds the ray passes through, nearest first
    let mut cands: Vec<(f64, Key, meshgen::Placement, [f64; 3])> = Vec::new();
    for &cell in pt.near.keys() {
        let Some(list) = pt.placements.get(&cell) else { continue };
        let (cx, cz) = ((cell.0 as f64 + 0.5) * PROP_CELL, (cell.1 as f64 + 0.5) * PROP_CELL);
        for (i, p) in list.iter().enumerate() {
            if p.model == model::MINE {
                continue;
            }
            let h = MODELS[p.model as usize].height as f64 * p.scale as f64;
            let pos = [cx + p.pos[0] as f64, p.pos[1] as f64, cz + p.pos[2] as f64];
            let c = [pos[0], pos[1] + h * 0.5, pos[2]];
            let r = h * 0.6 + 0.5;
            let oc = [c[0] - from[0], c[1] - from[1], c[2] - from[2]];
            let tc = dot(oc, dir);
            if tc < -r || tc > REACH + r || dot(oc, oc) - tc * tc > r * r {
                continue;
            }
            cands.push(((tc - r).max(0.0), (cell, i as u32), *p, pos));
        }
    }
    cands.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut best: Option<(f64, Key, meshgen::Placement, Place, [f64; 3])> = None;
    for (near, key, p, pos) in cands.into_iter().take(8) {
        if best.as_ref().is_some_and(|b| b.0 < near) {
            break;
        }
        let Some(shell) = shell_for(bk, p.model, ma, meshes, materials, &mut pt.materials, samples) else { continue };
        let at = Place { x: pos[0], y: pos[1], z: pos[2], yaw: p.rot as f64, scale: p.scale as f64 };
        let fresh;
        let b = match bk.broken.get(&key) {
            Some(br) => &br.b,
            None => {
                fresh = Breakable::new(shell);
                &fresh
            }
        };
        if let Some((d, local)) = ray_hit(b, &at, from, dir, REACH) {
            if d < ground_t && best.as_ref().is_none_or(|b| d < b.0) {
                best = Some((d, key, p, at, local));
            }
        }
    }
    let Some((_, key, p, at, local)) = best else {
        let (_, point) = ground?;
        return dig(bk, commands, meshes, materials, t, q, pl, point);
    };
    let shell = bk.shells.get(&p.model)?.clone();
    let br = bk.broken.entry(key).or_insert_with(|| Broken {
        b: Breakable::new(shell.clone()),
        model: p.model,
        tint: p.tint,
        at,
        entity: None,
        dirty: false,
    });
    // (to the millimetre, as it is saved, so putting it back gives the same)
    let (lp, r) = (local.map(Edit::snap), Edit::snap(BLOW_R / at.scale));
    let gone = br.b.blow(lp[0], lp[1], lp[2], r);
    let falling = br.b.collapse();
    let fall_caps = std::mem::take(&mut br.b.fall_caps);
    br.dirty = true;
    let blows = br.b.blows;
    bk.hide = true;
    bk.record(Thing::Prop(key), lp, r);
    let (flew, fell) = (gone.len(), falling.len());
    let f = flying_frame(bk, commands, meshes, materials, t, q, pl, [at.x, at.y, at.z]);
    let rel = Place { x: at.x - f.origin[0], y: at.y - f.origin[1], z: at.z - f.origin[2], yaw: at.yaw, scale: at.scale };
    f.chunks.throw_pieces(&gone, STRIDE, &rel, 24.0, 1.4, Some(5.0), Cubes::Shell(&*shell));
    if !falling.is_empty() {
        f.chunks.drop(&falling, STRIDE, &rel, 0.9, 1.1, &fall_caps, Some(&*shell), None);
    }
    Some(Strike { model: p.model, fell, flew, blows })
}

/// A patch of ground made breakable (as the terrain has it).
fn new_patch(t: &Terrain, k: (i64, i64)) -> Patch {
    let start = now_ms();
    let (shell, at) = ground_patch(t, k);
    prepare(&shell);
    let top = shell.hi[1] + at.y + 0.5;
    info!("WorldShard ground patch {:?}: {} pieces, made in {:.0} ms", k, shell.pieces.len(), now_ms() - start);
    Patch { b: Breakable::new(Arc::new(shell)), at, top, entity: None, dirty: false }
}

/// Put back things and patches near the player from their edits (a couple at a time), and let far patches go.
#[allow(clippy::too_many_arguments)]
fn restore(
    bk: &mut Breakage,
    pt: &mut Plants,
    ma: &ModelAssets,
    samples: &TexSamples,
    meshes: &Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    commands: &mut Commands,
    t: &Terrain,
    pl: &Player,
) {
    let far: Vec<(i64, i64)> = bk
        .patches
        .iter()
        .filter(|(&k, _)| {
            let (x0, z0, c) = patch_corner(k);
            (x0 + c / 2.0 - pl.x).hypot(z0 + c / 2.0 - pl.z) > PATCH_KEEP
        })
        .map(|(&k, _)| k)
        .collect();
    for k in far {
        if let Some(e) = bk.patches.remove(&k).and_then(|pa| pa.entity) {
            commands.entity(e).despawn();
        }
    }
    let mut todo: Vec<(Thing, Vec<usize>)> = Vec::new();
    for (thing, idx) in &bk.index {
        let want = match *thing {
            Thing::Prop(key) => pt.near.contains_key(&key.0) && !bk.broken.contains_key(&key),
            Thing::Ground(k) => {
                let (x0, z0, c) = patch_corner(k);
                !bk.patches.contains_key(&k) && (x0 + c / 2.0 - pl.x).hypot(z0 + c / 2.0 - pl.z) < PATCH_RESTORE
            }
        };
        if want {
            todo.push((*thing, idx.clone()));
            if todo.len() >= 2 {
                break;
            }
        }
    }
    for (thing, idx) in todo {
        match thing {
            Thing::Prop(key) => {
                let Some(p) = pt.placements.get(&key.0).and_then(|l| l.get(key.1 as usize)).copied() else { continue };
                let Some(shell) = shell_for(bk, p.model, ma, meshes, materials, &mut pt.materials, samples) else { continue };
                let (cx, cz) = ((key.0 .0 as f64 + 0.5) * PROP_CELL, (key.0 .1 as f64 + 0.5) * PROP_CELL);
                let at = Place { x: cx + p.pos[0] as f64, y: p.pos[1] as f64, z: cz + p.pos[2] as f64, yaw: p.rot as f64, scale: p.scale as f64 };
                let mut b = Breakable::new(shell);
                for i in idx {
                    let e = bk.edits[i];
                    b.blow(e.p[0], e.p[1], e.p[2], e.r);
                    b.collapse();
                }
                b.fall_caps.clear();
                bk.broken.insert(key, Broken { b, model: p.model, tint: p.tint, at, entity: None, dirty: true });
                bk.hide = true;
            }
            Thing::Ground(k) => {
                let mut pa = new_patch(t, k);
                for i in idx {
                    let e = bk.edits[i];
                    pa.b.blow(e.p[0], e.p[1], e.p[2], e.r);
                    pa.b.collapse();
                }
                pa.b.fall_caps.clear();
                pa.dirty = true;
                bk.patches.insert(k, pa);
                bk.dug.push(k);
            }
        }
    }
}

/// Dig a ball out of the ground at `point` (world): every patch it reaches is made breakable (the first time)
/// and cut; the soil flies, and anything left hanging falls.
#[allow(clippy::too_many_arguments)]
fn dig(
    bk: &mut Breakage,
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    t: &Terrain,
    q: &Quality,
    pl: &Player,
    point: [f64; 3],
) -> Option<Strike> {
    let r = DIG_R;
    let mut keys: Vec<(i64, i64)> = vec![];
    for (dx, dz) in [(-r, -r), (r, -r), (-r, r), (r, r)] {
        let k = patch_of(point[0] + dx, point[2] + dz);
        if !keys.contains(&k) {
            keys.push(k);
        }
    }
    let mut thrown = Vec::new();
    let (mut flew, mut fell) = (0, 0);
    for k in keys {
        bk.dug.push(k);
        let pa = bk.patches.entry(k).or_insert_with(|| new_patch(t, k));
        let local = [point[0] - pa.at.x, point[1] - pa.at.y, point[2] - pa.at.z].map(Edit::snap);
        let gone = pa.b.blow(local[0], local[1], local[2], r);
        let falling = pa.b.collapse();
        let caps = std::mem::take(&mut pa.b.fall_caps);
        pa.dirty = true;
        flew += gone.len();
        fell += falling.len();
        thrown.push((pa.b.shell.clone(), pa.at, gone, falling, caps));
        bk.record(Thing::Ground(k), local, r);
    }
    // keep the nearest patches; the farthest mend
    if bk.patches.len() > MAX_PATCHES {
        let mut far: Vec<((i64, i64), f64)> = bk.patches.iter().map(|(&k, pa)| (k, (pa.at.x - pl.x).hypot(pa.at.z - pl.z))).collect();
        far.sort_by(|a, b| b.1.total_cmp(&a.1));
        for (k, _) in far.into_iter().take(bk.patches.len() - MAX_PATCHES) {
            if let Some(e) = bk.patches.remove(&k).and_then(|pa| pa.entity) {
                commands.entity(e).despawn();
            }
        }
    }
    let f = flying_frame(bk, commands, meshes, materials, t, q, pl, point);
    for (shell, at, gone, falling, caps) in thrown {
        let rel = Place { x: at.x - f.origin[0], y: at.y - f.origin[1], z: at.z - f.origin[2], yaw: 0.0, scale: 1.0 };
        f.chunks.throw_pieces(&gone, STRIDE, &rel, 14.0, 1.0, Some(4.0), Cubes::Shell(&*shell));
        if !falling.is_empty() {
            f.chunks.drop(&falling, STRIDE, &rel, 0.6, 0.6, &caps, Some(&*shell), None);
        }
    }
    Some(Strike { model: u16::MAX, fell, flew, blows: 1 })
}

/// Carry out taps (and the smoke test's request): each is a ray from the camera through the tapped point.
#[allow(clippy::too_many_arguments)]
pub fn break_props(
    time: Res<Time>,
    mut commands: Commands,
    mut bk: ResMut<Breakage>,
    mut pl: ResMut<Player>,
    w: Res<GameWorld>,
    q: Res<Quality>,
    cams: Query<(&Camera, &GlobalTransform), With<Camera3d>>,
    mut pt: ResMut<Plants>,
    ma: Res<ModelAssets>,
    samples: Res<TexSamples>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let t = &w.0;
    let bk = &mut *bk;
    let pt = &mut *pt;
    bk.restore_wait -= time.delta_secs();
    if bk.restore_wait <= 0.0 {
        bk.restore_wait = 0.5;
        restore(bk, pt, &ma, &samples, &meshes, &mut materials, &mut commands, t, &pl);
    }
    let test = match page_get(TEST_KEY) {
        Some(v) if !v.is_empty() && v != bk.test => {
            bk.test = v;
            true
        }
        _ => false,
    };
    let dig_test = match page_get(DIG_KEY) {
        Some(v) if !v.is_empty() && v != bk.dig_test => {
            bk.dig_test = v;
            true
        }
        _ => false,
    };
    let taps = std::mem::take(&mut bk.taps);
    if taps.is_empty() && !test && !dig_test && bk.dig_queue.is_empty() {
        return;
    }
    // spots queued to dig: four blows straight down at each (the dig test's hole), a few spots a frame
    let n = bk.dig_queue.len().min(4);
    let spots: Vec<[f64; 2]> = bk.dig_queue.drain(..n).collect();
    for p in spots {
        let surface = meshgen::drawn_height(t, p[0], p[1]);
        for _ in 0..4 {
            let bottom = stand(bk, t, p[0], p[1], surface + 1.0);
            strike(bk, pt, &ma, &samples, &mut meshes, &mut materials, &mut commands, t, &q, &pl, [p[0], bottom + 2.0, p[1]], [0.0, -1.0, 0.0]);
        }
    }
    let mut rays = Vec::new();
    if let Ok((cam, gt)) = cams.single() {
        for tap in taps {
            if let Ok(ray) = cam.viewport_to_world(gt, tap) {
                let (o, d) = (ray.origin, *ray.direction);
                rays.push(([pl.x + o.x as f64, o.y as f64, pl.z + o.z as f64], [d.x as f64, d.y as f64, d.z as f64]));
            }
        }
    }
    for (from, dir) in rays {
        if let Some(s) = strike(bk, pt, &ma, &samples, &mut meshes, &mut materials, &mut commands, t, &q, &pl, from, dir) {
            let what = MODELS.get(s.model as usize).map_or("the ground", |m| m.name);
            info!("WorldShard break: {} (blow {}, {} pieces flew, {} fell)", what, s.blows, s.flew, s.fell);
        }
    }
    if dig_test {
        // dig four times at a spot 3 m ahead, then stand in the hole
        let ahead = [pl.x + pl.yaw.sin() * 3.0, pl.z - pl.yaw.cos() * 3.0];
        let surface = meshgen::drawn_height(t, ahead[0], ahead[1]);
        let mut dug = 0;
        for _ in 0..4 {
            // straight down onto the bottom of the hole so far
            let bottom = stand(bk, t, ahead[0], ahead[1], surface + 1.0);
            let from = [ahead[0], bottom + 2.0, ahead[1]];
            if strike(bk, pt, &ma, &samples, &mut meshes, &mut materials, &mut commands, t, &q, &pl, from, [0.0, -1.0, 0.0]).is_some() {
                dug += 1;
            }
        }
        let bottom = stand(bk, t, ahead[0], ahead[1], surface + 1.0);
        let report = format!("{{\"dug\":{dug},\"depth\":{:.2}}}", surface - bottom);
        // look down into it
        pl.pitch = -0.6;
        info!("WorldShard dig test: {report}");
        page_set_text("wsDig", &report);
    }
    if !test {
        return;
    }
    // the smoke test: face the nearest tree, and strike its trunk until it falls (at most eight blows)
    let mut nearest: Option<(f64, [f64; 3], f32)> = None;
    for &cell in pt.near.keys() {
        let Some(list) = pt.placements.get(&cell) else { continue };
        let (cx, cz) = ((cell.0 as f64 + 0.5) * PROP_CELL, (cell.1 as f64 + 0.5) * PROP_CELL);
        for p in list {
            let tree = matches!(MODELS[p.model as usize].far, Some(PropKind::Broad) | Some(PropKind::Pine));
            let pos = [cx + p.pos[0] as f64, p.pos[1] as f64, cz + p.pos[2] as f64];
            let d = (pos[0] - pl.x).hypot(pos[2] - pl.z);
            if tree && d > 2.0 && d < 40.0 && nearest.is_none_or(|n| d < n.0) {
                nearest = Some((d, pos, p.scale));
            }
        }
    }
    let Some((_, pos, scale)) = nearest else {
        page_set_text("wsBreak", "{\"tree\":false}");
        return;
    };
    // walk up to it, and look at its trunk a metre up
    let (dx, dz) = (pos[0] - pl.x, pos[2] - pl.z);
    let d = dx.hypot(dz);
    pl.x = pos[0] - dx / d * 4.0;
    pl.z = pos[2] - dz / d * 4.0;
    pl.y = meshgen::stand_height(t, pl.x, pl.z, pl.y + 50.0) + crate::EYE;
    let aim = [pos[0], pos[1] + 1.0 * scale as f64, pos[2]];
    let v = [aim[0] - pl.x, aim[1] - pl.y, aim[2] - pl.z];
    let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    pl.yaw = (v[0] / l).atan2(-v[2] / l);
    pl.pitch = (v[1] / l).atan2((v[0] / l).hypot(v[2] / l)) * 0.6;
    let start = now_ms();
    let mut report = String::from("{\"tree\":true,\"hit\":false}");
    // strike its trunk a metre up from all round (as with an axe), until it falls (at most 32 blows)
    for k in 0..32 {
        let a = k as f64 * std::f64::consts::TAU / 8.0 + (k / 8) as f64 * 0.37;
        let from = [pos[0] + a.sin() * 3.0, aim[1] + 0.3, pos[2] + a.cos() * 3.0];
        let v = [aim[0] - from[0], aim[1] - from[1], aim[2] - from[2]];
        let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
        let Some(s) = strike(bk, pt, &ma, &samples, &mut meshes, &mut materials, &mut commands, t, &q, &pl, from, [v[0] / l, v[1] / l, v[2] / l]) else {
            continue;
        };
        report = format!(
            "{{\"tree\":true,\"hit\":true,\"model\":\"{}\",\"blows\":{},\"flew\":{},\"fell\":{},\"ms\":{:.0}}}",
            MODELS.get(s.model as usize).map_or("the ground", |m| m.name),
            s.blows,
            s.flew,
            s.fell,
            now_ms() - start
        );
        if s.fell > 0 {
            break;
        }
    }
    info!("WorldShard break test: {report}");
    page_set_text("wsBreak", &report);
}

/// Draw broken things from their pieces (and hide their whole models); let things mend once their cell goes.
#[allow(clippy::too_many_arguments)]
pub fn update_broken(
    mut commands: Commands,
    mut bk: ResMut<Breakage>,
    mut pt: ResMut<Plants>,
    pl: Res<Player>,
    ma: Res<ModelAssets>,
    mats: Res<Mats>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut ground_mats: ResMut<Assets<GroundMaterial>>,
    mut parts: Query<(&PropPart, &mut Visibility)>,
) {
    let bk = &mut *bk;
    let pt = &mut *pt;
    // dug ground: each changed patch drawn again (its ground with the terrain's look, its cuts flat)
    if bk.patches.values().any(|pa| pa.dirty) {
        if bk.patch_mat.is_none() {
            if let Some(g) = ground_mats.get(&mats.ground).cloned() {
                bk.patch_mat = Some(ground_mats.add(g));
            }
        }
        let caps_mat = caps_material(bk, &mut materials);
        let Some(ground_mat) = bk.patch_mat.clone() else { return };
        for pa in bk.patches.values_mut().filter(|pa| pa.dirty) {
            pa.dirty = false;
            if let Some(e) = pa.entity.take() {
                commands.entity(e).despawn();
            }
            let (pieces, caps) = pa.b.surface_parts();
            let (top, flat) = patch_meshes(&pieces, &caps);
            let tf = Transform::from_xyz((pa.at.x - pl.x) as f32, pa.at.y as f32, (pa.at.z - pl.z) as f32);
            let parent = commands.spawn((Anchor { x: pa.at.x, y: pa.at.y, z: pa.at.z }, tf, Visibility::default())).id();
            if !top.positions.is_empty() {
                let (mesh, aabb) = to_mesh(top);
                commands.spawn((Mesh3d(meshes.add(mesh)), MeshMaterial3d(ground_mat.clone()), aabb, ChildOf(parent)));
            }
            if !flat.positions.is_empty() {
                let (mesh, aabb) = to_mesh(flat);
                commands.spawn((Mesh3d(meshes.add(mesh)), MeshMaterial3d(caps_mat.clone()), aabb, ChildOf(parent)));
            }
            pa.entity = Some(parent);
        }
    }
    let mended: Vec<Key> = bk.broken.keys().filter(|k| !pt.near.contains_key(&k.0)).copied().collect();
    for k in mended {
        if let Some(e) = bk.broken.remove(&k).and_then(|br| br.entity) {
            commands.entity(e).despawn();
        }
    }
    if bk.hide {
        bk.hide = false;
        for (pp, mut vis) in &mut parts {
            if bk.broken.contains_key(&(pp.cell, pp.index)) && *vis != Visibility::Hidden {
                *vis = Visibility::Hidden;
            }
        }
    }
    let caps_mat = caps_material(bk, &mut materials);
    for br in bk.broken.values_mut() {
        if !br.dirty {
            continue;
        }
        br.dirty = false;
        if let Some(e) = br.entity.take() {
            commands.entity(e).despawn();
        }
        let info = &MODELS[br.model as usize];
        let (pieces, caps) = br.b.surface_parts();
        let (part_meshes, cap) = broken_meshes(&pieces, &caps, info.parts.len());
        let tf = Transform {
            translation: Vec3::new((br.at.x - pl.x) as f32, br.at.y as f32, (br.at.z - pl.z) as f32),
            rotation: Quat::from_rotation_y(br.at.yaw as f32),
            scale: Vec3::splat(br.at.scale as f32),
        };
        let parent = commands.spawn((Anchor { x: br.at.x, y: br.at.y, z: br.at.z }, tf, Visibility::default())).id();
        for (k, m) in part_meshes.into_iter().enumerate() {
            if m.positions.is_empty() {
                continue;
            }
            let mat = plant_material(&mut pt.materials, &mut materials, &ma, info.parts[k], br.tint);
            let (mesh, aabb) = to_mesh(m);
            commands.spawn((Mesh3d(meshes.add(mesh)), MeshMaterial3d(mat), aabb, ChildOf(parent)));
        }
        if !cap.positions.is_empty() {
            let (mesh, aabb) = to_mesh(cap);
            commands.spawn((Mesh3d(meshes.add(mesh)), MeshMaterial3d(caps_mat.clone()), aabb, ChildOf(parent)));
        }
        br.entity = Some(parent);
    }
}

/// The pieces in flight: step them, and draw them as one mesh.
pub fn step_flying(time: Res<Time>, mut bk: ResMut<Breakage>, mut meshes: ResMut<Assets<Mesh>>, mut vis: Query<&mut Visibility>) {
    let Some(f) = bk.flying.as_mut() else { return };
    if f.chunks.bits.is_empty() {
        if let Ok(mut v) = vis.get_mut(f.entity) {
            if *v != Visibility::Hidden {
                *v = Visibility::Hidden;
            }
        }
        return;
    }
    f.chunks.step(time.delta_secs().min(0.05) as f64);
    let m = debris_mesh(&f.chunks.mesh());
    if m.positions.is_empty() {
        return;
    }
    let (mesh, _) = to_mesh(m);
    let _ = meshes.insert(&f.mesh, mesh);
    if let Ok(mut v) = vis.get_mut(f.entity) {
        if *v != Visibility::Inherited {
            *v = Visibility::Inherited;
        }
    }
}
