use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ModuleMode {
    On,
    Off,
    Auto,
}

impl Default for ModuleMode {
    fn default() -> Self {
        Self::Auto
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MonitorConfig {
    #[serde(default = "default_interval")]
    pub check_interval_ms: u64,

    #[serde(default)]
    pub modules: HashMap<String, ModuleConfig>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModuleConfig {
    pub enabled: bool,
    #[serde(default)]
    pub mode: ModuleMode,

    #[serde(flatten)]
    pub settings: HashMap<String, toml::Value>,
}

impl Default for MonitorConfig {
    fn default() -> Self {
        Self {
            check_interval_ms: default_interval(),
            modules: HashMap::new(),
        }
    }
}

fn default_interval() -> u64 {
    5000
}
