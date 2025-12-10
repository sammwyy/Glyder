use crate::config::ModuleMode;
use crate::{ModuleFactory, MonitorModule, ProcessTrigger};
use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MmcssThreadPriorityConfig {
    #[serde(default)]
    pub mode: ModuleMode,
    #[serde(default = "default_true")]
    pub set_mmcss: bool,
    #[serde(default = "default_true")]
    pub set_priority_class: bool,
}

fn default_true() -> bool {
    true
}

#[derive(Clone)]
struct ProcessState {
    name: String,
    #[cfg(windows)]
    mmcss_task_handle: Option<windows::Win32::Foundation::HANDLE>,
    #[cfg(not(windows))]
    mmcss_task_handle: Option<()>,
    original_priority_class: Option<u32>,
}

#[cfg(windows)]
unsafe impl Send for ProcessState {}
#[cfg(windows)]
unsafe impl Sync for ProcessState {}

pub struct MmcssThreadPriorityModule {
    mode: ModuleMode,
    is_active: bool,
    config: MmcssThreadPriorityConfig,
    modified_processes: HashMap<u32, ProcessState>,
}

impl MmcssThreadPriorityModule {
    fn load_config(config_dir: &PathBuf) -> Result<MmcssThreadPriorityConfig> {
        let modules_dir = config_dir.join("modules");
        std::fs::create_dir_all(&modules_dir)?;

        let config_path = modules_dir.join("mmcss_thread_priority.toml");

        if config_path.exists() {
            let content = std::fs::read_to_string(&config_path)?;
            Ok(toml::from_str(&content)?)
        } else {
            let config = MmcssThreadPriorityConfig::default();
            let content = toml::to_string_pretty(&config)?;
            std::fs::write(&config_path, content)?;
            tracing::info!(
                "Generated default mmcss_thread_priority.toml at {:?}",
                config_path
            );
            Ok(config)
        }
    }
}

impl Default for MmcssThreadPriorityConfig {
    fn default() -> Self {
        Self {
            mode: ModuleMode::Auto,
            set_mmcss: true,
            set_priority_class: true,
        }
    }
}

impl ModuleFactory for MmcssThreadPriorityModule {
    fn module_name() -> &'static str {
        "mmcss_thread_priority"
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

impl MonitorModule for MmcssThreadPriorityModule {
    fn name(&self) -> &str {
        "mmcss_thread_priority"
    }

    fn description(&self) -> &str {
        "Sets MMCSS Games task and high priority for whitelisted game processes"
    }

    fn on_process_detected(&mut self, trigger: &ProcessTrigger) -> Result<()> {
        if self.mode == ModuleMode::Off || (self.mode == ModuleMode::Auto && !self.is_active) {
            return Ok(());
        }

        if !trigger.process.is_whitelisted {
            return Ok(());
        }

        #[cfg(windows)]
        {
            use windows::Win32::Foundation::CloseHandle;
            use windows::Win32::System::Threading::*;

            unsafe {
                if let Ok(handle) = OpenProcess(
                    PROCESS_SET_INFORMATION | PROCESS_QUERY_INFORMATION,
                    false,
                    trigger.process.pid,
                ) {
                    if !handle.is_invalid() {
                        let mut state = ProcessState {
                            name: trigger.process.name.clone(),
                            mmcss_task_handle: None,
                            original_priority_class: None,
                        };

                        if self.config.set_priority_class {
                            state.original_priority_class = Some(GetPriorityClass(handle));
                        }

                        let mut modified = false;

                        if self.config.set_mmcss {
                            use windows::core::PCSTR;
                            let games_str = b"Games\0";
                            let mut task_index = 0u32;
                            let task_handle =
                                windows::Win32::System::Threading::AvSetMmThreadCharacteristicsA(
                                    PCSTR::from_raw(games_str.as_ptr()),
                                    &mut task_index,
                                );

                            if let Ok(handle) = task_handle {
                                if !handle.is_invalid() {
                                    state.mmcss_task_handle = Some(handle);
                                    modified = true;
                                    tracing::debug!(
                                        "Set MMCSS Games task for '{}' (PID: {})",
                                        trigger.process.name,
                                        trigger.process.pid
                                    );
                                }
                            } else {
                                tracing::warn!(
                                    "Failed to set MMCSS Games task for '{}' (PID: {})",
                                    trigger.process.name,
                                    trigger.process.pid
                                );
                            }
                        }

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

                        if modified {
                            self.modified_processes.insert(trigger.process.pid, state);
                            tracing::info!(
                                "Set MMCSS and high priority for '{}' (PID: {})",
                                trigger.process.name,
                                trigger.process.pid
                            );
                        }

                        let _ = CloseHandle(handle);
                    }
                }
            }
        }

        #[cfg(not(windows))]
        {
            let _ = trigger;
            tracing::warn!("MMCSS thread priority module only supported on Windows");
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

            let processes: Vec<(u32, ProcessState)> = self
                .modified_processes
                .iter()
                .map(|(pid, state)| (*pid, state.clone()))
                .collect();

            for (pid, state) in processes {
                unsafe {
                    if let Ok(handle) = OpenProcess(PROCESS_SET_INFORMATION, false, pid) {
                        if !handle.is_invalid() {
                            if let Some(task_handle) = state.mmcss_task_handle {
                                let _ = windows::Win32::System::Threading::AvRevertMmThreadCharacteristics(task_handle);
                                tracing::debug!(
                                    "Reverted MMCSS task for '{}' (PID: {})",
                                    state.name,
                                    pid
                                );
                            }

                            if self.config.set_priority_class {
                                if let Some(original_priority) = state.original_priority_class {
                                    if SetPriorityClass(
                                        handle,
                                        PROCESS_CREATION_FLAGS(original_priority),
                                    )
                                    .is_ok()
                                    {
                                        tracing::info!(
                                            "Restored priority class {} for '{}' (PID: {})",
                                            original_priority,
                                            state.name,
                                            pid
                                        );
                                    }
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
