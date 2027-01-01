"""Generate three stylized woodland trees and matching studio portraits."""
import math
import random
import tomllib
from pathlib import Path

import bpy
import numpy as np
from mathutils import Vector


ROOT = Path(__file__).resolve().parents[2]
with (ROOT / "project.toml").open("rb") as project:
    OUT = ROOT / tomllib.load(project)["paths"]["base_game"] / "gfx/models/trees"
OUT.mkdir(parents=True, exist_ok=True)


def tube(a, b, base, tip, material):
    a, b = Vector(a), Vector(b)
    bpy.ops.mesh.primitive_cone_add(vertices=6, radius1=base, radius2=tip,
                                    depth=(b-a).length, location=(a+b)/2)
    obj = bpy.context.object
    obj.rotation_euler = (b-a).to_track_quat("Z", "Y").to_euler()
    for face in obj.data.polygons:
        face.use_smooth = len(face.vertices) == 4
    obj.data.materials.append(material)


def flared_trunk(fork, width, bark, rng):
    """Continuous fluted root collar with unwrapped grain up the stem."""
    sides = 48
    rings = [(0,.33), (.035,.28), (.12,.19), (.32,.14), (.65,.115), (1,.085)]
    verts, faces, coords = [], [], []
    phase = rng.uniform(0, math.tau)
    for t, radius in rings:
        for i in range(sides):
            a = math.tau*i/sides
            flute = max(0, math.cos(5*a+phase+.45*math.sin(3*a)))**3
            r = width*(radius + (.26*flute-.04)*(1-t)**9)
            verts.append((fork.x*t+r*math.cos(a),fork.y*t+r*math.sin(a),fork.z*t))
    for j in range(len(rings)-1):
        for i in range(sides):
            n = (i+1)%sides
            faces.append((j*sides+i,j*sides+n,(j+1)*sides+n,(j+1)*sides+i))
            u, v = i/sides,(i+1)/sides
            coords.extend(((u,rings[j][0]),(v,rings[j][0]),
                           (v,rings[j+1][0]),(u,rings[j+1][0])))
    mesh = bpy.data.meshes.new("Root collar")
    mesh.from_pydata(verts, [], faces)
    layer = mesh.uv_layers.new()
    for loop, uv in zip(layer.data,coords):
        loop.uv = uv
    for face in mesh.polygons:
        face.use_smooth = True
    mesh.materials.append(bark)
    obj = bpy.data.objects.new("Trunk",mesh)
    bpy.context.collection.objects.link(obj)


def leaf_spray(start, direction, length, rng, leaves, species):
    """Folded leaf cards; the packed opacity map supplies the fine blade outline."""
    along = direction.normalized()
    side = along.cross(Vector((0, 0, 1))).normalized()
    verts, faces, colors, uv = [], [], [], []
    # A bent twig strip anchored to its branch; its texture contains the individual leaves.
    twist = rng.uniform(-.7,.7)
    for step in range(3):
        t = step/2
        center = start + along*(length*t) + Vector((0,0,-.18*length*t*t))
        for sign in (-1,1):
            verts.append(center + side*(sign*length*.40) + Vector((0,0,sign*t*twist*length*.3)))
            uv.append((t,(sign+1)/2))
    tint = rng.randrange(len(leaves))
    faces.extend([(0,1,3,2),(2,3,5,4)])
    colors.extend([tint,tint])
    mesh = bpy.data.meshes.new("Leaf blades")
    mesh.from_pydata(verts, [], faces)
    layer = mesh.uv_layers.new()
    for loop in mesh.loops:
        layer.data[loop.index].uv = uv[loop.vertex_index]
    for mat in leaves:
        mesh.materials.append(mat)
    for face, color in zip(mesh.polygons, colors):
        face.material_index = color
    obj = bpy.data.objects.new("Leaf spray", mesh)
    bpy.context.collection.objects.link(obj)


def material(name, color):
    mat = bpy.data.materials.new(name)
    mat.diffuse_color = (*color, 1)
    mat.node_tree.nodes["Principled BSDF"].inputs["Base Color"].default_value = (*color, 1)
    return mat


def textured(mat, kind, seed):
    """Pack a tileable bark surface or a blade with midrib and lateral veins."""
    rng = np.random.default_rng(seed)
    size = 512
    y,x = (np.indices((size,size))+.5)/size
    angle = math.tau
    if kind.startswith("leaf"):
        # Paint pairs of distinct blades along a curved twig in UV space.
        stem = .5 + .032*np.sin(x*5)
        coverage = abs(y-stem) < .008*(1.3-x)
        tone = np.full_like(x, .41)
        for pair in range(6):
            for sign in (-1,1):
                root = pair*.137 + .025
                dy = sign*(y-(.5+.032*math.sin(root*5)))
                dx = x-root
                length = .32+.08*math.sin(pair*2.7+sign)
                u = (dy + dx*.42)/length
                v = (dx - dy*.42)/length
                profile = np.sin(math.pi*np.clip(u,0,1))**.81
                if kind.endswith("old_oak"):
                    profile *= .78+.21*np.cos(8*math.pi*u)
                elif kind.endswith("copper_maple"):
                    profile *= .86-.37*abs(np.sin(5*math.pi*u))
                mask = (u>0)&(u<1)&(abs(v)<profile*.28)
                veins = np.exp(-100*np.sin(math.tau*(u*5-abs(v)*4))**2)
                light = .81 + .16*np.sin(u*math.pi) + .27*v + .14*veins
                tone = np.where(mask,light+.18*np.exp(-1800*v*v),tone)
                coverage |= mask
    else:
        warp = .13*np.sin(angle*(x*4+y)) + .05*np.sin(angle*(x*11-y*2))
        wave = (x+warp)*13 + .36*np.sin(angle*y) + .17*np.sin(angle*(y*3+x*2))
        groove = np.cos(angle*wave)
        tone = .78 + .22*groove - .35*np.maximum(groove,.0)**8 + .13*np.sin(angle*(x*51+warp*19+y))
        if kind == "golden_aspen":
            scars = np.sin(angle*(y*16+.18*np.sin(angle*x*3)))
            tone = 1.06 - .62*(scars>.9)*(np.cos(angle*(x*3+y*2))>.12)
    tone += rng.normal(0,.034,(size,size))
    if not kind.startswith("leaf"):
        # Fine longitudinal fibres and cool lichen interrupt the larger fissures.
        fibre = np.sin(angle*(x*86 + .15*np.sin(angle*y*3) + .21*wave))
        tone += .07*fibre
    rgb = np.clip(tone[:,:,None]*np.asarray(mat.diffuse_color[:3]),0,1)
    if not kind.startswith("leaf"):
        moss = np.maximum(0, np.sin(angle*(3*x+y))*.52 +
                          np.sin(angle*(x-5*y))*.24 + rng.normal(0,.1,(size,size))-.24)
        rgb = rgb*(1-moss[:,:,None]*.32) + moss[:,:,None]*np.array([.042,.057,.024])
    rgba = np.ones((size,size,4), dtype=np.float32)
    rgba[:,:,:3] = np.where(rgb <= .0031308, rgb*12.92, 1.055*rgb**(1/2.4)-.055)
    is_leaf = kind.startswith("leaf")
    if is_leaf:
        rgba[:,:,3] = coverage
    img = bpy.data.images.new(mat.name, width=size, height=size, alpha=is_leaf)
    img.pixels.foreach_set(rgba.ravel())
    img.pack()
    node = mat.node_tree.nodes.new("ShaderNodeTexImage")
    node.image = img
    shader = mat.node_tree.nodes["Principled BSDF"]
    mat.node_tree.links.new(node.outputs["Color"], shader.inputs["Base Color"])
    if is_leaf:
        mat.node_tree.links.new(node.outputs["Alpha"], shader.inputs["Alpha"])
        mat.alpha_threshold = .5
    shader.inputs["Roughness"].default_value = .85
    return mat


def build(name, seed, palette, bark_color, width, height):
    bpy.ops.wm.read_factory_settings(use_empty=True)
    rng = random.Random(seed)
    bark = textured(material("Bark", bark_color), name, seed)
    blades = [textured(material(f"Blade {i}", color), "leaf_"+name, seed+i)
              for i, color in enumerate(palette)]
    fork = Vector((.18, -.07, height*.32))
    flared_trunk(fork, width, bark, rng)
    for i in range(12):
        t = i/11
        angle = i*2.4 + rng.uniform(-.24, .24)
        radial = Vector((math.cos(angle), math.sin(angle), 0))
        end = radial*width*(1-t**1.5)*rng.uniform(.82, 1.14)
        end.z = height*(.52+.42*t)
        elbow = fork.lerp(end, .57) - Vector((0, 0, .26))
        tube(fork, elbow, width*.055, width*.035, bark)
        tube(elbow, end, width*.037, .025, bark)
        for j in range(3):
            offset = Vector((rng.uniform(-.34,.34), rng.uniform(-.34,.34), rng.uniform(-.18,.18)))
            radius = width*rng.uniform(.36,.55)
            center = end + offset*width
            tube(elbow, center, width*.034, .012, bark)
            for k in range(9):
                az = k*2.4 + rng.uniform(-.3,.3)
                z = (k+.5)/4.5 - 1
                ring = math.sqrt(1-z*z)
                direction = Vector((math.cos(az)*ring, math.sin(az)*ring, z))
                tip = center + Vector((direction.x*radius, direction.y*radius*.86,
                                       direction.z*height*.13))
                shoot = width*rng.uniform(.36,.52)
                axis = (tip-center).normalized()
                side = axis.cross(Vector((0,0,1))).normalized()
                limb = (tip-center).length
                for sign in (-1, 1):
                    twig = (axis + sign*side*rng.uniform(.36, .86)
                            + Vector((0,0,rng.uniform(-.28,.22)))).normalized()
                    leaf_spray(center + axis*(limb*.34), twig, limb*.42+shoot*.62,
                               rng, blades, name)
    bpy.ops.object.select_all(action="SELECT")
    bpy.ops.object.join()
    tree = bpy.context.object
    tree.name = name
    bpy.ops.object.origin_set(type="ORIGIN_CURSOR")
    bpy.ops.object.transform_apply(location=True, rotation=True, scale=True)
    bpy.ops.export_scene.gltf(filepath=str(OUT / f"{name}.glb"), use_selection=True,
                              export_yup=True, export_materials="EXPORT")
    scene = bpy.context.scene
    scene.render.engine = "CYCLES"
    scene.render.film_transparent = True
    scene.cycles.samples = 16
    scene.cycles.use_denoising = True
    scene.world = bpy.data.worlds.new("Soft sky")
    scene.world.color = (.32,.36,.41)
    bpy.ops.object.light_add(type="AREA", location=(-4,-6,10))
    key = bpy.context.object
    key.rotation_euler = (Vector((0,0,height*.4))-key.location).to_track_quat("-Z","Y").to_euler()
    key.data.energy = 1600
    key.data.shape = "DISK"
    key.data.size = 5
    bpy.ops.object.camera_add(location=(9, -15, 16))
    camera = bpy.context.object
    camera.rotation_euler = (Vector((0, 0, height*.49))-camera.location).to_track_quat("-Z","Y").to_euler()
    camera.data.type = "ORTHO"
    camera.data.ortho_scale = max(width*4.4, height*1.5)
    scene.camera = camera
    scene.render.resolution_x = scene.render.resolution_y = 960
    scene.render.resolution_percentage = 100
    scene.render.filepath = str(OUT / f"{name}.png")
    bpy.ops.render.render(write_still=True)


build("old_oak", 43, [(.055,.13,.04),(.11,.23,.055),(.21,.32,.07),(.33,.42,.12)],
      (.16,.09,.045), 2.45, 5.8)
build("copper_maple", 85, [(.27,.045,.02),(.54,.09,.024),(.78,.21,.036),(.95,.39,.065)],
      (.18,.105,.07), 1.8, 6.1)
build("golden_aspen", 128, [(.29,.25,.032),(.51,.42,.045),(.77,.59,.085),(.91,.75,.19)],
      (.62,.56,.43), 1.05, 6.5)
