# NapCat QQ 群一键推送 Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 在 jjc-guide 悬浮窗加「推」按钮与全局热键，把自动推导的战报（集火顺序 / 敌方三心法弱点与关键技能 CD / 我方流派）通过 120 服务器上的 NapCat OneBot HTTP API 一键发到 QQ 群 `欢乐英语JJC`（940281944）。

**Architecture:** Rust 侧新增 `push.rs`（消息推导纯函数 + reqwest 异步发送）；`AppState` 缓存最近一次 `GuideCard` 供热键路径使用；`commands::push_message`（async）与热键 `trigger_push` 共用 `do_push`。`Config` 新增 `napcat` 字段（serde default 兼容旧配置），`set_config` 换绑热键。前端只负责按钮/设置表单与 `push-result` 反馈。

**Tech Stack:** Tauri 2、`reqwest 0.12`（async + json + default-tls）、`chrono 0.4`（仅取本地时间）、TypeScript/Vite 前端。

**规格:** `docs/superpowers/specs/2026-12-01-napcat-push-design.md`

**环境注意:** 本机 Rust 为 Homebrew 版（`/opt/homebrew/bin/cargo`，≥1.85；旧 1.84.1 在 `/usr/local/bin`，PATH 中 brew 版优先）。`rust-toolchain.toml` 钉的是 Windows gnullvm 工具链，但无 rustup 时被忽略，本地构建走默认 target。前端校验用 `npx tsc --noEmit` + `npx vite build`（`npm run build` 是 PowerShell，仅 Windows 可用）。

---

### Task 1: NapcatConfig 配置结构

**Files:**
- Modify: `src-tauri/src/config.rs`（`Config` 结构体、`Default`、测试）

- [ ] **Step 1: 写失败测试**

在 `src-tauri/src/config.rs` 现有 `mod tests` 内追加：

```rust
#[test]
fn old_config_without_napcat_gets_default_push_settings() {
    // 旧版 config.json 没有 napcat 字段，serde(default) 应补上预填的推送配置。
    let cfg: Config = serde_json::from_str(
        r#"{"own_combo":null,"hotkey":"Ctrl+Shift+G","opacity":0.9}"#,
    )
    .unwrap();
    assert!(cfg.napcat.enabled);
    assert_eq!(cfg.napcat.url, "http://120.48.178.102:3000");
    assert_eq!(cfg.napcat.token, "P-80YTv4CezBlDwG");
    assert_eq!(cfg.napcat.group_id, 940281944);
    assert_eq!(cfg.napcat.push_hotkey, "Ctrl+Shift+H");
}
```

- [ ] **Step 2: 跑测试确认失败**

Run: `cd src-tauri && cargo test --lib config::tests`
Expected: 编译失败，`no field napcat on type Config`

- [ ] **Step 3: 实现**

在 `config.rs` 的 `Config` 结构体之前加：

```rust
/// NapCat OneBot HTTP 推送配置。字段全部 serde(default) 兼容旧配置，
/// 默认值即 120 服务器上的真实部署参数。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NapcatConfig {
    #[serde(default = "default_napcat_url")]
    pub url: String,
    #[serde(default = "default_napcat_token")]
    pub token: String,
    #[serde(default = "default_napcat_group")]
    pub group_id: u64,
    #[serde(default = "default_push_hotkey")]
    pub push_hotkey: String,
    #[serde(default = "default_enabled")]
    pub enabled: bool,
}

fn default_napcat_url() -> String {
    "http://120.48.178.102:3000".into()
}
fn default_napcat_token() -> String {
    "P-80YTv4CezBlDwG".into()
}
fn default_napcat_group() -> u64 {
    940281944
}
fn default_push_hotkey() -> String {
    "Ctrl+Shift+H".into()
}
fn default_enabled() -> bool {
    true
}

impl Default for NapcatConfig {
    fn default() -> Self {
        Self {
            url: default_napcat_url(),
            token: default_napcat_token(),
            group_id: default_napcat_group(),
            push_hotkey: default_push_hotkey(),
            enabled: default_enabled(),
        }
    }
}
```

`Config` 结构体加字段（`slot_profiles` 之后）：

```rust
    /// NapCat QQ 群推送配置；旧配置缺失时按默认值补全。
    #[serde(default)]
    pub napcat: NapcatConfig,
```

`impl Default for Config` 的 `Self { ... }` 里加一行：

```rust
            napcat: NapcatConfig::default(),
```

- [ ] **Step 4: 跑测试确认通过**

Run: `cd src-tauri && cargo test --lib config::tests`
Expected: `test config::tests::old_config_without_napcat_gets_default_push_settings ... ok`（含原有测试全部通过）

- [ ] **Step 5: Commit**

```bash
git add src-tauri/src/config.rs
git commit -m "feat: add NapcatConfig with prefilled server defaults"
```

---

### Task 2: push.rs — 集火顺序提取（纯函数）

**Files:**
- Create: `src-tauri/src/push.rs`
- Modify: `src-tauri/src/lib.rs`（`pub mod push;`）

- [ ] **Step 1: 写失败测试**

创建 `src-tauri/src/push.rs`，先只写测试与骨架：

```rust
//! NapCat 推送：从 KB 数据自动推导战报文本并经 OneBot HTTP API 发送。
//! 推导规则见 docs/superpowers/specs/2026-12-01-napcat-push-design.md。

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
    fn extract_fire_targets_dedupes_repeated_enemy() {
        let text = "先压天策；抓天策真空期；其次杀藏剑。";
        let enemies = vec!["天策".into(), "藏剑".into()];
        let got = extract_fire_targets(text, &enemies);
        assert_eq!(got.len(), 2);
        assert_eq!(got[0].0, "天策");
        assert_eq!(got[1].0, "藏剑");
    }
}
```

- [ ] **Step 2: 注册模块并跑测试确认失败**

`src-tauri/src/lib.rs` 中 `pub mod recognizer;` 后加：

```rust
pub mod push;
```

Run: `cd src-tauri && cargo test --lib push`
Expected: 编译失败，`cannot find function extract_fire_targets in this scope`

- [ ] **Step 3: 实现**

> 执行期评审修正（commit 见 Task 2 修复轮）：`extract_fire_targets` 改为**函数内自包含剥标签**（M3）、**按分句文本再去重**（I1，同分句只出一条）、关键词表去无效项（M2）、`split` 用字符数组过 clippy（M1）。以下为修正后的最终版。

在 `push.rs` 测试模块之前加：

```rust
/// 「集火目标选择」要点的标签前缀（函数内剥除，调用方可传原始要点文本）。
const FIRE_LABEL: &str = "集火目标选择";

/// 判定一个分句是否在描述集火/压制动作。
const FIRE_KEYWORDS: [&str; 9] = [
    "优先", "其次", "先杀", "主要", "击杀点", "重点照顾", "压", "抓", "集火",
];

/// 从「集火目标选择」原文中按出现顺序提取本局敌方心法及其所在分句。
///
/// 只保留同时满足「分句含集火动词」「分句含某个敌方心法名」的分句；
/// 同一心法只取首次出现，同一分句只输出第一条（避免一条要点列出重复行）。
/// `enemies` 中的「未知」不参与匹配。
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
            if out.iter().any(|(_, c)| c == seg) {
                continue; // 同一分句已输出过
            }
            if !out.iter().any(|(name, _)| name == e) {
                out.push((e.clone(), seg.to_string()));
            }
        }
    }
    out
}
```

> 同轮补了边界测试 `extract_fire_targets_handles_empty_text_and_unknown_only_enemies`（空 text / enemies 全「未知」/ enemies 为空均返回空）。

- [ ] **Step 4: 跑测试确认通过**

Run: `cd src-tauri && cargo test --lib push`
Expected: 3 个测试全部 `ok`

- [ ] **Step 5: Commit**

```bash
git add src-tauri/src/push.rs src-tauri/src/lib.rs
git commit -m "feat: add fire-target extraction for push message"
```

---

### Task 3: push.rs — build_message 全量组装 + 快照测试

**Files:**
- Modify: `src-tauri/src/push.rs`
- Modify: `src-tauri/Cargo.toml`（加 `chrono`）

- [ ] **Step 1: 加依赖**

`src-tauri/Cargo.toml` `[dependencies]` 追加：

```toml
chrono = { version = "0.4", default-features = false, features = ["clock", "std"] }
```

- [ ] **Step 2: 写失败测试（fixture + 快照）**

在 `push.rs` 的 `mod tests` 内追加（沿用已有三个测试）：

```rust
    use crate::model::{ComboGuide, GuideCard, GuideSection, MatchupGuide, Point};
    use std::collections::HashMap;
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
]},"冰蓬":{"key":"冰蓬","name":"冰蓬（冰心 + 蓬莱）","sections":[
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
        // 组合命中但没有流派/流血要点（真实冰蓬即此形态）
        let mut card = sample_card();
        card.own_combo = "冰蓬".into();
        let msg = build_message(&card, dir.to_str().unwrap(), "t").unwrap();
        assert!(msg.contains("我方流派：【暂缺】\n"));
        // 组合不在 combos.json
        let mut card = sample_card();
        card.own_combo = "策蓬".into();
        let msg = build_message(&card, dir.to_str().unwrap(), "t").unwrap();
        assert!(msg.contains("我方流派：【暂缺】（KB 无该组合条目）"));
    }

    #[test]
    fn build_message_missing_data_file_is_error() {
        let dir = std::env::temp_dir().join(format!("jjc-push-empty-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let err = build_message(&sample_card(), dir.to_str().unwrap(), "t").unwrap_err();
        assert!(err.contains("quickref.json"), "err = {err}");
    }
```

- [ ] **Step 3: 跑测试确认失败**

Run: `cd src-tauri && cargo test --lib push`
Expected: 编译失败，`cannot find function build_message in this scope`（或 chrono 未解析）

- [ ] **Step 4: 实现 build_message**

在 `push.rs`（测试模块之前）加：

```rust
use crate::model::{ComboGuide, GuideCard, MatchupGuide, Point};
use serde::Deserialize;
use std::collections::{HashMap, HashSet};
use std::path::Path;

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
    // 注意：不建 `name` 字段——它不参与输出，必填只会让 KB 少写一个字段就整条解析失败。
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

/// 分句里是否含 CD 时长（如 42s、3秒、5S）。执行期评审修正：真实 KB 大量用「秒」，
/// 只匹配 ASCII s 会漏掉保命句（「秒」是多字节字符，须按 char 窗口判断）。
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
```

- [ ] **Step 5: 跑测试确认通过**

Run: `cd src-tauri && cargo test --lib push`
Expected: push 模块全部测试 `ok`（Task 2 收尾后 6 个 + 本任务 5 个 = 11 个；全库 47 过 0 失败，以实际计数为准）

若快照失败，逐字符 diff 是哪些行不一致，按实际输出修正测试期望值（fixture 与实现必须自洽；实现逻辑错误则修实现）。

- [ ] **Step 6: Commit**

```bash
git add src-tauri/src/push.rs src-tauri/Cargo.toml
git commit -m "feat: derive push message from quickref/matchups/combos"
```

---

### Task 4: push.rs — validate/send 调 NapCat

**Files:**
- Modify: `src-tauri/src/push.rs`
- Modify: `src-tauri/Cargo.toml`（加 `reqwest`）

- [ ] **Step 1: 加依赖**

`src-tauri/Cargo.toml` `[dependencies]` 追加：

```toml
reqwest = { version = "0.12", features = ["json"] }
```

- [ ] **Step 2: 写失败测试（配置校验，无网络）**

`push.rs` 的 `mod tests` 内追加：

```rust
    use crate::config::NapcatConfig;

    #[test]
    fn validate_rejects_unconfigured() {
        // 执行期评审修订：结构体更新语法，避免 clippy field_reassign_with_default。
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
```

- [ ] **Step 3: 跑测试确认失败**

Run: `cd src-tauri && cargo test --lib push`
Expected: 编译失败，`cannot find function validate in this scope`

- [ ] **Step 4: 实现 validate 与 send**

`push.rs`（`build_message` 之后、测试模块之前）追加：

```rust
use crate::config::NapcatConfig;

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
    // 执行期评审修订：url 统一 trim 后再拼，避免首尾空格把配置问题伪装成网络错误。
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
    // 执行期评审修订：先判状态再解析 body——非 2xx 且 body 非 JSON（如代理 HTML 502）
    // 时错误文案必须是 HTTP 状态，而不是「响应解析失败」。
    let status = resp.status();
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
```

（`use crate::config::NapcatConfig;` 也可直接放进文件头部的 use 组，注意与 Task 3 的 use 不重复。）

- [ ] **Step 5: 跑测试确认通过**

Run: `cd src-tauri && cargo test --lib push`
Expected: 全部测试 `ok`（含 `validate_rejects_unconfigured`）

- [ ] **Step 6: Commit**

```bash
git add src-tauri/src/push.rs src-tauri/Cargo.toml
git commit -m "feat: send push message to NapCat OneBot HTTP API"
```

---

### Task 5: commands — last_card 缓存 + push_message/trigger_push

**Files:**
- Modify: `src-tauri/src/commands.rs`
- Modify: `src-tauri/src/lib.rs`（注册命令）

- [ ] **Step 1: 扩展 AppState 并缓存识别结果**

`commands.rs`：

`AppState` 加字段：

```rust
pub struct AppState {
    pub config: Mutex<Config>,
    pub icons_dir: String,
    pub data_dir: String,
    /// 最近一次识别/手动纠错生成的攻略卡，供热键推送使用。
    pub last_card: Mutex<Option<GuideCard>>,
}
```

`analyze` 中，在 `app.emit("analysis-result", &card)` 之前加（执行期评审两轮修订：空识别/全「未知」不缓存**并清空旧卡**，保证屏显与推送一致、不往真实群发噪音或上一局战报）：

```rust
    // 空识别（含三槽全部未命中）不缓存并清空旧卡：屏显与推送保持一致，
    // 且不把全【暂缺】或上一局的战报发进真实群。
    if enemies.iter().any(|e| e != "未知") {
        *state.last_card.lock().unwrap() = Some(card.clone());
    } else {
        *state.last_card.lock().unwrap() = None;
    }
```

`manual_analyze` 结尾改为先缓存再返回：

```rust
    let enemy_type = classify::classify_enemy_type(&own, &enemies).unwrap_or("未知");
    let engine = guide::GuideEngine::load(&state.data_dir);
    let card = engine.build(&own, &enemies, enemy_type);
    *state.last_card.lock().unwrap() = Some(card.clone());
    Ok(card)
```

- [ ] **Step 2: 实现 do_push / trigger_push / push_message**

`commands.rs` 文件尾部追加：

```rust
use crate::push;

/// 组装并发送一次推送：读配置与最近识别结果 → 推导文本 → 调 NapCat。
/// 执行期评审修订：先 validate 短路（未配置不白读数据），card 紧随其后。
async fn do_push(app: &AppHandle) -> Result<String, String> {
    let state = app.state::<AppState>();
    let cfg = { state.config.lock().unwrap().napcat.clone() };
    push::validate(&cfg)?;
    let card = { state.last_card.lock().unwrap().clone() };
    let card = card.ok_or_else(|| "尚无识别结果，请先识别".to_string())?;
    let data_dir = state.data_dir.clone();
    let now = chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string();
    let message = push::build_message(&card, &data_dir, &now)?;
    push::send(&cfg, &message).await?;
    Ok(message)
}

/// 供全局热键调用：后台执行推送，结果以 `push-result` 事件回传前端。
pub fn trigger_push(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        let payload = match do_push(&app).await {
            Ok(text) => serde_json::json!({ "ok": true, "text": text }),
            Err(error) => serde_json::json!({ "ok": false, "error": error }),
        };
        if let Err(e) = app.emit("push-result", payload) {
            eprintln!("[jjc-guide] push-result emit 失败：{e}");
        }
    });
}

/// 悬浮窗「推」按钮调用。async 命令跑在 tauri 的 tokio 运行时上，
/// 推导只做本地文件读取（毫秒级），reqwest 本身异步，全程不碰 UI 线程。
#[tauri::command]
pub async fn push_message(app: AppHandle) -> Result<String, String> {
    do_push(&app).await
}
```

> **执行期追加（Task 7 评审）**：`do_push` 需再包一层 in-flight 守卫防双发——`AppState` 加 `pushing: AtomicBool`，入口 `compare_exchange` 抢锁、失败返回 `Err("已有推送进行中，请稍候")`，内部逻辑挪进 `do_push_inner`，返回前 `store(false)` 释放。按钮与热键并发时只放行一个，避免往真实群发两条重复消息。

- [ ] **Step 3: 注册命令**

`src-tauri/src/lib.rs` 的 `generate_handler!` 列表里 `commands::manual_analyze,` 后加：

```rust
            commands::push_message,
```

同时 `commands.rs` 顶部 use 组补 `use crate::push;`（若 Step 2 已加则跳过）；`lib.rs` setup 中 `app.manage(...)` 处补 `last_card: Mutex::new(None),`：

```rust
            app.manage(commands::AppState {
                config: Mutex::new(config::Config::load()),
                last_card: Mutex::new(None),
                icons_dir: icons_dir.to_string_lossy().into_owned(),
                data_dir: data_dir.to_string_lossy().into_owned(),
            });
```

- [ ] **Step 4: 编译验证**

Run: `cd src-tauri && cargo check 2>&1 | tail -20`
Expected: `Finished` 无 error（warning 可接受）

- [ ] **Step 5: Commit**

```bash
git add src-tauri/src/commands.rs src-tauri/src/lib.rs
git commit -m "feat: cache last guide card and add push commands"
```

---

### Task 6: 推送热键注册/路由/换绑（基于并行任务的热键基础设施）

> **执行期改写**：原 Task 6 计划从零做"热键配置化"，但并行 talent 任务已提交 `1707bbd`（`set_config` 阵容/奇穴热键换绑+回滚、`config::validate_hotkey`、`config::hotkey_action` 路由、setup 注册、handler 分发，且带测试）。本任务改为**在其上做增量**：只加 napcat 推送热键的注册、路由、换绑；**不改** `hotkey_action` 签名（有测试锁着）、**不整体替换** `set_config`（在其 `cfg.save()` 之前插入推送热键块）。

**Files:**
- Modify: `src-tauri/src/lib.rs`（use、handler 追加推送路由、setup 追加注册）
- Modify: `src-tauri/src/commands.rs`（`set_config` 插入推送热键换绑块）

- [ ] **Step 1: lib.rs use 补齐**

`lib.rs` 顶部：

```rust
use std::str::FromStr;
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};
```

（与现有 import 合并；`Shortcut` 即插件重导出的 `global_hotkey::hotkey::HotKey`，有 `FromStr` 与 `id()`，同一字符串两次解析得到相同 id。）

- [ ] **Step 2: handler 追加推送热键路由**

`with_handler` 闭包内，在并行任务已有的 `match config::hotkey_action(...) { ... }` **之后**（仍在 `if event.state == ShortcutState::Pressed` 块内）追加：

```rust
                        // 推送热键：id 比对，与 hotkey_action 的解析式路由并列。
                        let push_matches = cfg.napcat.enabled
                            && Shortcut::from_str(cfg.napcat.push_hotkey.as_str())
                                .map(|k| k.id())
                                .ok()
                                == Some(shortcut.id());
                        if push_matches {
                            commands::trigger_push(app.clone());
                        }
```

（`cfg` 是并行任务已有的 clone；若其写法不同，以现有变量名为准。）

- [ ] **Step 3: setup 追加推送热键注册**

`lib.rs` setup 中，并行任务的奇穴热键注册块**之后**追加：

```rust
            // 推送热键：启用且不与阵容/奇穴热键冲突时注册；失败/冲突只打日志。
            // 冲突判断用解析后比对（same_hotkey），大小写变体不绕过。
            if cfg.napcat.enabled
                && !config::same_hotkey(&cfg.napcat.push_hotkey, &cfg.hotkey)
                && !config::same_hotkey(&cfg.napcat.push_hotkey, &cfg.talent_hotkey)
            {
                if let Err(e) = gs.register(cfg.napcat.push_hotkey.as_str()) {
                    eprintln!("[jjc-guide] 推送热键 {} 注册失败：{e}", cfg.napcat.push_hotkey);
                }
            } else if cfg.napcat.enabled {
                eprintln!(
                    "[jjc-guide] 推送热键 {} 与阵容/奇穴热键冲突，未注册",
                    cfg.napcat.push_hotkey
                );
            }
```

（`gs` 为并行任务已有的 `app.global_shortcut()` 绑定。）

- [ ] **Step 4: set_config 插入推送热键校验与换绑**

`commands.rs` 的 `set_config`：

**4a. 校验前置**（质量评审 Critical：必须放在 `plan_hotkey_update` 执行**之前**、且**不设「是否变化」前提**——否则"主热键改成推送热键"会绕过冲突检查造成一键双触发，且失败时产生注册分歧）：

```rust
    // 推送热键合法性/冲突校验前置：任何保存只要启用推送就检查（不设「是否变化」前提），
    // 避免「主热键改成推送热键」绕过校验造成一键双触发；纯校验无副作用，失败不产生注册分歧。
    if cfg.napcat.enabled {
        crate::config::validate_hotkey(&cfg.napcat.push_hotkey)?;
        if crate::config::same_hotkey(&cfg.napcat.push_hotkey, &cfg.hotkey)
            || crate::config::same_hotkey(&cfg.napcat.push_hotkey, &cfg.talent_hotkey)
        {
            return Err("推送热键不能与阵容/奇穴热键相同".into());
        }
    }
```

**4b. 换绑块**（在 `plan_hotkey_update` 块之后、`cfg.save()` 之前；触发条件含「启用但未注册」的同值重试）：

```rust
    let push_needs_rebind = cfg.napcat.enabled != old.napcat.enabled
        || cfg.napcat.push_hotkey != old.napcat.push_hotkey
        || (cfg.napcat.enabled
            && !gs.is_registered(cfg.napcat.push_hotkey.as_str()));
    if push_needs_rebind {
        if cfg.napcat.enabled {
            let _ = gs.unregister(old.napcat.push_hotkey.as_str());
            if let Err(e) = gs.register(cfg.napcat.push_hotkey.as_str()) {
                // 回滚：恢复旧推送热键，保证失败后原有热键仍可用。
                let _ = gs.register(old.napcat.push_hotkey.as_str());
                return Err(format!("推送热键注册失败：{e}；已保留旧热键"));
            }
        } else {
            let _ = gs.unregister(old.napcat.push_hotkey.as_str());
        }
    }
```

注意：若 `old.napcat.push_hotkey` 本来就注册失败过（启动期日志），注销失败忽略即可（`let _ =`）。

**4c. `config.rs` 加解析后比对纯函数**（质量评审 Critical：字符串比对可被大小写变体绕过；并行任务的 `plan_hotkey_update` 已用解析后比较堵过同类洞）：

```rust
/// 两个热键字符串是否为同一热键：解析后比较（大小写/写法变体视为相同）；
/// 任一解析失败时退化为字符串比较，避免非法串被误判为相同。
pub fn same_hotkey(a: &str, b: &str) -> bool {
    match (Shortcut::from_str(a), Shortcut::from_str(b)) {
        (Ok(x), Ok(y)) => x == y,
        _ => a == b,
    }
}
```

配单测 `same_hotkey_parses_before_comparing`（大小写变体相同 / 不同热键不同 / 非法串退化字符串比较）。`set_config` 冲突检查与 setup 守卫都用 `same_hotkey`。

- [ ] **Step 5: 编译 + 全量测试**

Run: `cd src-tauri && cargo check 2>&1 | tail -10 && cargo test --lib 2>&1 | tail -15`
Expected: 无 error；lib 单测全绿（并行任务的 hotkey 测试不得破坏）；本任务不引入新 warning（并行任务自身的 TalentState warning 不算）

- [ ] **Step 6: Commit**

```bash
git add src-tauri/src/lib.rs src-tauri/src/commands.rs
git commit -m "feat: register, route and rebind napcat push hotkey"
```

---

### Task 7: 前端 — 「推」按钮与发送反馈

**Files:**
- Modify: `src/main.ts`
- Modify: `src/overlay.css`

- [ ] **Step 1: 按钮与状态挂进外壳**

`src/main.ts` 中 `root.innerHTML` 的 `<div class="dragbar-actions">` 内、`#fontsize` 之前加：

```html
      <button id="push" class="collapse-btn push-btn" type="button" title="发送到 QQ 群" aria-label="发送到 QQ 群">推</button>
```

模块级状态与工具函数（`let current` 声明附近）加：

```ts
let cfg: any = null;
let pushStatus: string | null = null;
let pushTimer: ReturnType<typeof setTimeout> | null = null;

function showPushStatus(text: string, autoClearMs?: number): void {
  pushStatus = text;
  if (pushTimer) clearTimeout(pushTimer);
  if (autoClearMs) {
    pushTimer = setTimeout(() => {
      pushStatus = null;
      renderCurrent();
    }, autoClearMs);
  }
  renderCurrent();
}
```

`renderCurrent` 改为：

```ts
function renderCurrent(): void {
  if (current) renderCard(cardRoot(), current, latestMetrics);
  if (pushStatus) {
    const line = document.createElement("div");
    line.className = "push-status";
    line.textContent = pushStatus;
    const panel = cardRoot().querySelector(".panel");
    (panel ?? cardRoot()).appendChild(line);
  }
}
```

- [ ] **Step 2: 按钮行为与热键事件监听**

`src/main.ts` 尾部（现有 `listen("analysis-metrics", ...)` 之后）追加：

```ts
const pushBtn = root.querySelector<HTMLButtonElement>("#push")!;
pushBtn.addEventListener("mousedown", (e) => e.stopPropagation());
pushBtn.addEventListener("click", async () => {
  if (pushBtn.disabled) return;
  pushBtn.disabled = true;
  const old = pushBtn.textContent;
  pushBtn.textContent = "…";
  try {
    await invoke("push_message");
    showPushStatus("✓ 已发送到群", 2000);
  } catch (e) {
    showPushStatus("发送失败：" + String(e));
  } finally {
    pushBtn.disabled = false;
    pushBtn.textContent = old;
  }
});

// 全局热键推送的结果由后端 push-result 事件回传。
listen("push-result", (e: any) => {
  const p = e?.payload;
  if (p?.ok) showPushStatus("✓ 已发送到群", 2000);
  else showPushStatus("发送失败：" + String(p?.error ?? "未知错误"));
});
```

- [ ] **Step 3: 复用模块级 cfg 并按开关隐藏按钮**

`src/main.ts` 的启动 IIFE 中 `const cfg: any = await invoke("get_config");` 改为：

```ts
  cfg = await invoke("get_config");
  pushBtn.hidden = !cfg?.napcat?.enabled;
```

IIFE 内手动纠错路径也要同步模块级 `cfg`，否则后续设置面板保存会把旧的 `own_combo` 写回去——把

```ts
        await invoke("set_config", { cfg: { ...cfg, own_combo: own } });
```

改为

```ts
        cfg = { ...cfg, own_combo: own };
        await invoke("set_config", { cfg });
```

（`own` 变量名以 `renderPicker` 回调现有参数为准，即该行所在闭包内的己方组合值。）其余引用 `cfg` 的地方不变（现在指向模块级变量，`set_config` 后会被 Step 8 更新）。

- [ ] **Step 4: 样式**

`src/overlay.css` 末尾追加：

```css
/* NapCat 推送：按钮态与结果行 */
.push-status {
  padding: 4px 8px;
  font-size: calc(10px * var(--font-scale));
  color: #ff9e64;
  line-height: 1.4;
}
.push-btn[disabled] { opacity: .5; cursor: default; }
```

- [ ] **Step 5: 校验**

Run: `npx tsc --noEmit && npx vite build`
Expected: 无 TypeScript 错误，vite 构建成功

- [ ] **Step 6: Commit**

```bash
git add src/main.ts src/overlay.css
git commit -m "feat: add push button with send feedback on overlay"
```

---

### Task 8: 前端 — NapCat 设置区块

> **执行期改写**：原方案是 dragbar ⚙ 按钮 + 独立 `#settings` 面板；但并行任务已把热键设置行做进了 `renderPicker`（picker 即设置区），独立面板会重复且风格分裂。改为 **NapCat 四行 + 启用开关直接并入 picker**（`settings-divider` 分隔），保存走 `set_config`，`onHotkey` 字段联合类型扩为含 `"push_hotkey"`（`next` 构造区分 `cfg.napcat.push_hotkey` 路径），`onNapcat` 回调保存后刷新 `pushBtn` 显隐。token 行 `type="password"`、群号行 `inputmode="numeric"`。以下原文仅存档，以本注记为准。

**Files:**
- Modify: `src/main.ts`
- Modify: `src/overlay.css`

- [ ] **Step 1: 外壳加 ⚙ 按钮与设置容器**

`root.innerHTML` 中 `dragbar-actions` 内、`#push` 之前加：

```html
      <button id="settings-btn" class="collapse-btn" type="button" title="设置" aria-label="设置">⚙</button>
```

`<div id="picker"></div>` 之前加：

```html
    <div id="settings" hidden></div>
```

- [ ] **Step 2: 设置面板开合与保存**

`src/main.ts` 尾部追加（与 Task 7 的按钮代码并列）：

```ts
const settingsBtn = root.querySelector<HTMLButtonElement>("#settings-btn")!;
const settingsEl = root.querySelector<HTMLElement>("#settings")!;
settingsBtn.addEventListener("mousedown", (e) => e.stopPropagation());
settingsBtn.addEventListener("click", () => {
  if (!settingsEl.hidden) {
    settingsEl.hidden = true;
    return;
  }
  const n = cfg?.napcat ?? {};
  settingsEl.innerHTML = `
    <div class="settings-title">NapCat 推送</div>
    <div class="settings-row"><label for="set-url">API 地址</label><input id="set-url" type="text" /></div>
    <div class="settings-row"><label for="set-token">Token</label><input id="set-token" type="password" /></div>
    <div class="settings-row"><label for="set-group">群号</label><input id="set-group" type="text" inputmode="numeric" /></div>
    <div class="settings-row"><label for="set-hotkey">推送热键</label><input id="set-hotkey" type="text" /></div>
    <div class="settings-row"><label for="set-enabled">启用</label><input id="set-enabled" type="checkbox" /></div>
    <div class="picker-foot"><button id="set-save" type="button">保存</button><span id="set-hint" class="hint" role="status" aria-live="polite" hidden></span></div>`;
  const set = (sel: string, value: string): void => {
    (settingsEl.querySelector(sel) as HTMLInputElement).value = value;
  };
  set("#set-url", n.url ?? "");
  set("#set-token", n.token ?? "");
  set("#set-group", n.group_id ? String(n.group_id) : "");
  set("#set-hotkey", n.push_hotkey ?? "");
  (settingsEl.querySelector("#set-enabled") as HTMLInputElement).checked = n.enabled !== false;
  settingsEl.hidden = false;
});

settingsEl.addEventListener("click", async (ev) => {
  const target = ev.target as HTMLElement;
  if (target.id !== "set-save") return;
  const val = (sel: string): string =>
    (settingsEl.querySelector(sel) as HTMLInputElement).value.trim();
  const napcat = {
    url: val("#set-url"),
    token: val("#set-token"),
    group_id: Number(val("#set-group")) || 0,
    push_hotkey: val("#set-hotkey"),
    enabled: (settingsEl.querySelector("#set-enabled") as HTMLInputElement).checked,
  };
  const hint = settingsEl.querySelector<HTMLElement>("#set-hint")!;
  try {
    cfg = { ...cfg, napcat };
    await invoke("set_config", { cfg });
    pushBtn.hidden = !napcat.enabled;
    hint.textContent = "已保存";
    hint.hidden = false;
  } catch (e) {
    hint.textContent = "保存失败：" + String(e);
    hint.hidden = false;
  }
});
```

（`cfg` 若为 null——`get_config` 尚未返回——直接 `{ ...cfg }` 会是 `{...null}`，合法且不改其它字段；`napcat` 仍会写入完整对象。）

- [ ] **Step 3: 样式**

`src/overlay.css` 末尾（Task 7 追加内容之后）继续追加：

```css
/* NapCat 设置区块 */
#settings {
  display: grid;
  gap: 5px;
  padding: 6px 8px;
  border-bottom: 1px solid rgba(255, 255, 255, .1);
}
#settings .settings-title { font-size: calc(11px * var(--font-scale)); color: rgba(255, 255, 255, .85); }
#settings .settings-row { display: flex; align-items: center; gap: 6px; }
#settings .settings-row label { width: 62px; color: rgba(255, 255, 255, .7); font-size: calc(10.5px * var(--font-scale)); }
#settings .settings-row input[type="text"],
#settings .settings-row input[type="password"] {
  flex: 1;
  min-width: 0;
  background: rgba(255, 255, 255, .08);
  border: 1px solid rgba(255, 255, 255, .18);
  border-radius: 4px;
  color: inherit;
  padding: 3px 6px;
  font-size: calc(10.5px * var(--font-scale));
}
#settings .settings-row input[type="checkbox"] { accent-color: #58a6ff; }
#settings button { margin-top: 0; }
```

- [ ] **Step 4: 校验**

Run: `npx tsc --noEmit && npx vite build`
Expected: 无 TypeScript 错误，vite 构建成功

- [ ] **Step 5: Commit**

```bash
git add src/main.ts src/overlay.css
git commit -m "feat: add NapCat push settings panel"
```

---

### Task 9: 全量验证 + 真实推送

**Files:**
- 无新文件；回归全部改动

- [ ] **Step 1: Rust 全量测试**

Run: `cd src-tauri && cargo test 2>&1 | tail -30`
Expected: lib 单测 + `recognition_real` 集成测试全部 `ok`；若有与本任务无关的既有失败，记录并单独确认（不得静默跳过）。

- [ ] **Step 2: 前端全量校验**

Run: `npx tsc --noEmit && npx vite build`
Expected: 通过

- [ ] **Step 3: 真实推送验证（需用户确认）**

先向用户确认："现在往欢乐英语JJC（940281944）发一条真实测试消息吗？"得到同意后执行：

Run: `cd src-tauri && cargo test --lib push -- --nocapture`（先确保推导测试绿）
然后写一个临时 `#[test] #[ignore]` 级别的手动验证不引入仓库——改用一次性 shell 直调 API 验证连通性仍在：

```bash
curl -s -X POST http://120.48.178.102:3000/send_group_msg \
  -H "Authorization: Bearer P-80YTv4CezBlDwG" -H "Content-Type: application/json" \
  -d '{"group_id":940281944,"message":"【JJC】测试：jjc-guide 推送链路验证，稍后可忽略。"}'
```

Expected: `{"status":"ok","retcode":0,...}`

之后让用户在 Windows 上跑 `npm run dev`，识别后点「推」按钮验证端到端（本机 macOS 不跑 Tauri GUI）。

- [ ] **Step 4: Commit（如有收尾改动）**

```bash
git add -A
git commit -m "chore: verify napcat push end to end"
```
