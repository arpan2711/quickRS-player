"""Many captures (P54.41 (6)), in drive mode.

  python many_captures.py NAM_SEED [--n 500] [--song "The Scientist"]

NAM_SEED is a real .nam (one of the scratch data's captures): 250 variants of it are written (a different name and
one weight nudged, so every file is its own), with 230 synthetic IRs (decaying noise; mono / stereo, 16 / 24 bit /
float, 44.1 / 48 / 96 kHz), 10 garbage .nam, 10 garbage .wav and one IR past the size limit, all dropped loose into
QRS_DATA/captures at once. Phase 1: start (the loose files are adopted at start), time it, look at the log, quit.
Phase 2: a board of 12 NAM blocks (MAX_BLOCKS) made of the new captures, a song played 60 s: glitches, UI frame
times, memory, whether the app still answers. Leaves QRS_DATA's captures as it found them (moves the new ones out).
"""
import argparse
import json
import os
import random
import re
import shutil
import struct
import sys
import time
import wave

sys.path.insert(0, os.path.dirname(__file__))
from qd import DATA, App, panics, stats  # noqa: E402


def ir(path, rate, chans, width, secs, r):
    n = int(rate * secs)
    frames = []
    for i in range(n):
        env = (1 - i / n) ** 4
        for _ in range(chans):
            frames.append((r.random() * 2 - 1) * env * (1 if i else 1.0))
    if width == 4:  # float, as a WAVE_FORMAT_IEEE_FLOAT file
        data = struct.pack(f"<{len(frames)}f", *frames)
        fmt = struct.pack("<HHIIHH", 3, chans, rate, rate * chans * 4, chans * 4, 32)
        with open(path, "wb") as f:
            f.write(b"RIFF" + struct.pack("<I", 4 + 24 + 8 + len(data)) + b"WAVE")
            f.write(b"fmt " + struct.pack("<I", 16) + fmt + b"data" + struct.pack("<I", len(data)) + data)
        return
    w = wave.open(path, "wb")
    w.setnchannels(chans)
    w.setsampwidth(width)
    w.setframerate(rate)
    mx = (1 << (8 * width - 1)) - 1
    if width == 2:
        w.writeframes(struct.pack(f"<{len(frames)}h", *[int(v * mx) for v in frames]))
    else:
        w.writeframes(b"".join(int(v * mx).to_bytes(3, "little", signed=True) for v in frames))
    w.close()


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("seed")
    ap.add_argument("--n", type=int, default=500)
    ap.add_argument("--song", default="The Scientist")
    a = ap.parse_args()
    cap = os.path.join(DATA, "captures")
    idx = os.path.join(cap, "captures.json")
    keep_idx = open(idx, "rb").read()
    before = set(os.listdir(cap))
    r = random.Random(41)
    seed = json.load(open(a.seed, encoding="utf-8"))
    n_nam = a.n // 2
    t = time.time()
    for i in range(n_nam):
        d = dict(seed)
        d["metadata"] = dict(seed.get("metadata") or {}, name=f"stress capture {i}", gear_model=f"Stress Amp {i}")
        w = list(seed["weights"])
        w[i % len(w)] += 1e-6 * (i + 1)
        d["weights"] = w
        json.dump(d, open(os.path.join(cap, f"stress nam {i:03d}.nam"), "w"))
    for i in range(a.n - n_nam - 20):
        rate = (44100, 48000, 96000)[i % 3]
        ir(os.path.join(cap, f"stress ir {i:03d}.wav"), rate, 1 + i % 2, (2, 3, 4)[i % 3], 0.05 + (i % 5) * 0.05, r)
    for i in range(10):
        open(os.path.join(cap, f"stress garbage {i}.nam"), "wb").write(os.urandom(500 + i * 1000))
        open(os.path.join(cap, f"stress garbage {i}.wav"), "wb").write(b"RIFF" + os.urandom(800))
    with open(os.path.join(cap, "stress too big.wav"), "wb") as f:
        f.write(b"RIFF")
        f.seek(9 * 1024 * 1024)
        f.write(b"\0")
    made = sorted(set(os.listdir(cap)) - before)
    print(f"wrote {len(made)} files in {time.time() - t:.1f} s", flush=True)
    res = {"files": len(made)}
    try:
        # phase 1: adopted at start
        app = App(args=["--size", "1600x900"], frames=None)
        try:
            m = app.wait_log(r"first frame at (\d+) ms", 300)
            res["first_frame_ms"] = int(m.group(1))
            m = app.wait_log(r"library ready at (\d+) ms", 300)
            res["library_ready_ms"] = int(m.group(1))
            time.sleep(8)
            res["phase1_mem"] = app.sample()
            app.cmd("key A")  # the amp room
            time.sleep(3)
            app.cmd("shot caps_room")
            log1 = app.logtext()
            with open(os.path.join(app.dd, "cmd.txt"), "a") as f:
                f.write("quit\n")
            t0 = time.time()
            while app.alive() and time.time() - t0 < 30:
                time.sleep(0.2)
            res["phase1_quit"] = not app.alive()
        finally:
            app.close()
        items = json.load(open(idx, encoding="utf-8"))["items"]
        new = [it for it in items if it["file"] in made]
        res["adopted"] = len(new)
        res["adopted_nam"] = sum(1 for it in new if it["kind"] in ("nam", "pedal"))
        res["adopted_ir"] = sum(1 for it in new if it["kind"] == "ir")
        res["phase1_log"] = [l[21:220] for l in log1.splitlines() if "captur" in l.lower() or "nam" in l.lower()][:8]
        res["phase1_panics"] = panics(log1)
        # phase 2: a board of 12 NAM blocks
        nams = [it["id"] for it in new if it["kind"] == "nam"][:12]
        cfgp = os.path.join(DATA, "config.json")
        cfg_keep = open(cfgp, "rb").read()
        cfg = json.loads(cfg_keep)
        cfg["board_always_mine"] = True
        cfg["monitor"] = True
        cfg["tone_board"] = {"blocks": [{"model": "amp_nam", "on": True, "knobs": {}, "asset": i} for i in nams],
                             "level": 0.0}
        json.dump(cfg, open(cfgp, "w"), indent=1)
        try:
            app = App(args=["--size", "1600x900", "--play", a.song], frames="all")
            try:
                app.wait_log(r"library ready at", 300)
                time.sleep(10)
                app.cmd("shot caps_board12")
                k = app.mark()
                s0 = app.sample()
                t0 = time.time()
                rtts = []
                while time.time() - t0 < 60:
                    rtts.append(app.cmd("wait 1"))
                    time.sleep(2)
                s1 = app.sample()
                ui, gap = app.frames_since(k)
                res["phase2_cpu_pct"] = round(100 * (s1["cpu_s"] - s0["cpu_s"]) / (time.time() - t0), 1)
                res["phase2_ui_ms"] = stats(ui)
                res["phase2_gap_ms"] = stats(gap)
                res["phase2_cmd_roundtrip_s"] = stats(rtts)
                res["phase2_mem"] = s1
                time.sleep(62)  # the glitch line comes at most once a minute
                log2 = app.logtext()
                g = re.findall(r"audio: (\d+) glitches so far \((\d+) dropouts, (\d+) late callbacks\), worst callback "
                               r"([\d.]+) ms \(buffer ([\d.]+) ms\)", log2)
                res["phase2_glitch_lines"] = g[-3:]
                res["phase2_panics"] = panics(log2)
                res["alive"] = app.alive()
            finally:
                app.close()
        finally:
            open(cfgp, "wb").write(cfg_keep)
    finally:
        out = os.path.join(os.path.dirname(os.path.abspath(DATA)), "captures_made")
        shutil.rmtree(out, ignore_errors=True)
        os.makedirs(out)
        for f in made:
            try:
                shutil.move(os.path.join(cap, f), os.path.join(out, f))
            except OSError:
                pass
        open(idx, "wb").write(keep_idx)
    print(json.dumps(res, indent=1, ensure_ascii=False))


if __name__ == "__main__":
    main()
