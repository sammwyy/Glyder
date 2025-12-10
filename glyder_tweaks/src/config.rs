use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TweaksConfig {
    #[serde(default)]
    pub tweaks: HashMap<String, TweakEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TweakEntry {
    pub enabled: bool,
    #[serde(flatten)]
    pub settings: HashMap<String, toml::Value>,
}

impl Default for TweaksConfig {
    fn default() -> Self {
        Self {
            tweaks: HashMap::new(),
        }
    }
}
