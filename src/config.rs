//! Settings file: `blood-wallpaper.ini` beside the exe. Plain `key = value` lines, `#` comments.
//! Created with defaults on first run; rewritten when you change something from the tray.
//! Edit it, then pick "Reload" in the tray to apply. No parsing crates: a few dozen lines.

use crate::textures::Material;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug)]
pub struct Settings {
    /// `landscape` (moonlit mountains) or `object` (floating hero object / your .glb).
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
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            scene: crate::scene::Mode::Landscape,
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
        }
    }
}

pub fn exe_dir() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(Path::to_path_buf))
        .unwrap_or_else(|| PathBuf::from("."))
}

pub fn settings_path() -> PathBuf {
    exe_dir().join("blood-wallpaper.ini")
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

impl Settings {
    /// Load the file, creating it with defaults when missing.
    pub fn load_or_create() -> Self {
        let path = settings_path();
        match std::fs::read_to_string(&path) {
            Ok(text) => Self::parse(&text),
            Err(_) => {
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
                _ => {}
            }
        }
        if s.idle_fps > s.active_fps {
            s.idle_fps = s.active_fps;
        }
        s
    }

    pub fn save(&self) {
        let text = format!(
            "# Blood Wallpaper settings. Edit, then choose Reload in the tray.\n\
             # Paths may be absolute or relative to this file. Leave a value empty for the default.\n\
             \n\
             # landscape (mountains + moon) | ocean (moonlit sea) | object (floating object or your .glb)\n\
             scene = {}\n\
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
             bg_bottom = {}\n",
            self.scene.name(),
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
        );
        if let Err(e) = std::fs::write(settings_path(), text) {
            crate::log(&format!("could not write settings: {e}"));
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
