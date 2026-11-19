use crate::model::*;
use std::collections::HashMap;
use std::path::PathBuf;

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
            for e in enemies {
                if let Some(c) = self.classes.get(e) {
                    let mut pts: Vec<Point> = c.grab_signals.iter().chain(c.countered_by.iter()).cloned().collect();
                    if pts.is_empty() {
                        pts.push(Point { text: "【暂缺】KB 暂无该心法的抓点/克制细目".into(), source: "".into(), freshness: "".into() });
                    }
                    sections.push(GuideSection { title: format!("对 {} 的抓点/克制", e), points: pts });
                } else {
                    sections.push(GuideSection { title: format!("对 {} 的抓点/克制", e), points: vec![Point { text: "【暂缺】KB 无此心法条目".into(), source: "".into(), freshness: "".into() }] });
                }
            }
            sections.push(GuideSection { title: "通用框架".into(), points: self.generic.four_dimensions.iter().map(|t| Point { text: t.clone(), source: "".into(), freshness: "".into() }).collect() });
            GuideCard { tier: "通用拼装（非成套攻略）".into(), own_combo: own.into(), enemies: enemies.to_vec(), enemy_type: enemy_type.into(), sections }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn pt(t:&str)->Point{ Point{text:t.into(),source:"s".into(),freshness:"旧赛季需复核".into()} }
    fn engine()->GuideEngine{
        let mut combos=HashMap::new();
        combos.insert("策藏".into(), ComboGuide{key:"策藏".into(),name:"策藏".into(),sections:vec![GuideSection{title:"组合定位".into(),points:vec![pt("定位")]},GuideSection{title:"起手连招".into(),points:vec![pt("起手")]}]});
        let mut classes=HashMap::new();
        classes.insert("天策".into(), ClassGuide{name:"天策".into(),grab_signals:vec![pt("抓点")],burst:vec![],countered_by:vec![pt("被克")],talents:vec![]});
        GuideEngine{
            combos,
            classes,
            matchups: vec![MatchupGuide{own_combo:"策藏".into(),enemy_type:"双近战菜刀".into(),points:vec![pt("压天策")]}],
            generic: GenericGuide{four_dimensions:vec!["控制生存压制爆发".into()],..Default::default()},
        }
    }
    #[test]
    fn hit_combo_uses_complete_guide(){
        let card=engine().build("策藏",&["天策".into()],"双近战菜刀");
        assert_eq!(card.tier,"成套攻略");
        assert!(card.sections.iter().any(|s| s.title=="组合定位"));
    }
    #[test]
    fn miss_combo_falls_back_to_assembly(){
        let card=engine().build("冰蓬",&["天策".into()],"未知");
        assert_eq!(card.tier,"通用拼装（非成套攻略）");
        assert!(card.sections.iter().any(|s| s.title.contains("对 天策")));
    }
    #[test]
    fn missing_class_marked_placeholder(){
        let card=engine().build("冰蓬",&["未知心法".into()],"未知");
        assert!(card.sections.iter().flat_map(|s| &s.points).any(|p| p.text.contains("暂缺")));
    }
}
