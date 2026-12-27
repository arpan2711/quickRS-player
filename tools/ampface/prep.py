"""Make the MOSS-Image samples into seamless, evenly lit material maps for the Blender body (P55.1).

    python -I tools/ampface/prep.py

Reads work/gen/<name>.png (from gen.py; tolex, grille, panel; the racks' anod, crinkle, hammer, steel, card), writes work/tex/<name>.png:
1. flatten the light falloff: divide by a wide Gaussian blur (sigma = 1/8 of the width), times the mean;
2. pull the texture's contrast to a set spread around its mean (the art lead: big areas within about +-10 levels, the
   contrast goes in the bands, not the grain);
3. make it periodic: Moisan's periodic + smooth decomposition (FFT), so it tiles with no seam (Blender REPEAT);
4. centre every channel on 0.5 (a neutral map: the colour is the Blender material's tone, read as Non-Color data).
"""

from pathlib import Path

import numpy as np
from PIL import Image

HERE = Path(__file__).resolve().parent
SRC = HERE / "work" / "gen"
OUT = HERE / "work" / "tex"

# name -> spread: the luminance's std over its mean after flattening (the grain's strength; the bump reads it too)
SPREAD = {"tolex": 0.14, "grille": 0.22, "panel": 0.07}
# the studio rack faces (P57.27, blender_rack.py; jobs_racks.json)
SPREAD |= {"anod": 0.07, "crinkle": 0.18, "hammer": 0.09, "steel": 0.08, "card": 0.025}


def blur(a: np.ndarray, sigma: float) -> np.ndarray:
    """A wrap-around Gaussian blur through the FFT (per channel)."""
    h, w = a.shape[:2]
    fy = np.fft.fftfreq(h)[:, None]
    fx = np.fft.fftfreq(w)[None, :]
    g = np.exp(-2 * (np.pi * sigma) ** 2 * (fx**2 + fy**2))
    return np.real(np.fft.ifft2(np.fft.fft2(a, axes=(0, 1)) * g[..., None], axes=(0, 1)))


def periodic(u: np.ndarray) -> np.ndarray:
    """Moisan 2011: the periodic component of an image (the smooth one carries the border jumps)."""
    h, w = u.shape[:2]
    v = np.zeros_like(u)
    v[0, :] += u[-1, :] - u[0, :]
    v[-1, :] += u[0, :] - u[-1, :]
    v[:, 0] += u[:, -1] - u[:, 0]
    v[:, -1] += u[:, 0] - u[:, -1]
    q = np.arange(h)[:, None]
    r = np.arange(w)[None, :]
    den = 2 * np.cos(2 * np.pi * q / h) + 2 * np.cos(2 * np.pi * r / w) - 4
    den[0, 0] = 1.0
    s = np.fft.fft2(v, axes=(0, 1)) / den[..., None]
    s[0, 0] = 0
    return u - np.real(np.fft.ifft2(s, axes=(0, 1)))


def main() -> None:
    OUT.mkdir(parents=True, exist_ok=True)
    for name, spread in SPREAD.items():
        if not (SRC / f"{name}.png").exists():
            continue
        a = np.asarray(Image.open(SRC / f"{name}.png").convert("RGB"), dtype=np.float64) / 255.0
        lo = blur(a, a.shape[1] / 8)
        mean = a.reshape(-1, 3).mean(0)
        flat = a / np.maximum(lo, 1e-3) * mean
        lum = flat @ [0.2126, 0.7152, 0.0722]
        k = spread * lum.mean() / max(lum.std(), 1e-6)
        flat = mean + (flat - mean) * k
        flat = periodic(flat)
        flat = flat / flat.reshape(-1, 3).mean(0) * 0.5
        img = (np.clip(flat, 0, 1) * 255 + 0.5).astype(np.uint8)
        Image.fromarray(img).save(OUT / f"{name}.png")
        print(f"{name}: mean {np.round(mean * 255).astype(int)}, contrast x{k:.2f}")


if __name__ == "__main__":
    main()
