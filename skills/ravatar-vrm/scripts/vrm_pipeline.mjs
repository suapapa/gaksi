#!/usr/bin/env node
/**
 * Ravatar VRM 1.0 3D Avatar Pipeline (`skills/ravatar-vrm`)
 *
 * Subcommands:
 *   setup-base   Bootstrap/verify CC0 1.0 VRM Base Mesh Kit cache
 *   generate     Generate or normalize a front master portrait via Nano Banana 3 (Gemini API)
 *   turnaround   Generate a 3-view reference turnaround sheet via Nano Banana 3
 *   analyze      Build `character_spec.json` from `--from-ravatar <dir|zip>` or `--input <image>`
 *   textures     Synthesize high-likeness UV textures via `synthesize_textures.py`
 *   assemble     Build VRM 1.0 + `model3d.yaml` in headless Blender 5.x and compact buffers
 *   validate     Static contract & integrity audit of `avatar.vrm` + `model3d.yaml`
 *   package      Bundle `<slug>/avatar.vrm`, `model3d.yaml`, `thumbnail.png` into `.zip`
 */

import fs from 'node:fs';
import fsp from 'node:fs/promises';
import os from 'node:os';
import path from 'node:path';
import process from 'node:process';
import { fileURLToPath } from 'node:url';
import { parseArgs, promisify } from 'node:util';
import { execFile, execFileSync } from 'node:child_process';
import sharp from 'sharp';
import YAML from 'yaml';

const HERE = path.dirname(fileURLToPath(import.meta.url));
const execFileAsync = promisify(execFile);
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const clamp = (v, lo, hi) => (v < lo ? lo : v > hi ? hi : v);

const GEMINI_API_BASE = process.env.GEMINI_API_BASE || 'https://generativelanguage.googleapis.com';
const DEFAULT_IMAGE_MODEL = process.env.GEMINI_IMAGE_MODEL || process.env.GEMINI_MODEL || 'gemini-nano-banana-3';
const DEFAULT_VISION_MODEL = process.env.GEMINI_VISION_MODEL || 'gemini-2.5-flash';
const REQUEST_TIMEOUT_MS = 300_000;

const CC0_BASE_ASSETS = [
  {
    name: 'Sendagaya_Shino.vrm',
    localFallback: '/tmp/ravatar_vrm_build/cc0/Sendagaya_Shino.vrm',
    url: 'https://raw.githubusercontent.com/madjin/vrm-samples/master/vroid/beta/Sendagaya_Shino.vrm',
    license: 'CC0-1.0',
  },
  {
    name: 'whitehoodie_tpose.glb',
    localFallback: '/tmp/ravatar_vrm_build/cc0/whitehoodie_tpose.glb',
    url: 'https://raw.githubusercontent.com/madjin/vrm-samples/master/vroid/beta/clothes/whitehoodie_tpose.glb',
    license: 'CC0-1.0',
  },
];

const REQUIRED_HUMANOID_BONES = [
  'hips', 'spine', 'chest', 'neck', 'head',
  'leftUpperArm', 'leftLowerArm', 'leftHand',
  'rightUpperArm', 'rightLowerArm', 'rightHand',
  'leftUpperLeg', 'leftLowerLeg', 'leftFoot',
  'rightUpperLeg', 'rightLowerLeg', 'rightFoot',
];

function defaultBaseKitDir(explicit) {
  if (explicit) return path.resolve(explicit);
  if (process.env.RAVATAR_VRM_CACHE) return path.resolve(process.env.RAVATAR_VRM_CACHE);
  return path.join(os.homedir(), '.cache', 'ravatar-vrm', 'base-kit');
}

function getGeminiApiKey() {
  const key = process.env.GEMINI_API_KEY || process.env.GOOGLE_API_KEY;
  if (!key) {
    throw new Error('Missing GEMINI_API_KEY (or GOOGLE_API_KEY). Pass via `node --env-file=.env ...` or environment.');
  }
  return key;
}

function findBlenderBin(explicit) {
  const candidates = [];
  if (explicit) candidates.push(explicit);
  if (process.env.BLENDER_BIN) candidates.push(process.env.BLENDER_BIN);
  if (process.platform === 'darwin') {
    // Always prefer the macOS app-bundle binary directly (Homebrew symlink breaks _bpy_types lookup)
    candidates.push('/Applications/Blender.app/Contents/MacOS/Blender');
    candidates.push(path.join(os.homedir(), 'Applications/Blender.app/Contents/MacOS/Blender'));
  }
  for (const c of candidates) {
    if (c && fs.existsSync(c)) return c;
  }
  try {
    const cmd = process.platform === 'win32' ? 'where' : 'which';
    const found = execFileSync(cmd, ['blender'], { encoding: 'utf8' }).trim().split(/\r?\n/)[0];
    if (found) return found;
  } catch { /* not on PATH */ }
  throw new Error(
    'Could not locate Blender 5.x binary. Install Blender (`/Applications/Blender.app` on macOS) or pass --blender / BLENDER_BIN.'
  );
}

function rgbToHex(r, g, b) {
  const f = (x) => clamp(Math.round(x), 0, 255).toString(16).padStart(2, '0');
  return `#${f(r)}${f(g)}${f(b)}`.toUpperCase();
}

function darkenHex(hex, factor = 0.72) {
  const m = /^#?([0-9a-f]{6})$/i.exec(hex || '');
  if (!m) return '#222222';
  const n = parseInt(m[1], 16);
  return rgbToHex(((n >> 16) & 255) * factor, ((n >> 8) & 255) * factor, (n & 255) * factor);
}

function normalizeSlug(raw) {
  return String(raw || 'avatar-3d')
    .trim()
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, '-')
    .replace(/^-+|-+$/g, '') || 'avatar-3d';
}

function ensure3dSuffix(text) {
  const s = String(text || '').trim();
  if (!s) return 'Avatar 3D';
  return /\b3d\b/i.test(s) ? s : `${s} 3D`;
}

// ---------------------------------------------------------------------------
// Gemini API helpers (Image generation + Vision JSON extraction)
// ---------------------------------------------------------------------------
async function fileToInlineData(imgPath) {
  const buf = await fsp.readFile(imgPath);
  const ext = path.extname(imgPath).toLowerCase();
  const mimeType =
    ext === '.jpg' || ext === '.jpeg' ? 'image/jpeg'
      : ext === '.webp' ? 'image/webp'
        : 'image/png';
  return { mimeType, data: buf.toString('base64') };
}

async function generateImageGemini(prompt, refPaths = [], opts = {}) {
  const key = getGeminiApiKey();
  const model = opts.model || DEFAULT_IMAGE_MODEL;
  const ratio = opts.ratio || '3:4';
  const quality = opts.quality || '2K';
  const endpoint = `${GEMINI_API_BASE.replace(/\/$/, '')}/v1beta/models/${encodeURIComponent(model)}:generateContent`;

  const parts = [{ text: prompt }];
  for (const p of refPaths) {
    parts.push({ inlineData: await fileToInlineData(p) });
  }
  const body = {
    contents: [{ role: 'user', parts }],
    generationConfig: {
      responseModalities: ['TEXT', 'IMAGE'],
      imageConfig: { aspectRatio: ratio, imageSize: quality },
    },
  };

  const backoff = [0, 3000, 8000, 15000];
  let bytes = null;
  for (let i = 0; i < backoff.length; i++) {
    if (backoff[i]) await sleep(backoff[i]);
    try {
      console.log(`  [gemini-image] requesting ${model} (${ratio}, ${quality}, refs=${refPaths.length})`);
      const res = await fetch(endpoint, {
        method: 'POST',
        headers: { 'x-goog-api-key': key, 'Content-Type': 'application/json' },
        body: JSON.stringify(body),
        signal: AbortSignal.timeout(REQUEST_TIMEOUT_MS),
      });
      const text = await res.text();
      let payload = null;
      try { payload = JSON.parse(text); } catch { /* keep raw */ }
      if (!res.ok) {
        const msg = payload?.error?.message || text;
        const err = new Error(`HTTP ${res.status}: ${String(msg).slice(0, 300)}`);
        err.status = res.status;
        throw err;
      }
      for (const cand of payload?.candidates || []) {
        for (const p of cand?.content?.parts || []) {
          const data = p?.inlineData?.data || p?.inline_data?.data;
          if (data) {
            bytes = Buffer.from(data, 'base64');
            break;
          }
        }
        if (bytes) break;
      }
      if (bytes) break;
      console.warn(`  [gemini-image] response had no image; retrying`);
    } catch (err) {
      const c = err?.status;
      if ((c >= 400 && c < 500 && ![408, 409, 429].includes(c)) || i === backoff.length - 1) throw err;
      console.warn(`  [gemini-image] attempt ${i + 1} failed: ${err.message}; retrying`);
    }
  }
  if (!bytes) throw new Error(`No image returned from Gemini (${model})`);
  return bytes;
}

async function analyzeImageWithGeminiVision(imgPath, contextHint = '') {
  const key = getGeminiApiKey();
  const model = DEFAULT_VISION_MODEL;
  const endpoint = `${GEMINI_API_BASE.replace(/\/$/, '')}/v1beta/models/${encodeURIComponent(model)}:generateContent`;

  const prompt = [
    'Analyze this character portrait carefully and return ONLY a valid JSON object matching the Ravatar VRM character_spec/v1 schema below.',
    'Be visually precise about hair parting, bangs, length, outward vs inward tips, eye vertical aspect ratio, brow thickness, lip color, open vs closed outerwear, inner shirt graphics, skirt vs trousers, and accessories.',
    'Measure normalized facial ratios relative to the character head bounding box (0..1):',
    '- eyeLineRatio: vertical distance from chin up to eye center divided by head height (0.40 childlike, 0.45-0.49 mature semi-anime/webtoon)',
    '- eyeAspect: eye opening height divided by width (0.52-0.62 sleek almond, 0.72-0.85 round anime)',
    '- eyeSpacingRatio: center-to-center distance between eyes divided by head width (0.43-0.52)',
    '- jawWidthRatio: jaw width at mouth level divided by head width at eyes (0.68-0.78)',
    '- mouthHeightRatio: vertical distance from chin up to mouth center divided by head height (0.14-0.20)',
    '',
    'Required JSON structure:',
    JSON.stringify({
      archetype: 'anime_female | anime_male',
      meta: {
        name: { ko: 'string', en: 'string', ja: 'string', zh: 'string' },
        intro: { ko: 'string', en: 'string', ja: 'string', zh: 'string' },
      },
      palette: {
        skin: '#HEX', skinShade: '#HEX', blush: '#HEX', lip: '#HEX',
        hairBase: '#HEX', hairShade: '#HEX', hairHighlight: '#HEX',
        irisTop: '#HEX', irisBottom: '#HEX', eyelash: '#HEX', brow: '#HEX',
        topPrimary: '#HEX', topShade: '#HEX', topInner: '#HEX',
        bottomPrimary: '#HEX', shoePrimary: '#HEX', shoeSole: '#HEX', accent: '#HEX',
      },
      face: {
        eyeLineRatio: 0.47, eyeAspect: 0.58, eyeSpacingRatio: 0.48,
        jawWidthRatio: 0.74, mouthHeightRatio: 0.175, mouthSmile: 0.65,
        browThickness: 1.25, doubleEyelid: true, noseIntensity: 0.25,
      },
      hair: {
        style: 'center_part_bob | full_bangs_bob | side_part_medium | parted_long | short_layered',
        partStyle: 'center | left | right | none',
        bangsStyle: 'curtain_open | full_bangs | side_swept',
        length: 0.265, outwardFlick: 0.8, volume: 1.05, crownLift: 0.014,
        ahoge: false, wispySideStrands: true,
      },
      outfit: {
        top: 'open_hoodie_tee | pullover_hoodie | casual_tee | blazer_shirt',
        bottom: 'pleated_skirt | slacks',
        shoes: 'sneakers | loafers',
        socks: 'white_crew | dark_crew',
        hasDrawstrings: true, hasZipper: true, hasChestBadge: false,
        hasSleeveCircuits: false, hasTeeGraphic: false,
      },
      accessories: [
        { id: 'Acc_Watch', type: 'watch', optional: false, visible: true, color: '#262A33' },
      ],
    }, null, 2),
    contextHint ? `\nAdditional context:\n${contextHint}` : '',
  ].join('\n');

  const inlineData = await fileToInlineData(imgPath);
  const body = {
    contents: [{ role: 'user', parts: [{ text: prompt }, { inlineData }] }],
    generationConfig: {
      responseMimeType: 'application/json',
      temperature: 0.2,
    },
  };

  console.log(`  [gemini-vision] analyzing ${imgPath} with ${model}`);
  const res = await fetch(endpoint, {
    method: 'POST',
    headers: { 'x-goog-api-key': key, 'Content-Type': 'application/json' },
    body: JSON.stringify(body),
    signal: AbortSignal.timeout(REQUEST_TIMEOUT_MS),
  });
  const text = await res.text();
  if (!res.ok) {
    throw new Error(`Gemini Vision HTTP ${res.status}: ${text.slice(0, 400)}`);
  }
  const payload = JSON.parse(text);
  const rawJson = (payload?.candidates?.[0]?.content?.parts || [])
    .map((p) => p.text || '')
    .join('')
    .trim();
  const cleaned = rawJson.replace(/^```json\s*/i, '').replace(/```\s*$/i, '').trim();
  return JSON.parse(cleaned);
}

// ---------------------------------------------------------------------------
// Deterministic RGBA color & geometry sampling for Path B (--from-ravatar)
// ---------------------------------------------------------------------------
async function readRawRgba(imgPath) {
  const { data, info } = await sharp(imgPath).ensureAlpha().raw().toBuffer({ resolveWithObject: true });
  return { data, width: info.width, height: info.height };
}

function sampleQuantileRgb(img, opts = {}) {
  const {
    x0 = 0, x1 = 1, y0 = 0, y1 = 1,
    alphaMin = 200,
    minLum = 0, maxLum = 255,
    minSat = 0,
    quantile = 0.5,
  } = opts;
  const { data, width, height } = img;
  const px0 = clamp(Math.floor(width * x0), 0, width - 1);
  const px1 = clamp(Math.ceil(width * x1), px0 + 1, width);
  const py0 = clamp(Math.floor(height * y0), 0, height - 1);
  const py1 = clamp(Math.ceil(height * y1), py0 + 1, height);

  const samples = [];
  const stepX = Math.max(1, Math.floor((px1 - px0) / 140));
  const stepY = Math.max(1, Math.floor((py1 - py0) / 140));
  for (let y = py0; y < py1; y += stepY) {
    for (let x = px0; x < px1; x += stepX) {
      const i = (y * width + x) * 4;
      const a = data[i + 3];
      if (a < alphaMin) continue;
      const r = data[i], g = data[i + 1], b = data[i + 2];
      const lum = 0.299 * r + 0.587 * g + 0.114 * b;
      const sat = Math.max(r, g, b) - Math.min(r, g, b);
      if (lum < minLum || lum > maxLum || sat < minSat) continue;
      samples.push({ r, g, b, lum });
    }
  }
  if (!samples.length) return null;
  samples.sort((a, b) => a.lum - b.lum);
  const idx = clamp(Math.floor(samples.length * quantile), 0, samples.length - 1);
  const bandStart = Math.max(0, idx - Math.max(3, Math.floor(samples.length * 0.05)));
  const bandEnd = Math.min(samples.length, idx + Math.max(4, Math.floor(samples.length * 0.05)));
  let sr = 0, sg = 0, sb = 0, n = 0;
  for (let k = bandStart; k < bandEnd; k++) {
    sr += samples[k].r; sg += samples[k].g; sb += samples[k].b; n++;
  }
  return [sr / n, sg / n, sb / n];
}

function measureAlphaWidthAtY(img, yNorm, alphaMin = 120) {
  const { data, width, height } = img;
  const y = clamp(Math.round(height * yNorm), 0, height - 1);
  let minX = width, maxX = -1;
  for (let x = 0; x < width; x++) {
    if (data[(y * width + x) * 4 + 3] >= alphaMin) {
      if (x < minX) minX = x;
      if (x > maxX) maxX = x;
    }
  }
  return maxX >= minX ? maxX - minX + 1 : 0;
}

function measureRectOpaqueRatio(img, x0, x1, y0, y1, alphaMin = 80) {
  const { data, width, height } = img;
  const px0 = clamp(Math.floor(width * x0), 0, width - 1);
  const px1 = clamp(Math.ceil(width * x1), px0 + 1, width);
  const py0 = clamp(Math.floor(height * y0), 0, height - 1);
  const py1 = clamp(Math.ceil(height * y1), py0 + 1, height);
  let hit = 0, total = 0;
  for (let y = py0; y < py1; y += 2) {
    for (let x = px0; x < px1; x += 2) {
      total++;
      if (data[(y * width + x) * 4 + 3] >= alphaMin) hit++;
    }
  }
  return total > 0 ? hit / total : 0;
}

function defaultSpec(slug) {
  return {
    schema: 'ravatar-vrm-spec/v1',
    slug,
    sourcePath: null,
    masterImage: null,
    partsDir: null,
    archetype: 'anime_female',
    meta: {
      name: { ko: ensure3dSuffix(slug), en: ensure3dSuffix(slug), ja: ensure3dSuffix(slug), zh: ensure3dSuffix(slug) },
      intro: {
        ko: `${ensure3dSuffix(slug)} 3D VRM 아바타.`,
        en: `${ensure3dSuffix(slug)} 3D VRM avatar.`,
        ja: `${ensure3dSuffix(slug)} 3D VRMアバター。`,
        zh: `${ensure3dSuffix(slug)} 3D VRM虚拟形象。`,
      },
    },
    palette: {
      skin: '#FEDEC2',
      skinShade: '#E5B49A',
      blush: '#F49482',
      lip: '#E8826E',
      hairBase: '#4E3A32',
      hairShade: '#311F19',
      hairHighlight: '#89675A',
      irisTop: '#3B2218',
      irisBottom: '#C98552',
      eyelash: '#2B1812',
      brow: '#4C3227',
      topPrimary: '#285AB8',
      topShade: '#183980',
      topInner: '#F3EBDC',
      bottomPrimary: '#343740',
      shoePrimary: '#2B5DB8',
      shoeSole: '#F2F4F8',
      accent: '#4DAEE8',
    },
    face: {
      eyeLineRatio: 0.465,
      eyeAspect: 0.60,
      eyeSpacingRatio: 0.48,
      jawWidthRatio: 0.74,
      mouthHeightRatio: 0.175,
      mouthSmile: 0.65,
      browThickness: 1.25,
      doubleEyelid: true,
      noseIntensity: 0.25,
    },
    hair: {
      style: 'center_part_bob',
      partStyle: 'center',
      bangsStyle: 'curtain_open',
      length: 0.265,
      outwardFlick: 0.85,
      volume: 1.05,
      crownLift: 0.014,
      ahoge: false,
      wispySideStrands: true,
    },
    outfit: {
      top: 'open_hoodie_tee',
      bottom: 'pleated_skirt',
      shoes: 'sneakers',
      socks: 'white_crew',
      hasDrawstrings: true,
      hasZipper: true,
      hasChestBadge: false,
      hasSleeveCircuits: false,
      hasTeeGraphic: false,
    },
    accessories: [],
  };
}

function deepMergeSpec(base, patch) {
  const out = structuredClone(base);
  if (!patch || typeof patch !== 'object') return out;
  for (const key of ['archetype', 'sourcePath', 'masterImage', 'partsDir']) {
    if (patch[key] != null) out[key] = patch[key];
  }
  if (patch.meta) {
    if (patch.meta.name) out.meta.name = { ...out.meta.name, ...patch.meta.name };
    if (patch.meta.intro) out.meta.intro = { ...out.meta.intro, ...patch.meta.intro };
  }
  if (patch.palette) out.palette = { ...out.palette, ...patch.palette };
  if (patch.face) out.face = { ...out.face, ...patch.face };
  if (patch.hair) out.hair = { ...out.hair, ...patch.hair };
  if (patch.outfit) out.outfit = { ...out.outfit, ...patch.outfit };
  if (Array.isArray(patch.accessories)) out.accessories = patch.accessories;
  return out;
}

// ---------------------------------------------------------------------------
// Subcommand: setup-base
// ---------------------------------------------------------------------------
async function cmdSetupBase(argv) {
  const { values } = parseArgs({
    args: argv,
    options: {
      'base-kit': { type: 'string' },
      force: { type: 'boolean', default: false },
    },
  });

  const baseDir = defaultBaseKitDir(values['base-kit']);
  await fsp.mkdir(baseDir, { recursive: true });
  const records = [];

  for (const asset of CC0_BASE_ASSETS) {
    const dest = path.join(baseDir, asset.name);
    if (!values.force && fs.existsSync(dest) && fs.statSync(dest).size > 100_000) {
      console.log(`  [ok] cached ${dest} (${(fs.statSync(dest).size / 1024 / 1024).toFixed(2)} MiB)`);
    } else if (fs.existsSync(asset.localFallback) && fs.statSync(asset.localFallback).size > 100_000) {
      await fsp.copyFile(asset.localFallback, dest);
      console.log(`  [copy] ${asset.localFallback} -> ${dest}`);
    } else {
      console.log(`  [download] ${asset.url}`);
      const res = await fetch(asset.url, { signal: AbortSignal.timeout(120_000) });
      if (!res.ok) throw new Error(`Failed to download ${asset.url}: HTTP ${res.status}`);
      const buf = Buffer.from(await res.arrayBuffer());
      await fsp.writeFile(dest, buf);
      console.log(`  [saved] ${dest} (${(buf.length / 1024 / 1024).toFixed(2)} MiB)`);
    }
    records.push({
      name: asset.name,
      license: asset.license,
      url: asset.url,
      bytes: fs.statSync(dest).size,
    });
  }

  let blenderPath = null;
  let blenderVersion = null;
  try {
    blenderPath = findBlenderBin();
    const { stdout } = await execFileAsync(blenderPath, ['--version'], { timeout: 15_000 });
    blenderVersion = stdout.split(/\r?\n/)[0]?.trim() || 'unknown';
    console.log(`  [blender] ${blenderVersion} (${blenderPath})`);
  } catch (err) {
    console.warn(`  [warn] Blender check failed: ${err.message}`);
  }

  try {
    await execFileAsync('python3', ['-c', 'import numpy, PIL; print("numpy", numpy.__version__, "PIL", PIL.__version__)']);
    console.log('  [python3] numpy + Pillow OK');
  } catch {
    console.warn('  [warn] System python3 is missing numpy or Pillow (`pip3 install numpy pillow`)');
  }

  const manifest = {
    schema: 'ravatar-vrm-base-kit/v1',
    license: 'CC0-1.0',
    updatedAt: new Date().toISOString(),
    baseDir,
    blenderPath,
    blenderVersion,
    assets: records,
  };
  await fsp.writeFile(path.join(baseDir, 'base_manifest.json'), JSON.stringify(manifest, null, 2) + '\n', 'utf8');
  console.log(`Base kit ready at ${baseDir}`);
}

// ---------------------------------------------------------------------------
// Subcommand: generate
// ---------------------------------------------------------------------------
async function cmdGenerate(argv) {
  const { values } = parseArgs({
    args: argv,
    options: {
      prompt: { type: 'string' },
      ref: { type: 'string' },
      normalize: { type: 'boolean', default: false },
      out: { type: 'string' },
      model: { type: 'string' },
      ratio: { type: 'string', default: '3:4' },
      quality: { type: 'string', default: '2K' },
    },
  });

  if (!values.out) throw new Error('generate requires --out <path>');
  if (!values.prompt && !values.ref) throw new Error('generate requires --prompt "<text>" or --ref <image>');

  let finalPrompt;
  const refs = [];
  if (values.ref) {
    refs.push(path.resolve(values.ref));
    finalPrompt = values.normalize || !values.prompt
      ? [
          'Redraw the person/character from the reference image as a clean, cohesive anime / Korean webtoon VTuber character portrait while preserving their exact facial identity, eye shape, brow shape, hairstyle, hair parting, hair color, skin tone, and outfit details.',
          values.prompt ? `Additional direction: ${values.prompt}` : '',
          'Front-facing symmetric neutral standing pose (upper body to upper thighs, relaxed A-pose arms, both eyes open, gentle relaxed smile).',
          'Flat even studio lighting, clean light-grey background (#F0F0F2), unobstructed hairline and face, crisp details, zero text or watermarks.',
        ].filter(Boolean).join('\n')
      : values.prompt;
  } else {
    finalPrompt = [
      `Clean, high-resolution anime / Korean webtoon character illustration of: ${values.prompt}.`,
      'Front-facing neutral standing pose (upper body down to upper thighs, arms relaxed slightly outward in a gentle A-pose, hands clear of the torso and face).',
      'Clean, even studio lighting with crisp cel shading, clear uncluttered flat light-grey background (#F0F0F2), sharp lineart, both eyes open and unobstructed, relaxed closed gentle smile, clear hairline and full hair silhouette, clear outfit details and logos.',
      'No text labels, no watermarks, no props blocking the face or chest.',
    ].join('\n');
  }

  const bytes = await generateImageGemini(finalPrompt, refs, {
    model: values.model,
    ratio: values.ratio,
    quality: values.quality,
  });
  const outPath = path.resolve(values.out);
  await fsp.mkdir(path.dirname(outPath), { recursive: true });
  await fsp.writeFile(outPath, bytes);
  const meta = await sharp(bytes).metadata();
  console.log(`Saved master image ${outPath} (${meta.width}x${meta.height})`);
}

// ---------------------------------------------------------------------------
// Subcommand: turnaround
// ---------------------------------------------------------------------------
async function cmdTurnaround(argv) {
  const { values } = parseArgs({
    args: argv,
    options: {
      input: { type: 'string' },
      out: { type: 'string' },
      model: { type: 'string' },
      ratio: { type: 'string', default: '16:9' },
      quality: { type: 'string', default: '2K' },
    },
  });
  if (!values.input || !values.out) throw new Error('turnaround requires --input <master.png> --out <turnaround.png>');

  const prompt = [
    'Character design turnaround sheet matching the exact character from the reference image: three views side by side (front view, left 90-degree side profile, 180-degree back view) in the exact same outfit, hairstyle, proportions, and colors.',
    'Flat neutral studio lighting, clean light-grey background (#F0F0F2), relaxed A-pose, zero extra props or text.',
  ].join('\n');

  const bytes = await generateImageGemini(prompt, [path.resolve(values.input)], {
    model: values.model,
    ratio: values.ratio,
    quality: values.quality,
  });
  const outPath = path.resolve(values.out);
  await fsp.mkdir(path.dirname(outPath), { recursive: true });
  await fsp.writeFile(outPath, bytes);
  const meta = await sharp(bytes).metadata();
  console.log(`Saved 3-view turnaround ${outPath} (${meta.width}x${meta.height})`);
}

// ---------------------------------------------------------------------------
// Subcommand: analyze (Path A: --input | Path B: --from-ravatar)
// ---------------------------------------------------------------------------
async function unpackIfZip(srcPath) {
  const abs = path.resolve(srcPath);
  if (fs.statSync(abs).isDirectory()) return abs;
  if (!abs.toLowerCase().endsWith('.zip')) {
    throw new Error(`--from-ravatar expects a character directory or .zip file, got: ${abs}`);
  }
  const tmpDir = await fsp.mkdtemp(path.join(os.tmpdir(), 'ravatar-vrm-unpack-'));
  await execFileAsync('unzip', ['-oq', abs, '-d', tmpDir]);
  if (fs.existsSync(path.join(tmpDir, 'model.yaml'))) return tmpDir;
  for (const entry of await fsp.readdir(tmpDir, { withFileTypes: true })) {
    if (entry.isDirectory() && fs.existsSync(path.join(tmpDir, entry.name, 'model.yaml'))) {
      return path.join(tmpDir, entry.name);
    }
  }
  throw new Error(`Could not locate model.yaml inside ${abs}`);
}

async function analyzeFromRavatar(srcPath, slugOverride, withVision) {
  const charDir = await unpackIfZip(srcPath);
  const modelPath = path.join(charDir, 'model.yaml');
  if (!fs.existsSync(modelPath)) throw new Error(`Missing model.yaml in ${charDir}`);
  const model = YAML.parse(await fsp.readFile(modelPath, 'utf8'));

  const baseSlug = normalizeSlug(slugOverride || `${path.basename(charDir)}-3d`);
  let spec = defaultSpec(baseSlug);
  spec.sourcePath = charDir;
  const masterPath = path.join(charDir, 'master.png');
  spec.masterImage = fs.existsSync(masterPath) ? masterPath : null;
  const partsDir = path.join(charDir, 'parts');
  spec.partsDir = fs.existsSync(partsDir) ? partsDir : null;

  // Localized metadata transfer
  const mName = model.meta?.name || {};
  const mIntro = model.meta?.intro || {};
  for (const lang of ['ko', 'en', 'ja', 'zh']) {
    if (mName[lang]) spec.meta.name[lang] = ensure3dSuffix(mName[lang]);
    if (mIntro[lang]) spec.meta.intro[lang] = mIntro[lang];
  }

  // Deterministic 2D landmark ratios -> 3D face morph targets
  const L = model.landmarks || {};
  if (L.head && L.head.h > 0 && L.head.w > 0) {
    const headBottom = L.head.y + L.head.h;
    if (L.eyeL && L.eyeR) {
      const eyeCy = 0.5 * ((L.eyeL.y + L.eyeL.h * 0.5) + (L.eyeR.y + L.eyeR.h * 0.5));
      const eyeCxL = L.eyeL.x + L.eyeL.w * 0.5;
      const eyeCxR = L.eyeR.x + L.eyeR.w * 0.5;
      spec.face.eyeLineRatio = Number(clamp((headBottom - eyeCy) / L.head.h, 0.36, 0.54).toFixed(4));
      spec.face.eyeAspect = Number(clamp(0.5 * (L.eyeL.h / Math.max(1, L.eyeL.w) + L.eyeR.h / Math.max(1, L.eyeR.w)), 0.45, 0.90).toFixed(4));
      spec.face.eyeSpacingRatio = Number(clamp(Math.abs(eyeCxR - eyeCxL) / L.head.w, 0.36, 0.58).toFixed(4));
    }
    if (L.mouth) {
      const mouthCy = L.mouth.y + L.mouth.h * 0.5;
      spec.face.mouthHeightRatio = Number(clamp((headBottom - mouthCy) / L.head.h, 0.10, 0.25).toFixed(4));
    }
    if (L.browL && L.eyeL) {
      const browH = 0.5 * ((L.browL.h || 24) + (L.browR?.h || L.browL.h || 24));
      spec.face.browThickness = Number(clamp((browH / Math.max(1, L.eyeL.h)) * 3.6, 0.85, 1.8).toFixed(2));
    }
  }

  // Sample exact colors & hair/jaw geometry directly from separated parts/*.webp
  const partFile = (name) => (spec.partsDir && fs.existsSync(path.join(spec.partsDir, name)) ? path.join(spec.partsDir, name) : null);

  if (partFile('head_base.webp')) {
    const hb = await readRawRgba(partFile('head_base.webp'));
    const skinRgb = sampleQuantileRgb(hb, { x0: 0.36, x1: 0.64, y0: 0.34, y1: 0.56, quantile: 0.55 });
    if (skinRgb) {
      spec.palette.skin = rgbToHex(...skinRgb);
      spec.palette.skinShade = rgbToHex(skinRgb[0] * 0.90, skinRgb[1] * 0.81, skinRgb[2] * 0.79);
    }
    const wTemple = measureAlphaWidthAtY(hb, 0.36);
    const wJaw = measureAlphaWidthAtY(hb, 0.78);
    if (wTemple > 20 && wJaw > 10) {
      spec.face.jawWidthRatio = Number(clamp(wJaw / wTemple, 0.68, 0.84).toFixed(3));
    }
  }

  if (partFile('front_hair.webp')) {
    const fh = await readRawRgba(partFile('front_hair.webp'));
    const hShade = sampleQuantileRgb(fh, { quantile: 0.16, minLum: 12, maxLum: 220 });
    const hBase = sampleQuantileRgb(fh, { quantile: 0.50, minLum: 15, maxLum: 235 });
    const hHi = sampleQuantileRgb(fh, { quantile: 0.95, minLum: 25, maxLum: 248 });
    if (hShade) spec.palette.hairShade = rgbToHex(...hShade);
    if (hBase) spec.palette.hairBase = rgbToHex(...hBase);
    if (hHi) spec.palette.hairHighlight = rgbToHex(...hHi);

    // Heuristic: if center lower forehead (x=0.44..0.56, y=0.35..0.58) is mostly transparent, hair is center-parted open forehead!
    const centerForeheadCover = measureRectOpaqueRatio(fh, 0.44, 0.56, 0.36, 0.58, 90);
    const leftForeheadCover = measureRectOpaqueRatio(fh, 0.28, 0.42, 0.36, 0.58, 90);
    const rightForeheadCover = measureRectOpaqueRatio(fh, 0.58, 0.72, 0.36, 0.58, 90);
    if (centerForeheadCover < 0.38) {
      spec.hair.partStyle = 'center';
      spec.hair.bangsStyle = 'curtain_open';
      spec.hair.style = 'center_part_bob';
    } else if (Math.abs(leftForeheadCover - rightForeheadCover) > 0.25) {
      spec.hair.partStyle = leftForeheadCover > rightForeheadCover ? 'left' : 'right';
      spec.hair.bangsStyle = 'side_swept';
      spec.hair.style = 'side_part_medium';
    } else {
      spec.hair.partStyle = 'none';
      spec.hair.bangsStyle = 'full_bangs';
      spec.hair.style = 'full_bangs_bob';
    }
  }

  if (L.backHair && L.head && L.head.h > 0) {
    const hairBelowChin = ((L.backHair.y + L.backHair.h) - (L.head.y + L.head.h)) / L.head.h;
    if (hairBelowChin > 0.55) {
      spec.hair.style = 'parted_long';
      spec.hair.length = 0.42;
    } else if (hairBelowChin < -0.05) {
      spec.hair.style = 'short_layered';
      spec.hair.length = 0.215;
    } else {
      spec.hair.length = Number(clamp(0.255 + hairBelowChin * 0.16, 0.23, 0.32).toFixed(3));
    }
  }

  if (partFile('iris.webp')) {
    const ir = await readRawRgba(partFile('iris.webp'));
    const topRgb = sampleQuantileRgb(ir, { y0: 0.10, y1: 0.45, quantile: 0.25, minLum: 10, maxLum: 210 });
    const botRgb = sampleQuantileRgb(ir, { y0: 0.52, y1: 0.90, quantile: 0.72, minLum: 25, maxLum: 235 });
    if (topRgb) spec.palette.irisTop = rgbToHex(...topRgb);
    if (botRgb) spec.palette.irisBottom = rgbToHex(...botRgb);
  }

  if (partFile('brows.webp')) {
    const br = await readRawRgba(partFile('brows.webp'));
    const browRgb = sampleQuantileRgb(br, { quantile: 0.42, minLum: 10, maxLum: 220 });
    if (browRgb) spec.palette.brow = rgbToHex(...browRgb);
  }

  if (partFile('mouth_closed.webp')) {
    const mo = await readRawRgba(partFile('mouth_closed.webp'));
    const lipRgb = sampleQuantileRgb(mo, { quantile: 0.55, minSat: 20, minLum: 45, maxLum: 235 });
    if (lipRgb) spec.palette.lip = rgbToHex(...lipRgb);
  }

  if (partFile('body.webp')) {
    const bd = await readRawRgba(partFile('body.webp'));
    // Outer lapel/shoulder regions for outerwear color, center upper chest for inner shirt color, lower hip for skirt/pants
    const outerRgb = sampleQuantileRgb(bd, { x0: 0.16, x1: 0.34, y0: 0.22, y1: 0.48, quantile: 0.55, minSat: 18 });
    const innerRgb = sampleQuantileRgb(bd, { x0: 0.42, x1: 0.58, y0: 0.22, y1: 0.42, quantile: 0.72, minLum: 130 });
    const botRgb = sampleQuantileRgb(bd, { x0: 0.30, x1: 0.70, y0: 0.80, y1: 0.96, quantile: 0.45, minLum: 15, maxLum: 190 });
    if (outerRgb) {
      spec.palette.topPrimary = rgbToHex(...outerRgb);
      spec.palette.topShade = darkenHex(spec.palette.topPrimary, 0.65);
      spec.palette.shoePrimary = spec.palette.topPrimary;
    }
    if (innerRgb) spec.palette.topInner = rgbToHex(...innerRgb);
    if (botRgb) spec.palette.bottomPrimary = rgbToHex(...botRgb);

    // Check if inner chest is noticeably brighter than outer lapels (open jacket/hoodie over light tee)
    if (outerRgb && innerRgb) {
      const lumOut = 0.299 * outerRgb[0] + 0.587 * outerRgb[1] + 0.114 * outerRgb[2];
      const lumIn = 0.299 * innerRgb[0] + 0.587 * innerRgb[1] + 0.114 * innerRgb[2];
      if (lumIn - lumOut > 45) {
        spec.outfit.top = 'open_hoodie_tee';
        spec.outfit.hasZipper = true;
        spec.outfit.hasDrawstrings = true;
        spec.outfit.hasTeeGraphic = true;
      }
    }
  }

  // Detect RS-Homin / tech-creator graphic badges if present in intro or parts
  const introText = `${spec.meta.intro.en} ${spec.meta.intro.ko}`.toLowerCase();
  if (/hoodie|후디|테크|tech|creator|vibe/i.test(introText)) {
    spec.outfit.hasChestBadge = true;
    spec.outfit.hasSleeveCircuits = true;
    spec.outfit.hasTeeGraphic = true;
  }

  // Map accessories from 2.5D model.yaml parts + arm_L watch hint
  const parts = Array.isArray(model.parts) ? model.parts : [];
  spec.accessories = [
    { id: 'Acc_Watch', type: 'watch', optional: false, visible: true, color: '#262A33' },
  ];
  for (const p of parts) {
    const pid = String(p.id || '').toLowerCase();
    if (pid.includes('id_badge') || pid.includes('lanyard')) {
      spec.accessories.push({
        id: 'Acc_IdBadge',
        type: 'id_badge',
        // Visible by default when rest=true (e.g. rs-homin master wears ID badge)
        optional: false,
        visible: true,
        label: p.label || { ko: '사원증', en: 'ID badge', ja: '社員証', zh: '工牌' },
      });
    } else if (pid.includes('santa_hat')) {
      spec.accessories.push({
        id: 'Acc_SantaHat',
        type: 'santa_hat',
        optional: true,
        visible: false,
        label: p.label || { ko: '산타 모자', en: 'Santa hat', ja: 'サンタ帽', zh: '圣诞帽' },
      });
    }
  }

  // Optional Gemini Vision enrichment (preserves deterministic face ratios & partsDir)
  if (withVision && spec.masterImage) {
    const savedFace = { ...spec.face };
    const savedMeta = structuredClone(spec.meta);
    const savedAccessories = structuredClone(spec.accessories);
    const vision = await analyzeImageWithGeminiVision(
      spec.masterImage,
      `This character is being converted from an existing Ravatar 2.5D package (${baseSlug}). Focus on accurate hair style, bangs, outfit type, and color accents.`
    );
    spec = deepMergeSpec(spec, vision);
    // Keep exact deterministic 2D landmark measurements & localized 2.5D meta & partsDir
    spec.face = { ...spec.face, ...savedFace };
    spec.meta = savedMeta;
    spec.partsDir = fs.existsSync(partsDir) ? partsDir : null;
    if (savedAccessories.length > 0) spec.accessories = savedAccessories;
  }

  return spec;
}

async function cmdAnalyze(argv) {
  const { values } = parseArgs({
    args: argv,
    options: {
      'from-ravatar': { type: 'string' },
      input: { type: 'string' },
      slug: { type: 'string' },
      name: { type: 'string' },
      out: { type: 'string' },
      'with-vision': { type: 'boolean', default: false },
    },
  });

  if (!values.out) throw new Error('analyze requires --out <spec.json>');
  if (!values['from-ravatar'] && !values.input) {
    throw new Error('analyze requires either --from-ravatar <dir|zip> or --input <image>');
  }

  let spec;
  if (values['from-ravatar']) {
    spec = await analyzeFromRavatar(values['from-ravatar'], values.slug, values['with-vision']);
  } else {
    const imgPath = path.resolve(values.input);
    if (!fs.existsSync(imgPath)) throw new Error(`Input image not found: ${imgPath}`);
    const slug = normalizeSlug(values.slug || `${path.basename(imgPath, path.extname(imgPath))}-3d`);
    const base = defaultSpec(slug);
    base.masterImage = imgPath;
    const vision = await analyzeImageWithGeminiVision(imgPath, values.name ? `Character name: ${values.name}` : '');
    spec = deepMergeSpec(base, vision);
    spec.slug = slug;
    spec.masterImage = imgPath;
    if (values.name) {
      for (const lang of ['ko', 'en', 'ja', 'zh']) {
        spec.meta.name[lang] = ensure3dSuffix(values.name);
      }
    }
  }

  const outPath = path.resolve(values.out);
  await fsp.mkdir(path.dirname(outPath), { recursive: true });
  await fsp.writeFile(outPath, JSON.stringify(spec, null, 2) + '\n', 'utf8');
  console.log(`Wrote character_spec.json -> ${outPath}`);
  console.log(`  slug=${spec.slug} hair=${spec.hair.style}/${spec.hair.partStyle} outfit=${spec.outfit.top}+${spec.outfit.bottom}`);
  console.log(`  face: eyeLine=${spec.face.eyeLineRatio} eyeAspect=${spec.face.eyeAspect} spacing=${spec.face.eyeSpacingRatio} jaw=${spec.face.jawWidthRatio}`);
  console.log(`  palette: skin=${spec.palette.skin} hair=${spec.palette.hairBase} top=${spec.palette.topPrimary} inner=${spec.palette.topInner}`);
}

// ---------------------------------------------------------------------------
// Subcommand: textures
// ---------------------------------------------------------------------------
async function cmdTextures(argv) {
  const { values } = parseArgs({
    args: argv,
    options: {
      spec: { type: 'string' },
      out: { type: 'string' },
      'base-kit': { type: 'string' },
    },
  });
  if (!values.spec || !values.out) throw new Error('textures requires --spec <spec.json> --out <dir>');
  const baseDir = defaultBaseKitDir(values['base-kit']);
  const pyScript = path.join(HERE, 'synthesize_textures.py');
  const { stdout, stderr } = await execFileAsync('python3', [
    pyScript,
    '--spec', path.resolve(values.spec),
    '--base-kit', baseDir,
    '--out', path.resolve(values.out),
  ], { maxBuffer: 20 * 1024 * 1024 });
  if (stdout) process.stdout.write(stdout);
  if (stderr) process.stderr.write(stderr);
}

// ---------------------------------------------------------------------------
// Subcommand: assemble
// ---------------------------------------------------------------------------
async function cmdAssemble(argv) {
  const { values } = parseArgs({
    args: argv,
    options: {
      spec: { type: 'string' },
      textures: { type: 'string' },
      out: { type: 'string' },
      'base-kit': { type: 'string' },
      blender: { type: 'string' },
      'keep-raw': { type: 'boolean', default: false },
    },
  });
  if (!values.spec || !values.textures || !values.out) {
    throw new Error('assemble requires --spec <spec.json> --textures <texDir> --out <outDir>');
  }

  const baseDir = defaultBaseKitDir(values['base-kit']);
  const blenderBin = findBlenderBin(values.blender);
  const outDir = path.resolve(values.out);
  await fsp.mkdir(outDir, { recursive: true });

  const rawVrm = path.join(outDir, '.raw_avatar.vrm');
  const finalVrm = path.join(outDir, 'avatar.vrm');
  const outYaml = path.join(outDir, 'model3d.yaml');

  const blenderScript = path.join(HERE, 'blender_assemble_vrm.py');
  console.log(`Running Blender assembly via ${blenderBin} ...`);
  const bRes = await execFileAsync(blenderBin, [
    '--background',
    '--python', blenderScript,
    '--',
    '--spec', path.resolve(values.spec),
    '--base-kit', baseDir,
    '--textures', path.resolve(values.textures),
    '--out-vrm', rawVrm,
    '--out-yaml', outYaml,
  ], { maxBuffer: 40 * 1024 * 1024, timeout: 300_000 });
  if (bRes.stdout) process.stdout.write(bRes.stdout);
  if (bRes.stderr) process.stderr.write(bRes.stderr);

  if (!fs.existsSync(rawVrm)) {
    throw new Error(`Blender did not produce expected raw VRM at ${rawVrm}`);
  }

  console.log('Compacting glTF morph buffers & opaque textures ...');
  const pyScript = path.join(HERE, 'synthesize_textures.py');
  const oRes = await execFileAsync('python3', [
    pyScript,
    '--optimize', rawVrm, finalVrm,
  ], { maxBuffer: 20 * 1024 * 1024 });
  if (oRes.stdout) process.stdout.write(oRes.stdout);
  if (oRes.stderr) process.stderr.write(oRes.stderr);

  if (!values['keep-raw'] && fs.existsSync(rawVrm)) {
    await fsp.unlink(rawVrm);
  }
  console.log(`Assembled VRM 1.0 package at ${outDir}`);
}

// ---------------------------------------------------------------------------
// Subcommand: validate (GLB + VRM 1.0 + model3d.yaml static integrity checks)
// ---------------------------------------------------------------------------
function readAccessorArray(gltf, bin, accIdx) {
  const acc = gltf.accessors[accIdx];
  if (!acc || acc.bufferView == null) return null;
  const bv = gltf.bufferViews[acc.bufferView];
  const byteOff = (bv.byteOffset || 0) + (acc.byteOffset || 0);
  const numComps = { SCALAR: 1, VEC2: 2, VEC3: 3, VEC4: 4, MAT4: 16 }[acc.type] || 1;
  const compSize = { 5120: 1, 5121: 1, 5122: 2, 5123: 2, 5125: 4, 5126: 4 }[acc.componentType] || 4;
  const stride = bv.byteStride || numComps * compSize;
  const view = new DataView(bin.buffer, bin.byteOffset, bin.byteLength);
  const out = new Float32Array(acc.count * numComps);

  for (let i = 0; i < acc.count; i++) {
    const base = byteOff + i * stride;
    for (let c = 0; c < numComps; c++) {
      const p = base + c * compSize;
      let val = 0;
      if (acc.componentType === 5126) val = view.getFloat32(p, true);
      else if (acc.componentType === 5121) val = acc.normalized ? view.getUint8(p) / 255 : view.getUint8(p);
      else if (acc.componentType === 5123) val = acc.normalized ? view.getUint16(p, true) / 65535 : view.getUint16(p, true);
      else if (acc.componentType === 5125) val = view.getUint32(p, true);
      out[i * numComps + c] = val;
    }
  }
  return { values: out, count: acc.count, numComps };
}

export async function validateVrmPackage(charDir, opts = {}) {
  const absDir = path.resolve(charDir);
  const errors = [];
  const warnings = [];
  const stats = {};

  const yamlPath = path.join(absDir, 'model3d.yaml');
  if (!fs.existsSync(yamlPath)) {
    errors.push(`Missing model3d.yaml in ${absDir}`);
    return { verdict: 'FAIL', errors, warnings, stats };
  }
  const spec = YAML.parse(await fsp.readFile(yamlPath, 'utf8'));
  if (spec?.schema !== 'ravatar-3d/v1') {
    errors.push(`Invalid model3d.yaml schema: expected ravatar-3d/v1, got ${spec?.schema}`);
  }
  const vrmFile = path.join(absDir, spec?.vrm || 'avatar.vrm');
  if (!fs.existsSync(vrmFile)) {
    errors.push(`Missing VRM binary: ${vrmFile}`);
    return { verdict: 'FAIL', errors, warnings, stats };
  }

  const buf = await fsp.readFile(vrmFile);
  stats.vrmBytes = buf.length;
  stats.vrmMiB = Number((buf.length / (1024 * 1024)).toFixed(3));
  if (buf.length > 4.0 * 1024 * 1024) {
    errors.push(`VRM size ${stats.vrmMiB} MiB exceeds 4.0 MiB budget`);
  } else if (buf.length > 3.5 * 1024 * 1024) {
    warnings.push(`VRM size ${stats.vrmMiB} MiB exceeds 3.5 MiB recommended target`);
  }

  if (buf.length < 20 || buf.readUInt32LE(0) !== 0x46546C67 || buf.readUInt32LE(4) !== 2) {
    errors.push('Invalid GLB header (not glTF 2.0 binary)');
    return { verdict: 'FAIL', errors, warnings, stats };
  }

  let gltf = null;
  let bin = Buffer.alloc(0);
  let off = 12;
  while (off + 8 <= buf.length) {
    const clen = buf.readUInt32LE(off);
    const ctype = buf.readUInt32LE(off + 4);
    const slice = buf.subarray(off + 8, off + 8 + clen);
    off += 8 + clen;
    if (ctype === 0x4E4F534A) gltf = JSON.parse(slice.toString('utf8'));
    else if (ctype === 0x004E4942) bin = slice;
  }
  if (!gltf) {
    errors.push('Missing JSON chunk in GLB');
    return { verdict: 'FAIL', errors, warnings, stats };
  }

  const vrmExt = gltf.extensions?.VRMC_vrm;
  if (!vrmExt) {
    errors.push('Missing VRMC_vrm extension (not a VRM 1.0 file)');
  } else {
    stats.vrmSpecVersion = vrmExt.specVersion;
    if (vrmExt.specVersion !== '1.0') {
      errors.push(`Expected VRMC_vrm specVersion "1.0", got "${vrmExt.specVersion}"`);
    }
    const humanBones = vrmExt.humanoid?.humanBones || {};
    const missingBones = REQUIRED_HUMANOID_BONES.filter((b) => humanBones[b]?.node == null);
    if (missingBones.length) {
      errors.push(`Missing required humanoid bones: ${missingBones.join(', ')}`);
    }
    stats.humanoidBones = Object.keys(humanBones).length;
    stats.expressions = Object.keys(vrmExt.expressions?.preset || {}).length;
  }

  const springExt = gltf.extensions?.VRMC_springBone;
  stats.springChains = springExt?.springs?.length || 0;
  stats.springColliders = springExt?.colliders?.length || 0;
  if (!springExt) {
    warnings.push('No VRMC_springBone extension found');
  }

  // Check model3d.yaml parts[].nodes[] against real glTF nodes
  const nodeNames = new Set((gltf.nodes || []).map((n) => n.name).filter(Boolean));
  stats.nodes = (gltf.nodes || []).length;
  for (const part of spec.parts || []) {
    if (!Array.isArray(part.nodes) || !part.nodes.length) {
      errors.push(`model3d.yaml part "${part.id}" missing non-empty nodes[] array`);
      continue;
    }
    for (const nn of part.nodes) {
      if (!nodeNames.has(nn)) {
        errors.push(`model3d.yaml part "${part.id}" references missing glTF node "${nn}"`);
      }
    }
  }

  // Geometry, triangles, NaN checks, weight normalization, and referenced accessors
  const usedAcc = new Set();
  let totalTris = 0;
  let totalVerts = 0;
  let nanPositions = 0;
  let badWeightVerts = 0;

  for (const mesh of gltf.meshes || []) {
    for (const prim of mesh.primitives || []) {
      const posIdx = prim.attributes?.POSITION;
      if (posIdx != null) {
        const posAcc = gltf.accessors[posIdx];
        totalVerts += posAcc?.count || 0;
        const arr = readAccessorArray(gltf, bin, posIdx);
        if (arr) {
          for (let i = 0; i < arr.values.length; i++) {
            if (!Number.isFinite(arr.values[i])) nanPositions++;
          }
        }
      }
      if (prim.indices != null) {
        usedAcc.add(prim.indices);
        const idxAcc = gltf.accessors[prim.indices];
        totalTris += Math.floor((idxAcc?.count || 0) / 3);
      } else if (posIdx != null) {
        totalTris += Math.floor((gltf.accessors[posIdx]?.count || 0) / 3);
      }
      for (const aIdx of Object.values(prim.attributes || {})) usedAcc.add(aIdx);
      for (const tgt of prim.targets || []) {
        for (const aIdx of Object.values(tgt || {})) usedAcc.add(aIdx);
      }
      const wIdx = prim.attributes?.WEIGHTS_0;
      if (wIdx != null) {
        const wArr = readAccessorArray(gltf, bin, wIdx);
        if (wArr && wArr.numComps === 4) {
          for (let v = 0; v < wArr.count; v++) {
            const sum = wArr.values[v * 4] + wArr.values[v * 4 + 1] + wArr.values[v * 4 + 2] + wArr.values[v * 4 + 3];
            if (Math.abs(sum - 1.0) > 0.025) badWeightVerts++;
          }
        }
      }
    }
  }
  for (const skin of gltf.skins || []) {
    if (skin.inverseBindMatrices != null) usedAcc.add(skin.inverseBindMatrices);
  }
  for (const anim of gltf.animations || []) {
    for (const s of anim.samplers || []) {
      if (s.input != null) usedAcc.add(s.input);
      if (s.output != null) usedAcc.add(s.output);
    }
  }

  const usedBv = new Set();
  for (const aIdx of usedAcc) {
    const acc = gltf.accessors?.[aIdx];
    if (!acc) continue;
    if (acc.bufferView != null) usedBv.add(acc.bufferView);
    if (acc.sparse?.indices?.bufferView != null) usedBv.add(acc.sparse.indices.bufferView);
    if (acc.sparse?.values?.bufferView != null) usedBv.add(acc.sparse.values.bufferView);
  }
  for (const img of gltf.images || []) {
    if (img.bufferView != null) usedBv.add(img.bufferView);
  }

  const unrefAccessors = (gltf.accessors?.length || 0) - usedAcc.size;
  const unrefBufferViews = (gltf.bufferViews?.length || 0) - usedBv.size;

  stats.triangles = totalTris;
  stats.vertices = totalVerts;
  stats.meshes = (gltf.meshes || []).length;
  stats.materials = (gltf.materials || []).length;
  stats.images = (gltf.images || []).length;
  stats.accessors = gltf.accessors?.length || 0;
  stats.bufferViews = gltf.bufferViews?.length || 0;
  stats.unreferencedAccessors = unrefAccessors;
  stats.unreferencedBufferViews = unrefBufferViews;
  stats.nanPositions = nanPositions;
  stats.badWeightVerts = badWeightVerts;

  if (totalTris > 65_000) errors.push(`Triangle count ${totalTris} exceeds 65,000 budget`);
  else if (totalTris > 45_000) warnings.push(`Triangle count ${totalTris} exceeds 45,000 recommended target`);
  if (nanPositions > 0) errors.push(`Found ${nanPositions} non-finite POSITION floats`);
  if (badWeightVerts > 0) errors.push(`Found ${badWeightVerts} vertices with WEIGHTS_0 sum outside 1.0 ± 0.025`);
  if (!opts.allowUncompacted && (unrefAccessors > 0 || unrefBufferViews > 0)) {
    errors.push(`Uncompacted glTF: ${unrefAccessors} unreferenced accessors, ${unrefBufferViews} unreferenced bufferViews (run --optimize)`);
  }

  return {
    verdict: errors.length === 0 ? 'PASS' : 'FAIL',
    errors,
    warnings,
    stats,
  };
}

async function cmdValidate(argv) {
  const { values } = parseArgs({
    args: argv,
    options: {
      dir: { type: 'string' },
      json: { type: 'boolean', default: false },
      'allow-uncompacted': { type: 'boolean', default: false },
    },
  });
  if (!values.dir) throw new Error('validate requires --dir <characterDir>');
  const report = await validateVrmPackage(values.dir, { allowUncompacted: values['allow-uncompacted'] });
  if (values.json) {
    console.log(JSON.stringify(report, null, 2));
  } else {
    console.log(`VRM Validation [${report.verdict}] — ${path.resolve(values.dir)}`);
    console.log(`  size=${report.stats.vrmMiB} MiB, tris=${report.stats.triangles}, verts=${report.stats.vertices}, meshes=${report.stats.meshes}, images=${report.stats.images}`);
    console.log(`  bones=${report.stats.humanoidBones}, exprs=${report.stats.expressions}, springs=${report.stats.springChains}, colliders=${report.stats.springColliders}`);
    console.log(`  accessors=${report.stats.accessors} (unref=${report.stats.unreferencedAccessors}), bufferViews=${report.stats.bufferViews} (unref=${report.stats.unreferencedBufferViews})`);
    for (const w of report.warnings) console.warn(`  [WARN] ${w}`);
    for (const e of report.errors) console.error(`  [ERR]  ${e}`);
  }
  if (report.verdict !== 'PASS') process.exit(1);
}

// ---------------------------------------------------------------------------
// Subcommand: package
// ---------------------------------------------------------------------------
async function cmdPackage(argv) {
  const { values } = parseArgs({
    args: argv,
    options: {
      dir: { type: 'string' },
      out: { type: 'string' },
    },
  });
  if (!values.dir || !values.out) throw new Error('package requires --dir <characterDir> --out <out.zip>');

  const absDir = path.resolve(values.dir);
  const outZip = path.resolve(values.out);
  const slug = path.basename(absDir);
  const report = await validateVrmPackage(absDir);
  if (report.verdict !== 'PASS') {
    throw new Error(`Refusing to package invalid VRM (${report.errors.join('; ')})`);
  }

  const files = ['model3d.yaml', 'avatar.vrm'];
  if (fs.existsSync(path.join(absDir, 'thumbnail.png'))) files.push('thumbnail.png');

  await fsp.mkdir(path.dirname(outZip), { recursive: true });
  if (fs.existsSync(outZip)) await fsp.unlink(outZip);
  await execFileAsync('zip', ['-rq', outZip, ...files.map((f) => path.join(slug, f))], {
    cwd: path.dirname(absDir),
  });
  console.log(`Packaged ${outZip} (${(fs.statSync(outZip).size / 1024 / 1024).toFixed(2)} MiB)`);
}

// ---------------------------------------------------------------------------
// Main CLI dispatch
// ---------------------------------------------------------------------------
function printHelp() {
  console.log(`Ravatar VRM 1.0 3D Avatar Pipeline

Usage:
  node vrm_pipeline.mjs <subcommand> [options]

Subcommands:
  setup-base   [--base-kit <dir>] [--force]
  generate     (--prompt "<desc>" | --ref <img.png> [--normalize]) --out <master.png> [--ratio 3:4] [--quality 2K]
  turnaround   --input <master.png> --out <turnaround.png> [--ratio 16:9]
  analyze      (--from-ravatar <dir|zip> [--with-vision] | --input <img.png>) --out <spec.json> [--slug <slug>] [--name "<name>"]
  textures     --spec <spec.json> --out <texDir> [--base-kit <dir>]
  assemble     --spec <spec.json> --textures <texDir> --out <outDir> [--base-kit <dir>] [--blender <bin>]
  validate     --dir <outDir> [--json]
  package      --dir <outDir> --out <slug.zip>
`);
}

const isDirectRun = process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url);
if (isDirectRun) {
  const [sub, ...rest] = process.argv.slice(2);
  if (!sub || sub === '-h' || sub === '--help') {
    printHelp();
    process.exit(0);
  }
  const cmds = {
    'setup-base': cmdSetupBase,
    generate: cmdGenerate,
    turnaround: cmdTurnaround,
    analyze: cmdAnalyze,
    textures: cmdTextures,
    assemble: cmdAssemble,
    validate: cmdValidate,
    package: cmdPackage,
  };
  const fn = cmds[sub];
  if (!fn) {
    console.error(`Unknown subcommand: ${sub}`);
    printHelp();
    process.exit(2);
  }
  fn(rest).catch((err) => {
    console.error(`Error [${sub}]:`, err?.message || err);
    process.exit(1);
  });
}
