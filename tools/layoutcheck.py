"""The layout checker over a matrix of window sizes (P54.15, D280): renders the main screens at each size in screenshot
mode and sums up what the app's checker (crates/qrs-app/src/layoutcheck.rs) found in each shot: overlapping text (or
words on one line under 2 px apart), text cut without "…", a short label cut with "…" (P54.13), text out of its box,
stretched or squashed art, text under the readable floor, a control with no words left (a chip showing only "×") and
a floating panel over the tab's cursor or next row (P54.39a, D573), and a Settings button under a panel painted after it
(P57.29); a word part under a box painted over it (`sliced`) and a chip's short form that loses its "no" (`meaning`);
two lines of words nearer than 1.25 of their size (`tight`, D1088); and, with `--big-text`, a key that is there at
100% text and missing with larger text (`lost_key`, D1053).

    python tools/layoutcheck.py --sizes 980x574 --big-text 125

    python tools/layoutcheck.py                         # the default matrix and shots (about 25 minutes)
    python tools/layoutcheck.py --sizes 980x574,1366x768 --shots 00_home,10_player
    python tools/layoutcheck.py --set text_size=140     # a config override for the run (here the text size, a percent)
    python tools/layoutcheck.py --theme black           # every shot in one theme
    python tools/layoutcheck.py --report OUT            # sum up an earlier run again, no rendering

Each size goes to OUT/<W>x<H>/ (PNG + <shot>.layout.json); OUT/summary.txt and summary.json have the table and every
problem by shot. The run uses its own copy of the test library's data (QUICKRS_DATA = OUT/data), so neither the test
library nor the owner's settings change. Display scaling (125 / 150 / 200 %) doesn't change the layout: the app sets
its zoom from the window's pixels (D70: points = pixels / scale), so each physical size stands for every scale; the
checker reports the pixels per point it ran at, and this tool checks it is the app's scale of that size.
"""
import argparse
import json
import re
import os
import shutil
import subprocess
import sys
from collections import Counter, defaultdict
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
FAST = ROOT / "target" / "fast" / "quickrs.exe"
KINDS = ["overlap", "cut", "short", "spill", "stretched", "small", "empty", "covered", "buried", "sliced", "meaning",
         "tight", "lost_key"]

SIZES = ["980x574", "1024x768", "1280x720", "1366x768", "1440x900", "1600x900", "1920x1080", "2560x1440",
         "3440x1440", "3840x2160", "980x1150"]

# The main screens: Home, library, player (highway, tab, staff, tiles, controls, results, review), the note widget, the
# amp room, every settings page, the first-run pages and dialogs. A name takes every shot whose name contains it, so
# most come in their theme variants too.
SHOTS = [
    "00_home", "00w_home_whats_new", "40_device_offer", "41_note_widget", "41b_note_widget_chords", "93_home_amp",
    "01_library", "02_library_selected", "03_picker", "04_playlist_menu", "05_new_playlist", "07_loading",
    "04_search", "42_saved_licks", "50_library_ranks",
    "08_count_in", "10_player", "11_player_guitar_neck", "12_tiles_tuner", "12c_tiles_scrolled",
    "12f_tuner_arc", "13_selection_loop", "13d_sections", "13h_tab_tools", "13i_tab_full", "13l_highway",
    "13p_tab_both", "13p_tab_staff", "14_controls", "14b_controls_sound", "14c_controls_view", "15_paused",
    "16_toast", "18_indicators", "19_shortcuts", "37b_review_key_menu", "37d_lamps_row", "44_ear_mode",
    "49_note_by_note", "70_board_tile",
    "12t_setup", "12t_setup_end", "12u_setup_dot", "12u_tiles_budget", "12u_tiles_paused", "12v_score_hover",
    "30_results", "31_results_practice", "32_no_audio", "33_review", "34_review_spot", "36_review_history",
    "20_settings_audio", "20_settings_tone", "20_settings_display", "20_settings_timing", "20_settings_library",
    "20_settings_about", "20p_settings_experimental", "20_settings_practice", "20b_settings_input_level", "20f_settings_all_devices",
    "20p_cursor_sound", "20p_cursor_timing", "20p_cursor_display", "20p_find_delay", "20p_find_nothing",
    "91b_settings_library_keys", "20n_settings_nam_manage",
    "95_setup_input", "95c_setup_level", "95h_setup_timing", "95h0c_setup_playresult", "97_calibrate_calibrate",
    "first_setup",
    "96_page_",
]


def split(args):
    """`a,b c` -> [a, b, c]: the values of a list option, by commas or spaces."""
    return [v for arg in (args or []) for v in arg.replace(",", " ").split()]


def scale_for(w, h):
    return max(0.7, min(2.2, min(w / 1400, h / 820)))


def make_data(out, lib):
    """A private copy of the test library's data for this run."""
    data = out / "data"
    shutil.rmtree(data, ignore_errors=True)
    data.mkdir(parents=True)
    src = lib / "data"
    for f in ("config.json", "userdata.json", "keys.json"):
        if (src / f).exists():
            shutil.copy(src / f, data / f)
    keys = ROOT.parent / "rocksmith-player" / "keys.json"
    if not (data / "keys.json").exists() and keys.exists():
        shutil.copy(keys, data / "keys.json")
    if (data / "userdata.json").exists():
        shutil.copy(data / "userdata.json", data / "userdata.start.json")
    cfg = data / "config.json"
    c = json.loads(cfg.read_text(encoding="utf-8")) if cfg.exists() else {}
    c["library_dirs"] = [str(lib / "songs")]
    c["search_rocksmith_dlc"] = False
    return data, c


def render(exe, data, cfg, out, size, shots, song, floor, theme=None):
    out.mkdir(parents=True, exist_ok=True)
    for f in out.glob("*"):
        f.unlink()
    # (every size starts from the same settings: the app saves its config on the way out)
    (data / "config.json").write_text(json.dumps(cfg, indent=2), encoding="utf-8")
    # (and the same user data: the Rig tile's shots put a sound on the song, P56.4)
    if (data / "userdata.start.json").exists():
        shutil.copy(data / "userdata.start.json", data / "userdata.json")
    env = dict(os.environ)
    for k in list(env):
        if k.startswith("QUICKRS_SHOT"):
            env.pop(k)
    env["QUICKRS_DATA"] = str(data)
    env["QUICKRS_SHOTS"] = ",".join(shots)
    env["QUICKRS_LAYOUT_FLOOR"] = str(floor)
    if song:
        env["QUICKRS_SHOT_SONG"] = song
    # (--theme: every shot in that theme, its other themes' variants left out)
    cmd = [str(exe), "--screenshots", str(out), "--size", size] + (["--theme", theme] if theme else [])
    r = subprocess.run(cmd, env=env, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE, timeout=3600)
    if r.returncode:
        print(r.stderr.decode(errors="replace")[-2000:], file=sys.stderr)
    n = len(list(out.glob("*.layout.json")))
    print(f"{size}: {n} shot(s)" + (f" (exit {r.returncode})" if r.returncode else ""), flush=True)


def still_there(keys):
    """A key's name with the clock taken out: two runs a minute apart read "Latest · 21:47" and "21:50"."""
    return Counter(re.sub(r"\b\d\d:\d\d\b", "##:##", k) for k in keys)


def lost_keys(base, big):
    """Adds a `lost_key` problem to each report in `big` for a key drawn in `base` and not in it (a key that says its
    first words only, "Find" for "Find on TONE3000", is the same key)."""
    for f in sorted(big.glob("*.layout.json")):
        before = base / f.name
        if not before.exists():
            continue
        rep = json.loads(f.read_text(encoding="utf-8"))
        was = still_there(json.loads(before.read_text(encoding="utf-8")).get("keys", []))
        now = still_there(rep.get("keys", []))
        lost, short = was - now, now - was
        for k in list(lost):
            for g in list(short):
                if k.startswith(g + " "):
                    n = min(lost[k], short[g])
                    lost[k] -= n
                    short[g] -= n
        lost = +lost
        if lost:
            rep["problems"] += [{"kind": "lost_key", "text": k} for k in sorted(lost)]
            f.write_text(json.dumps(rep, indent=2), encoding="utf-8")


def summarise(out, sizes):
    table, detail, notes = {}, {}, []
    for size in sizes:
        d = out / size
        if not d.exists():
            continue
        w, h = (int(v) for v in size.split("@")[0].split("x"))
        counts = Counter()
        shots = {}
        least = None
        for f in sorted(d.glob("*.layout.json")):
            rep = json.loads(f.read_text(encoding="utf-8"))
            name = f.name[: -len(".layout.json")]
            got = rep["size"]
            if abs(got[0] - w) > 1 or abs(got[1] - h) > 1:
                notes.append(f"{size} {name}: rendered at {got[0]:.0f}x{got[1]:.0f}")
            if abs(rep["pixels_per_point"] - scale_for(*got)) > 0.01:
                notes.append(f"{size} {name}: {rep['pixels_per_point']:.3f} pixels per point, not the app's scale")
            if rep.get("min_text_px"):
                least = rep["min_text_px"] if least is None else min(least, rep["min_text_px"])
            probs = rep["problems"]
            for p in probs:
                counts[p["kind"]] += 1
            if probs:
                shots[name] = probs
        counts["_least"] = least or 0
        table[size] = counts
        detail[size] = shots
    return table, detail, notes


def describe(p):
    k = p["kind"]
    if k == "overlap":
        how = "touching" if p.get("touching") else "overlap"
        return f'{how}: "{p["text"]}" x "{p["other"]}" at {p["rect"]}'
    if k == "cut":
        return f'cut: "{p["text"]}" {p["rect"]} clip {p["clip"]}'
    if k == "short":
        return f'short label cut: "{p["text"]}" (was "{p["whole"]}") {p["rect"]}'
    if k == "spill":
        return f'spill: "{p["text"]}" {p["rect"]} box {p["box"]}'
    if k == "stretched":
        return f'stretched: {p["texture"]} {p["source"]} drawn {p["rect"]} ({p["ratio"]})'
    if k == "small":
        return f'small: "{p["text"]}" {p["px"]} px'
    if k == "empty":
        return f'empty: "{p["text"]}" shows no words at {p["rect"]}'
    if k == "sliced":
        return f'sliced: "{p["text"]}" {p["rect"]} under a box {p["box"]}'
    if k == "meaning":
        return f'meaning lost: {p["text"]} {p["rect"]}'
    if k == "tight":
        return f'tight: "{p["text"]}" / "{p["other"]}" {p["step"]} px, wants {p["need"]} {p["rect"]}'
    if k == "lost_key":
        return f'lost key: "{p["text"]}" is there at 100% text, not here'
    if k == "covered":
        return f'covered: "{p["text"]}" {p["rect"]} over the {p["other"]} {p["other_rect"]}'
    return json.dumps(p)


def report(out, sizes):
    table, detail, notes = summarise(out, sizes)
    lines = ["size        " + "".join(f"{k:>10}" for k in KINDS) + "     total  smallest text (px)"]
    for size, c in table.items():
        total = sum(c[k] for k in KINDS)
        lines.append(f"{size:<12}" + "".join(f"{c[k]:>10}" for k in KINDS) + f"{total:>10}{c['_least']:>12.1f}")
    lines.append("")
    lines += notes
    for size, shots in detail.items():
        if not shots:
            continue
        lines.append(f"== {size}")
        for name, probs in shots.items():
            # (the same problem said once per shot)
            seen = defaultdict(int)
            for p in probs:
                seen[describe(p)] += 1
            lines.append(f"  {name}")
            for s, n in seen.items():
                lines.append(f"    {s}" + (f"  (x{n})" if n > 1 else ""))
    text = "\n".join(lines)
    (out / "summary.txt").write_text(text, encoding="utf-8")
    (out / "summary.json").write_text(json.dumps({"counts": {s: dict(c) for s, c in table.items()},
                                                  "problems": detail, "notes": notes}, indent=1), encoding="utf-8")
    print("\n".join(lines[: len(table) + 2 + len(notes)]))
    print(f"every problem: {out / 'summary.txt'}")


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--sizes", nargs="+", help="WxH, comma- or space-separated (default: the matrix)")
    ap.add_argument("--shots", nargs="+", help="shot names (or parts of them), comma- or space-separated (default: the main screens)")
    ap.add_argument("--song", help="part of the song's title (default: the shots' own)")
    ap.add_argument("--set", action="append", default=[], metavar="KEY=VALUE", help="config for this run only")
    ap.add_argument("--floor", type=float, default=7.0, help="the readable floor, in physical pixels (default 7)")
    ap.add_argument("--lib", help="the test library (songs/ and data/; default ../quickRS-testlib)")
    ap.add_argument("--exe", help="the quickrs.exe to check (default: target/fast, built first)")
    ap.add_argument("--out", help="where the shots and reports go (default: <lib>/shots/layoutcheck)")
    ap.add_argument("--theme", help="every shot in this theme: midnight, graphite, black or daylight (default: each its own)")
    ap.add_argument("--big-text", type=int, metavar="PCT", help="also render each size with text this large (112 or 125) and compare its keys with the 100%% run's")
    ap.add_argument("--no-build", action="store_true")
    ap.add_argument("--report", metavar="OUT", help="only sum up the run in OUT again")
    a = ap.parse_args()
    sizes = split(a.sizes) or SIZES
    if a.report:
        report(Path(a.report), sizes)
        return
    lib = Path(a.lib) if a.lib else ROOT.parent / "quickRS-testlib"
    if not (lib / "songs").exists():
        sys.exit(f"no test library at {lib} (tools/testshots.py --add makes one)")
    out = Path(a.out) if a.out else lib / "shots" / "layoutcheck"
    if ROOT in out.resolve().parents:
        sys.exit("--out is inside the repo: real songs' pictures never go in git")
    exe = Path(a.exe) if a.exe else FAST
    if not a.exe and not a.no_build:
        r = subprocess.run(["cargo", "build", "--profile", "fast", "-p", "qrs-app", "--bin", "quickrs"], cwd=ROOT)
        if r.returncode:
            sys.exit("build failed")
    data, cfg = make_data(out, lib)
    for kv in a.set:
        k, _, v = kv.partition("=")
        try:
            cfg[k] = json.loads(v)
        except ValueError:
            cfg[k] = v
    shots = split(a.shots) or SHOTS
    folders = []
    for size in sizes:
        base = {**cfg, "text_size": 100} if a.big_text else cfg
        render(exe, data, base, out / size, size, shots, a.song, a.floor, a.theme)
        folders.append(size)
        if a.big_text:
            big = f"{size}@{a.big_text}"
            render(exe, data, {**cfg, "text_size": a.big_text}, out / big, size, shots, a.song, a.floor, a.theme)
            lost_keys(out / size, out / big)
            folders.append(big)
    report(out, folders)


if __name__ == "__main__":
    main()
