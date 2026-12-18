# Ravatar VRM 3D Engineering Insights & Architecture Notes

Field-tested lessons distilled from building high-likeness VRM 1.0 avatars on macOS with headless **Blender 5.3 + VRM Add-on for Blender 4.10.x** and rendering them in Ravatar's **Rust `wgpu` MToon 3D renderer**.

---

## 1. Why Naive Base-Mesh Retexturing Fails Character Likeness

Putting a character's colors on a stock VRoid base mesh (`Sendagaya_Shino.vrm`) produces a generic doll wearing cosplay rather than a recognizable 3D character. True likeness requires addressing **four structural gaps**:

1. **Facial Landmark Proportions (`~25%` of likeness)**:
   - Stock `Sendagaya_Shino` places eyes at **39.7%** of head height (`chin..skull top = 0.233 m`) with a circular opening aspect (`H/W = 0.77`), creating childlike proportions.
   - Mature semi-anime / webtoon illustrations (such as `rs-homin`) often place eyes around **46–48%** of head height with sleek almond openings (`H/W = 0.55–0.64`) and softer, slightly fuller jaws.
   - **Solution**: Apply a smooth, landmark-driven spatial displacement field to `Basis` **and** every one of the 41 relative shape keys identically, then recenter `J_Adj_L_FaceEye` and `J_Adj_R_FaceEye` bone heads to match the morphed iris centers. Zero broken blinks or visemes.

2. **Direct 2D Facial Feature Warping (`~20%` of likeness)**:
   - Re-tinting `Sendagaya_Shino`'s original face textures retains Shino's angry inner-brow creases, harsh black vertical nose slit, flat unsmiling lip line with a bright white under-lip dot, pencil-thin eyebrows, and jagged sawtooth eyelashes.
   - **Solution**: Smooth out base nose/mouth/crease paint cleanly, then directly warp the real extracted 2D parts (`brows.webp`, `eye_white.webp` lashes/double-eyelid crease, `iris.webp`, `mouth_closed.webp` smiling coral lips, `nose.webp` soft shading, `head_base.webp` blush) into exact UV guide regions.

3. **Custom Sculpted Procedural 3D Curve-Ribbon Hair (`~40%` of likeness)**:
   - Hair silhouette is the strongest identity cue. Transplanting a premade hair wig from a different hairstyle (e.g., `Vita.vrm`'s boyish choppy-bangs mushroom bob onto a 5:5 center-parted wavy curtain bob) never converges to the master silhouette, and leaves dark scalp-cap bands across the forehead.
   - **Solution**: Build hair directly in Blender from layered, smoothly tapered lenticular/diamond-cross-section Bezier curves arranged from an exact parting line (`center_part`, `side_part`, `full_bangs`, etc.) with clean root-to-tip `(u, v)` coordinates (`v=0` root, `v=1` tip), spherical-blended anime normals (`0.55 * sph_n + 0.45 * surf_n`), and dedicated VRM 1.0 `SpringBone1` chains.

4. **True 3D Garment Layering Over Painted Pullovers (`~15%` of likeness)**:
   - Painting a cream rectangle and wide black/white zipper blocks onto a closed pullover hoodie leaves a closed blue collar across the throat and drawstrings emerging from the inner shirt.
   - **Solution**: Create a dedicated curved inner crew-neck T-shirt (`Outfit_InnerTee`) with crisp planar chest UV projection for logo graphics, **cut open** the front V-panel and collar of the outer hoodie mesh with folded 3D lapels and narrow metallic zipper edging, reposition the 3D white drawstrings outward onto the blue lapels, and mount high-detail chest badges on curved 3D fabric patches (`+1.2 mm` normal offset) so emblems never distort across torso UV seams.

---

## 2. Blender 5.x + VRM Add-on Operational Rules

| Pitfall | Root Cause | Verified Solution |
| --- | --- | --- |
| `/opt/homebrew/bin/blender` segfaults or raises `ModuleNotFoundError: No module named '_bpy_types'` | Homebrew wrapper symlink disrupts macOS app-bundle Python lookup | Always invoke `/Applications/Blender.app/Contents/MacOS/Blender` directly (set `BLENDER_BIN` on macOS). |
| `bpy.ops.import_scene.vrm` disappears after resetting scene | `bpy.ops.wm.read_factory_settings(use_empty=True)` disables user-installed extensions including `vrm` | Clear initial `objects`, `meshes`, `armatures`, `materials`, and `images` manually instead of calling `read_factory_settings`. |
| `ModuleNotFoundError: No module named 'PIL'` inside Blender | Blender's bundled Python excludes Pillow | Keep all Pillow texture painting and GLB binary compaction in system `python3` (`synthesize_textures.py`). |
| VRM 0.x -> VRM 1.0 conversion | Imported VRM 0.x models default to `spec_version = "0.0"` | Set `arm.data.vrm_addon_extension.spec_version = "1.0"` right after import — VRM Add-on 4.10.x automatically converts humanoid bones, expressions, lookAt, and 28 colliders. |
| MToon 1.0 enum mismatch | `outline_width_mode` uses camelCase glTF identifiers | Use `'worldCoordinates'`, `'screenCoordinates'`, or `'none'`; `alpha_mode` uses `'OPAQUE'`, `'MASK'`, `'BLEND'`. |
| Coordinate-frame sign inversion (`-Y` vs `+Y`) | `Armature` has Identity rotation (`-Y` = forward, `+X` = Character Left, `+Z` = up), whereas imported Shino `Body`/`Face` have `rot_quat = (0, 0, 0, -1)` (180° Z local space where `+Y` = forward) | Build all newly added objects (`Outfit_*`, `Hair_*`, `Acc_*`) and `edit_bones` in **Armature space** (`matrix_world = Identity`, `-Y` forward, `+X` Character Left, `+Z` up). Only `trim_shino_body` / `Body` local checks use `+Y` forward. |
| Armpit creases and cuff wing spikes in A-pose | Cloning the `DataTransfer` weight donor *after* deleting `Body` upper arms forces sleeves to inherit chest/bust weights; UV-cutoff heuristics misclassify cuff sawtooth UVs (`v > 0.455`) | Clone `donor = body.copy()` **before** `trim_shino_body(body)`, keep only untrimmed `Body_00_SKIN` faces, strip `J_Sec_*` vertex groups, run `DataTransfer (POLYINTERP_NEAREST)`, apply **3 passes of pure-Python Laplacian edge smoothing**, cap to **top 4 normalized influences**, and pin hood vertices to `UpperChest/Neck`. |
| Dark burgundy / inverted lighting on custom accessories | Calling `bmesh.ops.recalc_face_normals` on an open-ended tube/cone flips faces inward | Cap both ends of procedural tubes/cones so every shell is a closed 2-manifold solid before `recalc_face_normals`, and verify radial outward normal dot-products explicitly. |
| Bloated `.vrm` binaries (`4.5–8.7 MiB`) | Blender VRM Add-on strips `NORMAL` morph targets *after* `io_scene_gltf2` packs them, leaving ~378 orphaned accessors/bufferViews (~1.33 MiB), plus dense morphs and PNG opaque textures | Pass `export_try_sparse_sk=True`, clear unused auxiliary material texture slots & shape keys on clothing, then run `synthesize_textures.py --optimize` to compact unreferenced accessors/bufferViews and encode `OPAQUE`-only textures as JPEG q=92 (`~2.4–3.2 MiB` final `.vrm`, `~1.1–1.4 MiB` `.zip`). |

---

## 3. Ravatar WebGPU MToon Alignment

- **`shadingShiftFactor` sign**: VRM 1.0 uses `smoothstep(-feather, feather, ndotl + shift)`. Use slightly negative shifts (`-0.06` to `-0.12`) for crisp, flattering frontal anime lighting on skin and hair.
- **Cheek blush UV rect**: `ravatar-render` applies procedural blush strictly to face skin materials using `model3d.yaml` `blush.uvRect` (`[0.183, 0.635, 0.634, 0.110]` for `Sendagaya_Shino` UV space).
- **`model3d.yaml` schema (`crates/ravatar-vrm/src/schema.rs`)**:
  - `parts[]` requires **`nodes: [...]`** (array, not `node:`), and `optional: true` hides by default while `optional: false` shows by default (both remain toggleable).
  - `camera:` uses `framing`, `fovDeg`, `yawDeg`, `pitchDeg`, `targetOffset`.
  - `lighting:` uses `keyAzimuthDeg`, `keyElevationDeg`, `keyColor`, `keyIntensity`, `ambientIntensity`, `outlineWidthScale`.
