use crate::buff_rules::{BuffRulesFile, EffectiveSkill, SkillRole};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet, VecDeque};

/// 剑网3 团队标点。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum TeamMark {
    #[default]
    None,
    Baiyun,
    Xiaojian,
    Futou,
    Gouzi,
    Honggu,
    Jiandao,
    Bangchui,
    Ruyi,
    Feibiao,
    Shanzi,
}

impl TeamMark {
    /// 5 个默认团队标记顺序（白云 / 小剑 / 斧头 / 钩子 / 红鼓）。
    pub fn default_for_slot(slot: usize) -> Self {
        match slot {
            0 => TeamMark::Baiyun,
            1 => TeamMark::Xiaojian,
            2 => TeamMark::Futou,
            3 => TeamMark::Gouzi,
            4 => TeamMark::Honggu,
            _ => TeamMark::None,
        }
    }

    pub fn from_label(label: &str) -> Self {
        match label.trim() {
            "白云" => TeamMark::Baiyun,
            "小剑" => TeamMark::Xiaojian,
            "斧头" => TeamMark::Futou,
            "钩子" => TeamMark::Gouzi,
            "红鼓" => TeamMark::Honggu,
            "剪刀" => TeamMark::Jiandao,
            "棒槌" => TeamMark::Bangchui,
            "如意" => TeamMark::Ruyi,
            "飞镖" => TeamMark::Feibiao,
            "扇子" => TeamMark::Shanzi,
            _ => TeamMark::None,
        }
    }

    pub fn label(self) -> Option<&'static str> {
        match self {
            TeamMark::None => None,
            TeamMark::Baiyun => Some("白云"),
            TeamMark::Xiaojian => Some("小剑"),
            TeamMark::Futou => Some("斧头"),
            TeamMark::Gouzi => Some("钩子"),
            TeamMark::Honggu => Some("红鼓"),
            TeamMark::Jiandao => Some("剪刀"),
            TeamMark::Bangchui => Some("棒槌"),
            TeamMark::Ruyi => Some("如意"),
            TeamMark::Feibiao => Some("飞镖"),
            TeamMark::Shanzi => Some("扇子"),
        }
    }
}

/// 语音播报事件类型。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AlertKind {
    Burst,
    Catchable,
}

impl AlertKind {
    pub fn phrase(self) -> &'static str {
        match self {
            AlertKind::Burst => "开爆发",
            AlertKind::Catchable => "可以抓死",
        }
    }

    /// 优先级：爆发提示高于抓死提示。
    pub fn priority(self) -> u8 {
        match self {
            AlertKind::Burst => 2,
            AlertKind::Catchable => 1,
        }
    }
}

/// 状态机输出的一条待播报语音事件。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VoiceAlert {
    pub slot: usize,
    pub target_label: String,
    pub kind: AlertKind,
    pub timestamp_ms: u64,
}

impl VoiceAlert {
    pub fn full_text(&self) -> String {
        format!("{} {}", self.target_label, self.kind.phrase())
    }
}

/// 单帧视觉识别输入（对应敌方某一行）。
#[derive(Debug, Clone, Default)]
pub struct RowObservation {
    pub mark: TeamMark,
    pub detected_buffs: Vec<String>,
}

/// 单个可充能技能的实时冷却状态。
#[derive(Debug, Clone)]
pub struct SkillChargeState {
    pub name: String,
    pub role: SkillRole,
    pub max_charges: u8,
    pub remaining_charges: u8,
    pub cd_ms: u64,
    /// 正在恢复中的各层充能完成时间戳（队头为当前正在转 CD 的一层）。
    pub recharge_deadlines_ms: VecDeque<u64>,
    pub blind_spot: bool,
}

impl SkillChargeState {
    pub fn from_effective(skill: &EffectiveSkill) -> Self {
        Self {
            name: skill.name.clone(),
            role: skill.role,
            max_charges: skill.max_charges.max(1),
            remaining_charges: skill.max_charges.max(1),
            cd_ms: (skill.cd_secs.max(1.0) * 1000.0).round() as u64,
            recharge_deadlines_ms: VecDeque::new(),
            blind_spot: skill.blind_spot,
        }
    }

    /// 推进时间，结算所有已转好的充能层数。
    pub fn tick(&mut self, now_ms: u64) {
        while let Some(&deadline) = self.recharge_deadlines_ms.front() {
            if now_ms >= deadline {
                self.recharge_deadlines_ms.pop_front();
                if self.remaining_charges < self.max_charges {
                    self.remaining_charges += 1;
                }
            } else {
                break;
            }
        }
    }

    /// 消耗 1 层充能；符合剑网3充能机制（多段充能串行恢复）。
    pub fn consume(&mut self, now_ms: u64) {
        self.tick(now_ms);
        if self.remaining_charges > 0 {
            self.remaining_charges -= 1;
        }
        let start_from = self
            .recharge_deadlines_ms
            .back()
            .copied()
            .unwrap_or(now_ms)
            .max(now_ms);
        if self.recharge_deadlines_ms.len() < self.max_charges as usize {
            self.recharge_deadlines_ms.push_back(start_from + self.cd_ms);
        }
    }

    /// 返回下一层充能恢复还剩多少秒（满层时返回 0.0）。
    pub fn next_ready_secs(&self, now_ms: u64) -> f32 {
        match self.recharge_deadlines_ms.front() {
            Some(&deadline) if deadline > now_ms => (deadline - now_ms) as f32 / 1000.0,
            _ => 0.0,
        }
    }
}

/// 供前端调试条与实时看板展示的单行快照。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EnemyStatusSnapshot {
    pub slot: usize,
    pub class_name: String,
    /// 该槽位绑定的或实测识别到的团队标记名（无标记时为 None）。
    pub mark_label: Option<String>,
    /// 该槽位当前是否已观测到有效战斗活动（存在活跃 Buff 或已有技能进入 CD），用于隐藏空行。
    pub has_activity: bool,
    pub target_label: String,
    pub active_buffs: Vec<String>,
    /// 正在进行的爆发 Buff。
    pub active_bursts: Vec<String>,
    /// 正在进行的解控/免控/大减伤/无敌 Buff。
    pub active_defenses: Vec<String>,
    pub stun_breaks: Vec<SkillCooldownSnapshot>,
    pub burst_skills: Vec<SkillCooldownSnapshot>,
    /// 下一个爆发技能就绪所需秒数（有任意可用层数时为 Some(0.0)，无爆发技能数据时为 None）。
    pub next_burst_ready_secs: Option<f32>,
    /// 下一个解控技能就绪所需秒数（有任意可用层数时为 Some(0.0)，无解控技能数据时为 None）。
    pub next_stun_break_ready_secs: Option<f32>,
    pub catchable: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SkillCooldownSnapshot {
    pub name: String,
    pub remaining_charges: u8,
    pub max_charges: u8,
    pub next_ready_secs: f32,
}

/// 单个敌方目标的状态机。
#[derive(Debug, Clone)]
pub struct EnemyTracker {
    pub slot: usize,
    pub class_name: String,
    pub mark: TeamMark,
    pub talents: Vec<String>,
    /// 连续出现帧计数（防抖）。
    present_streak: HashMap<String, u8>,
    /// 连续消失帧计数（防抖）。
    absent_streak: HashMap<String, u8>,
    /// 已防抖确认的当前活跃 Buff。
    pub active_buffs: HashSet<String>,
    /// 该心法的核心技能充能与 CD 状态。
    pub skills: HashMap<String, SkillChargeState>,
    was_catchable: bool,
    last_alert_ms: HashMap<AlertKind, u64>,
}

impl EnemyTracker {
    pub fn new(slot: usize, class_name: String, rules: &BuffRulesFile) -> Self {
        let mut tracker = Self {
            slot,
            class_name,
            mark: TeamMark::None,
            talents: Vec::new(),
            present_streak: HashMap::new(),
            absent_streak: HashMap::new(),
            active_buffs: HashSet::new(),
            skills: HashMap::new(),
            was_catchable: false,
            last_alert_ms: HashMap::new(),
        };
        tracker.rebuild_skills(rules);
        tracker
    }

    pub fn apply_talents(&mut self, talents: Vec<String>, rules: &BuffRulesFile) {
        self.talents = talents;
        self.rebuild_skills(rules);
    }

    fn rebuild_skills(&mut self, rules: &BuffRulesFile) {
        let effective = rules.effective_skills(&self.class_name, &self.talents);
        let mut next = HashMap::new();
        for eff in effective {
            if let Some(existing) = self.skills.get(&eff.name) {
                let mut updated = SkillChargeState::from_effective(&eff);
                if existing.recharge_deadlines_ms.is_empty()
                    && existing.remaining_charges == existing.max_charges
                {
                    // 开局尚未交过该技能时，奇穴增加层数直接满层起步。
                    updated.remaining_charges = updated.max_charges;
                } else {
                    updated.remaining_charges = existing.remaining_charges.min(updated.max_charges);
                    updated.recharge_deadlines_ms = existing.recharge_deadlines_ms.clone();
                }
                next.insert(eff.name.clone(), updated);
            } else {
                next.insert(eff.name.clone(), SkillChargeState::from_effective(&eff));
            }
        }
        self.skills = next;
    }

    /// 优先使用标点名，无标点时降级为心法名。
    pub fn target_label(&self) -> String {
        if let Some(label) = self.mark.label() {
            label.to_string()
        } else if !self.class_name.is_empty() {
            self.class_name.clone()
        } else {
            format!("{}号位", self.slot + 1)
        }
    }

    fn can_emit(&self, kind: AlertKind, now_ms: u64, cooldown_ms: u64) -> bool {
        match self.last_alert_ms.get(&kind) {
            Some(&last) => now_ms.saturating_sub(last) >= cooldown_ms,
            None => true,
        }
    }

    /// 输入一帧视觉观测，推进状态机并返回本帧新产生的语音播报事件。
    pub fn update_frame(
        &mut self,
        now_ms: u64,
        obs: &RowObservation,
        rules: &BuffRulesFile,
        debounce_frames: u8,
        alert_cooldown_ms: u64,
    ) -> Vec<VoiceAlert> {
        let debounce = debounce_frames.max(1);
        if obs.mark != TeamMark::None {
            self.mark = obs.mark;
        }

        // 1. 结算所有已到期的技能 CD。
        for skill in self.skills.values_mut() {
            skill.tick(now_ms);
        }

        // 2. 防抖处理 Buff 出现（上升沿）与消失（下降沿）。
        let seen_now: HashSet<&str> = obs.detected_buffs.iter().map(|s| s.as_str()).collect();
        let mut rising_edges: Vec<String> = Vec::new();
        let mut falling_edges: Vec<String> = Vec::new();

        for buff in &obs.detected_buffs {
            self.absent_streak.remove(buff);
            let streak = self.present_streak.entry(buff.clone()).or_insert(0);
            *streak = streak.saturating_add(1);
            if *streak >= debounce && !self.active_buffs.contains(buff) {
                self.active_buffs.insert(buff.clone());
                rising_edges.push(buff.clone());
            }
        }

        // 未出现在本帧的已追踪 Buff 递增消失计数。
        let candidates: Vec<String> = self
            .active_buffs
            .iter()
            .chain(self.present_streak.keys())
            .cloned()
            .collect::<HashSet<_>>()
            .into_iter()
            .collect();
        for buff in candidates {
            if !seen_now.contains(buff.as_str()) {
                self.present_streak.remove(&buff);
                if self.active_buffs.contains(&buff) {
                    let streak = self.absent_streak.entry(buff.clone()).or_insert(0);
                    *streak = streak.saturating_add(1);
                    if *streak >= debounce {
                        self.active_buffs.remove(&buff);
                        self.absent_streak.remove(&buff);
                        falling_edges.push(buff);
                    }
                }
            }
        }

        let mut alerts = Vec::new();
        let mut burst_triggered = false;

        // 3. 处理上升沿：触发爆发 & 反推技能充能消耗。
        for buff_name in &rising_edges {
            if let Some(buff_rule) = rules.lookup_buff(&self.class_name, buff_name) {
                if buff_rule.is_burst() {
                    burst_triggered = true;
                }
                if let Some(skill_name) = &buff_rule.inferred_skill {
                    if let Some(skill_state) = self.skills.get_mut(skill_name) {
                        skill_state.consume(now_ms);
                    }
                }
            }
        }

        if burst_triggered && self.can_emit(AlertKind::Burst, now_ms, alert_cooldown_ms) {
            self.last_alert_ms.insert(AlertKind::Burst, now_ms);
            alerts.push(VoiceAlert {
                slot: self.slot,
                target_label: self.target_label(),
                kind: AlertKind::Burst,
                timestamp_ms: now_ms,
            });
        }

        // 4. 评估「可以抓死」条件。
        let catchable_now = self.is_catchable(rules);
        if !self.was_catchable && catchable_now {
            if self.can_emit(AlertKind::Catchable, now_ms, alert_cooldown_ms) {
                self.last_alert_ms.insert(AlertKind::Catchable, now_ms);
                alerts.push(VoiceAlert {
                    slot: self.slot,
                    target_label: self.target_label(),
                    kind: AlertKind::Catchable,
                    timestamp_ms: now_ms,
                });
            }
        }
        self.was_catchable = catchable_now;

        let _ = falling_edges;
        alerts
    }

    /// 单体抓死判定：所有核心解控剩余充能为 0、无盲区解控、且当前无免控/无敌/大减伤 Buff。
    pub fn is_catchable(&self, rules: &BuffRulesFile) -> bool {
        let stun_breaks: Vec<&SkillChargeState> = self
            .skills
            .values()
            .filter(|s| s.role == SkillRole::StunBreak)
            .collect();
        if stun_breaks.is_empty() {
            return false;
        }
        if stun_breaks.iter().any(|s| s.blind_spot || s.remaining_charges > 0) {
            return false;
        }
        let has_protection = self.active_buffs.iter().any(|b| {
            rules
                .lookup_buff(&self.class_name, b)
                .map(|r| r.blocks_catch())
                .unwrap_or(false)
        });
        !has_protection
    }

    pub fn snapshot(&self, now_ms: u64, rules: &BuffRulesFile) -> EnemyStatusSnapshot {
        let mut active_buffs: Vec<String> = self.active_buffs.iter().cloned().collect();
        active_buffs.sort();

        let mut active_bursts = Vec::new();
        let mut active_defenses = Vec::new();
        for b in &active_buffs {
            if let Some(rule) = rules.lookup_buff(&self.class_name, b) {
                if rule.is_burst() {
                    active_bursts.push(b.clone());
                }
                if rule.blocks_catch() {
                    active_defenses.push(b.clone());
                }
            }
        }

        let mut stun_breaks: Vec<SkillCooldownSnapshot> = self
            .skills
            .values()
            .filter(|s| s.role == SkillRole::StunBreak)
            .map(|s| SkillCooldownSnapshot {
                name: s.name.clone(),
                remaining_charges: s.remaining_charges,
                max_charges: s.max_charges,
                next_ready_secs: s.next_ready_secs(now_ms),
            })
            .collect();
        stun_breaks.sort_by(|a, b| a.name.cmp(&b.name));

        let mut burst_skills: Vec<SkillCooldownSnapshot> = self
            .skills
            .values()
            .filter(|s| s.role == SkillRole::Burst)
            .map(|s| SkillCooldownSnapshot {
                name: s.name.clone(),
                remaining_charges: s.remaining_charges,
                max_charges: s.max_charges,
                next_ready_secs: s.next_ready_secs(now_ms),
            })
            .collect();
        burst_skills.sort_by(|a, b| a.name.cmp(&b.name));

        let compute_next_ready = |list: &[SkillCooldownSnapshot]| -> Option<f32> {
            if list.is_empty() {
                return None;
            }
            if list.iter().any(|s| s.remaining_charges > 0) {
                return Some(0.0);
            }
            list.iter()
                .map(|s| s.next_ready_secs)
                .fold(None, |acc: Option<f32>, v| {
                    Some(match acc {
                        Some(cur) => cur.min(v),
                        None => v,
                    })
                })
        };

        let next_stun_break_ready_secs = compute_next_ready(&stun_breaks);
        let next_burst_ready_secs = compute_next_ready(&burst_skills);
        let mark_label = self.mark.label().map(|s| s.to_string());
        let has_activity = !active_buffs.is_empty()
            || self
                .skills
                .values()
                .any(|s| s.remaining_charges < s.max_charges);

        EnemyStatusSnapshot {
            slot: self.slot,
            class_name: self.class_name.clone(),
            mark_label,
            has_activity,
            target_label: self.target_label(),
            active_buffs,
            active_bursts,
            active_defenses,
            stun_breaks,
            burst_skills,
            next_burst_ready_secs,
            next_stun_break_ready_secs,
            catchable: self.is_catchable(rules),
        }
    }
}

/// 整局 3v3 敌方状态追踪器。
#[derive(Debug, Clone)]
pub struct MatchBuffTracker {
    pub enemies: Vec<EnemyTracker>,
    pub debounce_frames: u8,
    pub alert_cooldown_ms: u64,
}

impl MatchBuffTracker {
    pub fn new(enemy_classes: &[String], rules: &BuffRulesFile) -> Self {
        let enemies = enemy_classes
            .iter()
            .enumerate()
            .map(|(i, cls)| EnemyTracker::new(i, cls.clone(), rules))
            .collect();
        Self {
            enemies,
            debounce_frames: 2,
            alert_cooldown_ms: 5_000,
        }
    }

    pub fn reset_match(&mut self, enemy_classes: &[String], rules: &BuffRulesFile) {
        self.enemies = enemy_classes
            .iter()
            .enumerate()
            .map(|(i, cls)| EnemyTracker::new(i, cls.clone(), rules))
            .collect();
    }

    pub fn apply_talents(&mut self, slot: usize, talents: Vec<String>, rules: &BuffRulesFile) {
        if let Some(enemy) = self.enemies.get_mut(slot) {
            enemy.apply_talents(talents, rules);
        }
    }

    pub fn update_frame(
        &mut self,
        now_ms: u64,
        rows: &[RowObservation],
        rules: &BuffRulesFile,
    ) -> Vec<VoiceAlert> {
        let mut all_alerts = Vec::new();
        for (enemy, obs) in self.enemies.iter_mut().zip(rows.iter()) {
            let mut row_alerts = enemy.update_frame(
                now_ms,
                obs,
                rules,
                self.debounce_frames,
                self.alert_cooldown_ms,
            );
            all_alerts.append(&mut row_alerts);
        }
        // 爆发提示排在抓死提示前面。
        all_alerts.sort_by(|a, b| b.kind.priority().cmp(&a.kind.priority()));
        all_alerts
    }

    pub fn snapshots(&self, now_ms: u64, rules: &BuffRulesFile) -> Vec<EnemyStatusSnapshot> {
        self.enemies
            .iter()
            .map(|e| e.snapshot(now_ms, rules))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_rules() -> BuffRulesFile {
        serde_json::from_str(
            r#"{
              "version": 1,
              "universal_defense_buffs": {
                "镇山河": { "icon": "1465.png", "tags": ["invuln"] }
              },
              "classes": {
                "藏剑": {
                  "skills": {
                    "啸日": { "role": "stun_break", "default_cd": 24, "default_charges": 2, "trigger_buffs": ["啸日"] }
                  },
                  "buffs": {
                    "莺鸣柳": { "icon": "2385.png", "tags": ["burst"] },
                    "啸日": { "icon": "2369.png", "tags": ["cc_immune"], "inferred_skill": "啸日" },
                    "泉凝月": { "icon": "2371.png", "tags": ["major_defense"] }
                  },
                  "talent_overrides": {}
                }
              }
            }"#,
        )
        .unwrap()
    }

    #[test]
    fn burst_triggers_after_debounce_and_uses_mark_or_class_fallback() {
        let rules = test_rules();
        let mut tracker = MatchBuffTracker::new(&["藏剑".to_string()], &rules);

        // 第 1 帧出现（未达到 2 帧防抖，不触发）
        let a1 = tracker.update_frame(
            1000,
            &[RowObservation {
                mark: TeamMark::Baiyun,
                detected_buffs: vec!["莺鸣柳".into()],
            }],
            &rules,
        );
        assert!(a1.is_empty());

        // 第 2 帧确认出现，触发「白云 开爆发」
        let a2 = tracker.update_frame(
            1200,
            &[RowObservation {
                mark: TeamMark::Baiyun,
                detected_buffs: vec!["莺鸣柳".into()],
            }],
            &rules,
        );
        assert_eq!(a2.len(), 1);
        assert_eq!(a2[0].full_text(), "白云 开爆发");
    }

    #[test]
    fn catchable_triggers_when_all_stun_break_charges_spent_and_protection_drops() {
        let rules = test_rules();
        let mut tracker = MatchBuffTracker::new(&["藏剑".to_string()], &rules);
        tracker.debounce_frames = 1;

        // 1. 交第 1 层啸日 -> 剩 1 层，不可抓
        let a = tracker.update_frame(
            1000,
            &[RowObservation {
                mark: TeamMark::None,
                detected_buffs: vec!["啸日".into()],
            }],
            &rules,
        );
        assert!(a.is_empty());
        assert!(!tracker.enemies[0].is_catchable(&rules));

        // 2. 啸日免控消失 -> 仍剩 1 层，不可抓
        let a = tracker.update_frame(9000, &[RowObservation::default()], &rules);
        assert!(a.is_empty());

        // 3. 交第 2 层啸日 + 挂镇山河 -> 0 层但有免控+无敌，不可抓
        let a = tracker.update_frame(
            10_000,
            &[RowObservation {
                mark: TeamMark::None,
                detected_buffs: vec!["啸日".into(), "镇山河".into()],
            }],
            &rules,
        );
        assert!(a.is_empty());

        // 4. 啸日消失但镇山河还在 -> 不可抓
        let a = tracker.update_frame(
            18_000,
            &[RowObservation {
                mark: TeamMark::None,
                detected_buffs: vec!["镇山河".into()],
            }],
            &rules,
        );
        assert!(a.is_empty());

        // 5. 镇山河消失（此时 1000+24000=25000 尚未转好）-> 触发「藏剑 可以抓死」（无标点降级心法名）
        let a = tracker.update_frame(20_000, &[RowObservation::default()], &rules);
        assert_eq!(a.len(), 1);
        assert_eq!(a[0].full_text(), "藏剑 可以抓死");

        // 6. t=26000 第 1 层啸日 CD 转好 -> 不再可抓
        tracker.update_frame(26_000, &[RowObservation::default()], &rules);
        assert!(!tracker.enemies[0].is_catchable(&rules));
    }
}
