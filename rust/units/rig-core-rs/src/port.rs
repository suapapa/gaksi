//! The Rust port of `rig_core.mjs`.
//!
//! Pure, deterministic Live2D-style rig math matching `ref/rig-js/rig_core.mjs`.

#![forbid(unsafe_code)]

use serde_json::{Map, Value};

use crate::js;

fn js_sign(v: f64) -> f64 {
    if v > 0.0 {
        1.0
    } else if v < 0.0 {
        -1.0
    } else {
        v
    }
}

fn js_max(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else if a > b || (a == 0.0 && b == 0.0 && b.is_sign_negative()) {
        a
    } else {
        b
    }
}

fn js_min(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else if a < b || (a == 0.0 && b == 0.0 && a.is_sign_negative()) {
        a
    } else {
        b
    }
}

fn role_grid(role: &str) -> (f64, f64) {
    match role {
        "body" => (28.0, 36.0),
        "back_hair" => (26.0, 32.0),
        "front_hair" => (28.0, 28.0),
        "head_base" => (24.0, 24.0),
        "eye_white" => (24.0, 8.0),
        "iris" => (20.0, 10.0),
        "eyes_closed" => (16.0, 6.0),
        "brows" => (16.0, 4.0),
        "mouth_closed" => (12.0, 4.0),
        "mouth_open" => (12.0, 10.0),
        "nose" => (6.0, 6.0),
        "hair_tail" => (10.0, 30.0),
        "side_lock" => (12.0, 34.0),
        "accessory_head" => (12.0, 12.0),
        "accessory_body" => (14.0, 20.0),
        "arm" => (12.0, 28.0),
        _ => (12.0, 12.0),
    }
}

fn role_depth(role: &str) -> Option<f64> {
    match role {
        "back_hair" => Some(-0.5),
        "head_base" => Some(0.0),
        "eye_white" => Some(0.55),
        "iris" => Some(0.55),
        "eyes_closed" => Some(0.55),
        "brows" => Some(0.58),
        "mouth_closed" => Some(0.5),
        "mouth_open" => Some(0.5),
        "nose" => Some(0.62),
        "front_hair" => Some(0.35),
        "hair_tail" => Some(-0.25),
        "side_lock" => Some(0.3),
        "accessory_head" => Some(0.25),
        _ => None,
    }
}

fn role_color(role: &str) -> [f64; 3] {
    match role {
        "back_hair" => [0.55, 0.45, 1.0],
        "body" => [0.3, 0.7, 1.0],
        "head_base" => [1.0, 0.7, 0.5],
        "eye_white" => [0.4, 1.0, 0.9],
        "iris" => [0.2, 0.9, 0.6],
        "eyes_closed" => [0.6, 1.0, 0.4],
        "brows" => [1.0, 0.85, 0.3],
        "mouth_closed" => [1.0, 0.4, 0.5],
        "mouth_open" => [1.0, 0.3, 0.3],
        "nose" => [1.0, 0.55, 0.35],
        "front_hair" => [0.8, 0.5, 1.0],
        "hair_tail" => [0.7, 0.6, 1.0],
        "side_lock" => [0.95, 0.55, 1.0],
        "accessory_head" => [1.0, 0.6, 0.9],
        "accessory_body" => [0.5, 0.8, 0.8],
        "arm" => [0.35, 0.85, 0.95],
        _ => [1.0, 1.0, 1.0],
    }
}

fn role_spring(role: &str) -> Option<(f64, f64)> {
    match role {
        "back_hair" => Some((30.0, 4.2)),
        "front_hair" => Some((46.0, 5.5)),
        "side_lock" => Some((32.0, 4.0)),
        "hair_tail" => Some((24.0, 3.4)),
        "accessory_head" => Some((64.0, 5.2)),
        "accessory_body" => Some((38.0, 4.6)),
        "arm" => Some((20.0, 4.4)),
        _ => None,
    }
}

fn clamp_raw(v: f64, a: f64, b: f64) -> f64 {
    if v < a {
        a
    } else if v > b {
        b
    } else {
        v
    }
}

fn smoothstep_raw(e0: f64, e1: f64, x: f64) -> f64 {
    let t = clamp_raw((x - e0) / (e1 - e0), 0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[expect(
    clippy::too_many_arguments,
    reason = "matches rig_core.mjs bodyXform signature"
)]
fn body_xform_raw(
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
) -> [f64; 2] {
    let t = clamp_raw((height - y) / js_max(1.0, height - neck_top), 0.0, 1.0);
    let mut big_x = x + bx * width * 0.014 * t * t + bz * width * 0.01 * t;
    let big_y = y - breath_v * height * 0.0045 * t * breath_scale;
    let dx = big_x - width / 2.0;
    big_x = width / 2.0
        + dx * (1.0
            + breath_v * 0.0035 * t * breath_scale
            + bz * 0.035 * t * js_sign(dx) * js_min(1.0, dx.abs() / (width * 0.12)));
    [big_x, big_y + hop_x]
}

#[expect(
    clippy::too_many_arguments,
    reason = "matches rig_core.mjs headXform signature"
)]
fn head_xform_raw(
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
) -> [f64; 2] {
    let u = (x - hc_x) / rx;
    let v = (y - hc_y) / ry;
    let bulge = 1.0 / (1.0 + 0.45 * (u * u + v * v));
    let big_x = x + ax * rx * (0.1 + 0.2 * depth) * bulge * head_turn;
    let big_y = y - ay * ry * (0.07 + 0.13 * depth) * bulge * head_turn;
    let g = if hang {
        1.0 - 0.85 * clamp_raw((y - (pv_y - ry * 0.6)) / (height * 0.22), 0.0, 1.0)
    } else {
        1.0
    };
    let a = (az * std::f64::consts::PI * g) / 180.0;
    let dx = big_x - pv_x;
    let dy = big_y - pv_y;
    let c = a.cos();
    let s = a.sin();
    [
        pv_x + dx * c - dy * s + neck_dx,
        pv_y + dx * s + dy * c + neck_dy,
    ]
}

#[expect(
    clippy::too_many_arguments,
    reason = "matches rig_core.mjs hairSwing signature"
)]
fn hair_swing_raw(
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
) -> [f64; 2] {
    let w = clamp_raw((y - root) / js_max(1.0, len), 0.0, 1.0).powf(1.4);
    let wave = (t * (1.7 + wind * 3.2) + y * (0.012 + wind * 0.01) + phase).sin()
        * (0.03 + wind * 0.07)
        * w;
    [
        x + (sx + wave) * w * len * 0.2 * gain * hair_swing_tuning * hair_setting,
        y - sx.abs() * w * len * 0.02 * hair_setting + hair_yx * w * len * 0.04,
    ]
}

#[expect(
    clippy::too_many_arguments,
    reason = "matches rig_core.mjs blinkXform signature"
)]
fn blink_xform_raw(
    x: f64,
    y: f64,
    eye_x: f64,
    eye_y: f64,
    eye_w: f64,
    eye_h: f64,
    open: f64,
    blink_f: f64,
) -> [f64; 2] {
    let op = open * blink_f;
    let lid = eye_y + eye_h * 0.62;
    let f = 0.06 + 0.94 * clamp_raw(op, 0.0, 1.0);
    let mut big_x = x;
    let mut big_y = lid + (y - lid) * f;
    if op > 1.0 {
        let cx = eye_x + eye_w / 2.0;
        let cy = eye_y + eye_h / 2.0;
        let s = 1.0 + (op - 1.0) * 0.5;
        big_x = cx + (big_x - cx) * s;
        big_y = cy + (big_y - cy) * s;
    }
    [big_x, big_y]
}

#[expect(
    clippy::too_many_arguments,
    reason = "matches rig_core.mjs invBlinkXform signature"
)]
fn inv_blink_xform_raw(
    x: f64,
    y: f64,
    eye_x: f64,
    eye_y: f64,
    eye_w: f64,
    eye_h: f64,
    open: f64,
    blink_f: f64,
) -> [f64; 2] {
    let op = open * blink_f;
    let lid = eye_y + eye_h * 0.62;
    let f = 0.06 + 0.94 * clamp_raw(op, 0.0, 1.0);
    let mut big_x = x;
    let mut big_y = y;
    if op > 1.0 {
        let cx = eye_x + eye_w / 2.0;
        let cy = eye_y + eye_h / 2.0;
        let s = 1.0 + (op - 1.0) * 0.5;
        big_x = cx + (big_x - cx) / s;
        big_y = cy + (big_y - cy) / s;
    }
    [big_x, lid + (big_y - lid) / f]
}

fn eye_alpha_raw(open: f64, blink_f: f64, has_closed: bool, closed_layer: bool) -> f64 {
    let op = open * blink_f;
    if !has_closed {
        return if closed_layer { 0.0 } else { 1.0 };
    }
    if closed_layer {
        1.0 - smoothstep_raw(0.08, 0.2, op)
    } else {
        smoothstep_raw(0.06, 0.18, op)
    }
}

fn compute_iris_gaze_raw(ebx: f64, eby: f64, eye_w: f64, eye_h: f64) -> [f64; 2] {
    let g_len = ebx.hypot(eby);
    let g_scale = if g_len > 1.0 { 1.0 / g_len } else { 1.0 };
    let gx = ebx * g_scale * eye_w * 0.18;
    let gy = -eby * g_scale * eye_h * 0.18;
    [gx, gy]
}

fn prop(obj: &Value, key: &str) -> Result<Value, String> {
    if obj.is_null() || js::is_undefined(obj) {
        return Err(format!(
            "TypeError: Cannot read properties of null (reading '{key}')"
        ));
    }
    match obj {
        Value::Object(map) => Ok(map.get(key).cloned().unwrap_or_else(js::undefined)),
        _ => Ok(js::undefined()),
    }
}

fn js_to_number(v: &Value) -> f64 {
    if let Some(n) = js::as_number(v) {
        return n;
    }
    match v {
        Value::Null => 0.0,
        Value::Bool(b) => {
            if *b {
                1.0
            } else {
                0.0
            }
        }
        Value::String(s) => {
            let trimmed = s.trim();
            if trimmed.is_empty() {
                0.0
            } else {
                trimmed.parse::<f64>().unwrap_or(f64::NAN)
            }
        }
        Value::Array(items) => {
            if items.is_empty() {
                0.0
            } else if items.len() == 1 {
                js_to_number(&items[0])
            } else {
                f64::NAN
            }
        }
        _ => f64::NAN,
    }
}

fn js_truthy(v: &Value) -> bool {
    if js::is_undefined(v) {
        return false;
    }
    if let Some(n) = js::as_number(v) {
        return n != 0.0 && !n.is_nan();
    }
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::String(s) => !s.is_empty(),
        Value::Array(_) | Value::Object(_) => true,
        Value::Number(_) => false,
    }
}

fn prop_num(obj: &Value, key: &str) -> Result<f64, String> {
    Ok(js_to_number(&prop(obj, key)?))
}

fn prop_bool(obj: &Value, key: &str) -> Result<bool, String> {
    Ok(js_truthy(&prop(obj, key)?))
}

fn pair_value(pair: [f64; 2]) -> Value {
    Value::Array(vec![js::number(pair[0]), js::number(pair[1])])
}

/// Port of `clamp` (`rig_core.mjs:94`).
pub fn clamp(v: f64, a: f64, b: f64) -> Result<f64, String> {
    Ok(clamp_raw(v, a, b))
}

/// Port of `smoothstep` (`rig_core.mjs:98`).
pub fn smoothstep(e0: f64, e1: f64, x: f64) -> Result<f64, String> {
    Ok(smoothstep_raw(e0, e1, x))
}

/// Port of `stepSpring` (`rig_core.mjs:103`).
pub fn step_spring(
    x: f64,
    v: f64,
    k: f64,
    c: f64,
    target: f64,
    dt: f64,
    force: f64,
) -> Result<Value, String> {
    let a = -k * (x - target) - c * v + force;
    let nv = v + a * dt;
    let nx = x + nv * dt;
    let mut map = Map::new();
    map.insert("x".to_owned(), js::number(nx));
    map.insert("v".to_owned(), js::number(nv));
    Ok(Value::Object(map))
}

/// Port of `bodyXform` (`rig_core.mjs:110`).
#[expect(
    clippy::too_many_arguments,
    reason = "matches rig_core.mjs bodyXform signature"
)]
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
) -> Result<Value, String> {
    Ok(pair_value(body_xform_raw(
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
    )))
}

/// Port of `headXform` (`rig_core.mjs:124`).
#[expect(
    clippy::too_many_arguments,
    reason = "matches rig_core.mjs headXform signature"
)]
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
) -> Result<Value, String> {
    Ok(pair_value(head_xform_raw(
        x, y, depth, hang, height, hc_x, hc_y, rx, ry, pv_x, pv_y, ax, ay, az, head_turn, neck_dx,
        neck_dy,
    )))
}

/// Port of `hairSwing` (`rig_core.mjs:157`).
#[expect(
    clippy::too_many_arguments,
    reason = "matches rig_core.mjs hairSwing signature"
)]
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
) -> Result<Value, String> {
    Ok(pair_value(hair_swing_raw(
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
    )))
}

/// Port of `blinkXform` (`rig_core.mjs:182`).
#[expect(
    clippy::too_many_arguments,
    reason = "matches rig_core.mjs blinkXform signature"
)]
pub fn blink_xform(
    x: f64,
    y: f64,
    eye_x: f64,
    eye_y: f64,
    eye_w: f64,
    eye_h: f64,
    open: f64,
    blink_f: f64,
) -> Result<Value, String> {
    Ok(pair_value(blink_xform_raw(
        x, y, eye_x, eye_y, eye_w, eye_h, open, blink_f,
    )))
}

/// Port of `invBlinkXform` (`rig_core.mjs:198`).
#[expect(
    clippy::too_many_arguments,
    reason = "matches rig_core.mjs invBlinkXform signature"
)]
pub fn inv_blink_xform(
    x: f64,
    y: f64,
    eye_x: f64,
    eye_y: f64,
    eye_w: f64,
    eye_h: f64,
    open: f64,
    blink_f: f64,
) -> Result<Value, String> {
    Ok(pair_value(inv_blink_xform_raw(
        x, y, eye_x, eye_y, eye_w, eye_h, open, blink_f,
    )))
}

/// Port of `eyeAlpha` (`rig_core.mjs:214`).
pub fn eye_alpha(
    open: f64,
    blink_f: f64,
    has_closed: bool,
    closed_layer: bool,
) -> Result<f64, String> {
    Ok(eye_alpha_raw(open, blink_f, has_closed, closed_layer))
}

/// Port of `computeIrisGaze` (`rig_core.mjs:220`).
pub fn compute_iris_gaze(ebx: f64, eby: f64, eye_w: f64, eye_h: f64) -> Result<Value, String> {
    Ok(pair_value(compute_iris_gaze_raw(ebx, eby, eye_w, eye_h)))
}

/// Port of `explodeOffset` (`rig_core.mjs:228`).
pub fn explode_offset(
    index: f64,
    count: f64,
    width: f64,
    height: f64,
    explode: f64,
) -> Result<Value, String> {
    let k = index - (count - 1.0) / 2.0;
    let f = js_min(1.0, 11.0 / count);
    Ok(pair_value([
        k * width * 0.17 * f * explode,
        -k * height * 0.075 * f * explode,
    ]))
}

/// Port of `evalMotion` (`rig_core.mjs:234`).
pub fn eval_motion(name: String, u: f64) -> Result<Value, String> {
    let mut d_ax = 0.0;
    let mut d_ay = 0.0;
    let mut d_az = 0.0;
    let mut d_ebx = 0.0;
    let mut d_eby = 0.0;
    let mut d_m_form = 0.0;
    let mut d_brow_y = 0.0;
    let mut d_eye_l = 0.0;
    let mut d_eye_r = 0.0;
    let mut d_cheek = 0.0;
    let mut gust = 0.0;

    match name.as_str() {
        "nod" => {
            let e = js_max(0.0, (u * std::f64::consts::PI * 4.0).sin()) * (1.0 - u * 0.45);
            d_ay = -0.6 * e;
            d_eby = -0.25 * e;
            d_m_form = 0.3 * e;
        }
        "tilt" => {
            let e = (std::f64::consts::PI * u).sin().powf(0.7);
            d_az = 13.0 * e;
            d_ax = 0.12 * e;
            d_ebx = 0.3 * e;
            d_m_form = 0.35 * e;
            d_brow_y = 0.25 * e;
        }
        "breeze" => {
            let e = (std::f64::consts::PI * u).sin().powf(0.8);
            gust = 1.25 * e;
            d_az = 2.5 * e;
            d_eye_l = -0.12 * e;
            d_eye_r = -0.12 * e;
            d_m_form = 0.4 * e;
        }
        "hop" => {
            let e = (std::f64::consts::PI * u).sin();
            d_m_form = 0.8 * e;
            d_cheek = 0.3 * e;
        }
        _ => {}
    }

    let mut map = Map::new();
    map.insert("dAx".to_owned(), js::number(d_ax));
    map.insert("dAy".to_owned(), js::number(d_ay));
    map.insert("dAz".to_owned(), js::number(d_az));
    map.insert("dEbx".to_owned(), js::number(d_ebx));
    map.insert("dEby".to_owned(), js::number(d_eby));
    map.insert("dMForm".to_owned(), js::number(d_m_form));
    map.insert("dBrowY".to_owned(), js::number(d_brow_y));
    map.insert("dEyeL".to_owned(), js::number(d_eye_l));
    map.insert("dEyeR".to_owned(), js::number(d_eye_r));
    map.insert("dCheek".to_owned(), js::number(d_cheek));
    map.insert("gust".to_owned(), js::number(gust));
    Ok(Value::Object(map))
}

/// Port of `getExpressionParams` (`rig_core.mjs:275`).
pub fn get_expression_params(name: String) -> Result<Value, String> {
    let mut map = Map::new();
    let entries: &[(&str, f64)] = match name.as_str() {
        "smile" => &[
            ("eyeL", 0.0),
            ("eyeR", 0.0),
            ("mForm", 1.0),
            ("cheek", 0.55),
            ("browY", 0.25),
        ],
        "tsun" => &[
            ("browA", 0.55),
            ("browY", -0.25),
            ("mForm", -0.55),
            ("ebx", 0.8),
            ("eby", -0.15),
            ("cheek", 0.5),
            ("az", -5.0),
            ("ax", 0.32),
            ("eyeL", 0.82),
            ("eyeR", 0.82),
        ],
        "wink" => &[
            ("eyeL", 1.0),
            ("eyeR", 0.0),
            ("mForm", 0.7),
            ("browY", 0.15),
            ("az", 6.0),
        ],
        "surprised" => &[
            ("eyeL", 1.18),
            ("eyeR", 1.18),
            ("browY", 1.0),
            ("mOpen", 0.55),
            ("mForm", -0.1),
        ],
        "sleepy" => &[
            ("eyeL", 0.32),
            ("eyeR", 0.32),
            ("browY", -0.35),
            ("mForm", 0.0),
            ("az", -8.0),
            ("ay", -0.2),
        ],
        "angry" => &[
            ("browA", 1.0),
            ("browY", -0.55),
            ("mForm", -0.8),
            ("eyeL", 0.85),
            ("eyeR", 0.85),
        ],
        "shy" => &[
            ("cheek", 1.0),
            ("eby", -0.6),
            ("ebx", 0.55),
            ("ay", -0.35),
            ("mForm", 0.35),
            ("az", 5.0),
        ],
        _ => &[],
    };
    for &(k, v) in entries {
        map.insert(k.to_owned(), js::number(v));
    }
    Ok(Value::Object(map))
}

/// Port of `getRoleDefaults` (`rig_core.mjs:280`).
pub fn get_role_defaults(role: String) -> Result<Value, String> {
    let (grid_cols, grid_rows) = role_grid(&role);
    let depth = role_depth(&role).unwrap_or(0.0);
    let color = role_color(&role);
    let spring = role_spring(&role);

    let mut map = Map::new();
    map.insert("gridCols".to_owned(), js::number(grid_cols));
    map.insert("gridRows".to_owned(), js::number(grid_rows));
    map.insert("depth".to_owned(), js::number(depth));
    map.insert(
        "color".to_owned(),
        Value::Array(color.into_iter().map(js::number).collect()),
    );
    match spring {
        Some((k, c)) => {
            map.insert("springK".to_owned(), js::number(k));
            map.insert("springC".to_owned(), js::number(c));
        }
        None => {
            map.insert("springK".to_owned(), Value::Null);
            map.insert("springC".to_owned(), Value::Null);
        }
    }
    Ok(Value::Object(map))
}

/// Port of `computeView` (`rig_core.mjs:295`).
#[expect(
    clippy::too_many_arguments,
    reason = "matches rig_core.mjs computeView signature"
)]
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
) -> Result<Value, String> {
    let ex = 1.0 - 0.56 * explode;
    let (base, ox, oy) = if vw / vh < 0.8 {
        let base = (vw / width) * 1.7 * zoom * ex;
        let ox = vw / 2.0 - hc_x * base + pan_x;
        let oy = vh * (0.36 + 0.14 * explode) - hc_y * base + pan_y;
        (base, ox, oy)
    } else {
        let aw = js_max(200.0, vw - inset_l - inset_r);
        let ah = vh - inset_t;
        let fit = js_min(aw / width, ah / height);
        let base = fit * zoom * ex;
        let ox = inset_l + aw / 2.0 - (width / 2.0) * base + pan_x;
        let oy = vh - height * base + pan_y - (ah - height * base) * 0.5 * explode;
        (base, ox, oy)
    };
    let mut map = Map::new();
    map.insert("base".to_owned(), js::number(base));
    map.insert("ox".to_owned(), js::number(ox));
    map.insert("oy".to_owned(), js::number(oy));
    Ok(Value::Object(map))
}

/// Port of `viewUniform` (`rig_core.mjs:326`).
pub fn view_uniform(
    base: f64,
    ox: f64,
    oy: f64,
    vw: f64,
    vh: f64,
    dx: f64,
    dy: f64,
) -> Result<Value, String> {
    let sx = (2.0 * base) / vw;
    let sy = (-2.0 * base) / vh;
    Ok(Value::Array(vec![
        js::number(sx),
        js::number(sy),
        js::number(((ox + dx * base) * 2.0) / vw - 1.0),
        js::number(1.0 - ((oy + dy * base) * 2.0) / vh),
    ]))
}

/// Port of `deformVertex` (`rig_core.mjs:332`).
#[expect(
    clippy::too_many_arguments,
    reason = "matches rig_core.mjs deformVertex signature"
)]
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
    model_metrics: Value,
    params: Value,
    phys: Value,
    flags: Value,
) -> Result<Value, String> {
    let iris_has_eye_white = if role == "iris" {
        prop_bool(&flags, "hasEyeWhite")?
    } else {
        false
    };
    let eff_depth = if role == "iris" && iris_has_eye_white {
        prop_num(&model_metrics, "eyeWhiteDepth")?
    } else if let Some(d) = depth {
        d
    } else {
        role_depth(&role).unwrap_or(0.0)
    };

    let breath_scale =
        prop_num(&model_metrics, "breathTuning")? * prop_num(&phys, "breathSetting")?;
    let mut vx = x;
    let mut vy = y;
    let mut alpha = 1.0;
    let mut mu = 0.0;
    let mut mv = 0.0;

    let make_out = |ox: f64, oy: f64, oa: f64, omu: f64, omv: f64| -> Value {
        let mut map = Map::new();
        map.insert("x".to_owned(), js::number(ox));
        map.insert("y".to_owned(), js::number(oy));
        map.insert("alpha".to_owned(), js::number(oa));
        map.insert("mu".to_owned(), js::number(omu));
        map.insert("mv".to_owned(), js::number(omv));
        Value::Object(map)
    };

    match role.as_str() {
        "body" => {
            let [bx, by] = body_xform_raw(
                vx,
                vy,
                prop_num(&model_metrics, "width")?,
                prop_num(&model_metrics, "height")?,
                prop_num(&model_metrics, "neckTop")?,
                prop_num(&params, "bx")?,
                prop_num(&params, "bz")?,
                prop_num(&phys, "breathV")?,
                breath_scale,
                prop_num(&phys, "hopX")?,
            );
            return Ok(make_out(bx, by, 1.0, 0.0, 0.0));
        }
        "accessory_body" => {
            let [hx, hy] = hair_swing_raw(
                vx,
                vy,
                crop_y,
                crop_h,
                swing.unwrap_or(1.2),
                part_spring_x,
                prop_num(&phys, "hairYx")?,
                part_phase,
                prop_num(&phys, "t")?,
                prop_num(&phys, "wind")?,
                prop_num(&model_metrics, "hairSwingTuning")?,
                prop_num(&phys, "hairSetting")?,
            );
            let [bx, by] = body_xform_raw(
                hx,
                hy,
                prop_num(&model_metrics, "width")?,
                prop_num(&model_metrics, "height")?,
                prop_num(&model_metrics, "neckTop")?,
                prop_num(&params, "bx")?,
                prop_num(&params, "bz")?,
                prop_num(&phys, "breathV")?,
                breath_scale,
                prop_num(&phys, "hopX")?,
            );
            return Ok(make_out(bx, by, 1.0, 0.0, 0.0));
        }
        "arm" => {
            let cx = crop_x + crop_w / 2.0;
            let cy = crop_y;
            let a = part_spring_x * 0.07 * swing.unwrap_or(1.0);
            let dx = vx - cx;
            let dy = vy - cy;
            let rx0 = cx + dx * a.cos() - dy * a.sin();
            let ry0 = cy + dx * a.sin() + dy * a.cos();
            let [bx, by] = body_xform_raw(
                rx0,
                ry0,
                prop_num(&model_metrics, "width")?,
                prop_num(&model_metrics, "height")?,
                prop_num(&model_metrics, "neckTop")?,
                prop_num(&params, "bx")?,
                prop_num(&params, "bz")?,
                prop_num(&phys, "breathV")?,
                breath_scale,
                prop_num(&phys, "hopX")?,
            );
            return Ok(make_out(bx, by, 1.0, 0.0, 0.0));
        }
        "back_hair" => {
            let [hx, hy] = hair_swing_raw(
                vx,
                vy,
                prop_num(&model_metrics, "backHairRoot")?,
                prop_num(&model_metrics, "backHairLen")?,
                swing.unwrap_or(0.8),
                part_spring_x,
                prop_num(&phys, "hairYx")?,
                part_phase,
                prop_num(&phys, "t")?,
                prop_num(&phys, "wind")?,
                prop_num(&model_metrics, "hairSwingTuning")?,
                prop_num(&phys, "hairSetting")?,
            );
            vx = hx;
            vy = hy;
        }
        "front_hair" => {
            let [hx, hy] = hair_swing_raw(
                vx,
                vy,
                prop_num(&model_metrics, "frontHairRoot")?,
                prop_num(&model_metrics, "frontHairLen")?,
                swing.unwrap_or(1.0),
                part_spring_x,
                prop_num(&phys, "hairYx")?,
                part_phase,
                prop_num(&phys, "t")?,
                prop_num(&phys, "wind")?,
                prop_num(&model_metrics, "hairSwingTuning")?,
                prop_num(&phys, "hairSetting")?,
            );
            vx = hx;
            vy = hy;
        }
        "hair_tail" => {
            let [hx, hy] = hair_swing_raw(
                vx,
                vy,
                crop_y,
                crop_h,
                swing.unwrap_or(1.6),
                part_spring_x,
                prop_num(&phys, "hairYx")?,
                part_phase,
                prop_num(&phys, "t")?,
                prop_num(&phys, "wind")?,
                prop_num(&model_metrics, "hairSwingTuning")?,
                prop_num(&phys, "hairSetting")?,
            );
            vx = hx;
            vy = hy;
        }
        "side_lock" => {
            let [hx, hy] = hair_swing_raw(
                vx,
                vy,
                crop_y + crop_h * 0.04,
                crop_h,
                swing.unwrap_or(1.35),
                part_spring_x,
                prop_num(&phys, "hairYx")?,
                part_phase,
                prop_num(&phys, "t")?,
                prop_num(&phys, "wind")?,
                prop_num(&model_metrics, "hairSwingTuning")?,
                prop_num(&phys, "hairSetting")?,
            );
            vx = hx;
            vy = hy;
        }
        "accessory_head" => {
            let cx = crop_x + crop_w / 2.0;
            let cy = crop_y + crop_h;
            let a = part_spring_x * 0.12 * swing.unwrap_or(1.0);
            let dx = vx - cx;
            let dy = vy - cy;
            vx = cx + dx * a.cos() - dy * a.sin();
            vy = cy + dx * a.sin() + dy * a.cos();
        }
        "eye_white" => {
            let is_left = vx < prop_num(&model_metrics, "hcX")?;
            let ex = prop_num(&model_metrics, if is_left { "eyeLX" } else { "eyeRX" })?;
            let ey = prop_num(&model_metrics, if is_left { "eyeLY" } else { "eyeRY" })?;
            let ew = prop_num(&model_metrics, if is_left { "eyeLW" } else { "eyeRW" })?;
            let eh = prop_num(&model_metrics, if is_left { "eyeLH" } else { "eyeRH" })?;
            let open = prop_num(&params, if is_left { "eyeL" } else { "eyeR" })?;
            let blink_f = prop_num(&phys, "blinkF")?;
            let [bx, by] = blink_xform_raw(vx, vy, ex, ey, ew, eh, open, blink_f);
            vx = bx;
            vy = by;
            let has_closed = prop_bool(&flags, "hasClosed")?;
            alpha = eye_alpha_raw(open, blink_f, has_closed, false);
        }
        "iris" => {
            let is_left = vx < prop_num(&model_metrics, "hcX")?;
            let ex = prop_num(&model_metrics, if is_left { "eyeLX" } else { "eyeRX" })?;
            let ey = prop_num(&model_metrics, if is_left { "eyeLY" } else { "eyeRY" })?;
            let ew = prop_num(&model_metrics, if is_left { "eyeLW" } else { "eyeRW" })?;
            let eh = prop_num(&model_metrics, if is_left { "eyeLH" } else { "eyeRH" })?;
            let open = prop_num(&params, if is_left { "eyeL" } else { "eyeR" })?;
            if ew > 0.0 && eh > 0.0 {
                let ebx = prop_num(&params, "ebx")?;
                let eby = prop_num(&params, "eby")?;
                let [gx, gy] = compute_iris_gaze_raw(ebx, eby, ew, eh);
                vx += gx;
                vy += gy;
            }
            let blink_f = prop_num(&phys, "blinkF")?;
            if prop_bool(&flags, "hasEyeWhite")? {
                let [ix, iy] = inv_blink_xform_raw(vx, vy, ex, ey, ew, eh, open, blink_f);
                mu = (ix - prop_num(&model_metrics, "eyeWhiteCropX")?)
                    / prop_num(&model_metrics, "eyeWhiteCropW")?;
                mv = (iy - prop_num(&model_metrics, "eyeWhiteCropY")?)
                    / prop_num(&model_metrics, "eyeWhiteCropH")?;
            }
            let has_closed = prop_bool(&flags, "hasClosed")?;
            alpha = eye_alpha_raw(open, blink_f, has_closed, false);
        }
        "eyes_closed" => {
            let is_left = vx < prop_num(&model_metrics, "hcX")?;
            let open = prop_num(&params, if is_left { "eyeL" } else { "eyeR" })?;
            let blink_f = prop_num(&phys, "blinkF")?;
            let has_closed = prop_bool(&flags, "hasClosed")?;
            alpha = eye_alpha_raw(open, blink_f, has_closed, true);
        }
        "brows" => {
            let is_left = vx < prop_num(&model_metrics, "hcX")?;
            let bx0 = prop_num(&model_metrics, if is_left { "browLX" } else { "browRX" })?;
            let by0 = prop_num(&model_metrics, if is_left { "browLY" } else { "browRY" })?;
            let bw = prop_num(&model_metrics, if is_left { "browLW" } else { "browRW" })?;
            let bh = prop_num(&model_metrics, if is_left { "browLH" } else { "browRH" })?;
            if bw > 0.0 && bh > 0.0 {
                let bcx = bx0 + bw / 2.0;
                let bcy = by0 + bh / 2.0;
                let ang = prop_num(&params, "browA")? * 0.2 * if is_left { 1.0 } else { -1.0 };
                let dx = vx - bcx;
                let dy = vy - bcy;
                let eye_lh = prop_num(&model_metrics, "eyeLH")?;
                let eye_h = if eye_lh > 0.0 { eye_lh } else { 20.0 };
                let brow_y = prop_num(&params, "browY")?;
                vx = bcx + dx * ang.cos() - dy * ang.sin();
                vy = bcy + dx * ang.sin() + dy * ang.cos() - brow_y * eye_h * 0.38;
            }
        }
        "mouth_closed" => {
            if prop_bool(&model_metrics, "hasMouth")? {
                let mouth_cx = prop_num(&model_metrics, "mouthCX")?;
                let mouth_w = prop_num(&model_metrics, "mouthW")?;
                let u = (vx - mouth_cx) / (mouth_w / 2.0);
                vy -= prop_num(&params, "mForm")? * mouth_w * 0.07 * (u * u - 0.35);
            }
            let has_open = prop_bool(&flags, "hasOpen")?;
            alpha = if has_open {
                1.0 - smoothstep_raw(0.06, 0.25, prop_num(&params, "mOpen")?)
            } else {
                1.0
            };
        }
        "mouth_open" => {
            if prop_bool(&model_metrics, "hasMouthOpenRect")? {
                let mouth_open_y = prop_num(&model_metrics, "mouthOpenY")?;
                let mouth_open_h = prop_num(&model_metrics, "mouthOpenH")?;
                let top = mouth_open_y + mouth_open_h * 0.25;
                let op = clamp_raw(prop_num(&params, "mOpen")?, 0.0, 1.0);
                vy = top + (vy - top) * (0.25 + 0.75 * op);
                let mouth_open_cx = prop_num(&model_metrics, "mouthOpenCX")?;
                let m_form = prop_num(&params, "mForm")?;
                vx = mouth_open_cx + (vx - mouth_open_cx) * (0.82 + 0.18 * op + 0.08 * m_form);
                let mouth_open_w = prop_num(&model_metrics, "mouthOpenW")?;
                let u = (vx - mouth_open_cx) / (mouth_open_w / 2.0);
                vy -= m_form * mouth_open_w * 0.05 * (u * u - 0.35);
            }
            alpha = smoothstep_raw(0.04, 0.2, prop_num(&params, "mOpen")?);
        }
        _ => {}
    }

    let explode = prop_num(&flags, "explode")?;
    if explode > 0.02 {
        alpha += (1.0 - alpha) * explode;
    }
    let hang = matches!(
        role.as_str(),
        "back_hair" | "front_hair" | "hair_tail" | "side_lock"
    );
    let [hx, hy] = head_xform_raw(
        vx,
        vy,
        eff_depth,
        hang,
        prop_num(&model_metrics, "height")?,
        prop_num(&model_metrics, "hcX")?,
        prop_num(&model_metrics, "hcY")?,
        prop_num(&model_metrics, "rx")?,
        prop_num(&model_metrics, "ry")?,
        prop_num(&model_metrics, "pvX")?,
        prop_num(&model_metrics, "pvY")?,
        prop_num(&params, "ax")?,
        prop_num(&params, "ay")?,
        prop_num(&params, "az")?,
        prop_num(&model_metrics, "headTurn")?,
        prop_num(&phys, "neckDx")?,
        prop_num(&phys, "neckDy")?,
    );
    Ok(make_out(hx, hy, alpha, mu, mv))
}
