"""Chord-hearing bench: the table of `quickrs-cli chords --real DIR` verdicts (P61.31).

    python -I tools/chordbench/report.py DIR [RESULTS.jsonl [BEFORE.jsonl]] [--players 3,4,5] [--by fam]

Credited = hit, late or early, of the judged chords of each kind and condition. With BEFORE (the same bench scored
by another build), both columns and the chords that changed.
"""

import argparse
import json
import os
from collections import defaultdict

RIGHT = {"full", "pow3", "pow2"}


def load(d, path, players, by):
    scen = {}
    with open(os.path.join(d, "scenarios.jsonl"), encoding="utf-8") as f:
        for line in f:
            v = json.loads(line)
            scen[v["id"]] = v
    out = {}
    lat = []
    with open(path, encoding="utf-8") as f:
        for line in f:
            r = json.loads(line)
            v = scen[r["id"]]
            if players and str(v["player"]) not in players:
                continue
            judged = {j["e"]: j for j in v["judged"]}
            for e, state, _, ms in r["groups"]:
                j = judged.get(e)
                if j and j["on"] and j["n"] >= 2:
                    key = (v["kind"], v["cond"]) + ((str(j.get(by, "")),) if by else ())
                    out[(r["id"], e)] = (key, state in ("hit", "late", "early"))
                    if state in ("hit", "late", "early") and v["kind"] in RIGHT:
                        lat.append(ms)
    return out, lat


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("dir")
    ap.add_argument("results", nargs="?", default="")
    ap.add_argument("before", nargs="?", default="")
    ap.add_argument("--players", default="")
    ap.add_argument("--by", default="")
    a = ap.parse_args()
    players = set(a.players.split(",")) if a.players else set()
    now, lat = load(a.dir, a.results or os.path.join(a.dir, "results.jsonl"), players, a.by)
    was, lat0 = load(a.dir, a.before, players, a.by) if a.before else ({}, [])
    tab = defaultdict(lambda: [0, 0, 0, 0, 0])
    for k, (key, ok) in now.items():
        t = tab[key]
        t[0] += 1
        t[1] += ok
        if k in was:
            t[2] += was[k][1]
            t[3] += was[k][1] and not ok
            t[4] += ok and not was[k][1]
    head = f"{'kind':14} {'cond':6} " + (f"{a.by:8} " if a.by else "") + f"{'n':>6} " + ("before   after   lost gained" if was else "credited")
    print(head)
    for key in sorted(tab):
        n, ok, ok0, lost, gained = tab[key]
        line = f"{key[0]:14} {key[1]:6} " + (f"{key[2]:8} " if a.by else "") + f"{n:6} "
        line += f"{100 * ok0 / n:5.1f}%  {100 * ok / n:5.1f}%  {lost:5} {gained:5}" if was else f"{100 * ok / n:5.1f}%"
        print(line)
    for name, v in (("after", lat), ("before", lat0)):
        if v:
            v = sorted(v)
            print(f"verdict after the strike, right chords ({name}): median {v[len(v) // 2]:.0f} ms, 90% within {v[9 * len(v) // 10]:.0f} ms")


if __name__ == "__main__":
    main()
