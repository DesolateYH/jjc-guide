use crate::config::{Config, SlotRect};
use crate::model::{GuideCard, TalentHit};
use crate::recognizer::SlotMatch;
use crate::{capture, classify, guide, icons, push, recognizer};
use std::sync::Mutex;
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_global_shortcut::GlobalShortcutExt;

/// 上一次阵容识别结果；热键 B 依赖它重建攻略卡。
#[derive(Debug, Clone)]
pub struct LastAnalysis {
    pub own: String,
    pub enemies: Vec<String>,
    pub enemy_type: String,
}

/// 奇穴扫描/归属状态；每次阵容识别时整体重置。
#[derive(Debug, Clone, Default)]
#[allow(dead_code)] // TODO(Task 4): 归属逻辑读取这些字段
pub struct TalentState {
    last_seq: u64,
    pending: Option<Vec<SlotMatch>>,
    assigned: Vec<TalentHit>,
}

pub struct AppState {
    pub config: Mutex<Config>,
    pub icons_dir: String,
    pub talent_icons_dir: String,
    pub data_dir: String,
    pub last: Mutex<Option<LastAnalysis>>,
    pub talent: Mutex<TalentState>,
    /// 最近一次识别/手动纠错生成的攻略卡，供热键推送使用。
    pub last_card: Mutex<Option<GuideCard>>,
}

#[tauri::command]
pub fn get_config(state: State<'_, AppState>) -> Config {
    state.config.lock().unwrap().clone()
}

#[tauri::command]
pub fn set_config(
    state: State<'_, AppState>,
    app: AppHandle,
    cfg: Config,
) -> Result<(), String> {
    let old = state.config.lock().unwrap().clone();
    let gs = app.global_shortcut();
    // 推送热键合法性/冲突校验前置：任何保存只要启用推送就检查（不设「是否变化」前提），
    // 避免「主热键改成推送热键」绕过校验造成一键双触发；纯校验无副作用，失败不产生注册分歧。
    if cfg.napcat.enabled {
        crate::config::validate_hotkey(&cfg.napcat.push_hotkey)?;
        if crate::config::same_hotkey(&cfg.napcat.push_hotkey, &cfg.hotkey)
            || crate::config::same_hotkey(&cfg.napcat.push_hotkey, &cfg.talent_hotkey)
        {
            return Err("推送热键不能与阵容/奇穴热键相同".into());
        }
    }
    let registered = (
        gs.is_registered(cfg.hotkey.as_str()),
        gs.is_registered(cfg.talent_hotkey.as_str()),
    );
    if let Some(plan) = crate::config::plan_hotkey_update(&old, &cfg, registered)? {
        for h in &plan.unregister {
            let _ = gs.unregister(h.as_str());
        }
        let mut done: Vec<String> = Vec::new();
        for h in &plan.register {
            if let Err(e) = gs.register(h.as_str()) {
                // 回滚：注销本次已注册的新键，恢复旧键；恢复失败必须如实告知。
                for x in &done {
                    let _ = gs.unregister(x.as_str());
                }
                let mut restore_ok = true;
                for h2 in &plan.unregister {
                    if gs.register(h2.as_str()).is_err() {
                        restore_ok = false;
                    }
                }
                let hint = if restore_ok {
                    "已保留旧热键"
                } else {
                    "旧热键恢复失败，请手动重新设置"
                };
                return Err(format!("热键 {h} 注册失败：{e}；{hint}"));
            }
            done.push(h.clone());
        }
    }
    // 推送热键：启用且有变化时换绑；禁用时注销旧的。
    // 同值但当前未注册（启动期注册失败）时也在本次保存重试。冲突/非法已在顶部前置校验。
    // 旧键本就未注册时注销失败忽略（启动期注册失败只打了日志）。
    let push_needs_rebind = cfg.napcat.enabled != old.napcat.enabled
        || cfg.napcat.push_hotkey != old.napcat.push_hotkey
        || (cfg.napcat.enabled && !gs.is_registered(cfg.napcat.push_hotkey.as_str()));
    if push_needs_rebind {
        if cfg.napcat.enabled {
            let _ = gs.unregister(old.napcat.push_hotkey.as_str());
            if let Err(e) = gs.register(cfg.napcat.push_hotkey.as_str()) {
                // 回滚：恢复旧推送热键，保证失败后原有热键仍可用。
                let _ = gs.register(old.napcat.push_hotkey.as_str());
                return Err(format!("推送热键注册失败：{e}；已保留旧热键"));
            }
        } else {
            let _ = gs.unregister(old.napcat.push_hotkey.as_str());
        }
    }
    cfg.save();
    *state.config.lock().unwrap() = cfg;
    Ok(())
}

/// 查询两个热键的真实注册状态（setup 期注册失败对用户可见的唯一途径）。
#[tauri::command]
pub fn hotkey_status(state: State<'_, AppState>, app: AppHandle) -> (bool, bool) {
    let cfg = state.config.lock().unwrap().clone();
    let gs = app.global_shortcut();
    (
        gs.is_registered(cfg.hotkey.as_str()),
        gs.is_registered(cfg.talent_hotkey.as_str()),
    )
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
    // 空识别（含三槽全部未命中）不缓存并清空旧卡：屏显与推送保持一致，
    // 且不把全【暂缺】或上一局的战报发进真实群。
    if enemies.iter().any(|e| e != "未知") {
        *state.last_card.lock().unwrap() = Some(card.clone());
    } else {
        *state.last_card.lock().unwrap() = None;
    }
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
    let card = engine.build(&own, &enemies, enemy_type);
    *state.last_card.lock().unwrap() = Some(card.clone());
    Ok(card)
}

/// 组装并发送一次推送：读配置与最近识别结果 → 推导文本 → 调 NapCat。
async fn do_push(app: &AppHandle) -> Result<String, String> {
    let state = app.state::<AppState>();
    let cfg = { state.config.lock().unwrap().napcat.clone() };
    // 未配置/未启用先短路，避免白读数据、白拼消息。
    push::validate(&cfg)?;
    let card = { state.last_card.lock().unwrap().clone() };
    let card = card.ok_or_else(|| "尚无识别结果，请先识别".to_string())?;
    let data_dir = state.data_dir.clone();
    let now = chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string();
    let message = push::build_message(&card, &data_dir, &now)?;
    push::send(&cfg, &message).await?;
    Ok(message)
}

/// 供全局热键调用：后台执行推送，结果以 `push-result` 事件回传前端。
pub fn trigger_push(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        let payload = match do_push(&app).await {
            Ok(text) => serde_json::json!({ "ok": true, "text": text }),
            Err(error) => serde_json::json!({ "ok": false, "error": error }),
        };
        if let Err(e) = app.emit("push-result", payload) {
            eprintln!("[jjc-guide] push-result emit 失败：{e}");
        }
    });
}

/// 悬浮窗「推」按钮调用。async 命令跑在 tauri 的 tokio 运行时上，
/// 推导只做本地文件读取（毫秒级），reqwest 本身异步，全程不碰 UI 线程。
#[tauri::command]
pub async fn push_message(app: AppHandle) -> Result<String, String> {
    do_push(&app).await
}
