use crate::config::ModuleMode;
use crate::{ModuleFactory, MonitorModule, ProcessInfo};
use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UwpKillerConfig {
    #[serde(default)]
    pub mode: ModuleMode,

    #[serde(default = "default_target_processes")]
    pub target_processes: Vec<String>,
}

fn default_target_processes() -> Vec<String> {
    vec![
        "onenote.exe".to_string(),
        "officehub.exe".to_string(),
        "xboxapp.exe".to_string(),
        "copilot.exe".to_string(),
        "ms-teams.exe".to_string(),
        "teams.exe".to_string(),
    ]
}

pub struct UwpKillerModule {
    mode: ModuleMode,
    is_active: bool,
    target_processes: HashSet<String>,
}

impl UwpKillerModule {
    fn load_config(config_dir: &PathBuf) -> Result<UwpKillerConfig> {
        let modules_dir = config_dir.join("modules");
        std::fs::create_dir_all(&modules_dir)?;

        let config_path = modules_dir.join("uwp_killer.toml");

        if config_path.exists() {
            let content = std::fs::read_to_string(&config_path)?;
            Ok(toml::from_str(&content)?)
        } else {
            let config = UwpKillerConfig::default();
            let content = toml::to_string_pretty(&config)?;
            std::fs::write(&config_path, content)?;
            tracing::info!("Generated default uwp_killer.toml at {:?}", config_path);
            Ok(config)
        }
    }

    fn kill_process(&self, pid: u32, name: &str) -> Result<()> {
        #[cfg(windows)]
        {
            use windows::Win32::Foundation::CloseHandle;
            use windows::Win32::System::Threading::*;

            unsafe {
                let handle = OpenProcess(PROCESS_TERMINATE, false, pid)?;

                if !handle.is_invalid() {
                    if TerminateProcess(handle, 1).is_ok() {
                        tracing::info!("Terminated UWP process '{}' (PID: {})", name, pid);
                    } else {
                        tracing::warn!("Failed to terminate process '{}' (PID: {})", name, pid);
                    }
                    let _ = CloseHandle(handle);
                } else {
                    tracing::warn!(
                        "Could not open process '{}' (PID: {}) for termination",
                        name,
                        pid
                    );
                }
            }
        }

        #[cfg(not(windows))]
        {
            let _ = (pid, name);
            tracing::warn!("UWP killer module only supported on Windows");
        }

        Ok(())
    }
}

impl Default for UwpKillerConfig {
    fn default() -> Self {
        Self {
            mode: ModuleMode::Auto,
            target_processes: default_target_processes(),
        }
    }
}

impl ModuleFactory for UwpKillerModule {
    fn module_name() -> &'static str {
        "uwp_killer"
    }

    fn create(config_dir: &PathBuf) -> Result<Box<dyn MonitorModule>> {
        let config = Self::load_config(config_dir)?;
        let target_set: HashSet<String> = config
            .target_processes
            .iter()
            .map(|s| s.to_lowercase())
            .collect();
        let is_active = match config.mode {
            ModuleMode::On => true,
            ModuleMode::Off => false,
            ModuleMode::Auto => false,
        };

        Ok(Box::new(Self {
            mode: config.mode,
            is_active,
            target_processes: target_set,
        }))
    }
}

impl MonitorModule for UwpKillerModule {
    fn name(&self) -> &str {
        "uwp_killer"
    }

    fn description(&self) -> &str {
        "Kills specified UWP/idle processes when gaming mode is active"
    }

    fn on_process_detected(&mut self, _trigger: &crate::ProcessTrigger) -> Result<()> {
        Ok(())
    }

    fn on_processes_update(&mut self, all_processes: &[ProcessInfo]) -> Result<()> {
        if self.mode == ModuleMode::Off || (self.mode == ModuleMode::Auto && !self.is_active) {
            return Ok(());
        }

        for process in all_processes {
            let process_name_lower = process.name.to_lowercase();

            if self.target_processes.contains(&process_name_lower) && !process.is_foreground {
                if let Err(e) = self.kill_process(process.pid, &process.name) {
                    tracing::error!(
                        "Failed to kill process '{}' (PID {}): {}",
                        process.name,
                        process.pid,
                        e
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
}
