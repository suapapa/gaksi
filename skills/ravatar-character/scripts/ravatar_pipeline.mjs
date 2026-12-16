#!/usr/bin/env node
/**
 * ravatar-character pipeline
 *
 * One image or one idea -> Nano Banana 3 (Google Gemini API)
 * pixel-registered RGBA part layers -> calibrated rig.yaml -> Ravatar character
 * package (model.yaml + parts/*.webp + master.png + rig.yaml).
 *
 * Subcommands (run with --help for flags):
 *   generate   one Nano Banana 3 image (master / normalize pass)
 *   prepare    pad + resize any input image onto the 3:4 master canvas
 *   plan       write plan.json (layer prompts) from profile.json + tier
 *   layers     generate every missing layer in plan.json (parallel, budget-capped)
 *   clean      verify true RGBA, fall back to background keying, drop specks
 *   lock       clip layers to the cutout silhouette, measure drift and holes
 *   calibrate  derive landmarks from layer alphas -> rig.yaml
 *   audit      static quality gates (FATAL / WARN / PASS) -> reports/audit.json
 *   sheet      layer breakdown + rest composite vs master images
 *   build      crop, WebP-encode, and emit Ravatar character package
 *   validate   verify Ravatar CharacterModel contract on a packaged character dir
 *   cost       sum generation ledger(s)
 */

import fs from 'node:fs';
import fsp from 'node:fs/promises';
import path from 'node:path';
import process from 'node:process';
import { fileURLToPath } from 'node:url';
import { parseArgs } from 'node:util';
import sharp from 'sharp';
import YAML from 'yaml';

const CHARACTER_SCHEMA = 'ravatar-character/v1';

const HERE = path.dirname(fileURLToPath(import.meta.url));
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

// ---------------------------------------------------------------------------
// Canvas and model defaults
// ---------------------------------------------------------------------------
const DEFAULT_GEMINI_MODEL = 'gemini-nano-banana-3';
const MASTER_RATIO = '3:4';
const MASTER_QUALITY = '2K';
const MASTER_W = 1752; // Nano Banana 3 returns 1752x2336 for 3:4 @ 2K
const MASTER_H = 2336;
const GEMINI_API_BASE = process.env.GEMINI_API_BASE || 'https://generativelanguage.googleapis.com';
const REQUEST_TIMEOUT_MS = 300_000;
const ESTIMATED_USD_PER_CALL = 0.06;

// ---------------------------------------------------------------------------
// Layer catalogue. Order = rest-pose draw order (bottom -> top) for base roles.
// ---------------------------------------------------------------------------
const GUARD =
  'Keep the EXACT same canvas, framing, character scale, pose and pixel positions as the reference image; ' +
  'do not crop, zoom, shift, mirror or restyle. Output a true transparent background (alpha 0 everywhere ' +
  'outside the requested part); no checkerboard, no white, no grey, no green screen.';

const LAYERS = {
  // Utility layer: never drawn. Its alpha is the character silhouette used to clip every other
  // layer (removes invented hair/cloth outside the drawing, independent of the backdrop colour).
  cutout: {
    rest: false,
    utility: true,
    prompt:
      'Extract the ENTIRE character exactly as drawn (every hair strand, the face, body, clothes, accessories and ' +
      'hands) and remove ONLY the background. Do not change, add or remove anything on the character. Keep soft ' +
      'natural alpha on thin hair strand tips.',
  },
  back_hair: {
    rest: true,
    prompt:
      'Extract ONLY the hair that lies BEHIND the head, face and neck: the back layer of the hair seen around and ' +
      'below the face and behind the shoulders. Remove the face, ears, the bangs and the side locks that hang in ' +
      'front of the face, the neck, the body and clothes, and the background. Amodally complete the back hair: ' +
      'paint it solidly and continuously behind where the face and neck were, so no hole appears when the head turns.',
  },
  body: {
    rest: true,
    prompt:
      'Extract ONLY the body: neck, shoulders, torso, clothing, arms and hands. Remove the entire head (face, jaw, chin ' +
      'and ears), all hair and the background. CRITICAL NECK PLUG: Completely erase the chin and jawline outline and all ' +
      'bright face skin above it — leave ZERO V-shaped cutout and ZERO residual dark chin or jaw line anywhere across ' +
      'the neck. Instead, continue the full neck column straight upward behind where the chin and lower face were by ' +
      'about 7% to 8% of the image height (roughly one third of the head height above the chin tip), keeping ONLY the ' +
      'left and right outer neck contours going straight up and ending in a smooth lineless rounded top (NO dark line ' +
      'across the top edge). Fill the entire extended neck plug continuously with the same shaded under-chin neck skin ' +
      'tone (never bright cheek/chin skin and never a horizontal or V-shaped seam), so tilting or lifting the head never ' +
      'shows a gap, cut edge, or double chin line. Reconstruct any clothing and shoulders that were hidden behind hair.',
  },
  head_base: {
    rest: true,
    prompt:
      'Extract ONLY the bare head skin base: face skin and ears. Remove ALL hair (bangs, side locks, back hair), both ' +
      'eyes with lashes and eyebrows, the mouth, the neck, the clothes and the background. Paint clean continuous face ' +
      'skin where the eyes, brows, mouth and bangs were, matching the exact skin tone, blush and shading of the ' +
      'reference; preserve soft cheek blush and subtle eyelid/under-eye eyeshadow shading naturally on the skin where the eyes were (with no lash lines, eye outlines, or sclera); keep the forehead complete up to a natural hairline; keep the jaw and chin line exactly like the ' +
      'reference. The forehead and everything that was under the bangs must be plain smooth skin: no hair strands, ' +
      'no sketch lines, no outlines of the removed bangs, eyes or mouth. Do not invent a nose line if the reference has none.',
  },
  eye_white: {
    rest: true,
    prompt:
      'Extract ONLY both eyes WITHOUT their irises: neutral white/light-grey sclera, the dark upper and lower eyelashes, eyelid lines and ' +
      'the eyelid crease, at exactly their reference positions. Remove the coloured irises and pupils and paint clean ' +
      'white sclera in their place (keep the soft shadow under the upper lid), so a separate iris can slide behind the ' +
      'lashes. Remove skin, eyebrows, hair and background. CRITICAL: Do NOT include peach/pink eyeshadow, blush, ' +
      'aegyo-sal/under-eye shading, or bright skin between the lash line and eyelid crease — leave those areas fully ' +
      'transparent (alpha 0) on this layer, because bright pixels outside the sclera leak the iris mask during downward/upward gaze.',
  },
  iris: {
    rest: true,
    prompt:
      'Extract ONLY the two irises with their pupils and highlights at exactly their reference positions and sizes. ' +
      'Complete each iris as a full closed oval, painting the parts hidden under the upper and lower eyelids, so no ' +
      'flat cut edge remains. Remove the sclera, eyelashes, eyelids, skin, eyebrows, hair and background.',
  },
  eyes_closed: {
    rest: false,
    strategy: 'edit-cut',
    background: 'opaque',
    prompt:
      'Edit the reference image: gently close BOTH eyes (relaxed closed eyelids, each upper lash line curving softly ' +
      'downward), in exactly the same lineart and colouring. Keep everything else exactly identical: same canvas, ' +
      'framing, pose, face, eyebrows, mouth, hair, clothes and background, pixel for pixel.',
  },
  brows: {
    rest: true,
    prompt:
      'Extract ONLY the two eyebrows at exactly their reference positions and shapes. Amodally complete any part of ' +
      'the eyebrows hidden behind the bangs. Remove hair, eyes, skin and background.',
  },
  mouth_closed: {
    rest: true,
    prompt:
      'Extract ONLY the closed mouth exactly as in the reference (the lip line and any lip shading) at its exact ' +
      'position and size. Remove the skin, nose, face and everything else. If the reference mouth is open, instead ' +
      'draw a relaxed closed smiling mouth line at exactly that position in the same lineart style.',
  },
  mouth_open: {
    rest: false,
    strategy: 'edit-cut',
    background: 'opaque',
    prompt:
      'Edit the reference image: change ONLY the mouth into an open talking mouth (as if saying "ah"), keeping the ' +
      'upper lip and both corners at their original coordinates. Preserve the tilt, asymmetry and smile. ' +
      'Open mainly downward between the corners without moving the chin or altering the nose, nostrils, or philtrum above the upper lip. ' +
      'Use a dark-red mouth interior, a hint of upper teeth and the tongue, in exactly the ' +
      'same lineart and colouring. Keep everything else exactly identical: same canvas, framing, pose, face, nose, nostrils, eyes, ' +
      'hair, clothes and background, pixel for pixel.',
  },
  front_hair: {
    rest: true,
    prompt:
      'Extract ONLY the front hair: the bangs, the crown/top of the hair and the side locks that hang in front of the ' +
      'face and cheeks. Remove the face, eyes, ears, the back hair behind the head, the neck, the clothes and the ' +
      'background. Keep thin wispy strand tips with soft natural alpha edges.',
  },
};

const TIERS = {
  standard: ['cutout', 'back_hair', 'body', 'head_base', 'eye_white', 'iris', 'eyes_closed', 'brows', 'mouth_closed', 'mouth_open', 'front_hair'],
  lite: ['cutout', 'back_hair', 'body', 'head_base', 'eye_white', 'iris', 'mouth_closed', 'front_hair'],
};

// Default z order for every role; extras slot in via their `z` keyword or number.
const Z = {
  cutout: 0, behind_back_hair: 5, back_hair: 10, behind_body: 15, body: 20, above_body: 25, head_base: 30,
  eye_white: 40, iris: 41, eyes_closed: 42, brows: 45, nose: 48, mouth_closed: 50, mouth_open: 51,
  front_hair: 60, above_front_hair: 70,
};
const EXTRA_ROLES = new Set(['hair_tail', 'side_lock', 'accessory_head', 'accessory_body', 'arm', 'nose']);
// Small face parts are generated on a zoomed 3:4 head crop and pasted back: on a full-body canvas
// Nano Banana 3 tends to re-frame (zoom) a small bald head, which breaks registration.
const FACE_LAYERS = new Set(['head_base', 'eye_white', 'iris', 'eyes_closed', 'brows', 'nose', 'mouth_closed', 'mouth_open']);

function faceCropPx(fb) {
  // fb = { cx, cy, w } normalised to the master width/height; result keeps the 3:4 master aspect
  let w = Math.round(fb.w * MASTER_W);
  w = Math.min(w, MASTER_W);
  let h = Math.round((w * MASTER_H) / MASTER_W);
  if (h > MASTER_H) { h = MASTER_H; w = Math.round((h * MASTER_W) / MASTER_H); }
  let x = Math.round(fb.cx * MASTER_W - w / 2), y = Math.round(fb.cy * MASTER_H - h / 2);
  x = Math.max(0, Math.min(MASTER_W - w, x)); y = Math.max(0, Math.min(MASTER_H - h, y));
  return { x, y, w, h, zoom: Number((MASTER_W / w).toFixed(3)) };
}

// ---------------------------------------------------------------------------
// API key (Google Gemini)
// ---------------------------------------------------------------------------
function getGeminiKey() {
  const key = process.env.GEMINI_API_KEY || process.env.GOOGLE_API_KEY;
  return key ? key.trim() : '';
}
function resolveProvider(optProvider) {
  const raw = optProvider || process.env.RAVATAR_IMAGE_PROVIDER || process.env.IMAGE_PROVIDER;
  if (raw) {
    const p = raw.trim().toLowerCase();
    if (p !== 'gemini') {
      throw new Error(`Invalid provider "${raw}"; use gemini.`);
    }
  }
  if (!getGeminiKey()) {
    throw new Error('Missing API key: set GEMINI_API_KEY (or GOOGLE_API_KEY). Export it or pass --env-file=.env to node.');
  }
  return 'gemini';
}

// ---------------------------------------------------------------------------
// Google Gemini direct API client
// ---------------------------------------------------------------------------
async function generateImageGemini(prompt, refPaths, opts) {
  const {
    model = process.env.GEMINI_IMAGE_MODEL || DEFAULT_GEMINI_MODEL,
    ratio = MASTER_RATIO, quality = MASTER_QUALITY, background = 'auto',
    ledger, tag,
  } = opts;
  const key = getGeminiKey();
  if (!key) throw new Error('Missing GEMINI_API_KEY (or GOOGLE_API_KEY).');

  const parts = [];
  for (const r of refPaths) {
    const abs = path.resolve(r);
    if (!fs.existsSync(abs)) throw new Error(`Reference image not found: ${r}`);
    const ext = path.extname(abs).toLowerCase();
    const mimeType = { '.jpg': 'image/jpeg', '.jpeg': 'image/jpeg', '.webp': 'image/webp' }[ext] || 'image/png';
    const data = (await fsp.readFile(abs)).toString('base64');
    parts.push({ inlineData: { mimeType, data } });
  }
  parts.push({ text: prompt });

  const baseUrl = GEMINI_API_BASE.replace(/\/+$/, '');
  const endpoint = `${baseUrl}/v1beta/models/${encodeURIComponent(model)}:generateContent`;
  const buildBody = (includeBg) => {
    const imageConfig = { aspectRatio: ratio, imageSize: quality };
    if (includeBg && background && background !== 'auto') {
      imageConfig.background = background;
    }
    return {
      contents: [{ role: 'user', parts }],
      generationConfig: {
        responseModalities: ['TEXT', 'IMAGE'],
        imageConfig,
      },
    };
  };

  const backoff = [0, 3000, 8000, 15000];
  const started = Date.now();
  let useBackground = background !== 'auto';
  let json = null;
  let bytes = null;

  for (let i = 0; i < backoff.length; i++) {
    if (backoff[i]) await sleep(backoff[i]);
    let droppedBgThisRound = false;
    for (;;) {
      try {
        console.log(`  [${tag}] requesting (gemini/${model}, ${quality}, ${ratio}, background=${useBackground ? background : 'auto'})`);
        const res = await fetch(endpoint, {
          method: 'POST',
          headers: { 'x-goog-api-key': key, 'Content-Type': 'application/json' },
          body: JSON.stringify(buildBody(useBackground)),
          signal: AbortSignal.timeout(REQUEST_TIMEOUT_MS),
        });
        const text = await res.text();
        let payload = null;
        try { payload = JSON.parse(text); } catch { /* keep raw */ }
        if (!res.ok) {
          const msg = payload?.error?.message || text;
          if (res.status === 400 && useBackground && !droppedBgThisRound && /background|Unknown name|Invalid JSON payload/i.test(msg)) {
            console.warn(`  [${tag}] Gemini rejected imageConfig.background (${background}); retrying without background param (clean will key background)`);
            useBackground = false;
            droppedBgThisRound = true;
            continue;
          }
          const err = new Error(`HTTP ${res.status} POST ${endpoint}: ${String(msg).slice(0, 300)}`);
          err.status = res.status;
          throw err;
        }
        json = payload;
        break;
      } catch (err) {
        const c = err?.status;
        if ((c >= 400 && c < 500 && ![408, 409, 429].includes(c)) || i === backoff.length - 1) throw err;
        console.warn(`  [${tag}] attempt ${i + 1} failed: ${err.message}; retrying`);
        json = null;
        break;
      }
    }
    if (!json) continue;
    for (const cand of json.candidates || []) {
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
    const finish = (json.candidates || []).map((c) => c.finishReason).filter(Boolean).join(',');
    console.warn(`  [${tag}] Gemini response contained no image (finish=${finish || 'unknown'}); retrying`);
  }
  if (!bytes) throw new Error(`No image returned from Gemini (${model})`);

  return {
    bytes,
    seconds: Math.round((Date.now() - started) / 1000),
    entry: {
      provider: 'gemini',
      task_id: json?.responseId ?? null,
      model,
      quality,
      size: ratio,
      background: useBackground ? background : (background === 'auto' ? 'auto' : `auto(fallback:${background})`),
      refs: refPaths.length,
      usd: null,
      usage: json?.usageMetadata ?? null,
      prompt,
    },
    ledger,
  };
}

export async function generateImage(prompt, outPath, refPaths = [], opts = {}) {
  const {
    provider: optProvider,
    model,
    ratio = MASTER_RATIO,
    quality = MASTER_QUALITY,
    background = 'auto',
    ledger = path.join(path.dirname(path.resolve(outPath)), 'generation-tasks.jsonl'),
    tag = path.basename(outPath),
  } = opts;
  if (!['auto', 'transparent', 'opaque'].includes(background)) throw new Error(`Invalid background ${background}`);

  const provider = resolveProvider(optProvider);
  const res = await generateImageGemini(prompt, refPaths, { model, ratio, quality, background, ledger, tag });

  await fsp.mkdir(path.dirname(path.resolve(outPath)), { recursive: true });
  await fsp.writeFile(outPath, res.bytes);
  const meta = await sharp(res.bytes).metadata();

  await fsp.mkdir(path.dirname(path.resolve(ledger)), { recursive: true });
  await fsp.appendFile(ledger, JSON.stringify({
    at: new Date().toISOString(),
    out: path.relative(path.dirname(path.resolve(ledger)), path.resolve(outPath)),
    ...res.entry,
    seconds: res.seconds,
    width: meta.width,
    height: meta.height,
    channels: meta.channels,
  }) + '\n');

  const costLabel = res.entry.usd != null ? `$${res.entry.usd}` : 'gemini-billed';
  console.log(`  [${tag}] saved ${outPath} ${meta.width}x${meta.height} ch=${meta.channels} ${res.seconds}s ${costLabel}`);
  return {
    outPath,
    provider,
    seconds: res.seconds,
    usd: res.entry.usd,
    width: meta.width,
    height: meta.height,
    channels: meta.channels,
  };
}

function ledgerSpend(ledgerPaths) {
  let usd = 0; let unbilledCalls = 0; let n = 0;
  for (const p of ledgerPaths) {
    if (!fs.existsSync(p)) continue;
    for (const line of fs.readFileSync(p, 'utf8').split('\n')) {
      if (!line.trim()) continue;
      try {
        const d = JSON.parse(line);
        const rawUsd = d.usd ?? d.usage?.cost?.usd ?? null;
        if (rawUsd != null && Number.isFinite(Number(rawUsd))) usd += Number(rawUsd);
        else unbilledCalls++;
        n++;
      } catch { /* skip malformed line */ }
    }
  }
  return { usd, unbilledCalls, estimatedUsd: usd + unbilledCalls * ESTIMATED_USD_PER_CALL, n };
}

function inferGeneratedBy(baseDir) {
  const providers = new Set();
  for (const name of ['generation-tasks.jsonl', 'evolink-tasks.jsonl']) {
    const p = path.join(baseDir, name);
    if (!fs.existsSync(p)) continue;
    for (const line of fs.readFileSync(p, 'utf8').split('\n')) {
      if (!line.trim()) continue;
      try {
        const d = JSON.parse(line);
        providers.add(d.provider || 'evolink');
      } catch { /* skip */ }
    }
  }
  if (providers.has('gemini')) return 'Nano Banana 3 via Gemini API';
  return 'Nano Banana 3';
}

// ---------------------------------------------------------------------------
// Raw image helpers
// ---------------------------------------------------------------------------
async function readRGBA(p, w, h) {
  let img = sharp(p).ensureAlpha();
  if (w && h) img = img.resize(w, h, { fit: 'fill', kernel: 'lanczos3' });
  const { data, info } = await img.raw().toBuffer({ resolveWithObject: true });
  return { data, width: info.width, height: info.height };
}
async function writeRGBA(p, { data, width, height }) {
  await fsp.mkdir(path.dirname(path.resolve(p)), { recursive: true });
  await sharp(data, { raw: { width, height, channels: 4 } }).png({ compressionLevel: 6 }).toFile(p);
}
function alphaBBox({ data, width, height }, thr = 40, x0 = 0, x1 = width) {
  let minX = Infinity, minY = Infinity, maxX = -1, maxY = -1, count = 0;
  for (let y = 0; y < height; y++) {
    for (let x = x0; x < x1; x++) {
      if (data[(y * width + x) * 4 + 3] > thr) {
        count++;
        if (x < minX) minX = x; if (x > maxX) maxX = x;
        if (y < minY) minY = y; if (y > maxY) maxY = y;
      }
    }
  }
  if (maxX < 0) return null;
  return { x: minX, y: minY, w: maxX - minX + 1, h: maxY - minY + 1, count };
}
function borderStats({ data, width, height }) {
  const px = [];
  const push = (x, y) => { const i = (y * width + x) * 4; px.push([data[i], data[i + 1], data[i + 2]]); };
  for (let x = 0; x < width; x += 4) { push(x, 0); push(x, height - 1); }
  for (let y = 0; y < height; y += 4) { push(0, y); push(width - 1, y); }
  const med = [0, 1, 2].map((c) => px.map((p) => p[c]).sort((a, b) => a - b)[px.length >> 1]);
  const dev = px.reduce((s, p) => s + Math.max(...[0, 1, 2].map((c) => Math.abs(p[c] - med[c]))), 0) / px.length;
  return { color: med, meanDev: dev };
}
// Background = connected regions of near-backdrop colour that touch the border OR are large
// (enclosed pockets, e.g. between a twin tail and an arm). Small near-backdrop specks inside the
// character (white-shirt highlights) stay "character".
function masterCharMask(master, tol = 16, minPocket = 3000) {
  const { data, width, height } = master;
  const bs = borderStats(master);
  const N = width * height;
  const near = new Uint8Array(N);
  for (let p = 0; p < N; p++) {
    const i = p * 4;
    near[p] = Math.max(Math.abs(data[i] - bs.color[0]), Math.abs(data[i + 1] - bs.color[1]), Math.abs(data[i + 2] - bs.color[2])) <= tol ? 1 : 0;
  }
  const label = new Int32Array(N).fill(-1);
  const bg = new Uint8Array(N);
  const stack = [], comp = [];
  for (let s0 = 0; s0 < N; s0++) {
    if (!near[s0] || label[s0] >= 0) continue;
    comp.length = 0; stack.push(s0); label[s0] = s0;
    let touches = false;
    while (stack.length) {
      const p = stack.pop(); comp.push(p);
      const x = p % width, y = (p / width) | 0;
      if (x === 0 || y === 0 || x === width - 1 || y === height - 1) touches = true;
      const nb = [x > 0 ? p - 1 : -1, x < width - 1 ? p + 1 : -1, y > 0 ? p - width : -1, y < height - 1 ? p + width : -1];
      for (const q of nb) if (q >= 0 && near[q] && label[q] < 0) { label[q] = s0; stack.push(q); }
    }
    if (touches || comp.length >= minPocket) for (const p of comp) bg[p] = 1;
  }
  const ch = new Uint8Array(N);
  for (let p = 0; p < N; p++) ch[p] = bg[p] ? 0 : 1;
  return { mask: ch, bgColor: bs.color };
}
function dilate(mask, width, height, r) {
  const tmp = new Uint8Array(mask.length), out = new Uint8Array(mask.length);
  for (let y = 0; y < height; y++) {
    let run = -1e9;
    for (let x = 0; x < width; x++) { if (mask[y * width + x]) run = x; tmp[y * width + x] = x - run <= r ? 1 : 0; }
    run = 1e9;
    for (let x = width - 1; x >= 0; x--) { if (mask[y * width + x]) run = x; if (run - x <= r) tmp[y * width + x] = 1; }
  }
  for (let x = 0; x < width; x++) {
    let run = -1e9;
    for (let y = 0; y < height; y++) { if (tmp[y * width + x]) run = y; out[y * width + x] = y - run <= r ? 1 : 0; }
    run = 1e9;
    for (let y = height - 1; y >= 0; y--) { if (tmp[y * width + x]) run = y; if (run - y <= r) out[y * width + x] = 1; }
  }
  return out;
}
// Cut a state patch (e.g. open mouth) out of a full-image edit: alpha comes from where the
// edit differs from the master, limited to a feathered ellipse around the feature.
function cutEditPatch(edit, master, ellipses, limit = null) {
  const { width, height } = master;
  const out = Buffer.alloc(width * height * 4);
  const a = new Float32Array(width * height);
  const ell = (x, y) => { let e = Infinity; for (const q of ellipses) e = Math.min(e, ((x - q.cx) / q.rx) ** 2 + ((y - q.cy) / q.ry) ** 2); return e; };
  const x0 = Math.max(0, Math.floor(Math.min(...ellipses.map((q) => q.cx - q.rx))));
  const x1 = Math.min(width, Math.ceil(Math.max(...ellipses.map((q) => q.cx + q.rx))));
  const y0 = Math.max(0, Math.floor(Math.min(...ellipses.map((q) => q.cy - q.ry))));
  const y1 = Math.min(height, Math.ceil(Math.max(...ellipses.map((q) => q.cy + q.ry))));
  for (let y = y0; y < y1; y++) for (let x = x0; x < x1; x++) {
    const e = ell(x, y);
    if (e >= 1) continue;
    const i = (y * width + x) * 4;
    const d = Math.max(Math.abs(edit.data[i] - master.data[i]), Math.abs(edit.data[i + 1] - master.data[i + 1]), Math.abs(edit.data[i + 2] - master.data[i + 2]));
    const da = Math.min(1, Math.max(0, (d - 14) / 26));
    const feather = Math.min(1, (1 - e) / 0.25);
    a[y * width + x] = da * feather;
  }
  // close small gaps: 2-pass max filter (r=3) then 1 box blur pass
  const r = 3, m1 = new Float32Array(a.length), m2 = new Float32Array(a.length);
  for (let y = y0; y < y1; y++) for (let x = x0; x < x1; x++) { let v = 0; for (let k = -r; k <= r; k++) { const xx = x + k; if (xx >= 0 && xx < width) v = Math.max(v, a[y * width + xx]); } m1[y * width + x] = v; }
  for (let y = y0; y < y1; y++) for (let x = x0; x < x1; x++) { let v = 0; for (let k = -r; k <= r; k++) { const yy = y + k; if (yy >= 0 && yy < height) v = Math.max(v, m1[yy * width + x]); } m2[y * width + x] = v; }
  let count = 0;
  for (let y = y0; y < y1; y++) for (let x = x0; x < x1; x++) {
    let s = 0, n = 0;
    for (let dy = -2; dy <= 2; dy++) for (let dx = -2; dx <= 2; dx++) { const xx = x + dx, yy = y + dy; if (xx >= 0 && yy >= 0 && xx < width && yy < height) { s += m2[yy * width + xx]; n++; } }
    const e = ell(x, y);
    let v = (s / n) * Math.min(1, Math.max(0, (1 - e) / 0.25));
    if (limit && !limit[y * width + x]) v = 0; // never touch the face outline (jaw/cheek edits)
    const i = (y * width + x) * 4;
    out[i] = edit.data[i]; out[i + 1] = edit.data[i + 1]; out[i + 2] = edit.data[i + 2];
    out[i + 3] = Math.round(v * 255);
    if (v > 0.5) count++;
  }
  return { data: out, width, height, count };
}
function readJSON(p) { return JSON.parse(fs.readFileSync(p, 'utf8')); }
function writeJSON(p, obj) { fs.mkdirSync(path.dirname(path.resolve(p)), { recursive: true }); fs.writeFileSync(p, JSON.stringify(obj, null, 2) + '\n'); }
function readYAML(p) { return YAML.parse(fs.readFileSync(p, 'utf8')); }
function writeYAML(p, obj) {
  fs.mkdirSync(path.dirname(path.resolve(p)), { recursive: true });
  fs.writeFileSync(p, YAML.stringify(obj, { lineWidth: 0 }));
}

// ---------------------------------------------------------------------------
// prepare: pad any image to 3:4 with its border colour, resize onto the master canvas
// ---------------------------------------------------------------------------
async function cmdPrepare(v) {
  const src = await readRGBA(v.input);
  const bs = borderStats(src);
  const targetRatio = MASTER_W / MASTER_H;
  let W = src.width, H = src.height;
  if (W / H > targetRatio) H = Math.round(W / targetRatio); else W = Math.round(H * targetRatio);
  const [r, g, b] = bs.color;
  const padded = await sharp(v.input).ensureAlpha()
    .extend({
      top: Math.floor((H - src.height) / 2), bottom: Math.ceil((H - src.height) / 2),
      left: Math.floor((W - src.width) / 2), right: Math.ceil((W - src.width) / 2),
      background: { r, g, b, alpha: 1 },
    })
    .flatten({ background: { r, g, b } })
    .resize(MASTER_W, MASTER_H, { fit: 'fill', kernel: 'lanczos3' })
    .png().toBuffer();
  await fsp.mkdir(path.dirname(path.resolve(v.out)), { recursive: true });
  await fsp.writeFile(v.out, padded);
  const report = {
    input: v.input, inputSize: [src.width, src.height], out: v.out, outSize: [MASTER_W, MASTER_H],
    borderColor: bs.color, borderMeanDeviation: Number(bs.meanDev.toFixed(1)),
    flatBackground: bs.meanDev < 10,
    advice: bs.meanDev < 10
      ? 'Background is flat: usable as master if the pose is front-facing with nothing covering the face.'
      : 'Background is busy: run the normalize pass (references/layer-prompts.md) before splitting layers.',
  };
  console.log(JSON.stringify(report, null, 2));
}

// ---------------------------------------------------------------------------
// plan: profile.json + tier -> plan.json
// ---------------------------------------------------------------------------
async function cmdPlan(v) {
  const profile = v.profile ? readJSON(v.profile) : {};
  const tier = v.tier || profile.tier || 'standard';
  if (!TIERS[tier]) throw new Error(`Unknown tier ${tier}; use standard or lite`);
  const skip = new Set(profile.skipLayers || []);
  const essentialLayers = ['cutout', 'head_base', 'eye_white', 'iris', 'mouth_closed'];
  for (const reqId of essentialLayers) {
    if (skip.has(reqId)) {
      throw new Error(`Cannot skip essential layer "${reqId}" in profile.skipLayers`);
    }
  }
  const notes = profile.baseline || {};
  // an extra's removeHint goes to every part layer, or only to the layers named in its `removeFrom`
  const removeFor = (id) => (profile.extras || [])
    .filter((e) => !e.removeFrom || e.removeFrom.includes(id)).map((e) => e.removeHint || e.id).filter((h, i, a) => h && a.indexOf(h) === i);
  const layers = TIERS[tier].filter((id) => !skip.has(id)).map((id) => {
    const basePrompt = profile.layerPrompts?.[id] || LAYERS[id].prompt;
    let prompt = LAYERS[id].strategy === 'edit-cut' ? basePrompt : `${GUARD} ${basePrompt}`;
    const removeExtra = removeFor(id);
    if (id === 'head_base' && notes.skin) prompt += ` Skin reference: ${notes.skin}.`;
    if (id === 'head_base' && notes.jaw) prompt += ` Jawline style: ${notes.jaw}.`;
    // extras live in their own layer, so part layers must leave them out; the silhouette (cutout)
    // and full-image edits (edit-cut) must keep them.
    if (removeExtra.length && !LAYERS[id].utility && !LAYERS[id].strategy) prompt += ` Also remove: ${removeExtra.join('; ')}.`;
    if (profile.layerNotes?.[id]) prompt += ` ${profile.layerNotes[id]}`;
    return {
      id, role: id, z: Z[id], rest: LAYERS[id].rest, prompt,
      ...(LAYERS[id].strategy ? { strategy: LAYERS[id].strategy, background: LAYERS[id].background } : {}),
      ...(LAYERS[id].utility ? { utility: true } : {}),
    };
  });
  for (const e of profile.extras || []) {
    if (!EXTRA_ROLES.has(e.role)) throw new Error(`Extra ${e.id}: role must be one of ${[...EXTRA_ROLES].join(', ')}`);
    const defaultZ = e.role === 'nose' ? Z.nose : Z.above_body;
    const z = typeof e.z === 'number' ? e.z : (e.z ? (Z[e.z] ?? defaultZ) : defaultZ);
    const depth = e.depth != null ? e.depth : (e.role === 'nose' ? 0.62 : undefined);
    layers.push({
      id: e.id, role: e.role, z, rest: true,
      prompt: `${GUARD} ${e.prompt}`,
      ...(e.label ? { label: e.label } : {}),
      ...(depth != null ? { depth } : {}),
      ...(e.swing != null ? { swing: e.swing } : {}),
    });
  }
  layers.sort((a, b) => a.z - b.z);
  const faceCrop = profile.faceBox ? faceCropPx(profile.faceBox) : null;
  if (faceCrop) for (const l of layers) if (FACE_LAYERS.has(l.role)) l.crop = faceCrop;
  const plan = { tier, ratio: MASTER_RATIO, quality: MASTER_QUALITY, master: v.master || 'master.png', faceCrop, layers };
  writeJSON(v.out, plan);
  console.log(`plan.json: ${layers.length} layers (${tier}) -> ${v.out}`);
  if (faceCrop) {
    const base = path.dirname(path.resolve(v.out));
    const masterP = path.resolve(base, plan.master);
    if (fs.existsSync(masterP)) {
      const out = path.join(base, 'reports', 'face-crop-preview.jpg');
      fs.mkdirSync(path.dirname(out), { recursive: true });
      const r = faceCrop;
      const svg = Buffer.from(`<svg xmlns="http://www.w3.org/2000/svg" width="${MASTER_W}" height="${MASTER_H}"><rect x="${r.x}" y="${r.y}" width="${r.w}" height="${r.h}" fill="none" stroke="#ff2d55" stroke-width="10"/></svg>`);
      const framed = await sharp(masterP).resize(MASTER_W, MASTER_H).composite([{ input: svg }]).png().toBuffer();
      await sharp(framed).resize(MASTER_W / 4).jpeg({ quality: 85 }).toFile(out);
      console.log(`face crop ${r.w}x${r.h} at (${r.x},${r.y}), zoom x${r.zoom}; preview -> ${out}`);
    }
  }
  for (const l of layers) console.log(`  z=${String(l.z).padStart(2)} ${l.id}${l.rest ? '' : ' (state layer)'}`);
}

let cropRefPromise = null;
function ensureCropRef(master, crop, out) {
  if (!cropRefPromise) {
    cropRefPromise = (async () => {
      await fsp.mkdir(path.dirname(out), { recursive: true });
      await sharp(master).extract({ left: crop.x, top: crop.y, width: crop.w, height: crop.h })
        .resize(MASTER_W, MASTER_H, { kernel: 'lanczos3' }).png().toFile(out);
    })();
  }
  return cropRefPromise;
}
// Paste a layer generated on the zoomed head crop back onto the full master canvas.
async function uncrop(rawCrop, crop, out) {
  const piece = await sharp(rawCrop).ensureAlpha().resize(crop.w, crop.h, { fit: 'fill', kernel: 'lanczos3' }).png().toBuffer();
  await fsp.mkdir(path.dirname(path.resolve(out)), { recursive: true });
  await sharp({ create: { width: MASTER_W, height: MASTER_H, channels: 4, background: { r: 0, g: 0, b: 0, alpha: 0 } } })
    .composite([{ input: piece, left: crop.x, top: crop.y }]).png().toFile(out);
}

// ---------------------------------------------------------------------------
// layers: generate missing layers with a concurrency pool and a budget cap
// ---------------------------------------------------------------------------
async function cmdLayers(v) {
  const provider = resolveProvider(v.provider);
  const plan = readJSON(v.plan);
  const base = path.dirname(path.resolve(v.plan));
  const master = path.resolve(base, v.master || plan.master);
  const dir = path.resolve(base, v.dir || 'layers/raw');
  const ledger = path.join(base, 'generation-tasks.jsonl');
  const legacyLedger = path.join(base, 'evolink-tasks.jsonl');
  const budget = v.budget ? Number(v.budget) : Infinity;
  const only = v.only ? new Set(v.only.split(',')) : null;
  const force = Boolean(v.force);
  const queue = plan.layers.filter((l) => (!only || only.has(l.id)) && (force || !fs.existsSync(path.join(dir, `${l.id}.png`))));
  console.log(`layers: ${queue.length} to generate (${plan.layers.length - queue.length} already present), provider=${provider}, budget $${budget}`);
  const conc = Math.max(1, Number(v.concurrency || 4));
  const results = [];
  let stop = false;
  async function worker() {
    while (queue.length && !stop) {
      const spent = ledgerSpend([ledger, legacyLedger]);
      if (spent.estimatedUsd + ESTIMATED_USD_PER_CALL > budget) {
        stop = true;
        console.warn(`  budget reached ($${spent.estimatedUsd.toFixed(3)} estimated spent), stopping`);
        break;
      }
      const l = queue.shift();
      try {
        let r;
        if (l.crop) {
          const cropRef = path.join(base, 'layers', 'face-crop-ref.png');
          await ensureCropRef(master, l.crop, cropRef);
          const rawCrop = path.join(base, 'layers', 'raw_crop', `${l.id}.png`);
          r = await generateImage(l.prompt, rawCrop, [cropRef], {
            provider, model: v.model,
            ratio: plan.ratio, quality: plan.quality, background: l.background || 'transparent', ledger, tag: `${l.id}@crop`,
          });
          await uncrop(rawCrop, l.crop, path.join(dir, `${l.id}.png`));
        } else {
          r = await generateImage(l.prompt, path.join(dir, `${l.id}.png`), [master], {
            provider, model: v.model,
            ratio: plan.ratio, quality: plan.quality, background: l.background || 'transparent', ledger, tag: l.id,
          });
        }
        results.push({ id: l.id, ok: true, ...r });
      } catch (e) {
        console.error(`  [${l.id}] FAILED: ${e.message}`);
        results.push({ id: l.id, ok: false, error: e.message });
      }
    }
  }
  const t0 = Date.now();
  await Promise.all(Array.from({ length: conc }, worker));
  const total = ledgerSpend([ledger, legacyLedger]);
  const spendNote = total.unbilledCalls
    ? `ledger $${total.usd.toFixed(3)} + ${total.unbilledCalls} unbilled (~$${total.estimatedUsd.toFixed(3)} est) over ${total.n} calls`
    : `ledger total $${total.usd.toFixed(3)} over ${total.n} calls`;
  console.log(`layers done in ${Math.round((Date.now() - t0) / 1000)}s: ${results.filter((r) => r.ok).length} ok, ${results.filter((r) => !r.ok).length} failed; ${spendNote}`);
  if (results.some((r) => !r.ok)) process.exitCode = 2;
}

// ---------------------------------------------------------------------------
// clean: true-RGBA check, background keying fallback, speck removal
// ---------------------------------------------------------------------------
function keyBackground(img, color, tol = 26, soft = 22) {
  const { data, width, height } = img;
  const seen = new Uint8Array(width * height);
  const stack = [];
  const dist = (i) => Math.max(Math.abs(data[i] - color[0]), Math.abs(data[i + 1] - color[1]), Math.abs(data[i + 2] - color[2]));
  for (let x = 0; x < width; x++) { stack.push(x, (height - 1) * width + x); }
  for (let y = 0; y < height; y++) { stack.push(y * width, y * width + width - 1); }
  while (stack.length) {
    const p = stack.pop();
    if (seen[p]) continue;
    const d = dist(p * 4);
    if (d > tol + soft) continue;
    seen[p] = 1;
    const a = d <= tol ? 0 : Math.round(255 * (d - tol) / soft);
    data[p * 4 + 3] = Math.min(data[p * 4 + 3], a);
    if (d > tol) continue;
    const x = p % width, y = (p / width) | 0;
    if (x > 0) stack.push(p - 1); if (x < width - 1) stack.push(p + 1);
    if (y > 0) stack.push(p - width); if (y < height - 1) stack.push(p + width);
  }
}
function despeck(img, minA = 10) {
  const { data } = img;
  let n = 0;
  for (let i = 3; i < data.length; i += 4) if (data[i] > 0 && data[i] < minA) { data[i] = 0; n++; }
  return n;
}
function medianVal(arr) {
  const s = [...arr].sort((a, b) => a - b);
  return s[s.length >> 1];
}
function pxLuma(data, idx) {
  return 0.299 * data[idx] + 0.587 * data[idx + 1] + 0.114 * data[idx + 2];
}
function analyzeNeckPlug(bodyImg, headImg) {
  const head = alphaBBox(headImg, 80);
  if (!head) return { skipped: true, reason: 'no head_base' };
  const W = bodyImg.width, H = bodyImg.height;
  const chinY = head.y + head.h - 1;
  // Derive horizontal neck seed from the actual chin tip (asymmetric ears shift head.x + head.w / 2).
  const chinXs = [];
  const chinSampleTop = Math.max(head.y, chinY - 10);
  for (let y = chinSampleTop; y <= chinY; y++) {
    for (let x = head.x; x < head.x + head.w; x++) {
      if (headImg.data[(y * W + x) * 4 + 3] > 128) chinXs.push(x);
    }
  }
  const cx = chinXs.length ? medianVal(chinXs) : Math.round(head.x + head.w / 2);
  const rs = [], gs = [], bs = [];
  const ySample0 = Math.max(0, chinY + 8);
  const ySample1 = Math.min(H - 1, chinY + Math.max(20, Math.round(head.h * 0.05)));
  for (let y = ySample0; y <= ySample1; y++) {
    for (let x = Math.max(0, cx - 12); x <= Math.min(W - 1, cx + 12); x++) {
      const i = (y * W + x) * 4;
      if (bodyImg.data[i + 3] > 200) {
        rs.push(bodyImg.data[i]);
        gs.push(bodyImg.data[i + 1]);
        bs.push(bodyImg.data[i + 2]);
      }
    }
  }
  if (rs.length < 20) return { skipped: true, reason: 'no opaque neck below chin' };
  const neckColor = [medianVal(rs), medianVal(gs), medianVal(bs)];
  const neckLuma = pxLuma(neckColor, 0);
  const neckWarmth = neckColor[0] - neckColor[2];
  const yRef = Math.min(H - 1, chinY + Math.round(head.h * 0.04));
  const colorDist = (x, y) => {
    const i = (y * W + x) * 4;
    if (bodyImg.data[i + 3] <= 128) return 999;
    const r = bodyImg.data[i], g = bodyImg.data[i + 1], b = bodyImg.data[i + 2];
    if (pxLuma(bodyImg.data, i) < neckLuma - 55) return 999;
    if (Math.abs((r - b) - neckWarmth) > 45) return 999;
    return Math.max(Math.abs(r - neckColor[0]), Math.abs(g - neckColor[1]), Math.abs(b - neckColor[2]));
  };
  let nL = cx, nR = cx;
  const xMinBound = Math.max(0, head.x);
  const xMaxBound = Math.min(W - 1, head.x + head.w - 1);
  while (nL > xMinBound && colorDist(nL - 1, yRef) < 95) nL--;
  while (nR < xMaxBound && colorDist(nR + 1, yRef) < 95) nR++;
  const neckW = nR - nL;
  if (neckW < Math.max(24, head.w * 0.14)) return { skipped: true, reason: 'neck span too narrow' };

  const xSpanStart = Math.round(nL + neckW * 0.05);
  const xSpanEnd = Math.round(nR - neckW * 0.05);
  const xStart = Math.round(nL + neckW * 0.12);
  const xEnd = Math.round(nR - neckW * 0.12);
  let minAboveChin = Infinity, minAboveJaw = Infinity;
  let darkHits = 0, brightHits = 0, totalCols = 0, maxDarkDip = 0, maxBrightJump = 0;

  for (let x = xSpanStart; x <= xSpanEnd; x++) {
    let jawY = -1;
    for (let y = Math.min(H - 1, chinY + 4); y >= head.y; y--) {
      if (headImg.data[(y * W + x) * 4 + 3] > 128) { jawY = y; break; }
    }
    if (jawY < 0 || jawY < head.y + head.h * 0.5) continue;

    let topY = yRef;
    for (let y = yRef; y >= head.y; y--) {
      if (bodyImg.data[(y * W + x) * 4 + 3] > 128) topY = y;
      else break;
    }
    const aboveChin = chinY - topY;
    const aboveJaw = jawY - topY;
    if (aboveChin < minAboveChin) minAboveChin = aboveChin;
    if (aboveJaw < minAboveJaw) minAboveJaw = aboveJaw;

    if (x < xStart || x > xEnd) continue;

    const belowVals = [];
    for (let dy = 8; dy <= 18; dy++) {
      const yy = Math.min(H - 1, jawY + dy);
      const i = (yy * W + x) * 4;
      if (bodyImg.data[i + 3] > 128) belowVals.push(pxLuma(bodyImg.data, i));
    }
    if (!belowVals.length) continue;
    const refL = medianVal(belowVals);

    let minBand = 255;
    for (let dy = -6; dy <= 4; dy++) {
      const yy = Math.max(0, Math.min(H - 1, jawY + dy));
      const i = (yy * W + x) * 4;
      if (bodyImg.data[i + 3] > 128) {
        const l = pxLuma(bodyImg.data, i);
        if (l < minBand) minBand = l;
      }
    }
    const dip = refL - minBand;
    if (dip > maxDarkDip) maxDarkDip = dip;
    if (dip > 28) darkHits++;

    const aboveVals = [];
    for (let dy = 14; dy <= 28; dy++) {
      const yy = Math.max(0, jawY - dy);
      const i = (yy * W + x) * 4;
      if (bodyImg.data[i + 3] > 128) aboveVals.push(pxLuma(bodyImg.data, i));
    }
    if (aboveVals.length) {
      const aboveL = medianVal(aboveVals);
      const jump = aboveL - refL;
      if (jump > maxBrightJump) maxBrightJump = jump;
      if (jump > 22) brightHits++;
    }
    totalCols++;
  }
  if (totalCols < 10) return { skipped: true, reason: 'insufficient neck columns' };

  const minAboveJawRatio = minAboveJaw / Math.max(1, head.h);
  const darkJawFrac = darkHits / totalCols;
  const brightAboveFrac = brightHits / totalCols;
  const reasons = [];
  if (minAboveJawRatio < 0.16) reasons.push('short_or_cutout_plug');
  if (darkJawFrac >= 0.15) reasons.push('residual_chin_line');
  if (brightAboveFrac >= 0.35) reasons.push('bright_face_skin_in_plug');

  return {
    skipped: false,
    head,
    neckColor,
    neckSpan: [nL, nR],
    neckW,
    chinY,
    headH: head.h,
    minAboveChinPx: minAboveChin,
    minAboveJawPx: minAboveJaw,
    minAboveJawRatio: Number(minAboveJawRatio.toFixed(3)),
    darkJawFrac: Number(darkJawFrac.toFixed(3)),
    maxDarkDip: Number(maxDarkDip.toFixed(1)),
    brightAboveFrac: Number(brightAboveFrac.toFixed(3)),
    maxBrightJump: Number(maxBrightJump.toFixed(1)),
    needsRepair: reasons.length > 0,
    reasons,
  };
}
function repairNeckPlug(bodyImg, headImg, analysis) {
  const W = bodyImg.width, H = bodyImg.height;
  const { head, neckColor, neckSpan, neckW, chinY } = analysis;
  const [nL, nR] = neckSpan;

  const jawYArr = new Int32Array(W).fill(-1);
  for (let x = head.x; x < head.x + head.w; x++) {
    for (let y = Math.min(H - 1, chinY + 4); y >= head.y; y--) {
      if (headImg.data[(y * W + x) * 4 + 3] > 128) { jawYArr[x] = y; break; }
    }
  }
  const headLeft = new Int32Array(H).fill(-1);
  const headRight = new Int32Array(H).fill(-1);
  for (let y = head.y; y < head.y + head.h; y++) {
    let l = -1, r = -1;
    for (let x = head.x; x < head.x + head.w; x++) {
      if (headImg.data[(y * W + x) * 4 + 3] > 128) {
        if (l < 0) l = x;
        r = x;
      }
    }
    headLeft[y] = l;
    headRight[y] = r;
  }

  // Extend [nL, nR] outward just enough to include the left/right outer neck lineart
  const yRef = Math.min(H - 1, chinY + Math.round(head.h * 0.04));
  const maxOutline = Math.max(5, Math.round(head.w * 0.015));
  const neckLuma = pxLuma(neckColor, 0);
  const neckSat = Math.max(...neckColor) - Math.min(...neckColor);
  const walkOutline = (startX, step) => {
    let x = startX;
    let sawDark = false;
    for (let s = 0; s < maxOutline; s++) {
      const nx = x + step;
      if (nx < head.x || nx >= head.x + head.w) break;
      const i = (yRef * W + nx) * 4;
      if (bodyImg.data[i + 3] <= 160) break;
      const r = bodyImg.data[i], g = bodyImg.data[i + 1], b = bodyImg.data[i + 2];
      const sat = Math.max(r, g, b) - Math.min(r, g, b);
      if (sat > neckSat + 45 && Math.max(Math.abs(r - neckColor[0]), Math.abs(g - neckColor[1]), Math.abs(b - neckColor[2])) > 55) break;
      const l = pxLuma(bodyImg.data, i);
      if (l < neckLuma - 35) sawDark = true;
      else if (sawDark) break;
      x = nx;
    }
    return x;
  };
  const plugL = walkOutline(nL, -1);
  const plugR = walkOutline(nR, 1);

  // Sample per-column neck color just below the jaw contour
  const colColors = new Map();
  const interiorRs = [], interiorGs = [], interiorBs = [];
  for (let x = plugL; x <= plugR; x++) {
    const jy = jawYArr[x] >= 0 ? jawYArr[x] : chinY;
    const rs = [], gs = [], bs = [], as = [];
    for (let dy = 6; dy <= 14; dy++) {
      const yy = Math.min(H - 1, jy + dy);
      const i = (yy * W + x) * 4;
      if (bodyImg.data[i + 3] > 64) {
        rs.push(bodyImg.data[i]);
        gs.push(bodyImg.data[i + 1]);
        bs.push(bodyImg.data[i + 2]);
        as.push(bodyImg.data[i + 3]);
      }
    }
    if (rs.length) {
      const col = [medianVal(rs), medianVal(gs), medianVal(bs), medianVal(as)];
      colColors.set(x, col);
      if (x >= nL + 6 && x <= nR - 6) {
        interiorRs.push(col[0]);
        interiorGs.push(col[1]);
        interiorBs.push(col[2]);
      }
    } else {
      colColors.set(x, [neckColor[0], neckColor[1], neckColor[2], 255]);
    }
  }
  const interiorSkin = interiorRs.length
    ? [medianVal(interiorRs), medianVal(interiorGs), medianVal(interiorBs)]
    : neckColor;

  // Paint tall rounded-dome neck plug from plugTopY down to jawY[x] + 8
  const plugTopY = Math.max(Math.round(head.y + head.h * 0.32), Math.round(chinY - head.h * 0.34));
  const domeDrop = Math.round(head.h * 0.03);
  const plugCenter = (plugL + plugR) / 2;
  const plugHalfW = Math.max(1, (plugR - plugL) / 2);

  // Clear stray defective face/chin pixels inside head_base outside the plug column or above colTopY
  const clearL = Math.max(head.x, nL - Math.round(neckW * 0.25));
  const clearR = Math.min(head.x + head.w - 1, nR + Math.round(neckW * 0.25));
  for (let x = clearL; x <= clearR; x++) {
    const jy = jawYArr[x];
    if (jy < 0) continue;
    const inPlug = x >= plugL && x <= plugR;
    const u = (x - plugCenter) / plugHalfW;
    const colTopY = Math.round(plugTopY + domeDrop * u * u);
    const yLimit = inPlug ? Math.min(jy, colTopY) : jy;
    for (let y = head.y; y < yLimit; y++) {
      if (headImg.data[(y * W + x) * 4 + 3] > 128) {
        const i = (y * W + x) * 4;
        bodyImg.data[i] = 0; bodyImg.data[i + 1] = 0; bodyImg.data[i + 2] = 0; bodyImg.data[i + 3] = 0;
      }
    }
  }

  for (let x = plugL; x <= plugR; x++) {
    const jy = jawYArr[x] >= 0 ? jawYArr[x] : chinY;
    const u = (x - plugCenter) / plugHalfW;
    const colTopY = Math.round(plugTopY + domeDrop * u * u);
    const [cr, cg, cb, ca] = colColors.get(x);
    const yEnd = Math.min(H - 1, jy + 8);
    for (let y = colTopY; y <= yEnd; y++) {
      if (y < jy - 4) {
        const hl = headLeft[y], hr = headRight[y];
        if (hl < 0 || hr < 0 || x < hl + 3 || x > hr - 3) continue;
      } else if (y < jy) {
        const hl = headLeft[y], hr = headRight[y];
        if (hl < 0 || hr < 0 || x < hl || x > hr) continue;
      }
      const i = (y * W + x) * 4;
      const topDist = y - colTopY;
      // Feather top 6px alpha and blend outline toward interior skin color so top has no dark line
      const topFeather = topDist < 6 ? (topDist + 1) / 6 : 1;
      const rPlug = topDist < 6 ? Math.round(interiorSkin[0] * (1 - topFeather) + cr * topFeather) : cr;
      const gPlug = topDist < 6 ? Math.round(interiorSkin[1] * (1 - topFeather) + cg * topFeather) : cg;
      const bPlug = topDist < 6 ? Math.round(interiorSkin[2] * (1 - topFeather) + cb * topFeather) : cb;
      const aPlug = Math.round(ca * topFeather);

      if (y <= jy + 2) {
        bodyImg.data[i] = rPlug;
        bodyImg.data[i + 1] = gPlug;
        bodyImg.data[i + 2] = bPlug;
        bodyImg.data[i + 3] = aPlug;
      } else {
        // Blend smoothly into existing neck pixels over [jy+3 .. jy+8]
        const t = (yEnd - y) / 6;
        const oa = bodyImg.data[i + 3];
        if (oa > 0) {
          bodyImg.data[i] = Math.round(bodyImg.data[i] * (1 - t) + rPlug * t);
          bodyImg.data[i + 1] = Math.round(bodyImg.data[i + 1] * (1 - t) + gPlug * t);
          bodyImg.data[i + 2] = Math.round(bodyImg.data[i + 2] * (1 - t) + bPlug * t);
          bodyImg.data[i + 3] = Math.round(oa * (1 - t) + aPlug * t);
        } else {
          bodyImg.data[i] = rPlug;
          bodyImg.data[i + 1] = gPlug;
          bodyImg.data[i + 2] = bPlug;
          bodyImg.data[i + 3] = aPlug;
        }
      }
    }
  }
}

// ---------------------------------------------------------------------------
// mouth_open nostril / stray-island sanitizer
// ---------------------------------------------------------------------------
function mouthOpenCeilingY(mb, hb, noseBox = null) {
  const maxAboveMouth = Math.max(14, Math.min(Math.round(mb.h * 0.55), Math.round(hb.h * 0.045)));
  let ceilingY = mb.y - maxAboveMouth;
  if (noseBox) {
    const noseBottom = noseBox.y + noseBox.h;
    const belowNose = Math.min(mb.y - 4, noseBottom + Math.max(3, Math.round((mb.y - noseBottom) * 0.25)));
    ceilingY = Math.max(ceilingY, belowNose);
  }
  return ceilingY;
}

function analyzeMouthOpenIslands(patchImg, mouthClosedImg) {
  const mb = alphaBBox(mouthClosedImg, 60);
  const pb = alphaBBox(patchImg, 20);
  if (!mb || !pb) return { skipped: true, islandCount: 0, strayAboveMouth: false };
  const W = patchImg.width;
  const x0 = pb.x, y0 = pb.y, bw = pb.w, bh = pb.h;
  const seen = new Uint8Array(bw * bh);
  let islandCount = 0;
  let strayAboveMouth = false;
  const stack = [];
  for (let ly = 0; ly < bh; ly++) {
    for (let lx = 0; lx < bw; lx++) {
      const p = ly * bw + lx;
      if (seen[p]) continue;
      if (patchImg.data[((y0 + ly) * W + (x0 + lx)) * 4 + 3] <= 20) continue;
      islandCount++;
      let maxY = -1, count = 0;
      seen[p] = 1;
      stack.push(p);
      while (stack.length) {
        const q = stack.pop();
        const qx = q % bw, qy = (q / bw) | 0;
        const gy = y0 + qy;
        if (gy > maxY) maxY = gy;
        count++;
        for (let dy = -1; dy <= 1; dy++) {
          for (let dx = -1; dx <= 1; dx++) {
            if (!dx && !dy) continue;
            const nx = qx + dx, ny = qy + dy;
            if (nx < 0 || ny < 0 || nx >= bw || ny >= bh) continue;
            const np = ny * bw + nx;
            if (!seen[np] && patchImg.data[((y0 + ny) * W + (x0 + nx)) * 4 + 3] > 20) {
              seen[np] = 1;
              stack.push(np);
            }
          }
        }
      }
      if (count >= 12 && maxY < mb.y - 6) strayAboveMouth = true;
    }
  }
  return { skipped: false, islandCount, strayAboveMouth };
}

function sanitizeMouthOpenPatch(patchImg, mouthClosedImg, headImg, noseImg = null) {
  const mb = alphaBBox(mouthClosedImg, 60);
  const hb = alphaBBox(headImg, 80);
  if (!mb || !hb) return { skipped: true, modified: false };
  const W = patchImg.width, H = patchImg.height;
  const beforeBBox = alphaBBox(patchImg, 60);
  const noseBox = noseImg ? alphaBBox(noseImg, 40) : null;
  const ceilingY = mouthOpenCeilingY(mb, hb, noseBox);

  let droppedPixels = 0;
  for (let y = 0; y < Math.min(H, ceilingY + 6); y++) {
    const feather = y < ceilingY ? 0 : (y - ceilingY) / 6;
    for (let x = 0; x < W; x++) {
      const i = (y * W + x) * 4;
      const a = patchImg.data[i + 3];
      if (a > 0) {
        if (feather === 0) {
          if (a > 2) droppedPixels++;
          patchImg.data[i] = 0; patchImg.data[i + 1] = 0; patchImg.data[i + 2] = 0; patchImg.data[i + 3] = 0;
        } else {
          patchImg.data[i + 3] = Math.round(a * feather);
        }
      }
    }
  }

  const pb = alphaBBox(patchImg, 12);
  if (!pb) return { skipped: true, modified: droppedPixels > 0 };
  const bx = Math.max(0, pb.x - 6), by = Math.max(0, pb.y - 6);
  const bw = Math.min(W - bx, pb.w + 12), bh = Math.min(H - by, pb.h + 12);

  const ax0 = mb.x - Math.round(mb.w * 0.25);
  const ax1 = mb.x + mb.w + Math.round(mb.w * 0.25);
  const ay0 = mb.y - Math.round(mb.h * 0.25);
  const ay1 = mb.y + Math.round(mb.h * 1.6);

  const label = new Int32Array(bw * bh).fill(-1);
  const comps = [];
  const stack = [];
  for (let ly = 0; ly < bh; ly++) {
    for (let lx = 0; lx < bw; lx++) {
      const p = ly * bw + lx;
      if (label[p] >= 0) continue;
      if (patchImg.data[((by + ly) * W + (bx + lx)) * 4 + 3] <= 12) continue;
      const cid = comps.length;
      const pixels = [];
      let overlapsAnchor = false;
      label[p] = cid;
      stack.push(p);
      while (stack.length) {
        const q = stack.pop();
        pixels.push(q);
        const qx = q % bw, qy = (q / bw) | 0;
        const gx = bx + qx, gy = by + qy;
        if (gx >= ax0 && gx <= ax1 && gy >= ay0 && gy <= ay1) overlapsAnchor = true;
        for (let dy = -1; dy <= 1; dy++) {
          for (let dx = -1; dx <= 1; dx++) {
            if (!dx && !dy) continue;
            const nx = qx + dx, ny = qy + dy;
            if (nx < 0 || ny < 0 || nx >= bw || ny >= bh) continue;
            const np = ny * bw + nx;
            if (label[np] < 0 && patchImg.data[((by + ny) * W + (bx + nx)) * 4 + 3] > 12) {
              label[np] = cid;
              stack.push(np);
            }
          }
        }
      }
      comps.push({ cid, pixels, size: pixels.length, overlapsAnchor });
    }
  }

  let primary = null;
  for (const c of comps) {
    if (c.overlapsAnchor && (!primary || c.size > primary.size)) primary = c;
  }
  if (!primary) {
    for (const c of comps) if (!primary || c.size > primary.size) primary = c;
  }

  let droppedIslands = 0;
  if (primary) {
    droppedIslands = Math.max(0, comps.length - 1);
    const keepSeed = new Uint8Array(bw * bh);
    for (const p of primary.pixels) keepSeed[p] = 1;
    const keep = dilate(keepSeed, bw, bh, 4);
    for (let ly = 0; ly < bh; ly++) {
      for (let lx = 0; lx < bw; lx++) {
        if (keep[ly * bw + lx]) continue;
        const i = ((by + ly) * W + (bx + lx)) * 4;
        if (patchImg.data[i + 3] > 2) droppedPixels++;
        patchImg.data[i] = 0; patchImg.data[i + 1] = 0; patchImg.data[i + 2] = 0; patchImg.data[i + 3] = 0;
      }
    }
  }

  const afterBBox = alphaBBox(patchImg, 60);
  return {
    skipped: false,
    modified: droppedPixels > 0,
    ceilingY,
    totalComponents: comps.length,
    droppedIslands,
    droppedPixels,
    beforeBBox: beforeBBox && { x: beforeBBox.x, y: beforeBBox.y, w: beforeBBox.w, h: beforeBBox.h },
    afterBBox: afterBBox && { x: afterBBox.x, y: afterBBox.y, w: afterBBox.w, h: afterBBox.h },
  };
}

// ---------------------------------------------------------------------------
// eye_white eyeshadow mask-leak detector & cleaner
// ---------------------------------------------------------------------------
function analyzeEyeWhiteMask(eyeImg) {
  const ewBox = alphaBBox(eyeImg, 40);
  if (!ewBox) return { skipped: true, reason: 'empty eye_white' };
  const W = eyeImg.width, H = eyeImg.height;
  const bx = Math.max(0, ewBox.x - 4), by = Math.max(0, ewBox.y - 4);
  const bw = Math.min(W - bx, ewBox.w + 8), bh = Math.min(H - by, ewBox.h + 8);
  const midX = Math.round(ewBox.x + ewBox.w / 2);

  const seed = new Uint8Array(bw * bh);
  for (let ly = 0; ly < bh; ly++) {
    for (let lx = 0; lx < bw; lx++) {
      const i = ((by + ly) * W + (bx + lx)) * 4;
      const a = eyeImg.data[i + 3];
      if (a <= 120) continue;
      const r = eyeImg.data[i], g = eyeImg.data[i + 1], b = eyeImg.data[i + 2];
      const luma = (0.299 * r + 0.587 * g + 0.114 * b) / 255;
      const sat = (Math.max(r, g, b) - Math.min(r, g, b)) / 255;
      if (luma > 0.50 && sat <= 0.13 && Math.abs(r - b) <= 34) {
        seed[ly * bw + lx] = 1;
      }
    }
  }

  const scleraMask = new Uint8Array(bw * bh);
  const seen = new Uint8Array(bw * bh);
  const stack = [];
  let foundHalves = 0;
  for (const [hx0, hx1] of [[0, Math.max(0, midX - bx)], [Math.max(0, midX - bx), bw]]) {
    let best = null;
    for (let ly = 0; ly < bh; ly++) {
      for (let lx = hx0; lx < hx1; lx++) {
        const p = ly * bw + lx;
        if (!seed[p] || seen[p]) continue;
        const pixels = [];
        seen[p] = 1;
        stack.push(p);
        while (stack.length) {
          const q = stack.pop();
          pixels.push(q);
          const qx = q % bw, qy = (q / bw) | 0;
          const nb = [
            qx > hx0 ? q - 1 : -1,
            qx + 1 < hx1 ? q + 1 : -1,
            qy > 0 ? q - bw : -1,
            qy + 1 < bh ? q + bw : -1,
          ];
          for (const np of nb) {
            if (np >= 0 && seed[np] && !seen[np]) {
              seen[np] = 1;
              stack.push(np);
            }
          }
        }
        if (!best || pixels.length > best.length) best = pixels;
      }
    }
    if (best && best.length >= 80) {
      foundHalves++;
      for (const p of best) scleraMask[p] = 1;
    }
  }
  if (foundHalves === 0) return { skipped: true, reason: 'no neutral sclera components' };

  // Fill interior 4-connected holes inside each sclera component.
  const ext = new Uint8Array(bw * bh);
  const bStack = [];
  for (let lx = 0; lx < bw; lx++) {
    for (const ly of [0, bh - 1]) {
      const p = ly * bw + lx;
      if (!scleraMask[p] && !ext[p]) { ext[p] = 1; bStack.push(p); }
    }
  }
  for (let ly = 0; ly < bh; ly++) {
    for (const lx of [0, bw - 1]) {
      const p = ly * bw + lx;
      if (!scleraMask[p] && !ext[p]) { ext[p] = 1; bStack.push(p); }
    }
  }
  while (bStack.length) {
    const q = bStack.pop();
    const qx = q % bw, qy = (q / bw) | 0;
    const nb = [
      qx > 0 ? q - 1 : -1,
      qx + 1 < bw ? q + 1 : -1,
      qy > 0 ? q - bw : -1,
      qy + 1 < bh ? q + bw : -1,
    ];
    for (const np of nb) {
      if (np >= 0 && !scleraMask[np] && !ext[np]) {
        ext[np] = 1;
        bStack.push(np);
      }
    }
  }
  let scleraPx = 0;
  for (let p = 0; p < bw * bh; p++) {
    if (!ext[p]) scleraMask[p] = 1;
    if (scleraMask[p]) scleraPx++;
  }

  const scleraKeep1 = dilate(scleraMask, bw, bh, 1);
  const scleraKeep2 = dilate(scleraMask, bw, bh, 2);
  let farLeakPx = 0;
  for (let ly = 0; ly < bh; ly++) {
    for (let lx = 0; lx < bw; lx++) {
      const p = ly * bw + lx;
      if (scleraKeep2[p]) continue;
      const i = ((by + ly) * W + (bx + lx)) * 4;
      const a = eyeImg.data[i + 3];
      if (a <= 56) continue;
      const r = eyeImg.data[i], g = eyeImg.data[i + 1], b = eyeImg.data[i + 2];
      const inside = Math.max(0, Math.min(1, (a / 255 - 0.22) / 0.68));
      const luma = (0.299 * r + 0.587 * g + 0.114 * b) / 255;
      const behind = Math.max(0, Math.min(1, (luma - 0.45) / 0.20));
      const shaderMask = inside * behind;
      const sat = (Math.max(r, g, b) - Math.min(r, g, b)) / 255;
      const warmth = (r - b) / 255;
      if ((shaderMask > 0.25 && (sat > 0.14 || warmth > 0.12)) || shaderMask > 0.35) {
        farLeakPx++;
      }
    }
  }
  const farLeakRatio = farLeakPx / Math.max(1, scleraPx);
  const needsRepair = farLeakRatio >= 0.04 || farLeakPx >= 120;
  return {
    skipped: false,
    box: { x: bx, y: by, w: bw, h: bh },
    scleraMask,
    scleraKeep1,
    scleraKeep2,
    scleraPx,
    farLeakPx,
    farLeakRatio: Number(farLeakRatio.toFixed(4)),
    needsRepair,
  };
}

function blurFloatGrid(src, w, h, r) {
  const tmp = new Float32Array(w * h);
  const out = new Float32Array(w * h);
  for (let y = 0; y < h; y++) {
    for (let x = 0; x < w; x++) {
      let s = 0, n = 0;
      const x0 = Math.max(0, x - r), x1 = Math.min(w - 1, x + r);
      for (let xx = x0; xx <= x1; xx++) { s += src[y * w + xx]; n++; }
      tmp[y * w + x] = s / n;
    }
  }
  for (let y = 0; y < h; y++) {
    const y0 = Math.max(0, y - r), y1 = Math.min(h - 1, y + r);
    for (let x = 0; x < w; x++) {
      let s = 0, n = 0;
      for (let yy = y0; yy <= y1; yy++) { s += tmp[yy * w + x]; n++; }
      out[y * w + x] = s / n;
    }
  }
  return out;
}

function repairEyeWhiteEyeshadow(eyeImg, headImg, analysis) {
  const W = eyeImg.width;
  const { x: bx, y: by, w: bw, h: bh } = analysis.box;
  const clamp01 = (v) => (v < 0 ? 0 : v > 1 ? 1 : v);
  const dr = new Float32Array(bw * bh);
  const dg = new Float32Array(bw * bh);
  const db = new Float32Array(bw * bh);
  let removedPx = 0;

  for (let ly = 0; ly < bh; ly++) {
    for (let lx = 0; lx < bw; lx++) {
      const p = ly * bw + lx;
      if (analysis.scleraKeep1[p]) continue;
      const i = ((by + ly) * W + (bx + lx)) * 4;
      const a = eyeImg.data[i + 3];
      if (a === 0) continue;
      const r = eyeImg.data[i], g = eyeImg.data[i + 1], b = eyeImg.data[i + 2];
      const luma = (0.299 * r + 0.587 * g + 0.114 * b) / 255;
      const sat = (Math.max(r, g, b) - Math.min(r, g, b)) / 255;
      const warmth = (r - b) / 255;
      const chroma = Math.max(sat, warmth);
      const wWarm = clamp01((luma - 0.43) / 0.10) * clamp01((chroma - 0.12) / 0.06);
      const wBright = !analysis.scleraKeep2[p] ? clamp01((luma - 0.48) / 0.12) : 0;
      const w = Math.max(wWarm, wBright);
      if (w <= 0.01) continue;

      const removedAlpha = (a / 255) * w;
      let newA = Math.round(a * (1 - w));
      if (newA < 8) newA = 0;
      if (newA === 0 && a > 40) removedPx++;
      if (newA === 0) {
        eyeImg.data[i] = 0; eyeImg.data[i + 1] = 0; eyeImg.data[i + 2] = 0; eyeImg.data[i + 3] = 0;
      } else {
        eyeImg.data[i + 3] = newA;
      }
      if (headImg && headImg.data[i + 3] > 200) {
        dr[p] = (r - headImg.data[i]) * removedAlpha;
        dg[p] = (g - headImg.data[i + 1]) * removedAlpha;
        db[p] = (b - headImg.data[i + 2]) * removedAlpha;
      }
    }
  }

  if (headImg) {
    const bR = blurFloatGrid(blurFloatGrid(dr, bw, bh, 3), bw, bh, 3);
    const bG = blurFloatGrid(blurFloatGrid(dg, bw, bh, 3), bw, bh, 3);
    const bB = blurFloatGrid(blurFloatGrid(db, bw, bh, 3), bw, bh, 3);
    for (let ly = 0; ly < bh; ly++) {
      for (let lx = 0; lx < bw; lx++) {
        const p = ly * bw + lx;
        const i = ((by + ly) * W + (bx + lx)) * 4;
        if (headImg.data[i + 3] <= 200) continue;
        headImg.data[i] = Math.max(0, Math.min(255, Math.round(headImg.data[i] + 0.75 * bR[p])));
        headImg.data[i + 1] = Math.max(0, Math.min(255, Math.round(headImg.data[i + 1] + 0.75 * bG[p])));
        headImg.data[i + 2] = Math.max(0, Math.min(255, Math.round(headImg.data[i + 2] + 0.75 * bB[p])));
      }
    }
  }
  return { removedPx };
}

/**
 * Bake soft eyelid / eyeshadow wash onto head_base under (and around) eye_white.
 * When eye layers parallax during head turn, pale flesh would otherwise show in the
 * vacated eye sockets. Copies warm crease/shadow tones from eye_white and fills the
 * dilated socket region with a soft mid-lid wash — does not modify eye_white.
 */
function bakeEyeSocketShading(headImg, eyeImg) {
  const W = eyeImg.width, H = eyeImg.height;
  const ewBox = alphaBBox(eyeImg, 40);
  if (!ewBox || !headImg) return { skipped: true, reason: 'missing eye_white or head_base' };

  const midX = Math.round(ewBox.x + ewBox.w / 2);
  const eyes = [
    alphaBBox(eyeImg, 40, 0, midX),
    alphaBBox(eyeImg, 40, midX, W),
  ].filter(Boolean);
  if (eyes.length === 0) return { skipped: true, reason: 'no eye halves' };

  // Sample warm/dark crease & eyeshadow colours from eye_white (non-sclera).
  let sR = 0, sG = 0, sB = 0, sN = 0;
  for (let y = ewBox.y; y < ewBox.y + ewBox.h; y++) {
    for (let x = ewBox.x; x < ewBox.x + ewBox.w; x++) {
      const i = (y * W + x) * 4;
      const a = eyeImg.data[i + 3];
      if (a < 60) continue;
      const r = eyeImg.data[i], g = eyeImg.data[i + 1], b = eyeImg.data[i + 2];
      const luma = (0.299 * r + 0.587 * g + 0.114 * b) / 255;
      const warmth = (r - b) / 255;
      const sat = (Math.max(r, g, b) - Math.min(r, g, b)) / 255;
      if (luma > 0.58) continue; // skip bright sclera
      if (luma < 0.18) continue; // skip pure lash ink
      if (warmth < 0.04 && sat < 0.08) continue;
      sR += r; sG += g; sB += b; sN++;
    }
  }

  // Fallback: darkened local skin near each eye with a warm brown bias.
  if (sN < 40) {
    sR = 0; sG = 0; sB = 0; sN = 0;
    for (const e of eyes) {
      for (let y = e.y; y < e.y + Math.max(4, Math.round(e.h * 0.35)); y++) {
        for (let x = e.x; x < e.x + e.w; x++) {
          const i = (y * W + x) * 4;
          if (headImg.data[i + 3] < 200) continue;
          sR += headImg.data[i] * 0.82 + 18;
          sG += headImg.data[i + 1] * 0.72 + 8;
          sB += headImg.data[i + 2] * 0.62;
          sN++;
        }
      }
    }
  }
  if (sN === 0) return { skipped: true, reason: 'no shadow samples' };

  // Estimate local face skin near the eyes so the wash stays a soft lid tone, not bruise-dark.
  let skR = 0, skG = 0, skB = 0, skN = 0;
  for (const e of eyes) {
    const y0 = Math.max(0, e.y - Math.round(e.h * 0.9));
    const y1 = Math.min(H, e.y + e.h + Math.round(e.h * 0.4));
    const x0 = Math.max(0, e.x - Math.round(e.w * 0.35));
    const x1 = Math.min(W, e.x + e.w + Math.round(e.w * 0.35));
    for (let y = y0; y < y1; y++) {
      for (let x = x0; x < x1; x++) {
        const i = (y * W + x) * 4;
        if (headImg.data[i + 3] < 200) continue;
        if (eyeImg.data[i + 3] > 40) continue; // skip under the open eye
        const r = headImg.data[i], g = headImg.data[i + 1], b = headImg.data[i + 2];
        const luma = (0.299 * r + 0.587 * g + 0.114 * b) / 255;
        if (luma < 0.55 || luma > 0.97) continue;
        skR += r; skG += g; skB += b; skN++;
      }
    }
  }
  if (skN < 20) {
    skR = 248; skG = 220; skB = 205; skN = 1;
  }
  skR /= skN; skG /= skN; skB /= skN;
  // Mix crease into skin for a peach-taupe lid (enough contrast to hide flesh flash).
  const shR = skR * 0.55 + (sR / sN) * 0.45;
  const shG = skG * 0.55 + (sG / sN) * 0.45;
  const shB = skB * 0.55 + (sB / sN) * 0.45;

  // Coverage: eye_white + short upper-lid band, dilated for head-turn parallax.
  const margin = Math.max(16, Math.round(Math.max(...eyes.map((e) => e.h)) * 0.38));
  const seed = new Uint8Array(W * H);
  for (let p = 0; p < W * H; p++) seed[p] = eyeImg.data[p * 4 + 3] > 40 ? 1 : 0;
  for (const e of eyes) {
    const top = Math.max(0, e.y - Math.round(e.h * 0.4));
    const bot = e.y + Math.round(e.h * 0.55);
    const x0 = Math.max(0, e.x - Math.round(e.w * 0.06));
    const x1 = Math.min(W, e.x + e.w + Math.round(e.w * 0.06));
    for (let y = top; y < bot; y++) {
      for (let x = x0; x < x1; x++) {
        const nx = (x - (e.x + e.w / 2)) / (e.w * 0.55);
        const ny = (y - (e.y + e.h * 0.25)) / (e.h * 0.65);
        if (nx * nx + ny * ny <= 1) seed[y * W + x] = 1;
      }
    }
  }
  const cover = dilate(seed, W, H, margin);
  const coverF = new Float32Array(W * H);
  for (let p = 0; p < W * H; p++) coverF[p] = cover[p] ? 1 : 0;
  const soft = blurFloatGrid(blurFloatGrid(coverF, W, H, Math.max(3, Math.round(margin / 3))), W, H, Math.max(2, Math.round(margin / 4)));

  // Soft crease/eyeshadow transfer from eye_white (skip sclera & ink).
  const dR = new Float32Array(W * H);
  const dG = new Float32Array(W * H);
  const dB = new Float32Array(W * H);
  for (let y = Math.max(0, ewBox.y - margin); y < Math.min(H, ewBox.y + ewBox.h + margin); y++) {
    for (let x = Math.max(0, ewBox.x - margin); x < Math.min(W, ewBox.x + ewBox.w + margin); x++) {
      const p = y * W + x;
      const i = p * 4;
      const a = eyeImg.data[i + 3];
      if (a < 30 || headImg.data[i + 3] < 200) continue;
      const r = eyeImg.data[i], g = eyeImg.data[i + 1], b = eyeImg.data[i + 2];
      const luma = (0.299 * r + 0.587 * g + 0.114 * b) / 255;
      if (luma > 0.58 || luma < 0.22) continue;
      const warmth = (r - b) / 255;
      if (warmth < 0.05) continue;
      const w = (a / 255) * Math.min(1, Math.max(0, (0.58 - luma) / 0.28)) * 0.65;
      const tR = r * 0.4 + skR * 0.6;
      const tG = g * 0.4 + skG * 0.6;
      const tB = b * 0.4 + skB * 0.6;
      dR[p] = (tR - headImg.data[i]) * w;
      dG[p] = (tG - headImg.data[i + 1]) * w;
      dB[p] = (tB - headImg.data[i + 2]) * w;
    }
  }
  const bR = blurFloatGrid(blurFloatGrid(dR, W, H, 4), W, H, 3);
  const bG = blurFloatGrid(blurFloatGrid(dG, W, H, 4), W, H, 3);
  const bB = blurFloatGrid(blurFloatGrid(dB, W, H, 4), W, H, 3);

  let paintedPx = 0;
  const minLuma = 0.74; // soft eyelid floor — not bruise-dark
  for (let y = 0; y < H; y++) {
    for (let x = 0; x < W; x++) {
      const p = y * W + x;
      const wSoft = soft[p];
      if (wSoft < 0.02) continue;
      const i = p * 4;
      if (headImg.data[i + 3] < 200) continue;

      const hr = headImg.data[i], hg = headImg.data[i + 1], hb = headImg.data[i + 2];
      const skinLuma = (0.299 * hr + 0.587 * hg + 0.114 * hb) / 255;
      if (skinLuma < minLuma) continue;

      let eyeBoost = 0;
      for (const e of eyes) {
        const cx = e.x + e.w / 2, cy = e.y + e.h * 0.42;
        const nx = (x - cx) / (e.w * 0.6 + margin);
        const ny = (y - cy) / (e.h * 0.72 + margin * 0.55);
        const d = nx * nx + ny * ny;
        if (d < 1) {
          const radial = 1 - d;
          const upper = Math.max(0, 1 - (y - e.y) / Math.max(1, e.h * 1.05));
          eyeBoost = Math.max(eyeBoost, radial * (0.55 + 0.45 * upper));
        }
      }
      // Darken anything brighter than a soft lid; strongest on very pale pixels.
      const pale = Math.max(0, Math.min(1, (skinLuma - minLuma) / 0.18));
      const wash = wSoft * Math.max(eyeBoost, 0.35 * wSoft) * (0.22 + 0.38 * pale);
      let nr = hr, ng = hg, nb = hb;
      if (wash > 0.01) {
        nr = hr * (1 - wash) + shR * wash;
        ng = hg * (1 - wash) + shG * wash;
        nb = hb * (1 - wash) + shB * wash;
      }
      const t = 0.45 * wSoft;
      if (t > 0.01) {
        nr += t * bR[p];
        ng += t * bG[p];
        nb += t * bB[p];
      }
      nr = Math.max(0, Math.min(255, nr));
      ng = Math.max(0, Math.min(255, ng));
      nb = Math.max(0, Math.min(255, nb));
      const outL = (0.299 * nr + 0.587 * ng + 0.114 * nb) / 255;
      if (outL < minLuma && skinLuma > outL) {
        const lift = (minLuma - outL) / Math.max(1e-6, (skinLuma - outL));
        const k = Math.max(0, Math.min(1, lift));
        nr = nr * (1 - k) + hr * k;
        ng = ng * (1 - k) + hg * k;
        nb = nb * (1 - k) + hb * k;
      }
      if (Math.abs(nr - hr) + Math.abs(ng - hg) + Math.abs(nb - hb) < 1.5) continue;
      headImg.data[i] = Math.round(nr);
      headImg.data[i + 1] = Math.round(ng);
      headImg.data[i + 2] = Math.round(nb);
      paintedPx++;
    }
  }
  return { skipped: false, paintedPx, shadowRgb: [Math.round(shR), Math.round(shG), Math.round(shB)], margin };
}

async function cmdClean(v) {
  const plan = readJSON(v.plan);
  const base = path.dirname(path.resolve(v.plan));
  const inDir = path.resolve(base, v.in || 'layers/raw');
  const outDir = path.resolve(base, v.out || 'layers/clean');
  const report = [];
  const masterImg = await readRGBA(path.resolve(base, plan.master), MASTER_W, MASTER_H);
  const ordered = [...plan.layers].sort((a, b) => (a.strategy === 'edit-cut') - (b.strategy === 'edit-cut'));
  for (const l of ordered) {
    const src = path.join(inDir, `${l.id}.png`);
    if (!fs.existsSync(src)) { report.push({ id: l.id, status: 'missing' }); continue; }
    if (l.strategy === 'edit-cut') {
      // the feature region comes from already-cleaned anchor layers
      const headP = path.join(outDir, 'head_base.png');
      const anchorId = l.role === 'eyes_closed' ? 'eye_white' : 'mouth_closed';
      const anchorP = path.join(outDir, `${anchorId}.png`);
      if (!fs.existsSync(anchorP) || !fs.existsSync(headP)) { report.push({ id: l.id, status: `missing anchor (${anchorId}/head_base)` }); continue; }
      const headImg = await readRGBA(headP);
      const anchor = await readRGBA(anchorP), hb = alphaBBox(headImg, 80);
      // face interior = head_base alpha eroded by ~2.5% of the head width
      const outside = new Uint8Array(MASTER_W * MASTER_H);
      for (let p = 0; p < outside.length; p++) outside[p] = headImg.data[p * 4 + 3] > 128 ? 0 : 1;
      const grown = dilate(outside, MASTER_W, MASTER_H, Math.max(4, Math.round(hb.w * 0.025)));
      const faceInterior = new Uint8Array(outside.length);
      for (let p = 0; p < outside.length; p++) faceInterior[p] = grown[p] ? 0 : 1;
      const edit = await readRGBA(src, MASTER_W, MASTER_H);
      let ellipses;
      let noseImg = null;
      if (l.role === 'eyes_closed') {
        const ab = alphaBBox(anchor, 60);
        const mid = Math.round(ab.x + ab.w / 2);
        ellipses = [alphaBBox(anchor, 60, 0, mid), alphaBBox(anchor, 60, mid, MASTER_W)].filter(Boolean).map((e) => ({
          cx: e.x + e.w / 2, cy: e.y + e.h / 2, rx: e.w * 0.78,
          // Nearly round eyes (mascot eyes) sit close to the nose; the tall anime ellipse
          // would swallow the muzzle. Keep the blink patch on the eye itself.
          ry: e.h / Math.max(1, e.w) > 0.85 ? e.h * 0.52 : Math.max(e.h * 1.0, e.w * 0.5),
        }));
      } else {
        const mb = alphaBBox(anchor, 60);
        const noseP = path.join(outDir, 'nose.png');
        noseImg = fs.existsSync(noseP) ? await readRGBA(noseP) : null;
        const noseBox = noseImg ? alphaBBox(noseImg, 40) : null;
        const ceilingY = mouthOpenCeilingY(mb, hb, noseBox);
        for (let p = 0; p < ceilingY * MASTER_W; p++) faceInterior[p] = 0;
        ellipses = [{ cx: mb.x + mb.w / 2, cy: mb.y + mb.h / 2 + hb.h * 0.035, rx: Math.max(mb.w * 1.0, hb.w * 0.13), ry: Math.max(mb.w * 0.8, hb.h * 0.1) }];
      }
      const patch = cutEditPatch(edit, masterImg, ellipses, faceInterior);
      let mouthSanitize = null;
      if (l.role === 'mouth_open' && !v['no-mouth-repair']) {
        mouthSanitize = sanitizeMouthOpenPatch(patch, anchor, headImg, noseImg);
        if (!mouthSanitize.skipped && mouthSanitize.modified) {
          patch.count = alphaBBox(patch, 128)?.count ?? patch.count;
          console.log(`  [mouth_open] stripped ${mouthSanitize.droppedIslands} stray island(s) / ${mouthSanitize.droppedPixels}px above ceiling y=${mouthSanitize.ceilingY}`);
        }
      }
      if (l.role === 'eyes_closed') {
        const midX = Math.round(alphaBBox(anchor, 60).x + alphaBBox(anchor, 60).w / 2);
        const eyeBoxes = [alphaBBox(anchor, 60, 0, midX), alphaBBox(anchor, 60, midX, MASTER_W)].filter(Boolean);
        const roundEyes = eyeBoxes.some((e) => e.h / Math.max(1, e.w) > 0.85);
        if (roundEyes) {
          const eyeMask = new Uint8Array(MASTER_W * MASTER_H);
          for (let p = 0; p < eyeMask.length; p++) eyeMask[p] = anchor.data[p * 4 + 3] > 40 ? 1 : 0;
          const keep = dilate(eyeMask, MASTER_W, MASTER_H, 10);
          let kept = 0;
          for (let p = 0; p < keep.length; p++) {
            if (!keep[p]) patch.data[p * 4 + 3] = 0;
            else if (patch.data[p * 4 + 3] > 128) kept++;
          }
          patch.count = kept;
        }
      }
      await writeRGBA(path.join(outDir, `${l.id}.png`), patch);
      const bb = alphaBBox(patch);
      report.push({
        id: l.id, status: patch.count > 50 ? 'ok' : 'empty patch', strategy: 'edit-cut', channels: 4, resized: false, keyed: false,
        patchPixels: patch.count, ellipses, bbox: bb && { x: bb.x, y: bb.y, w: bb.w, h: bb.h },
        ...(mouthSanitize ? { mouthSanitize } : {}),
      });
      continue;
    }
    const meta = await sharp(src).metadata();
    const img = await readRGBA(src, MASTER_W, MASTER_H);
    const resized = meta.width !== MASTER_W || meta.height !== MASTER_H;
    // judge transparency inside the region the model actually generated (the head crop for face layers)
    const R = l.crop || { x: 0, y: 0, w: MASTER_W, h: MASTER_H };
    const cornerIdx = [[R.x, R.y], [R.x + R.w - 1, R.y], [R.x, R.y + R.h - 1], [R.x + R.w - 1, R.y + R.h - 1]].map(([x, y]) => y * MASTER_W + x);
    const corners = cornerIdx.map((p) => img.data[p * 4 + 3]);
    let zero = 0;
    for (let y = R.y; y < R.y + R.h; y++) for (let x = R.x; x < R.x + R.w; x++) if (img.data[(y * MASTER_W + x) * 4 + 3] === 0) zero++;
    const zeroFrac = zero / (R.w * R.h);
    let keyed = false;
    if (!meta.hasAlpha || corners.some((a) => a > 8) || zeroFrac < 0.2) {
      const sub = { data: Buffer.alloc(R.w * R.h * 4), width: R.w, height: R.h };
      for (let y = 0; y < R.h; y++) img.data.copy(sub.data, y * R.w * 4, ((R.y + y) * MASTER_W + R.x) * 4, ((R.y + y) * MASTER_W + R.x + R.w) * 4);
      keyBackground(sub, borderStats(sub).color);
      for (let y = 0; y < R.h; y++) sub.data.copy(img.data, ((R.y + y) * MASTER_W + R.x) * 4, y * R.w * 4, (y + 1) * R.w * 4);
      keyed = true;
    }
    const specks = despeck(img);
    await writeRGBA(path.join(outDir, `${l.id}.png`), img);
    const bb = alphaBBox(img);
    report.push({
      id: l.id, status: 'ok', srcSize: [meta.width, meta.height], channels: meta.channels, resized, keyed, generatedOn: l.crop ? 'face crop' : 'full canvas',
      cornersAlpha: corners, transparentFraction: Number(zeroFrac.toFixed(3)), specksRemoved: specks,
      bbox: bb && { x: bb.x, y: bb.y, w: bb.w, h: bb.h },
    });
  }
  const bodyCleanP = path.join(outDir, 'body.png');
  const headCleanP = path.join(outDir, 'head_base.png');
  const eyeCleanP = path.join(outDir, 'eye_white.png');
  if (fs.existsSync(eyeCleanP)) {
    const eyeImg = await readRGBA(eyeCleanP);
    const headImg = fs.existsSync(headCleanP) ? await readRGBA(headCleanP) : null;
    const eyeAnalysis = analyzeEyeWhiteMask(eyeImg);
    const eyeEntry = report.find((r) => r.id === 'eye_white');
    if (!eyeAnalysis.skipped && eyeAnalysis.needsRepair && !v['no-eye-repair']) {
      const rep = repairEyeWhiteEyeshadow(eyeImg, headImg, eyeAnalysis);
      await writeRGBA(eyeCleanP, eyeImg);
      if (headImg) await writeRGBA(headCleanP, headImg);
      const after = analyzeEyeWhiteMask(eyeImg);
      const bb = alphaBBox(eyeImg);
      if (eyeEntry) {
        if (bb) eyeEntry.bbox = { x: bb.x, y: bb.y, w: bb.w, h: bb.h };
        eyeEntry.eyeWhiteMask = {
          status: 'repaired',
          repaired: true,
          removedPx: rep.removedPx,
          before: { farLeakPx: eyeAnalysis.farLeakPx, farLeakRatio: eyeAnalysis.farLeakRatio },
          after: { farLeakPx: after.farLeakPx, farLeakRatio: after.farLeakRatio },
        };
      }
      console.log(`  [eye-white] repaired eyeshadow leak: ${(eyeAnalysis.farLeakRatio * 100).toFixed(1)}% (${eyeAnalysis.farLeakPx}px) -> ${(after.farLeakRatio * 100).toFixed(1)}% (${after.farLeakPx}px)`);
    } else if (eyeEntry) {
      eyeEntry.eyeWhiteMask = {
        status: eyeAnalysis.skipped ? 'skipped' : (eyeAnalysis.needsRepair ? 'needs_repair' : 'ok'),
        repaired: false,
        ...(eyeAnalysis.skipped ? { reason: eyeAnalysis.reason } : {
          scleraPx: eyeAnalysis.scleraPx,
          farLeakPx: eyeAnalysis.farLeakPx,
          farLeakRatio: eyeAnalysis.farLeakRatio,
        }),
      };
    }
  }
  if (fs.existsSync(bodyCleanP) && fs.existsSync(headCleanP)) {
    const bodyImg = await readRGBA(bodyCleanP);
    const headImg = await readRGBA(headCleanP);
    const analysis = analyzeNeckPlug(bodyImg, headImg);
    const bodyEntry = report.find((r) => r.id === 'body');
    const summary = (a) => (a.skipped ? { skipped: true, reason: a.reason } : {
      neckSpan: a.neckSpan,
      minAboveChinPx: a.minAboveChinPx,
      minAboveJawPx: a.minAboveJawPx,
      minAboveJawRatio: a.minAboveJawRatio,
      darkJawFrac: a.darkJawFrac,
      maxDarkDip: a.maxDarkDip,
      brightAboveFrac: a.brightAboveFrac,
      maxBrightJump: a.maxBrightJump,
      reasons: a.reasons,
    });
    if (!analysis.skipped && analysis.needsRepair && !v['no-neck-repair']) {
      repairNeckPlug(bodyImg, headImg, analysis);
      await writeRGBA(bodyCleanP, bodyImg);
      const after = analyzeNeckPlug(bodyImg, headImg);
      const bb = alphaBBox(bodyImg);
      if (bodyEntry) {
        if (bb) bodyEntry.bbox = { x: bb.x, y: bb.y, w: bb.w, h: bb.h };
        bodyEntry.neckPlug = { status: 'repaired', repaired: true, before: summary(analysis), after: summary(after) };
      }
      console.log(`  [neck-plug] repaired body (${analysis.reasons.join(', ')}): minAboveJaw ${(analysis.minAboveJawRatio * 100).toFixed(1)}% -> ${(after.minAboveJawRatio * 100).toFixed(1)}%, darkJaw ${(analysis.darkJawFrac * 100).toFixed(0)}% -> ${(after.darkJawFrac * 100).toFixed(0)}%`);
    } else if (bodyEntry) {
      bodyEntry.neckPlug = {
        status: analysis.skipped ? 'skipped' : (analysis.needsRepair ? 'needs_repair' : 'ok'),
        repaired: false,
        ...summary(analysis),
      };
    }
  }
  writeJSON(path.join(base, 'reports', 'clean.json'), report);
  for (const r of report) {
    const extra = r.strategy === 'edit-cut' ? `  edit-cut patch ${r.patchPixels}px` : r.status === 'ok' ? `  ch=${r.channels} transparent=${(r.transparentFraction * 100).toFixed(1)}%${r.keyed ? ' KEYED' : ''}${r.resized ? ' RESIZED' : ''}` : '';
    console.log(`  ${r.id.padEnd(14)} ${r.status}${extra}`);
  }
}

// ---------------------------------------------------------------------------
// lock: colour-lock visible pixels to the master; measure drift + holes
// ---------------------------------------------------------------------------
function irisEffectiveAlpha(irisA, eyeImg, i) {
  // iris is visible only inside the eye-white alpha and where that layer is bright (not lashes)
  const a = eyeImg.data[i + 3] / 255;
  if (a < 0.05) return 0;
  const r = eyeImg.data[i], g = eyeImg.data[i + 1], b = eyeImg.data[i + 2];
  const luma = (0.299 * r + 0.587 * g + 0.114 * b) / 255;
  const inside = Math.min(1, Math.max(0, (a - 0.08) / 0.28));
  const behind = Math.min(1, Math.max(0, (luma - 0.34) / 0.24));
  return irisA * inside * behind;
}
async function cmdLock(v) {
  const plan = readJSON(v.plan);
  const base = path.dirname(path.resolve(v.plan));
  const inDir = path.resolve(base, v.in || 'layers/clean');
  const outDir = path.resolve(base, v.out || 'layers/locked');
  const master = await readRGBA(path.resolve(base, plan.master), MASTER_W, MASTER_H);
  const tol = Number(v.tolerance ?? 48);
  const restLayers = plan.layers.filter((l) => l.rest && fs.existsSync(path.join(inDir, `${l.id}.png`)));
  const imgs = {};
  for (const l of plan.layers) {
    const p = path.join(inDir, `${l.id}.png`);
    if (fs.existsSync(p)) imgs[l.id] = await readRGBA(p);
  }
  const bs = borderStats(master);
  const N = MASTER_W * MASTER_H;
  // Silhouette clip: nothing may show where the master shows background (keeps amodal fills,
  // which sit inside the silhouette, and drops invented hair/cloth outside it).
  // Preferred silhouette = the `cutout` utility layer (soft alpha); fallback = backdrop-colour mask.
  let sil;
  let silSource;
  if (imgs.cutout) {
    silSource = 'cutout layer';
    const ca = new Uint8Array(N);
    for (let p = 0; p < N; p++) ca[p] = imgs.cutout.data[p * 4 + 3];
    sil = new Uint8Array(N); // 1-px max filter so antialiased edges are not shaved
    for (let y = 0; y < MASTER_H; y++) for (let x = 0; x < MASTER_W; x++) {
      let m = 0;
      for (let dy = -1; dy <= 1; dy++) for (let dx = -1; dx <= 1; dx++) {
        const xx = x + dx, yy = y + dy;
        if (xx >= 0 && yy >= 0 && xx < MASTER_W && yy < MASTER_H) m = Math.max(m, ca[yy * MASTER_W + xx]);
      }
      sil[y * MASTER_W + x] = m;
    }
  } else {
    silSource = 'backdrop colour';
    const cm0 = masterCharMask(master);
    const keep0 = dilate(cm0.mask, MASTER_W, MASTER_H, Number(v['clip-radius'] ?? 2));
    sil = new Uint8Array(N);
    for (let p = 0; p < N; p++) sil[p] = keep0[p] ? 255 : 0;
  }
  const cm = { mask: new Uint8Array(N) };
  for (let p = 0; p < N; p++) cm.mask[p] = sil[p] > 128 ? 1 : 0;
  const clipR = imgs.cutout ? 1 : Number(v['clip-radius'] ?? 2);
  const clipped = {};
  if (!v['no-clip']) {
    for (const l of plan.layers) {
      const img = imgs[l.id]; if (!img || l.utility) continue;
      let n = 0;
      for (let p = 0; p < N; p++) {
        const a = img.data[p * 4 + 3];
        if (a > sil[p]) { if (a - sil[p] > 60) n++; img.data[p * 4 + 3] = sil[p]; }
      }
      clipped[l.id] = n;
    }
  }
  const stats = Object.fromEntries(restLayers.map((l) => [l.id, { owned: 0, locked: 0, diffSum: 0, interior: 0 }]));
  let charPx = 0, holePx = 0;
  const holes = Buffer.alloc(N * 4);
  const order = [...restLayers].sort((a, b) => b.z - a.z); // top -> bottom
  const ownerIdx = new Int16Array(N).fill(-1);
  const origRGB = new Uint8Array(N * 3); // owner colours before locking, for the drift metric
  for (let p = 0; p < N; p++) {
    const i = p * 4;
    const mr = master.data[i], mg = master.data[i + 1], mb = master.data[i + 2];
    const isChar = cm.mask[p] === 1;
    let cover = 0; let owner = -1;
    let remaining = 1, aboveOwner = 1;
    for (let oi = 0; oi < order.length; oi++) {
      const l = order[oi];
      const img = imgs[l.id];
      let a = img.data[i + 3] / 255;
      if (l.role === 'iris' && imgs.eye_white) a = irisEffectiveAlpha(a, imgs.eye_white, i);
      if (owner < 0 && a >= 0.9) { owner = oi; aboveOwner = remaining; }
      cover += remaining * a; remaining *= (1 - a);
      if (remaining < 0.02) break;
    }
    if (isChar) {
      charPx++;
      if (cover < 0.5) { holePx++; holes[i] = 255; holes[i + 3] = 255; }
    }
    if (owner >= 0 && isChar) {
      ownerIdx[p] = owner;
      const l = order[owner], img = imgs[l.id];
      origRGB[p * 3] = img.data[i]; origRGB[p * 3 + 1] = img.data[i + 1]; origRGB[p * 3 + 2] = img.data[i + 2];
      const d = Math.max(Math.abs(img.data[i] - mr), Math.abs(img.data[i + 1] - mg), Math.abs(img.data[i + 2] - mb));
      const s = stats[l.id];
      s.owned++;
      // Optional colour lock (off by default): copying master pixels into the visible layer at soft
      // edges prints ghosts of the layers above (bang outlines, eye rings) onto lower layers.
      if (v['color-lock'] && d <= tol && img.data[i + 3] >= 250 && aboveOwner > 0.98) {
        img.data[i] = mr; img.data[i + 1] = mg; img.data[i + 2] = mb; s.locked++;
      }
    }
  }
  // Drift metric on interior pixels only (all 8 neighbours share the owner): antialiased seams
  // between layers are not drift and would otherwise dominate small visible areas.
  for (let y = 1; y < MASTER_H - 1; y++) for (let x = 1; x < MASTER_W - 1; x++) {
    const p = y * MASTER_W + x, o = ownerIdx[p];
    if (o < 0) continue;
    let interior = true;
    for (let dy = -1; dy <= 1 && interior; dy++) for (let dx = -1; dx <= 1; dx++) if (ownerIdx[p + dy * MASTER_W + dx] !== o) { interior = false; break; }
    if (!interior) continue;
    const i = p * 4, s = stats[order[o].id];
    s.interior++;
    s.diffSum += (Math.abs(origRGB[p * 3] - master.data[i]) + Math.abs(origRGB[p * 3 + 1] - master.data[i + 1]) + Math.abs(origRGB[p * 3 + 2] - master.data[i + 2])) / 3;
  }
  for (const l of plan.layers) if (imgs[l.id]) await writeRGBA(path.join(outDir, `${l.id}.png`), imgs[l.id]);
  await writeRGBA(path.join(base, 'reports', 'holes.png'), { data: holes, width: MASTER_W, height: MASTER_H });
  const report = {
    tolerance: tol, masterBackground: bs.color, characterPixels: charPx, silhouetteSource: silSource, clipRadius: clipR, clippedOutsideSilhouette: clipped,
    holePixels: holePx, holeFraction: Number((holePx / Math.max(1, charPx)).toFixed(4)),
    layers: Object.fromEntries(Object.entries(stats).map(([id, s]) => [id, {
      ownedPixels: s.owned, interiorPixels: s.interior, lockedFraction: Number((s.locked / Math.max(1, s.owned)).toFixed(3)),
      meanDiffBeforeLock: Number((s.diffSum / Math.max(1, s.interior)).toFixed(2)),
    }])),
  };
  writeJSON(path.join(base, 'reports', 'lock.json'), report);
  console.log(`lock: silhouette from ${silSource}; holes ${(report.holeFraction * 100).toFixed(2)}% of character pixels; clipped outside silhouette: ${JSON.stringify(clipped)}`);
  for (const [id, s] of Object.entries(report.layers)) {
    console.log(`  ${id.padEnd(14)} owned=${String(s.ownedPixels).padStart(8)} interior=${String(s.interiorPixels).padStart(8)} meanDiff=${String(s.meanDiffBeforeLock).padStart(6)} locked=${(s.lockedFraction * 100).toFixed(1)}%`);
  }
}

// ---------------------------------------------------------------------------
// calibrate: landmarks from layer alphas -> rig.yaml
// ---------------------------------------------------------------------------
async function cmdCalibrate(v) {
  const plan = readJSON(v.plan);
  const base = path.dirname(path.resolve(v.plan));
  const dir = path.resolve(base, v.in || 'layers/locked');
  const profile = v.profile ? readJSON(v.profile) : {};
  const imgs = {};
  for (const l of plan.layers) {
    const p = path.join(dir, `${l.id}.png`);
    if (fs.existsSync(p)) imgs[l.id] = await readRGBA(p);
  }
  if (!imgs.head_base) throw new Error('calibrate needs head_base');
  const head = alphaBBox(imgs.head_base, 80);
  const cx = head.x + head.w / 2;
  const split = (id, thr = 60) => {
    if (!imgs[id]) return null;
    const midX = Math.round(cx);
    const L = alphaBBox(imgs[id], thr, 0, midX);
    const R = alphaBBox(imgs[id], thr, midX, MASTER_W);
    return { L: L && { x: L.x, y: L.y, w: L.w, h: L.h }, R: R && { x: R.x, y: R.y, w: R.w, h: R.h } };
  };
  const box = (id, thr = 60) => { if (!imgs[id]) return null; const b = alphaBBox(imgs[id], thr); return b && { x: b.x, y: b.y, w: b.w, h: b.h }; };
  const eyes = split('eye_white');
  const iris = split('iris');
  const brows = split('brows');
  const closed = split('eyes_closed');
  const mouth = box('mouth_closed') || box('mouth_open');
  const mouthOpen = box('mouth_open');
  const nose = box('nose');
  const bodyB = box('body');
  const front = box('front_hair');
  const back = box('back_hair');
  // face ellipse: ears widen the head bbox, so take the width at eye height as face width
  const eyeY = eyes?.L && eyes?.R ? (eyes.L.y + eyes.L.h / 2 + eyes.R.y + eyes.R.h / 2) / 2 : head.y + head.h * 0.55;
  const faceCy = head.y + head.h * 0.52;
  const chinY = head.y + head.h;
  const landmarks = {
    head: { x: head.x, y: head.y, w: head.w, h: head.h },
    headCenter: { x: cx, y: faceCy },
    face: { rx: head.w * 0.42, ry: head.h * 0.5 },
    headPivot: { x: cx, y: chinY - head.h * 0.04 },
    eyeLine: eyeY,
    eyeL: eyes?.L, eyeR: eyes?.R, irisL: iris?.L, irisR: iris?.R,
    browL: brows?.L, browR: brows?.R, closedL: closed?.L, closedR: closed?.R,
    mouth, mouthOpen,
    ...(nose ? { nose } : {}),
    body: bodyB,
    neckY: chinY,
    hairTop: Math.min(front?.y ?? head.y, back?.y ?? head.y, head.y),
    frontHair: front, backHair: back,
  };
  const problems = [];
  if (!eyes?.L || !eyes?.R) problems.push('eye_white: could not find both eyes');
  if (iris && (!iris.L || !iris.R)) problems.push('iris: could not find both irises');
  if (mouth && mouth.y < eyeY) problems.push('mouth is above the eye line');
  const parts = plan.layers.filter((l) => imgs[l.id] && !l.utility).map((l) => ({
    id: l.id, role: l.role, z: l.z, rest: l.rest,
    ...(l.label ? { label: l.label } : {}),
    ...(l.depth != null ? { depth: l.depth } : {}),
    ...(l.swing != null ? { swing: l.swing } : {}),
  }));
  const rig = {
    schema: CHARACTER_SCHEMA,
    width: MASTER_W,
    height: MASTER_H,
    meta: {
      name: profile.name || { ko: '캐릭터', en: 'Character', ja: 'キャラクター', zh: '角色' },
      intro: profile.intro || { ko: '', en: '', ja: '', zh: '' },
      generatedBy: profile.generatedBy || inferGeneratedBy(base),
      tier: plan.tier,
    },
    landmarks,
    parts,
    tuning: { headTurn: 1, hairSwing: 1, breath: 1, ...(profile.tuning || {}) },
    problems,
  };
  writeYAML(path.resolve(base, v.out || 'rig.yaml'), rig);
  console.log(`rig.yaml written: ${parts.length} parts; head ${head.w}x${head.h} at (${head.x},${head.y}); problems: ${problems.length ? problems.join('; ') : 'none'}`);
}

// ---------------------------------------------------------------------------
// audit: static gates
// ---------------------------------------------------------------------------
async function cmdAudit(v) {
  const base = path.resolve(v.dir || '.');
  const plan = readJSON(path.join(base, 'plan.json'));
  const rig = readYAML(path.join(base, 'rig.yaml'));
  const clean = fs.existsSync(path.join(base, 'reports/clean.json')) ? readJSON(path.join(base, 'reports/clean.json')) : [];
  const lock = fs.existsSync(path.join(base, 'reports/lock.json')) ? readJSON(path.join(base, 'reports/lock.json')) : null;
  const gates = [];
  const gate = (id, name, level, detail) => gates.push({ id, name, level, detail });
  // A1 canvas + true alpha
  const missing = clean.filter((c) => c.status !== 'ok').map((c) => c.id);
  const notRGBA = clean.filter((c) => c.status === 'ok' && c.channels !== 4).map((c) => c.id);
  const keyed = clean.filter((c) => c.keyed).map((c) => c.id);
  const resized = clean.filter((c) => c.resized).map((c) => c.id);
  gate('A1', 'all layers present, native RGBA, same canvas',
    missing.length ? 'FATAL' : (notRGBA.length || keyed.length || resized.length ? 'WARN' : 'PASS'),
    { missing, notRGBA, keyedFallback: keyed, resized });
  // A2 holes
  if (lock) {
    const hf = lock.holeFraction;
    gate('A2', 'no holes: character pixels covered by the rest-pose layers', hf > 0.03 ? 'FATAL' : hf > 0.012 ? 'WARN' : 'PASS',
      { holeFraction: hf, hint: 'see reports/holes.png (red = master pixels no layer covers)' });
    // A3 drift
    const n = (s) => s.interiorPixels ?? s.ownedPixels;
    const bad = Object.entries(lock.layers).filter(([, s]) => n(s) > 500 && s.meanDiffBeforeLock > 25).map(([id]) => id);
    const warn = Object.entries(lock.layers).filter(([, s]) => n(s) > 500 && s.meanDiffBeforeLock > 12 && s.meanDiffBeforeLock <= 25).map(([id]) => id);
    gate('A3', 'registration: visible pixels match the master', bad.length ? 'FATAL' : warn.length ? 'WARN' : 'PASS',
      { misaligned: bad, slightDrift: warn, perLayer: Object.fromEntries(Object.entries(lock.layers).map(([k, s]) => [k, s.meanDiffBeforeLock])) });
  }
  const L = rig.landmarks;
  // A4 irises
  if (L.irisL && L.irisR) {
    const ratios = [L.irisL, L.irisR].map((b) => b.h / b.w);
    const flat = ratios.some((r) => r < 0.9);
    const sizeMismatch = Math.abs(L.irisL.w - L.irisR.w) / Math.max(L.irisL.w, L.irisR.w) > 0.2;
    gate('A4', 'irises are complete ovals and similar size', flat || sizeMismatch ? 'WARN' : 'PASS',
      { heightToWidth: ratios.map((r) => Number(r.toFixed(2))), sizeMismatch, hint: 'h/w < 0.9 usually means the lid cut the iris flat' });
  } else if (plan.layers.some((l) => l.id === 'iris')) gate('A4', 'irises found', 'FATAL', { irisL: L.irisL, irisR: L.irisR });
  // A5 eye symmetry + inside head
  if (L.eyeL && L.eyeR) {
    const dy = Math.abs((L.eyeL.y + L.eyeL.h / 2) - (L.eyeR.y + L.eyeR.h / 2)) / rig.height;
    const inside = [L.eyeL, L.eyeR].every((e) => e.x >= L.head.x && e.x + e.w <= L.head.x + L.head.w && e.y > L.head.y);
    gate('A5', 'two eyes, level, inside the head', dy > 0.02 || !inside ? 'FATAL' : dy > 0.008 ? 'WARN' : 'PASS', { eyeLevelDelta: Number(dy.toFixed(4)), inside });
  } else gate('A5', 'two eyes found', 'FATAL', {});
  // A6 mouth/brows placement
  if (L.mouth) {
    const ok = L.mouth.y > L.eyeLine && L.mouth.y < L.head.y + L.head.h && Math.abs(L.mouth.x + L.mouth.w / 2 - L.headCenter.x) < L.head.w * 0.12;
    gate('A6', 'mouth centred below the eyes', ok ? 'PASS' : 'FATAL', { mouth: L.mouth });
  }
  if (L.mouthOpen && L.mouth) {
    const off = Math.abs((L.mouthOpen.x + L.mouthOpen.w / 2) - (L.mouth.x + L.mouth.w / 2)) / L.head.w;
    const rigTop = L.mouthOpen.y + L.mouthOpen.h * 0.25;
    const closedAnchorY = L.mouth.y + L.mouth.h * 0.35;
    const anchorDelta = (rigTop - closedAnchorY) / L.head.h;
    const noseOverlapPx = L.nose ? Math.max(0, (L.nose.y + L.nose.h) - L.mouthOpen.y) : 0;
    let islands = { skipped: true, islandCount: 0, strayAboveMouth: false };
    const moLockedP = path.join(base, 'layers/locked/mouth_open.png');
    const mcLockedP = path.join(base, 'layers/locked/mouth_closed.png');
    if (fs.existsSync(moLockedP) && fs.existsSync(mcLockedP)) {
      islands = analyzeMouthOpenIslands(await readRGBA(moLockedP), await readRGBA(mcLockedP));
    }
    const a7Fatal = noseOverlapPx > 0 || islands.strayAboveMouth || anchorDelta < -0.045 || anchorDelta > 0.06;
    const a7Warn = off > 0.08 || Math.abs(anchorDelta) > 0.028 || islands.islandCount > 1;
    gate('A7', 'open mouth sits cleanly on the closed mouth without nostril bleed', a7Fatal ? 'FATAL' : a7Warn ? 'WARN' : 'PASS', {
      centreOffsetOfHeadWidth: Number(off.toFixed(3)),
      rigTopAnchorDeltaOfHeadHeight: Number(anchorDelta.toFixed(4)),
      noseOverlapPx,
      islandCount: islands.islandCount,
      strayAboveMouth: islands.strayAboveMouth,
    });
  }
  if (rig.problems?.length) gate('A8', 'calibration problems', 'FATAL', { problems: rig.problems });
  const bodyLockedP = path.join(base, 'layers/locked/body.png');
  const headLockedP = path.join(base, 'layers/locked/head_base.png');
  if (fs.existsSync(bodyLockedP) && fs.existsSync(headLockedP)) {
    const bodyImg = await readRGBA(bodyLockedP);
    const headImg = await readRGBA(headLockedP);
    const np = analyzeNeckPlug(bodyImg, headImg);
    if (np.skipped) {
      gate('A9', 'neck plug height and clean jaw seam', 'PASS', { skipped: true, reason: np.reason });
    } else {
      const fatal = np.minAboveJawRatio < 0.08 || np.darkJawFrac >= 0.3 || (np.brightAboveFrac >= 0.5 && np.maxBrightJump > 30);
      const warn = np.minAboveJawRatio < 0.14 || np.darkJawFrac >= 0.12 || np.brightAboveFrac >= 0.25;
      gate('A9', 'neck plug height and clean jaw seam', fatal ? 'FATAL' : warn ? 'WARN' : 'PASS', {
        minAboveJawPx: np.minAboveJawPx,
        minAboveJawRatio: np.minAboveJawRatio,
        darkJawFrac: np.darkJawFrac,
        maxDarkDip: np.maxDarkDip,
        brightAboveFrac: np.brightAboveFrac,
        maxBrightJump: np.maxBrightJump,
        reasons: np.reasons,
        hint: 'checks for V-cutouts, short neck plugs, and residual chin/jaw outlines causing double lines on look-up/tilt',
      });
    }
  }
  const eyeLockedP = path.join(base, 'layers/locked/eye_white.png');
  if (fs.existsSync(eyeLockedP)) {
    const eyeImg = await readRGBA(eyeLockedP);
    const ew = analyzeEyeWhiteMask(eyeImg);
    if (ew.skipped) {
      gate('A10', 'eye_white iris mask has no eyeshadow/skin leak', 'PASS', { skipped: true, reason: ew.reason });
    } else {
      const level = ew.farLeakRatio >= 0.12 ? 'FATAL' : (ew.farLeakRatio >= 0.04 || ew.farLeakPx >= 120) ? 'WARN' : 'PASS';
      gate('A10', 'eye_white iris mask has no eyeshadow/skin leak', level, {
        scleraPx: ew.scleraPx,
        farLeakPx: ew.farLeakPx,
        farLeakRatio: ew.farLeakRatio,
        hint: 'bright warm eyeshadow or skin outside sclera leaks the iris mask on downward/upward gaze',
      });
    }
  }
  const verdict = gates.some((g) => g.level === 'FATAL') ? 'FAIL' : 'PASS';
  writeJSON(path.join(base, 'reports', 'audit.json'), { verdict, gates });
  for (const g of gates) console.log(`  ${g.level.padEnd(5)} ${g.id} ${g.name}  ${JSON.stringify(g.detail)}`);
  console.log(`audit verdict: ${verdict}`);
  if (verdict === 'FAIL') process.exitCode = 3;
}

// ---------------------------------------------------------------------------
// sheet: layer breakdown + rest composite vs master
// ---------------------------------------------------------------------------
function checkerSVG(w, h, s = 24) {
  return Buffer.from(`<svg xmlns="http://www.w3.org/2000/svg" width="${w}" height="${h}"><defs><pattern id="c" width="${s * 2}" height="${s * 2}" patternUnits="userSpaceOnUse"><rect width="${s * 2}" height="${s * 2}" fill="#2a2d3a"/><rect width="${s}" height="${s}" fill="#353948"/><rect x="${s}" y="${s}" width="${s}" height="${s}" fill="#353948"/></pattern></defs><rect width="100%" height="100%" fill="url(#c)"/></svg>`);
}
function labelSVG(w, h, text) {
  const esc = String(text).replace(/&/g, '&amp;').replace(/</g, '&lt;');
  return Buffer.from(`<svg xmlns="http://www.w3.org/2000/svg" width="${w}" height="${h}"><rect width="100%" height="100%" fill="#111318"/><text x="${w / 2}" y="${h * 0.68}" font-family="Helvetica, Arial, sans-serif" font-size="${Math.round(h * 0.5)}" fill="#e8e8ee" text-anchor="middle">${esc}</text></svg>`);
}
async function cmdSheet(v) {
  const plan = readJSON(v.plan);
  const base = path.dirname(path.resolve(v.plan));
  const dir = path.resolve(base, v.in || 'layers/locked');
  const outDir = path.resolve(base, v.out || 'sheets');
  await fsp.mkdir(outDir, { recursive: true });
  const tw = 360, th = 480, lh = 40;
  const tiles = [{ id: 'master', file: path.resolve(base, plan.master) }, ...plan.layers.map((l) => ({ id: l.id, file: path.join(dir, `${l.id}.png`) }))]
    .filter((t) => fs.existsSync(t.file));
  const cols = Math.min(6, tiles.length);
  const rows = Math.ceil(tiles.length / cols);
  const comps = [];
  for (let k = 0; k < tiles.length; k++) {
    const t = tiles[k];
    const x = (k % cols) * tw, y = Math.floor(k / cols) * (th + lh);
    const img = await sharp(t.file).resize(tw, th, { fit: 'fill' }).png().toBuffer();
    comps.push({ input: await sharp(checkerSVG(tw, th)).png().toBuffer(), left: x, top: y });
    comps.push({ input: img, left: x, top: y });
    comps.push({ input: await sharp(labelSVG(tw, lh, `${k === 0 ? '' : `${k}. `}${t.id}`)).png().toBuffer(), left: x, top: y + th });
  }
  await sharp({ create: { width: cols * tw, height: rows * (th + lh), channels: 4, background: '#111318' } })
    .composite(comps).jpeg({ quality: 90 }).toFile(path.join(outDir, 'layers-breakdown.jpg'));
  // rest composite vs master vs |diff|
  const rest = plan.layers.filter((l) => l.rest && fs.existsSync(path.join(dir, `${l.id}.png`)));
  const master = await readRGBA(path.resolve(base, plan.master), MASTER_W, MASTER_H);
  const bs = borderStats(master);
  const [br, bgc, bb] = bs.color;
  const layered = [];
  for (const l of rest) layered.push({ input: path.join(dir, `${l.id}.png`) });
  const compBuf = await sharp({ create: { width: MASTER_W, height: MASTER_H, channels: 4, background: { r: br, g: bgc, b: bb, alpha: 1 } } })
    .composite(layered).raw().toBuffer();
  const diff = Buffer.alloc(MASTER_W * MASTER_H * 4);
  let sum = 0;
  for (let i = 0; i < diff.length; i += 4) {
    const d = (Math.abs(compBuf[i] - master.data[i]) + Math.abs(compBuf[i + 1] - master.data[i + 1]) + Math.abs(compBuf[i + 2] - master.data[i + 2])) / 3;
    sum += d;
    const e = Math.min(255, d * 4);
    diff[i] = e; diff[i + 1] = e * 0.35; diff[i + 2] = 0; diff[i + 3] = 255;
  }
  const meanDiff = sum / (MASTER_W * MASTER_H);
  const half = (buf) => sharp(buf, { raw: { width: MASTER_W, height: MASTER_H, channels: 4 } }).resize(MASTER_W / 2, MASTER_H / 2).png().toBuffer();
  const lab = (t) => sharp(labelSVG(MASTER_W / 2, 56, t)).png().toBuffer();
  await sharp({ create: { width: MASTER_W * 1.5, height: MASTER_H / 2 + 56, channels: 4, background: '#111318' } })
    .composite([
      { input: await half(master.data), left: 0, top: 0 },
      { input: await half(compBuf), left: MASTER_W / 2, top: 0 },
      { input: await half(diff), left: MASTER_W, top: 0 },
      { input: await lab('master (Nano Banana 3)'), left: 0, top: MASTER_H / 2 },
      { input: await lab(`${rest.length} layers re-composited`), left: MASTER_W / 2, top: MASTER_H / 2 },
      { input: await lab(`difference x4 (mean ${meanDiff.toFixed(2)}/255)`), left: MASTER_W, top: MASTER_H / 2 },
    ]).jpeg({ quality: 90 }).toFile(path.join(outDir, 'recomposite-vs-master.jpg'));
  console.log(`sheets -> ${outDir} (recomposite mean diff ${meanDiff.toFixed(2)}/255)`);
  writeJSON(path.join(base, 'reports', 'sheet.json'), { recompositeMeanDiff: Number(meanDiff.toFixed(3)), layers: tiles.length - 1 });
}

// ---------------------------------------------------------------------------
// build: Ravatar character package (model.yaml + parts/*.webp + master.png + rig.yaml)
// ---------------------------------------------------------------------------
async function cmdBuild(v) {
  const base = path.resolve(v.dir || '.');
  const rigPath = path.join(base, 'rig.yaml');
  if (!fs.existsSync(rigPath)) throw new Error(`Missing rig.yaml in ${base}`);
  const rig = readYAML(rigPath);
  const planPath = path.join(base, 'plan.json');
  const plan = fs.existsSync(planPath) ? readJSON(planPath) : null;
  const layerDir = path.resolve(base, v.in || 'layers/locked');
  const targetH = Number(v.height || rig.height || MASTER_H);
  if (!Number.isFinite(targetH) || targetH <= 0) throw new Error(`Invalid height: ${v.height}`);
  const scale = targetH / rig.height;
  const W = Math.round(rig.width * scale), H = Math.round(rig.height * scale);
  const pad = 6;
  const quality = Number(v.quality || 90);
  const slug = v.slug || 'character';
  const outDir = path.resolve(base, v.out || path.join('dist', slug));
  const partsDir = path.join(outDir, 'parts');
  await fsp.mkdir(partsDir, { recursive: true });
  for (const name of await fsp.readdir(partsDir)) {
    if (name.endsWith('.webp')) await fsp.unlink(path.join(partsDir, name));
  }

  const sortedRigParts = [...(rig.parts || [])].sort((a, b) => a.z - b.z);
  const parts = [];
  let bytes = 0;
  for (const p of sortedRigParts) {
    const file = path.join(layerDir, `${p.id}.png`);
    if (!fs.existsSync(file)) throw new Error(`Missing layer PNG for build: ${file}`);
    const meta = await sharp(file).metadata();
    let img = sharp(file).ensureAlpha();
    if (meta.width !== W || meta.height !== H) {
      img = img.resize(W, H, { fit: 'fill', kernel: 'lanczos3' });
    }
    const raw = await img.raw().toBuffer({ resolveWithObject: true });
    const bb = alphaBBox({ data: raw.data, width: W, height: H }, 2);
    if (!bb) {
      console.warn(`  [build] skipping empty layer ${p.id}`);
      continue;
    }
    const x = Math.max(0, bb.x - pad), y = Math.max(0, bb.y - pad);
    const w = Math.min(W - x, bb.w + pad * 2), h = Math.min(H - y, bb.h + pad * 2);
    const webp = await sharp(raw.data, { raw: { width: W, height: H, channels: 4 } })
      .extract({ left: x, top: y, width: w, height: h })
      .webp({ quality, alphaQuality: 100, effort: 5 })
      .toBuffer();
    const relSrc = `parts/${p.id}.webp`;
    await fsp.writeFile(path.join(outDir, relSrc), webp);
    bytes += webp.length;
    parts.push({ ...p, crop: { x, y, w, h }, src: relSrc });
  }

  const sc = (o) => {
    if (Math.abs(scale - 1) < 1e-9 || o == null) return o;
    if (typeof o === 'number') return Number((o * scale).toFixed(2));
    if (Array.isArray(o)) return o.map(sc);
    if (typeof o === 'object') return Object.fromEntries(Object.entries(o).map(([k, val]) => [k, sc(val)]));
    return o;
  };
  const scaledLandmarks = sc(rig.landmarks);
  const tuning = { headTurn: 1, hairSwing: 1, breath: 1, ...(rig.tuning || {}) };
  const model = {
    schema: CHARACTER_SCHEMA,
    width: W,
    height: H,
    meta: rig.meta || {},
    landmarks: scaledLandmarks,
    parts,
    tuning,
  };
  writeYAML(path.join(outDir, 'model.yaml'), model);

  const outRig = { ...rig, width: W, height: H, landmarks: scaledLandmarks, tuning };
  writeYAML(path.join(outDir, 'rig.yaml'), { ...outRig, schema: CHARACTER_SCHEMA });

  const masterSrc = path.resolve(base, v.master || plan?.master || 'master.png');
  if (fs.existsSync(masterSrc)) {
    const mMeta = await sharp(masterSrc).metadata();
    const outMaster = path.join(outDir, 'master.png');
    if (mMeta.width === W && mMeta.height === H && mMeta.format === 'png') {
      await fsp.copyFile(masterSrc, outMaster);
    } else {
      await sharp(masterSrc).resize(W, H, { fit: 'fill', kernel: 'lanczos3' }).png().toFile(outMaster);
    }
  } else {
    console.warn(`  [build] master.png not found at ${masterSrc}; tray icon will fall back to head_base`);
  }

  console.log(`built Ravatar character package -> ${outDir}: ${parts.length} parts, WebP ${(bytes / 1024).toFixed(1)} KB, canvas ${W}x${H}`);
}

// ---------------------------------------------------------------------------
// validate: verify packaged character directory matches Ravatar CharacterModel contract
// ---------------------------------------------------------------------------
function isFiniteNum(x) { return typeof x === 'number' && Number.isFinite(x); }
function isRect(r) { return r && typeof r === 'object' && isFiniteNum(r.x) && isFiniteNum(r.y) && isFiniteNum(r.w) && isFiniteNum(r.h); }
function isSafeRelativePath(src) {
  if (typeof src !== 'string' || !src.length || src.includes('\\') || src.startsWith('data:')) return false;
  if (path.posix.isAbsolute(src) || path.win32.isAbsolute(src)) return false;
  return src.split('/').every((seg) => seg !== '..');
}

async function cmdValidate(v) {
  const dir = path.resolve(v.dir || '.');
  const checks = [];
  const add = (id, level, detail) => checks.push({ id, level, detail });

  const modelPath = path.join(dir, 'model.yaml');
  if (!fs.existsSync(modelPath)) {
    add('V1', 'FAIL', `missing model.yaml at ${modelPath}`);
    for (const c of checks) console.log(`  ${c.level.padEnd(4)} ${c.id} ${c.detail}`);
    console.log('validate verdict: FAIL');
    process.exitCode = 3;
    return;
  }

  let model;
  try { model = readYAML(modelPath); } catch (e) {
    add('V1', 'FAIL', `invalid model.yaml: ${e.message}`);
    for (const c of checks) console.log(`  ${c.level.padEnd(4)} ${c.id} ${c.detail}`);
    console.log('validate verdict: FAIL');
    process.exitCode = 3;
    return;
  }

  const schemaOk = typeof model.schema === 'string' && model.schema.length > 0;
  const dimsOk = isFiniteNum(model.width) && model.width > 0 && isFiniteNum(model.height) && model.height > 0;
  add('V1', schemaOk && dimsOk ? (model.schema === CHARACTER_SCHEMA ? 'PASS' : 'WARN') : 'FAIL',
    `schema=${model.schema} canvas=${model.width}x${model.height}`);

  const L = model.landmarks;
  const lmErrors = [];
  if (!L || typeof L !== 'object') {
    lmErrors.push('missing landmarks object');
  } else {
    if (!isRect(L.head) || L.head.w <= 0 || L.head.h <= 0) lmErrors.push('invalid landmarks.head');
    if (!L.headCenter || !isFiniteNum(L.headCenter.x) || !isFiniteNum(L.headCenter.y)) lmErrors.push('invalid landmarks.headCenter');
    if (!L.face || !isFiniteNum(L.face.rx) || L.face.rx <= 0 || !isFiniteNum(L.face.ry) || L.face.ry <= 0) lmErrors.push('invalid landmarks.face');
    if (!L.headPivot || !isFiniteNum(L.headPivot.x) || !isFiniteNum(L.headPivot.y)) lmErrors.push('invalid landmarks.headPivot');
    if (!isFiniteNum(L.neckY)) lmErrors.push('invalid landmarks.neckY');
    for (const optRect of ['eyeL', 'eyeR', 'irisL', 'irisR', 'browL', 'browR', 'closedL', 'closedR', 'mouth', 'mouthOpen', 'nose', 'body', 'frontHair', 'backHair']) {
      if (L[optRect] != null && !isRect(L[optRect])) lmErrors.push(`invalid landmarks.${optRect}`);
    }
    for (const optNum of ['eyeLine', 'hairTop']) {
      if (L[optNum] != null && !isFiniteNum(L[optNum])) lmErrors.push(`invalid landmarks.${optNum}`);
    }
  }
  add('V2', lmErrors.length ? 'FAIL' : 'PASS', lmErrors.length ? lmErrors.join('; ') : 'landmarks valid');

  const partErrors = [];
  const seenIds = new Set();
  let totalWebpBytes = 0;
  if (!Array.isArray(model.parts) || model.parts.length === 0) {
    partErrors.push('parts must be a non-empty array');
  } else {
    for (const p of model.parts) {
      if (!p || typeof p.id !== 'string' || !p.id) { partErrors.push('part missing id'); continue; }
      if (seenIds.has(p.id)) partErrors.push(`duplicate part id: ${p.id}`);
      seenIds.add(p.id);
      if (typeof p.role !== 'string' || !p.role) partErrors.push(`${p.id}: missing role`);
      if (!isFiniteNum(p.z)) partErrors.push(`${p.id}: non-finite z`);
      if (!isRect(p.crop) || p.crop.w <= 0 || p.crop.h <= 0 || p.crop.x < 0 || p.crop.y < 0 ||
          p.crop.x + p.crop.w > model.width + 0.5 || p.crop.y + p.crop.h > model.height + 0.5) {
        partErrors.push(`${p.id}: invalid crop ${JSON.stringify(p.crop)}`);
      }
      if (!isSafeRelativePath(p.src)) {
        partErrors.push(`${p.id}: unsafe or invalid relative src "${p.src}"`);
        continue;
      }
      const partFile = path.join(dir, p.src);
      if (!fs.existsSync(partFile)) {
        partErrors.push(`${p.id}: missing texture ${p.src}`);
        continue;
      }
      try {
        const stat = fs.statSync(partFile);
        totalWebpBytes += stat.size;
        const meta = await sharp(partFile).metadata();
        if (!meta.hasAlpha) partErrors.push(`${p.id}: texture has no alpha channel`);
        if (meta.width !== Math.round(p.crop.w) || meta.height !== Math.round(p.crop.h)) {
          partErrors.push(`${p.id}: image ${meta.width}x${meta.height} != crop ${Math.round(p.crop.w)}x${Math.round(p.crop.h)}`);
        }
      } catch (e) {
        partErrors.push(`${p.id}: failed to decode ${p.src}: ${e.message}`);
      }
    }
  }
  add('V3', partErrors.length ? 'FAIL' : 'PASS',
    partErrors.length ? partErrors.join('; ') : `${model.parts.length} parts verified (${(totalWebpBytes / 1024).toFixed(1)} KB)`);

  const masterFile = path.join(dir, 'master.png');
  if (!fs.existsSync(masterFile)) {
    add('V4', 'WARN', 'master.png not found (tray icon falls back to head_base)');
  } else {
    try {
      const mMeta = await sharp(masterFile).metadata();
      const ok = mMeta.width === Math.round(model.width) && mMeta.height === Math.round(model.height);
      add('V4', ok ? 'PASS' : 'FAIL', `master.png ${mMeta.width}x${mMeta.height} vs model ${Math.round(model.width)}x${Math.round(model.height)}`);
    } catch (e) {
      add('V4', 'FAIL', `master.png unreadable: ${e.message}`);
    }
  }

  for (const c of checks) console.log(`  ${c.level.padEnd(4)} ${c.id} ${c.detail}`);
  const verdict = checks.some((c) => c.level === 'FAIL') ? 'FAIL' : 'PASS';
  console.log(`validate verdict: ${verdict}`);
  if (verdict === 'FAIL') process.exitCode = 3;
}

// ---------------------------------------------------------------------------
// repair: deterministic post-build repair of an existing packaged character dir
// ---------------------------------------------------------------------------
async function unpackModelParts(dir, model) {
  const W = Math.round(model.width), H = Math.round(model.height);
  const imgs = {};
  for (const p of model.parts || []) {
    const file = path.join(dir, p.src);
    if (!fs.existsSync(file)) continue;
    const raw = await sharp(file).ensureAlpha().raw().toBuffer({ resolveWithObject: true });
    const full = Buffer.alloc(W * H * 4);
    for (let y = 0; y < raw.info.height; y++) {
      const gy = Math.round(p.crop.y) + y;
      if (gy < 0 || gy >= H) continue;
      raw.data.copy(full, (gy * W + Math.round(p.crop.x)) * 4, y * raw.info.width * 4, (y + 1) * raw.info.width * 4);
    }
    imgs[p.id] = { data: full, width: W, height: H };
  }
  return imgs;
}

async function cmdRepair(v) {
  const dir = path.resolve(v.dir || '.');
  const modelPath = path.join(dir, 'model.yaml');
  if (!fs.existsSync(modelPath)) throw new Error(`Missing model.yaml at ${modelPath}`);
  const model = readYAML(modelPath);
  const rigPath = path.join(dir, 'rig.yaml');
  const rig = fs.existsSync(rigPath) ? readYAML(rigPath) : null;
  const W = Math.round(model.width), H = Math.round(model.height);
  const quality = Number(v.quality || 90);
  const pad = 6;
  const targets = v.only
    ? new Set(v.only.split(',').map((s) => s.trim()).filter(Boolean))
    : new Set(['mouth_open', 'body', 'eye_white', 'eye_socket']);

  const imgs = await unpackModelParts(dir, model);
  const modified = new Set();

  if (targets.has('mouth_open') && !v['no-mouth-repair'] && imgs.mouth_open && imgs.mouth_closed && imgs.head_base) {
    const res = sanitizeMouthOpenPatch(imgs.mouth_open, imgs.mouth_closed, imgs.head_base, imgs.nose || null);
    if (!res.skipped && res.modified) {
      modified.add('mouth_open');
      const bb = alphaBBox(imgs.mouth_open, 60);
      if (bb) model.landmarks.mouthOpen = { x: bb.x, y: bb.y, w: bb.w, h: bb.h };
      console.log(`  [repair:mouth_open] dropped ${res.droppedIslands} island(s) / ${res.droppedPixels}px above ceiling y=${res.ceilingY}; bbox ${JSON.stringify(res.beforeBBox)} -> ${JSON.stringify(model.landmarks.mouthOpen)}`);
    } else {
      console.log('  [repair:mouth_open] ok (no nostril bleed or stray islands)');
    }
  }

  if (targets.has('body') && !v['no-neck-repair'] && imgs.body && imgs.head_base) {
    const before = analyzeNeckPlug(imgs.body, imgs.head_base);
    if (!before.skipped && before.needsRepair) {
      repairNeckPlug(imgs.body, imgs.head_base, before);
      const after = analyzeNeckPlug(imgs.body, imgs.head_base);
      modified.add('body');
      const bb = alphaBBox(imgs.body, 60);
      if (bb) model.landmarks.body = { x: bb.x, y: bb.y, w: bb.w, h: bb.h };
      console.log(`  [repair:body] neck plug (${before.reasons.join(', ')}): minAboveJaw ${(before.minAboveJawRatio * 100).toFixed(1)}% -> ${(after.minAboveJawRatio * 100).toFixed(1)}%, darkJaw ${(before.darkJawFrac * 100).toFixed(0)}% -> ${(after.darkJawFrac * 100).toFixed(0)}%`);
    } else {
      console.log(`  [repair:body] ok (${before.skipped ? before.reason : `minAboveJaw ${(before.minAboveJawRatio * 100).toFixed(1)}%`})`);
    }
  }

  if (targets.has('eye_white') && !v['no-eye-repair'] && imgs.eye_white) {
    const before = analyzeEyeWhiteMask(imgs.eye_white);
    if (!before.skipped && before.needsRepair) {
      const rep = repairEyeWhiteEyeshadow(imgs.eye_white, imgs.head_base || null, before);
      const after = analyzeEyeWhiteMask(imgs.eye_white);
      modified.add('eye_white');
      if (imgs.head_base) modified.add('head_base');
      const ewBox = alphaBBox(imgs.eye_white, 60);
      if (ewBox) {
        const midX = Math.round(ewBox.x + ewBox.w / 2);
        const eL = alphaBBox(imgs.eye_white, 60, 0, midX);
        const eR = alphaBBox(imgs.eye_white, 60, midX, W);
        if (eL) model.landmarks.eyeL = { x: eL.x, y: eL.y, w: eL.w, h: eL.h };
        if (eR) model.landmarks.eyeR = { x: eR.x, y: eR.y, w: eR.w, h: eR.h };
        if (eL && eR) model.landmarks.eyeLine = (eL.y + eL.h / 2 + eR.y + eR.h / 2) / 2;
      }
      console.log(`  [repair:eye_white] eyeshadow leak ${(before.farLeakRatio * 100).toFixed(1)}% (${before.farLeakPx}px) -> ${(after.farLeakRatio * 100).toFixed(1)}% (${after.farLeakPx}px), removed ${rep.removedPx}px`);
    } else {
      console.log(`  [repair:eye_white] ok (${before.skipped ? before.reason : `farLeak ${(before.farLeakRatio * 100).toFixed(2)}%`})`);
    }
  }

  // Fill pale eye sockets on head_base so head-turn parallax does not flash flesh.
  if ((targets.has('eye_socket') || targets.has('eye_white') || targets.has('head_base'))
      && !v['no-socket-repair'] && imgs.eye_white && imgs.head_base) {
    const sock = bakeEyeSocketShading(imgs.head_base, imgs.eye_white);
    if (!sock.skipped && sock.paintedPx > 0) {
      modified.add('head_base');
      console.log(`  [repair:eye_socket] baked soft lid wash onto head_base (${sock.paintedPx}px, shadow rgb=${sock.shadowRgb.join(',')}, margin=${sock.margin})`);
    } else {
      console.log(`  [repair:eye_socket] ok (${sock.skipped ? sock.reason : 'no pale socket pixels'})`);
    }
  }

  if (modified.size === 0) {
    console.log(`repair: ${dir} already clean (no parts modified)`);
    return;
  }

  for (const p of model.parts || []) {
    if (!modified.has(p.id)) continue;
    const img = imgs[p.id];
    const bb = alphaBBox(img, 2);
    if (!bb) continue;
    const x = Math.max(0, bb.x - pad), y = Math.max(0, bb.y - pad);
    const w = Math.min(W - x, bb.w + pad * 2), h = Math.min(H - y, bb.h + pad * 2);
    const webp = await sharp(img.data, { raw: { width: W, height: H, channels: 4 } })
      .extract({ left: x, top: y, width: w, height: h })
      .webp({ quality, alphaQuality: 100, effort: 5 })
      .toBuffer();
    await fsp.writeFile(path.join(dir, p.src), webp);
    p.crop = { x, y, w, h };
  }

  writeYAML(modelPath, model);
  if (rig) {
    rig.landmarks = model.landmarks;
    writeYAML(rigPath, rig);
  }
  console.log(`repair: updated ${[...modified].join(', ')} in ${dir}`);
}

// ---------------------------------------------------------------------------
// cost
// ---------------------------------------------------------------------------
function cmdCost(v) {
  let files = v.ledger ? v.ledger.split(',').filter(Boolean) : [];
  if (!files.length) {
    const base = path.resolve(v.dir || '.');
    files = ['generation-tasks.jsonl', 'evolink-tasks.jsonl'].map((f) => path.join(base, f)).filter((p) => fs.existsSync(p));
  }
  const rows = [];
  for (const f of files) {
    if (!fs.existsSync(f)) continue;
    for (const line of fs.readFileSync(f, 'utf8').split('\n')) {
      if (!line.trim()) continue;
      const d = JSON.parse(line);
      const rawUsd = d.usd ?? d.usage?.cost?.usd ?? null;
      rows.push({
        file: f,
        provider: d.provider || 'evolink',
        out: d.out || '?',
        seconds: Number(d.seconds || 0),
        usd: rawUsd != null ? Number(rawUsd) : null,
        bg: d.background || '?',
      });
    }
  }
  const knownUsd = rows.reduce((s, r) => s + (r.usd ?? 0), 0);
  const unbilled = rows.filter((r) => r.usd == null).length;
  for (const r of rows) {
    const costStr = r.usd != null ? `$${r.usd.toFixed(3)}` : `~$${ESTIMATED_USD_PER_CALL.toFixed(2)} est`;
    console.log(`  ${r.provider.padEnd(8)} ${r.out.padEnd(32)} ${String(r.seconds).padStart(4)}s  ${costStr.padStart(10)}  ${r.bg}`);
  }
  const meanSec = rows.length ? Math.round(rows.reduce((s, r) => s + r.seconds, 0) / rows.length) : 0;
  const estTotal = knownUsd + unbilled * ESTIMATED_USD_PER_CALL;
  console.log(`total: ${rows.length} calls, $${knownUsd.toFixed(3)} billed` +
    (unbilled ? ` + ${unbilled} unbilled (~$${estTotal.toFixed(3)} est)` : '') +
    `, mean ${meanSec}s`);
}

// ---------------------------------------------------------------------------
// CLI
// ---------------------------------------------------------------------------
const HELP = `ravatar_pipeline.mjs <command> [flags]

  generate  --prompt <text> --out <png> [--ref <img>]...
            [--model <id>] [--background opaque|transparent|auto] [--ratio 3:4]
            [--size 2K] [--ledger <jsonl>]
  prepare   --input <img> --out <master.png>
  plan      --out <plan.json> [--profile profile.json] [--tier standard|lite] [--master master.png]
  layers    --plan <plan.json> [--model <id>]
            [--concurrency 4] [--budget 1.5] [--only id,id] [--force]
  clean     --plan <plan.json> [--no-neck-repair] [--no-mouth-repair] [--no-eye-repair]
  lock      --plan <plan.json> [--color-lock] [--tolerance 48] [--no-clip] [--clip-radius 2]
  calibrate --plan <plan.json> [--profile profile.json]
  audit     --dir <work dir>
  sheet     --plan <plan.json>
  build     --dir <work dir> [--out <char dir>] [--slug <name>] [--height 2336] [--quality 90]
  validate  --dir <character dir>
  repair    --dir <character dir> [--only mouth_open,body,eye_white,eye_socket] [--no-neck-repair] [--no-mouth-repair] [--no-eye-repair] [--no-socket-repair] [--quality 90]
  cost      --ledger a.jsonl,b.jsonl  (or --dir <work dir>)

API key: GEMINI_API_KEY (or GOOGLE_API_KEY), via env or --env-file=.env.`;

async function main() {
  const [cmd, ...rest] = process.argv.slice(2);
  if (!cmd || cmd === '--help' || cmd === 'help') { console.log(HELP); return; }
  const { values: v } = parseArgs({
    args: rest, allowPositionals: false, strict: true,
    options: {
      prompt: { type: 'string' }, out: { type: 'string' }, ref: { type: 'string', multiple: true },
      provider: { type: 'string' }, model: { type: 'string' },
      background: { type: 'string' }, ratio: { type: 'string' }, size: { type: 'string' }, thinking: { type: 'string' },
      ledger: { type: 'string' }, input: { type: 'string' }, profile: { type: 'string' }, tier: { type: 'string' },
      master: { type: 'string' }, plan: { type: 'string' }, concurrency: { type: 'string' }, budget: { type: 'string' },
      only: { type: 'string' }, force: { type: 'boolean' }, in: { type: 'string' }, tolerance: { type: 'string' },
      'no-neck-repair': { type: 'boolean' }, 'no-mouth-repair': { type: 'boolean' }, 'no-eye-repair': { type: 'boolean' },
      'no-socket-repair': { type: 'boolean' },
      'no-lock': { type: 'boolean' }, 'color-lock': { type: 'boolean' }, 'no-clip': { type: 'boolean' }, 'clip-radius': { type: 'string' },
      dir: { type: 'string' }, height: { type: 'string' }, quality: { type: 'string' }, slug: { type: 'string' },
      help: { type: 'boolean' },
    },
  });
  if (v.help) { console.log(HELP); return; }
  const need = (...k) => { for (const x of k) if (!v[x]) throw new Error(`${cmd}: --${x} is required`); };
  switch (cmd) {
    case 'generate':
      need('prompt', 'out');
      await generateImage(v.prompt, v.out, v.ref || [], {
        provider: v.provider, model: v.model,
        background: v.background || 'opaque', ratio: v.ratio || MASTER_RATIO, quality: v.size || MASTER_QUALITY,
        ...(v.ledger ? { ledger: v.ledger } : {}),
      });
      break;
    case 'prepare': need('input', 'out'); await cmdPrepare(v); break;
    case 'plan': need('out'); await cmdPlan(v); break;
    case 'layers': need('plan'); await cmdLayers(v); break;
    case 'clean': need('plan'); await cmdClean(v); break;
    case 'lock': need('plan'); await cmdLock(v); break;
    case 'calibrate': need('plan'); await cmdCalibrate(v); break;
    case 'audit': await cmdAudit(v); break;
    case 'sheet': need('plan'); await cmdSheet(v); break;
    case 'build': await cmdBuild(v); break;
    case 'validate': await cmdValidate(v); break;
    case 'repair': await cmdRepair(v); break;
    case 'cost': cmdCost(v); break;
    default: throw new Error(`Unknown command ${cmd}\n\n${HELP}`);
  }
}

main().catch((e) => { console.error(`ERROR: ${e.message}`); process.exit(1); });
