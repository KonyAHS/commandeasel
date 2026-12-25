//! Thin, safe wrappers around the Windows APIs the rest of the code needs.

pub mod clipboard;
pub mod everything;
pub mod float;
pub mod http;
pub mod layout;
pub mod picture;
pub mod process;
pub mod registry;
pub mod shell;
pub mod time;
pub mod toast;
pub mod update;

use std::ffi::c_void;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, WPARAM};
use windows::Win32::Globalization::{GetLocaleInfoEx, GetUserDefaultGeoName, LOCALE_SINTLSYMBOL};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, CoUninitialize};
use windows::Win32::System::Diagnostics::Debug::{EXCEPTION_POINTERS, SetUnhandledExceptionFilter};
use windows::Win32::System::Memory::{GetProcessHeap, HEAP_FLAGS, HeapCompact};
use windows::Win32::System::Threading::{
    CreateThread, ExitProcess, GetCurrentProcess, OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
    QueryFullProcessImageNameW, SetProcessWorkingSetSize, SetThreadDescription, THREAD_CREATION_FLAGS,
};
use windows::Win32::UI::WindowsAndMessaging::{GetWindowThreadProcessId, PostMessageW, WM_APP};
use windows::core::{PCWSTR, PWSTR};

/// Posted when a provider has something new for the current query.
pub const WM_INVALIDATED: u32 = WM_APP + 1;

/// Posted when a background provider would answer the current query better now.
pub const WM_STALE: u32 = WM_APP + 8;

/// Threads that ran out of work end after this long.
pub const IDLE: Duration = Duration::from_secs(10);

const EXCEPTION_EXECUTE_HANDLER: i32 = 1;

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

/// Returns unused memory to Windows. What is needed again comes back from the standby
/// list by itself, in a few milliseconds.
pub fn rest() {
    unsafe {
        if let Ok(heap) = GetProcessHeap() {
            HeapCompact(heap, HEAP_FLAGS(0));
        }
        let _ = SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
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
    type Job = Box<dyn FnOnce() + Send>;
    unsafe extern "system" fn run(job: *mut c_void) -> u32 {
        init_thread();
        let job = unsafe { Box::from_raw(job as *mut Job) };
        job();
        unsafe { CoUninitialize() };
        0
    }
    let job: Box<Job> = Box::new(Box::new(f));
    let job = Box::into_raw(job) as *mut c_void;
    unsafe {
        match CreateThread(None, 0, Some(run), Some(job), THREAD_CREATION_FLAGS(0), None) {
            Ok(h) => {
                let _ = SetThreadDescription(h, PCWSTR(wide(name).as_ptr()));
                let _ = CloseHandle(h);
            }
            Err(_) => drop(Box::from_raw(job as *mut Job)),
        }
    }
}

/// Ends the process now. The one in the standard library also brings the console along.
pub fn exit(code: u32) -> ! {
    unsafe { ExitProcess(code) }
}

/// A crash must not leave the user without the palette: it starts again by itself.
pub fn survive_crashes() {
    unsafe extern "system" fn again(_: *const EXCEPTION_POINTERS) -> i32 {
        // Not when it crashes right away, or this would never end.
        if STARTED.get().is_some_and(|t| t.elapsed() > Duration::from_secs(3)) {
            update::hand_over();
        }
        EXCEPTION_EXECUTE_HANDLER
    }
    static STARTED: OnceLock<Instant> = OnceLock::new();
    STARTED.get_or_init(Instant::now);
    unsafe { SetUnhandledExceptionFilter(Some(again)) };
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
