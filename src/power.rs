//! 标准公开 Win32 电源与会话控制（锁定、睡眠、休眠、注销、重启、关机）。

use windows::Win32::Foundation::{CloseHandle, GetLastError, ERROR_NOT_ALL_ASSIGNED, HANDLE, LUID};
use windows::Win32::Security::{
    AdjustTokenPrivileges, LookupPrivilegeValueW, LUID_AND_ATTRIBUTES, SE_PRIVILEGE_ENABLED,
    SE_SHUTDOWN_NAME, TOKEN_ADJUST_PRIVILEGES, TOKEN_PRIVILEGES, TOKEN_QUERY,
};
use windows::Win32::System::Power::{
    IsPwrHibernateAllowed, IsPwrSuspendAllowed, SetSuspendState,
};
use windows::Win32::System::Shutdown::{
    ExitWindowsEx, LockWorkStation, EWX_LOGOFF, EWX_POWEROFF, EWX_REBOOT,
    SHTDN_REASON_FLAG_PLANNED, SHTDN_REASON_MAJOR_OTHER, SHTDN_REASON_MINOR_OTHER,
};
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PowerAction {
    Lock,
    Sleep,
    Hibernate,
    SignOut,
    Restart,
    Shutdown,
}

impl PowerAction {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "lock" => Some(Self::Lock),
            "sleep" => Some(Self::Sleep),
            "hibernate" => Some(Self::Hibernate),
            "sign_out" => Some(Self::SignOut),
            "restart" => Some(Self::Restart),
            "shutdown" => Some(Self::Shutdown),
            _ => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Lock => "锁屏",
            Self::Sleep => "睡眠",
            Self::Hibernate => "休眠",
            Self::SignOut => "注销",
            Self::Restart => "重启",
            Self::Shutdown => "关机",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PowerCapabilities {
    pub sleep: bool,
    pub hibernate: bool,
}

/// 查询当前系统是否支持睡眠和休眠。
pub fn capabilities() -> PowerCapabilities {
    unsafe {
        PowerCapabilities {
            sleep: IsPwrSuspendAllowed().as_bool(),
            hibernate: IsPwrHibernateAllowed().as_bool(),
        }
    }
}

/// 为当前进程令牌启用 `SE_SHUTDOWN_NAME` 特权（重启/关机必需）。
unsafe fn enable_shutdown_privilege() -> Result<(), String> {
    let mut token = HANDLE::default();
    OpenProcessToken(
        GetCurrentProcess(),
        TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY,
        &mut token,
    )
    .map_err(|e| format!("打开进程令牌失败：{e}"))?;

    let result = (|| -> Result<(), String> {
        let mut luid = LUID::default();
        LookupPrivilegeValueW(None, SE_SHUTDOWN_NAME, &mut luid)
            .map_err(|e| format!("查询关机特权失败：{e}"))?;

        let tp = TOKEN_PRIVILEGES {
            PrivilegeCount: 1,
            Privileges: [LUID_AND_ATTRIBUTES {
                Luid: luid,
                Attributes: SE_PRIVILEGE_ENABLED,
            }],
        };

        AdjustTokenPrivileges(token, false, Some(&tp), 0, None, None)
            .map_err(|e| format!("启用关机特权失败：{e}"))?;

        if GetLastError() == ERROR_NOT_ALL_ASSIGNED {
            return Err("当前进程未分配关机权限".to_string());
        }
        Ok(())
    })();

    let _ = CloseHandle(token);
    result
}

/// 执行指定的电源或会话操作。
pub fn execute(action: PowerAction) -> Result<(), String> {
    crate::log(&format!("[power] execute {:?}", action));
    unsafe {
        match action {
            PowerAction::Lock => LockWorkStation().map_err(|e| format!("调用锁屏接口失败：{e}")),
            PowerAction::Sleep => {
                if !IsPwrSuspendAllowed().as_bool() {
                    return Err("当前系统未启用睡眠功能".to_string());
                }
                let ok = SetSuspendState(false, false, false);
                if !ok.as_bool() {
                    let err = GetLastError();
                    return Err(format!("进入睡眠失败（错误码 {}）", err.0));
                }
                Ok(())
            }
            PowerAction::Hibernate => {
                if !IsPwrHibernateAllowed().as_bool() {
                    return Err("当前系统未启用休眠功能".to_string());
                }
                let ok = SetSuspendState(true, false, false);
                if !ok.as_bool() {
                    let err = GetLastError();
                    return Err(format!("进入休眠失败（错误码 {}）", err.0));
                }
                Ok(())
            }
            PowerAction::SignOut => ExitWindowsEx(
                EWX_LOGOFF,
                SHTDN_REASON_MAJOR_OTHER | SHTDN_REASON_MINOR_OTHER,
            )
            .map_err(|e| format!("注销失败：{e}")),
            PowerAction::Restart => {
                enable_shutdown_privilege()?;
                ExitWindowsEx(
                    EWX_REBOOT,
                    SHTDN_REASON_MAJOR_OTHER
                        | SHTDN_REASON_MINOR_OTHER
                        | SHTDN_REASON_FLAG_PLANNED,
                )
                .map_err(|e| format!("重启失败：{e}"))
            }
            PowerAction::Shutdown => {
                enable_shutdown_privilege()?;
                ExitWindowsEx(
                    EWX_POWEROFF,
                    SHTDN_REASON_MAJOR_OTHER
                        | SHTDN_REASON_MINOR_OTHER
                        | SHTDN_REASON_FLAG_PLANNED,
                )
                .map_err(|e| format!("关机失败：{e}"))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_valid_and_invalid_actions() {
        assert_eq!(PowerAction::parse("lock"), Some(PowerAction::Lock));
        assert_eq!(PowerAction::parse("sleep"), Some(PowerAction::Sleep));
        assert_eq!(
            PowerAction::parse("hibernate"),
            Some(PowerAction::Hibernate)
        );
        assert_eq!(PowerAction::parse("sign_out"), Some(PowerAction::SignOut));
        assert_eq!(PowerAction::parse("restart"), Some(PowerAction::Restart));
        assert_eq!(PowerAction::parse("shutdown"), Some(PowerAction::Shutdown));

        assert_eq!(PowerAction::parse(""), None);
        assert_eq!(PowerAction::parse("reboot"), None);
        assert_eq!(PowerAction::parse("LOCK"), None);
        assert_eq!(PowerAction::parse("unknown"), None);
    }
}
