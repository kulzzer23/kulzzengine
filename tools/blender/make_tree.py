"""Procedural tree generator.

Deterministic (seeded) L-system style branching, unwrapped bark grain,
alpha-tested leaf cards, single-object join, GLB export + studio preview.

Run:
    blender --background --python tools/blender/make_tree.py
"""
import math
import random
import os

import bpy
import numpy as np
from mathutils import Vector

# --------------------------------------------------------------------------
# Settings
# --------------------------------------------------------------------------
OUT_DIR = r"D:\kulzzengine\tools"

SEED = 20240101
TREE_H = 6.0          # total height
TRUNK_W = 0.20        # trunk half-width at collar
SPECIES = "birch"     # "birch" | "oak" | "pine"
N_BRANCHES = 11       # primary limbs
BRANCH_TIP_R = 0.42   # radius of foliage tip
LEAF_R = 0.42
LEAF_THICK = 0.012

# Palette -------------------------------------------------------------
BARK = (0.19, 0.115, 0.055)
BARK_LIGHT = (0.42, 0.28, 0.13)
LEAF_COLORS = [
    (0.055, 0.13, 0.035),
    (0.11, 0.23, 0.055),
    (0.21, 0.32, 0.07),
    (0.33, 0.42, 0.12),
]


def material(name, color):
    mat = bpy.data.materials.new(name)
    mat.diffuse_color = (*color, 1)
    mat.node_tree.nodes["Principled BSDF"].inputs["Base Color"].default_value = (*color, 1)
    return mat


def textured(mat, kind, seed):
    """Paint a tileable bark surface (or a folded leaf card) into an image."""
    rng = np.random.default_rng(seed)
    size = 512
    y, x = (np.indices((size, size)) + 0.5) / size
    tau = math.tau

    if kind.startswith("leaf"):
        # Paint pairs of distinct blades along a curved twig in UV space.
        stem = 0.5 + 0.032 * np.sin(x * 5)
        coverage = np.abs(y - stem) < 0.008 * (1.3 - x)
        tone = np.full_like(x, 0.41)
        for pair in range(6):
            for sign in (-1, 1):
                root = pair * 0.137 + 0.025
                dy = sign * (y - (0.5 + 0.032 * math.sin(root * 5)))
                dx = x - root
                length = 0.32 + 0.08 * math.sin(pair * 2.7 + sign)
                u = (dy + dx * 0.42) / length
                v = (dx - dy * 0.42) / length
                profile = np.sin(math.pi * np.clip(u, 0, 1)) ** 0.81
                if kind.endswith("old_oak"):
                    profile *= 0.78 + 0.21 * math.cos(8 * math.pi * u)
                elif kind.endswith("copper_maple"):
                    profile *= 0.86 - 0.37 * abs(np.sin(5 * math.pi * u))
                mask = (u > 0) & (u < 1) & (np.abs(v) < profile * 0.28)
                veins = np.exp(-100 * np.sin(tau * (u * 5 - abs(v) * 4)) ** 2)
                light = 0.81 + 0.16 * np.sin(u * math.pi) + 0.27 * v + 0.14 * veins
                tone = np.where(mask, light + 0.18 * np.exp(-1800 * v * v), tone)
                coverage |= mask
    else:
        warp = 0.13 * np.sin(tau * (x * 4 + y)) + 0.05 * np.sin(tau * (x * 11 - y * 2))
        wave = (x + warp) * 13 + 0.36 * np.sin(tau * y) + 0.17 * np.sin(tau * (y * 3 + x * 2))
        groove = np.cos(tau * wave)
        tone = (0.78 + 0.22 * groove - 0.35 * np.maximum(groove, 0) ** 8
                + 0.13 * np.sin(tau * (x * 51 + warp * 19 + y)))
        tone += rng.normal(0, 0.034, (size, size))
        fibre = np.sin(tau * (x * 86 + 0.15 * np.sin(tau * y * 3) + 0.21 * wave))
        tone += 0.07 * fibre
    rgb = np.clip(tone[:, :, None] * np.asarray(mat.diffuse_color[:3]), 0, 1)
    rgba = np.ones((size, size, 4), dtype=np.float32)
    rgba[:, :, :3] = np.where(
        rgb <= 0.0031308, rgb * 12.92, 1.055 * rgb ** (1 / 2.4) - 0.055)
    is_leaf = kind.startswith("leaf")
    if is_leaf:
        rgba[:, :, 3] = coverage
    img = bpy.data.images.new(mat.name, width=size, height=size, alpha=is_leaf)
    img.pixels.foreach_set(rgba.ravel())
    img.pack()
    node = mat.node_tree.nodes.new("ShaderNodeTexImage")
    node.image = img
    shader = mat.node_tree.nodes["Principled BSDF"]
    mat.node_tree.links.new(node.outputs["Color"], shader.inputs["Base Color"])
    if is_leaf:
        mat.node_tree.links.new(node.outputs["Alpha"], shader.inputs["Alpha"])
        mat.alpha_threshold = 0.5
    shader.inputs["Roughness"].default_value = 0.85
    return mat


def tube(a, b, base, tip, material):
    a, b = Vector(a), Vector(b)
    bpy.ops.mesh.primitive_cone_add(
        vertices=6, radius1=base, radius2=tip,
        depth=(b - a).length, location=(a + b) / 2,
    )
    obj = bpy.context.object
    obj.rotation_euler = (b - a).to_track_quat("Z", "Y").to_euler()
    for face in obj.data.polygons:
        face.use_smooth = len(face.vertices) == 4
    obj.data.materials.append(material)


def flared_trunk(fork, width, bark, rng):
    """Continuous fluted root collar with unwrapped grain up the stem."""
    sides = 48
    rings = [(0, .33), (.035, .28), (.12, .19), (.32, .14), (.65, .115), (1, .085)]
    verts, faces, coords = [], [], []
    phase = rng.uniform(0, math.tau)
    for t, radius in rings:
        for i in range(sides):
            a = math.tau * i / sides
            flute = max(0, math.cos(5 * a + phase + 0.45 * math.sin(3 * a))) ** 3
            r = width * (radius + (.26 * flute - .04) * (1 - t) ** 9)
            verts.append((fork.x * t + r * math.cos(a), fork.y * t + r * math.sin(a), fork.z * t))
    for j in range(len(rings) - 1):
        for i in range(sides):
            n = (i + 1) % sides
            faces.append((j * sides + i, j * sides + n, (j + 1) * sides + n, (j + 1) * sides + i))
            u, v = i / sides, (i + 1) / sides
            coords.extend(((u, rings[j][0]), (v, rings[j][0]),
                           (v, rings[j + 1][0]), (u, rings[j + 1][0])))
    mesh = bpy.data.meshes.new("Root collar")
    mesh.from_pydata(verts, [], faces)
    layer = mesh.uv_layers.new()
    for loop, uv in zip(layer.data, coords):
        loop.uv = uv
    for face in mesh.polygons:
        face.use_smooth = True
    mesh.materials.append(bark)
    obj = bpy.data.objects.new("Trunk", mesh)
    bpy.context.collection.objects.link(obj)


def leaf_spray(start, direction, length, rng, leaves, name):
    """Folded leaf cards; the packed opacity map supplies the fine blade outline."""
    along = direction.normalized()
    side = along.cross(Vector((0, 0, 1))).normalized()
    verts, faces, colors, uv = [], [], [], []
    twist = rng.uniform(-0.7, 0.7)
    for step in range(3):
        t = step / 2
        center = start + along * (length * t) + Vector((0, 0, -0.18 * length * t * t))
        for sign in (-1, 1):
            verts.append(center + side * (sign * length * 0.40) + Vector((0, 0, sign * t * twist * length * 0.3)))
            uv.append((t, (sign + 1) / 2))
    tint = rng.randrange(len(leaves))
    faces.extend([(0, 1, 3, 2), (2, 3, 5, 4)])
    colors.extend([tint, tint])
    mesh = bpy.data.meshes.new("Leaf blades")
    mesh.from_pydata(verts, [], faces)
    layer = mesh.uv_layers.new()
    for loop in mesh.loops:
        layer.data[loop.index].uv = uv[loop.vertex_index]
    for mat in leaves:
        mesh.materials.append(mat)
    for face, color in zip(mesh.polygons, colors):
        face.material_index = color
def build(name, seed, palette, bark_color, width, height):
    bpy.ops.wm.read_factory_settings(use_empty=True)
    rng = random.Random(seed)
    bark = textured(material("Bark", bark_color), name, seed)
    blades = [textured(material(f"Blade {i}", color), "leaf_" + name, seed + i)
              for i, color in enumerate(palette)]
    fork = Vector((0.18, -0.07, height * 0.32))
    flared_trunk(fork, width, bark, rng)
    for i in range(N_BRANCHES):
        t = i / (N_BRANCHES - 1)
        angle = i * 2.4 + rng.uniform(-0.24, 0.24)
        radial = Vector((math.cos(angle), math.sin(angle), 0))
        end = radial * width * (1 - t ** 1.5) * rng.uniform(0.82, 1.14)
        end.z = height * (0.52 + 0.42 * t)
        elbow = fork.lerp(end, 0.57) - Vector((0, 0, 0.26))
        tube(fork, elbow, width * 0.055, width * 0.035, bark)
        tube(elbow, end, width * 0.037, 0.025, bark)
        for j in range(3):
            offset = Vector((rng.uniform(-0.34, 0.34), rng.uniform(-0.34, 0.34),
                            rng.uniform(-0.18, 0.18)))
            radius = width * rng.uniform(0.36, 0.55)
            center = end + offset * width
            tube(elbow, center, width * 0.034, 0.012, bark)
            for k in range(9):
                az = k * 2.4 + rng.uniform(-0.3, 0.3)
                z = (k + 0.5) / 4.5 - 1
                ring = math.sqrt(1 - z * z)
                direction = Vector((math.cos(az) * ring, math.sin(az) * ring, z))
                tip = center + Vector((direction.x * radius, direction.y * radius * 0.86,
                                       direction.z * height * 0.13))
                shoot = width * rng.uniform(0.36, 0.52)
                axis = (tip - center).normalized()
                side = axis.cross(Vector((0, 0, 1))).normalized()
                limb = (tip - center).length
                for sign in (-1, 1):
                    twig = (axis + sign * side * rng.uniform(0.36, 0.86)
                            + Vector((0, 0, rng.uniform(-0.28, 0.22)))).normalized()
                    leaf_spray(center + axis * (limb * 0.34), twig,
                              limb * 0.42 + shoot * 0.62,
                              rng, blades, name)
    bpy.ops.object.select_all(action="SELECT")
    bpy.ops.object.join()
    tree = bpy.context.object
    tree.name = name
    bpy.ops.object.origin_set(type="ORIGIN_CURSOR")
    bpy.ops.object.transform_apply(location=True, rotation=True, scale=True)
    bpy.ops.export_scene.gltf(
        filepath=os.path.join(OUT_DIR, f"{name}.glb"), use_selection=True,
        export_yup=True, export_materials="EXPORT",
    )
    # Studio portrait ------------------------------------------------------
    scene = bpy.context.scene
    scene.render.engine = "CYCLES"
    scene.render.film_transparent = True
    scene.cycles.samples = 16
    scene.cycles.use_denoising = True
    scene.world = bpy.data.worlds.new("Soft sky")
    scene.world.color = (0.32, 0.36, 0.41)
    bpy.ops.object.light_add(type="AREA", location=(-4, -6, 10))
    key = bpy.context.object
    key.rotation_euler = (Vector((0, 0, height * 0.4)) - key.location).to_track_quat("-Z", "Y").to_euler()
    key.data.energy = 1600
    key.data.shape = "DISK"
    key.data.size = 5
    bpy.ops.object.camera_add(location=(9, -15, 16))
    camera = bpy.context.object
    camera.rotation_euler = (Vector((0, 0, height * 0.49)) - camera.location).to_track_quat("-Z", "Y").to_euler()
    camera.data.type = "ORTHO"
    camera.data.ortho_scale = max(width * 4.4, height * 1.5)
    scene.camera = camera
    scene.render.resolution_x = scene.render.resolution_y = 960
    scene.render.resolution_percentage = 100
    scene.render.filepath = os.path.join(OUT_DIR, f"{name}.png")
    bpy.ops.render.render(write_still=True)


build("birch", 20240101, LEAF_COLORS, BARK, 0.13, TREE_H)
build("oak", 43, [(0.055, 0.13, 0.04), (0.11, 0.23, 0.055), (0.21, 0.32, 0.07), (0.33, 0.42, 0.12)],
      (0.16, 0.09, 0.045), 2.45, 5.8)
build("copper_maple", 85,
      [(0.27, 0.045, 0.02), (0.54, 0.09, 0.024), (0.78, 0.21, 0.036), (0.95, 0.39, 0.065)],
      (0.18, 0.105, 0.07), 1.8, 6.1)
build("golden_aspen", 128,
      [(0.29, 0.25, 0.032), (0.51, 0.42, 0.045), (0.77, 0.59, 0.085), (0.91, 0.75, 0.19)],
      (0.62, 0.56, 0.43), 1.05, 6.5)

print("trees done")