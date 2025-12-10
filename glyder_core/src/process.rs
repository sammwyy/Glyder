use anyhow::Result;
use glyder_monitor::ProcessInfo;

#[cfg(windows)]
use windows::Win32::Foundation::CloseHandle;
#[cfg(windows)]
use windows::Win32::System::Diagnostics::ToolHelp::*;

pub struct ProcessWatcher {
    last_processes: Vec<ProcessInfo>,
}

impl ProcessWatcher {
    pub fn new() -> Self {
        Self {
            last_processes: Vec::new(),
        }
    }

    #[cfg(windows)]
    pub async fn get_running_processes(&mut self) -> Vec<ProcessInfo> {
        match self.enumerate_processes() {
            Ok(processes) => {
                self.last_processes = processes.clone();
                processes
            }
            Err(e) => {
                tracing::error!("Failed to enumerate processes: {}", e);
                self.last_processes.clone()
            }
        }
    }

    #[cfg(not(windows))]
    pub async fn get_running_processes(&mut self) -> Vec<ProcessInfo> {
        Vec::new()
    }

    #[cfg(windows)]
    fn enumerate_processes(&self) -> Result<Vec<ProcessInfo>> {
        use std::mem;

        unsafe {
            let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0)?;
            if snapshot.is_invalid() {
                return Err(anyhow::anyhow!("Failed to create process snapshot"));
            }

            let mut processes = Vec::new();
            let mut entry = PROCESSENTRY32W {
                dwSize: mem::size_of::<PROCESSENTRY32W>() as u32,
                ..mem::zeroed()
            };

            if Process32FirstW(snapshot, &mut entry).is_ok() {
                loop {
                    let name = String::from_utf16_lossy(
                        &entry.szExeFile[..entry
                            .szExeFile
                            .iter()
                            .position(|&c| c == 0)
                            .unwrap_or(entry.szExeFile.len())],
                    );

                    let pid = entry.th32ProcessID;
                    let is_foreground = Self::is_process_foreground(pid);

                    let name_lower = name.to_lowercase();
                    let is_system_by_name = Self::is_system_process_by_name(&name_lower);
                    let is_system_process = is_system_by_name || Self::is_system_process(pid);

                    processes.push(ProcessInfo {
                        pid,
                        name,
                        cpu_usage: 0.0,
                        memory_usage: 0,
                        is_foreground,
                        is_system_process,
                        is_whitelisted: false,
                        is_blacklisted: false,
                    });

                    if Process32NextW(snapshot, &mut entry).is_err() {
                        break;
                    }
                }
            }

            let _ = CloseHandle(snapshot);
            Ok(processes)
        }
    }

    #[cfg(windows)]
    fn is_process_foreground(pid: u32) -> bool {
        use windows::Win32::Foundation::{BOOL, LPARAM};
        use windows::Win32::UI::WindowsAndMessaging::*;

        unsafe {
            let hwnd = GetForegroundWindow();
            if !hwnd.is_invalid() {
                let mut window_pid: u32 = 0;
                GetWindowThreadProcessId(hwnd, Some(&mut window_pid));
                if window_pid == pid {
                    return true;
                }
            }

            struct EnumData {
                target_pid: u32,
                found: bool,
            }

            unsafe extern "system" fn find_visible_window(
                hwnd: windows::Win32::Foundation::HWND,
                lparam: LPARAM,
            ) -> BOOL {
                let data = &mut *(lparam.0 as *mut EnumData);

                if data.found {
                    return BOOL(0); // Stop enumeration
                }

                let mut window_pid: u32 = 0;
                GetWindowThreadProcessId(hwnd, Some(&mut window_pid));

                if window_pid == data.target_pid {
                    if IsWindowVisible(hwnd).as_bool() {
                        let mut window_text = [0u16; 256];
                        GetWindowTextW(hwnd, &mut window_text);
                        if window_text[0] != 0 && !IsIconic(hwnd).as_bool() {
                            data.found = true;
                            return BOOL(0);
                        }
                    }
                }
                BOOL(1)
            }

            let mut enum_data = EnumData {
                target_pid: pid,
                found: false,
            };

            let _ = EnumWindows(
                Some(find_visible_window),
                LPARAM(&mut enum_data as *mut _ as isize),
            );

            enum_data.found
        }
    }

    #[cfg(not(windows))]
    fn is_process_foreground(_pid: u32) -> bool {
        false
    }

    #[cfg(windows)]
    fn is_system_process(pid: u32) -> bool {
        use windows::Win32::Foundation::CloseHandle;
        use windows::Win32::Security::{
            GetTokenInformation, IsWellKnownSid, TokenUser, TOKEN_QUERY, WELL_KNOWN_SID_TYPE,
        };
        use windows::Win32::System::Threading::{
            OpenProcess, OpenProcessToken, PROCESS_QUERY_INFORMATION,
        };

        unsafe {
            let handle = match OpenProcess(PROCESS_QUERY_INFORMATION, false, pid) {
                Ok(h) => h,
                Err(_) => return true,
            };

            if handle.is_invalid() {
                return true;
            }

            let mut token_handle = windows::Win32::Foundation::HANDLE::default();
            if OpenProcessToken(handle, TOKEN_QUERY, &mut token_handle).is_err() {
                let _ = CloseHandle(handle);
                return true;
            }

            let mut token_user_size: u32 = 0;
            let _ = GetTokenInformation(token_handle, TokenUser, None, 0, &mut token_user_size);

            let mut buffer = vec![0u8; token_user_size as usize];

            let result = GetTokenInformation(
                token_handle,
                TokenUser,
                Some(buffer.as_mut_ptr() as *mut _),
                token_user_size,
                &mut token_user_size,
            );

            let _ = CloseHandle(token_handle);
            let _ = CloseHandle(handle);

            if result.is_err() {
                return true;
            }

            let token_user = &*(buffer.as_ptr() as *const windows::Win32::Security::TOKEN_USER);
            let sid = token_user.User.Sid;

            IsWellKnownSid(sid, WELL_KNOWN_SID_TYPE(1)).as_bool()
                || IsWellKnownSid(sid, WELL_KNOWN_SID_TYPE(2)).as_bool()
                || IsWellKnownSid(sid, WELL_KNOWN_SID_TYPE(3)).as_bool()
        }
    }

    #[cfg(not(windows))]
    fn is_system_process(_pid: u32) -> bool {
        false
    }

    fn is_system_process_by_name(name: &str) -> bool {
        let system_processes = [
            "svchost.exe",
            "services.exe",
            "lsass.exe",
            "winlogon.exe",
            "csrss.exe",
            "smss.exe",
            "dwm.exe",
            "wininit.exe",
            "spoolsv.exe",
            "taskhostw.exe",
            "taskhost.exe",
            "dllhost.exe",
            "rundll32.exe", // Can be system or user, but safer to exclude
            "conhost.exe",
            "audiodg.exe",
            "sihost.exe",
            "runtimebroker.exe",
            "applicationframehost.exe",
            "nvdisplay.container.exe",
            "nvcontainer.exe",
            "nssm.exe",
            // Own processes
            "glyder.exe",
            "glyder-cli.exe",
            "glyder-tweaks.exe",
            "glyder-monitor.exe",
            "glyder-core.exe",
        ];

        system_processes.iter().any(|&sys_proc| name == sys_proc)
    }
}

impl Default for ProcessWatcher {
    fn default() -> Self {
        Self::new()
    }
}
