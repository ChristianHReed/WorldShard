# WorldShard: Rust code

The code lives in the GitHub repo **ChristianHReed/WorldShard** (https://github.com/ChristianHReed/WorldShard). The repo is the up-to-date copy; this page is a map of it. Updated 2026-12-08.

- **Live game** (built from `main`): https://christianhreed.github.io/WorldShard/
- **Test builds:** each open pull request gets its own copy at `https://christianhreed.github.io/WorldShard/pr/<number>/`, with its own save.

## What is where (live, on `main`)

| Path | What it is |
|---|---|
| `src/worldgen/island.rs` | The design-map recipe: island shape, regions, colours. Seed 20261117. |
| `src/worldgen/terrain.rs` | The full-size world, sampled anywhere in metres: the two giant peaks and their range, each region's landforms, the border ranges, rivers and canyon, lava from St. Helens, lakes, fields, cliffs, sea stacks and beaches, and ground-level detail the map is too coarse to show. Also works out where the giants' shadows fall. |
| `src/worldgen/features.rs` | Landforms and landmarks placed by design: the tablelands, the oases, the Needles, the Terrace Lakes and their waterfalls, and the ruined outpost's levelled ground. |
| `src/worldgen/borders.rs` | The region borders: the Great Canyon (stepped walls, the slot at its middle, the natural wall at its seaward end), the three rivers (meanders, falling water levels, valleys) and where the bridge crosses. |
| `src/city.rs` | The Bridge City's layout: houses in rows along the avenue, cross streets, squares, watchtowers and gate towers. |
| `src/landmarks.rs` | Meshes for the ruined outpost and the Terrace Lakes' waterfalls. |
| `src/bridge.rs` | The bridge's meshes: deck, parapets, the great arch, piers and smaller arches, and the city's distant look. |
| `src/lod.rs` | Level of detail: terrain chunks 256 m across near the camera, coarser further out, finer around the giant peaks. |
| `src/meshgen.rs` | Mesh data: terrain chunks (with water and lava), where trees, plants and rocks go, grass, the Cloudwall, the sky dome. Also which models each region uses, for loading them by region. |
| `src/voxel/` | The designer's voxel engine (voxel-engine 0.1.0, MIT), ported from TypeScript: `core.rs` (box voxels), `shell.rs` (smooth until broken: shells, blows, collapse, flying chunks). Checked number for number against the JS build by `tools/voxel-golden.mjs` (`src/voxel/testdata/golden.txt`). |
| `src/breakage.rs` | The game side of breaking: props turned into shells (with their textures' colours on the cut faces), the ground near the player cut into patches from the terrain's own triangles, aiming rays, and the flying pieces' meshes. |
| `src/places.rs` | Places to fast-travel to (the start, each region, both summits, the Bridge City and the landmarks), and the island map drawn for the map screen. |
| `src/sky.rs` | Day and night: sun and moon direction, light, sky and haze colours. |
| `src/save.rs` | Save format v2, read and write, with the list of edits (what was broken and dug). Older v1 saves are moved to the same spot on the full-size island. |
| `game/src/main.rs` | The game in **Bevy 0.20**. It streams the world around the player and draws everything relative to the camera. It has walking (on the bridge deck too), running, swimming, jumping, a fly-through mode, mouse and touch controls, day/night, sun shadows, region banners, a compass, altitude, autosave, settings sliders, fast travel and the problem log. Each region's models load as the player nears it and are let go after they leave. |
| `game/src/breaking.rs` | Break mode (B or the Break button): tap a tree, bush, rock, house or the ground to knock a ball out of it; what isn't held up falls and breaks where it lands; dug holes you can walk down into (3 m deep); broken things are saved and put back when you return. |
| `game/assets/shaders/haze.wesl` | The terrain shader (WESL): haze that thins with height and glows toward the sun, each region's ground mist, the big peaks' shadows, ground detail close up and surf on the shore; it leaves out dug squares, where the dug ground draws itself. |
| `game/assets/shaders/sky.wesl` | The sky (gradient, sun, moon, stars, two cloud layers) and the Cloudwall's billows. |
| `game/assets/models/`, `game/assets/textures/` | Trees, plants and rocks from the Quaternius Stylized Nature MegaKit, and the Bridge City's houses, towers and props built from the Medieval Village MegaKit (both CC0); see `CREDITS.md`. |
| `game/web/index.html` | The game's web page: **Map** (fast travel to a place or any tapped spot; also the M key), **Settings** (sliders for land view distance, land detail, trees and rocks, grass and plants, shadows), **Save file**, **Open save**, quality (**Auto** / **Lite**), **Prototype** (the old JS version) and **Problems** (appears when something goes wrong: copy the log or send it as a GitHub issue). It picks WebGL 2 or WebGPU (WebGPU on phones; Safari's WebGPU gets a shader fix), drops to lite quality by itself if a phone runs out of memory, and can be added to the Home Screen as an app. |
| `tools/prepare_megakit.py`, `tools/prepare_village.py` | Turn the two kits into the game's models and textures. |
| `tools/voxel-engine/`, `tools/voxel-golden.mjs` | The voxel engine's original TypeScript and the script that checks the Rust port against it. |
| `.github/workflows/web.yml` | Builds the game for the web (WebAssembly, WebGL and WebGPU) on every push. Checks WebGPU in headless Chrome at phone size (`tools/webgpu-check.mjs`), then runs the long smoke test (`tools/smoke-test.mjs`: a phone view and its map, views around the island and the sky, the canyon and the Bridge City, rivers, cliffs, beaches and lava, fast travel, settings, landmarks and region loading, breaking a tree and digging a hole). Logs and screenshots go to the `ci-logs` branch. |
| `.github/workflows/pages.yml` | Publishes `main` as the live game and each open pull request's newest build as its preview. |
| `.github/workflows/desktop.yml` | Windows and Linux builds of the game (the Mac build runs for `main` only). |
| `web-prototype/` | The first JavaScript prototype, at the old small scale (served at `/prototype/`). |

## In review (test builds, not live yet)

Three draft pull requests, each built on the one before:

| PR | Test build | What it adds |
|---|---|---|
| #17 Tiled loading | `/pr/17/` | `src/tiles.rs`: the world in 256 m tiles; what to load is worked out again only on crossing a tile, turning or climbing; land behind the player or hidden behind hills (a horizon) is drawn coarser; what is in view loads first and the loading screen lifts once it is built; far land as simpler shapes. `examples/loadbench.rs` measures it. |
| #18 Voxel water | `/pr/18/` | `src/voxel/water.rs` (the engine's farm-demo water, ported exactly; `tools/water-golden.mjs`), `src/fluid.rs` (a zone of 0.5 m cells round the player: edges held at the water's level, rivers, slow lava that hardens to rock in water, a wave field) and `game/src/water.rs` (draws what moved as voxels, the waves' surface, the farm demo's water look in `haze.wesl`). |
| #19 Gathering, tools and toppling | `/pr/19/` (has all three) | Pieces picked up by walking over them (wood, stone, soil, in litres, saved as `inv`); hands, axe, pick and shovel (the Tool button or T); grass and small plants go where you dig; trees whose foot is dug out topple. |

## World numbers

- **Island:** land area of Australia, about 7.7 million km². One design-map pixel is 4,508 m, so the island is about 3,130 km across.
- **Rim Sea:** three island widths of water from the shore. The Cloudwall is 10,940 km from the centre, with an invisible barrier 40 km before it.
- **Peaks:** 25 times their real heights. Mount Everest is 221,225 m and Mount St. Helens 63,725 m (both checked by tests).
- **The giants' range:** six peaks of 154–199 km around Everest and four of 41–54 km around St. Helens, joined by ridges (checked by tests).
- **Land drawn:** 3,600 km by default (across the whole island); the slider goes from 300 to 11,000 km.
- **Borders:** rivers between Southeast/South, South/Southwest and Southwest/Northwest (water 80–800 m wide); ranges between North/Northeast and Northwest/North.
- **The Great Canyon:** about 45 km deep and up to 60 km across, between the Northeast and Southeast. It ends at least 8 km short of the shore, behind a natural wall.
- **The bridge:** deck 140 m wide and 18 km long at the canyon's midway point, level with the higher rim (about 720 m above sea level); the arch springs from the walls 8 km below. About 8,500 buildings.
- **Snowy core:** Everest's mountain mass is drawn in to 0.87 of its first size (about a fifth less area).
- **Regions' ground:** Northwest wetland about 25 m, Southwest plains about 110 m, Southeast hills 200–400 m, South hills 0.5–1.9 km, Northeast plateau 0.7–2 km, North mountains 1–5 km. The sea floor drops to 4,000 m.
- **Axes:** +x is east, +z is south (north is −z), and y is up.
- **Clock:** a game day is one real hour: 40 minutes of daylight and 20 of night.
- **Player speeds:** walk 5.5 m/s, run 13, swim 3.5 (7 when swimming fast). Start point: Southwest grasslands, facing the peaks.
- **Fly-through mode (testing):** F or the Fly button. Speeds are 30 m/s, 300 m/s, 3 km/s and 30 km/s.
- **Breaking:** a blow knocks out a ball of 0.35 m radius from a thing, or 0.45 m from the ground; dug ground goes 3 m deep.

## Saving

The game saves itself in the browser as you play. **Save file** gives you that save as a file; on phones it opens the share menu, so you can choose Google Drive. **Open save** loads a save file back in. No connector is used.

```json
{"game":"WorldShard","v":2,"fly":false,"y":0,"x":-905737,"z":522928,"yaw":1.05,"pitch":-0.05,"hours":9,"day":1,"visited":["Southwest"],"playSec":0,"savedAt":0,"edits":[]}
```

`edits` lists every blow that broke or dug something, eight numbers each: kind (0 a thing, 1 the ground), its cell or patch (two numbers), which thing in the cell, where the blow landed (three numbers, to the millimetre) and its size. The test builds add kinds 2 (lava hardened to rock) and 3 (a tree that toppled), and `"inv":[wood,stone,soil]` (litres gathered).

## Web download

The game code is about 25 MB (8 MB compressed) for WebGL and 23 MB (7.4 MB compressed) for WebGPU, also kept in pieces under 15 MB for hosts with file-size limits, plus about 13 MB of models and textures.
