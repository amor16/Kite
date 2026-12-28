//! Kite 自己维护的固定列表与分组存档。
//!
//! 第一次运行时读取一次 Windows 开始菜单的固定项（`Export-StartLayout`）作为初始数据，
//! 写进 `%APPDATA%\Kite\start-pins.txt`；之后固定、取消固定都只改这份存档，不再读写系统开始菜单。
//! 分组写在 `%APPDATA%\Kite\groups.txt`。

use std::collections::HashMap;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};

use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

pub const WM_KITE_PINS_READY: u32 = 0x8000 + 6;

const CREATE_NO_WINDOW: u32 = 0x08000000;
const PINS_FILE: &str = "start-pins.txt";
/// 上一版只记录「在 Kite 里新固定」的应用，首次导入时并进来
const LEGACY_KITE_PINS_FILE: &str = "kite-pins.txt";

#[derive(Clone)]
pub struct StartPin {
    pub key: String,
    pub name: String,
    pub target: String,
}

#[derive(Clone)]
pub struct PinGroup {
    pub name: String,
    pub icon: Option<String>,
    pub members: Vec<String>,
}

fn ready_slot() -> &'static Mutex<Option<Vec<StartPin>>> {
    static SLOT: OnceLock<Mutex<Option<Vec<StartPin>>>> = OnceLock::new();
    SLOT.get_or_init(|| Mutex::new(None))
}

fn importing() -> &'static AtomicBool {
    static FLAG: AtomicBool = AtomicBool::new(false);
    &FLAG
}

pub fn lnk_key(path: &str) -> String {
    format!("lnk:{}", path.replace('/', "\\").trim().to_lowercase())
}

pub fn pkg_key(aumid: &str) -> String {
    format!("pkg:{}", aumid.trim().to_lowercase())
}

/// 固定项的启动目标反推回存档键：打包应用是 `shell:AppsFolder\<AUMID>`，其余都是快捷方式。
pub fn key_for_target(target: &str) -> String {
    let lower = target.to_lowercase();
    if lower.starts_with("shell:appsfolder\\") {
        pkg_key(&target["shell:AppsFolder\\".len()..])
    } else {
        lnk_key(target)
    }
}

pub fn take_ready() -> Option<Vec<StartPin>> {
    ready_slot().lock().ok()?.take()
}

/// 后台从系统开始菜单导入一次初始固定列表，完成后向面板投递 `WM_KITE_PINS_READY`。
/// 读取失败时不写存档，下次打开面板再试。
pub fn request_initial_import(panel_hwnd: isize) {
    if importing().swap(true, Ordering::AcqRel) {
        return;
    }
    std::thread::spawn(move || {
        let Some(mut pins) = read_start_pins() else {
            crate::log("[pins] initial import failed, will retry");
            importing().store(false, Ordering::Release);
            return;
        };
        for legacy in load_pin_file(LEGACY_KITE_PINS_FILE).unwrap_or_default() {
            if !pins.iter().any(|p| p.key == legacy.key) {
                pins.push(legacy);
            }
        }
        crate::log(&format!("[pins] initial import pins={}", pins.len()));
        if let Ok(mut slot) = ready_slot().lock() {
            *slot = Some(pins);
        }
        importing().store(false, Ordering::Release);
        if panel_hwnd != 0 {
            unsafe {
                let _ = PostMessageW(
                    HWND(panel_hwnd as *mut _),
                    WM_KITE_PINS_READY,
                    WPARAM(0),
                    LPARAM(0),
                );
            }
        }
    });
}

/// Kite 维护的固定列表；`None` 表示还没做过首次导入。
pub fn load_pins() -> Option<Vec<StartPin>> {
    load_pin_file(PINS_FILE)
}

pub fn save_pins(pins: &[StartPin]) {
    let Some(path) = kite_dir().map(|d| d.join(PINS_FILE)) else {
        return;
    };
    let clean = |s: &str| s.replace(['\t', '\r', '\n'], " ");
    let mut body = String::new();
    for p in pins {
        body.push_str(&clean(&p.key));
        body.push('\t');
        body.push_str(&clean(&p.name));
        body.push('\t');
        body.push_str(&clean(&p.target));
        body.push('\n');
    }
    let _ = std::fs::write(path, body);
}

/// 每行 `key\tname\ttarget`。
fn load_pin_file(file: &str) -> Option<Vec<StartPin>> {
    let path = kite_dir()?.join(file);
    let text = std::fs::read_to_string(path).ok()?;
    Some(
        text.lines()
            .filter_map(|line| {
                let mut parts = line.splitn(3, '\t');
                let key = parts.next()?.trim();
                let name = parts.next()?.trim();
                let target = parts.next()?.trim();
                if key.is_empty() || target.is_empty() {
                    return None;
                }
                Some(StartPin {
                    key: key.to_string(),
                    name: name.to_string(),
                    target: target.to_string(),
                })
            })
            .collect(),
    )
}

fn kite_dir() -> Option<PathBuf> {
    let appdata = std::env::var_os("APPDATA")?;
    let dir = PathBuf::from(appdata).join("Kite");
    let _ = std::fs::create_dir_all(&dir);
    Some(dir)
}

pub fn load_groups() -> Vec<PinGroup> {
    let Some(path) = kite_dir().map(|d| d.join("groups.txt")) else {
        return Vec::new();
    };
    let Ok(text) = std::fs::read_to_string(path) else {
        return Vec::new();
    };
    let mut groups = Vec::new();
    let mut current: Option<PinGroup> = None;
    for line in text.lines() {
        let line = line.trim_end();
        if let Some(name) = line.strip_prefix("@@ ") {
            if let Some(g) = current.take() {
                groups.push(g);
            }
            let (name, icon) = match name.split_once('\t') {
                Some((n, i)) if !i.trim().is_empty() => (n.trim(), Some(i.trim().to_string())),
                Some((n, _)) => (n.trim(), None),
                None => (name.trim(), None),
            };
            if !name.is_empty() {
                current = Some(PinGroup {
                    name: name.to_string(),
                    icon,
                    members: Vec::new(),
                });
            }
        } else if let Some(g) = current.as_mut() {
            let key = line.trim();
            if !key.is_empty() {
                g.members.push(key.to_string());
            }
        }
    }
    if let Some(g) = current {
        groups.push(g);
    }
    groups
}

pub fn save_groups(groups: &[PinGroup]) {
    let Some(path) = kite_dir().map(|d| d.join("groups.txt")) else {
        return;
    };
    let mut body = String::new();
    for g in groups {
        body.push_str("@@ ");
        body.push_str(g.name.trim());
        if let Some(icon) = &g.icon {
            body.push('\t');
            body.push_str(icon);
        }
        body.push('\n');
        for m in &g.members {
            body.push_str(m);
            body.push('\n');
        }
    }
    let _ = std::fs::write(path, body);
}

fn read_start_pins() -> Option<Vec<StartPin>> {
    let dir = kite_dir()?;
    let layout = dir.join("start-layout.json");
    let apps = dir.join("start-apps.json");
    let script = format!(
        "$ErrorActionPreference='Stop'; Export-StartLayout -Path '{}'; Get-StartApps | ConvertTo-Json -Compress | Set-Content -LiteralPath '{}' -Encoding UTF8; 'OK'",
        ps_quote(&layout),
        ps_quote(&apps)
    );
    let output = Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .creation_flags(CREATE_NO_WINDOW)
        .output();
    let output = output.ok()?;
    if !output.status.success() {
        let err = String::from_utf8_lossy(&output.stderr);
        crate::log(&format!("[pins] Export-StartLayout failed: {}", err.trim()));
        return None;
    }
    let layout_text = read_text(&layout);
    let apps_text = read_text(&apps);
    let names = parse_app_names(&apps_text);
    let mut pins = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for raw in json_string_values(&layout_text, "desktopAppLink") {
        let path = expand_env(&raw);
        let key = lnk_key(&path);
        if !seen.insert(key.clone()) {
            continue;
        }
        let name = Path::new(&path)
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "应用".to_string());
        pins.push(StartPin {
            key,
            name,
            target: path,
        });
    }
    for raw in json_string_values(&layout_text, "packagedAppId") {
        let key = pkg_key(&raw);
        if !seen.insert(key.clone()) {
            continue;
        }
        let name = names
            .get(&raw.to_lowercase())
            .cloned()
            .unwrap_or_else(|| raw.clone());
        pins.push(StartPin {
            key,
            name,
            target: format!("shell:AppsFolder\\{raw}"),
        });
    }
    crate::log(&format!("[pins] start menu pins={}", pins.len()));
    Some(pins)
}

fn ps_quote(path: &Path) -> String {
    path.to_string_lossy().replace('\'', "''")
}

fn read_text(path: &Path) -> String {
    let Ok(bytes) = std::fs::read(path) else {
        return String::new();
    };
    if bytes.starts_with(&[0xFF, 0xFE]) {
        let units: Vec<u16> = bytes[2..]
            .chunks(2)
            .filter_map(|c| c.try_into().ok().map(u16::from_le_bytes))
            .collect();
        return String::from_utf16_lossy(&units);
    }
    let slice = if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
        &bytes[3..]
    } else {
        &bytes[..]
    };
    String::from_utf8_lossy(slice).into_owned()
}

fn expand_env(raw: &str) -> String {
    let mut out = String::new();
    let mut rest = raw;
    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        if let Some(end) = after.find('%') {
            let name = &after[..end];
            if !name.is_empty() {
                if let Ok(val) = std::env::var(name) {
                    out.push_str(&val);
                    rest = &after[end + 1..];
                    continue;
                }
            }
        }
        out.push('%');
        rest = after;
    }
    out.push_str(rest);
    out
}

fn parse_app_names(text: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for part in text.split("},{") {
        let names = json_string_values(part, "Name");
        let ids = json_string_values(part, "AppID");
        if let (Some(name), Some(id)) = (names.first(), ids.first()) {
            map.insert(id.to_lowercase(), name.clone());
        }
    }
    map
}

fn json_string_values(text: &str, key: &str) -> Vec<String> {
    let pattern = format!("\"{key}\"");
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(pos) = rest.find(&pattern) {
        let after_key = &rest[pos + pattern.len()..];
        let trimmed = after_key.trim_start();
        if !trimmed.starts_with(':') {
            rest = if after_key.is_empty() { "" } else { &after_key[1..] };
            continue;
        }
        let after_colon = trimmed[1..].trim_start();
        if !after_colon.starts_with('"') {
            rest = after_colon;
            continue;
        }
        let body = &after_colon[1..];
        let (raw, consumed) = take_json_string(body);
        out.push(json_unescape(&raw));
        rest = if consumed <= body.len() { &body[consumed..] } else { "" };
    }
    out
}

fn take_json_string(s: &str) -> (String, usize) {
    let mut raw = String::new();
    let mut chars = s.char_indices();
    while let Some((idx, c)) = chars.next() {
        if c == '\\' {
            raw.push('\\');
            if let Some((_, n)) = chars.next() {
                raw.push(n);
                if n == 'u' {
                    for _ in 0..4 {
                        if let Some((_, h)) = chars.next() {
                            raw.push(h);
                        }
                    }
                }
            }
        } else if c == '"' {
            return (raw, idx + c.len_utf8());
        } else {
            raw.push(c);
        }
    }
    (raw, s.len())
}

fn json_unescape(raw: &str) -> String {
    let mut out = String::new();
    let mut chars = raw.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('\\') => out.push('\\'),
            Some('"') => out.push('"'),
            Some('/') => out.push('/'),
            Some('n') => out.push('\n'),
            Some('u') => {
                let hex: String = chars.by_ref().take(4).collect();
                if let Ok(v) = u32::from_str_radix(&hex, 16) {
                    if let Some(ch) = char::from_u32(v) {
                        out.push(ch);
                    }
                }
            }
            Some(other) => out.push(other),
            None => {}
        }
    }
    out
}
