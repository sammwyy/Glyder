use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CoreConfig {
    #[serde(default = "default_check_interval")]
    pub process_check_interval_ms: u64,

    #[serde(default)]
    pub game_processes: Vec<String>,

    #[serde(default)]
    pub blacklist_processes: Vec<String>,
}

impl Default for CoreConfig {
    fn default() -> Self {
        Self {
            process_check_interval_ms: default_check_interval(),
            game_processes: vec![
                "cs2.exe".to_string(),
                "dota2.exe".to_string(),
                "valorant.exe".to_string(),
                "League of Legends.exe".to_string(),
                "overwatch.exe".to_string(),
            ],
            blacklist_processes: vec![
                "spotify.exe".to_string(),
                "discord.exe".to_string(),
                "explorer.exe".to_string(),
                "cmd.exe".to_string(),
                "powershell.exe".to_string(),
                "wsl.exe".to_string(),
                "wslbridge.exe".to_string(),
                "taskmgr.exe".to_string(),
                "steam.exe".to_string(),
                "steamwebhelper.exe".to_string(),
                "steamservice.exe".to_string(),
                "steamclient.exe".to_string(),
                "nvidia.exe".to_string(),
                "obs64.exe".to_string(),
                "obs32.exe".to_string(),
                "obs.exe".to_string(),
            ],
        }
    }
}

impl CoreConfig {
    pub fn load(config_dir: &PathBuf) -> Result<Self> {
        let config_path = config_dir.join("config.toml");

        if config_path.exists() {
            let content = std::fs::read_to_string(&config_path)?;
            Ok(toml::from_str(&content)?)
        } else {
            std::fs::create_dir_all(config_dir)?;
            let config = Self::default();
            config.save(config_dir)?;
            Ok(config)
        }
    }

    pub fn save(&self, config_dir: &PathBuf) -> Result<()> {
        let config_path = config_dir.join("config.toml");
        let content = toml::to_string_pretty(self)?;
        std::fs::write(config_path, content)?;
        Ok(())
    }
}

fn default_check_interval() -> u64 {
    2000
}
