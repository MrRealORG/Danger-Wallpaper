//! Mesh loading: a single `.glb` (all primitives merged, node transforms applied), or a
//! procedural torus knot fallback. Every mesh is centred and scaled to a unit bounding sphere,
//! and one full-screen background triangle is appended so the whole frame is a single draw.

use std::path::Path;

pub const MAX_TRIANGLES: usize = 15_000;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct Vertex {
    pub pos: [f32; 3],
    pub normal: [f32; 3],
    pub uv: [f32; 2],
}

const _: () = assert!(core::mem::size_of::<Vertex>() == 32);

pub struct MeshData {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
    /// Indices belonging to the mesh itself (the background triangle follows).
    pub mesh_index_count: u32,
}

impl MeshData {
    pub fn total_index_count(&self) -> u32 {
        self.indices.len() as u32
    }
}

// ----------------------------------------------------------------------------- small vec math

fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn add(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn scale(a: [f32; 3], s: f32) -> [f32; 3] {
    [a[0] * s, a[1] * s, a[2] * s]
}
fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn normalize(a: [f32; 3]) -> [f32; 3] {
    let l = dot(a, a).sqrt();
    if l < 1e-12 {
        [0.0, 1.0, 0.0]
    } else {
        scale(a, 1.0 / l)
    }
}

// ----------------------------------------------------------------------------- procedural

/// (2,3) torus knot tube: ~14.4k triangles, smooth analytic normals, seamless UVs.
pub fn torus_knot() -> MeshData {
    const SEG: usize = 240; // along the curve
    const SIDES: usize = 30; // around the tube
    const P: f32 = 2.0;
    const Q: f32 = 3.0;
    const TUBE: f32 = 0.28;

    let curve = |t: f32| -> [f32; 3] {
        let r = 2.0 + (Q * t).cos();
        [r * (P * t).cos(), r * (P * t).sin(), -(Q * t).sin()]
    };

    let tau = std::f32::consts::TAU;
    let mut vertices = Vec::with_capacity((SEG + 1) * (SIDES + 1) + 3);
    let mut indices = Vec::with_capacity(SEG * SIDES * 6 + 3);

    for i in 0..=SEG {
        let t = i as f32 / SEG as f32 * tau;
        let c0 = curve(t);
        let c1 = curve(t + 0.001);
        let tangent = normalize(sub(c1, c0));
        // Frame via the curve's second point: stable for a torus knot (never straight).
        let c2 = curve(t + 0.002);
        let accel = sub(add(c2, c0), scale(c1, 2.0));
        let mut nrm = normalize(sub(accel, scale(tangent, dot(accel, tangent))));
        if dot(nrm, nrm) < 0.5 {
            nrm = [0.0, 0.0, 1.0];
        }
        let bin = normalize(cross(tangent, nrm));

        for j in 0..=SIDES {
            let a = j as f32 / SIDES as f32 * tau;
            let (s, c) = a.sin_cos();
            let n = normalize(add(scale(nrm, c), scale(bin, s)));
            vertices.push(Vertex {
                pos: add(c0, scale(n, TUBE * 2.0)),
                normal: n,
                uv: [i as f32 / SEG as f32 * 8.0, j as f32 / SIDES as f32],
            });
        }
    }

    let ring = (SIDES + 1) as u32;
    for i in 0..SEG as u32 {
        for j in 0..SIDES as u32 {
            let a = i * ring + j;
            let b = (i + 1) * ring + j;
            // Clockwise front faces (D3D default) when viewed from outside.
            indices.extend_from_slice(&[a, a + 1, b, b, a + 1, b + 1]);
        }
    }

    finish(vertices, indices, true)
}

// ----------------------------------------------------------------------------- glTF

pub fn load_glb(path: &Path) -> Result<MeshData, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("read {}: {e}", path.display()))?;
    let gltf = gltf::Gltf::from_slice(&bytes).map_err(|e| format!("parse {}: {e}", path.display()))?;
    let blob = gltf.blob.as_deref();

    let buffers: Vec<&[u8]> = gltf
        .buffers()
        .map(|b| match b.source() {
            gltf::buffer::Source::Bin => blob.unwrap_or(&[]),
            gltf::buffer::Source::Uri(_) => &[][..], // external buffers are not supported for a single-file wallpaper
        })
        .collect();

    let mut vertices: Vec<Vertex> = Vec::new();
    let mut indices: Vec<u32> = Vec::new();

    let scene = gltf.default_scene().or_else(|| gltf.scenes().next()).ok_or("glb has no scene")?;
    let mut stack: Vec<(gltf::Node, [[f32; 4]; 4])> =
        scene.nodes().map(|n| (n, identity())).collect();

    while let Some((node, parent)) = stack.pop() {
        let world = mat_mul(&node.transform().matrix(), &parent);
        if let Some(mesh) = node.mesh() {
            for prim in mesh.primitives() {
                if prim.mode() != gltf::mesh::Mode::Triangles {
                    continue;
                }
                let reader = prim.reader(|b| buffers.get(b.index()).copied().filter(|s| !s.is_empty()));
                let Some(pos_iter) = reader.read_positions() else { continue };
                let base = vertices.len() as u32;
                let positions: Vec<[f32; 3]> = pos_iter.collect();
                let normals: Option<Vec<[f32; 3]>> = reader.read_normals().map(|n| n.collect());
                let uvs: Option<Vec<[f32; 2]>> = reader.read_tex_coords(0).map(|t| t.into_f32().collect());

                for (k, p) in positions.iter().enumerate() {
                    // glTF is right-handed; the renderer is left-handed: mirror Z.
                    let mut wp = transform_point(&world, *p);
                    wp[2] = -wp[2];
                    let mut n = normals
                        .as_ref()
                        .and_then(|v| v.get(k))
                        .map(|n| normalize(transform_dir(&world, *n)))
                        .unwrap_or([0.0, 0.0, 0.0]);
                    n[2] = -n[2];
                    let uv = uvs.as_ref().and_then(|v| v.get(k)).copied().unwrap_or([f32::NAN, f32::NAN]);
                    vertices.push(Vertex { pos: wp, normal: n, uv });
                }

                let flip = det3(&world) < 0.0;
                match reader.read_indices() {
                    Some(idx) => {
                        let local: Vec<u32> = idx.into_u32().collect();
                        for tri in local.chunks_exact(3) {
                            push_tri(&mut indices, base, tri[0], tri[1], tri[2], flip);
                        }
                    }
                    None => {
                        let count = positions.len() as u32 / 3;
                        for t in 0..count {
                            push_tri(&mut indices, base, t * 3, t * 3 + 1, t * 3 + 2, flip);
                        }
                    }
                }
            }
        }
        for child in node.children() {
            stack.push((child, world));
        }
    }

    if indices.is_empty() {
        return Err(format!("{} contains no triangle meshes", path.display()));
    }
    if indices.len() / 3 > MAX_TRIANGLES {
        crate::log(&format!(
            "warning: {} has {} triangles (budget {MAX_TRIANGLES}); rendering anyway",
            path.display(),
            indices.len() / 3
        ));
    }

    // Fill missing normals (area-weighted) and UVs (spherical projection).
    let needs_normals = vertices.iter().any(|v| dot(v.normal, v.normal) < 0.25);
    if needs_normals {
        compute_normals(&mut vertices, &indices);
    }
    Ok(finish(vertices, indices, false))
}

/// Keeps triangle winding consistent across mirrored nodes. The rasterizer runs without
/// culling (closed meshes are resolved by the depth test), so winding never drops faces.
fn push_tri(out: &mut Vec<u32>, base: u32, a: u32, b: u32, c: u32, flip: bool) {
    if flip {
        out.extend_from_slice(&[base + a, base + c, base + b]);
    } else {
        out.extend_from_slice(&[base + a, base + b, base + c]);
    }
}

fn compute_normals(vertices: &mut [Vertex], indices: &[u32]) {
    let mut acc = vec![[0f32; 3]; vertices.len()];
    for tri in indices.chunks_exact(3) {
        let (a, b, c) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
        let n = cross(sub(vertices[b].pos, vertices[a].pos), sub(vertices[c].pos, vertices[a].pos));
        for &i in &[a, b, c] {
            acc[i] = add(acc[i], n);
        }
    }
    for (v, n) in vertices.iter_mut().zip(acc) {
        if dot(v.normal, v.normal) < 0.25 {
            v.normal = normalize(n);
        }
    }
}

/// Centre, scale to unit radius, fill UVs, fix winding for procedural meshes, append background.
fn finish(mut vertices: Vec<Vertex>, mut indices: Vec<u32>, procedural_cw: bool) -> MeshData {
    let mut lo = [f32::MAX; 3];
    let mut hi = [f32::MIN; 3];
    for v in &vertices {
        for k in 0..3 {
            lo[k] = lo[k].min(v.pos[k]);
            hi[k] = hi[k].max(v.pos[k]);
        }
    }
    let center = scale(add(lo, hi), 0.5);
    let mut radius = 0f32;
    for v in &vertices {
        let d = sub(v.pos, center);
        radius = radius.max(dot(d, d).sqrt());
    }
    let inv = if radius > 1e-6 { 1.0 / radius } else { 1.0 };

    for v in &mut vertices {
        v.pos = scale(sub(v.pos, center), inv);
        if !(v.uv[0].is_finite() && v.uv[1].is_finite()) {
            let d = normalize(v.pos);
            v.uv = [0.5 + d[2].atan2(d[0]) / std::f32::consts::TAU, 0.5 - d[1].asin() / std::f32::consts::PI];
        }
    }

    // Keep procedural winding identical to glTF convention (counter-clockwise).
    if procedural_cw {
        for tri in indices.chunks_exact_mut(3) {
            tri.swap(1, 2);
        }
    }

    let mesh_index_count = indices.len() as u32;

    // Background triangle in clip space (covers the screen), zero normal marks it for the shader.
    let b = vertices.len() as u32;
    vertices.push(Vertex { pos: [-1.0, -1.0, 0.0], normal: [0.0; 3], uv: [0.0; 2] });
    vertices.push(Vertex { pos: [3.0, -1.0, 0.0], normal: [0.0; 3], uv: [0.0; 2] });
    vertices.push(Vertex { pos: [-1.0, 3.0, 0.0], normal: [0.0; 3], uv: [0.0; 2] });
    indices.extend_from_slice(&[b, b + 1, b + 2]);

    MeshData { vertices, indices, mesh_index_count }
}

// ----------------------------------------------------------------------------- 4x4 helpers (glTF column-major)

fn identity() -> [[f32; 4]; 4] {
    [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [0.0, 0.0, 0.0, 1.0]]
}

/// `child` then `parent` (gltf matrices are column-major: m[col][row]).
fn mat_mul(child: &[[f32; 4]; 4], parent: &[[f32; 4]; 4]) -> [[f32; 4]; 4] {
    let mut r = [[0f32; 4]; 4];
    for c in 0..4 {
        for row in 0..4 {
            let mut s = 0.0;
            for k in 0..4 {
                s += parent[k][row] * child[c][k];
            }
            r[c][row] = s;
        }
    }
    r
}

fn transform_point(m: &[[f32; 4]; 4], p: [f32; 3]) -> [f32; 3] {
    [
        m[0][0] * p[0] + m[1][0] * p[1] + m[2][0] * p[2] + m[3][0],
        m[0][1] * p[0] + m[1][1] * p[1] + m[2][1] * p[2] + m[3][1],
        m[0][2] * p[0] + m[1][2] * p[1] + m[2][2] * p[2] + m[3][2],
    ]
}

fn transform_dir(m: &[[f32; 4]; 4], d: [f32; 3]) -> [f32; 3] {
    // Uniform-scale assumption is fine for wallpaper models; normalised afterwards.
    [
        m[0][0] * d[0] + m[1][0] * d[1] + m[2][0] * d[2],
        m[0][1] * d[0] + m[1][1] * d[1] + m[2][1] * d[2],
        m[0][2] * d[0] + m[1][2] * d[1] + m[2][2] * d[2],
    ]
}

fn det3(m: &[[f32; 4]; 4]) -> f32 {
    m[0][0] * (m[1][1] * m[2][2] - m[2][1] * m[1][2]) - m[1][0] * (m[0][1] * m[2][2] - m[2][1] * m[0][2])
        + m[2][0] * (m[0][1] * m[1][2] - m[1][1] * m[0][2])
}
