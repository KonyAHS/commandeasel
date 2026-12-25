//! The palette window: input, selection, hotkey and lifetime.
//!
//! Window procedures re-enter (setting text sends messages, activating another
//! window deactivates ours), so all state sits in `Cell`/`RefCell` and no borrow
//! is ever held across a call that can send a message.

use super::gfx::{Kit, Painter, Rect, WM_ICON, as_target, software_target};
use super::theme::{self, Theme};
use super::tray::{self, WM_TRAY};
use super::view::{self, HEIGHT, Hit, INPUT, INPUT_LINE, State, WIDTH};
use crate::core::config;
use crate::core::engine::{Batch, Engine};
use crate::core::history::History;
use crate::core::item::{Item, Outcome, Run};
use crate::core::provider::Query;
use crate::platform::shell::{self, WM_LAUNCHED};
use crate::platform::update::{self, WM_UPDATED};
use crate::platform::{self, WM_INVALIDATED, WM_STALE, from_wide, time, wide};
use crate::providers;
use std::cell::{Cell, OnceCell, RefCell};
use std::sync::Arc;
use std::time::Instant;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::Controls::{EM_GETSEL, EM_REPLACESEL, EM_SETCUEBANNER, EM_SETSEL};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, HSTRING, PCWSTR, w};

pub const PLACEHOLDER: &str = "Apps, settings, files, 27500 yen, 3pm est, 5 min\u{2026}";
const CLASS: PCWSTR = w!("CommandEaselWindow");
const WM_BATCH: u32 = WM_APP + 5;
const WM_TOGGLE: u32 = WM_APP + 6;

const TIMER_TICK: usize = 1;
const TIMER_FLASH: usize = 2;
const TIMER_LAUNCH: usize = 3;
const TIMER_PASTE: usize = 4;
const TIMER_HOTKEY: usize = 5;
const TIMER_UPDATE: usize = 6;

const HOTKEY_MAIN: i32 = 1;
const HOTKEY_FALLBACK: i32 = 2;

const GLIDE_MS: f32 = 90.0;

struct App {
    hwnd: HWND,
    edit: HWND,
    kit: Kit,
    surface: RefCell<Option<Surface>>,
    engine: RefCell<Engine>,
    font: Cell<HFONT>,
    theme: Cell<&'static Theme>,
    dpi: Cell<u32>,
    query: RefCell<String>,
    scope: Cell<Option<&'static str>>,
    items: RefCell<Vec<Item>>,
    selected: Cell<usize>,
    /// The user picked a row, so new results must not move the selection.
    moved: Cell<bool>,
    scroll: Cell<f32>,
    glide: Cell<Option<(Rect, Instant)>>,
    pane: Cell<Option<usize>>,
    hover: Cell<Hit>,
    confirming: Cell<bool>,
    flash: RefCell<Option<String>>,
    status: RefCell<String>,
    visible: Cell<bool>,
    /// Cloaked and waiting for a launched program to take over.
    launching: Cell<bool>,
    previous: Cell<HWND>,
    hotkeys: RefCell<(String, String)>,
    owns_main_hotkey: Cell<bool>,
    taskbar_created: u32,
}

/// Back buffer in main memory, copied to the window in one go.
struct Surface {
    target: ID2D1DCRenderTarget,
    painter: Painter,
    dc: HDC,
    bitmap: HBITMAP,
    size: (i32, i32),
}

impl Surface {
    fn new(kit: &Kit, size: (i32, i32)) -> windows::core::Result<Self> {
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: size.0,
                biHeight: -size.1,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        unsafe {
            let target = kit.d2d.CreateDCRenderTarget(&software_target())?;
            let painter = Painter::new(as_target(&target)?)?;
            let bitmap = CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut std::ptr::null_mut(), None, 0)?;
            let dc = CreateCompatibleDC(None);
            SelectObject(dc, bitmap.into());
            Ok(Self { target, painter, dc, bitmap, size })
        }
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        unsafe {
            let _ = DeleteDC(self.dc);
            let _ = DeleteObject(self.bitmap.into());
        }
    }
}

thread_local! {
    static APP: OnceCell<App> = const { OnceCell::new() };
}

/// The footer corner: something live, or else date and time like the XP tray.
pub fn status(engine: &Engine) -> String {
    engine.status().unwrap_or_else(|| {
        let t = time::Zone::local().from_utc(time::utc_now());
        format!("{}   {}", time::clock(t), time::short_date(t))
    })
}

pub fn run(background: bool) {
    unsafe {
        let _mutex = CreateMutexW(None, false, w!("CommandEaselSingleInstance"));
        if GetLastError() == ERROR_ALREADY_EXISTS {
            if let Ok(other) = FindWindowW(CLASS, PCWSTR::null())
                && !background
            {
                let _ = AllowSetForegroundWindow(ASFW_ANY);
                let _ = PostMessageW(Some(other), WM_TOGGLE, WPARAM(0), LPARAM(0));
            }
            return;
        }
        if let Err(e) = start(background) {
            let text = HSTRING::from(format!("CommandEasel could not start.\n\n{}", e.message()));
            MessageBoxW(None, &text, w!("CommandEasel"), MB_ICONERROR);
            return;
        }
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&m);
            DispatchMessageW(&m);
        }
        APP.with(|a| {
            if let Some(a) = a.get() {
                tray::remove(a.hwnd);
            }
        });
        // Provider threads may be inside blocking calls; there is nothing to save.
        std::process::exit(0);
    }
}

unsafe fn start(background: bool) -> windows::core::Result<()> {
    unsafe {
        config::reload();
        let instance: HINSTANCE = GetModuleHandleW(None)?.into();
        let class = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            style: CS_DBLCLKS,
            lpfnWndProc: Some(window_proc),
            hInstance: instance,
            hIcon: tray::app_icon(32),
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            lpszClassName: CLASS,
            ..Default::default()
        };
        if RegisterClassExW(&class) == 0 {
            return Err(windows::core::Error::from_thread());
        }
        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            CLASS,
            w!("CommandEasel"),
            WS_POPUP | WS_CLIPCHILDREN,
            0,
            0,
            10,
            10,
            None,
            None,
            Some(instance),
            None,
        )?;
        let round = DWMWCP_ROUND;
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, &round as *const _ as _, 4);
        let edit = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            w!("EDIT"),
            PCWSTR::null(),
            WS_CHILD | WS_VISIBLE | WINDOW_STYLE(ES_AUTOHSCROLL as u32),
            0,
            0,
            10,
            10,
            Some(hwnd),
            None,
            Some(instance),
            None,
        )?;
        let _ = SetWindowSubclass(edit, Some(edit_proc), 1, 0);
        platform::set_window(hwnd);

        let deliver = Arc::new(|b: Batch| {
            let p = Box::into_raw(Box::new(b));
            if !platform::post(WM_BATCH, 0, p as isize) {
                drop(Box::from_raw(p));
            }
        });
        let mut engine =
            Engine::new(providers::all(), History::load(config::data_dir().join("history.json")), deliver);
        // Index right away so the first summon is already complete.
        engine.on_summon();
        let app = App {
            hwnd,
            edit,
            kit: Kit::new()?,
            surface: RefCell::new(None),
            engine: RefCell::new(engine),
            font: Cell::default(),
            theme: Cell::new(theme::current()),
            dpi: Cell::new(0),
            query: RefCell::default(),
            scope: Cell::default(),
            items: RefCell::default(),
            selected: Cell::default(),
            moved: Cell::default(),
            scroll: Cell::default(),
            glide: Cell::default(),
            pane: Cell::default(),
            hover: Cell::default(),
            confirming: Cell::default(),
            flash: RefCell::default(),
            status: RefCell::default(),
            visible: Cell::default(),
            launching: Cell::default(),
            previous: Cell::default(),
            hotkeys: RefCell::default(),
            owns_main_hotkey: Cell::default(),
            taskbar_created: RegisterWindowMessageW(w!("TaskbarCreated")),
        };
        APP.with(|a| {
            let _ = a.set(app);
            let a = a.get().unwrap();
            a.register_hotkeys();
            tray::add(a.hwnd, &a.active_hotkey());
            update::watch();
            if !background {
                a.show();
            }
        });
        Ok(())
    }
}

/// "ctrl+alt+space" -> modifiers and virtual key.
fn parse_hotkey(s: &str) -> Option<(HOT_KEY_MODIFIERS, u32)> {
    let mut mods = MOD_NOREPEAT;
    let mut key = None;
    for part in s.to_lowercase().split('+') {
        match part.trim() {
            "alt" => mods |= MOD_ALT,
            "ctrl" | "control" => mods |= MOD_CONTROL,
            "shift" => mods |= MOD_SHIFT,
            "win" | "super" => mods |= MOD_WIN,
            "space" => key = Some(VK_SPACE.0 as u32),
            "tab" => key = Some(VK_TAB.0 as u32),
            "enter" => key = Some(VK_RETURN.0 as u32),
            "`" => key = Some(VK_OEM_3.0 as u32),
            k if k.len() == 1 && k.as_bytes()[0].is_ascii_alphanumeric() => {
                key = Some(k.as_bytes()[0].to_ascii_uppercase() as u32)
            }
            k => {
                let n: u32 = k.strip_prefix('f')?.parse().ok().filter(|n| (1..=24).contains(n))?;
                key = Some(VK_F1.0 as u32 + n - 1);
            }
        }
    }
    key.map(|k| (mods, k))
}

impl App {
    fn active_hotkey(&self) -> String {
        let h = self.hotkeys.borrow();
        if self.owns_main_hotkey.get() { h.0.clone() } else { h.1.clone() }
    }

    fn register_hotkeys(&self) {
        let cfg = config::get();
        let wanted = (cfg.hotkey.clone(), cfg.fallback_hotkey.clone());
        if *self.hotkeys.borrow() == wanted && self.owns_main_hotkey.get() {
            return;
        }
        unsafe {
            let _ = UnregisterHotKey(Some(self.hwnd), HOTKEY_MAIN);
            let _ = UnregisterHotKey(Some(self.hwnd), HOTKEY_FALLBACK);
            let set = |id, s: &str| {
                parse_hotkey(s).is_some_and(|(m, k)| RegisterHotKey(Some(self.hwnd), id, m, k).is_ok())
            };
            let main = set(HOTKEY_MAIN, &wanted.0);
            if main {
                let _ = KillTimer(Some(self.hwnd), TIMER_HOTKEY);
            } else {
                set(HOTKEY_FALLBACK, &wanted.1);
                // Someone else has it. Take over as soon as they let go.
                SetTimer(Some(self.hwnd), TIMER_HOTKEY, 5000, None);
            }
            self.owns_main_hotkey.set(main);
        }
        *self.hotkeys.borrow_mut() = wanted;
    }

    fn scale(&self) -> f32 {
        self.dpi.get().max(96) as f32 / 96.0
    }
    fn px(&self, dip: f32) -> i32 {
        (dip * self.scale()).round() as i32
    }
    fn redraw(&self) {
        unsafe {
            let _ = InvalidateRect(Some(self.hwnd), None, false);
        }
    }
    fn cloak(&self, on: bool) {
        let v = BOOL::from(on);
        unsafe {
            let _ = DwmSetWindowAttribute(self.hwnd, DWMWA_CLOAK, &v as *const _ as _, 4);
        }
    }

    fn toggle(&self) {
        if self.visible.get() && !self.launching.get() {
            self.hide();
        } else {
            self.show();
        }
    }

    fn show(&self) {
        unsafe {
            if config::get().ignore_in_fullscreen
                && SHQueryUserNotificationState().is_ok_and(|s| s == QUNS_RUNNING_D3D_FULL_SCREEN)
            {
                return;
            }
            let foreground = GetForegroundWindow();
            if foreground != self.hwnd {
                self.previous.set(foreground);
            }
            config::reload();
            self.register_hotkeys();
            self.theme.set(theme::current());
            self.launching.set(false);
            self.scope.set(None);
            self.flash.take();
            self.engine.borrow_mut().on_summon();
            if let Some(e) = config::error() {
                self.flash.replace(Some(format!("config.toml: {e}")));
            }

            let mut cursor = POINT::default();
            let _ = GetCursorPos(&mut cursor);
            let monitor = MonitorFromPoint(cursor, MONITOR_DEFAULTTONEAREST);
            let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            let _ = GetMonitorInfoW(monitor, &mut info);
            let (mut dpi, mut _y) = (96, 96);
            let _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut _y);
            self.set_dpi(dpi);
            let (w, h) = (self.px(WIDTH), self.px(HEIGHT));
            let area = info.rcWork;
            let x = area.left + (area.right - area.left - w) / 2;
            let y = area.top + (area.bottom - area.top - h) * 2 / 5;

            // Draw the first frame while cloaked, so the window appears complete.
            self.cloak(true);
            let _ = SetWindowPos(self.hwnd, Some(HWND_TOPMOST), x, y, w, h, SWP_SHOWWINDOW | SWP_NOACTIVATE);
            self.visible.set(true);
            self.set_text("");
            self.place_edit();
            self.moved.set(false);
            self.search();
            self.tick();
            SetTimer(Some(self.hwnd), TIMER_TICK, 1000, None);
            let _ = UpdateWindow(self.hwnd);
            let _ = UpdateWindow(self.edit);
            self.cloak(false);
            let _ = SetForegroundWindow(self.hwnd);
            let _ = SetFocus(Some(self.edit));
        }
    }

    fn hide(&self) {
        if !self.visible.replace(false) {
            return;
        }
        unsafe {
            for t in [TIMER_TICK, TIMER_FLASH, TIMER_LAUNCH] {
                let _ = KillTimer(Some(self.hwnd), t);
            }
            // A launched program should come to the front on its own; otherwise
            // focus belongs to whoever had it before.
            if !self.launching.replace(false) && GetForegroundWindow() == self.hwnd {
                let p = self.previous.get();
                if !p.is_invalid() && IsWindow(Some(p)).as_bool() {
                    let _ = SetForegroundWindow(p);
                }
            }
            let _ = ShowWindow(self.hwnd, SW_HIDE);
        }
        self.items.take();
        if let Some(s) = &*self.surface.borrow() {
            s.painter.trim();
        }
    }

    fn set_dpi(&self, dpi: u32) {
        if self.dpi.replace(dpi) == dpi {
            return;
        }
        unsafe {
            let font = CreateFontW(
                -self.px(18.0),
                0,
                0,
                0,
                FW_NORMAL.0 as i32,
                0,
                0,
                0,
                DEFAULT_CHARSET,
                OUT_DEFAULT_PRECIS,
                CLIP_DEFAULT_PRECIS,
                CLEARTYPE_QUALITY,
                0,
                w!("Segoe UI Variable Text"),
            );
            SendMessageW(self.edit, WM_SETFONT, Some(WPARAM(font.0 as usize)), Some(LPARAM(0)));
            let old = self.font.replace(font);
            if !old.is_invalid() {
                let _ = DeleteObject(old.into());
            }
        }
    }

    fn scope_text(&self) -> Option<(&'static str, &'static str)> {
        let id = self.scope.get()?;
        self.engine.borrow().scope(id).map(|s| (s.title, s.placeholder))
    }

    fn place_edit(&self) {
        let names = self.scope_text();
        let chip = view::chip_width(&self.kit, names.map(|n| n.0));
        let hint = wide(names.map_or(PLACEHOLDER, |n| n.1));
        let y = INPUT.y + (INPUT.h - INPUT_LINE) / 2.0;
        unsafe {
            let _ = MoveWindow(
                self.edit,
                self.px(INPUT.x + 14.0 + chip),
                self.px(y),
                self.px(INPUT.w - 28.0 - chip),
                self.px(INPUT_LINE),
                true,
            );
            SendMessageW(self.edit, EM_SETCUEBANNER, Some(WPARAM(1)), Some(LPARAM(hint.as_ptr() as isize)));
        }
    }

    fn set_text(&self, s: &str) {
        let t = wide(s);
        unsafe {
            let _ = SetWindowTextW(self.edit, PCWSTR(t.as_ptr()));
        }
        *self.query.borrow_mut() = s.into();
    }

    fn text_changed(&self) {
        if !self.visible.get() || self.launching.get() {
            return;
        }
        let text = unsafe {
            let mut buf = vec![0u16; GetWindowTextLengthW(self.edit) as usize + 1];
            GetWindowTextW(self.edit, &mut buf);
            from_wide(&buf)
        };
        if *self.query.borrow() == text {
            return;
        }
        *self.query.borrow_mut() = text;
        self.moved.set(false);
        self.pane.set(None);
        self.search();
    }

    fn search(&self) {
        let items = self.engine.borrow_mut().search(&self.query.borrow(), self.scope.get());
        self.present(items, false);
    }

    /// Same query, fresher data.
    fn update(&self) {
        if self.visible.get() && !self.launching.get() {
            let items = self.engine.borrow().current(&self.query.borrow(), self.scope.get());
            self.present(items, true);
        }
    }

    fn present(&self, items: Vec<Item>, same_query: bool) {
        let keep = (self.moved.get() || self.pane.get().is_some() || self.confirming.get())
            .then(|| self.items.borrow().get(self.selected.get()).map(|i| i.id.clone()))
            .flatten()
            .and_then(|id| items.iter().position(|i| i.id == id));
        if keep.is_none() {
            self.moved.set(false);
            self.pane.set(None);
            self.confirming.set(false);
        }
        let selected = keep.unwrap_or(0);
        // Fresher data must not undo scrolling with the wheel.
        let stay = keep.is_some() || same_query && self.selected.get() == selected;
        self.selected.set(selected);
        // Whatever moved, the pane must not point past its tasks.
        if let Some(p) = self.pane.get() {
            self.pane.set(Some(p.min(items[selected].tasks.len().saturating_sub(1))));
        }
        self.glide.set(None);
        self.scroll.set(if stay {
            self.scroll.get().min(view::max_scroll(&items))
        } else {
            0.0
        });
        *self.items.borrow_mut() = items;
        self.redraw();
    }

    fn enter_scope(&self, scope: Option<&'static str>) {
        self.scope.set(scope);
        self.moved.set(false);
        self.pane.set(None);
        self.set_text("");
        self.place_edit();
        self.search();
    }

    fn select(&self, to: usize) {
        let items = self.items.borrow();
        if items.is_empty() {
            return;
        }
        let to = to.min(items.len() - 1);
        let from = self.selected.get();
        self.confirming.set(false);
        self.moved.set(true);
        self.pane.set(None);
        if to != from {
            if config::get().animations {
                self.glide.set(Some((self.highlight(&items), Instant::now())));
            }
            self.selected.set(to);
            self.scroll.set(view::reveal(&items, to, self.scroll.get()));
        }
        self.redraw();
    }

    fn highlight(&self, items: &[Item]) -> Rect {
        let to = view::row(items, self.selected.get());
        match self.glide.get() {
            Some((from, t)) => {
                let t = (t.elapsed().as_secs_f32() * 1000.0 / GLIDE_MS).min(1.0);
                from.lerp(&to, 1.0 - (1.0 - t).powi(3))
            }
            None => to,
        }
    }

    fn step(&self, by: isize) {
        let n = self.items.borrow().len();
        if n == 0 {
            return;
        }
        if let Some(p) = self.pane.get() {
            let tasks = self.items.borrow()[self.selected.get()].tasks.len() as isize;
            self.confirming.set(false);
            self.pane.set(Some((p as isize + by.signum()).rem_euclid(tasks.max(1)) as usize));
            self.redraw();
            return;
        }
        let at = self.selected.get() as isize + by;
        // Single steps wrap around, page jumps stop at the ends.
        let to = if by.abs() == 1 { at.rem_euclid(n as isize) } else { at.clamp(0, n as isize - 1) };
        self.select(to as usize);
    }

    fn toggle_pane(&self) {
        let has_tasks = self.items.borrow().get(self.selected.get()).is_some_and(|i| !i.tasks.is_empty());
        self.confirming.set(false);
        self.pane.set(if self.pane.get().is_none() && has_tasks { Some(0) } else { None });
        self.redraw();
    }

    fn escape(&self) {
        if self.confirming.replace(false) || self.pane.take().is_some() {
            self.redraw();
        } else if !self.query.borrow().is_empty() {
            self.set_text("");
            self.moved.set(false);
            self.search();
        } else if self.scope.get().is_some() {
            self.enter_scope(None);
        } else {
            self.hide();
        }
    }

    fn run_task(&self, n: usize) {
        let Some(item) = self.items.borrow().get(self.selected.get()).cloned() else { return };
        let Some(task) = item.tasks.get(n) else { return };
        if task.confirm && !self.confirming.replace(true) {
            self.redraw();
            return;
        }
        self.confirming.set(false);
        if item.remember {
            let q = Query::new(&self.query.borrow(), false).lower;
            self.engine.borrow_mut().history.record(&q, &item.id);
        }
        match &task.run {
            Run::Detached(f) => {
                let f = f.clone();
                self.launching.set(true);
                self.cloak(true);
                unsafe {
                    let _ = AllowSetForegroundWindow(ASFW_ANY);
                    SetTimer(Some(self.hwnd), TIMER_LAUNCH, 800, None);
                }
                shell::run_detached(move || f());
            }
            Run::Inline(f) => match f() {
                Outcome::Hide => self.hide(),
                Outcome::Refresh => {
                    self.moved.set(true);
                    self.search();
                }
                Outcome::Enter(scope) => self.enter_scope(Some(scope)),
                Outcome::Flash(text) => {
                    self.flash.replace(Some(text));
                    self.tick();
                    self.redraw();
                    unsafe { SetTimer(Some(self.hwnd), TIMER_FLASH, 1300, None) };
                }
                Outcome::Paste => {
                    self.hide();
                    // Let the other window settle into being active first.
                    unsafe { SetTimer(Some(self.hwnd), TIMER_PASTE, 80, None) };
                }
            },
        }
    }

    fn tick(&self) {
        let s = status(&self.engine.borrow());
        if *self.status.borrow() != s {
            *self.status.borrow_mut() = s;
            self.redraw();
        }
        let counting =
            self.items.borrow().iter().any(|i| i.id.starts_with("timers:") && i.id != "timers:start");
        if counting {
            self.update();
        }
    }

    /// True if the key was used up.
    fn key(&self, vk: VIRTUAL_KEY) -> bool {
        if self.launching.get() {
            return true;
        }
        let down = |k: VIRTUAL_KEY| unsafe { GetKeyState(k.0 as i32) } < 0;
        let (ctrl, shift) = (down(VK_CONTROL), down(VK_SHIFT));
        match vk {
            VK_DOWN => self.step(1),
            VK_UP => self.step(-1),
            VK_NEXT => self.step(7),
            VK_PRIOR => self.step(-7),
            VK_TAB => self.toggle_pane(),
            VK_ESCAPE => self.escape(),
            VK_RETURN => self.run_task(match (self.pane.get(), ctrl, shift) {
                (Some(p), ..) => p,
                (_, true, _) => 1,
                (_, _, true) => 2,
                _ => 0,
            }),
            VK_LEFT if self.pane.get().is_some() => self.toggle_pane(),
            VK_RIGHT if self.pane.get().is_some() => {}
            VK_RIGHT if !shift && !ctrl && self.caret_at_end() => self.toggle_pane(),
            VK_BACK if self.scope.get().is_some() && self.query.borrow().is_empty() => self.enter_scope(None),
            _ => return false,
        }
        true
    }

    fn caret_at_end(&self) -> bool {
        let (mut a, mut b) = (0u32, 0u32);
        unsafe {
            SendMessageW(
                self.edit,
                EM_GETSEL,
                Some(WPARAM(&mut a as *mut _ as usize)),
                Some(LPARAM(&mut b as *mut _ as isize)),
            );
            a == b && b as i32 == GetWindowTextLengthW(self.edit)
        }
    }

    fn delete_word(&self) {
        let text: Vec<u16> = self.query.borrow().encode_utf16().collect();
        let mut end = 0u32;
        unsafe {
            SendMessageW(self.edit, EM_GETSEL, None, Some(LPARAM(&mut end as *mut _ as isize)));
            let mut i = (end as usize).min(text.len());
            while i > 0 && text[i - 1] == 32 {
                i -= 1;
            }
            while i > 0 && text[i - 1] != 32 {
                i -= 1;
            }
            SendMessageW(self.edit, EM_SETSEL, Some(WPARAM(i)), Some(LPARAM(end as isize)));
            SendMessageW(self.edit, EM_REPLACESEL, Some(WPARAM(1)), Some(LPARAM(w!("").as_ptr() as isize)));
        }
    }

    fn with_state<T>(&self, highlight: Option<Rect>, f: impl FnOnce(&State) -> T) -> T {
        let (items, query, flash, status) =
            (self.items.borrow(), self.query.borrow(), self.flash.borrow(), self.status.borrow());
        let names = self.scope_text();
        f(&State {
            theme: self.theme.get(),
            query: &query,
            ghost_text: None,
            placeholder: "",
            scope: names.map(|n| n.0),
            items: &items,
            selected: self.selected.get(),
            scroll: self.scroll.get(),
            highlight,
            pane: self.pane.get(),
            hover: self.hover.get(),
            confirming: self.confirming.get(),
            flash: flash.as_deref(),
            status: &status,
        })
    }

    fn hit(&self, l: LPARAM) -> Hit {
        let (x, y) = ((l.0 & 0xffff) as i16 as f32, ((l.0 >> 16) & 0xffff) as i16 as f32);
        let s = self.scale();
        self.with_state(None, |st| view::hit(&self.kit, st, x / s, y / s))
    }

    fn paint(&self) {
        unsafe {
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(self.hwnd, &mut ps);
            if self.draw(dc).is_err() {
                // Start over with a new target.
                *self.surface.borrow_mut() = None;
                self.redraw();
            }
            let _ = EndPaint(self.hwnd, &ps);
            if self.glide.get().is_some_and(|(_, t)| t.elapsed().as_secs_f32() * 1000.0 >= GLIDE_MS) {
                self.glide.set(None);
            }
            if self.glide.get().is_some() {
                let _ = DwmFlush();
                self.redraw();
            }
        }
    }

    fn draw(&self, dc: HDC) -> windows::core::Result<()> {
        let mut rc = RECT::default();
        unsafe { GetClientRect(self.hwnd, &mut rc)? };
        let size = (rc.right, rc.bottom);
        if size.0 <= 0 || size.1 <= 0 {
            return Ok(());
        }
        let mut surface = self.surface.borrow_mut();
        if surface.as_ref().is_none_or(|s| s.size != size) {
            *surface = Some(Surface::new(&self.kit, size)?);
        }
        let s = surface.as_ref().unwrap();
        let highlight = Some(self.highlight(&self.items.borrow()));
        unsafe { s.target.BindDC(s.dc, &rc)? };
        self.with_state(highlight, |state| {
            s.painter.frame(&self.kit, self.dpi.get().max(96) as f32, |c| view::draw(c, state))
        })?;
        unsafe { BitBlt(dc, 0, 0, size.0, size.1, Some(s.dc), 0, 0, SRCCOPY) }
    }

    fn timer(&self, id: usize) {
        match id {
            TIMER_TICK => self.tick(),
            TIMER_FLASH | TIMER_LAUNCH => self.hide(),
            // Never pull the palette away from someone using it.
            TIMER_UPDATE if !self.visible.get() => unsafe {
                let _ = KillTimer(Some(self.hwnd), TIMER_UPDATE);
                if update::hand_over() {
                    PostQuitMessage(0);
                }
            },
            TIMER_HOTKEY => {
                self.register_hotkeys();
                if self.owns_main_hotkey.get() {
                    tray::add(self.hwnd, &self.active_hotkey());
                }
            }
            TIMER_PASTE => {
                unsafe {
                    let _ = KillTimer(Some(self.hwnd), TIMER_PASTE);
                }
                paste();
            }
            _ => {}
        }
    }

    fn tray_menu(&self) {
        match tray::menu(self.hwnd) {
            Some(tray::Choice::Open) => self.show(),
            Some(tray::Choice::Settings) => shell::run_detached(|| {
                shell::execute(None, "notepad.exe", &format!("\"{}\"", config::path().display()));
            }),
            Some(tray::Choice::Autostart) => providers::system::toggle_autostart(),
            Some(tray::Choice::Quit) => unsafe { PostQuitMessage(0) },
            None => {}
        }
    }
}

fn paste() {
    let key = |vk: VIRTUAL_KEY, up: bool| INPUT_KEY(vk, up);
    let keys = [key(VK_CONTROL, false), key(VK_V, false), key(VK_V, true), key(VK_CONTROL, true)];
    unsafe { SendInput(&keys, size_of::<windows::Win32::UI::Input::KeyboardAndMouse::INPUT>() as i32) };
}

#[allow(non_snake_case)]
fn INPUT_KEY(vk: VIRTUAL_KEY, up: bool) -> windows::Win32::UI::Input::KeyboardAndMouse::INPUT {
    windows::Win32::UI::Input::KeyboardAndMouse::INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT { wVk: vk, dwFlags: if up { KEYEVENTF_KEYUP } else { Default::default() }, ..Default::default() },
        },
    }
}

unsafe extern "system" fn window_proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let handled = APP.with(|a| a.get().filter(|a| a.hwnd == hwnd).and_then(|a| on_message(a, msg, w, l)));
    handled.unwrap_or_else(|| unsafe { DefWindowProcW(hwnd, msg, w, l) })
}

fn on_message(a: &App, msg: u32, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
    match msg {
        WM_PAINT => a.paint(),
        WM_ERASEBKGND => return Some(LRESULT(1)),
        WM_COMMAND if (w.0 >> 16) as u32 == EN_CHANGE => a.text_changed(),
        WM_CTLCOLOREDIT => unsafe {
            let t = a.theme.get();
            let bgr = |c: u32| COLORREF((c & 255) << 16 | (c & 0xff00) | c >> 16);
            let dc = HDC(w.0 as _);
            SetTextColor(dc, bgr(t.input_text));
            SetBkColor(dc, bgr(t.input));
            SetDCBrushColor(dc, bgr(t.input));
            return Some(LRESULT(GetStockObject(DC_BRUSH).0 as isize));
        },
        WM_HOTKEY | WM_TOGGLE => a.toggle(),
        WM_ACTIVATE if w.0 & 0xffff == WA_INACTIVE as usize => a.hide(),
        WM_SETFOCUS => unsafe {
            let _ = SetFocus(Some(a.edit));
        },
        WM_CLOSE => a.hide(),
        WM_INVALIDATED => a.update(),
        WM_STALE => {
            if a.visible.get() && !a.launching.get() {
                a.engine.borrow().ask_again(&a.query.borrow(), a.scope.get());
            }
        }
        WM_ICON => a.redraw(),
        WM_LAUNCHED => {
            if a.launching.get() {
                a.hide();
            }
        }
        WM_BATCH => {
            let b = unsafe { Box::from_raw(l.0 as *mut Batch) };
            let fresh = a.engine.borrow_mut().accept(*b);
            if fresh {
                a.update();
            }
        }
        WM_TIMER => a.timer(w.0),
        WM_UPDATED => unsafe {
            SetTimer(Some(a.hwnd), TIMER_UPDATE, 1000, None);
        },
        WM_TRAY => match l.0 as u32 {
            WM_LBUTTONUP => a.toggle(),
            WM_RBUTTONUP => a.tray_menu(),
            _ => {}
        },
        WM_MOUSEMOVE => {
            let h = a.hit(l);
            if a.hover.replace(h) != h {
                a.redraw();
            }
            let mut t = TRACKMOUSEEVENT {
                cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: a.hwnd,
                dwHoverTime: 0,
            };
            unsafe {
                let _ = TrackMouseEvent(&mut t);
            }
        }
        // WM_MOUSELEAVE
        0x02A3 => {
            a.hover.set(Hit::Nothing);
            a.redraw();
        }
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => match a.hit(l) {
            Hit::Row(i) => {
                a.select(i);
                a.run_task(0);
            }
            Hit::Task(i) => {
                a.pane.set(Some(i));
                a.run_task(i);
            }
            Hit::Go => a.run_task(0),
            Hit::Nothing => {}
        },
        WM_RBUTTONDOWN => {
            if let Hit::Row(i) = a.hit(l) {
                a.select(i);
            }
        }
        WM_MOUSEWHEEL => {
            let notches = (w.0 >> 16) as i16 as f32 / 120.0;
            let max = view::max_scroll(&a.items.borrow());
            a.scroll.set((a.scroll.get() - notches * 96.0).clamp(0.0, max));
            a.redraw();
        }
        WM_SYSCOMMAND if w.0 & 0xfff0 == SC_KEYMENU as usize => {}
        WM_DISPLAYCHANGE => a.hide(),
        _ if msg == a.taskbar_created => tray::add(a.hwnd, &a.active_hotkey()),
        _ => return None,
    }
    Some(LRESULT(0))
}

unsafe extern "system" fn edit_proc(h: HWND, msg: u32, w: WPARAM, l: LPARAM, _: usize, _: usize) -> LRESULT {
    let used = APP.with(|a| {
        let Some(a) = a.get() else { return false };
        match msg {
            WM_KEYDOWN => a.key(VIRTUAL_KEY(w.0 as u16)),
            // These would only make the edit control beep.
            WM_CHAR if matches!(w.0, 9 | 10 | 13 | 27) => true,
            // Ctrl+Backspace
            WM_CHAR if w.0 == 0x7f => {
                a.delete_word();
                true
            }
            WM_CHAR if a.launching.get() => true,
            _ => false,
        }
    });
    if used { LRESULT(0) } else { unsafe { DefSubclassProc(h, msg, w, l) } }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hotkeys() {
        assert_eq!(parse_hotkey("alt+space"), Some((MOD_NOREPEAT | MOD_ALT, 0x20)));
        assert_eq!(parse_hotkey("Ctrl + Shift + F12"), Some((MOD_NOREPEAT | MOD_CONTROL | MOD_SHIFT, 0x7B)));
        assert_eq!(parse_hotkey("alt"), None);
        assert_eq!(parse_hotkey("alt+banana"), None);
    }
}
