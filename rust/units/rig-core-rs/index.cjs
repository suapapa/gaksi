// Loads the native module built by `rust-anything build`.
const native = require('./rig_core_rs.node')

// Structured values cross as JSON text. JSON has no `undefined`, NaN, -0, bigint, Date, Map, Set
// or bytes, and Rust strings no lone surrogates: those travel as one-key marker objects
// (`{"$undefined": true}`, `{"$num": "NaN"}`, `{"$map": [[k, v]]}`, `{"$bytes": [...]}`, ...),
// the same markers recordings use. Plain marker-shaped objects are escaped under `$object`.
const MARKERS = ['$undefined', '$utf16', '$num', '$bigint', '$date', '$bytes', '$buffer', '$map', '$set', '$object']
const single = (v, key) => Object.keys(v).length === 1 && key in v
const looksLikeMarker = v => {
  const keys = Object.keys(v)
  return keys.length === 1 && MARKERS.includes(keys[0])
}
const enc = (v, key = '', skipToJson = false) => {
  if (v === undefined) return { $undefined: true }
  if (typeof v === 'bigint') return { $bigint: String(v) }
  if (typeof v === 'number') return Number.isFinite(v) && !Object.is(v, -0) ? v : { $num: Object.is(v, -0) ? '-0' : String(v) }
  if (typeof v === 'string' && !v.isWellFormed()) return { $utf16: Array.from({ length: v.length }, (_, i) => v.charCodeAt(i)) }
  if (v === null || typeof v !== 'object') return v
  if (Array.isArray(v)) return v.map((x, i) => enc(x, String(i)))
  if (v instanceof Date) return { $date: Number.isNaN(v.getTime()) ? 'Invalid' : v.toISOString() }
  if (typeof Buffer !== 'undefined' && Buffer.isBuffer(v)) return { $buffer: Array.from(v) }
  if (v instanceof Uint8Array) return { $bytes: Array.from(v) }
  if (v instanceof Map) return { $map: [...v].map(([k, x]) => [enc(k), enc(x)]) }
  if (v instanceof Set) return { $set: [...v].map(x => enc(x)) }
  if (!skipToJson && typeof v.toJSON === 'function') return enc(v.toJSON(key), key, true)
  const plain = Object.fromEntries(
    Object.entries(v)
      .filter(([, x]) => typeof x !== 'function')
      .map(([k, x]) => [k, enc(x, k)])
  )
  return looksLikeMarker(plain) ? { $object: plain } : plain
}
const encode = v => JSON.stringify(enc(v))
const revive = v => Array.isArray(v) ? v.map(revive)
  : v !== null && typeof v === 'object'
    ? (single(v, '$object') && v.$object !== null && typeof v.$object === 'object' && !Array.isArray(v.$object)
        ? Object.fromEntries(Object.entries(v.$object).map(([k, x]) => [k, revive(x)]))
      : single(v, '$undefined') ? undefined
      : single(v, '$utf16') ? fromUnits(v.$utf16)
      : single(v, '$num') ? Number(v.$num)
      : single(v, '$bigint') ? BigInt(v.$bigint)
      : single(v, '$date') ? new Date(v.$date)
      : single(v, '$bytes') ? Uint8Array.from(v.$bytes)
      : single(v, '$buffer') ? Buffer.from(v.$buffer)
      : single(v, '$map') ? new Map(v.$map.map(([k, x]) => [revive(k), revive(x)]))
      : single(v, '$set') ? new Set(v.$set.map(revive))
      : Object.fromEntries(Object.entries(v).map(([k, x]) => [k, revive(x)])))
    : v
// Most results carry no marker: skip the walk unless the text has one.
const decode = text => {
  const value = JSON.parse(text)
  return text.includes('"$') ? revive(value) : value
}
const fromUnits = (units) => {
  let out = ''
  for (let i = 0; i < units.length; i += 8192)
    out += String.fromCharCode.apply(null, Array.prototype.slice.call(units, i, i + 8192))
  return out
}

module.exports = { ...native }
const specs = {
  stepSpring: [[0, 0, 0, 0, 0, 0, 0], 'json', false],
  bodyXform: [[0, 0, 0, 0, 0, 0, 0, 0, 0, 0], 'json', false],
  headXform: [[0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0], 'json', false],
  hairSwing: [[0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0], 'json', false],
  blinkXform: [[0, 0, 0, 0, 0, 0, 0, 0], 'json', false],
  invBlinkXform: [[0, 0, 0, 0, 0, 0, 0, 0], 'json', false],
  computeIrisGaze: [[0, 0, 0, 0], 'json', false],
  explodeOffset: [[0, 0, 0, 0, 0], 'json', false],
  evalMotion: [[0, 0], 'json', false],
  getExpressionParams: [[0], 'json', false],
  getRoleDefaults: [[0], 'json', false],
  computeView: [[0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0], 'json', false],
  viewUniform: [[0, 0, 0, 0, 0, 0, 0], 'json', false],
  deformVertex: [[0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1], 'json', false],
}
const classes = {

}
const convert = result => result === 'json' ? decode : result === 'units' ? fromUnits : x => x
// An omitted structured argument is `undefined`, not a missing value.
const prepare = (a, structured) => Array.from({ length: Math.max(a.length, structured.length) }, (_, i) => structured[i] ? encode(a[i]) : a[i])
// Functions: [structured arguments, result kind, async].
for (const [name, [structured, result, isAsync]] of Object.entries(specs)) {
  const call = native[name]
  const out = convert(result)
  module.exports[name] = isAsync
    ? async (...a) => out(await call(...prepare(a, structured)))
    : (...a) => out(call(...prepare(a, structured)))
}
// Classes: a JS class around the native one, converting arguments and results.
const INNER = Symbol('native')
for (const [name, [ctor, methods]] of Object.entries(classes)) {
  const Native = native[name]
  const Wrapped = { [name]: class { constructor(...a) { this[INNER] = new Native(...prepare(a, ctor)) } } }[name]
  for (const [method, [structured, result]] of Object.entries(methods)) {
    const out = convert(result)
    Wrapped.prototype[method] = function (...a) { return out(this[INNER][method](...prepare(a, structured))) }
  }
  module.exports[name] = Wrapped
}
const effects = {

}
const kindOf = v => Array.isArray(v) ? 'array' : v instanceof Map ? 'map' : v instanceof Set ? 'set'
  : v instanceof Date ? 'date' : ArrayBuffer.isView(v) ? 'typed'
  : v !== null && typeof v === 'object' ? 'object' : 'value'
const merge = (old, fresh) => kindOf(old) !== 'value' && kindOf(old) === kindOf(fresh) && copyBack(old, fresh) ? old : fresh
const copyBack = (target, source) => {
  switch (kindOf(target)) {
    case 'array':
      target.length = source.length
      for (let i = 0; i < source.length; i++) target[i] = merge(target[i], source[i])
      return true
    case 'object': {
      const keys = Object.keys(source)
      const same = Object.keys(target).length === keys.length && Object.keys(target).every((k, i) => k === keys[i])
      const old = { ...target }
      if (!same) for (const k of Object.keys(target)) delete target[k]
      for (const k of keys) target[k] = merge(old[k], source[k])
      return true
    }
    case 'map': {
      const old = new Map(target)
      target.clear()
      for (const [k, v] of source) target.set(k, merge(old.get(k), v))
      return true
    }
    case 'set':
      target.clear()
      for (const v of source) target.add(v)
      return true
    case 'date':
      target.setTime(source.getTime())
      return true
    case 'typed':
      if (target.length !== source.length) return false
      for (let i = 0; i < source.length; i++) target[i] = source[i]
      return true
  }
  return false
}
for (const [name, [structured, changed, isAsync]] of Object.entries(effects)) {
  const call = native[name]
  const finish = (a, text) => {
    const r = decode(text)
    for (const i of changed) if (r.after[i] !== undefined || String(i) in r.after) copyBack(a[i], r.after[i])
    if (r.stdout) process.stdout.write(r.stdout)
    if (r.error !== null) throw new Error(r.error)
    return r.ret
  }
  module.exports[name] = isAsync
    ? async (...a) => finish(a, await call(...prepare(a, structured)))
    : (...a) => finish(a, call(...prepare(a, structured)))
}

// The binary wire (see rust-anything's `wire.rs`): arguments are written into `wIn`, results read
// from `wOut`; both are registered with the native module once.
let wIn = new Uint8Array(1 << 16), wOut = new Uint8Array(1 << 16)
// Its own ArrayBuffer: Bun (JavaScriptCore) may relocate a small typed array whose `.buffer`
// nobody read, and Rust then reads a length of 0 and reports `wire data ended early`.
const wLen = new Uint32Array(new ArrayBuffer(4))
let iv = new DataView(wIn.buffer), ov = new DataView(wOut.buffer), at = 0, p = 0
native.rustAnythingWireInit(wIn, wOut, wLen)
const regrow = () => native.rustAnythingWireInit(wIn, wOut, wLen)
// Runs a wire function; a result larger than `wOut` is fetched once `wOut` has grown.
const wireCall = fn => {
  wLen[0] = at
  const n = fn()
  if (Number.isNaN(n)) return false
  if (n === Infinity) {
    p = 0
    throw new Error(rStr())
  }
  if (n < 0) {
    wOut = new Uint8Array(Math.max(wOut.length * 2, -n))
    ov = new DataView(wOut.buffer)
    native.rustAnythingWireInit(wIn, wOut, wLen)
    native.rustAnythingWireFlush()
  }
  p = 0
  return true
}

const need = n => {
  if (at + n <= wIn.length) return
  const grown = new Uint8Array(Math.max(wIn.length * 2, at + n))
  grown.set(wIn)
  wIn = grown
  iv = new DataView(wIn.buffer)
  regrow()
}
const wU8 = v => { need(1); iv.setUint8(at++, v) }
const wU32 = v => { need(4); iv.setUint32(at, v, true); at += 4 }
const wF64 = v => { need(8); iv.setFloat64(at, v, true); at += 8 }
const wUnits = s => {
  need(4 + 2 * s.length)
  iv.setUint32(at, s.length, true)
  at += 4
  for (let i = 0; i < s.length; i++) { iv.setUint16(at, s.charCodeAt(i), true); at += 2 }
}
const wStr = s => { wU8(4); wUnits(s) }
const wDyn = v => {
  switch (typeof v) {
    case 'undefined': wU8(0); return true
    case 'boolean': wU8(v ? 3 : 2); return true
    case 'number': wU8(4); wF64(v); return true
    case 'string': wU8(5); wUnits(v); return true
    case 'object':
      if (v === null) { wU8(1); return true }
      if (Array.isArray(v)) {
        wU8(6); wU32(v.length)
        for (let i = 0; i < v.length; i++) if (!wDyn(v[i])) return false
        return true
      }
      if (Object.getPrototypeOf(v) !== Object.prototype && Object.getPrototypeOf(v) !== null) return false
      {
        const keys = Object.keys(v)
        wU8(7); wU32(keys.length)
        for (const k of keys) { wUnits(k); if (!wDyn(v[k])) return false }
        return true
      }
  }
  return false
}
const rU8 = () => ov.getUint8(p++)
const rU32 = () => { const v = ov.getUint32(p, true); p += 4; return v }
const rF64 = () => { const v = ov.getFloat64(p, true); p += 8; return v }
// ignoreBOM: a leading U+FEFF is part of the string, not a byte-order mark.
const utf16 = new TextDecoder('utf-16le', { ignoreBOM: true })
const rUnits = (wellFormed) => {
  const n = rU32()
  let s
  if (n > 24 && wellFormed) s = utf16.decode(wOut.subarray(p, p + 2 * n))
  else {
    s = ''
    for (let i = 0; i < n; i++) s += String.fromCharCode(ov.getUint16(p + 2 * i, true))
  }
  p += 2 * n
  return s
}
// Tag 1: a string from Rust (well-formed); 4: raw code units, lone surrogates included.
const rStr = () => rUnits(rU8() === 1)
const rDyn = () => {
  switch (rU8()) {
    case 0: return undefined
    case 1: return null
    case 2: return false
    case 3: return true
    case 4: return rF64()
    case 5: return rUnits(false)
    case 6: { const n = rU32(); const a = new Array(n); for (let i = 0; i < n; i++) a[i] = rDyn(); return a }
    case 7: { const n = rU32(); const o = {}; for (let i = 0; i < n; i++) { const k = rUnits(false); o[k] = rDyn() } return o }
  }
}

// `clamp`: binary wire; the JSON version handles inputs of other shapes.
{
const json = module.exports.clamp
const call = native.clampWire
const encode = (a0, a1, a2) => {
at = 0
if (typeof a0 !== 'number') return false
wF64(a0)
if (typeof a1 !== 'number') return false
wF64(a1)
if (typeof a2 !== 'number') return false
wF64(a2)
return true
}
const decode = () => {
let t
t = rF64()
return t
}
module.exports.clamp = function clamp (a0, a1, a2) {
  try {
    if (arguments.length <= 3 && encode(a0, a1, a2) && wireCall(call)) return decode()
    return json(...arguments)
  } catch (e) {
    throw jsError(e)
  }
}
}

// `smoothstep`: binary wire; the JSON version handles inputs of other shapes.
{
const json = module.exports.smoothstep
const call = native.smoothstepWire
const encode = (a0, a1, a2) => {
at = 0
if (typeof a0 !== 'number') return false
wF64(a0)
if (typeof a1 !== 'number') return false
wF64(a1)
if (typeof a2 !== 'number') return false
wF64(a2)
return true
}
const decode = () => {
let t
t = rF64()
return t
}
module.exports.smoothstep = function smoothstep (a0, a1, a2) {
  try {
    if (arguments.length <= 3 && encode(a0, a1, a2) && wireCall(call)) return decode()
    return json(...arguments)
  } catch (e) {
    throw jsError(e)
  }
}
}

// `stepSpring`: binary wire; the JSON version handles inputs of other shapes.
{
const json = module.exports.stepSpring
const call = native.stepSpringWire
const encode = (a0, a1, a2, a3, a4, a5, a6) => {
at = 0
if (typeof a0 !== 'number') return false
wF64(a0)
if (typeof a1 !== 'number') return false
wF64(a1)
if (typeof a2 !== 'number') return false
wF64(a2)
if (typeof a3 !== 'number') return false
wF64(a3)
if (typeof a4 !== 'number') return false
wF64(a4)
if (typeof a5 !== 'number') return false
wF64(a5)
if (typeof a6 !== 'number') return false
wF64(a6)
return true
}
const decode = () => {
let t
{
const o0 = {}
const n0 = rU8()
for (let j0 = 0; j0 < n0; j0++) {
switch (rU8()) {
case 0: {
let v0
v0 = rF64()
o0["x"] = v0
break
}
case 1: {
let v0
v0 = rF64()
o0["v"] = v0
break
}
default: {
const k0 = rStr()
o0[k0] = rDyn()
}
}
}
t = o0
}
return t
}
module.exports.stepSpring = function stepSpring (a0, a1, a2, a3, a4, a5, a6) {
  try {
    if (arguments.length <= 7 && encode(a0, a1, a2, a3, a4, a5, a6) && wireCall(call)) return decode()
    return json(...arguments)
  } catch (e) {
    throw jsError(e)
  }
}
}

// `bodyXform`: binary wire; the JSON version handles inputs of other shapes.
{
const json = module.exports.bodyXform
const call = native.bodyXformWire
const encode = (a0, a1, a2, a3, a4, a5, a6, a7, a8, a9) => {
at = 0
if (typeof a0 !== 'number') return false
wF64(a0)
if (typeof a1 !== 'number') return false
wF64(a1)
if (typeof a2 !== 'number') return false
wF64(a2)
if (typeof a3 !== 'number') return false
wF64(a3)
if (typeof a4 !== 'number') return false
wF64(a4)
if (typeof a5 !== 'number') return false
wF64(a5)
if (typeof a6 !== 'number') return false
wF64(a6)
if (typeof a7 !== 'number') return false
wF64(a7)
if (typeof a8 !== 'number') return false
wF64(a8)
if (typeof a9 !== 'number') return false
wF64(a9)
return true
}
const decode = () => {
let t
t = rDyn()
return t
}
module.exports.bodyXform = function bodyXform (a0, a1, a2, a3, a4, a5, a6, a7, a8, a9) {
  try {
    if (arguments.length <= 10 && encode(a0, a1, a2, a3, a4, a5, a6, a7, a8, a9) && wireCall(call)) return decode()
    return json(...arguments)
  } catch (e) {
    throw jsError(e)
  }
}
}

// `headXform`: binary wire; the JSON version handles inputs of other shapes.
{
const json = module.exports.headXform
const call = native.headXformWire
const encode = (a0, a1, a2, a3, a4, a5, a6, a7, a8, a9, a10, a11, a12, a13, a14, a15, a16) => {
at = 0
if (typeof a0 !== 'number') return false
wF64(a0)
if (typeof a1 !== 'number') return false
wF64(a1)
if (typeof a2 !== 'number') return false
wF64(a2)
if (typeof a3 !== 'boolean') return false
wU8(a3 ? 1 : 0)
if (typeof a4 !== 'number') return false
wF64(a4)
if (typeof a5 !== 'number') return false
wF64(a5)
if (typeof a6 !== 'number') return false
wF64(a6)
if (typeof a7 !== 'number') return false
wF64(a7)
if (typeof a8 !== 'number') return false
wF64(a8)
if (typeof a9 !== 'number') return false
wF64(a9)
if (typeof a10 !== 'number') return false
wF64(a10)
if (typeof a11 !== 'number') return false
wF64(a11)
if (typeof a12 !== 'number') return false
wF64(a12)
if (typeof a13 !== 'number') return false
wF64(a13)
if (typeof a14 !== 'number') return false
wF64(a14)
if (typeof a15 !== 'number') return false
wF64(a15)
if (typeof a16 !== 'number') return false
wF64(a16)
return true
}
const decode = () => {
let t
t = rDyn()
return t
}
module.exports.headXform = function headXform (a0, a1, a2, a3, a4, a5, a6, a7, a8, a9, a10, a11, a12, a13, a14, a15, a16) {
  try {
    if (arguments.length <= 17 && encode(a0, a1, a2, a3, a4, a5, a6, a7, a8, a9, a10, a11, a12, a13, a14, a15, a16) && wireCall(call)) return decode()
    return json(...arguments)
  } catch (e) {
    throw jsError(e)
  }
}
}

// `hairSwing`: binary wire; the JSON version handles inputs of other shapes.
{
const json = module.exports.hairSwing
const call = native.hairSwingWire
const encode = (a0, a1, a2, a3, a4, a5, a6, a7, a8, a9, a10, a11) => {
at = 0
if (typeof a0 !== 'number') return false
wF64(a0)
if (typeof a1 !== 'number') return false
wF64(a1)
if (typeof a2 !== 'number') return false
wF64(a2)
if (typeof a3 !== 'number') return false
wF64(a3)
if (typeof a4 !== 'number') return false
wF64(a4)
if (typeof a5 !== 'number') return false
wF64(a5)
if (typeof a6 !== 'number') return false
wF64(a6)
if (typeof a7 !== 'number') return false
wF64(a7)
if (typeof a8 !== 'number') return false
wF64(a8)
if (typeof a9 !== 'number') return false
wF64(a9)
if (typeof a10 !== 'number') return false
wF64(a10)
if (typeof a11 !== 'number') return false
wF64(a11)
return true
}
const decode = () => {
let t
t = rDyn()
return t
}
module.exports.hairSwing = function hairSwing (a0, a1, a2, a3, a4, a5, a6, a7, a8, a9, a10, a11) {
  try {
    if (arguments.length <= 12 && encode(a0, a1, a2, a3, a4, a5, a6, a7, a8, a9, a10, a11) && wireCall(call)) return decode()
    return json(...arguments)
  } catch (e) {
    throw jsError(e)
  }
}
}

// `blinkXform`: binary wire; the JSON version handles inputs of other shapes.
{
const json = module.exports.blinkXform
const call = native.blinkXformWire
const encode = (a0, a1, a2, a3, a4, a5, a6, a7) => {
at = 0
if (typeof a0 !== 'number') return false
wF64(a0)
if (typeof a1 !== 'number') return false
wF64(a1)
if (typeof a2 !== 'number') return false
wF64(a2)
if (typeof a3 !== 'number') return false
wF64(a3)
if (typeof a4 !== 'number') return false
wF64(a4)
if (typeof a5 !== 'number') return false
wF64(a5)
if (typeof a6 !== 'number') return false
wF64(a6)
if (typeof a7 !== 'number') return false
wF64(a7)
return true
}
const decode = () => {
let t
t = rDyn()
return t
}
module.exports.blinkXform = function blinkXform (a0, a1, a2, a3, a4, a5, a6, a7) {
  try {
    if (arguments.length <= 8 && encode(a0, a1, a2, a3, a4, a5, a6, a7) && wireCall(call)) return decode()
    return json(...arguments)
  } catch (e) {
    throw jsError(e)
  }
}
}

// `invBlinkXform`: binary wire; the JSON version handles inputs of other shapes.
{
const json = module.exports.invBlinkXform
const call = native.invBlinkXformWire
const encode = (a0, a1, a2, a3, a4, a5, a6, a7) => {
at = 0
if (typeof a0 !== 'number') return false
wF64(a0)
if (typeof a1 !== 'number') return false
wF64(a1)
if (typeof a2 !== 'number') return false
wF64(a2)
if (typeof a3 !== 'number') return false
wF64(a3)
if (typeof a4 !== 'number') return false
wF64(a4)
if (typeof a5 !== 'number') return false
wF64(a5)
if (typeof a6 !== 'number') return false
wF64(a6)
if (typeof a7 !== 'number') return false
wF64(a7)
return true
}
const decode = () => {
let t
t = rDyn()
return t
}
module.exports.invBlinkXform = function invBlinkXform (a0, a1, a2, a3, a4, a5, a6, a7) {
  try {
    if (arguments.length <= 8 && encode(a0, a1, a2, a3, a4, a5, a6, a7) && wireCall(call)) return decode()
    return json(...arguments)
  } catch (e) {
    throw jsError(e)
  }
}
}

// `eyeAlpha`: binary wire; the JSON version handles inputs of other shapes.
{
const json = module.exports.eyeAlpha
const call = native.eyeAlphaWire
const encode = (a0, a1, a2, a3) => {
at = 0
if (typeof a0 !== 'number') return false
wF64(a0)
if (typeof a1 !== 'number') return false
wF64(a1)
if (typeof a2 !== 'boolean') return false
wU8(a2 ? 1 : 0)
if (typeof a3 !== 'boolean') return false
wU8(a3 ? 1 : 0)
return true
}
const decode = () => {
let t
t = rF64()
return t
}
module.exports.eyeAlpha = function eyeAlpha (a0, a1, a2, a3) {
  try {
    if (arguments.length <= 4 && encode(a0, a1, a2, a3) && wireCall(call)) return decode()
    return json(...arguments)
  } catch (e) {
    throw jsError(e)
  }
}
}

// `computeIrisGaze`: binary wire; the JSON version handles inputs of other shapes.
{
const json = module.exports.computeIrisGaze
const call = native.computeIrisGazeWire
const encode = (a0, a1, a2, a3) => {
at = 0
if (typeof a0 !== 'number') return false
wF64(a0)
if (typeof a1 !== 'number') return false
wF64(a1)
if (typeof a2 !== 'number') return false
wF64(a2)
if (typeof a3 !== 'number') return false
wF64(a3)
return true
}
const decode = () => {
let t
t = rDyn()
return t
}
module.exports.computeIrisGaze = function computeIrisGaze (a0, a1, a2, a3) {
  try {
    if (arguments.length <= 4 && encode(a0, a1, a2, a3) && wireCall(call)) return decode()
    return json(...arguments)
  } catch (e) {
    throw jsError(e)
  }
}
}

// `explodeOffset`: binary wire; the JSON version handles inputs of other shapes.
{
const json = module.exports.explodeOffset
const call = native.explodeOffsetWire
const encode = (a0, a1, a2, a3, a4) => {
at = 0
if (typeof a0 !== 'number') return false
wF64(a0)
if (typeof a1 !== 'number') return false
wF64(a1)
if (typeof a2 !== 'number') return false
wF64(a2)
if (typeof a3 !== 'number') return false
wF64(a3)
if (typeof a4 !== 'number') return false
wF64(a4)
return true
}
const decode = () => {
let t
t = rDyn()
return t
}
module.exports.explodeOffset = function explodeOffset (a0, a1, a2, a3, a4) {
  try {
    if (arguments.length <= 5 && encode(a0, a1, a2, a3, a4) && wireCall(call)) return decode()
    return json(...arguments)
  } catch (e) {
    throw jsError(e)
  }
}
}

// `evalMotion`: binary wire; the JSON version handles inputs of other shapes.
{
const json = module.exports.evalMotion
const call = native.evalMotionWire
const encode = (a0, a1) => {
at = 0
if (typeof a0 !== 'string') return false
wStr(a0)
if (typeof a1 !== 'number') return false
wF64(a1)
return true
}
const decode = () => {
let t
{
const o0 = {}
const n0 = rU8()
for (let j0 = 0; j0 < n0; j0++) {
switch (rU8()) {
case 0: {
let v0
v0 = rF64()
o0["dAx"] = v0
break
}
case 1: {
let v0
v0 = rF64()
o0["dAy"] = v0
break
}
case 2: {
let v0
v0 = rF64()
o0["dAz"] = v0
break
}
case 3: {
let v0
v0 = rF64()
o0["dEbx"] = v0
break
}
case 4: {
let v0
v0 = rF64()
o0["dEby"] = v0
break
}
case 5: {
let v0
v0 = rF64()
o0["dMForm"] = v0
break
}
case 6: {
let v0
v0 = rF64()
o0["dBrowY"] = v0
break
}
case 7: {
let v0
v0 = rF64()
o0["dEyeL"] = v0
break
}
case 8: {
let v0
v0 = rF64()
o0["dEyeR"] = v0
break
}
case 9: {
let v0
v0 = rF64()
o0["dCheek"] = v0
break
}
case 10: {
let v0
v0 = rF64()
o0["gust"] = v0
break
}
default: {
const k0 = rStr()
o0[k0] = rDyn()
}
}
}
t = o0
}
return t
}
module.exports.evalMotion = function evalMotion (a0, a1) {
  if (illFormed(a0)) throw new TypeError('argument 1 of evalMotion has a lone surrogate, which a Rust String cannot hold')
  try {
    if (arguments.length <= 2 && encode(a0, a1) && wireCall(call)) return decode()
    return json(...arguments)
  } catch (e) {
    throw jsError(e)
  }
}
}

// `getExpressionParams`: binary wire; the JSON version handles inputs of other shapes.
{
const json = module.exports.getExpressionParams
const call = native.getExpressionParamsWire
const encode = (a0) => {
at = 0
if (typeof a0 !== 'string') return false
wStr(a0)
return true
}
const decode = () => {
let t
if (rU8() === 0) t = null
else {
const n0 = rU32()
const o0 = {}
for (let i0 = 0; i0 < n0; i0++) {
const k0 = rStr()
let v0
v0 = rF64()
o0[k0] = v0
}
t = o0
}
return t
}
module.exports.getExpressionParams = function getExpressionParams (a0) {
  if (illFormed(a0)) throw new TypeError('argument 1 of getExpressionParams has a lone surrogate, which a Rust String cannot hold')
  try {
    if (arguments.length <= 1 && encode(a0) && wireCall(call)) return decode()
    return json(...arguments)
  } catch (e) {
    throw jsError(e)
  }
}
}

// `getRoleDefaults`: binary wire; the JSON version handles inputs of other shapes.
{
const json = module.exports.getRoleDefaults
const call = native.getRoleDefaultsWire
const encode = (a0) => {
at = 0
if (typeof a0 !== 'string') return false
wStr(a0)
return true
}
const decode = () => {
let t
{
const o0 = {}
const n0 = rU8()
for (let j0 = 0; j0 < n0; j0++) {
switch (rU8()) {
case 0: {
let v0
v0 = rF64()
o0["gridCols"] = v0
break
}
case 1: {
let v0
v0 = rF64()
o0["gridRows"] = v0
break
}
case 2: {
let v0
v0 = rF64()
o0["depth"] = v0
break
}
case 3: {
let v0
v0 = rDyn()
o0["color"] = v0
break
}
case 4: {
let v0
{
const g1 = rU8()
if (g1 === 0) v0 = undefined
else if (g1 === 2) v0 = null
else {
v0 = rF64()
}
}
o0["springK"] = v0
break
}
case 5: {
let v0
{
const g1 = rU8()
if (g1 === 0) v0 = undefined
else if (g1 === 2) v0 = null
else {
v0 = rF64()
}
}
o0["springC"] = v0
break
}
default: {
const k0 = rStr()
o0[k0] = rDyn()
}
}
}
t = o0
}
return t
}
module.exports.getRoleDefaults = function getRoleDefaults (a0) {
  if (illFormed(a0)) throw new TypeError('argument 1 of getRoleDefaults has a lone surrogate, which a Rust String cannot hold')
  try {
    if (arguments.length <= 1 && encode(a0) && wireCall(call)) return decode()
    return json(...arguments)
  } catch (e) {
    throw jsError(e)
  }
}
}

// `computeView`: binary wire; the JSON version handles inputs of other shapes.
{
const json = module.exports.computeView
const call = native.computeViewWire
const encode = (a0, a1, a2, a3, a4, a5, a6, a7, a8, a9, a10, a11, a12) => {
at = 0
if (typeof a0 !== 'number') return false
wF64(a0)
if (typeof a1 !== 'number') return false
wF64(a1)
if (typeof a2 !== 'number') return false
wF64(a2)
if (typeof a3 !== 'number') return false
wF64(a3)
if (typeof a4 !== 'number') return false
wF64(a4)
if (typeof a5 !== 'number') return false
wF64(a5)
if (typeof a6 !== 'number') return false
wF64(a6)
if (typeof a7 !== 'number') return false
wF64(a7)
if (typeof a8 !== 'number') return false
wF64(a8)
if (typeof a9 !== 'number') return false
wF64(a9)
if (typeof a10 !== 'number') return false
wF64(a10)
if (typeof a11 !== 'number') return false
wF64(a11)
if (typeof a12 !== 'number') return false
wF64(a12)
return true
}
const decode = () => {
let t
{
const o0 = {}
const n0 = rU8()
for (let j0 = 0; j0 < n0; j0++) {
switch (rU8()) {
case 0: {
let v0
v0 = rF64()
o0["base"] = v0
break
}
case 1: {
let v0
v0 = rF64()
o0["ox"] = v0
break
}
case 2: {
let v0
v0 = rF64()
o0["oy"] = v0
break
}
default: {
const k0 = rStr()
o0[k0] = rDyn()
}
}
}
t = o0
}
return t
}
module.exports.computeView = function computeView (a0, a1, a2, a3, a4, a5, a6, a7, a8, a9, a10, a11, a12) {
  try {
    if (arguments.length <= 13 && encode(a0, a1, a2, a3, a4, a5, a6, a7, a8, a9, a10, a11, a12) && wireCall(call)) return decode()
    return json(...arguments)
  } catch (e) {
    throw jsError(e)
  }
}
}

// `viewUniform`: binary wire; the JSON version handles inputs of other shapes.
{
const json = module.exports.viewUniform
const call = native.viewUniformWire
const encode = (a0, a1, a2, a3, a4, a5, a6) => {
at = 0
if (typeof a0 !== 'number') return false
wF64(a0)
if (typeof a1 !== 'number') return false
wF64(a1)
if (typeof a2 !== 'number') return false
wF64(a2)
if (typeof a3 !== 'number') return false
wF64(a3)
if (typeof a4 !== 'number') return false
wF64(a4)
if (typeof a5 !== 'number') return false
wF64(a5)
if (typeof a6 !== 'number') return false
wF64(a6)
return true
}
const decode = () => {
let t
t = rDyn()
return t
}
module.exports.viewUniform = function viewUniform (a0, a1, a2, a3, a4, a5, a6) {
  try {
    if (arguments.length <= 7 && encode(a0, a1, a2, a3, a4, a5, a6) && wireCall(call)) return decode()
    return json(...arguments)
  } catch (e) {
    throw jsError(e)
  }
}
}

// `deformVertex`: binary wire; the JSON version handles inputs of other shapes.
{
const json = module.exports.deformVertex
const call = native.deformVertexWire
const encode = (a0, a1, a2, a3, a4, a5, a6, a7, a8, a9, a10, a11, a12, a13, a14) => {
at = 0
if (typeof a0 !== 'string') return false
wStr(a0)
if (typeof a1 !== 'number') return false
wF64(a1)
if (typeof a2 !== 'number') return false
wF64(a2)
if (a3 === undefined) {
return false
wU8(0)
} else if (a3 === null) {
wU8(2)
} else {
wU8(1)
if (typeof a3 !== 'number') return false
wF64(a3)
}
if (a4 === undefined) {
return false
wU8(0)
} else if (a4 === null) {
wU8(2)
} else {
wU8(1)
if (typeof a4 !== 'number') return false
wF64(a4)
}
if (typeof a5 !== 'number') return false
wF64(a5)
if (typeof a6 !== 'number') return false
wF64(a6)
if (typeof a7 !== 'number') return false
wF64(a7)
if (typeof a8 !== 'number') return false
wF64(a8)
if (typeof a9 !== 'number') return false
wF64(a9)
if (typeof a10 !== 'number') return false
wF64(a10)
if (!wDyn(a11)) return false
if (!wDyn(a12)) return false
if (!wDyn(a13)) return false
if (!wDyn(a14)) return false
return true
}
const decode = () => {
let t
{
const o0 = {}
const n0 = rU8()
for (let j0 = 0; j0 < n0; j0++) {
switch (rU8()) {
case 0: {
let v0
v0 = rF64()
o0["x"] = v0
break
}
case 1: {
let v0
v0 = rF64()
o0["y"] = v0
break
}
case 2: {
let v0
v0 = rF64()
o0["alpha"] = v0
break
}
case 3: {
let v0
v0 = rF64()
o0["mu"] = v0
break
}
case 4: {
let v0
v0 = rF64()
o0["mv"] = v0
break
}
default: {
const k0 = rStr()
o0[k0] = rDyn()
}
}
}
t = o0
}
return t
}
module.exports.deformVertex = function deformVertex (a0, a1, a2, a3, a4, a5, a6, a7, a8, a9, a10, a11, a12, a13, a14) {
  if (illFormed(a0)) throw new TypeError('argument 1 of deformVertex has a lone surrogate, which a Rust String cannot hold')
  try {
    if (arguments.length <= 15 && encode(a0, a1, a2, a3, a4, a5, a6, a7, a8, a9, a10, a11, a12, a13, a14) && wireCall(call)) return decode()
    return json(...arguments)
  } catch (e) {
    throw jsError(e)
  }
}
}
const guards = {

}
const JS_ERRORS = /^(TypeError|RangeError|SyntaxError|ReferenceError|URIError|EvalError): ([\s\S]*)$/
const jsError = e => {
  const message = typeof e?.message === 'string' ? e.message : ''
  const typed = JS_ERRORS.exec(message)
  if (typed) return new globalThis[typed[1]](typed[2])
  if (/Expected$/.test(e?.code)) return Object.assign(new TypeError(message), { code: e.code })
  if (message.startsWith('Rust panic:')) e.code = 'RUST_PANIC'
  return e
}
const illFormed = v => typeof v === 'string' ? !v.isWellFormed() : Array.isArray(v) && v.some(illFormed)
for (const [name, [isAsync, strings]] of Object.entries(guards)) {
  const f = module.exports[name]
  if (typeof f !== 'function') continue
  const check = a => {
    for (const i of strings) {
      if (illFormed(a[i])) throw new TypeError(`argument ${i + 1} of ${name} has a lone surrogate, which a Rust String cannot hold`)
    }
  }
  module.exports[name] = isAsync
    ? { [name]: async function (...a) { check(a); try { return await f(...a) } catch (e) { throw jsError(e) } } }[name]
    : { [name]: function (...a) { check(a); try { return f(...a) } catch (e) { throw jsError(e) } } }[name]
}
