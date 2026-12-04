pub mod capture;
pub mod classify;
pub mod commands;
pub mod config;
pub mod guide;
pub mod icons;
pub mod model;
pub mod recognizer;
pub mod push;

use std::path::PathBuf;
use std::str::FromStr;
use std::sync::Mutex;
use tauri::{Emitter, Manager};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};

/// 解析运行时 data 目录，避免依赖进程 CWD：
/// 1. `JJC_DATA_DIR` 环境变量（显式覆盖，便于调试或自定义数据包）；
/// 2. 开发期：仓库内的 `data/`（依次尝试 CARGO_MANIFEST_DIR/../data、./data、../data）；
/// 3. 安装后：`resource_dir()/data`（由 tauri.conf.json 的 bundle.resources 打包）。
///
/// 找不到时仍返回最可能的候选路径并打印警告，让命令层给出可读错误，而不是在启动时 panic。
fn resolve_data_dir<R: tauri::Runtime>(app: &tauri::AppHandle<R>) -> PathBuf {
    // 1. 环境变量显式覆盖优先。
    if let Some(override_dir) = std::env::var_os("JJC_DATA_DIR") {
        let override_dir = PathBuf::from(override_dir);
        if !override_dir.as_os_str().is_empty() {
            if !override_dir.is_dir() {
                eprintln!(
                    "[jjc-guide] 警告：JJC_DATA_DIR={} 不是有效目录，仍按该路径加载；数据相关命令会返回错误。",
                    override_dir.display()
                );
            }
            return override_dir;
        }
    }

    let mut candidates: Vec<PathBuf> = Vec::new();

    // 2. 开发期优先使用仓库内的 data/。
    if tauri::is_dev() {
        let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        if let Some(project_root) = manifest_dir.parent() {
            candidates.push(project_root.join("data"));
        }
        candidates.push(PathBuf::from("data"));
        candidates.push(PathBuf::from("../data"));
    }

    // 3. 安装后从应用资源目录读取；开发期也作为兜底候选。
    match app.path().resource_dir() {
        Ok(resource_dir) => candidates.push(resource_dir.join("data")),
        Err(err) => eprintln!("[jjc-guide] 警告：无法解析资源目录：{err}"),
    }

    if let Some(found) = candidates.iter().find(|dir| dir.is_dir()) {
        return found.clone();
    }

    let tried = candidates
        .iter()
        .map(|dir| dir.display().to_string())
        .collect::<Vec<_>>()
        .join(", ");
    let fallback = candidates
        .into_iter()
        .next()
        .unwrap_or_else(|| PathBuf::from("data"));
    eprintln!(
        "[jjc-guide] 警告：未找到 data 目录（已尝试：{tried}），回退到 {}。请确认安装包包含 data/，或设置 JJC_DATA_DIR 指向数据目录。",
        fallback.display()
    );
    fallback
}

fn portable_marker_exists(dir: &std::path::Path) -> bool {
    dir.join("portable.marker").is_file()
}

#[tauri::command]
fn is_portable() -> bool {
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(portable_marker_exists))
        .unwrap_or(false)
}

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, shortcut, event| {
                    // 按下与松开都会触发 handler，只在按下时发起识别，避免重复。
                    if event.state == ShortcutState::Pressed {
                        // try_state：state 尚未 manage 时静默跳过，不 panic。
                        let Some(state) = app.try_state::<commands::AppState>() else {
                            return;
                        };
                        let cfg = state.config.lock().unwrap().clone();
                        match config::hotkey_action(&cfg.hotkey, &cfg.talent_hotkey, shortcut) {
                            Some("analyze") => {
                                let _ = app.emit("trigger-analyze", ());
                            }
                            Some("talent") => {
                                let _ = app.emit("trigger-talent-analyze", ());
                            }
                            _ => {}
                        }
                        // 推送热键：id 比对，与 hotkey_action 的解析式路由并列。
                        let push_matches = cfg.napcat.enabled
                            && Shortcut::from_str(cfg.napcat.push_hotkey.as_str())
                                .map(|k| k.id())
                                .ok()
                                == Some(shortcut.id());
                        if push_matches {
                            commands::trigger_push(app.clone());
                        }
                    }
                })
                .build(),
        )
        .invoke_handler(tauri::generate_handler![
            commands::get_config,
            commands::set_config,
            commands::analyze,
            commands::manual_analyze,
            is_portable,
            commands::push_message,
            commands::hotkey_status,
            commands::analyze_talents,
            commands::assign_talent,
            commands::assign_talents,
            commands::get_talent_assets,
        ])
        .setup(|app| {
            let data_dir = resolve_data_dir(app.handle());
            let icons_dir = data_dir.join("icons");
            let talent_icons_dir = data_dir.join("talent_icons");
            let cfg = config::Config::load();
            app.manage(commands::AppState {
                config: Mutex::new(cfg.clone()),
                icons_dir: icons_dir.to_string_lossy().into_owned(),
                talent_icons_dir: talent_icons_dir.to_string_lossy().into_owned(),
                data_dir: data_dir.to_string_lossy().into_owned(),
                last: Mutex::new(None),
                talent: Mutex::new(commands::TalentState::default()),
                last_card: Mutex::new(None),
                pushing: std::sync::atomic::AtomicBool::new(false),
            });
            // 启动期热键失败只打日志不 panic：悬浮窗仍可用，可在设置里改热键重试。
            let gs = app.global_shortcut();
            if let Err(e) = gs.register(cfg.hotkey.as_str()) {
                eprintln!("[jjc-guide] 阵容热键 {} 注册失败：{e}", cfg.hotkey);
            }
            if cfg.talent_hotkey != cfg.hotkey {
                if let Err(e) = gs.register(cfg.talent_hotkey.as_str()) {
                    eprintln!("[jjc-guide] 奇穴热键 {} 注册失败：{e}", cfg.talent_hotkey);
                }
            }
            // 推送热键：启用且不与阵容/奇穴热键冲突时注册；冲突或失败只打日志。
            if cfg.napcat.enabled {
                if config::same_hotkey(&cfg.napcat.push_hotkey, &cfg.hotkey)
                    || config::same_hotkey(&cfg.napcat.push_hotkey, &cfg.talent_hotkey)
                {
                    eprintln!(
                        "[jjc-guide] 推送热键 {} 与阵容/奇穴热键冲突，未注册",
                        cfg.napcat.push_hotkey
                    );
                } else if let Err(e) = gs.register(cfg.napcat.push_hotkey.as_str()) {
                    eprintln!("[jjc-guide] 推送热键 {} 注册失败：{e}", cfg.napcat.push_hotkey);
                }
            }
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn detects_portable_marker() {
        let dir = std::env::temp_dir().join(format!(
            "jjc-guide-portable-test-{}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).unwrap();
        assert!(!portable_marker_exists(&dir));
        fs::write(dir.join("portable.marker"), b"").unwrap();
        assert!(portable_marker_exists(&dir));
        fs::remove_dir_all(&dir).unwrap();
    }
}
