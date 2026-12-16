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
//! (2026-12-13) Digging now takes 10 cm cubes out of the voxel ground (`worldshard::voxground::Dug`): the chunks a
//! dig reaches are kept as cubes, drawn again by voxels.rs, and the soil flies as cubes. Digs are saved as edits
//! of kind 4 (a ball in world metres); the 8 m patches' digs in older saves (kind 1) are dug the same way.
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
use bevy::prelude::*;

use worldshard::breakage::{broken_meshes, debris_mesh, linear_to_srgb, march, patch_corner, prop_shell, ray_hit, HeightGrid, PartMesh, TexSample, PATCH_DEPTH, STRIDE};
use worldshard::breakage::{blow_scale, piece_litres, Stuff, Tool};
use worldshard::fluid;
use worldshard::meshgen::{self, model, PropKind, Tint, MODELS, PROP_CELL};
use worldshard::save::{Edit, MAX_EDITS};
use worldshard::voxel::shell::{place, prepare, Breakable, Chunks, Cubes, Piece, Place, Shell};
use worldshard::voxground::{self, Dug, VKey};
use worldshard::world::Terrain;

use crate::{now_ms, page_get, page_set_text, plant_material, to_mesh, Anchor, FlyButton, GameWorld, GroundMaterial, ModelAssets, Plants, Player, Quality};

/// How far you can reach to break something (metres).
const REACH: f64 = 9.0;
/// The ball one blow knocks out (radius, metres).
const BLOW_R: f64 = 0.35;
/// The ball one dig takes out of the ground (radius, metres).
const DIG_R: f64 = 0.45;
/// Digs saved earlier are dug again when their ground comes this near.
const PATCH_RESTORE: f64 = 48.0;
/// The page key the smoke test sets to break the nearest tree.
const TEST_KEY: &str = "worldshard-break-test";
/// The page key the smoke test sets to dig a hole in front of the player.
const DIG_KEY: &str = "worldshard-dig-test";
const GATHER_KEY: &str = "worldshard-gather-test";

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

/// What an edit changed: a thing in a cell.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum Thing {
    Prop(Key),
}

struct Broken {
    b: Breakable,
    model: u16,
    tint: Tint,
    at: Place,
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
    /// the ground dug into cubes, and the terrain's points it was worked out from
    pub ground: Dug,
    cache: voxground::Cache,
    /// the terrain's points the editor's brushes worked from (see editor.rs)
    pub edit_cache: voxground::Cache,
    /// digs saved earlier, by the finest chunks they reach, waiting to be dug again; and those done
    pending: HashMap<VKey, Vec<usize>>,
    applied: std::collections::HashSet<usize>,
    /// digs saved as 8 m patches (kind 1), to be turned into digs of the cubes
    old_digs: Vec<usize>,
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
    /// the gathering test: its key, the tree's foot, when it started (on `sim`'s clock), what had been gathered
    /// before, and which step it is on
    gather_test: String,
    gather: Option<([f64; 3], f64, [u64; 3], u8, Key)>,
    /// every blow so far, in order (saved), and each thing's blows
    edits: Vec<Edit>,
    index: HashMap<Thing, Vec<usize>>,
    restore_wait: f32,
    /// squares of ground dug (or dug again from a save) since the water last looked (x0, z0, x1, z1)
    pub dug: Vec<[f64; 4]>,
    /// spots (world x, z) to dig straight down at, a few a frame (the water test's trench)
    pub dig_queue: Vec<[f64; 2]>,
    /// every square dug, in order: the grass and small plants there go (each reader keeps its own place in it)
    pub bare: Vec<[f64; 4]>,
    /// what has been gathered (litres of wood, stone, soil; saved), and the tool in hand
    pub inv: [u64; 3],
    pub tool: Tool,
    /// the flying pieces' own time (seconds): they keep their pace when frames are slow, and the tests go by it
    pub sim: f64,
    /// the 10 cm grid (see `Quality::fine`): things break into finer pieces
    pub fine: bool,
}

impl Breakage {
    /// Starting from a save's edits.
    pub fn with_edits(edits: Vec<Edit>) -> Self {
        let mut b = Breakage::default();
        for e in edits {
            // (kind 2, hardened lava, is the water's: see water.rs; kind 3 is a tree that toppled; 1 and 4 dig)
            match e.kind {
                0 | 3 => b.index.entry(Thing::Prop(((e.a, e.b), e.c as u32))).or_default().push(b.edits.len()),
                1 => b.old_digs.push(b.edits.len()),
                4 => {
                    let n = b.edits.len();
                    b.wait_for(n, e.p, e.r);
                }
                _ => {}
            }
            b.edits.push(e);
        }
        b
    }

    /// Every blow so far, for the save.
    pub fn edits(&self) -> &[Edit] {
        &self.edits
    }

    /// Forget the edits after the first `n` (the editor's playtest: nothing done in it is kept).
    pub fn truncate_edits(&mut self, n: usize) {
        self.edits.truncate(n);
        self.applied.retain(|&i| i < n);
        for v in self.pending.values_mut() {
            v.retain(|&i| i < n);
        }
    }

    /// A dig saved earlier (edit `n`, a ball at `p` of radius `r`), to be dug again once its ground is near.
    fn wait_for(&mut self, n: usize, p: [f64; 3], r: f64) {
        let mut keys: Vec<VKey> = Vec::new();
        for (dx, dz) in [(-r, -r), (r, -r), (-r, r), (r, r)] {
            let k = VKey::of(0, p[0] + dx, p[2] + dz);
            if !keys.contains(&k) {
                keys.push(k);
            }
        }
        for k in keys {
            self.pending.entry(k).or_default().push(n);
        }
    }

    /// A dig: a ball out of the ground (world metres; kind 4).
    fn record_dig(&mut self, p: [f64; 3], r: f64) {
        if self.edits.len() < MAX_EDITS {
            let k = VKey::of(0, p[0], p[2]);
            let n = self.edits.len();
            self.applied.insert(n);
            self.edits.push(Edit { kind: 4, a: k.ix, b: k.iz, c: 0, p, r });
        }
    }

    /// Dig a ball out of the cubes; the squares it changed go to the water and the plants.
    fn carve(&mut self, t: &Terrain, p: [f64; 3], r: f64) -> voxground::Carved {
        let c = self.ground.carve(t, &mut self.cache, p, r);
        for k in &c.chunks {
            let (x0, z0) = k.corner();
            let sq = [x0, z0, x0 + k.size(), z0 + k.size()];
            self.dug.push(sq);
            self.bare.push(sq);
        }
        c
    }

    fn record(&mut self, thing: Thing, p: [f64; 3], r: f64) {
        if self.edits.len() >= MAX_EDITS {
            return;
        }
        let (kind, a, b, c) = match thing {
            Thing::Prop(((i, j), k)) => (0, i, j, k as i64),
        };
        self.index.entry(thing).or_default().push(self.edits.len());
        self.edits.push(Edit { kind, a, b, c, p, r });
    }

    /// A tree that toppled when its foot was dug out (kind 3).
    fn record_topple(&mut self, key: Key, foot: [f64; 3]) {
        if self.edits.len() < MAX_EDITS {
            let thing = Thing::Prop(key);
            self.index.entry(thing).or_default().push(self.edits.len());
            self.edits.push(Edit { kind: 3, a: key.0 .0, b: key.0 .1, c: key.1 as i64, p: foot.map(Edit::snap), r: 1.0 });
        }
    }

    /// A cell of lava hardened to rock (kind 2), at its middle (world metres).
    pub fn record_rock(&mut self, p: [f64; 3]) {
        if self.edits.len() < MAX_EDITS {
            self.edits.push(Edit { kind: 2, a: 0, b: 0, c: 0, p: p.map(Edit::snap), r: fluid::U });
        }
    }

    /// (The dug patches had a material of their own; the voxel ground draws dug ground now.)
    pub fn patch_material(&self) -> Option<&Handle<GroundMaterial>> {
        None
    }
}

/// Where to stand at (x, z): the ground, the bridge deck, or the bottom of a hole dug there.
pub fn stand(bk: &Breakage, t: &Terrain, x: f64, z: f64, y: f64) -> f64 {
    let g = meshgen::stand_height(t, x, z, y);
    let drawn = meshgen::drawn_height(t, x, z);
    if (g - drawn).abs() > 0.05 {
        return g; // (on the bridge deck, not the ground)
    }
    // (from above the sculpted ground, where the editor raised it)
    let top = bk.ground.edits.height_at(x, z).map_or(drawn, |h| h.max(drawn));
    bk.ground.ground(x, z, top + 0.2).unwrap_or(g)
}

/// The ground at (x, z) where it has been dug (the bottom of the hole), or None where it hasn't. `drawn` is the
/// ground as the terrain draws it there.
pub fn dug_ground(bk: &Breakage, x: f64, z: f64, drawn: f64) -> Option<f64> {
    let _ = drawn;
    bk.ground.dug_ground(x, z)
}

/// The squares the terrain leaves out round the player, how high each goes, and how many: none now (dug ground is
/// the voxel ground's).
pub fn hole_rects(_bk: &Breakage, _px: f64, _pz: f64) -> ([Vec4; 16], [Vec4; 4], usize) {
    ([Vec4::ZERO; 16], [Vec4::ZERO; 4], 0)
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
        if *i == Interaction::Pressed && *b == FlyButton::Tool {
            bk.tool = bk.tool.next();
        }
    }
    if keys.just_pressed(KeyCode::KeyB) {
        mode.on = !mode.on;
    }
    if keys.just_pressed(KeyCode::KeyT) {
        bk.tool = bk.tool.next();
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

/// A model's shell, made the first time it is hit (and kept while the game runs).
fn shell_for(bk: &mut Breakage, m: u16, ma: &ModelAssets) -> Option<Arc<Shell>> {
    let fine = bk.fine;
    if let Some(s) = bk.shells.get(&m) {
        return Some(s.clone());
    }
    let info = &MODELS[m as usize];
    let data = ma.data[m as usize].as_ref()?;
    let parts: Vec<PartMesh> = data
        .parts
        .iter()
        .map(|p| PartMesh { positions: p.positions.as_slice(), normals: Some(p.normals.as_slice()), uvs: None, indices: p.indices.as_slice(), tint: [1.0; 3], tex: None, colors: Some(p.srgb.as_slice()) })
        .collect();
    let start = now_ms();
    let shell = prop_shell(&parts, meshgen::cell_for(m, fine));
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
    /// the squares dug (digging)
    dug: Vec<[f64; 4]>,
}

/// What a model is made of, for gathering and for which tool cuts it best.
fn stuff_of(m: u16) -> Stuff {
    match MODELS.get(m as usize).and_then(|k| k.far) {
        Some(PropKind::Rock) | Some(PropKind::House) | Some(PropKind::Mine) => Stuff::Stone,
        _ => Stuff::Wood,
    }
}

/// Pieces lie this long once broken off, for gathering (seconds).
const PIECE_LIFE: f64 = 60.0;

/// Trees standing on ground just dug out from under them fall over (and stay fallen: edit kind 3).
#[allow(clippy::too_many_arguments)]
fn topple_over_holes(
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
    dug: &[[f64; 4]],
) {
    let mut fall: Vec<(Key, meshgen::Placement, [f64; 3])> = Vec::new();
    for &[x0, z0, x1, _] in dug {
        let c = x1 - x0;
        for (&cell, list) in pt.placements.iter() {
            if !pt.near.contains_key(&cell) {
                continue;
            }
            let (cx, cz) = ((cell.0 as f64 + 0.5) * PROP_CELL, (cell.1 as f64 + 0.5) * PROP_CELL);
            for (i, p) in list.iter().enumerate() {
                let tree = p.scale > 0.0 && matches!(MODELS.get(p.model as usize).and_then(|m| m.far), Some(PropKind::Broad) | Some(PropKind::Pine) | Some(PropKind::Dead));
                let foot = [cx + p.pos[0] as f64, p.pos[1] as f64, cz + p.pos[2] as f64];
                if !tree || foot[0] < x0 || foot[0] >= x0 + c || foot[2] < z0 || foot[2] >= z0 + c {
                    continue;
                }
                let key = (cell, i as u32);
                if fall.iter().any(|f| f.0 == key) {
                    continue;
                }
                // dug out: the ground right under its foot is well below it
                if stand(bk, t, foot[0], foot[2], foot[1] + 1.0) < foot[1] - 0.45 {
                    fall.push((key, *p, foot));
                }
            }
        }
    }
    for (key, p, foot) in fall {
        if bk.broken.get(&key).is_some_and(|b| b.b.pieces.is_empty()) {
            continue; // (already down)
        }
        let Some(shell) = shell_for(bk, p.model, ma) else { continue };
        let at = Place { x: foot[0], y: foot[1], z: foot[2], yaw: p.rot as f64, scale: p.scale as f64 };
        let surf = {
            let br = bk.broken.entry(key).or_insert_with(|| Broken { b: Breakable::new(shell.clone()), model: p.model, tint: p.tint, at, entity: None, dirty: false });
            let s = br.b.surface();
            br.b.pieces.clear();
            br.b.blows = br.b.blows.max(1);
            br.dirty = true;
            s
        };
        bk.hide = true;
        bk.record_topple(key, foot);
        let h = MODELS[p.model as usize].height as f64 * p.scale as f64;
        let f = flying_frame(bk, commands, meshes, materials, t, q, pl, foot);
        let rel = Place { x: at.x - f.origin[0], y: at.y - f.origin[1], z: at.z - f.origin[2], yaw: at.yaw, scale: at.scale };
        let placed = place(&surf, STRIDE, &rel);
        // (flying pieces take the position and colour: the first 7 of each vertex's floats)
        let mut t7 = Vec::with_capacity(placed.len() / STRIDE * 7);
        for v in placed.chunks_exact(STRIDE) {
            t7.extend_from_slice(&v[..7]);
        }
        f.chunks.tag = Stuff::Wood.tag();
        f.chunks.topple(&t7, [rel.x, rel.y, rel.z], [rel.x, rel.y + h, rel.z], Some(PIECE_LIFE), 1.0);
        info!("WorldShard: a tree toppled into a hole ({})", MODELS[p.model as usize].name);
    }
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
    // (a new frame where nothing flies, or where the old one is too far off for its ground to be right: what
    // lay there is let go)
    let fresh = bk.flying.as_ref().is_none_or(|f| f.chunks.bits.is_empty() || (f.origin[0] - at[0]).hypot(f.origin[2] - at[2]) > 20.0);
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
    // the ground along the ray (dug cubes as they are now)
    let ground = march(from, dir, REACH, 0.04, |p| match bk.ground.solid(p[0], p[1], p[2]) {
        Some(s) => s,
        None => p[1] <= meshgen::drawn_height(t, p[0], p[2]),
    });
    let ground_t = ground.map_or(f64::INFINITY, |g| g.0);
    // things whose rough bounds the ray passes through, nearest first
    let mut cands: Vec<(f64, Key, meshgen::Placement, [f64; 3])> = Vec::new();
    for &cell in pt.near.keys() {
        let Some(list) = pt.placements.get(&cell) else { continue };
        let (cx, cz) = ((cell.0 as f64 + 0.5) * PROP_CELL, (cell.1 as f64 + 0.5) * PROP_CELL);
        for (i, p) in list.iter().enumerate() {
            if p.model == model::MINE || p.scale <= 0.0 {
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
        let Some(shell) = shell_for(bk, p.model, ma) else { continue };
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
        let s = dig(bk, commands, meshes, materials, t, q, pl, point)?;
        topple_over_holes(bk, pt, ma, samples, meshes, materials, commands, t, q, pl, &s.dug);
        return Some(s);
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
    let stuff = stuff_of(p.model);
    let (lp, r) = (local.map(Edit::snap), Edit::snap(BLOW_R * blow_scale(bk.tool, stuff) / at.scale));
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
    f.chunks.tag = stuff.tag();
    f.chunks.throw_pieces(&gone, STRIDE, &rel, 24.0, 1.4, Some(PIECE_LIFE), Cubes::Shell(&*shell));
    if !falling.is_empty() {
        f.chunks.drop(&falling, STRIDE, &rel, 0.9, 1.1, &fall_caps, Some(&*shell), Some(PIECE_LIFE));
    }
    Some(Strike { model: p.model, fell, flew, blows, dug: Vec::new() })
}

/// Put back things near the player from their edits (a couple at a time), and dig again the digs saved there.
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
    // digs saved as 8 m patches: each blow's middle was in its patch's own frame (from its corner, and from
    // `PATCH_DEPTH` below its lowest corner)
    for n in std::mem::take(&mut bk.old_digs) {
        let e = bk.edits[n];
        let (x0, z0, c) = patch_corner((e.a, e.b));
        let low = [(0.0, 0.0), (c, 0.0), (0.0, c), (c, c)].iter().map(|&(dx, dz)| t.height(x0 + dx, z0 + dz)).fold(f64::INFINITY, f64::min);
        let p = [x0 + e.p[0], low - PATCH_DEPTH + e.p[1], z0 + e.p[2]];
        let p = p.map(Edit::snap);
        let k = VKey::of(0, p[0], p[2]);
        // (saved from now on as a dig of the cubes)
        bk.edits[n] = Edit { kind: 4, a: k.ix, b: k.iz, c: 0, p, r: e.r };
        bk.wait_for(n, p, e.r);
    }
    // digs saved earlier, dug again as their ground comes near (a few chunks at a time)
    let near: Vec<VKey> = bk
        .pending
        .keys()
        .filter(|k| {
            let (cx, cz) = k.centre();
            (cx - pl.x).hypot(cz - pl.z) < PATCH_RESTORE
        })
        .take(4)
        .copied()
        .collect();
    for k in near {
        for n in bk.pending.remove(&k).unwrap_or_default() {
            if bk.applied.insert(n) {
                let e = bk.edits[n];
                bk.carve(t, e.p, e.r);
            }
        }
    }
    let mut todo: Vec<(Thing, Vec<usize>)> = Vec::new();
    for (thing, idx) in &bk.index {
        let want = match *thing {
            Thing::Prop(key) => pt.near.contains_key(&key.0) && !bk.broken.contains_key(&key),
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
                let Some(shell) = shell_for(bk, p.model, ma) else { continue };
                let (cx, cz) = ((key.0 .0 as f64 + 0.5) * PROP_CELL, (key.0 .1 as f64 + 0.5) * PROP_CELL);
                let at = Place { x: cx + p.pos[0] as f64, y: p.pos[1] as f64, z: cz + p.pos[2] as f64, yaw: p.rot as f64, scale: p.scale as f64 };
                let mut b = Breakable::new(shell);
                for i in idx {
                    let e = bk.edits[i];
                    if e.kind == 3 {
                        // it toppled: nothing of it is left standing
                        b.pieces.clear();
                        b.blows = b.blows.max(1);
                        continue;
                    }
                    b.blow(e.p[0], e.p[1], e.p[2], e.r);
                    b.collapse();
                }
                b.fall_caps.clear();
                bk.broken.insert(key, Broken { b, model: p.model, tint: p.tint, at, entity: None, dirty: true });
                bk.hide = true;
            }
        }
    }
}

/// Dig a ball out of the ground at `point` (world): the 10 cm cubes inside it go (the chunks it reaches are kept
/// as cubes from the first dig on), and fly as soil.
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
    let r = Edit::snap(DIG_R * blow_scale(bk.tool, Stuff::Soil));
    let p = point.map(Edit::snap);
    let carved = bk.carve(t, p, r);
    bk.record_dig(p, r);
    let dug: Vec<[f64; 4]> = carved
        .chunks
        .iter()
        .map(|k| {
            let (x0, z0) = k.corner();
            [x0, z0, x0 + k.size(), z0 + k.size()]
        })
        .collect();
    let flew = carved.cubes.len();
    if flew > 0 {
        // each cube as a piece: a tiny triangle of its colour (sRGB) is all a plain cube needs
        let f = flying_frame(bk, commands, meshes, materials, t, q, pl, p);
        f.chunks.tag = Stuff::Soil.tag();
        let pieces: Vec<Arc<Piece>> = carved
            .cubes
            .iter()
            .map(|&(c, col)| {
                let (x, y, z) = (c[0] - 0.05, c[1] - 0.05, c[2] - 0.05);
                let srgb = col.map(|v| linear_to_srgb(v) as f64);
                let mut tri = Vec::with_capacity(3 * STRIDE);
                for (dx, dz) in [(0.0, 0.0), (0.0, 0.1), (0.1, 0.1)] {
                    tri.extend_from_slice(&[x + dx, y + 0.1, z + dz, srgb[0], srgb[1], srgb[2], 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0]);
                }
                Arc::new(Piece::new(x, y, z, 0.1, tri))
            })
            .collect();
        let rel = Place { x: -f.origin[0], y: -f.origin[1], z: -f.origin[2], yaw: 0.0, scale: 1.0 };
        f.chunks.throw_pieces(&pieces, STRIDE, &rel, 24.0, 1.0, Some(PIECE_LIFE), Cubes::Plain);
    }
    Some(Strike { model: u16::MAX, fell: 0, flew, blows: 1, dug })
}

/// The gathering test: with the shovel, dig out the foot of the nearest standing tree so it topples.
fn start_gather_test(bk: &mut Breakage, pt: &Plants, pl: &mut Player) {
    let mut nearest: Option<(f64, [f64; 3], Key)> = None;
    for &cell in pt.near.keys() {
        let Some(list) = pt.placements.get(&cell) else { continue };
        let (cx, cz) = ((cell.0 as f64 + 0.5) * PROP_CELL, (cell.1 as f64 + 0.5) * PROP_CELL);
        for (i, p) in list.iter().enumerate() {
            let key = (cell, i as u32);
            let tree = p.model != model::MINE && p.scale > 0.0 && matches!(MODELS[p.model as usize].far, Some(PropKind::Broad) | Some(PropKind::Pine));
            let pos = [cx + p.pos[0] as f64, p.pos[1] as f64, cz + p.pos[2] as f64];
            let d = (pos[0] - pl.x).hypot(pos[2] - pl.z);
            if tree && !bk.broken.contains_key(&key) && d > 3.0 && d < 40.0 && nearest.is_none_or(|n| d < n.0) {
                nearest = Some((d, pos, key));
            }
        }
    }
    let Some((_, foot, key)) = nearest else {
        page_set_text("wsGather", "{\"tree\":false}");
        return;
    };
    bk.tool = Tool::Shovel;
    // stand back from it and watch: its foot, and round it
    let (dx, dz) = (foot[0] - pl.x, foot[2] - pl.z);
    let d = dx.hypot(dz);
    pl.x = foot[0] - dx / d * 6.0;
    pl.z = foot[2] - dz / d * 6.0;
    pl.yaw = dx.atan2(-dz);
    pl.pitch = 0.1;
    for (ox, oz) in [(0.0, 0.0), (0.5, 0.0), (-0.5, 0.0), (0.0, 0.5), (0.0, -0.5)] {
        bk.dig_queue.push([foot[0] + ox, foot[2] + oz]);
    }
    bk.gather = Some((foot, bk.sim, bk.inv, 0, key));
    info!("WorldShard gather test: digging out the foot of a tree at ({:.1}, {:.1})", foot[0], foot[2]);
}

/// ... then, once it has fallen and lies still, walk over it, and report what was picked up. (It goes by the
/// pieces' own time, as frames can be slow: the smoke test's software rendering.)
fn gather_test_step(bk: &mut Breakage, pl: &mut Player) {
    let Some((foot, t0, before, step, key)) = bk.gather else { return };
    let toppled = bk.broken.get(&key).is_some_and(|b| b.b.pieces.is_empty());
    let age = (bk.sim - t0) * 1000.0;
    if step == 0 && bk.dig_queue.is_empty() && age > 9000.0 {
        // walk along where it fell (the pieces lying there are picked up on the way)
        bk.gather = Some((foot, t0, before, 1, key));
        pl.x = foot[0];
        pl.z = foot[2];
    } else if step == 1 && age > 10_000.0 {
        let fly = bk.flying.as_ref();
        let (lying, still) = fly.map_or((0, 0), |f| (f.chunks.bits.len(), f.chunks.bits.iter().filter(|b| b.still).count()));
        // a few steps on, along the line the tree lay
        if let Some(f) = fly.and_then(|f| f.chunks.bits.iter().max_by(|a, b| a.r.total_cmp(&b.r)).map(|b| (b.x + f.origin[0], b.z + f.origin[2]))) {
            pl.x = f.0;
            pl.z = f.1;
        }
        bk.gather = Some((foot, t0, before, 2, key));
        info!("WorldShard gather test: {lying} pieces lying, {still} still");
    } else if step == 2 && age > 12_000.0 {
        bk.gather = None;
        let got: Vec<u64> = (0..3).map(|k| bk.inv[k] - before[k]).collect();
        let rep = format!("{{\"tree\":true,\"toppled\":{toppled},\"wood\":{},\"stone\":{},\"soil\":{},\"tool\":\"{}\"}}", got[0], got[1], got[2], bk.tool.name());
        info!("WorldShard gather test: {rep}");
        page_set_text("wsGather", &rep);
    }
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
    let gather_test = match page_get(GATHER_KEY) {
        Some(v) if !v.is_empty() && v != bk.gather_test => {
            bk.gather_test = v;
            true
        }
        _ => false,
    };
    if gather_test {
        start_gather_test(bk, pt, &mut pl);
    }
    if bk.gather.is_some() {
        gather_test_step(bk, &mut pl);
    }
    if taps.is_empty() && !test && !dig_test && bk.dig_queue.is_empty() {
        return;
    }
    // spots queued to dig: four blows straight down into the ground at each (the dig test's hole), a few spots
    // a frame; trees whose feet are dug out topple
    let n = bk.dig_queue.len().min(4);
    let spots: Vec<[f64; 2]> = bk.dig_queue.drain(..n).collect();
    for p in spots {
        let surface = meshgen::drawn_height(t, p[0], p[1]);
        for _ in 0..4 {
            let bottom = stand(bk, t, p[0], p[1], surface + 1.0);
            if let Some(s) = dig(bk, &mut commands, &mut meshes, &mut materials, t, &q, &pl, [p[0], bottom, p[1]]) {
                topple_over_holes(bk, pt, &ma, &samples, &mut meshes, &mut materials, &mut commands, t, &q, &pl, &s.dug);
            }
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
        // turn round (away from the tree the break test felled, whose stump is just ahead), dig four times at a
        // spot 3 m ahead with the shovel, then stand in the hole
        bk.tool = Tool::Shovel;
        pl.yaw += std::f64::consts::PI;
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
            let tree = p.model != model::MINE && p.scale > 0.0 && matches!(MODELS[p.model as usize].far, Some(PropKind::Broad) | Some(PropKind::Pine));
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
    bk.tool = Tool::Axe;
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
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut parts: Query<(&PropPart, &mut Visibility)>,
) {
    let bk = &mut *bk;
    let pt = &mut *pt;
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
            let mat = plant_material(&mut pt.materials, &mut materials, info.parts[k], br.tint);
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
pub fn step_flying(time: Res<Time>, pl: Res<Player>, mut bk: ResMut<Breakage>, mut meshes: ResMut<Assets<Mesh>>, mut vis: Query<&mut Visibility>) {
    // the pieces' own time: up to half a second a frame (two seconds a frame during the gathering test: the smoke
    // test's software rendering can take ten seconds a frame or more, and the game's clock gives at most a quarter
    // of a second)
    let stepped = if bk.gather.is_some() { 2.0 } else { (time.delta_secs() as f64).min(0.5) };
    bk.sim += stepped;
    // gathering: pieces lying still where the player walks are picked up
    let got = match bk.flying.as_mut() {
        Some(f) if !pl.fly && !f.chunks.bits.is_empty() => f.chunks.collect(pl.x - f.origin[0], pl.y - crate::EYE - f.origin[1], pl.z - f.origin[2], 1.2),
        _ => Vec::new(),
    };
    for (tag, r) in got {
        if let Some(s) = Stuff::from_tag(tag) {
            // (a whole fallen tree counts for a good armful, not its whole size)
            bk.inv[s as usize] += piece_litres(r).min(500);
        }
    }
    let Some(f) = bk.flying.as_mut() else { return };
    if f.chunks.bits.is_empty() {
        if let Ok(mut v) = vis.get_mut(f.entity) {
            if *v != Visibility::Hidden {
                *v = Visibility::Hidden;
            }
        }
        return;
    }
    // in steps of at most a twentieth of a second, so they keep their pace when frames are slow
    let mut left = stepped;
    while left > 1e-9 {
        let h = left.min(0.05);
        f.chunks.step(h);
        left -= h;
    }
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
