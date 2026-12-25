use super::wide;
use windows::ApplicationModel::DataTransfer::{Clipboard, ClipboardHistoryItem, DataPackageView, StandardDataFormats};
use windows::Storage::Streams::IRandomAccessStream;
use windows::Win32::Foundation::{GlobalFree, HANDLE};
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::Memory::*;
use windows::Win32::System::Ole::CF_UNICODETEXT;
use windows::core::{Interface, Result};

pub fn copy(text: &str) -> bool {
    let data = wide(text);
    unsafe {
        // Another program may hold the clipboard for a moment.
        if !(0..10).any(|i| {
            OpenClipboard(None).is_ok() || {
                std::thread::sleep(std::time::Duration::from_millis(i * 2));
                false
            }
        }) {
            return false;
        }
        let ok = (|| {
            EmptyClipboard().ok()?;
            let mem = GlobalAlloc(GMEM_MOVEABLE, data.len() * 2).ok()?;
            let p = GlobalLock(mem) as *mut u16;
            if p.is_null() {
                let _ = GlobalFree(Some(mem));
                return None;
            }
            std::ptr::copy_nonoverlapping(data.as_ptr(), p, data.len());
            let _ = GlobalUnlock(mem);
            if SetClipboardData(CF_UNICODETEXT.0 as u32, Some(HANDLE(mem.0))).is_err() {
                let _ = GlobalFree(Some(mem));
                return None;
            }
            Some(())
        })()
        .is_some();
        let _ = CloseClipboard();
        ok
    }
}

#[derive(Clone)]
pub struct Clip {
    pub id: String,
    /// `None` for images and other non-text content.
    pub text: Option<String>,
    pub image: Option<Image>,
}

/// A copied picture. Like the history itself, it opens only while the palette has focus.
#[derive(Clone)]
pub struct Image(DataPackageView);

impl Image {
    pub fn open(&self) -> Result<IRandomAccessStream> {
        self.0.GetBitmapAsync()?.join()?.OpenReadAsync()?.join()?.cast()
    }
}

pub enum ClipHistory {
    Off,
    Items(Vec<Clip>),
}

fn items() -> Result<Vec<ClipboardHistoryItem>> {
    Ok(Clipboard::GetHistoryItemsAsync()?.join()?.Items()?.into_iter().collect())
}

/// The Win+V history. Windows only answers while the palette has focus.
pub fn history() -> ClipHistory {
    if !Clipboard::IsHistoryEnabled().unwrap_or(false) {
        return ClipHistory::Off;
    }
    let read = |i: ClipboardHistoryItem| -> Result<Clip> {
        let content = i.Content()?;
        let text = if content.Contains(&StandardDataFormats::Text()?)? {
            Some(content.GetTextAsync()?.join()?.to_string())
        } else {
            None
        };
        let image = content.Contains(&StandardDataFormats::Bitmap()?)?.then(|| Image(content));
        Ok(Clip { id: i.Id()?.to_string(), text, image })
    };
    ClipHistory::Items(items().unwrap_or_default().into_iter().filter_map(|i| read(i).ok()).collect())
}

/// Makes a history entry the current clipboard content again.
pub fn restore(id: &str) -> bool {
    items().is_ok_and(|v| {
        v.iter()
            .find(|i| i.Id().is_ok_and(|x| x == id))
            .is_some_and(|i| Clipboard::SetHistoryItemAsContent(i).is_ok())
    })
}
