pub mod config;
pub mod model;
pub mod icons;
pub mod recognizer;
pub mod capture;
pub mod guide;
pub mod commands;

use tauri::Manager;

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .invoke_handler(tauri::generate_handler![
            commands::get_config,
            commands::set_config,
        ])
        .setup(|app| {
            let win = app.get_webview_window("overlay").expect("overlay window");
            #[cfg(target_os = "windows")]
            { win.set_always_on_top(true).ok(); }
            let _ = win;
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
