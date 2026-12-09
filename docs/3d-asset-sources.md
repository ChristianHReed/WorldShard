# WorldShard — Free 3D Assets & Tools (v0.6)

Research dates: Nov 17, 2026 (wildlife and sound Nov 21). Always re-check the license on the download page before shipping.

**License key**
- **CC0** = public domain. Use commercially, modify, no credit needed.
- **MIT** = open-source code. Keep the license file with the code.
- **CC-BY / CC-BY-SA** = must credit the author (SA = your changes must use the same license). Avoid "NC" (non-commercial) if the game will be sold.

---

## In the game now (v0.6)
| What | Where from | License |
|---|---|---|
| Trees, bushes, rocks, flowers, ferns, grass, clover, mushrooms, pebbles; the Bridge City's houses, towers, wagons and crates; the Southeast farm | Made in code with the designer's voxel engine builders, following its asset rules (`src/models/`; replaced the Quaternius MegaKits, PR #25) | the designer's own |
| Breaking, digging and the flying pieces | The designer's voxel engine (voxel-engine 0.1.0), ported to Rust | MIT |
| Water, waves and lava that flow (live, PR #18) | The same engine's farm-demo water, ported to Rust, with waves added | MIT |

Everything else (sky, clouds, the Cloudwall, haze, ground detail, surf, the water's look) is made in the game's own shaders, with no assets. `CREDITS.md` in the repo lists every asset and its source.

---

## Target look: Breath of the Wild (added v0.2)

BotW is *stylized realism*: realistic shapes and scale, painted textures, soft light, strong blue distance haze, bright grass that moves. That points to the **stylized / painterly** family below, not photo-scanned assets.

### Shortlist (all CC0)
| Pack | What's in it | Why it fits | Link |
|---|---|---|---|
| **Quaternius Stylized Nature MegaKit** (was in the game until PR #25) | 116 textured models: 40 trees, 35 plants and flowers, 27 rocks, grass, bushes. glTF, FBX, OBJ. Free "Standard" download (99 MB); paid tiers add more | Soft, painterly, "Ghibli-inspired"; the closest free match to BotW's trees and meadows | quaternius.itch.io/stylized-nature-megakit (also on OpenGameArt) |
| **Quaternius Medieval Village MegaKit** (was the Bridge City until PR #25) | Modular walls, floors, roofs, doors, windows, towers and props, textured. glTF, FBX, OBJ | Same maker and painted style as the nature kit; the houses, towers, wagons and crates of the city on the bridge are built from its pieces | quaternius.itch.io/medieval-village-megakit (also on OpenGameArt) |
| **KayKit Forest Nature Pack** | Free tier: 100+ trees, rocks, bushes, grass. glTF | Second source for forest variety (South dark forest, Northwest swamp woods) | kaylousberg.itch.io/kaykit-forest |
| **Cethiel tileable grass textures (sets 1 & 2)** | Hand-painted tileable grass, 512 px | Painted ground close to the camera | opengameart.org/content/tileable-grass-textures-set-1 |
| **rubberduck 2K hand-painted textures** | Ground, rock, stone; includes normal, height and roughness maps | Rock faces and cliffs (North, Everest) | opengameart.org (uploader: rubberduck) |
| **Voxel Core Lab watercolor terrain textures** | 16 seamless 1024 px PNGs: grass, stone, dirt, water | Softer, watercolor ground option | voxelcorelab.itch.io/watercolor-terrain-textures |

### Shading
- **Done in the Rust game:**
  - Blue distance haze that thins with height, a sky gradient, a little extra colour saturation, smooth top-lit tree canopies, and grass tufts near the player.
  - Trees, rocks and plants in place of the placeholders (the MegaKit's first, now the voxel-engine models).
- **Shadows (live since the terrain update):**
  - Soft sun shadows near the player.
  - The big peaks' shadows across the land.
  - Darker hollows and valleys.
- **Sky and air (made in the game's own shaders, no assets):**
  - Drifting low clouds and high streaks, cloud cover changing by day and region.
  - The moon and stars at night.
  - A sunlit, billowing Cloudwall.
  - Haze glowing warmer toward the sun.
  - Each region's ground mist or dust.
- **Ground and shore (made in the terrain shader, no assets; added v0.5):**
  - Close up: clumps in the grass, ripples in the sand, cracks in the rock.
  - Surf washing up the beaches and breaking at the foot of the cliffs.
  - The canyon's banded rock, darker the deeper it goes.
- **Broken things (live, added v0.6):** cut faces take the colour of the model's texture where it was cut.
- **Water (live, added v0.6):** the voxel engine's farm-demo look, in the terrain shader: ripples, sky reflections, see-through turquoise over its bed (deep water opaque), sun glints, white streaks where it runs. No assets.
- **Next steps:**
  - BotW-style lighting: soft two-tone light with a rim highlight (a custom shader).
  - Grass and trees that sway in the wind.
  - A light bloom on bright sky and lava.

---

## To make the world feel alive (added v0.4, researched Nov 21, 2026)

Found for the designer to pick from; **none of these are in the game yet**. CC0 packs can go in with no credit needed. Others are marked with their license; check each download page before shipping.

### Wildlife (animated)
| Pack | What's in it | License | Where |
|---|---|---|---|
| **Quaternius Animated Animales Low Poly** | Wolf, dog, cat, piranha, eagle, animated | CC0 | opengameart.org/content/animated-animales-low-poly |
| **Quaternius 5 Low Poly Animals** and **Animal Pack Vol. 2** | Small sets of animated animals | CC0 | opengameart.org/content/5-low-poly-animals (Vol. 2 linked from the same uploader) |
| **Quaternius LowPoly Animated Animals (farm)** | Cow, pig, horse, llama, sheep and more, with idle, walk, run, jump and death | CC0 | quaternius.itch.io/lowpoly-animated-animals |
| **ithappy Animals FREE** | 7 animated animals incl. deer and horse; FBX, glTF | Free licence (not CC0) | Unity Asset Store / CGTrader "Animals FREE" |

Style note: Quaternius' animals are flat-shaded and simple, close to the MegaKit look. Wild deer, foxes, boars and bears in a matching free style are scarce; paid packs exist (for example a 10-animal wildlife pack on CGTrader).

### Small life: birds, butterflies, fish
| Pack | What's in it | License | Where |
|---|---|---|---|
| **Butterfly (animated)** by CDmir / TinyWorlds | Rigged, animated low-poly butterfly | CC0 | opengameart.org/content/butterfly-animated |
| **LowPoly Animated Fish** | Animated fish pack | CC0 | opengameart.org/content/animated-fish |
| **acornbringer Simplistic Low Poly Nature** | Flying bird, bird on the ground, butterfly, fish, squirrel, turtle; cupped lily pad | Name your own price (check licence) | acornbringer.itch.io/assets-simplistic-low-poly-nature |

### Biome plants still missing
| Region | Need | Candidates |
|---|---|---|
| **Northwest swamp** | Reeds, cattails, lily pads, swamp trees | geekygnome **Plants – low poly** (CC0; used by others for marsh reeds) — opengameart.org/content/plants-low-poly · matthornb **Marshes & Meadows** (cattails, lily pads and flowers, ferns, a bald cypress; itch.io, check licence) · **Free Mid Poly Stylized Swamp** (swamp tree, branch, bushes; CC-BY 4.0) |
| **Northeast desert** | Cacti, desert shrubs, dry grass | Free options are thin. **Desert: Cactus and Tree 3D Low Poly Pack** (free-game-assets.itch.io, check licence) and jellysquish **Oasis Pack** (name your price) are the free leads; the rest are paid. |

### Effects
- **Kenney Particle Pack** (80 sprites: fire, smoke, magic, sparks) and **Kenney Smoke Particles** (70 sprites). CC0 — kenney.nl/assets/particle-pack, kenney.nl/assets/smoke-particles. Uses: lava smoke and embers (Northeast), dust (desert), mist wisps (South, Northwest), fireflies at night.

### Ambient sound
| Pack | What's in it | License | Where |
|---|---|---|---|
| **Spring Spring – Birds and Wind** | Ambient loops with birds and wind | CC0 | opengameart.org (search "Birds and Wind - Ambient") |
| **JC Sounds – Nature Ambient Pack Vol. 1** | 26 loops of 1 min+: forest day and night, enchanted forest and more | CC-BY 4.0 (credit needed) | jcsounds.itch.io/natureambientsfxvol1 |
| **Thowsen Media natural ambience** | 41 loops: rain, birdsong, thunder, wind, rivers, ocean, crickets | Free for games; no redistribution | thowsenmedia.itch.io/video-game-natural-ambience-sounds |
| **IndieSFX Loops: Nature** | 26 nature and weather loops | Free (own licence) | indiesfx.itch.io/indiesfx-k002a |

Region ideas once chosen: wind and scree in the North, crackling lava and dry wind in the Northeast, birdsong over Southeast fields, a hushed dark forest in the South, insects and grass in the Southwest, frogs and water in the Northwest, low rumbling from the Cloudwall.

---

## Decisions to make first
1. **Engine.** Decided: Rust + Bevy, built for the web. Most open-source tools in the older sections below are **Godot 4** plugins. Their art assets (glTF/FBX) still work in Bevy; the plugins themselves don't.
2. **Art style.** Don't mix the two families below or the world will look patchy.
   - **Stylized / painterly** (BotW target; also closest to the cliff and Anton Fadeev references): Quaternius, KayKit, Kenney.
   - **Photoreal / scanned** (closest to the satellite-style map reference): Poly Haven, ambientCG.

---

## Terrain — island shape, regions, the two peaks
The Rust game makes its own terrain from the design-map recipe; the tools below were the Godot-era options.

| Tool | What it does | License | Link |
|---|---|---|---|
| Terrain3D (Godot 4) | High-performance editable terrain; sculpting, texture painting, foliage instancing; imports heightmaps | MIT | github.com/TokisanGames/Terrain3D |
| HTerrain (Godot) | Heightmap terrain with a built-in generator | MIT | github.com/Zylann/godot_heightmap_plugin |
| Tangram Heightmapper | Grayscale heightmap of any real place — use for real **Mount Everest** and **Mount St. Helens** | Open source (code) | tangrams.github.io/heightmapper |
| 16-bit PNG Heightmap Generator | Same idea, 16-bit output (smoother than Tangram's 8-bit) | Free web tool | manticorp.github.io/unrealheightmap |

## Ground textures (all CC0)
- **ambientCG** — ambientcg.com — 2,000+ PBR materials (rock, sand, mud, moss, soil, lava).
- **Poly Haven** — polyhaven.com — scanned textures, HDRIs and models.
- **ShareTextures** — sharetextures.com — includes CC0 lava/magma materials with emissive maps.

## Assets by region
| Region (design) | Assets | License |
|---|---|---|
| **North — rock mines** | Mine Object Collection (tracks, carts, picks; Godot-ready) — loafbrr.itch.io/mine-object-collection · Free Mine Assets Pack (rubberduck) — opengameart.org/content/free-mine-assets-pack · rocks from Stylized Nature MegaKit or Poly Haven | CC0 |
| **Northeast — lava flows & desert** | Quaternius Low Poly Desert assets — opengameart.org/content/low-poly-desert-assets · lava shaders on godotshaders.com (e.g. "Stylized lava", "LAVA shader animated") · ShareTextures lava | CC0 / MIT (shaders: check each) |
| **Southeast — mid forest & fields** | Quaternius Crops Pack (100+ crops, 5 growth stages) — opengameart.org/content/lowpoly-crops-pack · trees from MegaKit / KayKit Forest | CC0 |
| **South — dark forest** | KayKit Forest Nature Pack (200+ unique models) — kaylousberg.itch.io/kaykit-forest · Quaternius Stylized Nature MegaKit (40 trees, 27 rocks, plants, grass) — quaternius.itch.io/stylized-nature-megakit | CC0 |
| **Southwest — grasslands** | MegaKit grass/flowers · Kenney Nature Kit (330 assets) — kenney.nl/assets/nature-kit | CC0 |
| **Northwest — lakes & swampy forest** | Nature Props (Fertile Soil Productions; includes cattails) — fertile-soil-productions.itch.io/nature-props · mud/moss textures from ambientCG / Poly Haven · **Gap:** no good free CC0 swamp kit found; lily pads/reeds may need to be made | CC0 |
| **The Bridge City** (added v0.5) | Quaternius Medieval Village MegaKit (in the game) — houses built from its walls, roofs and trim; its towers, wagons and crates | CC0 |

**Placing thousands of plants/rocks:** the Rust game does its own placement by region. (Godot-era options: Terrain3D's foliage instancing, or ProtonScatter, MIT — github.com/HungryProton/scatter.)

## Water — Rim Sea, inlet sea, lakes
- **Chosen (v0.6):** the voxel engine's own water (the farm demo's cellular water, ported to Rust) with a wave field added, and the farm demo's look in the game's shader. It went live with PR #18 on 2026-12-08.
- Godot-era options, not used: **Boujie Water Shader** (Godot 4.1+, MIT; ocean mesh with LOD, Gerstner waves, shore foam) — github.com/Chrisknyfe/boujie_water_shader · **GodotSSRWater** (MIT; transparent water with reflections and refraction) — github.com/marcelb/GodotSSRWater
- **Gap:** the half-sphere bowl edge where the sea meets the Cloudwall will need custom work.

## Cloudwall, sky, sun & space
The game draws these in its own sky shader. Godot-era options for reference:
- **SunshineClouds2** (Godot, MIT) — volumetric clouds you can fly through — github.com/Bonkahe/SunshineClouds2
- **Sky3D** (Godot 4.3+, MIT) — day/night cycle, rotating sun/moon/stars — github.com/TokisanGames/Sky3D · **Note:** its star-map asset requires crediting the author.
- **Space backdrop:** Kenney Skyboxes (clouds, stars, space; CC0) — kenney.nl · Seamless Space Backgrounds (64 images; CC0) — screamingbrainstudios.itch.io/seamless-space-backgrounds

## Characters, animals & movement
- **Quaternius Universal Base Characters** (6 base models, 20 hairstyles; CC0) — quaternius.itch.io/universal-base-characters
- **Quaternius Universal Animation Library 1 & 2** (120+ and 130+ retargetable animations; free tier CC0) — quaternius.com
- **Animals:** Quaternius animated farm animals and animal packs (CC0) — opengameart.org (uploader: quaternius)
- **Walk-around controller:** GDQuest Godot 4 third-person controller (code MIT; check the art's license separately) — github.com/gdquest-demos/godot-4-3d-third-person-controller

## Audio
- **Freesound** — freesound.org — filter to CC0 (sounds are individually licensed; avoid NC).
- **Kenney audio packs** — CC0.
- **OpenGameArt** — filter to CC0 (e.g. ambient birds, cave ambience).

## License watch-outs
- itch.io "name your price" packs: the free tier is CC0; paid tiers add extra models.
- KayKit asks that unmodified copies not be resold or claimed as your own.
- Some free packs are **CC-BY** (credit required), e.g. Kyrise's Voxel Mines pack is CC BY 4.0.
- `CREDITS.md` in the repo lists every asset, source and license.
