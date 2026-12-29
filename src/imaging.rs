//! Image loading through Windows Imaging Component (built into Windows: PNG, JPEG, BMP, TIFF,
//! GIF, and WebP/HEIC when their codecs are installed). No decoder crates in the binary.

use windows::core::{Interface, PCWSTR};
use windows::Win32::Foundation::GENERIC_READ;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};

pub struct Image {
    pub width: u32,
    pub height: u32,
    /// RGBA8, tightly packed rows.
    pub rgba: Vec<u8>,
}

/// Largest edge we upload. Bigger files are scaled down (high-quality filter) to save memory.
const MAX_EDGE: u32 = 1024;

pub fn load(path: &std::path::Path) -> Result<Image, String> {
    let wide: Vec<u16> = path.as_os_str().encode_wide_nul();
    unsafe {
        let factory = factory()?;
        let decoder = factory
            .CreateDecoderFromFilename(PCWSTR(wide.as_ptr()), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand)
            .map_err(|e| format!("open {}: {e}", path.display()))?;
        decode(&factory, &decoder, MAX_EDGE)
    }
}

/// Decode an image held in memory (embedded assets, textures inside a .glb).
pub fn load_bytes(bytes: &[u8], max_edge: u32) -> Result<Image, String> {
    unsafe {
        let factory = factory()?;
        let stream = factory.CreateStream().map_err(|e| format!("stream: {e}"))?;
        stream.InitializeFromMemory(bytes).map_err(|e| format!("stream: {e}"))?;
        let decoder = factory
            .CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand)
            .map_err(|e| format!("decode: {e}"))?;
        decode(&factory, &decoder, max_edge)
    }
}

unsafe fn factory() -> Result<IWICImagingFactory, String> {
    CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).map_err(|e| format!("WIC: {e}"))
}

unsafe fn decode(factory: &IWICImagingFactory, decoder: &IWICBitmapDecoder, max_edge: u32) -> Result<Image, String> {
    let frame = decoder.GetFrame(0).map_err(|e| format!("frame: {e}"))?;
    let (mut w, mut h) = (0u32, 0u32);
    frame.GetSize(&mut w, &mut h).map_err(|e| format!("size: {e}"))?;
    if w == 0 || h == 0 {
        return Err("empty image".into());
    }

    let mut source: IWICBitmapSource = frame.cast().map_err(|e| format!("{e}"))?;
    let scale = (max_edge as f32 / w.max(h) as f32).min(1.0);
    if scale < 1.0 {
        let nw = ((w as f32 * scale) as u32).max(1);
        let nh = ((h as f32 * scale) as u32).max(1);
        let scaler = factory.CreateBitmapScaler().map_err(|e| format!("{e}"))?;
        scaler
            .Initialize(&source, nw, nh, WICBitmapInterpolationModeHighQualityCubic)
            .map_err(|e| format!("scale: {e}"))?;
        source = scaler.cast().map_err(|e| format!("{e}"))?;
        w = nw;
        h = nh;
    }

    let converter = factory.CreateFormatConverter().map_err(|e| format!("{e}"))?;
    converter
        .Initialize(&source, &GUID_WICPixelFormat32bppRGBA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)
        .map_err(|e| format!("convert: {e}"))?;

    let stride = w * 4;
    let mut rgba = vec![0u8; (stride * h) as usize];
    converter.CopyPixels(std::ptr::null(), stride, &mut rgba).map_err(|e| format!("pixels: {e}"))?;
    Ok(Image { width: w, height: h, rgba })
}

trait EncodeWideNul {
    fn encode_wide_nul(&self) -> Vec<u16>;
}

impl EncodeWideNul for std::ffi::OsStr {
    fn encode_wide_nul(&self) -> Vec<u16> {
        use std::os::windows::ffi::OsStrExt;
        self.encode_wide().chain(std::iter::once(0)).collect()
    }
}

/// The clear sky shares a nearly uniform colour across each scanline. Trace down
/// each column to its first ridge and pack foreground coverage into the alpha map.
/// Only the top half intersects the face. Mip generation filters the edge with the photo.
pub fn alpenglow() -> windows::core::Result<Image> {
    let mut img = load_bytes(include_bytes!("../assets/alpenglow.png"), 4096)
        .map_err(|e| windows::core::Error::new(windows::Win32::Foundation::E_FAIL, e))?;
    let w = img.width as usize;
    let mut mountain = vec![false; w];
    for (y, row) in img.rgba.chunks_exact_mut(w*4).enumerate() {
        let sky = [row[0], row[1], row[2]];
        for (x, pixel) in row.chunks_exact_mut(4).enumerate() {
            let contrast = (0..3).map(|i| sky[i].abs_diff(pixel[i])).max().unwrap_or(0);
            mountain[x] |= y*2 >= img.height as usize || contrast > 49;
            pixel[3] = if mountain[x] {255} else {contrast.saturating_sub(21).saturating_mul(9)};
        }
    }
    Ok(img)
}
