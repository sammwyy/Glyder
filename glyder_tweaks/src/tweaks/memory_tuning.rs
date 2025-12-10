#[cfg(windows)]
use crate::registry::RegistryValue;
use crate::{Tweak, TweakConfig};
use anyhow::Result;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MemoryTuningConfig {
    #[serde(default = "default_true")]
    pub disable_paging_executive: bool,
    #[serde(default = "default_false")]
    pub disable_large_system_cache: bool,
}

fn default_true() -> bool {
    true
}

fn default_false() -> bool {
    false
}

impl Default for MemoryTuningConfig {
    fn default() -> Self {
        Self {
            disable_paging_executive: true,
            disable_large_system_cache: false,
        }
    }
}

#[cfg(windows)]
pub struct MemoryTuningTweak {
    disable_paging_executive: RegistryValue,
    large_system_cache: RegistryValue,
    config: MemoryTuningConfig,
    lockfile_path: Option<std::path::PathBuf>,
}

#[cfg(windows)]
impl MemoryTuningTweak {
    pub fn new() -> Self {
        use windows::Win32::System::Registry::HKEY_LOCAL_MACHINE;

        let subkey = r"SYSTEM\CurrentControlSet\Control\Session Manager\Memory Management";
        Self {
            disable_paging_executive: RegistryValue::new(
                HKEY_LOCAL_MACHINE,
                subkey,
                "DisablePagingExecutive",
            ),
            large_system_cache: RegistryValue::new(HKEY_LOCAL_MACHINE, subkey, "LargeSystemCache"),
            config: MemoryTuningConfig::default(),
            lockfile_path: None,
        }
    }
}

#[cfg(windows)]
impl Tweak for MemoryTuningTweak {
    fn name(&self) -> &str {
        "memory_tuning"
    }

    fn description(&self) -> &str {
        "Optimizes system memory by disabling paging executive and configuring large system cache"
    }

    fn enable(&mut self) -> Result<()> {
        if self.config.disable_paging_executive {
            self.disable_paging_executive.load_original()?;
            self.disable_paging_executive.set_current(1)?;
        }

        if self.config.disable_large_system_cache {
            self.large_system_cache.load_original()?;
            self.large_system_cache.set_current(0)?;
        }

        tracing::info!("Memory tuning enabled");
        Ok(())
    }

    fn disable(&mut self) -> Result<()> {
        if self.config.disable_paging_executive {
            self.disable_paging_executive
                .reset_to_original()
                .or_else(|_| self.disable_paging_executive.set_current(0))?;
        }

        if self.config.disable_large_system_cache {
            self.large_system_cache
                .reset_to_original()
                .or_else(|_| self.large_system_cache.set_current(0))?;
        }

        tracing::info!("Memory tuning restored");
        Ok(())
    }

    fn is_active(&self) -> Result<bool> {
        let mut active = true;

        if self.config.disable_paging_executive {
            let disable_paging = self.disable_paging_executive.get_current().unwrap_or(0);
            active = active && disable_paging == 1;
        }

        if self.config.disable_large_system_cache {
            let large_cache = self.large_system_cache.get_current().unwrap_or(0);
            active = active && large_cache == 0;
        }

        Ok(active)
    }

    fn load_config(&mut self, config: &TweakConfig) -> Result<()> {
        self.config = if let Some(disable_paging) = config.custom.get("disable_paging_executive") {
            let disable_paging_executive = disable_paging.as_bool().unwrap_or(true);
            let disable_large_system_cache = config
                .custom
                .get("disable_large_system_cache")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            MemoryTuningConfig {
                disable_paging_executive,
                disable_large_system_cache,
            }
        } else {
            MemoryTuningConfig::default()
        };

        Ok(())
    }

    fn set_lockfile_path(&mut self, lockfile_path: std::path::PathBuf) -> Result<()> {
        self.lockfile_path = Some(lockfile_path.clone());

        let was_restored_paging = self
            .disable_paging_executive
            .set_lockfile_path(lockfile_path.clone())?;
        let was_restored_cache = self.large_system_cache.set_lockfile_path(lockfile_path)?;

        if was_restored_paging || was_restored_cache {
            tracing::warn!(
                "Lockfile encontrado para memory_tuning - restaurando valores originales del registro después de crash"
            );
        }

        Ok(())
    }
}
