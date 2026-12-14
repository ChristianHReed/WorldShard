//! The workbench in the game (stage 7 of the terrain editor plan, first pass, 2026-12-14; the plot and its tools
//! are `worldshard::workbench`). In the editor (`?editor=1`), **Workbench** opens an empty plot apart from the
//! world: the camera shows only the plot (render layer 1; the world keeps going underneath, unseen), flying round
//! it. While Paint is on, one finger on the right of the screen (or the left button) uses the tool where it
//! presses: add, remove or paint a cube or ball of cubes, pick a colour, a box between two taps, or fill one
//! colour's joined cubes with another. Any model can be the starting point; a build saves as an asset (the page
//! commits it to `data/assets/` on main), and an asset that takes the place of a model is drawn in its place
//! (`voxprops`), here at once and in the live game once it is on main.
//!
//! The page tells the workbench what to do through `localStorage["worldshard-bench"]` (`key=value` parts joined
//! by `|`: tool, shape, size, colour, mirror, model, name, replaces, stuff, sway and `cmd=name:n` for open, close,
//! undo, redo, clear, load, save, openasset); the workbench answers in `window.wsBench`, hands a saved asset over
//! in `window.wsBenchOut` (the command, a new line, the asset in base64) and takes an asset to open from
//! `window.wsBenchIn`.

use std::collections::HashMap;

use bevy::camera::visibility::RenderLayers;
use bevy::prelude::*;
use worldshard::meshgen::{self, MeshData, MODELS};
use worldshard::sculpt::b64_encode;
use worldshard::voxbuild;
use worldshard::workbench::{self as wb, Asset, Bench, ChunkKey, Op};

use crate::editor::Editor;
use crate::voxprops::VoxProps;
use crate::{page_get, page_set_text, page_take_bytes, to_mesh, Anchor, GameWorld, Player};

const CONFIG_KEY: &str = "worldshard-bench";
/// Uses a second while the add, remove and paint tools are held.
const USES: f64 = 8.0;

#[derive(Clone, Copy, PartialEq, Default)]
enum Tool {
    #[default]
    Add,
    Remove,
    Paint,
    Pick,
    Box,
    Fill,
}

#[derive(Resource, Default)]
pub struct Workbench {
    pub on: bool,
    bench: Bench,
    /// the plot's middle at its floor (world metres)
    at: [f64; 3],
    /// where the player was before (x, y, z, yaw, pitch, flying)
    back: Option<(f64, f64, f64, f64, f64, bool)>,
    chunks: HashMap<ChunkKey, Entity>,
    extras: Vec<Entity>,
    mat: Option<Handle<StandardMaterial>>,
    config: String,
    cmd: String,
    tool: Tool,
    ball: bool,
    size: i32,
    colour: u32,
    mirror: bool,
    model: u16,
    name: String,
    replaces: Option<u16>,
    stuff: u8,
    sway: bool,
    undo: Vec<HashMap<ChunkKey, Vec<u32>>>,
    redo: Vec<HashMap<ChunkKey, Vec<u32>>>,
    pointer: Option<u64>,
    stroke: bool,
    since: f64,
    corner: Option<[i32; 3]>,
    status: String,
    note: String,
}

fn parse_colour(v: &str) -> Option<u32> {
    let v = v.trim_start_matches('#');
    let n = u32::from_str_radix(v, 16).ok().filter(|_| v.len() == 6)?;
    Some(n + 1)
}

fn parse_config(wbn: &mut Workbench, text: &str) -> Option<String> {
    let mut cmd = None;
    for part in text.split('|') {
        let Some((k, v)) = part.split_once('=') else { continue };
        match k {
            "tool" => {
                wbn.tool = match v {
                    "remove" => Tool::Remove,
                    "paint" => Tool::Paint,
                    "pick" => Tool::Pick,
                    "box" => Tool::Box,
                    "fill" => Tool::Fill,
                    _ => Tool::Add,
                }
            }
            "shape" => wbn.ball = v == "ball",
            "size" => wbn.size = v.parse::<i32>().unwrap_or(1).clamp(1, 32),
            "colour" => {
                if let Some(c) = parse_colour(v) {
                    wbn.colour = c;
                }
            }
            "mirror" => wbn.mirror = v == "1",
            "model" => wbn.model = v.parse::<u16>().ok().filter(|&m| (m as usize) < MODELS.len()).unwrap_or(0),
            "name" => wbn.name = v.chars().take(80).collect(),
            "replaces" => wbn.replaces = v.parse::<u16>().ok().filter(|&m| (m as usize) < MODELS.len()),
            "stuff" => wbn.stuff = v.parse::<u8>().unwrap_or(0).min(wb::STUFFS.len() as u8 - 1),
            "sway" => wbn.sway = v == "1",
            "cmd" => cmd = Some(v.to_string()),
            _ => {}
        }
    }
    cmd
}

/// The plot's floor: 1 m squares in two greys, 32 × 32 m.
fn floor_mesh() -> MeshData {
    let mut m = MeshData::default();
    let h = wb::HALF as f32 * wb::CELL;
    let n = (2.0 * h) as i32;
    for j in 0..n {
        for i in 0..n {
            let (x0, z0) = (-h + i as f32, -h + j as f32);
            let c = if (i + j) % 2 == 0 { [0.23, 0.25, 0.28, 1.0] } else { [0.30, 0.32, 0.35, 1.0] };
            let base = m.positions.len() as u32;
            for p in [[x0, z0], [x0, z0 + 1.0], [x0 + 1.0, z0 + 1.0], [x0 + 1.0, z0]] {
                m.positions.push([p[0], -0.003, p[1]]);
                m.normals.push([0.0, 1.0, 0.0]);
                m.colors.push(c);
                m.uvs.push([0.0, 0.0]);
            }
            m.indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
        }
    }
    m
}

#[allow(clippy::too_many_arguments)]
pub fn workbench_update(
    mut commands: Commands,
    time: Res<Time>,
    mouse: Res<ButtonInput<MouseButton>>,
    touches: Res<Touches>,
    windows: Query<&Window>,
    cams: Query<(Entity, &Camera, &GlobalTransform), With<Camera3d>>,
    w: Res<GameWorld>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut wbn: ResMut<Workbench>,
    mut ed: ResMut<Editor>,
    mut pl: ResMut<Player>,
    mut vp: ResMut<VoxProps>,
) {
    if !ed.on {
        return;
    }
    let wbn = &mut *wbn;
    if wbn.size == 0 {
        wbn.size = 1;
        wbn.colour = voxbuild::pack([0.55, 0.42, 0.30]);
    }
    // the page's settings and commands
    if let Some(c) = page_get(CONFIG_KEY) {
        if c != wbn.config {
            let cmd = parse_config(wbn, &c);
            wbn.config = c;
            if let Some(cmd) = cmd.filter(|cm| *cm != wbn.cmd) {
                wbn.cmd = cmd.clone();
                let name = cmd.split(':').next().unwrap_or("").to_string();
                match name.as_str() {
                    "open" if !wbn.on => {
                        wbn.on = true;
                        wbn.back = Some((pl.x, pl.y, pl.z, pl.yaw, pl.pitch, pl.fly));
                        // (well above the ground, where the world draws little and nothing is in the way)
                        wbn.at = [pl.x, meshgen::ground_under(&w.0, pl.x, pl.z, pl.y) + 600.0, pl.z];
                        pl.fly = true;
                        pl.x = wbn.at[0];
                        pl.z = wbn.at[2] + 9.0;
                        pl.y = wbn.at[1] + 5.0;
                        pl.yaw = 0.0;
                        pl.pitch = -0.45;
                        for (e, _, _) in &cams {
                            commands.entity(e).insert(RenderLayers::layer(1));
                        }
                        let (m, aabb) = to_mesh(floor_mesh());
                        let mat = materials.add(StandardMaterial { base_color: Color::WHITE, perceptual_roughness: 0.95, ..default() });
                        let at = wbn.at;
                        let floor = commands.spawn((Mesh3d(meshes.add(m)), MeshMaterial3d(mat), aabb, Anchor { x: at[0], y: at[1], z: at[2] }, Transform::default(), Visibility::default(), RenderLayers::layer(1))).id();
                        let light = commands
                            .spawn((DirectionalLight { illuminance: 9000.0, shadow_maps_enabled: false, ..default() }, Transform::from_xyz(0.6, 1.0, 0.8).looking_at(Vec3::ZERO, Vec3::Y), RenderLayers::layer(1)))
                            .id();
                        wbn.extras = vec![floor, light];
                        wbn.bench.dirty.extend(wbn.bench.chunks.keys().copied());
                        wbn.note = "the workbench".into();
                    }
                    "close" if wbn.on => {
                        wbn.on = false;
                        for (e, _, _) in &cams {
                            commands.entity(e).insert(RenderLayers::layer(0));
                        }
                        for e in wbn.extras.drain(..) {
                            commands.entity(e).despawn();
                        }
                        for (_, e) in wbn.chunks.drain() {
                            commands.entity(e).despawn();
                        }
                        if let Some((x, y, z, yaw, pitch, fly)) = wbn.back.take() {
                            pl.x = x;
                            pl.y = y;
                            pl.z = z;
                            pl.yaw = yaw;
                            pl.pitch = pitch;
                            pl.fly = fly;
                        }
                        wbn.note = String::new();
                    }
                    "undo" | "redo" => {
                        let (from, to) = if name == "undo" { (&mut wbn.undo, &mut wbn.redo) } else { (&mut wbn.redo, &mut wbn.undo) };
                        if let Some(snap) = from.pop() {
                            let now = std::mem::replace(&mut wbn.bench.chunks, snap);
                            wbn.bench.dirty.extend(now.keys().copied());
                            wbn.bench.dirty.extend(wbn.bench.chunks.keys().copied());
                            to.push(now);
                        }
                    }
                    "clear" => {
                        wbn.undo.push(wbn.bench.chunks.clone());
                        wbn.bench.clear();
                        wbn.note = "cleared".into();
                    }
                    // a model as cubes to start from
                    "load" => {
                        wbn.undo.push(wbn.bench.chunks.clone());
                        let data = meshgen::model_data(wbn.model);
                        let b = voxbuild::voxelize(&data, wb::CELL);
                        wbn.bench.load(&b);
                        wbn.replaces = Some(wbn.model);
                        wbn.name = MODELS[wbn.model as usize].name.replace('_', " ");
                        wbn.note = format!("{} as {} cubes", wbn.name, wbn.bench.solid());
                    }
                    "save" => match wbn.bench.to_build() {
                        Some(build) => {
                            let asset = Asset { name: wbn.name.clone(), replaces: wbn.replaces, stuff: wbn.stuff, sway: wbn.sway, build };
                            page_set_text("wsBenchOut", &format!("{cmd}\n{}", b64_encode(&wb::asset_to_bytes(&asset))));
                            // (drawn in the model's place here at once)
                            if let Some(m) = asset.replaces {
                                vp.set_override(m, asset.build);
                            }
                            wbn.note = "saving…".into();
                        }
                        None => wbn.note = "nothing to save".into(),
                    },
                    "openasset" => {
                        if let Some(bytes) = page_take_bytes("wsBenchIn") {
                            match wb::asset_from_bytes(&bytes) {
                                Ok(a) => {
                                    wbn.undo.push(wbn.bench.chunks.clone());
                                    wbn.bench.load(&a.build);
                                    (wbn.name, wbn.replaces, wbn.stuff, wbn.sway) = (a.name, a.replaces, a.stuff, a.sway);
                                    wbn.note = format!("opened {}", wbn.name);
                                }
                                Err(e) => wbn.note = format!("could not open it: {e}"),
                            }
                        }
                    }
                    _ => {}
                }
                if wbn.undo.len() > 30 {
                    wbn.undo.remove(0);
                }
            }
        }
    }
    ed.bench = wbn.on;
    if !wbn.on {
        page_status(wbn);
        return;
    }

    // the tool, where the finger, Pencil or mouse presses (while Paint is on)
    let width = windows.iter().next().map(|w| w.width()).unwrap_or(800.0);
    let mut at: Option<Vec2> = None;
    if ed.paint_mode {
        if mouse.just_pressed(MouseButton::Left) {
            wbn.pointer = Some(u64::MAX);
        }
        for tch in touches.iter_just_pressed() {
            if wbn.pointer.is_none() && tch.position().x >= width * 0.45 {
                wbn.pointer = Some(tch.id());
            }
        }
        at = match wbn.pointer {
            Some(u64::MAX) if mouse.pressed(MouseButton::Left) => windows.iter().next().and_then(|w| w.cursor_position()),
            Some(id) if id != u64::MAX => touches.get_pressed(id).map(|t| t.position()),
            _ => None,
        };
    }
    if at.is_none() {
        wbn.pointer = None;
        wbn.stroke = false;
    }
    wbn.since += time.delta_secs_f64();
    if let Some(pos) = at {
        let first = !wbn.stroke;
        let repeat = matches!(wbn.tool, Tool::Add | Tool::Remove | Tool::Paint);
        if (first || repeat) && (first || wbn.since >= 1.0 / USES) {
            wbn.since = 0.0;
            if let Some((_, cam, gt)) = cams.iter().next() {
                if let Ok(ray) = cam.viewport_to_world(gt, pos) {
                    let o = ray.origin;
                    let from = [pl.x + o.x as f64 - wbn.at[0], o.y as f64 - wbn.at[1], pl.z + o.z as f64 - wbn.at[2]];
                    let d = *ray.direction;
                    if let Some((cell, n)) = wbn.bench.ray(from, [d.x as f64, d.y as f64, d.z as f64], 120.0) {
                        if first {
                            wbn.undo.push(wbn.bench.chunks.clone());
                            if wbn.undo.len() > 30 {
                                wbn.undo.remove(0);
                            }
                            wbn.redo.clear();
                        }
                        let floor = cell[1] < 0;
                        let (size, ball, mirror, colour) = (wbn.size, wbn.ball, wbn.mirror, wbn.colour);
                        let next = [cell[0] + n[0], cell[1] + n[1], cell[2] + n[2]];
                        match wbn.tool {
                            // (the shape sits on the face pressed)
                            Tool::Add => {
                                let k = 1 + (size - 1) / 2;
                                wbn.bench.shape([cell[0] + n[0] * k, cell[1] + n[1] * k, cell[2] + n[2] * k], size, ball, Op::Add(colour), mirror);
                            }
                            Tool::Remove if !floor => wbn.bench.shape(cell, size, ball, Op::Remove, mirror),
                            Tool::Paint if !floor => wbn.bench.shape(cell, size, ball, Op::Paint(colour), mirror),
                            Tool::Pick if !floor => {
                                let v = wbn.bench.get(cell[0], cell[1], cell[2]);
                                if v != 0 {
                                    wbn.colour = v;
                                    wbn.note = "colour picked".into();
                                }
                            }
                            Tool::Fill if !floor => {
                                let n = wbn.bench.fill_colour(cell, colour, 2_000_000);
                                wbn.note = format!("{n} cubes filled");
                            }
                            Tool::Box => match wbn.corner.take() {
                                None => {
                                    wbn.corner = Some(next);
                                    wbn.note = "box: now the other corner".into();
                                }
                                Some(a) => {
                                    wbn.bench.fill_box(a, next, Op::Add(colour), mirror);
                                    wbn.note = "box made".into();
                                }
                            },
                            _ => {}
                        }
                    }
                }
            }
        }
        wbn.stroke = true;
    }

    // the chunks changed, drawn again (a few milliseconds a frame)
    let t0 = crate::now_ms();
    let mat = wbn.mat.get_or_insert_with(|| materials.add(StandardMaterial { base_color: Color::WHITE, perceptual_roughness: 0.85, reflectance: 0.2, ..default() })).clone();
    let dirty: Vec<ChunkKey> = wbn.bench.dirty.iter().copied().collect();
    for k in dirty {
        if crate::now_ms() - t0 > 8.0 {
            break;
        }
        wbn.bench.dirty.remove(&k);
        if let Some(e) = wbn.chunks.remove(&k) {
            commands.entity(e).despawn();
        }
        if let Some(m) = wbn.bench.chunk_mesh(k) {
            let (mesh, aabb) = to_mesh(m);
            let at = wbn.at;
            let e = commands.spawn((Mesh3d(meshes.add(mesh)), MeshMaterial3d(mat.clone()), aabb, Anchor { x: at[0], y: at[1], z: at[2] }, Transform::default(), Visibility::default(), RenderLayers::layer(1))).id();
            wbn.chunks.insert(k, e);
        }
    }
    page_status(wbn);
}

/// What the workbench is doing, for the page: on or off, cubes, the colour (rrggbb), the asset's name, what it
/// takes the place of, then a note.
fn page_status(wbn: &mut Workbench) {
    let c = wbn.colour.saturating_sub(1);
    let status = format!(
        "{}|cubes={}|colour={:06x}|name={}|replaces={}|stuff={}|sway={}|{}",
        if wbn.on { "on" } else { "off" },
        if wbn.on { wbn.bench.solid() } else { 0 },
        c,
        wbn.name.replace(['|', '='], " "),
        wbn.replaces.map_or(-1, |m| m as i32),
        wbn.stuff,
        wbn.sway as u8,
        wbn.note
    );
    if status != wbn.status {
        page_set_text("wsBench", &status);
        wbn.status = status;
    }
}
