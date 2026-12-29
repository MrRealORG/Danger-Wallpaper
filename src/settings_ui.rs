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

const SCENES: [(&str, Mode); 4] = [
    ("Moonlit Mountains", Mode::Landscape),
    ("Moonlit Ocean", Mode::Ocean),
    ("Planets & Moon close-up", Mode::Space),
    ("Floating Object / Model", Mode::Object),
];
const BODY_SIZES: [(&str, f32); 5] = [("Small", 0.55), ("Fills the screen", 0.85), ("Big", 1.2), ("Huge close-up", 1.7), ("Surface fly-by", 2.4)];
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
    !h.0.is_null() && unsafe { IsDialogMessageW(h, msg) }.as_bool()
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

    let client = RECT { left: 0, top: 0, right: sc(440), bottom: sc(680) };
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
    let (lx, cx, cw, rh) = (sc(20), sc(170), sc(250), sc(34));
    let mut y = sc(18);

    heading(hwnd, "Look", sc(20), y, sc(400));
    y += sc(30);
    let combo = |label: &str, id: i32, items: &[&str], sel: usize, y: i32| {
        static_text(hwnd, label, lx, y + sc(4), cx - lx - sc(8));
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

    heading(hwnd, "Performance", sc(20), y, sc(400));
    y += sc(30);
    let names: Vec<&str> = MSAA.iter().map(|x| x.0).collect();
    combo("Anti-aliasing", ID_MSAA, &names, MSAA.iter().position(|x| x.1 == s.msaa).unwrap_or(2), y);
    y += rh;
    let fa: Vec<String> = FPS_ACTIVE.iter().map(|f| format!("{f} fps")).collect();
    let fa_ref: Vec<&str> = fa.iter().map(String::as_str).collect();
    combo("While mouse moves", ID_FPS_ACTIVE, &fa_ref, nearest(&FPS_ACTIVE, s.active_fps), y);
    y += rh;
    let fi: Vec<String> = FPS_IDLE.iter().map(|f| format!("{f} fps")).collect();
    let fi_ref: Vec<&str> = fi.iter().map(String::as_str).collect();
    combo("When idle", ID_FPS_IDLE, &fi_ref, nearest(&FPS_IDLE, s.idle_fps), y);
    y += rh + sc(10);

    heading(hwnd, "Scene extras", sc(20), y, sc(400));
    y += sc(30);
    let check = |label: &str, id: i32, on: bool, x: i32, y: i32| {
        let c = control(hwnd, w!("BUTTON"), label, (BS_AUTOCHECKBOX as u32) | WS_TABSTOP.0, x, y, sc(195), sc(24), id);
        SendMessageW(c, BM_SETCHECK, WPARAM(if on { 1 } else { 0 }), LPARAM(0));
    };
    let (c1, c2) = (sc(24), sc(226));
    check("3D clock", ID_CLOCK, s.clock, c1, y);
    check("Shooting stars", ID_STARS, s.shooting_stars, c2, y);
    y += sc(28);
    check("Show seconds", ID_SECONDS, s.clock_seconds, c1, y);
    check("Drifting clouds", ID_CLOUDS, s.clouds, c2, y);
    y += sc(28);
    check("24-hour clock", ID_24H, s.clock_24h, c1, y);
    check("Aurora", ID_AURORA, s.aurora, c2, y);
    y += sc(28);
    check("Start with Windows", ID_AUTOSTART, crate::autostart::is_enabled(), c1, y);
    y += sc(36);

    let hint = static_text(
        hwnd,
        "Tip: drag the moon or the clock with your mouse; they can sink behind the mountains. Drag a planet or the object to spin it.",
        sc(20),
        y,
        sc(400),
    );
    let _ = SetWindowPos(hint, None, 0, 0, sc(400), sc(40), SWP_NOMOVE | SWP_NOZORDER);
    let _ = SetPropW(hint, w!("hint"), windows::Win32::Foundation::HANDLE(1 as _));

    let by = sc(680) - sc(50);
    control(hwnd, w!("BUTTON"), "Reset positions", (BS_PUSHBUTTON as u32) | WS_TABSTOP.0, sc(20), by, sc(130), sc(32), ID_RESET);
    control(hwnd, w!("BUTTON"), "Edit .ini file", (BS_PUSHBUTTON as u32) | WS_TABSTOP.0, sc(160), by, sc(120), sc(32), ID_EDIT_INI);
    control(hwnd, w!("BUTTON"), "Close", (BS_DEFPUSHBUTTON as u32) | WS_TABSTOP.0, sc(330), by, sc(90), sc(32), ID_CLOSE);

    let _ = ShowWindow(hwnd, SW_SHOWNORMAL);
    let _ = SetForegroundWindow(hwnd);
    Ok(())
}

fn nearest(list: &[f64], v: f64) -> usize {
    list.iter()
        .enumerate()
        .min_by(|a, b| (a.1 - v).abs().total_cmp(&(b.1 - v).abs()))
        .map(|x| x.0)
        .unwrap_or(0)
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

/// Read every control, write the ini, and ask the render loop to apply it.
unsafe fn apply(hwnd: HWND) {
    let mut s = Settings::load_or_create();
    s.scene = SCENES[selected(hwnd, ID_SCENE).min(SCENES.len() - 1)].1;
    s.sky = SKIES[selected(hwnd, ID_SKY).min(SKIES.len() - 1)].1;
    let m = Material::ALL[selected(hwnd, ID_MATERIAL).min(Material::ALL.len() - 1)];
    if m != s.material {
        s.material = m;
        s.matcap = None; // picking a built-in material replaces a custom MatCap
    }
    s.object_size = SIZES[selected(hwnd, ID_SIZE).min(SIZES.len() - 1)].1;
    s.body = crate::space::Body::ALL[selected(hwnd, ID_BODY).min(crate::space::Body::ALL.len() - 1)];
    s.body_size = BODY_SIZES[selected(hwnd, ID_BODY_SIZE).min(BODY_SIZES.len() - 1)].1;
    s.moon_phase = crate::config::PHASES[selected(hwnd, ID_PHASE).min(crate::config::PHASES.len() - 1)].1;
    s.msaa = MSAA[selected(hwnd, ID_MSAA).min(MSAA.len() - 1)].1;
    s.active_fps = FPS_ACTIVE[selected(hwnd, ID_FPS_ACTIVE).min(FPS_ACTIVE.len() - 1)];
    s.idle_fps = FPS_IDLE[selected(hwnd, ID_FPS_IDLE).min(FPS_IDLE.len() - 1)].min(s.active_fps);
    s.clock = checked(hwnd, ID_CLOCK);
    s.clock_seconds = checked(hwnd, ID_SECONDS);
    s.clock_24h = checked(hwnd, ID_24H);
    s.shooting_stars = checked(hwnd, ID_STARS);
    s.clouds = checked(hwnd, ID_CLOUDS);
    s.aurora = checked(hwnd, ID_AURORA);
    s.save();
    crate::RELOAD.store(true, Ordering::Relaxed);
}

unsafe extern "system" fn proc_(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_COMMAND => {
            let id = (wp.0 & 0xFFFF) as i32;
            let code = ((wp.0 >> 16) & 0xFFFF) as u32;
            match id {
                ID_SCENE | ID_SKY | ID_MATERIAL | ID_MSAA | ID_FPS_ACTIVE | ID_FPS_IDLE | ID_SIZE | ID_BODY | ID_BODY_SIZE | ID_PHASE
                    if code == CBN_SELCHANGE =>
                {
                    apply(hwnd)
                }
                ID_CLOCK | ID_SECONDS | ID_24H | ID_STARS | ID_CLOUDS | ID_AURORA if code == BN_CLICKED => apply(hwnd),
                ID_AUTOSTART if code == BN_CLICKED => {
                    let want = checked(hwnd, ID_AUTOSTART);
                    if crate::autostart::set(want) {
                        crate::AUTOSTART_ON.store(want, Ordering::Relaxed);
                    }
                }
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
