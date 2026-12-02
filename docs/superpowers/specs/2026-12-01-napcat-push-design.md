# NapCat QQ 群一键推送 — 设计规格

- **日期**：2026-12-01
- **状态**：设计已确认，待写实现计划
- **项目**：`jjc-guide`（`impl/jjc-guide` 分支）
- **前置**：`2026-11-19-jjc-guide-design.md`（JJC 实时阵容攻略助手）

## 1. 背景与目标

对局识别出敌方三心法、生成攻略卡后，玩家还希望能把要点一键同步到 QQ 群里给队友看。本功能连接部署在 120 服务器上的 NapCat（OneBot 11 HTTP API），一键推送三段式战报：

1. 集火顺序
2. 敌方三个弱点、抓点时机、关键技能描述与 CD
3. 我方流派（如"天策流血压制"）

全部内容从现有 KB 数据（`quickref.json` / `matchups.json` / `combos.json`）**自动推导**，沿用"绝不编造"原则：推不出来就标【暂缺】，并附出处与时效标注。

### 成功标准

- 悬浮窗点按钮或按热键后 **2 秒内**消息出现在目标群（网络正常时）。
- 推导规则有 Rust 单测覆盖，含【暂缺】路径。
- 推送失败不影响识别主流程，给出可读中文错误。

## 2. 范围

### 做（MVP）

- Rust 侧消息推导（`push.rs`）+ Rust 侧 HTTP 发送（`reqwest`）。
- 悬浮窗「推」按钮 + 全局热键 `Ctrl+Shift+H`（可配置）两条触发路径，共用一条命令。
- 设置页新增 NapCat 配置区块；默认预填服务器地址/token/目标群。
- 推导与发送的 Rust 单测；一次人工真实发送验证。

### 不做（YAGNI）

- 不做多群同时推送、不做发送队列/重试、不做图片消息。
- 不做消息编辑预览框（内容全自动推导）。
- 不读游戏内存、不联网拉取 KB 之外的任何数据。

## 3. 架构与数据流

```
[识别完成] → GuideCard 缓存进 AppState.last_card
                    ↓
点「推」按钮 / 按 Ctrl+Shift+H
                    ↓
commands::push_message
  → push::build_message(己方组合, GuideCard, data_dir)
      ├─ quickref.json   → 三心法弱点/抓点/关键技能 CD
      ├─ matchups.json   → 集火顺序（己方组合 + 敌方类型命中）
      └─ combos.json     → 我方流派（流派/奇穴切换要点）
  → reqwest POST {url}/send_group_msg  { group_id, message }
  → Ok(发送时间) / Err(可读中文错误)
```

### 组件

| 组件 | 职责 | 依赖 |
|---|---|---|
| `push.rs` 推导 | 输入（己方组合 + GuideCard + data 目录），输出纯文本消息；纯函数，可单测 | quickref/matchups/combos JSON |
| `push.rs` 发送 | POST NapCat `send_group_msg`，5s 超时 | `reqwest` |
| `commands::push_message` | 读配置、取 `last_card`、组装、发送、回传结果 | `push`、`AppState` |
| `AppState.last_card` | 缓存最近一次识别的 GuideCard，供热键在悬浮窗不可见时使用；**analyze 识别结果为空或三槽全部「未知」时不写缓存并清空旧卡**——屏显与推送保持一致，避免把全【暂缺】噪音或上一局的战报发进真实群，此时推送走「尚无识别结果」错误 | — |
| 前端「推」按钮 | `invoke("push_message")`，发送中转圈、成功变 ✓、失败显示错误 | Tauri invoke |
| 设置区块 | 编辑 napcat 配置，走现有 `set_config` | `Config.napcat` |

### 技术要点

- `Cargo.toml` 加 `reqwest`（`json` 特性，async API）——推送是唯一网络调用；`push_message` 为 async 命令、热键路径走 `tauri::async_runtime::spawn`，都跑在 Tauri 的 tokio 运行时上，不阻塞 UI 线程。（执行期修订：原方案写的是 blocking + 命令线程，计划阶段改为 async，避免阻塞运行时工作线程。）
- NapCat 侧已确认：`http://120.48.178.102:3000`，token `P-80YTv4CezBlDwG`，`enableCors=true`，OneBot 11 `array` 格式，机器人 QQ `992246647`（橙橘）。
- 目标群：`欢乐英语JJC`（`940281944`）。

## 4. 消息格式与推导规则

纯文本，三段 + 头部 + 出处：

```
【JJC】策藏 vs 天策/藏剑/奶花

一、集火顺序
1. 天策 ｜ 优先压对方天策（限制上马与踩倒节奏）
2. 藏剑 ｜ 其次抓对方藏剑真空期（啸日免控结束后真空期长）
出处：https://... ｜ 时效：旧赛季需复核

二、敌方弱点与关键技能
◆ 天策（近战）
抓点：单解控：疾如风42s全解，免控只靠突3s、御、任驰骋5s……【旧+苍】
技能：疾如风 42s（唯一解控·免控3s）；突 18s（免控3s·击倒1–3s）；破重围 30s（ACT约2s·13段）
◆ 藏剑（近战）
…
◆ 奶花（治疗）
…

三、我方流派
奇穴切换提示（方向）：天策偏破重围（补封轻/补伤害）或流血压制；藏剑在探梅（保人）与斩岳（自身更滑溜）之间取舍。
出处：… ｜ 时效：旧赛季需复核
```

### 规则明细

**一、集火顺序**

- 用 `己方组合 + 敌方类型` 命中 `matchups.json`（复用 guide 引擎的命中逻辑），取标签为「集火目标选择」的要点。
- 从要点原文按出现顺序提取敌方三心法名：模式含 `优先压` / `其次` / `先杀` / `主要杀` / `重点照顾` 等前缀后的心法名，与本局识别出的三心法求交集，编号成列表，每条附原文摘录（格式 `{序号}. {心法名} ｜ {分句}`；同一分句命中多个心法只输出第一条，避免重复行）。
- 有名单但部分未命中：只列命中的；一个都没命中或无该对阵要点 → `集火顺序：【暂缺】（KB 无此对阵的集火要点）`。

**二、敌方弱点 / 抓点时机 / 关键技能 CD**

- 每个识别心法查 `quickref.json`：
  - `role`、`catch`（抓点信号 + 真空期 + 时机）原样输出；
  - `skills` 中 `tags` 含 `catch` 或 `burst` 的条目，输出 `技能名 CD（描述）`（取 `text` 字段）；
  - 也输出 `defense` 中的关键保命技能 CD（供集火时判断对方是否可击杀）——只摘含 CD 数字的句子，避免整段冗长。
- 心法不在 quickref → 该心法条目写【暂缺】。
- GuideCard 的 `enemies` 顺序即槽位顺序，按此顺序输出三段。

**三、我方流派**

- `combos.json[己方组合].sections` 中筛 `text` 含「流派」或「流血」的要点，按原文顺序输出（如策藏的"天策偏破重围或流血压制"）。
- 未命中 → `我方流派：【暂缺】`；己方组合未预设 → `我方流派：【暂缺】（未预设己方组合）`。

**出处与时效**：每段附 `source`（空则省略）与 `freshness`；整条消息尾部附生成时间。

## 5. 配置与安全

`Config` 新增 `napcat` 字段，`#[serde(default)]` 保证老配置反序列化兼容：

```rust
pub struct NapcatConfig {
    pub url: String,          // 默认 "http://120.48.178.102:3000"
    pub token: String,        // 默认 "P-80YTv4CezBlDwG"
    pub group_id: u64,        // 默认 940281944（欢乐英语JJC）
    pub push_hotkey: String,  // 默认 "Ctrl+Shift+H"
    pub enabled: bool,        // 默认 true
}
```

- 设置页新增「NapCat 推送」区块：地址、token（`type=password`）、群号、热键、启用开关；保存走现有 `set_config`。
- token 存本地 config 文件（用户目录，不在仓库内），不进 git、不打日志。
- 请求头 `Authorization: Bearer {token}`；超时 5s。

## 6. UI 与交互

- 悬浮窗攻略卡头部按钮组（现有 collapse/fontsize/close）加「推」按钮，复用 `collapse-btn` 样式，`title="发送到 QQ 群"`。
- 点击流程：按钮进入 loading（防重复点击，显示「…」）→ 结果落在卡片内 `.push-status` 状态行：成功 `✓ 已发送到群` 约 2s 后自动清除，失败 `发送失败：{原因}` 保留至下次成功（执行期修订：规格原文的「按钮变 ✓」收敛为状态行反馈，计划 Task 8 成文，功能等价）。
- 全局热键 `Ctrl+Shift+H`：启动时注册在 `lib.rs`（与识别热键并列，handler 内区分快捷键分发）；`set_config` 后注销旧热键、注册新热键；无 `last_card` 时 emit 事件让前端提示"尚无识别结果"。
- `enabled=false` 时按钮隐藏、热键不注册。

## 7. 错误处理

| 场景 | 行为 |
|---|---|
| 未启用 / token 或群号为空 | `Err("NapCat 推送未配置")` |
| 要点级数据缺失（心法/组合不在表里） | 不报错，消息内标【暂缺】 |
| 数据文件缺失/损坏（`quickref.json` 等读不出） | `Err("读取/解析 xxx.json 失败：…")` |
| 无已识别结果 | `Err("尚无识别结果，请先识别")` |
| 按钮与热键并发触发（in-flight） | 后者 `Err("已有推送进行中，请稍候")`（`AppState.pushing` AtomicBool 守卫，防往真实群双发） |
| 网络不通 / 超时（5s） | `Err("无法连接 NapCat（{地址}）：{原因}")` |
| HTTP 非 200 或 `retcode != 0` | `Err("NapCat 返回错误：{status/retcode}")` |

任何失败都不影响识别与攻略展示主流程。

## 8. 测试

- **单测（`push.rs` 内 `#[cfg(test)]`）**：
  1. 集火要点命中并提取出心法顺序；
  2. 集火提取不到 →【暂缺】；
  3. 三心法 quickref 全命中，技能 CD 格式正确；
  4. 未知心法 → 条目【暂缺】；
  5. 流派命中 / 未命中 / 己方组合未预设三种路径；
  6. 完整消息快照测试（锁定格式）。
- **集成**：`cargo test` 全绿；开发机手动触发一次真实发送到 `欢乐英语JJC` 群（经用户确认后执行）。
