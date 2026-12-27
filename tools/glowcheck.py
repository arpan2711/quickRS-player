"""What the Score card's molten glass costs a frame (P62.8): the same song played with no streak and at full heat (200),
in the window and in both full screens. About 25 s each; a quiet machine, a build with the `shots` feature.

  python tools/glowcheck.py --exe target/fast/quickrs.exe [--size 1920x1080] [--shots]
"""
import argparse
import os
import time
from pathlib import Path

import perfcheck as pc


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--exe", required=True)
    ap.add_argument("--data", default=str(pc.ROOT.parent / "quickRS-testlib" / "data"))
    ap.add_argument("--work", default=str(Path(os.environ.get("TEMP", ".")) / "qrs-glow"))
    ap.add_argument("--size", default="1920x1080")
    ap.add_argument("--song", default="Reptilia")
    ap.add_argument("--shots", action="store_true")
    a = ap.parse_args()
    a.widget = False
    out = {}
    for streak in (0, 200):
        os.environ["QUICKRS_SHOT_STREAK"] = str(streak)
        r = pc.Run(a, a.size)
        try:
            r.ready()
            for _ in range(8):
                r.cmd(f"pixels {a.size.replace('x', ' ')}", "wait 300")
                r.take("size")
                if r.scenes.pop("size")["window"] == a.size:
                    break
            pc.open_song(r, a.song)
            r.want(True)
            for name, keys in (("tab", []), ("tab_full", ["key F"]), ("highway_full", ["key V"])):
                r.cmd(*keys, "wait 1200")
                r.drop()
                r.cmd("wait 5000")
                r.take(name)
                if a.shots:
                    r.cmd(f"shot glow_{name}_{streak}")
        finally:
            r.app.p.kill()
            time.sleep(1)
        out[streak] = r.scenes
    for name in ("tab", "tab_full", "highway_full"):
        for streak in (0, 200):
            s = out[streak][name]
            print(f"{name:13} streak {streak:3}: ui {s['ui_p50']:.2f} / {s['ui_p95']:.2f}, cpu {s['cpu_p50']:.2f} / "
                  f"{s['cpu_p95']:.2f} / p99 {s['cpu_p99']:.2f} / worst {s['cpu_max']:.2f} ms, frames {s['frames']}, "
                  f"apart {s['gap_p50']:.2f} / p99 {s['gap_p99']:.2f}")


if __name__ == "__main__":
    main()
