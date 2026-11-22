use crate::config::{Config, SlotRect};
use crate::model::GuideCard;
use crate::{capture, classify, guide, icons, recognizer};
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
    // 只在锁内取配置快照，随后立即释放；截图与识别耗时较长，不能阻塞 set_config/get_config。
    let cfg = state.config.lock().unwrap().clone();
    let own = cfg.own_combo.clone().unwrap_or_default();
    let shot = capture::capture_screen()?;
    let lib = icons::IconLibrary::load(&state.icons_dir);

    let profile_key = format!("{}x{}", shot.width(), shot.height());
    // 优先级：当前截图分辨率的内置档案（前 3 个必须有效）> 手动 enemy_slots（>=3）
    // > 旧的整屏单次匹配。档案缺失或无效时仍可用手动槽位兜底。
    let profile_slots = cfg.slot_profiles.get(&profile_key).and_then(|rects| {
        if rects.len() >= 3 && rects[..3].iter().all(SlotRect::valid) {
            Some(&rects[..3])
        } else {
            None
        }
    });
    let manual_slots = if cfg.enemy_slots.len() >= 3 {
        Some(&cfg.enemy_slots[..3])
    } else {
        None
    };
    let slot_rects = profile_slots.or(manual_slots);
    let slots_configured = slot_rects.is_some();

    let (enemies, confidences, slots, confidence): (
        Vec<String>,
        Vec<f32>,
        Vec<serde_json::Value>,
        Option<f32>,
    ) = if let Some(rects) = slot_rects {
        let found = recognizer::recognize_slots(&shot, &lib, rects, 0.6);
        let mut enemies = Vec::with_capacity(3);
        let mut confidences = Vec::with_capacity(3);
        let mut slots = Vec::with_capacity(3);
        let mut best_score: Option<f32> = None;
        for m in found {
            let matched = m.name.is_some();
            let score = if matched { m.score } else { 0.0 };
            if matched {
                best_score = Some(best_score.map_or(score, |b| b.max(score)));
            }
            let name = m.name.unwrap_or_else(|| "未知".to_string());
            slots.push(serde_json::json!({
                "name": name.clone(),
                "score": score,
                "matched": matched,
            }));
            enemies.push(name);
            confidences.push(score);
        }
        // recognize_slots 每个矩形返回一项；这里兜底补足 3 项，保证前端拿到固定长度的数组。
        while enemies.len() < 3 {
            enemies.push("未知".to_string());
            confidences.push(0.0);
            slots.push(serde_json::json!({"name": "未知", "score": 0.0, "matched": false}));
        }
        (enemies, confidences, slots, best_score)
    } else {
        // 没有可用档案/手动槽位时不再做整屏 NCC：当前图标库有 75 个模板，
        // 整屏滑动会非常慢，而且全屏匹配容易把任意相似图标误报成敌人。
        // 返回空结果，前端会显示「未知」；用户需要为该分辨率补 slot_profiles。
        eprintln!(
            "[jjc-guide] 未找到 {profile_key} 的槽位档案，跳过识别；请在 config.json 的 slot_profiles 中配置该分辨率。"
        );
        (Vec::new(), Vec::new(), Vec::new(), None)
    };

    let engine = guide::GuideEngine::load(&state.data_dir);
    // 保守分类：3 个敌方心法全部已知且阵容结构明确时才命中成套攻略；
    // 其余情况回退到「未知」，由 build 走通用拼装。
    let enemy_type = classify::classify_enemy_type(&own, &enemies).unwrap_or("未知");
    let card = engine.build(&own, &enemies, enemy_type);
    app.emit("analysis-result", &card).map_err(|e| e.to_string())?;
    let ms = t0.elapsed().as_millis();
    app.emit(
        "analysis-metrics",
        serde_json::json!({
            "ms": ms,
            "enemies": enemies,
            "enemy_type": enemy_type,
            "confidences": confidences,
            "confidence": confidence,
            "slots": slots,
            "slot_profile": profile_key,
            "slots_configured": slots_configured,
            "recognition_skipped": !slots_configured,
        }),
    )
    .ok();
    Ok(card)
}

/// 手动校正：用户只重新选择己方预设与敌方心法。
/// 阵容类型不单独传入，始终由 `classify_enemy_type` 从当前心法组合推断；
/// 这样手动纠错和热键识别走同一套规则，不会出现“类型与心法不一致”。
#[tauri::command]
pub fn manual_analyze(
    state: State<'_, AppState>,
    enemies: Vec<String>,
) -> Result<GuideCard, String> {
    let own = state
        .config
        .lock()
        .unwrap()
        .own_combo
        .clone()
        .unwrap_or_default();
    let enemy_type = classify::classify_enemy_type(&own, &enemies).unwrap_or("未知");
    let engine = guide::GuideEngine::load(&state.data_dir);
    Ok(engine.build(&own, &enemies, enemy_type))
}
