"""The updater end to end against a local fake release, no network (P54.41 (9)), in drive mode.

  python updater.py OLD_EXE NEW_EXE CLI WORK [--case good|badsum|cutzip|garbage|noasset|nonet] [--click X,Y]
                    [--version 0.6.0] [--as 0.5.6]

WORK/install gets a copy of OLD_EXE (a default-features build: drive mode) plus a user file (config.json) that
the release's zip also carries (it must not be replaced). WORK/release gets quickRS-<version>-windows-x64.zip
(quickRS-<version>/quickrs.exe = NEW_EXE, a NEWFILE.txt, a config.json), the Mac zip and dmg and the Linux AppImage
beside it (stand-ins: the release's real shape), SHA256SUMS.txt (`quickrs-cli sums`) and the GitHub-shaped release
JSON pointing at them as local paths. The app runs with QUICKRS_UPDATE_URL = that JSON and QUICKRS_UPDATE_AS=<as>
(so <version> is newer), the update check due. Cases: good (installed, restarted, the old exe renamed .old and
cleaned up on the next start), badsum (a wrong sum: refused, nothing changed), cutzip (the zip cut short, its sum
matching: refused), garbage (the JSON isn't a release), noasset (no Windows zip), nonet (the zip's address doesn't
answer). Prints the "before update" backups before and after (P54.45: only the good case adds one) and the words
the failure showed (the log keeps the detail).
--click: where "Update now" is (from the first run's shot `upd_notice`); without it the run stops after the shot.
"""
import argparse
import hashlib
import json
import os
import shutil
import subprocess
import sys
import time
import zipfile

sys.path.insert(0, os.path.dirname(__file__))
from qd import DATA, App, panics  # noqa: E402


def sha(p):
    return hashlib.sha256(open(p, "rb").read()).hexdigest()


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("old")
    ap.add_argument("new")
    ap.add_argument("cli")
    ap.add_argument("work")
    ap.add_argument("--case", default="good")
    ap.add_argument("--click")
    ap.add_argument("--version", default="0.6.0")
    ap.add_argument("--as", dest="as_version", default="0.5.6")
    ap.add_argument("--nav", help="drive commands before the shot, ';'-separated (to Settings › Updates, Check now)")
    a = ap.parse_args()
    work = os.path.abspath(a.work)
    shutil.rmtree(work, ignore_errors=True)
    inst, rel = os.path.join(work, "install"), os.path.join(work, "release")
    os.makedirs(inst)
    os.makedirs(rel)
    exe = os.path.join(inst, "quickrs.exe")
    shutil.copy(a.old, exe)
    open(os.path.join(inst, "config.json"), "w").write('{"mine": true}')
    ver = a.version
    zname = f"quickRS-{ver}-windows-x64.zip"
    zpath = os.path.join(rel, zname)
    with zipfile.ZipFile(zpath, "w", zipfile.ZIP_DEFLATED) as z:
        z.write(a.new, f"quickRS-{ver}/quickrs.exe")
        z.writestr(f"quickRS-{ver}/NEWFILE.txt", f"from {ver}")
        z.writestr(f"quickRS-{ver}/config.json", '{"from_the_zip": true}')
    others = [f"quickRS-{ver}-macos-universal.zip", f"quickRS-{ver}-macos-universal.dmg",
              f"quickRS-{ver}-linux-x86_64.AppImage"]
    for o in others:
        open(os.path.join(rel, o), "wb").write(b"stand-in for " + o.encode())
    subprocess.run([a.cli, "sums", zpath, *[os.path.join(rel, o) for o in others[:2]], "--output",
                    os.path.join(rel, "SHA256SUMS.txt")], check=True, capture_output=True)
    if a.case == "badsum":
        open(os.path.join(rel, "SHA256SUMS.txt"), "w").write("0" * 64 + "  " + zname + "\n")
    if a.case == "cutzip":
        data = open(zpath, "rb").read()
        open(zpath, "wb").write(data[: len(data) // 2])
        open(os.path.join(rel, "SHA256SUMS.txt"), "w").write(sha(zpath) + "  " + zname + "\n")
    zurl = zpath.replace("\\", "/")
    if a.case == "nonet":
        zurl = f"https://127.0.0.1:9/{zname}"
    assets = [{"name": zname, "browser_download_url": zurl},
              {"name": "SHA256SUMS.txt", "browser_download_url": os.path.join(rel, "SHA256SUMS.txt").replace("\\", "/")}]
    assets += [{"name": o, "browser_download_url": os.path.join(rel, o).replace("\\", "/")} for o in others]
    if a.case == "noasset":
        assets = assets[1:]
    relj = {"tag_name": f"v{ver}", "html_url": f"https://github.com/arpan2711/quickRS-player/releases/tag/v{ver}",
            "assets": assets}
    jpath = os.path.join(rel, "latest.json")
    if a.case == "garbage":
        open(jpath, "wb").write(os.urandom(300))
    else:
        json.dump(relj, open(jpath, "w"), indent=1)
    cfgp = os.path.join(DATA, "config.json")
    cfg = json.load(open(cfgp, encoding="utf-8"))
    cfg["update_check"] = True
    cfg["update_last_check"] = 0
    cfg.pop("update_skip", None)
    json.dump(cfg, open(cfgp, "w"), indent=1)
    env = {"QUICKRS_UPDATE_URL": jpath, "QUICKRS_UPDATE_AS": a.as_version, "QUICKRS_DEV_SWAP": "0"}
    bkdir = os.path.join(DATA, "backups")

    def update_backups():
        return sorted(d for d in os.listdir(bkdir) if d.startswith("before-update")) if os.path.isdir(bkdir) else []
    old_hash = sha(exe)
    res = {"case": a.case, "backups_before": update_backups()}
    app = App(args=["--size", "1600x900"], frames=None, exe=exe, env=env)
    try:
        app.wait_log(r"library ready at", 300)
        time.sleep(6)
        # (the check on start runs only with sound devices; here Settings › Updates' "Check now" asks)
        for c in (a.nav or "").split(";"):
            if c.strip():
                app.cmd(c.strip())
                time.sleep(1.2)
        app.cmd("shot upd_notice")
        if a.click:
            x, y = a.click.split(",")
            app.cmd(f"click {x} {y}")
            t0 = time.time()
            while app.alive() and time.time() - t0 < 60:
                time.sleep(0.5)
            res["old_exited"] = not app.alive()
            time.sleep(8)
            app.cmd("shot upd_after") if app.alive() else None
        log = app.logtext()
    finally:
        app.close()
    res["update_lines"] = [l[21:300] for l in log.splitlines() if "update" in l.lower()][-8:]
    res["backups_after"] = update_backups()
    res["failure"] = [l.split("failed: ", 1)[1] for l in log.splitlines() if " failed: " in l and "update" in l][-1:]
    res["exe_replaced"] = sha(exe) != old_hash
    res["exe_is_new"] = sha(exe) == sha(a.new)
    res["newfile"] = os.path.exists(os.path.join(inst, "NEWFILE.txt"))
    res["config_kept"] = open(os.path.join(inst, "config.json")).read() == '{"mine": true}'
    res["install_dir"] = sorted(os.listdir(inst))
    res["panics"] = panics(log)
    # the restarted app (if any) runs on: find and close quickrs processes started from this install
    import psutil
    for p in psutil.process_iter(["exe", "pid"]):
        try:
            if p.info["exe"] and os.path.normcase(p.info["exe"]).startswith(os.path.normcase(inst)):
                res["restarted_pid"] = p.info["pid"]
                p.kill()
        except Exception:  # noqa: BLE001
            pass
    if a.case == "good" and a.click:
        # the next start tidies up the .old files
        time.sleep(2)
        app = App(args=["--size", "1600x900"], frames=None, exe=exe, env={"QUICKRS_DEV_SWAP": "0"})
        try:
            app.wait_log(r"library ready at", 300)
            time.sleep(3)
        finally:
            app.close()
        res["after_next_start"] = sorted(os.listdir(inst))
    print(json.dumps(res, indent=1))


if __name__ == "__main__":
    main()
