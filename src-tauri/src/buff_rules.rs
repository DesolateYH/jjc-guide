use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::Path;

/// Buff 在 JJC 实时播报与抓死判定中的功能标签。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BuffTag {
    /// 爆发状态（上升沿触发「开爆发」播报）。
    Burst,
    /// 免控状态（存在期间不可抓死）。
    CcImmune,
    /// 大减伤/闪避/护盾（存在期间不可抓死）。
    MajorDefense,
    /// 无敌/不可选中（存在期间不可抓死）。
    Invuln,
}

impl BuffTag {
    /// 该标签是否阻止「可以抓死」判定。
    pub fn blocks_catch(self) -> bool {
        matches!(self, BuffTag::CcImmune | BuffTag::MajorDefense | BuffTag::Invuln)
    }
}

/// 技能在状态机中的角色。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SkillRole {
    /// 核心解控技能（所有 stun_break 充能归零是「可以抓死」的前提之一）。
    StunBreak,
    /// 核心爆发技能（用于追踪下一个爆发 CD）。
    Burst,
    /// 其他追踪技能（如大保命/外援，预留扩展）。
    Defense,
}

/// 单条可追踪技能的默认参数。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TrackedSkillRule {
    pub role: SkillRole,
    pub default_cd: f32,
    #[serde(default = "default_charges")]
    pub default_charges: u8,
    #[serde(default)]
    pub trigger_buffs: Vec<String>,
    /// 若该解控纯瞬发不留可见 Buff，标记为盲区以便保守判定。
    #[serde(default)]
    pub blind_spot: bool,
}

fn default_charges() -> u8 {
    1
}

/// 单条关键 PVP Buff 的匹配与语义规则。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TrackedBuffRule {
    /// 对应 `public/skills/` 或 `data/buff_icons/` 下的图标文件名（如 `"2369.png"`）。
    pub icon: String,
    /// 可选的附加图标变体（如技能图标与实际 Buff 图标不同：任驰骋 640.png vs 纵轻骑 641.png）。
    #[serde(default)]
    pub extra_icons: Vec<String>,
    #[serde(default)]
    pub tags: Vec<BuffTag>,
    /// 当该 Buff 出现上升沿时，反推消耗哪个技能的 1 层充能并开始计时。
    #[serde(default)]
    pub inferred_skill: Option<String>,
}

impl TrackedBuffRule {
    pub fn is_burst(&self) -> bool {
        self.tags.contains(&BuffTag::Burst)
    }

    pub fn blocks_catch(&self) -> bool {
        self.tags.iter().any(|t| t.blocks_catch())
    }
}

/// 奇穴对某项追踪技能的 CD / 充能层数修正。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TalentOverride {
    pub skill: String,
    #[serde(default)]
    pub cd_delta: f32,
    #[serde(default)]
    pub charges_delta: i8,
}

/// 单个心法的 Buff 与解控追踪规则。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ClassBuffRule {
    #[serde(default)]
    pub skills: HashMap<String, TrackedSkillRule>,
    #[serde(default)]
    pub buffs: HashMap<String, TrackedBuffRule>,
    #[serde(default)]
    pub talent_overrides: HashMap<String, TalentOverride>,
}

/// 顶层 `data/buff-rules.json` 文件结构。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct BuffRulesFile {
    #[serde(default = "default_version")]
    pub version: u32,
    /// 跨门派通用/外援保命 Buff（如镇山河、舍身、春泥、风袖、圣手等）。
    #[serde(default)]
    pub universal_defense_buffs: HashMap<String, TrackedBuffRule>,
    /// 按心法名索引的规则表。
    #[serde(default)]
    pub classes: HashMap<String, ClassBuffRule>,
}

fn default_version() -> u32 {
    1
}

/// 经奇穴修正后的生效技能参数。
#[derive(Debug, Clone, PartialEq)]
pub struct EffectiveSkill {
    pub name: String,
    pub role: SkillRole,
    pub cd_secs: f32,
    pub max_charges: u8,
    pub blind_spot: bool,
}

impl BuffRulesFile {
    /// 从 JSON 文件加载规则表。
    pub fn load_from_path(path: &Path) -> Result<Self, String> {
        let raw = std::fs::read_to_string(path)
            .map_err(|e| format!("读取 buff 规则表失败 ({}): {e}", path.display()))?;
        serde_json::from_str(&raw)
            .map_err(|e| format!("解析 buff 规则表失败 ({}): {e}", path.display()))
    }

    /// 计算某心法在给定已识别奇穴列表下的生效技能参数。
    pub fn effective_skills(&self, class_name: &str, active_talents: &[String]) -> Vec<EffectiveSkill> {
        let Some(class_rule) = self.classes.get(class_name) else {
            return Vec::new();
        };

        let mut cd_map: HashMap<&str, f32> = class_rule
            .skills
            .iter()
            .map(|(k, v)| (k.as_str(), v.default_cd))
            .collect();
        let mut charges_map: HashMap<&str, i16> = class_rule
            .skills
            .iter()
            .map(|(k, v)| (k.as_str(), v.default_charges as i16))
            .collect();

        for talent in active_talents {
            if let Some(ov) = class_rule.talent_overrides.get(talent) {
                if let Some(cd) = cd_map.get_mut(ov.skill.as_str()) {
                    *cd = (*cd + ov.cd_delta).max(1.0);
                }
                if let Some(ch) = charges_map.get_mut(ov.skill.as_str()) {
                    *ch = (*ch + ov.charges_delta as i16).clamp(1, 5);
                }
            }
        }

        let mut out: Vec<EffectiveSkill> = class_rule
            .skills
            .iter()
            .map(|(name, rule)| EffectiveSkill {
                name: name.clone(),
                role: rule.role,
                cd_secs: *cd_map.get(name.as_str()).unwrap_or(&rule.default_cd),
                max_charges: (*charges_map
                    .get(name.as_str())
                    .unwrap_or(&(rule.default_charges as i16))) as u8,
                blind_spot: rule.blind_spot,
            })
            .collect();
        out.sort_by(|a, b| a.name.cmp(&b.name));
        out
    }

    /// 查某心法（含通用外援）下某 Buff 名称对应的规则。
    /// 若 `class_name` 为空或「未知」（如木桩测试/5v5 未扫阵容），自动跨全门派回退查找。
    pub fn lookup_buff<'a>(&'a self, class_name: &str, buff_name: &str) -> Option<&'a TrackedBuffRule> {
        let trimmed = class_name.trim();
        if !trimmed.is_empty() && trimmed != "未知" {
            if let Some(class_rule) = self.classes.get(trimmed) {
                if let Some(b) = class_rule.buffs.get(buff_name) {
                    return Some(b);
                }
            }
        }
        if let Some(u) = self.universal_defense_buffs.get(buff_name) {
            return Some(u);
        }
        if trimmed.is_empty() || trimmed == "未知" {
            for class_rule in self.classes.values() {
                if let Some(b) = class_rule.buffs.get(buff_name) {
                    return Some(b);
                }
            }
        }
        None
    }

    /// 返回当前对局敌方 3 个心法所需加载的全部 Buff 模板（心法专属 + 通用外援），
    /// 去重后用于动态构建本局极小图标模板库。
    pub fn match_buff_templates(&self, enemy_classes: &[String]) -> Vec<(String, String)> {
        let mut seen: HashSet<String> = HashSet::new();
        let mut list: Vec<(String, String)> = Vec::new();

        for (name, rule) in &self.universal_defense_buffs {
            if seen.insert(name.clone()) {
                list.push((name.clone(), rule.icon.clone()));
            }
        }
        for cls in enemy_classes {
            if let Some(class_rule) = self.classes.get(cls) {
                for (name, rule) in &class_rule.buffs {
                    if seen.insert(name.clone()) {
                        list.push((name.clone(), rule.icon.clone()));
                    }
                }
            }
        }
        list.sort_by(|a, b| a.0.cmp(&b.0));
        list
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_rules() -> BuffRulesFile {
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
                    "啸日": { "icon": "2369.png", "tags": ["cc_immune"], "inferred_skill": "啸日" }
                  },
                  "talent_overrides": {
                    "测试减CD": { "skill": "啸日", "cd_delta": -4, "charges_delta": 1 }
                  }
                }
              }
            }"#,
        )
        .unwrap()
    }

    #[test]
    fn effective_skills_applies_talent_overrides() {
        let rules = sample_rules();
        let base = rules.effective_skills("藏剑", &[]);
        assert_eq!(base.len(), 1);
        assert_eq!(base[0].cd_secs, 24.0);
        assert_eq!(base[0].max_charges, 2);

        let boosted = rules.effective_skills("藏剑", &["测试减CD".to_string()]);
        assert_eq!(boosted[0].cd_secs, 20.0);
        assert_eq!(boosted[0].max_charges, 3);
    }

    #[test]
    fn match_buff_templates_scopes_to_enemy_classes_and_universal() {
        let rules = sample_rules();
        let tpls = rules.match_buff_templates(&["藏剑".to_string()]);
        let names: Vec<&str> = tpls.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(names, vec!["啸日", "莺鸣柳", "镇山河"]);
    }

    #[test]
    fn loads_real_repo_buff_rules_json() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .join("data")
            .join("buff-rules.json");
        if !path.is_file() {
            return;
        }
        let rules = BuffRulesFile::load_from_path(&path).expect("real buff-rules.json should parse");
        assert_eq!(rules.classes.len(), 25);
        assert!(rules.classes.contains_key("藏剑"));
        assert!(rules.classes.contains_key("奶歌"));
    }
}
