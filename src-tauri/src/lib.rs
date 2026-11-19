pub mod capture;
pub mod commands;
pub mod config;
pub mod guide;
pub mod icons;
pub mod model;
pub mod recognizer;

use std::sync::Mutex;
use tauri::Emitter;
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};

pub fn run() {
    tauri::Builder::default()
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, _shortcut, event| {
                    // 按下与松开都会触发 handler，只在按下时发起识别，避免重复。
                    if event.state == ShortcutState::Pressed {
                        let _ = app.emit("trigger-analyze", ());
                    }
                })
                .build(),
        )
        .manage(commands::AppState {
            config: Mutex::new(config::Config::load()),
            icons_dir: "data/icons".into(),
            data_dir: "data".into(),
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_config,
            commands::set_config,
            commands::analyze,
            commands::manual_analyze,
        ])
        .setup(|app| {
            app.global_shortcut().register("Ctrl+Shift+G")?;
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
