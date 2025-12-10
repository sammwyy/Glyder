use crate::{Tweak, TweakConfig};
use anyhow::Result;
use crate::services::ServiceValue;
use std::path::PathBuf;

#[cfg(windows)]
use windows::Win32::System::Services::SERVICE_DISABLED;

#[cfg(windows)]
pub struct PrefetchSuperfetchTweak {
    sysmain_service: ServiceValue,
}

#[cfg(windows)]
impl PrefetchSuperfetchTweak {
    pub fn new() -> Self {
        Self {
            sysmain_service: ServiceValue::new("SysMain"),
        }
    }
}

#[cfg(windows)]
impl Tweak for PrefetchSuperfetchTweak {
    fn name(&self) -> &str {
        "disable_prefetch_superfetch"
    }

    fn description(&self) -> &str {
        "Disables Prefetch and Superfetch (SysMain service)"
    }

    fn enable(&mut self) -> Result<()> {
        self.sysmain_service.load_original()?;
        
        let original_start_type = self.sysmain_service.get_original().unwrap_or(0);
        
        if original_start_type != SERVICE_DISABLED.0 {
            self.sysmain_service.disable()?;
            tracing::info!("Prefetch/Superfetch disabled (SysMain service)");
        } else {
            tracing::info!("Prefetch/Superfetch already disabled");
        }
        
        Ok(())
    }

    fn disable(&mut self) -> Result<()> {
        let original_start_type = self.sysmain_service.get_original();
        
        if let Some(original) = original_start_type {
            if original != SERVICE_DISABLED.0 {
                self.sysmain_service.reset_to_original()?;
                tracing::info!("Prefetch/Superfetch restored (SysMain service)");
            }
        }
        
        Ok(())
    }

    fn is_active(&self) -> Result<bool> {
        match self.sysmain_service.is_disabled() {
            Ok(disabled) => Ok(disabled),
            Err(_) => Ok(false),
        }
    }

    fn load_config(&mut self, _config: &TweakConfig) -> Result<()> {
        Ok(())
    }

    fn set_lockfile_path(&mut self, lockfile_path: PathBuf) -> Result<()> {
        self.sysmain_service.set_lockfile_path(lockfile_path)?;
        Ok(())
    }
}

