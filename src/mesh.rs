//! Mesh loading: a single `.glb` (all primitives merged, node transforms applied), or a
//! procedural torus knot fallback. Every mesh is centred and scaled to a unit bounding sphere,
//! and one full-screen background triangle is appended so the whole frame is a single draw.

use std::path::Path;

/// Soft budget for loaded models. Big models still render; this only logs a warning.
/// A modern iGPU draws ~250k triangles at 60 FPS for a fraction of its budget.
pub const MAX_TRIANGLES: usize = 250_000;

/// Landscape layout (world units, camera at the origin looking +Z, Y up).
pub const EYE_HEIGHT: f32 = 4.5;
pub const TERRAIN_FAR: f32 = 150.0;
pub const MOON_POS: [f32; 3] = [-30.0, 72.0, 240.0];
pub const MOON_RADIUS: f32 = 12.0;
pub const OCEAN_EYE_HEIGHT: f32 = 2.2;
pub const OCEAN_FAR: f32 = 260.0;
pub const OCEAN_MOON_POS: [f32; 3] = [-14.0, 30.0, 300.0];
pub const OCEAN_MOON_RADIUS: f32 = 12.0;
/// Vertices whose uv.x is beyond this belong to the moon (shader material tag).
pub const MOON_UV_TAG: f32 = 100.0;
/// Vertices whose uv.x is beyond this belong to the 3D clock quad (placed by the vertex shader).
pub const CLOCK_UV_TAG: f32 = 300.0;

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

#[path = "sculpture.rs"]
pub mod sculpture;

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

/// One full-screen triangle for the photographic scene.
pub fn backdrop() -> MeshData {
    let vertices = [[-1.0, -1.0, 0.0], [3.0, -1.0, 0.0], [-1.0, 3.0, 0.0]]
        .map(|pos| Vertex { pos, normal: [0.0; 3], uv: [0.0; 2] }).to_vec();
    MeshData { vertices, indices: vec![0, 1, 2], mesh_index_count: 0 }
}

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

// ----------------------------------------------------------------------------- landscape

fn hash2(x: i32, y: i32) -> f32 {
    let mut h = (x as u32).wrapping_mul(0x8da6_b343) ^ (y as u32).wrapping_mul(0xd816_3841) ^ 0x2545_f491;
    h = (h ^ (h >> 13)).wrapping_mul(0x5bd1_e995);
    h ^= h >> 15;
    (h & 0x00ff_ffff) as f32 / 16_777_215.0
}

fn value_noise(x: f32, y: f32) -> f32 {
    let xi = x.floor() as i32;
    let yi = y.floor() as i32;
    let xf = x - xi as f32;
    let yf = y - yi as f32;
    let u = xf * xf * xf * (xf * (xf * 6.0 - 15.0) + 10.0);
    let v = yf * yf * yf * (yf * (yf * 6.0 - 15.0) + 10.0);
    let a = hash2(xi, yi);
    let b = hash2(xi + 1, yi);
    let c = hash2(xi, yi + 1);
    let d = hash2(xi + 1, yi + 1);
    a + (b - a) * u + (c - a) * v + (a - b - c + d) * u * v
}

/// Ridged multifractal: sharp crests, eroded-looking valleys. `min_period` (in noise units)
/// fades out octaves finer than the mesh can carry, so wide ultrawide edges don't alias.
fn ridged(x: f32, z: f32, min_period: f32) -> f32 {
    let mut sum = 0.0;
    let mut amp = 0.5;
    let mut freq = 1.0;
    let mut weight = 1.0f32;
    for _ in 0..6 {
        let keep = smooth(min_period * 2.0, min_period * 4.5, 1.0 / freq);
        if keep <= 0.0 {
            break;
        }
        let n = value_noise(x * freq, z * freq);
        // Soft |x|: rounds the crest just enough for the mesh to carry it without zig-zags.
        let c = n * 2.0 - 1.0;
        let r = 1.0 - (c * c + 0.004).sqrt();
        let r = r * r * weight;
        weight = (r * 1.8).clamp(0.0, 1.0);
        sum += r * amp * keep;
        freq *= 2.03;
        amp *= 0.5;
    }
    sum
}

fn smooth(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Terrain height at world (x, z): low foothills near the camera, a big range in the distance,
/// and a valley that opens toward the moon.
fn terrain_height(x: f32, z: f32) -> f32 {
    let far = smooth(6.0, 75.0, z);
    let amp = 1.4 + far * 30.0;
    let valley = 1.0 - 0.55 * (-((x + z * 0.08) * (x + z * 0.08)) / (40.0 + z * 6.0)).exp() * (1.0 - far * 0.6);
    // Grid spacing across the fan at this depth (see `landscape`), in noise units.
    let spacing = 2.0 * (z * FAN + 4.0) / NU as f32 * 0.022;
    let h = ridged(x * 0.022 + 3.7, z * 0.022 + 1.3, spacing) * amp * valley;
    let near = 1.0 - far;
    let foothills = ((value_noise(x * 0.11, z * 0.11) - 0.5) * 3.2 + (value_noise(x * 0.37, z * 0.37) - 0.5) * 0.8) * near;
    // Fall away at the far edge so the fog swallows a smooth silhouette, not a cut.
    let edge = 1.0 - smooth(TERRAIN_FAR - 25.0, TERRAIN_FAR, z) * 0.85;
    (h + foothills) * edge - EYE_HEIGHT
}

/// Moonlit mountains + a big moon (~105k triangles). Fan-shaped terrain so every aspect ratio up
/// to ~3.5:1 (32:9 ultrawide) is filled edge to edge; portrait screens simply see the middle of it.
const NU: usize = 300; // vertices across
const NZ: usize = 170; // vertices into the distance
const FAN: f32 = 1.85; // half-width growth per unit depth (covers ~62 deg each side)

pub fn landscape() -> MeshData {
    let mut vertices = Vec::with_capacity((NU + 1) * (NZ + 1) + 49 * 25 + 3);
    let mut indices: Vec<u32> = Vec::with_capacity(NU * NZ * 6 + 48 * 24 * 6 + 3);

    let pos_at = |i: usize, k: usize| -> [f32; 3] {
        let v = k as f32 / NZ as f32;
        let z = 2.5 + (TERRAIN_FAR - 2.5) * v.powf(1.7); // denser near the camera
        let u = i as f32 / NU as f32 * 2.0 - 1.0;
        let x = u * (z * FAN + 4.0);
        [x, terrain_height(x, z), z]
    };

    for k in 0..=NZ {
        for i in 0..=NU {
            let p = pos_at(i, k);
            // Central differences in world space for smooth normals.
            let e = 0.35 + p[2] * 0.01;
            let hx = terrain_height(p[0] + e, p[2]) - terrain_height(p[0] - e, p[2]);
            let hz = terrain_height(p[0], p[2] + e) - terrain_height(p[0], p[2] - e);
            let n = normalize([-hx, 2.0 * e, -hz]);
            vertices.push(Vertex { pos: p, normal: n, uv: [p[0] * 0.12, p[2] * 0.12] });
        }
    }
    let row = (NU + 1) as u32;
    for k in 0..NZ as u32 {
        for i in 0..NU as u32 {
            let a = k * row + i;
            let b = (k + 1) * row + i;
            indices.extend_from_slice(&[a, b, a + 1, a + 1, b, b + 1]);
        }
    }

    push_moon(&mut vertices, &mut indices, MOON_POS, MOON_RADIUS);
    push_clock(&mut vertices, &mut indices);

    let mesh_index_count = indices.len() as u32;
    let b = vertices.len() as u32;
    vertices.push(Vertex { pos: [-1.0, -1.0, 0.0], normal: [0.0; 3], uv: [0.0; 2] });
    vertices.push(Vertex { pos: [3.0, -1.0, 0.0], normal: [0.0; 3], uv: [0.0; 2] });
    vertices.push(Vertex { pos: [-1.0, 3.0, 0.0], normal: [0.0; 3], uv: [0.0; 2] });
    indices.extend_from_slice(&[b, b + 1, b + 2]);
    MeshData { vertices, indices, mesh_index_count }
}

/// Vertices whose uv.x is beyond this belong to Saturn's rings (uv.x - tag = 0 inner .. 1 outer).
pub const RING_UV_TAG: f32 = 500.0;

/// Planet / Moon close-up: a unit sphere with plain equirectangular UVs, optional rings.
/// ~37k triangles for the sphere, smooth even at full-screen size.
pub fn space_body(ring: Option<(f32, f32)>) -> MeshData {
    const SLICES: usize = 192;
    const STACKS: usize = 96;
    let mut vertices = Vec::with_capacity((SLICES + 1) * (STACKS + 1) + 260 + 3);
    let mut indices: Vec<u32> = Vec::with_capacity(SLICES * STACKS * 6 + 128 * 6 + 3);
    for st in 0..=STACKS {
        let v = st as f32 / STACKS as f32;
        let phi = v * std::f32::consts::PI;
        for sl in 0..=SLICES {
            let u = sl as f32 / SLICES as f32;
            let theta = u * std::f32::consts::TAU;
            let n = [phi.sin() * theta.cos(), phi.cos(), phi.sin() * theta.sin()];
            vertices.push(Vertex { pos: n, normal: n, uv: [u, v] });
        }
    }
    let ring_w = (SLICES + 1) as u32;
    for st in 0..STACKS as u32 {
        for sl in 0..SLICES as u32 {
            let a = st * ring_w + sl;
            let b = a + ring_w;
            indices.extend_from_slice(&[a, b, a + 1, a + 1, b, b + 1]);
        }
    }
    if let Some((r0, r1)) = ring {
        const SEG: usize = 160;
        let base = vertices.len() as u32;
        for k in 0..=SEG {
            let t = k as f32 / SEG as f32;
            let a = t * std::f32::consts::TAU;
            let (s, c) = a.sin_cos();
            for (j, r) in [r0, r1].iter().enumerate() {
                vertices.push(Vertex { pos: [c * r, 0.0, s * r], normal: [0.0, 1.0, 0.0], uv: [RING_UV_TAG + j as f32, t] });
            }
        }
        for k in 0..SEG as u32 {
            let a = base + k * 2;
            indices.extend_from_slice(&[a, a + 2, a + 1, a + 1, a + 2, a + 3]);
        }
    }
    let mesh_index_count = indices.len() as u32;
    let b = vertices.len() as u32;
    vertices.push(Vertex { pos: [-1.0, -1.0, 0.0], normal: [0.0; 3], uv: [0.0; 2] });
    vertices.push(Vertex { pos: [3.0, -1.0, 0.0], normal: [0.0; 3], uv: [0.0; 2] });
    vertices.push(Vertex { pos: [-1.0, 3.0, 0.0], normal: [0.0; 3], uv: [0.0; 2] });
    indices.extend_from_slice(&[b, b + 1, b + 2]);
    MeshData { vertices, indices, mesh_index_count }
}

/// The 3D clock: one quad the vertex shader places in the world (so mountains can hide it)
/// and the pixel shader draws seven-segment digits on.
fn push_clock(vertices: &mut Vec<Vertex>, indices: &mut Vec<u32>) {
    let b = vertices.len() as u32;
    for (u, v) in [(0.0f32, 0.0f32), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)] {
        vertices.push(Vertex { pos: [0.0; 3], normal: [0.0, 0.0, -1.0], uv: [CLOCK_UV_TAG + u, v] });
    }
    indices.extend_from_slice(&[b, b + 1, b + 2, b + 2, b + 1, b + 3]);
}

/// Moon: UV sphere with lat/long UVs (the normal map gives it craters), tagged via uv.x.
fn push_moon(vertices: &mut Vec<Vertex>, indices: &mut Vec<u32>, center: [f32; 3], radius: f32) {
    const SLICES: usize = 48;
    const STACKS: usize = 24;
    let base = vertices.len() as u32;
    for st in 0..=STACKS {
        let phi = st as f32 / STACKS as f32 * std::f32::consts::PI;
        for sl in 0..=SLICES {
            let theta = sl as f32 / SLICES as f32 * std::f32::consts::TAU;
            let n = [phi.sin() * theta.cos(), phi.cos(), phi.sin() * theta.sin()];
            vertices.push(Vertex {
                pos: add(center, scale(n, radius)),
                normal: n,
                uv: [MOON_UV_TAG + sl as f32 / SLICES as f32 * 2.0, st as f32 / STACKS as f32],
            });
        }
    }
    let ring = (SLICES + 1) as u32;
    for st in 0..STACKS as u32 {
        for sl in 0..SLICES as u32 {
            let a = base + st * ring + sl;
            let b = a + ring;
            indices.extend_from_slice(&[a, b, a + 1, a + 1, b, b + 1]);
        }
    }
}

/// Moonlit ocean: a flat fan-shaped sea (the vertex shader adds Gerstner swells) and a moon
/// low over the horizon so its glitter path runs toward the viewer. ~77k triangles.
pub fn ocean() -> MeshData {
    const OU: usize = 240;
    const OZ: usize = 160;
    let mut vertices = Vec::with_capacity((OU + 1) * (OZ + 1) + 49 * 25 + 3);
    let mut indices: Vec<u32> = Vec::with_capacity(OU * OZ * 6 + 48 * 24 * 6 + 3);
    for k in 0..=OZ {
        let v = k as f32 / OZ as f32;
        let z = 1.5 + (OCEAN_FAR - 1.5) * v.powf(1.9); // dense up close where waves are visible
        for i in 0..=OU {
            let u = i as f32 / OU as f32 * 2.0 - 1.0;
            let x = u * (z * FAN + 4.0);
            vertices.push(Vertex { pos: [x, -OCEAN_EYE_HEIGHT, z], normal: [0.0, 1.0, 0.0], uv: [x * 0.08, z * 0.08] });
        }
    }
    let row = (OU + 1) as u32;
    for k in 0..OZ as u32 {
        for i in 0..OU as u32 {
            let a = k * row + i;
            let b = (k + 1) * row + i;
            indices.extend_from_slice(&[a, b, a + 1, a + 1, b, b + 1]);
        }
    }
    push_moon(&mut vertices, &mut indices, OCEAN_MOON_POS, OCEAN_MOON_RADIUS);
    push_clock(&mut vertices, &mut indices);

    let mesh_index_count = indices.len() as u32;
    let b = vertices.len() as u32;
    vertices.push(Vertex { pos: [-1.0, -1.0, 0.0], normal: [0.0; 3], uv: [0.0; 2] });
    vertices.push(Vertex { pos: [3.0, -1.0, 0.0], normal: [0.0; 3], uv: [0.0; 2] });
    vertices.push(Vertex { pos: [-1.0, 3.0, 0.0], normal: [0.0; 3], uv: [0.0; 2] });
    indices.extend_from_slice(&[b, b + 1, b + 2]);
    MeshData { vertices, indices, mesh_index_count }
}

// ----------------------------------------------------------------------------- glTF

/// Base-colour image found inside a .glb (PNG / JPEG bytes, decoded later by WIC).
#[derive(Debug)]
pub struct GlbTexture {
    pub bytes: Vec<u8>,
}

/// Loads a .glb: geometry plus the first base-colour texture it carries, so models from free
/// libraries (NASA 3D Resources, Poly Haven, Sketchfab downloads) keep their real surfaces.
pub fn load_glb(path: &Path) -> Result<(MeshData, Option<GlbTexture>), String> {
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
    let mut texture: Option<GlbTexture> = None;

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
                if texture.is_none() {
                    if let Some(info) = prim.material().pbr_metallic_roughness().base_color_texture() {
                        if let gltf::image::Source::View { view, .. } = info.texture().source().source() {
                            if let Some(buf) = buffers.get(view.buffer().index()) {
                                let (o, l) = (view.offset(), view.length());
                                if o + l <= buf.len() {
                                    texture = Some(GlbTexture { bytes: buf[o..o + l].to_vec() });
                                }
                            }
                        }
                    }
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
    Ok((finish(vertices, indices, false), texture))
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

// Packs use only positions and faces. No external material or texture references.
pub fn obj(text: &str) -> Result<MeshData, &'static str> {
    let mut points: Vec<[f32; 3]> = Vec::new();
    let mut material = None;
    let mut vertices = Vec::new();
    for line in text.lines() {
        let mut fields = line.split('#').next().unwrap_or("").split_whitespace();
        match fields.next() {
            Some("usemtl") => {
                material = fields.next().and_then(|name| match name {
                    "dune0" => Some(13), "dune1" => Some(14), "dune2" => Some(15),
                    _ => name.strip_prefix("veil")?.parse::<u8>().ok().filter(|&m| m<=12),
                });
            }
            Some("v") => {
                let mut p = [0.; 3];
                for x in &mut p {
                    *x = fields.next().and_then(|s| s.parse::<f32>().ok()).filter(|x| x.abs() <= 1e6).ok_or("Invalid OBJ position")?;
                }
                if points.len() >= 150_000 { return Err("Too many vertices"); }
                points.push(p);
            }
            Some("f") => {
                let face = fields.take(65).map(|token| {
                    token.split('/').next()?.parse::<usize>().ok()?.checked_sub(1).and_then(|i|points.get(i)).copied()
                }).collect::<Option<Vec<_>>>().ok_or("Invalid OBJ face index")?;
                if !(3..=64).contains(&face.len()) { return Err("Use triangles or convex polygons with 3–64 corners"); }
                for edge in face[1..].windows(2) {
                    if vertices.len() >= 300_000 {return Err("Maximum 100,000 triangles");}
                    let n = cross(sub(edge[0],face[0]),sub(edge[1],face[0]));
                    if dot(n,n) < 1e-20 {continue;}
                    for pos in [face[0],edge[0],edge[1]] {
                        vertices.push(Vertex {pos, normal: normalize(n), uv:material.map_or([f32::NAN;2], |m|[m as f32,-4500.])});
                    }
                }
            }
            _ => {}
        }
    }
    if vertices.is_empty(){return Err("The OBJ has no usable faces");}
    let mut indices:Vec<_> = (0..vertices.len() as u32).collect();
    if vertices.iter().all(|v| v.uv[1]==-4500.) {
        let mut bg = backdrop();
        let count=indices.len() as u32;
        vertices.append(&mut bg.vertices);
        indices.extend(bg.indices.iter().map(|i|i+count));
        return Ok(MeshData {vertices,indices,mesh_index_count:count});
    }
    Ok(finish(vertices,indices,false))
}
