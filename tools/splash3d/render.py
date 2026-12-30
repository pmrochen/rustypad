"""Renders the 3-D scene of the installer's splash and of the README's banner: the notepad taken apart into
sheets of glass, one behind the other, the `</>` glowing on the first, lines of code on the second, dark metal at
the back. The whole scene is made here, in Blender, from numbers.

    cd tools/splash3d
    python3.13 -m venv .venv && .venv/bin/pip install -r requirements.txt
    .venv/bin/python render.py             # both pictures, about a minute on four cores
    .venv/bin/python render.py splash      # or one of them (splash, banner)
    .venv/bin/python render.py --draft     # quick and noisy, to look at a change

then `cargo run -p make-icon`, which puts them on the background of Rust code. Blender comes as the Python package
`bpy` and renders on the processor (Cycles), so neither a Blender installation nor a graphics card is needed. The
pictures are committed, so make-icon itself needs none of this.

Each scene is two pictures in tools/make-icon/splash, at twice the size they are shown at:

* `<name>-light.png`: the light that comes from the scene, with its glow, on black;
* `<name>-behind.png`: how much of the background shows at each pixel (white is `BEHIND_MAX` times): less
  than all of it behind the sheets, more around them, where the glow lights the code.

make-icon multiplies the background by the second and adds the first, in linear light (its `put_scene`).
"""

import math
import random
import sys
import tempfile
from pathlib import Path

import bpy
import bmesh
import numpy as np
from mathutils import Matrix, Vector
from shapely import union_all
from shapely.geometry import LineString, Polygon, box

OUT = Path(__file__).resolve().parent.parent / "make-icon" / "splash"

# The pictures, in pixels: their width (both are 300 tall), and where the scene's middle is and how tall the logo's
# square is there. The same numbers as make-icon's SPLASH and BANNER.
HEIGHT = 300
PICTURES = {
    "splash": dict(w=520, x=150, y=146, size=172),
    "banner": dict(w=1280, x=413, y=146, size=172 * 1.25),
}
SPAN = 12.2  # the scene's units in the logo's square
FOV = 22  # the camera's angle over the picture's height, degrees
BEHIND_MAX = 2.0  # what white is in `-behind.png` (the same in make-icon)

# the splash's palette
EMBER, HOT, CREAM, PEACH, GRAPHITE = "#ff5a14", "#ff5210", "#ffcf9c", "#ffd2a6", "#6a6a71"


def linear(colour):
    c = [int(colour[i : i + 2], 16) / 255 for i in (1, 3, 5)]
    return (*(v / 12.92 if v <= 0.04045 else ((v + 0.055) / 1.055) ** 2.4 for v in c), 1.0)


# ---- the scene's parts ----


def material(name, colour="#000000", rough=0.5, metal=0.0, coat=0.0, alpha=1.0, light=None, strength=0.0):
    m = bpy.data.materials.new(name)
    m.use_nodes = True
    p = m.node_tree.nodes["Principled BSDF"].inputs
    p["Base Color"].default_value = linear(colour)
    p["Roughness"].default_value = rough
    p["Metallic"].default_value = metal
    p["Coat Weight"].default_value = coat
    p["Coat Roughness"].default_value = 0.12
    p["Alpha"].default_value = alpha
    if light:
        p["Emission Color"].default_value = linear(light)
        p["Emission Strength"].default_value = strength
    return m


def heated(name, strength, low, high):
    """Light that goes from ember at the height `low` to cream at `high`."""
    m = material(name, light=HOT, strength=strength)
    nodes, link = m.node_tree.nodes, m.node_tree.links.new
    place, split, height, ramp = (nodes.new(f"ShaderNode{n}") for n in ("TexCoord", "SeparateXYZ", "MapRange", "ValToRGB"))
    height.inputs["From Min"].default_value, height.inputs["From Max"].default_value = low, high
    ramp.color_ramp.elements[0].color, ramp.color_ramp.elements[1].color = linear(HOT), linear(CREAM)
    link(place.outputs["Object"], split.inputs[0])
    link(split.outputs["Y"], height.inputs["Value"])
    link(height.outputs[0], ramp.inputs[0])
    link(ramp.outputs[0], nodes["Principled BSDF"].inputs["Emission Color"])
    return m


def add(name, data):
    o = bpy.data.objects.new(name, data)
    bpy.context.collection.objects.link(o)
    return o


def solid(name, shape, z, depth, bevel, mat):
    """A flat shape as a solid from `z` to `z + depth`, its edges rounded."""
    curve = bpy.data.curves.new(name, "CURVE")
    curve.dimensions, curve.fill_mode = "2D", "BOTH"
    curve.extrude, curve.bevel_depth, curve.bevel_resolution = depth / 2 - bevel, bevel, 5
    ring = list(shape.buffer(-bevel).exterior.coords)[:-1]
    line = curve.splines.new("POLY")
    line.points.add(len(ring) - 1)
    line.use_cyclic_u = True
    for point, (x, y) in zip(line.points, ring):
        point.co = (x, y, 0, 1)
    made = add(name, curve)
    mesh = bpy.data.meshes.new_from_object(made.evaluated_get(bpy.context.evaluated_depsgraph_get()))
    bpy.data.objects.remove(made)
    # smooth over the rounded edges, sharp where the faces meet at an angle
    bm = bmesh.new()
    bm.from_mesh(mesh)
    bmesh.ops.remove_doubles(bm, verts=bm.verts, dist=1e-4)
    bm.to_mesh(mesh)
    bm.free()
    mesh.shade_smooth()
    mesh.set_sharp_from_angle(angle=math.radians(35))
    mesh.materials.clear()
    mesh.materials.append(mat)
    o = add(name, mesh)
    o.location.z = z + depth / 2
    return o


def edge(shape, z, mat, radius=0.035):
    """A thread of light along a sheet's edge."""
    curve = bpy.data.curves.new("edge", "CURVE")
    curve.dimensions, curve.bevel_depth, curve.bevel_resolution = "3D", radius, 6
    ring = list(shape.exterior.coords)[:-1]
    line = curve.splines.new("POLY")
    line.points.add(len(ring) - 1)
    line.use_cyclic_u = True
    for point, (x, y) in zip(line.points, ring):
        point.co = (x, y, z, 1)
    curve.materials.append(mat)
    return add("edge", curve)


def lamp(place, size, power, colour):
    """A soft box, not seen itself, turned to the scene's middle."""
    light = bpy.data.lights.new("lamp", "AREA")
    light.shape, light.energy, light.color = "RECTANGLE", power, linear(colour)[:3]
    light.size, light.size_y = size
    o = add("lamp", light)
    o.location = place
    o.rotation_euler = (-Vector(place)).to_track_quat("-Z", "Y").to_euler()
    o.visible_camera = False


def sheet(w=7.6, h=9.4, radius=1.0, cut=2.0):
    """A notepad's sheet: a rectangle with round corners, the one at the top right cut off."""
    page = box(-w / 2, -h / 2, w / 2, h / 2).buffer(-radius).buffer(radius, quad_segs=24)
    corner = Polygon([(w / 2 - cut, h / 2), (w / 2 + 1, h / 2 + 1), (w / 2, h / 2 - cut)])
    beyond = Polygon([(w / 2 - cut, h / 2), (w / 2 - cut, h / 2 + 1), (w / 2 + 1, h / 2 + 1), (w / 2 + 1, h / 2 - cut), (w / 2, h / 2 - cut)])
    return page.difference(union_all([corner, beyond]))


def stroke(points, width):
    return LineString(points).buffer(width / 2, quad_segs=16, join_style="round")


def scene():
    page = sheet()
    parts = [
        solid("back", page, -3.3, 0.35, 0.1, material("graphite", "#141417", rough=0.35, metal=0.5, coat=0.7)),
        solid("middle", page, -0.9, 0.12, 0.04, material("smoked glass", "#1c1a1c", rough=0.1, coat=1.0, alpha=0.72)),
        edge(page, -0.84, material("faint edge", light=EMBER, strength=1.5)),
        solid("front", page, 1.6, 0.12, 0.04, material("clear glass", "#141216", rough=0.1, coat=1.0, alpha=0.55)),
        edge(page, 1.66, material("bright edge", light=EMBER, strength=3.5)),
    ]
    # the code on the middle sheet: rows of words in the colours of the code behind the scene
    words = [("#ff6a1a", 3.2), (PEACH, 1.0), (GRAPHITE, 0.25), ("#ff6a1a", 1.6)]
    words = [material(f"word {i}", "#101010", light=c, strength=s) for i, (c, s) in enumerate(words)]
    pick = random.Random(8)
    for row, indent in enumerate([0, 1, 1, 2, 2, 1, 0, 0, 1, 1]):
        y, x = 3.6 - 0.8 * row, -3.1 + indent / 2
        right = 1.2 if row < 3 else 3.1  # (the first rows end before the cut corner)
        while x < right - 0.4:
            end = min(x + pick.choice([0.45, 0.7, 1.0, 1.4]), right)
            parts.append(solid("word", stroke([(x, y), (end, y)], 0.24), -0.76, 0.08, 0.02, pick.choice(words)))
            x = end + 0.42
            if pick.random() < 0.22:
                break
    # the `</>`, a little in front of the first sheet
    glow = heated("glow", 4.5, -1.6, 1.6)
    for points in [[(-1.5, 1.14), (-2.94, -0.3), (-1.5, -1.74)], [(0.56, 1.56), (-0.56, -2.16)], [(1.5, 1.14), (2.94, -0.3), (1.5, -1.74)]]:
        parts.append(solid("code", stroke(points, 0.62), 1.95, 0.45, 0.12, glow))
    # all of it turned, so that the sheets are seen one behind the other
    turned = add("turned", None)
    for part in parts:
        part.parent = turned
    turned.rotation_euler = (Matrix.Rotation(math.radians(16), 4, "X") @ Matrix.Rotation(math.radians(-36), 4, "Y")).to_euler()
    turned.location = (0.45, 0.1, 0)
    lamp((-7, 9, 13), (7, 7), 900, "#fff2e6")
    lamp((10, 3, 5), (2, 10), 420, "#ffb27a")
    lamp((-9, -4, 4), (2, 9), 160, "#ffe3cc")


# ---- from the scene to the two pictures ----


def render(at, samples):
    """The scene seen for this picture: linear light and alpha, a row of pixels at a time from the top."""
    s = bpy.context.scene
    s.render.engine = "CYCLES"
    s.cycles.device, s.cycles.samples, s.cycles.seed = "CPU", samples, 0
    s.cycles.use_adaptive_sampling, s.cycles.adaptive_threshold = True, 0.02
    s.cycles.use_denoising, s.cycles.denoiser = True, "OPENIMAGEDENOISE"
    s.cycles.max_bounces, s.cycles.sample_clamp_indirect = 10, 12
    s.render.film_transparent = True
    s.render.resolution_x, s.render.resolution_y = at["w"] * 2, HEIGHT * 2
    s.render.image_settings.file_format, s.render.image_settings.color_depth = "OPEN_EXR", "32"
    s.render.image_settings.color_mode = "RGBA"
    s.view_settings.view_transform = "Raw"
    # the camera looks straight at the scene's middle; the picture is a window of its view, shifted
    # so that the middle is where the logo goes
    camera = bpy.data.cameras.new("camera")
    camera.sensor_fit, camera.angle, camera.clip_end = "VERTICAL", math.radians(FOV), 500
    camera.shift_x, camera.shift_y = (at["w"] / 2 - at["x"]) / HEIGHT, (at["y"] - HEIGHT / 2) / HEIGHT
    o = add("camera", camera)
    o.location.z = SPAN / at["size"] * HEIGHT / 2 / math.tan(math.radians(FOV / 2))
    s.camera = o
    with tempfile.TemporaryDirectory() as folder:
        s.render.filepath = str(Path(folder) / "scene.exr")
        bpy.ops.render.render(write_still=True)
        image = bpy.data.images.load(s.render.filepath)
        image.colorspace_settings.name = "Non-Color"
        pixels = np.empty(image.size[0] * image.size[1] * 4, np.float32)
        image.pixels.foreach_get(pixels)
        return pixels.reshape(image.size[1], image.size[0], 4)[::-1].astype(np.float64)


def blurred(picture, sigma):
    """A Gaussian blur of a picture's channels, dark beyond its edges."""
    pad = int(3 * sigma)
    h, w = picture.shape[0] + pad, picture.shape[1] + pad
    fy, fx = np.fft.fftfreq(h)[:, None], np.fft.rfftfreq(w)[None, :]
    keep = np.exp(-2 * (math.pi * sigma) ** 2 * (fy**2 + fx**2))
    out = [np.fft.irfft2(np.fft.rfft2(c, (h, w)) * keep, (h, w)) for c in np.moveaxis(picture, -1, 0)]
    return np.maximum(np.stack(out, -1)[: picture.shape[0], : picture.shape[1]], 0)


def develop(seen):
    """The two pictures, in linear light: what the scene adds, and how much of the background is left."""
    light, alpha = np.maximum(seen[..., :3], 0), np.clip(seen[..., 3:], 0, 1)
    # the glow: what is brighter than white can show, spread narrow and wide
    peak = light.max(-1, keepdims=True)
    hot = np.minimum(light * np.clip((peak - 0.8) / np.maximum(peak, 1e-6), 0, 1), 14)
    glow = sum(share * blurred(hot, sigma) for share, sigma in [(0.30, 5), (0.32, 14), (0.30, 38), (0.34, 85)])
    glow = np.exp(-0.42 * glow * [1.0, 0.82, 0.62])
    # each channel nears white on its own, so the hottest parts go from ember to cream
    added = 1 - np.exp(-light) * glow
    # the code around the scene takes some of its light
    spill = blurred(hot[..., :1], 70)
    left = (1 - alpha) * glow * (1 + 3 * spill * [1.0, 0.55, 0.3])
    return added, left


def save(path, picture):
    """A linear picture as an 8-bit sRGB PNG."""
    v = np.clip(picture, 0, 1)
    v = np.where(v <= 0.0031308, v * 12.92, 1.055 * v ** (1 / 2.4) - 0.055)
    h, w = v.shape[:2]
    image = bpy.data.images.new(path.name, w, h)
    image.colorspace_settings.name = "Non-Color"
    image.pixels.foreach_set(np.dstack([v, np.ones((h, w))])[::-1].astype(np.float32).ravel())
    settings = bpy.context.scene.render.image_settings
    settings.file_format, settings.color_mode, settings.color_depth, settings.compression = "PNG", "RGB", "8", 100
    image.save_render(str(path))
    print("wrote", path, flush=True)


def main():
    asked = sys.argv[1:]
    draft = "--draft" in asked
    names = [a for a in asked if a != "--draft"] or list(PICTURES)
    for name in names:
        if name not in PICTURES:
            sys.exit(f"{name}: not one of {', '.join(PICTURES)}, --draft")
        bpy.ops.wm.read_factory_settings(use_empty=True)
        scene()
        added, left = develop(render(PICTURES[name], 24 if draft else 160))
        OUT.mkdir(parents=True, exist_ok=True)
        save(OUT / f"{name}-light.png", added)
        save(OUT / f"{name}-behind.png", left / BEHIND_MAX)


if __name__ == "__main__":
    main()
