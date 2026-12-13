export function clamp(v: number, a: number, b: number): number;
export function smoothstep(e0: number, e1: number, x: number): number;
export function stepSpring(
  x: number,
  v: number,
  k: number,
  c: number,
  target: number,
  dt: number,
  force: number
): { x: number; v: number };
export function bodyXform(
  x: number,
  y: number,
  width: number,
  height: number,
  neckTop: number,
  bx: number,
  bz: number,
  breathV: number,
  breathScale: number,
  hopX: number
): [number, number];
export function headXform(
  x: number,
  y: number,
  depth: number,
  hang: boolean,
  height: number,
  hcX: number,
  hcY: number,
  rx: number,
  ry: number,
  pvX: number,
  pvY: number,
  ax: number,
  ay: number,
  az: number,
  headTurn: number,
  neckDx: number,
  neckDy: number
): [number, number];
export function hairSwing(
  x: number,
  y: number,
  root: number,
  len: number,
  gain: number,
  sx: number,
  hairYx: number,
  phase: number,
  t: number,
  wind: number,
  hairSwingTuning: number,
  hairSetting: number
): [number, number];
export function blinkXform(
  x: number,
  y: number,
  eyeX: number,
  eyeY: number,
  eyeW: number,
  eyeH: number,
  open: number,
  blinkF: number
): [number, number];
export function invBlinkXform(
  x: number,
  y: number,
  eyeX: number,
  eyeY: number,
  eyeW: number,
  eyeH: number,
  open: number,
  blinkF: number
): [number, number];
export function eyeAlpha(
  open: number,
  blinkF: number,
  hasClosed: boolean,
  closedLayer: boolean
): number;
export function computeIrisGaze(
  ebx: number,
  eby: number,
  eyeW: number,
  eyeH: number
): [number, number];
export function explodeOffset(
  index: number,
  count: number,
  width: number,
  height: number,
  explode: number
): [number, number];
export function evalMotion(
  name: string,
  u: number
): {
  dAx: number;
  dAy: number;
  dAz: number;
  dEbx: number;
  dEby: number;
  dMForm: number;
  dBrowY: number;
  dEyeL: number;
  dEyeR: number;
  dCheek: number;
  gust: number;
};
export function getExpressionParams(name: string): Record<string, number>;
export function getRoleDefaults(role: string): {
  gridCols: number;
  gridRows: number;
  depth: number;
  color: [number, number, number];
  springK: number | null;
  springC: number | null;
};
export function computeView(
  vw: number,
  vh: number,
  width: number,
  height: number,
  hcX: number,
  hcY: number,
  insetL: number,
  insetR: number,
  insetT: number,
  zoom: number,
  panX: number,
  panY: number,
  explode: number
): { base: number; ox: number; oy: number };
export function viewUniform(
  base: number,
  ox: number,
  oy: number,
  vw: number,
  vh: number,
  dx: number,
  dy: number
): [number, number, number, number];
export function deformVertex(
  role: string,
  x: number,
  y: number,
  depth: number | null,
  swing: number | null,
  cropX: number,
  cropY: number,
  cropW: number,
  cropH: number,
  partSpringX: number,
  partPhase: number,
  modelMetrics: Record<string, number | boolean>,
  params: Record<string, number>,
  phys: Record<string, number>,
  flags: Record<string, number | boolean>
): { x: number; y: number; alpha: number; mu: number; mv: number };
