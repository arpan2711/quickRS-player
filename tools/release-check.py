"""The release check (0.6.0 QA, D697): run on the built downloads before they are published.

  python tools/release-check.py DIST [--version X.Y.Z] [--songs DIR] [--no-linux]
                                [--updater-old OLD_EXE --updater-cli CLI [--updater-click X,Y] [--updater-nav CMDS]]

DIST holds the release's files and its SHA256SUMS.txt (../quickRS-public/dist/vX.Y.Z: the Windows zip, the Mac zip
and dmg, the Linux AppImage and tar.gz). Checks, each PASS / FAIL / SKIP:

  sums       SHA256SUMS.txt has a line for every download, and every line matches its file
  names      quickRS-<ver>-windows-x64.zip, -macos-universal.zip / .dmg, -linux-x86_64.AppImage / .tar.gz
  layout     the Windows zip is flat (quickrs.exe, quickrs-cli.exe, README.txt, keys.example.json, make_shortcut.ps1,
             licences/), the Mac zip is quickRS.app/ alone, the tar.gz is quickRS-<ver>/ with its programs; no
             zip has a __MACOSX/ or ._name entry (D694), none carries keys.json or user data
  user paths no program in a zip or the tar.gz names a user folder (the AppImage holds the tar.gz's programs)
  version    `quickrs --version` and `quickrs-cli --version` say <ver>
  selftest   the Windows exe's `--selftest` (a first start on a fresh data folder at a simulated screen: the window
             fitted to it, the setup's pages, then a song in the player, every frame's text checked; D697) at
             1366x768, 1600x900 and 1280x720, each twice: fresh, then on the data the first run left (the
             later-start way the 1366 x 768 blank player took, D696). On Windows with WSL's Ubuntu-22.04 and Xvfb,
             the AppImage's too (--no-linux leaves it out). The Mac's: run it on a Mac by hand (below)
  updater    tools/stress/updater.py's fake release, good case, from OLD_EXE (a drive-mode build of the previous
             version) to this zip's quickrs.exe; only with --updater-old

Exit code 0 only when nothing FAILED and nothing was SKIPPED (--allow-skip lets SKIPs pass). On a Mac:
`quickRS.app/Contents/MacOS/quickrs --selftest --screen 1366x768 --songs <dir>` (exit 0 = passed).
"""
import argparse
import hashlib
import json
import os
import re
import shutil
import subprocess
import sys
import tarfile
import tempfile
import zipfile

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(HERE)
SCREENS = ["1366x768", "1600x900", "1280x720"]
results = []


def say(check, status, detail=""):
    results.append((check, status, detail))
    print(f"[{status:4}] {check}: {detail}", flush=True)


def sha(path):
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def names_for(ver):
    return {
        "win": f"quickRS-{ver}-windows-x64.zip",
        "maczip": f"quickRS-{ver}-macos-universal.zip",
        "dmg": f"quickRS-{ver}-macos-universal.dmg",
        "appimage": f"quickRS-{ver}-linux-x86_64.AppImage",
        "tar": f"quickRS-{ver}-linux-x86_64.tar.gz",
    }


def guess_version(dist):
    for f in os.listdir(dist):
        m = re.match(r"quickRS-(\d+\.\d+\.\d+(?:-[\w.]+)?)-windows-x64\.zip$", f)
        if m:
            return m.group(1)
    return None


def check_sums(dist, names):
    path = os.path.join(dist, "SHA256SUMS.txt")
    if not os.path.isfile(path):
        say("sums", "FAIL", "no SHA256SUMS.txt")
        return
    lines = {}
    for line in open(path, encoding="utf-8").read().splitlines():
        m = re.match(r"^([0-9a-fA-F]{64})\s+\*?(.+?)\s*$", line)
        if m:
            lines[m.group(2)] = m.group(1).lower()
    bad = []
    for name in names.values():
        f = os.path.join(dist, name)
        if name not in lines:
            bad.append(f"{name}: no line")
        elif not os.path.isfile(f):
            bad.append(f"{name}: listed, no file")
        elif sha(f) != lines[name]:
            bad.append(f"{name}: sum differs")
    say("sums", "FAIL" if bad else "PASS", "; ".join(bad) or f"{len(names)} download(s), every line matches")


def check_names(dist, names):
    missing = [n for n in names.values() if not os.path.isfile(os.path.join(dist, n))]
    extra = [f for f in os.listdir(dist) if f.startswith("quickRS-") and f not in names.values()]
    detail = "; ".join([f"missing {m}" for m in missing] + [f"unexpected {e}" for e in extra])
    say("names", "FAIL" if missing or extra else "PASS", detail or f"{len(names)}, named as the updater and docs expect")


MAC_JUNK = re.compile(r"(^|/)__MACOSX(/|$)|(^|/)\._")
PRIVATE = re.compile(r"(^|/)(keys\.json|config\.json|userdata\.json|progress\.json)$", re.I)


def check_zip_layout(path, expect_top, what):
    if not os.path.isfile(path):
        say(f"layout {what}", "SKIP", "no file")
        return
    infos = zipfile.ZipFile(path).infolist()
    names = [i.filename for i in infos]
    # (Python shows a Windows zip's backslashes as slashes: the raw names say how it was written; Compress-Archive
    # writes them, which every unzip and the updater take, so it's said, not failed)
    backslashed = sum("\\" in i.orig_filename for i in infos)
    junk = [n for n in names if MAC_JUNK.search(n)]
    private = [n for n in names if PRIVATE.search(n)]
    top = sorted({n.split("/")[0] for n in names})
    bad = []
    if junk:
        bad.append(f"macOS metadata entries: {junk[:5]}")
    if private:
        bad.append(f"user data or keys: {private}")
    if top != sorted(expect_top):
        bad.append(f"top level {top}, expected {sorted(expect_top)}")
    note = f" ({backslashed} paths written with backslashes)" if backslashed else ""
    say(f"layout {what}", "FAIL" if bad else "PASS", ("; ".join(bad) or f"{len(names)} entries, {top}") + note)


def check_tar_layout(path, ver):
    if not os.path.isfile(path):
        say("layout linux tar.gz", "SKIP", "no file")
        return
    names = tarfile.open(path).getnames()
    want = {f"quickRS-{ver}/{n}" for n in ["quickrs", "quickrs-cli", "quickrs.desktop", "quickrs.png", "README.txt"]}
    bad = []
    if sorted({n.split("/")[0] for n in names}) != [f"quickRS-{ver}"]:
        bad.append("not one quickRS-<ver>/ folder")
    if not want <= set(names):
        bad.append(f"missing {sorted(want - set(names))}")
    if any(MAC_JUNK.search(n) or PRIVATE.search(n) for n in names):
        bad.append("metadata, keys or user data inside")
    say("layout linux tar.gz", "FAIL" if bad else "PASS", "; ".join(bad) or f"{len(names)} entries")


# a user folder, as a path inside a program spells it: C:\Users\<name>\..., /Users/<name>/..., /home/<name>/...
USER_DIR = re.compile(rb'(?i)(?:[A-Z]:[\\/]+Users[\\/]+|/Users/|/home/)[^\\/\x00"<>|:*?\r\n ][^\\/\x00"<>|:*?\r\n]{0,63}[\\/]')
PROGRAMS = ("quickrs", "quickrs-cli", "quickrs.exe", "quickrs-cli.exe")


def user_paths(data, user=None):
    """The user folders a program's bytes name (panic texts, a pdb path), as written; `user`: also looked for as
    UTF-16, the way a Windows resource would hold it."""
    found = sorted({m.group().decode("latin1") for m in USER_DIR.finditer(data)})
    if user and f"Users\\{user}".encode("utf-16-le") in data:
        found.append(f"Users\\{user} (UTF-16)")
    return found


def check_user_paths(path, what):
    """No program in a download names a user folder (P61 round 2, M3)."""
    if not os.path.isfile(path):
        say(f"user paths {what}", "SKIP", "no file")
        return
    if path.endswith(".zip"):
        z = zipfile.ZipFile(path)
        members = [(n, lambda n=n: z.read(n)) for n in z.namelist()]
    else:
        t = tarfile.open(path)
        members = [(m.name, lambda m=m: t.extractfile(m).read()) for m in t.getmembers() if m.isfile()]
    user = os.environ.get("USERNAME") or os.environ.get("USER")
    programs = [(n, read) for n, read in members if n.replace("\\", "/").rsplit("/", 1)[-1] in PROGRAMS]
    bad = []
    for name, read in programs:
        found = user_paths(read(), user)
        if found:
            # (the name itself isn't printed: this output gets pasted places)
            shown = found[0].replace(user, "<you>") if user else found[0]
            bad.append(f"{name}: {len(found)} (first: {shown})")
    if not programs:
        bad.append("no program found to look in")
    say(f"user paths {what}", "FAIL" if bad else "PASS", "; ".join(bad) or f"{len(programs)} programs, none")


LICENCES = ["quickRS.txt", "Manrope-OFL.txt", "Bravura-OFL.txt", "pedal-fonts-OFL.txt", "room-fonts-OFL.txt", "ww2ogg.txt",
            "THIRD-PARTY-NOTICES.txt"]


def check_licences(path, what):
    """Every download carries the licence notices (the AppImage holds the same folder as the tar.gz)."""
    if not os.path.isfile(path):
        say(f"licences {what}", "SKIP", "no file")
        return
    if path.endswith(".zip"):
        names = [n.replace("\\", "/") for n in zipfile.ZipFile(path).namelist()]
    else:
        names = tarfile.open(path).getnames()
    have = {n.rsplit("/", 1)[-1] for n in names if "licences/" in n}
    missing = [n for n in LICENCES if n not in have]
    say(f"licences {what}", "FAIL" if missing else "PASS", f"missing {missing}" if missing else "all there")


def run(cmd, env=None, timeout=200):
    e = dict(os.environ)
    e.update(env or {})
    try:
        p = subprocess.run(cmd, env=e, capture_output=True, text=True, timeout=timeout)
        return p.returncode, (p.stdout or "") + (p.stderr or "")
    except subprocess.TimeoutExpired:
        return None, "timed out"


def check_version(exe, cli, ver):
    for name, prog in [("quickrs", exe), ("quickrs-cli", cli)]:
        code, out = run([prog, "--version"], timeout=30)
        ok = code == 0 and ver in out
        say(f"version {name}", "PASS" if ok else "FAIL", out.strip().splitlines()[-1] if out.strip() else f"exit {code}")


def selftest_line(out):
    lines = [l for l in out.splitlines() if l.startswith("selftest:")]
    return lines[-1] if lines else out.strip()[-300:]


def check_selftest_windows(exe, songs, work):
    for screen in SCREENS:
        data = os.path.join(work, f"data-{screen}")
        for run_no, how in [(1, "first start"), (2, "a later start")]:
            cmd = [exe, "--selftest", "--screen", screen]
            if songs:
                cmd += ["--songs", songs]
            code, out = run(cmd, env={"QUICKRS_DATA": data}, timeout=240)
            line = selftest_line(out)
            say(f"selftest windows {screen} ({how})", "PASS" if code == 0 else "FAIL", f"exit {code}: {line}")


def wsl_path(p):
    p = os.path.abspath(p).replace("\\", "/")
    return f"/mnt/{p[0].lower()}{p[2:]}" if re.match(r"^[A-Za-z]:", p) else p


def check_selftest_linux(appimage, songs, work):
    if not shutil.which("wsl"):
        say("selftest linux", "SKIP", "no WSL here: run the AppImage's --selftest under Xvfb by hand")
        return
    script = os.path.join(work, "linux-selftest.sh")
    with open(script, "w", newline="\n") as f:
        f.write(f"""set -u
command -v Xvfb >/dev/null || {{ echo "selftest: SKIP (no Xvfb: apt install xvfb libxkbcommon-x11-0)"; exit 77; }}
W=$(mktemp -d); cp "{wsl_path(appimage)}" "$W/q.AppImage"; chmod +x "$W/q.AppImage"
N0=96
for S in {' '.join(SCREENS)}; do
  D=$(mktemp -d); N0=$((N0+1))
  Xvfb :$N0 -screen 0 ${{S}}x24 >/dev/null 2>&1 & X=$!; sleep 1
  for N in 1 2; do
    DISPLAY=:$N0 WAYLAND_DISPLAY= QUICKRS_DATA=$D APPIMAGE_EXTRACT_AND_RUN=1 timeout 240 "$W/q.AppImage" --selftest \\
      --screen $S {('--songs "' + wsl_path(songs) + '"') if songs else ''} 2>/dev/null | grep '^selftest:' | sed "s/^/$S run $N: /"
    echo "$S run $N exit ${{PIPESTATUS[0]}}"
  done
  kill $X 2>/dev/null; wait $X 2>/dev/null; rm -rf "$D"
done
rm -rf "$W"
""")
    code, out = run(["wsl", "-d", "Ubuntu-22.04", "--", "bash", wsl_path(script)], timeout=1800)
    if code == 77 or "selftest: SKIP" in out:
        say("selftest linux", "SKIP", out.strip()[-200:])
        return
    for screen in SCREENS:
        for n, how in [(1, "first start"), (2, "a later start")]:
            m = re.search(rf"^{screen} run {n} exit (\d+)$", out, re.M)
            line = re.search(rf"^{screen} run {n}: (.*)$", out, re.M)
            ok = m is not None and m.group(1) == "0"
            say(f"selftest linux {screen} ({how})", "PASS" if ok else "FAIL",
                (line.group(1) if line else out.strip()[-300:]))


def check_updater(args, new_exe, work):
    if not args.updater_old:
        say("updater", "SKIP", "give --updater-old (a drive-mode build of the previous version) and --updater-cli")
        return
    data = os.path.join(work, "updater-data")
    os.makedirs(data, exist_ok=True)
    with open(os.path.join(data, "config.json"), "w") as f:
        # (the test songs: updater.py waits for "library ready" on each start, which is only logged once the library
        # has a song; an empty library never says it, and RS's psarcs aren't listed without keys)
        json.dump({"library_dirs": [args.songs]} if args.songs else {}, f)
    cmd = [sys.executable, os.path.join(HERE, "stress", "updater.py"), args.updater_old, new_exe, args.updater_cli,
           os.path.join(work, "updater"), "--case", "good", "--version", args.version]
    if args.updater_click:
        cmd += ["--click", args.updater_click]
    if args.updater_nav:
        cmd += ["--nav", args.updater_nav]
    code, out = run(cmd, env={"QRS_EXE": args.updater_old, "QRS_DATA": data}, timeout=900)
    ok = code == 0 and '"exe_is_new": true' in out and '"panics": []' in out
    say("updater", "PASS" if ok else "FAIL", out.strip()[-400:])


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("dist")
    ap.add_argument("--version")
    default_songs = os.path.join(os.path.dirname(ROOT), "quickRS-testlib", "songs")
    ap.add_argument("--songs", default=default_songs if os.path.isdir(default_songs) else None)
    ap.add_argument("--no-linux", action="store_true")
    ap.add_argument("--windows-only", action="store_true", help="a release with the Windows zip and its sum alone")
    ap.add_argument("--no-linux-files", action="store_true", help="a release for Windows and Mac, with no Linux files")
    ap.add_argument("--updater-old")
    ap.add_argument("--updater-cli")
    ap.add_argument("--updater-click")
    ap.add_argument("--updater-nav")
    ap.add_argument("--allow-skip", action="store_true")
    args = ap.parse_args()
    dist = os.path.abspath(args.dist)
    args.version = args.version or guess_version(dist)
    if not args.version:
        raise SystemExit("no quickRS-<ver>-windows-x64.zip in DIST: give --version")
    names = names_for(args.version)
    keys = ["win"] if args.windows_only else ["win", "maczip", "dmg"] if args.no_linux_files else list(names)
    ship = {k: names[k] for k in keys}
    print(f"release check: quickRS {args.version} in {dist}", flush=True)
    check_names(dist, ship)
    check_sums(dist, ship)
    check_zip_layout(os.path.join(dist, names["win"]), ["quickrs.exe", "quickrs-cli.exe", "README.txt",
                     "keys.example.json", "make_shortcut.ps1", "licences"], "windows zip")
    if "maczip" in ship:
        check_zip_layout(os.path.join(dist, names["maczip"]), ["quickRS.app"], "mac zip")
    if "tar" in ship:
        check_tar_layout(os.path.join(dist, names["tar"]), args.version)
    for key, what in [("win", "windows zip"), ("maczip", "mac zip"), ("tar", "linux tar.gz")]:
        if key not in ship:
            continue
        check_licences(os.path.join(dist, names[key]), what)
        check_user_paths(os.path.join(dist, names[key]), what)
    work = tempfile.mkdtemp(prefix="quickrs-release-check-")
    try:
        win = os.path.join(dist, names["win"])
        if os.name == "nt" and os.path.isfile(win):
            unpacked = os.path.join(work, "win")
            zipfile.ZipFile(win).extractall(unpacked)
            exe, cli = os.path.join(unpacked, "quickrs.exe"), os.path.join(unpacked, "quickrs-cli.exe")
            check_version(exe, cli, args.version)
            if not args.songs:
                say("selftest songs", "SKIP", "no --songs folder: the player isn't checked")
            check_selftest_windows(exe, args.songs, work)
            check_updater(args, exe, work)
        else:
            say("selftest windows", "SKIP", "not on Windows (or no Windows zip)")
        appimage = os.path.join(dist, names["appimage"])
        if args.no_linux or "appimage" not in ship:
            say("selftest linux", "SKIP", "--no-linux" if "appimage" in ship else "not in this release")
        elif os.path.isfile(appimage):
            check_selftest_linux(appimage, args.songs, work)
        say("selftest mac", "SKIP", "run it on a Mac: quickRS.app/Contents/MacOS/quickrs --selftest --screen 1366x768")
    finally:
        shutil.rmtree(work, ignore_errors=True)
    failed = [r for r in results if r[1] == "FAIL"]
    skipped = [r for r in results if r[1] == "SKIP" and r[0] != "selftest mac"]
    print(f"\n{len(results)} checks: {len(failed)} failed, {len(skipped)} skipped (the Mac's selftest is by hand)")
    if failed or (skipped and not args.allow_skip):
        sys.exit(1)


if __name__ == "__main__":
    main()
