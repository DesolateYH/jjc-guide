// 快速应对数据自检：逐类逐行算出悬浮窗实际会显示的技能图标，并检查
// 图标文件、官方描述/回退文本是否齐全。任何一项缺失都以非零退出。
import { existsSync, readFileSync } from "node:fs";
import { displayCd, selectLineSkills } from "../src/skill-chips.ts";

const LINES = [
  { key: "catch", label: "抓点" },
  { key: "burst", label: "爆发" },
  { key: "defense", label: "减伤" },
];

function loadJson(relativePath) {
  return JSON.parse(readFileSync(new URL(relativePath, import.meta.url), "utf8"));
}

function iconExists(icon) {
  if (!icon || !icon.startsWith("/skills/") || !icon.endsWith(".png")) return false;
  return existsSync(new URL(`../public${icon}`, import.meta.url));
}

function main() {
  const quickref = loadJson("../data/quickref.json");

  let skillInfo;
  try {
    skillInfo = loadJson("../data/skill-info.json");
  } catch {
    console.error("缺少 data/skill-info.json，请先运行 node tools/build-skill-info.mjs");
    process.exitCode = 1;
    return;
  }

  const errors = [];
  const usedNames = new Set();
  const noIcon = [];
  const unknownCd = new Set();

  const descriptionFor = (skill) =>
    (skillInfo.skills?.[skill.name]?.desc ?? "").trim() || (skill.text ?? "").trim();

  console.log("快速应对图标自检\n");

  for (const [className, ref] of Object.entries(quickref)) {
    console.log(`【${className}】`);

    const seenNames = new Set();
    for (const skill of ref.skills ?? []) {
      const name = (skill.name ?? "").trim();
      if (!name) {
        errors.push(`${className}: 存在空技能名`);
        continue;
      }
      if (seenNames.has(name)) {
        errors.push(`${className}: 技能重复 ${name}`);
      }
      seenNames.add(name);

      if (skill.icon && !iconExists(skill.icon)) {
        errors.push(`${className}/${name}: 图标缺失或路径非法 ${JSON.stringify(skill.icon)}`);
      }
    }

    for (const line of LINES) {
      const text = ref[line.key] ?? "";
      const mentioned = selectLineSkills(ref.skills ?? [], text);
      const chips = mentioned.filter((skill) => Boolean(skill.icon));

      for (const skill of mentioned) {
        usedNames.add(skill.name);
        if (!text.includes(skill.name)) {
          errors.push(`${className}/${line.label}: 图标 ${skill.name} 未在文字中出现`);
        }
        if (!skill.icon) {
          noIcon.push(`${className}/${line.label}/${skill.name}`);
          continue;
        }
        if (!iconExists(skill.icon)) {
          errors.push(`${className}/${line.label}/${skill.name}: 图标文件不存在`);
        }
        if (!descriptionFor(skill)) {
          errors.push(`${className}/${line.label}/${skill.name}: 官方描述和回退文本都为空`);
        }
        if (displayCd(skill.cd) === "CD?") {
          unknownCd.add(skill.name);
        }
      }

      const names = chips.map((skill) => skill.name);
      console.log(`  ${line.label}: ${names.length > 0 ? names.join(" / ") : "（无）"}`);
    }
  }

  const unused = [];
  for (const [className, ref] of Object.entries(quickref)) {
    for (const skill of ref.skills ?? []) {
      if (!usedNames.has(skill.name)) unused.push(`${className}/${skill.name}`);
    }
  }

  console.log("");
  if (unknownCd.size > 0) {
    console.log(`缺少官方 CD（图标显示 CD?）：${[...unknownCd].join("、")}`);
  }
  if (noIcon.length > 0) {
    console.log(`文字提到但缺图标（不会显示）：${noIcon.join("、")}`);
  }
  if (unused.length > 0) {
    console.log(`未被任何一行文字提到的技能（不会显示，保留作候选）：${unused.join("、")}`);
  }

  if (errors.length > 0) {
    console.error(`\n发现 ${errors.length} 个问题：`);
    for (const error of errors) console.error(`- ${error}`);
    process.exitCode = 1;
    return;
  }

  console.log("\n自检通过。");
}

main();
