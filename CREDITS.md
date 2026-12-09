# Credits

Every model in the game (trees, bushes, rocks, plants, grass, flowers, the
Bridge City's houses and towers, the ruined fort's stonework and the
Southeast farm) is made in code by `src/models/`, a Rust port of the
voxel engine's farm builders (`farm/farm-scene.ts`, `farm/structures.ts`),
following its asset rules. There are no bought or downloaded models or
textures any more.

Until 2026-12-09 the game used two Quaternius packs (CC0): the Stylized
Nature MegaKit for trees and plants, and the Medieval Village MegaKit for the
Bridge City. They were removed when the voxel-engine models replaced them.

## Code

| Code | Author | License | Where it is |
|---|---|---|---|
| Voxel engine v0.1.0 (`voxelcore.ts`, `shellcore.ts`), ported to Rust | ChristianHReed and the Afterstreet contributors | MIT (`src/voxel/LICENSE`) | `src/voxel/` (the port), `tools/voxel-engine/` (the original, used to check the port: `node tools/voxel-golden.mjs`) |
| The voxel engine's farm-demo water (`farm/water.ts`), ported to Rust | ChristianHReed and the Afterstreet contributors | MIT (`src/voxel/LICENSE`) | `src/voxel/water.rs` (the port), `tools/voxel-engine/farm/water.ts` (the original, used to check the port: `node tools/water-golden.mjs`) |
| The voxel engine's farm builders and models (`farm/farm-scene.ts`, `farm/structures.ts`): the triangle builder, spruce, oak, birch, wheat, meadow, melons, fence, ported to Rust and extended | ChristianHReed | the designer's own | `src/models/` |
