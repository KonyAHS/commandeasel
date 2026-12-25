//! Direct client for Everything's WM_COPYDATA interface (query version 2),
//! so no SDK DLL has to be shipped.

use super::wide;
use std::cell::RefCell;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, w};

const COPYDATA_QUERY2W: usize = 18;
const REPLY_ID: usize = 0xEA5E;
const REQUEST_FULL_PATH: u32 = 0x04;
const REQUEST_SIZE: u32 = 0x10;
const REQUEST_MODIFIED: u32 = 0x40;
const SORT_MODIFIED_DESCENDING: u32 = 14;
const ITEM_FOLDER: u32 = 1;

pub struct Hit {
    pub path: String,
    pub folder: bool,
    pub size: i64,
    /// Seconds since 1970.
    pub modified: i64,
}

thread_local! {
    static REPLY: RefCell<Option<Vec<Hit>>> = const { RefCell::new(None) };
    static WINDOW: RefCell<Option<HWND>> = const { RefCell::new(None) };
}

pub fn running() -> bool {
    server().is_some()
}

fn server() -> Option<HWND> {
    unsafe { FindWindowW(w!("EVERYTHING_TASKBAR_NOTIFICATION"), PCWSTR::null()) }.ok()
}

/// Everything's own executable, while it runs.
pub fn program() -> Option<String> {
    super::program(server()?).map(|(_, exe)| exe)
}

/// Command line that opens Everything's window with this search in it.
pub fn arguments(query: &str) -> String {
    // Its parser wants literal quotes tripled.
    format!("-s \"{}\"", query.replace('"', "\"\"\""))
}

/// Blocks until Everything answered (at most a second).
pub fn search(query: &str, max: u32) -> Vec<Hit> {
    let (Some(server), Some(window)) = (server(), reply_window()) else { return Vec::new() };
    let mut msg: Vec<u8> = Vec::with_capacity(64 + query.len() * 2);
    for v in [
        window.0 as usize as u32,
        REPLY_ID as u32,
        0,
        0,
        max,
        REQUEST_FULL_PATH | REQUEST_SIZE | REQUEST_MODIFIED,
        SORT_MODIFIED_DESCENDING,
    ] {
        msg.extend_from_slice(&v.to_le_bytes());
    }
    for c in wide(query) {
        msg.extend_from_slice(&c.to_le_bytes());
    }
    REPLY.set(None);
    let data = COPYDATASTRUCT { dwData: COPYDATA_QUERY2W, cbData: msg.len() as u32, lpData: msg.as_mut_ptr() as _ };
    unsafe {
        // The reply may arrive while SendMessage is still in progress.
        let mut ok = 0usize;
        SendMessageTimeoutW(
            server,
            WM_COPYDATA,
            WPARAM(window.0 as usize),
            LPARAM(&data as *const _ as isize),
            SMTO_ABORTIFHUNG,
            1000,
            Some(&mut ok),
        );
        if ok == 0 {
            return Vec::new();
        }
        let timer = SetTimer(Some(window), 1, 1000, None);
        let mut m = MSG::default();
        while REPLY.with_borrow(|r| r.is_none()) && GetMessageW(&mut m, None, 0, 0).as_bool() {
            if m.message == WM_TIMER {
                break;
            }
            DispatchMessageW(&m);
        }
        if timer != 0 {
            let _ = KillTimer(Some(window), 1);
        }
    }
    REPLY.take().unwrap_or_default()
}

fn reply_window() -> Option<HWND> {
    if let Some(h) = WINDOW.with_borrow(|w| *w) {
        return Some(h);
    }
    unsafe {
        let instance = GetModuleHandleW(None).ok()?;
        let name = wide(&format!("CommandEaselReply{}", GetCurrentThreadId()));
        let class = WNDCLASSW {
            lpfnWndProc: Some(proc),
            hInstance: instance.into(),
            lpszClassName: PCWSTR(name.as_ptr()),
            ..Default::default()
        };
        RegisterClassW(&class);
        let h = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            PCWSTR(name.as_ptr()),
            PCWSTR::null(),
            WINDOW_STYLE(0),
            0,
            0,
            0,
            0,
            Some(HWND_MESSAGE),
            None,
            Some(instance.into()),
            None,
        )
        .ok()?;
        let _ = ChangeWindowMessageFilterEx(h, WM_COPYDATA, MSGFLT_ALLOW, None);
        WINDOW.set(Some(h));
        Some(h)
    }
}

unsafe extern "system" fn proc(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if msg == WM_COPYDATA {
        let data = unsafe { &*(l.0 as *const COPYDATASTRUCT) };
        if data.dwData == REPLY_ID && !data.lpData.is_null() {
            let bytes = unsafe { std::slice::from_raw_parts(data.lpData as *const u8, data.cbData as usize) };
            REPLY.set(Some(parse(bytes)));
            // GetMessage delivers sent messages without returning; this wakes the loop.
            unsafe {
                let _ = PostMessageW(Some(h), WM_NULL, WPARAM(0), LPARAM(0));
            }
        }
        return LRESULT(1);
    }
    unsafe { DefWindowProcW(h, msg, w, l) }
}

fn parse(b: &[u8]) -> Vec<Hit> {
    let u32_at = |o: usize| b.get(o..o + 4).map(|s| u32::from_le_bytes(s.try_into().unwrap()));
    let i64_at = |o: usize| b.get(o..o + 8).map(|s| i64::from_le_bytes(s.try_into().unwrap()));
    let count = u32_at(4).unwrap_or(0) as usize;
    let one = |i: usize| {
        let flags = u32_at(20 + i * 8)?;
        let at = u32_at(24 + i * 8)? as usize;
        let len = u32_at(at)? as usize * 2;
        let name: Vec<u16> =
            b.get(at + 4..at + 4 + len)?.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        let after = at + 4 + len + 2;
        Some(Hit {
            path: String::from_utf16_lossy(&name),
            folder: flags & ITEM_FOLDER != 0,
            size: i64_at(after)?,
            modified: i64_at(after + 8)? / 10_000_000 - 11_644_473_600,
        })
    };
    (0..count).map_while(one).collect()
}
