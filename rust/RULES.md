# Port & Coding Rules

1. **Read-Only Source Repo**: Never modify any file in `../virtuber`; treat it strictly as read-only reference.
2. **Terminology Invariant**: Always call Ravatar a **Live2D-style desktop avatar** built from **Nano Banana 3 separated layers**. Never claim official Live2D or Cubism `.moc3` compatibility.
3. **Core Rig & Shader Invariants**:
   - Keep `iris` depth synchronized with `eye_white` (`0.55`), and compute `iris` mask UVs via `inv_blink_xform` **after** applying disk-normalized gaze shift (`gLen > 1 ? 1 / gLen : 1`, `0.18 * eye.w/h`) and **before** `head_xform` so iris masking stays locked to `eye_white` under arbitrary head turns and asymmetric 3/4 morphing.
   - Keep `nose` foreground parallax (`DEPTH.nose = 0.62`) relative to the face surface.
   - Keep `eye_white` fragment mask thresholds (`inside = clamp((m.a - 0.22) / 0.68, 0.0, 1.0)`, `behind = clamp((luma - 0.45) / 0.20, 0.0, 1.0)`), premultiplied alpha blending (`One`, `OneMinusSrcAlpha`), and the secondary `brows` pass at `alpha = 0.5` when `explode < 0.05`.
   - Formula parity with `../virtuber` `runtime.js` or `ref/rig-js/rig_core.mjs` is **retired** (`ADR-010`); `crates/ravatar-rig` evolves independently.
4. **Clippy & Lint Hygiene**: Use `#[expect(clippy::..., reason = "...")]` instead of `#[allow(...)]` and keep `cargo clippy --workspace --all-targets -- -D warnings` clean.
5. **No Panics in Production**: Never call `.unwrap()` or `.expect()` in fallible paths; propagate `Result` and return structured JSON errors (`400`/`404`) from REST endpoints.
6. **Main-Thread Ownership**: Keep `winit`, `wgpu` surface presentation, `tray-icon`, and `muda` strictly on the host main thread, keep `gpui-kit` isolated in its `--ui-panel` subprocess main thread over local IPC, and run `axum`/gRPC on `ravatar-core`'s dedicated Tokio runtime.
7. **Verification Integrity**: Keep `ravatar-rig` mathematical/geometric invariants (rest-pose identity, mirror symmetry, strictly positive Jacobian / anti-folding, eye-socket lock, chin tracking, nose parallax) and all workspace tests honest and passing without relaxing geometric bounds or hardcoding outputs.
