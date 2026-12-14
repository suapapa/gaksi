import assert from 'node:assert/strict';
import fs from 'node:fs';
import { createRequire } from 'node:module';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import {
  blinkXform,
  bodyXform,
  clamp,
  computeIrisGaze,
  computeView,
  deformVertex,
  evalMotion,
  explodeOffset,
  eyeAlpha,
  getExpressionParams,
  getRoleDefaults,
  hairSwing,
  headXform,
  invBlinkXform,
  smoothstep,
  stepSpring,
  viewUniform,
} from './rig_core.mjs';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const require = createRequire(import.meta.url);
const YAML = require('../../skills/ravartar-character/scripts/node_modules/yaml');
const modelPath = path.resolve(__dirname, '../../assets/characters/go-gopher/model.yaml');
const model = YAML.parse(fs.readFileSync(modelPath, 'utf8'));

function approxEqual(a, b, eps = 1e-9, msg = '') {
  assert.ok(Math.abs(a - b) <= eps, `${msg}: ${a} !~= ${b} (eps=${eps})`);
}

// 1. Primitives
assert.equal(clamp(-5, 0, 10), 0);
assert.equal(clamp(5, 0, 10), 5);
assert.equal(clamp(15, 0, 10), 10);
assert.equal(smoothstep(0, 1, 0.5), 0.5);
assert.equal(smoothstep(0.06, 0.18, 0.06), 0);
assert.equal(smoothstep(0.06, 0.18, 0.18), 1);

const sp = stepSpring(0, 0, 42, 5.5, 1, 1 / 60, 0);
assert.ok(sp.x > 0 && sp.v > 0);

// 2. Role defaults (including custom nose depth 0.62 and iris depth 0.55)
const noseDefaults = getRoleDefaults('nose');
assert.equal(noseDefaults.depth, 0.62);
assert.deepEqual([noseDefaults.gridCols, noseDefaults.gridRows], [6, 6]);
assert.equal(noseDefaults.springK, null);

const irisDefaults = getRoleDefaults('iris');
assert.equal(irisDefaults.depth, 0.55);

const eyeWhiteDefaults = getRoleDefaults('eye_white');
assert.equal(eyeWhiteDefaults.depth, 0.55);

const frontHairDefaults = getRoleDefaults('front_hair');
assert.equal(frontHairDefaults.springK, 46);
assert.equal(frontHairDefaults.springC, 5.5);

const unknownDefaults = getRoleDefaults('custom_unknown');
assert.deepEqual([unknownDefaults.gridCols, unknownDefaults.gridRows], [12, 12]);
assert.equal(unknownDefaults.depth, 0);

// 3. Expressions and motions
for (const expr of ['normal', 'smile', 'tsun', 'wink', 'surprised', 'sleepy', 'angry', 'shy']) {
  const p = getExpressionParams(expr);
  assert.equal(typeof p, 'object');
}
const wink = getExpressionParams('wink');
assert.equal(wink.eyeL, 1);
assert.equal(wink.eyeR, 0);
assert.equal(Object.keys(getExpressionParams('normal')).length, 0);

const nod = evalMotion('nod', 0.125);
assert.ok(nod.dAy < 0);
const tilt = evalMotion('tilt', 0.5);
approxEqual(tilt.dAz, 13, 1e-12, 'tilt dAz at peak');
const breeze = evalMotion('breeze', 0.5);
approxEqual(breeze.gust, 1.25, 1e-12, 'breeze gust at peak');
const hop = evalMotion('hop', 0.5);
approxEqual(hop.dMForm, 0.8, 1e-12, 'hop dMForm at peak');
assert.equal(evalMotion('unknown', 0.5).gust, 0);

// 4. Blink round-trip for closed-to-surprised range
const L = model.landmarks;
for (const open of [0.35, 0.65, 1.0, 1.18]) {
  const ptX = L.eyeL.x + L.eyeL.w * 0.42;
  const ptY = L.eyeL.y + L.eyeL.h * 0.31;
  const [bx, by] = blinkXform(ptX, ptY, L.eyeL.x, L.eyeL.y, L.eyeL.w, L.eyeL.h, open, 0.8);
  const [rx, ry] = invBlinkXform(bx, by, L.eyeL.x, L.eyeL.y, L.eyeL.w, L.eyeL.h, open, 0.8);
  approxEqual(rx, ptX, 1e-9, `invBlinkXform round-trip X (open=${open})`);
  approxEqual(ry, ptY, 1e-9, `invBlinkXform round-trip Y (open=${open})`);
}

// 5. Diagonal gaze disk normalization
const [gxAxis, gyAxis] = computeIrisGaze(1, 0, L.eyeL.w, L.eyeL.h);
approxEqual(gxAxis, L.eyeL.w * 0.18, 1e-9, 'axis gaze X');
approxEqual(gyAxis, 0, 1e-12, 'axis gaze Y');
const [gxDiag, gyDiag] = computeIrisGaze(1, 1, L.eyeL.w, L.eyeL.h);
const expectedDiagX = (1 / Math.SQRT2) * L.eyeL.w * 0.18;
const expectedDiagY = -(1 / Math.SQRT2) * L.eyeL.h * 0.18;
approxEqual(gxDiag, expectedDiagX, 1e-9, 'diagonal gaze disk X');
approxEqual(gyDiag, expectedDiagY, 1e-9, 'diagonal gaze disk Y');

// 6. Eye alpha crossfade (with and without eyes_closed layer)
assert.equal(eyeAlpha(1, 1, true, false), 1);
assert.equal(eyeAlpha(1, 1, true, true), 0);
assert.equal(eyeAlpha(0, 1, true, false), 0);
assert.equal(eyeAlpha(0, 1, true, true), 1);
assert.equal(eyeAlpha(0, 1, false, false), 1);
assert.equal(eyeAlpha(0, 1, false, true), 0);

// 7. Body, head, hair, view (desktop + portrait), explode transforms
const [bX, bY] = bodyXform(
  800,
  1200,
  model.width,
  model.height,
  L.neckY - L.head.h * 0.06,
  0.3,
  -0.2,
  0.5,
  1,
  0
);
assert.ok(Number.isFinite(bX) && Number.isFinite(bY));

const [hX, hY] = headXform(
  L.headCenter.x,
  L.headCenter.y,
  0.62,
  false,
  model.height,
  L.headCenter.x,
  L.headCenter.y,
  L.face.rx,
  L.face.ry,
  L.headPivot.x,
  L.headPivot.y,
  0.5,
  -0.3,
  5,
  model.tuning.headTurn,
  0,
  0
);
assert.ok(Number.isFinite(hX) && Number.isFinite(hY));

const frontHairBox = L.frontHair ?? { x: L.head.x, y: L.head.y, w: L.head.w, h: L.head.h };
const backHairBox = L.backHair ?? { x: L.head.x, y: L.head.y, w: L.head.w, h: L.head.h };
const browLBox = L.browL ?? { x: L.eyeL.x, y: L.eyeL.y - 30, w: L.eyeL.w, h: 30 };
const browRBox = L.browR ?? { x: L.eyeR.x, y: L.eyeR.y - 30, w: L.eyeR.w, h: 30 };

const [hsX, hsY] = hairSwing(
  600,
  700,
  frontHairBox.y + L.head.h * 0.32,
  frontHairBox.h,
  1,
  0.2,
  0.1,
  1.0,
  2.0,
  0.5,
  1,
  1
);
assert.ok(Number.isFinite(hsX) && Number.isFinite(hsY));

const viewDesktop = computeView(
  1280,
  900,
  model.width,
  model.height,
  L.headCenter.x,
  L.headCenter.y,
  0,
  0,
  0,
  1,
  0,
  0,
  0
);
const uni = viewUniform(viewDesktop.base, viewDesktop.ox, viewDesktop.oy, 1280, 900, 0, 0);
assert.equal(uni.length, 4);

const viewPortrait = computeView(
  400,
  800,
  model.width,
  model.height,
  L.headCenter.x,
  L.headCenter.y,
  0,
  0,
  0,
  1,
  0,
  0,
  0.5
);
assert.ok(viewPortrait.base > 0);

const [exDx, exDy] = explodeOffset(0, model.parts.length, model.width, model.height, 1);
assert.ok(exDx < 0 && exDy > 0);

// 8. deformVertex across all 10 parts of go-gopher + optional extended roles
const eyeWhitePart = model.parts.find((p) => p.role === 'eye_white');
const frontTop = frontHairBox.y;
const frontHairRoot = frontTop + L.head.h * 0.32;
const backHairRoot = L.headCenter.y - L.face.ry * 0.2;

const metrics = {
  width: model.width,
  height: model.height,
  headH: L.head.h,
  hcX: L.headCenter.x,
  hcY: L.headCenter.y,
  rx: L.face.rx,
  ry: L.face.ry,
  pvX: L.headPivot.x,
  pvY: L.headPivot.y,
  neckTop: L.neckY - L.head.h * 0.06,
  headTurn: model.tuning.headTurn,
  breathTuning: model.tuning.breath,
  hairSwingTuning: model.tuning.hairSwing,
  frontHairRoot,
  frontHairLen: frontHairBox.y + frontHairBox.h - frontHairRoot,
  backHairRoot,
  backHairLen: backHairBox.y + backHairBox.h - backHairRoot,
  eyeLX: L.eyeL.x,
  eyeLY: L.eyeL.y,
  eyeLW: L.eyeL.w,
  eyeLH: L.eyeL.h,
  eyeRX: L.eyeR.x,
  eyeRY: L.eyeR.y,
  eyeRW: L.eyeR.w,
  eyeRH: L.eyeR.h,
  eyeWhiteCropX: eyeWhitePart.crop.x,
  eyeWhiteCropY: eyeWhitePart.crop.y,
  eyeWhiteCropW: eyeWhitePart.crop.w,
  eyeWhiteCropH: eyeWhitePart.crop.h,
  eyeWhiteDepth: eyeWhitePart.depth ?? 0.55,
  browLX: browLBox.x,
  browLY: browLBox.y,
  browLW: browLBox.w,
  browLH: browLBox.h,
  browRX: browRBox.x,
  browRY: browRBox.y,
  browRW: browRBox.w,
  browRH: browRBox.h,
  mouthCX: L.mouth.x + L.mouth.w / 2,
  mouthCY: L.mouth.y + L.mouth.h / 2,
  mouthW: L.mouth.w,
  hasMouth: true,
  mouthOpenCX: L.mouthOpen.x + L.mouthOpen.w / 2,
  mouthOpenCY: L.mouthOpen.y + L.mouthOpen.h / 2,
  mouthOpenX: L.mouthOpen.x,
  mouthOpenY: L.mouthOpen.y,
  mouthOpenW: L.mouthOpen.w,
  mouthOpenH: L.mouthOpen.h,
  hasMouthOpenRect: true,
};

const params = {
  ax: 0.4,
  ay: -0.25,
  az: 4.5,
  bx: 0.15,
  bz: -0.1,
  eyeL: 1.0,
  eyeR: 0.7,
  ebx: 0.8,
  eby: 0.6,
  browY: 0.2,
  browA: -0.3,
  mOpen: 0.5,
  mForm: 0.4,
};

const phys = {
  t: 1.25,
  blinkF: 0.85,
  breathV: 0.6,
  breathSetting: 1,
  hairSetting: 1,
  wind: 0.3,
  hairSx: 0.05,
  hairYx: -0.02,
  hopX: 0,
  neckDx: 3.5,
  neckDy: -2.1,
};

const flags = {
  hasEyeWhite: true,
  hasClosed: true,
  hasOpen: true,
  explode: 0,
};

assert.equal(model.parts.length, 10);
for (const p of model.parts) {
  const cx = p.crop.x + p.crop.w * 0.5;
  const cy = p.crop.y + p.crop.h * 0.5;
  const phase = (p.z * 1.37 + p.id.length * 0.71) % (Math.PI * 2);
  const res = deformVertex(
    p.role,
    cx,
    cy,
    p.depth ?? null,
    p.swing ?? null,
    p.crop.x,
    p.crop.y,
    p.crop.w,
    p.crop.h,
    0.04,
    phase,
    metrics,
    params,
    phys,
    flags
  );
  assert.ok(Number.isFinite(res.x) && Number.isFinite(res.y), `${p.id} pos finite`);
  assert.ok(res.alpha >= 0 && res.alpha <= 1, `${p.id} alpha in [0,1]`);
  if (p.role === 'iris') {
    assert.ok(res.mu > 0 && res.mu < 1 && res.mv > 0 && res.mv < 1, 'iris mask UV inside eye_white');
  }
}

// Exercise left/right facial splits and extended roles
for (const role of ['eye_white', 'iris', 'eyes_closed', 'brows']) {
  const lx = L.headCenter.x - 100;
  const rx = L.headCenter.x + 100;
  const y = L.eyeLine;
  const resL = deformVertex(role, lx, y, null, null, 600, 500, 500, 200, 0.02, 0.5, metrics, params, phys, {
    ...flags,
    explode: 0.5,
  });
  const resR = deformVertex(role, rx, y, null, null, 600, 500, 500, 200, 0.02, 0.5, metrics, params, phys, flags);
  assert.ok(Number.isFinite(resL.x) && Number.isFinite(resR.x));
}

for (const extRole of ['accessory_body', 'hair_tail', 'side_lock', 'accessory_head']) {
  const res = deformVertex(
    extRole,
    700,
    900,
    null,
    null,
    600,
    700,
    200,
    400,
    0.03,
    1.1,
    metrics,
    params,
    phys,
    flags
  );
  assert.ok(Number.isFinite(res.x) && Number.isFinite(res.y));
}

// Verify nose vertex matches headXform with depth = 0.62
const nosePart = model.parts.find((p) => p.role === 'nose');
const ncx = nosePart.crop.x + nosePart.crop.w * 0.5;
const ncy = nosePart.crop.y + nosePart.crop.h * 0.5;
const noseRes = deformVertex(
  'nose',
  ncx,
  ncy,
  nosePart.depth ?? null,
  null,
  nosePart.crop.x,
  nosePart.crop.y,
  nosePart.crop.w,
  nosePart.crop.h,
  0,
  0,
  metrics,
  params,
  phys,
  flags
);
const [nhx, nhy] = headXform(
  ncx,
  ncy,
  0.62,
  false,
  metrics.height,
  metrics.hcX,
  metrics.hcY,
  metrics.rx,
  metrics.ry,
  metrics.pvX,
  metrics.pvY,
  params.ax,
  params.ay,
  params.az,
  metrics.headTurn,
  phys.neckDx,
  phys.neckDy
);
approxEqual(noseRes.x, nhx, 1e-12, 'nose depth=0.62 X');
approxEqual(noseRes.y, nhy, 1e-12, 'nose depth=0.62 Y');

console.log('test_smoke.mjs: ALL PASS (10 parts, round-trip blink, nose depth 0.62, iris mask UV)');
