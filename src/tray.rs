//! Windows 最小化列表管理：合并代理实时托盘数据、定向补注册、图标提取与原地回调派发

use std::collections::{HashMap, HashSet};
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Foundation::{
    CloseHandle, ERROR_NO_MORE_ITEMS, ERROR_SUCCESS, HWND, LPARAM, POINT, WPARAM,
};
use windows::Win32::Graphics::Gdi::{
    DeleteObject, GetDC, GetDIBits, GetObjectW, ReleaseDC, BITMAP, BITMAPINFO, BITMAPINFOHEADER,
    BI_RGB, DIB_RGB_COLORS, HBITMAP,
};
use windows::Win32::Storage::FileSystem::FILE_FLAGS_AND_ATTRIBUTES;
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Registry::{
    RegCloseKey, RegEnumKeyExW, RegGetValueW, RegOpenKeyExW, HKEY, HKEY_CURRENT_USER, KEY_READ,
    RRF_RT_REG_DWORD, RRF_RT_REG_SZ,
};
use windows::Win32::System::Threading::{
    AttachThreadInput, GetCurrentProcessId, GetCurrentThreadId, OpenProcess,
    QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::Shell::{
    SHGetFileInfoW, NIN_SELECT, SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, DestroyIcon, EnumWindows, GetClassLongPtrW, GetCursorPos,
    GetForegroundWindow, GetIconInfo, GetWindowLongW, GetWindowTextLengthW,
    GetWindowThreadProcessId, IsIconic, IsWindow, IsWindowVisible, PostMessageW,
    SendMessageTimeoutW, SetForegroundWindow, ShowWindow, GCLP_HICON, GCLP_HICONSM, GWL_EXSTYLE,
    HICON, ICONINFO, ICON_BIG, ICON_SMALL2, SMTO_ABORTIFHUNG, SW_RESTORE, SW_SHOW, WM_CONTEXTMENU,
    WM_GETICON, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_RBUTTONDOWN, WM_RBUTTONUP,
    WS_EX_TOOLWINDOW,
};

/// 通知主面板隐藏的自定义消息
pub const WM_KITE_HIDE: u32 = 0x8000 + 3; // WM_APP + 3

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TrayClickKind {
    Left,
    Double,
    Right,
}

/// 提取后的预乘 BGRA 图标像素数据
#[derive(Clone)]
pub struct IconRgba {
    pub width: u32,
    pub height: u32,
    pub premul_bgra: Vec<u8>,
}

/// 底栏「最小化列表」单个应用项
#[derive(Clone)]
pub struct RunningAppIcon {
    pub name: String,
    pub exe_path: String,
    pub pid: u32,
    pub hwnd: Option<isize>,      // 已有可见/最小化主窗口（用于指示条与左键兜底还原）
    pub tray_hwnd: Option<isize>, // 注册托盘时使用的通知窗口（用于原生回调派发）
    pub uid: u32,
    pub callback_msg: u32,
    pub version: u32,
    pub is_minimized: bool,
    pub is_flashing: bool,
    pub icon: Option<IconRgba>,
}

static ICON_CACHE: OnceLock<Mutex<HashMap<String, Option<IconRgba>>>> = OnceLock::new();
static FLASHING_EXES: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
static STABLE_ORDER: OnceLock<Mutex<HashMap<String, u64>>> = OnceLock::new();
static NEXT_ORDER_SEQ: AtomicU64 = AtomicU64::new(1);
static LAST_RESYNC_BY_PID: OnceLock<Mutex<HashMap<u32, Instant>>> = OnceLock::new();

fn stable_order_key(exe_lower: &str) -> u64 {
    let map = STABLE_ORDER.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(mut guard) = map.lock() {
        if let Some(&seq) = guard.get(exe_lower) {
            return seq;
        }
        let seq = NEXT_ORDER_SEQ.fetch_add(1, Ordering::Relaxed);
        guard.insert(exe_lower.to_string(), seq);
        return seq;
    }
    u64::MAX
}

fn flashing_set() -> &'static Mutex<HashSet<String>> {
    FLASHING_EXES.get_or_init(|| Mutex::new(HashSet::new()))
}

fn wide(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
}

/// 获取指定 PID 对应进程的可执行文件完整路径
pub(crate) unsafe fn process_exe_path(pid: u32) -> Option<String> {
    let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
    let mut buf = [0u16; 1024];
    let mut size = buf.len() as u32;
    let ok = QueryFullProcessImageNameW(
        h,
        PROCESS_NAME_WIN32,
        PWSTR(buf.as_mut_ptr()),
        &mut size,
    )
    .is_ok();
    let _ = CloseHandle(h);
    if ok && size > 0 {
        Some(String::from_utf16_lossy(&buf[..size as usize]))
    } else {
        None
    }
}

/// 由 Shell Hook HSHELL_FLASH 标记窗口所在进程为消息闪烁状态
pub unsafe fn mark_hwnd_flashing(hwnd: HWND) {
    if hwnd.0.is_null() {
        return;
    }
    let mut pid: u32 = 0;
    GetWindowThreadProcessId(hwnd, Some(&mut pid));
    if pid == 0 || pid == GetCurrentProcessId() {
        return;
    }
    if let Some(exe) = process_exe_path(pid) {
        let low = exe.to_lowercase();
        if let Ok(mut guard) = flashing_set().lock() {
            if guard.insert(low.clone()) {
                crate::log(&format!("[flash] mark exe={}", low));
            }
        }
    }
}

/// 窗口被激活时清除对应进程的消息闪烁状态
pub unsafe fn clear_hwnd_flashing(hwnd: HWND) {
    if hwnd.0.is_null() {
        return;
    }
    let mut pid: u32 = 0;
    GetWindowThreadProcessId(hwnd, Some(&mut pid));
    if pid == 0 {
        return;
    }
    if let Some(exe) = process_exe_path(pid) {
        clear_exe_flashing(&exe);
    }
}

pub fn clear_exe_flashing(exe_path: &str) {
    let low = exe_path.to_lowercase();
    if let Ok(mut guard) = flashing_set().lock() {
        if guard.remove(&low) {
            crate::log(&format!("[flash] clear exe={}", low));
        }
    }
}

pub fn is_exe_flashing(exe_path: &str) -> bool {
    let low = exe_path.to_lowercase();
    flashing_set()
        .lock()
        .map(|g| g.contains(&low))
        .unwrap_or(false)
}

/// 枚举当前所有运行进程：返回 Vec<(pid, exe_path)>
unsafe fn collect_running_processes() -> Vec<(u32, String)> {
    let mut list = Vec::new();
    let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
        return list;
    };
    let mut entry = PROCESSENTRY32W {
        dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    if Process32FirstW(snap, &mut entry).is_ok() {
        loop {
            if entry.th32ProcessID > 4 {
                if let Some(p) = process_exe_path(entry.th32ProcessID) {
                    list.push((entry.th32ProcessID, p));
                }
            }
            if Process32NextW(snap, &mut entry).is_err() {
                break;
            }
        }
    }
    let _ = CloseHandle(snap);
    list
}

/// 展开 Win11 NotifyIconSettings 注册表中的 KnownFolder GUID 前缀
fn expand_known_folder_path(raw: &str) -> String {
    let upper = raw.to_uppercase();
    let mappings = [
        (
            "{6D809377-6AF0-444B-8957-A3773F02200E}",
            std::env::var("ProgramFiles").unwrap_or_else(|_| "C:\\Program Files".to_string()),
        ),
        (
            "{7C5A40EF-A0FB-4BFC-874A-C0F2E0B9FA8E}",
            std::env::var("ProgramFiles(x86)")
                .unwrap_or_else(|_| "C:\\Program Files (x86)".to_string()),
        ),
        (
            "{905E63B6-C1BF-494E-B29C-65B732D3D21A}",
            std::env::var("ProgramFiles(x86)")
                .unwrap_or_else(|_| "C:\\Program Files (x86)".to_string()),
        ),
        (
            "{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}",
            format!(
                "{}\\System32",
                std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".to_string())
            ),
        ),
        (
            "{F38BF404-1D43-42F2-9305-67DE0B28FC23}",
            std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".to_string()),
        ),
        (
            "{F1B32785-6FBA-4FCF-9D55-7B8E7F157091}",
            std::env::var("LOCALAPPDATA").unwrap_or_default(),
        ),
        (
            "{3EB685DB-65F9-4CF6-A03A-E3EF65729F3D}",
            std::env::var("APPDATA").unwrap_or_default(),
        ),
    ];

    for (guid, base) in mappings {
        if upper.starts_with(guid) && !base.is_empty() {
            let rest = &raw[guid.len()..];
            return format!("{}{}", base, rest);
        }
    }
    raw.to_string()
}

unsafe fn reg_read_sz(hkey: HKEY, value_name: &str) -> Option<String> {
    let w_name = wide(value_name);
    let mut bytes_len: u32 = 0;
    let err = RegGetValueW(
        hkey,
        PCWSTR::null(),
        PCWSTR(w_name.as_ptr()),
        RRF_RT_REG_SZ,
        None,
        None,
        Some(&mut bytes_len),
    );
    if err != ERROR_SUCCESS || bytes_len < 2 {
        return None;
    }
    let mut buf = vec![0u16; (bytes_len as usize / 2) + 1];
    let err2 = RegGetValueW(
        hkey,
        PCWSTR::null(),
        PCWSTR(w_name.as_ptr()),
        RRF_RT_REG_SZ,
        None,
        Some(buf.as_mut_ptr() as *mut _),
        Some(&mut bytes_len),
    );
    if err2 != ERROR_SUCCESS {
        return None;
    }
    let nul_pos = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    let s = String::from_utf16_lossy(&buf[..nul_pos]).trim().to_string();
    if s.is_empty() {
        None
    } else {
        Some(s)
    }
}

unsafe fn reg_read_dword(hkey: HKEY, value_name: &str) -> Option<u32> {
    let w_name = wide(value_name);
    let mut val: u32 = 0;
    let mut bytes_len: u32 = std::mem::size_of::<u32>() as u32;
    let err = RegGetValueW(
        hkey,
        PCWSTR::null(),
        PCWSTR(w_name.as_ptr()),
        RRF_RT_REG_DWORD,
        None,
        Some(&mut val as *mut _ as *mut _),
        Some(&mut bytes_len),
    );
    if err == ERROR_SUCCESS {
        Some(val)
    } else {
        None
    }
}

fn is_system_noise_exe(exe_lower: &str) -> bool {
    let fname = Path::new(exe_lower)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or(exe_lower);
    matches!(
        fname,
        "explorer.exe"
            | "monotificationux.exe"
            | "textinputhost.exe"
            | "shellhost.exe"
            | "searchhost.exe"
            | "securityhealthsystray.exe"
            | "sihost.exe"
            | "runtimebroker.exe"
            | "applicationframehost.exe"
            | "kite.exe"
    )
}

fn exe_stem_name(exe_path: &str) -> String {
    Path::new(exe_path)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("App")
        .to_string()
}

struct NotifySettingsIndex {
    hidden_tips: HashMap<String, String>, // exe_lower -> tooltip
    promoted_exes: HashSet<String>,       // IsPromoted == 1 已外露到任务栏的项
}

unsafe fn read_notify_settings_index() -> NotifySettingsIndex {
    let mut hidden_tips = HashMap::new();
    let mut promoted_candidates = HashSet::new();
    let root_path = wide("Control Panel\\NotifyIconSettings");
    let mut root_key = HKEY::default();
    if RegOpenKeyExW(
        HKEY_CURRENT_USER,
        PCWSTR(root_path.as_ptr()),
        0,
        KEY_READ,
        &mut root_key,
    ) != ERROR_SUCCESS
    {
        return NotifySettingsIndex {
            hidden_tips,
            promoted_exes: HashSet::new(),
        };
    }

    let mut idx = 0u32;
    let mut name_buf = [0u16; 256];
    loop {
        let mut name_len = name_buf.len() as u32;
        let err = RegEnumKeyExW(
            root_key,
            idx,
            PWSTR(name_buf.as_mut_ptr()),
            &mut name_len,
            None,
            PWSTR::null(),
            None,
            None,
        );
        idx += 1;
        if err == ERROR_NO_MORE_ITEMS {
            break;
        }
        if err != ERROR_SUCCESS {
            continue;
        }

        let mut sub_key = HKEY::default();
        if RegOpenKeyExW(
            root_key,
            PCWSTR(name_buf.as_ptr()),
            0,
            KEY_READ,
            &mut sub_key,
        ) == ERROR_SUCCESS
        {
            if let Some(raw_exe) = reg_read_sz(sub_key, "ExecutablePath") {
                let expanded = expand_known_folder_path(&raw_exe);
                let low = expanded.to_lowercase();
                if !is_system_noise_exe(&low) {
                    let promoted = reg_read_dword(sub_key, "IsPromoted").unwrap_or(0);
                    if promoted == 1 {
                        promoted_candidates.insert(low);
                    } else {
                        let tip = reg_read_sz(sub_key, "InitialTooltip")
                            .unwrap_or_else(|| exe_stem_name(&expanded));
                        hidden_tips.entry(low).or_insert(tip);
                    }
                }
            }
            let _ = RegCloseKey(sub_key);
        }
    }

    let _ = RegCloseKey(root_key);
    let promoted_exes: HashSet<String> = promoted_candidates
        .into_iter()
        .filter(|exe| !hidden_tips.contains_key(exe))
        .collect();
    NotifySettingsIndex {
        hidden_tips,
        promoted_exes,
    }
}

/// 启动期定向补注册：向当前正在运行的托盘应用顶层窗口定向投递 `TaskbarCreated`
pub fn resync_hidden_tray_apps() -> usize {
    unsafe {
        let idx = read_notify_settings_index();
        let procs = collect_running_processes();
        let mut target_pids = HashSet::new();

        for (pid, exe) in procs {
            let low = exe.to_lowercase();
            if idx.hidden_tips.contains_key(&low) || idx.promoted_exes.contains(&low) {
                target_pids.insert(pid);
            }
        }
        let sent = crate::tray_proxy::trigger_targeted_resync(&target_pids);
        crate::log(&format!(
            "[tray-resync] target_pids={} windows_notified={}",
            target_pids.len(),
            sent
        ));
        sent
    }
}

/// 按需对尚未捕获到 callback_msg 的进程 PID 定向补发 TaskbarCreated（带 5 秒冷却）
pub fn resync_missing_pids(pids: &[u32]) -> usize {
    if pids.is_empty() {
        return 0;
    }
    let cache = LAST_RESYNC_BY_PID.get_or_init(|| Mutex::new(HashMap::new()));
    let mut target_pids = HashSet::new();
    let now = Instant::now();
    if let Ok(mut guard) = cache.lock() {
        guard.retain(|_, ts| now.duration_since(*ts) < Duration::from_secs(60));
        for &pid in pids {
            if pid == 0 {
                continue;
            }
            let ready = match guard.get(&pid) {
                Some(ts) => now.duration_since(*ts) >= Duration::from_secs(5),
                None => true,
            };
            if ready {
                guard.insert(pid, now);
                target_pids.insert(pid);
            }
        }
    }
    if target_pids.is_empty() {
        return 0;
    }
    let sent = crate::tray_proxy::trigger_targeted_resync(&target_pids);
    crate::log(&format!(
        "[tray-resync-missing] target_pids={} windows_notified={}",
        target_pids.len(),
        sent
    ));
    sent
}

struct WindowMatchCtx<'a> {
    self_pid: u32,
    allowed_exes: &'a HashSet<String>,
    found: HashMap<String, (isize, bool)>,
}

unsafe extern "system" fn enum_tray_windows_proc(
    hwnd: HWND,
    lparam: LPARAM,
) -> windows::Win32::Foundation::BOOL {
    let ctx = &mut *(lparam.0 as *mut WindowMatchCtx<'_>);
    if !IsWindowVisible(hwnd).as_bool() {
        return true.into();
    }
    let ex_style = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
    if (ex_style & WS_EX_TOOLWINDOW.0) != 0 {
        return true.into();
    }
    if GetWindowTextLengthW(hwnd) <= 0 {
        return true.into();
    }

    let mut pid: u32 = 0;
    GetWindowThreadProcessId(hwnd, Some(&mut pid));
    if pid == 0 || pid == ctx.self_pid {
        return true.into();
    }

    if let Some(exe) = process_exe_path(pid) {
        let low = exe.to_lowercase();
        if ctx.allowed_exes.contains(&low) {
            let is_min = IsIconic(hwnd).as_bool();
            match ctx.found.get(&low) {
                None => {
                    ctx.found.insert(low, (hwnd.0 as isize, is_min));
                }
                Some((_, prev_min)) if !*prev_min && is_min => {
                    ctx.found.insert(low, (hwnd.0 as isize, is_min));
                }
                _ => {}
            }
        }
    }
    true.into()
}

/// 将 Win32 HICON 转换为预乘 BGRA 像素数据
pub(crate) unsafe fn hicon_to_premul_bgra(hicon: HICON) -> Option<IconRgba> {
    if hicon.0.is_null() {
        return None;
    }

    let mut ii = ICONINFO::default();
    if GetIconInfo(hicon, &mut ii).is_err() {
        return None;
    }

    let res = (|| -> Option<IconRgba> {
        let target_bmp: HBITMAP = if !ii.hbmColor.0.is_null() {
            ii.hbmColor
        } else {
            ii.hbmMask
        };
        if target_bmp.0.is_null() {
            return None;
        }

        let mut bmp = BITMAP::default();
        if GetObjectW(
            target_bmp,
            std::mem::size_of::<BITMAP>() as i32,
            Some(&mut bmp as *mut _ as *mut _),
        ) == 0
        {
            return None;
        }

        let w = bmp.bmWidth.max(1);
        let h = if !ii.hbmColor.0.is_null() {
            bmp.bmHeight.abs().max(1)
        } else {
            (bmp.bmHeight.abs() / 2).max(1)
        };

        let screen_dc = GetDC(HWND::default());
        if screen_dc.0.is_null() {
            return None;
        }

        let mut bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };

        let byte_len = (w as usize) * (h as usize) * 4;
        let mut pixels = vec![0u8; byte_len];
        let got = GetDIBits(
            screen_dc,
            target_bmp,
            0,
            h as u32,
            Some(pixels.as_mut_ptr() as *mut _),
            &mut bmi,
            DIB_RGB_COLORS,
        );

        if got == 0 {
            let _ = ReleaseDC(HWND::default(), screen_dc);
            return None;
        }

        let has_alpha = pixels.chunks_exact(4).any(|p| p[3] != 0);
        if !has_alpha {
            if !ii.hbmMask.0.is_null() && !ii.hbmColor.0.is_null() {
                let mut mask_pixels = vec![0u8; byte_len];
                let got_mask = GetDIBits(
                    screen_dc,
                    ii.hbmMask,
                    0,
                    h as u32,
                    Some(mask_pixels.as_mut_ptr() as *mut _),
                    &mut bmi,
                    DIB_RGB_COLORS,
                );
                if got_mask != 0 {
                    for (p, m) in pixels.chunks_exact_mut(4).zip(mask_pixels.chunks_exact(4)) {
                        p[3] = if m[0] >= 128 { 0 } else { 255 };
                    }
                } else {
                    for p in pixels.chunks_exact_mut(4) {
                        p[3] = 255;
                    }
                }
            } else {
                for p in pixels.chunks_exact_mut(4) {
                    p[3] = 255;
                }
            }
        }

        let _ = ReleaseDC(HWND::default(), screen_dc);

        for p in pixels.chunks_exact_mut(4) {
            let a = p[3] as u32;
            if a == 0 {
                p[0] = 0;
                p[1] = 0;
                p[2] = 0;
            } else if a < 255 {
                p[0] = ((p[0] as u32 * a + 127) / 255) as u8;
                p[1] = ((p[1] as u32 * a + 127) / 255) as u8;
                p[2] = ((p[2] as u32 * a + 127) / 255) as u8;
            }
        }

        Some(IconRgba {
            width: w as u32,
            height: h as u32,
            premul_bgra: pixels,
        })
    })();

    if !ii.hbmColor.0.is_null() {
        let _ = DeleteObject(ii.hbmColor);
    }
    if !ii.hbmMask.0.is_null() {
        let _ = DeleteObject(ii.hbmMask);
    }
    res
}

/// 从窗口或 exe 路径提取应用原生图标（带内存缓存）
unsafe fn get_or_extract_icon(hwnd: Option<isize>, exe_path: &str) -> Option<IconRgba> {
    let key = exe_path.to_lowercase();
    let cache = ICON_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(guard) = cache.lock() {
        if let Some(cached) = guard.get(&key) {
            return cached.clone();
        }
    }

    let mut extracted: Option<IconRgba> = None;

    if let Some(raw) = hwnd {
        let h = HWND(raw as *mut _);
        for (wp, gcl) in [(ICON_BIG as usize, GCLP_HICON), (ICON_SMALL2 as usize, GCLP_HICONSM)] {
            let mut msg_res: usize = 0;
            let _ = SendMessageTimeoutW(
                h,
                WM_GETICON,
                WPARAM(wp),
                LPARAM(0),
                SMTO_ABORTIFHUNG,
                40,
                Some(&mut msg_res),
            );
            if msg_res != 0 {
                if let Some(rgba) = hicon_to_premul_bgra(HICON(msg_res as *mut _)) {
                    extracted = Some(rgba);
                    break;
                }
            }
            let cls_icon = GetClassLongPtrW(h, gcl);
            if cls_icon != 0 {
                if let Some(rgba) = hicon_to_premul_bgra(HICON(cls_icon as *mut _)) {
                    extracted = Some(rgba);
                    break;
                }
            }
        }
    }

    if extracted.is_none() {
        let w_path = wide(exe_path);
        let mut sfi = SHFILEINFOW::default();
        let ret = SHGetFileInfoW(
            PCWSTR(w_path.as_ptr()),
            FILE_FLAGS_AND_ATTRIBUTES(0),
            Some(&mut sfi),
            std::mem::size_of::<SHFILEINFOW>() as u32,
            SHGFI_ICON | SHGFI_LARGEICON,
        );
        if ret != 0 && !sfi.hIcon.0.is_null() {
            extracted = hicon_to_premul_bgra(sfi.hIcon);
            let _ = DestroyIcon(sfi.hIcon);
        }
    }

    if let Ok(mut guard) = cache.lock() {
        if guard.len() > 128 {
            guard.clear();
        }
        guard.insert(key, extracted.clone());
    }
    extracted
}

/// 合并代理实时托盘数据与活跃进程，生成当前「最小化列表」（最多 18 项）
pub fn collect_running_apps() -> Vec<RunningAppIcon> {
    unsafe {
        let settings = read_notify_settings_index();
        let procs = collect_running_processes();
        let live_items = crate::tray_proxy::snapshot_items();

        let mut running_by_exe: HashMap<String, (u32, String)> = HashMap::new();
        for (pid, exe) in procs {
            let low = exe.to_lowercase();
            running_by_exe.entry(low).or_insert((pid, exe));
        }

        let mut entries: Vec<RunningAppIcon> = Vec::new();
        let mut seen_exes: HashSet<String> = HashSet::new();

        // 1) 优先消费透明代理实时截获的托盘项（含完整 callback_msg, version, 实时动态图标）
        for item in live_items {
            if item.hidden || item.exe_path.is_empty() {
                continue;
            }
            let low = item.exe_path.to_lowercase();
            if is_system_noise_exe(&low) || settings.promoted_exes.contains(&low) {
                continue;
            }
            if !seen_exes.insert(low.clone()) {
                continue;
            }

            let name = if !item.tip.is_empty() {
                item.tip.clone()
            } else if let Some(t) = settings.hidden_tips.get(&low) {
                t.clone()
            } else {
                exe_stem_name(&item.exe_path)
            };

            let flashing = item.is_flashing || is_exe_flashing(&item.exe_path);
            entries.push(RunningAppIcon {
                name,
                exe_path: item.exe_path,
                pid: item.pid,
                hwnd: None,
                tray_hwnd: Some(item.hwnd),
                uid: item.uid,
                callback_msg: item.callback_msg,
                version: item.version,
                is_minimized: false,
                is_flashing: flashing,
                icon: item.icon,
            });
        }

        // 2) 对尚未补注册或使用 HWND_MESSAGE 的隐藏托盘进程补充兜底条目
        for (low, tip) in &settings.hidden_tips {
            if seen_exes.contains(low) {
                continue;
            }
            if let Some((pid, real_exe)) = running_by_exe.get(low) {
                seen_exes.insert(low.clone());
                entries.push(RunningAppIcon {
                    name: tip.clone(),
                    exe_path: real_exe.clone(),
                    pid: *pid,
                    hwnd: None,
                    tray_hwnd: None,
                    uid: 0,
                    callback_msg: 0,
                    version: 0,
                    is_minimized: false,
                    is_flashing: is_exe_flashing(real_exe),
                    icon: None,
                });
            }
        }

        // 先按 exe_path 小写确定性预排序，保证首次同时发现的应用分配稳定序号时不受 HashMap 随机种子影响
        entries.sort_by(|a, b| {
            a.exe_path
                .to_lowercase()
                .cmp(&b.exe_path.to_lowercase())
        });
        entries.sort_by_key(|e| stable_order_key(&e.exe_path.to_lowercase()));
        entries.truncate(18);

        let target_exes: HashSet<String> = entries
            .iter()
            .map(|e| e.exe_path.to_lowercase())
            .collect();

        // 3) 匹配顶层窗口状态与兜底图标
        let mut w_ctx = WindowMatchCtx {
            self_pid: GetCurrentProcessId(),
            allowed_exes: &target_exes,
            found: HashMap::new(),
        };
        let _ = EnumWindows(
            Some(enum_tray_windows_proc),
            LPARAM(&mut w_ctx as *mut _ as isize),
        );

        for entry in &mut entries {
            let low = entry.exe_path.to_lowercase();
            if let Some(&(h, min)) = w_ctx.found.get(&low) {
                entry.hwnd = Some(h);
                entry.is_minimized = min;
            }
            if entry.icon.is_none() {
                entry.icon = get_or_extract_icon(entry.hwnd, &entry.exe_path);
            }
        }

        entries
    }
}

/// 强制将指定已有窗口拉起至前台（不新开窗口）
unsafe fn bring_window_to_front(target: HWND) {
    if IsIconic(target).as_bool() {
        let _ = ShowWindow(target, SW_RESTORE);
    } else {
        let _ = ShowWindow(target, SW_SHOW);
    }
    let fg = GetForegroundWindow();
    let fg_tid = GetWindowThreadProcessId(fg, None);
    let my_tid = GetCurrentThreadId();
    let attached = if fg_tid != 0 && fg_tid != my_tid {
        AttachThreadInput(my_tid, fg_tid, true).as_bool()
    } else {
        false
    };
    let _ = SetForegroundWindow(target);
    if attached {
        let _ = AttachThreadInput(my_tid, fg_tid, false);
    }
}

/// 直接向目标托盘窗口派发原生回调消息（在当前光标处原地弹出原生菜单或调起原窗口）
pub fn fire_tray_action(owner_hwnd_raw: isize, app: RunningAppIcon, kind: TrayClickKind) {
    if kind != TrayClickKind::Right {
        clear_exe_flashing(&app.exe_path);
        if let Some(th) = app.tray_hwnd {
            crate::tray_proxy::clear_item_flashing(th, app.uid);
        }
    }

    unsafe {
        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);

        if app.callback_msg != 0 {
            if let Some(th_raw) = app.tray_hwnd {
                let target_tray = HWND(th_raw as *mut _);
                if IsWindow(target_tray).as_bool() {
                    let _ = AllowSetForegroundWindow(app.pid);

                    let seq: &[u32] = match kind {
                        TrayClickKind::Right => &[WM_RBUTTONDOWN, WM_RBUTTONUP, WM_CONTEXTMENU],
                        TrayClickKind::Left => &[WM_LBUTTONDOWN, WM_LBUTTONUP, NIN_SELECT],
                        TrayClickKind::Double => {
                            &[WM_LBUTTONDOWN, WM_LBUTTONUP, WM_LBUTTONDBLCLK, WM_LBUTTONUP]
                        }
                    };

                    for &ev in seq {
                        let (w, l) = if app.version >= 4 {
                            let wx = (pt.x as i16) as u16 as usize;
                            let wy = (pt.y as i16) as u16 as usize;
                            let w_packed = wx | (wy << 16);
                            let l_packed =
                                ((ev as u16 as usize) | ((app.uid as u16 as usize) << 16)) as isize;
                            (w_packed, l_packed)
                        } else {
                            if ev == WM_CONTEXTMENU || ev == NIN_SELECT {
                                continue;
                            }
                            (app.uid as usize, ev as isize)
                        };
                        let _ = PostMessageW(
                            target_tray,
                            app.callback_msg,
                            WPARAM(w),
                            LPARAM(l),
                        );
                    }

                    crate::log(&format!(
                        "[tray-fire] {:?} app='{}' hwnd=0x{:X} uid={} cb=0x{:X} ver={} pos=({},{})",
                        match kind {
                            TrayClickKind::Left => "Left",
                            TrayClickKind::Double => "Double",
                            TrayClickKind::Right => "Right",
                        },
                        app.name,
                        th_raw,
                        app.uid,
                        app.callback_msg,
                        app.version,
                        pt.x,
                        pt.y
                    ));

                    // 左键/双击后短延时兜底：若目标仍未到前台且有已知可见/最小化窗口，直接还原拉到前台
                    if kind != TrayClickKind::Right {
                        std::thread::spawn(move || {
                            std::thread::sleep(Duration::from_millis(260));
                            let fg = GetForegroundWindow();
                            let mut fg_pid = 0u32;
                            if !fg.0.is_null() {
                                GetWindowThreadProcessId(fg, Some(&mut fg_pid));
                            }
                            if fg_pid != app.pid {
                                if let Some(win_raw) = app.hwnd {
                                    let win_h = HWND(win_raw as *mut _);
                                    if IsWindow(win_h).as_bool() {
                                        bring_window_to_front(win_h);
                                    }
                                }
                            }
                            let owner = HWND(owner_hwnd_raw as *mut _);
                            if !owner.0.is_null() {
                                let _ = PostMessageW(owner, WM_KITE_HIDE, WPARAM(0), LPARAM(0));
                            }
                        });
                    }
                    return;
                }
            }
        }

        // 兜底：若该项尚未捕获到 callback_msg（如启动前注册且未响应补注册）
        if kind != TrayClickKind::Right {
            if let Some(win_raw) = app.hwnd {
                let target = HWND(win_raw as *mut _);
                if IsWindow(target).as_bool() {
                    let owner = HWND(owner_hwnd_raw as *mut _);
                    if !owner.0.is_null() {
                        let _ = PostMessageW(owner, WM_KITE_HIDE, WPARAM(0), LPARAM(0));
                    }
                    bring_window_to_front(target);
                }
            }
        }
    }
}
