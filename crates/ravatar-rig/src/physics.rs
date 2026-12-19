/// Damped harmonic oscillator (`spring` / `stepSpring` in `runtime.js`).
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Spring {
    pub x: f64,
    pub v: f64,
    pub k: f64,
    pub c: f64,
}

impl Spring {
    /// Creates a resting spring at zero displacement and velocity.
    #[must_use]
    pub const fn new(k: f64, c: f64) -> Self {
        Self {
            x: 0.0,
            v: 0.0,
            k,
            c,
        }
    }

    /// Advances the spring by `dt` seconds using semi-implicit Euler integration.
    pub fn step(&mut self, target: f64, dt: f64, force: f64) {
        let (nx, nv) = step_spring(self.x, self.v, self.k, self.c, target, dt, force);
        self.x = nx;
        self.v = nv;
    }

    /// Resets displacement and velocity to zero.
    pub fn reset(&mut self) {
        self.x = 0.0;
        self.v = 0.0;
    }
}

/// Pure semi-implicit Euler spring integration step (`stepSpring` in `rig_core.mjs`).
#[must_use]
pub fn step_spring(x: f64, v: f64, k: f64, c: f64, target: f64, dt: f64, force: f64) -> (f64, f64) {
    let a = -k * (x - target) - c * v + force;
    let nv = v + a * dt;
    let nx = x + nv * dt;
    (nx, nv)
}

/// Hop spring stiffness used by [`crate::sim::RigSimulation`].
pub const HOP_SPRING_K: f64 = 120.0;
/// Hop spring damping used by [`crate::sim::RigSimulation`].
pub const HOP_SPRING_C: f64 = 9.0;
/// Click-hop impulse as a fraction of canvas height (`hop.v -= height * 0.5`).
pub const HOP_CLICK_IMPULSE: f64 = 0.5;
/// Hop-motion impulse as a fraction of canvas height (`hop.v -= height * 0.55`).
pub const HOP_MOTION_IMPULSE: f64 = 0.55;

/// Measured peak lift of the hop-motion impulse, as a fraction of canvas height.
/// Fine-step integration tops out near `0.02988`; `0.030` keeps a small margin.
const HOP_REST_RESERVE_FRACTION: f64 = 0.030;
/// Extra canvas pixels so rasterization and bottom bleed never reopen a 1px gap at hop peak.
const HOP_REST_RESERVE_CUSHION_PX: f64 = 4.0;

/// Canvas-pixel sink applied to the rest pose so a hop peak returns to the bottom anchor.
///
/// The overlay is bottom-anchored and transparent. Hop translates the whole rig upward,
/// which would otherwise open a gap under the silhouette. Sinking the rest pose by this
/// reserve keeps the viewport bottom covered for the full hop arc.
#[must_use]
pub fn hop_rest_reserve(canvas_height: f64) -> f64 {
    if !canvas_height.is_finite() || canvas_height <= 0.0 {
        return 0.0;
    }
    canvas_height * HOP_REST_RESERVE_FRACTION + HOP_REST_RESERVE_CUSHION_PX
}
