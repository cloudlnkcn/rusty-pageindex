use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::fs;
use anyhow::Result;

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct Config {
    pub openai_api_key: String,
    pub openai_api_base: Option<String>,
    pub default_model: String,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            openai_api_key: String::new(),
            openai_api_base: None,
            default_model: "gpt-4o".to_string(),
        }
    }
}

pub fn get_config_dir() -> PathBuf {
    if let Ok(dir) = std::env::var("RINDEX_CONFIG_DIR") {
        return PathBuf::from(dir);
    }
    dirs::home_dir()
        .map(|h| h.join(".rusty-page-indexer"))
        .unwrap_or_else(|| PathBuf::from(".rusty-page-indexer"))
}

pub fn load_config() -> Result<Config> {
    let config_path = get_config_dir().join("config.toml");
    if !config_path.exists() {
        return Ok(Config::default());
    }
    
    let content = fs::read_to_string(config_path)?;
    let config: Config = toml::from_str(&content)?;
    Ok(config)
}

pub fn save_config(config: &Config) -> Result<()> {
    let dir = get_config_dir();
    fs::create_dir_all(&dir)?;
    
    let path = dir.join("config.toml");
    let content = toml::to_string_pretty(config)?;
    fs::write(path, content)?;
    Ok(())
}
