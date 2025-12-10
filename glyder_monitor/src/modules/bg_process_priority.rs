use crate::config::ModuleMode;
use crate::{ModuleFactory, MonitorModule, ProcessInfo};
use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BgProcessPriorityConfig {
    #[serde(default)]
    pub mode: ModuleMode,
    #[serde(default = "default_true")]
    pub set_priority_class: bool,
    #[serde(default = "default_true")]
    pub set_process_affinity: bool,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone)]
struct ProcessState {
    name: String,
    original_priority_class: Option<u32>,
    original_affinity_mask: Option<usize>,
}

pub struct BgProcessPriorityModule {
    mode: ModuleMode,
    is_active: bool,
    config: BgProcessPriorityConfig,
    modified_processes: HashMap<u32, ProcessState>,
}

impl BgProcessPriorityModule {
    fn load_config(config_dir: &PathBuf) -> Result<BgProcessPriorityConfig> {
        let modules_dir = config_dir.join("modules");
        std::fs::create_dir_all(&modules_dir)?;

        let config_path = modules_dir.join("bg_process_priority.toml");

        if config_path.exists() {
            let content = std::fs::read_to_string(&config_path)?;
            Ok(toml::from_str(&content)?)
        } else {
            let config = BgProcessPriorityConfig::default();
            let content = toml::to_string_pretty(&config)?;
            std::fs::write(&config_path, content)?;
            tracing::info!(
                "Generated default bg_process_priority.toml at {:?}",
                config_path
            );
            Ok(config)
        }
    }
}

impl Default for BgProcessPriorityConfig {
    fn default() -> Self {
        Self {
            mode: ModuleMode::Auto,
            set_priority_class: true,
            set_process_affinity: true,
        }
    }
}

impl ModuleFactory for BgProcessPriorityModule {
    fn module_name() -> &'static str {
        "bg_process_priority"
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

impl MonitorModule for BgProcessPriorityModule {
    fn name(&self) -> &str {
        "bg_process_priority"
    }

    fn description(&self) -> &str {
        "Sets low priority and single core affinity for background processes"
    }

    fn on_process_detected(&mut self, _trigger: &crate::ProcessTrigger) -> Result<()> {
        Ok(())
    }

    fn on_processes_update(&mut self, all_processes: &[ProcessInfo]) -> Result<()> {
        if self.mode == ModuleMode::Off || (self.mode == ModuleMode::Auto && !self.is_active) {
            return Ok(());
        }

        #[cfg(windows)]
        {
            use windows::Win32::Foundation::CloseHandle;
            use windows::Win32::System::Threading::*;

            for process in all_processes {
                if process.is_whitelisted || process.is_blacklisted {
                    continue;
                }

                if !process.is_foreground && !process.is_system_process {
                    if !self.modified_processes.contains_key(&process.pid) {
                        unsafe {
                            if let Ok(handle) = OpenProcess(
                                PROCESS_SET_INFORMATION | PROCESS_QUERY_INFORMATION,
                                false,
                                process.pid,
                            ) {
                                if !handle.is_invalid() {
                                    let mut state = ProcessState {
                                        name: process.name.clone(),
                                        original_priority_class: None,
                                        original_affinity_mask: None,
                                    };

                                    if self.config.set_priority_class {
                                        state.original_priority_class =
                                            Some(GetPriorityClass(handle));
                                    }

                                    if self.config.set_process_affinity {
                                        let mut system_affinity: usize = 0;
                                        let mut process_affinity: usize = 0;
                                        if GetProcessAffinityMask(
                                            handle,
                                            &mut process_affinity,
                                            &mut system_affinity,
                                        )
                                        .is_ok()
                                        {
                                            state.original_affinity_mask = Some(process_affinity);
                                        }
                                    }

                                    let mut modified = false;

                                    if self.config.set_priority_class {
                                        if SetPriorityClass(handle, IDLE_PRIORITY_CLASS).is_ok() {
                                            modified = true;
                                        } else {
                                            tracing::warn!(
                                                "Failed to set low priority class for '{}' (PID: {})",
                                                process.name,
                                                process.pid
                                            );
                                        }
                                    }

                                    if self.config.set_process_affinity {
                                        if SetProcessAffinityMask(handle, 1).is_ok() {
                                            modified = true;
                                        } else {
                                            tracing::warn!(
                                                "Failed to set process affinity to single core for '{}' (PID: {})",
                                                process.name,
                                                process.pid
                                            );
                                        }
                                    }

                                    if modified {
                                        self.modified_processes.insert(process.pid, state);
                                        tracing::debug!(
                                            "Set low priority for background process '{}' (PID: {})",
                                            process.name,
                                            process.pid
                                        );
                                    }

                                    let _ = CloseHandle(handle);
                                }
                            }
                        }
                    }
                }
            }

            let current_pids: std::collections::HashSet<u32> =
                all_processes.iter().map(|p| p.pid).collect();
            self.modified_processes
                .retain(|pid, _| current_pids.contains(pid));
        }

        #[cfg(not(windows))]
        {
            let _ = all_processes;
            tracing::warn!("Background process priority module only supported on Windows");
        }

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

        #[cfg(windows)]
        {
            use windows::Win32::Foundation::CloseHandle;
            use windows::Win32::System::Threading::*;

            if is_now_foreground {
                if let Some(state) = self.modified_processes.get(&process.pid) {
                    unsafe {
                        if let Ok(handle) = OpenProcess(PROCESS_SET_INFORMATION, false, process.pid)
                        {
                            if !handle.is_invalid() {
                                if self.config.set_priority_class {
                                    if let Some(original_priority) = state.original_priority_class {
                                        if SetPriorityClass(
                                            handle,
                                            PROCESS_CREATION_FLAGS(original_priority),
                                        )
                                        .is_ok()
                                        {
                                            tracing::debug!(
                                                "Restored priority class {} for '{}' (PID: {}) - now foreground",
                                                original_priority,
                                                state.name,
                                                process.pid
                                            );
                                        }
                                    }
                                }

                                if self.config.set_process_affinity {
                                    if let Some(original_affinity) = state.original_affinity_mask {
                                        if SetProcessAffinityMask(handle, original_affinity).is_ok()
                                        {
                                            tracing::debug!(
                                                "Restored affinity mask {} for '{}' (PID: {}) - now foreground",
                                                original_affinity,
                                                state.name,
                                                process.pid
                                            );
                                        }
                                    }
                                }

                                self.modified_processes.remove(&process.pid);
                                let _ = CloseHandle(handle);
                            }
                        }
                    }
                }
            } else {
                if !self.modified_processes.contains_key(&process.pid) && !process.is_system_process
                {
                    unsafe {
                        if let Ok(handle) = OpenProcess(
                            PROCESS_SET_INFORMATION | PROCESS_QUERY_INFORMATION,
                            false,
                            process.pid,
                        ) {
                            if !handle.is_invalid() {
                                let mut state = ProcessState {
                                    name: process.name.clone(),
                                    original_priority_class: None,
                                    original_affinity_mask: None,
                                };

                                if self.config.set_priority_class {
                                    state.original_priority_class = Some(GetPriorityClass(handle));
                                }

                                if self.config.set_process_affinity {
                                    let mut system_affinity: usize = 0;
                                    let mut process_affinity: usize = 0;
                                    if GetProcessAffinityMask(
                                        handle,
                                        &mut process_affinity,
                                        &mut system_affinity,
                                    )
                                    .is_ok()
                                    {
                                        state.original_affinity_mask = Some(process_affinity);
                                    }
                                }

                                let mut modified = false;

                                if self.config.set_priority_class {
                                    if SetPriorityClass(handle, IDLE_PRIORITY_CLASS).is_ok() {
                                        modified = true;
                                    }
                                }

                                if self.config.set_process_affinity {
                                    if SetProcessAffinityMask(handle, 1).is_ok() {
                                        modified = true;
                                    } else {
                                        tracing::warn!(
                                            "Failed to set process affinity to single core for '{}' (PID: {})",
                                            process.name,
                                            process.pid
                                        );
                                    }
                                }

                                if modified {
                                    self.modified_processes.insert(process.pid, state);
                                    tracing::debug!(
                                        "Set low priority for '{}' (PID: {}) - now background",
                                        process.name,
                                        process.pid
                                    );
                                }

                                let _ = CloseHandle(handle);
                            }
                        }
                    }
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

                            if self.config.set_process_affinity {
                                if let Some(original_affinity) = state.original_affinity_mask {
                                    if SetProcessAffinityMask(handle, original_affinity).is_ok() {
                                        tracing::info!(
                                            "Restored affinity mask {} for '{}' (PID: {})",
                                            original_affinity,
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
