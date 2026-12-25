//! Thin, safe wrappers around the Windows APIs the rest of the code needs.

pub mod clipboard;
pub mod everything;
pub mod http;
pub mod layout;
pub mod picture;
pub mod registry;
pub mod shell;
pub mod time;
pub mod toast;
pub mod update;

use std::sync::atomic::{AtomicIsize, Ordering};
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, WPARAM};
use windows::Win32::Globalization::{GetLocaleInfoEx, GetUserDefaultGeoName, LOCALE_SINTLSYMBOL};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx};
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::Win32::UI::WindowsAndMessaging::{GetWindowThreadProcessId, PostMessageW, WM_APP};
use windows::core::{PCWSTR, PWSTR};

/// Posted when a provider has something new for the current query.
pub const WM_INVALIDATED: u32 = WM_APP + 1;

/// Posted when a background provider would answer the current query better now.
pub const WM_STALE: u32 = WM_APP + 8;

static WINDOW: AtomicIsize = AtomicIsize::new(0);

pub fn set_window(hwnd: HWND) {
    WINDOW.store(hwnd.0 as isize, Ordering::Release);
}

/// Posts to the palette window from any thread. False when there is none.
pub fn post(msg: u32, w: usize, l: isize) -> bool {
    let h = WINDOW.load(Ordering::Acquire);
    h != 0 && unsafe { PostMessageW(Some(HWND(h as _)), msg, WPARAM(w), LPARAM(l)) }.is_ok()
}

/// Tells the palette that cached provider data changed. Any thread may call it.
pub fn invalidate() {
    post(WM_INVALIDATED, 0, 0);
}

/// Has the current query put to the background providers again. Any thread may call it.
pub fn ask_again() {
    post(WM_STALE, 0, 0);
}

pub fn init_thread() {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
    }
}

/// Process id and executable behind a window.
pub fn program(hwnd: HWND) -> Option<(u32, String)> {
    unsafe {
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 1024];
        let mut n = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut n);
        let _ = CloseHandle(p);
        ok.ok()?;
        Some((pid, from_wide(&buf)))
    }
}

/// Runs `f` on a new, COM-ready thread.
pub fn spawn(name: &str, f: impl FnOnce() + Send + 'static) {
    let _ = std::thread::Builder::new().name(name.into()).spawn(move || {
        init_thread();
        f();
    });
}

/// Currency of the country chosen in Windows, e.g. "EUR".
pub fn region_currency() -> Option<String> {
    let mut geo = [0u16; 16];
    let mut out = [0u16; 16];
    unsafe {
        GetUserDefaultGeoName(&mut geo);
        // The region counts, not the display language: many use English (US) elsewhere.
        let by_region = wide(&format!("und-{}", from_wide(&geo)));
        for locale in [PCWSTR(by_region.as_ptr()), PCWSTR::null()] {
            if GetLocaleInfoEx(locale, LOCALE_SINTLSYMBOL, Some(&mut out)) >= 4 {
                return Some(from_wide(&out)[..3].to_uppercase());
            }
        }
    }
    None
}

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

pub fn from_wide(b: &[u16]) -> String {
    String::from_utf16_lossy(&b[..b.iter().position(|c| *c == 0).unwrap_or(b.len())])
}
