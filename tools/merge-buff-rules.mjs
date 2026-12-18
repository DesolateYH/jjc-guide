// 合并 data/buff-rules-parts/batch-*.json 为完整的 data/buff-rules.json，
// 并同步生成去重后的 data/my-buff-whitelist.json。
//
// 输出结构严格对应 src-tauri/src/buff_rules.rs 中的 BuffRulesFile：
//   { version: 1, universal_defense_buffs: {...}, classes: {...} }
import {
  existsSync,
  mkdirSync,
  readFileSync,
  readdirSync,
  statSync,
  writeFileSync,
} from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const PROJECT_ROOT = resolve(fileURLToPath(new URL("..", import.meta.url)));
const VALID_TAGS = ["burst", "cc_immune", "major_defense", "invuln"];
const VALID_ROLES = ["stun_break", "burst", "defense"];

// 常见外援保命 Buff 的默认标签与图标回退值。图标优先从 quickref.json、
// skill-info.json 与 public/skills/ 自动解析，回退值仅在自动解析不到时使用。
const UNIVERSAL_DEFENSE_SPECS = [
  { name: "镇山河", icon: "1453.png", tags: ["invuln"] },
  { name: "舍身", icon: "1352.png", tags: ["major_defense"] },
  { name: "春泥护花", icon: "413.png", tags: ["major_defense"] },
  { name: "风袖低昂", icon: "1507.png", tags: ["major_defense"] },
  { name: "圣手织天", icon: "3028.png", tags: ["major_defense"] },
  { name: "南风吐月", icon: "7510.png", tags: ["invuln"] },
  { name: "探梅", icon: "2367.png", tags: ["cc_immune", "major_defense"] },
  { name: "折叶笼花", icon: "16602.png", tags: ["major_defense"] },
  { name: "龙葵自苦", icon: "15413.png", tags: ["major_defense"] },
  { name: "云生结海", icon: "7048.png", tags: ["major_defense"] },
  { name: "笑傲光阴", icon: "7068.png", tags: ["major_defense"] },
];

function compareStrings(a, b) {
  return a < b ? -1 : a > b ? 1 : 0;
}

function isPlainObject(value) {
  return value !== null && typeof value === "object" && !Array.isArray(value);
}

function sortRecord(record) {
  const sorted = {};
  for (const key of Object.keys(record).sort(compareStrings)) {
    sorted[key] = record[key];
  }
  return sorted;
}

function printHelp() {
  console.log(`用法: node tools/merge-buff-rules.mjs [选项]

读取 data/buff-rules-parts/batch-*.json，合并输出 data/buff-rules.json，
并生成去重后的 data/my-buff-whitelist.json。

选项:
  --parts-dir <dir>       分片目录（默认 data/buff-rules-parts）
  --out <file>            合并规则输出路径（默认 data/buff-rules.json）
  --whitelist-out <file>  白名单输出路径（默认 data/my-buff-whitelist.json）
  --data-dir <dir>        读取 quickref.json / skill-info.json 的目录（默认 data）
  --skills-dir <dir>      校验图标的目录（默认 public/skills）
  --strict                存在缺失图标时以非零退出码结束（默认仍写出文件并退出 0）
  -h, --help              显示帮助`);
}

function parseArgs(argv) {
  const opts = {
    partsDir: resolve(PROJECT_ROOT, "data/buff-rules-parts"),
    out: resolve(PROJECT_ROOT, "data/buff-rules.json"),
    whitelistOut: resolve(PROJECT_ROOT, "data/my-buff-whitelist.json"),
    dataDir: resolve(PROJECT_ROOT, "data"),
    skillsDir: resolve(PROJECT_ROOT, "public/skills"),
    strict: false,
    help: false,
  };

  function takeValue(index, flag) {
    const value = argv[index + 1];
    if (!value || value.startsWith("--")) {
      throw new Error(`参数 ${flag} 缺少取值`);
    }
    return value;
  }

  for (let i = 0; i < argv.length; i += 1) {
    const arg = argv[i];
    if (arg === "-h" || arg === "--help") {
      opts.help = true;
    } else if (arg === "--strict") {
      opts.strict = true;
    } else if (arg === "--parts-dir") {
      opts.partsDir = resolve(process.cwd(), takeValue(i, arg));
      i += 1;
    } else if (arg === "--out") {
      opts.out = resolve(process.cwd(), takeValue(i, arg));
      i += 1;
    } else if (arg === "--whitelist-out") {
      opts.whitelistOut = resolve(process.cwd(), takeValue(i, arg));
      i += 1;
    } else if (arg === "--data-dir") {
      opts.dataDir = resolve(process.cwd(), takeValue(i, arg));
      i += 1;
    } else if (arg === "--skills-dir") {
      opts.skillsDir = resolve(process.cwd(), takeValue(i, arg));
      i += 1;
    } else {
      throw new Error(`未知参数: ${arg}（使用 --help 查看用法）`);
    }
  }
  return opts;
}

function readJsonFile(filePath, label) {
  let raw;
  try {
    raw = readFileSync(filePath, "utf8");
  } catch (error) {
    throw new Error(`读取 ${label} 失败 (${filePath}): ${error.message}`);
  }
  try {
    return JSON.parse(raw.replace(/^\uFEFF/, ""));
  } catch (error) {
    throw new Error(`解析 ${label} JSON 失败 (${filePath}): ${error.message}`);
  }
}

function normalizeIconPath(value) {
  return String(value ?? "")
    .trim()
    .replace(/\\/g, "/")
    .replace(/^\.?\//, "")
    .replace(/^public\//i, "")
    .replace(/^skills\//i, "");
}

function normalizeIcon(value, where) {
  if (typeof value !== "string") {
    throw new Error(`${where}: icon 必须是字符串`);
  }
  if (!value.trim()) {
    return "";
  }
  const icon = normalizeIconPath(value);
  if (!icon || icon.includes("/")) {
    throw new Error(
      `${where}: icon 应为 public/skills/ 下的文件名，实际为 ${JSON.stringify(value)}`
    );
  }
  return icon;
}

function normalizeTags(value, where) {
  if (value === undefined || value === null) return [];
  if (!Array.isArray(value)) {
    throw new Error(`${where}: tags 必须是数组`);
  }
  const seen = new Set();
  for (const raw of value) {
    if (typeof raw !== "string" || !VALID_TAGS.includes(raw)) {
      throw new Error(
        `${where}: 非法 tag ${JSON.stringify(raw)}（允许: ${VALID_TAGS.join(", ")}）`
      );
    }
    seen.add(raw);
  }
  return VALID_TAGS.filter((tag) => seen.has(tag));
}

function parseFiniteNumber(value, where) {
  if (typeof value === "number" && Number.isFinite(value)) return value;
  if (
    typeof value === "string" &&
    /^\s*-?\d+(?:\.\d+)?\s*s?\s*$/.test(value)
  ) {
    const parsed = Number.parseFloat(value);
    if (Number.isFinite(parsed)) return parsed;
  }
  throw new Error(`${where}: 必须是有限数字`);
}

function normalizeBuffRule(raw, where) {
  if (!isPlainObject(raw)) {
    throw new Error(`${where}: buff 规则必须是对象`);
  }
  const icon = normalizeIcon(raw.icon, where);
  const tags = normalizeTags(raw.tags, where);
  const out = { icon, tags };
  if (
    raw.inferred_skill !== undefined &&
    raw.inferred_skill !== null &&
    raw.inferred_skill !== ""
  ) {
    if (typeof raw.inferred_skill !== "string" || !raw.inferred_skill.trim()) {
      throw new Error(`${where}: inferred_skill 必须是非空字符串或 null`);
    }
    out.inferred_skill = raw.inferred_skill.trim();
  }
  return out;
}

function normalizeSkillRule(raw, where) {
  if (!isPlainObject(raw)) {
    throw new Error(`${where}: 技能规则必须是对象`);
  }
  if (typeof raw.role !== "string" || !VALID_ROLES.includes(raw.role)) {
    throw new Error(
      `${where}: 非法 role ${JSON.stringify(raw.role)}（允许: ${VALID_ROLES.join(", ")}）`
    );
  }
  if (raw.default_cd === undefined) {
    throw new Error(`${where}: 缺少 default_cd`);
  }
  const default_cd = parseFiniteNumber(raw.default_cd, `${where}.default_cd`);
  if (default_cd < 0) {
    throw new Error(`${where}.default_cd 不能为负数`);
  }

  let default_charges = 1;
  if (raw.default_charges !== undefined) {
    if (
      !Number.isInteger(raw.default_charges) ||
      raw.default_charges < 1 ||
      raw.default_charges > 255
    ) {
      throw new Error(`${where}.default_charges 必须是 1..255 的整数`);
    }
    default_charges = raw.default_charges;
  }

  let trigger_buffs = [];
  if (raw.trigger_buffs !== undefined && raw.trigger_buffs !== null) {
    if (!Array.isArray(raw.trigger_buffs)) {
      throw new Error(`${where}.trigger_buffs 必须是字符串数组`);
    }
    trigger_buffs = [
      ...new Set(
        raw.trigger_buffs.map((item, index) => {
          if (typeof item !== "string" || !item.trim()) {
            throw new Error(`${where}.trigger_buffs[${index}] 必须是非空字符串`);
          }
          return item.trim();
        })
      ),
    ];
  }

  let blind_spot = false;
  if (raw.blind_spot !== undefined) {
    if (typeof raw.blind_spot !== "boolean") {
      throw new Error(`${where}.blind_spot 必须是布尔值`);
    }
    blind_spot = raw.blind_spot;
  }

  return {
    role: raw.role,
    default_cd,
    default_charges,
    trigger_buffs,
    blind_spot,
  };
}

function normalizeTalentOverride(raw, where) {
  if (!isPlainObject(raw)) {
    throw new Error(`${where}: 奇穴覆盖规则必须是对象`);
  }
  if (typeof raw.skill !== "string" || !raw.skill.trim()) {
    throw new Error(`${where}.skill 必须是非空字符串`);
  }
  const cd_delta =
    raw.cd_delta === undefined
      ? 0
      : parseFiniteNumber(raw.cd_delta, `${where}.cd_delta`);
  let charges_delta = 0;
  if (raw.charges_delta !== undefined) {
    if (
      !Number.isInteger(raw.charges_delta) ||
      raw.charges_delta < -128 ||
      raw.charges_delta > 127
    ) {
      throw new Error(`${where}.charges_delta 必须是 -128..127 的整数`);
    }
    charges_delta = raw.charges_delta;
  }
  return { skill: raw.skill.trim(), cd_delta, charges_delta };
}

function normalizeClassRule(raw, className, sourceFile) {
  const where = `${sourceFile} / ${className}`;
  if (!isPlainObject(raw)) {
    throw new Error(`${where}: 心法规则必须是对象`);
  }
  if (
    !Object.prototype.hasOwnProperty.call(raw, "skills") &&
    !Object.prototype.hasOwnProperty.call(raw, "buffs") &&
    !Object.prototype.hasOwnProperty.call(raw, "talent_overrides")
  ) {
    throw new Error(
      `${where}: 不是有效的 ClassBuffRule（需包含 skills / buffs / talent_overrides）`
    );
  }

  const out = { skills: {}, buffs: {}, talent_overrides: {} };

  if (raw.skills !== undefined) {
    if (!isPlainObject(raw.skills)) {
      throw new Error(`${where}.skills 必须是对象`);
    }
    for (const [rawName, rule] of Object.entries(raw.skills)) {
      const name = rawName.trim();
      if (!name) throw new Error(`${where}.skills 存在空技能名`);
      out.skills[name] = normalizeSkillRule(rule, `${where}.skills.${name}`);
    }
  }

  if (raw.buffs !== undefined) {
    if (!isPlainObject(raw.buffs)) {
      throw new Error(`${where}.buffs 必须是对象`);
    }
    for (const [rawName, rule] of Object.entries(raw.buffs)) {
      const name = rawName.trim();
      if (!name) throw new Error(`${where}.buffs 存在空 Buff 名`);
      out.buffs[name] = normalizeBuffRule(rule, `${where}.buffs.${name}`);
    }
  }

  if (raw.talent_overrides !== undefined) {
    if (!isPlainObject(raw.talent_overrides)) {
      throw new Error(`${where}.talent_overrides 必须是对象`);
    }
    for (const [rawName, rule] of Object.entries(raw.talent_overrides)) {
      const name = rawName.trim();
      if (!name) throw new Error(`${where}.talent_overrides 存在空奇穴名`);
      out.talent_overrides[name] = normalizeTalentOverride(
        rule,
        `${where}.talent_overrides.${name}`
      );
    }
  }

  return out;
}

function looksLikeClassRule(value) {
  return (
    isPlainObject(value) &&
    (Object.prototype.hasOwnProperty.call(value, "skills") ||
      Object.prototype.hasOwnProperty.call(value, "buffs") ||
      Object.prototype.hasOwnProperty.call(value, "talent_overrides"))
  );
}

function namedClassEntry(item, sourceFile) {
  if (!isPlainObject(item)) {
    throw new Error(`${sourceFile}: classes 数组项必须是对象`);
  }
  const name =
    (typeof item.name === "string" && item.name.trim()) ||
    (typeof item.class === "string" && item.class.trim()) ||
    (typeof item.class_name === "string" && item.class_name.trim()) ||
    (typeof item.className === "string" && item.className.trim()) ||
    "";
  if (!name) {
    throw new Error(`${sourceFile}: classes 数组项缺少 name / class 字段`);
  }
  const {
    name: _name,
    class: _class,
    class_name: _className,
    className: _classNameCamel,
    ...rule
  } = item;
  return [name.trim(), rule];
}

// 兼容多种分片写法：
//   { version, classes: {...}, universal_defense_buffs? }
//   { "藏剑": {...}, ... }
//   [{ name: "藏剑", skills: {...}, buffs: {...} }, ...]
//   { class: "藏剑", skills: {...}, buffs: {...} }
function extractBatch(data, sourceFile) {
  const classes = [];
  const universal = [];

  function addUniversal(value) {
    if (value === undefined || value === null) return;
    if (!isPlainObject(value)) {
      throw new Error(`${sourceFile}: universal_defense_buffs 必须是对象`);
    }
    for (const [rawName, rule] of Object.entries(value)) {
      const name = rawName.trim();
      if (!name) throw new Error(`${sourceFile}: universal_defense_buffs 存在空 Buff 名`);
      universal.push([name, rule]);
    }
  }

  function addClassMap(value) {
    if (!isPlainObject(value)) {
      throw new Error(`${sourceFile}: classes 必须是对象或数组`);
    }
    for (const [rawName, rule] of Object.entries(value)) {
      const name = rawName.trim();
      if (!name) throw new Error(`${sourceFile}: classes 存在空心法名`);
      classes.push([name, rule]);
    }
  }

  if (Array.isArray(data)) {
    for (const item of data) classes.push(namedClassEntry(item, sourceFile));
    return { classes, universal };
  }
  if (!isPlainObject(data)) {
    throw new Error(`${sourceFile}: 分片顶层必须是 JSON 对象或数组`);
  }

  if (data.classes !== undefined) {
    if (Array.isArray(data.classes)) {
      for (const item of data.classes) classes.push(namedClassEntry(item, sourceFile));
    } else {
      addClassMap(data.classes);
    }
    addUniversal(data.universal_defense_buffs ?? data.universalDefenseBuffs);
    return { classes, universal };
  }

  if (looksLikeClassRule(data)) {
    const name =
      (typeof data.class === "string" && data.class.trim()) ||
      (typeof data.class_name === "string" && data.class_name.trim()) ||
      (typeof data.className === "string" && data.className.trim()) ||
      (typeof data.name === "string" && data.name.trim()) ||
      "";
    if (!name) {
      throw new Error(`${sourceFile}: 单心法分片缺少 name / class 字段`);
    }
    const {
      name: _name,
      class: _class,
      class_name: _className,
      className: _classNameCamel,
      ...rule
    } = data;
    classes.push([name.trim(), rule]);
    return { classes, universal };
  }

  addUniversal(data.universal_defense_buffs ?? data.universalDefenseBuffs);
  for (const [rawName, rule] of Object.entries(data)) {
    if (
      rawName === "version" ||
      rawName === "universal_defense_buffs" ||
      rawName === "universalDefenseBuffs"
    ) {
      continue;
    }
    const name = rawName.trim();
    if (!name) throw new Error(`${sourceFile}: 存在空心法名`);
    classes.push([name, rule]);
  }
  return { classes, universal };
}

function createUniversalIconResolver({ dataDir, skillsDir }) {
  const quickref = readJsonFile(join(dataDir, "quickref.json"), "quickref.json");
  const skillInfo = readJsonFile(join(dataDir, "skill-info.json"), "skill-info.json");
  const iconExists = (icon) =>
    typeof icon === "string" &&
    Boolean(icon) &&
    !icon.includes("/") &&
    existsSync(join(skillsDir, icon));

  const quickrefIcons = new Map();
  if (isPlainObject(quickref)) {
    for (const ref of Object.values(quickref)) {
      if (!isPlainObject(ref) || !Array.isArray(ref.skills)) continue;
      for (const skill of ref.skills) {
        if (!isPlainObject(skill)) continue;
        const name = typeof skill.name === "string" ? skill.name.trim() : "";
        const icon =
          typeof skill.icon === "string" ? normalizeIconPath(skill.icon) : "";
        if (!name || !icon || icon.includes("/")) continue;
        const existing = quickrefIcons.get(name);
        if (!existing || (!iconExists(existing) && iconExists(icon))) {
          quickrefIcons.set(name, icon);
        }
      }
    }
  }

  const skillInfoSkills = isPlainObject(skillInfo?.skills) ? skillInfo.skills : {};

  return function resolveUniversalIcon(name, fallbackIcon) {
    const candidates = [];
    const add = (icon) => {
      if (typeof icon === "string" && icon && !candidates.includes(icon)) {
        candidates.push(icon);
      }
    };

    // 1. quickref 中同名技能图标（含「舍身 / 舍身诀」这类常见后缀差异）
    const aliases = [name];
    if (name.endsWith("诀")) aliases.push(name.slice(0, -1));
    else aliases.push(`${name}诀`);
    for (const alias of aliases) add(quickrefIcons.get(alias));

    // 2. skill-info 官方描述中提及该 Buff 的技能，再取 quickref 对应图标
    const mentioned = [];
    for (const [skillName, info] of Object.entries(skillInfoSkills)) {
      const desc = typeof info?.desc === "string" ? info.desc : "";
      if (skillName === name || desc.includes(name)) {
        const icon = quickrefIcons.get(skillName);
        if (icon) mentioned.push({ icon, exact: skillName === name });
      }
    }
    mentioned.sort((a, b) => Number(b.exact) - Number(a.exact));
    for (const item of mentioned) add(item.icon);

    // 3. 内置已知图标 ID 回退
    add(fallbackIcon);

    return candidates.find(iconExists) ?? candidates[0] ?? null;
  };
}

function normalizeUniversalBuffInput(name, raw, resolver, sourceFile) {
  const where = `${sourceFile} / universal_defense_buffs.${name}`;
  if (!isPlainObject(raw)) {
    throw new Error(`${where}: buff 规则必须是对象`);
  }
  const spec = UNIVERSAL_DEFENSE_SPECS.find((item) => item.name === name);
  const prepared = { ...raw };
  if (prepared.icon === undefined || prepared.icon === null || prepared.icon === "") {
    const icon = resolver(name, spec?.icon);
    if (!icon) {
      throw new Error(`${where}: 缺少 icon，且无法从 quickref.json / skill-info.json / public/skills 自动解析`);
    }
    prepared.icon = icon;
  }
  if (prepared.tags === undefined && spec) prepared.tags = spec.tags;
  return normalizeBuffRule(prepared, where);
}

function mergeRuleMap(target, incoming, label, sourceFile, warnings) {
  for (const [key, value] of Object.entries(incoming)) {
    if (Object.prototype.hasOwnProperty.call(target, key)) {
      if (JSON.stringify(target[key]) === JSON.stringify(value)) continue;
      warnings.push(`重复定义 ${label}.${key}（${sourceFile} 覆盖前值）`);
    }
    target[key] = value;
  }
}

function buildWhitelist(rules, warnings) {
  const byName = new Map();

  function add(name, buff, universal, className) {
    let entry = byName.get(name);
    if (!entry) {
      entry = {
        name,
        icon: buff.icon,
        tags: new Set(),
        universal: false,
        classes: new Set(),
      };
      byName.set(name, entry);
    } else if (entry.icon !== buff.icon) {
      warnings.push(
        `同名 Buff「${name}」存在不同图标：${entry.icon} vs ${buff.icon}（白名单保留 ${entry.icon}）`
      );
    }
    for (const tag of buff.tags) entry.tags.add(tag);
    if (universal) entry.universal = true;
    if (className) entry.classes.add(className);
  }

  for (const [name, buff] of Object.entries(rules.universal_defense_buffs)) {
    add(name, buff, true, null);
  }
  for (const [className, classRule] of Object.entries(rules.classes)) {
    for (const [name, buff] of Object.entries(classRule.buffs)) {
      add(name, buff, false, className);
    }
  }

  const names = [...byName.keys()].sort(compareStrings);
  const details = names.map((name) => {
    const entry = byName.get(name);
    return {
      name,
      icon: entry.icon,
      tags: VALID_TAGS.filter((tag) => entry.tags.has(tag)),
      universal: entry.universal,
      classes: [...entry.classes].sort(compareStrings),
    };
  });

  const byClass = {};
  for (const className of Object.keys(rules.classes).sort(compareStrings)) {
    byClass[className] = Object.keys(rules.classes[className].buffs).sort(
      compareStrings
    );
  }

  return {
    version: 1,
    description:
      "剑网3 JJC 关键气劲去重白名单，供玩家参考配置茗伊气劲监控；完整技能/奇穴规则见 data/buff-rules.json。",
    source: "data/buff-rules.json",
    totalBuffs: names.length,
    buffs: names,
    universal: Object.keys(rules.universal_defense_buffs).sort(compareStrings),
    byClass,
    details,
  };
}

function collectValidation(rules, skillsDir, warnings) {
  const missingIcons = [];
  const tagUsage = Object.fromEntries(VALID_TAGS.map((tag) => [tag, 0]));
  let classBuffRuleCount = 0;
  let skillCount = 0;
  let talentOverrideCount = 0;

  function checkBuff(scope, name, buff) {
    for (const tag of buff.tags) tagUsage[tag] += 1;
    if (!existsSync(join(skillsDir, buff.icon))) {
      missingIcons.push({ scope, name, icon: buff.icon });
    }
  }

  for (const [name, buff] of Object.entries(rules.universal_defense_buffs)) {
    checkBuff("通用外援", name, buff);
  }

  for (const [className, classRule] of Object.entries(rules.classes)) {
    for (const [name, buff] of Object.entries(classRule.buffs)) {
      classBuffRuleCount += 1;
      checkBuff(className, name, buff);
      if (buff.inferred_skill && !classRule.skills[buff.inferred_skill]) {
        warnings.push(
          `${className} / buffs.${name}.inferred_skill 引用了未定义的技能「${buff.inferred_skill}」`
        );
      }
    }
    for (const skillName of Object.keys(classRule.skills)) {
      skillCount += 1;
      const skill = classRule.skills[skillName];
      for (const trigger of skill.trigger_buffs) {
        if (
          !classRule.buffs[trigger] &&
          !rules.universal_defense_buffs[trigger]
        ) {
          warnings.push(
            `${className} / skills.${skillName}.trigger_buffs 引用了未定义的 Buff「${trigger}」`
          );
        }
      }
    }
    for (const [talentName, override] of Object.entries(classRule.talent_overrides)) {
      talentOverrideCount += 1;
      if (!classRule.skills[override.skill]) {
        warnings.push(
          `${className} / talent_overrides.${talentName}.skill 引用了未定义的技能「${override.skill}」`
        );
      }
    }
  }

  return {
    missingIcons,
    classBuffRuleCount,
    skillCount,
    talentOverrideCount,
    tagUsage,
  };
}

function printSummary({
  partNames,
  rules,
  stats,
  whitelist,
  outPath,
  whitelistOutPath,
  warnings,
  strict,
}) {
  const classCount = Object.keys(rules.classes).length;
  const universalCount = Object.keys(rules.universal_defense_buffs).length;
  const totalBuffRules = stats.classBuffRuleCount + universalCount;

  console.log("");
  console.log("================ 统计摘要 ================");
  console.log(`分片文件数:         ${partNames.length} (${partNames.join(", ")})`);
  console.log(`总心法数:           ${classCount}`);
  console.log(
    `总 Buff 数:         ${totalBuffRules}（心法规则 ${stats.classBuffRuleCount} + 通用外援 ${universalCount}；去重后 ${whitelist.totalBuffs} 个）`
  );
  console.log(`技能规则数:         ${stats.skillCount}`);
  console.log(`奇穴覆盖数:         ${stats.talentOverrideCount}`);
  console.log(
    `标签分布:           ${VALID_TAGS.map((tag) => `${tag}=${stats.tagUsage[tag]}`).join(", ")}`
  );
  console.log(`缺失图标:           ${stats.missingIcons.length} 条`);
  if (stats.missingIcons.length === 0) {
    console.log("缺失图标列表:       无");
  } else {
    console.log("缺失图标列表（public/skills/ 下不存在）:");
    for (const item of stats.missingIcons) {
      console.log(`  - [${item.scope}] ${item.name}: ${item.icon}`);
    }
  }
  if (warnings.length > 0) {
    console.log(`其他警告:           ${warnings.length} 条`);
    const limit = 20;
    for (const warning of warnings.slice(0, limit)) {
      console.log(`  ! ${warning}`);
    }
    if (warnings.length > limit) {
      console.log(`  ... 另有 ${warnings.length - limit} 条`);
    }
  }
  console.log(`规则输出:           ${outPath}`);
  console.log(`白名单输出:         ${whitelistOutPath}`);
  if (stats.missingIcons.length === 0) {
    console.log("校验结果:           通过");
  } else if (strict) {
    console.log("校验结果:           失败（--strict 模式下存在缺失图标）");
  } else {
    console.log("校验结果:           有缺失图标（文件已写出；加 --strict 可令其返回非零退出码）");
  }
}

function main() {
  const opts = parseArgs(process.argv.slice(2));
  if (opts.help) {
    printHelp();
    return;
  }

  if (!existsSync(opts.partsDir) || !statSync(opts.partsDir).isDirectory()) {
    throw new Error(`分片目录不存在: ${opts.partsDir}`);
  }
  if (!existsSync(opts.skillsDir) || !statSync(opts.skillsDir).isDirectory()) {
    throw new Error(`图标目录不存在: ${opts.skillsDir}`);
  }

  const partNames = readdirSync(opts.partsDir, { withFileTypes: true })
    .filter((entry) => entry.isFile() && /^batch-.*\.json$/i.test(entry.name))
    .map((entry) => entry.name)
    .sort(compareStrings);

  if (partNames.length === 0) {
    throw new Error(`未找到分片文件: ${join(opts.partsDir, "batch-*.json")}`);
  }

  const resolver = createUniversalIconResolver(opts);
  const classes = new Map();
  const batchUniversal = new Map();
  const warnings = [];

  for (const fileName of partNames) {
    const filePath = join(opts.partsDir, fileName);
    const data = readJsonFile(filePath, `分片 ${fileName}`);
    const extracted = extractBatch(data, fileName);

    for (const [className, rawClass] of extracted.classes) {
      const normalized = normalizeClassRule(rawClass, className, fileName);
      if (!classes.has(className)) {
        classes.set(className, { skills: {}, buffs: {}, talent_overrides: {} });
      }
      const target = classes.get(className);
      mergeRuleMap(
        target.skills,
        normalized.skills,
        `classes.${className}.skills`,
        fileName,
        warnings
      );
      mergeRuleMap(
        target.buffs,
        normalized.buffs,
        `classes.${className}.buffs`,
        fileName,
        warnings
      );
      mergeRuleMap(
        target.talent_overrides,
        normalized.talent_overrides,
        `classes.${className}.talent_overrides`,
        fileName,
        warnings
      );
    }

    for (const [buffName, rawBuff] of extracted.universal) {
      const normalized = normalizeUniversalBuffInput(
        buffName,
        rawBuff,
        resolver,
        fileName
      );
      if (
        batchUniversal.has(buffName) &&
        JSON.stringify(batchUniversal.get(buffName)) !== JSON.stringify(normalized)
      ) {
        warnings.push(
          `重复定义 universal_defense_buffs.${buffName}（${fileName} 覆盖前值）`
        );
      }
      batchUniversal.set(buffName, normalized);
    }
  }

  if (classes.size === 0) {
    throw new Error("分片中没有解析到任何心法（classes 为空）");
  }

  const universal = {};
  for (const spec of UNIVERSAL_DEFENSE_SPECS) {
    const icon = resolver(spec.name, spec.icon);
    if (!icon) {
      throw new Error(`无法解析通用外援 Buff「${spec.name}」的图标`);
    }
    universal[spec.name] = {
      icon,
      tags: normalizeTags(spec.tags, `通用外援.${spec.name}`),
    };
  }
  for (const [name, rule] of batchUniversal) {
    universal[name] = rule;
  }

  const classRules = {};
  for (const [className, rule] of classes) {
    classRules[className] = {
      skills: sortRecord(rule.skills),
      buffs: sortRecord(rule.buffs),
      talent_overrides: sortRecord(rule.talent_overrides),
    };
  }

  const rules = {
    version: 1,
    universal_defense_buffs: sortRecord(universal),
    classes: sortRecord(classRules),
  };

  const whitelist = buildWhitelist(rules, warnings);
  const stats = collectValidation(rules, opts.skillsDir, warnings);

  mkdirSync(dirname(opts.out), { recursive: true });
  mkdirSync(dirname(opts.whitelistOut), { recursive: true });
  writeFileSync(opts.out, `${JSON.stringify(rules, null, 2)}\n`, "utf8");
  writeFileSync(
    opts.whitelistOut,
    `${JSON.stringify(whitelist, null, 2)}\n`,
    "utf8"
  );

  printSummary({
    partNames,
    rules,
    stats,
    whitelist,
    outPath: opts.out,
    whitelistOutPath: opts.whitelistOut,
    warnings,
    strict: opts.strict,
  });

  if (opts.strict && stats.missingIcons.length > 0) {
    process.exitCode = 1;
  }
}

try {
  main();
} catch (error) {
  console.error(`[merge-buff-rules] 错误: ${error.message}`);
  process.exitCode = 1;
}
