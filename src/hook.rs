//! 低级键盘与可选开始按钮鼠标钩子模块：独立进程非侵入式接管，关闭开关或退出进程立即完整还原。
//!
//! - `TriggerMode::WinS`：仅接管 `Win+S`（不影响单击 Win 键与系统开始按钮）
//! - `TriggerMode::WinTap`（用户于 2026-12-25 明确选定的方案 B）：
//!   接管单击 `Win` 键与任务栏 `StartButton` 点击（通过后台 UIA 缓存矩形 + `WH_MOUSE_LL` 毫秒级命中），
//!   `Win+E/D/Tab/L` 等组合键仍原样透传；关闭开关或退出 Kite 立即卸载鼠标钩子并还原系统原样。

use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use windows::core::{BSTR, VARIANT};
use windows::Win32::Foundation::{BOOL, HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED};
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::UI::Accessibility::{
    CUIAutomation, IUIAutomation, TreeScope_Descendants, UIA_AutomationIdPropertyId,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_KEYBOARD, KEYBDINPUT, KEYBD_EVENT_FLAGS, KEYEVENTF_KEYUP, VK_LWIN,
    VK_RWIN,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, EnumWindows, GetClassNameW, GetWindowThreadProcessId, SetWindowsHookExW,
    UnhookWindowsHookEx, HHOOK, KBDLLHOOKSTRUCT, MSLLHOOKSTRUCT, WH_KEYBOARD_LL, WH_MOUSE_LL,
    WM_KEYDOWN, WM_KEYUP, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_SYSKEYDOWN, WM_SYSKEYUP,
};

/// 发送给主窗口的自定义消息：切换面板显隐
pub const WM_KITE_TOGGLE: u32 = 0x8000 + 1; // WM_APP + 1
/// 发送给主窗口的自定义消息：定时自动退出
pub const WM_KITE_QUIT: u32 = 0x8000 + 2; // WM_APP + 2

/// 自注入按键标记（"KITE" ASCII），仅豁免自己补发的键
const KITE_TAG: usize = 0x4B495445;

/// 面板触发模式
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TriggerMode {
    /// 接管 Win+S 组合键（不影响 Win 单击、任务栏开始按钮、Win+E/D/Tab 等）
    WinS,
    /// 方案 B：接管单击 Win 键 + 任务栏开始按钮点击（Win+任意键 仍完整补发透传）
    WinTap,
}

static TARGET_HWND: AtomicIsize = AtomicIsize::new(0);
static MOUSE_HOOK_RAW: AtomicIsize = AtomicIsize::new(0);
static UIA_WATCHER_ACTIVE: AtomicBool = AtomicBool::new(false);
static UIA_WATCHER_STARTED: AtomicBool = AtomicBool::new(false);
static START_BUTTON_RECTS: OnceLock<Mutex<Vec<RECT>>> = OnceLock::new();

static mut TRIGGER_MODE: TriggerMode = TriggerMode::WinS;
static mut WIN_PENDING: bool = false;
static mut WIN_VK: u16 = 0x5B;
static mut SWALLOW_S_UP: bool = false;
static mut SWALLOW_START_LBUTTON_UP: bool = false;

fn start_rects() -> &'static Mutex<Vec<RECT>> {
    START_BUTTON_RECTS.get_or_init(|| Mutex::new(Vec::new()))
}

/// 设置接收热键消息的窗口句柄与触发模式
pub fn configure(hwnd_raw: isize, mode: TriggerMode) {
    TARGET_HWND.store(hwnd_raw, Ordering::SeqCst);
    unsafe {
        TRIGGER_MODE = mode;
    }
}

/// 切换替换开始菜单模式（方案 B）：动态安装/卸载 `WH_MOUSE_LL` 与开始按钮矩形后台刷新。
pub unsafe fn set_replace_start_menu(hinst: HINSTANCE, enabled: bool) {
    TRIGGER_MODE = if enabled {
        TriggerMode::WinTap
    } else {
        TriggerMode::WinS
    };
    UIA_WATCHER_ACTIVE.store(enabled, Ordering::Release);

    if enabled {
        ensure_uia_watcher_started();
        if MOUSE_HOOK_RAW.load(Ordering::Acquire) == 0 {
            match SetWindowsHookExW(WH_MOUSE_LL, Some(ll_mouse), hinst, 0) {
                Ok(h) => {
                    MOUSE_HOOK_RAW.store(h.0 as isize, Ordering::Release);
                    crate::log("[hook] WH_MOUSE_LL installed (StartButton capture active)");
                }
                Err(e) => {
                    crate::log(&format!("[hook] WH_MOUSE_LL install failed: {e}"));
                }
            }
        }
    } else {
        uninstall_mouse_hook();
    }
}

pub unsafe fn uninstall_mouse_hook() {
    UIA_WATCHER_ACTIVE.store(false, Ordering::Release);
    SWALLOW_START_LBUTTON_UP = false;
    let raw = MOUSE_HOOK_RAW.swap(0, Ordering::AcqRel);
    if raw != 0 {
        let _ = UnhookWindowsHookEx(HHOOK(raw as *mut _));
        crate::log("[hook] WH_MOUSE_LL uninstalled");
    }
    if let Ok(mut g) = start_rects().lock() {
        g.clear();
    }
}

/// 安装全局低级键盘钩子
pub unsafe fn install(hinst: HINSTANCE) -> windows::core::Result<HHOOK> {
    SetWindowsHookExW(WH_KEYBOARD_LL, Some(ll_keyboard), hinst, 0)
}

/// 卸载全局低级键盘钩子（同时确保卸载鼠标钩子），立即归还系统热键与开始按钮
pub unsafe fn uninstall(hook: HHOOK) {
    uninstall_mouse_hook();
    let _ = UnhookWindowsHookEx(hook);
}

/// 补发按键事件（带 KITE 签名，避免钩子自噬）
unsafe fn inject_key(vk: u16, up: bool) {
    let mut inp: INPUT = std::mem::zeroed();
    inp.r#type = INPUT_KEYBOARD;
    inp.Anonymous.ki = KEYBDINPUT {
        wVk: windows::Win32::UI::Input::KeyboardAndMouse::VIRTUAL_KEY(vk),
        wScan: 0,
        dwFlags: if up {
            KEYEVENTF_KEYUP
        } else {
            KEYBD_EVENT_FLAGS(0)
        },
        time: 0,
        dwExtraInfo: KITE_TAG,
    };
    let _ = SendInput(&[inp], std::mem::size_of::<INPUT>() as i32);
}

fn post_toggle() {
    let raw = TARGET_HWND.load(Ordering::Relaxed);
    if raw != 0 {
        let hwnd = HWND(raw as *mut _);
        unsafe {
            let _ = windows::Win32::UI::WindowsAndMessaging::PostMessageW(
                hwnd,
                WM_KITE_TOGGLE,
                WPARAM(0),
                LPARAM(0),
            );
        }
    }
}

/// 启动后台低频 UIA 缓存线程：仅收集真实 Explorer 任务栏上的 `StartButton` 屏幕矩形。
fn ensure_uia_watcher_started() {
    if UIA_WATCHER_STARTED.swap(true, Ordering::AcqRel) {
        return;
    }
    std::thread::spawn(|| {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        let uia: Option<IUIAutomation> = unsafe {
            CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).ok()
        };
        if uia.is_none() {
            crate::log("[hook] CUIAutomation unavailable");
            return;
        }
        let uia = uia.unwrap();
        loop {
            if UIA_WATCHER_ACTIVE.load(Ordering::Acquire) {
                let rects = unsafe { query_start_button_rects(&uia) };
                if let Ok(mut guard) = start_rects().lock() {
                    if *guard != rects {
                        crate::log(&format!(
                            "[hook] StartButton rects updated: {:?}",
                            rects
                                .iter()
                                .map(|r| (r.left, r.top, r.right, r.bottom))
                                .collect::<Vec<_>>()
                        ));
                        *guard = rects;
                    }
                }
                std::thread::sleep(Duration::from_millis(1200));
            } else {
                std::thread::sleep(Duration::from_millis(500));
            }
        }
    });
}

/// 枚举所有非 Kite 自身的 `Shell_TrayWnd` / `Shell_SecondaryTrayWnd`，通过公开 UIA 读取 `StartButton` 矩形。
unsafe fn query_start_button_rects(uia: &IUIAutomation) -> Vec<RECT> {
    struct TrayCollector {
        self_pid: u32,
        hwnds: Vec<HWND>,
    }
    unsafe extern "system" fn enum_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let ctx = &mut *(lparam.0 as *mut TrayCollector);
        let mut cls = [0u16; 64];
        let len = GetClassNameW(hwnd, &mut cls);
        if len > 0 {
            let name = String::from_utf16_lossy(&cls[..len as usize]);
            if name == "Shell_TrayWnd" || name == "Shell_SecondaryTrayWnd" {
                let mut pid = 0u32;
                GetWindowThreadProcessId(hwnd, Some(&mut pid));
                if pid != 0 && pid != ctx.self_pid {
                    ctx.hwnds.push(hwnd);
                }
            }
        }
        BOOL(1)
    }

    let mut collector = TrayCollector {
        self_pid: GetCurrentProcessId(),
        hwnds: Vec::new(),
    };
    let _ = EnumWindows(Some(enum_proc), LPARAM(&mut collector as *mut _ as isize));

    let val = VARIANT::from(BSTR::from("StartButton"));
    let Ok(cond) = uia.CreatePropertyCondition(UIA_AutomationIdPropertyId, &val) else {
        return Vec::new();
    };

    let mut out = Vec::new();
    for hwnd in collector.hwnds {
        let Ok(root) = uia.ElementFromHandle(hwnd) else {
            continue;
        };
        let Ok(btn) = root.FindFirst(TreeScope_Descendants, &cond) else {
            continue;
        };
        if let Ok(r) = btn.CurrentBoundingRectangle() {
            if r.right > r.left && r.bottom > r.top {
                out.push(r);
            }
        }
    }
    out
}

fn point_hits_start_button(x: i32, y: i32) -> bool {
    let Ok(guard) = start_rects().try_lock() else {
        return false;
    };
    guard
        .iter()
        .any(|r| x >= r.left && x < r.right && y >= r.top && y < r.bottom)
}

/// WH_MOUSE_LL 回调：纯内存坐标判定（微秒级），命中任务栏开始按钮时接管并弹出 Kite。
unsafe extern "system" fn ll_mouse(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    use windows::Win32::UI::WindowsAndMessaging::HC_ACTION;

    if code == HC_ACTION as i32 && TRIGGER_MODE == TriggerMode::WinTap {
        let m = wparam.0 as u32;
        if m == WM_LBUTTONDOWN {
            let ms = &*(lparam.0 as *const MSLLHOOKSTRUCT);
            if point_hits_start_button(ms.pt.x, ms.pt.y) {
                SWALLOW_START_LBUTTON_UP = true;
                post_toggle();
                return LRESULT(1);
            }
        } else if m == WM_LBUTTONUP && SWALLOW_START_LBUTTON_UP {
            SWALLOW_START_LBUTTON_UP = false;
            return LRESULT(1);
        }
    }

    CallNextHookEx(HHOOK::default(), code, wparam, lparam)
}

/// WH_KEYBOARD_LL 回调：延迟转发 Win 键状态机
unsafe extern "system" fn ll_keyboard(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    use windows::Win32::UI::WindowsAndMessaging::HC_ACTION;

    if code == HC_ACTION as i32 {
        let kb = &*(lparam.0 as *const KBDLLHOOKSTRUCT);
        let vk = kb.vkCode;
        let m = wparam.0 as u32;
        let down = m == WM_KEYDOWN || m == WM_SYSKEYDOWN;
        let up = m == WM_KEYUP || m == WM_SYSKEYUP;

        // 只豁免自己补发的键
        if kb.dwExtraInfo == KITE_TAG {
            return CallNextHookEx(HHOOK::default(), code, wparam, lparam);
        }

        let is_win = vk == VK_LWIN.0 as u32 || vk == VK_RWIN.0 as u32;

        // 1) Win 按下：先扣住不发给系统
        if is_win && down {
            WIN_PENDING = true;
            WIN_VK = vk as u16;
            return LRESULT(1);
        }

        // 2) Win 松开
        if is_win && up {
            if WIN_PENDING {
                WIN_PENDING = false;
                match TRIGGER_MODE {
                    TriggerMode::WinS => {
                        // 无其他按键：补发一次真实 Win 单击，系统开始菜单照常弹出
                        inject_key(WIN_VK, false);
                        inject_key(WIN_VK, true);
                    }
                    TriggerMode::WinTap => {
                        // 单击 Win 模式：吞掉原生开始菜单，唤醒 Kite
                        post_toggle();
                    }
                }
                return LRESULT(1);
            }
            return CallNextHookEx(HHOOK::default(), code, wparam, lparam);
        }

        // 3) 扣住 Win 期间按下其他键
        if WIN_PENDING && down {
            if TRIGGER_MODE == TriggerMode::WinS && vk == 0x53 {
                // Win+S 命中：吞掉组合键，唤醒/切换面板
                SWALLOW_S_UP = true;
                WIN_PENDING = false;
                post_toggle();
                return LRESULT(1);
            } else {
                // Win+其他键（如 Win+E/D/Tab）：补发 Win down，放行当前键
                inject_key(WIN_VK, false);
                WIN_PENDING = false;
                return CallNextHookEx(HHOOK::default(), code, wparam, lparam);
            }
        }

        // 4) 吞掉对应被拦截的 S 键抬起事件
        if vk == 0x53 && up && SWALLOW_S_UP {
            SWALLOW_S_UP = false;
            return LRESULT(1);
        }
    }

    CallNextHookEx(HHOOK::default(), code, wparam, lparam)
}
