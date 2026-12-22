use crate::platform::wide;
use crate::providers::system;
use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::PCWSTR;

pub const WM_TRAY: u32 = WM_APP + 4;

#[derive(Clone, Copy)]
pub enum Choice {
    Open,
    Settings,
    Autostart,
    Quit,
}

pub fn app_icon(size: i32) -> HICON {
    unsafe {
        let module = GetModuleHandleW(None).unwrap_or_default();
        LoadImageW(Some(module.into()), PCWSTR(1 as _), IMAGE_ICON, size, size, LR_DEFAULTCOLOR)
            .map(|h| HICON(h.0))
            .unwrap_or_default()
    }
}

fn data(hwnd: HWND) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW { cbSize: size_of::<NOTIFYICONDATAW>() as u32, hWnd: hwnd, uID: 1, ..Default::default() }
}

pub fn add(hwnd: HWND, hotkey: &str) {
    let mut d = data(hwnd);
    d.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
    d.uCallbackMessage = WM_TRAY;
    d.hIcon = app_icon(unsafe { GetSystemMetrics(SM_CXSMICON) });
    let tip = wide(&format!("CommandEasel ({hotkey})"));
    let n = tip.len().min(d.szTip.len());
    d.szTip[..n].copy_from_slice(&tip[..n]);
    unsafe {
        if !Shell_NotifyIconW(NIM_ADD, &d).as_bool() {
            let _ = Shell_NotifyIconW(NIM_MODIFY, &d);
        }
    }
}

pub fn remove(hwnd: HWND) {
    unsafe {
        let _ = Shell_NotifyIconW(NIM_DELETE, &data(hwnd));
    }
}

pub fn menu(hwnd: HWND) -> Option<Choice> {
    unsafe {
        let menu = CreatePopupMenu().ok()?;
        let add = |id: usize, text: &str, flags: MENU_ITEM_FLAGS| {
            let t = wide(text);
            let _ = AppendMenuW(menu, flags, id, PCWSTR(t.as_ptr()));
        };
        add(1, "Open", MF_STRING);
        add(2, "Settings", MF_STRING);
        let on = system::starts_with_windows();
        add(3, "Start with Windows", if on { MF_CHECKED } else { MF_STRING });
        add(0, "", MF_SEPARATOR);
        add(4, "Quit", MF_STRING);
        let _ = SetMenuDefaultItem(menu, 1, 0);
        let mut p = POINT::default();
        let _ = GetCursorPos(&mut p);
        // Without this the menu does not close when clicking elsewhere.
        let _ = SetForegroundWindow(hwnd);
        let id = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_NONOTIFY, p.x, p.y, None, hwnd, None);
        let _ = DestroyMenu(menu);
        match id.0 {
            1 => Some(Choice::Open),
            2 => Some(Choice::Settings),
            3 => Some(Choice::Autostart),
            4 => Some(Choice::Quit),
            _ => None,
        }
    }
}
