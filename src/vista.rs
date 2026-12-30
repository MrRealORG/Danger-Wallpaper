//! Click-and-drag on the desktop, and where things sit in the vista scenes.
//!
//! * Press on the moon and drag: it follows the cursor across the sky, relights the mountains
//!   and the sea, and can set behind the ridges.
//! * Press on the clock and drag: same, so it can hide behind a peak.
//! * Floating object: drag to spin it; it keeps spinning and settles with inertia.
//!
//! The left button is polled with GetAsyncKeyState on frames we render anyway (no mouse hook),
//! and only a press that starts over the bare desktop counts. Nothing here allocates.

use crate::renderer::Projection;
use crate::scene::Mode;

/// Where a draggable thing sits: azimuth / elevation in degrees, seen from the camera.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AzEl {
    pub az: f32,
    pub el: f32,
}

impl AzEl {
    pub fn parse(v: &str) -> Option<Self> {
        let mut it = v.split(',').map(|s| s.trim().parse::<f32>());
        match (it.next(), it.next()) {
            (Some(Ok(az)), Some(Ok(el))) => Some(Self { az: az.clamp(-80.0, 80.0), el: el.clamp(-10.0, 75.0) }),
            _ => None,
        }
    }

    pub fn to_dir(self) -> [f32; 3] {
        let (az, el) = (self.az.to_radians(), self.el.to_radians());
        [el.cos() * az.sin(), el.sin(), el.cos() * az.cos()]
    }

    pub fn from_dir(d: [f32; 3]) -> Self {
        let l = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt().max(1e-6);
        Self { az: d[0].atan2(d[2]).to_degrees(), el: (d[1] / l).clamp(-1.0, 1.0).asin().to_degrees() }
    }
}

fn len3(v: [f32; 3]) -> f32 {
    (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt()
}

fn norm3(v: [f32; 3]) -> [f32; 3] {
    let l = len3(v).max(1e-6);
    [v[0] / l, v[1] / l, v[2] / l]
}

/// Distances, sizes and default spots per vista scene.
pub struct Layout {
    pub moon_dist: f32,
    pub moon_radius: f32,
    pub moon_default: AzEl,
    /// Lowest the moon may go (below the horizon = hidden behind the range / under the sea).
    pub moon_min_el: f32,
    pub clock_dist: f32,
    pub clock_height: f32,
    pub clock_default: AzEl,
}

pub fn layout(mode: Mode) -> Layout {
    let (mp, mr) = match mode {
        Mode::Ocean => (crate::mesh::OCEAN_MOON_POS, crate::mesh::OCEAN_MOON_RADIUS),
        _ => (crate::mesh::MOON_POS, crate::mesh::MOON_RADIUS),
    };
    match mode {
        Mode::Ocean | Mode::Space => Layout {
            moon_dist: len3(mp),
            moon_radius: mr,
            moon_default: AzEl::from_dir(mp),
            moon_min_el: -2.5,
            clock_dist: 215.0,
            clock_height: 13.0,
            clock_default: AzEl { az: 17.0, el: 9.0 },
        },
        _ => Layout {
            moon_dist: len3(mp),
            moon_radius: mr,
            moon_default: AzEl::from_dir(mp),
            moon_min_el: -4.0,
            clock_dist: 168.0,
            clock_height: 10.5,
            clock_default: AzEl { az: 15.0, el: 13.5 },
        },
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Grab {
    None,
    Moon,
    Clock,
    Spin,
}

/// Result of one interaction step.
#[derive(Clone, Copy, Debug, Default)]
pub struct Step {
    /// A drag just ended: persist the new spots.
    pub released: bool,
    /// Something is being dragged or still settling (keep the frame rate up).
    pub busy: bool,
}

pub struct Interact {
    grab: Grab,
    was_down: bool,
    moon: [f32; 3],
    moon_goal: [f32; 3],
    clock: [f32; 3],
    clock_goal: [f32; 3],
    last_px: (f32, f32),
    pub yaw: f32,
    pub pitch: f32,
    vel: (f32, f32),
}

impl Interact {
    pub fn new(mode: Mode, moon: Option<AzEl>, clock: Option<AzEl>) -> Self {
        let mut s = Self {
            grab: Grab::None,
            was_down: false,
            moon: [0.0, 0.0, 1.0],
            moon_goal: [0.0, 0.0, 1.0],
            clock: [0.0, 0.0, 1.0],
            clock_goal: [0.0, 0.0, 1.0],
            last_px: (0.0, 0.0),
            yaw: 0.0,
            pitch: 0.0,
            vel: (0.0, 0.0),
        };
        s.place(mode, moon, clock);
        s
    }

    /// Jump to saved (or default) spots, e.g. after a scene switch or "Reset positions".
    pub fn place(&mut self, mode: Mode, moon: Option<AzEl>, clock: Option<AzEl>) {
        let l = layout(mode);
        self.moon = moon.unwrap_or(l.moon_default).to_dir();
        self.moon_goal = self.moon;
        self.clock = clock.unwrap_or(l.clock_default).to_dir();
        self.clock_goal = self.clock;
        self.grab = Grab::None;
    }

    pub fn moon_azel(&self) -> AzEl {
        AzEl::from_dir(self.moon_goal)
    }

    pub fn clock_azel(&self) -> AzEl {
        AzEl::from_dir(self.clock_goal)
    }

    pub fn moon_world(&self, mode: Mode) -> [f32; 3] {
        let d = layout(mode).moon_dist;
        [self.moon[0] * d, self.moon[1] * d, self.moon[2] * d]
    }

    pub fn clock_world(&self, mode: Mode) -> [f32; 3] {
        let d = layout(mode).clock_dist;
        [self.clock[0] * d, self.clock[1] * d, self.clock[2] * d]
    }

    pub fn is_dragging(&self) -> bool {
        self.grab != Grab::None
    }

    /// `down`: left button held. `cursor`: screen pixels. `over_desktop`: the cursor is on the
    /// bare desktop (not a window or icon label we can't see through).
    #[allow(clippy::too_many_arguments)]
    pub fn step(
        &mut self,
        mode: Mode,
        down: bool,
        cursor: (f32, f32),
        over_desktop: bool,
        proj: &Projection,
        clock_cells: f32,
        clock_scale: f32,
        clock_visible: bool,
        dt: f32,
    ) -> Step {
        let mut out = Step::default();
        let pressed = down && !self.was_down;
        self.was_down = down;

        let sw = (proj.surface.right - proj.surface.left).max(1) as f32;
        let sh = (proj.surface.bottom - proj.surface.top).max(1) as f32;
        let ndc = (
            (cursor.0 - proj.surface.left as f32) / sw * 2.0 - 1.0,
            1.0 - (cursor.1 - proj.surface.top as f32) / sh * 2.0,
        );

        if pressed && over_desktop && !mode.backdrop() && !matches!(mode, Mode::Still | Mode::Moonveil) {
            self.grab = if matches!(mode, Mode::Object | Mode::Sculpture(_) | Mode::Opal | Mode::Space) {
                Grab::Spin
            } else if self.hits_moon(mode, ndc, proj) {
                Grab::Moon
            } else if clock_visible && self.hits_clock(mode, ndc, proj, clock_cells, clock_scale) {
                Grab::Clock
            } else {
                Grab::None
            };
            self.last_px = cursor;
        }
        if !down && self.grab != Grab::None {
            out.released = self.grab != Grab::Spin;
            self.grab = Grab::None;
        }

        // Cursor ray (camera at the origin; the small parallax offset is ignored for picking).
        let ray = norm3([ndc.0 / proj.xs, (ndc.1 - proj.oy) / proj.ys, 1.0]);
        let l = layout(mode);
        match self.grab {
            Grab::Moon => self.moon_goal = clamp_dir(ray, l.moon_min_el, 70.0),
            Grab::Clock => self.clock_goal = clamp_dir(ray, -6.0, 60.0),
            Grab::Spin => {
                let dx = cursor.0 - self.last_px.0;
                let dy = cursor.1 - self.last_px.1;
                self.last_px = cursor;
                let k = 0.012 / dt.max(1e-3);
                // Velocity follows the drag; released, it coasts down.
                self.vel = (dx * k * 0.35 + self.vel.0 * 0.65, dy * k * 0.35 + self.vel.1 * 0.65);
            }
            Grab::None => {}
        }

        // Smooth follow (critically damped feel, frame-rate independent).
        let a = 1.0 - (-14.0 * dt).exp();
        let mut moving = false;
        for (cur, goal) in [(&mut self.moon, self.moon_goal), (&mut self.clock, self.clock_goal)] {
            let d = [goal[0] - cur[0], goal[1] - cur[1], goal[2] - cur[2]];
            if len3(d) > 1e-5 {
                *cur = norm3([cur[0] + d[0] * a, cur[1] + d[1] * a, cur[2] + d[2] * a]);
                moving = true;
            }
        }

        // Object spin with inertia.
        if self.grab != Grab::Spin {
            let decay = (-2.2 * dt).exp();
            self.vel = (self.vel.0 * decay, self.vel.1 * decay);
        }
        if self.vel.0.abs() > 1e-3 || self.vel.1.abs() > 1e-3 {
            self.yaw = (self.yaw + self.vel.0 * dt) % std::f32::consts::TAU;
            self.pitch = (self.pitch + self.vel.1 * dt).clamp(-1.2, 1.2);
            moving = true;
        } else {
            self.vel = (0.0, 0.0);
        }

        out.busy = moving || self.grab != Grab::None;
        out
    }

    fn project(dir: [f32; 3], dist: f32, proj: &Projection) -> Option<(f32, f32, f32)> {
        let p = [dir[0] * dist, dir[1] * dist, dir[2] * dist];
        if p[2] < 1.0 {
            return None;
        }
        Some((p[0] * proj.xs / p[2], p[1] * proj.ys / p[2] + proj.oy, p[2]))
    }

    fn hits_moon(&self, mode: Mode, ndc: (f32, f32), proj: &Projection) -> bool {
        let l = layout(mode);
        let Some((x, y, z)) = Self::project(self.moon, l.moon_dist, proj) else { return false };
        let r = l.moon_radius * proj.ys / z * 1.5 + 0.02; // generous grab radius
        let aspect = proj.ys / proj.xs; // NDC x is squeezed by the aspect
        let dx = (ndc.0 - x) * aspect;
        let dy = ndc.1 - y;
        dx * dx + dy * dy <= r * r
    }

    fn hits_clock(&self, mode: Mode, ndc: (f32, f32), proj: &Projection, cells: f32, size:f32) -> bool {
        let l = layout(mode);
        let Some((x, y, z)) = Self::project(self.clock, l.clock_dist, proj) else { return false };
        let hh = l.clock_height * size * proj.ys / z * 0.5 + 0.02;
        let hw = l.clock_height * size * cells * 0.62 * proj.xs / z * 0.5 + 0.02;
        (ndc.0 - x).abs() <= hw && (ndc.1 - y).abs() <= hh
    }
}

fn clamp_dir(d: [f32; 3], min_el: f32, max_el: f32) -> [f32; 3] {
    let mut a = AzEl::from_dir(d);
    a.el = a.el.clamp(min_el, max_el);
    a.az = a.az.clamp(-75.0, 75.0);
    a.to_dir()
}

/// Spin the object: rotate the model's 3x3 part by yaw (around Y) then pitch (around X),
/// after the scene core's own motion. Translation is untouched.
pub fn apply_spin(m: &mut [f32; 16], yaw: f32, pitch: f32) {
    if yaw == 0.0 && pitch == 0.0 {
        return;
    }
    let (sy, cy) = yaw.sin_cos();
    let (sp, cp) = pitch.sin_cos();
    // Row-vector convention: v' = v * M * R, R = Ry * Rx.
    let r = [[cy, sy * sp, -sy * cp], [0.0, cp, sp], [sy, -cy * sp, cy * cp]];
    for row in 0..3 {
        let a = [m[row * 4], m[row * 4 + 1], m[row * 4 + 2]];
        for col in 0..3 {
            m[row * 4 + col] = a[0] * r[0][col] + a[1] * r[1][col] + a[2] * r[2][col];
        }
    }
}
