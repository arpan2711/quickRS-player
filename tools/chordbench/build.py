"""Chord-hearing bench, step 1: real chords with string-level truth, from GuitarSet (P61.31).

GuitarSet (Xi, Bittner, Pauwels, Ye, Bello, ISMIR 2018; https://zenodo.org/records/3371780, CC BY 4.0) has a
hexaphonic pickup's six string signals and each string's notes. Mixing chosen strings back to one signal gives a
real full chord, the same strum with only its root string, with one string left out, and so on, each with exact
labels. Nothing of the set goes into git: this script reads a local copy and writes WAVs and scenarios.jsonl to a
scratch folder, which `quickrs-cli chords --real DIR` scores live and report.py tabulates.

    python -I tools/chordbench/build.py GUITARSET_DIR OUT_DIR [--players 0,1,2] [--limit N]

GUITARSET_DIR holds `annotation/*.jams` and `hex/*_hex_cln.wav` (audio_hex-pickup_debleeded.zip). Run with -I: the
data is downloaded, so nothing is imported from beside it.
"""

import argparse
import json
import os
import random
import site
import sys

site.addsitedir(site.getusersitepackages())
import numpy as np  # noqa: E402
from scipy.io import wavfile  # noqa: E402
from scipy.signal import resample_poly  # noqa: E402

OPEN = [40, 45, 50, 55, 59, 64]
RATE = 48000


def notes_of(jams):
    """[(time, string, midi)] of an excerpt, string 0 the low E."""
    out = []
    for a in jams["annotations"]:
        if a["namespace"] != "note_midi":
            continue
        s = int(a["annotation_metadata"]["data_source"])
        for d in a["data"]:
            m = int(round(d["value"]))
            if 0 <= m - OPEN[s] <= 22:
                out.append((float(d["time"]), s, m))
    return sorted(out)


def strums(notes):
    """Notes struck together: within 50 ms of the one before, 90 ms of the first, one a string."""
    events = []
    for t, s, m in notes:
        e = events[-1] if events else None
        if e and t - e["last"] <= 0.05 and t - e["t"] <= 0.09 and s not in e["strings"]:
            e["notes"].append((s, m, t))
            e["strings"].add(s)
            e["last"] = t
        else:
            events.append({"t": t, "last": t, "notes": [(s, m, t)], "strings": {s}})
    for e in events:
        e["notes"].sort()
    return events


def power3(e):
    n = e["notes"]
    return len(n) >= 3 and n[1][1] - n[0][1] == 7 and n[2][1] - n[0][1] == 12


def power2(e):
    n = e["notes"]
    return len(n) >= 2 and n[1][1] - n[0][1] == 7


def has_octave(e):
    n = e["notes"]
    return len(n) >= 3 and any((m - n[0][1]) % 12 == 0 for _, m, _ in n[1:]) and len({m % 12 for _, m, _ in n}) >= 2


# name: (who it applies to, the charted strings, the strings really played); None = all of them
def all_of(e):
    return [s for s, _, _ in e["notes"]]


SCENARIOS = {
    "full": (lambda e: len(e["notes"]) >= 2, all_of, all_of),
    "root": (lambda e: len(e["notes"]) >= 2, all_of, lambda e: all_of(e)[:1]),
    "noroot": (lambda e: len(e["notes"]) >= 3, all_of, lambda e: all_of(e)[1:]),
    "drop1": (lambda e: len(e["notes"]) >= 3, all_of, "drop1"),
    "top2": (lambda e: len(e["notes"]) >= 4, all_of, lambda e: all_of(e)[-2:]),
    "low2": (lambda e: len(e["notes"]) >= 3, all_of, lambda e: all_of(e)[:2]),
    "octaves": (
        has_octave,
        all_of,
        lambda e: [s for s, m, _ in e["notes"] if (m - e["notes"][0][1]) % 12 == 0],
    ),
    "pow3": (power3, lambda e: all_of(e)[:3], lambda e: all_of(e)[:3]),
    "pow3_root": (power3, lambda e: all_of(e)[:3], lambda e: all_of(e)[:1]),
    "pow3_nofifth": (power3, lambda e: all_of(e)[:3], lambda e: [all_of(e)[0], all_of(e)[2]]),
    "pow3_nooct": (power3, lambda e: all_of(e)[:3], lambda e: all_of(e)[:2]),
    "pow2": (power2, lambda e: all_of(e)[:2], lambda e: all_of(e)[:2]),
    "pow2_root": (power2, lambda e: all_of(e)[:2], lambda e: all_of(e)[:1]),
    # the chart is wrong, the playing as recorded: every note but the root a fret up; the whole shape a fret up
    "wrongshape": (lambda e: len(e["notes"]) >= 3, all_of, all_of),
    "fretoff": (lambda e: len(e["notes"]) >= 2, all_of, all_of),
}
# the conditions the scorer applies itself (quickrs-cli chords --real): (name, fields)
CONDITIONS = [
    ("soft", {"gain_db": -24.0}),
    ("drive", {"drive": 12.0}),
    ("sharp", {"cents": 18.0}),
    ("flat", {"cents": -18.0}),
    ("dstd", {"cents": -200.0, "tuning": -2}),
]
CONDITIONED = ["full", "root", "drop1", "pow3", "pow3_root", "pow2", "pow2_root"]


def envelope(n, spans):
    """1 inside the kept spans (samples), 0 outside, with 4 ms raised-cosine edges."""
    g = np.zeros(n, dtype=np.float32)
    for a, b in spans:
        g[max(a, 0) : max(b, 0)] = 1.0
    k = int(0.004 * RATE)
    w = np.hanning(2 * k + 1).astype(np.float32)
    return np.convolve(g, w / w.sum(), mode="same")


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("src")
    ap.add_argument("out")
    ap.add_argument("--players", default="0,1,2,3,4,5")
    ap.add_argument("--limit", type=int, default=0)
    ap.add_argument("--kinds", default="comp")
    # scenarios.jsonl only (the WAVs are there already)
    ap.add_argument("--labels", action="store_true")
    a = ap.parse_args()
    players = {int(p) for p in a.players.split(",")}
    os.makedirs(os.path.join(a.out, "wav"), exist_ok=True)
    names = sorted(f[:-5] for f in os.listdir(os.path.join(a.src, "annotation")) if f.endswith(".jams"))
    names = [n for n in names if int(n[:2]) in players and n.rsplit("_", 1)[1] in a.kinds.split(",")]
    if a.limit:
        names = names[: a.limit]
    lines = []
    for name in names:
        rng = random.Random(name)
        with open(os.path.join(a.src, "annotation", name + ".jams"), encoding="utf-8") as f:
            notes = notes_of(json.load(f))
        if a.labels:
            x = np.zeros((1, 6), dtype=np.float32)
        else:
            rate, x = wavfile.read(os.path.join(a.src, "hex", name + "_hex_cln.wav"))
            x = x.astype(np.float32)
            if x.ndim != 2 or x.shape[1] != 6:
                print("skipped (not six strings):", name)
                continue
            x = resample_poly(x, RATE, rate, axis=0).astype(np.float32) if rate != RATE else x
            x /= max(float(np.abs(x.sum(axis=1)).max()), 1e-9) / 0.5
        events = strums(notes)
        # each string's note spans: from 12 ms before its onset to 12 ms before the string's next one
        by_string = {s: [] for s in range(6)}
        for i, e in enumerate(events):
            for s, _, t in e["notes"]:
                by_string[s].append((t, i))
        for kind, (applies, charted, played) in SCENARIOS.items():
            if not any(applies(e) for e in events):
                continue
            keep, chart, judged = [], [], []
            for i, e in enumerate(events):
                on = applies(e)
                if not on:
                    keep.append(set(all_of(e)))
                elif played == "drop1":
                    keep.append(set(all_of(e)) - {rng.choice(all_of(e)[1:])})
                else:
                    keep.append(set(played(e)))
                cs = charted(e) if on else all_of(e)
                ns = [(s, m - OPEN[s]) for s, m, _ in e["notes"] if s in cs]
                if on and kind == "wrongshape":
                    ns = [ns[0]] + [(s, f + 1) for s, f in ns[1:]]
                if on and kind == "fretoff":
                    ns = [(s, f + 1) for s, f in ns]
                # strings charted off: not in the chart, and played as recorded? No: a power chord cut from a
                # barre chord has its other strings silent, so they are neither charted nor played
                if on:
                    keep[-1] &= set(cs)
                chart.append([round(e["t"], 4), ns])
                gap = e["t"] - events[i - 1]["last"] if i else 9.0
                lost = sorted({m % 12 for s, m, _ in e["notes"] if s in cs} - {m % 12 for s, m, _ in e["notes"] if s in keep[-1]})
                judged.append(
                    {
                        "e": i,
                        "on": bool(on and gap >= 0.12),
                        "n": len(ns),
                        "low": min(m for s, m, _ in e["notes"] if s in cs),
                        "classes": len({m % 12 for s, m, _ in e["notes"] if s in cs}),
                        "lost": len(lost),
                        "kept": sorted(m for s, m, _ in e["notes"] if s in keep[-1]),
                        "spread": round(e["last"] - e["t"], 3),
                        "up": bool(len(e["notes"]) >= 2 and max(e["notes"], key=lambda q: q[2])[0] < min(e["notes"], key=lambda q: q[2])[0]),
                    }
                )
            y = np.zeros(x.shape[0], dtype=np.float32)
            for s in range(0 if a.labels else 6):
                spans = []
                for j, (t, i) in enumerate(by_string[s]):
                    end = by_string[s][j + 1][0] if j + 1 < len(by_string[s]) else x.shape[0] / RATE + 1.0
                    if s in keep[i]:
                        spans.append((int((t - 0.012) * RATE), int((end - 0.012) * RATE)))
                if by_string[s] and s in keep[by_string[s][0][1]]:
                    spans.append((0, int((by_string[s][0][0] - 0.012) * RATE)))
                if not by_string[s]:
                    spans.append((0, x.shape[0]))
                y += x[:, s] * envelope(x.shape[0], spans)
            wav = f"wav/{name}.{kind}.wav"
            if not a.labels:
                wavfile.write(os.path.join(a.out, wav), RATE, np.clip(y * 32767.0, -32767, 32767).astype(np.int16))
            base = {"id": f"{name}.{kind}", "wav": wav, "player": int(name[:2]), "excerpt": name, "kind": kind}
            lines.append({**base, "cond": "clean", "events": chart, "judged": judged})
            if kind in CONDITIONED:
                for cond, fields in CONDITIONS:
                    lines.append({**base, "id": f"{name}.{kind}.{cond}", "cond": cond, **fields, "events": chart, "judged": judged})
        print(name, len(events), "events", sum(len(e["notes"]) >= 2 for e in events), "chords", flush=True)
    with open(os.path.join(a.out, "scenarios.jsonl"), "w", encoding="utf-8") as f:
        for line in lines:
            f.write(json.dumps(line) + "\n")
    print(len(lines), "scenarios")


if __name__ == "__main__":
    main()
