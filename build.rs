//! Build script.
//!
//! * `--features blood_core` links the Blood-compiled scene core.
//!   - `BLOOD_LIB_DIR`   directory holding `scene_core.lib` (default: `<crate>/blood/out`)
//!   - `BLOOD_LINK_KIND` `static` (default) or `dylib` (use the import lib of a Blood `cdylib`)
//! * Without the feature nothing is linked: the identical Rust fallback in `src/scene.rs` is used.

use std::env;
use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=shaders/wallpaper.hlsl");
    println!("cargo:rerun-if-changed=blood/scene_core.blood");
    println!("cargo:rerun-if-env-changed=BLOOD_LIB_DIR");
    println!("cargo:rerun-if-env-changed=BLOOD_LINK_KIND");

    println!("cargo:rerun-if-changed=assets/icon.ico");
    embed_resources();

    if env::var_os("CARGO_FEATURE_BLOOD_CORE").is_none() {
        return;
    }

    let manifest = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let lib_dir = env::var_os("BLOOD_LIB_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| manifest.join("blood").join("out"));

    let kind = env::var("BLOOD_LINK_KIND").unwrap_or_else(|_| "static".to_string());
    let kind = match kind.as_str() {
        "dylib" => "dylib",
        _ => "static",
    };

    let lib_file = lib_dir.join("scene_core.lib");
    if !lib_file.exists() {
        panic!(
            "feature `blood_core` is on but {} was not found.\n\
             Build it first (see README): blood build ... -o blood/out/scene_core.lib\n\
             or build without `--features blood_core` to use the Rust fallback.",
            lib_file.display()
        );
    }

    println!("cargo:rustc-link-search=native={}", lib_dir.display());
    println!("cargo:rustc-link-lib={kind}=scene_core");
    println!("cargo:rerun-if-changed={}", lib_file.display());
}

/// App icon + version info. Never fails the build: without the SDK's rc.exe you just get no icon.
#[cfg(windows)]
fn embed_resources() {
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let mut res = winresource::WindowsResource::new();
    res.set_icon("assets/icon.ico")
        .set("ProductName", "Blood Wallpaper")
        .set("FileDescription", "Blood Wallpaper - ultra-light 3D live wallpaper")
        .set("CompanyName", "Blood Wallpaper")
        .set("LegalCopyright", "MIT")
        // Modern control visuals for the Settings window + per-monitor DPI awareness.
        .set_manifest(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <dependency>
    <dependentAssembly>
      <assemblyIdentity type="win32" name="Microsoft.Windows.Common-Controls" version="6.0.0.0"
        processorArchitecture="*" publicKeyToken="6595b64144ccf1df" language="*"/>
    </dependentAssembly>
  </dependency>
  <application xmlns="urn:schemas-microsoft-com:asm.v3">
    <windowsSettings>
      <dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">PerMonitorV2</dpiAwareness>
    </windowsSettings>
  </application>
</assembly>"#,
        );
    if let Err(e) = res.compile() {
        println!("cargo:warning=icon/version resource skipped ({e}); the exe still builds");
    }
}

#[cfg(not(windows))]
fn embed_resources() {}
