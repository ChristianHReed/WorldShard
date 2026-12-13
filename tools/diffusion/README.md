# Terrain Diffusion base

The game's base ground can come from [Terrain Diffusion](https://github.com/xandergos/terrain-diffusion) (MIT), a
learned terrain generator, made once and kept as data. The hand-made landmarks (domes, tablelands, oases, the
Needles, the Terrace Lakes, the canyon, the giants…) still go on top. Design brief: `world-design/terrain-diffusion.md`
in the WorldShard project.

How it is made:
1. `cargo run --release --bin diffusion_cond -- tools/diffusion/out` writes the island's coarse map (23 km cells, in
   game metres): the regions' ground without landmarks or giants, which the model is asked to follow.
2. `tools/diffusion/generate.py tools/diffusion/out` runs the 90 m model (`xandergos/terrain-diffusion-90m`) and keeps
   its low-frequency elevation at 720 m a pixel (the latent grid), skipping the slow 90 m decoder so it runs on a
   CPU. Output: `base.i16`, `base.json`, `base.png`.
3. The GitHub job `.github/workflows/diffusion.yml` does both on the `diffusion-gen` branch and commits the result.
   `tools/diffusion/mode` says `test` (time one band) or `full`; a run that hits the time limit saves
   `progress.npz`, and pushing the branch again carries on.

Conventions: the heightmap is in the game's half-size metres (heights and distances), rows north to south (z), columns
west to east (x), with its origin and metres per pixel in `base.json`. If the file is missing, the game uses the old
noise ground.
