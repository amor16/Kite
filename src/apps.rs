//! 开始菜单应用扫描：供「全部应用」按字母分组、筛选与固定

use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, SystemTime};

use windows::core::{Interface, PCWSTR};
use windows::Win32::Foundation::{HWND, INVALID_HANDLE_VALUE, LPARAM, SIZE, WAIT_FAILED, WAIT_OBJECT_0, WAIT_TIMEOUT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    DeleteObject, GetDC, GetDIBits, GetObjectW, ReleaseDC, BITMAP, BITMAPINFO, BITMAPINFOHEADER,
    BI_RGB, DIB_RGB_COLORS, HBITMAP,
};
use windows::Win32::Storage::FileSystem::{
    FindCloseChangeNotification, FindFirstChangeNotificationW, FindNextChangeNotification,
    FILE_FLAGS_AND_ATTRIBUTES, FILE_NOTIFY_CHANGE_DIR_NAME, FILE_NOTIFY_CHANGE_FILE_NAME,
    FILE_NOTIFY_CHANGE_LAST_WRITE,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, IPersistFile,
    STGM_READ,
};
use windows::Win32::System::Threading::{WaitForMultipleObjects, INFINITE};
use windows::Win32::UI::Controls::{IImageList, ILD_TRANSPARENT};
use windows::Win32::UI::Shell::{
    ExtractIconExW, IShellItemImageFactory, IShellLinkW, SHCreateItemFromParsingName,
    SHGetFileInfoW, SHGetImageList, ShellLink, SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON,
    SHGFI_SYSICONINDEX, SHIL_EXTRALARGE, SHIL_LARGE, SIIGBF_BIGGERSIZEOK, SIIGBF_ICONONLY,
    SIIGBF_RESIZETOFIT,
};
use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, PostMessageW, HICON};

use crate::tray::{hicon_to_premul_bgra, IconRgba};

pub const WM_KITE_APPS_READY: u32 = 0x8000 + 5;
pub const ICON_VIRTUAL_HOST: &str = "kite.icons.local";

/// 一条开始菜单快捷方式
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstalledApp {
    pub name: String,
    pub lnk_path: String,
    pub target: String,
    pub section: char,
    pub sort_key: String,
    pub recent: bool,
    pub system: bool,
}

pub fn section_rank(c: char) -> u8 {
    match c {
        'A'..='Z' => (c as u8) - b'A',
        _ => 26,
    }
}

pub fn letter_from_index(i: u8) -> char {
    if i >= 26 {
        '#'
    } else {
        (b'A' + i) as char
    }
}

fn wide(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
}

fn icon_cache() -> &'static Mutex<std::collections::HashMap<String, Option<IconRgba>>> {
    static CACHE: OnceLock<Mutex<std::collections::HashMap<String, Option<IconRgba>>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(std::collections::HashMap::new()))
}

fn icon_data_url_cache() -> &'static Mutex<std::collections::HashMap<String, Option<String>>> {
    static CACHE: OnceLock<Mutex<std::collections::HashMap<String, Option<String>>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(std::collections::HashMap::new()))
}

fn icon_url_cache() -> &'static Mutex<std::collections::HashMap<String, Option<String>>> {
    static CACHE: OnceLock<Mutex<std::collections::HashMap<String, Option<String>>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(std::collections::HashMap::new()))
}

fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0000_0100_0000_01B3);
    }
    h
}

pub fn icon_cache_dir() -> Result<String, String> {
    static DIR: OnceLock<Result<String, String>> = OnceLock::new();
    DIR.get_or_init(|| {
        let local = std::env::var("LOCALAPPDATA")
            .map_err(|e| format!("LOCALAPPDATA env missing: {e}"))?;
        let path = PathBuf::from(local).join("Kite").join("icon-cache");
        std::fs::create_dir_all(&path)
            .map_err(|e| format!("create icon-cache dir {:?} failed: {e}", path))?;
        let abs = std::fs::canonicalize(&path).unwrap_or(path);
        let s = abs.to_string_lossy();
        Ok(s.strip_prefix(r"\\?\").unwrap_or(&s).to_string())
    })
    .clone()
}

fn icon_file_name_for(path: &str) -> String {
    let norm = path.trim().replace('/', "\\").to_lowercase();
    format!("app_{:016x}.png", fnv1a_64(norm.as_bytes()))
}

/// 隐藏到后台时释放原生位图内存缓存，保留极小的虚拟主机 URL 索引表。
pub fn trim_memory_caches() {
    if let Ok(mut guard) = icon_cache().lock() {
        guard.clear();
        guard.shrink_to_fit();
    }
    if let Ok(mut guard) = icon_data_url_cache().lock() {
        guard.clear();
        guard.shrink_to_fit();
    }
}

fn lnk_stamp_cache(
) -> &'static Mutex<std::collections::HashMap<String, (u64, Option<SystemTime>)>> {
    static CACHE: OnceLock<Mutex<std::collections::HashMap<String, (u64, Option<SystemTime>)>>> =
        OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(std::collections::HashMap::new()))
}

fn invalidate_icon_cache(path: &str) {
    if let Ok(mut guard) = icon_cache().lock() {
        guard.remove(path);
    }
    if let Ok(mut guard) = icon_data_url_cache().lock() {
        guard.remove(path);
    }
    if let Ok(mut guard) = icon_url_cache().lock() {
        guard.remove(path);
    }
    if let Ok(dir) = icon_cache_dir() {
        let file = PathBuf::from(dir).join(icon_file_name_for(path));
        let _ = std::fs::remove_file(file);
    }
}

pub fn icon_is_cached(path: &str) -> bool {
    icon_cache()
        .lock()
        .ok()
        .map(|g| g.contains_key(path))
        .unwrap_or(false)
}

pub fn peek_icon(path: &str) -> Option<IconRgba> {
    icon_cache().lock().ok()?.get(path)?.clone()
}

pub fn icon_for(path: &str) -> Option<IconRgba> {
    if let Ok(guard) = icon_cache().lock() {
        if let Some(hit) = guard.get(path) {
            return hit.clone();
        }
    }
    let extracted = unsafe { extract_icon(path) };
    if let Ok(mut guard) = icon_cache().lock() {
        guard.insert(path.to_string(), extracted.clone());
    }
    extracted
}

/// 提取透明 PNG 并落盘到 `%LOCALAPPDATA%\Kite\icon-cache\`，返回虚拟主机短 URL。
/// 相比 DataURL 避免在 Rust 堆、JSON IPC 与双 WebView2 JS 堆之间反复拷贝数 MB Base64。
pub fn icon_url_for(path: &str) -> Option<String> {
    if path.trim().is_empty() {
        return None;
    }
    if let Ok(guard) = icon_url_cache().lock() {
        if let Some(hit) = guard.get(path) {
            return hit.clone();
        }
    }
    let dir = match icon_cache_dir() {
        Ok(d) => d,
        Err(_) => return icon_data_url_for(path),
    };
    let file_name = icon_file_name_for(path);
    let file_path = PathBuf::from(&dir).join(&file_name);
    let url = if file_path
        .metadata()
        .map(|m| m.is_file() && m.len() > 0)
        .unwrap_or(false)
    {
        Some(format!("https://{ICON_VIRTUAL_HOST}/{file_name}"))
    } else {
        // 先看原生内存缓存，未命中则直接提取而不必常驻塞满 icon_cache
        let extracted = peek_icon(path).or_else(|| unsafe { extract_icon(path) });
        extracted.and_then(|rgba| {
            let straight = unpremultiply_bgra_to_rgba(&rgba.premul_bgra);
            let png = encode_rgba_png(rgba.width, rgba.height, &straight)?;
            std::fs::write(&file_path, &png).ok()?;
            Some(format!("https://{ICON_VIRTUAL_HOST}/{file_name}"))
        })
    };
    if let Ok(mut guard) = icon_url_cache().lock() {
        guard.insert(path.to_string(), url.clone());
    }
    url
}

/// 提取无快捷方式箭头的透明 PNG DataURL（带内存缓存）。
pub fn icon_data_url_for(path: &str) -> Option<String> {
    if path.trim().is_empty() {
        return None;
    }
    if let Ok(guard) = icon_data_url_cache().lock() {
        if let Some(hit) = guard.get(path) {
            return hit.clone();
        }
    }
    let url = icon_for(path).and_then(|rgba| {
        let straight = unpremultiply_bgra_to_rgba(&rgba.premul_bgra);
        let png = encode_rgba_png(rgba.width, rgba.height, &straight)?;
        Some(format!("data:image/png;base64,{}", base64_encode(&png)))
    });
    if let Ok(mut guard) = icon_data_url_cache().lock() {
        guard.insert(path.to_string(), url.clone());
    }
    url
}

unsafe fn extract_icon(path: &str) -> Option<IconRgba> {
    let lower = path.to_lowercase();
    if lower.starts_with("shell:appsfolder\\") {
        return extract_shell_item_icon(path);
    }
    if lower.ends_with(".lnk") {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        if let Some((shell, persist)) = new_shell_link() {
            let w_lnk = wide(path);
            if persist.Load(PCWSTR(w_lnk.as_ptr()), STGM_READ).is_ok() {
                // 1) 优先读取快捷方式自身指定的图标位置，绕开系统快捷方式叠加箭头。
                let mut icon_buf = [0u16; 1024];
                let mut icon_idx: i32 = 0;
                if shell.GetIconLocation(&mut icon_buf, &mut icon_idx).is_ok() {
                    let end = icon_buf.iter().position(|&c| c == 0).unwrap_or(icon_buf.len());
                    let raw_icon = String::from_utf16_lossy(&icon_buf[..end]).trim().to_string();
                    let icon_path = expand_env_vars(&raw_icon);
                    if !icon_path.is_empty() && Path::new(&icon_path).is_file() {
                        if let Some(icon) = extract_icon_from_index(&icon_path, icon_idx) {
                            return Some(icon);
                        }
                    }
                }
                // 2) 其次解析快捷方式目标 .exe，直接从目标文件取图标。
                let target = resolve_target(&shell, &persist, Path::new(path));
                if !target.is_empty() && Path::new(&target).exists() {
                    if let Some(icon) = extract_sys_or_shgfi_icon(&target) {
                        return Some(icon);
                    }
                }
            }
        }
        // 3) 若未能解析出独立图标/目标文件，用 SHGFI_SYSICONINDEX + SHGetImageList（不带 SHGFI_LINKOVERLAY）。
        if let Some(icon) = extract_sys_imagelist_icon(path) {
            return Some(icon);
        }
    }
    extract_sys_or_shgfi_icon(path).or_else(|| extract_shell_item_icon(path))
}

/// 通过 `IShellItemImageFactory` 提取虚拟 Shell 项（如 `shell:AppsFolder\<AUMID>`）图标。
unsafe fn extract_shell_item_icon(parsing_name: &str) -> Option<IconRgba> {
    let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    let w_name = wide(parsing_name);
    let factory: IShellItemImageFactory =
        SHCreateItemFromParsingName(PCWSTR(w_name.as_ptr()), None).ok()?;
    let size = SIZE { cx: 64, cy: 64 };
    for flags in [
        SIIGBF_ICONONLY | SIIGBF_BIGGERSIZEOK,
        SIIGBF_ICONONLY | SIIGBF_RESIZETOFIT,
        SIIGBF_RESIZETOFIT,
    ] {
        if let Ok(hbm) = factory.GetImage(size, flags) {
            if !hbm.0.is_null() {
                let icon = hbitmap_to_premul_bgra(hbm);
                let _ = DeleteObject(hbm);
                if icon.is_some() {
                    return icon;
                }
            }
        }
    }
    None
}

unsafe fn hbitmap_to_premul_bgra(hbm: HBITMAP) -> Option<IconRgba> {
    if hbm.0.is_null() {
        return None;
    }
    let mut bmp = BITMAP::default();
    if GetObjectW(
        hbm,
        std::mem::size_of::<BITMAP>() as i32,
        Some(&mut bmp as *mut _ as *mut _),
    ) == 0
    {
        return None;
    }
    let w = bmp.bmWidth.max(1);
    let h = bmp.bmHeight.abs().max(1);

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

    let byte_len = (w as usize).checked_mul(h as usize)?.checked_mul(4)?;
    let mut pixels = vec![0u8; byte_len];
    let got = GetDIBits(
        screen_dc,
        hbm,
        0,
        h as u32,
        Some(pixels.as_mut_ptr() as *mut _),
        &mut bmi,
        DIB_RGB_COLORS,
    );
    let _ = ReleaseDC(HWND::default(), screen_dc);
    if got == 0 {
        return None;
    }

    let has_alpha = pixels.chunks_exact(4).any(|p| p[3] != 0);
    if !has_alpha {
        for p in pixels.chunks_exact_mut(4) {
            p[3] = 255;
        }
    } else {
        // 若存在 RGB 分量大于 Alpha，说明尚未预乘，按 straight BGRA 执行预乘
        let needs_premul = pixels
            .chunks_exact(4)
            .any(|p| p[0] > p[3] || p[1] > p[3] || p[2] > p[3]);
        for p in pixels.chunks_exact_mut(4) {
            let a = p[3] as u32;
            if a == 0 {
                p[0] = 0;
                p[1] = 0;
                p[2] = 0;
            } else if needs_premul && a < 255 {
                p[0] = ((p[0] as u32 * a + 127) / 255) as u8;
                p[1] = ((p[1] as u32 * a + 127) / 255) as u8;
                p[2] = ((p[2] as u32 * a + 127) / 255) as u8;
            }
        }
    }

    if !pixels.chunks_exact(4).any(|p| p[3] != 0) {
        return None;
    }

    Some(IconRgba {
        width: w as u32,
        height: h as u32,
        premul_bgra: pixels,
    })
}

unsafe fn extract_icon_from_index(file_path: &str, index: i32) -> Option<IconRgba> {
    let w_path = wide(file_path);
    let mut h_large = HICON::default();
    let count = ExtractIconExW(PCWSTR(w_path.as_ptr()), index, Some(&mut h_large), None, 1);
    if count > 0 && !h_large.0.is_null() {
        let icon = hicon_to_premul_bgra(h_large);
        let _ = DestroyIcon(h_large);
        return icon;
    }
    None
}

unsafe fn extract_sys_or_shgfi_icon(path: &str) -> Option<IconRgba> {
    if let Some(icon) = extract_sys_imagelist_icon(path) {
        return Some(icon);
    }
    extract_shgfi_icon(path)
}

unsafe fn extract_sys_imagelist_icon(path: &str) -> Option<IconRgba> {
    let w_path = wide(path);
    let mut sfi = SHFILEINFOW::default();
    let ret = SHGetFileInfoW(
        PCWSTR(w_path.as_ptr()),
        FILE_FLAGS_AND_ATTRIBUTES(0),
        Some(&mut sfi),
        std::mem::size_of::<SHFILEINFOW>() as u32,
        SHGFI_SYSICONINDEX | SHGFI_LARGEICON,
    );
    if ret == 0 {
        return None;
    }
    for list_id in [SHIL_EXTRALARGE as i32, SHIL_LARGE as i32] {
        let Ok(list) = SHGetImageList::<IImageList>(list_id) else {
            continue;
        };
        if let Ok(hicon) = list.GetIcon(sfi.iIcon, ILD_TRANSPARENT.0) {
            if !hicon.0.is_null() {
                let icon = hicon_to_premul_bgra(hicon);
                let _ = DestroyIcon(hicon);
                if icon.is_some() {
                    return icon;
                }
            }
        }
    }
    None
}

unsafe fn extract_shgfi_icon(path: &str) -> Option<IconRgba> {
    let w_path = wide(path);
    let mut sfi = SHFILEINFOW::default();
    let ret = SHGetFileInfoW(
        PCWSTR(w_path.as_ptr()),
        FILE_FLAGS_AND_ATTRIBUTES(0),
        Some(&mut sfi),
        std::mem::size_of::<SHFILEINFOW>() as u32,
        SHGFI_ICON | SHGFI_LARGEICON,
    );
    if ret == 0 || sfi.hIcon.0.is_null() {
        return None;
    }
    let icon = hicon_to_premul_bgra(sfi.hIcon);
    let _ = DestroyIcon(sfi.hIcon);
    icon
}

fn expand_env_vars(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        if let Some(end) = after.find('%') {
            let key = &after[..end];
            if let Ok(val) = std::env::var(key) {
                out.push_str(&val);
            } else {
                out.push('%');
                out.push_str(key);
                out.push('%');
            }
            rest = &after[end + 1..];
        } else {
            out.push_str(&rest[start..]);
            rest = "";
            break;
        }
    }
    out.push_str(rest);
    out
}

fn unpremultiply_bgra_to_rgba(premul_bgra: &[u8]) -> Vec<u8> {
    let mut rgba = Vec::with_capacity(premul_bgra.len());
    for px in premul_bgra.chunks_exact(4) {
        let (b, g, r, a) = (px[0], px[1], px[2], px[3]);
        if a == 0 {
            rgba.extend_from_slice(&[0, 0, 0, 0]);
        } else if a == 255 {
            rgba.extend_from_slice(&[r, g, b, 255]);
        } else {
            let a16 = a as u16;
            let ur = ((r as u16 * 255 + a16 / 2) / a16).min(255) as u8;
            let ug = ((g as u16 * 255 + a16 / 2) / a16).min(255) as u8;
            let ub = ((b as u16 * 255 + a16 / 2) / a16).min(255) as u8;
            rgba.extend_from_slice(&[ur, ug, ub, a]);
        }
    }
    rgba
}

fn encode_rgba_png(width: u32, height: u32, rgba: &[u8]) -> Option<Vec<u8>> {
    if width == 0 || height == 0 {
        return None;
    }
    let row_bytes = (width as usize).checked_mul(4)?;
    let expected = row_bytes.checked_mul(height as usize)?;
    if rgba.len() != expected {
        return None;
    }

    let mut raw = Vec::with_capacity((row_bytes + 1) * height as usize);
    for row in rgba.chunks_exact(row_bytes) {
        raw.push(0); // Filter type 0 (None)
        raw.extend_from_slice(row);
    }

    let mut zlib = Vec::with_capacity(raw.len() + 32);
    zlib.extend_from_slice(&[0x78, 0x01]);
    let mut offset = 0usize;
    while offset < raw.len() {
        let chunk_len = (raw.len() - offset).min(65535);
        let is_last = offset + chunk_len == raw.len();
        zlib.push(if is_last { 0x01 } else { 0x00 });
        let len_u16 = chunk_len as u16;
        zlib.extend_from_slice(&len_u16.to_le_bytes());
        zlib.extend_from_slice(&(!len_u16).to_le_bytes());
        zlib.extend_from_slice(&raw[offset..offset + chunk_len]);
        offset += chunk_len;
    }
    zlib.extend_from_slice(&adler32(&raw).to_be_bytes());

    let mut out = Vec::with_capacity(8 + 25 + 12 + zlib.len() + 12);
    out.extend_from_slice(b"\x89PNG\r\n\x1a\n");

    let mut ihdr = [0u8; 13];
    ihdr[0..4].copy_from_slice(&width.to_be_bytes());
    ihdr[4..8].copy_from_slice(&height.to_be_bytes());
    ihdr[8] = 8; // bit depth
    ihdr[9] = 6; // RGBA
    write_png_chunk(&mut out, *b"IHDR", &ihdr);
    write_png_chunk(&mut out, *b"IDAT", &zlib);
    write_png_chunk(&mut out, *b"IEND", &[]);
    Some(out)
}

fn write_png_chunk(out: &mut Vec<u8>, tag: [u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(&tag);
    out.extend_from_slice(data);
    let crc = crc32_two(&tag, data);
    out.extend_from_slice(&crc.to_be_bytes());
}

fn adler32(data: &[u8]) -> u32 {
    const MOD: u32 = 65521;
    let mut a: u32 = 1;
    let mut b: u32 = 0;
    for &byte in data {
        a = (a + byte as u32) % MOD;
        b = (b + a) % MOD;
    }
    (b << 16) | a
}

fn crc32_two(head: &[u8], body: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in head.iter().chain(body.iter()) {
        crc ^= b as u32;
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

fn base64_encode(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((n >> 12) & 0x3F) as usize] as char);
        out.push(if chunk.len() > 1 {
            TABLE[((n >> 6) & 0x3F) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[(n & 0x3F) as usize] as char
        } else {
            '='
        });
    }
    out
}

static SCAN_READY: OnceLock<Mutex<Option<Vec<InstalledApp>>>> = OnceLock::new();
static SCAN_RUNNING: AtomicBool = AtomicBool::new(false);
static SCAN_PENDING: AtomicBool = AtomicBool::new(false);
static WATCHER_STARTED: AtomicBool = AtomicBool::new(false);
static PANEL_HWND: AtomicIsize = AtomicIsize::new(0);
static PENDING_REASON: OnceLock<Mutex<&'static str>> = OnceLock::new();

fn ready_slot() -> &'static Mutex<Option<Vec<InstalledApp>>> {
    SCAN_READY.get_or_init(|| Mutex::new(None))
}

fn pending_reason_slot() -> &'static Mutex<&'static str> {
    PENDING_REASON.get_or_init(|| Mutex::new("initial"))
}

/// 取出最近一次后台扫描结果；未完成或已被取走时返回 None。
pub fn take_ready() -> Option<Vec<InstalledApp>> {
    ready_slot().lock().ok()?.take()
}

/// 启动时执行首次扫描，并开启开始菜单目录变更监听。
pub fn start_scan(panel_hwnd: isize) {
    if panel_hwnd != 0 {
        PANEL_HWND.store(panel_hwnd, Ordering::Relaxed);
    }
    request_rescan(panel_hwnd, "initial");
    start_watcher(panel_hwnd);
}

/// 请求后台重新扫描开始菜单；若当前已有扫描在进行，会合并为扫完后再补扫一次。
pub fn request_rescan(panel_hwnd: isize, reason: &'static str) {
    if panel_hwnd != 0 {
        PANEL_HWND.store(panel_hwnd, Ordering::Relaxed);
    }
    if let Ok(mut r) = pending_reason_slot().lock() {
        *r = reason;
    }
    SCAN_PENDING.store(true, Ordering::Release);
    if SCAN_RUNNING
        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        return;
    }
    std::thread::spawn(move || loop {
        SCAN_PENDING.store(false, Ordering::Release);
        let reason = pending_reason_slot()
            .lock()
            .map(|g| *g)
            .unwrap_or("rescan");
        let started = std::time::Instant::now();
        let apps = unsafe { scan_start_menu() };
        let count = apps.len();
        if let Ok(mut slot) = ready_slot().lock() {
            *slot = Some(apps);
        }
        let hwnd = PANEL_HWND.load(Ordering::Relaxed);
        if hwnd != 0 {
            unsafe {
                let _ = PostMessageW(
                    HWND(hwnd as *mut _),
                    WM_KITE_APPS_READY,
                    WPARAM(0),
                    LPARAM(0),
                );
            }
        }
        crate::log(&format!(
            "[apps] scanned {} shortcuts in {}ms (reason={})",
            count,
            started.elapsed().as_millis(),
            reason
        ));

        if !SCAN_PENDING.load(Ordering::Acquire) {
            SCAN_RUNNING.store(false, Ordering::Release);
            if SCAN_PENDING.load(Ordering::Acquire)
                && SCAN_RUNNING
                    .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
                    .is_ok()
            {
                continue;
            }
            break;
        }
    });
}

fn start_menu_roots() -> Vec<PathBuf> {
    let mut roots: Vec<PathBuf> = Vec::new();
    if let Some(appdata) = std::env::var_os("APPDATA") {
        roots.push(
            PathBuf::from(appdata)
                .join("Microsoft")
                .join("Windows")
                .join("Start Menu")
                .join("Programs"),
        );
    }
    if let Some(programdata) = std::env::var_os("ProgramData") {
        roots.push(
            PathBuf::from(programdata)
                .join("Microsoft")
                .join("Windows")
                .join("Start Menu")
                .join("Programs"),
        );
    }
    roots
}

/// 监听两个开始菜单 Programs 目录的增删改（递归子目录），防抖 1.2s 后自动触发重扫。
fn start_watcher(panel_hwnd: isize) {
    if panel_hwnd != 0 {
        PANEL_HWND.store(panel_hwnd, Ordering::Relaxed);
    }
    if WATCHER_STARTED.swap(true, Ordering::AcqRel) {
        return;
    }
    std::thread::spawn(move || unsafe {
        let filter = FILE_NOTIFY_CHANGE_FILE_NAME
            | FILE_NOTIFY_CHANGE_DIR_NAME
            | FILE_NOTIFY_CHANGE_LAST_WRITE;
        let mut handles = Vec::new();
        let mut watched_paths = Vec::new();
        for root in start_menu_roots() {
            if !root.is_dir() {
                continue;
            }
            let w_root = wide(&root.to_string_lossy());
            match FindFirstChangeNotificationW(PCWSTR(w_root.as_ptr()), true, filter) {
                Ok(h) if h != INVALID_HANDLE_VALUE && !h.is_invalid() => {
                    watched_paths.push(root);
                    handles.push(h);
                }
                Ok(_) => {
                    crate::log(&format!(
                        "[apps][watch] invalid handle for {}",
                        root.display()
                    ));
                }
                Err(e) => {
                    crate::log(&format!(
                        "[apps][watch] FindFirstChangeNotificationW failed for {}: {e}",
                        root.display()
                    ));
                }
            }
        }
        if handles.is_empty() {
            crate::log("[apps][watch] no start menu directories available to watch");
            WATCHER_STARTED.store(false, Ordering::Release);
            return;
        }
        crate::log(&format!(
            "[apps][watch] watching {} start menu dir(s)",
            watched_paths.len()
        ));

        let mut debounce_deadline: Option<std::time::Instant> = None;
        loop {
            let timeout_ms = if debounce_deadline.is_some() {
                250
            } else {
                INFINITE
            };
            let wait = WaitForMultipleObjects(&handles, false, timeout_ms);
            let idx = wait.0.wrapping_sub(WAIT_OBJECT_0.0) as usize;
            if wait == WAIT_TIMEOUT {
                if let Some(deadline) = debounce_deadline {
                    if std::time::Instant::now() >= deadline {
                        debounce_deadline = None;
                        let hwnd = PANEL_HWND.load(Ordering::Relaxed);
                        request_rescan(hwnd, "fs_watch");
                    }
                }
            } else if idx < handles.len() {
                let h = handles[idx];
                if let Err(e) = FindNextChangeNotification(h) {
                    crate::log(&format!(
                        "[apps][watch] FindNextChangeNotification failed for {}: {e}",
                        watched_paths[idx].display()
                    ));
                    break;
                }
                debounce_deadline =
                    Some(std::time::Instant::now() + Duration::from_millis(1200));
            } else if wait == WAIT_FAILED {
                crate::log("[apps][watch] WaitForMultipleObjects failed, stopping watcher");
                break;
            }
        }

        for h in handles {
            let _ = FindCloseChangeNotification(h);
        }
        WATCHER_STARTED.store(false, Ordering::Release);
    });
}

unsafe fn scan_start_menu() -> Vec<InstalledApp> {
    let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    let link = new_shell_link();

    let roots = start_menu_roots();
    let mut found: Vec<InstalledApp> = Vec::new();
    let mut seen: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    let mut next_stamps: std::collections::HashMap<String, (u64, Option<SystemTime>)> =
        std::collections::HashMap::new();

    for root in roots {
        if !root.exists() {
            continue;
        }
        let mut lnks = Vec::new();
        walk_lnks(&root, 0, &mut lnks);
        for lnk in lnks {
            let stem = lnk
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default();
            if stem.is_empty() || is_uninstaller(&stem) {
                continue;
            }
            let rel = lnk
                .parent()
                .and_then(|p| p.strip_prefix(&root).ok())
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_default();
            let lnk_str = lnk.to_string_lossy().into_owned();
            let (recent, stamp) = inspect_meta(&lnk);
            if let Some(st) = stamp {
                next_stamps.insert(lnk_str.clone(), st);
            }
            let (target, args) = match &link {
                Some((shell, persist)) => resolve_target_and_args(shell, persist, &lnk),
                None => (String::new(), String::new()),
            };
            if is_non_app_target(&target) {
                continue;
            }
            if is_noise_shortcut(&stem, &rel, &target) {
                continue;
            }
            let exe_stem = Path::new(&target)
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default();
            let name = display_name(&stem, &exe_stem);
            let section = section_letter(&name, &exe_stem);
            let sort_key = make_sort_key(&stem, &exe_stem);
            let system = is_system_folder(&rel) || is_system_target(&target);
            let startup = is_startup_folder(&rel);
            let dedupe_key = if target.is_empty() {
                format!("lnk:{}", lnk_str.to_lowercase())
            } else if args.is_empty() {
                target.to_lowercase()
            } else {
                format!("{}|{}", target.to_lowercase(), args.to_lowercase())
            };

            let app = InstalledApp {
                name,
                lnk_path: lnk_str,
                target,
                section,
                sort_key,
                recent,
                system,
            };

            if let Some(&idx) = seen.get(&dedupe_key) {
                let existing_startup = found
                    .get(idx)
                    .map(|a| is_startup_folder_path(&a.lnk_path))
                    .unwrap_or(false);
                if existing_startup && !startup {
                    found[idx] = app;
                }
                continue;
            }
            seen.insert(dedupe_key, found.len());
            found.push(app);
        }
    }

    // 补充扫描 UWP / Microsoft Store / 打包应用（Win10 与 Win11 通用）
    let mut existing_targets: std::collections::HashSet<String> = found
        .iter()
        .filter(|a| !a.target.is_empty())
        .map(|a| a.target.to_lowercase())
        .collect();
    let mut existing_names: std::collections::HashSet<String> = found
        .iter()
        .flat_map(|a| {
            let n = normalize_app_name(&a.name);
            let stem = Path::new(&a.lnk_path)
                .file_stem()
                .map(|s| normalize_app_name(&s.to_string_lossy()))
                .unwrap_or_default();
            [n, stem]
        })
        .filter(|s| !s.is_empty())
        .collect();
    for app in scan_packaged_start_apps(&mut existing_targets, &mut existing_names) {
        found.push(app);
    }

    // 若某个快捷方式文件大小或修改时间变化，刷新其图标缓存。
    let changed_paths: Vec<String> = if let Ok(mut prev) = lnk_stamp_cache().lock() {
        let mut changed = Vec::new();
        for (path, stamp) in &next_stamps {
            if let Some(old) = prev.get(path) {
                if old != stamp {
                    changed.push(path.clone());
                }
            }
        }
        *prev = next_stamps;
        changed
    } else {
        Vec::new()
    };
    for path in changed_paths {
        invalidate_icon_cache(&path);
    }

    found.sort_by(|a, b| {
        section_rank(a.section)
            .cmp(&section_rank(b.section))
            .then(a.sort_key.cmp(&b.sort_key))
            .then(a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    found
}

unsafe fn new_shell_link() -> Option<(IShellLinkW, IPersistFile)> {
    let link: IShellLinkW =
        CoCreateInstance(&ShellLink, None::<&windows::core::IUnknown>, CLSCTX_INPROC_SERVER).ok()?;
    let persist: IPersistFile = link.cast().ok()?;
    Some((link, persist))
}

unsafe fn resolve_target(shell: &IShellLinkW, persist: &IPersistFile, lnk: &Path) -> String {
    resolve_target_and_args(shell, persist, lnk).0
}

unsafe fn resolve_target_and_args(
    shell: &IShellLinkW,
    persist: &IPersistFile,
    lnk: &Path,
) -> (String, String) {
    let path = lnk.to_string_lossy();
    let w = wide(&path);
    if persist.Load(PCWSTR(w.as_ptr()), STGM_READ).is_err() {
        return (String::new(), String::new());
    }
    let mut buf = [0u16; 1024];
    let target = if shell.GetPath(&mut buf, std::ptr::null_mut(), 0).is_ok() {
        let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        String::from_utf16_lossy(&buf[..end])
            .trim()
            .trim_matches('"')
            .to_string()
    } else {
        String::new()
    };
    let mut arg_buf = [0u16; 1024];
    let args = if shell.GetArguments(&mut arg_buf).is_ok() {
        let end = arg_buf.iter().position(|&c| c == 0).unwrap_or(arg_buf.len());
        String::from_utf16_lossy(&arg_buf[..end]).trim().to_string()
    } else {
        String::new()
    };
    (target, args)
}

fn walk_lnks(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    if depth > 6 {
        return;
    }
    let rd = match std::fs::read_dir(dir) {
        Ok(r) => r,
        Err(_) => return,
    };
    for ent in rd.flatten() {
        let path = ent.path();
        if path.is_dir() {
            walk_lnks(&path, depth + 1, out);
        } else if path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.eq_ignore_ascii_case("lnk"))
            .unwrap_or(false)
        {
            out.push(path);
        }
    }
}

fn is_uninstaller(name: &str) -> bool {
    let l = name.to_lowercase();
    l.contains("卸载")
        || l.contains("uninstall")
        || l.contains("uninstaller")
        || l.starts_with("删除")
}

/// 过滤明显不是应用程序的快捷方式目标（文档、网页、脚本、目录等）
fn is_non_app_target(target: &str) -> bool {
    let trimmed = target.trim();
    if trimmed.is_empty() {
        return false;
    }
    let lower = trimmed.to_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") {
        return true;
    }
    let path = Path::new(trimmed);
    if path.is_dir() {
        return true;
    }
    matches!(
        path.extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .as_deref(),
        Some(
            "chm"
                | "hlp"
                | "txt"
                | "md"
                | "pdf"
                | "doc"
                | "docx"
                | "rtf"
                | "html"
                | "htm"
                | "url"
                | "xml"
                | "json"
                | "ini"
                | "cfg"
                | "log"
                | "bat"
                | "cmd"
                | "ps1"
                | "vbs"
                | "reg"
        )
    )
}

/// 过滤卸载器、说明文档、检查更新、用户目录、命令行辅助工具等非日常应用噪音项
fn is_noise_shortcut(name: &str, rel: &str, target: &str) -> bool {
    if is_uninstaller(name) {
        return true;
    }
    let l = name.to_lowercase();
    const CN_NOISE: &[&str] = &[
        "说明书",
        "用户手册",
        "使用手册",
        "使用说明",
        "帮助文档",
        "在线帮助",
        "快速入门",
        "常见问题",
        "检查更新",
        "检查新版本",
        "版本说明",
        "更新日志",
        "许可协议",
        "用户协议",
        "用户文件夹",
        "程序文件夹",
        "安装选项",
        "重新部署",
        "官方网站",
        "官网",
        "访问网站",
        "技术支持",
        "报告问题",
        "用户词典管理",
        "用户资料同步",
        "输入法设定",
        "卸载向导",
    ];
    if CN_NOISE.iter().any(|k| l.contains(k)) {
        return true;
    }
    if l == "帮助" || l.ends_with(" 帮助") || l.ends_with("-帮助") || l == "主页" {
        return true;
    }

    const EN_NOISE_PHRASES: &[&str] = &[
        "readme",
        "read me",
        "user guide",
        "quick start",
        "release notes",
        "changelog",
        "check for update",
        "check update",
        "license agreement",
        "end user license",
        "online help",
        "technical support",
        "report a bug",
        "visit website",
        "homepage",
        "home page",
        "developer command prompt",
        "developer powershell",
        "command prompt for vs",
        "native tools command prompt",
        "debuggable package",
        "install options",
        "documentation",
        "manual",
        "troubleshoot",
    ];
    if EN_NOISE_PHRASES.iter().any(|k| l.contains(k)) {
        return true;
    }
    if l == "help"
        || l.ends_with(" help")
        || l.ends_with("-help")
        || l == "license"
        || l.ends_with(" license")
        || l == "website"
        || l.ends_with(" website")
        || l == "forum"
        || l.ends_with(" forum")
        || l == "faq"
        || l.ends_with(" faq")
        || l == "eula"
        || l == "updater"
        || l.ends_with(" updater")
    {
        return true;
    }

    let _ = (rel, target);
    false
}

fn normalize_app_name(name: &str) -> String {
    name.chars()
        .filter(|c| !c.is_whitespace())
        .flat_map(|c| c.to_lowercase())
        .collect()
}

/// 展开 Win10/11 `Get-StartApps` 中可能出现的 KnownFolder GUID 前缀
fn expand_known_folder_guid(raw: &str) -> String {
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
    ];
    for (guid, base) in mappings {
        if upper.starts_with(guid) && !base.is_empty() {
            return format!("{base}{}", &raw[guid.len()..]);
        }
    }
    raw.to_string()
}

fn is_system_aumid(aumid: &str) -> bool {
    let l = aumid.to_lowercase();
    const SYS_PREFIXES: &[&str] = &[
        "windows.immersivecontrolpanel_",
        "microsoft.windowscalculator_",
        "microsoft.windowsnotepad_",
        "microsoft.paint_",
        "microsoft.screensketch_",
        "microsoft.windows.photos_",
        "microsoft.windowscamera_",
        "microsoft.windowsalarms_",
        "microsoft.windowssoundrecorder_",
        "microsoft.gethelp_",
        "microsoft.getstarted_",
        "microsoft.windowsfeedbackhub_",
        "microsoft.people_",
        "microsoft.windowsmaps_",
        "microsoft.zunevideo_",
        "microsoft.zunemusic_",
        "microsoft.mixedreality.portal_",
        "microsoft.microsoft3dviewer_",
        "microsoft.mspaint_",
        "microsoft.windowsterminal_",
        "microsoft.xbox",
        "microsoft.microsoftstickynotes_",
        "microsoft.todos_",
        "microsoft.yourphone_",
        "microsoft.windowsstore_",
        "microsoft.bingweather_",
        "microsoft.bingnews_",
        "microsoft.desktopappinstaller_",
        "microsoft.secHealthui_",
        "microsoft.windowscommunicationsapps_",
        "microsoft.officehub_",
        "microsoft.microsoftofficehub_",
        "microsoft.microsoftsolitairecollection_",
        "microsoft.windows.explorer",
        "microsoft.sechealthui_",
    ];
    SYS_PREFIXES.iter().any(|p| l.starts_with(p))
}

/// 调用公开 PowerShell `Get-StartApps` 补全 UWP / Store / 打包应用
fn scan_packaged_start_apps(
    existing_targets: &mut std::collections::HashSet<String>,
    existing_names: &mut std::collections::HashSet<String>,
) -> Vec<InstalledApp> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x08000000;

    let output = match std::process::Command::new("powershell.exe")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            "[Console]::OutputEncoding = [System.Text.Encoding]::UTF8; Get-StartApps | ConvertTo-Json -Compress",
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
    {
        Ok(o) if o.status.success() => o,
        _ => return Vec::new(),
    };
    let text = String::from_utf8_lossy(&output.stdout);
    let mut out = Vec::new();
    for (name, app_id) in crate::pins::parse_start_apps_list(&text) {
        let name = name.trim().to_string();
        let app_id = app_id.trim().to_string();
        if name.is_empty() || app_id.is_empty() {
            continue;
        }
        let id_lower = app_id.to_lowercase();
        if id_lower.starts_with("microsoft.autogenerated.") {
            continue;
        }
        if is_noise_shortcut(&name, "", &app_id) {
            continue;
        }

        // 若是传统 Win32 桌面路径，展开 GUID 检查非应用目标和是否已由 .lnk 扫出
        let expanded = expand_known_folder_guid(&app_id);
        let is_uwp = app_id.contains('!');
        let is_exe_path = expanded.to_lowercase().ends_with(".exe");
        if !is_uwp {
            if is_non_app_target(&expanded) {
                continue;
            }
            if is_exe_path && existing_targets.contains(&expanded.to_lowercase()) {
                continue;
            }
            if !is_exe_path {
                // 跳过既不是 UWP AUMID 也不是 exe 的杂项 AppID（如网址/说明等），除非名字没重复且像完整应用ID
                continue;
            }
        }

        let norm_name = normalize_app_name(&name);
        if norm_name.is_empty() || existing_names.contains(&norm_name) {
            continue;
        }

        let shell_target = format!("shell:AppsFolder\\{app_id}");
        if !existing_targets.insert(shell_target.to_lowercase()) {
            continue;
        }
        existing_names.insert(norm_name);

        let system = is_system_aumid(&app_id) || (!is_uwp && is_system_target(&expanded));
        let section = section_letter(&name, "");
        let sort_key = make_sort_key(&name, "");
        out.push(InstalledApp {
            name,
            lnk_path: shell_target.clone(),
            target: shell_target,
            section,
            sort_key,
            recent: false,
            system,
        });
    }
    out
}

fn is_startup_folder(rel: &str) -> bool {
    let l = rel.to_lowercase();
    l.contains("startup") || l.contains("启动")
}

fn is_startup_folder_path(lnk: &str) -> bool {
    let l = lnk.to_lowercase();
    l.contains("\\startup\\") || l.contains("\\启动\\")
}

fn is_system_folder(rel: &str) -> bool {
    let l = rel.to_lowercase();
    const KEYS: &[&str] = &[
        "windows system",
        "windows 系统",
        "windows accessories",
        "windows 附件",
        "windows administrative tools",
        "windows 管理工具",
        "windows ease of access",
        "windows 轻松使用",
        "system tools",
        "系统工具",
        "windows powershell",
        "辅助功能",
    ];
    KEYS.iter().any(|k| l.contains(k))
}

fn is_system_target(target: &str) -> bool {
    if target.is_empty() {
        return false;
    }
    let l = target.to_lowercase();
    if l.contains("\\windows\\system32\\")
        || l.contains("\\windows\\syswow64\\")
        || l.contains("\\windows\\systemapps\\")
        || l.contains("\\windows\\explorer.exe")
    {
        return true;
    }
    matches!(
        Path::new(&l).file_stem().and_then(|s| s.to_str()),
        Some("explorer")
            | Some("taskmgr")
            | Some("control")
            | Some("cmd")
            | Some("powershell")
            | Some("pwsh")
            | Some("windowsterminal")
            | Some("wt")
            | Some("notepad")
            | Some("calc")
            | Some("mspaint")
            | Some("snippingtool")
            | Some("charmap")
            | Some("cleanmgr")
            | Some("dxdiag")
            | Some("msconfig")
            | Some("regedit")
            | Some("mmc")
            | Some("systemsettings")
            | Some("cmdkey")
    )
}

fn inspect_meta(path: &Path) -> (bool, Option<(u64, Option<SystemTime>)>) {
    let meta = match std::fs::metadata(path) {
        Ok(m) => m,
        Err(_) => return (false, None),
    };
    let created = meta.created().ok();
    let modified = meta.modified().ok();
    let recent = match created.or(modified) {
        Some(stamp) => {
            let elapsed = SystemTime::now().duration_since(stamp).unwrap_or(Duration::MAX);
            elapsed.as_secs() < 30 * 24 * 3600
        }
        None => false,
    };
    (recent, Some((meta.len(), modified)))
}

fn first_ascii_letter(s: &str) -> Option<char> {
    s.chars()
        .find(|c| c.is_ascii_alphabetic())
        .map(|c| c.to_ascii_uppercase())
}

fn section_letter(name: &str, exe_stem: &str) -> char {
    if let Some(c) = name.chars().next().filter(|c| c.is_ascii_alphabetic()) {
        return c.to_ascii_uppercase();
    }
    if let Some(c) = first_ascii_letter(exe_stem) {
        return c;
    }
    if let Some(c) = first_ascii_letter(name) {
        return c;
    }
    '#'
}

fn display_name(stem: &str, exe_stem: &str) -> String {
    let starts_ascii = stem
        .chars()
        .next()
        .map(|c| c.is_ascii_alphabetic())
        .unwrap_or(false);
    if starts_ascii || exe_stem.is_empty() {
        return stem.to_string();
    }
    if stem.to_lowercase().contains(&exe_stem.to_lowercase()) {
        return stem.to_string();
    }
    // 中文名配上可执行文件名，方便按英文首字母归类（如「微信 WeChat」）
    format!("{stem} {exe_stem}")
}

fn make_sort_key(stem: &str, exe_stem: &str) -> String {
    let starts_ascii = stem
        .chars()
        .next()
        .map(|c| c.is_ascii_alphabetic())
        .unwrap_or(false);
    if starts_ascii || exe_stem.is_empty() {
        stem.to_lowercase()
    } else {
        exe_stem.to_lowercase()
    }
}

#[cfg(test)]
mod tests {
    use super::{
        base64_encode, encode_rgba_png, icon_data_url_for, icon_for, unpremultiply_bgra_to_rgba,
    };

    #[test]
    fn encodes_valid_png_and_base64() {
        assert_eq!(base64_encode(b""), "");
        assert_eq!(base64_encode(b"f"), "Zg==");
        assert_eq!(base64_encode(b"fo"), "Zm8=");
        assert_eq!(base64_encode(b"foo"), "Zm9v");
        assert_eq!(base64_encode(b"foobar"), "Zm9vYmFy");

        let straight = unpremultiply_bgra_to_rgba(&[0, 0, 0, 0, 255, 0, 128, 255]);
        assert_eq!(straight, vec![0, 0, 0, 0, 128, 0, 255, 255]);

        let png = encode_rgba_png(2, 1, &straight).unwrap();
        assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
        assert!(png.windows(4).any(|w| w == b"IHDR"));
        assert!(png.windows(4).any(|w| w == b"IDAT"));
        assert!(png.ends_with(&[0, 0, 0, 0, b'I', b'E', b'N', b'D', 0xAE, 0x42, 0x60, 0x82]));
    }

    #[test]
    fn extracts_uwp_appsfolder_icon() {
        let target = "shell:AppsFolder\\windows.immersivecontrolpanel_cw5n1h2txyewy!microsoft.windows.immersivecontrolpanel";
        let icon = icon_for(target).expect("should extract Windows Settings UWP icon");
        assert!(icon.width > 0 && icon.height > 0);
        assert!(icon.premul_bgra.chunks_exact(4).any(|p| p[3] != 0));

        let url = icon_data_url_for(target).expect("should encode UWP icon to PNG data URL");
        assert!(url.starts_with("data:image/png;base64,"));
    }

    #[test]
    fn filters_noise_shortcuts_and_non_app_targets() {
        assert!(super::is_noise_shortcut("卸载 微信", "", ""));
        assert!(super::is_noise_shortcut("7-Zip Help", "", ""));
        assert!(super::is_noise_shortcut("【小狼毫】说明书", "", ""));
        assert!(super::is_noise_shortcut("【小狼毫】检查新版本", "", ""));
        assert!(super::is_noise_shortcut("Developer Command Prompt for VS 2022", "", ""));
        assert!(!super::is_noise_shortcut("Google Chrome", "", "C:\\chrome.exe"));
        assert!(!super::is_noise_shortcut("微信 WeChat", "", "C:\\WeChat.exe"));
        assert!(!super::is_noise_shortcut("7-Zip File Manager", "", "C:\\7zFM.exe"));

        assert!(super::is_non_app_target("C:\\Program Files\\7-Zip\\7-zip.chm"));
        assert!(super::is_non_app_target("C:\\Rime\\README.txt"));
        assert!(super::is_non_app_target("https://example.com"));
        assert!(!super::is_non_app_target("C:\\Program Files\\7-Zip\\7zFM.exe"));
        assert!(!super::is_non_app_target("shell:AppsFolder\\Microsoft.WindowsStore_8wekyb3d8bbwe!App"));
    }
}
