# 2D Landmark -> 3D Parametric Face Morph Rules

Reference baseline: **`Sendagaya_Shino.vrm`** (`Face.baked`, Armature space: `-Y` forward, `+X` Character Left, `+Z` up).

## 1. Base Mesh Measurements (Shino Rest Pose)

- Head chin tip (`min z`): `z = 1.3832 m`
- Head skull top (`max z`): `z = 1.6164 m` -> **Base Head Height `H_0 = 0.2332 m`**
- Head width at eyes (`y_up ~ 1.49`): `W_0 = 0.2031 m` (`±0.1015 m`)
- Jaw width at mouth (`y_up ~ 1.435`): `J_0 = 0.1434 m` (`J_0 / W_0 = 0.706`)
- Eye centers (`EyeIris` / `EyeWhite`): `x = ±0.0427 m`, `z = 1.4768 m` -> **`eyeLineRatio_0 = 0.401`**
- Eye opening bounds (`EyeWhite`): `w = 0.0465 m`, `h = 0.0357 m` -> **`eyeAspect_0 = 0.768`**
- Eye spacing (`2 * 0.0427 / 0.2031`): **`eyeSpacingRatio_0 = 0.420`**
- Brow center: `z = 1.5134 m`
- Nose tip: `z = 1.4405 m` (`ratio = 0.246`)
- Mouth center: `z = 1.4158 m` (`ratio = 0.140`)

## 2. Morph Parameter Formulas (Clamped Safely to Avoid Topology Distortion)

Given `spec.face` target ratios:

1. **Mid-face Vertical Lift (`dz_eye`)**:
   - `dz_eye = clamp((eyeLineRatio - 0.401) * H_0 * 0.65, -0.010, +0.013)` meters.
   - Smooth Gaussian vertical shift applied across mid-face (`z in [1.40, 1.55]`), raising eyes, eyelids, lashes, brows, nose tip (`0.65 * dz_eye`), and mouth (`0.45 * dz_eye`) while anchoring skull top (`z >= 1.60`) and neck/chin boundary (`z <= 1.385`).

2. **Eye Opening Aspect (`sy_eye`, Almond vs Round)**:
   - `sy_eye = clamp(eyeAspect / 0.768, 0.76, 1.12)`.
   - Applied locally around each eye socket center `(±x_eye, z_eye)` with Gaussian falloff (`rx = 0.034 m`, `rz = 0.024 m`) so upper & lower lids close slightly closer together vertically (almond eyes) while leaving the eyeball iris scaled cleanly inside (`sy_iris = 0.5 + 0.5 * sy_eye`).

3. **Eye Horizontal Spacing (`dx_eye`)**:
   - `dx_eye = clamp((eyeSpacingRatio - 0.420) * W_0 * 0.35, -0.004, +0.0045)` meters per eye (`sign(x) * dx_eye` around each eye socket/brow/iris).

4. **Jaw Softness & Width (`jaw_scale_x`, `chin_soft_z`)**:
   - `jaw_scale_x = clamp(jawWidthRatio / 0.706, 0.94, 1.09)`.
   - Smoothly widens cheeks/jaw (`z in [1.39, 1.47]`, `|x| > 0.025`) and softens the sharp V-chin (`z < 1.395`, `|x| < 0.022`, lifts tip slightly `+0.0018 m` when `jawWidthRatio > 0.73`).

5. **Neutral Lip Smile Curve (`mouthSmile`, `0..1`)**:
   - For vertices near the outer mouth corners (`|x| in [0.008, 0.024]`, `z in [1.408, 1.425]` + `dz_mouth`, front `-Y`), apply subtle upward curve `+0.0016 * mouthSmile` and gentle outward width `+0.0012 * mouthSmile`.

## 3. Preserving All 41 Facial Shape Keys & Eye Bones

**CRITICAL**: Blender relative shape keys store **absolute** vertex coordinates (`kb.data[i].co`).
1. Evaluate the displacement vector `Δ[i] = morph_fn(basis_orig[i]) - basis_orig[i]` for every vertex `i` in `Face` (in `Face` local space!).
2. Add `Δ[i]` to **`Basis.data[i].co`** AND to **every single shape key `kb.data[i].co`** in `me.shape_keys.key_blocks`!
3. Also update `me.vertices[i].co = Basis.data[i].co`.
4. After morphing `Face`, compute the new world center of `EyeIris` Left (`+X`) and Right (`-X`) vertices, and shift `J_Adj_L_FaceEye` / `J_Adj_R_FaceEye` (`head` & `tail`) in Armature Edit Mode by the exact `(dx, dy, dz)` eye-center delta so VRM 1.0 `LookAt` bone rotation pivots around the true eyeball center!
5. Re-apply smooth spherical anime normals (`apply_smooth_anime_face_normals`) on `Face_00_SKIN` after morphing.
