#!/usr/bin/env node
/**
 * Native WebGPU + headless REST API QA for a Ravatar character package.
 *
 * Usage:
 *   node qa_ravatar.mjs --character <dir> --out <dir> [--ravatar <bin>] [--skip-headless] [--concurrency 4]
 *
 * Uses `ravatar --render-snapshot` (with --snapshot-params) and `sharp` to
 * generate R1-R5 contact sheets and check transparent silhouette bounds, plus
 * `ravatar --headless` to verify the local REST API contract.
 */

import fs from 'node:fs';
import fsp from 'node:fs/promises';
import net from 'node:net';
import path from 'node:path';
import process from 'node:process';
import { fileURLToPath } from 'node:url';
import { parseArgs, promisify } from 'node:util';
import { execFile, execFileSync, spawn } from 'node:child_process';
import sharp from 'sharp';
import YAML from 'yaml';

const HERE = path.dirname(fileURLToPath(import.meta.url));
const SKILL_ROOT = path.resolve(HERE, '..');
const execFileAsync = promisify(execFile);
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const clamp = (v, a, b) => (v < a ? a : v > b ? b : v);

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
    const resolved = execFileSync(cmd, [exeName], { encoding: 'utf8' }).trim().split(/\r?\n/)[0];
    if (resolved) return resolved;
  } catch { /* not in PATH */ }

  if (process.platform === 'darwin') {
    const macApps = [
      '/Applications/Ravatar.app/Contents/MacOS/ravatar',
      path.join(process.env.HOME || '', 'Applications/Ravatar.app/Contents/MacOS/ravatar'),
    ];
    for (const c of macApps) {
      if (c && fs.existsSync(c)) return c;
    }
  }

  throw new Error(
    'Could not locate the `ravatar` binary. Install it via `brew install --cask suapapa/tools/ravatar`, pass --ravatar <path> (or RAVATAR_BIN), or build from source with `cargo build --release -p ravatar-app`.'
  );
}

function computeView(vw, vh, model) {
  const W = model.width;
  const H = model.height;
  const hc = model.landmarks.headCenter;
  if (vw / Math.max(1, vh) < 0.8) {
    const base = (vw / W) * 1.7;
    const ox = vw * 0.5 - hc.x * base;
    const oy = vh * 0.36 - hc.y * base;
    return { base, ox, oy };
  }
  const aw = Math.max(200, vw);
  const ah = vh;
  const fit = Math.min(aw / W, ah / H);
  const base = fit;
  const ox = aw * 0.5 - (W * 0.5) * base;
  const oy = vh - H * base;
  return { base, ox, oy };
}

function headCropRect(model, vw = 520, vh = 680) {
  const L = model.landmarks;
  const view = computeView(vw, vh, model);
  const toScreen = (x, y) => [view.ox + x * view.base, view.oy + y * view.base];
  const top = Math.min(L.hairTop ?? L.head.y, L.head.y);
  const x0 = L.head.x - L.head.w * 0.35;
  const x1 = L.head.x + L.head.w * 1.35;
  const bottom = L.head.y + L.head.h * 1.25;
  const [sx, sy] = toScreen(x0, top - L.head.h * 0.08);
  const [ex, ey] = toScreen(x1, bottom);
  const left = clamp(Math.floor(sx), 0, vw - 2);
  const topPx = clamp(Math.floor(sy), 0, vh - 2);
  const width = clamp(Math.ceil(ex) - left, 1, vw - left);
  const height = clamp(Math.ceil(ey) - topPx, 1, vh - topPx);
  return { left, top: topPx, width, height };
}

async function renderSnapshot(bin, characterDir, job) {
  const args = [
    '--character', characterDir,
    '--render-snapshot', job.outPath,
    '--snapshot-expr', job.expr || 'normal',
    '--snapshot-bg', job.bg || 'studio',
    '--snapshot-width', String(job.width || 520),
    '--snapshot-height', String(job.height || 680),
  ];
  if (job.params != null) {
    args.push('--snapshot-params', typeof job.params === 'string' ? job.params : JSON.stringify(job.params));
  }
  if (job.wire) args.push('--snapshot-wire');
  if (job.layers) args.push('--snapshot-layers');
  await execFileAsync(bin, args, { maxBuffer: 8 * 1024 * 1024 });
}

async function runPool(items, concurrency, fn) {
  const queue = [...items];
  const workers = Array.from({ length: Math.max(1, concurrency) }, async () => {
    while (queue.length) {
      const item = queue.shift();
      await fn(item);
    }
  });
  await Promise.all(workers);
}

async function grid(files, labels, cols, outFile, cellW = 300) {
  const metas = await Promise.all(files.map((f) => sharp(f).metadata()));
  const cellH = Math.round(cellW * (metas[0].height / metas[0].width));
  const lh = 30;
  const rows = Math.ceil(files.length / cols);
  const comps = [];
  for (let i = 0; i < files.length; i++) {
    const x = (i % cols) * cellW;
    const y = Math.floor(i / cols) * (cellH + lh);
    comps.push({
      input: await sharp(files[i]).resize(cellW, cellH, { fit: 'contain', background: '#e9ecf6' }).png().toBuffer(),
      left: x,
      top: y,
    });
    const esc = String(labels[i]).replace(/&/g, '&amp;').replace(/</g, '&lt;');
    comps.push({
      input: Buffer.from(
        `<svg xmlns="http://www.w3.org/2000/svg" width="${cellW}" height="${lh}">` +
        `<rect width="100%" height="100%" fill="#111318"/>` +
        `<text x="${cellW / 2}" y="20" font-family="Helvetica, Arial, sans-serif" font-size="14" fill="#e8e8ee" text-anchor="middle">${esc}</text>` +
        `</svg>`
      ),
      left: x,
      top: y + cellH,
    });
  }
  await sharp({
    create: { width: cols * cellW, height: rows * (cellH + lh), channels: 4, background: '#111318' },
  }).composite(comps).jpeg({ quality: 90 }).toFile(outFile);
  return outFile;
}

async function getFreePort() {
  return new Promise((resolve, reject) => {
    const srv = net.createServer();
    srv.unref();
    srv.on('error', reject);
    srv.listen(0, '127.0.0.1', () => {
      const addr = srv.address();
      srv.close((err) => (err ? reject(err) : resolve(addr.port)));
    });
  });
}

async function testHeadlessApi(bin, characterDir, expectedPartsCount) {
  const port = await getFreePort();
  const baseUrl = `http://127.0.0.1:${port}`;
  const token = 'ravatar-qa-ephemeral';
  const child = spawn(bin, [
    '--character', characterDir,
    '--headless',
    '--api-bind', `127.0.0.1:${port}`,
    '--no-grpc',
  ], {
    env: { ...process.env, RAVATAR_API_TOKEN: token },
    stdio: ['ignore', 'pipe', 'pipe'],
  });

  let stderr = '';
  child.stderr.on('data', (chunk) => { stderr += chunk.toString(); });

  const authHeaders = {
    Authorization: `Bearer ${token}`,
    'Content-Type': 'application/json',
  };

  try {
    let health = null;
    const deadline = Date.now() + 5000;
    while (Date.now() < deadline) {
      if (child.exitCode != null) {
        throw new Error(`headless process exited prematurely (${child.exitCode}): ${stderr.slice(0, 300)}`);
      }
      try {
        const res = await fetch(`${baseUrl}/api/v1/health`, { signal: AbortSignal.timeout(500) });
        if (res.ok) {
          health = await res.json();
          break;
        }
      } catch { /* retry until ready */ }
      await sleep(100);
    }
    if (!health) {
      throw new Error(`headless API did not become healthy within 5s: ${stderr.slice(0, 300)}`);
    }
    if (health.status !== 'ok') {
      throw new Error(`unexpected health status: ${JSON.stringify(health)}`);
    }

    const modelRes = await fetch(`${baseUrl}/api/v1/model`, { headers: authHeaders });
    if (!modelRes.ok) throw new Error(`GET /api/v1/model failed: HTTP ${modelRes.status}`);
    const modelJson = await modelRes.json();
    if (!Array.isArray(modelJson.parts) || modelJson.parts.length !== expectedPartsCount) {
      throw new Error(`GET /api/v1/model parts=${modelJson.parts?.length} != expected ${expectedPartsCount}`);
    }

    const stateRes = await fetch(`${baseUrl}/api/v1/state`, { headers: authHeaders });
    if (!stateRes.ok) throw new Error(`GET /api/v1/state failed: HTTP ${stateRes.status}`);
    const stateJson = await stateRes.json();

    const exprRes = await fetch(`${baseUrl}/api/v1/expression`, {
      method: 'POST',
      headers: authHeaders,
      body: JSON.stringify({ name: 'smile' }),
    });
    if (!exprRes.ok) throw new Error(`POST /api/v1/expression failed: HTTP ${exprRes.status}`);
    const exprJson = await exprRes.json();
    if (exprJson.expr !== 'smile') {
      throw new Error(`POST /api/v1/expression returned expr=${exprJson.expr}, expected smile`);
    }

    return {
      ok: true,
      bindAddr: `127.0.0.1:${port}`,
      character: health.character,
      version: health.version,
      modelParts: modelJson.parts.length,
      initialExpr: stateJson.expr,
      setExpr: exprJson.expr,
    };
  } finally {
    if (child.exitCode == null) {
      child.kill('SIGTERM');
      await Promise.race([
        new Promise((resolve) => child.once('exit', resolve)),
        sleep(2000).then(() => { if (child.exitCode == null) child.kill('SIGKILL'); }),
      ]);
    }
  }
}

async function main() {
  const HELP = `qa_ravatar.mjs --character <dir> --out <dir> [--ravatar <bin>] [--skip-headless] [--concurrency 4]`;
  const { values: v } = parseArgs({
    args: process.argv.slice(2),
    allowPositionals: false,
    strict: true,
    options: {
      character: { type: 'string' },
      out: { type: 'string' },
      ravatar: { type: 'string' },
      'skip-headless': { type: 'boolean' },
      concurrency: { type: 'string' },
      help: { type: 'boolean' },
    },
  });
  if (v.help || !v.character || !v.out) {
    console.log(HELP);
    process.exit(v.help ? 0 : 1);
  }

  const charDir = path.resolve(v.character);
  const outDir = path.resolve(v.out);
  const shotsDir = path.join(outDir, 'shots');
  await fsp.mkdir(shotsDir, { recursive: true });

  const modelPath = path.join(charDir, 'model.yaml');
  if (!fs.existsSync(modelPath)) throw new Error(`Missing model.yaml at ${modelPath}`);
  const model = YAML.parse(fs.readFileSync(modelPath, 'utf8'));
  const bin = findRavatarBin(v.ravatar);
  const concurrency = Math.max(1, Number(v.concurrency || 4));
  const headCrop = headCropRect(model, 520, 680);

  const report = {
    character: charDir,
    ravatarBin: bin,
    at: new Date().toISOString(),
    headCrop,
    transparentOverlay: null,
    snapshots: {},
    headlessApi: null,
    errors: [],
    verdict: 'FAIL',
  };

  // Build snapshot job list
  const jobs = [];
  const r1TransPath = path.join(outDir, 'R1-neutral-transparent.png');
  const r1DarkPath = path.join(outDir, 'R1-neutral-dark.png');
  const r5ExplodedPath = path.join(outDir, 'R5-layers-exploded.png');
  const r5ExplodedWirePath = path.join(outDir, 'R5-layers-exploded-wire.png');
  const r5WirePath = path.join(outDir, 'R5-wireframe.png');

  jobs.push({ outPath: r1TransPath, expr: 'normal', params: {}, bg: 'transparent' });
  jobs.push({ outPath: r1DarkPath, expr: 'normal', params: {}, bg: 'dark' });
  jobs.push({ outPath: r5ExplodedPath, expr: 'normal', params: {}, bg: 'dark', layers: true, width: 1000, height: 750 });
  jobs.push({ outPath: r5ExplodedWirePath, expr: 'normal', params: {}, bg: 'dark', layers: true, wire: true, width: 1000, height: 750 });
  jobs.push({ outPath: r5WirePath, expr: 'normal', params: {}, bg: 'dark', wire: true });

  const turnItems = [];
  for (const ay of [1, 0, -1]) {
    for (const ax of [-1, 0, 1]) {
      const fullPath = path.join(shotsDir, `turn_${ax}_${ay}_full.png`);
      const cropPath = path.join(shotsDir, `turn_${ax}_${ay}.png`);
      jobs.push({ outPath: fullPath, bg: 'studio', params: { ax, ay, ebx: ax * 0.8, eby: ay * 0.8, bx: ax * 0.4 } });
      turnItems.push({ fullPath, cropPath, label: `ax ${ax} / ay ${ay}` });
    }
  }

  const tiltItems = [];
  for (const az of [-12, 0, 12]) {
    const fullPath = path.join(shotsDir, `tilt_${az}_full.png`);
    const cropPath = path.join(shotsDir, `tilt_${az}.png`);
    jobs.push({ outPath: fullPath, bg: 'studio', params: { az } });
    tiltItems.push({ fullPath, cropPath, label: `az ${az}°` });
  }
  for (const az of [-15, 0, 15]) {
    const fullPath = path.join(shotsDir, `tilt_${az}_up_full.png`);
    const cropPath = path.join(shotsDir, `tilt_${az}_up.png`);
    jobs.push({ outPath: fullPath, bg: 'studio', params: { az, ay: 1 } });
    tiltItems.push({ fullPath, cropPath, label: `az ${az}° / ay 1` });
  }

  const gazeItems = [];
  for (const [x, y] of [[-1, 1], [0, 1], [1, 1], [-1, 0], [0, 0], [1, 0], [-1, -1], [0, -1], [1, -1]]) {
    const fullPath = path.join(shotsDir, `gaze_${x}_${y}_full.png`);
    const cropPath = path.join(shotsDir, `gaze_${x}_${y}.png`);
    jobs.push({ outPath: fullPath, bg: 'studio', params: { ebx: x, eby: y } });
    gazeItems.push({ fullPath, cropPath, label: `gaze ${x},${y}` });
  }

  const speechItems = [];
  if (model.parts.some((part) => part.role === 'mouth_open')) {
    // Sample both the exclusive switch above 0.01 and the normal crossfade.
    for (const mOpen of [0, 0.02, 0.12, 0.25, 0.5, 1]) {
      const fullPath = path.join(shotsDir, `speech_${mOpen}_full.png`);
      const cropPath = path.join(shotsDir, `speech_${mOpen}.png`);
      jobs.push({ outPath: fullPath, bg: 'studio', params: { mOpen, mForm: 0.15 } });
      speechItems.push({ fullPath, cropPath, label: `mOpen ${mOpen}` });
    }
  }

  const stateItems = [];
  for (const [label, params] of [
    ['eyes 1.0', {}],
    ['eyes 0.5', { eyeL: 0.5, eyeR: 0.5 }],
    ['eyes 0', { eyeL: 0, eyeR: 0 }],
    ['mouth 0.5', { mOpen: 0.5 }],
    ['mouth 1.0', { mOpen: 1 }],
    ['blush', { cheek: 1 }],
  ]) {
    const slug = label.replace(/\W+/g, '_');
    const fullPath = path.join(shotsDir, `state_${slug}_full.png`);
    const cropPath = path.join(shotsDir, `state_${slug}.png`);
    jobs.push({ outPath: fullPath, bg: 'studio', params });
    stateItems.push({ fullPath, cropPath, label });
  }

  const exprItems = [];
  for (const expr of ['normal', 'smile', 'tsun', 'shy', 'wink', 'surprised', 'sleepy', 'angry']) {
    const fullPath = path.join(shotsDir, `expr_${expr}_full.png`);
    const cropPath = path.join(shotsDir, `expr_${expr}.png`);
    jobs.push({ outPath: fullPath, expr, bg: 'dark', params: {} });
    exprItems.push({ fullPath, cropPath, label: expr });
  }

  console.log(`Rendering ${jobs.length} native WebGPU snapshots with ${bin} (concurrency=${concurrency})...`);
  await runPool(jobs, concurrency, async (job) => {
    try {
      await renderSnapshot(bin, charDir, job);
    } catch (e) {
      report.errors.push(`render ${path.basename(job.outPath)}: ${e.message}`);
    }
  });

  // Verify transparent overlay silhouette on R1-neutral-transparent.png
  if (fs.existsSync(r1TransPath)) {
    const { data, info } = await sharp(r1TransPath).ensureAlpha().raw().toBuffer({ resolveWithObject: true });
    const topLeftAlpha = data[3];
    const topRightAlpha = data[(info.width - 1) * 4 + 3];
    let opaquePixels = 0;
    const totalPixels = info.width * info.height;
    for (let i = 3; i < data.length; i += 4) {
      if (data[i] > 200) opaquePixels++;
    }
    const opaqueFraction = Number((opaquePixels / totalPixels).toFixed(4));
    const pass = topLeftAlpha === 0 && topRightAlpha === 0 && opaqueFraction > 0.05;
    report.transparentOverlay = { pass, width: info.width, height: info.height, topLeftAlpha, topRightAlpha, opaquePixels, opaqueFraction };
    if (!pass) {
      report.errors.push(`transparent overlay check failed: ${JSON.stringify(report.transparentOverlay)}`);
    }
  } else {
    report.errors.push('missing R1-neutral-transparent.png');
  }

  // Crop head close-ups and assemble contact sheets
  const allCropItems = [...turnItems, ...tiltItems, ...gazeItems, ...stateItems, ...speechItems, ...exprItems];
  await runPool(allCropItems, concurrency, async (item) => {
    if (!fs.existsSync(item.fullPath)) return;
    await sharp(item.fullPath).extract(headCrop).png().toFile(item.cropPath);
  });

  const makeGrid = async (items, cols, outName, cellW = 300) => {
    const existing = items.filter((it) => fs.existsSync(it.cropPath));
    if (existing.length !== items.length) {
      report.errors.push(`${outName}: missing ${items.length - existing.length} tiles`);
      return null;
    }
    const outPath = path.join(outDir, outName);
    await grid(existing.map((x) => x.cropPath), existing.map((x) => x.label), cols, outPath, cellW);
    return outPath;
  };

  report.snapshots = {
    R1_transparent: r1TransPath,
    R1_dark: r1DarkPath,
    R2_turnMatrix: await makeGrid(turnItems, 3, 'R2-turn-matrix.jpg'),
    R2b_tilt: await makeGrid(tiltItems, 3, 'R2b-tilt.jpg'),
    R3_gaze: await makeGrid(gazeItems, 3, 'R3-gaze.jpg'),
    R4_eyesMouth: await makeGrid(stateItems, 3, 'R4-eyes-mouth.jpg'),
    R4b_expressions: await makeGrid(exprItems, 4, 'R4b-expressions.jpg'),
    R4c_speech: speechItems.length ? await makeGrid(speechItems, 3, 'R4c-speech.jpg', 420) : null,
    R5_layersExploded: fs.existsSync(r5ExplodedPath) ? r5ExplodedPath : null,
    R5_layersExplodedWire: fs.existsSync(r5ExplodedWirePath) ? r5ExplodedWirePath : null,
    R5_wireframe: fs.existsSync(r5WirePath) ? r5WirePath : null,
  };

  // Headless REST API check
  if (!v['skip-headless']) {
    try {
      report.headlessApi = await testHeadlessApi(bin, charDir, model.parts.length);
    } catch (e) {
      report.headlessApi = { ok: false, error: e.message };
      report.errors.push(`headless API check failed: ${e.message}`);
    }
  } else {
    report.headlessApi = { skipped: true };
  }

  report.verdict = report.errors.length === 0 ? 'PASS' : 'FAIL';
  await fsp.writeFile(path.join(outDir, 'qa.json'), JSON.stringify(report, null, 2) + '\n');
  console.log(
    `QA ${report.verdict}: errors=${report.errors.length}` +
    ` transparent=${report.transparentOverlay?.pass ? 'ok' : 'fail'}` +
    ` (opaque=${((report.transparentOverlay?.opaqueFraction ?? 0) * 100).toFixed(1)}%)` +
    ` headless=${report.headlessApi?.skipped ? 'skipped' : (report.headlessApi?.ok ? 'ok' : 'fail')}`
  );
  if (report.errors.length) {
    for (const err of report.errors) console.error(`  FAIL: ${err}`);
    process.exitCode = 1;
  }
}

main().catch((e) => {
  console.error(`ERROR: ${e.message}`);
  process.exit(1);
});
