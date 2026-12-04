# TODO — 奇穴识别功能（换机续做清单）

> 更新：2026-12-04。分支 `impl/jjc-guide`（奇穴首版标定已落地，工作区待提交）。
> 权威计划：`docs/superpowers/plans/2026-12-01-talent-recognition.md`
> 状态台账：`docs/superpowers/plans/2026-12-01-talent-recognition-tracking.md`
> 需求规格：`docs/superpowers/specs/2026-12-01-talent-recognition-design.md`

## 当前状态（全绿基线）

- Task 1-10 + Task 11A/11B（内容门禁）全部闭环并评审通过，已推送。
- **Task 11 首版标定已完成（2026-12-04）**：1920x1080 接通气纯/天策/苍云 3 个心法，
  9 槽 60x60 档案 + 27 个模板；`talent_real` 3 项 27/27 @1.0，端到端 9/9（350-360ms），
  阵容识别 88%/88%。详见 `docs/recognition-calibration.md` 第 9 节。
- 门禁：`cargo test` **109** / `npx tsc --noEmit` **0** / `npm test` **86** / `vite build` ✅ / 工作树待提交。
- 数据：`data/talents.json` 综合桶 644 条/863 点（净化后），26 桶共 ~2438 条目。
- 热键 B（`talent_hotkey` Ctrl+Shift+T）在 1920x1080 已可用；其他分辨率仍返回文档化「未配置」错误。

## 仍待完成（非阻塞）

1. **更多心法/分辨率样本**：当前仅 3 心法、1920x1080；其他分辨率、UI 缩放变化需重新标定。
2. **KB 内容缺口**：已标定的 27 个奇穴中仅 14 个有应对条目（气纯 2/9、天策 6/9、苍云 6/9），
   其余识别后显示【暂缺】。补 kb-j3 奇穴内容并重建 `data/talents.json` 后体验才完整。
3. **真机跨场景验证**：计划 Task 11 Step 0 的 13 项人工验收（不同地图/面板位置/缩放、归属、
   字体、热键冲突等）尚未逐项执行。
4. **cap 丢 caveat 数据侧收口**（计划 Task 11A 已记）：综合桶纯引用行（`《标题》+URL`/`来源：bps/…`）
   剔除或垫后 + caveat 行（【暂缺】/待实机验证）不排末；超 cap 并集 86→32 后继续收口。
   **不在展示层长排序启发式**（评审裁定）。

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
