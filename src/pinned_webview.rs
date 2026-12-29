//! 主面板右侧「固定分区」区域的 WebView2 绘制与交互层。
//!
//! 挂载于 `hwnd_panel` 右侧逻辑矩形 `(338, 18, 704, 560)`，背景透明，
//! 负责 3 列瀑布流分组展示、编辑模式以及与前端之间的 JSON 消息桥接。

use std::cell::RefCell;
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};

use webview2_com::Microsoft::Web::WebView2::Win32::{
    ICoreWebView2, ICoreWebView2_3, ICoreWebView2Controller, ICoreWebView2Controller2,
    ICoreWebView2WebMessageReceivedEventArgs, COREWEBVIEW2_COLOR,
    COREWEBVIEW2_HOST_RESOURCE_ACCESS_KIND_ALLOW, COREWEBVIEW2_WEB_ERROR_STATUS,
};
use webview2_com::{
    take_pwstr, CreateCoreWebView2ControllerCompletedHandler, NavigationCompletedEventHandler,
    TrySuspendCompletedHandler, WebMessageReceivedEventHandler,
};
use windows::core::{Interface, PCWSTR, PWSTR};
use windows::Win32::Foundation::{BOOL, HWND, RECT};
use windows::Win32::System::WinRT::EventRegistrationToken;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::GetClientRect;

use crate::model::{AppEntry, AppState, GroupIconKind, PinLayoutApp, PinLayoutGroup};
use crate::topbar_webview::{
    apply_memory_level, disable_user_zoom, map_icon_virtual_host, obj_get, parse_json,
    resolve_topbar_target, with_shared_environment, JsonVal, TopbarTarget, VIRTUAL_HOST_NAME,
};

pub const PINNED_X: f32 = 12.0;
pub const PINNED_Y: f32 = 12.0;
pub const PINNED_W: f32 = 716.0;
pub const PINNED_H: f32 = 568.0;

static READY: AtomicBool = AtomicBool::new(false);
static STARTED: AtomicBool = AtomicBool::new(false);
static SUSPENDED: AtomicBool = AtomicBool::new(false);
static CURRENT_ZOOM_BITS: std::sync::atomic::AtomicU64 =
    std::sync::atomic::AtomicU64::new(1.0_f64.to_bits());

pub fn set_zoom_factor(zoom: f64) {
    let z = zoom.clamp(0.85, 1.5);
    CURRENT_ZOOM_BITS.store(z.to_bits(), Ordering::Release);
    let controller =
        PINNED_WV.with(|cell| cell.borrow().as_ref().map(|h| h.controller.clone()));
    let Some(controller) = controller else {
        return;
    };
    unsafe {
        if let Err(e) = controller.SetZoomFactor(z) {
            crate::log(&format!("[pinned] SetZoomFactor({z:.2}) failed: {e}"));
        }
    }
}

fn current_zoom() -> f64 {
    f64::from_bits(CURRENT_ZOOM_BITS.load(Ordering::Acquire)).clamp(0.85, 1.5)
}

thread_local! {
    static PINNED_WV: RefCell<Option<PinnedHost>> = const { RefCell::new(None) };
}

struct PinnedHost {
    controller: ICoreWebView2Controller,
    webview: ICoreWebView2,
}

impl Drop for PinnedHost {
    fn drop(&mut self) {
        unsafe {
            let _ = self.controller.Close();
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PinnedAppDto {
    pub id: String,
    pub name: String,
    pub path: String,
    pub icon_url: Option<String>,
    pub meta: Option<AllAppMeta>,
}

/// 「全部应用」列表需要的附加信息；只有开始菜单扫描到的快捷方式才带。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AllAppMeta {
    pub section: char,
    pub sort_key: String,
    pub recent: bool,
    pub system: bool,
    pub pinned: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppGroupDto {
    pub id: String,
    pub name: String,
    pub icon: String,
    pub apps: Vec<PinnedAppDto>,
}

#[derive(Debug, PartialEq)]
enum PinnedMsg {
    Ready,
    LaunchApp { id: String, path: String, admin: bool },
    LaunchApps { paths: Vec<String>, admin: bool },
    SaveLayout { groups: Vec<AppGroupDto> },
    UnpinApps { ids: Vec<String> },
    PinApps { apps: Vec<PinnedAppDto> },
    OpenLocation { path: String },
    SwitchTab { tab: String },
    RescanApps,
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
    WidgetDockBounds {
        has_left: bool,
        has_right: bool,
    },
    PowerAction {
        action: String,
    },
    DismissOtherPopovers,
}

#[derive(Debug, PartialEq, Eq)]
enum WidgetRawKind {
    Sync,
    Drag,
}

pub fn is_ready() -> bool {
    READY.load(Ordering::Acquire)
}

pub fn is_suspended() -> bool {
    SUSPENDED.load(Ordering::Acquire)
}

/// 在主面板 `hwnd_panel` 上异步挂载固定分区 WebView2 子视图（复用顶栏共享环境）。
pub unsafe fn attach(hwnd_panel: HWND) {
    if STARTED.swap(true, Ordering::AcqRel) {
        return;
    }
    crate::log(&format!(
        "[pinned] attach start hwnd={:#x}",
        hwnd_panel.0 as usize
    ));
    with_shared_environment(move |env_res| {
        let environment = match env_res {
            Ok(env) => env,
            Err(err) => {
                crate::log(&format!("[pinned][ERROR] {err}"));
                return;
            }
        };
        let ctrl_handler = CreateCoreWebView2ControllerCompletedHandler::create(Box::new(
            move |hr, controller| {
                if let Err(e) = hr {
                    crate::log(&format!("[pinned][ERROR] WebView2 controller failed: {e}"));
                    return Ok(());
                }
                let Some(controller) = controller else {
                    crate::log("[pinned][ERROR] WebView2 controller missing");
                    return Ok(());
                };
                crate::log("[pinned] WebView2 controller created");
                if let Err(detail) = unsafe { finish_controller(hwnd_panel, &controller) } {
                    let host = PINNED_WV.with(|cell| cell.borrow_mut().take());
                    READY.store(false, Ordering::Release);
                    if host.is_none() {
                        let _ = unsafe { controller.Close() };
                    }
                    crate::log(&format!("[pinned][ERROR] {detail}"));
                }
                Ok(())
            },
        ));
        if let Err(e) =
            unsafe { environment.CreateCoreWebView2Controller(hwnd_panel, &ctrl_handler) }
        {
            crate::log(&format!(
                "[pinned][ERROR] CreateCoreWebView2Controller failed: {e}"
            ));
        }
    });
}

pub unsafe fn resize_to_panel(hwnd_panel: HWND, dpi: f32) {
    let controller =
        PINNED_WV.with(|cell| cell.borrow().as_ref().map(|h| h.controller.clone()));
    let Some(controller) = controller else {
        return;
    };
    let bounds = pinned_bounds(hwnd_panel, dpi);
    if let Err(e) = controller.SetBounds(bounds) {
        crate::log(&format!("[pinned] SetBounds failed: {e}"));
    }
}

unsafe fn resume_webview_if_needed(webview: &ICoreWebView2) {
    if SUSPENDED.swap(false, Ordering::AcqRel) {
        if let Ok(wv3) = webview.cast::<ICoreWebView2_3>() {
            if let Err(e) = wv3.Resume() {
                crate::log(&format!("[pinned] Resume failed: {e}"));
            } else {
                crate::log("[pinned] resumed from suspend");
            }
        }
    }
}

pub unsafe fn set_visible(visible: bool) {
    let info = PINNED_WV.with(|cell| {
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
        crate::log(&format!("[pinned] SetIsVisible({visible}) failed: {e}"));
    }
}

pub unsafe fn resume_for_foreground(visible: bool) {
    let info = PINNED_WV.with(|cell| {
        cell.borrow()
            .as_ref()
            .map(|h| (h.controller.clone(), h.webview.clone()))
    });
    let Some((controller, webview)) = info else {
        return;
    };
    resume_webview_if_needed(&webview);
    apply_memory_level(&webview, false, "pinned");
    let _ = controller.SetIsVisible(visible);
}

pub unsafe fn enter_background_low_mem() {
    let info = PINNED_WV.with(|cell| {
        cell.borrow()
            .as_ref()
            .map(|h| (h.controller.clone(), h.webview.clone()))
    });
    let Some((controller, webview)) = info else {
        return;
    };
    let _ = controller.SetIsVisible(false);
    apply_memory_level(&webview, true, "pinned");
}

pub unsafe fn suspend_for_background() {
    if !is_ready() || SUSPENDED.load(Ordering::Acquire) || crate::is_panel_visible() {
        return;
    }
    let info = PINNED_WV.with(|cell| {
        cell.borrow()
            .as_ref()
            .map(|h| (h.controller.clone(), h.webview.clone()))
    });
    let Some((controller, webview)) = info else {
        return;
    };
    let _ = controller.SetIsVisible(false);
    apply_memory_level(&webview, true, "pinned");
    let Ok(wv3) = webview.cast::<ICoreWebView2_3>() else {
        return;
    };
    let wv_clone = webview.clone();
    let handler = TrySuspendCompletedHandler::create(Box::new(move |hr, is_successful| {
        if hr.is_ok() && is_successful {
            if crate::is_panel_visible() {
                let _ = unsafe { wv_clone.cast::<ICoreWebView2_3>().and_then(|w| w.Resume()) };
                SUSPENDED.store(false, Ordering::Release);
            } else {
                SUSPENDED.store(true, Ordering::Release);
                crate::log("[pinned] TrySuspend succeeded");
            }
        } else {
            crate::log(&format!(
                "[pinned] TrySuspend skipped/failed hr={hr:?} ok={is_successful}"
            ));
        }
        Ok(())
    }));
    if let Err(e) = wv3.TrySuspend(&handler) {
        crate::log(&format!("[pinned] TrySuspend call failed: {e}"));
    }
}

pub fn push_raw_json(json: &str) {
    if !is_ready() {
        return;
    }
    let webview = PINNED_WV.with(|cell| cell.borrow().as_ref().map(|h| h.webview.clone()));
    let Some(webview) = webview else {
        return;
    };
    let json_w = crate::wide(json);
    unsafe {
        if let Err(e) = webview.PostWebMessageAsJson(PCWSTR(json_w.as_ptr())) {
            crate::log(&format!("[pinned] push_raw_json failed: {e}"));
        }
    }
}

pub fn push_prefs(theme: &str, resolved_theme: &str, locale: &str, resolved_locale: &str) {
    if !is_ready() {
        return;
    }
    let webview = PINNED_WV.with(|cell| cell.borrow().as_ref().map(|h| h.webview.clone()));
    let Some(webview) = webview else {
        return;
    };
    let mut json = String::from(r#"{"type":"sync_prefs","theme":"#);
    write_json_str(&mut json, theme);
    json.push_str(r#","resolvedTheme":"#);
    write_json_str(&mut json, resolved_theme);
    json.push_str(r#","locale":"#);
    write_json_str(&mut json, locale);
    json.push_str(r#","resolvedLocale":"#);
    write_json_str(&mut json, resolved_locale);
    json.push('}');
    let json_w = crate::wide(&json);
    unsafe {
        if let Err(e) = webview.PostWebMessageAsJson(PCWSTR(json_w.as_ptr())) {
            crate::log(&format!("[pinned] push_prefs failed: {e}"));
        }
    }
}

pub fn push_navigate_home() {
    if !is_ready() {
        return;
    }
    let webview = PINNED_WV.with(|cell| cell.borrow().as_ref().map(|h| h.webview.clone()));
    let Some(webview) = webview else {
        return;
    };
    let json_w = crate::wide(r#"{"type":"navigate_home"}"#);
    unsafe {
        if let Err(e) = webview.PostWebMessageAsJson(PCWSTR(json_w.as_ptr())) {
            crate::log(&format!("[pinned] push_navigate_home failed: {e}"));
        }
    }
}

pub unsafe fn push_init_data(state: &AppState) {
    if !is_ready() {
        return;
    }
    let webview = PINNED_WV.with(|cell| cell.borrow().as_ref().map(|h| h.webview.clone()));
    let Some(webview) = webview else {
        return;
    };
    let (groups, loose, all_apps) = build_init_payload(state);
    let mut json = serialize_init_pinned_data(&groups, &loose, &all_apps);
    json.pop();
    json.push_str(&format!(r#","appsReady":{}}}"#, state.apps_ready));
    let json_w = crate::wide(&json);
    match webview.PostWebMessageAsJson(PCWSTR(json_w.as_ptr())) {
        Ok(()) => {
            crate::log(&format!(
                "[pinned] pushed init_pinned_data: groups={} loose={} all_apps={}",
                groups.len(),
                loose.len(),
                all_apps.len()
            ));
        }
        Err(e) => {
            crate::log(&format!("[pinned][ERROR] PostWebMessageAsJson failed: {e}"));
        }
    }
}

unsafe fn finish_controller(
    hwnd_panel: HWND,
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
    disable_user_zoom(&settings, "pinned");

    let initial_zoom = current_zoom();
    let _ = controller.SetZoomFactor(initial_zoom);
    let dpi = GetDpiForWindow(hwnd_panel).max(96) as f32;
    let bounds = pinned_bounds(hwnd_panel, dpi * initial_zoom as f32);
    controller
        .SetBounds(bounds)
        .map_err(|e| format!("SetBounds failed: {e}"))?;
    let initial_visible = crate::is_pinned_tab_active();
    controller
        .SetIsVisible(initial_visible)
        .map_err(|e| format!("SetIsVisible failed: {e}"))?;
    crate::log(&format!(
        "[pinned] controller configured: bg=(0,0,0,0) bounds=({},{},{},{}) visible={initial_visible}",
        bounds.left, bounds.top, bounds.right, bounds.bottom
    ));

    PINNED_WV.with(|cell| {
        *cell.borrow_mut() = Some(PinnedHost {
            controller: controller.clone(),
            webview: webview.clone(),
        });
    });

    let mut msg_token = EventRegistrationToken::default();
    webview
        .add_WebMessageReceived(
            &WebMessageReceivedEventHandler::create(Box::new(move |_sender, args| {
                if let Some(args) = args {
                    unsafe { handle_web_message(hwnd_panel, &args) };
                }
                Ok(())
            })),
            &mut msg_token,
        )
        .map_err(|e| format!("add_WebMessageReceived failed: {e}"))?;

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
                    "[pinned] navigation completed: success={is_success} status={}",
                    status.0
                ));
                Ok(())
            })),
            &mut nav_token,
        )
        .map_err(|e| format!("add_NavigationCompleted failed: {e}"))?;

    map_icon_virtual_host(&webview, "pinned");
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
            format!("https://{VIRTUAL_HOST_NAME}/index.html?view=pinned")
        }
        TopbarTarget::DevUrl(u) => append_view_pinned(u),
    };

    crate::log(&format!("[pinned] navigate {url}"));
    let url_w = crate::wide(&url);
    webview
        .Navigate(PCWSTR(url_w.as_ptr()))
        .map_err(|e| format!("Navigate({url}) failed: {e}"))?;

    READY.store(true, Ordering::Release);
    crate::log("[pinned] webview ready");
    Ok(())
}

fn append_view_pinned(base: &str) -> String {
    if base.contains("view=pinned") {
        base.to_string()
    } else if base.contains('?') {
        format!("{base}&view=pinned")
    } else {
        format!("{base}?view=pinned")
    }
}

unsafe fn pinned_bounds(hwnd_panel: HWND, dpi: f32) -> RECT {
    let eff_dpi = if dpi >= 96.0 {
        dpi
    } else {
        GetDpiForWindow(hwnd_panel).max(96) as f32
    };
    let scale = eff_dpi / 96.0;
    let mut rc = RECT::default();
    if GetClientRect(hwnd_panel, &mut rc).is_ok() && rc.right > rc.left && rc.bottom > rc.top {
        let pad_x = (12.0 * scale).round() as i32;
        let pad_top = (12.0 * scale).round() as i32;
        let pad_bottom = (60.0 * scale).round() as i32;
        return RECT {
            left: pad_x,
            top: pad_top,
            right: (rc.right - pad_x).max(pad_x + 1),
            bottom: (rc.bottom - pad_bottom).max(pad_top + 1),
        };
    }
    RECT {
        left: (PINNED_X * scale).round() as i32,
        top: (PINNED_Y * scale).round() as i32,
        right: ((PINNED_X + PINNED_W) * scale).round() as i32,
        bottom: ((PINNED_Y + PINNED_H) * scale).round() as i32,
    }
}

unsafe fn handle_web_message(hwnd_panel: HWND, args: &ICoreWebView2WebMessageReceivedEventArgs) {
    let mut raw = PWSTR(std::ptr::null_mut());
    if let Err(e) = args.WebMessageAsJson(&mut raw) {
        crate::log(&format!("[pinned] WebMessageAsJson failed: {e}"));
        return;
    }
    let text = take_pwstr(raw);
    match parse_pinned_message(&text) {
        Ok(PinnedMsg::Ready) => {
            crate::log("[pinned] frontend ready");
            crate::webview_took_over_tabs();
            crate::sync_pinned_webview_data();
            crate::push_saved_widgets_layout("pinned");
            crate::push_settings_state_public();
            crate::push_update_state_public();
            crate::schedule_background_suspend_if_hidden();
        }
        Ok(PinnedMsg::LaunchApp { id, path, admin }) => {
            crate::log(&format!("[pinned] launch_app id={id} admin={admin}"));
            crate::launch_from_webview(hwnd_panel, &[path], admin);
        }
        Ok(PinnedMsg::LaunchApps { paths, admin }) => {
            crate::log(&format!("[pinned] launch_apps count={} admin={admin}", paths.len()));
            crate::launch_from_webview(hwnd_panel, &paths, admin);
        }
        Ok(PinnedMsg::PinApps { apps }) => {
            crate::log(&format!("[pinned] pin_apps count={}", apps.len()));
            crate::pin_from_webview(
                apps.into_iter()
                    .map(|a| PinLayoutApp {
                        key: a.id,
                        name: a.name,
                        path: a.path,
                    })
                    .collect(),
            );
        }
        Ok(PinnedMsg::OpenLocation { path }) => {
            crate::open_location_from_webview(hwnd_panel, &path);
        }
        Ok(PinnedMsg::SaveLayout { groups }) => {
            crate::log(&format!("[pinned] save_layout groups={}", groups.len()));
            let groups = groups
                .into_iter()
                .map(|g| PinLayoutGroup {
                    name: g.name,
                    icon: Some(g.icon),
                    apps: g
                        .apps
                        .into_iter()
                        .map(|a| PinLayoutApp {
                            key: a.id,
                            name: a.name,
                            path: a.path,
                        })
                        .collect(),
                })
                .collect();
            crate::apply_pinned_layout_from_webview(groups);
        }
        Ok(PinnedMsg::UnpinApps { ids }) => {
            crate::log(&format!("[pinned] unpin_apps count={}", ids.len()));
            crate::unpin_from_webview(ids);
        }
        Ok(PinnedMsg::SwitchTab { tab }) => {
            crate::log(&format!("[pinned] frontend tab={tab}"));
            if tab == "all_apps" {
                crate::apps::request_rescan(hwnd_panel.0 as isize, "tab_all_apps");
            }
        }
        Ok(PinnedMsg::RescanApps) => {
            crate::apps::request_rescan(hwnd_panel.0 as isize, "picker_open");
        }
        Ok(PinnedMsg::PrefsChange {
            theme,
            resolved_theme,
            locale,
            resolved_locale,
        }) => {
            crate::apply_prefs_from_webview(
                "pinned",
                &theme,
                &resolved_theme,
                &locale,
                &resolved_locale,
            );
        }
        Ok(PinnedMsg::WidgetRaw { raw_json, kind }) => {
            let label = match kind {
                WidgetRawKind::Sync => "sync",
                WidgetRawKind::Drag => "drag",
            };
            crate::relay_widget_message("pinned", label, &raw_json);
        }
        Ok(PinnedMsg::WidgetAction {
            action,
            text,
            command,
            session_id,
            value,
        }) => {
            crate::handle_widget_action(
                hwnd_panel,
                &action,
                text.as_deref(),
                command.as_deref(),
                session_id.as_deref(),
                value,
            );
        }
        Ok(PinnedMsg::WidgetDockBounds {
            has_left,
            has_right,
        }) => {
            crate::apply_widget_dock_bounds(has_left, has_right);
        }
        Ok(PinnedMsg::PowerAction { action }) => {
            crate::handle_power_action(&action);
        }
        Ok(PinnedMsg::DismissOtherPopovers) => {
            crate::dismiss_popovers_on("topbar");
        }
        Err(reason) => crate::log(&format!("[pinned] ignore web message ({reason}): {text}")),
    }
}

/// 分组、固定列表都来自开始菜单固定项；应用 `id` 就是 `pins` 里的存档键，前端回传时原样带回。
fn build_init_payload(
    state: &AppState,
) -> (Vec<AppGroupDto>, Vec<PinnedAppDto>, Vec<PinnedAppDto>) {
    let entry_dto = |entry: &AppEntry| PinnedAppDto {
        id: crate::pins::key_for_target(&entry.target),
        name: entry.name.clone(),
        path: entry.target.clone(),
        icon_url: crate::apps::icon_url_for(&entry.target),
        meta: None,
    };
    let pinned_keys: HashSet<&str> = state.start_pins.iter().map(|p| p.key.as_str()).collect();

    let groups = state
        .app_groups
        .iter()
        .enumerate()
        .map(|(idx, g)| AppGroupDto {
            id: format!("pg_{idx}"),
            name: g.title.clone(),
            icon: state
                .pin_groups
                .get(idx)
                .and_then(|p| p.icon.clone())
                .unwrap_or_else(|| icon_kind_to_key(g.icon_kind).to_string()),
            apps: g.items.iter().map(entry_dto).collect(),
        })
        .collect();
    let loose = state.loose_pins.iter().map(entry_dto).collect();

    let mut all_apps = Vec::new();
    let mut seen = HashSet::new();
    for app in &state.installed_apps {
        let key = crate::pins::lnk_key(&app.lnk_path);
        if !seen.insert(key.clone()) {
            continue;
        }
        let pinned = pinned_keys.contains(key.as_str());
        all_apps.push(PinnedAppDto {
            id: key,
            name: app.name.clone(),
            path: app.lnk_path.clone(),
            icon_url: crate::apps::icon_url_for(&app.lnk_path),
            meta: Some(AllAppMeta {
                section: app.section,
                sort_key: app.sort_key.clone(),
                recent: app.recent,
                system: app.system,
                pinned,
            }),
        });
    }
    for pin in &state.start_pins {
        if !seen.insert(pin.key.clone()) {
            continue;
        }
        all_apps.push(PinnedAppDto {
            id: pin.key.clone(),
            name: pin.name.clone(),
            path: pin.target.clone(),
            icon_url: crate::apps::icon_url_for(&pin.target),
            meta: None,
        });
    }

    (groups, loose, all_apps)
}

fn icon_kind_to_key(kind: GroupIconKind) -> &'static str {
    match kind {
        GroupIconKind::Code => "code",
        GroupIconKind::Folder => "folder",
        GroupIconKind::Bot => "bot",
        GroupIconKind::Chat => "message",
        GroupIconKind::Briefcase => "briefcase",
        GroupIconKind::Music => "gamepad",
    }
}

fn str_array(val: Option<&JsonVal>) -> Option<Vec<String>> {
    let JsonVal::Arr(arr) = val? else {
        return None;
    };
    Some(
        arr.iter()
            .filter_map(|v| match v {
                JsonVal::Str(s) => Some(s.clone()),
                _ => None,
            })
            .collect(),
    )
}

fn bool_field(obj: &[(String, JsonVal)], key: &str) -> bool {
    matches!(obj_get(obj, key), Some(JsonVal::Bool(true)))
}

fn parse_pinned_message(input: &str) -> Result<PinnedMsg, &'static str> {
    let val = parse_json(input).ok_or("json")?;
    let JsonVal::Obj(obj) = val else {
        return Err("not object");
    };
    let ty = match obj_get(&obj, "type") {
        Some(JsonVal::Str(s)) => s.as_str(),
        _ => return Err("missing type"),
    };
    match ty {
        "pinned_ready" => Ok(PinnedMsg::Ready),
        "launch_app" => {
            let JsonVal::Str(id) = obj_get(&obj, "id").ok_or("launch_app missing id")? else {
                return Err("launch_app missing id");
            };
            let JsonVal::Str(path) = obj_get(&obj, "path").ok_or("launch_app missing path")?
            else {
                return Err("launch_app missing path");
            };
            Ok(PinnedMsg::LaunchApp {
                id: id.clone(),
                path: path.clone(),
                admin: bool_field(&obj, "admin"),
            })
        }
        "launch_apps" => {
            let paths = str_array(obj_get(&obj, "paths")).ok_or("launch_apps missing paths")?;
            Ok(PinnedMsg::LaunchApps {
                paths,
                admin: bool_field(&obj, "admin"),
            })
        }
        "pin_apps" => {
            let JsonVal::Arr(arr) = obj_get(&obj, "apps").ok_or("pin_apps missing apps")? else {
                return Err("pin_apps missing apps");
            };
            Ok(PinnedMsg::PinApps {
                apps: parse_app_array(arr)?,
            })
        }
        "open_location" => {
            let JsonVal::Str(path) = obj_get(&obj, "path").ok_or("open_location missing path")?
            else {
                return Err("open_location missing path");
            };
            Ok(PinnedMsg::OpenLocation { path: path.clone() })
        }
        "save_layout" => {
            let JsonVal::Arr(arr) = obj_get(&obj, "groups").ok_or("save_layout missing groups")?
            else {
                return Err("save_layout missing groups");
            };
            let groups = parse_group_array(arr)?;
            Ok(PinnedMsg::SaveLayout { groups })
        }
        "unpin_apps" => {
            let ids = str_array(obj_get(&obj, "ids")).ok_or("unpin_apps missing ids")?;
            Ok(PinnedMsg::UnpinApps { ids })
        }
        "switch_tab" => {
            let JsonVal::Str(tab) = obj_get(&obj, "tab").ok_or("switch_tab missing tab")? else {
                return Err("switch_tab missing tab");
            };
            Ok(PinnedMsg::SwitchTab { tab: tab.clone() })
        }
        "rescan_apps" => Ok(PinnedMsg::RescanApps),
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
            Ok(PinnedMsg::PrefsChange {
                theme,
                resolved_theme,
                locale,
                resolved_locale,
            })
        }
        "widget_sync" => Ok(PinnedMsg::WidgetRaw {
            raw_json: input.to_string(),
            kind: WidgetRawKind::Sync,
        }),
        "widget_drag" => Ok(PinnedMsg::WidgetRaw {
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
            Ok(PinnedMsg::WidgetAction {
                action,
                text,
                command,
                session_id,
                value,
            })
        }
        "widget_dock_bounds" => Ok(PinnedMsg::WidgetDockBounds {
            has_left: bool_field(&obj, "hasLeft"),
            has_right: bool_field(&obj, "hasRight"),
        }),
        "power_action" => {
            let action = match obj_get(&obj, "action") {
                Some(JsonVal::Str(s)) => s.clone(),
                _ => return Err("power_action missing action"),
            };
            Ok(PinnedMsg::PowerAction { action })
        }
        "dismiss_other_popovers" => Ok(PinnedMsg::DismissOtherPopovers),
        _ => Err("unknown type"),
    }
}

fn parse_group_array(arr: &[JsonVal]) -> Result<Vec<AppGroupDto>, &'static str> {
    let mut groups = Vec::with_capacity(arr.len());
    for item in arr {
        let JsonVal::Obj(g) = item else {
            return Err("group not object");
        };
        let JsonVal::Str(id) = obj_get(g, "id").ok_or("group missing id")? else {
            return Err("group missing id");
        };
        let JsonVal::Str(name) = obj_get(g, "name").ok_or("group missing name")? else {
            return Err("group missing name");
        };
        let icon = match obj_get(g, "icon") {
            Some(JsonVal::Str(s)) => s.clone(),
            _ => "grid".to_string(),
        };
        let JsonVal::Arr(app_vals) = obj_get(g, "apps").ok_or("group missing apps")? else {
            return Err("group missing apps");
        };
        groups.push(AppGroupDto {
            id: id.clone(),
            name: name.clone(),
            icon,
            apps: parse_app_array(app_vals)?,
        });
    }
    Ok(groups)
}

fn parse_app_array(app_vals: &[JsonVal]) -> Result<Vec<PinnedAppDto>, &'static str> {
    let mut apps = Vec::with_capacity(app_vals.len());
    for av in app_vals {
        let JsonVal::Obj(a) = av else {
            return Err("app not object");
        };
        let JsonVal::Str(aid) = obj_get(a, "id").ok_or("app missing id")? else {
            return Err("app missing id");
        };
        let JsonVal::Str(aname) = obj_get(a, "name").ok_or("app missing name")? else {
            return Err("app missing name");
        };
        let JsonVal::Str(apath) = obj_get(a, "path").ok_or("app missing path")? else {
            return Err("app missing path");
        };
        apps.push(PinnedAppDto {
            id: aid.clone(),
            name: aname.clone(),
            path: apath.clone(),
            icon_url: None,
            meta: None,
        });
    }
    Ok(apps)
}

fn serialize_init_pinned_data(
    groups: &[AppGroupDto],
    loose: &[PinnedAppDto],
    all_apps: &[PinnedAppDto],
) -> String {
    let mut out = String::from(r#"{"type":"init_pinned_data","groups":"#);
    write_groups_json(&mut out, groups, true);
    out.push_str(r#","loose":"#);
    write_apps_json(&mut out, loose, true);
    out.push_str(r#","allApps":"#);
    write_apps_json(&mut out, all_apps, true);
    out.push('}');
    out
}

#[cfg(test)]
fn serialize_groups_only(groups: &[AppGroupDto]) -> String {
    let mut out = String::new();
    write_groups_json(&mut out, groups, false);
    out
}

fn write_groups_json(out: &mut String, groups: &[AppGroupDto], include_icons: bool) {
    out.push('[');
    for (i, g) in groups.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str(r#"{"id":"#);
        write_json_str(out, &g.id);
        out.push_str(r#","name":"#);
        write_json_str(out, &g.name);
        out.push_str(r#","icon":"#);
        write_json_str(out, &g.icon);
        out.push_str(r#","apps":"#);
        write_apps_json(out, &g.apps, include_icons);
        out.push('}');
    }
    out.push(']');
}

fn write_apps_json(out: &mut String, apps: &[PinnedAppDto], include_icons: bool) {
    out.push('[');
    for (i, a) in apps.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str(r#"{"id":"#);
        write_json_str(out, &a.id);
        out.push_str(r#","name":"#);
        write_json_str(out, &a.name);
        out.push_str(r#","path":"#);
        write_json_str(out, &a.path);
        if include_icons {
            if let Some(icon) = &a.icon_url {
                out.push_str(r#","iconUrl":"#);
                write_json_str(out, icon);
            }
        }
        if let Some(m) = &a.meta {
            out.push_str(r#","section":"#);
            write_json_str(out, &m.section.to_string());
            out.push_str(r#","sortKey":"#);
            write_json_str(out, &m.sort_key);
            out.push_str(&format!(
                r#","recent":{},"system":{},"pinned":{}"#,
                m.recent, m.system, m.pinned
            ));
        }
        out.push('}');
    }
    out.push(']');
}

fn write_json_str(out: &mut String, s: &str) {
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str(r#"\""#),
            '\\' => out.push_str(r#"\\"#),
            '\n' => out.push_str(r#"\n"#),
            '\r' => out.push_str(r#"\r"#),
            '\t' => out.push_str(r#"\t"#),
            c if (c as u32) < 0x20 => {
                out.push_str(&format!(r#"\u{:04x}"#, c as u32));
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

#[cfg(test)]
mod tests {
    use super::{
        append_view_pinned, parse_group_array, parse_pinned_message, serialize_groups_only,
        serialize_init_pinned_data, AppGroupDto, PinnedAppDto, PinnedMsg,
    };
    use crate::topbar_webview::{parse_json, JsonVal};

    #[test]
    fn parses_pinned_messages_and_roundtrips_groups() {
        assert_eq!(
            parse_pinned_message(r#"{"type":"pinned_ready"}"#).unwrap(),
            PinnedMsg::Ready
        );
        assert_eq!(
            parse_pinned_message(r#"{"type":"launch_app","id":"a1","path":"C:\\App\\a.exe"}"#)
                .unwrap(),
            PinnedMsg::LaunchApp {
                id: "a1".to_string(),
                path: "C:\\App\\a.exe".to_string(),
                admin: false,
            }
        );
        assert_eq!(
            parse_pinned_message(
                r#"{"type":"launch_apps","paths":["C:\\a.lnk","C:\\b.lnk"],"admin":true}"#
            )
            .unwrap(),
            PinnedMsg::LaunchApps {
                paths: vec![r"C:\a.lnk".to_string(), r"C:\b.lnk".to_string()],
                admin: true,
            }
        );
        assert_eq!(
            parse_pinned_message(r#"{"type":"open_location","path":"C:\\a.lnk"}"#).unwrap(),
            PinnedMsg::OpenLocation {
                path: r"C:\a.lnk".to_string(),
            }
        );
        assert!(matches!(
            parse_pinned_message(
                r#"{"type":"pin_apps","apps":[{"id":"lnk:c:\\a.lnk","name":"A","path":"C:\\a.lnk"}]}"#
            )
            .unwrap(),
            PinnedMsg::PinApps { apps } if apps.len() == 1 && apps[0].name == "A"
        ));
        assert_eq!(
            parse_pinned_message(r#"{"type":"switch_tab","tab":"all_apps"}"#).unwrap(),
            PinnedMsg::SwitchTab {
                tab: "all_apps".to_string(),
            }
        );
        assert_eq!(
            parse_pinned_message(r#"{"type":"rescan_apps"}"#).unwrap(),
            PinnedMsg::RescanApps
        );

        let sample = vec![AppGroupDto {
            id: "dev".to_string(),
            name: "开发 \"工具\"".to_string(),
            icon: "code".to_string(),
            apps: vec![PinnedAppDto {
                id: "cursor".to_string(),
                name: "Cursor".to_string(),
                path: r"C:\Apps\Cursor.exe".to_string(),
                icon_url: Some("data:image/png;base64,AAAA".to_string()),
                meta: None,
            }],
        }];
        let disk_json = serialize_groups_only(&sample);
        assert!(!disk_json.contains("iconUrl"));

        let val = parse_json(&disk_json).unwrap();
        let JsonVal::Arr(arr) = val else {
            panic!("expected array");
        };
        let parsed = parse_group_array(&arr).unwrap();
        assert_eq!(parsed[0].id, "dev");
        assert_eq!(parsed[0].name, "开发 \"工具\"");
        assert_eq!(parsed[0].apps[0].path, r"C:\Apps\Cursor.exe");
        assert_eq!(parsed[0].apps[0].icon_url, None);

        let save_msg = format!(r#"{{"type":"save_layout","groups":{disk_json}}}"#);
        let msg = parse_pinned_message(&save_msg).unwrap();
        assert!(matches!(msg, PinnedMsg::SaveLayout { .. }));

        assert_eq!(
            parse_pinned_message(r#"{"type":"widget_dock_bounds","hasLeft":true,"hasRight":false}"#).unwrap(),
            PinnedMsg::WidgetDockBounds {
                has_left: true,
                has_right: false,
            }
        );
        assert_eq!(
            parse_pinned_message(r#"{"type":"unpin_apps","ids":["lnk:a","pkg:b"]}"#).unwrap(),
            PinnedMsg::UnpinApps {
                ids: vec!["lnk:a".to_string(), "pkg:b".to_string()],
            }
        );
        assert_eq!(
            parse_pinned_message(r#"{"type":"launch_apps","paths":["C:\\a.lnk"]}"#).unwrap(),
            PinnedMsg::LaunchApps {
                paths: vec![r"C:\a.lnk".to_string()],
                admin: false,
            }
        );

        let init_json = serialize_init_pinned_data(&sample, &sample[0].apps, &sample[0].apps);
        assert!(init_json.contains(r#""type":"init_pinned_data""#));
        assert!(init_json.contains(r#""loose":[{"id":"cursor""#));
        assert!(init_json.contains(r#""iconUrl":"data:image/png;base64,AAAA""#));

        assert_eq!(
            parse_pinned_message(
                r#"{"type":"prefs_change","theme":"bauhaus","resolvedTheme":"bauhaus","locale":"en","resolvedLocale":"en"}"#
            )
            .unwrap(),
            PinnedMsg::PrefsChange {
                theme: "bauhaus".to_string(),
                resolved_theme: "bauhaus".to_string(),
                locale: "en".to_string(),
                resolved_locale: "en".to_string(),
            }
        );

        assert_eq!(
            parse_pinned_message(r#"{"type":"power_action","action":"shutdown"}"#).unwrap(),
            PinnedMsg::PowerAction {
                action: "shutdown".to_string(),
            }
        );
        assert!(parse_pinned_message(r#"{"type":"power_action"}"#).is_err());
    }

    #[test]
    fn appends_view_pinned_query_properly() {
        assert_eq!(
            append_view_pinned("http://127.0.0.1:5173"),
            "http://127.0.0.1:5173?view=pinned"
        );
        assert_eq!(
            append_view_pinned("http://127.0.0.1:5173/?foo=1"),
            "http://127.0.0.1:5173/?foo=1&view=pinned"
        );
        assert_eq!(
            append_view_pinned("http://127.0.0.1:5173/?view=pinned"),
            "http://127.0.0.1:5173/?view=pinned"
        );
    }
}
