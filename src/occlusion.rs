//! Occlusion: is any part of the desktop visible?
//!
//! Called only when a WinEvent says something changed (foreground, minimize, move/resize) or
//! on a slow fallback timer, never per frame. No allocation: fixed-size monitor table.

use windows::Win32::Foundation::{BOOL, HWND, LPARAM, RECT};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows::Win32::Graphics::Gdi::{EnumDisplayMonitors, HDC, HMONITOR};
use windows::Win32::UI::Shell::{
    SHQueryUserNotificationState, QUNS_BUSY, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN,
};
use windows::Win32::UI::WindowsAndMessaging::*;

const MAX_MONITORS: usize = 16;

struct Scan {
    monitors: [RECT; MAX_MONITORS],
    covered: [bool; MAX_MONITORS],
    count: usize,
    ignore: [HWND; 4],
}

unsafe extern "system" fn enum_monitor(_m: HMONITOR, _dc: HDC, rc: *mut RECT, lp: LPARAM) -> BOOL {
    let scan = &mut *(lp.0 as *mut Scan);
    if scan.count < MAX_MONITORS && !rc.is_null() {
        scan.monitors[scan.count] = *rc;
        scan.count += 1;
    }
    BOOL(1)
}

fn is_cloaked(hwnd: HWND) -> bool {
    let mut cloaked: u32 = 0;
    unsafe {
        DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, &mut cloaked as *mut u32 as *mut _, 4).is_ok() && cloaked != 0
    }
}

/// Desktop / taskbar windows are full-screen-sized but are never "covering" the wallpaper.
fn is_shell_window(hwnd: HWND) -> bool {
    const SHELL: [&[u16]; 4] = [
        &[80, 114, 111, 103, 109, 97, 110],                                    // Progman
        &[87, 111, 114, 107, 101, 114, 87],                                    // WorkerW
        &[83, 104, 101, 108, 108, 95, 84, 114, 97, 121, 87, 110, 100],         // Shell_TrayWnd
        &[83, 104, 101, 108, 108, 95, 83, 101, 99, 111, 110, 100, 97, 114, 121], // Shell_Secondary...
    ];
    let mut class = [0u16; 64];
    let n = unsafe { GetClassNameW(hwnd, &mut class) } as usize;
    let name = &class[..n.min(class.len())];
    SHELL.iter().any(|s| name.starts_with(s) && (name.len() == s.len() || s.len() == 15))
}

fn covers(win: &RECT, mon: &RECT) -> bool {
    win.left <= mon.left && win.top <= mon.top && win.right >= mon.right && win.bottom >= mon.bottom
}

unsafe extern "system" fn enum_window(hwnd: HWND, lp: LPARAM) -> BOOL {
    let scan = &mut *(lp.0 as *mut Scan);
    if scan.ignore.contains(&hwnd) || !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() {
        return BOOL(1);
    }
    let ex = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
    if ex & WS_EX_TOOLWINDOW.0 != 0 || ex & WS_EX_TRANSPARENT.0 != 0 {
        return BOOL(1);
    }
    // Click-through overlays (game/GPU overlays, screen dimmers) are not real coverage.
    if ex & WS_EX_LAYERED.0 != 0 && ex & WS_EX_NOACTIVATE.0 != 0 {
        return BOOL(1);
    }
    if is_shell_window(hwnd) || is_cloaked(hwnd) {
        return BOOL(1);
    }
    let mut rc = RECT::default();
    if GetWindowRect(hwnd, &mut rc).is_err() {
        return BOOL(1);
    }
    let zoomed = IsZoomed(hwnd).as_bool();
    for i in 0..scan.count {
        if scan.covered[i] {
            continue;
        }
        let mon = scan.monitors[i];
        // A maximized window covers its monitor's work area; treat that as covering the desktop.
        let on_monitor = rc.left < mon.right && rc.right > mon.left && rc.top < mon.bottom && rc.bottom > mon.top;
        if on_monitor && (zoomed || covers(&rc, &mon)) {
            if zoomed {
                // Only count the monitor that holds the window's centre.
                let cx = (rc.left + rc.right) / 2;
                let cy = (rc.top + rc.bottom) / 2;
                if cx < mon.left || cx >= mon.right || cy < mon.top || cy >= mon.bottom {
                    continue;
                }
            }
            scan.covered[i] = true;
        }
    }
    if scan.covered[..scan.count].iter().all(|c| *c) {
        return BOOL(0); // everything covered; stop early
    }
    BOOL(1)
}

/// Returns true when no part of the desktop can be seen (pause rendering).
pub fn desktop_hidden(ignore: [HWND; 4]) -> bool {
    unsafe {
        // Exclusive / borderless fullscreen games and presentations.
        if let Ok(state) = SHQueryUserNotificationState() {
            if state == QUNS_RUNNING_D3D_FULL_SCREEN || state == QUNS_PRESENTATION_MODE || state == QUNS_BUSY {
                return true;
            }
        }

        let mut scan = Scan {
            monitors: [RECT::default(); MAX_MONITORS],
            covered: [false; MAX_MONITORS],
            count: 0,
            ignore,
        };
        let lp = LPARAM(&mut scan as *mut Scan as isize);
        let _ = EnumDisplayMonitors(HDC::default(), None, Some(enum_monitor), lp);
        if scan.count == 0 {
            return false;
        }
        let _ = EnumWindows(Some(enum_window), lp);
        scan.covered[..scan.count].iter().all(|c| *c)
    }
}
