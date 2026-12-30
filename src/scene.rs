//! Scene core FFI boundary.
//!
//! The math lives behind a flat C ABI so it can come from either:
//! * `blood/scene_core.blood`, compiled by the Blood compiler (`--features blood_core`), or
//! * the identical Rust fallback below (default), so `cargo run --release` works with no Blood install.
//!
//! Blood exports may not keep mutable globals, so the spring state is caller-owned
//! (`SceneState`) and passed by pointer. Nothing here allocates.

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct FrameInput {
    pub time: f32,
    pub dt: f32,
    /// Cursor in [-1, 1], +x right, +y up, relative to the wallpaper surface.
    pub mouse_x: f32,
    pub mouse_y: f32,
}

/// Exactly 80 bytes; uploaded verbatim to constant buffer b0.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct FrameUniforms {
    /// Row-major, row-vector convention (translation in elements 12..15).
    pub model_matrix: [f32; 16],
    pub fresnel_power: f32,
    pub morph_factor: f32,
    pub _pad: [f32; 2],
}

impl Default for FrameUniforms {
    fn default() -> Self {
        let mut m = [0.0f32; 16];
        m[0] = 1.0;
        m[5] = 1.0;
        m[10] = 1.0;
        m[15] = 1.0;
        Self { model_matrix: m, fresnel_power: 3.0, morph_factor: 0.0, _pad: [0.0; 2] }
    }
}

/// Spring-damper state, owned by the host (zeroed at start).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct SceneState {
    pub px: f32,
    pub py: f32,
    pub vx: f32,
    pub vy: f32,
}

const _: () = assert!(core::mem::size_of::<FrameUniforms>() == 80);
const _: () = assert!(core::mem::size_of::<FrameInput>() == 16);
const _: () = assert!(core::mem::size_of::<SceneState>() == 16);

#[cfg(feature = "blood_core")]
extern "C" {
    fn blood_step_scene(input: *const FrameInput, state: *mut SceneState, out: *mut FrameUniforms);
    fn blood_step_landscape(input: *const FrameInput, state: *mut SceneState, out: *mut FrameUniforms);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    Orbit,
    Bloom,
    Gyre,
    Pearls,
    Ripple,
    Twist,
}
impl Shape {
    #[cfg(test)]
    pub const ALL: [Self; 6] = [Self::Orbit, Self::Bloom, Self::Gyre, Self::Pearls, Self::Ripple, Self::Twist];
    pub fn name(self) -> &'static str {
        match self {
            Self::Orbit => "orbit",
            Self::Bloom => "bloom",
            Self::Gyre => "gyre",
            Self::Pearls => "pearls",
            Self::Ripple => "ripple",
            Self::Twist => "twist",
        }
    }
}

/// Which motion model drives the frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Floating hero object: spin, wobble, cursor tilt with inertia.
    Object,
    /// Landscape: camera parallax (near peaks slide more than the distant moon).
    Landscape,
    /// Moonlit ocean: same camera parallax as the landscape, animated sea.
    Ocean,
    /// Planets & Moon close-up (real texture maps); camera parallax from the landscape core.
    Space,
    Alpenglow,
    Crimson,
    Lagoon,
    Sora,
    Ember,
    Still,
    Moonveil,
    Opal,
    Sculpture(Shape),
}

impl Mode {
    pub const ALL: [Mode; 18] = [
        Mode::Alpenglow,
        Mode::Landscape,
        Mode::Ocean,
        Mode::Space,
        Mode::Object,
        Mode::Sculpture(Shape::Orbit),
        Mode::Sculpture(Shape::Bloom),
        Mode::Sculpture(Shape::Gyre),
        Mode::Sculpture(Shape::Pearls),
        Mode::Sculpture(Shape::Ripple),
        Mode::Sculpture(Shape::Twist),
        Mode::Crimson,
        Mode::Lagoon,
        Mode::Sora,
        Mode::Ember,
        Mode::Still,
        Mode::Moonveil,
        Mode::Opal,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Mode::Alpenglow => "alpenglow",
            Mode::Crimson => "crimson",
            Mode::Lagoon => "lagoon",
            Mode::Sora => "sora",
            Mode::Ember => "ember",
            Mode::Still => "still",
            Mode::Moonveil => "moonveil",
            Mode::Opal => "opal",
            Mode::Landscape => "landscape",
            Mode::Ocean => "ocean",
            Mode::Space => "space",
            Mode::Object => "object",
            Mode::Sculpture(shape) => shape.name(),
        }
    }

    pub fn from_name(s: &str) -> Option<Mode> {
        match s.trim().to_ascii_lowercase().as_str() {
            "alpenglow" => Some(Mode::Alpenglow),
            "landscape" | "mountains" => Some(Mode::Landscape),
            "ocean" | "sea" => Some(Mode::Ocean),
            "space" | "planets" | "planet" | "moon" => Some(Mode::Space),
            "object" | "model" => Some(Mode::Object),
            name => Self::ALL.into_iter().find(|m| m.name() == name),
        }
    }

    pub fn index(self) -> usize {
        Self::ALL.iter().position(|m| *m == self).unwrap_or(0)
    }

    pub fn backdrop(self) -> bool { matches!(self, Mode::Crimson | Mode::Alpenglow | Mode::Lagoon | Mode::Sora | Mode::Ember) }

    /// Scenes viewed from a camera standing in the world (sky, moon, time of day).
    pub fn is_vista(self) -> bool {
        matches!(self, Mode::Landscape | Mode::Ocean)
    }
}

/// Safe wrapper used by the render loop.
#[inline]
pub fn step(mode: Mode, input: &FrameInput, state: &mut SceneState, out: &mut FrameUniforms) {
    // SAFETY: all three pointers come from live references with C layout.
    unsafe {
        match mode {
            Mode::Object | Mode::Sculpture(_) | Mode::Still | Mode::Moonveil | Mode::Opal => blood_step_scene(input, state, out),
            Mode::Landscape | Mode::Ocean | Mode::Space | Mode::Alpenglow | Mode::Crimson | Mode::Lagoon | Mode::Sora | Mode::Ember => blood_step_landscape(input, state, out),
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Rust fallback. Must stay numerically identical to blood/scene_core.blood.
// ---------------------------------------------------------------------------------------------

#[cfg(not(feature = "blood_core"))]
#[no_mangle]
pub unsafe extern "C" fn blood_step_scene(input: *const FrameInput, state: *mut SceneState, out: *mut FrameUniforms) {
    if input.is_null() || state.is_null() || out.is_null() {
        return;
    }
    let inp = &*input;
    let st = &mut *state;
    *out = fallback::step_scene(inp, st);
}

#[cfg(not(feature = "blood_core"))]
#[no_mangle]
pub unsafe extern "C" fn blood_step_landscape(input: *const FrameInput, state: *mut SceneState, out: *mut FrameUniforms) {
    if input.is_null() || state.is_null() || out.is_null() {
        return;
    }
    let inp = &*input;
    let st = &mut *state;
    *out = fallback::step_landscape(inp, st);
}

#[cfg(not(feature = "blood_core"))]
mod fallback {
    use super::{FrameInput, FrameUniforms, SceneState};

    #[derive(Clone, Copy)]
    struct M3 {
        m00: f32,
        m01: f32,
        m02: f32,
        m10: f32,
        m11: f32,
        m12: f32,
        m20: f32,
        m21: f32,
        m22: f32,
    }

    #[inline]
    fn mul(a: M3, b: M3) -> M3 {
        M3 {
            m00: a.m00 * b.m00 + a.m01 * b.m10 + a.m02 * b.m20,
            m01: a.m00 * b.m01 + a.m01 * b.m11 + a.m02 * b.m21,
            m02: a.m00 * b.m02 + a.m01 * b.m12 + a.m02 * b.m22,
            m10: a.m10 * b.m00 + a.m11 * b.m10 + a.m12 * b.m20,
            m11: a.m10 * b.m01 + a.m11 * b.m11 + a.m12 * b.m21,
            m12: a.m10 * b.m02 + a.m11 * b.m12 + a.m12 * b.m22,
            m20: a.m20 * b.m00 + a.m21 * b.m10 + a.m22 * b.m20,
            m21: a.m20 * b.m01 + a.m21 * b.m11 + a.m22 * b.m21,
            m22: a.m20 * b.m02 + a.m21 * b.m12 + a.m22 * b.m22,
        }
    }

    // Row-vector rotations (v' = v * R).
    #[inline]
    fn rot_x(a: f32) -> M3 {
        let (s, c) = (a.sin(), a.cos());
        M3 { m00: 1.0, m01: 0.0, m02: 0.0, m10: 0.0, m11: c, m12: s, m20: 0.0, m21: -s, m22: c }
    }
    #[inline]
    fn rot_y(a: f32) -> M3 {
        let (s, c) = (a.sin(), a.cos());
        M3 { m00: c, m01: 0.0, m02: -s, m10: 0.0, m11: 1.0, m12: 0.0, m20: s, m21: 0.0, m22: c }
    }
    #[inline]
    fn rot_z(a: f32) -> M3 {
        let (s, c) = (a.sin(), a.cos());
        M3 { m00: c, m01: s, m02: 0.0, m10: -s, m11: c, m12: 0.0, m20: 0.0, m21: 0.0, m22: 1.0 }
    }

    /// Closed-form critically damped spring (frame-rate independent, unconditionally stable).
    #[inline]
    fn spring(x: f32, v: f32, target: f32, omega: f32, dt: f32) -> (f32, f32) {
        let delta = x - target;
        let temp = (v + omega * delta) * dt;
        let e = (-omega * dt).exp();
        let nv = (v - omega * temp) * e;
        let nx = target + (delta + temp) * e;
        (nx, nv)
    }

    pub fn step_scene(inp: &FrameInput, st: &mut SceneState) -> FrameUniforms {
        let t = inp.time;
        let dt = inp.dt.clamp(0.0, 0.1);
        let mx = inp.mouse_x.clamp(-1.0, 1.0);
        let my = inp.mouse_y.clamp(-1.0, 1.0);

        let omega = 4.5;
        let (px, vx) = spring(st.px, st.vx, mx, omega, dt);
        let (py, vy) = spring(st.py, st.vy, my, omega, dt);
        st.px = px;
        st.vx = vx;
        st.py = py;
        st.vy = vy;

        // Idle drift + cursor inertia (lean into the motion via velocity).
        let spin = t * 0.18;
        let yaw = px * 0.55 + vx * 0.09;
        let pitch = -py * 0.40 - vy * 0.07 + (t * 0.37).sin() * 0.12;
        let roll = (t * 0.23 + 1.3).sin() * 0.08 - vx * 0.05;

        let r = mul(mul(mul(rot_y(spin), rot_z(roll)), rot_x(pitch)), rot_y(yaw));

        let s = 1.0 + (t * 1.1).sin() * 0.008;
        let tx = (t * 0.31).sin() * 0.05 + px * 0.12;
        let ty = (t * 0.77).sin() * 0.06 + py * 0.08;
        let tz = (t * 0.31).cos() * 0.05;

        let speed2 = vx * vx + vy * vy;
        let fresnel = 3.2 + (t * 0.5).sin() * 0.35 - (speed2 * 0.6).min(1.2);
        let morph = (t * 0.08).fract();

        FrameUniforms {
            model_matrix: [
                r.m00 * s,
                r.m01 * s,
                r.m02 * s,
                0.0,
                r.m10 * s,
                r.m11 * s,
                r.m12 * s,
                0.0,
                r.m20 * s,
                r.m21 * s,
                r.m22 * s,
                0.0,
                tx,
                ty,
                tz,
                1.0,
            ],
            fresnel_power: fresnel,
            morph_factor: morph,
            _pad: [0.0; 2],
        }
    }

    /// Camera parallax for the landscape. The camera sits at the world origin; the returned
    /// matrix moves the world opposite to the camera, so distant geometry shifts less.
    pub fn step_landscape(inp: &FrameInput, st: &mut SceneState) -> FrameUniforms {
        let t = inp.time;
        let dt = inp.dt.clamp(0.0, 0.1);
        let mx = inp.mouse_x.clamp(-1.0, 1.0);
        let my = inp.mouse_y.clamp(-1.0, 1.0);

        let omega = 2.6; // heavier, cinematic camera
        let (px, vx) = spring(st.px, st.vx, mx, omega, dt);
        let (py, vy) = spring(st.py, st.vy, my, omega, dt);
        st.px = px;
        st.vx = vx;
        st.py = py;
        st.vy = vy;

        let yaw = -px * 0.035 - vx * 0.012;
        let pitch = py * 0.02 + (t * 0.11).sin() * 0.003;
        let roll = vx * 0.006;
        let r = mul(mul(rot_y(yaw), rot_x(pitch)), rot_z(roll));

        let cam_x = px * 1.6 + (t * 0.045).sin() * 0.5;
        let cam_y = py * 0.45 + (t * 0.07).sin() * 0.08;
        let cam_z = (t * 0.03).sin() * 0.6;

        let speed2 = vx * vx + vy * vy;
        let glow = 1.0 + (speed2 * 0.8).min(0.6);
        let morph = (t * 0.08).fract();

        FrameUniforms {
            model_matrix: [r.m00, r.m01, r.m02, 0.0, r.m10, r.m11, r.m12, 0.0, r.m20, r.m21, r.m22, 0.0, -cam_x, -cam_y, -cam_z, 1.0],
            fresnel_power: glow,
            morph_factor: morph,
            _pad: [0.0; 2],
        }
    }
}
