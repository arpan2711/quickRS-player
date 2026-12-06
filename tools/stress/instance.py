"""Single instance and the daily backup (P54.41 (7)), on the users' build (no drive mode: the guard and the
backups are off in drive mode). Its windows show on the desktop for a few seconds.

  python instance.py DIST_EXE   (runs it with --silent: no sound device)

QRS_DATA: a scratch data folder. Start A on it; start B on the same folder (must exit by itself, A keeps running);
start 5 more at once (all must exit); start C on another scratch folder (must keep running: the guard is per data
folder). Then A's daily backup folder (backups/<today>) is checked, and the backup holds whole JSON files only.
"""
import argparse
import datetime
import json
import os
import shutil
import subprocess
import sys
import time

sys.path.insert(0, os.path.dirname(__file__))
from qd import DATA  # noqa: E402


def start(exe, data, extra=()):
    e = dict(os.environ, QUICKRS_DATA=data)
    for k in ("QUICKRS_DRIVE", "QUICKRS_FRAMES"):
        e.pop(k, None)
    return subprocess.Popen([exe, "--silent", *extra], env=e)


def wait_exit(p, secs):
    try:
        p.wait(secs)
        return True
    except subprocess.TimeoutExpired:
        return False


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("exe")
    a = ap.parse_args()
    shutil.rmtree(os.path.join(DATA, "backups"), ignore_errors=True)
    other = os.path.join(os.path.dirname(os.path.abspath(DATA)), "instance_other")
    shutil.rmtree(other, ignore_errors=True)
    os.makedirs(other)
    res = {}
    pa = start(a.exe, DATA)
    time.sleep(6)
    res["A_running"] = pa.poll() is None
    t = time.time()
    pb = start(a.exe, DATA)
    res["B_exited"] = wait_exit(pb, 20)
    res["B_exit_s"] = round(time.time() - t, 1)
    res["B_code"] = pb.returncode
    many = [start(a.exe, DATA) for _ in range(5)]
    res["five_more_exited"] = sum(wait_exit(p, 25) for p in many)
    pc = start(a.exe, other)
    time.sleep(6)
    res["C_other_folder_running"] = pc.poll() is None
    res["A_still_running"] = pa.poll() is None
    for p in [pa, pc, *many, pb]:
        try:
            p.kill()
        except Exception:  # noqa: BLE001
            pass
    today = datetime.date.today().isoformat()
    bk = os.path.join(DATA, "backups", today)
    res["backup_today"] = os.path.isdir(bk)
    if os.path.isdir(bk):
        files = []
        for root, _, fs in os.walk(bk):
            files += [os.path.relpath(os.path.join(root, f), bk) for f in fs]
        res["backup_files"] = sorted(files)
        ok = True
        for f in files:
            if f.endswith(".json"):
                try:
                    json.load(open(os.path.join(bk, f), encoding="utf-8"))
                except Exception:  # noqa: BLE001
                    ok = False
        res["backup_json_whole"] = ok
    log = open(os.path.join(DATA, ".quickrs-cache", "quickrs.log"), encoding="utf-8", errors="replace").read()
    res["log"] = [l[21:200] for l in log.splitlines() if "instance" in l.lower() or "running" in l.lower()
                  or "backup" in l.lower()][-8:]
    shutil.rmtree(other, ignore_errors=True)
    print(json.dumps(res, indent=1))


if __name__ == "__main__":
    main()
