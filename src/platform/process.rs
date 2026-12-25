//! Starting this program once more, for work that should not stay in its memory.

use super::wide;
use windows::Win32::Foundation::*;
use windows::Win32::Security::SECURITY_ATTRIBUTES;
use windows::Win32::Storage::FileSystem::{ReadFile, WriteFile};
use windows::Win32::System::Console::{GetStdHandle, STD_OUTPUT_HANDLE};
use windows::Win32::System::Pipes::CreatePipe;
use windows::Win32::System::Threading::*;
use windows::core::{PCWSTR, PWSTR};

pub struct Handle(pub HANDLE);

impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

/// Starts this program with arguments that need no quoting.
pub fn start(args: &[&str], output: Option<HANDLE>) -> Option<Handle> {
    if args.iter().any(|a| a.is_empty() || a.contains(['"', '\\', ' ', '\t'])) {
        return None;
    }
    let exe = std::env::current_exe().ok()?;
    let exe = exe.to_str()?;
    let mut line = wide(&format!("\"{exe}\" {}", args.join(" ")));
    let mut info = STARTUPINFOW { cb: size_of::<STARTUPINFOW>() as u32, ..Default::default() };
    if let Some(o) = output {
        info.dwFlags = STARTF_USESTDHANDLES;
        info.hStdOutput = o;
    }
    let mut p = PROCESS_INFORMATION::default();
    unsafe {
        CreateProcessW(
            PCWSTR(wide(exe).as_ptr()),
            Some(PWSTR(line.as_mut_ptr())),
            None,
            None,
            output.is_some(),
            Default::default(),
            None,
            None,
            &info,
            &mut p,
        )
        .ok()?;
        let _ = CloseHandle(p.hThread);
    }
    Some(Handle(p.hProcess))
}

/// Everything the program writes, if it succeeds.
pub fn output(args: &[&str]) -> Option<Vec<u8>> {
    unsafe {
        let shared = SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            bInheritHandle: true.into(),
            ..Default::default()
        };
        let (mut from, mut to) = Default::default();
        CreatePipe(&mut from, &mut to, Some(&shared), 0).ok()?;
        let (from, to) = (Handle(from), Handle(to));
        SetHandleInformation(from.0, HANDLE_FLAG_INHERIT.0, HANDLE_FLAGS(0)).ok()?;
        let process = start(args, Some(to.0))?;
        // Or the end would never be reached.
        drop(to);
        let mut out = Vec::new();
        let mut chunk = [0u8; 8192];
        let mut n = 0;
        while ReadFile(from.0, Some(&mut chunk), Some(&mut n), None).is_ok() && n > 0 {
            out.extend_from_slice(&chunk[..n as usize]);
        }
        WaitForSingleObject(process.0, INFINITE);
        let mut code = 1;
        GetExitCodeProcess(process.0, &mut code).ok()?;
        (code == 0).then_some(out)
    }
}

/// Writes to whoever called `output`.
pub fn answer(mut data: &[u8]) -> bool {
    unsafe {
        let Ok(out) = GetStdHandle(STD_OUTPUT_HANDLE) else {
            return false;
        };
        while !data.is_empty() {
            let mut n = 0;
            if WriteFile(out, Some(data), Some(&mut n), None).is_err() {
                return false;
            }
            data = &data[n as usize..];
        }
    }
    true
}
