"""Frame times, startup, memory and idle use against budgets, in drive mode (the window off-screen, no sound device).

  python tools/perfcheck.py --exe target/fast/quickrs.exe [--sizes 1920x1080,3840x2160] [--opens 20] [--out perf.json]
  python tools/perfcheck.py --exe ... --compare old.json     (and what changed since an earlier run)

Needs a build with the `shots` feature and psutil. Data: a scratch copy of --data (default ../quickRS-testlib/data) in
--work, never the source itself. Each scene's frames are kept in memory by the app (QUICKRS_FRAMES=mem) and written by
drive mode's `perf NAME`: ui = App::ui, cpu = the whole frame's CPU time (UI, tessellation, upload, encoding; not the
wait for vsync). Exit 1 when a budget is broken. Run it on a quiet machine: other builds double the p99s.

own = the CPU the window's own thread used, which other programs hardly change: with --own the frame budgets are judged
on it, for a busy machine (a wait on a lock or the GPU isn't in it, so a pass there isn't the last word). "pieces" are
the parts of a frame that took over 1 ms (perf.rs): clock/own. The idle and paused figures are taken with nobody
playing the stand-in guitar; "ringing" is the same with it, as when a string is left to ring.
"""
import argparse
import csv
import json
import os
import re
import shutil
import subprocess
import sys
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT / "tools" / "stress"))

# scene -> (p95 cpu ms, p99 cpu ms, worst cpu ms). A 144 Hz frame is 6.9 ms, a 60 Hz one 16.7.
STEADY = (4.0, 6.0, 12.0)
FIRST = (12.0, 33.0, 50.0)
BUDGET = {
    "home": STEADY, "library_scroll": STEADY, "search": (6.0, 12.0, 25.0), "open_song": (12.0, 50.0, 100.0),
    "tab_play": STEADY, "hw_first": FIRST, "hw_play": STEADY, "hw_full": STEADY, "setup_first": FIRST,
    "settings_first": FIRST, "settings_again": FIRST, "keys_first": FIRST, "review_first": FIRST, "room_first": FIRST,
    "room": STEADY, "theme": (25.0, 50.0, 100.0), "open_again": (12.0, 50.0, 100.0),
}
LIMITS = {"first_frame_ms": 500, "library_ready_ms": 900, "idle_cpu_pct": 1.5, "paused_cpu_pct": 5.0,
          "play_cpu_pct": 35.0, "rss_start_mb": 260, "rss_after_1_mb": 380, "priv_growth_opens_mb": 80,
          "threads": 40}


def q(xs, p):
    xs = sorted(xs)
    return xs[min(len(xs) - 1, int(p * len(xs)))] if xs else 0.0


def scene(path):
    rows = list(csv.DictReader(open(path, encoding="utf-8")))
    ui = [float(r["ui_ms"]) for r in rows]
    cpu = [float(r["cpu_ms"]) for r in rows if r["cpu_ms"] != "NaN"]
    at = [float(r["at_ms"]) for r in rows]
    gap = [b - a for a, b in zip(at, at[1:])]
    worst = max(range(len(cpu)), key=cpu.__getitem__) if cpu else 0
    # (not in builds before P61.R3)
    own = [float(r["own_ms"]) for r in rows if r.get("own_ms", "NaN") != "NaN"]
    pieces = {}
    for r in rows:
        for bit in filter(None, (r.get("pieces") or "").split("; ")):
            name, ms = bit.rsplit(" ", 1)
            ms, mine = map(float, ms.split("/"))
            n, a, b = pieces.get(name, (0, 0.0, 0.0))
            pieces[name] = (n + 1, max(a, ms), max(b, mine))
    return dict(frames=len(rows), ui_p50=q(ui, .5), ui_p95=q(ui, .95), cpu_p50=q(cpu, .5), cpu_p95=q(cpu, .95),
                cpu_p99=q(cpu, .99), cpu_max=q(cpu, 1), over_6_9=sum(c > 6.94 for c in cpu),
                over_16_7=sum(c > 16.67 for c in cpu), over_50=sum(c > 50 for c in cpu), gap_p50=q(gap, .5),
                gap_p99=q(gap, .99), made=sum(int(r["made"]) for r in rows),
                made_ms=sum(float(r["made_ms"]) for r in rows),
                worst_made_ms=float(rows[worst]["made_ms"]) if rows else 0.0,
                own_p95=q(own, .95) if own else None, own_p99=q(own, .99) if own else None,
                own_max=q(own, 1) if own else None, pieces=pieces)


class Run:
    def __init__(self, a, size, play=None):
        import qd
        work = Path(a.work)
        data = work / "data"
        if data.exists():
            shutil.rmtree(data)
        shutil.copytree(a.data, data)
        c = json.loads((data / "config.json").read_text(encoding="utf-8"))
        c.update(note_widget=a.widget, note_widget_kept=True, note_widget_hint=True)
        (data / "config.json").write_text(json.dumps(c, indent=1), encoding="utf-8")
        os.environ["QRS_DRIVE"] = str(work / "drive")
        qd.EXE, qd.DATA = str(Path(a.exe).resolve()), str(data)
        args = ["--size", size] + (["--play", play] if play else [])
        self.app = qd.App(args=args, frames="mem", data=str(data))
        self.dir = work / "drive"
        self.scenes, self.threads = {}, {}
        self.can_hush = True

    def ready(self):
        t = [int(self.app.wait_log(p, 300).group(1)) for p in (r"first frame at (\d+) ms", r"library ready at (\d+) ms")]
        return t

    def cmd(self, *lines):
        for l in lines:
            self.app.cmd(l)

    def drop(self):
        self.cmd("perf drop")

    def want(self, playing):
        """Space, if the song isn't playing (or is) and should be."""
        self.take("state")
        self.scenes.pop("state")
        if self.playing is not None and self.playing != playing:
            self.cmd("key Space")
            for _ in range(20):  # (after a longer pause the song counts in first)
                self.cmd("wait 500")
                self.take("state")
                self.scenes.pop("state")
                if self.playing == playing:
                    break
            else:
                raise SystemExit(f"the song won't {'play' if playing else 'pause'}")

    def hush(self, on=True):
        """The stand-in guitar silent, or ringing again. False: this build can't (before P61.R3)."""
        if not self.can_hush:
            return False
        try:
            self.cmd("hush" if on else "ring")
        except ValueError:
            self.can_hush = False
        return self.can_hush

    def take(self, name):
        self.cmd(f"perf {name}")
        head, *rows = open(self.dir / f"{name}.made", encoding="utf-8").read().splitlines()
        window, atlas = re.match(r"window (\S+) atlas (.*)", head).groups()
        playing = re.search(r"playing (true|false)", atlas)
        self.playing = playing and playing[1] == "true"  # (None: a build before P61.R3)
        atlas = atlas.split(" playing")[0]
        made = [l.split("\t") for l in rows]
        top = sorted(((round(float(ms), 1), int(n), at) for at, n, ms in made), reverse=True)[:4]
        self.scenes[name] = dict(scene(self.dir / f"{name}.csv"), made_by=top, window=window, atlas=atlas)

    def cpu(self, secs, what):
        """The process's CPU over `secs` (% of one core), and by thread in self.threads[what]. Not the thread that
        stands in for the sound card's driver: it wakes itself, which a driver does in Windows' own time."""
        per = lambda: {x.id: x.user_time + x.system_time for x in self.app.ps.threads()}
        a, before, t = self.app.sample()["cpu_s"], per(), time.time()
        time.sleep(secs)
        after, took = per(), time.time() - t
        by, stand_in = {}, 0.0
        for tid, s in after.items():
            pc = (s - before.get(tid, 0.0)) / took * 100
            n = thread_name(tid) if pc > 0 else ""
            stand_in += pc if n == "qrs-null-audio" else 0.0
            if pc >= 0.3:
                by[n] = round(by.get(n, 0.0) + pc, 1)
        self.threads[what] = dict(sorted(by.items(), key=lambda x: -x[1]))
        return round(max((self.app.sample()["cpu_s"] - a) / took * 100 - stand_in, 0.0), 1)


def thread_name(tid):
    """The name the app gave a thread (GetThreadDescription)."""
    if os.name != "nt":
        return str(tid)
    import ctypes
    k = ctypes.windll.kernel32
    k.OpenThread.restype = ctypes.c_void_p
    h = k.OpenThread(0x0800, False, tid)
    if not h:
        return "?"
    s = ctypes.c_wchar_p()
    k.GetThreadDescription(ctypes.c_void_p(h), ctypes.byref(s))
    k.CloseHandle(ctypes.c_void_p(h))
    return s.value or "?"


def gpu_pct(pid):
    ps = (f"((Get-Counter '\\GPU Engine(pid_{pid}_*)\\Utilization Percentage' -SampleInterval 1 -MaxSamples 4)"
          ".CounterSamples | Group-Object Timestamp | % { ($_.Group | Measure-Object CookedValue -Sum).Sum }"
          " | Measure-Object -Average).Average")
    try:
        return round(float(subprocess.run(["powershell", "-NoProfile", "-c", ps], capture_output=True, text=True,
                                          timeout=60).stdout), 1)
    except Exception:
        return None


OPENED = r"  opened (.*) in \d+ ms"


def open_song(r, title, secs=2.0):
    """The song found by its title in the library and opened: this one, or the run stops."""
    n = len(re.findall(OPENED, r.app.logtext()))
    r.cmd("key L", "wait 100")
    # (the first letter by itself: before P61.R3 the l of the key that opened the library went from the whole event)
    r.cmd("text " + title[0], "text " + title[1:])
    r.cmd("wait 300")
    r.drop()
    r.cmd("key Enter")
    t = time.time()
    while len(re.findall(OPENED, r.app.logtext())) == n:
        if time.time() - t > 90:
            raise SystemExit(f"{title!r} didn't open")
        time.sleep(0.05)
    got = re.findall(OPENED, r.app.logtext())[n]
    if title.lower() not in got.lower():
        raise SystemExit(f"asked for {title!r}, {got!r} opened")
    r.cmd(f"wait {int(secs * 1000)}")


def walk(a, size):
    r = Run(a, size)
    m = {}
    try:
        m["first_frame_ms"], m["library_ready_ms"] = r.ready()
        # (Windows may open the window smaller than asked: set its pixels, and never report a size it didn't have)
        for _ in range(8):
            r.cmd(f"pixels {size.replace('x', ' ')}", "wait 300")
            r.take("size")
            if r.scenes.pop("size")["window"] == size:
                break
        else:
            raise SystemExit(f"the window wouldn't take {size}")
        time.sleep(4)
        w, h = map(int, size.split("x"))
        m["start"] = r.app.sample()
        m["idle_ringing_cpu_pct"] = r.cpu(6, "idle, ringing")
        if r.hush():
            time.sleep(4)
            m["idle_cpu_pct"], m["idle_gpu_pct"] = r.cpu(6, "idle"), gpu_pct(r.app.p.pid)
            r.hush(False)
        r.drop()
        r.cmd("wait 1500")
        r.take("home")
        r.cmd("key L", "wait 1500", f"move {w // 2} {h // 2}")
        r.drop()
        for d in [-50] * 60 + [50] * 60:
            r.cmd(f"scroll {d}")
        r.take("library_scroll")
        for ch in a.songs[0][:8]:
            r.cmd("text " + ch if ch != " " else "wait 1")
        r.take("search")
        r.cmd("key Escape", "wait 300")
        open_song(r, a.songs[0])
        r.take("open_song")
        m["after_1"] = dict(r.app.sample(), gpu_mb=r.app.gpu_mb())
        r.cmd("wait 6000")
        r.take("tab_play")
        m["play_cpu_pct"], m["play_gpu_pct"] = r.cpu(6, "play tab"), gpu_pct(r.app.p.pid)
        r.drop()
        for first, keys, back in (("hw_first", ["key V"], None), ("hw_play", ["wait 6000"], None),
                                  ("hw_full", ["key F", "wait 4000"], "key F"), ("setup_first", ["key U"], "key U"),
                                  ("keys_first", ["key F1"], "key F1"), ("review_first", ["key E"], "key E"),
                                  ("settings_first", ["key F2"], "key F2"), ("settings_again", ["key F2"], "key F2")):
            r.cmd(*keys, "wait 700")
            r.take(first)
            if a.shots:  # (after the measuring: reading the picture back is a 20 ms frame)
                r.cmd(f"shot {size}_{first}")
            if back:
                r.cmd(back, "wait 500")
                r.drop()
        # (F1, F2, E and U pause the song: the highway was measured paused, and Space then started the "paused" tab)
        r.want(True) if r.playing is not None else r.cmd("key Space", "wait 700")
        r.drop()
        for th in ("graphite", "black", "daylight", "midnight"):
            r.cmd(f"theme {th}", "wait 500")
        r.take("theme")
        m["play_hw_cpu_pct"], m["play_hw_gpu_pct"] = r.cpu(6, "play highway"), gpu_pct(r.app.p.pid)
        r.cmd("key V", "wait 500")
        r.want(False) if r.playing is not None else r.cmd("key Space", "wait 700")
        time.sleep(2)
        m["paused_ringing_cpu_pct"] = r.cpu(6, "paused tab, ringing")
        if r.hush():
            time.sleep(4)
            m["paused_cpu_pct"] = r.cpu(6, "paused tab")
            r.hush(False)
        # (Esc: out of the song, then the search emptied)
        r.cmd("key Escape", "wait 500", "key Escape", "wait 200")
        m["before_opens"] = dict(r.app.sample(), gpu_mb=r.app.gpu_mb())
        open_song(r, a.songs[1])
        r.take("open_again")
        for i in range(a.opens):
            if i == len(a.songs):
                # (each song's pictures and covers once: caches filling, not growth)
                m["before_opens"] = dict(r.app.sample(), gpu_mb=r.app.gpu_mb())
            r.cmd("key Escape", "wait 200", "key Escape", "wait 100")
            open_song(r, a.songs[i % len(a.songs)], 1.0)
        m["after_opens"] = dict(r.app.sample(), gpu_mb=r.app.gpu_mb())
        m["log"] = re.findall(r"(?:perf: |  )((?:PlayerView|highway tex|backdrop|opened|player|tab|console|footer).*)", r.app.logtext())
        r.cmd("key Escape", "key Escape", "key Escape", "wait 800")
        r.drop()
        r.cmd("key A", "wait 900")
        r.take("room_first")
        r.cmd("wait 2000")
        r.take("room")
        if a.shots:
            r.cmd(f"shot {size}_room")
        m["errors"] = [l for l in r.app.logtext().splitlines() if re.search(r"panic|wgpu error", l)][:5]
        m["alive"] = r.app.alive()
    finally:
        r.app.close()
    m["rss_start_mb"], m["rss_after_1_mb"] = m["start"]["rss"], m["after_1"]["rss"]
    m["priv_growth_opens_mb"] = round(m["after_opens"]["priv"] - m["before_opens"]["priv"], 1)
    m["threads"] = m["after_opens"]["threads"]
    return dict(scenes=r.scenes, metrics=m, cpu_by_thread=r.threads)


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--exe", required=True)
    ap.add_argument("--data", default=str(ROOT.parent / "quickRS-testlib" / "data"))
    ap.add_argument("--work", default=str(Path(os.environ.get("TEMP", ".")) / "qrs-perf"))
    ap.add_argument("--sizes", default="1920x1080,3840x2160")
    ap.add_argument("--songs", default="Reptilia,One Headlight,Father and Son,Here Without You")
    ap.add_argument("--opens", type=int, default=19)
    ap.add_argument("--widget", action="store_true", help="the note widget on")
    ap.add_argument("--shots", action="store_true", help="a picture of each scene (to check the walk hits it)")
    ap.add_argument("--own", action="store_true", help="judge the frames by the thread's own CPU (a busy machine)")
    ap.add_argument("--out")
    ap.add_argument("--compare")
    a = ap.parse_args()
    a.songs = a.songs.split(",")
    if "appdata" in str(Path(a.data).resolve()).lower() and "temp" not in str(a.data).lower():
        sys.exit("--data: a scratch folder, not the user's own")
    old = json.load(open(a.compare)) if a.compare else {}
    out, bad = {}, []
    for size in a.sizes.split(","):
        res = out[size] = walk(a, size)
        print(f"\n{size}\n{'scene':16}{'frames':>7}{'ui50':>7}{'cpu50':>7}{'cpu95':>7}{'cpu99':>8}{'max':>8}{'own95':>7}{'own99':>7}{'ownmax':>8}"
              f"{'>6.9':>6}{'>16.7':>6}{'>50':>5}{'made':>6}{'gap99':>7}")
        for n, s in res["scenes"].items():
            lim = BUDGET.get(n)
            by = "own" if a.own and s["own_p95"] is not None else "cpu"
            over = lim and [k for k, l in zip(("p95", "p99", "max"), lim) if s[f"{by}_{k}"] > l]
            own = [s[f"own_{k}"] for k in ("p95", "p99", "max")]
            own = "{:7.2f}{:7.2f}{:8.1f}".format(*own) if own[0] is not None else f"{'-':>7}{'-':>7}{'-':>8}"
            was = old.get(size, {}).get("scenes", {}).get(n)
            print(f"{n:16}{s['frames']:7}{s['ui_p50']:7.2f}{s['cpu_p50']:7.2f}{s['cpu_p95']:7.2f}{s['cpu_p99']:8.2f}"
                  f"{s['cpu_max']:8.1f}{own}{s['over_6_9']:6}{s['over_16_7']:6}{s['over_50']:5}{s['made']:6}{s['gap_p99']:7.1f}"
                  + (f"  OVER {','.join(over)}" if over else "")
                  + (f"  (was {was['cpu_p95']:.2f} / {was['cpu_max']:.1f})" if was else ""))
            bad += [f"{size} {n} {k}" for k in over or []]
        for k, v in res["metrics"].items():
            over = k in LIMITS and v is not None and v > LIMITS[k]
            print(f"  {k}: {v}" + ("  OVER " + str(LIMITS[k]) if over else ""))
            bad += [f"{size} {k}"] if over else []
        print("  atlas: " + ", ".join(f"{n} {s['atlas']}" for n, s in res["scenes"].items()))
        for k, v in res["cpu_by_thread"].items():
            print(f"  cpu {k}: {v}")
        for n, s in res["scenes"].items():
            if s["made_ms"] > 15:
                print(f"  made in {n}: " + "; ".join(f"{c}x {ms} ms {at}" for ms, c, at in s["made_by"]))
        for n, s in res["scenes"].items():
            top = sorted(s["pieces"].items(), key=lambda x: -x[1][1])[:6]
            if top:
                print(f"  pieces of {n}: " + "; ".join(f"{k} {ms:.1f}/{mine:.1f} ({c}x)" for k, (c, ms, mine) in top))
        bad += [f"{size} errors"] if res["metrics"]["errors"] or not res["metrics"]["alive"] else []
    if a.out:
        json.dump(out, open(a.out, "w"), indent=1)
    print(f"\n{len(bad)} over budget: {', '.join(bad)}" if bad else "\nall within budget")
    sys.exit(1 if bad else 0)


if __name__ == "__main__":
    main()
