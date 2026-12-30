//! Settings file: `blood-wallpaper.ini` beside the exe. Plain `key = value` lines, `#` comments.
//! Created with defaults on first run; rewritten by the Settings window, the tray and drags.
//! Saving it in any editor applies it instantly. No parsing crates: a few dozen lines.

use crate::textures::Material;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug)]
pub struct Settings {
    /// Selected wallpaper.
    pub scene: crate::scene::Mode,
    /// Sky for landscape / ocean: follow the local clock, or pin one time of day.
    pub sky: crate::sky::SkyMode,
    /// `.glb` to show; empty = `model.glb` beside the exe, else the procedural torus knot.
    pub model: Option<PathBuf>,
    pub material: Material,
    /// Your own MatCap image (PNG/JPG, square). Overrides the material's built-in MatCap.
    pub matcap: Option<PathBuf>,
    /// Your own tangent-space normal map (PNG/JPG, tileable).
    pub normal_map: Option<PathBuf>,
    /// Anti-aliasing samples: 1 (off), 2, 4 or 8. Falls back automatically if unsupported.
    pub msaa: u32,
    pub active_fps: f64,
    pub idle_fps: f64,
    /// Object size relative to the primary monitor's height (0.2 to 0.9).
    pub object_size: f32,
    /// Normal-map strength (0 = smooth). Empty = material default.
    pub normal_strength: Option<f32>,
    pub rim_color: Option<[f32; 3]>,
    pub bg_top: Option<[f32; 3]>,
    pub bg_bottom: Option<[f32; 3]>,
    /// Clock and Windows unlock transition.
    pub clock_style: crate::clock::Style,
    pub clock_date: bool,
    pub clock_size: f32,
    pub unlock_animation: bool,
    pub clock: bool,
    pub clock_seconds: bool,
    pub clock_24h: bool,
    pub shooting_stars: bool,
    pub clouds: bool,
    pub aurora: bool,
    /// Where you dragged the moon / clock, per scene (azimuth, elevation in degrees).
    pub moon_mountains: Option<crate::vista::AzEl>,
    pub moon_ocean: Option<crate::vista::AzEl>,
    pub clock_mountains: Option<crate::vista::AzEl>,
    pub clock_ocean: Option<crate::vista::AzEl>,
    /// Planets & Moon scene: which body and how big (fraction of the primary monitor's height;
    /// above 1 is a true close-up that overflows the screen).
    pub body: crate::space::Body,
    pub body_size: f32,
    /// Moon lighting: None = tonight's real phase, else a fixed phase angle (radians).
    pub moon_phase: Option<f32>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            scene: crate::scene::Mode::Alpenglow,
            sky: crate::sky::SkyMode::Auto,
            model: None,
            material: Material::Ceramic,
            matcap: None,
            normal_map: None,
            msaa: 4,
            active_fps: 60.0,
            idle_fps: 30.0,
            object_size: 0.45,
            normal_strength: None,
            rim_color: None,
            bg_top: None,
            bg_bottom: None,
            clock: true,
            clock_style: crate::clock::Style::Glass,
            clock_date: true,
            clock_size: 1.0,
            unlock_animation: true,
            clock_seconds: false,
            clock_24h: true,
            shooting_stars: true,
            clouds: true,
            aurora: false,
            moon_mountains: None,
            moon_ocean: None,
            clock_mountains: None,
            clock_ocean: None,
            body: crate::space::Body::Moon,
            body_size: 0.85,
            moon_phase: None,
        }
    }
}

fn parse_bool(v: &str, default: bool) -> bool {
    match v.trim().to_ascii_lowercase().as_str() {
        "1" | "true" | "yes" | "on" => true,
        "0" | "false" | "no" | "off" => false,
        _ => default,
    }
}

fn azel_str(a: &Option<crate::vista::AzEl>) -> String {
    match a {
        Some(a) => format!("{:.2}, {:.2}", a.az, a.el),
        None => String::new(),
    }
}

pub fn exe_dir() -> PathBuf {
    std::env::current_exe().ok().and_then(|e| e.parent().map(Path::to_path_buf)).unwrap_or_else(|| PathBuf::from("."))
}

pub fn settings_path() -> PathBuf {
    static PATH: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    PATH.get_or_init(|| {
        let local = exe_dir().join("blood-wallpaper.ini");
        // Prefer portable settings. If the executable lives under Program Files,
        // keep a writable copy for the current user and watch that directory.
        let writable = if local.exists() {
            std::fs::OpenOptions::new().write(true).open(&local).is_ok()
        } else {
            std::fs::OpenOptions::new().write(true).create_new(true).open(&local).is_ok()
        };
        if writable {
            return local;
        }
        let Some(root) = std::env::var_os("LOCALAPPDATA") else {
            return local;
        };
        let dir = PathBuf::from(root).join("Blood Wallpaper");
        let _ = std::fs::create_dir_all(&dir);
        let user = dir.join("blood-wallpaper.ini");
        if !user.exists() && local.is_file() {
            let _ = std::fs::copy(&local, &user);
        }
        user
    })
    .clone()
}

fn resolve(p: &str) -> Option<PathBuf> {
    let p = p.trim().trim_matches('"');
    if p.is_empty() {
        return None;
    }
    let pb = PathBuf::from(p);
    Some(if pb.is_absolute() { pb } else { exe_dir().join(pb) })
}

/// `#RRGGBB` or `r, g, b` in 0..1.
fn parse_color(v: &str) -> Option<[f32; 3]> {
    let v = v.trim();
    if v.is_empty() {
        return None;
    }
    if let Some(hex) = v.strip_prefix('#') {
        if hex.len() == 6 {
            let c = u32::from_str_radix(hex, 16).ok()?;
            let f = |b: u32| b as f32 / 255.0;
            return Some([f((c >> 16) & 255), f((c >> 8) & 255), f(c & 255)]);
        }
        return None;
    }
    let mut it = v.split(',').map(|s| s.trim().parse::<f32>());
    match (it.next(), it.next(), it.next()) {
        (Some(Ok(r)), Some(Ok(g)), Some(Ok(b))) => Some([r, g, b]),
        _ => None,
    }
}

fn color_str(c: &Option<[f32; 3]>) -> String {
    match c {
        Some([r, g, b]) => format!(
            "#{:02X}{:02X}{:02X}",
            (r.clamp(0.0, 1.0) * 255.0 + 0.5) as u8,
            (g.clamp(0.0, 1.0) * 255.0 + 0.5) as u8,
            (b.clamp(0.0, 1.0) * 255.0 + 0.5) as u8
        ),
        None => String::new(),
    }
}

fn path_str(p: &Option<PathBuf>) -> String {
    match p {
        Some(p) => {
            let dir = exe_dir();
            p.strip_prefix(&dir).unwrap_or(p).display().to_string()
        }
        None => String::new(),
    }
}

pub const PHASES: [(&str, Option<f32>); 5] = [
    ("real", None),
    ("full", Some(std::f32::consts::PI)),
    ("gibbous", Some(2.3)),
    ("half", Some(std::f32::consts::FRAC_PI_2)),
    ("crescent", Some(0.85)),
];

fn parse_phase(v: &str) -> Option<f32> {
    let v = v.trim().to_ascii_lowercase();
    PHASES.iter().find(|p| p.0 == v).and_then(|p| p.1)
}

fn phase_str(p: Option<f32>) -> &'static str {
    PHASES
        .iter()
        .find(|x| match (x.1, p) {
            (None, None) => true,
            (Some(a), Some(b)) => (a - b).abs() < 1e-3,
            _ => false,
        })
        .map(|x| x.0)
        .unwrap_or("real")
}

fn onoff(b: bool) -> &'static str {
    if b {
        "on"
    } else {
        "off"
    }
}

impl Settings {
    /// Saved moon / clock spots for a vista scene.
    pub fn spots(&self, mode: crate::scene::Mode) -> (Option<crate::vista::AzEl>, Option<crate::vista::AzEl>) {
        match mode {
            crate::scene::Mode::Ocean => (self.moon_ocean, self.clock_ocean),
            _ => (self.moon_mountains, self.clock_mountains),
        }
    }

    pub fn set_spots(&mut self, mode: crate::scene::Mode, moon: Option<crate::vista::AzEl>, clock: Option<crate::vista::AzEl>) {
        match mode {
            crate::scene::Mode::Ocean => {
                self.moon_ocean = moon;
                self.clock_ocean = clock;
            }
            crate::scene::Mode::Landscape => {
                self.moon_mountains = moon;
                self.clock_mountains = clock;
            }
            crate::scene::Mode::Object | crate::scene::Mode::Sculpture(_) | crate::scene::Mode::Space | crate::scene::Mode::Alpenglow | crate::scene::Mode::Crimson | crate::scene::Mode::Lagoon | crate::scene::Mode::Sora | crate::scene::Mode::Ember | crate::scene::Mode::Still | crate::scene::Mode::Moonveil | crate::scene::Mode::Opal => {}
        }
    }

    /// Load the file, creating it with defaults when missing.
    pub fn load_or_create() -> Self {
        let path = settings_path();
        match std::fs::read_to_string(&path) {
            Ok(text) if !text.is_empty() => Self::parse(&text),
            _ => {
                let s = Self::default();
                s.save();
                s
            }
        }
    }

    pub fn parse(text: &str) -> Self {
        let mut s = Self::default();
        for line in text.lines() {
            let line = line.trim_start();
            if line.starts_with('#') {
                continue;
            }
            let Some((k, _)) = line.split_once('=') else { continue };
            let key = k.trim().to_ascii_lowercase();
            let raw_val = text_value(text, &key);
            let v = raw_val.as_deref().unwrap_or("").trim();
            match key.as_str() {
                "scene" => s.scene = crate::scene::Mode::from_name(v).unwrap_or(s.scene),
                "sky" => s.sky = crate::sky::SkyMode::from_name(v).unwrap_or(s.sky),
                "model" => s.model = resolve(v),
                "material" => s.material = Material::from_arg(v).unwrap_or(s.material),
                "matcap" => s.matcap = resolve(v),
                "normal_map" => s.normal_map = resolve(v),
                "msaa" => s.msaa = v.parse().map(|n: u32| n.clamp(1, 8)).unwrap_or(s.msaa),
                "active_fps" => s.active_fps = v.parse().map(|f: f64| f.clamp(10.0, 240.0)).unwrap_or(s.active_fps),
                "idle_fps" => s.idle_fps = v.parse().map(|f: f64| f.clamp(5.0, 120.0)).unwrap_or(s.idle_fps),
                "object_size" => s.object_size = v.parse().map(|f: f32| f.clamp(0.2, 0.9)).unwrap_or(s.object_size),
                "normal_strength" => s.normal_strength = v.parse().ok().map(|f: f32| f.clamp(0.0, 1.0)),
                "rim_color" => s.rim_color = parse_color(v),
                "bg_top" => s.bg_top = parse_color(v),
                "bg_bottom" => s.bg_bottom = parse_color(v),
                "clock_style" => s.clock_style = crate::clock::Style::parse(v),
                "clock_date" => s.clock_date = parse_bool(v, s.clock_date),
                "clock_size" => s.clock_size = v.parse::<f32>().ok().filter(|x| x.is_finite()).unwrap_or(1.0).clamp(0.4, 1.65),
                "unlock_animation" => s.unlock_animation = parse_bool(v, s.unlock_animation),
                "clock" => s.clock = parse_bool(v, s.clock),
                "clock_seconds" => s.clock_seconds = parse_bool(v, s.clock_seconds),
                "clock_24h" => s.clock_24h = parse_bool(v, s.clock_24h),
                "shooting_stars" => s.shooting_stars = parse_bool(v, s.shooting_stars),
                "clouds" => s.clouds = parse_bool(v, s.clouds),
                "aurora" => s.aurora = parse_bool(v, s.aurora),
                "moon_mountains" => s.moon_mountains = crate::vista::AzEl::parse(v),
                "moon_ocean" => s.moon_ocean = crate::vista::AzEl::parse(v),
                "clock_mountains" => s.clock_mountains = crate::vista::AzEl::parse(v),
                "clock_ocean" => s.clock_ocean = crate::vista::AzEl::parse(v),
                "body" | "planet" => s.body = crate::space::Body::from_name(v).unwrap_or(s.body),
                "body_size" => s.body_size = v.parse().map(|f: f32| f.clamp(0.25, 2.5)).unwrap_or(s.body_size),
                "moon_phase" => s.moon_phase = parse_phase(v),
                _ => {}
            }
        }
        if s.idle_fps > s.active_fps {
            s.idle_fps = s.active_fps;
        }
        s
    }

    pub(crate) fn serialize(&self) -> String {
        format!(
            "# Blood Wallpaper settings. Tray > Settings is the easy way; saving this file applies it instantly.\n\
             # Paths may be absolute or relative to this file. Leave a value empty for the default.\n\
             \n\
             # orbit | bloom | gyre | pearls | ripple | twist | alpenglow | landscape (mountains + moon) | ocean (moonlit sea) | space (planets & moon close-up) | object (your .glb)\n\
             scene = {}\n\
             # space scene: moon | earth | mars | jupiter | saturn | venus | neptune\n\
             body = {}\n\
             # space scene size: fraction of screen height (0.85 fills it; 1.5 = huge close-up)\n\
             body_size = {}\n\
             # moon lighting: real (tonight's phase) | full | half | crescent | gibbous\n\
             moon_phase = {}\n\
             # auto (follows your clock: dawn, day, sunset, night) | night | dawn | day | dusk\n\
             sky = {}\n\
             # .glb model for scene = object (empty = model.glb beside the exe, else the torus knot)\n\
             model = {}\n\
             # ceramic | chrome | glass | gold\n\
             material = {}\n\
             # your own MatCap image (PNG/JPG). Overrides the material's built-in one\n\
             matcap = {}\n\
             # your own tileable normal map (PNG/JPG)\n\
             normal_map = {}\n\
             # 0..1, empty = material default\n\
             normal_strength = {}\n\
             \n\
             # anti-aliasing samples: 1 (off), 2, 4, 8\n\
             msaa = {}\n\
             active_fps = {}\n\
             idle_fps = {}\n\
             # object height as a fraction of the primary monitor (0.2 to 0.9)\n\
             object_size = {}\n\
             \n\
             # colours as #RRGGBB (empty = material default)\n\
             rim_color = {}\n\
             bg_top = {}\n\
             bg_bottom = {}\n\
             \n\
             # Clock style: glass | pearl | digital (3D in mountains and ocean)\n\
             clock_style = {}\n\
             clock_date = {}\n\
             clock_size = {}\n\
             unlock_animation = {}\n\
             clock = {}\n\
             clock_seconds = {}\n\
             clock_24h = {}\n\
             shooting_stars = {}\n\
             clouds = {}\n\
             aurora = {}\n\
             \n\
             # where you dragged things: azimuth, elevation in degrees (empty = default spot)\n\
             moon_mountains = {}\n\
             moon_ocean = {}\n\
             clock_mountains = {}\n\
             clock_ocean = {}\n",
            self.scene.name(),
            self.body.name(),
            self.body_size,
            phase_str(self.moon_phase),
            self.sky.name(),
            path_str(&self.model),
            self.material.name(),
            path_str(&self.matcap),
            path_str(&self.normal_map),
            self.normal_strength.map(|f| f.to_string()).unwrap_or_default(),
            self.msaa,
            self.active_fps,
            self.idle_fps,
            self.object_size,
            color_str(&self.rim_color),
            color_str(&self.bg_top),
            color_str(&self.bg_bottom),
            self.clock_style.name(),
            onoff(self.clock_date),
            self.clock_size,
            onoff(self.unlock_animation),
            onoff(self.clock),
            onoff(self.clock_seconds),
            onoff(self.clock_24h),
            onoff(self.shooting_stars),
            onoff(self.clouds),
            onoff(self.aurora),
            azel_str(&self.moon_mountains),
            azel_str(&self.moon_ocean),
            azel_str(&self.clock_mountains),
            azel_str(&self.clock_ocean),
        )
    }

    pub fn save(&self) {
        if let Err(e) = std::fs::write(settings_path(), self.serialize()) {
            crate::log(&format!("could not write settings: {e}"));
            static WARNED: std::sync::Once = std::sync::Once::new();
            WARNED.call_once(|| {
                crate::lock_screen::notice(
                    &format!("Could not save settings to {}. {e}", settings_path().display()),
                    windows::Win32::UI::WindowsAndMessaging::MB_ICONWARNING,
                )
            });
        }
    }
}

/// Value of `key` taken from the raw line, so `#RRGGBB` colours survive comment stripping.
fn text_value(text: &str, key: &str) -> Option<String> {
    for line in text.lines() {
        let t = line.trim_start();
        if t.starts_with('#') {
            continue;
        }
        if let Some((k, v)) = t.split_once('=') {
            if k.trim().eq_ignore_ascii_case(key) {
                let v = v.trim();
                // Strip a trailing comment only when it is separated by whitespace (" # note").
                let v = match v.find(" #") {
                    Some(i) => &v[..i],
                    None => v,
                };
                return Some(v.to_string());
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn upgrade_and_round_trip() {
        let old = Settings::parse("scene = ocean\nclock = off\nactive_fps = 83");
        assert_eq!(old.scene, crate::scene::Mode::Ocean);
        assert!(!old.clock);
        assert_eq!(old.active_fps, 83.);
        for style in crate::clock::Style::ALL {
            let settings =
                Settings { clock_style: style, clock_date: false, clock_size: 0.72, unlock_animation: false, ..Settings::default() };
            let saved = Settings::parse(&settings.serialize());
            assert_eq!(saved.clock_style, style);
            assert_eq!(saved.scene, crate::scene::Mode::Alpenglow);
            assert!(!saved.clock_date && !saved.unlock_animation);
            assert_eq!(saved.clock_size, 0.72);
        }
        assert_eq!(Settings::parse("clock_size = NaN").clock_size, 1.);
    }
}
