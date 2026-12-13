"""Turns the picked Terrain Diffusion patches (tools/islands/out on the islands-gen branch, from islands.py) into the
islands' relief files the game reads (data/islands/<name>.bin, see src/worldgen/isles.rs).

Each patch is cut to a square round the island (1.3 times its radius each way) and its heights are turned into
relief: 0 at the patch's 2nd percentile, 1 at its 98th, stored as u16. The game scales it to each island's own
height and cuts it to the island's outline.

  python tools/islands/prepare.py <islands-gen out dir> data/islands
"""

import json
import os
import struct
import sys

import numpy as np

# name, picked candidate, the island's radius (km, game metres at a quarter size)
PICKS = [("frostholm", 2, 10.0), ("ember-isle", 2, 12.5), ("hammerfall", 2, 15.0), ("sunreef", 1, 7.5), ("mistwood", 1, 17.5)]


def main():
    src, dst = sys.argv[1], sys.argv[2]
    os.makedirs(dst, exist_ok=True)
    for name, k, r_km in PICKS:
        meta = json.load(open(os.path.join(src, f"island-{name}-{k}.json")))
        w, h, mpp = meta["width"], meta["height"], meta["metres_per_px"]
        e = np.fromfile(os.path.join(src, f"island-{name}-{k}.i16"), "<i2").reshape(h, w).astype(np.float64)
        half = int(np.ceil(1.3 * r_km * 1000 / mpp))
        cy, cx = h // 2, w // 2
        e = e[max(0, cy - half) : cy + half, max(0, cx - half) : cx + half]
        lo, hi = np.percentile(e, 2), np.percentile(e, 98)
        rel = np.clip((e - lo) / max(1.0, hi - lo), 0.0, 1.0)
        q = np.round(rel * 65535).astype("<u2")
        n = q.shape[0]
        with open(os.path.join(dst, f"{name}.bin"), "wb") as f:
            # "WSIS", side in pixels, metres a pixel (game metres at a quarter size), then the relief rows north to south
            f.write(b"WSIS" + struct.pack("<If", n, mpp) + q.tobytes())
        print(f"{name}: candidate {k}, {n} x {n} pixels of {mpp:.0f} m ({n * mpp / 1000:.1f} km), relief from {lo:.0f}..{hi:.0f} m")


if __name__ == "__main__":
    main()
