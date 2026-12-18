# VRM QA Checklist & Failure -> Fix Remediation (`skills/ravatar-vrm`)

## 1. Static Contract Checks (`vrm_pipeline.mjs validate`)

Every exported package (`avatar.vrm` + `model3d.yaml` + `thumbnail.png`) must pass:
- **Valid GLB / VRM 1.0**: `VRMC_vrm` (`specVersion: "1.0"`) and `VRMC_springBone` extensions present.
- **Required Humanoid Bones**: `hips`, `spine`, `chest`, `neck`, `head`, `leftUpperArm`, `leftLowerArm`, `leftHand`, `rightUpperArm`, `rightLowerArm`, `rightHand`, `leftUpperLeg`, `leftLowerLeg`, `leftFoot`, `rightUpperLeg`, `rightLowerLeg`, `rightFoot`.
- **Zero NaN/Inf Geometry & Valid Skin Weights**: All `POSITION` bounds finite; every skinned vertex `WEIGHTS_0` sum within `1.0 ± 1e-2`.
- **Budget Guardrails**:
  - Triangle budget: `<= 65,000` tris (warn above `45,000`).
  - Binary size: `<= 4.0 MiB` target (`<= 3.5 MiB` recommended for fast WASM web loading).
  - Unreferenced accessors/bufferViews: `0` (verified after `--optimize`).
- **`model3d.yaml` Contract**: `schema: ravatar-3d/v1`, `vrm` file exists, every `parts[].nodes[]` matches a real glTF node name.

## 2. Native WebGPU QA Contact Sheets (`qa_vrm.mjs`)

Generated via `ravatar --character <dir> --render-snapshot ...`:
- **`V1-turnaround.jpg`**: Front Bust (0°), 3/4 (+32°), Side Profile (+75°), Back (180°), Full Body (+14°).
- **`V1-neutral-transparent.png`**: Front Bust on transparent background — corners must have `alpha == 0` and clean silhouette with `> 35,000` opaque pixels.
- **`V2-expressions.jpg`**: All 8 expressions (`normal`, `smile`, `tsun`, `shy`, `wink`, `surprised`, `angry`, `sleepy`).
- **`V3-visemes.jpg`**: 5 mouth visemes (`aa`, `ih`, `ou`, `ee`, `oh`).
- **`V4-gaze-lookat.jpg`**: 5 gaze directions (`center`, `left`, `right`, `up`, `down`).
- **`V5-parts-wire.jpg`**: Optional parts toggled visible (e.g. `Acc_SantaHat`) + wireframe mode.

## 3. Visual Likeness & Defect -> Fix Table

| Visual Symptom | Likely Root Cause | Remediation |
| --- | --- | --- |
| Face looks too young/round compared to master | `eyeLineRatio` too low or `eyeAspect` too round | Increase `face.eyeLineRatio` (`0.46–0.48`) and lower `face.eyeAspect` (`0.56–0.62`) in `spec.json`, re-run `assemble`. |
| Eyes/brows/mouth look generic instead of master | Base Shino facial textures tinted instead of warping real 2D parts | Ensure `partsDir` is set in `spec.json` (Path B) or re-run `textures` with higher brow/lip contrast. |
| Hair silhouette doesn't match master (wrong bangs/parting/volume) | Wrong `hair.style` or `crownLift`/`outwardFlick` parameters | Adjust `hair.style`, `partStyle`, `bangsStyle`, `length`, `outwardFlick`, `volume` in `spec.json` and re-run `assemble`. |
| Dark flat shelf across upper forehead | Shino `HairBack_00_HAIR` scalp cap protruding in front of parted bangs | Keep custom parted scalp dome recessed behind the forehead arch and delete overlapping `HairBack_00_HAIR` faces. |
| Armpit creases or cuff spikes in Full Body A-pose | Sleeves weighted after trimming `Body` arms or hard UV boundary cutoff | Verify `blender_assemble_vrm.py` clones untrimmed `Body_00_SKIN` donor *before* `trim_shino_body`, strips `J_Sec_*`, and runs 3 Laplacian passes. |
| Skirt pleats poking through hoodie bottom hem | Skirt waist radius exceeds hoodie hem radius at `z = 0.90..0.96` | Recess upper skirt waistband (`z > 0.905`) inward and flare hoodie hem (`flare = 0.030`). |
| Chest badge looks stretched oval | Painting square badge directly onto curved torso UV | Mount badge on the curved 3D circular chest patch mesh (`Acc_ChestBadge` / merged patch with planar circular UV). |
| Accessory cone/hat looks dark maroon or inside-out | Open-ended tube had normals flipped inward by `recalc_face_normals` | Cap both ends of cone/tube into a closed 2-manifold shell and check radial outward dot-product explicitly. |
| `.vrm` > 4.0 MiB | Missing `--optimize` compaction or unremoved clothing shape keys | Clear clothing `shape_keys`, export with `export_try_sparse_sk=True`, and run `synthesize_textures.py --optimize`. |
