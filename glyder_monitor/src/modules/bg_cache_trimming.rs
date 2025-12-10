use crate::config::ModuleMode;
use crate::{ModuleFactory, MonitorModule, ProcessInfo, ProcessTrigger};
use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BgCacheTrimmingConfig {
    #[serde(default)]
    pub mode: ModuleMode,
}

pub struct BgCacheTrimmingModule {
    mode: ModuleMode,
    is_active: bool,
    trimmed_processes: HashMap<u32, String>,
}

impl BgCacheTrimmingModule {
    fn load_config(config_dir: &PathBuf) -> Result<BgCacheTrimmingConfig> {
        let modules_dir = config_dir.join("modules");
        std::fs::create_dir_all(&modules_dir)?;

        let config_path = modules_dir.join("bg_cache_trimming.toml");

        if config_path.exists() {
            let content = std::fs::read_to_string(&config_path)?;
            Ok(toml::from_str(&content)?)
        } else {
            let config = BgCacheTrimmingConfig::default();
            let content = toml::to_string_pretty(&config)?;
            std::fs::write(&config_path, content)?;
            tracing::info!(
                "Generated default bg_cache_trimming.toml at {:?}",
                config_path
            );
            Ok(config)
        }
    }

    fn trim_cache(&self, pid: u32, name: &str) -> Result<()> {
        #[cfg(windows)]
        {
            use windows::Win32::Foundation::CloseHandle;
            use windows::Win32::System::Threading::*;

            unsafe {
                let handle = OpenProcess(PROCESS_SET_QUOTA, false, pid)?;

                if !handle.is_invalid() {
                    let result = SetProcessWorkingSetSize(handle, usize::MAX, usize::MAX);
                    if result.is_ok() {
                        tracing::debug!(
                            "Trimmed cache for background process '{}' (PID: {})",
                            name,
                            pid
                        );
                    } else {
                        tracing::warn!(
                            "Failed to trim cache for '{}' (PID: {}): {:?}",
                            name,
                            pid,
                            result
                        );
                    }
                    let _ = CloseHandle(handle);
                }
            }
        }

        #[cfg(not(windows))]
        {
            let _ = (pid, name);
            tracing::warn!("Background cache trimming module only supported on Windows");
        }

        Ok(())
    }

    fn restore_cache(&self, pid: u32, name: &str) -> Result<()> {
        #[cfg(windows)]
        {
            use windows::Win32::Foundation::CloseHandle;
            use windows::Win32::System::Threading::*;

            unsafe {
                let handle = OpenProcess(PROCESS_SET_QUOTA, false, pid)?;
                if !handle.is_invalid() {
                    if SetProcessWorkingSetSize(handle, 0, usize::MAX).is_ok() {
                        tracing::debug!("Restored cache for '{}' (PID: {})", name, pid);
                    }
                    let _ = CloseHandle(handle);
                }
            }
        }

        #[cfg(not(windows))]
        {
            let _ = (pid, name);
        }

        Ok(())
    }
}

impl Default for BgCacheTrimmingConfig {
    fn default() -> Self {
        Self {
            mode: ModuleMode::Auto,
        }
    }
}

impl ModuleFactory for BgCacheTrimmingModule {
    fn module_name() -> &'static str {
        "bg_cache_trimming"
    }

    fn create(config_dir: &PathBuf) -> Result<Box<dyn MonitorModule>> {
        let config = Self::load_config(config_dir)?;
        let is_active = match config.mode {
            ModuleMode::On => true,
            ModuleMode::Off => false,
            ModuleMode::Auto => false,
        };
        Ok(Box::new(Self {
            mode: config.mode,
            is_active,
            trimmed_processes: HashMap::new(),
        }))
    }
}

impl MonitorModule for BgCacheTrimmingModule {
    fn name(&self) -> &str {
        "bg_cache_trimming"
    }

    fn description(&self) -> &str {
        "Trims cache for background processes to free RAM"
    }

    fn on_process_detected(&mut self, _trigger: &ProcessTrigger) -> Result<()> {
        Ok(())
    }

    fn on_processes_update(&mut self, all_processes: &[ProcessInfo]) -> Result<()> {
        if self.mode == ModuleMode::Off || (self.mode == ModuleMode::Auto && !self.is_active) {
            return Ok(());
        }

        for process in all_processes {
            if process.is_whitelisted || process.is_blacklisted {
                continue;
            }

            if !process.is_foreground && !process.is_system_process {
                if !self.trimmed_processes.contains_key(&process.pid) {
                    if let Err(e) = self.trim_cache(process.pid, &process.name) {
                        tracing::error!(
                            "Failed to trim cache for '{}' (PID {}): {}",
                            process.name,
                            process.pid,
                            e
                        );
                    } else {
                        self.trimmed_processes
                            .insert(process.pid, process.name.clone());
                    }
                }
            }
        }

        let current_pids: HashSet<u32> = all_processes.iter().map(|p| p.pid).collect();
        self.trimmed_processes
            .retain(|pid, _| current_pids.contains(pid));

        Ok(())
    }

    fn on_process_fg_bg_change(
        &mut self,
        process: &ProcessInfo,
        is_now_foreground: bool,
    ) -> Result<()> {
        if self.mode == ModuleMode::Off || (self.mode == ModuleMode::Auto && !self.is_active) {
            return Ok(());
        }

        if process.is_whitelisted || process.is_blacklisted {
            return Ok(());
        }

        if is_now_foreground {
            if self.trimmed_processes.contains_key(&process.pid) {
                self.restore_cache(process.pid, &process.name)?;
                self.trimmed_processes.remove(&process.pid);
                tracing::debug!(
                    "Restored cache for '{}' (PID: {}) - now foreground",
                    process.name,
                    process.pid
                );
            }
        } else {
            if !self.trimmed_processes.contains_key(&process.pid) && !process.is_system_process {
                if let Err(e) = self.trim_cache(process.pid, &process.name) {
                    tracing::error!(
                        "Failed to trim cache for '{}' (PID {}): {}",
                        process.name,
                        process.pid,
                        e
                    );
                } else {
                    self.trimmed_processes
                        .insert(process.pid, process.name.clone());
                    tracing::debug!(
                        "Trimmed cache for '{}' (PID: {}) - now background",
                        process.name,
                        process.pid
                    );
                }
            }
        }

        Ok(())
    }

    fn is_enabled(&self) -> bool {
        match self.mode {
            ModuleMode::On => true,
            ModuleMode::Off => false,
            ModuleMode::Auto => self.is_active,
        }
    }

    fn set_enabled(&mut self, enabled: bool) {
        if self.mode == ModuleMode::Auto {
            self.is_active = enabled;
        }
    }

    fn get_mode(&self) -> ModuleMode {
        self.mode
    }

    fn set_mode(&mut self, mode: ModuleMode) {
        self.mode = mode;
    }

    fn on_shutdown(&mut self) -> Result<()> {
        let processes: Vec<(u32, String)> = self
            .trimmed_processes
            .iter()
            .map(|(pid, name)| (*pid, name.clone()))
            .collect();
        for (pid, name) in processes {
            if let Err(e) = self.restore_cache(pid, &name) {
                tracing::warn!(
                    "Failed to restore cache for '{}' (PID {}): {}",
                    name,
                    pid,
                    e
                );
            } else {
                self.trimmed_processes.remove(&pid);
            }
        }
        tracing::info!("Restored cache for all trimmed processes");
        Ok(())
    }
}
