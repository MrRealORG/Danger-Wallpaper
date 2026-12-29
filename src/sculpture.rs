//! Parametric surfaces sampled only on scene changes. All components of a
//! sculpture share one vertex/index buffer and the regular object shader.
use super::{cross, finish, normalize, sub, MeshData, Vertex};
use crate::scene::Shape;
use std::f32::consts::{PI, TAU};

pub fn build(shape: Shape) -> MeshData {
    let mut vertices = Vec::new();
    let mut indices = Vec::new();
    let parts = match shape {
        Shape::Orbit => 5,
        Shape::Bloom => 9,
        Shape::Gyre => 3,
        Shape::Pearls => 55,
        _ => 1,
    };
    let (nu, nv) = match shape {
        Shape::Pearls => (24, 14),
        Shape::Bloom => (60, 26),
        Shape::Orbit => (128, 20),
        Shape::Gyre => (168, 36),
        _ => (192, 64),
    };
    for part in 0..parts {
        let base = vertices.len() as u32;
        let phase = part as f32 * TAU / parts as f32;
        let surface = |u: f32, v: f32| {
            let (s, c) = u.sin_cos();
            let (y, x) = v.sin_cos();
            match shape {
                Shape::Orbit => {
                    let r = 0.55 + part as f32 * 0.115 + 0.039 * x;
                    let (a, b) = (phase * 0.38 - 0.74).sin_cos();
                    [r * c, r * s * b - 0.039 * y * a, r * s * a + 0.039 * y * b]
                }
                Shape::Bloom => {
                    let (a, b) = phase.sin_cos();
                    let r = 0.52 + 0.52 * c;
                    let w = 0.215 * s * x;
                    [r * b - w * a, r * a + w * b, 0.21 * (2. * u).cos() + 0.13 * s * y + 0.22 * w]
                }
                Shape::Gyre => {
                    let (a, b) = (3. * u + phase).sin_cos();
                    let r = 0.79 + 0.20 * b + 0.115 * x;
                    [r * c, r * s, 0.20 * a + 0.115 * y]
                }
                Shape::Pearls => {
                    let h = 1. - 2. * (part as f32 + 0.5) / parts as f32;
                    let r = (1. - h * h).sqrt();
                    let (a, b) = (part as f32 * 2.399963).sin_cos();
                    [r * b + 0.187 * c * x, h + 0.187 * y, r * a + 0.187 * s * x]
                }
                Shape::Ripple => {
                    let r = 0.69 + 0.25 * x + 0.062 * (24. * u + 3. * v).cos();
                    [c * r, s * r, 0.29 * y + 0.20 * (3. * u).sin()]
                }
                Shape::Twist => {
                    let (a, b) = (1.5 * u).sin_cos();
                    let r = 0.76 + 0.32 * x * b - 0.065 * y * a;
                    [r * c, r * s, 0.32 * x * a + 0.065 * y * b]
                }
            }
        };
        for i in 0..=nu {
            for j in 0..=nv {
                let (p, q) = (i as f32 / nu as f32, j as f32 / nv as f32);
                let u = p * if shape == Shape::Bloom { PI } else { TAU };
                let v = if shape == Shape::Pearls { (q - 0.5) * PI } else { q * TAU };
                let pos = surface(u, v);
                let du = sub(surface(u + 0.001, v), surface(u - 0.001, v));
                let dv = sub(surface(u, v + 0.001), surface(u, v - 0.001));
                let normal = match shape {
                    Shape::Pearls => [u.cos() * v.cos(), v.sin(), u.sin() * v.cos()],
                    Shape::Bloom if i == 0 || i == nu => {
                        let sign = if i == 0 { 1. } else { -1. };
                        [sign * phase.cos(), sign * phase.sin(), 0.]
                    }
                    _ => normalize(cross(du, dv)),
                };
                vertices.push(Vertex { pos, normal, uv: [p * 3., q] });
                if i < nu && j < nv {
                    let a = base + i * (nv + 1) + j;
                    let b = a + nv + 1;
                    indices.extend_from_slice(&[a, b, a + 1, a + 1, b, b + 1]);
                }
            }
        }
    }
    finish(vertices, indices, false)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bounded_geometry() {
        for shape in Shape::ALL {
            let mesh = build(shape);
            assert!(mesh.mesh_index_count < 150_000);
            assert!(mesh.indices.iter().all(|&i| (i as usize) < mesh.vertices.len()));
            for v in &mesh.vertices[..mesh.vertices.len() - 3] {
                assert!(super::super::dot(v.pos, v.pos) <= 1.001);
                assert!((super::super::dot(v.normal, v.normal) - 1.).abs() < 0.002, "{shape:?}");
            }
        }
    }
}
