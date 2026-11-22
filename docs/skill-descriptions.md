# 技能图标与官方描述数据

## 数据来源

- 官方客户端技能表（JX3Box 提取）：`jx3box-talent/raw/skill.txt`
- Buff 表：`jx3box-talent/raw/buff.txt`
- 技能调息：`gyorkluu/jx3-pvp-analyzer/backend/data/skill-cd.json`
  （从官方 PVP 接口 `m.pvp.xoyo.com` 采集的 SkillID → 调息毫秒）
- 技能图标：`https://icon.jx3box.com/icon/<IconID>.png`

当前生成日期：2026-11-22（源表最后更新 2026-10-13）。官方表更新后重跑生成脚本即可。

## 重新生成

```powershell
npm run build:skill-info   # 生成 data/skill-info.json
npm run build:skill-cds    # 用官方调息数据补齐 quickref 里缺失的 CD
npm run fetch:skill-icons  # 补齐 public/skills 下缺失的图标
npm run verify:quickref    # 自检每行图标、图标文件和描述
npm test                   # 纯逻辑单元测试
```

`npm test` 直接运行 `.mjs` 测试并导入 `src/skill-chips.ts`，依赖 Node 22.6+
的 TypeScript 类型剥离（本机为 Node 23）。

首次运行 `build:skill-info` 会把 `skill.txt` / `buff.txt` 下载到
`tools/.cache/jx3box-talent/`（已加入 `.gitignore`），之后直接复用缓存。
生成的 `data/skill-info.json` 需要提交，运行时不需要联网。

## 规则

- 悬浮提示优先使用 `data/skill-info.json` 的官方描述；官方表未收录时回退
  `data/quickref.json` 里的 `text`。
- 官方描述会去掉 `<TALENT>` / `<TALENT_CORE>` / `<EnchantID>` 条件奇穴块，
  展开 `<BUFF ... desc>`，把 `<BUFF ... time>` 写成“一段时间”，并清理伤害数值
  占位、空括号和重复标点。
- 快速应对每行的图标只显示该行文字里出现的技能名，按第一次出现的顺序排列。
  单字技能（如“羽”）如果只出现在“青霄飞羽”这类更长的技能名里，不算单独提到。
- 图标旁边的 CD 优先使用 `quickref.json` 里已有的人工校对值；空值和
  `CD?` / `CD暂缺` 会用官方调息数据补齐。官方调息为 0 或 GCD 级别时写成
  “无”；仍查不到的保留 `CD?` 占位。
- 目前不做别名匹配（如“风车 / 鸟叫 / 松舍 / 献祭”），文字里只写简称的技能
  不会出图标。
- 段氏“铃鹿”在官方技能表里没有可用的图标/描述行，保留为无图标条目：
  不会显示图标，悬浮提示回退现有 KB 文本。
