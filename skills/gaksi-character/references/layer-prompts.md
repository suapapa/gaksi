# Master templates, profile.json and part layers

## Contents
- Master template (idea input)
- Normalize template (image input)
- profile.json
- Fine split (17 parts + nose)
- Part layers and the three generation methods
- Why face layers are generated on a zoomed crop

## Master template (idea input)

The user's idea can be in any language; the prompt is always English. `<character>` describes looks only
(hair style and colour, eyes, outfit, accessories), not actions or scenery.

```text
Original anime character illustration made as a Live2D rigging reference. Upper-body portrait from the top of
the head to the waist; the face is large, about one third of the canvas width, with clear margin above the hair.
Perfectly front-facing, symmetrical neutral pose, looking straight at the viewer, both eyes fully open and
clearly visible (bangs must not cover the eyes), gentle closed-mouth smile, arms relaxed down and slightly away
from the torso, no hands near the face. Character: <character>. Clean cel shading, crisp <colour> lineart, even
soft studio lighting. Flat solid light grey #E6E6E6 background, no shadow, no props, no text.
```

```bash
node --env-file=.env $P generate --out master.png --background opaque --prompt "<prompt above>"
```

- Defaults are `--ratio 3:4 --size 2K`, which yields `1752×2336`; every later layer must match it.
- For long hair or twin tails, state where they hang ("hang down on both sides of the body, clearly separated
  from the face").
- Half-closed eyes or an open mouth in the master make iris completion and closed-mouth extraction harder.

## Normalize template (image input)

Use when `prepare` reports `flatBackground: false`, or the image is not front-facing, a hand covers the
face, or the character holds something.

```text
Redraw the character from the reference illustration as a clean Live2D rigging reference sheet. STRICT
PRESERVATION: keep the exact same character identity, face, eye shape and colour, hairstyle and hair colour,
<headwear / accessories>, outfit design and colours, and the exact same anime art style, lineart weight and
shading. CHANGE ONLY THE POSE AND SETTING: perfectly front-facing, symmetrical upright upper-body pose from the
top of the head to the waist, looking straight at the viewer, both eyes fully open and visible, gentle
closed-mouth smile, both arms relaxed down and slightly away from the torso with nothing held in the hands and
no hands near the face, hair falling naturally. Even soft studio lighting. Flat solid light grey #E6E6E6
background with no shadow, no props and no text.
```

```bash
node $P prepare --input <user image> --out input/prepared.png
node --env-file=.env $P generate --ref input/prepared.png --out master.png --background opaque --prompt "<prompt above>"
```

Compare `master.png` with the original side by side: face, hair, outfit and style must read as the same
character.

## profile.json

Gaksi supports four UI languages (`ko`, `en`, `ja`, `zh`, with `ko` default) and foreground `nose`
parallax (`depth = 0.62`, `z = 48`):

```json
{
  "tier": "standard",
  "name":  { "ko": "아오이", "en": "Aoi", "ja": "あおい", "zh": "小葵" },
  "intro": { "ko": "…", "en": "…", "ja": "…", "zh": "…" },
  "baseline": {
    "skin": "warm light peach skin with soft pink blush on both cheeks, cel shaded",
    "jaw": "thin dark-brown lineart along the jaw, same weight as the reference"
  },
  "faceBox": { "cx": 0.5, "cy": 0.21, "w": 0.5 },
  "extras": [
    {
      "id": "twin_tails",
      "role": "hair_tail",
      "z": "behind_body",
      "label": { "ko": "트윈테일", "en": "Twin tails", "ja": "ツインテール", "zh": "双马尾" },
      "removeHint": "the two long twin tails that hang below the red ribbons (keep the red ribbons themselves in the front hair)",
      "prompt": "Extract ONLY the two long twin tails ... Amodally complete the parts hidden behind the arms and the body."
    },
    {
      "id": "nose",
      "role": "nose",
      "z": 48,
      "depth": 0.62,
      "label": { "ko": "코", "en": "Nose", "ja": "鼻", "zh": "鼻子" },
      "removeFrom": ["head_base"],
      "removeHint": "the nose line and nose shadow",
      "prompt": "Extract ONLY the small nose (its lineart and subtle shadow) at its exact position and size. Remove all skin, eyes, mouth, hair and background."
    }
  ],
  "layerNotes": { "front_hair": "Include both red hair ribbons and the short tufts just above them." },
  "tuning": { "headTurn": 1, "hairSwing": 1, "breath": 1 }
}
```

| Field | Required | Notes |
| --- | --- | --- |
| `tier` | no | `standard` (default) or `lite` |
| `name` / `intro` | yes | `{ ko, en, ja, zh }` localized metadata (shown in Gaksi Control Panel and Tray) |
| `faceBox` | yes | Head crop `{ cx, cy, w }` normalized to master; height follows 3:4. Cover hair top, headwear and chin (`w` typically `0.45`–`0.55`) |
| `baseline` | recommended | Added to `head_base` prompt; reduces skin drift and heavy jawlines |
| `extras` | as needed | See roles below |
| `layerNotes` | as needed | Appended to one layer's prompt (e.g. which layer owns a hair ornament; no neck-plug boilerplate needed—the base `body` prompt and `clean` handle it) |
| `layerPrompts` | as needed | Replaces one base layer's prompt (alignment guard is still prepended) |
| `tuning` | no | `{ headTurn, hairSwing, breath }` multipliers (default `1`) |

### `extras` roles

| role | Motion in Gaksi | Examples |
| --- | --- | --- |
| `hair_tail` | Follows head; swings strongly from top edge | twin tails, ponytail, long locks |
| `accessory_head` | Follows head; springs around bottom centre | headphones, hats, hairbands, ahoge, animal ears |
| `accessory_body` | Follows body; swings from top edge | cape hem, tail, hanging charms |
| `side_lock` | Follows head; sways from top edge in front of face | long front side locks |
| `arm` | Follows body; rigid pendulum from shoulder (`crop` top centre) | whole sleeve with hand (`arm_L`, `arm_R`) |
| `nose` | Follows head with foreground parallax (`z: 48`, `depth: 0.62`), generated on `faceBox` crop | distinct anime nose line / nose shadow |

`z` keywords: `behind_back_hair` (`5`), `behind_body` (`15`), `above_body` (`25`), `nose` (`48`),
`above_front_hair` (`70`), or an explicit number (arms `23`/`24`, side locks `65`/`66`, ribbon `71`/`72`,
ahoge `73`).

`removeHint` is appended to every part layer (or only those in `removeFrom`) so they leave the extra out.
It is never appended to `cutout` or `edit-cut` layers (`eyes_closed`, `mouth_open`). Optional `label`
(`{ ko, en, ja, zh }`) names the part in Gaksi's Part Checklist; `depth` and `swing` override role defaults.

### Fine split (17+ parts, like `rs-homin-bob`)

For a detailed Gaksi rig, add extras and regenerate only the parent layers they split out of:
- `arm_L` / `arm_R` (`arm`, `z: 23`/`24`, `removeFrom: ["body"]`) + `layerPrompts.body` asking for torso without arms
- `nose` (`nose`, `z: 48`, `depth: 0.62`, `removeFrom: ["head_base"]`)
- Optional `side_lock_L` / `side_lock_R` (`side_lock`, `removeFrom: ["front_hair", "body"]`), `ahoge` (`accessory_head`, `swing: 2.2`), `ribbon_bow` / `ribbon_tails`

Note: Nano Banana 3 occasionally swaps left and right arms; inspect `sheets/layers-breakdown.jpg` and swap
`layers/raw/arm_L.png` and `layers/raw/arm_R.png` before running `clean` if needed.

## Part layers and the three generation methods

Every transparent-layer prompt starts with an alignment guard (`GUARD`) prepended by `gaksi_pipeline.mjs`.

| Layer | Tier | Method | Generated on | Purpose |
| --- | --- | --- | --- | --- |
| `cutout` | both | transparent extraction | full canvas | Whole-character silhouette, used only to clip other layers; never exported |
| `back_hair` | both | transparent extraction + completion | full canvas | Hair behind head, amodally filled behind face and neck; if it ends at the shoulders, continue it behind the torso so swing does not show a cut edge |
| `body` | both | transparent extraction + completion | full canvas | Body; neck extended ~7–8% (~1/3 head height) as a smooth lineless shaded neck plug with zero chin cutout/outline (guarded in `clean`, checked by `A9`) |
| `head_base` | both | transparent extraction + completion | head crop | Bare head without eyes/brows/mouth/bangs (preserves blush & subtle eyelid shading) |
| `eye_white` | both | transparent extraction | head crop | Neutral sclera, dark lashes & eyelid crease only (zero bright eyeshadow/skin; guarded in `clean`, checked by `A10`; used by `part.wgsl` as the iris mask) |
| `iris` | both | transparent extraction + completion | head crop | Irises completed as full circles or ellipses by painting the parts hidden behind the eyelids |
| `eyes_closed` | standard | full-image edit → difference cut | head crop | Closed-eye patch |
| `brows` | standard | transparent extraction + completion | head crop | Eyebrows, completed behind bangs (drawn twice in Gaksi: z=45 and 50% over front hair) |
| `nose` | optional | transparent extraction | head crop | Separate nose layer with foreground parallax (`depth: 0.62`) |
| `mouth_closed` | both | transparent extraction | head crop | Closed mouth; also anchors `mouth_open` edit-cut |
| `mouth_open` | standard | full-image edit → difference cut | head crop | Open-mouth patch clamped below `nose` with stray islands stripped (`clean` guard, checked by `A7`) |
| `front_hair` | both | transparent extraction | full canvas | Bangs, crown and side locks in front of face; if ears and the jaw are fully visible, keep them uncovered and leave back-hair strands on `back_hair` so swing does not cover the ears or chin |

**Transparent extraction**: `background: transparent` asks Nano Banana 3 for native RGBA. If an image comes
back without true transparency (or if the Gemini endpoint model omits `imageConfig.background`), `clean`
automatically falls back to border flood-fill keying and reports an `A1 WARN` (`keyedFallback`).

**Full-image edit → difference cut (`edit-cut`)**: `eyes_closed` and `mouth_open` run as opaque full-crop
edits so framing stays locked, and `clean` cuts the changed pixels inside feathered ellipses clamped to the
eroded `head_base` interior.

**Silhouette clip**: `lock` uses the `cutout` alpha (1 px dilated) to clip stray pixels outside the character
silhouette. A `back_hair` extension behind the torso survives this clip because it sits inside the body
silhouette; hair invented outside the character is removed.

**Iris and hair completion** (already in the base prompts written by `plan`; keep these rules if you override
`layerPrompts`):
- `iris`: paint the eyelid-occluded rim so each iris is a full circle or ellipse, never a crescent or a flat lid cut.
- `back_hair`: when the hair ends at the shoulder line, continue it behind the torso. Do not lengthen a short cut that ends above the shoulders.
- `back_hair` under headwear: a hat/cap/headband/headphones hides the crown, so the reference cannot show that hair. Paint the whole hidden scalp anyway — a continuous cap of hair from the crown over the back of the skull down to the nape, then merge it into the visible hair — so `back_hair` is a complete head of hair on its own. Otherwise hiding the headwear extra leaves a bald patch (skin-coloured `head_base` shows through). Never leave the area empty, and never cut the hair along the brim or band outline.
- `head_base`: the skull top stays plain smooth skin under headwear (no painted hair, headwear removed).
- `front_hair`: the headwear sits above this layer; keep the visible bangs/crown/side locks, but do not paint the hair the headwear covers — that belongs to `back_hair`.
- `front_hair`: treat back hair in the master as `back_hair`. When the ears and jaw are fully visible, do not add strands or a hair outline that would cover them while the front hair swings.

### Headwear (hat, cap, beret, headphones, hood)

The headwear is an `accessory_head` extra, so it can be toggled off in the Part Checklist. The user must end up
with a full head of hair when it is off:
- `extras[]`: `role: "accessory_head"`, `z: "above_front_hair"` (a hat/cap covers the bangs; `71`–`73` for a
  ribbon or ahoge), `removeFrom: ["back_hair", "front_hair", "head_base"]`, and a `removeHint` naming the item
  ("the red knit santa hat and its white fur trim"). `plan` appends the amodal fill rule to `back_hair` automatically
  whenever a `removeHint`/extra applies there.
- `back_hair`: must be generated with the hat removed *and* the hidden hair painted in; check the garment-free
  layer still shows a closed hairline-to-nape shape before you run `clean`.
- `front_hair`: only the bangs and locks that are visible outside the brim.
- Silhouette clip: painted hair under the hat sits inside the `cutout` alpha (which includes the hat), so it
  survives the clip; hair invented outside the character is removed.

## Why face layers are generated on a zoomed crop

On a full 3:4 canvas where the head is only ~330–500 px wide, Nano Banana 3 often zooms and re-frames
isolated small features (`head_base`, `eye_white`, `iris`, `nose`), ruining registration. Cropping around
`faceBox`, scaling to `1752×2336`, generating on the zoomed crop, and pasting back cuts registration drift
from ~30 down to 2–8 and doubles facial feature resolution.
