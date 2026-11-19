# `tests/fixtures/` — 识别回归样本（待补）

本目录用于存放**真实 3v3 截图**，作为识别准确率回归测试的输入。
当前为空，**这是有意为之**：开发环境（macOS arm64，且无真实剑网3截图）里没有
可用的真实游戏截图，无法采集标注样本，因此真实截图的回归在 Task 8 中被推迟，
只保留了 `src-tauri/tests/recognition.rs` 里的合成模板回归测试。

## 待补内容

1. 多分辨率的真实 3v3 对战截图（1920×1080、2560×1440 等），例如
   `shot_1080p.png`、`shot_1440p.png`，放在本目录。
2. 标注文件 `labels.json`，格式为「文件名 -> 敌方 3 个心法中文名」：

   ```json
   {
     "shot_1080p.png": ["天策", "藏剑", "冰心"],
     "shot_1440p.png": ["蓬莱", "纯阳", "万花"]
   }
   ```

3. 同时把对应的真实心法图标裁剪图放进 `data/icons/`，并在
   `data/icons/icons.json` 里建立 `id/name/file` 映射；替换掉当前的占位图。
   （同一心法可存多个尺寸的模板，共用 `id`、不同 `file`，用于多尺度匹配。）

## 如何在目标 Windows 机上跑回归

```bash
cd src-tauri
cargo test --test recognition
```

规划中的回归测试 `recognizes_enemy_three_from_fixtures`（尚未实现）目标：对
`labels.json` 中所有标注槽位，识别准确率 **≥ 90%**。当前仓库里的
`recognition.rs` 只含合成测试；补完真实样本后，按计划 Task 8 Step 2 的形式
加入基于 `labels.json` 的端到端断言，并持续扩充样本直到达标。

`docs/benchmark.md` 里的 P95 < 3s 基准也应基于本目录的真实截图在目标机复测。
