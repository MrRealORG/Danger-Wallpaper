//! Notification-area icon and its menu:
//! Reload · Scene ▸ · Material ▸ · Pause · Start with Windows · Settings... · Exit
//! Double-click the icon to open Settings.
//! The icon itself is a tiny sphere rendered from the current material's MatCap.

use crate::textures::Material;
use std::sync::atomic::{AtomicIsize, Ordering};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, POINT, WPARAM};
use windows::Win32::UI::Shell::{Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW};
use windows::Win32::UI::WindowsAndMessaging::*;

pub const WM_TRAY: u32 = WM_APP + 1;
pub const CMD_PREVIEW: usize = 1006;
pub const CMD_SMALLER: usize = 1008;
pub const CMD_LARGER: usize = 1009;
pub const CMD_LOCK: usize = 1007;
pub const CMD_RELOAD: usize = 1001;
pub const CMD_EXIT: usize = 1002;
pub const CMD_AUTOSTART: usize = 1003;
pub const CMD_SETTINGS: usize = 1004;
pub const CMD_PAUSE: usize = 1005;
/// CMD_SCENE + scene::Mode::index()
pub const CMD_SCENE: usize = 1200;
/// CMD_MATERIAL + Material::index()
pub const CMD_MATERIAL: usize = 1100;
const TRAY_ID: u32 = 1;

/// What the menu needs to draw its check marks.
pub struct MenuState {
    pub material: Material,
    pub custom_matcap: bool,
    pub autostart: bool,
    pub paused: bool,
    pub scene: crate::scene::Mode,
}

/// Current tray icon (HICON as isize); 0 = stock application icon.
static ICON: AtomicIsize = AtomicIsize::new(0);

/// Render a 32x32 sphere from the material's MatCap and make it the tray icon.
pub fn set_icon_material(material: Material) {
    const N: usize = 32;
    let src = crate::textures::build_matcap(material);
    let sn = crate::textures::MATCAP_SIZE as usize;
    let step = sn / N;
    let mut bgra = vec![0u8; N * N * 4];
    for y in 0..N {
        for x in 0..N {
            // Box-filter the MatCap down, then cut a soft circle with alpha.
            let mut acc = [0u32; 3];
            for oy in 0..step {
                for ox in 0..step {
                    let i = ((y * step + oy) * sn + (x * step + ox)) * 4;
                    acc[0] += src[i] as u32;
                    acc[1] += src[i + 1] as u32;
                    acc[2] += src[i + 2] as u32;
                }
            }
            let n = (step * step) as u32;
            let fx = (x as f32 + 0.5) / N as f32 * 2.0 - 1.0;
            let fy = (y as f32 + 0.5) / N as f32 * 2.0 - 1.0;
            let r = (fx * fx + fy * fy).sqrt();
            let a = ((1.0 - r) * N as f32 * 0.5 + 0.5).clamp(0.0, 1.0);
            let o = (y * N + x) * 4;
            // Premultiplied BGRA for CreateIcon's 32-bpp colour plane.
            bgra[o] = ((acc[2] / n) as f32 * a) as u8;
            bgra[o + 1] = ((acc[1] / n) as f32 * a) as u8;
            bgra[o + 2] = ((acc[0] / n) as f32 * a) as u8;
            bgra[o + 3] = (a * 255.0) as u8;
        }
    }
    let and_mask = [0u8; N * N / 8];
    let icon = unsafe { CreateIcon(None, N as i32, N as i32, 1, 32, and_mask.as_ptr(), bgra.as_ptr()) };
    if let Ok(h) = icon {
        let old = ICON.swap(h.0 as isize, Ordering::Relaxed);
        if old != 0 {
            unsafe {
                let _ = DestroyIcon(HICON(old as *mut core::ffi::c_void));
            }
        }
    }
}

fn current_icon() -> HICON {
    let h = ICON.load(Ordering::Relaxed);
    if h != 0 {
        HICON(h as *mut core::ffi::c_void)
    } else {
        unsafe { LoadIconW(None, IDI_APPLICATION).unwrap_or_default() }
    }
}

/// Push the current icon to the shell.
pub fn refresh(hwnd: HWND) {
    let nid = data(hwnd, false);
    unsafe {
        let _ = Shell_NotifyIconW(NIM_MODIFY, &nid);
    }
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
    nid.hIcon = current_icon();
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

        let Ok(scenes) = CreatePopupMenu() else {
            let _ = DestroyMenu(materials);
            let _ = DestroyMenu(menu);
            return 0;
        };
        let radio = MENU_ITEM_FLAGS(MFT_RADIOCHECK.0);
        let scene_names = [
            w!("Alpenglow"),
            w!("Moonlit Mountains"),
            w!("Moonlit Ocean"),
            w!("Planets && Moon"),
            w!("Floating Object / Model"),
            w!("Orbital rings"),
            w!("Lotus bloom"),
            w!("Triple helix"),
            w!("Pearl constellation"),
            w!("Ripple halo"),
            w!("Twisted ribbon"),
            w!("Crimson"),
            w!("Lagoon"),
            w!("Sora"),
            w!("Ember"),
            w!("Still"),
            w!("Moonveil"),
            w!("Opal"),
        ];
        for (i, m) in crate::scene::Mode::ALL.iter().enumerate() {
            let _ = AppendMenuW(scenes, check(*m == st.scene) | radio, CMD_SCENE + i, scene_names[i]);
        }

        let _ = AppendMenuW(menu, MF_STRING, CMD_PREVIEW, w!("Open live clock (display only)\tCtrl+Alt+L"));
        let _ = AppendMenuW(menu, MF_STRING, CMD_LARGER, w!("Larger clock\tCtrl+Alt++"));
        let _ = AppendMenuW(menu, MF_STRING, CMD_SMALLER, w!("Smaller clock\tCtrl+Alt+-"));
        let _ = AppendMenuW(menu, MF_STRING, CMD_LOCK, w!("Lock Windows now"));
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        let _ = AppendMenuW(menu, MF_STRING, CMD_RELOAD, w!("Reload Model && Settings"));
        let _ = AppendMenuW(menu, MF_POPUP, scenes.0 as usize, w!("Scene"));
        let _ = AppendMenuW(menu, MF_POPUP, materials.0 as usize, w!("Material"));
        let _ = AppendMenuW(menu, check(st.paused), CMD_PAUSE, w!("Pause"));
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        let _ = AppendMenuW(menu, check(st.autostart), CMD_AUTOSTART, w!("Start with Windows"));
        let _ = AppendMenuW(menu, MF_STRING, CMD_SETTINGS, w!("Settings..."));
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        let _ = AppendMenuW(menu, MF_STRING, CMD_EXIT, w!("Exit"));

        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        // Required so the menu closes when the user clicks elsewhere.
        let _ = SetForegroundWindow(hwnd);
        let cmd = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON | TPM_BOTTOMALIGN, pt.x, pt.y, 0, hwnd, None);
        let _ = PostMessageW(hwnd, WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(menu); // also destroys the attached submenu
        cmd.0 as usize
    }
}
