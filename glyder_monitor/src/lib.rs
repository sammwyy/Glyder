use anyhow::Result;
use std::collections::HashMap;
use std::path::PathBuf;

pub mod config;
pub mod modules;

pub use modules::*;

#[derive(Debug, Clone)]
pub struct ProcessInfo {
    pub pid: u32,
    pub name: String,
    pub cpu_usage: f32,
    pub memory_usage: u64,
    pub is_foreground: bool,
    pub is_system_process: bool,
    pub is_whitelisted: bool,
    pub is_blacklisted: bool,
}

#[derive(Debug, Clone)]
pub struct ProcessTrigger {
    pub process: ProcessInfo,
    pub matched_pattern: String,
}

pub trait MonitorModule: Send + Sync {
    fn name(&self) -> &str;
    fn description(&self) -> &str;

    fn on_process_detected(&mut self, trigger: &ProcessTrigger) -> Result<()>;

    fn on_processes_update(&mut self, _all_processes: &[ProcessInfo]) -> Result<()> {
        Ok(())
    }

    fn on_process_fg_bg_change(
        &mut self,
        _process: &ProcessInfo,
        _is_now_foreground: bool,
    ) -> Result<()> {
        Ok(())
    }

    fn is_enabled(&self) -> bool;
    fn set_enabled(&mut self, enabled: bool);
    fn get_mode(&self) -> config::ModuleMode;
    fn set_mode(&mut self, mode: config::ModuleMode);

    fn on_shutdown(&mut self) -> Result<()> {
        Ok(())
    }
}

pub trait ModuleFactory: Send + Sync {
    fn module_name() -> &'static str;
    fn create(config_dir: &PathBuf) -> Result<Box<dyn MonitorModule>>;
}

pub struct Monitor {
    modules: Vec<Box<dyn MonitorModule>>,
    active_processes: HashMap<u32, ProcessTrigger>,
    process_fg_state: HashMap<u32, bool>,
}

impl Monitor {
    pub fn new(config_dir: &PathBuf) -> Result<Self> {
        let mut monitor = Self {
            modules: Vec::new(),
            active_processes: HashMap::new(),
            process_fg_state: HashMap::new(),
        };

        let module_factories: Vec<fn(&PathBuf) -> Result<Box<dyn MonitorModule>>> = vec![
            modules::ProcessPriorityModule::create,
            modules::MmcssThreadPriorityModule::create,
            modules::UwpKillerModule::create,
            modules::BgCacheTrimmingModule::create,
            modules::BgProcessPriorityModule::create,
        ];

        for factory in module_factories {
            match factory(config_dir) {
                Ok(module) => monitor.modules.push(module),
                Err(e) => tracing::error!("Failed to load module: {}", e),
            }
        }

        Ok(monitor)
    }

    pub fn register_module(&mut self, module: Box<dyn MonitorModule>) {
        self.modules.push(module);
    }

    pub fn process_triggers(&mut self, triggers: Vec<ProcessTrigger>) -> Result<()> {
        for trigger in triggers {
            let pid = trigger.process.pid;
            let is_new = !self.active_processes.contains_key(&pid);

            if is_new {
                self.active_processes.insert(pid, trigger.clone());

                for module in &mut self.modules {
                    if module.is_enabled() {
                        if let Err(e) = module.on_process_detected(&trigger) {
                            tracing::error!(
                                "Module '{}' failed for process '{}' (PID {}): {}",
                                module.name(),
                                trigger.process.name,
                                pid,
                                e
                            );
                        } else {
                            tracing::info!(
                                "Module '{}' executed for new process '{}' (PID {})",
                                module.name(),
                                trigger.process.name,
                                pid
                            );
                        }
                    }
                }
            } else {
                self.active_processes.insert(pid, trigger.clone());
            }
        }

        Ok(())
    }

    pub fn update_modules_with_processes(&mut self, all_processes: &[ProcessInfo]) -> Result<()> {
        if self.active_processes.is_empty() {
            return Ok(());
        }

        for process in all_processes {
            let previous_fg = self
                .process_fg_state
                .get(&process.pid)
                .copied()
                .unwrap_or(false);
            let current_fg = process.is_foreground;

            if previous_fg != current_fg {
                for module in &mut self.modules {
                    if module.is_enabled() {
                        if let Err(e) = module.on_process_fg_bg_change(process, current_fg) {
                            tracing::error!(
                                "Module '{}' failed on FG/BG change for '{}' (PID {}): {}",
                                module.name(),
                                process.name,
                                process.pid,
                                e
                            );
                        }
                    }
                }
            }

            self.process_fg_state.insert(process.pid, current_fg);
        }

        let current_pids: std::collections::HashSet<u32> =
            all_processes.iter().map(|p| p.pid).collect();
        self.process_fg_state
            .retain(|pid, _| current_pids.contains(pid));

        for module in &mut self.modules {
            if module.is_enabled() {
                if let Err(e) = module.on_processes_update(all_processes) {
                    tracing::error!("Module '{}' failed on process update: {}", module.name(), e);
                }
            }
        }

        Ok(())
    }

    pub fn cleanup_dead_processes(&mut self, current_pids: &[u32]) {
        self.active_processes.retain(|pid, trigger| {
            let is_alive = current_pids.contains(pid);
            if !is_alive {
                tracing::info!(
                    "Process '{}' (PID {}) terminated",
                    trigger.process.name,
                    pid
                );
            }
            is_alive
        });
    }

    pub fn get_active_processes(&self) -> Vec<&ProcessTrigger> {
        self.active_processes.values().collect()
    }

    pub fn list_modules(&self) -> Vec<&str> {
        self.modules.iter().map(|m| m.name()).collect()
    }

    pub fn get_module(&self, name: &str) -> Option<&Box<dyn MonitorModule>> {
        self.modules.iter().find(|m| m.name() == name)
    }

    pub fn get_module_mut(&mut self, name: &str) -> Option<&mut Box<dyn MonitorModule>> {
        self.modules.iter_mut().find(|m| m.name() == name)
    }

    pub fn is_module_enabled(&self, name: &str) -> bool {
        self.modules
            .iter()
            .find(|m| m.name() == name)
            .map(|m| m.is_enabled())
            .unwrap_or(false)
    }

    pub fn set_module_enabled(&mut self, name: &str, enabled: bool) -> Result<()> {
        if let Some(module) = self.get_module_mut(name) {
            module.set_enabled(enabled);
            Ok(())
        } else {
            Err(anyhow::anyhow!("Module not found: {}", name))
        }
    }

    pub fn shutdown(&mut self) -> Result<()> {
        for module in &mut self.modules {
            if let Err(e) = module.on_shutdown() {
                tracing::error!("Module '{}' failed on shutdown: {}", module.name(), e);
            }
        }
        Ok(())
    }

    pub fn clear_active_processes(&mut self) {
        self.active_processes.clear();
        self.process_fg_state.clear();
    }

    pub fn activate_auto_modules(&mut self) -> Result<()> {
        for module in &mut self.modules {
            if module.get_mode() == config::ModuleMode::Auto {
                let current_enabled = module.is_enabled();
                if !current_enabled {
                    module.set_enabled(true);
                    tracing::info!("Activated auto module '{}'", module.name());
                }
            }
        }
        Ok(())
    }

    pub fn deactivate_auto_modules(&mut self) -> Result<()> {
        for module in &mut self.modules {
            if module.get_mode() == config::ModuleMode::Auto {
                let current_enabled = module.is_enabled();
                if current_enabled {
                    module.set_enabled(false);
                    tracing::info!("Deactivated auto module '{}'", module.name());
                }
            }
        }
        Ok(())
    }

    pub fn toggle_auto_modules(&mut self) -> Result<()> {
        for module in &mut self.modules {
            if module.get_mode() == config::ModuleMode::Auto {
                let current_enabled = module.is_enabled();
                module.set_enabled(!current_enabled);
                tracing::info!(
                    "Toggled module '{}' to {}",
                    module.name(),
                    if !current_enabled {
                        "enabled"
                    } else {
                        "disabled"
                    }
                );
            }
        }
        Ok(())
    }

    pub fn activate_on_modules(&mut self) -> Result<()> {
        for module in &mut self.modules {
            if module.get_mode() == config::ModuleMode::On {
                if !module.is_enabled() {
                    module.set_enabled(true);
                    tracing::info!("Activated module '{}' (mode: on)", module.name());
                }
            }
        }
        Ok(())
    }
}
