// 悬浮窗 UI：预设选择器（手动校正宿主）+ 攻略卡渲染。
// 数据来自本地可信的 kb-j3 内容，MVP 阶段用 innerHTML 拼接；外部链接加了
// rel="noopener noreferrer"。识别置信度来自后端 analysis-metrics 事件。
import quickrefData from "../data/quickref.json";
import skillInfoData from "../data/skill-info.json";
import {
  displayCd,
  selectLineSkills,
  skillDescription,
  type SkillInfo,
} from "./skill-chips";
import {
  inferTalentClass,
  isValidTalentName,
  knownTalentNames,
  talentAlternatives,
  type TalentEntry,
} from "./talent-edit";

// 与 data/combos.json 的 key 一致。
const OWN_COMBOS = ["策藏", "冰蓬", "策蓬"];

const UNKNOWN = "未知";

const CLASS_ICONS_URL = "/icons/class-icons.json";
const UNKNOWN_ICON = "/icons/unknown.png";

type ConfidenceItem = { name: string; score: number | null };

type QuickSkill = {
  name: string;
  cd: string;
  icon: string | null;
  tags: string[];
  text: string;
};

type QuickRef = {
  name: string;
  role: string;
  catch: string;
  burst: string;
  defense: string;
  skills: QuickSkill[];
};

const QUICKREF = quickrefData as Record<string, QuickRef>;

type SkillInfoFile = {
  generatedAt?: string;
  source?: string[];
  skills?: Record<string, SkillInfo>;
};

const SKILL_INFO = (skillInfoData as SkillInfoFile).skills ?? {};

// 最近一次 NapCat 配置保存；推按钮先等它落盘再发送，避免读到旧配置。
export let pendingNapcatSave: Promise<void> = Promise.resolve();

function shortText(text: string, max = 62): string {
  const first = (text ?? "").split(/[；。]/)[0].trim();
  return first.length > max ? first.slice(0, max - 1) + "…" : first;
}

// 要点正文残留的 markdown（**强调**、`代码`、[链接](url)）在悬浮窗是字面量；
// 本地 KB 数据，仅做展示层清理，不改抽取口径。
function cleanPointText(text: string): string {
  return text
    .replace(/\[([^\]]*)\]\([^)]*\)/g, "$1")
    .replace(/\*\*/g, "")
    .replace(/`/g, "");
}

function skillChips(
  ref: QuickRef,
  tag: "catch" | "burst" | "defense",
  lineText: string
): string {
  // 只显示这一行文字里真正提到的技能；图标顺序跟文字里第一次出现的顺序一致。
  const skills = selectLineSkills(ref.skills, lineText).filter(
    (s): s is QuickSkill & { icon: string } => Boolean(s.icon)
  );
  if (skills.length === 0) return "";

  return `<span class="skill-chips">${skills
    .map((s) => {
      const cd = displayCd(s.cd);
      return `<span class="skill-chip tag-${tag}" tabindex="0" data-skill-name="${escapeHtml(
        s.name
      )}" data-skill-cd="${escapeHtml(s.cd ?? "")}" data-skill-icon="${escapeHtml(
        s.icon
      )}" data-skill-text="${escapeHtml(
        s.text ?? ""
      )}"><img src="${escapeHtml(s.icon)}" alt="${escapeHtml(
        s.name
      )}" loading="lazy" />${
        cd ? `<span class="skill-cd">${escapeHtml(cd)}</span>` : ""
      }</span>`;
    })
    .join("")}</span>`;
}

let skillTooltip: HTMLDivElement | null = null;

function ensureSkillTooltip(): HTMLDivElement {
  if (skillTooltip) return skillTooltip;
  const el = document.createElement("div");
  el.className = "skill-tooltip";
  el.hidden = true;
  document.body.appendChild(el);
  skillTooltip = el;
  return el;
}

function hideSkillTooltip(): void {
  if (skillTooltip) skillTooltip.hidden = true;
}

// 技能/奇穴提示共用的定位：优先放左侧，放不下再翻到右侧，纵向夹在窗口内。
function placeTooltip(el: HTMLElement, anchor: HTMLElement): void {
  const rect = anchor.getBoundingClientRect();
  const tw = el.offsetWidth;
  const th = el.offsetHeight;
  let left = rect.left - tw - 8;
  if (left < 4) left = Math.min(window.innerWidth - tw - 4, rect.right + 8);
  const top = Math.min(window.innerHeight - th - 4, Math.max(4, rect.top - 4));
  el.style.left = `${Math.max(4, left)}px`;
  el.style.top = `${top}px`;
}

function showSkillTooltip(chip: HTMLElement): void {
  const name = chip.dataset.skillName || "";
  const cd = displayCd(chip.dataset.skillCd);
  const icon = chip.dataset.skillIcon || "";
  const fallback = chip.dataset.skillText || "";
  const desc = skillDescription(
    { name, cd, text: fallback },
    SKILL_INFO[name]
  );
  const el = ensureSkillTooltip();
  el.innerHTML = `<div class="skill-tooltip-icon"><img src="${escapeHtml(
    icon
  )}" alt="${escapeHtml(name)}" /></div><div class="skill-tooltip-body"><div class="skill-tooltip-name">${escapeHtml(
    name
  )}${
    cd ? `<span>${escapeHtml(cd)}</span>` : ""
  }</div><div class="skill-tooltip-text">${escapeHtml(desc)}</div></div>`;
  el.hidden = false;
  placeTooltip(el, chip);
}

function bindSkillTooltips(root: HTMLElement): void {
  root.querySelectorAll<HTMLElement>(".skill-chip").forEach((chip) => {
    chip.addEventListener("mouseenter", () => showSkillTooltip(chip));
    chip.addEventListener("focus", () => showSkillTooltip(chip));
    chip.addEventListener("mouseleave", hideSkillTooltip);
    chip.addEventListener("blur", hideSkillTooltip);
  });
}

function quickRefCard(name: string): string {
  const ref = QUICKREF[name];
  if (!ref) {
    return `<div class="qr qr-empty"><div class="qr-empty-text">${escapeHtml(
      name
    )}：暂无简表，展开完整攻略查看。</div></div>`;
  }
  const line = (label: string, text: string, tag: "catch" | "burst" | "defense") =>
    `<div class="qr-line"><span class="qr-label qr-${tag}">${label}</span><div class="qr-main"><span class="qr-text">${escapeHtml(
      shortText(text, 66)
    )}</span>${skillChips(ref, tag, text)}</div></div>`;
  return `<div class="qr">
    <div class="qr-head"><span class="qr-name">${escapeHtml(name)}</span><span class="qr-role">${escapeHtml(
    ref.role
  )}</span></div>
    ${line("抓点", ref.catch, "catch")}
    ${line("爆发", ref.burst, "burst")}
    ${line("减伤", ref.defense, "defense")}
  </div>`;
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null;
}

// 心法图标清单只在模块加载时请求一次；失败时整块面板退化为纯文字，不影响卡片。
const classIcons = new Map<string, string>();
let iconsAvailable = false;
let iconsLoaded: Promise<void> = Promise.resolve();

async function loadClassIcons(): Promise<void> {
  try {
    const res = await fetch(CLASS_ICONS_URL);
    if (!res.ok) return;
    const data: unknown = await res.json();
    if (!isRecord(data) || Array.isArray(data)) return;
    for (const [name, path] of Object.entries(data)) {
      if (typeof path === "string" && path.trim().length > 0) {
        classIcons.set(name, path.trim());
      }
    }
    iconsAvailable = true;
  } catch {
    // public/icons 缺失或 JSON 损坏：保留空 Map，卡片只用文字。
  }
}

iconsLoaded = loadClassIcons();

// 图标比首张卡片晚到时，调用方可以等这个 Promise 再补一次渲染。
export function whenClassIconsReady(): Promise<void> {
  return iconsLoaded;
}

// 清单请求失败时返回 null（只显示文字）；已加载但缺少某个心法时用占位图。
function iconFor(name: string): { src: string; known: boolean } | null {
  if (!iconsAvailable) return null;
  const mapped = name === UNKNOWN ? undefined : classIcons.get(name);
  return mapped ? { src: mapped, known: true } : { src: UNKNOWN_ICON, known: false };
}

const HTML_ESCAPES: Record<string, string> = {
  "&": "&amp;",
  "<": "&lt;",
  ">": "&gt;",
  '"': "&quot;",
  "'": "&#39;",
};

function escapeHtml(value: string): string {
  return value.replace(/[&<>"']/g, (ch) => HTML_ESCAPES[ch] ?? ch);
}

// 0 / 非法值表示这一槽没有有效分数，显示「未知」，不要伪造成 0%。
function readScore(value: unknown): number | null {
  return typeof value === "number" && Number.isFinite(value) && value > 0 ? value : null;
}

function confidenceItems(metrics: unknown): ConfidenceItem[] {
  if (!isRecord(metrics)) return [];

  const enemies = Array.isArray(metrics.enemies)
    ? metrics.enemies.map((n) => (typeof n === "string" ? n : "")).filter((n) => n.length > 0)
    : [];
  const slots = Array.isArray(metrics.slots) ? metrics.slots : [];

  // 新契约：slots 与 enemies 逐槽对应；优先按 name 匹配，找不到再按索引。
  if (slots.length > 0) {
    const names =
      enemies.length > 0
        ? enemies
        : slots
            .map((raw) => (isRecord(raw) && typeof raw.name === "string" ? raw.name : ""))
            .filter((name) => name.length > 0);
    const items = names.map((name, i) => {
      // 槽位数与敌人数一致时优先按索引，避免重复心法（或两个“未知”）都拿到同一槽分数。
      const byName = slots.find((raw) => isRecord(raw) && raw.name === name);
      const raw = slots.length === names.length ? slots[i] : byName ?? slots[i];
      if (!isRecord(raw) || raw.matched === false) return { name, score: null };
      return { name, score: readScore(raw.score) };
    });
    if (items.length > 0) return items;
  }

  // 兼容只有 confidences 的契约（与 enemies 同索引）。
  const confidences = Array.isArray(metrics.confidences) ? metrics.confidences : [];
  if (enemies.length > 0 && confidences.length > 0) {
    return enemies.map((name, i) => ({ name, score: readScore(confidences[i]) }));
  }

  // 旧契约：单个 confidence，仅在只有一个敌人时才能安全配对。
  if (enemies.length === 1 && typeof metrics.confidence === "number") {
    return [{ name: enemies[0], score: readScore(metrics.confidence) }];
  }

  return [];
}

function enemyChips(card: any, metrics: unknown): ConfidenceItem[] {
  const rawEnemies = Array.isArray(card?.enemies) ? card.enemies : [];
  // metrics 的 slots / confidences 与 analysis-result 的 enemies 逐槽对应，按索引取分数。
  const items = confidenceItems(metrics);
  return [0, 1, 2].map((i) => {
    const value = rawEnemies[i];
    const name = typeof value === "string" && value.trim().length > 0 ? value : UNKNOWN;
    return { name, score: items[i]?.score ?? null };
  });
}

function teamPanel(card: any, metrics: unknown): string {
  const skipped =
    isRecord(metrics) && metrics.recognition_skipped === true
      ? `<div class="team-note">当前分辨率未配置槽位，已跳过识别；请先标定敌方队伍面板。</div>`
      : "";
  const chips = enemyChips(card, metrics)
    .map(({ name, score }) => {
      const pct = score === null ? UNKNOWN : `${Math.round(Math.min(score, 1) * 100)}%`;
      const state = score === null ? "unknown" : score < 0.75 ? "low" : "ok";
      const icon = iconFor(name);
      const img = icon
        ? `<div class="team-icon-frame"><img class="team-icon${
            icon.known ? "" : " is-unknown"
          }" src="${escapeHtml(icon.src)}" alt="${escapeHtml(
            `${name}心法图标`
          )}" width="36" height="36" draggable="false" /></div>`
        : "";
      return `<div class="team-slot ${state}" role="listitem" aria-label="${escapeHtml(
        `${name}，置信度${pct}`
      )}">${img}<span class="team-name">${escapeHtml(
        name
      )}</span><span class="team-conf">${pct}</span></div>`;
    })
    .join("");
  return `<div class="team" role="list" aria-label="敌方队伍">${chips}</div>${skipped}`;
}

// 捕获按键组合为 "Ctrl+Shift+G" 风格；至少需要一个 Ctrl/Alt/Shift 修饰键。
// 不支持 Meta：Windows 下 Win 组合常被系统占用，且 global-hotkey 别名不确定。
function comboFromEvent(e: KeyboardEvent): string | null {
  const parts: string[] = [];
  if (e.ctrlKey) parts.push("Ctrl");
  if (e.altKey) parts.push("Alt");
  if (e.shiftKey) parts.push("Shift");
  const key =
    e.key.length === 1
      ? e.key.toUpperCase()
      : /^F\d{1,2}$/.test(e.key)
        ? e.key
        : null;
  if (!key || parts.length === 0) return null;
  return [...parts, key].join("+");
}

export function renderPicker(
  root: HTMLElement,
  cfg: any,
  all: string[],
  onChange: (own: string, enemies: string[]) => void | Promise<void>,
  onHotkey: (
    field: "hotkey" | "talent_hotkey" | "push_hotkey",
    value: string
  ) => Promise<void>,
  onNapcat: (patch: {
    url?: string;
    token?: string;
    group_id?: number;
    enabled?: boolean;
  }) => Promise<void>
): void {
  const ownValue: string =
    typeof cfg?.own_combo === "string" && OWN_COMBOS.includes(cfg.own_combo) ? cfg.own_combo : "";
  const ownOpts = [
    `<option value=""${ownValue ? "" : " selected"}>请选择</option>`,
    ...OWN_COMBOS.map(
      (c) => `<option value="${c}"${c === ownValue ? " selected" : ""}>${c}</option>`
    ),
  ].join("");
  const slots = [0, 1, 2]
    .map(
      (i) =>
        `<select class="enemy-slot" data-i="${i}" aria-label="敌方心法 ${
          i + 1
        }"><option value="">未知</option>${all
          .map((x) => `<option value="${x}">${x}</option>`)
          .join("")}</select>`
    )
    .join("");

  const bar = document.createElement("div");
  bar.className = "picker";
  bar.innerHTML = `<div class="row"><label for="own">己方</label><select id="own">${ownOpts}</select></div>
    <div class="row"><label>敌方心法</label><div class="slots">${slots}</div></div>
    <div class="row"><label>阵容热键</label><input class="hotkey-input" data-field="hotkey" readonly value="${escapeHtml(cfg?.hotkey ?? "Ctrl+Shift+G")}" /></div>
    <div class="row"><label>奇穴热键</label><input class="hotkey-input" data-field="talent_hotkey" readonly value="${escapeHtml(cfg?.talent_hotkey ?? "Ctrl+Shift+T")}" /></div>
    <div class="settings-divider">NapCat 推送</div>
    <div class="row"><label for="napcat-url">API 地址</label><input id="napcat-url" class="napcat-input" type="text" /></div>
    <div class="row"><label for="napcat-token">Token</label><input id="napcat-token" class="napcat-input" type="password" /></div>
    <div class="row"><label for="napcat-group">群号</label><input id="napcat-group" class="napcat-input" type="text" inputmode="numeric" /></div>
    <div class="row"><label>推送热键</label><input class="hotkey-input" data-field="push_hotkey" readonly value="${escapeHtml(cfg?.napcat?.push_hotkey ?? "Ctrl+Shift+H")}" /></div>
    <div class="row"><label for="napcat-enabled">启用推送</label><input id="napcat-enabled" class="napcat-check" type="checkbox" /></div>
    <div class="picker-note">阵容类型由三个心法自动推断。点击热键框后按下新组合键（至少一个修饰键），注册失败会回滚。</div>
    <div class="picker-foot"><span id="picker-hint" class="hint" role="status" aria-live="polite" hidden></span><span class="auto-apply">选择后自动生效</span></div>`;
  root.appendChild(bar);

  const hint = bar.querySelector<HTMLSpanElement>("#picker-hint")!;
  const clearHint = (): void => {
    hint.textContent = "";
    hint.hidden = true;
  };
  const showHint = (message: string): void => {
    hint.textContent = message;
    hint.hidden = false;
  };

  // NapCat 推送配置预填
  const n = cfg?.napcat ?? {};
  const urlInput = bar.querySelector<HTMLInputElement>("#napcat-url")!;
  const tokenInput = bar.querySelector<HTMLInputElement>("#napcat-token")!;
  const groupInput = bar.querySelector<HTMLInputElement>("#napcat-group")!;
  const enabledInput = bar.querySelector<HTMLInputElement>("#napcat-enabled")!;
  urlInput.value = n.url ?? "";
  tokenInput.value = n.token ?? "";
  groupInput.value = n.group_id ? String(n.group_id) : "";
  enabledInput.checked = n.enabled !== false;

  // 变更即保存；失败经 hint 显示并保持输入框现值（下次保存可重试）。
  const saveNapcat = async (patch: Parameters<typeof onNapcat>[0]): Promise<void> => {
    pendingNapcatSave = (async () => {
      try {
        await onNapcat(patch);
        clearHint();
      } catch (e) {
        showHint("保存失败：" + String(e));
      }
    })();
    await pendingNapcatSave;
  };
  urlInput.addEventListener("change", () => void saveNapcat({ url: urlInput.value.trim() }));
  tokenInput.addEventListener("change", () => void saveNapcat({ token: tokenInput.value.trim() }));
  groupInput.addEventListener("change", (e) => {
    const v = groupInput.value.trim();
    if (!/^\d{1,20}$/.test(v)) {
      e.stopPropagation(); // 阻止冒泡到 bar 的 clearHint/applyNow，保住提示
      showHint("群号需为纯数字");
      return;
    }
    void saveNapcat({ group_id: Number(v) || 0 });
  });
  enabledInput.addEventListener("change", () => void saveNapcat({ enabled: enabledInput.checked }));

  let lastApplied = "";
  const applyNow = (): void => {
    const own = bar.querySelector<HTMLSelectElement>("#own")!.value;
    const enemies = [...bar.querySelectorAll<HTMLSelectElement>(".enemy-slot")]
      .map((s) => s.value)
      .filter(Boolean);

    if (!own) {
      showHint("请先选择己方组合");
      return;
    }
    if (enemies.length === 0) {
      return;
    }
    const key = `${own}|${enemies.join(",")}`;
    if (key === lastApplied) return;
    lastApplied = key;
    clearHint();
    void onChange(own, enemies);
  };

  // 不再需要“应用”按钮：己方组合或任意敌方心法变化后立即重算。
  bar.addEventListener("change", () => {
    clearHint();
    applyNow();
  });

  // 热键捕获：readonly 输入框只收组合键；成功才落显示，失败回滚并提示。
  // 同值也照常提交——后端 plan_hotkey_update 对「值未变但未注册」会重试，
  // 这正是 ⚠ 提示承诺的恢复动作，绝不能在前端早退挡掉。
  const MODIFIER_KEYS = new Set(["Control", "Shift", "Alt", "Meta"]);
  bar.querySelectorAll<HTMLInputElement>(".hotkey-input").forEach((input) => {
    input.addEventListener("keydown", (e) => {
      if (e.key === "Tab" || e.key === "Escape") return; // 放行焦点遍历/退出
      e.preventDefault();
      const field = input.dataset.field;
      if (field !== "hotkey" && field !== "talent_hotkey" && field !== "push_hotkey") return; // 未知名字段静默忽略
      const combo = comboFromEvent(e);
      if (!combo) {
        // 修饰键单独按下时静默（组合还没按完）；其余按键才提示，避免 aria-live 逐键朗读噪声。
        if (!MODIFIER_KEYS.has(e.key)) {
          showHint("请按至少一个修饰键（Ctrl/Alt/Shift）+ 字母/数字/F 键");
        }
        return;
      }
      const prev = input.value;
      void onHotkey(field, combo)
        .then(() => {
          input.value = combo;
          clearHint();
        })
        .catch((err) => {
          input.value = prev;
          showHint("热键保存失败：" + String(err));
        });
    });
  });
}

export type TalentSlot = {
  name: string | null;
  score: number;
  matched: boolean;
  // 手动校正过的槽位；后端扫描结果不带此字段。
  manual?: boolean;
};
export type TalentScan = { seq: number; slots: TalentSlot[]; assigned: string[] };
export type TalentMetrics = { seq: number; ms: number; slots: unknown[]; slot_profile: string };

// get_talent_assets 返回：icons 键为「心法/奇穴名」，值为内联 PNG data URL；
// info 是 data/talent-info.json 的原始结构；任一文件缺失时后端返回空表/空对象。
export type TalentInfoEntry = { name: string; description: string; source: string };
export type TalentInfoSlot = { slot: number; talents: TalentInfoEntry[] };
export type TalentInfoClass = { slots: TalentInfoSlot[] };
export type TalentInfo = {
  version: number;
  classes: Record<string, TalentInfoClass>;
};
export type TalentAssets = {
  icons: Record<string, string>;
  info: TalentInfo;
};

type TalentNameMeta = { icon: string | null; description: string; source: string };
type TalentChipInfo = TalentNameMeta & { name: string | null; manual: boolean };

// 同名奇穴可能出现在多个槽位/心法，统一取说明文件里的第一次出现；
// 图标按「心法/奇穴名」索引，说明缺失的奇穴仍可用图标清单补一条只有图标的记录。
function buildTalentNameIndex(assets: TalentAssets): Map<string, TalentNameMeta> {
  const index = new Map<string, TalentNameMeta>();
  const classes: unknown = assets.info?.classes;
  if (isRecord(classes)) {
    for (const [className, rawClass] of Object.entries(classes)) {
      if (!isRecord(rawClass) || !Array.isArray(rawClass.slots)) continue;
      for (const rawSlot of rawClass.slots) {
        if (!isRecord(rawSlot) || !Array.isArray(rawSlot.talents)) continue;
        for (const rawTalent of rawSlot.talents) {
          if (!isRecord(rawTalent) || typeof rawTalent.name !== "string") continue;
          const name = rawTalent.name.trim();
          if (!name || index.has(name)) continue;
          index.set(name, {
            icon: assets.icons?.[`${className}/${name}`] ?? null,
            description:
              typeof rawTalent.description === "string" ? rawTalent.description : "",
            source: typeof rawTalent.source === "string" ? rawTalent.source : "",
          });
        }
      }
    }
  }
  for (const [id, src] of Object.entries(assets.icons ?? {})) {
    const slash = id.indexOf("/");
    const name = slash >= 0 ? id.slice(slash + 1).trim() : "";
    if (name && !index.has(name)) {
      index.set(name, { icon: src, description: "", source: "" });
    }
  }
  return index;
}

// 图标与说明都为空时视为资产不可用，归属条退回纯文字，不显示一排空芯片。
function hasTalentAssets(assets: TalentAssets | null | undefined): assets is TalentAssets {
  if (!assets) return false;
  const classes: unknown = assets.info?.classes;
  return (
    Object.keys(assets.icons ?? {}).length > 0 ||
    (isRecord(classes) && Object.keys(classes).length > 0)
  );
}

let talentTooltip: HTMLDivElement | null = null;

function ensureTalentTooltip(): HTMLDivElement {
  if (talentTooltip) return talentTooltip;
  const el = document.createElement("div");
  el.className = "talent-tooltip";
  el.hidden = true;
  document.body.appendChild(el);
  talentTooltip = el;
  return el;
}

function hideTalentTooltipOnly(): void {
  if (talentTooltip) talentTooltip.hidden = true;
}

// 归属条被清空/重绘时调用：提示与校正浮层都不能滞留。
export function hideTalentTooltip(): void {
  hideTalentTooltipOnly();
  closeTalentEditor(false);
}

function talentSourceLabel(source: string): string {
  const value = source.trim();
  if (!value) return "";
  if (/^https?:\/\//i.test(value)) {
    try {
      return `来源：${new URL(value).hostname}`;
    } catch {
      return `来源：${value}`;
    }
  }
  return `来源：${value}`;
}

function showTalentTooltip(chip: HTMLElement, info: TalentChipInfo): void {
  // 校正浮层已锚定该芯片时不再叠一层悬浮提示。
  if (isTalentEditorOpenFor(Number(chip.dataset.slot))) return;
  const el = ensureTalentTooltip();
  if (!info.name) {
    // 未识别槽位只给一行短提示，不伪造描述。
    el.innerHTML = `<div class="talent-tooltip-body"><div class="talent-tooltip-name">未识别</div><div class="talent-tooltip-text">该槽位未识别，点击可重新选择。</div></div>`;
  } else {
    const icon = info.icon
      ? `<img src="${escapeHtml(info.icon)}" alt="${escapeHtml(info.name)}" />`
      : "?";
    const description = info.description.trim() || "暂无官方描述";
    const source = talentSourceLabel(info.source);
    const meta = [source, info.manual ? "手动校正" : ""].filter(Boolean).join(" · ");
    el.innerHTML = `<div class="talent-tooltip-icon${
      info.icon ? "" : " is-unknown"
    }">${icon}</div><div class="talent-tooltip-body"><div class="talent-tooltip-name">${escapeHtml(
      info.name
    )}</div><div class="talent-tooltip-text">${escapeHtml(
      description
    )}</div>${
      meta
        ? `<div class="talent-tooltip-source">${escapeHtml(meta)}</div>`
        : ""
    }</div>`;
  }
  el.hidden = false;
  placeTooltip(el, chip);
}

type TalentEditorPick = (name: string) => void;

let talentEditor: HTMLDivElement | null = null;
let talentEditorAnchor: HTMLElement | null = null;
let talentEditorSlot: number | null = null;
let talentEditorPick: TalentEditorPick | null = null;

function ensureTalentEditor(): HTMLDivElement {
  if (talentEditor) return talentEditor;
  const el = document.createElement("div");
  el.className = "talent-editor";
  el.hidden = true;
  el.setAttribute("role", "dialog");
  el.setAttribute("aria-label", "手动校正奇穴");
  document.body.appendChild(el);

  // 捕获阶段先于芯片 click：点外部立即收起；点同一芯片的切换留给 click。
  document.addEventListener(
    "pointerdown",
    (e) => {
      if (!talentEditor || talentEditor.hidden) return;
      const target = e.target as Node | null;
      if (
        target &&
        (talentEditor.contains(target) || talentEditorAnchor?.contains(target))
      ) {
        return;
      }
      closeTalentEditor(false);
    },
    true
  );
  document.addEventListener("keydown", (e) => {
    if (!talentEditor || talentEditor.hidden || e.key !== "Escape") return;
    e.stopPropagation();
    closeTalentEditor(true);
  });
  talentEditor = el;
  return el;
}

function closeTalentEditor(restoreFocus: boolean): void {
  if (!talentEditor || talentEditor.hidden) return;
  talentEditor.hidden = true;
  talentEditor.innerHTML = "";
  const anchor = talentEditorAnchor;
  talentEditorAnchor = null;
  talentEditorSlot = null;
  talentEditorPick = null;
  if (restoreFocus && anchor?.isConnected) {
    anchor.focus();
    hideTalentTooltipOnly(); // focus 事件会再弹悬浮提示，这里立即收起
  }
}

function isTalentEditorOpenFor(slotIndex: number): boolean {
  return Boolean(talentEditor && !talentEditor.hidden && talentEditorSlot === slotIndex);
}

// 优先放在芯片下方，放不下再翻到上方；横向夹在窗口内。
function placeTalentEditor(el: HTMLElement, anchor: HTMLElement): void {
  const rect = anchor.getBoundingClientRect();
  const width = el.offsetWidth;
  const height = el.offsetHeight;
  const left = Math.max(4, Math.min(rect.left, window.innerWidth - width - 4));
  let top = rect.bottom + 6;
  if (top + height > window.innerHeight - 4) {
    top = Math.max(4, rect.top - height - 6);
  }
  el.style.left = `${left}px`;
  el.style.top = `${top}px`;
}

function shortTalentDescription(text: string | undefined): string {
  const value = (text ?? "").trim();
  return value ? shortText(value, 46) : "暂无描述";
}

function openTalentEditor(
  anchor: HTMLElement,
  slotIndex: number,
  slot: TalentSlot | undefined,
  inferredClass: string | null,
  alternatives: TalentEntry[],
  onPick: TalentEditorPick
): void {
  hideTalentTooltipOnly();
  const el = ensureTalentEditor();
  const current = typeof slot?.name === "string" ? slot.name.trim() : "";
  const options = alternatives
    .map((talent) => {
      const name = talent.name.trim();
      const active = name === current;
      const source = talentSourceLabel(talent.source ?? "");
      return `<button type="button" class="talent-editor-option${
        active ? " is-current" : ""
      }" data-name="${escapeHtml(name)}"${
        active ? ' aria-current="true"' : ""
      }><span class="talent-editor-name">${escapeHtml(
        name
      )}</span><span class="talent-editor-desc">${escapeHtml(
        shortTalentDescription(talent.description)
      )}</span>${
        source
          ? `<span class="talent-editor-source">${escapeHtml(source)}</span>`
          : ""
      }</button>`;
    })
    .join("");
  el.innerHTML = `<div class="talent-editor-head"><span class="talent-editor-title">槽 ${
    slotIndex + 1
  } · 奇穴校正</span><span class="talent-editor-class">建议心法：${escapeHtml(
    inferredClass ?? "未知"
  )}</span></div>
    <div class="talent-editor-current">当前：${escapeHtml(current || "未识别")}${
      slot?.manual ? "（手动）" : ""
    }</div>
    ${
      options
        ? `<div class="talent-editor-options" role="group" aria-label="候选奇穴">${options}</div>`
        : `<div class="talent-editor-empty">目录暂无该槽候选，可手动输入。</div>`
    }
    <form class="talent-editor-manual"><input class="talent-editor-input" type="text" maxlength="24" placeholder="手动输入奇穴名" aria-label="手动输入奇穴名" /><button class="talent-editor-submit" type="submit">确定</button></form>
    <div class="talent-editor-error" role="alert" hidden></div>`;
  el.hidden = false;
  el.setAttribute("aria-label", `槽 ${slotIndex + 1} 奇穴校正`);
  talentEditorAnchor = anchor;
  talentEditorSlot = slotIndex;
  talentEditorPick = onPick;

  const pick = (name: string): void => {
    const value = name.trim();
    if (!value) return;
    if (!isValidTalentName(value)) {
      const error = el.querySelector<HTMLElement>(".talent-editor-error");
      if (error) {
        error.textContent = "奇穴名只能包含中文/字母/数字及 · - _，最多 24 字";
        error.hidden = false;
      }
      return;
    }
    const handler = talentEditorPick;
    closeTalentEditor(false);
    handler?.(value);
  };
  el.querySelectorAll<HTMLButtonElement>(".talent-editor-option").forEach((button) => {
    button.addEventListener("click", () => pick(button.dataset.name ?? ""));
  });
  const form = el.querySelector<HTMLFormElement>(".talent-editor-manual");
  const input = el.querySelector<HTMLInputElement>(".talent-editor-input");
  form?.addEventListener("submit", (event) => {
    event.preventDefault();
    pick(input?.value ?? "");
  });

  placeTalentEditor(el, anchor);
  const activeOption =
    el.querySelector<HTMLButtonElement>(".talent-editor-option.is-current") ??
    el.querySelector<HTMLButtonElement>(".talent-editor-option");
  if (activeOption) activeOption.focus();
  else input?.focus();
}

function talentChipHtml(
  slot: TalentSlot | undefined,
  slotIndex: number,
  nameIndex: Map<string, TalentNameMeta>
): { html: string; info: TalentChipInfo } {
  const rawName = typeof slot?.name === "string" ? slot.name.trim() : "";
  const name = rawName && rawName !== UNKNOWN ? rawName : null;
  const meta = name ? nameIndex.get(name) : undefined;
  const manual = Boolean(slot?.manual);
  const info: TalentChipInfo = {
    name,
    manual,
    icon: meta?.icon ?? null,
    description: meta?.description ?? "",
    source: meta?.source ?? "",
  };
  const label = name ?? "未识别";
  const pct =
    slot?.matched && !manual && name
      ? `，${Math.round(Math.min(slot.score, 1) * 100)}%`
      : "";
  const icon = info.icon
    ? `<img src="${escapeHtml(info.icon)}" alt="" loading="lazy" />`
    : `<span class="talent-chip-q" aria-hidden="true">?</span>`;
  return {
    html: `<button class="talent-chip${
      name ? "" : " is-unknown"
    }${manual && name ? " is-manual" : ""}" type="button" data-slot="${slotIndex}" aria-label="${escapeHtml(
      `槽 ${slotIndex + 1}：${label}${pct}${manual && name ? "，手动校正" : ""}`
    )}"><span class="talent-chip-icon">${icon}</span><span class="talent-chip-name">${escapeHtml(
      label
    )}</span></button>`,
    info,
  };
}

function bindTalentChips(
  root: HTMLElement,
  infos: TalentChipInfo[],
  slots: TalentSlot[],
  catalog: TalentInfo,
  inferredClass: string | null,
  onReplaceSlot?: (slotIndex: number, name: string) => void
): void {
  root.querySelectorAll<HTMLImageElement>(".talent-chip img").forEach((img) => {
    img.addEventListener("error", () => {
      if (img.dataset.fallbackApplied === "1") return;
      img.dataset.fallbackApplied = "1";
      const q = document.createElement("span");
      q.className = "talent-chip-q";
      q.setAttribute("aria-hidden", "true");
      q.textContent = "?";
      img.replaceWith(q);
    });
  });
  root.querySelectorAll<HTMLButtonElement>(".talent-chip").forEach((chip) => {
    const slotIndex = Number(chip.dataset.slot);
    const info = infos[slotIndex];
    if (!info) return;
    chip.addEventListener("mouseenter", () => showTalentTooltip(chip, info));
    chip.addEventListener("focus", () => showTalentTooltip(chip, info));
    // 只收提示；校正浮层在浮层内部聚焦时不能跟着芯片 blur 关闭。
    chip.addEventListener("mouseleave", hideTalentTooltipOnly);
    chip.addEventListener("blur", hideTalentTooltipOnly);
    chip.addEventListener("click", () => {
      if (!onReplaceSlot) return;
      if (isTalentEditorOpenFor(slotIndex)) {
        closeTalentEditor(true);
        return;
      }
      openTalentEditor(
        chip,
        slotIndex,
        slots[slotIndex],
        inferredClass,
        talentAlternatives(catalog, inferredClass, slotIndex),
        (name) => onReplaceSlot(slotIndex, name)
      );
    });
  });
}

// 归属条：识别成功未归属时显示 9 个紧凑奇穴芯片 + 三选一归属按钮 +
// 槽位分数折叠详情（spec §7）。资产缺失时退回原来的纯文字名单。
export function renderTalentBar(
  root: HTMLElement,
  scan: TalentScan,
  enemies: string[],
  detail: string,
  onAssign: (className: string) => void | Promise<void>,
  assets?: TalentAssets | null,
  onReplaceSlot?: (slotIndex: number, name: string) => void
): void {
  hideTalentTooltip();
  const names = scan.slots.map((s) => s.name ?? UNKNOWN);
  // 手动校正槽不再算作“识别命中”，避免把人工值计入识别数。
  const matched = scan.slots.filter((s) => s.matched && !s.manual).length;
  const owners = [...new Set(enemies.filter((e) => e && e !== UNKNOWN))];
  const buttons = owners
    .map((cls) => {
      const done = scan.assigned.includes(cls) ? " ✓" : "";
      return `<button class="talent-assign" data-cls="${escapeHtml(cls)}">${escapeHtml(cls)}${done}</button>`;
    })
    .join("");
  const slotRows = scan.slots
    .map(
      (s, i) =>
        `<div>槽 ${i + 1}：${escapeHtml(s.name ?? UNKNOWN)} ${
          s.manual
            ? "手动校正"
            : s.matched
              ? Math.round(Math.min(s.score, 1) * 100) + "%"
              : "未命中"
        }</div>`
    )
    .join("");
  const assignBlock = `<div class="talent-btns">${
    buttons || `<span class="hint">无可归属的敌方心法，请先识别阵容</span>`
  }</div>`;
  const detailBlock = `<details class="talent-metrics"><summary>识别详情${
    detail ? `（${escapeHtml(detail)}）` : ""
  }</summary>${slotRows}</details>`;

  if (!hasTalentAssets(assets)) {
    // 后端资产缺失/为空：保持原有纯文字名单，不出现空图标芯片。
    root.innerHTML = `<div class="talent-bar" role="status" aria-live="polite">
    <div class="talent-title">识别到奇穴（${matched}/${scan.slots.length} 槽）：${escapeHtml(names.join("、"))} — 这套奇穴属于？</div>
    ${assignBlock}
    ${detailBlock}
  </div>`;
  } else {
    const nameIndex = buildTalentNameIndex(assets);
    // 后端固定 9 槽；异常少给时按未知补足，芯片行始终是 9 个。
    const chips = Array.from({ length: 9 }, (_, i) =>
      talentChipHtml(scan.slots[i], i, nameIndex)
    );
    // 归属心法先从识别名在目录中的多数命中推断；推不出时退回第一个已知敌人，
    // 让校正浮层至少能给出该心法的槽位候选。
    const inferredClass =
      inferTalentClass(knownTalentNames(scan.slots), assets.info) ??
      enemies.find((enemy) => enemy && enemy !== UNKNOWN) ??
      null;
    root.innerHTML = `<div class="talent-bar" role="status" aria-live="polite">
    <div class="talent-title">识别到奇穴（${matched}/${scan.slots.length} 槽）</div>
    <div class="talent-chips" role="group" aria-label="识别到的奇穴">${chips
      .map((c) => c.html)
      .join("")}</div>
    <div class="talent-ask">这套奇穴属于？</div>
    ${assignBlock}
    ${detailBlock}
  </div>`;
    bindTalentChips(
      root,
      chips.map((c) => c.info),
      scan.slots,
      assets.info,
      inferredClass,
      onReplaceSlot
    );
  }
  root.querySelectorAll<HTMLButtonElement>(".talent-assign").forEach((btn) => {
    btn.addEventListener("click", () => {
      // 防双击重复归属：点击后先禁用，失败时由调用方重绘恢复。
      root.querySelectorAll<HTMLButtonElement>(".talent-assign").forEach((b) => (b.disabled = true));
      void onAssign(btn.dataset.cls!);
    });
  });
}

export function renderCard(root: HTMLElement, card: any, metrics?: unknown): void {
  hideSkillTooltip();
  const tier = card.tier === "成套攻略" ? "✅ 成套攻略" : "⚠️ " + card.tier;
  const enemyType =
    typeof card.enemy_type === "string" && card.enemy_type ? card.enemy_type : UNKNOWN;
  const meta: string[] = [];
  if (typeof card.own_combo === "string" && card.own_combo) {
    meta.push(`己方 ${escapeHtml(card.own_combo)}`);
  }
  meta.push(
    enemyType === UNKNOWN
      ? `类型 <b>未知</b>`
      : `自动判定 <b>${escapeHtml(enemyType)}</b>`
  );

  const enemies = enemyChips(card, metrics);
  const quickCards = enemies.map(({ name }) => quickRefCard(name)).join("");
  const sections = (card.sections ?? [])
    .map(
      (s: any) =>
        `<details><summary>${
          s.title === "对方奇穴针对性应对" ? "✨ " + escapeHtml(s.title) : escapeHtml(s.title)
        }</summary><ul>${(s.points ?? [])
          .map(
            (p: any) =>
              `<li>${cleanPointText(p.text)}${
                p.source
                  ? ` <a href="${p.source}" target="_blank" rel="noopener noreferrer">出处</a>`
                  : ""
              }${p.freshness ? ` <small>(${p.freshness})</small>` : ""}</li>`
          )
          .join("")}</ul></details>`
    )
    .join("");
  const longGuide =
    sections.length > 0
      ? `<button id="toggle-guide" class="guide-toggle" type="button" aria-expanded="false">展开完整攻略</button>
         <div class="long-guide" hidden>${sections}</div>`
      : "";

  root.innerHTML = `<div class="panel"><div class="hdr"><span class="hdr-tier">${escapeHtml(
    tier
  )}</span>${
    meta.length > 0 ? `<span class="hdr-meta">${meta.join(" · ")}</span>` : ""
  }</div>${teamPanel(card, metrics)}<div class="quickref"><div class="quickref-title">快速应对</div>${quickCards}</div>${longGuide}</div>`;

  // 长攻略默认折叠，只通过按钮打开；避免默认一屏塞满 KB 全文。
  const toggle = root.querySelector<HTMLButtonElement>("#toggle-guide");
  const long = root.querySelector<HTMLElement>(".long-guide");
  if (toggle && long) {
    toggle.addEventListener("click", () => {
      const open = long.hidden;
      long.hidden = !open;
      toggle.textContent = open ? "收起完整攻略" : "展开完整攻略";
      toggle.setAttribute("aria-expanded", String(open));
    });
  }

  // 清单映射到的文件缺失时回退到占位图，避免出现破图。
  root.querySelectorAll<HTMLImageElement>(".team-icon").forEach((img) => {
    img.addEventListener("error", () => {
      if (img.dataset.fallbackApplied === "1") return;
      img.dataset.fallbackApplied = "1";
      img.classList.add("is-unknown");
      img.alt = "未知心法图标";
      img.src = UNKNOWN_ICON;
    });
  });
  root.querySelectorAll<HTMLImageElement>(".skill-chip img").forEach((img) => {
    img.addEventListener("error", () => {
      if (img.dataset.fallbackApplied === "1") return;
      img.dataset.fallbackApplied = "1";
      img.style.visibility = "hidden";
    });
  });
  bindSkillTooltips(root);
}
