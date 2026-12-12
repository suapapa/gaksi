# Evaluation scenarios and verification results

## Part 1 — Upstream Nano Banana 3 layer-generation baseline

Measured on 2026-12-10 with Nano Banana 3 on EvoLink (2K, 3:4) in the upstream `nano-banana-live2d`
benchmark suite:

- **Scenario 0 (Key & alignment smoke test)**: Master `35 s` (`$0.054`), `front_hair` `26 s` / `head_base` `35 s` (`$0.056` each); `front_hair` pixel diff `2.4/255`.
- **Scenario 1 (Chinese idea + twin tails `hair_tail` / `behind_body`)**: 14 calls, `$0.833`; audit `PASS`, re-composite diff `< 2.5/255`. Drove `edit-cut` for `eyes_closed`/`mouth_open`, `cutout` silhouette clipping, and disabling `--color-lock` by default.
- **Scenario 2 (Japanese idea, male, sleepy eyes, cat-ear headphones `accessory_head`)**: 21 calls (`$1.245`, `$0.489` discarded from pre-`faceBox` attempt); adding `faceBox` zoomed head crop dropped `head_base` A3 drift from `30` to `7.9`, re-composite `1.55/255`.
- **Scenario 3 (Uploaded 4:3 photo -> `prepare` -> normalize -> beret extra)**: `prepare` detected busy background (`meanDev=51.1`), normalize pass `35 s` (`$0.062`), 12 layers passed first try (`$0.740`), re-composite `1.83/255`.
- **Scenario 3b (Fine split: 17 parts with `arm_L`/`arm_R`, `side_lock_L`/`R`, `ahoge`, `ribbon_bow`/`tails`)**: 9 extra calls (`$0.54`, 23 calls / `$1.33` total); new layers A3 `2.3`–`6.4`, re-composite `1.87/255`.
- **Scenario 4 (`lite` tier)**: 8 calls (`55 s`, `$0.438`), audit `PASS`.
- **Totals across Scenarios 0–4**: 60 calls (`$3.47` billed), 100% completion, ~28 s/call average, 11–12 layers in ~100 s at concurrency 4, all 4 final characters audit `PASS`.

## Part 2 — Ravatar character pipeline & native QA verification

Every update to `ravartar-character` must pass these offline & local-runtime gates:

1. **Missing API key gate (`generate`)**:
   - Run `generate` with both `EVOLINK_API_KEY` and `GEMINI_API_KEY` unset.
   - Must exit non-zero immediately with `Missing API key` before making any network request.
2. **Ravatar package contract (`validate`)**:
   - Run `node $P validate --dir assets/characters/rs-homin-bob`.
   - Must verify `V1` (`evolink-live2d/v1`, `1752×2336`), `V2` (landmarks including `nose`), `V3` (13 WebP parts with alpha matching `crop`), `V4` (`master.png` `1752×2336`), and output `validate verdict: PASS`.
3. **Plan & Build round-trip (`plan` -> `build` -> `validate`)**:
   - `plan` with `nose` extra (`role: "nose"`) assigns `z: 48`, `depth: 0.62`, and `faceCrop`.
   - `build` writes `model.json` (relative `parts/*.webp`, no base64, sorted by `z`), `rig.json`, and `master.png`, and `validate` returns `PASS`.
4. **Native WebGPU + Headless REST API QA (`qa_ravartar.mjs`)**:
   - Run `node $Q --character assets/characters/rs-homin-bob --out <tmp-qa> --ravartar ./target/release/ravartar`.
   - Must produce `R1`–`R5` snapshots and contact sheets (`R2-turn-matrix.jpg`, `R2b-tilt.jpg`, `R3-gaze.jpg`, `R4-eyes-mouth.jpg`, `R4b-expressions.jpg`, `R5-layers-exploded*.png`, `R5-wireframe.png`), verify `topLeftAlpha === 0 && topRightAlpha === 0` with `> 5%` character silhouette on `R1-neutral-transparent.png`, verify `--headless` REST endpoints (`health`, `model`, `state`, `expression`), and write `qa.json` with `"verdict": "PASS"` and `"errors": []`.
