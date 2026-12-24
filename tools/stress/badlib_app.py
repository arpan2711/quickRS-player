"""The app on a library of bad files (P54.41 (5)), in drive mode.

  python badlib_app.py BADLIB [--opens 40]

Before starting: one feedpak is locked (a byte-range lock held for the whole run), one made unreadable (an ACL
deny), and a folder of 300 synthetic psarcs (`BADLIB/../vanish`, copied from BADLIB/synth_songs) is added to the
library and renamed away 0.5 s after start, mid-scan (the index starts empty). Then: the library page, every row
opened in turn (Enter, 2.5 s, Escape), a search, a rescan. Pass: the app never exits, the log has no panic.
Undoes the lock and the ACL at the end.
"""
import argparse
import getpass
import json
import msvcrt
import os
import shutil
import subprocess
import sys
import time

sys.path.insert(0, os.path.dirname(__file__))
from qd import DATA, App, panics  # noqa: E402


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("badlib")
    ap.add_argument("--opens", type=int, default=40)
    a = ap.parse_args()
    bad = os.path.abspath(a.badlib)
    vanish = os.path.join(os.path.dirname(bad), "vanish")
    gone = vanish + "_gone"
    for d in (vanish, gone):
        shutil.rmtree(d, ignore_errors=True)
    os.makedirs(vanish)
    src = os.path.join(bad, "synth_songs")
    songs = sorted(os.listdir(src))
    for i in range(300):
        shutil.copy(os.path.join(src, songs[i % len(songs)]), os.path.join(vanish, f"v{i:03d}_{songs[i % len(songs)]}"))
    cfgp = os.path.join(DATA, "config.json")
    cfg = json.load(open(cfgp, encoding="utf-8")) if os.path.exists(cfgp) else {}
    cfg["library_dirs"] = [bad, vanish]
    cfg["update_check"] = False
    json.dump(cfg, open(cfgp, "w", encoding="utf-8"), indent=1)
    shutil.rmtree(os.path.join(DATA, ".quickrs-cache", "library.json"), ignore_errors=True)
    try:
        os.remove(os.path.join(DATA, ".quickrs-cache", "library.json"))
    except OSError:
        pass
    locked = os.path.join(bad, "zipped_minimal.feedpak")
    denied = os.path.join(bad, "zipped_extended.feedpak")
    fh = open(locked, "rb+")
    msvcrt.locking(fh.fileno(), msvcrt.LK_NBLCK, os.path.getsize(locked))
    me = getpass.getuser()
    subprocess.run(["icacls", denied, "/deny", f"{me}:(R)"], capture_output=True)
    app = None
    result = {}
    try:
        app = App(args=["--size", "1600x900"], frames=None)
        time.sleep(0.5)
        os.rename(vanish, gone)
        result["vanished_at_s"] = round(time.perf_counter() - app.t0, 2)
        app.wait_log(r"library ready at", 300)
        time.sleep(3)
        app.cmd("key L")
        time.sleep(1.5)
        app.cmd("shot badlib_library")
        opened = 0
        for i in range(a.opens):
            app.cmd("key ArrowDown")
            time.sleep(0.2)
            app.cmd("key Enter")
            time.sleep(2.5)
            if i in (0, 5, 20):
                app.cmd(f"shot badlib_open{i}")
            app.cmd("key Escape")
            time.sleep(1.0)
            app.cmd("key L")
            time.sleep(0.6)
            opened += 1
        result["opened"] = opened
        for ch in "ünï 日本":
            app.cmd("text " + ch)
        time.sleep(1)
        app.cmd("shot badlib_search")
        os.rename(gone, vanish)  # the folder comes back
        app.cmd("key F5")
        time.sleep(5)
        app.cmd("shot badlib_end")
        result["alive"] = app.alive()
        result["sample"] = app.sample()
    finally:
        log = app.logtext() if app else ""
        if app:
            app.close()
        msvcrt.locking(fh.fileno(), msvcrt.LK_UNLCK, os.path.getsize(locked))
        fh.close()
        subprocess.run(["icacls", denied, "/remove:d", me], capture_output=True)
        for d in (vanish, gone):
            shutil.rmtree(d, ignore_errors=True)
    result["panics"] = panics(log)
    result["log_errors"] = [l[:200] for l in log.splitlines() if "error" in l.lower() or "couldn't" in l][:40]
    print(json.dumps(result, indent=1, ensure_ascii=False))


if __name__ == "__main__":
    main()
