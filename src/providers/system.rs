use crate::core::config;
use crate::core::item::{Icon, Item, Outcome, Task, Tone, rank};
use crate::core::matcher::{Hay, Needle};
use crate::core::provider::{Provider, Query};
use crate::platform::{self, registry, shell, update};
use std::sync::OnceLock;
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Power::SetSuspendState;
use windows::Win32::System::Shutdown::LockWorkStation;
use windows::Win32::UI::Shell::{SHERB_NOCONFIRMATION, SHEmptyRecycleBinW};
use windows::Win32::UI::WindowsAndMessaging::{PostQuitMessage, WM_SYSCOMMAND};
use windows::core::PCWSTR;

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";

struct Command {
    key: &'static str,
    title: &'static str,
    subtitle: &'static str,
    keywords: &'static str,
    glyph: char,
    tone: Tone,
    task: fn() -> Task,
}

fn shutdown(args: &'static str) -> impl Fn() + Send + Sync {
    move || {
        shell::execute(None, "shutdown.exe", args);
    }
}

#[rustfmt::skip]
const COMMANDS: &[Command] = &[
    Command { key: "shutdown", title: "Shut down", subtitle: "Turn off this PC", keywords: "shutdown|power off|turn off", glyph: '\u{e7e8}', tone: Tone::Red,
        task: || Task::detached("Shut down", "shut down", '\u{e7e8}', shutdown("/s /hybrid /t 0")).confirmed() },
    Command { key: "restart", title: "Restart", subtitle: "Restart this PC", keywords: "reboot", glyph: '\u{e777}', tone: Tone::Red,
        task: || Task::detached("Restart", "restart", '\u{e777}', shutdown("/r /t 0")).confirmed() },
    Command { key: "firmware", title: "Restart to UEFI firmware", subtitle: "Open BIOS settings on the next start", keywords: "bios|uefi|firmware", glyph: '\u{e950}', tone: Tone::Red,
        task: || Task::detached("Restart to firmware", "restart", '\u{e950}', || { shell::execute(Some("runas"), "shutdown.exe", "/r /fw /t 0"); }).confirmed() },
    Command { key: "signout", title: "Sign out", subtitle: "Close all programs and sign out", keywords: "log off|logout|log out", glyph: '\u{f3b1}', tone: Tone::Red,
        task: || Task::detached("Sign out", "sign out", '\u{f3b1}', shutdown("/l")).confirmed() },
    Command { key: "sleep", title: "Sleep", subtitle: "Put this PC to sleep", keywords: "suspend|standby", glyph: '\u{e708}', tone: Tone::Blue,
        task: || Task::detached("Sleep", "sleep", '\u{e708}', || unsafe { SetSuspendState(false, false, false); }) },
    Command { key: "hibernate", title: "Hibernate", subtitle: "Save everything to disk and power off", keywords: "", glyph: '\u{e708}', tone: Tone::Blue,
        task: || Task::detached("Hibernate", "hibernate", '\u{e708}', || unsafe { SetSuspendState(true, false, false); }).confirmed() },
    Command { key: "lock", title: "Lock", subtitle: "Lock this PC", keywords: "lock screen now", glyph: '\u{e72e}', tone: Tone::Blue,
        task: || Task::detached("Lock", "lock", '\u{e72e}', || unsafe { let _ = LockWorkStation(); }) },
    Command { key: "screenoff", title: "Turn off display", subtitle: "Screens wake on the next input", keywords: "monitor off|screen off|display off", glyph: '\u{e7f4}', tone: Tone::Blue,
        task: || Task::detached("Turn off", "turn off", '\u{e7f4}', || {
            // Give the Enter key time to come back up, or it wakes the screen again.
            std::thread::sleep(std::time::Duration::from_millis(600));
            crate::platform::post(WM_SYSCOMMAND, 0xF170, 2);
        }) },
    Command { key: "recycle", title: "Empty Recycle Bin", subtitle: "Permanently delete everything in it", keywords: "trash|bin|clear recycle bin", glyph: '\u{e74d}', tone: Tone::Green,
        task: || Task::detached("Empty Recycle Bin", "empty", '\u{e74d}', || unsafe {
            let _ = SHEmptyRecycleBinW(Some(HWND::default()), PCWSTR::null(), SHERB_NOCONFIRMATION);
        }).confirmed() },
    Command { key: "explorer", title: "Restart Explorer", subtitle: "Fixes a stuck taskbar or desktop", keywords: "restart taskbar|explorer", glyph: '\u{ec50}', tone: Tone::Orange,
        task: || Task::detached("Restart Explorer", "restart", '\u{ec50}', || {
            shell::execute(None, "cmd.exe", "/c taskkill /f /im explorer.exe & start explorer.exe");
        }).confirmed() },
    Command { key: "config", title: "CommandEasel settings", subtitle: "Edit config.toml: hotkey, theme, updates, home currency and time zone", keywords: "commandeasel|palette settings|config|preferences", glyph: '\u{e713}', tone: Tone::Green,
        task: || Task::detached("Edit settings", "edit", '\u{e70f}', || {
            shell::execute(None, "notepad.exe", &format!("\"{}\"", config::path().display()));
        }) },
    Command { key: "update", title: "Update CommandEasel", subtitle: "", keywords: "check for updates|version|about|commandeasel", glyph: '\u{e895}', tone: Tone::Green,
        task: || Task::inline("Check now", "check", '\u{e895}', || { platform::spawn("update-now", update::check); Outcome::Refresh }) },
    Command { key: "autostart", title: "Start CommandEasel with Windows", subtitle: "", keywords: "autostart|startup commandeasel|commandeasel", glyph: '\u{e7e8}', tone: Tone::Green,
        task: || {
            let on = starts_with_windows();
            Task::inline(if on { "Turn off" } else { "Turn on" }, if on { "turn off" } else { "turn on" }, '\u{e7e8}', || { toggle_autostart(); Outcome::Refresh })
        } },
    Command { key: "quit", title: "Quit CommandEasel", subtitle: "Until you start it again", keywords: "exit commandeasel|close commandeasel|commandeasel", glyph: '\u{e711}', tone: Tone::Slate,
        task: || Task::inline("Quit", "quit", '\u{e711}', || { unsafe { PostQuitMessage(0) }; Outcome::Hide }) },
];

pub fn starts_with_windows() -> bool {
    registry::has_value(RUN_KEY, "CommandEasel")
}

pub fn toggle_autostart() {
    if starts_with_windows() {
        registry::delete_value(RUN_KEY, "CommandEasel");
    } else if let Ok(exe) = std::env::current_exe() {
        registry::write_string(RUN_KEY, "CommandEasel", &format!("\"{}\" --background", exe.display()));
    }
}

#[derive(Default)]
pub struct System {
    keys: OnceLock<Vec<(Hay, Vec<Hay>)>>,
}

impl Command {
    fn item(&self) -> Item {
        let subtitle = match self.key {
            "autostart" if starts_with_windows() => "On. Press Enter to turn it off".into(),
            "autostart" => "Off. Press Enter to turn it on".into(),
            "update" => update::status(),
            _ => self.subtitle.to_string(),
        };
        Item::new(format!("system:{}", self.key), self.title, "Command", Icon::Glyph(self.glyph, self.tone))
            .subtitle(subtitle)
            .task((self.task)())
    }
}

impl Provider for System {
    fn id(&self) -> &'static str {
        "system"
    }
    fn query(&self, q: &Query, out: &mut Vec<Item>) {
        if q.is_empty() {
            return;
        }
        let keys = self.keys.get_or_init(|| {
            COMMANDS.iter().map(|c| (Hay::new(c.title), c.keywords.split('|').map(Hay::new).collect())).collect()
        });
        let needle = Needle::new(&q.text);
        out.extend(COMMANDS.iter().zip(keys).filter_map(|(c, (title, keywords))| {
            Some(c.item().score(needle.score_keyed(title, keywords)? + rank::SYSTEM))
        }));
    }
    fn resolve(&self, id: &str) -> Option<Item> {
        let key = id.strip_prefix("system:")?;
        COMMANDS.iter().find(|c| c.key == key).map(Command::item)
    }
}
