//! 保守的敌方阵容分类：只按「心法 -> 定位」做计数，不做概率猜测。
//!
//! 返回的字符串必须与 `data/matchups.json` 的 `enemy_type` 完全一致，
//! 否则 `GuideEngine::build` 命中不了成套攻略。

/// 每个己方预设组合对应的两名 DPS 心法；未登记的组合不参与内战判定。
const OWN_COMBO_DPS: [(&str, [&str; 2]); 3] = [
    ("策藏", ["天策", "藏剑"]),
    ("冰蓬", ["冰心", "蓬莱"]),
    ("策蓬", ["天策", "蓬莱"]),
];

const HEALERS: [&str; 5] = ["奶花", "奶秀", "奶药", "奶歌", "奶毒"];

const MELEE_DPS: [&str; 9] = [
    "天策",
    "藏剑",
    "太虚剑意",
    "霸刀",
    "蓬莱",
    "刀宗",
    "苍云",
    "丐帮",
    "明教",
];

const RANGED_DPS: [&str; 11] = [
    "段氏",
    "天罗",
    "无方",
    "冰心",
    "气纯",
    "莫问",
    "花间",
    "万灵",
    "毒经",
    "衍天",
    "惊羽",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Role {
    Healer,
    MeleeDps,
    RangedDps,
}

/// 心法名 -> 定位；不在表内（包括 OCR 的「未知」）一律视为不可分类。
fn role_of(name: &str) -> Option<Role> {
    let name = name.trim();
    if HEALERS.contains(&name) {
        Some(Role::Healer)
    } else if MELEE_DPS.contains(&name) {
        Some(Role::MeleeDps)
    } else if RANGED_DPS.contains(&name) {
        Some(Role::RangedDps)
    } else {
        None
    }
}

fn own_combo_dps(own_combo: &str) -> Option<[&'static str; 2]> {
    OWN_COMBO_DPS
        .iter()
        .find(|(key, _)| *key == own_combo.trim())
        .map(|(_, dps)| *dps)
}

/// 根据己方组合与三名敌方心法，保守推断 `matchups.json` 的 `enemy_type`。
///
/// 只有以下情况返回 `Some`：
/// - 恰好 3 名敌人，且每个名字都在角色表中；
/// - 敌方同时包含己方组合的两名 DPS（仅己方组合已知时）-> `内战`；
/// - 恰好 1 奶 + 2 近战 / 2 远程 / 1 近战 1 远程。
///
/// 其余情况（人数不对、有未知心法、0 奶或多奶、定位组合不明确）返回 `None`，
/// 由调用方回退到「未知」并走通用拼装，避免误判成套攻略。
pub fn classify_enemy_type(own_combo: &str, enemies: &[String]) -> Option<&'static str> {
    // 3v3 固定三个敌方槽位；不足 3 个通常是截图/识别失败，多出来的也不猜。
    if enemies.len() != 3 {
        return None;
    }

    let mut roles = Vec::with_capacity(3);
    for enemy in enemies {
        roles.push(role_of(enemy)?);
    }

    // 内战优先于奶位统计：只要敌方凑齐己方组合的两个 DPS 就视为镜像。
    if let Some(pair) = own_combo_dps(own_combo) {
        if pair
            .iter()
            .all(|dps| enemies.iter().any(|enemy| enemy.trim() == *dps))
        {
            return Some("内战");
        }
    }

    let healers = roles.iter().filter(|role| **role == Role::Healer).count();
    let melee = roles.iter().filter(|role| **role == Role::MeleeDps).count();
    let ranged = roles.iter().filter(|role| **role == Role::RangedDps).count();

    match (healers, melee, ranged) {
        (1, 2, 0) => Some("双近战菜刀"),
        (1, 0, 2) => Some("远程法刀 / 封内队"),
        (1, 1, 1) => Some("带奶控杀队"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn enemies(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| name.to_string()).collect()
    }

    #[test]
    fn cezang_mirror_is_inner_battle() {
        assert_eq!(
            classify_enemy_type("策藏", &enemies(&["天策", "藏剑", "奶秀"])),
            Some("内战")
        );
    }

    #[test]
    fn two_melee_with_one_healer_is_melee_team() {
        assert_eq!(
            classify_enemy_type("策藏", &enemies(&["天策", "霸刀", "奶花"])),
            Some("双近战菜刀")
        );
    }

    #[test]
    fn two_ranged_with_one_healer_is_ranged_team() {
        assert_eq!(
            classify_enemy_type("策藏", &enemies(&["冰心", "气纯", "奶歌"])),
            Some("远程法刀 / 封内队")
        );
    }

    #[test]
    fn one_melee_one_ranged_with_one_healer_is_control_team() {
        assert_eq!(
            classify_enemy_type("策藏", &enemies(&["天策", "冰心", "奶秀"])),
            Some("带奶控杀队")
        );
    }

    #[test]
    fn unknown_or_missing_enemy_is_none() {
        assert_eq!(
            classify_enemy_type("策藏", &enemies(&["未知", "藏剑", "奶秀"])),
            None
        );
        assert_eq!(
            classify_enemy_type("策藏", &enemies(&["天策", "未知", "未知"])),
            None
        );
        assert_eq!(
            classify_enemy_type("策藏", &enemies(&["天策", "某心法", "奶秀"])),
            None
        );
        assert_eq!(classify_enemy_type("策藏", &[]), None);
    }

    #[test]
    fn wrong_enemy_count_is_none() {
        assert_eq!(
            classify_enemy_type("策藏", &enemies(&["天策", "奶秀"])),
            None
        );
        // 人数检查先于内战：多出来的第 4 个敌人同样不猜。
        assert_eq!(
            classify_enemy_type("策藏", &enemies(&["天策", "藏剑", "奶秀", "冰心"])),
            None
        );
    }

    #[test]
    fn other_known_combos_also_detect_mirror() {
        assert_eq!(
            classify_enemy_type("冰蓬", &enemies(&["冰心", "蓬莱", "奶毒"])),
            Some("内战")
        );
        assert_eq!(
            classify_enemy_type("策蓬", &enemies(&["天策", "蓬莱", "奶歌"])),
            Some("内战")
        );
    }

    #[test]
    fn unknown_own_combo_never_triggers_inner_battle() {
        // 己方组合未知时，仍可按定位保守分类，但不能猜内战。
        assert_eq!(
            classify_enemy_type("", &enemies(&["天策", "藏剑", "奶秀"])),
            Some("双近战菜刀")
        );
    }

    #[test]
    fn zero_or_multiple_healers_is_none() {
        assert_eq!(
            classify_enemy_type("策藏", &enemies(&["霸刀", "气纯", "冰心"])),
            None
        );
        assert_eq!(
            classify_enemy_type("策藏", &enemies(&["天策", "奶秀", "奶歌"])),
            None
        );
    }

    #[test]
    fn role_table_covers_all_25_heart_methods_once() {
        assert_eq!(HEALERS.len() + MELEE_DPS.len() + RANGED_DPS.len(), 25);
        let mut all: Vec<&str> = HEALERS
            .iter()
            .chain(MELEE_DPS.iter())
            .chain(RANGED_DPS.iter())
            .copied()
            .collect();
        all.sort_unstable();
        let unique = all.len();
        all.dedup();
        assert_eq!(all.len(), unique, "role table contains duplicates");
        assert!(all.iter().all(|name| role_of(name).is_some()));
    }
}
