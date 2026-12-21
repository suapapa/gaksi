# QA: static audit, package validation, native WebGPU QA, failure handling

## Contents
- Static audit (A1–A9)
- Failure → fix
- Gaksi package validation (V1–V4)
- Native WebGPU & REST API QA (R1–R5 + headless)
- Neck & jawline review
- Gaze & eyeshadow review
- Speech review
- Directory layouts

## Static audit

`node $P audit --dir .` reads `reports/clean.json`, `reports/lock.json` and `rig.yaml`, writes
`reports/audit.json`, and exits with code `3` on any `FATAL`.

| Gate | Check | PASS | WARN | FATAL |
| --- | --- | --- | --- | --- |
| A1 | Every layer present, native RGBA, same canvas | all true | a layer needed background keying / was resized | missing layer |
| A2 | Holes: master character pixels covered by rest-pose layers | < 1.2% | 1.2 to 3% | > 3% |
| A3 | Registration: mean colour diff on owned 3×3 interior pixels vs master | ≤ 12 | 12 to 25 | > 25 |
| A4 | Irises: height/width ≥ 0.9, sizes within 20% | true | false | two irises not found |
| A5 | Both eyes inside head, level within 0.8% of canvas height | true | 0.8 to 2% | > 2% or outside head |
| A6 | Mouth below eyes, horizontally centred | true | – | false |
| A7 | Open-mouth patch centred horizontally, vertical rig anchor (`y + 0.25h`) aligned to `mouth`, zero nose overlap, no stray islands | centre `< 8%` head.w, `\|anchorDelta\| <= 2.8%` head.h, `noseOverlapPx = 0`, 1 component | centre `>= 8%`, `\|anchorDelta\| > 2.8%`, or `> 1` component | `noseOverlapPx > 0`, stray pixels above mouth, or `anchorDelta` `< -4.5%` / `> 6%` |
| A8 | Calibration problems (`eye_white`/`iris` missing, etc.) | none | – | any |
| A9 | Neck plug height (`minAboveJaw / head.h`) & clean jaw seam (`darkJawFrac`, `brightAboveFrac`) | `≥ 14%` & clean (`dark < 12%`, `bright < 25%`) | `8–14%` or mild seam (`dark ≥ 12%` / `bright ≥ 25%`) | `< 8%` (V-cutout/too low) or `dark ≥ 30%` / `bright ≥ 50%` |
| A10 | `eye_white` iris mask has no bright eyeshadow/skin leak (`farLeakRatio`, `farLeakPx`) | `< 4%` & `< 120 px` | `4–12%` or `>= 120 px` | `≥ 12%` |

Measured healthy baseline: A3 `1`–`8` per layer; re-composite mean diff (`sheet`) `1`–`2.5` out of `255`;
holes `0.2%`–`0.9%`.

## Failure → fix

| Symptom | Cause | Fix |
| --- | --- | --- |
| A3 for one layer is 25–90 and breakdown looks zoomed/shifted | Re-framed small part | Ensure `profile.json` sets `faceBox`; move bad file to `layers/rejected/`, run `layers --plan plan.json --only <id> --force`, rerun from `clean` |
| `eyes_closed` or `mouth_open` raw file is opaque full scene | Expected for `edit-cut` layers | Nothing; `clean` cuts the diff patch |
| `cutout` or `mouth_open` missing twin tails or headwear | `removeHint` leaked into utility/edit layer | Verify `plan.json` prompts for `cutout` and `edit-cut` lack `Also remove` |
| Back hair or body invents extra hair/clothing outside master | Amodal completion beyond silhouette | `lock` clips to `cutout`; check `sheets/recomposite-vs-master.jpg` for additions inside the silhouette |
| Gemini API returns HTTP 400 about `imageConfig.background` | Selected Gemini preview model rejects `background` field | `gaksi_pipeline.mjs` automatically drops `background` and retries once; `clean` keys the backdrop cleanly (`A1 WARN keyedFallback`) |
| `A1 WARN keyedFallback` | Model returned opaque backdrop on a transparent layer | Inspect `sheets/layers-breakdown.jpg`; accept if edges are clean, otherwise redo `<id>` |
| `A4 WARN` iris `h/w < 0.9` | Half-closed eyes in master cut iris top, or the hidden rim behind the lids was not painted | Inspect `qa/R3-gaze.jpg`; accept if barely visible, else redo `iris` as a full circle or ellipse |
| Back hair shows a hard cut at the shoulders while swinging | `back_hair` stopped at the shoulder line | Redo `back_hair` so shoulder-length hair continues behind the torso, inside the body silhouette |
| Front hair covers a fully visible ear or jaw while swinging | `front_hair` copied back-hair strands or a hair outline over the ears or chin | Redo `front_hair`; keep exposed ears and jaw clear and leave back hair on `back_hair` |
| Hiding a hat/headband/headphones leaves a bald patch (skin-coloured crown, hair cut along the brim) | `back_hair` was extracted only where the reference showed hair; the headwear hid the scalp | Regenerate `back_hair` with the headwear removed — the prompt now demands a continuous hair cap from crown to nape; verify with the headwear toggled off in Gaksi's Part Checklist |
| Bang outlines or mouth line printed on `head_base` | `--color-lock` enabled or model left sketch lines | Keep `--color-lock` off; redo `head_base` if needed |
| `nose` appears both on `head_base` and `nose` layer | Missing `removeFrom` / `removeHint` on `nose` extra | Add `"removeFrom": ["head_base"]` and `"removeHint": "the nose line and nose shadow"`, rerun `plan`, regenerate `head_base`, rerun from `clean` |
| Jawline moves when mouth opens | Mouth edit shifted jaw | Already masked to eroded `head_base` interior in `clean`; redo `mouth_open` if still visible |
| `master.png` has bangs over eyes, hands by face, turned torso | Master prompt too loose | Regenerate `master.png` in step 1 before splitting |
| `body` has V-shaped chin cutout or neck plug too low (`A9` WARN/FATAL) | Model trimmed neck along chin contour | `clean` auto-extends and smooths the neck plug by default; verify `sheets/layers-breakdown.jpg` or move raw `body.png` to `layers/rejected/` and regenerate `body` |
| Double chin line visible when looking up / tilting (`A9` FATAL) | Residual chin outline or bright face skin left inside `body` neck plug | `clean` strips residual chin seams and bright face skin inside the plug; if still visible in `R2b-tilt.jpg`, regenerate `body` and rerun from `clean` |
| `mouth_open` includes nostrils / doubled nostrils or mouth corners bob vertically (`A7` WARN/FATAL) | Edit-cut ellipse captured nostril/philtrum diff or stray islands pulled `mouthOpen.y` upward, shifting Gaksi's `y + 0.25h` rig anchor above the corners | `clean` (and `repair --only mouth_open` on built packages) clamps the edit-cut below `nose` and drops disconnected islands; recalibrate/rebuild if testing from `clean` |
| Iris shows over eyeshadow or under-eye skin on downward/upward gaze (`A10` WARN/FATAL) | `eye_white` retained bright warm eyeshadow/aegyo-sal (`luma > 0.45`), which `part.wgsl` treats as open sclera mask | `clean` (and `repair --only eye_white` on built packages) strips bright non-sclera pixels from `eye_white` |

## Gaksi package validation (`validate`)

`node $P validate --dir <character-dir>` checks the exact runtime contract enforced by `gaksi-core`
(`CharacterModel::load`) and `gaksi-rig` (`ModelSpec`), exiting with code `3` on `FAIL`:

| Gate | Check | PASS | WARN | FAIL |
| --- | --- | --- | --- | --- |
| V1 | `model.yaml` readable, `schema` string, positive finite `width`/`height` | `schema === "gaksi-character/v1"` | non-default schema string | missing/invalid YAML or bad canvas dims |
| V2 | Required landmarks (`head`, `headCenter`, `face`, `headPivot`, `neckY`) & optional rects/numbers valid | all finite & positive | – | missing or malformed landmark |
| V3 | Non-empty `parts[]`, unique `id`, valid `crop`, safe relative `src` (no `data:` / `..` / `\`), WebP exists with alpha & exact `crop.w×crop.h` | all parts verified | – | duplicate ID, unsafe path, missing file, no alpha, size mismatch |
| V4 | `master.png` matches `model.width × model.height` for tray icon crop | exact match | `master.png` absent (falls back to `head_base`) | unreadable or mismatched dimensions |

## Native WebGPU & REST API QA (`qa_gaksi.mjs`)

```bash
node $Q --character <character-dir> --out qa [--gaksi path/to/gaksi] [--skip-headless]
```

`qa_gaksi.mjs` drives the real `gaksi` Rust binary (`--render-snapshot` + `--snapshot-params` +
`--headless`), requiring **no browser or Playwright**:

| Output / Check | Verification |
| --- | --- |
| `R1-neutral-transparent.png`, `R1-neutral-dark.png` | At rest matches `master.png`; top-left and top-right pixels have `alpha === 0` and opaque character silhouette `> 5%` |
| `R2-turn-matrix.jpg` | 9 head turns (`ax, ay ∈ [-1, 0, 1]`): depth parallax, `nose` foreground depth (`0.62`), no gaps at face edge, forehead, or neck |
| `R2b-tilt.jpg` | `±12°` tilt (hair hangs via gravity fade) + `±15°` tilt with `ay = 1` look-up (neck-plug stress: no exposed top edge or double chin line) |
| `R3-gaze.jpg` | 9 gaze directions: irises clipped cleanly inside `eye_white` alpha & luma mask |
| `R4c-speech.jpg` | Required visual speech review when `mouth_open` exists |
| `R4-eyes-mouth.jpg` | Eye open `1.0 / 0.5 / 0.0`, mouth open `0.5 / 1.0`, cheek blush (`cheek: 1`) |
| `R4b-expressions.jpg` | All 8 expressions (`normal`, `smile`, `tsun`, `shy`, `wink`, `surprised`, `sleepy`, `angry`) settled cleanly |
| `R5-layers-exploded.png`, `R5-layers-exploded-wire.png`, `R5-wireframe.png` | Exploded stack (`1000×750`) and per-role triangle mesh wireframes |
| Headless REST API (`--headless`) | Binds ephemeral localhost port, verifies `GET /api/v1/health`, `GET /api/v1/model` part count, `GET /api/v1/state`, and `POST /api/v1/expression` |
| `qa.json` | Records `verdict: "PASS" | "FAIL"`, `transparentOverlay`, `headlessApi`, `snapshots`, and `errors: []` |

## Directory layouts

### Working folder (keep separate from `assets/characters/`)

```text
<work-dir>/
  master.png  profile.json  plan.json  rig.yaml  generation-tasks.jsonl
  layers/raw/        Nano Banana 3 output (uncropped onto 1752×2336)
  layers/raw_crop/   raw output generated on head crop
  layers/clean/      after clean (RGBA + edit-cut patches)
  layers/locked/     after silhouette clipping (input for build)
  layers/rejected/   discarded generations kept out of the build
  reports/           clean.json, lock.json, audit.json, sheet.json, holes.png, face-crop-preview.jpg
  sheets/            layers-breakdown.jpg, recomposite-vs-master.jpg
  qa/                R1-R5 snapshots & contact sheets, qa.json
```

### Packaged Gaksi character directory (`assets/characters/<slug>/`)

```text
assets/characters/<slug>/
  model.yaml         Runtime schema ("gaksi-character/v1"), landmarks, tuning, relative part paths
  rig.yaml           Calibrated landmarks & metadata reference
  master.png         1752×2336 reference portrait (used for macOS tray icon head crop)
  parts/*.webp       Cropped RGBA WebP layer textures
```

## Neck & jawline review

Inspect `body` in `sheets/layers-breakdown.jpg`, the top row (`ay = 1`) of `qa/R2-turn-matrix.jpg`, and the
bottom row (`az ±15° / ay 1`) of `qa/R2b-tilt.jpg`:

1. **No exposed plug top edge or gap**: during `az ±12°` / `±15°` tilt and `ay = 1` look-up, the neck column
   remains cleanly hidden behind the chin with no gap and no flat/dark top cut edge peeking out.
2. **No double chin line**: only the `head_base` jaw outline is visible; there must be no second curved chin
   line or bright face-skin patch sitting on the neck behind it.
3. If `clean` reported a repair in `reports/clean.json` (`neckPlug.repaired: true`), verify the seam in
   `R2b-tilt.jpg` looks smooth and matches the under-chin shading; if any artifact remains outside the neck
   column (e.g., damaged collar), archive `layers/raw/body.png` to `layers/rejected/`, regenerate `body`, and
   rerun from `clean`.

## Gaze & eyeshadow review

Inspect `qa/R3-gaze.jpg` (`gaze 0,-1` downward and `gaze 0,1` upward) and `qa/R2-turn-matrix.jpg`:

1. **Zero iris leak outside sclera**: the iris must stay cleanly tucked behind the upper and lower lash lines with no brown/colored iris pixels bleeding over peach eyeshadow, under-eye aegyo-sal, or eyelid crease gaps.
2. **Intact lashes and crease**: dark lashes and eyelid creases (`luma <= 0.43`) remain crisp on `eye_white`.
3. For an existing packaged character, run `node $P repair --dir <character-dir> --only eye_white`, then re-run `validate` and `qa_gaksi.mjs`.

## Speech review

Read the fixed-pose sheet forward and backward through `mOpen` values 0, 0.02, 0.12,
0.25, 0.5 and 1. Compare each corner separately against the nose and cheeks. Allow
gradual widening and downward opening. Check especially for doubled nostrils above the
mouth, a jump at the first visible opening (caused by stray upper pixels pulling `mouthOpen.y`
upward and shifting the `mouthOpen.y + mouthOpen.h * 0.25` rig anchor above the corners),
or two lip lines during blending. A7 checks horizontal centre, vertical rig-anchor alignment,
zero nose overlap, and connected components. The centre of an open patch can naturally sit lower than the closed line.

1. If nostrils or stray pixels appear in `mouth_open`, run `clean` (or `node $P repair --dir <character-dir> --only mouth_open` on a built package) to strip pixels above the nose-clamped ceiling and drop disconnected islands, then recalibrate/validate.
2. If the closed line differs from the master, regenerate `mouth_closed` first and
   rerun from `clean` so the edit cut uses the corrected anchor.
3. If only the speaking mouth drifts, adjust the `mouth_open` prompt in `plan.json`
   with the observed direction and affected corner. Keep the original upper lip,
   corner heights and tilt. If an old plan requests 1.3x width, remove that instruction.
   If a second mouth remains visible on the bare head, regenerate `head_base` instead.
4. Check cost and remaining budget. Archive the rejected raw layer, rerun
   `node --env-file=.env $P layers --plan plan.json --only mouth_open --force --budget 1.2`
   (substitute the affected ID and agreed budget), then repeat steps 4 and 5.
   Use a fresh QA directory and verify the repaired transition before delivery.
