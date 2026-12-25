//! Keeps the installed copy current with the GitHub releases of this repository.
//!
//! A new exe is downloaded next to the running one, checked against the SHA-256
//! GitHub publishes for it and swapped in. The window then restarts into it as
//! soon as the palette is closed.

use super::{http, process, time};
use crate::core::{config, data};
use std::fs::File;
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::Security::Cryptography::{BCRYPT_SHA256_ALG_HANDLE, BCryptHash};
use windows::Win32::Storage::FileSystem::{FILE_PROVIDER_COMPRESSION_LZX, WOF_PROVIDER_FILE};
use windows::Win32::System::IO::DeviceIoControl;
use windows::Win32::System::Ioctl::{FSCTL_SET_EXTERNAL_BACKING, WOF_CURRENT_VERSION};
use windows::Win32::System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject};
use windows::Win32::UI::WindowsAndMessaging::WM_APP;

/// Posted when a new version is in place and wants a restart.
pub const WM_UPDATED: u32 = WM_APP + 7;
/// First argument of the process that takes over; the second is the old process id.
pub const TAKE_OVER: &str = "--updated";

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
const REPOSITORY: &str = env!("CARGO_PKG_REPOSITORY");
const ASSET: &str = "commandeasel.exe";
/// Milliseconds from the start to the first check, and between checks.
pub const FIRST: u32 = 20_000;
pub const EVERY: u32 = 6 * 60 * 60 * 1000;

/// What the last check found, for the palette. Also makes sure only one runs.
static STATE: Mutex<String> = Mutex::new(String::new());
static BUSY: Mutex<()> = Mutex::new(());

pub fn status() -> String {
    let s = STATE.lock().unwrap();
    if s.is_empty() { format!("Version {VERSION}") } else { format!("Version {VERSION}  ·  {s}") }
}

fn report(s: impl Into<String>) {
    *STATE.lock().unwrap() = s.into();
    super::invalidate();
}

fn parse(version: &str) -> Option<[u32; 3]> {
    let mut parts = version.trim_start_matches('v').split('.').map(|p| p.parse().ok());
    let v = [parts.next()??, parts.next()??, parts.next()??];
    parts.next().is_none().then_some(v)
}

fn is_newer(tag: &str, than: &str) -> bool {
    matches!((parse(tag), parse(than)), (Some(a), Some(b)) if a > b)
}

fn sha256(data: &[u8]) -> Option<String> {
    let mut hash = [0u8; 32];
    unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, None, data, &mut hash) }.ok().ok()?;
    Some(hash.iter().map(|b| format!("{b:02x}")).collect())
}

/// The exe to replace. Only the installed copy updates itself, never a build in `target`.
fn installed() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let home = PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join(r"Programs\CommandEasel");
    exe.parent()?.to_string_lossy().eq_ignore_ascii_case(&home.to_string_lossy()).then_some(exe)
}

/// Lets Windows keep the file compressed, which halves what it takes on the disk. Not
/// every file system can, and then it stays as it is.
fn compress(path: &Path) {
    // WOF_EXTERNAL_INFO followed by FILE_PROVIDER_EXTERNAL_INFO_V1.
    const REQUEST: [u32; 5] = [WOF_CURRENT_VERSION, WOF_PROVIDER_FILE, 1, FILE_PROVIDER_COMPRESSION_LZX, 0];
    let Ok(file) = File::options().read(true).write(true).open(path) else {
        return;
    };
    let request = (REQUEST.as_ptr().cast(), size_of_val(&REQUEST) as u32);
    unsafe {
        let _ = DeviceIoControl(
            HANDLE(file.as_raw_handle()),
            FSCTL_SET_EXTERNAL_BACKING,
            Some(request.0),
            request.1,
            None,
            0,
            None,
            None,
        );
    }
}

fn swap(exe: &Path, data: &[u8]) -> std::io::Result<()> {
    let (new, old) = (exe.with_extension("exe.new"), exe.with_extension("exe.old"));
    std::fs::write(&new, data)?;
    compress(&new);
    let _ = std::fs::remove_file(&old);
    // A running exe cannot be overwritten, but it can be renamed.
    std::fs::rename(exe, &old)?;
    std::fs::rename(&new, exe).inspect_err(|_| {
        let _ = std::fs::rename(&old, exe);
    })
}

/// Blocking. Installs a newer release if there is one.
pub fn check() {
    let Ok(_busy) = BUSY.try_lock() else { return };
    report("checking for updates\u{2026}");
    report(run().unwrap_or_else(|e| format!("update failed: {e}")));
}

fn run() -> Result<String, &'static str> {
    let repo = REPOSITORY.strip_prefix("https://github.com/").ok_or("no GitHub repository")?;
    let body = http::get("api.github.com", &format!("/repos/{repo}/releases/latest")).ok_or("GitHub did not answer")?;
    let release = data::json(&body).ok_or("unexpected answer from GitHub")?;
    let tag = release.get("tag_name").and_then(|t| t.text()).ok_or("unexpected answer from GitHub")?;
    if !is_newer(tag, VERSION) {
        return Ok(format!("up to date, checked {}", time::clock(time::Zone::local().from_utc(time::utc_now()))));
    }
    let Some(exe) = installed() else {
        return Ok(format!("{tag} is available, but this copy is not the installed one"));
    };
    let assets = release.get("assets").and_then(|a| a.list()).unwrap_or_default();
    let asset = assets.iter().find(|a| a.get("name").and_then(|n| n.text()) == Some(ASSET));
    let asset = |key: &str| asset.and_then(|a| a.get(key)?.text());
    asset("name").ok_or("the release has no exe")?;
    let wanted = asset("digest").and_then(|d| d.strip_prefix("sha256:")).ok_or("the release has no checksum")?;
    let path = asset("browser_download_url").and_then(|u| u.strip_prefix("https://github.com"));
    let path = path.ok_or("unexpected download address")?;
    let data = http::get("github.com", path).ok_or("the download failed")?;
    if sha256(&data).is_none_or(|h| !h.eq_ignore_ascii_case(wanted)) {
        return Err("the download is damaged");
    }
    swap(&exe, &data).map_err(|_| "the program file could not be replaced")?;
    super::post(WM_UPDATED, 0, 0);
    Ok(format!("{tag} starts when you close this"))
}

/// Checks for a new version in the background, if the user wants that.
pub fn check_by_itself() {
    if config::get().auto_update && installed().is_some() {
        super::spawn("update", check);
    }
}

/// Removes what the last update left behind.
pub fn clean_up() {
    if let Some(exe) = installed() {
        let _ = std::fs::remove_file(exe.with_extension("exe.old"));
    }
}

/// Starts the program again, to run as soon as this process has ended. True if it did.
pub fn hand_over() -> bool {
    process::start(&[TAKE_OVER, &std::process::id().to_string()], None).is_some()
}

pub fn wait_for(pid: &str) {
    let Ok(pid) = pid.parse() else { return };
    unsafe {
        if let Ok(p) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) {
            WaitForSingleObject(p, 10_000);
            let _ = CloseHandle(p);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions() {
        assert!(is_newer("v0.1.10", "0.1.9"));
        assert!(is_newer("1.0.0", "0.9.9"));
        for old in ["v0.1.9", "v0.1.8", "nightly", "v0.2", "v0.2.0-beta", ""] {
            assert!(!is_newer(old, "0.1.9"), "{old}");
        }
    }
    #[test]
    fn checksum() {
        assert_eq!(
            sha256(b"abc").unwrap(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }
    #[test]
    fn swap_keeps_the_old_file() {
        let dir = std::env::temp_dir().join(format!("commandeasel-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("commandeasel.exe");
        std::fs::write(&exe, "one").unwrap();
        swap(&exe, b"two").unwrap();
        swap(&exe, b"three").unwrap();
        let read = |n: &str| std::fs::read_to_string(dir.join(n)).unwrap();
        assert_eq!((read("commandeasel.exe"), read("commandeasel.exe.old")), ("three".into(), "two".into()));
        // More than a few kilobytes, or there is nothing to gain.
        let long = "commandeasel ".repeat(10_000);
        swap(&exe, long.as_bytes()).unwrap();
        assert_eq!(read("commandeasel.exe"), long);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
