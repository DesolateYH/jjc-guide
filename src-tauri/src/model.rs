use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Point {
    /// 要点正文（已落库的中文文字）
    pub text: String,
    /// 出处 URL（链接仅作出处，原文已落文字）
    pub source: String,
    /// 时效标注，如 "旧赛季需复核" / "苍生赛季"
    pub freshness: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ComboGuide {
    pub key: String,                    // 策藏 / 冰蓬 / 策蓬
    pub name: String,
    /// 按 KB 小节标题分组的要点（标题如「一、组合定位与分工」「2.1 经典一波」）
    pub sections: Vec<GuideSection>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClassGuide {
    pub name: String,                   // 心法中文名
    pub grab_signals: Vec<Point>,       // 抓点信号
    pub burst: Vec<Point>,              // 爆发技能
    pub countered_by: Vec<Point>,       // 被克制/应对
    pub talents: Vec<Point>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MatchupGuide {
    pub own_combo: String,
    pub enemy_type: String,             // 双近战菜刀 / 法刀封内 / 带奶控杀 / 内战
    pub points: Vec<Point>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct GenericGuide {
    pub control_tiers: Vec<String>,
    pub heal_reduction_rules: Vec<String>,
    pub four_dimensions: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GuideCard {
    pub tier: String,                   // "成套攻略" | "通用拼装"
    pub own_combo: String,
    pub enemies: Vec<String>,
    pub enemy_type: String,
    pub sections: Vec<GuideSection>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GuideSection {
    pub title: String,
    pub points: Vec<Point>,
}

/// 一个敌方心法的奇穴识别结果；unknown_slots 为未命中槽数。
#[derive(Debug, Clone)]
pub struct TalentHit {
    pub class: String,
    pub talents: Vec<String>,
    pub unknown_slots: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TalentEntry {
    pub name: String,
    pub points: Vec<Point>,
}

/// talents.json 里一个心法桶：{"talents": [...]}。
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct TalentGuide {
    pub talents: Vec<TalentEntry>,
}
