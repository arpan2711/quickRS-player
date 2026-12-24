"""A library folder of bad files (P54.41 (5)), synthetic only.

  python badlib.py OUT [--synth DIR] [--huge]

OUT gets: zero-byte and garbage psarc / feedpak / xml / wav / ogg / nam / json files; a psarc header with nothing
after it; zipped feedpaks made from the repo's MIT fixtures (whole, cut short, a garbage manifest, a zip bomb-ish
manifest of 50 MB of spaces); the fixtures under a non-ASCII folder and at the bottom of a 300+ character deep folder
tree; a feedpak folder with no manifest; with --synth, the synthetic psarcs from `stress_files write_synthetic_songs`
(good and damaged); with --huge, a 2 GB sparse psarc ("PSAR" then zeros) and a 2 GB garbage feedpak.
Locked and unreadable files are made by `lockfiles.ps1` (they need to be held open / ACL'd while the app runs).
"""
import argparse
import os
import random
import shutil
import zipfile

HERE = os.path.dirname(os.path.abspath(__file__))
FIX = os.path.join(HERE, "..", "..", "crates", "qrs-formats", "tests", "fixtures", "feedpak")


def zip_dir(src, dst, mangle=None):
    with zipfile.ZipFile(dst, "w", zipfile.ZIP_DEFLATED) as z:
        for root, _, files in os.walk(src):
            for f in files:
                p = os.path.join(root, f)
                rel = os.path.relpath(p, src).replace("\\", "/")
                data = open(p, "rb").read()
                if mangle:
                    data = mangle(rel, data)
                if data is not None:
                    z.writestr(rel, data)


def sparse(path, size, head=b""):
    with open(path, "wb") as f:
        f.write(head)
        f.seek(size - 1)
        f.write(b"\0")
    os.system(f'fsutil sparse setflag "{path}" >nul 2>&1')


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("out")
    ap.add_argument("--synth")
    ap.add_argument("--huge", action="store_true")
    a = ap.parse_args()
    out = os.path.abspath(a.out)
    shutil.rmtree(out, ignore_errors=True)
    os.makedirs(out)
    r = random.Random(41)
    garbage = lambda n: bytes(r.getrandbits(8) for _ in range(n))
    for ext in ["psarc", "feedpak", "xml", "wav", "ogg", "nam", "json", "sloppak"]:
        open(os.path.join(out, f"zero.{ext}"), "wb").close()
        open(os.path.join(out, f"garbage_1k.{ext}"), "wb").write(garbage(1024))
    open(os.path.join(out, "garbage_1m_p.psarc"), "wb").write(os.urandom(1 << 20))
    open(os.path.join(out, "header_only_p.psarc"), "wb").write(b"PSAR\x00\x01\x00\x04zlib")
    open(os.path.join(out, "toc_huge_p.psarc"), "wb").write(
        b"PSAR\x00\x01\x00\x04zlib" + (0x7FFFFFFF).to_bytes(4, "big") + (30).to_bytes(4, "big")
        + (0x7FFFFFFF).to_bytes(4, "big") + (65536).to_bytes(4, "big") + (4).to_bytes(4, "big") + garbage(200))
    ext = os.path.join(FIX, "extended.feedpak")
    mini = os.path.join(FIX, "minimal.feedpak")
    zip_dir(ext, os.path.join(out, "zipped_extended.feedpak"))
    zip_dir(mini, os.path.join(out, "zipped_minimal.feedpak"))
    whole = open(os.path.join(out, "zipped_extended.feedpak"), "rb").read()
    for frac in (0.1, 0.5, 0.9, 0.99):
        open(os.path.join(out, f"cut{int(frac * 100)}.feedpak"), "wb").write(whole[: int(len(whole) * frac)])
    zip_dir(mini, os.path.join(out, "garbage_manifest.feedpak"),
            lambda rel, d: garbage(len(d)) if rel == "manifest.yaml" else d)
    zip_dir(mini, os.path.join(out, "no_manifest.feedpak"), lambda rel, d: None if rel == "manifest.yaml" else d)
    zip_dir(mini, os.path.join(out, "huge_manifest.feedpak"),
            lambda rel, d: d + b" " * (50 << 20) if rel == "manifest.yaml" else d)
    zip_dir(mini, os.path.join(out, "huge_arrangement.feedpak"),
            lambda rel, d: b"[" + b"[[[[" * (1 << 20) if rel.startswith("arrangements/") else d)
    nm = os.path.join(out, "no_manifest_dir.feedpak")
    shutil.copytree(mini, nm)
    os.remove(os.path.join(nm, "manifest.yaml"))
    uni = os.path.join(out, "Ünïcödé 日本語 🎸 Ωμέγα")
    shutil.copytree(ext, os.path.join(uni, "extended ünï 日本.feedpak"))
    shutil.copy(os.path.join(out, "zipped_minimal.feedpak"), os.path.join(uni, "минимал 🎵.feedpak"))
    deep = "\\\\?\\" + out
    for i in range(16):
        deep = os.path.join(deep, f"deep folder level {i:02d}")
    os.makedirs(deep)
    shutil.copy(os.path.join(out, "zipped_minimal.feedpak"), os.path.join(deep, "deep minimal.feedpak"))
    print("deepest path length", len(deep) - 4)
    if a.synth:
        for sub in ("songs", "damaged"):
            shutil.copytree(os.path.join(a.synth, sub), os.path.join(out, "synth_" + sub))
    if a.huge:
        sparse(os.path.join(out, "huge_2g_p.psarc"), 2 * 1024**3 + 7, b"PSAR\x00\x01\x00\x04zlib")
        sparse(os.path.join(out, "huge_2g.feedpak"), 2 * 1024**3 + 7, b"PK\x03\x04")
    n = sum(len(f) for _, _, f in os.walk(out))
    print(f"{out}: {n} files")


if __name__ == "__main__":
    main()
