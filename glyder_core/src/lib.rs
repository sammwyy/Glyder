use anyhow::Result;
use glyder_monitor::{Monitor, ProcessInfo, ProcessTrigger};
use glyder_tweaks::TweakManager;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::sync::RwLock;
use tokio::time::{sleep, Duration};

pub mod config;
pub mod process;

pub use config::CoreConfig;
pub use process::ProcessWatcher;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GamingMode {
    On,
    Off,
}

impl Default for GamingMode {
    fn default() -> Self {
        Self::Off
    }
}

pub struct GlyderCore {
    config: CoreConfig,
    mode: Arc<RwLock<GamingMode>>,
    tweaks: Arc<RwLock<TweakManager>>,
    monitor: Arc<RwLock<Monitor>>,
    process_watcher: Arc<RwLock<ProcessWatcher>>,
    is_shutting_down: Arc<RwLock<bool>>,
}

impl GlyderCore {
    pub fn new(config_dir: PathBuf) -> Result<Self> {
        let config = CoreConfig::load(&config_dir)?;

        let mut tweaks = TweakManager::new();
        tweaks.load_configs(&config_dir)?;

        let monitor = Monitor::new(&config_dir)?;

        let process_watcher = ProcessWatcher::new();
        let mode = Arc::new(RwLock::new(GamingMode::Off));

        Ok(Self {
            mode,
            config,
            tweaks: Arc::new(RwLock::new(tweaks)),
            monitor: Arc::new(RwLock::new(monitor)),
            process_watcher: Arc::new(RwLock::new(process_watcher)),
            is_shutting_down: Arc::new(RwLock::new(false)),
        })
    }

    pub async fn set_mode(&self, mode: GamingMode) -> Result<()> {
        let mut current_mode = self.mode.write().await;
        let previous_mode = *current_mode;
        *current_mode = mode;
        drop(current_mode);

        match mode {
            GamingMode::On => {
                if previous_mode == GamingMode::Off {
                    self.activate_gaming_mode().await?;
                }
            }
            GamingMode::Off => {
                if previous_mode == GamingMode::On {
                    self.deactivate_gaming_mode().await?;
                }
            }
        }

        Ok(())
    }

    pub async fn get_mode(&self) -> GamingMode {
        *self.mode.read().await
    }

    async fn activate_gaming_mode(&self) -> Result<()> {
        tracing::info!("Activating gaming mode");
        self.activate_auto_tweaks().await?;
        self.activate_auto_modules().await?;
        Ok(())
    }

    async fn deactivate_gaming_mode(&self) -> Result<()> {
        tracing::info!("Deactivating gaming mode");
        self.deactivate_auto_tweaks().await?;
        self.deactivate_auto_modules().await?;
        Ok(())
    }

    async fn activate_auto_tweaks(&self) -> Result<()> {
        let mut tweaks = self.tweaks.write().await;
        tweaks.activate_auto()?;
        Ok(())
    }

    async fn deactivate_auto_tweaks(&self) -> Result<()> {
        let mut tweaks = self.tweaks.write().await;
        tweaks.deactivate_auto()?;
        Ok(())
    }

    async fn activate_auto_modules(&self) -> Result<()> {
        let mut monitor = self.monitor.write().await;
        monitor.activate_auto_modules()?;
        Ok(())
    }

    async fn deactivate_auto_modules(&self) -> Result<()> {
        let mut monitor = self.monitor.write().await;
        monitor.deactivate_auto_modules()?;
        Ok(())
    }

    async fn activate_on_modules(&self) -> Result<()> {
        let mut monitor = self.monitor.write().await;
        monitor.activate_on_modules()?;
        Ok(())
    }

    pub async fn run(&self) -> Result<()> {
        tracing::info!("Glyder Core starting");

        self.activate_on_modules().await?;

        let mode = self.mode.clone();
        let process_watcher = self.process_watcher.clone();
        let monitor = self.monitor.clone();
        let tweaks = self.tweaks.clone();
        let is_shutting_down = self.is_shutting_down.clone();
        let game_patterns = self.config.game_processes.clone();
        let blacklist_patterns = self.config.blacklist_processes.clone();
        let check_interval = Duration::from_millis(self.config.process_check_interval_ms);

        tokio::spawn(async move {
            loop {
                if *is_shutting_down.read().await {
                    break;
                }

                let all_processes = {
                    let mut watcher = process_watcher.write().await;
                    watcher.get_running_processes().await
                };

                if *is_shutting_down.read().await {
                    break;
                }

                let processed_processes: Vec<ProcessInfo> = all_processes
                    .iter()
                    .map(|process| {
                        let mut proc = process.clone();
                        proc.is_whitelisted = game_patterns.iter().any(|pattern| {
                            process
                                .name
                                .to_lowercase()
                                .contains(&pattern.to_lowercase())
                        });
                        proc.is_blacklisted = blacklist_patterns.iter().any(|pattern| {
                            process
                                .name
                                .to_lowercase()
                                .contains(&pattern.to_lowercase())
                        });
                        proc
                    })
                    .collect();

                let filtered_processes: Vec<_> = processed_processes
                    .iter()
                    .filter(|process| !process.is_blacklisted && !process.is_system_process)
                    .cloned()
                    .collect();

                let game_triggers: Vec<ProcessTrigger> = processed_processes
                    .iter()
                    .filter_map(|process| {
                        if process.is_whitelisted {
                            game_patterns.iter().find_map(|pattern| {
                                if process
                                    .name
                                    .to_lowercase()
                                    .contains(&pattern.to_lowercase())
                                {
                                    Some(ProcessTrigger {
                                        process: process.clone(),
                                        matched_pattern: pattern.clone(),
                                    })
                                } else {
                                    None
                                }
                            })
                        } else {
                            None
                        }
                    })
                    .collect();

                let game_detected = !game_triggers.is_empty();
                let current_mode = *mode.read().await;

                if game_detected && current_mode == GamingMode::Off {
                    tracing::info!("Game detected, activating gaming mode");
                    *mode.write().await = GamingMode::On;

                    {
                        let mut monitor_guard = monitor.write().await;
                        if let Err(e) = monitor_guard.process_triggers(game_triggers.clone()) {
                            tracing::error!("Monitor process_triggers failed: {}", e);
                        }
                        if let Err(e) =
                            monitor_guard.update_modules_with_processes(&filtered_processes)
                        {
                            tracing::error!("Monitor update_modules_with_processes failed: {}", e);
                        }
                    }

                    {
                        let mut tweaks_guard = tweaks.write().await;
                        if let Err(e) = tweaks_guard.activate_auto() {
                            tracing::error!("Failed to activate auto tweaks: {}", e);
                        }
                    }

                    {
                        let mut monitor_guard = monitor.write().await;
                        if let Err(e) = monitor_guard.activate_auto_modules() {
                            tracing::error!("Failed to activate auto modules: {}", e);
                        }
                    }
                } else if !game_detected && current_mode == GamingMode::On {
                    tracing::info!("No game detected, deactivating gaming mode");
                    *mode.write().await = GamingMode::Off;

                    {
                        let mut tweaks_guard = tweaks.write().await;
                        if let Err(e) = tweaks_guard.deactivate_auto() {
                            tracing::error!("Failed to deactivate auto tweaks: {}", e);
                        }
                    }

                    {
                        let mut monitor_guard = monitor.write().await;
                        if let Err(e) = monitor_guard.deactivate_auto_modules() {
                            tracing::error!("Failed to deactivate auto modules: {}", e);
                        }
                        monitor_guard.clear_active_processes();
                    }
                } else if game_detected && current_mode == GamingMode::On {
                    let mut monitor_guard = monitor.write().await;
                    if let Err(e) = monitor_guard.process_triggers(game_triggers.clone()) {
                        tracing::error!("Monitor process_triggers failed: {}", e);
                    }
                    if let Err(e) = monitor_guard.update_modules_with_processes(&filtered_processes)
                    {
                        tracing::error!("Monitor update_modules_with_processes failed: {}", e);
                    }
                }

                if *is_shutting_down.read().await {
                    break;
                }

                let current_pids: Vec<u32> = all_processes.iter().map(|p| p.pid).collect();
                {
                    let mut monitor_guard = monitor.write().await;
                    monitor_guard.cleanup_dead_processes(&current_pids);
                }

                if *is_shutting_down.read().await {
                    break;
                }

                sleep(check_interval).await;
            }
        });

        Ok(())
    }

    pub async fn get_tweaks(&self) -> Arc<RwLock<TweakManager>> {
        Arc::clone(&self.tweaks)
    }

    pub async fn get_monitor(&self) -> Arc<RwLock<Monitor>> {
        Arc::clone(&self.monitor)
    }

    pub async fn shutdown(&self) -> Result<()> {
        tracing::info!("Shutting down Glyder Core");

        {
            let mut is_shutting_down = self.is_shutting_down.write().await;
            *is_shutting_down = true;
        }

        let mode = *self.mode.read().await;
        if mode == GamingMode::On {
            self.deactivate_gaming_mode().await?;
        }

        let mut monitor = self.monitor.write().await;
        monitor.shutdown()?;

        Ok(())
    }
}
