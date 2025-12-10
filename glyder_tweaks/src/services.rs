#[cfg(windows)]
use anyhow::Result;
#[cfg(windows)]
use serde::{Deserialize, Serialize};
#[cfg(windows)]
use std::collections::HashMap;
#[cfg(windows)]
use std::path::PathBuf;
#[cfg(windows)]
use windows::core::PCWSTR;
#[cfg(windows)]
use windows::Win32::System::Services::{
    ChangeServiceConfigW, CloseServiceHandle, OpenSCManagerW, OpenServiceW, QueryServiceConfigW,
    ENUM_SERVICE_TYPE, QUERY_SERVICE_CONFIGW, SC_MANAGER_CONNECT, SERVICE_DISABLED, SERVICE_ERROR,
    SERVICE_START_TYPE,
};

#[derive(Debug, Clone, Serialize, Deserialize)]
struct ServiceLockfile {
    services: HashMap<String, u32>,
}

#[cfg(windows)]
pub struct ServiceValue {
    service_name: String,
    original_start_type: Option<u32>,
    lockfile_path: Option<PathBuf>,
    lockfile_key: String,
}

#[cfg(windows)]
unsafe impl Send for ServiceValue {}
#[cfg(windows)]
unsafe impl Sync for ServiceValue {}

#[cfg(windows)]
impl ServiceValue {
    pub fn new(service_name: &str) -> Self {
        let lockfile_key = format!("service_{}", service_name);
        Self {
            service_name: service_name.to_string(),
            original_start_type: None,
            lockfile_path: None,
            lockfile_key,
        }
    }

    pub fn set_lockfile_path(&mut self, lockfile_path: PathBuf) -> Result<bool> {
        self.lockfile_path = Some(lockfile_path.clone());

        if lockfile_path.exists() {
            self.restore_from_lockfile()?;
            tracing::warn!(
                "Lockfile found for {} - restoring original service state",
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
        let lockfile: ServiceLockfile = toml::from_str(&content)
            .map_err(|e| anyhow::anyhow!("Failed to parse lockfile: {}", e))?;

        if let Some(&original_start_type) = lockfile.services.get(&self.lockfile_key) {
            self.set_start_type(original_start_type)?;
            self.original_start_type = Some(original_start_type);
        }

        Ok(())
    }

    fn save_to_lockfile(&self) -> Result<()> {
        let lockfile_path = self
            .lockfile_path
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("No lockfile path set"))?;

        let original_start_type = self
            .original_start_type
            .ok_or_else(|| anyhow::anyhow!("No original start type to save"))?;

        let mut lockfile = if lockfile_path.exists() {
            let content = std::fs::read_to_string(lockfile_path)?;
            toml::from_str(&content).unwrap_or_else(|_| ServiceLockfile {
                services: HashMap::new(),
            })
        } else {
            ServiceLockfile {
                services: HashMap::new(),
            }
        };

        lockfile
            .services
            .insert(self.lockfile_key.clone(), original_start_type);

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
        let mut lockfile: ServiceLockfile = toml::from_str(&content)
            .map_err(|e| anyhow::anyhow!("Failed to parse lockfile: {}", e))?;

        lockfile.services.remove(&self.lockfile_key);

        if lockfile.services.is_empty() {
            std::fs::remove_file(lockfile_path)?;
        } else {
            let content = toml::to_string_pretty(&lockfile)?;
            std::fs::write(lockfile_path, content)?;
        }

        Ok(())
    }

    fn get_start_type(&self) -> Result<u32> {
        unsafe {
            let sc_manager = OpenSCManagerW(PCWSTR::null(), PCWSTR::null(), SC_MANAGER_CONNECT)?;

            let service_name_wide: Vec<u16> =
                self.service_name.encode_utf16().chain(Some(0)).collect();
            let service = OpenServiceW(
                sc_manager,
                PCWSTR(service_name_wide.as_ptr()),
                0x00000010, // SERVICE_QUERY_CONFIG
            )?;

            let mut buffer = vec![0u8; 8192];
            let mut bytes_needed: u32 = 0;

            QueryServiceConfigW(
                service,
                Some(buffer.as_mut_ptr() as *mut _),
                buffer.len() as u32,
                &mut bytes_needed,
            )?;

            let config_ptr = buffer.as_ptr() as *const QUERY_SERVICE_CONFIGW;
            let config = &*config_ptr;
            let start_type = config.dwStartType.0;

            let _ = CloseServiceHandle(service);
            let _ = CloseServiceHandle(sc_manager);

            Ok(start_type)
        }
    }

    fn set_start_type(&self, start_type: u32) -> Result<()> {
        unsafe {
            let sc_manager = OpenSCManagerW(PCWSTR::null(), PCWSTR::null(), SC_MANAGER_CONNECT)?;

            let service_name_wide: Vec<u16> =
                self.service_name.encode_utf16().chain(Some(0)).collect();
            let service = OpenServiceW(
                sc_manager,
                PCWSTR(service_name_wide.as_ptr()),
                0x00000002, // SERVICE_CHANGE_CONFIG
            )?;

            ChangeServiceConfigW(
                service,
                ENUM_SERVICE_TYPE::default(),
                SERVICE_START_TYPE(start_type),
                SERVICE_ERROR::default(),
                PCWSTR::null(),
                PCWSTR::null(),
                None,
                PCWSTR::null(),
                PCWSTR::null(),
                PCWSTR::null(),
                PCWSTR::null(),
            )?;

            let _ = CloseServiceHandle(service);
            let _ = CloseServiceHandle(sc_manager);

            Ok(())
        }
    }

    pub fn load_original(&mut self) -> Result<()> {
        if self.original_start_type.is_some() {
            return Ok(());
        }

        self.original_start_type = Some(self.get_start_type()?);
        Ok(())
    }

    pub fn get_current(&self) -> Result<u32> {
        self.get_start_type()
    }

    pub fn get_original(&self) -> Option<u32> {
        self.original_start_type
    }

    pub fn disable(&mut self) -> Result<()> {
        if self.original_start_type.is_none() {
            self.load_original()?;
        }

        self.set_start_type(SERVICE_DISABLED.0)?;

        if self.lockfile_path.is_some() {
            self.save_to_lockfile()?;
        }

        Ok(())
    }

    pub fn reset_to_original(&mut self) -> Result<()> {
        if let Some(original) = self.original_start_type {
            self.set_start_type(original)?;

            if self.lockfile_path.is_some() {
                self.remove_from_lockfile()?;
            }

            Ok(())
        } else {
            Err(anyhow::anyhow!("No original start type loaded"))
        }
    }

    pub fn is_disabled(&self) -> Result<bool> {
        let start_type = self.get_start_type()?;
        Ok(start_type == SERVICE_DISABLED.0)
    }
}
