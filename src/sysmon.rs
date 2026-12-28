//! Win32 系统资源采样（CPU 利用率、核数、基准频率、内存占用、实时网速）与 Argus 安装检测。
//! 仅调用公开 Win32 API 与注册表只读查询，不引入额外子进程。

use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

use windows::core::PCWSTR;
use windows::Win32::Foundation::FILETIME;
use windows::Win32::NetworkManagement::IpHelper::{
    GetIfTable, MIB_IFROW, MIB_IFTABLE, MIB_IF_TYPE_LOOPBACK,
};
use windows::Win32::System::Registry::{
    RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE,
    KEY_READ, REG_DWORD, REG_SZ,
};
use windows::Win32::System::SystemInformation::{
    GetSystemInfo, GlobalMemoryStatusEx, MEMORYSTATUSEX, SYSTEM_INFO,
};
use windows::Win32::System::Threading::GetSystemTimes;

#[derive(Clone, Debug, Default)]
pub struct SysmonSnapshot {
    pub cpu_percent: f32,
    pub mem_used_gb: f32,
    pub mem_total_gb: f32,
    pub mem_percent: f32,
    pub cores: u32,
    pub freq_ghz: String,
    pub up_speed: String,
    pub down_speed: String,
    pub argus_path: Option<String>,
}

#[derive(Clone, Copy, Default)]
struct CpuTimes {
    idle: u64,
    kernel: u64,
    user: u64,
}

#[derive(Clone, Copy)]
struct NetSample {
    rx_bytes: u64,
    tx_bytes: u64,
    at: Instant,
}

static PREV_CPU: Mutex<Option<CpuTimes>> = Mutex::new(None);
static PREV_NET: Mutex<Option<NetSample>> = Mutex::new(None);
static CPU_STATIC: OnceLock<(u32, String)> = OnceLock::new();
static ARGUS_PATH: OnceLock<Option<String>> = OnceLock::new();

fn ft_to_u64(ft: FILETIME) -> u64 {
    ((ft.dwHighDateTime as u64) << 32) | (ft.dwLowDateTime as u64)
}

/// 采样当前系统资源快照。
pub unsafe fn sample() -> SysmonSnapshot {
    let cpu_percent = sample_cpu();
    let (mem_used_gb, mem_total_gb, mem_percent) = sample_memory();
    let (cores, freq_ghz) = cpu_static_info();
    let (up_speed, down_speed) = sample_net_speed();
    let argus_path = detect_argus_path();

    SysmonSnapshot {
        cpu_percent,
        mem_used_gb,
        mem_total_gb,
        mem_percent,
        cores,
        freq_ghz: freq_ghz.to_string(),
        up_speed,
        down_speed,
        argus_path: argus_path.map(str::to_string),
    }
}

fn cpu_static_info() -> (u32, &'static str) {
    let (cores, freq) = CPU_STATIC.get_or_init(|| unsafe {
        let mut info = SYSTEM_INFO::default();
        GetSystemInfo(&mut info);
        let cores = info.dwNumberOfProcessors.max(1);
        let mhz = read_cpu_mhz().unwrap_or(0);
        let freq = if mhz > 0 {
            format!("{:.1} GHz", mhz as f32 / 1000.0)
        } else {
            "—".to_string()
        };
        (cores, freq)
    });
    (*cores, freq.as_str())
}

unsafe fn read_cpu_mhz() -> Option<u32> {
    let subkey = crate::wide(r"HARDWARE\DESCRIPTION\System\CentralProcessor\0");
    let mut hkey = HKEY::default();
    if RegOpenKeyExW(
        HKEY_LOCAL_MACHINE,
        PCWSTR(subkey.as_ptr()),
        0,
        KEY_READ,
        &mut hkey,
    )
    .is_err()
    {
        return None;
    }
    let val_name = crate::wide("~MHz");
    let mut data: u32 = 0;
    let mut size = std::mem::size_of::<u32>() as u32;
    let mut kind = REG_DWORD;
    let ok = RegQueryValueExW(
        hkey,
        PCWSTR(val_name.as_ptr()),
        None,
        Some(&mut kind),
        Some(&mut data as *mut u32 as *mut u8),
        Some(&mut size),
    )
    .is_ok();
    let _ = RegCloseKey(hkey);
    if ok && kind == REG_DWORD && data > 0 {
        Some(data)
    } else {
        None
    }
}

unsafe fn sample_cpu() -> f32 {
    let mut idle = FILETIME::default();
    let mut kernel = FILETIME::default();
    let mut user = FILETIME::default();
    if GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)).is_err() {
        return 0.0;
    }
    let cur = CpuTimes {
        idle: ft_to_u64(idle),
        kernel: ft_to_u64(kernel),
        user: ft_to_u64(user),
    };
    let mut guard = match PREV_CPU.lock() {
        Ok(g) => g,
        Err(_) => return 0.0,
    };
    let prev = guard.replace(cur);
    let Some(prev) = prev else {
        return 0.0;
    };

    let idle_delta = cur.idle.saturating_sub(prev.idle);
    let kernel_delta = cur.kernel.saturating_sub(prev.kernel);
    let user_delta = cur.user.saturating_sub(prev.user);
    // Win32 GetSystemTimes 中 kernel 时间本身已包含 idle 时间
    let total = kernel_delta.saturating_add(user_delta);
    if total == 0 {
        return 0.0;
    }
    let busy = total.saturating_sub(idle_delta);
    ((busy as f64 / total as f64) * 100.0).clamp(0.0, 100.0) as f32
}

unsafe fn sample_memory() -> (f32, f32, f32) {
    let mut status = MEMORYSTATUSEX {
        dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    if GlobalMemoryStatusEx(&mut status).is_err() || status.ullTotalPhys == 0 {
        return (0.0, 0.0, 0.0);
    }
    let total = status.ullTotalPhys as f64;
    let avail = status.ullAvailPhys as f64;
    let used = (total - avail).max(0.0);
    const GB: f64 = 1024.0 * 1024.0 * 1024.0;
    let used_gb = (used / GB) as f32;
    let total_gb = (total / GB) as f32;
    let percent = ((used / total) * 100.0).clamp(0.0, 100.0) as f32;
    (used_gb, total_gb, percent)
}

unsafe fn sample_net_speed() -> (String, String) {
    let Some((rx, tx)) = read_total_net_bytes() else {
        return ("0 KB/s".to_string(), "0 KB/s".to_string());
    };
    let now = Instant::now();
    let cur = NetSample {
        rx_bytes: rx,
        tx_bytes: tx,
        at: now,
    };
    let mut guard = match PREV_NET.lock() {
        Ok(g) => g,
        Err(_) => return ("0 KB/s".to_string(), "0 KB/s".to_string()),
    };
    let prev = guard.replace(cur);
    let Some(prev) = prev else {
        return ("0 KB/s".to_string(), "0 KB/s".to_string());
    };
    let dt = now.duration_since(prev.at).as_secs_f64();
    if dt < 0.05 {
        return ("0 KB/s".to_string(), "0 KB/s".to_string());
    }
    let up_bps = cur.tx_bytes.saturating_sub(prev.tx_bytes) as f64 / dt;
    let down_bps = cur.rx_bytes.saturating_sub(prev.rx_bytes) as f64 / dt;
    (format_speed(up_bps), format_speed(down_bps))
}

unsafe fn read_total_net_bytes() -> Option<(u64, u64)> {
    let mut size: u32 = 0;
    let _ = GetIfTable(None, &mut size, false);
    if size == 0 {
        return None;
    }
    let mut buf = vec![0u8; size as usize];
    let table_ptr = buf.as_mut_ptr() as *mut MIB_IFTABLE;
    let ret = GetIfTable(Some(table_ptr), &mut size, false);
    if ret != 0 {
        return None;
    }
    let count = (*table_ptr).dwNumEntries as usize;
    let rows_ptr = (*table_ptr).table.as_ptr() as *const MIB_IFROW;
    let rows = std::slice::from_raw_parts(rows_ptr, count);
    let mut rx = 0u64;
    let mut tx = 0u64;
    for row in rows {
        if row.dwType == MIB_IF_TYPE_LOOPBACK {
            continue;
        }
        rx = rx.saturating_add(row.dwInOctets as u64);
        tx = tx.saturating_add(row.dwOutOctets as u64);
    }
    Some((rx, tx))
}

pub fn format_speed(bytes_per_sec: f64) -> String {
    if bytes_per_sec < 1024.0 {
        format!("{:.0} B/s", bytes_per_sec.max(0.0))
    } else if bytes_per_sec < 1024.0 * 1024.0 {
        format!("{:.0} KB/s", bytes_per_sec / 1024.0)
    } else {
        format!("{:.1} MB/s", bytes_per_sec / (1024.0 * 1024.0))
    }
}

/// 检测本机是否安装 Argus（仅做标准路径与 Uninstall 注册表只读检查）。
pub fn detect_argus_path() -> Option<&'static str> {
    ARGUS_PATH
        .get_or_init(|| {
            let candidates = [
                PathBuf::from(r"C:\Program Files\Argus\argus.exe"),
                PathBuf::from(r"C:\Program Files (x86)\Argus\argus.exe"),
            ];
            for p in &candidates {
                if p.is_file() {
                    return Some(p.to_string_lossy().into_owned());
                }
            }
            if let Some(local) = std::env::var_os("LOCALAPPDATA") {
                let p = PathBuf::from(local).join("Programs").join("Argus").join("argus.exe");
                if p.is_file() {
                    return Some(p.to_string_lossy().into_owned());
                }
            }
            unsafe {
                if let Some(loc) = read_argus_install_location() {
                    let p = PathBuf::from(loc.trim_matches('"')).join("argus.exe");
                    if p.is_file() {
                        return Some(p.to_string_lossy().into_owned());
                    }
                }
            }
            None
        })
        .as_deref()
}

unsafe fn read_argus_install_location() -> Option<String> {
    let roots = [
        (
            HKEY_LOCAL_MACHINE,
            r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\Argus",
        ),
        (
            HKEY_CURRENT_USER,
            r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\Argus",
        ),
    ];
    for (root, path) in roots {
        let subkey = crate::wide(path);
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(root, PCWSTR(subkey.as_ptr()), 0, KEY_READ, &mut hkey).is_err() {
            continue;
        }
        let val_name = crate::wide("InstallLocation");
        let mut buf = vec![0u16; 512];
        let mut size = (buf.len() * 2) as u32;
        let mut kind = REG_SZ;
        let ok = RegQueryValueExW(
            hkey,
            PCWSTR(val_name.as_ptr()),
            None,
            Some(&mut kind),
            Some(buf.as_mut_ptr() as *mut u8),
            Some(&mut size),
        )
        .is_ok();
        let _ = RegCloseKey(hkey);
        if ok && kind == REG_SZ {
            let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
            let s = String::from_utf16_lossy(&buf[..len]).trim().to_string();
            if !s.is_empty() {
                return Some(s);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speed_formatting() {
        assert_eq!(format_speed(0.0), "0 B/s");
        assert_eq!(format_speed(512.0), "512 B/s");
        assert_eq!(format_speed(2048.0), "2 KB/s");
        assert_eq!(format_speed(2.5 * 1024.0 * 1024.0), "2.5 MB/s");
    }
}
