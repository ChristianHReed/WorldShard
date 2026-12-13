"""Makes the new islands' ground with Terrain Diffusion's detailed stage (one height every 90 m).

Each island gets a few candidate patches of the model's ground, a little bigger than the island, each under an even
conditioning height and the island's own climate; the best fit for its nature is picked by eye. Only the model's
relief is used: the game cuts each island to its own outline and adds its landmarks (the cone, the crater) on top.

Run from inside the Terrain Diffusion checkout with it on PYTHONPATH, answering "y" (it reads its own data files by relative path, and asks once whether to fetch WorldClim):
  cd /tmp/td && printf 'y\\n' | python /path/to/islands.py <dir> [--only NAME] [--test]

Output, in <dir>, for each island's candidate k: island-<name>-<k>.i16 (little-endian int16 metres, rows north to
south), island-<name>-<k>.json (size, metres per pixel, how it was made) and island-<name>-<k>.png (a preview).
--test makes only the first island's candidates and prints how long they took.
"""

import argparse
import json
import os
import time

import numpy as np

MODEL = "xandergos/terrain-diffusion-90m"
CELL_PX = 256  # model pixels (90 m) a conditioning cell
SEED = 20261213
# First pass. Each island gets a few candidate patches (the model's ground varies a lot from place to place, and with
# the height it is asked for), and the best fit for its nature is picked by eye. Climate: mean temperature (C), its
# spread over the year (C x 100, the pipeline's unit), rain (mm a year), and how much the rain varies (%).
# name, patch width (km), climate, conditioning heights (m) of its candidates
ISLANDS = [
    ("frostholm", 32.0, (-2.0, 800.0, 900.0, 30.0), [500.0, 900.0, 1400.0]),
    ("ember-isle", 40.0, (16.0, 500.0, 1200.0, 40.0), [400.0, 800.0, 1200.0]),
    ("hammerfall", 48.0, (12.0, 600.0, 800.0, 40.0), [500.0, 900.0, 1400.0]),
    ("sunreef", 24.0, (26.0, 150.0, 1800.0, 60.0), [60.0, 150.0, 300.0]),
    ("mistwood", 56.0, (10.0, 400.0, 3000.0, 20.0), [900.0, 1500.0, 2200.0]),
]
SPACING = 8  # conditioning cells between the patches' middles (they don't affect each other)
BLOCK = 6  # cells of even conditioning round each patch's middle
BACKGROUND = (200.0, 12.0, 600.0, 900.0, 40.0)  # elevation and climate between the blocks


def shade(elev, mpp):
    gy, gx = np.gradient(elev.astype(np.float32), mpp)
    light = np.clip(0.55 - (gx * 0.7 - gy * 0.7) * 3.0, 0.0, 1.0)
    v = np.clip((elev - elev.min()) / max(1.0, float(elev.max() - elev.min())), 0.0, 1.0)
    rgb = np.stack([0.35 + 0.55 * v, 0.55 + 0.3 * v, 0.3 + 0.6 * v], -1) * (0.55 + 0.9 * light)[..., None]
    return (np.clip(rgb, 0, 1) * 255).astype(np.uint8)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("dir")
    ap.add_argument("--only", default="")
    ap.add_argument("--test", action="store_true")
    a = ap.parse_args()
    os.makedirs(a.dir, exist_ok=True)
    start = time.time()

    import torch
    from terrain_diffusion.inference.world_pipeline import WorldPipeline

    torch.set_num_threads(os.cpu_count() or 4)
    world = WorldPipeline.from_pretrained(MODEL, seed=SEED, torch_compile=False, caching_strategy="direct", cache_limit=2 * 1024**3)
    world.to("cpu")
    world.set_cond_snr([1.0, 0.2, 1.0, 0.2, 1.0])
    world.bind(hdf5_file=None)
    # one conditioning map per channel, holding every candidate's block (land all round, so no coast in a patch):
    # island k's candidate c sits at row (c + 1) * SPACING, column (k + 1) * SPACING
    rows = SPACING * (max(len(c) for *_, c in ISLANDS) + 1) + SPACING
    cols = SPACING * (len(ISLANDS) + 1) + SPACING
    conds = [np.full((rows, cols), BACKGROUND[ch], np.float32) for ch in range(5)]
    for k, (_, _, climate, heights) in enumerate(ISLANDS):
        for c, h in enumerate(heights):
            r0, c0 = SPACING * (c + 1) - BLOCK // 2, SPACING * (k + 1) - BLOCK // 2
            for ch, v in enumerate((h,) + tuple(climate)):
                conds[ch][r0 : r0 + BLOCK, c0 : c0 + BLOCK] = v
    world.set_cond_snr([1.0, 1.0, 1.0, 1.0, 1.0])
    for ch in range(5):
        world.set_custom_conditioning_import(ch, conds[ch], 0, 0, default_value=BACKGROUND[ch], rebuild=False)
    world.rebuild()
    mpp = world.native_resolution
    print(f"model ready in {time.time() - start:.0f} s; {mpp:.0f} m a pixel", flush=True)

    todo = [isl for isl in ISLANDS if not a.only or isl[0] == a.only]
    if a.test:
        todo = todo[:1]
    with world:
        for k, (name, km, climate, heights) in enumerate(ISLANDS):
            if all(name != t[0] for t in todo):
                continue
            for c, h in enumerate(heights):
                t0 = time.time()
                px = int(km * 1000 / mpp)
                ci, cj = SPACING * (c + 1) * CELL_PX, SPACING * (k + 1) * CELL_PX
                i1, j1 = ci - px // 2, cj - px // 2
                elev = world.get(i1, j1, i1 + px, j1 + px, with_climate=False)["elev"]
                elev = elev.float().cpu().numpy() if hasattr(elev, "cpu") else np.asarray(elev, np.float32)
                took = time.time() - t0
                tag = f"{name}-{c + 1}"
                np.clip(elev, -32768, 32767).astype("<i2").tofile(os.path.join(a.dir, f"island-{tag}.i16"))
                json.dump(
                    {"name": name, "candidate": c + 1, "width": px, "height": px, "metres_per_px": mpp, "conditioning_m": h, "climate": climate, "model": MODEL, "seed": SEED, "seconds": round(took)},
                    open(os.path.join(a.dir, f"island-{tag}.json"), "w"),
                    indent=1,
                )
                try:
                    from PIL import Image

                    Image.fromarray(shade(elev, mpp)).save(os.path.join(a.dir, f"island-{tag}.png"))
                except Exception as ex:
                    print(f"no preview: {ex}")
                print(f"{tag}: {px} x {px} pixels ({km:.0f} km) at {h:.0f} m in {took:.0f} s, {elev.min():.0f}..{elev.max():.0f} m", flush=True)
    print(f"done in {(time.time() - start) / 60:.0f} min", flush=True)


if __name__ == "__main__":
    main()
