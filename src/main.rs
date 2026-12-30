//! blood-wallpaper: ultra-light native 3D live wallpaper for Windows 10/11.
//!
//! Usage: blood-wallpaper.exe [model.glb] [--material ceramic|chrome|glass|gold]
//! Settings: tray > Settings (native window), stored in blood-wallpaper.ini beside the exe.
//! Interaction: drag the moon or the 3D clock across the sky (they can set behind the mountains);
//! drag the floating object to spin it.
//!
//! Loop design (one thread):
//! * Visible:  render, then sleep on a high-resolution waitable timer while still waking for
//!             messages. 60 FPS while the cursor moves over the desktop, easing to 30 FPS idle.
//! * Hidden:   (desktop covered, session locked, display off) block in `WaitMessage`: 0% CPU/GPU.
//!             WinEvents (foreground / minimize / move) and a slow timer wake it to re-check.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod autostart;
mod config;
mod clock;
mod pack;
mod lock_screen;
mod desktop;
mod imaging;
mod mesh;
mod occlusion;
mod renderer;
mod scene;
mod settings_ui;
mod sky;
mod space;
mod textures;
mod tray;
mod vista;

use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use config::Settings;
use renderer::{Framing, Look, Renderer};
use scene::{FrameInput, FrameUniforms, Mode, SceneState};
use textures::Material;

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::{MonitorFromPoint, GetMonitorInfoW, MONITORINFO, MONITOR_DEFAULTTOPRIMARY};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};
use windows::Win32::System::Power::RegisterPowerSettingNotification;
use windows::Win32::System::RemoteDesktop::{WTSRegisterSessionNotification, NOTIFY_FOR_THIS_SESSION};
use windows::Win32::System::SystemServices::GUID_CONSOLE_DISPLAY_STATE;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
use windows::Win32::UI::WindowsAndMessaging::*;

// ------------------------------------------------------------------------------- shared flags
// Written by the window procedure / WinEvent callback, read by the loop. No locks, no heap.

static QUIT: AtomicBool = AtomicBool::new(false);
pub(crate) static RELOAD: AtomicBool = AtomicBool::new(false);
/// Tray "Reload": also re-read the model file even if its path did not change.
static MANUAL_RELOAD: AtomicBool = AtomicBool::new(false);
static DISPLAY_CHANGED: AtomicBool = AtomicBool::new(false);
static SHELL_RESTARTED: AtomicBool = AtomicBool::new(false);
static OCCLUSION_DIRTY: AtomicBool = AtomicBool::new(true);
static SESSION_LOCKED: AtomicBool = AtomicBool::new(false);
static DISPLAY_OFF: AtomicBool = AtomicBool::new(false);
static USER_PAUSED: AtomicBool = AtomicBool::new(false);
static TOGGLE_AUTOSTART: AtomicBool = AtomicBool::new(false);
static OPEN_SETTINGS: AtomicBool = AtomicBool::new(false);
/// 0 = no request, otherwise Material index + 1.
static MATERIAL_REQUEST: AtomicU32 = AtomicU32::new(0);
// Menu check-mark state mirrored by the loop.
static CUR_MATERIAL: AtomicU32 = AtomicU32::new(0);
static CUSTOM_MATCAP: AtomicBool = AtomicBool::new(false);
pub(crate) static AUTOSTART_ON: AtomicBool = AtomicBool::new(false);
/// 0 = no request, otherwise scene::Mode index + 1.
static SCENE_REQUEST: AtomicU32 = AtomicU32::new(0);
static CUR_SCENE: AtomicU32 = AtomicU32::new(0);
/// Set by the slow timer: re-check the clock for the time-of-day sky.
static SKY_TICK: AtomicBool = AtomicBool::new(false);
static ON_BATTERY: AtomicBool = AtomicBool::new(false);
static mut WM_TASKBAR_CREATED: u32 = 0;

const TIMER_OCCLUSION: usize = 1;
const TIMER_DEBOUNCE: usize = 2;
const OCCLUSION_POLL_MS: u32 = 1500;
const OCCLUSION_DEBOUNCE_S: f64 = 0.12;

const ACTIVE_HOLD_S: f64 = 1.2;
const FADE_IN_S: f64 = 1.4;
/// Frame-rate caps while running on battery or with Battery Saver on.
const BATTERY_ACTIVE_FPS: f64 = 30.0;
const BATTERY_IDLE_FPS: f64 = 20.0;

pub fn log(msg: &str) {
    let mut wide: Vec<u16> = "[blood-wallpaper] ".encode_utf16().collect();
    wide.extend(msg.encode_utf16());
    wide.extend_from_slice(&[13, 10, 0]);
    unsafe { windows::Win32::System::Diagnostics::Debug::OutputDebugStringW(PCWSTR(wide.as_ptr())) };
}

// ------------------------------------------------------------------------------- window procs

unsafe extern "system" fn control_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_HOTKEY => {
            match wp.0 {
                21 => lock_screen::OPEN.store(true,Ordering::Relaxed),
                22 | 23 => settings_ui::resize_clock(wp.0==22),
                _ => {}
            }
            LRESULT(0)
        }
        tray::WM_TRAY => {
            let ev = (lp.0 & 0xFFFF) as u32;
            if ev == WM_LBUTTONDBLCLK {
                OPEN_SETTINGS.store(true, Ordering::Relaxed);
                return LRESULT(0);
            }
            if ev == WM_RBUTTONUP || ev == WM_CONTEXTMENU {
                let st = tray::MenuState {
                    material: Material::ALL[CUR_MATERIAL.load(Ordering::Relaxed) as usize % Material::ALL.len()],
                    custom_matcap: CUSTOM_MATCAP.load(Ordering::Relaxed),
                    autostart: AUTOSTART_ON.load(Ordering::Relaxed),
                    paused: USER_PAUSED.load(Ordering::Relaxed),
                    scene: Mode::ALL[CUR_SCENE.load(Ordering::Relaxed) as usize % Mode::ALL.len()],
                };
                match tray::show_menu(hwnd, &st) {
                    tray::CMD_RELOAD => {
                        MANUAL_RELOAD.store(true, Ordering::Relaxed);
                        RELOAD.store(true, Ordering::Relaxed);
                    }
                    tray::CMD_SMALLER => settings_ui::resize_clock(false),
                    tray::CMD_LARGER => settings_ui::resize_clock(true),
                    tray::CMD_LOCK => lock_screen::lock_now(),
                    tray::CMD_PREVIEW => lock_screen::OPEN.store(true, Ordering::Relaxed),
                    tray::CMD_EXIT => QUIT.store(true, Ordering::Relaxed),
                    tray::CMD_AUTOSTART => TOGGLE_AUTOSTART.store(true, Ordering::Relaxed),
                    tray::CMD_SETTINGS => OPEN_SETTINGS.store(true, Ordering::Relaxed),
                    tray::CMD_PAUSE => {
                        let p = !USER_PAUSED.load(Ordering::Relaxed);
                        USER_PAUSED.store(p, Ordering::Relaxed);
                        tray::set_paused(hwnd, p);
                        OCCLUSION_DIRTY.store(true, Ordering::Relaxed);
                    }
                    c if (tray::CMD_SCENE..tray::CMD_SCENE + Mode::ALL.len()).contains(&c) => {
                        SCENE_REQUEST.store((c - tray::CMD_SCENE) as u32 + 1, Ordering::Relaxed);
                    }
                    c if (tray::CMD_MATERIAL..tray::CMD_MATERIAL + Material::ALL.len()).contains(&c) => {
                        MATERIAL_REQUEST.store((c - tray::CMD_MATERIAL) as u32 + 1, Ordering::Relaxed);
                    }
                    _ => {}
                }
            }
            LRESULT(0)
        }
        WM_TIMER => {
            if wp.0 == TIMER_DEBOUNCE {
                let _ = KillTimer(hwnd, TIMER_DEBOUNCE);
            } else {
                SKY_TICK.store(true, Ordering::Relaxed);
            }
            OCCLUSION_DIRTY.store(true, Ordering::Relaxed);
            LRESULT(0)
        }
        WM_DISPLAYCHANGE | WM_DPICHANGED | WM_SETTINGCHANGE => {
            DISPLAY_CHANGED.store(true, Ordering::Relaxed);
            OCCLUSION_DIRTY.store(true, Ordering::Relaxed);
            LRESULT(0)
        }
        WM_WTSSESSION_CHANGE => {
            match wp.0 as u32 {
                WTS_SESSION_LOCK => SESSION_LOCKED.store(true, Ordering::Relaxed),
                WTS_SESSION_UNLOCK => {
                    SESSION_LOCKED.store(false, Ordering::Relaxed);
                    lock_screen::UNLOCKED.store(true, Ordering::Relaxed);
                    SKY_TICK.store(true, Ordering::Relaxed);
                }
                _ => {}
            }
            OCCLUSION_DIRTY.store(true, Ordering::Relaxed);
            LRESULT(0)
        }
        WM_POWERBROADCAST => {
            if wp.0 as u32 == PBT_APMPOWERSTATUSCHANGE {
                refresh_battery();
            }
            if wp.0 as u32 == PBT_POWERSETTINGCHANGE && lp.0 != 0 {
                let setting = &*(lp.0 as *const windows::Win32::System::Power::POWERBROADCAST_SETTING);
                if setting.PowerSetting == GUID_CONSOLE_DISPLAY_STATE {
                    // 0 = off, 1 = on, 2 = dimmed
                    DISPLAY_OFF.store(setting.Data[0] == 0, Ordering::Relaxed);
                    OCCLUSION_DIRTY.store(true, Ordering::Relaxed);
                }
            }
            LRESULT(1)
        }
        WM_CLOSE | WM_ENDSESSION => {
            QUIT.store(true, Ordering::Relaxed);
            LRESULT(0)
        }
        _ => {
            if msg != 0 && msg == WM_TASKBAR_CREATED {
                SHELL_RESTARTED.store(true, Ordering::Relaxed);
                return LRESULT(0);
            }
            DefWindowProcW(hwnd, msg, wp, lp)
        }
    }
}

unsafe extern "system" fn surface_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_ERASEBKGND => LRESULT(1), // D3D owns every pixel
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_NCHITTEST => LRESULT(HTTRANSPARENT as isize),
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

unsafe extern "system" fn win_event(
    _hook: HWINEVENTHOOK,
    event: u32,
    _hwnd: HWND,
    id_object: i32,
    id_child: i32,
    _thread: u32,
    _time: u32,
) {
    // Ignore caret / cursor / child-object noise; only whole-window changes matter.
    if event == EVENT_OBJECT_LOCATIONCHANGE && (id_object != OBJID_WINDOW.0 || id_child != CHILDID_SELF as i32) {
        return;
    }
    OCCLUSION_DIRTY.store(true, Ordering::Relaxed);
}

// ------------------------------------------------------------------------------- helpers

fn qpc() -> i64 {
    let mut v = 0i64;
    unsafe {
        let _ = QueryPerformanceCounter(&mut v);
    }
    v
}

fn primary_monitor() -> RECT {
    unsafe {
        let mon = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
        let mut mi = MONITORINFO { cbSize: core::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        if GetMonitorInfoW(mon, &mut mi).as_bool() {
            mi.rcMonitor
        } else {
            desktop::virtual_screen()
        }
    }
}

fn framing() -> Framing {
    Framing { surface: desktop::virtual_screen(), primary: primary_monitor() }
}

/// Command-line overrides (this session only; never written to the settings file).
#[derive(Default)]
struct Args {
    model: Option<PathBuf>,
    material: Option<Material>,
}

fn parse_args() -> Args {
    let mut args = Args::default();
    let mut it = std::env::args().skip(1);
    while let Some(a) = it.next() {
        if a == "--material" {
            args.material = it.next().as_deref().and_then(Material::from_arg).or(args.material);
        } else if let Some(m) = a.strip_prefix("--material=").and_then(Material::from_arg) {
            args.material = Some(m);
        } else if a.to_ascii_lowercase().ends_with(".glb") {
            args.model = Some(PathBuf::from(a));
        }
    }
    args
}

/// Settings file + command-line overrides.
fn effective_settings(args: &Args) -> Settings {
    let mut s = Settings::load_or_create();
    if let Some(m) = &args.model {
        s.model = Some(m.clone());
    }
    if let Some(m) = args.material {
        s.material = m;
    }
    s
}

fn refresh_battery() {
    let mut st = windows::Win32::System::Power::SYSTEM_POWER_STATUS::default();
    if unsafe { windows::Win32::System::Power::GetSystemPowerStatus(&mut st) }.is_ok() {
        // ACLineStatus 0 = on battery; SystemStatusFlag 1 = Battery Saver on.
        ON_BATTERY.store(st.ACLineStatus == 0 || st.SystemStatusFlag == 1, Ordering::Relaxed);
    }
}

fn file_stamp(path: &Path) -> Option<std::time::SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

type ModelTexture = Option<std::sync::Arc<mesh::GlbTexture>>;

/// Geometry for the current settings: landscape, ocean, a planet, the user's .glb, or the knot.
fn build_mesh(s: &Settings) -> (Option<PathBuf>, mesh::MeshData, ModelTexture) {
    match s.scene {
        Mode::Alpenglow | Mode::Crimson | Mode::Lagoon | Mode::Sora | Mode::Ember => (None, mesh::backdrop(), None),
        Mode::Landscape => {
            let m = mesh::landscape();
            log(&format!("landscape ready ({} triangles)", m.mesh_index_count / 3));
            (None, m, None)
        }
        Mode::Ocean => {
            let m = mesh::ocean();
            log(&format!("ocean ready ({} triangles)", m.mesh_index_count / 3));
            (None, m, None)
        }
        Mode::Space => (None, mesh::space_body(s.body.info().ring), None),
        Mode::Sculpture(shape) => (None, mesh::sculpture::build(shape), None),
        Mode::Still | Mode::Moonveil | Mode::Opal => {
            let pack: &[u8] = match s.scene {
                Mode::Still => include_bytes!("../examples/Still.wallpeper"),
                Mode::Moonveil => include_bytes!("../examples/Moonveil.wallpeper"),
                Mode::Opal => include_bytes!("../examples/Opal.wallpeper"),
                _ => unreachable!(),
            };
            let geometry = pack::unpack(pack).ok().and_then(|(_,obj)|obj).and_then(|text|mesh::obj(&text).ok());
            (None, geometry.unwrap_or_else(mesh::torus_knot), None)
        }
        Mode::Object => {
            let path = find_model(&s.model);
            let (m, t) = load_mesh(path.as_deref());
            (path, m, t.map(std::sync::Arc::new))
        }
    }
}

fn make_look(s: &Settings, tex: &ModelTexture) -> Look {
    let mut l = Look::from_settings(s);
    l.model_texture = tex.clone();
    l
}

/// Planet / moon orientation: spin about its own axis (plus your drag), axial tilt, a slight
/// lean toward you; the Blood core's parallax offset is scaled down to planet size.
fn space_model(m: &mut [f32; 16], body: space::Body, t: f32, drag_yaw: f32, drag_pitch: f32) {
    let info = body.info();
    let mut yaw = t * info.spin + drag_yaw;
    // A slight lean toward you; more for Saturn so its rings open up.
    let mut pitch = if body == space::Body::Saturn { -0.42 } else { -0.28 } + drag_pitch;
    if body == space::Body::Moon {
        // Tidally locked: the near side faces us, rocking gently (libration).
        yaw += 0.12 * (t * 0.07).sin();
        pitch = -0.04 + 0.09 * (t * 0.05).sin() + drag_pitch;
    }
    let tilt = -info.tilt.to_radians();
    let (sy, cy) = yaw.sin_cos();
    let (sz, cz) = tilt.sin_cos();
    let (sp, cp) = pitch.sin_cos();
    let ry = [[cy, 0.0, -sy], [0.0, 1.0, 0.0], [sy, 0.0, cy]];
    let rz = [[cz, sz, 0.0], [-sz, cz, 0.0], [0.0, 0.0, 1.0]];
    let rx = [[1.0, 0.0, 0.0], [0.0, cp, sp], [0.0, -sp, cp]];
    let mul = |a: [[f32; 3]; 3], b: [[f32; 3]; 3]| {
        let mut r = [[0.0f32; 3]; 3];
        for i in 0..3 {
            for j in 0..3 {
                r[i][j] = a[i][0] * b[0][j] + a[i][1] * b[1][j] + a[i][2] * b[2][j];
            }
        }
        r
    };
    let r = mul(mul(ry, rz), rx);
    let (tx, ty) = (m[12] * 0.06, m[13] * 0.06);
    *m = [
        r[0][0], r[0][1], r[0][2], 0.0,
        r[1][0], r[1][1], r[1][2], 0.0,
        r[2][0], r[2][1], r[2][2], 0.0,
        tx, ty, 0.0, 1.0,
    ];
}

fn mirror_menu_state(s: &Settings) {
    CUR_SCENE.store(s.scene.index() as u32, Ordering::Relaxed);
    CUR_MATERIAL.store(s.material.index() as u32, Ordering::Relaxed);
    CUSTOM_MATCAP.store(s.matcap.as_ref().is_some_and(|p| p.is_file()), Ordering::Relaxed);
}

/// Clock digits and sky FX for the current settings (local time read once per frame: cheap).
fn vista_state(s: &Settings, it: &vista::Interact) -> renderer::Vista {
    let st = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    let mut h = st.wHour as f32;
    if !s.clock_24h {
        h = (st.wHour % 12) as f32;
        if h == 0.0 {
            h = 12.0;
        }
    }
    let l = vista::layout(s.scene);
    let c = it.clock_world(s.scene);
    let on = |b: bool| if b { 1.0 } else { 0.0 };
    renderer::Vista {
        moon: it.moon_world(s.scene),
        clock: [c[0], c[1], c[2], l.clock_height*s.clock_size],
        clock_time: [h, st.wMinute as f32, st.wSecond as f32, on(s.clock_seconds)],
        fx: [on(s.shooting_stars), on(s.clouds), on(s.aurora), on(s.clock && s.clock_style == clock::Style::Digital)],
    }
}

fn save_spots(s: &mut Settings, it: &vista::Interact) {
    let moon = Some(it.moon_azel());
    let clock = Some(it.clock_azel());
    s.set_spots(s.scene, moon, clock);
    let mut saved = Settings::load_or_create();
    saved.set_spots(s.scene, moon, clock);
    saved.save();
}

/// Explicit path, else `model.glb` beside the exe, else `assets/model.glb` in the working dir.
fn find_model(explicit: &Option<PathBuf>) -> Option<PathBuf> {
    if let Some(p) = explicit {
        return Some(p.clone());
    }
    let beside = Some(config::exe_dir().join("model.glb"));
    [beside, Some(PathBuf::from("assets").join("model.glb"))]
        .into_iter()
        .flatten()
        .find(|p| p.is_file())
}

fn load_mesh(path: Option<&Path>) -> (mesh::MeshData, Option<mesh::GlbTexture>) {
    if let Some(p) = path {
        let loaded = if p.extension().is_some_and(|e| e == "obj") {
            std::fs::read_to_string(p).map_err(|e|e.to_string()).and_then(|s|mesh::obj(&s).map(|m|(m,None)).map_err(String::from))
        } else {mesh::load_glb(p)};
        match loaded {
            Ok((m, t)) => {
                log(&format!(
                    "loaded {} ({} triangles{})",
                    p.display(),
                    m.mesh_index_count / 3,
                    if t.is_some() { ", textured" } else { "" }
                ));
                return (m, t);
            }
            Err(e) => log(&format!("model load failed, using procedural torus knot: {e}")),
        }
    }
    (mesh::torus_knot(), None)
}

/// Trim the working set after startup / reloads (CPU-side texture + mesh copies are gone).
fn trim_memory() {
    unsafe {
        let _ = windows::Win32::System::ProcessStatus::K32EmptyWorkingSet(GetCurrentProcess());
    }
}

/// Windows 11 "efficiency mode": EcoQoS scheduling for a background app.
fn enable_eco_qos() {
    unsafe {
        let state = PROCESS_POWER_THROTTLING_STATE {
            Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
            ControlMask: PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
            StateMask: PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
        };
        let _ = SetProcessInformation(
            GetCurrentProcess(),
            ProcessPowerThrottling,
            &state as *const _ as *const _,
            core::mem::size_of::<PROCESS_POWER_THROTTLING_STATE>() as u32,
        );
        let _ = SetPriorityClass(GetCurrentProcess(), BELOW_NORMAL_PRIORITY_CLASS);
    }
}

fn register_class(name: PCWSTR, proc_: WNDPROC) -> windows::core::Result<()> {
    unsafe {
        let hinst = GetModuleHandleW(None)?;
        let wc = WNDCLASSEXW {
            cbSize: core::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: proc_,
            hInstance: hinst.into(),
            lpszClassName: name,
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            ..Default::default()
        };
        if RegisterClassExW(&wc) == 0 {
            return Err(windows::core::Error::from_win32());
        }
        Ok(())
    }
}

fn create_surface_window(parent: Option<HWND>) -> windows::core::Result<HWND> {
    unsafe {
        let hinst = GetModuleHandleW(None)?;
        let vs = desktop::virtual_screen();
        CreateWindowExW(
            WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
            w!("BloodWallpaperSurface"),
            w!("Blood Wallpaper"),
            if parent.is_some() { WS_CHILD | WS_CLIPSIBLINGS | WS_CLIPCHILDREN } else { WS_POPUP },
            vs.left,
            vs.top,
            vs.right - vs.left,
            vs.bottom - vs.top,
            parent.unwrap_or_default(),
            None,
            hinst,
            None,
        )
    }
}

/// Create the surface window, hook it into the desktop, and build the renderer.
fn build_surface(look: &Look, msaa: u32, mesh: &mesh::MeshData) -> Option<(HWND, desktop::DesktopHost, Renderer)> {
    let host = desktop::locate()?;
    // If the shell rejects reparenting, ask Windows to create the surface
    // directly in the wallpaper host. Never leave a failed popup over the desktop.
    let attach = |parent| {
        let hwnd = create_surface_window(parent).ok()?;
        match desktop::attach(hwnd, &host) {
            Ok(()) => Some(hwnd),
            Err(e) => {
                log(&format!("desktop attach failed: {e}"));
                unsafe { let _ = DestroyWindow(hwnd); }
                None
            }
        }
    };
    let hwnd = attach(None).or_else(|| attach(Some(host.parent)))?;
    match Renderer::new(hwnd, framing(), look, msaa, mesh) {
        Ok(r) => {
            log(&format!(
                "renderer ready (flip model: {}, msaa: {}x, layout: {:?})",
                r.is_flip_model(),
                r.msaa(),
                host.layout
            ));
            Some((hwnd, host, r))
        }
        Err(e) => {
            log(&format!("renderer init failed: {e}"));
            unsafe {
                let _ = DestroyWindow(hwnd);
            }
            None
        }
    }
}

// ------------------------------------------------------------------------------- main

fn main() {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }

    // Single instance.
    let _instance = unsafe { CreateMutexW(None, true, w!("Local\\BloodWallpaper.SingleInstance")) };
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        if std::env::args().any(|a|a=="--background") {return;}
        unsafe {
            if let Ok(control) = FindWindowW(w!("BloodWallpaperControl"), w!("Blood Wallpaper Control")) {
                // Older versions also understand the tray double-click message.
                let _ = PostMessageW(control, tray::WM_TRAY, WPARAM(0), LPARAM(WM_LBUTTONDBLCLK as isize));
            }
        }
        return;
    }

    if let Err(e) = run() {
        log(&format!("fatal: {e}"));
        unsafe {
            MessageBoxW(None, w!("Blood Wallpaper could not start. See DebugView for details."), w!("Blood Wallpaper"), MB_ICONERROR);
        }
    }
    desktop::refresh_static_wallpaper();
}

fn run() -> windows::core::Result<()> {
    let args = parse_args();
    enable_eco_qos();
    unsafe {
        // WIC (custom images) needs COM on this thread.
        let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED);
    }
    OPEN_SETTINGS.store(!std::env::args().any(|a|a=="--background"), Ordering::Relaxed);
    let mut settings = effective_settings(&args);
    mirror_menu_state(&settings);
    AUTOSTART_ON.store(autostart::is_enabled(), Ordering::Relaxed);
    refresh_battery();

    register_class(w!("BloodWallpaperControl"), Some(control_proc))?;
    register_class(w!("BloodPreview"), Some(lock_screen::proc))?;
    register_class(w!("BloodWallpaperSurface"), Some(surface_proc))?;
    unsafe {
        WM_TASKBAR_CREATED = RegisterWindowMessageW(w!("TaskbarCreated"));
    }

    // Hidden top-level control window: tray, broadcasts (display / TaskbarCreated), timers.
    let control = unsafe {
        CreateWindowExW(
            WS_EX_TOOLWINDOW,
            w!("BloodWallpaperControl"),
            w!("Blood Wallpaper Control"),
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            GetModuleHandleW(None)?,
            None,
        )?
    };
    tray::set_icon_material(settings.material);
    tray::add(control);
    unsafe {
        use windows::Win32::UI::Input::KeyboardAndMouse::*;
        for (id,key) in [(21,VK_L),(22,VK_OEM_PLUS),(23,VK_OEM_MINUS)] {
            if RegisterHotKey(control,id,MOD_CONTROL | MOD_ALT | MOD_NOREPEAT,key.0 as u32).is_err() {
                log(&format!("Shortcut {id} unavailable. Use the tray menu."));
            }
        }
        let _ = WTSRegisterSessionNotification(control, NOTIFY_FOR_THIS_SESSION);
        let _ = RegisterPowerSettingNotification(HANDLE(control.0), &GUID_CONSOLE_DISPLAY_STATE, DEVICE_NOTIFY_WINDOW_HANDLE);
        SetTimer(control, TIMER_OCCLUSION, OCCLUSION_POLL_MS, None);
    }

    // Out-of-context WinEvent hooks (delivered through our message queue; not a mouse hook).
    let hooks: [HWINEVENTHOOK; 3] = unsafe {
        [
            SetWinEventHook(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, None, Some(win_event), 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS),
            SetWinEventHook(EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND, None, Some(win_event), 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS),
            SetWinEventHook(EVENT_OBJECT_DESTROY, EVENT_OBJECT_LOCATIONCHANGE, None, Some(win_event), 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS),
        ]
    };

    let (mut model_path, mut mesh, mut model_tex) = build_mesh(&settings);
    let mut look = make_look(&settings, &model_tex);
    let (mut surface, mut host, mut renderer) =
        build_surface(&look, settings.msaa, &mesh).ok_or_else(|| windows::core::Error::from(E_FAIL))?;
    // CPU-side mesh is only needed again for device-loss rebuilds; keep it (small) and trim pages.
    trim_memory();

    // High-resolution waitable timer for frame pacing (falls back to the classic timer).
    let timer = unsafe {
        CreateWaitableTimerExW(None, PCWSTR::null(), CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, TIMER_ALL_ACCESS.0)
            .or_else(|_| CreateWaitableTimerExW(None, PCWSTR::null(), 0, TIMER_ALL_ACCESS.0))?
    };

    let mut freq = 0i64;
    unsafe {
        let _ = QueryPerformanceFrequency(&mut freq);
    }
    let freq = freq as f64;

    // Settings auto-apply: wake when anything in the exe folder is written, then compare the
    // ini's timestamp. A kernel change notification, so it costs nothing while idle.
    let settings_file = config::settings_path();
    let mut settings_stamp = file_stamp(&settings_file);
    let watch_dir: Vec<u16> = settings_file.parent().unwrap_or(Path::new(".")).as_os_str().encode_wide().chain(std::iter::once(0)).collect();
    let watch = unsafe {
        windows::Win32::Storage::FileSystem::FindFirstChangeNotificationW(
            PCWSTR(watch_dir.as_ptr()),
            false,
            windows::Win32::Storage::FileSystem::FILE_NOTIFY_CHANGE_LAST_WRITE,
        )
        .ok()
    };

    let mut state = SceneState::default();
    let mut uniforms = FrameUniforms::default();
    let mut input = FrameInput::default();
    let mut fr = framing();

    let start = qpc();
    let mut last = start;
    let mut scene_time = 0.0f64;
    let mut last_move = -10.0f64;
    let mut last_cursor = POINT { x: i32::MIN, y: i32::MIN };
    let mut target = (0.0f32, 0.0f32);
    let mut interval = 1.0 / settings.idle_fps;
    let mut hidden = false;
    let mut last_check = -1.0f64;
    let mut msg = MSG::default();
    let mut next_due = 0i64;
    let mut fade = 0.0f64;
    let mut sky_minute = sky::minute_stamp();
    let (m0, c0) = settings.spots(settings.scene);
    let mut interact = vista::Interact::new(settings.scene, m0, c0);
    let mut manual_reload = false;
    let mut transition = lock_screen::Transition::default();
    let mut allow_motion = lock_screen::motion_allowed();

    'main: loop {
        // ---- drain the message queue
        unsafe {
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                if msg.message == WM_QUIT {
                    break 'main;
                }
                if settings_ui::translate(&msg) {
                    continue;
                }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        if QUIT.load(Ordering::Relaxed) {
            break;
        }
        let now_s = (qpc() - start) as f64 / freq;

        // ---- explorer restarted (our parent died with it) or window vanished
        if SHELL_RESTARTED.swap(false, Ordering::Relaxed) || !unsafe { IsWindow(surface) }.as_bool() {
            tray::add(control);
            let old_surface = surface;
            match build_surface(&look, settings.msaa, &mesh) {
                Some((s, h, r)) => {
                    renderer = r; // old renderer (dead swap chain) is released here
                    surface = s;
                    host = h;
                    fr = framing();
                    unsafe {
                        let _ = DestroyWindow(old_surface);
                    }
                }
                None => {
                    // Explorer not ready yet: wait for the next broadcast / timer tick.
                    SHELL_RESTARTED.store(true, Ordering::Relaxed);
                    unsafe {
                        let _ = WaitMessage();
                    }
                    continue;
                }
            }
        }

        // ---- display layout changed
        if DISPLAY_CHANGED.swap(false, Ordering::Relaxed) {
            fr = framing();
            renderer.preview = None;
            allow_motion = lock_screen::motion_allowed();
            let _ = desktop::reposition(surface, &host);
            if let Err(e) = renderer.resize(fr) {
                log(&format!("resize failed: {e}"));
            }
        }

        // ---- settings file saved in an editor: apply automatically
        if let Some(h) = watch {
            if unsafe { windows::Win32::System::Threading::WaitForSingleObject(h, 0) } == WAIT_OBJECT_0 {
                unsafe {
                    let _ = windows::Win32::Storage::FileSystem::FindNextChangeNotification(h);
                }
                let stamp = file_stamp(&settings_file);
                if stamp.is_some() && stamp != settings_stamp {
                    settings_stamp = stamp;
                    RELOAD.store(true, Ordering::Relaxed);
                }
            }
        }

        // ---- reload (tray, Settings window, or the ini saved in an editor)
        if MANUAL_RELOAD.swap(false, Ordering::Relaxed) {
            manual_reload = true;
        }
        if RELOAD.swap(false, Ordering::Relaxed) {
            let old = settings.clone();
            settings = effective_settings(&args);
            settings_stamp = file_stamp(&settings_file);
            settings_ui::refresh();
            mirror_menu_state(&settings);
            AUTOSTART_ON.store(autostart::is_enabled(), Ordering::Relaxed);
            if settings.material != old.material {
                tray::set_icon_material(settings.material);
                tray::refresh(control);
            }
            // Geometry only when it actually changed (toggles and colours apply instantly).
            let new_geometry = settings.scene != old.scene
                || settings.model != old.model
                || (settings.scene == Mode::Space && settings.body != old.body)
                || manual_reload;
            manual_reload = false;
            if new_geometry {
                let built = build_mesh(&settings);
                model_path = built.0.or(model_path);
                mesh = built.1;
                model_tex = built.2;
            }
            look = make_look(&settings, &model_tex);
            if settings.scene != old.scene {
                state = SceneState::default();
                fade = 0.0;
            } else if settings.material != old.material || settings.matcap != old.matcap {
                fade = fade.min(0.35);
            }
            if !interact.is_dragging() {
                let (m, c) = settings.spots(settings.scene);
                interact.place(settings.scene, m, c);
            }
            if settings.msaa != old.msaa {
                // Sample count lives in the render targets: rebuild the renderer.
                drop(renderer);
                renderer = Renderer::new(surface, fr, &look, settings.msaa, &mesh)?;
            } else {
                if new_geometry {
                    if let Err(e) = renderer.upload_mesh(&mesh) {
                        log(&format!("mesh upload failed: {e}"));
                    }
                }
                if let Err(e) = renderer.set_look(&look) {
                    log(&format!("look update failed: {e}"));
                }
            }
            interval = interval.max(1.0 / settings.active_fps);
            if new_geometry {
                trim_memory();
            }
        }

        // ---- tray: material picker (saved to the settings file)
        let req = MATERIAL_REQUEST.swap(0, Ordering::Relaxed);
        if req != 0 {
            settings.material = Material::ALL[(req as usize - 1) % Material::ALL.len()];
            settings.matcap = None; // choosing a built-in material replaces a custom MatCap
            let mut saved = Settings::load_or_create();
            saved.material = settings.material;
            saved.matcap = None;
            saved.save();
            settings_stamp = file_stamp(&settings_file);
            settings_ui::refresh();
            mirror_menu_state(&settings);
            tray::set_icon_material(settings.material);
            tray::refresh(control);
            fade = fade.min(0.35);
            look = make_look(&settings, &model_tex);
            if let Err(e) = renderer.set_look(&look) {
                log(&format!("material change failed: {e}"));
            }
            trim_memory();
        }

        // ---- tray: scene picker (saved to the settings file)
        let sreq = SCENE_REQUEST.swap(0, Ordering::Relaxed);
        if sreq != 0 {
            let want = Mode::ALL[(sreq as usize - 1) % Mode::ALL.len()];
            if want != settings.scene {
                settings.scene = want;
                let mut saved = Settings::load_or_create();
                saved.scene = want;
                saved.save();
                settings_stamp = file_stamp(&settings_file);
                settings_ui::refresh();
                mirror_menu_state(&settings);
                let built = build_mesh(&settings);
                model_path = built.0.or(model_path);
                mesh = built.1;
                model_tex = built.2;
                look = make_look(&settings, &model_tex);
                if let Err(e) = renderer.upload_mesh(&mesh) {
                    log(&format!("mesh upload failed: {e}"));
                }
                if let Err(e) = renderer.set_look(&look) {
                    log(&format!("scene change failed: {e}"));
                }
                state = SceneState::default();
                fade = 0.0;
                let (m, c) = settings.spots(settings.scene);
                interact.place(settings.scene, m, c);
                trim_memory();
            }
        }

        // ---- time-of-day sky: at most one constant-buffer write a minute
        if SKY_TICK.swap(false, Ordering::Relaxed) && settings.scene.is_vista() && settings.sky == sky::SkyMode::Auto {
            let m = sky::minute_stamp();
            if m != sky_minute {
                sky_minute = m;
                let s = sky::state(settings.sky);
                look.sky = s;
                if let Err(e) = renderer.set_sky(s) {
                    log(&format!("sky update failed: {e}"));
                }
            }
        }

        // ---- tray: start with Windows / open settings
        if TOGGLE_AUTOSTART.swap(false, Ordering::Relaxed) {
            let want = !AUTOSTART_ON.load(Ordering::Relaxed);
            if autostart::set(want) {
                AUTOSTART_ON.store(want, Ordering::Relaxed);
            }
        }
        if OPEN_SETTINGS.swap(false, Ordering::Relaxed) {
            settings_ui::open();
        }

        // ---- occlusion (event-driven, debounced)
        if OCCLUSION_DIRTY.load(Ordering::Relaxed) {
            if now_s - last_check >= OCCLUSION_DEBOUNCE_S {
                OCCLUSION_DIRTY.store(false, Ordering::Relaxed);
                last_check = now_s;
                let ignore = [surface, control, host.parent, host.progman];
                hidden = USER_PAUSED.load(Ordering::Relaxed)
                    || SESSION_LOCKED.load(Ordering::Relaxed)
                    || DISPLAY_OFF.load(Ordering::Relaxed)
                    || occlusion::desktop_hidden(ignore);
            } else {
                unsafe {
                    SetTimer(control, TIMER_DEBOUNCE, (OCCLUSION_DEBOUNCE_S * 1000.0) as u32 + 5, None);
                }
            }
        }

        // Bypass desktop occlusion for a requested preview or one readback, never
        // for a locked session or sleeping display. A preview is not a security boundary.
        let unavailable = SESSION_LOCKED.load(Ordering::Relaxed) || DISPLAY_OFF.load(Ordering::Relaxed);
        let motion = transition.update(now_s, &mut renderer, settings.unlock_animation && allow_motion, unavailable);
        let capture = lock_screen::CAPTURE.load(Ordering::Relaxed) && renderer.preview.is_none();
        if unavailable || (hidden && renderer.preview.is_none() && !capture && !settings_ui::pending()) {
            // 0% CPU / GPU: block until any message (WinEvent, timer, tray, broadcast) or a
            // settings-file write.
            unsafe {
                match watch {
                    Some(h) => {
                        let _ = MsgWaitForMultipleObjectsEx(Some(&[h]), INFINITE, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
                    }
                    None => {
                        let _ = WaitMessage();
                    }
                }
            }
            last = qpc(); // no time jump when we resume
            continue;
        }

        // ---- frame pacing: a message may wake us early; sleep the rest, still waking for messages
        let now_ticks = qpc();
        if now_ticks < next_due {
            let wait = (next_due - now_ticks) as f64 / freq;
            if wait > 0.0005 {
                let due = -((wait * 10_000_000.0) as i64); // relative, 100 ns units
                unsafe {
                    if SetWaitableTimer(timer, &due, 0, None, None, false).is_ok() {
                        match watch {
                            Some(h) => {
                                let _ = MsgWaitForMultipleObjectsEx(Some(&[timer, h]), INFINITE, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
                            }
                            None => {
                                let _ = MsgWaitForMultipleObjectsEx(Some(&[timer]), INFINITE, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
                            }
                        }
                    }
                }
                continue;
            }
        }

        // ---- frame
        let frame_start = qpc();
        let dt = ((frame_start - last) as f64 / freq).min(0.1);
        last = frame_start;
        scene_time += dt;

        let mut pt = POINT::default();
        let have_cursor = unsafe { GetCursorPos(&mut pt) }.is_ok();
        let over_desktop = renderer.preview.is_none() && have_cursor && desktop::is_desktop_window(unsafe { WindowFromPoint(pt) }, &host, surface);
        if have_cursor && (pt.x != last_cursor.x || pt.y != last_cursor.y) {
            last_cursor = pt;
            if over_desktop {
                last_move = now_s;
                let p = fr.primary;
                let hw = ((p.right - p.left) as f32 * 0.5).max(1.0);
                let hh = ((p.bottom - p.top) as f32 * 0.5).max(1.0);
                let cx = (p.left + p.right) as f32 * 0.5;
                let cy = (p.top + p.bottom) as f32 * 0.5;
                target = (((pt.x as f32 - cx) / hw).clamp(-1.0, 1.0), (-(pt.y as f32 - cy) / hh).clamp(-1.0, 1.0));
            }
        }

        input.time = scene_time as f32;
        input.dt = dt as f32;
        input.mouse_x = target.0;
        input.mouse_y = target.1;
        scene::step(settings.scene, &input, &mut state, &mut uniforms);
        fade = (fade + dt / FADE_IN_S).min(1.0);
        let f = fade as f32;
        uniforms._pad[0] = f * f * (3.0 - 2.0 * f); // smoothstep fade-in
        uniforms._pad[1] = (scene_time % 3600.0) as f32; // wall time for sky FX

        if capture || renderer.preview.is_some() {
            uniforms._pad[0] = 1.0;
        }
        // ---- click and drag: moon / clock in the vistas, spin for the object
        let lbutton = {
            use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON, VK_RBUTTON};
            // Respect swapped buttons (left-handed mouse settings).
            let vk = if unsafe { GetSystemMetrics(SM_SWAPBUTTON) } != 0 { VK_RBUTTON } else { VK_LBUTTON };
            (unsafe { GetAsyncKeyState(vk.0 as i32) } as u16 & 0x8000) != 0
        };
        let cells = if settings.clock_seconds { 8.0 } else { 5.0 };
        let step = interact.step(
            settings.scene,
            lbutton,
            (pt.x as f32, pt.y as f32),
            over_desktop,
            &renderer.projection(),
            cells,
            settings.clock_size,
            settings.clock && settings.clock_style == clock::Style::Digital,
            dt as f32,
        );
        if step.busy {
            last_move = now_s; // full frame rate while dragging / settling
        }
        if step.released {
            save_spots(&mut settings, &interact);
            settings_stamp = file_stamp(&settings_file);
        }
        match settings.scene {
            Mode::Object | Mode::Sculpture(_) | Mode::Still | Mode::Moonveil | Mode::Opal => vista::apply_spin(&mut uniforms.model_matrix, interact.yaw + motion.accents[3], interact.pitch - motion.accents[3]*0.34),
            Mode::Space => {
                space_model(&mut uniforms.model_matrix, settings.body, scene_time as f32, interact.yaw, interact.pitch);
                let mut v = renderer::Vista::default();
                v.fx[0] = if settings.shooting_stars { 1.0 } else { 0.0 };
                if let Err(e) = renderer.set_vista(&v) {
                    log(&format!("space update failed: {e}"));
                }
            }
            _ => {
                let mut v = vista_state(&settings, &interact);
                if capture || renderer.preview.is_some() {
                    v.fx[3] = 0.;
                }
                if v.fx[3] == 0. { v.clock_time = [0.; 4]; }
                if let Err(e) = renderer.set_vista(&v) {
                    log(&format!("vista update failed: {e}"));
                }
            }
        }

        if capture { lock_screen::CAPTURE.store(false, Ordering::Relaxed); }
        let motion = if capture { lock_screen::Motion::default() } else { motion };
        if let Err(e) = renderer.display(&settings, motion, capture)
            .and_then(|_| renderer.render(&uniforms, motion, capture)) {
            log(&format!("device lost ({e}); rebuilding"));
            drop(renderer);
            match Renderer::new(surface, fr, &look, settings.msaa, &mesh) {
                Ok(r) => renderer = r,
                Err(e) => {
                    log(&format!("rebuild failed: {e}"));
                    return Err(e);
                }
            }
        }

        // ---- adaptive FPS: 60 while the cursor moves over the desktop, ease to 30 when idle
        let active = transition.animating(now_s) || now_s - last_move < ACTIVE_HOLD_S;
        let (mut fps_active, mut fps_idle) = (settings.active_fps, settings.idle_fps);
        if ON_BATTERY.load(Ordering::Relaxed) {
            fps_active = fps_active.min(BATTERY_ACTIVE_FPS);
            fps_idle = fps_idle.min(BATTERY_IDLE_FPS);
        }
        let goal = if active { 1.0 / fps_active } else { 1.0 / fps_idle };
        let ease = if goal < interval { 1.0 } else { (dt * 1.5).min(1.0) }; // snap up, glide down
        interval += (goal - interval) * ease;

        next_due = frame_start + (interval * freq) as i64;
    }

    // ---- shutdown
    unsafe {
        for h in hooks {
            if !h.is_invalid() {
                let _ = UnhookWinEvent(h);
            }
        }
        for id in 21..=23 {
            let _=windows::Win32::UI::Input::KeyboardAndMouse::UnregisterHotKey(control,id);
        }
        let _ = KillTimer(control, TIMER_OCCLUSION);
        let _ = CloseHandle(timer);
        if let Some(h) = watch {
            let _ = windows::Win32::Storage::FileSystem::FindCloseChangeNotification(h);
        }
    }
    tray::remove(control);
    drop(renderer);
    unsafe {
        let _ = DestroyWindow(surface);
        let _ = DestroyWindow(control);
    }
    Ok(())
}
