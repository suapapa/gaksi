# Ravatar native WebGPU runtime

Ravatar (`ravatar`) renders a character package directly via native Rust `wgpu` + `winit` + GPUI (`gpui-kit`)
(zero WebView, zero Tauri/Electron, zero Cubism `.moc3` SDK).

## Character package contract (`model.yaml`)

`build` packages `rig.yaml`, `layers/locked/*.png`, and `master.png` into a self-contained directory (or `.zip` archive)
discovered by `ravatar-core::discover_characters()` (such as `~/Library/Application Support/dev.homin.ravatar/characters/<slug>/` or `assets/characters/<slug>/`):

```yaml
schema: ravatar-character/v1
width: 1752
height: 2336
meta:
  name: { ko: "…", en: "…", ja: "…", zh: "…" }
  intro: { ko: "…", en: "…", ja: "…", zh: "…" }
  generatedBy: Nano Banana 3 via Gemini API
  tier: standard
landmarks:
  head: { x: 622, y: 311, w: 516, h: 613 }
  headCenter: { x: 880, y: 629.76 }
  face: { rx: 216.72, ry: 306.5 }
  headPivot: { x: 880, y: 899.48 }
  eyeLine: 632
  eyeL: { x: 678, y: 592, w: 140, h: 80 }
  eyeR: { x: 933, y: 592, w: 139, h: 80 }
  irisL: { x: 735, y: 609, w: 63, h: 60 }
  irisR: { x: 953, y: 609, w: 64, h: 60 }
  browL: { x: 677, y: 546, w: 146, h: 30 }
  browR: { x: 924, y: 545, w: 147, h: 28 }
  closedL: { x: 667, y: 557, w: 156, h: 129 }
  closedR: { x: 929, y: 556, w: 152, h: 120 }
  cheekL: { x: 640, y: 710, w: 120, h: 70 }   # optional blush region (center + rx=w/2, ry=h/2)
  cheekR: { x: 1000, y: 710, w: 120, h: 70 }
  mouth: { x: 811, y: 798, w: 131, h: 37 }
  mouthOpen: { x: 807, y: 784, w: 140, h: 97 }
  nose: { x: 849, y: 693, w: 61, h: 75 }
  body: { x: 434, y: 837, w: 885, h: 1499 }
  neckY: 924
  hairTop: 224
  frontHair: { x: 529, y: 224, w: 699, h: 628 }
  backHair: { x: 530, y: 234, w: 697, h: 719 }
parts:
  - id: iris
    role: iris
    z: 41
    rest: true
    crop: { x: 729, y: 603, w: 294, h: 73 }
    src: parts/iris.webp
tuning: { headTurn: 1, hairSwing: 1, breath: 1 }
```

- `L` / `R` mean **screen left and right**, not the character's anatomical left and right.
- `landmarks.cheekL` / `landmarks.cheekR` (`{ x, y, w, h }`, optional) override the auto-derived cheek blush centers and elliptical radii (`rx = w/2`, `ry = h/2`); `tuning.blush` (`{ offsetX, offsetY, rx, ry, angle, softness, intensity, color }`, all optional) further adjusts position, ellipse shape/tilt, falloff, strength, and RGB/hex color.
- `optional` (`bool`, default `false`) on a `parts[]` entry starts that layer unequipped (`visible: false`) until the user enables it in the Parts panel or via REST/gRPC.
- `src` must be a safe relative path (`parts/<id>.webp`); `data:` URIs, `..` traversal, and `\` are rejected.
- `master.png` should match `model.width × model.height` so `ravatar-core` crops the exact `landmarks.head`
  region for the macOS menu bar tray icon (`44×44` RGBA).

## Parameters (14) & settings (4)

| Parameter | Range | Default | Meaning |
| --- | --- | --- | --- |
| `ax` / `ay` | `-1.0 ..= 1.0` | `0.0` | Head turn / nod (2.5D spherical bulge + depth parallax) |
| `az` | `-15.0 ..= 15.0` | `0.0` | Head tilt (degrees); hanging hair fades roll below pivot |
| `bx` / `bz` | `-1.0 ..= 1.0` | `0.0` | Body sway / torso twist |
| `eyeL` / `eyeR` | `0.0 ..= 1.2` | `1.0` | Eye openness (`> 1.0` widens for surprised) |
| `ebx` / `eby` | `-1.0 ..= 1.0` | `0.0` | Pupil gaze X / Y (disk-normalized) |
| `browY` / `browA` | `-1.0 ..= 1.0` | `0.0` | Eyebrow height / frown angle |
| `mOpen` | `0.0 ..= 1.0` | `0.0` | Mouth openness |
| `mForm` | `-1.0 ..= 1.0` | `0.15` | Mouth corner curve (`-` frown, `+` smile) |
| `cheek` | `0.0 ..= 1.0` | `0.0` | Cheek blush intensity (GPU Gaussian blush on `head_base`) |

Settings (`0.0 ..= 2.0`, UI wind slider `0.0 ..= 1.5`): `breath` (`1.0`), `physics` (`1.0`), `hair` (`1.0`),
`wind` (`0.0`).

## Part roles (`PartRole` in `ravatar-rig`)

| Role | Default `z` | Depth | Grid (`cols×rows`) | Motion & shader behaviour |
| --- | --- | --- | --- | --- |
| `back_hair` | `10` | `-0.5` | `26×32` | Reverse head parallax, 4-substep spring (`30, 4.2`), gravity fade |
| `body` | `20` | `0.0` | `28×36` | Breathing sine (`3.6s`), sway, twist, hop impulse |
| `arm` | `23`/`24` | `0.0` | `12×28` | Rigid pendulum around shoulder (`crop` top centre), spring (`20, 4.4`) |
| `head_base` | `30` | `0.0` | `24×24` | 2.5D head warp + GPU cheek blush shader |
| `eye_white` | `40` | `0.55` | `24×8` | Blink squash around `62%` height; provides alpha/luma iris mask |
| `iris` | `41` | `0.55`* | `20×10` | Gaze offset masked inside `eye_white` via `inv_blink_xform` (*uses `eye_white` depth when present, else `0.62`) |
| `eyes_closed` | `42` | `0.55` | `16×6` | Cross-fades in below `0.2` eye openness |
| `brows` | `45` | `0.58` | `16×4` | Height + tilt; drawn a second time at `50%` alpha over `front_hair` |
| `nose` | `48` | `0.62` | `6×6` | Foreground parallax on head warp (`depth = 0.62`) |
| `mouth_closed` | `50` | `0.5` | `12×4` | Corner smile/frown curve; cross-fades out above `0.06` `mOpen` |
| `mouth_open` | `51` | `0.5` | `12×10` | Vertical jaw opening + corner bend; cross-fades in `0.04..0.2` |
| `front_hair` | `60` | `0.35` | `28×28` | Head warp + forehead-down spring (`46, 5.5`) + travelling wind wave |
| `hair_tail` | extra | `-0.25` | `10×30` | Strong sway from own top edge (`24, 3.4`) |
| `side_lock` | extra | `0.3` | `12×34` | Follows head, sways from top edge (`32, 4.0`) |
| `accessory_head` | extra | `0.25` | `12×12` | Springs around bottom centre (`64, 5.2`) |
| `accessory_body` | extra | `0.0` | `14×20` | Follows body, sways from top edge (`38, 4.6`) |

## Expressions, motions, shortcuts & CLI

- **Expressions**: `normal`, `smile`, `tsun`, `shy`, `wink`, `surprised`, `angry`, `sleepy`
- **Motions**: `nod`, `tilt`, `talk` (toggle), `breeze`, `hop`
- **Overlay interactions**: Left click (hop + 1.3s reaction), Left drag / `Option+Drag` (move window),
  Right drag (pan), Wheel (zoom `0.6×`–`3.0×`), Double-click (reset view)
- **Shortcuts**: `w` wireframe, `e` exploded layer breakdown, `Space` hop, `Cmd+,` Control Panel,
  `Cmd+Shift+T` Click-Through toggle
- **Relevant CLI flags**:
  - `--character <DIR_OR_ZIP>`: load character package directory or `.zip` archive containing `model.yaml`
  - `--control-panel`: open native GPUI control panel (`ko` / `en` / `ja` / `zh`) on startup
  - `--transparent` / `--opaque`: transparent borderless overlay vs opaque window
  - `--headless --api-bind 127.0.0.1:7780`: simulation + localhost REST API without GUI/tray (see `docs/API.md`)
  - `--render-snapshot <PNG> [--snapshot-expr ...] [--snapshot-params '<JSON>'] [--snapshot-bg transparent|dark|studio|green] [--snapshot-wire] [--snapshot-layers] [--snapshot-width 520] [--snapshot-height 680]`
