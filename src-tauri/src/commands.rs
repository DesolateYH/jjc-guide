use crate::config::Config;
#[tauri::command]
pub fn get_config() -> Config { Config::load() }
#[tauri::command]
pub fn set_config(cfg: Config) { cfg.save(); }
