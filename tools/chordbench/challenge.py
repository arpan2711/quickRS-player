"""Chord-hearing bench, right playing under stress (P61.33): what a real player does that the other benches don't.

Built from EGFxSet's real strings as build_egfx.py is (same data, licence and mixing), but shaped into palm-muted
chugs, staccato and funk stabs, slow rolls, weak strings, high frets, low tunings, a capo, a guitar well out of tune,
strings left ringing, slides, bends and hammer-ons, double stops of every interval, and effects or noise before the
input. Palm mutes, slides and bends are the real strings damped or repitched in software. Every `right` kind is right
playing: a chord a change stops crediting there is a player wrongly failed. Kinds ending in `!` are only the root
string struck under the same conditions.

    python -I tools/chordbench/challenge.py EGFX_CLEAN_DIR OUT_DIR [--seed 1] [--only KIND]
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
from scipy.signal import butter, resample_poly, sosfilt, stft, istft  # noqa: E402

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from build_egfx import OPEN, load, read_wav  # noqa: E402

SR = 48000
PICKUPS = ["Bridge", "Bridge-Middle", "Middle", "Middle-Neck", "Neck"]


def sh(text, up=0):
    """'x32010' or 'x,10,12,12,x,x' as [(string, fret)], moved `up` frets."""
    t = text.split(",") if "," in text else list(text)
    return [(s, int(f) + up) for s, f in enumerate(t) if f != "x"]


def power(lo=0, hi=9, strings=(0, 1), three=(True, False)):
    out = []
    for s in strings:
        for f in range(lo, hi + 1):
            for t in three:
                c = [(s, f), (s + 1, f + 2)] + ([(s + 2, f + 2)] if t else [])
                out.append(c)
    return out


OPENS = [sh(s) for s in "x32010 320003 xx0232 022000 x02210 022100 x02220 xx0231 320033 x02200 x02230 xx0230 xx0233 "
         "x32030 022030 x02010 320001 x21202 xx0212 xx0211 x32033 020000".split()]
BARRES = [sh(s, f) for s in ["022100", "022000", "x02220", "x02210", "020100", "020000", "x02020", "x02120"] for f in range(1, 9)]
TRIADS = [sh(s, f) for s in ["xxx010", "xxx021", "xx231x", "xx020x", "xx201x", "xxx232", "xxx033", "xx200x", "xx121x", "xxx222"]
          for f in range(3, 11)]
FUNK = [sh(s, f) for s in ["x1011x", "xx1011", "xx0111", "xx0101", "xx1012", "xx0010", "xxx010", "xxx121"] for f in range(4, 11)]
ALL = OPENS + BARRES + TRIADS + power()

INTERVALS = {3: "m3", 4: "M3", 5: "4th", 7: "5th", 8: "m6", 9: "M6", 10: "m10-8", 12: "8ve", 15: "m10", 16: "M10", 19: "12th",
             2: "2nd", 1: "semitone"}


def doubles(iv):
    out = []
    for a in range(6):
        for b in range(a + 1, min(a + 4, 6)):
            for f in range(0, 15):
                g = OPEN[a] + f + iv - OPEN[b]
                if 0 <= g <= 17 and (abs(g - f) <= 4 or f == 0 or g == 0):
                    out.append([(a, f), (b, g)])
    return out


def load_mutes(path):
    """A palm-muted note of every fret (Guitar-TECHS, `directinput_PalmMute.wav`: strings low to high, one every 4 s;
    the second player left out the A, D, G and B strings' open notes)."""
    rate, x = read_wav(path)
    assert rate == SR
    notes, bad = {}, 0
    skip = [1, 2, 3, 4] if len(x) < 540 * SR else []
    order = [(s, f) for s in range(6) for f in range(23) if f or s not in skip]
    for i, (s, f) in enumerate(order):
        a = int(i * 4.0 * SR)
        w = x[a : a + int(3.5 * SR)]
        if len(w) < SR:
            continue
        env = np.convolve(np.abs(w), np.ones(96) / 96, "same")
        on = int(np.argmax(env > 0.2 * env.max()))
        w = w[max(on - 192, 0) :]
        v = w[480 : 480 + 9600]
        mag = np.abs(np.fft.rfft(v * np.hanning(len(v)), 65536))
        f0 = 440.0 * 2 ** ((OPEN[s] + f - 69) / 12)
        best = max(mag[int(f0 * h * 0.975 * 65536 / SR) : int(f0 * h * 1.025 * 65536 / SR) + 1].max() for h in (1, 2))
        if best < 0.5 * mag[60:4000].max():
            bad += 1
            continue
        notes[(s, f)] = (w / np.abs(w).max()).astype(np.float32)
    print(os.path.basename(os.path.dirname(os.path.dirname(os.path.dirname(path)))), len(notes), "muted notes,", bad, "left out")
    return notes


class Strings:
    def __init__(self, src):
        self.src, self.sets, self.cache = src, {}, {}

    def pick(self, p):
        if p not in self.sets:
            self.sets[p] = load_mutes(p) if p.endswith(".wav") else load(self.src, p)
        return self.sets[p]

    def note(self, p, s, f, cents=0.0, pm=None):
        """String s at fret f, `cents` off (a retuned string), palm-muted to `pm` seconds of decay (60 dB)."""
        k = (p, s, f, round(cents), pm)
        if k in self.cache:
            return self.cache[k]
        x = self.pick(p).get((s, f))
        if x is None:
            return None
        x = x[: int(2.5 * SR)]
        if cents:
            r = 2 ** (cents / 1200)
            x = np.interp(np.arange(0, len(x) - 1, r), np.arange(len(x)), x).astype(np.float32)
        if pm:
            # a palm on the bridge: the whole string dies in `pm`, its upper partials several times faster
            fr, tt, z = stft(x, SR, nperseg=512, noverlap=384)
            t60 = pm / (1 + (fr[:, None] / 900.0) ** 1.2)
            x = istft(z * 10 ** (-3 * np.maximum(tt[None, :] - 0.004, 0) / t60), SR, nperseg=512, noverlap=384)[1].astype(np.float32)
        if len(self.cache) > 4000:
            self.cache.clear()
        self.cache[k] = x
        return x


def warp(x, curve):
    """x with its pitch moved by curve(t) semitones."""
    t = np.arange(len(x)) / SR
    pos = np.cumsum(2 ** (np.array([0.0] + list(curve(t[1:]))) / 12))
    pos = pos[pos < len(x) - 1]
    return np.interp(pos, np.arange(len(x)), x).astype(np.float32)


class Take:
    """A run of strikes and the chart they're judged against."""

    def __init__(self, st, pickup, r, tuning=None, cents=0.0, capo=0):
        self.st, self.p, self.r = st, pickup, r
        self.tuning, self.cents, self.capo = tuning or [0] * 6, cents, capo
        self.parts, self.chart, self.judged, self.end = [], [], [], 0.0

    def strike(self, t, notes, chart=None, on=True, spread=None, up=False, dur=0.7, pm=None, level=1.0, jitter=4.0, gains=None,
               curve=None, detune=0.0, delays=None, techs=None, late=0.0, fade=0.02, soft=0.0):
        r = self.r
        spread = r.uniform(0.004, 0.03) if spread is None else spread
        order = sorted(notes, reverse=up)
        n = max(len(order) - 1, 1)
        for i, nt in enumerate(order):
            c = 100 * self.tuning[nt[0]] + self.cents + (r.uniform(-detune, detune) if detune else 0)
            f = nt[1] + (self.capo if nt[1] == 0 else 0)
            x = self.st.note(self.p, nt[0], f, c, pm)
            if x is None:
                return False
            d = delays[i] if delays else spread * i / n
            x = x[: int((dur + 0.35) * SR)]
            if curve:
                x = warp(x, curve if callable(curve) else curve.get(nt[0], lambda t: 0 * t))
            x = x[: int(max(dur - d, 0.03) * SR)].copy()
            k = min(int(fade * SR), len(x))
            x[-k:] *= np.linspace(1, 0, k, dtype=np.float32)
            if soft:
                k = min(int(soft * SR), len(x))
                x[:k] *= np.linspace(0, 1, k, dtype=np.float32)
            g = level * 10 ** (r.uniform(-jitter, jitter) / 20 + (gains or {}).get(nt[0], 0) / 20)
            self.parts.append((t + late + d, x * g))
        self.end = max(self.end, t + dur)
        ch = notes if chart is None else chart
        if ch:
            self.chart.append([round(t, 4), [[s, f] + ([techs[s]] if techs and s in techs else []) for s, f in ch]])
            self.judged.append({"e": len(self.chart) - 1, "on": on, "n": len(ch), "low": min(OPEN[s] + f + self.tuning[s] for s, f in ch),
                                "played": len(notes)})
        return True

    def audio(self):
        y = np.zeros(int((self.end + 1.0) * SR), dtype=np.float32)
        for t, x in self.parts:
            a = int(t * SR)
            y[a : a + len(x)] += x[: max(len(y) - a, 0)]
        return y * (0.5 / max(float(np.abs(y).max()), 1e-9))


def damped_run(tk, shapes, gap, n=40, root=False, **kw):
    r = tk.r
    t = 0.5
    for _ in range(n):
        s = r.choice(shapes)
        k = {a: (b(r) if callable(b) and a != "curve" else b) for a, b in kw.items()}
        k.setdefault("dur", gap - 0.03)
        k.setdefault("up", r.random() < 0.3)
        k.setdefault("level", r.choice([0.4, 0.7, 1.0]))
        if tk.strike(t, s[:1] if root else s, chart=s, **k):
            t += gap


def chug_run(tk, shapes, gap, root=False, n=64, pm=lambda r: r.uniform(0.12, 0.3), dur=None, up=False, scratch=False, **kw):
    """The same shape struck 4-8 times at `gap`, then the next."""
    r = tk.r
    t, i = 0.5, 0
    while i < n:
        s = r.choice(shapes)
        lvl = r.choice([0.5, 1.0])
        p = pm(r) if pm else None
        for k in range(r.choice([4, 6, 8])):
            if scratch and r.random() < 0.3:
                tk.strike(t, s, chart=[], pm=0.03, dur=min(gap, 0.08), level=lvl * 0.6, up=k % 2 == 1)
            elif tk.strike(t, s[:1] if root else s, chart=s, pm=round(p, 2) if p else None, spread=r.uniform(0.002, 0.012), dur=dur(r) if dur else gap,
                           level=lvl * r.uniform(0.7, 1.0), up=up and k % 2 == 1, late=r.uniform(-0.008, 0.008), fade=0.01, **kw):
                i += 1
            t += gap
        t += gap


# ---- effects before the input

def fuzz(x):
    y = np.clip(60 * x + 0.15, -0.6, 1.0)
    return sosfilt(butter(1, [70, 5000], "band", fs=SR, output="sos"), y).astype(np.float32) * 0.5


def hard(x):
    y = np.tanh(150 * sosfilt(butter(2, 90, "high", fs=SR, output="sos"), x))
    return sosfilt(butter(2, 4500, fs=SR, output="sos"), y).astype(np.float32) * 0.5


def comp(x):
    """8:1 over -35 dBFS, 3 ms attack, 120 ms release."""
    env, out, e = np.abs(x), np.empty_like(x), 0.0
    a, b = np.exp(-1 / (0.003 * SR)), np.exp(-1 / (0.12 * SR))
    th = 10 ** (-35 / 20)
    g = np.empty_like(x)
    for i, v in enumerate(env):
        e = v + (a if v > e else b) * (e - v)
        g[i] = 1.0 if e < th else (e / th) ** (1 / 8 - 1)
    out = x * g
    return (out * 0.4 / max(np.abs(out).max(), 1e-9)).astype(np.float32)


def hum(db, base=50):
    def f(x, r):
        t = np.arange(len(x)) / SR
        h = sum(a * np.sin(2 * np.pi * base * k * t + r.uniform(0, 6)) for k, a in [(1, 1), (2, 0.7), (3, 0.8), (4, 0.3), (5, 0.5), (7, 0.35), (9, 0.2), (11, 0.15)])
        return (x + h / np.abs(h).max() * 0.5 * 10 ** (db / 20)).astype(np.float32)
    return f


def noise(db):
    def f(x, r):
        w = np.random.default_rng(r.randrange(1 << 30)).standard_normal(len(x))
        return (x + w * 0.5 * 10 ** (db / 20) / 3).astype(np.float32)
    return f


def lowcut(hz):
    return lambda x: sosfilt(butter(2, hz, "high", fs=SR, output="sos"), x).astype(np.float32)


# ---- the kinds: name -> builder(take factory, r) returning takes with extra scenario fields

def kinds(mutes=False):
    K = {}

    def run(name, shapes, root_too=True, fields=None, post=None, mk=None, fn=damped_run, **kw):
        for root in (False, True) if root_too else (False,):
            K[name + ("!" if root else "")] = dict(shapes=shapes, root=root, fields=fields or {}, post=post, mk=mk or {}, fn=fn, kw=kw)

    P = power()
    for bpm, div in [(120, 2), (150, 2), (180, 2), (120, 4), (150, 4), (180, 4)]:
        run(f"pmchug {bpm}/{4 * div}", P, fn=chug_run, gap=60 / bpm / div)
        run(f"chug {bpm}/{4 * div}", P, fn=chug_run, gap=60 / bpm / div, pm=None)
    run("staccato power", P, gap=0.5, dur=lambda r: r.uniform(0.05, 0.11))
    run("staccato chords", OPENS + BARRES + TRIADS, gap=0.5, dur=lambda r: r.uniform(0.05, 0.11))
    run("funk 100/16", FUNK, fn=chug_run, gap=0.15, pm=None, dur=lambda r: r.uniform(0.05, 0.12), up=True, scratch=True)
    run("funk 120/16", FUNK, fn=chug_run, gap=0.125, pm=None, dur=lambda r: r.uniform(0.05, 0.11), up=True, scratch=True)
    for ms in (120, 200, 300, 450, 600):
        run(f"roll {ms}ms", OPENS + BARRES, root_too=False, gap=1.4, spread=ms / 1000)
    for db in (-10, -16, -22):
        run(f"others {db} dB", ALL, root_too=False, gap=0.75, jitter=2.0, gains="others", db=db)
        run(f"root {db} dB", ALL, root_too=False, gap=0.75, jitter=2.0, gains="root", db=db)
    HI = [sh(s, f) for s in ["022xxx", "02xxxx", "x022xx", "xx023x", "x02220", "xx0232", "xxx010", "xxx021", "xx231x", "xx020x", "022100"] for f in range(12, 19)]
    run("high frets", HI, gap=0.6)
    dropd = lambda lo=0, hi=9: [[(0, f), (1, f), (2, f)] for f in range(lo, hi)] + [[(0, f), (1, f)] for f in range(lo, hi)]
    for nm, tun, shp in [("drop D", [-2, 0, 0, 0, 0, 0], dropd()), ("drop C", [-4, -2, -2, -2, -2, -2], dropd()), ("drop A#", [-6] + [-4] * 5, dropd()),
                         ("B std", [-5] * 5 + [-5], P), ("drop A", [-7] + [-5] * 5, dropd()), ("low F#", [-10, -5, -5, -5, -5, -5], P)]:
        run(f"{nm} ring", shp, gap=0.6, mk={"tuning": tun})
        run(f"{nm} pmchug 150/8", shp, fn=chug_run, gap=0.2, mk={"tuning": tun})
        run(f"{nm} pmchug 150/16", shp, fn=chug_run, gap=0.1, mk={"tuning": tun})
    for c in (2, 5, 7):
        run(f"capo {c}", OPENS[:14], gap=0.7, mk={"capo": c})
    for c in (-50, -40, -30, 30, 40, 50):
        run(f"{c:+d} cents", ALL, gap=0.7, mk={"cents": float(c)})
    run("strings 20c apart", ALL, gap=0.7, detune=20.0)
    run("20c flat, strings 15c apart", ALL, gap=0.7, mk={"cents": -20.0}, detune=15.0)
    run("bright strum bent sharp", ALL, root_too=False, gap=0.7, curve=lambda t: 0.45 * np.exp(-t / 0.06))
    run("vibrato chord", P + TRIADS, root_too=False, gap=0.8, curve=lambda t: 0.35 * np.sin(2 * np.pi * 5.5 * t))
    for iv, nm in INTERVALS.items():
        run(f"double {nm}", doubles(iv), root_too=iv not in (12, 19), gap=0.5)
    for nm, sp in [("fuzz", fuzz), ("hi-gain", hard), ("comp", comp), ("low cut 120", lowcut(120)), ("low cut 250", lowcut(250))]:
        run(nm, ALL, gap=0.65, post=lambda x, r, sp=sp: sp(x))
        run(nm + " doubles", doubles(3) + doubles(4) + doubles(5) + doubles(9), root_too=False, gap=0.5, post=lambda x, r, sp=sp: sp(x))
        run(nm + " pmchug 150/8", P, fn=chug_run, gap=0.2, post=lambda x, r, sp=sp: sp(x))
    for b in ("Clean", "Crunch", "Lead", "Metal"):
        run(f"board {b}", ALL, gap=0.65, fields={"board": b})
        run(f"board {b} pmchug 150/8", P, fn=chug_run, gap=0.2, fields={"board": b})
    for nm, sp in [("hum -30", hum(-30)), ("hum -20", hum(-20)), ("hum60 -20", hum(-20, 60)), ("noise -40", noise(-40)), ("noise -26", noise(-26))]:
        run(nm, ALL, gap=0.65, post=sp)
    run("hum -20, fuzz", ALL, gap=0.65, post=lambda x, r: fuzz(hum(-26)(x, r)))
    run("44.1 kHz", ALL, gap=0.65, fields={"native": True}, mk={"rate": 44100})
    run("96 kHz", ALL, gap=0.65, fields={"native": True}, mk={"rate": 96000})
    run("half speed", ALL, gap=0.65, fields={"speed": 0.5})
    run("speed 1.5", ALL, gap=0.65, fields={"speed": 1.5})
    run("shifted +2", ALL, gap=0.65, fields={"transpose": 2})
    run("shifted -3", ALL, gap=0.65, fields={"transpose": -3})
    return K if not mutes else real_mutes(run, K, dropd)


def custom_kinds():
    K = {}
    K["let ring changes"] = dict(custom=let_ring)
    K["arpeggio then chord"] = dict(custom=arpeggio)
    K["ringing low note under"] = dict(custom=drone)
    K["slide up, linked"] = dict(custom=slide_linked)
    K["slide into"] = dict(custom=slide_into)
    K["double-stop bend"] = dict(custom=ds_bend)
    K["double-stop curl"] = dict(custom=ds_curl)
    K["hammered chord"] = dict(custom=hammered)
    K["half the chord, low"] = dict(custom=lambda tk: partial(tk, lambda s, r: s[: -(-len(s) // 2)]))
    K["half the chord, high"] = dict(custom=lambda tk: partial(tk, lambda s, r: s[len(s) // 2 :]))
    K["power of a barre"] = dict(custom=lambda tk: partial(tk, lambda s, r: s[:3], BARRES))
    K["any 60%"] = dict(custom=lambda tk: partial(tk, lambda s, r: sorted(r.sample(s, max(2, round(0.6 * len(s)))))))
    return K


def tuning_kinds():
    """`~`: wrong playing (the chart a fret off either way, or every string but the lowest a fret off), `!`: the root alone."""
    K = {}
    P = power(1, 9)
    A = [s for s in ALL if min(f for _, f in s) >= 1]
    singles = [[(s, f)] for s in range(6) for f in range(1, 13)]

    def move(d, first=0):
        return lambda s: [(a, f + (d if i >= first else 0)) for i, (a, f) in enumerate(s)]

    for c in (-50, -40, -30, -20, 0, 20, 30, 40, 50):
        for name, shapes, chart, root in [
            ("all", ALL, None, False), ("power", P, None, False), ("all!", ALL, None, True), ("all ~fret up", A, move(1), False), ("all ~fret down", A, move(-1), False),
            ("power ~fret up", P, move(1), False), ("power ~fret down", P, move(-1), False), ("all ~shape", [s for s in A if len(s) >= 3], move(1, 1), False),
            ("single", singles, None, False), ("single ~fret up", singles, move(1), False), ("single ~fret down", singles, move(-1), False),
        ]:
            K[f"{name} {c:+d}c"] = dict(custom=lambda tk, sh=shapes, ch=chart, rt=root: tuned_run(tk, sh, ch, rt), mk={"cents": float(c)})
        # one in four wrong (a fret off), the rest right: each judged by itself
        for wrong in (False, True):
            K[f"mixed {'~wrong' if wrong else 'right'} {c:+d}c"] = dict(custom=lambda tk, w=wrong: mixed_run(tk, A, w), mk={"cents": float(c)}, seed=f"mixed{c}")
    return K


def tuned_run(tk, shapes, chart, root):
    r, t = tk.r, 0.5
    for _ in range(60):
        s = r.choice(shapes)
        if tk.strike(t, s[:1] if root else s, chart=chart(s) if chart else s, dur=0.5, up=r.random() < 0.3, level=r.choice([0.4, 0.7, 1.0])):
            t += 0.55


def mixed_run(tk, shapes, wrong):
    r, t = tk.r, 0.5
    for _ in range(60):
        s, off = r.choice(shapes), r.choice([0, 0, 0, 0, 0, 0, -1, 1])
        if tk.strike(t, s, chart=[(a, f + off) for a, f in s], on=(off != 0) == wrong, dur=0.5, up=r.random() < 0.3, level=r.choice([0.4, 0.7, 1.0])):
            t += 0.55


def real_mutes(run, K, dropd):
    """Really palm-muted strings (two players), at the same tempos."""
    K.clear()
    P = power()
    for bpm, div in [(120, 2), (150, 2), (180, 2), (120, 4), (150, 4), (180, 4)]:
        run(f"realpm {bpm}/{4 * div}", P, fn=chug_run, gap=60 / bpm / div, pm=None)
    for nm, tun, shp in [("drop D", [-2, 0, 0, 0, 0, 0], dropd()), ("drop C", [-4, -2, -2, -2, -2, -2], dropd()), ("B std", [-5] * 6, P)]:
        run(f"realpm {nm} 150/8", shp, fn=chug_run, gap=0.2, pm=None, mk={"tuning": tun})
        run(f"realpm {nm} 150/16", shp, fn=chug_run, gap=0.1, pm=None, mk={"tuning": tun})
    for nm, sp in [("fuzz", fuzz), ("hi-gain", hard), ("comp", comp)]:
        run(f"realpm {nm} 150/8", P, fn=chug_run, gap=0.2, pm=None, post=lambda x, r, sp=sp: sp(x))
    for b in ("Crunch", "Metal"):
        run(f"realpm board {b} 150/8", P, fn=chug_run, gap=0.2, pm=None, fields={"board": b})
    run("realpm hum -20 150/8", P, fn=chug_run, gap=0.2, pm=None, post=hum(-20))
    for c in (-40, 40):
        run(f"realpm {c:+d} cents 150/8", P, fn=chug_run, gap=0.2, pm=None, mk={"cents": float(c)})
    run("realpm full chords", OPENS + BARRES, gap=0.4)
    return K


def let_ring(tk):
    """Open chords changed with nothing damped: a string sounds till it's struck again."""
    r, t, seq = tk.r, 0.5, [r_ for r_ in tk.r.choices(OPENS + BARRES[:12], k=40)]
    for i, s in enumerate(seq):
        nxt = seq[i + 1] if i + 1 < len(seq) else []
        ring = {a for a, _ in s} - {a for a, _ in nxt}
        up = r.random() < 0.3
        first = True
        spread = r.uniform(0.005, 0.03)
        lvl = r.choice([0.4, 0.7, 1.0])
        # the whole chord at once in the chart; each string's own length
        tk.strike(t, s, dur=0.6, up=up, spread=spread, level=lvl)
        for a in ring:
            tk.strike(t + 0.58, [n for n in s if n[0] == a], chart=[], dur=0.5, level=lvl * 0.35, soft=0.05)
        t += 0.6


def arpeggio(tk):
    """A chord picked string by string (let ring), then strummed."""
    r, t = tk.r, 0.5
    for _ in range(16):
        s = r.choice(OPENS + BARRES)
        g = r.choice([0.125, 0.18, 0.25])
        end = t + g * len(s) + 0.6
        for n in s:
            tk.strike(t, [n], on=False, dur=end - 0.6 - t, level=0.6)
            t += g
        tk.strike(t, s, dur=0.58, level=r.choice([0.5, 1.0]))
        t = end


def drone(tk):
    """A loud low open string left ringing under quieter chords above."""
    r, t = tk.r, 0.5
    top = [sh(s, f) for s in ["xx023x", "xxx010", "xxx021", "xx231x", "xx020x", "xxx033"] for f in range(2, 11)] + doubles(3)[20:] + doubles(4)[20:]
    top = [s for s in top if s[0][0] >= 2]
    for _ in range(14):
        b = (r.choice([0, 1]), 0)
        tk.strike(t, [b], on=False, dur=2.2, level=1.0)
        for k in range(1, 4):
            tk.strike(t + 0.55 * k, r.choice(top), dur=0.5, level=r.choice([0.3, 0.5]))
        t += 2.3


def slide_linked(tk):
    """A power chord struck and slid up to the next, which has no pick."""
    r, t = tk.r, 0.5
    for _ in range(24):
        f, d = r.randint(1, 6), r.choice([2, 3, 5, -1])
        s0 = r.choice([0, 1])
        n = r.choice([2, 3])
        a = [(s0, f), (s0 + 1, f + 2), (s0 + 2, f + 2)][:n]
        at, ln = 0.4, 0.09
        tk.strike(t, a, on=False, dur=0.95, techs={s: "l" for s, _ in a}, curve=lambda x, d=d: d * np.clip((x - at + ln) / ln, 0, 1))
        c = [(s, q + d) for s, q in a]
        tk.chart.append([round(t + at, 4), [list(q) for q in c]])
        tk.judged.append({"e": len(tk.chart) - 1, "on": True, "n": n, "low": 0, "played": n})
        t += 1.1


def slide_into(tk):
    """Struck a fret or two under and slid into the charted chord in 50-90 ms."""
    r, t = tk.r, 0.5
    for _ in range(40):
        s = r.choice(power(3, 9) + TRIADS)
        d, ln = r.choice([1, 2]), r.uniform(0.04, 0.09)
        lo = [(a, f - d) for a, f in s]
        if min(f for _, f in lo) < 0:
            continue
        tk.strike(t, lo, chart=s, dur=0.55, curve=lambda x, d=d, ln=ln: d * np.clip(x / ln, 0, 1))
        t += 0.65


def ds_bend(tk):
    """A lick's double stop, its lower string bent up a tone (charted), the upper held."""
    r, t = tk.r, 0.5
    for _ in range(40):
        f = r.randint(5, 12)
        a, b = r.choice([((2, f + 2), (3, f)), ((3, f + 2), (4, f)), ((4, f + 3), (5, f))])
        ln = r.uniform(0.08, 0.25)
        tk.strike(t, [a, b], dur=0.6, techs={a[0]: "b2"}, curve={a[0]: lambda x, ln=ln: 2 * np.clip((x - 0.03) / ln, 0, 1)})
        t += 0.7


def ds_curl(tk):
    """A blues double stop pushed a quarter tone sharp (not charted)."""
    r, t = tk.r, 0.5
    for _ in range(40):
        s = r.choice(doubles(3)[25:] + doubles(4)[25:] + doubles(5)[25:])
        q = r.uniform(0.3, 0.5)
        tk.strike(t, s, dur=0.45, curve=lambda x, q=q: q * np.clip(x / 0.12, 0, 1))
        t += 0.55


def hammered(tk):
    """A barre's top strings struck, two of them hammered on a tone up (charted hammer-on, no pick)."""
    r, t = tk.r, 0.5
    for _ in range(24):
        f = r.randint(2, 9)
        base = [(2, f), (3, f), (4, f)]
        to = [(2, f + 2), (4, f + 1)]
        lv = r.uniform(0.35, 0.8)
        tk.strike(t, base, on=False, dur=0.3)
        tk.strike(t + 0.3, [(3, f)], chart=[], dur=0.5, level=0.5, soft=0.01)
        tk.strike(t + 0.3, to, dur=0.5, level=lv, soft=0.006, spread=0.004, techs={2: "h", 4: "h"})
        t += 0.95


def partial(tk, pick, shapes=None):
    r, t = tk.r, 0.5
    shapes = [s for s in shapes or OPENS + BARRES if len(s) >= 4]
    for _ in range(40):
        s = r.choice(shapes)
        if tk.strike(t, pick(s, r), chart=s, dur=0.6, up=r.random() < 0.3, level=r.choice([0.4, 0.7, 1.0])):
            t += 0.65


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("src")
    ap.add_argument("out")
    ap.add_argument("--seed", type=int, default=1)
    ap.add_argument("--only", default="")
    # Guitar-TECHS's palm-mute recordings (P1_techniques/, P2_techniques/): their kinds instead of EGFxSet's
    ap.add_argument("--mutes", default="")
    # instead: the guitar 0-50 cents out either way, played right and wrong, chords only and single notes
    ap.add_argument("--tuning", action="store_true")
    a = ap.parse_args()
    os.makedirs(os.path.join(a.out, "wav"), exist_ok=True)
    st, lines = Strings(a.src), []
    sources = [(p, p) for p in PICKUPS]
    if a.mutes:
        tail = "audio/directinput/directinput_PalmMute.wav"
        sources = [(p, f"{a.mutes}/{p}_techniques/{p}_techniques/{tail}") for p in ("P1", "P2")]
    for pi, (label, pickup) in enumerate(sources):
        for name, k in (tuning_kinds() if a.tuning else {**kinds(), **custom_kinds()} if not a.mutes else kinds(True)).items():
            if a.only and a.only not in name:
                continue
            r = random.Random(f"{a.seed}{label}{k.get('seed', name)}")
            fields, rate = dict(k.get("fields", {})), SR
            if "custom" in k:
                tk = Take(st, pickup, r, **k.get("mk", {}))
                k["custom"](tk)
                x = tk.audio()
            else:
                mk = dict(k["mk"])
                rate = mk.pop("rate", SR)
                tk = Take(st, pickup, r, **mk)
                kw, shapes = dict(k["kw"]), k["shapes"]
                which = kw.pop("gains", None)
                if which:
                    db = kw.pop("db")
                    kw["gains"] = {}
                    # (per chord: by its own root string)
                    orig = tk.strike
                    tk.strike = lambda t, notes, **q: orig(t, notes, **{**q, "gains": {s: db for i, (s, _) in enumerate(sorted(notes)) if (i == 0) == (which == "root")}})
                k["fn"](tk, shapes, root=k["root"], **kw)
                x = tk.audio()
                if k["post"]:
                    x = k["post"](x, r)
                if "tuning" in mk:
                    fields["tuning"] = mk["tuning"]
                if "capo" in mk:
                    fields["capo"] = mk["capo"]
            if "transpose" in fields:
                # the song plays this far from its chart: the chart's frets are the played ones less the shift
                for _, ns in tk.chart:
                    for n in ns:
                        n[1] -= fields["transpose"]
            if rate != SR:
                x = resample_poly(x, rate // 300, SR // 300).astype(np.float32)
            x = np.clip(x, -1, 1)
            wid = f"{label}_{name}".replace("/", "-").replace("!", "_root").replace(" ", "_").replace(",", "").replace("#", "s")
            wavfile.write(os.path.join(a.out, "wav", wid + ".wav"), rate, (x * 32767).astype(np.int16))
            lines.append({"id": wid, "wav": f"wav/{wid}.wav", "player": pi, "excerpt": label, "kind": name, "cond": "", **fields, "events": tk.chart, "judged": tk.judged})
        print(label, len(lines), flush=True)
    with open(os.path.join(a.out, "scenarios.jsonl"), "w", encoding="utf-8") as f:
        for line in lines:
            f.write(json.dumps(line) + "\n")


if __name__ == "__main__":
    main()
