//! Data-only wallpaper archives. Never extract paths supplied by a ZIP.
use crate::{config::Settings, scene::Mode};
use std::{
    fs,
    io::{Cursor, Read, Write},
    path::{Path, PathBuf},
};
use windows::{
    core::{w, PWSTR},
    Win32::{Foundation::HWND, UI::Controls::Dialogs::*},
};
use zip::{write::SimpleFileOptions, ZipArchive, ZipWriter};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const LIMIT: u64 = 8 * 1024 * 1024;

fn bounded(reader: impl Read, limit: u64) -> Result<Vec<u8>> {
    let mut data = Vec::new();
    reader.take(limit + 1).read_to_end(&mut data)?;
    if data.len() as u64 > limit {
        return Err("Wallpaper file too large".into());
    }
    Ok(data)
}

pub(crate) fn unpack(bytes: &[u8]) -> Result<(Settings, Option<String>)> {
    let mut zip = ZipArchive::new(Cursor::new(bytes))?;
    let (mut ini, mut model) = (None, None);
    for i in 0..zip.len() {
        let f = zip.by_index(i)?;
        match f.name() {
            "wallpaper.ini" if ini.is_none() => ini = Some(String::from_utf8(bounded(f, 16384)?)?),
            "model.obj" if model.is_none() => model = Some(String::from_utf8(bounded(f, LIMIT)?)?),
            _ => {
                return Err("Use only wallpaper.ini and optional model.obj at the ZIP root".into())
            }
        }
    }
    let ini = ini.ok_or("Missing wallpaper.ini")?;
    let mut scene = None;
    for line in ini
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
    {
        let (key, value) = line.split_once('=').ok_or("Expected key = value")?;
        let value = value.trim();
        match key.trim().to_lowercase().as_str() {
            "scene" if scene.is_none() => {
                scene = Some(Mode::from_name(value).ok_or("Unknown scene")?)
            }
            "model" | "matcap" | "normal_map" if value.is_empty() => {}
            "object_size" | "body_size" | "clock_size" | "normal_strength" if !value.is_empty() => {
                if !value.parse::<f32>()?.is_finite() {
                    return Err("Invalid number".into());
                }
            }
            "bg_top" | "bg_bottom" | "rim_color" if !value.is_empty() => {
                if value.len() != 7
                    || !value.starts_with('#')
                    || !value[1..].bytes().all(|b| b.is_ascii_hexdigit())
                {
                    return Err("Use #RRGGBB colors".into());
                }
            }
            "sky" | "material" | "body" | "moon_phase" | "clock_style" | "clock" | "clock_date"
            | "clock_seconds" | "clock_24h" | "shooting_stars" | "clouds" | "aurora"
            | "normal_strength" | "bg_top" | "bg_bottom" | "rim_color" => {}
            _ => return Err(format!("Unsupported wallpaper setting: {key}").into()),
        }
    }
    if (scene.ok_or("Missing scene")? == Mode::Object) != model.is_some() {
        return Err("Use model.obj together with scene = object".into());
    }
    if let Some(m) = &model {
        crate::mesh::obj(m)?;
    }
    Ok((Settings::parse(&ini), model))
}

fn encode(s: &Settings, model: Option<&str>) -> Result<Vec<u8>> {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    let opts = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    zip.start_file("wallpaper.ini", opts)?;
    for line in s.serialize().lines() {
        let Some((k, _)) = line.split_once('=') else {
            continue;
        };
        match k.trim() {
            "model" | "matcap" | "normal_map" | "msaa" | "active_fps" | "idle_fps"
            | "unlock_animation" | "moon_mountains" | "clock_mountains" | "moon_ocean"
            | "clock_ocean" => continue,
            _ => writeln!(zip, "{line}")?,
        }
    }
    if let Some(m) = model {
        zip.start_file("model.obj", opts)?;
        zip.write_all(m.as_bytes())?;
    }
    let bytes = zip.finish()?.into_inner();
    unpack(&bytes)?;
    Ok(bytes)
}

fn transfer(path: &Path, export: bool) -> Result<()> {
    let current = Settings::load_or_create();
    if export {
        if current.matcap.is_some() || current.normal_map.is_some() {
            return Err("Choose a built-in material before exporting".into());
        }
        let model = if current.scene == Mode::Object {
            let obj = current
                .model
                .as_ref()
                .filter(|p| p.extension().is_some_and(|e| e == "obj"))
                .ok_or("For custom geometry, import an OBJ wallpaper first")?;
            Some(String::from_utf8(bounded(fs::File::open(obj)?, LIMIT)?)?)
        } else {
            None
        };
        let bytes = encode(&current, model.as_deref())?;
        fs::write(path, bytes)?;
    } else {
        let (mut s, model) = unpack(&bounded(fs::File::open(path)?, LIMIT + 65536)?)?;
        s.active_fps = current.active_fps;
        s.idle_fps = current.idle_fps;
        s.msaa = current.msaa;
        s.unlock_animation = current.unlock_animation;
        if let Some(obj) = model {
            let dir = PathBuf::from(
                std::env::var_os("LOCALAPPDATA").ok_or("Missing local app data folder")?,
            )
            .join("Blood Wallpaper")
            .join("Models");
            fs::create_dir_all(&dir)?;
            let stamp = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_nanos();
            let p = dir.join(format!("{stamp}.obj"));
            fs::File::create_new(&p)?.write_all(obj.as_bytes())?;
            s.model = Some(p);
        }
        fs::write(crate::config::settings_path(), s.serialize())?;
        crate::RELOAD.store(true, std::sync::atomic::Ordering::Relaxed);
    }
    Ok(())
}

pub unsafe fn choose(hwnd: HWND, export: bool) -> Result<bool> {
    let mut buf = vec![0u16; 32768];
    let mut d = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: hwnd,
        lpstrFile: PWSTR(buf.as_mut_ptr()),
        nMaxFile: buf.len() as u32,
        lpstrFilter: if export {
            w!("Wallpaper pack (*.wallpeper)\0*.wallpeper\0")
        } else {
            w!("Wallpaper packs\0*.wallpeper;*.wallpaper;*.zip\0")
        },
        lpstrDefExt: w!("wallpeper"),
        nFilterIndex: 1,
        Flags: OFN_NOCHANGEDIR
            | OFN_PATHMUSTEXIST
            | OFN_EXPLORER
            | if export {
                OFN_OVERWRITEPROMPT
            } else {
                OFN_FILEMUSTEXIST
            },
        ..Default::default()
    };
    let ok = if export {
        GetSaveFileNameW(&mut d)
    } else {
        GetOpenFileNameW(&mut d)
    };
    if !ok.as_bool() {
        if CommDlgExtendedError().0 != 0 {
            return Err("Windows could not open the file picker".into());
        }
        return Ok(false);
    }
    let path = PathBuf::from(d.lpstrFile.to_string()?);
    if !path.extension().is_some_and(|e| {
        ["wallpeper", "wallpaper", "zip"]
            .iter()
            .any(|x| e.eq_ignore_ascii_case(x))
    }) {
        return Err("Use the .wallpeper extension".into());
    }
    transfer(&path, export)?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn opal_roundtrip() {
        let (s, model) = unpack(include_bytes!("../examples/Opal.wallpeper")).unwrap();
        assert_eq!(s.scene, Mode::Object);
        let data = encode(&s, model.as_deref()).unwrap();
        let (copy, geometry) = unpack(&data).unwrap();
        assert_eq!(geometry, model);
        assert_eq!(copy.clock_size, 1.1);
        assert_eq!(copy.bg_bottom, s.bg_bottom);
        let mut preset = s;
        preset.scene = Mode::Space;
        preset.model = Some("private.obj".into());
        let encoded = encode(&preset, None).unwrap();
        assert!(unpack(&encoded).unwrap().0.model.is_none());
    }

    #[test]
    fn invalid_packs() {
        assert!(crate::mesh::obj("v 1 1 1\nf 0 1 3").is_err());
        for (name, text) in [
            ("../wallpaper.ini", "scene = space"),
            ("wallpaper.ini", "scene = object"),
            ("wallpaper.ini", "scene = space\nmodel = X:/a"),
            ("wallpaper.ini", "scene = space\nbody_size = NaN"),
        ] {
            let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
            zip.start_file(name, SimpleFileOptions::default()).unwrap();
            zip.write_all(text.as_bytes()).unwrap();
            assert!(unpack(&zip.finish().unwrap().into_inner()).is_err());
        }
        assert!(bounded(&[0u8; 65][..], 64).is_err());
    }
}
