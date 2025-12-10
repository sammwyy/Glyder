use crate::config::ModuleMode;
use crate::{ModuleFactory, MonitorModule, ProcessTrigger};
use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProcessPriorityConfig {
    #[serde(default)]
    pub mode: ModuleMode,
    #[serde(default = "default_true")]
    pub set_priority_class: bool,
    #[serde(default = "default_true")]
    pub set_thread_priority: bool,
    #[serde(default = "default_true")]
    pub set_process_affinity: bool,
}

fn default_true() -> bool {
    true
}

pub struct ProcessPriorityModule {
    mode: ModuleMode,
    is_active: bool,
    config: ProcessPriorityConfig,
    modified_processes: HashMap<u32, String>,
}

impl ProcessPriorityModule {
    pub fn new() -> Self {
        Self {
            mode: ModuleMode::Auto,
            is_active: false,
            config: ProcessPriorityConfig::default(),
            modified_processes: HashMap::new(),
        }
    }

    fn load_config(config_dir: &PathBuf) -> Result<ProcessPriorityConfig> {
        let modules_dir = config_dir.join("modules");
        std::fs::create_dir_all(&modules_dir)?;

        let config_path = modules_dir.join("process_priority.toml");

        if config_path.exists() {
            let content = std::fs::read_to_string(&config_path)?;
            Ok(toml::from_str(&content)?)
        } else {
            let config = ProcessPriorityConfig::default();
            let content = toml::to_string_pretty(&config)?;
            std::fs::write(&config_path, content)?;
            tracing::info!(
                "Generated default process_priority.toml at {:?}",
                config_path
            );
            Ok(config)
        }
    }
}

impl Default for ProcessPriorityConfig {
    fn default() -> Self {
        Self {
            mode: ModuleMode::Auto,
            set_priority_class: true,
            set_thread_priority: true,
            set_process_affinity: true,
        }
    }
}

impl ModuleFactory for ProcessPriorityModule {
    fn module_name() -> &'static str {
        "process_priority"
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
            config,
            modified_processes: HashMap::new(),
        }))
    }
}

impl MonitorModule for ProcessPriorityModule {
    fn name(&self) -> &str {
        "process_priority"
    }

    fn description(&self) -> &str {
        "Sets high priority for detected game processes"
    }

    fn on_process_detected(&mut self, trigger: &ProcessTrigger) -> Result<()> {
        if self.mode == ModuleMode::Off || (self.mode == ModuleMode::Auto && !self.is_active) {
            return Ok(());
        }

        #[cfg(windows)]
        {
            use windows::Win32::Foundation::CloseHandle;
            use windows::Win32::System::Threading::*;

            unsafe {
                let handle = OpenProcess(PROCESS_SET_INFORMATION, false, trigger.process.pid)?;

                if !handle.is_invalid() {
                    let mut modified = false;

                    if self.config.set_priority_class {
                        if SetPriorityClass(handle, HIGH_PRIORITY_CLASS).is_ok() {
                            modified = true;
                        } else {
                            tracing::warn!(
                                "Failed to set high priority class for '{}' (PID: {})",
                                trigger.process.name,
                                trigger.process.pid
                            );
                        }
                    }

                    if self.config.set_thread_priority {
                        if SetThreadPriority(handle, THREAD_PRIORITY_TIME_CRITICAL).is_ok() {
                            modified = true;
                        } else {
                            tracing::warn!(
                                "Failed to set high thread priority for '{}' (PID: {})",
                                trigger.process.name,
                                trigger.process.pid
                            );
                        }
                    }

                    if self.config.set_process_affinity {
                        if SetProcessAffinityMask(handle, 0b1111).is_ok() {
                            modified = true;
                        } else {
                            tracing::warn!(
                                "Failed to set process affinity for '{}' (PID: {})",
                                trigger.process.name,
                                trigger.process.pid
                            );
                        }
                    }

                    if modified {
                        self.modified_processes
                            .insert(trigger.process.pid, trigger.process.name.clone());
                        tracing::info!(
                            "Set high priority for '{}' (PID: {})",
                            trigger.process.name,
                            trigger.process.pid
                        );
                    }

                    let _ = CloseHandle(handle);
                }
            }
        }

        #[cfg(not(windows))]
        {
            let _ = trigger;
            tracing::warn!("Process priority module only supported on Windows");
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
        #[cfg(windows)]
        {
            use windows::Win32::Foundation::CloseHandle;
            use windows::Win32::System::Threading::*;

            let pids: Vec<(u32, String)> = self
                .modified_processes
                .iter()
                .map(|(pid, name)| (*pid, name.clone()))
                .collect();
            for (pid, name) in pids {
                unsafe {
                    if let Ok(handle) = OpenProcess(PROCESS_SET_INFORMATION, false, pid) {
                        if !handle.is_invalid() {
                            if self.config.set_priority_class {
                                if SetPriorityClass(handle, NORMAL_PRIORITY_CLASS).is_ok() {
                                    tracing::info!(
                                        "Restored normal priority for '{}' (PID: {})",
                                        name,
                                        pid
                                    );
                                }
                            }
                            self.modified_processes.remove(&pid);
                            let _ = CloseHandle(handle);
                        }
                    }
                }
            }
        }

        #[cfg(not(windows))]
        {
            self.modified_processes.clear();
        }

        Ok(())
    }
}
