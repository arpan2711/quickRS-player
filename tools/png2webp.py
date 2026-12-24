"""Turn sprite PNGs into lossless WebP, checked pixel for pixel (P54.4, D210).

    python tools/png2webp.py assets/knobs/*.png [--keep]

Each PNG becomes a .webp next to it (lossless, `exact` so colour under alpha 0 stays: the additive layers need it),
is decoded back and compared with the PNG as RGBA (or RGB when the PNG has no alpha); any difference stops the run.
The PNG is deleted unless --keep. The embedded sprites are WebP since P54.4; render new art as PNG and run this.
"""

import sys
from pathlib import Path

from PIL import Image


def convert(png: Path) -> tuple[int, int]:
    src = Image.open(png)
    alpha = src.mode in ("RGBA", "LA", "PA") or "transparency" in src.info
    mode = "RGBA" if alpha else "RGB"
    im = src.convert(mode)
    out = png.with_suffix(".webp")
    im.save(out, "WEBP", lossless=True, quality=100, method=6, exact=True)
    back = Image.open(out).convert(mode)
    if back.size != im.size or back.tobytes() != im.tobytes():
        out.unlink()
        sys.exit(f"{png}: the WebP's pixels differ; left the PNG")
    return png.stat().st_size, out.stat().st_size


def main() -> None:
    keep = "--keep" in sys.argv
    files = [Path(a) for a in sys.argv[1:] if a != "--keep"]
    before = after = 0
    for png in files:
        b, a = convert(png)
        before += b
        after += a
        if not keep:
            png.unlink()
    print(f"{len(files)} files: {before:,} B as PNG -> {after:,} B as WebP, pixels identical")


if __name__ == "__main__":
    main()
