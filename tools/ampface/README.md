# tools/ampface: the generic amp face's body (P55.1, D530)

The art behind the "grille head", the face of every block without a designed one (NAM amp and pedal captures, IRs,
undrawn pedals with switches; `crates/qrs-app/src/pedalfaces/silver.rs`). Direction D of the art lead's study
(`../quickRS-reviews-2026-12-05/round3/amp-faces/amp-faces-concepts.md`): charcoal tolex, a slate grille band the name
badge sits on, a cream piping line, a black control panel. Only the body is art; the badge, print, lamp, knobs and the
NAM / IR mark are drawn live.

No longer shipped since P61: the unit is a studio rack piece drawn in `pedalfaces/silver.rs` (R2-art, redraw 2); the
three-slice art is in git at 275390c3 and the recipe below still makes it.

It was shipped as `assets/ampface/grille_{124,176}_{l,m,r}.webp` (left cap 32 pt, middle tile 128 pt, right cap 32 pt; 124 pt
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

## The studio rack faces (P57.27)

The Needle Comp (`studio_comp`), the Console EQ (`studio_eq`, the studio parametric) and the Plate 140 (`plate`) were
brushed or hammered light metal drawn in code; the owner found them lame next to the grille head. Each is now a
rendered faceplate in the same light and the same dark set as the grille head, a distinct piece of studio gear (no
maker's names, logos or traced panels):

- **Needle Comp**: black-graphite anodised aluminium with fine horizontal brushing, a darker inset meter bridge, the
  gain-reduction meter in a raised bezel (cream card lit from behind, a black hood over the pivot, glass), a brass
  inlaid rule under the name, a machined well under every knob, the LED and the toggle.
- **Console EQ**: slate-blue wrinkle-finish steel with four recessed graphite band inserts, each with a raised enamel
  colour bar (brown, blue, green, red) and wells for its two knobs; a square well for the IN key; a brass rule.
- **Plate 140** (3U): deep green hammertone; a window onto the steel plate on its springs, with the red driver and two
  pickups, under glass; the decay meter; cream chickenhead knobs in their wells.

Common: the rack ears with slotted holes, chrome pan-head screws and washers, the rack rail behind the slots.

Shipped: `assets/ampface/rack_{comp,eq,plate}.webp`, the whole plate at 2 px a mockup unit (2126 x 387, 2126 x 387,
2126 x 583), lossy WebP quality 95 with a lossless alpha plane (`rack_out.py`; about 0.30 MB for the three against
1.83 MB lossless, mean error about one level). The app (`pedalfaces/racks.rs`) resizes the plate to the pixels it
covers (`Cv::picture`, Catmull-Rom) under the knob bodies and scales, which stay drawn in code; the print, pointers,
needle, LEDs and keys are live. The coordinates in `blender_rack.py` are the faces' own (`racks.rs` mockup units), so
a control moved there must move in both.

| Step | Command (from the repo root) | Time |
|---|---|---|
| 1. Material samples | `...python -I tools\ampface\gen.py tools\ampface\jobs_racks.json` | ~2.5 min each |
| 2. Maps | `...python -I tools\ampface\prep.py` | seconds |
| 3. Renders | `blender.exe -b -P tools\ampface\blender_rack.py -- "{\"unit\": \"comp\", \"scale\": 2, \"samples\": 128}"`, then `eq`, `plate` | ~2-4 min each |
| 4. WebP | `...python -I tools\ampface\rack_out.py` | seconds |

Recipe:

- **Prompts and seeds** (`jobs_racks.json`, 1536 x 1536, same workflow and negative prompt as above): `anod` seed 41003
  (the grille head's panel prompt), `crinkle` 41021, `hammer` 41033 (41031's prompt gave a regular golf-ball dimple;
  41033 asks for irregular mottled cells), `steel` 41041, `card` 41051.
- **Maps** (`prep.py`, spread std / mean): anod 0.07, crinkle 0.18, hammer 0.09, steel 0.08, card 0.025.
- **Scene** (`blender_rack.py`): 1 BU = 100 mockup units, the plate 0.08 BU thick with a 0.012 bevel, every recess a
  boolean (exact) under an angle-limited bevel. The grille head's light (`studio_small_02` at 0.7, the 40 x 3 BU key
  strip, AgX Medium High Contrast) at exposure -1.2, render seed 5577, 128 samples, denoised. Linear albedos at the
  map's mean: anod (0.045, 0.047, 0.052) roughness 0.42 metallic 0.35; the darker anod for bridges and inserts
  (0.022, 0.023, 0.026); crinkle (0.040, 0.048, 0.064) r 0.62; hammer (0.030, 0.065, 0.042) r 0.4 m 0.35; steel
  (0.50, 0.51, 0.53) r 0.42 m 0.55; card (0.88, 0.62, 0.28) r 0.7 emitting its own colour at 1.3 (backlit). Map
  periods (mockup units): anod 380, crinkle 260, hammer 200, steel 200, card 300.
- **Print** (`racks.rs`): PRINT 0xe8e3d8 on the plates, SMALL 0xbab4a6, SCALE 0xc9c3b6 for the dial scales, BRASS
  0xc9a46a for the maker's line, CARD_INK 0x1d1a14 on the meter cards; `the_print_reads_on_the_rendered_plates`
  checks them against the renders (4.5:1 for print, 3:1 for small print and scales, 7:1 on the cards).

## P57.30: the second pass on the rack faces

The owner and the QA still found the Needle Comp's bright petal knobs and thin strip lame, the Plate 140's mottle read as
camouflage and the Console EQ as light plain metal. Changes (same pipeline, no new MOSS-Image samples):

- **Needle Comp and Console EQ are 3U now** (1063 x 291.4, like the Plate 140): every face is taller in the room, the
  board and the Rig tile (the faces' sizes follow the spec; nothing changed outside `pedalfaces/`).
- **Needle Comp**: the meter is the hero (316 x 186 card on a dark bridge 330-706), the knobs are rendered into the plate
  (`knob()` in `blender_rack.py`: a satin aluminium skirt, a fluted black cap with a rounded edge; `Ks::Baked` in the app
  draws only the white pointer). The ratio is four square keys in a tray (4, 8, 12, 20; rendered dark caps, the nearest to
  the ratio lit amber live). In data it is still the continuous Ratio knob over the key tray (drag or wheel it; D101).
  Power lamp and IN/OUT toggle under the keys.
- **Console EQ**: charcoal crinkle (`charcoal`: the crinkle map at tone (0.020, 0.021, 0.023)), each band a column like a
  console channel strip: name and enamel colour bar, GAIN (r 34) over FREQ (r 24), an engraved rule between. The IN key is
  dark with its print lit green when in.
- **Plate 140**: the hammertone 3x finer and under a clear coat: `hammer` tone (0.020, 0.050, 0.034), roughness 0.36,
  metallic 0.4, bump 0.28, period 64 units (was 200), coat 0.5 (`mat(..., coat=)`). Print 10-13 units, TIME by its knob.
- Coordinates shared with `racks.rs`: `KNOBS_COMP`, `MX/MY/MW/MH` (the meter), `RATIO_KEYS`, `EQ_GAIN_Y` / `EQ_FREQ_Y`.
- Renders: `blender.exe -b -P tools\ampface\blender_rack.py -- "{\"unit\": \"comp\", \"scale\": 2, \"samples\": 128}"` (and `eq`,
  `plate`), about 2-3 min each; then `rack_out.py`. Shipped 2126 x 583 each, lossy WebP q95: about 0.31 MB for the three.
- Small sizes: rack specs set `drop_small`, so a label that would be blown up past 0.75 of the print floor is left off,
  and the racks' small print, scales and meter numbers are drawn only where they read (`shown()` in `racks.rs`); at the
  Rig tile's size a face keeps its name, its meter and the needle.

## Licences

- MOSS-Image (Comfy-Org/MOSS-Image): Apache-2.0; the images it made are ours. Text encoder Qwen3.5 (Apache-2.0), the
  FLUX.2 VAE (Apache-2.0). ComfyUI (GPL-3.0) and Blender (GPL) are tools only; nothing of theirs ships.
- Poly Haven `studio_small_02` HDRI: CC0 (`C:\Users\arpan\Desktop\new projects\art-tools\polyhaven\LICENSE.txt`).
- The models and the renders (the grille head and the three rack faces): ours (MIT, like the project). No logos, no
  brand names, no traced faceplates.
