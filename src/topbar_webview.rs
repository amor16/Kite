//! 顶栏 HWND 的 WebView2 绘制层。
//!
//! 创建失败时不改扩展样式，主窗口继续用 Direct2D 的 `render_topbar`。
//! 回调由主消息循环派发，这里不嵌套 `GetMessage`。

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;

mod embedded_ui {
    include!(concat!(env!("OUT_DIR"), "/embedded_ui.rs"));
}

use webview2_com::Microsoft::Web::WebView2::Win32::{
    CreateCoreWebView2EnvironmentWithOptions, ICoreWebView2, ICoreWebView2_19, ICoreWebView2_3,
    ICoreWebView2AcceleratorKeyPressedEventArgs, ICoreWebView2Controller,
    ICoreWebView2Controller2, ICoreWebView2Environment, ICoreWebView2EnvironmentOptions,
    ICoreWebView2Settings, ICoreWebView2Settings5, ICoreWebView2WebMessageReceivedEventArgs,
    COREWEBVIEW2_COLOR,
    COREWEBVIEW2_HOST_RESOURCE_ACCESS_KIND_ALLOW, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW,
    COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL, COREWEBVIEW2_WEB_ERROR_STATUS,
};
use webview2_com::{
    take_pwstr, AcceleratorKeyPressedEventHandler, CoreWebView2EnvironmentOptions,
    CreateCoreWebView2ControllerCompletedHandler, CreateCoreWebView2EnvironmentCompletedHandler,
    NavigationCompletedEventHandler, TrySuspendCompletedHandler, WebMessageReceivedEventHandler,
};
use windows::core::{Interface, PCWSTR, PWSTR};
use windows::Win32::Foundation::{BOOL, HWND, LPARAM, POINT, RECT};
use windows::Win32::Graphics::Gdi::{
    CombineRgn, CreateRoundRectRgn, DeleteObject, ScreenToClient, SetWindowRgn, HRGN, RGN_OR,
};
use windows::Win32::System::WinRT::EventRegistrationToken;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::SetFocus;
use windows::Win32::UI::WindowsAndMessaging::{
    GetClientRect, GetWindow, IsWindowVisible, MessageBoxW, GW_CHILD, MB_ICONERROR, MB_OK,
};

use crate::layout::{TOPBAR_CAPSULE_H, TOPBAR_CAPSULE_PAD_TOP};

pub(crate) const VIRTUAL_HOST_NAME: &str = "kite.topbar.local";

static READY: AtomicBool = AtomicBool::new(false);
static STARTED: AtomicBool = AtomicBool::new(false);
static SUSPENDED: AtomicBool = AtomicBool::new(false);
static CURRENT_ZOOM_BITS: std::sync::atomic::AtomicU64 =
    std::sync::atomic::AtomicU64::new(1.0_f64.to_bits());

type EnvCallback = Box<dyn FnOnce(Result<ICoreWebView2Environment, String>)>;

enum SharedEnvState {
    Idle,
    Creating(Vec<EnvCallback>),
    Ready(ICoreWebView2Environment),
    Failed(String),
}

thread_local! {
    static SHARED_ENV: RefCell<SharedEnvState> = const { RefCell::new(SharedEnvState::Idle) };
}

fn build_browser_args() -> String {
    let mut args = String::from(
        "--renderer-process-limit=1 \
         --num-raster-threads=1 \
         --disable-background-networking \
         --disable-sync \
         --disable-default-apps \
         --disable-extensions \
         --disable-component-update \
         --disable-domain-reliability \
         --metrics-recording-only \
         --js-flags=--max-old-space-size=96",
    );
    // 默认关闭 Chromium 独立硬件 GPU 显存/纹理池（可将 gpu-process 从 ~125 MB 降至 ~12 MB）；
    // 如需强制开启硬件加速可设置环境变量 KITE_ENABLE_GPU=1。
    if std::env::var("KITE_ENABLE_GPU").ok().as_deref() != Some("1") {
        args.push_str(" --disable-gpu");
    }
    if let Ok(extra) = std::env::var("KITE_WV2_EXTRA_ARGS") {
        let trimmed = extra.trim();
        if !trimmed.is_empty() {
            args.push(' ');
            args.push_str(trimmed);
        }
    }
    args
}

/// 所有 WebView2 控制器共享同一个 `ICoreWebView2Environment`，统一注入低内存启动参数并避免重复初始化竞争。
pub(crate) unsafe fn with_shared_environment<F>(cb: F)
where
    F: FnOnce(Result<ICoreWebView2Environment, String>) + 'static,
{
    let mut cb_opt = Some(cb);
    let immediate: Option<Result<ICoreWebView2Environment, String>> = SHARED_ENV.with(|cell| {
        let mut guard = cell.borrow_mut();
        match &mut *guard {
            SharedEnvState::Ready(env) => Some(Ok(env.clone())),
            SharedEnvState::Failed(err) => Some(Err(err.clone())),
            SharedEnvState::Creating(waiters) => {
                if let Some(f) = cb_opt.take() {
                    waiters.push(Box::new(f));
                }
                None
            }
            SharedEnvState::Idle => {
                let mut waiters: Vec<EnvCallback> = Vec::new();
                if let Some(f) = cb_opt.take() {
                    waiters.push(Box::new(f));
                }
                *guard = SharedEnvState::Creating(waiters);
                None
            }
        }
    });
    if let Some(res) = immediate {
        if let Some(f) = cb_opt.take() {
            f(res);
        }
        return;
    }

    let need_start = SHARED_ENV.with(|cell| {
        matches!(&*cell.borrow(), SharedEnvState::Creating(w) if w.len() == 1)
    });
    if !need_start {
        return;
    }

    let dir = match ensure_user_data_dir() {
        Ok(d) => d,
        Err(err) => {
            let msg = format!("user_data_dir unavailable: {err}");
            finish_shared_environment(Err(msg));
            return;
        }
    };
    let args = build_browser_args();
    crate::log(&format!(
        "[webview2] creating shared environment user_data_dir={dir} args={args}"
    ));

    let opts = CoreWebView2EnvironmentOptions::default();
    opts.set_additional_browser_arguments(args);
    opts.set_are_browser_extensions_enabled(false);
    let options: ICoreWebView2EnvironmentOptions = opts.into();

    let dir_w = crate::wide(&dir);
    let handler = CreateCoreWebView2EnvironmentCompletedHandler::create(Box::new(
        move |hr, environment| {
            let res = match (hr, environment) {
                (Ok(()), Some(env)) => {
                    crate::log("[webview2] shared environment ready");
                    Ok(env)
                }
                (Err(e), _) => Err(format!("WebView2 environment failed: {e}")),
                (Ok(()), None) => Err("WebView2 environment missing".to_string()),
            };
            finish_shared_environment(res);
            Ok(())
        },
    ));

    if let Err(e) = CreateCoreWebView2EnvironmentWithOptions(
        PCWSTR::null(),
        PCWSTR(dir_w.as_ptr()),
        &options,
        &handler,
    ) {
        finish_shared_environment(Err(format!(
            "CreateCoreWebView2EnvironmentWithOptions failed: {e}"
        )));
    }
}

fn finish_shared_environment(res: Result<ICoreWebView2Environment, String>) {
    let waiters = SHARED_ENV.with(|cell| {
        let mut guard = cell.borrow_mut();
        let prev = match &res {
            Ok(env) => std::mem::replace(&mut *guard, SharedEnvState::Ready(env.clone())),
            Err(err) => std::mem::replace(&mut *guard, SharedEnvState::Failed(err.clone())),
        };
        match prev {
            SharedEnvState::Creating(w) => w,
            _ => Vec::new(),
        }
    });
    for cb in waiters {
        cb(res.clone());
    }
}

pub(crate) unsafe fn map_icon_virtual_host(webview: &ICoreWebView2, tag: &str) {
    let Ok(icon_dir) = crate::apps::icon_cache_dir() else {
        return;
    };
    let Ok(webview3) = webview.cast::<ICoreWebView2_3>() else {
        return;
    };
    let host_w = crate::wide(crate::apps::ICON_VIRTUAL_HOST);
    let dir_w = crate::wide(&icon_dir);
    if let Err(e) = webview3.SetVirtualHostNameToFolderMapping(
        PCWSTR(host_w.as_ptr()),
        PCWSTR(dir_w.as_ptr()),
        COREWEBVIEW2_HOST_RESOURCE_ACCESS_KIND_ALLOW,
    ) {
        crate::log(&format!("[{tag}] map icon virtual host failed: {e}"));
    }
}

pub(crate) unsafe fn apply_memory_level(webview: &ICoreWebView2, low: bool, tag: &str) {
    if let Ok(wv19) = webview.cast::<ICoreWebView2_19>() {
        let level = if low {
            COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW
        } else {
            COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL
        };
        if let Err(e) = wv19.SetMemoryUsageTargetLevel(level) {
            crate::log(&format!(
                "[{tag}] SetMemoryUsageTargetLevel(low={low}) failed: {e}"
            ));
        }
    }
}

/// 禁用用户侧交互缩放（Ctrl+滚轮 / Ctrl+加减号 / 触摸板双指捏合），不影响宿主程序化调用 `SetZoomFactor`。
pub(crate) unsafe fn disable_user_zoom(settings: &ICoreWebView2Settings, tag: &str) {
    if let Err(e) = settings.SetIsZoomControlEnabled(false) {
        crate::log(&format!("[{tag}] SetIsZoomControlEnabled(false) failed: {e}"));
    }
    if let Ok(settings5) = settings.cast::<ICoreWebView2Settings5>() {
        if let Err(e) = settings5.SetIsPinchZoomEnabled(false) {
            crate::log(&format!("[{tag}] SetIsPinchZoomEnabled(false) failed: {e}"));
        }
    }
}

pub fn set_zoom_factor(zoom: f64) {
    let z = zoom.clamp(0.85, 1.5);
    CURRENT_ZOOM_BITS.store(z.to_bits(), Ordering::Release);
    let controller = WV.with(|cell| cell.borrow().as_ref().map(|h| h.controller.clone()));
    let Some(controller) = controller else {
        return;
    };
    unsafe {
        if let Err(e) = controller.SetZoomFactor(z) {
            crate::log(&format!("[topbar] SetZoomFactor({z:.2}) failed: {e}"));
        }
    }
}

fn current_zoom() -> f64 {
    f64::from_bits(CURRENT_ZOOM_BITS.load(Ordering::Acquire)).clamp(0.85, 1.5)
}

thread_local! {
    static WV: RefCell<Option<Host>> = const { RefCell::new(None) };
}

struct Host {
    controller: ICoreWebView2Controller,
    webview: ICoreWebView2,
    has_regions: bool,
    regions: Vec<PhysRect>,
}

impl Drop for Host {
    fn drop(&mut self) {
        unsafe {
            let _ = self.controller.Close();
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct PhysRect {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct CssRect {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

#[derive(Debug, PartialEq)]
enum HostMsg {
    WebSearch { query: String },
    LaunchApp { id: String, path: String },
    HitRegions { dpr: Option<f64>, regions: Vec<CssRect> },
    Mounted { component: String },
    NavigateHome,
    DismissOtherPopovers,
    PrefsChange {
        theme: String,
        resolved_theme: String,
        locale: String,
        resolved_locale: String,
    },
    WidgetRaw { raw_json: String, kind: WidgetRawKind },
    WidgetAction {
        action: String,
        text: Option<String>,
        command: Option<String>,
        session_id: Option<String>,
        value: Option<f64>,
    },
}

#[derive(Debug, PartialEq, Eq)]
enum WidgetRawKind {
    Sync,
    Drag,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum TopbarTarget {
    DevUrl(String),
    DistDir(String),
}

pub fn is_ready() -> bool {
    READY.load(Ordering::Acquire)
}

pub fn is_suspended() -> bool {
    SUSPENDED.load(Ordering::Acquire)
}

#[allow(dead_code)]
pub unsafe fn set_visible(visible: bool) {
    let info = WV.with(|cell| {
        cell.borrow()
            .as_ref()
            .map(|h| (h.controller.clone(), h.webview.clone()))
    });
    let Some((controller, webview)) = info else {
        return;
    };
    if visible {
        resume_webview_if_needed(&webview);
    }
    if let Err(e) = controller.SetIsVisible(visible) {
        crate::log(&format!("[topbar] SetIsVisible({visible}) failed: {e}"));
    }
}

unsafe fn resume_webview_if_needed(webview: &ICoreWebView2) {
    if SUSPENDED.swap(false, Ordering::AcqRel) {
        if let Ok(wv3) = webview.cast::<ICoreWebView2_3>() {
            if let Err(e) = wv3.Resume() {
                crate::log(&format!("[topbar] Resume failed: {e}"));
            } else {
                crate::log("[topbar] resumed from suspend");
            }
        }
    }
}

pub unsafe fn resume_for_foreground() {
    let info = WV.with(|cell| {
        cell.borrow()
            .as_ref()
            .map(|h| (h.controller.clone(), h.webview.clone()))
    });
    let Some((controller, webview)) = info else {
        return;
    };
    resume_webview_if_needed(&webview);
    apply_memory_level(&webview, false, "topbar");
    let _ = controller.SetIsVisible(true);
}

pub unsafe fn enter_background_low_mem() {
    let info = WV.with(|cell| {
        cell.borrow()
            .as_ref()
            .map(|h| (h.controller.clone(), h.webview.clone()))
    });
    let Some((controller, webview)) = info else {
        return;
    };
    let _ = controller.SetIsVisible(false);
    apply_memory_level(&webview, true, "topbar");
}

pub unsafe fn suspend_for_background() {
    if !is_ready() || SUSPENDED.load(Ordering::Acquire) || crate::is_panel_visible() {
        return;
    }
    let info = WV.with(|cell| {
        cell.borrow()
            .as_ref()
            .map(|h| (h.controller.clone(), h.webview.clone()))
    });
    let Some((controller, webview)) = info else {
        return;
    };
    let _ = controller.SetIsVisible(false);
    apply_memory_level(&webview, true, "topbar");
    let Ok(wv3) = webview.cast::<ICoreWebView2_3>() else {
        return;
    };
    let wv_clone = webview.clone();
    let handler = TrySuspendCompletedHandler::create(Box::new(move |hr, is_successful| {
        if hr.is_ok() && is_successful {
            if crate::is_panel_visible() {
                // 挂起回调完成瞬间面板已被重新呼出，立即唤醒避免黑屏
                let _ = unsafe { wv_clone.cast::<ICoreWebView2_3>().and_then(|w| w.Resume()) };
                SUSPENDED.store(false, Ordering::Release);
            } else {
                SUSPENDED.store(true, Ordering::Release);
                crate::log("[topbar] TrySuspend succeeded");
            }
        } else {
            crate::log(&format!(
                "[topbar] TrySuspend skipped/failed hr={hr:?} ok={is_successful}"
            ));
        }
        Ok(())
    }));
    if let Err(e) = wv3.TrySuspend(&handler) {
        crate::log(&format!("[topbar] TrySuspend call failed: {e}"));
    }
}

fn report_webview_error(hwnd: HWND, detail: &str) {
    crate::log(&format!("[topbar][ERROR] {detail}"));
    if std::env::var("KITE_NO_ERROR_DIALOG").ok().as_deref() == Some("1") {
        return;
    }
    let title = crate::wide("Kite TopBar WebView2 初始化失败");
    let body = crate::wide(&format!(
        "顶部胶囊栏 WebView2 初始化/加载失败（已禁止静默回退）：\n\n{detail}"
    ));
    unsafe {
        let _ = MessageBoxW(
            hwnd,
            PCWSTR(body.as_ptr()),
            PCWSTR(title.as_ptr()),
            MB_OK | MB_ICONERROR,
        );
    }
}

/// 在顶栏 HWND 上异步创建 WebView2。失败时写入完整日志并显式报错，不静默回退。
pub unsafe fn attach(hwnd: HWND) {
    if STARTED.swap(true, Ordering::AcqRel) {
        return;
    }
    crate::log(&format!(
        "[topbar] attach start hwnd={:#x}",
        hwnd.0 as usize
    ));
    with_shared_environment(move |env_res| {
        let environment = match env_res {
            Ok(env) => env,
            Err(err) => {
                report_webview_error(hwnd, &err);
                return;
            }
        };
        let ctrl_handler = CreateCoreWebView2ControllerCompletedHandler::create(Box::new(
            move |hr, controller| {
                if let Err(e) = hr {
                    report_webview_error(hwnd, &format!("WebView2 controller failed: {e}"));
                    return Ok(());
                }
                let Some(controller) = controller else {
                    report_webview_error(hwnd, "WebView2 controller missing");
                    return Ok(());
                };
                crate::log("[topbar] WebView2 controller created");
                if let Err(detail) = unsafe { finish_controller(hwnd, &controller) } {
                    let host = WV.with(|cell| cell.borrow_mut().take());
                    READY.store(false, Ordering::Release);
                    if host.is_none() {
                        let _ = unsafe { controller.Close() };
                    }
                    report_webview_error(hwnd, &detail);
                }
                Ok(())
            },
        ));
        if let Err(e) = unsafe { environment.CreateCoreWebView2Controller(hwnd, &ctrl_handler) } {
            report_webview_error(hwnd, &format!("CreateCoreWebView2Controller failed: {e}"));
        }
    });
}

pub unsafe fn resize_to_client(hwnd: HWND) {
    let info = WV.with(|cell| {
        cell.borrow().as_ref().map(|h| h.controller.clone())
    });
    let Some(controller) = info else {
        return;
    };
    if let Err(e) = controller.SetBounds(client_bounds(hwnd)) {
        crate::log(&format!("[topbar] SetBounds failed: {e}"));
    }
    // 窗口宽度改变后，先释放旧尺寸的裁剪区域，待前端 ResizeObserver 立即上报新的 hit_regions
    apply_default_capsule_rgn(hwnd);
}

pub unsafe fn focus_child(parent: HWND) {
    let Ok(child) = GetWindow(parent, GW_CHILD) else {
        return;
    };
    if !child.0.is_null() {
        let _ = SetFocus(child);
    }
}

pub fn push_raw_json(json: &str) {
    if !is_ready() {
        return;
    }
    let webview = WV.with(|cell| cell.borrow().as_ref().map(|h| h.webview.clone()));
    let Some(webview) = webview else {
        return;
    };
    let json_w = crate::wide(json);
    unsafe {
        if let Err(e) = webview.PostWebMessageAsJson(PCWSTR(json_w.as_ptr())) {
            crate::log(&format!("[topbar] push_raw_json failed: {e}"));
        }
    }
}

pub fn push_prefs(theme: &str, resolved_theme: &str, locale: &str, resolved_locale: &str) {
    if !is_ready() {
        return;
    }
    let webview = WV.with(|cell| cell.borrow().as_ref().map(|h| h.webview.clone()));
    let Some(webview) = webview else {
        return;
    };
    let json = format!(
        r#"{{"type":"sync_prefs","theme":"{}","resolvedTheme":"{}","locale":"{}","resolvedLocale":"{}"}}"#,
        escape_json_inner(theme),
        escape_json_inner(resolved_theme),
        escape_json_inner(locale),
        escape_json_inner(resolved_locale),
    );
    let json_w = crate::wide(&json);
    unsafe {
        if let Err(e) = webview.PostWebMessageAsJson(PCWSTR(json_w.as_ptr())) {
            crate::log(&format!("[topbar] push_prefs failed: {e}"));
        }
    }
}

fn escape_json_inner(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}

pub unsafe fn handle_timer(_hwnd: HWND, _id: usize) -> bool {
    false
}

/// 屏幕坐标不在交互矩形内时，宿主应返回 HTTRANSPARENT。
pub unsafe fn nchittest_is_transparent(host: HWND, lparam: LPARAM) -> bool {
    let (sx, sy) = unpack_screen(lparam);
    let mut pt = POINT { x: sx, y: sy };
    if !ScreenToClient(host, &mut pt).as_bool() {
        return false;
    }
    !client_point_hits(host, pt.x, pt.y)
}

unsafe fn finish_controller(
    hwnd: HWND,
    controller: &ICoreWebView2Controller,
) -> Result<(), String> {
    let controller2: ICoreWebView2Controller2 = controller
        .cast()
        .map_err(|e| format!("cast ICoreWebView2Controller2 failed: {e}"))?;
    controller2
        .SetDefaultBackgroundColor(COREWEBVIEW2_COLOR {
            A: 0,
            R: 0,
            G: 0,
            B: 0,
        })
        .map_err(|e| format!("SetDefaultBackgroundColor failed: {e}"))?;

    let webview = controller
        .CoreWebView2()
        .map_err(|e| format!("CoreWebView2 failed: {e}"))?;
    let settings = webview
        .Settings()
        .map_err(|e| format!("webview.Settings failed: {e}"))?;
    settings
        .SetIsWebMessageEnabled(true)
        .map_err(|e| format!("SetIsWebMessageEnabled failed: {e}"))?;
    settings
        .SetIsStatusBarEnabled(false)
        .map_err(|e| format!("SetIsStatusBarEnabled failed: {e}"))?;
    settings
        .SetAreDefaultContextMenusEnabled(false)
        .map_err(|e| format!("SetAreDefaultContextMenusEnabled failed: {e}"))?;
    disable_user_zoom(&settings, "topbar");

    let _ = controller.SetZoomFactor(current_zoom());
    let bounds = client_bounds(hwnd);
    controller
        .SetBounds(bounds)
        .map_err(|e| format!("SetBounds failed: {e}"))?;
    controller
        .SetIsVisible(true)
        .map_err(|e| format!("SetIsVisible failed: {e}"))?;
    crate::log(&format!(
        "[topbar] controller configured: bg=(0,0,0,0) bounds=({},{},{},{}) visible=true",
        bounds.left, bounds.top, bounds.right, bounds.bottom
    ));

    WV.with(|cell| {
        *cell.borrow_mut() = Some(Host {
            controller: controller.clone(),
            webview: webview.clone(),
            has_regions: false,
            regions: Vec::new(),
        });
    });

    let mut msg_token = EventRegistrationToken::default();
    webview
        .add_WebMessageReceived(
            &WebMessageReceivedEventHandler::create(Box::new(move |_sender, args| {
                if let Some(args) = args {
                    unsafe { handle_web_message(hwnd, &args) };
                }
                Ok(())
            })),
            &mut msg_token,
        )
        .map_err(|e| format!("add_WebMessageReceived failed: {e}"))?;

    let mut key_token = EventRegistrationToken::default();
    controller
        .add_AcceleratorKeyPressed(
            &AcceleratorKeyPressedEventHandler::create(Box::new(|_sender, args| {
                if let Some(args) = args {
                    unsafe { handle_accelerator(&args) };
                }
                Ok(())
            })),
            &mut key_token,
        )
        .map_err(|e| format!("add_AcceleratorKeyPressed failed: {e}"))?;

    let mut nav_token = EventRegistrationToken::default();
    webview
        .add_NavigationCompleted(
            &NavigationCompletedEventHandler::create(Box::new(move |_sender, args| {
                let mut ok = BOOL(0);
                let mut status = COREWEBVIEW2_WEB_ERROR_STATUS::default();
                if let Some(args) = args {
                    unsafe {
                        let _ = args.IsSuccess(&mut ok);
                        let _ = args.WebErrorStatus(&mut status);
                    }
                }
                let is_success = ok.as_bool();
                crate::log(&format!(
                    "[topbar] navigation completed: success={is_success} status={}",
                    status.0
                ));
                if !is_success {
                    report_webview_error(
                        hwnd,
                        &format!("navigation failed: success=false status={}", status.0),
                    );
                }
                Ok(())
            })),
            &mut nav_token,
        )
        .map_err(|e| format!("add_NavigationCompleted failed: {e}"))?;

    map_icon_virtual_host(&webview, "topbar");
    let target = resolve_topbar_target()?;
    let url = match &target {
        TopbarTarget::DistDir(dir) => {
            let webview3: ICoreWebView2_3 = webview
                .cast()
                .map_err(|e| format!("cast ICoreWebView2_3 failed: {e}"))?;
            let host_w = crate::wide(VIRTUAL_HOST_NAME);
            let dir_w = crate::wide(dir);
            webview3
                .SetVirtualHostNameToFolderMapping(
                    PCWSTR(host_w.as_ptr()),
                    PCWSTR(dir_w.as_ptr()),
                    COREWEBVIEW2_HOST_RESOURCE_ACCESS_KIND_ALLOW,
                )
                .map_err(|e| format!("SetVirtualHostNameToFolderMapping failed: {e}"))?;
            crate::log(&format!(
                "[topbar] virtual host mapped: https://{VIRTUAL_HOST_NAME}/ -> {dir}"
            ));
            format!("https://{VIRTUAL_HOST_NAME}/index.html")
        }
        TopbarTarget::DevUrl(u) => {
            crate::log(&format!("[topbar] using dev server url: {u}"));
            u.clone()
        }
    };

    crate::log(&format!("[topbar] navigate {url}"));
    let url_w = crate::wide(&url);
    webview
        .Navigate(PCWSTR(url_w.as_ptr()))
        .map_err(|e| format!("Navigate({url}) failed: {e}"))?;

    READY.store(true, Ordering::Release);
    apply_default_capsule_rgn(hwnd);
    if IsWindowVisible(hwnd).as_bool() {
        focus_child(hwnd);
    }
    crate::log("[topbar] webview ready");
    Ok(())
}

unsafe fn client_bounds(hwnd: HWND) -> RECT {
    let mut rc = RECT::default();
    let _ = GetClientRect(hwnd, &mut rc);
    rc
}

unsafe fn handle_web_message(hwnd: HWND, args: &ICoreWebView2WebMessageReceivedEventArgs) {
    let mut raw = PWSTR(std::ptr::null_mut());
    if let Err(e) = args.WebMessageAsJson(&mut raw) {
        crate::log(&format!("[topbar] WebMessageAsJson failed: {e}"));
        return;
    }
    let text = take_pwstr(raw);
    match parse_host_message(&text) {
        Ok(HostMsg::WebSearch { query }) => crate::execute_search(hwnd, &query),
        Ok(HostMsg::LaunchApp { id, path }) => {
            if !crate::shell_open(hwnd, &path) {
                crate::log(&format!("[topbar] launch_app failed id={id} path={path}"));
            }
        }
        Ok(HostMsg::HitRegions { dpr, regions }) => apply_hit_regions(hwnd, dpr, &regions),
        Ok(HostMsg::Mounted { component }) => {
            crate::log(&format!("[topbar] frontend mounted: component={component}"));
            crate::push_saved_widgets_layout("topbar");
            crate::push_topbar_apps();
            crate::push_topbar_meta();
            crate::schedule_background_suspend_if_hidden();
        }
        Ok(HostMsg::NavigateHome) => {
            crate::navigate_home_from_topbar();
        }
        Ok(HostMsg::DismissOtherPopovers) => {
            crate::dismiss_popovers_on("pinned");
        }
        Ok(HostMsg::PrefsChange {
            theme,
            resolved_theme,
            locale,
            resolved_locale,
        }) => {
            crate::apply_prefs_from_webview(
                "topbar",
                &theme,
                &resolved_theme,
                &locale,
                &resolved_locale,
            );
        }
        Ok(HostMsg::WidgetRaw { raw_json, kind }) => {
            let label = match kind {
                WidgetRawKind::Sync => "sync",
                WidgetRawKind::Drag => "drag",
            };
            crate::relay_widget_message("topbar", label, &raw_json);
        }
        Ok(HostMsg::WidgetAction {
            action,
            text,
            command,
            session_id,
            value,
        }) => {
            crate::handle_widget_action(
                hwnd,
                &action,
                text.as_deref(),
                command.as_deref(),
                session_id.as_deref(),
                value,
            );
        }
        Err(reason) => crate::log(&format!("[topbar] ignore web message ({reason}): {text}")),
    }
}

unsafe fn handle_accelerator(_args: &ICoreWebView2AcceleratorKeyPressedEventArgs) {}

fn apply_hit_regions(hwnd: HWND, dpr: Option<f64>, regions: &[CssRect]) {
    let fallback = unsafe {
        let dpi = GetDpiForWindow(hwnd).max(96) as f64;
        (dpi / 96.0) * current_zoom()
    };
    let dpr = effective_dpr(dpr, fallback);
    let phys: Vec<PhysRect> = regions.iter().copied().map(|r| scale_region(r, dpr)).collect();
    let changed = WV.with(|cell| {
        if let Some(host) = cell.borrow_mut().as_mut() {
            let changed = !host.has_regions || host.regions != phys;
            if changed {
                host.regions = phys.clone();
            }
            host.has_regions = true;
            Some((changed, host.regions.len()))
        } else {
            crate::log("[topbar] hit_regions ignored: webview not stored");
            None
        }
    });
    if let Some((true, count)) = changed {
        let summary = regions
            .iter()
            .map(|r| format!("({:.1},{:.1},{:.1}x{:.1})", r.x, r.y, r.w, r.h))
            .collect::<Vec<_>>()
            .join(", ");
        crate::log(&format!(
            "[topbar] hit_regions updated: count={count} dpr={dpr:.2} css=[{summary}]"
        ));
        unsafe {
            apply_window_rgn(hwnd, &phys, dpr);
        }
    }
}

unsafe fn apply_default_capsule_rgn(hwnd: HWND) {
    let rc = client_bounds(hwnd);
    let cw = rc.right - rc.left;
    let ch = rc.bottom - rc.top;
    if cw <= 0 || ch <= 0 {
        return;
    }
    let dpr = ((GetDpiForWindow(hwnd).max(96) as f64) / 96.0) * current_zoom();
    let bottom = (((TOPBAR_CAPSULE_PAD_TOP + TOPBAR_CAPSULE_H + 10.0) as f64) * dpr)
        .round()
        .clamp(1.0, ch as f64) as i32;
    let ellipse = (44.0 * dpr).round() as i32;
    let rgn = CreateRoundRectRgn(0, 0, cw, bottom, ellipse, ellipse);
    if rgn.0.is_null() {
        return;
    }
    if SetWindowRgn(hwnd, rgn, true) == 0 {
        let _ = DeleteObject(rgn);
        crate::log("[topbar][ERROR] SetWindowRgn default capsule failed");
    }
}

unsafe fn apply_window_rgn(hwnd: HWND, phys: &[PhysRect], dpr: f64) {
    let rc = client_bounds(hwnd);
    let cw = rc.right - rc.left;
    let ch = rc.bottom - rc.top;
    if cw <= 0 || ch <= 0 {
        return;
    }
    if phys.is_empty() {
        apply_default_capsule_rgn(hwnd);
        return;
    }
    let mut combined: Option<HRGN> = None;
    for (idx, r) in phys.iter().enumerate() {
        if r.w <= 0 || r.h <= 0 {
            continue;
        }
        // 第 0 个区域是顶部胶囊本体：下外扩严格限制为 10px（< WINDOW_GAP=14px），防止遮挡下方主面板顶排标签/应用。
        let (pad_x, pad_top, pad_bottom, ellipse) = if idx == 0 {
            (
                (14.0 * dpr).round() as i32,
                (12.0 * dpr).round() as i32,
                (10.0 * dpr).round() as i32,
                (44.0 * dpr).round() as i32,
            )
        } else {
            (
                (22.0 * dpr).round() as i32,
                (10.0 * dpr).round() as i32,
                (22.0 * dpr).round() as i32,
                (36.0 * dpr).round() as i32,
            )
        };
        let x1 = (r.x - pad_x).clamp(0, cw);
        let y1 = (r.y - pad_top).clamp(0, ch);
        let x2 = (r.x + r.w + pad_x).clamp(0, cw);
        let y2 = (r.y + r.h + pad_bottom).clamp(0, ch);
        if x2 <= x1 || y2 <= y1 {
            continue;
        }
        let rgn = CreateRoundRectRgn(x1, y1, x2, y2, ellipse, ellipse);
        if rgn.0.is_null() {
            continue;
        }
        if let Some(c) = combined {
            let _ = CombineRgn(c, c, rgn, RGN_OR);
            let _ = DeleteObject(rgn);
        } else {
            combined = Some(rgn);
        }
    }
    if let Some(c) = combined {
        if SetWindowRgn(hwnd, c, true) == 0 {
            let _ = DeleteObject(c);
            crate::log("[topbar][ERROR] SetWindowRgn failed");
        } else {
            crate::log(&format!(
                "[topbar] SetWindowRgn applied: count={} bounds_client={}x{}",
                phys.len(),
                cw,
                ch
            ));
        }
    } else {
        apply_default_capsule_rgn(hwnd);
    }
}

fn effective_dpr(reported: Option<f64>, fallback: f64) -> f64 {
    match reported {
        Some(v) if v > 0.0 => v,
        _ => fallback,
    }
}

fn scale_region(r: CssRect, dpr: f64) -> PhysRect {
    PhysRect {
        x: (r.x * dpr).round() as i32,
        y: (r.y * dpr).round() as i32,
        w: (r.w * dpr).round() as i32,
        h: (r.h * dpr).round() as i32,
    }
}

unsafe fn client_point_hits(host: HWND, x: i32, y: i32) -> bool {
    let custom = WV.with(|cell| {
        let guard = cell.borrow();
        guard.as_ref().filter(|h| h.has_regions).map(|h| {
            h.regions.iter().any(|r| {
                r.w > 0 && r.h > 0 && x >= r.x && y >= r.y && x < r.x + r.w && y < r.y + r.h
            })
        })
    });
    if let Some(hit) = custom {
        return hit;
    }
    default_capsule_hit(host, x, y)
}

unsafe fn default_capsule_hit(host: HWND, x: i32, y: i32) -> bool {
    let mut rc = RECT::default();
    if GetClientRect(host, &mut rc).is_err() {
        return true;
    }
    let dpi = GetDpiForWindow(host).max(96) as f32;
    let top = (TOPBAR_CAPSULE_PAD_TOP * dpi / 96.0).round() as i32;
    let bottom = ((TOPBAR_CAPSULE_PAD_TOP + TOPBAR_CAPSULE_H) * dpi / 96.0).round() as i32;
    let width = rc.right - rc.left;
    x >= 0 && x < width && y >= top && y <= bottom
}

fn unpack_screen(lparam: LPARAM) -> (i32, i32) {
    let x = (lparam.0 as u32 & 0xFFFF) as u16 as i16 as i32;
    let y = ((lparam.0 as u32 >> 16) & 0xFFFF) as u16 as i16 as i32;
    (x, y)
}

pub(crate) fn ensure_user_data_dir() -> Result<String, String> {
    let local = std::env::var("LOCALAPPDATA")
        .map_err(|e| format!("LOCALAPPDATA env missing: {e}"))?;
    let path = PathBuf::from(local).join("Kite").join("WebView2");
    std::fs::create_dir_all(&path)
        .map_err(|e| format!("create WebView2 user data {:?} failed: {e}", path))?;
    Ok(path.to_string_lossy().into_owned())
}

fn strip_verbatim_prefix(p: &Path) -> String {
    let s = p.to_string_lossy();
    if let Some(rest) = s.strip_prefix(r"\\?\") {
        rest.to_string()
    } else {
        s.into_owned()
    }
}

fn materialize_embedded_ui() -> Result<String, String> {
    static CACHE: OnceLock<Result<String, String>> = OnceLock::new();
    CACHE
        .get_or_init(|| {
            let local = std::env::var("LOCALAPPDATA")
                .map_err(|e| format!("LOCALAPPDATA env missing: {e}"))?;
            let cache_root = PathBuf::from(local).join("Kite").join("ui-cache");
            let target_dir = cache_root.join(embedded_ui::EMBEDDED_UI_HASH);
            let ready_flag = target_dir.join(".ready");
            let index_file = target_dir.join("index.html");

            if !(ready_flag.is_file() && index_file.is_file()) {
                std::fs::create_dir_all(&target_dir).map_err(|e| {
                    format!("create embedded ui dir {:?} failed: {e}", target_dir)
                })?;
                for (rel, bytes) in embedded_ui::EMBEDDED_UI_FILES {
                    let out_path = target_dir.join(rel);
                    if let Some(parent) = out_path.parent() {
                        std::fs::create_dir_all(parent).map_err(|e| {
                            format!("create embedded ui subdir {:?} failed: {e}", parent)
                        })?;
                    }
                    std::fs::write(&out_path, bytes).map_err(|e| {
                        format!("write embedded ui file {:?} failed: {e}", out_path)
                    })?;
                }
                std::fs::write(&ready_flag, embedded_ui::EMBEDDED_UI_HASH).map_err(|e| {
                    format!("write embedded ui ready flag {:?} failed: {e}", ready_flag)
                })?;
            }

            if let Ok(entries) = std::fs::read_dir(&cache_root) {
                for entry in entries.flatten() {
                    let path = entry.path();
                    if path.is_dir()
                        && entry.file_name().to_string_lossy() != embedded_ui::EMBEDDED_UI_HASH
                    {
                        let _ = std::fs::remove_dir_all(&path);
                    }
                }
            }

            let abs_dir = std::fs::canonicalize(&target_dir).unwrap_or(target_dir);
            Ok(strip_verbatim_prefix(&abs_dir))
        })
        .clone()
}

pub(crate) fn resolve_topbar_target() -> Result<TopbarTarget, String> {
    if let Ok(url) = std::env::var("KITE_TOPBAR_URL") {
        let url = url.trim();
        if !url.is_empty() {
            return Ok(TopbarTarget::DevUrl(url.to_string()));
        }
    }
    #[cfg(debug_assertions)]
    {
        let rel = Path::new("ui-topbar").join("dist");
        let mut dirs = Vec::new();
        if let Ok(cwd) = std::env::current_dir() {
            dirs.push(cwd);
        }
        if let Ok(exe) = std::env::current_exe() {
            if let Some(dir) = exe.parent() {
                dirs.push(dir.to_path_buf());
                if let Some(root) = dir.parent().and_then(|p| p.parent()) {
                    dirs.push(root.to_path_buf());
                }
            }
        }
        for dir in dirs {
            let dist_dir = dir.join(&rel);
            let index_file = dist_dir.join("index.html");
            if index_file.is_file() {
                let abs_dir = std::fs::canonicalize(&dist_dir).unwrap_or(dist_dir);
                return Ok(TopbarTarget::DistDir(strip_verbatim_prefix(&abs_dir)));
            }
        }
    }
    materialize_embedded_ui().map(TopbarTarget::DistDir)
}

#[derive(Debug)]
pub(crate) enum JsonVal {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Arr(Vec<JsonVal>),
    Obj(Vec<(String, JsonVal)>),
}

struct Parser<'a> {
    s: &'a [u8],
    i: usize,
}

fn parse_host_message(input: &str) -> Result<HostMsg, &'static str> {
    let val = parse_json(input).ok_or("json")?;
    let JsonVal::Obj(obj) = val else {
        return Err("not object");
    };
    let ty = match obj_get(&obj, "type") {
        Some(JsonVal::Str(s)) => s.as_str(),
        _ => return Err("missing type"),
    };
    match ty {
        "web_search" => {
            let JsonVal::Str(query) = obj_get(&obj, "query").ok_or("web_search missing query")?
            else {
                return Err("web_search missing query");
            };
            Ok(HostMsg::WebSearch {
                query: query.clone(),
            })
        }
        "launch_app" => {
            let JsonVal::Str(id) = obj_get(&obj, "id").ok_or("launch_app missing id")? else {
                return Err("launch_app missing id");
            };
            let JsonVal::Str(path) = obj_get(&obj, "path").ok_or("launch_app missing path")?
            else {
                return Err("launch_app missing path");
            };
            Ok(HostMsg::LaunchApp {
                id: id.clone(),
                path: path.clone(),
            })
        }
        "hit_regions" => {
            let dpr = match obj_get(&obj, "dpr") {
                None => None,
                Some(JsonVal::Num(n)) => Some(*n),
                _ => return Err("hit_regions bad dpr"),
            };
            let JsonVal::Arr(items) = obj_get(&obj, "regions").ok_or("hit_regions missing regions")?
            else {
                return Err("hit_regions missing regions");
            };
            let mut regions = Vec::with_capacity(items.len());
            for item in items {
                let JsonVal::Obj(region) = item else {
                    return Err("region not object");
                };
                regions.push(CssRect {
                    x: require_num(region, "x")?,
                    y: require_num(region, "y")?,
                    w: require_num(region, "w")?,
                    h: require_num(region, "h")?,
                });
            }
            Ok(HostMsg::HitRegions { dpr, regions })
        }
        "topbar_mounted" => {
            let JsonVal::Str(component) =
                obj_get(&obj, "component").ok_or("topbar_mounted missing component")?
            else {
                return Err("topbar_mounted missing component");
            };
            Ok(HostMsg::Mounted {
                component: component.clone(),
            })
        }
        "navigate_home" => Ok(HostMsg::NavigateHome),
        "dismiss_other_popovers" => Ok(HostMsg::DismissOtherPopovers),
        "prefs_change" => {
            let theme = match obj_get(&obj, "theme") {
                Some(JsonVal::Str(s)) => s.clone(),
                _ => "dark".to_string(),
            };
            let resolved_theme = match obj_get(&obj, "resolvedTheme") {
                Some(JsonVal::Str(s)) => s.clone(),
                _ => return Err("prefs_change missing resolvedTheme"),
            };
            let locale = match obj_get(&obj, "locale") {
                Some(JsonVal::Str(s)) => s.clone(),
                _ => "system".to_string(),
            };
            let resolved_locale = match obj_get(&obj, "resolvedLocale") {
                Some(JsonVal::Str(s)) => s.clone(),
                _ => return Err("prefs_change missing resolvedLocale"),
            };
            Ok(HostMsg::PrefsChange {
                theme,
                resolved_theme,
                locale,
                resolved_locale,
            })
        }
        "widget_sync" => Ok(HostMsg::WidgetRaw {
            raw_json: input.to_string(),
            kind: WidgetRawKind::Sync,
        }),
        "widget_drag" => Ok(HostMsg::WidgetRaw {
            raw_json: input.to_string(),
            kind: WidgetRawKind::Drag,
        }),
        "widget_action" => {
            let action = match obj_get(&obj, "action") {
                Some(JsonVal::Str(s)) => s.clone(),
                _ => return Err("widget_action missing action"),
            };
            let text = match obj_get(&obj, "text") {
                Some(JsonVal::Str(s)) => Some(s.clone()),
                _ => None,
            };
            let command = match obj_get(&obj, "command") {
                Some(JsonVal::Str(s)) => Some(s.clone()),
                _ => None,
            };
            let session_id = match obj_get(&obj, "sessionId") {
                Some(JsonVal::Str(s)) => Some(s.clone()),
                _ => None,
            };
            let value = match obj_get(&obj, "value") {
                Some(JsonVal::Num(n)) => Some(*n),
                _ => None,
            };
            Ok(HostMsg::WidgetAction {
                action,
                text,
                command,
                session_id,
                value,
            })
        }
        _ => Err("unknown type"),
    }
}

fn require_num(obj: &[(String, JsonVal)], key: &str) -> Result<f64, &'static str> {
    match obj_get(obj, key) {
        Some(JsonVal::Num(n)) => Ok(*n),
        _ => Err("region field"),
    }
}

pub(crate) fn obj_get<'a>(obj: &'a [(String, JsonVal)], key: &str) -> Option<&'a JsonVal> {
    obj.iter().find(|(k, _)| k == key).map(|(_, v)| v)
}

pub(crate) fn parse_json(input: &str) -> Option<JsonVal> {
    let mut p = Parser {
        s: input.as_bytes(),
        i: 0,
    };
    let val = p.parse_value(0)?;
    p.skip_ws();
    if p.i != p.s.len() {
        return None;
    }
    Some(val)
}

impl Parser<'_> {
    fn parse_value(&mut self, depth: usize) -> Option<JsonVal> {
        if depth > 8 {
            return None;
        }
        self.skip_ws();
        match self.peek()? {
            b'"' => Some(JsonVal::Str(self.parse_string()?)),
            b'{' => Some(JsonVal::Obj(self.parse_object(depth)?)),
            b'[' => Some(JsonVal::Arr(self.parse_array(depth)?)),
            b't' if self.eat_lit(b"true") => Some(JsonVal::Bool(true)),
            b'f' if self.eat_lit(b"false") => Some(JsonVal::Bool(false)),
            b'n' if self.eat_lit(b"null") => Some(JsonVal::Null),
            b'-' | b'0'..=b'9' => Some(JsonVal::Num(self.parse_number()?)),
            _ => None,
        }
    }

    fn parse_object(&mut self, depth: usize) -> Option<Vec<(String, JsonVal)>> {
        if self.peek() != Some(b'{') {
            return None;
        }
        self.i += 1;
        self.skip_ws();
        let mut items = Vec::new();
        if self.peek() == Some(b'}') {
            self.i += 1;
            return Some(items);
        }
        loop {
            let key = self.parse_string()?;
            self.skip_ws();
            if self.peek() != Some(b':') {
                return None;
            }
            self.i += 1;
            let val = self.parse_value(depth + 1)?;
            items.push((key, val));
            self.skip_ws();
            match self.peek()? {
                b',' => {
                    self.i += 1;
                    self.skip_ws();
                    if self.peek() == Some(b'}') {
                        self.i += 1;
                        return Some(items);
                    }
                }
                b'}' => {
                    self.i += 1;
                    return Some(items);
                }
                _ => return None,
            }
        }
    }

    fn parse_array(&mut self, depth: usize) -> Option<Vec<JsonVal>> {
        if self.peek() != Some(b'[') {
            return None;
        }
        self.i += 1;
        self.skip_ws();
        let mut items = Vec::new();
        if self.peek() == Some(b']') {
            self.i += 1;
            return Some(items);
        }
        loop {
            items.push(self.parse_value(depth + 1)?);
            self.skip_ws();
            match self.peek()? {
                b',' => {
                    self.i += 1;
                    self.skip_ws();
                    if self.peek() == Some(b']') {
                        self.i += 1;
                        return Some(items);
                    }
                }
                b']' => {
                    self.i += 1;
                    return Some(items);
                }
                _ => return None,
            }
        }
    }

    fn parse_string(&mut self) -> Option<String> {
        self.skip_ws();
        if self.peek() != Some(b'"') {
            return None;
        }
        self.i += 1;
        let mut out = String::new();
        while self.i < self.s.len() {
            let c = self.s[self.i];
            if c == b'"' {
                self.i += 1;
                return Some(out);
            }
            if c == b'\\' {
                self.i += 1;
                let e = *self.s.get(self.i)?;
                self.i += 1;
                match e {
                    b'"' => out.push('"'),
                    b'\\' => out.push('\\'),
                    b'/' => out.push('/'),
                    b'b' => out.push('\u{0008}'),
                    b'f' => out.push('\u{000c}'),
                    b'n' => out.push('\n'),
                    b'r' => out.push('\r'),
                    b't' => out.push('\t'),
                    b'u' => {
                        let cp = self.read_hex4()?;
                        out.push(char::from_u32(cp).unwrap_or('\u{FFFD}'));
                    }
                    _ => return None,
                }
            } else if c < 0x80 {
                out.push(c as char);
                self.i += 1;
            } else {
                let rest = std::str::from_utf8(&self.s[self.i..]).ok()?;
                let ch = rest.chars().next()?;
                out.push(ch);
                self.i += ch.len_utf8();
            }
        }
        None
    }

    fn parse_number(&mut self) -> Option<f64> {
        self.skip_ws();
        let start = self.i;
        if self.peek() == Some(b'-') {
            self.i += 1;
        }
        if self.peek() == Some(b'0') {
            self.i += 1;
        } else if self.peek().is_some_and(|c| c.is_ascii_digit()) {
            while self.peek().is_some_and(|c| c.is_ascii_digit()) {
                self.i += 1;
            }
        } else {
            return None;
        }
        if self.peek() == Some(b'.') {
            self.i += 1;
            if !self.peek().is_some_and(|c| c.is_ascii_digit()) {
                return None;
            }
            while self.peek().is_some_and(|c| c.is_ascii_digit()) {
                self.i += 1;
            }
        }
        if matches!(self.peek(), Some(b'e') | Some(b'E')) {
            self.i += 1;
            if matches!(self.peek(), Some(b'+') | Some(b'-')) {
                self.i += 1;
            }
            if !self.peek().is_some_and(|c| c.is_ascii_digit()) {
                return None;
            }
            while self.peek().is_some_and(|c| c.is_ascii_digit()) {
                self.i += 1;
            }
        }
        let text = std::str::from_utf8(&self.s[start..self.i]).ok()?;
        text.parse().ok()
    }

    fn read_hex4(&mut self) -> Option<u32> {
        if self.i + 4 > self.s.len() {
            return None;
        }
        let hex = std::str::from_utf8(&self.s[self.i..self.i + 4]).ok()?;
        let v = u32::from_str_radix(hex, 16).ok()?;
        self.i += 4;
        Some(v)
    }

    fn eat_lit(&mut self, lit: &[u8]) -> bool {
        if self.s[self.i..].starts_with(lit) {
            self.i += lit.len();
            true
        } else {
            false
        }
    }

    fn skip_ws(&mut self) {
        while self.i < self.s.len() && self.s[self.i].is_ascii_whitespace() {
            self.i += 1;
        }
    }

    fn peek(&self) -> Option<u8> {
        self.s.get(self.i).copied()
    }
}

#[cfg(test)]
mod tests {
    use super::{effective_dpr, parse_host_message, scale_region, CssRect, HostMsg};

    #[test]
    fn parses_three_messages_with_whitespace() {
        let search = parse_host_message(" { \"type\" : \"web_search\" , \"query\" : \"风筝 \\\"rust\\\"\" } ")
            .unwrap();
        assert_eq!(
            search,
            HostMsg::WebSearch {
                query: "风筝 \"rust\"".to_string(),
            }
        );

        let launch = parse_host_message(
            r#"{"type":"launch_app","id":"kite","path":"C:\\Apps\\kite.exe"}"#,
        )
        .unwrap();
        assert_eq!(
            launch,
            HostMsg::LaunchApp {
                id: "kite".to_string(),
                path: "C:\\Apps\\kite.exe".to_string(),
            }
        );

        let hits = parse_host_message(
            r#"{ "type": "hit_regions", "dpr": 1.25, "regions": [ { "x": 0, "y": 20, "w": 760, "h": 68 } ] }"#,
        )
        .unwrap();
        assert_eq!(
            hits,
            HostMsg::HitRegions {
                dpr: Some(1.25),
                regions: vec![CssRect {
                    x: 0.0,
                    y: 20.0,
                    w: 760.0,
                    h: 68.0,
                }],
            }
        );
    }

    #[test]
    fn ignores_incomplete_messages() {
        assert!(parse_host_message(r#"{"type":"web_search"}"#).is_err());
        assert!(parse_host_message(r#"{"type":"launch_app","id":"kite"}"#).is_err());
        assert!(parse_host_message(r#"{"query":"kite"}"#).is_err());
        assert!(parse_host_message(r#"{"type":"nope"}"#).is_err());
        assert!(parse_host_message("[]").is_err());
    }

    #[test]
    fn dpr_fallback_and_scale() {
        assert_eq!(effective_dpr(None, 1.5), 1.5);
        assert_eq!(effective_dpr(Some(0.0), 1.5), 1.5);
        assert_eq!(effective_dpr(Some(-1.0), 1.5), 1.5);
        assert_eq!(effective_dpr(Some(1.25), 1.5), 1.25);
        let scaled = scale_region(
            CssRect {
                x: 0.0,
                y: 20.0,
                w: 760.0,
                h: 68.0,
            },
            1.25,
        );
        assert_eq!((scaled.x, scaled.y, scaled.w, scaled.h), (0, 25, 950, 85));
        let omitted = parse_host_message(
            r#"{"type":"hit_regions","regions":[{"x":1,"y":2,"w":3,"h":4}]}"#,
        )
        .unwrap();
        assert_eq!(
            omitted,
            HostMsg::HitRegions {
                dpr: None,
                regions: vec![CssRect {
                    x: 1.0,
                    y: 2.0,
                    w: 3.0,
                    h: 4.0,
                }],
            }
        );

        let mounted = parse_host_message(
            r#"{"type":"topbar_mounted","component":"TopCapsuleBar"}"#,
        )
        .unwrap();
        assert_eq!(
            mounted,
            HostMsg::Mounted {
                component: "TopCapsuleBar".to_string(),
            }
        );

        assert_eq!(
            parse_host_message(r#"{"type":"navigate_home"}"#).unwrap(),
            HostMsg::NavigateHome
        );
        assert_eq!(
            parse_host_message(
                r#"{"type":"prefs_change","theme":"system","resolvedTheme":"light","locale":"system","resolvedLocale":"en"}"#
            )
            .unwrap(),
            HostMsg::PrefsChange {
                theme: "system".to_string(),
                resolved_theme: "light".to_string(),
                locale: "system".to_string(),
                resolved_locale: "en".to_string(),
            }
        );
    }
}
