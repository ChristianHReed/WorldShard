//! WorldShard — the playable game (Bevy).
//!
//! The island is the size of Australia, so the world is streamed: terrain
//! chunks get finer near the camera, trees and grass appear around the
//! player, and everything is drawn relative to the camera so 32-bit floats
//! stay precise thousands of kilometres from the centre. The world itself,
//! its meshes, the day/night maths and the save format all come from the
//! engine-independent `worldshard` library.

// a Windows release build opens as a game window only, without a console
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use bevy::asset::{AssetMetaCheck, RenderAssetUsages};
use bevy::input::mouse::MouseMotion;
use bevy::camera::primitives::Aabb;
use bevy::light::{CascadeShadowConfigBuilder, DirectionalLightShadowMap, NotShadowCaster};
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::pbr::{DistanceFog, ExtendedMaterial, FogFalloff, MaterialExtension};
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, ShaderType};
use bevy::shader::ShaderRef;
use bevy::render::render_resource::TextureFormat;
use bevy::render::view::{ColorGrading, ColorGradingGlobal, ColorGradingSection};
use bevy::window::WindowResolution;

use worldshard::lod::{self, NodeKey};
use worldshard::bridge;
use worldshard::landmarks;
use worldshard::meshgen::{self, model, MeshData, Placement, PropKinds, Tint, DETAIL_CELL, GRASS_CELL, MODELS, PROP_CELL};
use worldshard::maptiles::{self, MapTile};
use worldshard::places::places;
use worldshard::save::{SaveData, STORAGE_KEY};
use worldshard::sky::{clock_rate, clock_text, sun_state};
use worldshard::tiles::{self, Eye, Horizon, Stamp, Tops};
use worldshard::world::WALL_R;
use worldshard::world::Terrain;
use worldshard::voxground::Detail;

#[cfg(target_arch = "wasm32")]
use wasm_bindgen::JsValue;

mod breaking;
use breaking::{BreakMode, Breakage, PropPart, TexSamples};

mod water;
mod voxels;
mod voxprops;
mod editor;
mod livetiles;
mod workbench;

// Pulled in only to switch on browser randomness for Bevy's dependencies.
#[cfg(target_arch = "wasm32")]
use {getrandom as _, getrandom02 as _};

const EYE: f64 = 1.7;
/// Trees and rocks are drawn this far around the player; grass closer.
/// How much detail to draw. Phones get less, so they don't run out of memory.
#[derive(Resource, Clone, Copy, Debug)]
struct Quality {
    /// Render resolution as a multiple of CSS pixels (None: the device's own).
    scale: Option<f32>,
    split_k: f64,
    prop_radius: f64,
    /// Real tree and rock models within this distance (stand-ins beyond).
    near_radius: f64,
    /// Flowers, ferns, clover, mushrooms and grass clumps.
    detail_radius: f64,
    grass_radius: f64,
    msaa: bool,
    /// Sun shadows reach this far from the camera (0: off), in this many steps.
    shadow_distance: f32,
    cascades: usize,
    shadow_map: usize,
    /// Land is drawn this far (metres).
    view: f64,
    /// The 10 cm grid (single grass blades and flowers, finer breaking); phones use 20 cm.
    fine: bool,
    /// The voxel ground round the player (see voxels.rs); None: smooth land everywhere.
    vox: Option<Detail>,
    name: &'static str,
}

/// The quality this device starts with; the settings sliders adjust from it.
#[derive(Resource, Clone, Copy)]
struct DeviceQuality(Quality);

impl Quality {
    fn detect() -> Quality {
        let full = Quality { scale: None, split_k: lod::SPLIT_K, prop_radius: 520.0, near_radius: 100.0, detail_radius: 44.0, grass_radius: 56.0, msaa: true, shadow_distance: 400.0, cascades: 1, shadow_map: 2048, view: lod::DEFAULT_VIEW, fine: true, vox: Some(Detail::FULL), name: "full" };
        #[cfg(target_arch = "wasm32")]
        {
            let Some(w) = web_sys::window() else { return full };
            let dpr = w.device_pixel_ratio() as f32;
            let iw = w.inner_width().ok().and_then(|v| v.as_f64()).unwrap_or(1280.0);
            let ih = w.inner_height().ok().and_then(|v| v.as_f64()).unwrap_or(800.0);
            let lite = w
                .local_storage()
                .ok()
                .flatten()
                .and_then(|s| s.get_item("worldshard-quality").ok().flatten())
                .map_or(false, |v| v == "lite");
            let phone = iw.min(ih) < 700.0;
            if lite {
                return Quality { scale: Some(dpr.min(0.75)), split_k: 0.6, prop_radius: 200.0, near_radius: 50.0, detail_radius: 0.0, grass_radius: 0.0, msaa: false, shadow_distance: 0.0, cascades: 1, shadow_map: 512, view: 2_600_000.0 * worldshard::world::S, fine: false, vox: Some(Detail::LITE), name: "lite" };
            }
            if phone {
                return Quality { scale: Some(dpr.min(1.0)), split_k: 0.8, prop_radius: 320.0, near_radius: 70.0, detail_radius: 30.0, grass_radius: 40.0, msaa: true, shadow_distance: 160.0, cascades: 1, shadow_map: 1024, view: lod::DEFAULT_VIEW, fine: false, vox: Some(Detail::PHONE), name: "phone" };
            }
            return Quality { scale: Some(dpr.min(1.5)), ..full };
        }
        #[allow(unreachable_code)]
        full
    }
}
/// Test switches in the page address, for tracking down a graphics problem on
/// one device: `?msaa=0` turns off edge smoothing, `?tonemap=0` the colour
/// pass, `?indirect=0` drawing driven by the graphics chip. (`&` joins them.)
fn switched_off(name: &str) -> bool {
    #[cfg(target_arch = "wasm32")]
    {
        let want = format!("{name}=0");
        return web_sys::window()
            .and_then(|w| w.location().search().ok())
            .map_or(false, |s| s.trim_start_matches('?').split('&').any(|kv| kv == want));
    }
    #[allow(unreachable_code)]
    {
        let _ = name;
        false
    }
}

/// Fly-through speeds (metres per second).
const FLY_SPEEDS: [f64; 4] = [30.0, 300.0, 3000.0, 30000.0];

// ---------------------------------------------------------------------
// Resources and components
// ---------------------------------------------------------------------

#[derive(Resource)]
struct GameWorld(Terrain);

#[derive(Resource)]
struct Kinds(PropKinds);

/// Haze that is thick near the ground and thins with height: distant
/// lowlands fade into the sky while far summits stay visible.
/// (twice as thick and half as high as for the full-size world, so far land fades the same way at half the
/// distance; near by the difference is too small to see)
const HAZE_DENSITY: f32 = 5.6e-6;
const HAZE_SCALE_HEIGHT: f32 = 4000.0;

/// Terrain material: standard lighting plus the height haze (haze.wesl).
/// All in one uniform block: WebGL2 allows only 14 per shader and Bevy's
/// standard lighting already uses most of them.
#[derive(Asset, AsBindGroup, Reflect, Debug, Clone)]
struct Haze {
    #[uniform(100)]
    u: HazeUniform,
}

#[derive(ShaderType, Reflect, Debug, Clone)]
struct HazeUniform {
    color: Vec4,
    params: Vec4,
    /// toward the sun (xyz), shadow strength (w)
    sun_dir: Vec4,
    /// sunlight colour (rgb), how much the haze glows toward the sun (w)
    sun_col: Vec4,
    /// the region's ground mist: density, thickness, ground height
    mist: Vec4,
    mist_col: Vec4,
    /// the big peaks, two entries each (see haze.wesl)
    peaks: [Vec4; 24],
    /// ground detail and surf: x, z the camera's position (wrapped every
    /// 4,096 m), y seconds (wrapped), w detail strength
    detail: Vec4,
    /// dug ground: the squares the terrain leaves out (x0, z0, x1, z1 from
    /// the camera), as the dug patches draw their own ground there
    holes: [Vec4; 16],
    /// how high each hole goes (4 a vec4): above it (the bridge deck) is kept
    holes_top: [Vec4; 4],
    /// x: how many holes; y: 1 on the dug patches' own material (which
    /// doesn't leave them out); z: what this material draws (0 ground,
    /// 1 voxel water, 2 the world's water, 3 lava, 4 the waves' surface)
    holes_n: Vec4,
    /// the waves' field (x0, z0, x1, z1 from the camera): the world's flat
    /// sea leaves it out, as the waves draw the sea there
    waves: Vec4,
    /// the sky overhead (linear), for the water's reflections
    sky: Vec4,
    /// the voxel ground's square (x0, z0, x1, z1 from the camera): the smooth land (holes_n.w 2) leaves it
    /// out, as the voxel ground draws it there; empty (x1 <= x0) when there is none
    vzone: Vec4,
}

/// The sky dome and the Cloudwall: their own shader (sky.wesl).
#[derive(Asset, AsBindGroup, Reflect, Debug, Clone)]
struct SkyExt {
    #[uniform(100)]
    u: SkyUniform,
}

#[derive(ShaderType, Reflect, Debug, Clone, Default)]
struct SkyUniform {
    sun: Vec4,
    sun_col: Vec4,
    zenith: Vec4,
    /// w: 0 = sky, 1 = Cloudwall
    horizon: Vec4,
    cam: Vec4,
    haze: Vec4,
    misc: Vec4,
}

impl MaterialExtension for SkyExt {
    fn fragment_shader() -> ShaderRef {
        "shaders/sky.wesl".into()
    }
}

type SkyMaterial = ExtendedMaterial<StandardMaterial, SkyExt>;

#[derive(Resource)]
struct SkyMats {
    dome: Handle<SkyMaterial>,
    wall: Handle<SkyMaterial>,
}

/// Each region's ground mist (first pass): density per metre, thickness in
/// metres, colour. Indexed like `REGIONS`: North, Northeast, Southeast,
/// South, Southwest, Northwest.
const MIST: [(f32, f32, [f32; 3]); 6] = [
    (0.0, 300.0, [0.80, 0.82, 0.85]),
    (3.0e-5, 700.0, [0.86, 0.74, 0.58]),
    (1.2e-5, 400.0, [0.78, 0.84, 0.86]),
    (8.0e-5, 400.0, [0.56, 0.66, 0.60]),
    (0.0, 300.0, [0.85, 0.85, 0.80]),
    (1.5e-4, 260.0, [0.72, 0.78, 0.76]),
];

impl MaterialExtension for Haze {
    fn fragment_shader() -> ShaderRef {
        "shaders/haze.wesl".into()
    }
    fn deferred_fragment_shader() -> ShaderRef {
        "shaders/haze.wesl".into()
    }
}

type GroundMaterial = ExtendedMaterial<StandardMaterial, Haze>;

/// A water (see-through, both sides) or lava material: the terrain's, whose uniform `sky_and_light` copies in
/// each frame with the mode set.
fn water_material(see_through: bool) -> GroundMaterial {
    GroundMaterial {
        base: StandardMaterial {
            base_color: Color::WHITE,
            alpha_mode: if see_through { AlphaMode::Blend } else { AlphaMode::Opaque },
            double_sided: true,
            cull_mode: None,
            fog_enabled: false,
            ..default()
        },
        extension: Haze { u: HazeUniform {
            color: Vec4::ONE,
            params: Vec4::ZERO,
            sun_dir: Vec4::new(0.5, 0.7, 0.3, 0.0),
            sun_col: Vec4::ONE,
            mist: Vec4::ZERO,
            mist_col: Vec4::ONE,
            peaks: [Vec4::ZERO; 24],
            detail: Vec4::ZERO,
            holes: [Vec4::ZERO; 16],
            holes_top: [Vec4::ZERO; 4],
            holes_n: Vec4::ZERO,
            waves: Vec4::ZERO,
            sky: Vec4::ONE,
            vzone: Vec4::ZERO,
        } },
    }
}

#[derive(Resource)]
struct Mats {
    /// the bridge, the city and the landmarks
    ground: Handle<GroundMaterial>,
    /// the smooth land (the terrain chunks): leaves out the voxel ground's square
    terrain: Handle<GroundMaterial>,
    /// the voxel ground (see voxels.rs): back faces culled
    voxel: Handle<GroundMaterial>,
    /// the water at rest over the voxel ground (the world's water's look, kept where the world's leaves off)
    vwater: Handle<GroundMaterial>,
    /// the world's water and lava: the terrain's material in a water mode (see haze.wesl)
    water: Handle<GroundMaterial>,
    lava: Handle<GroundMaterial>,
    plants: Handle<StandardMaterial>,
}

#[derive(Resource)]
struct Player {
    x: f64,
    y: f64,
    z: f64,
    yaw: f64,
    pitch: f64,
    vy: f64,
    on_ground: bool,
    hours: f64,
    day: u32,
    visited: Vec<String>,
    play_sec: f64,
    fly: bool,
    fly_speed: usize,
}

#[derive(Resource, Default)]
struct Streamer {
    chunks: HashMap<NodeKey, Entity>,
    /// each chunk's land and water meshes (hidden where the voxel ground covers all of it: see voxels.rs)
    land: HashMap<NodeKey, Entity>,
    water: HashMap<NodeKey, Entity>,
    grass: HashMap<(i64, i64), Option<Entity>>,
    ready: bool,
    /// (tiled loading) the chunks wanted, those in view first, and how many are in view; worked out again only
    /// when the stamp changes or a new horizon is ready
    want: Vec<NodeKey>,
    n_view: usize,
    stamp: Option<Stamp>,
    /// the ground around the player that hides land behind it, and the next one being worked out
    horizon: Option<Horizon>,
    next_horizon: Option<Horizon>,
    tops: Tops,
    /// when the page opened (ms), for the first view's timing
    started: f64,
    /// how far through the dug patches (`Breakage::bare`) the grass has caught up
    bare_seen: usize,
}

/// The grass and small-plant cells (side `cell`) over a dug square (x0, z0, x1, z1).
fn cells_over_patch(k: [f64; 4], cell: f64) -> Vec<(i64, i64)> {
    let [x0, z0, x1, z1] = k;
    let mut v = Vec::new();
    for j in (z0 / cell).floor() as i64..=(z1 / cell).floor() as i64 {
        for i in (x0 / cell).floor() as i64..=(x1 / cell).floor() as i64 {
            v.push((i, j));
        }
    }
    v
}

/// Has the ground at (x, z) been dug away (so nothing grows there)?
fn dug_away(bk: &Breakage, t: &Terrain, x: f64, z: f64) -> bool {
    let drawn = meshgen::drawn_height(t, x, z);
    breaking::dug_ground(bk, x, z, drawn).is_some_and(|g| g < drawn - 0.05)
}

/// Horizontal half-angle of the view, in radians (the camera's field of view is 55 degrees up and down).
fn half_fov(win: &Query<&Window, With<bevy::window::PrimaryWindow>>) -> f64 {
    let aspect = win.single().map_or(4.0 / 3.0, |w| (w.width() / w.height().max(1.0)) as f64);
    ((55f64.to_radians() / 2.0).tan() * aspect).atan()
}

/// Directions of the horizon worked out per frame: a new one is ready in about a dozen frames.
const HORIZON_PER_FRAME: usize = 8;

#[derive(Resource)]
struct SaveState {
    dirty: bool,
    since_change: f32,
    since_save: f32,
    last: [f64; 3],
    last_visited: usize,
    /// edits (things broken, ground dug) in the last save
    last_edits: usize,
    status: String,
}

#[derive(Resource, Default)]
struct Banner {
    current: String,
    candidate: String,
    candidate_t: f32,
    show_t: f32,
    title: String,
    subtitle: String,
}

#[derive(Resource, Default)]
struct TouchState {
    move_id: Option<u64>,
    look_id: Option<u64>,
}

/// Where a piece of the world sits, in full-precision world metres.
#[derive(Component)]
struct Anchor {
    x: f64,
    y: f64,
    z: f64,
}

/// A stretch of the bridge city drawn as simple blocks, shown only beyond
/// the distance where the real houses (or their stand-ins) are drawn.
#[derive(Component)]
struct CityPiece {
    u0: f64,
    u1: f64,
}

#[derive(Component)]
struct Sun;
#[derive(Component)]
struct SkyDome;
#[derive(Component)]
struct ClockText;
#[derive(Component)]
struct StatusText;
#[derive(Component)]
struct BannerTitle;
#[derive(Component)]
struct BannerSub;
#[derive(Component)]
struct CompassText;
#[derive(Component)]
struct SpeedLabel;

#[derive(Component, Clone, Copy, PartialEq, Eq)]
enum FlyButton {
    Toggle,
    Up,
    Down,
    Speed,
    /// taps break things while it is on (see breaking.rs)
    Break,
    /// the tool in hand: hands, axe, pick or shovel (a tap takes the next)
    Tool,
}

#[derive(Component)]
struct ToolLabel;
/// What has been gathered.
#[derive(Component)]
struct InvText;

// ---------------------------------------------------------------------
// Browser storage (desktop: a file)
// ---------------------------------------------------------------------

#[cfg(target_arch = "wasm32")]
fn storage_get() -> Option<String> {
    web_sys::window()?.local_storage().ok()??.get_item(STORAGE_KEY).ok()?
}
#[cfg(target_arch = "wasm32")]
fn storage_set(data: &str) -> bool {
    web_sys::window()
        .and_then(|w| w.local_storage().ok().flatten())
        .map(|s| s.set_item(STORAGE_KEY, data).is_ok())
        .unwrap_or(false)
}
#[cfg(target_arch = "wasm32")]
fn now_ms() -> f64 {
    js_sys::Date::now()
}
#[cfg(target_arch = "wasm32")]
fn remove_loading_cover() {
    if let Some(el) = web_sys::window().and_then(|w| w.document()).and_then(|d| d.get_element_by_id("loading")) {
        el.remove();
    }
}
/// Read a value the web page stored (settings, travel requests).
#[cfg(target_arch = "wasm32")]
fn page_get(key: &str) -> Option<String> {
    web_sys::window()?.local_storage().ok()??.get_item(key).ok()?
}
/// Keep a value in the page's storage (`localStorage[key]`).
#[cfg(target_arch = "wasm32")]
fn page_store(key: &str, value: &str) {
    if let Some(s) = web_sys::window().and_then(|w| w.local_storage().ok().flatten()) {
        let _ = s.set_item(key, value);
    }
}
/// Hand the web page a value (as `window[name]`): text, or bytes.
#[cfg(target_arch = "wasm32")]
fn page_set_text(name: &str, value: &str) {
    if let Some(w) = web_sys::window() {
        let _ = js_sys::Reflect::set(&w, &JsValue::from_str(name), &JsValue::from_str(value));
    }
}
/// Read a value the page left on `window[name]` (as text), and whether `window[name]` is there at all.
#[cfg(target_arch = "wasm32")]
fn page_read(name: &str) -> Option<String> {
    let w = web_sys::window()?;
    js_sys::Reflect::get(&w, &JsValue::from_str(name)).ok()?.as_string()
}
#[cfg(target_arch = "wasm32")]
fn page_has(name: &str) -> bool {
    web_sys::window().is_some_and(|w| js_sys::Reflect::get(&w, &JsValue::from_str(name)).is_ok_and(|v| !v.is_undefined() && !v.is_null()))
}
/// Take the first bytes (a Uint8Array) from the list the page keeps on `window[name]`.
#[cfg(target_arch = "wasm32")]
fn page_take_bytes(name: &str) -> Option<Vec<u8>> {
    use wasm_bindgen::JsCast;
    let w = web_sys::window()?;
    let list: js_sys::Array = js_sys::Reflect::get(&w, &JsValue::from_str(name)).ok()?.dyn_into().ok()?;
    if list.length() == 0 {
        return None;
    }
    let first: js_sys::Uint8Array = list.shift().dyn_into().ok()?;
    Some(first.to_vec())
}
#[cfg(not(target_arch = "wasm32"))]
fn page_take_bytes(_name: &str) -> Option<Vec<u8>> {
    None
}
#[cfg(target_arch = "wasm32")]
fn page_set_bytes(name: &str, bytes: &[u8]) {
    if let Some(w) = web_sys::window() {
        let arr = js_sys::Uint8ClampedArray::from(bytes);
        let _ = js_sys::Reflect::set(&w, &JsValue::from_str(name), &arr);
    }
}
#[cfg(not(target_arch = "wasm32"))]
fn page_get(_key: &str) -> Option<String> {
    None
}
#[cfg(not(target_arch = "wasm32"))]
fn page_store(_key: &str, _value: &str) {}
#[cfg(not(target_arch = "wasm32"))]
fn page_set_text(_name: &str, _value: &str) {}
#[cfg(not(target_arch = "wasm32"))]
fn page_set_bytes(_name: &str, _bytes: &[u8]) {}
#[cfg(not(target_arch = "wasm32"))]
fn page_read(_name: &str) -> Option<String> {
    None
}
#[cfg(not(target_arch = "wasm32"))]
fn page_has(_name: &str) -> bool {
    false
}

#[cfg(not(target_arch = "wasm32"))]
fn storage_get() -> Option<String> {
    std::fs::read_to_string(format!("{STORAGE_KEY}.json")).ok()
}
#[cfg(not(target_arch = "wasm32"))]
fn storage_set(data: &str) -> bool {
    std::fs::write(format!("{STORAGE_KEY}.json"), data).is_ok()
}
#[cfg(not(target_arch = "wasm32"))]
fn now_ms() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64() * 1000.0).unwrap_or(0.0)
}
#[cfg(not(target_arch = "wasm32"))]
fn remove_loading_cover() {}

// ---------------------------------------------------------------------
// App
// ---------------------------------------------------------------------

fn main() {
    let quality = Quality::detect();
    let mut resolution = WindowResolution::default();
    if let Some(scale) = quality.scale {
        resolution = resolution.with_scale_factor_override(scale);
    }
    App::new()
        .insert_resource(quality)
        .insert_resource(DeviceQuality(quality))
        .insert_resource(ClearColor(Color::srgb(0.55, 0.72, 0.92)))
        .insert_resource(Banner::default())
        .insert_resource(TouchState::default())
        .insert_resource(Streamer::default())
        .init_resource::<voxels::VoxGround>()
        .init_resource::<voxprops::VoxProps>()
        .init_resource::<editor::Editor>()
        .init_resource::<livetiles::LiveTiles>()
        .init_resource::<workbench::Workbench>()
        .init_resource::<water::WaterZone>()
        .insert_resource(Plants::default())
        .insert_resource(TexSamples::default())
        .insert_resource(BreakMode::default())
        .insert_resource(Breakage::default())
        .add_plugins(DefaultPlugins.set(AssetPlugin { meta_check: AssetMetaCheck::Never, ..default() }).set(WindowPlugin {
            primary_window: Some(Window {
                resolution,
                title: "WorldShard".into(),
                canvas: Some("#bevy".into()),
                fit_canvas_to_parent: true,
                prevent_default_event_handling: true,
                ..default()
            }),
            ..default()
        }))
        .add_plugins(MaterialPlugin::<GroundMaterial>::default())
        .add_plugins(MaterialPlugin::<SkyMaterial>::default())
        .add_systems(Startup, setup)
        .add_systems(
            Update,
            (move_player, livetiles::live_tiles, editor::editor_update, workbench::workbench_update, stream_world, voxels::stream_voxels, stream_plants, voxprops::voxprop_assets, voxprops::voxprop_lod, place_relative, sky_and_light, update_hud, autosave, hide_loader).chain(),
        )
        .add_systems(Update, (apply_settings, web_bridge).before(move_player))
        .add_systems(Update, show_city_pieces.after(stream_plants))
        .add_systems(Update, load_regions.before(stream_plants))
        .add_systems(Update, log_memory)
        .add_systems(
            Update,
            (breaking::break_input, breaking::break_props, breaking::update_broken, breaking::step_flying, water::run_water)
                .chain()
                .after(stream_plants)
                .before(place_relative),
        )
        .run();
}

fn to_mesh(m: MeshData) -> (Mesh, Aabb) {
    let n = m.positions.len();
    let mut lo = Vec3::splat(f32::MAX);
    let mut hi = Vec3::splat(f32::MIN);
    for p in &m.positions {
        let v = Vec3::from_array(*p);
        lo = lo.min(v);
        hi = hi.max(v);
    }
    let mesh = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD)
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, m.positions)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, m.normals)
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, m.colors)
        .with_inserted_indices(Indices::U32(m.indices));
    let mesh = if !m.uvs.is_empty() && m.uvs.len() == n { mesh.with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, m.uvs) } else { mesh };
    (mesh, Aabb::from_min_max(lo, hi))
}

/// Spawns `meshes` as children of one anchored entity.
fn spawn_anchored(
    commands: &mut Commands,
    assets: &mut Assets<Mesh>,
    anchor: Anchor,
    parts: Vec<(MeshData, Handle<StandardMaterial>)>,
) -> Entity {
    let parent = commands.spawn((anchor, Transform::default(), Visibility::default())).id();
    for (data, mat) in parts {
        if data.is_empty() {
            continue;
        }
        let (mesh, aabb) = to_mesh(data);
        commands.spawn((Mesh3d(assets.add(mesh)), MeshMaterial3d(mat), aabb, NotShadowCaster, ChildOf(parent)));
    }
    parent
}

#[allow(clippy::too_many_arguments)]
fn setup(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut ground_materials: ResMut<Assets<GroundMaterial>>,
    mut sky_materials: ResMut<Assets<SkyMaterial>>,
    asset_server: Res<AssetServer>,
    quality: Res<Quality>,
) {
    info!("WorldShard quality: {:?}", *quality);
    let world = Terrain::new();

    let mut mats = Mats {
        terrain: Handle::default(),
        voxel: Handle::default(),
        ground: ground_materials.add(GroundMaterial {
            base: StandardMaterial {
                base_color: Color::WHITE,
                perceptual_roughness: 0.92,
                reflectance: 0.12,
                double_sided: true,
                cull_mode: None,
                // the haze is done in the terrain shader
                fog_enabled: false,
                ..default()
            },
            extension: Haze { u: HazeUniform {
                color: Vec4::new(0.5, 0.62, 0.8, 1.0),
                params: Vec4::new(HAZE_DENSITY, HAZE_SCALE_HEIGHT, 0.0, 0.0),
                sun_dir: Vec4::new(0.5, 0.7, 0.3, 0.0),
                sun_col: Vec4::new(1.0, 0.9, 0.75, 0.0),
                mist: Vec4::ZERO,
                mist_col: Vec4::ONE,
                peaks: [Vec4::ZERO; 24],
                detail: Vec4::new(0.0, 0.0, 0.0, 1.0),
                holes: [Vec4::ZERO; 16],
                holes_top: [Vec4::ZERO; 4],
                holes_n: Vec4::ZERO,
                waves: Vec4::ZERO,
                sky: Vec4::new(0.3, 0.5, 0.9, 1.0),
                vzone: Vec4::ZERO,
            } },
        }),
        water: ground_materials.add(water_material(true)),
        vwater: ground_materials.add(water_material(true)),
        lava: ground_materials.add(water_material(false)),
        plants: materials.add(StandardMaterial {
            base_color: Color::WHITE,
            perceptual_roughness: 0.85,
            reflectance: 0.08,
            double_sided: true,
            cull_mode: None,
            ..default()
        }),
    };    // the smooth land and the voxel ground: the ground's look, each with its own flag (see haze.wesl)
    let ground_mat = ground_materials.get(&mats.ground).cloned().expect("the ground material");
    let mut terrain_mat = ground_mat.clone();
    terrain_mat.extension.u.holes_n.w = 2.0;
    mats.terrain = ground_materials.add(terrain_mat);
    let mut voxel_mat = ground_mat;
    voxel_mat.extension.u.holes_n.w = 1.0;
    voxel_mat.base.double_sided = false;
    voxel_mat.base.cull_mode = Some(bevy::render::render_resource::Face::Back);
    mats.voxel = ground_materials.add(voxel_mat);


    // ---- the sky and the Cloudwall: one shader (sky.wesl), two modes ----
    let sky_base = StandardMaterial { base_color: Color::WHITE, unlit: true, fog_enabled: false, double_sided: true, cull_mode: None, ..default() };
    let sky_mats = SkyMats {
        dome: sky_materials.add(SkyMaterial { base: sky_base.clone(), extension: SkyExt { u: SkyUniform::default() } }),
        wall: sky_materials.add(SkyMaterial {
            base: sky_base,
            extension: SkyExt { u: SkyUniform { horizon: Vec4::new(0.0, 0.0, 0.0, 1.0), ..default() } },
        }),
    };
    // the Cloudwall, at the edge of the Rim Sea
    let (wall_mesh, wall_aabb) = to_mesh(meshgen::cloudwall_mesh());
    let wall = commands.spawn((Anchor { x: 0.0, y: 0.0, z: 0.0 }, Transform::default(), Visibility::default())).id();
    commands.spawn((Mesh3d(meshes.add(wall_mesh)), MeshMaterial3d(sky_mats.wall.clone()), wall_aabb, NotShadowCaster, ChildOf(wall)));
    // the sky dome; it surrounds everything, so it must not cast a shadow
    let (sky_mesh, sky_aabb) = to_mesh(meshgen::sky_dome(7_500_000.0));
    commands.spawn((Mesh3d(meshes.add(sky_mesh)), MeshMaterial3d(sky_mats.dome.clone()), sky_aabb, Transform::default(), SkyDome, NotShadowCaster));
    commands.insert_resource(sky_mats);

    // ---- sunlight (WebGL2 allows one directional light: sun by day, moon by night) ----
    let shadows = quality.shadow_distance > 0.0;
    let mut sun = commands.spawn((DirectionalLight { illuminance: 6000.0, shadow_maps_enabled: shadows, ..default() }, Transform::default(), Sun));
    if shadows {
        sun.insert(
            CascadeShadowConfigBuilder {
                num_cascades: quality.cascades,
                minimum_distance: 0.3,
                first_cascade_far_bound: quality.shadow_distance * 0.12,
                maximum_distance: quality.shadow_distance,
                overlap_proportion: 0.2,
            }
            .build(),
        );
    }
    commands.insert_resource(DirectionalLightShadowMap { size: quality.shadow_map });
    commands.insert_resource(GlobalAmbientLight { color: Color::WHITE, brightness: 1200.0, ..default() });

    // ---- the bridge city across the canyon ----
    let bm = bridge::bridge_meshes(&world);
    let anchor = Anchor { x: bm.centre.0, y: 0.0, z: bm.centre.1 };
    let bridge = commands.spawn((anchor, Transform::default(), Visibility::default())).id();
    let (mesh, aabb) = to_mesh(bm.structure);
    commands.spawn((Mesh3d(meshes.add(mesh)), MeshMaterial3d(mats.ground.clone()), aabb, ChildOf(bridge)));
    for (u0, u1, m) in bm.city {
        let (mesh, aabb) = to_mesh(m);
        commands.spawn((Mesh3d(meshes.add(mesh)), MeshMaterial3d(mats.ground.clone()), aabb, NotShadowCaster, CityPiece { u0, u1 }, ChildOf(bridge)));
    }

    // ---- landmarks: the ruined outpost and the Terrace Lakes' waterfalls ----
    let o = world.outpost;
    let (mesh, aabb) = to_mesh(landmarks::outpost_mesh(&o));
    let ruin = commands.spawn((Anchor { x: o.x, y: 0.0, z: o.z }, Transform::default(), Visibility::default())).id();
    commands.spawn((Mesh3d(meshes.add(mesh)), MeshMaterial3d(mats.ground.clone()), aabb, ChildOf(ruin)));
    let water = materials.add(StandardMaterial {
        base_color: Color::WHITE,
        alpha_mode: AlphaMode::Blend,
        double_sided: true,
        cull_mode: None,
        perceptual_roughness: 0.25,
        reflectance: 0.3,
        emissive: LinearRgba::rgb(0.04, 0.05, 0.06),
        ..default()
    });
    if let Some(tr) = &world.terraces {
        let (mesh, aabb) = to_mesh(landmarks::falls_mesh(&tr.falls, tr.start));
        let falls = commands.spawn((Anchor { x: tr.start.0, y: 0.0, z: tr.start.1 }, Transform::default(), Visibility::default())).id();
        commands.spawn((Mesh3d(meshes.add(mesh)), MeshMaterial3d(water.clone()), aabb, NotShadowCaster, ChildOf(falls)));
    }
    // the waterfall off the Southwest's plateau edge
    if let Some(pf) = &world.plateau_fall {
        let (mesh, aabb) = to_mesh(landmarks::falls_mesh(std::slice::from_ref(&pf.fall), pf.fall.lip));
        let falls = commands.spawn((Anchor { x: pf.fall.lip.0, y: 0.0, z: pf.fall.lip.1 }, Transform::default(), Visibility::default())).id();
        commands.spawn((Mesh3d(meshes.add(mesh)), MeshMaterial3d(water.clone()), aabb, NotShadowCaster, ChildOf(falls)));
    }
    // the Windcut Arch's crown (the ground makes its feet)
    if let Some(arch) = &world.natural_arch {
        let (mesh, aabb) = to_mesh(landmarks::arch_mesh(arch, (arch.x, arch.z)));
        let a = commands.spawn((Anchor { x: arch.x, y: 0.0, z: arch.z }, Transform::default(), Visibility::default())).id();
        commands.spawn((Mesh3d(meshes.add(mesh)), MeshMaterial3d(mats.ground.clone()), aabb, ChildOf(a)));
    }
    // the ring of standing stones below the Three Sisters
    if let Some(st) = &world.standing_stones {
        let (mesh, aabb) = to_mesh(landmarks::stones_mesh(st, &|x, z| world.height(x, z)));
        let ring = commands.spawn((Anchor { x: st.x, y: 0.0, z: st.z }, Transform::default(), Visibility::default())).id();
        commands.spawn((Mesh3d(meshes.add(mesh)), MeshMaterial3d(mats.ground.clone()), aabb, ChildOf(ring)));
    }

    // ---- the player: resume the save, or start in the Southwest grasslands ----
    let (sx, sz) = meshgen::spawn_point();
    let mut player = Player {
        x: sx,
        y: 0.0,
        z: sz,
        yaw: (-sx).atan2(sz),
        pitch: -0.05,
        vy: 0.0,
        on_ground: true,
        hours: 9.0,
        day: 1,
        visited: Vec::new(),
        play_sec: 0.0,
        fly: false,
        fly_speed: 1,
    };
    let mut status = "New game".to_string();
    let mut edits = Vec::new();
    let mut inv = [0u64; 3];
    let mut fly_y = None;
    let mut saved_y = f64::INFINITY;
    if let Some(save) = storage_get().and_then(|s| SaveData::from_json(&s)) {
        saved_y = save.y;
        player.x = save.x;
        player.z = save.z;
        player.yaw = save.yaw;
        player.pitch = save.pitch;
        player.hours = save.hours;
        player.day = save.day;
        player.visited = save.visited;
        player.play_sec = save.play_sec;
        player.fly = save.fly;
        if save.fly {
            fly_y = Some(save.y);
        }
        edits = save.edits;
        inv = save.inv;
        status = "Save loaded".to_string();
    }
    let ground = meshgen::ground_under(&world, player.x, player.z, fly_y.unwrap_or(saved_y));
    player.y = match fly_y {
        Some(y) => y.max(ground + 2.0),
        None => ground + EYE,
    };

    // ---- camera: hazy distance, a little extra colour ----
    let mut cam = commands.spawn((
        Camera3d::default(),
        if quality.msaa && !switched_off("msaa") { Msaa::Sample4 } else { Msaa::Off },
        Projection::Perspective(PerspectiveProjection { fov: 55f32.to_radians(), near: 0.3, far: 15_000_000.0, ..default() }),
        Transform::from_xyz(0.0, player.y as f32, 0.0),
        DistanceFog {
            color: Color::srgb(0.72, 0.82, 0.93),
            directional_light_color: Color::srgba(1.0, 0.92, 0.75, 0.45),
            directional_light_exponent: 24.0,
            falloff: FogFalloff::Exponential { density: HAZE_DENSITY },
        },
        ColorGrading::with_identical_sections(
            ColorGradingGlobal { post_saturation: 1.12, ..default() },
            ColorGradingSection { saturation: 1.08, contrast: 1.04, ..default() },
        ),
    ));
    if switched_off("tonemap") {
        cam.insert(bevy::render::view::Tonemapping::None);
    }
    if switched_off("indirect") {
        cam.insert(bevy::render::view::NoIndirectDrawing);
    }
    let switches: Vec<&str> = ["msaa", "tonemap", "indirect"].into_iter().filter(|n| switched_off(n)).collect();
    if !switches.is_empty() {
        info!("WorldShard test switches off: {}", switches.join(", "));
    }

    // ---- HUD ----
    let ink = Color::srgb(0.97, 0.94, 0.86);
    commands.spawn((
        Text::new("Day 1  09:00"),
        TextFont { font_size: FontSize::Px(18.0), ..default() },
        TextColor(ink),
        Node { position_type: PositionType::Absolute, top: Val::Px(10.0), left: Val::Px(12.0), ..default() },
        ClockText,
    ));
    commands.spawn((
        Text::new(status.clone()),
        TextFont { font_size: FontSize::Px(13.0), ..default() },
        TextColor(ink.with_alpha(0.85)),
        Node { position_type: PositionType::Absolute, top: Val::Px(56.0), left: Val::Px(12.0), ..default() },
        StatusText,
    ));
    commands.spawn((
        Text::new(""),
        TextFont { font_size: FontSize::Px(13.0), ..default() },
        TextColor(ink.with_alpha(0.85)),
        Node { position_type: PositionType::Absolute, top: Val::Px(74.0), left: Val::Px(12.0), ..default() },
        InvText,
    ));
    let compass_row = commands
        .spawn(Node {
            position_type: PositionType::Absolute,
            // on narrow phone screens the compass sits under the clock
            top: Val::Px(if quality.name == "full" { 10.0 } else { 34.0 }),
            width: Val::Percent(100.0),
            justify_content: JustifyContent::Center,
            ..default()
        })
        .id();
    commands.spawn((Text::new("N"), TextFont { font_size: FontSize::Px(18.0), ..default() }, TextColor(ink), CompassText, ChildOf(compass_row)));
    let banner = commands
        .spawn(Node {
            position_type: PositionType::Absolute,
            top: Val::Percent(20.0),
            width: Val::Percent(100.0),
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::Center,
            ..default()
        })
        .id();
    commands.spawn((Text::new(""), TextFont { font_size: FontSize::Px(40.0), ..default() }, TextColor(ink.with_alpha(0.0)), BannerTitle, ChildOf(banner)));
    commands.spawn((Text::new(""), TextFont { font_size: FontSize::Px(18.0), ..default() }, TextColor(ink.with_alpha(0.0)), BannerSub, ChildOf(banner)));
    let help = if quality.name == "full" {
        "WASD / arrows move | hold mouse button and drag to look | Shift run | Space jump\n\
         Fly (testing): F or the Fly button | E / Q up and down | R changes speed\n\
         Break: B or the Break button, then click a tree, bush, rock or the ground; T changes the tool\n\
         Phone: drag on the left to move (push far to run), drag on the right to look"
    } else {
        "Drag on the left to move (push far to run)\nDrag on the right to look\nBreak: tap the button, then tap a tree or rock"
    };
    commands.spawn((
        Text::new(help),
        TextFont { font_size: FontSize::Px(12.0), ..default() },
        TextColor(ink.with_alpha(0.75)),
        Node { position_type: PositionType::Absolute, bottom: Val::Px(10.0), left: Val::Px(12.0), ..default() },
    ));

    // ---- fly-through buttons (testing the map) ----
    let panel = commands
        .spawn(Node {
            position_type: PositionType::Absolute,
            right: Val::Px(10.0),
            top: Val::Percent(28.0),
            flex_direction: FlexDirection::Column,
            row_gap: Val::Px(8.0),
            ..default()
        })
        .id();
    for (kind, label) in [
        (FlyButton::Toggle, "Fly"),
        (FlyButton::Up, "Up"),
        (FlyButton::Down, "Down"),
        (FlyButton::Speed, "x300"),
        (FlyButton::Break, "Break"),
        (FlyButton::Tool, "Hands"),
    ] {
        let b = commands
            .spawn((
                // what the old Button brought along (0.20 deprecated it, and
                // its type can no longer be named): presses and hovers, and
                // it keeps taps from reaching the game behind it. Moving to
                // 0.20's new button widget is for later.
                Interaction::None,
                bevy::ui::FocusPolicy::Block,
                kind,
                Node {
                    width: Val::Px(66.0),
                    height: Val::Px(44.0),
                    justify_content: JustifyContent::Center,
                    align_items: AlignItems::Center,
                    border_radius: BorderRadius::all(Val::Px(8.0)),
                    ..default()
                },
                BackgroundColor(Color::srgba(0.05, 0.07, 0.12, 0.55)),
                ChildOf(panel),
            ))
            .id();
        let text = commands.spawn((Text::new(label), TextFont { font_size: FontSize::Px(15.0), ..default() }, TextColor(ink), ChildOf(b))).id();
        if kind == FlyButton::Speed {
            commands.entity(text).insert(SpeedLabel);
        }
        if kind == FlyButton::Tool {
            commands.entity(text).insert(ToolLabel);
        }
    }

    commands.insert_resource(SaveState {
        dirty: false,
        since_change: 0.0,
        since_save: 0.0,
        last: [player.x, player.y, player.z],
        last_visited: player.visited.len(),
        last_edits: edits.len(),
        status,
    });
    // what was broken and dug, put back as the player comes near it (see breaking.rs)
    let mut bk = Breakage::with_edits(edits);
    bk.inv = inv;
    bk.fine = quality.fine;
    commands.insert_resource(bk);
    commands.insert_resource(player);
    commands.insert_resource(Kinds(PropKinds::build()));
    commands.insert_resource(empty_model_assets());
    commands.insert_resource(RegionLoad::default());
    // the voxel water's materials (see water.rs); hardened lava is drawn like dug ground
    let rock = ground_materials.get(&mats.ground).cloned().expect("the ground material");
    commands.insert_resource(water::WaterMats {
        voxel: ground_materials.add(water_material(true)),
        waves: ground_materials.add(water_material(true)),
        lava: ground_materials.add(water_material(false)),
        rock: ground_materials.add(rock),
    });
    commands.insert_resource(mats);
    commands.insert_resource(GameWorld(world));
}

// ---------------------------------------------------------------------
// Movement: walking, swimming and the fly-through mode
// ---------------------------------------------------------------------

#[allow(clippy::too_many_arguments)]
fn move_player(
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    mut motion: MessageReader<MouseMotion>,
    touches: Res<Touches>,
    windows: Query<&Window>,
    buttons: Query<(&Interaction, &FlyButton)>,
    pressed_now: Query<(&Interaction, &FlyButton), Changed<Interaction>>,
    mut ts: ResMut<TouchState>,
    w: Res<GameWorld>,
    mut pl: ResMut<Player>,
    mut banner: ResMut<Banner>,
    bk: Res<Breakage>,
    ed: Res<editor::Editor>,
) {
    // (the editor's Paint: the left button and a finger on the right of the screen paint, not turn)
    let painting = ed.on && ed.paint_mode;
    let dt = time.delta_secs().min(0.05) as f64;
    let t = &w.0;

    // fly-through controls
    let mut up_down = 0.0;
    for (i, b) in &pressed_now {
        if *i == Interaction::Pressed {
            match b {
                FlyButton::Toggle => toggle_fly(&mut pl, t),
                FlyButton::Speed => pl.fly_speed = (pl.fly_speed + 1) % FLY_SPEEDS.len(),
                _ => {}
            }
        }
    }
    for (i, b) in &buttons {
        if *i == Interaction::Pressed {
            match b {
                FlyButton::Up => up_down += 1.0,
                FlyButton::Down => up_down -= 1.0,
                _ => {}
            }
        }
    }
    if keys.just_pressed(KeyCode::KeyF) {
        toggle_fly(&mut pl, t);
    }
    if keys.just_pressed(KeyCode::KeyR) {
        pl.fly_speed = (pl.fly_speed + 1) % FLY_SPEEDS.len();
    }
    if keys.pressed(KeyCode::KeyE) || (pl.fly && keys.pressed(KeyCode::Space)) {
        up_down += 1.0;
    }
    if keys.pressed(KeyCode::KeyQ) || keys.pressed(KeyCode::KeyC) {
        up_down -= 1.0;
    }
    let ui_busy = buttons.iter().any(|(i, _)| *i != Interaction::None);

    // look
    let mut look = Vec2::ZERO;
    for ev in motion.read() {
        if (mouse.pressed(MouseButton::Left) && !painting) || mouse.pressed(MouseButton::Right) {
            look += ev.delta * 0.0042;
        }
    }
    let width = windows.iter().next().map(|w| w.width()).unwrap_or(800.0);
    for touch in touches.iter_just_pressed() {
        if ui_busy {
            continue;
        }
        if touch.position().x < width * 0.45 && ts.move_id.is_none() {
            ts.move_id = Some(touch.id());
        } else if ts.look_id.is_none() && !painting {
            ts.look_id = Some(touch.id());
        }
    }
    for touch in touches.iter_just_released().chain(touches.iter_just_canceled()) {
        if ts.move_id == Some(touch.id()) {
            ts.move_id = None;
        }
        if ts.look_id == Some(touch.id()) {
            ts.look_id = None;
        }
    }
    let mut joy = Vec2::ZERO;
    if let Some(touch) = ts.move_id.and_then(|id| touches.get_pressed(id)) {
        joy = ((touch.position() - touch.start_position()) / 60.0).clamp_length_max(1.0);
    }
    if let Some(touch) = ts.look_id.and_then(|id| touches.get_pressed(id)) {
        look += touch.delta() * 0.0065;
    }
    pl.yaw += look.x as f64;
    pl.pitch = (pl.pitch - look.y as f64).clamp(-1.45, 1.45);
    if keys.pressed(KeyCode::ArrowLeft) {
        pl.yaw -= 1.8 * dt;
    }
    if keys.pressed(KeyCode::ArrowRight) {
        pl.yaw += 1.8 * dt;
    }

    // move
    let (mut fx, mut fz) = (0.0f64, 0.0f64);
    if keys.pressed(KeyCode::KeyW) || keys.pressed(KeyCode::ArrowUp) {
        fz += 1.0;
    }
    if keys.pressed(KeyCode::KeyS) || keys.pressed(KeyCode::ArrowDown) {
        fz -= 1.0;
    }
    if keys.pressed(KeyCode::KeyD) {
        fx += 1.0;
    }
    if keys.pressed(KeyCode::KeyA) {
        fx -= 1.0;
    }
    fx += joy.x as f64;
    fz -= joy.y as f64;
    let mag = fx.hypot(fz);
    if mag > 1.0 {
        fx /= mag;
        fz /= mag;
    }
    let run = keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight) || joy.length() > 0.92;
    let (sy, cy) = (pl.yaw.sin(), pl.yaw.cos());
    let ground = breaking::stand(&bk, t, pl.x, pl.z, pl.y);

    if pl.fly {
        let speed = FLY_SPEEDS[pl.fly_speed] * if run { 3.0 } else { 1.0 };
        let (sp, cp) = (pl.pitch.sin(), pl.pitch.cos());
        pl.x += (sy * cp * fz + cy * fx) * speed * dt;
        pl.z += (-cy * cp * fz + sy * fx) * speed * dt;
        pl.y += (sp * fz + up_down) * speed * dt;
        let g = meshgen::ground_under(t, pl.x, pl.z, pl.y);
        pl.y = pl.y.clamp(g + 2.0, 1_500_000.0);
        clamp_to_wall(&mut pl, &mut banner);
    } else {
        let s = t.sample(pl.x, pl.z);
        // (the editor's water where it was edited)
        let water = match bk.ground.edits.water_at(pl.x, pl.z) {
            Some((w, _)) if w.is_finite() => w as f64,
            Some(_) => f64::MIN,
            None => s.water.unwrap_or(f64::MIN),
        };
        let swimming = ground < water - 1.0;
        let speed = match (swimming, run) {
            (true, true) => 7.0,
            (true, false) => 3.5,
            (false, true) => 13.0,
            (false, false) => 5.5,
        };
        let mut vx = (sy * fz + cy * fx) * speed;
        let mut vz = (-cy * fz + sy * fx) * speed;
        if !swimming && (vx != 0.0 || vz != 0.0) {
            let ahead = t.height(pl.x + vx * 0.25, pl.z + vz * 0.25) - ground;
            let grade = ahead / (vx.hypot(vz) * 0.25);
            if grade > 0.35 {
                let k = (1.0 - (grade - 0.35) * 1.4).max(0.15);
                vx *= k;
                vz *= k;
            }
        }
        let (nx, nz) = meshgen::keep_on_deck(t, pl.x, pl.z, pl.x + vx * dt, pl.z + vz * dt, pl.y - EYE);
        pl.x = nx;
        pl.z = nz;
        clamp_to_wall(&mut pl, &mut banner);
        let g = breaking::stand(&bk, t, pl.x, pl.z, pl.y);
        if swimming {
            pl.y += (water + 0.55 - pl.y) * (dt * 4.0).min(1.0);
            pl.vy = 0.0;
            pl.on_ground = true;
        } else {
            if keys.just_pressed(KeyCode::Space) && pl.on_ground {
                pl.vy = 6.0;
                pl.on_ground = false;
            }
            pl.vy -= 16.0 * dt;
            pl.y += pl.vy * dt;
            let eye = g + EYE;
            if pl.y <= eye {
                pl.y = eye;
                pl.vy = 0.0;
                pl.on_ground = true;
            } else if pl.y > eye + 0.25 {
                pl.on_ground = false;
            }
        }
    }

    // clock: a game day lasts a real hour (40 minutes of daylight, 20 of night)
    pl.play_sec += dt;
    pl.hours += dt * clock_rate(pl.hours);
    if pl.hours >= 24.0 {
        pl.hours -= 24.0;
        pl.day += 1;
    }

    // region banner
    let (name, desc) = t.place_name(pl.x, pl.z);
    if name != banner.current {
        if name == banner.candidate {
            banner.candidate_t += dt as f32;
            if banner.candidate_t > 0.8 {
                banner.current = name.to_string();
                banner.title = name.to_string();
                banner.subtitle = desc.to_string();
                banner.show_t = 3.5;
                if !pl.visited.iter().any(|v| v == name) {
                    pl.visited.push(name.to_string());
                }
            }
        } else {
            banner.candidate = name.to_string();
            banner.candidate_t = 0.0;
        }
    }
    banner.show_t -= dt as f32;
}

fn toggle_fly(pl: &mut Player, t: &Terrain) {
    pl.fly = !pl.fly;
    if !pl.fly {
        // land straight away rather than falling for minutes
        pl.y = meshgen::ground_under(t, pl.x, pl.z, pl.y) + EYE;
        pl.vy = 0.0;
    } else {
        pl.y += 3.0;
    }
}

fn clamp_to_wall(pl: &mut Player, banner: &mut Banner) {
    let r = pl.x.hypot(pl.z);
    if r > WALL_R {
        pl.x *= WALL_R / r;
        pl.z *= WALL_R / r;
        if banner.show_t <= 0.0 {
            banner.title = "The Cloudwall".into();
            banner.subtitle = "It can only be crossed late in the game".into();
            banner.show_t = 3.5;
        }
    }
}

// ---------------------------------------------------------------------
// Streaming: terrain chunks, trees and rocks, grass
// ---------------------------------------------------------------------

#[allow(clippy::too_many_arguments)]
fn stream_world(
    mut commands: Commands,
    mut assets: ResMut<Assets<Mesh>>,
    w: Res<GameWorld>,
    mats: Res<Mats>,
    pl: Res<Player>,
    q: Res<Quality>,
    mut st: ResMut<Streamer>,
    win: Query<&Window, With<bevy::window::PrimaryWindow>>,
    bk: Res<Breakage>,
) {
    let t = &w.0;
    let first = !st.ready;
    // ground dug since last time: the grass over it is grown again without the dug-out tufts
    while st.bare_seen < bk.bare.len() {
        let k = bk.bare[st.bare_seen];
        st.bare_seen += 1;
        for c in cells_over_patch(k, GRASS_CELL) {
            if let Some(Some(e)) = st.grass.remove(&c) {
                commands.entity(e).despawn();
            }
        }
    }
    let ground = meshgen::ground_under(t, pl.x, pl.z, pl.y);
    let above = pl.y - ground;
    if st.started == 0.0 {
        st.started = now_ms();
    }

    // Tiled loading: what to load is worked out again only when the player crosses into another tile, turns or
    // climbs past a step, or a new horizon is ready, and always from the middle of their tile. Land behind them
    // or hidden behind nearer ground is coarser; land in view comes first.
    let eye = Eye { x: pl.x, y: pl.y, z: pl.z, above, yaw: pl.yaw, half_fov: half_fov(&win) };
    let stamp = eye.stamp();
    let mut reselect = st.want.is_empty();
    if st.stamp != Some(stamp) {
        let moved = st.stamp.is_none_or(|o| o.tile != stamp.tile || o.climb != stamp.climb || o.flight != stamp.flight);
        st.stamp = Some(stamp);
        reselect = true;
        if moved {
            // flying high, nothing much is hidden: no horizon
            let c = eye.settled();
            st.next_horizon = (above < 300.0).then(|| Horizon::start([c.x, c.y, c.z], lod::view_distance_with(above, q.view).min(300_000.0)));
            // (the last horizon stands in until the new one is ready, unless it was seen from far off: after
            // fast travel, say)
            let far_off = st.horizon.as_ref().is_some_and(|h| {
                let e = h.eye();
                (e[0] - c.x).hypot(e[2] - c.z) > 3.0 * tiles::TILE || (e[1] - c.y).abs() > 200.0
            });
            if above >= 300.0 || far_off {
                st.horizon = None;
            }
        }
    }
    let st = &mut *st;
    // (behind the loading screen the whole horizon is worked out at once, so the first view isn't built twice)
    let per_frame = if first { Horizon::BINS } else { HORIZON_PER_FRAME };
    if st.next_horizon.as_mut().is_some_and(|h| h.fill(t, per_frame)) {
        st.horizon = st.next_horizon.take();
        reselect = true;
    }
    if reselect {
        let (want, n) = tiles::select(t, &eye.settled(), q.split_k, q.view, st.horizon.as_ref(), &mut st.tops);
        st.want = want;
        st.n_view = n;
    }

    // terrain: build missing chunks, those in view first, nearest first, a few per frame. The first view is
    // built in batches behind the loading screen (built in a single frame, its burst of memory and uploads to
    // the graphics chip was more than an iPhone 11 allows a page, and Safari closed it), and is shown once
    // what is in view is built; the rest follows.
    let budget = if first { first_batch(&q) } else { 3 };
    let mut built = 0;
    let mut view_missing = false;
    let want = std::mem::take(&mut st.want);
    for (i, k) in want.iter().enumerate() {
        if st.chunks.contains_key(k) {
            continue;
        }
        if built >= budget || (first && i >= st.n_view) {
            if i < st.n_view {
                view_missing = true;
            }
            break;
        }
        let c = meshgen::build_chunk(t, *k);
        let e = spawn_anchored(&mut commands, &mut assets, Anchor { x: c.origin[0], y: 0.0, z: c.origin[1] }, Vec::new());
        for (m, mat, is_water) in [(c.water, &mats.water, true), (c.lava, &mats.lava, false)] {
            if let Some(m) = m.filter(|m| !m.is_empty()) {
                let (mesh, aabb) = to_mesh(m);
                let id = commands.spawn((Mesh3d(assets.add(mesh)), MeshMaterial3d(mat.clone()), aabb, NotShadowCaster, ChildOf(e))).id();
                if is_water {
                    st.water.insert(*k, id);
                }
            }
        }
        if let Some(m) = c.terrain {
            let (mesh, aabb) = to_mesh(m);
            let land = commands.spawn((Mesh3d(assets.add(mesh)), MeshMaterial3d(mats.terrain.clone()), aabb, ChildOf(e))).id();
            st.land.insert(*k, land);
        }
        st.chunks.insert(*k, e);
        built += 1;
    }
    st.want = want;
    let want = &st.want;
    // drop chunks that are no longer wanted, once whatever replaces them is ready
    let wanted: HashSet<NodeKey> = want.iter().copied().collect();
    let stale: Vec<NodeKey> = st
        .chunks
        .keys()
        .copied()
        .filter(|k| !wanted.contains(k))
        .filter(|k| want.iter().filter(|w| w.contains(k) || k.contains(*w)).all(|w| st.chunks.contains_key(w)))
        .collect();
    for k in stale {
        if let Some(e) = st.chunks.remove(&k) {
            commands.entity(e).despawn();
        }
        st.land.remove(&k);
        st.water.remove(&k);
    }

    // grass tufts close to the player (not when flying)
    let grass_wanted = if above < 60.0 && q.grass_radius > 0.0 { cells_near(pl.x, pl.z, GRASS_CELL, q.grass_radius) } else { Vec::new() };
    let mut gb = if first { first_batch(&q) } else { 4 };
    for &(i, j) in &grass_wanted {
        if gb == 0 {
            break;
        }
        if st.grass.contains_key(&(i, j)) {
            continue;
        }
        let e = meshgen::grass_cell_except(t, i, j, q.fine, &|x, z| dug_away(&bk, t, x, z)).map(|m| {
            let (x, z) = ((i as f64 + 0.5) * GRASS_CELL, (j as f64 + 0.5) * GRASS_CELL);
            spawn_anchored(&mut commands, &mut assets, Anchor { x, y: 0.0, z }, vec![(m, mats.plants.clone())])
        });
        st.grass.insert((i, j), e);
        gb -= 1;
    }
    let keep_g: HashSet<(i64, i64)> = grass_wanted.iter().copied().collect();
    let drop_g: Vec<(i64, i64)> = st.grass.keys().copied().filter(|k| !keep_g.contains(k)).collect();
    for k in drop_g {
        if let Some(Some(e)) = st.grass.remove(&k) {
            commands.entity(e).despawn();
        }
    }
    // the first view is ready once every chunk in view is built
    if first && !view_missing {
        st.ready = true;
        let msg = format!("{} chunks in view built of {} wanted, {:.1} s after the game started", st.n_view, st.want.len(), (now_ms() - st.started) / 1000.0);
        info!("WorldShard first view: {msg}");
        page_set_text("wsFirstView", &msg);
    }
    if built > 0 || reselect {
        let have = st.want.iter().filter(|k| st.chunks.contains_key(k)).count();
        page_set_text("wsChunks", &format!("{have}/{} built, {} in view, {} kept", st.want.len(), st.n_view, st.chunks.len()));
    }
}

/// Terrain chunks (and grass cells) built per frame while the first view is
/// put together behind the loading screen: in batches on phones (lite and
/// phone quality); all at once at full quality, which iPads and computers
/// take in their stride (and software rendering in the tests needs).
fn first_batch(q: &Quality) -> usize {
    if q.name == "full" { usize::MAX } else { 24 }
}

/// Grid cells of side `cell` whose centres are within `radius` of (x, z), nearest first.
fn cells_near(x: f64, z: f64, cell: f64, radius: f64) -> Vec<(i64, i64)> {
    let (ci, cj) = ((x / cell).floor() as i64, (z / cell).floor() as i64);
    let n = (radius / cell).ceil() as i64 + 1;
    let mut v = Vec::new();
    for j in cj - n..=cj + n {
        for i in ci - n..=ci + n {
            let (cx, cz) = ((i as f64 + 0.5) * cell, (j as f64 + 0.5) * cell);
            if (cx - x).hypot(cz - z) < radius {
                v.push((i, j));
            }
        }
    }
    v.sort_by_key(|&(i, j)| (i - ci).abs() + (j - cj).abs());
    v
}

/// Cells (of side `cell`) in view first, keeping their order otherwise (nearest first).
fn view_first(cells: &mut Vec<(i64, i64)>, cell: f64, eye: &Eye) {
    let (mut seen, rest): (Vec<_>, Vec<_>) = cells.drain(..).partition(|&(i, j)| eye.sees_square(i as f64 * cell, j as f64 * cell, cell, 0.2));
    seen.extend(rest);
    *cells = seen;
}

// ---------------------------------------------------------------------
// Plants and rocks: real models near the player, stand-ins further out
// ---------------------------------------------------------------------

/// The models, made with the voxel engine's builders (`worldshard::models`): one mesh per part, and the
/// model's triangles kept for breaking it.
#[derive(Resource)]
struct ModelAssets {
    /// Each model's parts, while it is loaded (see `load_regions`), and their bounds (the meshes live on the
    /// graphics chip only, so the bounds are kept here for culling).
    parts: Vec<Option<Vec<Handle<Mesh>>>>,
    bounds: Vec<Vec<Aabb>>,
    data: Vec<Option<Arc<worldshard::models::ModelData>>>,
    /// Models asked for on the spot, outside the loaded sets (kept until
    /// the sets change).
    extra: HashSet<u16>,
}

fn empty_model_assets() -> ModelAssets {
    ModelAssets { parts: vec![None; MODELS.len()], bounds: vec![Vec::new(); MODELS.len()], data: vec![None; MODELS.len()], extra: HashSet::new() }
}

/// Build a model, if it isn't already.
fn ensure_model(meshes: &mut Assets<Mesh>, ma: &mut ModelAssets, m: u16) {
    if ma.parts[m as usize].is_some() {
        return;
    }
    let start = now_ms();
    let data = meshgen::model_data(m);
    let mut bounds = Vec::new();
    let handles = data
        .parts
        .iter()
        .map(|p| {
            let md = MeshData {
                positions: p.positions.clone(),
                normals: p.normals.clone(),
                colors: p.srgb.iter().map(|c| meshgen::lin3(*c)).collect(),
                indices: p.indices.clone(),
                uvs: Vec::new(),
            };
            let (mesh, aabb) = to_mesh(md);
            bounds.push(aabb);
            meshes.add(mesh)
        })
        .collect();
    let ms = now_ms() - start;
    if ms > 20.0 {
        info!("WorldShard built {} ({} triangles) in {:.0} ms", MODELS[m as usize].name, data.triangle_count(), ms);
    }
    ma.parts[m as usize] = Some(handles);
    ma.bounds[m as usize] = bounds;
    ma.data[m as usize] = Some(Arc::new(data));
}

/// A model that has been built.
fn model_ready(ma: &ModelAssets, m: u16) -> bool {
    ma.parts[m as usize].is_some()
}

/// Which model sets are loaded (each region's plants and rocks, and the
/// Bridge City's buildings), and when to look again.
#[derive(Resource, Default)]
struct RegionLoad {
    loaded: [bool; 7],
    wait: f32,
}

/// Each region's models load as the player nears it (within a few km of
/// its transition zone) and are let go well after they leave, so only the
/// regions around the player take up memory.
fn load_regions(
    time: Res<Time>,
    w: Res<GameWorld>,
    pl: Res<Player>,
    mut ma: ResMut<ModelAssets>,
    mut rl: ResMut<RegionLoad>,
) {
    rl.wait -= time.delta_secs();
    if rl.wait > 0.0 {
        return;
    }
    rl.wait = 0.5;
    let t = &w.0;
    let want = meshgen::wanted_sets(t, pl.x, pl.z, 6_000.0);
    let keep = meshgen::wanted_sets(t, pl.x, pl.z, 14_000.0);
    let mut changed = false;
    for k in 0..7 {
        if want[k] && !rl.loaded[k] {
            rl.loaded[k] = true;
            changed = true;
        } else if rl.loaded[k] && !keep[k] {
            rl.loaded[k] = false;
            changed = true;
        }
    }
    if !changed {
        return;
    }
    // let go of what no loaded set uses (cells still showing a model keep
    // it until they go)
    ma.extra.clear();
    let needed: HashSet<u16> = (0..7).filter(|&k| rl.loaded[k]).flat_map(meshgen::set_models).collect();
    for m in 0..MODELS.len() {
        if !needed.contains(&(m as u16)) {
            ma.parts[m] = None;
            ma.data[m] = None;
        }
    }
    let names: Vec<&str> = (0..7).filter(|&k| rl.loaded[k]).map(|k| meshgen::LOAD_SETS[k]).collect();
    info!("WorldShard models for: {}", names.join(", "));
    page_set_text("wsLoaded", &names.join(","));
}

/// One material per (part, tint), made the first time it is needed. The models carry their colours per vertex;
/// the tint shifts them by where a thing stands (darker leaves in the dark forest, warmer stone in the desert,
/// plaster and roofs varying from house to house).
fn plant_material(
    cache: &mut HashMap<(&'static str, Tint), Handle<StandardMaterial>>,
    materials: &mut Assets<StandardMaterial>,
    part: &'static str,
    tint: Tint,
) -> Handle<StandardMaterial> {
    if let Some(h) = cache.get(&(part, tint)) {
        return h.clone();
    }
    let c = meshgen::tint_factor(part, tint);
    let rough = match part {
        "Leaves" | "Needles" => 0.8,
        "Plant" | "Fungus" | "Fruit" => 0.7,
        "Roof" => 0.85,
        _ => 0.92,
    };
    let h = materials.add(StandardMaterial {
        base_color: Color::srgb(c[0], c[1], c[2]),
        double_sided: true,
        cull_mode: None,
        perceptual_roughness: rough,
        reflectance: 0.2,
        ..default()
    });
    cache.insert((part, tint), h.clone());
    h
}

#[derive(Resource, Default)]
struct Plants {
    /// frames streamed (with how many near cells are in, published as `wsPlants` for the smoke test)
    frames: u64,
    placements: HashMap<(i64, i64), Vec<Placement>>,
    near: HashMap<(i64, i64), Entity>,
    far: HashMap<(i64, i64), Option<Entity>>,
    detail: HashMap<(i64, i64), Option<Entity>>,
    materials: HashMap<(&'static str, Tint), Handle<StandardMaterial>>,
    ready: bool,
    /// how far through the dug patches (`Breakage::bare`) the small plants have caught up
    bare_seen: usize,
    /// the editor's changes to what things stand on or are (`Edits::props_changed`) looked at, the squares still
    /// to place again (at most three times a second), and when they last were
    props_seen: u64,
    props_rects: Vec<[f64; 4]>,
    props_last: f64,
}

/// Spawns real models for `placements` under one anchored entity.
#[allow(clippy::too_many_arguments)]
fn spawn_models(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    cache: &mut HashMap<(&'static str, Tint), Handle<StandardMaterial>>,
    ma: &ModelAssets,
    plain: &Handle<StandardMaterial>,
    kinds: &PropKinds,
    anchor: Anchor,
    placements: &[Placement],
    cast_shadows: bool,
    cell: Option<(i64, i64)>,
    mut vox: Option<&mut voxprops::VoxProps>,
) -> Entity {
    let parent = commands.spawn((anchor, Transform::default(), Visibility::default())).id();
    for (index, p) in placements.iter().enumerate() {
        // (mine entrances are stand-ins; things the editor took away have size 0)
        if p.model == model::MINE || p.scale <= 0.0 {
            continue;
        }
        let info = &MODELS[p.model as usize];
        let Some(handles) = &ma.parts[p.model as usize] else { continue };
        let tf = Transform { translation: Vec3::from_array(p.pos), rotation: Quat::from_rotation_y(p.rot), scale: Vec3::splat(p.scale) };
        // trees, bushes, boulders, buildings and the farm's things: one entity drawing the voxel build, in 80 cm
        // cubes to start with (voxprops.rs makes it finer as the player comes near)
        if let (Some(vp), Some(data)) = (vox.as_deref_mut(), ma.data[p.model as usize].as_ref()) {
            if worldshard::voxbuild::is_build(p.model) {
                let lod = worldshard::voxbuild::LODS.len() as u8 - 1;
                let (h, aabb) = vp.mesh(meshes, data, p.model, lod, p.tint);
                let mat = vp.material(materials);
                let mut e = commands.spawn((Mesh3d(h), MeshMaterial3d(mat), tf, aabb, ChildOf(parent), voxprops::VoxProp { model: p.model, tint: p.tint, lod }));
                if !cast_shadows {
                    e.insert(NotShadowCaster);
                }
                if let Some(cell) = cell {
                    e.insert(PropPart { cell, index: index as u32 });
                }
                continue;
            }
        }
        for (k, &part) in info.parts.iter().enumerate() {
            let mat = plant_material(cache, materials, part, p.tint);
            let mut e = commands.spawn((Mesh3d(handles[k].clone()), MeshMaterial3d(mat), tf, ChildOf(parent)));
            if let Some(b) = ma.bounds[p.model as usize].get(k) {
                e.insert(*b);
            }
            if !cast_shadows {
                e.insert(NotShadowCaster);
            }
            // (a near cell's things can be broken: see breaking.rs)
            if let Some(cell) = cell {
                e.insert(PropPart { cell, index: index as u32 });
            }
        }
    }
    // mine entrances have no model yet: use the stand-in shapes
    if let Some(m) = meshgen::placeholder_mesh(kinds, placements, false) {
        let (mesh, aabb) = to_mesh(m);
        commands.spawn((Mesh3d(meshes.add(mesh)), MeshMaterial3d(plain.clone()), aabb, ChildOf(parent)));
    }
    parent
}

#[allow(clippy::too_many_arguments)]
fn stream_plants(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    w: Res<GameWorld>,
    kinds: Res<Kinds>,
    mats: Res<Mats>,
    mut ma: ResMut<ModelAssets>,
    pl: Res<Player>,
    q: Res<Quality>,
    mut pt: ResMut<Plants>,
    win: Query<&Window, With<bevy::window::PrimaryWindow>>,
    bk: Res<Breakage>,
    mut vp: ResMut<voxprops::VoxProps>,
) {
    let vox_on = vp.on(&q);
    let t = &w.0;
    let first = !pt.ready;
    // ground dug since last time: the small plants over it go
    while pt.bare_seen < bk.bare.len() {
        let k = bk.bare[pt.bare_seen];
        pt.bare_seen += 1;
        for c in cells_over_patch(k, DETAIL_CELL) {
            if let Some(Some(e)) = pt.detail.remove(&c) {
                commands.entity(e).despawn();
            }
        }
    }
    // the editor changed what things stand on or are: the cells over it are placed again, the near ones at once
    // (the old one goes once the new is there)
    let mut redo: HashSet<(i64, i64)> = HashSet::new();
    let mut retire: Vec<Entity> = Vec::new();
    if bk.ground.edits.props_rev != pt.props_seen {
        let seen = pt.props_seen;
        let rects: Vec<[f64; 4]> = bk.ground.edits.props_changed.iter().filter(|(r, _)| *r > seen).map(|(_, q)| *q).collect();
        pt.props_rects.extend(rects);
        pt.props_seen = bk.ground.edits.props_rev;
    }
    if !pt.props_rects.is_empty() && now_ms() - pt.props_last > 330.0 {
        pt.props_last = now_ms();
        let rects = std::mem::take(&mut pt.props_rects);
        let over = |c: &(i64, i64), size: f64| {
            let (x0, z0) = (c.0 as f64 * size, c.1 as f64 * size);
            rects.iter().any(|r| x0 < r[2] && x0 + size > r[0] && z0 < r[3] && z0 + size > r[1])
        };
        let cells: Vec<(i64, i64)> = pt.placements.keys().copied().filter(|c| over(c, PROP_CELL)).collect();
        for c in cells {
            pt.placements.remove(&c);
            if let Some(e) = pt.near.remove(&c) {
                retire.push(e);
                redo.insert(c);
            }
            if let Some(Some(e)) = pt.far.remove(&c) {
                commands.entity(e).despawn();
            }
        }
        let small: Vec<(i64, i64)> = pt.detail.keys().copied().filter(|c| over(c, DETAIL_CELL)).collect();
        for c in small {
            if let Some(Some(e)) = pt.detail.remove(&c) {
                commands.entity(e).despawn();
            }
        }
    }
    pt.ready = true;
    let ground = meshgen::ground_under(t, pl.x, pl.z, pl.y);
    let above = pl.y - ground;
    let eye = Eye { x: pl.x, y: pl.y, z: pl.z, above, yaw: pl.yaw, half_fov: half_fov(&win) };
    let (near_want, far_want, detail_want) = if above < 400.0 {
        let all = cells_near(pl.x, pl.z, PROP_CELL, q.prop_radius);
        let mut near: Vec<(i64, i64)> = cells_near(pl.x, pl.z, PROP_CELL, q.near_radius);
        let near_set: HashSet<(i64, i64)> = near.iter().copied().collect();
        let mut far: Vec<(i64, i64)> = all.into_iter().filter(|c| !near_set.contains(c)).collect();
        let mut detail = if above < 60.0 && q.detail_radius > 0.0 { cells_near(pl.x, pl.z, DETAIL_CELL, q.detail_radius) } else { Vec::new() };
        // (tiled loading) what is in view first
        view_first(&mut near, PROP_CELL, &eye);
        view_first(&mut far, PROP_CELL, &eye);
        view_first(&mut detail, DETAIL_CELL, &eye);
        (near, far, detail)
    } else {
        (Vec::new(), Vec::new(), Vec::new())
    };
    let pt = &mut *pt;

    // near cells: real models, once they have loaded (till then, the
    // stand-in shapes)
    let mut budget = if first { usize::MAX } else { 2 };
    for &c in &near_want {
        if budget == 0 && !redo.contains(&c) {
            continue;
        }
        if pt.near.contains_key(&c) {
            continue;
        }
        let fine = q.fine;
        let edits = &bk.ground.edits;
        let pl_list = pt.placements.entry(c).or_insert_with(|| {
            let mut v = meshgen::prop_placements(t, c.0, c.1);
            v.retain(|p| fine || !meshgen::blades_only_fine(p.model));
            edits.edit_placements(t, &mut v, (c.0 as f64 + 0.5) * PROP_CELL, (c.1 as f64 + 0.5) * PROP_CELL, PROP_CELL * 0.5, true);
            v
        });
        let mut seen = HashSet::new();
        for p in pl_list.iter() {
            if p.model != model::MINE && seen.insert(p.model) && !model_ready(&ma, p.model) {
                ensure_model(&mut meshes, &mut ma, p.model);
                ma.extra.insert(p.model);
            }
        }
        let (x, z) = ((c.0 as f64 + 0.5) * PROP_CELL, (c.1 as f64 + 0.5) * PROP_CELL);
        let e = spawn_models(&mut commands, &mut meshes, &mut materials, &mut pt.materials, &ma, &mats.plants, &kinds.0, Anchor { x, y: 0.0, z }, pl_list, true, Some(c), vox_on.then_some(&mut *vp));
        pt.near.insert(c, e);
        budget = budget.saturating_sub(1);
    }
    for e in retire {
        commands.entity(e).despawn();
    }
    // far cells: one merged mesh of stand-in shapes each
    let mut budget = if first { if q.name == "full" { 60 } else { 16 } } else { 4 };
    for &c in &far_want {
        if budget == 0 {
            break;
        }
        if pt.far.contains_key(&c) {
            continue;
        }
        let edits = &bk.ground.edits;
        let pl_list = pt.placements.entry(c).or_insert_with(|| {
            let mut v = meshgen::prop_placements(t, c.0, c.1);
            edits.edit_placements(t, &mut v, (c.0 as f64 + 0.5) * PROP_CELL, (c.1 as f64 + 0.5) * PROP_CELL, PROP_CELL * 0.5, true);
            v
        });
        let e = meshgen::placeholder_mesh(&kinds.0, pl_list, true).map(|m| {
            let (x, z) = ((c.0 as f64 + 0.5) * PROP_CELL, (c.1 as f64 + 0.5) * PROP_CELL);
            spawn_anchored(&mut commands, &mut meshes, Anchor { x, y: 0.0, z }, vec![(m, mats.plants.clone())])
        });
        pt.far.insert(c, e);
        budget -= 1;
    }
    // swap levels of detail only once the replacement is there
    let near_set: HashSet<(i64, i64)> = near_want.iter().copied().collect();
    let far_set: HashSet<(i64, i64)> = far_want.iter().copied().collect();
    let drop_near: Vec<(i64, i64)> = pt.near.keys().copied().filter(|c| !near_set.contains(c) && (!far_set.contains(c) || pt.far.contains_key(c))).collect();
    for c in drop_near {
        if let Some(e) = pt.near.remove(&c) {
            commands.entity(e).despawn();
        }
    }
    let drop_far: Vec<(i64, i64)> = pt.far.keys().copied().filter(|c| !far_set.contains(c) && (!near_set.contains(c) || pt.near.contains_key(c))).collect();
    for c in drop_far {
        if let Some(Some(e)) = pt.far.remove(&c) {
            commands.entity(e).despawn();
        }
    }
    let keep: Vec<(i64, i64)> = pt.placements.keys().copied().filter(|c| !near_set.contains(c) && !far_set.contains(c)).collect();
    for c in keep {
        pt.placements.remove(&c);
    }

    pt.frames += 1;
    let done = near_want.iter().filter(|c| pt.near.contains_key(*c)).count();
    page_set_text("wsPlants", &format!("{done}/{} {}", near_want.len(), pt.frames));

    // small plants right around the player
    let mut budget = if first { usize::MAX } else { 3 };
    for &c in &detail_want {
        if budget == 0 {
            break;
        }
        if pt.detail.contains_key(&c) {
            continue;
        }
        let (dcx, dcz) = ((c.0 as f64 + 0.5) * DETAIL_CELL, (c.1 as f64 + 0.5) * DETAIL_CELL);
        let mut list: Vec<Placement> = meshgen::detail_placements(t, c.0, c.1)
            .into_iter()
            .filter(|p| (q.fine || !meshgen::blades_only_fine(p.model)) && !dug_away(&bk, t, dcx + p.pos[0] as f64, dcz + p.pos[2] as f64))
            .collect();
        // (on the sculpted ground; none where the editor took things away)
        bk.ground.edits.edit_placements(t, &mut list, dcx, dcz, DETAIL_CELL * 0.5, false);
        list.retain(|p| p.scale > 0.0);
        let mut seen = HashSet::new();
        for p in &list {
            if seen.insert(p.model) && !model_ready(&ma, p.model) {
                ensure_model(&mut meshes, &mut ma, p.model);
                ma.extra.insert(p.model);
            }
        }
        let e = (!list.is_empty()).then(|| {
            let (x, z) = ((c.0 as f64 + 0.5) * DETAIL_CELL, (c.1 as f64 + 0.5) * DETAIL_CELL);
            spawn_models(&mut commands, &mut meshes, &mut materials, &mut pt.materials, &ma, &mats.plants, &kinds.0, Anchor { x, y: 0.0, z }, &list, false, None, None)
        });
        pt.detail.insert(c, e);
        budget -= 1;
    }
    let detail_set: HashSet<(i64, i64)> = detail_want.iter().copied().collect();
    let drop_detail: Vec<(i64, i64)> = pt.detail.keys().copied().filter(|c| !detail_set.contains(c)).collect();
    for c in drop_detail {
        if let Some(Some(e)) = pt.detail.remove(&c) {
            commands.entity(e).despawn();
        }
    }
}

/// The city's distant blocks give way to the real houses near the player.
fn show_city_pieces(pl: Res<Player>, w: Res<GameWorld>, q: Res<Quality>, mut pieces: Query<(&CityPiece, &mut Visibility)>) {
    let t = &w.0;
    let b = &t.bridge;
    let above = pl.y - meshgen::ground_under(t, pl.x, pl.z, pl.y);
    // props (and the houses with them) are only drawn near the ground
    let props_on = above < 400.0;
    let (u, v) = b.to_deck(pl.x, pl.z);
    let hide_r = (q.prop_radius - 100.0).max(q.near_radius + 60.0);
    for (c, mut vis) in &mut pieces {
        let du = (c.u0 - u).max(u - c.u1).max(0.0);
        let d = du.hypot((v.abs() - b.half_w).max(0.0));
        let want = if props_on && d < hide_r { Visibility::Hidden } else { Visibility::Inherited };
        if *vis != want {
            *vis = want;
        }
    }
}


/// Draws everything relative to the camera, which always sits at x = z = 0.
#[allow(clippy::type_complexity)]
fn place_relative(
    pl: Res<Player>,
    mut anchored: Query<(&Anchor, &mut Transform), (Without<Camera3d>, Without<SkyDome>)>,
    mut cams: Query<&mut Transform, (With<Camera3d>, Without<Anchor>, Without<SkyDome>)>,
    mut sky: Query<&mut Transform, (With<SkyDome>, Without<Anchor>, Without<Camera3d>)>,
    mut projections: Query<&mut Projection, With<Camera3d>>,
    w: Res<GameWorld>,
) {
    // the near clip plane moves out when flying high, which keeps the
    // depth buffer precise for land and sea thousands of km away
    let above = (pl.y - meshgen::ground_under(&w.0, pl.x, pl.z, pl.y)).max(0.0);
    let near = (above * 0.02).clamp(0.3, 50_000.0) as f32;
    for mut proj in &mut projections {
        if let Projection::Perspective(p) = &mut *proj {
            if (p.near - near).abs() > p.near * 0.05 {
                p.near = near;
            }
        }
    }
    for (a, mut tf) in &mut anchored {
        tf.translation = Vec3::new((a.x - pl.x) as f32, a.y as f32, (a.z - pl.z) as f32);
    }
    for mut tf in &mut cams {
        tf.translation = Vec3::new(0.0, pl.y as f32, 0.0);
        tf.rotation = Quat::from_rotation_y(-pl.yaw as f32) * Quat::from_rotation_x(pl.pitch as f32);
    }
    for mut tf in &mut sky {
        tf.translation = Vec3::new(0.0, pl.y as f32, 0.0);
    }
}

// ---------------------------------------------------------------------
// Day and night, sky and haze
// ---------------------------------------------------------------------

fn rgb(c: [f32; 3]) -> Color {
    Color::srgb(c[0].clamp(0.0, 1.0), c[1].clamp(0.0, 1.0), c[2].clamp(0.0, 1.0))
}

#[allow(clippy::too_many_arguments)]
fn sky_and_light(
    pl: Res<Player>,
    w: Res<GameWorld>,
    mut clear: ResMut<ClearColor>,
    mut ambient: ResMut<GlobalAmbientLight>,
    mut sky_light: Query<(&mut DirectionalLight, &mut Transform), With<Sun>>,
    mut fogs: Query<&mut DistanceFog>,
    mut ground_materials: ResMut<Assets<GroundMaterial>>,
    mut sky_materials: ResMut<Assets<SkyMaterial>>,
    mats: Res<Mats>,
    sky_mats: Res<SkyMats>,
    q: Res<Quality>,
    bk: Res<Breakage>,
    wz: Res<water::WaterZone>,
    wm: Res<water::WaterMats>,
    vg: Res<voxels::VoxGround>,
) {
    let s = sun_state(pl.hours);
    clear.0 = rgb(s.sky_col);
    ambient.brightness = 420.0 + 820.0 * s.day;
    let amax = s.sky_amb[2].max(0.01);
    ambient.color = rgb([s.sky_amb[0] / amax, s.sky_amb[1] / amax, 1.0]);
    // the light comes from the sun by day and the moon by night; the giants'
    // shadows follow it
    let sun = 6000.0 * s.sun_col[0].max(s.sun_col[1]).max(s.sun_col[2]);
    let moon = 9000.0 * s.moon_col[2];
    let (col, dir, lux, strength) = if sun >= moon { (s.sun_col, s.sun_dir, sun, s.day) } else { ([0.6, 0.7, 1.0], s.moon_dir, moon, 0.5 * (1.0 - s.day)) };
    let light_dir = [dir[0], dir[1].max(0.02), dir[2]];
    // standing in a giant's shadow dims the light on everything around you
    let shade_here = (w.0.giant_shadow([pl.x, pl.y + 2.0, pl.z], [light_dir[0] as f64, light_dir[1] as f64, light_dir[2] as f64]) as f32) * strength;
    if let Ok((mut light, mut tf)) = sky_light.single_mut() {
        let m = col[0].max(col[1]).max(col[2]).max(0.001);
        light.illuminance = lux * (1.0 - 0.85 * shade_here);
        light.color = rgb([col[0] / m, col[1] / m, col[2] / m]);
        *tf = Transform::IDENTITY.looking_to(-Vec3::from_array(dir), Vec3::Y);
    }
    // haze: the terrain shader works it out along each line of sight; water,
    // plants and clouds use the haze density at the camera's height
    let day = s.day;
    let haze = rgb(s.fog_col);
    let lin = |c: Color| {
        let l = c.to_linear();
        Vec4::new(l.red, l.green, l.blue, 1.0)
    };
    let haze_lin = lin(haze);
    let sun_lin = lin(rgb(s.sun_col));
    let t = &w.0;
    let ground = meshgen::ground_under(t, pl.x, pl.z, pl.y);
    let above = (pl.y - ground).max(0.0);

    // the region's ground mist, thickest in the early morning
    let wr = t.region_mix(pl.x, pl.z);
    let (mut md, mut mh, mut mc) = (0.0f32, 0.0f32, [0.0f32; 3]);
    for (k, &wk) in wr.iter().enumerate() {
        let wk = wk as f32;
        md += wk * MIST[k].0;
        mh += wk * MIST[k].1;
        for c in 0..3 {
            mc[c] += wk * MIST[k].2[c];
        }
    }
    let morning = 1.0 + 1.5 * (-((pl.hours as f32 - 7.0) / 2.0).powi(2)).exp();
    md *= morning;
    let mist_lin = lin(rgb(mc)) * (0.15 + 0.85 * day);
    let mist_here = md * (-(above as f32) / mh.max(1.0)).exp();

    let cam_density = HAZE_DENSITY * (-(pl.y.max(0.0) as f32) / HAZE_SCALE_HEIGHT).exp();
    let mist_share = mist_here / (cam_density + mist_here).max(1e-9);
    for mut fog in &mut fogs {
        let fc = haze_lin.truncate() * (1.0 - mist_share) + mist_lin.truncate() * mist_share;
        fog.color = Color::linear_rgb(fc.x, fc.y, fc.z);
        fog.falloff = FogFalloff::Exponential { density: cam_density + mist_here };
        fog.directional_light_color = Color::srgba(1.0, 0.9, 0.7, 0.45 * day);
    }
    if let Some(mut g) = ground_materials.get_mut(&mats.ground) {
        let u = &mut g.extension.u;
        u.color = haze_lin;
        u.sun_dir = Vec4::new(light_dir[0], light_dir[1], light_dir[2], strength);
        u.params.z = shade_here;
        u.sun_col = Vec4::new(sun_lin.x, sun_lin.y, sun_lin.z, 0.55 * day);
        u.mist = Vec4::new(md, mh, ground as f32, 0.0);
        u.mist_col = mist_lin;
        let mut peaks = [Vec4::ZERO; 24];
        for (k, sp) in t.shadow_peaks().iter().take(12).enumerate() {
            peaks[2 * k] = Vec4::new((sp.x - pl.x) as f32, (sp.z - pl.z) as f32, sp.spire_m as f32, sp.spire_r as f32);
            peaks[2 * k + 1] = Vec4::new(sp.body_m as f32, sp.body_r as f32, sp.body_p as f32, sp.reach() as f32);
        }
        u.peaks = peaks;
        // (no close-up ground detail on lite quality: it costs too much there)
        let detail = if q.name == "lite" { 0.0 } else { 1.0 };
        u.detail = Vec4::new(pl.x.rem_euclid(4096.0) as f32, (pl.play_sec % 4096.0) as f32, pl.z.rem_euclid(4096.0) as f32, detail);
        let (holes, tops, n) = breaking::hole_rects(&bk, pl.x, pl.z);
        u.holes = holes;
        u.holes_top = tops;
        u.holes_n = Vec4::new(n as f32, 0.0, 0.0, 0.0);
        u.vzone = vg.active.map_or(Vec4::ZERO, |r| Vec4::new((r[0] - pl.x) as f32, (r[1] - pl.z) as f32, (r[2] - pl.x) as f32, (r[3] - pl.z) as f32));
    }
    // the smooth land and the voxel ground: the same, each with its flag
    if let Some(ext) = ground_materials.get(&mats.ground).map(|g| g.extension.clone()) {
        for (h, flag) in [(&mats.terrain, 2.0), (&mats.voxel, 1.0)] {
            if let Some(mut m) = ground_materials.get_mut(h) {
                m.extension = ext.clone();
                m.extension.u.holes_n.w = flag;
            }
        }
    }
    // dug patches draw their ground with the same look (but keep their own squares)
    if let Some(h) = bk.patch_material() {
        let ext = ground_materials.get(&mats.ground).map(|g| g.extension.clone());
        if let (Some(ext), Some(mut pm)) = (ext, ground_materials.get_mut(h)) {
            pm.extension = ext;
            pm.extension.u.holes_n.y = 1.0;
        }
    }
    // the water and lava: the same uniform, each in its mode. The world's water and lava leave out the dug
    // squares (the voxel water draws there) and the world's sea the waves' field; the voxel water, lava, rock
    // and waves keep them
    if let Some(mut ext) = ground_materials.get(&mats.ground).map(|g| g.extension.clone()) {
        ext.u.sky = { let z = lin(rgb(s.sky_col)) * 0.72; Vec4::new(z.x, z.y, z.z, 1.0) };
        ext.u.waves = wz.wave_rect.map_or(Vec4::ZERO, |r| Vec4::new((r[0] - pl.x) as f32, (r[1] - pl.z) as f32, (r[2] - pl.x) as f32, (r[3] - pl.z) as f32));
        // (the world's water leaves out the voxel ground's square, flag 2; the voxel ground's water draws there)
        for (h, mode, keep, flag) in [
            (&mats.water, 2.0, 0.0, 2.0),
            (&mats.vwater, 2.0, 0.0, 1.0),
            (&mats.lava, 3.0, 0.0, 0.0),
            (&wm.voxel, 1.0, 1.0, 0.0),
            (&wm.waves, 4.0, 1.0, 0.0),
            (&wm.lava, 3.0, 1.0, 0.0),
            (&wm.rock, 0.0, 1.0, 0.0),
        ] {
            if let Some(mut m) = ground_materials.get_mut(h) {
                m.extension = ext.clone();
                m.extension.u.holes_n.y = keep;
                m.extension.u.holes_n.z = mode;
                m.extension.u.holes_n.w = flag;
            }
        }
    }

    // sky and Cloudwall: gradient, sun, clouds that drift and vary by day
    // and by region (dry Northeast skies, cloudier wet Northwest)
    let sky_lin = lin(rgb(s.sky_col));
    let zenith = sky_lin * 0.72;
    let horizon = (sky_lin * 1.12) * 0.65 + haze_lin * 0.35;
    let cover_region = (wr[5] * 0.18 + wr[3] * 0.1 + wr[2] * 0.05 - wr[1] * 0.25 - wr[4] * 0.05) as f32;
    let cover = (0.45 + 0.22 * ((pl.day as f32) * 1.7 + pl.hours as f32 / 9.0).sin() + cover_region).clamp(0.05, 0.95);
    // clouds drift and stars twinkle in real seconds (the game clock runs
    // 24 to 36 times faster than real time)
    let secs = pl.play_sec.rem_euclid(86400.0) as f32;
    for (handle, mode) in [(&sky_mats.dome, 0.0f32), (&sky_mats.wall, 1.0f32)] {
        if let Some(mut m) = sky_materials.get_mut(handle) {
            m.extension.u = SkyUniform {
                sun: Vec4::new(s.sun_dir[0], s.sun_dir[1], s.sun_dir[2], day),
                sun_col: Vec4::new(sun_lin.x, sun_lin.y, sun_lin.z, secs),
                zenith,
                horizon: Vec4::new(horizon.x, horizon.y, horizon.z, mode),
                cam: Vec4::new((pl.x / 1000.0) as f32, above as f32, (pl.z / 1000.0) as f32, pl.y as f32),
                haze: Vec4::new(haze_lin.x, haze_lin.y, haze_lin.z, HAZE_DENSITY),
                misc: Vec4::new(HAZE_SCALE_HEIGHT, cover, 0.0, 0.0),
            };
        }
    }
}

// ---------------------------------------------------------------------
// HUD and saving
// ---------------------------------------------------------------------

#[allow(clippy::type_complexity)]
fn update_hud(
    pl: Res<Player>,
    w: Res<GameWorld>,
    banner: Res<Banner>,
    save: Res<SaveState>,
    mut buttons: Query<(&FlyButton, &mut BackgroundColor)>,
    mode: Res<BreakMode>,
    bk: Res<Breakage>,
    mut texts: ParamSet<(
        Query<&mut Text, With<ClockText>>,
        Query<&mut Text, With<StatusText>>,
        Query<&mut Text, With<CompassText>>,
        Query<(&mut Text, &mut TextColor), With<BannerTitle>>,
        Query<(&mut Text, &mut TextColor), With<BannerSub>>,
        Query<&mut Text, With<SpeedLabel>>,
        Query<&mut Text, With<ToolLabel>>,
        Query<&mut Text, With<InvText>>,
    )>,
) {
    let ground = meshgen::ground_under(&w.0, pl.x, pl.z, pl.y);
    let alt = if pl.fly { pl.y } else { pl.y - EYE };
    let alt_text = if alt.abs() >= 10_000.0 { format!("{:.0} km", alt / 1000.0) } else { format!("{:.0} m", alt) };
    let above = pl.y - ground;
    if let Ok(mut t) = texts.p0().single_mut() {
        let mut s = format!("Day {}  {}  |  {}", pl.day, clock_text(pl.hours), alt_text);
        if pl.fly {
            let a = above.max(0.0);
            let a = if a >= 10_000.0 { format!("{:.0} km", a / 1000.0) } else { format!("{:.0} m", a) };
            s.push_str(&format!("\nFLY: {} above ground", a));
        }
        if t.0 != s {
            t.0 = s;
        }
    }
    if let Ok(mut t) = texts.p1().single_mut() {
        if t.0 != save.status {
            t.0 = save.status.clone();
        }
    }
    if let Ok(mut t) = texts.p2().single_mut() {
        let deg = (pl.yaw.to_degrees()).rem_euclid(360.0);
        let names = ["N", "NE", "E", "SE", "S", "SW", "W", "NW"];
        let dir = names[(((deg + 22.5) / 45.0) as usize) % 8];
        // and the map grid's square ("C4-37"), where there is one
        let s = match maptiles::grid_ref(pl.x, pl.z) {
            Some(g) => format!("{dir}  {:03.0}   {g}", deg),
            None => format!("{dir}  {:03.0}", deg),
        };
        if t.0 != s {
            t.0 = s;
        }
    }
    let alpha = banner.show_t.clamp(0.0, 1.0);
    let ink = Color::srgba(0.97, 0.94, 0.86, alpha);
    if let Ok((mut t, mut c)) = texts.p3().single_mut() {
        let up = banner.title.to_uppercase();
        if t.0 != up {
            t.0 = up;
        }
        c.0 = ink;
    }
    if let Ok((mut t, mut c)) = texts.p4().single_mut() {
        if t.0 != banner.subtitle {
            t.0 = banner.subtitle.clone();
        }
        c.0 = ink;
    }
    if let Ok(mut t) = texts.p5().single_mut() {
        let s = ["x30", "x300", "x3k", "x30k"][pl.fly_speed.min(3)].to_string();
        if t.0 != s {
            t.0 = s;
        }
    }
    if let Ok(mut t) = texts.p6().single_mut() {
        let s = bk.tool.name();
        if t.0 != s {
            t.0 = s.to_string();
        }
    }
    if let Ok(mut t) = texts.p7().single_mut() {
        // litres gathered (shown once there is any)
        let parts: Vec<String> = worldshard::breakage::Stuff::ALL
            .iter()
            .filter(|s| bk.inv[**s as usize] > 0)
            .map(|s| format!("{} {}", s.name(), litres(bk.inv[*s as usize])))
            .collect();
        let s = parts.join("  ");
        if t.0 != s {
            t.0 = s;
        }
    }
    for (b, mut bg) in &mut buttons {
        let on = (pl.fly && *b == FlyButton::Toggle) || (mode.on && *b == FlyButton::Break);
        let want = if on { Color::srgba(0.85, 0.62, 0.2, 0.75) } else { Color::srgba(0.05, 0.07, 0.12, 0.55) };
        if bg.0 != want {
            bg.0 = want;
        }
    }
}

/// "740 L", "12.5 m³".
fn litres(l: u64) -> String {
    if l >= 10_000 {
        format!("{:.1} m³", l as f64 / 1000.0)
    } else {
        format!("{l} L")
    }
}

/// Saves to the browser a few seconds after the player moves, straight away
/// on reaching a new place, and every 30 s while playing. The page's
/// "Save file" button turns this into a file the player can keep in Drive.
fn autosave(time: Res<Time>, pl: Res<Player>, bk: Res<Breakage>, mut save: ResMut<SaveState>) {
    let dt = time.delta_secs();
    save.since_save += dt;
    let moved = ((pl.x - save.last[0]).powi(2) + (pl.y - save.last[1]).powi(2) + (pl.z - save.last[2]).powi(2)).sqrt();
    if moved > 2.0 {
        save.dirty = true;
    }
    // something broken or dug: save soon
    if bk.edits().len() != save.last_edits {
        save.dirty = true;
        save.since_change = save.since_change.max(3.0);
    }
    if save.dirty {
        save.since_change += dt;
    }
    let new_place = pl.visited.len() != save.last_visited;
    if !(new_place || (save.dirty && save.since_change >= 4.0) || save.since_save >= 30.0) {
        return;
    }
    let data = SaveData {
        x: pl.x,
        z: pl.z,
        yaw: pl.yaw,
        pitch: pl.pitch,
        hours: pl.hours,
        day: pl.day,
        visited: pl.visited.clone(),
        play_sec: pl.play_sec,
        saved_at: now_ms(),
        fly: pl.fly,
        y: pl.y,
        edits: bk.edits().to_vec(),
        inv: bk.inv,
    };
    save.status = if storage_set(&data.to_json()) {
        format!("Saved - Day {} {}", pl.day, clock_text(pl.hours))
    } else {
        "Saving is not available here".into()
    };
    save.dirty = false;
    save.since_change = 0.0;
    save.since_save = 0.0;
    save.last = [pl.x, pl.y, pl.z];
    save.last_visited = pl.visited.len();
    save.last_edits = bk.edits().len();
}

/// Writes the game's memory use to the browser console now and then
/// (handy when a phone runs out of memory).
fn log_memory(time: Res<Time>, mut next: Local<f32>) {
    if time.elapsed_secs() < *next {
        return;
    }
    // every 2 seconds while the world is first built (when a phone is most
    // likely to run short), then every 20
    *next = time.elapsed_secs() + if time.elapsed_secs() < 90.0 { 2.0 } else { 20.0 };
    #[cfg(target_arch = "wasm32")]
    {
        let mb = core::arch::wasm32::memory_size::<0>() as f64 * 65536.0 / 1_048_576.0;
        info!("WorldShard memory: {:.0} MB", mb);
    }
}

fn hide_loader(st: Res<Streamer>, mut frames: Local<u32>) {
    if st.ready && *frames < 3 {
        *frames += 1;
        if *frames == 3 {
            remove_loading_cover();
        }
    }
}

// ---------------------------------------------------------------------
// Settings sliders, the map and fast travel (with the web page)
// ---------------------------------------------------------------------

/// The settings sliders on the page store "view=3600;detail=1;trees=520;
/// plants=56;shadows=400" (km, multiple, metres, metres, metres).
const SETTINGS_KEY: &str = "worldshard-settings";
/// A fast-travel request from the map: "id;x;z" (world metres).
const TRAVEL_KEY: &str = "worldshard-travel";

#[derive(Default)]
struct SettingsPoll {
    wait: f32,
    started: bool,
    last: String,
}

fn quality_json(q: &Quality, dev: &Quality) -> String {
    format!(
        "{{\"view\":{:.0},\"detail\":{:.2},\"trees\":{:.0},\"plants\":{:.0},\"shadows\":{:.0},\"name\":\"{}\"}}",
        q.view / 1000.0,
        q.split_k / dev.split_k,
        q.prop_radius,
        q.grass_radius,
        q.shadow_distance,
        q.name
    )
}

/// Apply the page's settings sliders on top of this device's quality.
fn apply_settings(
    time: Res<Time>,
    mut poll: Local<SettingsPoll>,
    dev: Res<DeviceQuality>,
    mut q: ResMut<Quality>,
    mut sun: Query<(Entity, &mut DirectionalLight), With<Sun>>,
    mut commands: Commands,
) {
    poll.wait -= time.delta_secs();
    if poll.wait > 0.0 {
        return;
    }
    poll.wait = 0.3;
    let raw = page_get(SETTINGS_KEY).unwrap_or_default();
    if poll.started && raw == poll.last {
        return;
    }
    poll.started = true;
    poll.last = raw.clone();
    let d = dev.0;
    let mut nq = d;
    for part in raw.split(';') {
        let Some((k, v)) = part.split_once('=') else { continue };
        let Ok(v) = v.trim().parse::<f64>() else { continue };
        match k.trim() {
            "view" => nq.view = (v * 1000.0).clamp(150_000.0, 5_500_000.0),
            "detail" => nq.split_k = (d.split_k * v).clamp(0.3, 2.0),
            "trees" => {
                nq.prop_radius = v.clamp(60.0, 2_000.0);
                nq.near_radius = (v * 0.2).clamp(30.0, 200.0);
            }
            "plants" => {
                nq.grass_radius = v.clamp(0.0, 150.0);
                nq.detail_radius = (v * 0.8).clamp(0.0, 120.0);
            }
            "shadows" => nq.shadow_distance = v.clamp(0.0, 1_000.0) as f32,
            _ => {}
        }
    }
    *q = nq;
    if let Ok((e, mut light)) = sun.single_mut() {
        light.shadow_maps_enabled = nq.shadow_distance > 0.0;
        if nq.shadow_distance > 0.0 {
            commands.entity(e).insert(
                CascadeShadowConfigBuilder {
                    num_cascades: 1,
                    minimum_distance: 0.3,
                    first_cascade_far_bound: nq.shadow_distance * 0.12,
                    maximum_distance: nq.shadow_distance,
                    overlap_proportion: 0.2,
                }
                .build(),
            );
        }
    }
    page_set_text("wsSettings", &quality_json(&nq, &d));
    page_set_text("wsDefaults", &quality_json(&d, &d));
}

#[derive(Default)]
struct BridgeState {
    wait: f32,
    /// the map tile being drawn for the page
    tile: Option<MapTile>,
    places_sent: bool,
    last_travel: String,
}

fn json_text(t: &str) -> String {
    t.replace('\\', "\\\\").replace('"', "\\\"")
}

/// Map tiles for the map screen. The page lists the tiles it still needs in `window.wsMapWant` ("level/i/j,…",
/// most wanted first) and `window.wsMapOpen` is "1" while the map is open; each finished tile is handed over as
/// `window.wsTile_level_i_j` (RGBA bytes), which the page takes and removes. A little is drawn each frame: more
/// while the map is open (the player is looking at it, not the world), a little while it is shut (the first
/// tiles, so the map opens drawn).
fn map_tiles(b: &mut BridgeState, t: &worldshard::world::Terrain, dt: f64) {
    let want = page_read("wsMapWant").unwrap_or_default();
    let keys: Vec<(u32, u32, u32)> = want.split(',').filter_map(maptiles::parse_key).collect();
    if keys.is_empty() {
        b.tile = None;
        return;
    }
    // drop the tile being drawn if the page no longer wants it (the view moved on)
    if b.tile.as_ref().is_some_and(|m| !keys.contains(&(m.level, m.i, m.j))) {
        b.tile = None;
    }
    let open = page_read("wsMapOpen").as_deref() == Some("1");
    let budget = if open { (dt * 1000.0 * 0.7).clamp(14.0, 60.0) } else { 3.0 };
    let start = now_ms();
    while now_ms() - start < budget {
        if b.tile.is_none() {
            // the first wanted tile not already handed over and waiting for the page
            let next = keys.iter().find(|&&(l, i, j)| !page_has(&format!("wsTile_{l}_{i}_{j}")));
            let Some(&(l, i, j)) = next else { return };
            b.tile = Some(MapTile::new(l, i, j));
        }
        let Some(m) = b.tile.as_mut() else { return };
        m.build_rows(t, 2);
        if m.done() {
            page_set_bytes(&format!("wsTile_{}_{}_{}", m.level, m.i, m.j), &m.rgba);
            b.tile = None;
            if !open {
                return;
            }
        }
    }
}

/// The map screen and fast travel: give the page the island map, the places
/// and where the player is; carry out travel requests from it.
#[allow(clippy::too_many_arguments)]
fn web_bridge(
    time: Res<Time>,
    mut b: Local<BridgeState>,
    w: Res<GameWorld>,
    mut pl: ResMut<Player>,
    mut streamer: ResMut<Streamer>,
    mut plants: ResMut<Plants>,
    mut save: ResMut<SaveState>,
) {
    let t = &w.0;
    if !streamer.ready {
        return;
    }
    if !b.places_sent {
        b.places_sent = true;
        let list: Vec<String> = places(t)
            .iter()
            .map(|p| format!("{{\"name\":\"{}\",\"sub\":\"{}\",\"x\":{:.0},\"z\":{:.0}}}", json_text(&p.name), json_text(&p.sub), p.x, p.z))
            .collect();
        let peaks: Vec<String> = t.shadow_peaks().iter().map(|p| format!("[{:.0},{:.0},{:.0}]", p.x, p.z, t.height(p.x, p.z))).collect();
        page_set_text("wsPlaces", &format!("{{\"places\":[{}],\"peaks\":[{}]}}", list.join(","), peaks.join(",")));
        page_set_text("wsMapInfo", &maptiles::info_json());
    }
    map_tiles(&mut b, t, time.delta_secs() as f64);
    b.wait -= time.delta_secs();
    if b.wait > 0.0 {
        return;
    }
    b.wait = 0.2;
    page_set_text("wsPlayer", &format!("{:.0},{:.0},{:.3},{}", pl.x, pl.z, pl.yaw, pl.fly as u8));
    let Some(req) = page_get(TRAVEL_KEY) else { return };
    if req.is_empty() || req == b.last_travel {
        return;
    }
    b.last_travel = req.clone();
    let parts: Vec<f64> = req.split(';').filter_map(|v| v.trim().parse::<f64>().ok()).collect();
    if parts.len() < 3 || !parts[1].is_finite() || !parts[2].is_finite() {
        return;
    }
    let (x, z) = (parts[1], parts[2]);
    if x.hypot(z) > WALL_R {
        return;
    }
    // go there: land on the ground (or keep flying just above it) and
    // build the world around the new spot at once. (Tests may add
    // ";yaw;pitch;hours;fly;height" to set the view too.)
    pl.x = x;
    pl.z = z;
    if parts.len() >= 6 && parts[3..6].iter().all(|v| v.is_finite()) {
        pl.yaw = parts[3];
        pl.pitch = parts[4];
        pl.hours = parts[5].rem_euclid(24.0);
    }
    if parts.len() >= 7 {
        pl.fly = parts[6] > 0.5;
    }
    let ground = meshgen::ground_under(t, x, z, f64::INFINITY);
    pl.y = match (pl.fly, parts.get(7)) {
        (true, Some(&y)) if y.is_finite() && y > ground + 2.0 => y,
        (true, _) => ground + 150.0,
        _ => ground + EYE,
    };
    pl.vy = 0.0;
    streamer.ready = false;
    plants.ready = false;
    save.dirty = true;
}
