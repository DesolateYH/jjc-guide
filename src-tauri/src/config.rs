use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    /// 己方预设组合 key，如 "策藏" / "冰蓬" / "策蓬"
    pub own_combo: Option<String>,
    /// 全局热键，如 "Ctrl+Shift+G"
    pub hotkey: String,
    /// 悬浮窗不透明度 0.0-1.0
    pub opacity: f64,
}

impl Default for Config {
    fn default() -> Self {
        Self { own_combo: None, hotkey: "Ctrl+Shift+G".into(), opacity: 0.9 }
    }
}

impl Config {
    pub fn path() -> PathBuf {
        let dir = directories::ProjectDirs::from("com", "jjcguide", "jjc-guide")
            .expect("project dirs").config_dir().to_path_buf();
        std::fs::create_dir_all(&dir).ok();
        dir.join("config.json")
    }
    pub fn load() -> Self {
        std::fs::read_to_string(Self::path()).ok()
            .and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
    }
    pub fn save(&self) {
        let s = serde_json::to_string_pretty(self).expect("serialize config");
        std::fs::write(Self::path(), s).expect("write config");
    }
}
