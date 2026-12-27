"""Pictures of the amp room's page in every state, at the gate's sizes, with one command (P63.5).

    python tools/roomshots.py --data RT/page-used/data --out OUT                  # every state
    python tools/roomshots.py --data RT/page-new/data --out OUT --states ready,empty --sizes 1600x900

States: ready, empty, changed, eight, noguitar, silent, mine (with "Earlier"), bass, piece, gear, songs, compare, more, make,
keys, save, hover, takes, loop, delete, none (Mine as the data has it), recording, paused; and the piece and gear ones
listed in room/page/shots.rs. "Small" is a size: 980x574. The pictures are OUT/<size>/96_page_<state>.png.

It runs its own copy of the app without sound (--screenshots), on a copy of the folder that is given: what the pictures put in
it is gone afterwards. Never give it your own data.
"""
import argparse
import os
import subprocess
import shutil
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SIZES = "1600x900,1280x720,980x574"


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("--data", required=True, help="the data folder (QUICKRS_DATA): a test one, never your own")
    p.add_argument("--states", default="", help="some of the states, comma-separated (all)")
    p.add_argument("--sizes", default=SIZES)
    p.add_argument("--out", required=True)
    p.add_argument("--exe", default=str(Path(os.environ.get("CARGO_TARGET_DIR") or ROOT / "target") / "fast" / "quickrs.exe"))
    a = p.parse_args()
    if not (Path(a.data) / "config.json").exists():
        sys.exit(f"no config.json in {a.data}")
    names = [f"96_page_{s.strip()}" for s in a.states.split(",") if s.strip()]
    bad = 0
    tmp = Path(tempfile.mkdtemp(prefix="qrs-roomshots-"))
    for size in a.sizes.split(","):
        out = Path(a.out) / size
        out.mkdir(parents=True, exist_ok=True)
        data = tmp / size
        shutil.copytree(a.data, data)
        env = dict(os.environ, QUICKRS_DATA=str(data), QUICKRS_SHOTS=",".join(names) or "96_page_")
        r = subprocess.run([a.exe, "--screenshots", str(out), "--size", size], env=env, capture_output=True, timeout=900)
        n = len(list(out.glob("96_page_*.png")))
        print(f"{size}: {n} picture(s) in {out}" + (f" (exit {r.returncode})" if r.returncode else ""))
        if r.returncode:
            print(r.stderr.decode(errors="replace")[-1500:], file=sys.stderr)
            bad = 1
    shutil.rmtree(tmp, ignore_errors=True)
    sys.exit(bad)


if __name__ == "__main__":
    main()
