"""Parallel conversions (P54.41 (8)): several `quickrs-cli convert-folder` at once from one folder of psarcs, each
into its own scratch folder, plus `--same N` of them into one shared folder (two converters racing on the same
outputs). Checks every run's exit code and report, then that every output feedpak opens (`quickrs-cli info`).

  python parallel_convert.py CLI FROM OUTROOT [--jobs 6] [--same 2] [--keys keys.json] [--extra-from DIR]
"""
import argparse
import glob
import os
import shutil
import subprocess
import time
from concurrent.futures import ThreadPoolExecutor


def run(cmd):
    t = time.time()
    p = subprocess.run(cmd, capture_output=True, text=True, encoding="utf-8", errors="replace")
    return p.returncode, round(time.time() - t, 1), p.stdout + p.stderr


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("cli")
    ap.add_argument("src")
    ap.add_argument("outroot")
    ap.add_argument("--jobs", type=int, default=6)
    ap.add_argument("--same", type=int, default=2)
    ap.add_argument("--keys")
    a = ap.parse_args()
    shutil.rmtree(a.outroot, ignore_errors=True)
    os.makedirs(a.outroot)
    k = ["--keys", a.keys] if a.keys else []
    outs = [os.path.join(a.outroot, f"own{i}") for i in range(a.jobs)]
    outs += [os.path.join(a.outroot, "shared")] * a.same
    t0 = time.time()
    with ThreadPoolExecutor(len(outs)) as ex:
        res = list(ex.map(lambda o: run([a.cli, *k, "convert-folder", a.src, o]), outs))
    wall = round(time.time() - t0, 1)
    for o, (rc, secs, out) in zip(outs, res):
        tail = [l for l in out.splitlines() if l.strip()][-2:]
        print(f"{os.path.basename(o):8s} exit {rc} {secs:6.1f} s  {' | '.join(tail)[:200]}")
    bad = []
    packs = sorted(set(glob.glob(os.path.join(a.outroot, "*", "*.feedpak"))))
    for f in packs:
        rc, _, out = run([a.cli, *k, "info", f])
        if rc != 0:
            bad.append((f, out.strip().splitlines()[-1:] if out.strip() else ""))
    leftovers = [f for f in glob.glob(os.path.join(a.outroot, "*", "*")) if not f.endswith(".feedpak")]
    print(f"wall {wall} s, {len(packs)} feedpaks written, {len(bad)} don't open, leftovers {leftovers[:10]}")
    for b in bad[:20]:
        print("  BAD", b)


if __name__ == "__main__":
    main()
