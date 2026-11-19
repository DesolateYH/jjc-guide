# `data/icons/`

心法模板图目录。`icons.json` 把每个模板映射到 `id`（英文键）与 `name`（中文心法名）：

```json
{"id": "tiance", "name": "天策", "file": "tiance.png"}
```

> ⚠️ **当前 4 张 PNG（天策 / 藏剑 / 冰心 / 蓬莱）都是占位图（placeholder）**，仅用于打通
> `IconLibrary::load` 与 `recognizer::match_slot` 的算法开发流程，**不是游戏里的真实心法图标**。

- 占位图为 32×32 灰度 pattern，彼此有明显差异，便于验证 NCC 能区分不同模板。
- 真正的 27+ 心法模板、多分辨率版本、采集来源与尺寸说明在 **Task 8** 补齐。
- 多尺度匹配通过为同一心法存多条 `icons.json` 记录（相同 `id`、不同 `file`）实现。

替换占位图时保持 `icons.json` 中的 `file` 与这里的文件名一致即可，无需改 Rust 代码。
