"""Long play (P54.41 (1)): one song played for N minutes in one player session (Home every few minutes restarts it
before it ends), sampling memory, handles, threads, CPU and GPU memory every 30 s, and reading the audio glitch
lines quickrs.log gets once a minute (P54.39f). Leak check: the slope of each series over the second half.

  python long_play.py "The Scientist" 60 [--view tab|highway] [--out run.json] [--restart-every 240]
"""
import argparse
import json
import os
import re
import sys
import time

sys.path.insert(0, os.path.dirname(__file__))
from qd import App, panics  # noqa: E402


def slope(xs, ys):
    n = len(xs)
    if n < 3:
        return 0.0
    mx, my = sum(xs) / n, sum(ys) / n
    d = sum((x - mx) ** 2 for x in xs)
    return sum((x - mx) * (y - my) for x, y in zip(xs, ys)) / d if d else 0.0


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("song")
    ap.add_argument("minutes", type=float)
    ap.add_argument("--view", default="tab")
    ap.add_argument("--every", type=float, default=30)
    ap.add_argument("--restart-every", type=float, default=240)
    ap.add_argument("--out", default="long_play.json")
    ap.add_argument("--size", default="1600x900")
    a = ap.parse_args()
    app = App(args=["--size", a.size, "--play", a.song], frames=None)
    rows = []
    try:
        app.wait_log(r"library ready at", 300)
        time.sleep(8)
        if a.view == "highway":
            app.cmd("key V")
        app.cmd("shot long_start")
        t0 = time.time()
        last_restart = t0
        prev = app.sample()
        prev_t = time.time()
        while time.time() - t0 < a.minutes * 60:
            time.sleep(a.every)
            if time.time() - last_restart > a.restart_every:
                app.cmd("key Home")
                last_restart = time.time()
            s = app.sample()
            now = time.time()
            s["t"] = round(now - t0)
            s["cpu_pct"] = round(100 * (s["cpu_s"] - prev["cpu_s"]) / (now - prev_t), 1)
            s["gpu_mb"] = app.gpu_mb()
            g = re.findall(r"audio: (\d+) glitches so far \((\d+) dropouts, (\d+) late callbacks\), worst callback "
                           r"([\d.]+) ms \(buffer ([\d.]+) ms\)", app.logtext())
            s["glitches"] = int(g[-1][0]) if g else 0
            s["worst_cb_ms"] = float(g[-1][3]) if g else None
            prev, prev_t = s, now
            rows.append(s)
            print(json.dumps(s), flush=True)
        app.cmd("shot long_end")
        log = app.logtext()
    finally:
        app.close()
    half = rows[len(rows) // 2:]
    ts = [r["t"] / 3600 for r in half]
    summary = {
        "song": a.song, "minutes": a.minutes, "samples": len(rows),
        "first": rows[0] if rows else None, "last": rows[-1] if rows else None,
        "max_rss": max(r["rss"] for r in rows), "max_priv": max(r["priv"] for r in rows),
        "slope_per_hour_2nd_half": {k: round(slope(ts, [r[k] for r in half]), 2)
                                    for k in ("rss", "priv", "handles", "threads")},
        "cpu_pct_median": sorted(r["cpu_pct"] for r in rows)[len(rows) // 2],
        "glitches": rows[-1]["glitches"] if rows else None,
        "panics": panics(log),
        "glitch_lines": [l for l in log.splitlines() if "glitches so far" in l],
    }
    json.dump({"summary": summary, "rows": rows}, open(a.out, "w", encoding="utf-8"), indent=1)
    print(json.dumps(summary, indent=1))


if __name__ == "__main__":
    main()
