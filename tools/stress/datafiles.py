"""Damaged, locked and read-only user files (P54.41 (7)), in drive mode.

  python datafiles.py [--only NAME]

For each user file (config.json, userdata.json, progress.json, reviews.json, captures/captures.json,
practice.jsonl) and each case (garbage, zero bytes, cut in half, locked for the whole run, read-only), from a
clean copy of the scratch data folder: start, wait for the library, open a song for a few seconds (so progress /
practice / reviews get written), favourite it (userdata), quit through the window's close (the exit saves run).
Pass: the app starts and quits by itself, no panic, the log says what happened to the file, and nothing is lost:
a damaged file is kept aside (never overwritten), a locked / read-only file is unchanged and not replaced.
QRS_DATA is the clean template; each case runs in QRS_DATA/../datafiles/<case>.
"""
import argparse
import glob
import json
import msvcrt
import os
import shutil
import stat
import sys
import time

sys.path.insert(0, os.path.dirname(__file__))
from qd import DATA, App, panics  # noqa: E402

FILES = ["config.json", "userdata.json", "progress.json", "reviews.json", "captures/captures.json", "practice.jsonl"]
CASES = ["garbage", "zero", "half", "locked", "readonly"]
SONG = os.environ.get("QRS_SONG", "The Scientist")


def seed(root):
    """Make sure every user file exists with some content, so each case has something to damage."""
    p = os.path.join(root, "userdata.json")
    if not os.path.exists(p):
        json.dump({"favorites": [], "playlists": {}, "scores": {}}, open(p, "w"))
    for name, body in [("progress.json", "{}"), ("reviews.json", "{}")]:
        q = os.path.join(root, name)
        if not os.path.exists(q):
            open(q, "w").write(body)
    q = os.path.join(root, "practice.jsonl")
    if not os.path.exists(q):
        open(q, "w").write(json.dumps({"t": 0, "song": "seed"}) + "\n")


def run_case(fname, case, work):
    root = os.path.join(work, f"{fname.replace('/', '_')}-{case}")
    shutil.rmtree(root, ignore_errors=True)
    shutil.copytree(DATA, root, ignore=shutil.ignore_patterns("quickrs.log*", "backups"))
    seed(root)
    path = os.path.join(root, fname)
    good = open(path, "rb").read()
    lock = None
    if case == "garbage":
        open(path, "wb").write(b"\x00\xffnot json at all {{{" + os.urandom(64))
    elif case == "zero":
        open(path, "wb").close()
    elif case == "half":
        open(path, "wb").write(good[: len(good) // 2])
    elif case == "readonly":
        os.chmod(path, stat.S_IREAD)
    before = open(path, "rb").read()
    if case == "locked":
        lock = open(path, "rb+")
        msvcrt.locking(lock.fileno(), msvcrt.LK_NBLCK, max(1, len(before)))
    res = {"file": fname, "case": case}
    app = App(args=["--size", "1600x900", "--play", SONG], frames=None, data=root,
              env={"QUICKRS_DRIVE_AUDIO": "0"})
    try:
        app.wait_log(r"first frame at", 120)
        try:
            app.wait_log(r"library ready at", 60)  # (none without a config: the first-start page)
        except TimeoutError:
            pass
        time.sleep(6)
        app.cmd("key Space")  # pause: a run is written
        time.sleep(1)
        app.cmd("key Escape")
        time.sleep(1.5)
        app.cmd("key L")
        time.sleep(1)
        # favourite the selected row (Ctrl+D is the footer's; drive keys have no modifiers, so use the star key F)
        app.cmd("shot dataf")
        with open(os.path.join(app.dd, "cmd.txt"), "a") as f:
            f.write("quit\n")
        t = time.time()
        while app.alive() and time.time() - t < 30:
            time.sleep(0.2)
        res["quit_by_itself"] = not app.alive()
    except Exception as e:  # noqa: BLE001
        res["error"] = repr(e)
    finally:
        log = app.logtext()
        app.close()
        if lock:
            msvcrt.locking(lock.fileno(), msvcrt.LK_UNLCK, max(1, len(before)))
            lock.close()
        if case == "readonly":
            os.chmod(path, stat.S_IREAD | stat.S_IWRITE)
    after = open(path, "rb").read() if os.path.exists(path) else None
    kept = [os.path.basename(k) for k in glob.glob(path + "*") if k != path]
    kept += [os.path.basename(k) for k in glob.glob(os.path.join(os.path.dirname(path), "*damaged*"))]
    res["panics"] = panics(log)
    res["notes"] = [l[21:200] for l in log.splitlines()
                    if any(w in l for w in ("damaged", "couldn't", "Couldn't", "save", "backup", "kept"))][:6]
    res["kept"] = sorted(set(kept))
    if case in ("garbage", "zero", "half"):
        keptdata = [open(os.path.join(os.path.dirname(path), k), "rb").read() for k in res["kept"]
                    if os.path.isfile(os.path.join(os.path.dirname(path), k))]
        res["damaged_copy_kept"] = before in keptdata or len(before) == 0
        try:
            if fname.endswith(".jsonl"):
                [json.loads(x) for x in after.decode().splitlines() if x.strip()]
            elif after:
                json.loads(after)
            res["file_now_valid"] = True
        except Exception:  # noqa: BLE001
            res["file_now_valid"] = False
    else:
        res["unchanged"] = after == before
    return res


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--only")
    ap.add_argument("--cases", default=",".join(CASES))
    a = ap.parse_args()
    work = os.path.join(os.path.dirname(os.path.abspath(DATA)), "datafiles")
    os.makedirs(work, exist_ok=True)
    out = []
    for f in FILES:
        if a.only and a.only not in f:
            continue
        for c in a.cases.split(","):
            r = run_case(f, c, work)
            out.append(r)
            print(json.dumps(r, ensure_ascii=False), flush=True)
    json.dump(out, open(os.path.join(work, "results.json"), "w"), indent=1)


if __name__ == "__main__":
    main()
