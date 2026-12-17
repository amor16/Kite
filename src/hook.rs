//! 低级键盘钩子模块：非侵入式接管快捷键，退出即完整还原系统原生行为

use std::sync::atomic::{AtomicIsize, Ordering};

use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_KEYBOARD, KEYBDINPUT, KEYBD_EVENT_FLAGS, KEYEVENTF_KEYUP, VK_LWIN,
    VK_RWIN,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, SetWindowsHookExW, UnhookWindowsHookEx, HHOOK, KBDLLHOOKSTRUCT, WH_KEYBOARD_LL,
    WM_KEYDOWN, WM_KEYUP, WM_SYSKEYDOWN, WM_SYSKEYUP,
};

/// 发送给主窗口的自定义消息：切换面板显隐
pub const WM_KITE_TOGGLE: u32 = 0x8000 + 1; // WM_APP + 1
/// 发送给主窗口的自定义消息：定时自动退出
pub const WM_KITE_QUIT: u32 = 0x8000 + 2; // WM_APP + 2

/// 自注入按键标记（"KITE" ASCII），仅豁免自己补发的键
const KITE_TAG: usize = 0x4B495445;

/// 面板触发模式：当前先使用 Win+S 测试，后续可切换为单击 Win 键接管开始菜单
#[derive(Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)]
pub enum TriggerMode {
    /// 接管 Win+S 组合键（不影响 Win 单击、Win+E/D/Tab 等）
    WinS,
    /// 接管单击 Win 键（吞掉纯单击并弹出面板，Win+任意键 仍完整补发透传）
    WinTap,
}

static TARGET_HWND: AtomicIsize = AtomicIsize::new(0);
static mut TRIGGER_MODE: TriggerMode = TriggerMode::WinS;
static mut WIN_PENDING: bool = false;
static mut WIN_VK: u16 = 0x5B;
static mut SWALLOW_S_UP: bool = false;

/// 设置接收热键消息的窗口句柄与触发模式
pub fn configure(hwnd_raw: isize, mode: TriggerMode) {
    TARGET_HWND.store(hwnd_raw, Ordering::SeqCst);
    unsafe {
        TRIGGER_MODE = mode;
    }
}

/// 安装全局低级键盘钩子
pub unsafe fn install(hinst: windows::Win32::Foundation::HINSTANCE) -> windows::core::Result<HHOOK> {
    SetWindowsHookExW(WH_KEYBOARD_LL, Some(ll_keyboard), hinst, 0)
}

/// 卸载全局低级键盘钩子，立即归还系统热键
pub unsafe fn uninstall(hook: HHOOK) {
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
        let hwnd = windows::Win32::Foundation::HWND(raw as *mut _);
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
