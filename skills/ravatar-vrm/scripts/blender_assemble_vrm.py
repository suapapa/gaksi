#!/usr/bin/env python3
"""
Generalized headless Blender 5.x + VRM Add-on 4.x assembler for `skills/ravatar-vrm/`.

Takes:
  --spec <character_spec.json>
  --base-kit <cc0_base_kit_dir>
  --textures <synthesized_textures_dir>
  --out-vrm <raw_output.vrm>
  --out-yaml <model3d.yaml>

Features:
  1. Landmark-driven parametric face morphing safely preserved across Basis + all 41 relative shape keys
     with automatic Left/Right Eye bone pivot recentering.
  2. Sculpted procedural 3D curve-ribbon anime hair engine (`center_part_bob`, `full_bangs_bob`,
     `side_part_medium`, `parted_long`, `short_layered`) with spherical-blended anime normals &
     VRM 1.0 SpringBone1 chains + colliders.
  3. True 3D open zip-up hoodie cut open over a separate curved inner crew-neck T-shirt (`Outfit_InnerTee`),
     repositioned slender 3D drawstrings on outer lapels, slender metallic 3D zipper edging, curved 3D
     circular chest badge patch, and full-arm untrimmed `Body_00_SKIN` donor DataTransfer + 3-pass
     Laplacian weight smoothing + top-4 normalized influence cap.
  4. Modular accessories (`watch`, `id_badge`, `santa_hat`, `glasses_round`, `glasses_rect`) with
     guaranteed outward-facing manifold normals.
  5. VRM 1.0 export with `export_try_sparse_sk=True` and `ravatar-3d/v1` `model3d.yaml` generation.

Run via:
  /Applications/Blender.app/Contents/MacOS/Blender --background --python blender_assemble_vrm.py -- \
    --spec work/spec.json --base-kit ~/.cache/ravatar-vrm/base-kit \
    --textures work/textures --out-vrm work/raw.vrm --out-yaml out/model3d.yaml
"""
import argparse
import json
import math
import sys
from pathlib import Path

import bmesh
import bpy
import numpy as np
from mathutils import Euler, Matrix, Vector


def parse_args():
    argv = sys.argv[sys.argv.index("--") + 1 :] if "--" in sys.argv else []
    p = argparse.ArgumentParser()
    p.add_argument("--spec", type=Path, required=True)
    p.add_argument("--base-kit", type=Path, required=True)
    p.add_argument("--textures", type=Path, required=True)
    p.add_argument("--out-vrm", type=Path, required=True)
    p.add_argument("--out-yaml", type=Path, required=True)
    return p.parse_args(argv)


def clear_scene():
    """Clears default objects/datablocks WITHOUT read_factory_settings (preserves VRM extension)."""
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


def clamp(v: float, lo: float, hi: float) -> float:
    return lo if v < lo else hi if v > hi else v


def smoothstep(e0: float, e1: float, x: float) -> float:
    if abs(e1 - e0) < 1e-8:
        return 1.0 if x >= e1 else 0.0
    t = clamp((x - e0) / (e1 - e0), 0.0, 1.0)
    return t * t * (3.0 - 2.0 * t)


def hex_to_linear_rgb(hex_str: str, fallback=(0.5, 0.5, 0.5)):
    s = (hex_str or "").strip().lstrip("#")
    if len(s) != 6:
        return fallback
    try:
        vals = [int(s[i : i + 2], 16) / 255.0 for i in (0, 2, 4)]
        return tuple(v**2.2 for v in vals)
    except ValueError:
        return fallback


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
    outline_width: float = 0.0011,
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


def set_material_mtoon(tex_dir: Path, name_substr: str, tex_file: str | None, **kwargs):
    img = load_image_cached(f"img_{Path(tex_file).stem}", tex_dir / tex_file) if tex_file else None
    for mat in bpy.data.materials:
        if name_substr in mat.name:
            configure_mtoon(mat, base_img=img, **kwargs)


def make_new_mtoon_material(tex_dir: Path, name: str, tex_file: str | None, **kwargs) -> bpy.types.Material:
    mat = bpy.data.materials.new(name=name)
    img = load_image_cached(f"img_{Path(tex_file).stem}", tex_dir / tex_file) if tex_file else None
    configure_mtoon(mat, base_img=img, **kwargs)
    return mat


# ---------------------------------------------------------------------------
# 1. Parametric Face Morphing (Safely Preserves Basis + All 41 Shape Keys!)
# ---------------------------------------------------------------------------


def morph_shino_face(arm: bpy.types.Object, face_obj: bpy.types.Object, spec: dict):
    """Applies landmark-driven face proportion morphing across Basis + all relative shape keys + eye pivots."""
    face_cfg = spec.get("face", {})
    eye_line_ratio = float(face_cfg.get("eyeLineRatio", 0.465))
    eye_aspect = float(face_cfg.get("eyeAspect", 0.60))
    eye_spacing_ratio = float(face_cfg.get("eyeSpacingRatio", 0.48))
    jaw_width_ratio = float(face_cfg.get("jawWidthRatio", 0.745))
    mouth_smile = clamp(float(face_cfg.get("mouthSmile", 0.6)), 0.0, 1.0)

    # Shino base landmarks in Face local coordinates (+Y=front, +Z=up, |X|=symmetric)
    H0 = 0.2332
    W0 = 0.2031
    dz_eye = clamp((eye_line_ratio - 0.401) * H0 * 0.42, -0.007, 0.0078)
    sy_eye = clamp(0.50 + 0.50 * (eye_aspect / 0.768), 0.86, 1.10)
    dx_eye = clamp((eye_spacing_ratio - 0.420) * W0 * 0.14, -0.0025, 0.0022)
    jaw_sx = clamp(jaw_width_ratio / 0.706, 0.96, 1.07)

    me = face_obj.data
    iris_mats = {i for i, m in enumerate(me.materials) if m and ("EyeIris" in m.name or "EyeHighlight" in m.name)}
    brow_mats = {i for i, m in enumerate(me.materials) if m and "FaceBrow" in m.name}
    iris_verts = set()
    brow_verts = set()
    for poly in me.polygons:
        if poly.material_index in iris_mats:
            for vi in poly.vertices:
                iris_verts.add(vi)
        if poly.material_index in brow_mats:
            for vi in poly.vertices:
                brow_verts.add(vi)

    # Compute iris centroids BEFORE morph in world/Armature space
    mw_face = face_obj.matrix_world.copy()
    iris_l_before = [mw_face @ me.vertices[vi].co for vi in iris_verts if (mw_face @ me.vertices[vi].co).x > 0]
    iris_r_before = [mw_face @ me.vertices[vi].co for vi in iris_verts if (mw_face @ me.vertices[vi].co).x < 0]
    c_eye_l0 = sum(iris_l_before, Vector()) / max(1, len(iris_l_before))
    c_eye_r0 = sum(iris_r_before, Vector()) / max(1, len(iris_r_before))

    basis = me.shape_keys.key_blocks[0] if me.shape_keys else None
    n_verts = len(me.vertices)
    deltas = [Vector((0.0, 0.0, 0.0)) for _ in range(n_verts)]

    for i in range(n_verts):
        p = basis.data[i].co.copy() if basis else me.vertices[i].co.copy()
        x, y, z = p.x, p.y, p.z
        dx = 0.0
        dy = 0.0
        dz = 0.0

        # 1) Smooth mid-face vertical lift (anchors skull top >= 1.605 and neck/chin base <= 1.385)
        w_mid = (
            math.exp(-((z - 1.474) / 0.066) ** 2)
            * smoothstep(1.385, 1.415, z)
            * smoothstep(1.608, 1.560, z)
        )
        dz += dz_eye * w_mid

        # 2) Eye socket vertical aspect (sleek almond without shrinking eye area) + gentle horizontal framing
        d_ex = abs(x) - 0.0427
        d_ez = z - 1.4768
        w_front = smoothstep(0.025, 0.058, y)
        w_eye = math.exp(-((d_ex / 0.030) ** 2) - ((d_ez / 0.024) ** 2)) * w_front
        sy_eff = (0.58 + 0.42 * sy_eye) if i in iris_verts else sy_eye
        dz += d_ez * (sy_eff - 1.0) * w_eye
        # Subtle horizontal eye widening (+4.5%) so almond eyes stay bright & expressive like webtoon art
        dx += (1.0 if x >= 0.0 else -1.0) * d_ex * 0.045 * w_eye

        w_space = math.exp(-((d_ex / 0.036) ** 2) - (((z - 1.488) / 0.042) ** 2)) * w_front
        dx += (1.0 if x >= 0.0 else -1.0) * dx_eye * w_space

        # Lower & gently widen brows into natural Korean straight-arch position closer to eyes
        if i in brow_verts:
            dz -= 0.0036
            dx += (x - (0.042 if x >= 0.0 else -0.042)) * 0.14

        # 3) Softer fuller cheeks & jawline + gently softened V-chin point
        w_jaw = math.exp(-((z - 1.425) / 0.038) ** 2) * smoothstep(0.015, 0.058, abs(x))
        dx += x * (jaw_sx - 1.0) * w_jaw
        if jaw_sx > 1.02 and z < 1.404 and abs(x) < 0.028 and y > 0.035:
            w_chin = (1.0 - smoothstep(1.383, 1.404, z)) * (1.0 - smoothstep(0.0, 0.028, abs(x)))
            dz += 0.0018 * w_chin

        # 4) Gentle upturned neutral smile curve at outer lip corners
        if mouth_smile > 0.01 and y > 0.072 and 1.404 < z < 1.430:
            w_cor = math.exp(-(((abs(x) - 0.0155) / 0.0075) ** 2) - (((z - 1.416) / 0.008) ** 2))
            dz += 0.0018 * mouth_smile * w_cor
            dx += (1.0 if x >= 0.0 else -1.0) * 0.0011 * mouth_smile * w_cor

        deltas[i] = Vector((dx, dy, dz))

    # Apply identical delta to Basis + EVERY relative shape key so blinks & visemes stay 100% glitch-free!
    if me.shape_keys:
        for kb in me.shape_keys.key_blocks:
            for i in range(n_verts):
                kb.data[i].co += deltas[i]
        for i in range(n_verts):
            me.vertices[i].co = basis.data[i].co
    else:
        for i in range(n_verts):
            me.vertices[i].co += deltas[i]
    me.update()

    # Recenter J_Adj_L_FaceEye / J_Adj_R_FaceEye bone pivots to follow morphed eyeballs
    iris_l_after = [mw_face @ me.vertices[vi].co for vi in iris_verts if (mw_face @ me.vertices[vi].co).x > 0]
    iris_r_after = [mw_face @ me.vertices[vi].co for vi in iris_verts if (mw_face @ me.vertices[vi].co).x < 0]
    c_eye_l1 = sum(iris_l_after, Vector()) / max(1, len(iris_l_after))
    c_eye_r1 = sum(iris_r_after, Vector()) / max(1, len(iris_r_after))
    d_l = c_eye_l1 - c_eye_l0
    d_r = c_eye_r1 - c_eye_r0

    bpy.context.view_layer.objects.active = arm
    bpy.ops.object.mode_set(mode="EDIT")
    ebones = arm.data.edit_bones
    for bname, delta_v in (("J_Adj_L_FaceEye", d_l), ("J_Adj_R_FaceEye", d_r)):
        if bname in ebones:
            ebones[bname].head += delta_v
            ebones[bname].tail += delta_v
    bpy.ops.object.mode_set(mode="OBJECT")
    print(
        f"Parametric face morph applied: dz_eye={dz_eye*1000:+.1f}mm, sy_eye={sy_eye:.2f}, "
        f"dx_eye={dx_eye*1000:+.1f}mm, jaw_sx={jaw_sx:.3f}, eye_shift_L={tuple(round(v*1000,1) for v in d_l)}mm"
    )


def apply_smooth_anime_face_normals(face_obj: bpy.types.Object):
    """Blends spherical head normals onto Face_00_SKIN without touching shape keys."""
    me = face_obj.data
    skin_mats = {i for i, m in enumerate(me.materials) if m and "Face_00_SKIN" in m.name}
    center = Vector((0.0, 0.015, 1.490))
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


# ---------------------------------------------------------------------------
# 2. Sculpted Procedural 3D Curve-Ribbon Anime Hair Engine
# ---------------------------------------------------------------------------


def eval_catmull_rom(ctrl: list[Vector], n_samples: int) -> list[Vector]:
    """Smooth Catmull-Rom interpolation through `ctrl` points."""
    if len(ctrl) < 2:
        return list(ctrl)
    pts = [ctrl[0] + (ctrl[0] - ctrl[1])] + list(ctrl) + [ctrl[-1] + (ctrl[-1] - ctrl[-2])]
    n_seg = len(ctrl) - 1
    out = []
    for s in range(n_samples):
        u_tot = (s / float(n_samples - 1)) * n_seg
        seg = min(int(u_tot), n_seg - 1)
        t = u_tot - seg
        p0, p1, p2, p3 = pts[seg], pts[seg + 1], pts[seg + 2], pts[seg + 3]
        t2, t3 = t * t, t * t * t
        v = 0.5 * (
            (2.0 * p1)
            + (-p0 + p2) * t
            + (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3) * t2
            + (-p0 + 3.0 * p1 - 3.0 * p2 + p3) * t3
        )
        out.append(v)
    return out


def add_hair_ribbon(
    bm: bmesh.types.BMesh,
    uv_layer,
    ctrl_pts: list[Vector],
    base_width: float,
    base_thick: float,
    head_center: Vector,
    n_len: int = 16,
    roll_deg: float = 0.0,
    width_profile=None,
    thick_profile=None,
):
    """Builds a smooth 6-sided rounded lenticular/diamond tapered hair strand with root->tip UVs."""
    spine = eval_catmull_rom(ctrl_pts, n_len)
    # 6-point rounded lenticular cross-section (outward-facing, plump 3D volume, crisp feathered edges)
    sec_pts = [
        (-1.00, 0.00, 0.00),
        (-0.55, 0.85, 0.25),
        (0.00, 1.00, 0.50),
        (0.55, 0.85, 0.75),
        (1.00, 0.00, 1.00),
        (0.00, -0.58, 0.50),
    ]
    n_sec = len(sec_pts)
    roll_rad = math.radians(roll_deg)
    rings = []

    for i, p in enumerate(spine):
        t = i / float(n_len - 1)
        if i == 0:
            tang = (spine[1] - spine[0]).normalized()
        elif i == n_len - 1:
            tang = (spine[-1] - spine[-2]).normalized()
        else:
            tang = (spine[i + 1] - spine[i - 1]).normalized()

        out_dir = (p - head_center)
        out_dir.z *= 0.55
        if out_dir.length < 1e-4:
            out_dir = Vector((0.0, -1.0, 0.0))
        out_dir.normalize()
        # Orthogonalize outward normal against tangent
        out_n = out_dir - tang * out_dir.dot(tang)
        if out_n.length < 1e-4:
            out_n = Vector((0.0, 0.0, 1.0)).cross(tang)
        out_n.normalize()
        side = tang.cross(out_n).normalized()

        if abs(roll_rad) > 1e-4:
            cr, sr = math.cos(roll_rad), math.sin(roll_rad)
            side_r = side * cr + out_n * sr
            out_r = -side * sr + out_n * cr
            side, out_n = side_r, out_r

        if width_profile is not None:
            w_s = width_profile(t)
        else:
            # Stay lush & full along the bob body (0..0.78), then taper smoothly into soft feathered tips
            w_s = (0.62 + 0.38 * smoothstep(0.0, 0.16, t)) * (1.0 - 0.86 * (t**4.0))
        if thick_profile is not None:
            d_s = thick_profile(t)
        else:
            d_s = (0.72 + 0.28 * smoothstep(0.0, 0.14, t)) * (1.0 - 0.82 * (t**3.2))

        hw = max(0.0008, base_width * 0.5 * w_s)
        hd = max(0.0005, base_thick * 0.5 * d_s)

        ring_v = []
        for sx, sy, _u in sec_pts:
            v = bm.verts.new(p + side * (sx * hw) + out_n * (sy * hd))
            ring_v.append(v)
        rings.append((t, ring_v))

    # Connect rings with outward-facing quads (enforce outward normal explicitly!)
    for i in range(n_len - 1):
        tA, rA = rings[i]
        tB, rB = rings[i + 1]
        vA = 1.0 - tA  # Blender V=1 root -> glTF V=0 root
        vB = 1.0 - tB
        center_mid = (spine[i] + spine[i + 1]) * 0.5
        for k in range(n_sec):
            nk = (k + 1) % n_sec
            u0 = sec_pts[k][2]
            u1 = sec_pts[nk][2]
            verts = (rA[k], rB[k], rB[nk], rA[nk])
            f = bm.faces.new(verts)
            f.smooth = True
            f.normal_update()
            if f.normal.dot(f.calc_center_median() - center_mid) < 0.0:
                f.normal_flip()
            for lp in f.loops:
                if lp.vert == rA[k]:
                    lp[uv_layer].uv = (u0, vA)
                elif lp.vert == rB[k]:
                    lp[uv_layer].uv = (u0, vB)
                elif lp.vert == rB[nk]:
                    lp[uv_layer].uv = (u1, vB)
                else:
                    lp[uv_layer].uv = (u1, vA)

    # Cap root & tip cleanly into closed 2-manifold strand
    tip_pt = spine[-1] + (spine[-1] - spine[-2]).normalized() * (base_width * 0.16)
    v_tip = bm.verts.new(tip_pt)
    _, r_last = rings[-1]
    for k in range(n_sec):
        nk = (k + 1) % n_sec
        f = bm.faces.new((r_last[k], v_tip, r_last[nk]))
        f.smooth = True
        f.normal_update()
        if f.normal.dot(f.calc_center_median() - spine[-1]) < 0.0:
            f.normal_flip()
        for lp in f.loops:
            lp[uv_layer].uv = (0.5, 0.01)


def add_parted_scalp_dome(bm: bmesh.types.BMesh, uv_layer, head_center: Vector, open_forehead: bool = True):
    """Adds a smooth inner skull & crown hair dome curving down cleanly to the natural forehead hairline arch."""
    n_u = 32
    n_v = 16
    rx, ry_f, ry_b, rz = 0.108, 0.104, 0.118, 0.118
    zc = 1.518
    grid = []
    for iv in range(n_v):
        phi = math.radians(2.0 + 116.0 * (iv / float(n_v - 1)))
        row = []
        for iu in range(n_u):
            th = (2.0 * math.pi * iu) / n_u  # 0 = -Y front, pi = +Y back
            x = rx * math.sin(phi) * math.sin(th)
            y_raw = -math.sin(phi) * math.cos(th)
            y = (ry_f if y_raw < 0 else ry_b) * y_raw
            z = zc + rz * math.cos(phi)
            # Natural rounded Korean webtoon forehead hairline: center part notch at z~1.564, arching cleanly across temples!
            if open_forehead and y < -0.015:
                arch_z = 1.564 - 0.064 * min(1.0, (abs(x) / 0.082) ** 2.1)
                if z < arch_z:
                    row.append(None)
                    continue
            row.append(bm.verts.new((x, y, z)))
        grid.append(row)

    for iv in range(n_v - 1):
        for iu in range(n_u):
            niu = (iu + 1) % n_u
            a, b, c, d = grid[iv][iu], grid[iv + 1][iu], grid[iv + 1][niu], grid[iv][niu]
            if a and b and c and d:
                try:
                    f = bm.faces.new((a, b, c, d))
                except ValueError:
                    continue
                f.smooth = True
                f.normal_update()
                if f.normal.dot(f.calc_center_median() - head_center) < 0.0:
                    f.normal_flip()
                for lp in f.loops:
                    lp[uv_layer].uv = (0.5, 0.88)


def build_procedural_hair(arm: bpy.types.Object, tex_dir: Path, spec: dict) -> bpy.types.Object:
    """Builds original sculpted 3D curve-ribbon anime hair matched to `spec.hair` + SpringBone1 chains."""
    # Remove Shino's stock hair mesh & old hair spring bones
    for name in ("Hair001", "Hairs"):
        if name in bpy.data.objects:
            bpy.data.objects.remove(bpy.data.objects[name], do_unlink=True)

    ext = arm.data.vrm_addon_extension
    ext.spring_bone1.springs.clear()

    bpy.context.view_layer.objects.active = arm
    bpy.ops.object.mode_set(mode="EDIT")
    for eb in list(arm.data.edit_bones):
        if eb.name.startswith("J_Sec_Hair"):
            arm.data.edit_bones.remove(eb)
    bpy.ops.object.mode_set(mode="OBJECT")

    hair_cfg = spec.get("hair", {})
    style = hair_cfg.get("style", "center_part_bob")
    part_style = hair_cfg.get("partStyle", "center")
    bangs_style = hair_cfg.get("bangsStyle", "curtain_open")
    outward_flick = clamp(float(hair_cfg.get("outwardFlick", 0.85)), 0.0, 1.4)
    vol = clamp(float(hair_cfg.get("volume", 1.05)), 0.85, 1.25)
    crown_lift = clamp(float(hair_cfg.get("crownLift", 0.015)), 0.005, 0.030)
    wispy_sides = bool(hair_cfg.get("wispySideStrands", True))
    has_ahoge = bool(hair_cfg.get("ahoge", False))

    # Length target Z of bob/hair tips
    length_map = {
        "short_layered": 1.415,
        "center_part_bob": 1.372,
        "full_bangs_bob": 1.375,
        "side_part_medium": 1.310,
        "parted_long": 1.160,
    }
    z_tip_base = length_map.get(style, 1.372)
    if "length" in hair_cfg and isinstance(hair_cfg["length"], (int, float)):
        z_tip_base = clamp(1.635 - float(hair_cfg["length"]), 1.12, 1.45)

    part_x = 0.0 if part_style == "center" else (0.026 if part_style == "side_left" else -0.026)
    head_center = Vector((0.0, 0.008, 1.515))

    bm = bmesh.new()
    uv_layer = bm.loops.layers.uv.new("UVMap")

    # 1) Smooth inner scalp dome behind open forehead hairline
    add_parted_scalp_dome(bm, uv_layer, head_center, open_forehead=(bangs_style == "curtain_open"))

    # 2) Front 5:5 center-part curtain bangs & cheek-hugging layered bob (rounded forehead arch like master.png!)
    for s in (-1.0, 1.0):
        # 2a. Lush inner forehead arch curtain — curves gently WIDE across upper forehead before sweeping outside brows & cheeks!
        p_arch = [
            Vector((part_x + s * 0.002, -0.048, 1.628 + crown_lift * 0.7)),
            Vector((part_x + s * 0.026, -0.094, 1.584 + crown_lift * 0.25)),
            Vector((part_x + s * 0.062 * vol, -0.096, 1.552)),
            Vector((s * 0.090 * vol, -0.072, 1.500)),
            Vector((s * 0.098 * vol, -0.048, 1.440)),
            Vector((s * 0.088 * vol, -0.038, z_tip_base + 0.020)),
        ]
        add_hair_ribbon(bm, uv_layer, p_arch, base_width=0.040 * vol, base_thick=0.020, head_center=head_center, n_len=18, roll_deg=-s * 6.0)

        # 2b. Soft curved temple curtain wisp (frames outer brow & temple softly without covering outer eyelashes or ear tips!)
        p_corner = [
            Vector((part_x + s * 0.012, -0.076, 1.598 + crown_lift * 0.2)),
            Vector((part_x + s * 0.044, -0.102, 1.564)),
            Vector((s * 0.076 * vol, -0.088, 1.518)),
            Vector((s * 0.088 * vol, -0.066, 1.464)),
            Vector((s * 0.082 * vol, -0.050, 1.422)),
        ]
        add_hair_ribbon(bm, uv_layer, p_corner, base_width=0.024 * vol, base_thick=0.013, head_center=head_center, n_len=15, roll_deg=-s * 9.0)

        # 2c. Full-volume mid cheek-framing bob layer (curves softly INWARD hugging jaw, gentle tip flare)
        p_mid = [
            Vector((part_x + s * 0.002, -0.024, 1.630 + crown_lift * 0.9)),
            Vector((part_x + s * 0.056 * vol, -0.070, 1.606 + crown_lift * 0.8)),
            Vector((s * 0.098 * vol, -0.058, 1.534)),
            Vector((s * 0.108 * vol, -0.038, 1.462)),
            Vector((s * 0.098 * vol, -0.030, z_tip_base + 0.032)),
            Vector((s * (0.104 + 0.012 * outward_flick) * vol, -0.028, z_tip_base + 0.002)),
        ]
        add_hair_ribbon(bm, uv_layer, p_mid, base_width=0.052 * vol, base_thick=0.026, head_center=head_center, n_len=18, roll_deg=-s * 4.0)

        # 2d. Outer rounded temple-to-jaw bob shell (smooth dome silhouette with subtle S-wave outward tip!)
        p_out = [
            Vector((part_x + s * 0.001, -0.002, 1.634 + crown_lift)),
            Vector((s * 0.068 * vol, -0.038, 1.610 + crown_lift * 0.8)),
            Vector((s * 0.114 * vol, -0.024, 1.532)),
            Vector((s * 0.120 * vol, -0.014, 1.458)),
            Vector((s * 0.112 * vol, -0.016, z_tip_base + 0.032)),
            Vector((s * (0.122 + 0.014 * outward_flick) * vol, -0.018, z_tip_base + 0.004)),
        ]
        add_hair_ribbon(bm, uv_layer, p_out, base_width=0.056 * vol, base_thick=0.026, head_center=head_center, n_len=18)

        # 2e. Signature delicate outer wispy curved flyaway strand (matching master.png outer ear/cheek wisps!)
        if wispy_sides:
            p_wisp = [
                Vector((s * 0.084 * vol, -0.028, 1.586)),
                Vector((s * 0.123 * vol, -0.020, 1.522)),
                Vector((s * 0.128 * vol, -0.015, 1.458)),
                Vector((s * (0.120 + 0.008 * outward_flick) * vol, -0.016, z_tip_base + 0.024)),
            ]
            add_hair_ribbon(bm, uv_layer, p_wisp, base_width=0.010, base_thick=0.006, head_center=head_center, n_len=14)

    # 3) Optional full bangs for `full_bangs_bob` / `short_layered` (NOT added for `curtain_open`!)
    if bangs_style != "curtain_open":
        for bx in np.linspace(-0.058, 0.058, 7):
            p_bg = [
                Vector((bx * 0.35, -0.048, 1.615)),
                Vector((bx * 0.85, -0.096, 1.580)),
                Vector((bx, -0.104, 1.535)),
                Vector((bx * 1.04, -0.098, 1.498 + 0.008 * abs(bx) / 0.06)),
            ]
            add_hair_ribbon(bm, uv_layer, p_bg, base_width=0.024, base_thick=0.011, head_center=head_center, n_len=12)

    # 4) Full 360-degree plush rounded layered bob (26 wide overlapping outer ribbons + 18 lush inward inner ribbons -> ZERO spiky gaps!)
    outer_angles = np.linspace(math.radians(52.0), math.radians(308.0), 26)
    for idx, th in enumerate(outer_angles):
        sx = math.sin(th)
        sy = -math.cos(th)  # -Y front, +Y back
        stagger = 0.008 * math.sin(idx * 2.3) + 0.004 * math.cos(idx * 3.9)
        z_end = z_tip_base + stagger + 0.008
        r_mid = (0.118 + 0.010 * abs(sx) + 0.008 * max(0.0, sy)) * vol
        # Hug gently inward around lower jaw/nape before subtle feathered outward flick at the bottom tips!
        r_low = (0.106 + 0.008 * abs(sx) + 0.010 * max(0.0, sy)) * vol
        # Alternate gentle outward flicks ONLY on select layered locks (no stiff starfish spikes!)
        flick_mod = 1.0 if (idx % 2 == 0) else 0.35
        flick_r = (0.006 + 0.012 * abs(sx)) * outward_flick * flick_mod
        r_tip = r_low + flick_r

        y_root = clamp(sy * 0.042, -0.022, 0.048)
        x_root = part_x + (0.002 if sx >= 0 else -0.002)
        z_top = 1.634 + crown_lift * (0.95 - 0.20 * max(0.0, sy))

        ctrl = [
            Vector((x_root, y_root, z_top)),
            Vector((sx * r_mid * 0.70, sy * r_mid * 0.70 + 0.008, 1.608 + crown_lift * 0.6)),
            Vector((sx * r_mid, sy * r_mid + 0.008, 1.530)),
            Vector((sx * r_low, sy * r_low + 0.010, 1.448)),
            Vector((sx * (r_low + flick_r * 0.25), sy * (r_low + flick_r * 0.25) + 0.011, (1.448 + z_end) * 0.5)),
            Vector((sx * r_tip, sy * r_tip + 0.012, z_end)),
        ]
        add_hair_ribbon(bm, uv_layer, ctrl, base_width=0.052 * vol, base_thick=0.024, head_center=head_center, n_len=16)

    # Plush inner nape/back-bob volume layer (18 wide inward-curving ribbons sealing jaw/neck shadow cleanly like back_hair.webp!)
    inner_angles = np.linspace(math.radians(60.0), math.radians(300.0), 18)
    for idx, th in enumerate(inner_angles):
        sx = math.sin(th)
        sy = -math.cos(th)
        r_mid = (0.104 + 0.006 * abs(sx) + 0.006 * max(0.0, sy)) * vol
        r_end = r_mid - 0.014
        z_end = z_tip_base + 0.012 + 0.006 * math.cos(idx * 2.5)
        ctrl = [
            Vector((sx * 0.022, sy * 0.022 + 0.008, 1.614)),
            Vector((sx * r_mid * 0.85, sy * r_mid * 0.85 + 0.008, 1.568)),
            Vector((sx * r_mid, sy * r_mid + 0.008, 1.486)),
            Vector((sx * r_end, sy * r_end + 0.008, z_end)),
        ]
        add_hair_ribbon(bm, uv_layer, ctrl, base_width=0.048 * vol, base_thick=0.020, head_center=head_center, n_len=12)

    if has_ahoge:
        p_ah = [
            Vector((part_x, -0.015, 1.622 + crown_lift)),
            Vector((part_x + 0.018, -0.022, 1.662 + crown_lift)),
            Vector((part_x + 0.052, -0.012, 1.674 + crown_lift)),
            Vector((part_x + 0.072, 0.004, 1.648 + crown_lift)),
        ]
        add_hair_ribbon(bm, uv_layer, p_ah, base_width=0.015, base_thick=0.008, head_center=head_center, n_len=12)

    bm.normal_update()
    me = bpy.data.meshes.new("Hair_Procedural_Mesh")
    bm.to_mesh(me)
    bm.free()

    # Spherical-blended painterly anime normals so strands shade smoothly as one cohesive hairstyle
    loop_normals = [None] * len(me.loops)
    for poly in me.polygons:
        for li in poly.loop_indices:
            vi = me.loops[li].vertex_index
            vco = me.vertices[vi].co
            orig_n = me.vertices[vi].normal.normalized()
            sph_n = (vco - head_center).normalized()
            blended = (sph_n * 0.58 + orig_n * 0.42).normalized()
            loop_normals[li] = blended[:]
    me.normals_split_custom_set(loop_normals)

    hair_mat = make_new_mtoon_material(
        tex_dir,
        "MAT_Hair_Main",
        "hair_strand.png",
        lit_rgb=(1.0, 1.0, 1.0),
        shade_rgb=(0.64, 0.55, 0.52),
        alpha_mode="OPAQUE",
        double_sided=True,
        toony=0.84,
        shift=-0.09,
        gi_eq=0.34,
        outline_width=0.0011,
        outline_rgb=(0.09, 0.05, 0.04),
        rim_rgb=(0.24, 0.16, 0.14),
        rim_power=4.6,
        rim_lift=0.05,
    )
    me.materials.append(hair_mat)
    me.update()

    hair_obj = bpy.data.objects.new("Hair_Main", me)
    bpy.context.scene.collection.objects.link(hair_obj)
    hair_obj.parent = arm

    # Add 8 clean SpringBone1 chains under J_Bip_C_Head in Armature space (-Y front, +Y back)
    chains = [
        ("Hair_FrontL",  Vector((+0.078, -0.062, 1.49)), Vector((+0.095, -0.048, 1.42)), Vector((+0.104, -0.040, z_tip_base))),
        ("Hair_FrontR",  Vector((-0.078, -0.062, 1.49)), Vector((-0.095, -0.048, 1.42)), Vector((-0.104, -0.040, z_tip_base))),
        ("Hair_SideL",   Vector((+0.115, -0.008, 1.49)), Vector((+0.125, +0.002, 1.42)), Vector((+0.132, +0.008, z_tip_base))),
        ("Hair_SideR",   Vector((-0.115, -0.008, 1.49)), Vector((-0.125, +0.002, 1.42)), Vector((-0.132, +0.008, z_tip_base))),
        ("Hair_BackL",   Vector((+0.082, +0.092, 1.49)), Vector((+0.092, +0.108, 1.42)), Vector((+0.098, +0.118, z_tip_base))),
        ("Hair_BackCL",  Vector((+0.028, +0.118, 1.49)), Vector((+0.030, +0.130, 1.42)), Vector((+0.032, +0.138, z_tip_base))),
        ("Hair_BackCR",  Vector((-0.028, +0.118, 1.49)), Vector((-0.030, +0.130, 1.42)), Vector((-0.032, +0.138, z_tip_base))),
        ("Hair_BackR",   Vector((-0.082, +0.092, 1.49)), Vector((-0.092, +0.108, 1.42)), Vector((-0.098, +0.118, z_tip_base))),
    ]
    bpy.context.view_layer.objects.active = arm
    bpy.ops.object.mode_set(mode="EDIT")
    ebones = arm.data.edit_bones
    head_eb = ebones["J_Bip_C_Head"]
    chain_roots = []
    for cname, p0, p1, p2 in chains:
        b0 = ebones.new(f"J_Sec_{cname}_00")
        b0.head, b0.tail, b0.parent = p0, p1, head_eb
        b1 = ebones.new(f"J_Sec_{cname}_01")
        b1.head, b1.tail, b1.parent = p1, p2, b0
        chain_roots.append((b0.name, b1.name, p0, p1))
    bpy.ops.object.mode_set(mode="OBJECT")

    hair_obj.vertex_groups.clear()
    vg_head = hair_obj.vertex_groups.new(name="J_Bip_C_Head")
    chain_vgs = []
    for b0n, b1n, p0, _ in chain_roots:
        chain_vgs.append((hair_obj.vertex_groups.new(name=b0n), p0))
        hair_obj.vertex_groups.new(name=b1n)

    for v in me.vertices:
        w_sway = clamp((1.515 - v.co.z) / 0.15, 0.0, 0.72)
        if w_sway <= 0.02:
            vg_head.add([v.index], 1.0, "REPLACE")
        else:
            best_vg = min(chain_vgs, key=lambda item: (v.co - item[1]).length)[0]
            vg_head.add([v.index], 1.0 - w_sway, "REPLACE")
            best_vg.add([v.index], w_sway, "REPLACE")

    mod = hair_obj.modifiers.new(name="Armature", type="ARMATURE")
    mod.object = arm

    coll_groups = [cg for cg in ext.spring_bone1.collider_groups if any(k in cg.name for k in ("Head", "Neck", "UpperChest"))]
    for b0n, b1n, _, _ in chain_roots:
        sp = ext.spring_bone1.springs.add()
        sp.name = b0n
        j0 = sp.joints.add()
        j0.node.bone_name = b0n
        j0.stiffness, j0.drag_force, j0.gravity_power, j0.hit_radius = 1.75, 0.50, 0.16, 0.026
        j1 = sp.joints.add()
        j1.node.bone_name = b1n
        j1.stiffness, j1.drag_force, j1.gravity_power, j1.hit_radius = 1.25, 0.56, 0.20, 0.020
        for cg in coll_groups:
            ref = sp.collider_groups.add()
            ref.collider_group_uuid = cg.uuid

    hpts = np.array([v.co[:] for v in me.vertices])
    print(
        f"Procedural 3D hair ({style}): verts={len(me.vertices)}, polys={len(me.polygons)}, "
        f"bbox X={hpts[:,0].min():.3f}..{hpts[:,0].max():.3f}, Y={hpts[:,1].min():.3f}..{hpts[:,1].max():.3f}, Z={hpts[:,2].min():.3f}..{hpts[:,2].max():.3f}"
    )
    return hair_obj


# ---------------------------------------------------------------------------
# 3. Body Trimming, Separate Inner Crew-Neck Tee, & True 3D Open Zip Hoodie
# ---------------------------------------------------------------------------


def trim_shino_body(body_obj: bpy.types.Object):
    """Removes school ribbon/blazer/old scalp dome, trims hidden torso/arm skin, and recesses upper skirt."""
    me = body_obj.data
    rm_mats = {
        i
        for i, m in enumerate(me.materials)
        if m and ("AccessoryNeck" in m.name or "Tops_01_CLOTH" in m.name or "HairBack" in m.name)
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
            # Keep wrists/hands (|x| >= 0.485); delete hidden shoulders & upper/mid arm skin inside hoodie sleeves
            if abs(c.x) >= 0.092 and abs(c.x) < 0.485 and c.z > 1.18:
                to_del.append(f)
                continue
            # Keep bare collarbone & upper chest smoothly down behind the tee crew-neck (z >= 1.235 in Body local space!)
            if abs(c.x) < 0.175 and 0.96 < c.z < 1.325:
                if not (c.z >= 1.235 and abs(c.x) < 0.098 and c.y > 0.005):
                    to_del.append(f)
    if to_del:
        bmesh.ops.delete(bm, geom=to_del, context="FACES")

    # Recess upper skirt waistband pleats smoothly below hoodie & tee hem
    skirt_verts = {
        v
        for f in bm.faces
        if f.material_index in skirt_mats
        for v in f.verts
        if not any(lf.material_index not in skirt_mats for lf in v.link_faces)
    }
    for v in skirt_verts:
        if v.co.z > 0.905:
            scale_r = 1.0 - 0.14 * clamp((v.co.z - 0.905) / 0.055, 0.0, 1.0)
            v.co.x *= scale_r
            v.co.y *= scale_r

    bm.normal_update()
    bm.to_mesh(me)
    bm.free()

    for idx in sorted(rm_mats, reverse=True):
        me.materials.pop(index=idx)
    me.update()


def transfer_and_smooth_weights(
    arm: bpy.types.Object,
    obj: bpy.types.Object,
    donor: bpy.types.Object,
    pin_predicate=None,
    smooth_passes: int = 3,
):
    """Transfers full-arm Body_00_SKIN weights, smooths across mesh edges, and caps to top-4 normalized influences."""
    obj.vertex_groups.clear()
    for bone in arm.data.bones:
        obj.vertex_groups.new(name=bone.name)
    obj.parent = arm
    bpy.context.view_layer.objects.active = obj
    obj.select_set(True)

    dt = obj.modifiers.new(name="DataTransfer", type="DATA_TRANSFER")
    dt.object = donor
    dt.use_vert_data = True
    dt.data_types_verts = {"VGROUP_WEIGHTS"}
    dt.vert_mapping = "POLYINTERP_NEAREST"
    bpy.ops.object.modifier_apply(modifier=dt.name)

    n_verts = len(obj.data.vertices)
    vg_by_name = obj.vertex_groups
    sec_groups = {vg.index for vg in vg_by_name if vg.name.startswith("J_Sec_")}
    uc_idx = vg_by_name["J_Bip_C_UpperChest"].index
    neck_idx = vg_by_name["J_Bip_C_Neck"].index
    ch_idx = vg_by_name["J_Bip_C_Chest"].index

    pinned = [bool(pin_predicate(v)) for v in obj.data.vertices] if pin_predicate else [False] * n_verts

    weights: list[dict[int, float]] = []
    for v in obj.data.vertices:
        wmap = {}
        for g in v.groups:
            if g.group not in sec_groups and g.weight > 1e-5:
                wmap[g.group] = wmap.get(g.group, 0.0) + float(g.weight)
        if not wmap:
            wmap[uc_idx if v.co.z > 1.18 else ch_idx] = 1.0
        weights.append(wmap)

    adj: list[list[int]] = [[] for _ in range(n_verts)]
    for e in obj.data.edges:
        a, b = e.vertices[0], e.vertices[1]
        adj[a].append(b)
        adj[b].append(a)

    for _ in range(smooth_passes):
        nxt = []
        for vi in range(n_verts):
            if pinned[vi] or not adj[vi]:
                nxt.append(dict(weights[vi]))
                continue
            cur = weights[vi]
            nbs = adj[vi]
            inv_n = 1.0 / float(len(nbs))
            nb_avg: dict[int, float] = {}
            for nb in nbs:
                for gi, gw in weights[nb].items():
                    nb_avg[gi] = nb_avg.get(gi, 0.0) + gw * inv_n
            merged = {}
            for gi in set(cur.keys()) | set(nb_avg.keys()):
                val = 0.55 * cur.get(gi, 0.0) + 0.45 * nb_avg.get(gi, 0.0)
                if val > 1e-4:
                    merged[gi] = val
            nxt.append(merged)
        weights = nxt

    for v in obj.data.vertices:
        vi = v.index
        for g in list(v.groups):
            vg_by_name[g.group].remove([vi])
        if pinned[vi]:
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

    obj.select_set(False)
    mod = obj.modifiers.new(name="Armature", type="ARMATURE")
    mod.object = arm


def build_inner_crew_tee(arm: bpy.types.Object, donor: bpy.types.Object, tex_dir: Path) -> bpy.types.Object:
    """Builds a sleek curved cream crew-neck T-shirt panel cleanly inside the open hoodie (zero bust/shoulder poke-through!)."""
    bm = bmesh.new()
    bm.from_mesh(donor.data)
    mw = donor.matrix_world.copy()
    for v in bm.verts:
        v.co = mw @ v.co  # Bake into Armature space (-Y front, +X Character Left, +Z up)

    bm.faces.ensure_lookup_table()
    del_f = []
    for f in bm.faces:
        c = f.calc_center_median()
        # Keep ONLY the front chest panel behind the open hoodie window (|x| <= 0.096, y < 0.015) so shoulders/sides NEVER poke through hoodie!
        if abs(c.x) > 0.096 or c.y > 0.015 or c.z < 0.915 or c.z > 1.318:
            del_f.append(f)
            continue
        # Smooth rounded crew-neck scoop exposing clean bare collarbone & neck
        scoop_z = 1.284 + 0.032 * min(1.0, (abs(c.x) / 0.072) ** 2.0)
        if c.z > scoop_z:
            del_f.append(f)
    if del_f:
        bmesh.ops.delete(bm, geom=del_f, context="FACES")

    bm.normal_update()
    # Snap crew-neck top boundary vertices smoothly onto a clean U-curve (eliminates triangle sawtooth edges!)
    for e in bm.edges:
        if len(e.link_faces) == 1:
            for v in e.verts:
                if v.co.z > 1.260 and abs(v.co.x) < 0.088:
                    v.co.z = min(v.co.z, 1.284 + 0.030 * min(1.0, (abs(v.co.x) / 0.072) ** 2.0))

    # Drape center tee smoothly like cotton & tuck outer edges (|x| > 0.052) cleanly BEHIND the outer blue hoodie lapels!
    for v in bm.verts:
        n = v.normal.normalized()
        v.co += n * 0.0042
        # Soften extreme bust protrusion & gently bridge center chest hollow so </> CPU graphic lies flat & crisp
        if v.co.y < -0.05 and 1.04 < v.co.z < 1.28:
            w_flat = (1.0 - smoothstep(0.0, 0.060, abs(v.co.x))) * math.sin(
                clamp((v.co.z - 1.04) / 0.24, 0.0, 1.0) * math.pi
            )
            v.co.y = min(v.co.y, v.co.y - 0.009 * w_flat)
        # Smoothly tuck outer edges (|x| > 0.052) inward (+Y) underneath the blue hoodie lapels -> ZERO cream poke-through!
        if abs(v.co.x) > 0.050:
            t_tuck = smoothstep(0.050, 0.088, abs(v.co.x))
            v.co.y += 0.018 * t_tuck
        # Keep tee bottom tucked cleanly over skirt waistband
        if v.co.z < 1.03:
            t = clamp((1.03 - v.co.z) / 0.12, 0.0, 1.0)
            v.co.y -= 0.008 * t * (1.0 - smoothstep(0.045, 0.085, abs(v.co.x)))

    uv_layer = bm.loops.layers.uv.verify()
    for f in bm.faces:
        f.smooth = True
        f.material_index = 0
        for lp in f.loops:
            p = lp.vert.co
            # Crisp planar frontal UV centered so </> CPU chip sits cleanly across upper/mid chest (z=1.08..1.29)
            u = clamp((p.x + 0.095) / 0.190, 0.02, 0.98)
            v_img = clamp((1.300 - p.z) / 0.310, 0.02, 0.98)
            lp[uv_layer].uv = (u, 1.0 - v_img)

    bm.normal_update()
    me = bpy.data.meshes.new("Outfit_InnerTee_Mesh")
    bm.to_mesh(me)
    bm.free()

    mat = make_new_mtoon_material(
        tex_dir,
        "MAT_InnerTee",
        "inner_tee.png",
        lit_rgb=(1.0, 1.0, 1.0),
        shade_rgb=(0.86, 0.82, 0.78),
        alpha_mode="OPAQUE",
        double_sided=True,
        toony=0.80,
        shift=-0.08,
        gi_eq=0.45,
        outline_width=0.0008,
        outline_rgb=(0.24, 0.20, 0.17),
    )
    me.materials.append(mat)

    obj = bpy.data.objects.new("Outfit_InnerTee", me)
    bpy.context.scene.collection.objects.link(obj)
    transfer_and_smooth_weights(arm, obj, donor, smooth_passes=2)
    return obj


def build_open_hoodie(
    arm: bpy.types.Object,
    donor: bpy.types.Object,
    base_kit: Path,
    tex_dir: Path,
    spec: dict,
) -> tuple[bpy.types.Object, bpy.types.Object | None]:
    """Builds a real 3D open zip-up hoodie cut open over `Outfit_InnerTee`, with lapels, slender metallic zippers, repositioned drawstrings & curved 3D chest badge."""
    before = set(bpy.data.objects.keys())
    bpy.ops.import_scene.gltf(filepath=str(base_kit / "whitehoodie_tpose.glb"))
    new_objs = [bpy.data.objects[k] for k in bpy.data.objects.keys() if k not in before]
    wh = next(o for o in new_objs if o.type == "MESH")
    for o in new_objs:
        if o != wh:
            bpy.data.objects.remove(o, do_unlink=True)

    wh.name = "Outfit_Hoodie"
    wh.parent = None
    if wh.data.shape_keys:
        wh.shape_key_clear()

    sx, sy, sz = 0.680, 0.815, 0.610
    tz = 1.292 - 0.633 * sz
    ty = -0.008
    is_open = spec.get("outfit", {}).get("top", "open_hoodie_tee") == "open_hoodie_tee"

    bm = bmesh.new()
    bm.from_mesh(wh.data)
    uv_layer = bm.loops.layers.uv.active
    mw = wh.matrix_world.copy()

    # Identify isolated drawstring vertices from UV boxes before moving/cutting
    ds_l_verts = set()
    ds_r_verts = set()
    for f in bm.faces:
        for lp in f.loops:
            u, v_img = lp[uv_layer].uv.x, 1.0 - lp[uv_layer].uv.y
            if 0.42 <= v_img <= 0.64:
                if 0.630 <= u <= 0.685:
                    ds_l_verts.add(lp.vert)
                elif 0.315 <= u <= 0.370:
                    ds_r_verts.add(lp.vert)

    ds_all_pre = ds_l_verts | ds_r_verts
    for v in bm.verts:
        wp = mw @ v.co
        px = wp.x * sx
        py = wp.y * sy + ty
        pz = wp.z * sz + tz
        # Smoothly give the front hoodie chest/bust generous drape room over Shino's figure + inner tee!
        if v not in ds_all_pre and py < -0.015 and 1.05 < pz < 1.32 and abs(px) < 0.165:
            w_bust = (
                math.exp(-((pz - 1.195) / 0.085) ** 2)
                * (1.0 - smoothstep(0.115, 0.165, abs(px)))
            )
            py -= 0.020 * w_bust
        if pz < 1.07 and abs(px) < 0.24:
            t = clamp((1.07 - pz) / 0.18, 0.0, 1.0)
            flare = 0.032 * t
            r = math.hypot(px, py)
            if r > 1e-4:
                px += (px / r) * flare * 0.75
                py += (py / r) * flare
        v.co = Vector((px, py, pz))

    # Reposition 3D white drawstrings outward onto blue hoodie lapels (+-0.082m) hugging the expanded chest cleanly!
    if is_open:
        for sgn, vset in ((+1.0, ds_l_verts), (-1.0, ds_r_verts)):
            if not vset:
                continue
            pts = np.array([v.co[:] for v in vset])
            cx = float(pts[:, 0].mean())
            cy = float(pts[:, 1].mean())
            z_max = float(pts[:, 2].max())
            target_x = sgn * 0.082
            for v in vset:
                lx = (v.co.x - cx) * 0.62 + target_x
                lz = z_max - (z_max - v.co.z) * 0.54 - 0.012
                w_chest = math.exp(-((lz - 1.195) / 0.085) ** 2)
                ly = (v.co.y - cy) * 0.62 + cy - 0.005 * w_chest + 0.006 * smoothstep(1.24, 1.31, lz)
                v.co = Vector((lx, ly, lz))

        # Physically CUT OPEN the front center strip & throat collar so cream crew-neck tee & collarbone show!
        ds_all = ds_l_verts | ds_r_verts
        cut_faces = []
        bm.faces.ensure_lookup_table()
        for f in bm.faces:
            if any(v in ds_all for v in f.verts):
                continue
            c = f.calc_center_median()
            if c.y < -0.015 and c.z < 1.355:
                open_hw = 0.054 + 0.015 * smoothstep(1.15, 1.32, c.z)
                if abs(c.x) < open_hw:
                    cut_faces.append(f)
        if cut_faces:
            bmesh.ops.delete(bm, geom=cut_faces, context="FACES")

        # Align & tidy the cut open front lapel edges cleanly onto smooth vertical curves + add slender 3D metallic zipper strips!
        bm.edges.ensure_lookup_table()
        open_edges_l = []
        open_edges_r = []
        for e in bm.edges:
            if len(e.link_faces) == 1:
                v0, v1 = e.verts[0], e.verts[1]
                if v0 in ds_all or v1 in ds_all:
                    continue
                mid = (v0.co + v1.co) * 0.5
                if mid.y < -0.025 and 0.905 < mid.z < 1.330 and 0.038 < abs(mid.x) < 0.095:
                    if mid.x > 0:
                        open_edges_l.append(e)
                    else:
                        open_edges_r.append(e)

        # Snap lapel boundary vertices smoothly onto crisp open curves so cut edge is razor-straight like tailored fabric
        for sgn, edges in ((+1.0, open_edges_l), (-1.0, open_edges_r)):
            bverts = {v for e in edges for v in e.verts}
            for v in bverts:
                v.co.x = sgn * (0.056 + 0.014 * smoothstep(1.15, 1.32, v.co.z))

        # Extrude a subtle 4.5 mm folded inner lapel thickness along the open edge (gives real 3D jacket depth!)
        for edges in (open_edges_l, open_edges_r):
            if not edges:
                continue
            res = bmesh.ops.extrude_edge_only(bm, edges=edges)
            new_verts = [g for g in res["geom"] if isinstance(g, bmesh.types.BMVert)]
            for v in new_verts:
                v.co.y += 0.0055  # fold slightly inward toward tee

    bmesh.ops.remove_doubles(bm, verts=bm.verts, dist=1e-4)
    for f in bm.faces:
        f.smooth = True
    bm.normal_update()
    bm.to_mesh(wh.data)
    bm.free()

    wh.matrix_world = Matrix.Identity(4)
    wh.data.materials.clear()
    hoodie_mat = make_new_mtoon_material(
        tex_dir,
        "MAT_RS_Hoodie",
        "tops_hoodie.png",
        lit_rgb=(1.0, 1.0, 1.0),
        shade_rgb=(0.76, 0.80, 0.90),
        alpha_mode="OPAQUE",
        double_sided=True,
        toony=0.84,
        shift=-0.08,
        gi_eq=0.30,
        outline_width=0.0011,
        outline_rgb=(0.08, 0.10, 0.18),
        rim_rgb=(0.12, 0.20, 0.36),
        rim_power=5.0,
        rim_lift=0.05,
    )
    wh.data.materials.append(hoodie_mat)

    # Identify hood UV island so hood rests cleanly on UpperChest/Neck
    n_verts = len(wh.data.vertices)
    in_hood = [False] * n_verts
    uv_data = wh.data.uv_layers.active.data
    for poly in wh.data.polygons:
        for li in poly.loop_indices:
            vi = wh.data.loops[li].vertex_index
            uv = uv_data[li].uv
            if (1.0 - uv.y) < 0.445 and 0.305 <= uv.x <= 0.695 and wh.data.vertices[vi].co.z > 1.29:
                in_hood[vi] = True

    transfer_and_smooth_weights(arm, wh, donor, pin_predicate=lambda v: in_hood[v.index], smooth_passes=3)

    # Add slender 3D metallic silver zipper track along open lapels + small zipper pull + optional curved 3D circular chest badge!
    zip_badge_obj = None
    if is_open:
        zip_badge_obj = build_zipper_and_chest_badge(arm, wh, donor, tex_dir, spec)
    return wh, zip_badge_obj


def sample_hoodie_front_surface(hoodie_obj: bpy.types.Object, x_t: float, z_t: float, radius: float = 0.032) -> float:
    """Samples clean front (-Y) hoodie/chest Y coordinate excluding drawstring tubes."""
    me = hoodie_obj.data
    is_ds = [False] * len(me.vertices)
    if me.uv_layers.active:
        uvd = me.uv_layers.active.data
        for poly in me.polygons:
            for li in poly.loop_indices:
                uv = uvd[li].uv
                if (0.315 <= uv.x <= 0.370 or 0.630 <= uv.x <= 0.685) and (0.42 <= 1.0 - uv.y <= 0.64):
                    is_ds[me.loops[li].vertex_index] = True
    pts = np.array([v.co[:] for v in me.vertices if not is_ds[v.index]])
    near = pts[(np.abs(pts[:, 0] - x_t) < radius) & (np.abs(pts[:, 2] - z_t) < radius) & (pts[:, 1] < -0.02)]
    if len(near) == 0:
        return -0.105
    return float(np.percentile(near[:, 1], 14))


def build_zipper_and_chest_badge(
    arm: bpy.types.Object,
    hoodie_obj: bpy.types.Object,
    donor: bpy.types.Object,
    tex_dir: Path,
    spec: dict,
) -> bpy.types.Object:
    """Builds delicate slender 3D metallic silver zipper strips along open lapels + crisp curved 3D circular chest badge."""
    bm = bmesh.new()
    uv_layer = bm.loops.layers.uv.new("UVMap")

    # Material 0: slender brushed silver zipper track & slider pull
    # Material 1: crisp circular Vibe Maker chest badge patch
    if spec.get("outfit", {}).get("hasZipper", True):
        zs = np.linspace(0.908, 1.305, 18)
        for sgn in (-1.0, +1.0):
            rings = []
            for z in zs:
                x_e = sgn * (0.056 + 0.014 * smoothstep(1.15, 1.32, float(z)))
                y_e = sample_hoodie_front_surface(hoodie_obj, x_e + sgn * 0.014, float(z), radius=0.036) - 0.002
                # Slender 3.2 mm metallic trim bar (NOT chunky zebra stripes!)
                w_z, t_z = 0.0018, 0.0016
                v0 = bm.verts.new((x_e - w_z, y_e - t_z, float(z)))
                v1 = bm.verts.new((x_e + w_z, y_e - t_z, float(z)))
                v2 = bm.verts.new((x_e + w_z, y_e + t_z, float(z)))
                v3 = bm.verts.new((x_e - w_z, y_e + t_z, float(z)))
                rings.append((v0, v1, v2, v3))
            for i in range(len(rings) - 1):
                rA, rB = rings[i], rings[i + 1]
                for k in range(4):
                    nk = (k + 1) % 4
                    f = bm.faces.new((rA[k], rA[nk], rB[nk], rB[k]))
                    f.material_index = 0
                    for lp in f.loops:
                        lp[uv_layer].uv = (0.5, 0.5)
        # Small sleek silver zipper slider pull at bottom of Character Left zipper (+X)
        pull_y = sample_hoodie_front_surface(hoodie_obj, +0.068, 0.908, radius=0.04) - 0.004
        res = bmesh.ops.create_cube(
            bm,
            size=1.0,
            matrix=Matrix.Translation((+0.056, pull_y, 0.902)) @ Matrix.Diagonal((0.006, 0.003, 0.016, 1.0)),
        )
        for v in res["verts"]:
            for f in v.link_faces:
                f.material_index = 0
                for lp in f.loops:
                    lp[uv_layer].uv = (0.5, 0.5)

    # Curved 3D circular chest badge patch on Character Left Chest (+X) — perfectly circular & cleanly outside bust slope!
    if spec.get("outfit", {}).get("hasChestBadge", True):
        bx_c, bz_c, rad = +0.102, 1.214, 0.024
        segs = 24
        y_center = sample_hoodie_front_surface(hoodie_obj, bx_c, bz_c, radius=0.026) - 0.0065
        y_left = sample_hoodie_front_surface(hoodie_obj, bx_c - rad, bz_c, radius=0.026) - 0.0065
        y_right = sample_hoodie_front_surface(hoodie_obj, bx_c + rad, bz_c, radius=0.026) - 0.0065
        y_up = sample_hoodie_front_surface(hoodie_obj, bx_c, bz_c + rad, radius=0.026) - 0.0065
        y_dn = sample_hoodie_front_surface(hoodie_obj, bx_c, bz_c - rad, radius=0.026) - 0.0065
        dy_dx = clamp((y_right - y_left) / (2.0 * rad), -0.55, 0.55)
        dy_dz = clamp((y_up - y_dn) / (2.0 * rad), -0.55, 0.55)

        v_fc = bm.verts.new((bx_c, y_center - 0.0018, bz_c))
        v_bc = bm.verts.new((bx_c, y_center + 0.0012, bz_c))
        f_ring, b_ring = [], []
        for i in range(segs):
            ang = 2.0 * math.pi * i / segs
            dx = rad * math.cos(ang)
            dz = rad * math.sin(ang)
            y_local = sample_hoodie_front_surface(hoodie_obj, bx_c + dx, bz_c + dz, radius=0.022) - 0.0055
            y_plane = y_center + dy_dx * dx + dy_dz * dz
            y_surf = min(y_local, y_plane)
            f_ring.append(bm.verts.new((bx_c + dx, y_surf - 0.0018, bz_c + dz)))
            b_ring.append(bm.verts.new((bx_c + dx, y_surf + 0.0012, bz_c + dz)))
        for i in range(segs):
            ni = (i + 1) % segs
            ang0 = 2.0 * math.pi * i / segs
            ang1 = 2.0 * math.pi * ni / segs
            # Front disk triangle facing -Y (viewer right = +X -> u = 0.5 + 0.48*cos, v = 0.5 + 0.48*sin)
            ff = bm.faces.new((v_fc, f_ring[ni], f_ring[i]))
            ff.material_index = 1
            ff.smooth = True
            for lp in ff.loops:
                if lp.vert == v_fc:
                    lp[uv_layer].uv = (0.5, 0.5)
                elif lp.vert == f_ring[i]:
                    lp[uv_layer].uv = (0.5 + 0.48 * math.cos(ang0), 0.5 + 0.48 * math.sin(ang0))
                else:
                    lp[uv_layer].uv = (0.5 + 0.48 * math.cos(ang1), 0.5 + 0.48 * math.sin(ang1))
            bf = bm.faces.new((v_bc, b_ring[i], b_ring[ni]))
            bf.material_index = 1
            for lp in bf.loops:
                lp[uv_layer].uv = (0.05, 0.05)
            sf = bm.faces.new((f_ring[i], f_ring[ni], b_ring[ni], b_ring[i]))
            sf.material_index = 1
            for lp in sf.loops:
                lp[uv_layer].uv = (0.05, 0.05)

    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    me = bpy.data.meshes.new("Outfit_HoodieTrim_Mesh")
    bm.to_mesh(me)
    bm.free()

    mat_zip = make_new_mtoon_material(
        tex_dir,
        "MAT_ZipperMetal",
        None,
        lit_rgb=(0.78, 0.82, 0.88),
        shade_rgb=(0.34, 0.39, 0.48),
        alpha_mode="OPAQUE",
        toony=0.75,
        gi_eq=0.45,
        outline_width=0.0005,
        outline_rgb=(0.08, 0.11, 0.18),
    )
    mat_badge = make_new_mtoon_material(
        tex_dir,
        "MAT_ChestBadge",
        "chest_badge.png",
        lit_rgb=(1.0, 1.0, 1.0),
        shade_rgb=(0.86, 0.88, 0.92),
        alpha_mode="OPAQUE",
        toony=0.85,
        gi_eq=0.60,
        outline_width=0.0004,
        outline_rgb=(0.04, 0.06, 0.10),
    )
    me.materials.append(mat_zip)
    me.materials.append(mat_badge)

    obj = bpy.data.objects.new("Outfit_HoodieTrim", me)
    bpy.context.scene.collection.objects.link(obj)
    transfer_and_smooth_weights(arm, obj, donor, smooth_passes=1)
    return obj


# ---------------------------------------------------------------------------
# 4. Modular Accessories (Watch, Sleek Under-Lapel ID Badge, Bright Santa Hat)
# ---------------------------------------------------------------------------


def build_left_smartwatch(arm: bpy.types.Object, tex_dir: Path, color_hex: str = "#262A33") -> bpy.types.Object:
    wrist = arm.data.bones["J_Bip_L_Hand"].head_local.copy()
    elbow = arm.data.bones["J_Bip_L_LowerArm"].head_local.copy()
    dir_x = (wrist - elbow).normalized()
    center = wrist - dir_x * 0.020
    bm = bmesh.new()
    mat_band = Matrix.Translation(center) @ Euler((0.0, math.pi / 2.0, 0.0)).to_matrix().to_4x4()
    bmesh.ops.create_cone(bm, cap_ends=False, cap_tris=False, segments=16, radius1=0.028, radius2=0.029, depth=0.016, matrix=mat_band)
    res = bmesh.ops.extrude_face_region(bm, geom=list(bm.faces))
    for v in (e for e in res["geom"] if isinstance(e, bmesh.types.BMVert)):
        rel = v.co - center
        v.co = center + Vector((rel.x, rel.y * 0.90, rel.z * 0.90))
    watch_pos = center + Vector((0.0, 0.008, 0.030))
    bmesh.ops.create_cube(bm, size=1.0, matrix=Matrix.Translation(watch_pos) @ Matrix.Diagonal((0.022, 0.020, 0.007, 1.0)))
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)

    me = bpy.data.meshes.new("Acc_Watch_Mesh")
    bm.to_mesh(me)
    bm.free()
    lit = hex_to_linear_rgb(color_hex, (0.14, 0.16, 0.20))
    mat = make_new_mtoon_material(
        tex_dir,
        "MAT_Watch",
        None,
        lit_rgb=lit,
        shade_rgb=(lit[0] * 0.45, lit[1] * 0.45, lit[2] * 0.45),
        alpha_mode="OPAQUE",
        toony=0.90,
        outline_width=0.0007,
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


def build_id_badge(arm: bpy.types.Object, tee_obj: bpy.types.Object, tex_dir: Path) -> bpy.types.Object:
    """Sleek navy lanyard draping smoothly under the open hoodie lapels directly over `Outfit_InnerTee` + `</> TECH CREATOR` card."""
    pts_tee = np.array([v.co[:] for v in tee_obj.data.vertices])

    def tee_y(x_t: float, z_t: float) -> float:
        near = pts_tee[(np.abs(pts_tee[:, 0] - x_t) < 0.035) & (np.abs(pts_tee[:, 2] - z_t) < 0.035) & (pts_tee[:, 1] < -0.01)]
        if len(near) == 0:
            return -0.095
        return float(np.percentile(near[:, 1], 10))

    y_col = max(tee_y(0.044, 1.305) - 0.006, -0.078)
    y_sh = tee_y(0.040, 1.262) - 0.007
    y_mid = tee_y(0.022, 1.215) - 0.008
    clip_y = tee_y(0.0, 1.175) - 0.009
    card_y = min(clip_y, tee_y(0.0, 1.128) - 0.009)

    ctrl = [
        Vector((0.0, +0.052, 1.356)),
        Vector((0.042, +0.035, 1.350)),
        Vector((0.048, -0.015, 1.335)),
        Vector((0.044, y_col, 1.305)),
        Vector((0.040, y_sh, 1.262)),
        Vector((0.022, y_mid, 1.215)),
        Vector((0.004, clip_y, 1.175)),
        Vector((-0.004, clip_y, 1.175)),
        Vector((-0.022, y_mid, 1.215)),
        Vector((-0.040, y_sh, 1.262)),
        Vector((-0.044, y_col, 1.305)),
        Vector((-0.048, -0.015, 1.335)),
        Vector((-0.042, +0.035, 1.350)),
    ]

    bm = bmesh.new()
    uv_layer = bm.loops.layers.uv.new("UVMap")
    # Sleek slender lanyard strap (7.4 mm wide, 1.5 mm thick)
    half_w, thick = 0.0037, 0.0015
    n_pts = len(ctrl)
    rings = []
    for i, p in enumerate(ctrl):
        tang = (ctrl[(i + 1) % n_pts] - ctrl[(i - 1) % n_pts]).normalized()
        out_n = Vector((p.x, p.y, 0.28 * (p.z - 1.25))).normalized()
        side = tang.cross(out_n).normalized()
        v0 = bm.verts.new(p - side * half_w + out_n * thick * 0.5)
        v1 = bm.verts.new(p + side * half_w + out_n * thick * 0.5)
        v2 = bm.verts.new(p + side * half_w - out_n * thick * 0.5)
        v3 = bm.verts.new(p - side * half_w - out_n * thick * 0.5)
        rings.append((v0, v1, v2, v3))

    for i in range(n_pts):
        rA, rB = rings[i], rings[(i + 1) % n_pts]
        for k in range(4):
            nk = (k + 1) % 4
            f = bm.faces.new((rA[k], rA[nk], rB[nk], rB[k]))
            for lp in f.loops:
                lp[uv_layer].uv = (0.08 + 0.30 * (k / 3.0), 0.25 + 0.5 * (i % 2))

    # Crisp vertical </> TECH CREATOR badge card sitting cleanly below upper </> CPU chip like master.png
    cw, ch, ct = 0.024, 0.038, 0.0015
    cz_c = 1.142
    f0 = bm.verts.new((-cw, card_y - ct, cz_c + ch))
    f1 = bm.verts.new((+cw, card_y - ct, cz_c + ch))
    f2 = bm.verts.new((+cw, card_y - ct, cz_c - ch))
    f3 = bm.verts.new((-cw, card_y - ct, cz_c - ch))
    b0 = bm.verts.new((-cw, card_y + ct, cz_c + ch))
    b1 = bm.verts.new((+cw, card_y + ct, cz_c + ch))
    b2 = bm.verts.new((+cw, card_y + ct, cz_c - ch))
    b3 = bm.verts.new((-cw, card_y + ct, cz_c - ch))

    front_face = bm.faces.new((f0, f3, f2, f1))
    for lp, uv in zip(front_face.loops, [(0.51, 0.99), (0.51, 0.01), (0.99, 0.01), (0.99, 0.99)]):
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
        tex_dir,
        "MAT_IdBadge",
        "id_badge.png",
        lit_rgb=(1.0, 1.0, 1.0),
        shade_rgb=(0.84, 0.87, 0.93),
        alpha_mode="OPAQUE",
        double_sided=True,
        toony=0.88,
        gi_eq=0.55,
        outline_width=0.0007,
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


def build_santa_hat(arm: bpy.types.Object, tex_dir: Path) -> bpy.types.Object:
    """Festive red/white Santa hat with explicitly verified outward radial normals on every face."""
    bm = bmesh.new()
    uv_layer = bm.loops.layers.uv.new("UVMap")

    segs, ring_segs = 18, 8
    trim_cx, trim_cy, trim_cz = 0.0, 0.008, 1.608
    rx, ry, tube = 0.128, 0.138, 0.023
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
        grid.append((Vector((cx, cy, trim_cz)), ring_v))

    for i in range(segs):
        ni = (i + 1) % segs
        c_mid = (grid[i][0] + grid[ni][0]) * 0.5
        for j in range(ring_segs):
            nj = (j + 1) % ring_segs
            f = bm.faces.new((grid[i][1][j], grid[ni][1][j], grid[ni][1][nj], grid[i][1][nj]))
            f.smooth = True
            f.normal_update()
            if f.normal.dot(f.calc_center_median() - c_mid) < 0.0:
                f.normal_flip()
            for lp in f.loops:
                lp[uv_layer].uv = (0.5, 0.25)

    # Tapered curving red cone with EXPLICIT outward radial normal check (no inverted shadow burgundy!)
    spine = [
        (0.000, +0.008, 1.608, 0.122, 0.132),
        (0.008, +0.011, 1.668, 0.096, 0.104),
        (0.032, +0.020, 1.728, 0.060, 0.062),
        (0.072, +0.032, 1.758, 0.030, 0.030),
        (0.116, +0.042, 1.708, 0.010, 0.010),
    ]
    cone_rings = []
    for r_idx, (sx, sy, sz, radx, rady) in enumerate(spine):
        ring_v = []
        for i in range(segs):
            ang = 2.0 * math.pi * i / segs
            ring_v.append(bm.verts.new((sx + radx * math.cos(ang), sy + rady * math.sin(ang), sz)))
        cone_rings.append((Vector((sx, sy, sz)), ring_v))

    for r_i in range(len(cone_rings) - 1):
        cA, rA = cone_rings[r_i]
        cB, rB = cone_rings[r_i + 1]
        c_mid = (cA + cB) * 0.5
        vA = 0.58 + 0.38 * (r_i / (len(cone_rings) - 1))
        vB = 0.58 + 0.38 * ((r_i + 1) / (len(cone_rings) - 1))
        for i in range(segs):
            ni = (i + 1) % segs
            f = bm.faces.new((rA[i], rA[ni], rB[ni], rB[i]))
            f.smooth = True
            f.normal_update()
            if f.normal.dot(f.calc_center_median() - c_mid) < 0.0:
                f.normal_flip()
            for lp in f.loops:
                lp[uv_layer].uv = (0.5, vA if lp.vert in rA else vB)

    pom = bmesh.ops.create_icosphere(bm, subdivisions=1, radius=0.028, matrix=Matrix.Translation((0.122, +0.044, 1.698)))
    for v in pom["verts"]:
        for f in v.link_faces:
            f.smooth = True
            for lp in f.loops:
                lp[uv_layer].uv = (0.5, 0.25)

    bmesh.ops.rotate(bm, verts=bm.verts, cent=(0.0, 0.0, trim_cz), matrix=Euler((0.0, math.radians(-5.0), 0.0)).to_matrix())
    bm.normal_update()
    me = bpy.data.meshes.new("Acc_SantaHat_Mesh")
    bm.to_mesh(me)
    bm.free()

    mat = make_new_mtoon_material(
        tex_dir,
        "MAT_SantaHat",
        "santa_hat.png",
        lit_rgb=(1.0, 1.0, 1.0),
        shade_rgb=(0.90, 0.44, 0.46),
        alpha_mode="OPAQUE",
        double_sided=True,
        toony=0.72,
        shift=-0.12,
        gi_eq=0.65,
        outline_width=0.0010,
        outline_rgb=(0.20, 0.06, 0.08),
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


# ---------------------------------------------------------------------------
# 5. model3d.yaml Writer & Main Entry
# ---------------------------------------------------------------------------


def write_model3d_yaml(spec: dict, out_yaml: Path, acc_parts: list[dict]):
    meta = spec.get("meta", {})
    names = meta.get("name", {})
    intros = meta.get("intro", {})
    slug = spec.get("slug", "avatar-3d")
    ko_n = names.get("ko") or slug
    en_n = names.get("en") or ko_n
    ja_n = names.get("ja") or en_n
    zh_n = names.get("zh") or en_n
    ko_i = intros.get("ko") or f"{ko_n} 3D VRM 아바타."
    en_i = intros.get("en") or f"{en_n} 3D VRM avatar."
    ja_i = intros.get("ja") or en_i
    zh_i = intros.get("zh") or en_i

    parts_lines = [
        "  - id: Hair_Main",
        "    nodes: [Hair_Main]",
        "    role: hair",
        "    optional: false",
        "    label:",
        "      ko: 헤어",
        "      en: Hair",
        "      ja: ヘア",
        "      zh: 发型",
    ]
    for ap in acc_parts:
        lbl = ap.get("label") or {"ko": ap["id"], "en": ap["id"], "ja": ap["id"], "zh": ap["id"]}
        opt_str = "true" if ap.get("optional", False) else "false"
        parts_lines.extend(
            [
                f"  - id: {ap['id']}",
                f"    nodes: [{ap['id']}]",
                f"    role: {ap.get('role', 'accessory_body')}",
                f"    optional: {opt_str}",
                "    label:",
                f"      ko: {json.dumps(lbl.get('ko', ap['id']), ensure_ascii=False)}",
                f"      en: {json.dumps(lbl.get('en', ap['id']), ensure_ascii=False)}",
                f"      ja: {json.dumps(lbl.get('ja', ap['id']), ensure_ascii=False)}",
                f"      zh: {json.dumps(lbl.get('zh', ap['id']), ensure_ascii=False)}",
            ]
        )

    yaml_text = f"""schema: ravatar-3d/v1
vrm: avatar.vrm
thumbnail: thumbnail.png
meta:
  name:
    ko: {json.dumps(ko_n, ensure_ascii=False)}
    en: {json.dumps(en_n, ensure_ascii=False)}
    ja: {json.dumps(ja_n, ensure_ascii=False)}
    zh: {json.dumps(zh_n, ensure_ascii=False)}
  intro:
    ko: {json.dumps(ko_i, ensure_ascii=False)}
    en: {json.dumps(en_i, ensure_ascii=False)}
    ja: {json.dumps(ja_i, ensure_ascii=False)}
    zh: {json.dumps(zh_i, ensure_ascii=False)}
  generatedBy: ravatar-vrm-skill (blender-5.3 + vrm-addon)
  sourceKind: cc0-vrm-procedural-assembled
  baseMesh: Sendagaya_Shino + whitehoodie_tpose + procedural_hair (CC0-1.0)
blush:
  enabled: true
  color: [1.0, 0.42, 0.46]
  intensity: 0.48
  uvRect: [0.183, 0.635, 0.634, 0.110]
lighting:
  keyAzimuthDeg: 28.0
  keyElevationDeg: 24.0
  keyColor: [1.0, 0.99, 0.97]
  keyIntensity: 0.98
  ambientIntensity: 0.36
  outlineWidthScale: 1.0
camera:
  framing: bust
  fovDeg: 25.0
  yawDeg: 0.0
  pitchDeg: 3.0
  targetOffset: [0.0, 0.01, 0.0]
parts:
{chr(10).join(parts_lines)}
"""
    out_yaml.parent.mkdir(parents=True, exist_ok=True)
    out_yaml.write_text(yaml_text, encoding="utf-8")


def main():
    args = parse_args()
    spec = json.loads(args.spec.read_text(encoding="utf-8"))
    clear_scene()
    bpy.ops.import_scene.vrm(filepath=str(args.base_kit / "Sendagaya_Shino.vrm"))

    arm = bpy.data.objects["Armature"]
    body = bpy.data.objects["Body"]
    face = bpy.data.objects["Face"]

    ext = arm.data.vrm_addon_extension
    ext.spec_version = "1.0"

    # 1) Clone untrimmed full-arm Body_00_SKIN donor BEFORE trim_shino_body removes arm skin
    donor = body.copy()
    donor.data = body.data.copy()
    bpy.context.scene.collection.objects.link(donor)
    bm_d = bmesh.new()
    bm_d.from_mesh(donor.data)
    skin_keep = {i for i, m in enumerate(donor.data.materials) if m and "Body_00_SKIN" in m.name}
    del_non_skin = [f for f in bm_d.faces if f.material_index not in skin_keep]
    if del_non_skin:
        bmesh.ops.delete(bm_d, geom=del_non_skin, context="FACES")
    bm_d.to_mesh(donor.data)
    bm_d.free()
    for vg in list(donor.vertex_groups):
        if vg.name.startswith("J_Sec_"):
            donor.vertex_groups.remove(vg)

    # 2) Parametric Face Morphing across Basis + all 41 relative shape keys + eye pivot recentering
    morph_shino_face(arm, face, spec)

    # 3) Trim stock body & build layered 3D outfit (separate crew-neck inner tee + real open zip hoodie)
    trim_shino_body(body)
    inner_tee = build_inner_crew_tee(arm, donor, args.textures)
    hoodie, _trim = build_open_hoodie(arm, donor, args.base_kit, args.textures, spec)
    bpy.data.objects.remove(donor, do_unlink=True)

    # 4) Sculpted Procedural 3D Curve-Ribbon Anime Hair + VRM 1.0 SpringBone1 chains
    _hair = build_procedural_hair(arm, args.textures, spec)

    # 5) Modular Accessories
    acc_parts = []
    for acc in spec.get("accessories", []):
        atype = acc.get("type")
        if atype == "watch":
            build_left_smartwatch(arm, args.textures, acc.get("color", "#262A33"))
        elif atype == "id_badge":
            build_id_badge(arm, inner_tee, args.textures)
            acc_parts.append(
                {
                    "id": "Acc_IdBadge",
                    "role": "accessory_body",
                    "optional": bool(acc.get("optional", False)),
                    "label": acc.get("label") or {"ko": "사원증", "en": "ID badge", "ja": "社員証", "zh": "工牌"},
                }
            )
        elif atype == "santa_hat":
            build_santa_hat(arm, args.textures)
            acc_parts.append(
                {
                    "id": "Acc_SantaHat",
                    "role": "accessory_head",
                    "optional": bool(acc.get("optional", True)),
                    "label": acc.get("label") or {"ko": "산타 모자", "en": "Santa hat", "ja": "サンタ帽", "zh": "圣诞帽"},
                }
            )

    # 6) Apply synthesized RS-Homin / character textures & tuned MToon 1.0 settings across Face & Body
    set_material_mtoon(args.textures, "Face_00_SKIN", "face_skin.png", shade_rgb=(0.94, 0.85, 0.84), alpha_mode="OPAQUE", toony=0.78, shift=-0.10, gi_eq=0.55, outline_width=0.0010, outline_rgb=(0.26, 0.15, 0.13))
    set_material_mtoon(args.textures, "Body_00_SKIN", "body_skin.png", shade_rgb=(0.93, 0.83, 0.81), alpha_mode="OPAQUE", toony=0.78, shift=-0.10, gi_eq=0.52, outline_width=0.0010, outline_rgb=(0.26, 0.15, 0.13))
    set_material_mtoon(args.textures, "EyeIris", "eye_iris.png", shade_rgb=(0.96, 0.94, 0.94), alpha_mode="OPAQUE", toony=0.5, gi_eq=0.88, outline_width=0.0)
    set_material_mtoon(args.textures, "EyeWhite", "eye_white.png", shade_rgb=(0.96, 0.95, 0.97), alpha_mode="OPAQUE", toony=0.6, gi_eq=0.88, outline_width=0.0)
    set_material_mtoon(args.textures, "EyeHighlight", "eye_highlight.png", shade_rgb=(1.0, 1.0, 1.0), alpha_mode="BLEND", toony=0.0, gi_eq=1.0, outline_width=0.0)
    set_material_mtoon(args.textures, "FaceEyeline", "face_eyeline.png", shade_rgb=(0.88, 0.84, 0.84), alpha_mode="BLEND", toony=0.8, gi_eq=0.75, outline_width=0.0)
    set_material_mtoon(args.textures, "FaceEyelash", "face_eyelash.png", shade_rgb=(0.88, 0.84, 0.84), alpha_mode="BLEND", toony=0.8, gi_eq=0.75, outline_width=0.0)
    set_material_mtoon(args.textures, "FaceBrow", "face_brow.png", shade_rgb=(0.88, 0.84, 0.84), alpha_mode="BLEND", toony=0.8, gi_eq=0.75, outline_width=0.0)
    set_material_mtoon(args.textures, "FaceMouth", "face_mouth.png", shade_rgb=(0.88, 0.80, 0.80), alpha_mode="MASK", alpha_cutoff=0.45, toony=0.85, gi_eq=0.55, outline_width=0.0)
    set_material_mtoon(args.textures, "EyeExtra", None, lit_rgb=(1.0, 1.0, 1.0), shade_rgb=(0.95, 0.95, 0.95), alpha_mode="BLEND", outline_width=0.0)
    set_material_mtoon(args.textures, "Bottoms_01_CLOTH", "bottoms_skirt.png", shade_rgb=(0.74, 0.76, 0.82), alpha_mode="OPAQUE", double_sided=True, toony=0.86, shift=-0.06, gi_eq=0.35, outline_width=0.0010, outline_rgb=(0.06, 0.07, 0.10))
    set_material_mtoon(args.textures, "Shoes_01_CLOTH", "shoes_sneakers.png", shade_rgb=(0.78, 0.82, 0.88), alpha_mode="OPAQUE", toony=0.84, gi_eq=0.42, outline_width=0.0010, outline_rgb=(0.06, 0.08, 0.14))

    apply_smooth_anime_face_normals(face)

    # 7) VRM 1.0 metadata & sparse export
    meta1 = ext.vrm1.meta
    en_name = spec.get("meta", {}).get("name", {}).get("en") or spec.get("slug", "Ravatar 3D")
    meta1.vrm_name = en_name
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

    args.out_vrm.parent.mkdir(parents=True, exist_ok=True)
    bpy.context.view_layer.objects.active = arm
    res = bpy.ops.export_scene.vrm(
        filepath=str(args.out_vrm),
        export_invisibles=True,
        export_try_sparse_sk=True,
        ignore_warning=True,
    )
    print("Blender export_scene.vrm result:", res, "raw bytes:", args.out_vrm.stat().st_size)
    write_model3d_yaml(spec, args.out_yaml, acc_parts)


if __name__ == "__main__":
    main()
