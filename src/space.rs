//! Planets & Moon close-up: real texture maps baked into the exe (see assets/space/CREDITS.txt).
//!
//! Each body becomes one RGBA texture: RGB = surface colour, A = an extra channel the shader
//! uses (Moon: LOLA elevation for crater relief; Earth: clouds; Mars: relief from albedo).
//! Earth's night lights and Saturn's rings ride in a second, smaller texture.
//! Only the visible body is decoded, once, when it is selected; the CPU copies are dropped.

use crate::imaging::{self, Image};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Body {
    Moon,
    Earth,
    Mars,
    Jupiter,
    Saturn,
    Venus,
    Neptune,
}

pub struct BodyInfo {
    /// Spin around its own axis (rad/s, wallpaper speed, not real time).
    pub spin: f32,
    /// Axial tilt (degrees, leaning right on screen).
    pub tilt: f32,
    /// Atmosphere rim colour and strength.
    pub atmo: [f32; 3],
    pub atmo_strength: f32,
    /// Relief strength from the A channel (0 = none).
    pub bump: f32,
    /// Ring inner / outer radius in planet radii.
    pub ring: Option<(f32, f32)>,
}

impl Body {
    pub const ALL: [Body; 7] = [Body::Moon, Body::Earth, Body::Mars, Body::Jupiter, Body::Saturn, Body::Venus, Body::Neptune];

    pub fn name(self) -> &'static str {
        match self {
            Body::Moon => "moon",
            Body::Earth => "earth",
            Body::Mars => "mars",
            Body::Jupiter => "jupiter",
            Body::Saturn => "saturn",
            Body::Venus => "venus",
            Body::Neptune => "neptune",
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Body::Moon => "The Moon (NASA LRO)",
            Body::Earth => "Earth",
            Body::Mars => "Mars",
            Body::Jupiter => "Jupiter",
            Body::Saturn => "Saturn",
            Body::Venus => "Venus",
            Body::Neptune => "Neptune",
        }
    }

    pub fn from_name(s: &str) -> Option<Body> {
        let s = s.trim().to_ascii_lowercase();
        Body::ALL.iter().copied().find(|b| b.name() == s)
    }

    pub fn index(self) -> usize {
        Body::ALL.iter().position(|b| *b == self).unwrap_or(0)
    }

    /// Shader id (Camera.body.x).
    pub fn id(self) -> f32 {
        self.index() as f32
    }

    pub fn info(self) -> BodyInfo {
        match self {
            Body::Moon => BodyInfo { spin: 0.0, tilt: 1.5, atmo: [0.0; 3], atmo_strength: 0.0, bump: 1.0, ring: None },
            Body::Earth => BodyInfo { spin: 0.028, tilt: 23.4, atmo: [0.30, 0.55, 1.0], atmo_strength: 1.0, bump: 0.0, ring: None },
            Body::Mars => BodyInfo { spin: 0.026, tilt: 25.2, atmo: [0.95, 0.55, 0.40], atmo_strength: 0.35, bump: 0.45, ring: None },
            Body::Jupiter => BodyInfo { spin: 0.05, tilt: 3.1, atmo: [0.95, 0.85, 0.70], atmo_strength: 0.3, bump: 0.0, ring: None },
            Body::Saturn => BodyInfo {
                spin: 0.045,
                tilt: 26.7,
                atmo: [0.95, 0.85, 0.60],
                atmo_strength: 0.25,
                bump: 0.0,
                ring: Some((1.24, 2.27)),
            },
            Body::Venus => BodyInfo { spin: -0.008, tilt: 2.6, atmo: [1.0, 0.85, 0.55], atmo_strength: 0.8, bump: 0.0, ring: None },
            Body::Neptune => BodyInfo { spin: 0.034, tilt: 28.3, atmo: [0.35, 0.60, 1.0], atmo_strength: 0.7, bump: 0.0, ring: None },
        }
    }
}

const MOON_COLOR: &[u8] = include_bytes!("../assets/space/moon_color.jpg");
const MOON_HEIGHT: &[u8] = include_bytes!("../assets/space/moon_height.jpg");
const EARTH_DAY: &[u8] = include_bytes!("../assets/space/earth_day.jpg");
const EARTH_CLOUDS: &[u8] = include_bytes!("../assets/space/earth_clouds.jpg");
const EARTH_NIGHT: &[u8] = include_bytes!("../assets/space/earth_night.jpg");
const MARS: &[u8] = include_bytes!("../assets/space/mars.jpg");
const JUPITER: &[u8] = include_bytes!("../assets/space/jupiter.jpg");
const SATURN: &[u8] = include_bytes!("../assets/space/saturn.jpg");
const SATURN_RING: &[u8] = include_bytes!("../assets/space/saturn_ring.png");
const VENUS: &[u8] = include_bytes!("../assets/space/venus.jpg");
const NEPTUNE: &[u8] = include_bytes!("../assets/space/neptune.jpg");

/// Bilinear sample of one channel, u/v in 0..1 (u wraps).
fn sample(img: &Image, u: f32, v: f32, ch: usize) -> f32 {
    let w = img.width as usize;
    let h = img.height as usize;
    let x = u.rem_euclid(1.0) * w as f32 - 0.5;
    let y = (v.clamp(0.0, 1.0) * h as f32 - 0.5).clamp(0.0, (h - 1) as f32);
    let x0 = x.floor();
    let y0 = y.floor();
    let fx = x - x0;
    let fy = y - y0;
    let xi = |x: f32| (x as isize).rem_euclid(w as isize) as usize;
    let yi = |y: f32| (y as usize).min(h - 1);
    let px = |x: usize, y: usize| img.rgba[(y * w + x) * 4 + ch] as f32;
    let (a, b) = (px(xi(x0), yi(y0)), px(xi(x0 + 1.0), yi(y0)));
    let (c, d) = (px(xi(x0), yi(y0 + 1.0)), px(xi(x0 + 1.0), yi(y0 + 1.0)));
    let top = a + (b - a) * fx;
    let bot = c + (d - c) * fx;
    top + (bot - top) * fy
}

/// Put `aux`'s red channel (resampled) into `base`'s alpha.
fn pack_alpha(base: &mut Image, aux: &Image) {
    let (w, h) = (base.width as usize, base.height as usize);
    for y in 0..h {
        let v = (y as f32 + 0.5) / h as f32;
        for x in 0..w {
            let u = (x as f32 + 0.5) / w as f32;
            base.rgba[(y * w + x) * 4 + 3] = sample(aux, u, v, 0).round().clamp(0.0, 255.0) as u8;
        }
    }
}

/// Albedo (+A channel) and the optional second texture for a body.
/// `max_edge` 2048 for the close-up, 1024 for the small moon in the vistas.
pub fn textures(body: Body, max_edge: u32) -> Result<(Image, Option<Image>), String> {
    let color = |bytes: &[u8]| imaging::load_bytes(bytes, max_edge);
    match body {
        Body::Moon => {
            let mut c = color(MOON_COLOR)?;
            let h = imaging::load_bytes(MOON_HEIGHT, 1024)?;
            pack_alpha(&mut c, &h);
            Ok((c, None))
        }
        Body::Earth => {
            let mut c = color(EARTH_DAY)?;
            let clouds = imaging::load_bytes(EARTH_CLOUDS, 1024)?;
            pack_alpha(&mut c, &clouds);
            let night = imaging::load_bytes(EARTH_NIGHT, 1024)?;
            Ok((c, Some(night)))
        }
        Body::Mars => {
            let mut c = color(MARS)?;
            // Relief from albedo: dark maria low, bright highlands high (a convincing cheat).
            for px in c.rgba.chunks_exact_mut(4) {
                px[3] = ((px[0] as u32 * 3 + px[1] as u32 * 6 + px[2] as u32) / 10) as u8;
            }
            Ok((c, None))
        }
        Body::Saturn => {
            let c = color(SATURN)?;
            let ring = imaging::load_bytes(SATURN_RING, 1024)?;
            Ok((c, Some(ring)))
        }
        Body::Jupiter => Ok((color(JUPITER)?, None)),
        Body::Venus => Ok((color(VENUS)?, None)),
        Body::Neptune => Ok((color(NEPTUNE)?, None)),
    }
}

/// Today's lunar phase angle in radians: 0 = new moon, PI = full (synodic month from a known
/// new moon, 2000-01-06 18:14 UTC). Good to a few hours, which is plenty for lighting.
pub fn moon_phase_angle() -> f32 {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0);
    const REF_NEW_MOON: f64 = 947_182_440.0; // 2000-01-06T18:14:00Z
    const SYNODIC: f64 = 29.530_588_853 * 86_400.0;
    let age = ((now - REF_NEW_MOON) / SYNODIC).rem_euclid(1.0);
    (age * std::f64::consts::TAU) as f32
}

/// Direction toward the sun as seen from the moon (camera looks +Z, so the sun behind the moon
/// is +Z at new moon and toward the viewer at full). Waxing moons are lit from the right.
/// A thin crescent is kept near new moon so the wallpaper never goes fully dark.
pub fn sun_dir_for_phase(angle: f32) -> [f32; 3] {
    let min = 0.55f32; // ~31 degrees: a slim crescent at the darkest
    let a = if angle < min {
        min
    } else if angle > std::f32::consts::TAU - min {
        std::f32::consts::TAU - min
    } else {
        angle
    };
    let (s, c) = a.sin_cos();
    let v = [s, 0.12, c];
    let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    [v[0] / l, v[1] / l, v[2] / l]
}

/// Fixed light for the planets: sun to the upper left, a little in front (about two-thirds lit).
pub const PLANET_SUN: [f32; 3] = [-0.85, 0.30, -0.43];
