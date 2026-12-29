//! Windows 公开系统控制与状态采样模块（电池、屏幕亮度、系统音量/静音、Wi-Fi、蓝牙、屏幕常亮）。
//!
//! 全部使用公开 Win32 / COM / WMI / WinRT 接口，且独立运行于后台工作线程，不阻塞主 UI 消息循环：
//! - 电池：`GetSystemPowerStatus`
//! - 音量/静音：Core Audio `IAudioEndpointVolume`
//! - 亮度：优先 WMI `root\WMI` (`WmiMonitorBrightness` / `WmiMonitorBrightnessMethods`)，不支持时兜底 `dxva2` DDC/CI
//! - Wi-Fi / 蓝牙：WinRT `Windows.Devices.Radios.Radio`
//! - 屏幕常亮：`SetThreadExecutionState`（进程退出后由系统自动恢复）

use std::sync::{mpsc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use windows::core::{BSTR, PCWSTR, VARIANT};
use windows::Devices::Radios::{Radio, RadioKind, RadioState};
use windows::Win32::Devices::Display::{
    DestroyPhysicalMonitors, GetMonitorBrightness, GetNumberOfPhysicalMonitorsFromHMONITOR,
    GetPhysicalMonitorsFromHMONITOR, SetMonitorBrightness, PHYSICAL_MONITOR,
};
use windows::Win32::Foundation::{BOOL, LPARAM, RECT};
use windows::Win32::Graphics::Gdi::{EnumDisplayMonitors, HDC, HMONITOR};
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{eMultimedia, eRender, IMMDeviceEnumerator, MMDeviceEnumerator};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoSetProxyBlanket, CLSCTX_ALL, CLSCTX_INPROC_SERVER,
    COINIT_MULTITHREADED, EOAC_NONE, RPC_C_AUTHN_LEVEL_CALL, RPC_C_IMP_LEVEL_IMPERSONATE,
};
use windows::Win32::System::Power::{
    GetSystemPowerStatus, SetThreadExecutionState, ES_CONTINUOUS, ES_DISPLAY_REQUIRED,
    ES_SYSTEM_REQUIRED, SYSTEM_POWER_STATUS,
};
use windows::Win32::System::WinRT::{RoInitialize, RO_INIT_MULTITHREADED};
use windows::Win32::System::Wmi::{
    IWbemClassObject, IWbemLocator, IWbemServices, WbemLocator, WBEM_FLAG_FORWARD_ONLY,
    WBEM_FLAG_RETURN_IMMEDIATELY, WBEM_INFINITE,
};

const RPC_C_AUTHN_WINNT: u32 = 10;
const RPC_C_AUTHZ_NONE: u32 = 0;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ControlsSnapshot {
    pub brightness: u8,
    pub brightness_supported: bool,
    pub volume: u8,
    pub muted: bool,
    pub wifi: bool,
    pub wifi_supported: bool,
    pub wifi_connected: bool,
    pub wifi_ssid: Option<String>,
    pub wifi_signal: u8,
    pub bluetooth: bool,
    pub bluetooth_supported: bool,
    pub keep_awake: bool,
    pub has_battery: bool,
    pub battery_percent: u8,
    pub battery_charging: bool,
    pub battery_plugged: bool,
    pub battery_saver: bool,
    pub battery_remaining_min: Option<u32>,
}

impl Default for ControlsSnapshot {
    fn default() -> Self {
        Self {
            brightness: 80,
            brightness_supported: false,
            volume: 50,
            muted: false,
            wifi: false,
            wifi_supported: false,
            wifi_connected: false,
            wifi_ssid: None,
            wifi_signal: 0,
            bluetooth: false,
            bluetooth_supported: false,
            keep_awake: false,
            has_battery: false,
            battery_percent: 100,
            battery_charging: false,
            battery_plugged: true,
            battery_saver: false,
            battery_remaining_min: None,
        }
    }
}

enum ControlCmd {
    Refresh,
    SetBrightness(u8),
    SetVolume(u8),
    ToggleMute,
    SetRadio { kind: RadioKind, on: bool },
    SetKeepAwake(bool),
}

static STATE: OnceLock<Mutex<ControlsSnapshot>> = OnceLock::new();
static CMD_TX: OnceLock<mpsc::Sender<ControlCmd>> = OnceLock::new();

fn state_lock() -> &'static Mutex<ControlsSnapshot> {
    STATE.get_or_init(|| Mutex::new(ControlsSnapshot::default()))
}

pub fn snapshot() -> ControlsSnapshot {
    state_lock()
        .lock()
        .map(|g| g.clone())
        .unwrap_or_default()
}

pub fn start_worker() {
    if CMD_TX.get().is_some() {
        return;
    }
    let (tx, rx) = mpsc::channel::<ControlCmd>();
    let _ = CMD_TX.set(tx);
    std::thread::spawn(move || {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let _ = RoInitialize(RO_INIT_MULTITHREADED);
        }
        let wmi = unsafe { connect_wmi_root() };
        let radio_allowed = request_radio_access();
        crate::log(&format!(
            "[controls] worker started wmi={} radio_allowed={}",
            wmi.is_some(),
            radio_allowed
        ));

        let mut keep_awake = false;
        let mut has_polled_once = false;
        let mut last_poll = Instant::now() - Duration::from_secs(60);

        loop {
            let now = Instant::now();
            let visible = crate::is_panel_visible();
            if (!has_polled_once)
                || (visible && now.duration_since(last_poll) >= Duration::from_secs(3))
            {
                poll_and_store(wmi.as_ref(), keep_awake);
                last_poll = now;
                has_polled_once = true;
            }

            let wait = if visible {
                Duration::from_millis(250)
            } else {
                Duration::from_secs(30)
            };
            match rx.recv_timeout(wait) {
                Ok(cmd) => {
                    // 合并短时间连续拖动产生的同类亮度/音量命令，只执行最新值
                    let mut pending = vec![cmd];
                    while let Ok(more) = rx.try_recv() {
                        pending.push(more);
                    }
                    let mut latest_brightness: Option<u8> = None;
                    let mut latest_volume: Option<u8> = None;
                    let mut force_refresh = false;

                    for c in pending {
                        match c {
                            ControlCmd::Refresh => force_refresh = true,
                            ControlCmd::SetBrightness(v) => latest_brightness = Some(v),
                            ControlCmd::SetVolume(v) => latest_volume = Some(v),
                            ControlCmd::ToggleMute => unsafe {
                                toggle_system_mute();
                                force_refresh = true;
                            },
                            ControlCmd::SetRadio { kind, on } => {
                                set_radio_state(kind, on);
                                force_refresh = true;
                            }
                            ControlCmd::SetKeepAwake(on) => {
                                keep_awake = on;
                                unsafe { apply_keep_awake(on) };
                                force_refresh = true;
                            }
                        }
                    }

                    if let Some(b) = latest_brightness {
                        unsafe {
                            let ok = wmi
                                .as_ref()
                                .map(|svc| set_wmi_brightness(svc, b))
                                .unwrap_or(false);
                            let final_ok = if ok { true } else { set_ddc_brightness(b) };
                            crate::log(&format!(
                                "[controls] set_brightness({b}) wmi={ok} final={final_ok}"
                            ));
                        }
                        force_refresh = true;
                    }
                    if let Some(v) = latest_volume {
                        unsafe { set_system_volume(v) };
                        crate::log(&format!("[controls] set_volume({v})"));
                        force_refresh = true;
                    }
                    if force_refresh {
                        poll_and_store(wmi.as_ref(), keep_awake);
                        last_poll = Instant::now();
                    }
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
        }
    });
}

pub fn request_refresh() {
    if let Some(tx) = CMD_TX.get() {
        let _ = tx.send(ControlCmd::Refresh);
    }
}

pub fn set_brightness(val: u8) {
    let clamped = val.min(100);
    if let Ok(mut g) = state_lock().lock() {
        g.brightness = clamped;
    }
    if let Some(tx) = CMD_TX.get() {
        let _ = tx.send(ControlCmd::SetBrightness(clamped));
    }
}

pub fn set_volume(val: u8) {
    let clamped = val.min(100);
    if let Ok(mut g) = state_lock().lock() {
        g.volume = clamped;
        if clamped > 0 {
            g.muted = false;
        }
    }
    if let Some(tx) = CMD_TX.get() {
        let _ = tx.send(ControlCmd::SetVolume(clamped));
    }
}

pub fn toggle_mute() {
    if let Ok(mut g) = state_lock().lock() {
        g.muted = !g.muted;
    }
    if let Some(tx) = CMD_TX.get() {
        let _ = tx.send(ControlCmd::ToggleMute);
    }
}

pub fn set_wifi(on: bool) {
    if let Ok(mut g) = state_lock().lock() {
        g.wifi = on;
        if !on {
            g.wifi_connected = false;
            g.wifi_ssid = None;
            g.wifi_signal = 0;
        }
    }
    if let Some(tx) = CMD_TX.get() {
        let _ = tx.send(ControlCmd::SetRadio {
            kind: RadioKind::WiFi,
            on,
        });
    }
}

pub fn clear_wifi_connection() {
    if let Ok(mut g) = state_lock().lock() {
        g.wifi_connected = false;
        g.wifi_ssid = None;
        g.wifi_signal = 0;
    }
}

pub fn set_bluetooth(on: bool) {
    if let Ok(mut g) = state_lock().lock() {
        g.bluetooth = on;
    }
    if let Some(tx) = CMD_TX.get() {
        let _ = tx.send(ControlCmd::SetRadio {
            kind: RadioKind::Bluetooth,
            on,
        });
    }
}

pub fn set_keep_awake(on: bool) {
    if let Ok(mut g) = state_lock().lock() {
        g.keep_awake = on;
    }
    if let Some(tx) = CMD_TX.get() {
        let _ = tx.send(ControlCmd::SetKeepAwake(on));
    }
}

/// 将前端传来的安全设置键映射为公开的 `ms-settings:` URI。
pub fn settings_uri_for(target: &str) -> Option<&'static str> {
    match target {
        "notifications" | "dnd" => Some("ms-settings:notifications"),
        "wifi" | "network" => Some("ms-settings:network-wifi"),
        "bluetooth" => Some("ms-settings:bluetooth"),
        "sound" | "volume" => Some("ms-settings:sound"),
        "display" | "brightness" => Some("ms-settings:display"),
        "battery" | "power" => Some("ms-settings:powersleep"),
        "system" => Some("ms-settings:about"),
        _ => None,
    }
}

fn poll_and_store(wmi: Option<&IWbemServices>, keep_awake: bool) {
    let mut snap = state_lock()
        .lock()
        .map(|g| g.clone())
        .unwrap_or_default();

    unsafe {
        if let Some((vol, muted)) = read_system_volume() {
            snap.volume = vol;
            snap.muted = muted;
        }
        if let Some(b) = wmi.and_then(|s| read_wmi_brightness(s)) {
            snap.brightness = b;
            snap.brightness_supported = true;
        } else if let Some(b) = read_ddc_brightness() {
            snap.brightness = b;
            snap.brightness_supported = true;
        }
        read_battery(&mut snap);
    }

    let (wifi_sup, wifi_on, bt_sup, bt_on) = read_radios();
    snap.wifi_supported = wifi_sup;
    if wifi_sup {
        snap.wifi = wifi_on;
    }
    if wifi_sup && !wifi_on {
        snap.wifi_connected = false;
        snap.wifi_ssid = None;
        snap.wifi_signal = 0;
    } else if let Some((ssid, signal)) = crate::network::current_wifi_connection() {
        snap.wifi_supported = true;
        snap.wifi = true;
        snap.wifi_connected = true;
        snap.wifi_ssid = Some(ssid);
        snap.wifi_signal = signal;
    } else {
        snap.wifi_connected = false;
        snap.wifi_ssid = None;
        snap.wifi_signal = 0;
    }
    snap.bluetooth_supported = bt_sup;
    if bt_sup {
        snap.bluetooth = bt_on;
    }
    snap.keep_awake = keep_awake;

    if let Ok(mut g) = state_lock().lock() {
        let log_changed = g.brightness != snap.brightness
            || g.brightness_supported != snap.brightness_supported
            || g.volume != snap.volume
            || g.muted != snap.muted
            || g.wifi != snap.wifi
            || g.wifi_connected != snap.wifi_connected
            || g.wifi_ssid != snap.wifi_ssid
            || g.bluetooth != snap.bluetooth
            || g.battery_charging != snap.battery_charging
            || g.battery_percent.abs_diff(snap.battery_percent) >= 5;
        *g = snap.clone();
        if log_changed {
            crate::log(&format!(
                "[controls] state brightness={}({}) vol={}(mute={}) wifi={}({}) conn={}({:?},{}%) bt={}({}) bat={}%(has={},chg={})",
                snap.brightness,
                snap.brightness_supported,
                snap.volume,
                snap.muted,
                snap.wifi,
                snap.wifi_supported,
                snap.wifi_connected,
                snap.wifi_ssid,
                snap.wifi_signal,
                snap.bluetooth,
                snap.bluetooth_supported,
                snap.battery_percent,
                snap.has_battery,
                snap.battery_charging
            ));
        }
    }
}

unsafe fn read_battery(snap: &mut ControlsSnapshot) {
    let mut status = SYSTEM_POWER_STATUS::default();
    if GetSystemPowerStatus(&mut status).is_err() {
        return;
    }
    let no_battery = (status.BatteryFlag & 128) != 0 || status.BatteryFlag == 255;
    snap.has_battery = !no_battery;
    snap.battery_plugged = status.ACLineStatus == 1;
    snap.battery_charging = (status.BatteryFlag & 8) != 0;
    snap.battery_saver = status.SystemStatusFlag == 1;
    if !no_battery && status.BatteryLifePercent <= 100 {
        snap.battery_percent = status.BatteryLifePercent;
    } else if no_battery {
        snap.battery_percent = 100;
    }
    if !no_battery && status.BatteryLifeTime != u32::MAX && status.BatteryLifeTime > 0 {
        snap.battery_remaining_min = Some((status.BatteryLifeTime + 30) / 60);
    } else {
        snap.battery_remaining_min = None;
    }
}

unsafe fn apply_keep_awake(on: bool) {
    let flags = if on {
        ES_CONTINUOUS | ES_DISPLAY_REQUIRED | ES_SYSTEM_REQUIRED
    } else {
        ES_CONTINUOUS
    };
    let _ = SetThreadExecutionState(flags);
}

unsafe fn endpoint_volume() -> Option<IAudioEndpointVolume> {
    let enumerator: IMMDeviceEnumerator =
        CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
    let device = enumerator.GetDefaultAudioEndpoint(eRender, eMultimedia).ok()?;
    device.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None).ok()
}

unsafe fn read_system_volume() -> Option<(u8, bool)> {
    let ep = endpoint_volume()?;
    let scalar = ep.GetMasterVolumeLevelScalar().ok()?;
    let muted = ep.GetMute().ok()?.as_bool();
    Some(((scalar * 100.0).clamp(0.0, 100.0).round() as u8, muted))
}

unsafe fn set_system_volume(volume: u8) {
    let Some(ep) = endpoint_volume() else {
        return;
    };
    let scalar = (volume as f32 / 100.0).clamp(0.0, 1.0);
    let _ = ep.SetMasterVolumeLevelScalar(scalar, std::ptr::null());
    if volume > 0 {
        let _ = ep.SetMute(false, std::ptr::null());
    }
}

unsafe fn toggle_system_mute() {
    let Some(ep) = endpoint_volume() else {
        return;
    };
    if let Ok(cur) = ep.GetMute() {
        let _ = ep.SetMute(!cur.as_bool(), std::ptr::null());
    }
}

fn request_radio_access() -> bool {
    Radio::RequestAccessAsync()
        .and_then(|op| op.get())
        .is_ok()
}

fn read_radios() -> (bool, bool, bool, bool) {
    let Ok(op) = Radio::GetRadiosAsync() else {
        return (false, false, false, false);
    };
    let Ok(list) = op.get() else {
        return (false, false, false, false);
    };
    let mut wifi_sup = false;
    let mut wifi_on = false;
    let mut bt_sup = false;
    let mut bt_on = false;
    for r in list {
        let Ok(kind) = r.Kind() else { continue };
        let Ok(st) = r.State() else { continue };
        if kind == RadioKind::WiFi {
            wifi_sup = true;
            if st == RadioState::On {
                wifi_on = true;
            }
        } else if kind == RadioKind::Bluetooth {
            bt_sup = true;
            if st == RadioState::On {
                bt_on = true;
            }
        }
    }
    (wifi_sup, wifi_on, bt_sup, bt_on)
}

fn set_radio_state(target: RadioKind, on: bool) {
    let Ok(op) = Radio::GetRadiosAsync() else {
        crate::log("[controls] GetRadiosAsync failed");
        return;
    };
    let Ok(list) = op.get() else {
        crate::log("[controls] GetRadiosAsync.get failed");
        return;
    };
    let desired = if on { RadioState::On } else { RadioState::Off };
    for r in list {
        if r.Kind().ok() == Some(target) {
            let res = r.SetStateAsync(desired).and_then(|set_op| set_op.get());
            crate::log(&format!(
                "[controls] set_radio({target:?}, on={on}) => {:?}",
                res
            ));
        }
    }
}

unsafe fn connect_wmi_root() -> Option<IWbemServices> {
    let locator: IWbemLocator =
        CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER).ok()?;
    let ns = BSTR::from(r"ROOT\WMI");
    let svc = locator
        .ConnectServer(&ns, &BSTR::new(), &BSTR::new(), &BSTR::new(), 0, &BSTR::new(), None)
        .ok()?;
    let _ = CoSetProxyBlanket(
        &svc,
        RPC_C_AUTHN_WINNT,
        RPC_C_AUTHZ_NONE,
        PCWSTR::null(),
        RPC_C_AUTHN_LEVEL_CALL,
        RPC_C_IMP_LEVEL_IMPERSONATE,
        None,
        EOAC_NONE,
    );
    Some(svc)
}

unsafe fn read_wmi_brightness(svc: &IWbemServices) -> Option<u8> {
    let wql = BSTR::from("WQL");
    let query = BSTR::from("SELECT CurrentBrightness FROM WmiMonitorBrightness");
    let enumerator = svc
        .ExecQuery(
            &wql,
            &query,
            WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY,
            None,
        )
        .ok()?;
    let mut objs: [Option<IWbemClassObject>; 1] = [None];
    let mut returned = 0u32;
    let _ = enumerator.Next(WBEM_INFINITE, &mut objs, &mut returned);
    if returned == 0 {
        return None;
    }
    let obj = objs[0].as_ref()?;
    let prop = crate::wide("CurrentBrightness");
    let mut val = VARIANT::default();
    obj.Get(PCWSTR(prop.as_ptr()), 0, &mut val, None, None).ok()?;
    let raw = val.as_raw();
    if raw.Anonymous.Anonymous.vt == 17 {
        // VT_UI1 (WMI uint8)
        let b = raw.Anonymous.Anonymous.Anonymous.bVal;
        return Some(b.min(100));
    }
    if let Ok(v) = i32::try_from(&val) {
        return Some(v.clamp(0, 100) as u8);
    }
    if let Ok(v) = u32::try_from(&val) {
        return Some(v.min(100) as u8);
    }
    None
}

unsafe fn set_wmi_brightness(svc: &IWbemServices, level: u8) -> bool {
    let wql = BSTR::from("WQL");
    let query = BSTR::from("SELECT * FROM WmiMonitorBrightnessMethods");
    let Ok(enumerator) = svc.ExecQuery(
        &wql,
        &query,
        WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY,
        None,
    ) else {
        return false;
    };
    let mut objs: [Option<IWbemClassObject>; 1] = [None];
    let mut returned = 0u32;
    let _ = enumerator.Next(WBEM_INFINITE, &mut objs, &mut returned);
    if returned == 0 {
        return false;
    }
    let Some(instance) = objs[0].as_ref() else {
        return false;
    };

    let path_prop = crate::wide("__RELPATH");
    let mut path_var = VARIANT::default();
    if instance
        .Get(PCWSTR(path_prop.as_ptr()), 0, &mut path_var, None, None)
        .is_err()
    {
        return false;
    }
    let Ok(rel_path) = BSTR::try_from(&path_var) else {
        return false;
    };

    let class_name = BSTR::from("WmiMonitorBrightnessMethods");
    let mut class_obj: Option<IWbemClassObject> = None;
    if svc
        .GetObject(&class_name, Default::default(), None, Some(&mut class_obj), None)
        .is_err()
    {
        return false;
    }
    let Some(class_obj) = class_obj else {
        return false;
    };

    let method_w = crate::wide("WmiSetBrightness");
    let mut in_sig: Option<IWbemClassObject> = None;
    if class_obj
        .GetMethod(PCWSTR(method_w.as_ptr()), 0, &mut in_sig, std::ptr::null_mut())
        .is_err()
    {
        return false;
    }
    let Some(in_sig) = in_sig else {
        return false;
    };
    let Ok(in_params) = in_sig.SpawnInstance(0) else {
        return false;
    };

    let timeout_w = crate::wide("Timeout");
    let brightness_w = crate::wide("Brightness");
    // WMI COM 接口对 CIM_UINT32 要求 VT_I4 (i32)，传 VT_UI4 会报 WBEM_E_TYPE_MISMATCH
    let v_timeout = VARIANT::from(0i32);
    let v_level = VARIANT::from(level.min(100));
    if let Err(e) = in_params.Put(PCWSTR(timeout_w.as_ptr()), 0, &v_timeout, 0) {
        crate::log(&format!("[controls] WMI Put(Timeout) failed: {e}"));
        return false;
    }
    if let Err(e) = in_params.Put(PCWSTR(brightness_w.as_ptr()), 0, &v_level, 0) {
        crate::log(&format!("[controls] WMI Put(Brightness) failed: {e}"));
        return false;
    }

    let method_bstr = BSTR::from("WmiSetBrightness");
    match svc.ExecMethod(
        &rel_path,
        &method_bstr,
        Default::default(),
        None,
        &in_params,
        None,
        None,
    ) {
        Ok(()) => true,
        Err(e) => {
            crate::log(&format!("[controls] WMI ExecMethod(WmiSetBrightness) failed: {e}"));
            false
        }
    }
}

unsafe extern "system" fn collect_monitors_proc(
    hmon: HMONITOR,
    _hdc: HDC,
    _rect: *mut RECT,
    data: LPARAM,
) -> BOOL {
    let list = &mut *(data.0 as *mut Vec<HMONITOR>);
    list.push(hmon);
    BOOL(1)
}

unsafe fn enumerate_monitors() -> Vec<HMONITOR> {
    let mut list = Vec::new();
    let _ = EnumDisplayMonitors(
        HDC::default(),
        None,
        Some(collect_monitors_proc),
        LPARAM(&mut list as *mut Vec<HMONITOR> as isize),
    );
    list
}

unsafe fn read_ddc_brightness() -> Option<u8> {
    for hmon in enumerate_monitors() {
        let mut count = 0u32;
        if GetNumberOfPhysicalMonitorsFromHMONITOR(hmon, &mut count).is_err() || count == 0 {
            continue;
        }
        let mut mons = vec![PHYSICAL_MONITOR::default(); count as usize];
        if GetPhysicalMonitorsFromHMONITOR(hmon, &mut mons).is_err() {
            continue;
        }
        let mut result = None;
        for m in &mons {
            let mut min = 0u32;
            let mut cur = 0u32;
            let mut max = 0u32;
            if GetMonitorBrightness(m.hPhysicalMonitor, &mut min, &mut cur, &mut max) != 0
                && max > min
            {
                let pct = ((cur.saturating_sub(min) as f32 / (max - min) as f32) * 100.0)
                    .clamp(0.0, 100.0)
                    .round() as u8;
                result = Some(pct);
                break;
            }
        }
        let _ = DestroyPhysicalMonitors(&mons);
        if result.is_some() {
            return result;
        }
    }
    None
}

unsafe fn set_ddc_brightness(level: u8) -> bool {
    let mut any_ok = false;
    for hmon in enumerate_monitors() {
        let mut count = 0u32;
        if GetNumberOfPhysicalMonitorsFromHMONITOR(hmon, &mut count).is_err() || count == 0 {
            continue;
        }
        let mut mons = vec![PHYSICAL_MONITOR::default(); count as usize];
        if GetPhysicalMonitorsFromHMONITOR(hmon, &mut mons).is_err() {
            continue;
        }
        for m in &mons {
            let mut min = 0u32;
            let mut cur = 0u32;
            let mut max = 0u32;
            if GetMonitorBrightness(m.hPhysicalMonitor, &mut min, &mut cur, &mut max) != 0
                && max > min
            {
                let target = min
                    + (((max - min) as f32 * (level.min(100) as f32 / 100.0)).round() as u32);
                if SetMonitorBrightness(m.hPhysicalMonitor, target) != 0 {
                    any_ok = true;
                }
            }
        }
        let _ = DestroyPhysicalMonitors(&mons);
    }
    any_ok
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_allowed_settings_uris() {
        assert_eq!(settings_uri_for("dnd"), Some("ms-settings:notifications"));
        assert_eq!(settings_uri_for("wifi"), Some("ms-settings:network-wifi"));
        assert_eq!(settings_uri_for("bluetooth"), Some("ms-settings:bluetooth"));
        assert_eq!(settings_uri_for("sound"), Some("ms-settings:sound"));
        assert_eq!(settings_uri_for("battery"), Some("ms-settings:powersleep"));
        assert_eq!(settings_uri_for("invalid"), None);
    }

    #[test]
    fn live_controls_read_and_noop_write_smoke() {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let _ = RoInitialize(RO_INIT_MULTITHREADED);
            let wmi = connect_wmi_root();
            let b = wmi.as_ref().and_then(|s| read_wmi_brightness(s));
            let wmi_write_ok = match (wmi.as_ref(), b) {
                (Some(s), Some(cur)) => set_wmi_brightness(s, cur),
                _ => false,
            };
            let vol = read_system_volume();
            let mut bat = ControlsSnapshot::default();
            read_battery(&mut bat);
            let radios = read_radios();
            println!(
                "LIVE_CONTROLS: wmi_connected={} brightness={:?} wmi_write_same_ok={} vol={:?} has_bat={} bat_pct={} radios={:?}",
                wmi.is_some(),
                b,
                wmi_write_ok,
                vol,
                bat.has_battery,
                bat.battery_percent,
                radios
            );
            assert!(vol.is_some(), "should read system volume via Core Audio");
        }
    }
}
