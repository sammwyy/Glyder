#[cfg(windows)]
use anyhow::{Context, Result};
#[cfg(windows)]
use std::os::windows::ffi::OsStrExt;
#[cfg(windows)]
use std::path::PathBuf;
#[cfg(windows)]
use windows::core::PCWSTR;
#[cfg(windows)]
use windows::Win32::Foundation::{CloseHandle, HANDLE, HINSTANCE, HWND};
#[cfg(windows)]
use windows::Win32::Security::{GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY};
#[cfg(windows)]
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
#[cfg(windows)]
use windows::Win32::UI::Shell::{ShellExecuteExW, SHELLEXECUTEINFOW};
#[cfg(windows)]
use windows::Win32::UI::WindowsAndMessaging::SW_SHOW;

#[cfg(windows)]
pub fn is_elevated() -> Result<bool> {
    unsafe {
        let mut token = HANDLE::default();

        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).is_err() {
            return Ok(false);
        }

        let mut elevation = TOKEN_ELEVATION::default();
        let mut return_length = 0u32;

        let result = GetTokenInformation(
            token,
            TokenElevation,
            Some(&mut elevation as *mut _ as *mut _),
            std::mem::size_of::<TOKEN_ELEVATION>() as u32,
            &mut return_length,
        );

        let _ = CloseHandle(token);

        if result.is_ok() {
            Ok(elevation.TokenIsElevated != 0)
        } else {
            Ok(false)
        }
    }
}

#[cfg(windows)]
pub fn relaunch_elevated(config_dir: &PathBuf) -> Result<()> {
    let exe_path = std::env::current_exe().context("Failed to get current executable path")?;

    let mut args: Vec<String> = std::env::args().skip(1).collect();
    args.retain(|a| !a.starts_with("--config-dir"));

    let config_dir_arg = format!("--config-dir \"{}\"", config_dir.display());
    args.insert(0, config_dir_arg);

    if !args.iter().any(|a| a == "start") {
        args.insert(0, "start".to_string());
    }

    let cmd_line = args
        .iter()
        .map(|a| shell_escape(a))
        .collect::<Vec<_>>()
        .join(" ");

    let exe_path_wide: Vec<u16> = exe_path.as_os_str().encode_wide().chain(Some(0)).collect();

    let runas_wide: Vec<u16> = "runas".encode_utf16().chain(Some(0)).collect();

    let cmd_line_wide: Vec<u16> = cmd_line.encode_utf16().chain(Some(0)).collect();

    unsafe {
        let mut exec_info = SHELLEXECUTEINFOW {
            cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: 0,
            hwnd: HWND::default(),
            lpVerb: PCWSTR(runas_wide.as_ptr()),
            lpFile: PCWSTR(exe_path_wide.as_ptr()),
            lpParameters: PCWSTR(cmd_line_wide.as_ptr()),
            lpDirectory: PCWSTR::null(),
            nShow: SW_SHOW.0 as i32,
            Anonymous: windows::Win32::UI::Shell::SHELLEXECUTEINFOW_0 {
                hIcon: HANDLE::default(),
            },
            lpIDList: std::ptr::null_mut(),
            lpClass: PCWSTR::null(),
            hkeyClass: windows::Win32::System::Registry::HKEY::default(),
            dwHotKey: 0,
            hInstApp: HINSTANCE::default(),
            hProcess: HANDLE::default(),
        };

        let result = ShellExecuteExW(&mut exec_info);

        if result.is_ok() {
            Ok(())
        } else {
            Err(anyhow::anyhow!(
                "Failed to elevate process. ShellExecuteExW failed"
            ))
        }
    }
}

#[cfg(windows)]
fn shell_escape(s: &str) -> String {
    if s.contains(' ') || s.contains('"') || s.contains('\t') || s.contains('\n') {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}

#[cfg(not(windows))]
pub fn is_elevated() -> Result<bool> {
    Ok(true)
}

#[cfg(not(windows))]
pub fn relaunch_elevated(_config_dir: &PathBuf) -> Result<()> {
    Err(anyhow::anyhow!("Elevation is only supported on Windows"))
}
