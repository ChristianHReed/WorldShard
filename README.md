# WorldShard

An open-world fantasy game set on a broken chunk of Earth floating in space.
Thor's hammer broke the Earth apart; this shard is one of the pieces. It sits in
a half-sphere bowl of water (the **Rim Sea**) ringed by the **Cloudwall**, where
all of the island's weather is born. Mount Everest and Mount St. Helens stand in
the middle, and six regions with their own native peoples, nature and geography
spread out from their base. Content and items are player-driven.

**Play:** https://christianhreed.github.io/WorldShard/ (the live game, built
from `main`). Each open pull request has a test build at
`https://christianhreed.github.io/WorldShard/pr/<number>/`, with its own save.

![Top-down view of the generated island](docs/images/world_preview.png)

## Scale

The world was scaled down by half on 2026-12-08 (#21) and by half again on
2026-12-13, to a quarter of its first size: every distance and height is a
quarter, while trees, plants, houses, the farm, the player and the bridge deck's
width keep their real size.

- **Island:** about 475,000 km², so about 780 km across.
- **Rim Sea:** three island widths of water from the shore to the Cloudwall.
- **Peaks:** 6.25 times their real heights, so they tower over the island and can be seen from anywhere on it: Mount Everest 55,306 m (a steep spire on a body about 275 km across), Mount St. Helens 15,931 m (crater open to the north).
- **The giants' range:** six peaks of 38–50 km around Everest and four of 10–13.5 km around St. Helens, joined by ridges, with lesser mountains below.
- **Shadows:** sun shadows near the player (trees, rocks, hills), the giants' shadows across the land, and soft shading in hollows.
- **Sky:** drifting clouds (puffy low clouds and high streaks), the sun's glow, the moon and stars at night. The Cloudwall towers about 175 km high at the edge of the Rim Sea, so it shows above the horizon.
- **Biomes:** each region has its own ground colours, plants, rocks and air: mist in the South forest and Northwest swamp (thickest in the morning), dust over the Northeast desert, clear air in the North and Southwest.
- **Islands:** five islands out in the Rim Sea, each its own kind: Frostholm, Ember Isle, Hammerfall, Sunreef and Mistwood (their ground from Terrain Diffusion).
- **Map and fast travel:** the Map button (or M) shows the island; travel to a named place or tap any spot.
- **Settings:** sliders for land view distance, land detail, trees and rocks, grass and plants, and shadows.
- **Regions' landforms:** North high knife-edged rock mountains and canyons; Northeast a high plateau of stepped mesas, tall dunes and volcanic cones; Southeast soft rolling hills; South steep tall wooded hills and ravines; Southwest flat plains with lone rock domes; Northwest flat low wetland. The region borders rise as ridgelines.
- **Clock:** a game day is one real hour (40 minutes of daylight, 20 of night); crossing a region on foot takes 3–5 game days.
- **Breaking and digging:** B or the **Break** button, then tap a tree, bush, rock, house or the ground. Things look smooth until broken, then break into voxel pieces (the designer's voxel engine, ported to Rust); what isn't held up falls. Dug holes go 3 m deep, and everything broken is saved.
- **Problem log:** if something goes wrong, a **Problems** button appears; copy the log or send it as a GitHub issue.
- **Fly-through mode (testing):** press F or tap **Fly**. E/Q or **Up**/**Down** change height. R or the speed button cycles 30 m/s, 300 m/s, 3 km/s and 30 km/s.

## The six regions

| Region | Nature |
|---|---|
| North | Rock mines |
| Northeast | Lava flows and desert |
| Southeast | Mid forest with fields, and the inlet sea |
| South | Dark forest |
| Southwest | Grasslands |
| Northwest | Lakes and swampy forest |

Full world design: [docs/map-and-world.md](docs/map-and-world.md). Game concept: [docs/game-concept.md](docs/game-concept.md). Roadmap and decisions: [docs/roadmap.md](docs/roadmap.md). A map of the code: [docs/code-map.md](docs/code-map.md).

## Repository layout

| Path | What it is |
|---|---|
| `src/worldgen/` | **Rust** world generator, no dependencies. `island.rs` is the design-map recipe (shape, regions, colours); `terrain.rs` samples the generator's full-size world anywhere in metres, with ground-level detail. |
| `src/world.rs` | The world the game uses: the generator's world at a quarter size (`S`: looked up at four times the distance, heights a quarter), with scaled copies of the bridge, city and landmarks. |
| `src/lod.rs` | Level of detail: a quadtree of terrain chunks, 256 m near the camera and coarser further out. |
| `src/meshgen.rs` | Mesh data any renderer can upload: terrain chunks (with skirts, water and lava), trees / bushes / rocks / mine entrances in 64 m cells, small plants and grass in 32 m cells, the Cloudwall and the sky dome. |
| `src/worldgen/features.rs`, `borders.rs`, `src/city.rs`, `src/bridge.rs`, `src/landmarks.rs` | Placed landforms and landmarks, the region borders (the Great Canyon and the rivers), and the Bridge City. |
| `src/voxel/` | The designer's voxel engine (MIT), ported from TypeScript and checked against it number for number (`tools/voxel-golden.mjs`). |
| `src/breakage.rs` | Breaking for the game: things turned into breakable shells, the ground cut into patches, aiming, flying pieces. |
| `src/sky.rs` | Day and night: sun and moon direction, light, sky and fog colours for any time of day. |
| `src/save.rs` | The save format (read and write), no dependencies. |
| `game/` | **The game** in [Bevy](https://bevyengine.org) 0.20: draws the world, walking / running / swimming / jumping, mouse and touch controls, day/night, region banners, compass, map and fast travel, settings, breaking and digging (`game/src/breaking.rs`), autosave and the problem log. `game/web/index.html` is its web page; it picks WebGL 2 or WebGPU. |
| `.github/workflows/web.yml` | Builds the game for the web (WebAssembly) on every push, checks WebGPU and runs the long smoke test in headless Chrome; `pages.yml` publishes `main` and each pull request's test build; `desktop.yml` builds Windows and Linux (and Mac for `main`). |
| `src/bin/mapgen.rs` | Checks the world (peak heights, chunk counts) and writes a shaded preview (`world_preview.ppm`, 2 km per pixel) and a 16-bit heightmap (`world_height16.pgm`, value − 10,000 = metres). |
| `tools/island-map.html` | The illustrated top-down design map (canvas shaded relief) built from the same generator. |
| `docs/` | World design, game concept, roadmap, a map of the code, free asset sources, notes on the first prototype (the same as the claude.ai project's docs). |

## Running

Play in the browser: **https://christianhreed.github.io/WorldShard/**.

```sh
# The game on desktop
cd game && cargo run --release

# The game for the web (needs the wasm32 target and wasm-bindgen-cli)
cd game && cargo build --release --target wasm32-unknown-unknown
wasm-bindgen --target web --no-typescript --out-dir dist --out-name worldshard \
  target/wasm32-unknown-unknown/release/worldshard-game.wasm
cp web/index.html dist/   # then serve dist/ with any static web server
# (the web build in .github/workflows/web.yml also makes the WebGPU copy and
# copies the assets: follow it for a complete site)

# The world library's tests (no dependencies, about a minute)
cargo test --release

# World generator preview + mesh sizes (about 0.4 s)
cargo run --release --bin mapgen
```

## Saving

Saves are small JSON files the player keeps wherever they like — for example
Google Drive, without any connector or API: the game offers the file through
the device's save / share menu, and loads it back through the file picker.
Format (v3):

```json
{"game":"WorldShard","v":4,"fly":false,"y":0,"x":-226434.5,"z":130732,"yaw":1.05,"pitch":-0.05,"hours":9,"day":1,"visited":["Southwest"],"playSec":0,"savedAt":0,"inv":[0,0,0],"edits":[]}
```

`edits` lists every blow that broke or dug something, so the world can be put
back as it was; `inv` is what was gathered (wood, stone and soil, in litres).
Older saves (v1 from the small first world, v2 from the full-size island, v3
from the half-size one) open at the same spot on the quarter-size island,
without their breakage.

The game saves itself in the browser as you play (a few seconds after you
move, and when you reach a new region). **Save file** on the game page hands
that save to you as a file (on phones through the share menu, so you can pick
Google Drive); **Open save** loads one back.

## Status and next steps

The plan, phase by phase, and every design decision so far: [docs/roadmap.md](docs/roadmap.md).

- [x] World design, regions and map
- [x] Web prototype you can walk around (removed 2026-12-08, #22: the Rust game replaced it)
- [x] World generator ported to Rust (verified identical to the JS version)
- [x] Rust game in Bevy, built for the web with WebAssembly by GitHub Actions
- [x] Full-size world (Australia-sized island), streamed terrain, fly-through mode; scaled down by half on 2026-12-08 (#21)
- [x] Trees, plants, buildings and a medieval farm made with the voxel engine's builders, following its asset rules (replacing the Quaternius models; see [CREDITS.md](CREDITS.md))
- [x] Region borders, the Great Canyon and the Bridge City, landmarks, shadows, sky and clouds
- [x] Phase 0: problem log, test builds per pull request, one-hour days, Home Screen app, desktop builds, WebGPU, Bevy 0.20
- [x] Breaking and digging with the voxel engine (smooth until broken), saved
- [x] Tiled loading (#17), voxel water with waves, rivers and lava (#18), gathering, tools and toppling (#19), the half-size world (#21): live 2026-12-08
- [ ] Phase 1: your character and survival
- [ ] Breath of the Wild look: soft two-tone lighting, wind, painted textures
- [ ] Native inhabitants, items and player-built content
