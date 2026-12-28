//! 公开 Win32 Native Wi-Fi API (`wlanapi.dll`) 与 WinRT 蓝牙设备枚举模块。
//!
//! - Wi-Fi：扫描附近热点、列出已保存配置、一键连接已保存网络、写入用户级 Profile 连接加密热点、断开当前连接（均无需管理员权限）
//! - 蓝牙：枚举已配对经典蓝牙与 BLE 设备及其连接状态、设备分类（无需管理员权限）

use std::collections::{HashMap, HashSet};
use std::ffi::c_void;

use windows::core::{GUID, PCWSTR};
use windows::Devices::Bluetooth::{
    BluetoothConnectionStatus, BluetoothDevice, BluetoothLEDevice, BluetoothMajorClass,
};
use windows::Devices::Enumeration::DeviceInformation;
use windows::Win32::Foundation::{ERROR_SUCCESS, HANDLE};
use windows::Win32::NetworkManagement::WiFi::{
    dot11_BSS_type_infrastructure, wlan_connection_mode_profile, wlan_interface_state_connected,
    wlan_intf_opcode_current_connection, WlanCloseHandle, WlanConnect, WlanDisconnect,
    WlanEnumInterfaces, WlanFreeMemory, WlanGetAvailableNetworkList, WlanGetProfileList,
    WlanOpenHandle, WlanQueryInterface, WlanScan, WlanSetProfile, DOT11_AUTH_ALGO_80211_OPEN,
    DOT11_AUTH_ALGO_RSNA_PSK, DOT11_AUTH_ALGO_WPA3_SAE, DOT11_AUTH_ALGO_WPA_PSK,
    WLAN_AVAILABLE_NETWORK, WLAN_AVAILABLE_NETWORK_CONNECTED, WLAN_AVAILABLE_NETWORK_HAS_PROFILE,
    WLAN_AVAILABLE_NETWORK_LIST, WLAN_CONNECTION_ATTRIBUTES, WLAN_CONNECTION_PARAMETERS,
    WLAN_INTERFACE_INFO_LIST, WLAN_PROFILE_INFO_LIST, WLAN_PROFILE_USER,
};
use windows::Win32::System::WinRT::{RoInitialize, RO_INIT_MULTITHREADED};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WifiNetworkItem {
    pub ssid: String,
    pub signal: u32,
    pub secured: bool,
    pub connected: bool,
    pub has_profile: bool,
    pub auth: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BluetoothDeviceItem {
    pub id: String,
    pub name: String,
    pub connected: bool,
    pub kind: String,
    pub is_le: bool,
}

struct WlanHandle(HANDLE);

impl Drop for WlanHandle {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            unsafe {
                let _ = WlanCloseHandle(self.0, None);
            }
        }
    }
}

unsafe fn open_wlan() -> Result<WlanHandle, String> {
    let mut negotiated = 0u32;
    let mut handle = HANDLE::default();
    let ret = WlanOpenHandle(2, None, &mut negotiated, &mut handle);
    if ret != ERROR_SUCCESS.0 {
        return Err(format!("WlanOpenHandle failed ({ret})"));
    }
    Ok(WlanHandle(handle))
}

unsafe fn first_wlan_interface(handle: HANDLE) -> Result<GUID, String> {
    let mut list_ptr: *mut WLAN_INTERFACE_INFO_LIST = std::ptr::null_mut();
    let ret = WlanEnumInterfaces(handle, None, &mut list_ptr);
    if ret != ERROR_SUCCESS.0 || list_ptr.is_null() {
        return Err(format!("WlanEnumInterfaces failed ({ret})"));
    }
    let count = (*list_ptr).dwNumberOfItems as usize;
    let res = if count == 0 {
        Err("未检测到可用 Wi-Fi 网卡".to_string())
    } else {
        Ok((*list_ptr).InterfaceInfo[0].InterfaceGuid)
    };
    WlanFreeMemory(list_ptr as *const c_void);
    res
}

unsafe fn read_current_connection(handle: HANDLE, iface: &GUID) -> Option<(String, u8)> {
    let mut data_size = 0u32;
    let mut data_ptr: *mut c_void = std::ptr::null_mut();
    let ret = WlanQueryInterface(
        handle,
        iface,
        wlan_intf_opcode_current_connection,
        None,
        &mut data_size,
        &mut data_ptr,
        None,
    );
    if ret != ERROR_SUCCESS.0 || data_ptr.is_null() {
        return None;
    }
    let attrs = &*(data_ptr as *const WLAN_CONNECTION_ATTRIBUTES);
    let is_connected = attrs.isState == wlan_interface_state_connected;
    let raw = &attrs.wlanAssociationAttributes.dot11Ssid;
    let len = (raw.uSSIDLength as usize).min(raw.ucSSID.len());
    let ssid = String::from_utf8_lossy(&raw.ucSSID[..len]).to_string();
    let signal = attrs.wlanAssociationAttributes.wlanSignalQuality.min(100) as u8;
    WlanFreeMemory(data_ptr);
    if !is_connected || ssid.is_empty() {
        None
    } else {
        Some((ssid, signal))
    }
}

unsafe fn read_current_connected_ssid(handle: HANDLE, iface: &GUID) -> Option<String> {
    read_current_connection(handle, iface).map(|(ssid, _)| ssid)
}

/// 查询当前已连接的 Wi-Fi 热点 SSID 与信号强度（0~100）。
pub fn current_wifi_connection() -> Option<(String, u8)> {
    unsafe {
        let h = open_wlan().ok()?;
        let mut list_ptr: *mut WLAN_INTERFACE_INFO_LIST = std::ptr::null_mut();
        let ret = WlanEnumInterfaces(h.0, None, &mut list_ptr);
        if ret != ERROR_SUCCESS.0 || list_ptr.is_null() {
            return None;
        }
        let count = (*list_ptr).dwNumberOfItems as usize;
        let ifaces = std::slice::from_raw_parts((*list_ptr).InterfaceInfo.as_ptr(), count);
        let mut found = None;
        for info in ifaces {
            if info.isState == wlan_interface_state_connected {
                if let Some(conn) = read_current_connection(h.0, &info.InterfaceGuid) {
                    found = Some(conn);
                    break;
                }
            }
        }
        WlanFreeMemory(list_ptr as *const c_void);
        found
    }
}

unsafe fn read_profile_names(handle: HANDLE, iface: &GUID) -> HashSet<String> {
    let mut out = HashSet::new();
    let mut list_ptr: *mut WLAN_PROFILE_INFO_LIST = std::ptr::null_mut();
    let ret = WlanGetProfileList(handle, iface, None, &mut list_ptr);
    if ret != ERROR_SUCCESS.0 || list_ptr.is_null() {
        return out;
    }
    let count = (*list_ptr).dwNumberOfItems as usize;
    let profiles = std::slice::from_raw_parts((*list_ptr).ProfileInfo.as_ptr(), count);
    for p in profiles {
        let len = p.strProfileName.iter().position(|&c| c == 0).unwrap_or(p.strProfileName.len());
        let name = String::from_utf16_lossy(&p.strProfileName[..len]);
        if !name.is_empty() {
            out.insert(name);
        }
    }
    WlanFreeMemory(list_ptr as *const c_void);
    out
}

fn auth_label(net: &WLAN_AVAILABLE_NETWORK) -> &'static str {
    let algo = net.dot11DefaultAuthAlgorithm;
    if algo == DOT11_AUTH_ALGO_80211_OPEN {
        "OPEN"
    } else if algo == DOT11_AUTH_ALGO_WPA3_SAE {
        "WPA3"
    } else if algo == DOT11_AUTH_ALGO_RSNA_PSK {
        "WPA2"
    } else if algo == DOT11_AUTH_ALGO_WPA_PSK {
        "WPA"
    } else {
        "WPA2"
    }
}

/// 枚举当前 Wi-Fi 热点列表；`trigger_scan` 为 true 时顺便请求网卡后台刷新扫描。
pub fn list_wifi_networks(trigger_scan: bool) -> Result<Vec<WifiNetworkItem>, String> {
    unsafe {
        let h = open_wlan()?;
        let iface = first_wlan_interface(h.0)?;
        if trigger_scan {
            let _ = WlanScan(h.0, &iface, None, None, None);
        }
        let connected_ssid = read_current_connected_ssid(h.0, &iface);
        let profiles = read_profile_names(h.0, &iface);

        let mut list_ptr: *mut WLAN_AVAILABLE_NETWORK_LIST = std::ptr::null_mut();
        let ret = WlanGetAvailableNetworkList(h.0, &iface, 0, None, &mut list_ptr);
        if ret != ERROR_SUCCESS.0 || list_ptr.is_null() {
            return Err(format!("WlanGetAvailableNetworkList failed ({ret})"));
        }

        let count = (*list_ptr).dwNumberOfItems as usize;
        let nets = std::slice::from_raw_parts((*list_ptr).Network.as_ptr(), count);
        let mut by_ssid: HashMap<String, WifiNetworkItem> = HashMap::new();

        for n in nets {
            let len = (n.dot11Ssid.uSSIDLength as usize).min(n.dot11Ssid.ucSSID.len());
            if len == 0 {
                continue;
            }
            let ssid = String::from_utf8_lossy(&n.dot11Ssid.ucSSID[..len]).to_string();
            if ssid.trim().is_empty() {
                continue;
            }
            let connected = (n.dwFlags & WLAN_AVAILABLE_NETWORK_CONNECTED) != 0
                || connected_ssid.as_deref() == Some(ssid.as_str());
            let has_profile =
                (n.dwFlags & WLAN_AVAILABLE_NETWORK_HAS_PROFILE) != 0 || profiles.contains(&ssid);
            let secured = n.bSecurityEnabled.as_bool();
            let signal = n.wlanSignalQuality.min(100);
            let auth = auth_label(n).to_string();

            by_ssid
                .entry(ssid.clone())
                .and_modify(|existing| {
                    existing.connected |= connected;
                    existing.has_profile |= has_profile;
                    if signal > existing.signal {
                        existing.signal = signal;
                    }
                })
                .or_insert(WifiNetworkItem {
                    ssid,
                    signal,
                    secured,
                    connected,
                    has_profile,
                    auth,
                });
        }
        WlanFreeMemory(list_ptr as *const c_void);

        let mut items: Vec<WifiNetworkItem> = by_ssid.into_values().collect();
        items.sort_by(|a, b| {
            b.connected
                .cmp(&a.connected)
                .then_with(|| b.has_profile.cmp(&a.has_profile))
                .then_with(|| b.signal.cmp(&a.signal))
                .then_with(|| a.ssid.cmp(&b.ssid))
        });
        items.truncate(20);
        Ok(items)
    }
}

fn xml_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(ch),
        }
    }
    out
}

fn build_wlan_profile_xml(ssid: &str, password: Option<&str>) -> String {
    let esc_ssid = xml_escape(ssid);
    match password.filter(|p| !p.is_empty()) {
        Some(pwd) => {
            let esc_pwd = xml_escape(pwd);
            format!(
                r#"<?xml version="1.0"?>
<WLANProfile xmlns="http://www.microsoft.com/networking/WLAN/profile/v1">
  <name>{esc_ssid}</name>
  <SSIDConfig><SSID><name>{esc_ssid}</name></SSID></SSIDConfig>
  <connectionType>ESS</connectionType>
  <connectionMode>auto</connectionMode>
  <MSM>
    <security>
      <authEncryption>
        <authentication>WPA2PSK</authentication>
        <encryption>AES</encryption>
        <useOneX>false</useOneX>
      </authEncryption>
      <sharedKey>
        <keyType>passPhrase</keyType>
        <protected>false</protected>
        <keyMaterial>{esc_pwd}</keyMaterial>
      </sharedKey>
    </security>
  </MSM>
</WLANProfile>"#
            )
        }
        None => {
            format!(
                r#"<?xml version="1.0"?>
<WLANProfile xmlns="http://www.microsoft.com/networking/WLAN/profile/v1">
  <name>{esc_ssid}</name>
  <SSIDConfig><SSID><name>{esc_ssid}</name></SSID></SSIDConfig>
  <connectionType>ESS</connectionType>
  <connectionMode>manual</connectionMode>
  <MSM>
    <security>
      <authEncryption>
        <authentication>open</authentication>
        <encryption>none</encryption>
        <useOneX>false</useOneX>
      </authEncryption>
    </security>
  </MSM>
</WLANProfile>"#
            )
        }
    }
}

/// 连接指定 Wi-Fi：已保存配置直接连；未保存或提供密码时先写入用户级 Profile 再连接。
pub fn connect_wifi(ssid: &str, password: Option<&str>) -> Result<(), String> {
    let clean_ssid = ssid.trim();
    if clean_ssid.is_empty() {
        return Err("Wi-Fi 名称不能为空".to_string());
    }
    unsafe {
        let h = open_wlan()?;
        let iface = first_wlan_interface(h.0)?;
        let profiles = read_profile_names(h.0, &iface);
        let need_profile = !profiles.contains(clean_ssid) || password.is_some_and(|p| !p.is_empty());

        if need_profile {
            let xml = build_wlan_profile_xml(clean_ssid, password);
            let xml_w = crate::wide(&xml);
            let mut reason_code = 0u32;
            let ret = WlanSetProfile(
                h.0,
                &iface,
                WLAN_PROFILE_USER,
                PCWSTR(xml_w.as_ptr()),
                PCWSTR::null(),
                true,
                None,
                &mut reason_code,
            );
            if ret != ERROR_SUCCESS.0 {
                return Err(format!("保存 Wi-Fi 配置失败 (code={ret}, reason={reason_code})"));
            }
        }

        let profile_w = crate::wide(clean_ssid);
        let params = WLAN_CONNECTION_PARAMETERS {
            wlanConnectionMode: wlan_connection_mode_profile,
            strProfile: PCWSTR(profile_w.as_ptr()),
            pDot11Ssid: std::ptr::null_mut(),
            pDesiredBssidList: std::ptr::null_mut(),
            dot11BssType: dot11_BSS_type_infrastructure,
            dwFlags: 0,
        };
        let ret = WlanConnect(h.0, &iface, &params, None);
        if ret != ERROR_SUCCESS.0 {
            return Err(format!("连接 Wi-Fi 失败 (code={ret})"));
        }
        Ok(())
    }
}

/// 断开当前 Wi-Fi 连接。
pub fn disconnect_wifi() -> Result<(), String> {
    unsafe {
        let h = open_wlan()?;
        let iface = first_wlan_interface(h.0)?;
        let ret = WlanDisconnect(h.0, &iface, None);
        if ret != ERROR_SUCCESS.0 {
            return Err(format!("断开 Wi-Fi 失败 (code={ret})"));
        }
        Ok(())
    }
}

fn infer_bt_kind(name: &str, major: Option<BluetoothMajorClass>) -> &'static str {
    if let Some(m) = major {
        if m == BluetoothMajorClass::AudioVideo {
            return "audio";
        }
        if m == BluetoothMajorClass::Phone {
            return "phone";
        }
        if m == BluetoothMajorClass::Computer {
            return "computer";
        }
        if m == BluetoothMajorClass::Peripheral {
            let low = name.to_lowercase();
            if low.contains("mouse") || low.contains("鼠标") {
                return "mouse";
            }
            if low.contains("keyboard") || low.contains("键盘") {
                return "keyboard";
            }
            return "peripheral";
        }
    }
    let low = name.to_lowercase();
    if low.contains("tws")
        || low.contains("pods")
        || low.contains("buds")
        || low.contains("head")
        || low.contains("speaker")
        || low.contains("audio")
        || low.contains("耳机")
        || low.contains("音箱")
    {
        "audio"
    } else if low.contains("mouse") || low.contains("鼠标") {
        "mouse"
    } else if low.contains("keyboard") || low.contains("键盘") {
        "keyboard"
    } else if low.contains("iphone") || low.contains("phone") || low.contains("手机") {
        "phone"
    } else {
        "other"
    }
}

/// 枚举已配对的经典蓝牙与 BLE 设备（合并同名设备，优先保留已连接状态）。
pub fn list_bluetooth_devices() -> Vec<BluetoothDeviceItem> {
    unsafe {
        let _ = RoInitialize(RO_INIT_MULTITHREADED);
    }
    let mut by_name: HashMap<String, BluetoothDeviceItem> = HashMap::new();

    if let Ok(sel) = BluetoothDevice::GetDeviceSelectorFromPairingState(true) {
        if let Ok(op) = DeviceInformation::FindAllAsyncAqsFilter(&sel) {
            if let Ok(list) = op.get() {
                for info in list {
                    let Ok(id) = info.Id() else { continue };
                    let Ok(name) = info.Name() else { continue };
                    let name_s = name.to_string().trim().to_string();
                    if name_s.is_empty() {
                        continue;
                    }
                    let (connected, major) = BluetoothDevice::FromIdAsync(&id)
                        .and_then(|o| o.get())
                        .map(|dev| {
                            let conn = dev.ConnectionStatus().ok()
                                == Some(BluetoothConnectionStatus::Connected);
                            let maj = dev.ClassOfDevice().ok().and_then(|c| c.MajorClass().ok());
                            (conn, maj)
                        })
                        .unwrap_or((false, None));
                    let kind = infer_bt_kind(&name_s, major).to_string();
                    let key = name_s.to_lowercase();
                    by_name
                        .entry(key)
                        .and_modify(|e| {
                            e.connected |= connected;
                            if e.kind == "other" && kind != "other" {
                                e.kind = kind.clone();
                            }
                            e.is_le = false;
                        })
                        .or_insert(BluetoothDeviceItem {
                            id: id.to_string(),
                            name: name_s,
                            connected,
                            kind,
                            is_le: false,
                        });
                }
            }
        }
    }

    if let Ok(sel) = BluetoothLEDevice::GetDeviceSelectorFromPairingState(true) {
        if let Ok(op) = DeviceInformation::FindAllAsyncAqsFilter(&sel) {
            if let Ok(list) = op.get() {
                for info in list {
                    let Ok(id) = info.Id() else { continue };
                    let Ok(name) = info.Name() else { continue };
                    let name_s = name.to_string().trim().to_string();
                    if name_s.is_empty() {
                        continue;
                    }
                    let connected = BluetoothLEDevice::FromIdAsync(&id)
                        .and_then(|o| o.get())
                        .map(|dev| {
                            dev.ConnectionStatus().ok() == Some(BluetoothConnectionStatus::Connected)
                        })
                        .unwrap_or(false);
                    let kind = infer_bt_kind(&name_s, None).to_string();
                    let key = name_s.to_lowercase();
                    by_name
                        .entry(key)
                        .and_modify(|e| {
                            e.connected |= connected;
                        })
                        .or_insert(BluetoothDeviceItem {
                            id: id.to_string(),
                            name: name_s,
                            connected,
                            kind,
                            is_le: true,
                        });
                }
            }
        }
    }

    let mut out: Vec<BluetoothDeviceItem> = by_name.into_values().collect();
    out.sort_by(|a, b| b.connected.cmp(&a.connected).then_with(|| a.name.cmp(&b.name)));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xml_escapes_special_chars() {
        assert_eq!(xml_escape(r#"A&B<"C">'D'"#), "A&amp;B&lt;&quot;C&quot;&gt;&apos;D&apos;");
    }

    #[test]
    fn live_wifi_and_bt_enumeration_smoke() {
        let cur = current_wifi_connection();
        let wifi = list_wifi_networks(false);
        let bt = list_bluetooth_devices();
        println!(
            "LIVE_NETWORK: current_wifi={:?} wifi={:?} bt={:?}",
            cur,
            wifi.as_ref().map(|v| v.len()),
            bt
        );
        assert!(wifi.is_ok(), "should enumerate Wi-Fi networks: {:?}", wifi);
    }
}
