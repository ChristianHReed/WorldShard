//! The editor (stage 4 of the terrain editor plan, first pass, 2026-12-14): a dev tool for the designer, on with
//! `?editor=1` in the page address. The page's editor panel (index.html) picks the 200 m tiles to edit on the map
//! and the brush; this side flies the camera over the tiles, paints with the brush where the finger, Pencil or
//! mouse presses (one finger or the left button paints while Paint is on; the left side of the screen still moves),
//! undoes and redoes, playtests and saves a draft. Stage 6: water brushes (fill to the level where the stroke
//! began, drain, stream) and things (place one, scatter many with a random turn and size, erase).
//!
//! The page tells the game what to do through `localStorage["worldshard-editor"]`, a line of `key=value` parts
//! joined by `|`: `tiles=tx,tz;tx,tz`, `brush=raise|lower|smooth|flatten|paint|fill|drain|stream|place|scatter|
//! erase`, `ground=k`, `model=m`, `size` (metres), `strength` (0 to 1), `paint=1|0`, and `cmd=name:n` (undo, redo,
//! go, playtest, stop, save, discard, publish; `n` counts up so the same command can be given again). The game
//! answers in `window.wsEditor` (what it is doing) and `window.wsEditorModels` (the things it can place), and hands
//! the page its draft (each tile's edits in base64: `tx,tz:…;tx,tz:…`) to keep.

use std::collections::HashSet;

use bevy::prelude::*;

use worldshard::meshgen;
use worldshard::meshgen::{model, MODELS};
use worldshard::sculpt::{b64_decode, b64_encode, tile_name, Brush, Snapshot, Thing, GROUNDS};
use worldshard::voxground::{self, Dug, VKey, TILE};

use crate::breaking::{self, Breakage};
use crate::livetiles::LiveTiles;
use crate::{page_get, page_has, page_read, page_set_text, GameWorld, Player, EYE};

const CONFIG_KEY: &str = "worldshard-editor";
/// Dabs a second while a brush is held.
const DABS: f64 = 20.0;

#[derive(Resource, Default)]
pub struct Editor {
    pub on: bool,
    started: bool,
    /// the draft (kept by the page, gzipped in IndexedDB) has been loaded
    draft_loaded: bool,
    config: String,
    cmd: String,
    pub tiles: HashSet<(i64, i64)>,
    brush: Option<Tool>,
    model: u16,
    rng: u64,
    models_sent: bool,
    ground: u8,
    size: f64,
    strength: f64,
    /// one finger (or the left button) paints, rather than turning the camera
    pub paint_mode: bool,
    /// the workbench is open (its tools take the presses, not the brushes)
    pub bench: bool,
    /// the touch (or `u64::MAX` the mouse) painting now
    pub pointer: Option<u64>,
    since_dab: f64,
    stroke_target: Option<f32>,
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
    /// playtesting: the ground and the number of edits (digs, breaks) as they were before
    playtest: Option<(Dug, usize)>,
    status: String,
    note: String,
}

/// What the brush does: a column brush (sculpt, paint, water) or things.
#[derive(Clone, Copy, PartialEq)]
enum Tool {
    Column(Brush),
    /// one thing where the stroke begins
    Place,
    /// things sprayed round the brush while it is held
    Scatter,
    /// things taken away under the brush
    Erase,
}

impl Editor {
    fn random(&mut self) -> f64 {
        // (xorshift)
        if self.rng == 0 {
            self.rng = 0x9E37_79B9_7F4A_7C15 ^ (crate::now_ms() as u64);
        }
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 7;
        self.rng ^= self.rng << 17;
        (self.rng >> 11) as f64 / (1u64 << 53) as f64
    }

    fn allowed(&self, k: &VKey) -> bool {
        let (x, z) = k.corner();
        self.tiles.contains(&voxground::tile_of(x + 1.0, z + 1.0))
    }
}

/// Is the editor switched on in the page address?
pub fn editor_wanted() -> bool {
    #[cfg(target_arch = "wasm32")]
    {
        return web_sys::window()
            .and_then(|w| w.location().search().ok())
            .is_some_and(|s| s.trim_start_matches('?').split('&').any(|kv| kv == "editor=1"));
    }
    #[allow(unreachable_code)]
    false
}

fn parse_config(ed: &mut Editor, text: &str) -> Option<String> {
    let mut cmd = None;
    for part in text.split('|') {
        let Some((k, v)) = part.split_once('=') else { continue };
        match k {
            "tiles" => {
                ed.tiles = v
                    .split(';')
                    .filter_map(|t| {
                        let (a, b) = t.split_once(',')?;
                        Some((a.trim().parse().ok()?, b.trim().parse().ok()?))
                    })
                    .collect();
            }
            "brush" => {
                ed.brush = match v {
                    "raise" => Some(Tool::Column(Brush::Raise)),
                    "lower" => Some(Tool::Column(Brush::Lower)),
                    "smooth" => Some(Tool::Column(Brush::Smooth)),
                    "flatten" => Some(Tool::Column(Brush::Flatten(0.0))),
                    "paint" => Some(Tool::Column(Brush::Paint(0))),
                    "fill" => Some(Tool::Column(Brush::Fill(0.0))),
                    "drain" => Some(Tool::Column(Brush::Drain)),
                    "stream" => Some(Tool::Column(Brush::Stream)),
                    "place" => Some(Tool::Place),
                    "scatter" => Some(Tool::Scatter),
                    "erase" => Some(Tool::Erase),
                    _ => None,
                }
            }
            "model" => ed.model = v.parse::<u16>().ok().filter(|&m| (m as usize) < MODELS.len()).unwrap_or(0),
            "ground" => ed.ground = v.parse::<u8>().unwrap_or(0).min(GROUNDS.len() as u8 - 1),
            "size" => ed.size = v.parse::<f64>().unwrap_or(3.0).clamp(0.3, 25.0),
            "strength" => ed.strength = v.parse::<f64>().unwrap_or(0.5).clamp(0.02, 1.0),
            "paint" => ed.paint_mode = v == "1",
            "cmd" => cmd = Some(v.to_string()),
            _ => {}
        }
    }
    cmd
}

/// The draft: each tile's edits.
fn draft_text(bk: &Breakage) -> String {
    bk.ground.edits.tiles().iter().map(|&(a, b)| format!("{a},{b}:{}", b64_encode(&bk.ground.edits.to_bytes((a, b))))).collect::<Vec<_>>().join(";")
}

fn load_draft(bk: &mut Breakage, text: &str) -> usize {
    let mut n = 0;
    for part in text.split(';') {
        let Some((_, data)) = part.split_once(':') else { continue };
        if let Some(bytes) = b64_decode(data) {
            if bk.ground.edits.from_bytes(&bytes).is_ok() {
                n += 1;
            }
        }
    }
    n
}

/// Where a ray from `from` along `dir` first meets the ground (dug, sculpted or as generated), within 400 m.
fn ground_hit(bk: &Breakage, t: &worldshard::world::Terrain, from: Vec3, dir: Vec3, px: f64, pz: f64) -> Option<[f64; 3]> {
    let (mut d, mut last_above) = (0.0f64, f64::MAX);
    while d < 400.0 {
        let p = [px + (from.x + dir.x * d as f32) as f64, (from.y + dir.y * d as f32) as f64, pz + (from.z + dir.z * d as f32) as f64];
        let g = breaking::stand(bk, t, p[0], p[2], p[1] + 0.5);
        let above = p[1] - g;
        if above <= 0.0 {
            // back up to where it crossed
            let f = if last_above.is_finite() && last_above > 0.0 { last_above / (last_above - above) } else { 1.0 };
            let step = (d * 0.01).max(0.1);
            let dd = d - step * (1.0 - f);
            return Some([px + (from.x + dir.x * dd as f32) as f64, g, pz + (from.z + dir.z * dd as f32) as f64]);
        }
        last_above = above;
        d += (d * 0.01).max(0.1);
    }
    None
}

#[allow(clippy::too_many_arguments)]
pub fn editor_update(
    time: Res<Time>,
    mouse: Res<ButtonInput<MouseButton>>,
    touches: Res<Touches>,
    windows: Query<&Window>,
    ui: Query<&Interaction>,
    cams: Query<(&Camera, &GlobalTransform), With<Camera3d>>,
    w: Res<GameWorld>,
    mut ed: ResMut<Editor>,
    mut bk: ResMut<Breakage>,
    mut pl: ResMut<Player>,
    lt: Res<LiveTiles>,
) {
    if !ed.started {
        ed.started = true;
        ed.on = editor_wanted();
        ed.size = 3.0;
        ed.strength = 0.5;
    }
    if !ed.on {
        return;
    }
    // the things it can place, for the page's list (once)
    if !ed.models_sent {
        ed.models_sent = true;
        let list: Vec<String> = MODELS.iter().enumerate().filter(|(i, _)| *i as u16 != model::MINE).map(|(i, m)| format!("{i}:{}", m.name)).collect();
        page_set_text("wsEditorModels", &list.join(";"));
    }
    // the draft, once the page has read it (`window.wsEditorDraftIn`: "" when there is none)
    if !ed.draft_loaded && page_has("wsEditorDraftIn") {
        ed.draft_loaded = true;
        let d = page_read("wsEditorDraftIn").unwrap_or_default();
        page_set_text("wsEditorDraftIn", "");
        let n = load_draft(&mut bk, &d);
        if n > 0 {
            ed.note = format!("draft of {n} tile(s) loaded");
        }
    }
    let t = &w.0;
    // the page's settings and commands
    if let Some(c) = page_get(CONFIG_KEY) {
        if c != ed.config {
            let cmd = parse_config(&mut ed, &c);
            ed.config = c;
            if let Some(cmd) = cmd.filter(|cm| *cm != ed.cmd) {
                ed.cmd = cmd.clone();
                let name = cmd.split(':').next().unwrap_or("").to_string();
                run_command(&name, &cmd, &mut ed, &mut bk, &mut pl, t, &lt);
            }
        }
    }

    // painting: the left button, or a touch on the right of the screen, while Paint is on
    let width = windows.iter().next().map(|w| w.width()).unwrap_or(800.0);
    let ui_busy = ui.iter().any(|i| *i != Interaction::None);
    let mut at: Option<(Vec2, f64)> = None;
    if ed.paint_mode && ed.brush.is_some() && ed.playtest.is_none() && !ed.bench {
        if mouse.just_pressed(MouseButton::Left) && !ui_busy {
            ed.pointer = Some(u64::MAX);
        }
        for tch in touches.iter_just_pressed() {
            if ed.pointer.is_none() && !ui_busy && tch.position().x >= width * 0.45 {
                ed.pointer = Some(tch.id());
            }
        }
        match ed.pointer {
            Some(u64::MAX) if mouse.pressed(MouseButton::Left) => {
                at = windows.iter().next().and_then(|w| w.cursor_position()).map(|c| (c, 1.0));
            }
            Some(id) if id != u64::MAX => {
                if let Some(tch) = touches.get_pressed(id) {
                    // (the Pencil's pressure sets how hard it paints)
                    let force = tch.force().map_or(1.0, |f| match f {
                        bevy::input::touch::ForceTouch::Calibrated { force, max_possible_force, .. } => (force / max_possible_force.max(1e-6)).clamp(0.15, 1.0),
                        bevy::input::touch::ForceTouch::Normalized(v) => v.clamp(0.15, 1.0),
                    });
                    at = Some((tch.position(), force));
                }
            }
            _ => {}
        }
        if at.is_none() {
            ed.pointer = None;
            ed.stroke_target = None;
        }
    } else {
        ed.pointer = None;
        ed.stroke_target = None;
    }
    ed.since_dab += time.delta_secs_f64();
    if let (Some((pos, pressure)), Some(tool)) = (at, ed.brush) {
        if ed.since_dab >= 1.0 / DABS {
            ed.since_dab = 0.0;
            if let Ok((cam, gt)) = cams.single() {
                if let Ok(ray) = cam.viewport_to_world(gt, pos) {
                    if let Some(hit) = ground_hit(&bk, t, ray.origin, *ray.direction, pl.x, pl.z) {
                        // the first dab of a stroke: what to undo to, and the height flatten and fill work towards
                        let first = ed.stroke_target.is_none();
                        if first {
                            let snap = bk.ground.edits.snapshot();
                            ed.undo.push(snap);
                            if ed.undo.len() > 30 {
                                ed.undo.remove(0);
                            }
                            ed.redo.clear();
                            ed.stroke_target = Some(hit[1] as f32);
                        }
                        match tool {
                            Tool::Column(brush) => {
                                let b = match brush {
                                    Brush::Flatten(_) => Brush::Flatten(ed.stroke_target.unwrap_or(hit[1] as f32)),
                                    Brush::Fill(_) => Brush::Fill(ed.stroke_target.unwrap_or(hit[1] as f32)),
                                    Brush::Paint(_) => Brush::Paint(ed.ground),
                                    other => other,
                                };
                                // raise and lower: up to 2 m a second; smooth and flatten: up to most of the way a second
                                let s = match b {
                                    Brush::Raise | Brush::Lower => ed.strength * 2.0 / DABS,
                                    _ => (ed.strength * 4.0 / DABS).min(1.0),
                                } * pressure;
                                let (size, allowed) = (ed.size, |k: &VKey| ed.allowed(k));
                                let bk = &mut *bk;
                                let mut cache = std::mem::take(&mut bk.edit_cache);
                                bk.ground.edits.dab(t, &mut cache, b, hit[0], hit[2], size, s, &allowed);
                                bk.edit_cache = cache;
                                bk.edit_cache.trim(200_000);
                            }
                            Tool::Place => {
                                if first && ed.tiles.contains(&voxground::tile_of(hit[0], hit[2])) {
                                    let th = new_thing(&mut ed, hit[0], hit[2]);
                                    bk.ground.edits.place(th);
                                }
                            }
                            // a few tries a dab (more with strength), each kept only clear of the things placed
                            // already (by the thing's size: a tree's crown, a house's walls)
                            Tool::Scatter => {
                                let tries = 1 + (ed.strength * pressure * 4.0) as usize;
                                let gap = (MODELS[ed.model as usize].height as f64 * 0.35).clamp(0.6, 8.0);
                                for _ in 0..tries {
                                    let (a, d) = (ed.random() * std::f64::consts::TAU, ed.size * ed.random().sqrt());
                                    let (x, z) = (hit[0] + a.cos() * d, hit[2] + a.sin() * d);
                                    if ed.tiles.contains(&voxground::tile_of(x, z)) && !bk.ground.edits.placed_near(x, z, gap) {
                                        let th = new_thing(&mut ed, x, z);
                                        bk.ground.edits.place(th);
                                    }
                                }
                            }
                            Tool::Erase => {
                                let tiles = ed.tiles.clone();
                                bk.ground.edits.erase(hit[0], hit[2], ed.size, &|tile| tiles.contains(&tile));
                            }
                        }
                    }
                }
            }
        }
    }

    // what it is doing, for the page
    let brush_name = match ed.brush {
        Some(Tool::Column(Brush::Raise)) => "raise",
        Some(Tool::Column(Brush::Lower)) => "lower",
        Some(Tool::Column(Brush::Smooth)) => "smooth",
        Some(Tool::Column(Brush::Flatten(_))) => "flatten",
        Some(Tool::Column(Brush::Paint(_))) => "paint",
        Some(Tool::Column(Brush::Fill(_))) => "fill",
        Some(Tool::Column(Brush::Drain)) => "drain",
        Some(Tool::Column(Brush::Stream)) => "stream",
        Some(Tool::Place) => "place",
        Some(Tool::Scatter) => "scatter",
        Some(Tool::Erase) => "erase",
        None => "none",
    };
    let names: Vec<String> = {
        let mut v: Vec<&(i64, i64)> = ed.tiles.iter().collect();
        v.sort();
        v.iter().map(|&&k| worldshard::sculpt::tile_name(k)).collect()
    };
    let status = format!(
        "{}|tiles={}|brush={}|undo={}|redo={}|edited={}|{}",
        if ed.playtest.is_some() { "playtest" } else { "editing" },
        names.join(" "),
        brush_name,
        ed.undo.len(),
        ed.redo.len(),
        bk.ground.edits.tiles().len(),
        ed.note
    );
    if status != ed.status {
        page_set_text("wsEditor", &status);
        ed.status = status;
    }
}

fn run_command(name: &str, id: &str, ed: &mut Editor, bk: &mut Breakage, pl: &mut Player, t: &worldshard::world::Terrain, lt: &LiveTiles) {
    match name {
        "undo" => {
            if let Some(prev) = ed.undo.pop() {
                let now = bk.ground.edits.restore(prev);
                let was = tiles_of(&now);
                ed.redo.push(now);
                mark_all(bk, ed, &was);
                ed.note = "undone".into();
            }
        }
        "redo" => {
            if let Some(next) = ed.redo.pop() {
                let now = bk.ground.edits.restore(next);
                let was = tiles_of(&now);
                ed.undo.push(now);
                mark_all(bk, ed, &was);
                ed.note = "redone".into();
            }
        }
        // fly over the middle of the tiles picked, looking down at them
        "go" => {
            if !ed.tiles.is_empty() {
                let n = ed.tiles.len() as f64;
                let (sx, sz) = ed.tiles.iter().fold((0.0, 0.0), |a, &(x, z)| (a.0 + (x as f64 + 0.5) * TILE, a.1 + (z as f64 + 0.5) * TILE));
                let (x, z) = (sx / n, sz / n);
                pl.x = x;
                pl.z = z + 60.0;
                pl.fly = true;
                pl.y = meshgen::ground_under(t, x, z, 1e6) + 70.0;
                pl.yaw = 0.0;
                pl.pitch = -0.75;
                ed.note = "over the tiles".into();
            }
        }
        "playtest" => {
            if ed.playtest.is_none() {
                ed.playtest = Some((bk.ground.clone(), bk.edits().len()));
                pl.fly = false;
                pl.y = breaking::stand(bk, t, pl.x, pl.z, pl.y) + EYE;
                ed.note = "playtest: nothing done now is kept".into();
            }
        }
        "stop" => {
            if let Some((ground, n)) = ed.playtest.take() {
                // the ground as it was, but its count of changes goes on (so what was dug in the playtest is
                // drawn again too)
                let (start, mut rev) = (ground.edits.rev, bk.ground.edits.rev);
                let since: Vec<[f64; 4]> = bk.ground.edits.changed.iter().filter(|(r, _)| *r > start).map(|(_, q)| *q).collect();
                let changed = std::mem::take(&mut bk.ground.edits.changed);
                bk.ground = ground;
                bk.ground.edits.changed = changed;
                for q in since {
                    rev += 1;
                    bk.ground.edits.changed.push((rev, q));
                }
                bk.ground.edits.rev = rev;
                bk.truncate_edits(n);
                mark_all(bk, ed, &[]);
                pl.fly = true;
                pl.y += 30.0;
                ed.note = "back to editing".into();
            }
        }
        // the draft goes to the page (`window.wsEditorDraftOut`: the command, a new line, the draft), which keeps it
        "save" => {
            let text = draft_text(bk);
            page_set_text("wsEditorDraftOut", &format!("{id}\n{text}"));
            ed.note = format!("draft saved ({} tile(s))", bk.ground.edits.tiles().len());
        }
        // back to the tiles as they are on main (the page throws its draft away)
        "discard" => {
            let was = bk.ground.edits.tiles();
            bk.ground.edits.chunks.clear();
            bk.ground.edits.things.clear();
            for b in lt.main.values() {
                let _ = bk.ground.edits.from_bytes(b);
            }
            ed.undo.clear();
            ed.redo.clear();
            mark_all(bk, ed, &was);
            ed.note = "draft discarded".into();
        }
        // Save and replace on main: the tiles picked, each as a file (empty: back to the ground as generated),
        // for the page to commit (`window.wsEditorPublish`)
        "publish" => {
            let mut tiles: Vec<(i64, i64)> = ed.tiles.iter().copied().collect();
            tiles.sort();
            let parts: Vec<String> = tiles
                .iter()
                .map(|&tile| {
                    let data = if bk.ground.edits.has_tile(tile) { b64_encode(&bk.ground.edits.to_bytes(tile)) } else { String::new() };
                    format!("{{\"tx\":{},\"tz\":{},\"name\":\"{}\",\"data\":\"{}\"}}", tile.0, tile.1, tile_name(tile), data)
                })
                .collect();
            page_set_text("wsEditorPublish", &format!("{{\"id\":\"{id}\",\"tiles\":[{}]}}", parts.join(",")));
            ed.note = format!("replacing {} tile(s) on main…", tiles.len());
        }
        _ => {}
    }
}

/// The tiles a snapshot of the edits holds.
fn tiles_of(s: &Snapshot) -> Vec<(i64, i64)> {
    let per = (TILE / 4.0) as i64;
    let mut v: Vec<(i64, i64)> = s.chunks.keys().map(|k| (k.ix.div_euclid(per), k.iz.div_euclid(per))).collect();
    v.extend(s.things.keys().copied());
    v.sort();
    v.dedup();
    v
}

/// A thing of the model picked at (x, z), turned at random and a little bigger or smaller.
fn new_thing(ed: &mut Editor, x: f64, z: f64) -> Thing {
    let yaw = (ed.random() * std::f64::consts::TAU) as f32;
    let scale = (0.85 + ed.random() * 0.3) as f32;
    Thing { model: ed.model, x, z, lift: 0.0, yaw, scale }
}

/// Everything in the tiles picked, every edited tile and the `extra` tiles is drawn again.
fn mark_all(bk: &mut Breakage, ed: &Editor, extra: &[(i64, i64)]) {
    let mut tiles: HashSet<(i64, i64)> = ed.tiles.clone();
    tiles.extend(bk.ground.edits.tiles());
    tiles.extend(extra.iter().copied());
    for tile in tiles {
        bk.ground.edits.mark_tile(tile);
    }
}
