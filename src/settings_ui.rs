//! Native Settings window (plain Win32 controls, no extra DLLs or frameworks).
//!
//! Every change is written to `blood-wallpaper.ini` immediately and applied live; there is no
//! Apply button. The window lives on the render thread's message pump, costs nothing while
//! closed, and is destroyed (not hidden) when closed.

use crate::config::Settings;
use crate::scene::Mode;
use crate::sky::SkyMode;
use crate::textures::Material;
use std::sync::atomic::{AtomicIsize, Ordering};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    CreateFontIndirectW, DeleteObject, GetSysColor, GetSysColorBrush, SetBkMode, SetTextColor, COLOR_GRAYTEXT, COLOR_WINDOW,
    COLOR_WINDOWTEXT, HDC, HGDIOBJ, TRANSPARENT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{GetDpiForSystem, SystemParametersInfoForDpi};
use windows::Win32::UI::WindowsAndMessaging::*;

static WINDOW: AtomicIsize = AtomicIsize::new(0);
static FONT: AtomicIsize = AtomicIsize::new(0);
static FONT_BOLD: AtomicIsize = AtomicIsize::new(0);

const ID_SCENE: i32 = 100;
const ID_SKY: i32 = 101;
const ID_MATERIAL: i32 = 102;
const ID_MSAA: i32 = 103;
const ID_FPS_ACTIVE: i32 = 104;
const ID_FPS_IDLE: i32 = 105;
const ID_SIZE: i32 = 106;
const ID_BODY: i32 = 107;
const ID_BODY_SIZE: i32 = 108;
const ID_PHASE: i32 = 109;
const ID_CLOCK: i32 = 110;
const ID_SECONDS: i32 = 111;
const ID_24H: i32 = 112;
const ID_STARS: i32 = 113;
const ID_CLOUDS: i32 = 114;
const ID_AURORA: i32 = 115;
const ID_AUTOSTART: i32 = 116;
const ID_RESET: i32 = 120;
const ID_EDIT_INI: i32 = 121;
const ID_CLOSE: i32 = 122;
const ID_STYLE: i32 = 123;
const ID_DATE: i32 = 124;
const ID_SCALE: i32 = 125;
const ID_MOTION: i32 = 126;
const ID_PREVIEW: i32 = 127;
const ID_CAPTURE: i32 = 128;
const ID_IMAGE: i32 = 129;
const ID_TIP: i32 = 130;
const LABEL: i32 = 200;
const CLOCK_SIZES: [f32; 11] = [0.4, 0.5, 0.6, 0.75, 0.9, 1., 1.1, 1.2, 1.35, 1.5, 1.65];

pub fn step_size(value: f32, larger: bool) -> f32 {
    if larger {
        CLOCK_SIZES.into_iter().find(|v| *v > value + 0.001).unwrap_or(1.65)
    } else {
        CLOCK_SIZES.into_iter().rev().find(|v| *v < value - 0.001).unwrap_or(0.4)
    }
}

pub fn resize_clock(larger: bool) {
    let mut s = Settings::load_or_create();
    s.clock_size = step_size(s.clock_size, larger);
    s.clock = true;
    s.save();
    crate::RELOAD.store(true, Ordering::Relaxed);
    let window = HWND(WINDOW.load(Ordering::Relaxed) as _);
    if !window.0.is_null() {
        unsafe {
            let index = CLOCK_SIZES.iter().position(|v| *v == s.clock_size).unwrap_or(5);
            SendMessageW(GetDlgItem(window, ID_SCALE).unwrap_or_default(), CB_SETCURSEL, WPARAM(index), LPARAM(0));
            SendMessageW(GetDlgItem(window, ID_CLOCK).unwrap_or_default(), BM_SETCHECK, WPARAM(1), LPARAM(0));
        }
    }
}

static THUMBNAIL: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static BITMAP: AtomicIsize = AtomicIsize::new(0);

pub fn refresh() {
    THUMBNAIL.store(WINDOW.load(Ordering::Relaxed) != 0, Ordering::Relaxed);
}

pub fn pending() -> bool {
    THUMBNAIL.load(Ordering::Relaxed)
}

/// Only refresh on opening or applying edits. Keep the small bitmap, never a full frame.
pub unsafe fn thumbnail(shot: crate::lock_screen::Frame) {
    use windows::Win32::Graphics::Gdi::*;
    THUMBNAIL.store(false, Ordering::Relaxed);
    let hwnd = HWND(WINDOW.load(Ordering::Relaxed) as _);
    let Ok(image) = GetDlgItem(hwnd, ID_IMAGE) else { return };
    let mut rect = RECT::default();
    let _ = GetClientRect(image, &mut rect);
    let (w, h) = (rect.right, rect.bottom);
    let dc = GetDC(image);
    let bmp = CreateCompatibleBitmap(dc, w, h);
    let mem = CreateCompatibleDC(dc);
    let old = SelectObject(mem, bmp);
    let _ = SetStretchBltMode(mem, HALFTONE);
    let _ = SetBrushOrgEx(mem, 0, 0, None);
    let mut info = BITMAPINFO::default();
    info.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
    info.bmiHeader.biWidth = shot.width as i32;
    info.bmiHeader.biHeight = -(shot.height as i32);
    info.bmiHeader.biPlanes = 1;
    info.bmiHeader.biBitCount = 32;
    let scale = (w as f32 / shot.width as f32).min(h as f32 / shot.height as f32);
    let (tw, th) = ((scale * shot.width as f32).round() as i32, (scale * shot.height as f32).round() as i32);
    let _ = PatBlt(mem, 0, 0, w, h, BLACKNESS);
    StretchDIBits(
        mem,
        (w - tw) / 2,
        (h - th) / 2,
        tw,
        th,
        0,
        0,
        shot.width as i32,
        shot.height as i32,
        Some(shot.pixels.as_ptr().cast()),
        &info,
        DIB_RGB_COLORS,
        SRCCOPY,
    );
    SelectObject(mem, old);
    let _ = DeleteDC(mem);
    ReleaseDC(image, dc);
    SendMessageW(image, STM_SETIMAGE, WPARAM(IMAGE_BITMAP.0 as usize), LPARAM(bmp.0 as isize));
    replace_bitmap(bmp.0 as isize);
}

unsafe fn replace_bitmap(handle: isize) {
    let old = BITMAP.swap(handle, Ordering::Relaxed);
    if old != 0 {
        let _ = DeleteObject(HGDIOBJ(old as _));
    }
}

const SCENES: [(&str, Mode); 18] = [
    ("Lagoon", Mode::Lagoon),
    ("Sora", Mode::Sora),
    ("Ember", Mode::Ember),
    ("Still", Mode::Still),
    ("Moonveil", Mode::Moonveil),
    ("Opal", Mode::Opal),
    ("Crimson", Mode::Crimson),
    ("Alpenglow", Mode::Alpenglow),
    ("Moonlit Mountains", Mode::Landscape),
    ("Moonlit Ocean", Mode::Ocean),
    ("Planets & Moon close-up", Mode::Space),
    ("Custom model / knot", Mode::Object),
    ("Orbital rings", Mode::Sculpture(crate::scene::Shape::Orbit)),
    ("Lotus bloom", Mode::Sculpture(crate::scene::Shape::Bloom)),
    ("Triple helix", Mode::Sculpture(crate::scene::Shape::Gyre)),
    ("Pearl constellation", Mode::Sculpture(crate::scene::Shape::Pearls)),
    ("Ripple halo", Mode::Sculpture(crate::scene::Shape::Ripple)),
    ("Twisted ribbon", Mode::Sculpture(crate::scene::Shape::Twist)),
];
const BODY_SIZES: [(&str, f32); 5] =
    [("Small", 0.55), ("Fills the screen", 0.85), ("Big", 1.2), ("Huge close-up", 1.7), ("Surface fly-by", 2.4)];
const PHASE_NAMES: [&str; 5] = ["Tonight's real phase", "Full", "Gibbous", "Half", "Crescent"];
const SKIES: [(&str, SkyMode); 5] = [
    ("Follow my clock", SkyMode::Auto),
    ("Night", SkyMode::Night),
    ("Dawn", SkyMode::Dawn),
    ("Day", SkyMode::Day),
    ("Sunset", SkyMode::Dusk),
];
const MSAA: [(&str, u32); 4] = [("Off", 1), ("2x", 2), ("4x (recommended)", 4), ("8x", 8)];
const FPS_ACTIVE: [f64; 7] = [30.0, 45.0, 60.0, 75.0, 90.0, 120.0, 144.0];
const FPS_IDLE: [f64; 7] = [10.0, 15.0, 20.0, 24.0, 30.0, 45.0, 60.0];
const SIZES: [(&str, f32); 4] = [("Small", 0.30), ("Medium", 0.45), ("Large", 0.60), ("Huge", 0.80)];

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Open the window, or bring it to the front if it is already open.
pub fn open() {
    let existing = HWND(WINDOW.load(Ordering::Relaxed) as *mut _);
    unsafe {
        if !existing.0.is_null() && IsWindow(existing).as_bool() {
            refresh();
            let _ = ShowWindow(existing, SW_SHOWNORMAL);
            let _ = SetForegroundWindow(existing);
            return;
        }
        if let Err(e) = create() {
            crate::log(&format!("settings window failed: {e}"));
        }
    }
}

/// Lets Tab / arrow keys move between controls. Call from the message pump.
pub fn translate(msg: &MSG) -> bool {
    let h = HWND(WINDOW.load(Ordering::Relaxed) as *mut _);
    !h.0.is_null() && unsafe { (msg.hwnd == h || IsChild(h, msg.hwnd).as_bool()) && IsDialogMessageW(h, msg).as_bool() }
}

unsafe fn create() -> windows::core::Result<()> {
    let hinst = GetModuleHandleW(None)?;
    static REGISTERED: std::sync::Once = std::sync::Once::new();
    REGISTERED.call_once(|| {
        let wc = WNDCLASSEXW {
            cbSize: core::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(proc_),
            hInstance: hinst.into(),
            lpszClassName: w!("BloodWallpaperSettings"),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            hbrBackground: GetSysColorBrush(COLOR_WINDOW),
            hIcon: LoadIconW(hinst, PCWSTR(1 as _)).unwrap_or_else(|_| LoadIconW(None, IDI_APPLICATION).unwrap_or_default()),
            ..Default::default()
        };
        RegisterClassExW(&wc);
    });

    let dpi = GetDpiForSystem().max(96);
    let sc = |v: i32| v * dpi as i32 / 96;
    make_fonts(dpi);

    let client = RECT { left: 0, top: 0, right: sc(804), bottom: sc(594) };
    let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
    let mut r = client;
    let _ = AdjustWindowRectEx(&mut r, style, false, WS_EX_CONTROLPARENT);
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    let sx = GetSystemMetrics(SM_CXSCREEN);
    let sy = GetSystemMetrics(SM_CYSCREEN);

    let hwnd = CreateWindowExW(
        WS_EX_CONTROLPARENT,
        w!("BloodWallpaperSettings"),
        w!("Blood Wallpaper Settings"),
        style,
        (sx - w) / 2,
        (sy - h) / 2,
        w,
        h,
        None,
        None,
        hinst,
        None,
    )?;
    WINDOW.store(hwnd.0 as isize, Ordering::Relaxed);

    let s = Settings::load_or_create();
    let (lx, cx, cw, rh) = (sc(418), sc(554), sc(226), sc(32));
    let mut y = sc(18);

    heading(hwnd, "Wallpaper", lx, y, sc(350));
    y += sc(30);
    let combo = |label: &str, id: i32, items: &[&str], sel: usize, y: i32| {
        let (lx, cx, cw) = if id == ID_STYLE || id == ID_SCALE { (sc(24), sc(136), sc(248)) } else { (lx, cx, cw) };
        control(hwnd, w!("STATIC"), label, 0, lx, y + sc(3), cx - lx - sc(4), sc(22), LABEL + id);
        let c = control(hwnd, w!("COMBOBOX"), "", (CBS_DROPDOWNLIST as u32) | WS_VSCROLL.0 | WS_TABSTOP.0, cx, y, cw, sc(300), id);
        for it in items {
            let t = wide(it);
            SendMessageW(c, CB_ADDSTRING, WPARAM(0), LPARAM(t.as_ptr() as isize));
        }
        SendMessageW(c, CB_SETCURSEL, WPARAM(sel), LPARAM(0));
    };
    let names: Vec<&str> = SCENES.iter().map(|x| x.0).collect();
    combo("Scene", ID_SCENE, &names, SCENES.iter().position(|x| x.1 == s.scene).unwrap_or(0), y);
    y += rh;
    let names: Vec<&str> = SKIES.iter().map(|x| x.0).collect();
    combo("Sky", ID_SKY, &names, SKIES.iter().position(|x| x.1 == s.sky).unwrap_or(0), y);
    y += rh;
    let names: Vec<&str> = Material::ALL.iter().map(|m| m.display_name()).collect();
    combo("Object material", ID_MATERIAL, &names, s.material.index(), y);
    y += rh;
    let names: Vec<&str> = SIZES.iter().map(|x| x.0).collect();
    let size_sel = SIZES
        .iter()
        .enumerate()
        .min_by(|a, b| (a.1 .1 - s.object_size).abs().total_cmp(&(b.1 .1 - s.object_size).abs()))
        .map(|x| x.0)
        .unwrap_or(1);
    combo("Object size", ID_SIZE, &names, size_sel, y);
    y += rh;
    let names: Vec<&str> = crate::space::Body::ALL.iter().map(|b| b.display_name()).collect();
    combo("Planet / Moon", ID_BODY, &names, s.body.index(), y);
    y += rh;
    let names: Vec<&str> = BODY_SIZES.iter().map(|x| x.0).collect();
    let bsel = BODY_SIZES
        .iter()
        .enumerate()
        .min_by(|a, b| (a.1 .1 - s.body_size).abs().total_cmp(&(b.1 .1 - s.body_size).abs()))
        .map(|x| x.0)
        .unwrap_or(1);
    combo("Planet size", ID_BODY_SIZE, &names, bsel, y);
    y += rh;
    let psel = crate::config::PHASES
        .iter()
        .position(|p| match (p.1, s.moon_phase) {
            (None, None) => true,
            (Some(a), Some(b)) => (a - b).abs() < 1e-3,
            _ => false,
        })
        .unwrap_or(0);
    combo("Moon phase", ID_PHASE, &PHASE_NAMES, psel, y);
    y += rh + sc(10);

    let check = |label: &str, id: i32, on: bool, x: i32, y: i32| {
        let width = if id == ID_MOTION { sc(350) } else { sc(174) };
        let c = control(hwnd, w!("BUTTON"), label, (BS_AUTOCHECKBOX as u32) | WS_TABSTOP.0, x, y, width, sc(24), id);
        SendMessageW(c, BM_SETCHECK, WPARAM(on as usize), LPARAM(0));
    };
    let tip = control(hwnd, w!("STATIC"), "", 0, lx, sc(212), sc(352), sc(85), ID_TIP);
    let _ = SetPropW(tip, w!("hint"), windows::Win32::Foundation::HANDLE(1 as _));
    check("Shooting stars", ID_STARS, s.shooting_stars, lx, y);
    check("Drifting clouds", ID_CLOUDS, s.clouds, sc(606), y);
    y += sc(27);
    check("Aurora", ID_AURORA, s.aurora, lx, y);
    y += sc(41);
    heading(hwnd, "Performance", lx, y, sc(350));
    y += sc(30);
    let names: Vec<&str> = MSAA.iter().map(|x| x.0).collect();
    combo("Anti-aliasing", ID_MSAA, &names, MSAA.iter().position(|x| x.1 == s.msaa).unwrap_or(2), y);
    y += rh;
    let fa: Vec<String> = FPS_ACTIVE.iter().map(|f| format!("{f} fps")).collect();
    let fa_ref: Vec<&str> = fa.iter().map(String::as_str).collect();
    combo("Active", ID_FPS_ACTIVE, &fa_ref, nearest(&FPS_ACTIVE, s.active_fps), y);
    y += rh;
    let fi: Vec<String> = FPS_IDLE.iter().map(|f| format!("{f} fps")).collect();
    let fi_ref: Vec<&str> = fi.iter().map(String::as_str).collect();
    combo("Idle", ID_FPS_IDLE, &fi_ref, nearest(&FPS_IDLE, s.idle_fps), y);
    check("Start with Windows", ID_AUTOSTART, crate::autostart::is_enabled(), lx, sc(315));
    let button = |label: &str, id: i32, x: i32, y: i32, width: i32| {
        control(hwnd, w!("BUTTON"), label, WS_TABSTOP.0 | BS_PUSHBUTTON as u32, sc(x), sc(y), sc(width), sc(34), id);
    };
    button("Reset positions", ID_RESET, 418, 540, 133);
    button("Edit .ini", ID_EDIT_INI, 561, 540, 100);
    button("Done", ID_CLOSE, 675, 540, 105);

    let x = sc(24);
    control(hwnd, w!("STATIC"), "", 14 /* SS_BITMAP */ | 0x40 /* SS_REALSIZECONTROL */, x, sc(20), sc(360), sc(202), ID_IMAGE);
    heading(hwnd, "Clock", x, sc(238), sc(360));
    let style = crate::clock::Style::ALL.iter().position(|v| *v == s.clock_style).unwrap_or(0);
    combo("Style", ID_STYLE, &["Glass", "Pearl", "Digital 3D (vistas)"], style, sc(269));
    let size = CLOCK_SIZES
        .iter()
        .enumerate()
        .min_by(|a, b| (a.1 - s.clock_size).abs().total_cmp(&(b.1 - s.clock_size).abs()))
        .map(|x| x.0)
        .unwrap_or(1);
    combo("Size", ID_SCALE, &["40%", "50%", "60%", "75%", "90%", "100%", "110%", "120%", "135%", "150%", "165%"], size, sc(301));
    check("Desktop clock", ID_CLOCK, s.clock, x, sc(335));
    check("Show date", ID_DATE, s.clock_date, sc(210), sc(335));
    check("24-hour time", ID_24H, s.clock_24h, x, sc(363));
    check("Show seconds", ID_SECONDS, s.clock_seconds, sc(210), sc(363));

    heading(hwnd, "Lock screen", x, sc(409), sc(360));
    check("Animate wallpaper after sign-in", ID_MOTION, s.unlock_animation, x, sc(439));
    let hint = static_text(
        hwnd,
        "Live clock leaves your PC unlocked. Click Lock PC for Windows sign-in or press Esc to return.",
        x,
        sc(474),
        sc(360),
    );
    let _ = SetWindowPos(hint, None, 0, 0, sc(360), sc(57), SWP_NOMOVE | SWP_NOZORDER);
    let _ = SetPropW(hint, w!("hint"), windows::Win32::Foundation::HANDLE(1 as _));
    button("Open live clock", ID_PREVIEW, 24, 540, 153);
    button("Set lock screen picture", ID_CAPTURE, 187, 540, 197);
    button("Import…", 131, 418, 500, 106);
    button("Export…", 132, 532, 500, 106);
    button("Lock Windows", 133, 646, 500, 134);
    sync_controls(hwnd, &s);
    refresh();
    let _ = ShowWindow(hwnd, SW_SHOWNORMAL);
    let _ = SetForegroundWindow(hwnd);
    Ok(())
}

fn nearest(list: &[f64], v: f64) -> usize {
    list.iter().enumerate().min_by(|a, b| (a.1 - v).abs().total_cmp(&(b.1 - v).abs())).map(|x| x.0).unwrap_or(0)
}

unsafe fn make_fonts(dpi: u32) {
    let old = FONT.swap(0, Ordering::Relaxed);
    if old != 0 {
        let _ = DeleteObject(HGDIOBJ(old as *mut _));
    }
    let old = FONT_BOLD.swap(0, Ordering::Relaxed);
    if old != 0 {
        let _ = DeleteObject(HGDIOBJ(old as *mut _));
    }
    let mut ncm = NONCLIENTMETRICSW { cbSize: core::mem::size_of::<NONCLIENTMETRICSW>() as u32, ..Default::default() };
    if SystemParametersInfoForDpi(SPI_GETNONCLIENTMETRICS.0, ncm.cbSize, Some(&mut ncm as *mut _ as *mut _), 0, dpi).is_err() {
        return;
    }
    let mut lf = ncm.lfMessageFont;
    lf.lfHeight = lf.lfHeight * 11 / 10; // a touch larger than the system default
    FONT.store(CreateFontIndirectW(&lf).0 as isize, Ordering::Relaxed);
    lf.lfWeight = 600;
    lf.lfHeight = lf.lfHeight * 12 / 10;
    FONT_BOLD.store(CreateFontIndirectW(&lf).0 as isize, Ordering::Relaxed);
}

#[allow(clippy::too_many_arguments)]
unsafe fn control(parent: HWND, class: PCWSTR, text: &str, style: u32, x: i32, y: i32, w: i32, h: i32, id: i32) -> HWND {
    let t = wide(text);
    let hwnd = CreateWindowExW(
        WINDOW_EX_STYLE(0),
        class,
        PCWSTR(t.as_ptr()),
        WINDOW_STYLE(style) | WS_CHILD | WS_VISIBLE,
        x,
        y,
        w,
        h,
        parent,
        HMENU(id as isize as *mut _),
        GetModuleHandleW(None).unwrap_or_default(),
        None,
    )
    .unwrap_or_default();
    SendMessageW(hwnd, WM_SETFONT, WPARAM(FONT.load(Ordering::Relaxed) as usize), LPARAM(1));
    hwnd
}

unsafe fn static_text(parent: HWND, text: &str, x: i32, y: i32, w: i32) -> HWND {
    control(parent, w!("STATIC"), text, 0, x, y, w, 22 * GetDpiForSystem().max(96) as i32 / 96, -1)
}

unsafe fn heading(parent: HWND, text: &str, x: i32, y: i32, w: i32) {
    let h = static_text(parent, text, x, y, w);
    SendMessageW(h, WM_SETFONT, WPARAM(FONT_BOLD.load(Ordering::Relaxed) as usize), LPARAM(1));
}

unsafe fn checked(hwnd: HWND, id: i32) -> bool {
    SendMessageW(GetDlgItem(hwnd, id).unwrap_or_default(), BM_GETCHECK, WPARAM(0), LPARAM(0)).0 == 1
}

unsafe fn selected(hwnd: HWND, id: i32) -> usize {
    let r = SendMessageW(GetDlgItem(hwnd, id).unwrap_or_default(), CB_GETCURSEL, WPARAM(0), LPARAM(0)).0;
    r.max(0) as usize
}

unsafe fn sync_controls(hwnd: HWND, s: &Settings) {
    let sc = |v: i32| v * GetDpiForSystem().max(96) as i32 / 96;
    // Keep the same tab order and control IDs when changing scenes.
    let place = |id, x, y, visible| {
        if let Ok(c) = GetDlgItem(hwnd, id) {
            let flags = if visible { SWP_SHOWWINDOW } else { SWP_HIDEWINDOW };
            let _ = SetWindowPos(c, None, sc(x), sc(y), 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | flags);
        }
    };
    let row = |id, y, visible| {
        place(id, 554, y, visible);
        place(id + LABEL, 418, y + 3, visible);
    };
    let enabled = |id, on: bool| {
        if let Ok(control) = GetDlgItem(hwnd, id) {
            let _ = windows::Win32::UI::Input::KeyboardAndMouse::EnableWindow(control, on);
        }
    };
    let vista = s.scene.is_vista();
    let space = s.scene == Mode::Space;
    let photo = s.scene.backdrop();
    let object = matches!(s.scene, Mode::Object | Mode::Opal | Mode::Sculpture(_));
    row(ID_SKY, 84, vista);
    row(ID_MATERIAL, 84, object);
    row(ID_SIZE, 120, object);
    row(ID_BODY, 84, space);
    row(ID_BODY_SIZE, 120, space);
    let moon = space && s.body == crate::space::Body::Moon;
    row(ID_PHASE, if moon { 156 } else { 120 }, vista || moon);
    place(ID_STARS, 418, if moon { 192 } else { 156 }, vista || space);
    place(ID_CLOUDS, if photo { 418 } else { 606 }, if photo { 84 } else { 156 }, vista || s.scene == Mode::Alpenglow);
    place(ID_AURORA, 418, 184, vista);
    row(ID_MSAA, 380, !photo);
    enabled(ID_RESET, vista);
    let tip = match s.scene {
        Mode::Sora | Mode::Ember | Mode::Lagoon => "Turn off Desktop clock for a plain wallpaper. The live clock remains available.",
        Mode::Moonveil | Mode::Still => "Move the pointer across the desktop to shift the perspective.",
        Mode::Opal => "Drag on the desktop to rotate the knot.",
        Mode::Crimson => "The portrait overlaps the live clock. Adjust Clock size to change how much of the digits show.",
        Mode::Alpenglow => "The peak overlaps the clock at standard and large sizes. Turn off drifting clouds for a still foreground.",
        Mode::Landscape | Mode::Ocean => "Drag the moon to change the lighting. Choose Digital 3D to move the clock behind the scenery.",
        Mode::Space => "Drag to spin the globe. Choose the Moon to show its current phase or set your own.",
        Mode::Sculpture(_) => "Drag on the desktop to spin the sculpture. Change its finish and size above.",
        Mode::Object => "Drag to spin. Import a .wallpeper with model.obj, or use model.glb beside the app.",
    };
    let text = wide(tip);
    let _ = SetWindowTextW(GetDlgItem(hwnd, ID_TIP).unwrap_or_default(), PCWSTR(text.as_ptr()));
    place(ID_TIP, 418, if photo { 125 } else { 226 }, true);
    if photo {
        // The photographic scene has no MSAA target.
        place(ID_FPS_ACTIVE, 554, 380, true);
        place(LABEL + ID_FPS_ACTIVE, 418, 383, true);
        place(ID_FPS_IDLE, 554, 412, true);
        place(LABEL + ID_FPS_IDLE, 418, 415, true);
    } else {
        row(ID_FPS_ACTIVE, 412, true);
        row(ID_FPS_IDLE, 444, true);
    }
    let digital = vista && s.clock_style == crate::clock::Style::Digital;

    enabled(ID_DATE, !digital);
}

/// Persist only the edited control. In particular, editing the clock must never
/// quantize custom frame rates, positions, or model sizes to a preset.
unsafe fn apply(hwnd: HWND, id: i32) {
    let mut s = Settings::load_or_create();
    let pick = || selected(hwnd, id);
    let on = || checked(hwnd, id);
    match id {
        ID_SCENE => s.scene = SCENES[pick()].1,
        ID_SKY => s.sky = SKIES[pick()].1,
        ID_MATERIAL => {
            s.material = Material::ALL[pick()];
            s.matcap = None;
        }
        ID_SIZE => s.object_size = SIZES[pick()].1,
        ID_BODY => s.body = crate::space::Body::ALL[pick()],
        ID_BODY_SIZE => s.body_size = BODY_SIZES[pick()].1,
        ID_PHASE => s.moon_phase = crate::config::PHASES[pick()].1,
        ID_MSAA => s.msaa = MSAA[pick()].1,
        ID_FPS_ACTIVE => s.active_fps = FPS_ACTIVE[pick()],
        ID_FPS_IDLE => s.idle_fps = FPS_IDLE[pick()],
        ID_CLOCK => s.clock = on(),
        ID_STYLE => s.clock_style = crate::clock::Style::ALL[pick()],
        ID_SCALE => {
            s.clock_size = CLOCK_SIZES[pick()];
            s.clock = true;
            SendMessageW(GetDlgItem(hwnd, ID_CLOCK).unwrap_or_default(), BM_SETCHECK, WPARAM(1), LPARAM(0));
        }
        ID_DATE => s.clock_date = on(),
        ID_MOTION => s.unlock_animation = on(),
        ID_SECONDS => s.clock_seconds = on(),
        ID_24H => s.clock_24h = on(),
        ID_STARS => s.shooting_stars = on(),
        ID_CLOUDS => s.clouds = on(),
        ID_AURORA => s.aurora = on(),
        _ => return,
    }
    if s.idle_fps > s.active_fps {
        s.idle_fps = s.active_fps;
        SendMessageW(GetDlgItem(hwnd, ID_FPS_IDLE).unwrap_or_default(), CB_SETCURSEL, WPARAM(nearest(&FPS_IDLE, s.idle_fps)), LPARAM(0));
    }
    sync_controls(hwnd, &s);
    s.save();
    crate::RELOAD.store(true, Ordering::Relaxed);
}

unsafe extern "system" fn proc_(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_COMMAND => {
            let id = (wp.0 & 0xFFFF) as i32;
            let code = ((wp.0 >> 16) & 0xFFFF) as u32;
            match id {
                ID_STYLE | ID_SCALE | ID_SCENE | ID_SKY | ID_MATERIAL | ID_MSAA | ID_FPS_ACTIVE | ID_FPS_IDLE | ID_SIZE | ID_BODY | ID_BODY_SIZE | ID_PHASE
                    if code == CBN_SELCHANGE =>
                {
                    apply(hwnd,id)
                }
                ID_MOTION | ID_DATE | ID_CLOCK | ID_SECONDS | ID_24H | ID_STARS | ID_CLOUDS | ID_AURORA if code == BN_CLICKED => apply(hwnd,id),
                ID_AUTOSTART if code == BN_CLICKED => {
                    let want = checked(hwnd, ID_AUTOSTART);
                    if crate::autostart::set(want) {
                        crate::AUTOSTART_ON.store(want, Ordering::Relaxed);
                    }
                }
                131 | 132 if code == BN_CLICKED => {
                    match crate::pack::choose(hwnd,id==132) {
                        Ok(true) if id==131 => {
                            let _ = DestroyWindow(hwnd);
                            open();
                        }
                        Err(e) => crate::lock_screen::notice(&format!("Wallpaper pack: {e}"), MB_ICONWARNING),
                        _ => {}
                    }
                }
                133 if code == BN_CLICKED => crate::lock_screen::lock_now(),
                ID_PREVIEW if code == BN_CLICKED => crate::lock_screen::OPEN.store(true,Ordering::Relaxed),
                ID_CAPTURE if code == BN_CLICKED => crate::lock_screen::CAPTURE.store(true,Ordering::Relaxed),
                ID_RESET if code == BN_CLICKED => {
                    let mut s = Settings::load_or_create();
                    s.moon_mountains = None;
                    s.moon_ocean = None;
                    s.clock_mountains = None;
                    s.clock_ocean = None;
                    s.save();
                    crate::RELOAD.store(true, Ordering::Relaxed);
                }
                ID_EDIT_INI if code == BN_CLICKED => open_ini(),
                ID_CLOSE if code == BN_CLICKED => {
                    let _ = DestroyWindow(hwnd);
                }
                2 /* IDCANCEL: Esc */ => {
                    let _ = DestroyWindow(hwnd);
                }
                _ => {}
            }
            LRESULT(0)
        }
        WM_CTLCOLORSTATIC => {
            let dc = HDC(wp.0 as *mut _);
            SetBkMode(dc, TRANSPARENT);
            let ctl = HWND(lp.0 as *mut _);
            let is_hint = !GetPropW(ctl, w!("hint")).0.is_null();
            SetTextColor(dc, COLORREF(GetSysColor(if is_hint { COLOR_GRAYTEXT } else { COLOR_WINDOWTEXT })));
            LRESULT(GetSysColorBrush(COLOR_WINDOW).0 as isize)
        }
        WM_DESTROY => {
            WINDOW.store(0, Ordering::Relaxed);
            THUMBNAIL.store(false, Ordering::Relaxed);
            replace_bitmap(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

/// Opens the ini in Notepad (explicitly, so a missing .ini association can't block it).
pub fn open_ini() {
    let path = crate::config::settings_path();
    if !path.is_file() {
        Settings::default().save();
    }
    let p = wide(&format!("\"{}\"", path.display()));
    unsafe {
        let _ = windows::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow(ASFW_ANY);
        let r = windows::Win32::UI::Shell::ShellExecuteW(None, w!("open"), w!("notepad.exe"), PCWSTR(p.as_ptr()), None, SW_SHOWNORMAL);
        if r.0 as isize <= 32 {
            crate::log("could not start Notepad for the settings file");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn clock_size_steps_in_both_directions() {
        assert_eq!(step_size(0.4, false), 0.4);
        assert_eq!(step_size(1.65, true), 1.65);
        for pair in CLOCK_SIZES.windows(2) {
            assert_eq!(step_size(pair[0], true), pair[1]);
            assert_eq!(step_size(pair[1], false), pair[0]);
        }
    }
}
