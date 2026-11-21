use crate::model::*;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

// 拼装卡里各类要点的中文前缀；测试也复用这些常量。
const LABEL_GRAB: &str = "抓点：";
const LABEL_COUNTER: &str = "克制/应对：";
const LABEL_BURST: &str = "爆发：";
const LABEL_TALENT: &str = "奇穴：";
const LABEL_CONTROL: &str = "控制链：";
const LABEL_HEAL: &str = "减疗：";
const LABEL_FOUR: &str = "四维：";
const KNOWN_LABELS: [&str; 7] = [
    LABEL_GRAB,
    LABEL_COUNTER,
    LABEL_BURST,
    LABEL_TALENT,
    LABEL_CONTROL,
    LABEL_HEAL,
    LABEL_FOUR,
];

/// 若原文已带前缀（例如后续 KB 直接存了「抓点：」），先去掉，避免拼出重复标签。
fn strip_known_label(text: &str) -> &str {
    for label in KNOWN_LABELS {
        if let Some(rest) = text.strip_prefix(label) {
            return rest;
        }
    }
    text
}

/// 给一条要点加统一前缀。同一小节里展示文本完全相同的只保留一次；
/// source/freshness 原样保留。
fn add_labelled_point(
    out: &mut Vec<Point>,
    seen: &mut HashSet<String>,
    label: &str,
    text: &str,
    source: &str,
    freshness: &str,
) {
    let raw = strip_known_label(text).trim();
    if raw.is_empty() {
        return;
    }
    let text = format!("{label}{raw}");
    if seen.insert(text.clone()) {
        out.push(Point { text, source: source.into(), freshness: freshness.into() });
    }
}

fn add_class_bucket(out: &mut Vec<Point>, seen: &mut HashSet<String>, label: &str, points: &[Point]) {
    for p in points {
        add_labelled_point(out, seen, label, &p.text, &p.source, &p.freshness);
    }
}

/// 四个职业要点桶按优先级拼装：抓点 -> 克制/应对 -> 爆发 -> 奇穴。
fn class_points(c: &ClassGuide) -> Vec<Point> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    add_class_bucket(&mut out, &mut seen, LABEL_GRAB, &c.grab_signals);
    add_class_bucket(&mut out, &mut seen, LABEL_COUNTER, &c.countered_by);
    add_class_bucket(&mut out, &mut seen, LABEL_BURST, &c.burst);
    add_class_bucket(&mut out, &mut seen, LABEL_TALENT, &c.talents);
    out
}

fn add_generic_bucket(out: &mut Vec<Point>, seen: &mut HashSet<String>, label: &str, items: &[String]) {
    for item in items {
        add_labelled_point(out, seen, label, item, "", "");
    }
}

/// 通用框架：控制链 -> 减疗 -> 四维。
fn generic_points(g: &GenericGuide) -> Vec<Point> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    add_generic_bucket(&mut out, &mut seen, LABEL_CONTROL, &g.control_tiers);
    add_generic_bucket(&mut out, &mut seen, LABEL_HEAL, &g.heal_reduction_rules);
    add_generic_bucket(&mut out, &mut seen, LABEL_FOUR, &g.four_dimensions);
    out
}

pub struct GuideEngine {
    pub combos: HashMap<String, ComboGuide>,
    pub classes: HashMap<String, ClassGuide>,
    pub matchups: Vec<MatchupGuide>,
    pub generic: GenericGuide,
}

impl GuideEngine {
    pub fn load(data_dir: &str) -> Self {
        let rd = |n: &str| -> String { std::fs::read_to_string(PathBuf::from(data_dir).join(n)).expect("read data") };
        // combos.json 和 classes.json 都是「名称 -> 对象」的 map；matchups.json 是数组；generic.json 是对象。
        let combos: HashMap<String, ComboGuide> = serde_json::from_str(&rd("combos.json")).unwrap_or_default();
        let classes: HashMap<String, ClassGuide> = serde_json::from_str(&rd("classes.json")).unwrap_or_default();
        let matchups: Vec<MatchupGuide> = serde_json::from_str(&rd("matchups.json")).unwrap_or_default();
        let generic: GenericGuide = serde_json::from_str(&rd("generic.json")).unwrap_or_default();
        Self { combos, classes, matchups, generic }
    }

    /// 分层：命中成套组合且敌方类型有对应 matchup -> 成套；否则拼装。
    pub fn build(&self, own: &str, enemies: &[String], enemy_type: &str) -> GuideCard {
        let has_combo = self.combos.contains_key(own);
        let has_matchup = self.matchups.iter().any(|m| m.own_combo == own && m.enemy_type == enemy_type);
        if has_combo && has_matchup {
            let c = &self.combos[own];
            let mut sections = c.sections.clone();
            for m in self.matchups.iter().filter(|m| m.own_combo == own && m.enemy_type == enemy_type) {
                sections.push(GuideSection { title: format!("应对：{}", m.enemy_type), points: m.points.clone() });
            }
            GuideCard { tier: "成套攻略".into(), own_combo: own.into(), enemies: enemies.to_vec(), enemy_type: enemy_type.into(), sections }
        } else {
            let mut sections = vec![];
            if enemies.is_empty() {
                sections.push(GuideSection {
                    title: "敌方心法".into(),
                    points: vec![Point { text: "【暂缺】未识别到敌方心法".into(), source: String::new(), freshness: String::new() }],
                });
            }
            for e in enemies {
                if let Some(c) = self.classes.get(e) {
                    let mut pts = class_points(c);
                    if pts.is_empty() {
                        pts.push(Point { text: "【暂缺】KB 暂无该心法的抓点/克制细目".into(), source: String::new(), freshness: String::new() });
                    }
                    sections.push(GuideSection { title: format!("对 {} 的抓点/克制", e), points: pts });
                } else {
                    sections.push(GuideSection { title: format!("对 {} 的抓点/克制", e), points: vec![Point { text: "【暂缺】KB 无此心法条目".into(), source: String::new(), freshness: String::new() }] });
                }
            }
            let generic_pts = generic_points(&self.generic);
            if !generic_pts.is_empty() {
                sections.push(GuideSection { title: "通用框架".into(), points: generic_pts });
            }
            GuideCard { tier: "通用拼装（非成套攻略）".into(), own_combo: own.into(), enemies: enemies.to_vec(), enemy_type: enemy_type.into(), sections }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pt(t: &str) -> Point {
        Point { text: t.into(), source: "s".into(), freshness: "旧赛季需复核".into() }
    }

    fn engine() -> GuideEngine {
        let mut combos = HashMap::new();
        combos.insert("策藏".into(), ComboGuide {
            key: "策藏".into(),
            name: "策藏".into(),
            sections: vec![
                GuideSection { title: "组合定位".into(), points: vec![pt("定位")] },
                GuideSection { title: "起手连招".into(), points: vec![pt("起手")] },
            ],
        });
        let mut classes = HashMap::new();
        classes.insert("天策".into(), ClassGuide {
            name: "天策".into(),
            grab_signals: vec![pt("突进抓点")],
            burst: vec![pt("上马爆发")],
            countered_by: vec![pt("被控拆火")],
            talents: vec![pt("奇穴方向")],
        });
        GuideEngine {
            combos,
            classes,
            matchups: vec![MatchupGuide {
                own_combo: "策藏".into(),
                enemy_type: "双近战菜刀".into(),
                points: vec![pt("压天策")],
            }],
            generic: GenericGuide {
                control_tiers: vec!["控制链内容".into()],
                heal_reduction_rules: vec!["减疗内容".into()],
                four_dimensions: vec!["控制生存压制爆发".into()],
            },
        }
    }

    fn section<'a>(card: &'a GuideCard, needle: &str) -> &'a GuideSection {
        card.sections
            .iter()
            .find(|s| s.title.contains(needle))
            .unwrap_or_else(|| panic!("missing section containing {needle}"))
    }

    #[test]
    fn hit_combo_uses_complete_guide() {
        let card = engine().build("策藏", &["天策".into()], "双近战菜刀");
        assert_eq!(card.tier, "成套攻略");
        assert!(card.sections.iter().any(|s| s.title == "组合定位"));
        assert!(card.sections.iter().any(|s| s.title == "应对：双近战菜刀"));
        // 成套路径不拼装单职业/通用框架要点。
        assert!(!card.sections.iter().any(|s| s.title == "通用框架"));
    }

    #[test]
    fn miss_combo_falls_back_to_assembly() {
        let card = engine().build("冰蓬", &["天策".into()], "未知");
        assert_eq!(card.tier, "通用拼装（非成套攻略）");
        assert!(card.sections.iter().any(|s| s.title.contains("对 天策")));
    }

    #[test]
    fn fallback_includes_all_class_buckets_in_priority_order() {
        let card = engine().build("冰蓬", &["天策".into()], "未知");
        let sec = section(&card, "对 天策");
        let texts: Vec<&str> = sec.points.iter().map(|p| p.text.as_str()).collect();
        assert_eq!(
            texts,
            vec![
                "抓点：突进抓点",
                "克制/应对：被控拆火",
                "爆发：上马爆发",
                "奇穴：奇穴方向",
            ]
        );
        // 标签只改展示文本，出处与时效原样保留。
        assert!(sec.points.iter().all(|p| p.source == "s" && p.freshness == "旧赛季需复核"));
    }

    #[test]
    fn fallback_generic_framework_includes_control_heal_and_four_dimensions() {
        let card = engine().build("冰蓬", &["天策".into()], "未知");
        let generic: Vec<&GuideSection> = card.sections.iter().filter(|s| s.title == "通用框架").collect();
        assert_eq!(generic.len(), 1, "should have exactly one generic framework section");
        let texts: Vec<&str> = generic[0].points.iter().map(|p| p.text.as_str()).collect();
        assert_eq!(
            texts,
            vec!["控制链：控制链内容", "减疗：减疗内容", "四维：控制生存压制爆发"]
        );
        assert!(generic[0].points.iter().all(|p| p.source.is_empty() && p.freshness.is_empty()));
    }

    #[test]
    fn empty_enemies_marks_placeholder_and_keeps_generic() {
        let card = engine().build("冰蓬", &[], "未知");
        assert_eq!(card.tier, "通用拼装（非成套攻略）");
        let sec = section(&card, "敌方心法");
        assert_eq!(sec.points.len(), 1);
        assert_eq!(sec.points[0].text, "【暂缺】未识别到敌方心法");
        assert!(card.sections.iter().any(|s| s.title == "通用框架"));
    }

    #[test]
    fn known_class_with_empty_buckets_keeps_placeholder() {
        let mut e = engine();
        e.classes.insert("空门".into(), ClassGuide {
            name: "空门".into(),
            grab_signals: vec![],
            burst: vec![],
            countered_by: vec![],
            talents: vec![],
        });
        let card = e.build("冰蓬", &["空门".into()], "未知");
        let sec = section(&card, "对 空门");
        assert_eq!(sec.points.len(), 1);
        assert_eq!(sec.points[0].text, "【暂缺】KB 暂无该心法的抓点/克制细目");
    }

    #[test]
    fn missing_class_marked_placeholder() {
        let card = engine().build("冰蓬", &["未知心法".into()], "未知");
        let sec = section(&card, "对 未知心法");
        assert_eq!(sec.points.len(), 1);
        assert_eq!(sec.points[0].text, "【暂缺】KB 无此心法条目");
    }

    #[test]
    fn fallback_deduplicates_same_display_text_within_section() {
        let mut e = engine();
        {
            let c = e.classes.get_mut("天策").unwrap();
            c.grab_signals = vec![pt("重复要点"), pt("重复要点")];
            c.countered_by = vec![pt("重复要点")];
            c.burst = vec![pt("重复要点")];
            c.talents = vec![pt("重复要点")];
        }
        let card = e.build("冰蓬", &["天策".into()], "未知");
        let sec = section(&card, "对 天策");
        let texts: Vec<&str> = sec.points.iter().map(|p| p.text.as_str()).collect();
        // 同桶重复只留一条；不同标签属于不同展示文本。
        assert_eq!(
            texts,
            vec![
                "抓点：重复要点",
                "克制/应对：重复要点",
                "爆发：重复要点",
                "奇穴：重复要点",
            ]
        );
    }

    #[test]
    fn fallback_points_carry_exactly_one_label() {
        let mut e = engine();
        e.classes.get_mut("天策").unwrap().burst = vec![pt("抓点：已带前缀的爆发")];
        let card = e.build("冰蓬", &["天策".into()], "未知");
        let sec = section(&card, "对 天策");
        let burst = sec.points.iter().find(|p| p.text.contains("已带前缀的爆发")).expect("burst point");
        assert_eq!(burst.text, "爆发：已带前缀的爆发");

        let mut seen = HashSet::new();
        for p in &sec.points {
            let label_count = KNOWN_LABELS.iter().filter(|label| p.text.starts_with(*label)).count();
            assert_eq!(label_count, 1, "point should carry exactly one label: {}", p.text);
            assert!(seen.insert(p.text.clone()), "duplicate point text: {}", p.text);
        }
    }

    #[test]
    fn empty_generic_framework_is_not_emitted() {
        let mut e = engine();
        e.generic = GenericGuide::default();
        let card = e.build("冰蓬", &["天策".into()], "未知");
        assert!(!card.sections.iter().any(|s| s.title == "通用框架"));
    }
}
