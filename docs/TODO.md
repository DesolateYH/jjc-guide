# TODO — 奇穴识别功能（换机续做清单）

> 更新：2026-12-02。分支 `impl/jjc-guide`（HEAD `6edf4b0`，已推送 origin）。
> 权威计划：`docs/superpowers/plans/2026-12-01-talent-recognition.md`
> 状态台账：`docs/superpowers/plans/2026-12-01-talent-recognition-tracking.md`
> 需求规格：`docs/superpowers/specs/2026-12-01-talent-recognition-design.md`

## 当前状态（全绿基线）

- Task 1-10 + Task 11A/11B（内容门禁）全部闭环并评审通过，已推送。
- 门禁：`cargo test` **91** / `cargo clippy --all-targets` **0** / `npx tsc --noEmit` **0** / `python3.13 -m pytest tools/tests` **28** / 工作树干净。
- 数据：`data/talents.json` 综合桶 644 条/863 点（净化后），26 桶共 ~2438 条目。
- 热键 B（`talent_hotkey` Ctrl+Shift+T）当前**故意失效**：`talent_profiles` 空 + `data/talent_icons/` 不存在 → 返回文档化标定错误；热键 A 主流程不受影响。

## 阻塞项（下一步）

### Task 11：标定收尾 —— 等用户截图

1. **向用户要 2-3 张对方奇穴面板原始 PNG**（需求已写在 `docs/data-collection.md` 第 8 节：逐字错误文案、心法命名、缩放回报要求）。
2. 截图到位后按计划 Task 11 Step 0-6 执行：
   - Step 0：12+1 项人工验收（第 13 项 = 展示层门禁：无 `**`/反引号/`](` 残留、单奇穴 ≤5 条、单条 ≤161 字含 `…`）
   - 标定（NCC 阈值 0.6 / 坐标）→ `tools/crop_talent_icons.py` 裁模板 → 真实回归 → 识别点亮
3. 开启识别前的数据侧 follow-up（计划 Task 11A 已记）：**cap 丢 caveat**——综合桶纯引用行（`《标题》+URL`/`来源：bps/…`）剔除或垫后 + caveat 行（【暂缺】/待实机验证）不排末；超 cap 并集已 86→32，剩余在点亮前收口。**不在展示层长排序启发式**（评审裁定）。

## 跟进项（非阻塞，按优先级）

| # | 项 | 位置 | 说明 |
|---|-----|------|------|
| 1 | cap caveat 数据侧收口 | `tools/build_data.py` | 见上，点亮前必须 |
| 2 | `set_config` 三键共享 rebind | `src-tauri/src/commands.rs` | NapCat 接缝（push 热键 `Ctrl+Shift+H` 同文件），当前三键各自 rebind |
| 3 | `e.repeat` 防抖 | `src/main.ts` | 长按 ~30 次/秒发 `set_config`；`if (e.repeat) return;`（Tab/Escape 后、preventDefault 前） |
| 4 | `(true,false)` plan 测试 | `src-tauri/src/config.rs` | 防条件漏奇穴键 |
| 5 | spec §5 偏离已记录 | 计划文档 | 归属在扫描之后 → 单库匹配（0.6 阈值缓解），受控偏离不修 |
| 6 | 词表边界 | `tools/build_data.py` | `SPEC_FULL_NAMES` 未收 相知/莫问/易筋经/紫霞功 等；当前 KB 实测 0 漏网，**换 KB 或扩库需重测** |
| 7 | 碎片名惰性数据 | — | 综合桶 2 字碎片名（`层级`/`表格` 等 ≈54）union 按真奇穴名查询永不命中；扩词表误伤 > 收益，不处理 |
| 8 | 更早遗留打磨 | `src/main.ts` / `config.rs` | `e.code` 替代 `e.key`、热键保存 seq 防护、`hotkey_status` 具名结构体、回滚文案过度报警（见台账 Task 2/3 遗留节） |

## 换机环境备忘

- pytest/Pillow 用 **`python3.13`**（默认 python3 无 pytest）。
- `tools/build_data.py` 需要 `--kb ~/orca/projects/kb-j3`（重建幂等：build 后 `git status --porcelain data/` 应为空）。
- Rust 测试：`cd src-tauri && cargo test`（预期 91）。
- 并行 NapCat 推送工作流同分支提交：冲突规则见计划开头「代码冲突」节（`with_handler` 合并形态、`AppState` 字段并集）。
- subagent 并行约束：只 add 白名单路径、`index.lock` 等 1-2s 重试 ≤3 次。
