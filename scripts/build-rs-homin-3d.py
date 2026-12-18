#!/usr/bin/env python3
"""
Headless Blender 5.3.1 builder for `assets/characters/rs-homin-3d/`.
Assembles CC0 1.0 VRM base components (`Sendagaya_Shino.vrm` face/body rig,
`whitehoodie_tpose.glb` open hoodie geometry, `Vita.vrm` layered short bob hair),
applies synthesized RS-Homin textures, creates smartwatch / ID badge / Santa hat,
configures MToon 1.0 materials & SpringBone1 physics, exports VRM 1.0, and optimizes
embedded textures under 4 MB.

Run via:
  /Applications/Blender.app/Contents/MacOS/Blender --background --python scripts/build-rs-homin-3d.py
"""
import json
import math
from pathlib import Path

import bmesh
import bpy
import numpy as np
from mathutils import Euler, Matrix, Vector

ROOT = Path(__file__).resolve().parent.parent
CC0_DIR = Path("/tmp/ravatar_vrm_build/cc0")
TEX_DIR = Path("/tmp/ravatar_vrm_build/textures")
RAW_VRM = Path("/tmp/ravatar_vrm_build/raw_rs_homin.vrm")
OUT_DIR = ROOT / "assets" / "characters" / "rs-homin-3d"


def clear_scene():
    for obj in list(bpy.data.objects):
        bpy.data.objects.remove(obj, do_unlink=True)
    for me in list(bpy.data.meshes):
        bpy.data.meshes.remove(me)
    for arm in list(bpy.data.armatures):
        bpy.data.armatures.remove(arm)
    for mat in list(bpy.data.materials):
        bpy.data.materials.remove(mat)
    for im in list(bpy.data.images):
        bpy.data.images.remove(im)


def load_image_cached(name: str, path: Path) -> bpy.types.Image:
    im = bpy.data.images.load(str(path), check_existing=True)
    im.name = name
    try:
        im.pack()
    except Exception:
        pass
    return im


def configure_mtoon(
    mat: bpy.types.Material,
    base_img: bpy.types.Image | None = None,
    lit_rgb=(1.0, 1.0, 1.0),
    shade_rgb=(0.82, 0.78, 0.80),
    alpha_mode: str = "OPAQUE",
    alpha_cutoff: float = 0.5,
    double_sided: bool = False,
    toony: float = 0.85,
    shift: float = -0.06,
    gi_eq: float = 0.35,
    outline_width: float = 0.0012,
    outline_rgb=(0.14, 0.09, 0.08),
    outline_mix: float = 0.4,
    rim_rgb=(0.0, 0.0, 0.0),
    rim_power: float = 4.0,
    rim_lift: float = 0.0,
):
    ext = mat.vrm_addon_extension
    m1 = ext.mtoon1
    m1.enabled = True
    m1.alpha_mode = alpha_mode
    m1.alpha_cutoff = alpha_cutoff
    m1.double_sided = double_sided

    pbr = m1.pbr_metallic_roughness
    pbr.base_color_factor = (lit_rgb[0], lit_rgb[1], lit_rgb[2], 1.0)
    mt = m1.extensions.vrmc_materials_mtoon
    if base_img is not None:
        pbr.base_color_texture.index.source = base_img
        mt.shade_multiply_texture.index.source = base_img
    else:
        for slot in (pbr.base_color_texture, mt.shade_multiply_texture):
            try:
                slot.index.source = None
            except AttributeError:
                pass

    # Clear unused auxiliary texture slots (normal/matcap/rim) so orphan textures are not exported
    for slot in (
        getattr(m1, "normal_texture", None),
        getattr(mt, "matcap_texture", None),
        getattr(mt, "rim_multiply_texture", None),
        getattr(mt, "shading_shift_texture", None),
        getattr(mt, "outline_width_multiply_texture", None),
        getattr(mt, "uv_animation_mask_texture", None),
    ):
        if slot is not None:
            try:
                slot.index.source = None
            except AttributeError:
                pass

    mt.shade_color_factor = (shade_rgb[0], shade_rgb[1], shade_rgb[2])
    mt.shading_toony_factor = toony
    mt.shading_shift_factor = shift
    mt.gi_equalization_factor = gi_eq
    mt.transparent_with_z_write = False

    mt.parametric_rim_color_factor = rim_rgb
    mt.parametric_rim_fresnel_power_factor = rim_power
    mt.parametric_rim_lift_factor = rim_lift
    mt.rim_lighting_mix_factor = 0.5

    if outline_width > 0.0:
        mt.outline_width_mode = "worldCoordinates"
        mt.outline_width_factor = outline_width
        mt.outline_color_factor = outline_rgb
        mt.outline_lighting_mix_factor = outline_mix
    else:
        mt.outline_width_mode = "none"
        mt.outline_width_factor = 0.0


def set_material_mtoon(name_substr: str, tex_file: str | None, **kwargs):
    img = load_image_cached(f"img_{Path(tex_file).stem}", TEX_DIR / tex_file) if tex_file else None
    for mat in bpy.data.materials:
        if name_substr in mat.name:
            configure_mtoon(mat, base_img=img, **kwargs)


def make_new_mtoon_material(name: str, tex_file: str, **kwargs) -> bpy.types.Material:
    mat = bpy.data.materials.new(name=name)
    img = load_image_cached(f"img_{Path(tex_file).stem}", TEX_DIR / tex_file)
    configure_mtoon(mat, base_img=img, **kwargs)
    return mat


def trim_shino_body(body_obj: bpy.types.Object):
    """Removes school ribbon/blazer, inner torso/arm skin, and recesses upper skirt pleats."""
    me = body_obj.data
    rm_mats = {
        i
        for i, m in enumerate(me.materials)
        if m and ("AccessoryNeck" in m.name or "Tops_01_CLOTH" in m.name)
    }
    skin_mats = {i for i, m in enumerate(me.materials) if m and "Body_00_SKIN" in m.name}
    skirt_mats = {i for i, m in enumerate(me.materials) if m and "Bottoms_01_CLOTH" in m.name}

    bm = bmesh.new()
    bm.from_mesh(me)
    bm.faces.ensure_lookup_table()
    to_del = []
    for f in bm.faces:
        if f.material_index in rm_mats:
            to_del.append(f)
            continue
        c = f.calc_center_median()
        if f.material_index in skin_mats:
            # Keep forearms/wrists/hands (|x| >= 0.485) intact; delete shoulder & upper/mid arm skin hidden in sleeves
            if abs(c.x) >= 0.135 and abs(c.x) < 0.485 and c.z > 1.18:
                to_del.append(f)
                continue
            # Keep collarbone/neck skin above cream tee scoop (z >= 1.250 at front) and under-skirt hips (z <= 0.96)
            if abs(c.x) < 0.175 and 0.96 < c.z < 1.320:
                if not (c.z >= 1.250 and abs(c.x) < 0.088 and c.y > 0.020):
                    to_del.append(f)
    if to_del:
        bmesh.ops.delete(bm, geom=to_del, context="FACES")

    # Recess upper waistband pleats of skirt cleanly beneath hoodie lower hem
    skirt_verts = {
        v
        for f in bm.faces
        if f.material_index in skirt_mats
        for v in f.verts
        if not any(lf.material_index not in skirt_mats for lf in v.link_faces)
    }
    for v in skirt_verts:
        if v.co.z > 0.905:
            scale_r = 1.0 - 0.13 * min(max((v.co.z - 0.905) / 0.055, 0.0), 1.0)
            v.co.x *= scale_r
            v.co.y *= scale_r

    bm.normal_update()
    bm.to_mesh(me)
    bm.free()

    # Remove unused material slots cleanly (highest index first)
    for idx in sorted(rm_mats, reverse=True):
        me.materials.pop(index=idx)
    me.update()


def build_hoodie_from_cc0(arm: bpy.types.Object, clean_body_target: bpy.types.Object) -> bpy.types.Object:
    """Imports CC0 whitehoodie_tpose.glb, aligns it to Shino T-pose, and transfers smoothed full-arm weights."""
    before = set(bpy.data.objects.keys())
    bpy.ops.import_scene.gltf(filepath=str(CC0_DIR / "whitehoodie_tpose.glb"))
    new_objs = [bpy.data.objects[k] for k in bpy.data.objects.keys() if k not in before]
    wh = next(o for o in new_objs if o.type == "MESH")
    for o in new_objs:
        if o != wh:
            bpy.data.objects.remove(o, do_unlink=True)

    wh.name = "Outfit_Hoodie"
    wh.parent = None
    if wh.data.shape_keys:
        wh.shape_key_clear()

    # Bake world transform directly in Armature space (-Y forward, +X Character Left, +Z up)
    sx, sy, sz = 0.675, 0.760, 0.610
    tz = 1.292 - 0.633 * sz
    ty = -0.004

    bm = bmesh.new()
    bm.from_mesh(wh.data)
    mw = wh.matrix_world.copy()
    for v in bm.verts:
        wp = mw @ v.co
        px = wp.x * sx
        py = wp.y * sy + ty
        pz = wp.z * sz + tz
        # Gently flare bottom hem (z < 1.07) smoothly around pleated skirt waistband
        if pz < 1.07 and abs(px) < 0.24:
            t = (1.07 - pz) / 0.18
            flare = 0.030 * min(max(t, 0.0), 1.0)
            r = math.hypot(px, py)
            if r > 1e-4:
                px += (px / r) * flare * 0.75
                py += (py / r) * flare
        v.co = Vector((px, py, pz))
    bmesh.ops.remove_doubles(bm, verts=bm.verts, dist=1e-4)
    for f in bm.faces:
        f.smooth = True
    bm.normal_update()
    bm.to_mesh(wh.data)
    bm.free()

    wh.matrix_world = Matrix.Identity(4)
    wh.data.materials.clear()
    hoodie_mat = make_new_mtoon_material(
        "MAT_RS_Hoodie",
        "tops_hoodie.png",
        lit_rgb=(1.0, 1.0, 1.0),
        shade_rgb=(0.76, 0.80, 0.90),
        alpha_mode="OPAQUE",
        double_sided=True,
        toony=0.84,
        shift=-0.08,
        gi_eq=0.30,
        outline_width=0.0012,
        outline_rgb=(0.08, 0.10, 0.18),
        rim_rgb=(0.12, 0.20, 0.36),
        rim_power=5.0,
        rim_lift=0.05,
    )
    wh.data.materials.append(hoodie_mat)

    # Create matching bone vertex groups and transfer full-arm/torso weights from untrimmed Body_00_SKIN donor
    wh.vertex_groups.clear()
    for bone in arm.data.bones:
        wh.vertex_groups.new(name=bone.name)

    wh.parent = arm
    bpy.context.view_layer.objects.active = wh
    wh.select_set(True)

    dt = wh.modifiers.new(name="DataTransfer", type="DATA_TRANSFER")
    dt.object = clean_body_target
    dt.use_vert_data = True
    dt.data_types_verts = {"VGROUP_WEIGHTS"}
    dt.vert_mapping = "POLYINTERP_NEAREST"
    bpy.ops.object.modifier_apply(modifier=dt.name)

    # Identify hood UV island (never smoothed against arms)
    n_verts = len(wh.data.vertices)
    in_hood = [False] * n_verts
    uv_data = wh.data.uv_layers.active.data
    for poly in wh.data.polygons:
        for li in poly.loop_indices:
            vi = wh.data.loops[li].vertex_index
            uv = uv_data[li].uv
            v_img = 1.0 - uv.y
            if v_img < 0.445 and 0.305 <= uv.x <= 0.695 and wh.data.vertices[vi].co.z > 1.29:
                in_hood[vi] = True

    vg_by_name = wh.vertex_groups
    sec_groups = {vg.index for vg in vg_by_name if vg.name.startswith("J_Sec_")}
    uc_idx = vg_by_name["J_Bip_C_UpperChest"].index
    neck_idx = vg_by_name["J_Bip_C_Neck"].index
    ch_idx = vg_by_name["J_Bip_C_Chest"].index

    # Extract clean per-vertex weight maps (excluding J_Sec_*)
    weights: list[dict[int, float]] = []
    for v in wh.data.vertices:
        wmap = {}
        for g in v.groups:
            if g.group not in sec_groups and g.weight > 1e-5:
                wmap[g.group] = wmap.get(g.group, 0.0) + float(g.weight)
        if not wmap:
            wmap[uc_idx if v.co.z > 1.18 else ch_idx] = 1.0
        weights.append(wmap)

    # Build vertex adjacency across mesh edges and run 3 Laplacian smoothing passes (non-hood vertices)
    adj: list[list[int]] = [[] for _ in range(n_verts)]
    for e in wh.data.edges:
        a, b = e.vertices[0], e.vertices[1]
        adj[a].append(b)
        adj[b].append(a)

    for _ in range(3):
        nxt: list[dict[int, float]] = []
        for vi in range(n_verts):
            if in_hood[vi] or not adj[vi]:
                nxt.append(dict(weights[vi]))
                continue
            cur = weights[vi]
            nbs = adj[vi]
            inv_n = 1.0 / float(len(nbs))
            nb_avg: dict[int, float] = {}
            for nb in nbs:
                for gi, gw in weights[nb].items():
                    nb_avg[gi] = nb_avg.get(gi, 0.0) + gw * inv_n
            merged: dict[int, float] = {}
            for gi in set(cur.keys()) | set(nb_avg.keys()):
                val = 0.55 * cur.get(gi, 0.0) + 0.45 * nb_avg.get(gi, 0.0)
                if val > 1e-4:
                    merged[gi] = val
            nxt.append(merged)
        weights = nxt

    # Pin hood collar/hoodie cap cleanly to UpperChest/Neck, cap to top 4 normalized influences, write back
    for v in wh.data.vertices:
        vi = v.index
        for g in list(v.groups):
            vg_by_name[g.group].remove([vi])
        if in_hood[vi]:
            vg_by_name[uc_idx].add([vi], 0.84, "REPLACE")
            vg_by_name[neck_idx].add([vi], 0.16, "REPLACE")
            continue
        top4 = sorted(weights[vi].items(), key=lambda kv: -kv[1])[:4]
        tot = sum(w for _, w in top4)
        if tot <= 1e-6:
            vg_by_name[uc_idx if v.co.z > 1.18 else ch_idx].add([vi], 1.0, "REPLACE")
        else:
            for gi, w in top4:
                vg_by_name[gi].add([vi], w / tot, "REPLACE")

    wh.select_set(False)

    mod = wh.modifiers.new(name="Armature", type="ARMATURE")
    mod.object = arm
    return wh


def build_left_smartwatch(arm: bpy.types.Object) -> bpy.types.Object:
    """Adds a clean low-poly dark matte smartwatch on the left wrist matching master.png."""
    wrist = arm.data.bones["J_Bip_L_Hand"].head_local.copy()
    elbow = arm.data.bones["J_Bip_L_LowerArm"].head_local.copy()
    dir_x = (wrist - elbow).normalized()
    # Position strap ~1.8 cm proximal from wrist joint along left forearm
    center = wrist - dir_x * 0.020
    # Match left forearm ellipse radius (~0.027m thick)
    bm = bmesh.new()
    # Dark wrist strap band (16-segment cylinder rotated along X arm axis)
    mat_band = Matrix.Translation(center) @ Euler((0.0, math.pi / 2.0, 0.0)).to_matrix().to_4x4()
    bmesh.ops.create_cone(
        bm,
        cap_ends=False,
        cap_tris=False,
        segments=18,
        radius1=0.0285,
        radius2=0.0295,
        depth=0.017,
        matrix=mat_band,
    )
    # Give band slight thickness via solidify? Simple double wall works via scale
    res = bmesh.ops.extrude_face_region(bm, geom=list(bm.faces))
    ext_verts = [e for e in res["geom"] if isinstance(e, bmesh.types.BMVert)]
    for v in ext_verts:
        rel = v.co - center
        v.co = center + Vector((rel.x, rel.y * 0.90, rel.z * 0.90))
    # Rectangular rounded watch case on top-outer wrist (+Z / +Y slight tilt)
    watch_pos = center + Vector((0.0, 0.008, 0.030))
    bmesh.ops.create_cube(
        bm,
        size=1.0,
        matrix=Matrix.Translation(watch_pos) @ Matrix.Diagonal((0.022, 0.020, 0.007, 1.0)),
    )
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)

    me = bpy.data.meshes.new("Acc_Watch_Mesh")
    bm.to_mesh(me)
    bm.free()

    mat = bpy.data.materials.new("MAT_Watch")
    configure_mtoon(
        mat,
        base_img=None,
        lit_rgb=(0.14, 0.16, 0.20),
        shade_rgb=(0.06, 0.07, 0.10),
        alpha_mode="OPAQUE",
        toony=0.90,
        outline_width=0.0008,
        outline_rgb=(0.04, 0.05, 0.07),
    )
    me.materials.append(mat)

    obj = bpy.data.objects.new("Acc_Watch", me)
    bpy.context.scene.collection.objects.link(obj)
    obj.parent = arm
    vg = obj.vertex_groups.new(name="J_Bip_L_LowerArm")
    vg.add(list(range(len(me.vertices))), 1.0, "REPLACE")
    mod = obj.modifiers.new(name="Armature", type="ARMATURE")
    mod.object = arm
    return obj


def connected_components_from_faces(bm: bmesh.types.BMesh):
    visited = set()
    comps = []
    for f in bm.faces:
        if f.index in visited:
            continue
        stack = [f]
        fverts = set()
        ffaces = []
        visited.add(f.index)
        while stack:
            cur = stack.pop()
            ffaces.append(cur)
            for v in cur.verts:
                fverts.add(v)
                for lf in v.link_faces:
                    if lf.index not in visited:
                        visited.add(lf.index)
                        stack.append(lf)
        comps.append((fverts, ffaces))
    return comps


def build_rs_homin_hair(arm: bpy.types.Object) -> bpy.types.Object:
    """Extracts Vita's CC0 layered short bob, removes horns, parts center bangs, rigs SpringBone1."""
    # Remove Shino's old long hair mesh and old hair bones/springs
    if "Hair001" in bpy.data.objects:
        bpy.data.objects.remove(bpy.data.objects["Hair001"], do_unlink=True)
    if "Hairs" in bpy.data.objects:
        bpy.data.objects.remove(bpy.data.objects["Hairs"], do_unlink=True)

    ext = arm.data.vrm_addon_extension
    ext.spring_bone1.springs.clear()

    # Delete existing hair/skirt spring bones from armature (we'll create fresh RS-Homin bob chains)
    bpy.context.view_layer.objects.active = arm
    bpy.ops.object.mode_set(mode="EDIT")
    ebones = arm.data.edit_bones
    for eb in list(ebones):
        if eb.name.startswith("J_Sec_Hair"):
            ebones.remove(eb)
    bpy.ops.object.mode_set(mode="OBJECT")

    # Import Vita.vrm temporarily to grab its sculpted short bob Hair001
    before = set(bpy.data.objects.keys())
    before_mats = set(bpy.data.materials.keys())
    before_imgs = set(bpy.data.images.keys())
    bpy.ops.import_scene.vrm(filepath=str(CC0_DIR / "Vita.vrm"))
    new_objs = [bpy.data.objects[k] for k in bpy.data.objects.keys() if k not in before]
    vita_arm = next(o for o in new_objs if o.type == "ARMATURE")
    vita_hair = next(o for o in new_objs if o.type == "MESH" and "Hair" in o.name)

    vita_head = vita_arm.matrix_world @ vita_arm.data.bones["J_Bip_C_Head"].head_local
    shino_head = arm.matrix_world @ arm.data.bones["J_Bip_C_Head"].head_local
    head_delta = shino_head - vita_head

    # Capture cyber-horn material indices and world transform BEFORE deleting Vita materials
    me = vita_hair.data
    mw_hair = vita_hair.matrix_world.copy()
    horn_mats = {i for i, m in enumerate(me.materials) if m and "HAIR_03" in m.name}

    # Unlink & keep only hair mesh, reset local transform to Identity (Armature space)
    vita_hair.parent = None
    vita_hair.name = "Hair_RS_Homin"
    vita_hair.modifiers.clear()
    vita_hair.matrix_world = Matrix.Identity(4)
    vita_hair.rotation_mode = "QUATERNION"
    vita_hair.location = (0.0, 0.0, 0.0)
    vita_hair.rotation_quaternion = (1.0, 0.0, 0.0, 0.0)
    vita_hair.scale = (1.0, 1.0, 1.0)

    for o in new_objs:
        if o != vita_hair:
            bpy.data.objects.remove(o, do_unlink=True)
    for mn in list(bpy.data.materials.keys()):
        if mn not in before_mats:
            bpy.data.materials.remove(bpy.data.materials[mn])
    for imn in list(bpy.data.images.keys()):
        if imn not in before_imgs:
            bpy.data.images.remove(bpy.data.images[imn])

    # Delete cyber-horn faces, bake mw_hair into Armature space (-Y front, +Y back), and align to Shino head
    bm = bmesh.new()
    bm.from_mesh(me)
    bm.faces.ensure_lookup_table()
    horn_faces = [f for f in bm.faces if f.material_index in horn_mats]
    print(f"Vita horn_mats={sorted(horn_mats)}, horn_faces_deleted={len(horn_faces)}")
    if horn_faces:
        bmesh.ops.delete(bm, geom=horn_faces, context="FACES")

    for v in bm.verts:
        v.co = (mw_hair @ v.co) + head_delta

    # Reshape connected hair strands into RS-Homin center-parted layered bob (-Y front, +Y back)
    comps = connected_components_from_faces(bm)
    remove_faces = []

    for fverts, ffaces in comps:
        pts = np.array([v.co[:] for v in fverts])
        cx, cy, cz = pts.mean(axis=0)
        min_z, max_z = pts[:, 2].min(), pts[:, 2].max()

        # Remove thin stray spikes that actually drop down between eyes
        if cy < -0.072 and abs(cx) < 0.024 and min_z < 1.490:
            remove_faces.extend(ffaces)
            continue

        # Smoothly part front forehead bangs below crown hairline (z=1.575..1.465) into curtain bangs
        if cy < -0.042 and min_z < 1.575:
            sign_x = 1.0 if cx >= 0.0 else -1.0
            part_strength = max(0.0, 1.0 - abs(cx) / 0.068)
            for v in fverts:
                t_z = min(max((1.575 - v.co.z) / 0.110, 0.0), 1.0)
                w_z = t_z * t_z * (3.0 - 2.0 * t_z)
                dx_part = sign_x * part_strength * 0.026 * w_z
                v.co.x += dx_part
                # Wrap parted temple strands neatly around forehead curve (-Y front) so they never clip eyes
                if abs(v.co.x) < 0.078 and v.co.y < -0.065:
                    v.co.y -= 0.005 * w_z

        # Extend chin/jaw bob tips slightly down & flick outward symmetrically like master.png
        for v in fverts:
            if v.co.z < 1.495:
                t = (1.495 - v.co.z) / 0.125
                t = min(max(t, 0.0), 1.4)
                v.co.z -= 0.026 * t
                if t > 0.55:
                    ft = (t - 0.55) / 0.65
                    sx = 1.0 if v.co.x >= 0.0 else -1.0
                    v.co.x += sx * 0.022 * ft * ft
                    if v.co.y > -0.015:
                        v.co.y += 0.016 * ft * ft

    if remove_faces:
        bmesh.ops.delete(bm, geom=list(set(remove_faces)), context="FACES")

    for f in bm.faces:
        f.material_index = 0
        f.smooth = True
    bm.normal_update()
    bm.to_mesh(me)
    bm.free()

    hpts = np.array([v.co[:] for v in me.vertices])
    print(f"Hair_RS_Homin bbox X={hpts[:,0].min():.3f}..{hpts[:,0].max():.3f}, Y={hpts[:,1].min():.3f}..{hpts[:,1].max():.3f}, Z={hpts[:,2].min():.3f}..{hpts[:,2].max():.3f}")

    me.materials.clear()
    hair_mat = make_new_mtoon_material(
        "MAT_RS_Hair",
        "hair_strand.png",
        lit_rgb=(1.0, 1.0, 1.0),
        shade_rgb=(0.74, 0.66, 0.64),
        alpha_mode="OPAQUE",
        double_sided=True,
        toony=0.86,
        shift=-0.06,
        gi_eq=0.35,
        outline_width=0.0011,
        outline_rgb=(0.11, 0.07, 0.06),
        rim_rgb=(0.24, 0.16, 0.14),
        rim_power=4.5,
        rim_lift=0.06,
    )
    me.materials.append(hair_mat)
    me.update()

    # Add 8 clean spring bone chains (2 joints each) in Armature space (-Y front, +Y back)
    chains = [
        ("Hair_FrontL",  Vector((+0.055, -0.075, 1.49)), Vector((+0.075, -0.070, 1.41)), Vector((+0.085, -0.060, 1.34))),
        ("Hair_FrontR",  Vector((-0.055, -0.075, 1.49)), Vector((-0.075, -0.070, 1.41)), Vector((-0.085, -0.060, 1.34))),
        ("Hair_SideL",   Vector((+0.095, -0.010, 1.49)), Vector((+0.112, -0.002, 1.41)), Vector((+0.122, +0.010, 1.34))),
        ("Hair_SideR",   Vector((-0.095, -0.010, 1.49)), Vector((-0.112, -0.002, 1.41)), Vector((-0.122, +0.010, 1.34))),
        ("Hair_BackL",   Vector((+0.072, +0.090, 1.48)), Vector((+0.085, +0.108, 1.41)), Vector((+0.095, +0.118, 1.34))),
        ("Hair_BackCL",  Vector((+0.025, +0.112, 1.48)), Vector((+0.028, +0.128, 1.41)), Vector((+0.032, +0.138, 1.34))),
        ("Hair_BackCR",  Vector((-0.025, +0.112, 1.48)), Vector((-0.028, +0.128, 1.41)), Vector((-0.032, +0.138, 1.34))),
        ("Hair_BackR",   Vector((-0.072, +0.090, 1.48)), Vector((-0.085, +0.108, 1.41)), Vector((-0.095, +0.118, 1.34))),
    ]

    bpy.context.view_layer.objects.active = arm
    bpy.ops.object.mode_set(mode="EDIT")
    ebones = arm.data.edit_bones
    head_eb = ebones["J_Bip_C_Head"]
    chain_roots = []
    for cname, p0, p1, p2 in chains:
        b0 = ebones.new(f"J_Sec_{cname}_00")
        b0.head = p0
        b0.tail = p1
        b0.parent = head_eb
        b1 = ebones.new(f"J_Sec_{cname}_01")
        b1.head = p1
        b1.tail = p2
        b1.parent = b0
        chain_roots.append((b0.name, b1.name, p0, p1))
    bpy.ops.object.mode_set(mode="OBJECT")

    # Skin hair vertices smoothly between Head (crown) and nearest spring tip joint
    vita_hair.parent = arm
    vita_hair.vertex_groups.clear()
    vg_head = vita_hair.vertex_groups.new(name="J_Bip_C_Head")
    chain_vgs = []
    for b0n, b1n, p0, _ in chain_roots:
        chain_vgs.append((vita_hair.vertex_groups.new(name=b0n), p0))
        vita_hair.vertex_groups.new(name=b1n)

    for v in me.vertices:
        z = v.co.z
        # Above z=1.53 stays 100% rigid on Head; lower hair smoothly sways with nearest chain root
        w_sway = min(max((1.53 - z) / 0.14, 0.0), 0.72)
        if w_sway <= 0.02:
            vg_head.add([v.index], 1.0, "REPLACE")
        else:
            best_vg = min(chain_vgs, key=lambda item: (v.co - item[1]).length)[0]
            vg_head.add([v.index], 1.0 - w_sway, "REPLACE")
            best_vg.add([v.index], w_sway, "REPLACE")

    mod = vita_hair.modifiers.new(name="Armature", type="ARMATURE")
    mod.object = arm

    # Register VRM 1.0 SpringBone chains with head/neck/upperChest colliders
    coll_groups = [cg for cg in ext.spring_bone1.collider_groups if any(k in cg.name for k in ("Head", "Neck", "UpperChest"))]
    for b0n, b1n, _, _ in chain_roots:
        sp = ext.spring_bone1.springs.add()
        sp.name = b0n
        j0 = sp.joints.add()
        j0.node.bone_name = b0n
        j0.stiffness = 1.65
        j0.drag_force = 0.48
        j0.gravity_power = 0.18
        j0.hit_radius = 0.028
        j1 = sp.joints.add()
        j1.node.bone_name = b1n
        j1.stiffness = 1.15
        j1.drag_force = 0.55
        j1.gravity_power = 0.22
        j1.hit_radius = 0.022
        for cg in coll_groups:
            ref = sp.collider_groups.add()
            ref.collider_group_uuid = cg.uuid

    return vita_hair


def chest_front_y_at(hoodie_obj: bpy.types.Object, x_t: float, z_t: float) -> float:
    """Samples front (-Y) hoodie/tee surface excluding floating drawstring tubes."""
    me = hoodie_obj.data
    is_drawstring = [False] * len(me.vertices)
    uv_layer = me.uv_layers.active
    if uv_layer is not None:
        uv_data = uv_layer.data
        for poly in me.polygons:
            for li in poly.loop_indices:
                uv = uv_data[li].uv
                v_img = 1.0 - uv.y
                if (0.315 <= uv.x <= 0.370 or 0.630 <= uv.x <= 0.685) and (0.42 <= v_img <= 0.64):
                    is_drawstring[me.loops[li].vertex_index] = True

    pts = np.array([v.co[:] for v in me.vertices if not is_drawstring[v.index]])
    near = pts[(np.abs(pts[:, 0] - x_t) < 0.045) & (np.abs(pts[:, 2] - z_t) < 0.045) & (pts[:, 1] < -0.02)]
    if len(near) == 0:
        return -0.105
    return float(np.percentile(near[:, 1], 12))


def build_id_badge(arm: bpy.types.Object, hoodie_obj: bpy.types.Object) -> bpy.types.Object:
    """Models Navy Lanyard + </> TECH CREATOR Card (toggleable Acc_IdBadge, default visible)."""
    bm = bmesh.new()
    uv_layer = bm.loops.layers.uv.new("UVMap")

    # Sample hoodie front surface (-Y) cleanly without drawstrings so lanyard hugs neckline without side-beak
    y_col = max(chest_front_y_at(hoodie_obj, 0.052, 1.326) - 0.008, -0.088)
    y_sh = chest_front_y_at(hoodie_obj, 0.048, 1.292) - 0.011
    y_mid = chest_front_y_at(hoodie_obj, 0.026, 1.258) - 0.012
    clip_y = chest_front_y_at(hoodie_obj, 0.0, 1.226) - 0.013
    card_y = min(clip_y, chest_front_y_at(hoodie_obj, 0.0, 1.170) - 0.013)

    # Keyframes (x, y, z) routing cleanly above 3D hood behind neck (+Y) over collar to clip at (-Y front)
    loop_pts = [
        Vector((0.0, +0.058, 1.362)),
        Vector((0.048, +0.040, 1.358)),
        Vector((0.056, -0.015, 1.344)),
        Vector((0.052, y_col, 1.326)),
        Vector((0.048, y_sh, 1.292)),
        Vector((0.026, y_mid, 1.258)),
        Vector((0.005, clip_y, 1.226)),
        Vector((-0.005, clip_y, 1.226)),
        Vector((-0.026, y_mid, 1.258)),
        Vector((-0.048, y_sh, 1.292)),
        Vector((-0.052, y_col, 1.326)),
        Vector((-0.056, -0.015, 1.344)),
        Vector((-0.048, +0.040, 1.358)),
    ]

    # Sample flat strap (width=0.011m, thickness=0.002m) along loop_pts using Frenet ribbons
    rings = []
    half_w = 0.0055
    thick = 0.0018
    n_pts = len(loop_pts)
    for i, p in enumerate(loop_pts):
        tang = (loop_pts[(i + 1) % n_pts] - loop_pts[(i - 1) % n_pts]).normalized()
        out_n = Vector((p.x, p.y, 0.35 * (p.z - 1.25))).normalized()
        side = tang.cross(out_n).normalized()
        v0 = bm.verts.new(p - side * half_w + out_n * thick * 0.5)
        v1 = bm.verts.new(p + side * half_w + out_n * thick * 0.5)
        v2 = bm.verts.new(p + side * half_w - out_n * thick * 0.5)
        v3 = bm.verts.new(p - side * half_w - out_n * thick * 0.5)
        rings.append((v0, v1, v2, v3))

    for i in range(n_pts):
        rA = rings[i]
        rB = rings[(i + 1) % n_pts]
        for k in range(4):
            nk = (k + 1) % 4
            f = bm.faces.new((rA[k], rA[nk], rB[nk], rB[k]))
            # Map lanyard faces to left half of id_badge.png (u in [0.05..0.42], v in [0.15..0.85])
            for lp in f.loops:
                lp[uv_layer].uv = (0.08 + 0.30 * (k / 3.0), 0.25 + 0.5 * (i % 2))

    # Build hanging vertical badge card (width=0.054, height=0.084, thickness=0.003) centered so whole card shows in Bust
    cw, ch, ct = 0.027, 0.042, 0.0016
    cz_c = 1.170
    f0 = bm.verts.new((-cw, card_y - ct, cz_c + ch))  # viewer top-left
    f1 = bm.verts.new((+cw, card_y - ct, cz_c + ch))  # viewer top-right
    f2 = bm.verts.new((+cw, card_y - ct, cz_c - ch))  # viewer bottom-right
    f3 = bm.verts.new((-cw, card_y - ct, cz_c - ch))  # viewer bottom-left
    b0 = bm.verts.new((-cw, card_y + ct, cz_c + ch))
    b1 = bm.verts.new((+cw, card_y + ct, cz_c + ch))
    b2 = bm.verts.new((+cw, card_y + ct, cz_c - ch))
    b3 = bm.verts.new((-cw, card_y + ct, cz_c - ch))

    # Map front card facing -Y so </> TECH CREATOR reads left-to-right from viewer camera
    front_face = bm.faces.new((f0, f3, f2, f1))
    front_uvs = [(0.51, 0.99), (0.51, 0.01), (0.99, 0.01), (0.99, 0.99)]
    for lp, uv in zip(front_face.loops, front_uvs):
        lp[uv_layer].uv = uv

    back_face = bm.faces.new((b0, b1, b2, b3))
    for lp in back_face.loops:
        lp[uv_layer].uv = (0.54, 0.50)

    for q in [(f0, f1, b1, b0), (f1, f2, b2, b1), (f2, f3, b3, b2), (f3, f0, b0, b3)]:
        sf = bm.faces.new(q)
        for lp in sf.loops:
            lp[uv_layer].uv = (0.20, 0.05)

    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    me = bpy.data.meshes.new("Acc_IdBadge_Mesh")
    bm.to_mesh(me)
    bm.free()

    mat = make_new_mtoon_material(
        "MAT_IdBadge",
        "id_badge.png",
        lit_rgb=(1.0, 1.0, 1.0),
        shade_rgb=(0.82, 0.85, 0.92),
        alpha_mode="OPAQUE",
        double_sided=True,
        toony=0.90,
        gi_eq=0.50,
        outline_width=0.0009,
        outline_rgb=(0.07, 0.11, 0.22),
    )
    me.materials.append(mat)

    obj = bpy.data.objects.new("Acc_IdBadge", me)
    bpy.context.scene.collection.objects.link(obj)
    obj.parent = arm
    vg_uc = obj.vertex_groups.new(name="J_Bip_C_UpperChest")
    vg_ch = obj.vertex_groups.new(name="J_Bip_C_Chest")
    for v in me.vertices:
        if v.co.z >= 1.24:
            vg_uc.add([v.index], 1.0, "REPLACE")
        else:
            vg_uc.add([v.index], 0.45, "REPLACE")
            vg_ch.add([v.index], 0.55, "REPLACE")
    mod = obj.modifiers.new(name="Armature", type="ARMATURE")
    mod.object = arm
    return obj


def build_santa_hat(arm: bpy.types.Object) -> bpy.types.Object:
    """Models lightweight curved festive red/white Santa hat for optional `Acc_SantaHat` toggle."""
    bm = bmesh.new()
    uv_layer = bm.loops.layers.uv.new("UVMap")

    # White fluffy trim torus around crown with clean clearance above hair
    segs = 16
    ring_segs = 8
    trim_cx, trim_cy, trim_cz = 0.0, 0.002, 1.584
    rx, ry, tube = 0.118, 0.128, 0.022
    grid = []
    for i in range(segs):
        ang = 2.0 * math.pi * i / segs
        cx = trim_cx + rx * math.cos(ang)
        cy = trim_cy + ry * math.sin(ang)
        n_rad = Vector((math.cos(ang), math.sin(ang), 0.0))
        ring_v = []
        for j in range(ring_segs):
            phi = 2.0 * math.pi * j / ring_segs
            p = Vector((cx, cy, trim_cz)) + n_rad * (tube * math.cos(phi)) + Vector((0, 0, tube * math.sin(phi)))
            ring_v.append(bm.verts.new(p))
        grid.append(ring_v)
    for i in range(segs):
        ni = (i + 1) % segs
        for j in range(ring_segs):
            nj = (j + 1) % ring_segs
            f = bm.faces.new((grid[i][j], grid[ni][j], grid[ni][nj], grid[i][nj]))
            for lp in f.loops:
                lp[uv_layer].uv = (0.5, 0.25)  # bottom half of santa_hat.png (white fleece)

    # Red tapered curving cone rising and drooping slightly backward (+Y) and to Character Left (+X)
    cone_rings = []
    spine = [
        (0.000, +0.002, 1.584, 0.112, 0.122),
        (0.008, +0.006, 1.644, 0.090, 0.096),
        (0.032, +0.016, 1.704, 0.056, 0.058),
        (0.072, +0.028, 1.734, 0.028, 0.028),
        (0.115, +0.038, 1.684, 0.009, 0.009),
    ]
    for r_idx, (sx, sy, sz, radx, rady) in enumerate(spine):
        ring_v = []
        for i in range(segs):
            ang = 2.0 * math.pi * i / segs
            v = bm.verts.new((sx + radx * math.cos(ang), sy + rady * math.sin(ang), sz))
            ring_v.append(v)
        cone_rings.append((r_idx, ring_v))
    for r_i in range(len(cone_rings) - 1):
        _, rA = cone_rings[r_i]
        _, rB = cone_rings[r_i + 1]
        vA = 0.55 + 0.42 * (r_i / (len(cone_rings) - 1))
        vB = 0.55 + 0.42 * ((r_i + 1) / (len(cone_rings) - 1))
        for i in range(segs):
            ni = (i + 1) % segs
            f = bm.faces.new((rA[i], rA[ni], rB[ni], rB[i]))
            for lp in f.loops:
                lp[uv_layer].uv = (0.5, vA if lp.vert in rA else vB)

    # Cap both ends of cone so it is a closed 2-manifold shell with consistent outward normals
    bot_cap = bm.faces.new(list(reversed(cone_rings[0][1])))
    for lp in bot_cap.loops:
        lp[uv_layer].uv = (0.5, 0.56)
    top_cap = bm.faces.new(list(cone_rings[-1][1]))
    for lp in top_cap.loops:
        lp[uv_layer].uv = (0.5, 0.96)

    # Fluffy white pom-pom at tip
    pom = bmesh.ops.create_icosphere(bm, subdivisions=1, radius=0.028, matrix=Matrix.Translation((0.120, +0.040, 1.674)))
    for v in pom["verts"]:
        for f in v.link_faces:
            for lp in f.loops:
                lp[uv_layer].uv = (0.5, 0.25)

    # Gentle festive tilt (-5 deg around Y) centered at crown trim
    bmesh.ops.rotate(
        bm,
        verts=bm.verts,
        cent=(0.0, 0.0, trim_cz),
        matrix=Euler((0.0, math.radians(-5.0), 0.0)).to_matrix(),
    )
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    me = bpy.data.meshes.new("Acc_SantaHat_Mesh")
    bm.to_mesh(me)
    bm.free()

    mat = make_new_mtoon_material(
        "MAT_SantaHat",
        "santa_hat.png",
        lit_rgb=(1.0, 1.0, 1.0),
        shade_rgb=(0.90, 0.42, 0.44),
        alpha_mode="OPAQUE",
        toony=0.72,
        shift=-0.10,
        gi_eq=0.60,
        outline_width=0.0011,
        outline_rgb=(0.18, 0.06, 0.08),
    )
    me.materials.append(mat)
    obj = bpy.data.objects.new("Acc_SantaHat", me)
    bpy.context.scene.collection.objects.link(obj)
    obj.parent = arm
    vg = obj.vertex_groups.new(name="J_Bip_C_Head")
    vg.add(list(range(len(me.vertices))), 1.0, "REPLACE")
    mod = obj.modifiers.new(name="Armature", type="ARMATURE")
    mod.object = arm
    return obj


def apply_smooth_anime_face_normals(face_obj: bpy.types.Object):
    """Blends spherical head normals onto Face_00_SKIN without modifying the 41 shape keys."""
    me = face_obj.data
    skin_mats = {i for i, m in enumerate(me.materials) if m and "Face_00_SKIN" in m.name}
    center = Vector((0.0, 0.015, 1.485))
    loop_normals = [None] * len(me.loops)
    for poly in me.polygons:
        is_skin = poly.material_index in skin_mats
        for li in poly.loop_indices:
            vi = me.loops[li].vertex_index
            orig_n = me.vertices[vi].normal.normalized()
            if is_skin:
                sph_n = (me.vertices[vi].co - center).normalized()
                blended = (sph_n * 0.65 + orig_n * 0.35).normalized()
                loop_normals[li] = blended[:]
            else:
                loop_normals[li] = orig_n[:]
    me.normals_split_custom_set(loop_normals)


def write_model3d_yaml():
    yaml_text = """schema: ravatar-3d/v1
vrm: avatar.vrm
thumbnail: thumbnail.png
meta:
  name:
    ko: RS-Homin 3D
    en: RS-Homin 3D
    ja: RS-Homin 3D
    zh: RS-Homin 3D
  intro:
    ko: 레이어드 단발과 로열 블루 오픈 후디, 크림 </> 티, 차콜 테니스 스커트 차림의 풀 3D 테크 크리에이터 VRM 아바타.
    en: Full 3D VRM avatar of RS-Homin with layered espresso short bob, royal blue open hoodie, cream </> tee, and charcoal pleated skirt.
    ja: レイヤーボブとロイヤルブルーのパーカー、クリーム</>T、チャコールプリーツスカートのフル3DテッククリエイターVRMアバター。
    zh: 层次短发搭配皇家蓝开衫连帽卫衣、奶油色</>T恤与炭灰百褶裙的全3D技术创作者VRM虚拟形象。
  generatedBy: blender-5.3-vrm-addon
  sourceKind: cc0-vroid-assembled
  baseMesh: Sendagaya_Shino + Vita + whitehoodie_tpose (CC0-1.0)
blush:
  enabled: true
  color: [1.0, 0.42, 0.46]
  intensity: 0.50
  uvRect: [0.183, 0.635, 0.634, 0.110]
lighting:
  keyAzimuthDeg: 28.0
  keyElevationDeg: 24.0
  keyColor: [1.0, 0.99, 0.97]
  keyIntensity: 0.98
  ambientIntensity: 0.34
  outlineWidthScale: 1.0
camera:
  framing: bust
  fovDeg: 25.0
  yawDeg: 0.0
  pitchDeg: 3.0
  targetOffset: [0.0, 0.01, 0.0]
parts:
  - id: Hair_RS_Homin
    nodes: [Hair_RS_Homin]
    role: hair
    optional: false
    label:
      ko: 레이어드 단발
      en: Layered bob hair
      ja: レイヤーボブ
      zh: 层次短发
  - id: Acc_IdBadge
    nodes: [Acc_IdBadge]
    role: accessory_body
    optional: false
    label:
      ko: 사원증
      en: ID badge
      ja: 社員証
      zh: 工牌
  - id: Acc_SantaHat
    nodes: [Acc_SantaHat]
    role: accessory_head
    optional: true
    label:
      ko: 산타 모자
      en: Santa hat
      ja: サンタ帽
      zh: 圣诞帽
"""
    OUT_DIR.mkdir(parents=True, exist_ok=True)
    (OUT_DIR / "model3d.yaml").write_text(yaml_text, encoding="utf-8")


def main():
    clear_scene()
    bpy.ops.import_scene.vrm(filepath=str(CC0_DIR / "Sendagaya_Shino.vrm"))

    arm = bpy.data.objects["Armature"]
    body = bpy.data.objects["Body"]
    face = bpy.data.objects["Face"]

    # Convert to VRM 1.0 cleanly (preserves 55 humanoid bones, 41 face shape keys, expressions, colliders)
    ext = arm.data.vrm_addon_extension
    ext.spec_version = "1.0"

    # Clone full-arm Body_00_SKIN donor BEFORE trim_shino_body deletes upper-arm skin
    donor = body.copy()
    donor.data = body.data.copy()
    bpy.context.scene.collection.objects.link(donor)
    bm_d = bmesh.new()
    bm_d.from_mesh(donor.data)
    skin_keep_idx = {i for i, m in enumerate(donor.data.materials) if m and "Body_00_SKIN" in m.name}
    del_non_skin = [f for f in bm_d.faces if f.material_index not in skin_keep_idx]
    if del_non_skin:
        bmesh.ops.delete(bm_d, geom=del_non_skin, context="FACES")
    bm_d.to_mesh(donor.data)
    bm_d.free()
    for vg in list(donor.vertex_groups):
        if vg.name.startswith("J_Sec_"):
            donor.vertex_groups.remove(vg)

    trim_shino_body(body)

    # Build outfit & hair & accessories
    hoodie = build_hoodie_from_cc0(arm, donor)
    bpy.data.objects.remove(donor, do_unlink=True)

    _watch = build_left_smartwatch(arm)
    _hair = build_rs_homin_hair(arm)
    _badge = build_id_badge(arm, hoodie)
    _hat = build_santa_hat(arm)

    # Apply synthesized RS-Homin textures & tuned MToon 1.0 settings across Face & Body
    set_material_mtoon(
        "Face_00_SKIN",
        "face_skin.png",
        shade_rgb=(0.94, 0.85, 0.84),
        alpha_mode="OPAQUE",
        toony=0.78,
        shift=-0.12,
        gi_eq=0.55,
        outline_width=0.0010,
        outline_rgb=(0.24, 0.14, 0.12),
    )
    set_material_mtoon(
        "Body_00_SKIN",
        "body_skin.png",
        shade_rgb=(0.94, 0.85, 0.84),
        alpha_mode="OPAQUE",
        toony=0.78,
        shift=-0.12,
        gi_eq=0.55,
        outline_width=0.0010,
        outline_rgb=(0.24, 0.14, 0.12),
    )
    set_material_mtoon(
        "EyeIris",
        "eye_iris.png",
        shade_rgb=(0.96, 0.94, 0.94),
        alpha_mode="OPAQUE",
        toony=0.5,
        gi_eq=0.85,
        outline_width=0.0,
    )
    set_material_mtoon(
        "EyeWhite",
        "eye_white.png",
        shade_rgb=(0.96, 0.95, 0.97),
        alpha_mode="OPAQUE",
        toony=0.6,
        gi_eq=0.85,
        outline_width=0.0,
    )
    set_material_mtoon(
        "EyeHighlight",
        "eye_highlight.png",
        shade_rgb=(1.0, 1.0, 1.0),
        alpha_mode="BLEND",
        toony=0.0,
        gi_eq=1.0,
        outline_width=0.0,
    )
    set_material_mtoon(
        "FaceEyeline",
        "face_eyeline.png",
        shade_rgb=(0.88, 0.84, 0.84),
        alpha_mode="BLEND",
        toony=0.8,
        gi_eq=0.7,
        outline_width=0.0,
    )
    set_material_mtoon(
        "FaceEyelash",
        "face_eyelash.png",
        shade_rgb=(0.88, 0.84, 0.84),
        alpha_mode="BLEND",
        toony=0.8,
        gi_eq=0.7,
        outline_width=0.0,
    )
    set_material_mtoon(
        "FaceBrow",
        "face_brow.png",
        shade_rgb=(0.88, 0.84, 0.84),
        alpha_mode="BLEND",
        toony=0.8,
        gi_eq=0.7,
        outline_width=0.0,
    )
    set_material_mtoon(
        "FaceMouth",
        "face_mouth.png",
        shade_rgb=(0.88, 0.80, 0.80),
        alpha_mode="MASK",
        alpha_cutoff=0.45,
        toony=0.85,
        gi_eq=0.55,
        outline_width=0.0,
    )
    set_material_mtoon(
        "EyeExtra",
        None,
        lit_rgb=(1.0, 1.0, 1.0),
        shade_rgb=(0.95, 0.95, 0.95),
        alpha_mode="BLEND",
        outline_width=0.0,
    )
    set_material_mtoon(
        "Bottoms_01_CLOTH",
        "bottoms_skirt.png",
        shade_rgb=(0.74, 0.76, 0.82),
        alpha_mode="OPAQUE",
        double_sided=True,
        toony=0.86,
        shift=-0.06,
        gi_eq=0.35,
        outline_width=0.0011,
        outline_rgb=(0.06, 0.07, 0.10),
    )
    set_material_mtoon(
        "Shoes_01_CLOTH",
        "shoes_sneakers.png",
        shade_rgb=(0.74, 0.78, 0.86),
        alpha_mode="OPAQUE",
        toony=0.86,
        gi_eq=0.35,
        outline_width=0.0011,
        outline_rgb=(0.06, 0.08, 0.14),
    )
    set_material_mtoon(
        "HairBack_00_HAIR",
        "hair_scalp.png",
        shade_rgb=(0.74, 0.66, 0.64),
        alpha_mode="OPAQUE",
        toony=0.85,
        gi_eq=0.35,
        outline_width=0.0010,
        outline_rgb=(0.11, 0.07, 0.06),
    )

    # Smooth anime face normals (preserves all 41 shape keys!)
    apply_smooth_anime_face_normals(face)

    # Populate VRM 1.0 metadata cleanly
    meta1 = ext.vrm1.meta
    meta1.vrm_name = "RS-Homin 3D"
    meta1.version = "1.0"
    meta1.copyright_information = "CC0 1.0 Universal (Ravatar)"
    meta1.other_license_url = "https://creativecommons.org/publicdomain/zero/1.0/"
    meta1.authors.clear()
    a0 = meta1.authors.add()
    a0.value = "Ravatar"
    meta1.avatar_permission = "everyone"
    meta1.allow_excessively_violent_usage = False
    meta1.allow_excessively_sexual_usage = False
    meta1.commercial_usage = "personalProfit"
    meta1.credit_notation = "unnecessary"
    meta1.allow_redistribution = True
    meta1.modification = "allowModificationRedistribution"
    if hasattr(meta1, "thumbnail_image"):
        meta1.thumbnail_image = None

    for im in list(bpy.data.images):
        if im.users == 0:
            bpy.data.images.remove(im)

    RAW_VRM.parent.mkdir(parents=True, exist_ok=True)
    bpy.context.view_layer.objects.active = arm
    res = bpy.ops.export_scene.vrm(
        filepath=str(RAW_VRM),
        export_invisibles=True,
        export_try_sparse_sk=True,
        ignore_warning=True,
    )
    print("Blender export_scene.vrm result:", res, "raw bytes:", RAW_VRM.stat().st_size)
    write_model3d_yaml()


if __name__ == "__main__":
    main()
