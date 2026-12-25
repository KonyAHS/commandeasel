//! HTTPS in a process of its own. The network stack takes over a megabyte and never
//! gives it back, which is a lot to keep for a few requests a day.

use super::{process, wide};
use windows::Win32::Networking::WinHttp::*;
use windows::core::PCWSTR;

struct Handle(*mut core::ffi::c_void);
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            let _ = WinHttpCloseHandle(self.0);
        }
    }
}
fn handle(p: *mut core::ffi::c_void) -> Option<Handle> {
    (!p.is_null()).then_some(Handle(p))
}

/// First argument of the process that makes the request; host and path follow.
pub const GET: &str = "--get";

/// Blocking HTTPS GET. `None` on any failure or non-200 answer.
pub fn get(host: &str, path: &str) -> Option<Vec<u8>> {
    process::output(&[GET, host, path])
}

/// The other side of `get`: writes the answer to the standard output.
pub fn serve(args: &[String]) -> bool {
    let [host, path] = args else { return false };
    fetch(host, path).is_some_and(|body| process::answer(&body))
}

fn fetch(host: &str, path: &str) -> Option<Vec<u8>> {
    let (host, path, agent) = (wide(host), wide(path), wide("CommandEasel"));
    unsafe {
        let session = handle(WinHttpOpen(
            PCWSTR(agent.as_ptr()),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        ))?;
        WinHttpSetTimeouts(session.0, 10_000, 10_000, 10_000, 15_000).ok()?;
        let connection = handle(WinHttpConnect(session.0, PCWSTR(host.as_ptr()), INTERNET_DEFAULT_HTTPS_PORT, 0))?;
        let verb = wide("GET");
        let request = handle(WinHttpOpenRequest(
            connection.0,
            PCWSTR(verb.as_ptr()),
            PCWSTR(path.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            std::ptr::null(),
            WINHTTP_FLAG_SECURE,
        ))?;
        WinHttpSendRequest(request.0, None, None, 0, 0, 0).ok()?;
        WinHttpReceiveResponse(request.0, std::ptr::null_mut()).ok()?;
        let (mut status, mut len) = (0u32, 4u32);
        WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some(&mut status as *mut _ as _),
            &mut len,
            std::ptr::null_mut(),
        )
        .ok()?;
        if status != 200 {
            return None;
        }
        let mut body = Vec::new();
        let mut chunk = [0u8; 8192];
        loop {
            let mut n = 0u32;
            WinHttpReadData(request.0, chunk.as_mut_ptr() as _, chunk.len() as u32, &mut n).ok()?;
            if n == 0 {
                return Some(body);
            }
            body.extend_from_slice(&chunk[..n as usize]);
            if body.len() > 32 << 20 {
                return None;
            }
        }
    }
}
