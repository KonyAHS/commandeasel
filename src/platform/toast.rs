//! Alarms are scheduled with Windows itself, so they ring even if CommandEasel is closed.

use super::registry;
use windows::Data::Xml::Dom::XmlDocument;
use windows::Foundation::DateTime;
use windows::UI::Notifications::{ScheduledToastNotification, ToastNotification, ToastNotificationManager, ToastNotifier};
use windows::core::{HSTRING, Result};

#[cfg(not(test))]
const APP_ID: &str = "CommandEasel";
#[cfg(test)]
const APP_ID: &str = "CommandEasel.Test";
const GROUP: &str = "timer";

/// Windows silently drops scheduled toasts of an app it has never shown one for.
/// Until then `Setting` fails, and a toast without a popup is enough to be known.
fn introduce(n: &ToastNotifier) -> Result<()> {
    if n.Setting().is_ok() {
        return Ok(());
    }
    let doc = XmlDocument::new()?;
    doc.LoadXml(&HSTRING::from(
        r#"<toast><visual><binding template="ToastGeneric"><text>CommandEasel</text></binding></visual><audio silent="true"/></toast>"#,
    ))?;
    let toast = ToastNotification::CreateToastNotification(&doc)?;
    let tag = HSTRING::from("hello");
    toast.SetTag(&tag)?;
    toast.SetGroup(&tag)?;
    toast.SetSuppressPopup(true)?;
    n.Show(&toast)?;
    for _ in 0..50 {
        if n.Setting().is_ok() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    ToastNotificationManager::History()?.RemoveGroupedTagWithId(&tag, &tag, &HSTRING::from(APP_ID))?;
    n.Setting().map(|_| ())
}

#[derive(Clone, Debug)]
pub struct Alarm {
    pub tag: String,
    pub name: String,
    pub seconds: i64,
    /// Seconds since 1970.
    pub ends: i64,
}

fn notifier() -> Result<ToastNotifier> {
    let key = format!(r"Software\Classes\AppUserModelId\{APP_ID}");
    if !registry::has_value(&key, "DisplayName") {
        registry::write_string(&key, "DisplayName", "CommandEasel");
    }
    ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(APP_ID))
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

pub fn schedule(alarm: &Alarm, detail: &str) -> Result<()> {
    let xml = format!(
        r#"<toast scenario="alarm" launch="timer|{}"><visual><binding template="ToastGeneric"><text>Time's up!</text><text>{}</text><text placement="attribution">{}</text></binding></visual><actions><action content="Dismiss" arguments="dismiss" activationType="system"/></actions><audio src="ms-winsoundevent:Notification.Looping.Alarm" loop="true"/></toast>"#,
        alarm.seconds,
        escape(&alarm.name),
        escape(detail),
    );
    let doc = XmlDocument::new()?;
    doc.LoadXml(&HSTRING::from(xml))?;
    let at = DateTime { UniversalTime: (alarm.ends + 11_644_473_600) * 10_000_000 };
    let toast = ScheduledToastNotification::CreateScheduledToastNotification(&doc, at)?;
    toast.SetTag(&HSTRING::from(&alarm.tag))?;
    toast.SetGroup(&HSTRING::from(GROUP))?;
    let n = notifier()?;
    introduce(&n)?;
    n.AddToSchedule(&toast)
}

pub fn scheduled() -> Vec<Alarm> {
    let read = || -> Result<Vec<Alarm>> {
        let mut out = Vec::new();
        for t in notifier()?.GetScheduledToastNotifications()? {
            if t.Group()? != GROUP {
                continue;
            }
            let doc = t.Content()?;
            let launch = doc.DocumentElement()?.GetAttribute(&HSTRING::from("launch"))?.to_string();
            let texts = doc.GetElementsByTagName(&HSTRING::from("text"))?;
            out.push(Alarm {
                tag: t.Tag()?.to_string(),
                name: texts.Item(1)?.InnerText()?.to_string(),
                seconds: launch.split('|').nth(1).and_then(|s| s.parse().ok()).unwrap_or(0),
                ends: t.DeliveryTime()?.UniversalTime / 10_000_000 - 11_644_473_600,
            });
        }
        out.sort_by_key(|a| a.ends);
        Ok(out)
    };
    read().unwrap_or_default()
}

pub fn cancel(tag: &str) -> Result<()> {
    let n = notifier()?;
    for t in n.GetScheduledToastNotifications()? {
        if t.Tag()? == tag {
            n.RemoveFromSchedule(&t)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    /// Shows a real notification: `cargo test first_alarm -- --ignored`.
    #[test]
    #[ignore]
    fn first_alarm_of_a_new_install_is_delivered() {
        use super::*;
        let id = HSTRING::from(APP_ID);
        let ends = crate::core::history::now() as i64 + 5;
        let alarm = Alarm { tag: "test".into(), name: "test".into(), seconds: 5, ends };
        schedule(&alarm, "test").unwrap();
        std::thread::sleep(std::time::Duration::from_secs(7));
        let history = ToastNotificationManager::History().unwrap();
        let delivered: Vec<_> =
            history.GetHistoryWithId(&id).unwrap().into_iter().map(|t| t.Tag().unwrap().to_string()).collect();
        let _ = history.ClearWithId(&id);
        assert_eq!(delivered, ["test"]);
    }
}
