use crate::buff_rules::BuffRulesFile;
use crate::buff_tracker::{AlertKind, EnemyStatusSnapshot, VoiceAlert};
use crate::config::{BuffMonitorConfig, Config, SlotRect};
use crate::data_update::{
    self, DataSource, DataUpdateCheck, DataUpdateProgress, LocalDataManifest, RemoteDataManifest,
    VersionInfo,
};
use crate::model::{GuideCard, TalentHit};
use crate::monitor::{BuffMonitorRuntime, MatchTemplateBank};
use crate::recognizer::SlotMatch;
use crate::voice::VoiceClipBank;
use crate::{capture, classify, guide, icons, push, recognizer, talent_ocr};
use serde::Serialize;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, RwLock};
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_global_shortcut::GlobalShortcutExt;

/// 将最近一次识别的诊断 JSON（以及全未命中或开启 `JJC_DEBUG_SHOTS=1` 时的原始截图）
/// 落盘到配置目录的 `debug/` 下，便于离线排查偏移/缩放/误判问题；失败仅记日志不阻断主流程。
fn write_debug_snapshot(
    tag: &str,
    payload: &serde_json::Value,
    shot: Option<&image::RgbaImage>,
    save_image: bool,
) {
    let Some(dir) = Config::path().parent().map(|p| p.join("debug")) else {
        return;
    };
    if std::fs::create_dir_all(&dir).is_err() {
        return;
    }
    if let Ok(pretty) = serde_json::to_string_pretty(payload) {
        let _ = std::fs::write(dir.join(format!("last_{tag}.json")), pretty);
    }
    let force_img = std::env::var("JJC_DEBUG_SHOTS")
        .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
        .unwrap_or(false);
    if save_image || force_img {
        if let Some(img) = shot {
            let _ = img.save(dir.join(format!("last_{tag}.png")));
        }
    }
}

/// 奇穴图标模板匹配回退：优先精确分辨率档案，其次按 1920x1080 标定坐标等比映射。
fn fallback_talent_slots(
    cfg: &Config,
    profile_key: &str,
) -> Vec<SlotRect> {
    if let Some(rects) = cfg
        .talent_profiles
        .get(profile_key)
        .filter(|r| !r.is_empty() && r.iter().all(SlotRect::valid))
    {
        return rects.clone();
    }
    // 归一化矩形本身相对整屏 0..1，直接复用 1920x1080 参考比例即可适配 2K/4K/窗口分辨率。
    crate::config::default_talent_profiles()
        .remove("1920x1080")
        .unwrap_or_default()
}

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

    /// 手动选择器更新某个心法的奇穴：允许空名单（等价于清空该心法奇穴），
    /// 去重保序，且不消费无关的 pending 扫描结果。
    pub fn set_class_talents(
        &mut self,
        class: &str,
        talents: Vec<String>,
        unknown_slots: usize,
    ) -> Result<Vec<TalentHit>, String> {
        let trimmed: Vec<String> = talents
            .into_iter()
            .map(|name| name.trim().to_string())
            .filter(|name| !name.is_empty())
            .collect();
        if trimmed.is_empty() {
            self.assigned.retain(|h| h.class != class);
            return Ok(self.assigned.clone());
        }
        let validated = normalize_talent_names(trimmed)?;
        let mut seen = std::collections::HashSet::new();
        let deduped: Vec<String> = validated
            .into_iter()
            .filter(|name| seen.insert(name.clone()))
            .collect();
        self.assigned.retain(|h| h.class != class);
        self.assigned.push(TalentHit {
            class: class.into(),
            talents: deduped,
            unknown_slots,
        });
        Ok(self.assigned.clone())
    }

    /// 切换敌方心法时保留仍在新阵容中的已选奇穴，自动清理已移出阵容的心法旧奇穴，
    /// 同时清空未归属的 pending 扫描，避免脏数据串台。
    pub fn retain_enemies(&mut self, enemies: &[String]) -> Vec<TalentHit> {
        self.pending = None;
        self.assigned
            .retain(|h| h.class != "未知" && enemies.iter().any(|e| e == &h.class));
        self.assigned.clone()
    }

    pub fn assigned_map(&self) -> HashMap<String, Vec<String>> {
        self.assigned
            .iter()
            .map(|h| (h.class.clone(), h.talents.clone()))
            .collect()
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

/// 运行时攻略数据快照：统一持有当前生效目录、数据来源、manifest 与预加载的 GuideEngine，
/// 热更新完成后原子替换，保证所有命令立即可见新数据且无需重启。
pub struct DataRuntime {
    pub data_dir: PathBuf,
    pub icons_dir: PathBuf,
    pub talent_icons_dir: PathBuf,
    pub data_source: DataSource,
    pub manifest: Option<LocalDataManifest>,
    pub guide: Arc<guide::GuideEngine>,
}

impl DataRuntime {
    pub fn new(
        data_dir: PathBuf,
        data_source: DataSource,
        manifest: Option<LocalDataManifest>,
    ) -> Self {
        let icons_dir = data_dir.join("icons");
        let talent_icons_dir = data_dir.join("talent_icons");
        let guide = match guide::GuideEngine::try_load(&data_dir) {
            Ok(engine) => Arc::new(engine),
            Err(err) => {
                eprintln!(
                    "[jjc-guide] 警告：预加载攻略引擎失败（{}），降级为空引擎：{err}",
                    data_dir.display()
                );
                Arc::new(guide::GuideEngine {
                    combos: HashMap::new(),
                    classes: HashMap::new(),
                    matchups: Vec::new(),
                    generic: crate::model::GenericGuide::default(),
                    talents: HashMap::new(),
                })
            }
        };
        Self {
            data_dir,
            icons_dir,
            talent_icons_dir,
            data_source,
            manifest,
            guide,
        }
    }
}

pub struct AppState {
    pub config: Mutex<Config>,
    pub runtime: RwLock<DataRuntime>,
    pub last: Mutex<Option<LastAnalysis>>,
    pub talent: Mutex<TalentState>,
    /// 最近一次识别/手动纠错生成的攻略卡，供热键推送使用。
    pub last_card: Mutex<Option<GuideCard>>,
    /// 推送 in-flight 守卫：按钮与热键并发触发时只放行一个，防双发。
    pub pushing: std::sync::atomic::AtomicBool,
    /// 攻略热更新 in-flight 守卫，防并发下载覆盖 staging。
    pub data_updating: std::sync::atomic::AtomicBool,
    /// JJC 敌方 Buff 实时识别与语音播报后台运行时。
    pub buff_monitor: Mutex<Option<BuffMonitorRuntime>>,
    /// 框选校准窗口使用的当前截屏快照。
    pub calibration_frame: Mutex<Option<CalibrationFrame>>,
}

impl AppState {
    pub fn data_dir(&self) -> String {
        self.runtime
            .read()
            .unwrap()
            .data_dir
            .to_string_lossy()
            .into_owned()
    }

    pub fn icons_dir(&self) -> String {
        self.runtime
            .read()
            .unwrap()
            .icons_dir
            .to_string_lossy()
            .into_owned()
    }

    pub fn talent_icons_dir(&self) -> String {
        self.runtime
            .read()
            .unwrap()
            .talent_icons_dir
            .to_string_lossy()
            .into_owned()
    }

    pub fn guide(&self) -> Arc<guide::GuideEngine> {
        self.runtime.read().unwrap().guide.clone()
    }

    pub fn version_info(&self, app_version: &str) -> VersionInfo {
        let rt = self.runtime.read().unwrap();
        let (data_version, published_at) = match &rt.manifest {
            Some(m) => (m.data_version.clone(), m.published_at.clone()),
            None => (String::new(), String::new()),
        };
        VersionInfo {
            app_version: app_version.to_string(),
            data_version,
            data_source: rt.data_source,
            published_at,
        }
    }

    pub fn reload_runtime(
        &self,
        new_data_dir: PathBuf,
        source: DataSource,
        engine: guide::GuideEngine,
        manifest: LocalDataManifest,
    ) {
        let mut rt = self.runtime.write().unwrap();
        rt.icons_dir = new_data_dir.join("icons");
        rt.talent_icons_dir = new_data_dir.join("talent_icons");
        rt.data_dir = new_data_dir;
        rt.data_source = source;
        rt.manifest = Some(manifest);
        rt.guide = Arc::new(engine);
    }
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
    let frame = capture::capture_game_or_screen()?;
    let shot = frame.image;
    let capture_source = frame.source;
    let icons_dir = state.icons_dir();
    let color_lib = icons::ColorIconLibrary::load(&icons_dir);

    let profile_key = format!("{}x{}", shot.width(), shot.height());
    // 优先用 Windows OCR 锚定「敌方队伍」+ 彩色圆形掩码多尺度 NCC；
    // OCR 不可用或未找到锚点时依次回退到手动槽位 / 精确分辨率档案（放宽容错）/ 任意分辨率等比映射。
    let lineup = recognizer::recognize_enemy_lineup(
        &shot,
        &color_lib,
        &cfg.enemy_slots,
        &cfg.slot_profiles,
        0.58,
    );

    let mut enemies = Vec::with_capacity(3);
    let mut confidences = Vec::with_capacity(3);
    let mut slots = Vec::with_capacity(3);
    let mut best_score: Option<f32> = None;
    for m in &lineup.slots {
        let matched = m.name.is_some();
        let score = if matched { m.score } else { 0.0 };
        if matched {
            best_score = Some(best_score.map_or(score, |b| b.max(score)));
        }
        let name = m.name.clone().unwrap_or_else(|| "未知".to_string());
        slots.push(serde_json::json!({
            "name": name.clone(),
            "score": score,
            "matched": matched,
        }));
        enemies.push(name);
        confidences.push(score);
    }
    while enemies.len() < 3 {
        enemies.push("未知".to_string());
        confidences.push(0.0);
        slots.push(serde_json::json!({"name": "未知", "score": 0.0, "matched": false}));
    }
    let any_matched = enemies.iter().any(|e| e != "未知");
    let confidence = best_score;

    let engine = state.guide();
    // 保守分类：3 个敌方心法全部已知且阵容结构明确时才命中成套攻略；
    // 其余情况回退到「未知」，由 build 走通用拼装。
    let enemy_type = classify::classify_enemy_type(&own, &enemies).unwrap_or("未知");
    let card = engine.build(&own, &enemies, enemy_type);
    // 阵容识别即重置奇穴归属（spec §3 状态设计）。
    *state.last.lock().unwrap() = Some(LastAnalysis {
        own: own.clone(),
        enemies: enemies.clone(),
        enemy_type: enemy_type.to_string(),
    });
    state.talent.lock().unwrap().reset();
    // 空识别（含三槽全部未命中）不缓存并清空旧卡：屏显与推送保持一致，
    // 且不把全【暂缺】或上一局的战报发进真实群。
    if any_matched {
        *state.last_card.lock().unwrap() = Some(card.clone());
    } else {
        *state.last_card.lock().unwrap() = None;
    }
    app.emit("analysis-result", &card).map_err(|e| e.to_string())?;
    let ms = t0.elapsed().as_millis();
    let debug_payload = serde_json::json!({
        "timestamp": chrono::Local::now().to_rfc3339(),
        "ms": ms,
        "capture_source": capture_source,
        "shot_size": [shot.width(), shot.height()],
        "method": lineup.method,
        "anchor_rect": lineup.anchor_rect,
        "estimated_scale": lineup.estimated_scale,
        "enemies": enemies,
        "slots_detail": lineup.slots,
    });
    write_debug_snapshot("lineup", &debug_payload, Some(&shot), !any_matched);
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
            "slots_configured": true,
            "recognition_skipped": false,
            "recognition_method": lineup.method,
            "capture_source": capture_source,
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
    // 切换某个敌方槽位心法时，保留仍在新阵容中的心法奇穴，自动清理被替换掉的心法旧奇穴。
    *state.last.lock().unwrap() = Some(LastAnalysis {
        own: own.clone(),
        enemies: enemies.clone(),
        enemy_type: enemy_type.to_string(),
    });
    let hits = state.talent.lock().unwrap().retain_enemies(&enemies);
    let engine = state.guide();
    let card = engine.build_with_talents(&own, &enemies, enemy_type, &hits);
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
    /// 从面板「内功心法 / 门派」自动识别出的心法（OCR 成功时有值，辅助推荐归属）。
    pub detected_class: Option<String>,
    /// 实际采用的识别链路：`"windows-ocr"` | `"icon-template"`。
    pub method: String,
}

/// 热键 B：识别游戏内奇穴面板。
/// 优先使用 Windows 原生 OCR（全 25 心法、全分辨率、抗拖动），不可用或无命中时平滑回退到图标模板匹配。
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
    let frame = capture::capture_game_or_screen()?;
    let shot = frame.image;
    let capture_source = frame.source;
    let profile_key = format!("{}x{}", shot.width(), shot.height());

    // 1. 优先 Windows 原生 OCR（支持 25 心法、任意分辨率与拖动后的面板位置）
    let data_dir = state.data_dir();
    let talent_icons_dir = state.talent_icons_dir();
    let ocr_attempt = talent_ocr::recognize_talents_ocr(&shot, Path::new(&data_dir));
    let (found, detected_class, method, ocr_diag) = match ocr_attempt {
        Ok(res) if res.slots.iter().any(|m| m.name.is_some()) => {
            let diag = serde_json::json!({
                "panel_center_x": res.panel_center_x,
                "header_y": res.header_y,
                "estimated_scale": res.estimated_scale,
                "raw_header_lines": res.raw_header_lines,
                "raw_talent_tokens": res.raw_talent_tokens,
            });
            (res.slots, res.detected_class, res.method, diag)
        }
        other => {
            let ocr_err = match &other {
                Ok(_) => "OCR 未在面板文本行识别到有效奇穴词".to_string(),
                Err(e) => e.clone(),
            };
            // 2. 回退到图标模板匹配（支持任意分辨率等比映射）
            let fallback_rects = fallback_talent_slots(&cfg, &profile_key);
            if let Ok(lib) =
                icons::IconLibrary::try_load(&talent_icons_dir, "talent_icons.json")
            {
                let tpl_found = if !fallback_rects.is_empty() {
                    recognizer::recognize_slots(&shot, &lib, &fallback_rects, 0.6)
                } else {
                    Vec::new()
                };
                if tpl_found.iter().any(|m| m.name.is_some()) {
                    let diag = serde_json::json!({
                        "ocr_fallback_reason": ocr_err,
                        "profile_key": profile_key,
                    });
                    (tpl_found, None, "icon-template".to_string(), diag)
                } else {
                    let debug_payload = serde_json::json!({
                        "timestamp": chrono::Local::now().to_rfc3339(),
                        "ms": t0.elapsed().as_millis(),
                        "capture_source": capture_source,
                        "shot_size": [shot.width(), shot.height()],
                        "ocr_error": ocr_err,
                        "template_hits": 0,
                    });
                    write_debug_snapshot("talent", &debug_payload, Some(&shot), true);
                    return Err(ocr_err);
                }
            } else {
                let debug_payload = serde_json::json!({
                    "timestamp": chrono::Local::now().to_rfc3339(),
                    "ms": t0.elapsed().as_millis(),
                    "capture_source": capture_source,
                    "shot_size": [shot.width(), shot.height()],
                    "ocr_error": ocr_err,
                });
                write_debug_snapshot("talent", &debug_payload, Some(&shot), true);
                return Err(ocr_err);
            }
        }
    };

    let any_matched = found.iter().any(|m| m.name.is_some());
    let slots: Vec<serde_json::Value> = found
        .iter()
        .map(|m| {
            serde_json::json!({ "name": m.name, "score": m.score, "matched": m.name.is_some() })
        })
        .collect();
    let assigned = {
        let mut ts = state.talent.lock().unwrap();
        if !ts.record_scan(seq, found) {
            return Err(format!("扫描结果已过期（seq {seq}），请重新按奇穴识别热键"));
        }
        ts.assigned_classes()
    };
    let ms = t0.elapsed().as_millis();
    let debug_payload = serde_json::json!({
        "timestamp": chrono::Local::now().to_rfc3339(),
        "ms": ms,
        "capture_source": capture_source,
        "shot_size": [shot.width(), shot.height()],
        "method": method,
        "detected_class": detected_class,
        "diag": ocr_diag,
        "slots": slots,
    });
    write_debug_snapshot("talent", &debug_payload, Some(&shot), !any_matched);
    app.emit(
        "talent-metrics",
        serde_json::json!({
            "seq": seq,
            "ms": ms,
            "slots": slots,
            "slot_profile": profile_key,
            "method": method,
            "detected_class": detected_class,
            "capture_source": capture_source,
        }),
    )
    .ok();
    Ok(TalentScanResult {
        seq,
        slots,
        assigned,
        detected_class,
        method,
    })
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
    let engine = state.guide();
    let card = engine.build_with_talents(&last.own, &last.enemies, &last.enemy_type, &hits);
    // 同步刷新 last_card，使 NapCat 推送包含已归属的奇穴应对要点。
    *state.last_card.lock().unwrap() = Some(card.clone());
    Ok(card)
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
    let engine = state.guide();
    let card = engine.build_with_talents(&last.own, &last.enemies, &last.enemy_type, &hits);
    // 同步刷新 last_card，使 NapCat 推送包含已归属的奇穴应对要点。
    *state.last_card.lock().unwrap() = Some(card.clone());
    Ok(card)
}

/// 手动奇穴选择器可选项（来自当前生效 DataRuntime 的 talent-info.json 与 talents.json）。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClassTalentOption {
    pub name: String,
    /// 奇穴重数（1..=9）；仅当 talent-info.json 收录了该心法重数时有值。
    pub slot: Option<u8>,
    /// 是否存在对应的攻略应对条目（心法桶或综合桶）。
    pub has_guide: bool,
    /// 对应的攻略应对条数。
    pub guide_count: usize,
    /// 官方奇穴描述（来自 talent-info.json），无则为空串。
    pub description: String,
    /// 官方描述来源（来自 talent-info.json），无则为空串。
    pub source: String,
}

/// 从生效数据目录与已加载的 GuideEngine 组装某心法的全部可选奇穴列表：
/// 1. 优先保留 talent-info.json 中的权威 1~9 重奇穴（含官方描述与重数顺序）；
/// 2. 补充 talents.json 中该心法桶内其余合法奇穴名（按攻略条数降序排列），
///    保证全 25 心法均可手动选择，且热更新后立即可见最新数据。
pub fn collect_class_talents(
    engine: &guide::GuideEngine,
    data_dir: &Path,
    class_name: &str,
) -> Vec<ClassTalentOption> {
    let class_name = class_name.trim();
    if class_name.is_empty() || class_name == "未知" {
        return Vec::new();
    }

    let mut slotted: Vec<ClassTalentOption> = Vec::new();
    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();

    // 1. 权威重数与官方描述：data/talent-info.json
    let info_path = data_dir.join("talent-info.json");
    if let Ok(raw) = std::fs::read_to_string(&info_path) {
        if let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw) {
            if let Some(slots) = val
                .get("classes")
                .and_then(|c| c.get(class_name))
                .and_then(|cls| cls.get("slots"))
                .and_then(|s| s.as_array())
            {
                for (idx, slot_obj) in slots.iter().enumerate() {
                    let slot_num = slot_obj
                        .get("slot")
                        .and_then(|v| v.as_u64())
                        .and_then(|n| u8::try_from(n).ok())
                        .or_else(|| u8::try_from(idx + 1).ok());
                    if let Some(talents) = slot_obj.get("talents").and_then(|v| v.as_array()) {
                        for t in talents {
                            let Some(name) =
                                t.get("name").and_then(|v| v.as_str()).map(str::trim)
                            else {
                                continue;
                            };
                            if !is_valid_talent_name(name) || !seen.insert(name.to_string()) {
                                continue;
                            }
                            let pts = engine.talent_points(class_name, name);
                            slotted.push(ClassTalentOption {
                                name: name.to_string(),
                                slot: slot_num,
                                has_guide: !pts.is_empty(),
                                guide_count: pts.len(),
                                description: t
                                    .get("description")
                                    .and_then(|v| v.as_str())
                                    .unwrap_or("")
                                    .trim()
                                    .to_string(),
                                source: t
                                    .get("source")
                                    .and_then(|v| v.as_str())
                                    .unwrap_or("")
                                    .trim()
                                    .to_string(),
                            });
                        }
                    }
                }
            }
        }
    }
    slotted.sort_by_key(|item| item.slot.unwrap_or(u8::MAX));

    // 2. 补充该心法在 talents.json 中其余有应对条目的奇穴
    let mut extra: Vec<ClassTalentOption> = Vec::new();
    if let Some(guide) = engine.talents.get(class_name) {
        for entry in &guide.talents {
            let name = entry.name.trim();
            if !is_valid_talent_name(name) || !seen.insert(name.to_string()) {
                continue;
            }
            let pts = engine.talent_points(class_name, name);
            extra.push(ClassTalentOption {
                name: name.to_string(),
                slot: None,
                has_guide: !pts.is_empty(),
                guide_count: pts.len(),
                description: String::new(),
                source: String::new(),
            });
        }
    }
    extra.sort_by(|a, b| {
        b.guide_count
            .cmp(&a.guide_count)
            .then_with(|| a.name.cmp(&b.name))
    });

    slotted.extend(extra);
    slotted
}

/// 查询某心法的全部可选奇穴列表（从 AppState 的 DataRuntime 读取，天然支持数据热更新）。
#[tauri::command]
pub fn get_class_talents(
    state: State<'_, AppState>,
    class_name: String,
) -> Vec<ClassTalentOption> {
    let engine = state.guide();
    let data_dir = PathBuf::from(state.data_dir());
    collect_class_talents(&engine, &data_dir, &class_name)
}

/// 查询当前已选/已归属的敌方奇穴映射（className -> talents）。
#[tauri::command]
pub fn get_assigned_talents(state: State<'_, AppState>) -> HashMap<String, Vec<String>> {
    state.talent.lock().unwrap().assigned_map()
}

/// 手动选择/修正/清空某个敌方心法的奇穴，即时重建攻略卡并同步更新 NapCat 推送缓存。
#[tauri::command]
pub fn set_class_talents(
    state: State<'_, AppState>,
    class_name: String,
    talents: Vec<String>,
) -> Result<GuideCard, String> {
    let last = state
        .last
        .lock()
        .unwrap()
        .clone()
        .ok_or("请先识别或选择敌方阵容")?;
    if class_name == "未知" || !last.enemies.contains(&class_name) {
        return Err(format!("「{class_name}」不在本局敌方阵容中"));
    }
    let hits = state
        .talent
        .lock()
        .unwrap()
        .set_class_talents(&class_name, talents, 0)?;
    let engine = state.guide();
    let card = engine.build_with_talents(&last.own, &last.enemies, &last.enemy_type, &hits);
    *state.last_card.lock().unwrap() = Some(card.clone());
    Ok(card)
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
    let talent_icons_dir = state.talent_icons_dir();
    let data_dir = state.data_dir();
    load_talent_assets(
        std::path::Path::new(&talent_icons_dir),
        std::path::Path::new(&data_dir),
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
    let data_dir = state.data_dir();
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

/// 返回前端展示所需的动态攻略数据（quickref / skill-info / combos / classes），
/// 热更新后重新拉取即可立即刷新下拉菜单、快速应对卡与技能悬浮提示。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FrontendData {
    pub quickref: serde_json::Value,
    pub skill_info: serde_json::Value,
    pub combos: Vec<String>,
    pub classes: Vec<String>,
}

fn read_json_value_or_empty(path: &Path) -> serde_json::Value {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_else(|| serde_json::json!({}))
}

#[tauri::command]
pub fn get_frontend_data(state: State<'_, AppState>) -> FrontendData {
    let data_dir = PathBuf::from(state.data_dir());
    let quickref = read_json_value_or_empty(&data_dir.join("quickref.json"));
    let skill_info = read_json_value_or_empty(&data_dir.join("skill-info.json"));
    let combos_val = read_json_value_or_empty(&data_dir.join("combos.json"));
    let classes_val = read_json_value_or_empty(&data_dir.join("classes.json"));
    let combos = combos_val
        .as_object()
        .map(|m| m.keys().cloned().collect())
        .unwrap_or_default();
    let classes = classes_val
        .as_object()
        .map(|m| m.keys().cloned().collect())
        .unwrap_or_default();
    FrontendData {
        quickref,
        skill_info,
        combos,
        classes,
    }
}

/// 返回当前程序版本与生效攻略数据包版本/来源。
#[tauri::command]
pub fn get_version_info(state: State<'_, AppState>, app: AppHandle) -> VersionInfo {
    let app_version = app.package_info().version.to_string();
    state.version_info(&app_version)
}

/// 检查远端攻略数据包更新。
#[tauri::command]
pub async fn check_data_update(
    state: State<'_, AppState>,
    app: AppHandle,
) -> Result<DataUpdateCheck, String> {
    let app_version = app.package_info().version.to_string();
    let info = state.version_info(&app_version);
    let url = data_update::manifest_url();
    let remote = data_update::fetch_remote_manifest(&url).await?;
    Ok(data_update::evaluate_data_update(
        &info.app_version,
        &info.data_version,
        remote,
    ))
}

/// 下载、校验并热重载最新攻略数据包，无需重启应用。
#[tauri::command]
pub async fn download_and_apply_data_update(
    app: AppHandle,
    manifest: Option<RemoteDataManifest>,
) -> Result<VersionInfo, String> {
    let state = app.state::<AppState>();
    if state
        .data_updating
        .compare_exchange(
            false,
            true,
            std::sync::atomic::Ordering::SeqCst,
            std::sync::atomic::Ordering::SeqCst,
        )
        .is_err()
    {
        return Err("攻略数据正在更新中，请稍候".into());
    }
    let res = download_and_apply_data_update_inner(&app, manifest).await;
    app.state::<AppState>()
        .data_updating
        .store(false, std::sync::atomic::Ordering::SeqCst);
    res
}

async fn download_and_apply_data_update_inner(
    app: &AppHandle,
    manifest: Option<RemoteDataManifest>,
) -> Result<VersionInfo, String> {
    let app_version = app.package_info().version.to_string();
    let remote = match manifest {
        Some(m) => m,
        None => data_update::fetch_remote_manifest(&data_update::manifest_url()).await?,
    };

    if let Some(min_v) = remote
        .min_app_version
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())
    {
        if data_update::compare_versions(&app_version, min_v) == std::cmp::Ordering::Less {
            return Err(format!(
                "该攻略包需要程序版本 >= v{min_v}（当前 v{app_version}），请先升级程序"
            ));
        }
    }

    let app_data_dir = app
        .path()
        .app_data_dir()
        .map_err(|e| format!("无法获取应用数据目录：{e}"))?;
    let temp_dir = app_data_dir.join("data-update-tmp");
    let ts = chrono::Local::now().timestamp_millis();
    let temp_zip = temp_dir.join(format!("data-bundle-{}-{ts}.zip", std::process::id()));

    let app_for_progress = app.clone();
    data_update::download_bundle_to_temp(&remote.bundle_url, &temp_zip, remote.size, |downloaded, total| {
        let _ = app_for_progress.emit(
            "data-update-progress",
            DataUpdateProgress {
                stage: "downloading".into(),
                downloaded,
                total,
            },
        );
    })
    .await?;

    let _ = app.emit(
        "data-update-progress",
        DataUpdateProgress {
            stage: "applying".into(),
            downloaded: remote.size.unwrap_or(0),
            total: remote.size.unwrap_or(0),
        },
    );

    let sha256 = remote.sha256.clone();
    let app_data_clone = app_data_dir.clone();
    let (cache_dir, engine, local_manifest) = tauri::async_runtime::spawn_blocking(move || {
        data_update::apply_zip_to_cache(&temp_zip, &sha256, &app_data_clone)
    })
    .await
    .map_err(|e| format!("后台解压任务异常：{e}"))??;

    let state = app.state::<AppState>();
    state.reload_runtime(cache_dir, DataSource::Cache, engine, local_manifest);
    let info = state.version_info(&app_version);
    let _ = app.emit("data-updated", &info);
    Ok(info)
}

/// 最多支持的敌方监控人数（覆盖 3v3 与 5v5 JJC）。
pub const MAX_MONITOR_ENEMIES: usize = 5;

/// 前端 WebView2 WASAPI 语音播放载荷。
#[derive(Debug, Clone, Serialize)]
pub struct VoiceAudioPayload {
    pub wav_base64: String,
    pub text: String,
}

/// 框选校准窗口所需的全屏截图与当前配置快照。
#[derive(Debug, Clone, Serialize)]
pub struct CalibrationFrame {
    pub width: u32,
    pub height: u32,
    pub image_data_url: String,
    pub config: BuffMonitorConfig,
}

/// 实时 Buff 语音监控状态快照（供前端 HUD 渲染）。
#[derive(Debug, Clone, Serialize)]
pub struct BuffMonitorStatus {
    pub running: bool,
    pub snapshots: Vec<EnemyStatusSnapshot>,
    pub rules_loaded: usize,
    pub voice_clips: usize,
    pub templates_loaded: usize,
}

fn resolve_buff_icon_dirs(data_dir: &Path) -> Vec<PathBuf> {
    let mut dirs = vec![data_dir.join("buff_icons"), data_dir.join("skills")];
    if let Some(parent) = data_dir.parent() {
        dirs.push(parent.join("public").join("skills"));
    }
    dirs
}

fn load_buff_rules_from_data_dir(data_dir: &Path) -> Result<BuffRulesFile, String> {
    BuffRulesFile::load_from_path(&data_dir.join("buff-rules.json"))
}

fn current_enemy_classes(
    state: &AppState,
    override_enemies: Option<Vec<String>>,
    min_slots: usize,
) -> Vec<String> {
    let mut list = if let Some(raw) = override_enemies {
        raw.into_iter()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty() && s != "未知")
            .take(MAX_MONITOR_ENEMIES)
            .collect::<Vec<_>>()
    } else {
        state
            .last
            .lock()
            .unwrap()
            .as_ref()
            .map(|l| l.enemies.iter().take(MAX_MONITOR_ENEMIES).cloned().collect())
            .unwrap_or_default()
    };
    let target_len = list.len().max(min_slots).min(MAX_MONITOR_ENEMIES);
    while list.len() < target_len {
        list.push(String::new());
    }
    list
}

fn resolve_row_classes(
    cfg: &BuffMonitorConfig,
    lineup_enemies: &[String],
    slot_count: usize,
) -> Vec<String> {
    let target_len = slot_count
        .max(lineup_enemies.len())
        .min(MAX_MONITOR_ENEMIES);
    (0..target_len)
        .map(|i| {
            let manual = cfg
                .row_classes
                .get(i)
                .map(|s| s.trim())
                .filter(|s| !s.is_empty() && *s != "未知" && *s != "自动");
            if let Some(cls) = manual {
                return cls.to_string();
            }
            lineup_enemies
                .get(i)
                .map(|s| s.trim())
                .filter(|s| !s.is_empty() && *s != "未知")
                .unwrap_or("")
                .to_string()
        })
        .collect()
}

/// 启动 JJC 敌方 Buff 实时识别与语音播报后台循环（最多支持 5 人，按行精准过滤心法模板）。
#[tauri::command]
pub fn start_buff_monitor(
    state: State<'_, AppState>,
    app: AppHandle,
    enemies: Option<Vec<String>>,
) -> Result<BuffMonitorStatus, String> {
    let mut cfg = state.config.lock().unwrap().buff_monitor.clone();
    cfg.buff_row_starts.truncate(MAX_MONITOR_ENEMIES);
    cfg.mark_slots.truncate(MAX_MONITOR_ENEMIES);
    cfg.row_marks.truncate(MAX_MONITOR_ENEMIES);
    cfg.row_classes.truncate(MAX_MONITOR_ENEMIES);

    let data_dir = PathBuf::from(state.data_dir());
    let rules = Arc::new(load_buff_rules_from_data_dir(&data_dir)?);
    let rules_loaded = rules.classes.len();

    let clips_dir = data_dir.join("voice_clips");
    let clips = Arc::new(VoiceClipBank::load_dir(&clips_dir)?);
    let voice_clips = std::fs::read_dir(&clips_dir)
        .map(|rd| {
            rd.flatten()
                .filter(|e| e.path().extension().and_then(|s| s.to_str()) == Some("wav"))
                .count()
        })
        .unwrap_or(0);

    let lineup_enemies = current_enemy_classes(&state, enemies, 0);
    let enemy_classes = resolve_row_classes(&cfg, &lineup_enemies, cfg.buff_row_starts.len());
    // 模板候选池：仅加载「各行已指定心法 + 顶部敌方阵容已选心法」，杜绝跨门派误识别。
    let mut template_scope: Vec<String> = enemy_classes
        .iter()
        .chain(lineup_enemies.iter())
        .filter(|c| !c.trim().is_empty() && c.as_str() != "未知")
        .cloned()
        .collect();
    template_scope.sort();
    template_scope.dedup();

    let icon_dirs_owned = resolve_buff_icon_dirs(&data_dir);
    let icon_dir_refs: Vec<&Path> = icon_dirs_owned.iter().map(|p| p.as_path()).collect();
    let mark_dir = data_dir.join("mark_icons");
    let mark_dir_opt = mark_dir.is_dir().then_some(mark_dir.as_path());
    let bank = Arc::new(MatchTemplateBank::load_for_match(
        &rules,
        &template_scope,
        &icon_dir_refs,
        mark_dir_opt,
        24,
    ));
    let templates_loaded = bank.buff_templates.len();

    let assigned_talents = state.talent.lock().unwrap().assigned_map();
    let app_for_emit = app.clone();
    let app_for_voice = app.clone();
    let runtime = BuffMonitorRuntime::start(
        cfg,
        enemy_classes.clone(),
        rules,
        bank,
        clips,
        move |snaps| {
            let _ = app_for_emit.emit("buff-monitor-status", &snaps);
        },
        move |wav_bytes, text| {
            let payload = VoiceAudioPayload {
                wav_base64: base64_encode(&wav_bytes),
                text,
            };
            let _ = app_for_voice.emit("buff-voice-play", &payload);
        },
    );

    // 同步当前已识别/手动选择的敌方奇穴到状态机。
    for (slot, cls) in enemy_classes.iter().enumerate() {
        if let Some(talents) = assigned_talents.get(cls) {
            runtime.apply_talents(slot, talents.clone());
        }
    }

    let snapshots = runtime.snapshots();
    {
        let mut guard = state.buff_monitor.lock().unwrap();
        if let Some(prev) = guard.take() {
            prev.stop();
        }
        *guard = Some(runtime);
    }

    Ok(BuffMonitorStatus {
        running: true,
        snapshots,
        rules_loaded,
        voice_clips,
        templates_loaded,
    })
}

/// 停止实时 Buff 监控循环。
#[tauri::command]
pub fn stop_buff_monitor(state: State<'_, AppState>) -> Result<BuffMonitorStatus, String> {
    if let Some(prev) = state.buff_monitor.lock().unwrap().take() {
        prev.stop();
    }
    Ok(get_buff_monitor_status(state))
}

/// 手动为某个标点槽位（0..5）指定/清除心法（空串或「自动」表示跟随敌方阵容）。
/// 若当前监控正在运行，立即热重启应用新心法的模板与爆发/解控 CD。
#[tauri::command]
pub fn set_monitor_row_class(
    state: State<'_, AppState>,
    app: AppHandle,
    slot: usize,
    class_name: String,
    enemies: Option<Vec<String>>,
) -> Result<BuffMonitorStatus, String> {
    if slot >= MAX_MONITOR_ENEMIES {
        return Err(format!("槽位越界：{slot}"));
    }
    let cleaned = class_name.trim();
    let stored = if cleaned.is_empty() || cleaned == "自动" || cleaned == "未知" {
        String::new()
    } else {
        cleaned.to_string()
    };
    {
        let mut cfg = state.config.lock().unwrap();
        if cfg.buff_monitor.row_classes.len() <= slot {
            cfg.buff_monitor.row_classes.resize(slot + 1, String::new());
        }
        cfg.buff_monitor.row_classes[slot] = stored;
        cfg.buff_monitor.row_classes.truncate(MAX_MONITOR_ENEMIES);
        cfg.save();
    }
    let is_running = state.buff_monitor.lock().unwrap().is_some();
    if is_running {
        start_buff_monitor(state, app, enemies)
    } else {
        Ok(get_buff_monitor_status(state))
    }
}

/// 重置本局敌方 CD 与状态机（换局或手动清零）。
#[tauri::command]
pub fn reset_buff_monitor(
    state: State<'_, AppState>,
    enemies: Option<Vec<String>>,
) -> Result<BuffMonitorStatus, String> {
    let min_slots = state
        .config
        .lock()
        .unwrap()
        .buff_monitor
        .buff_row_starts
        .len();
    let enemy_classes = current_enemy_classes(&state, enemies, min_slots);
    if let Some(rt) = state.buff_monitor.lock().unwrap().as_ref() {
        rt.reset_match(&enemy_classes);
    }
    Ok(get_buff_monitor_status(state))
}

/// 查询当前实时监控运行状态与最新快照。
#[tauri::command]
pub fn get_buff_monitor_status(state: State<'_, AppState>) -> BuffMonitorStatus {
    let data_dir = PathBuf::from(state.data_dir());
    let rules_loaded = load_buff_rules_from_data_dir(&data_dir)
        .map(|r| r.classes.len())
        .unwrap_or(0);
    let clips_dir = data_dir.join("voice_clips");
    let voice_clips = std::fs::read_dir(&clips_dir)
        .map(|rd| {
            rd.flatten()
                .filter(|e| e.path().extension().and_then(|s| s.to_str()) == Some("wav"))
                .count()
        })
        .unwrap_or(0);

    let guard = state.buff_monitor.lock().unwrap();
    match guard.as_ref() {
        Some(rt) => BuffMonitorStatus {
            running: true,
            snapshots: rt.snapshots(),
            rules_loaded,
            voice_clips,
            templates_loaded: rt.templates_loaded(),
        },
        None => BuffMonitorStatus {
            running: false,
            snapshots: Vec::new(),
            rules_loaded,
            voice_clips,
            templates_loaded: 0,
        },
    }
}

/// 合成一条试听语音 WAV（返回 base64 给前端 WebView2 WASAPI 播放，彻底规避 Windows MME PlaySoundW 失败）。
#[tauri::command]
pub async fn test_voice_alert(
    state: State<'_, AppState>,
    target: String,
    kind: String,
) -> Result<VoiceAudioPayload, String> {
    let data_dir = PathBuf::from(state.data_dir());
    let alert_kind = match kind.as_str() {
        "catchable" | "可以抓死" => AlertKind::Catchable,
        _ => AlertKind::Burst,
    };
    let alert = VoiceAlert {
        slot: 0,
        target_label: if target.trim().is_empty() {
            "白云".into()
        } else {
            target.trim().to_string()
        },
        kind: alert_kind,
        timestamp_ms: 0,
    };
    let text = alert.full_text();
    let wav = tauri::async_runtime::spawn_blocking(move || {
        let bank = VoiceClipBank::load_dir(&data_dir.join("voice_clips"))?;
        bank.synthesize_alert(&alert)
    })
    .await
    .map_err(|e| format!("语音合成线程异常：{e}"))??;
    Ok(VoiceAudioPayload {
        wav_base64: base64_encode(&wav),
        text,
    })
}

/// 截取当前游戏画面并弹出全屏 1:1 框选校准窗口。
#[tauri::command]
pub async fn open_buff_calibration(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<(), String> {
    let monitor_cfg = state.config.lock().unwrap().buff_monitor.clone();
    let frame = tauri::async_runtime::spawn_blocking(move || -> Result<CalibrationFrame, String> {
        let captured = capture::capture_game_or_screen()?;
        let (width, height) = (captured.image.width(), captured.image.height());
        let mut png_bytes = Vec::new();
        {
            let mut cursor = std::io::Cursor::new(&mut png_bytes);
            captured
                .image
                .write_to(&mut cursor, image::ImageFormat::Png)
                .map_err(|e| format!("编码校准截图失败：{e}"))?;
        }
        Ok(CalibrationFrame {
            width,
            height,
            image_data_url: format!("data:image/png;base64,{}", base64_encode(&png_bytes)),
            config: monitor_cfg,
        })
    })
    .await
    .map_err(|e| format!("截屏线程异常：{e}"))??;

    *state.calibration_frame.lock().unwrap() = Some(frame);

    if let Some(existing) = app.get_webview_window("calibration") {
        let _ = existing.close();
    }

    tauri::WebviewWindowBuilder::new(
        &app,
        "calibration",
        tauri::WebviewUrl::App("index.html?mode=calibration".into()),
    )
    .title("JJC Buff 框选校准")
    .fullscreen(true)
    .decorations(false)
    .always_on_top(true)
    .skip_taskbar(true)
    .build()
    .map_err(|e| format!("创建框选校准窗口失败：{e}"))?;

    Ok(())
}

/// 供框选校准窗口拉取刚截取的游戏画面与当前配置。
#[tauri::command]
pub fn get_calibration_frame(state: State<'_, AppState>) -> Result<CalibrationFrame, String> {
    state
        .calibration_frame
        .lock()
        .unwrap()
        .clone()
        .ok_or_else(|| "暂无可用校准截图，请重新点击「框选校准」".to_string())
}

/// 保存框选结果（最多 5 人，每行只需 Buff 首格 + 绑定标记名），通知主悬浮窗刷新并关闭校准窗口。
#[tauri::command]
pub fn finish_buff_calibration(
    app: AppHandle,
    state: State<'_, AppState>,
    buff_row_starts: Vec<SlotRect>,
    row_marks: Option<Vec<String>>,
    mark_slots: Option<Vec<SlotRect>>,
) -> Result<BuffMonitorConfig, String> {
    let mut next_monitor_cfg = {
        let mut cfg = state.config.lock().unwrap();
        cfg.buff_monitor.buff_row_starts = buff_row_starts
            .into_iter()
            .take(MAX_MONITOR_ENEMIES)
            .collect();
        if let Some(marks) = row_marks {
            cfg.buff_monitor.row_marks = marks
                .into_iter()
                .take(MAX_MONITOR_ENEMIES)
                .collect();
        }
        if let Some(slots) = mark_slots {
            cfg.buff_monitor.mark_slots = slots
                .into_iter()
                .take(MAX_MONITOR_ENEMIES)
                .collect();
        } else {
            cfg.buff_monitor.mark_slots.clear();
        }
        cfg.save();
        cfg.buff_monitor.clone()
    };
    next_monitor_cfg.buff_row_starts.truncate(MAX_MONITOR_ENEMIES);
    next_monitor_cfg.row_marks.truncate(MAX_MONITOR_ENEMIES);
    next_monitor_cfg.mark_slots.truncate(MAX_MONITOR_ENEMIES);

    *state.calibration_frame.lock().unwrap() = None;
    let _ = app.emit("buff-calibration-saved", &next_monitor_cfg);
    if let Some(win) = app.get_webview_window("calibration") {
        let _ = win.close();
    }
    Ok(next_monitor_cfg)
}

/// 取消框选并关闭校准窗口。
#[tauri::command]
pub fn cancel_buff_calibration(app: AppHandle, state: State<'_, AppState>) {
    *state.calibration_frame.lock().unwrap() = None;
    if let Some(win) = app.get_webview_window("calibration") {
        let _ = win.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_state_hot_reloads_runtime_and_guide_engine() {
        let dir1 = std::env::temp_dir().join(format!("jjc-hot-reload-1-{}", std::process::id()));
        let dir2 = std::env::temp_dir().join(format!("jjc-hot-reload-2-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir1);
        let _ = std::fs::remove_dir_all(&dir2);
        std::fs::create_dir_all(&dir1).unwrap();
        std::fs::create_dir_all(&dir2).unwrap();

        let state = AppState {
            config: Mutex::new(Config::default()),
            runtime: RwLock::new(DataRuntime {
                data_dir: dir1.clone(),
                icons_dir: dir1.join("icons"),
                talent_icons_dir: dir1.join("talent_icons"),
                data_source: DataSource::Bundled,
                manifest: Some(LocalDataManifest {
                    data_version: "2026.12.12.1".into(),
                    published_at: "2026-12-12T20:00:00+08:00".into(),
                }),
                guide: Arc::new(guide::GuideEngine {
                    combos: HashMap::new(),
                    classes: HashMap::new(),
                    matchups: Vec::new(),
                    generic: crate::model::GenericGuide::default(),
                    talents: HashMap::new(),
                }),
            }),
            last: Mutex::new(None),
            talent: Mutex::new(TalentState::default()),
            last_card: Mutex::new(None),
            pushing: std::sync::atomic::AtomicBool::new(false),
            data_updating: std::sync::atomic::AtomicBool::new(false),
            buff_monitor: Mutex::new(None),
            calibration_frame: Mutex::new(None),
        };

        assert_eq!(state.version_info("0.1.0").data_version, "2026.12.12.1");
        assert_eq!(state.version_info("0.1.0").data_source, DataSource::Bundled);
        assert!(state.guide().combos.is_empty());

        let mut new_combos = HashMap::new();
        new_combos.insert(
            "热重载组合".to_string(),
            crate::model::ComboGuide {
                key: "热重载组合".into(),
                name: "热重载组合".into(),
                sections: vec![],
            },
        );
        let new_engine = guide::GuideEngine {
            combos: new_combos,
            classes: HashMap::new(),
            matchups: Vec::new(),
            generic: crate::model::GenericGuide::default(),
            talents: HashMap::new(),
        };
        state.reload_runtime(
            dir2.clone(),
            DataSource::Cache,
            new_engine,
            LocalDataManifest {
                data_version: "2026.12.13.1".into(),
                published_at: "2026-12-13T10:00:00+08:00".into(),
            },
        );

        let info = state.version_info("0.1.0");
        assert_eq!(info.data_version, "2026.12.13.1");
        assert_eq!(info.data_source, DataSource::Cache);
        assert_eq!(state.data_dir(), dir2.to_string_lossy());
        assert!(state.guide().combos.contains_key("热重载组合"));

        let _ = std::fs::remove_dir_all(&dir1);
        let _ = std::fs::remove_dir_all(&dir2);
    }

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

    #[test]
    fn set_class_talents_replaces_dedupes_clears_and_keeps_pending() {
        let mut ts = TalentState::default();
        ts.record_scan(1, vec![slot(Some("青阳"))]);

        // 手动选择去重保序，且不消费无关 pending
        let hits = ts
            .set_class_talents(
                "天策",
                vec![" 青阳 ".into(), "破重围".into(), "青阳".into(), "".into()],
                0,
            )
            .unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].class, "天策");
        assert_eq!(hits[0].talents, vec!["青阳".to_string(), "破重围".to_string()]);
        assert_eq!(hits[0].unknown_slots, 0);
        assert!(ts.pending().is_some(), "手动选奇穴不应误消费未归属的扫描结果");

        // 增删其他心法互不影响
        ts.set_class_talents("藏剑", vec!["探梅".into()], 0).unwrap();
        let map = ts.assigned_map();
        assert_eq!(map.get("天策"), Some(&vec!["青阳".to_string(), "破重围".to_string()]));
        assert_eq!(map.get("藏剑"), Some(&vec!["探梅".to_string()]));

        // 空列表清空该心法，保留其他心法
        let hits = ts.set_class_talents("天策", vec![], 0).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].class, "藏剑");
        assert!(!ts.assigned_map().contains_key("天策"));

        // 非法奇穴名被拒绝，原有归属不受影响
        assert!(ts
            .set_class_talents("藏剑", vec!["<script>".into()], 0)
            .is_err());
        assert_eq!(
            ts.assigned_map().get("藏剑"),
            Some(&vec!["探梅".to_string()])
        );
    }

    #[test]
    fn retain_enemies_prunes_removed_classes_and_clears_pending() {
        let mut ts = TalentState::default();
        ts.record_scan(1, vec![slot(Some("青阳"))]);
        ts.set_class_talents("天策", vec!["青阳".into()], 0).unwrap();
        ts.set_class_talents("藏剑", vec!["探梅".into()], 0).unwrap();
        ts.set_class_talents("奶花", vec!["金针".into()], 0).unwrap();

        // 切换 2 号位「藏剑 -> 冰心」：清理藏剑旧奇穴，保留天策与奶花
        let hits = ts.retain_enemies(&["天策".into(), "冰心".into(), "奶花".into()]);
        assert!(ts.pending().is_none(), "切换阵容应清空未归属的 pending 扫描");
        assert_eq!(hits.len(), 2);
        let map = ts.assigned_map();
        assert!(map.contains_key("天策"));
        assert!(map.contains_key("奶花"));
        assert!(!map.contains_key("藏剑"));
    }

    #[test]
    fn collect_class_talents_merges_info_slots_and_guide_entries() {
        let root = temp_dir("class-talents");
        std::fs::write(
            root.join("talent-info.json"),
            r#"{
              "version": 1,
              "classes": {
                "天策": {
                  "slots": [
                    {
                      "slot": 2,
                      "talents": [
                        {"name": "青阳", "description": "青阳官方说明", "source": "https://example.com/q"}
                      ]
                    },
                    {
                      "slot": 1,
                      "talents": [
                        {"name": "龙驭", "description": "龙驭官方说明", "source": ""}
                      ]
                    }
                  ]
                }
              }
            }"#,
        )
        .unwrap();

        let mut talents_map = HashMap::new();
        talents_map.insert(
            "天策".to_string(),
            crate::model::TalentGuide {
                talents: vec![
                    crate::model::TalentEntry {
                        name: "青阳".into(),
                        points: vec![crate::model::Point {
                            text: "青阳应对要点".into(),
                            source: "".into(),
                            freshness: "".into(),
                        }],
                    },
                    crate::model::TalentEntry {
                        name: "破重围".into(),
                        points: vec![
                            crate::model::Point {
                                text: "要点1".into(),
                                source: "".into(),
                                freshness: "".into(),
                            },
                            crate::model::Point {
                                text: "要点2".into(),
                                source: "".into(),
                                freshness: "".into(),
                            },
                        ],
                    },
                ],
            },
        );
        let engine = guide::GuideEngine {
            combos: HashMap::new(),
            classes: HashMap::new(),
            matchups: Vec::new(),
            generic: crate::model::GenericGuide::default(),
            talents: talents_map,
        };

        let opts = collect_class_talents(&engine, &root, "天策");
        // 先按重数 1 -> 2 排列，再附带 talents.json 额外条目（去重）
        assert_eq!(opts.len(), 3);
        assert_eq!(opts[0].name, "龙驭");
        assert_eq!(opts[0].slot, Some(1));
        assert!(!opts[0].has_guide);
        assert_eq!(opts[0].description, "龙驭官方说明");

        assert_eq!(opts[1].name, "青阳");
        assert_eq!(opts[1].slot, Some(2));
        assert!(opts[1].has_guide);
        assert_eq!(opts[1].guide_count, 1);

        assert_eq!(opts[2].name, "破重围");
        assert_eq!(opts[2].slot, None);
        assert!(opts[2].has_guide);
        assert_eq!(opts[2].guide_count, 2);

        // 未知/空心法返回空列表
        assert!(collect_class_talents(&engine, &root, "未知").is_empty());
        assert!(collect_class_talents(&engine, &root, "").is_empty());

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn collect_class_talents_works_for_class_only_in_talents_json() {
        let root = temp_dir("class-talents-only-json");
        let mut talents_map = HashMap::new();
        talents_map.insert(
            "藏剑".to_string(),
            crate::model::TalentGuide {
                talents: vec![
                    crate::model::TalentEntry {
                        name: "霞流宝石".into(),
                        points: vec![crate::model::Point {
                            text: "要点1".into(),
                            source: "".into(),
                            freshness: "".into(),
                        }],
                    },
                    crate::model::TalentEntry {
                        name: "松舍问霞".into(),
                        points: vec![
                            crate::model::Point {
                                text: "要点1".into(),
                                source: "".into(),
                                freshness: "".into(),
                            },
                            crate::model::Point {
                                text: "要点2".into(),
                                source: "".into(),
                                freshness: "".into(),
                            },
                            crate::model::Point {
                                text: "要点3".into(),
                                source: "".into(),
                                freshness: "".into(),
                            },
                        ],
                    },
                ],
            },
        );
        let engine = guide::GuideEngine {
            combos: HashMap::new(),
            classes: HashMap::new(),
            matchups: Vec::new(),
            generic: crate::model::GenericGuide::default(),
            talents: talents_map,
        };

        let opts = collect_class_talents(&engine, &root, "藏剑");
        assert_eq!(opts.len(), 2);
        // 攻略条数多的排在前面
        assert_eq!(opts[0].name, "松舍问霞");
        assert_eq!(opts[0].guide_count, 3);
        assert_eq!(opts[1].name, "霞流宝石");
        assert_eq!(opts[1].guide_count, 1);
        let _ = std::fs::remove_dir_all(&root);
    }
}
