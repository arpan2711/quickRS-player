"""Chord-hearing bench: each prototype's trade-off curve from proto.py's rows (P61.31).

Right playing = the chords of the kinds in --right (played whole, or with a string or the root left out but two
strings of different notes still sounding); one string = the kinds in --wrong. For each feature and threshold: the
share of right chords a veto below the threshold would take away, against the share of one-string chords it leaves.

    python -I tools/chordbench/curves.py ROWS.csv [--right full,drop1,...] [--wrong root,octaves] [--by fam]
"""

import argparse
import csv
import site

site.addsitedir(site.getusersitepackages())
import numpy as np  # noqa: E402

FEATS = ["wit", "wit0", "off", "nacf", "glr"]


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("rows")
    ap.add_argument("--right", default="full,drop1,noroot,low2,top2,top3,pow3,pow2,pow3_nooct")
    ap.add_argument("--wrong", default="root,pow3_root,pow2_root,octaves,pow3_nofifth")
    ap.add_argument("--players", default="")
    ap.add_argument("--by", default="")
    ap.add_argument("--lose", default="0.002,0.005,0.01,0.02,0.05")
    a = ap.parse_args()
    rows = list(csv.DictReader(open(a.rows, encoding="utf-8")))
    feats = [f for f in FEATS if rows and f in rows[0]]
    if a.players:
        rows = [r for r in rows if r["player"] in a.players.split(",")]
    # what counts is what sounded: two different notes (right) or one note, with or without its octaves (one string)
    kinds = a.right.split(",") + a.wrong.split(",")
    series = {0, 12, 19, 24, 28, 31, 34, 36}

    def two(r):
        if r.get("kept"):
            kept = [int(m) for m in r["kept"].split()]
            return any((m - kept[0]) not in series for m in kept)
        return int(r["classes"]) - int(r["lost"]) >= 2

    right = [r for r in rows if r["kind"] in kinds and two(r)]
    wrong = [r for r in rows if r["kind"] in kinds and not two(r) and int(r["classes"]) >= 2]
    print(f"{len(right)} right chords, {len(wrong)} one-string chords")
    for kind in sorted({r["kind"] for r in rows}):
        sel = [r for r in rows if r["kind"] == kind]
        print(f"  {kind:14} n {len(sel):5}  " + "  ".join(f"{f} median {np.median([float(r[f]) for r in sel]):.4f}" for f in feats))
    groups = [("all", right, wrong)]
    if a.by:
        for k in sorted({r[a.by] for r in rows}):
            groups.append((f"{a.by}={k}", [r for r in right if r[a.by] == k], [r for r in wrong if r[a.by] == k]))
    for name, rt, wr in groups:
        if not rt or not wr:
            continue
        print(f"\n{name}: {len(rt)} right, {len(wr)} one-string")
        for f in feats:
            x = np.array([float(r[f]) for r in rt])
            y = np.array([float(r[f]) for r in wr])
            if (x < -0.5).all() or len(x[x >= -0.5]) == 0:
                continue
            ok = x >= -0.5 if f == "glr" else np.ones(len(x), bool)
            oky = y >= -0.5 if f == "glr" else np.ones(len(y), bool)
            x, y = x[ok], y[oky]
            if not len(x) or not len(y):
                continue
            # area under the curve: how often a right chord scores above a one-string one
            order = np.concatenate([x, y]).argsort().argsort()
            auc = (order[: len(x)].sum() - len(x) * (len(x) - 1) / 2) / (len(x) * len(y))
            line = f"  {f:5} AUC {auc:.4f} |"
            for lose in [float(q) for q in a.lose.split(",")]:
                th = np.quantile(x, lose)
                line += f" lose {100 * np.mean(x < th):4.1f}% -> left {100 * np.mean(y >= th):5.1f}% (th {th:.4f}) |"
            print(line)
            th0 = x.min()
            print(f"        no right chord lost at th {th0:.4f}: one-string left {100 * np.mean(y >= th0):.1f}%")


if __name__ == "__main__":
    main()
