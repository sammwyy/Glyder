#[cfg(windows)]
use crate::registry::RegistryValue;
use crate::{Tweak, TweakConfig};
use anyhow::Result;

#[cfg(windows)]
pub struct SpectreMeltdownTweak {
    feature_settings_override: RegistryValue,
    feature_settings_override_mask: RegistryValue,
    lockfile_path: Option<std::path::PathBuf>,
}

#[cfg(windows)]
impl SpectreMeltdownTweak {
    pub fn new() -> Self {
        use windows::Win32::System::Registry::HKEY_LOCAL_MACHINE;

        let subkey = r"SYSTEM\CurrentControlSet\Control\Session Manager\Memory Management";
        Self {
            feature_settings_override: RegistryValue::new(
                HKEY_LOCAL_MACHINE,
                subkey,
                "FeatureSettingsOverride",
            ),
            feature_settings_override_mask: RegistryValue::new(
                HKEY_LOCAL_MACHINE,
                subkey,
                "FeatureSettingsOverrideMask",
            ),
            lockfile_path: None,
        }
    }
}

#[cfg(windows)]
impl Tweak for SpectreMeltdownTweak {
    fn name(&self) -> &str {
        "spectre_meltdown"
    }

    fn description(&self) -> &str {
        "Disables Spectre and Meltdown mitigations (requires restart)"
    }

    fn is_restart_required(&self) -> bool {
        true
    }

    fn enable(&mut self) -> Result<()> {
        self.feature_settings_override.load_original()?;
        self.feature_settings_override_mask.load_original()?;

        let mask = 3u32;
        self.feature_settings_override.set_current(3)?;
        self.feature_settings_override_mask.set_current(mask)?;

        tracing::info!("Spectre and Meltdown mitigations disabled (restart required)");
        Ok(())
    }

    fn disable(&mut self) -> Result<()> {
        self.feature_settings_override.reset_to_original()
            .or_else(|_| self.feature_settings_override.set_current(0))?;
        self.feature_settings_override_mask.reset_to_original()
            .or_else(|_| self.feature_settings_override_mask.set_current(0))?;

        tracing::info!("Spectre and Meltdown mitigations restored (restart required)");
        Ok(())
    }

    fn is_active(&self) -> Result<bool> {
        let override_val = self.feature_settings_override.get_current().unwrap_or(0);
        let mask = self.feature_settings_override_mask.get_current().unwrap_or(0);
        Ok(override_val == 3 && mask == 3)
    }

    fn load_config(&mut self, _config: &TweakConfig) -> Result<()> {
        Ok(())
    }

    fn set_lockfile_path(&mut self, lockfile_path: std::path::PathBuf) -> Result<()> {
        self.lockfile_path = Some(lockfile_path.clone());

        let was_restored_override = self
            .feature_settings_override
            .set_lockfile_path(lockfile_path.clone())?;
        let was_restored_mask = self
            .feature_settings_override_mask
            .set_lockfile_path(lockfile_path)?;

        if was_restored_override || was_restored_mask {
            tracing::warn!(
                "Lockfile found for spectre_meltdown - restoring original registry values after crash"
            );
        }

        Ok(())
    }
}

#[cfg(not(windows))]
pub struct SpectreMeltdownTweak;

#[cfg(not(windows))]
impl SpectreMeltdownTweak {
    pub fn new() -> Self {
        Self
    }
}

#[cfg(not(windows))]
impl Tweak for SpectreMeltdownTweak {
    fn name(&self) -> &str {
        "spectre_meltdown"
    }

    fn description(&self) -> &str {
        "Disables Spectre and Meltdown mitigations (Windows only)"
    }

    fn enable(&mut self) -> Result<()> {
        Ok(())
    }

    fn disable(&mut self) -> Result<()> {
        Ok(())
    }

    fn is_active(&self) -> Result<bool> {
        Ok(false)
    }
}

