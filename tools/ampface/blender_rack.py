"""Blender render of the studio rack faces' bodies (P57.27): the Needle Comp, the Console EQ, the Plate 140.

    blender.exe -b -P tools/ampface/blender_rack.py -- "{\"unit\": \"comp\", \"scale\": 2, \"samples\": 256}"

Renders one whole faceplate (19-inch, 1063 mockup units wide; 2U = 193.6 tall, 3U = 291.4) at `scale` px a mockup
unit to work/render/rack_<unit>.png (transparent outside the plate). 1 Blender unit = 100 mockup units; an
orthographic camera looking down -Z; Cycles on the GPU (OptiX, else CUDA).

Only what never moves is rendered: the plate and its finish, the rack ears with their slots and screws, the meter
windows (bezel, a cream card face, the hood over the pivot, glass), the console EQ's band inserts and colour inlays,
the plate reverb's window with its steel plate, driver and pickups, and a shallow machined well under every knob.
Every coordinate is the app's (crates/qrs-app/src/pedalfaces/racks.rs: the knob centres, the meter boxes), so the
live knobs, needles, LEDs, keys and print land on their wells. The print stays live (light inks on the dark plates).

Materials: the MOSS-Image maps from prep.py (work/tex: anod, crinkle, hammer, steel, card), read as data and
coloured by a tone, with bump from their own luminance (as blender_body.py). Light: the `studio_small_02` HDRI and
the same long soft key strip above the face as the grille head, so the two families sit in one light.
"""

import json
import math
import sys
from pathlib import Path

import bmesh
import bpy

HERE = Path(__file__).resolve().parent
PH = Path(__file__).resolve().parents[4] / "art-tools" / "polyhaven"  # polyhaven.com textures (CC0)
A = json.loads(sys.argv[sys.argv.index("--") + 1]) if "--" in sys.argv else {}
UNIT = A.get("unit", "comp")
RW, U1 = 1063.0, 97.8
UNITS = {"comp": 3, "eq": 3, "plate": 3}[UNIT]
WPT, HPT, SC = RW, UNITS * U1 - 2.0, A.get("scale", 2)

bpy.ops.wm.read_factory_settings(use_empty=True)
sc = bpy.context.scene
sc.render.engine = "CYCLES"
sc.cycles.samples = A.get("samples", 96)
sc.cycles.use_denoising = True
sc.cycles.seed = 5577
sc.render.resolution_x, sc.render.resolution_y = int(WPT * SC), int(round(HPT * SC))
sc.render.film_transparent = True
sc.render.image_settings.color_mode = "RGBA"
sc.render.image_settings.color_depth = "8"
sc.view_settings.view_transform = "AgX"
sc.view_settings.look = "AgX - Medium High Contrast"
sc.view_settings.exposure = A.get("exposure", -1.2)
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

bpy.ops.object.light_add(type="AREA", location=(0.0, 6.0, 8.0))
key = bpy.context.object
key.data.shape = "RECTANGLE"
key.data.size, key.data.size_y = 40.0, 3.0
key.data.energy = A.get("key", 9000)
key.rotation_euler = (-0.6435, 0.0, 0.0)

bpy.ops.object.camera_add(location=(0, 0, 10))
cam = bpy.context.object
cam.data.type = "ORTHO"
cam.data.ortho_scale = WPT / 100.0
sc.camera = cam


def u(x, y):
    """Mockup units (origin top-left, y down) to Blender units."""
    return ((x - WPT / 2) / 100.0, (HPT / 2 - y) / 100.0)


# -- materials -------------------------------------------------------------------------------------------------------


def mat(name, img, tone, rough, metal, bump, period, dist=0.004, emit=None, coat=0.0):
    """A map-driven material: albedo = tone * map / 0.5; the map repeats every `period` mockup units."""
    m = bpy.data.materials.new(name)
    m.use_nodes = True
    nt = m.node_tree
    bsdf = nt.nodes["Principled BSDF"]
    tc = nt.nodes.new("ShaderNodeTexCoord")
    mp = nt.nodes.new("ShaderNodeMapping")
    k = 100.0 / period
    mp.inputs["Scale"].default_value = (k, k, k)
    tx = nt.nodes.new("ShaderNodeTexImage")
    tx.image = bpy.data.images.load(str(HERE / "work" / "tex" / img))
    tx.image.colorspace_settings.name = "Non-Color"
    tx.extension = "REPEAT"
    tx.interpolation = "Cubic"
    nt.links.new(tc.outputs["Object"], mp.inputs["Vector"])
    nt.links.new(mp.outputs["Vector"], tx.inputs["Vector"])
    mix = nt.nodes.new("ShaderNodeMix")
    mix.data_type = "RGBA"
    mix.blend_type = "MULTIPLY"
    mix.inputs["Factor"].default_value = 1.0
    mix.inputs[7].default_value = (tone[0] * 2, tone[1] * 2, tone[2] * 2, 1.0)
    nt.links.new(tx.outputs["Color"], mix.inputs[6])
    nt.links.new(mix.outputs[2], bsdf.inputs["Base Color"])
    bsdf.inputs["Roughness"].default_value = rough
    bsdf.inputs["Metallic"].default_value = metal
    if bump > 0:
        bp = nt.nodes.new("ShaderNodeBump")
        bp.inputs["Strength"].default_value = bump
        bp.inputs["Distance"].default_value = dist
        nt.links.new(tx.outputs["Color"], bp.inputs["Height"])
        nt.links.new(bp.outputs["Normal"], bsdf.inputs["Normal"])
    if coat:
        bsdf.inputs["Coat Weight"].default_value = coat
        bsdf.inputs["Coat Roughness"].default_value = 0.18
    if emit:
        nt.links.new(mix.outputs[2], bsdf.inputs["Emission Color"])
        bsdf.inputs["Emission Strength"].default_value = emit
    return m


def plain(name, rgb, rough, metal=0.0, emit=0.0, coat=0.0):
    m = bpy.data.materials.new(name)
    m.use_nodes = True
    b = m.node_tree.nodes["Principled BSDF"]
    b.inputs["Base Color"].default_value = (*rgb, 1.0)
    b.inputs["Roughness"].default_value = rough
    b.inputs["Metallic"].default_value = metal
    if emit:
        b.inputs["Emission Color"].default_value = (*rgb, 1.0)
        b.inputs["Emission Strength"].default_value = emit
    if coat:
        b.inputs["Coat Weight"].default_value = coat
    return m


def glass_mat():
    m = bpy.data.materials.new("glass")
    m.use_nodes = True
    b = m.node_tree.nodes["Principled BSDF"]
    b.inputs["Base Color"].default_value = (1, 1, 1, 1)
    b.inputs["Roughness"].default_value = 0.03
    b.inputs["Transmission Weight"].default_value = 1.0
    b.inputs["IOR"].default_value = 1.45
    return m


# -- geometry --------------------------------------------------------------------------------------------------------


def rr_pts(x0, y0, x1, y1, r, n=8):
    """A rounded rectangle's outline (mockup units), clockwise from the top-left corner's start."""
    r = max(0.0, min(r, (x1 - x0) / 2 - 0.01, (y1 - y0) / 2 - 0.01))
    if r <= 0.0:
        return [(x0, y0), (x1, y0), (x1, y1), (x0, y1)]
    out = []
    for cx, cy, a0 in ((x1 - r, y0 + r, -90), (x1 - r, y1 - r, 0), (x0 + r, y1 - r, 90), (x0 + r, y0 + r, 180)):
        for i in range(n + 1):
            a = math.radians(a0 + 90 * i / n)
            out.append((cx + r * math.cos(a), cy + r * math.sin(a)))
    return out


def prism(name, pts, z0, z1, m=None, bevel=0.0, seg=4):
    """A flat shape (mockup-unit outline) extruded from z0 to z1 (Blender units)."""
    me = bpy.data.meshes.new(name)
    bm = bmesh.new()
    vs = [bm.verts.new((*u(x, y), z0)) for x, y in pts]
    f = bm.faces.new(vs)
    bmesh.ops.recalc_face_normals(bm, faces=[f])
    if f.normal.z > 0:
        f.normal_flip()
    ext = bmesh.ops.extrude_face_region(bm, geom=[f])
    top = [v for v in ext["geom"] if isinstance(v, bmesh.types.BMVert)]
    bmesh.ops.translate(bm, verts=top, vec=(0, 0, z1 - z0))
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces[:])
    bm.to_mesh(me)
    bm.free()
    o = bpy.data.objects.new(name, me)
    bpy.context.collection.objects.link(o)
    if bevel > 0:
        md = o.modifiers.new("bevel", "BEVEL")
        md.width = bevel
        md.segments = seg
        md.limit_method = "ANGLE"
        md.angle_limit = math.radians(50)
        md.harden_normals = False
    if m:
        o.data.materials.append(m)
    for p in o.data.polygons:
        p.use_smooth = False
    return o


def rbox(name, x0, y0, x1, y1, r, z0, z1, m=None, bevel=0.0, seg=4):
    return prism(name, rr_pts(x0, y0, x1, y1, r), z0, z1, m, bevel, seg)


def disc(name, cx, cy, rad, z0, z1, m=None, bevel=0.0, n=96):
    pts = [(cx + rad * math.cos(2 * math.pi * i / n), cy + rad * math.sin(2 * math.pi * i / n)) for i in range(n)]
    return prism(name, pts, z0, z1, m, bevel)


def cut(target, cutter):
    """Boolean difference (exact); the cutter is removed."""
    md = target.modifiers.new("cut_" + cutter.name, "BOOLEAN")
    md.operation = "DIFFERENCE"
    md.solver = "EXACT"
    md.object = cutter
    # keep the boolean before the bevel
    while target.modifiers[0].name != md.name:
        bpy.context.view_layer.objects.active = target
        bpy.ops.object.modifier_move_up(modifier=md.name)
    cutter.hide_render = True
    cutter.hide_viewport = True


def screw(cx, cy, r, ang, m):
    """A pan-head screw with a cross recess."""
    head = disc(f"screw{cx:.0f}_{cy:.0f}", cx, cy, r, 0.0, 0.03, m, bevel=0.018)
    for k in (0, 90):
        a = math.radians(ang + k)
        dx, dy = math.cos(a), math.sin(a)
        L, W = r * 0.62, r * 0.13
        pts = [
            (cx - dx * L - dy * W, cy - dy * L + dx * W),
            (cx + dx * L - dy * W, cy + dy * L + dx * W),
            (cx + dx * L + dy * W, cy + dy * L - dx * W),
            (cx - dx * L + dy * W, cy - dy * L - dx * W),
        ]
        cut(head, prism(f"x{k}_{cx:.0f}_{cy:.0f}", pts, 0.012, 0.06))


# -- the looks --------------------------------------------------------------------------------------------------------

T = A.get
ANOD = mat("anod", "anod.png", T("anod", (0.045, 0.047, 0.052)), 0.42, 0.35, 0.02, 380)
ANOD_DK = mat("anod_dk", "anod.png", T("anod_dk", (0.022, 0.023, 0.026)), 0.45, 0.35, 0.02, 380)
CRINKLE = mat("crinkle", "crinkle.png", T("crinkle", (0.040, 0.048, 0.064)), 0.62, 0.1, 0.5, 260, 0.006)
# (P57.30: the plate's hammertone finer and even, under a clear enamel coat; at 200 units a cell it read as camouflage)
HAMMER = mat("hammer", "hammer.png", T("hammer", (0.020, 0.050, 0.034)), 0.36, 0.4, T("hammer_bump", 0.28), T("hammer_period", 64), 0.004, coat=0.5)
STEEL = mat("steel", "steel.png", T("steel", (0.50, 0.51, 0.53)), 0.42, 0.55, 0.01, 200)
CARD = mat("card", "card.png", T("card", (0.88, 0.62, 0.28)), 0.7, 0.0, 0.02, 300, emit=T("card_glow", 1.3))
CHROME = plain("chrome", (0.80, 0.80, 0.82), 0.16, 1.0)
SATIN = plain("satin", (0.55, 0.55, 0.57), 0.32, 1.0)
BLACK = plain("black", (0.012, 0.012, 0.013), 0.55, 0.0)
CAVITY = plain("cavity", (0.006, 0.006, 0.007), 0.8, 0.0)
RAIL = plain("rail", (0.05, 0.05, 0.055), 0.5, 0.8)
GLASS = glass_mat()
BRASS = plain("brass", (0.62, 0.48, 0.24), 0.3, 1.0)

SKIRT = plain("skirt", (0.62, 0.62, 0.64), 0.28, 1.0)
BAKELITE = plain("bakelite", (0.010, 0.010, 0.011), 0.3, 0.0, coat=0.4)
BAKELITE_TOP = plain("bakelite_top", (0.014, 0.014, 0.015), 0.42, 0.0)
KEYCAP = plain("keycap", (0.030, 0.031, 0.034), 0.38, 0.0, coat=0.3)
CHARCOAL = mat("charcoal", "crinkle.png", T("charcoal", (0.020, 0.021, 0.023)), 0.62, 0.1, 0.45, 260, 0.006)

# the Needle Comp's controls (racks.rs needle_comp: knob centres and radii, the meter box, the ratio keys)
KNOBS_COMP = ((150, 190, 46), (300, 128, 22), (300, 236, 22), (930, 190, 46))
MX, MY, MW, MH = 360.0, 44.0, 316.0, 186.0
RATIO_KEYS = ((765, 116), (811, 116), (765, 150), (811, 150))
# the Console EQ's knob rows
EQ_GAIN_Y, EQ_FREQ_Y = 118.0, 226.0

FACE = {"comp": ANOD, "eq": CHARCOAL, "plate": HAMMER}[UNIT]
D = 0.08  # the plate's thickness (BU)

plate = rbox("plate", 0, 0, WPT, HPT, 3.0, -D, 0.0, FACE, bevel=0.012)

# the ears: a slot at each unit with a screw in it, the rack rail behind
for ex in (18.0, WPT - 18.0):
    rbox(f"rail{ex:.0f}", ex - 16, -2, ex + 16, HPT + 2, 0, -D - 0.06, -D - 0.02, RAIL)
    for k in range(UNITS):
        cy = (k + 0.5) * (HPT / UNITS)
        cut(plate, rbox(f"slot{ex:.0f}_{k}", ex - 11, cy - 5.5, ex + 11, cy + 5.5, 5.5, -1, 1))
        screw(ex, cy, 7.5, 35.0 + 20.0 * k, CHROME)
        disc(f"washer{ex:.0f}_{k}", ex, cy, 9.0, -D - 0.02, -D + 0.005, SATIN)


def well(cx, cy, r, depth=0.012):
    """A shallow machined counterbore under a knob: its wall and floor catch the light."""
    cut(plate, disc(f"well{cx:.0f}_{cy:.0f}", cx, cy, r, -depth, 1))


def meter(x, y, w, h, bezel_m, through=()):
    """A moving-coil meter: a window through the plate (and `through`), a bezel, the cream card, the hood over the
    pivot, glass."""
    for o in (plate, *through):
        cut(o, rbox(f"mwin{x:.0f}_{o.name}", x - 1, y - 1, x + w + 1, y + h + 1, 6, -1, 1))
    rbox(f"mbezel{x:.0f}", x - 9, y - 9, x + w + 9, y + h + 9, 10, -0.02, 0.035, bezel_m, bevel=0.02)
    cut(bpy.data.objects[f"mbezel{x:.0f}"], rbox(f"mbcut{x:.0f}", x, y, x + w, y + h, 6, -1, 1))
    rbox(f"mcard{x:.0f}", x - 2, y - 2, x + w + 2, y + h + 2, 0, -D - 0.06, -D - 0.04, CARD)
    rbox(f"mhood{x:.0f}", x - 2, y + h * 0.86, x + w + 2, y + h + 2, 0, -D - 0.04, -D + 0.01, BLACK, bevel=0.006)
    rbox(f"mglass{x:.0f}", x, y, x + w, y + h, 6, 0.0, 0.006, GLASS)


def pinstripe(x0, x1, y, m=BRASS, t=1.4):
    cut(plate, rbox(f"groove{x0:.0f}_{y:.0f}", x0, y - t, x1, y + t, t, -0.008, 1))
    rbox(f"inlay{x0:.0f}_{y:.0f}", x0 + 0.5, y - t + 0.5, x1 - 0.5, y + t - 0.5, t * 0.6, -0.012, -0.002, m)


def knob(cx, cy, r, flutes=20):
    """A studio knob baked into the plate (P57.30): a satin aluminium skirt and a fluted black cap with a soft
    domed edge. Only the pointer is drawn live."""
    disc(f"kshadow{cx:.0f}_{cy:.0f}", cx, cy, r * 1.02, 0.0, 0.004, CAVITY)
    disc(f"kskirt{cx:.0f}_{cy:.0f}", cx, cy, r, 0.0, 0.028, SKIRT, bevel=0.006)
    n = flutes * 8
    pts = []
    for i in range(n):
        a = 2 * math.pi * i / n
        k = 0.5 + 0.5 * math.cos(a * flutes)
        rr = r * (0.80 - 0.035 * k**3)
        pts.append((cx + rr * math.cos(a), cy + rr * math.sin(a)))
    prism(f"kcap{cx:.0f}_{cy:.0f}", pts, 0.028, 0.028 + r * 0.0022, BAKELITE, bevel=r * 0.0006, seg=5)
    disc(f"ktop{cx:.0f}_{cy:.0f}", cx, cy, r * 0.62, 0.028 + r * 0.0022, 0.029 + r * 0.0022, BAKELITE_TOP, bevel=0.0)


if UNIT == "comp":
    # the meter bridge: a darker inset pocket behind the meter, the hero of the face
    cut(plate, rbox("bridge_cut", 330, 18, 706, HPT - 18, 10, -0.014, 1))
    bridge = rbox("bridge", 331, 19, 705, HPT - 19, 9, -D, -0.014, ANOD_DK, bevel=0.004)
    meter(MX, MY, MW, MH, ANOD_DK, (bridge,))
    pinstripe(58, 246, 86)
    for cx, cy, r in KNOBS_COMP:
        well(cx, cy, r + 4.0)
        knob(cx, cy, r)
    # the ratio keys: a recessed tray with four square keys (their print and the lit one are live)
    cut(plate, rbox("ratiowell", 738, 98, 838, 168, 7, -0.016, 1))
    for i, (kx, ky) in enumerate(RATIO_KEYS):
        rbox(f"rkey{i}", kx - 20, ky - 14, kx + 20, ky + 14, 4, -0.016, 0.03, KEYCAP, bevel=0.008)
    well(752, 232, 13)
    well(814, 238, 11)
elif UNIT == "eq":
    bands = [(0x3B2F28,), (0x2F66B3,), (0x3C9A4E,), (0xC8323A,)]
    for i, (cap,) in enumerate(bands):
        bx = 252.0 + i * 192.0
        x0, x1 = bx - 3, bx + 181
        cut(plate, rbox(f"cell{i}", x0, 12, x1, HPT - 12, 6, -0.03, 1))
        rbox(f"insert{i}", x0 + 1.2, 13.2, x1 - 1.2, HPT - 13.2, 5, -0.05, -0.012, ANOD, bevel=0.004)
        rgb = tuple(((cap >> s) & 0xFF) / 255.0 for s in (16, 8, 0))
        lin = tuple(c**2.2 for c in rgb)
        enamel = plain(f"enamel{i}", lin, 0.22, 0.0, coat=0.6)
        rbox(f"inlay{i}", bx + 6, 50, bx + 172, 56, 3, -0.02, -0.008, enamel, bevel=0.002)
        for cy, r in ((EQ_GAIN_Y, 34), (EQ_FREQ_Y, 24)):
            cut(bpy.data.objects[f"insert{i}"], disc(f"well{i}_{cy:.0f}", bx + 89, cy, r + 4.0, -0.022, 1))
        # an engraved line between the two knobs, like a channel strip's section rule
        cut(bpy.data.objects[f"insert{i}"], rbox(f"rule{i}", bx + 20, 177, bx + 158, 178.6, 0.6, -0.016, 1))
    # the IN key's square well and the LED's
    cut(plate, rbox("keywell", 53, 133, 117, 177, 6, -0.016, 1))
    well(140, 155, 9)
    pinstripe(56, 226, 90)
elif UNIT == "plate":
    meter(334.0, 40.0, 300.0, 176.0, ANOD_DK)
    # the window on the plate: a cavity, the steel sheet on its springs, the driver and the two pickups, glass
    cut(plate, rbox("pwin", 88, 108, 288, 228, 4, -1, 1))
    rbox("pbezel", 80, 100, 296, 236, 8, -0.02, 0.03, ANOD_DK, bevel=0.015)
    cut(bpy.data.objects["pbezel"], rbox("pbcut", 88, 108, 288, 228, 4, -1, 1))
    rbox("pcav", 84, 104, 292, 232, 0, -D - 0.20, -D - 0.18, CAVITY)
    rbox("psheet", 104, 120, 272, 216, 1, -D - 0.05, -D - 0.045, STEEL)
    for x, y, cxp, cyp in ((104, 120, 92, 112), (272, 120, 284, 112), (104, 216, 92, 224), (272, 216, 284, 224)):
        n = 7
        for j in range(n):
            t = (j + 0.5) / n
            disc(f"spring{x}_{y}_{j}", x + (cxp - x) * t, y + (cyp - y) * t, 1.6, -D - 0.08, -D - 0.04, SATIN)
    disc("driver_rim", 150, 168, 9.5, -D - 0.045, -D - 0.025, CHROME, bevel=0.004)
    disc("driver", 150, 168, 7.0, -D - 0.025, -D - 0.015, plain("red", (0.42, 0.03, 0.025), 0.25, coat=0.8), 0.003)
    for cx, cy in ((222, 140), (240, 196)):
        disc(f"pu_rim{cx}", cx, cy, 7.0, -D - 0.045, -D - 0.028, CHROME, bevel=0.003)
        disc(f"pu{cx}", cx, cy, 5.0, -D - 0.028, -D - 0.020, BLACK, 0.002)
    rbox("pglass", 88, 108, 288, 228, 4, 0.0, 0.006, GLASS)
    pinstripe(84, 300, 94)
    well(726, 136, 52 + 4)
    for x in (846, 916, 986):
        well(x, 136, 23 + 3.5)
    cut(plate, rbox("onwell", 894, 204, 938, 250, 6, -0.016, 1))

out = HERE / "work" / "render" / A.get("out", f"rack_{UNIT}.png")
out.parent.mkdir(parents=True, exist_ok=True)
sc.render.filepath = str(out)
bpy.ops.render.render(write_still=True)
print("wrote", out)
