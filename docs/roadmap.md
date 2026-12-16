# WorldShard — Roadmap (summary)

The living roadmap is the doc **WorldShard Roadmap**: https://claude.ai/artifact/CWGt6Rm1jWPEG9JiWUyJ8G. It has each phase's build list, decisions, the release table and the decisions list. This file is a short copy for project search. If the two disagree, the doc wins.

Made 2026-11-23. Each phase ends with something playable on the iPad. Design questions are asked at the start of each phase, and anything I choose myself is marked "first pass".

- **Live game** (from `main`): https://christianhreed.github.io/WorldShard/
- **Test builds:** each open pull request gets its own copy at https://christianhreed.github.io/WorldShard/pr/<number>/, with its own save (none open right now)

## Decisions (2026-11-23)
- Phase order: keep it as below.
- Preview links: yes. Each pull request gets a playable link so changes can be tried on the iPad before they go live. Set up in Phase 0.
- Apple app: wait for Phase 15. The Home Screen web app covers the iPad until then.
- Magic: casting costs stamina; the fast-travel item takes you to places you've been.
- Day length: one real hour per game day, 40 minutes of daylight and 20 of night.
- Graphics: WebGL 2 by default (iPad, computers). WebGPU on phones and on any device where a WebGL start crashes. WebGPU was choppier on the iPad Pro (Safari and Brave), but it's the only way the iPhone 11 starts.

## Decisions (2026-12-07): the voxel engine
The designer asked to use their voxel engine (voxel-engine 0.1.0, TypeScript, MIT; from the Wildgames repo) to create the world and its assets. Answers:
- **Approach:** port the engine to Rust inside the Bevy game (keeps Rust, the PC builds and the phone plans).
- **Scope:** voxel ground in a zone around the player (dig, place) plus breakable trees, rocks, plants and the Bridge City; the far land stays as it is.
- **Look:** smooth until broken (the engine's `shellcore`): things look like smooth models and break into voxel pieces with flat cut faces.
- **Assets:** voxelize the current models (MegaKit trees, rocks, plants; the Bridge City's houses) first; nothing new added without asking.

## Decisions (2026-12-08): breaking and digging
- **Gathering:** broken pieces can be picked up into an inventory (first pass: wood, stone and soil counts, collected by walking over the pieces).
- **Placing:** wait for Phase 4's snap-together pieces; no simple grid blocks before then.
- **Over holes:** grass and small plants go with the dug ground; a tree falls over once its base is dug out.
- **Tools:** hands work, tools are faster. Until there is crafting you start with a basic set (first pass: axe, pick and shovel).
- **Dig depth:** 3 m for now; deeper layers later.
- **Regrowth:** none; what you break and dig stays that way (saved).
- **Merged:** #14, #15 and #16 went to main together on 2026-12-08.

## Decisions (2026-12-08): water and loading
The designer asked for water that behaves as in the voxel engine (flowing, filling voids), a sea with waves run through the engine, and faster loading. Answers:
- **Water:** the engine's cellular water (the farm demo's `water.ts`): it flows down, spreads, fills dug holes and levels out.
- **Waves:** real waves added to the engine's water: the surface rises and falls in travelling waves that wash up shores and into dug holes. Gentle swells for now (first pass: under a metre); bigger with storms in Phase 5.
- **Rivers and waterfalls:** they keep flowing through the voxel water (water comes in upstream and leaves downstream, so a dug channel off a river fills and keeps running).
- **Lava:** flows and fills holes too, slowly (thick and slow), and hardens to rock where it meets water.
- **Look:** the farm demo's water: see-through turquoise with the bed showing, sky reflections, white streaks on running water.
- **Loading:**
  - The whole world is split into tiles that load as you cross them. Each region is its own map, cut into its own tiles; the sea is tiled too.
  - Crossing into the next region is seamless: its map loads ahead as you near the border.
  - Detail is local to the player and follows the engine's 25% rule: every 7.62 m (25 ft) out, voxels get 25% bigger.
  - What the player can't see isn't loaded.
  - Mountains and clouds still show in the distance, usually as simple shapes.
- **Order:** tiled loading first, then the water, then gathering, tools and toppling.

## Decisions (2026-12-08): half-size world
The designer asked to scale the whole world down by half. Answers:
- **Width:** half: the island about 1,560 km across; the Rim Sea and the Cloudwall shrink with it.
- **Heights:** halved too: Everest 110.6 km, St. Helens 31.9 km, the canyon about 22 km deep.
- **Landmarks:** halved with the land: the bridge deck 9 km long with about half the houses, the Needles 190 m, waterfalls 25 m, rivers half as wide. Trees, houses and the player keep their real size.
- **Saves:** same place, breakage reset: an older save opens at the matching spot; its edits are dropped.
- **When:** on top of #19, as one more stacked pull request (#21).

## Decisions (2026-12-08): the map and the assets
- **Map:** pinch to zoom, all the way out to see the Cloudwall; a 2-D top-down picture that shows everything, to make finding your way simpler.
- **Grid:** 100 km squares (A1, B2…) with 10 km squares inside (C4-37), for finding your way and for placing future updates; the compass shows your square.
- **Assets:** every in-game asset (trees, bushes, rocks, plants, grass, flowers, the Bridge City's buildings, the ruined fort) is to be rebuilt with the voxel engine following its asset rules (`voxel-asset-rules.md`). Kinds the rules don't cover (bushes, rocks, ferns, mushrooms, dead trees, swamp and desert plants) in the same style, first pass. Buildings in medieval timber framing, stone courses and tile roofs.
- **A small medieval farm in the Southeast:** farmhouse and barn, a fenced wheat field, meadow, garden and melons, haystacks, a cart, a well and a track.
- **Order:** the map first, then the assets.

## Decisions (2026-12-09): the asset rebuild
- **Grid:** 10 cm on computers, 20 cm on phones. Phones leave out the single grass blades and flowers up close (meadow, flower and clover models) and break things into 20 cm pieces; houses break at 20 cm (40 cm on phones), first pass.
- **The farm:** in the Southeast fields (grid square P14), 200 m north of the Southeast travel point, on ground levelled for it.
- **Delivery:** all at once, in one pull request (#25).
- **Roofs:** thatch on the farm; wood shingles and clay tile in turn in the Bridge City; stone slate on the towers and the biggest house (the hall).
- **Cost (first pass):** the farm's wheat and meadow are single stalks and blades, so they are drawn only as close as the small plants (44 m, 30 m on phones); further off, the field's golden ground and the grass stand in. The woods by the farm are a tree every 4.5 m or so.
- **How it was built:** `src/models/` ports the voxel engine's farm builders to Rust; spruce, oak, birch, wheat, meadow, melons and the fence are the rules' own, the rest in the same style (first pass). Every model is made in code when a region first needs it; the Quaternius models and textures are gone.

## Decisions (2026-12-13): landforms, terrain diffusion and the world builder
New design docs (in the WorldShard project, `world-design/`): `landform-improvements.md`, `region-inspiration-mapping.md`, `terrain-diffusion.md`, `world-building-engine.md`.
- **Order:** finish the Southwest's landforms (the Flower Basin and the Standing Stones; done in #28), then the Terrain Diffusion base, then the world builder. The rest of the landform doc's regions come after.
- **Region-wide noise (landform doc section 2A):** skipped, because the diffusion base replaces the noise it would change. The old noise stays as the fallback when the heightmap file is missing.
- **Terrain Diffusion:** the heightmap is made once by a GitHub job (no graphics card there, so coarser and slower); the game keeps a coarse copy for the big shapes and the current fine detail on top. Every hand-made landmark stays.
- **Delivery:** one region per pull request, each merged when its test build passes.
- **Plateau Fall:** the scarp's lower side used to sink below the sea and flood (about 50 m deep); it now stops above the sea, so the fall is about 55 m high (it was a 120 m cliff into water). The scarp is centred on the start, so the fall first landed right on it (the first view was the falling water up close): it now stands 450 m along the scarp (225 m at a quarter size), to the start's right. The start itself (which was partway up the scarp) moved 500 m back onto the bench below it and 150 m toward the fall (250 m and 75 m at a quarter size), so a new game looks across at the scarp with the fall ahead and to the right (the designer asked, 2026-12-13).


## Decisions (2026-12-13): quarter size and new islands
Design note: `world-design/quarter-size-and-islands.md` in the WorldShard project.
- **Quarter size:** the whole world shrinks by half again, the same way as before: the island about 780 km across, Everest 55.3 km, the canyon about 11 km deep, the Rim Sea about 2,350 km to the Cloudwall. Trees, plants, houses, the farm, the fort, the standing stones and the player keep their real size. Saves move to the same spot; their breakage is dropped.
- **Map grid:** 50 km squares with 5 km squares inside, over the whole ocean out to the Cloudwall: 110 × 110 squares, columns A–Z then AA… to DF, rows 1–110 (the island's centre is BD56).
- **Release:** its own pull request; the designer tries the preview before it goes live.
- **Terrain Diffusion on the main island:** set aside (at full strength it overrode the regions; scaled by region it was barely visible). The work stays on the `terrain-diffusion` branch.
- **New islands (first pass):** five, of 15–35 km, 200–300 km off the coast (first placed 60–90 km out; the designer moved them further), each its own kind: Frostholm (off the North, cold), Ember Isle (off the Northeast, a young volcano), Hammerfall (off the Southeast, a crater lagoon), Sunreef (off the South, warm and low) and Mistwood (off the Northwest, rain forest). Terrain Diffusion shapes their ground; reached by fast travel and flying until there are boats.

## Decisions (2026-12-13): the terrain editor and the all-voxel world
Plan: `world-design/terrain-editor-plan.md` in the WorldShard project. The whole game made with the voxel engine (ground, water and every asset); the world loads in base tiles; the designer edits it by selected tiles with brushes, and voxel builds become assets or brushes.
- **Voxel size:** 10 cm up close, bigger further off. **Base tile:** 200 m (25 to a 5 km grid square). **Who edits:** the designer only, a dev tool.
- **Saving:** in the editor, Save (a draft) and Save and replace on main, which writes the tiles straight to the repo with a GitHub token pasted once per device.
- **Progress:** stage 1 voxel ground (#33, live); stage 2 voxel water (#34); stage 3 starting builds (#35); stage 4 the editor (#36: tiles, sculpt and paint, undo, playtest, drafts); stage 5 Save and replace on main (#37); stage 6 place-and-scatter and water brushes (#38); stage 7 the workbench and library (#39). All seven stages are built; next is testing them on the iPad and iPhone, then remaking the models in the workbench.
- **Order:** voxel ground and 200 m tiles first (stage 1, #33), then the editor; first brushes: sculpt, paint ground types, place and scatter, water; playtest in the first editor; today's models converted to voxel builds as starting points, to be remade; an empty workbench for builds; iPad (touch and Pencil) and computer.
- **Stage 1 (#33):** the voxel ground round the player in 200 m tiles, with digging in 10 cm cubes (first pass: 10 cm within about 20 m, 25 cm to 50 m, 1 m to 200 m, 2.5 m to the edge of the 3 × 3 tiles; steep chunks take bigger cubes). Far land stays smooth.

## Phases
| # | Phase | Playable at the end |
|---|---|---|
| A | **Live in the world** | |
| 0 | Foundations | Faster on iPad (WebGPU, engine upgrade), Home Screen app, preview links, shorter days, PC builds; problem log merged |
| 1 | Your character and survival | Third person, start in a village, heat/cold/hunger/tiredness, die and recover your pack |
| 2 | Gathering and materials | Gather by region, refine materials |
| 3 | Crafting from parts | Forge items from connected parts; materials change strengths |
| 4 | Building | Snap pieces with support and stress; beds as respawn |
| 5 | Weather and storms | Regional weather, storms from the Cloudwall damage weak builds |
| 6 | First co-op test | A friend joins a hosted world; gather and build together |
| B | **Adventure** | |
| 7 | Creatures and combat | Hunt and tame animals, fight and harvest monsters |
| 8 | Dungeons | Explore and clear a dungeon |
| 9 | Villagers and quests | Trade with each region's people, take quests to clear areas |
| 10 | Magic | Spells from villagers or tomes cost stamina; healing; enchanting with crystals and essences; a craftable fast-travel item to places you've been |
| C | **Settle and sail** | |
| 11 | Farming, fishing and towns | Farm, fish, build a town that villagers move into |
| 12 | Sea, sailing and islands | Build a boat board by board, sail through waves to islands; wagons |
| 13 | Elements and machines | Wind, steam, water and fire make builds move and work |
| D | **Together and release** | |
| 14 | Ten players together | Ten players in one hosted world |
| 15 | Release on PC and phones | PC, Android (Google Play US$25 once), iPad/iPhone app (Apple US$99 a year), Steam (US$100 per game) |

Running alongside every phase: speed on the iPad, engine and graphics, versioned saves, testing (with preview links), art and sound, docs.

## Status (2026-12-08)
**Phase 0, done and live:**
- problem log (Problems button; copy or send as a GitHub issue)
- preview links per pull request (/pr/<n>/, with separate saves)
- one-hour days
- Home Screen app
- Windows/Mac/Linux builds (Desktop builds workflow; the Mac build runs for main only)
- WebGPU build
- iPhone 11 start-up fixes: the first view built in batches at lite/phone quality, textures mipmapped two a frame and uploaded once
- engine upgrade to Bevy 0.20 (via 0.19; WESL shaders, plus a fix for Safari's WebGPU, which can't put a texture in a `let`; the problem log shows WebGPU shader and pipeline errors)

**Live (merged 2026-12-08): the voxel world, first pass:**
- the engine in Rust (`src/voxel`), checked number for number against the JS engine
- Break mode: tap or click a tree, bush, rock or house to knock a ball out of it; what isn't held up falls and breaks where it lands
- digging: the ground near the player is cut from the terrain's own triangles, soil underneath; you can walk down into holes (3 m deep)
- what is broken and dug is saved (the save's `edits`) and put back when you return
- cut faces take the model's colours (fix for black faces on textured trees)

**Live (merged 2026-12-08, in the decided order), with the docs (#20) and the old JavaScript prototype removed (#22):**
1. **Tiled loading (PR #17), first pass**
   - What to load is worked out again only when the player crosses into another 256 m tile, turns or climbs past a step.
   - Land behind the player or hidden behind hills (a horizon) is drawn coarser, never left out.
   - What is in view loads first, and the loading screen lifts once it is built.
   - Far land is drawn as simpler shapes: 16 cells instead of 32 across chunks of 8 km and up. (8 cells on the biggest chunks made the island blocky from high up, so that was dropped.)
   - Measured natively: the start view went from about 400 chunks and 580k triangles to 190–330 chunks (70–200 in view) and 466k triangles.
   - In CI (software rendering) the full-quality start-up went from 7.4 s to 5.5 s. The phone-size start-up stayed about 27 s there; it is to be measured on the iPhone.
   - Regions already load their own models from 6 km before their border.
   - The sea split into tiles near the player comes with the waves.
2. **Voxel water (PR #18)**
   - The farm demo's `water.ts` is ported exactly (`src/voxel/water.rs`, checked by `tools/water-golden.mjs`).
   - `src/fluid.rs` runs it in a zone of 0.5 m cells round the player: 48 m across on computers, 32 m on phones.
   - The zone's edges are held at the level of the water beyond, so holes fill from the whole sea and stirred rivers keep running.
   - Lava is about eight times slower and hardens to rock in water; the rock is saved (edit kind 2).
   - A wave field gives gentle swells that wash up the beach.
   - Only what moved is drawn as voxels, with the farm demo's water look (water modes in `haze.wesl`).
3. **Gathering, tools and toppling (PR #19)**
   - Pieces lie for 60 s and are picked up by walking over them: wood, stone and soil in litres, saved as `inv`.
   - The player starts with an axe, pick and shovel. The Tool button (or T) switches; the right tool is full strength, another tool 0.8, hands 0.6.
   - Grass and small plants go where the ground is dug.
   - A tree whose foot is dug out topples (edit kind 3).
4. **Half-size world (PR #21)**
   - `src/world.rs` looks the unchanged generator up at twice the distance and halves the heights, so the shapes stay exactly the same; the bridge, city and landmarks are scaled copies, and everything in the game uses it.
   - Thresholds tied to heights and distances scale with it (tree line, snow, the Cloudwall, map contours, view distances, peak detail, the canyon's rock beds, the great arch).
   - Saves become v3; older saves open at the same spot without their breakage, keeping what was gathered.
   - First pass: haze twice as thick and half as high, so far land fades the same way at half the distance; flying speeds, the clouds overhead and the loading tiles stay as they were.

**Known:**
- Start-up with WebGPU is slow (20–30 s); the tiled loading should help (to measure on the iPhone).
- In one test a pine took more than ten blows of the axe without falling.
- The asset rules' wind (stalks bending, leaves drifting, in the vertex shader) is not in yet: grass, wheat and leaves stand still.
- Breaking still cuts each model on its own grid, not one world grid shared by everything (asset rule 1); built things are not yet hollow inside when broken.
