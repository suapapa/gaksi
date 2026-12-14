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
