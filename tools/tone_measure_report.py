"""The tables of a `quickrs --tone-measure DIR` run (P56): python tools/tone_measure_report.py DIR [--before DIR2]

Prints markdown: the loudness spread, tone-change steps, noise, gates, inputs, captures and CPU, and the worst tones by
name; with --before, the headline numbers of both runs side by side. Needs pandas.
"""
import argparse
import sys
from pathlib import Path

import pandas as pd

TARGET = -18.5  # board/level.rs TARGET_LUFS

sys.stdout.reconfigure(encoding="utf-8")


def table(df, index=True):
    df = df.reset_index() if index else df
    out = ["| " + " | ".join(str(c) for c in df.columns) + " |", "|" + "---|" * len(df.columns)]
    for row in df.itertuples(index=False):
        out.append("| " + " | ".join("" if pd.isna(v) else str(v) for v in row) + " |")
    return "\n".join(out)


def load(d):
    r = {f.stem: pd.read_csv(f) for f in Path(d).glob("*.csv")}
    lv = r["levels"]
    # where the levelling meant to put it, and the idle noise once every tone plays at the target
    lv["off"] = lv.lufs - (TARGET + lv.rs_trim_db)
    lv["noise_at_target"] = lv.noise_gain_db + (TARGET - lv.lufs)
    lv["gated"] = lv.gate_thr_ok.notna()
    r["steps"]["abs"] = r["steps"].step_lu.abs()
    # the noise over the board's own level at the right input: hiss gain, the level given back
    return r


def headline(r):
    lv, st, out = r["levels"], r["steps"], {}
    for e, g in lv.groupby("engine"):
        s = st[st.engine == e]
        song = g.groupby(["song", "bass"]).lufs.agg(lambda v: v.max() - v.min())
        n = g.groupby(["song", "bass"]).lufs.size()
        out[e] = {
            "tones": len(g),
            "loudness median LUFS": g.lufs.median(),
            "5..95% spread LU": g.lufs.quantile(0.95) - g.lufs.quantile(0.05),
            "quietest / loudest": f"{g.lufs.min():.1f} / {g.lufs.max():.1f}",
            "off its target by > 3 LU, %": (g.off.abs() > 3).mean() * 100,
            "off by > 6 LU, %": (g.off.abs() > 6).mean() * 100,
            "within-song range, median LU": song[n > 1].median(),
            "within-song range, 95% LU": song[n > 1].quantile(0.95),
            "tone changes > 3 LU, %": (s["abs"] > 3).mean() * 100,
            "tone changes > 6 LU, %": (s["abs"] > 6).mean() * 100,
            "largest change LU": s["abs"].max(),
            "limited > 1% at right input, %": (g.limited_pct > 1).mean() * 100,
            "limited > 1% at hot input, %": (g.limited_hot_pct > 1).mean() * 100,
            "idle noise gain median dB": g.noise_gain_db.median(),
            "noise gain > 28 dB, no gate, %": ((g.noise_gain_db > 28) & ~g.gated).mean() * 100,
            "noise gain > 20 dB, no gate, %": ((g.noise_gain_db > 20) & ~g.gated).mean() * 100,
        }
    t = pd.DataFrame(out)
    return t.map(lambda v: f"{v:.1f}" if isinstance(v, float) else v)


def report(r):
    lv, c, k = r["levels"], r["conditions"], r["captures"]
    print("## Loudness and noise, every distinct tone\n\n" + table(headline(r)))
    name = lambda d: d.song + " / " + d.part + " / " + d.tone

    keep = ["lufs", "idle_lufs", "snr_db", "snr_in_db", "limited_pct", "idle_flutter_db"]
    g = c.groupby(["condition", "engine"], sort=False)
    t = g[keep].median().round(1)
    t.insert(1, "lufs_p5", g.lufs.quantile(0.05).round(1))
    t.insert(2, "lufs_p95", g.lufs.quantile(0.95).round(1))
    t["snr<10dB_%"] = (g.snr_db.apply(lambda v: (v < 10).mean()) * 100).round(0)
    print("\n## Inputs (median over the sample)\n\n" + table(t))

    o = c[(c.engine == "ours") & c.gate_chop_pct.notna()]
    g = o.groupby("condition", sort=False)
    t = g[["gate_open_idle_pct", "gate_openings_s", "gate_chop_pct", "last_note_ms", "gate_openings_playing_s"]]
    print("\n## Gates (median over the gated tones)\n\n" + table(t.median().round(1)))
    both = c.assign(gated=c.gate_chop_pct.notna()).groupby(["condition", "engine", "gated"], sort=False)
    print("\n" + table(both[["snr_db", "idle_lufs"]].median().round(1)))

    for e, w in lv.groupby("engine"):
        for what, d in [
            ("loudest", w.nlargest(12, "lufs")),
            ("quietest", w.nsmallest(12, "lufs")),
            ("hissiest with no gate", w[~w.gated].nlargest(12, "noise_gain_db")),
        ]:
            d = d.assign(name=name(d))
            print(f"\n## {e}: {what}\n\n" + table(d[["name", "lufs", "noise_gain_db", "board_level_db", "chain"]], False))

    k = k.assign(off=(k.lufs - k.skin_lufs).round(1), extra=(k.noise_gain_db - k.skin_noise_gain_db).round(1))
    print("\n## Captures against the model of ours they were trimmed to\n")
    print(table(k.groupby("kind")[["off", "extra", "noise_gain_db"]].describe(percentiles=[0.05, 0.5, 0.95]).T.round(1).reset_index(), False))
    cols = ["id", "name", "kind", "skin", "gain", "off", "noise_gain_db", "extra", "inharmonic_db"]
    for what, d in [
        ("loudest over it", k.nlargest(12, "off")),
        ("furthest under it", k.nsmallest(8, "off")),
        ("noisier than it", k.nlargest(12, "extra")),
        ("most aliasing", k.nlargest(10, "inharmonic_db")),
    ]:
        print(f"\n### {what}\n\n" + table(d[cols], False))
    m = r["models"]
    print("\n### our models, most aliasing\n\n" + table(m.nlargest(6, "inharmonic_db"), False))

    ch = r["changes"]
    t = ch.groupby(["engine", "while"])[["click_over_steady_db", "click_db", "build_ms"]].describe(percentiles=[0.5, 0.95])
    print("\n## Tone changes played\n\n" + table(t.T.round(1).reset_index(), False))
    cpu = r["cpu"]
    t = cpu.groupby("engine")[["mean_pct", "p99_pct", "worst_pct", "build_ms"]].describe(percentiles=[0.5, 0.95])
    print("\n## CPU (% of a 3.3 ms buffer)\n\n" + table(t.T.round(1).reset_index(), False))
    print("\n## Saved boards\n\n" + table(r["saved"].drop(columns="chain"), False))


if __name__ == "__main__":
    a = argparse.ArgumentParser()
    a.add_argument("dir")
    a.add_argument("--before")
    a = a.parse_args()
    r = load(a.dir)
    if a.before:
        h = pd.concat({"before": headline(load(a.before)), "now": headline(r)}, axis=1)
        h.columns = [" ".join(c) for c in h.columns]
        print(table(h))
    else:
        report(r)
