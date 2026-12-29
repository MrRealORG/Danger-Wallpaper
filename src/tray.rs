//! Notification-area icon and its menu:
//! Reload · Material ▸ · Pause · Start with Windows · Open Settings · Exit

use crate::textures::Material;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, POINT, WPARAM};
use windows::Win32::UI::Shell::{Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW};
use windows::Win32::UI::WindowsAndMessaging::*;

pub const WM_TRAY: u32 = WM_APP + 1;
pub const CMD_RELOAD: usize = 1001;
pub const CMD_EXIT: usize = 1002;
pub const CMD_AUTOSTART: usize = 1003;
pub const CMD_SETTINGS: usize = 1004;
pub const CMD_PAUSE: usize = 1005;
/// CMD_MATERIAL + Material::index()
pub const CMD_MATERIAL: usize = 1100;
const TRAY_ID: u32 = 1;

/// What the menu needs to draw its check marks.
pub struct MenuState {
    pub material: Material,
    pub custom_matcap: bool,
    pub autostart: bool,
    pub paused: bool,
}

fn data(hwnd: HWND, paused: bool) -> NOTIFYICONDATAW {
    let mut nid = NOTIFYICONDATAW {
        cbSize: core::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: TRAY_ID,
        uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
        uCallbackMessage: WM_TRAY,
        ..Default::default()
    };
    nid.hIcon = unsafe { LoadIconW(None, IDI_APPLICATION).unwrap_or_default() };
    let label = if paused { "Blood Wallpaper (paused)" } else { "Blood Wallpaper" };
    let tip: Vec<u16> = label.encode_utf16().collect();
    let n = tip.len().min(nid.szTip.len() - 1);
    nid.szTip[..n].copy_from_slice(&tip[..n]);
    nid
}

pub fn add(hwnd: HWND) {
    let nid = data(hwnd, false);
    unsafe {
        let _ = Shell_NotifyIconW(NIM_ADD, &nid);
    }
}

pub fn set_paused(hwnd: HWND, paused: bool) {
    let nid = data(hwnd, paused);
    unsafe {
        let _ = Shell_NotifyIconW(NIM_MODIFY, &nid);
    }
}

pub fn remove(hwnd: HWND) {
    let nid = data(hwnd, false);
    unsafe {
        let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
    }
}

fn check(on: bool) -> MENU_ITEM_FLAGS {
    if on {
        MF_STRING | MF_CHECKED
    } else {
        MF_STRING | MF_UNCHECKED
    }
}

/// Show the context menu at the cursor; returns the chosen command (0 if dismissed).
pub fn show_menu(hwnd: HWND, st: &MenuState) -> usize {
    unsafe {
        let Ok(menu) = CreatePopupMenu() else { return 0 };
        let Ok(materials) = CreatePopupMenu() else {
            let _ = DestroyMenu(menu);
            return 0;
        };
        let names = [w!("Ceramic"), w!("Chrome"), w!("Glass"), w!("Gold")];
        for (i, m) in Material::ALL.iter().enumerate() {
            let flags = check(!st.custom_matcap && *m == st.material) | MENU_ITEM_FLAGS(MFT_RADIOCHECK.0);
            let _ = AppendMenuW(materials, flags, CMD_MATERIAL + i, names[i]);
        }
        if st.custom_matcap {
            let _ = AppendMenuW(materials, MF_SEPARATOR, 0, PCWSTR::null());
            let _ = AppendMenuW(materials, MF_STRING | MF_CHECKED | MF_GRAYED, 0, w!("Custom MatCap (settings)"));
        }

        let _ = AppendMenuW(menu, MF_STRING, CMD_RELOAD, w!("Reload Model && Settings"));
        let _ = AppendMenuW(menu, MF_POPUP, materials.0 as usize, w!("Material"));
        let _ = AppendMenuW(menu, check(st.paused), CMD_PAUSE, w!("Pause"));
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        let _ = AppendMenuW(menu, check(st.autostart), CMD_AUTOSTART, w!("Start with Windows"));
        let _ = AppendMenuW(menu, MF_STRING, CMD_SETTINGS, w!("Open Settings"));
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        let _ = AppendMenuW(menu, MF_STRING, CMD_EXIT, w!("Exit"));

        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        // Required so the menu closes when the user clicks elsewhere.
        let _ = SetForegroundWindow(hwnd);
        let cmd = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON | TPM_BOTTOMALIGN,
            pt.x,
            pt.y,
            0,
            hwnd,
            None,
        );
        let _ = PostMessageW(hwnd, WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(menu); // also destroys the attached submenu
        cmd.0 as usize
    }
}
