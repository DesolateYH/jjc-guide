use crate::config::{Config, SlotRect};
use crate::model::{GuideCard, TalentHit};
use crate::recognizer::SlotMatch;
use crate::{capture, classify, guide, icons, push, recognizer};
use serde::Serialize;
use std::collections::HashMap;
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
pub struct TalentState {
    /// 已接受的最大客户端 seq；更早的迟到扫描结果被丢弃（spec §8「重复按热键 B」）。
    last_seq: u64,
    /// 最近一次未归属的扫描结果。
    pending: Option<Vec<SlotMatch>>,
    /// 已归属结果，按心法替换、按心法累积。
    assigned: Vec<TalentHit>,
}

/// 规整手动编辑的奇穴名单：去首尾空白、丢弃空项；全空视为未填写。
/// `assign_with` 与 `assign_talents` 共用，保证空位数按「实际填写」的槽数计算。
fn normalize_talent_names(talents: Vec<String>) -> Result<Vec<String>, String> {
    let talents: Vec<String> = talents
        .into_iter()
        .map(|name| name.trim().to_string())
        .filter(|name| !name.is_empty())
        .collect();
    if talents.is_empty() {
        return Err("奇穴名单为空，请至少填写一个奇穴名称".into());
    }
    // 手动校正名称最终进入攻略卡文本（前端 innerHTML 渲染），必须在入口拒绝 HTML。
    if let Some(bad) = talents.iter().find(|name| !is_valid_talent_name(name)) {
        return Err(format!("奇穴名含非法字符或过长：{bad}"));
    }
    Ok(talents)
}

/// 允许的中文/字母数字与分隔符；长度上限与前端输入框 maxlength 一致。
fn is_valid_talent_name(name: &str) -> bool {
    let len = name.chars().count();
    len > 0
        && len <= 24
        && name.chars().all(|c| {
            c.is_ascii_alphanumeric()
                || ('\u{4e00}'..='\u{9fff}').contains(&c)
                || matches!(c, '·' | '・' | '-' | '_' | ' ')
        })
}

impl TalentState {
    /// 记录一次扫描；返回 false 表示这是过期结果、已被丢弃。
    pub fn record_scan(&mut self, seq: u64, slots: Vec<SlotMatch>) -> bool {
        if seq <= self.last_seq {
            return false;
        }
        self.last_seq = seq;
        self.pending = Some(slots);
        true
    }

    pub fn pending(&self) -> Option<&Vec<SlotMatch>> {
        self.pending.as_ref()
    }

    /// 把最近一次扫描归属到 `class`；同名心法替换，返回最新完整归属列表。
    pub fn assign(&mut self, class: &str) -> Result<Vec<TalentHit>, String> {
        let slots = self
            .pending
            .take()
            .ok_or("请先按奇穴识别热键扫描面板")?;
        let talents: Vec<String> = slots.iter().filter_map(|m| m.name.clone()).collect();
        if talents.is_empty() {
            return Err("未识别到任何奇穴槽位，请检查面板截图与槽位配置".into());
        }
        let unknown_slots = slots.iter().filter(|m| m.name.is_none()).count();
        self.assigned.retain(|h| h.class != class);
        self.assigned.push(TalentHit { class: class.into(), talents, unknown_slots });
        Ok(self.assigned.clone())
    }

    /// 手动归属：用前端编辑后的奇穴名单替换 `class` 的归属。
    /// 不要求 pending 存在（允许纯手动录入），但成功后与 `assign` 一致消费 pending，
    /// 防止同一份扫描结果被再次归属；空名单先报错、不消费 pending。
    pub fn assign_with(
        &mut self,
        class: &str,
        talents: Vec<String>,
        unknown_slots: usize,
    ) -> Result<Vec<TalentHit>, String> {
        let talents = normalize_talent_names(talents)?;
        self.pending.take();
        self.assigned.retain(|h| h.class != class);
        self.assigned.push(TalentHit { class: class.into(), talents, unknown_slots });
        Ok(self.assigned.clone())
    }

    pub fn assigned_classes(&self) -> Vec<String> {
        self.assigned.iter().map(|h| h.class.clone()).collect()
    }

    /// 清空扫描与归属，但保留 last_seq——前端 seq 单调递增，reset 不得让旧 seq 复活。
    pub fn reset(&mut self) {
        let keep = self.last_seq;
        *self = TalentState { last_seq: keep, pending: None, assigned: Vec::new() };
    }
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
    /// 推送 in-flight 守卫：按钮与热键并发触发时只放行一个，防双发。
    pub pushing: std::sync::atomic::AtomicBool,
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
                let push_changed = cfg.napcat.enabled != old.napcat.enabled
                    || cfg.napcat.push_hotkey != old.napcat.push_hotkey;
                if push_changed {
                    // 回滚：恢复旧推送热键，保证失败后原有热键仍可用。
                    let _ = gs.register(old.napcat.push_hotkey.as_str());
                    return Err(format!("推送热键注册失败：{e}；已保留旧热键"));
                }
                // 纯重试失败（键仍被占用）不阻断无关保存；热键状态可经 hotkey_status/启动日志排查。
                eprintln!("[jjc-guide] 推送热键 {} 重试注册失败：{e}", cfg.napcat.push_hotkey);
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
    // 阵容识别即重置奇穴归属（spec §3 状态设计）。
    // 注意 classify 返回 &'static str，LastAnalysis.enemy_type 是 String，需 to_string()。
    *state.last.lock().unwrap() = Some(LastAnalysis {
        own: own.clone(),
        enemies: enemies.clone(),
        enemy_type: enemy_type.to_string(),
    });
    state.talent.lock().unwrap().reset();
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
    // 手动纠正也是一次阵容识别：重置奇穴归属，避免旧归属挂到新阵容上。
    *state.last.lock().unwrap() = Some(LastAnalysis {
        own: own.clone(),
        enemies: enemies.clone(),
        enemy_type: enemy_type.to_string(),
    });
    state.talent.lock().unwrap().reset();
    let engine = guide::GuideEngine::load(&state.data_dir);
    let card = engine.build(&own, &enemies, enemy_type);
    *state.last_card.lock().unwrap() = Some(card.clone());
    Ok(card)
}

/// 奇穴扫描结果（发给前端渲染归属条）。
#[derive(Debug, Clone, Serialize)]
pub struct TalentScanResult {
    pub seq: u64,
    /// 每槽 {name: string|null, score, matched}，与 analysis-metrics 的 slots 同构。
    pub slots: Vec<serde_json::Value>,
    /// 已有归属的心法名（前端打 ✓）。
    pub assigned: Vec<String>,
}

/// 热键 B：识别当前分辨率标定过的奇穴面板槽位。
/// 需要先有 LastAnalysis（热键 A / 手动纠正）；无槽位档案或图标库时返回可读错误。
#[tauri::command]
pub fn analyze_talents(
    state: State<'_, AppState>,
    app: AppHandle,
    seq: u64,
) -> Result<TalentScanResult, String> {
    let t0 = std::time::Instant::now();
    // 闸门按「存在且至少一个已知心法」判定：空识别（全未知）也写了 Some（Task 4 Step 4），
    // 单纯 is_none 会让 spec §8 的「请先识别阵容」失效（质量评审 Task 4 Rec #2）。
    let gate_ok = state
        .last
        .lock()
        .unwrap()
        .as_ref()
        .is_some_and(|l| l.enemies.iter().any(|e| e != "未知"));
    if !gate_ok {
        return Err("请先识别阵容，再识别奇穴面板".into());
    }
    let cfg = state.config.lock().unwrap().clone();
    let shot = capture::capture_screen()?;
    let profile_key = format!("{}x{}", shot.width(), shot.height());
    let rects = cfg
        .talent_profiles
        .get(&profile_key)
        .filter(|r| !r.is_empty() && r.iter().all(SlotRect::valid))
        .ok_or_else(|| {
            format!("未配置 {profile_key} 的奇穴面板槽位，请提供该分辨率的奇穴面板截图做标定")
        })?;
    let lib = icons::IconLibrary::try_load(&state.talent_icons_dir, "talent_icons.json")
        .map_err(|e| format!("奇穴图标库不可用（{e}）：请先运行 tools/crop_talent_icons.py 生成 data/talent_icons/"))?;
    let found = recognizer::recognize_slots(&shot, &lib, rects, 0.6);
    let slots: Vec<serde_json::Value> = found
        .iter()
        .map(|m| {
            serde_json::json!({ "name": m.name, "score": m.score, "matched": m.name.is_some() })
        })
        .collect();
    let assigned = {
        let mut ts = state.talent.lock().unwrap();
        // 消费返回值：等 seq 的重放会被拒绝、不写 pending 不 emit（Task 4 Rec #5）。
        // 注意边界：in-flight 的「更大 seq」在本同步线程模型下无法与 reset 并发
        // （命令在主线程串行），故未被 seq 检查覆盖也无害；若未来改 async 需引入 epoch。
        if !ts.record_scan(seq, found) {
            return Err(format!("扫描结果已过期（seq {seq}），请重新按奇穴识别热键"));
        }
        ts.assigned_classes()
    };
    app.emit(
        "talent-metrics",
        serde_json::json!({
            "seq": seq,
            "ms": t0.elapsed().as_millis(),
            "slots": slots,
            "slot_profile": profile_key,
        }),
    )
    .ok();
    Ok(TalentScanResult { seq, slots, assigned })
}

/// 把最近一次奇穴扫描归属到某个敌方心法，重建带奇穴小节的攻略卡。
#[tauri::command]
pub fn assign_talent(
    state: State<'_, AppState>,
    class_name: String,
) -> Result<GuideCard, String> {
    let last = state.last.lock().unwrap().clone().ok_or("请先识别阵容")?;
    // 归属目标必须是本局已识别的敌方心法，否则任意字符串都会生成幻影分组；
    // 校验放在 assign 之前，避免无效归属消费掉 pending（质量评审 Task 4 Rec #2）。
    if class_name == "未知" || !last.enemies.contains(&class_name) {
        return Err(format!("「{class_name}」不在本局敌方阵容中"));
    }
    let hits = state.talent.lock().unwrap().assign(&class_name)?;
    // 有意不刷新 state.last_card：push::build_message 从数据文件重推导、不读 card.sections；
    // 若未来 push 改读 sections，此处必须同步更新缓存。
    let engine = guide::GuideEngine::load(&state.data_dir);
    Ok(engine.build_with_talents(&last.own, &last.enemies, &last.enemy_type, &hits))
}

/// 手动归属：前端把编辑后的奇穴名单提交给指定敌方心法，重建攻略卡。
/// 校验与 `assign_talent` 相同；空位数按面板 9 个槽位减去实际填写数计算。
#[tauri::command]
pub fn assign_talents(
    state: State<'_, AppState>,
    class_name: String,
    talents: Vec<String>,
) -> Result<GuideCard, String> {
    let last = state.last.lock().unwrap().clone().ok_or("请先识别阵容")?;
    // 与 assign_talent 同源校验：目标必须是本局已识别的敌方心法，防幻影分组。
    if class_name == "未知" || !last.enemies.contains(&class_name) {
        return Err(format!("「{class_name}」不在本局敌方阵容中"));
    }
    // 先规整再算空位：空白项不计入已填槽位。
    let talents = normalize_talent_names(talents)?;
    let unknown_slots = 9usize.saturating_sub(talents.len());
    let hits = state
        .talent
        .lock()
        .unwrap()
        .assign_with(&class_name, talents, unknown_slots)?;
    // 与 assign_talent 相同：有意不刷新 state.last_card（push 从数据文件重推导）。
    let engine = guide::GuideEngine::load(&state.data_dir);
    Ok(engine.build_with_talents(&last.own, &last.enemies, &last.enemy_type, &hits))
}

/// 奇穴图标与说明数据，供前端渲染奇穴归属面板。
/// `icons` 键为 `<心法>/<奇穴名>`（同 talent_icons.json 的 id），值为 PNG data URL；
/// `info` 为 data/talent-info.json 的原始 JSON。数据尚未生成时返回空值，前端照常可用。
#[derive(Debug, Clone, Serialize)]
pub struct TalentAssets {
    pub icons: HashMap<String, String>,
    pub info: serde_json::Value,
}

#[tauri::command]
pub fn get_talent_assets(state: State<'_, AppState>) -> TalentAssets {
    load_talent_assets(
        std::path::Path::new(&state.talent_icons_dir),
        std::path::Path::new(&state.data_dir),
    )
}

/// 读取奇穴图标索引 + 说明文件。任一索引缺失/损坏都只记日志并返回空值，
/// 不阻断前端；单个 PNG 打不开时跳过该图标，其余图标仍可用。
fn load_talent_assets(
    icons_dir: &std::path::Path,
    data_dir: &std::path::Path,
) -> TalentAssets {
    let mut icons = HashMap::new();
    let meta_path = icons_dir.join("talent_icons.json");
    match std::fs::read_to_string(&meta_path)
        .map_err(|e| format!("读取 {} 失败：{e}", meta_path.display()))
        .and_then(|s| {
            serde_json::from_str::<Vec<icons::IconMeta>>(&s)
                .map_err(|e| format!("解析 {} 失败：{e}", meta_path.display()))
        }) {
        Ok(metas) => {
            for meta in metas {
                let path = icons_dir.join(&meta.file);
                match std::fs::read(&path) {
                    Ok(bytes) => {
                        let url = format!("data:image/png;base64,{}", base64_encode(&bytes));
                        icons.insert(meta.id, url);
                    }
                    Err(e) => {
                        eprintln!("[jjc-guide] 跳过奇穴图标 {}：{e}", path.display());
                    }
                }
            }
        }
        Err(e) => eprintln!("[jjc-guide] 奇穴图标索引不可用（{e}），icons 返回空表"),
    }

    let info_path = data_dir.join("talent-info.json");
    let info = match std::fs::read_to_string(&info_path) {
        Ok(s) => serde_json::from_str(&s).unwrap_or_else(|e| {
            eprintln!(
                "[jjc-guide] 解析 {} 失败：{e}，info 返回空对象",
                info_path.display()
            );
            serde_json::json!({})
        }),
        Err(e) => {
            eprintln!(
                "[jjc-guide] 读取 {} 失败：{e}，info 返回空对象",
                info_path.display()
            );
            serde_json::json!({})
        }
    };
    TalentAssets { icons, info }
}

/// 标准 base64（RFC 4648，含 `=` 填充）。只用于把奇穴 PNG 内联成 data URL，
/// 避免为一个小功能引入额外 crate。
fn base64_encode(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity((bytes.len() + 2) / 3 * 4);
    for chunk in bytes.chunks(3) {
        let n = ((chunk[0] as u32) << 16)
            | ((chunk.get(1).copied().unwrap_or(0) as u32) << 8)
            | chunk.get(2).copied().unwrap_or(0) as u32;
        out.push(TABLE[(n >> 18) as usize & 0x3f] as char);
        out.push(TABLE[(n >> 12) as usize & 0x3f] as char);
        out.push(if chunk.len() > 1 {
            TABLE[(n >> 6) as usize & 0x3f] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[n as usize & 0x3f] as char
        } else {
            '='
        });
    }
    out
}

/// 组装并发送一次推送；同一时刻只放行一个（按钮/热键并发时后者直接报错，防双发）。
async fn do_push(app: &AppHandle) -> Result<String, String> {
    let state = app.state::<AppState>();
    if state
        .pushing
        .compare_exchange(
            false,
            true,
            std::sync::atomic::Ordering::SeqCst,
            std::sync::atomic::Ordering::SeqCst,
        )
        .is_err()
    {
        return Err("已有推送进行中，请稍候".into());
    }
    // 拿到防重守卫后再通知前端「开始」，按钮与全局热键两条路径共用。
    if let Err(e) = app.emit("push-started", ()) {
        eprintln!("[jjc-guide] push-started emit 失败：{e}");
    }
    let result = do_push_inner(app).await;
    app.state::<AppState>()
        .pushing
        .store(false, std::sync::atomic::Ordering::SeqCst);
    result
}

/// 组装并发送一次推送：读配置与最近识别结果 → 推导文本 → 调 NapCat。
async fn do_push_inner(app: &AppHandle) -> Result<String, String> {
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

#[cfg(test)]
mod tests {
    use super::*;

    fn slot(name: Option<&str>) -> SlotMatch {
        SlotMatch { name: name.map(Into::into), id: None, score: 0.9 }
    }

    #[test]
    fn stale_scan_is_dropped() {
        let mut ts = TalentState::default();
        assert!(ts.record_scan(2, vec![slot(Some("青阳"))]));
        // 更早的 seq 迟到：不得覆盖更新的扫描结果。
        assert!(!ts.record_scan(1, vec![slot(Some("破重围"))]));
        let pending = ts.pending().expect("pending 应保留 seq=2 的结果");
        assert_eq!(pending[0].name.as_deref(), Some("青阳"));
        // 等 seq 视为重复投递，同样拒绝。
        assert!(!ts.record_scan(2, vec![slot(Some("重复"))]));
        assert_eq!(ts.pending().unwrap()[0].name.as_deref(), Some("青阳"));
    }

    #[test]
    fn assign_replaces_same_class_and_keeps_others() {
        let mut ts = TalentState::default();
        ts.record_scan(1, vec![slot(Some("青阳")), slot(None)]);
        let hits = ts.assign("天策").unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].talents, vec!["青阳".to_string()]);
        assert_eq!(hits[0].unknown_slots, 1);

        ts.record_scan(2, vec![slot(Some("探梅"))]);
        let hits = ts.assign("藏剑").unwrap();
        assert_eq!(hits.len(), 2, "不同心法的归属应累积");

        ts.record_scan(3, vec![slot(Some("破重围"))]);
        let hits = ts.assign("天策").unwrap();
        assert_eq!(hits.len(), 2, "同名心法重归属应替换而不是追加");
        assert_eq!(
            hits.iter().find(|h| h.class == "天策").unwrap().talents,
            vec!["破重围".to_string()]
        );
        assert_eq!(ts.assigned_classes(), vec!["藏剑".to_string(), "天策".to_string()]);
    }

    #[test]
    fn assign_without_pending_errors() {
        let mut ts = TalentState::default();
        assert!(ts.assign("天策").is_err());
        ts.record_scan(1, vec![slot(None)]);
        assert!(ts.assign("天策").is_err(), "全部槽位未命中应报错而不是产出空归属");
    }

    #[test]
    fn reset_clears_everything() {
        let mut ts = TalentState::default();
        ts.record_scan(1, vec![slot(Some("青阳"))]);
        let _ = ts.assign("天策").unwrap();
        ts.record_scan(2, vec![slot(Some("探梅"))]);
        ts.reset();
        assert!(ts.pending().is_none());
        assert!(ts.assigned_classes().is_empty());
        // reset 清 pending/assigned 但保留 last_seq：旧 seq 不复活。
        assert!(!ts.record_scan(1, vec![slot(Some("旧"))]));
        assert!(ts.record_scan(3, vec![slot(Some("乘龙"))]), "更大的新 seq 必须可用");
    }

    #[test]
    fn newer_scan_overwrites_pending() {
        let mut ts = TalentState::default();
        assert!(ts.record_scan(1, vec![slot(Some("A"))]));
        assert!(ts.record_scan(2, vec![slot(Some("B"))]));
        assert_eq!(ts.pending().unwrap()[0].name.as_deref(), Some("B"));
    }

    #[test]
    fn assign_consumes_pending() {
        let mut ts = TalentState::default();
        ts.record_scan(1, vec![slot(Some("青阳"))]);
        ts.assign("天策").unwrap();
        assert!(ts.pending().is_none(), "归属成功后 pending 必须被消费，防重复归属");
    }

    #[test]
    fn assign_with_rejects_empty_list() {
        let mut ts = TalentState::default();
        assert!(ts.assign_with("天策", Vec::new(), 9).is_err());
        // 只有空白项也视为空名单，且不得写入归属。
        assert!(ts
            .assign_with("天策", vec![" ".into(), "".into()], 9)
            .is_err());
        assert!(ts.assigned_classes().is_empty());
    }

    #[test]
    fn assign_with_replaces_same_class() {
        let mut ts = TalentState::default();
        let hits = ts
            .assign_with("天策", vec![" 青阳 ".into(), "".into()], 0)
            .unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].talents, vec!["青阳".to_string()], "应去空白并丢弃空项");

        let hits = ts.assign_with("天策", vec!["破重围".into()], 0).unwrap();
        assert_eq!(hits.len(), 1, "同名心法重归属应替换而不是追加");
        assert_eq!(hits[0].talents, vec!["破重围".to_string()]);
    }

    #[test]
    fn assign_with_preserves_unknown_slots() {
        let mut ts = TalentState::default();
        let hits = ts
            .assign_with("天策", vec!["青阳".into(), "破重围".into()], 3)
            .unwrap();
        assert_eq!(hits[0].unknown_slots, 3);
        // 替换归属时以本次传入的空位数为准。
        let hits = ts.assign_with("天策", vec!["青阳".into()], 5).unwrap();
        assert_eq!(hits[0].unknown_slots, 5);
    }

    #[test]
    fn assign_with_appends_different_class() {
        let mut ts = TalentState::default();
        ts.assign_with("天策", vec!["青阳".into()], 0).unwrap();
        let hits = ts.assign_with("藏剑", vec!["探梅".into()], 0).unwrap();
        assert_eq!(hits.len(), 2, "不同心法的归属应累积");
        assert_eq!(ts.assigned_classes(), vec!["天策".to_string(), "藏剑".to_string()]);
    }

    #[test]
    fn assign_with_consumes_pending_on_success() {
        let mut ts = TalentState::default();
        ts.record_scan(1, vec![slot(Some("青阳"))]);
        ts.assign_with("天策", vec!["破重围".into()], 0).unwrap();
        assert!(ts.pending().is_none(), "手动归属成功后同样消费 pending，防重复归属");
    }

    fn temp_dir(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "jjc-talent-assets-{}-{tag}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn base64_matches_rfc4648_vectors() {
        assert_eq!(base64_encode(b""), "");
        assert_eq!(base64_encode(b"Man"), "TWFu");
        assert_eq!(base64_encode(b"Ma"), "TWE=");
        assert_eq!(base64_encode(b"M"), "TQ==");
        // 覆盖 3 字节对齐边界与常见的多组输入。
        assert_eq!(base64_encode(b"Many"), "TWFueQ==");
        assert_eq!(base64_encode(b"hello"), "aGVsbG8=");
    }

    #[test]
    fn load_talent_assets_reads_icons_and_info() {
        let root = temp_dir("ok");
        let icons_dir = root.join("talent_icons");
        let data_dir = root.join("data");
        std::fs::create_dir_all(icons_dir.join("天策")).unwrap();
        std::fs::create_dir_all(&data_dir).unwrap();
        std::fs::write(icons_dir.join("天策/青阳.png"), b"Man").unwrap();
        std::fs::write(
            icons_dir.join("talent_icons.json"),
            r#"[{"id":"天策/青阳","name":"青阳","file":"天策/青阳.png"}]"#,
        )
        .unwrap();
        std::fs::write(
            data_dir.join("talent-info.json"),
            r#"{"version":1,"classes":{"天策":{"slots":[]}}}"#,
        )
        .unwrap();

        let assets = load_talent_assets(&icons_dir, &data_dir);
        assert_eq!(
            assets.icons.get("天策/青阳").map(String::as_str),
            Some("data:image/png;base64,TWFu")
        );
        assert_eq!(assets.info["version"], serde_json::json!(1));
        assert_eq!(
            assets.info["classes"]["天策"]["slots"],
            serde_json::json!([])
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn load_talent_assets_degrades_to_empty_when_files_missing() {
        // 图标/说明尚未生成时命令不能失败：前端拿到空表照常渲染。
        let root = temp_dir("missing");
        let assets = load_talent_assets(&root.join("talent_icons"), &root.join("data"));
        assert!(assets.icons.is_empty());
        assert_eq!(assets.info, serde_json::json!({}));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn load_talent_assets_degrades_on_corrupt_json() {
        let root = temp_dir("corrupt");
        let icons_dir = root.join("talent_icons");
        let data_dir = root.join("data");
        std::fs::create_dir_all(&icons_dir).unwrap();
        std::fs::create_dir_all(&data_dir).unwrap();
        std::fs::write(icons_dir.join("talent_icons.json"), b"not json").unwrap();
        std::fs::write(data_dir.join("talent-info.json"), b"{broken").unwrap();

        let assets = load_talent_assets(&icons_dir, &data_dir);
        assert!(assets.icons.is_empty());
        assert_eq!(assets.info, serde_json::json!({}));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn load_talent_assets_skips_unreadable_icon_files() {
        // 索引里有条目但 PNG 缺失：跳过该图标，其余图标仍返回。
        let root = temp_dir("skip");
        let icons_dir = root.join("talent_icons");
        let data_dir = root.join("data");
        std::fs::create_dir_all(icons_dir.join("天策")).unwrap();
        std::fs::create_dir_all(&data_dir).unwrap();
        std::fs::write(icons_dir.join("天策/青阳.png"), b"Ma").unwrap();
        std::fs::write(
            icons_dir.join("talent_icons.json"),
            r#"[
                {"id":"天策/青阳","name":"青阳","file":"天策/青阳.png"},
                {"id":"天策/破重围","name":"破重围","file":"天策/破重围.png"}
            ]"#,
        )
        .unwrap();

        let assets = load_talent_assets(&icons_dir, &data_dir);
        assert_eq!(
            assets.icons.get("天策/青阳").map(String::as_str),
            Some("data:image/png;base64,TWE=")
        );
        assert!(!assets.icons.contains_key("天策/破重围"));
        assert_eq!(assets.info, serde_json::json!({}), "说明缺失时返回空对象");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn normalize_talent_names_rejects_html_and_long_names() {
        // 手动校正名称会进攻略卡文本，入口必须拒绝 HTML/超长输入。
        assert!(normalize_talent_names(vec!["<svg/onload=alert(1)>".into()]).is_err());
        assert!(normalize_talent_names(vec!["\" onmouseover=alert(1)".into()]).is_err());
        assert!(normalize_talent_names(vec!["奇".repeat(25)]).is_err());
        assert!(normalize_talent_names(vec![" 破重围 ".into()]).is_ok());
        assert!(normalize_talent_names(vec!["偃守孤旌".into()]).is_ok());
    }
}
