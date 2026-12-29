//! Kite 本地设置持久化与标准开机自启（HKCU\...\Run\Kite）管理。

use std::path::PathBuf;

use windows::core::PCWSTR;
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
    HKEY, HKEY_CURRENT_USER, KEY_READ, KEY_SET_VALUE, REG_OPTION_NON_VOLATILE, REG_SZ,
};

const RUN_SUBKEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_VALUE_NAME: &str = "Kite";

#[derive(Clone, Debug, PartialEq)]
pub struct KiteSettings {
    /// 是否替换系统开始菜单（方案 B：单击 Win 键 + 任务栏开始按钮点击接管）
    pub replace_start_menu: bool,
    /// 是否允许后台消息在屏幕底部弹出通知弹窗（默认开启；Kite 显示时自动静默）
    pub notify_toast_enabled: bool,
    /// 是否已完成首次运行引导（未完成时非静默启动自动弹出面板并展示引导条）
    pub onboarding_completed: bool,
    /// 用户主动跳过的更新版本 tag（如 `v0.2.0`）
    pub skipped_update_tag: String,
    /// 用户自定义的界面与字体等比缩放倍率（0.9 ~ 1.5，默认 1.0）
    pub ui_scale: f32,
}

impl Default for KiteSettings {
    fn default() -> Self {
        Self {
            replace_start_menu: false,
            notify_toast_enabled: true,
            onboarding_completed: false,
            skipped_update_tag: String::new(),
            ui_scale: 1.0,
        }
    }
}

pub fn clamp_ui_scale(raw: f32) -> f32 {
    if !raw.is_finite() {
        return 1.0;
    }
    ((raw * 20.0).round() / 20.0).clamp(0.9, 1.5)
}

fn settings_path() -> Option<PathBuf> {
    let local = std::env::var("LOCALAPPDATA").ok()?;
    Some(PathBuf::from(local).join("Kite").join("settings.json"))
}

pub fn load_settings() -> KiteSettings {
    let Some(path) = settings_path() else {
        return KiteSettings::default();
    };
    let Ok(raw) = std::fs::read_to_string(path) else {
        return KiteSettings::default();
    };
    let Some(crate::topbar_webview::JsonVal::Obj(obj)) = crate::topbar_webview::parse_json(&raw)
    else {
        return KiteSettings::default();
    };
    let replace_start_menu = matches!(
        crate::topbar_webview::obj_get(&obj, "replaceStartMenu"),
        Some(crate::topbar_webview::JsonVal::Bool(true))
    );
    let notify_toast_enabled = match crate::topbar_webview::obj_get(&obj, "notifyToastEnabled") {
        Some(crate::topbar_webview::JsonVal::Bool(b)) => *b,
        _ => true,
    };
    let onboarding_completed = matches!(
        crate::topbar_webview::obj_get(&obj, "onboardingCompleted"),
        Some(crate::topbar_webview::JsonVal::Bool(true))
    );
    let skipped_update_tag = match crate::topbar_webview::obj_get(&obj, "skippedUpdateTag") {
        Some(crate::topbar_webview::JsonVal::Str(s)) => s.clone(),
        _ => String::new(),
    };
    let ui_scale = match crate::topbar_webview::obj_get(&obj, "uiScale") {
        Some(crate::topbar_webview::JsonVal::Num(n)) => clamp_ui_scale(*n as f32),
        _ => 1.0,
    };
    KiteSettings {
        replace_start_menu,
        notify_toast_enabled,
        onboarding_completed,
        skipped_update_tag,
        ui_scale,
    }
}

pub fn save_settings(s: &KiteSettings) {
    let Some(path) = settings_path() else {
        return;
    };
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let json = format!(
        r#"{{"replaceStartMenu":{},"notifyToastEnabled":{},"onboardingCompleted":{},"skippedUpdateTag":{},"uiScale":{:.2}}}"#,
        s.replace_start_menu,
        s.notify_toast_enabled,
        s.onboarding_completed,
        crate::escape_json_str(&s.skipped_update_tag),
        clamp_ui_scale(s.ui_scale)
    );
    if let Err(e) = std::fs::write(&path, json) {
        crate::log(&format!("[settings] write failed: {e}"));
    }
}

/// 查询当前用户注册表 `HKCU\...\Run\Kite` 是否已启用开机自启。
pub fn is_auto_start_enabled() -> bool {
    unsafe {
        let sub = crate::wide(RUN_SUBKEY);
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(sub.as_ptr()), 0, KEY_READ, &mut hkey).is_err() {
            return false;
        }
        let val = crate::wide(RUN_VALUE_NAME);
        let mut size = 0u32;
        let mut kind = REG_SZ;
        let ok = RegQueryValueExW(
            hkey,
            PCWSTR(val.as_ptr()),
            None,
            Some(&mut kind),
            None,
            Some(&mut size),
        )
        .is_ok();
        let _ = RegCloseKey(hkey);
        ok && kind == REG_SZ && size > 2
    }
}

/// 读取优先写入开机自启的可执行路径（若已安装到 `%LOCALAPPDATA%\Kite\kite.exe` 优先用安装路径，否则用当前 exe）。
fn preferred_autostart_exe() -> Option<String> {
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        let installed = PathBuf::from(local).join("Kite").join("kite.exe");
        if installed.is_file() {
            return Some(installed.to_string_lossy().into_owned());
        }
    }
    std::env::current_exe()
        .ok()
        .map(|p| p.to_string_lossy().into_owned())
}

/// 启用或关闭当前用户的 Windows 开机自启（公开标准 Run 注册表项）。
pub fn set_auto_start(enabled: bool) -> Result<(), String> {
    unsafe {
        let sub = crate::wide(RUN_SUBKEY);
        let mut hkey = HKEY::default();
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(sub.as_ptr()),
            0,
            PCWSTR::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_SET_VALUE,
            None,
            &mut hkey,
            None,
        )
        .ok()
        .map_err(|e| format!("打开开机启动注册表失败：{e}"))?;

        let val_name = crate::wide(RUN_VALUE_NAME);
        let res = if enabled {
            let exe = preferred_autostart_exe()
                .ok_or_else(|| "无法确定 Kite 可执行文件路径".to_string())?;
            let quoted = format!("\"{exe}\" --silent");
            let data = crate::wide(&quoted);
            let bytes = std::slice::from_raw_parts(data.as_ptr() as *const u8, data.len() * 2);
            RegSetValueExW(hkey, PCWSTR(val_name.as_ptr()), 0, REG_SZ, Some(bytes))
                .ok()
                .map_err(|e| format!("写入开机自启失败：{e}"))
        } else {
            let _ = RegDeleteValueW(hkey, PCWSTR(val_name.as_ptr()));
            Ok(())
        };
        let _ = RegCloseKey(hkey);
        res
    }
}

/// 启动时确保首次/默认情况下开机自启已按预期就位。
pub fn ensure_default_auto_start() {
    if !is_auto_start_enabled() {
        if let Err(e) = set_auto_start(true) {
            crate::log(&format!("[settings] ensure_default_auto_start failed: {e}"));
        } else {
            crate::log("[settings] default auto-start enabled");
        }
    }
}
