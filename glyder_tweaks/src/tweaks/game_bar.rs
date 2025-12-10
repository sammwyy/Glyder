use crate::{Tweak, TweakConfig};
use anyhow::Result;

#[cfg(windows)]
pub struct GameBarTweak {
    original_value: Option<u32>,
}

#[cfg(windows)]
impl GameBarTweak {
    pub fn new() -> Self {
        Self {
            original_value: None,
        }
    }
}

#[cfg(windows)]
impl Tweak for GameBarTweak {
    fn name(&self) -> &str {
        "disable_game_bar"
    }

    fn description(&self) -> &str {
        "Disables Windows Game Bar"
    }

    fn enable(&mut self) -> Result<()> {
        use crate::registry::{read_registry_dword, write_registry_dword};
        use windows::Win32::System::Registry::HKEY_CURRENT_USER;

        let subkey = r"Software\Microsoft\Windows\CurrentVersion\GameDVR";
        let value_name = "AppCaptureEnabled";

        self.original_value = read_registry_dword(HKEY_CURRENT_USER, subkey, value_name).ok();
        write_registry_dword(HKEY_CURRENT_USER, subkey, value_name, 0)?;

        tracing::info!("Game Bar disabled");
        Ok(())
    }

    fn disable(&mut self) -> Result<()> {
        use crate::registry::write_registry_dword;
        use windows::Win32::System::Registry::HKEY_CURRENT_USER;

        if let Some(original) = self.original_value {
            let subkey = r"Software\Microsoft\Windows\CurrentVersion\GameDVR";
            let value_name = "AppCaptureEnabled";
            write_registry_dword(HKEY_CURRENT_USER, subkey, value_name, original)?;
        }

        tracing::info!("Game Bar restored");
        Ok(())
    }

    fn is_active(&self) -> Result<bool> {
        use crate::registry::read_registry_dword;
        use windows::Win32::System::Registry::HKEY_CURRENT_USER;

        let subkey = r"Software\Microsoft\Windows\CurrentVersion\GameDVR";
        let value_name = "AppCaptureEnabled";

        match read_registry_dword(HKEY_CURRENT_USER, subkey, value_name) {
            Ok(value) => Ok(value == 0),
            Err(_) => Ok(false),
        }
    }

    fn load_config(&mut self, _config: &TweakConfig) -> Result<()> {
        Ok(())
    }
}

