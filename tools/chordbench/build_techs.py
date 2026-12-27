"""Chord-hearing bench, a real electric guitar's strummed chords, DI (P61.31): right playing only.

Guitar-TECHS (Pedroza et al., ICASSP 2025; https://zenodo.org/records/14963133, CC BY 4.0) has two players' chord
sets recorded dry (`audio/directinput`), each string's notes as MIDI from a hexaphonic MIDI pickup (one track a
string, the first the high E; the set's notes say audio and MIDI may be up to 100 ms apart, inside the scorer's
window). Every chord here was really played whole, so each one a change stops crediting is right playing punished.
Nothing of the set goes into git.

    python -I tools/chordbench/build_techs.py TECHS_DIR OUT_DIR

TECHS_DIR holds P1_chords/ and P2_chords/ (audio/directinput/*.wav, midi/*.mid). Output as build.py's.
"""

import json
import os
import site
import struct
import sys

site.addsitedir(site.getusersitepackages())
import numpy as np  # noqa: E402
from scipy.io import wavfile  # noqa: E402
from scipy.signal import resample_poly  # noqa: E402

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from build_egfx import read_wav  # noqa: E402

OPEN = [40, 45, 50, 55, 59, 64]
RATE = 48000
CONDITIONS = [("soft", {"gain_db": -24.0}), ("drive", {"drive": 12.0})]


def varlen(d, i):
    v = 0
    while True:
        c = d[i]
        i += 1
        v = (v << 7) | (c & 127)
        if c < 128:
            return v, i


def midi_notes(path):
    """[(seconds, track, pitch)] of a MIDI file's note-ons (one tempo, as these files have)."""
    b = open(path, "rb").read()
    if b[:4] != b"MThd":
        raise ValueError("not MIDI: " + path)
    ntr, div = struct.unpack(">HH", b[10:14])
    pos, tempo, out = 14, 500000, []
    for tr in range(ntr):
        ln = struct.unpack(">I", b[pos + 4 : pos + 8])[0]
        d = b[pos + 8 : pos + 8 + ln]
        pos += 8 + ln
        i, tick, status = 0, 0, 0
        while i < len(d):
            dv, i = varlen(d, i)
            tick += dv
            if d[i] & 0x80:
                status = d[i]
                i += 1
            if status == 0xFF:
                typ = d[i]
                ln2, i = varlen(d, i + 1)
                if typ == 0x51:
                    tempo = int.from_bytes(d[i : i + ln2], "big")
                i += ln2
            elif status in (0xF0, 0xF7):
                ln2, i = varlen(d, i)
                i += ln2
            else:
                n = 1 if status & 0xF0 in (0xC0, 0xD0) else 2
                if status & 0xF0 == 0x90 and d[i + 1] > 0:
                    out.append((tick, tr, d[i]))
                i += n
    return sorted((t * tempo / 1e6 / div, tr, p) for t, tr, p in out)


def main():
    src, out = sys.argv[1], sys.argv[2]
    os.makedirs(os.path.join(out, "wav"), exist_ok=True)
    lines = []
    for pi, player in enumerate(["P1_chords", "P2_chords"]):
        for mid in sorted(os.listdir(os.path.join(src, player, "midi"))):
            if not mid.endswith(".mid") or mid.startswith("."):
                continue
            name = mid[5:-4]
            wavp = os.path.join(src, player, "audio", "directinput", f"directinput_{name}.wav")
            if not os.path.exists(wavp):
                continue
            notes = [(t, 6 - tr, p) for t, tr, p in midi_notes(os.path.join(src, player, "midi", mid)) if 1 <= tr <= 6]
            notes = [(t, s, p) for t, s, p in notes if 0 <= p - OPEN[s] <= 22]
            events = []
            for t, s, p in notes:
                e = events[-1] if events else None
                # these chords are rolled slowly (up to 0.3 s over the strings); a string told twice in one chord
                # is the MIDI pickup settling: its last pitch is the note
                if e and t - e["last"] <= 0.13 and t - e["t"] <= 0.4:
                    e["notes"] = [q for q in e["notes"] if q[0] != s] + [(s, p)]
                    e["strings"].add(s)
                    e["last"] = t
                else:
                    events.append({"t": t, "last": t, "notes": [(s, p)], "strings": {s}})
            rate, x = read_wav(wavp)
            if rate != RATE:
                x = resample_poly(x, RATE, rate).astype(np.float32)
            x *= 0.5 / max(float(np.abs(x).max()), 1e-9)
            chart, judged = [], []
            for i, e in enumerate(events):
                e["notes"].sort()
                chart.append([round(e["t"], 4), [[s, p - OPEN[s]] for s, p in e["notes"]]])
                gap = e["t"] - events[i - 1]["last"] if i else 9.0
                judged.append(
                    {
                        "e": i,
                        "on": bool(len(e["notes"]) >= 2 and gap >= 0.25),
                        "n": len(e["notes"]),
                        "low": min(p for _, p in e["notes"]),
                        "fam": name.split("_", 1)[1] if "_" in name else name,
                        "classes": len({p % 12 for _, p in e["notes"]}),
                        "lost": 0,
                        "spread": round(e["last"] - e["t"], 3),
                    }
                )
            wav = f"wav/{player}_{name}.wav"
            wavfile.write(os.path.join(out, wav), RATE, (x * 32767.0).astype(np.int16))
            base = {"id": f"{player}_{name}", "wav": wav, "player": pi, "excerpt": name, "kind": "full"}
            lines.append({**base, "cond": "clean", "events": chart, "judged": judged})
            for cond, fields in CONDITIONS:
                lines.append({**base, "id": f"{player}_{name}.{cond}", "cond": cond, **fields, "events": chart, "judged": judged})
            print(player, name, len(events), "events", sum(j["on"] for j in judged), "chords", flush=True)
    with open(os.path.join(out, "scenarios.jsonl"), "w", encoding="utf-8") as f:
        for line in lines:
            f.write(json.dumps(line) + "\n")


if __name__ == "__main__":
    main()
