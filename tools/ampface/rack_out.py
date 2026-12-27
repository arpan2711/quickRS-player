"""Ship the studio rack faces' renders (P57.27): work/render/rack_<unit>.png -> assets/ampface/rack_<unit>.webp.

    python -I tools/ampface/rack_out.py [--quality 95]

Lossy WebP (quality 95, method 6, the alpha plane lossless): these are whole faceplates, photographs in all but name,
and lossy keeps them about 6x smaller than lossless (1.83 MB -> about 0.30 MB for the three) for a mean error of about
one level in 255. The sprites with additive layers stay lossless (tools/png2webp.py, D210). Decodes each file back
and prints its size and error, so a bad encode shows.
"""

import io
import sys
from pathlib import Path

import numpy as np
from PIL import Image

HERE = Path(__file__).resolve().parent
OUT = HERE.parent.parent / "assets" / "ampface"


def main() -> None:
    q = int(sys.argv[sys.argv.index("--quality") + 1]) if "--quality" in sys.argv else 95
    total = 0
    for unit in ("comp", "eq", "plate"):
        im = Image.open(HERE / "work" / "render" / f"rack_{unit}.png").convert("RGBA")
        buf = io.BytesIO()
        im.save(buf, "WEBP", quality=q, method=6, alpha_quality=100)
        back = np.asarray(Image.open(io.BytesIO(buf.getvalue())).convert("RGBA"), dtype=np.float64)
        err = np.abs(back - np.asarray(im, dtype=np.float64))
        (OUT / f"rack_{unit}.webp").write_bytes(buf.getvalue())
        total += len(buf.getvalue())
        print(f"{unit}: {im.size[0]}x{im.size[1]}, {len(buf.getvalue()):,} B, mean error {err[..., :3].mean():.2f}")
    print(f"total {total:,} B")


if __name__ == "__main__":
    main()
