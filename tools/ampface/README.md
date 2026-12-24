# tools/ampface: the generic amp face's body (P55.1, D530)

The art behind the "grille head", the face of every block without a designed one (NAM amp and pedal captures, IRs,
undrawn pedals with switches; `crates/qrs-app/src/pedalfaces/silver.rs`). Direction D of the art lead's study
(`../quickRS-reviews-2026-12-05/round3/amp-faces/amp-faces-concepts.md`): charcoal tolex, a slate grille band the name
badge sits on, a cream piping line, a black control panel. Only the body is art; the badge, print, lamp, knobs and the
NAM / IR mark are drawn live.

Shipped: `assets/ampface/grille_{124,176}_{l,m,r}.webp` (left cap 32 pt, middle tile 128 pt, right cap 32 pt; 124 pt
tall for one row of controls, 176 for knobs over switches; 4 px a point; lossless). The app puts the caps at the ends
and whole copies of the tile between them, stretched to fill, scaled to the face's height, once per size.

## Steps (all outputs but the assets go to `work/`, which git ignores)

| Step | Command (from the repo root) | Time |
|---|---|---|
| 1. Material samples (MOSS-Image in ComfyUI, 127.0.0.1:8188) | `"C:\Users\arpan\Desktop\RS highway research and dev\.venv\Scripts\python" -I tools\ampface\gen.py tools\ampface\jobs_textures.json` | ~110 s each (RTX 3060 Ti) |
| 2. Seamless, evenly lit maps | `...python -I tools\ampface\prep.py` | seconds |
| 3. Blender renders | `blender.exe -b -P tools\ampface\blender_body.py -- "{\"h\": 124, \"scale\": 4, \"samples\": 256}"`, then the same with `\"h\": 176` | ~1 min each |
| 4. Slices | `...python -I tools\ampface\slice.py` | seconds |
| 5. WebP | `python tools\png2webp.py assets\ampface\*.png` (checks the pixels, deletes the PNGs) | seconds |

Start ComfyUI with `.\python_embeded\python.exe -s ComfyUI\main.py --windows-standalone-build` in
`C:\Users\arpan\Desktop\new projects\moss\ComfyUI_windows_portable`; free its VRAM before Blender
(`curl -X POST -H "Content-Type: application/json" -d "{\"unload_models\":true,\"free_memory\":true}" http://127.0.0.1:8188/free`).
Blender 5.2.3: `C:\Users\arpan\Desktop\new projects\art-tools\blender-5.2.3-windows-x64\blender.exe` (Cycles, OptiX).

## Recipe

- **Prompts and seeds**: `jobs_textures.json` (1536 x 1536): `tolex` seed 41001 and `panel` seed 41003 are the art
  lead's t1 / t3 prompts; `grille` seed 41012 is a new prompt for a medium slate cloth (his caveat: the charcoal band
  merged with the tolex at 64 px). The negative prompt is in `gen.py`. Workflow: the moss project's `bench.json`
  (er_sde, simple, 25 steps, cfg 2.5), its prompt rewriter switched off.
- **Maps** (`prep.py`): light fall-off divided out (Gaussian, sigma 1/8 of the width), the grain set to a spread
  (std / mean: tolex 0.14, grille 0.22, panel 0.07), made periodic (Moisan's periodic + smooth decomposition), centred
  on 0.5 and neutral (the colour is the material's).
- **Scene** (`blender_body.py`): 1 BU = 100 pt, an orthographic camera looking down -Z, transparent film, AgX Medium
  High Contrast at exposure -1.8, render seed 5501. The `studio_small_02` HDRI at 0.7 and a 40 x 3 BU area strip above
  the face (so the light is the same all along it). Body 0.30 BU deep, bevel 0.07 in 6 segments; grille from (7, 6)
  to (w-7, 35) pt; piping (6, 49) to (w-6, 50.4); panel (7, 52) to (w-7, h-6). Linear albedos: tolex (0.013, 0.013,
  0.0145), grille (0.100, 0.108, 0.125), panel (0.014, 0.0148, 0.0165), piping (0.78, 0.72, 0.58). Each map repeats a
  whole number of times across the 128 pt tile (tolex 1, grille 2, panel 1), so the middle wraps.
- **Slices** (`slice.py`): the key's remaining left-right change is taken out of the tile as a ramp (and out of the
  right cap's first columns), so the tile meets itself and both caps.
- As rendered (sRGB, mean): tolex about (43, 45, 48), grille (89, 97, 106), panel (30, 32, 35). The inks in
  `silver.rs::inks` are checked against these by `the_inks_read_on_the_body`.

## Licences

- MOSS-Image (Comfy-Org/MOSS-Image): Apache-2.0; the images it made are ours. Text encoder Qwen3.5 (Apache-2.0), the
  FLUX.2 VAE (Apache-2.0). ComfyUI (GPL-3.0) and Blender (GPL) are tools only; nothing of theirs ships.
- Poly Haven `studio_small_02` HDRI: CC0 (`C:\Users\arpan\Desktop\new projects\art-tools\polyhaven\LICENSE.txt`).
- The model and the renders: ours (MIT, like the project). No logos, no brand names, no traced faceplates.
