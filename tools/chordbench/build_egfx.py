"""Chord-hearing bench, electric DI: chords mixed from a real Stratocaster's single notes (P61.31).

EGFxSet (Pedroza, Meza, Roman, ISMIR 2022; https://zenodo.org/records/7044411, CC BY 4.0) has every note of a
Stratocaster (6 strings x 23 frets, 5 s each) at five pickup settings, recorded dry. A magnetic pickup adds its
strings, so a chord is the sum of its strings' notes, each started where the strum reaches it: real strings (their
inharmonicity, the pickup's comb), exact labels, any string left out. What it lacks: one string making another ring,
a second take of the same note. Nothing of the set goes into git.

    python -I tools/chordbench/build_egfx.py EGFX_CLEAN_DIR OUT_DIR [--seed 1]

EGFX_CLEAN_DIR holds Bridge/, Bridge-Middle/, Middle/, Middle-Neck/, Neck/ (Clean.zip), files STRING-FRET.wav with
string 1 the high E. Output as build.py's: WAVs and scenarios.jsonl for `quickrs-cli chords --real`.
"""

import argparse
import json
import os
import random
import site

site.addsitedir(site.getusersitepackages())
import numpy as np  # noqa: E402
from scipy.io import wavfile  # noqa: E402
from scipy.signal import resample_poly  # noqa: E402

OPEN = [40, 45, 50, 55, 59, 64]
RATE = 48000
GAP = 0.75


def shapes():
    out = []
    for f in range(0, 11):
        out.append(("power2", [(0, f), (1, f + 2)]))
        out.append(("power2", [(1, f), (2, f + 2)]))
        out.append(("power3", [(0, f), (1, f + 2), (2, f + 2)]))
        out.append(("power3", [(1, f), (2, f + 2), (3, f + 2)]))
    for f in range(0, 9, 2):
        out.append(("power3", [(2, f), (3, f + 2), (4, f + 3)]))
    for s in ["x32010", "320003", "xx0232", "022000", "x02210", "022100", "x02220", "xx0231", "x32310", "020100"]:
        out.append(("open", [(i, int(c)) for i, c in enumerate(s) if c != "x"]))
    for f in range(1, 9):
        out.append(("barre", [(0, f), (1, f + 2), (2, f + 2), (3, f + 1), (4, f), (5, f)]))
        out.append(("barre", [(0, f), (1, f + 2), (2, f + 2), (3, f), (4, f), (5, f)]))
        out.append(("barre", [(1, f), (2, f + 2), (3, f + 2), (4, f + 2), (5, f)]))
        out.append(("barre", [(1, f), (2, f + 2), (3, f + 2), (4, f + 1), (5, f)]))
    return out


def midi(n):
    return OPEN[n[0]] + n[1]


def octaves(sh):
    return [n for n in sh if (midi(n) - midi(sh[0])) % 12 == 0]


# kind: (which shapes, the strings played of a shape)
KINDS = {
    "full": (lambda sh: True, lambda sh, r: sh),
    "root": (lambda sh: True, lambda sh, r: sh[:1]),
    "noroot": (lambda sh: len(sh) >= 3, lambda sh, r: sh[1:]),
    "drop1": (lambda sh: len(sh) >= 3, lambda sh, r: (lambda d: [n for n in sh if n != d])(r.choice(sh[1:]))),
    "top3": (lambda sh: len(sh) >= 5, lambda sh, r: sh[-3:]),
    "low2": (lambda sh: len(sh) >= 3, lambda sh, r: sh[:2]),
    "octaves": (lambda sh: len(sh) >= 3 and len(octaves(sh)) >= 2, lambda sh, r: octaves(sh)),
    "wrongshape": (lambda sh: len(sh) >= 3, lambda sh, r: sh),
    "fretoff": (lambda sh: True, lambda sh, r: sh),
}
CONDITIONS = [
    ("soft", {"gain_db": -24.0}),
    ("drive", {"drive": 12.0}),
    ("sharp", {"cents": 18.0}),
    ("flat", {"cents": -18.0}),
    ("dstd", {"cents": -200.0, "tuning": -2}),
    ("cstd", {"cents": -400.0, "tuning": -4}),
    ("astd", {"cents": -700.0, "tuning": -7}),
]
CONDITIONED = ["full", "root", "drop1", "low2"]


def read_wav(path):
    """(rate, float32 mono) of a PCM WAV; a data chunk cut short of a whole frame is read up to the last whole one."""
    import struct

    with open(path, "rb") as f:
        b = f.read()
    pos, fmt, data = 12, None, None
    while pos + 8 <= len(b):
        cid, size = b[pos : pos + 4], struct.unpack("<I", b[pos + 4 : pos + 8])[0]
        body = b[pos + 8 : pos + 8 + size]
        if cid == b"fmt ":
            fmt = struct.unpack("<HHIIHH", body[:16])
        elif cid == b"data":
            data = body
        pos += 8 + size + (size & 1)
    if fmt is None or data is None or fmt[0] not in (1, 65534):
        raise ValueError("not a PCM WAV: " + path)
    ch, rate, width = fmt[1], fmt[2], fmt[5] // 8
    n = len(data) // (width * ch)
    raw = np.frombuffer(data[: n * width * ch], dtype=np.uint8).reshape(n * ch, width)
    v = np.zeros((n * ch, 4), dtype=np.uint8)
    v[:, 4 - width :] = raw
    x = (v.view("<i4").reshape(n, ch) >> (8 * (4 - width))).astype(np.float32) / float(1 << (8 * width - 1))
    return rate, x.mean(axis=1)


def load(src, pickup):
    notes = {}
    for s in range(6):
        for f in range(23):
            p = os.path.join(src, pickup, f"{6 - s}-{f}.wav")
            if not os.path.exists(p):
                continue
            rate, x = read_wav(p)
            if rate != RATE:
                x = resample_poly(x, RATE, rate).astype(np.float32)
            peak = float(np.abs(x).max())
            if peak <= 0:
                continue
            x /= peak
            on = int(np.argmax(np.abs(x) > 0.1))
            x = x[max(on - int(0.004 * RATE), 0) :]
            # the file must sound its label (a few of the set's files are a fret out): its first or second partial
            # within 25 cents of the note's
            w = x[int(0.05 * RATE) : int(0.05 * RATE) + 16384]
            if len(w) < 16384:
                continue
            mag = np.abs(np.fft.rfft(w * np.hanning(len(w)), 65536))
            f0 = 440.0 * 2 ** ((OPEN[s] + f - 69) / 12)
            j = 60 + int(np.argmax(mag[60 : int(2.6 * f0 * 65536 / RATE)]))
            a, b, c = np.log(np.maximum(mag[j - 1 : j + 2], 1e-30))
            top = (j + 0.5 * (a - c) / min(a - 2 * b + c, -1e-12)) * RATE / 65536
            if min(abs(1200 * np.log2(top / (h * f0))) for h in (1, 2)) > 25:
                print("left out (not its label):", pickup, 6 - s, f, round(top, 1), "Hz for", round(f0, 1))
                continue
            notes[(s, f)] = x
    return notes


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("src")
    ap.add_argument("out")
    ap.add_argument("--seed", type=int, default=1)
    a = ap.parse_args()
    os.makedirs(os.path.join(a.out, "wav"), exist_ok=True)
    lines = []
    for pi, pickup in enumerate(["Bridge", "Bridge-Middle", "Middle", "Middle-Neck", "Neck"]):
        notes = load(a.src, pickup)
        allsh = [(fam, sh) for fam, sh in shapes() if all(n in notes for n in sh)]
        for kind, (applies, played) in KINDS.items():
            r = random.Random(f"{a.seed}{pickup}{kind}")
            order = [x for x in allsh if applies(x[1])]
            r.shuffle(order)
            # every shape struck twice running (the second a repeat of a chord still in the ear), in runs of 60
            for part in range(0, len(order), 30):
                run = [x for x in order[part : part + 30] for _ in (0, 1)]
                n = int((len(run) * GAP + 2.5) * RATE)
                y = np.zeros(n, dtype=np.float32)
                chart, judged = [], []
                # what is struck, and how, decided for the whole run first: a string only rings on into the next
                # chord if that chord leaves it alone
                plan = []
                for fam, sh in run:
                    slow = r.random() < 0.15
                    plan.append(
                        {
                            "hit": played(sh, r),
                            "up": r.random() < 0.3,
                            "slow": slow,
                            "spread": r.uniform(0.05, 0.09) if slow else r.uniform(0.004, 0.04),
                            "level": r.choice([0.25, 0.5, 1.0]),
                            "ring": r.random() < 0.5,
                        }
                    )
                for i, (fam, sh) in enumerate(run):
                    t = 0.5 + i * GAP
                    q = plan[i]
                    hit, up, slow, spread, level, ring = q["hit"], q["up"], q["slow"], q["spread"], q["level"], q["ring"]
                    taken = {nt[0] for nt in plan[i + 1]["hit"]} if i + 1 < len(plan) else set()
                    seq = list(reversed(hit)) if up else list(hit)
                    for k, nt in enumerate(seq):
                        at = t + (spread * k / max(len(seq) - 1, 1) if len(seq) > 1 else 0.0)
                        x = notes[nt]
                        # damped at the next chord (ring: 150 ms into it, on a string that chord doesn't play)
                        on = ring and nt[0] not in taken
                        length = int((GAP + (0.15 if on else -0.02) - (at - t)) * RATE)
                        seg = x[:length].copy()
                        fade = int(0.03 * RATE)
                        seg[-fade:] *= np.linspace(1.0, 0.0, fade, dtype=np.float32)
                        g = level * 10 ** (r.uniform(-6, 6) / 20)
                        a0 = int(at * RATE)
                        y[a0 : a0 + len(seg)] += g * seg[: max(n - a0, 0)]
                    ns = [list(nt) for nt in sh]
                    if kind == "wrongshape":
                        ns = [ns[0]] + [[s, f + 1] for s, f in ns[1:]]
                    if kind == "fretoff":
                        ns = [[s, f + 1] for s, f in ns]
                    chart.append([round(t, 4), ns])
                    judged.append(
                        {
                            "e": i,
                            "on": True,
                            "n": len(sh),
                            "low": midi(sh[0]),
                            "fam": fam,
                            "repeat": bool(i % 2),
                            "up": up,
                            "slow": slow,
                            "level": level,
                            "ring": ring,
                            "classes": len({midi(q) % 12 for q in sh}),
                            "lost": len({midi(q) % 12 for q in sh} - {midi(q) % 12 for q in hit}),
                            "kept": sorted(midi(q) for q in hit),
                        }
                    )
                y *= 0.5 / max(float(np.abs(y).max()), 1e-9)
                name = f"egfx_{pickup}_{kind}_{part // 30}"
                wav = f"wav/{name}.wav"
                wavfile.write(os.path.join(a.out, wav), RATE, (y * 32767.0).astype(np.int16))
                base = {"id": name, "wav": wav, "player": pi, "excerpt": f"{pickup}_{part // 30}", "kind": kind}
                lines.append({**base, "cond": "clean", "events": chart, "judged": judged})
                if kind in CONDITIONED:
                    for cond, fields in CONDITIONS:
                        lines.append({**base, "id": f"{name}.{cond}", "cond": cond, **fields, "events": chart, "judged": judged})
        print(pickup, len(notes), "notes", len(allsh), "shapes", flush=True)
    with open(os.path.join(a.out, "scenarios.jsonl"), "w", encoding="utf-8") as f:
        for line in lines:
            f.write(json.dumps(line) + "\n")
    print(len(lines), "scenarios")


if __name__ == "__main__":
    main()
