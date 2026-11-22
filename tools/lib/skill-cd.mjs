import { pickSkillRow } from "./skill-info.mjs";

const UNKNOWN_CD = new Set(["CD?", "CD暂缺", "未知"]);

export function formatCdMs(cdMs) {
  if (!Number.isFinite(cdMs)) return "";
  if (cdMs <= 1500) return "无";

  const seconds = cdMs / 1000;
  return Number.isInteger(seconds) ? `${seconds}s` : `${seconds.toFixed(1)}s`;
}

export function isKnownCd(cd) {
  const value = (cd ?? "").trim();
  return value.length > 0 && !UNKNOWN_CD.has(value);
}

function iconIdFromPath(icon) {
  const match = /\/(\d+)\.png(?:\?.*)?$/.exec(icon ?? "");
  return match ? match[1] : "";
}

// 用官方调息数据补齐 quickref 里的空值/未知值：
// - 已有具体 CD 的条目不动（保留人工校对结果）；
// - 同名技能在别的职业里已有具体 CD 时直接复用；
// - 否则按官方 SkillID 查调息，0 和 GCD 级别写成“无”；
// - 仍查不到的留空，由前端显示 CD?。
function cdIconId(entry) {
  const match = /\/icon\/(\d+)\.png/.exec(entry?.icon ?? "");
  return match ? match[1] : "";
}

function indexCdByName(cdTable) {
  const byName = new Map();

  for (const entry of Object.values(cdTable)) {
    const name = (entry?.name ?? "").trim();
    if (!name) continue;
    if (!byName.has(name)) byName.set(name, []);
    byName.get(name).push(entry);
  }

  return byName;
}

function mostCommonCd(entries) {
  const counts = new Map();
  for (const entry of entries) {
    counts.set(entry.cdMs, (counts.get(entry.cdMs) ?? 0) + 1);
  }

  let best = entries[0];
  let bestCount = 0;
  for (const entry of entries) {
    const count = counts.get(entry.cdMs) ?? 0;
    if (count > bestCount) {
      best = entry;
      bestCount = count;
    }
  }
  return best;
}

function findCdEntry(cdTable, cdByName, name, iconId, skillId) {
  // 官方技能行和调息表都按 SkillID 时最可靠。
  if (cdTable[skillId]) return cdTable[skillId];

  const candidates = cdByName.get(name) ?? [];
  if (candidates.length === 0) return undefined;

  // 同名多版本时，优先选图标 ID 一致的那条。
  const byIcon = candidates.filter((entry) => cdIconId(entry) === iconId);
  if (byIcon.length > 0) return mostCommonCd(byIcon);

  // 图标对不上时取同名里出现次数最多的调息值，避免随机选到子技能版本。
  return mostCommonCd(candidates);
}

export function fillQuickrefCds(quickref, rows, cdTable) {
  const knownByName = new Map();

  for (const ref of Object.values(quickref)) {
    for (const skill of ref.skills ?? []) {
      const name = (skill.name ?? "").trim();
      if (name && isKnownCd(skill.cd) && !knownByName.has(name)) {
        knownByName.set(name, skill.cd.trim());
      }
    }
  }

  const cdByName = indexCdByName(cdTable);
  const filled = [];
  const unresolved = [];

  for (const ref of Object.values(quickref)) {
    for (const skill of ref.skills ?? []) {
      if (isKnownCd(skill.cd)) continue;

      const name = (skill.name ?? "").trim();
      const iconId = iconIdFromPath(skill.icon);
      const known = knownByName.get(name);
      if (known) {
        skill.cd = known;
        filled.push(name);
        continue;
      }

      const row = pickSkillRow(rows, { name, iconId });
      const official = findCdEntry(
        cdTable,
        cdByName,
        name,
        iconId,
        row?.SkillID
      );
      const formatted = formatCdMs(official?.cdMs);

      if (formatted) {
        skill.cd = formatted;
        filled.push(name);
      } else {
        unresolved.push(name);
      }
    }
  }

  return { filled, unresolved };
}
