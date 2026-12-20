// JJC 实时 Buff 语音监控 HUD：顶部紧凑工具栏 + 可折叠实时状态看板。
// 展开态固定展示 5 个标记位，每行分「正在进行」与「下一个 CD」两块信息。
// 纯类型与格式化函数不依赖 DOM，可在 Node 单测中直接导入；
// renderMonitorHud 仅由浏览器 / Tauri 悬浮窗调用。

export type SlotRect = {
  x: number;
  y: number;
  w: number;
  h: number;
};

export type SkillCooldownSnapshot = {
  name: string;
  remaining_charges: number;
  max_charges: number;
  next_ready_secs: number;
};

export type EnemyStatusSnapshot = {
  slot: number;
  class_name: string;
  /** 实测或绑定的团队标点；未识别到标点时为 null/undefined，不展示该行。 */
  mark_label?: string | null;
  /** 是否观测到有效战斗活动（存在活跃 Buff 或已有技能进入 CD）；为 false 时隐藏空行。 */
  has_activity?: boolean;
  target_label: string;
  active_buffs: string[];
  /** 正在进行的爆发 Buff。 */
  active_bursts?: string[];
  /** 正在进行的解控/免控/大减伤/无敌 Buff。 */
  active_defenses?: string[];
  stun_breaks: SkillCooldownSnapshot[];
  burst_skills?: SkillCooldownSnapshot[];
  /** 下一个爆发 CD：0 表示就绪，null/undefined 表示无数据。 */
  next_burst_ready_secs?: number | null;
  /** 下一个解控 CD：0 表示就绪，null/undefined 表示无数据。 */
  next_stun_break_ready_secs?: number | null;
  catchable: boolean;
};

export type BuffMonitorConfig = {
  enabled: boolean;
  fps: number;
  max_slots_per_row: number;
  icon_gap_px: number;
  match_threshold: number;
  buff_row_starts: SlotRect[];
  mark_slots: SlotRect[];
  row_marks?: string[];
  row_classes?: string[];
  volume?: number;
};

export type BuffMonitorStatus = {
  running: boolean;
  snapshots: EnemyStatusSnapshot[];
  rules_loaded: number;
  voice_clips: number;
  templates_loaded: number;
};

export type MonitorHudProps = {
  status: BuffMonitorStatus;
  config: BuffMonitorConfig;
  /** 初始或受控折叠态；省略时由 HUD 内部按钮切换并保持。 */
  collapsed?: boolean;
  onToggleCollapsed?: (collapsed: boolean) => void;
  onToggleMonitor?: (nextRunning: boolean) => void | Promise<void>;
  onResetCd?: () => void | Promise<void>;
  onTestVoice?: () => void | Promise<void>;
  /** 全门派心法候选列表（用于给每个标点手动指定职业）。 */
  availableClasses?: string[];
  /** 当前顶部已选/识别的敌方心法列表（排在下拉最前，且作为自动绑定依据）。 */
  lineupEnemies?: string[];
  /** 打开整屏「框选校准」覆盖层（由宿主提供入口）。 */
  onOpenBoxCalibration?: () => void | Promise<void>;
  /** 调节语音音量（0.0 ~ 2.0；commit=true 时松手持久化）。 */
  onChangeVolume?: (volume: number, commit: boolean) => void | Promise<void>;
  /** 为某个标点槽位手动指定/清除心法（空串表示自动跟随阵容）。 */
  onChangeRowClass?: (slot: number, className: string) => void | Promise<void>;
  /** 保留给宿主兼容；坐标微调抽屉已移除，不再触发。 */
  onSaveConfig?: (config: BuffMonitorConfig) => void | Promise<void>;
};

export const MONITOR_HUD_STYLE_ID = "jjc-monitor-hud-style";

/** 固定展示的 5 个团队标记位默认顺序（按槽位 0–4）。 */
export const DEFAULT_FIVE_MARKS = ["白云", "小剑", "斧头", "钩子", "红鼓"] as const;

function normalizedCharges(skill: SkillCooldownSnapshot): { remaining: number; max: number } {
  // Rust 侧 max_charges 至少为 1；对异常快照做同样保底，避免出现 0/0。
  const rawMax = Number(skill.max_charges);
  const max = Number.isFinite(rawMax) ? Math.max(1, Math.floor(rawMax)) : 1;
  const rawRemaining = Number(skill.remaining_charges);
  const remaining = Number.isFinite(rawRemaining)
    ? Math.max(0, Math.min(max, Math.floor(rawRemaining)))
    : 0;
  return { remaining, max };
}

function isSkillCooling(skill: SkillCooldownSnapshot): boolean {
  const { remaining, max } = normalizedCharges(skill);
  return remaining < max;
}

/** 单个解控技能充能展示：满层 `技能名 2/2`，冷却中 `技能名 0/2 (12s)`。 */
export function formatSkillCd(skill: SkillCooldownSnapshot): string {
  const { remaining, max } = normalizedCharges(skill);
  const base = `${skill.name ?? ""} ${remaining}/${max}`;
  if (remaining >= max) return base;
  const rawSecs = Number(skill.next_ready_secs);
  // 仍在转 CD 时向上取整，避免不足 1 秒显示成 (0s) 让人误以为已转好。
  const secs = Number.isFinite(rawSecs) ? Math.max(0, Math.ceil(rawSecs)) : 0;
  return `${base} (${secs}s)`;
}

function skillReadySecs(skill: SkillCooldownSnapshot): number {
  const raw = Number(skill.next_ready_secs);
  return Number.isFinite(raw) ? Math.max(0, raw) : Number.POSITIVE_INFINITY;
}

function skillLabel(skill: SkillCooldownSnapshot): string {
  const name = String(skill.name ?? "").trim();
  const { remaining, max } = normalizedCharges(skill);
  return name ? `${name} ${remaining}/${max}` : `${remaining}/${max}`;
}

function pickReadySkill(skills: SkillCooldownSnapshot[]): SkillCooldownSnapshot | null {
  let best: SkillCooldownSnapshot | null = null;
  let bestFull = false;
  let bestRemaining = 0;
  let bestSecs = Number.POSITIVE_INFINITY;
  let bestName = "";
  for (const skill of skills) {
    if (!skill) continue;
    const { remaining, max } = normalizedCharges(skill);
    if (remaining <= 0) continue;
    const full = remaining >= max;
    const secs = skillReadySecs(skill);
    const name = String(skill.name ?? "");
    const better =
      best === null ||
      (full !== bestFull
        ? full
        : remaining !== bestRemaining
          ? remaining > bestRemaining
          : secs !== bestSecs
            ? secs < bestSecs
            : name.localeCompare(bestName) < 0);
    if (better) {
      best = skill;
      bestFull = full;
      bestRemaining = remaining;
      bestSecs = secs;
      bestName = name;
    }
  }
  return best;
}

function pickFastestSkill(skills: SkillCooldownSnapshot[]): SkillCooldownSnapshot | null {
  let fastest: SkillCooldownSnapshot | null = null;
  let fastestSecs = Number.POSITIVE_INFINITY;
  let fastestName = "";
  for (const skill of skills) {
    if (!skill) continue;
    const secs = skillReadySecs(skill);
    const name = String(skill.name ?? "");
    const better =
      fastest === null ||
      secs < fastestSecs ||
      (secs === fastestSecs && name.localeCompare(fastestName) < 0);
    if (better) {
      fastest = skill;
      fastestSecs = secs;
      fastestName = name;
    }
  }
  return fastest;
}

/**
 * 下一个 CD 文本（供「下个爆发」「下个解控」共用，多技能时自动折叠为 `+N` 防撑爆悬浮窗）：
 * - `null/undefined/NaN` → `—`
 * - `0`（或负数）→ `就绪 · 最优可用技能 [+N]`
 * - `> 0` → 向上取整倒计时 · 最快转好技能 `[+N]`
 */
export function formatNextCd(
  secs: number | null | undefined,
  skills?: SkillCooldownSnapshot[]
): string {
  if (secs === null || secs === undefined) return "—";
  const value = Number(secs);
  if (!Number.isFinite(value)) return "—";
  const list = Array.isArray(skills)
    ? skills.filter((skill): skill is SkillCooldownSnapshot => Boolean(skill))
    : [];
  if (value <= 0) {
    const ready = pickReadySkill(list);
    if (!ready) return "就绪";
    const readyCount = list.filter((s) => normalizedCharges(s).remaining > 0).length;
    const more = readyCount > 1 ? ` +${readyCount - 1}` : "";
    return `就绪 · ${skillLabel(ready)}${more}`;
  }
  const countdown = `${Math.ceil(value)}s`;
  const fastest = pickFastestSkill(list);
  if (!fastest) return countdown;
  const more = list.length > 1 ? ` +${list.length - 1}` : "";
  return `${countdown} · ${skillLabel(fastest)}${more}`;
}

/** 将多技能完整 CD 明细拼成悬停提示文本。 */
export function formatSkillListTooltip(skills?: SkillCooldownSnapshot[]): string {
  if (!Array.isArray(skills) || skills.length === 0) return "";
  return skills
    .filter((s): s is SkillCooldownSnapshot => Boolean(s))
    .map((s) => formatSkillCd(s))
    .join("\n");
}

export type NextCdState = "ready" | "cooling" | "unknown";

function nextCdState(secs: number | null | undefined): NextCdState {
  if (secs === null || secs === undefined) return "unknown";
  const value = Number(secs);
  if (!Number.isFinite(value)) return "unknown";
  return value <= 0 ? "ready" : "cooling";
}

export type MonitorRowView = {
  slot: number;
  markLabel: string;
  className: string;
  hasSnapshot: boolean;
  catchable: boolean;
  activeBursts: string[];
  activeDefenses: string[];
  burstCdText: string;
  burstCdState: NextCdState;
  burstTooltip: string;
  stunBreakCdText: string;
  stunBreakCdState: NextCdState;
  stunBreakTooltip: string;
};

/** 槽位默认标记：0–4 依次为 白云/小剑/斧头/钩子/红鼓。 */
export function defaultMarkForSlot(slot: number): string {
  const index = Number.isFinite(slot) ? Math.floor(slot) : -1;
  if (index >= 0 && index < DEFAULT_FIVE_MARKS.length) {
    return DEFAULT_FIVE_MARKS[index];
  }
  return index >= 0 ? `${index + 1}号位` : "标记";
}

function stringList(value: unknown): string[] {
  if (!Array.isArray(value)) return [];
  return value
    .map((item) => String(item ?? "").trim())
    .filter((item) => item.length > 0);
}

function snapshotsBySlot(
  snapshots: EnemyStatusSnapshot[] | undefined
): Map<number, EnemyStatusSnapshot> {
  const bySlot = new Map<number, EnemyStatusSnapshot>();
  if (!Array.isArray(snapshots)) return bySlot;
  snapshots.forEach((snapshot, index) => {
    if (!snapshot) return;
    const rawSlot = Number(snapshot.slot);
    let slot = Number.isFinite(rawSlot) ? Math.floor(rawSlot) : index;
    if (slot < 0 || slot >= MAX_MONITOR_SLOTS) slot = index;
    if (slot < 0 || slot >= MAX_MONITOR_SLOTS) return;
    if (!bySlot.has(slot)) bySlot.set(slot, snapshot);
  });
  return bySlot;
}

/**
 * 只展示已识别出团队标记的槽位（最多 5 行）；未识别出标记的目标不展示。
 */
export function buildMonitorRows(
  snapshots: EnemyStatusSnapshot[] | undefined
): MonitorRowView[] {
  const bySlot = snapshotsBySlot(snapshots);
  const rows: MonitorRowView[] = [];
  for (let slot = 0; slot < MAX_MONITOR_SLOTS; slot++) {
    const snapshot = bySlot.get(slot);
    if (!snapshot) continue;
    const measuredMark = String(snapshot.mark_label ?? "").trim();
    if (!measuredMark) continue;
    if (snapshot.has_activity === false) continue;
    const burstSkills = Array.isArray(snapshot.burst_skills) ? snapshot.burst_skills : [];
    const stunBreaks = Array.isArray(snapshot.stun_breaks) ? snapshot.stun_breaks : [];
    const burstSecs = snapshot.next_burst_ready_secs ?? null;
    const stunSecs = snapshot.next_stun_break_ready_secs ?? null;
    rows.push({
      slot,
      markLabel: measuredMark,
      className: String(snapshot.class_name ?? "").trim(),
      hasSnapshot: true,
      catchable: snapshot.catchable === true,
      activeBursts: stringList(snapshot.active_bursts),
      activeDefenses: stringList(snapshot.active_defenses),
      burstCdText: formatNextCd(burstSecs, burstSkills),
      burstCdState: nextCdState(burstSecs),
      burstTooltip: formatSkillListTooltip(burstSkills),
      stunBreakCdText: formatNextCd(stunSecs, stunBreaks),
      stunBreakCdState: nextCdState(stunSecs),
      stunBreakTooltip: formatSkillListTooltip(stunBreaks),
    });
  }
  return rows;
}

function nonNegativeInt(value: unknown): number {
  const n = Number(value);
  return Number.isFinite(n) && n > 0 ? Math.floor(n) : 0;
}

/**
 * 监控头部摘要：运行状态 · 规则数 / 语音数 · 当前可抓目标数。
 * 例：`运行中 · 规则 8 / 语音 20 · 可抓 1`
 */
export function summarizeMonitorHeader(status: BuffMonitorStatus): string {
  const running = status?.running === true;
  const rules = nonNegativeInt(status?.rules_loaded);
  const voices = nonNegativeInt(status?.voice_clips);
  const snapshots = Array.isArray(status?.snapshots) ? status.snapshots : [];
  const catchable = snapshots.reduce(
    (count, snapshot) => count + (snapshot && snapshot.catchable === true ? 1 : 0),
    0
  );
  return `${running ? "运行中" : "已停止"} · 规则 ${rules} / 语音 ${voices} · 可抓 ${catchable}`;
}

const REFERENCE_WIDTH = 1920;
const REFERENCE_HEIGHT = 1080;
/** 实时状态区与坐标抽屉最多支持的敌方人数（3v3 与 5v5）。 */
export const MAX_MONITOR_SLOTS = 5;

export type MonitorRowCount = 3 | 5;

export const MONITOR_ROW_COUNT_OPTIONS: readonly MonitorRowCount[] = [3, 5];

const ROW_START_Y = 360;
const ROW_STEP_Y = 44;

function isMonitorRowCount(value: unknown): value is MonitorRowCount {
  const n = Number(value);
  return n === 3 || n === 5;
}

/** 从已保存配置推断上次使用的校准行数：超过 3 行视为 5 人模式。 */
export function monitorRowCountFromConfig(
  config: BuffMonitorConfig | undefined
): MonitorRowCount {
  const buffLength = Array.isArray(config?.buff_row_starts) ? config.buff_row_starts.length : 0;
  const markLength = Array.isArray(config?.mark_slots) ? config.mark_slots.length : 0;
  return Math.max(buffLength, markLength) > 3 ? 5 : 3;
}

function normalizeRectPx(x: number, y: number, w: number, h: number): SlotRect {
  const round = (value: number): number => Number(value.toFixed(6));
  return {
    x: round(x / REFERENCE_WIDTH),
    y: round(y / REFERENCE_HEIGHT),
    w: round(w / REFERENCE_WIDTH),
    h: round(h / REFERENCE_HEIGHT),
  };
}

/**
 * 1920x1080 全屏推荐 ROI：按所选人数返回 3 行或 5 行 Buff 起点与标点槽（归一化坐标）。
 * 行起点从 y=360 开始每隔 44px 排列，3 行与 5 行的前 3 行保持一致。
 */
export function recommendedRects1920x1080(rowCount: number = 3): {
  buff_row_starts: SlotRect[];
  mark_slots: SlotRect[];
} {
  const requested = Number.isFinite(Number(rowCount)) ? Math.floor(Number(rowCount)) : 3;
  const count = Math.max(1, Math.min(MAX_MONITOR_SLOTS, requested));
  const rowYs = Array.from({ length: count }, (_, index) => ROW_START_Y + index * ROW_STEP_Y);
  return {
    buff_row_starts: rowYs.map((y) => normalizeRectPx(620, y, 32, 32)),
    mark_slots: rowYs.map((y) => normalizeRectPx(578, y + 2, 28, 28)),
  };
}

/**
 * 实时状态区应展示的槽位（升序去重，最多 5 行）；无有效快照返回空数组。
 * 快照缺少合法 slot 时回退到数组下标，避免丢行或展示到第 6 行。
 */
export function visibleMonitorSlots(
  snapshots: EnemyStatusSnapshot[] | undefined
): number[] {
  if (!Array.isArray(snapshots)) return [];
  const slots: number[] = [];
  snapshots.forEach((snapshot, index) => {
    if (slots.length >= MAX_MONITOR_SLOTS || !snapshot) return;
    const rawSlot = Number(snapshot.slot);
    let slot = Number.isFinite(rawSlot) ? Math.floor(rawSlot) : index;
    if (slot < 0 || slot >= MAX_MONITOR_SLOTS) slot = index;
    if (slot < 0 || slot >= MAX_MONITOR_SLOTS) return;
    if (!slots.includes(slot)) slots.push(slot);
  });
  return slots.sort((a, b) => a - b);
}

/** 无快照时实时状态区的空态提示：运行中等待识别，未运行提示开启监控。 */
export function monitorEmptyStateText(running: boolean): string {
  return running ? "正在等待识别敌方目标…" : "监控未运行，点击「语音监控」开启监控";
}

type NoticeKind = "info" | "ok" | "error";

type HudNotice = {
  text: string;
  kind: NoticeKind;
};

type HudState = {
  props: MonitorHudProps;
  collapsed: boolean;
  lastPropCollapsed: boolean | undefined;
  notice: HudNotice | null;
  root: HTMLElement | null;
};

const hudStates = new WeakMap<HTMLElement, HudState>();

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

function errorText(err: unknown): string {
  return err instanceof Error ? err.message : String(err);
}

const HUD_STYLE = `
.jmh {
  margin: 0 0 6px;
  padding: 6px 7px;
  background: rgba(18, 20, 26, .88);
  color: #e7ebf2;
  border: 1px solid rgba(255, 255, 255, .14);
  border-radius: 8px;
  font-family: "Microsoft YaHei", sans-serif;
  font-size: 11px;
  line-height: 1.45;
  backdrop-filter: blur(4px);
  box-shadow: 0 2px 10px rgba(0, 0, 0, .28);
}
.jmh *, .jmh *::before, .jmh *::after { box-sizing: border-box; }
.jmh [hidden] { display: none !important; }
.jmh-toolbar {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 4px;
}
.jmh-btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 4px;
  padding: 2px 7px;
  background: rgba(255, 255, 255, .06);
  color: #cfd6e4;
  border: 1px solid rgba(255, 255, 255, .14);
  border-radius: 5px;
  font: inherit;
  font-size: 10.5px;
  line-height: 1.4;
  white-space: nowrap;
  cursor: pointer;
}
.jmh-btn:hover:not(:disabled) {
  background: rgba(58, 110, 165, .36);
  border-color: rgba(142, 203, 255, .45);
  color: #e7f2ff;
}
.jmh-btn:focus-visible { outline: 2px solid #8ecbff; outline-offset: 1px; }
.jmh-btn:disabled { opacity: .5; cursor: default; }
.jmh-btn-box-cal {
  background: linear-gradient(180deg, rgba(142, 203, 255, .34), rgba(74, 144, 226, .24));
  border-color: rgba(142, 203, 255, .78);
  color: #f4f9ff;
  font-weight: 700;
  box-shadow: 0 0 0 1px rgba(142, 203, 255, .14), 0 0 8px rgba(74, 144, 226, .28);
}
.jmh-btn-box-cal:hover:not(:disabled) {
  background: linear-gradient(180deg, rgba(142, 203, 255, .48), rgba(74, 144, 226, .36));
  border-color: #b6ddff;
  color: #ffffff;
}
.jmh-btn-icon {
  width: 22px;
  padding: 0;
  font-size: 12px;
  font-weight: 700;
}
.jmh-dot {
  width: 6px;
  height: 6px;
  border-radius: 50%;
  background: #7f8794;
  box-shadow: 0 0 0 1px rgba(255, 255, 255, .18) inset;
  flex: 0 0 auto;
}
.jmh-toggle.is-on {
  background: rgba(126, 226, 168, .16);
  border-color: rgba(126, 226, 168, .48);
  color: #c8f7d6;
}
.jmh-toggle.is-on .jmh-dot {
  background: #7ee2a8;
  box-shadow: 0 0 6px rgba(126, 226, 168, .85);
}
.jmh-body { margin-top: 6px; }
.jmh-summary {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 4px;
  padding: 2px 1px 3px;
  color: #9aa0aa;
  font-size: 10px;
  font-variant-numeric: tabular-nums;
  line-height: 1.4;
}
.jmh-summary.is-running { color: #b9d9c5; }
.jmh-summary.is-stopped { color: #8b97a8; }
.jmh-notice {
  margin: 3px 0 4px;
  padding: 3px 6px;
  background: rgba(142, 203, 255, .12);
  color: #cfe4ff;
  border: 1px solid rgba(142, 203, 255, .3);
  border-radius: 5px;
  font-size: 10px;
  line-height: 1.4;
}
.jmh-notice.is-ok {
  background: rgba(126, 226, 168, .12);
  border-color: rgba(126, 226, 168, .38);
  color: #c8f7d6;
}
.jmh-notice.is-error {
  background: rgba(255, 158, 100, .12);
  border-color: rgba(255, 158, 100, .42);
  color: #ffd2b8;
}
.jmh-status { display: flex; flex-direction: column; gap: 4px; }
.jmh-empty-state {
  margin-bottom: 4px;
  padding: 5px 6px;
  background: rgba(8, 10, 14, .4);
  border: 1px dashed rgba(255, 255, 255, .16);
  border-radius: 6px;
  color: #8b97a8;
  font-size: 10px;
  line-height: 1.45;
  text-align: center;
}
.jmh-enemy {
  padding: 5px 6px;
  background: rgba(8, 10, 14, .58);
  border: 1px solid rgba(255, 255, 255, .08);
  border-radius: 6px;
  transition: background-color .12s ease, border-color .12s ease;
}
.jmh-enemy.is-empty { background: rgba(8, 10, 14, .34); }
.jmh-enemy.is-catchable {
  background: rgba(255, 70, 70, .16);
  border-color: rgba(255, 107, 107, .78);
  box-shadow: 0 0 0 1px rgba(255, 107, 107, .18), 0 0 10px rgba(255, 70, 70, .24);
}
.jmh-enemy-top {
  display: flex;
  align-items: center;
  gap: 5px;
  min-width: 0;
}
.jmh-enemy-label {
  color: #f0f3f8;
  font-size: 11px;
  font-weight: 700;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
.jmh-enemy.is-catchable .jmh-enemy-label { color: #ffd7d7; }
.jmh-enemy.is-empty .jmh-enemy-label { color: #9aa0aa; }
.jmh-enemy-class {
  min-width: 0;
  padding: 0 4px;
  color: #9fc7ee;
  background: rgba(142, 203, 255, .1);
  border-radius: 4px;
  font-size: 9.5px;
  line-height: 1.45;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
.jmh-enemy-catch {
  display: none;
  align-items: center;
  margin-left: auto;
  padding: 1px 6px;
  background: rgba(255, 80, 80, .24);
  color: #ffe0e0;
  border: 1px solid rgba(255, 107, 107, .72);
  border-radius: 999px;
  font-size: 9.5px;
  font-weight: 700;
  line-height: 1.4;
  white-space: nowrap;
  animation: jjc-monitor-hud-pulse 1.15s ease-in-out infinite;
}
.jmh-enemy.is-catchable .jmh-enemy-catch { display: inline-flex; }
.jmh-enemy-active,
.jmh-enemy-cds {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 3px;
  margin-top: 3px;
  min-width: 0;
}
.jmh-block-label {
  color: #8b97a8;
  font-size: 9.5px;
  line-height: 1.5;
  white-space: nowrap;
}
.jmh-active-pills { display: inline-flex; flex-wrap: wrap; gap: 3px; min-width: 0; }
.jmh-pill {
  display: inline-flex;
  align-items: center;
  padding: 0 5px;
  border: 1px solid transparent;
  border-radius: 999px;
  font-size: 9.5px;
  line-height: 1.5;
  white-space: nowrap;
}
.jmh-burst-pill {
  background: rgba(255, 92, 60, .22);
  border-color: rgba(255, 120, 70, .8);
  color: #ffd9cc;
  font-weight: 700;
  animation: jjc-monitor-hud-burst-pulse 1.1s ease-in-out infinite;
}
.jmh-defense-pill {
  background: rgba(70, 190, 255, .18);
  border-color: rgba(110, 210, 255, .72);
  color: #d4f2ff;
  font-weight: 600;
  box-shadow: 0 0 6px rgba(70, 190, 255, .2);
}
.jmh-cd-chip {
  display: inline-flex;
  align-items: center;
  gap: 3px;
  padding: 0 5px;
  border: 1px solid transparent;
  border-radius: 4px;
  font-size: 9.5px;
  line-height: 1.5;
  font-variant-numeric: tabular-nums;
  white-space: nowrap;
}
.jmh-cd-label { opacity: .78; }
.jmh-cd-chip.is-ready {
  background: rgba(126, 226, 168, .16);
  border-color: rgba(126, 226, 168, .5);
  color: #c8f7d6;
}
.jmh-cd-chip.is-ready .jmh-cd-value { font-weight: 700; }
.jmh-cd-chip.is-cooling {
  background: rgba(255, 190, 90, .14);
  border-color: rgba(255, 190, 90, .46);
  color: #ffe0a8;
}
.jmh-cd-chip.is-unknown {
  background: rgba(255, 255, 255, .04);
  border-color: rgba(255, 255, 255, .12);
  color: #8b97a8;
}
.jmh-empty-inline { color: #7f8794; font-size: 9.5px; line-height: 1.5; }
@keyframes jjc-monitor-hud-pulse {
  0%, 100% { opacity: 1; box-shadow: 0 0 0 rgba(255, 107, 107, 0); }
  50% { opacity: .62; box-shadow: 0 0 8px rgba(255, 107, 107, .7); }
}
@keyframes jjc-monitor-hud-burst-pulse {
  0%, 100% { opacity: 1; box-shadow: 0 0 0 rgba(255, 110, 60, 0); }
  50% { opacity: .72; box-shadow: 0 0 8px rgba(255, 110, 60, .75); }
}
@media (prefers-reduced-motion: reduce) {
  .jmh .jmh-enemy-catch { animation: none; }
  .jmh .jmh-burst-pill { animation: none; }
  .jmh .jmh-enemy { transition: none; }
}
.jmh-volume-bar {
  display: flex;
  align-items: center;
  gap: 6px;
  margin-top: 5px;
  padding: 2px 4px;
  color: #aeb7c6;
  font-size: 10px;
}
.jmh-volume-slider {
  flex: 1;
  min-width: 60px;
  height: 4px;
  accent-color: #63c5ff;
  cursor: pointer;
}
.jmh-volume-val {
  min-width: 34px;
  text-align: right;
  font-variant-numeric: tabular-nums;
  color: #dce4f0;
}
.jmh-row-bindings {
  display: flex;
  flex-wrap: wrap;
  gap: 4px;
  margin-bottom: 5px;
}
.jmh-row-bind {
  display: inline-flex;
  align-items: center;
  gap: 3px;
  padding: 2px 5px;
  background: rgba(255, 255, 255, .05);
  border: 1px solid rgba(255, 255, 255, .1);
  border-radius: 5px;
  font-size: 10px;
  color: #d7e2f2;
}
.jmh-row-bind-select {
  background: rgba(18, 22, 30, .92);
  color: #8ecbff;
  border: 1px solid rgba(142, 203, 255, .28);
  border-radius: 4px;
  padding: 0 3px;
  font-size: 10px;
  line-height: 1.4;
  cursor: pointer;
}
`;

function ensureStyle(): void {
  if (typeof document === "undefined") return;
  if (document.getElementById(MONITOR_HUD_STYLE_ID)) return;
  const style = document.createElement("style");
  style.id = MONITOR_HUD_STYLE_ID;
  style.textContent = HUD_STYLE;
  (document.head ?? document.documentElement).appendChild(style);
}

function enemyRowShellHtml(slot: number): string {
  return `<div class="jmh-enemy" data-slot="${slot}">
    <div class="jmh-enemy-top">
      <span class="jmh-enemy-label"></span>
      <span class="jmh-enemy-class" hidden></span>
      <span class="jmh-enemy-catch">可抓死</span>
    </div>
    <div class="jmh-enemy-active">
      <span class="jmh-block-label">正在进行</span>
      <span class="jmh-active-pills"></span>
    </div>
    <div class="jmh-enemy-cds">
      <span class="jmh-cd-chip jmh-cd-burst is-unknown">
        <span class="jmh-cd-label">下个爆发</span>
        <span class="jmh-cd-value"></span>
      </span>
      <span class="jmh-cd-chip jmh-cd-stun-break is-unknown">
        <span class="jmh-cd-label">下个解控</span>
        <span class="jmh-cd-value"></span>
      </span>
    </div>
  </div>`;
}

function shellHtml(): string {
  return `<div class="jmh" data-role="root">
  <div class="jmh-toolbar" role="toolbar" aria-label="JJC 实时 Buff 语音监控">
    <button type="button" class="jmh-btn jmh-btn-icon" data-action="toggle-collapse" title="折叠实时状态" aria-label="折叠监控状态条" aria-expanded="true">▾</button>
    <button type="button" class="jmh-btn jmh-toggle" data-action="toggle-monitor" aria-pressed="false" title="启动/停止实时语音监控"><span class="jmh-dot" aria-hidden="true"></span><span>语音监控</span></button>
    <button type="button" class="jmh-btn" data-action="reset-cd" title="重置本局 CD 与状态机">重置CD</button>
    <button type="button" class="jmh-btn" data-action="test-voice" title="试听一条语音播报">试听</button>
    <button type="button" class="jmh-btn jmh-btn-box-cal" data-action="open-box-calibration" title="在屏幕截图上框选 Buff 行与标点槽">框选校准</button>
  </div>
  <div class="jmh-volume-bar" title="调节语音播报音量（0% ~ 200%）">
    <span class="jmh-volume-icon" aria-hidden="true">🔊</span>
    <input type="range" class="jmh-volume-slider" data-role="volume-slider" min="0" max="200" step="5" value="100" aria-label="语音音量" />
    <span class="jmh-volume-val" data-role="volume-val">100%</span>
  </div>
  <div class="jmh-body" data-role="body">
    <div class="jmh-summary" data-role="summary"></div>
    <div class="jmh-row-bindings" data-role="row-bindings" hidden></div>
    <div class="jmh-notice" data-role="notice" role="status" aria-live="polite" hidden></div>
    <div class="jmh-empty-state" data-role="status-hint" hidden></div>
    <div class="jmh-status" data-role="status" aria-label="敌方实时状态"></div>
  </div>
</div>`;
}

function updateEnemyRow(row: HTMLElement, view: MonitorRowView, running: boolean): void {
  const labelEl = row.querySelector<HTMLElement>(".jmh-enemy-label");
  const classEl = row.querySelector<HTMLElement>(".jmh-enemy-class");
  const pillsEl = row.querySelector<HTMLElement>(".jmh-active-pills");
  const burstChip = row.querySelector<HTMLElement>(".jmh-cd-burst");
  const stunChip = row.querySelector<HTMLElement>(".jmh-cd-stun-break");

  row.classList.toggle("is-catchable", view.catchable);
  row.classList.toggle("is-empty", !view.hasSnapshot);
  row.dataset.state = view.hasSnapshot
    ? view.catchable
      ? "catchable"
      : running
        ? "active"
        : "idle"
    : "empty";

  if (labelEl) labelEl.textContent = view.markLabel;
  if (classEl) {
    const showClass = view.className.length > 0 && view.className !== view.markLabel;
    classEl.textContent = showClass ? view.className : "";
    classEl.hidden = !showClass;
  }

  const allPills = [
    ...view.activeBursts.map((buff) => ({ cls: "jmh-burst-pill", text: `爆发中: ${buff}` })),
    ...view.activeDefenses.map((buff) => ({ cls: "jmh-defense-pill", text: `解控/免控: ${buff}` })),
  ];
  const MAX_VISIBLE_PILLS = 2;
  const visiblePills = allPills.slice(0, MAX_VISIBLE_PILLS);
  const overflowPills = allPills.slice(MAX_VISIBLE_PILLS);
  const pillSig = JSON.stringify(allPills);
  if (pillsEl && pillsEl.dataset.sig !== pillSig) {
    pillsEl.dataset.sig = pillSig;
    if (allPills.length === 0) {
      pillsEl.innerHTML = `<span class="jmh-empty-inline">—</span>`;
    } else {
      const itemsHtml = visiblePills
        .map((pill) => `<span class="jmh-pill ${pill.cls}">${escapeHtml(pill.text)}</span>`)
        .join("");
      const moreHtml =
        overflowPills.length > 0
          ? `<span class="jmh-pill jmh-defense-pill" title="${escapeHtml(
              allPills.map((p) => p.text).join("\n")
            )}">+${overflowPills.length}</span>`
          : "";
      pillsEl.innerHTML = itemsHtml + moreHtml;
    }
  }

  if (burstChip) {
    burstChip.className = `jmh-cd-chip jmh-cd-burst is-${view.burstCdState}`;
    burstChip.title = view.burstTooltip || "全部爆发技能 CD";
    const valueEl = burstChip.querySelector<HTMLElement>(".jmh-cd-value");
    if (valueEl) valueEl.textContent = view.burstCdText;
  }
  if (stunChip) {
    stunChip.className = `jmh-cd-chip jmh-cd-stun-break is-${view.stunBreakCdState}`;
    stunChip.title = view.stunBreakTooltip || "全部解控技能 CD";
    const valueEl = stunChip.querySelector<HTMLElement>(".jmh-cd-value");
    if (valueEl) valueEl.textContent = view.stunBreakCdText;
  }
}

function syncNotice(state: HudState): void {
  const el = state.root?.querySelector<HTMLElement>(".jmh-notice");
  if (!el) return;
  if (!state.notice) {
    el.hidden = true;
    el.textContent = "";
    el.className = "jmh-notice";
    return;
  }
  el.hidden = false;
  el.textContent = state.notice.text;
  el.className = `jmh-notice is-${state.notice.kind}`;
}

function syncEnemyRows(
  container: HTMLElement,
  snapshots: EnemyStatusSnapshot[] | undefined,
  running: boolean
): boolean {
  const rows = buildMonitorRows(snapshots);
  const activeSlots = new Set(rows.map((r) => r.slot));
  const existingRows = new Map<number, HTMLElement>();
  container.querySelectorAll<HTMLElement>(".jmh-enemy").forEach((row) => {
    const slot = Number(row.dataset.slot);
    if (
      Number.isInteger(slot) &&
      activeSlots.has(slot) &&
      !existingRows.has(slot)
    ) {
      existingRows.set(slot, row);
    } else {
      row.remove();
    }
  });
  container.querySelectorAll<HTMLElement>(".jmh-empty-board").forEach((el) => el.remove());

  if (rows.length === 0) {
    const emptyEl = document.createElement("div");
    emptyEl.className = "jmh-empty-board jmh-empty-inline";
    emptyEl.textContent = running ? "等待识别敌方标记…" : "监控未运行，点击「语音监控」开启";
    container.appendChild(emptyEl);
    return false;
  }

  for (const view of rows) {
    let row = existingRows.get(view.slot);
    if (!row) {
      const wrapper = document.createElement("div");
      wrapper.innerHTML = enemyRowShellHtml(view.slot);
      const created = wrapper.firstElementChild as HTMLElement | null;
      if (!created) continue;
      row = created;
    }
    container.appendChild(row);
    updateEnemyRow(row, view, running);
  }
  return true;
}

function syncHud(state: HudState): void {
  const root = state.root;
  if (!root) return;
  const status = state.props.status;
  const running = status?.running === true;

  const body = root.querySelector<HTMLElement>(".jmh-body");
  if (body) body.hidden = state.collapsed;

  const collapseBtn = root.querySelector<HTMLButtonElement>('[data-action="toggle-collapse"]');
  if (collapseBtn) {
    collapseBtn.textContent = state.collapsed ? "▸" : "▾";
    collapseBtn.title = state.collapsed ? "展开实时状态" : "折叠实时状态";
    collapseBtn.setAttribute("aria-label", state.collapsed ? "展开监控状态条" : "折叠监控状态条");
    collapseBtn.setAttribute("aria-expanded", String(!state.collapsed));
  }

  const toggleBtn = root.querySelector<HTMLButtonElement>('[data-action="toggle-monitor"]');
  const volSlider = root.querySelector<HTMLInputElement>('[data-role="volume-slider"]');
  const volVal = root.querySelector<HTMLElement>('[data-role="volume-val"]');
  const rawVol = state.props.config?.volume;
  const volPct = Math.round(
    Math.max(0, Math.min(2, Number.isFinite(rawVol) ? Number(rawVol) : 1)) * 100
  );
  if (volSlider && document.activeElement !== volSlider) {
    volSlider.value = String(volPct);
  }
  if (volVal) {
    volVal.textContent = `${volPct}%`;
  }
  if (toggleBtn) {
    toggleBtn.classList.toggle("is-on", running);
    toggleBtn.setAttribute("aria-pressed", String(running));
    toggleBtn.title = running ? "点击停止实时语音监控" : "点击启动实时语音监控";
  }

  const summaryEl = root.querySelector<HTMLElement>(".jmh-summary");
  if (summaryEl) {
    summaryEl.textContent = summarizeMonitorHeader(status);
    summaryEl.classList.toggle("is-running", running);
    summaryEl.classList.toggle("is-stopped", !running);
  }

  const bindingsEl = root.querySelector<HTMLElement>('[data-role="row-bindings"]');
  if (bindingsEl) {
    const rowCount = Math.min(
      MAX_MONITOR_SLOTS,
      Array.isArray(state.props.config?.buff_row_starts)
        ? state.props.config.buff_row_starts.length
        : 0
    );
    const lineup = Array.isArray(state.props.lineupEnemies)
      ? state.props.lineupEnemies.filter((c) => c && c !== "未知")
      : [];
    const allClasses = Array.isArray(state.props.availableClasses)
      ? state.props.availableClasses
      : [];
    const orderedClasses = [
      ...lineup,
      ...allClasses.filter((c) => !lineup.includes(c)),
    ];
    const rowMarks = Array.isArray(state.props.config?.row_marks)
      ? state.props.config.row_marks
      : [];
    const rowClasses = Array.isArray(state.props.config?.row_classes)
      ? state.props.config.row_classes
      : [];
    const sig = JSON.stringify({ rowCount, rowMarks, rowClasses, lineup, allLen: allClasses.length });
    if (rowCount === 0) {
      bindingsEl.hidden = true;
      if (bindingsEl.dataset.sig !== sig) {
        bindingsEl.dataset.sig = sig;
        bindingsEl.innerHTML = "";
      }
    } else {
      bindingsEl.hidden = false;
      if (bindingsEl.dataset.sig !== sig) {
        bindingsEl.dataset.sig = sig;
        bindingsEl.innerHTML = Array.from({ length: rowCount }, (_, i) => {
          const mark = String(rowMarks[i] ?? "").trim() || defaultMarkForSlot(i);
          const selected = String(rowClasses[i] ?? "").trim();
          const autoCls = String(state.props.lineupEnemies?.[i] ?? "").trim();
          const autoLabel =
            autoCls && autoCls !== "未知" ? `自动(${autoCls})` : "自动";
          const opts = [
            `<option value=""${selected === "" ? " selected" : ""}>${escapeHtml(autoLabel)}</option>`,
            ...orderedClasses.map((cls) => {
              const prefix = lineup.includes(cls) ? "★ " : "";
              return `<option value="${escapeHtml(cls)}"${selected === cls ? " selected" : ""}>${escapeHtml(prefix + cls)}</option>`;
            }),
          ].join("");
          return `<label class="jmh-row-bind"><span>${escapeHtml(mark)}</span><select class="jmh-row-bind-select" data-role="row-class-select" data-slot="${i}" title="选择 ${escapeHtml(mark)} 对应的心法（仅匹配该心法技能）">${opts}</select></label>`;
        }).join("");
      }
    }
  }

  const statusEl = root.querySelector<HTMLElement>(".jmh-status");
  const hasSnapshots = statusEl
    ? syncEnemyRows(statusEl, status?.snapshots, running)
    : false;
  const hintEl = root.querySelector<HTMLElement>('[data-role="status-hint"]');
  if (hintEl) {
    hintEl.hidden = hasSnapshots;
    hintEl.textContent = hasSnapshots ? "" : monitorEmptyStateText(running);
  }

  syncNotice(state);
}

function setNotice(state: HudState, notice: HudNotice | null): void {
  state.notice = notice;
  syncNotice(state);
}

function runAction(
  state: HudState,
  label: string,
  action: () => void | Promise<void> | undefined
): void {
  try {
    const result = action();
    if (result && typeof (result as PromiseLike<void>).then === "function") {
      setNotice(state, { text: `${label}中…`, kind: "info" });
      void Promise.resolve(result).then(
        () => {
          if (state.notice?.text === `${label}中…`) setNotice(state, null);
        },
        (err) => setNotice(state, { text: `${label}失败：${errorText(err)}`, kind: "error" })
      );
    } else {
      setNotice(state, null);
    }
  } catch (err) {
    setNotice(state, { text: `${label}失败：${errorText(err)}`, kind: "error" });
  }
}

function handleAction(
  state: HudState,
  action: string
): void {
  switch (action) {
    case "toggle-collapse":
      state.collapsed = !state.collapsed;
      state.props.onToggleCollapsed?.(state.collapsed);
      syncHud(state);
      break;
    case "toggle-monitor": {
      const nextRunning = !(state.props.status?.running === true);
      runAction(state, "切换语音监控", () => state.props.onToggleMonitor?.(nextRunning));
      break;
    }
    case "reset-cd":
      runAction(state, "重置CD", () => state.props.onResetCd?.());
      break;
    case "test-voice":
      runAction(state, "试听", () => state.props.onTestVoice?.());
      break;
    case "open-box-calibration": {
      const open = state.props.onOpenBoxCalibration;
      if (!open) {
        setNotice(state, { text: "框选校准尚未接入", kind: "info" });
        break;
      }
      runAction(state, "打开框选校准", () => open());
      break;
    }
    default:
      break;
  }
}

function bindRoot(container: HTMLElement, root: HTMLElement): void {
  if (root.dataset.jmhBound === "1") return;
  root.dataset.jmhBound = "1";
  root.addEventListener("click", (event) => {
    const target = event.target;
    if (!(target instanceof Element)) return;
    const button = target.closest<HTMLButtonElement>("button[data-action]");
    if (!button || !root.contains(button)) return;
    const state = hudStates.get(container);
    if (!state) return;
    handleAction(state, button.dataset.action ?? "");
  });
  root.addEventListener("input", (event) => {
    const target = event.target;
    if (!(target instanceof HTMLInputElement) || target.dataset.role !== "volume-slider") return;
    const state = hudStates.get(container);
    if (!state) return;
    const pct = Math.max(0, Math.min(200, Math.round(Number(target.value) || 0)));
    const valEl = root.querySelector<HTMLElement>('[data-role="volume-val"]');
    if (valEl) valEl.textContent = `${pct}%`;
    void state.props.onChangeVolume?.(pct / 100, false);
  });
  root.addEventListener("change", (event) => {
    const target = event.target;
    const state = hudStates.get(container);
    if (!state) return;
    if (target instanceof HTMLInputElement && target.dataset.role === "volume-slider") {
      const pct = Math.max(0, Math.min(200, Math.round(Number(target.value) || 0)));
      void state.props.onChangeVolume?.(pct / 100, true);
      return;
    }
    if (target instanceof HTMLSelectElement && target.dataset.role === "row-class-select") {
      const slot = Number(target.dataset.slot ?? "-1");
      if (Number.isInteger(slot) && slot >= 0 && slot < MAX_MONITOR_SLOTS) {
        void state.props.onChangeRowClass?.(slot, target.value);
      }
    }
  });
}

function ensureRoot(container: HTMLElement, state: HudState): HTMLElement {
  const existing = container.querySelector<HTMLElement>(".jmh");
  if (existing) {
    state.root = existing;
    bindRoot(container, existing);
    return existing;
  }
  container.innerHTML = shellHtml();
  const root = container.querySelector<HTMLElement>(".jmh");
  if (!root) throw new Error("monitor hud root missing");
  state.root = root;
  bindRoot(container, root);
  return root;
}

function getOrCreateState(container: HTMLElement, props: MonitorHudProps): HudState {
  let state = hudStates.get(container);
  if (!state) {
    state = {
      props,
      collapsed: props.collapsed ?? false,
      lastPropCollapsed: props.collapsed,
      notice: null,
      root: null,
    };
    hudStates.set(container, state);
  }
  return state;
}

/**
 * 渲染 / 更新 JJC 实时 Buff 语音监控 HUD。
 * 可反复传入最新 status/config；组件内部保留折叠态与通知状态。
 */
export function renderMonitorHud(container: HTMLElement, props: MonitorHudProps): void {
  ensureStyle();
  const state = getOrCreateState(container, props);
  if (props.collapsed !== undefined && props.collapsed !== state.lastPropCollapsed) {
    state.collapsed = props.collapsed;
  }
  state.lastPropCollapsed = props.collapsed;
  state.props = props;
  ensureRoot(container, state);
  syncHud(state);
}
