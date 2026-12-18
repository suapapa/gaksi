---
name: ravatar-vrm
description: >-
  Turns a single photo, character illustration, text description, or an existing
  Ravatar 2.5D character package (.zip or directory) into a lightweight,
  high-likeness VRM 1.0 3D avatar package (avatar.vrm + model3d.yaml +
  thumbnail.png) ready for Ravatar's native WebGPU overlay and WASM 3D web
  viewer. Uses a CC0 1.0 VRM Base Mesh Kit, Gemini Vision / Nano Banana 3 for
  analysis and reference normalization, direct 2D-to-UV facial/outfit transfer,
  parametric face morphing across all 41 blendshapes, procedural curve-ribbon
  3D anime hair, headless Blender 5.x + VRM Add-on assembly, glTF buffer
  compaction, and native Ravatar WebGPU multi-angle QA. Use when the user asks
  to create a 3D VRM avatar from a photo, prompt, illustration, or Ravatar 2.5D
  character, upgrade/re-rig a VRM character to match master art, or validate/QA
  a Ravatar 3D character package.
homepage: https://github.com/suapapa/ravatar
license: Apache-2.0
metadata:
  target: ravatar
  version: "1.0.0"
  base_license: CC0-1.0
  models: gemini-2.5-flash + gemini-nano-banana-3 via Google Gemini API
---

# Ravatar VRM 3D Avatar Pipeline (`ravatar-vrm`)

Input: **one text description (`--prompt`)**, **one photo / illustration (`--input`)**, or **an existing Ravatar 2.5D character directory / `.zip` (`--from-ravatar`)**.
Output: a compact (`~2–3.5 MiB`), animation-ready **VRM 1.0** Ravatar 3D package (`avatar.vrm` + `model3d.yaml` + `thumbnail.png`) ready for the native Rust WebGPU renderer and WASM 3D web viewer.

- **Zero VRoid Studio lock-in.** Never depends on `.vroid` GUI exports or proprietary non-redistributable meshes. Uses a cached **CC0 1.0** base rig (`Sendagaya_Shino.vrm` skeleton/face topology + `whitehoodie_tpose.glb`) augmented with original procedural 3D curve-ribbon hair, custom inner garments, and modular accessories.
- **Division of labour.**
  - **AI (Gemini Vision + Nano Banana 3)**: normalizes photos or generates a front master from text, optionally generates 3-view turnarounds, and extracts structured `character_spec.json` (face landmark ratios, color palette, hairstyle geometry parameters, outfit modules, accessories, and localized `ko/en/ja/zh` metadata).
  - **Deterministic scripts + Headless Blender 5.x (`blender --background --python`) + VRM Add-on for Blender**: warps real 2D facial features (`brows`, `eye_white`, `iris`, `mouth_closed`, `nose`, `head_base`) and outfit graphics onto UV atlases, bakes landmark-driven parametric face morphs cleanly across `Basis` + all 41 relative shape keys, sculpts smooth tapered Bezier ribbon 3D hair with SpringBone1 physics, cuts and fits true 3D open jackets over separate inner garments, transfers smoothed full-arm skeletal weights, compacts orphaned glTF morph buffers, exports VRM 1.0, and runs native WebGPU multi-angle QA.
- Field-tested Blender 5.x / VRM 1.0 / likeness lessons: [references/insights-and-architecture.md](references/insights-and-architecture.md).

## Setup

```bash
cd <skill-root>/scripts && npm install          # sharp and yaml (zero browser deps)
```

- **Blender 5.x + VRM Add-on for Blender**:
  - macOS: install Blender (`/Applications/Blender.app/Contents/MacOS/Blender`). **Always invoke the app bundle binary directly** rather than `/opt/homebrew/bin/blender` (the Homebrew symlink can break bundled `_bpy_types` lookup).
  - Install `VRM Add-on for Blender` (`vrm` extension, 4.x+) once via:
    `/Applications/Blender.app/Contents/MacOS/Blender --background --command extension install-file -r user_default -e <VRM_Addon_for_Blender.zip>`
- **Python 3 (system)**: `numpy` and `Pillow` (`pip3 install numpy pillow`) for UV texture synthesis and glTF compaction (Blender's bundled Python omits `PIL`).
- **Gemini API key** (required for Path A `--prompt` / `--input` analysis & image generation; optional for Path B `--from-ravatar`):
  - Set `GEMINI_API_KEY` or `GOOGLE_API_KEY` (see `.env.example`), passed via `node --env-file=.env ...`.
- **Ravatar binary** (needed for native WebGPU QA in step 5):
  - Built from source (`cargo build --release -p ravatar-app` -> `target/release/ravatar`) or installed at `/Applications/Ravatar.app/Contents/MacOS/ravatar`.
- **CC0 Base Kit cache** (one-time bootstrap, never committed to git):
  ```bash
  P=<skill-root>/scripts/vrm_pipeline.mjs
  node $P setup-base
  ```
  Downloads and caches the verified CC0 1.0 base assets into `${RAVATAR_VRM_CACHE:-$HOME/.cache/ravatar-vrm/base-kit}` (reusing `/tmp/ravatar_vrm_build/cc0` if already present).

## Workflow

Set convenience paths and create one scratch working folder per character (keep raw work files out of the final package directory):

```bash
P=skills/ravatar-vrm/scripts/vrm_pipeline.mjs
Q=skills/ravatar-vrm/scripts/qa_vrm.mjs
WORK=work/<slug>-3d
OUT=assets/characters/<slug>-3d   # or "$HOME/Library/Application Support/dev.homin.ravatar/characters/<slug>-3d"
```

### 0. Bootstrap CC0 Base Kit (once per machine)

```bash
node $P setup-base
```

### 1. Create `character_spec.json` (Choose Path A or Path B)

#### Path A1 — From a text description (`--prompt`)
Generate a clean neutral front-facing `master.png` with Nano Banana 3, inspect it, then extract `character_spec.json` with Gemini Vision:

```bash
node --env-file=.env $P generate --prompt "<character description>" --out $WORK/master.png
node --env-file=.env $P analyze --input $WORK/master.png --slug <slug>-3d --out $WORK/spec.json
```

#### Path A2 — From a photo or illustration (`--input`)
For a raw photo, angled portrait, or busy background, normalize first to a clean front anime/stylized illustration (`--normalize`), or pass a clean front illustration directly to `analyze`:

```bash
# Optional normalization for photos / non-front shots:
node --env-file=.env $P generate --ref photo.jpg --normalize --out $WORK/master.png
# Optional 3-view reference turnaround for hair/back-outfit verification:
node --env-file=.env $P turnaround --input $WORK/master.png --out $WORK/turnaround.png
# Vision analysis -> character_spec.json:
node --env-file=.env $P analyze --input $WORK/master.png --slug <slug>-3d --out $WORK/spec.json
```

#### Path B — From an existing Ravatar 2.5D character (`--from-ravatar <dir|zip>`)
Highest likeness path: deterministically unpacks `model.yaml` landmarks, localized `meta`, and separated RGBA `parts/*.webp` (`iris`, `eye_white`, `brows`, `mouth_closed`, `head_base`, `nose`, `front_hair`, `back_hair`, `body`, `arm_L/R`, `id_badge`, `santa_hat`, `scarf`):

```bash
node $P analyze --from-ravatar assets/characters/<slug> --out $WORK/spec.json
```
*(Optional: add `--with-vision` with `GEMINI_API_KEY` to enrich hair/outfit/accessory classification via Gemini Vision on top of the deterministic landmark extraction.)*

**Inspect `$WORK/spec.json` before building**: verify `face` landmark ratios, `hair.style` (`center_part_bob | parted_long | full_bangs_bob | short_layered | side_part_medium`), `outfit.top` (`open_hoodie_tee | pullover_hoodie | casual_tee | blazer_shirt`), `outfit.bottom` (`pleated_skirt | slacks`), `palette` hex colors, and `accessories`.

### 2. Synthesize UV Textures

```bash
node $P textures --spec $WORK/spec.json --out $WORK/textures
```

Inspect key synthesized UV sheets (`face_skin.png`, `face_brow.png`, `face_eyeline.png`, `eye_iris.png`, `hair_strand.png`, `tops_hoodie.png`, `inner_tee.png`) before running Blender.

### 3. Assemble VRM 1.0 in Headless Blender & Compact

```bash
node $P assemble --spec $WORK/spec.json --textures $WORK/textures --out $OUT
```

This runs `blender_assemble_vrm.py` (parametric face morphing across all 42 shape keys, procedural 3D curve-ribbon hair + SpringBone1 chains, modular 3D outfit + full-arm donor weights + Laplacian smoothing, accessories, VRM 1.0 export with sparse shape keys), then runs glTF accessor/bufferView/texture compaction (`synthesize_textures.py --optimize`) to produce `$OUT/avatar.vrm` (`<= 3.5 MiB`) and `$OUT/model3d.yaml`.

### 4. Static Validation & Native WebGPU Multi-Angle QA

```bash
node $P validate --dir $OUT
node $Q --character $OUT --out $WORK/qa --thumbnail $OUT/thumbnail.png
```

Inspect `$WORK/qa/qa.json` (must report `"verdict": "PASS"` and `"errors": []`) **and visually inspect every generated QA sheet side-by-side against `master.png`**:
- `V1-turnaround.jpg`: Front Bust, +35° 3/4, +75° Profile, 180° Back, Full Body.
- `V1-neutral-transparent.png`: Clean alpha = 0 exterior, zero halo/fringe.
- `V2-expressions.jpg`: All 8 Ravatar expressions (`normal`, `smile`, `tsun`, `shy`, `wink`, `surprised`, `angry`, `sleepy`) — check no eye/lip clipping or broken shape keys.
- `V3-visemes.jpg`: `aa`, `ih`, `ou`, `ee`, `oh` 5-vowel lip-sync forms.
- `V4-gaze-lookat.jpg`: Left/Center/Right/Up/Down gaze grid — check iris stays inside sclera.
- `V5-parts-wire.jpg`: Optional accessories toggled on (`Acc_SantaHat` etc.) + wireframe topology check.

Use [references/qa-vrm.md](references/qa-vrm.md) to diagnose and fix any likeness, hair silhouette, clothing fit, or normal issues, then re-run from step 2 or 3.

### 5. Optional Zip Packaging (Web Viewer / Sharing)

```bash
node $P package --dir $OUT --out $WORK/<slug>-3d.zip
```

## Rules

- **Never commit raw upstream CC0 `.vrm` files** into the repository; always keep them in the local base-kit cache.
- **Never call `bpy.ops.wm.read_factory_settings(use_empty=True)`** in Blender scripts — it disables the user-installed `vrm` extension. Remove default objects/data-blocks manually instead.
- **Always preserve all 41 facial shape keys** during parametric face morphing by applying the exact same smooth displacement field to `Basis` and every relative shape key, and recentering `J_Adj_L_FaceEye` / `J_Adj_R_FaceEye` eye pivots.
- **Never paste a mismatched premade hair wig** when the master has a distinct parting or silhouette; use the parametric 3D curve-ribbon hair generator tuned to the reference silhouette.
- **Never delete `Body` arms before creating the `DataTransfer` weight donor**; always clone the untrimmed `Body_00_SKIN` donor first, strip `J_Sec_*`, transfer weights, apply 3-pass Laplacian smoothing, and cap to 4 normalized influences per vertex.
- **Always compact glTF buffers** after Blender VRM export (`synthesize_textures.py --optimize`) to strip Blender VRM Add-on's orphaned `NORMAL` morph accessors/bufferViews (~1.3 MiB savings) and JPEG-encode opaque textures.
- **Always visually compare `V1-turnaround.jpg` (Front Bust) side-by-side against `master.png`** before handing off. Passing unit tests alone is never sufficient for character likeness.

## Known Limits

- Current archetypes prioritize **humanoid anime/stylized proportions** (`anime_female`, `anime_male`). Non-humanoid mascots (`go-gopher` style) remain deferred to a future `chibi_mascot` base kit or Phase 4 Image-to-3D hybrid path.
- Procedural curve-ribbon hair covers common straight/wavy bobs, center/side parts, bangs, long hair, and ponytails cleanly; highly intricate braided/updo hairstyles may require custom strand curves in `blender_assemble_vrm.py` or a Phase 4 sculpted hair mesh.
- Shoes inherit the base foot topology styled via high-contrast sneaker/loafer UV textures rather than separate high-poly laces.
