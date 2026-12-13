# `ravartar-rig-ref` (JS Reference Core)

Pure, deterministic mathematical reference extracted directly from:
`../virtuber/.agents/skills/nano-banana-live2d/assets/viewer/runtime.js`

This package serves as the ground-truth behavioral specification for porting the Live2D-style web rig math, mesh deformation, spring physics, expression presets, and view transforms into `crates/ravartar-rig` using `rust-anything`.

> Note: This implements a Live2D-style 2D mesh-deformed web/desktop character rig (using Nano Banana 3 separated layers). It is **not** affiliated with Live2D Inc. and does not use the Cubism SDK or `.moc3` format.

## Smoke Test

```sh
node test_smoke.mjs
```

## `rust-anything` Verification Workflow

Run from `/Users/suapapa/ws_suapapa/ravartar`:

```sh
rust-anything analyze ref/rig-js --json
rust-anything bridge ref/rig-js rig_core.mjs --end-state scaffold -o rust/units/rig-core-rs
rust-anything record rust/units/rig-core-rs --float-tolerance 1e-6 --from-tests -- node test_smoke.mjs
rust-anything build rust/units/rig-core-rs
rust-anything diff rust/units/rig-core-rs
rust-anything gate rust/units/rig-core-rs
```
