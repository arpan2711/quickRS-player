"""Chord-hearing bench, real playing under stress (P61.33): GuitarSet's strums and Guitar-TECHS's chords (the WAVs
build.py and build_techs.py made) far out of tune, through amp presets, at other speeds; and Guitar-TECHS's 12 pieces of
music (P3_music: DI and an amp's microphone), never used to tune anything. All right playing, but for GuitarSet's `!` kinds.

    python -I tools/chordbench/real_stress.py GS_DIR TECHS_DIR P3_MUSIC_DIR OUT_DIR
"""

import json
import os
import site
import sys

site.addsitedir(site.getusersitepackages())
import numpy as np  # noqa: E402
from scipy.io import wavfile  # noqa: E402

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from build_egfx import OPEN, read_wav  # noqa: E402
from build_techs import midi_notes  # noqa: E402

CONDS = [("clean", {}), ("-40c", {"cents": -40.0}), ("+40c", {"cents": 40.0}), ("-30c", {"cents": -30.0}), ("+30c", {"cents": 30.0}),
         ("Crunch", {"board": "Crunch"}), ("Metal", {"board": "Metal"}), ("Clean amp", {"board": "Clean"}), ("fuzz", {"drive": 150.0}),
         ("half speed", {"speed": 0.5})]


def main():
    gs, techs, p3, out = sys.argv[1:5]
    os.makedirs(os.path.join(out, "wav"), exist_ok=True)
    lines = []
    for src, tag, kinds in [(gs, "gs", {"full": "full", "pow2": "pow2", "pow3": "pow3", "pow2_root": "pow2!"}), (techs, "techs", {"full": "full"})]:
        for ln in open(os.path.join(src, "scenarios.jsonl"), encoding="utf-8"):
            v = json.loads(ln)
            if v["cond"] != "clean" or v["kind"] not in kinds:
                continue
            v["wav"] = os.path.join(src, v["wav"]).replace("\\", "/")
            v["kind"] = tag + " " + kinds[v["kind"]]
            for cond, f in CONDS:
                lines.append({**v, "id": f"{tag}.{v['id']}.{cond}", "cond": cond, **f})
    for k in range(1, 13):
        notes = [(t, 6 - tr, p) for t, tr, p in midi_notes(os.path.join(p3, "midi", f"midi_{k:02}.mid")) if 1 <= tr <= 6]
        ev = []
        for t, s, p in notes:
            if not 0 <= p - OPEN[s] <= 22:
                continue
            e = ev[-1] if ev else None
            if e and t - e["last"] <= 0.05 and t - e["t"] <= 0.15 and s not in e["n"]:
                e["n"][s] = p
                e["last"] = t
            else:
                ev.append({"t": t, "last": t, "n": {s: p}})
        chart = [[round(e["t"], 4), [[s, p - OPEN[s]] for s, p in sorted(e["n"].items())]] for e in ev]
        judged = [{"e": i, "on": len(e["n"]) >= 2, "n": len(e["n"]), "low": min(e["n"].values())} for i, e in enumerate(ev)]
        for mic in ("directinput", "micamp"):
            rate, x = read_wav(os.path.join(p3, "audio", mic, f"{mic}_{k:02}.wav"))
            x = x * (0.5 / np.abs(x).max())
            w = f"wav/p3_{mic}_{k:02}.wav"
            wavfile.write(os.path.join(out, w), rate, (x * 32767).astype(np.int16))
            for cond, f in CONDS:
                if mic == "micamp" and "board" in f:
                    continue
                lines.append({"id": f"p3.{mic}.{k}.{cond}", "wav": w, "player": 9, "excerpt": str(k), "kind": "p3 " + mic, "cond": cond, **f,
                              "events": chart, "judged": judged})
    with open(os.path.join(out, "scenarios.jsonl"), "w", encoding="utf-8") as f:
        f.writelines(json.dumps(v) + "\n" for v in lines)
    print(len(lines), "scenarios")


if __name__ == "__main__":
    main()
