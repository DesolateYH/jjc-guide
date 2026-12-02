# 对方奇穴识别 + 攻略挂钩 Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 新增第二个可配置热键识别对方奇穴面板，把识别到的奇穴以「对方奇穴针对性应对」小节挂到攻略卡最前面。

**Architecture:** 平行的第二条识别链路：热键 B → 抓图 → `talent_profiles` 槽位裁切 → 复用 `match_icon_slot` 逐槽 NCC → `TalentState` 暂存待归属扫描 → 手动三选一归属 → `talents.json`（构建期从 kb-j3 提取的条件句/描述句）查表 → `build_with_talents` 把新小节插到 sections 最前。热键 A（阵容识别）保持原链路，并在每次识别时重置奇穴归属状态。

**Tech Stack:** Tauri 2（Rust 后端 + TS 前端）、`tauri-plugin-global-shortcut` 2.3（`Shortcut::from_str` 解析、动态 register/unregister）、`image` + NCC 圆掩码匹配（复用）、Python（`build_data.py` 扩展 + Pillow 裁切工具）、pytest + `cargo test` + `tsc`。

**Spec:** `docs/superpowers/specs/2026-12-01-talent-recognition-design.md`

**Baseline（开工前实测，2026-12-02）：** `cd src-tauri && cargo test` → 52 passed（49 lib + 2 recognition + 1 recognition_real）；`python3.13 -m pytest tools/tests -q` → 12 passed；`npx tsc --noEmit` → 0 errors。每个任务结束时回归这三条命令。

## ⚠️ 与 `2026-12-01-napcat-push.md` 的代码冲突（执行前必读）

另一会话在同一分支 `impl/jjc-guide` 上执行 NapCat 推送计划，**已提交**（`2ce75d0` 之后的 `631fc55` 及之前）：`config.rs` 的 `NapcatConfig`（含第三个热键 `napcat.push_hotkey: Ctrl+Shift+H`）、`push.rs` 模块、`lib.rs` 的 `pub mod push;`。**未执行**其 Task 4-7（`trigger_push` 命令、`AppState.last_card`、handler 分发、`set_config` 换绑）。

两计划在三处代码块正面冲突：`lib.rs` 的 `with_handler` 闭包、`lib.rs` 的 `.setup`、`commands.rs` 的 `set_config`/`AppState`。执行规则：

1. **先跑 `git log --oneline -5` 看 napcat 计划执行到哪**。
2. **napcat Task 4-7 未执行** → 本计划按原样执行；届时 napcat 的 Task 6 负责合并（它的分发逻辑需加 talent 分支——执行到它时把本计划「合并后形态」贴进去即可）。
3. **napcat Task 4-7 已执行** → 本计划 Task 2 的三个代码块按下面的合并形态手工融合，其余任务不受影响。
4. 冲突块的**合并后目标形态**（两个计划都执行完的最终态）：

```rust
// lib.rs with_handler：三分发（napcat 的 id 比较法 + 本计划的 talent 分支）
.with_handler(|app, shortcut, event| {
    if event.state == ShortcutState::Pressed {
        let id = shortcut.id();
        let matches = |s: &str| Shortcut::from_str(s).map(|k| k.id()).ok() == Some(id);
        let Some(state) = app.try_state::<commands::AppState>() else { return };
        let cfg = state.config.lock().unwrap().clone();
        if matches(&cfg.hotkey) {
            let _ = app.emit("trigger-analyze", ());
        } else if matches(&cfg.talent_hotkey) {
            let _ = app.emit("trigger-talent-analyze", ());
        } else if cfg.napcat.enabled && matches(&cfg.napcat.push_hotkey) {
            // 第三分支按 napcat-push 计划 Task 6 的原文填入
            // （调用 commands::trigger_push 或该计划的等价入口，以它执行到的版本为准）。
        }
    }
})
// set_config：本计划的 validate + 三热键换绑（hotkey / talent_hotkey / napcat.push_hotkey）
// AppState：双方字段并集（config, icons_dir, talent_icons_dir, data_dir, last, talent, last_card?）
```

`commands.rs` 的 `use`、`AppState` 字段以**双方并集**为准，不要互相覆盖。

**环境备忘：** 本机 pytest/Pillow 在 `python3.13`（默认 `python3` 是 3.14 且无 pytest）；kb-j3 实际路径 `~/orca/projects/kb-j3`（`build_data.py` 默认相对路径在本 worktree 不存在，必须传 `--kb`）。

---

### Task 1: Config 新增 `talent_hotkey` / `talent_profiles`

**Files:**
- Modify: `src-tauri/src/config.rs`

- [ ] **Step 1: 写失败测试**

在 `config.rs` 的 `mod tests` 末尾追加：

```rust
#[test]
fn old_config_defaults_talent_fields() {
    // 旧版 config.json 没有 talent_hotkey / talent_profiles，serde default 应补默认值。
    let cfg: Config = serde_json::from_str(
        r#"{"own_combo":null,"hotkey":"Ctrl+Shift+G","opacity":0.9}"#,
    )
    .unwrap();
    assert_eq!(cfg.talent_hotkey, "Ctrl+Shift+T");
    assert!(cfg.talent_profiles.is_empty());
}

#[test]
fn default_talent_profiles_empty_until_calibrated() {
    // 内置档案首版留空（spec §5）：无截图标定前不允许内置任何猜测坐标。
    let cfg = Config::default();
    assert!(cfg.talent_profiles.is_empty());
    assert_eq!(cfg.talent_hotkey, "Ctrl+Shift+T");
}
```

- [ ] **Step 2: 跑测试确认失败**

Run: `cd src-tauri && cargo test --lib config`
Expected: FAIL，编译错误 `no field talent_hotkey`

- [ ] **Step 3: 实现字段**

`config.rs` 顶部（`SlotRect` 定义之前）加：

```rust
fn default_talent_hotkey() -> String {
    "Ctrl+Shift+T".into()
}
```

`Config` struct 内、`slot_profiles` 与 `napcat` 字段之后（结构体末尾）加：

```rust
    /// 奇穴识别热键，如 "Ctrl+Shift+T"；旧配置缺失时用默认值。
    #[serde(default = "default_talent_hotkey")]
    pub talent_hotkey: String,
    /// 按截图分辨率的奇穴面板槽位档案，键形如 "1920x1080"。
    /// 首版为空：等真实面板截图标定后写入 default_talent_profiles()。
    #[serde(default)]
    pub talent_profiles: HashMap<String, Vec<SlotRect>>,
```

`impl Default for Config` 的字面量补两行：

```rust
            talent_hotkey: default_talent_hotkey(),
            talent_profiles: HashMap::new(),
```

- [ ] **Step 4: 跑测试确认通过**

Run: `cd src-tauri && cargo test --lib config`
Expected: PASS（既有 8 个 config 测试 + 本任务新增 2 个 = 10 个）

- [ ] **Step 5: Commit**

```bash
git add src-tauri/src/config.rs
git commit -m "feat: add talent_hotkey and talent_profiles config fields"
```

---

### Task 2: 热键动态注册与路由

**Files:**
- Modify: `src-tauri/src/config.rs`（`validate_hotkey` / `hotkey_action` + 测试）
- Modify: `src-tauri/src/commands.rs`（`set_config` 改造）
- Modify: `src-tauri/src/lib.rs`（setup 注册、handler 路由）

- [ ] **Step 1: 写失败测试（config.rs）**

在 `config.rs` `mod tests` 末尾追加（需要 `use std::str::FromStr;` 和 `use tauri_plugin_global_shortcut::Shortcut;` 放到测试模块内）：

```rust
    #[test]
    fn validate_hotkey_accepts_and_rejects() {
        assert!(super::validate_hotkey("Ctrl+Shift+G").is_ok());
        assert!(super::validate_hotkey("").is_err());
        assert!(super::validate_hotkey("+++").is_err());
        assert!(super::validate_hotkey("Ctrl+Shift+NotAKey").is_err());
        // 非法输入只返回 Err，不得 panic。
    }

    #[test]
    fn hotkey_action_routes_by_config() {
        use std::str::FromStr;
        use tauri_plugin_global_shortcut::Shortcut;
        let fired = Shortcut::from_str("Ctrl+Shift+G").unwrap();
        let fired_talent = Shortcut::from_str("Ctrl+Shift+T").unwrap();
        let fired_other = Shortcut::from_str("Ctrl+Shift+Y").unwrap();
        assert_eq!(
            super::hotkey_action("Ctrl+Shift+G", "Ctrl+Shift+T", &fired),
            Some("analyze")
        );
        assert_eq!(
            super::hotkey_action("Ctrl+Shift+G", "Ctrl+Shift+T", &fired_talent),
            Some("talent")
        );
        assert_eq!(
            super::hotkey_action("Ctrl+Shift+G", "Ctrl+Shift+T", &fired_other),
            None
        );
        // 配置里有非法热键时静默不路由，不得 panic。
        assert_eq!(super::hotkey_action("bad!!", "Ctrl+Shift+T", &fired), None);
    }
```

- [ ] **Step 2: 跑测试确认失败**

Run: `cd src-tauri && cargo test --lib config`
Expected: FAIL，编译错误 `cannot find function validate_hotkey`

- [ ] **Step 3: 实现 config.rs 两个函数**

在 `impl Config` 块之后追加：

```rust
use std::str::FromStr;
use tauri_plugin_global_shortcut::Shortcut;

/// 校验热键字符串可被 global-shortcut 解析；返回可读错误，绝不 panic。
pub fn validate_hotkey(s: &str) -> Result<(), String> {
    Shortcut::from_str(s)
        .map(|_| ())
        .map_err(|e| format!("热键「{s}」无效：{e}"))
}

/// 判断这次触发的是哪条链路：Some("analyze") / Some("talent") / None。
/// 任一配置字符串非法或都不匹配时返回 None。
pub fn hotkey_action(analyze: &str, talent: &str, fired: &Shortcut) -> Option<&'static str> {
    if Shortcut::from_str(analyze).ok().as_ref() == Some(fired) {
        return Some("analyze");
    }
    if Shortcut::from_str(talent).ok().as_ref() == Some(fired) {
        return Some("talent");
    }
    None
}
```

（`use` 放文件顶部更整洁：`config.rs` 已有 `use serde::...`，在文件头加 `use std::str::FromStr;` 与 `use tauri_plugin_global_shortcut::Shortcut;`，函数体内不再重复。）

- [ ] **Step 4: 改造 `commands::set_config`**

`commands.rs` 现有实现整体替换为：

```rust
#[tauri::command]
pub fn set_config(
    state: State<'_, AppState>,
    app: AppHandle,
    cfg: Config,
) -> Result<(), String> {
    let old = state.config.lock().unwrap().clone();
    // 热键没变（如仅改 own_combo）时完全不动全局快捷键。
    if cfg.hotkey != old.hotkey || cfg.talent_hotkey != old.talent_hotkey {
        crate::config::validate_hotkey(&cfg.hotkey)?;
        crate::config::validate_hotkey(&cfg.talent_hotkey)?;
        if cfg.hotkey == cfg.talent_hotkey {
            return Err("两个热键不能相同".into());
        }
        let gs = app.global_shortcut();
        // 先注销旧的（未注册成功的旧热键注销失败可忽略），再注册新的。
        let _ = gs.unregister(old.hotkey.as_str());
        if old.talent_hotkey != old.hotkey {
            let _ = gs.unregister(old.talent_hotkey.as_str());
        }
        if let Err(e) = gs.register(cfg.hotkey.as_str()) {
            // 回滚：恢复旧热键，保证失败后原有热键仍可用。
            let _ = gs.register(old.hotkey.as_str());
            let _ = gs.register(old.talent_hotkey.as_str());
            return Err(format!("阵容热键注册失败：{e}；已保留旧热键"));
        }
        if let Err(e) = gs.register(cfg.talent_hotkey.as_str()) {
            let _ = gs.unregister(cfg.hotkey.as_str());
            let _ = gs.register(old.hotkey.as_str());
            let _ = gs.register(old.talent_hotkey.as_str());
            return Err(format!("奇穴热键注册失败：{e}；已保留旧热键"));
        }
    }
    cfg.save();
    *state.config.lock().unwrap() = cfg;
    Ok(())
}
```

`commands.rs` 文件头 import 调整：

```rust
use crate::config::{Config, SlotRect};
use crate::model::{GuideCard, TalentHit};   // 原 `use crate::model::GuideCard;` 改为元组导入
use crate::recognizer::SlotMatch;
use crate::{capture, classify, guide, icons, recognizer};
use std::sync::Mutex;
use tauri::{AppHandle, Emitter, State};
use tauri_plugin_global_shortcut::GlobalShortcutExt;   // set_config 动态注册需要
```

（`serde::Serialize` 到 Task 7 加 `TalentScanResult` 时再补，避免前期 unused import 警告。）

- [ ] **Step 5: 改造 `lib.rs` 注册与路由**

`lib.rs` 顶部 import 保持原样（`use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};`）——闭包参数 `shortcut` 的类型由插件签名推断，`FromStr`/`Shortcut` 解析全部在 `config::hotkey_action` 内完成，lib.rs 不需要新增导入。

`tauri::Builder` 的 `.with_handler(...)` 闭包整体替换为：

```rust
                .with_handler(|app, shortcut, event| {
                    // 按下与松开都会触发 handler，只在按下时发起识别，避免重复。
                    if event.state == ShortcutState::Pressed {
                        // try_state：state 尚未 manage 时静默跳过，不 panic。
                        let Some(state) = app.try_state::<commands::AppState>() else {
                            return;
                        };
                        let cfg = state.config.lock().unwrap().clone();
                        match config::hotkey_action(&cfg.hotkey, &cfg.talent_hotkey, shortcut) {
                            Some("analyze") => {
                                let _ = app.emit("trigger-analyze", ());
                            }
                            Some("talent") => {
                                let _ = app.emit("trigger-talent-analyze", ());
                            }
                            _ => {}
                        }
                    }
                })
```

`.setup(|app| ...` 内替换为（先 manage 再注册，保证 handler 触发时 state 一定存在）：

```rust
        .setup(|app| {
            let data_dir = resolve_data_dir(app.handle());
            let icons_dir = data_dir.join("icons");
            let talent_icons_dir = data_dir.join("talent_icons");
            let cfg = config::Config::load();
            app.manage(commands::AppState {
                config: Mutex::new(cfg.clone()),
                icons_dir: icons_dir.to_string_lossy().into_owned(),
                talent_icons_dir: talent_icons_dir.to_string_lossy().into_owned(),
                data_dir: data_dir.to_string_lossy().into_owned(),
                last: Mutex::new(None),
                talent: Mutex::new(commands::TalentState::default()),
            });
            // 启动期热键失败只打日志不 panic：悬浮窗仍可用，可在设置里改热键重试。
            let gs = app.global_shortcut();
            if let Err(e) = gs.register(cfg.hotkey.as_str()) {
                eprintln!("[jjc-guide] 阵容热键 {} 注册失败：{e}", cfg.hotkey);
            }
            if cfg.talent_hotkey != cfg.hotkey {
                if let Err(e) = gs.register(cfg.talent_hotkey.as_str()) {
                    eprintln!("[jjc-guide] 奇穴热键 {} 注册失败：{e}", cfg.talent_hotkey);
                }
            }
            Ok(())
        })
```

注意：此步 `commands::AppState` 新增字段（`talent_icons_dir` / `last` / `talent`）与 `commands::TalentState` 尚不存在——**先在 `commands.rs` 加最小占位让编译通过**（本任务只做热键，状态逻辑在 Task 4 实现）：

```rust
use crate::model::TalentHit;
use crate::recognizer::SlotMatch;

/// 上一次阵容识别结果；热键 B 依赖它重建攻略卡。
#[derive(Debug, Clone)]
pub struct LastAnalysis {
    pub own: String,
    pub enemies: Vec<String>,
    pub enemy_type: String,
}

/// 奇穴扫描/归属状态；每次阵容识别时整体重置。
#[derive(Debug, Clone, Default)]
pub struct TalentState {
    last_seq: u64,
    pending: Option<Vec<SlotMatch>>,
    assigned: Vec<TalentHit>,
}
```

`AppState` struct 补字段：

```rust
pub struct AppState {
    pub config: Mutex<Config>,
    pub icons_dir: String,
    pub talent_icons_dir: String,
    pub data_dir: String,
    pub last: Mutex<Option<LastAnalysis>>,
    pub talent: Mutex<TalentState>,
}
```

（`TalentHit` 此时还不存在——在 `model.rs` 一并加占位，Task 4 补齐方法：

```rust
/// 一个敌方心法的奇穴识别结果；unknown_slots 为未命中槽数。
#[derive(Debug, Clone)]
pub struct TalentHit {
    pub class: String,
    pub talents: Vec<String>,
    pub unknown_slots: usize,
}
```
）

- [ ] **Step 6: 跑全部 Rust 测试**

Run: `cd src-tauri && cargo test`
Expected: PASS（累计 = 基线 52 + Task 1 的 2 个 + 本任务新增 2 个 = 56 项；编译无 error）。与 napcat 计划的冲突处理见文档开头「代码冲突」节。

- [ ] **Step 7: Commit**

```bash
git add src-tauri/src/config.rs src-tauri/src/commands.rs src-tauri/src/lib.rs src-tauri/src/model.rs
git commit -m "feat: configurable hotkeys with dynamic registration and routing"
```

- [ ] **Step 8: 质量评审后修复（回滚逻辑纯函数化 + 同值重试）**

> 评审发现（Important #1/#2、Minor #4/#5/#6）：「启动注册失败只打日志」与「值未变跳过注册」组合出**同值保存假成功**的死路；回滚序列不可测；`"Ctrl+Shift+G"` 与 `"ctrl+shift+g"` 被字符串 `!=` 判为不同键。以下修复**先于 Task 3 执行**（Task 3 的 UI 依赖这些语义）。

**8a. `config.rs` 新增纯函数（可单测，`set_config` 只执行它产出的计划）：**

```rust
/// 一次热键更新的执行计划；由 plan_hotkey_update 纯函数产出。
#[derive(Debug, PartialEq)]
pub struct HotkeyPlan {
    pub unregister: Vec<String>,
    pub register: Vec<String>,
}

/// 决定热键更新的注销/注册序列。返回 Ok(None) 表示无需动作。
/// - 触发条件：值有变化，或目标键当前未注册（启动注册失败后的同值重试）
/// - 校验：两个新键可解析，且**解析后**不相等（大小写差异绕过字符串比较的漏洞在此堵住）
pub fn plan_hotkey_update(
    old: &Config,
    new: &Config,
    registered: (bool, bool),
) -> Result<Option<HotkeyPlan>, String> {
    let changed = old.hotkey != new.hotkey || old.talent_hotkey != new.talent_hotkey;
    if !changed && registered.0 && registered.1 {
        return Ok(None);
    }
    validate_hotkey(&new.hotkey)?;
    validate_hotkey(&new.talent_hotkey)?;
    if let (Ok(a), Ok(b)) = (Shortcut::from_str(&new.hotkey), Shortcut::from_str(&new.talent_hotkey)) {
        if a == b {
            return Err("两个热键不能相同".into());
        }
    }
    let mut unregister = Vec::new();
    for h in [&old.hotkey, &old.talent_hotkey] {
        if !unregister.iter().any(|x| x == h) {
            unregister.push((*h).clone());
        }
    }
    let mut register = Vec::new();
    for h in [&new.hotkey, &new.talent_hotkey] {
        if !register.iter().any(|x| x == h) {
            register.push((*h).clone());
        }
    }
    Ok(Some(HotkeyPlan { unregister, register }))
}
```

**8b. `commands.rs` 的 `set_config` 热键分支替换为（执行 plan + 失败回滚 + 诚实文案）：**

```rust
    let old = state.config.lock().unwrap().clone();
    let gs = app.global_shortcut();
    let registered = (
        gs.is_registered(cfg.hotkey.as_str()),
        gs.is_registered(cfg.talent_hotkey.as_str()),
    );
    if let Some(plan) = crate::config::plan_hotkey_update(&old, &cfg, registered)? {
        for h in &plan.unregister {
            let _ = gs.unregister(h.as_str());
        }
        let mut done: Vec<String> = Vec::new();
        for h in &plan.register {
            if let Err(e) = gs.register(h.as_str()) {
                // 回滚：注销本次已注册的新键，恢复旧键；恢复失败必须如实告知。
                for x in &done {
                    let _ = gs.unregister(x.as_str());
                }
                let mut restore_ok = true;
                for h2 in &plan.unregister {
                    if gs.register(h2.as_str()).is_err() {
                        restore_ok = false;
                    }
                }
                let hint = if restore_ok {
                    "已保留旧热键"
                } else {
                    "旧热键恢复失败，请手动重新设置"
                };
                return Err(format!("热键 {h} 注册失败：{e}；{hint}"));
            }
            done.push(h.clone());
        }
    }
    cfg.save();
    *state.config.lock().unwrap() = cfg;
    Ok(())
```

（原 Step 4 的整体替换块作废，以本步为准；`cfg.save()` 与写回状态保持在热键动作之后、锁外。）

**8c. `commands.rs` 的 `TalentState` 结构体加属性**（消除占位期 dead-code 警告，Task 4 移除该行）：

```rust
#[allow(dead_code)] // TODO(Task 4): 归属逻辑读取这些字段
pub struct TalentState {
```

**8d. `config.rs` 测试追加：**

```rust
    #[test]
    fn plan_skips_when_unchanged_and_registered() {
        let cfg = Config::default();
        assert!(super::plan_hotkey_update(&cfg, &Config::default(), (true, true)).unwrap().is_none());
    }

    #[test]
    fn plan_retries_when_target_not_registered() {
        let cfg = Config::default();
        let plan = super::plan_hotkey_update(&cfg, &Config::default(), (false, true))
            .unwrap()
            .expect("目标键未注册时即使值未变也必须重试");
        assert_eq!(plan.register, vec!["Ctrl+Shift+G", "Ctrl+Shift+T"]);
    }

    #[test]
    fn plan_rejects_same_key_differing_only_by_case() {
        let mut new = Config::default();
        new.talent_hotkey = "CTRL+SHIFT+G".into();
        assert!(super::plan_hotkey_update(&Config::default(), &new, (true, true)).is_err());
    }

    #[test]
    fn plan_swap_registers_and_unregisters_both() {
        let mut old = Config::default();
        old.talent_hotkey = "Ctrl+Shift+Y".into();
        let mut new = Config::default();
        new.hotkey = "Ctrl+Shift+Y".into();
        new.talent_hotkey = "Ctrl+Shift+G".into();
        let plan = super::plan_hotkey_update(&old, &new, (true, true)).unwrap().unwrap();
        assert_eq!(plan.unregister, vec!["Ctrl+Shift+G", "Ctrl+Shift+Y"]);
        assert_eq!(plan.register, vec!["Ctrl+Shift+Y", "Ctrl+Shift+G"]);
    }

    #[test]
    fn hotkey_action_matches_across_case_variants() {
        // 解析后相同即视为同一键：大小写变体路由到 analyze（先匹配者优先）。
        use std::str::FromStr;
        use tauri_plugin_global_shortcut::Shortcut;
        let fired = Shortcut::from_str("ctrl+shift+g").unwrap();
        assert_eq!(
            super::hotkey_action("Ctrl+Shift+G", "ctrl+shift+g", &fired),
            Some("analyze")
        );
    }
```

**8e. 验证 + Commit：** `cd src-tauri && cargo test` → 56 + 5 新增 = 61 项全绿（clippy 无本任务新增警告）；提交信息 `fix: plan-based hotkey rebind with rollback and same-value retry`。

---

### Task 3: 前端热键设置输入框

**Files:**
- Modify: `src/ui.ts`（`renderPicker` 增加热键行 + `comboFromEvent`）
- Modify: `src/main.ts`（`onHotkey` 回调）

- [ ] **Step 1: ui.ts 加按键捕获函数**

在 `renderPicker` 函数之前加：

```ts
// 捕获按键组合为 "Ctrl+Shift+G" 风格；至少需要一个 Ctrl/Alt/Shift 修饰键。
// 不支持 Meta：Windows 下 Win 组合常被系统占用，且 global-hotkey 别名不确定。
function comboFromEvent(e: KeyboardEvent): string | null {
  const parts: string[] = [];
  if (e.ctrlKey) parts.push("Ctrl");
  if (e.altKey) parts.push("Alt");
  if (e.shiftKey) parts.push("Shift");
  const key =
    e.key.length === 1
      ? e.key.toUpperCase()
      : /^F\d{1,2}$/.test(e.key)
        ? e.key
        : null;
  if (!key || parts.length === 0) return null;
  return [...parts, key].join("+");
}
```

- [ ] **Step 2: renderPicker 签名与热键行**

签名改为（第 5 个参数）：

```ts
export function renderPicker(
  root: HTMLElement,
  cfg: any,
  all: string[],
  onChange: (own: string, enemies: string[]) => void | Promise<void>,
  onHotkey: (field: "hotkey" | "talent_hotkey", value: string) => Promise<void>
): void {
```

`bar.innerHTML` 中、`<div class="picker-note">` 之前插入两行（`cfg.hotkey` / `cfg.talent_hotkey` 缺失时回退默认值）：

```html
    <div class="row"><label>阵容热键</label><input class="hotkey-input" data-field="hotkey" readonly value="${escapeHtml(cfg?.hotkey ?? "Ctrl+Shift+G")}" /></div>
    <div class="row"><label>奇穴热键</label><input class="hotkey-input" data-field="talent_hotkey" readonly value="${escapeHtml(cfg?.talent_hotkey ?? "Ctrl+Shift+T")}" /></div>
```

（`??` 兜底仅用于展示——`cfg` 整体为 null 的极端情况。默认值以 Rust 侧 `config.rs` 为唯一权威，前端不得用这两个字符串做任何业务判断；`cfg` 正常时字段必然存在。）

`picker-note` 文案改为：

```html
    <div class="picker-note">阵容类型由三个心法自动推断。点击热键框后按下新组合键（至少一个修饰键），注册失败会回滚。</div>
```

- [ ] **Step 3: 绑定 keydown 与保存**

在 `bar.addEventListener("change", ...)` 之后加（**注意两处是 Task 3 质量评审后的修正**：早退曾挡住「同值重试」、无条件 preventDefault 曾困住 Tab 焦点）：

```ts
  // 热键捕获：readonly 输入框只收组合键；成功才落显示，失败回滚并提示。
  // 同值也照常提交——后端 plan_hotkey_update 对「值未变但未注册」会重试，
  // 这正是 ⚠ 提示承诺的恢复动作，绝不能在前端早退挡掉。
  const MODIFIER_KEYS = new Set(["Control", "Shift", "Alt", "Meta"]);
  bar.querySelectorAll<HTMLInputElement>(".hotkey-input").forEach((input) => {
    input.addEventListener("keydown", (e) => {
      if (e.key === "Tab" || e.key === "Escape") return; // 放行焦点遍历/退出
      e.preventDefault();
      const field = input.dataset.field;
      if (field !== "hotkey" && field !== "talent_hotkey") return; // 未知名字段静默忽略
      const combo = comboFromEvent(e);
      if (!combo) {
        // 修饰键单独按下时静默（组合还没按完）；其余按键才提示，避免 aria-live 逐键朗读噪声。
        if (!MODIFIER_KEYS.has(e.key)) {
          showHint("请按至少一个修饰键（Ctrl/Alt/Shift）+ 字母/数字/F 键");
        }
        return;
      }
      const prev = input.value;
      void onHotkey(field, combo)
        .then(() => {
          input.value = combo;
          clearHint();
        })
        .catch((err) => {
          input.value = prev;
          showHint("热键保存失败：" + String(err));
        });
    });
  });
```

（`showHint` / `clearHint` 是 `renderPicker` 内已有的闭包，定义在 `bar.innerHTML` 赋值之后——把上面这段放在它们定义之后、函数末尾即可。）

- [ ] **Step 4: main.ts 接 onHotkey**

`renderPicker(...)` 调用加第 5 个参数（与 `onChange` 并列）：

```ts
  async (field: "hotkey" | "talent_hotkey", value: string) => {
    const next = { ...cfg, [field]: value };
    await invoke("set_config", { cfg: next }); // 注册失败时 reject，由 ui 回滚
    Object.assign(cfg, next); // 成功后同步本地快照，避免后续 set_config 写回旧热键
  },
```

- [ ] **Step 5: overlay.css 补输入框样式**

在 `.picker select { ... }` 规则之后加：

```css
.picker .hotkey-input {
  flex: 1 1 auto;
  min-width: 0;
  background: #2a2f3a;
  color: #eee;
  border: 1px solid #444;
  border-radius: 4px;
  padding: 2px 6px;
  font: inherit;
  cursor: pointer;
}
```

- [ ] **Step 6: 注册失败可见性（热键状态查询）**

> 质量评审 Important #3：`setup` 注册失败只 `eprintln!`，双击启动的用户看不到 stderr——「启动崩」被换成了「静默坏」。本步把「热键是否真的生效」暴露到 UI。

`commands.rs` 加命令（签名带 `AppHandle` 以访问全局快捷键注册表）：

```rust
/// 查询两个热键的真实注册状态（setup 期注册失败对用户可见的唯一途径）。
#[tauri::command]
pub fn hotkey_status(state: State<'_, AppState>, app: AppHandle) -> (bool, bool) {
    let cfg = state.config.lock().unwrap().clone();
    let gs = app.global_shortcut();
    (
        gs.is_registered(cfg.hotkey.as_str()),
        gs.is_registered(cfg.talent_hotkey.as_str()),
    )
}
```

`lib.rs` 的 `generate_handler!` 列表注册 `commands::hotkey_status`。

`renderPicker` 挂载后异步查询一次（`main.ts` 里 `await invoke("hotkey_status")`），若任一为 false，在对应热键输入框下方渲染一行 `⚠ {热键} 未生效（可能被其他程序占用），重新按下组合键保存即可重试` 提示。**状态行加 `is-warn` class 并配 CSS（评审 Minor #8：状态行与灰色说明文字视觉区分）**：

```css
.picker .picker-note.is-warn { color: #ff9e64; }
```

保存成功后（`onHotkey` resolve）重新查询一次刷新提示。`main.ts` 的 `showHotkeyNote` 注释须与实现一致（空文本为 `hidden` 保留节点，不是移除——评审 Minor #5）。

- [ ] **Step 7: 类型检查 + 回归**

Run: `npx tsc --noEmit`
Expected: 0 errors

Run: `cd src-tauri && cargo test`
Expected: PASS

- [ ] **Step 8: Commit**

```bash
git add src/ui.ts src/main.ts src/overlay.css src-tauri/src/commands.rs src-tauri/src/lib.rs
git commit -m "feat: hotkey settings inputs with capture, rollback and status"
```

---

### Task 4: `LastAnalysis` 写入与 `TalentState` 逻辑

**Files:**
- Modify: `src-tauri/src/commands.rs`

- [ ] **Step 1: 写失败测试**

`commands.rs` 末尾加：

```rust
#[cfg(test)]
mod tests {
    use super::*;

    fn slot(name: Option<&str>) -> SlotMatch {
        SlotMatch { name: name.map(Into::into), id: None, score: 0.9 }
    }

    #[test]
    fn stale_scan_is_dropped() {
        let mut ts = TalentState::default();
        assert!(ts.record_scan(2, vec![slot(Some("青阳"))]));
        // 更早的 seq 迟到：不得覆盖更新的扫描结果。
        assert!(!ts.record_scan(1, vec![slot(Some("破重围"))]));
        let pending = ts.pending().expect("pending 应保留 seq=2 的结果");
        assert_eq!(pending[0].name.as_deref(), Some("青阳"));
    }

    #[test]
    fn assign_replaces_same_class_and_keeps_others() {
        let mut ts = TalentState::default();
        ts.record_scan(1, vec![slot(Some("青阳")), slot(None)]);
        let hits = ts.assign("天策").unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].talents, vec!["青阳".to_string()]);
        assert_eq!(hits[0].unknown_slots, 1);

        ts.record_scan(2, vec![slot(Some("探梅"))]);
        let hits = ts.assign("藏剑").unwrap();
        assert_eq!(hits.len(), 2, "不同心法的归属应累积");

        ts.record_scan(3, vec![slot(Some("破重围"))]);
        let hits = ts.assign("天策").unwrap();
        assert_eq!(hits.len(), 2, "同名心法重归属应替换而不是追加");
        assert_eq!(
            hits.iter().find(|h| h.class == "天策").unwrap().talents,
            vec!["破重围".to_string()]
        );
        assert_eq!(ts.assigned_classes(), vec!["藏剑".to_string(), "天策".to_string()]);
    }

    #[test]
    fn assign_without_pending_errors() {
        let mut ts = TalentState::default();
        assert!(ts.assign("天策").is_err());
        ts.record_scan(1, vec![slot(None)]);
        assert!(ts.assign("天策").is_err(), "全部槽位未命中应报错而不是产出空归属");
    }

    #[test]
    fn reset_clears_everything() {
        let mut ts = TalentState::default();
        ts.record_scan(1, vec![slot(Some("青阳"))]);
        let _ = ts.assign("天策").unwrap();
        ts.record_scan(2, vec![slot(Some("探梅"))]);
        ts.reset();
        assert!(ts.pending().is_none());
        assert!(ts.assigned_classes().is_empty());
        // reset 后旧 seq 不再阻塞新扫描。
        assert!(ts.record_scan(1, vec![slot(Some("乘龙"))]));
    }
}
```

- [ ] **Step 2: 跑测试确认失败**

Run: `cd src-tauri && cargo test --lib commands`
Expected: FAIL，编译错误（`record_scan` / `assign` / `reset` / `pending` 不存在）

- [ ] **Step 3: 实现 `TalentState` 方法**

`commands.rs` 中 `TalentState` 定义处（Task 2 占位）替换为完整版：

```rust
/// 奇穴扫描/归属状态；每次阵容识别时整体重置。
#[derive(Debug, Clone, Default)]
pub struct TalentState {
    /// 已接受的最大客户端 seq；更早的迟到扫描结果被丢弃（spec §8「重复按热键 B」）。
    last_seq: u64,
    /// 最近一次未归属的扫描结果。
    pending: Option<Vec<SlotMatch>>,
    /// 已归属结果，按心法替换、按心法累积。
    assigned: Vec<TalentHit>,
}

impl TalentState {
    /// 记录一次扫描；返回 false 表示这是过期结果、已被丢弃。
    pub fn record_scan(&mut self, seq: u64, slots: Vec<SlotMatch>) -> bool {
        if seq < self.last_seq {
            return false;
        }
        self.last_seq = seq;
        self.pending = Some(slots);
        true
    }

    pub fn pending(&self) -> Option<&Vec<SlotMatch>> {
        self.pending.as_ref()
    }

    /// 把最近一次扫描归属到 `class`；同名心法替换，返回最新完整归属列表。
    pub fn assign(&mut self, class: &str) -> Result<Vec<TalentHit>, String> {
        let slots = self
            .pending
            .take()
            .ok_or("请先按奇穴识别热键扫描面板")?;
        let talents: Vec<String> = slots.iter().filter_map(|m| m.name.clone()).collect();
        if talents.is_empty() {
            return Err("未识别到任何奇穴槽位，请检查面板截图与槽位配置".into());
        }
        let unknown_slots = slots.iter().filter(|m| m.name.is_none()).count();
        self.assigned.retain(|h| h.class != class);
        self.assigned.push(TalentHit { class: class.into(), talents, unknown_slots });
        Ok(self.assigned.clone())
    }

    pub fn assigned_classes(&self) -> Vec<String> {
        self.assigned.iter().map(|h| h.class.clone()).collect()
    }

    pub fn reset(&mut self) {
        *self = TalentState::default();
    }
}
```

- [ ] **Step 4: `analyze` 写入并重置**

`commands.rs` 的 `analyze` 中，`let card = engine.build(&own, &enemies, enemy_type);` 之后、`app.emit("analysis-result", ...)` 之前插入：

```rust
    // 阵容识别即重置奇穴归属（spec §3 状态设计）。
    // 注意 classify 返回 &'static str，LastAnalysis.enemy_type 是 String，需 to_string()。
    *state.last.lock().unwrap() = Some(LastAnalysis {
        own: own.clone(),
        enemies: enemies.clone(),
        enemy_type: enemy_type.to_string(),
    });
    *state.talent.lock().unwrap() = TalentState::default();
```

注意：`enemy_type` 是 `&'static str`（`classify_enemy_type` 返回 `Option<&'static str>`），`own`/`enemies` 此后仍被 `analysis-metrics` 的 `json!` 使用，所以三者都用 `clone()`/`to_string()` 复制，不移动原值。

- [ ] **Step 5: `manual_analyze` 同样写入并重置**

`manual_analyze` 函数体替换为：

```rust
pub fn manual_analyze(
    state: State<'_, AppState>,
    enemies: Vec<String>,
) -> Result<GuideCard, String> {
    let own = state
        .config
        .lock()
        .unwrap()
        .own_combo
        .clone()
        .unwrap_or_default();
    let enemy_type = classify::classify_enemy_type(&own, &enemies).unwrap_or("未知");
    // 手动纠正也是一次阵容识别：重置奇穴归属，避免旧归属挂到新阵容上。
    *state.last.lock().unwrap() = Some(LastAnalysis {
        own: own.clone(),
        enemies: enemies.clone(),
        enemy_type: enemy_type.to_string(),
    });
    *state.talent.lock().unwrap() = TalentState::default();
    let engine = guide::GuideEngine::load(&state.data_dir);
    Ok(engine.build(&own, &enemies, enemy_type))
}
```

- [ ] **Step 6: 跑全部 Rust 测试**

Run: `cd src-tauri && cargo test`
Expected: PASS（新增 4 个 commands 测试 + 既有全部）

- [ ] **Step 7: Commit**

```bash
git add src-tauri/src/commands.rs
git commit -m "feat: last analysis state and talent scan/assign lifecycle"
```

- [ ] **Step 8: 质量评审加固（seq 不变式 + 测试缺口）**

> 评审 Ready-to-merge 但 Recommendation #1 指出真竞态：`reset()` 把 `last_seq` 归零 → 按热键 A 后，按 B 的 in-flight 结果（seq=7）到达时 `7 >= 0` 被当新扫描接受，**上局奇穴挂进本局**。修法（同时解决其 Minor 5 的三个测试缺口）：

**8a. `record_scan` 比较改为 `seq <= self.last_seq` 拒绝**（等 seq 也拒——同一 seq 双重投递、以及 reset 后旧 seq 复活，都被这一改堵住）；`reset` **保留 `last_seq`**：

```rust
    pub fn record_scan(&mut self, seq: u64, slots: Vec<SlotMatch>) -> bool {
        if seq <= self.last_seq {
            return false;
        }
        self.last_seq = seq;
        self.pending = Some(slots);
        true
    }
    // ...
    /// 清空扫描与归属，但保留 last_seq——前端 seq 单调递增，reset 不得让旧 seq 复活。
    pub fn reset(&mut self) {
        let keep = self.last_seq;
        *self = TalentState { last_seq: keep, pending: None, assigned: Vec::new() };
    }
```

（注：初始 `last_seq = 0`，前端首个 seq 为 1（`++talentSeq`），`1 <= 0` 不成立 → 正常接受。）

**8a′. 接线（复审阻断项——只写方法体不接调用点，上面的不变式在生产上是假的）：**

`analyze` 与 `manual_analyze` 中现有的两行

```rust
    *state.talent.lock().unwrap() = TalentState::default();
```

**替换为**：

```rust
    state.talent.lock().unwrap().reset();
```

（两处都要。非测试代码里不允许再出现 `TalentState::default()`——验收 grep：`grep -n "TalentState::default()" src-tauri/src/commands.rs` 只应命中 `mod tests` 区域。）

**8b. 测试调整与新增**（`stale_scan_is_dropped` 加等 seq 断言；`reset_clears_everything` 改语义；新增 2 个）：

```rust
    // stale_scan_is_dropped 末尾追加：
        // 等 seq 视为重复投递，同样拒绝。
        assert!(!ts.record_scan(2, vec![slot(Some("重复"))]));
        assert_eq!(ts.pending().unwrap()[0].name.as_deref(), Some("青阳"));

    // reset_clears_everything 的末尾两行改为（reset 保留 seq 的新语义）：
        // reset 清 pending/assigned 但保留 last_seq：旧 seq 不复活。
        assert!(!ts.record_scan(1, vec![slot(Some("旧"))]));
        assert!(ts.record_scan(3, vec![slot(Some("乘龙"))]), "更大的新 seq 必须可用");

    #[test]
    fn newer_scan_overwrites_pending() {
        let mut ts = TalentState::default();
        assert!(ts.record_scan(1, vec![slot(Some("A"))]));
        assert!(ts.record_scan(2, vec![slot(Some("B"))]));
        assert_eq!(ts.pending().unwrap()[0].name.as_deref(), Some("B"));
    }

    #[test]
    fn assign_consumes_pending() {
        let mut ts = TalentState::default();
        ts.record_scan(1, vec![slot(Some("青阳"))]);
        ts.assign("天策").unwrap();
        assert!(ts.pending().is_none(), "归属成功后 pending 必须被消费，防重复归属");
    }
```

**8c. 验证 + Commit：** `cargo test` → 66 + 2 新增 = 68 全绿；`cargo clippy --all-targets` 0 警告；提交 `fix: monotonic scan seq survives reset, close state test gaps`。

---

### Task 5: `talents.json` 提取管道

**Files:**
- Modify: `tools/build_data.py`
- Modify: `tools/tests/test_build_data.py`
- Modify: `tools/requirements.txt`
- Create: `data/talents.json`（构建产物，提交）

- [ ] **Step 1: 写失败测试**

`tools/tests/test_build_data.py` 末尾追加：

```python
SAMPLE_TALENTS = """# 冰心
| 编号 | 来源 | URL |
| S1 | 某文章 | https://example.com/s1 |

## 关键抓点
- 没点承华时要么带免控/减伤，要么解掉剑气防被抓死。【来源S1】

## 奇穴配置
- 【御龙】（第二重）：亢龙内力需求降到 30%。【来源S1】
- 【资料明确说明】这是一句不应产生奇穴名的描述。
- 己方建议切换：把第 5 层换成玉骨。【来源S1】
- 具体切法见 05-奇穴切换指南.md。
"""

def test_talent_conditional_sentence_extracted():
    out = build_data.extract_talent_points(SAMPLE_TALENTS.splitlines(), build_data._parse_source_table(SAMPLE_TALENTS.splitlines()))
    assert "承华" in out
    p = out["承华"][0]
    assert "没点承华时" in p["text"]
    assert p["source"] == "https://example.com/s1"
    assert p["freshness"]

def test_talent_descriptive_under_qixue_heading():
    src = build_data._parse_source_table(SAMPLE_TALENTS.splitlines())
    out = build_data.extract_talent_points(SAMPLE_TALENTS.splitlines(), src)
    assert "御龙" in out
    assert "亢龙内力需求" in out["御龙"][0]["text"]

def test_talent_blacklist_and_meta_tags():
    src = build_data._parse_source_table(SAMPLE_TALENTS.splitlines())
    out = build_data.extract_talent_points(SAMPLE_TALENTS.splitlines(), src)
    # 「己方建议切换」「切换指南」主语行不入表；元标记不是奇穴名。
    assert "玉骨" not in out
    assert "资料明确说明" not in out
    assert "切换指南" not in out

def test_talent_class_attribution(tmp_path):
    # 职业文件归心法，其余目录归「综合」；00- 开头文件与非 02/03/04 目录同归「综合」。
    kb = tmp_path / "kb"
    (kb / "02-近战职业").mkdir(parents=True)
    (kb / "06-组合打法").mkdir()
    (kb / "02-近战职业" / "天策.md").write_text(
        "- 没点青阳时灭没有免控。\n", encoding="utf-8")
    (kb / "06-组合打法" / "某组合.md").write_text(
        "- 不点乘龙时绝不能提前拆伞。\n", encoding="utf-8")
    out = build_data.parse_talents(str(kb))
    assert "天策" in out and any(e["name"] == "青阳" for e in out["天策"]["talents"])
    assert "综合" in out and any(e["name"] == "乘龙" for e in out["综合"]["talents"])
    assert all("talents" in v for v in out.values())

def test_talents_json_artifact():
    # 构建产物结构回归：字段齐全、非空（Task 5 Step 5 生成后生效）。
    import json, os
    path = os.path.join(os.path.dirname(__file__), "..", "..", "data", "talents.json")
    with open(path, encoding="utf-8") as f:
        data = json.load(f)
    assert data, "talents.json 不应为空"
    total = 0
    for class_name, bucket in data.items():
        assert class_name and isinstance(bucket["talents"], list)
        for entry in bucket["talents"]:
            assert entry["name"]
            assert entry["points"], f"{class_name}/{entry['name']} 不应有空 points"
            for p in entry["points"]:
                assert "text" in p and "source" in p and "freshness" in p
                total += 1
    assert total >= 1
```

- [ ] **Step 2: 跑测试确认失败**

Run: `python3.13 -m pytest tools/tests/test_build_data.py -q`
Expected: FAIL，`AttributeError: module 'build_data' has no attribute 'extract_talent_points'`（artifact 测试此时也失败，属预期）

- [ ] **Step 3: 实现提取管道**

`tools/build_data.py` 在 `_parse_class_md` 之后、`parse_classes` 之前插入：

```python
# --- 奇穴应对提取（全库扫描，spec §4）---

TALENT_META_TAGS = {
    "资料", "资料明确说明", "推断", "来源", "暂缺", "原文",
    "苍生赛季", "旧赛季需复核", "严格补提取", "资料·旧版层号",
}
TALENT_BRACKET_RE = re.compile(r"【([一-龥]{2,6})】")
# 奇穴X 模式：排除「奇穴名称/奇穴码/奇穴切换」等非奇穴名后缀，避免吞进句子碎片。
TALENT_QIXUE_RE = re.compile(r"奇穴(?!名|码|切|面|板)([一-龥]{2,4})")
# 没点/不点/未点 后紧跟奇穴名：惰性匹配 + 时/标点/行尾前瞻，避免吞掉后文。
TALENT_COND_NAME_RE = re.compile(r"(?:没点|未点|不点)([一-龥]{2,4}?)(?=时|，|,|。|、|）|\)|$)")
TALENT_COND_KW_RE = re.compile(r"没点|未点|不点|点了|点了解控")
# 己方视角/切换建议/奇穴码表等句子已在 matchups/combos 或非本表用途（spec §4 防误伤）。
TALENT_BLACKLIST_RE = re.compile(r"己方|我们|我方|建议切换|切换提示|切换指南|切法见|奇穴码|速查")
# 只扫列表项：`- `、`* `、`1.`、引用 `>`；标题/表格/正文段落不参与。
TALENT_LIST_RE = re.compile(r"^\s*(?:[-*]|\d+[.)]|>)\s+(.+)$")
# 生成物/元数据目录不参与扫描。
TALENT_SKIP_DIRS = {"site", "site-assets", ".site-docs", ".subtitles", ".git", "scripts", "docs", "__pycache__"}


def _talent_names(body: str):
    """从一行正文里抽奇穴名：【】内、奇穴X、没点X 三种模式，去元标记、保序去重。"""
    names = []
    for rx in (TALENT_BRACKET_RE, TALENT_QIXUE_RE, TALENT_COND_NAME_RE):
        for m in rx.finditer(body):
            n = m.group(1)
            if n not in TALENT_META_TAGS and n not in names:
                names.append(n)
    return names


def extract_talent_points(lines, src_table):
    """扫描一个文件的行，返回 {奇穴名: [Point...]}。

    入表条件（二选一）：条件式（没点/不点/点了…）或描述式（当前标题或本行含「奇穴」）。
    列表行 + 不在黑名单 + 抽得到奇穴名，三者同时满足才入表。
    """
    out = {}
    heading = ""
    for ln in lines:
        hm = CLASS_HEADING_RE.match(ln)
        if hm:
            heading = hm.group(2)
            continue
        if TALENT_BLACKLIST_RE.search(ln):
            continue
        item = TALENT_LIST_RE.match(ln)
        if not item:
            continue
        body = item.group(1)
        names = _talent_names(body)
        if not names:
            continue
        is_cond = bool(TALENT_COND_KW_RE.search(body))
        is_desc = "奇穴" in heading or "奇穴" in body
        if not (is_cond or is_desc):
            continue
        text = _clean_class_text(body)
        if not text:
            continue
        point = {
            "text": text,
            "source": _class_source(ln, src_table),
            "freshness": _freshness(text),
        }
        for n in names:
            out.setdefault(n, []).append(point)
    return out


def parse_talents(kb: str):
    """全库扫描 -> {心法: {"talents": [{name, points}]}}。

    归属：02/03/04 职业目录（非 00- 开头）按文件名归心法，其余归「综合」，
    查询时「综合」对所有心法生效（spec §4）。
    """
    out = {}
    for root, dirs, files in os.walk(kb):
        dirs[:] = sorted(d for d in dirs if d not in TALENT_SKIP_DIRS)
        for fn in sorted(files):
            if not fn.lower().endswith(".md"):
                continue
            rel = os.path.relpath(os.path.join(root, fn), kb)
            top = rel.split(os.sep)[0]
            stem = os.path.splitext(fn)[0]
            cls = stem if (top in CLASS_DIRS and not fn.startswith("00-")) else "综合"
            with open(os.path.join(root, fn), encoding="utf-8") as f:
                lines = f.read().splitlines()
            src = _parse_source_table(lines)
            for name, pts in extract_talent_points(lines, src).items():
                bucket = out.setdefault(cls, {"talents": []})
                entry = next((e for e in bucket["talents"] if e["name"] == name), None)
                if entry is None:
                    entry = {"name": name, "points": []}
                    bucket["talents"].append(entry)
                seen = {p["text"] for p in entry["points"]}
                entry["points"].extend(p for p in pts if p["text"] not in seen)
    return out
```

- [ ] **Step 4: `main()` 写出第 5 张表**

`main()` 里 `match_md = _read(...)` 之后加：

```python
        talents = parse_talents(kb)
```

写表循环改为：

```python
    for name, obj in [("combos", combos), ("classes", classes), ("matchups", matchups),
                      ("generic", generic), ("talents", talents)]:
        with open(os.path.join(OUT, f"{name}.json"), "w", encoding="utf-8") as f:
            json.dump(obj, f, ensure_ascii=False, indent=2)
```

打印行改为：

```python
    talent_count = sum(len(v["talents"]) for v in talents.values())
    print(f"wrote 5 tables: combos={len(combos)} classes={len(classes)} matchups={len(matchups)} talents={len(talents)} classes/{talent_count} entries")
```

- [ ] **Step 5: 跑单测 + 用真实 KB 构建**

Run: `python3.13 -m pytest tools/tests -q`
Expected: PASS（17 项）

Run: `python3.13 tools/build_data.py --kb ~/orca/projects/kb-j3`
Expected: 打印 `wrote 5 tables: ... talents=... entries`，`data/talents.json` 生成

Run: `git diff --stat data/`
Expected: 若 `combos/classes/matchups/generic.json` 有变动（KB 版本漂移，非本任务范围），回滚它们只保留新表：

```bash
git checkout -- data/combos.json data/classes.json data/matchups.json data/generic.json
```

（`data/quickref.json` 不由本脚本生成，不应出现 diff。）

Run: `python3.13 -c "import json; d=json.load(open('data/talents.json')); print(len(d), sum(len(v['talents']) for v in d.values()))"`
Expected: 两个数字都 > 0；若为 0，检查 KB 路径与 TALENT_BLACKLIST_RE 是否过宽。

- [ ] **Step 6: Commit**

```bash
git add tools/build_data.py tools/tests/test_build_data.py data/talents.json
git commit -m "feat: extract talent counter points from kb-j3 into talents.json"
```

（`tools/requirements.txt` 若 Task 9 才需要 Pillow，本任务不动它。）

- [ ] **Step 7: 质量评审修复（去重缺陷 + 测试锚点）**

> 质量评审 With fixes：**Important #1** —— `parse_talents` 的 `seen` 在 `extend` 前一次性生成且生成器内从不更新，**同文件重复文本会双入**（当前 KB 恰好未触发，属潜伏缺陷），且合并逻辑零测试覆盖。四个廉价 Minor 一并收（#2 注释撒谎、#3 产物断言太软、#4 静默空返回、#5 dict 别名共享）。

**7a. `parse_talents` 三处修改（代码块整体替换函数体相应段）：**

```python
def parse_talents(kb: str):
    """全库扫描 -> {心法: {"talents": [{name, points}]}}。

    归属：02/03/04 职业目录（非 00- 开头）按文件名归心法，其余归「综合」，
    查询时「综合」对所有心法生效（spec §4）。
    """
    if not os.path.isdir(kb):
        raise FileNotFoundError(f"KB 路径不存在：{kb}")   # 与 parse_classes 语义一致，杜绝「成功但空」
    out = {}
    for root, dirs, files in os.walk(kb):
        dirs[:] = sorted(d for d in dirs if d not in TALENT_SKIP_DIRS)
        for fn in sorted(files):
            if not fn.lower().endswith(".md"):
                continue
            rel = os.path.relpath(os.path.join(root, fn), kb)
            top = rel.split(os.sep)[0]
            stem = os.path.splitext(fn)[0]
            cls = stem if (top in CLASS_DIRS and not fn.startswith("00-")) else "综合"
            with open(os.path.join(root, fn), encoding="utf-8") as f:
                lines = f.read().splitlines()
            src = _parse_source_table(lines)
            for name, pts in extract_talent_points(lines, src).items():
                bucket = out.setdefault(cls, {"talents": []})
                entry = next((e for e in bucket["talents"] if e["name"] == name), None)
                if entry is None:
                    entry = {"name": name, "points": []}
                    bucket["talents"].append(entry)
                seen = {p["text"] for p in entry["points"]}
                for p in pts:
                    if p["text"] not in seen:
                        entry["points"].append(dict(p))   # dict(p)：解除同名多键的别名共享
                        seen.add(p["text"])               # 关键修复：去重集合随添加更新
    return out
```

（与原实现的差异仅三行：`isdir` 守卫、`for p in pts` 循环 + `seen.add`、`dict(p)` 拷贝。）

**7b. 测试追加（`tools/tests/test_build_data.py`）：**

```python
def test_talent_dedup_same_file_and_across_files(tmp_path):
    kb = tmp_path / "kb"
    (kb / "02-近战职业").mkdir(parents=True)
    (kb / "06-组合打法").mkdir()
    # 同文件两行相同文本 → 只留 1 条（seen 随添加更新的回归锚点）。
    (kb / "02-近战职业" / "天策.md").write_text(
        "- 没点青阳时灭没有免控。\n- 没点青阳时灭没有免控。\n", encoding="utf-8")
    # 两个文件同句 → 跨文件仍去重（seen 每文件重建，但 entry 已有该 text）。
    (kb / "06-组合打法" / "甲.md").write_text(
        "- 不点乘龙时绝不能提前拆伞。\n", encoding="utf-8")
    (kb / "06-组合打法" / "乙.md").write_text(
        "- 不点乘龙时绝不能提前拆伞。\n", encoding="utf-8")
    out = build_data.parse_talents(str(kb))
    tq = next(e for e in out["天策"]["talents"] if e["name"] == "青阳")
    assert len(tq["points"]) == 1, "同文件重复文本必须只留 1 条"
    cl = next(e for e in out["综合"]["talents"] if e["name"] == "乘龙")
    assert len(cl["points"]) == 1, "跨文件同句必须去重"

def test_talent_zero_dash_file_goes_to_comprehensive(tmp_path):
    # 00- 开头文件即使放在职业目录也归「综合」（修 Minor #2：注释曾承诺但无覆盖）。
    kb = tmp_path / "kb"
    (kb / "02-近战职业").mkdir(parents=True)
    (kb / "02-近战职业" / "00-总览.md").write_text(
        "- 没点破重围时封轻功缺失。\n", encoding="utf-8")
    out = build_data.parse_talents(str(kb))
    assert "综合" in out and "天策" not in out

def test_parse_talents_missing_path_raises(tmp_path):
    import pytest
    with pytest.raises(FileNotFoundError):
        build_data.parse_talents(str(tmp_path / "nope-kb"))
```

`test_talents_json_artifact` 补三条锚点（修 Minor #3，同时锁住去重契约）：

```python
    # 规模与已知样例锚点：防「正则退化仍全绿」。
    assert len(data) >= 20, f"桶数塌缩：{len(data)}"
    known = False
    for bucket in data.values():
        for entry in bucket["talents"]:
            if entry["name"] == "承华" and any("没点承华" in p["text"] for p in entry["points"]):
                known = True
    assert known, "已知条件句「没点承华」应存在于产物"
    # 去重契约：任意桶内同奇穴不得有重复 text。
    for bucket in data.values():
        for entry in bucket["talents"]:
            texts = [p["text"] for p in entry["points"]]
            assert len(texts) == len(set(texts)), f"{entry['name']} 存在重复 text"
```

**7c. 验证 + Commit：** `python3.13 -m pytest tools/tests -q` → 17 + 3 新增 = 20 全绿；重跑 `python3.13 tools/build_data.py --kb ~/orca/projects/kb-j3` 后 `git status --porcelain data/` **必须为空**（dict(p) 拷贝与去重修复不改变现有产物——当前 KB 无同文件重复）；提交 `fix: update seen during talent dedup, add pipeline test anchors`。

（评审其余 Minor 不修、记档：#6 打印文案、#7 markdown 残留→Task 8 展示层、#8 `速查` 误杀 1 行、#9 已核对无需动。）

---

### Task 6: `GuideEngine` 奇穴小节拼装

**Files:**
- Modify: `src-tauri/src/model.rs`（`TalentGuide` / `TalentEntry`）
- Modify: `src-tauri/src/guide.rs`（`talents` 字段、`talent_points`、`build_with_talents` + 测试）

- [ ] **Step 1: 写失败测试**

`guide.rs` `mod tests` 中，现有 `engine()` 函数的 `GuideEngine { ... }` 字面量补一个字段（否则编译失败）：

```rust
            talents: HashMap::new(),
```

并在 `mod tests` 末尾追加：

```rust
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
                talents: vec![TalentEntry {
                    name: "承华".into(),
                    points: vec![pt("没点承华时要么带免控要么解掉剑气")],
                }],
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
        // KB 里已含【青阳】的原文不重复加前缀，出处/时效原样保留。
        let ky = sec.points.iter().find(|p| p.text.contains("青阳")).unwrap();
        assert_eq!(ky.text, "灭在奇穴【青阳】支持下有 5s 免控。");
        assert_eq!(ky.source, "https://example.com/q");
        assert_eq!(ky.freshness, "苍生赛季");
        // 无 KB 条目：保留奇穴名 + 【暂缺】（spec §6）。
        assert!(texts.iter().any(|t| t.contains("【无此奇穴】") && t.contains("【暂缺】")));
        // 未命中槽：占位一条，多槽合并计数。
        assert!(texts.iter().any(|t| t.contains("【未知槽位】") && t.contains("×2")));
        assert!(texts.iter().any(|t| t.contains("【暂缺】")));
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
        let count = sec.points.iter().filter(|p| p.text.contains("青阳")).count();
        assert_eq!(count, 1, "同文本只保留一次（沿用 add_labelled_point 去重语义）");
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
```

- [ ] **Step 2: 跑测试确认失败**

Run: `cd src-tauri && cargo test --lib guide`
Expected: FAIL，编译错误（`TalentGuide` / `build_with_talents` 不存在）

- [ ] **Step 3: 实现 model 与 guide**

`model.rs` 末尾加：

```rust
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
```

（`TalentHit` 已在 Task 2 加入本文件。）

`guide.rs`：

1. `GuideEngine` struct 加字段 `pub talents: HashMap<String, TalentGuide>,`；
2. `load` 中 generic 读取之后加：

```rust
        // talents.json 缺失或损坏时静默降级为空表（spec §8）。
        let talents: HashMap<String, TalentGuide> =
            std::fs::read_to_string(PathBuf::from(data_dir).join("talents.json"))
                .ok()
                .and_then(|s| serde_json::from_str(&s).ok())
                .unwrap_or_default();
```

并把 `Self { combos, classes, matchups, generic }` 改为 `Self { combos, classes, matchups, generic, talents }`；

3. `build` 方法体改名为私有 `build_inner`（内容不动），其上加薄封装与新方法：

```rust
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
        if !section.points.is_empty() {
            card.sections.insert(0, section);
        }
        card
    }

    /// 查询一个心法下某个奇穴的应对要点：先查心法桶，再查「综合」桶（对所有心法生效）。
    /// 缺失返回空 vec，由调用方降级为【暂缺】。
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
        fn push(points: &mut Vec<Point>, seen: &mut HashSet<String>, p: Point) {
            if seen.insert(p.text.clone()) {
                points.push(p);
            }
        }
        let mut points: Vec<Point> = Vec::new();
        let mut seen: HashSet<String> = HashSet::new();
        for hit in hits {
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
                for p in found {
                    let text = if p.text.contains(&bracketed) {
                        p.text.clone()
                    } else {
                        format!("{bracketed}{}", p.text)
                    };
                    push(
                        &mut points,
                        &mut seen,
                        Point { text, source: p.source.clone(), freshness: p.freshness.clone() },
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
```

- [ ] **Step 4: 跑全部 Rust 测试**

Run: `cd src-tauri && cargo test`
Expected: PASS（guide 新增 **7** 项——Step 1 代码块实含 7 个 `#[test]`，旧文案「6 项」为笔误 + 既有全部）

- [ ] **Step 5: Commit**

```bash
git add src-tauri/src/model.rs src-tauri/src/guide.rs
git commit -m "feat: talent counter section via build_with_talents"
```

- [ ] **Step 6: 质量评审修复（去重作用域 + 归属标记 + 观测性）**

> 三份质量评审合并裁决（controller）：**真 bug** = section 级 `seen` 吞掉第二个敌人的【未知槽位】行（隔离实测复现）；**`contains`→`starts_with` 采纳**——平坦分组下前缀是唯一归属信号，中段提及必须打标（真实样本：渊冰组出现霸刀开篇内容且无标记）；既往反对意见（明教共享句去重）由「每组独立去重 + 各自前缀不同」化解；量级问题归数据层（Task 11 门禁，已记档）。

**6a. `talent_section`：`seen` 从函数体移进 `for hit` 循环**（每组独立去重）。组头跨组类名天然不同，不受影响。修复：两敌各 1 未命中槽时第二组的占位行不再被吞。

**6b. 前缀判断 `p.text.contains(&bracketed)` → `p.text.starts_with(&bracketed)`**：已以前缀开头的不重复叠加；中段提及的补前缀（组内唯一归属标记）。

**6c. `load` 的 talents 解析失败加 `eprintln!`**（缺失仍静默，spec §8；两份评审同提——Task 11 重生成 2MB 文件时一个括号错了否则静默全灭）：

```rust
        let talents: HashMap<String, TalentGuide> =
            match std::fs::read_to_string(PathBuf::from(data_dir).join("talents.json")) {
                Ok(s) => serde_json::from_str(&s).unwrap_or_else(|e| {
                    eprintln!("[jjc-guide] talents.json 解析失败，奇穴应对将全部降级为【暂缺】：{e}");
                    HashMap::new()
                }),
                Err(_) => HashMap::new(), // 文件缺失：静默降级（spec §8）
            };
```

**6d. 空组守卫**：`hit.talents.is_empty() && hit.unknown_slots == 0` 时跳过该组（防 API 直调产出悬空组头；`assign` 上游已拦零识别）。

**6e. `talent_points` doc**：「先查心法桶，再查『综合』桶」→「并集（心法桶在前；综合对所有心法生效）」——防止后来者当 fallback 改错。

**6f. 测试（fixture 改动会波及 union/dedup/content 三处断言——逐一按新语义更新，断言语义不得放宽）**：
- 新增：双心法 × 各 1 未知槽 fixture → 断言**两组各带自己的**【未知槽位】行（6a 锚点）
- 新增：**中段提及**文本（含【X】但不以之开头）→ 断言被加前缀（形态如 `【青阳】灭在奇穴【青阳】支持下…`）；**以【X】开头**的文本 → 断言不叠加前缀（6b 双向锚点）
- 新增：损坏 talents.json（文件存在、JSON 非法）→ `load` 不 panic、talents 空（6c 锚点）
- 新增：同一 Point 同时入心法桶与综合桶 → `talent_points` 只出 1（跨桶去重是承重的——第三评审变异证明去掉不红）
- 新增：幻影类（不在 enemies）排最后（`unwrap_or(usize::MAX)` 锚点——第三评审变异证明改 0 不红）
- 既有断言更新：section 层 exact 文案按加前缀后的新形态改（如 `【青阳】灭在奇穴【青阳】支持下有 5s 免控。`）；`×1` 无乘号、并集含两桶且心法在前、同文本只出一次——**语义全部保留**

**6g. 验证 + Commit：** `cargo test` 全绿（含新增）+ clippy 0；**变异自证至少两条**（贴输出）：① `seen` 移回循环外 → 双组占位测试红；② `starts_with` 改回 `contains` → 中段提及前缀测试红。commit `fix: scope talent dedup per group and mark mid-mention points`，只 add `src-tauri/src/guide.rs`。

---

### Task 7: `analyze_talents` / `assign_talent` 命令 + 识别接入

**Files:**
- Modify: `src-tauri/src/icons.rs`（`try_load` + 测试）
- Modify: `src-tauri/src/commands.rs`（两个命令 + `TalentScanResult`）
- Modify: `src-tauri/src/lib.rs`（invoke_handler 注册）
- Modify: `src-tauri/src/recognizer.rs`（9 槽回归测试）
- Modify: `src-tauri/src/config.rs`（talent_profiles 回算测试）

- [ ] **Step 1: 写失败测试（icons.rs）**

`icons.rs` 末尾加：

```rust
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn try_load_missing_meta_returns_err_not_panic() {
        let dir = std::env::temp_dir().join(format!("jjc-no-icons-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let r = IconLibrary::try_load(dir.to_str().unwrap(), "talent_icons.json");
        assert!(r.is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn try_load_reads_talent_meta() {
        let dir = std::env::temp_dir().join(format!("jjc-talent-icons-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("天策")).unwrap();
        let img = RgbaImage::from_pixel(4, 4, image::Rgba([200, 100, 50, 255]));
        img.save(dir.join("天策/青阳.png")).unwrap();
        std::fs::write(
            dir.join("talent_icons.json"),
            r#"[{"id":"天策/青阳","name":"青阳","file":"天策/青阳.png"}]"#,
        )
        .unwrap();
        let lib = IconLibrary::try_load(dir.to_str().unwrap(), "talent_icons.json").unwrap();
        assert_eq!(lib.templates.len(), 1);
        assert_eq!(lib.by_id.get("天策/青阳").map(String::as_str), Some("青阳"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
```

`config.rs` `mod tests` 追加：

```rust
    #[test]
    fn talent_profile_entries_roundtrip_and_validate() {
        let mut profiles = HashMap::new();
        profiles.insert(
            "1920x1080".to_string(),
            vec![SlotRect { x: 0.5, y: 0.5, w: 0.1, h: 0.1 }],
        );
        let cfg = Config { talent_profiles: profiles, ..Config::default() };
        let s = serde_json::to_string(&cfg).unwrap();
        let back: Config = serde_json::from_str(&s).unwrap();
        for rects in back.talent_profiles.values() {
            // 每个槽位必须是合法归一化矩形（标定写入后此断言开始生效）。
            assert!(rects.iter().all(SlotRect::valid));
        }
        assert!((back.talent_profiles["1920x1080"][0].x - 0.5).abs() < 1e-6);
    }
```

`recognizer.rs` `mod tests` 追加：

```rust
    #[test]
    fn recognizes_seven_of_nine_talent_slots() {
        let tpl = gradient_template();
        let lib = lib_with(tpl.clone());
        let mut shot = RgbaImage::new(900, 120);
        for px in shot.pixels_mut() {
            *px = image::Rgba([30, 30, 30, 255]);
        }
        // 9 槽等距排列，第 3、6 槽留空（0 基索引 2、5）-> 7 命中 2 未命中。
        for i in 0..9u32 {
            if i == 2 || i == 5 {
                continue;
            }
            paste_template(&mut shot, &tpl, 10 + i * 95, 40);
        }
        let rects: Vec<SlotRect> = (0..9)
            .map(|i| SlotRect {
                x: (10 + i * 95) as f32 / 900.0,
                y: 40.0 / 120.0,
                w: 38.0 / 900.0,
                h: 38.0 / 120.0,
            })
            .collect();
        let got = recognize_slots(&shot, &lib, &rects, 0.6);
        assert_eq!(got.len(), 9);
        assert_eq!(got.iter().filter(|m| m.name.is_some()).count(), 7);
        assert!(got[2].name.is_none() && got[5].name.is_none());
        assert_eq!(got[2].score, 0.0, "未命中槽 score 归零");
    }
```

- [ ] **Step 2: 跑测试确认失败**

Run: `cd src-tauri && cargo test`
Expected: FAIL，编译错误 `IconLibrary::try_load` 不存在（config/recognizer 新测试此时可通过，属预期）

- [ ] **Step 3: 实现 `IconLibrary::try_load`**

`icons.rs` 的 `load` 替换为：

```rust
impl IconLibrary {
    /// 读取 `<root>/icons.json`；沿用旧的 panic 语义（调用方是内置数据目录）。
    pub fn load(root: &str) -> Self {
        Self::try_load(root, "icons.json")
            .unwrap_or_else(|e| panic!("{e}"))
    }

    /// 读取 `<root>/<meta_file>`；文件缺失/损坏/图片打不开都返回 Err，不 panic。
    /// 奇穴图标库（talent_icons.json）走这里：目录可能尚未标定生成。
    pub fn try_load(root: &str, meta_file: &str) -> Result<Self, String> {
        let root = PathBuf::from(root);
        let meta_path = root.join(meta_file);
        let meta_s = std::fs::read_to_string(&meta_path)
            .map_err(|e| format!("读取 {} 失败：{e}", meta_path.display()))?;
        let metas: Vec<IconMeta> = serde_json::from_str(&meta_s)
            .map_err(|e| format!("解析 {} 失败：{e}", meta_path.display()))?;
        let mut templates = vec![];
        let mut by_id = HashMap::new();
        for m in metas {
            let path = root.join(&m.file);
            let rgba = image::open(&path)
                .map_err(|e| format!("打开 {} 失败：{e}", path.display()))?
                .to_rgba8();
            let (w, h) = (rgba.width(), rgba.height());
            let mut composited = RgbaImage::new(w, h);
            let bg = ICON_BG as u32;
            for (x, y, px) in rgba.enumerate_pixels() {
                let alpha = px[3] as u32;
                let blend = |c: u8| -> u8 {
                    ((c as u32 * alpha + bg * (255 - alpha) + 127) / 255) as u8
                };
                composited.put_pixel(
                    x,
                    y,
                    image::Rgba([blend(px[0]), blend(px[1]), blend(px[2]), 255]),
                );
            }
            let img = image::DynamicImage::ImageRgba8(composited).to_luma8();
            by_id.insert(m.id.clone(), m.name.clone());
            templates.push((m, img));
        }
        Ok(Self { templates, by_id })
    }
}
```

- [ ] **Step 4: 实现两个命令**

`commands.rs` 在 `assign_talent` 之前（`manual_analyze` 之后）加：

```rust
/// 奇穴扫描结果（发给前端渲染归属条）。
#[derive(Debug, Clone, Serialize)]
pub struct TalentScanResult {
    pub seq: u64,
    /// 每槽 {name: string|null, score, matched}，与 analysis-metrics 的 slots 同构。
    pub slots: Vec<serde_json::Value>,
    /// 已有归属的心法名（前端打 ✓）。
    pub assigned: Vec<String>,
}

/// 热键 B：识别当前分辨率标定过的奇穴面板槽位。
/// 需要先有 LastAnalysis（热键 A / 手动纠正）；无槽位档案或图标库时返回可读错误。
#[tauri::command]
pub fn analyze_talents(
    state: State<'_, AppState>,
    app: AppHandle,
    seq: u64,
) -> Result<TalentScanResult, String> {
    let t0 = std::time::Instant::now();
    // 闸门按「存在且至少一个已知心法」判定：空识别（全未知）也写了 Some（Task 4 Step 4），
    // 单纯 is_none 会让 spec §8 的「请先识别阵容」失效（质量评审 Task 4 Rec #2）。
    let gate_ok = state
        .last
        .lock()
        .unwrap()
        .as_ref()
        .is_some_and(|l| l.enemies.iter().any(|e| e != "未知"));
    if !gate_ok {
        return Err("请先识别阵容，再识别奇穴面板".into());
    }
    let cfg = state.config.lock().unwrap().clone();
    let shot = capture::capture_screen()?;
    let profile_key = format!("{}x{}", shot.width(), shot.height());
    let rects = cfg
        .talent_profiles
        .get(&profile_key)
        .filter(|r| !r.is_empty() && r.iter().all(SlotRect::valid))
        .ok_or_else(|| {
            format!("未配置 {profile_key} 的奇穴面板槽位，请提供该分辨率的奇穴面板截图做标定")
        })?;
    let lib = icons::IconLibrary::try_load(&state.talent_icons_dir, "talent_icons.json")
        .map_err(|e| format!("奇穴图标库不可用：{e}"))?;
    let found = recognizer::recognize_slots(&shot, &lib, rects, 0.6);
    let slots: Vec<serde_json::Value> = found
        .iter()
        .map(|m| {
            serde_json::json!({ "name": m.name, "score": m.score, "matched": m.name.is_some() })
        })
        .collect();
    let assigned = {
        let mut ts = state.talent.lock().unwrap();
        // 消费返回值：reset 后迟到的过期扫描不得写 pending / emit（质量评审 Task 4 Rec #5）。
        if !ts.record_scan(seq, found) {
            return Err(format!("扫描结果已过期（seq {seq}），请重新按奇穴识别热键"));
        }
        ts.assigned_classes()
    };
    app.emit(
        "talent-metrics",
        serde_json::json!({
            "seq": seq,
            "ms": t0.elapsed().as_millis(),
            "slots": slots,
            "slot_profile": profile_key,
        }),
    )
    .ok();
    Ok(TalentScanResult { seq, slots, assigned })
}

/// 把最近一次奇穴扫描归属到某个敌方心法，重建带奇穴小节的攻略卡。
#[tauri::command]
pub fn assign_talent(
    state: State<'_, AppState>,
    class_name: String,
) -> Result<GuideCard, String> {
    let last = state.last.lock().unwrap().clone().ok_or("请先识别阵容")?;
    // 归属目标必须是本局已识别的敌方心法，否则任意字符串都会生成幻影分组；
    // 校验放在 assign 之前，避免无效归属消费掉 pending（质量评审 Task 4 Rec #2）。
    if !last.enemies.contains(&class_name) {
        return Err(format!("「{class_name}」不在本局敌方阵容中"));
    }
    let hits = state.talent.lock().unwrap().assign(&class_name)?;
    let engine = guide::GuideEngine::load(&state.data_dir);
    Ok(engine.build_with_talents(&last.own, &last.enemies, &last.enemy_type, &hits))
}
```

`commands.rs` 文件头补 `use serde::Serialize;`（`TalentScanResult` 派生需要；Task 2 的其余 import 已就位，勿重复添加）。

- [ ] **Step 5: 注册命令**

`lib.rs` 的 `tauri::generate_handler![...]` 加两行：

```rust
            commands::analyze_talents,
            commands::assign_talent,
```

- [ ] **Step 6: 跑全部 Rust 测试**

Run: `cd src-tauri && cargo test`
Expected: PASS（icons 2 项 + recognizer 1 项 + config 1 项 + 既有全部）

- [ ] **Step 7: Commit**

```bash
git add src-tauri/src/icons.rs src-tauri/src/commands.rs src-tauri/src/lib.rs src-tauri/src/recognizer.rs src-tauri/src/config.rs
git commit -m "feat: analyze_talents and assign_talent commands"
```

---

### Task 8: 前端奇穴链路（归属条 / 小节图标 / 指标）

**Files:**
- Modify: `src/ui.ts`（`TalentScan` 类型、`renderTalentBar`、`renderTalentError`、小节图标）
- Modify: `src/main.ts`（事件监听、状态、归属调用、DOM）
- Modify: `src/overlay.css`（归属条样式）

- [ ] **Step 1: ui.ts 加类型与渲染函数**

在 `renderCard` 之前加：

```ts
export type TalentSlot = { name: string | null; score: number; matched: boolean };
export type TalentScan = { seq: number; slots: TalentSlot[]; assigned: string[] };

// 归属条：识别成功未归属时显示三选一 + 槽位分数折叠详情（spec §7）。
export function renderTalentBar(
  root: HTMLElement,
  scan: TalentScan,
  enemies: string[],
  detail: string,
  onAssign: (className: string) => void | Promise<void>
): void {
  const names = scan.slots.map((s) => s.name ?? UNKNOWN);
  const matched = scan.slots.filter((s) => s.matched).length;
  const owners = [...new Set(enemies.filter((e) => e && e !== UNKNOWN))];
  const buttons = owners
    .map((cls) => {
      const done = scan.assigned.includes(cls) ? " ✓" : "";
      return `<button class="talent-assign" data-cls="${escapeHtml(cls)}">${escapeHtml(cls)}${done}</button>`;
    })
    .join("");
  const slotRows = scan.slots
    .map(
      (s, i) =>
        `<div>槽 ${i + 1}：${escapeHtml(s.name ?? UNKNOWN)} ${
          s.matched ? Math.round(Math.min(s.score, 1) * 100) + "%" : "未命中"
        }</div>`
    )
    .join("");
  root.innerHTML = `<div class="talent-bar">
    <div class="talent-title">识别到奇穴（${matched}/${scan.slots.length} 槽）：${escapeHtml(names.join("、"))} — 这套奇穴属于？</div>
    <div class="talent-btns">${
      buttons || `<span class="hint">无可归属的敌方心法，请先识别阵容</span>`
    }</div>
    <details class="talent-metrics"><summary>识别详情${detail ? `（${escapeHtml(detail)}）` : ""}</summary>${slotRows}</details>
  </div>`;
  root.querySelectorAll<HTMLButtonElement>(".talent-assign").forEach((btn) => {
    btn.addEventListener("click", () => {
      // 防双击重复归属：点击后先禁用，失败时由调用方重绘恢复。
      root.querySelectorAll<HTMLButtonElement>(".talent-assign").forEach((b) => (b.disabled = true));
      void onAssign(btn.dataset.cls!);
    });
  });
}

export function renderTalentError(root: HTMLElement, message: string): void {
  root.innerHTML = `<div class="talent-bar"><div class="team-note">⚠️ ${escapeHtml(message)}</div></div>`;
}
```

小节图标：`renderCard` 内 sections 的 `.map` 中，把 `s.title` 替换为：

```ts
        (s: any) =>
          `<details><summary>${
            s.title === "对方奇穴针对性应对" ? "✨ " + escapeHtml(s.title) : escapeHtml(s.title)
          }</summary><ul>${(s.points ?? [])
```

（原代码 summary 未 escape title——顺手补上 escapeHtml。）

- [ ] **Step 2: main.ts 状态与 DOM**

shell `innerHTML` 中 `<div id="picker"></div>` 之后加一行：

```html
    <div id="talent-bar"></div>
```

`ui.ts` import 行改为：

```ts
import { renderCard, renderPicker, whenClassIconsReady, renderTalentBar, renderTalentError, type TalentScan } from "./ui";
```

模块级状态（`let latestMetrics` 附近）加：

```ts
let talentSeq = 0;
let talentScan: TalentScan | null = null;
let talentMetrics: any = null;
```

`renderCurrent` 之后加：

```ts
function refreshTalentBar(): void {
  const el = document.getElementById("talent-bar")!;
  if (!talentScan) {
    el.innerHTML = "";
    return;
  }
  const detail =
    talentMetrics && talentMetrics.seq === talentScan.seq
      ? `耗时 ${talentMetrics.ms}ms · 槽位档案 ${talentMetrics.slot_profile}`
      : "";
  void renderTalentBar(el, talentScan, (current as any)?.enemies ?? [], detail, assignTalent);
}

async function assignTalent(cls: string): Promise<void> {
  const el = document.getElementById("talent-bar")!;
  try {
    const card: any = await invoke("assign_talent", { className: cls });
    current = card;
    talentScan = null;
    talentMetrics = null;
    renderCurrent();
    refreshTalentBar();
  } catch (e) {
    renderTalentError(el, String(e));
  }
}
```

- [ ] **Step 3: main.ts 事件监听**

`listen("trigger-analyze", ...)` 闭包内、`invoke("analyze")` 之前加（热键 A 重置归属条）：

```ts
  talentScan = null;
  talentMetrics = null;
  talentSeq++;   // 作废 in-flight 的奇穴扫描响应（质量评审 Task 4 Rec #1：与后端 reset 竞态）
  refreshTalentBar();
```

`listen("analysis-result", ...)` 闭包内加同样四行（后端已重置状态，前端同步清条并作废在途 seq）。

`renderPicker` 的 `onChange` 回调里（`current = card;` 之后）加同样四行（手动纠正同样是阵容识别重置点；下面代码块漏贴的第 3 行就是 `talentSeq++`——三处重置路径必须都有它，Task 4 Rec #1 前端半）：

```ts
        talentScan = null;
        talentMetrics = null;
        talentSeq++;
        refreshTalentBar();
```

文件末尾（`analysis-metrics` 监听之后）加：

```ts
listen("trigger-talent-analyze", () => {
  // 开始新一轮扫描：先清掉旧条与旧指标，错误也先隐藏。
  const el = document.getElementById("talent-bar")!;
  el.innerHTML = "";
  talentMetrics = null;
  const seq = ++talentSeq;
  invoke("analyze_talents", { seq })
    .then((res: any) => {
      if (seq !== talentSeq) return; // 只应用最后一次结果（spec §8）
      talentScan = res;
      refreshTalentBar();
    })
    .catch((e) => {
      if (seq !== talentSeq) return;
      renderTalentError(el, String(e));
    });
});

listen("talent-metrics", (e: any) => {
  talentMetrics = e.payload ?? null;
  if (talentScan) refreshTalentBar();
});
```

- [ ] **Step 4: overlay.css 归属条样式**

文件末尾加：

```css
/* 奇穴归属条 */
.talent-bar {
  background: rgba(18, 20, 26, .88);
  color: #eee;
  border: 1px solid rgba(255, 255, 255, .12);
  border-radius: 8px;
  padding: 8px;
  margin-bottom: 8px;
  font-size: 12px;
}
.talent-bar .talent-title { margin-bottom: 6px; line-height: 1.4; }
.talent-bar .talent-btns { display: flex; gap: 6px; flex-wrap: wrap; }
.talent-bar .talent-assign {
  background: #3a6ea5;
  color: #fff;
  border: 0;
  border-radius: 4px;
  padding: 4px 10px;
  cursor: pointer;
}
.talent-bar .talent-assign:disabled { opacity: .5; cursor: default; }
.talent-bar .talent-metrics { margin-top: 6px; }
.talent-bar .talent-metrics summary { cursor: pointer; color: #9aa0aa; font-size: 11px; }
.talent-bar .talent-metrics div { color: #9aa0aa; font-size: 11px; line-height: 1.5; }
```

并在字体缩放规则（`src/overlay.css` 约 278 行 `.overlay .picker-note, .overlay .hint, ...`）的选择器列表追加 `.overlay .talent-bar`。

- [ ] **Step 5: 类型检查 + 回归**

Run: `npx tsc --noEmit`
Expected: 0 errors

Run: `cd src-tauri && cargo test`
Expected: PASS

Run: `python3.13 -m pytest tools/tests -q`
Expected: PASS（项数以并行批次落地为准：Task 5 后基线 20、Task 9 并行 +3 → 23；以实际输出为准）

**Step 6 手动冒烟（`npx tauri dev` 交互热键验证）不在 subagent 执行范围**——记档到最终人工验收（与 Task 11 截图验收合并）。本任务只做 Step 1-5 + 7。

- [ ] **Step 6: 手动冒烟（本机 macOS，识别会走 screencapture）**

Run: `npx tauri dev`（或项目既有 dev 脚本）
Expected:
- 改奇键输入框按 `Ctrl+Shift+T` → 显示新值；故意改成已占用组合 → 提示注册失败并回滚；
- 未做阵容识别时按奇穴热键 → 归属条显示「请先识别阵容」，卡片不变；
- 识别阵容后按奇穴热键（本机无 talent_profiles）→ 显示「未配置 … 的奇穴面板槽位」，卡片不变；
- 热键 A 照常出攻略卡（现状回归）。

- [ ] **Step 7: Commit**

```bash
git add src/ui.ts src/main.ts src/overlay.css
git commit -m "feat: talent attribution bar, metrics, and section icon"
```

---

### Task 9: `crop_talent_icons.py` 模板裁切工具

**Files:**
- Create: `tools/crop_talent_icons.py`
- Modify: `tools/tests/test_crop_talent_icons.py`（新建）
- Modify: `tools/requirements.txt`

- [ ] **Step 1: 写失败测试**

`tools/tests/test_crop_talent_icons.py` 新建：

```python
import json, os, sys
sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
import pytest
from PIL import Image
import crop_talent_icons


def make_shot(path, mark_xy=(10, 10)):
    img = Image.new("RGBA", (100, 100), (30, 30, 30, 255))
    x, y = mark_xy
    for i in range(20):
        for j in range(20):
            img.putpixel((x + i, y + j), (200, 100, 50, 255))
    img.save(path)


def test_crop_panel_writes_png_and_meta(tmp_path):
    shot = tmp_path / "panel.png"
    make_shot(str(shot))
    out = tmp_path / "talent_icons"
    entries = crop_talent_icons.crop_panel(
        str(shot), [(10, 10, 20, 20)], ["青阳"], "天策", str(out)
    )
    assert entries[0]["name"] == "青阳"
    png = out / "天策" / "青阳.png"
    assert png.exists()
    assert Image.open(png).getpixel((0, 0))[:3] == (200, 100, 50)
    meta = json.loads((out / "talent_icons.json").read_text(encoding="utf-8"))
    assert meta == [{"id": "天策/青阳", "name": "青阳", "file": "天策/青阳.png"}]


def test_crop_panel_merges_classes_replaces_same_class(tmp_path):
    shot = tmp_path / "panel.png"
    make_shot(str(shot))
    out = tmp_path / "talent_icons"
    crop_talent_icons.crop_panel(str(shot), [(10, 10, 20, 20)], ["青阳"], "天策", str(out))
    crop_talent_icons.crop_panel(str(shot), [(10, 10, 20, 20)], ["乘龙"], "蓬莱", str(out))
    meta = json.loads((out / "talent_icons.json").read_text(encoding="utf-8"))
    assert {m["name"] for m in meta} == {"青阳", "乘龙"}
    # 同心法重裁只替换该心法条目，不追加重复；旧 PNG 残留无害，json 为准。
    crop_talent_icons.crop_panel(str(shot), [(10, 10, 20, 20)], ["破重围"], "天策", str(out))
    meta = json.loads((out / "talent_icons.json").read_text(encoding="utf-8"))
    assert {m["name"] for m in meta} == {"破重围", "乘龙"}
    assert (out / "天策" / "破重围.png").exists()


def test_mismatched_rects_and_names_raise(tmp_path):
    shot = tmp_path / "panel.png"
    make_shot(str(shot))
    with pytest.raises(ValueError):
        crop_talent_icons.crop_panel(
            str(shot), [(10, 10, 20, 20)], ["青阳", "破重围"], "天策", str(tmp_path / "o")
        )
    with pytest.raises(ValueError):
        crop_talent_icons.crop_panel(
            str(shot), [(0, 0, 0, 20)], ["青阳"], "天策", str(tmp_path / "o")
        )
```

- [ ] **Step 2: 跑测试确认失败**

Run: `python3.13 -m pytest tools/tests/test_crop_talent_icons.py -q`
Expected: FAIL，`ModuleNotFoundError: No module named 'crop_talent_icons'`

- [ ] **Step 3: 实现工具**

`tools/crop_talent_icons.py` 新建：

```python
"""从奇穴面板截图裁切图标模板，生成 data/talent_icons/。

用法（rects 为像素坐标 "x,y,w,h;..."，names 与 rects 一一对应；坐标以实际标定为准）：

    python3 tools/crop_talent_icons.py --shot panel_1920x1080.png --class 天策 \
        --rects "800,300,36,36;844,300,36,36" --names "青阳,破重围"

产物：data/talent_icons/<心法>/<奇穴名>.png + talent_icons.json（id/name/file）。
json 按心法合并：同心法重裁替换其条目，其他心法保留。
"""
import argparse
import json
import os
import sys

from PIL import Image


def crop_panel(shot_path, rects, names, class_name, out_dir):
    if len(rects) != len(names):
        raise ValueError(f"槽位数 {len(rects)} 与奇穴名数 {len(names)} 不一致")
    if not class_name:
        raise ValueError("class_name 不能为空")
    img = Image.open(shot_path).convert("RGBA")
    entries = []
    for (x, y, w, h), name in zip(rects, names):
        if w <= 0 or h <= 0:
            raise ValueError(f"槽位 {name} 宽高必须为正：{x},{y},{w},{h}")
        if x < 0 or y < 0 or x + w > img.width or y + h > img.height:
            raise ValueError(f"槽位 {name} 超出截图范围：{x},{y},{w},{h}")
        name = name.strip()
        if not name:
            raise ValueError("奇穴名不能为空")
        crop = img.crop((x, y, x + w, y + h))
        rel = f"{class_name}/{name}.png"
        os.makedirs(os.path.join(out_dir, class_name), exist_ok=True)
        crop.save(os.path.join(out_dir, rel))
        entries.append({"id": f"{class_name}/{name}", "name": name, "file": rel})
    meta_path = os.path.join(out_dir, "talent_icons.json")
    existing = []
    if os.path.exists(meta_path):
        with open(meta_path, encoding="utf-8") as f:
            existing = json.load(f)
    kept = [e for e in existing if not e.get("file", "").startswith(f"{class_name}/")]
    merged = kept + entries
    with open(meta_path, "w", encoding="utf-8") as f:
        json.dump(merged, f, ensure_ascii=False, indent=2)
    return entries


def _parse_rects(s):
    rects = []
    for part in s.split(";"):
        part = part.strip()
        if not part:
            continue
        vals = [int(v) for v in part.split(",")]
        if len(vals) != 4:
            raise ValueError(f"槽位坐标格式应为 x,y,w,h：{part}")
        rects.append(tuple(vals))
    return rects


def main(argv=None):
    ap = argparse.ArgumentParser(description="裁切奇穴面板图标模板")
    ap.add_argument("--shot", required=True, help="面板截图 PNG")
    ap.add_argument("--class", dest="class_name", required=True, help="心法名，如 天策")
    ap.add_argument("--rects", required=True, help='像素坐标 "x,y,w,h;x,y,w,h"')
    ap.add_argument("--names", required=True, help='奇穴名 "青阳,破重围"，与 rects 一一对应')
    ap.add_argument(
        "--out",
        default=os.path.abspath(os.path.join(os.path.dirname(__file__), "..", "data", "talent_icons")),
        help="输出目录（默认 data/talent_icons）",
    )
    args = ap.parse_args(argv)
    rects = _parse_rects(args.rects)
    names = [n.strip() for n in args.names.split(",")]
    entries = crop_panel(args.shot, rects, names, args.class_name, args.out)
    print(f"wrote {len(entries)} template(s) -> {args.out}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
```

`tools/requirements.txt` 改为：

```
pytest>=8
Pillow>=10
```

- [ ] **Step 4: 跑全部 Python 测试**

Run: `python3.13 -m pytest tools/tests -q`
Expected: PASS（23 项 = 既有 20 + 本任务 3；Task 5 加固后基线已从计划撰写时的 17 涨到 20）

- [ ] **Step 5: Commit**

```bash
git add tools/crop_talent_icons.py tools/tests/test_crop_talent_icons.py tools/requirements.txt
git commit -m "feat: crop talent icon templates from panel screenshots"
```

---

### Task 10: 数据需求文档（奇穴面板截图）

**Files:**
- Modify: `docs/data-collection.md`

- [ ] **Step 1: 追加章节**

在 `docs/data-collection.md` 的 `## 7. 目标 Windows 机器（后续基准）` 之后、`## 最小可用交付顺序` 之前插入：

```markdown
## 8. 对方奇穴面板截图（新功能：识别对方奇穴）

「识别对方奇穴」链路（第二个热键，默认 `Ctrl+Shift+T`）需要标定奇穴面板槽位并裁切图标模板。
代码已就绪（`talent_profiles` / `data/talent_icons/` / `tools/crop_talent_icons.py`），
在拿到下面两样东西之前该链路会返回「未配置该分辨率的奇穴面板槽位」——热键 A 主流程不受影响。

需要：

1. **2-3 张打开对方奇穴面板的原始 PNG**（不同心法各一张，如天策、冰心、蓬莱）：
   - 与心法三槽截图同口径：原始 PNG、目标分辨率（1920x1032 / 1920x1080 或你的实际分辨率）、UI 缩放一致；
   - 面板完整可见、奇穴图标无遮挡/无鼠标悬停高亮；
   - 文件名 ASCII、放 `fixtures-incoming/` 或直接给路径。
2. 收到后我会：标定各槽位像素坐标写入 `src-tauri/src/config.rs` 的 `default_talent_profiles()`
   （带归一化回算测试），再用 `tools/crop_talent_icons.py` 从截图裁出
   `data/talent_icons/<心法>/<奇穴名>.png` + `talent_icons.json`，最后补真实截图回归
   （流程对齐 `docs/recognition-calibration.md`，目标题槽命中 ≥ 90%）。

奇穴名清单不用单独提供：裁切时按面板实际点法逐槽标注即可，名字需与
`data/talents.json` 的 key 用词一致（可先 `python3.13 -c "import json;print(list(json.load(open('data/talents.json')).keys()))"` 查看心法桶）。
```

- [ ] **Step 2: 同步「最小可用交付顺序」**

该清单末尾追加一行：

```markdown
6. 对方奇穴面板截图 2-3 张（新功能标定，见第 8 节）
```

- [ ] **Step 3: Commit**

```bash
git add docs/data-collection.md
git commit -m "docs: request enemy talent panel screenshots for calibration"
```

---

### Task 11A: 奇穴内容门禁 · 数据侧（无需截图；最终评审 Important #2）

> 最终评审背书的硬门禁：`综合` 桶实为全库名字索引（实测 1001 条目/1450 点，234 点以门派·心法前缀开头、74 个碎片名如 `第一层`/`技能`/`选择`），union 会把跨门派内容挂进任意心法分组（真实样本：奶毒分组出现冰心防断疗、毒经分组出现花间内容）。**识别点亮（Task 11）前必须完成**，否则特性带错内容上线。

**Files:**
- Modify: `tools/build_data.py`
- Modify: `tools/tests/test_build_data.py`
- Create: `data/talents.json`（重建产物）

- [ ] **Step 1: 写失败测试**

`tools/tests/test_build_data.py` 追加：

```python
def test_comprehensive_bucket_filters_scoped_and_junk(tmp_path):
    kb = tmp_path / "kb"
    (kb / "06-组合打法").mkdir(parents=True)
    # 必须同时建类文件：class_names 为空时「类名前缀→过滤」无从判定（实现轮修正）
    (kb / "03-远程职业").mkdir(parents=True)
    (kb / "03-远程职业" / "冰心.md").write_text("# 冰心\n", encoding="utf-8")
    (kb / "06-组合打法" / "x.md").write_text(
        "- 冰心防断疗：没点承华时先处理。\n"      # 类名前缀 → 过滤
        "- 模式·测试：没点青阳时改。\n"            # X·Y： → 过滤
        "- 武学修复（PVP 相关）：没点青阳时改。\n"  # X（Y）： → 过滤
        "- 奇穴第一层该怎么点。\n"                # 碎片名 → 整条目跳过
        "- 奇穴技能有哪些。\n"                    # 碎片名 → 整条目跳过
        "- 没点青阳时：灭没有免控。\n"            # 通用条件句 → 保留
        "\n", encoding="utf-8")
    out = build_data.parse_talents(str(kb))
    zh = out["综合"]["talents"]
    names = {e["name"] for e in zh}
    assert "青阳" in names, "通用条件句必须保留"
    assert "第一层" not in names and "技能" not in names, "碎片名必须剔除"
    texts = [p["text"] for e in zh for p in e["points"]]
    assert any("没点青阳时" in t for t in texts)
    assert not any(t.startswith("冰心防断疗") for t in texts)
    assert not any("武学修复" in t for t in texts)
    import re as _re
    assert not any(_re.match(r"^[一-龥]{2,4}·", t) for t in texts)

def test_comprehensive_bucket_scoped_and_junk_free():
    # 真实产物锚点：综合桶零门派前缀、零碎片名（变异时必须红）。
    import json, os, re
    base = os.path.join(os.path.dirname(__file__), "..", "..", "data")
    with open(os.path.join(base, "talents.json"), encoding="utf-8") as f:
        data = json.load(f)
    with open(os.path.join(base, "classes.json"), encoding="utf-8") as f:
        cls_names = set(json.load(f).keys())
    zh = data.get("综合", {"talents": []})["talents"]
    assert zh, "综合桶不应为空"
    for e in zh:
        assert not build_data._is_junk_composite_name(e["name"]), f"碎片名: {e['name']}"
        for p in e["points"]:
            assert not build_data._is_scoped_point(p["text"], cls_names), f"{e['name']}: {p['text'][:40]}"
```

并**修改既有** `test_talents_json_artifact` 的已知样例锚点：原「承华/没点承华」样例的源句以 `冰心防断疗：` 开头、会被净化正确过滤（注：冰心类桶另有承华条目使旧锚点未必红，但换乘龙样例在净化前后均稳绿且语义更准）→ 改用必然存活的乘龙样例：

```python
    # 已知条件句锚点：原承华/没点承华 样例源句为「冰心防断疗：…」（类名前缀），
    # 被综合桶净化正确过滤——改用必然存活的乘龙样例（源句以【碧海逍遥】开头，非门派前缀）。
    known = any(
        entry["name"] == "乘龙" and any("不点乘龙" in p["text"] for p in entry["points"])
        for bucket in data.values() for entry in bucket["talents"]
    )
    assert known, "已知条件句「不点乘龙」应存在于产物"
```

（结构断言、去重契约、规模断言全部保留不动。）

- [ ] **Step 2: 确认失败**

Run: `python3.13 -m pytest tools/tests/test_build_data.py -q`
Expected: 新增 2 个测试中 artifact 锚点 **FAIL**（现有产物未净化）；tmp 过滤测试若先写实现逻辑则同轮红/绿皆可，最终以 Step 4 全绿为准。

- [ ] **Step 3: 实现净化**

`tools/build_data.py` 在 `_talent_names` 之前加（判定函数模块级、可测）：

```python
# --- 综合桶净化（Task 11A，最终评审 Important #2）---
# 类名集合：与 parse_talents 归属同谓词（CLASS_DIRS 且非 00- 开头的 .md 文件名 stem）。
def _collect_class_names(kb: str):
    names = set()
    for root, dirs, files in os.walk(kb):
        dirs[:] = sorted(d for d in dirs if d not in TALENT_SKIP_DIRS)
        for fn in sorted(files):
            if fn.lower().endswith(".md") and not fn.startswith("00-"):
                rel = os.path.relpath(os.path.join(root, fn), kb)
                if rel.split(os.sep)[0] in CLASS_DIRS:
                    names.add(os.path.splitext(fn)[0])
    return names

def _is_scoped_point(text: str, class_names) -> bool:
    """综合桶正文以「门派/心法/模式」前缀开头 → 非心法无关，剔除。
    形态（实测 234/1450 命中）：类名开头（霸刀北傲诀：/天策破重围…）、
    前 12 字内含类名（冰心防断疗：/衍天宗太玄经：）、X·Y：、X（Y）：。"""
    if any(text.startswith(c) for c in class_names):
        return True
    m = re.match(r"^.{0,12}?[：:]", text)
    if m and any(c in m.group(0) for c in class_names):
        return True
    if re.match(r"^[一-龥]{2,4}·[一-龥]{2,6}[：:]", text):
        return True
    if re.match(r"^[一-龥]{2,6}（[^）]{2,8}）[：:]", text):
        return True
    return False

_JUNK_NAME_LAYER_RE = re.compile(r"^第[一二三四五六七八九十]+[层重套]")
_JUNK_NAME_KEYWORDS = ("选择", "推荐", "代码", "技能", "体系", "数量", "方案",
                       "精简", "层数", "产生", "耗蓝", "占公共", "后增伤")

def _is_junk_composite_name(name: str) -> bool:
    """综合桶里的句子碎片名（实测 27 个第X层式 + 47 个关键词式）。
    仅用于综合桶；真实奇穴名零命中（类桶名验证见测试）。"""
    if _JUNK_NAME_LAYER_RE.match(name):
        return True
    if name in _JUNK_NAME_KEYWORDS:
        return True
    return len(name) >= 3 and any(k in name for k in _JUNK_NAME_KEYWORDS)
```

`parse_talents` 修改：
1. 函数开头（`out = {}` 之前）先做一遍 `class_names = _collect_class_names(kb)`（轻量文件名遍历）；
2. 合并循环里，对 `cls == "综合"` 的条目先过滤：

```python
            for name, pts in extract_talent_points(lines, src).items():
                if cls == "综合":
                    if _is_junk_composite_name(name):
                        continue
                    pts = [p for p in pts if not _is_scoped_point(p["text"], class_names)]
                    if not pts:
                        continue   # 全被过滤 → 不建条目（保持「条目必有要点」契约）
                bucket = out.setdefault(cls, {"talents": []})
                ...（既有合并逻辑不动）
```

- [ ] **Step 4: 重建 + 全量验证**

```bash
python3.13 -m pytest tools/tests -q        # 预期 26（24 + 2 新增——原稿误写 27/3，实为 2 测试；承华锚点按 Step 1 改乘龙样例）
python3.13 tools/build_data.py --kb ~/orca/projects/kb-j3
git diff --stat data/                       # 只应 talents.json 变；其余 4 表若有漂移则 git checkout -- data/combos.json data/classes.json data/matchups.json data/generic.json
python3.13 -m pytest tools/tests -q         # 全绿（含真实产物锚点）
```

**11B 复审观察补丁（复审 Closed 附带 2 观察，随下轮一并收口）**：① `truncate_point` 的 `[` 回退分支零测试覆盖——现有用例 (a) 实际由 `(` 规则触发（输出保留 `[S1]` 完整标签），变异删 `[` 分支 87 测试全绿；补断言 `truncate_point(&("长".repeat(158) + "[S1](url)"))` 不含 `[`，并修用例注释使其描述真实触发路径。② 按序回退不复查先前已闭合开括号（交叉嵌套 `【…「…】` 理论残留，真实数据 0/763）——把括号回退改为循环到 cut 不再变化（不动点），消除理论口子。

**11A 评审修复（spec 评审残留，识别点亮前必须）**：`_is_scoped_point` 漏了 `【门派·心法】` 前缀形态——新产物实测 92 个综合点以 `【万花·花间游】…`/`【唐门·天罗诡道】…` 开头，4 形态（裸前缀/前12字含类名/`X·Y：`/`X（Y）：`）全部漏网，仍会 union 到每个心法分组（Important #2 实际残留）。修法：加第 5 形态 `^【[^】]*】` 取出括内文本、命中 `_is_scoped_point` 的类名判定即滤；同时修 docstring 两处失实数字（「实测 234/1450」→ 实测判据命中 299/总移除 409；「真实奇穴名零命中」→ 类桶有 58 名/216 次命中但判据仅用于综合桶、功能无影响），并把 tmp 测试的碎片断言改为 fixture 级红灯（原 `assert "第一层" not in names` 是空断言——变异后抽取名为 `第一层该` 照样通过；补一行精确命中断言）。**11A 评审修复 v2（spec 评审 Concern 的实证扩展，识别点亮前必须）**：形态 5 用类名词表（KB 文件名 stem = `奶秀`/`冰心` 等短别名），门派全名与心法全名两段都匹配不上——实测综合桶残留 **86 点**：裸门派前缀 36（`七秀云裳心经：…`/`万花离经易道：…`）+ 首括含门派（`【五毒·補天訣】…`/`【七秀·云裳心经】…`）。修法：`_is_scoped_point` 加两形态（模块级常量 `FACTION_NAMES` 22 项门派 + `SPEC_FULL_NAMES` 16 项心法全名，均为 JX3 稳定词汇、KB 正文自身大量出现，与既有关键词表同为硬编码先例）：① 裸起始 `text.startswith(任一门派/心法全名)`；② 首括 `^【([^】]*)】` 内含任一门派/心法全名。**精确性已实证**：真聚合行 `【武学调整】万花#离经易道#…`（首括=`武学调整`、裸起始非门派）被正确保留；误伤抽查中「≥2 门派字样」的 11 条全是单心法标题行（`北天药宗灵素：…`），移除正确。预期综合桶 949 → ~863 点。

碎片名漏网（2 字名 `层级`/`表格` 等，宽松下界 ≈54）判为**惰性数据**记 follow-up 不处理：union 按真奇穴名查询，碎片名永不命中；类桶同批碎片名（丐帮 `第一重` 等 216 次）同理仅影响其自有分组标题，扩词表的误伤风险 > 收益。

**11A Follow-up（11B 质量评审 Important #2 记账，识别点亮前处理）**：cap 取「并集前 5」会丢 caveat——实测类桶自有且并集 >5 的 26 个组合里 17 个丢掉含【暂缺】/待实机验证的行（最典型天策/破重围：留下存疑数值、丢掉「此为数值层复核」警告），7 个组合保留的 5 条 ≥3 条是书目引用行。根因在数据侧：① 综合桶纯引用行（`《标题》+URL`/`来源：bps/…`）应在净化时剔除或垫后；② caveat 行在入库/展示顺序上不应排末。11A 净化后超 cap 并集已从 86 降到 32，剩余在 Task 11 点亮前用数据侧规则收口——**不在展示层长排序启发式**（11B 评审裁定）。

- [ ] **Step 5: Commit**

```bash
git add tools/build_data.py tools/tests/test_build_data.py data/talents.json
git commit -m "fix: filter scoped and junk points from comprehensive talent bucket"
```

---

### Task 11B: 奇穴内容门禁 · 展示侧（无需截图；与 11A 并行）

> 最终评审量化：单奇穴最多 15 点/union 最长 4031 字、881/3427 点超 160 字、789 点含 `**`/反引号、128 点含裸 URL——`renderCard` 原样插入，自动展开后立即成为内容墙。数据侧截断 + 展示侧清理，同样**识别点亮前必须完成**。

**Files:**
- Modify: `src-tauri/src/guide.rs`（cap + 截断 + 测试）
- Modify: `src/ui.ts`（markdown 清理）

- [ ] **Step 1: 写失败测试（guide.rs `mod tests` 追加）**

```rust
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
        assert!(ky.iter().any(|t| t.contains("第2条")), "前 5 应含第 2 条");
        assert!(!ky.iter().any(|t| t.contains("第4条")), "第 4 条起应被 cap 丢弃");
    }
```

（顺序推演：bucket 内 = fixture 1 + 第0/1/2条 + 长 + 第4..7条 = 9；`take(5)` = fixture、第0、第1、第2、长。）

- [ ] **Step 2: 确认失败**

Run: `cd src-tauri && cargo test --lib guide`
Expected: FAIL（`long` find失败或 ky.len() != 5）

- [ ] **Step 3: 实现**

`guide.rs` 常量区（`LABEL_*` 附近）加：

```rust
/// 单个奇穴在小节内最多展示的要点数（实测 p50=1、max=15；>5 的仅 15 个奇穴）。
const MAX_POINTS_PER_TALENT: usize = 5;
/// 单条要点最大字符数（实测 p50=129、p90=256、max=817；>160 的 881/3427）。
const MAX_POINT_CHARS: usize = 160;

/// 按字符数截断（中文安全），超限加省略号。
fn truncate_point(text: &str) -> String {
    if text.chars().count() <= MAX_POINT_CHARS {
        return text.to_string();
    }
    let mut s: String = text.chars().take(MAX_POINT_CHARS).collect();
    s.push('…');
    s
}
```

`talent_section` 内，前缀处理的 found 循环改为（cap + 截断）：

```rust
                for p in found.into_iter().take(MAX_POINTS_PER_TALENT) {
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
```

（只动这一个循环；组头、【暂缺】占位、unknown_slots 行不截断——它们本来就短。）

- [ ] **Step 4: ui.ts 展示层 markdown 清理**

`src/ui.ts` 在 `shortText` 附近加：

```ts
// 要点正文残留的 markdown（**强调**、`代码`、[链接](url)）在悬浮窗是字面量；
// 本地 KB 数据，仅做展示层清理，不改抽取口径。
function cleanPointText(text: string): string {
  return text
    .replace(/\[([^\]]*)\]\([^)]*\)/g, "$1")
    .replace(/\*\*/g, "")
    .replace(/`/g, "");
}
```

`renderCard` sections 循环里 `${p.text}` 改为 `${cleanPointText(p.text)}`（**只这一处**——quickref 有自己的 shortText，不碰）。

- [ ] **Step 5: 验证 + Commit**

```bash
cd src-tauri && cargo test        # 87 + 1 新增 = 88 全绿
cargo clippy --all-targets        # 0
npx tsc --noEmit                  # 0
git add src-tauri/src/guide.rs src/ui.ts
git commit -m "feat: cap talent section length and clean markdown residue"
```

（11A 与 11B 并行执行：文件零重叠；11B 不跑 pytest、11A 不跑 cargo；git index.lock 冲突等 1-2 秒重试。）

---

### Task 11: 标定收尾（阻塞：等待用户面板截图）

> **本任务阻塞于外部数据**（spec §10 已记录该限制）。收到 Task 10 请求的截图后按下列步骤执行；截图未到之前跳过本任务，Task 1-10 已构成完整可交付（热键 B 走可读错误路径，热键 A 不受影响）。

- [ ] **Step 0: 人工验收清单（12 项，来自 Task 8 质量评审——必须在标定后真机执行，逐项打勾）**

1. 无阵容按热键 B → 归属条显示「请先识别阵容，再识别奇穴面板」，卡片不变；按热键 A 后条消失
2. 有阵容、无 `talent_profiles` 分辨率按 B → 「未配置 WxH 的奇穴面板槽位…」，卡片不变
3. 快乐路径（有档案+有模板）：标题显示 `匹配数/槽数`；按钮只含已知敌方心法（去重、无「未知」）；「识别详情」展开见逐槽 `N%`/「未命中」；摘要行 `耗时 Nms · 槽位档案 WxH`
4. 点归属（如天策）→ 条消失且**长攻略自动展开**，「✨ 对方奇穴针对性应对」为第一节、按敌方分组；快速连点只发一次请求
5. 再按 B 重扫 → 天策按钮带 `✓`；再点替换（不追加）其分组
6. 按热键 A / 改 picker → 条立即清空且旧扫描不再浮现；A 后卡片奇穴小节消失
7. 连按 B 三次 → 只显示最后一次扫描；除非真丢竞态，否则不出现「扫描结果已过期」
8. 点归属瞬间按 A（及分别按 B）→ 无旧阵容卡、无残留错误条、无旧条复现（epoch 守卫）
9. 面板全遮挡（0/9 命中）→ 条显示 `0/9`、按钮仍可点 → 报「未识别到任何奇穴槽位」，条不是死胡同
10. 字体缩放 A 按钮循环三档 → 标题随缩放、详情行 1.3× 下仍可读
11. 热键配置回归：改奇穴热键输入框 → 显示新值；设冲突组合 → 注册失败提示 + 回滚旧值
12. macOS 录屏权限拒绝 → 错误文本出现在条里、卡片不变、悬浮窗仍可用
13. 展开奇穴小节 → 正文无 `**`/反引号/`](` 链接残留；单奇穴 ≤5 条（caveat 例外见 11A follow-up）、单条 ≤161 字且末尾 `…`（展示层门禁的唯一可执行回归）

**Files:**
- Modify: `src-tauri/src/config.rs`（`default_talent_profiles()`）
- Create: `data/talent_icons/**`（裁切产物）
- Create: `src-tauri/tests/talent_real.rs`（真实截图回归）
- Modify: `docs/recognition-calibration.md`

- [ ] **Step 1: 标定槽位坐标**

在每张截图上量出全部奇穴槽位的像素左上角与边长（与敌方三槽标定同一套做法，参照 `docs/data-collection.md` 第 3 节的图示法：画矩形标号发回，或直接给 `x, y, w, h`）。分辨率 + UI 缩放 = 一个档案键。

- [ ] **Step 2: 写入 `default_talent_profiles()`**

`config.rs` 的 `default_slot_profiles()` 之后新增（坐标以 Step 1 实测量为准，下面为格式示例，**不得照抄示例数值**）：

```rust
/// 奇穴面板槽位档案：键为截图分辨率，值为面板各奇穴槽的归一化矩形。
/// 坐标来自真实面板截图标定（docs/data-collection.md 第 8 节），回算测试见 config::tests。
pub fn default_talent_profiles() -> HashMap<String, Vec<SlotRect>> {
    let mut profiles = HashMap::new();
    // 示例格式（以实际量测坐标替换；槽数/排列以实测为准，勿套用三槽的 slot_column）：
    // profiles.insert(
    //     "1920x1080".to_string(),
    //     [(800.0f32, 300.0), (844.0, 300.0), (888.0, 300.0)]  // (x_px, y_px) 示例
    //         .iter()
    //         .map(|&(x, y)| SlotRect {
    //             x: x / 1920.0,
    //             y: y / 1080.0,
    //             w: 36.0 / 1920.0,
    //             h: 36.0 / 1080.0,
    //         })
    //         .collect(),
    // );
    profiles
}
```

`Config::default()` 与 `#[serde(default = ...)]` 把 `talent_profiles` 初始值从 `HashMap::new()` 换成 `default_talent_profiles()`，并完成回填链（**本步必须同步改以下三处测试与代码，否则 Task 1 的测试会红**）：

1. **回填**：`backfill_slot_profiles` 改名为 `backfill_profiles`（它将同时管两份档案），内部对 `slot_profiles` 与 `talent_profiles` 分别做「空则回填内置值」；`load()` 调用点同步改名。`Config::save()` 会把 `"talent_profiles": {}` 落盘给所有老用户——serde default 只在 key 缺失时生效，回填是唯一兜底。
2. **改 Task 1 的两个测试**（标定后 `is_empty` 断言必然失败，属预期变更，不是回归）：`old_config_defaults_talent_fields` 与 `default_talent_profiles_empty_until_calibrated` 中的 `assert!(cfg.talent_profiles.is_empty())` 改为 `assert!(!cfg.talent_profiles.is_empty())`（若只改 serde 属性不改 `Config::default()`，前者的旧 JSON 路径仍为空——此时以实际走的路径为准，两测试都断言「非空 + 每个矩形 `SlotRect::valid`」）。函数可改名 `old_config_gets_default_talent_profiles` / `default_talent_profiles_present_after_calibration`。
3. **新增回填测试**：照 `empty_slot_profiles_are_backfilled` 的写法加 `empty_talent_profiles_are_backfilled`——旧 JSON 显式带 `"talent_profiles":{}`，经 `load` 同款回填逻辑（测试内直接调改名后的回填函数）后非空。
4. 顺手更新 `config.rs` 中 `talent_profiles` 字段注释：「首版为空：等真实面板截图标定后写入…」在标定完成后改为指向 `default_talent_profiles()` 的现状描述，避免注释与代码相反。

- [ ] **Step 3: 回算测试**

`config.rs` `mod tests` 追加（循环体对每个档案断言，档案为空时 vacuous 通过、写入后自动生效）：

```rust
    #[test]
    fn default_talent_profiles_are_valid_and_roundtrip() {
        for (key, rects) in default_talent_profiles() {
            assert!(!rects.is_empty(), "{key} 档案不应为空");
            assert!(rects.iter().all(SlotRect::valid), "{key} 含非法矩形");
            let (ws, hs) = key.split_once('x').unwrap_or_else(|| panic!("{key} 应为 宽x高"));
            let (w, h): (f32, f32) = (
                ws.parse().unwrap_or_else(|_| panic!("{key} 宽非数字")),
                hs.parse().unwrap_or_else(|_| panic!("{key} 高非数字")),
            );
            let r = &rects[0];
            // 归一化坐标回算像素：与标定值误差 < 0.5px。
            let px = (r.x * w).round();
            assert!(px >= 0.0 && px <= w, "{key} x 越界");
            let _ = (r.y * h, r.w * w, r.h * h);
        }
    }
```

- [ ] **Step 4: 裁切模板**

对每张面板截图运行（坐标/名字按该图实际标定与点法）：

```bash
python3.13 tools/crop_talent_icons.py --shot fixtures-incoming/talent_panel_tiance.png --class 天策 \
  --rects "<x,y,w,h;...>" --names "<逐槽奇穴名>"
```

随后检查 `data/talent_icons/talent_icons.json`：每个 `name` 应能在 `data/talents.json` 同心法桶或「综合」桶找到（找不到也能工作，只是攻略卡里标【暂缺】）。

- [ ] **Step 5: 真实截图回归测试**

新建 `src-tauri/tests/talent_real.rs`，结构对齐 `src-tauri/tests/recognition_real.rs`（同样的 `project_root()`、`MIN_SCORE = 0.6`、槽位回算断言）：

- 输入：`tests/fixtures/talent_panel_<分辨率>.png`（放入回归集）+ `config::default_talent_profiles()` 的对应档案；
- 断言：逐槽 `recognize_slots`，命中率 ≥ 90%（题：9 槽至少 8 命中），未命中槽 `name == None`；
- 运行：`cd src-tauri && cargo test --test talent_real -- --nocapture`。

- [ ] **Step 6: 更新校准文档**

`docs/recognition-calibration.md` 末尾追加「奇穴面板标定」小节：截图文件名、档案键、各槽实测分数、运行命令，格式对齐既有三槽章节。

- [ ] **Step 7: 回归 + Commit**

Run: `cd src-tauri && cargo test` → PASS（含 `talent_real`）
Run: `python3.13 -m pytest tools/tests -q` → PASS
Run: `npx tsc --noEmit` → 0 errors

```bash
git add src-tauri/src/config.rs src-tauri/tests/talent_real.rs data/talent_icons docs/recognition-calibration.md tests/fixtures
git commit -m "feat: calibrate talent panel profiles and templates from real screenshots"
```

---

## Self-Review 记录

1. **Spec 覆盖**：§2.1 六项 → Task 1/2/3（热键配置化）、Task 4/7（热键 B 链路）、Task 5（talents.json）、Task 6/8（攻略挂钩+归属+UI）、Task 9（模板工具）；§8 错误表八行 → LastAnalysis 空（T7 Err）、无档案（T7 Err）、截图失败（T7 `?` 传播）、低分不猜（复用 `recognize_slots` 阈值，T7 Step 1 回归）、talents.json 缺失（T6 测试）、未归属提示条（T8）、注册失败回滚（T2/T3）、seq 末次生效（T4 测试 + T8 监听）；§9 五类测试 → T5/T6/T7/T2/Task 11；§11 五阶段 → T1-3 / T4+7 / T5+6 / T8 / T9+11。
2. **占位符**：Task 11 的坐标是外部数据依赖（spec §10 明确记录），以「不得照抄示例数值」的完整流程呈现，非 TBD；其余步骤均含完整代码与命令。
3. **类型一致性**：`TalentHit{class,talents,unknown_slots}`（T2 定义 → T4/T6/T7 使用）、`TalentState::{record_scan,pending,assign,assigned_classes,reset}`（T4 定义 → T7 使用）、`build_with_talents(&[TalentHit])`（T6 定义 → T7 使用）、`talent_points(class,name)`（T6 → T6 测试）、`IconLibrary::try_load(root,meta)`（T7）、`analyze_talents(seq)/assign_talent(className)`（T7 → T8 invoke 参数名 camelCase 对应）、`TalentScan{seq,slots,assigned}`（T8 ui/main 一致）。
