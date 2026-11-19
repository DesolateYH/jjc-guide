use crate::config::Config;
use crate::model::GuideCard;
use crate::{capture, guide, icons, recognizer};
use std::sync::Mutex;
use tauri::{AppHandle, Emitter, State};

pub struct AppState {
    pub config: Mutex<Config>,
    pub icons_dir: String,
    pub data_dir: String,
}

#[tauri::command]
pub fn get_config(state: State<'_, AppState>) -> Config {
    state.config.lock().unwrap().clone()
}

#[tauri::command]
pub fn set_config(state: State<'_, AppState>, cfg: Config) {
    cfg.save();
    *state.config.lock().unwrap() = cfg;
}

#[tauri::command]
pub fn analyze(state: State<'_, AppState>, app: AppHandle) -> Result<GuideCard, String> {
    let t0 = std::time::Instant::now();
    let shot = capture::capture_screen()?;
    let lib = icons::IconLibrary::load(&state.icons_dir);
    let gray = shot.to_luma8();
    // MVP 没有敌方头像槽位的几何信息，无法逐槽裁切；这里只在整图上匹配一次，
    // 取唯一的最佳结果，避免把同一结果重复 3 次显示成「三个相同的敌人」。
    // 真实的逐槽裁切与三路独立识别是已记录的 MVP 后续项；置信度随 metrics 发出，
    // 供后续前端做低置信高亮。
    let detected: Option<(String, String, f32)> = recognizer::match_slot(&gray, &lib);
    let (enemies, confidence): (Vec<String>, Option<f32>) = match detected {
        Some((_id, name, score)) => (vec![name], Some(score)),
        None => (Vec::new(), None),
    };
    let own = state
        .config
        .lock()
        .unwrap()
        .own_combo
        .clone()
        .unwrap_or_default();
    let engine = guide::GuideEngine::load(&state.data_dir);
    // MVP: 敌方类型未自动分类，传 "未知" -> 走「通用拼装」并展示敌方心法要点。
    // 成套攻略由 Task 6 的 manual_analyze 用户在 UI 选定 enemy_type 后触发。
    let card = engine.build(&own, &enemies, "未知");
    app.emit("analysis-result", &card).map_err(|e| e.to_string())?;
    let ms = t0.elapsed().as_millis();
    app.emit(
        "analysis-metrics",
        serde_json::json!({"ms": ms, "enemies": enemies, "confidence": confidence}),
    )
    .ok();
    Ok(card)
}

/// 手动校正：用户在悬浮窗里选定己方预设、敌方心法与敌方类型后重建攻略卡。
/// 传入的 enemy_type 必须与 matchups.json 中的字符串完全一致，否则命中不了成套攻略。
#[tauri::command]
pub fn manual_analyze(
    state: State<'_, AppState>,
    enemies: Vec<String>,
    enemy_type: String,
) -> Result<GuideCard, String> {
    let own = state
        .config
        .lock()
        .unwrap()
        .own_combo
        .clone()
        .unwrap_or_default();
    let engine = guide::GuideEngine::load(&state.data_dir);
    Ok(engine.build(&own, &enemies, &enemy_type))
}
