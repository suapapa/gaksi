# Prompts & `character_spec.json` Schema (`skills/ravatar-vrm`)

## 1. Nano Banana 3 Master Generation Prompt (Path A1: `--prompt`)

Use when generating a front character reference sheet from a text description:

```text
Clean, high-resolution anime / Korean webtoon character illustration of: <USER_DESCRIPTION>.
Front-facing neutral standing pose (upper body down to upper thighs, arms relaxed slightly outward in a gentle A-pose, hands clear of the torso and face).
Clean, even studio lighting with crisp cel shading, clear uncluttered flat light-grey background (#F0F0F2), sharp lineart, both eyes open and unobstructed, relaxed closed gentle smile, clear hairline and full hair silhouette, clear outfit details and logos.
No text labels, no watermarks, no props blocking the face or chest.
```

## 2. Photo / Illustration Normalization Prompt (Path A2: `--ref <photo> --normalize`)

Use when the user supplies a real photo, angled selfie, or busy illustration:

```text
Redraw the person/character from the reference image as a clean, cohesive anime / Korean webtoon VTuber character portrait while preserving their exact facial identity, eye shape, brow shape, hairstyle, hair parting, hair color, skin tone, and outfit details.
Front-facing symmetric neutral standing pose (upper body to upper thighs, relaxed A-pose arms, both eyes open, gentle relaxed smile).
Flat even studio lighting, clean light-grey background (#F0F0F2), unobstructed hairline and face, crisp details, zero text or watermarks.
```

## 3. Optional 3-View Turnaround Prompt (`turnaround`)

Use when back hair or rear clothing details are ambiguous from the front master alone:

```text
Character design turnaround sheet matching the exact character from the reference image: three views side by side (front view, left 90-degree side profile, 180-degree back view) in the exact same outfit, hairstyle, proportions, and colors.
Flat neutral studio lighting, clean light-grey background (#F0F0F2), relaxed A-pose, zero extra props or text.
```

## 4. Gemini Vision Extraction Prompt (`analyze`)

Used by `vrm_pipeline.mjs analyze` (`gemini-2.5-flash` with `responseMimeType: "application/json"`):

```text
Analyze this character portrait carefully and return ONLY a valid JSON object matching the Ravatar VRM character_spec/v1 schema below.
Be visually precise about hair parting, bangs, length, outward vs inward tips, eye vertical aspect ratio, brow thickness, lip color, open vs closed outerwear, inner shirt graphics, skirt vs trousers, and accessories.
Measure normalized facial ratios carefully relative to the character's head bounding box (0..1):
- eyeLineRatio: vertical distance from chin up to eye center divided by head height (typically 0.40 for childlike anime, 0.45-0.49 for mature semi-anime/webtoon)
- eyeAspect: eye opening height divided by eye opening width (typically 0.52-0.62 for sleek almond, 0.72-0.85 for round anime)
- eyeSpacingRatio: distance between left/right eye centers divided by head width (typically 0.43-0.52)
- jawWidthRatio: jaw width at mouth level divided by head width at eyes (typically 0.68-0.78)
- mouthHeightRatio: distance from chin up to mouth center divided by head height (typically 0.14-0.20)
```

## 5. `character_spec.json` Schema (`ravatar-vrm-spec/v1`)

```json
{
  "schema": "ravatar-vrm-spec/v1",
  "slug": "rs-homin-3d",
  "sourcePath": "assets/characters/rs-homin",
  "masterImage": "assets/characters/rs-homin/master.png",
  "partsDir": "assets/characters/rs-homin/parts",
  "archetype": "anime_female",
  "meta": {
    "name": { "ko": "RS-Homin 3D", "en": "RS-Homin 3D", "ja": "RS-Homin 3D", "zh": "RS-Homin 3D" },
    "intro": { "ko": "...", "en": "...", "ja": "...", "zh": "..." }
  },
  "palette": {
    "skin": "#FCE0C8",
    "skinShade": "#E5B49A",
    "blush": "#F49482",
    "lip": "#E8826E",
    "hairBase": "#4A332A",
    "hairShade": "#2B1B15",
    "hairHighlight": "#9E6E58",
    "irisTop": "#3B2218",
    "irisBottom": "#C98552",
    "eyelash": "#2B1812",
    "brow": "#4C3227",
    "topPrimary": "#285AB8",
    "topShade": "#183980",
    "topInner": "#F3EBDC",
    "bottomPrimary": "#343740",
    "shoePrimary": "#2B5DB8",
    "shoeSole": "#F2F4F8",
    "accent": "#4DAEE8"
  },
  "face": {
    "eyeLineRatio": 0.476,
    "eyeAspect": 0.571,
    "eyeSpacingRatio": 0.494,
    "jawWidthRatio": 0.75,
    "mouthHeightRatio": 0.176,
    "mouthSmile": 0.65,
    "browThickness": 1.35,
    "doubleEyelid": true,
    "noseIntensity": 0.25
  },
  "hair": {
    "style": "center_part_bob",
    "partStyle": "center",
    "bangsStyle": "curtain_open",
    "length": 0.265,
    "outwardFlick": 0.85,
    "volume": 1.05,
    "crownLift": 0.014,
    "ahoge": false,
    "wispySideStrands": true
  },
  "outfit": {
    "top": "open_hoodie_tee",
    "bottom": "pleated_skirt",
    "shoes": "sneakers",
    "socks": "white_crew",
    "hasDrawstrings": true,
    "hasZipper": true,
    "hasChestBadge": true,
    "hasSleeveCircuits": true,
    "hasTeeGraphic": true
  },
  "accessories": [
    { "id": "Acc_Watch", "type": "watch", "optional": false, "visible": true, "color": "#262A33" },
    { "id": "Acc_IdBadge", "type": "id_badge", "optional": false, "visible": true, "label": { "ko": "사원증", "en": "ID badge", "ja": "社員証", "zh": "工牌" } },
    { "id": "Acc_SantaHat", "type": "santa_hat", "optional": true, "visible": false, "label": { "ko": "산타 모자", "en": "Santa hat", "ja": "サンタ帽", "zh": "圣诞帽" } }
  ]
}
```
