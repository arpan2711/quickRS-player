"""Generate images with the owner's local MOSS-Image (ComfyUI at 127.0.0.1:8188, Desktop/new projects/moss).

    python -I tools/gen.py JOBS.json [--only name1,name2]

JOBS.json: [{"name", "prompt", "w", "h", "seed"?, "neg"?}, ...]. Each image lands in tools/ampface/work/gen/<name>.png.
Uses the moss project's bench.json (API format) with the prompt rewriter switched off, so the prompt is used as is.
"""
import json
import random
import shutil
import sys
import time
import urllib.request
from pathlib import Path

MOSS = Path(r"C:\Users\arpan\Desktop\new projects\moss")
OUT_COMFY = MOSS / "ComfyUI_windows_portable" / "ComfyUI" / "output"
OUT = Path(__file__).resolve().parent / "work" / "gen"
API = "http://127.0.0.1:8188"
NEG = "watermark, signature, logo, brand name, text, letters, jpeg artifact, cartoon, flat vector, clip art, low quality"


def post(path, body):
    req = urllib.request.Request(API + path, json.dumps(body).encode(), {"Content-Type": "application/json"})
    return json.load(urllib.request.urlopen(req))


def get(path):
    return json.load(urllib.request.urlopen(API + path))


def job(spec):
    g = json.loads((MOSS / "bench.json").read_text(encoding="utf-8"))
    g["18:17"]["inputs"]["value"] = spec["prompt"]
    g["18:16"]["inputs"]["switch"] = False  # no prompt rewriting
    g["18:5"]["inputs"]["text"] = spec.get("neg", NEG)
    g["18:6"]["inputs"]["width"] = spec["w"]
    g["18:6"]["inputs"]["height"] = spec["h"]
    g["18:7"]["inputs"]["seed"] = spec.get("seed", random.randrange(2**48))
    g["9"]["inputs"]["filename_prefix"] = "qrs_ampface_" + spec["name"]
    return g


def main():
    jobs = json.loads(Path(sys.argv[1]).read_text(encoding="utf-8"))
    if "--only" in sys.argv:
        keep = set(sys.argv[sys.argv.index("--only") + 1].split(","))
        jobs = [j for j in jobs if j["name"] in keep]
    OUT.mkdir(parents=True, exist_ok=True)
    for spec in jobs:
        t0 = time.time()
        pid = post("/prompt", {"prompt": job(spec)})["prompt_id"]
        while True:
            h = get("/history/" + pid)
            if pid in h:
                break
            time.sleep(2)
        st = h[pid].get("status", {})
        imgs = [i for o in h[pid]["outputs"].values() for i in o.get("images", [])]
        if not imgs:
            print(f"{spec['name']}: FAILED {st}", flush=True)
            continue
        src = OUT_COMFY / imgs[0].get("subfolder", "") / imgs[0]["filename"]
        shutil.copy(src, OUT / f"{spec['name']}.png")
        print(f"{spec['name']}: {time.time() - t0:.0f} s", flush=True)


if __name__ == "__main__":
    main()
