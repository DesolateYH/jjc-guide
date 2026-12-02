//! NapCat 推送：从 KB 数据自动推导战报文本并经 OneBot HTTP API 发送。
//! 推导规则见 docs/superpowers/specs/2026-12-01-napcat-push-design.md。

use crate::config::NapcatConfig;
use crate::model::{ComboGuide, GuideCard, MatchupGuide, Point};
use serde::Deserialize;
use std::collections::{HashMap, HashSet};
use std::path::Path;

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

#[derive(Debug, Deserialize)]
pub struct QuickSkill {
    pub name: String,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub text: String,
}

#[derive(Debug, Deserialize)]
pub struct QuickRef {
    // 故意不声明 name 字段：KB 必写 name 但这里不读它，serde 会忽略未知字段，
    // 少写 name 也不会让整条推送解析失败。
    pub role: String,
    #[serde(default)]
    pub catch: String,
    #[serde(default)]
    pub defense: String,
    #[serde(default)]
    pub skills: Vec<QuickSkill>,
}

fn load_json<T: serde::de::DeserializeOwned>(data_dir: &str, file: &str) -> Result<T, String> {
    let path = Path::new(data_dir).join(file);
    let raw = std::fs::read_to_string(&path)
        .map_err(|e| format!("读取 {} 失败：{e}", path.display()))?;
    serde_json::from_str(&raw).map_err(|e| format!("解析 {file} 失败：{e}"))
}

/// 要点的出处/时效注记；两者都空时返回空串。
fn source_note(p: &Point) -> String {
    match (p.source.is_empty(), p.freshness.is_empty()) {
        (true, true) => String::new(),
        (false, true) => p.source.clone(),
        (true, false) => p.freshness.clone(),
        (false, false) => format!("{} ｜ {}", p.source, p.freshness),
    }
}

fn wrap_note(note: &str) -> String {
    if note.is_empty() {
        String::new()
    } else {
        format!("〔{note}〕")
    }
}

/// 分句里是否含 CD 时长（如 42s、3秒、5S）。
fn has_cd(segment: &str) -> bool {
    let chars: Vec<char> = segment.chars().collect();
    chars
        .windows(2)
        .any(|w| w[0].is_ascii_digit() && (w[1] == 's' || w[1] == 'S' || w[1] == '秒'))
}

/// 从 KB 数据推导整条战报文本。数据缺失/损坏返回可读错误；
/// 要点级缺失按约定在文本里标【暂缺】，不报错。
pub fn build_message(card: &GuideCard, data_dir: &str, now: &str) -> Result<String, String> {
    let quickref: HashMap<String, QuickRef> = load_json(data_dir, "quickref.json")?;
    let matchups: Vec<MatchupGuide> = load_json(data_dir, "matchups.json")?;
    let combos: HashMap<String, ComboGuide> = load_json(data_dir, "combos.json")?;

    let own = if card.own_combo.is_empty() {
        "未预设"
    } else {
        card.own_combo.as_str()
    };
    let header_vs = if card.enemies.is_empty() {
        "未知".to_string()
    } else {
        card.enemies.join("/")
    };

    let mut out = String::new();
    out.push_str(&format!("【JJC】{own} vs {header_vs}\n\n"));

    // 一、集火顺序：命中「己方组合 + 敌方类型」的对阵要点，提取敌方心法优先级。
    out.push_str("一、集火顺序\n");
    let fire_points: Vec<&Point> = matchups
        .iter()
        .filter(|m| m.own_combo == card.own_combo && m.enemy_type == card.enemy_type)
        .flat_map(|m| m.points.iter())
        .filter(|p| p.text.starts_with(FIRE_LABEL))
        .collect();
    let mut n = 0usize;
    for p in &fire_points {
        for (name, clause) in extract_fire_targets(&p.text, &card.enemies) {
            n += 1;
            out.push_str(&format!("{n}. {name} ｜ {clause}{}\n", wrap_note(&source_note(p))));
        }
    }
    if n == 0 {
        out.push_str("集火顺序：【暂缺】（KB 无此对阵的集火要点）\n");
    }
    out.push('\n');

    // 二、敌方弱点与关键技能：quickref 的 catch + 技能 CD + 含 CD 的保命句。
    out.push_str("二、敌方弱点与关键技能\n");
    if card.enemies.is_empty() {
        out.push_str("【暂缺】未识别到敌方心法\n");
    }
    for name in &card.enemies {
        let Some(ref_) = quickref.get(name) else {
            out.push_str(&format!("◆ {name}\n【暂缺】（KB 无此心法条目）\n"));
            continue;
        };
        out.push_str(&format!("◆ {name}（{}）\n", ref_.role));
        if ref_.catch.trim().is_empty() {
            out.push_str("抓点：【暂缺】\n");
        } else {
            out.push_str(&format!("抓点：{}\n", ref_.catch));
        }
        let mut seen = HashSet::new();
        let skills: Vec<&str> = ref_
            .skills
            .iter()
            .filter(|s| s.tags.iter().any(|t| t == "catch" || t == "burst"))
            .filter(|s| !s.text.trim().is_empty())
            .filter(|s| seen.insert(s.name.clone()))
            .map(|s| s.text.as_str())
            .collect();
        if skills.is_empty() {
            out.push_str("技能：【暂缺】\n");
        } else {
            out.push_str(&format!("技能：{}\n", skills.join("；")));
        }
        let cds: Vec<&str> = ref_
            .defense
            .split('；')
            .map(str::trim)
            .filter(|s| !s.is_empty() && has_cd(s))
            .collect();
        if !cds.is_empty() {
            out.push_str(&format!("保命：{}\n", cds.join("；")));
        }
    }
    out.push('\n');

    // 三、我方流派：己方组合要点里含「流派/流血」的原文。
    out.push_str("三、我方流派\n");
    if card.own_combo.is_empty() {
        out.push_str("我方流派：【暂缺】（未预设己方组合）\n");
    } else if let Some(combo) = combos.get(&card.own_combo) {
        let points: Vec<&Point> = combo
            .sections
            .iter()
            .flat_map(|s| s.points.iter())
            .filter(|p| p.text.contains("流派") || p.text.contains("流血"))
            .collect();
        if points.is_empty() {
            out.push_str("我方流派：【暂缺】\n");
        } else {
            for p in points {
                out.push_str(&format!("- {}{}\n", p.text, wrap_note(&source_note(p))));
            }
        }
    } else {
        out.push_str("我方流派：【暂缺】（KB 无该组合条目）\n");
    }
    out.push('\n');
    out.push_str(&format!("生成时间：{now}\n"));
    Ok(out)
}

/// 推送前的配置完整性校验；未启用/地址/token/群号任一缺失即拒绝。
pub fn validate(cfg: &NapcatConfig) -> Result<(), String> {
    if !cfg.enabled
        || cfg.url.trim().is_empty()
        || cfg.token.trim().is_empty()
        || cfg.group_id == 0
    {
        return Err("NapCat 推送未配置".into());
    }
    Ok(())
}

/// 经 OneBot 11 HTTP API 发送群消息，5 秒超时。
pub async fn send(cfg: &NapcatConfig, message: &str) -> Result<(), String> {
    validate(cfg)?;
    let base = cfg.url.trim().trim_end_matches('/');
    let url = format!("{base}/send_group_msg");
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(5))
        .build()
        .map_err(|e| format!("构建 HTTP 客户端失败：{e}"))?;
    let resp = client
        .post(&url)
        .header("Authorization", format!("Bearer {}", cfg.token.trim()))
        .json(&serde_json::json!({ "group_id": cfg.group_id, "message": message }))
        .send()
        .await
        .map_err(|e| format!("无法连接 NapCat（{base}）：{e}"))?;
    let status = resp.status();
    // 先查 HTTP 状态再解析 body：非 2xx 时 body 可能是代理返回的 HTML，解析必失败，
    // 会把「HTTP 错误」伪装成「响应解析失败」。
    if !status.is_success() {
        return Err(format!("NapCat 返回错误：HTTP {status}"));
    }
    let body: serde_json::Value = resp
        .json()
        .await
        .map_err(|e| format!("NapCat 响应解析失败：{e}"))?;
    if body.get("retcode").and_then(|v| v.as_i64()) != Some(0) {
        return Err(format!("NapCat 返回错误：{body}"));
    }
    Ok(())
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

    use crate::model::GuideCard;
    use std::path::PathBuf;

    /// 在临时目录写入最小 quickref/matchups/combos，返回目录路径。
    fn fixture_data_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "jjc-push-fixture-{}-{tag}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("quickref.json"),
            r#"{
  "天策": {"name":"天策","role":"近战","catch":"单解控：疾如风42s全解，风一交即有30s真空。【旧+苍】","defense":"守如山受伤-80%持续8s；御完全抵御一次伤害（未破前免疫DOT）；啸如虎气血<40%免死10s","skills":[
    {"name":"疾如风","cd":"42s","tags":["burst","catch"],"text":"疾如风 42s（唯一解控·免控3s）【旧·待复核】"},
    {"name":"破重围","cd":"30s","tags":["catch"],"text":"破重围 30s（ACT约2s·13段）【旧·待复核】"},
    {"name":"守如山","cd":"90s","tags":["defense"],"text":"守如山 90s（-80%减伤8s）【旧·待复核】"}
  ]},
  "藏剑": {"name":"藏剑","role":"近战","catch":"啸日2层充能用完即无解控。【旧+苍】","defense":"","skills":[
    {"name":"探梅","cd":"45s","tags":["defense"],"text":"探梅 45s（解控+免控）"},
    {"name":"风来玉树","cd":"60s","tags":["burst"],"text":"风来玉树 60s（风车）"}
  ]},
  "奶花": {"name":"奶花","role":"治疗","catch":"提针读条可打断。","defense":"","skills":[]}
}"#,
        )
        .unwrap();
        std::fs::write(
            dir.join("matchups.json"),
            r#"[{"own_combo":"策藏","enemy_type":"双近战菜刀","points":[
  {"text":"集火目标选择：优先压对方天策，限制其上马与踩倒节奏；其次抓对方藏剑真空期（啸日结束后身板脆）。","source":"https://example.com/a","freshness":"旧赛季需复核"},
  {"text":"起手与节奏：突+龙吟。","source":"","freshness":""}
]}]"#,
        )
        .unwrap();
        std::fs::write(
            dir.join("combos.json"),
            r#"{"策藏":{"key":"策藏","name":"策藏（天策 + 藏剑）","sections":[
  {"title":"一、组合定位与分工","points":[{"text":"定位：天策辅助外功。","source":"","freshness":""}]},
  {"title":"奇穴切换","points":[{"text":"奇穴切换提示（方向）：天策偏破重围（补封轻/补伤害）或流血压制。","source":"https://example.com/b","freshness":"旧赛季需复核"}]}
]},
"冰蓬":{"key":"冰蓬","name":"冰蓬（冰心 + 蓬莱）","sections":[
  {"title":"定位","points":[{"text":"冰心远程压制。","source":"","freshness":""}]}
]}}"#,
        )
        .unwrap();
        dir
    }

    fn sample_card() -> GuideCard {
        GuideCard {
            tier: "成套攻略".into(),
            own_combo: "策藏".into(),
            enemies: vec!["天策".into(), "藏剑".into(), "奶花".into()],
            enemy_type: "双近战菜刀".into(),
            sections: Vec::new(),
        }
    }

    #[test]
    fn build_message_full_snapshot() {
        let dir = fixture_data_dir("full");
        let card = sample_card();
        let msg = build_message(&card, dir.to_str().unwrap(), "2026-12-01 12:00:00").unwrap();
        let expected = "\
【JJC】策藏 vs 天策/藏剑/奶花

一、集火顺序
1. 天策 ｜ 优先压对方天策，限制其上马与踩倒节奏〔https://example.com/a ｜ 旧赛季需复核〕
2. 藏剑 ｜ 其次抓对方藏剑真空期（啸日结束后身板脆）〔https://example.com/a ｜ 旧赛季需复核〕

二、敌方弱点与关键技能
◆ 天策（近战）
抓点：单解控：疾如风42s全解，风一交即有30s真空。【旧+苍】
技能：疾如风 42s（唯一解控·免控3s）【旧·待复核】；破重围 30s（ACT约2s·13段）【旧·待复核】
保命：守如山受伤-80%持续8s；啸如虎气血<40%免死10s
◆ 藏剑（近战）
抓点：啸日2层充能用完即无解控。【旧+苍】
技能：风来玉树 60s（风车）
◆ 奶花（治疗）
抓点：提针读条可打断。
技能：【暂缺】

三、我方流派
- 奇穴切换提示（方向）：天策偏破重围（补封轻/补伤害）或流血压制。〔https://example.com/b ｜ 旧赛季需复核〕

生成时间：2026-12-01 12:00:00
";
        assert_eq!(msg, expected);
    }

    #[test]
    fn build_message_fire_missing_when_no_matchup() {
        let dir = fixture_data_dir("nofire");
        let mut card = sample_card();
        card.enemy_type = "内战".into(); // fixture 只有「双近战菜刀」条目
        let msg = build_message(&card, dir.to_str().unwrap(), "t").unwrap();
        assert!(msg.contains("集火顺序：【暂缺】（KB 无此对阵的集火要点）"));
    }

    #[test]
    fn build_message_unknown_enemy_gets_placeholder() {
        let dir = fixture_data_dir("unknown");
        let mut card = sample_card();
        card.enemies = vec!["天策".into(), "未知".into(), "冰心".into()];
        let msg = build_message(&card, dir.to_str().unwrap(), "t").unwrap();
        assert!(msg.contains("◆ 未知\n【暂缺】（KB 无此心法条目）"));
        // 「冰心」不在 fixture quickref 里，同样占位
        assert!(msg.contains("◆ 冰心\n【暂缺】（KB 无此心法条目）"));
    }

    #[test]
    fn build_message_flow_variants() {
        let dir = fixture_data_dir("flow");
        // 己方未预设
        let mut card = sample_card();
        card.own_combo = String::new();
        let msg = build_message(&card, dir.to_str().unwrap(), "t").unwrap();
        assert!(msg.contains("我方流派：【暂缺】（未预设己方组合）"));
        assert!(msg.contains("【JJC】未预设 vs 天策/藏剑/奶花"));
        // 组合不在 combos.json
        let mut card = sample_card();
        card.own_combo = "策蓬".into();
        let msg = build_message(&card, dir.to_str().unwrap(), "t").unwrap();
        assert!(msg.contains("我方流派：【暂缺】（KB 无该组合条目）"));
        // 组合命中但没有流派/流血要点（带换行，区分两种带括号说明的文案）
        let mut card = sample_card();
        card.own_combo = "冰蓬".into();
        let msg = build_message(&card, dir.to_str().unwrap(), "t").unwrap();
        assert!(msg.contains("我方流派：【暂缺】\n"));
    }

    #[test]
    fn has_cd_recognizes_ascii_and_chinese_durations() {
        assert!(has_cd("50%减伤3秒"));
        assert!(has_cd("持续42s"));
        assert!(has_cd("爆发5S"));
        assert!(!has_cd("免控只靠突、御"));
        assert!(!has_cd(""));
    }

    #[test]
    fn build_message_missing_data_file_is_error() {
        let dir = std::env::temp_dir().join(format!("jjc-push-empty-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let err = build_message(&sample_card(), dir.to_str().unwrap(), "t").unwrap_err();
        assert!(err.contains("quickref.json"), "err = {err}");
    }

    use crate::config::NapcatConfig;

    #[test]
    fn validate_rejects_unconfigured() {
        assert_eq!(
            validate(&NapcatConfig { enabled: false, ..Default::default() }).unwrap_err(),
            "NapCat 推送未配置"
        );
        assert_eq!(
            validate(&NapcatConfig { token: "  ".into(), ..Default::default() }).unwrap_err(),
            "NapCat 推送未配置"
        );
        assert_eq!(
            validate(&NapcatConfig { group_id: 0, ..Default::default() }).unwrap_err(),
            "NapCat 推送未配置"
        );
        assert_eq!(
            validate(&NapcatConfig { url: String::new(), ..Default::default() }).unwrap_err(),
            "NapCat 推送未配置"
        );
        assert!(validate(&NapcatConfig::default()).is_ok());
    }
}
