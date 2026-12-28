//! Win11 透明代理 `Shell_TrayWnd` 模块（独立专用线程）
//!
//! 原理：在独立线程创建类名同样为 `Shell_TrayWnd` 的隐藏置顶代理窗口，截获第三方 App 的
//! `Shell_NotifyIconW(WM_COPYDATA)`，先原样转发给 Explorer 真窗口以保持原生托盘状态完整，
//! 同时旁路解析完整 `(hWnd, uID, uCallbackMessage, uVersion, hIcon, szTip, guidItem)`。

use std::collections::{HashMap, HashSet};
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::sync::atomic::{AtomicIsize, AtomicU32, Ordering};
use std::sync::{Mutex, OnceLock};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::HBRUSH;
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::UI::Shell::{
    NIF_GUID, NIF_ICON, NIF_MESSAGE, NIF_SHOWTIP, NIF_STATE, NIF_TIP, NIM_ADD, NIM_DELETE,
    NIM_MODIFY, NIM_SETVERSION, NIS_HIDDEN,
};
use windows::Win32::UI::WindowsAndMessaging::{
    ChangeWindowMessageFilterEx, CopyIcon, CreateWindowExW, DestroyIcon, DestroyWindow,
    DispatchMessageW, EnumWindows, FindWindowW, GetClassNameW, GetMessageW, GetWindowRect,
    GetWindowThreadProcessId, InSendMessageEx, IsWindow, PostMessageW, PostQuitMessage,
    RegisterClassW, RegisterWindowMessageW, SendMessageTimeoutW, SetTimer, SetWindowPos,
    TranslateMessage, HICON, HMENU, HWND_TOPMOST, ISMEX_SEND, MSG, MSGFLT_ALLOW, SMTO_ABORTIFHUNG,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, WM_CLOSE, WM_COPYDATA, WM_DESTROY, WM_TIMER, WM_USER,
    WNDCLASSW, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

use crate::tray::{hicon_to_premul_bgra, process_exe_path, IconRgba};

/// 通知 UI 主窗口托盘状态已更新（WM_APP + 4）
pub const WM_KITE_TRAY_UPDATED: u32 = 0x8000 + 4;

const SHELLTRAY_SIGNATURE: u32 = 0x34753423;
const TIMER_KEEPALIVE_ID: usize = 1;
const TIMER_GC_ID: usize = 2;

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum TrayKey {
    Guid(u128),
    HwndId(isize, u32),
}

#[derive(Clone)]
pub struct LiveTrayItem {
    pub hwnd: isize,
    pub uid: u32,
    pub guid: Option<u128>,
    pub callback_msg: u32,
    pub version: u32,
    pub icon: Option<IconRgba>,
    pub tip: String,
    pub hidden: bool,
    pub show_tip: bool,
    pub pid: u32,
    pub exe_path: String,
    /// 近期图标脉冲：(时间, 内容指纹)。用于区分「双图标交替闪烁」与「状态图连续换帧」
    pub icon_change_pulses: Vec<(Instant, u64)>,
    pub is_flashing: bool,
    pub last_update: Instant,
}

/// 廉价图标指纹：区分是否视觉上换了图标（同内容重复上报不计脉冲）
fn icon_fingerprint(icon: &IconRgba) -> u64 {
    let mut h = 0xcbf29ce484222325u64;
    h ^= icon.width as u64;
    h = h.wrapping_mul(0x100000001b3);
    h ^= icon.height as u64;
    h = h.wrapping_mul(0x100000001b3);
    h ^= icon.premul_bgra.len() as u64;
    h = h.wrapping_mul(0x100000001b3);
    // 抽样像素，避免每帧全量扫描
    let step = (icon.premul_bgra.len() / 64).max(1);
    for b in icon.premul_bgra.iter().step_by(step) {
        h ^= *b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

/// 记录一次图标脉冲；仅「两个图标来回切换」视为通知闪烁，持续换新帧（如 Argus CPU 图）不算
fn note_icon_pulse(item: &mut LiveTrayItem, fp: u64, now: Instant) {
    const WINDOW: Duration = Duration::from_millis(2000);
    item.icon_change_pulses
        .retain(|(t, _)| now.duration_since(*t) < WINDOW);
    if item.icon_change_pulses.last().map(|(_, f)| *f) == Some(fp) {
        return;
    }
    item.icon_change_pulses.push((now, fp));
    if item.icon_change_pulses.len() >= 3 {
        let mut uniques: Vec<u64> = item.icon_change_pulses.iter().map(|(_, f)| *f).collect();
        uniques.sort_unstable();
        uniques.dedup();
        if uniques.len() == 2 {
            item.is_flashing = true;
        }
    }
}

fn decay_icon_flash(item: &mut LiveTrayItem, now: Instant) {
    const WINDOW: Duration = Duration::from_millis(2500);
    item.icon_change_pulses
        .retain(|(t, _)| now.duration_since(*t) < WINDOW);
    if item.is_flashing && item.icon_change_pulses.len() < 3 {
        item.is_flashing = false;
    }
}

static REAL_TRAY: AtomicIsize = AtomicIsize::new(0);
static PROXY_TRAY: AtomicIsize = AtomicIsize::new(0);
static UI_PANEL_HWND: AtomicIsize = AtomicIsize::new(0);
static WM_TASKBARCREATED: AtomicU32 = AtomicU32::new(0);

static TRAY_STORE: OnceLock<Mutex<HashMap<TrayKey, LiveTrayItem>>> = OnceLock::new();
static RESYNC_PENDING: OnceLock<Mutex<HashMap<isize, Instant>>> = OnceLock::new();
static PROXY_THREAD: OnceLock<Mutex<Option<JoinHandle<()>>>> = OnceLock::new();

fn store() -> &'static Mutex<HashMap<TrayKey, LiveTrayItem>> {
    TRAY_STORE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn resync_pending() -> &'static Mutex<HashMap<isize, Instant>> {
    RESYNC_PENDING.get_or_init(|| Mutex::new(HashMap::new()))
}

fn wide(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
}

/// 枚举并缓存 Explorer 真正的 `Shell_TrayWnd` 句柄（排除本进程）
pub fn find_real_shell_tray_hwnd() -> Option<HWND> {
    struct FindCtx {
        self_pid: u32,
        found: Option<HWND>,
    }
    unsafe extern "system" fn enum_proc(
        hwnd: HWND,
        lparam: LPARAM,
    ) -> windows::Win32::Foundation::BOOL {
        let ctx = &mut *(lparam.0 as *mut FindCtx);
        let mut cls = [0u16; 64];
        let len = GetClassNameW(hwnd, &mut cls);
        if len > 0 && String::from_utf16_lossy(&cls[..len as usize]) == "Shell_TrayWnd" {
            let mut pid = 0u32;
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            if pid != 0 && pid != ctx.self_pid {
                ctx.found = Some(hwnd);
                return false.into();
            }
        }
        true.into()
    }

    let mut ctx = FindCtx {
        self_pid: unsafe { GetCurrentProcessId() },
        found: None,
    };
    unsafe {
        let _ = EnumWindows(Some(enum_proc), LPARAM(&mut ctx as *mut _ as isize));
    }
    ctx.found
}

fn read_u32_le(buf: &[u8], off: usize) -> Option<u32> {
    let slice = buf.get(off..off + 4)?;
    Some(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

fn read_u128_le(buf: &[u8], off: usize) -> Option<u128> {
    let slice = buf.get(off..off + 16)?;
    let mut arr = [0u8; 16];
    arr.copy_from_slice(slice);
    Some(u128::from_le_bytes(arr))
}

fn read_utf16_str(buf: &[u8], off: usize, max_bytes: usize) -> String {
    let end = (off + max_bytes).min(buf.len());
    if end <= off + 1 {
        return String::new();
    }
    let slice = &buf[off..end];
    let mut words = Vec::with_capacity(slice.len() / 2);
    for chunk in slice.chunks_exact(2) {
        let w = u16::from_le_bytes([chunk[0], chunk[1]]);
        if w == 0 {
            break;
        }
        words.push(w);
    }
    String::from_utf16_lossy(&words).trim().to_string()
}

/// 标记处于补注册窗口期的目标窗口句柄（最近 2 秒内若 Explorer 对 NIM_ADD 返回 0 则转为 NIM_MODIFY）
fn mark_resync_hwnd(hwnd: isize) {
    if let Ok(mut g) = resync_pending().lock() {
        let now = Instant::now();
        g.retain(|_, ts| now.duration_since(*ts) < Duration::from_secs(3));
        g.insert(hwnd, now);
    }
}

fn consume_resync_window(hwnd: isize) -> bool {
    if let Ok(g) = resync_pending().lock() {
        if let Some(ts) = g.get(&hwnd) {
            if ts.elapsed() < Duration::from_secs(2) {
                return true;
            }
        }
    }
    false
}

/// 对属于指定 PID 集合的顶层窗口（含隐藏顶层窗口）定向投递 `TaskbarCreated`
pub fn trigger_targeted_resync(target_pids: &HashSet<u32>) -> usize {
    if target_pids.is_empty() {
        return 0;
    }
    let msg = WM_TASKBARCREATED.load(Ordering::Relaxed);
    if msg == 0 {
        return 0;
    }

    struct ResyncCtx<'a> {
        pids: &'a HashSet<u32>,
        targets: Vec<HWND>,
    }
    unsafe extern "system" fn enum_proc(
        hwnd: HWND,
        lparam: LPARAM,
    ) -> windows::Win32::Foundation::BOOL {
        let ctx = &mut *(lparam.0 as *mut ResyncCtx<'_>);
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid != 0 && ctx.pids.contains(&pid) {
            ctx.targets.push(hwnd);
        }
        true.into()
    }

    let mut ctx = ResyncCtx {
        pids: target_pids,
        targets: Vec::new(),
    };
    unsafe {
        let _ = EnumWindows(Some(enum_proc), LPARAM(&mut ctx as *mut _ as isize));
        for h in &ctx.targets {
            mark_resync_hwnd(h.0 as isize);
            let _ = PostMessageW(*h, msg, WPARAM(0), LPARAM(0));
        }
    }
    ctx.targets.len()
}

/// 解析并合并 `SHELLTRAYDATA` 到实时 `TrayStore`
unsafe fn process_tray_payload(payload: &[u8]) {
    if payload.len() < 32 {
        return;
    }
    let Some(sig) = read_u32_le(payload, 0) else {
        return;
    };
    if sig != SHELLTRAY_SIGNATURE {
        return;
    }
    let Some(dw_msg) = read_u32_le(payload, 4) else {
        return;
    };
    let cb_size = read_u32_le(payload, 8).unwrap_or(0);
    let raw_hwnd = read_u32_le(payload, 12).unwrap_or(0) as i32 as isize;
    let uid = read_u32_le(payload, 16).unwrap_or(0);
    let flags = read_u32_le(payload, 20).unwrap_or(0);
    let callback_msg = read_u32_le(payload, 24).unwrap_or(0);
    let raw_hicon = read_u32_le(payload, 28).unwrap_or(0) as i32 as isize;

    if raw_hwnd == 0 {
        return;
    }

    // 按 payload 长度及 cbSize 安全读取可选字段
    let tip_max_bytes = if cb_size >= 488 { 256 } else { 128 };
    let tip = if (flags & NIF_TIP.0) != 0 && payload.len() > 32 {
        read_utf16_str(payload, 32, tip_max_bytes)
    } else {
        String::new()
    };
    let state = read_u32_le(payload, 288).unwrap_or(0);
    let state_mask = read_u32_le(payload, 292).unwrap_or(0);
    // NIF_INFO (0x10): szInfo (offset 296, 512 bytes) 与 szInfoTitle (offset 812, 128 bytes)
    let (info_title, info_body) = if (flags & 0x10) != 0 && payload.len() >= 808 {
        let body = read_utf16_str(payload, 296, 512);
        let title = if payload.len() >= 940 {
            read_utf16_str(payload, 812, 128)
        } else {
            String::new()
        };
        (title, body)
    } else {
        (String::new(), String::new())
    };
    let version = read_u32_le(payload, 808).unwrap_or(0);
    let guid = if (flags & NIF_GUID.0) != 0 {
        read_u128_le(payload, 944).filter(|&g| g != 0)
    } else {
        None
    };

    // 优先尝试按 GUID 匹配，再按 (hWnd, uID) 匹配（兼容部分 APP 只在 ADD 时带 GUID、MODIFY 时不带 GUID 的情形）
    let mut pid = 0u32;
    GetWindowThreadProcessId(HWND(raw_hwnd as *mut _), Some(&mut pid));
    if pid == 0 || pid == GetCurrentProcessId() {
        return;
    }

    let hwnd_id_key = TrayKey::HwndId(raw_hwnd, uid);
    let primary_key = match guid {
        Some(g) => TrayKey::Guid(g),
        None => hwnd_id_key,
    };

    if dw_msg == NIM_DELETE.0 {
        let mut removed = false;
        if let Ok(mut map) = store().lock() {
            if map.remove(&primary_key).is_some() {
                removed = true;
            }
            if let Some(g) = guid {
                if map.remove(&TrayKey::HwndId(raw_hwnd, uid)).is_some() {
                    removed = true;
                }
                let _ = g;
            }
            // 若未带 GUID 删除，检查是否曾用 GUID 作为主 key 存储
            let matching_key = map
                .iter()
                .find(|(_, v)| v.hwnd == raw_hwnd && v.uid == uid)
                .map(|(k, _)| *k);
            if let Some(mk) = matching_key {
                map.remove(&mk);
                removed = true;
            }
        }
        if removed {
            notify_ui_updated();
        }
        return;
    }

    // 仅在消息携带 NIF_ICON 且存在 hIcon 时在 SendMessage 返回前同步提取像素
    let extracted_icon = if (flags & NIF_ICON.0) != 0 && raw_hicon != 0 {
        if let Ok(copied) = CopyIcon(HICON(raw_hicon as *mut _)) {
            let rgba = hicon_to_premul_bgra(copied);
            let _ = DestroyIcon(copied);
            rgba
        } else {
            None
        }
    } else {
        None
    };

    let exe_path = process_exe_path(pid).unwrap_or_default();
    let now = Instant::now();

    let mut is_new_add = false;
    let mut logged_cb = 0u32;
    let mut logged_ver = 0u32;
    let mut logged_tip = String::new();
    let mut notif_candidate: Option<crate::notify_toast::IncomingNotification> = None;

    if let Ok(mut map) = store().lock() {
        // 先查找是否已存在对应项（先按 primary_key，再按 hwnd+uid）
        let existing_key = if map.contains_key(&primary_key) {
            Some(primary_key)
        } else {
            map.iter()
                .find(|(_, v)| v.hwnd == raw_hwnd && v.uid == uid)
                .map(|(k, _)| *k)
        };

        let target_key = existing_key.unwrap_or(primary_key);
        let item = map.entry(target_key).or_insert_with(|| {
            is_new_add = true;
            LiveTrayItem {
                hwnd: raw_hwnd,
                uid,
                guid,
                callback_msg: 0,
                version: 0,
                icon: None,
                tip: String::new(),
                hidden: false,
                show_tip: false,
                pid,
                exe_path: exe_path.clone(),
                icon_change_pulses: Vec::new(),
                is_flashing: false,
                last_update: now,
            }
        });

        item.hwnd = raw_hwnd;
        item.uid = uid;
        if guid.is_some() {
            item.guid = guid;
        }
        if !exe_path.is_empty() {
            item.exe_path = exe_path;
        }
        item.pid = pid;
        item.last_update = now;

        if dw_msg == NIM_SETVERSION.0 {
            item.version = version;
        }
        if (flags & NIF_MESSAGE.0) != 0 && callback_msg != 0 {
            item.callback_msg = callback_msg;
        }
        if (flags & NIF_TIP.0) != 0 && !tip.is_empty() {
            item.tip = tip;
        }
        if (flags & NIF_STATE.0) != 0 {
            if (state_mask & NIS_HIDDEN.0) != 0 {
                item.hidden = (state & NIS_HIDDEN.0) != 0;
            }
        }
        if (flags & NIF_SHOWTIP.0) != 0 {
            item.show_tip = true;
        }
        let was_flashing = item.is_flashing;
        if let Some(ic) = extracted_icon {
            let fp = icon_fingerprint(&ic);
            item.icon = Some(ic);
            note_icon_pulse(item, fp, now);
        } else if (flags & NIF_ICON.0) != 0 && raw_hicon == 0 {
            // 部分软件通过传空 hIcon 再传正常 hIcon 来做闪烁帧
            note_icon_pulse(item, 0, now);
        }

        // 超过窗口期无「双图标交替」脉冲则自然退出闪烁（不受 tip 刷新拖累）
        decay_icon_flash(item, now);

        let friendly_name = {
            let first_line = item.tip.lines().next().unwrap_or("").trim();
            if !first_line.is_empty() {
                first_line.to_string()
            } else {
                std::path::Path::new(&item.exe_path)
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("后台应用")
                    .to_string()
            }
        };
        let app_key = if !item.exe_path.is_empty() {
            item.exe_path.to_lowercase()
        } else {
            friendly_name.to_lowercase()
        };

        if !info_body.is_empty() || !info_title.is_empty() {
            let preview = match (info_title.is_empty(), info_body.is_empty()) {
                (false, false) => format!("{info_title} · {info_body}"),
                (false, true) => info_title.clone(),
                (true, false) => info_body.clone(),
                (true, true) => String::new(),
            };
            if !preview.is_empty() {
                notif_candidate = Some(crate::notify_toast::IncomingNotification {
                    app_key,
                    app_name: friendly_name,
                    preview,
                    pid: Some(pid),
                    icon: item.icon.clone(),
                    tray_app: None,
                });
            }
        } else if !was_flashing
            && item.is_flashing
            && crate::notify_toast::should_emit_flash_toast(&app_key)
        {
            notif_candidate = Some(crate::notify_toast::IncomingNotification {
                app_key,
                app_name: friendly_name,
                preview: "收到新消息".to_string(),
                pid: Some(pid),
                icon: item.icon.clone(),
                tray_app: None,
            });
        }

        logged_cb = item.callback_msg;
        logged_ver = item.version;
        logged_tip = item.tip.clone();
    }

    if let Some(notif) = notif_candidate {
        let panel = UI_PANEL_HWND.load(Ordering::Relaxed);
        if panel != 0 {
            crate::notify_toast::enqueue_notification(panel, notif);
        }
    }

    if is_new_add || dw_msg == NIM_SETVERSION.0 {
        crate::log(&format!(
            "[tray-proxy] {} hwnd=0x{:X} uid={} cb=0x{:X} ver={} tip='{}'",
            if dw_msg == NIM_SETVERSION.0 {
                "NIM_SETVERSION"
            } else {
                "NIM_ADD"
            },
            raw_hwnd,
            uid,
            logged_cb,
            logged_ver,
            logged_tip
        ));
    }

    notify_ui_updated();
}

fn notify_ui_updated() {
    let ui_raw = UI_PANEL_HWND.load(Ordering::Relaxed);
    if ui_raw != 0 {
        unsafe {
            let _ = PostMessageW(
                HWND(ui_raw as *mut _),
                WM_KITE_TRAY_UPDATED,
                WPARAM(0),
                LPARAM(0),
            );
        }
    }
}

pub fn clear_item_flashing(hwnd: isize, uid: u32) {
    if let Ok(mut map) = store().lock() {
        for item in map.values_mut() {
            if item.hwnd == hwnd && (uid == 0 || item.uid == uid) {
                item.is_flashing = false;
                item.icon_change_pulses.clear();
            }
        }
    }
}

pub fn is_item_flashing(hwnd: isize, uid: u32) -> bool {
    let Ok(map) = store().lock() else {
        return false;
    };
    map.values()
        .any(|item| item.hwnd == hwnd && item.uid == uid && item.is_flashing)
}

pub fn snapshot_items() -> Vec<LiveTrayItem> {
    let Ok(map) = store().lock() else {
        return Vec::new();
    };
    map.values().cloned().collect()
}

unsafe fn sync_proxy_geometry(proxy: HWND, real: HWND) {
    if real.0.is_null() || !IsWindow(real).as_bool() {
        return;
    }
    let mut rc = RECT::default();
    if GetWindowRect(real, &mut rc).is_ok() {
        let w = (rc.right - rc.left).max(1);
        let h = (rc.bottom - rc.top).max(1);
        let _ = SetWindowPos(
            proxy,
            HWND_TOPMOST,
            rc.left,
            rc.top,
            w,
            h,
            SWP_NOACTIVATE,
        );
    }
}

unsafe extern "system" fn proxy_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let real_raw = REAL_TRAY.load(Ordering::Relaxed);
    let real = HWND(real_raw as *mut _);

    if msg == WM_COPYDATA {
        let mut res: usize = 0;
        let cds = &*(lparam.0 as *const COPYDATASTRUCT);

        // 先将消息原样转发给 Explorer 真窗口
        if !real.0.is_null() && IsWindow(real).as_bool() {
            let _ = SendMessageTimeoutW(
                real,
                msg,
                wparam,
                lparam,
                SMTO_ABORTIFHUNG,
                4000,
                Some(&mut res),
            );
        }

        if cds.dwData == 1 && !cds.lpData.is_null() && cds.cbData >= 32 {
            let len = (cds.cbData as usize).min(2048);
            let mut local_buf = vec![0u8; len];
            std::ptr::copy_nonoverlapping(cds.lpData as *const u8, local_buf.as_mut_ptr(), len);

            let dw_msg = read_u32_le(&local_buf, 4).unwrap_or(u32::MAX);
            let nid_hwnd = read_u32_le(&local_buf, 12).unwrap_or(0) as i32 as isize;

            // 补注册窗口期内若 Explorer 对 NIM_ADD 返回 0，转为 NIM_MODIFY 更新 Explorer 并给 App 返回 TRUE
            if dw_msg == NIM_ADD.0 && res == 0 && consume_resync_window(nid_hwnd) {
                local_buf[4..8].copy_from_slice(&NIM_MODIFY.0.to_le_bytes());
                let mod_cds = COPYDATASTRUCT {
                    dwData: cds.dwData,
                    cbData: len as u32,
                    lpData: local_buf.as_mut_ptr() as *mut _,
                };
                if !real.0.is_null() && IsWindow(real).as_bool() {
                    let mut mod_res = 0usize;
                    let _ = SendMessageTimeoutW(
                        real,
                        WM_COPYDATA,
                        wparam,
                        LPARAM(&mod_cds as *const _ as isize),
                        SMTO_ABORTIFHUNG,
                        2000,
                        Some(&mut mod_res),
                    );
                }
                // 还原 dw_msg 为 NIM_ADD 再入库
                local_buf[4..8].copy_from_slice(&NIM_ADD.0.to_le_bytes());
                res = 1;
            }

            process_tray_payload(&local_buf);
        }

        return LRESULT(res as isize);
    }

    let tb_msg = WM_TASKBARCREATED.load(Ordering::Relaxed);
    if tb_msg != 0 && msg == tb_msg {
        if let Some(new_real) = find_real_shell_tray_hwnd() {
            REAL_TRAY.store(new_real.0 as isize, Ordering::SeqCst);
            sync_proxy_geometry(hwnd, new_real);
        }
        std::thread::spawn(|| {
            std::thread::sleep(Duration::from_millis(300));
            let _ = crate::tray::resync_hidden_tray_apps();
        });
        return LRESULT(0);
    }

    match msg {
        WM_TIMER => {
            if wparam.0 == TIMER_KEEPALIVE_ID {
                let w_cls = wide("Shell_TrayWnd");
                let top_found = FindWindowW(PCWSTR(w_cls.as_ptr()), PCWSTR::null())
                    .unwrap_or_default();
                if top_found != hwnd {
                    let _ = SetWindowPos(
                        hwnd,
                        HWND_TOPMOST,
                        0,
                        0,
                        0,
                        0,
                        SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE,
                    );
                }
                if !real.0.is_null() {
                    sync_proxy_geometry(hwnd, real);
                }
            } else if wparam.0 == TIMER_GC_ID {
                let mut changed = false;
                if let Ok(mut map) = store().lock() {
                    let now = Instant::now();
                    let before = map.len();
                    map.retain(|_, v| IsWindow(HWND(v.hwnd as *mut _)).as_bool());
                    for item in map.values_mut() {
                        if !item.is_flashing {
                            continue;
                        }
                        // 以图标脉冲为准：tip/状态刷新会刷新 last_update，不能用来判定闪烁结束
                        let last_pulse = item
                            .icon_change_pulses
                            .last()
                            .map(|(t, _)| *t)
                            .unwrap_or(item.last_update);
                        if now.duration_since(last_pulse) > Duration::from_secs(3) {
                            item.is_flashing = false;
                            item.icon_change_pulses.clear();
                            changed = true;
                        }
                    }
                    if map.len() != before {
                        changed = true;
                    }
                }
                if changed {
                    notify_ui_updated();
                }
            }
            LRESULT(0)
        }
        WM_CLOSE => {
            let _ = DestroyWindow(hwnd);
            LRESULT(0)
        }
        WM_DESTROY => {
            PROXY_TRAY.store(0, Ordering::SeqCst);
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => {
            if msg >= WM_USER && !real.0.is_null() && IsWindow(real).as_bool() {
                if (InSendMessageEx(None) & ISMEX_SEND) != 0 {
                    let mut r = 0usize;
                    let _ = SendMessageTimeoutW(
                        real,
                        msg,
                        wparam,
                        lparam,
                        SMTO_ABORTIFHUNG,
                        2000,
                        Some(&mut r),
                    );
                    return LRESULT(r as isize);
                } else {
                    let _ = PostMessageW(real, msg, wparam, lparam);
                    return LRESULT(0);
                }
            }
            windows::Win32::UI::WindowsAndMessaging::DefWindowProcW(hwnd, msg, wparam, lparam)
        }
    }
}

/// 启动透明代理 `Shell_TrayWnd` 专用线程
pub fn start_proxy(ui_panel_hwnd: isize) {
    UI_PANEL_HWND.store(ui_panel_hwnd, Ordering::SeqCst);

    if let Some(real) = find_real_shell_tray_hwnd() {
        REAL_TRAY.store(real.0 as isize, Ordering::SeqCst);
        crate::log(&format!(
            "[tray-proxy] real Shell_TrayWnd cached=0x{:X}",
            real.0 as isize
        ));
    }

    let handle = std::thread::Builder::new()
        .name("kite-tray-proxy".to_string())
        .spawn(|| unsafe {
            let Ok(hinst) = GetModuleHandleW(PCWSTR::null()) else {
                crate::log("[tray-proxy] GetModuleHandleW failed");
                return;
            };
            let hinst_f = windows::Win32::Foundation::HINSTANCE(hinst.0);
            let cls = wide("Shell_TrayWnd");

            let wc = WNDCLASSW {
                lpfnWndProc: Some(proxy_wndproc),
                hInstance: hinst_f,
                hbrBackground: HBRUSH::default(),
                lpszClassName: PCWSTR(cls.as_ptr()),
                ..Default::default()
            };
            if RegisterClassW(&wc) == 0 {
                crate::log("[tray-proxy] RegisterClassW(Shell_TrayWnd) failed");
                return;
            }

            let mut init_rc = RECT {
                left: 0,
                top: 0,
                right: 1,
                bottom: 1,
            };
            let real = HWND(REAL_TRAY.load(Ordering::Relaxed) as *mut _);
            if !real.0.is_null() {
                let _ = GetWindowRect(real, &mut init_rc);
            }

            let Ok(proxy) = CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
                PCWSTR(cls.as_ptr()),
                PCWSTR::null(),
                WS_POPUP,
                init_rc.left,
                init_rc.top,
                (init_rc.right - init_rc.left).max(1),
                (init_rc.bottom - init_rc.top).max(1),
                HWND::default(),
                HMENU::default(),
                hinst_f,
                None,
            ) else {
                crate::log("[tray-proxy] CreateWindowExW failed");
                return;
            };

            PROXY_TRAY.store(proxy.0 as isize, Ordering::SeqCst);
            let _ = ChangeWindowMessageFilterEx(proxy, WM_COPYDATA, MSGFLT_ALLOW, None);
            let _ = SetWindowPos(
                proxy,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE,
            );

            let tb_msg = RegisterWindowMessageW(PCWSTR(wide("TaskbarCreated").as_ptr()));
            WM_TASKBARCREATED.store(tb_msg, Ordering::SeqCst);

            let _ = SetTimer(proxy, TIMER_KEEPALIVE_ID, 1000, None);
            let _ = SetTimer(proxy, TIMER_GC_ID, 5000, None);

            let top = FindWindowW(PCWSTR(cls.as_ptr()), PCWSTR::null()).unwrap_or_default();
            crate::log(&format!(
                "[tray-proxy] proxy=0x{:X} FindWindow(Shell_TrayWnd)=0x{:X}",
                proxy.0 as isize, top.0 as isize
            ));

            let mut msg = MSG::default();
            while GetMessageW(&mut msg, HWND::default(), 0, 0).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        });

    if let Ok(h) = handle {
        let cell = PROXY_THREAD.get_or_init(|| Mutex::new(None));
        if let Ok(mut g) = cell.lock() {
            *g = Some(h);
        }
    }
}

/// 优雅关闭代理窗口并等待代理线程退出，确保 `FindWindow("Shell_TrayWnd")` 立即回归 Explorer
pub fn stop_proxy() {
    let raw = PROXY_TRAY.load(Ordering::SeqCst);
    if raw != 0 {
        unsafe {
            let _ = PostMessageW(HWND(raw as *mut _), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
    }
    if let Some(cell) = PROXY_THREAD.get() {
        if let Ok(mut g) = cell.lock() {
            if let Some(h) = g.take() {
                let _ = h.join();
            }
        }
    }
    let w_cls = wide("Shell_TrayWnd");
    let after = unsafe { FindWindowW(PCWSTR(w_cls.as_ptr()), PCWSTR::null()) }.unwrap_or_default();
    crate::log(&format!(
        "[tray-proxy] stopped, FindWindow(Shell_TrayWnd)=0x{:X}",
        after.0 as isize
    ));
}
