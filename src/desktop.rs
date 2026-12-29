//! Desktop hook: put our window behind the desktop icons.
//!
//! Sending 0x052C to `Progman` asks Explorer to split the desktop into an icon layer
//! (`SHELLDLL_DefView`) and a wallpaper layer (`WorkerW`).
//!
//! * Windows 10 / 11 before 24H2: the wallpaper `WorkerW` is a *top-level* sibling that follows
//!   the `WorkerW` hosting `SHELLDLL_DefView`. We become its child.
//! * Windows 11 24H2+: `SHELLDLL_DefView` and the wallpaper `WorkerW` are both *children of
//!   Progman*. We become a child of Progman, z-ordered between DefView (above us) and WorkerW
//!   (below us). Progman is a no-redirection-bitmap window there, so our child is layered (alpha 255).

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{BOOL, HWND, LPARAM, RECT, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layout {
    /// Child of the top-level wallpaper WorkerW (Win10 / Win11 < 24H2).
    Legacy,
    /// Child of Progman between SHELLDLL_DefView and WorkerW (Win11 24H2+).
    Raised,
}

#[derive(Clone, Copy, Debug)]
pub struct DesktopHost {
    pub parent: HWND,
    pub progman: HWND,
    pub layout: Layout,
    /// Window our surface must stay *below* in the Raised layout.
    pub defview: HWND,
    /// Window our surface must stay *above* in the Raised layout.
    pub workerw: HWND,
}

fn find_child(parent: HWND, after: HWND, class: PCWSTR) -> HWND {
    unsafe { FindWindowExW(parent, after, class, PCWSTR::null()).unwrap_or_default() }
}

unsafe extern "system" fn enum_find_defview_host(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let out = &mut *(lparam.0 as *mut (HWND, HWND));
    let defview = find_child(hwnd, HWND::default(), w!("SHELLDLL_DefView"));
    if !defview.0.is_null() {
        // The wallpaper WorkerW is the next top-level WorkerW after the DefView host.
        out.0 = find_child(HWND::default(), hwnd, w!("WorkerW"));
        out.1 = defview;
        return BOOL(0);
    }
    BOOL(1)
}

/// Spawn (or reuse) the wallpaper layer and report where our window belongs.
pub fn locate() -> Option<DesktopHost> {
    unsafe {
        let progman = FindWindowW(w!("Progman"), PCWSTR::null()).ok()?;
        if progman.0.is_null() {
            return None;
        }
        // Ask Explorer to create the wallpaper WorkerW. Both parameter variants are sent:
        // older builds respond to (0, 0), newer ones to (0xD, 0x1).
        let mut result = 0usize;
        let _ = SendMessageTimeoutW(progman, 0x052C, WPARAM(0xD), LPARAM(0x1), SMTO_NORMAL, 1000, Some(&mut result));
        let _ = SendMessageTimeoutW(progman, 0x052C, WPARAM(0), LPARAM(0), SMTO_NORMAL, 1000, Some(&mut result));

        // 24H2+: DefView and WorkerW live inside Progman.
        let defview_in_progman = find_child(progman, HWND::default(), w!("SHELLDLL_DefView"));
        let workerw_in_progman = find_child(progman, HWND::default(), w!("WorkerW"));
        if !defview_in_progman.0.is_null() && !workerw_in_progman.0.is_null() {
            return Some(DesktopHost {
                parent: progman,
                progman,
                layout: Layout::Raised,
                defview: defview_in_progman,
                workerw: workerw_in_progman,
            });
        }

        // Legacy: find the top-level WorkerW that follows the DefView host.
        let mut found: (HWND, HWND) = (HWND::default(), HWND::default());
        let _ = EnumWindows(Some(enum_find_defview_host), LPARAM(&mut found as *mut _ as isize));
        if !found.0 .0.is_null() {
            return Some(DesktopHost {
                parent: found.0,
                progman,
                layout: Layout::Legacy,
                defview: found.1,
                workerw: found.0,
            });
        }

        // Last resort (icons hidden / unusual shells): draw inside Progman, under its children.
        Some(DesktopHost {
            parent: progman,
            progman,
            layout: Layout::Raised,
            defview: defview_in_progman,
            workerw: HWND::default(),
        })
    }
}

/// Virtual-screen rectangle in screen coordinates (all monitors).
pub fn virtual_screen() -> RECT {
    unsafe {
        let x = GetSystemMetrics(SM_XVIRTUALSCREEN);
        let y = GetSystemMetrics(SM_YVIRTUALSCREEN);
        let w = GetSystemMetrics(SM_CXVIRTUALSCREEN).max(1);
        let h = GetSystemMetrics(SM_CYVIRTUALSCREEN).max(1);
        RECT { left: x, top: y, right: x + w, bottom: y + h }
    }
}

/// Re-parent `hwnd` into the desktop host and size it over the whole virtual screen.
pub fn attach(hwnd: HWND, host: &DesktopHost) -> windows::core::Result<()> {
    unsafe {
        // Become a child window (no caption, no activation, no taskbar button).
        let style = WS_CHILD.0 | WS_VISIBLE.0 | WS_CLIPSIBLINGS.0 | WS_CLIPCHILDREN.0;
        SetWindowLongPtrW(hwnd, GWL_STYLE, style as isize);
        let mut ex = (WS_EX_NOACTIVATE.0 | WS_EX_TOOLWINDOW.0) as isize;
        if host.layout == Layout::Raised {
            ex |= WS_EX_LAYERED.0 as isize;
        }
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex);
        if host.layout == Layout::Raised {
            use windows::Win32::UI::WindowsAndMessaging::{SetLayeredWindowAttributes, LWA_ALPHA};
            SetLayeredWindowAttributes(hwnd, windows::Win32::Foundation::COLORREF(0), 255, LWA_ALPHA)?;
        }

        if GetAncestor(hwnd, GA_PARENT) != host.parent {
            // SetParent returns the *previous* parent, which may be null.
            if let Err(error) = SetParent(hwnd, host.parent) {
                if GetAncestor(hwnd, GA_PARENT) != host.parent {
                    return Err(error);
                }
            }
        }
        reposition(hwnd, host)
    }
}

/// Fit the window to the virtual screen in parent coordinates and restore the z-order sandwich.
pub fn reposition(hwnd: HWND, host: &DesktopHost) -> windows::core::Result<()> {
    unsafe {
        let vs = virtual_screen();
        // Parent client origin in screen space.
        let mut origin = [windows::Win32::Foundation::POINT { x: 0, y: 0 }];
        windows::Win32::Graphics::Gdi::MapWindowPoints(host.parent, HWND::default(), &mut origin);
        let x = vs.left - origin[0].x;
        let y = vs.top - origin[0].y;
        let w = vs.right - vs.left;
        let h = vs.bottom - vs.top;

        let insert_after = match host.layout {
            // Directly below DefView (icons stay on top of us).
            Layout::Raised if !host.defview.0.is_null() => host.defview,
            Layout::Raised => HWND_BOTTOM,
            Layout::Legacy => HWND_TOP,
        };
        SetWindowPos(hwnd, insert_after, x, y, w, h, SWP_NOACTIVATE | SWP_SHOWWINDOW)?;

        if host.layout == Layout::Raised && !host.workerw.0.is_null() {
            // Keep Explorer's static wallpaper WorkerW below us.
            SetWindowPos(host.workerw, hwnd, 0, 0, 0, 0, SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE)?;
        }
        Ok(())
    }
}

/// Force Explorer to repaint the static wallpaper (used on exit so no frozen frame stays behind).
pub fn refresh_static_wallpaper() {
    unsafe {
        let mut buf = [0u16; 520];
        let ok = SystemParametersInfoW(
            SPI_GETDESKWALLPAPER,
            buf.len() as u32,
            Some(buf.as_mut_ptr() as *mut _),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        );
        if ok.is_ok() {
            let _ = SystemParametersInfoW(
                SPI_SETDESKWALLPAPER,
                0,
                Some(buf.as_mut_ptr() as *mut _),
                SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
            );
        }
    }
}

/// True if `hwnd`'s root belongs to the desktop (Progman / WorkerW / icons / us).
pub fn is_desktop_window(hwnd: HWND, host: &DesktopHost, ours: HWND) -> bool {
    if hwnd.0.is_null() {
        return true;
    }
    unsafe {
        let root = GetAncestor(hwnd, GA_ROOT);
        if root == host.progman || root == host.parent || root == ours || hwnd == ours {
            return true;
        }
        let mut class = [0u16; 32];
        let n = GetClassNameW(root, &mut class) as usize;
        let name = &class[..n.min(class.len())];
        name == wide_lit("WorkerW") || name == wide_lit("Progman")
    }
}

/// Compile-time-free UTF-16 comparison helper (no allocation: fixed buffers).
fn wide_lit(s: &str) -> &'static [u16] {
    match s {
        "WorkerW" => &[87, 111, 114, 107, 101, 114, 87],
        "Progman" => &[80, 114, 111, 103, 109, 97, 110],
        _ => &[],
    }
}
