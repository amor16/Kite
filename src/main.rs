#![windows_subsystem = "windows"]

//! Kite — 非侵入式常驻桌面快跳板（Win+S 测试模式）
//!
//! 特点：
//! - 纯用户态独立进程（不注入 explorer.exe，退出即完整还原系统原生热键）
//! - Win11 DWM Acrylic 半透明磨砂 + Direct2D/DirectWrite 渲染，极低内存占用
//! - 双悬浮窗体架构（TopBar + MainPanel），支持中文 IME 候选窗精准跟随

mod hook;
mod layout;
mod model;
mod render;
mod tray;
mod tray_proxy;

use std::cell::RefCell;
use std::ffi::OsStr;
use std::fs::OpenOptions;
use std::io::Write;
use std::os::windows::ffi::OsStrExt;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Instant;

use windows::core::PCWSTR;
use windows::Win32::Foundation::{
    CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, ERROR_SUCCESS, HWND, LPARAM, LRESULT, POINT,
    RECT, WPARAM,
};
use windows::Win32::Graphics::Dwm::{
    DwmExtendFrameIntoClientArea, DwmSetWindowAttribute, DWMWA_SYSTEMBACKDROP_TYPE,
    DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMSBT_TRANSIENTWINDOW,
    DWMWCP_ROUND,
};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, EndPaint, GetMonitorInfoW, InvalidateRect, MonitorFromPoint, HBRUSH, HMONITOR,
    MONITORINFO, MONITOR_DEFAULTTONEAREST, PAINTSTRUCT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
use windows::Win32::System::Threading::{AttachThreadInput, CreateMutexW, GetCurrentThreadId};
use windows::Win32::UI::Controls::MARGINS;
use windows::Win32::UI::HiDpi::{
    GetDpiForMonitor, SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
    MDT_EFFECTIVE_DPI,
};
use windows::Win32::UI::Input::Ime::{
    ImmGetContext, ImmReleaseContext, ImmSetCompositionWindow, CFS_POINT, COMPOSITIONFORM,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, SetActiveWindow, SetFocus, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT,
    VK_CONTROL, VK_ESCAPE,
};
const WM_MOUSELEAVE: u32 = 0x02A3;
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DeregisterShellHookWindow, DestroyWindow, DispatchMessageW, GetClassNameW,
    GetCursorPos, GetForegroundWindow, GetMessageW, GetWindowLongW, GetWindowTextLengthW,
    GetWindowThreadProcessId, KillTimer, LoadCursorW, PostQuitMessage, RegisterClassW,
    RegisterShellHookWindow, RegisterWindowMessageW, SetCursor, SetForegroundWindow, SetTimer,
    SetWindowPos, ShowWindow, TranslateMessage, CS_DBLCLKS, CS_HREDRAW, CS_VREDRAW, GWL_EXSTYLE,
    HICON, HMENU, HSHELL_WINDOWACTIVATED, HWND_NOTOPMOST, HWND_TOPMOST, IDC_ARROW, IDC_HAND,
    IDC_IBEAM, IsWindowVisible, MSG, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SW_HIDE, SW_SHOW,
    SW_SHOWNA, WA_INACTIVE, WM_ACTIVATE, WM_CHAR, WM_CLOSE, WM_DESTROY, WM_DPICHANGED,
    WM_ERASEBKGND, WM_IME_STARTCOMPOSITION, WM_KEYDOWN, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN,
    WM_MOUSEMOVE, WM_PAINT, WM_RBUTTONUP, WM_TIMER, WNDCLASSW, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_POPUP,
};

use crate::hook::{TriggerMode, WM_KITE_QUIT, WM_KITE_TOGGLE};
use crate::layout::{
    hit_test_panel, hit_test_topbar, PANEL_H, PANEL_W, TOPBAR_H, TOPBAR_W, WINDOW_GAP,
};
use crate::model::{ActiveInput, AppState, HitTarget, RightTab};
use crate::render::Renderer;
use crate::tray::{TrayClickKind, WM_KITE_HIDE};
use crate::tray_proxy::WM_KITE_TRAY_UPDATED;

const TIMER_TICK_ID: usize = 1;
const TIMER_QUIT_ID: usize = 2;
const TIMER_ANIM_ID: usize = 3;
const ANIM_DURATION_MS: f32 = 260.0;
const ANIM_INTERVAL_MS: u32 = 12;
const HSHELL_FLASH: usize = 0x8006;
const HSHELL_RUDEAPPACTIVATED: usize = 0x8004;

static WM_SHELLHOOK: AtomicU32 = AtomicU32::new(0);

#[derive(Clone, Copy, PartialEq, Eq)]
enum AnimDir {
    Opening,
    Closing,
}

#[derive(Clone, Copy)]
struct PanelGeom {
    x: i32,
    topbar_y: i32,
    panel_y: i32,
    top_w: i32,
    top_h: i32,
    pan_w: i32,
    pan_h: i32,
    slide_px: i32,
}

struct PanelAnim {
    dir: AnimDir,
    start: Instant,
    from_offset: i32,
    to_offset: i32,
}

struct AppCtx {
    hwnd_topbar: HWND,
    hwnd_panel: HWND,
    visible: bool,
    current_dpi: f32,
    show_instant: Option<Instant>,
    tray_menu_pid: Option<(u32, Instant)>,
    tick_half_sec: u32,
    geom: Option<PanelGeom>,
    anim: Option<PanelAnim>,
    state: AppState,
    renderer: Renderer,
}

fn ease_out_cubic(t: f32) -> f32 {
    let u = 1.0 - t.clamp(0.0, 1.0);
    1.0 - u * u * u
}

fn ease_in_cubic(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * t
}

fn anim_sample(anim: &PanelAnim) -> (i32, f32) {
    let t = (anim.start.elapsed().as_secs_f32() * 1000.0 / ANIM_DURATION_MS).clamp(0.0, 1.0);
    let e = match anim.dir {
        AnimDir::Opening => ease_out_cubic(t),
        AnimDir::Closing => ease_in_cubic(t),
    };
    let off = anim.from_offset as f32 + (anim.to_offset - anim.from_offset) as f32 * e;
    (off.round() as i32, t)
}

thread_local! {
    static CTX: RefCell<Option<AppCtx>> = const { RefCell::new(None) };
}

fn wide(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
}

pub fn log(msg: &str) {
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open("kite.log") {
        let _ = writeln!(f, "{}", msg);
    }
}

struct CliOpts {
    secs: u64,
    show_on_start: bool,
}

fn parse_cli() -> CliOpts {
    let args: Vec<String> = std::env::args().collect();
    let mut opts = CliOpts {
        secs: 0, // 默认常驻，退出后立刻还原系统原状
        show_on_start: false,
    };
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--secs" => {
                if let Some(v) = args.get(i + 1) {
                    opts.secs = v.parse().unwrap_or(0);
                    i += 1;
                }
            }
            "--show" => {
                opts.show_on_start = true;
            }
            _ => {}
        }
        i += 1;
    }
    opts
}

/// 为指定窗口开启 Win11 深色标题、圆角与 Acrylic 毛玻璃背景
unsafe fn apply_dwm_acrylic(hwnd: HWND) {
    let dark: i32 = 1;
    let _ = DwmSetWindowAttribute(
        hwnd,
        DWMWA_USE_IMMERSIVE_DARK_MODE,
        &dark as *const _ as *const _,
        std::mem::size_of::<i32>() as u32,
    );

    let corner = DWMWCP_ROUND;
    let _ = DwmSetWindowAttribute(
        hwnd,
        DWMWA_WINDOW_CORNER_PREFERENCE,
        &corner as *const _ as *const _,
        std::mem::size_of_val(&corner) as u32,
    );

    let backdrop = DWMSBT_TRANSIENTWINDOW;
    let _ = DwmSetWindowAttribute(
        hwnd,
        DWMWA_SYSTEMBACKDROP_TYPE,
        &backdrop as *const _ as *const _,
        std::mem::size_of_val(&backdrop) as u32,
    );

    let margins = MARGINS {
        cxLeftWidth: -1,
        cxRightWidth: -1,
        cyTopHeight: -1,
        cyBottomHeight: -1,
    };
    let _ = DwmExtendFrameIntoClientArea(hwnd, &margins);
}

unsafe fn get_monitor_dpi(hmon: HMONITOR) -> f32 {
    let mut dpi_x: u32 = 96;
    let mut dpi_y: u32 = 96;
    if GetDpiForMonitor(hmon, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y).is_ok() {
        (dpi_x as f32).max(96.0)
    } else {
        96.0
    }
}

/// 读取 Win11 注册表判断任务栏是否左对齐（TaskbarAl == 0 为靠左，其余/默认居中）
unsafe fn is_taskbar_left_aligned() -> bool {
    let subkey = wide("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Advanced");
    let val_name = wide("TaskbarAl");
    let mut val: u32 = 1;
    let mut size: u32 = std::mem::size_of::<u32>() as u32;
    let err = RegGetValueW(
        HKEY_CURRENT_USER,
        PCWSTR(subkey.as_ptr()),
        PCWSTR(val_name.as_ptr()),
        RRF_RT_REG_DWORD,
        None,
        Some(&mut val as *mut _ as *mut _),
        Some(&mut size),
    );
    err == ERROR_SUCCESS && val == 0
}

unsafe fn px_to_dip(lparam: LPARAM) -> (f32, f32) {
    let x_px = (lparam.0 & 0xFFFF) as i16 as f32;
    let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
    let dpi = CTX.with(|cell| {
        cell.borrow()
            .as_ref()
            .map(|c| c.current_dpi)
            .unwrap_or(96.0)
    });
    (x_px * 96.0 / dpi, y_px * 96.0 / dpi)
}

unsafe fn invalidate_both_hwnds(topbar: HWND, panel: HWND) {
    let _ = InvalidateRect(topbar, None, false);
    let _ = InvalidateRect(panel, None, false);
}

unsafe fn set_panels_topmost(hwnd_topbar: HWND, hwnd_panel: HWND, topmost: bool) {
    let insert_after = if topmost { HWND_TOPMOST } else { HWND_NOTOPMOST };
    let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
    let _ = SetWindowPos(hwnd_topbar, insert_after, 0, 0, 0, 0, flags);
    let _ = SetWindowPos(hwnd_panel, insert_after, 0, 0, 0, 0, flags);
}

unsafe fn is_normal_app_window(hwnd: HWND) -> bool {
    if hwnd.0.is_null() || !IsWindowVisible(hwnd).as_bool() {
        return false;
    }
    let ex_style = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
    if (ex_style & WS_EX_TOOLWINDOW.0) != 0 {
        return false;
    }
    let mut cls = [0u16; 32];
    let len = GetClassNameW(hwnd, &mut cls);
    if len > 0 && String::from_utf16_lossy(&cls[..len as usize]) == "#32768" {
        return false;
    }
    GetWindowTextLengthW(hwnd) > 0
}

/// 强制夺取一次前台焦点到目标窗口（用于热键呼出时）
unsafe fn force_foreground(hwnd: HWND) {
    let fg = GetForegroundWindow();
    let fg_tid = GetWindowThreadProcessId(fg, None);
    let my_tid = GetCurrentThreadId();
    let attached = if fg_tid != 0 && fg_tid != my_tid {
        AttachThreadInput(my_tid, fg_tid, true).as_bool()
    } else {
        false
    };
    let _ = SetForegroundWindow(hwnd);
    let _ = SetActiveWindow(hwnd);
    let _ = SetFocus(hwnd);
    if attached {
        let _ = AttachThreadInput(my_tid, fg_tid, false);
    }
}

unsafe fn apply_panel_offset(geom: &PanelGeom, hwnd_topbar: HWND, hwnd_panel: HWND, offset: i32) {
    let _ = SetWindowPos(
        hwnd_topbar,
        HWND_TOPMOST,
        geom.x,
        geom.topbar_y + offset,
        geom.top_w,
        geom.top_h,
        SWP_NOACTIVATE,
    );
    let _ = SetWindowPos(
        hwnd_panel,
        HWND_TOPMOST,
        geom.x,
        geom.panel_y + offset,
        geom.pan_w,
        geom.pan_h,
        SWP_NOACTIVATE,
    );
}

unsafe fn start_anim_timer(hwnd: HWND) {
    let _ = SetTimer(hwnd, TIMER_ANIM_ID, ANIM_INTERVAL_MS, None);
}

unsafe fn stop_anim_timer(hwnd: HWND) {
    let _ = KillTimer(hwnd, TIMER_ANIM_ID);
}

unsafe fn finish_open_anim(hwnd_topbar: HWND, hwnd_panel: HWND, geom: PanelGeom) {
    apply_panel_offset(&geom, hwnd_topbar, hwnd_panel, 0);
    stop_anim_timer(hwnd_topbar);
    CTX.with(|cell| {
        if let Some(ctx) = cell.borrow_mut().as_mut() {
            ctx.anim = None;
            ctx.geom = Some(geom);
        }
    });
    invalidate_both_hwnds(hwnd_topbar, hwnd_panel);
    force_foreground(hwnd_topbar);
}

unsafe fn finish_close_anim(hwnd_topbar: HWND, hwnd_panel: HWND) {
    let _ = ShowWindow(hwnd_topbar, SW_HIDE);
    let _ = ShowWindow(hwnd_panel, SW_HIDE);
    stop_anim_timer(hwnd_topbar);
    CTX.with(|cell| {
        if let Some(ctx) = cell.borrow_mut().as_mut() {
            ctx.visible = false;
            ctx.anim = None;
            ctx.tray_menu_pid = None;
            ctx.state.hover_topbar = None;
            ctx.state.hover_panel = None;
            ctx.renderer.release_targets();
        }
    });
    log("[hide] panels hidden");
}

unsafe fn tick_panel_anim() {
    let frame = CTX.with(|cell| {
        let guard = cell.borrow();
        let ctx = guard.as_ref()?;
        let anim = ctx.anim.as_ref()?;
        let geom = ctx.geom.as_ref().copied()?;
        let (offset, t) = anim_sample(anim);
        Some((
            ctx.hwnd_topbar,
            ctx.hwnd_panel,
            geom,
            offset,
            t,
            anim.dir,
        ))
    });
    let Some((hwnd_topbar, hwnd_panel, geom, offset, t, dir)) = frame else {
        return;
    };
    apply_panel_offset(&geom, hwnd_topbar, hwnd_panel, offset);
    invalidate_both_hwnds(hwnd_topbar, hwnd_panel);
    if t < 1.0 {
        return;
    }
    match dir {
        AnimDir::Opening => finish_open_anim(hwnd_topbar, hwnd_panel, geom),
        AnimDir::Closing => finish_close_anim(hwnd_topbar, hwnd_panel),
    }
}

unsafe fn show_panels() {
    // 已完全展开则忽略；关闭动画中则反向打开
    let resume = CTX.with(|cell| {
        let guard = cell.borrow();
        let ctx = guard.as_ref()?;
        if !ctx.visible {
            return Some(false);
        }
        match ctx.anim.as_ref().map(|a| a.dir) {
            Some(AnimDir::Closing) => Some(true),
            Some(AnimDir::Opening) | None => None, // 已显示或正在打开
        }
    });
    match resume {
        None => return,
        Some(true) => {
            // 从当前关闭进度反转动画为打开
            if let Some((hwnd_topbar, hwnd_panel, geom, from)) = CTX.with(|cell| {
                let mut guard = cell.borrow_mut();
                let ctx = guard.as_mut()?;
                let geom = ctx.geom?;
                let from = ctx
                    .anim
                    .as_ref()
                    .map(|a| anim_sample(a).0)
                    .unwrap_or(geom.slide_px);
                ctx.anim = Some(PanelAnim {
                    dir: AnimDir::Opening,
                    start: Instant::now(),
                    from_offset: from,
                    to_offset: 0,
                });
                ctx.show_instant = Some(Instant::now());
                ctx.tray_menu_pid = None;
                Some((ctx.hwnd_topbar, ctx.hwnd_panel, geom, from))
            }) {
                apply_panel_offset(&geom, hwnd_topbar, hwnd_panel, from);
                start_anim_timer(hwnd_topbar);
            }
            return;
        }
        Some(false) => {}
    }

    // 1) 先在鼠标所在显示器确定目标 DPI 与工作区，避免跨屏首次呼出取到旧屏幕 DPI
    let mut pt = POINT::default();
    let _ = GetCursorPos(&mut pt);
    let hmon = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
    let mut mi = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    let (mon, wa) = if GetMonitorInfoW(hmon, &mut mi).as_bool() {
        (mi.rcMonitor, mi.rcWork)
    } else {
        let r = RECT {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1040,
        };
        (r, r)
    };

    let dpi = get_monitor_dpi(hmon);
    let left_aligned = is_taskbar_left_aligned();

    let mut running_summary = String::new();
    let mut missing_pids: Vec<u32> = Vec::new();
    let hwnds = CTX.with(|cell| {
        let mut guard = cell.borrow_mut();
        let ctx = guard.as_mut()?;
        ctx.state.refresh_clock_and_calendar();
        ctx.state.refresh_running_apps();
        running_summary = ctx
            .state
            .running_apps
            .iter()
            .map(|a| format!("{}({})", a.name, if a.is_minimized { "min" } else { "tray" }))
            .collect::<Vec<_>>()
            .join(", ");
        for a in &ctx.state.running_apps {
            if a.callback_msg == 0 && a.pid != 0 {
                missing_pids.push(a.pid);
            }
        }
        ctx.state.active_input = ActiveInput::Search;
        ctx.state.caret_visible = true;
        ctx.current_dpi = dpi;
        ctx.visible = true;
        ctx.show_instant = Some(Instant::now());
        ctx.tray_menu_pid = None;
        Some((ctx.hwnd_topbar, ctx.hwnd_panel))
    });

    if !missing_pids.is_empty() {
        std::thread::spawn(move || {
            let _ = tray::resync_missing_pids(&missing_pids);
        });
    }

    let Some((hwnd_topbar, hwnd_panel)) = hwnds else {
        return;
    };

    let scale = dpi / 96.0;
    let top_w = (TOPBAR_W * scale).round() as i32;
    let top_h = (TOPBAR_H * scale).round() as i32;
    let gap_px = (WINDOW_GAP * scale).round() as i32;
    let pan_w = (PANEL_W * scale).round() as i32;
    let pan_h = (PANEL_H * scale).round() as i32;
    let margin = (12.0 * scale).round() as i32;

    // 2) 计算贴近任务栏的开始菜单位置（水平跟随 TaskbarAl，垂直紧贴任务栏）
    let mut x = if wa.left > mon.left {
        // 任务栏在左侧
        wa.left + margin
    } else if wa.right < mon.right {
        // 任务栏在右侧
        wa.right - margin - pan_w
    } else if left_aligned {
        wa.left + margin
    } else {
        wa.left + ((wa.right - wa.left) - pan_w) / 2
    };
    let min_x = wa.left + margin;
    let max_x = (wa.right - margin - pan_w).max(min_x);
    x = x.clamp(min_x, max_x);

    let (topbar_y, panel_y) = if wa.top > mon.top {
        // 任务栏在顶部：紧贴任务栏下方
        let ty = wa.top + margin;
        (ty, ty + top_h + gap_px)
    } else {
        // 任务栏在底部 / 侧边 / 无任务栏：主面板紧贴工作区下沿上方
        let py = wa.bottom - margin - pan_h;
        let ty = py - gap_px - top_h;
        if ty < wa.top + margin {
            let clamped_ty = wa.top + margin;
            (clamped_ty, clamped_ty + top_h + gap_px)
        } else {
            (ty, py)
        }
    };

    // 抽屉滑入距离：整组从工作区下方滑入
    let slide_px = (pan_h + top_h + gap_px).max(120);
    let geom = PanelGeom {
        x,
        topbar_y,
        panel_y,
        top_w,
        top_h,
        pan_w,
        pan_h,
        slide_px,
    };

    CTX.with(|cell| {
        if let Some(ctx) = cell.borrow_mut().as_mut() {
            ctx.geom = Some(geom);
            ctx.anim = Some(PanelAnim {
                dir: AnimDir::Opening,
                start: Instant::now(),
                from_offset: slide_px,
                to_offset: 0,
            });
        }
    });

    apply_panel_offset(&geom, hwnd_topbar, hwnd_panel, slide_px);
    let _ = ShowWindow(hwnd_panel, SW_SHOWNA);
    let _ = ShowWindow(hwnd_topbar, SW_SHOWNA);
    invalidate_both_hwnds(hwnd_topbar, hwnd_panel);
    force_foreground(hwnd_topbar);
    start_anim_timer(hwnd_topbar);
    log(&format!(
        "[show] dpi={} left_aligned={} work=({},{},{},{}) topbar=({},{}) panel=({},{}) running=[{}]",
        dpi,
        left_aligned,
        wa.left,
        wa.top,
        wa.right,
        wa.bottom,
        x,
        topbar_y,
        x,
        panel_y,
        running_summary
    ));
}

unsafe fn hide_panels() {
    let start = CTX.with(|cell| {
        let mut guard = cell.borrow_mut();
        let ctx = guard.as_mut()?;
        if !ctx.visible {
            return None;
        }
        // 已在关闭动画中则忽略
        if matches!(ctx.anim.as_ref().map(|a| a.dir), Some(AnimDir::Closing)) {
            return None;
        }
        let geom = ctx.geom?;
        let from = ctx
            .anim
            .as_ref()
            .map(|a| anim_sample(a).0)
            .unwrap_or(0);
        ctx.anim = Some(PanelAnim {
            dir: AnimDir::Closing,
            start: Instant::now(),
            from_offset: from,
            to_offset: geom.slide_px,
        });
        ctx.tray_menu_pid = None;
        ctx.state.hover_topbar = None;
        ctx.state.hover_panel = None;
        Some((ctx.hwnd_topbar, ctx.hwnd_panel, geom, from))
    });

    let Some((hwnd_topbar, hwnd_panel, geom, from)) = start else {
        return;
    };
    apply_panel_offset(&geom, hwnd_topbar, hwnd_panel, from);
    start_anim_timer(hwnd_topbar);
}

unsafe fn toggle_panels() {
    let (visible, closing) = CTX.with(|c| {
        let g = c.borrow();
        let Some(ctx) = g.as_ref() else {
            return (false, false);
        };
        let closing = matches!(ctx.anim.as_ref().map(|a| a.dir), Some(AnimDir::Closing));
        (ctx.visible, closing)
    });
    if visible && !closing {
        hide_panels();
    } else {
        show_panels();
    }
}

/// UTF-8 URL 编码（用于网页搜索）
fn url_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 3);
    for b in s.as_bytes() {
        match *b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(*b as char);
            }
            b' ' => out.push('+'),
            other => {
                out.push('%');
                out.push_str(&format!("{:02X}", other));
            }
        }
    }
    out
}

unsafe fn shell_open(hwnd: HWND, target: &str) -> bool {
    let w_verb = wide("open");
    let w_target = wide(target);
    let ret = ShellExecuteW(
        hwnd,
        PCWSTR(w_verb.as_ptr()),
        PCWSTR(w_target.as_ptr()),
        PCWSTR::null(),
        PCWSTR::null(),
        SW_SHOW,
    );
    (ret.0 as isize) > 32
}

unsafe fn execute_search(hwnd: HWND, query: &str) {
    let q = query.trim();
    if q.is_empty() {
        return;
    }
    let url = if q.starts_with("http://") || q.starts_with("https://") {
        q.to_string()
    } else if !q.contains(' ') && q.contains('.') {
        format!("https://{}", q)
    } else {
        format!("https://www.baidu.com/s?wd={}", url_encode(q))
    };
    let _ = shell_open(hwnd, &url);
    hide_panels();
}

unsafe fn update_ime_pos(hwnd: HWND) {
    CTX.with(|cell| {
        let guard = cell.borrow();
        let Some(ctx) = guard.as_ref() else {
            return;
        };
        let (x_dip, y_dip) = ctx.renderer.active_caret_dip(&ctx.state);
        let scale = ctx.current_dpi / 96.0;
        let himc = ImmGetContext(hwnd);
        if !himc.is_invalid() {
            let cf = COMPOSITIONFORM {
                dwStyle: CFS_POINT,
                ptCurrentPos: POINT {
                    x: (x_dip * scale).round() as i32,
                    y: (y_dip * scale).round() as i32,
                },
                rcArea: RECT::default(),
            };
            let _ = ImmSetCompositionWindow(himc, &cf);
            let _ = ImmReleaseContext(hwnd, himc);
        }
    });
}

unsafe fn handle_char_input(hwnd: HWND, ch_code: u32) {
    let mut should_exec_search: Option<String> = None;
    let mut need_hide = false;

    let hwnds = CTX.with(|cell| {
        let mut guard = cell.borrow_mut();
        let ctx = guard.as_mut()?;

        // 如果输入焦点为 None，默认引导到搜索框
        if ctx.state.active_input == ActiveInput::None {
            ctx.state.active_input = ActiveInput::Search;
        }

        match ch_code {
            0x1B => {
                // Esc
                need_hide = true;
            }
            0x08 => {
                // Backspace
                match ctx.state.active_input {
                    ActiveInput::Search => {
                        ctx.state.search_text.pop();
                    }
                    ActiveInput::NewTodo => {
                        ctx.state.new_todo_text.pop();
                    }
                    ActiveInput::None => {}
                }
            }
            0x0D => {
                // Enter
                match ctx.state.active_input {
                    ActiveInput::Search => {
                        if !ctx.state.search_text.trim().is_empty() {
                            should_exec_search = Some(ctx.state.search_text.clone());
                            ctx.state.search_text.clear();
                        }
                    }
                    ActiveInput::NewTodo => {
                        ctx.state.submit_new_todo();
                    }
                    ActiveInput::None => {}
                }
            }
            c if c >= 0x20 => {
                if let Some(ch) = char::from_u32(c) {
                    if !ch.is_control() {
                        match ctx.state.active_input {
                            ActiveInput::Search => ctx.state.search_text.push(ch),
                            ActiveInput::NewTodo => ctx.state.new_todo_text.push(ch),
                            ActiveInput::None => {}
                        }
                    }
                }
            }
            _ => {}
        }

        ctx.state.caret_visible = true;
        Some((ctx.hwnd_topbar, ctx.hwnd_panel))
    });

    if let Some((tb, pn)) = hwnds {
        invalidate_both_hwnds(tb, pn);
    }

    if need_hide {
        hide_panels();
    } else if let Some(q) = should_exec_search {
        execute_search(hwnd, &q);
    }
}

unsafe fn handle_keydown(wparam: WPARAM) {
    let vk = wparam.0 as u32;
    if vk == VK_ESCAPE.0 as u32 {
        hide_panels();
        return;
    }

    let ctrl_down = (GetKeyState(VK_CONTROL.0 as i32) as u16 & 0x8000) != 0;
    if ctrl_down && vk == 0x4B {
        // Ctrl+K 聚焦顶部搜索框
        let hwnds = CTX.with(|cell| {
            let mut guard = cell.borrow_mut();
            let ctx = guard.as_mut()?;
            ctx.state.active_input = ActiveInput::Search;
            ctx.state.caret_visible = true;
            Some((ctx.hwnd_topbar, ctx.hwnd_panel))
        });
        if let Some((tb, pn)) = hwnds {
            invalidate_both_hwnds(tb, pn);
            let _ = SetFocus(tb);
        }
    }
}

unsafe fn handle_lbutton_topbar(hwnd: HWND, x: f32, y: f32) {
    let hit = hit_test_topbar(x, y);
    let mut focus_topbar = false;
    let hwnds = CTX.with(|cell| {
        let mut guard = cell.borrow_mut();
        let ctx = guard.as_mut()?;
        match hit {
            Some(HitTarget::SearchBox) => {
                ctx.state.active_input = ActiveInput::Search;
                ctx.state.caret_visible = true;
                focus_topbar = true;
            }
            Some(HitTarget::PomodoroPill) => {
                ctx.state.pomodoro_running = !ctx.state.pomodoro_running;
                let msg = if ctx.state.pomodoro_running {
                    "番茄钟已继续"
                } else {
                    "番茄钟已暂停"
                };
                ctx.state.show_toast(msg);
            }
            _ => {}
        }
        Some((ctx.hwnd_topbar, ctx.hwnd_panel))
    });
    if focus_topbar {
        let _ = SetFocus(hwnd);
    }
    if let Some((tb, pn)) = hwnds {
        invalidate_both_hwnds(tb, pn);
    }
}

unsafe fn handle_lbutton_panel(hwnd: HWND, x: f32, y: f32) {
    let mut launch_target: Option<(String, String)> = None;
    let mut activate_app: Option<crate::tray::RunningAppIcon> = None;
    let mut focus_panel = false;

    let hwnds = CTX.with(|cell| {
        let mut guard = cell.borrow_mut();
        let ctx = guard.as_mut()?;

        let hit = hit_test_panel(&ctx.state, x, y);
        match hit {
            Some(HitTarget::CalendarDay(idx)) => {
                ctx.state.selected_day_idx = idx;
                if let Some(d) = ctx.state.week_days.get(idx) {
                    let msg = format!("已选中 {}（{}日）", d.week_label, d.day_num);
                    ctx.state.show_toast(msg);
                }
            }
            Some(HitTarget::TodoItem(gi, ii)) => {
                ctx.state.toggle_todo(gi, ii);
            }
            Some(HitTarget::TodoNewInput)
            | Some(HitTarget::TodoAddMain)
            | Some(HitTarget::TodoAddGroup(_)) => {
                ctx.state.active_input = ActiveInput::NewTodo;
                ctx.state.caret_visible = true;
                focus_panel = true;
            }
            Some(HitTarget::TabPinned) => {
                ctx.state.right_tab = RightTab::Pinned;
            }
            Some(HitTarget::TabAllApps) => {
                ctx.state.right_tab = RightTab::AllApps;
            }
            Some(HitTarget::AppItem(gi, ii)) => {
                if let Some(entry) = ctx.state.app_groups.get(gi).and_then(|g| g.items.get(ii)) {
                    launch_target = Some((entry.name.clone(), entry.target.clone()));
                }
            }
            Some(HitTarget::AllAppItem(flat_idx)) => {
                let flat = ctx.state.all_apps_flat();
                if let Some((_, _, entry)) = flat.get(flat_idx) {
                    launch_target = Some((entry.name.clone(), entry.target.clone()));
                }
            }
            Some(HitTarget::TrayItem(idx)) => {
                if let Some(app) = ctx.state.running_apps.get(idx) {
                    activate_app = Some(app.clone());
                }
            }
            Some(HitTarget::CountdownManage) | Some(HitTarget::CountdownAdd) => {
                ctx.state.show_toast("倒计时与纪念日自定义编辑将在配置面板提供");
            }
            Some(HitTarget::CalendarExpand) => {
                ctx.state.show_toast("月历展开视图规划中");
            }
            Some(HitTarget::NewGroupBtn) | Some(HitTarget::GroupSettingsBtn) => {
                ctx.state.show_toast("分区与图标自定义将在设置窗口提供");
            }
            Some(HitTarget::FooterSettings) => {
                ctx.state.show_toast("Kite 设置：当前以 Win+S 测试触发，Alt+F4 可退出还原系统");
            }
            Some(HitTarget::FooterLock) => {
                ctx.state.show_toast("锁屏操作已拦截（安全模式）");
            }
            Some(HitTarget::FooterPower) => {
                ctx.state.show_toast("电源菜单规划中（安全模式已禁用直接关机）");
            }
            Some(HitTarget::FooterUser) => {
                let msg = format!("当前系统用户：{}", ctx.state.username);
                ctx.state.show_toast(msg);
            }
            _ => {}
        }

        Some((ctx.hwnd_topbar, ctx.hwnd_panel))
    });

    if let Some((tb, pn)) = hwnds {
        invalidate_both_hwnds(tb, pn);
    }

    if focus_panel {
        let _ = SetFocus(hwnd);
    }

    if let Some(app) = activate_app {
        crate::tray::fire_tray_action(hwnd.0 as isize, app, TrayClickKind::Left);
        return;
    }

    if let Some((name, target)) = launch_target {
        if shell_open(hwnd, &target) {
            hide_panels();
        } else {
            let err_hwnds = CTX.with(|cell| {
                let mut guard = cell.borrow_mut();
                let ctx = guard.as_mut()?;
                ctx.state
                    .show_toast(format!("未能直接启动「{}」，请确认本地安装或路径", name));
                Some((ctx.hwnd_topbar, ctx.hwnd_panel))
            });
            if let Some((tb, pn)) = err_hwnds {
                invalidate_both_hwnds(tb, pn);
            }
        }
    }
}

unsafe fn handle_dblclk_panel(hwnd: HWND, x: f32, y: f32) {
    let target_app = CTX.with(|cell| {
        let guard = cell.borrow();
        let ctx = guard.as_ref()?;
        match hit_test_panel(&ctx.state, x, y) {
            Some(HitTarget::TrayItem(idx)) => ctx.state.running_apps.get(idx).cloned(),
            _ => None,
        }
    });

    if let Some(app) = target_app {
        crate::tray::fire_tray_action(hwnd.0 as isize, app, TrayClickKind::Double);
    }
}

unsafe fn handle_rbutton_panel(hwnd: HWND, x: f32, y: f32) {
    let target = CTX.with(|cell| {
        let mut guard = cell.borrow_mut();
        let ctx = guard.as_mut()?;
        let app = match hit_test_panel(&ctx.state, x, y) {
            Some(HitTarget::TrayItem(idx)) => ctx.state.running_apps.get(idx).cloned(),
            _ => None,
        }?;
        ctx.tray_menu_pid = Some((app.pid, Instant::now()));
        Some((app, ctx.hwnd_topbar, ctx.hwnd_panel))
    });

    if let Some((app, tb, pn)) = target {
        // 临时降级 Z 序，确保第三方应用原生右键菜单稳稳浮在 Kite 面板上方
        set_panels_topmost(tb, pn, false);
        crate::tray::fire_tray_action(hwnd.0 as isize, app, TrayClickKind::Right);
    }
}

unsafe fn set_cursor_for_hit(hit: Option<HitTarget>) {
    let id = match hit {
        Some(HitTarget::SearchBox) | Some(HitTarget::TodoNewInput) => IDC_IBEAM,
        Some(_) => IDC_HAND,
        None => IDC_ARROW,
    };
    if let Ok(hcur) = LoadCursorW(windows::Win32::Foundation::HINSTANCE::default(), id) {
        SetCursor(hcur);
    }
}

/// 判断当前焦点是否已离开 Kite（点击桌面/其他程序时应收起）
unsafe fn focus_away_should_hide(next_hwnd: Option<HWND>) -> bool {
    let check_hwnd = match next_hwnd {
        Some(h) if !h.0.is_null() => h,
        _ => GetForegroundWindow(),
    };
    let mut check_pid = 0u32;
    if !check_hwnd.0.is_null() {
        GetWindowThreadProcessId(check_hwnd, Some(&mut check_pid));
    }

    CTX.with(|cell| {
        let guard = cell.borrow();
        let Some(ctx) = guard.as_ref() else {
            return false;
        };
        if !ctx.visible {
            return false;
        }
        // 关闭动画进行中不再重复触发
        if matches!(ctx.anim.as_ref().map(|a| a.dir), Some(AnimDir::Closing)) {
            return false;
        }
        // 焦点仍在 topbar / panel 之间切换时不隐藏
        if check_hwnd == ctx.hwnd_topbar || check_hwnd == ctx.hwnd_panel {
            return false;
        }
        if let Some(h) = next_hwnd {
            if !h.0.is_null() && (h == ctx.hwnd_topbar || h == ctx.hwnd_panel) {
                return false;
            }
        }
        // 刚通过最小化列表弹出原生右键菜单时，宽限期内或目标菜单窗口在前台时不隐藏
        if let Some((menu_pid, since)) = ctx.tray_menu_pid {
            if since.elapsed().as_millis() < 600 {
                return false;
            }
            if check_pid != 0 && check_pid == menu_pid {
                return false;
            }
        }
        // 刚显示 350ms 宽限期内不误隐藏
        match ctx.show_instant {
            Some(t) => t.elapsed().as_millis() > 350,
            None => true,
        }
    })
}

unsafe fn check_deactivate_hide(lparam: LPARAM) {
    let next_hwnd = HWND(lparam.0 as *mut _);
    if focus_away_should_hide(Some(next_hwnd)) {
        hide_panels();
    }
}

unsafe fn poll_focus_auto_hide() {
    if focus_away_should_hide(None) {
        hide_panels();
    }
}

unsafe fn handle_reactivate_restore_topmost() {
    let restore = CTX.with(|cell| {
        let mut guard = cell.borrow_mut();
        let ctx = guard.as_mut()?;
        if ctx.tray_menu_pid.take().is_some() && ctx.visible {
            Some((ctx.hwnd_topbar, ctx.hwnd_panel))
        } else {
            None
        }
    });
    if let Some((tb, pn)) = restore {
        set_panels_topmost(tb, pn, true);
    }
}

unsafe extern "system" fn topbar_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_DPICHANGED => LRESULT(0),
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            CTX.with(|cell| {
                if let Some(ctx) = cell.borrow_mut().as_mut() {
                    let AppCtx {
                        state,
                        renderer,
                        current_dpi,
                        ..
                    } = ctx;
                    renderer.render_topbar(hwnd, hdc, state, *current_dpi);
                }
            });
            let _ = EndPaint(hwnd, &ps);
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

            let (x, y) = px_to_dip(lparam);
            let hit = hit_test_topbar(x, y);
            set_cursor_for_hit(hit);
            let changed = CTX.with(|cell| {
                if let Some(ctx) = cell.borrow_mut().as_mut() {
                    if ctx.state.hover_topbar != hit {
                        ctx.state.hover_topbar = hit;
                        return true;
                    }
                }
                false
            });
            if changed {
                let _ = InvalidateRect(hwnd, None, false);
            }
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            let changed = CTX.with(|cell| {
                if let Some(ctx) = cell.borrow_mut().as_mut() {
                    if ctx.state.hover_topbar.is_some() {
                        ctx.state.hover_topbar = None;
                        return true;
                    }
                }
                false
            });
            if changed {
                let _ = InvalidateRect(hwnd, None, false);
            }
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let (x, y) = px_to_dip(lparam);
            handle_lbutton_topbar(hwnd, x, y);
            LRESULT(0)
        }
        WM_IME_STARTCOMPOSITION => {
            update_ime_pos(hwnd);
            windows::Win32::UI::WindowsAndMessaging::DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_CHAR => {
            handle_char_input(hwnd, wparam.0 as u32);
            LRESULT(0)
        }
        WM_KEYDOWN => {
            handle_keydown(wparam);
            LRESULT(0)
        }
        WM_ACTIVATE => {
            if (wparam.0 as u32 & 0xFFFF) == WA_INACTIVE {
                check_deactivate_hide(lparam);
            } else {
                handle_reactivate_restore_topmost();
            }
            LRESULT(0)
        }
        WM_KITE_TOGGLE => {
            toggle_panels();
            LRESULT(0)
        }
        WM_KITE_QUIT => {
            log("[timer] auto exit");
            let _ = DestroyWindow(hwnd);
            LRESULT(0)
        }
        WM_TIMER => {
            if wparam.0 == TIMER_ANIM_ID {
                tick_panel_anim();
            } else if wparam.0 == TIMER_TICK_ID {
                let tick_res = CTX.with(|cell| {
                    let mut guard = cell.borrow_mut();
                    let ctx = guard.as_mut()?;
                    ctx.tick_half_sec = ctx.tick_half_sec.wrapping_add(1);
                    ctx.state.caret_visible = !ctx.state.caret_visible;
                    ctx.state.flash_phase = !ctx.state.flash_phase;
                    ctx.state.sync_flashing_states();
                    if ctx.tick_half_sec % 2 == 0 {
                        ctx.state.refresh_clock_and_calendar();
                        ctx.state.tick_second();
                    }
                    let menu_check = if ctx.visible {
                        ctx.tray_menu_pid.and_then(|(pid, since)| {
                            if since.elapsed().as_millis() >= 700 {
                                Some((pid, ctx.hwnd_topbar, ctx.hwnd_panel))
                            } else {
                                None
                            }
                        })
                    } else {
                        None
                    };
                    let inv = if ctx.visible {
                        Some((ctx.hwnd_topbar, ctx.hwnd_panel))
                    } else {
                        None
                    };
                    Some((inv, menu_check))
                });
                if let Some((inv, menu_check)) = tick_res {
                    if let Some((tb, pn)) = inv {
                        invalidate_both_hwnds(tb, pn);
                    }
                    if let Some((menu_pid, tb, pn)) = menu_check {
                        let fg = GetForegroundWindow();
                        let mut fg_pid = 0u32;
                        if !fg.0.is_null() {
                            GetWindowThreadProcessId(fg, Some(&mut fg_pid));
                        }
                        let should_auto_hide = if fg != tb && fg != pn && fg_pid != menu_pid {
                            true
                        } else {
                            fg_pid == menu_pid && is_normal_app_window(fg)
                        };
                        if should_auto_hide {
                            hide_panels();
                        }
                    }
                }
                // 失焦兜底：点击桌面/其他窗口时收起（WM_ACTIVATE 在部分场景不可靠）
                poll_focus_auto_hide();
            } else if wparam.0 == TIMER_QUIT_ID {
                log("[timer] auto exit");
                let _ = DestroyWindow(hwnd);
            }
            LRESULT(0)
        }
        WM_CLOSE => {
            let _ = DestroyWindow(hwnd);
            LRESULT(0)
        }
        WM_DESTROY => {
            let panel = CTX.with(|cell| {
                cell.borrow()
                    .as_ref()
                    .map(|ctx| ctx.hwnd_panel)
                    .unwrap_or_default()
            });
            if !panel.0.is_null() {
                let _ = DestroyWindow(panel);
            }
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => {
            let sh_msg = WM_SHELLHOOK.load(Ordering::Relaxed);
            if sh_msg != 0 && msg == sh_msg {
                let code = wparam.0;
                let target = HWND(lparam.0 as *mut _);
                if code == HSHELL_FLASH {
                    tray::mark_hwnd_flashing(target);
                } else if code == HSHELL_WINDOWACTIVATED as usize || code == HSHELL_RUDEAPPACTIVATED {
                    tray::clear_hwnd_flashing(target);
                }
                let need_repaint = CTX.with(|cell| {
                    if let Some(ctx) = cell.borrow_mut().as_mut() {
                        ctx.state.sync_flashing_states();
                        return ctx.visible;
                    }
                    false
                });
                if need_repaint {
                    let _ = InvalidateRect(hwnd, None, false);
                }
                return LRESULT(0);
            }
            windows::Win32::UI::WindowsAndMessaging::DefWindowProcW(hwnd, msg, wparam, lparam)
        }
    }
}

unsafe extern "system" fn panel_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_DPICHANGED => LRESULT(0),
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            CTX.with(|cell| {
                if let Some(ctx) = cell.borrow_mut().as_mut() {
                    let AppCtx {
                        state,
                        renderer,
                        current_dpi,
                        ..
                    } = ctx;
                    renderer.render_panel(hwnd, hdc, state, *current_dpi);
                }
            });
            let _ = EndPaint(hwnd, &ps);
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

            let (x, y) = px_to_dip(lparam);
            let hit = CTX.with(|cell| {
                cell.borrow()
                    .as_ref()
                    .and_then(|ctx| hit_test_panel(&ctx.state, x, y))
            });
            set_cursor_for_hit(hit);
            let changed = CTX.with(|cell| {
                if let Some(ctx) = cell.borrow_mut().as_mut() {
                    if ctx.state.hover_panel != hit {
                        ctx.state.hover_panel = hit;
                        return true;
                    }
                }
                false
            });
            if changed {
                let _ = InvalidateRect(hwnd, None, false);
            }
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            let changed = CTX.with(|cell| {
                if let Some(ctx) = cell.borrow_mut().as_mut() {
                    if ctx.state.hover_panel.is_some() {
                        ctx.state.hover_panel = None;
                        return true;
                    }
                }
                false
            });
            if changed {
                let _ = InvalidateRect(hwnd, None, false);
            }
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let (x, y) = px_to_dip(lparam);
            handle_lbutton_panel(hwnd, x, y);
            LRESULT(0)
        }
        WM_LBUTTONDBLCLK => {
            let (x, y) = px_to_dip(lparam);
            handle_dblclk_panel(hwnd, x, y);
            LRESULT(0)
        }
        WM_RBUTTONUP => {
            let (x, y) = px_to_dip(lparam);
            handle_rbutton_panel(hwnd, x, y);
            LRESULT(0)
        }
        WM_KITE_HIDE => {
            hide_panels();
            LRESULT(0)
        }
        WM_KITE_TRAY_UPDATED => {
            let need_repaint = CTX.with(|cell| {
                if let Some(ctx) = cell.borrow_mut().as_mut() {
                    if ctx.visible {
                        ctx.state.refresh_running_apps();
                        return true;
                    }
                }
                false
            });
            if need_repaint {
                let _ = InvalidateRect(hwnd, None, false);
            }
            LRESULT(0)
        }
        WM_IME_STARTCOMPOSITION => {
            update_ime_pos(hwnd);
            windows::Win32::UI::WindowsAndMessaging::DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_CHAR => {
            handle_char_input(hwnd, wparam.0 as u32);
            LRESULT(0)
        }
        WM_KEYDOWN => {
            handle_keydown(wparam);
            LRESULT(0)
        }
        WM_ACTIVATE => {
            if (wparam.0 as u32 & 0xFFFF) == WA_INACTIVE {
                check_deactivate_hide(lparam);
            } else {
                handle_reactivate_restore_topmost();
            }
            LRESULT(0)
        }
        WM_CLOSE => {
            let topbar = CTX.with(|c| c.borrow().as_ref().map(|x| x.hwnd_topbar));
            if let Some(tb) = topbar {
                let _ = DestroyWindow(tb);
            }
            LRESULT(0)
        }
        _ => {
            let sh_msg = WM_SHELLHOOK.load(Ordering::Relaxed);
            if sh_msg != 0 && msg == sh_msg {
                let code = wparam.0;
                let target = HWND(lparam.0 as *mut _);
                if code == HSHELL_FLASH {
                    tray::mark_hwnd_flashing(target);
                } else if code == HSHELL_WINDOWACTIVATED as usize || code == HSHELL_RUDEAPPACTIVATED {
                    tray::clear_hwnd_flashing(target);
                }
                let need_repaint = CTX.with(|cell| {
                    if let Some(ctx) = cell.borrow_mut().as_mut() {
                        ctx.state.sync_flashing_states();
                        return ctx.visible;
                    }
                    false
                });
                if need_repaint {
                    let _ = InvalidateRect(hwnd, None, false);
                }
                return LRESULT(0);
            }
            windows::Win32::UI::WindowsAndMessaging::DefWindowProcW(hwnd, msg, wparam, lparam)
        }
    }
}

fn main() {
    std::panic::set_hook(Box::new(|info| {
        log(&format!("[PANIC] {}", info));
    }));

    let opts = parse_cli();
    if opts.secs > 0 {
        log(&format!("=== kite start, auto exit in {}s ===", opts.secs));
    } else {
        log("=== kite start, resident mode ===");
    }

    unsafe {
        let mutex = CreateMutexW(
            None,
            false,
            PCWSTR(wide("Local\\KiteSingleInstanceMutex").as_ptr()),
        )
        .ok();
        if GetLastError() == ERROR_ALREADY_EXISTS {
            log("[info] another Kite instance is already running, exit");
            if let Some(h) = mutex {
                let _ = CloseHandle(h);
            }
            return;
        }

        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);

        let hinst = match GetModuleHandleW(PCWSTR::null()) {
            Ok(h) => h,
            Err(_) => {
                log("[fatal] GetModuleHandleW failed");
                return;
            }
        };
        let hinst_f = windows::Win32::Foundation::HINSTANCE(hinst.0);

        let cls_top = wide("KiteTopBarWindow");
        let cls_pan = wide("KiteMainPanelWindow");

        let wc_top = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(topbar_wndproc),
            hInstance: hinst_f,
            hIcon: HICON::default(),
            hCursor: LoadCursorW(hinst_f, IDC_ARROW).unwrap_or_default(),
            hbrBackground: HBRUSH::default(),
            lpszClassName: PCWSTR(cls_top.as_ptr()),
            ..Default::default()
        };
        let wc_pan = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW | CS_DBLCLKS,
            lpfnWndProc: Some(panel_wndproc),
            hInstance: hinst_f,
            hIcon: HICON::default(),
            hCursor: LoadCursorW(hinst_f, IDC_ARROW).unwrap_or_default(),
            hbrBackground: HBRUSH::default(),
            lpszClassName: PCWSTR(cls_pan.as_ptr()),
            ..Default::default()
        };
        if RegisterClassW(&wc_top) == 0 || RegisterClassW(&wc_pan) == 0 {
            log("[fatal] RegisterClassW failed");
            return;
        }

        let hwnd_topbar = match CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
            PCWSTR(cls_top.as_ptr()),
            PCWSTR(wide("Kite TopBar").as_ptr()),
            WS_POPUP,
            0,
            0,
            TOPBAR_W as i32,
            TOPBAR_H as i32,
            HWND::default(),
            HMENU::default(),
            hinst_f,
            None,
        ) {
            Ok(h) if !h.0.is_null() => h,
            _ => {
                log("[fatal] CreateWindowExW topbar failed");
                return;
            }
        };

        let hwnd_panel = match CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
            PCWSTR(cls_pan.as_ptr()),
            PCWSTR(wide("Kite Panel").as_ptr()),
            WS_POPUP,
            0,
            0,
            PANEL_W as i32,
            PANEL_H as i32,
            HWND::default(),
            HMENU::default(),
            hinst_f,
            None,
        ) {
            Ok(h) if !h.0.is_null() => h,
            _ => {
                log("[fatal] CreateWindowExW panel failed");
                return;
            }
        };

        apply_dwm_acrylic(hwnd_topbar);
        apply_dwm_acrylic(hwnd_panel);

        let sh_msg = RegisterWindowMessageW(PCWSTR(wide("SHELLHOOK").as_ptr()));
        WM_SHELLHOOK.store(sh_msg, Ordering::Relaxed);
        let shell_hook_ok = RegisterShellHookWindow(hwnd_panel).as_bool();
        log(&format!(
            "[shellhook] RegisterShellHookWindow={} msg={}",
            shell_hook_ok, sh_msg
        ));

        let renderer = match Renderer::new() {
            Ok(r) => r,
            Err(e) => {
                log(&format!("[fatal] Renderer::new failed: {:?}", e));
                return;
            }
        };

        CTX.with(|cell| {
            *cell.borrow_mut() = Some(AppCtx {
                hwnd_topbar,
                hwnd_panel,
                visible: false,
                current_dpi: 96.0,
                show_instant: None,
                tray_menu_pid: None,
                tick_half_sec: 0,
                geom: None,
                anim: None,
                state: AppState::new(),
                renderer,
            });
        });

        tray_proxy::start_proxy(hwnd_panel.0 as isize);
        std::thread::spawn(|| {
            std::thread::sleep(std::time::Duration::from_millis(120));
            let _ = tray::resync_hidden_tray_apps();
            std::thread::sleep(std::time::Duration::from_millis(3000));
            let _ = tray::resync_hidden_tray_apps();
        });

        hook::configure(hwnd_topbar.0 as isize, TriggerMode::WinS);
        let hook = match hook::install(hinst_f) {
            Ok(h) => h,
            Err(e) => {
                log(&format!("[fatal] SetWindowsHookExW failed: {:?}", e));
                tray_proxy::stop_proxy();
                return;
            }
        };
        log("[hook] WH_KEYBOARD_LL installed (WinS mode)");

        let _ = SetTimer(hwnd_topbar, TIMER_TICK_ID, 500, None);
        if opts.secs > 0 {
            let _ = SetTimer(hwnd_topbar, TIMER_QUIT_ID, (opts.secs * 1000) as u32, None);
        }

        if opts.show_on_start {
            show_panels();
        }

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, HWND::default(), 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        if shell_hook_ok {
            let _ = DeregisterShellHookWindow(hwnd_panel);
        }
        hook::uninstall(hook);
        tray_proxy::stop_proxy();
        if let Some(h) = mutex {
            let _ = CloseHandle(h);
        }
        log("=== kite exit, hooks released cleanly ===");
    }
}
