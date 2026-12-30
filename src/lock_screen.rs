//! Windows owns the secure desktop. We can supply a still image, request a
//! workstation lock, and animate the wallpaper after WTS_SESSION_UNLOCK.
//! The interactive preview is an ordinary, dismissible DirectComposition window.
use crate::renderer::Framing;
use std::sync::atomic::{AtomicBool, Ordering};
use windows::core::{w, Interface, Result, HSTRING, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::DirectComposition::*;
use windows::Win32::Graphics::Dxgi::{Common::*, *};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;

pub static OPEN: AtomicBool = AtomicBool::new(false);
pub static CAPTURE: AtomicBool = AtomicBool::new(false);
pub static UNLOCKED: AtomicBool = AtomicBool::new(false);
static DISMISS: AtomicBool = AtomicBool::new(false);
static SAVING: AtomicBool = AtomicBool::new(false);

pub fn lock_now() {
    unsafe {
        if let Err(e) = windows::Win32::System::Shutdown::LockWorkStation() {
            notice(&format!("Windows could not lock this session. {e}"), MB_ICONWARNING);
        }
    }
}

pub fn notice(msg: &str, flags: MESSAGEBOX_STYLE) {
    let text = HSTRING::from(msg);
    unsafe {
        MessageBoxW(None, PCWSTR(text.as_ptr()), w!("Blood Wallpaper"), flags | MB_SETFOREGROUND);
    }
}

pub fn motion_allowed() -> bool {
    let mut enabled = BOOL(1);
    unsafe {
        let _ = SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some((&mut enabled as *mut BOOL).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        );
    }
    enabled.as_bool()
}

#[derive(Clone, Copy, Default)]
pub struct Motion {
    pub lift: f32,
    pub opacity: f32,
    pub button: f32,
    // Clock offset, light sweep position and intensity, camera roll around the model.
    pub accents: [f32; 4],
}

fn ease(t: f32) -> f32 {
    let t = t.clamp(0., 1.);
    t * t * (3. - 2. * t)
}

impl Motion {
    pub fn entrance(t: f32) -> Self {
        let t = t.clamp(0., 1.);
        let remaining = (1. - t).powi(3);
        let appear = ease(t / 0.16);
        let sweep = ease(t);
        Self {
            lift: appear * (1. - remaining * (6.0 * t).cos()),
            opacity: ease(t / 0.09),
            button: ease((t - 0.26) / 0.44),
            accents: [0.042 * appear * remaining * (6.7*t).cos(), sweep, 4.*sweep*(1.-sweep), -0.51*appear*remaining],
        }
    }

    pub fn reveal(t: f32, preview: bool) -> Self {
        let sweep = ease(t / 0.94);
        let settle = 1. - ease(t / 0.68);
        Self {
            lift: settle * settle,
            opacity: 1. - ease((t - 0.52) / 0.48),
            accents: [-0.078 * (1.-settle) * settle, sweep, 4.*sweep*(1.-sweep), 0.85*(1.-settle)*settle],
            button: if preview { 1. - ease(t / 0.33) } else { 0. },
        }
    }
}

#[derive(Default)]
pub struct Transition {
    start: Option<f64>,
    open_time: Option<f64>,
    interrupted: Option<Motion>,
}

impl Transition {
    pub fn update(&mut self, now: f64, renderer: &mut crate::renderer::Renderer, animate: bool, unavailable: bool) -> Motion {
        let opening = OPEN.swap(false, Ordering::Relaxed);
        let unlocked = !unavailable && UNLOCKED.swap(false, Ordering::Relaxed);
        let closing = DISMISS.swap(false, Ordering::Relaxed);
        if unavailable {
            renderer.preview = None;
            *self = Self::default();
            return Motion::default();
        }
        if unlocked && animate && renderer.preview.is_none() {
            // The secure desktop has gone away. Reveal the real desktop without
            // activating a window or intercepting the user's next click.
            if renderer.start_preview().is_ok() {
                if let Some(view) = renderer.preview.as_mut() {
                    view.passive = true;
                }
            }
            self.start = Some(now);
        }
        if opening && renderer.preview.is_none() {
            match renderer.start_preview() {
                Ok(()) => {
                    self.open_time = Some(now);
                    self.start = None;
                }
                Err(e) => notice(&format!("Full-screen preview is unavailable on this display. {e}"), MB_ICONWARNING),
            }
        }
        let preview = renderer.preview.is_some();
        if !preview {
            self.open_time = None;
        }
        if closing && self.start.is_none() {
            if let Some(opened) = self.open_time {
                let progress = ((now - opened) / 0.86) as f32;
                if progress < 1. { self.interrupted = Some(Motion::entrance(progress)); }
            }
        }
        if (unlocked && !preview) || (closing && preview && self.start.is_none()) {
            self.start = Some(now);
        }
        if let Some(start) = self.start {
            let t = ((now - start) / 0.78) as f32;
            if !animate || t >= 1. {
                renderer.preview = None;
                *self = Self::default();
                return Motion::default();
            }
            let mut out = Motion::reveal(t, preview && self.open_time.is_some());
            if let Some(from) = self.interrupted {
                out.lift *= from.lift;
                out.opacity *= from.opacity;
                out.button *= from.button;
                let weight = ease(t / 0.57);
                for (value, initial) in out.accents.iter_mut().zip(from.accents) {
                    *value = initial + (*value - initial) * weight;
                }
            }
            return out;
        }
        if let Some(opened) = self.open_time {
            return Motion::entrance(if animate { ((now - opened) / 0.86) as f32 } else { 1. });
        }
        Motion::default()
    }

    pub fn animating(&self, now: f64) -> bool {
        self.start.is_some() || self.open_time.is_some_and(|t| now - t < 0.86)
    }
}

// Match the rounded button in the shader, in primary monitor coordinates.
fn on_lock_button(x:f32,y:f32,width:f32,height:f32)->bool {
    let scale=(1080.0/height).min(1.);
    let dx=((x-width*0.5).abs()*scale-51.).max(0.);
    let dy=(y-height*0.895)*scale;
    dx*dx + dy*dy <= 28.*28.
}

pub unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_NCHITTEST if GetWindowLongPtrW(hwnd, GWL_EXSTYLE) & WS_EX_NOACTIVATE.0 as isize != 0 => LRESULT(HTTRANSPARENT as isize),
        WM_MOUSEWHEEL => {
            crate::settings_ui::resize_clock((wp.0 >> 16) as i16 > 0);
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let mut area=RECT::default();
            if GetWindowRect(hwnd,&mut area).is_ok() && on_lock_button(
                (area.left+lp.0 as i16 as i32) as f32,
                (area.top+(lp.0>>16) as i16 as i32) as f32,
                GetSystemMetrics(SM_CXSCREEN) as f32,GetSystemMetrics(SM_CYSCREEN) as f32) {
                // Request security immediately. Never delay for a visual transition.
                lock_now();
            }
            DISMISS.store(true, Ordering::Relaxed);
            LRESULT(0)
        }
        WM_CLOSE | WM_KEYDOWN | WM_DISPLAYCHANGE => {
            DISMISS.store(true, Ordering::Relaxed);
            LRESULT(0)
        }
        WM_ACTIVATE if wp.0 & 0xffff == 0 => {
            DISMISS.store(true, Ordering::Relaxed);
            LRESULT(0)
        }
        WM_ERASEBKGND => LRESULT(1),
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

struct Composition {
    compositor: IDCompositionDevice,
    _target: IDCompositionTarget,
    effect: IDCompositionEffectGroup,
}

pub struct Preview {
    window: HWND,
    swap: IDXGISwapChain1,
    composition: Option<Composition>,
    opacity: f32,
    shown: bool,
    passive: bool,
}

impl Preview {
    pub fn new(device: &ID3D11Device, area: RECT) -> Result<Self> {
        // Some display drivers don't implement composition swap chains. A layered
        // HWND with the blt model can still present the same GPU-rendered frames.
        Self::create(device, area, true).or_else(|_| Self::create(device, area, false))
    }

    fn create(device: &ID3D11Device, area: RECT, compose: bool) -> Result<Self> {
        unsafe {
            let dxgi: IDXGIDevice = device.cast()?;
            let factory: IDXGIFactory2 = dxgi.GetAdapter()?.GetParent()?;
            let (width, height) = (area.right - area.left, area.bottom - area.top);
            let desc = DXGI_SWAP_CHAIN_DESC1 {
                Width: width as u32,
                Height: height as u32,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                BufferCount: if compose { 2 } else { 1 },
                Scaling: DXGI_SCALING_STRETCH,
                SwapEffect: if compose { DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL } else { DXGI_SWAP_EFFECT_DISCARD },
                AlphaMode: DXGI_ALPHA_MODE_IGNORE,
                ..Default::default()
            };
            let style = if compose { WS_EX_NOREDIRECTIONBITMAP } else { WS_EX_LAYERED };
            let window = CreateWindowExW(
                WS_EX_TOOLWINDOW | style,
                w!("BloodPreview"),
                w!("Live clock • PC unlocked"),
                WS_POPUP,
                area.left,
                area.top,
                width,
                height,
                None,
                None,
                GetModuleHandleW(None)?,
                None,
            )?;
            let result = (|| {
                let (swap, composition) = if compose {
                    let swap = factory.CreateSwapChainForComposition(device, &desc, None)?;
                    let compositor: IDCompositionDevice = DCompositionCreateDevice(&dxgi)?;
                    let visual = compositor.CreateVisual()?;
                    let effect = compositor.CreateEffectGroup()?;
                    visual.SetContent(&swap)?;
                    visual.SetEffect(&effect)?;
                    let target = compositor.CreateTargetForHwnd(window, true)?;
                    target.SetRoot(&visual)?;
                    (swap, Some(Composition { compositor, _target: target, effect }))
                } else {
                    SetLayeredWindowAttributes(window, COLORREF(0), 0, LWA_ALPHA)?;
                    let swap = factory.CreateSwapChainForHwnd(device, window, &desc, None, None)?;
                    let _ = factory.MakeWindowAssociation(window, DXGI_MWA_NO_ALT_ENTER | DXGI_MWA_NO_WINDOW_CHANGES);
                    (swap, None)
                };
                Ok(Self { window, swap, composition, opacity: -1., shown: false, passive: false })
            })();
            if result.is_err() {
                let _ = DestroyWindow(window);
            }
            result
        }
    }

    pub unsafe fn present(&mut self, ctx: &ID3D11DeviceContext, image: &ID3D11Texture2D, alpha: f32) -> Result<()> {
        let dst: ID3D11Texture2D = self.swap.GetBuffer(0)?;
        ctx.CopyResource(&dst, image);
        self.swap.Present(1, DXGI_PRESENT(0)).ok()?;
        if self.opacity != alpha {
            if let Some(group) = &self.composition {
                group.effect.SetOpacity2(alpha)?;
                group.compositor.Commit()?;
            } else {
                SetLayeredWindowAttributes(self.window, COLORREF(0), (alpha * 255.).round() as u8, LWA_ALPHA)?;
            }
            self.opacity = alpha;
        }
        if !self.shown {
            if self.passive {
                let style = GetWindowLongPtrW(self.window, GWL_EXSTYLE);
                SetWindowLongPtrW(self.window, GWL_EXSTYLE, style | (WS_EX_TRANSPARENT | WS_EX_NOACTIVATE).0 as isize);
                SetWindowPos(self.window, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW)?;
            } else {
                let _ = ShowWindow(self.window, SW_SHOW);
                let _ = SetForegroundWindow(self.window);
            }
            self.shown = true;
        }
        Ok(())
    }
}

impl Drop for Preview {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.window);
        }
        crate::OCCLUSION_DIRTY.store(true, Ordering::Relaxed);
    }
}

pub struct Frame {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

/// Allocate staging memory only for thumbnail and lock screen snapshots.
pub unsafe fn read_frame(device: &ID3D11Device, ctx: &ID3D11DeviceContext, source: &ID3D11Texture2D, fr: Framing) -> Result<Frame> {
    let p = fr.primary;
    let (width, height) = ((p.right - p.left) as u32, (p.bottom - p.top) as u32);
    let mut stage = None;
    device.CreateTexture2D(
        &D3D11_TEXTURE2D_DESC {
            Width: width,
            Height: height,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            MipLevels: 1,
            ArraySize: 1,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: D3D11_USAGE_STAGING,
            CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
            ..Default::default()
        },
        None,
        Some(&mut stage),
    )?;
    let stage = stage.ok_or(E_FAIL)?;
    let left = (p.left - fr.surface.left) as u32;
    let top = (p.top - fr.surface.top) as u32;
    let area = D3D11_BOX { left, top, right: left + width, bottom: top + height, front: 0, back: 1 };
    ctx.CopySubresourceRegion(&stage, 0, 0, 0, 0, source, 0, Some(&area));
    let mut data = D3D11_MAPPED_SUBRESOURCE::default();
    ctx.Map(&stage, 0, D3D11_MAP_READ, 0, Some(&mut data))?;
    let mut pixels = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        let ptr = data.pData.cast::<u8>().add(y as usize * data.RowPitch as usize);
        pixels.extend_from_slice(std::slice::from_raw_parts(ptr, (width * 4) as usize));
    }
    ctx.Unmap(&stage, 0);
    Ok(Frame { width, height, pixels })
}

impl Frame {
    pub fn save(mut self, path: &std::path::Path) -> std::io::Result<()> {
        for px in self.pixels.chunks_exact_mut(4) {
            px.swap(0, 2);
            px[3] = 255;
        }
        let mut png = png::Encoder::new(std::io::BufWriter::new(std::fs::File::create(path)?), self.width, self.height);
        png.set_color(png::ColorType::Rgba);
        png.set_compression(png::Compression::Fast);
        let mut writer = png.write_header()?;
        writer.write_image_data(&self.pixels)?;
        writer.finish()?;
        Ok(())
    }
}

fn set_image(path: &std::path::Path) -> Result<()> {
    use windows::System::UserProfile::{LockScreen, UserProfilePersonalizationSettings};
    use windows::Win32::System::WinRT::*;
    unsafe {
        RoInitialize(RO_INIT_MULTITHREADED)?;
    }
    let result = (|| {
        let file = windows::Storage::StorageFile::GetFileFromPathAsync(&HSTRING::from(path.as_os_str()))?.get()?;
        if UserProfilePersonalizationSettings::IsSupported().unwrap_or(false)
            && UserProfilePersonalizationSettings::Current()
                .and_then(|profile| profile.TrySetLockScreenImageAsync(&file))
                .and_then(|operation| operation.get())
                .unwrap_or(false)
        {
            return Ok(());
        }
        LockScreen::SetImageFileAsync(&file.cast::<windows::Storage::IStorageFile>()?)?.get()
    })();
    unsafe {
        RoUninitialize();
    }
    result
}

pub fn apply(frame: Result<Frame>) {
    if SAVING.swap(true, Ordering::Relaxed) {
        return;
    }
    std::thread::spawn(move || {
        let dir =
            std::env::var_os("LOCALAPPDATA").map(std::path::PathBuf::from).unwrap_or_else(crate::config::exe_dir).join("Blood Wallpaper");
        let path = dir.join("Lock screen.png");
        let saved = frame.map_err(std::io::Error::other).and_then(|img| {
            std::fs::create_dir_all(dir)?;
            img.save(&path)
        });
        if let Err(e) = saved {
            notice(&format!("Could not save the lock screen picture. {e}"), MB_ICONERROR);
        } else if let Err(e) = set_image(&path) {
            crate::log(&format!("Windows lock screen: {e}"));
            let text = HSTRING::from(format!(
                "Windows did not apply the picture automatically. Select Picture, then Browse and choose\n\n{}\n\nOpen Lock screen settings?",
                path.display()
            ));
            unsafe {
                if MessageBoxW(None, PCWSTR(text.as_ptr()), w!("Blood Wallpaper"), MB_YESNO | MB_ICONINFORMATION | MB_SETFOREGROUND) == IDYES
                {
                    windows::Win32::UI::Shell::ShellExecuteW(None, w!("open"), w!("ms-settings:lockscreen"), None, None, SW_SHOWNORMAL);
                }
            }
        } else {
            notice("Lock screen updated. Press Win + L to see it.", MB_ICONINFORMATION);
        }
        SAVING.store(false, Ordering::Relaxed);
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reveal_eases_out_and_ends_exactly() {
        let mut prev = Motion::reveal(0., true);
        assert_eq!((prev.lift, prev.opacity, prev.button), (1., 1., 1.));
        for i in 1..=120 {
            let next = Motion::reveal(i as f32 / 120., true);
            assert!(next.opacity <= prev.opacity && next.button <= prev.button && next.lift <= prev.lift);
            prev = next;
        }
        assert_eq!((prev.lift, prev.opacity, prev.button), (0., 0., 0.));
        assert_eq!(Motion::reveal(0., false).button, 0.);
    }
}

#[test]
fn button_tracks_primary_monitor() {
    for h in [720.,1080.,2160.] {
        let w=h*16./9.;
        assert!(on_lock_button(w*0.5,h*0.895,w,h));
        assert!(!on_lock_button(w*0.5,h*0.7,w,h));
        assert!(!on_lock_button(w*1.5,h*0.895,w,h));
    }
}

#[test]
fn entrance_settles_without_drift() {
    let start = Motion::entrance(0.);
    let end = Motion::entrance(1.);
    assert_eq!((start.lift, start.opacity, start.button), (0., 0., 0.));
    assert_eq!((end.lift,end.opacity,end.button), (1.,1.,1.));
    assert_eq!(end.accents, [0.,1.,0.,0.]);
    for i in 0..=100 {
        let m = Motion::entrance(i as f32 / 100.);
        assert!((0.0..1.2).contains(&m.lift));
        assert!((0.0..=1.0).contains(&m.accents[2]));
    }
}
