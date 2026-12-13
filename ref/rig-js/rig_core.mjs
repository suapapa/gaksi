// Pure, deterministic Live2D-style rig math extracted from:
// ../virtuber/.agents/skills/nano-banana-live2d/assets/viewer/runtime.js
//
// IMPORTANT for rust-anything:
// Every exported item MUST be an `export function` declaration so `rust-anything record`
// captures and replays all exports cleanly.

const GRID_TABLE = {
  body: [28, 36],
  back_hair: [26, 32],
  front_hair: [28, 28],
  head_base: [24, 24],
  eye_white: [24, 8],
  iris: [20, 10],
  eyes_closed: [16, 6],
  brows: [16, 4],
  mouth_closed: [12, 4],
  mouth_open: [12, 10],
  nose: [6, 6],
  hair_tail: [10, 30],
  side_lock: [12, 34],
  accessory_head: [12, 12],
  accessory_body: [14, 20],
  arm: [12, 28],
};

const DEPTH_TABLE = {
  back_hair: -0.5,
  head_base: 0,
  eye_white: 0.55,
  iris: 0.55,
  eyes_closed: 0.55,
  brows: 0.58,
  mouth_closed: 0.5,
  mouth_open: 0.5,
  nose: 0.62,
  front_hair: 0.35,
  hair_tail: -0.25,
  side_lock: 0.3,
  accessory_head: 0.25,
};

const ROLE_COLOR_TABLE = {
  back_hair: [0.55, 0.45, 1],
  body: [0.3, 0.7, 1],
  head_base: [1, 0.7, 0.5],
  eye_white: [0.4, 1, 0.9],
  iris: [0.2, 0.9, 0.6],
  eyes_closed: [0.6, 1, 0.4],
  brows: [1, 0.85, 0.3],
  mouth_closed: [1, 0.4, 0.5],
  mouth_open: [1, 0.3, 0.3],
  nose: [1, 0.55, 0.35],
  front_hair: [0.8, 0.5, 1],
  hair_tail: [0.7, 0.6, 1],
  side_lock: [0.95, 0.55, 1],
  accessory_head: [1, 0.6, 0.9],
  accessory_body: [0.5, 0.8, 0.8],
  arm: [0.35, 0.85, 0.95],
};

const SPRING_K_TABLE = {
  back_hair: [30, 4.2],
  front_hair: [46, 5.5],
  side_lock: [32, 4],
  hair_tail: [24, 3.4],
  accessory_head: [64, 5.2],
  accessory_body: [38, 4.6],
  arm: [20, 4.4],
};

const EXPR_TABLE = {
  normal: {},
  smile: { eyeL: 0, eyeR: 0, mForm: 1, cheek: 0.55, browY: 0.25 },
  tsun: {
    browA: 0.55,
    browY: -0.25,
    mForm: -0.55,
    ebx: 0.8,
    eby: -0.15,
    cheek: 0.5,
    az: -5,
    ax: 0.32,
    eyeL: 0.82,
    eyeR: 0.82,
  },
  wink: { eyeL: 1, eyeR: 0, mForm: 0.7, browY: 0.15, az: 6 },
  surprised: { eyeL: 1.18, eyeR: 1.18, browY: 1, mOpen: 0.55, mForm: -0.1 },
  sleepy: { eyeL: 0.32, eyeR: 0.32, browY: -0.35, mForm: 0, az: -8, ay: -0.2 },
  angry: { browA: 1, browY: -0.55, mForm: -0.8, eyeL: 0.85, eyeR: 0.85 },
  shy: { cheek: 1, eby: -0.6, ebx: 0.55, ay: -0.35, mForm: 0.35, az: 5 },
};

export function clamp(v, a, b) {
  return v < a ? a : v > b ? b : v;
}

export function smoothstep(e0, e1, x) {
  const t = clamp((x - e0) / (e1 - e0), 0, 1);
  return t * t * (3 - 2 * t);
}

export function stepSpring(x, v, k, c, target, dt, force) {
  const a = -k * (x - target) - c * v + force;
  const nv = v + a * dt;
  const nx = x + nv * dt;
  return { x: nx, v: nv };
}

export function bodyXform(x, y, width, height, neckTop, bx, bz, breathV, breathScale, hopX) {
  const t = clamp((height - y) / Math.max(1, height - neckTop), 0, 1);
  let X = x + bx * width * 0.014 * t * t + bz * width * 0.01 * t;
  const Y = y - breathV * height * 0.0045 * t * breathScale;
  const dx = X - width / 2;
  X =
    width / 2 +
    dx *
      (1 +
        breathV * 0.0035 * t * breathScale +
        bz * 0.035 * t * Math.sign(dx) * Math.min(1, Math.abs(dx) / (width * 0.12)));
  return [X, Y + hopX];
}

export function headXform(
  x,
  y,
  depth,
  hang,
  height,
  hcX,
  hcY,
  rx,
  ry,
  pvX,
  pvY,
  ax,
  ay,
  az,
  headTurn,
  neckDx,
  neckDy
) {
  const u = (x - hcX) / rx;
  const v = (y - hcY) / ry;
  const bulge = 1 / (1 + 0.45 * (u * u + v * v));
  const X = x + ax * rx * (0.1 + 0.2 * depth) * bulge * headTurn;
  const Y = y - ay * ry * (0.07 + 0.13 * depth) * bulge * headTurn;
  const g = hang ? 1 - 0.85 * clamp((y - (pvY - ry * 0.6)) / (height * 0.22), 0, 1) : 1;
  const a = (az * Math.PI * g) / 180;
  const dx = X - pvX;
  const dy = Y - pvY;
  const c = Math.cos(a);
  const s = Math.sin(a);
  return [pvX + dx * c - dy * s + neckDx, pvY + dx * s + dy * c + neckDy];
}

export function hairSwing(
  x,
  y,
  root,
  len,
  gain,
  sx,
  hairYx,
  phase,
  t,
  wind,
  hairSwingTuning,
  hairSetting
) {
  const w = Math.pow(clamp((y - root) / Math.max(1, len), 0, 1), 1.4);
  const wave =
    Math.sin(t * (1.7 + wind * 3.2) + y * (0.012 + wind * 0.01) + phase) *
    (0.03 + wind * 0.07) *
    w;
  return [
    x + (sx + wave) * w * len * 0.2 * gain * hairSwingTuning * hairSetting,
    y - Math.abs(sx) * w * len * 0.02 * hairSetting + hairYx * w * len * 0.04,
  ];
}

export function blinkXform(x, y, eyeX, eyeY, eyeW, eyeH, open, blinkF) {
  const op = open * blinkF;
  const lid = eyeY + eyeH * 0.62;
  const f = 0.06 + 0.94 * clamp(op, 0, 1);
  let X = x;
  let Y = lid + (y - lid) * f;
  if (op > 1) {
    const cx = eyeX + eyeW / 2;
    const cy = eyeY + eyeH / 2;
    const s = 1 + (op - 1) * 0.5;
    X = cx + (X - cx) * s;
    Y = cy + (Y - cy) * s;
  }
  return [X, Y];
}

export function invBlinkXform(x, y, eyeX, eyeY, eyeW, eyeH, open, blinkF) {
  const op = open * blinkF;
  const lid = eyeY + eyeH * 0.62;
  const f = 0.06 + 0.94 * clamp(op, 0, 1);
  let X = x;
  let Y = y;
  if (op > 1) {
    const cx = eyeX + eyeW / 2;
    const cy = eyeY + eyeH / 2;
    const s = 1 + (op - 1) * 0.5;
    X = cx + (X - cx) / s;
    Y = cy + (Y - cy) / s;
  }
  return [X, lid + (Y - lid) / f];
}

export function eyeAlpha(open, blinkF, hasClosed, closedLayer) {
  const op = open * blinkF;
  if (!hasClosed) return closedLayer ? 0 : 1;
  return closedLayer ? 1 - smoothstep(0.08, 0.2, op) : smoothstep(0.06, 0.18, op);
}

export function computeIrisGaze(ebx, eby, eyeW, eyeH) {
  const gLen = Math.hypot(ebx, eby);
  const gScale = gLen > 1 ? 1 / gLen : 1;
  const gx = ebx * gScale * eyeW * 0.18;
  const gy = -eby * gScale * eyeH * 0.18;
  return [gx, gy];
}

export function explodeOffset(index, count, width, height, explode) {
  const k = index - (count - 1) / 2;
  const f = Math.min(1, 11 / count);
  return [k * width * 0.17 * f * explode, -k * height * 0.075 * f * explode];
}

export function evalMotion(name, u) {
  const out = {
    dAx: 0,
    dAy: 0,
    dAz: 0,
    dEbx: 0,
    dEby: 0,
    dMForm: 0,
    dBrowY: 0,
    dEyeL: 0,
    dEyeR: 0,
    dCheek: 0,
    gust: 0,
  };
  if (name === 'nod') {
    const e = Math.max(0, Math.sin(u * Math.PI * 4)) * (1 - u * 0.45);
    out.dAy = -0.6 * e;
    out.dEby = -0.25 * e;
    out.dMForm = 0.3 * e;
  } else if (name === 'tilt') {
    const e = Math.pow(Math.sin(Math.PI * u), 0.7);
    out.dAz = 13 * e;
    out.dAx = 0.12 * e;
    out.dEbx = 0.3 * e;
    out.dMForm = 0.35 * e;
    out.dBrowY = 0.25 * e;
  } else if (name === 'breeze') {
    const e = Math.pow(Math.sin(Math.PI * u), 0.8);
    out.gust = 1.25 * e;
    out.dAz = 2.5 * e;
    out.dEyeL = -0.12 * e;
    out.dEyeR = -0.12 * e;
    out.dMForm = 0.4 * e;
  } else if (name === 'hop') {
    const e = Math.sin(Math.PI * u);
    out.dMForm = 0.8 * e;
    out.dCheek = 0.3 * e;
  }
  return out;
}

export function getExpressionParams(name) {
  const preset = EXPR_TABLE[name];
  return preset ? { ...preset } : {};
}

export function getRoleDefaults(role) {
  const grid = GRID_TABLE[role] || [12, 12];
  const depth = role in DEPTH_TABLE ? DEPTH_TABLE[role] : 0;
  const color = ROLE_COLOR_TABLE[role] || [1, 1, 1];
  const sk = SPRING_K_TABLE[role];
  return {
    gridCols: grid[0],
    gridRows: grid[1],
    depth,
    color: [color[0], color[1], color[2]],
    springK: sk ? sk[0] : null,
    springC: sk ? sk[1] : null,
  };
}

export function computeView(
  vw,
  vh,
  width,
  height,
  hcX,
  hcY,
  insetL,
  insetR,
  insetT,
  zoom,
  panX,
  panY,
  explode
) {
  const ex = 1 - 0.56 * explode;
  if (vw / vh < 0.8) {
    const base = (vw / width) * 1.7 * zoom * ex;
    const ox = vw / 2 - hcX * base + panX;
    const oy = vh * (0.36 + 0.14 * explode) - hcY * base + panY;
    return { base, ox, oy };
  }
  const aw = Math.max(200, vw - insetL - insetR);
  const ah = vh - insetT;
  const fit = Math.min(aw / width, ah / height);
  const base = fit * zoom * ex;
  const ox = insetL + aw / 2 - (width / 2) * base + panX;
  const oy = vh - height * base + panY - (ah - height * base) * 0.5 * explode;
  return { base, ox, oy };
}

export function viewUniform(base, ox, oy, vw, vh, dx, dy) {
  const sx = (2 * base) / vw;
  const sy = (-2 * base) / vh;
  return [sx, sy, ((ox + dx * base) * 2) / vw - 1, 1 - ((oy + dy * base) * 2) / vh];
}

export function deformVertex(
  role,
  x,
  y,
  depth,
  swing,
  cropX,
  cropY,
  cropW,
  cropH,
  partSpringX,
  partPhase,
  modelMetrics,
  params,
  phys,
  flags
) {
  const effDepth =
    role === 'iris' && flags.hasEyeWhite
      ? modelMetrics.eyeWhiteDepth
      : depth !== null && depth !== undefined
        ? depth
        : role in DEPTH_TABLE
          ? DEPTH_TABLE[role]
          : 0;
  const breathScale = modelMetrics.breathTuning * phys.breathSetting;
  let vx = x;
  let vy = y;
  let alpha = 1;
  let mu = 0;
  let mv = 0;

  switch (role) {
    case 'body': {
      const [bx, by] = bodyXform(
        vx,
        vy,
        modelMetrics.width,
        modelMetrics.height,
        modelMetrics.neckTop,
        params.bx,
        params.bz,
        phys.breathV,
        breathScale,
        phys.hopX
      );
      return { x: bx, y: by, alpha: 1, mu: 0, mv: 0 };
    }
    case 'accessory_body': {
      const [hx, hy] = hairSwing(
        vx,
        vy,
        cropY,
        cropH,
        swing ?? 1.2,
        partSpringX,
        phys.hairYx,
        partPhase,
        phys.t,
        phys.wind,
        modelMetrics.hairSwingTuning,
        phys.hairSetting
      );
      const [bx, by] = bodyXform(
        hx,
        hy,
        modelMetrics.width,
        modelMetrics.height,
        modelMetrics.neckTop,
        params.bx,
        params.bz,
        phys.breathV,
        breathScale,
        phys.hopX
      );
      return { x: bx, y: by, alpha: 1, mu: 0, mv: 0 };
    }
    case 'arm': {
      const cx = cropX + cropW / 2;
      const cy = cropY;
      const a = partSpringX * 0.07 * (swing ?? 1);
      const dx = vx - cx;
      const dy = vy - cy;
      const rx0 = cx + dx * Math.cos(a) - dy * Math.sin(a);
      const ry0 = cy + dx * Math.sin(a) + dy * Math.cos(a);
      const [bx, by] = bodyXform(
        rx0,
        ry0,
        modelMetrics.width,
        modelMetrics.height,
        modelMetrics.neckTop,
        params.bx,
        params.bz,
        phys.breathV,
        breathScale,
        phys.hopX
      );
      return { x: bx, y: by, alpha: 1, mu: 0, mv: 0 };
    }
    case 'back_hair': {
      const [hx, hy] = hairSwing(
        vx,
        vy,
        modelMetrics.backHairRoot,
        modelMetrics.backHairLen,
        swing ?? 0.8,
        partSpringX,
        phys.hairYx,
        partPhase,
        phys.t,
        phys.wind,
        modelMetrics.hairSwingTuning,
        phys.hairSetting
      );
      vx = hx;
      vy = hy;
      break;
    }
    case 'front_hair': {
      const [hx, hy] = hairSwing(
        vx,
        vy,
        modelMetrics.frontHairRoot,
        modelMetrics.frontHairLen,
        swing ?? 1,
        partSpringX,
        phys.hairYx,
        partPhase,
        phys.t,
        phys.wind,
        modelMetrics.hairSwingTuning,
        phys.hairSetting
      );
      vx = hx;
      vy = hy;
      break;
    }
    case 'hair_tail': {
      const [hx, hy] = hairSwing(
        vx,
        vy,
        cropY,
        cropH,
        swing ?? 1.6,
        partSpringX,
        phys.hairYx,
        partPhase,
        phys.t,
        phys.wind,
        modelMetrics.hairSwingTuning,
        phys.hairSetting
      );
      vx = hx;
      vy = hy;
      break;
    }
    case 'side_lock': {
      const [hx, hy] = hairSwing(
        vx,
        vy,
        cropY + cropH * 0.04,
        cropH,
        swing ?? 1.35,
        partSpringX,
        phys.hairYx,
        partPhase,
        phys.t,
        phys.wind,
        modelMetrics.hairSwingTuning,
        phys.hairSetting
      );
      vx = hx;
      vy = hy;
      break;
    }
    case 'accessory_head': {
      const cx = cropX + cropW / 2;
      const cy = cropY + cropH;
      const a = partSpringX * 0.12 * (swing ?? 1);
      const dx = vx - cx;
      const dy = vy - cy;
      vx = cx + dx * Math.cos(a) - dy * Math.sin(a);
      vy = cy + dx * Math.sin(a) + dy * Math.cos(a);
      break;
    }
    case 'eye_white': {
      const isLeft = vx < modelMetrics.hcX;
      const ex = isLeft ? modelMetrics.eyeLX : modelMetrics.eyeRX;
      const ey = isLeft ? modelMetrics.eyeLY : modelMetrics.eyeRY;
      const ew = isLeft ? modelMetrics.eyeLW : modelMetrics.eyeRW;
      const eh = isLeft ? modelMetrics.eyeLH : modelMetrics.eyeRH;
      const open = isLeft ? params.eyeL : params.eyeR;
      const [bx, by] = blinkXform(vx, vy, ex, ey, ew, eh, open, phys.blinkF);
      vx = bx;
      vy = by;
      alpha = eyeAlpha(open, phys.blinkF, flags.hasClosed, false);
      break;
    }
    case 'iris': {
      const isLeft = vx < modelMetrics.hcX;
      const ex = isLeft ? modelMetrics.eyeLX : modelMetrics.eyeRX;
      const ey = isLeft ? modelMetrics.eyeLY : modelMetrics.eyeRY;
      const ew = isLeft ? modelMetrics.eyeLW : modelMetrics.eyeRW;
      const eh = isLeft ? modelMetrics.eyeLH : modelMetrics.eyeRH;
      const open = isLeft ? params.eyeL : params.eyeR;
      if (ew > 0 && eh > 0) {
        const [gx, gy] = computeIrisGaze(params.ebx, params.eby, ew, eh);
        vx += gx;
        vy += gy;
      }
      if (flags.hasEyeWhite) {
        const [ix, iy] = invBlinkXform(vx, vy, ex, ey, ew, eh, open, phys.blinkF);
        mu = (ix - modelMetrics.eyeWhiteCropX) / modelMetrics.eyeWhiteCropW;
        mv = (iy - modelMetrics.eyeWhiteCropY) / modelMetrics.eyeWhiteCropH;
      }
      alpha = eyeAlpha(open, phys.blinkF, flags.hasClosed, false);
      break;
    }
    case 'eyes_closed': {
      const isLeft = vx < modelMetrics.hcX;
      const open = isLeft ? params.eyeL : params.eyeR;
      alpha = eyeAlpha(open, phys.blinkF, flags.hasClosed, true);
      break;
    }
    case 'brows': {
      const isLeft = vx < modelMetrics.hcX;
      const bx0 = isLeft ? modelMetrics.browLX : modelMetrics.browRX;
      const by0 = isLeft ? modelMetrics.browLY : modelMetrics.browRY;
      const bw = isLeft ? modelMetrics.browLW : modelMetrics.browRW;
      const bh = isLeft ? modelMetrics.browLH : modelMetrics.browRH;
      if (bw > 0 && bh > 0) {
        const bcx = bx0 + bw / 2;
        const bcy = by0 + bh / 2;
        const ang = params.browA * 0.2 * (isLeft ? 1 : -1);
        const dx = vx - bcx;
        const dy = vy - bcy;
        const eyeH = modelMetrics.eyeLH > 0 ? modelMetrics.eyeLH : 20;
        vx = bcx + dx * Math.cos(ang) - dy * Math.sin(ang);
        vy = bcy + dx * Math.sin(ang) + dy * Math.cos(ang) - params.browY * eyeH * 0.38;
      }
      break;
    }
    case 'mouth_closed': {
      if (modelMetrics.hasMouth) {
        const u = (vx - modelMetrics.mouthCX) / (modelMetrics.mouthW / 2);
        vy -= params.mForm * modelMetrics.mouthW * 0.07 * (u * u - 0.35);
      }
      alpha = flags.hasOpen ? 1 - smoothstep(0.06, 0.25, params.mOpen) : 1;
      break;
    }
    case 'mouth_open': {
      if (modelMetrics.hasMouthOpenRect) {
        const top = modelMetrics.mouthOpenY + modelMetrics.mouthOpenH * 0.25;
        const op = clamp(params.mOpen, 0, 1);
        vy = top + (vy - top) * (0.25 + 0.75 * op);
        vx =
          modelMetrics.mouthOpenCX +
          (vx - modelMetrics.mouthOpenCX) * (0.82 + 0.18 * op + 0.08 * params.mForm);
        const u = (vx - modelMetrics.mouthOpenCX) / (modelMetrics.mouthOpenW / 2);
        vy -= params.mForm * modelMetrics.mouthOpenW * 0.05 * (u * u - 0.35);
      }
      alpha = smoothstep(0.04, 0.2, params.mOpen);
      break;
    }
    default:
      break;
  }

  if (flags.explode > 0.02) {
    alpha += (1 - alpha) * flags.explode;
  }
  const hang =
    role === 'back_hair' || role === 'front_hair' || role === 'hair_tail' || role === 'side_lock';
  const [hx, hy] = headXform(
    vx,
    vy,
    effDepth,
    hang,
    modelMetrics.height,
    modelMetrics.hcX,
    modelMetrics.hcY,
    modelMetrics.rx,
    modelMetrics.ry,
    modelMetrics.pvX,
    modelMetrics.pvY,
    params.ax,
    params.ay,
    params.az,
    modelMetrics.headTurn,
    phys.neckDx,
    phys.neckDy
  );
  return { x: hx, y: hy, alpha, mu, mv };
}
