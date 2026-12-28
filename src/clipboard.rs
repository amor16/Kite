//! Win32 剪贴板历史监听与写入（仅使用公开剪贴板接口，不侵入其他进程）

use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

use windows::Win32::Foundation::{HANDLE, HGLOBAL, HWND};
use windows::Win32::System::DataExchange::{
    AddClipboardFormatListener, CloseClipboard, EmptyClipboard, GetClipboardData, OpenClipboard,
    RemoveClipboardFormatListener, SetClipboardData,
};
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};

const CF_UNICODETEXT: u32 = 13;
const MAX_ITEMS: usize = 30;
const MAX_TEXT_LEN: usize = 2000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClipboardEntry {
    pub id: u64,
    pub text: String,
    pub timestamp_ms: u64,
}

static HISTORY: OnceLock<Mutex<Vec<ClipboardEntry>>> = OnceLock::new();
static NEXT_ID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

fn history_lock() -> &'static Mutex<Vec<ClipboardEntry>> {
    HISTORY.get_or_init(|| Mutex::new(Vec::new()))
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// 注册主面板窗口为公开剪贴板监听者，并尝试抓取启动时已有的文本内容。
pub unsafe fn install(hwnd: HWND) {
    let ok = AddClipboardFormatListener(hwnd).is_ok();
    crate::log(&format!("[clipboard] AddClipboardFormatListener={ok}"));
    capture_current(hwnd);
}

pub unsafe fn uninstall(hwnd: HWND) {
    let _ = RemoveClipboardFormatListener(hwnd);
}

/// 响应 `WM_CLIPBOARDUPDATE` 读取最新纯文本并去重。返回是否有新增条目。
pub unsafe fn on_clipboard_update(hwnd: HWND) -> bool {
    capture_current(hwnd)
}

unsafe fn capture_current(hwnd: HWND) -> bool {
    let Some(raw) = read_unicode_text(hwnd) else {
        return false;
    };
    let text = normalize_text(&raw);
    if text.is_empty() {
        return false;
    }

    let mut guard = match history_lock().lock() {
        Ok(g) => g,
        Err(_) => return false,
    };
    if guard.first().is_some_and(|e| e.text == text) {
        return false;
    }
    guard.retain(|e| e.text != text);
    let id = NEXT_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    guard.insert(
        0,
        ClipboardEntry {
            id,
            text,
            timestamp_ms: now_ms(),
        },
    );
    if guard.len() > MAX_ITEMS {
        guard.truncate(MAX_ITEMS);
    }
    true
}

fn normalize_text(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let mut out = String::with_capacity(trimmed.len().min(MAX_TEXT_LEN));
    for (idx, ch) in trimmed.chars().enumerate() {
        if idx >= MAX_TEXT_LEN {
            out.push('…');
            break;
        }
        out.push(ch);
    }
    out
}

unsafe fn read_unicode_text(hwnd: HWND) -> Option<String> {
    if OpenClipboard(hwnd).is_err() {
        return None;
    }
    let result = (|| {
        let handle = GetClipboardData(CF_UNICODETEXT).ok()?;
        let hmem = HGLOBAL(handle.0);
        let ptr = GlobalLock(hmem) as *const u16;
        if ptr.is_null() {
            return None;
        }
        let mut len = 0usize;
        while len < 16384 && *ptr.add(len) != 0 {
            len += 1;
        }
        let slice = std::slice::from_raw_parts(ptr, len);
        let text = String::from_utf16_lossy(slice);
        let _ = GlobalUnlock(hmem);
        Some(text)
    })();
    let _ = CloseClipboard();
    result
}

/// 将指定文本写回系统剪贴板，供前端点击历史记录一键复制。
pub unsafe fn set_clipboard_text(hwnd: HWND, text: &str) -> bool {
    let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    let byte_len = wide.len() * std::mem::size_of::<u16>();
    let Ok(hmem) = GlobalAlloc(GMEM_MOVEABLE, byte_len) else {
        return false;
    };
    let ptr = GlobalLock(hmem) as *mut u16;
    if ptr.is_null() {
        return false;
    }
    std::ptr::copy_nonoverlapping(wide.as_ptr(), ptr, wide.len());
    let _ = GlobalUnlock(hmem);

    if OpenClipboard(hwnd).is_err() {
        return false;
    }
    let _ = EmptyClipboard();
    let ok = SetClipboardData(CF_UNICODETEXT, HANDLE(hmem.0)).is_ok();
    let _ = CloseClipboard();
    ok
}

pub fn snapshot() -> Vec<ClipboardEntry> {
    history_lock()
        .lock()
        .map(|g| g.clone())
        .unwrap_or_default()
}
