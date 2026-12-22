//! Keeps the installed copy current with the GitHub releases of this repository.
//!
//! A new exe is downloaded next to the running one, checked against the SHA-256
//! GitHub publishes for it and swapped in. The window then restarts into it as
//! soon as the palette is closed.

use super::{http, time};
use crate::core::config;
use serde::Deserialize;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::Security::Cryptography::{BCRYPT_SHA256_ALG_HANDLE, BCryptHash};
use windows::Win32::System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject};
use windows::Win32::UI::WindowsAndMessaging::WM_APP;

/// Posted when a new version is in place and wants a restart.
pub const WM_UPDATED: u32 = WM_APP + 7;
/// First argument of the process that takes over; the second is the old process id.
pub const TAKE_OVER: &str = "--updated";

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
const REPOSITORY: &str = env!("CARGO_PKG_REPOSITORY");
const ASSET: &str = "commandeasel.exe";
const EVERY: Duration = Duration::from_secs(6 * 60 * 60);

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    browser_download_url: String,
    digest: Option<String>,
}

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

fn swap(exe: &Path, data: &[u8]) -> std::io::Result<()> {
    let (new, old) = (exe.with_extension("exe.new"), exe.with_extension("exe.old"));
    std::fs::write(&new, data)?;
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
    let release: Release = serde_json::from_slice(&body).map_err(|_| "unexpected answer from GitHub")?;
    if !is_newer(&release.tag_name, VERSION) {
        return Ok(format!("up to date, checked {}", time::clock(time::Zone::local().from_utc(time::utc_now()))));
    }
    let tag = &release.tag_name;
    let Some(exe) = installed() else {
        return Ok(format!("{tag} is available, but this copy is not the installed one"));
    };
    let asset = release.assets.iter().find(|a| a.name == ASSET).ok_or("the release has no exe")?;
    let wanted = asset.digest.as_deref().and_then(|d| d.strip_prefix("sha256:")).ok_or("the release has no checksum")?;
    let path = asset.browser_download_url.strip_prefix("https://github.com").ok_or("unexpected download address")?;
    let data = http::get("github.com", path).ok_or("the download failed")?;
    if sha256(&data).is_none_or(|h| !h.eq_ignore_ascii_case(wanted)) {
        return Err("the download is damaged");
    }
    swap(&exe, &data).map_err(|_| "the program file could not be replaced")?;
    super::post(WM_UPDATED, 0, 0);
    Ok(format!("{tag} starts when you close this"))
}

/// Checks shortly after the start and a few times a day, if the user wants that.
pub fn watch() {
    super::spawn("update", || {
        if let Some(exe) = installed() {
            let _ = std::fs::remove_file(exe.with_extension("exe.old"));
        }
        std::thread::sleep(Duration::from_secs(20));
        loop {
            if config::get().auto_update && installed().is_some() {
                check();
            }
            std::thread::sleep(EVERY);
        }
    });
}

/// Starts the new version, which waits for this process to end. True if it runs.
pub fn hand_over() -> bool {
    installed().is_some_and(|exe| {
        std::process::Command::new(exe)
            .args([TAKE_OVER, &std::process::id().to_string()])
            .creation_flags(0x0000_0008) // DETACHED_PROCESS
            .spawn()
            .is_ok()
    })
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
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
