//! JS bindings for `rig_core.mjs`: generated from the signatures in `port.rs` by rust-anything.
//! Regenerate with `rust-anything refresh` after changing them.

use napi_derive::napi;

pub mod js;
pub mod port;
pub mod wire;

#[allow(unused_imports)]
use serde_json::Value;

fn panic_message(payload: &(dyn std::any::Any + Send)) -> String {
    payload
        .downcast_ref::<&str>()
        .map(|s| (*s).to_string())
        .or_else(|| payload.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "unknown panic".into())
}

#[allow(dead_code)]
fn run<T>(f: impl FnOnce() -> Result<T, String>) -> napi::Result<T> {
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)) {
        Ok(result) => result.map_err(napi::Error::from_reason),
        Err(payload) => Err(napi::Error::from_reason(format!(
            "Rust panic: {}",
            panic_message(&*payload)
        ))),
    }
}

/// `clamp`.
#[napi(js_name = "clamp")]
pub fn clamp(v: f64, a: f64, b: f64) -> napi::Result<f64> {
    run(move || {
        let out = port::clamp(v, a, b)?;
        Ok(out)
    })
}

/// `smoothstep`.
#[napi(js_name = "smoothstep")]
pub fn smoothstep(e0: f64, e1: f64, x: f64) -> napi::Result<f64> {
    run(move || {
        let out = port::smoothstep(e0, e1, x)?;
        Ok(out)
    })
}

/// `stepSpring`.
#[napi(js_name = "stepSpring")]
pub fn step_spring(
    x: f64,
    v: f64,
    k: f64,
    c: f64,
    target: f64,
    dt: f64,
    force: f64,
) -> napi::Result<String> {
    run(move || {
        let out = port::step_spring(x, v, k, c, target, dt, force)?;
        crate::js::to_json(&out)
    })
}

/// `bodyXform`.
#[napi(js_name = "bodyXform")]
pub fn body_xform(
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    neck_top: f64,
    bx: f64,
    bz: f64,
    breath_v: f64,
    breath_scale: f64,
    hop_x: f64,
) -> napi::Result<String> {
    run(move || {
        let out = port::body_xform(
            x,
            y,
            width,
            height,
            neck_top,
            bx,
            bz,
            breath_v,
            breath_scale,
            hop_x,
        )?;
        crate::js::to_json(&out)
    })
}

/// `headXform`.
#[napi(js_name = "headXform")]
pub fn head_xform(
    x: f64,
    y: f64,
    depth: f64,
    hang: bool,
    height: f64,
    hc_x: f64,
    hc_y: f64,
    rx: f64,
    ry: f64,
    pv_x: f64,
    pv_y: f64,
    ax: f64,
    ay: f64,
    az: f64,
    head_turn: f64,
    neck_dx: f64,
    neck_dy: f64,
) -> napi::Result<String> {
    run(move || {
        let out = port::head_xform(
            x, y, depth, hang, height, hc_x, hc_y, rx, ry, pv_x, pv_y, ax, ay, az, head_turn,
            neck_dx, neck_dy,
        )?;
        crate::js::to_json(&out)
    })
}

/// `hairSwing`.
#[napi(js_name = "hairSwing")]
pub fn hair_swing(
    x: f64,
    y: f64,
    root: f64,
    len: f64,
    gain: f64,
    sx: f64,
    hair_yx: f64,
    phase: f64,
    t: f64,
    wind: f64,
    hair_swing_tuning: f64,
    hair_setting: f64,
) -> napi::Result<String> {
    run(move || {
        let out = port::hair_swing(
            x,
            y,
            root,
            len,
            gain,
            sx,
            hair_yx,
            phase,
            t,
            wind,
            hair_swing_tuning,
            hair_setting,
        )?;
        crate::js::to_json(&out)
    })
}

/// `blinkXform`.
#[napi(js_name = "blinkXform")]
pub fn blink_xform(
    x: f64,
    y: f64,
    eye_x: f64,
    eye_y: f64,
    eye_w: f64,
    eye_h: f64,
    open: f64,
    blink_f: f64,
) -> napi::Result<String> {
    run(move || {
        let out = port::blink_xform(x, y, eye_x, eye_y, eye_w, eye_h, open, blink_f)?;
        crate::js::to_json(&out)
    })
}

/// `invBlinkXform`.
#[napi(js_name = "invBlinkXform")]
pub fn inv_blink_xform(
    x: f64,
    y: f64,
    eye_x: f64,
    eye_y: f64,
    eye_w: f64,
    eye_h: f64,
    open: f64,
    blink_f: f64,
) -> napi::Result<String> {
    run(move || {
        let out = port::inv_blink_xform(x, y, eye_x, eye_y, eye_w, eye_h, open, blink_f)?;
        crate::js::to_json(&out)
    })
}

/// `eyeAlpha`.
#[napi(js_name = "eyeAlpha")]
pub fn eye_alpha(
    open: f64,
    blink_f: f64,
    has_closed: bool,
    closed_layer: bool,
) -> napi::Result<f64> {
    run(move || {
        let out = port::eye_alpha(open, blink_f, has_closed, closed_layer)?;
        Ok(out)
    })
}

/// `computeIrisGaze`.
#[napi(js_name = "computeIrisGaze")]
pub fn compute_iris_gaze(ebx: f64, eby: f64, eye_w: f64, eye_h: f64) -> napi::Result<String> {
    run(move || {
        let out = port::compute_iris_gaze(ebx, eby, eye_w, eye_h)?;
        crate::js::to_json(&out)
    })
}

/// `explodeOffset`.
#[napi(js_name = "explodeOffset")]
pub fn explode_offset(
    index: f64,
    count: f64,
    width: f64,
    height: f64,
    explode: f64,
) -> napi::Result<String> {
    run(move || {
        let out = port::explode_offset(index, count, width, height, explode)?;
        crate::js::to_json(&out)
    })
}

/// `evalMotion`.
#[napi(js_name = "evalMotion")]
pub fn eval_motion(name: String, u: f64) -> napi::Result<String> {
    run(move || {
        let out = port::eval_motion(name, u)?;
        crate::js::to_json(&out)
    })
}

/// `getExpressionParams`.
#[napi(js_name = "getExpressionParams")]
pub fn get_expression_params(name: String) -> napi::Result<String> {
    run(move || {
        let out = port::get_expression_params(name)?;
        crate::js::to_json(&out)
    })
}

/// `getRoleDefaults`.
#[napi(js_name = "getRoleDefaults")]
pub fn get_role_defaults(role: String) -> napi::Result<String> {
    run(move || {
        let out = port::get_role_defaults(role)?;
        crate::js::to_json(&out)
    })
}

/// `computeView`.
#[napi(js_name = "computeView")]
pub fn compute_view(
    vw: f64,
    vh: f64,
    width: f64,
    height: f64,
    hc_x: f64,
    hc_y: f64,
    inset_l: f64,
    inset_r: f64,
    inset_t: f64,
    zoom: f64,
    pan_x: f64,
    pan_y: f64,
    explode: f64,
) -> napi::Result<String> {
    run(move || {
        let out = port::compute_view(
            vw, vh, width, height, hc_x, hc_y, inset_l, inset_r, inset_t, zoom, pan_x, pan_y,
            explode,
        )?;
        crate::js::to_json(&out)
    })
}

/// `viewUniform`.
#[napi(js_name = "viewUniform")]
pub fn view_uniform(
    base: f64,
    ox: f64,
    oy: f64,
    vw: f64,
    vh: f64,
    dx: f64,
    dy: f64,
) -> napi::Result<String> {
    run(move || {
        let out = port::view_uniform(base, ox, oy, vw, vh, dx, dy)?;
        crate::js::to_json(&out)
    })
}

/// `deformVertex`.
#[napi(js_name = "deformVertex")]
pub fn deform_vertex(
    role: String,
    x: f64,
    y: f64,
    depth: Option<f64>,
    swing: Option<f64>,
    crop_x: f64,
    crop_y: f64,
    crop_w: f64,
    crop_h: f64,
    part_spring_x: f64,
    part_phase: f64,
    model_metrics: String,
    params: String,
    phys: String,
    flags: String,
) -> napi::Result<String> {
    run(move || {
        let model_metrics = crate::js::from_json(&model_metrics)?;
        let params = crate::js::from_json(&params)?;
        let phys = crate::js::from_json(&phys)?;
        let flags = crate::js::from_json(&flags)?;
        let out = port::deform_vertex(
            role,
            x,
            y,
            depth,
            swing,
            crop_x,
            crop_y,
            crop_w,
            crop_h,
            part_spring_x,
            part_phase,
            model_metrics,
            params,
            phys,
            flags,
        )?;
        crate::js::to_json(&out)
    })
}

// ---- the binary wire ------------------------------------------------------------------------

type WireBuffers = (
    napi::bindgen_prelude::Uint8Array,
    napi::bindgen_prelude::Uint8Array,
    napi::bindgen_prelude::Uint32Array,
);

thread_local! {
    static WIRE: std::cell::RefCell<Option<WireBuffers>> = const { std::cell::RefCell::new(None) };
    static PENDING: std::cell::RefCell<Vec<u8>> = const { std::cell::RefCell::new(Vec::new()) };
    static SCRATCH: std::cell::RefCell<Vec<u8>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Registers the argument, result and argument-length buffers `index.cjs` uses.
#[napi(js_name = "rustAnythingWireInit")]
pub fn rust_anything_wire_init(
    input: napi::bindgen_prelude::Uint8Array,
    output: napi::bindgen_prelude::Uint8Array,
    len: napi::bindgen_prelude::Uint32Array,
) {
    WIRE.with(|w| *w.borrow_mut() = Some((input, output, len)));
}

/// Copies a result that did not fit into the (now larger) result buffer.
#[napi(js_name = "rustAnythingWireFlush")]
pub fn rust_anything_wire_flush() -> f64 {
    let bytes = PENDING.with(|p| std::mem::take(&mut *p.borrow_mut()));
    WIRE.with(|w| {
        let mut w = w.borrow_mut();
        let Some((_, output, _)) = w.as_mut() else {
            return -1.0;
        };
        // SAFETY: the call is synchronous; JS does not touch `output` until it returns.
        let out = unsafe { output.as_mut() };
        let n = bytes.len().min(out.len());
        out[..n].copy_from_slice(&bytes[..n]);
        n as f64
    })
}

/// Reads the argument bytes (`wLen[0]` of them), runs `f`, and writes its result; a negative
/// return is the size of a result that did not fit, kept for `rustAnythingWireFlush`.
fn wire_io(
    f: impl FnOnce(&mut wire::Reader, &mut wire::Writer) -> Result<(), String>,
) -> napi::Result<f64> {
    WIRE.with(|cell| {
        let mut guard = cell.borrow_mut();
        let Some((input, output, len)) = guard.as_mut() else {
            return Err(napi::Error::from_reason(
                "rust-anything: the wire buffers are not registered",
            ));
        };
        let len = (len.first().copied().unwrap_or(0) as usize).min(input.len());
        let mut w = wire::Writer(SCRATCH.with(|s| std::mem::take(&mut *s.borrow_mut())));
        w.0.clear();
        let result = run(|| f(&mut wire::Reader::new(&input[..len]), &mut w));
        let keep = |w: wire::Writer| SCRATCH.with(|s| *s.borrow_mut() = w.0);
        match result {
            // A result of another shape than the TS type: JS runs the call through JSON.
            Err(e) if e.reason.starts_with(wire::MISMATCH) => {
                keep(w);
                return Ok(f64::NAN);
            }
            Err(e) => {
                keep(w);
                let mut m = wire::Writer::default();
                m.string16(&e.reason);
                // SAFETY: the call is synchronous; JS does not touch `output` until it returns.
                let out = unsafe { output.as_mut() };
                if m.0.len() > out.len() {
                    return Err(e);
                }
                out[..m.0.len()].copy_from_slice(&m.0);
                return Ok(f64::INFINITY);
            }
            Ok(()) => {}
        }
        // SAFETY: the call is synchronous; JS does not touch `output` until it returns.
        let out = unsafe { output.as_mut() };
        let n = w.0.len();
        if n > out.len() {
            PENDING.with(|p| *p.borrow_mut() = w.0);
            return Ok(-(n as f64));
        }
        out[..n].copy_from_slice(&w.0);
        keep(w);
        Ok(n as f64)
    })
}

/// `clamp` over the binary wire.
#[napi(js_name = "clampWire")]
pub fn clamp_wire() -> napi::Result<f64> {
    wire_io(|r, w| {
        let v: f64 = r.f64()?;
        let a: f64 = r.f64()?;
        let b: f64 = r.f64()?;
        let out = &port::clamp(v, a, b)?;
        w.f64(*out);
        Ok(())
    })
}

/// `smoothstep` over the binary wire.
#[napi(js_name = "smoothstepWire")]
pub fn smoothstep_wire() -> napi::Result<f64> {
    wire_io(|r, w| {
        let e0: f64 = r.f64()?;
        let e1: f64 = r.f64()?;
        let x: f64 = r.f64()?;
        let out = &port::smoothstep(e0, e1, x)?;
        w.f64(*out);
        Ok(())
    })
}

static S_STEP_SPRING_OUT: wire::Schema =
    wire::Schema::Obj(&[("x", wire::Schema::Num), ("v", wire::Schema::Num)]);

/// `stepSpring` over the binary wire.
#[napi(js_name = "stepSpringWire")]
pub fn step_spring_wire() -> napi::Result<f64> {
    wire_io(|r, w| {
        let x: f64 = r.f64()?;
        let v: f64 = r.f64()?;
        let k: f64 = r.f64()?;
        let c: f64 = r.f64()?;
        let target: f64 = r.f64()?;
        let dt: f64 = r.f64()?;
        let force: f64 = r.f64()?;
        let out = &port::step_spring(x, v, k, c, target, dt, force)?;
        wire::write_value(w, out, &S_STEP_SPRING_OUT)?;
        Ok(())
    })
}

static S_BODY_XFORM_OUT: wire::Schema = wire::Schema::Dyn;

/// `bodyXform` over the binary wire.
#[napi(js_name = "bodyXformWire")]
pub fn body_xform_wire() -> napi::Result<f64> {
    wire_io(|r, w| {
        let x: f64 = r.f64()?;
        let y: f64 = r.f64()?;
        let width: f64 = r.f64()?;
        let height: f64 = r.f64()?;
        let neck_top: f64 = r.f64()?;
        let bx: f64 = r.f64()?;
        let bz: f64 = r.f64()?;
        let breath_v: f64 = r.f64()?;
        let breath_scale: f64 = r.f64()?;
        let hop_x: f64 = r.f64()?;
        let out = &port::body_xform(
            x,
            y,
            width,
            height,
            neck_top,
            bx,
            bz,
            breath_v,
            breath_scale,
            hop_x,
        )?;
        wire::write_value(w, out, &S_BODY_XFORM_OUT)?;
        Ok(())
    })
}

static S_HEAD_XFORM_OUT: wire::Schema = wire::Schema::Dyn;

/// `headXform` over the binary wire.
#[napi(js_name = "headXformWire")]
pub fn head_xform_wire() -> napi::Result<f64> {
    wire_io(|r, w| {
        let x: f64 = r.f64()?;
        let y: f64 = r.f64()?;
        let depth: f64 = r.f64()?;
        let hang: bool = r.bool()?;
        let height: f64 = r.f64()?;
        let hc_x: f64 = r.f64()?;
        let hc_y: f64 = r.f64()?;
        let rx: f64 = r.f64()?;
        let ry: f64 = r.f64()?;
        let pv_x: f64 = r.f64()?;
        let pv_y: f64 = r.f64()?;
        let ax: f64 = r.f64()?;
        let ay: f64 = r.f64()?;
        let az: f64 = r.f64()?;
        let head_turn: f64 = r.f64()?;
        let neck_dx: f64 = r.f64()?;
        let neck_dy: f64 = r.f64()?;
        let out = &port::head_xform(
            x, y, depth, hang, height, hc_x, hc_y, rx, ry, pv_x, pv_y, ax, ay, az, head_turn,
            neck_dx, neck_dy,
        )?;
        wire::write_value(w, out, &S_HEAD_XFORM_OUT)?;
        Ok(())
    })
}

static S_HAIR_SWING_OUT: wire::Schema = wire::Schema::Dyn;

/// `hairSwing` over the binary wire.
#[napi(js_name = "hairSwingWire")]
pub fn hair_swing_wire() -> napi::Result<f64> {
    wire_io(|r, w| {
        let x: f64 = r.f64()?;
        let y: f64 = r.f64()?;
        let root: f64 = r.f64()?;
        let len: f64 = r.f64()?;
        let gain: f64 = r.f64()?;
        let sx: f64 = r.f64()?;
        let hair_yx: f64 = r.f64()?;
        let phase: f64 = r.f64()?;
        let t: f64 = r.f64()?;
        let wind: f64 = r.f64()?;
        let hair_swing_tuning: f64 = r.f64()?;
        let hair_setting: f64 = r.f64()?;
        let out = &port::hair_swing(
            x,
            y,
            root,
            len,
            gain,
            sx,
            hair_yx,
            phase,
            t,
            wind,
            hair_swing_tuning,
            hair_setting,
        )?;
        wire::write_value(w, out, &S_HAIR_SWING_OUT)?;
        Ok(())
    })
}

static S_BLINK_XFORM_OUT: wire::Schema = wire::Schema::Dyn;

/// `blinkXform` over the binary wire.
#[napi(js_name = "blinkXformWire")]
pub fn blink_xform_wire() -> napi::Result<f64> {
    wire_io(|r, w| {
        let x: f64 = r.f64()?;
        let y: f64 = r.f64()?;
        let eye_x: f64 = r.f64()?;
        let eye_y: f64 = r.f64()?;
        let eye_w: f64 = r.f64()?;
        let eye_h: f64 = r.f64()?;
        let open: f64 = r.f64()?;
        let blink_f: f64 = r.f64()?;
        let out = &port::blink_xform(x, y, eye_x, eye_y, eye_w, eye_h, open, blink_f)?;
        wire::write_value(w, out, &S_BLINK_XFORM_OUT)?;
        Ok(())
    })
}

static S_INV_BLINK_XFORM_OUT: wire::Schema = wire::Schema::Dyn;

/// `invBlinkXform` over the binary wire.
#[napi(js_name = "invBlinkXformWire")]
pub fn inv_blink_xform_wire() -> napi::Result<f64> {
    wire_io(|r, w| {
        let x: f64 = r.f64()?;
        let y: f64 = r.f64()?;
        let eye_x: f64 = r.f64()?;
        let eye_y: f64 = r.f64()?;
        let eye_w: f64 = r.f64()?;
        let eye_h: f64 = r.f64()?;
        let open: f64 = r.f64()?;
        let blink_f: f64 = r.f64()?;
        let out = &port::inv_blink_xform(x, y, eye_x, eye_y, eye_w, eye_h, open, blink_f)?;
        wire::write_value(w, out, &S_INV_BLINK_XFORM_OUT)?;
        Ok(())
    })
}

/// `eyeAlpha` over the binary wire.
#[napi(js_name = "eyeAlphaWire")]
pub fn eye_alpha_wire() -> napi::Result<f64> {
    wire_io(|r, w| {
        let open: f64 = r.f64()?;
        let blink_f: f64 = r.f64()?;
        let has_closed: bool = r.bool()?;
        let closed_layer: bool = r.bool()?;
        let out = &port::eye_alpha(open, blink_f, has_closed, closed_layer)?;
        w.f64(*out);
        Ok(())
    })
}

static S_COMPUTE_IRIS_GAZE_OUT: wire::Schema = wire::Schema::Dyn;

/// `computeIrisGaze` over the binary wire.
#[napi(js_name = "computeIrisGazeWire")]
pub fn compute_iris_gaze_wire() -> napi::Result<f64> {
    wire_io(|r, w| {
        let ebx: f64 = r.f64()?;
        let eby: f64 = r.f64()?;
        let eye_w: f64 = r.f64()?;
        let eye_h: f64 = r.f64()?;
        let out = &port::compute_iris_gaze(ebx, eby, eye_w, eye_h)?;
        wire::write_value(w, out, &S_COMPUTE_IRIS_GAZE_OUT)?;
        Ok(())
    })
}

static S_EXPLODE_OFFSET_OUT: wire::Schema = wire::Schema::Dyn;

/// `explodeOffset` over the binary wire.
#[napi(js_name = "explodeOffsetWire")]
pub fn explode_offset_wire() -> napi::Result<f64> {
    wire_io(|r, w| {
        let index: f64 = r.f64()?;
        let count: f64 = r.f64()?;
        let width: f64 = r.f64()?;
        let height: f64 = r.f64()?;
        let explode: f64 = r.f64()?;
        let out = &port::explode_offset(index, count, width, height, explode)?;
        wire::write_value(w, out, &S_EXPLODE_OFFSET_OUT)?;
        Ok(())
    })
}

static S_EVAL_MOTION_OUT: wire::Schema = wire::Schema::Obj(&[
    ("dAx", wire::Schema::Num),
    ("dAy", wire::Schema::Num),
    ("dAz", wire::Schema::Num),
    ("dEbx", wire::Schema::Num),
    ("dEby", wire::Schema::Num),
    ("dMForm", wire::Schema::Num),
    ("dBrowY", wire::Schema::Num),
    ("dEyeL", wire::Schema::Num),
    ("dEyeR", wire::Schema::Num),
    ("dCheek", wire::Schema::Num),
    ("gust", wire::Schema::Num),
]);

/// `evalMotion` over the binary wire.
#[napi(js_name = "evalMotionWire")]
pub fn eval_motion_wire() -> napi::Result<f64> {
    wire_io(|r, w| {
        let name: String = r.string16()?;
        let u: f64 = r.f64()?;
        let out = &port::eval_motion(name, u)?;
        wire::write_value(w, out, &S_EVAL_MOTION_OUT)?;
        Ok(())
    })
}

static S_GET_EXPRESSION_PARAMS_OUT: wire::Schema = wire::Schema::Map16(&wire::Schema::Num);

/// `getExpressionParams` over the binary wire.
#[napi(js_name = "getExpressionParamsWire")]
pub fn get_expression_params_wire() -> napi::Result<f64> {
    wire_io(|r, w| {
        let name: String = r.string16()?;
        let out = &port::get_expression_params(name)?;
        wire::write_value(w, out, &S_GET_EXPRESSION_PARAMS_OUT)?;
        Ok(())
    })
}

static S_GET_ROLE_DEFAULTS_OUT: wire::Schema = wire::Schema::Obj(&[
    ("gridCols", wire::Schema::Num),
    ("gridRows", wire::Schema::Num),
    ("depth", wire::Schema::Num),
    ("color", wire::Schema::Dyn),
    ("springK", wire::Schema::OptJs(&wire::Schema::Num)),
    ("springC", wire::Schema::OptJs(&wire::Schema::Num)),
]);

/// `getRoleDefaults` over the binary wire.
#[napi(js_name = "getRoleDefaultsWire")]
pub fn get_role_defaults_wire() -> napi::Result<f64> {
    wire_io(|r, w| {
        let role: String = r.string16()?;
        let out = &port::get_role_defaults(role)?;
        wire::write_value(w, out, &S_GET_ROLE_DEFAULTS_OUT)?;
        Ok(())
    })
}

static S_COMPUTE_VIEW_OUT: wire::Schema = wire::Schema::Obj(&[
    ("base", wire::Schema::Num),
    ("ox", wire::Schema::Num),
    ("oy", wire::Schema::Num),
]);

/// `computeView` over the binary wire.
#[napi(js_name = "computeViewWire")]
pub fn compute_view_wire() -> napi::Result<f64> {
    wire_io(|r, w| {
        let vw: f64 = r.f64()?;
        let vh: f64 = r.f64()?;
        let width: f64 = r.f64()?;
        let height: f64 = r.f64()?;
        let hc_x: f64 = r.f64()?;
        let hc_y: f64 = r.f64()?;
        let inset_l: f64 = r.f64()?;
        let inset_r: f64 = r.f64()?;
        let inset_t: f64 = r.f64()?;
        let zoom: f64 = r.f64()?;
        let pan_x: f64 = r.f64()?;
        let pan_y: f64 = r.f64()?;
        let explode: f64 = r.f64()?;
        let out = &port::compute_view(
            vw, vh, width, height, hc_x, hc_y, inset_l, inset_r, inset_t, zoom, pan_x, pan_y,
            explode,
        )?;
        wire::write_value(w, out, &S_COMPUTE_VIEW_OUT)?;
        Ok(())
    })
}

static S_VIEW_UNIFORM_OUT: wire::Schema = wire::Schema::Dyn;

/// `viewUniform` over the binary wire.
#[napi(js_name = "viewUniformWire")]
pub fn view_uniform_wire() -> napi::Result<f64> {
    wire_io(|r, w| {
        let base: f64 = r.f64()?;
        let ox: f64 = r.f64()?;
        let oy: f64 = r.f64()?;
        let vw: f64 = r.f64()?;
        let vh: f64 = r.f64()?;
        let dx: f64 = r.f64()?;
        let dy: f64 = r.f64()?;
        let out = &port::view_uniform(base, ox, oy, vw, vh, dx, dy)?;
        wire::write_value(w, out, &S_VIEW_UNIFORM_OUT)?;
        Ok(())
    })
}

static S_DEFORM_VERTEX_11: wire::Schema = wire::Schema::Dyn;
static S_DEFORM_VERTEX_12: wire::Schema = wire::Schema::Dyn;
static S_DEFORM_VERTEX_13: wire::Schema = wire::Schema::Dyn;
static S_DEFORM_VERTEX_14: wire::Schema = wire::Schema::Dyn;
static S_DEFORM_VERTEX_OUT: wire::Schema = wire::Schema::Obj(&[
    ("x", wire::Schema::Num),
    ("y", wire::Schema::Num),
    ("alpha", wire::Schema::Num),
    ("mu", wire::Schema::Num),
    ("mv", wire::Schema::Num),
]);

/// `deformVertex` over the binary wire.
#[napi(js_name = "deformVertexWire")]
pub fn deform_vertex_wire() -> napi::Result<f64> {
    wire_io(|r, w| {
        let role: String = r.string16()?;
        let x: f64 = r.f64()?;
        let y: f64 = r.f64()?;
        let depth: Option<f64> = r.opt_js(|r| r.f64())?;
        let swing: Option<f64> = r.opt_js(|r| r.f64())?;
        let crop_x: f64 = r.f64()?;
        let crop_y: f64 = r.f64()?;
        let crop_w: f64 = r.f64()?;
        let crop_h: f64 = r.f64()?;
        let part_spring_x: f64 = r.f64()?;
        let part_phase: f64 = r.f64()?;
        let model_metrics: serde_json::Value = wire::read_value(r, &S_DEFORM_VERTEX_11)?;
        let params: serde_json::Value = wire::read_value(r, &S_DEFORM_VERTEX_12)?;
        let phys: serde_json::Value = wire::read_value(r, &S_DEFORM_VERTEX_13)?;
        let flags: serde_json::Value = wire::read_value(r, &S_DEFORM_VERTEX_14)?;
        let out = &port::deform_vertex(
            role,
            x,
            y,
            depth,
            swing,
            crop_x,
            crop_y,
            crop_w,
            crop_h,
            part_spring_x,
            part_phase,
            model_metrics,
            params,
            phys,
            flags,
        )?;
        wire::write_value(w, out, &S_DEFORM_VERTEX_OUT)?;
        Ok(())
    })
}
