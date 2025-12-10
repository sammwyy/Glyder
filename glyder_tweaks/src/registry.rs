#[cfg(windows)]
use anyhow::Result;
#[cfg(windows)]
use windows::core::PCWSTR;
#[cfg(windows)]
use windows::Win32::System::Registry::*;

#[cfg(windows)]
pub fn read_registry_dword(hkey: HKEY, subkey: &str, value_name: &str) -> Result<u32> {
    use std::ptr;
    use windows::Win32::Foundation::ERROR_SUCCESS;

    let subkey_wide: Vec<u16> = subkey.encode_utf16().chain(Some(0)).collect();
    let value_name_wide: Vec<u16> = value_name.encode_utf16().chain(Some(0)).collect();

    unsafe {
        let mut key = HKEY::default();
        let result = RegOpenKeyExW(hkey, PCWSTR(subkey_wide.as_ptr()), 0, KEY_READ, &mut key);

        if result != ERROR_SUCCESS {
            return Err(anyhow::anyhow!("Failed to open registry key"));
        }

        let mut data: u32 = 0;
        let mut data_size: u32 = std::mem::size_of::<u32>() as u32;
        let mut data_type: REG_VALUE_TYPE = REG_VALUE_TYPE(0);

        let result = RegQueryValueExW(
            key,
            PCWSTR(value_name_wide.as_ptr()),
            Some(ptr::null_mut()),
            Some(&mut data_type),
            Some(&mut data as *mut u32 as *mut u8),
            Some(&mut data_size),
        );

        let _ = RegCloseKey(key);

        if result != ERROR_SUCCESS {
            return Err(anyhow::anyhow!("Failed to read registry value"));
        }

        Ok(data)
    }
}

#[cfg(windows)]
pub fn write_registry_dword(hkey: HKEY, subkey: &str, value_name: &str, data: u32) -> Result<()> {
    use windows::Win32::Foundation::ERROR_SUCCESS;

    let subkey_wide: Vec<u16> = subkey.encode_utf16().chain(Some(0)).collect();
    let value_name_wide: Vec<u16> = value_name.encode_utf16().chain(Some(0)).collect();

    unsafe {
        let mut key = HKEY::default();
        let result = RegOpenKeyExW(hkey, PCWSTR(subkey_wide.as_ptr()), 0, KEY_WRITE, &mut key);

        if result != ERROR_SUCCESS {
            return Err(anyhow::anyhow!("Failed to open registry key"));
        }

        let data_bytes = data.to_le_bytes();
        let result = RegSetValueExW(
            key,
            PCWSTR(value_name_wide.as_ptr()),
            0,
            REG_DWORD,
            Some(&data_bytes),
        );

        let _ = RegCloseKey(key);

        if result != ERROR_SUCCESS {
            return Err(anyhow::anyhow!("Failed to write registry value"));
        }

        Ok(())
    }
}

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize)]
struct RegistryLockfile {
    values: HashMap<String, u32>,
}

#[cfg(windows)]
pub struct RegistryValue {
    hkey: HKEY,
    subkey: String,
    value_name: String,
    original_value: Option<u32>,
    lockfile_path: Option<PathBuf>,
    lockfile_key: String,
}

#[cfg(windows)]
unsafe impl Send for RegistryValue {}
#[cfg(windows)]
unsafe impl Sync for RegistryValue {}

#[cfg(windows)]
impl RegistryValue {
    pub fn new(hkey: HKEY, subkey: &str, value_name: &str) -> Self {
        let lockfile_key = format!("{}_{}", subkey.replace('\\', "_"), value_name);
        Self {
            hkey,
            subkey: subkey.to_string(),
            value_name: value_name.to_string(),
            original_value: None,
            lockfile_path: None,
            lockfile_key,
        }
    }

    pub fn set_lockfile_path(&mut self, lockfile_path: PathBuf) -> Result<bool> {
        self.lockfile_path = Some(lockfile_path.clone());

        if lockfile_path.exists() {
            self.restore_from_lockfile()?;
            tracing::warn!(
                "Lockfile encontrado para {} - restaurando valores originales del registro",
                self.lockfile_key
            );
            return Ok(true);
        }
        Ok(false)
    }

    fn restore_from_lockfile(&mut self) -> Result<()> {
        let lockfile_path = self
            .lockfile_path
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("No lockfile path set"))?;

        if !lockfile_path.exists() {
            return Ok(());
        }

        let content = std::fs::read_to_string(lockfile_path)?;
        let lockfile: RegistryLockfile = toml::from_str(&content)
            .map_err(|e| anyhow::anyhow!("Failed to parse lockfile: {}", e))?;

        if let Some(&original_value) = lockfile.values.get(&self.lockfile_key) {
            write_registry_dword(self.hkey, &self.subkey, &self.value_name, original_value)?;
            self.original_value = Some(original_value);
        }

        Ok(())
    }

    fn save_to_lockfile(&self) -> Result<()> {
        let lockfile_path = self
            .lockfile_path
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("No lockfile path set"))?;

        let original_value = self
            .original_value
            .ok_or_else(|| anyhow::anyhow!("No original value to save"))?;

        let mut lockfile = if lockfile_path.exists() {
            let content = std::fs::read_to_string(lockfile_path)?;
            toml::from_str(&content).unwrap_or_else(|_| RegistryLockfile {
                values: HashMap::new(),
            })
        } else {
            RegistryLockfile {
                values: HashMap::new(),
            }
        };

        lockfile
            .values
            .insert(self.lockfile_key.clone(), original_value);

        let content = toml::to_string_pretty(&lockfile)?;
        std::fs::write(lockfile_path, content)?;

        Ok(())
    }

    pub fn remove_from_lockfile(&self) -> Result<()> {
        let lockfile_path = self
            .lockfile_path
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("No lockfile path set"))?;

        if !lockfile_path.exists() {
            return Ok(());
        }

        let content = std::fs::read_to_string(lockfile_path)?;
        let mut lockfile: RegistryLockfile = toml::from_str(&content)
            .map_err(|e| anyhow::anyhow!("Failed to parse lockfile: {}", e))?;

        lockfile.values.remove(&self.lockfile_key);

        if lockfile.values.is_empty() {
            std::fs::remove_file(lockfile_path)?;
        } else {
            let content = toml::to_string_pretty(&lockfile)?;
            std::fs::write(lockfile_path, content)?;
        }

        Ok(())
    }

    pub fn load_original(&mut self) -> Result<()> {
        if self.original_value.is_some() {
            return Ok(());
        }

        self.original_value = Some(read_registry_dword(
            self.hkey,
            &self.subkey,
            &self.value_name,
        )?);
        Ok(())
    }

    pub fn get_current(&self) -> Result<u32> {
        read_registry_dword(self.hkey, &self.subkey, &self.value_name)
    }

    pub fn get_original(&self) -> Option<u32> {
        self.original_value
    }

    pub fn set_current(&mut self, value: u32) -> Result<()> {
        if self.original_value.is_none() {
            self.load_original()?;
        }

        write_registry_dword(self.hkey, &self.subkey, &self.value_name, value)?;

        if self.lockfile_path.is_some() {
            self.save_to_lockfile()?;
        }

        Ok(())
    }

    pub fn reset_to_original(&mut self) -> Result<()> {
        if let Some(original) = self.original_value {
            write_registry_dword(self.hkey, &self.subkey, &self.value_name, original)?;

            if self.lockfile_path.is_some() {
                self.remove_from_lockfile()?;
            }

            Ok(())
        } else {
            Err(anyhow::anyhow!("No original value loaded"))
        }
    }
}
