//! Launching, enumerating installed apps and extracting icons through Explorer's own APIs.

use super::{from_wide, wide};
use std::path::Path;
use std::sync::{OnceLock, mpsc};
use windows::Win32::Foundation::SIZE;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Storage::EnhancedStorage::PKEY_Link_TargetParsingPath;
use windows::Win32::Storage::FileSystem::GetDriveTypeW;
use windows::Win32::System::Com::{CoTaskMemFree, IBindCtx};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::{SW_SHOWNORMAL, WM_APP};
use windows::core::{Interface, PCWSTR, PWSTR};

/// Posted once a detached task finished.
pub const WM_LAUNCHED: u32 = WM_APP + 2;

type Job = Box<dyn FnOnce() + Send>;

/// Runs a job on the long-lived shell thread. ShellExecute can block for a while,
/// and some handlers need the calling thread to stay around.
pub fn run_detached(job: impl FnOnce() + Send + 'static) {
    static QUEUE: OnceLock<mpsc::Sender<Job>> = OnceLock::new();
    let q = QUEUE.get_or_init(|| {
        let (tx, rx) = mpsc::channel::<Job>();
        super::spawn("shell", move || {
            for job in rx {
                let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(job));
                super::post(WM_LAUNCHED, 0, 0);
            }
        });
        tx
    });
    let _ = q.send(Box::new(job));
}

pub fn execute(verb: Option<&str>, file: &str, args: &str) -> bool {
    let (v, f, a) = (wide(verb.unwrap_or("")), wide(file), wide(args));
    // Programs expect to start in their own folder; everything else in the profile.
    let dir = Path::new(file)
        .is_absolute()
        .then(|| Path::new(file).parent().map(|p| p.to_string_lossy().into_owned()))
        .flatten()
        .or_else(|| std::env::var("USERPROFILE").ok())
        .unwrap_or_default();
    let d = wide(&dir);
    let r = unsafe {
        ShellExecuteW(
            None,
            if verb.is_some() { PCWSTR(v.as_ptr()) } else { PCWSTR::null() },
            PCWSTR(f.as_ptr()),
            if args.is_empty() { PCWSTR::null() } else { PCWSTR(a.as_ptr()) },
            PCWSTR(d.as_ptr()),
            SW_SHOWNORMAL,
        )
    };
    r.0 as isize > 32
}

pub fn open(target: &str) -> bool {
    execute(None, target, "")
}

/// True for shares and mapped network drives. Does not contact the server.
pub fn is_remote(path: &str) -> bool {
    const DRIVE_REMOTE: u32 = 4;
    let b = path.as_bytes();
    path.starts_with(r"\\")
        || b.len() >= 3 && b[1] == b':' && b[2] == b'\\' && {
            let root = wide(&path[..3]);
            unsafe { GetDriveTypeW(PCWSTR(root.as_ptr())) == DRIVE_REMOTE }
        }
}

/// Opens Explorer with the file selected.
pub fn reveal(path: &str) {
    unsafe {
        let p = wide(path);
        let pidl = ILCreateFromPathW(PCWSTR(p.as_ptr()));
        if !pidl.is_null() {
            let _ = SHOpenFolderAndSelectItems(pidl, None, 0);
            ILFree(Some(pidl));
        }
    }
}

pub struct App {
    pub name: String,
    /// AppUserModelID or shell path; `shell:AppsFolder\<id>` launches it.
    pub id: String,
    /// Executable or document behind a classic shortcut.
    pub target: Option<String>,
}

fn take(p: PWSTR) -> String {
    unsafe {
        let s = p.to_string().unwrap_or_default();
        CoTaskMemFree(Some(p.0 as _));
        s
    }
}

/// Everything in Start: classic programs and Store apps alike.
pub fn installed_apps() -> windows::core::Result<Vec<App>> {
    unsafe {
        let folder: IShellItem = SHCreateItemFromParsingName(PCWSTR(wide("shell:AppsFolder").as_ptr()), None)?;
        let items: IEnumShellItems = folder.BindToHandler(None::<&IBindCtx>, &BHID_EnumItems)?;
        let mut out = Vec::with_capacity(400);
        loop {
            let mut one = [None];
            let mut n = 0;
            if items.Next(&mut one, Some(&mut n)).is_err() || n == 0 {
                return Ok(out);
            }
            let Some(item) = one[0].take() else { continue };
            let (Ok(name), Ok(id)) =
                (item.GetDisplayName(SIGDN_NORMALDISPLAY), item.GetDisplayName(SIGDN_PARENTRELATIVEPARSING))
            else {
                continue;
            };
            let target = item
                .cast::<IShellItem2>()
                .and_then(|i| i.GetString(&PKEY_Link_TargetParsingPath))
                .ok()
                .map(take)
                .filter(|s| !s.is_empty());
            let mut name = take(name);
            // Shown when Explorer displays file extensions.
            if name.to_lowercase().ends_with(".lnk") {
                name.truncate(name.len() - 4);
            }
            out.push(App { name, id: take(id), target });
        }
    }
}

/// Premultiplied BGRA, top-down.
pub struct Pixels {
    pub width: u32,
    pub height: u32,
    pub data: Vec<u8>,
}

/// The icon Explorer would show for a parsing name.
pub fn icon(name: &str, size: i32) -> Option<Pixels> {
    unsafe {
        let factory: IShellItemImageFactory = SHCreateItemFromParsingName(PCWSTR(wide(name).as_ptr()), None).ok()?;
        let bitmap = factory.GetImage(SIZE { cx: size, cy: size }, SIIGBF_ICONONLY).ok()?;
        let px = pixels(bitmap);
        let _ = DeleteObject(bitmap.into());
        px
    }
}

unsafe fn pixels(bitmap: HBITMAP) -> Option<Pixels> {
    unsafe {
        let mut bm = BITMAP::default();
        if GetObjectW(bitmap.into(), size_of::<BITMAP>() as i32, Some(&mut bm as *mut _ as _)) == 0 {
            return None;
        }
        let (w, h) = (bm.bmWidth, bm.bmHeight.abs());
        let mut info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut data = vec![0u8; (w * h * 4) as usize];
        let dc = GetDC(None);
        let lines = GetDIBits(dc, bitmap, 0, h as u32, Some(data.as_mut_ptr() as _), &mut info, DIB_RGB_COLORS);
        ReleaseDC(None, dc);
        if lines == 0 {
            return None;
        }
        // Some legacy icons come without any alpha at all.
        if data.chunks_exact(4).all(|p| p[3] == 0) {
            data.chunks_exact_mut(4).for_each(|p| p[3] = 255);
        }
        // Direct2D wants colour <= alpha; a few icons are not premultiplied.
        if data.chunks_exact(4).any(|p| p[0] > p[3] || p[1] > p[3] || p[2] > p[3]) {
            for p in data.chunks_exact_mut(4) {
                let a = p[3] as u32;
                (0..3).for_each(|i| p[i] = (p[i] as u32 * a / 255) as u8);
            }
        }
        Some(Pixels { width: w as u32, height: h as u32, data })
    }
}

/// True for programs that need a terminal around them.
pub fn is_console_program(path: &str) -> bool {
    let p = wide(path);
    let r = unsafe { SHGetFileInfoW(PCWSTR(p.as_ptr()), Default::default(), None, 0, SHGFI_EXETYPE) };
    // "PE\0\0" in the low word with no Windows version means console.
    r != 0 && (r >> 16) & 0xffff == 0
}

pub fn expand(path: &str) -> String {
    let src = wide(path);
    let mut buf = vec![0u16; 2048];
    let n = unsafe {
        windows::Win32::System::Environment::ExpandEnvironmentStringsW(PCWSTR(src.as_ptr()), Some(&mut buf))
    };
    if n == 0 { path.to_string() } else { from_wide(&buf) }
}
