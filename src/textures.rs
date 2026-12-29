//! Procedural textures generated once at startup (no image decoder, no asset files needed).
//!
//! * MatCap: a studio light probe rendered analytically onto a sphere (softboxes, rim, floor bounce).
//! * Normal map: tileable fine "hammered" micro-surface with a CPU-built mip chain.

use std::f32::consts::PI;

pub const MATCAP_SIZE: u32 = 512;
pub const NORMAL_SIZE: u32 = 256;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Material {
    Ceramic,
    Chrome,
    Glass,
    Gold,
}

impl Material {
    pub fn from_arg(s: &str) -> Option<Self> {
        match s.to_ascii_lowercase().as_str() {
            "ceramic" | "porcelain" => Some(Self::Ceramic),
            "chrome" | "metal" => Some(Self::Chrome),
            "glass" => Some(Self::Glass),
            "gold" => Some(Self::Gold),
            _ => None,
        }
    }

    pub const ALL: [Material; 4] = [Self::Ceramic, Self::Chrome, Self::Glass, Self::Gold];

    pub fn display_name(self) -> &'static str {
        match self {
            Self::Ceramic => "Ceramic",
            Self::Chrome => "Chrome",
            Self::Glass => "Glass",
            Self::Gold => "Gold",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Ceramic => "ceramic",
            Self::Chrome => "chrome",
            Self::Glass => "glass",
            Self::Gold => "gold",
        }
    }

    pub fn index(self) -> usize {
        Self::ALL.iter().position(|m| *m == self).unwrap_or(0)
    }

    /// (rim rgb, normal strength, background top, background bottom)
    pub fn palette(self) -> ([f32; 3], f32, [f32; 3], [f32; 3]) {
        match self {
            Self::Ceramic => ([0.55, 0.62, 0.75], 0.10, [0.075, 0.080, 0.095], [0.018, 0.019, 0.024]),
            Self::Chrome => ([0.45, 0.55, 0.70], 0.18, [0.050, 0.058, 0.072], [0.010, 0.011, 0.015]),
            Self::Glass => ([0.60, 0.85, 1.00], 0.06, [0.030, 0.050, 0.075], [0.006, 0.010, 0.018]),
            Self::Gold => ([1.00, 0.78, 0.45], 0.22, [0.070, 0.058, 0.048], [0.016, 0.012, 0.010]),
        }
    }
}

struct Light {
    dir: [f32; 3],
    color: [f32; 3],
    /// Specular exponent for the lobe.
    sharp: f32,
}

fn norm3(v: [f32; 3]) -> [f32; 3] {
    let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt().max(1e-8);
    [v[0] / l, v[1] / l, v[2] / l]
}

fn dot3(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Rectangular softbox in reflection space: crisp-edged studio highlight, the hallmark of product renders.
fn softbox(r: [f32; 3], center: [f32; 3], half_w: f32, half_h: f32, feather: f32) -> f32 {
    let c = norm3(center);
    // Build a basis around the softbox direction.
    let up = if c[1].abs() > 0.9 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] };
    let xa = norm3([up[1] * c[2] - up[2] * c[1], up[2] * c[0] - up[0] * c[2], up[0] * c[1] - up[1] * c[0]]);
    let ya = [c[1] * xa[2] - c[2] * xa[1], c[2] * xa[0] - c[0] * xa[2], c[0] * xa[1] - c[1] * xa[0]];
    let d = dot3(r, c);
    if d <= 0.0 {
        return 0.0;
    }
    let px = dot3(r, xa) / d;
    let py = dot3(r, ya) / d;
    let fx = 1.0 - smoothstep(half_w - feather, half_w + feather, px.abs());
    let fy = 1.0 - smoothstep(half_h - feather, half_h + feather, py.abs());
    fx * fy
}

fn to_u8(v: f32) -> u8 {
    // Filmic-ish shoulder so highlights roll off instead of clipping, then gamma 2.2.
    let x = v.max(0.0);
    let t = x / (1.0 + x * 0.35) * 1.18;
    (t.min(1.0).powf(1.0 / 2.2) * 255.0 + 0.5) as u8
}

/// RGBA8 MatCap, MATCAP_SIZE^2. Sphere normal: +x right, +y up, +z toward the viewer.
pub fn build_matcap(material: Material) -> Vec<u8> {
    let n = MATCAP_SIZE as usize;
    let mut out = vec![0u8; n * n * 4];

    let (base, spec_tint, diffuse_amt, spec_amt, env_amt): ([f32; 3], [f32; 3], f32, f32, f32) = match material {
        Material::Ceramic => ([0.66, 0.66, 0.69], [1.0, 1.0, 1.0], 0.60, 0.9, 0.08),
        Material::Chrome => ([0.03, 0.032, 0.036], [1.0, 1.0, 1.0], 0.04, 1.5, 0.75),
        Material::Glass => ([0.02, 0.035, 0.05], [0.85, 0.95, 1.0], 0.02, 1.8, 0.35),
        Material::Gold => ([0.60, 0.33, 0.07], [1.0, 0.70, 0.32], 0.22, 1.4, 0.70),
    };

    let lights = [
        Light { dir: [-0.55, 0.65, 0.52], color: [1.00, 0.97, 0.92], sharp: 60.0 }, // key
        Light { dir: [0.70, 0.25, 0.45], color: [0.35, 0.42, 0.55], sharp: 30.0 },  // cool fill
        Light { dir: [0.10, -0.85, 0.30], color: [0.20, 0.16, 0.12], sharp: 8.0 },  // floor bounce
    ];

    for y in 0..n {
        for x in 0..n {
            let fx = (x as f32 + 0.5) / n as f32 * 2.0 - 1.0;
            let fy = 1.0 - (y as f32 + 0.5) / n as f32 * 2.0;
            let rr = fx * fx + fy * fy;
            // Extend slightly past the unit circle so bilinear sampling at the rim stays clean.
            let rr_c = rr.min(0.9995);
            let nz = (1.0 - rr_c).sqrt();
            let nrm = norm3([fx, fy, nz]);
            // Reflection of the view ray (0,0,-1) about the normal.
            let refl = [2.0 * nrm[2] * nrm[0], 2.0 * nrm[2] * nrm[1], 2.0 * nrm[2] * nrm[2] - 1.0];

            let mut c = [0.0f32; 3];

            // Hemispherical ambient: warm floor, cool sky.
            let sky = nrm[1] * 0.5 + 0.5;
            for k in 0..3 {
                let amb = [0.10, 0.11, 0.13][k] * sky + [0.05, 0.04, 0.035][k] * (1.0 - sky);
                c[k] += base[k] * amb * 1.4;
            }

            for l in &lights {
                let ld = norm3(l.dir);
                let ndl = dot3(nrm, ld).max(0.0);
                // Wrapped diffuse for a soft ceramic falloff.
                let wrap = ((dot3(nrm, ld) + 0.25) / 1.25).max(0.0);
                let rdl = dot3(refl, ld).max(0.0);
                let spec = rdl.powf(l.sharp);
                for k in 0..3 {
                    c[k] += base[k] * l.color[k] * (wrap * diffuse_amt + ndl * 0.05);
                    c[k] += spec_tint[k] * l.color[k] * spec * spec_amt * 0.35;
                }
            }

            // Studio softboxes (reflected): big key strip upper-left, thin kicker right, top panel.
            let sb = softbox(refl, [-0.45, 0.55, 0.70], 0.55, 0.22, 0.05) * 2.2
                + softbox(refl, [0.80, 0.10, 0.55], 0.06, 0.70, 0.03) * 1.4
                + softbox(refl, [0.0, 0.95, 0.25], 0.65, 0.12, 0.08) * 0.9;
            // Dark horizon band and floor reflection, which read as "real studio" on metals.
            let horizon = 1.0 - smoothstep(0.0, 0.18, refl[1].abs());
            let floor = smoothstep(-0.2, -0.8, refl[1]);
            let env = sb + 0.025 * (1.0 - horizon) + floor * 0.06;
            for k in 0..3 {
                c[k] += spec_tint[k] * env * (env_amt + spec_amt * 0.25);
            }

            // Fresnel boost toward the silhouette (glass / metal look).
            let fres = (1.0 - nz).powf(3.0);
            for k in 0..3 {
                c[k] += spec_tint[k] * fres * env_amt * 0.35;
            }

            // Glass: thin bright caustic-like inner rim.
            if material == Material::Glass {
                let ring = (-(rr.sqrt() - 0.86).powi(2) * 900.0).exp();
                for k in 0..3 {
                    c[k] += [0.55, 0.80, 1.0][k] * ring * 0.55;
                }
            }

            let i = (y * n + x) * 4;
            out[i] = to_u8(c[0]);
            out[i + 1] = to_u8(c[1]);
            out[i + 2] = to_u8(c[2]);
            out[i + 3] = 255;
        }
    }
    out
}

// ---------------------------------------------------------------------------------------------
// Normal map
// ---------------------------------------------------------------------------------------------

fn hash(x: i32, y: i32) -> f32 {
    let mut h = (x as u32).wrapping_mul(0x8da6_b343) ^ (y as u32).wrapping_mul(0xd816_3841);
    h = (h ^ (h >> 13)).wrapping_mul(0x5bd1_e995);
    h ^= h >> 15;
    (h & 0x00ff_ffff) as f32 / 16_777_215.0
}

/// Tileable value noise with period `p` cells.
fn vnoise(x: f32, y: f32, p: i32) -> f32 {
    let xi = x.floor() as i32;
    let yi = y.floor() as i32;
    let xf = x - xi as f32;
    let yf = y - yi as f32;
    let u = xf * xf * (3.0 - 2.0 * xf);
    let v = yf * yf * (3.0 - 2.0 * yf);
    let w = |a: i32| a.rem_euclid(p);
    let a = hash(w(xi), w(yi));
    let b = hash(w(xi + 1), w(yi));
    let c = hash(w(xi), w(yi + 1));
    let d = hash(w(xi + 1), w(yi + 1));
    a + (b - a) * u + (c - a) * v + (a - b - c + d) * u * v
}

/// Mip chain of a tileable RGBA8 normal map. Returns (levels, each level's bytes).
pub fn build_normal_map() -> Vec<Vec<u8>> {
    let n = NORMAL_SIZE as usize;
    let mut height = vec![0f32; n * n];
    for y in 0..n {
        for x in 0..n {
            let u = x as f32 / n as f32;
            let v = y as f32 / n as f32;
            // Hammered dimples (cellular-ish via abs of noise) + fine grain.
            let mut h = 0.0;
            h += (vnoise(u * 8.0, v * 8.0, 8) - 0.5).abs() * 0.9;
            h += (vnoise(u * 16.0, v * 16.0, 16) - 0.5) * 0.35;
            h += (vnoise(u * 64.0, v * 64.0, 64) - 0.5) * 0.08;
            // A whisper of anisotropic brushing.
            h += ((v * 96.0 * 2.0 * PI).sin() * 0.5 + 0.5) * 0.02;
            height[y * n + x] = h;
        }
    }

    let mut level0 = vec![0u8; n * n * 4];
    let strength = 2.2;
    for y in 0..n {
        for x in 0..n {
            let hl = height[y * n + (x + n - 1) % n];
            let hr = height[y * n + (x + 1) % n];
            let hd = height[((y + n - 1) % n) * n + x];
            let hu = height[((y + 1) % n) * n + x];
            let dx = (hr - hl) * strength;
            let dy = (hu - hd) * strength;
            let nrm = norm3([-dx, -dy, 1.0]);
            let i = (y * n + x) * 4;
            level0[i] = ((nrm[0] * 0.5 + 0.5) * 255.0 + 0.5) as u8;
            level0[i + 1] = ((nrm[1] * 0.5 + 0.5) * 255.0 + 0.5) as u8;
            level0[i + 2] = ((nrm[2] * 0.5 + 0.5) * 255.0 + 0.5) as u8;
            level0[i + 3] = 255;
        }
    }

    let mut levels = vec![level0];
    let mut size = n;
    while size > 1 {
        let half = size / 2;
        let prev = levels.last().expect("mip level");
        let mut next = vec![0u8; half * half * 4];
        for y in 0..half {
            for x in 0..half {
                // Average decoded vectors, renormalize (keeps distant surfaces from going flat-wrong).
                let mut acc = [0f32; 3];
                for (ox, oy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                    let i = ((y * 2 + oy) * size + (x * 2 + ox)) * 4;
                    for k in 0..3 {
                        acc[k] += prev[i + k] as f32 / 255.0 * 2.0 - 1.0;
                    }
                }
                let v = norm3(acc);
                let i = (y * half + x) * 4;
                next[i] = ((v[0] * 0.5 + 0.5) * 255.0 + 0.5) as u8;
                next[i + 1] = ((v[1] * 0.5 + 0.5) * 255.0 + 0.5) as u8;
                next[i + 2] = ((v[2] * 0.5 + 0.5) * 255.0 + 0.5) as u8;
                next[i + 3] = 255;
            }
        }
        levels.push(next);
        size = half;
    }
    levels
}
