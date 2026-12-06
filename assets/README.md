# Assets

| Folder | From | Licence |
|---|---|---|
| `fonts/` | Manrope (bundled by the Python app) | SIL OFL, `fonts/OFL.txt` |
| `fonts/` (logos, P21) | Damion, Kaushan Script, Archivo Black, Bebas Neue, Cinzel, Michroma, Righteous (Google Fonts) | SIL OFL 1.1 each, `fonts/pedal-fonts-OFL.txt` (their copyright lines, from each font's name table, and the licence) |
| `icons/` | `../rocksmith-player/assets` (app icon, `.icns`, pick images, `options/` icon explorations; `tools/make_icon.py` draws them) | MIT (this project) |
| `ampface/` | the generic amp face's body (P55.1, D530): the "grille head", three slices at 124 and 176 pt tall, 4 px a point (626 KB); a Blender render of our own model with MOSS-Image material maps (Comfy-Org/MOSS-Image, Apache-2.0; outputs ours) and Poly Haven's `studio_small_02` HDRI (CC0); made by `tools/ampface` (README: prompts, seeds, scene, licences) | MIT (this project) |
| `highway/` | the highway skin (P30.8): stage plates made with MOSS-Image (ComfyUI, Comfy-Org/MOSS-Image, Apache-2.0); note atlases and the amp stack rendered in Blender from our own models with Poly Haven textures (CC0); made by the research folder's `tools/` (gen.py, blender_highway.py, pack_assets.py) | MIT (this project) |
| `wem/` | ww2ogg's packed aoTuV 6.03 codebooks (via `../rs-open-format`) | BSD-3, `wem/LICENSE-ww2ogg.txt` |
| `setup/` | crops of quickRS's own screenshots (shared build, scratch data, synthetic test feedpaks), made by `tools/setup-shots.py` for the first-time setup (P23.14) | MIT (this project) |

Sprites (hall, highway, knobs, setup, transport, the sidebar picks) are lossless WebP since P54.4 (D210): the same
pixels as the PNGs that were rendered, 43% smaller. Render new art as PNG and run `python tools/png2webp.py <files>`
(checks the pixels, then deletes the PNG). The music font is `fonts/quickRS-Music.otf`, Bravura cut to the staff's
glyphs and renamed (D211; `tools/music_font.py`). The window and Linux icon is `icons/rsplay-256.png`;
`icons/rsplay.png` (1024 px) is the master it, the .ico and the .icns are made from (`tools/make_icon.py`).
