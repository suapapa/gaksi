---
name: gaksi-character
description: >-
  Turns one character image or a one-line idea into a Gaksi desktop avatar
  character package (model.yaml + cropped RGBA WebP parts + master.png + rig.yaml)
  ready for `gaksi --character <dir>`. Nano Banana 3 (through the direct
  Google Gemini API) splits the character into pixel-registered transparent part
  layers, scripts calibrate, audit, and package them, and `gaksi` runs native
  WebGPU snapshot + headless REST API QA. Use when the user asks to create a new
  Gaksi character or avatar, turn an illustration or idea into a Gaksi Live2D-style
  desktop character, split a character into Gaksi layers, or validate/QA a Gaksi
  character directory. Not for official Cubism .moc3 projects, and not for single-file
  HTML web viewers.
homepage: https://github.com/suapapa/gaksi
license: Apache-2.0
metadata:
  based_on: EvoLinkAI/Awesome-Nano-Banana-3-prompt-library (nano-banana-live2d)
  target: gaksi
  version: "1.2.1"
  models: gemini-nano-banana-3 via Google Gemini API
---

# Gaksi Character Pipeline

Input: one character image or one-line idea. Output: a lightweight Gaksi character package
(`model.yaml` + cropped RGBA `parts/*.webp` + `master.png` + `rig.yaml`) ready to run on the
native Rust WebGPU transparent desktop overlay (or packaged as a `.gaksi` zip for sharing / the web demo):

```bash
gaksi --character ~/Library/Application\ Support/dev.homin.gaksi/characters/<slug>
```

- **Not Live2D Cubism.** No `.moc3`, no Cubism SDK. Always describe the output as a
  **Live2D-style desktop avatar built from Nano Banana 3 separated layers** (never "official Live2D"
  or "a Cubism model").
- **Division of labour.** Nano Banana 3 *draws*: every part, hidden amodal regions behind overlapping
  parts, closed-eye and open-mouth states. Deterministic scripts *measure, clip, calibrate, and package*:
  silhouette clipping, registration checks, landmark calibration, WebP cropping, contract validation,
  and native WebGPU / REST API QA.
- Measured Nano Banana 3 baseline & Gaksi verification checks: [references/evals.md](references/evals.md).

## Choosing your scope

Agree on the deliverable before generating anything:

- **Output**: a package directory for the installed app
  (`~/Library/Application Support/dev.homin.gaksi/characters/<slug>`), a portable `.gaksi` zip for
  sharing, or a source-repo character (`assets/characters/<slug>`). The skill sets no license for the
  artwork: character designs belong to their creator, and sharing or publication terms stay with the user.
- **Existing layers first**: if the user already supplies aligned transparent layers, or a previous run
  was interrupted, do not regenerate blindly. `layers` skips every `<id>.png` already present in
  `layers/raw/` unless `--force` is passed; audit what exists and regenerate only the missing or failing
  parts. A successful `master.png` inspection never verifies the generated parts.
- **Read the matching reference before executing each step** — exact prompts, thresholds and
  battle-tested fixes live there, not in this file:

| Task | Read first |
| --- | --- |
| Master & normalize prompts, `profile.json` fields, part prompts, generation methods | [references/layer-prompts.md](references/layer-prompts.md) |
| Audit gates (A1–A10), failure → fix table, package validation (V1–V4), native QA (R1–R5), reviews | [references/qa.md](references/qa.md) |
| Package contract (`model.yaml`), landmarks, runtime behaviour | [references/runtime.md](references/runtime.md) |
| Measured baselines, cost data, and the verification gates every skill update must pass | [references/evals.md](references/evals.md) |

## Setup

```bash
cd <skill-root>/scripts && npm install          # sharp and yaml (zero Playwright / browser needed)
```

- **API key**: set `GEMINI_API_KEY` or `GOOGLE_API_KEY` for the Google Gemini API.
  - Pass via `node --env-file=<.env> ...`; see `.env.example`.
- **Gaksi binary** (needed for native WebGPU QA in step 5 and launching):
  - **Recommended (Homebrew)**: `brew install --cask suapapa/tools/gaksi` — installs `/Applications/Gaksi.app` and links `gaksi` into your `PATH`.
  - **macOS `.app` without `PATH` symlink**: `/Applications/Gaksi.app/Contents/MacOS/gaksi` (auto-discovered by `qa_gaksi.mjs`, or pass `--gaksi <path>` / `GAKSI_BIN`).
  - **From source checkout (optional)**: `cargo build --release -p gaksi-app` produces `target/release/gaksi`.
- **Working directory & output path**:
  - Below, `P=<skill-root>/scripts/gaksi_pipeline.mjs` and `Q=<skill-root>/scripts/qa_gaksi.mjs`.
  - Create one working folder per character anywhere convenient (e.g., `~/gaksi-work/<slug>/`) and run the pipeline commands inside it; do **not** put `layers/`, `reports/`, `sheets/`, or `qa/` inside the final character package.
  - `build` writes only the lightweight runtime package. Recommended output locations:
    - **Installed Gaksi app (macOS auto-discovery)**: `~/Library/Application Support/dev.homin.gaksi/characters/<slug>` (appears automatically in **Tray → Character** and **Settings (`Cmd+,`) → Character**; Linux uses `~/.local/share/dev.homin.gaksi/characters/<slug>`).
    - **Portable / custom location**: `./dist/<slug>` (launch with `gaksi --character ./dist/<slug>`, or zip it as `--character ./<slug>.gaksi` or the WASM web viewer).
    - **Source repo checkout**: `<gaksi-repo>/assets/characters/<slug>`.

## Cost and time (2K, 3:4)

| Tier | Calls | Layer generation (4 in parallel) |
| --- | --- | --- |
| standard (default) | master 1 + cutout 1 + 10 parts + 0 to 2 extras = 12 to 14 | about 100 s |
| lite | master 1 + cutout 1 + 7 parts = 9 | about 55 s |
| uploaded image | plus 1 normalize pass | +35 s |

Each call takes ~24 to 56 s. Google Gemini API bills directly to your
Google AI / Cloud project. `layers` stops at `--budget` (use `1.2` per character). Check
`generation-tasks.jsonl` before re-generating anything.

## Workflow

### 0. Pick a tier & extras
- **standard** (default): closed eyes, brows, and an open mouth, so Gaksi supports full expressions,
  procedural `talk`, and live TTS lip-sync (`POST /api/v1/talk`).
- **lite**: looks around and blinks only; no open-mouth layer.
- **Gaksi-specific & expressive extras**:
  - `nose` (`role: "nose"`, `z: 48`, `depth: 0.62`): recommended whenever the master has a distinct
    nose line or shading so the nose gets foreground parallax during head turns.
  - `hair_tail`, `side_lock`, `accessory_head`, `accessory_body`, `arm`: add to `profile.json`
    `extras` as needed; see [references/layer-prompts.md](references/layer-prompts.md#profilejson).

### 1. Get `master.png` (1752×2336)
- **From an idea**: write an English master prompt from the user's idea (any language) using the
  master template in [references/layer-prompts.md](references/layer-prompts.md), then:
  ```bash
  node --env-file=.env $P generate --out master.png --background opaque --prompt "..."
  ```
- **From an image**:
  ```bash
  node $P prepare --input <image> --out input/prepared.png
  ```
  If `prepare` reports `flatBackground: false`, or the character is not front-facing, a hand covers
  the face, or it holds something, run the normalize template:
  ```bash
  node --env-file=.env $P generate --ref input/prepared.png --out master.png --background opaque --prompt "..."
  ```
  A front-facing image on a flat background can be used as `master.png` directly.
- **Inspect the master before continuing**: front-facing, both eyes open and not covered by bangs,
  relaxed closed mouth with visible corners, no hands near the face, flat background. If flawed, regenerate `master.png`; do not split a flawed master.

### 2. Write `profile.json`
Fill it in after inspecting `master.png`; fields are documented in
[references/layer-prompts.md](references/layer-prompts.md#profilejson).
- `name` / `intro`: localized `{ ko, en, ja, zh }` strings for Gaksi's Control Panel and Tray
  (`ko` is Gaksi's default UI language).
- `faceBox`: `{ cx, cy, w }` normalized to the master, framing the whole head (hair top, headwear, chin),
  usually `w` 0.45 to 0.55. **Required**: face layers (`head_base`, `eye_white`, `iris`, `eyes_closed`,
  `brows`, `nose`, `mouth_closed`, `mouth_open`) are generated on this zoomed crop and pasted back.
- `extras`: swinging parts (`hair_tail`, `side_lock`, `accessory_head`, `accessory_body`, `arm`)
  plus optional `nose`.
- `baseline`: `skin` and `jaw` notes to prevent color drift and heavy jawlines on `head_base`.
- `tuning`: `{ headTurn, hairSwing, breath }` runtime multipliers (default `1`).

### 3. Plan and generate the layers
```bash
node $P plan --profile profile.json --out plan.json           # writes reports/face-crop-preview.jpg: verify the red box covers the head
node --env-file=.env $P layers --plan plan.json --concurrency 4 --budget 1.2
```

### 4. Post-process, audit, contact sheets
```bash
node $P clean --plan plan.json && node $P lock --plan plan.json
node $P calibrate --plan plan.json --profile profile.json
node $P audit --dir . ; node $P sheet --plan plan.json
```
- Do not continue past a **FATAL**. Use the "failure → fix" table in [references/qa.md](references/qa.md);
  usually only one layer needs regenerating: move the bad file to `layers/rejected/`, run
  `layers --plan plan.json --only <id> --force`, then rerun from `clean`.
- Inspect every **WARN**, plus `sheets/layers-breakdown.jpg` and `sheets/recomposite-vs-master.jpg`
  (a healthy re-composite mean diff is 1 to 2.5 out of 255).

### 5. Build Gaksi package, validate, and run native WebGPU QA
Package the character at native resolution (`2336`) so `master.png` matches `landmarks.head` for Gaksi's macOS tray icon cropper. Set `OUT` to Gaksi's user characters folder (or `./dist/<slug>`):

```bash
OUT="$HOME/Library/Application Support/dev.homin.gaksi/characters/<slug>"
node $P build --dir . --slug <slug> --out "$OUT"
node $P validate --dir "$OUT"
node $Q --character "$OUT" --out qa
```

(If working inside a Gaksi source checkout, `OUT="assets/characters/<slug>"` works as well. For portable `.gaksi` sharing or drag-and-drop preview in the web viewer, zip the built folder and use the `.gaksi` extension: `(cd "$(dirname "$OUT")" && zip -r "<slug>.gaksi" "<slug>")`. The `.gaksi` file is a zip archive.)

Inspect `qa/qa.json` (must show `"verdict": "PASS"` and `"errors": []`), plus:
- `qa/R1-neutral-transparent.png` & `qa/R1-neutral-dark.png` (clean alpha outside silhouette)
- `qa/R2-turn-matrix.jpg` & `qa/R2b-tilt.jpg` (head turns, parallax, natural hair hang, plus `az ±15° / ay 1` neck-plug stress)
- `qa/R3-gaze.jpg` (iris masking inside `eye_white` without flat tops or escaping lashes)
- `qa/R4-eyes-mouth.jpg` & `qa/R4b-expressions.jpg` (blink, mouth open, cheek blush, all 8 expressions)
- `qa/R5-layers-exploded.png`, `qa/R5-layers-exploded-wire.png`, `qa/R5-wireframe.png`
- Headless REST API smoke test (`health`, `model`, `state`, `expression`) recorded in `qa/qa.json`

- **R3-gaze**: inspect `qa/R3-gaze.jpg` (`gaze *, -1` and `gaze *, 1`) to verify that `eye_white` contains no bright eyeshadow or under-eye skin that causes the iris to bleed outside the sclera (`A10`).
- **Isolate, then combine**: judge each parameter group on its own sheet before combining it — turn matrix rows, tilt stress, gaze, then expressions and speech together. Inspect close-ups of the jaw and neck joins as well as the full silhouette. After any layer replacement or `repair`, rerun `clean` → `audit` → `build` → `validate` → QA from scratch; a fix in one layer can regress another.
- **Automated guards in `clean`**: `clean` automatically repairs short/seamed neck plugs (`body`, `A9`), strips nostril/philtrum bleed and stray islands from `mouth_open` (`A7`), and strips bright warm eyeshadow/skin leaks from `eye_white` (`A10`).
- **Repairing existing packages**: for an already built character package (`model.yaml` + `parts/*.webp`), run `node $P repair --dir <character-dir>` to deterministically clean `mouth_open` nostrils/stray islands, extend/smooth `body` neck plugs, and clean `eye_white` eyeshadow leaks, then re-run `validate` and `qa_gaksi.mjs`.

#### Required neck & jawline review

Inspect `body` in `sheets/layers-breakdown.jpg`, the top row (`ay = 1`) of `qa/R2-turn-matrix.jpg`, and the bottom row (`az ±15° / ay 1`) of `qa/R2b-tilt.jpg` even when `A9` and automated QA pass. Verify that the neck plug extends smoothly upward behind the chin with no V-shaped cutout, no exposed top cut edge during tilt, and no residual dark chin line or bright cheek skin causing a double jawline when looking up. `clean` runs a deterministic neck-plug guard/repair automatically (disable with `--no-neck-repair` only for debugging).

#### Required gaze & eyeshadow review

Inspect `qa/R3-gaze.jpg` (especially `gaze 0,-1` and `gaze 0,1`) even when `A10` and automated QA pass. Because `part.wgsl` masks the iris using `eye_white` alpha (`> 0.22`) and luminance (`> 0.45`), any peach/pink eyeshadow, aegyo-sal, or bright skin left on `eye_white` causes the iris to render over the eyelid or under-eye area during downward or upward gaze. Verify that `eye_white` shows neutral white/grey sclera + dark lashes/crease only. `clean` strips eyeshadow leaks automatically (`--no-eye-repair` disables).

#### Required speech review for every character with `mouth_open`

Inspect `qa/R4c-speech.jpg` even when A7 and automated QA pass. Compare the closed mouth
against the master, then follow both corners and the upper lip as the mouth opens and closes.
Verify there are no doubled nostrils or stray lip islands above the mouth: any stray pixels above
the upper lip pull `landmarks.mouthOpen.y` upward and shift Gaksi's vertical opening anchor
(`mouthOpen.y + mouthOpen.h * 0.25`) above the lip corners, making the corners bob vertically
during speech. Reject sudden shifts, changes in smile or tilt, doubled outlines and jaw jumps. Follow the
[repair procedure](references/qa.md#speech-review) and repeat QA before hand-off.
If unresolved or blocked by the generation budget, report the issue and mark speech QA incomplete.

### 6. Launch in Gaksi & hand-off
```bash
gaksi --character "$OUT"
# Or open the native Control Panel immediately:
gaksi --character "$OUT" --control-panel
```
If `OUT` is inside `~/Library/Application Support/dev.homin.gaksi/characters/`, an already-running Gaksi instance can also switch to it from **Settings (`Cmd+,`) → Character** or the menu bar tray (or reload after restarting).
Include a concise hand-off note: character package path, tier, call count & cost
(`node $P cost --dir .`), audit & validate results, remaining WARNs, native QA verdict, visual speech result (or N/A for lite), and known limits.

## Rules
- Every layer is generated with `master.png` as reference at `1752×2336`. Never hand-edit files in
  `layers/raw/`; fix by regenerating or adjusting deterministic script settings.
- Colour lock (`lock --color-lock`) is off by default: copying master pixels onto lower layers prints
  ghost outlines of upper layers onto lower ones.
- An extra's `removeHint` goes to part layers only, never to `cutout` or `edit-cut` layers (`eyes_closed`,
  `mouth_open`).
- Keep Gaksi character packages light: the built package (`$OUT/`) should contain only `model.yaml`,
  `parts/*.webp`, `master.png`, and `rig.yaml` — keep `layers/`, `reports/`, `sheets/`, and `qa/` in the
  separate working folder.
- Never call the result "official Live2D" or "a Cubism model"; say "Live2D-style desktop avatar" and
  "split into layers by Nano Banana 3".
- Never store API keys in the repo, skill files, or generated artifacts; pass them only through the
  environment or a gitignored `.env` (`node --env-file=.env`).
- Scrub `.DS_Store` and stray working files before zipping a `.gaksi` for sharing.
- Never report audit, validate, or QA as passed without reading the reports yourself
  (`reports/audit.json`, `validate` output, `qa/qa.json`). If a gate is blocked by the generation budget,
  report it as incomplete — never as passed or skipped.

## Non-negotiable quality gates

| Check | Requirement |
| --- | --- |
| Master integrity | Front-facing, eyes open and not covered by bangs, closed mouth, flat background; regenerate rather than split a flawed master |
| Registration & holes | `A2` holes < 1.2%, `A3` mean diff ≤ 12 per layer; re-composite mean diff 1–2.5 / 255 |
| Anatomy | Neck plug hidden behind the jaw at every tilt (`A9` + `R2b` review); no double jawline; `nose` parallax reads as foreground |
| Eye & mouth masking | Iris stays inside the `eye_white` alpha/luma mask with no eyeshadow bleed (`A10` + `R3` review); `mouth_open` anchor aligned with no stray nostril islands (`A7` + `R4c` review) |
| Package contract | `validate` PASS (`V1`–`V4`); package contains only `model.yaml`, `rig.yaml`, `master.png`, `parts/*.webp` |
| Native QA | `qa_gaksi.mjs` writes `qa.json` with `verdict: PASS` and `errors: []`, read by you; R2/R2b/R3/R4c sheets visually inspected |
| Security & hygiene | No API keys in repo or artifacts; `.env` gitignored; `.DS_Store` scrubbed before any `.gaksi` zip |

## Known limits
- Nano Banana 3 does not follow framing ratios strictly (asking for face width 1/3 often yields 22–30%).
- When the master has half-closed eyes, iris tops can look flat (audit A4 WARN), mostly visible when
  looking fully down. The `iris` prompt asks for a full circle or ellipse by painting the rim hidden behind the lids.
- Shoulder-length `back_hair` that stops at the shoulder line shows a clipped edge while swinging; the prompt continues that hair behind the torso.
- When the ears and jaw are fully visible, `front_hair` must leave them clear and must not copy `back_hair`, or a swing can slide a hair line over the ears or chin.
- Headwear (hat, cap, headband, headphones) hides the crown in the master, so the split has to *paint in* the hair
  under it: the `back_hair` prompt asks for a continuous scalp cap down to the nape, and `plan` appends an amodal
  fill rule whenever a `removeHint` removes headwear from `back_hair`. Check `layers/raw/back_hair.png` with the
  hat removed — a bald patch means regenerate that layer, not a rig fix.
- An accessory layer draws at one `z` depth, so hair strands crossing in front of headphones/hats would
  require splitting the accessory into front and back layers.
- The 2.5D head turns about ±20 degrees; no side-profile views or full body rotation.
