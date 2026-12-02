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
/// 单个奇穴在小节内最多展示的要点数（实测 p50=1、max=15；单桶 >5 者 15 个奇穴、
/// 并集 >5 者 86 个——11A 净化后 32）。cap 作用于心法桶 ∪ 综合桶的并集之后。
const MAX_POINTS_PER_TALENT: usize = 5;
/// 单条要点最大字符数（实测 p50=129、p90=256、max=817；>160 的 881/3427）。
const MAX_POINT_CHARS: usize = 160;

/// 按字符数截断（中文安全），超限加省略号。
/// 截断点可能落在 markdown 链接 `[S1](url)` 或未闭合的 【「（( 中间，
/// 截出半截 `](` / 悬空开括号后 cleanPointText 救不回来 → 先退回安全边界。
fn truncate_point(text: &str) -> String {
    if text.chars().count() <= MAX_POINT_CHARS {
        return text.to_string();
    }
    let chars: Vec<char> = text.chars().take(MAX_POINT_CHARS).collect();
    let mut cut = chars.len();
    // 括号回退循环到 cut 不再变化（不动点）：一轮按序回退会缩短切片，可能重新
    // 暴露先前已闭合的开括号（交叉嵌套 如 【…「…】），必须重查。每轮 cut 只会
    // 严格减小或不变（回退下标恒 < cut），故必然终止；回退点为 0 时不回退——
    // 宁可保留原截断，也不产出空/仅省略号的正文。
    loop {
        let mut next = cut;
        // 1) 半截链接：切片里有未闭合的 `[`（含结尾停在 `[...`）→ 退回它之前。
        if let Some(i) = last_unclosed(&chars[..next], '[', ']') {
            if i > 0 {
                next = i;
            }
        }
        // 2) 再逐个检查开括号：结尾停在未闭合的 【「（( 里也退回它之前。
        for (open, close) in [('【', '】'), ('「', '」'), ('（', '）'), ('(', ')')] {
            if let Some(i) = last_unclosed(&chars[..next], open, close) {
                if i > 0 {
                    next = i;
                }
            }
        }
        if next == cut {
            break;
        }
        cut = next;
    }
    let mut s: String = chars[..cut].iter().collect();
    s.push('…');
    s
}

/// `s` 中最后一个未闭合的 `open`（与 `close` 栈式配对）的下标；全部闭合返回 None。
fn last_unclosed(s: &[char], open: char, close: char) -> Option<usize> {
    let mut stack: Vec<usize> = Vec::new();
    for (i, c) in s.iter().enumerate() {
        if *c == open {
            stack.push(i);
        } else if *c == close {
            stack.pop();
        }
    }
    stack.pop()
}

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
    pub talents: HashMap<String, TalentGuide>,
}

impl GuideEngine {
    pub fn load(data_dir: &str) -> Self {
        let rd = |n: &str| -> String { std::fs::read_to_string(PathBuf::from(data_dir).join(n)).expect("read data") };
        // combos.json 和 classes.json 都是「名称 -> 对象」的 map；matchups.json 是数组；generic.json 是对象。
        let combos: HashMap<String, ComboGuide> = serde_json::from_str(&rd("combos.json")).unwrap_or_default();
        let classes: HashMap<String, ClassGuide> = serde_json::from_str(&rd("classes.json")).unwrap_or_default();
        let matchups: Vec<MatchupGuide> = serde_json::from_str(&rd("matchups.json")).unwrap_or_default();
        let generic: GenericGuide = serde_json::from_str(&rd("generic.json")).unwrap_or_default();
        // 缺失：静默降级（spec §8）；损坏：stderr 打日志便于 Task 11 排查，仍降级不报错。
        let talents: HashMap<String, TalentGuide> =
            match std::fs::read_to_string(PathBuf::from(data_dir).join("talents.json")) {
                Ok(s) => serde_json::from_str(&s).unwrap_or_else(|e| {
                    eprintln!("[jjc-guide] talents.json 解析失败，奇穴应对降级为【暂缺】：{e}");
                    HashMap::new()
                }),
                Err(_) => HashMap::new(),
            };
        Self { combos, classes, matchups, generic, talents }
    }

    /// 分层：命中成套组合且敌方类型有对应 matchup -> 成套；否则拼装。
    pub fn build(&self, own: &str, enemies: &[String], enemy_type: &str) -> GuideCard {
        self.build_with_talents(own, enemies, enemy_type, &[])
    }

    /// 在 build 基础上把「对方奇穴针对性应对」小节插到最前（spec §6）。
    /// hits 的入参顺序不作保证（assigned 是 retain+push 的「重归属移到末尾」序，
    /// Task 4 测试已固化该序）——**生成小节前按 `enemies` 参数顺序重排 hits**，
    /// 使归属纠正动作不改变攻略卡的分组先后（质量评审 Task 4 Rec #4）。
    /// hits 为空时与 build 完全一致。
    pub fn build_with_talents(
        &self,
        own: &str,
        enemies: &[String],
        enemy_type: &str,
        hits: &[TalentHit],
    ) -> GuideCard {
        let mut card = self.build_inner(own, enemies, enemy_type);
        if hits.is_empty() {
            return card;
        }
        // 按 enemies 顺序重排（稳定排序；不在 enemies 中的防御性地排到末尾）。
        let mut ordered = hits.to_vec();
        ordered.sort_by_key(|h| {
            enemies.iter().position(|e| *e == h.class).unwrap_or(usize::MAX)
        });
        let section = self.talent_section(&ordered);
        // 兜底：hits 非空但全是空组时（守卫 continue），整节无点，不插入小节。
        if !section.points.is_empty() {
            card.sections.insert(0, section);
        }
        card
    }

    /// 查询一个心法下某个奇穴的应对要点：心法桶与「综合」桶取**并集**（心法桶在前），
    /// 综合桶对所有心法生效（spec §4）。缺失返回空 vec，由调用方降级为【暂缺】。
    pub fn talent_points(&self, class_name: &str, talent_name: &str) -> Vec<Point> {
        let mut out = Vec::new();
        let mut seen = HashSet::new();
        for key in [class_name, "综合"] {
            if let Some(guide) = self.talents.get(key) {
                if let Some(entry) = guide.talents.iter().find(|e| e.name == talent_name) {
                    for p in &entry.points {
                        if seen.insert(p.text.clone()) {
                            out.push(p.clone());
                        }
                    }
                }
            }
        }
        out
    }

    fn talent_section(&self, hits: &[TalentHit]) -> GuideSection {
        // 不能复用 add_labelled_point：它会 strip_known_label 吃掉正文自带的
        // 「奇穴：」「爆发：」前缀（data/talents.json 实有 6+2 条），且奇穴正文不加标签。
        fn push(points: &mut Vec<Point>, seen: &mut HashSet<String>, p: Point) {
            if seen.insert(p.text.clone()) {
                points.push(p);
            }
        }
        let mut points: Vec<Point> = Vec::new();
        for hit in hits {
            if hit.talents.is_empty() && hit.unknown_slots == 0 {
                continue; // 空组不产出悬空组头（assign 上游已拦零识别，防 API 直调）
            }
            // 去重按组作用域：每个敌人的组自含 seen，否则第二个敌人的
            // 【未知槽位】/同文本要点会被第一个组吞掉（质量评审真 bug）。
            let mut seen: HashSet<String> = HashSet::new();
            push(
                &mut points,
                &mut seen,
                Point {
                    text: format!("对 {} 的奇穴应对：", hit.class),
                    source: String::new(),
                    freshness: String::new(),
                },
            );
            for name in &hit.talents {
                let bracketed = format!("【{name}】");
                let found = self.talent_points(&hit.class, name);
                if found.is_empty() {
                    push(
                        &mut points,
                        &mut seen,
                        Point {
                            text: format!("{bracketed}：【暂缺】KB 无该奇穴应对条目"),
                            source: String::new(),
                            freshness: String::new(),
                        },
                    );
                    continue;
                }
                // cap + 截断只作用于本奇穴的要点行；组头、【暂缺】占位、
                // unknown_slots 行不走这里（它们本来就短）。
                for p in found.into_iter().take(MAX_POINTS_PER_TALENT) {
                    // 用 starts_with 判「这条要点已归属该奇穴」：中部提及没有
                    // 任何归属标记，平坦分组下前缀是唯一归属信号（控制器裁决）。
                    let text = if p.text.starts_with(&bracketed) {
                        p.text.clone()
                    } else {
                        format!("{bracketed}{}", p.text)
                    };
                    push(
                        &mut points,
                        &mut seen,
                        Point { text: truncate_point(&text), source: p.source.clone(), freshness: p.freshness.clone() },
                    );
                }
            }
            if hit.unknown_slots > 0 {
                let text = if hit.unknown_slots == 1 {
                    "【未知槽位】：识别未命中 → 该层应对【暂缺】".to_string()
                } else {
                    format!("【未知槽位】×{}：识别未命中 → 该层应对【暂缺】", hit.unknown_slots)
                };
                push(
                    &mut points,
                    &mut seen,
                    Point { text, source: String::new(), freshness: String::new() },
                );
            }
        }
        GuideSection { title: "对方奇穴针对性应对".into(), points }
    }

    fn build_inner(&self, own: &str, enemies: &[String], enemy_type: &str) -> GuideCard {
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
            talents: HashMap::new(),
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

    fn engine_with_talents() -> GuideEngine {
        let mut e = engine();
        e.talents.insert(
            "天策".into(),
            TalentGuide {
                talents: vec![TalentEntry {
                    name: "青阳".into(),
                    points: vec![Point {
                        text: "灭在奇穴【青阳】支持下有 5s 免控。".into(),
                        source: "https://example.com/q".into(),
                        freshness: "苍生赛季".into(),
                    }],
                }],
            },
        );
        e.talents.insert(
            "综合".into(),
            TalentGuide {
                talents: vec![
                    TalentEntry {
                        name: "青阳".into(),
                        points: vec![Point {
                            text: "综合侧青阳要点".into(),
                            source: "https://example.com/zy".into(),
                            freshness: "苍生赛季".into(),
                        }],
                    },
                    TalentEntry {
                        name: "承华".into(),
                        points: vec![pt("没点承华时要么带免控要么解掉剑气")],
                    },
                ],
            },
        );
        e
    }

    fn hit(class: &str, talents: &[&str], unknown: usize) -> TalentHit {
        TalentHit {
            class: class.into(),
            talents: talents.iter().map(|s| s.to_string()).collect(),
            unknown_slots: unknown,
        }
    }

    #[test]
    fn talent_hits_reorder_follows_enemies_not_assignment() {
        // 传入顺序与 enemies 相反（模拟「重归属移到 assigned 末尾」后的乱序 hits）：
        // 小节分组仍须按 enemies 顺序（质量评审 Task 4 Rec #4）。
        let e = engine_with_talents();
        let hits = vec![
            hit("藏剑", &["探梅"], 0),   // 故意先传 enemies 里靠后的
            hit("天策", &["青阳"], 0),
        ];
        let card = e.build_with_talents("策藏", &["天策".into(), "藏剑".into()], "未知", &hits);
        let sec = section(&card, "对方奇穴针对性应对");
        let texts: Vec<&str> = sec.points.iter().map(|p| p.text.as_str()).collect();
        let tian = texts.iter().position(|t| *t == "对 天策 的奇穴应对：").expect("天策组头");
        let cang = texts.iter().position(|t| *t == "对 藏剑 的奇穴应对：").expect("藏剑组头");
        assert!(tian < cang, "分组必须按 enemies 顺序：天策({tian}) 应先于藏剑({cang})");
    }

    #[test]
    fn talent_section_inserted_first_in_both_tiers() {
        // 成套路径
        let card = engine_with_talents().build_with_talents(
            "策藏",
            &["天策".into()],
            "双近战菜刀",
            &[hit("天策", &["青阳"], 0)],
        );
        assert_eq!(card.tier, "成套攻略");
        assert_eq!(card.sections[0].title, "对方奇穴针对性应对");
        assert_eq!(card.sections[1].title, "组合定位", "原 sections 顺序不得被打乱");

        // 通用拼装路径
        let card = engine_with_talents().build_with_talents(
            "冰蓬",
            &["天策".into()],
            "未知",
            &[hit("天策", &["青阳"], 0)],
        );
        assert_eq!(card.sections[0].title, "对方奇穴针对性应对");
        assert_eq!(card.sections[1].title, "对 天策 的抓点/克制");
    }

    #[test]
    fn no_hits_means_no_talent_section() {
        // 从未按过热键 B：行为与现状完全一致（spec §6）。
        let with_empty = engine_with_talents().build_with_talents(
            "策藏", &["天策".into()], "双近战菜刀", &[],
        );
        let plain = engine_with_talents().build("策藏", &["天策".into()], "双近战菜刀");
        assert_eq!(with_empty.sections.len(), plain.sections.len());
        assert!(!with_empty.sections.iter().any(|s| s.title == "对方奇穴针对性应对"));
        assert!(!engine().build("策藏", &["天策".into()], "双近战菜刀")
            .sections
            .iter()
            .any(|s| s.title == "对方奇穴针对性应对"));
    }

    #[test]
    fn talent_section_content_and_placeholders() {
        let card = engine_with_talents().build_with_talents(
            "冰蓬",
            &["天策".into()],
            "未知",
            &[hit("天策", &["青阳", "无此奇穴"], 2)],
        );
        let sec = section(&card, "对方奇穴针对性应对");
        let texts: Vec<&str> = sec.points.iter().map(|p| p.text.as_str()).collect();
        assert_eq!(texts[0], "对 天策 的奇穴应对：");
        // KB 原文中部提及【青阳】，starts_with 判 false → 加前缀（控制器裁决的预期代价，
        // 形成双提及；source/freshness 原样保留）。
        let ky = sec.points.iter().find(|p| p.text.contains("青阳")).unwrap();
        assert_eq!(ky.text, "【青阳】灭在奇穴【青阳】支持下有 5s 免控。");
        assert_eq!(ky.source, "https://example.com/q");
        assert_eq!(ky.freshness, "苍生赛季");
        // 无 KB 条目：保留奇穴名 + 【暂缺】（spec §6）。
        assert!(texts.iter().any(|t| t.contains("【无此奇穴】") && t.contains("【暂缺】")));
        // 未命中槽：占位一条，多槽合并计数。
        assert!(texts.iter().any(|t| t.contains("【未知槽位】") && t.contains("×2")));
        assert!(texts.iter().any(|t| t.contains("【暂缺】")));
        // unknown = 1：精确文案，不带 ×（只锁 ×2 不够）。
        let one = engine_with_talents().build_with_talents(
            "冰蓬",
            &["天策".into()],
            "未知",
            &[hit("天策", &[], 1)],
        );
        let one_sec = section(&one, "对方奇穴针对性应对");
        assert!(
            one_sec
                .points
                .iter()
                .any(|p| p.text == "【未知槽位】：识别未命中 → 该层应对【暂缺】"),
            "unknown=1 必须精确等于无 × 文案"
        );
        assert!(!one_sec.points.iter().any(|p| p.text.contains('×')));
    }

    #[test]
    fn talent_points_falls_back_to_comprehensive_bucket() {
        let e = engine_with_talents();
        // 「综合」桶对任意心法生效（spec §4）。
        let pts = e.talent_points("冰心", "承华");
        assert_eq!(pts.len(), 1);
        assert!(pts[0].text.contains("没点承华"));
        // 缺失静默降级，不报错。
        assert!(e.talent_points("天策", "不存在的奇穴").is_empty());
        assert!(GuideEngine { talents: HashMap::new(), ..engine() }
            .talent_points("天策", "青阳")
            .is_empty());
    }

    #[test]
    fn talent_points_unions_class_and_comprehensive_bucket() {
        // spec §4 是并集（心法桶 ∪ 综合桶，心法在前），不是 fallback：
        // 「青阳」在两桶各有不同文本，两边都必须返回。
        let e = engine_with_talents();
        let pts = e.talent_points("天策", "青阳");
        assert_eq!(pts.len(), 2, "并集：心法桶与综合桶的要点都要返回");
        assert_eq!(pts[0].text, "灭在奇穴【青阳】支持下有 5s 免控。", "心法桶那条在前");
        assert_eq!(pts[1].text, "综合侧青阳要点", "综合桶那条随后");
        assert_eq!(pts[1].source, "https://example.com/zy");
        assert_eq!(pts[1].freshness, "苍生赛季");
        // 顺序对调（综合在前）或丢桶（只查综合 / 心法命中就 shadow 综合）都算回归。
    }

    #[test]
    fn talent_section_prefixes_points_without_bracket() {
        // 正文不含【奇穴名】时走 format!("{bracketed}{}") 追加前缀分支（生产主力路径）。
        let card = engine_with_talents().build_with_talents(
            "冰蓬",
            &["天策".into()],
            "未知",
            &[hit("天策", &["承华"], 0)],
        );
        let sec = section(&card, "对方奇穴针对性应对");
        let p = sec.points.iter().find(|p| p.text.contains("承华")).expect("承华要点");
        assert_eq!(p.text, "【承华】没点承华时要么带免控要么解掉剑气");
    }

    #[test]
    fn talent_section_dedupes_same_text() {
        let mut e = engine_with_talents();
        {
            let g = e.talents.get_mut("天策").unwrap();
            g.talents[0].points.push(Point {
                text: "灭在奇穴【青阳】支持下有 5s 免控。".into(),
                source: "https://other".into(),
                freshness: "旧赛季需复核".into(),
            });
        }
        let card = e.build_with_talents(
            "冰蓬", &["天策".into()], "未知",
            &[hit("天策", &["青阳", "青阳"], 0)],
        );
        let sec = section(&card, "对方奇穴针对性应对");
        // 只数心法桶那条同文本（并集下综合桶的青阳是另一条不同文本，不参与去重计数）。
        // starts_with 裁决连带：原文中部提及【青阳】→ 判 false → 加前缀，期望文本随之带前缀。
        let count = sec
            .points
            .iter()
            .filter(|p| p.text == "【青阳】灭在奇穴【青阳】支持下有 5s 免控。")
            .count();
        assert_eq!(count, 1, "同文本只保留一次（沿用 add_labelled_point 去重语义）");
        let union = sec.points.iter().filter(|p| p.text.contains("综合侧青阳要点")).count();
        assert_eq!(union, 1, "综合桶那条也只出现一次");
    }

    #[test]
    fn talents_json_missing_load_degrades() {
        // talents.json 缺失：load 不 panic，talents 为空（spec §8）。
        let dir = std::env::temp_dir().join(format!("jjc-no-talents-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for f in ["combos.json", "classes.json", "matchups.json", "generic.json"] {
            std::fs::write(dir.join(f), "{}").unwrap();
        }
        let e = GuideEngine::load(dir.to_str().unwrap());
        assert!(e.talents.is_empty());
        let card = e.build_with_talents(
            "冰蓬", &["天策".into()], "未知",
            &[hit("天策", &["青阳"], 0)],
        );
        let sec = section(&card, "对方奇穴针对性应对");
        assert!(sec.points.iter().any(|p| p.text.contains("【暂缺】")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn two_classes_each_keep_their_own_unknown_slot_line() {
        let card = engine_with_talents().build_with_talents(
            "策藏",
            &["天策".into(), "藏剑".into()],
            "未知",
            &[hit("天策", &["青阳"], 1), hit("藏剑", &["探梅"], 1)],
        );
        let sec = section(&card, "对方奇穴针对性应对");
        let texts: Vec<&str> = sec.points.iter().map(|p| p.text.as_str()).collect();
        let tian = texts.iter().position(|t| *t == "对 天策 的奇穴应对：").expect("天策组头");
        let cang = texts.iter().position(|t| *t == "对 藏剑 的奇穴应对：").expect("藏剑组头");
        assert!(tian < cang, "组头按 enemies 顺序");
        assert_eq!(
            texts.iter().filter(|t| t.starts_with("【未知槽位】")).count(),
            2,
            "每组必须自带占位行——section 级去重曾吞掉第二个（评审真 bug）"
        );
    }

    #[test]
    fn corrupt_talents_json_degrades_to_empty() {
        let dir = std::env::temp_dir().join(format!("jjc-corrupt-talents-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for f in ["combos.json", "classes.json", "matchups.json", "generic.json"] {
            std::fs::write(dir.join(f), "{}").unwrap();
        }
        std::fs::write(dir.join("talents.json"), "{ not valid json").unwrap();
        let e = GuideEngine::load(dir.to_str().unwrap());
        assert!(e.talents.is_empty(), "损坏必须降级为空，不 panic");
        let card = e.build_with_talents("冰蓬", &["天策".into()], "未知", &[hit("天策", &["青阳"], 0)]);
        assert!(section(&card, "对方奇穴针对性应对").points.iter().any(|p| p.text.contains("【暂缺】")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn empty_hit_group_emits_no_dangling_header() {
        // 全空 hits（无奇穴、无未知槽）：不产出小节（空组守卫 + 空节兜底）。
        let card = engine_with_talents().build_with_talents(
            "冰蓬",
            &["天策".into()],
            "未知",
            &[hit("天策", &[], 0)],
        );
        assert!(
            !card.sections.iter().any(|s| s.title == "对方奇穴针对性应对"),
            "空组不得产出悬空组头"
        );
        // 混入空组：有内容组照常产出，空组自己的组头不出现。
        let card = engine_with_talents().build_with_talents(
            "策藏",
            &["天策".into(), "藏剑".into()],
            "未知",
            &[hit("天策", &["青阳"], 1), hit("藏剑", &[], 0)],
        );
        let texts: Vec<&str> = section(&card, "对方奇穴针对性应对")
            .points
            .iter()
            .map(|p| p.text.as_str())
            .collect();
        assert!(texts.contains(&"对 天策 的奇穴应对："));
        assert!(
            !texts.contains(&"对 藏剑 的奇穴应对："),
            "空组的悬空组头不得出现"
        );
    }

    #[test]
    fn cross_bucket_duplicate_text_kept_once() {
        // 同一段文本同时在心法桶与综合桶（真实数据 492 条 (奇穴名,text) 跨桶重复）：
        // talent_points 并集必须去重，且保留先到的心法桶那条。
        let mut e = engine_with_talents();
        {
            let g = e.talents.get_mut("天策").unwrap();
            g.talents[0].points.push(Point {
                text: "跨桶同文要点".into(),
                source: "https://example.com/class-side".into(),
                freshness: "苍生赛季".into(),
            });
        }
        {
            let g = e.talents.get_mut("综合").unwrap();
            g.talents[0].points.push(Point {
                text: "跨桶同文要点".into(),
                source: "https://example.com/generic-side".into(),
                freshness: "旧赛季需复核".into(),
            });
        }
        let pts = e.talent_points("天策", "青阳");
        assert_eq!(
            pts.iter().filter(|p| p.text == "跨桶同文要点").count(),
            1,
            "心法桶与综合桶同文本只保留一次"
        );
        assert_eq!(
            pts.iter().find(|p| p.text == "跨桶同文要点").unwrap().source,
            "https://example.com/class-side",
            "保留心法桶那条（并集顺序：心法桶在前）"
        );
    }

    #[test]
    fn phantom_class_group_sorted_to_the_end() {
        // class 不在 enemies 里 → 排序键 usize::MAX → 垫底（不是按输入序或 0）。
        let card = engine_with_talents().build_with_talents(
            "策藏",
            &["天策".into(), "藏剑".into()],
            "未知",
            &[hit("不存在的门派", &["探梅"], 0), hit("天策", &["青阳"], 0)],
        );
        let texts: Vec<&str> = section(&card, "对方奇穴针对性应对")
            .points
            .iter()
            .map(|p| p.text.as_str())
            .collect();
        let tian = texts.iter().position(|t| *t == "对 天策 的奇穴应对：").expect("天策组头");
        let phantom = texts
            .iter()
            .position(|t| *t == "对 不存在的门派 的奇穴应对：")
            .expect("幻影组头");
        assert!(phantom > tian, "幻影组必须排在正常组之后");
        let last_header = texts
            .iter()
            .rposition(|t| t.starts_with("对 ") && t.ends_with(" 的奇穴应对："))
            .expect("至少一个组头");
        assert_eq!(
            texts[last_header], "对 不存在的门派 的奇穴应对：",
            "幻影组头必须是最后一个组头"
        );
    }

    #[test]
    fn already_bracketed_point_keeps_text_without_double_prefix() {
        // starts_with 的 true 分支：正文已以自身【奇穴名】开头 → 原样保留，
        // 否则会渲染成 【X】【X】…（真实数据 77 条以自身名字开头）。
        let mut e = engine_with_talents();
        {
            let g = e.talents.get_mut("天策").unwrap();
            g.talents[0].points.push(Point {
                text: "【青阳】开头即标记的要点".into(),
                source: "https://example.com/head".into(),
                freshness: "苍生赛季".into(),
            });
        }
        let card = e.build_with_talents(
            "冰蓬",
            &["天策".into()],
            "未知",
            &[hit("天策", &["青阳"], 0)],
        );
        let sec = section(&card, "对方奇穴针对性应对");
        let p = sec
            .points
            .iter()
            .find(|p| p.text.contains("开头即标记"))
            .expect("起点已标记的要点");
        assert_eq!(
            p.text, "【青阳】开头即标记的要点",
            "已以【奇穴名】开头的原文原样保留，不叠加前缀"
        );
        assert!(
            !sec.points.iter().any(|p| p.text.contains("【青阳】【青阳】")),
            "不得渲染成双前缀"
        );
        assert_eq!(p.source, "https://example.com/head", "source 原样透传");
    }

    #[test]
    fn talent_section_caps_points_and_truncates_long_text() {
        let mut e = engine_with_talents();
        {
            let g = e.talents.get_mut("天策").unwrap();
            // fixture 已有 1 条短要点；再加 3 短 + 1 长 + 4 短 = 共 9 条，cap=5 只留前 5（含长）。
            for i in 0..3 {
                g.talents[0].points.push(Point {
                    text: format!("第{i}条青阳短要点。"),
                    source: String::new(),
                    freshness: String::new(),
                });
            }
            g.talents[0].points.push(Point {
                text: "长".repeat(300),
                source: String::new(),
                freshness: String::new(),
            });
            for i in 4..8 {
                g.talents[0].points.push(Point {
                    text: format!("第{i}条青阳短要点。"),
                    source: String::new(),
                    freshness: String::new(),
                });
            }
        }
        let card = e.build_with_talents(
            "冰蓬", &["天策".into()], "未知", &[hit("天策", &["青阳"], 0)],
        );
        let sec = section(&card, "对方奇穴针对性应对");
        let ky: Vec<&str> = sec
            .points
            .iter()
            .map(|p| p.text.as_str())
            .filter(|t| t.contains("青阳"))
            .collect();
        assert_eq!(ky.len(), 5, "cap=5：9 条只留前 5");
        let long = ky.iter().find(|t| t.starts_with("【青阳】长")).expect("长要点在前 5 内且被截断");
        assert_eq!(long.chars().count(), 161, "前缀+正文截到 160 字再加省略号");
        assert!(long.ends_with('…'));
        assert!(ky.contains(&"【青阳】第2条青阳短要点。"), "短要点必须原样保留（精确相等，未被截断）");
        assert!(!ky.iter().any(|t| t.contains("第4条")), "第 4 条起应被 cap 丢弃");
    }

    #[test]
    fn talent_section_caps_after_union_of_buckets() {
        // cap 必须作用在 talent_points 并集之后：心法桶 3 条 + 综合桶 3 条 = 并集 6 条
        // → 只留 5（心法 3 条全留 + 综合前 2 条，最后 1 条综合被丢）。
        // 若有人把 take 挪进 talent_points，本测试的「综合桶留 2 丢 1」会失效。
        let mut e = engine_with_talents();
        {
            let g = e.talents.get_mut("天策").unwrap();
            for i in 0..2 {
                g.talents[0].points.push(Point {
                    text: format!("心法侧第{i}条青阳要点。"),
                    source: String::new(),
                    freshness: String::new(),
                });
            }
        }
        {
            let g = e.talents.get_mut("综合").unwrap();
            for i in 0..2 {
                g.talents[0].points.push(Point {
                    text: format!("综合侧第{i}条青阳要点。"),
                    source: String::new(),
                    freshness: String::new(),
                });
            }
        }
        let card = e.build_with_talents(
            "冰蓬", &["天策".into()], "未知", &[hit("天策", &["青阳"], 0)],
        );
        let sec = section(&card, "对方奇穴针对性应对");
        let ky: Vec<&str> = sec
            .points
            .iter()
            .map(|p| p.text.as_str())
            .filter(|t| t.contains("青阳"))
            .collect();
        assert_eq!(ky.len(), 5, "并集 6 条 → cap=5");
        // 心法桶 3 条（原文 + 新增 2 条）全保留。
        assert!(ky.contains(&"【青阳】灭在奇穴【青阳】支持下有 5s 免控。"));
        assert!(ky.contains(&"【青阳】心法侧第0条青阳要点。"));
        assert!(ky.contains(&"【青阳】心法侧第1条青阳要点。"));
        // 综合桶只留前 2 条，最后 1 条被 cap 丢弃。
        assert!(ky.contains(&"【青阳】综合侧青阳要点"));
        assert!(ky.contains(&"【青阳】综合侧第0条青阳要点。"));
        assert!(!ky.iter().any(|t| t.contains("综合侧第1条")), "综合桶第 3 条应被 cap 丢弃");
    }

    #[test]
    fn truncate_point_rolls_back_to_safe_boundary() {
        // 1) 截断点落在 markdown 链接中间：切片 = 150长 + `[S1](https`，
        // `[` 已被 `]` 闭合 → 实际由 `(` 规则触发，退回 `(` 之前、完整保留 `[S1]` 标签。
        let t = truncate_point(&format!("{}[S1](https://x.y)", "长".repeat(150)));
        assert!(!t.contains("]("), "不得留下未闭合的半截链接：{t}");
        assert!(t.contains("[S1]"), "由 `(` 规则回退，链接标签应完整保留：{t}");
        assert!(t.ends_with('…'));
        assert!(t.chars().count() <= 161, "≤160 字 + 省略号");
        // 1b) 切片 = 158长 + `[S`：`(` 在切窗之外，只有 `[` 规则能回退 →
        // 结果不得再含 `[`（删掉 `[` 分支本断言即红，锁死该分支的覆盖）。
        let t = truncate_point(&format!("{}[S1](url)", "长".repeat(158)));
        assert!(!t.contains('['), "唯一由 `[` 规则回退的路径不得留下未闭合 `[`：{t}");
        assert!(t.ends_with('…'));
        assert!(t.chars().count() <= 161, "≤160 字 + 省略号");
        // 2) 截断点落在未闭合 `【` 内 → 退回 `【浮生` 之前。
        let t = truncate_point(&format!("{}【浮生", "长".repeat(158)));
        assert!(!t.contains('【'), "不得结尾停在未闭合开括号里：{t}");
        assert!(t.ends_with('…'));
        assert!(t.chars().count() <= 161);
    }

    #[test]
    fn truncate_point_rechecks_brackets_until_fixed_point() {
        // 交叉嵌套：切片里 `【…】` 已闭合、`「` 未闭合 → 按序回退一遍只退到 `「`
        // 之前（152），留下悬空 `【甲`；必须回退到 cut 不再变化（不动点），
        // 第二轮才能看到 `【` 重新变成未闭合并退到 150。
        let t = truncate_point(&format!("{}【甲「乙】{}", "长".repeat(150), "尾".repeat(20)));
        assert!(!t.contains('【'), "一轮回退后 `【` 重新暴露，必须继续回退：{t}");
        assert!(!t.contains('「'), "不得结尾停在未闭合开括号里：{t}");
        assert!(t.ends_with('…'));
        assert!(t.chars().count() <= 161, "≤160 字 + 省略号");
    }
}
