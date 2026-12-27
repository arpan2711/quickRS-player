"""Blender render of the grille head body (P55.1, D530): quickRS's generic amp face.

    blender.exe -b -P tools/ampface/blender_body.py -- "{\"h\": 124, \"scale\": 4, \"samples\": 256}"

Renders one strip, CAP + TILE + CAP points wide and `h` tall (124: one row of knobs; 176: knobs and switches), at
`scale` px per point, to work/render/body_<h>.png (transparent). slice.py cuts it into the end caps and the tiling
middle. 1 Blender unit = 100 pt; an orthographic camera looking down -Z; Cycles on the GPU (OptiX, else CUDA).

Materials: the MOSS-Image maps from prep.py (work/tex: tolex, grille cloth, black anodised panel), read as data and
coloured by a tone, with bump from their own luminance; each map repeats a whole number of times across TILE, so the
middle tiles with no seam. Lighting: Poly Haven's `studio_small_02` HDRI (CC0) and a long soft key strip above the
face (the same light all along it, so the middle tiles; the knobs keep their own upper-left light). Only the static
body is rendered: the name badge, print, LED, knobs and the NAM / IR mark stay live in code
(`crates/qrs-app/src/pedalfaces/silver.rs`).
"""

import json
import sys
from pathlib import Path

import bpy

HERE = Path(__file__).resolve().parent
PH = Path(__file__).resolve().parents[4] / "art-tools" / "polyhaven"  # polyhaven.com textures (CC0)
A = json.loads(sys.argv[sys.argv.index("--") + 1]) if "--" in sys.argv else {}
CAP, TILE = 32.0, 128.0  # points: an end cap (corner, bevel, the bands' ends), the tiling middle
WPT, HPT, SC = CAP * 2 + TILE, A.get("h", 124), A.get("scale", 4)

# the look (D530): tones are linear albedo at the map's mean (0.5); the grille a step lighter than the art lead's
# concept (its caveat: the band merged with the tolex at the 64 px list size)
TOLEX = A.get("tolex", (0.013, 0.013, 0.0145))
GRILLE = A.get("grille", (0.100, 0.108, 0.125))
PANEL = A.get("panel", (0.014, 0.0148, 0.0165))
PIPING = A.get("piping", (0.78, 0.72, 0.58))

bpy.ops.wm.read_factory_settings(use_empty=True)
sc = bpy.context.scene
sc.render.engine = "CYCLES"
sc.cycles.samples = A.get("samples", 96)
sc.cycles.use_denoising = True
sc.cycles.seed = 5501
sc.render.resolution_x, sc.render.resolution_y = int(WPT * SC), int(HPT * SC)
sc.render.film_transparent = True
sc.render.image_settings.color_mode = "RGBA"
sc.render.image_settings.color_depth = "8"
sc.view_settings.view_transform = "AgX"
sc.view_settings.look = "AgX - Medium High Contrast"
prefs = bpy.context.preferences.addons["cycles"].preferences
for kind in ("OPTIX", "CUDA"):
    try:
        prefs.compute_device_type = kind
        prefs.get_devices()
        for d in prefs.devices:
            d.use = d.type == kind
        sc.cycles.device = "GPU"
        break
    except TypeError:
        continue

world = bpy.data.worlds.new("w")
sc.world = world
world.use_nodes = True
wn, wl = world.node_tree.nodes, world.node_tree.links
env = wn.new("ShaderNodeTexEnvironment")
env.image = bpy.data.images.load(str(PH / "hdris" / "studio_small_02_2k.hdr"))
wn["Background"].inputs["Strength"].default_value = A.get("hdri_k", 0.7)
wl.new(env.outputs["Color"], wn["Background"].inputs["Color"])

# the key: a long soft strip above the face, centred, so its light is the same all along the strip (the middle tiles)
# and the top bevel catches it; the exposure sets the body's darkness (D530)
bpy.ops.object.light_add(type="AREA", location=(0.0, 6.0, 8.0))
key = bpy.context.object
key.data.shape = "RECTANGLE"
key.data.size, key.data.size_y = 40.0, 3.0
key.data.energy = A.get("key", 9000)
key.rotation_euler = (-0.6435, 0.0, 0.0)
sc.view_settings.exposure = A.get("exposure", -1.8)

bpy.ops.object.camera_add(location=(0, 0, 10))
cam = bpy.context.object
cam.data.type = "ORTHO"
cam.data.ortho_scale = WPT / 100.0
sc.camera = cam


def u(x, y):
    """App points (origin top-left, y down) to Blender units."""
    return ((x - WPT / 2) / 100.0, (HPT / 2 - y) / 100.0)


def per_tile(n):
    """A mapping scale that repeats a map `n` times across TILE points."""
    return n / (TILE / 100.0)


def mat(name, img, tone, rough, metal, bump, reps, dist=0.004):
    m = bpy.data.materials.new(name)
    m.use_nodes = True
    nt = m.node_tree
    bsdf = nt.nodes["Principled BSDF"]
    tc = nt.nodes.new("ShaderNodeTexCoord")
    mp = nt.nodes.new("ShaderNodeMapping")
    k = per_tile(reps)
    mp.inputs["Scale"].default_value = (k, k, k)
    tx = nt.nodes.new("ShaderNodeTexImage")
    tx.image = bpy.data.images.load(str(HERE / "work" / "tex" / img))
    tx.image.colorspace_settings.name = "Non-Color"
    tx.extension = "REPEAT"
    tx.interpolation = "Cubic"
    nt.links.new(tc.outputs["Object"], mp.inputs["Vector"])
    nt.links.new(mp.outputs["Vector"], tx.inputs["Vector"])
    # albedo = tone * map / 0.5 (the map is centred on 0.5)
    mix = nt.nodes.new("ShaderNodeMix")
    mix.data_type = "RGBA"
    mix.blend_type = "MULTIPLY"
    mix.inputs["Factor"].default_value = 1.0
    mix.inputs[7].default_value = (tone[0] * 2, tone[1] * 2, tone[2] * 2, 1.0)
    nt.links.new(tx.outputs["Color"], mix.inputs[6])
    nt.links.new(mix.outputs[2], bsdf.inputs["Base Color"])
    bsdf.inputs["Roughness"].default_value = rough
    bsdf.inputs["Metallic"].default_value = metal
    bp = nt.nodes.new("ShaderNodeBump")
    bp.inputs["Strength"].default_value = bump
    bp.inputs["Distance"].default_value = dist
    nt.links.new(tx.outputs["Color"], bp.inputs["Height"])
    nt.links.new(bp.outputs["Normal"], bsdf.inputs["Normal"])
    return m


def plain(name, rgb, rough, metal=0.0):
    m = bpy.data.materials.new(name)
    m.use_nodes = True
    b = m.node_tree.nodes["Principled BSDF"]
    b.inputs["Base Color"].default_value = (*rgb, 1.0)
    b.inputs["Roughness"].default_value = rough
    b.inputs["Metallic"].default_value = metal
    return m


def box(name, x0, y0, x1, y1, z0, z1, bevel, m):
    (ax, ay), (bx, by) = u(x0, y0), u(x1, y1)
    bpy.ops.mesh.primitive_cube_add()
    o = bpy.context.object
    o.name = name
    o.location = ((ax + bx) / 2, (ay + by) / 2, (z0 + z1) / 2)
    o.scale = (abs(bx - ax) / 2, abs(by - ay) / 2, (z1 - z0) / 2)
    bpy.ops.object.transform_apply(location=False, scale=True)
    if bevel > 0:
        md = o.modifiers.new("bevel", "BEVEL")
        md.width = bevel
        md.segments = 6
        md.limit_method = "NONE"
    bpy.ops.object.shade_smooth()
    o.data.materials.append(m)
    return o


tolex = mat("tolex", "tolex.png", TOLEX, 0.6, 0.0, 1.0, 1, 0.012)
cloth = mat("cloth", "grille.png", GRILLE, 0.92, 0.0, 0.6, 2)
panel = mat("panel", "panel.png", PANEL, 0.45, 0.25, 0.03, 1)
cream = plain("piping", PIPING, 0.35)

box("body", 0, 0, WPT, HPT, -0.30, 0.0, 0.07, tolex)
box("grille", 7, 6, WPT - 7, 35, -0.02, 0.004, 0.012, cloth)
box("piping", 6, 49.0, WPT - 6, 50.4, -0.02, 0.008, 0.005, cream)
box("panel", 7, 52, WPT - 7, HPT - 6, -0.02, 0.003, 0.01, panel)

out = HERE / "work" / "render" / A.get("out", f"body_{HPT}.png")
out.parent.mkdir(parents=True, exist_ok=True)
sc.render.filepath = str(out)
bpy.ops.render.render(write_still=True)
print("wrote", out)
