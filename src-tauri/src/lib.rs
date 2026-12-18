pub mod buff_rules;
pub mod buff_tracker;
pub mod capture;
pub mod classify;
pub mod commands;
pub mod config;
pub mod data_update;
pub mod guide;
pub mod icons;
pub mod model;
pub mod monitor;
pub mod ocr;
pub mod push;
pub mod recognizer;
pub mod talent_ocr;
pub mod voice;

use std::path::PathBuf;
use std::str::FromStr;
use std::sync::{Mutex, RwLock};
use tauri::{Emitter, Manager};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};

/// 解析内置/开发期默认 data 目录（不考虑热更新缓存与环境变量覆盖）。
fn resolve_bundled_data_dir<R: tauri::Runtime>(app: &tauri::AppHandle<R>) -> PathBuf {
    let mut candidates: Vec<PathBuf> = Vec::new();

    // 开发期优先使用仓库内的 data/。
    if tauri::is_dev() {
        let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        if let Some(project_root) = manifest_dir.parent() {
            candidates.push(project_root.join("data"));
        }
        candidates.push(PathBuf::from("data"));
        candidates.push(PathBuf::from("../data"));
    }

    // 安装后从应用资源目录读取；开发期也作为兜底候选。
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

/// 解析运行时生效 data 目录，按优先级仲裁：
/// 1. `JJC_DATA_DIR` 环境变量（显式调试覆盖）；
/// 2. `app_data_dir()/data-cache/`（存在、完整且 dataVersion 严格高于内置版本）；
/// 3. 内置 `resource_dir()/data`（开发期为仓库内 `data/`）。
fn resolve_active_data<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
) -> (PathBuf, data_update::DataSource, Option<data_update::LocalDataManifest>) {
    let override_dir = std::env::var_os("JJC_DATA_DIR")
        .map(PathBuf::from)
        .filter(|dir| !dir.as_os_str().is_empty());
    if let Some(ref dir) = override_dir {
        if !dir.is_dir() {
            eprintln!(
                "[jjc-guide] 警告：JJC_DATA_DIR={} 不是有效目录，仍按该路径加载；数据相关命令会返回错误。",
                dir.display()
            );
        }
    }
    let bundled_dir = resolve_bundled_data_dir(app);
    let cache_dir = app
        .path()
        .app_data_dir()
        .ok()
        .map(|dir| dir.join("data-cache"));
    data_update::select_active_data_dir(override_dir, bundled_dir, cache_dir.as_deref())
}

#[cfg(target_os = "windows")]
fn configure_windows_overlay_frame(window: &tauri::WebviewWindow) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::Graphics::Dwm::{
        DwmSetWindowAttribute, DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE,
        DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND,
    };

    let Ok(raw_hwnd) = window.hwnd() else {
        return;
    };
    let hwnd = HWND(raw_hwnd.0);
    unsafe {
        // 透明无边框悬浮窗由前端 CSS 自行绘制圆角，禁用 Windows 11 DWM 自动圆角与 1px 浅色外框，
        // 避免折叠或透明区域周围残留系统边框/白边。Windows 10 不支持这些属性时静默忽略。
        let corner = DWMWCP_DONOTROUND;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            (&corner as *const _) as *const _,
            std::mem::size_of_val(&corner) as u32,
        );
        let border_color = DWMWA_COLOR_NONE;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_BORDER_COLOR,
            (&border_color as *const _) as *const _,
            std::mem::size_of_val(&border_color) as u32,
        );
    }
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
            commands::push_message,
            commands::hotkey_status,
            commands::analyze_talents,
            commands::assign_talent,
            commands::assign_talents,
            commands::get_class_talents,
            commands::get_assigned_talents,
            commands::set_class_talents,
            commands::get_talent_assets,
            commands::get_frontend_data,
            commands::get_version_info,
            commands::check_data_update,
            commands::download_and_apply_data_update,
            commands::start_buff_monitor,
            commands::stop_buff_monitor,
            commands::reset_buff_monitor,
            commands::set_monitor_row_class,
            commands::get_buff_monitor_status,
            commands::test_voice_alert,
            commands::open_buff_calibration,
            commands::get_calibration_frame,
            commands::finish_buff_calibration,
            commands::cancel_buff_calibration,
        ])
        .setup(|app| {
            #[cfg(target_os = "windows")]
            if let Some(overlay) = app.get_webview_window("overlay") {
                configure_windows_overlay_frame(&overlay);
            }
            let (data_dir, data_source, manifest) = resolve_active_data(app.handle());
            let runtime = commands::DataRuntime::new(data_dir, data_source, manifest);
            let cfg = config::Config::load();
            app.manage(commands::AppState {
                config: Mutex::new(cfg.clone()),
                runtime: RwLock::new(runtime),
                last: Mutex::new(None),
                talent: Mutex::new(commands::TalentState::default()),
                last_card: Mutex::new(None),
                pushing: std::sync::atomic::AtomicBool::new(false),
                data_updating: std::sync::atomic::AtomicBool::new(false),
                buff_monitor: Mutex::new(None),
                calibration_frame: Mutex::new(None),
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
