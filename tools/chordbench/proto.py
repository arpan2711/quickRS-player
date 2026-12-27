"""Chord-hearing bench, the study's prototypes (P61.31): features of each chord the live scorer credited.

For every judged chord of a bench folder (build.py / build_egfx.py) that `quickrs-cli chords --real` credited, on
the window the scorer heard it in (15 ms after the pluck, 110 ms), this computes what each approach of the study
measures of "more than one string sounded", and writes one row per chord to OUT (CSV):

  wit    A: the weakest "witness" over every one-string reading of the chord (wit0: every reading, wit: only the
         readings whose string shows its fundamental): the strongest true peak at another
         charted note's partial that is off that string's own (stretched) harmonic series, over the strongest
         peak at any charted partial
  off    B: the least share of the spectrum's energy (60-2000 Hz) off one charted note's series
  nacf   B': the highest normalised autocorrelation at a charted note's period (1: one periodic string)
  glr    C: least squares in the time domain: the least share of the window's energy that the other notes' partials
         explain once one note's whole series (its stretch fitted) is taken out
  even   D: for the lowest note, how far its even partials sit from where its odd ones put them (Hz, rms): a
         second string an octave up moves them (inharmonicity)

    python -I tools/chordbench/proto.py DIR OUT.csv [--kinds full,root] [--conds clean] [--every 1] [--glr]
"""

import argparse
import csv
import json
import os
import site

site.addsitedir(site.getusersitepackages())
import numpy as np  # noqa: E402
from scipy.io import wavfile  # noqa: E402
from scipy.signal import resample_poly  # noqa: E402

RATE = 48000
OPEN = [40, 45, 50, 55, 59, 64]
WIN = int(0.11 * RATE)
SKIP = int(0.015 * RATE)
NFFT = 32768
BINHZ = RATE / NFFT
HANN = np.hanning(WIN)
BMAX = 6e-4  # the stiffest string allowed for (a wound low E high up the neck)


def hz(m):
    return 440.0 * 2 ** ((m - 69) / 12)


def spectrum(x):
    return np.abs(np.fft.rfft(x * HANN, NFFT))


def refine(mag, j):
    if j <= 0 or j + 1 >= len(mag):
        return float(j)
    a, b, c = np.log(np.maximum(mag[j - 1 : j + 2], 1e-30))
    den = a - 2 * b + c
    return j + (float(np.clip(0.5 * (a - c) / den, -0.5, 0.5)) if den < 0 else 0.0)


def true_peak(mag, f, tol):
    """(frequency, magnitude) of the loudest local maximum within tol of f, or None."""
    lo, hi = max(int(np.ceil(f * (1 - tol) / BINHZ)), 2), int(f * (1 + tol) / BINHZ) + 1
    if hi + 1 >= len(mag) or lo > hi:
        return None
    seg = mag[lo : hi + 1]
    ok = (seg >= mag[lo - 1 : hi]) & (seg >= mag[lo + 1 : hi + 2])
    if not ok.any():
        return None
    i = lo + int(np.argmax(np.where(ok, seg, -1.0)))
    return refine(mag, i) * BINHZ, float(mag[i])


def tuned(mag, f0):
    best = None
    for h in (1, 2):
        p = true_peak(mag, h * f0, 0.03)
        if p and (best is None or p[1] > best[1]):
            best = (p[0] / h, p[1])
    return best[0] if best else f0


def on_series(f, f0, guard):
    """Whether f is within guard Hz of a partial of a string at f0, however stiff (0..BMAX)."""
    k = max(round(f / f0), 1)
    for kk in (k - 1, k, k + 1):
        if kk < 1:
            continue
        lo = kk * f0 - min(guard, f0 / 3)
        hi = kk * f0 * np.sqrt(1 + BMAX * kk * kk) + min(guard, f0 / 3)
        if lo <= f <= hi:
            return True
    return False


def witness(mag, midis, shift, guard=24.0, top=2000.0, partials=4, plausible=0.05):
    """A: min over notes r of the strongest peak of another note's partial off r's series, over the reference."""
    f0 = [hz(m) * shift for m in midis]
    own = [true_peak(mag, h * f, 0.02) for f in f0 for h in range(1, partials + 1) if h * f <= top]
    ref = max([p[1] for p in own if p], default=0.0)
    if ref <= 0:
        return 0.0
    worst = None
    for r, fr in enumerate(f0):
        # a string that is the only one sounding shows its fundamental
        base = true_peak(mag, fr, 0.02)
        if plausible > 0 and (base is None or base[1] < plausible * ref):
            continue
        fr = tuned(mag, fr)
        best = 0.0
        for j, fj in enumerate(f0):
            if j == r:
                continue
            for h in range(1, partials + 1):
                if h * fj > top:
                    break
                p = true_peak(mag, h * fj, 0.02)
                if p and not on_series(p[0], fr, guard):
                    best = max(best, p[1] / ref)
        worst = best if worst is None else min(worst, best)
    # no one-string reading to test: nothing against the chord
    return 1.0 if worst is None else worst


def off_series(mag, midis, shift, guard=14.0):
    """B: min over notes r of the energy share (60-2000 Hz) off r's series."""
    lo, hi = int(60 / BINHZ), int(2000 / BINHZ)
    f = np.arange(lo, hi) * BINHZ
    e = mag[lo:hi] ** 2
    tot = float(e.sum())
    if tot <= 0:
        return 0.0
    worst = 1.0
    for m in midis:
        fr = tuned(mag, hz(m) * shift)
        k = np.maximum(np.round(f / fr), 1)
        on = (f >= k * fr - guard) & (f <= k * fr * np.sqrt(1 + BMAX * k * k) + guard)
        worst = min(worst, float(e[~on].sum()) / tot)
    return worst


def nacf(x, midis, shift):
    """B': max over notes r of the normalised autocorrelation at r's period (searched 2% either way)."""
    y = x - x.mean()
    spec = np.fft.rfft(y, 2 * len(y))
    ac = np.fft.irfft(np.abs(spec) ** 2)[: len(y)]
    # the unbiased estimate: each lag over the samples it has
    ac = ac / np.maximum(len(y) - np.arange(len(y)), 1)
    best = 0.0
    for m in midis:
        lag = RATE / (hz(m) * shift)
        a, b = int(lag * 0.98), int(lag * 1.02) + 2
        if b < len(ac) // 2:
            best = max(best, float(ac[a:b].max() / max(ac[0], 1e-20)))
    return best


def glr(x, mag, midis, shift, top=2500.0):
    """C: min over the two lowest notes r of the energy share the other notes' partials add to r's own series."""
    n = len(x)
    t = np.arange(n) / RATE
    xw = x * HANN
    tot = float(xw @ xw)
    if tot <= 0:
        return 0.0
    f0 = [tuned(mag, hz(m) * shift) for m in midis]

    def atoms(freqs):
        ph = 2 * np.pi * np.outer(t, freqs)
        return np.hstack([np.cos(ph), np.sin(ph)]) * HANN[:, None]

    def resid(a):
        c, *_ = np.linalg.lstsq(a, xw, rcond=None)
        e = xw - a @ c
        return float(e @ e)

    worst = None
    order = np.argsort(midis)[:2]
    for r in order:
        best = None
        for b in (0.0, 5e-5, 1.5e-4, 3e-4):
            k = np.arange(1, int(top / f0[r]) + 1)
            own = k * f0[r] * np.sqrt(1 + b * k * k)
            e = resid(atoms(own))
            if best is None or e < best[0]:
                best = (e, own)
        e_r, own = best
        extra = []
        for j, fj in enumerate(f0):
            if j == r:
                continue
            for h in range(1, 7):
                f = h * fj
                if f > top:
                    break
                if np.min(np.abs(own - f)) > 9.0 and all(abs(f - q) > 9.0 for q in extra):
                    extra.append(f)
        g = 0.0 if not extra else (e_r - resid(atoms(np.concatenate([own, extra])))) / tot
        worst = g if worst is None else min(worst, g)
    return worst or 0.0


def even_shift(mag, midis, shift):
    """D: rms distance (Hz) of the lowest note's even partials from the stretched series its odd ones fit."""
    f0 = tuned(mag, hz(min(midis)) * shift)
    odd, even = [], []
    for k in range(1, 25):
        if k * f0 > 3000:
            break
        p = true_peak(mag, k * f0 * (1 + 1e-4 * k * k), 0.012)
        if p:
            (odd if k % 2 else even).append((k, p[0]))
    if len(odd) < 4 or len(even) < 3:
        return -1.0
    k = np.array([q[0] for q in odd], dtype=float)
    f = np.array([q[1] for q in odd])
    # f/k = f0 (1 + B k^2 / 2): a line in k^2
    slope, icpt = np.polyfit(k * k, f / k, 1)
    d = [fe - ke * (icpt + slope * ke * ke) for ke, fe in even]
    return float(np.sqrt(np.mean(np.square(d))))


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("dir")
    ap.add_argument("out")
    ap.add_argument("--results", default="")
    ap.add_argument("--kinds", default="")
    ap.add_argument("--conds", default="clean")
    ap.add_argument("--every", type=int, default=1)
    ap.add_argument("--players", default="")
    ap.add_argument("--glr", action="store_true")
    # no verdicts: every judged chord, heard from where the chart has it (the builders know the true onsets)
    ap.add_argument("--oracle", action="store_true")
    a = ap.parse_args()
    scen = {}
    with open(os.path.join(a.dir, "scenarios.jsonl"), encoding="utf-8") as f:
        for line in f:
            v = json.loads(line)
            scen[v["id"]] = v
    rows = []
    count = 0
    if a.oracle:
        source = [json.dumps({"id": k, "groups": [[j["e"], "hit", 0, 0] for j in v["judged"]]}) for k, v in scen.items()]
    else:
        with open(a.results or os.path.join(a.dir, "results.jsonl"), encoding="utf-8") as f:
            source = f.readlines()
    if True:
        for line in source:
            res = json.loads(line)
            v = scen[res["id"]]
            if a.kinds and v["kind"] not in a.kinds.split(","):
                continue
            if a.conds and v["cond"] not in a.conds.split(","):
                continue
            if a.players and str(v["player"]) not in a.players.split(","):
                continue
            rate, x = wavfile.read(os.path.join(a.dir, v["wav"]))
            x = x.astype(np.float64) / 32768.0
            faster = 2 ** (v.get("cents", 0.0) / 1200)
            if faster != 1.0:
                x = resample_poly(x, RATE, int(round(RATE * faster)))
            x = x * 10 ** (v.get("gain_db", 0.0) / 20)
            if v.get("drive", 0.0) > 0:
                x = 0.5 * np.tanh(x * v["drive"])
            tune = v.get("tuning", 0)
            judged = {j["e"]: j for j in v["judged"]}
            for e, state, dt, _ in res["groups"]:
                j = judged.get(e)
                if not j or not j["on"] or j["n"] < 2 or state not in ("hit", "late", "early"):
                    continue
                count += 1
                if count % a.every:
                    continue
                t, notes = v["events"][e]
                midis = [OPEN[s] + fr + tune for s, fr in notes]
                p = int(round((t / faster + dt / 1000.0) * RATE))
                feats = None
                for later in (0.0, 0.03, 0.06):
                    at = p + SKIP + int(later * RATE)
                    if at + WIN > len(x) or at < 0:
                        continue
                    w = x[at : at + WIN]
                    mag = spectrum(w)
                    cur = [
                        witness(mag, midis, 1.0),
                        witness(mag, midis, 1.0, plausible=0.0),
                        off_series(mag, midis, 1.0),
                        -nacf(w, midis, 1.0),
                        glr(w, mag, midis, 1.0) if a.glr and later == 0.0 else -1.0,
                        even_shift(mag, midis, 1.0) if later == 0.0 else -1.0,
                    ]
                    # the scorer credits a chord if any of the three windows passes: the best of each feature
                    feats = cur if feats is None else [max(q, c) for q, c in zip(feats, cur)]
                if feats is None:
                    continue
                rows.append(
                    [v["id"], v["player"], v["kind"], v["cond"], e, j["n"], j["low"], j.get("fam", ""), j.get("classes", 0), j.get("lost", 0), " ".join(str(m) for m in j.get("kept", []))]
                    + [round(q, 5) for q in feats]
                )
            print(res["id"], len(rows), flush=True)
    with open(a.out, "w", newline="", encoding="utf-8") as f:
        w = csv.writer(f)
        w.writerow(["id", "player", "kind", "cond", "e", "n", "low", "fam", "classes", "lost", "kept", "wit", "wit0", "off", "nacf", "glr", "even"])
        w.writerows(rows)


if __name__ == "__main__":
    main()
