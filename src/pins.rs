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
    let layout_json = dir.join("start-layout.json");
    let layout_xml = dir.join("start-layout.xml");
    let apps = dir.join("start-apps.json");
    let script = format!(
        r#"$ErrorActionPreference='Stop';
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8;
$build = [Environment]::OSVersion.Version.Build;
if ($build -ge 22000) {{
    Export-StartLayout -Path '{}';
    'FORMAT=JSON';
}} else {{
    Export-StartLayout -Path '{}';
    'FORMAT=XML';
}}
Get-StartApps | ConvertTo-Json -Compress | Set-Content -LiteralPath '{}' -Encoding UTF8;
'OK'"#,
        ps_quote(&layout_json),
        ps_quote(&layout_xml),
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
        // 即使导出布局失败（如 Win10 组策略/权限限制），仍返回空数组以触发默认常用应用兜底
        return Some(Vec::new());
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    let layout_path = if stdout.contains("FORMAT=XML") {
        &layout_xml
    } else if stdout.contains("FORMAT=JSON") {
        &layout_json
    } else if layout_xml.exists() && !layout_json.exists() {
        &layout_xml
    } else {
        &layout_json
    };
    let layout_text = read_text(layout_path);
    let apps_text = read_text(&apps);
    let names = parse_app_names(&apps_text);
    let pins = parse_start_layout_pins(&layout_text, &names);
    crate::log(&format!(
        "[pins] start menu pins={} (format={})",
        pins.len(),
        if layout_text.trim_start().starts_with('<') {
            "xml"
        } else {
            "json"
        }
    ));
    Some(pins)
}

/// 根据内容自动按 XML（Windows 10）或 JSON（Windows 11）解析开始菜单固定项。
pub(crate) fn parse_start_layout_pins(
    layout_text: &str,
    names: &HashMap<String, String>,
) -> Vec<StartPin> {
    if layout_text.trim_start().starts_with('<') {
        parse_xml_start_pins(layout_text, names)
    } else {
        parse_json_start_pins(layout_text, names)
    }
}

fn parse_json_start_pins(layout_text: &str, names: &HashMap<String, String>) -> Vec<StartPin> {
    let mut pins = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for raw in json_string_values(layout_text, "desktopAppLink") {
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
    for raw in json_string_values(layout_text, "packagedAppId") {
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
    pins
}

/// 解析 Windows 10 `Export-StartLayout` 输出的 XML 格式固定项：
/// - `DesktopApplicationLinkPath`（.lnk 快捷方式路径）
/// - `DesktopApplicationID`（桌面应用 ID）
/// - `AppUserModelID`（UWP / 商店应用 AUMID）
fn parse_xml_start_pins(xml_text: &str, names: &HashMap<String, String>) -> Vec<StartPin> {
    let mut pins = Vec::new();
    let mut seen = std::collections::HashSet::new();

    for raw in xml_attr_values(xml_text, "DesktopApplicationLinkPath") {
        let path = expand_env(&xml_unescape(&raw));
        if path.trim().is_empty() {
            continue;
        }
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

    for attr in ["DesktopApplicationID", "AppUserModelID"] {
        for raw in xml_attr_values(xml_text, attr) {
            let id = xml_unescape(&raw).trim().to_string();
            if id.is_empty() {
                continue;
            }
            let key = pkg_key(&id);
            if !seen.insert(key.clone()) {
                continue;
            }
            let name = names
                .get(&id.to_lowercase())
                .cloned()
                .unwrap_or_else(|| {
                    Path::new(&id)
                        .file_stem()
                        .map(|s| s.to_string_lossy().into_owned())
                        .filter(|s| !s.is_empty() && !s.contains('!'))
                        .unwrap_or_else(|| id.clone())
                });
            pins.push(StartPin {
                key,
                name,
                target: format!("shell:AppsFolder\\{id}"),
            });
        }
    }
    pins
}

fn xml_attr_values(xml: &str, attr: &str) -> Vec<String> {
    let mut out = Vec::new();
    let needle = format!("{attr}=");
    let mut rest = xml;
    while let Some(pos) = rest.find(&needle) {
        // 确保属性名前是空白或标签起点，避免部分匹配后缀
        if pos > 0 {
            let prev = rest.as_bytes()[pos - 1];
            if !prev.is_ascii_whitespace() && prev != b'<' {
                rest = &rest[pos + needle.len()..];
                continue;
            }
        }
        let after = rest[pos + needle.len()..].trim_start();
        let quote = match after.chars().next() {
            Some('"') => '"',
            Some('\'') => '\'',
            _ => {
                rest = after;
                continue;
            }
        };
        let body = &after[1..];
        if let Some(end) = body.find(quote) {
            out.push(body[..end].to_string());
            rest = &body[end + 1..];
        } else {
            break;
        }
    }
    out
}

fn xml_unescape(s: &str) -> String {
    s.replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
}

/// 当系统开始菜单无固定项或读取失败时，从已扫描的常用应用中挑选最多 10 项作为默认初始固定。
pub(crate) fn pick_default_pins(apps: &[crate::apps::InstalledApp]) -> Vec<StartPin> {
    const PRIORITY: &[&str] = &[
        "microsoft edge",
        "edge",
        "chrome",
        "google chrome",
        "firefox",
        "wechat",
        "微信",
        "qq",
        "feishu",
        "飞书",
        "dingtalk",
        "钉钉",
        "wps",
        "word",
        "excel",
        "powerpoint",
        "vscode",
        "visual studio code",
        "cursor",
        "notepad++",
        "netease",
        "网易云音乐",
        "spotify",
        "qq音乐",
        "steam",
        "7-zip",
        "clash",
        "notion",
        "obsidian",
    ];
    let mut picked: Vec<StartPin> = Vec::new();
    let mut seen = std::collections::HashSet::new();

    let push_app = |app: &crate::apps::InstalledApp,
                    picked: &mut Vec<StartPin>,
                    seen: &mut std::collections::HashSet<String>| {
        if picked.len() >= 10 {
            return;
        }
        let target = if !app.lnk_path.is_empty() {
            &app.lnk_path
        } else {
            &app.target
        };
        if target.trim().is_empty() {
            return;
        }
        let key = key_for_target(target);
        if seen.insert(key.clone()) {
            picked.push(StartPin {
                key,
                name: app.name.clone(),
                target: target.to_string(),
            });
        }
    };

    for kw in PRIORITY {
        for app in apps {
            if app.system {
                continue;
            }
            if app.name.to_lowercase().contains(kw) || app.target.to_lowercase().contains(kw) {
                push_app(app, &mut picked, &mut seen);
            }
        }
    }
    for app in apps {
        if app.system {
            continue;
        }
        push_app(app, &mut picked, &mut seen);
    }
    if picked.is_empty() {
        for app in apps {
            push_app(app, &mut picked, &mut seen);
        }
    }
    picked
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

pub(crate) fn parse_start_apps_list(text: &str) -> Vec<(String, String)> {
    let mut list = Vec::new();
    for part in text.split("},{") {
        let names = json_string_values(part, "Name");
        let ids = json_string_values(part, "AppID");
        if let (Some(name), Some(id)) = (names.first(), ids.first()) {
            list.push((name.clone(), id.clone()));
        }
    }
    list
}

fn parse_app_names(text: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for (name, id) in parse_start_apps_list(text) {
        map.insert(id.to_lowercase(), name);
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

#[cfg(test)]
mod tests {
    use super::{parse_start_layout_pins, pick_default_pins};
    use crate::apps::InstalledApp;
    use std::collections::HashMap;

    #[test]
    fn parses_win10_xml_start_layout() {
        let xml = r#"
<LayoutModificationTemplate xmlns:start="http://schemas.microsoft.com/Start/2014/StartLayout">
  <DefaultLayoutOverride>
    <StartLayoutCollection>
      <start:Group Name="常用">
        <start:DesktopApplicationTile Size="2x2" Column="0" Row="0" DesktopApplicationLinkPath="%ALLUSERSPROFILE%\Microsoft\Windows\Start Menu\Programs\Google Chrome.lnk" />
        <start:DesktopApplicationTile Size="2x2" Column="2" Row="0" DesktopApplicationID="Microsoft.VisualStudioCode" />
        <start:Tile Size="2x2" Column="4" Row="0" AppUserModelID="Microsoft.WindowsStore_8wekyb3d8bbwe!App" />
      </start:Group>
    </StartLayoutCollection>
  </DefaultLayoutOverride>
</LayoutModificationTemplate>
"#;
        let mut names = HashMap::new();
        names.insert(
            "microsoft.windowsstore_8wekyb3d8bbwe!app".to_string(),
            "Microsoft Store".to_string(),
        );
        names.insert(
            "microsoft.visualstudiocode".to_string(),
            "Visual Studio Code".to_string(),
        );

        let pins = parse_start_layout_pins(xml, &names);
        assert_eq!(pins.len(), 3);
        assert_eq!(pins[0].name, "Google Chrome");
        assert!(pins[0].key.starts_with("lnk:"));
        assert_eq!(pins[1].name, "Visual Studio Code");
        assert_eq!(pins[1].target, "shell:AppsFolder\\Microsoft.VisualStudioCode");
        assert_eq!(pins[2].name, "Microsoft Store");
        assert_eq!(
            pins[2].target,
            "shell:AppsFolder\\Microsoft.WindowsStore_8wekyb3d8bbwe!App"
        );
    }

    #[test]
    fn parses_win11_json_start_layout() {
        let json = r#"{"pinnedList":[{"desktopAppLink":"%APPDATA%\\Microsoft\\Windows\\Start Menu\\Programs\\Cursor.lnk"},{"packagedAppId":"OpenAI.Codex_2p2nqsd0c76g0!App"}]}"#;
        let mut names = HashMap::new();
        names.insert("openai.codex_2p2nqsd0c76g0!app".to_string(), "ChatGPT".to_string());
        let pins = parse_start_layout_pins(json, &names);
        assert_eq!(pins.len(), 2);
        assert_eq!(pins[0].name, "Cursor");
        assert_eq!(pins[1].name, "ChatGPT");
    }

    #[test]
    fn picks_default_pins_prioritizing_common_non_system_apps() {
        let apps = vec![
            InstalledApp {
                name: "Calculator".to_string(),
                lnk_path: "shell:AppsFolder\\calc".to_string(),
                target: "shell:AppsFolder\\calc".to_string(),
                section: 'C',
                sort_key: "calculator".to_string(),
                recent: false,
                system: true,
            },
            InstalledApp {
                name: "Random Tool".to_string(),
                lnk_path: "C:\\random.lnk".to_string(),
                target: "C:\\random.exe".to_string(),
                section: 'R',
                sort_key: "random".to_string(),
                recent: false,
                system: false,
            },
            InstalledApp {
                name: "Google Chrome".to_string(),
                lnk_path: "C:\\chrome.lnk".to_string(),
                target: "C:\\chrome.exe".to_string(),
                section: 'G',
                sort_key: "chrome".to_string(),
                recent: false,
                system: false,
            },
        ];
        let picked = pick_default_pins(&apps);
        assert_eq!(picked.len(), 2);
        assert_eq!(picked[0].name, "Google Chrome");
        assert_eq!(picked[1].name, "Random Tool");
    }
}
