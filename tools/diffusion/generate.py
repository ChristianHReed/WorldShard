"""Makes WorldShard's base ground with Terrain Diffusion (https://github.com/xandergos/terrain-diffusion, MIT).

Reads the island's coarse conditioning map (written by `cargo run --release --bin diffusion_cond -- <dir>`), asks
the 90 m model to make ground that follows it, and keeps the model's low-frequency elevation at 720 m a pixel
(its latent grid; the slow 90 m decoder is skipped, so this runs on a CPU). The game adds its own fine detail and
every hand-made landmark on top (see `src/worldgen/basemap.rs`).

Output, in <dir>:
  base.i16    little-endian int16 metres (game, half-size metres), rows north to south (z), columns west to east (x)
  base.json   size, metres per pixel, origin, and how it was made
  base.png    a shaded preview
  progress.npz while unfinished: the rows done so far (a rerun carries on from there)

Usage: python tools/diffusion/generate.py <dir> [--hours 5.2] [--snr 1.0] [--seed 20261213] [--test]
"""

import argparse
import json
import os
import time

import numpy as np
import torch

from terrain_diffusion.inference.world_pipeline import WorldPipeline

MODEL = "xandergos/terrain-diffusion-90m"
PADDING = 64  # conditioning cells of edge padding round the map (as the project's tiff_export does)
LATENT_PER_CELL = 32  # 256 pixels of 90 m a conditioning cell, 8 pixels a latent
LOWFREQ_MEAN, LOWFREQ_STD = -31.4, 38.6  # from WorldPipeline._compute_elev
BAND = 128  # latent rows made at a time


def lowfreq_elevation(world, i1, j1, i2, j2):
    """The model's low-frequency elevation (metres) over latent rows i1..i2, columns j1..j2."""
    lat = world.latents[:, i1:i2, j1:j2]
    if not torch.is_tensor(lat):
        lat = torch.as_tensor(np.asarray(lat))
    norm = lat[:-1] / lat[-1:]
    sq = norm[4] * LOWFREQ_STD + LOWFREQ_MEAN
    return (torch.sign(sq) * sq * sq).float().cpu().numpy()


def shade(elev, metres_per_px):
    gy, gx = np.gradient(elev.astype(np.float32), metres_per_px)
    light = np.clip(0.55 - (gx * 0.7 - gy * 0.7) * 3.0, 0.0, 1.0)
    land = elev > 0
    rgb = np.zeros(elev.shape + (3,), np.float32)
    v = np.clip(elev / 3000.0, 0.0, 1.0)
    rgb[..., 0] = np.where(land, 0.35 + 0.55 * v, 0.12)
    rgb[..., 1] = np.where(land, 0.55 + 0.3 * v, 0.25)
    rgb[..., 2] = np.where(land, 0.3 + 0.6 * v, 0.45)
    rgb *= (0.55 + 0.9 * light)[..., None]
    return (np.clip(rgb, 0, 1) * 255).astype(np.uint8)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("dir")
    ap.add_argument("--hours", type=float, default=5.2, help="stop and save progress after this long")
    ap.add_argument("--snr", type=float, default=1.0, help="how closely the ground follows the island's map")
    ap.add_argument("--seed", type=int, default=20261213)
    ap.add_argument("--test", action="store_true", help="time one band and stop")
    a = ap.parse_args()
    start = time.time()
    torch.set_num_threads(os.cpu_count() or 4)

    meta = json.load(open(os.path.join(a.dir, "cond.json")))
    n = meta["cells"]
    cond = np.fromfile(os.path.join(a.dir, "cond.f32"), dtype="<f4").reshape(n, n)
    print(f"conditioning {n}x{n} cells of {meta['cell_m']} m, heights {cond.min():.0f}..{cond.max():.0f} m", flush=True)

    world = WorldPipeline.from_pretrained(MODEL, seed=a.seed, torch_compile=False, caching_strategy="direct", cache_limit=2 * 1024**3)
    world.to("cpu")
    world.set_cond_snr([a.snr, 0.2, 1.0, 0.2, 1.0])
    world.bind(hdf5_file=None)
    padded = np.pad(cond, PADDING, mode="edge").astype(np.float32)
    world.set_custom_conditioning_import(0, padded, 0, 0, default_value=-1000.0)
    print(f"model ready in {time.time() - start:.0f} s (seed {world.seed})", flush=True)

    size = n * LATENT_PER_CELL
    i0 = j0 = PADDING * LATENT_PER_CELL
    if a.test:
        # time one band of rows across the middle of the island, and stop
        mid = (size // 2 // BAND) * BAND
        cells = cond[mid // LATENT_PER_CELL : (mid + BAND - 1) // LATENT_PER_CELL + 1]
        cols = np.where((cells > -300).any(axis=0))[0]
        c0, c1 = max(0, cols[0] - 1) * LATENT_PER_CELL, min(n, cols[-1] + 2) * LATENT_PER_CELL
        with world:
            t0 = time.time()
            e = lowfreq_elevation(world, i0 + mid, j0 + c0, i0 + mid + BAND, j0 + c1)
            took = time.time() - t0
        bands = sum(1 for r in range(0, size, BAND) if (cond[r // LATENT_PER_CELL : (r + BAND - 1) // LATENT_PER_CELL + 1] > -300).any())
        print(f"test band: {BAND} x {c1 - c0} latent pixels in {took:.0f} s, elevation {e.min():.0f}..{e.max():.0f} m", flush=True)
        print(f"the whole island: {bands} bands like it, about {bands * took / 3600:.1f} h", flush=True)
        try:
            from PIL import Image

            Image.fromarray(shade(e, meta["cell_m"] / LATENT_PER_CELL)).save(os.path.join(a.dir, "test-band.png"))
        except Exception as ex:
            print(f"no preview: {ex}")
        return
    prog = os.path.join(a.dir, "progress.npz")
    if os.path.exists(prog):
        p = np.load(prog)
        elev, done = p["elev"], int(p["done"])
        print(f"carrying on from row {done} of {size}", flush=True)
    else:
        elev, done = np.zeros((size, size), np.float32), 0

    with world:
        while done < size:
            t0 = time.time()
            rows = min(BAND, size - done)
            # only the columns where the island's map has land or near-shore sea (the rest stays sea)
            cells = cond[done // LATENT_PER_CELL : (done + rows - 1) // LATENT_PER_CELL + 1]
            cols = np.where((cells > -300).any(axis=0))[0]
            if len(cols):
                c0 = max(0, cols[0] - 1) * LATENT_PER_CELL
                c1 = min(n, cols[-1] + 2) * LATENT_PER_CELL
                elev[done : done + rows, c0:c1] = lowfreq_elevation(world, i0 + done, j0 + c0, i0 + done + rows, j0 + c1)
                outside = np.ones(size, bool)
                outside[c0:c1] = False
                elev[done : done + rows, outside] = -1000.0
            else:
                elev[done : done + rows] = -1000.0
            done += rows
            took = time.time() - t0
            left = (size - done) / BAND * took
            print(f"rows {done}/{size}: band in {took:.0f} s, about {left / 60:.0f} min left", flush=True)
            np.savez_compressed(prog, elev=elev, done=done)
            if a.test or time.time() - start > a.hours * 3600:
                print("stopping here (progress saved)", flush=True)
                return

    mpp = meta["cell_m"] / LATENT_PER_CELL
    np.clip(elev, -32768, 32767).astype("<i2").tofile(os.path.join(a.dir, "base.i16"))
    json.dump(
        {
            "width": size,
            "height": size,
            "metres_per_px": mpp,
            "origin_x": meta["origin_x"],
            "origin_z": meta["origin_z"],
            "units": "game (half-size) metres",
            "model": MODEL,
            "snr": a.snr,
            "seed": a.seed,
            "kind": "low-frequency elevation from the latent grid",
        },
        open(os.path.join(a.dir, "base.json"), "w"),
        indent=1,
    )
    try:
        from PIL import Image

        Image.fromarray(shade(elev, mpp)).save(os.path.join(a.dir, "base.png"))
    except Exception as e:  # the preview is a nicety
        print(f"no preview: {e}")
    os.remove(prog)
    print(f"done: {size}x{size} at {mpp:.0f} m a pixel, {elev.min():.0f}..{elev.max():.0f} m, in {(time.time() - start) / 60:.0f} min", flush=True)


if __name__ == "__main__":
    main()
