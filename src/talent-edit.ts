// 奇穴手动校正的纯函数：不依赖 DOM / Tauri，node:test 可直接导入。

export const UNKNOWN_TALENT = "未知";

export type EditableTalentSlot = {
  name: string | null;
  manual?: boolean;
  score?: number;
  matched?: boolean;
};

// 手动输入/归属名单的安全字符集：中文/字母数字与少量分隔符，长度 <= 24。
// 名称会进入攻略卡文本，前后端必须用同一规则拒绝 HTML。
export function isValidTalentName(name: string): boolean {
  const value = (name ?? "").trim();
  if (!value || Array.from(value).length > 24) return false;
  return /^[一-鿿A-Za-z0-9·・\-_ ]+$/u.test(value);
}

export type TalentEntry = {
  name: string;
  description?: string;
  source?: string;
};

export type TalentSlotInfo = {
  slot: number;
  talents: TalentEntry[];
};

export type TalentClassInfo = {
  slots: TalentSlotInfo[];
};

export type TalentInfoLike = {
  classes: Record<string, TalentClassInfo>;
};

// 只替换指定槽位，返回新数组；空白输入视为未识别（null），并标记手动设置。
// 越界索引原样返回浅拷贝，陈旧事件/异常槽号不需要调用方额外判界。
export function replaceSlotName<T extends EditableTalentSlot>(
  slots: readonly T[],
  index: number,
  name: string
): T[] {
  if (!Number.isInteger(index) || index < 0 || index >= slots.length) {
    return slots.slice();
  }
  const value = (name ?? "").trim();
  if (value && !isValidTalentName(value)) return slots.slice();
  const next = slots.slice();
  // 手动值不再对应原图标的识别分数：清掉 matched/score，避免显示旧置信度。
  next[index] = {
    ...next[index],
    name: value || null,
    manual: true,
    score: 0,
    matched: false,
  } as T;
  return next;
}

// 归属时只提交真正认出的奇穴：去首尾空白，丢掉空值/未知，保留槽位顺序。
// 不做去重——同名重复槽位仍按实际填写数提交，空位数由后端按 9 - 长度计算。
export function knownTalentNames(
  slots: readonly { name?: string | null }[]
): string[] {
  const names: string[] = [];
  for (const slot of slots) {
    const name = typeof slot?.name === "string" ? slot.name.trim() : "";
    if (name && name !== UNKNOWN_TALENT && isValidTalentName(name)) names.push(name);
  }
  return names;
}

// 按识别名在目录各心法中的命中数推断归属：命中最多者胜出；同票取目录顺序
// 靠前的心法（JSON 键顺序稳定）；一个都命中不了时返回 null，由调用方退回
// 本局敌方阵容。重复识别名按一次计，避免单个误识别刷票。
export function inferTalentClass(
  names: readonly string[],
  info: TalentInfoLike | null | undefined
): string | null {
  const classes = info && typeof info === "object" ? info.classes : undefined;
  if (!classes || typeof classes !== "object") return null;

  const recognized = new Set(
    names.map((name) => name.trim()).filter((name) => name && name !== UNKNOWN_TALENT)
  );
  if (recognized.size === 0) return null;

  let best: string | null = null;
  let bestCount = 0;
  for (const [className, rawClass] of Object.entries(classes)) {
    if (!rawClass || typeof rawClass !== "object" || !Array.isArray(rawClass.slots)) continue;
    const catalogNames = new Set<string>();
    for (const slot of rawClass.slots) {
      if (!slot || !Array.isArray(slot.talents)) continue;
      for (const talent of slot.talents) {
        const name = typeof talent?.name === "string" ? talent.name.trim() : "";
        if (name) catalogNames.add(name);
      }
    }
    let count = 0;
    for (const name of recognized) {
      if (catalogNames.has(name)) count++;
    }
    if (count > bestCount) {
      best = className;
      bestCount = count;
    }
  }
  return bestCount > 0 ? best : null;
}

// 目录中某心法某槽的候选奇穴；槽号从 1 开始，优先按 slot 字段匹配。
// 心法不在目录、槽位缺失或没有候选时返回空数组，调用方据此显示手动输入。
export function talentAlternatives(
  info: TalentInfoLike | null | undefined,
  className: string | null | undefined,
  slotIndex: number
): TalentEntry[] {
  if (!className) return [];
  const classes = info && typeof info === "object" ? info.classes : undefined;
  const rawClass = classes && className ? classes[className] : undefined;
  if (!rawClass || !Array.isArray(rawClass.slots)) return [];
  const slot =
    rawClass.slots.find((item) => item && item.slot === slotIndex + 1) ??
    rawClass.slots[slotIndex];
  if (!slot || !Array.isArray(slot.talents)) return [];
  return slot.talents.filter(
    (talent) => talent && typeof talent.name === "string" && talent.name.trim().length > 0
  );
}
