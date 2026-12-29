//! 非侵入式 GitHub Releases 检查更新、SHA256 校验与单文件自替换模块。
//!
//! 设计原则：
//! - 绝不静默自动下载或自动替换；仅在用户明确点击「立即下载并更新」后才开始下载。
//! - 通过系统自带 PowerShell 发起 HTTPS 请求（自动复用系统 TLS 与代理设置），不引入额外网络依赖。
//! - 下载后严格校验 Release 附带的 `kite.exe.sha256`，校验不通过立即丢弃临时文件。
//! - 原地替换失败或当前目录不可写时，完整回滚并引导用户前往 GitHub Release 页面手动下载。

use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

use crate::hook::WM_KITE_QUIT;
use crate::topbar_webview::{obj_get, parse_json, JsonVal};

pub const GITHUB_REPO: &str = "amor16/Kite";
pub const RELEASES_PAGE_URL: &str = "https://github.com/amor16/Kite/releases/latest";
pub const WM_KITE_UPDATE_STATE: u32 = 0x8000 + 25;

const CREATE_NO_WINDOW: u32 = 0x08000000;
const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReleaseInfo {
    pub tag: String,
    pub version: String,
    pub name: String,
    pub body: String,
    pub html_url: String,
    pub exe_url: String,
    pub exe_size: u64,
    pub sha_url: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UpdatePhase {
    Idle,
    Checking,
    UpToDate,
    Available,
    Downloading { downloaded: u64, total: u64 },
    Verifying,
    Replacing,
    Error { message: String },
}

#[derive(Clone, Debug)]
struct UpdateState {
    phase: UpdatePhase,
    release: Option<ReleaseInfo>,
    manual: bool,
}

impl Default for UpdateState {
    fn default() -> Self {
        Self {
            phase: UpdatePhase::Idle,
            release: None,
            manual: false,
        }
    }
}

static STATE: OnceLock<Mutex<UpdateState>> = OnceLock::new();
static CHECK_BUSY: AtomicBool = AtomicBool::new(false);
static APPLY_BUSY: AtomicBool = AtomicBool::new(false);
static NOTIFY_HWND: AtomicIsize = AtomicIsize::new(0);
static QUIT_HWND: AtomicIsize = AtomicIsize::new(0);

fn state_slot() -> &'static Mutex<UpdateState> {
    STATE.get_or_init(|| Mutex::new(UpdateState::default()))
}

pub fn set_hwnds(panel_hwnd: isize, topbar_hwnd: isize) {
    if panel_hwnd != 0 {
        NOTIFY_HWND.store(panel_hwnd, Ordering::Relaxed);
    }
    if topbar_hwnd != 0 {
        QUIT_HWND.store(topbar_hwnd, Ordering::Relaxed);
    }
}

fn notify_ui() {
    let raw = NOTIFY_HWND.load(Ordering::Relaxed);
    if raw != 0 {
        unsafe {
            let _ = PostMessageW(
                HWND(raw as *mut _),
                WM_KITE_UPDATE_STATE,
                WPARAM(0),
                LPARAM(0),
            );
        }
    }
}

/// 启动时清理上次自替换遗留的 `.old` 或 `.tmp` 文件。
pub fn cleanup_old_binary() {
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    let Some(dir) = exe.parent() else {
        return;
    };
    let old_path = old_exe_path(&exe);
    if old_path.exists() {
        if let Err(e) = std::fs::remove_file(&old_path) {
            crate::log(&format!("[updater] cleanup old exe failed: {e}"));
        } else {
            crate::log(&format!("[updater] cleaned up {}", old_path.display()));
        }
    }
    let tmp_path = dir.join("kite.update.tmp");
    if tmp_path.exists() {
        let _ = std::fs::remove_file(&tmp_path);
    }
    let sha_path = dir.join("kite.update.sha256");
    if sha_path.exists() {
        let _ = std::fs::remove_file(&sha_path);
    }
}

fn old_exe_path(exe: &Path) -> PathBuf {
    let file_name = exe
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("kite.exe");
    exe.with_file_name(format!("{file_name}.old"))
}

/// 若当前已检测到新版本，返回其 tag 与 Release URL（供托盘菜单与兜底跳转）。
pub fn available_release_tag_and_url() -> Option<(String, String)> {
    let guard = state_slot().lock().ok()?;
    let rel = guard.release.as_ref()?;
    match guard.phase {
        UpdatePhase::Available
        | UpdatePhase::Downloading { .. }
        | UpdatePhase::Verifying
        | UpdatePhase::Replacing
        | UpdatePhase::Error { .. } => Some((rel.tag.clone(), rel.html_url.clone())),
        _ => None,
    }
}

pub fn release_html_url() -> String {
    state_slot()
        .lock()
        .ok()
        .and_then(|g| g.release.as_ref().map(|r| r.html_url.clone()))
        .filter(|u| !u.is_empty())
        .unwrap_or_else(|| RELEASES_PAGE_URL.to_string())
}

/// 后台检查 GitHub 最新 Release。`manual == false` 时出错保持静默，不打扰用户。
pub fn check_async(manual: bool) {
    if CHECK_BUSY.swap(true, Ordering::AcqRel) {
        return;
    }
    if manual {
        if let Ok(mut st) = state_slot().lock() {
            st.phase = UpdatePhase::Checking;
            st.manual = true;
        }
        notify_ui();
    }

    std::thread::spawn(move || {
        let res = fetch_latest_release();
        match res {
            Ok(info) => {
                let newer = is_newer_version(CURRENT_VERSION, &info.tag);
                crate::log(&format!(
                    "[updater] checked latest={} current={} newer={} manual={manual}",
                    info.tag, CURRENT_VERSION, newer
                ));
                if let Ok(mut st) = state_slot().lock() {
                    st.manual = manual;
                    if newer {
                        st.phase = UpdatePhase::Available;
                        st.release = Some(info);
                    } else {
                        st.release = None;
                        st.phase = if manual {
                            UpdatePhase::UpToDate
                        } else {
                            UpdatePhase::Idle
                        };
                    }
                }
                notify_ui();
            }
            Err(err) => {
                crate::log(&format!("[updater] check failed (manual={manual}): {err}"));
                if manual {
                    if let Ok(mut st) = state_slot().lock() {
                        st.manual = true;
                        st.phase = UpdatePhase::Error { message: err };
                    }
                    notify_ui();
                }
            }
        }
        CHECK_BUSY.store(false, Ordering::Release);
    });
}

/// 用户明确同意后，启动后台下载、SHA256 校验、原地自替换并重启 Kite。
pub fn start_download_and_apply() {
    if APPLY_BUSY.swap(true, Ordering::AcqRel) {
        return;
    }
    let release = match state_slot().lock() {
        Ok(g) => g.release.clone(),
        Err(_) => None,
    };
    let Some(rel) = release else {
        APPLY_BUSY.store(false, Ordering::Release);
        return;
    };
    if rel.exe_url.is_empty() {
        set_error("该版本未提供 kite.exe 下载文件，请前往 GitHub Release 页面手动下载。");
        APPLY_BUSY.store(false, Ordering::Release);
        return;
    }
    if rel.sha_url.is_empty() {
        set_error("该版本缺少 SHA256 校验文件，为确保安全请前往 GitHub Release 页面手动下载。");
        APPLY_BUSY.store(false, Ordering::Release);
        return;
    }

    std::thread::spawn(move || {
        let result = download_verify_and_replace(&rel);
        if let Err(err) = result {
            crate::log(&format!("[updater] apply failed: {err}"));
            set_error(&err);
            APPLY_BUSY.store(false, Ordering::Release);
            return;
        }
        // 已成功拉起新进程，优雅退出当前旧进程
        APPLY_BUSY.store(false, Ordering::Release);
        let quit_raw = QUIT_HWND.load(Ordering::Relaxed);
        if quit_raw != 0 {
            unsafe {
                let _ = PostMessageW(
                    HWND(quit_raw as *mut _),
                    WM_KITE_QUIT,
                    WPARAM(0),
                    LPARAM(0),
                );
            }
        }
    });
}

fn set_error(msg: &str) {
    if let Ok(mut st) = state_slot().lock() {
        st.phase = UpdatePhase::Error {
            message: msg.to_string(),
        };
    }
    notify_ui();
}

fn ensure_dir_writable(dir: &Path) -> Result<(), String> {
    let probe = dir.join(".kite-write-test.tmp");
    std::fs::write(&probe, b"ok")
        .map_err(|_| "当前安装目录没有写入权限，请点击「前往浏览器下载」手动覆盖。".to_string())?;
    let _ = std::fs::remove_file(&probe);
    Ok(())
}

fn download_verify_and_replace(rel: &ReleaseInfo) -> Result<(), String> {
    let current_exe = std::env::current_exe()
        .map_err(|e| format!("无法获取当前程序路径：{e}"))?;
    let dir = current_exe
        .parent()
        .ok_or_else(|| "无法确定程序所在目录".to_string())?;
    ensure_dir_writable(dir)?;

    let tmp_exe = dir.join("kite.update.tmp");
    let tmp_sha = dir.join("kite.update.sha256");
    let _ = std::fs::remove_file(&tmp_exe);
    let _ = std::fs::remove_file(&tmp_sha);

    if let Ok(mut st) = state_slot().lock() {
        st.phase = UpdatePhase::Downloading {
            downloaded: 0,
            total: rel.exe_size,
        };
    }
    notify_ui();

    // 1) 下载 kite.exe.sha256
    download_file_via_ps(&rel.sha_url, &tmp_sha)
        .map_err(|e| format!("下载校验文件失败：{e}"))?;
    let sha_text = std::fs::read_to_string(&tmp_sha)
        .map_err(|e| format!("读取校验文件失败：{e}"))?;
    let _ = std::fs::remove_file(&tmp_sha);
    let expected_sha = parse_sha256_text(&sha_text)
        .ok_or_else(|| "校验文件格式异常，已中止自动更新。".to_string())?;

    // 2) 下载 kite.exe（同时启动低开销进度轮询线程）
    let done = Arc::new(AtomicBool::new(false));
    let done_clone = Arc::clone(&done);
    let tmp_poll = tmp_exe.clone();
    let total = rel.exe_size;
    let poll_handle = std::thread::spawn(move || {
        let mut last_bytes = 0u64;
        while !done_clone.load(Ordering::Acquire) {
            if let Ok(meta) = std::fs::metadata(&tmp_poll) {
                let bytes = meta.len();
                if bytes != last_bytes {
                    last_bytes = bytes;
                    if let Ok(mut st) = state_slot().lock() {
                        st.phase = UpdatePhase::Downloading {
                            downloaded: bytes,
                            total,
                        };
                    }
                    notify_ui();
                }
            }
            std::thread::sleep(Duration::from_millis(180));
        }
    });

    let dl_res = download_file_via_ps(&rel.exe_url, &tmp_exe);
    done.store(true, Ordering::Release);
    let _ = poll_handle.join();

    if let Err(e) = dl_res {
        let _ = std::fs::remove_file(&tmp_exe);
        return Err(format!("下载新版本失败：{e}"));
    }

    // 3) 校验 SHA256
    if let Ok(mut st) = state_slot().lock() {
        st.phase = UpdatePhase::Verifying;
    }
    notify_ui();

    let actual_sha = match compute_sha256_via_ps(&tmp_exe) {
        Ok(h) => h,
        Err(e) => {
            let _ = std::fs::remove_file(&tmp_exe);
            return Err(format!("计算文件校验值失败：{e}"));
        }
    };
    if !actual_sha.eq_ignore_ascii_case(&expected_sha) {
        let _ = std::fs::remove_file(&tmp_exe);
        return Err("SHA256 校验未通过，文件可能损坏，已取消更新。".to_string());
    }
    crate::log(&format!("[updater] sha256 verified ok ({actual_sha})"));

    // 4) 原地重命名替换并拉起新版本
    if let Ok(mut st) = state_slot().lock() {
        st.phase = UpdatePhase::Replacing;
    }
    notify_ui();

    let old_exe = old_exe_path(&current_exe);
    if old_exe.exists() {
        let _ = std::fs::remove_file(&old_exe);
    }
    let backup_path = if old_exe.exists() {
        current_exe.with_file_name(format!(
            "kite.{}.old",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0)
        ))
    } else {
        old_exe
    };

    std::fs::rename(&current_exe, &backup_path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp_exe);
        format!("无法备份当前可执行文件：{e}")
    })?;

    if let Err(e) = std::fs::rename(&tmp_exe, &current_exe) {
        let _ = std::fs::rename(&backup_path, &current_exe);
        let _ = std::fs::remove_file(&tmp_exe);
        return Err(format!("替换新版本失败，已回滚：{e}"));
    }

    if let Err(e) = Command::new(&current_exe).arg("--post-update").spawn() {
        let _ = std::fs::remove_file(&current_exe);
        let _ = std::fs::rename(&backup_path, &current_exe);
        return Err(format!("启动新版本失败，已回滚：{e}"));
    }
    crate::log("[updater] new binary spawned with --post-update, exiting old process");
    Ok(())
}

fn fetch_latest_release() -> Result<ReleaseInfo, String> {
    let default_url = format!("https://api.github.com/repos/{GITHUB_REPO}/releases/latest");
    let url = std::env::var("KITE_UPDATE_MANIFEST_URL")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or(default_url);
    let ps_url = url.replace('\'', "''");
    let script = format!(
        r#"$ErrorActionPreference='Stop';
$ProgressPreference='SilentlyContinue';
[Console]::OutputEncoding=[System.Text.Encoding]::UTF8;
[Net.ServicePointManager]::SecurityProtocol=[Net.SecurityProtocolType]::Tls12;
$headers=@{{'User-Agent'='Kite/{CURRENT_VERSION}';'Accept'='application/vnd.github+json'}};
$r=Invoke-RestMethod -Uri '{ps_url}' -Headers $headers -TimeoutSec 15;
$exe=$r.assets | Where-Object {{ $_.name -eq 'kite.exe' }} | Select-Object -First 1;
$sha=$r.assets | Where-Object {{ $_.name -eq 'kite.exe.sha256' }} | Select-Object -First 1;
[PSCustomObject]@{{
  tag=[string]$r.tag_name;
  name=[string]$r.name;
  body=[string]$r.body;
  htmlUrl=[string]$r.html_url;
  exeUrl=if($exe){{[string]$exe.browser_download_url}}else{{''}};
  exeSize=if($exe){{[int64]$exe.size}}else{{0}};
  shaUrl=if($sha){{[string]$sha.browser_download_url}}else{{''}};
}} | ConvertTo-Json -Compress"#
    );

    let output = Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("无法启动 PowerShell：{e}"))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(if stderr.is_empty() {
            "请求 GitHub Release 接口失败".to_string()
        } else {
            stderr
        });
    }

    let raw = String::from_utf8_lossy(&output.stdout);
    parse_release_summary_json(raw.trim())
}

fn parse_release_summary_json(raw: &str) -> Result<ReleaseInfo, String> {
    let Some(JsonVal::Obj(obj)) = parse_json(raw) else {
        return Err("解析更新信息失败".to_string());
    };
    let get_str = |k: &str| match obj_get(&obj, k) {
        Some(JsonVal::Str(s)) => s.clone(),
        _ => String::new(),
    };
    let get_u64 = |k: &str| match obj_get(&obj, k) {
        Some(JsonVal::Num(n)) if *n >= 0.0 => *n as u64,
        _ => 0,
    };
    let tag = get_str("tag");
    if tag.trim().is_empty() {
        return Err("未找到有效版本号".to_string());
    }
    let version = tag.trim().trim_start_matches(['v', 'V']).to_string();
    let html_url = {
        let u = get_str("htmlUrl");
        if u.is_empty() {
            RELEASES_PAGE_URL.to_string()
        } else {
            u
        }
    };
    Ok(ReleaseInfo {
        tag,
        version,
        name: get_str("name"),
        body: get_str("body"),
        html_url,
        exe_url: get_str("exeUrl"),
        exe_size: get_u64("exeSize"),
        sha_url: get_str("shaUrl"),
    })
}

fn download_file_via_ps(url: &str, dest: &Path) -> Result<(), String> {
    let ps_url = url.replace('\'', "''");
    let ps_dest = dest.to_string_lossy().replace('\'', "''");
    let script = format!(
        r#"$ErrorActionPreference='Stop';
$ProgressPreference='SilentlyContinue';
[Net.ServicePointManager]::SecurityProtocol=[Net.SecurityProtocolType]::Tls12;
Invoke-WebRequest -Uri '{ps_url}' -OutFile '{ps_dest}' -Headers @{{'User-Agent'='Kite/{CURRENT_VERSION}'}} -TimeoutSec 120"#
    );
    let output = Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("无法启动下载进程：{e}"))?;
    if !output.status.success() {
        let err = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(if err.is_empty() {
            "下载失败".to_string()
        } else {
            err
        });
    }
    Ok(())
}

fn compute_sha256_via_ps(path: &Path) -> Result<String, String> {
    let ps_path = path.to_string_lossy().replace('\'', "''");
    let script = format!(
        "$ErrorActionPreference='Stop'; (Get-FileHash -LiteralPath '{ps_path}' -Algorithm SHA256).Hash.ToLower()"
    );
    let output = Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| e.to_string())?;
    if !output.status.success() {
        let err = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(err);
    }
    let hash = String::from_utf8_lossy(&output.stdout).trim().to_lowercase();
    if hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit()) {
        Ok(hash)
    } else {
        Err("无效的 SHA256 输出".to_string())
    }
}

/// 解析 `sha256sum` / `kite.exe.sha256` 文本中的第一个 64 位十六进制哈希值。
pub fn parse_sha256_text(text: &str) -> Option<String> {
    text.split_whitespace()
        .map(|tok| tok.trim_start_matches('\u{feff}'))
        .find(|tok| tok.len() == 64 && tok.bytes().all(|b| b.is_ascii_hexdigit()))
        .map(|s| s.to_lowercase())
}

/// 语义版本比较（如 `0.1.0` vs `v0.2.0`、`0.1.0` vs `0.1.1`）。
pub fn is_newer_version(current: &str, remote_tag: &str) -> bool {
    let Some(cur) = parse_semver(current) else {
        return false;
    };
    let Some(rem) = parse_semver(remote_tag) else {
        return false;
    };
    rem > cur
}

fn parse_semver(raw: &str) -> Option<(u32, u32, u32)> {
    let cleaned = raw
        .trim()
        .trim_start_matches(['v', 'V'])
        .split(['-', '+'])
        .next()?;
    let mut parts = cleaned.split('.');
    let major: u32 = parts.next()?.parse().ok()?;
    let minor: u32 = parts.next().unwrap_or("0").parse().ok()?;
    let patch: u32 = parts.next().unwrap_or("0").parse().ok()?;
    Some((major, minor, patch))
}

/// 序列化更新状态 JSON 推送给前端。
pub fn snapshot_json(skipped_tag: &str) -> String {
    let st = state_slot()
        .lock()
        .map(|g| g.clone())
        .unwrap_or_default();

    let (phase, downloaded, total, error_msg) = match &st.phase {
        UpdatePhase::Idle => ("idle", 0u64, 0u64, None),
        UpdatePhase::Checking => ("checking", 0, 0, None),
        UpdatePhase::UpToDate => ("up_to_date", 0, 0, None),
        UpdatePhase::Available => ("available", 0, 0, None),
        UpdatePhase::Downloading { downloaded, total } => {
            ("downloading", *downloaded, *total, None)
        }
        UpdatePhase::Verifying => ("verifying", 0, 0, None),
        UpdatePhase::Replacing => ("replacing", 0, 0, None),
        UpdatePhase::Error { message } => ("error", 0, 0, Some(message.as_str())),
    };

    let rel_json = match &st.release {
        Some(r) => format!(
            r#"{{"tag":{},"version":{},"name":{},"body":{},"htmlUrl":{},"exeSize":{}}}"#,
            crate::escape_json_str(&r.tag),
            crate::escape_json_str(&r.version),
            crate::escape_json_str(&r.name),
            crate::escape_json_str(&r.body),
            crate::escape_json_str(&r.html_url),
            r.exe_size
        ),
        None => "null".to_string(),
    };
    let err_json = match error_msg {
        Some(e) => crate::escape_json_str(e),
        None => "null".to_string(),
    };

    format!(
        r#"{{"type":"update_state","phase":"{phase}","currentVersion":"{CURRENT_VERSION}","skippedTag":{},"downloaded":{downloaded},"total":{total},"manual":{},"error":{err_json},"release":{rel_json}}}"#,
        crate::escape_json_str(skipped_tag),
        st.manual
    )
}

#[cfg(test)]
mod tests {
    use super::{is_newer_version, parse_release_summary_json, parse_sha256_text};

    #[test]
    fn compares_semver_tags() {
        assert!(is_newer_version("0.1.0", "v0.1.1"));
        assert!(is_newer_version("0.1.0", "v0.2.0"));
        assert!(is_newer_version("0.9.9", "1.0.0"));
        assert!(!is_newer_version("0.1.0", "v0.1.0"));
        assert!(!is_newer_version("0.2.0", "v0.1.9"));
        assert!(!is_newer_version("0.1.0", "v0.1.0-beta.1"));
    }

    #[test]
    fn parses_sha256_checksum_file() {
        let hex = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
        assert_eq!(parse_sha256_text(&format!("{hex}  kite.exe\r\n")).as_deref(), Some(hex));
        assert_eq!(parse_sha256_text(&format!("\u{feff}{}  kite.exe", hex.to_uppercase())).as_deref(), Some(hex));
        assert_eq!(parse_sha256_text("invalid"), None);
    }

    #[test]
    fn parses_release_summary_json() {
        let raw = r###"{"tag":"v0.2.0","name":"Kite v0.2.0","body":"## What's Changed\n- Fix Win10","htmlUrl":"https://github.com/amor16/Kite/releases/tag/v0.2.0","exeUrl":"https://example.com/kite.exe","exeSize":4567890,"shaUrl":"https://example.com/kite.exe.sha256"}"###;
        let info = parse_release_summary_json(raw).unwrap();
        assert_eq!(info.tag, "v0.2.0");
        assert_eq!(info.version, "0.2.0");
        assert_eq!(info.exe_size, 4567890);
        assert!(info.body.contains("Fix Win10"));
    }
}
