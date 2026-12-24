"""Remake assets/fonts/quickRS-Music.otf, Bravura cut to the staff's symbols (P54.4, D211), with more code points.

    git show 0dc4db7:assets/fonts/Bravura.otf > Bravura.otf      (Bravura 1.482, the last commit that had it)
    python tools/music_font.py Bravura.otf E0A0 E0A1 ...         (fontTools)

Keeps every code point the current subset has, adds the ones given (hex), keeps the CFF hints (egui rasterizes
hinted) and drops the layout tables; the names stay "quickRS Music" ("Bravura" is a Reserved Font Name under the
OFL), Steinberg's copyright and the OFL text stay in the font. Then extend `the_music_font_has_every_symbol_drawn`.
"""

import sys
from pathlib import Path

from fontTools import subset
from fontTools.ttLib import TTFont

OUT = Path(__file__).resolve().parent.parent / "assets" / "fonts" / "quickRS-Music.otf"


def main() -> None:
    bravura, extra = sys.argv[1], [int(a, 16) for a in sys.argv[2:]]
    cur = TTFont(OUT)
    unicodes = sorted(set(cur.getBestCmap()) | set(extra))
    opts = subset.Options()
    opts.layout_features = []
    opts.desubroutinize = True
    opts.hinting = True
    opts.name_IDs = ["*"]
    opts.notdef_outline = True
    font = TTFont(bravura)
    sub = subset.Subsetter(opts)
    sub.populate(unicodes=unicodes)
    sub.subset(font)
    # the renamed name table and CFF names of the current subset
    font["name"] = cur["name"]
    src, dst = cur["CFF "].cff, font["CFF "].cff
    top, cur_top = dst[dst.fontNames[0]], src[src.fontNames[0]]
    for key in ("FullName", "FamilyName", "Notice", "Copyright"):
        setattr(top, key, getattr(cur_top, key))
    dst.fontNames = list(src.fontNames)
    if "DSIG" in font:
        del font["DSIG"]
    font.save(OUT)
    print(f"wrote {OUT}: {len(unicodes)} code points, {OUT.stat().st_size:,} B")


if __name__ == "__main__":
    main()
