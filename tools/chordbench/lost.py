"""Chord-hearing bench: the chords a change stopped crediting, split by what really sounded (P61.31).

    python -I tools/chordbench/lost.py DIR AFTER.jsonl BEFORE.jsonl [--players 3,4,5] [--list N]

"two notes": two strings sounded that one string's harmonic series can't hold (right playing, whole or in part);
"one series": one string, alone or with strings on its own series (its octaves, the fifth above its octave).
"""

import argparse
import json
import os
from collections import defaultdict


# semitones above a string that are (within a 110 ms window's reach) its own harmonics 1-8
SERIES = {0, 12, 19, 24, 28, 31, 34, 36}


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("dir")
    ap.add_argument("after")
    ap.add_argument("before")
    ap.add_argument("--players", default="")
    ap.add_argument("--list", type=int, default=0)
    a = ap.parse_args()
    scen = {}
    with open(os.path.join(a.dir, "scenarios.jsonl"), encoding="utf-8") as f:
        for line in f:
            v = json.loads(line)
            scen[v["id"]] = v

    def load(path):
        out = {}
        with open(path, encoding="utf-8") as f:
            for line in f:
                r = json.loads(line)
                for e, state, dt, _ in r["groups"]:
                    out[(r["id"], e)] = state in ("hit", "late", "early")
        return out

    now, was = load(a.after), load(a.before)
    tab = defaultdict(lambda: [0, 0, 0])
    shown = 0
    for (sid, e), ok in sorted(now.items()):
        v = scen[sid]
        if a.players and str(v["player"]) not in a.players.split(","):
            continue
        j = {q["e"]: q for q in v["judged"]}.get(e)
        if not j or not j["on"] or j["n"] < 2 or v["kind"] in ("wrongshape", "fretoff"):
            continue
        kept = j.get("kept")
        if kept is None:
            two = j["classes"] - j["lost"] >= 2 or j["classes"] < 2
        else:
            # on the lowest sounding string's own series: its octaves, twelfth and the like
            two = any((m - kept[0]) not in SERIES for m in kept)
        t = tab[("two notes" if two else "one series", v["cond"])]
        t[0] += 1
        t[1] += was.get((sid, e), False)
        t[2] += ok
        if two and was.get((sid, e)) and not ok and shown < a.list:
            shown += 1
            print("lost:", sid, v["events"][e], j)
    print(f"{'sounded':10} {'cond':6} {'n':>7} before   after")
    for key in sorted(tab):
        n, b, c = tab[key]
        print(f"{key[0]:10} {key[1]:6} {n:7} {100 * b / n:5.1f}%  {100 * c / n:5.1f}%   ({c - b:+d})")


if __name__ == "__main__":
    main()
