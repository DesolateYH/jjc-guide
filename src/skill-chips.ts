export type SkillLike = {
  name: string;
  cd?: string;
  text?: string;
};

export type SkillInfo = {
  name?: string;
  desc?: string;
};

const UNKNOWN_CD = new Set(["CD?", "CD暂缺", "未知"]);

function occurrencesOf(text: string, name: string): number[] {
  const positions: number[] = [];
  let index = text.indexOf(name);
  while (index >= 0) {
    positions.push(index);
    index = text.indexOf(name, index + 1);
  }
  return positions;
}

// 快速应对每行的技能图标只跟这一行文字有关：按技能名在文字里出现的
// 先后顺序返回，同一技能只保留一次。单字技能（如“羽”）如果只出现在
// “青霄飞羽”这类更长的技能名里，不算单独提到。
export function selectLineSkills<T extends SkillLike>(skills: T[], text: string): T[] {
  if (!text) return [];

  const seen = new Set<string>();
  const candidates: { skill: T; name: string; positions: number[] }[] = [];

  for (const skill of skills) {
    const name = (skill.name ?? "").trim();
    if (!name || seen.has(name)) continue;
    seen.add(name);

    const positions = occurrencesOf(text, name);
    if (positions.length > 0) {
      candidates.push({ skill, name, positions });
    }
  }

  const matched: { skill: T; index: number }[] = [];
  for (const candidate of candidates) {
    const covered = (start: number, end: number): boolean =>
      candidates.some(
        (other) =>
          other.name.length > candidate.name.length &&
          other.positions.some(
            (otherStart) =>
              otherStart <= start && end <= otherStart + other.name.length
          )
      );

    const firstStandalone = candidate.positions.find(
      (start) => !covered(start, start + candidate.name.length)
    );
    if (firstStandalone !== undefined) {
      matched.push({ skill: candidate.skill, index: firstStandalone });
    }
  }

  matched.sort((a, b) => a.index - b.index);
  return matched.map((item) => item.skill);
}

export function skillDescription(skill: SkillLike, info?: SkillInfo): string {
  const official = (info?.desc ?? "").trim();
  if (official) return official;

  const fallback = (skill.text ?? "").trim();
  return fallback || "暂无描述";
}

export function displayCd(cd?: string): string {
  const value = (cd ?? "").trim();
  if (!value || UNKNOWN_CD.has(value)) return "CD?";
  return value;
}
