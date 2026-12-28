//! 屏幕正下方居中小型消息通知弹窗（方案一：迷你灵动胶囊）。
//!
//! 特点：
//! - 独立无焦点顶层分层窗口（`WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_LAYERED`）
//! - `WM_MOUSEACTIVATE` 返回 `MA_NOACTIVATE`，可悬停、可点击唤醒应用或点 `×` 关闭，但绝不抢占键盘焦点
//! - 严格适配 Kite 三套主题（Dark / Light / Bauhaus）与勿扰开关（`controls.dnd`）
//! - 内置公开 WinRT `UserNotificationListener` 后台增量监听线程，并统一承接托盘气泡与闪烁通知

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use windows::core::{Interface, PCWSTR};
use windows::UI::Notifications::Management::{
    UserNotificationListener, UserNotificationListenerAccessStatus,
};
use windows::UI::Notifications::NotificationKinds;
use windows::Win32::Foundation::{
    COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM,
};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT, D2D_POINT_2F, D2D_RECT_F,
    D2D_SIZE_U,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1Brush, ID2D1DCRenderTarget, ID2D1Factory,
    D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, D2D1_BITMAP_PROPERTIES, D2D1_ELLIPSE,
    D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_RENDER_TARGET_PROPERTIES,
    D2D1_RENDER_TARGET_TYPE_DEFAULT, D2D1_RENDER_TARGET_USAGE_NONE, D2D1_ROUNDED_RECT,
};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat, DWRITE_FACTORY_TYPE_SHARED,
    DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_BOLD,
    DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
    DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_METRICS,
    DWRITE_TRIMMING, DWRITE_TRIMMING_GRANULARITY_CHARACTER, DWRITE_WORD_WRAPPING_NO_WRAP,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, SelectObject, AC_SRC_ALPHA,
    AC_SRC_OVER, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, DIB_RGB_COLORS, HDC,
};
use windows::Win32::System::WinRT::{RoInitialize, RO_INIT_MULTITHREADED};
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::HiDpi::GetDpiForSystem;
use windows::Win32::UI::Input::KeyboardAndMouse::{TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, KillTimer, LoadCursorW, PostMessageW, RegisterClassW,
    SetCursor, SetTimer, SetWindowPos, ShowWindow, SystemParametersInfoW, UpdateLayeredWindow,
    HWND_TOPMOST, IDC_HAND, MA_NOACTIVATE, SPI_GETWORKAREA, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
    SWP_SHOWWINDOW, SW_HIDE, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, ULW_ALPHA, WM_LBUTTONUP,
    WM_MOUSEACTIVATE, WM_MOUSEMOVE, WM_TIMER, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

use crate::model::ThemeKind;
use crate::tray::{IconRgba, RunningAppIcon};

pub const WM_KITE_NOTIFY_INCOMING: u32 = 0x8000 + 9;
const TIMER_DISMISS_ID: usize = 901;

#[derive(Clone)]
pub struct IncomingNotification {
    /// 用于合并同进程未读数的稳定键（如 exe 小写或应用名小写）
    pub app_key: String,
    pub app_name: String,
    pub preview: String,
    pub pid: Option<u32>,
    pub icon: Option<IconRgba>,
    pub tray_app: Option<RunningAppIcon>,
}

struct ActiveToast {
    app_key: String,
    app_name: String,
    preview: String,
    unread_count: u32,
    icon: Option<IconRgba>,
    pid: Option<u32>,
    tray_app: Option<RunningAppIcon>,
}

struct ToastHost {
    hwnd: HWND,
    d2d: ID2D1Factory,
    dwrite: IDWriteFactory,
    fmt_name: IDWriteTextFormat,
    fmt_body: IDWriteTextFormat,
    fmt_badge: IDWriteTextFormat,
    theme: ThemeKind,
    active: Option<ActiveToast>,
    visible: bool,
    hovered: bool,
    close_hovered: bool,
    close_rect_px: RECT,
    scale: f32,
}

static DND_ENABLED: AtomicBool = AtomicBool::new(false);
static TOAST_ENABLED: AtomicBool = AtomicBool::new(true);
static INCOMING_QUEUE: OnceLock<Mutex<Vec<IncomingNotification>>> = OnceLock::new();
static FLASH_DEBOUNCE: OnceLock<Mutex<HashMap<String, Instant>>> = OnceLock::new();
static ON_CLICK_ACTIVATE: OnceLock<fn(Option<RunningAppIcon>, Option<u32>, String)> = OnceLock::new();

thread_local! {
    static HOST: RefCell<Option<ToastHost>> = const { RefCell::new(None) };
}

pub fn set_dnd(enabled: bool) {
    DND_ENABLED.store(enabled, Ordering::Relaxed);
    if enabled {
        unsafe { hide() };
    }
}

pub fn is_dnd() -> bool {
    DND_ENABLED.load(Ordering::Relaxed)
}

pub fn set_enabled(enabled: bool) {
    TOAST_ENABLED.store(enabled, Ordering::Relaxed);
    if !enabled {
        unsafe { hide() };
    }
}

pub fn is_enabled() -> bool {
    TOAST_ENABLED.load(Ordering::Relaxed)
}

pub fn set_theme(theme: ThemeKind) {
    HOST.with(|cell| {
        let mut guard = cell.borrow_mut();
        let Some(host) = guard.as_mut() else { return };
        if host.theme != theme {
            host.theme = theme;
            if host.visible {
                unsafe { render_current(host) };
            }
        }
    });
}

pub fn enqueue_notification(panel_hwnd_raw: isize, notif: IncomingNotification) {
    let q = INCOMING_QUEUE.get_or_init(|| Mutex::new(Vec::new()));
    if let Ok(mut guard) = q.lock() {
        guard.push(notif);
    }
    unsafe {
        let _ = PostMessageW(
            HWND(panel_hwnd_raw as *mut _),
            WM_KITE_NOTIFY_INCOMING,
            WPARAM(0),
            LPARAM(0),
        );
    }
}

pub fn drain_incoming() -> Vec<IncomingNotification> {
    let Some(q) = INCOMING_QUEUE.get() else {
        return Vec::new();
    };
    q.lock().map(|mut g| std::mem::take(&mut *g)).unwrap_or_default()
}

/// 同一进程的闪烁通知防抖（6 秒内不重复弹出）。
pub fn should_emit_flash_toast(app_key: &str) -> bool {
    let map = FLASH_DEBOUNCE.get_or_init(|| Mutex::new(HashMap::new()));
    let Ok(mut guard) = map.lock() else {
        return false;
    };
    let now = Instant::now();
    if let Some(prev) = guard.get(app_key) {
        if now.duration_since(*prev) < Duration::from_secs(6) {
            return false;
        }
    }
    guard.insert(app_key.to_string(), now);
    true
}

pub unsafe fn init(
    hinst: HINSTANCE,
    on_activate: fn(Option<RunningAppIcon>, Option<u32>, String),
) {
    let _ = ON_CLICK_ACTIVATE.set(on_activate);
    let class_name = crate::wide("KiteBottomNotifyCapsule");
    let wc = WNDCLASSW {
        lpfnWndProc: Some(toast_wnd_proc),
        hInstance: hinst,
        lpszClassName: PCWSTR(class_name.as_ptr()),
        ..Default::default()
    };
    let _ = RegisterClassW(&wc);

    let title = crate::wide("KiteNotify");
    let Ok(hwnd) = CreateWindowExW(
        WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_LAYERED,
        PCWSTR(class_name.as_ptr()),
        PCWSTR(title.as_ptr()),
        WS_POPUP,
        0,
        0,
        1,
        1,
        HWND::default(),
        None,
        hinst,
        None,
    ) else {
        crate::log("[notify_toast] CreateWindowExW failed");
        return;
    };

    let Ok(d2d) = D2D1CreateFactory::<ID2D1Factory>(D2D1_FACTORY_TYPE_SINGLE_THREADED, None) else {
        return;
    };
    let Ok(dwrite) = DWriteCreateFactory::<IDWriteFactory>(DWRITE_FACTORY_TYPE_SHARED) else {
        return;
    };
    let font_w = crate::wide("Microsoft YaHei UI");
    let locale_w = crate::wide("zh-CN");
    let Ok(fmt_name) = dwrite.CreateTextFormat(
        PCWSTR(font_w.as_ptr()),
        None,
        DWRITE_FONT_WEIGHT_SEMI_BOLD,
        DWRITE_FONT_STYLE_NORMAL,
        DWRITE_FONT_STRETCH_NORMAL,
        12.0,
        PCWSTR(locale_w.as_ptr()),
    ) else {
        return;
    };
    let Ok(fmt_body) = dwrite.CreateTextFormat(
        PCWSTR(font_w.as_ptr()),
        None,
        DWRITE_FONT_WEIGHT_NORMAL,
        DWRITE_FONT_STYLE_NORMAL,
        DWRITE_FONT_STRETCH_NORMAL,
        12.0,
        PCWSTR(locale_w.as_ptr()),
    ) else {
        return;
    };
    let Ok(fmt_badge) = dwrite.CreateTextFormat(
        PCWSTR(font_w.as_ptr()),
        None,
        DWRITE_FONT_WEIGHT_BOLD,
        DWRITE_FONT_STYLE_NORMAL,
        DWRITE_FONT_STRETCH_NORMAL,
        10.0,
        PCWSTR(locale_w.as_ptr()),
    ) else {
        return;
    };

    let _ = fmt_name.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_LEADING);
    let _ = fmt_name.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
    let _ = fmt_name.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);

    let _ = fmt_body.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_LEADING);
    let _ = fmt_body.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
    let _ = fmt_body.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
    let trimming = DWRITE_TRIMMING {
        granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
        delimiter: 0,
        delimiterCount: 0,
    };
    if let Ok(ellipsis) = dwrite.CreateEllipsisTrimmingSign(&fmt_body) {
        let _ = fmt_body.SetTrimming(&trimming, &ellipsis);
    }

    let _ = fmt_badge.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER);
    let _ = fmt_badge.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);

    HOST.with(|cell| {
        *cell.borrow_mut() = Some(ToastHost {
            hwnd,
            d2d,
            dwrite,
            fmt_name,
            fmt_body,
            fmt_badge,
            theme: ThemeKind::Dark,
            active: None,
            visible: false,
            hovered: false,
            close_hovered: false,
            close_rect_px: RECT::default(),
            scale: 1.0,
        });
    });
}

/// 启动后台 WinRT `UserNotificationListener` 增量监听线程。
pub fn start_system_toast_listener(panel_hwnd_raw: isize) {
    std::thread::spawn(move || {
        unsafe {
            let _ = RoInitialize(RO_INIT_MULTITHREADED);
        }
        let Ok(listener) = UserNotificationListener::Current() else {
            crate::log("[notify_toast] UserNotificationListener unavailable");
            return;
        };
        let access = listener.RequestAccessAsync().and_then(|op| op.get());
        if access != Ok(UserNotificationListenerAccessStatus::Allowed) {
            crate::log(&format!(
                "[notify_toast] UserNotificationListener access={access:?}"
            ));
            return;
        }
        crate::log("[notify_toast] UserNotificationListener started");

        let mut seen_ids: HashSet<u32> = HashSet::new();
        let mut initialized = false;

        loop {
            if let Ok(op) = listener.GetNotificationsAsync(NotificationKinds::Toast) {
                if let Ok(list) = op.get() {
                    let mut current_ids = HashSet::with_capacity(list.Size().unwrap_or(0) as usize);
                    for notif in list {
                        let Ok(id) = notif.Id() else { continue };
                        current_ids.insert(id);
                        if !initialized {
                            seen_ids.insert(id);
                            continue;
                        }
                        if !seen_ids.insert(id) {
                            continue;
                        }
                        let app_name = notif
                            .AppInfo()
                            .ok()
                            .and_then(|ai| ai.DisplayInfo().ok())
                            .and_then(|di| di.DisplayName().ok())
                            .map(|s| s.to_string().trim().to_string())
                            .filter(|s| !s.is_empty())
                            .unwrap_or_else(|| "系统通知".to_string());

                        let mut lines = Vec::new();
                        if let Ok(inner) = notif.Notification() {
                            if let Ok(visual) = inner.Visual() {
                                if let Ok(bindings) = visual.Bindings() {
                                    if let Ok(first) = bindings.GetAt(0) {
                                        if let Ok(texts) = first.GetTextElements() {
                                            for t in texts {
                                                if let Ok(s) = t.Text() {
                                                    let clean = s.to_string().replace(['\r', '\n'], " ");
                                                    let clean = clean.trim().to_string();
                                                    if !clean.is_empty() {
                                                        lines.push(clean);
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }

                        let preview = if lines.is_empty() {
                            "收到新通知".to_string()
                        } else {
                            lines.join(" · ")
                        };
                        let app_key = app_name.to_lowercase();
                        enqueue_notification(
                            panel_hwnd_raw,
                            IncomingNotification {
                                app_key,
                                app_name,
                                preview,
                                pid: None,
                                icon: None,
                                tray_app: None,
                            },
                        );
                    }
                    // 清理已消失的旧 ID 避免集合无限增长
                    seen_ids.retain(|id| current_ids.contains(id));
                    initialized = true;
                }
            }
            std::thread::sleep(Duration::from_millis(1500));
        }
    });
}

pub unsafe fn present(notif: IncomingNotification) {
    if !is_enabled() || is_dnd() {
        return;
    }
    HOST.with(|cell| {
        let mut guard = cell.borrow_mut();
        let Some(host) = guard.as_mut() else { return };

        let unread = match &host.active {
            Some(prev) if host.visible && prev.app_key == notif.app_key => {
                prev.unread_count.saturating_add(1)
            }
            _ => 1,
        };
        host.active = Some(ActiveToast {
            app_key: notif.app_key,
            app_name: notif.app_name,
            preview: notif.preview,
            unread_count: unread,
            icon: notif.icon,
            pid: notif.pid,
            tray_app: notif.tray_app,
        });
        host.hovered = false;
        host.close_hovered = false;
        render_current(host);
        let _ = SetTimer(host.hwnd, TIMER_DISMISS_ID, 4000, None);
    });
}

pub unsafe fn hide() {
    HOST.with(|cell| {
        let mut guard = cell.borrow_mut();
        let Some(host) = guard.as_mut() else { return };
        let _ = KillTimer(host.hwnd, TIMER_DISMISS_ID);
        if host.visible {
            let _ = ShowWindow(host.hwnd, SW_HIDE);
            host.visible = false;
        }
        host.active = None;
        host.hovered = false;
        host.close_hovered = false;
    });
}

unsafe extern "system" fn toast_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_TIMER => {
            if wparam.0 == TIMER_DISMISS_ID {
                hide();
            }
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let mut tme = TRACKMOUSEEVENT {
                cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: hwnd,
                dwHoverTime: 0,
            };
            let _ = TrackMouseEvent(&mut tme);
            if let Ok(cur) = LoadCursorW(None, IDC_HAND) {
                SetCursor(cur);
            }
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            HOST.with(|cell| {
                let mut guard = cell.borrow_mut();
                let Some(host) = guard.as_mut() else { return };
                let _ = KillTimer(host.hwnd, TIMER_DISMISS_ID);
                let in_close = x >= host.close_rect_px.left
                    && x <= host.close_rect_px.right
                    && y >= host.close_rect_px.top
                    && y <= host.close_rect_px.bottom;
                if !host.hovered || host.close_hovered != in_close {
                    host.hovered = true;
                    host.close_hovered = in_close;
                    render_current(host);
                }
            });
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            HOST.with(|cell| {
                let mut guard = cell.borrow_mut();
                let Some(host) = guard.as_mut() else { return };
                if host.hovered || host.close_hovered {
                    host.hovered = false;
                    host.close_hovered = false;
                    render_current(host);
                }
                if host.visible {
                    let _ = SetTimer(host.hwnd, TIMER_DISMISS_ID, 1800, None);
                }
            });
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let action = HOST.with(|cell| {
                let guard = cell.borrow();
                let host = guard.as_ref()?;
                let in_close = host.hovered
                    && x >= host.close_rect_px.left
                    && x <= host.close_rect_px.right
                    && y >= host.close_rect_px.top
                    && y <= host.close_rect_px.bottom;
                if in_close {
                    return Some(None);
                }
                let act = host.active.as_ref()?;
                Some(Some((
                    act.tray_app.clone(),
                    act.pid,
                    act.app_name.clone(),
                )))
            });
            hide();
            if let Some(Some((tray_app, pid, app_name))) = action {
                if let Some(cb) = ON_CLICK_ACTIVATE.get() {
                    cb(tray_app, pid, app_name);
                }
            }
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

fn rgb_f(hex: u32, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: ((hex >> 16) & 0xFF) as f32 / 255.0,
        g: ((hex >> 8) & 0xFF) as f32 / 255.0,
        b: (hex & 0xFF) as f32 / 255.0,
        a,
    }
}

unsafe fn measure_single_line(
    dwrite: &IDWriteFactory,
    fmt: &IDWriteTextFormat,
    text: &str,
    max_w: f32,
) -> f32 {
    let w: Vec<u16> = text.encode_utf16().collect();
    if w.is_empty() {
        return 0.0;
    }
    let Ok(layout) = dwrite.CreateTextLayout(&w, fmt, max_w, 32.0) else {
        return 0.0;
    };
    let mut m = DWRITE_TEXT_METRICS::default();
    if layout.GetMetrics(&mut m).is_ok() {
        m.widthIncludingTrailingWhitespace.ceil()
    } else {
        0.0
    }
}

unsafe fn render_current(host: &mut ToastHost) {
    let Some(act) = &host.active else { return };
    let dpi = (GetDpiForSystem().max(96)) as f32;
    let scale = (dpi / 96.0).clamp(1.0, 3.0);
    host.scale = scale;

    const CAP_H: f32 = 38.0;
    const MARGIN: f32 = 4.0;
    const MIN_W: f32 = 228.0;
    const MAX_W: f32 = 360.0;

    let name_w = measure_single_line(&host.dwrite, &host.fmt_name, &act.app_name, 110.0).min(110.0);
    let body_text = format!("·  {}", act.preview);
    let body_natural_w = measure_single_line(&host.dwrite, &host.fmt_body, &body_text, 220.0);

    let badge_text = if act.unread_count > 99 {
        "99+".to_string()
    } else {
        act.unread_count.to_string()
    };
    let badge_w = if act.unread_count > 9 { 24.0 } else { 18.0 };
    let close_w = if host.hovered { 24.0 } else { 0.0 };

    // 左 padding(8) + icon(22) + gap(8) + name + gap(6) + body + gap(8) + badge + close + 右 padding(8)
    let fixed_w = 8.0 + 22.0 + 8.0 + name_w + 6.0 + 8.0 + badge_w + close_w + 8.0;
    let cap_w = (fixed_w + body_natural_w).clamp(MIN_W, MAX_W);

    let total_w_px = ((cap_w + MARGIN * 2.0) * scale).ceil() as i32;
    let total_h_px = ((CAP_H + MARGIN * 2.0) * scale).ceil() as i32;
    if total_w_px <= 0 || total_h_px <= 0 {
        return;
    }

    let mem_dc = CreateCompatibleDC(HDC::default());
    if mem_dc.is_invalid() {
        return;
    }
    let bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: total_w_px,
            biHeight: -total_h_px,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };

    let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
    let Ok(hbmp) = CreateDIBSection(mem_dc, &bmi, DIB_RGB_COLORS, &mut bits, None, 0) else {
        let _ = DeleteDC(mem_dc);
        return;
    };
    if bits.is_null() {
        let _ = DeleteObject(hbmp);
        let _ = DeleteDC(mem_dc);
        return;
    }
    std::ptr::write_bytes(bits as *mut u8, 0, (total_w_px * total_h_px * 4) as usize);
    let old_obj = SelectObject(mem_dc, hbmp);

    let props = D2D1_RENDER_TARGET_PROPERTIES {
        r#type: D2D1_RENDER_TARGET_TYPE_DEFAULT,
        pixelFormat: D2D1_PIXEL_FORMAT {
            format: DXGI_FORMAT_B8G8R8A8_UNORM,
            alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
        },
        dpiX: dpi,
        dpiY: dpi,
        usage: D2D1_RENDER_TARGET_USAGE_NONE,
        ..Default::default()
    };

    let close_x_dip = MARGIN + cap_w - 8.0 - 20.0;
    let close_y_dip = MARGIN + (CAP_H - 20.0) * 0.5;
    host.close_rect_px = RECT {
        left: (close_x_dip * scale).floor() as i32,
        top: (close_y_dip * scale).floor() as i32,
        right: ((close_x_dip + 20.0) * scale).ceil() as i32,
        bottom: ((close_y_dip + 20.0) * scale).ceil() as i32,
    };

    let rendered = (|| -> bool {
        let Ok(rt): Result<ID2D1DCRenderTarget, _> = host.d2d.CreateDCRenderTarget(&props) else {
            return false;
        };
        let bind_rc = RECT {
            left: 0,
            top: 0,
            right: total_w_px,
            bottom: total_h_px,
        };
        if rt.BindDC(mem_dc, &bind_rc).is_err() {
            return false;
        }

        let (bg, bd, text_p, text_s, badge_bg, border_w) = match host.theme {
            ThemeKind::Dark => (
                rgb_f(0x111723, 0.96),
                rgb_f(0xFFFFFF, 0.22),
                rgb_f(0xF3F6FC, 1.0),
                rgb_f(0xA6B3C7, 1.0),
                rgb_f(0xEF4444, 1.0),
                1.0,
            ),
            ThemeKind::Light => (
                rgb_f(0xFFFFFF, 0.97),
                rgb_f(0xCBD5E1, 1.0),
                rgb_f(0x181C24, 1.0),
                rgb_f(0x526074, 1.0),
                rgb_f(0xEF4444, 1.0),
                1.0,
            ),
            ThemeKind::Bauhaus => (
                rgb_f(0xF6F3EC, 1.0),
                rgb_f(0x18181B, 1.0),
                rgb_f(0x18181B, 1.0),
                rgb_f(0x52525B, 1.0),
                rgb_f(0xD9381E, 1.0),
                1.5,
            ),
        };

        let cap_rc = D2D_RECT_F {
            left: MARGIN,
            top: MARGIN,
            right: MARGIN + cap_w,
            bottom: MARGIN + CAP_H,
        };
        let cap_rr = D2D1_ROUNDED_RECT {
            rect: cap_rc,
            radiusX: CAP_H * 0.5,
            radiusY: CAP_H * 0.5,
        };

        rt.BeginDraw();
        rt.Clear(Some(&D2D1_COLOR_F {
            r: 0.0,
            g: 0.0,
            b: 0.0,
            a: 0.0,
        }));

        if let Ok(b) = rt.CreateSolidColorBrush(&bg, None) {
            rt.FillRoundedRectangle(&cap_rr, &b.cast::<ID2D1Brush>().unwrap());
        }
        if let Ok(b) = rt.CreateSolidColorBrush(&bd, None) {
            rt.DrawRoundedRectangle(&cap_rr, &b.cast::<ID2D1Brush>().unwrap(), border_w, None);
        }

        // 1. 左侧 22x22 应用图标
        let icon_x = cap_rc.left + 8.0;
        let icon_y = cap_rc.top + (CAP_H - 22.0) * 0.5;
        let mut drew_icon = false;
        if let Some(icon) = &act.icon {
            let bmp_props = D2D1_BITMAP_PROPERTIES {
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0,
                dpiY: 96.0,
            };
            if let Ok(bmp) = rt.CreateBitmap(
                D2D_SIZE_U {
                    width: icon.width,
                    height: icon.height,
                },
                Some(icon.premul_bgra.as_ptr() as *const _),
                icon.width * 4,
                &bmp_props,
            ) {
                let dst = D2D_RECT_F {
                    left: icon_x,
                    top: icon_y,
                    right: icon_x + 22.0,
                    bottom: icon_y + 22.0,
                };
                rt.DrawBitmap(
                    &bmp,
                    Some(&dst),
                    1.0,
                    D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                    None,
                );
                drew_icon = true;
            }
        }
        if !drew_icon {
            if let Ok(b) = rt.CreateSolidColorBrush(&rgb_f(0x3B82F6, 1.0), None) {
                rt.FillEllipse(
                    &D2D1_ELLIPSE {
                        point: D2D_POINT_2F {
                            x: icon_x + 11.0,
                            y: icon_y + 11.0,
                        },
                        radiusX: 11.0,
                        radiusY: 11.0,
                    },
                    &b.cast::<ID2D1Brush>().unwrap(),
                );
            }
            let ch = act
                .app_name
                .chars()
                .next()
                .unwrap_or('N')
                .to_uppercase()
                .to_string();
            let ch_w: Vec<u16> = ch.encode_utf16().collect();
            if let Ok(fg) = rt.CreateSolidColorBrush(&rgb_f(0xFFFFFF, 1.0), None) {
                let r = D2D_RECT_F {
                    left: icon_x,
                    top: icon_y,
                    right: icon_x + 22.0,
                    bottom: icon_y + 22.0,
                };
                rt.DrawText(
                    &ch_w,
                    &host.fmt_badge,
                    &r,
                    &fg.cast::<ID2D1Brush>().unwrap(),
                    Default::default(),
                    Default::default(),
                );
            }
        }

        // 2. 应用名 + 单行摘要
        let name_left = icon_x + 22.0 + 8.0;
        let name_rc = D2D_RECT_F {
            left: name_left,
            top: cap_rc.top,
            right: name_left + name_w + 2.0,
            bottom: cap_rc.bottom,
        };
        if let Ok(fg) = rt.CreateSolidColorBrush(&text_p, None) {
            let nw: Vec<u16> = act.app_name.encode_utf16().collect();
            rt.DrawText(
                &nw,
                &host.fmt_name,
                &name_rc,
                &fg.cast::<ID2D1Brush>().unwrap(),
                Default::default(),
                Default::default(),
            );
        }

        let badge_right = if host.hovered {
            close_x_dip - 6.0
        } else {
            cap_rc.right - 8.0
        };
        let badge_left = badge_right - badge_w;
        let body_left = name_left + name_w + 5.0;
        let body_right = (badge_left - 8.0).max(body_left + 12.0);
        let body_rc = D2D_RECT_F {
            left: body_left,
            top: cap_rc.top,
            right: body_right,
            bottom: cap_rc.bottom,
        };
        if let Ok(fg) = rt.CreateSolidColorBrush(&text_s, None) {
            let bw: Vec<u16> = body_text.encode_utf16().collect();
            rt.DrawText(
                &bw,
                &host.fmt_body,
                &body_rc,
                &fg.cast::<ID2D1Brush>().unwrap(),
                Default::default(),
                Default::default(),
            );
        }

        // 3. 未读数量红点角标
        let badge_rc = D2D_RECT_F {
            left: badge_left,
            top: cap_rc.top + (CAP_H - 18.0) * 0.5,
            right: badge_right,
            bottom: cap_rc.top + (CAP_H + 18.0) * 0.5,
        };
        if let Ok(b) = rt.CreateSolidColorBrush(&badge_bg, None) {
            rt.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: badge_rc,
                    radiusX: 9.0,
                    radiusY: 9.0,
                },
                &b.cast::<ID2D1Brush>().unwrap(),
            );
        }
        if let Ok(fg) = rt.CreateSolidColorBrush(&rgb_f(0xFFFFFF, 1.0), None) {
            let tw: Vec<u16> = badge_text.encode_utf16().collect();
            rt.DrawText(
                &tw,
                &host.fmt_badge,
                &badge_rc,
                &fg.cast::<ID2D1Brush>().unwrap(),
                Default::default(),
                Default::default(),
            );
        }

        // 4. 悬停时显现右侧 × 关闭按钮
        if host.hovered {
            let crc = D2D_RECT_F {
                left: close_x_dip,
                top: close_y_dip,
                right: close_x_dip + 20.0,
                bottom: close_y_dip + 20.0,
            };
            if host.close_hovered {
                if let Ok(b) = rt.CreateSolidColorBrush(&bd, None) {
                    rt.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: crc,
                            radiusX: 10.0,
                            radiusY: 10.0,
                        },
                        &b.cast::<ID2D1Brush>().unwrap(),
                    );
                }
            }
            if let Ok(fg) = rt.CreateSolidColorBrush(&text_p, None) {
                let xw: Vec<u16> = "×".encode_utf16().collect();
                rt.DrawText(
                    &xw,
                    &host.fmt_name,
                    &crc,
                    &fg.cast::<ID2D1Brush>().unwrap(),
                    Default::default(),
                    Default::default(),
                );
            }
        }

        rt.EndDraw(None, None).is_ok()
    })();

    if rendered {
        let mut wa = RECT::default();
        let _ = SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            Some(&mut wa as *mut RECT as *mut _),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        );
        let work_w = (wa.right - wa.left).max(800);
        let x = wa.left + (work_w - total_w_px) / 2;
        let y = wa.bottom - total_h_px - (10.0 * scale).round() as i32;
        let dst = POINT { x, y };
        let sz = SIZE {
            cx: total_w_px,
            cy: total_h_px,
        };
        let src = POINT { x: 0, y: 0 };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        if UpdateLayeredWindow(
            host.hwnd,
            HDC::default(),
            Some(&dst),
            Some(&sz),
            mem_dc,
            Some(&src),
            COLORREF(0),
            Some(&blend),
            ULW_ALPHA,
        )
        .is_ok()
        {
            let _ = SetWindowPos(
                host.hwnd,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
            host.visible = true;
        }
    }

    SelectObject(mem_dc, old_obj);
    let _ = DeleteObject(hbmp);
    let _ = DeleteDC(mem_dc);
}
