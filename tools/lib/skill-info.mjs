import { cleanOfficialDesc } from "./skill-text.mjs";

// 官方技能表里同一名字可能有多行（不同等级、测试行、旧版行）。
// 只接受有真实描述和非默认图标的行。
function usableRows(rows) {
  return rows.filter((row) => {
    const desc = (row.Desc ?? "").trim();
    const icon = (row.IconID ?? "").trim();
    return (
      desc.length > 0 &&
      !desc.includes("测试技能") &&
      icon.length > 0 &&
      icon !== "0" &&
      icon !== "13"
    );
  });
}

function rowScore(a, b) {
  const aSimple = (a.SimpleDesc ?? "").trim() ? 1 : 0;
  const bSimple = (b.SimpleDesc ?? "").trim() ? 1 : 0;
  if (aSimple !== bSimple) return bSimple - aSimple;

  const aDesc = (a.Desc ?? "").length;
  const bDesc = (b.Desc ?? "").length;
  if (aDesc !== bDesc) return bDesc - aDesc;

  return Number(a.Level ?? 0) - Number(b.Level ?? 0);
}

export function pickSkillRow(rows, entry) {
  const name = (entry?.name ?? "").trim();
  const iconId = (entry?.iconId ?? "").trim();
  const candidates = usableRows(rows);

  // 图标和名字都对上：同名同图标，最可靠。
  if (iconId) {
    const exact = candidates
      .filter((row) => String(row.IconID) === iconId && String(row.Name) === name)
      .sort(rowScore);
    if (exact.length > 0) return exact[0];
  }

  // 图标改版（例如官方换了图标 ID）时，按名字兜底。
  if (name) {
    const byName = candidates
      .filter((row) => String(row.Name) === name)
      .sort(rowScore);
    if (byName.length > 0) return byName[0];
  }

  // 名字有小改动但图标没变时，再按图标兜底。
  if (iconId) {
    const byIcon = candidates
      .filter((row) => String(row.IconID) === iconId)
      .sort(rowScore);
    if (byIcon.length > 0) return byIcon[0];
  }

  return null;
}

function iconIdFromPath(icon) {
  const match = /\/(\d+)\.png(?:\?.*)?$/.exec(icon ?? "");
  return match ? match[1] : "";
}

export function buildSkillInfo(entries, rows, buffLookup) {
  const info = {};

  for (const entry of entries) {
    const name = (entry?.name ?? "").trim();
    if (!name) continue;

    const iconId = iconIdFromPath(entry.icon);
    const row = pickSkillRow(rows, { name, iconId });
    if (!row) continue;

    const desc = cleanOfficialDesc(row.Desc, buffLookup);
    if (!desc) continue;

    info[name] = { name, desc };
  }

  return info;
}
