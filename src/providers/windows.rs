use crate::core::item::{Icon, Item, Outcome, Task, Tone, rank};
use crate::core::matcher::{Hay, Needle};
use crate::core::provider::{Provider, Query, Scope};
use crate::platform::{self, from_wide};
use std::sync::{Arc, RwLock};
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, WPARAM};
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
use windows::Win32::System::Threading::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, PWSTR};

struct Entry {
    hwnd: isize,
    title: String,
    exe: String,
    app: String,
    hay: Hay,
    keys: Vec<Hay>,
}

/// Switches to windows that are already open.
#[derive(Default)]
pub struct Windows {
    open: Arc<RwLock<Vec<Entry>>>,
}

fn program(hwnd: HWND) -> Option<(u32, String)> {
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

unsafe extern "system" fn visit(hwnd: HWND, l: LPARAM) -> BOOL {
    let out = unsafe { &mut *(l.0 as *mut Vec<Entry>) };
    unsafe {
        let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
        if !IsWindowVisible(hwnd).as_bool()
            || style & WS_EX_TOOLWINDOW.0 != 0
            || (style & WS_EX_APPWINDOW.0 == 0 && GetWindow(hwnd, GW_OWNER).is_ok_and(|o| !o.is_invalid()))
        {
            return true.into();
        }
        // Suspended Store apps and windows on hidden desktops are cloaked.
        let mut cloaked = 0u32;
        let _ = DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, &mut cloaked as *mut _ as _, 4);
        let mut buf = [0u16; 512];
        let n = GetWindowTextW(hwnd, &mut buf);
        if (cloaked != 0 && cloaked != 2) || n == 0 {
            return true.into();
        }
        let title = from_wide(&buf);
        let Some((pid, exe)) = program(hwnd) else { return true.into() };
        if pid == GetCurrentProcessId() || title == "Program Manager" {
            return true.into();
        }
        let app = exe.rsplit('\\').next().unwrap_or("").trim_end_matches(".exe").to_string();
        out.push(Entry { hwnd: hwnd.0 as isize, hay: Hay::new(&title), keys: vec![Hay::new(&app)], title, exe, app });
    }
    true.into()
}

pub fn focus(hwnd: HWND) {
    unsafe {
        if IsIconic(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_RESTORE);
        }
        let _ = SetForegroundWindow(hwnd);
    }
}

impl Entry {
    fn item(&self) -> Item {
        let h = self.hwnd;
        // Store apps live in a shared frame process that has no icon of its own.
        let icon = if self.app == "ApplicationFrameHost" {
            Icon::Glyph('\u{e737}', Tone::Blue)
        } else {
            Icon::Shell(self.exe.clone())
        };
        Item::new(format!("windows:{h}"), &self.title, "Window", icon)
            .subtitle(format!("Open window  ·  {}", self.app))
            .ephemeral()
            .task(Task::inline("Switch to", "switch", '\u{e8a7}', move || {
                focus(HWND(h as _));
                Outcome::Hide
            }))
            .task(Task::inline("Close window", "close", '\u{e8bb}', move || {
                unsafe {
                    let _ = PostMessageW(Some(HWND(h as _)), WM_CLOSE, WPARAM(0), LPARAM(0));
                }
                Outcome::Hide
            }))
    }
}

impl Provider for Windows {
    fn id(&self) -> &'static str {
        "windows"
    }

    fn scope(&self) -> Option<Scope> {
        Some(Scope {
            title: "Open windows",
            subtitle: "Switch to or close a running window",
            placeholder: "Search open windows",
            keywords: "windows|switch|running|alt tab|task",
            icon: Icon::Glyph('\u{e737}', Tone::Blue),
        })
    }

    fn on_summon(&self) {
        let open = self.open.clone();
        platform::spawn("windows", move || {
            let mut v: Vec<Entry> = Vec::new();
            unsafe {
                let _ = EnumWindows(Some(visit), LPARAM(&mut v as *mut _ as isize));
            }
            *open.write().unwrap() = v;
            platform::invalidate();
        });
    }

    fn query(&self, q: &Query, out: &mut Vec<Item>) {
        let open = self.open.read().unwrap();
        if q.is_empty() {
            if q.scoped {
                out.extend(open.iter().map(Entry::item));
            }
            return;
        }
        let needle = Needle::new(&q.text);
        let mut hits: Vec<_> =
            open.iter().filter_map(|e| Some((needle.score_keyed(&e.hay, &e.keys)? + rank::WINDOW, e))).collect();
        hits.sort_by_key(|h| -h.0);
        out.extend(hits.into_iter().take(if q.scoped { 40 } else { 5 }).map(|(s, e)| e.item().score(s)));
    }
}
