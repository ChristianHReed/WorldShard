"""Makes the new islands' ground with Terrain Diffusion's detailed stage (one height every 90 m).

Each island gets its own patch of the model's ground, a little bigger than the island, under an even conditioning
height that sets its character (low and gentle for Sunreef, rugged for Frostholm and Mistwood). Only the model's
relief is used: the game cuts each island to its own outline and adds its landmarks (the cone, the crater) on top.

Run from inside the Terrain Diffusion checkout with it on PYTHONPATH, answering "y" (it reads its own data files by relative path, and asks once whether to fetch WorldClim):
  cd /tmp/td && printf 'y\\n' | python /path/to/islands.py <dir> [--only NAME] [--test]

Output, in <dir>, for each island: island-<name>.i16 (little-endian int16 metres, rows north to south) and
island-<name>.json (size, metres per pixel, how it was made), plus island-<name>.png (a shaded preview).
--test makes only the first island and prints how long it took.
"""

import argparse
import json
import os
import time

import numpy as np

MODEL = "xandergos/terrain-diffusion-90m"
CELL_PX = 256  # model pixels (90 m) a conditioning cell
SEED = 20261213
# name, conditioning height (m), patch width (km): first pass
ISLANDS = [
    ("frostholm", 500.0, 32.0),
    ("ember-isle", 300.0, 40.0),
    ("hammerfall", 250.0, 48.0),
    ("sunreef", 40.0, 24.0),
    ("mistwood", 600.0, 56.0),
]
SPACING = 8  # conditioning cells between the patches' middles (they don't affect each other)
BLOCK = 6  # cells of even height round each patch's middle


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
    # one conditioning map holding every island's block of even height (land all round, so no coast in the patch)
    n = SPACING * len(ISLANDS) + SPACING
    cond = np.full((SPACING * 2, n), 200.0, np.float32)
    for k, (_, h, _) in enumerate(ISLANDS):
        c = SPACING * (k + 1)
        cond[SPACING - BLOCK // 2 : SPACING + BLOCK // 2, c - BLOCK // 2 : c + BLOCK // 2] = h
    world.set_custom_conditioning_import(0, cond, 0, 0, default_value=200.0)
    mpp = world.native_resolution
    print(f"model ready in {time.time() - start:.0f} s; {mpp:.0f} m a pixel", flush=True)

    todo = [isl for isl in ISLANDS if not a.only or isl[0] == a.only]
    if a.test:
        todo = todo[:1]
    with world:
        for k0, (name, h, km) in enumerate(ISLANDS):
            if (name, h, km) not in todo:
                continue
            t0 = time.time()
            px = int(km * 1000 / mpp)
            ci, cj = SPACING * CELL_PX, SPACING * (k0 + 1) * CELL_PX
            i1, j1 = ci - px // 2, cj - px // 2
            elev = world.get(i1, j1, i1 + px, j1 + px, with_climate=False)["elev"]
            elev = elev.float().cpu().numpy() if hasattr(elev, "cpu") else np.asarray(elev, np.float32)
            took = time.time() - t0
            np.clip(elev, -32768, 32767).astype("<i2").tofile(os.path.join(a.dir, f"island-{name}.i16"))
            json.dump(
                {"name": name, "width": px, "height": px, "metres_per_px": mpp, "conditioning_m": h, "model": MODEL, "seed": SEED, "seconds": round(took)},
                open(os.path.join(a.dir, f"island-{name}.json"), "w"),
                indent=1,
            )
            try:
                from PIL import Image

                Image.fromarray(shade(elev, mpp)).save(os.path.join(a.dir, f"island-{name}.png"))
            except Exception as ex:
                print(f"no preview: {ex}")
            print(f"{name}: {px} x {px} pixels ({km:.0f} km) in {took:.0f} s, {elev.min():.0f}..{elev.max():.0f} m", flush=True)
    print(f"done in {(time.time() - start) / 60:.0f} min", flush=True)


if __name__ == "__main__":
    main()
