//! Login autostart.
//!
//! Windows uses a per-user scheduled task (the same mechanism the native
//! workbench used) so the app can start with the session without admin rights
//! and without touching `HKCU\...\Run` keys by hand. Other platforms report
//! "unsupported" instead of pretending.

#[cfg(target_os = "windows")]
use std::process::{Command, Stdio};

#[cfg(target_os = "windows")]
use crate::state::RUNTIME_TASK;

/// `schtasks` is a console program: without `CREATE_NO_WINDOW` every query or
/// toggle flashes a console window over the GUI.
#[cfg(target_os = "windows")]
fn schtasks() -> Command {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let mut command = Command::new("schtasks");
    command
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW);
    command
}

#[cfg(target_os = "windows")]
pub fn is_enabled() -> bool {
    schtasks()
        .args(["/query", "/tn", RUNTIME_TASK])
        .status()
        .map(|status| status.success())
        .unwrap_or(false)
}

#[cfg(target_os = "windows")]
pub fn set(enabled: bool) -> Result<(), String> {
    let status = if enabled {
        let exe =
            std::env::current_exe().map_err(|error| format!("定位可执行文件失败: {error}"))?;
        let run = format!("\"{}\" --silent", exe.display());
        schtasks()
            .args(["/create", "/tn", RUNTIME_TASK, "/tr", &run, "/sc", "onlogon", "/f"])
            .status()
    } else {
        schtasks()
            .args(["/delete", "/tn", RUNTIME_TASK, "/f"])
            .status()
    };
    match status {
        Ok(status) if status.success() => Ok(()),
        Ok(status) => Err(format!("schtasks 退出码 {status}")),
        Err(error) => Err(format!("执行 schtasks 失败: {error}")),
    }
}

#[cfg(not(target_os = "windows"))]
pub fn is_enabled() -> bool {
    false
}

#[cfg(not(target_os = "windows"))]
pub fn set(_enabled: bool) -> Result<(), String> {
    Err("登录自启只在 Windows 上提供".to_string())
}
