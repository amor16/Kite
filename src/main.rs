#![windows_subsystem = "windows"]

//! Kite — 非侵入式常驻桌面快跳板（Win+S 测试模式）
//!
//! 特点：
//! - 纯用户态独立进程（不注入 explorer.exe，退出即完整还原系统原生热键）
//! - Win11 DWM Acrylic 半透明磨砂 + Direct2D/DirectWrite 渲染，极低内存占用
//! - 双悬浮窗体架构（TopBar + MainPanel），支持中文 IME 候选窗精准跟随

mod apps;
mod clipboard;
mod controls;
mod hook;
mod pins;
mod layout;
mod model;
mod network;
mod notify_toast;
mod overlay_tip;
mod pinned_webview;
mod power;
mod render;
mod settings;
mod smtc;
mod sysmon;
mod topbar_webview;
mod tray;
mod tray_proxy;
mod updater;

use std::cell::RefCell;
use std::ffi::OsStr;
use std::fs::OpenOptions;
use std::io::Write;
use std::os::windows::ffi::OsStrExt;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::OnceLock;
use std::time::Instant;

use windows::core::PCWSTR;
use windows::Win32::Foundation::{
    CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, ERROR_SUCCESS, HWND, LPARAM, LRESULT, POINT,
    RECT, WPARAM,
};
use windows::Win32::Graphics::Dwm::{
    DwmExtendFrameIntoClientArea, DwmFlush, DwmSetWindowAttribute, DWMSBT_NONE,
    DWMSBT_TRANSIENTWINDOW, DWMWA_SYSTEMBACKDROP_TYPE, DWMWA_TRANSITIONS_FORCEDISABLED,
    DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND,
};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, EndPaint, GetMonitorInfoW, InvalidateRect, MonitorFromPoint, ScreenToClient,
    UpdateWindow, HBRUSH, HMONITOR, MONITORINFO, MONITOR_DEFAULTTONEAREST, PAINTSTRUCT,
};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
use windows::Win32::System::Memory::{
    SetProcessWorkingSetSizeEx, SETPROCESSWORKINGSETSIZEEX_FLAGS,
};
use windows::Win32::System::Threading::{
    AttachThreadInput, CreateMutexW, GetCurrentProcess, GetCurrentProcessId, GetCurrentThreadId,
};
use windows::Win32::UI::Controls::MARGINS;
use windows::Win32::UI::HiDpi::{
    GetDpiForMonitor, SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
    MDT_EFFECTIVE_DPI,
};
use windows::Win32::UI::Input::Ime::{
    ImmGetContext, ImmReleaseContext, ImmSetCompositionWindow, CFS_POINT, COMPOSITIONFORM,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, ReleaseCapture, SetActiveWindow, SetCapture, SetFocus, TrackMouseEvent, TME_LEAVE,
    TRACKMOUSEEVENT, VK_ESCAPE, VK_LBUTTON,
};
const WM_MOUSELEAVE: u32 = 0x02A3;
use windows::Win32::UI::Shell::{
    ShellExecuteW, Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE,
    NIM_MODIFY, NOTIFYICONDATAW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, BeginDeferWindowPos, CreatePopupMenu, CreateWindowExW, DeferWindowPos,
    DeregisterShellHookWindow, DestroyMenu, DestroyWindow, DispatchMessageW, EndDeferWindowPos,
    FindWindowW, GetClassNameW, GetCursorPos, GetForegroundWindow, GetMessageW, GetWindowLongW,
    GetWindowTextLengthW, GetWindowThreadProcessId, LoadCursorW, LoadIconW, PeekMessageW,
    PostMessageW, PostQuitMessage, RegisterClassW, KillTimer, RegisterShellHookWindow,
    RegisterWindowMessageW, SetCursor, SetForegroundWindow, SetTimer, SetWindowPos, ShowWindow,
    TrackPopupMenu, TranslateMessage, CS_DBLCLKS, CS_HREDRAW, CS_VREDRAW, GWL_EXSTYLE, HDWP,
    HMENU, HSHELL_WINDOWACTIVATED, HWND_NOTOPMOST, HWND_TOPMOST, IDC_ARROW, IDC_HAND, IDC_IBEAM,
    IsWindowVisible, MF_GRAYED, MF_SEPARATOR, MF_STRING, MSG, PM_REMOVE, SWP_NOACTIVATE,
    SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SW_HIDE, SW_SHOW, SW_SHOWMINNOACTIVE, SW_SHOWNA,
    TPM_RETURNCMD, WA_INACTIVE, WM_ACTIVATE, WM_CHAR,
    WM_CLOSE, WM_CONTEXTMENU, WM_DESTROY, WM_DPICHANGED, WM_ERASEBKGND, WM_IME_STARTCOMPOSITION,
    WM_KEYDOWN, HTTRANSPARENT, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE,
    WM_MOUSEWHEEL, WM_NCHITTEST, WM_NULL, WM_PAINT, WM_QUIT, WM_RBUTTONUP, WM_SIZE, WM_TIMER,
    WNDCLASSW, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

use crate::hook::{TriggerMode, WM_KITE_QUIT, WM_KITE_TOGGLE};
use crate::apps::WM_KITE_APPS_READY;
use crate::layout::{
    hit_test_panel, hit_test_topbar, pin_drop_spot, scroll_for_letter, DOCK_COL_EXTRA_W, PANEL_H,
    PANEL_W, TOPBAR_CAPSULE_H, TOPBAR_CAPSULE_PAD_TOP, TOPBAR_HOST_H, TOPBAR_HOST_PAD_X,
    TOPBAR_HOST_W, WINDOW_GAP,
};
use crate::model::{ActiveInput, AppState, DragGhost, HitTarget, RightTab};
use crate::render::Renderer;
use crate::tray::{TrayClickKind, WM_KITE_HIDE};
use crate::tray_proxy::WM_KITE_TRAY_UPDATED;

const TIMER_TICK_ID: usize = 1;
const TIMER_QUIT_ID: usize = 2;
const TIMER_HOLD_ID: usize = 7;
const TIMER_SUSPEND_ID: usize = 8;
const HOLD_MS: u32 = 420;
const SUSPEND_DELAY_MS: u32 = 2500;
const MAX_LOG_BYTES: u64 = 1024 * 1024;
const ANIM_OPEN_DURATION_MS: f32 = 230.0;
const ANIM_CLOSE_DURATION_MS: f32 = 170.0;
const HSHELL_FLASH: usize = 0x8006;
const HSHELL_RUDEAPPACTIVATED: usize = 0x8004;
const WM_KITE_TRAY: u32 = 0x8000 + 20;
const KITE_TRAY_ID: u32 = 1;
const KITE_TRAY_EXIT: usize = 1;
const KITE_TRAY_OPEN: usize = 2;
const KITE_TRAY_SETTINGS: usize = 3;
const KITE_TRAY_VERSION: usize = 4;
const KITE_VERSION: &str = env!("CARGO_PKG_VERSION");

static WM_SHELLHOOK: AtomicU32 = AtomicU32::new(0);
static WM_TASKBAR_CREATED: AtomicU32 = AtomicU32::new(0);
static PANEL_VISIBLE: AtomicBool = AtomicBool::new(false);
static PENDING_PINNED_SYNC: AtomicBool = AtomicBool::new(false);
static PENDING_CLIPBOARD_SYNC: AtomicBool = AtomicBool::new(false);
static LAST_TRAY_TOGGLE: OnceLock<std::sync::Mutex<Option<Instant>>> = OnceLock::new();

pub fn is_panel_visible() -> bool {
    PANEL_VISIBLE.load(Ordering::Acquire)
}

unsafe fn trim_self_working_set() {
    let _ = SetProcessWorkingSetSizeEx(
        GetCurrentProcess(),
        usize::MAX,
        usize::MAX,
        SETPROCESSWORKINGSETSIZEEX_FLAGS(0),
    );
}

/// 当 WebView2 就绪且面板当前不可见时，安排延迟进入低内存+挂起状态。
pub fn schedule_background_suspend_if_hidden() {
    if is_panel_visible() {
        return;
    }
    let topbar = CTX.with(|cell| cell.borrow().as_ref().map(|c| c.hwnd_topbar));
    if let Some(tb) = topbar {
        unsafe {
            let _ = SetTimer(tb, TIMER_SUSPEND_ID, SUSPEND_DELAY_MS, None);
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum AnimDir {
    Opening,
    Closing,
}

#[derive(Clone, Copy)]
struct PanelGeom {
    x: i32,
    /// 顶栏宿主窗口左边缘。宿主比主面板窄，水平居中于主面板。
    top_x: i32,
    topbar_y: i32,
    panel_y: i32,
    /// 宿主窗口尺寸（不是胶囊高度）。动画期间保持不变。
    top_w: i32,
    top_h: i32,
    pan_w: i32,
    pan_h: i32,
    slide_px: i32,
}

struct PanelAnim {
    dir: AnimDir,
    start: Instant,
    duration_ms: f32,
    from_offset: i32,
    to_offset: i32,
    last_offset: i32,
}

struct HoldPress {
    app_index: usize,
    x: f32,
    y: f32,
}

enum HoldUp {
    Launch { name: String, path: String },
    Dropped { path: Option<String>, topbar: HWND },
}

struct AppCtx {
    hwnd_topbar: HWND,
    hwnd_panel: HWND,
    visible: bool,
    current_dpi: f32,
    ui_scale: f32,
    effective_ui_scale: f32,
    dock_left: bool,
    dock_right: bool,
    last_mon: Option<RECT>,
    last_wa: Option<RECT>,
    show_instant: Option<Instant>,
    tray_menu_pid: Option<(u32, Instant)>,
    tick_half_sec: u32,
    geom: Option<PanelGeom>,
    anim: Option<PanelAnim>,
    dirty_during_anim: bool,
    hold: Option<HoldPress>,
    state: AppState,
    renderer: Renderer,
}

fn ease_out_quint(t: f32) -> f32 {
    let u = 1.0 - t.clamp(0.0, 1.0);
    1.0 - u * u * u * u * u
}

fn ease_exit(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * (0.35 + 0.65 * t)
}

fn scaled_anim_duration(base_ms: f32, from: i32, to: i32, full_slide: i32) -> f32 {
    let ratio = ((to - from).abs() as f32 / full_slide.abs().max(1) as f32).clamp(0.25, 1.0);
    base_ms * ratio.sqrt()
}

fn anim_sample(anim: &PanelAnim) -> (i32, f32) {
    let dur = anim.duration_ms.max(1.0);
    let t = (anim.start.elapsed().as_secs_f32() * 1000.0 / dur).clamp(0.0, 1.0);
    let e = match anim.dir {
        AnimDir::Opening => ease_out_quint(t),
        AnimDir::Closing => ease_exit(t),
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

fn log_file_path() -> &'static PathBuf {
    static PATH: OnceLock<PathBuf> = OnceLock::new();
    PATH.get_or_init(|| {
        let path = if let Ok(local) = std::env::var("LOCALAPPDATA") {
            let dir = PathBuf::from(local).join("Kite");
            if std::fs::create_dir_all(&dir).is_ok() {
                dir.join("kite.log")
            } else {
                PathBuf::from("kite.log")
            }
        } else if let Ok(exe) = std::env::current_exe() {
            exe.parent()
                .map(|p| p.join("kite.log"))
                .unwrap_or_else(|| PathBuf::from("kite.log"))
        } else {
            PathBuf::from("kite.log")
        };
        if let Ok(meta) = std::fs::metadata(&path) {
            if meta.len() > MAX_LOG_BYTES {
                let prev = path.with_extension("log.prev");
                let _ = std::fs::remove_file(&prev);
                let _ = std::fs::rename(&path, &prev);
            }
        }
        path
    })
}

pub fn log(msg: &str) {
    if let Ok(mut f) = OpenOptions::new()
        .create(true)
        .append(true)
        .open(log_file_path())
    {
        let _ = writeln!(f, "{}", msg);
    }
}

struct CliOpts {
    secs: u64,
    show_on_start: bool,
    silent: bool,
    post_update: bool,
}

fn parse_cli() -> CliOpts {
    let args: Vec<String> = std::env::args().collect();
    let mut opts = CliOpts {
        secs: 0, // 默认常驻，退出后立刻还原系统原状
        show_on_start: false,
        silent: false,
        post_update: false,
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
            "--silent" => {
                opts.silent = true;
            }
            "--post-update" => {
                opts.post_update = true;
            }
            _ => {}
        }
        i += 1;
    }
    opts
}

/// 顶栏只要客户区透明和禁用系统过渡。不要铺 Acrylic，也不要 DWM 圆角（会裁掉下拉卡）。
unsafe fn apply_topbar_frame(hwnd: HWND) {
    let margins = MARGINS {
        cxLeftWidth: -1,
        cxRightWidth: -1,
        cyTopHeight: -1,
        cyBottomHeight: -1,
    };
    let _ = DwmExtendFrameIntoClientArea(hwnd, &margins);

    let no_trans: i32 = 1;
    let _ = DwmSetWindowAttribute(
        hwnd,
        DWMWA_TRANSITIONS_FORCEDISABLED,
        &no_trans as *const _ as *const _,
        std::mem::size_of::<i32>() as u32,
    );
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

    // 禁用系统自带显隐过渡动画，避免与自定义滑动冲突闪烁
    let no_trans: i32 = 1;
    let _ = DwmSetWindowAttribute(
        hwnd,
        DWMWA_TRANSITIONS_FORCEDISABLED,
        &no_trans as *const _ as *const _,
        std::mem::size_of::<i32>() as u32,
    );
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
            .map(|c| c.current_dpi * c.effective_ui_scale)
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
    // 先主面板、再顶栏，让下拉卡留在主面板之上。
    let _ = SetWindowPos(hwnd_panel, insert_after, 0, 0, 0, 0, flags);
    let _ = SetWindowPos(hwnd_topbar, insert_after, 0, 0, 0, 0, flags);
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

unsafe fn place_panels_initial(geom: &PanelGeom, hwnd_topbar: HWND, hwnd_panel: HWND, offset: i32) {
    let flags = SWP_NOACTIVATE;
    // 先排主面板、再排顶栏，同为 HWND_TOPMOST，让顶栏留在主面板之上。
    let ok = BeginDeferWindowPos(2).ok().and_then(|mut hdwp: HDWP| {
        hdwp = DeferWindowPos(
            hdwp,
            hwnd_panel,
            HWND_TOPMOST,
            geom.x,
            geom.panel_y + offset,
            geom.pan_w,
            geom.pan_h,
            flags,
        )
        .ok()?;
        hdwp = DeferWindowPos(
            hdwp,
            hwnd_topbar,
            HWND_TOPMOST,
            geom.top_x,
            geom.topbar_y + offset,
            geom.top_w,
            geom.top_h,
            flags,
        )
        .ok()?;
        EndDeferWindowPos(hdwp).ok()
    });
    if ok.is_none() {
        let _ = SetWindowPos(
            hwnd_panel,
            HWND_TOPMOST,
            geom.x,
            geom.panel_y + offset,
            geom.pan_w,
            geom.pan_h,
            flags,
        );
        let _ = SetWindowPos(
            hwnd_topbar,
            HWND_TOPMOST,
            geom.top_x,
            geom.topbar_y + offset,
            geom.top_w,
            geom.top_h,
            flags,
        );
    }
}

unsafe fn move_panels_atomic(geom: &PanelGeom, hwnd_topbar: HWND, hwnd_panel: HWND, offset: i32) {
    let flags = SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE;
    let ok = BeginDeferWindowPos(2).ok().and_then(|mut hdwp: HDWP| {
        hdwp = DeferWindowPos(
            hdwp,
            hwnd_panel,
            HWND::default(),
            geom.x,
            geom.panel_y + offset,
            0,
            0,
            flags,
        )
        .ok()?;
        hdwp = DeferWindowPos(
            hdwp,
            hwnd_topbar,
            HWND::default(),
            geom.top_x,
            geom.topbar_y + offset,
            0,
            0,
            flags,
        )
        .ok()?;
        EndDeferWindowPos(hdwp).ok()
    });
    if ok.is_none() {
        let _ = SetWindowPos(
            hwnd_panel,
            HWND::default(),
            geom.x,
            geom.panel_y + offset,
            0,
            0,
            flags,
        );
        let _ = SetWindowPos(
            hwnd_topbar,
            HWND::default(),
            geom.top_x,
            geom.topbar_y + offset,
            0,
            0,
            flags,
        );
    }
}

fn is_animating() -> bool {
    CTX.with(|cell| {
        cell.borrow()
            .as_ref()
            .is_some_and(|ctx| ctx.anim.is_some())
    })
}

unsafe fn finish_open_anim(hwnd_topbar: HWND, hwnd_panel: HWND, geom: PanelGeom) {
    move_panels_atomic(&geom, hwnd_topbar, hwnd_panel, 0);
    let need_repaint = CTX.with(|cell| {
        if let Some(ctx) = cell.borrow_mut().as_mut() {
            ctx.anim = None;
            ctx.geom = Some(geom);
            std::mem::take(&mut ctx.dirty_during_anim)
        } else {
            false
        }
    });
    if need_repaint {
        invalidate_both_hwnds(hwnd_topbar, hwnd_panel);
    }
    let fg = GetForegroundWindow();
    if fg != hwnd_topbar && fg != hwnd_panel {
        force_foreground(hwnd_topbar);
        if topbar_webview::is_ready() {
            topbar_webview::focus_child(hwnd_topbar);
        }
    }
}

unsafe fn finish_close_anim(hwnd_topbar: HWND, hwnd_panel: HWND) {
    let _ = ShowWindow(hwnd_topbar, SW_HIDE);
    let _ = ShowWindow(hwnd_panel, SW_HIDE);
    let _ = KillTimer(hwnd_topbar, TIMER_TICK_ID);
    PANEL_VISIBLE.store(false, Ordering::Release);
    CTX.with(|cell| {
        if let Some(ctx) = cell.borrow_mut().as_mut() {
            ctx.visible = false;
            ctx.anim = None;
            ctx.dirty_during_anim = false;
            ctx.tray_menu_pid = None;
            ctx.state.hover_topbar = None;
            ctx.state.hover_panel = None;
            ctx.state.widget_launcher_open = false;
            ctx.renderer.release_targets();
        }
    });
    pinned_webview::push_raw_json(r#"{"type":"close_widget_launcher"}"#);
    pinned_webview::push_raw_json(r#"{"type":"close_power_menu"}"#);
    push_json_to_both_webviews(r#"{"type":"panel_visibility","visible":false}"#);
    topbar_webview::enter_background_low_mem();
    pinned_webview::enter_background_low_mem();
    apps::trim_memory_caches();
    let _ = SetTimer(hwnd_topbar, TIMER_SUSPEND_ID, SUSPEND_DELAY_MS, None);
    log("[hide] panels hidden (low-mem scheduled)");
}

unsafe fn tick_panel_anim() {
    let frame = CTX.with(|cell| {
        let mut guard = cell.borrow_mut();
        let ctx = guard.as_mut()?;
        let geom = ctx.geom.as_ref().copied()?;
        let anim = ctx.anim.as_mut()?;
        let (offset, t) = anim_sample(anim);
        let moved = offset != anim.last_offset;
        if moved {
            anim.last_offset = offset;
        }
        Some((
            ctx.hwnd_topbar,
            ctx.hwnd_panel,
            geom,
            offset,
            t,
            anim.dir,
            moved,
        ))
    });
    let Some((hwnd_topbar, hwnd_panel, geom, offset, t, dir, moved)) = frame else {
        return;
    };
    if moved && t < 1.0 {
        move_panels_atomic(&geom, hwnd_topbar, hwnd_panel, offset);
    }
    if t < 1.0 {
        return;
    }
    match dir {
        AnimDir::Opening => finish_open_anim(hwnd_topbar, hwnd_panel, geom),
        AnimDir::Closing => finish_close_anim(hwnd_topbar, hwnd_panel),
    }
}

fn compute_effective_ui_scale(
    wa: RECT,
    mon_dpi: f32,
    desired_scale: f32,
    dock_left: bool,
    dock_right: bool,
) -> f32 {
    let base_scale = (mon_dpi / 96.0).max(1.0);
    let desired_w = PANEL_W
        + if dock_left { DOCK_COL_EXTRA_W } else { 0.0 }
        + if dock_right { DOCK_COL_EXTRA_W } else { 0.0 };
    let desired_h = TOPBAR_CAPSULE_PAD_TOP + TOPBAR_CAPSULE_H + WINDOW_GAP + PANEL_H;
    let avail_w = ((wa.right - wa.left) as f32 / base_scale - 24.0).max(320.0);
    let avail_h = ((wa.bottom - wa.top) as f32 / base_scale - 24.0).max(320.0);
    let max_fit = (avail_w / desired_w).min(avail_h / desired_h);
    let desired = settings::clamp_ui_scale(desired_scale);
    desired.min(max_fit).clamp(0.75, 1.5)
}

fn compute_panel_geom(
    mon: RECT,
    wa: RECT,
    dpi: f32,
    left_aligned: bool,
    dock_left: bool,
    dock_right: bool,
) -> (f32, PanelGeom) {
    let scale = dpi / 96.0;
    let desired_w = PANEL_W
        + if dock_left { DOCK_COL_EXTRA_W } else { 0.0 }
        + if dock_right { DOCK_COL_EXTRA_W } else { 0.0 };
    let max_dip_w = (((wa.right - wa.left) as f32 / scale) - 24.0).max(PANEL_W);
    let effective_w = desired_w.min(max_dip_w);

    let host_w = ((effective_w + TOPBAR_HOST_PAD_X) * scale).round() as i32;
    let host_h = (TOPBAR_HOST_H * scale).round() as i32;
    let capsule_span = ((TOPBAR_CAPSULE_PAD_TOP + TOPBAR_CAPSULE_H) * scale).round() as i32;
    let gap_px = (WINDOW_GAP * scale).round() as i32;
    let pan_w = (effective_w * scale).round() as i32;
    let pan_h = (PANEL_H * scale).round() as i32;
    let margin = (12.0 * scale).round() as i32;

    // 锚定中间应用区（含底部组件收纳胶囊）的基准左边缘：
    // 无侧栏时从 base_x 开始；开启左侧大窗口只向左生长，开启右侧大窗口只向右生长，
    // 保证连点多个组件时中间应用列表与收纳胶囊的屏幕 X 坐标纹丝不动。
    let base_pan_w = (PANEL_W * scale).round() as i32;
    let extra_px = (DOCK_COL_EXTRA_W * scale).round() as i32;
    let base_x = if wa.left > mon.left {
        wa.left + margin
    } else if wa.right < mon.right {
        wa.right - margin - base_pan_w
    } else if left_aligned {
        wa.left + margin
    } else {
        wa.left + ((wa.right - wa.left) - base_pan_w) / 2
    };
    let mut x = if dock_left { base_x - extra_px } else { base_x };
    let min_x = wa.left + margin;
    let max_x = (wa.right - margin - pan_w).max(min_x);
    x = x.clamp(min_x, max_x);
    let top_x = x + (pan_w - host_w) / 2;

    let taskbar_top = wa.top > mon.top;
    let (topbar_y, panel_y) = if taskbar_top {
        let ty = wa.top + margin;
        (ty, ty + capsule_span + gap_px)
    } else {
        let py = wa.bottom - margin - pan_h;
        let ty = py - gap_px - capsule_span;
        if ty < wa.top + margin {
            let clamped_ty = wa.top + margin;
            (clamped_ty, clamped_ty + capsule_span + gap_px)
        } else {
            (ty, py)
        }
    };

    let slide_px = if taskbar_top {
        let panel_off = -(panel_y + pan_h - mon.top);
        let host_off = mon.top - (topbar_y + host_h);
        panel_off.min(host_off)
    } else {
        (mon.bottom - topbar_y).max(pan_h + host_h + gap_px)
    };

    let geom = PanelGeom {
        x,
        top_x,
        topbar_y,
        panel_y,
        top_w: host_w,
        top_h: host_h,
        pan_w,
        pan_h,
        slide_px,
    };
    (effective_w, geom)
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
            notify_toast::hide();
            // 从当前关闭进度反转动画为打开
            CTX.with(|cell| {
                let mut guard = cell.borrow_mut();
                let Some(ctx) = guard.as_mut() else {
                    return;
                };
                let Some(geom) = ctx.geom else {
                    return;
                };
                let from = ctx
                    .anim
                    .as_ref()
                    .map(|a| anim_sample(a).0)
                    .unwrap_or(geom.slide_px);
                let dur = scaled_anim_duration(ANIM_OPEN_DURATION_MS, from, 0, geom.slide_px);
                ctx.anim = Some(PanelAnim {
                    dir: AnimDir::Opening,
                    start: Instant::now(),
                    duration_ms: dur,
                    from_offset: from,
                    to_offset: 0,
                    last_offset: from,
                });
                ctx.show_instant = Some(Instant::now());
                ctx.tray_menu_pid = None;
            });
            return;
        }
        Some(false) => {
            notify_toast::hide();
        }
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
    let mut dock_left = false;
    let mut dock_right = false;
    let mut eff_scale = 1.0_f32;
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
        eff_scale = compute_effective_ui_scale(wa, dpi, ctx.ui_scale, ctx.dock_left, ctx.dock_right);
        ctx.effective_ui_scale = eff_scale;
        ctx.last_mon = Some(mon);
        ctx.last_wa = Some(wa);
        ctx.visible = true;
        ctx.show_instant = Some(Instant::now());
        ctx.tray_menu_pid = None;
        dock_left = ctx.dock_left;
        dock_right = ctx.dock_right;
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

    let eff_dpi = dpi * eff_scale;
    topbar_webview::set_zoom_factor(eff_scale as f64);
    pinned_webview::set_zoom_factor(eff_scale as f64);
    let (effective_w, geom) =
        compute_panel_geom(mon, wa, eff_dpi, left_aligned, dock_left, dock_right);
    let host_w = geom.top_w;
    let host_h = geom.top_h;
    let capsule_span = ((TOPBAR_CAPSULE_PAD_TOP + TOPBAR_CAPSULE_H) * (eff_dpi / 96.0)).round() as i32;
    let slide_px = geom.slide_px;
    CTX.with(|cell| {
        if let Some(ctx) = cell.borrow_mut().as_mut() {
            ctx.state.panel_width = effective_w;
        }
    });

    // 3) 先将双窗置于屏幕外并同步完成首帧离屏渲染，再启动计时器避免首帧卡顿
    PANEL_VISIBLE.store(true, Ordering::Release);
    let _ = KillTimer(hwnd_topbar, TIMER_SUSPEND_ID);
    let _ = SetTimer(hwnd_topbar, TIMER_TICK_ID, 500, None);
    place_panels_initial(&geom, hwnd_topbar, hwnd_panel, slide_px);
    topbar_webview::resume_for_foreground();
    pinned_webview::resume_for_foreground(is_pinned_tab_active());
    topbar_webview::resize_to_client(hwnd_topbar);
    pinned_webview::resize_to_panel(hwnd_panel, eff_dpi);
    push_json_to_both_webviews(r#"{"type":"panel_visibility","visible":true}"#);
    let _ = ShowWindow(hwnd_panel, SW_SHOWNA);
    let _ = ShowWindow(hwnd_topbar, SW_SHOWNA);
    invalidate_both_hwnds(hwnd_topbar, hwnd_panel);
    let _ = UpdateWindow(hwnd_panel);
    let _ = UpdateWindow(hwnd_topbar);
    force_foreground(hwnd_topbar);
    if topbar_webview::is_ready() {
        topbar_webview::focus_child(hwnd_topbar);
    }
    log(&format!(
        "[show] dpi={} left_aligned={} work=({},{},{},{}) topbar=({},{}) host={}x{} capsule={} panel=({},{}) running=[{}]",
        dpi,
        left_aligned,
        wa.left,
        wa.top,
        wa.right,
        wa.bottom,
        geom.top_x,
        geom.topbar_y,
        host_w,
        host_h,
        capsule_span,
        geom.x,
        geom.panel_y,
        running_summary
    ));

    CTX.with(|cell| {
        if let Some(ctx) = cell.borrow_mut().as_mut() {
            ctx.geom = Some(geom);
            ctx.dirty_during_anim = false;
            ctx.anim = Some(PanelAnim {
                dir: AnimDir::Opening,
                start: Instant::now(),
                duration_ms: ANIM_OPEN_DURATION_MS,
                from_offset: slide_px,
                to_offset: 0,
                last_offset: slide_px,
            });
        }
    });
    if PENDING_PINNED_SYNC.swap(false, Ordering::AcqRel) {
        sync_pinned_webview_data();
    }
    if PENDING_CLIPBOARD_SYNC.swap(false, Ordering::AcqRel) {
        push_clipboard_update();
    }
    request_pins_import_if_needed(hwnd_panel);
    controls::request_refresh();
    smtc::request_refresh();
    push_controls_update();
    push_smtc_update();
    push_sysmon_update();
}

/// 只有还没做过首次导入且未处于等待兜底状态时才读一次系统开始菜单；之后固定列表完全由 Kite 维护。
fn request_pins_import_if_needed(hwnd_panel: HWND) {
    let need = CTX.with(|cell| {
        cell.borrow()
            .as_ref()
            .map(|ctx| !ctx.state.pins_imported && !ctx.state.pins_awaiting_fallback)
            .unwrap_or(true)
    });
    if need {
        pins::request_initial_import(hwnd_panel.0 as isize);
    }
}

unsafe fn hide_panels() {
    CTX.with(|cell| {
        let mut guard = cell.borrow_mut();
        let Some(ctx) = guard.as_mut() else {
            return;
        };
        if !ctx.visible {
            return;
        }
        // 已在关闭动画中则忽略
        if matches!(ctx.anim.as_ref().map(|a| a.dir), Some(AnimDir::Closing)) {
            return;
        }
        let Some(geom) = ctx.geom else {
            return;
        };
        let from = ctx
            .anim
            .as_ref()
            .map(|a| anim_sample(a).0)
            .unwrap_or(0);
        let dur = scaled_anim_duration(ANIM_CLOSE_DURATION_MS, from, geom.slide_px, geom.slide_px);
        ctx.anim = Some(PanelAnim {
            dir: AnimDir::Closing,
            start: Instant::now(),
            duration_ms: dur,
            from_offset: from,
            to_offset: geom.slide_px,
            last_offset: from,
        });
        ctx.tray_menu_pid = None;
        ctx.hold = None;
        ctx.state.drag = None;
        ctx.state.hover_topbar = None;
        ctx.state.hover_panel = None;
    });
    overlay_tip::hide();
    dismiss_popovers_on("both");
}

/// 同步独立置顶 Tooltip / Toast 浮层窗口：保证底栏悬停提示与 Toast 永远浮在 WebView2 之上。
unsafe fn sync_overlay_tip() {
    use windows::Win32::Graphics::Gdi::ClientToScreen;
    let req = CTX.with(|cell| {
        let guard = cell.borrow();
        let ctx = guard.as_ref()?;
        if !ctx.visible || matches!(ctx.anim.as_ref().map(|a| a.dir), Some(AnimDir::Closing)) {
            return None;
        }
        let eff_dpi = ctx.current_dpi.max(96.0) * ctx.effective_ui_scale;
        let scale = eff_dpi / 96.0;
        let mut origin = POINT { x: 0, y: 0 };
        let _ = ClientToScreen(ctx.hwnd_panel, &mut origin);
        let panel_w_px = (ctx.state.panel_width * scale).round() as i32;
        let min_x = origin.x + (8.0 * scale).round() as i32;
        let max_x = origin.x + panel_w_px - (8.0 * scale).round() as i32;

        match ctx.state.hover_panel {
            Some(HitTarget::TrayItem(idx)) => {
                let l = layout::compute_panel_layout(&ctx.state);
                if let (Some((_, tr)), Some(app)) = (
                    l.tray_items.iter().find(|(i, _)| *i == idx),
                    ctx.state.running_apps.get(idx),
                ) {
                    let label = app
                        .name
                        .trim()
                        .replace("\r\n", "\n")
                        .replace('\r', "\n");
                    if !label.is_empty() {
                        let center_x = origin.x + (((tr.left + tr.right) * 0.5) * scale).round() as i32;
                        let anchor_y = origin.y + ((tr.top - 6.0) * scale).round() as i32;
                        return Some(overlay_tip::OverlayRequest {
                            screen_x: i32::MIN,
                            screen_y: anchor_y,
                            anchor_center_x: center_x,
                            min_screen_x: min_x,
                            max_screen_x: max_x,
                            text: label,
                            theme: ctx.state.theme,
                            dpi: eff_dpi,
                            is_toast: false,
                        });
                    }
                }
            }
            Some(HitTarget::TrayScrollPrev) => {
                let l = layout::compute_panel_layout(&ctx.state);
                if let Some(tr) = l.tray_prev_btn {
                    if l.tray_hidden_left > 0 {
                        let center_x = origin.x + (((tr.left + tr.right) * 0.5) * scale).round() as i32;
                        let anchor_y = origin.y + ((tr.top - 6.0) * scale).round() as i32;
                        return Some(overlay_tip::OverlayRequest {
                            screen_x: i32::MIN,
                            screen_y: anchor_y,
                            anchor_center_x: center_x,
                            min_screen_x: min_x,
                            max_screen_x: max_x,
                            text: format!("向前翻看（左侧还有 {} 个，支持滚轮）", l.tray_hidden_left),
                            theme: ctx.state.theme,
                            dpi: eff_dpi,
                            is_toast: false,
                        });
                    }
                }
            }
            Some(HitTarget::TrayScrollNext) => {
                let l = layout::compute_panel_layout(&ctx.state);
                if let Some(tr) = l.tray_next_btn {
                    if l.tray_hidden_right > 0 {
                        let center_x = origin.x + (((tr.left + tr.right) * 0.5) * scale).round() as i32;
                        let anchor_y = origin.y + ((tr.top - 6.0) * scale).round() as i32;
                        return Some(overlay_tip::OverlayRequest {
                            screen_x: i32::MIN,
                            screen_y: anchor_y,
                            anchor_center_x: center_x,
                            min_screen_x: min_x,
                            max_screen_x: max_x,
                            text: format!("向后翻看（右侧还有 {} 个，支持滚轮）", l.tray_hidden_right),
                            theme: ctx.state.theme,
                            dpi: eff_dpi,
                            is_toast: false,
                        });
                    }
                }
            }
            _ => {}
        }

        if let Some((msg, _)) = &ctx.state.toast {
            let clean = msg.trim();
            if !clean.is_empty() {
                let center_x = origin.x + panel_w_px / 2;
                let anchor_y = origin.y + ((PANEL_H - 64.0) * scale).round() as i32;
                return Some(overlay_tip::OverlayRequest {
                    screen_x: i32::MIN,
                    screen_y: anchor_y,
                    anchor_center_x: center_x,
                    min_screen_x: min_x,
                    max_screen_x: max_x,
                    text: clean.to_string(),
                    theme: ctx.state.theme,
                    dpi: eff_dpi,
                    is_toast: true,
                });
            }
        }

        None
    });

    match req {
        Some(r) => overlay_tip::show(r),
        None => overlay_tip::hide(),
    }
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
fn load_icons(paths: &[String]) {
    for path in paths {
        if !crate::apps::icon_is_cached(path) {
            let _ = crate::apps::icon_for(path);
        }
    }
}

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

pub fn is_pinned_tab_active() -> bool {
    CTX.with(|cell| {
        cell.borrow()
            .as_ref()
            .map(|c| c.state.right_tab == RightTab::Pinned)
            .unwrap_or(true)
    })
}

pub fn sync_pinned_webview_data() {
    if !is_panel_visible() && (pinned_webview::is_suspended() || topbar_webview::is_suspended()) {
        PENDING_PINNED_SYNC.store(true, Ordering::Release);
        return;
    }
    CTX.with(|cell| {
        if let Some(ctx) = cell.borrow().as_ref() {
            unsafe {
                pinned_webview::push_init_data(&ctx.state);
            }
        }
    });
    push_topbar_apps();
}

/// 将当前 Kite 版本号推送给顶栏（用于在左上角 Logo 下方展示）。
pub fn push_topbar_meta() {
    let json = format!(r#"{{"type":"topbar_meta","version":"{KITE_VERSION}"}}"#);
    topbar_webview::push_raw_json(&json);
}

/// 将本机真实应用清单推送给顶栏搜索框，避免前端硬编码默认应用列表。
pub fn push_topbar_apps() {
    let json = CTX.with(|cell| {
        let guard = cell.borrow();
        let ctx = guard.as_ref()?;
        let mut seen = std::collections::HashSet::new();
        let mut out = String::from(r#"{"type":"init_topbar_apps","apps":["#);
        let mut first = true;
        let mut push_one = |id: &str, name: &str, path: &str| {
            if !seen.insert(id.to_string()) {
                return;
            }
            if !first {
                out.push(',');
            }
            first = false;
            out.push_str(&format!(
                r#"{{"id":{},"name":{},"path":{},"iconUrl":"#,
                escape_json_str(id),
                escape_json_str(name),
                escape_json_str(path)
            ));
            match apps::icon_url_for(path) {
                Some(url) => out.push_str(&escape_json_str(&url)),
                None => out.push_str("null"),
            }
            out.push('}');
        };
        for app in &ctx.state.installed_apps {
            let id = pins::lnk_key(&app.lnk_path);
            push_one(&id, &app.name, &app.lnk_path);
        }
        for pin in &ctx.state.start_pins {
            push_one(&pin.key, &pin.name, &pin.target);
        }
        out.push_str("]}");
        Some(out)
    });
    if let Some(payload) = json {
        topbar_webview::push_raw_json(&payload);
    }
}

pub fn apply_pinned_layout_from_webview(groups: Vec<model::PinLayoutGroup>) {
    let res = CTX.with(|cell| {
        let mut guard = cell.borrow_mut();
        let ctx = guard.as_mut()?;
        ctx.state.apply_pinned_layout(groups);
        Some((ctx.hwnd_topbar, ctx.hwnd_panel))
    });
    let Some((tb, pn)) = res else {
        return;
    };
    sync_pinned_webview_data();
    unsafe {
        invalidate_both_hwnds(tb, pn);
    }
}

pub fn unpin_from_webview(keys: Vec<String>) {
    let res = CTX.with(|cell| {
        let mut guard = cell.borrow_mut();
        let ctx = guard.as_mut()?;
        ctx.state.unpin_keys(&keys);
        Some((ctx.hwnd_topbar, ctx.hwnd_panel))
    });
    let Some((tb, pn)) = res else {
        return;
    };
    sync_pinned_webview_data();
    unsafe {
        invalidate_both_hwnds(tb, pn);
    }
}

pub fn pin_from_webview(apps: Vec<model::PinLayoutApp>) {
    let res = CTX.with(|cell| {
        let mut guard = cell.borrow_mut();
        let ctx = guard.as_mut()?;
        let added = ctx.state.pin_apps(&apps);
        if added > 0 {
            ctx.state.show_toast(format!("已固定 {added} 个应用"));
        }
        Some((ctx.hwnd_topbar, ctx.hwnd_panel))
    });
    let Some((tb, pn)) = res else {
        return;
    };
    sync_pinned_webview_data();
    unsafe {
        invalidate_both_hwnds(tb, pn);
    }
}

/// 从固定分区 WebView 启动应用；`admin` 走系统 `runas`，每个应用各弹一次 UAC。
pub fn launch_from_webview(hwnd: HWND, paths: &[String], admin: bool) {
    let mut failed = Vec::new();
    for path in paths {
        let ok = unsafe { shell_launch(hwnd, path, admin) };
        if !ok {
            log(&format!("[pinned] launch failed admin={admin} path={path}"));
            failed.push(path.clone());
        }
    }
    if failed.is_empty() {
        return;
    }
    let res = CTX.with(|cell| {
        let mut guard = cell.borrow_mut();
        let ctx = guard.as_mut()?;
        let msg = if admin {
            format!("{} 个应用没有以管理员身份启动（可能取消了系统确认）", failed.len())
        } else {
            format!("{} 个应用没能启动", failed.len())
        };
        ctx.state.show_toast(msg);
        Some((ctx.hwnd_topbar, ctx.hwnd_panel))
    });
    if let Some((tb, pn)) = res {
        unsafe {
            invalidate_both_hwnds(tb, pn);
        }
    }
}

/// 在资源管理器里打开文件所在位置并选中它。
pub fn open_location_from_webview(hwnd: HWND, path: &str) {
    if path.trim().is_empty() || path.to_lowercase().starts_with("shell:") {
        return;
    }
    let params = format!("/select,\"{}\"", path.trim());
    let w_verb = wide("open");
    let w_exe = wide("explorer.exe");
    let w_params = wide(&params);
    unsafe {
        let _ = ShellExecuteW(
            hwnd,
            PCWSTR(w_verb.as_ptr()),
            PCWSTR(w_exe.as_ptr()),
            PCWSTR(w_params.as_ptr()),
            PCWSTR::null(),
            SW_SHOW,
        );
    }
}

/// 前端已接管页签切换；原生侧固定停在「固定分区」，让 WebView 一直覆盖右侧区域。
pub fn webview_took_over_tabs() {
    let panel = CTX.with(|cell| {
        let mut guard = cell.borrow_mut();
        let ctx = guard.as_mut()?;
        ctx.state.right_tab = RightTab::Pinned;
        Some(ctx.hwnd_panel)
    });
    unsafe {
        pinned_webview::set_visible(true);
        if let Some(panel) = panel {
            let _ = InvalidateRect(panel, None, false);
        }
    }
}

/// 来自任意 WebView2 的主题或语言偏好变更同步到原生主面板及另一侧 WebView2。
pub fn apply_prefs_from_webview(
    source: &str,
    theme: &str,
    resolved_theme: &str,
    locale: &str,
    resolved_locale: &str,
) {
    let next_theme = model::ThemeKind::from_str(resolved_theme);
    let next_locale = model::LocaleKind::from_str(resolved_locale);

    let hwnds = CTX.with(|cell| {
        let mut guard = cell.borrow_mut();
        let ctx = guard.as_mut()?;
        ctx.state.theme = next_theme;
        ctx.state.locale = next_locale;
        Some((ctx.hwnd_topbar, ctx.hwnd_panel))
    });

    if let Some((tb, pn)) = hwnds {
        unsafe {
            let dark_mode: i32 = if next_theme == model::ThemeKind::Dark { 1 } else { 0 };
            let _ = DwmSetWindowAttribute(
                pn,
                DWMWA_USE_IMMERSIVE_DARK_MODE,
                &dark_mode as *const _ as *const _,
                std::mem::size_of::<i32>() as u32,
            );
            let backdrop = if next_theme == model::ThemeKind::Bauhaus {
                DWMSBT_NONE
            } else {
                DWMSBT_TRANSIENTWINDOW
            };
            let _ = DwmSetWindowAttribute(
                pn,
                DWMWA_SYSTEMBACKDROP_TYPE,
                &backdrop as *const _ as *const _,
                std::mem::size_of_val(&backdrop) as u32,
            );
            invalidate_both_hwnds(tb, pn);
        }
    }

    if source != "topbar" {
        topbar_webview::push_prefs(theme, resolved_theme, locale, resolved_locale);
    }
    if source != "pinned" {
        pinned_webview::push_prefs(theme, resolved_theme, locale, resolved_locale);
    }
    notify_toast::set_theme(next_theme);
}

const WM_KITE_WEBVIEW_PUSH: u32 = 0x8000 + 8;

static PENDING_WEBVIEW_PUSH: OnceLock<std::sync::Mutex<Vec<String>>> = OnceLock::new();

fn enqueue_webview_push(panel_hwnd_raw: isize, json: String) {
    let q = PENDING_WEBVIEW_PUSH.get_or_init(|| std::sync::Mutex::new(Vec::new()));
    if let Ok(mut guard) = q.lock() {
        guard.push(json);
    }
    unsafe {
        let _ = windows::Win32::UI::WindowsAndMessaging::PostMessageW(
            HWND(panel_hwnd_raw as *mut _),
            WM_KITE_WEBVIEW_PUSH,
            WPARAM(0),
            LPARAM(0),
        );
    }
}

fn drain_webview_push_queue() {
    let Some(q) = PENDING_WEBVIEW_PUSH.get() else {
        return;
    };
    let items: Vec<String> = match q.lock() {
        Ok(mut guard) => std::mem::take(&mut *guard),
        Err(_) => return,
    };
    for json in items {
        push_json_to_both_webviews(&json);
    }
}

pub fn dismiss_popovers_on(target: &str) {
    const MSG: &str = r#"{"type":"dismiss_popovers"}"#;
    match target {
        "topbar" => topbar_webview::push_raw_json(MSG),
        "pinned" => pinned_webview::push_raw_json(MSG),
        _ => push_json_to_both_webviews(MSG),
    }
}

fn serialize_wifi_networks(items: &[network::WifiNetworkItem], error: Option<&str>) -> String {
    let mut out = String::from(r#"{"type":"wifi_networks_update","items":["#);
    for (idx, it) in items.iter().enumerate() {
        if idx > 0 {
            out.push(',');
        }
        out.push_str(&format!(
            r#"{{"ssid":{},"signal":{},"secured":{},"connected":{},"hasProfile":{},"auth":{}}}"#,
            escape_json_str(&it.ssid),
            it.signal,
            it.secured,
            it.connected,
            it.has_profile,
            escape_json_str(&it.auth)
        ));
    }
    out.push_str(r#"],"error":"#);
    match error {
        Some(e) => out.push_str(&escape_json_str(e)),
        None => out.push_str("null"),
    }
    out.push('}');
    out
}

fn serialize_bluetooth_devices(items: &[network::BluetoothDeviceItem]) -> String {
    let mut out = String::from(r#"{"type":"bluetooth_devices_update","items":["#);
    for (idx, it) in items.iter().enumerate() {
        if idx > 0 {
            out.push(',');
        }
        out.push_str(&format!(
            r#"{{"id":{},"name":{},"connected":{},"kind":{},"isLe":{}}}"#,
            escape_json_str(&it.id),
            escape_json_str(&it.name),
            it.connected,
            escape_json_str(&it.kind),
            it.is_le
        ));
    }
    out.push_str("]}");
    out
}

fn spawn_wifi_refresh(panel_raw: isize, trigger_scan: bool) {
    std::thread::spawn(move || {
        match network::list_wifi_networks(trigger_scan) {
            Ok(items) => enqueue_webview_push(panel_raw, serialize_wifi_networks(&items, None)),
            Err(err) => enqueue_webview_push(panel_raw, serialize_wifi_networks(&[], Some(&err))),
        }
        if trigger_scan {
            std::thread::sleep(std::time::Duration::from_millis(1800));
            if let Ok(items) = network::list_wifi_networks(false) {
                enqueue_webview_push(panel_raw, serialize_wifi_networks(&items, None));
            }
        }
    });
}

fn spawn_bluetooth_refresh(panel_raw: isize) {
    std::thread::spawn(move || {
        let items = network::list_bluetooth_devices();
        enqueue_webview_push(panel_raw, serialize_bluetooth_devices(&items));
    });
}

/// 收到来自三路通知源的消息：过滤前台活跃应用，补全图标与托盘句柄，并在屏幕正下方弹出迷你灵动胶囊。
unsafe fn handle_incoming_notifications() {
    let items = notify_toast::drain_incoming();
    let kite_visible = CTX.with(|cell| cell.borrow().as_ref().is_some_and(|ctx| ctx.visible));
    if items.is_empty() || !notify_toast::is_enabled() || notify_toast::is_dnd() || kite_visible {
        return;
    }

    let fg = GetForegroundWindow();
    let mut fg_pid = 0u32;
    if !fg.0.is_null() {
        GetWindowThreadProcessId(fg, Some(&mut fg_pid));
    }
    let fg_exe = if fg_pid != 0 {
        tray::process_exe_path(fg_pid).map(|p| p.to_lowercase())
    } else {
        None
    };

    for mut notif in items {
        if let Some(pid) = notif.pid {
            if pid == fg_pid && fg_pid != 0 {
                continue;
            }
        }
        if let Some(ref fexe) = fg_exe {
            if fexe == &notif.app_key {
                continue;
            }
            if let Some(stem) = std::path::Path::new(fexe).file_stem().and_then(|s| s.to_str()) {
                if stem.eq_ignore_ascii_case(&notif.app_name) {
                    continue;
                }
            }
        }

        // 在底栏最小化程序清单中匹配对应 RunningAppIcon（拿到真实图标与精准唤醒句柄）
        let matched = CTX.with(|cell| {
            let guard = cell.borrow();
            let ctx = guard.as_ref()?;
            let key_low = notif.app_key.to_lowercase();
            let name_low = notif.app_name.to_lowercase();
            ctx.state
                .running_apps
                .iter()
                .find(|a| {
                    notif.pid.is_some_and(|p| a.pid != 0 && a.pid == p)
                        || (!a.exe_path.is_empty() && a.exe_path.to_lowercase() == key_low)
                        || a.name.to_lowercase().contains(&name_low)
                        || name_low.contains(&a.name.lines().next().unwrap_or("").trim().to_lowercase())
                })
                .cloned()
        });

        if let Some(app) = matched {
            if app.pid != 0 && app.pid == fg_pid {
                continue;
            }
            if notif.icon.is_none() {
                notif.icon = app.icon.clone();
            }
            if notif.pid.is_none() && app.pid != 0 {
                notif.pid = Some(app.pid);
            }
            notif.tray_app = Some(app);
        }

        // 仅当软件已最小化或隐藏到托盘（无未最小化的可见任务栏主窗口）时才弹底部通知
        if has_unminimized_taskbar_window(notif.pid, &notif.app_key) {
            log(&format!(
                "[notify] skip toast (window not minimized): app='{}' pid={:?}",
                notif.app_name, notif.pid
            ));
            continue;
        }

        notify_toast::present(notif);
    }
}

/// 判断目标进程（或同 exe 进程）是否存在至少一个“可见且未最小化”的顶级任务栏主窗口。
/// 若存在，说明软件正打开在桌面上，任务栏自身会闪烁提醒，无需再弹底部通知。
unsafe fn has_unminimized_taskbar_window(pid: Option<u32>, exe_key: &str) -> bool {
    let target_pid = pid.unwrap_or(0);
    let key_low = exe_key.trim().to_lowercase();
    if target_pid == 0 && key_low.is_empty() {
        return false;
    }
    struct Ctx {
        target_pid: u32,
        key_low: String,
        found_open: bool,
    }
    unsafe extern "system" fn cb(hwnd: HWND, lp: LPARAM) -> windows::Win32::Foundation::BOOL {
        use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
        use windows::Win32::UI::WindowsAndMessaging::{
            GetWindow, GetWindowRect, IsIconic, GW_OWNER, WS_EX_APPWINDOW,
        };
        let ctx = &mut *(lp.0 as *mut Ctx);
        if !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() {
            return true.into();
        }
        let ex = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
        if (ex & WS_EX_TOOLWINDOW.0) != 0 {
            return true.into();
        }
        let owner = GetWindow(hwnd, GW_OWNER).unwrap_or_default();
        if !owner.0.is_null() && (ex & WS_EX_APPWINDOW.0) == 0 {
            return true.into();
        }
        let mut rc = RECT::default();
        if GetWindowRect(hwnd, &mut rc).is_err()
            || (rc.right - rc.left) < 120
            || (rc.bottom - rc.top) < 80
        {
            return true.into();
        }
        let mut cloaked: u32 = 0;
        let _ = DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED,
            &mut cloaked as *mut _ as *mut _,
            std::mem::size_of::<u32>() as u32,
        );
        if cloaked != 0 {
            return true.into();
        }

        let mut wp = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut wp));
        if wp == 0 {
            return true.into();
        }
        let matched = (ctx.target_pid != 0 && wp == ctx.target_pid)
            || (!ctx.key_low.is_empty()
                && tray::process_exe_path(wp)
                    .map(|p| p.to_lowercase() == ctx.key_low)
                    .unwrap_or(false));
        if matched {
            ctx.found_open = true;
            return false.into();
        }
        true.into()
    }
    let mut ctx = Ctx {
        target_pid,
        key_low,
        found_open: false,
    };
    let _ = windows::Win32::UI::WindowsAndMessaging::EnumWindows(
        Some(cb),
        LPARAM(&mut ctx as *mut _ as isize),
    );
    ctx.found_open
}

/// 点击屏幕底部通知胶囊主体时唤醒对应后台应用窗口。
fn activate_notification_app(
    tray_app: Option<tray::RunningAppIcon>,
    pid: Option<u32>,
    app_name: String,
) {
    let panel_raw = CTX
        .with(|c| c.borrow().as_ref().map(|x| x.hwnd_panel.0 as isize))
        .unwrap_or(0);
    if let Some(app) = tray_app {
        tray::fire_tray_action(panel_raw, app, TrayClickKind::Left);
        return;
    }
    unsafe {
        if let Some(target_pid) = pid {
            if let Some(w) = find_main_window_by_pid(target_pid) {
                let _ = ShowWindow(w, windows::Win32::UI::WindowsAndMessaging::SW_RESTORE);
                let _ = SetForegroundWindow(w);
                return;
            }
        }
        // 按应用名在已枚举窗口中尝试匹配唤醒
        let name_low = app_name.to_lowercase();
        let matched = CTX.with(|cell| {
            let guard = cell.borrow();
            let ctx = guard.as_ref()?;
            ctx.state
                .running_apps
                .iter()
                .find(|a| a.name.to_lowercase().contains(&name_low))
                .cloned()
        });
        if let Some(app) = matched {
            tray::fire_tray_action(panel_raw, app, TrayClickKind::Left);
        }
    }
}

unsafe fn find_main_window_by_pid(target_pid: u32) -> Option<HWND> {
    struct Ctx {
        pid: u32,
        found: Option<HWND>,
    }
    unsafe extern "system" fn cb(hwnd: HWND, lp: LPARAM) -> windows::Win32::Foundation::BOOL {
        let ctx = &mut *(lp.0 as *mut Ctx);
        let mut p = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut p));
        if p == ctx.pid && IsWindowVisible(hwnd).as_bool() {
            ctx.found = Some(hwnd);
            return false.into();
        }
        true.into()
    }
    let mut ctx = Ctx {
        pid: target_pid,
        found: None,
    };
    let _ = windows::Win32::UI::WindowsAndMessaging::EnumWindows(
        Some(cb),
        LPARAM(&mut ctx as *mut _ as isize),
    );
    ctx.found
}

unsafe fn emit_flash_notification_for_hwnd(target: HWND) {
    let mut pid = 0u32;
    GetWindowThreadProcessId(target, Some(&mut pid));
    if pid == 0 || pid == windows::Win32::System::Threading::GetCurrentProcessId() {
        return;
    }
    let fg = GetForegroundWindow();
    let mut fg_pid = 0u32;
    if !fg.0.is_null() {
        GetWindowThreadProcessId(fg, Some(&mut fg_pid));
    }
    if pid == fg_pid {
        return;
    }
    let exe_path = tray::process_exe_path(pid).unwrap_or_default();
    let app_key = if !exe_path.is_empty() {
        exe_path.to_lowercase()
    } else {
        format!("pid:{pid}")
    };
    if !notify_toast::should_emit_flash_toast(&app_key) {
        return;
    }
    let panel_raw = CTX
        .with(|c| c.borrow().as_ref().map(|x| x.hwnd_panel.0 as isize))
        .unwrap_or(0);
    if panel_raw == 0 {
        return;
    }
    let app_name = CTX
        .with(|cell| {
            let guard = cell.borrow();
            let ctx = guard.as_ref()?;
            ctx.state
                .running_apps
                .iter()
                .find(|a| a.pid == pid || (!exe_path.is_empty() && a.exe_path.eq_ignore_ascii_case(&exe_path)))
                .map(|a| a.name.lines().next().unwrap_or(&a.name).trim().to_string())
        })
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| {
            std::path::Path::new(&exe_path)
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("后台应用")
                .to_string()
        });
    notify_toast::enqueue_notification(
        panel_raw,
        notify_toast::IncomingNotification {
            app_key,
            app_name,
            preview: "收到新消息".to_string(),
            pid: Some(pid),
            icon: None,
            tray_app: None,
        },
    );
}

pub fn push_settings_state_public() {
    push_settings_state(false, None);
}

pub fn push_update_state_public() {
    let cfg = settings::load_settings();
    let json = updater::snapshot_json(&cfg.skipped_update_tag);
    pinned_webview::push_raw_json(&json);
}

fn push_settings_state(toggle_modal: bool, error: Option<&str>) {
    let cfg = settings::load_settings();
    let auto_start = settings::is_auto_start_enabled();
    let ty = if toggle_modal {
        "toggle_settings_modal"
    } else {
        "settings_state"
    };
    let err_json = match error {
        Some(e) => escape_json_str(e),
        None => "null".to_string(),
    };
    let (display_dpi, display_scale, effective_ui_scale) = CTX.with(|cell| {
        let guard = cell.borrow();
        let dpi = guard
            .as_ref()
            .map(|c| c.current_dpi.max(96.0))
            .unwrap_or(96.0);
        let eff = guard
            .as_ref()
            .map(|c| c.effective_ui_scale)
            .unwrap_or(cfg.ui_scale);
        (dpi.round() as u32, ((dpi * 100.0) / 96.0).round() as u32, eff)
    });
    let json = format!(
        r#"{{"type":"{ty}","autoStart":{auto_start},"replaceStartMenu":{},"notifyToastEnabled":{},"onboardingCompleted":{},"version":"{KITE_VERSION}","displayDpi":{display_dpi},"displayScale":{display_scale},"uiScale":{:.2},"effectiveUiScale":{:.2},"error":{err_json}}}"#,
        cfg.replace_start_menu, cfg.notify_toast_enabled, cfg.onboarding_completed, cfg.ui_scale, effective_ui_scale
    );
    pinned_webview::push_raw_json(&json);
}

/// 顶栏点击风筝 Logo 时，通知右侧面板回到固定分区首页并关闭浮层。
pub fn navigate_home_from_topbar() {
    pinned_webview::push_navigate_home();
}

/// 跨双 WebView2 转发组件布局/数据同步与拖拽热区状态，并在 layout 通道变更时落盘持久化。
pub fn relay_widget_message(source: &str, kind: &str, raw_json: &str) {
    if kind == "sync" && is_layout_sync_json(raw_json) {
        save_widgets_layout_json(raw_json);
    }
    if source != "topbar" {
        topbar_webview::push_raw_json(raw_json);
    }
    if source != "pinned" {
        pinned_webview::push_raw_json(raw_json);
    }
}

fn widgets_layout_path() -> Option<std::path::PathBuf> {
    let local = std::env::var("LOCALAPPDATA").ok()?;
    Some(std::path::PathBuf::from(local).join("Kite").join("widgets_layout.json"))
}

fn is_layout_sync_json(raw_json: &str) -> bool {
    let Some(topbar_webview::JsonVal::Obj(obj)) = topbar_webview::parse_json(raw_json) else {
        return false;
    };
    matches!(
        topbar_webview::obj_get(&obj, "channel"),
        Some(topbar_webview::JsonVal::Str(ch)) if ch == "layout"
    )
}

fn parse_dock_flags_from_layout_json(raw_json: &str) -> (bool, bool) {
    let Some(topbar_webview::JsonVal::Obj(obj)) = topbar_webview::parse_json(raw_json) else {
        return (false, false);
    };
    let Some(topbar_webview::JsonVal::Obj(items)) = topbar_webview::obj_get(&obj, "items") else {
        return (false, false);
    };
    let mut has_left = false;
    let mut has_right = false;
    for (_, val) in items {
        let topbar_webview::JsonVal::Obj(entry) = val else {
            continue;
        };
        let enabled = matches!(
            topbar_webview::obj_get(entry, "enabled"),
            Some(topbar_webview::JsonVal::Bool(true))
        );
        if !enabled {
            continue;
        }
        if let Some(topbar_webview::JsonVal::Str(dock)) = topbar_webview::obj_get(entry, "dock") {
            if dock == "left" {
                has_left = true;
            } else if dock == "right" {
                has_right = true;
            }
        }
    }
    (has_left, has_right)
}

fn load_widgets_layout_json() -> Option<String> {
    let path = widgets_layout_path()?;
    std::fs::read_to_string(path).ok().filter(|s| is_layout_sync_json(s))
}

fn save_widgets_layout_json(raw_json: &str) {
    let Some(path) = widgets_layout_path() else {
        return;
    };
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Err(e) = std::fs::write(&path, raw_json) {
        crate::log(&format!("[widgets] save layout failed: {e}"));
    }
}

pub fn push_saved_widgets_layout(target: &str) {
    let Some(raw) = load_widgets_layout_json() else {
        return;
    };
    match target {
        "topbar" => topbar_webview::push_raw_json(&raw),
        "pinned" => pinned_webview::push_raw_json(&raw),
        _ => push_json_to_both_webviews(&raw),
    }
}

fn push_json_to_both_webviews(json: &str) {
    topbar_webview::push_raw_json(json);
    pinned_webview::push_raw_json(json);
}

pub(crate) unsafe fn handle_power_action(action_str: &str) {
    let Some(action) = power::PowerAction::parse(action_str) else {
        log(&format!("[power] unknown action: {action_str}"));
        return;
    };
    hide_panels();
    if let Err(err) = power::execute(action) {
        log(&format!("[power] {} failed: {err}", action.label()));
        let hwnds = CTX.with(|cell| {
            let mut guard = cell.borrow_mut();
            let ctx = guard.as_mut()?;
            ctx.state
                .show_toast(format!("{}失败：{}", action.label(), err));
            Some((ctx.hwnd_topbar, ctx.hwnd_panel))
        });
        if let Some((tb, pn)) = hwnds {
            invalidate_both_hwnds(tb, pn);
        }
    }
}

pub(crate) fn escape_json_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str(r#"\""#),
            '\\' => out.push_str(r#"\\"#),
            '\n' => out.push_str(r#"\n"#),
            '\r' => out.push_str(r#"\r"#),
            '\t' => out.push_str(r#"\t"#),
            c if (c as u32) < 0x20 => out.push_str(&format!(r#"\u{:04x}"#, c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

pub fn push_clipboard_update() {
    if !is_panel_visible() && (pinned_webview::is_suspended() || topbar_webview::is_suspended()) {
        PENDING_CLIPBOARD_SYNC.store(true, Ordering::Release);
        return;
    }
    let items = clipboard::snapshot();
    let mut json = String::from(r#"{"type":"clipboard_update","items":["#);
    for (idx, it) in items.iter().enumerate() {
        if idx > 0 {
            json.push(',');
        }
        json.push_str(&format!(
            r#"{{"id":"cb_{}","text":{},"timestamp":{}}}"#,
            it.id,
            escape_json_str(&it.text),
            it.timestamp_ms
        ));
    }
    json.push_str("]}");
    push_json_to_both_webviews(&json);
}

pub unsafe fn push_sysmon_update() {
    let snap = sysmon::sample();
    let json = format!(
        r#"{{"type":"sysmon_update","cpuPercent":{:.1},"memUsedGb":{:.1},"memTotalGb":{:.1},"memPercent":{:.1},"cores":{},"freqGhz":{},"upSpeed":{},"downSpeed":{},"argusInstalled":{}}}"#,
        snap.cpu_percent,
        snap.mem_used_gb,
        snap.mem_total_gb,
        snap.mem_percent,
        snap.cores,
        escape_json_str(&snap.freq_ghz),
        escape_json_str(&snap.up_speed),
        escape_json_str(&snap.down_speed),
        snap.argus_path.is_some()
    );
    push_json_to_both_webviews(&json);
}

fn resolve_music_app_path(
    source_id: Option<&str>,
    source_label: Option<&str>,
    saved_path: Option<&str>,
) -> Option<String> {
    if let Some(p) = saved_path {
        let trimmed = p.trim();
        if !trimmed.is_empty()
            && (trimmed.to_ascii_lowercase().starts_with("shell:")
                || std::path::Path::new(trimmed).exists())
        {
            return Some(trimmed.to_string());
        }
    }

    let id_tail = source_id.map(|id| {
        id.rsplit(['\\', '/', '!'])
            .next()
            .unwrap_or(id)
            .trim_end_matches(".exe")
            .trim_end_matches(".EXE")
            .to_ascii_lowercase()
    });
    let label_low = source_label
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty());

    let is_junk_shortcut = |name_low: &str| {
        name_low.contains("卸载")
            || name_low.contains("uninstall")
            || name_low.contains("听歌识曲")
            || name_low.contains("识曲")
            || name_low.contains("修复")
            || name_low.contains("repair")
    };

    let matched = CTX.with(|cell| {
        let guard = cell.borrow();
        let ctx = guard.as_ref()?;
        let mut best: Option<(u8, String)> = None;
        let mut consider = |name: &str, launch_path: &str, exe_hint: &str| {
            let name_low = name.trim().to_ascii_lowercase();
            if is_junk_shortcut(&name_low) || launch_path.trim().is_empty() {
                return;
            }
            let exe_stem = std::path::Path::new(exe_hint)
                .file_stem()
                .map(|s| s.to_string_lossy().to_ascii_lowercase())
                .unwrap_or_default();
            let score = if label_low.as_deref().is_some_and(|l| name_low == l) {
                Some(1)
            } else if id_tail
                .as_deref()
                .is_some_and(|t| !t.is_empty() && !exe_stem.is_empty() && exe_stem == t)
            {
                Some(2)
            } else if label_low
                .as_deref()
                .is_some_and(|l| !l.is_empty() && (name_low.contains(l) || l.contains(&name_low)))
            {
                Some(3)
            } else if id_tail
                .as_deref()
                .is_some_and(|t| !t.is_empty() && !exe_stem.is_empty() && (exe_stem.contains(t) || t.contains(&exe_stem)))
            {
                Some(4)
            } else {
                None
            };
            if let Some(sc) = score {
                if best.as_ref().is_none_or(|(b, _)| sc < *b) {
                    best = Some((sc, launch_path.to_string()));
                }
            }
        };

        for app in &ctx.state.installed_apps {
            consider(&app.name, &app.lnk_path, &app.target);
        }
        for pin in &ctx.state.start_pins {
            consider(&pin.name, &pin.target, &pin.target);
        }
        best.map(|(_, path)| path)
    });

    if matched.is_some() {
        return matched;
    }

    // UWP / 商店应用 AUMID（如 Microsoft.ZuneMusic_8wekyb3d8bbwe!Microsoft.ZuneMusic）
    if let Some(id) = source_id {
        if id.contains('!') {
            return Some(format!(r"shell:AppsFolder\{id}"));
        }
    }
    None
}

unsafe fn launch_selected_music_app(hwnd: HWND, minimized: bool, auto_play: bool) -> bool {
    let snap = smtc::snapshot();
    let label_opt = if snap.source_label.trim().is_empty() {
        None
    } else {
        Some(snap.source_label.as_str())
    };
    let resolved = resolve_music_app_path(
        snap.source_id.as_deref(),
        label_opt,
        snap.source_app_path.as_deref(),
    );
    let Some(path) = resolved else {
        log(&format!(
            "[smtc] launch_source skipped: no app path for source_id={:?} label={}",
            snap.source_id, snap.source_label
        ));
        return false;
    };
    let ok = if minimized {
        shell_open_minimized(hwnd, &path)
    } else {
        shell_open(hwnd, &path)
    };
    log(&format!(
        "[smtc] launch_source path={path} minimized={minimized} auto_play={auto_play} ok={ok}"
    ));
    if ok {
        if let Some(sid) = snap.source_id.as_deref() {
            smtc::set_resolved_app_path(sid, &path);
        }
        if auto_play {
            smtc::arm_pending_play(snap.source_id.as_deref(), label_opt);
        }
    }
    ok
}

pub fn push_smtc_update() {
    let mut snap = smtc::snapshot();
    // 活跃会话或记忆音源若尚未绑定可启动路径，尝试自动从已加载应用清单匹配并回填
    if snap.source_app_path.is_none()
        && (snap.source_id.is_some() || !snap.source_label.trim().is_empty())
    {
        let label_opt = if snap.source_label.trim().is_empty() {
            None
        } else {
            Some(snap.source_label.as_str())
        };
        if let Some(found) = resolve_music_app_path(snap.source_id.as_deref(), label_opt, None) {
            if let Some(sid) = snap.source_id.as_deref() {
                smtc::set_resolved_app_path(sid, &found);
            }
            snap.source_app_path = Some(found);
        }
    }

    let mut json = String::from(r#"{"type":"smtc_update","sessions":["#);
    for (idx, s) in snap.sessions.iter().enumerate() {
        if idx > 0 {
            json.push(',');
        }
        let s_icon = resolve_music_app_path(Some(&s.id), Some(&s.label), None)
            .and_then(|p| apps::icon_url_for(&p));
        let icon_json = match s_icon {
            Some(url) => escape_json_str(&url),
            None => "null".to_string(),
        };
        json.push_str(&format!(
            r#"{{"id":{},"label":{},"title":{},"artist":{},"isPlaying":{},"iconUrl":{icon_json}}}"#,
            escape_json_str(&s.id),
            escape_json_str(&s.label),
            escape_json_str(&s.title),
            escape_json_str(&s.artist),
            s.is_playing
        ));
    }
    json.push_str(r#"],"activeSessionId":"#);
    match &snap.active_session_id {
        Some(id) => json.push_str(&escape_json_str(id)),
        None => json.push_str("null"),
    }
    json.push_str(r#","sourceAppPath":"#);
    match &snap.source_app_path {
        Some(p) => json.push_str(&escape_json_str(p)),
        None => json.push_str("null"),
    }
    json.push_str(r#","coverUrl":"#);
    match &snap.cover_data_url {
        Some(url) => json.push_str(&escape_json_str(url)),
        None => json.push_str("null"),
    }
    json.push_str(&format!(
        r#","hasSession":{},"isCached":{},"sourceLabel":{},"launchStatus":{},"title":{},"artist":{},"album":{},"isPlaying":{},"positionSec":{},"durationSec":{},"shuffle":{},"repeatMode":{},"volume":{},"muted":{}}}"#,
        snap.has_active_session,
        snap.is_cached,
        escape_json_str(&snap.source_label),
        escape_json_str(&snap.launch_status),
        escape_json_str(&snap.title),
        escape_json_str(&snap.artist),
        escape_json_str(&snap.album),
        snap.is_playing,
        snap.position_sec,
        snap.duration_sec,
        snap.shuffle,
        escape_json_str(&snap.repeat_mode),
        snap.volume,
        snap.muted
    ));
    push_json_to_both_webviews(&json);
}

fn serialize_controls_update(snap: &controls::ControlsSnapshot) -> String {
    let rem = match snap.battery_remaining_min {
        Some(m) => m.to_string(),
        None => "null".to_string(),
    };
    let ssid_json = match snap.wifi_ssid.as_deref() {
        Some(s) => escape_json_str(s),
        None => "null".to_string(),
    };
    format!(
        r#"{{"type":"controls_update","brightness":{},"brightnessSupported":{},"volume":{},"muted":{},"wifi":{},"wifiSupported":{},"wifiConnected":{},"wifiSsid":{},"wifiSignal":{},"bluetooth":{},"bluetoothSupported":{},"keepAwake":{},"hasBattery":{},"batteryPercent":{},"batteryCharging":{},"batteryPlugged":{},"batterySaver":{},"batteryRemainingMin":{}}}"#,
        snap.brightness,
        snap.brightness_supported,
        snap.volume,
        snap.muted,
        snap.wifi,
        snap.wifi_supported,
        snap.wifi_connected,
        ssid_json,
        snap.wifi_signal,
        snap.bluetooth,
        snap.bluetooth_supported,
        snap.keep_awake,
        snap.has_battery,
        snap.battery_percent,
        snap.battery_charging,
        snap.battery_plugged,
        snap.battery_saver,
        rem
    )
}

pub fn push_controls_update() {
    let snap = controls::snapshot();
    let json = serialize_controls_update(&snap);
    push_json_to_both_webviews(&json);
}

/// 响应前端发来的组件系统动作（剪贴板复制、SMTC 媒体控制、系统控制、请求最新状态）。
pub unsafe fn handle_widget_action(
    hwnd_panel: HWND,
    action: &str,
    text: Option<&str>,
    command: Option<&str>,
    session_id: Option<&str>,
    value: Option<f64>,
) {
    match action {
        "clipboard_copy" => {
            if let Some(t) = text {
                let target_hwnd = CTX
                    .with(|c| c.borrow().as_ref().map(|x| x.hwnd_panel))
                    .unwrap_or(hwnd_panel);
                let _ = clipboard::set_clipboard_text(target_hwnd, t);
            }
        }
        "smtc_command" => {
            if let Some(cmd) = command {
                if cmd == "play_pause" && !smtc::snapshot().has_active_session {
                    launch_selected_music_app(hwnd_panel, true, true);
                } else {
                    smtc::send_command(cmd);
                }
            }
        }
        "smtc_select_app" => {
            if let Some(app_path) = text {
                let label = command.unwrap_or("").trim();
                let final_label = if label.is_empty() {
                    std::path::Path::new(app_path)
                        .file_stem()
                        .map(|s| s.to_string_lossy().into_owned())
                        .unwrap_or_else(|| "已选应用".to_string())
                } else {
                    label.to_string()
                };
                let already_active = smtc::has_matching_active_session(session_id, &final_label);
                smtc::select_app_source(&final_label, app_path, session_id);
                if !already_active {
                    let ok = shell_open_minimized(hwnd_panel, app_path);
                    log(&format!(
                        "[smtc] switch_launch label={final_label} path={app_path} minimized=true ok={ok}"
                    ));
                }
                push_smtc_update();
            }
        }
        "smtc_launch_source" => {
            launch_selected_music_app(hwnd_panel, true, true);
        }
        "smtc_open_source" => {
            launch_selected_music_app(hwnd_panel, false, false);
        }
        "smtc_open_guide_url" => {
            const ALLOWED: &[&str] = &[
                "https://github.com/std-microblock/BetterNCM-Installer",
                "https://github.com/apoint123/inflink-rs",
            ];
            if let Some(url) = text {
                if ALLOWED.contains(&url) {
                    let _ = shell_open(hwnd_panel, url);
                }
            }
        }
        "smtc_select_session" => {
            if let Some(sid) = session_id {
                smtc::select_session(sid);
            }
        }
        "smtc_seek" => {
            if let Some(v) = value {
                smtc::seek(v.max(0.0).round() as u32);
            }
        }
        "smtc_toggle_shuffle" => {
            smtc::toggle_shuffle();
        }
        "smtc_cycle_repeat" => {
            smtc::cycle_repeat();
        }
        "smtc_volume" => {
            if let Some(v) = value {
                smtc::set_volume(v.clamp(0.0, 100.0).round() as u8);
            }
        }
        "smtc_toggle_mute" => {
            smtc::toggle_mute();
        }
        "launcher_state" => {
            let open = value.is_some_and(|v| v > 0.5);
            let pn = CTX.with(|cell| {
                let mut guard = cell.borrow_mut();
                let ctx = guard.as_mut()?;
                ctx.state.widget_launcher_open = open;
                Some(ctx.hwnd_panel)
            });
            if let Some(panel) = pn {
                let _ = InvalidateRect(panel, None, false);
            }
        }
        "open_argus" => {
            if let Some(exe) = sysmon::detect_argus_path() {
                if shell_open(hwnd_panel, exe) {
                    hide_panels();
                } else {
                    log(&format!("[sysmon] failed to launch Argus: {exe}"));
                }
            }
        }
        "controls_set_brightness" => {
            if let Some(v) = value {
                controls::set_brightness(v.clamp(0.0, 100.0).round() as u8);
                push_controls_update();
            }
        }
        "controls_set_volume" => {
            if let Some(v) = value {
                let vol = v.clamp(0.0, 100.0).round() as u8;
                controls::set_volume(vol);
                smtc::set_volume(vol);
                push_controls_update();
            }
        }
        "controls_toggle_mute" => {
            controls::toggle_mute();
            push_controls_update();
        }
        "controls_set_wifi" => {
            controls::set_wifi(value.is_some_and(|v| v > 0.5));
            push_controls_update();
        }
        "controls_set_bluetooth" => {
            controls::set_bluetooth(value.is_some_and(|v| v > 0.5));
            push_controls_update();
        }
        "controls_set_keep_awake" => {
            controls::set_keep_awake(value.is_some_and(|v| v > 0.5));
            push_controls_update();
        }
        "controls_set_dnd" => {
            notify_toast::set_dnd(value.is_some_and(|v| v > 0.5));
        }
        "settings_request" => {
            push_settings_state(false, None);
        }
        "settings_set_auto_start" => {
            let enabled = value.is_some_and(|v| v > 0.5);
            match settings::set_auto_start(enabled) {
                Ok(()) => {
                    log(&format!("[settings] auto_start={enabled}"));
                    push_settings_state(false, None);
                }
                Err(e) => {
                    log(&format!("[settings] set_auto_start({enabled}) failed: {e}"));
                    push_settings_state(false, Some(&e));
                }
            }
        }
        "settings_set_replace_start_menu" => {
            let enabled = value.is_some_and(|v| v > 0.5);
            let mut cfg = settings::load_settings();
            cfg.replace_start_menu = enabled;
            settings::save_settings(&cfg);
            let hinst: windows::Win32::Foundation::HINSTANCE =
                windows::Win32::System::LibraryLoader::GetModuleHandleW(PCWSTR::null())
                    .unwrap_or_default()
                    .into();
            hook::set_replace_start_menu(hinst, enabled);
            CTX.with(|cell| {
                if let Some(ctx) = cell.borrow().as_ref() {
                    update_kite_tray_icon_tip(ctx.hwnd_topbar, enabled);
                }
            });
            log(&format!("[settings] replace_start_menu={enabled}"));
            push_settings_state(false, None);
        }
        "settings_set_notify_toast" => {
            let enabled = value.is_some_and(|v| v > 0.5);
            let mut cfg = settings::load_settings();
            cfg.notify_toast_enabled = enabled;
            settings::save_settings(&cfg);
            notify_toast::set_enabled(enabled);
            log(&format!("[settings] notify_toast_enabled={enabled}"));
            push_settings_state(false, None);
        }
        "settings_set_ui_scale" => {
            let scale = settings::clamp_ui_scale(value.unwrap_or(1.0) as f32);
            let mut cfg = settings::load_settings();
            cfg.ui_scale = scale;
            settings::save_settings(&cfg);
            apply_ui_scale(scale);
            log(&format!("[settings] ui_scale={scale:.2}"));
            push_settings_state(false, None);
        }
        "settings_dismiss_onboarding" => {
            let mut cfg = settings::load_settings();
            cfg.onboarding_completed = true;
            settings::save_settings(&cfg);
            log("[settings] onboarding completed");
            push_settings_state(false, None);
        }
        "settings_open_modal" => {
            push_settings_state(true, None);
            push_update_state_public();
        }
        "update_check" => {
            updater::check_async(true);
        }
        "update_download_apply" => {
            updater::start_download_and_apply();
        }
        "update_skip_version" => {
            let mut cfg = settings::load_settings();
            cfg.skipped_update_tag = text.unwrap_or("").trim().to_string();
            settings::save_settings(&cfg);
            log(&format!("[updater] skipped tag={}", cfg.skipped_update_tag));
            push_update_state_public();
        }
        "update_open_release" => {
            let url = updater::release_html_url();
            let _ = shell_open(hwnd_panel, &url);
        }
        "controls_open_settings" => {
            if let Some(target) = command.or(text) {
                if let Some(uri) = controls::settings_uri_for(target) {
                    if shell_open(hwnd_panel, uri) {
                        hide_panels();
                    }
                }
            }
        }
        "wifi_refresh" => {
            let panel_raw = CTX
                .with(|c| c.borrow().as_ref().map(|x| x.hwnd_panel.0 as isize))
                .unwrap_or(hwnd_panel.0 as isize);
            spawn_wifi_refresh(panel_raw, true);
        }
        "wifi_connect" => {
            if let Some(ssid) = text.map(str::to_string) {
                let pwd = command.map(str::to_string);
                let panel_raw = CTX
                    .with(|c| c.borrow().as_ref().map(|x| x.hwnd_panel.0 as isize))
                    .unwrap_or(hwnd_panel.0 as isize);
                std::thread::spawn(move || {
                    let res = network::connect_wifi(&ssid, pwd.as_deref());
                    let msg = match &res {
                        Ok(()) => format!(
                            r#"{{"type":"wifi_action_result","ok":true,"ssid":{},"error":null}}"#,
                            escape_json_str(&ssid)
                        ),
                        Err(e) => format!(
                            r#"{{"type":"wifi_action_result","ok":false,"ssid":{},"error":{}}}"#,
                            escape_json_str(&ssid),
                            escape_json_str(e)
                        ),
                    };
                    enqueue_webview_push(panel_raw, msg);
                    std::thread::sleep(std::time::Duration::from_millis(1500));
                    controls::request_refresh();
                    if let Ok(items) = network::list_wifi_networks(false) {
                        enqueue_webview_push(panel_raw, serialize_wifi_networks(&items, None));
                    }
                    enqueue_webview_push(panel_raw, serialize_controls_update(&controls::snapshot()));
                });
            }
        }
        "wifi_disconnect" => {
            let panel_raw = CTX
                .with(|c| c.borrow().as_ref().map(|x| x.hwnd_panel.0 as isize))
                .unwrap_or(hwnd_panel.0 as isize);
            std::thread::spawn(move || {
                let res = network::disconnect_wifi();
                if res.is_ok() {
                    controls::clear_wifi_connection();
                }
                let msg = match &res {
                    Ok(()) => r#"{"type":"wifi_action_result","ok":true,"ssid":"","error":null}"#.to_string(),
                    Err(e) => format!(
                        r#"{{"type":"wifi_action_result","ok":false,"ssid":"","error":{}}}"#,
                        escape_json_str(e)
                    ),
                };
                enqueue_webview_push(panel_raw, msg);
                std::thread::sleep(std::time::Duration::from_millis(800));
                controls::request_refresh();
                if let Ok(items) = network::list_wifi_networks(false) {
                    enqueue_webview_push(panel_raw, serialize_wifi_networks(&items, None));
                }
                enqueue_webview_push(panel_raw, serialize_controls_update(&controls::snapshot()));
            });
        }
        "bluetooth_refresh" => {
            let panel_raw = CTX
                .with(|c| c.borrow().as_ref().map(|x| x.hwnd_panel.0 as isize))
                .unwrap_or(hwnd_panel.0 as isize);
            spawn_bluetooth_refresh(panel_raw);
        }
        "widget_request_state" => {
            push_saved_widgets_layout("both");
            push_clipboard_update();
            push_sysmon_update();
            push_smtc_update();
            controls::request_refresh();
            push_controls_update();
        }
        _ => {}
    }
}

/// 根据左右侧大窗口停靠情况，向两侧外扩或收回主面板与顶栏宿主窗口，保持中间应用区宽度不变。
pub unsafe fn apply_widget_dock_bounds(has_left: bool, has_right: bool) {
    let left_aligned = is_taskbar_left_aligned();
    let update = CTX.with(|cell| {
        let mut guard = cell.borrow_mut();
        let ctx = guard.as_mut()?;
        ctx.dock_left = has_left;
        ctx.dock_right = has_right;
        if !ctx.visible || matches!(ctx.anim.as_ref().map(|a| a.dir), Some(AnimDir::Closing)) {
            return None;
        }
        let (mon, wa) = match (ctx.last_mon, ctx.last_wa) {
            (Some(m), Some(w)) => (m, w),
            _ => {
                let r = RECT {
                    left: 0,
                    top: 0,
                    right: 1920,
                    bottom: 1040,
                };
                (r, r)
            }
        };
        let eff_scale =
            compute_effective_ui_scale(wa, ctx.current_dpi, ctx.ui_scale, has_left, has_right);
        ctx.effective_ui_scale = eff_scale;
        let eff_dpi = ctx.current_dpi * eff_scale;
        let (effective_w, geom) =
            compute_panel_geom(mon, wa, eff_dpi, left_aligned, has_left, has_right);
        if (ctx.state.panel_width - effective_w).abs() < 0.5
            && ctx.geom.is_some_and(|g| g.pan_w == geom.pan_w && g.x == geom.x)
        {
            return None;
        }
        ctx.state.panel_width = effective_w;
        ctx.geom = Some(geom);
        let offset = ctx
            .anim
            .as_ref()
            .map(|a| anim_sample(a).0)
            .unwrap_or(0);
        Some((ctx.hwnd_topbar, ctx.hwnd_panel, geom, offset, eff_dpi, eff_scale))
    });

    let Some((hwnd_topbar, hwnd_panel, geom, offset, dpi, eff_scale)) = update else {
        return;
    };
    topbar_webview::set_zoom_factor(eff_scale as f64);
    pinned_webview::set_zoom_factor(eff_scale as f64);

    let flags = SWP_NOZORDER | SWP_NOACTIVATE;
    let ok = BeginDeferWindowPos(2).ok().and_then(|mut hdwp: HDWP| {
        hdwp = DeferWindowPos(
            hdwp,
            hwnd_panel,
            HWND::default(),
            geom.x,
            geom.panel_y + offset,
            geom.pan_w,
            geom.pan_h,
            flags,
        )
        .ok()?;
        hdwp = DeferWindowPos(
            hdwp,
            hwnd_topbar,
            HWND::default(),
            geom.top_x,
            geom.topbar_y + offset,
            geom.top_w,
            geom.top_h,
            flags,
        )
        .ok()?;
        EndDeferWindowPos(hdwp).ok()
    });
    if ok.is_none() {
        let _ = SetWindowPos(
            hwnd_panel,
            HWND::default(),
            geom.x,
            geom.panel_y + offset,
            geom.pan_w,
            geom.pan_h,
            flags,
        );
        let _ = SetWindowPos(
            hwnd_topbar,
            HWND::default(),
            geom.top_x,
            geom.topbar_y + offset,
            geom.top_w,
            geom.top_h,
            flags,
        );
    }

    pinned_webview::resize_to_panel(hwnd_panel, dpi);
    topbar_webview::resize_to_client(hwnd_topbar);
    invalidate_both_hwnds(hwnd_topbar, hwnd_panel);
    log(&format!(
        "[dock_bounds] left={has_left} right={has_right} panel_w={} topbar_w={}",
        geom.pan_w, geom.top_w
    ));
}

#[allow(dead_code)]
pub fn switch_to_all_apps_from_webview() {
    let hwnds = CTX.with(|cell| {
        let mut guard = cell.borrow_mut();
        let ctx = guard.as_mut()?;
        ctx.state.right_tab = RightTab::AllApps;
        let icons = ctx.state.icon_paths_for_viewport(24);
        Some((ctx.hwnd_panel, icons))
    });
    unsafe {
        pinned_webview::set_visible(false);
    }
    if let Some((panel, icons)) = hwnds {
        apps::request_rescan(panel.0 as isize, "tab_all_apps");
        load_icons(&icons);
        unsafe {
            let _ = InvalidateRect(panel, None, false);
        }
    }
}

unsafe fn shell_launch(hwnd: HWND, target: &str, admin: bool) -> bool {
    if !admin {
        return shell_open(hwnd, target);
    }
    let w_verb = wide("runas");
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

/// 解析目标程序启动时的合理工作目录（优先使用快捷方式对应 exe 的父目录，避免继承 Kite 自身目录）。
fn resolve_launch_workdir(target: &str) -> Option<String> {
    let lower = target.trim().to_ascii_lowercase();
    if lower.is_empty() || lower.starts_with("shell:") || lower.starts_with("http") || lower.starts_with("ms-") {
        return None;
    }
    let exe_hint = if lower.ends_with(".lnk") {
        CTX.with(|cell| {
            let guard = cell.borrow();
            let ctx = guard.as_ref()?;
            ctx.state
                .installed_apps
                .iter()
                .find(|a| a.lnk_path.eq_ignore_ascii_case(target.trim()))
                .map(|a| a.target.clone())
        })
    } else {
        Some(target.trim().to_string())
    };
    let exe = exe_hint?;
    let parent = std::path::Path::new(&exe).parent()?;
    if parent.as_os_str().is_empty() || !parent.exists() {
        return None;
    }
    Some(parent.to_string_lossy().into_owned())
}

unsafe fn shell_open_with_show(
    hwnd: HWND,
    target: &str,
    show_cmd: windows::Win32::UI::WindowsAndMessaging::SHOW_WINDOW_CMD,
) -> bool {
    let w_verb = wide("open");
    let w_target = wide(target);
    let w_dir = resolve_launch_workdir(target).map(|d| wide(&d));
    let dir_ptr = match &w_dir {
        Some(d) => PCWSTR(d.as_ptr()),
        None => PCWSTR::null(),
    };
    let ret = ShellExecuteW(
        hwnd,
        PCWSTR(w_verb.as_ptr()),
        PCWSTR(w_target.as_ptr()),
        PCWSTR::null(),
        dir_ptr,
        show_cmd,
    );
    (ret.0 as isize) > 32
}

unsafe fn shell_open(hwnd: HWND, target: &str) -> bool {
    shell_open_with_show(hwnd, target, SW_SHOW)
}

unsafe fn shell_open_minimized(hwnd: HWND, target: &str) -> bool {
    shell_open_with_show(hwnd, target, SW_SHOWMINNOACTIVE)
}

fn read_reg_sz(
    root: windows::Win32::System::Registry::HKEY,
    subkey: &str,
    value_name: Option<&str>,
) -> Option<String> {
    use windows::Win32::System::Registry::{
        RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, KEY_READ, REG_SZ,
    };
    let w_sub = wide(subkey);
    let mut hkey = HKEY::default();
    unsafe {
        if RegOpenKeyExW(root, PCWSTR(w_sub.as_ptr()), 0, KEY_READ, &mut hkey).is_err() {
            return None;
        }
        let w_val = value_name.map(wide);
        let name_ptr = match &w_val {
            Some(v) => PCWSTR(v.as_ptr()),
            None => PCWSTR::null(),
        };
        let mut buf = vec![0u16; 1024];
        let mut size = (buf.len() * 2) as u32;
        let mut kind = REG_SZ;
        let ok = RegQueryValueExW(
            hkey,
            name_ptr,
            None,
            Some(&mut kind),
            Some(buf.as_mut_ptr() as *mut u8),
            Some(&mut size),
        )
        .is_ok();
        let _ = RegCloseKey(hkey);
        if ok && kind == REG_SZ {
            let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
            let s = String::from_utf16_lossy(&buf[..len]).trim().to_string();
            if !s.is_empty() {
                return Some(s);
            }
        }
    }
    None
}

fn extract_exe_from_command(cmd: &str) -> Option<String> {
    let trimmed = cmd.trim();
    if let Some(rest) = trimmed.strip_prefix('"') {
        let end = rest.find('"')?;
        let exe = rest[..end].trim();
        if !exe.is_empty() {
            return Some(exe.to_string());
        }
    }
    trimmed.split_whitespace().next().map(|s| s.to_string())
}

fn default_browser_search_invocation(query: &str) -> Option<(String, String)> {
    use windows::Win32::System::Registry::{HKEY_CLASSES_ROOT, HKEY_CURRENT_USER};
    let prog_id = read_reg_sz(
        HKEY_CURRENT_USER,
        r"Software\Microsoft\Windows\Shell\Associations\UrlAssociations\https\UserChoice",
        Some("ProgId"),
    )?;
    let cmd = read_reg_sz(
        HKEY_CLASSES_ROOT,
        &format!(r"{prog_id}\shell\open\command"),
        None,
    )?;
    let exe = extract_exe_from_command(&cmd)?;
    let lower_exe = exe.to_lowercase();
    let lower_prog = prog_id.to_lowercase();
    let sanitized = query.replace('"', " ");
    let params = if lower_prog.contains("firefox") || lower_exe.ends_with("firefox.exe") {
        format!("-search \"{sanitized}\"")
    } else if lower_prog.contains("edge")
        || lower_prog.contains("chrome")
        || lower_prog.contains("brave")
        || lower_prog.contains("vivaldi")
        || lower_prog.contains("opera")
        || lower_prog.contains("arc")
        || lower_exe.ends_with("msedge.exe")
        || lower_exe.ends_with("chrome.exe")
        || lower_exe.ends_with("brave.exe")
        || lower_exe.ends_with("vivaldi.exe")
        || lower_exe.ends_with("opera.exe")
        || lower_exe.ends_with("chromium.exe")
    {
        // Chromium 系地址栏 "? <关键词>" 直接调用该浏览器当前配置的默认搜索引擎
        format!("\"? {sanitized}\"")
    } else {
        return None;
    };
    Some((exe, params))
}

unsafe fn execute_search(hwnd: HWND, query: &str) {
    let q = query.trim();
    if q.is_empty() {
        return;
    }
    if q.starts_with("http://") || q.starts_with("https://") {
        let _ = shell_open(hwnd, q);
        hide_panels();
        return;
    }
    if !q.contains(' ') && q.contains('.') {
        let url = format!("https://{q}");
        let _ = shell_open(hwnd, &url);
        hide_panels();
        return;
    }
    if let Some((exe, params)) = default_browser_search_invocation(q) {
        let w_verb = wide("open");
        let w_exe = wide(&exe);
        let w_params = wide(&params);
        let ret = ShellExecuteW(
            hwnd,
            PCWSTR(w_verb.as_ptr()),
            PCWSTR(w_exe.as_ptr()),
            PCWSTR(w_params.as_ptr()),
            PCWSTR::null(),
            SW_SHOW,
        );
        if (ret.0 as isize) > 32 {
            hide_panels();
            return;
        }
        log(&format!(
            "[search] default browser launch failed ({exe} {params}), falling back"
        ));
    }
    let fallback = format!("https://www.bing.com/search?q={}", url_encode(q));
    let _ = shell_open(hwnd, &fallback);
    hide_panels();
}

unsafe fn update_ime_pos(hwnd: HWND) {
    CTX.with(|cell| {
        let guard = cell.borrow();
        let Some(ctx) = guard.as_ref() else {
            return;
        };
        let (x_dip, y_dip) = ctx.renderer.active_caret_dip(&ctx.state);
        let scale = (ctx.current_dpi * ctx.effective_ui_scale) / 96.0;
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
                if ctx.state.draft.as_ref().map(|d| d.picker_open).unwrap_or(false) {
                    ctx.state.close_draft_picker();
                } else if ctx.state.draft.is_some() {
                    ctx.state.cancel_draft();
                } else {
                    need_hide = true;
                }
            }
            0x08 => {
                match ctx.state.active_input {
                    ActiveInput::Search => {
                        ctx.state.search_text.pop();
                    }
                    ActiveInput::NewTodo => {
                        ctx.state.new_todo_text.pop();
                    }
                    ActiveInput::GroupName => {
                        if let Some(draft) = ctx.state.draft.as_mut() {
                            draft.name.pop();
                        }
                    }
                    ActiveInput::PickerSearch => {
                        if let Some(draft) = ctx.state.draft.as_mut() {
                            draft.picker_query.pop();
                            draft.picker_scroll = 0.0;
                        }
                    }
                    ActiveInput::None => {}
                }
            }
            0x0D => {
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
                    ActiveInput::GroupName => {
                        ctx.state.open_draft_picker();
                    }
                    ActiveInput::PickerSearch => {
                        ctx.state.close_draft_picker();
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
                            ActiveInput::GroupName => {
                                if let Some(draft) = ctx.state.draft.as_mut() {
                                    draft.name.push(ch);
                                }
                            }
                            ActiveInput::PickerSearch => {
                                if let Some(draft) = ctx.state.draft.as_mut() {
                                    draft.picker_query.push(ch);
                                    draft.picker_scroll = 0.0;
                                }
                            }
                            ActiveInput::None => {}
                        }
                    }
                }
            }
            _ => {}
        }

        let icons = if ctx.state.active_input == ActiveInput::Search
            && ctx.state.right_tab == RightTab::AllApps
            && (ch_code == 0x08 || ch_code == 0x0D || ch_code >= 0x20)
        {
            ctx.state.all_scroll = 0.0;
            ctx.state.icon_paths_for_viewport(16)
        } else {
            Vec::new()
        };

        ctx.state.caret_visible = true;
        Some((ctx.hwnd_topbar, ctx.hwnd_panel, icons))
    });

    if let Some((tb, pn, icons)) = hwnds {
        load_icons(&icons);
        invalidate_both_hwnds(tb, pn);
    }

    if need_hide {
        hide_panels();
    } else if let Some(q) = should_exec_search {
        execute_search(hwnd, &q);
    }
}

unsafe fn handle_mouse_wheel(wparam: WPARAM, lparam: LPARAM) {
    let delta_notches = ((wparam.0 as u32) >> 16) as i16 as f32 / 120.0;
    if delta_notches == 0.0 {
        return;
    }
    let mut pt = POINT {
        x: (lparam.0 & 0xFFFF) as i16 as i32,
        y: ((lparam.0 >> 16) & 0xFFFF) as i16 as i32,
    };
    let applied = CTX.with(|cell| {
        let mut guard = cell.borrow_mut();
        let ctx = guard.as_mut()?;
        if !ctx.visible {
            return None;
        }
        if !ScreenToClient(ctx.hwnd_panel, &mut pt).as_bool() {
            return None;
        }
        let eff_dpi = (ctx.current_dpi * ctx.effective_ui_scale).max(96.0);
        let x = pt.x as f32 * 96.0 / eff_dpi;
        let y = pt.y as f32 * 96.0 / eff_dpi;
        let layout = crate::layout::compute_panel_layout(&ctx.state);
        if layout.tray_area.contains(x, y) && layout.tray_max_scroll > 0 {
            let step = (delta_notches.abs().ceil() as usize).max(1) * 2;
            let next = if delta_notches > 0.0 {
                ctx.state.tray_scroll.saturating_sub(step)
            } else {
                (ctx.state.tray_scroll + step).min(layout.tray_max_scroll)
            };
            if next != ctx.state.tray_scroll {
                ctx.state.tray_scroll = next;
                return Some((ctx.hwnd_topbar, ctx.hwnd_panel, Vec::new()));
            }
            return None;
        }
        if x < 320.0 || y < 52.0 || y > PANEL_H - 50.0 {
            return None;
        }
        if ctx.state.right_tab == RightTab::Pinned {
            if let Some(picker) = &layout.picker {
                if picker.card.contains(x, y) {
                    if let Some(draft) = ctx.state.draft.as_mut() {
                        draft.picker_scroll =
                            (draft.picker_scroll - delta_notches * 48.0).clamp(0.0, picker.max_scroll);
                    }
                    return Some((ctx.hwnd_topbar, ctx.hwnd_panel, Vec::new()));
                }
            }
            ctx.state.pin_scroll =
                (ctx.state.pin_scroll - delta_notches * 72.0).clamp(0.0, layout.pin_max_scroll);
            let icons = ctx.state.icon_paths_for_viewport(12);
            return Some((ctx.hwnd_topbar, ctx.hwnd_panel, icons));
        }
        if ctx.state.right_tab != RightTab::AllApps {
            return None;
        }
        ctx.state.all_scroll = (ctx.state.all_scroll - delta_notches * 72.0).clamp(0.0, layout.all_max_scroll);
        let icons = ctx.state.icon_paths_for_viewport(12);
        Some((ctx.hwnd_topbar, ctx.hwnd_panel, icons))
    });
    if let Some((tb, pn, icons)) = applied {
        load_icons(&icons);
        invalidate_both_hwnds(tb, pn);
    }
}

unsafe fn handle_keydown(wparam: WPARAM) {
    let vk = wparam.0 as u32;
    if vk == VK_ESCAPE.0 as u32 {
        let swallowed = CTX.with(|cell| {
            let mut guard = cell.borrow_mut();
            let ctx = guard.as_mut()?;
            if ctx.state.drag.is_some() || ctx.hold.is_some() {
                ctx.state.drag = None;
                ctx.hold = None;
                return Some((ctx.hwnd_topbar, ctx.hwnd_panel));
            }
            if ctx.state.draft.as_ref().map(|d| d.picker_open).unwrap_or(false) {
                ctx.state.close_draft_picker();
                return Some((ctx.hwnd_topbar, ctx.hwnd_panel));
            }
            if ctx.state.draft.is_some() {
                ctx.state.cancel_draft();
                return Some((ctx.hwnd_topbar, ctx.hwnd_panel));
            }
            None
        });
        if let Some((tb, pn)) = swallowed {
            let _ = ReleaseCapture();
            invalidate_both_hwnds(tb, pn);
            return;
        }
        hide_panels();
        return;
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

unsafe fn begin_hold_drag(hwnd: HWND) {
    let started = CTX.with(|cell| {
        let mut guard = cell.borrow_mut();
        let ctx = guard.as_mut()?;
        let hold = ctx.hold.take()?;
        ctx.state.right_tab = RightTab::Pinned;
        let spot = pin_drop_spot(&ctx.state, hold.x, hold.y);
        ctx.state.drag = Some(DragGhost {
            app_index: hold.app_index,
            x: hold.x,
            y: hold.y,
            spot,
        });
        let path = ctx
            .state
            .installed_apps
            .get(hold.app_index)
            .map(|a| a.lnk_path.clone());
        Some((ctx.hwnd_topbar, path))
    });
    if let Some((topbar, path)) = started {
        if let Some(path) = path {
            load_icons(std::slice::from_ref(&path));
        }
        invalidate_both_hwnds(topbar, hwnd);
    }
}

unsafe fn handle_lbutton_panel(hwnd: HWND, x: f32, y: f32) {
    let mut launch_target: Option<(String, String)> = None;
    let mut activate_app: Option<crate::tray::RunningAppIcon> = None;
    let mut focus_panel = false;
    let mut pinned_vis_update: Option<bool> = None;
    let mut toggle_launcher = false;
    let mut close_launcher = false;
    let mut toggle_power_menu = false;
    let mut close_power_menu = false;
    let mut toggle_settings = false;
    let mut exec_lock = false;

    let hwnds = CTX.with(|cell| {
        let mut guard = cell.borrow_mut();
        let ctx = guard.as_mut()?;

        let hit = hit_test_panel(&ctx.state, x, y);
        if hit != Some(HitTarget::FooterWidgets) && ctx.state.widget_launcher_open {
            ctx.state.widget_launcher_open = false;
            close_launcher = true;
        }
        let mut icon_paths = Vec::new();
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
                pinned_vis_update = Some(true);
            }
            Some(HitTarget::TabAllApps) => {
                ctx.state.right_tab = RightTab::AllApps;
                pinned_vis_update = Some(false);
                apps::request_rescan(ctx.hwnd_panel.0 as isize, "tab_all_apps");
                icon_paths = ctx.state.icon_paths_for_viewport(24);
            }
            Some(HitTarget::FilterChip(filter)) => {
                ctx.state.all_filter = filter;
                ctx.state.all_scroll = 0.0;
                icon_paths = ctx.state.icon_paths_for_viewport(24);
            }
            Some(HitTarget::AllAppSort) => {
                ctx.state.all_sort_az = !ctx.state.all_sort_az;
                ctx.state.all_scroll = 0.0;
                icon_paths = ctx.state.icon_paths_for_viewport(24);
            }
            Some(HitTarget::AllAppLetter(code)) => {
                let letter = crate::apps::letter_from_index(code);
                ctx.state.all_scroll = scroll_for_letter(&ctx.state, letter);
                icon_paths = ctx.state.icon_paths_for_viewport(16);
            }
            Some(HitTarget::AllAppPin(idx)) => {
                ctx.state.toggle_pin(idx);
                if let Some(app) = ctx.state.installed_apps.get(idx) {
                    icon_paths.push(app.lnk_path.clone());
                }
            }
            Some(HitTarget::AllAppRow(idx)) => {
                if let Some(app) = ctx.state.installed_apps.get(idx) {
                    launch_target = Some((app.name.clone(), app.lnk_path.clone()));
                }
            }
            Some(HitTarget::AppItem(gi, ii)) => {
                if let Some(entry) = ctx.state.app_groups.get(gi).and_then(|g| g.items.get(ii)) {
                    launch_target = Some((entry.name.clone(), entry.target.clone()));
                }
            }
            Some(HitTarget::LoosePin(idx)) => {
                if let Some(entry) = ctx.state.loose_pins.get(idx) {
                    launch_target = Some((entry.name.clone(), entry.target.clone()));
                }
            }
            Some(HitTarget::NewGroupBtn) => {
                ctx.state.begin_draft();
                focus_panel = true;
            }
            Some(HitTarget::SaveGroup) => {
                ctx.state.commit_draft();
            }
            Some(HitTarget::CancelGroup) | Some(HitTarget::PickerCancel) | Some(HitTarget::PickerDismiss) => {
                if matches!(hit, Some(HitTarget::CancelGroup)) {
                    ctx.state.cancel_draft();
                } else {
                    ctx.state.close_draft_picker();
                }
            }
            Some(HitTarget::DraftName) => {
                ctx.state.active_input = ActiveInput::GroupName;
                ctx.state.caret_visible = true;
                focus_panel = true;
            }
            Some(HitTarget::DraftAdd) => {
                ctx.state.open_draft_picker();
                focus_panel = true;
            }
            Some(HitTarget::PickerSearch) => {
                ctx.state.active_input = ActiveInput::PickerSearch;
                ctx.state.caret_visible = true;
                focus_panel = true;
            }
            Some(HitTarget::PickerRow(idx)) => {
                ctx.state.toggle_draft_check(idx);
            }
            Some(HitTarget::PickerConfirm) => {
                ctx.state.close_draft_picker();
            }
            Some(HitTarget::PickerChrome) => {}
            Some(HitTarget::TrayItem(idx)) => {
                if let Some(app) = ctx.state.running_apps.get(idx) {
                    activate_app = Some(app.clone());
                }
            }
            Some(HitTarget::TrayScrollPrev) => {
                ctx.state.tray_scroll = ctx.state.tray_scroll.saturating_sub(3);
            }
            Some(HitTarget::TrayScrollNext) => {
                let l = crate::layout::compute_panel_layout(&ctx.state);
                ctx.state.tray_scroll = (ctx.state.tray_scroll + 3).min(l.tray_max_scroll);
            }
            Some(HitTarget::CountdownManage) | Some(HitTarget::CountdownAdd) => {
                ctx.state.show_toast("倒计时与纪念日自定义编辑将在配置面板提供");
            }
            Some(HitTarget::CalendarExpand) => {
                ctx.state.show_toast("月历展开视图规划中");
            }
            Some(HitTarget::GroupSettingsBtn) => {
                ctx.state.show_toast("在「全部应用」里长按图标，拖进分组或固定页空白处");
            }
            Some(HitTarget::FooterSettings) => {
                if ctx.state.widget_launcher_open {
                    ctx.state.widget_launcher_open = false;
                    close_launcher = true;
                }
                close_power_menu = true;
                toggle_settings = true;
            }
            Some(HitTarget::FooterLock) => {
                exec_lock = true;
                close_power_menu = true;
            }
            Some(HitTarget::FooterPower) => {
                if ctx.state.widget_launcher_open {
                    ctx.state.widget_launcher_open = false;
                    close_launcher = true;
                }
                toggle_power_menu = true;
            }
            Some(HitTarget::FooterUser) => {
                let msg = format!("当前系统用户：{}", ctx.state.username);
                ctx.state.show_toast(msg);
            }
            Some(HitTarget::FooterWidgets) => {
                ctx.state.widget_launcher_open = !ctx.state.widget_launcher_open;
                toggle_launcher = true;
                close_power_menu = true;
            }
            _ => {}
        }

        Some((ctx.hwnd_topbar, ctx.hwnd_panel, icon_paths))
    });

    if toggle_launcher {
        pinned_webview::push_raw_json(r#"{"type":"toggle_widget_launcher"}"#);
    } else if close_launcher {
        pinned_webview::push_raw_json(r#"{"type":"close_widget_launcher"}"#);
    }

    if toggle_settings {
        push_settings_state(true, None);
    }

    if toggle_power_menu {
        let caps = power::capabilities();
        pinned_webview::push_raw_json(&format!(
            r#"{{"type":"toggle_power_menu","canSleep":{},"canHibernate":{}}}"#,
            caps.sleep, caps.hibernate
        ));
    } else if close_power_menu {
        pinned_webview::push_raw_json(r#"{"type":"close_power_menu"}"#);
    }

    if let Some((tb, pn, icons)) = hwnds {
        load_icons(&icons);
        sync_pinned_webview_data();
        if let Some(vis) = pinned_vis_update {
            pinned_webview::set_visible(vis);
            if vis {
                sync_pinned_webview_data();
            }
        }
        invalidate_both_hwnds(tb, pn);
    }

    if exec_lock {
        handle_power_action("lock");
        return;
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
        Some(HitTarget::SearchBox)
        | Some(HitTarget::TodoNewInput)
        | Some(HitTarget::DraftName)
        | Some(HitTarget::PickerSearch) => IDC_IBEAM,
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
    // WebView2 的子窗口属于本进程。焦点落到它们上面时不能当成点了别的程序。
    if check_pid != 0 && check_pid == GetCurrentProcessId() {
        return false;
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

/// 应用用户设定的界面与字体等比缩放（0.9 ~ 1.5），自动按当前工作区钳制以防超出屏幕。
unsafe fn apply_ui_scale(desired_scale: f32) {
    let left_aligned = is_taskbar_left_aligned();
    let update = CTX.with(|cell| {
        let mut guard = cell.borrow_mut();
        let ctx = guard.as_mut()?;
        ctx.ui_scale = settings::clamp_ui_scale(desired_scale);
        let (mon, wa) = match (ctx.last_mon, ctx.last_wa) {
            (Some(m), Some(w)) => (m, w),
            _ => {
                let r = RECT {
                    left: 0,
                    top: 0,
                    right: 1920,
                    bottom: 1040,
                };
                (r, r)
            }
        };
        let eff_scale =
            compute_effective_ui_scale(wa, ctx.current_dpi, ctx.ui_scale, ctx.dock_left, ctx.dock_right);
        ctx.effective_ui_scale = eff_scale;
        let eff_dpi = ctx.current_dpi * eff_scale;
        let (effective_w, geom) =
            compute_panel_geom(mon, wa, eff_dpi, left_aligned, ctx.dock_left, ctx.dock_right);
        ctx.state.panel_width = effective_w;
        ctx.geom = Some(geom);
        Some((ctx.hwnd_topbar, ctx.hwnd_panel, geom, eff_dpi, eff_scale, ctx.visible))
    });
    let Some((tb, pn, geom, eff_dpi, eff_scale, visible)) = update else {
        return;
    };
    topbar_webview::set_zoom_factor(eff_scale as f64);
    pinned_webview::set_zoom_factor(eff_scale as f64);
    if visible {
        place_panels_initial(&geom, tb, pn, 0);
        topbar_webview::resize_to_client(tb);
        pinned_webview::resize_to_panel(pn, eff_dpi);
        let _ = InvalidateRect(pn, None, false);
        sync_overlay_tip();
    }
}

/// 系统缩放比例变更或跨不同 DPI 显示器移动时，立即按新 DPI 重算双窗口与 WebView2 尺寸。
unsafe fn handle_dpi_changed(hwnd: HWND, wparam: WPARAM) {
    let dpi_from_msg = (wparam.0 & 0xFFFF) as u32;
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
        return;
    };
    let mon_dpi = get_monitor_dpi(hmon);
    let new_dpi = if dpi_from_msg >= 96 {
        dpi_from_msg as f32
    } else {
        mon_dpi
    };
    let left_aligned = is_taskbar_left_aligned();
    let update = CTX.with(|cell| {
        let mut guard = cell.borrow_mut();
        let ctx = guard.as_mut()?;
        if (ctx.current_dpi - new_dpi).abs() < 0.5 && ctx.last_wa == Some(wa) {
            return None;
        }
        ctx.current_dpi = new_dpi;
        ctx.last_mon = Some(mon);
        ctx.last_wa = Some(wa);
        let eff_scale =
            compute_effective_ui_scale(wa, new_dpi, ctx.ui_scale, ctx.dock_left, ctx.dock_right);
        ctx.effective_ui_scale = eff_scale;
        let eff_dpi = new_dpi * eff_scale;
        let (effective_w, geom) =
            compute_panel_geom(mon, wa, eff_dpi, left_aligned, ctx.dock_left, ctx.dock_right);
        ctx.state.panel_width = effective_w;
        ctx.geom = Some(geom);
        if !ctx.visible {
            return None;
        }
        Some((ctx.hwnd_topbar, ctx.hwnd_panel, geom, eff_dpi, eff_scale))
    });
    let _ = hwnd;
    if let Some((tb, pn, geom, dpi, eff_scale)) = update {
        log(&format!(
            "[dpi] changed dpi={dpi:.0} ui_scale={eff_scale:.2} pan={}x{} top={}x{}",
            geom.pan_w, geom.pan_h, geom.top_w, geom.top_h
        ));
        topbar_webview::set_zoom_factor(eff_scale as f64);
        pinned_webview::set_zoom_factor(eff_scale as f64);
        place_panels_initial(&geom, tb, pn, 0);
        topbar_webview::resize_to_client(tb);
        pinned_webview::resize_to_panel(pn, dpi);
        push_settings_state(false, None);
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
        WM_DPICHANGED => {
            handle_dpi_changed(hwnd, wparam);
            LRESULT(0)
        }
        WM_SIZE => {
            topbar_webview::resize_to_client(hwnd);
            windows::Win32::UI::WindowsAndMessaging::DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_NCHITTEST => {
            if topbar_webview::nchittest_is_transparent(hwnd, lparam) {
                LRESULT(HTTRANSPARENT as isize)
            } else {
                windows::Win32::UI::WindowsAndMessaging::DefWindowProcW(hwnd, msg, wparam, lparam)
            }
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let _hdc = BeginPaint(hwnd, &mut ps);
            let _ = EndPaint(hwnd, &ps);
            sync_overlay_tip();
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
            dismiss_popovers_on("topbar");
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
        WM_MOUSEWHEEL => {
            handle_mouse_wheel(wparam, lparam);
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
        WM_KITE_TRAY => {
            let event = lparam.0 as u32;
            match event {
                WM_LBUTTONUP | WM_LBUTTONDBLCLK => {
                    // 防止双击时先收到 WM_LBUTTONUP 又收到 WM_LBUTTONDBLCLK 导致开后立刻关
                    let allow = {
                        let lock = LAST_TRAY_TOGGLE.get_or_init(|| std::sync::Mutex::new(None));
                        if let Ok(mut last) = lock.lock() {
                            let now = Instant::now();
                            let ok = last
                                .map(|t| now.duration_since(t).as_millis() >= 450)
                                .unwrap_or(true);
                            if ok {
                                *last = Some(now);
                            }
                            ok
                        } else {
                            true
                        }
                    };
                    if allow {
                        log(&format!("[tray] toggle from tray icon (event={event:#x})"));
                        toggle_panels();
                    }
                }
                WM_RBUTTONUP | WM_CONTEXTMENU => {
                    show_kite_exit_menu(hwnd);
                }
                _ => {}
            }
            LRESULT(0)
        }
        WM_TIMER => {
            if wparam.0 == TIMER_TICK_ID {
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
                    let mut pinned_sync = false;
                    let icon_paths = if let Some(apps) = crate::apps::take_ready() {
                        let changed = ctx.state.install_scanned_apps(apps);
                        if changed {
                            pinned_sync = true;
                            ctx.state.icon_paths_for_viewport(24)
                        } else if ctx.visible {
                            ctx.state.icon_paths_for_viewport(8)
                        } else {
                            Vec::new()
                        }
                    } else if ctx.visible {
                        ctx.state.icon_paths_for_viewport(8)
                    } else {
                        Vec::new()
                    };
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
                        if ctx.anim.is_some() {
                            ctx.dirty_during_anim = true;
                            None
                        } else {
                            Some((ctx.hwnd_topbar, ctx.hwnd_panel))
                        }
                    } else {
                        None
                    };
                    Some((inv, menu_check, icon_paths, pinned_sync))
                });
                if let Some((inv, menu_check, icons, pinned_sync)) = tick_res {
                    load_icons(&icons);
                    if pinned_sync {
                        sync_pinned_webview_data();
                    }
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

                // 每 1.5s ~ 2s 推送一次系统监控与 SMTC 媒体状态（仅在有面板/顶栏可见时）
                let tick_idx = CTX.with(|cell| {
                    cell.borrow()
                        .as_ref()
                        .filter(|c| c.visible)
                        .map(|c| c.tick_half_sec)
                });
                if let Some(t) = tick_idx {
                    if t % 4 == 0 {
                        push_sysmon_update();
                    }
                    if t % 3 == 0 {
                        push_smtc_update();
                    }
                    if t <= 6 || t % 4 == 2 {
                        push_controls_update();
                    }
                    sync_overlay_tip();
                } else {
                    overlay_tip::hide();
                }
            } else if wparam.0 == TIMER_SUSPEND_ID {
                let _ = KillTimer(hwnd, TIMER_SUSPEND_ID);
                if !is_panel_visible() {
                    push_json_to_both_webviews(r#"{"type":"panel_visibility","visible":false}"#);
                    topbar_webview::suspend_for_background();
                    pinned_webview::suspend_for_background();
                    apps::trim_memory_caches();
                    trim_self_working_set();
                }
            } else if wparam.0 == TIMER_QUIT_ID {
                log("[timer] auto exit");
                let _ = DestroyWindow(hwnd);
            } else {
                topbar_webview::handle_timer(hwnd, wparam.0);
            }
            LRESULT(0)
        }
        WM_CLOSE => {
            let _ = DestroyWindow(hwnd);
            LRESULT(0)
        }
        WM_DESTROY => {
            overlay_tip::hide();
            notify_toast::hide();
            remove_kite_tray_icon(hwnd);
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
            let created = WM_TASKBAR_CREATED.load(Ordering::Relaxed);
            if created != 0 && msg == created {
                add_kite_tray_icon(hwnd);
                return LRESULT(0);
            }
            let sh_msg = WM_SHELLHOOK.load(Ordering::Relaxed);
            if sh_msg != 0 && msg == sh_msg {
                let code = wparam.0;
                let target = HWND(lparam.0 as *mut _);
                if code == HSHELL_FLASH {
                    tray::mark_hwnd_flashing(target);
                    emit_flash_notification_for_hwnd(target);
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
        WM_DPICHANGED => {
            handle_dpi_changed(hwnd, wparam);
            LRESULT(0)
        }
        WM_SIZE => {
            let dpi = CTX.with(|cell| {
                cell.borrow()
                    .as_ref()
                    .map(|c| c.current_dpi * c.effective_ui_scale)
                    .unwrap_or(96.0)
            });
            pinned_webview::resize_to_panel(hwnd, dpi);
            windows::Win32::UI::WindowsAndMessaging::DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            CTX.with(|cell| {
                if let Some(ctx) = cell.borrow_mut().as_mut() {
                    let AppCtx {
                        state,
                        renderer,
                        current_dpi,
                        effective_ui_scale,
                        ..
                    } = ctx;
                    renderer.render_panel(hwnd, hdc, state, *current_dpi * *effective_ui_scale);
                }
            });
            let _ = EndPaint(hwnd, &ps);
            sync_overlay_tip();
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
            let drag_move = CTX.with(|cell| {
                let mut guard = cell.borrow_mut();
                let ctx = guard.as_mut()?;
                if ctx.state.drag.is_some() {
                    let spot = pin_drop_spot(&ctx.state, x, y);
                    if let Some(drag) = ctx.state.drag.as_mut() {
                        drag.x = x;
                        drag.y = y;
                        drag.spot = spot;
                    }
                    return Some(true);
                }
                if let Some(hold) = &ctx.hold {
                    let dx = x - hold.x;
                    let dy = y - hold.y;
                    if dx * dx + dy * dy > 12.0 * 12.0 {
                        ctx.hold = None;
                        let _ = KillTimer(hwnd, TIMER_HOLD_ID);
                    }
                }
                Some(false)
            });
            if drag_move == Some(true) {
                let _ = InvalidateRect(hwnd, None, false);
                return LRESULT(0);
            }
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
                sync_overlay_tip();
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
                sync_overlay_tip();
            }
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            dismiss_popovers_on("topbar");
            let (x, y) = px_to_dip(lparam);
            let row = CTX.with(|cell| {
                cell.borrow()
                    .as_ref()
                    .and_then(|ctx| match hit_test_panel(&ctx.state, x, y) {
                        Some(HitTarget::AllAppRow(idx)) if ctx.state.drag.is_none() => Some(idx),
                        _ => None,
                    })
            });
            if let Some(idx) = row {
                CTX.with(|cell| {
                    if let Some(ctx) = cell.borrow_mut().as_mut() {
                        ctx.hold = Some(HoldPress {
                            app_index: idx,
                            x,
                            y,
                        });
                    }
                });
                let _ = SetCapture(hwnd);
                let _ = SetTimer(hwnd, TIMER_HOLD_ID, HOLD_MS, None);
            } else {
                handle_lbutton_panel(hwnd, x, y);
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let (x, y) = px_to_dip(lparam);
            let _ = KillTimer(hwnd, TIMER_HOLD_ID);
            let _ = ReleaseCapture();
            let outcome = CTX.with(|cell| {
                let mut guard = cell.borrow_mut();
                let ctx = guard.as_mut()?;
                if let Some(drag) = ctx.state.drag.take() {
                    let app = ctx.state.installed_apps.get(drag.app_index)?;
                    let path = app.lnk_path.clone();
                    let name = app.name.clone();
                    ctx.state.place_lnk(&path, &name, drag.spot);
                    return Some(HoldUp::Dropped {
                        path: Some(path),
                        topbar: ctx.hwnd_topbar,
                    });
                }
                let hold = ctx.hold.take()?;
                let dx = x - hold.x;
                let dy = y - hold.y;
                if dx * dx + dy * dy > 12.0 * 12.0 {
                    return None;
                }
                let app = ctx.state.installed_apps.get(hold.app_index)?;
                Some(HoldUp::Launch {
                    name: app.name.clone(),
                    path: app.lnk_path.clone(),
                })
            });
            match outcome {
                Some(HoldUp::Dropped { path, topbar }) => {
                    if let Some(path) = path {
                        load_icons(&[path]);
                    }
                    sync_pinned_webview_data();
                    invalidate_both_hwnds(topbar, hwnd);
                }
                Some(HoldUp::Launch { name, path }) => {
                    if shell_open(hwnd, &path) {
                        hide_panels();
                    } else {
                        let err_hwnds = CTX.with(|cell| {
                            let mut guard = cell.borrow_mut();
                            let ctx = guard.as_mut()?;
                            ctx.state.show_toast(format!("未能直接启动「{name}」"));
                            Some((ctx.hwnd_topbar, ctx.hwnd_panel))
                        });
                        if let Some((tb, pn)) = err_hwnds {
                            invalidate_both_hwnds(tb, pn);
                        }
                    }
                }
                None => {}
            }
            LRESULT(0)
        }
        WM_TIMER => {
            if wparam.0 == TIMER_HOLD_ID {
                let _ = KillTimer(hwnd, TIMER_HOLD_ID);
                let down = (GetKeyState(VK_LBUTTON.0 as i32) as u16 & 0x8000) != 0;
                if down {
                    begin_hold_drag(hwnd);
                } else {
                    CTX.with(|cell| {
                        if let Some(ctx) = cell.borrow_mut().as_mut() {
                            ctx.hold = None;
                        }
                    });
                }
            }
            LRESULT(0)
        }
        WM_LBUTTONDBLCLK => {
            let (x, y) = px_to_dip(lparam);
            handle_dblclk_panel(hwnd, x, y);
            LRESULT(0)
        }
        WM_RBUTTONUP => {
            dismiss_popovers_on("topbar");
            let (x, y) = px_to_dip(lparam);
            handle_rbutton_panel(hwnd, x, y);
            LRESULT(0)
        }
        WM_KITE_WEBVIEW_PUSH => {
            drain_webview_push_queue();
            LRESULT(0)
        }
        notify_toast::WM_KITE_NOTIFY_INCOMING => {
            handle_incoming_notifications();
            LRESULT(0)
        }
        WM_KITE_HIDE => {
            hide_panels();
            LRESULT(0)
        }
        0x031D /* WM_CLIPBOARDUPDATE */ => {
            if clipboard::on_clipboard_update(hwnd) {
                push_clipboard_update();
            }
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
        WM_MOUSEWHEEL => {
            handle_mouse_wheel(wparam, lparam);
            LRESULT(0)
        }
        pins::WM_KITE_PINS_READY => {
            let ready = CTX.with(|cell| {
                let mut guard = cell.borrow_mut();
                let ctx = guard.as_mut()?;
                let pins = pins::take_ready()?;
                ctx.state.apply_initial_pins(pins);
                let icons = ctx.state.icon_paths_for_viewport(32);
                Some((ctx.visible, ctx.hwnd_topbar, icons))
            });
            if let Some((paint, tb, icons)) = ready {
                load_icons(&icons);
                sync_pinned_webview_data();
                if paint {
                    invalidate_both_hwnds(tb, hwnd);
                }
            }
            LRESULT(0)
        }
        WM_KITE_APPS_READY => {
            let ready = CTX.with(|cell| {
                let mut guard = cell.borrow_mut();
                let ctx = guard.as_mut()?;
                let apps = crate::apps::take_ready()?;
                let changed = ctx.state.install_scanned_apps(apps);
                if !changed {
                    return None;
                }
                let mut icons = ctx.state.icon_paths_for_viewport(24);
                if ctx.visible && ctx.state.right_tab == RightTab::AllApps {
                    icons.extend(ctx.state.icon_paths_for_viewport(24));
                }
                let paint = ctx.visible;
                Some((paint, icons))
            });
            if let Some((paint, icons)) = ready {
                load_icons(&icons);
                sync_pinned_webview_data();
                if paint {
                    let _ = InvalidateRect(hwnd, None, false);
                }
            }
            LRESULT(0)
        }
        updater::WM_KITE_UPDATE_STATE => {
            push_update_state_public();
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
                    emit_flash_notification_for_hwnd(target);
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

fn kite_tray_tip(replace_start_menu: bool) -> String {
    if replace_start_menu {
        format!("Kite v{KITE_VERSION} (Win)")
    } else {
        format!("Kite v{KITE_VERSION} (Win+S)")
    }
}

/// 用公开的 Shell_NotifyIcon 给 Kite 自己挂一枚通知区域图标。
/// 新图标由系统放进「显示隐藏的图标」，不改系统托盘策略。
unsafe fn add_kite_tray_icon(hwnd: HWND) {
    let Ok(module) = GetModuleHandleW(PCWSTR::null()) else {
        log("[tray] GetModuleHandleW failed, skip resident icon");
        return;
    };
    let icon = LoadIconW(
        windows::Win32::Foundation::HINSTANCE(module.0),
        PCWSTR(1 as *const u16),
    )
    .unwrap_or_default();
    if icon.0.is_null() {
        log("[tray] resident icon skipped, application icon missing");
        return;
    }
    let cfg = settings::load_settings();
    let mut tip = [0u16; 128];
    let text = wide(&kite_tray_tip(cfg.replace_start_menu));
    let n = text.len().min(tip.len());
    tip[..n].copy_from_slice(&text[..n]);
    let nid = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: KITE_TRAY_ID,
        uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
        uCallbackMessage: WM_KITE_TRAY,
        hIcon: icon,
        szTip: tip,
        ..Default::default()
    };
    let added = Shell_NotifyIconW(NIM_ADD, &nid).as_bool()
        || Shell_NotifyIconW(NIM_MODIFY, &nid).as_bool();
    log(&format!("[tray] resident icon add={added}"));
}

unsafe fn update_kite_tray_icon_tip(hwnd: HWND, replace_start_menu: bool) {
    let mut tip = [0u16; 128];
    let text = wide(&kite_tray_tip(replace_start_menu));
    let n = text.len().min(tip.len());
    tip[..n].copy_from_slice(&text[..n]);
    let nid = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: KITE_TRAY_ID,
        uFlags: NIF_TIP,
        szTip: tip,
        ..Default::default()
    };
    let _ = Shell_NotifyIconW(NIM_MODIFY, &nid);
}

unsafe fn remove_kite_tray_icon(hwnd: HWND) {
    let nid = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: KITE_TRAY_ID,
        ..Default::default()
    };
    let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
}

unsafe fn show_kite_exit_menu(hwnd: HWND) {
    let Ok(menu) = CreatePopupMenu() else {
        return;
    };
    let cfg = settings::load_settings();
    let open_text = if cfg.replace_start_menu {
        "打开 Kite (Win)"
    } else {
        "打开 Kite (Win+S)"
    };
    let open_label = wide(open_text);
    let settings_label = wide("设置");
    let avail_update = updater::available_release_tag_and_url();
    let ver_text = if let Some((tag, _)) = &avail_update {
        format!("发现新版本 {tag}（点击更新）")
    } else {
        format!("Kite v{KITE_VERSION}")
    };
    let ver_label = wide(&ver_text);
    let ver_flags = if avail_update.is_some() {
        MF_STRING
    } else {
        MF_STRING | MF_GRAYED
    };
    let exit_label = wide("退出");
    let _ = AppendMenuW(menu, MF_STRING, KITE_TRAY_OPEN, PCWSTR(open_label.as_ptr()));
    let _ = AppendMenuW(
        menu,
        MF_STRING,
        KITE_TRAY_SETTINGS,
        PCWSTR(settings_label.as_ptr()),
    );
    let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
    let _ = AppendMenuW(menu, ver_flags, KITE_TRAY_VERSION, PCWSTR(ver_label.as_ptr()));
    if AppendMenuW(menu, MF_STRING, KITE_TRAY_EXIT, PCWSTR(exit_label.as_ptr())).is_err() {
        let _ = DestroyMenu(menu);
        return;
    }
    let mut pt = POINT::default();
    let _ = GetCursorPos(&mut pt);
    let _ = SetForegroundWindow(hwnd);
    let cmd = TrackPopupMenu(menu, TPM_RETURNCMD, pt.x, pt.y, 0, hwnd, None);
    let _ = DestroyMenu(menu);
    let _ = PostMessageW(hwnd, WM_NULL, WPARAM(0), LPARAM(0));
    match cmd.0 as usize {
        KITE_TRAY_OPEN => {
            log("[tray] open from notification icon menu");
            show_panels();
        }
        KITE_TRAY_SETTINGS | KITE_TRAY_VERSION => {
            log("[tray] settings/update from notification icon menu");
            show_panels();
            push_settings_state(true, None);
            push_update_state_public();
        }
        KITE_TRAY_EXIT => {
            log("[tray] exit from notification icon");
            let _ = DestroyWindow(hwnd);
        }
        _ => {}
    }
}

fn main() {
    std::panic::set_hook(Box::new(|info| {
        log(&format!("[PANIC] {}", info));
    }));

    let opts = parse_cli();
    updater::cleanup_old_binary();
    let pid = unsafe { GetCurrentProcessId() };
    let exe_str = std::env::current_exe()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|_| "<unknown>".to_string());
    let cwd_str = std::env::current_dir()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|_| "<unknown>".to_string());
    if opts.secs > 0 {
        log(&format!(
            "=== kite start (pid={pid}, auto exit in {}s, exe={exe_str}, cwd={cwd_str}) ===",
            opts.secs
        ));
    } else {
        log(&format!(
            "=== kite start (pid={pid}, resident mode, exe={exe_str}, cwd={cwd_str}) ==="
        ));
    }

    unsafe {
        let mut mutex = None;
        let max_attempts = if opts.post_update { 25 } else { 1 };
        for attempt in 0..max_attempts {
            let h = CreateMutexW(
                None,
                false,
                PCWSTR(wide("Local\\KiteSingleInstanceMutex").as_ptr()),
            )
            .ok();
            if GetLastError() == ERROR_ALREADY_EXISTS {
                if let Some(h) = h {
                    let _ = CloseHandle(h);
                }
                if opts.post_update && attempt + 1 < max_attempts {
                    std::thread::sleep(std::time::Duration::from_millis(200));
                    continue;
                }
                log("[info] another Kite instance is already running");
                if !opts.silent {
                    let cls = wide("KiteTopBarWindow");
                    if let Ok(existing) = FindWindowW(PCWSTR(cls.as_ptr()), PCWSTR::null()) {
                        if !existing.0.is_null() {
                            log("[info] waking existing Kite instance");
                            let _ = PostMessageW(existing, WM_KITE_TOGGLE, WPARAM(0), LPARAM(0));
                        }
                    }
                }
                return;
            }
            mutex = h;
            break;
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
        let app_icon = LoadIconW(hinst_f, PCWSTR(1 as *const u16)).unwrap_or_default();
        if app_icon.0.is_null() {
            log("[icon] application icon resource was not loaded");
        }

        let wc_top = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(topbar_wndproc),
            hInstance: hinst_f,
            hIcon: app_icon,
            hCursor: LoadCursorW(hinst_f, IDC_ARROW).unwrap_or_default(),
            hbrBackground: HBRUSH::default(),
            lpszClassName: PCWSTR(cls_top.as_ptr()),
            ..Default::default()
        };
        let wc_pan = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW | CS_DBLCLKS,
            lpfnWndProc: Some(panel_wndproc),
            hInstance: hinst_f,
            hIcon: app_icon,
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
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOREDIRECTIONBITMAP,
            PCWSTR(cls_top.as_ptr()),
            PCWSTR(wide("Kite TopBar").as_ptr()),
            WS_POPUP,
            0,
            0,
            TOPBAR_HOST_W as i32,
            TOPBAR_HOST_H as i32,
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

        apply_topbar_frame(hwnd_topbar);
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

        let (initial_dock_left, initial_dock_right) = load_widgets_layout_json()
            .as_deref()
            .map(parse_dock_flags_from_layout_json)
            .unwrap_or((false, false));

        let initial_settings = settings::load_settings();
        let initial_ui_scale = settings::clamp_ui_scale(initial_settings.ui_scale);

        CTX.with(|cell| {
            *cell.borrow_mut() = Some(AppCtx {
                hwnd_topbar,
                hwnd_panel,
                visible: false,
                current_dpi: 96.0,
                ui_scale: initial_ui_scale,
                effective_ui_scale: initial_ui_scale,
                dock_left: initial_dock_left,
                dock_right: initial_dock_right,
                last_mon: None,
                last_wa: None,
                show_instant: None,
                tray_menu_pid: None,
                tick_half_sec: 0,
                geom: None,
                anim: None,
                dirty_during_anim: false,
                hold: None,
                state: AppState::new(),
                renderer,
            });
        });

        topbar_webview::set_zoom_factor(initial_ui_scale as f64);
        pinned_webview::set_zoom_factor(initial_ui_scale as f64);
        overlay_tip::init(hinst_f);
        notify_toast::init(hinst_f, activate_notification_app);
        notify_toast::set_enabled(initial_settings.notify_toast_enabled);
        notify_toast::start_system_toast_listener(hwnd_panel.0 as isize);
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        topbar_webview::attach(hwnd_topbar);
        pinned_webview::attach(hwnd_panel);
        clipboard::install(hwnd_panel);
        smtc::start_worker();
        controls::start_worker();
        apps::start_scan(hwnd_panel.0 as isize);
        request_pins_import_if_needed(hwnd_panel);
        updater::set_hwnds(hwnd_panel.0 as isize, hwnd_topbar.0 as isize);
        std::thread::spawn(|| {
            std::thread::sleep(std::time::Duration::from_secs(8));
            updater::check_async(false);
        });

        tray_proxy::start_proxy(hwnd_panel.0 as isize);
        std::thread::spawn(|| {
            std::thread::sleep(std::time::Duration::from_millis(120));
            let _ = tray::resync_hidden_tray_apps();
            std::thread::sleep(std::time::Duration::from_millis(3000));
            let _ = tray::resync_hidden_tray_apps();
        });

        settings::ensure_default_auto_start();
        let initial_mode = if initial_settings.replace_start_menu {
            TriggerMode::WinTap
        } else {
            TriggerMode::WinS
        };
        hook::configure(hwnd_topbar.0 as isize, initial_mode);
        let hook = match hook::install(hinst_f) {
            Ok(h) => h,
            Err(e) => {
                log(&format!("[fatal] SetWindowsHookExW failed: {:?}", e));
                tray_proxy::stop_proxy();
                return;
            }
        };
        hook::set_replace_start_menu(hinst_f, initial_settings.replace_start_menu);
        log(&format!(
            "[hook] WH_KEYBOARD_LL installed (mode={:?}, replace_start_menu={})",
            initial_mode, initial_settings.replace_start_menu
        ));

        let taskbar_created = RegisterWindowMessageW(PCWSTR(wide("TaskbarCreated").as_ptr()));
        WM_TASKBAR_CREATED.store(taskbar_created, Ordering::Relaxed);
        add_kite_tray_icon(hwnd_topbar);

        if opts.secs > 0 {
            let _ = SetTimer(hwnd_topbar, TIMER_QUIT_ID, (opts.secs * 1000) as u32, None);
        }

        if opts.show_on_start
            || opts.post_update
            || (!opts.silent && !initial_settings.onboarding_completed)
        {
            show_panels();
        } else {
            // 静默后台启动时，等待首次 WebView2 挂载就绪后再进入低内存挂起态
            let _ = SetTimer(hwnd_topbar, TIMER_SUSPEND_ID, 4500, None);
        }

        let mut msg = MSG::default();
        'main_loop: loop {
            if !is_animating() {
                if !GetMessageW(&mut msg, HWND::default(), 0, 0).as_bool() {
                    break;
                }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            } else {
                while PeekMessageW(&mut msg, HWND::default(), 0, 0, PM_REMOVE).as_bool() {
                    if msg.message == WM_QUIT {
                        break 'main_loop;
                    }
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
                if is_animating() {
                    tick_panel_anim();
                }
                if is_animating() {
                    if DwmFlush().is_err() {
                        std::thread::sleep(std::time::Duration::from_millis(8));
                    }
                }
            }
        }

        if shell_hook_ok {
            let _ = DeregisterShellHookWindow(hwnd_panel);
        }
        clipboard::uninstall(hwnd_panel);
        hook::uninstall(hook);
        tray_proxy::stop_proxy();
        if let Some(h) = mutex {
            let _ = CloseHandle(h);
        }
        log("=== kite exit, hooks released cleanly ===");
    }
}

#[cfg(test)]
mod tests {
    use super::compute_panel_geom;
    use crate::layout::DOCK_COL_EXTRA_W;
    use windows::Win32::Foundation::RECT;

    #[test]
    fn center_app_area_stays_anchored_when_side_docks_toggle() {
        let mon = RECT {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
        };
        let wa = RECT {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1032,
        };
        let extra = DOCK_COL_EXTRA_W.round() as i32;

        let (_, g_none) = compute_panel_geom(mon, wa, 96.0, false, false, false);
        let (_, g_left) = compute_panel_geom(mon, wa, 96.0, false, true, false);
        let (_, g_right) = compute_panel_geom(mon, wa, 96.0, false, false, true);
        let (_, g_both) = compute_panel_geom(mon, wa, 96.0, false, true, true);

        // 中间应用区屏幕左边缘在四种停靠组合下完全保持一致
        assert_eq!(g_none.x, g_right.x);
        assert_eq!(g_none.x, g_left.x + extra);
        assert_eq!(g_none.x, g_both.x + extra);

        // 顶栏始终与主面板中心对称对齐
        assert_eq!(g_none.top_x + g_none.top_w / 2, g_none.x + g_none.pan_w / 2);
        assert_eq!(g_left.top_x + g_left.top_w / 2, g_left.x + g_left.pan_w / 2);
        assert_eq!(g_right.top_x + g_right.top_w / 2, g_right.x + g_right.pan_w / 2);
        assert_eq!(g_both.top_x + g_both.top_w / 2, g_both.x + g_both.pan_w / 2);
    }
}
