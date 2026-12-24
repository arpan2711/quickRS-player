"""Cut the Blender strips into the shipped three-slice body (P55.1, D530).

    python -I tools/ampface/slice.py [--scale 4]

Reads work/render/body_{124,176}.png (blender_body.py: CAP + TILE + CAP points wide at `scale` px a point) and writes
assets/ampface/grille_<h>_{l,m,r}.png: the left cap, the middle tile, the right cap. Then run
`python tools/png2webp.py assets/ampface/*.png`.

The maps repeat a whole number of times across TILE, so the middle's texture already wraps; what doesn't is the key
light's slow fall-off from left to right. It's evened out: the middle loses a ramp equal to the difference between
its last and first columns (measured as the mean of 8 columns at each end, which sample the same texture), so its
right edge meets its own left edge, and the right cap's first columns take the same step, fading out before its
bevel, so the right cap meets the tile's end. The app (silver.rs) puts the caps at the ends and n copies of the tile,
stretched to fill, between them.
"""

import sys
from pathlib import Path

import numpy as np
from PIL import Image

HERE = Path(__file__).resolve().parent
REPO = HERE.parent.parent
CAP, TILE = 32, 128


def main() -> None:
    sc = int(sys.argv[sys.argv.index("--scale") + 1]) if "--scale" in sys.argv else 4
    out = REPO / "assets" / "ampface"
    out.mkdir(parents=True, exist_ok=True)
    c, t = CAP * sc, TILE * sc
    for h in (124, 176):
        im = np.asarray(Image.open(HERE / "work" / "render" / f"body_{h}.png").convert("RGBA"), dtype=np.float64)
        assert im.shape[1] == 2 * c + t, im.shape
        a = im[..., 3:4] / 255.0
        pm = np.concatenate([im[..., :3] * a, im[..., 3:4]], axis=2)  # premultiplied
        k = 8
        delta = pm[:, c + t : c + t + k].mean(1) - pm[:, c : c + k].mean(1)  # per row
        delta[:, 3] = 0.0
        left = pm[:, :c]
        mid = pm[:, c : c + t] - delta[:, None, :] * (np.arange(t)[None, :, None] / t)
        right = pm[:, c + t :].copy()
        fade = c - 12 * sc
        ramp = np.clip(1.0 - np.arange(c) / fade, 0.0, 1.0)
        right -= delta[:, None, :] * ramp[None, :, None]
        for part, px in (("l", left), ("m", mid), ("r", right)):
            al = np.clip(px[..., 3:4], 0, 255)
            rgb = np.where(al > 0, px[..., :3] / np.maximum(al, 1e-6) * 255.0, 0.0)
            img = np.concatenate([np.clip(rgb, 0, 255), al], axis=2)
            Image.fromarray((img + 0.5).astype(np.uint8), "RGBA").save(out / f"grille_{h}_{part}.png")
        print(f"{h}: largest light step {np.abs(delta[:, :3]).max():.1f} / 255, caps {c} px, tile {t} px")


if __name__ == "__main__":
    main()
