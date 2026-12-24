"""Rapid song switching (P54.41 (2)): N opens across the real library, in drive mode.

  python switch_songs.py [--n 200] [--seed 41] [--out switch.json]

Targets come from the scratch data folder's library index (read-only on the songs): one-song psarcs, songs of the
multi-song packs (songs.psarc, the RS1 packs), feedpaks, CDLC (CustomsForge names), the low and custom tunings,
capo songs, and bass parts (the part switched with A once open). Each open: back to the library, type the title,
Enter; then wait 0.3-4 s (some switches land while the song is still loading), sometimes switch part, view or
pause. Memory / handles / threads sampled every 10 opens; every open is matched against the log's "opened" /
"Couldn't open" lines (D650). Pass: no panic, the app alive, every target either opened or said why not.
"""
import argparse
import json
import os
import random
import re
import sys
import time

sys.path.insert(0, os.path.dirname(__file__))
from qd import DATA, App, panics  # noqa: E402


def targets(n, seed):
    songs = json.load(open(os.path.join(DATA, ".quickrs-cache", "library.json"), encoding="utf-8"))["songs"]
    songs = [s for s in songs if not s["error"] and s["title"]]
    r = random.Random(seed)
    base = lambda s: os.path.basename(s["path"]).lower()
    cats = {
        "pack": [s for s in songs if s["song_key"]],
        "feedpak": [s for s in songs if s["format"] == "feedpak"],
        "cdlc": [s for s in songs if "_v" in base(s) and s["format"] == "psarc"],
        "low/custom tuning": [s for s in songs if any(a["tuning"] in ("Custom", "Drop A", "Drop B", "B Standard",
                                                                       "Drop Bb", "F Standard")
                                                      for a in s["arrangements"])],
        "bass": [s for s in songs if any(a["key"].startswith("bass") for a in s["arrangements"])],
        "psarc": [s for s in songs if s["format"] == "psarc" and not s["song_key"]],
    }
    out = []
    names = list(cats)
    for i in range(n):
        c = names[i % len(names)]
        s = r.choice(cats[c])
        out.append((c, s["title"], s["artist"]))
    # capo songs (not in the index): known ones
    for k, t in enumerate(["The Scientist", "Here Comes the Sun", "Wonderwall"]):
        out[k * 7 + 3] = ("capo", t, "")
    return out, {k: len(v) for k, v in cats.items()}


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--n", type=int, default=200)
    ap.add_argument("--seed", type=int, default=41)
    ap.add_argument("--out", default="switch.json")
    a = ap.parse_args()
    tg, sizes = targets(a.n, a.seed)
    r = random.Random(a.seed + 1)
    app = App(args=["--size", "1600x900"], frames=None)
    rows, samples = [], []
    try:
        app.wait_log(r"library ready at", 300)
        time.sleep(3)
        samples.append(("start", app.sample()))
        app.cmd("key L")
        time.sleep(1)
        for i, (cat, title, artist) in enumerate(tg):
            t0 = time.time()
            q = re.sub(r"[^\w ]+", " ", title).strip()[:40]
            app.cmd("key Escape")  # player -> library (or clears the query)
            app.cmd("key Escape")  # clears the query, or library -> Home
            app.cmd("key L")  # Home -> library (nothing in the library)
            app.cmd("text " + q)
            time.sleep(0.35)
            app.cmd("key Enter")
            wait = r.choice([0.3, 0.8, 1.5, 2.5, 4.0])
            time.sleep(wait)
            extra = ""
            if cat == "bass":
                app.cmd("key A")
                extra = "part"
            elif i % 9 == 4:
                app.cmd("key V")
                extra = "view"
            elif i % 11 == 6:
                app.cmd("key Space")
                extra = "pause"
            rows.append(dict(i=i, cat=cat, title=title, wait=wait, extra=extra, secs=round(time.time() - t0, 2)))
            if i % 10 == 9:
                samples.append((i + 1, app.sample()))
                print(i + 1, samples[-1][1], flush=True)
            if i in (0, 50, 120, a.n - 1):
                app.cmd(f"shot switch_{i}")
        time.sleep(5)
        samples.append(("end", app.sample()))
        log = app.logtext()
        alive = app.alive()
    finally:
        app.close()
    opened = re.findall(r"  opened (.+) \((\w+)\) in (\d+) ms", log)
    failed = re.findall(r"Couldn't open ([^:]+): (.+)", log)
    ms = sorted(int(x[2]) for x in opened)
    summary = dict(n=a.n, category_sizes=sizes, alive=alive, opened=len(opened), failed=len(failed),
                   failures=failed[:20], open_ms_median=ms[len(ms) // 2] if ms else None,
                   open_ms_p95=ms[int(len(ms) * 0.95)] if ms else None, open_ms_max=ms[-1] if ms else None,
                   panics=panics(log), mem_start=samples[0][1], mem_end=samples[-1][1],
                   parts_opened=sorted(set(p for _, p, _ in opened)))
    json.dump(dict(summary=summary, rows=rows, samples=samples, opened=opened), open(a.out, "w", encoding="utf-8"), indent=1,
              ensure_ascii=False)
    print(json.dumps(summary, indent=1, ensure_ascii=False))


if __name__ == "__main__":
    main()
