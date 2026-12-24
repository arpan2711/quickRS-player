"""Make the first-time setup's pictures (assets/setup/*.webp, P23.14; lossless WebP since P54.4) from the app's own screenshots.

    python tools/setup-shots.py [--exe target/share/dist/quickrs.exe] [--scratch C:/quickRS-shots] [--keep]

Use the shared build (`cargo build --profile dist -p qrs-app --no-default-features --target-dir target/share`): no
brand names, no MG-300. It makes a scratch data folder (never your own: QUICKRS_DATA points at it) whose library is
the synthetic test feedpaks, with neutral folders for songs and recordings and RS's dlc folders left out, runs
`quickrs --screenshots` there with the stand-in guitar named "Rocksmith Guitar Adapter", crops what each page is
about, and saves the crops small (an adaptive palette). Look at every picture after making them.
"""

import argparse
import json
import os
import shutil
import subprocess
import sys
from pathlib import Path

from PIL import Image

ROOT = Path(__file__).resolve().parent.parent
FIXTURES = ROOT / "crates/qrs-formats/tests/fixtures/feedpak"
OUT = ROOT / "assets/setup"

# (picture, shot, theme, crop box at 1440 x 900, width it's saved at)
CROPS = [
    # the guitar setup's level check, a meter and its verdict in words (Settings > Sound's guitar setup, step 4; P54.8:
    # the calibration's dB sliders before, which the beginner's report found off-putting)
    ("guitar", "95c_setup_level", "graphite", (386, 237, 1310, 469), 620),
    # (and in Daylight: a light app shows light pictures, owner 2026-12-05)
    ("guitar-daylight", "95c_setup_level", "daylight", (386, 237, 1310, 469), 620),
    # Settings > Timing > Reduce delay (P35.4; under Calibrate timing since P54.5): Low-latency output (its TURBO
    # badge), the buffer, the latency chip
    ("latency", "20d_settings_low_latency", "graphite", (386, 388, 1310, 562), 620),
    ("latency-daylight", "20d_settings_low_latency", "daylight", (386, 388, 1310, 562), 620),
    # the note widget on its own
    ("widget", "41_note_widget", "graphite", (667, 120, 1400, 320), 620),
    ("widget-daylight", "41_note_widget", "daylight", (667, 120, 1400, 320), 620),
    # Settings > Library's song folders (the keys' "looked in" line, with this PC's paths, left out)
    ("folders", "91_settings_library_folders", "graphite", (386, 130, 1166, 400), 600),
    ("folders-daylight", "91_settings_library_folders", "daylight", (386, 130, 1166, 400), 600),
    # the amp room as one screen (P37.1, P38.1): the chain and the open unit
    ("room", "94_room", "graphite", (20, 85, 1420, 590), 620),
    ("room-daylight", "94_room", "daylight", (20, 85, 1420, 590), 620),
    # each theme: the sidebar and Home's first card
    ("theme-midnight", "00_home", "midnight", (28, 25, 700, 470), 400),
    ("theme-graphite", "00_home", "graphite", (28, 25, 700, 470), 400),
    ("theme-daylight", "00_home", "daylight", (28, 25, 700, 470), 400),
]
BOXES = {c[0]: c[3] for c in CROPS}


def scratch_data(scratch: Path) -> Path:
    data = scratch / "quickRS Data"
    music = scratch / "Music"
    songs = music / "quickRS Songs"
    for d in (data, songs, music / "quickRS Recordings", music / "quickRS Takes"):
        d.mkdir(parents=True, exist_ok=True)
    for pack in FIXTURES.glob("*.feedpak"):
        dst = songs / pack.name
        if not dst.exists():
            shutil.copytree(pack, dst)
    removed = []
    for dlc in (r"Y:\Rocksmith 2014 Edition - Remastered\dlc",
                r"C:\Program Files (x86)\Steam\steamapps\common\Rocksmith2014\dlc"):
        removed += [dlc, str(Path(dlc).parent / "feedpak")]
    cfg = {
        "library_dirs": [str(songs)],
        "library_dirs_removed": removed,
        # (on, as a new user has it: the songs page's picture shows the switch on, P54.39d; RS's dlc folders
        # themselves stay out through library_dirs_removed)
        "search_rocksmith_dlc": True,
        "recordings_dir": str(music / "quickRS Recordings"),
        "takes_dir": str(music / "quickRS Takes"),
        "first_setup": "done",
    }
    (data / "config.json").write_text(json.dumps(cfg, indent=2), encoding="utf-8")
    return data


def shoot(exe: Path, data: Path, out: Path, theme: str, names):
    env = dict(os.environ)
    env.update({
        "QUICKRS_DATA": str(data),
        "QUICKRS_SHOT_DEVICE": "Rocksmith Guitar Adapter",
        "QUICKRS_SHOTS": ",".join(names),
        # (RS found, its dlc folder kept out of the list: the dlc switch reads "on: RS's own songs folder too")
        "QUICKRS_SHOT_RS_DLC": str(data.parent / "RS" / "dlc"),
    })
    out.mkdir(parents=True, exist_ok=True)
    # (nothing played yet: Home's first card is its welcome, not a test song's red cover)
    for f in ("userdata.json", "userdata.json.bak"):
        (data / f).unlink(missing_ok=True)
    subprocess.run([str(exe), "--screenshots", str(out), "--size", "1440x900", "--theme", theme],
                   env=env, check=True, timeout=900)


def save_small(img: Image.Image, width: int, path: Path):
    if img.width > width:
        img = img.resize((width, round(img.height * width / img.width)), Image.LANCZOS)
    img.convert("RGB").quantize(colors=128, method=Image.MEDIANCUT, dither=Image.NONE).save(path, optimize=True)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--exe", default=str(ROOT / "target/share/dist/quickrs.exe"))
    ap.add_argument("--scratch", default=r"C:\quickRS-shots")
    ap.add_argument("--keep", action="store_true", help="keep the scratch folder")
    ap.add_argument("--only-shots", action="store_true", help="take the screenshots, crop nothing")
    ap.add_argument("--only", help="make only these pictures (comma-separated names, e.g. room-daylight)")
    a = ap.parse_args()
    scratch = Path(a.scratch)
    data = scratch_data(scratch)
    crops = [c for c in CROPS if not a.only or c[0] in a.only.split(",")]
    shots = scratch / "shots"
    for theme in sorted({c[2] for c in crops}):
        names = sorted({c[1] for c in crops if c[2] == theme})
        shoot(Path(a.exe), data, shots / theme, theme, names)
    if a.only_shots:
        print(f"shots in {shots}")
        return
    OUT.mkdir(parents=True, exist_ok=True)
    total = 0
    for pic, shot, theme, _, width in crops:
        src = shots / theme / f"{shot}.png"
        img = Image.open(src)
        box = BOXES.get(pic)
        if box:
            img = img.crop(box)
        png = OUT / f"{pic}.png"
        save_small(img, width, png)
        # embedded as lossless WebP (P54.4): the same pixels, smaller
        dst = png.with_suffix(".webp")
        Image.open(png).convert("RGB").save(dst, lossless=True, quality=100, method=6, exact=True)
        png.unlink()
        total += dst.stat().st_size
        print(f"{dst.name}: {Image.open(dst).size} {dst.stat().st_size // 1024} KB")
    print(f"{total // 1024} KB in all")
    if not a.keep:
        shutil.rmtree(scratch, ignore_errors=True)


if __name__ == "__main__":
    sys.exit(main())
