use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

/// Default per-request timeout in seconds when neither config nor env sets it.
pub const DEFAULT_REQUEST_TIMEOUT_SECS: u64 = 60;
/// Default retry count for transient LLM failures.
pub const DEFAULT_MAX_RETRIES: u32 = 3;
/// Default max in-flight LLM requests (semaphore permits).
pub const DEFAULT_MAX_CONCURRENCY: u32 = 10;

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct Config {
    pub openai_api_key: String,
    pub openai_api_base: Option<String>,
    pub default_model: String,
    /// Max retries on transient LLM failures (429/5xx/network). None = default.
    #[serde(default)]
    pub max_retries: Option<u32>,
    /// Per-request timeout in seconds. None = default.
    #[serde(default)]
    pub request_timeout: Option<u64>,
    /// Max concurrent in-flight LLM requests. None = default.
    #[serde(default)]
    pub max_concurrency: Option<u32>,
    /// Vision model used by `--vision` to describe images (e.g. qwen2.5vl:7b).
    /// None = vision disabled / use RINDEX_VISION_MODEL env var.
    #[serde(default)]
    pub vision_model: Option<String>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            openai_api_key: String::new(),
            openai_api_base: None,
            default_model: "gpt-4o".to_string(),
            max_retries: None,
            request_timeout: None,
            max_concurrency: None,
            vision_model: None,
        }
    }
}

/// Resolved, concrete runtime settings handed to the LLM client. Unlike
/// `Config`, every field is non-optional with a real value baked in.
#[derive(Debug, Clone, Copy)]
pub struct LlmSettings {
    pub max_retries: u32,
    pub request_timeout: u64,
    pub max_concurrency: u32,
}

impl LlmSettings {
    pub fn from_config(cfg: &Config) -> Self {
        Self {
            max_retries: cfg.max_retries.unwrap_or(DEFAULT_MAX_RETRIES),
            request_timeout: cfg.request_timeout.unwrap_or(DEFAULT_REQUEST_TIMEOUT_SECS),
            max_concurrency: cfg.max_concurrency.unwrap_or(DEFAULT_MAX_CONCURRENCY),
        }
    }
}

impl Default for LlmSettings {
    fn default() -> Self {
        Self {
            max_retries: DEFAULT_MAX_RETRIES,
            request_timeout: DEFAULT_REQUEST_TIMEOUT_SECS,
            max_concurrency: DEFAULT_MAX_CONCURRENCY,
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
    // Load a .env file if present (no-op when absent). The dotenv crate was a
    // declared dependency before but unused; this finally activates it so the
    // standard OPENAI_API_KEY workflow works out of the box.
    let _ = dotenv::dotenv();

    let config_path = get_config_dir().join("config.toml");
    let mut config = if config_path.exists() {
        let content = fs::read_to_string(config_path)?;
        toml::from_str(&content)?
    } else {
        Config::default()
    };

    // Environment variables override config.toml (matching how get_config_dir
    // honors RINDEX_CONFIG_DIR). Read last so an explicit env wins on both
    // sides of a fresh shell.
    if let Ok(v) = std::env::var("OPENAI_API_KEY")
        && !v.is_empty()
    {
        config.openai_api_key = v;
    }
    if let Ok(v) = std::env::var("OPENAI_BASE_URL")
        && !v.is_empty()
    {
        config.openai_api_base = Some(v);
    }
    if let Ok(v) = std::env::var("RINDEX_MODEL")
        && !v.is_empty()
    {
        config.default_model = v;
    }
    if let Ok(v) = std::env::var("RINDEX_MAX_RETRIES")
        && let Ok(n) = v.parse::<u32>()
    {
        config.max_retries = Some(n);
    }
    if let Ok(v) = std::env::var("RINDEX_REQUEST_TIMEOUT")
        && let Ok(n) = v.parse::<u64>()
    {
        config.request_timeout = Some(n);
    }
    if let Ok(v) = std::env::var("RINDEX_MAX_CONCURRENCY")
        && let Ok(n) = v.parse::<u32>()
    {
        config.max_concurrency = Some(n);
    }
    if let Ok(v) = std::env::var("RINDEX_VISION_MODEL")
        && !v.is_empty()
    {
        config.vision_model = Some(v);
    }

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_sensible() {
        let cfg = Config::default();
        assert!(cfg.openai_api_key.is_empty());
        assert_eq!(cfg.default_model, "gpt-4o");
        assert!(cfg.max_retries.is_none());
    }

    #[test]
    fn llm_settings_uses_defaults_when_unset() {
        let cfg = Config::default();
        let s = LlmSettings::from_config(&cfg);
        assert_eq!(s.max_retries, DEFAULT_MAX_RETRIES);
        assert_eq!(s.request_timeout, DEFAULT_REQUEST_TIMEOUT_SECS);
        assert_eq!(s.max_concurrency, DEFAULT_MAX_CONCURRENCY);
    }

    #[test]
    fn llm_settings_picks_up_config_values() {
        let mut cfg = Config::default();
        cfg.max_retries = Some(5);
        cfg.request_timeout = Some(30);
        cfg.max_concurrency = Some(2);
        let s = LlmSettings::from_config(&cfg);
        assert_eq!(s.max_retries, 5);
        assert_eq!(s.request_timeout, 30);
        assert_eq!(s.max_concurrency, 2);
    }

    #[test]
    fn deserialize_old_config_without_new_fields() {
        // Existing config.toml files lack the new optional fields — serde must
        // default them rather than reject the file.
        let toml = r#"
openai_api_key = 'sk-test'
default_model = 'gpt-4o-mini'
"#;
        let cfg: Config = toml::from_str(toml).unwrap();
        assert_eq!(cfg.openai_api_key, "sk-test");
        assert_eq!(cfg.default_model, "gpt-4o-mini");
        assert!(cfg.max_retries.is_none());
        assert!(cfg.request_timeout.is_none());
        assert!(cfg.max_concurrency.is_none());
    }
}
