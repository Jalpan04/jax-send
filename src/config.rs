use crate::protocol::{
    generate_alias, generate_id, DeviceType, ProtocolType, QuickSaveMode, DEFAULT_MULTICAST_ADDR,
    DEFAULT_PORT,
};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub alias: String,
    pub fingerprint: String,
    pub device_type: DeviceType,
    pub quick_save: QuickSaveMode,
    pub save_dir: PathBuf,
    pub theme: String,
    pub accent_color: String,
    pub animations: bool,
    pub save_to_history: bool,
    pub port: u16,
    pub multicast_addr: String,
    pub protocol: ProtocolType,
    pub favorites: Vec<String>,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            alias: generate_alias(),
            fingerprint: generate_id(32),
            device_type: DeviceType::Desktop,
            quick_save: QuickSaveMode::Off,
            save_dir: dirs::download_dir().unwrap_or_else(|| PathBuf::from(".")),
            theme: "dark".to_string(),
            accent_color: "crimson".to_string(),
            animations: true,
            save_to_history: true,
            port: DEFAULT_PORT,
            multicast_addr: DEFAULT_MULTICAST_ADDR.to_string(),
            protocol: ProtocolType::Https,
            favorites: Vec::new(),
        }
    }
}

pub fn config_path() -> PathBuf {
    dirs::config_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("jax-send")
        .join("config.json")
}

pub fn load_config() -> AppConfig {
    let path = config_path();
    if let Ok(raw) = std::fs::read_to_string(&path) {
        if let Ok(mut cfg) = serde_json::from_str::<AppConfig>(&raw) {
            if cfg.alias.trim().is_empty() {
                cfg.alias = generate_alias();
            }
            if cfg.fingerprint.len() < 6 {
                cfg.fingerprint = generate_id(32);
            }
            if cfg.port == 0 {
                cfg.port = DEFAULT_PORT;
            }
            if cfg.multicast_addr.trim().is_empty() {
                cfg.multicast_addr = DEFAULT_MULTICAST_ADDR.to_string();
            }
            return cfg;
        }
    }
    let cfg = AppConfig::default();
    save_config(&cfg);
    cfg
}

pub fn save_config(cfg: &AppConfig) {
    let path = config_path();
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(json) = serde_json::to_string_pretty(cfg) {
        let _ = std::fs::write(path, json);
    }
}
