use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;

pub mod config;
pub mod registry;
#[cfg(windows)]
pub mod services;
pub mod tweaks;

pub use tweaks::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TweakMode {
    On,
    Off,
    Auto,
}

impl Default for TweakMode {
    fn default() -> Self {
        Self::Auto
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TweakConfig {
    #[serde(default)]
    pub mode: TweakMode,
    #[serde(flatten)]
    pub custom: HashMap<String, toml::Value>,
}

impl Default for TweakConfig {
    fn default() -> Self {
        Self {
            mode: TweakMode::Auto,
            custom: HashMap::new(),
        }
    }
}

pub trait Tweak: Send + Sync {
    fn name(&self) -> &str;
    fn description(&self) -> &str;
    fn enable(&mut self) -> Result<()>;
    fn disable(&mut self) -> Result<()>;
    fn is_active(&self) -> Result<bool>;
    fn is_restart_required(&self) -> bool {
        false
    }
    fn load_config(&mut self, config: &TweakConfig) -> Result<()> {
        let _ = config;
        Ok(())
    }
    fn set_lockfile_path(&mut self, _lockfile_path: PathBuf) -> Result<()> {
        Ok(())
    }
}

pub struct TweakManager {
    tweaks: HashMap<String, Box<dyn Tweak>>,
    configs: HashMap<String, TweakConfig>,
}

impl TweakManager {
    pub fn new() -> Self {
        let mut manager = Self {
            tweaks: HashMap::new(),
            configs: HashMap::new(),
        };

        #[cfg(windows)]
        manager.register_tweak(Box::new(tweaks::GameBarTweak::new()));
        #[cfg(windows)]
        manager.register_tweak(Box::new(tweaks::MemoryTuningTweak::new()));
        #[cfg(windows)]
        manager.register_tweak(Box::new(tweaks::PrefetchSuperfetchTweak::new()));
        #[cfg(windows)]
        manager.register_tweak(Box::new(tweaks::SpectreMeltdownTweak::new()));

        manager
    }

    pub fn register_tweak(&mut self, tweak: Box<dyn Tweak>) {
        let name = tweak.name().to_string();
        self.tweaks.insert(name, tweak);
    }

    pub fn load_configs(&mut self, config_dir: &PathBuf) -> Result<()> {
        let tweaks_dir = config_dir.join("tweaks");

        if !tweaks_dir.exists() {
            std::fs::create_dir_all(&tweaks_dir)?;
        }

        for (name, tweak) in &mut self.tweaks {
            let config_path = tweaks_dir.join(format!("{}.toml", name));
            let lockfile_path = tweaks_dir.join(format!("{}.lockfile", name));

            let mut config = if config_path.exists() {
                let content = std::fs::read_to_string(&config_path)?;
                toml::from_str(&content)?
            } else {
                let config = TweakConfig::default();
                let content = toml::to_string_pretty(&config)?;
                std::fs::write(&config_path, content)?;
                tracing::info!("Generated default {}.toml at {:?}", name, config_path);
                config
            };

            if tweak.is_restart_required() && config.mode == TweakMode::Auto {
                tracing::warn!(
                    "Tweak '{}' requires restart and cannot have 'auto' mode. Changing to 'off'",
                    name
                );
                config.mode = TweakMode::Off;
                let content = toml::to_string_pretty(&config)?;
                std::fs::write(&config_path, content)?;
            }

            tweak.set_lockfile_path(lockfile_path)?;
            tweak.load_config(&config)?;
            self.configs.insert(name.clone(), config);
        }

        Ok(())
    }

    pub fn save_configs(&self, config_dir: &PathBuf) -> Result<()> {
        let tweaks_dir = config_dir.join("tweaks");
        std::fs::create_dir_all(&tweaks_dir)?;

        for (name, config) in &self.configs {
            let config_path = tweaks_dir.join(format!("{}.toml", name));
            let content = toml::to_string_pretty(config)?;
            std::fs::write(config_path, content)?;
        }

        Ok(())
    }

    pub fn activate_auto(&mut self) -> Result<()> {
        for (name, tweak) in &mut self.tweaks {
            if let Some(config) = self.configs.get(name) {
                if config.mode == TweakMode::Auto {
                    let is_active = tweak.is_active().unwrap_or(false);
                    if !is_active {
                        tweak.enable()?;
                        tracing::info!("Activated auto tweak '{}'", name);
                    }
                }
            }
        }
        Ok(())
    }

    pub fn deactivate_auto(&mut self) -> Result<()> {
        for (name, tweak) in &mut self.tweaks {
            if let Some(config) = self.configs.get(name) {
                if config.mode == TweakMode::Auto {
                    let is_active = tweak.is_active().unwrap_or(false);
                    if is_active {
                        tweak.disable()?;
                        tracing::info!("Deactivated auto tweak '{}'", name);
                    }
                }
            }
        }
        Ok(())
    }

    pub fn activate_tweak(&mut self, name: &str) -> Result<()> {
        if let Some(config) = self.configs.get(name) {
            if config.mode == TweakMode::Auto {
                if let Some(tweak) = self.tweaks.get_mut(name) {
                    let is_active = tweak.is_active().unwrap_or(false);
                    if !is_active {
                        tweak.enable()?;
                        tracing::info!("Activated tweak '{}'", name);
                    }
                    Ok(())
                } else {
                    Err(anyhow::anyhow!("Tweak not found: {}", name))
                }
            } else {
                Err(anyhow::anyhow!("Tweak '{}' is not in auto mode", name))
            }
        } else {
            Err(anyhow::anyhow!("Tweak not found: {}", name))
        }
    }

    pub fn deactivate_tweak(&mut self, name: &str) -> Result<()> {
        if let Some(config) = self.configs.get(name) {
            if config.mode == TweakMode::Auto {
                if let Some(tweak) = self.tweaks.get_mut(name) {
                    let is_active = tweak.is_active().unwrap_or(false);
                    if is_active {
                        tweak.disable()?;
                        tracing::info!("Deactivated tweak '{}'", name);
                    }
                    Ok(())
                } else {
                    Err(anyhow::anyhow!("Tweak not found: {}", name))
                }
            } else {
                Err(anyhow::anyhow!("Tweak '{}' is not in auto mode", name))
            }
        } else {
            Err(anyhow::anyhow!("Tweak not found: {}", name))
        }
    }

    pub fn set_tweak_mode(&mut self, name: &str, mode: TweakMode) -> Result<()> {
        if let Some(config) = self.configs.get_mut(name) {
            if let Some(tweak) = self.tweaks.get(name) {
                if tweak.is_restart_required() && mode == TweakMode::Auto {
                    return Err(anyhow::anyhow!(
                        "Tweak '{}' requires restart and cannot be set to auto mode",
                        name
                    ));
                }
            }
            config.mode = mode;
            Ok(())
        } else {
            Err(anyhow::anyhow!("Tweak not found: {}", name))
        }
    }

    pub fn get_tweak_mode(&self, name: &str) -> Option<TweakMode> {
        self.configs.get(name).map(|c| c.mode)
    }

    pub fn get_tweak(&self, name: &str) -> Option<&Box<dyn Tweak>> {
        self.tweaks.get(name)
    }

    pub fn get_tweak_mut(&mut self, name: &str) -> Option<&mut Box<dyn Tweak>> {
        self.tweaks.get_mut(name)
    }

    pub fn list_tweaks(&self) -> Vec<&str> {
        self.tweaks.keys().map(|s| s.as_str()).collect()
    }

    pub fn is_tweak_active(&self, name: &str) -> Result<bool> {
        if let Some(tweak) = self.tweaks.get(name) {
            tweak.is_active()
        } else {
            Err(anyhow::anyhow!("Tweak not found: {}", name))
        }
    }
}

impl Default for TweakManager {
    fn default() -> Self {
        Self::new()
    }
}
