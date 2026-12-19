use crate::physics::Spring;
use crate::presets::role_defaults;
use crate::types::PartSpec;

/// Immutable rest-pose vertex coordinates (`aRest`, `aUV`).
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct MeshVertexRest {
    pub rest: [f32; 2],
    pub uv: [f32; 2],
}

/// Mutable per-frame deformed vertex outputs (`aPos`, `aMUV`, `aA`).
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct DeformedVertex {
    pub pos: [f32; 2],
    pub muv: [f32; 2],
    pub alpha: f32,
}

/// Triangle-grid mesh, wireframe edges, visibility, and per-part spring state.
#[derive(Clone, Debug)]
pub struct PartMesh {
    pub spec: PartSpec,
    pub cols: u16,
    pub rows: u16,
    pub rest: Vec<MeshVertexRest>,
    pub deformed: Vec<DeformedVertex>,
    pub tri_indices: Vec<u16>,
    pub line_indices: Vec<u16>,
    pub top: f64,
    pub len: f64,
    pub phase: f64,
    pub spring: Option<Spring>,
    pub visible: bool,
}

/// Builds the subdivision triangle mesh, wireframe lines, and part spring matching `runtime.js` `buildMesh`.
#[must_use]
pub fn build_part_mesh(spec: PartSpec) -> PartMesh {
    let defaults = role_defaults(&spec.role);
    let cols = defaults.grid_cols;
    let rows = defaults.grid_rows;
    let c_usize = usize::from(cols);
    let r_usize = usize::from(rows);
    let n = (c_usize + 1) * (r_usize + 1);

    let mut rest = Vec::with_capacity(n);
    let mut deformed = Vec::with_capacity(n);
    for j in 0..=r_usize {
        for i in 0..=c_usize {
            let u = (i as f64) / f64::from(cols);
            let v = (j as f64) / f64::from(rows);
            let rx = spec.crop.x + spec.crop.w * u;
            let ry = spec.crop.y + spec.crop.h * v;
            rest.push(MeshVertexRest {
                rest: [rx as f32, ry as f32],
                uv: [u as f32, v as f32],
            });
            deformed.push(DeformedVertex {
                pos: [rx as f32, ry as f32],
                muv: [0.0, 0.0],
                alpha: 1.0,
            });
        }
    }

    let mut tri_indices = Vec::with_capacity(c_usize * r_usize * 6);
    let mut line_indices = Vec::with_capacity(c_usize * r_usize * 4 + c_usize * 2 + r_usize * 2);
    let stride = c_usize + 1;
    for j in 0..r_usize {
        for i in 0..c_usize {
            let a = (j * stride + i) as u16;
            let b = a + 1;
            let c = a + stride as u16;
            let d = c + 1;
            tri_indices.extend_from_slice(&[a, c, b, b, c, d]);
            line_indices.extend_from_slice(&[a, b, a, c]);
            if i + 1 == c_usize {
                line_indices.extend_from_slice(&[b, d]);
            }
            if j + 1 == r_usize {
                line_indices.extend_from_slice(&[c, d]);
            }
        }
    }

    let top = spec.crop.y;
    let len = spec.crop.h;
    let phase = (spec.z * 1.37 + (spec.id.len() as f64) * 0.71) % std::f64::consts::TAU;
    let spring = defaults.spring.map(|(k, c)| {
        let jitter = 0.88 + 0.24 * ((spec.z * 0.618) % 1.0);
        Spring::new(k * jitter, c)
    });

    let visible = !spec.optional;

    PartMesh {
        spec,
        cols,
        rows,
        rest,
        deformed,
        tri_indices,
        line_indices,
        top,
        len,
        phase,
        spring,
        visible,
    }
}
