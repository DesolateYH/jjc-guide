//! NapCat 推送：从 KB 数据自动推导战报文本并经 OneBot HTTP API 发送。
//! 推导规则见 docs/superpowers/specs/2026-12-01-napcat-push-design.md。

/// 「集火目标选择」要点的标签前缀（不含冒号，冒号在取正文时剥掉）。
const FIRE_LABEL: &str = "集火目标选择";

/// 判定一个分句是否在描述集火/压制动作。
const FIRE_KEYWORDS: [&str; 9] = [
    "优先", "其次", "先杀", "主要", "击杀点", "重点照顾", "压", "抓", "集火",
];

/// 从「集火目标选择」原文中按出现顺序提取本局敌方心法及其所在分句。
///
/// `text` 可为含「集火目标选择」标签的原始要点，函数内会剥除标签。
/// 只保留同时满足「分句含集火动词」「分句含某个敌方心法名」的分句；
/// 同一心法只取首次出现，同一分句只输出第一条。`enemies` 中的「未知」不参与匹配。
pub(crate) fn extract_fire_targets(text: &str, enemies: &[String]) -> Vec<(String, String)> {
    let text = text
        .trim_start_matches(FIRE_LABEL)
        .trim_start_matches('：')
        .trim();
    let mut out: Vec<(String, String)> = Vec::new();
    for seg in text.split(['。', '；', '！', '!', '？', '?']) {
        let seg = seg.trim();
        if seg.is_empty() || !FIRE_KEYWORDS.iter().any(|k| seg.contains(k)) {
            continue;
        }
        for e in enemies {
            // 跳过「未知」与本分句没提到的心法。
            if e == "未知" || !seg.contains(e.as_str()) {
                continue;
            }
            // 同心法只取首次出现；同一分句命中多个心法时也只输出第一条，
            // 否则 clause 文本完全相同的重复行会并列出现。
            if out.iter().any(|(name, clause)| name == e || clause == seg) {
                continue;
            }
            out.push((e.clone(), seg.to_string()));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extract_fire_targets_orders_by_first_mention_and_skips_unknown() {
        let text = "优先压对方天策，限制其上马与踩倒节奏；其次抓对方藏剑真空期（啸日结束后身板脆）。";
        let enemies = vec!["天策".into(), "藏剑".into(), "奶花".into()];
        let got = extract_fire_targets(text, &enemies);
        assert_eq!(
            got,
            vec![
                ("天策".to_string(), "优先压对方天策，限制其上马与踩倒节奏".to_string()),
                ("藏剑".to_string(), "其次抓对方藏剑真空期（啸日结束后身板脆）".to_string()),
            ]
        );
    }

    #[test]
    fn extract_fire_targets_ignores_non_enemy_and_no_keyword_segments() {
        // 「奶花」不在要点提及名单里；没有动词的段落不计。
        let text = "对方配置是三远程。集火目标选择：优先打气纯。";
        let enemies = vec!["奶花".into(), "冰心".into()];
        let got = extract_fire_targets(text, &enemies);
        assert!(got.is_empty());
    }

    #[test]
    fn extract_fire_targets_handles_empty_text_and_unknown_only_enemies() {
        assert!(extract_fire_targets("", &["天策".into()]).is_empty());
        assert!(extract_fire_targets("优先压天策。", &["未知".into(), "未知".into()]).is_empty());
        assert!(extract_fire_targets("优先压天策。", &[]).is_empty());
    }

    #[test]
    fn extract_fire_targets_dedupes_shared_clause_across_enemies() {
        // 同一分句命中两个敌方心法时只输出第一条，避免 clause 相同的重复行。
        let text = "其次抓天策与藏剑一起压。";
        let enemies = vec!["天策".into(), "藏剑".into()];
        let got = extract_fire_targets(text, &enemies);
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].0, "天策");
    }

    #[test]
    fn extract_fire_targets_dedupes_repeated_enemy() {
        let text = "先压天策；抓天策真空期；其次杀藏剑。";
        let enemies = vec!["天策".into(), "藏剑".into()];
        let got = extract_fire_targets(text, &enemies);
        assert_eq!(got.len(), 2);
        assert_eq!(got[0].0, "天策");
        assert_eq!(got[1].0, "藏剑");
    }
}
