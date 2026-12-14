# WorldShard: Rust code

The code lives in the GitHub repo **ChristianHReed/WorldShard** (https://github.com/ChristianHReed/WorldShard). The repo is the up-to-date copy; this page is a map of it. Updated 2026-12-13.

- **Live game** (built from `main`): https://christianhreed.github.io/WorldShard/
- **Test builds:** each open pull request gets its own copy at `https://christianhreed.github.io/WorldShard/pr/<number>/`, with its own save.

## What is where (live, on `main`)

| Path | What it is |
|---|---|
| `src/worldgen/island.rs` | The design-map recipe: island shape, regions, colours. Seed 20261117. |
| `src/worldgen/terrain.rs` | The generator's full-size world, sampled anywhere in metres: the two giant peaks and their range, each region's landforms, the border ranges, rivers and canyon, lava from St. Helens, lakes, fields, cliffs, sea stacks and beaches, and ground-level detail the map is too coarse to show. Also works out where the giants' shadows fall. |
| `src/worldgen/features.rs` | Landforms and landmarks placed by design: the tablelands, the oases and sinkhole oases, the Needles, the Terrace Lakes and their waterfalls, the Southwest's rock domes, scarp, Plateau Fall (spring pool, fall and plunge pool), dry creek, Flower Basin and standing stones, the Windcut Arch, and the ruined outpost's levelled ground. |
| `src/worldgen/isles.rs` | The five islands out in the Rim Sea: their outlines (with winding inlets), ground from Terrain Diffusion's relief (`data/islands/`), Ember Isle's cone and crater, the two lagoons with their gaps to the sea, Frostholm's sea stacks, and the slope down to the sea floor. `ISLE_SPOTS` says where they are for the parts that only need to know where open sea is (`world::land_near`). |
| `src/worldgen/borders.rs` | The region borders: the Great Canyon (stepped walls, the slot at its middle, the natural wall at its seaward end), the three rivers (meanders, falling water levels, valleys) and where the bridge crosses. |
| `src/city.rs` | The Bridge City's layout: houses in rows along the avenue, cross streets, squares, watchtowers and gate towers. |
| `src/landmarks.rs` | Meshes for the ruined outpost, the Windcut Arch's crown, the ring of standing stones, and the waterfalls (the Terrace Lakes' and Plateau Fall). |
| `src/models/` | Every model, made in code with the voxel engine's builders (a port of its `farm-scene.ts` and `structures.ts`), following the asset rules. `mod.rs`: the triangle builder (boxes, beams, ellipsoids, tubes, prisms, cones), the palette and the part format. `nature.rs`: spruce, oak, birch (the rules'), old and dead trees, bushes, boulders, ferns, docks, lilies, flowers, grass tufts, clover, mushrooms, pebbles. `build.rs`: medieval houses (stone or timber-framed ground floor, jettied timber storeys, shingle, clay-tile, slate or thatch roofs), towers, the wagon, crate, barn, well, haystack, cart, fence, wheat, meadow, melons, garden. `farm.rs`: the Southeast farm's place, layout and levelled ground. |
| `src/bridge.rs` | The bridge's meshes: deck, parapets, the great arch, piers and smaller arches, and the city's distant look. |
| `src/lod.rs` | Level of detail: terrain chunks 200 m across near the camera (the voxel ground's tiles), coarser further out, finer around the giant peaks. |
| `src/voxground.rs` | The voxel ground: the world in 200 m tiles; round the player, columns of cubes on the ground the terrain draws (10 cm near, 25 cm, 1 m, 2.5 m further off; steep chunks take bigger cubes), tops merged and lit by the slope, skirts at the seams. `Dug`: chunks dug into 10 cm cubes (bits), drawn from their cubes; digging only takes cubes away. The sea, lakes and rivers lie level over it as 10 cm water (tops at rest, sides where the water stands above its neighbour). Sculpted heights and painted ground come from `Dug::edits`. |
| `src/sculpt.rs` | The terrain editor's brushes on the voxel ground: raise, lower, smooth, flatten and paint (nine ground types), water (fill to a level, drain, stream: a bed cut once with flowing water in it), on a 10 cm grid per 4 m chunk, kept to the tiles picked; things placed (model, place, turn, size) and circles the generator's things were taken away from, with `edit_placements` setting a cell's things on the sculpted ground, taking away those cleared (size 0, keeping their place in the list) and adding those placed; undo snapshots; tile files ("WSTE" v3: each edited chunk's heights to the centimetre, ground types if painted, water if edited, then things placed and circles cleared; v1 and v2 still read) and their names ("BD56-37/07-12"); base64 for drafts. |
| `src/voxbuild.rs` | Voxel builds: any model turned into cubes (10, 20, 40 or 80 cm), filled inside, and drawn with merged faces only where they meet air. Trees, bushes, rocks, buildings and the farm's things are drawn as builds. |
| `src/workbench.rs` | The workbench's plot (32 × 32 m, 40 m tall, 10 cm cubes in 16³ chunks): add, remove and paint a cube or ball (mirrored if asked), a box, filling one colour's joined cubes, rays onto cubes and the floor, a model as cubes to start from; builds as "WSVB" files (colours and runs), assets as "WSAS" (name, the model it takes the place of, what it is made of, sways, the build); `halve` for coarser copies. |
| `src/meshgen.rs` | Mesh data: terrain chunks (with water and lava), where trees, plants and rocks go (and the farm's things), grass, the Cloudwall, the sky dome. The model table (`MODELS`, built by `model_data`), the cell each model breaks into (`cell_for`), and which models each region uses, for loading them by region. |
| `src/voxel/` | The designer's voxel engine (voxel-engine 0.1.0, MIT), ported from TypeScript: `core.rs` (box voxels), `shell.rs` (smooth until broken: shells, blows, collapse, flying chunks). Checked number for number against the JS build by `tools/voxel-golden.mjs` (`src/voxel/testdata/golden.txt`). |
| `src/breakage.rs` | The game side of breaking: props turned into shells (with their textures' colours on the cut faces), aiming rays, and the flying pieces' meshes. (The 8 m dug patches it made are no longer used: digging is the voxel ground's.) |
| `src/places.rs` | Places to fast-travel to (the start, each region, both summits, the Bridge City and the landmarks). |
| `src/maptiles.rs` | The map screen's picture: the world from straight above in 256-pixel tiles at any zoom (a quadtree from the whole world past the Cloudwall, level 0, down to about 3 m a pixel, level 13), with hill shading, forests, water by depth, lava, snow, the Cloudwall, the bridge with the city's roofs, the ruined fort and the farm. Also the grid (`grid_ref`: "BD56-37"; `grid_col` names the columns). |
| `src/sky.rs` | Day and night: sun and moon direction, light, sky and haze colours. |
| `src/save.rs` | Save format, read and write, with the list of edits (what was broken and dug). Older saves are moved to the same spot on the current island. |
| `game/src/main.rs` | The game in **Bevy 0.20**. It streams the world around the player and draws everything relative to the camera. It has walking (on the bridge deck too), running, swimming, jumping, a fly-through mode, mouse and touch controls, day/night, sun shadows, region banners, a compass, altitude, autosave, settings sliders, fast travel and the problem log. Each region's models load as the player nears it and are let go after they leave. |
| `game/src/breaking.rs` | Break mode (B or the Break button): tap a tree, bush, rock, house or the ground to knock a ball out of it; what isn't held up falls and breaks where it lands; the ground loses a ball of 10 cm cubes, which fly as soil; dug holes you can walk down into (3 m deep); broken things are saved and put back when you return. |
| `game/src/voxels.rs` | Streams the voxel ground round the player (nearest first, a few ms a frame), shows it once the whole square is built and hides the smooth land under it, builds the chunks over any change (digs, sculpting, painting, water) again in place (the finest at once, the coarser twice a second); none above 300 m; `?vox=0` turns it off. |
| `game/src/voxprops.rs` | Trees, bushes, rocks, buildings and the farm's things as voxel builds: each starts at 80 cm and gets finer cubes as the player nears it (10 cm within 10 m), a few ms a frame; `?voxprops=0` brings back the smooth models. Assets from the workbench that take a model's place (`data/assets/` on main, fetched by the page, or saved just now) are drawn instead of the model's build. |
| `game/src/editor.rs` | The terrain editor (`?editor=1`): the page's panel sends its settings in `localStorage["worldshard-editor"]`; brushes on the tiles picked (one finger on the right, the left button, or the Pencil, its pressure setting how hard), undo and redo (30 strokes), fly to the tiles, playtest (nothing done in it is kept), a draft kept on the device (gzipped in IndexedDB by the page), and **Save and replace on main** (the tiles picked go to the page, which commits them). Stage 6: Fill water (to the level where the stroke began), Drain, Stream, Place (one thing a stroke), Scatter (things sprayed, kept apart by their size, turned and sized at random) and Erase things; it tells the page the things it can place (`window.wsEditorModels`). |
| `game/src/workbench.rs` | The workbench in the game: the camera sees only the plot (render layer 1) while flying round it, 600 m above where the player was; the tools where the finger, Pencil or mouse presses while Paint is on; undo and redo; starting from a model; saving an asset (the page commits it) and drawing it in its model's place at once; opening an asset from the library. |
| `game/src/livetiles.rs` | Edited tiles from the repo: the page fetches those in the 5 × 5 tiles round the player (and the editor's picked tiles) and they are put in place; a tile already edited in the editor keeps its edits. |
| `data/tiles/` | Tiles saved by the editor's Save and replace on main: `<tx>_<tz>.wste.gz` (gzipped tile files) and `index.json` (each tile's numbers and name). The live game fetches them from raw.githubusercontent.com, so a replaced tile shows within minutes without a build; commits that only change them start no build. |
| `game/assets/shaders/haze.wesl` | The terrain shader (WESL): haze that thins with height and glows toward the sun, each region's ground mist, the big peaks' shadows, ground detail close up and surf on the shore; it leaves out dug squares, where the dug ground draws itself. |
| `game/assets/shaders/sky.wesl` | The sky (gradient, sun, moon, stars, two cloud layers) and the Cloudwall's billows. |
| `game/web/index.html` | The game's web page: **Map** (drag to move, pinch or scroll to zoom from the Cloudwall to 1.5 km across, the grid, fast travel to a place or any tapped spot; also the M key; with `?editor=1` it also draws the 200 m tiles and picks those to edit; the game draws the tiles it asks for in `window.wsMapWant`), **Settings** (sliders for land view distance, land detail, trees and rocks, grass and plants, shadows), **Save file**, **Open save**, quality (**Auto** / **Lite**) and **Problems** (appears when something goes wrong: copy the log or send it as a GitHub issue). It picks WebGL 2 or WebGPU (WebGPU on phones; Safari's WebGPU gets a shader fix), drops to lite quality by itself if a phone runs out of memory, and can be added to the Home Screen as an app. With `?editor=1` it shows the editor's panel (brushes, ground type, size, strength, Paint on or off, Undo, Redo, Playtest, Save draft, Discard, Save and replace on main, Token…) and keeps the draft and the GitHub token on the device; Save and replace on main makes one commit to `main` through GitHub's API. It fetches edited tiles for the game (`?tiles=0` leaves them out). |
| `tools/prepare_megakit.py`, `tools/prepare_village.py` | Turn the two kits into the game's models and textures. |
| `tools/islands/prepare.py`, `data/islands/` | The islands' relief: the Terrain Diffusion patches picked on the `islands-gen` branch (made by its `tools/islands/islands.py` and `.github/workflows/islands.yml`), cut round each island and stored as u16 relief. |
| `tools/voxel-engine/`, `tools/voxel-golden.mjs` | The voxel engine's original TypeScript and the script that checks the Rust port against it. |
| `.github/workflows/web.yml` | Builds the game for the web (WebAssembly, WebGL and WebGPU) on every push. Checks WebGPU in headless Chrome at phone size (`tools/webgpu-check.mjs`), then runs the long smoke test (`tools/smoke-test.mjs`: a phone view and its map, views around the island and the sky, the canyon and the Bridge City, rivers, cliffs, beaches and lava, fast travel, settings, landmarks and region loading, breaking a tree and digging a hole). Logs and screenshots go to the `ci-logs` branch. |
| `.github/workflows/pages.yml` | Publishes `main` as the live game and each open pull request's newest build as its preview. |
| `.github/workflows/desktop.yml` | Windows and Linux builds of the game (the Mac build runs for `main` only). |

## Added on 2026-12-08 (live)

Four pull requests, merged together:

| PR | What it added |
|---|---|
| #17 Tiled loading | `src/tiles.rs`: the world in 256 m tiles; what to load is worked out again only on crossing a tile, turning or climbing; land behind the player or hidden behind hills (a horizon) is drawn coarser; what is in view loads first and the loading screen lifts once it is built; far land as simpler shapes. `examples/loadbench.rs` measures it. |
| #18 Voxel water | `src/voxel/water.rs` (the engine's farm-demo water, ported exactly; `tools/water-golden.mjs`), `src/fluid.rs` (a zone of 0.5 m cells round the player: edges, and sea, lake and river ground that has been dug, held at the water's level; rivers; slow lava that hardens to rock in water; a wave field) and `game/src/water.rs` (draws what moved as voxels, the waves' surface, the farm demo's water look in `haze.wesl`). |
| #19 Gathering, tools and toppling | Pieces picked up by walking over them (wood, stone, soil, in litres, saved as `inv`); hands, axe, pick and shovel (the Tool button or T); grass and small plants go where you dig; trees whose foot is dug out topple. Water and flying pieces keep their pace when frames are slow. |
| #21 Half-size world | `src/world.rs`: the world the game uses is the generator's at half size (looked up at twice the distance, heights halved; scaled copies of the bridge, city and landmarks), and everything uses it. Thresholds tied to heights and distances scale with it. Saves become v3; older saves open at the same spot without their breakage. |

## Added on 2026-12-13 (live)

| PR | What it added |
|---|---|
| #24 Map and grid | The pinch-zoom map drawn from straight above, with the lettered grid. |
| #26, #27 Southwest and Northeast landforms | Rock domes, the scarp, Dry Creek, sinkhole oases and the Windcut Arch (another session). |
| #28 Southwest | The Flower Basin, the Standing Stones and Plateau Fall's water; the scarp's bench kept above the sea; the arch's crown drawn. |
| #29 The start | Plateau Fall moved off the start; the start moved back onto the bench below the scarp. |
| #25 Voxel assets and the farm | Every model rebuilt with the voxel engine's builders (`src/models/`), and the Southeast farm. |
| #30 Quarter size | `S` = 0.25: the world at a quarter of its first size; the grid out to the Cloudwall (50 km squares, columns A–DF); saves v4. |
| #31 Islands | Five islands in the Rim Sea (`src/worldgen/isles.rs`), their ground from Terrain Diffusion. |
| Taller islands | Frostholm, Hammerfall and Mistwood about two and a half times taller; Frostholm mostly bare rock and snow; Hammerfall's ring cliffs outside and in. |
| #33 Voxel ground (stage 1 of the terrain editor plan) | The ground round the player as voxels in 200 m tiles (`src/voxground.rs`, `game/src/voxels.rs`); the terrain's finest chunks are the same tiles (root 26,214,400 m, 25 cells); digging takes 10 cm cubes out (edits of kind 4); lite quality gets coarse voxel ground. |
| #34 Voxel water (stage 2) | The sea, lakes and rivers drawn as level 10 cm water over the voxel ground; the smooth water leaves the voxel square out. |
| #35 Voxel builds (stage 3) | Trees, bushes, rocks, buildings and the farm's things turned into voxel builds (`src/voxbuild.rs`), 80 cm far off and down to 10 cm near (`game/src/voxprops.rs`). |
| #36 Terrain editor (stage 4) | `?editor=1`: pick 200 m tiles on the map, sculpt (raise, lower, smooth, flatten) and paint ground types with touch, Pencil or mouse, undo and redo, playtest, a draft on the device. First pass: props don't follow sculpted ground yet; things broken in a playtest stay broken until the page reloads. |
| #37 Save and replace on main (stage 5) | The editor's tiles go straight into the live world: a GitHub token pasted once per device, one commit to `main` per save (`data/tiles/`), and the live game fetching replaced tiles round the player. Drafts move to IndexedDB, gzipped; tile files to "WSTE" v2 (about half the size). |
| #38 Place, scatter and water brushes (stage 6) | Fill water, Drain and Stream brushes (the voxel water and swimming follow them); Place, Scatter and Erase things (placed things drawn as voxel builds, the generator's taken away); trees, rocks and plants now stand on sculpted ground. Tile files "WSTE" v3. |
| #39 Workbench and library (stage 7) | `?editor=1` → Workbench: an empty plot to build in 10 cm cubes (add, remove, paint, pick, box, fill; cube or ball; mirror), starting from any model; Save as asset commits it to `data/assets/` on main, and an asset that takes a model's place is drawn instead of it in the live game; Library opens saved assets. |

## World numbers

The whole world was scaled down by half on 2026-12-08 (#21) and by half again on 2026-12-13, to a quarter of its first size (`S` = 0.25 in `src/world.rs`). Trees, plants, houses, the farm, the ruined fort, the standing stones, the player and the bridge deck's width keep their real size.

- **Island:** about 475,000 km². One design-map pixel is 1,127 m, so the island is about 780 km across.
- **Rim Sea:** three island widths of water from the shore. The Cloudwall is 2,735 km from the centre, with an invisible barrier 10 km before it.
- **Peaks:** 6.25 times their real heights. Mount Everest is 55,306 m and Mount St. Helens 15,931 m (both checked by tests).
- **The giants' range:** six peaks of 38–50 km around Everest and four of 10–13.5 km around St. Helens, joined by ridges.
- **Land drawn:** 900 km by default (across the whole island; 650 km on the lite setting); the slider goes from 150 to 5,500 km.
- **Borders:** rivers between Southeast/South, South/Southwest and Southwest/Northwest (water 20–200 m wide); ranges between North/Northeast and Northwest/North.
- **The Great Canyon:** about 11 km deep and up to 15 km across, between the Northeast and Southeast. It ends at least 2 km short of the shore, behind a natural wall.
- **The bridge:** deck 140 m wide and 4.5 km long at the canyon's midway point, level with the higher rim (about 180 m above sea level); the arch springs from the walls 2 km below. About 1,600 buildings.
- **Snowy core:** Everest's mountain mass is drawn in to 0.87 of its first size (about a fifth less area).
- **Regions' ground:** Northwest wetland about 6 m, Southwest plains about 28 m, Southeast hills 50–100 m, South hills 125–475 m, Northeast plateau 175–500 m, North mountains 0.25–1.25 km. The sea floor drops to 1,000 m.
- **Landmarks:** waterfalls about 12 m (Plateau Fall 27 m), the tallest Needle 95 m; the ruined fort keeps its real size on 120 m of levelled ground.
- **Axes:** +x is east, +z is south (north is −z), and y is up.
- **Clock:** a game day is one real hour: 40 minutes of daylight and 20 of night.
- **Player speeds:** walk 5.5 m/s, run 13, swim 3.5 (7 when swimming fast). Start point: Southwest grasslands, on the bench below the scarp, facing the peaks, with Plateau Fall ahead to the right (`spawn_point`).
- **Fly-through mode (testing):** F or the Fly button. Speeds are 30 m/s, 300 m/s, 3 km/s and 30 km/s, up to 1,500 km high.
- **Map grid (first pass):** 50 km squares out to the Cloudwall, 110 × 110: columns A–Z, AA–AZ, BA… to DF west to east, rows 1–110 north to south, 2,750 km either side of the centre, each split into 5 km squares: "BD56-37" (the island's centre is BD56's north-west corner). The compass shows yours.
- **Breaking:** a blow knocks out a ball of 0.35 m radius from a thing, or 0.45 m from the ground; dug ground goes 3 m deep.

## Saving

The game saves itself in the browser as you play. **Save file** gives you that save as a file; on phones it opens the share menu, so you can choose Google Drive. **Open save** loads a save file back in. No connector is used.

```json
{"game":"WorldShard","v":4,"fly":false,"y":0,"x":-226613,"z":130922,"yaw":1.05,"pitch":-0.05,"hours":9,"day":1,"visited":["Southwest"],"playSec":0,"savedAt":0,"inv":[0,0,0],"edits":[]}
```

`edits` lists every blow that broke or dug something, eight numbers each: kind (0 a thing, 1 the ground as an 8 m patch (older saves), 2 lava hardened to rock, 3 a tree that toppled, 4 a dig of the voxel ground: a ball in world metres), its cell or patch (two numbers), which thing in the cell, where the blow landed (three numbers, to the millimetre) and its size. `inv` is what was gathered (wood, stone and soil, in litres). Version 4 is the quarter-size world (#30, 2026-12-13): v3 saves (half-size), v2 saves (full-size) and v1 saves (the first small world) open at the same spot on the quarter-size island, without their breakage.

## Web download

The game code is about 25 MB (8 MB compressed) for WebGL and 23 MB (7.4 MB compressed) for WebGPU, also kept in pieces under 15 MB for hosts with file-size limits (measured 2026-12-08). Since #25 the models are made in code rather than downloaded, and the islands' relief adds about 1.4 MB (1 MB compressed).
