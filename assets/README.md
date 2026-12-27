# Assets

| Folder | From | Licence |
|---|---|---|
| `fonts/` | Manrope (bundled by the Python app) | SIL OFL, `fonts/OFL.txt` |
| `fonts/` (logos, P21) | Damion, Kaushan Script, Archivo Black, Bebas Neue, Cinzel, Michroma, Righteous (Google Fonts) | SIL OFL 1.1 each, `fonts/pedal-fonts-OFL.txt` (their copyright lines, from each font's name table, and the licence) |
| `fonts/` (the amp room, P63.3) | Barlow Semi Condensed SemiBold, IBM Plex Mono Medium (unchanged files) | SIL OFL 1.1 each, `fonts/room-fonts-OFL.txt` |
| `room/` | the amp room (P63.3, 76 KB, lossy WebP): the panelled wall with its lamps down and one picture a lamp (`wall*.webp`), the knob, jack, windows and fader; Blender renders of our own models, tone and cuts by the art folder's `amp-room/art/G` (wall) and `art/D`, `art/B` (parts) | MIT (this project) |
| `icons/` | `../rocksmith-player/assets` (app icon, `.icns`, pick images, `options/` icon explorations; `tools/make_icon.py` draws them) | MIT (this project) |
| `ampface/` | the generic amp face's body (P55.1, D530): the "grille head", three slices at 124 and 176 pt tall, 4 px a point (626 KB); the studio rack faces' plates (P57.27): `rack_{comp,eq,plate}.webp`, whole faceplates at 2 px a mockup unit, lossy WebP q95 (300 KB); a Blender render of our own model with MOSS-Image material maps (Comfy-Org/MOSS-Image, Apache-2.0; outputs ours) and Poly Haven's `studio_small_02` HDRI (CC0); made by `tools/ampface` (README: prompts, seeds, scenes, licences) | MIT (this project) |
| `highway/` | the highway skin (P30.8): stage plates made with MOSS-Image (ComfyUI, Comfy-Org/MOSS-Image, Apache-2.0); note atlases and the amp stack rendered in Blender from our own models with Poly Haven textures (CC0); made by the research folder's `tools/` (gen.py, blender_highway.py, pack_assets.py) | MIT (this project) |
| `melt/` | the Score card's melt (P62.8, D1104): one picture at three heats, dark and Daylight, 1024 x 591 (the top 112 rows mirror the picture, for the texture's wrap), lossy WebP (138 KB); MOSS-Image (Apache-2.0; outputs ours) and Blender lit by Poly Haven's `studio_small_02` (CC0) | MIT (this project) |
| `wem/` | ww2ogg's packed aoTuV 6.03 codebooks (via `../rs-open-format`) | BSD-3, `wem/LICENSE-ww2ogg.txt` |
| `setup/` | crops of quickRS's own screenshots (shared build, scratch data, synthetic test feedpaks), made by `tools/setup-shots.py` for the first-time setup (P23.14) | MIT (this project) |

Sprites (hall, highway, knobs, setup, transport, the sidebar picks) are lossless WebP since P54.4 (D210): the same
pixels as the PNGs that were rendered, 43% smaller. Render new art as PNG and run `python tools/png2webp.py <files>`
(checks the pixels, then deletes the PNG). The rack faces' whole plates are the one lossy exception (`tools/ampface/rack_out.py`). The music font is `fonts/quickRS-Music.otf`, Bravura cut to the staff's
glyphs and renamed (D211; `tools/music_font.py`). The window and Linux icon is `icons/rsplay-256.png`;
`icons/rsplay.png` (1024 px) is the master it, the .ico and the .icns are made from (`tools/make_icon.py`).
