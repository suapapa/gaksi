#!/usr/bin/env node
/**
 * Native WebGPU Multi-Angle / Expression / Viseme / Gaze / Parts QA for Ravatar 3D VRM packages.
 *
 * Usage:
 *   node qa_vrm.mjs --character <dir> --out <qaDir> [--thumbnail <dir/thumbnail.png>] [--ravatar <bin>] [--concurrency 4]
 *
 * Produces:
 *   - V1-turnaround.jpg           (Front Bust 0°, 3/4 +32°, Profile +75°, Back 180°, Full Body +14°)
 *   - V1-neutral-transparent.png  (Front Bust transparent-alpha check)
 *   - V2-expressions.jpg          (All 8 expressions: normal..sleepy)
 *   - V3-visemes.jpg              (5 mouth visemes: aa, ih, ou, ee, oh)
 *   - V4-gaze-lookat.jpg          (5 gaze directions: center, left, right, up, down)
 *   - V5-parts-wire.jpg           (Optional parts toggled ON + wireframe topology view)
 *   - qa.json                     (Static VRM audit + WebGPU alpha/silhouette assertions + verdict)
 */

import fs from 'node:fs';
import fsp from 'node:fs/promises';
import path from 'node:path';
import process from 'node:process';
import { fileURLToPath } from 'node:url';
import { parseArgs, promisify } from 'node:util';
import { execFile, execFileSync } from 'node:child_process';
import sharp from 'sharp';
import YAML from 'yaml';
import { validateVrmPackage } from './vrm_pipeline.mjs';

const HERE = path.dirname(fileURLToPath(import.meta.url));
const SKILL_ROOT = path.resolve(HERE, '..');
const execFileAsync = promisify(execFile);

function findRavatarBin(explicit) {
  const candidates = [];
  if (explicit) candidates.push(explicit);
  if (process.env.RAVATAR_BIN) candidates.push(process.env.RAVATAR_BIN);

  const exeName = process.platform === 'win32' ? 'ravatar.exe' : 'ravatar';
  for (const startDir of [process.cwd(), SKILL_ROOT]) {
    let cur = path.resolve(startDir);
    for (let depth = 0; depth < 8; depth++) {
      candidates.push(path.join(cur, 'target', 'release', exeName));
      candidates.push(path.join(cur, 'target', 'debug', exeName));
      const parent = path.dirname(cur);
      if (parent === cur) break;
      cur = parent;
    }
  }
  for (const c of candidates) {
    if (c && fs.existsSync(c)) return path.resolve(c);
  }
  try {
    const cmd = process.platform === 'win32' ? 'where' : 'which';
    const found = execFileSync(cmd, [exeName], { encoding: 'utf8' }).trim().split(/\r?\n/)[0];
    if (found) return found;
  } catch { /* not in PATH */ }

  if (process.platform === 'darwin') {
    for (const c of [
      '/Applications/Ravatar.app/Contents/MacOS/ravatar',
      path.join(process.env.HOME || '', 'Applications/Ravatar.app/Contents/MacOS/ravatar'),
    ]) {
      if (c && fs.existsSync(c)) return c;
    }
  }
  throw new Error(
    'Could not locate `ravatar` binary. Build with `cargo build --release -p ravatar-app` or pass --ravatar <bin>.'
  );
}

async function runSnapshot(bin, charDir, job) {
  const args = [
    '--character', charDir,
    '--render-snapshot', job.outPath,
    '--snapshot-expr', job.expr || 'normal',
    '--snapshot-bg', job.bg || 'studio',
    '--snapshot-width', String(job.width || 480),
    '--snapshot-height', String(job.height || 620),
  ];
  if (job.framing) args.push('--snapshot-framing', job.framing);
  if (job.yaw != null) args.push('--snapshot-yaw', String(job.yaw));
  if (job.pitch != null) args.push('--snapshot-pitch', String(job.pitch));
  if (job.dolly != null) args.push('--snapshot-dolly', String(job.dolly));
  if (job.viseme) args.push('--snapshot-viseme', job.viseme);
  if (job.parts) args.push('--snapshot-parts', JSON.stringify(job.parts));
  if (job.params) args.push('--snapshot-params', JSON.stringify(job.params));
  if (job.wire) args.push('--snapshot-wire');

  await execFileAsync(bin, args, { maxBuffer: 20 * 1024 * 1024, timeout: 120_000 });
}

async function runPool(items, concurrency, worker) {
  const results = new Array(items.length);
  let next = 0;
  const runners = Array.from({ length: Math.max(1, Math.min(concurrency, items.length)) }, async () => {
    while (next < items.length) {
      const idx = next++;
      results[idx] = await worker(items[idx], idx);
    }
  });
  await Promise.all(runners);
  return results;
}

function escapeXml(s) {
  return String(s).replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;');
}

function labelSvg(width, label) {
  return Buffer.from(
    `<svg width="${width}" height="34" xmlns="http://www.w3.org/2000/svg">` +
      `<rect x="0" y="0" width="${width}" height="34" fill="#181b22"/>` +
      `<text x="12" y="23" font-family="Helvetica,Arial,sans-serif" font-size="16" font-weight="600" fill="#eef1f7">${escapeXml(label)}</text>` +
    `</svg>`
  );
}

async function buildContactSheet(tiles, cols, tileW, tileH, outPath) {
  const pad = 10;
  const labelH = 34;
  const rows = Math.ceil(tiles.length / cols);
  const cellW = tileW;
  const cellH = tileH + labelH;
  const sheetW = cols * cellW + (cols + 1) * pad;
  const sheetH = rows * cellH + (rows + 1) * pad;

  const composites = [];
  for (let i = 0; i < tiles.length; i++) {
    const col = i % cols;
    const row = Math.floor(i / cols);
    const left = pad + col * (cellW + pad);
    const top = pad + row * (cellH + pad);
    const resized = await sharp(tiles[i].path).resize(tileW, tileH, { fit: 'cover' }).png().toBuffer();
    composites.push({ input: labelSvg(tileW, tiles[i].label), left, top });
    composites.push({ input: resized, left, top: top + labelH });
  }

  await sharp({
    create: { width: sheetW, height: sheetH, channels: 4, background: { r: 22, g: 25, b: 32, alpha: 1 } },
  })
    .composite(composites)
    .jpeg({ quality: 92 })
    .toFile(outPath);
}

async function inspectTransparentAlpha(pngPath) {
  const { data, info } = await sharp(pngPath).ensureAlpha().raw().toBuffer({ resolveWithObject: true });
  const { width, height } = info;
  const cornerCoords = [
    [0, 0], [width - 1, 0], [0, height - 1], [width - 1, height - 1],
    [8, 8], [width - 9, 8], [8, height - 9], [width - 9, height - 9],
  ];
  let maxCornerAlpha = 0;
  for (const [x, y] of cornerCoords) {
    const a = data[(y * width + x) * 4 + 3];
    if (a > maxCornerAlpha) maxCornerAlpha = a;
  }
  let opaquePixels = 0;
  let minX = width, minY = height, maxX = -1, maxY = -1;
  for (let y = 0; y < height; y++) {
    for (let x = 0; x < width; x++) {
      if (data[(y * width + x) * 4 + 3] > 180) {
        opaquePixels++;
        if (x < minX) minX = x;
        if (x > maxX) maxX = x;
        if (y < minY) minY = y;
        if (y > maxY) maxY = y;
      }
    }
  }
  return {
    width,
    height,
    maxCornerAlpha,
    opaquePixels,
    bbox: maxX >= minX ? { x: minX, y: minY, w: maxX - minX + 1, h: maxY - minY + 1 } : null,
  };
}

async function main() {
  const { values } = parseArgs({
    args: process.argv.slice(2),
    options: {
      character: { type: 'string' },
      out: { type: 'string' },
      thumbnail: { type: 'string' },
      ravatar: { type: 'string' },
      concurrency: { type: 'string', default: '4' },
    },
  });
  if (!values.character || !values.out) {
    console.error('Usage: node qa_vrm.mjs --character <dir> --out <qaDir> [--thumbnail <thumb.png>] [--ravatar <bin>]');
    process.exit(2);
  }

  const charDir = path.resolve(values.character);
  const outDir = path.resolve(values.out);
  const rawDir = path.join(outDir, 'raw');
  const concurrency = Math.max(1, parseInt(values.concurrency, 10) || 4);
  await fsp.mkdir(rawDir, { recursive: true });

  const bin = findRavatarBin(values.ravatar);
  console.log(`Using ravatar binary: ${bin}`);

  // 1) Static contract validation
  const staticReport = await validateVrmPackage(charDir);
  const errors = [...staticReport.errors];
  const warnings = [...staticReport.warnings];

  const specYaml = YAML.parse(await fsp.readFile(path.join(charDir, 'model3d.yaml'), 'utf8'));
  const optionalPartsOn = {};
  for (const p of specYaml.parts || []) {
    if (p.optional) optionalPartsOn[p.id] = true;
  }

  // 2) Define snapshot jobs
  const jobs = [
    // V1: Turnaround + Neutral transparent + Hi-res front bust for thumbnail / likeness review
    { key: 'v1_front', label: 'Front Bust (0°)', outPath: path.join(rawDir, 'v1_front.png'), framing: 'bust', yaw: 0, pitch: 2, bg: 'studio', width: 560, height: 700 },
    { key: 'v1_34', label: '3/4 View (+32°)', outPath: path.join(rawDir, 'v1_34.png'), framing: 'bust', yaw: 32, pitch: 3, bg: 'studio', width: 560, height: 700 },
    { key: 'v1_side', label: 'Side Profile (+75°)', outPath: path.join(rawDir, 'v1_side.png'), framing: 'bust', yaw: 75, pitch: 2, bg: 'studio', width: 560, height: 700 },
    { key: 'v1_back', label: 'Back (180°)', outPath: path.join(rawDir, 'v1_back.png'), framing: 'bust', yaw: 180, pitch: 4, bg: 'studio', width: 560, height: 700 },
    { key: 'v1_full', label: 'Full Body (+14°)', outPath: path.join(rawDir, 'v1_full.png'), framing: 'full', yaw: 14, pitch: 3, bg: 'studio', width: 560, height: 700 },
    { key: 'v1_trans', label: 'Transparent Bust', outPath: path.join(outDir, 'V1-neutral-transparent.png'), framing: 'bust', yaw: 0, pitch: 2, bg: 'transparent', width: 640, height: 640 },

    // V2: All 8 Ravatar expressions (face close-up)
    ...['normal', 'smile', 'tsun', 'shy', 'wink', 'surprised', 'angry', 'sleepy'].map((e) => ({
      key: `v2_${e}`, label: e, outPath: path.join(rawDir, `v2_${e}.png`),
      framing: 'face', yaw: 0, pitch: 2, expr: e, bg: 'studio', width: 420, height: 460,
    })),

    // V3: 5 mouth visemes (face close-up)
    ...['aa', 'ih', 'ou', 'ee', 'oh'].map((v) => ({
      key: `v3_${v}`, label: `viseme: ${v}`, outPath: path.join(rawDir, `v3_${v}.png`),
      framing: 'face', yaw: 0, pitch: 2, expr: 'normal', viseme: v, bg: 'studio', width: 380, height: 420,
    })),

    // V4: 5 gaze directions
    { key: 'v4_center', label: 'Gaze Center', outPath: path.join(rawDir, 'v4_center.png'), framing: 'face', yaw: 0, pitch: 2, params: { ebx: 0, eby: 0 }, bg: 'studio', width: 380, height: 420 },
    { key: 'v4_left', label: 'Gaze Left', outPath: path.join(rawDir, 'v4_left.png'), framing: 'face', yaw: 0, pitch: 2, params: { ebx: -1, eby: 0 }, bg: 'studio', width: 380, height: 420 },
    { key: 'v4_right', label: 'Gaze Right', outPath: path.join(rawDir, 'v4_right.png'), framing: 'face', yaw: 0, pitch: 2, params: { ebx: 1, eby: 0 }, bg: 'studio', width: 380, height: 420 },
    { key: 'v4_up', label: 'Gaze Up', outPath: path.join(rawDir, 'v4_up.png'), framing: 'face', yaw: 0, pitch: 2, params: { ebx: 0, eby: 1 }, bg: 'studio', width: 380, height: 420 },
    { key: 'v4_down', label: 'Gaze Down', outPath: path.join(rawDir, 'v4_down.png'), framing: 'face', yaw: 0, pitch: 2, params: { ebx: 0, eby: -1 }, bg: 'studio', width: 380, height: 420 },

    // V5: Optional parts + Wireframe
    { key: 'v5_parts', label: 'Optional Parts ON', outPath: path.join(rawDir, 'v5_parts.png'), framing: 'bust', yaw: 14, pitch: 4, dolly: 1.12, parts: Object.keys(optionalPartsOn).length ? optionalPartsOn : undefined, bg: 'studio', width: 520, height: 640 },
    { key: 'v5_parts_back', label: 'Optional Parts 3/4', outPath: path.join(rawDir, 'v5_parts_34.png'), framing: 'bust', yaw: -32, pitch: 6, dolly: 1.12, parts: Object.keys(optionalPartsOn).length ? optionalPartsOn : undefined, bg: 'studio', width: 520, height: 640 },
    { key: 'v5_wire', label: 'Wireframe Bust', outPath: path.join(rawDir, 'v5_wire.png'), framing: 'bust', yaw: 18, pitch: 3, wire: true, bg: 'dark', width: 520, height: 640 },
  ];

  console.log(`Rendering ${jobs.length} native WebGPU VRM snapshots (concurrency=${concurrency}) ...`);
  await runPool(jobs, concurrency, async (job) => {
    await runSnapshot(bin, charDir, job);
  });

  // 3) Composite contact sheets
  const byKey = Object.fromEntries(jobs.map((j) => [j.key, j]));
  await buildContactSheet(
    ['v1_front', 'v1_34', 'v1_side', 'v1_back', 'v1_full'].map((k) => ({ path: byKey[k].outPath, label: byKey[k].label })),
    5, 420, 525, path.join(outDir, 'V1-turnaround.jpg')
  );
  await buildContactSheet(
    ['normal', 'smile', 'tsun', 'shy', 'wink', 'surprised', 'angry', 'sleepy'].map((e) => ({ path: byKey[`v2_${e}`].outPath, label: e })),
    4, 360, 395, path.join(outDir, 'V2-expressions.jpg')
  );
  await buildContactSheet(
    ['aa', 'ih', 'ou', 'ee', 'oh'].map((v) => ({ path: byKey[`v3_${v}`].outPath, label: `viseme: ${v}` })),
    5, 320, 355, path.join(outDir, 'V3-visemes.jpg')
  );
  await buildContactSheet(
    ['v4_center', 'v4_left', 'v4_right', 'v4_up', 'v4_down'].map((k) => ({ path: byKey[k].outPath, label: byKey[k].label })),
    5, 320, 355, path.join(outDir, 'V4-gaze-lookat.jpg')
  );
  await buildContactSheet(
    ['v5_parts', 'v5_parts_back', 'v5_wire'].map((k) => ({ path: byKey[k].outPath, label: byKey[k].label })),
    3, 440, 540, path.join(outDir, 'V5-parts-wire.jpg')
  );

  // 4) Inspect transparent silhouette
  const alphaStats = await inspectTransparentAlpha(path.join(outDir, 'V1-neutral-transparent.png'));
  if (alphaStats.maxCornerAlpha > 0) {
    errors.push(`Transparent snapshot corner alpha is ${alphaStats.maxCornerAlpha} (expected 0)`);
  }
  if (alphaStats.opaquePixels < 35_000) {
    errors.push(`Transparent snapshot silhouette too small (${alphaStats.opaquePixels} opaque pixels, expected >= 35,000)`);
  }

  // 5) Optional 512x512 thumbnail generation from transparent bust
  if (values.thumbnail) {
    const thumbPath = path.resolve(values.thumbnail);
    await fsp.mkdir(path.dirname(thumbPath), { recursive: true });
    await sharp(path.join(outDir, 'V1-neutral-transparent.png'))
      .resize(512, 512, { fit: 'contain', background: { r: 0, g: 0, b: 0, alpha: 0 } })
      .png({ compressionLevel: 9 })
      .toFile(thumbPath);
    console.log(`Wrote 512x512 thumbnail -> ${thumbPath}`);
  }

  const qa = {
    verdict: errors.length === 0 ? 'PASS' : 'FAIL',
    character: charDir,
    ravatarBin: bin,
    errors,
    warnings,
    static: staticReport.stats,
    transparentCheck: alphaStats,
    sheets: [
      'V1-turnaround.jpg',
      'V1-neutral-transparent.png',
      'V2-expressions.jpg',
      'V3-visemes.jpg',
      'V4-gaze-lookat.jpg',
      'V5-parts-wire.jpg',
    ],
  };

  await fsp.writeFile(path.join(outDir, 'qa.json'), JSON.stringify(qa, null, 2) + '\n', 'utf8');
  console.log(`QA verdict: ${qa.verdict} (errors=${errors.length}, warnings=${warnings.length})`);
  console.log(`  transparent: cornerAlpha=${alphaStats.maxCornerAlpha}, opaquePixels=${alphaStats.opaquePixels}`);
  console.log(`  sheets written to ${outDir}`);
  if (qa.verdict !== 'PASS') {
    for (const e of errors) console.error(`  [ERR] ${e}`);
    process.exit(1);
  }
}

main().catch((err) => {
  console.error('QA error:', err?.message || err);
  process.exit(1);
});
