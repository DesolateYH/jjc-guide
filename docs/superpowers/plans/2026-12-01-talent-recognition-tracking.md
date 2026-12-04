# Talent Recognition — 执行追踪（subagent-driven-development）

计划：`docs/superpowers/plans/2026-12-01-talent-recognition.md`
模式：每任务一个实现 subagent → spec 合规评审 → 代码质量评审 → 标记完成
基线（2026-12-02 实测）：cargo 52 / pytest 12 / tsc 0 errors

| # | 任务 | 实现 | Spec 评审 | 质量评审 | 提交 |
|---|------|------|-----------|----------|------|
| 1 | Config 新增 talent_hotkey / talent_profiles | ✅ | ✅ | ✅ `38f2db5` | `38f2db5` |
| 2 | 热键动态注册与路由 | ✅ | ✅ | ✅ 修复后 `2a98da5` | `1707bbd`+`2a98da5` |

### Task 2 评审遗留打磨项（复审 Approved，非阻塞，Task 3 顺带处理）
1. `config.rs` plan 测试只测 `(false,true)`，建议补 `(true,false)` 一行（防止条件漏掉奇穴键）。
2. 回滚文案可能「过度报警」：`plan.unregister` 含从未注册成功的旧键，restore 失败时误报——可改为只对 `old_registered` 的键要求恢复成功，或文案改「部分旧热键未能恢复」。
3. **Task 3 相关**：启动热键未注册时，保存任意配置（如改己方组合）会返回热键错误且 `manual_analyze` 不执行——这是「同值重试」的预期路径（按提示重设即恢复），Task 3 的 UI 提示要按此语义措辞；`hotkey_status` 顺带覆盖「两个 key 解析后相等（手改 config.json）」的提示。
| 3 | 前端热键设置输入框 | ✅ | ✅ | ✅ 修复后 `21be4b3` | `c210b04`+`21be4b3` |

### Task 3 评审遗留（Approved，非阻塞，下轮碰 ui.ts 顺手）
1. `e.repeat` 未过滤：长按键 ~30 次/秒重复发 `set_config`（每次幂等但重写 config.json）——加 `if (e.repeat) return;`（Tab/Escape 之后、preventDefault 之前）。
2. field 白名单在 `preventDefault` 之后：未知 data-field 时按键被静默吞（当前不可达）——白名单可前移。
3. Escape 注释「退出」不成立：无 blur 处理——要么 `input.blur()` 要么改注释。
4. （更早遗留）e.code 替代 e.key（非 QWERTY 布局）；热键保存 seq 防护；后端 duplicate 判定/`hotkey_status` 具名结构体（误诊「被占用 vs 配置非法 vs 同键」）。
| 4 | LastAnalysis + TalentState | ✅ | ✅ | ✅+加固 `1c29e10`+接线 `8619a66` | `b1ffeda`+`1c29e10`+`8619a66` |

### Task 4 评审记录（Ready to merge → 加固轮 → 接线轮）
- 质量评审 6 条 Recommendations 已分流：**#1 seq 竞态** → 后端 `<=`+`reset` 保留 seq（`1c29e10`）+ 前端 `talentSeq++`（计划 Task 8）；**#2 闸门/归属校验** → 计划 Task 7；**#4 归属排序** → 计划 Task 6；**#5 record_scan 消费** → 计划 Task 7；#3/#6 记档。
- 复审阻断项：`reset()` 未接线（生产两行仍 `= default()` 归零）→ 计划 8a′ + 接线修复执行中，验收 = 生产区 grep 零命中 + 68 绿 + clippy 0。
- **记档（不修）**：首个 B 扫描在途时按 A（last_seq 仍 0）的 seq=1 残留竞态——概率极低、Task 8 前端 `talentSeq++` 兜底、根治需 epoch（抓图前取 generation，识别后比对）。若未来前端 guard 失效则升级。
- **记档（Task 7 注意）**：计划里 `record_scan` 返回 false → `Err("扫描结果已过期…")` 分支，在接线后才真正可能触发；Task 7 执行时确认该文案路径。
| 5 | talents.json 提取管道 | ✅ | ✅ | ✅+去重修复 `30a0386` | `1622950`+`4a4a0c8`+`30a0386` |

### Task 5 评审遗留（Approved，记档）
- Minor #6 打印文案（`talents=26` 实为桶数）、#8 `速查` 误杀 1 条数值行——不修。
- **#7 markdown 残留（22% 条目含 `**`/反引号/URL，最长 817 字）→ Task 8 展示层处理**（截断/清理，不改抽取口径）。
- Recommendations：Task 7 后可做「可达性对账」（识别图标名 vs 产物 key 的命中率指标）；point 粒度过大时在 `talent_points` 或展示层截断。
- 冗余 `import pytest`（函数内）——后续顺手清。
| 6 | GuideEngine 奇穴小节拼装 | ✅ | ✅ | ✅+修复 `f10cbeb` | `9afda22`+`8b900e0`+`ada03af`+`f10cbeb` |
| 7 | analyze_talents / assign_talent 命令 | ✅ | ✅ | ✅+跟进 `4b6882b` | `c18ec4e`+`4b6882b` |
| 8 | 前端奇穴链路（归属条/小节/指标） | ✅ | ✅ | ✅+修复 `dfbb6f5` | `76fe25b`+`dfbb6f5` |
| 9 | crop_talent_icons.py 工具 | ✅ | ✅ | ✅+两轮硬化 `c9e520b` | `b688b6d`+`41ae2a8`+`c9e520b` |
| 10 | 数据需求文档（面板截图） | ✅ | ✅ | ✅+修复 `d1c0184` | `35b2301`+`d1c0184` |
| 11 | 标定收尾（1920x1080 三心法首版） | ✅ | ✅ | ✅ | 2026-12-04 |
| — | 最终整体代码评审 | [ ] | — | — | — |

## 环境备注
- pytest/Pillow 用 `python3.13`（默认 python3 无 pytest）
- kb-j3 实际路径 `~/orca/projects/kb-j3`（build_data 需传 `--kb`）
- 分支 `impl/jjc-guide`；并行会话 NapCat 推送计划可能执行——冲突规则见计划文档开头「代码冲突」节

### Task 6 评审记录（Yes + 覆盖补强）
- 质量评审 Ready-to-merge: Yes（重排/幽灵心法/前缀/占位逐分支实测、75 绿、clippy 0）。
- 2 Important 测试缺口（并集语义、前缀追加分支）→ 补强任务执行中（含 unknown==1 文案断言 + 两行防误改注释）。
- 记档不修：debug_assert 幽灵心法、`find` 首条同名的隐式契约（建议 Task 5 测试断言桶内名唯一）、contains vs starts_with 取舍（57% 正文含中部括号，盲改会破坏去重）、综合桶伪名/跨职业正文过滤（最终评审决策点）。
- **量级观察（Task 8/最终评审）**：并集后单奇穴最长 4031 字、35 组超 1000 字、837/3427 条含 `**`/反引号/URL——悬浮窗必须截断（Task 5 已记给 Task 8）。
- **标题字符串耦合**：ui.ts `=== "对方奇穴针对性应对"` 与 guide.rs 字面量无测试保护——记给最终评审（后端提 pub const 或前端断言）。

### Task 9 闭环（c9e520b）+ Task 7/8 评审记录
- **Task 9 ✅ 闭环**：`41ae2a8` → 两行硬化 `c9e520b`（空名断言 match= 锁自己分支 + strip 后判重），controller 亲跑验收：24 绿、["a"," a"] 拒绝、变异禁用 guard 必红。
- **Task 7 质量评审 Yes**（79 绿/clippy 0/锁序无嵌套）→ 小修执行中：seq 注释诚实化（等 seq 拦得住、in-flight 下一 seq 靠主线程串行，改 async 需 epoch）、图标库错误加下一步指引、拒绝 assign("未知")、last_card 不刷新注释。记档：async 化、capture 错误文案、阈值边界测试、assign 先消费 pending、epoch 计数器、可测片段抽取、seq 引导（webview reload）、OnceLock 缓存。
- **Task 8 质量评审 With fixes** → 修复执行中（归属后自动展开长攻略=控制器决策、assignTalent epoch 守卫、trigger-talent-analyze 补 talentScan=null、CSS 死字号、any→类型、aria）。**12 项人工验收清单已存评审报告，Task 11 时与 plan Step 6 合并执行**（含：双击防重、扫描中点归属+热键 A 的竞态、0/9 全未知、字体缩放、热键配置回归、macOS 录屏拒绝）。
- **Task 6 第二份质量评审 With fixes（真 bug）**：section 级 seen 吞掉第二个敌人的【未知槽位】行（隔离实测复现）+ contains→starts_with + 变异证明的测试缺口（前缀格式分支、==1 分支、多心法 fixture、损坏 talents.json）→ **等覆盖补强任务完成后派修复轮**（同文件防冲突）。跨任务记档：单奇穴最多 17 条/4031 字的展示截断（最终评审决策点）。

### Task 6 第三份质量评审（Yes）+ Task 11 数据门禁
- 第三评审（隔离 worktree，75 绿/clippy 0/变异实测）：Yes。**Task 11 硬门禁（数据契约）**：`综合` 桶实为全库名字索引——530/1001 名不在任何心法桶、367/1450 条正文以「门派·心法」开头、名字含碎片（选择/层数与数/代码/推荐）→ 真实输出出现「毒经分组挂花间内容」「奶毒分组挂冰心内容」。**Task 11 必须：净化综合桶（只留心法无关条目或加适用心法过滤）+ 数据测试断言（正文不以门派标签开头、名字非句子碎片），否则特性带错内容上线。**
- 合并到 Task 6 修复轮的项（等覆盖补强完成后执行，同文件防冲突）：① section 级 seen → 按组作用域（第二份评审真 bug：吞第二个敌人的【未知槽位】行）② contains→starts_with（归属标记）③ 多心法双未知槽 fixture 测试 ④ 损坏 talents.json 测试 ⑤ load 解析失败 eprintln（两份评审同提）⑥ talent_points doc「先…再…」→「并集（心法桶在前）」⑦ 空组头防御注释。
- 记档 Minor：跨桶同文本去重测试、幻影类排序测试（unwrap_or(0) 变异全绿）、Point::plain helper、小节长度上限（3敌×4奇穴≈30点压首屏——与「展示截断」合并为最终评审 UX 决策点）、去重键是否改 (奇穴名,text)（明教共享句有意为之，知道即可）。

### 修复轮落地（2026-12-02）
- **Task 7 已闭环**：跟进 `4b6882b`（seq 注释诚实化 / 图标库错误指引 / 拒绝 assign("未知") / last_card 注释）——controller 亲验 4 处 grep 各 1 命中 + cargo 81 绿。verdict 本为 Yes。
- **Task 6 修复 `c7452c0`**：① seen 按组作用域（真 bug：双敌占位行）② contains→starts_with（controller 裁决采纳，标记正确性>压缩）③ 损坏 JSON eprintln ④ 空组守卫 ⑤ doc 并集措辞 **Task 6 ✅ 闭环**（`ada03af` → 补丁 `f10cbeb`）：6a seen 按组、6b starts_with（controller 裁决）、6c 损坏 JSON 日志、6d 空组守卫、6e doc 并集、6f 测试全数（+4 锚点）。复审亲手跑 5 条变异全部翻红（含此前「改坏仍绿」的 M3 跨桶去重/M4 幻影排序/M5 前缀不叠加），cargo 87 绿 + clippy 0，verdict ✅。tracking 误报（5测试/86绿）已自纠为实况。
- **Task 8 修复 `dfbb6f5`**：自动展开（控制器决策）+ epoch 守卫（捕获不自增）+ talentScan=null + CSS 死字号 + TalentMetrics 类型 + aria/focus-visible；tsc 0 / cargo 81 / pytest 24；唯一偏离 = invoke<TalentScan>(...) 泛型形式（类型所需）。复审运行中。
- **Task 10 修复**：运行中（Critical 现状口径 + 4 Important + 顺手 Minor）。
- 三份 Task 6 评审的共同裁决已固化进计划 Step 6；数据契约门禁（综合桶净化）挂 Task 11。

### Task 10 闭环 + 全任务完成（2026-12-02）
- **Task 10 ✅**：修复 `d1c0184` controller 机械验收全过（错误文案逐字、残留陈述 grep 0、清单结构、热键默认值、单文件）。
- **Task 1-10 全部闭环**；进入最终整体评审 → 全量回归 → 推送。Task 11 标定保持阻塞（等面板截图），不进本次推送。

### 最终整体评审（Ready to push: Yes，零 Critical）
- **链路完整性**：8/8 invoke 名、6/6 事件名逐跳核对一致；seq/epoch 四条重置路径双侧单调；小节只在真实扫描后出现。
- **Spec §8 表 8 行全覆盖**；§1 性能指标（<1s）待 Task 11 真机测。
- **Important #1（接缝，跟进票）**：`set_config` 单次保存同时改 talent+push 键且 push 注册失败时，OS 已换新 talent 键而内存/磁盘仍是旧的 → 双键失效直到下次保存/重启（窄、自愈）。修法：共享 rebind 块统一 plan 三键再提交，或 push 失败时回滚 talent plan。**归 NapCat 共享 rebind 后续，不阻塞。**
- **Important #2（Task 11 硬门禁，已有记录但升级为评审背书）**：综合桶跨门派内容（275/1450 条门派开头）、markdown 残留 789/3427、最长 union 4031 字、renderCard 无截断——**Task 11 开启识别前必须处理**（综合桶净化 + 展示层截断/清理），否则自动展开会立刻把内容质量问题暴露给用户。
- **Important #3（静默偏离，补记）**：spec §5「按面板归属心法过滤候选再 NCC」**未实现也未记录**——因归属在扫描之后（手动三选一），单库全心法匹配。实际影响仅跨类 NCC 假阳性，0.6 阈值缓解。**已记为受控偏离**：Task 11 若真机出现跨类误识，再考虑扫描前选心法。
- **12 项人工验收清单已固化进计划 Task 11 Step 0**（原先只在评审报告里，会丢）。
- 全量验证：cargo 87 / clippy 0 / tsc 0 / vite build ✅ / pytest 24 / KB 构建字节级可复现 / 工作树干净 / landmine grep 零命中 / 历史线性 ahead 14。

## Task 11A/11B 内容门禁（评审驱动，2026-12-02）

| 任务 | 实现 | 评审链 | 状态 |
|------|------|--------|------|
| 11A 数据侧·综合桶净化 | `ea18010` → `5fbc8e8`（形态5）→ `b77744b`（形态6/7 门派/心法全名） | spec ✅ → 修复 → v2 spec 复审 **Closed**（86 点全量召回零漏、15 唯一文本零误伤、三轮变异红、类桶深比相等、重建幂等） | ✅ |
| 11B 展示侧·cap+截断+清理 | `c7bc811` → `ad903d9`（安全边界回退）→ `a9b5c35`（`[` 分支覆盖+不动点回退） | spec ✅（161 数学实测、变异双红）→ 质量 **With fixes** → 修复 → 复审 **Closed**（763 超长点 0 残留、双变异各只红目标测试、单调性推演） | ✅ |

量化：综合桶 1001/1450 → **644/863**（碎片名 58 + scoped 形态1-7 共 587 点移除）；单奇穴 cap 5 点/160 字截断（161 含省略号）+ 安全边界回退（不切半 markdown 链接/不悬空开括号）+ markdown 展示层清理。

计划修正：`43e740f`（11A 计数 27→26、乘龙锚点、fixture 类文件）、`22b9c7a`（第 13 项人工验收、cap caveat follow-up）、`06ba7b8`（形态5 范围）、`8d27848`（v2 词表范围、11B 观察补丁）。

遗留（识别点亮前处理，已记计划）：cap 丢 caveat 归数据侧（综合桶纯引用行+caveat 排序，超 cap 并集 86→32）；碎片名惰性数据不处理；SPEC_FULL_NAMES 词表边界换 KB 需重测。

全量回归：cargo **91** / clippy **0** / tsc **0** / pytest **28** / 工作树干净。

## Task 11 首版闭环（2026-12-04）

- **样本**：气纯（紫霞功）、天策（傲血战意）、苍云（分山劲）三套真实面板截图；1920x1080 桌面捕获。
  其中气纯/苍云加入 `tests/fixtures/` 回归样本；天策仅生成模板。
- **档案**：`default_talent_profiles()` 写入 1920x1080 的 9 个 60x60 槽（中心 y=536.5）。
  实测不同场次面板有约 ±13px 位移与 3.5% 缩放，60x60 槽内滑动 38x38 模板吸收偏差；
  槽宽 60 < 槽间距 69.5，不会串相邻奇穴。
- **模板**：`data/talent_icons/` 27 个（3 心法 x 9 槽）+ `talent_icons.json`。
- **证据**：`cargo test` **109** 绿；`talent_real` 3 项 27/27 槽 @1.0；端到端苍云/气纯均 9/9
  （350-360ms、槽位档案 1920x1080），同屏阵容识别 苍云 88%/88%；tsc 0 / npm test 86 / vite build ✅。
- **遗留**：更多心法/分辨率样本；KB 内容覆盖 14/27（其余【暂缺】）；计划 Task 11 Step 0 的
  13 项人工验收尚未在真实对局逐项执行。
- 详见 `docs/recognition-calibration.md` 第 9 节；`docs/TODO.md` 已同步。
