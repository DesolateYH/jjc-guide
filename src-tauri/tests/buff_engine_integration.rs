//! Buff 语音提醒引擎集成测试。
//!
//! 直接调用 `jjc_guide_lib::{buff_rules, buff_tracker, voice, monitor}` 并加载仓库真实
//! `data/buff-rules.json`、`data/voice_clips/` 与 `public/skills/` 资源，覆盖：
//! 1. 25 心法规则表完整性；
//! 2. 藏剑 + 气纯 + 奶秀 3v3 5 FPS 帧序列推演（防抖、爆发、抓死、冷却、充能恢复、奇穴覆盖）；
//! 3. 盲区解控保守判定（奶花太阴指 / 霸刀封渊震煞）；
//! 4. 37 个真实语音切片拼接为合法 PCM WAV；
//! 5. 播报队列优先级插队与过期丢弃；
//! 6. 监控模板加载与合成帧扫描到状态机的完整链路。
//!
//! 运行方式：
//!
//! ```text
//! . .\tools\rust-env.ps1
//! cargo test --manifest-path src-tauri/Cargo.toml --test buff_engine_integration
//! ```

use std::collections::{BTreeSet, HashMap};
use std::path::PathBuf;

use image::{imageops::FilterType, Rgba, RgbaImage};
use jjc_guide_lib::buff_rules::{BuffRulesFile, SkillRole};
use jjc_guide_lib::buff_tracker::{
    AlertKind, EnemyTracker, MatchBuffTracker, RowObservation, TeamMark, VoiceAlert,
};
use jjc_guide_lib::config::{BuffMonitorConfig, SlotRect};
use jjc_guide_lib::monitor::{scan_frame_observations, MatchTemplateBank};
use jjc_guide_lib::voice::{AlertQueue, VoiceClipBank, STALE_ALERT_MS};

fn project_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("src-tauri 应有父目录（项目根）")
        .to_path_buf()
}

fn load_rules() -> BuffRulesFile {
    let path = project_root().join("data").join("buff-rules.json");
    BuffRulesFile::load_from_path(&path)
        .unwrap_or_else(|e| panic!("加载真实规则表 {} 失败：{e}", path.display()))
}

// ---------------------------------------------------------------------------
// 1. 全 25 心法真实规则表完整性
// ---------------------------------------------------------------------------

#[test]
fn all_25_classes_real_rules_table_is_complete_and_consistent() {
    let rules = load_rules();
    assert_eq!(
        rules.classes.len(),
        25,
        "data/buff-rules.json 应包含全部 25 个心法，实际 {} 个",
        rules.classes.len()
    );

    // 后续场景直接依赖这些核心心法存在。
    for required in ["藏剑", "气纯", "奶秀", "奶花", "霸刀"] {
        assert!(
            rules.classes.contains_key(required),
            "缺少核心心法规则：{required}"
        );
    }

    let mut failures: Vec<String> = Vec::new();
    let mut total_skills = 0usize;
    let mut total_buffs = 0usize;
    let mut total_overrides = 0usize;

    for (class_name, class_rule) in &rules.classes {
        total_skills += class_rule.skills.len();
        total_buffs += class_rule.buffs.len();
        total_overrides += class_rule.talent_overrides.len();

        for (skill_name, skill) in &class_rule.skills {
            if !skill.default_cd.is_finite() || skill.default_cd <= 0.0 {
                failures.push(format!(
                    "{class_name}/{skill_name}: default_cd 必须 > 0，实际 {}",
                    skill.default_cd
                ));
            }
            if skill.default_charges < 1 {
                failures.push(format!(
                    "{class_name}/{skill_name}: default_charges 必须 >= 1，实际 {}",
                    skill.default_charges
                ));
            }
        }

        for (buff_name, buff) in &class_rule.buffs {
            if let Some(inferred) = &buff.inferred_skill {
                if !class_rule.skills.contains_key(inferred) {
                    failures.push(format!(
                        "{class_name}/{buff_name}: inferred_skill \"{inferred}\" 不在同心法 skills 中"
                    ));
                }
            }
        }

        for (talent_name, ov) in &class_rule.talent_overrides {
            if !class_rule.skills.contains_key(&ov.skill) {
                failures.push(format!(
                    "{class_name}/{talent_name}: talent_overrides.skill \"{}\" 不在同心法 skills 中",
                    ov.skill
                ));
            }
        }
    }

    assert!(
        failures.is_empty(),
        "buff-rules.json 一致性校验失败（{} 项）：\n  {}",
        failures.len(),
        failures.join("\n  ")
    );

    println!(
        "规则表校验通过：{} 心法 / {} 技能 / {} Buff / {} 奇穴覆盖 / {} 通用保命 Buff",
        rules.classes.len(),
        total_skills,
        total_buffs,
        total_overrides,
        rules.universal_defense_buffs.len()
    );
}

// ---------------------------------------------------------------------------
// 2. 多心法 3v3 实战推演（5 FPS，每帧 +200ms）
// ---------------------------------------------------------------------------

struct MatchSim {
    tracker: MatchBuffTracker,
    now_ms: u64,
    rows: Vec<RowObservation>,
}

impl MatchSim {
    fn new(rules: &BuffRulesFile, classes: &[&str]) -> Self {
        let class_names: Vec<String> = classes.iter().map(|s| s.to_string()).collect();
        let mut tracker = MatchBuffTracker::new(&class_names, rules);
        tracker.debounce_frames = 2;
        tracker.alert_cooldown_ms = 5_000;
        Self {
            tracker,
            now_ms: 1_000,
            rows: vec![RowObservation::default(); class_names.len()],
        }
    }

    fn set_buffs(&mut self, slot: usize, buffs: &[&str]) {
        self.rows[slot].detected_buffs = buffs.iter().map(|s| s.to_string()).collect();
    }

    fn set_mark(&mut self, slot: usize, mark: TeamMark) {
        self.rows[slot].mark = mark;
    }

    /// 推进一步 5 FPS 帧（时间戳取当前 now，调用后 now += 200ms）。
    fn frame(&mut self, rules: &BuffRulesFile) -> Vec<VoiceAlert> {
        let now = self.now_ms;
        let alerts = self.tracker.update_frame(now, &self.rows, rules);
        self.now_ms += 200;
        alerts
    }
}

fn expect_no_alerts(sim: &mut MatchSim, rules: &BuffRulesFile, ctx: &str) {
    let at = sim.now_ms;
    let alerts = sim.frame(rules);
    assert!(
        alerts.is_empty(),
        "{ctx}（t={at}ms）不应产生播报，实际：{alerts:?}"
    );
}

#[test]
fn multi_class_3v3_flow_burst_debounce_catchable_cooldown_and_recharge() {
    let rules = load_rules();
    // 敌方阵容：槽位 0 藏剑（白云）、槽位 1 气纯、槽位 2 奶秀。
    let mut sim = MatchSim::new(&rules, &["藏剑", "气纯", "奶秀"]);
    sim.set_mark(0, TeamMark::Baiyun);

    // --- 2.1 单帧闪烁不误报 ---
    sim.set_buffs(0, &["莺鸣柳"]);
    expect_no_alerts(&mut sim, &rules, "莺鸣柳单帧闪烁");
    sim.set_buffs(0, &[]);
    expect_no_alerts(&mut sim, &rules, "闪烁后第 1 帧消失");
    expect_no_alerts(&mut sim, &rules, "闪烁后第 2 帧消失");
    assert!(
        !sim.tracker.enemies[0].active_buffs.contains("莺鸣柳"),
        "单帧闪烁不应进入防抖确认后的 active_buffs"
    );

    // --- 2.2 连续 2 帧确认上升沿 → 「白云 开爆发」 ---
    sim.set_buffs(0, &["莺鸣柳"]);
    expect_no_alerts(&mut sim, &rules, "莺鸣柳第 1 帧（防抖未满）");
    let t_burst = sim.now_ms;
    sim.set_buffs(0, &["莺鸣柳"]);
    let alerts = sim.frame(&rules);
    assert_eq!(alerts.len(), 1, "第 2 帧应确认爆发并产出 1 条播报");
    assert_eq!(alerts[0].full_text(), "白云 开爆发");
    assert_eq!(alerts[0].kind, AlertKind::Burst);
    assert_eq!(alerts[0].target_label, "白云");
    assert_eq!(alerts[0].slot, 0);
    assert_eq!(alerts[0].timestamp_ms, t_burst);

    // --- 2.3 连续交完 2 层啸日，全程被气纯镇山河保护 ---
    let xiaori = &sim.tracker.enemies[0].skills["啸日"];
    assert_eq!(xiaori.max_charges, 2);
    assert_eq!(xiaori.remaining_charges, 2);
    let xiaori_cd_ms = xiaori.cd_ms;
    assert_eq!(xiaori_cd_ms, 24_000, "藏剑啸日默认 CD 应为 24s");

    // 第 1 层啸日：第 1 帧出现（防抖），第 2 帧确认上升沿并消耗 1 层充能。
    sim.set_buffs(0, &["啸日"]);
    expect_no_alerts(&mut sim, &rules, "啸日第 1 层出现第 1 帧");
    assert_eq!(
        sim.tracker.enemies[0].skills["啸日"].remaining_charges,
        2,
        "防抖未确认前不应消耗充能"
    );
    let t_consume1 = sim.now_ms;
    sim.set_buffs(0, &["啸日"]);
    let alerts = sim.frame(&rules);
    assert!(alerts.is_empty(), "仅交第 1 层啸日不应播报：{alerts:?}");
    assert_eq!(
        sim.tracker.enemies[0].skills["啸日"].remaining_charges, 1,
        "啸日上升沿应反推消耗 1 层充能"
    );
    assert_eq!(
        sim.tracker.enemies[0].skills["啸日"]
            .recharge_deadlines_ms
            .front()
            .copied(),
        Some(t_consume1 + xiaori_cd_ms),
        "第 1 层啸日应在消耗后 24s 转好"
    );
    assert!(!sim.tracker.enemies[0].is_catchable(&rules));

    // 气纯给藏剑套镇山河（通用保命 Buff，出现 2 帧防抖确认）。
    sim.set_buffs(0, &["啸日", "镇山河"]);
    expect_no_alerts(&mut sim, &rules, "镇山河出现第 1 帧");
    sim.set_buffs(0, &["啸日", "镇山河"]);
    expect_no_alerts(&mut sim, &rules, "镇山河出现第 2 帧（确认）");
    assert!(sim.tracker.enemies[0].active_buffs.contains("镇山河"));

    // 啸日免控消失（2 帧防抖）。
    sim.set_buffs(0, &["镇山河"]);
    expect_no_alerts(&mut sim, &rules, "啸日消失第 1 帧");
    sim.set_buffs(0, &["镇山河"]);
    expect_no_alerts(&mut sim, &rules, "啸日消失第 2 帧（确认消失）");
    assert!(!sim.tracker.enemies[0].active_buffs.contains("啸日"));
    assert_eq!(sim.tracker.enemies[0].skills["啸日"].remaining_charges, 1);

    // 第 2 层啸日：同样需要 2 帧确认，消耗最后 1 层充能。
    sim.set_buffs(0, &["镇山河", "啸日"]);
    expect_no_alerts(&mut sim, &rules, "啸日第 2 层出现第 1 帧");
    let t_consume2 = sim.now_ms;
    sim.set_buffs(0, &["镇山河", "啸日"]);
    let alerts = sim.frame(&rules);
    assert!(alerts.is_empty(), "镇山河保护下不应播报：{alerts:?}");
    let xiaori_state = &sim.tracker.enemies[0].skills["啸日"];
    assert_eq!(xiaori_state.remaining_charges, 0, "2 层啸日应全部交完");
    assert_eq!(xiaori_state.recharge_deadlines_ms.len(), 2);
    assert_eq!(
        xiaori_state.recharge_deadlines_ms.front().copied(),
        Some(t_consume1 + xiaori_cd_ms),
        "充能应串行恢复：第 1 层保持原定转好时间"
    );
    assert_eq!(
        xiaori_state.recharge_deadlines_ms.back().copied(),
        Some(t_consume1 + xiaori_cd_ms + xiaori_cd_ms),
        "第 2 层应在第 1 层转好后再过 24s 转好"
    );
    assert!(t_consume2 > t_consume1);
    assert!(
        !sim.tracker.enemies[0].is_catchable(&rules),
        "啸日免控 / 镇山河无敌生效期间不可抓死"
    );

    // 啸日免控结束，仅剩镇山河保护。
    sim.set_buffs(0, &["镇山河"]);
    expect_no_alerts(&mut sim, &rules, "第 2 层啸日消失第 1 帧");
    sim.set_buffs(0, &["镇山河"]);
    expect_no_alerts(&mut sim, &rules, "第 2 层啸日消失第 2 帧");
    assert!(!sim.tracker.enemies[0].active_buffs.contains("啸日"));
    assert!(sim.tracker.enemies[0].active_buffs.contains("镇山河"));
    assert!(
        !sim.tracker.enemies[0].is_catchable(&rules),
        "镇山河无敌仍在时不可抓死"
    );

    // 镇山河消失：第 1 帧仍视为生效，第 2 帧确认下降沿后立刻触发「白云 可以抓死」。
    sim.set_buffs(0, &[]);
    expect_no_alerts(&mut sim, &rules, "镇山河消失第 1 帧（防抖中）");
    assert!(
        !sim.tracker.enemies[0].is_catchable(&rules),
        "消失防抖第 1 帧仍应按有效保护处理"
    );
    let t_catchable = sim.now_ms;
    sim.set_buffs(0, &[]);
    let alerts = sim.frame(&rules);
    assert_eq!(alerts.len(), 1, "镇山河消失瞬间应触发抓死播报");
    assert_eq!(alerts[0].full_text(), "白云 可以抓死");
    assert_eq!(alerts[0].kind, AlertKind::Catchable);
    assert_eq!(alerts[0].target_label, "白云");
    assert_eq!(alerts[0].slot, 0);
    assert_eq!(alerts[0].timestamp_ms, t_catchable);
    assert!(sim.tracker.enemies[0].is_catchable(&rules));

    // --- 2.4 冷却内 5s 不重复刷屏 ---
    // 让保护短暂出现再消失，制造一次新的 false→true 抓死边沿（距上次播报 < 5s）。
    sim.set_buffs(0, &["镇山河"]);
    expect_no_alerts(&mut sim, &rules, "冷却内复套镇山河第 1 帧");
    sim.set_buffs(0, &["镇山河"]);
    expect_no_alerts(&mut sim, &rules, "冷却内复套镇山河第 2 帧（确认）");
    assert!(!sim.tracker.enemies[0].is_catchable(&rules));

    sim.set_buffs(0, &[]);
    expect_no_alerts(&mut sim, &rules, "冷却内镇山河消失第 1 帧");
    let t_suppressed = sim.now_ms;
    sim.set_buffs(0, &[]);
    expect_no_alerts(&mut sim, &rules, "冷却内镇山河消失第 2 帧（应被冷却抑制）");
    assert!(
        sim.tracker.enemies[0].is_catchable(&rules),
        "保护消失后状态应恢复为可抓"
    );
    assert!(
        t_suppressed - t_catchable < 5_000,
        "该次边沿必须落在 5s 冷却窗口内，才能验证冷却抑制"
    );

    // 冷却窗口剩余时间内继续空帧，不应有任何播报。
    while sim.now_ms < t_catchable + 5_000 {
        expect_no_alerts(&mut sim, &rules, "5s 冷却窗口内空帧");
    }

    // 冷却结束后再次制造 false→true 边沿，应恢复播报。
    sim.set_buffs(0, &["镇山河"]);
    expect_no_alerts(&mut sim, &rules, "冷却结束后复套镇山河第 1 帧");
    sim.set_buffs(0, &["镇山河"]);
    expect_no_alerts(&mut sim, &rules, "冷却结束后复套镇山河第 2 帧（确认）");
    assert!(!sim.tracker.enemies[0].is_catchable(&rules));
    sim.set_buffs(0, &[]);
    expect_no_alerts(&mut sim, &rules, "冷却结束后镇山河消失第 1 帧");
    let t_reemit = sim.now_ms;
    sim.set_buffs(0, &[]);
    let alerts = sim.frame(&rules);
    assert_eq!(alerts.len(), 1, "超过 5s 冷却后应允许再次播报抓死");
    assert_eq!(alerts[0].full_text(), "白云 可以抓死");
    assert_eq!(alerts[0].timestamp_ms, t_reemit);
    assert!(t_reemit - t_catchable >= 5_000);

    // --- 2.5 24s 后第 1 层啸日转好 → is_catchable 自动恢复为 false ---
    let first_recharge_ms = t_consume1 + xiaori_cd_ms;
    assert!(
        first_recharge_ms > t_reemit,
        "测试时间线需保证第 1 层啸日尚未转好（recharge={first_recharge_ms}ms, now={t_reemit}ms）"
    );
    while sim.now_ms <= first_recharge_ms {
        expect_no_alerts(&mut sim, &rules, "等待第 1 层啸日转好");
    }
    let xiaori_state = &sim.tracker.enemies[0].skills["啸日"];
    assert_eq!(
        xiaori_state.remaining_charges, 1,
        "24s 后第 1 层啸日应恢复 1 层充能"
    );
    assert_eq!(xiaori_state.recharge_deadlines_ms.len(), 1);
    assert!(
        !sim.tracker.enemies[0].is_catchable(&rules),
        "有 1 层啸日可用后 is_catchable 应自动恢复为 false"
    );

    let snaps = sim.tracker.snapshots(first_recharge_ms, &rules);
    assert_eq!(snaps.len(), 3);
    assert!(!snaps[0].catchable);
    let xiaori_snap = snaps[0]
        .stun_breaks
        .iter()
        .find(|s| s.name == "啸日")
        .expect("藏剑快照应包含啸日");
    assert_eq!(xiaori_snap.remaining_charges, 1);
    assert_eq!(xiaori_snap.max_charges, 2);
    assert!(
        (xiaori_snap.next_ready_secs - 24.0).abs() < 1e-3,
        "第 2 层啸日下一层恢复应剩 24s，实际 {}",
        xiaori_snap.next_ready_secs
    );
}

#[test]
fn talent_overrides_update_cd_and_charges_dynamically() {
    let rules = load_rules();
    let classes = vec![
        "藏剑".to_string(),
        "气纯".to_string(),
        "奶秀".to_string(),
    ];

    // 直接验证规则层的奇穴覆盖计算。
    let nai_talents = vec![
        "穿枝".to_string(),
        "月白".to_string(),
        "敛襟".to_string(),
    ];
    let effective = rules.effective_skills("奶秀", &nai_talents);
    let by_name: HashMap<&str, _> = effective.iter().map(|s| (s.name.as_str(), s)).collect();
    assert!(
        (by_name["蝶弄足"].cd_secs - 55.0).abs() < 1e-4,
        "穿枝应使蝶弄足 CD 75→55s，实际 {}",
        by_name["蝶弄足"].cd_secs
    );
    assert_eq!(
        by_name["天地低昂"].max_charges, 2,
        "月白应使天地低昂充能 1→2"
    );
    assert!(
        (by_name["鹊踏枝"].cd_secs - 58.0).abs() < 1e-4,
        "敛襟应使鹊踏枝 CD 60→58s，实际 {}",
        by_name["鹊踏枝"].cd_secs
    );

    // 通过 MatchBuffTracker 应用奇穴，验证其技能状态与规则层生效结果一致且立即生效。
    let mut tracker = MatchBuffTracker::new(&classes, &rules);
    assert_eq!(tracker.enemies[2].skills["蝶弄足"].cd_ms, 75_000);
    assert_eq!(tracker.enemies[2].skills["天地低昂"].max_charges, 1);
    tracker.apply_talents(2, nai_talents.clone(), &rules);
    assert_eq!(
        tracker.enemies[2].skills["蝶弄足"].cd_ms, 55_000,
        "应用穿枝后蝶弄足 CD 应立即变为 55s"
    );
    assert_eq!(tracker.enemies[2].skills["蝶弄足"].max_charges, 2);
    assert_eq!(
        tracker.enemies[2].skills["天地低昂"].max_charges, 2,
        "应用月白后天地低昂最大充能应为 2"
    );
    assert_eq!(tracker.enemies[2].skills["鹊踏枝"].cd_ms, 58_000);

    for eff in &effective {
        let state = tracker.enemies[2]
            .skills
            .get(&eff.name)
            .unwrap_or_else(|| panic!("奶秀缺少技能状态：{}", eff.name));
        assert_eq!(state.role, eff.role, "{} 角色不一致", eff.name);
        assert_eq!(state.max_charges, eff.max_charges, "{} 充能不一致", eff.name);
        assert_eq!(
            state.cd_ms,
            (eff.cd_secs * 1000.0).round() as u64,
            "{} CD 不一致",
            eff.name
        );
        assert_eq!(state.blind_spot, eff.blind_spot, "{} 盲区标记不一致", eff.name);
    }

    // 气纯奇穴「霜寒」使镇山河 CD 240→120s，消费后下一层恢复时间应按新 CD 计算。
    tracker.apply_talents(1, vec!["霜寒".to_string()], &rules);
    assert_eq!(
        tracker.enemies[1].skills["镇山河"].cd_ms, 120_000,
        "应用霜寒后镇山河 CD 应立即变为 120s"
    );
    let rows = vec![
        RowObservation::default(),
        RowObservation {
            mark: TeamMark::Xiaojian,
            detected_buffs: vec!["镇山河".to_string()],
        },
        RowObservation::default(),
    ];
    let first = tracker.update_frame(1_000, &rows, &rules);
    assert!(first.is_empty());
    let second = tracker.update_frame(1_200, &rows, &rules);
    assert!(second.is_empty(), "镇山河无敌不是爆发，且气纯仍有凭虚御风：{second:?}");
    let zhen = &tracker.enemies[1].skills["镇山河"];
    assert_eq!(zhen.remaining_charges, 0);
    assert!(
        (zhen.next_ready_secs(1_200) - 120.0).abs() < 1e-3,
        "消耗镇山河后下一层恢复应为 120s，实际 {}",
        zhen.next_ready_secs(1_200)
    );
    let snaps = tracker.snapshots(1_200, &rules);
    let zhen_snap = snaps[1]
        .stun_breaks
        .iter()
        .find(|s| s.name == "镇山河")
        .expect("气纯快照应包含镇山河");
    assert_eq!(zhen_snap.remaining_charges, 0);
    assert_eq!(zhen_snap.max_charges, 1);
    assert!((zhen_snap.next_ready_secs - 120.0).abs() < 1e-3);
    assert!(!snaps[1].catchable);
}

// ---------------------------------------------------------------------------
// 3. 盲区解控保守判定
// ---------------------------------------------------------------------------

fn feed_enemy_frame(
    tracker: &mut EnemyTracker,
    rules: &BuffRulesFile,
    now_ms: &mut u64,
    buffs: &[&str],
) -> Vec<VoiceAlert> {
    let obs = RowObservation {
        mark: TeamMark::Baiyun,
        detected_buffs: buffs.iter().map(|s| s.to_string()).collect(),
    };
    let alerts = tracker.update_frame(*now_ms, &obs, rules, 2, 5_000);
    *now_ms += 200;
    alerts
}

#[test]
fn blind_spot_stun_breaks_conservatively_block_false_catchable_alerts() {
    let rules = load_rules();

    // --- 奶花：太阴指为 blind_spot 解控，交完 2 层星楼月影也不可判定可抓 ---
    let naihua_eff = rules.effective_skills("奶花", &[]);
    let taiyin_eff = naihua_eff
        .iter()
        .find(|s| s.name == "太阴指")
        .expect("奶花应包含太阴指");
    assert_eq!(taiyin_eff.role, SkillRole::StunBreak);
    assert!(taiyin_eff.blind_spot, "奶花太阴指应标记 blind_spot");

    let mut naihua = EnemyTracker::new(0, "奶花".to_string(), &rules);
    assert_eq!(naihua.skills["星楼月影"].max_charges, 2);
    assert!(naihua.skills["太阴指"].blind_spot);

    let mut now = 1_000u64;
    let mut alerts = Vec::new();
    for cycle in 0..2u8 {
        // 星楼月影 Buff 出现 2 帧确认上升沿，反推消耗 1 层充能。
        alerts.extend(feed_enemy_frame(&mut naihua, &rules, &mut now, &["星楼月影"]));
        assert_eq!(
            naihua.skills["星楼月影"].remaining_charges,
            2 - cycle,
            "防抖第 1 帧不应消耗充能"
        );
        alerts.extend(feed_enemy_frame(&mut naihua, &rules, &mut now, &["星楼月影"]));
        assert_eq!(
            naihua.skills["星楼月影"].remaining_charges,
            1 - cycle,
            "星楼月影上升沿应消耗 1 层充能"
        );
        assert!(naihua.active_buffs.contains("星楼月影"));
        assert!(
            !naihua.is_catchable(&rules),
            "星楼月影免控/减伤生效期间不可抓死"
        );
        // 星楼月影消失 2 帧确认下降沿。
        alerts.extend(feed_enemy_frame(&mut naihua, &rules, &mut now, &[]));
        alerts.extend(feed_enemy_frame(&mut naihua, &rules, &mut now, &[]));
        assert!(naihua.active_buffs.is_empty());
        assert!(!naihua.is_catchable(&rules));
    }
    assert_eq!(
        naihua.skills["星楼月影"].remaining_charges, 0,
        "2 层星楼月影应全部交完"
    );
    assert_eq!(
        naihua.skills["太阴指"].remaining_charges, 1,
        "太阴指无可见 Buff，充能无法从画面反推"
    );

    // 即使人为把盲区解控充能也视为 0，blind_spot 仍保守阻断抓死。
    let mut naihua_probe = naihua.clone();
    naihua_probe
        .skills
        .get_mut("太阴指")
        .unwrap()
        .remaining_charges = 0;
    assert!(
        !naihua_probe.is_catchable(&rules),
        "blind_spot 解控必须保守阻断可抓判定"
    );
    assert!(
        alerts.is_empty(),
        "奶花交完星楼月影后不应误报抓死：{alerts:?}"
    );
    let still = feed_enemy_frame(&mut naihua, &rules, &mut now, &[]);
    assert!(still.is_empty());
    assert!(!naihua.is_catchable(&rules));

    // 阳性对照：同时清零盲区解控的充能与 blind_spot 标记后，同一状态应判定可抓并产出播报。
    naihua_probe
        .skills
        .get_mut("太阴指")
        .unwrap()
        .blind_spot = false;
    assert!(
        naihua_probe.is_catchable(&rules),
        "移除 blind_spot 且解控充能全空后应变为可抓（验证测试有效性）"
    );
    let control_alerts = feed_enemy_frame(&mut naihua_probe, &rules, &mut now, &[]);
    assert_eq!(control_alerts.len(), 1);
    assert_eq!(control_alerts[0].kind, AlertKind::Catchable);
    assert_eq!(control_alerts[0].full_text(), "白云 可以抓死");

    // --- 霸刀：封渊震煞为 blind_spot 解控，交完 2 层散流霞也不可判定可抓 ---
    let badao_eff = rules.effective_skills("霸刀", &[]);
    let fengyuan_eff = badao_eff
        .iter()
        .find(|s| s.name == "封渊震煞")
        .expect("霸刀应包含封渊震煞");
    assert_eq!(fengyuan_eff.role, SkillRole::StunBreak);
    assert!(fengyuan_eff.blind_spot, "霸刀封渊震煞应标记 blind_spot");

    let mut badao = EnemyTracker::new(0, "霸刀".to_string(), &rules);
    assert_eq!(badao.skills["封渊震煞"].max_charges, 2);
    assert_eq!(badao.skills["散流霞"].max_charges, 2);
    assert!(badao.skills["封渊震煞"].blind_spot);

    let mut now = 1_000u64;
    let mut badao_alerts = Vec::new();
    for cycle in 0..2u8 {
        // 散流霞 Buff（invuln）出现 2 帧确认，消耗 1 层充能。
        badao_alerts.extend(feed_enemy_frame(&mut badao, &rules, &mut now, &["散流霞"]));
        assert_eq!(badao.skills["散流霞"].remaining_charges, 2 - cycle);
        badao_alerts.extend(feed_enemy_frame(&mut badao, &rules, &mut now, &["散流霞"]));
        assert_eq!(badao.skills["散流霞"].remaining_charges, 1 - cycle);
        assert!(badao.active_buffs.contains("散流霞"));
        assert!(
            !badao.is_catchable(&rules),
            "散流霞无敌期间不可抓死"
        );
        badao_alerts.extend(feed_enemy_frame(&mut badao, &rules, &mut now, &[]));
        badao_alerts.extend(feed_enemy_frame(&mut badao, &rules, &mut now, &[]));
        assert!(badao.active_buffs.is_empty());
        assert!(!badao.is_catchable(&rules));
    }
    assert_eq!(badao.skills["散流霞"].remaining_charges, 0);
    assert!(badao_alerts.is_empty(), "霸刀不应出现误报：{badao_alerts:?}");
    assert!(!badao.is_catchable(&rules));

    let mut badao_probe = badao.clone();
    badao_probe
        .skills
        .get_mut("封渊震煞")
        .unwrap()
        .remaining_charges = 0;
    assert!(
        !badao_probe.is_catchable(&rules),
        "即使充能全空，封渊震煞 blind_spot 仍应保守阻断"
    );
    badao_probe
        .skills
        .get_mut("封渊震煞")
        .unwrap()
        .blind_spot = false;
    assert!(
        badao_probe.is_catchable(&rules),
        "移除 blind_spot 且充能全空后霸刀应为可抓（阳性对照）"
    );
}

// ---------------------------------------------------------------------------
// 4. 真实语音切片拼接
// ---------------------------------------------------------------------------

#[derive(Debug)]
struct PcmWavInfo {
    channels: u16,
    sample_rate: u32,
    bits_per_sample: u16,
    data_len: usize,
}

/// 严格解析并校验标准 16-bit PCM WAV 文件结构。
fn parse_pcm_wav(bytes: &[u8], context: &str) -> PcmWavInfo {
    assert!(
        bytes.len() >= 44,
        "{context}: WAV 过短（{} 字节）",
        bytes.len()
    );
    assert_eq!(&bytes[0..4], b"RIFF", "{context}: 缺少 RIFF 标识");
    assert_eq!(&bytes[8..12], b"WAVE", "{context}: 缺少 WAVE 标识");
    let riff_size = u32::from_le_bytes(bytes[4..8].try_into().unwrap()) as usize;
    assert_eq!(
        riff_size + 8,
        bytes.len(),
        "{context}: RIFF size 字段与文件长度不符"
    );

    let mut offset = 12usize;
    let mut audio_format = 0u16;
    let mut channels = 0u16;
    let mut sample_rate = 0u32;
    let mut byte_rate = 0u32;
    let mut block_align = 0u16;
    let mut bits_per_sample = 0u16;
    let mut data_len: Option<usize> = None;

    while offset + 8 <= bytes.len() {
        let chunk_id = &bytes[offset..offset + 4];
        let chunk_size =
            u32::from_le_bytes(bytes[offset + 4..offset + 8].try_into().unwrap()) as usize;
        let payload_start = offset + 8;
        let payload_end = payload_start
            .checked_add(chunk_size)
            .unwrap_or_else(|| panic!("{context}: chunk size 溢出"));
        assert!(
            payload_end <= bytes.len(),
            "{context}: chunk {:?} 超出文件长度",
            String::from_utf8_lossy(chunk_id)
        );
        if chunk_id == b"fmt " {
            assert!(chunk_size >= 16, "{context}: fmt chunk 过短");
            audio_format = u16::from_le_bytes([bytes[payload_start], bytes[payload_start + 1]]);
            channels = u16::from_le_bytes([bytes[payload_start + 2], bytes[payload_start + 3]]);
            sample_rate =
                u32::from_le_bytes(bytes[payload_start + 4..payload_start + 8].try_into().unwrap());
            byte_rate = u32::from_le_bytes(
                bytes[payload_start + 8..payload_start + 12]
                    .try_into()
                    .unwrap(),
            );
            block_align =
                u16::from_le_bytes([bytes[payload_start + 12], bytes[payload_start + 13]]);
            bits_per_sample =
                u16::from_le_bytes([bytes[payload_start + 14], bytes[payload_start + 15]]);
        } else if chunk_id == b"data" {
            data_len = Some(chunk_size);
        }
        // RIFF chunk 按偶数字节对齐。
        offset = payload_end + (chunk_size % 2);
    }

    let data_len = data_len.unwrap_or_else(|| panic!("{context}: 缺少 data chunk"));
    assert_eq!(audio_format, 1, "{context}: 仅支持未压缩 PCM（format=1）");
    assert_eq!(channels, 1, "{context}: 期望单声道");
    assert_eq!(sample_rate, 24_000, "{context}: 期望 24kHz 采样率");
    assert_eq!(bits_per_sample, 16, "{context}: 期望 16-bit 采样");
    assert_eq!(
        block_align as usize,
        channels as usize * (bits_per_sample / 8) as usize,
        "{context}: block_align 不一致"
    );
    assert_eq!(
        byte_rate,
        sample_rate * block_align as u32,
        "{context}: byte_rate 不一致"
    );
    assert!(data_len > 0, "{context}: PCM 数据为空");
    assert_eq!(
        data_len % block_align as usize,
        0,
        "{context}: PCM 数据未按采样帧对齐"
    );

    PcmWavInfo {
        channels,
        sample_rate,
        bits_per_sample,
        data_len,
    }
}

#[test]
fn real_voice_clips_synthesize_valid_longer_pcm_wavs() {
    let dir = project_root().join("data").join("voice_clips");
    let mut wav_files: Vec<PathBuf> = std::fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("读取语音切片目录 {} 失败：{e}", dir.display()))
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().and_then(|e| e.to_str()) == Some("wav"))
        .collect();
    wav_files.sort();
    assert_eq!(
        wav_files.len(),
        37,
        "data/voice_clips 应包含全部 37 个 WAV，实际 {} 个",
        wav_files.len()
    );

    let bank = VoiceClipBank::load_dir(&dir).expect("加载真实语音切片库失败");

    // 逐个校验原始切片为合法 PCM WAV，并记录长度用于拼接对比。
    let mut clip_total_len: HashMap<String, usize> = HashMap::new();
    let mut clip_pcm_len: HashMap<String, usize> = HashMap::new();
    let mut clip_stems: BTreeSet<String> = BTreeSet::new();
    for path in &wav_files {
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .expect("切片文件名应为 UTF-8")
            .to_string();
        let bytes = std::fs::read(path).unwrap_or_else(|e| panic!("读取 {} 失败：{e}", path.display()));
        let info = parse_pcm_wav(&bytes, &format!("切片 {stem}"));
        clip_total_len.insert(stem.clone(), bytes.len());
        clip_pcm_len.insert(stem.clone(), info.data_len);
        clip_stems.insert(stem);
    }

    let marks = [
        "白云", "小剑", "斧头", "钩子", "红鼓", "剪刀", "棒槌", "如意", "飞镖", "扇子",
    ];
    let rules = load_rules();
    let mut class_names: Vec<String> = rules.classes.keys().cloned().collect();
    class_names.sort();

    // 37 个切片应恰好对应 10 个标点 + 25 个心法 + 2 个动作短语。
    let mut expected_stems: BTreeSet<String> = marks.iter().map(|s| s.to_string()).collect();
    expected_stems.extend(class_names.iter().cloned());
    expected_stems.insert("开爆发".to_string());
    expected_stems.insert("可以抓死".to_string());
    assert_eq!(expected_stems.len(), 37);
    assert_eq!(
        clip_stems, expected_stems,
        "voice_clips 文件名应与 10 标点 + 25 心法 + 2 短语完全对应"
    );

    // 对 10 个标点 + 25 个心法（含抽样核心心法 藏剑/气纯/奶秀/奶花/霸刀）分别拼接两种动作。
    let mut synthesized = 0usize;
    for target in marks
        .iter()
        .map(|s| s.to_string())
        .chain(class_names.iter().cloned())
    {
        for kind in [AlertKind::Burst, AlertKind::Catchable] {
            let phrase = kind.phrase();
            let alert = VoiceAlert {
                slot: 0,
                target_label: target.clone(),
                kind,
                timestamp_ms: 1_000,
            };
            let context = format!("{target} {phrase}");
            let wav = bank
                .synthesize_alert(&alert)
                .unwrap_or_else(|e| panic!("拼接 {context} 失败：{e}"));

            let info = parse_pcm_wav(&wav, &context);
            assert_eq!(info.channels, 1);
            assert_eq!(info.sample_rate, 24_000);
            assert_eq!(info.bits_per_sample, 16);

            // 裁剪首尾静音后，拼接结果应为非空合法 PCM 且紧凑（不超过原始切片 PCM 之和）。
            let slice_pcm_sum = clip_pcm_len[&target] + clip_pcm_len[phrase];
            assert!(
                info.data_len > 0 && info.data_len <= slice_pcm_sum,
                "{context}: 拼接 PCM {} 字节应在 (0, {}] 区间内",
                info.data_len,
                slice_pcm_sum
            );

            synthesized += 1;
        }
    }
    // 10 个标点 + 25 个心法，各拼接 2 种动作短语，共覆盖全部 37 个切片的 70 次合成。
    assert_eq!(
        synthesized,
        (marks.len() + class_names.len()) * 2,
        "应完成 10 标点 + 25 心法 × 2 动作的拼接校验"
    );
    assert_eq!(synthesized, 70);
}

// ---------------------------------------------------------------------------
// 5. 优先级与过期丢弃
// ---------------------------------------------------------------------------

fn test_alert(slot: usize, label: &str, kind: AlertKind, timestamp_ms: u64) -> VoiceAlert {
    VoiceAlert {
        slot,
        target_label: label.to_string(),
        kind,
        timestamp_ms,
    }
}

#[test]
fn alert_queue_prioritizes_burst_and_drops_stale_alerts() {
    assert_eq!(STALE_ALERT_MS, 1_500, "过期丢弃阈值应为 1500ms");

    // 5.1 Burst 插队到 Catchable 前面；同为 Catchable 保持 FIFO。
    let mut q = AlertQueue::default();
    q.push(test_alert(0, "白云", AlertKind::Catchable, 1_000));
    q.push(test_alert(1, "小剑", AlertKind::Catchable, 1_050));
    q.push(test_alert(2, "斧头", AlertKind::Burst, 1_100));
    assert_eq!(q.len(), 3);

    let first = q.pop_fresh(1_200).expect("Burst 应先于 Catchable 弹出");
    assert_eq!(first.kind, AlertKind::Burst);
    assert_eq!(first.target_label, "斧头");
    assert_eq!(first.slot, 2);
    assert_eq!(first.timestamp_ms, 1_100);

    let second = q.pop_fresh(1_200).expect("第 1 条 Catchable");
    assert_eq!(second.kind, AlertKind::Catchable);
    assert_eq!(second.slot, 0);
    let third = q.pop_fresh(1_200).expect("第 2 条 Catchable");
    assert_eq!(third.kind, AlertKind::Catchable);
    assert_eq!(third.slot, 1);
    assert!(q.is_empty());

    // 5.2 多条 Burst 依次插队到 Catchable 之前，且 Burst 之间保持入队顺序。
    let mut q = AlertQueue::default();
    q.push(test_alert(0, "白云", AlertKind::Burst, 1_000));
    q.push(test_alert(1, "小剑", AlertKind::Catchable, 1_010));
    q.push(test_alert(2, "斧头", AlertKind::Burst, 1_020));
    let order: Vec<(usize, AlertKind)> = (0..3)
        .map(|_| {
            let alert = q.pop_fresh(1_100).expect("队列应有 3 条");
            (alert.slot, alert.kind)
        })
        .collect();
    assert_eq!(
        order,
        vec![
            (0, AlertKind::Burst),
            (2, AlertKind::Burst),
            (1, AlertKind::Catchable)
        ]
    );

    // 5.3 恰好 1500ms 仍有效，超过 1500ms 自动丢弃。
    let mut q = AlertQueue::default();
    q.push(test_alert(0, "白云", AlertKind::Burst, 1_000));
    q.push(test_alert(1, "小剑", AlertKind::Catchable, 1_200));
    assert_eq!(
        q.pop_fresh(2_500)
            .expect("age == 1500ms 应视为未过期")
            .timestamp_ms,
        1_000
    );
    assert_eq!(
        q.pop_fresh(2_700)
            .expect("age == 1500ms 应视为未过期")
            .timestamp_ms,
        1_200
    );

    let mut q = AlertQueue::default();
    q.push(test_alert(0, "白云", AlertKind::Catchable, 1_000));
    assert!(
        q.pop_fresh(2_501).is_none(),
        "age 1501ms 的旧播报应被自动丢弃"
    );
    assert!(q.is_empty(), "过期事件被丢弃后队列应为空");

    // 5.4 队头过期项被跳过，后续新鲜项仍可正常弹出。
    let mut q = AlertQueue::default();
    q.push(test_alert(0, "白云", AlertKind::Burst, 1_000));
    q.push(test_alert(1, "小剑", AlertKind::Catchable, 2_000));
    let fresh = q
        .pop_fresh(2_600)
        .expect("旧 Burst 应被丢弃，新鲜 Catchable 应保留");
    assert_eq!(fresh.slot, 1);
    assert_eq!(fresh.kind, AlertKind::Catchable);
    assert!(q.is_empty());

    // 5.5 同槽同类型重复入队只刷新时间戳，不重复排队；刷新后旧项不再过期。
    let mut q = AlertQueue::default();
    q.push(test_alert(0, "白云", AlertKind::Catchable, 1_000));
    q.push(test_alert(1, "小剑", AlertKind::Burst, 1_100));
    q.push(test_alert(0, "白云", AlertKind::Catchable, 2_200));
    assert_eq!(q.len(), 2, "同槽同类型应刷新而非重复排队");
    let refreshed = q
        .pop_fresh(3_000)
        .expect("旧 Burst 应过期，被刷新时间的 Catchable 应保留");
    assert_eq!(refreshed.kind, AlertKind::Catchable);
    assert_eq!(refreshed.target_label, "白云");
    assert_eq!(refreshed.timestamp_ms, 2_200);
    assert!(q.is_empty());

    // 5.6 全部过期时返回 None 并清空队列。
    let mut q = AlertQueue::default();
    q.push(test_alert(0, "白云", AlertKind::Catchable, 1_000));
    q.push(test_alert(1, "小剑", AlertKind::Burst, 1_100));
    assert!(q.pop_fresh(3_000).is_none());
    assert!(q.is_empty());
}

// ---------------------------------------------------------------------------
// 6. monitor 模板库与合成帧扫描 → 状态机完整链路
// ---------------------------------------------------------------------------

#[test]
fn monitor_template_bank_and_synthetic_frame_scan_drive_tracker() {
    let root = project_root();
    let rules = load_rules();
    let classes = vec![
        "藏剑".to_string(),
        "气纯".to_string(),
        "奶秀".to_string(),
    ];
    let skills_dir = root.join("public").join("skills");
    let bank = MatchTemplateBank::load_for_match(
        &rules,
        &classes,
        &[skills_dir.as_path()],
        None,
        24,
    );

    // 模板库应加载本局 3 心法 + 通用外援 Buff 中所有图标存在且在 data 中声明的 Buff。
    let expected_names: Vec<String> = rules
        .match_buff_templates(&classes)
        .into_iter()
        .filter(|(_, icon)| !icon.is_empty() && skills_dir.join(icon).is_file())
        .map(|(name, _)| name)
        .collect();
    let mut loaded_names: Vec<String> = bank.buff_templates.iter().map(|t| t.name.clone()).collect();
    loaded_names.sort();
    loaded_names.dedup();
    let mut expected_sorted = expected_names.clone();
    expected_sorted.sort();
    assert_eq!(loaded_names, expected_sorted);
    assert!(loaded_names.iter().any(|n| n == "莺鸣柳"));
    assert!(loaded_names.iter().any(|n| n == "啸日"));
    assert!(loaded_names.iter().any(|n| n == "镇山河"));
    assert!(bank.mark_templates.is_empty(), "未提供标点目录时不应加载标点模板");

    // 合成一帧 300x120 画面：仅第 1 行第 1 格贴入「莺鸣柳」图标（24x24）。
    const FRAME_W: u32 = 300;
    const FRAME_H: u32 = 120;
    const CELL: u32 = 24;
    const CELL_X: u32 = 10;
    const ROW_YS: [u32; 3] = [10, 44, 78];

    let icon = image::open(skills_dir.join("2388.png"))
        .expect("打开莺鸣柳图标 2388.png 失败")
        .to_rgba8();
    let cell = image::imageops::resize(&icon, CELL, CELL, FilterType::Triangle);
    let mut frame = RgbaImage::from_pixel(FRAME_W, FRAME_H, Rgba([0, 0, 0, 255]));
    for (cx, cy, px) in cell.enumerate_pixels() {
        frame.put_pixel(CELL_X + cx, ROW_YS[0] + cy, *px);
    }

    let row_rect = |y: u32| SlotRect {
        x: CELL_X as f32 / FRAME_W as f32,
        y: y as f32 / FRAME_H as f32,
        w: CELL as f32 / FRAME_W as f32,
        h: CELL as f32 / FRAME_H as f32,
    };
    let cfg = BuffMonitorConfig {
        enabled: true,
        fps: 5,
        max_slots_per_row: 8,
        icon_gap_px: 2,
        match_threshold: 0.72,
        buff_row_starts: ROW_YS.iter().map(|&y| row_rect(y)).collect(),
        mark_slots: Vec::new(),
        ..BuffMonitorConfig::default()
    };

    let obs = scan_frame_observations(&frame, &cfg, &bank);
    assert_eq!(obs.len(), 3);
    assert_eq!(obs[0].detected_buffs, vec!["莺鸣柳".to_string()]);
    assert_eq!(obs[0].mark, TeamMark::None);
    assert!(obs[1].detected_buffs.is_empty());
    assert!(obs[2].detected_buffs.is_empty());

    // 将扫描结果送入 3v3 状态机，连续 2 帧确认后触发「藏剑 开爆发」（无标点降级为心法名）。
    let mut tracker = MatchBuffTracker::new(&classes, &rules);
    let first = tracker.update_frame(1_000, &obs, &rules);
    assert!(first.is_empty(), "防抖第 1 帧不应播报：{first:?}");
    let second = tracker.update_frame(1_200, &obs, &rules);
    assert_eq!(second.len(), 1);
    assert_eq!(second[0].full_text(), "藏剑 开爆发");
    assert_eq!(second[0].kind, AlertKind::Burst);
    assert_eq!(second[0].slot, 0);
    assert_eq!(second[0].timestamp_ms, 1_200);
}
