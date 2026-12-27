"""UI churn (P54.41 (3)), in drive mode, a song playing.

  python churn.py [--rounds 6] [--song "The Scientist"]

Each round: 120 resizes in a row (one a frame, 640x400 .. 2560x1440, random), each theme, text sizes 50..300,
full screen on / off (F11), tab / highway (V), the full-screen tab with its dock (F) and its panels folded and
unfolded (clicks on the dock's pills and fold handles where the shot puts them), compact rows (C), lyrics (Y), the
settings sheet (F2) at each size, the amp room (A) and back, the device pulled out and plugged back in. Between
rounds: memory, handles, threads, GPU memory. Frame times from QUICKRS_FRAMES=all. Pass: no panic, alive, GPU
and private memory flat across rounds (a texture leak grows them), the worst frame reported.
"""
import argparse
import json
import os
import random
import sys
import time

sys.path.insert(0, os.path.dirname(__file__))
from qd import App, panics, stats  # noqa: E402

SIZES = [(640, 400), (800, 500), (980, 574), (1280, 720), (1366, 768), (1600, 900), (1920, 1080), (2560, 1440),
         (700, 1200), (1200, 700)]


def dock(app, r, w, h, k):
    app.cmd("key F")
    app.cmd("wait 400")
    app.cmd(f"size {w} {h}")
    app.cmd("wait 300")
    for _ in range(12):
        x = r.randint(int(w * 0.70), w - 10)
        y = r.randint(int(h * 0.05), h - 10)
        app.cmd(f"click {x} {y}")
        app.cmd("wait 120")
    app.cmd(f"shot churn_dock_{k}")
    app.cmd("key Escape")  # out of the full-screen tab
    app.cmd("wait 300")


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--rounds", type=int, default=6)
    ap.add_argument("--song", default="The Scientist")
    ap.add_argument("--out", default="churn.json")
    ap.add_argument("--parts", default="resize,theme,text,keys,dock,settings,device",
                    help="which steps each round runs (to find which one grows memory)")
    a = ap.parse_args()
    on = set(a.parts.split(","))
    r = random.Random(41)
    app = App(args=["--size", "1600x900", "--play", a.song], frames="all")
    rounds = []
    try:
        app.wait_log(r"library ready at", 300)
        time.sleep(8)
        base = dict(app.sample(), gpu=app.gpu_mb())
        rounds.append(("start", base))
        print("start", base, flush=True)
        for k in range(a.rounds):
            mark = app.mark()
            t0 = time.time()
            # resize every frame
            for _ in range(120 if "resize" in on else 0):
                app.cmd(f"size {r.randint(640, 2560)} {r.randint(400, 1440)}", timeout=60)
            for theme in ("graphite", "black", "daylight", "midnight") if "theme" in on else ():
                app.cmd(f"theme {theme}")
                app.cmd("wait 150")
            for ts in (50, 75, 125, 150, 200, 300, 100) if "text" in on else ():
                app.cmd(f"textsize {ts}")
                app.cmd("wait 120")
            for key in ("F11", "V", "F", "C", "Y", "F", "V", "F", "F", "F11", "C", "Y") if "keys" in on else ():
                app.cmd(f"key {key}")
                app.cmd("wait 250")
            # the full-screen dock: fold / unfold its panels by clicking around its corner (where it stacks)
            w, h = SIZES[k % len(SIZES)]
            if "dock" in on:
                dock(app, r, w, h, k)
            if "settings" in on:
                for w2, h2 in SIZES:
                    app.cmd(f"size {w2} {h2}")
                    app.cmd("key F2")
                    app.cmd("wait 200")
                    app.cmd("key Escape")
                    app.cmd("wait 100")
            if "device" in on:
                app.cmd("unplug")
                app.cmd("wait 1500")
                app.cmd("replug")
                app.cmd("wait 2000")
            app.cmd("size 1600 900")
            app.cmd("wait 1000")
            app.cmd(f"shot churn_{k}")
            ui, gap = app.frames_since(mark)
            s = dict(app.sample(), gpu=app.gpu_mb(), secs=round(time.time() - t0, 1), frames=len(ui),
                     ui=stats(ui), gap=stats(gap))
            rounds.append((k, s))
            print(k, json.dumps(s), flush=True)
        log = app.logtext()
        alive = app.alive()
    finally:
        app.close()
    first, last = rounds[1][1], rounds[-1][1]
    summary = dict(rounds=a.rounds, alive=alive, panics=panics(log),
                   priv_round1=first["priv"], priv_last=last["priv"], gpu_round1=first["gpu"], gpu_last=last["gpu"],
                   handles_round1=first["handles"], handles_last=last["handles"],
                   threads_round1=first["threads"], threads_last=last["threads"],
                   worst_ui_ms=max(s["ui"].get("max", 0) for _, s in rounds[1:]),
                   worst_gap_ms=max(s["gap"].get("max", 0) for _, s in rounds[1:]),
                   p95_ui_ms=[s["ui"].get("p95") for _, s in rounds[1:]])
    json.dump(dict(summary=summary, rounds=rounds), open(a.out, "w"), indent=1)
    print(json.dumps(summary, indent=1))


if __name__ == "__main__":
    main()
