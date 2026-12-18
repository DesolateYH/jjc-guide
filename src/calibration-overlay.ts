// 全屏 1:1 框选校准浮层：载入后端整屏截图，鼠标拖拽标定敌方 Buff 首格，并为每行绑定团队标记名。
// 仅由 main.ts 在窗口 URL 带 ?mode=calibration 时调用 mountCalibrationOverlay(root)。
//
// 约定：
// - 画布上所有坐标最终都归一化到原图 0..1 的 SlotRect { x, y, w, h }；
// - 截图按比例尽量铺满视口并居中（视口等于截图尺寸时即 1:1 像素映射）；
// - 每行只需框选 Buff 首格，并在顶部操作栏选择该行对应的团队标记（白云/小剑/斧头等）；
// - Buff 首格框选后，按 config.icon_gap_px / config.max_slots_per_row 在右侧绘制虚线网格预览，
//   网格位置与后端 monitor.rs 的像素切槽方式保持一致。

import { invoke } from "@tauri-apps/api/core";
import type { BuffMonitorConfig, SlotRect } from "./monitor-hud";

export type CalibrationFrame = {
  width: number;
  height: number;
  image_data_url: string;
  config: BuffMonitorConfig;
};

export const CALIBRATION_STYLE_ID = "jjc-calibration-style";

const OVERLAY_STYLE_ID = CALIBRATION_STYLE_ID;
const MAX_PLAYERS = 5;
const MIN_DRAG_PX = 4;
const ROOT_CLASS = "jjc-cal-root";
const MAX_SAVE_EDGE = 1 - 1e-6;

type PlayerCount = 3 | 5;
type NoticeKind = "info" | "ok" | "error";

type Target = {
  row: number;
  id: string;
  label: string;
};

type ConfigWithRowMarks = BuffMonitorConfig & { row_marks?: string[] };

type DragState = {
  pointerId: number;
  startNorm: { x: number; y: number };
  currentNorm: { x: number; y: number };
  startClientX: number;
  startClientY: number;
  active: boolean;
  target: Target;
};

type OverlayState = {
  playerCount: PlayerCount;
  rowMarks: string[];
  current: Target;
  barCollapsed: boolean;
  saving: boolean;
  cancelling: boolean;
  locked: boolean;
  drag: DragState | null;
};

type Elements = {
  bar: HTMLElement;
  barBody: HTMLElement;
  collapseBtn: HTMLButtonElement;
  summary: HTMLElement;
  countGroup: HTMLElement;
  targetsGroup: HTMLElement;
  clearBtn: HTMLButtonElement;
  clearAllBtn: HTMLButtonElement;
  saveBtn: HTMLButtonElement;
  cancelBtn: HTMLButtonElement;
  stage: HTMLElement;
  imageBox: HTMLElement;
  shot: HTMLImageElement;
  gridLayer: HTMLElement;
  rectLayer: HTMLElement;
  crossLayer: HTMLElement;
  guideV: HTMLElement;
  guideH: HTMLElement;
  previewLayer: HTMLElement;
  dragRect: HTMLElement;
  dragSize: HTMLElement;
  hintCurrent: HTMLElement;
  hintRes: HTMLElement;
  hintCursor: HTMLElement;
  toast: HTMLElement;
};

type OverlayHandle = {
  handleKey: (event: KeyboardEvent) => void;
  cleanup: () => void;
};

const MARK_OPTIONS: readonly string[] = [
  "白云",
  "小剑",
  "斧头",
  "钩子",
  "红鼓",
  "剪刀",
  "棒槌",
  "如意",
  "飞镖",
  "扇子",
];

const DEFAULT_ROW_MARKS = ["白云", "小剑", "斧头", "钩子", "红鼓"] as const;

const OVERLAY_HTML = `<div class="cal-stage" data-role="stage">
  <div class="cal-image-box" data-role="image-box">
    <img class="cal-shot" data-role="shot" alt="校准截图" draggable="false" />
    <div class="cal-layer cal-grid-layer" aria-hidden="true"></div>
    <div class="cal-layer cal-rect-layer" aria-hidden="true"></div>
    <div class="cal-layer cal-cross-layer" aria-hidden="true" hidden>
      <div class="cal-guide-v"></div>
      <div class="cal-guide-h"></div>
    </div>
    <div class="cal-layer cal-preview-layer" aria-hidden="true" hidden>
      <div class="cal-drag-rect"></div>
      <div class="cal-drag-size"></div>
    </div>
  </div>
</div>
<div class="cal-bar" data-role="bar" aria-label="框选校准工具栏">
  <div class="cal-bar-head">
    <span class="cal-title">敌方 Buff 框选校准</span>
    <div class="cal-seg" role="group" aria-label="对局人数">
      <button type="button" class="cal-seg-btn" data-count="3" aria-pressed="false" title="按 3 行 Buff 首格校准（3v3）">3人 (3v3)</button>
      <button type="button" class="cal-seg-btn" data-count="5" aria-pressed="false" title="按 5 行 Buff 首格校准（5v5）">5人 (5v5)</button>
    </div>
    <div class="cal-actions" role="group" aria-label="校准操作">
      <button type="button" class="cal-btn cal-btn-clear" data-action="clear-current" title="清除当前选中行的 Buff 首格框选">清除当前</button>
      <button type="button" class="cal-btn cal-btn-clear" data-action="clear-all" title="清空所有已框选的 Buff 首格">全部清空</button>
      <button type="button" class="cal-btn cal-btn-save" data-action="save" title="保存已框选的 Buff 首格与标记并关闭校准窗口">保存校准 (Enter)</button>
      <button type="button" class="cal-btn cal-btn-cancel" data-action="cancel" title="放弃本次校准并关闭校准窗口">取消 (Esc)</button>
    </div>
    <span class="cal-summary" data-role="summary" aria-live="polite"></span>
    <button type="button" class="cal-btn cal-collapse" data-action="toggle-bar" aria-expanded="true" title="收起工具栏">收起 ▲</button>
  </div>
  <div class="cal-bar-body">
    <div class="cal-targets" role="group" aria-label="Buff 首格框选目标与标记"></div>
  </div>
</div>
<div class="cal-hint">
  <span class="cal-hint-current" data-role="hint-current"></span>
  <span>在截图上按住左键拖拽框选当前行的 Buff 首格，松开自动进入下一未框选行</span>
  <span class="cal-hint-res" data-role="hint-res"></span>
  <span class="cal-hint-cursor" data-role="hint-cursor">光标 —</span>
</div>
<div class="cal-toast" data-role="toast" role="status" aria-live="polite" hidden></div>`;

const OVERLAY_STYLE = `
html.${ROOT_CLASS}, body.${ROOT_CLASS} {
  margin: 0;
  width: 100%;
  height: 100%;
  overflow: hidden;
  background: #05070b;
}

.cal {
  --cal-buff: #2dd4bf;
  --cal-buff-bright: #5eead4;
  --cal-accent: #60a5fa;
  position: fixed;
  inset: 0;
  overflow: hidden;
  background: #05070b;
  color: #e7ebf2;
  font-family: "Microsoft YaHei", "Segoe UI", sans-serif;
  font-size: 12px;
  line-height: 1.45;
  user-select: none;
  -webkit-user-select: none;
  -webkit-font-smoothing: antialiased;
}
.cal *,
.cal *::before,
.cal *::after { box-sizing: border-box; }
.cal [hidden] { display: none !important; }

.cal-stage {
  position: absolute;
  inset: 0;
  display: flex;
  align-items: center;
  justify-content: center;
  background: radial-gradient(120% 120% at 50% 45%, #0d1118 0%, #05070b 72%);
}
.cal-image-box {
  position: relative;
  flex: none;
  overflow: hidden;
  background: #000;
  cursor: crosshair;
  touch-action: none;
  box-shadow: 0 0 0 1px rgba(255, 255, 255, .08), 0 18px 60px rgba(0, 0, 0, .55);
}
.cal-image-box.is-dragging { cursor: crosshair; }
.cal-shot {
  display: block;
  width: 100%;
  height: 100%;
  pointer-events: none;
  user-select: none;
  -webkit-user-drag: none;
}
.cal-layer {
  position: absolute;
  inset: 0;
  overflow: hidden;
  pointer-events: none;
}

/* Buff 首格右侧的整行网格预览（淡色虚线，与后端像素切槽一致） */
.cal-grid-cell {
  position: absolute;
  border: 1px dashed rgba(94, 234, 212, .55);
  background: rgba(45, 212, 191, .07);
  border-radius: 2px;
}

/* 已框选的实线矩形与标签 */
.cal-rect {
  position: absolute;
  border: 2px solid var(--cal-buff);
  background: rgba(45, 212, 191, .10);
  border-radius: 2px;
  box-shadow: 0 0 0 1px rgba(0, 0, 0, .58), inset 0 0 0 1px rgba(0, 0, 0, .35);
}
.cal-rect.is-current {
  outline: 2px solid rgba(255, 255, 255, .92);
  outline-offset: 2px;
  box-shadow: 0 0 0 1px rgba(0, 0, 0, .65), 0 0 16px rgba(255, 255, 255, .28);
  z-index: 2;
}
.cal-tag {
  position: absolute;
  left: -2px;
  bottom: calc(100% + 3px);
  display: inline-flex;
  align-items: center;
  gap: 4px;
  max-width: none;
  padding: 1px 5px;
  background: rgba(6, 10, 14, .88);
  color: var(--cal-buff-bright);
  border: 1px solid rgba(45, 212, 191, .55);
  border-radius: 4px;
  font-size: 10.5px;
  line-height: 1.4;
  font-variant-numeric: tabular-nums;
  white-space: nowrap;
}
.cal-rect.is-current .cal-tag {
  background: rgba(10, 14, 20, .96);
  font-weight: 700;
}
.cal-rect.is-tag-above .cal-tag {
  left: -2px;
  right: auto;
  top: auto;
  bottom: calc(100% + 3px);
}
.cal-rect.is-tag-inside .cal-tag {
  top: 3px;
  bottom: auto;
  left: 4px;
  right: auto;
}
.cal-rect.is-tag-right .cal-tag {
  left: auto;
  right: -2px;
  top: auto;
  bottom: calc(100% + 3px);
}
.cal-rect.is-tag-inside.is-tag-right .cal-tag {
  top: 3px;
  right: 4px;
  bottom: auto;
  left: auto;
}

/* 十字辅助线 */
.cal-guide-v,
.cal-guide-h {
  position: absolute;
  background: rgba(255, 255, 255, .78);
  box-shadow: 0 0 0 1px rgba(0, 0, 0, .5);
}
.cal-guide-v { top: 0; bottom: 0; width: 1px; }
.cal-guide-h { left: 0; right: 0; height: 1px; }
.cal-image-box.is-dragging .cal-guide-v,
.cal-image-box.is-dragging .cal-guide-h {
  background: #7dd3fc;
  box-shadow: 0 0 0 1px rgba(0, 0, 0, .6);
}

/* 拖拽中的实时预览框与像素尺寸标签 */
.cal-drag-rect {
  position: absolute;
  border: 2px solid var(--cal-buff);
  background: rgba(45, 212, 191, .16);
  border-radius: 2px;
  box-shadow: 0 0 0 1px rgba(0, 0, 0, .62), inset 0 0 0 1px rgba(0, 0, 0, .35);
}
.cal-drag-size {
  position: absolute;
  padding: 2px 7px;
  background: rgba(8, 12, 18, .94);
  color: #f8fafc;
  border: 1px solid rgba(255, 255, 255, .3);
  border-radius: 5px;
  font-size: 11.5px;
  font-weight: 700;
  font-variant-numeric: tabular-nums;
  line-height: 1.4;
  white-space: nowrap;
  box-shadow: 0 3px 12px rgba(0, 0, 0, .5);
}
.cal-drag-size.is-buff {
  color: var(--cal-buff-bright);
  border-color: rgba(45, 212, 191, .7);
}

/* 顶部悬浮半透明工具栏 */
.cal-bar {
  position: absolute;
  top: 10px;
  left: 50%;
  transform: translateX(-50%);
  z-index: 20;
  display: flex;
  flex-direction: column;
  gap: 6px;
  width: max-content;
  max-width: calc(100vw - 20px);
  padding: 8px 10px;
  background: rgba(11, 15, 22, .84);
  border: 1px solid rgba(255, 255, 255, .14);
  border-radius: 12px;
  box-shadow: 0 10px 34px rgba(0, 0, 0, .5);
  backdrop-filter: blur(10px) saturate(1.15);
  -webkit-backdrop-filter: blur(10px) saturate(1.15);
}
.cal-bar-head {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 6px;
  min-width: 0;
}
.cal-title {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  color: #f1f5f9;
  font-size: 13px;
  font-weight: 700;
  letter-spacing: .02em;
  white-space: nowrap;
}
.cal-title::before {
  content: "";
  display: inline-block;
  width: 8px;
  height: 8px;
  border-radius: 2px;
  background: var(--cal-buff);
  box-shadow: 0 0 8px rgba(45, 212, 191, .8);
}
.cal-seg {
  display: inline-flex;
  gap: 2px;
  padding: 2px;
  background: rgba(255, 255, 255, .06);
  border: 1px solid rgba(255, 255, 255, .12);
  border-radius: 7px;
}
.cal-seg-btn {
  padding: 3px 8px;
  background: transparent;
  color: #aeb8c6;
  border: 0;
  border-radius: 5px;
  font: inherit;
  font-size: 11.5px;
  line-height: 1.35;
  white-space: nowrap;
  cursor: pointer;
}
.cal-seg-btn:hover:not(:disabled) {
  background: rgba(255, 255, 255, .08);
  color: #fff;
}
.cal-seg-btn.is-active {
  background: rgba(96, 165, 250, .24);
  color: #dbeafe;
  box-shadow: inset 0 0 0 1px rgba(147, 197, 253, .5);
  font-weight: 700;
}
.cal-seg-btn:focus-visible { outline: 2px solid #93c5fd; outline-offset: 1px; }
.cal-seg-btn:disabled { opacity: .45; cursor: default; }

.cal-actions {
  display: inline-flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 4px;
}
.cal-btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 4px;
  padding: 4px 9px;
  background: rgba(255, 255, 255, .06);
  color: #d7dee9;
  border: 1px solid rgba(255, 255, 255, .16);
  border-radius: 6px;
  font: inherit;
  font-size: 11.5px;
  line-height: 1.35;
  white-space: nowrap;
  cursor: pointer;
  transition: background-color .12s ease, border-color .12s ease, color .12s ease;
}
.cal-btn:hover:not(:disabled) {
  background: rgba(96, 165, 250, .18);
  border-color: rgba(147, 197, 253, .5);
  color: #f1f7ff;
}
.cal-btn:focus-visible { outline: 2px solid #93c5fd; outline-offset: 1px; }
.cal-btn:disabled { opacity: .45; cursor: default; }
.cal-btn-save {
  background: rgba(52, 211, 153, .18);
  border-color: rgba(52, 211, 153, .55);
  color: #d1fae5;
  font-weight: 700;
}
.cal-btn-save:hover:not(:disabled) {
  background: rgba(52, 211, 153, .3);
  border-color: #34d399;
  color: #fff;
}
.cal-collapse { padding: 3px 7px; font-size: 10.5px; color: #aeb8c6; }
.cal-summary {
  margin-left: auto;
  color: #9aa7b8;
  font-size: 10.5px;
  font-variant-numeric: tabular-nums;
  white-space: nowrap;
}
.cal-bar-body { min-width: 0; }
.cal-targets {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 4px 10px;
  min-width: 0;
}
.cal-player {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  padding: 2px 5px 2px 6px;
  background: rgba(255, 255, 255, .035);
  border: 1px solid rgba(255, 255, 255, .08);
  border-radius: 8px;
}
.cal-player-label {
  margin-right: 1px;
  color: #8f9bab;
  font-size: 10.5px;
  font-weight: 700;
  white-space: nowrap;
}
.cal-target { padding: 3px 8px; font-size: 11px; }
.cal-target.is-buff {
  color: #99f6e4;
  border-color: rgba(45, 212, 191, .42);
  background: rgba(45, 212, 191, .09);
}
.cal-target.is-buff:hover:not(:disabled) {
  background: rgba(45, 212, 191, .22);
  border-color: rgba(94, 234, 212, .8);
  color: #ecfeff;
}
.cal-target.is-buff.is-active {
  background: rgba(45, 212, 191, .28);
  border-color: #5eead4;
  color: #f0fdfa;
  box-shadow: 0 0 0 2px rgba(255, 255, 255, .88), 0 0 12px rgba(94, 234, 212, .35);
  font-weight: 700;
}
.cal-mark-select {
  height: 22px;
  padding: 0 4px;
  background: rgba(255, 255, 255, .06);
  color: #fde68a;
  border: 1px solid rgba(251, 191, 36, .38);
  border-radius: 5px;
  font: inherit;
  font-size: 11px;
  line-height: 1.3;
  cursor: pointer;
}
.cal-mark-select:hover:not(:disabled) {
  background: rgba(251, 191, 36, .14);
  border-color: rgba(252, 211, 77, .8);
}
.cal-mark-select:focus-visible { outline: 2px solid #93c5fd; outline-offset: 1px; }
.cal-mark-select:disabled { opacity: .45; cursor: default; }
.cal-mark-select option { color: #111827; background: #ffffff; }
.cal-check {
  display: none;
  color: #86efac;
  font-size: 11px;
  font-weight: 700;
  line-height: 1;
}
.cal-target.is-filled .cal-check { display: inline-flex; }
.cal-target.is-filled.is-buff { color: #ccfbf1; }

.cal-bar.is-collapsed {
  padding: 6px 9px;
  border-radius: 999px;
}
.cal-bar.is-collapsed .cal-seg,
.cal-bar.is-collapsed .cal-actions,
.cal-bar.is-collapsed .cal-bar-body { display: none; }
.cal-bar.is-collapsed .cal-summary { margin-left: 10px; }

/* 底部提示与浮动消息 */
.cal-hint {
  position: absolute;
  left: 50%;
  bottom: 10px;
  transform: translateX(-50%);
  z-index: 15;
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  justify-content: center;
  gap: 2px 10px;
  max-width: calc(100vw - 20px);
  padding: 5px 12px;
  background: rgba(8, 12, 18, .78);
  color: #b7c2d0;
  border: 1px solid rgba(255, 255, 255, .12);
  border-radius: 14px;
  font-size: 11px;
  backdrop-filter: blur(8px);
  -webkit-backdrop-filter: blur(8px);
  pointer-events: none;
}
.cal-hint strong { color: #f0f5fb; font-weight: 700; }
.cal-hint-current { color: #f0f5fb; font-weight: 700; }
.cal-hint-cursor {
  color: #93c5fd;
  font-variant-numeric: tabular-nums;
  white-space: nowrap;
}
.cal-hint-res { font-variant-numeric: tabular-nums; white-space: nowrap; }

.cal-toast {
  position: absolute;
  left: 50%;
  bottom: 58px;
  transform: translateX(-50%);
  z-index: 25;
  max-width: min(720px, calc(100vw - 24px));
  padding: 6px 12px;
  background: rgba(12, 18, 28, .94);
  color: #dbeafe;
  border: 1px solid rgba(147, 197, 253, .42);
  border-radius: 8px;
  font-size: 12px;
  line-height: 1.45;
  text-align: center;
  overflow-wrap: anywhere;
  box-shadow: 0 8px 24px rgba(0, 0, 0, .4);
  pointer-events: none;
}
.cal-toast.is-ok {
  color: #bbf7d0;
  border-color: rgba(74, 222, 128, .55);
}
.cal-toast.is-error {
  background: rgba(35, 12, 14, .95);
  color: #fecaca;
  border-color: rgba(248, 113, 113, .65);
}

/* 载入 / 错误占位 */
.cal-boot {
  position: absolute;
  inset: 0;
  z-index: 50;
  display: flex;
  align-items: center;
  justify-content: center;
  background: radial-gradient(120% 120% at 50% 45%, #0d1118 0%, #05070b 72%);
}
.cal-boot-card {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 8px;
  max-width: min(520px, calc(100vw - 40px));
  padding: 22px 26px;
  background: rgba(12, 16, 24, .92);
  border: 1px solid rgba(255, 255, 255, .14);
  border-radius: 14px;
  box-shadow: 0 16px 48px rgba(0, 0, 0, .5);
  text-align: center;
}
.cal-boot-title { color: #f1f5f9; font-size: 15px; font-weight: 700; }
.cal-boot-sub { color: #9aa7b8; font-size: 12px; overflow-wrap: anywhere; }
.cal-boot-card.is-error .cal-boot-title { color: #fecaca; }
.cal-boot-actions { display: flex; gap: 8px; margin-top: 6px; }
.cal-spinner {
  width: 26px;
  height: 26px;
  border: 3px solid rgba(255, 255, 255, .16);
  border-top-color: var(--cal-buff);
  border-radius: 50%;
  animation: cal-spin .8s linear infinite;
}
@keyframes cal-spin { to { transform: rotate(360deg); } }

@media (prefers-reduced-motion: reduce) {
  .cal-spinner { animation-duration: 2s; }
  .cal-btn, .cal-seg-btn { transition: none; }
}
`;

function ensureStyle(): void {
  if (typeof document === "undefined") return;
  if (document.getElementById(OVERLAY_STYLE_ID)) return;
  const style = document.createElement("style");
  style.id = OVERLAY_STYLE_ID;
  style.textContent = OVERLAY_STYLE;
  (document.head ?? document.documentElement).appendChild(style);
}

function clamp01(value: number): number {
  if (!Number.isFinite(value)) return 0;
  return Math.min(1, Math.max(0, value));
}

function errorText(err: unknown): string {
  return err instanceof Error ? err.message : String(err);
}

/** 将两个归一化角点整理为合法 SlotRect（x+w / y+h 严格不超过 1，规避 f32 舍入越界）。 */
function rectFromCorners(ax: number, ay: number, bx: number, by: number): SlotRect {
  const x0 = clamp01(Math.min(ax, bx));
  const y0 = clamp01(Math.min(ay, by));
  const x1 = clamp01(Math.max(ax, bx));
  const y1 = clamp01(Math.max(ay, by));
  const round6 = (value: number): number => Math.round(value * 1e6) / 1e6;
  let x = Math.min(MAX_SAVE_EDGE, round6(x0));
  let y = Math.min(MAX_SAVE_EDGE, round6(y0));
  let w = Math.max(0, round6(x1 - x0));
  let h = Math.max(0, round6(y1 - y0));
  if (x + w > MAX_SAVE_EDGE) {
    w = Math.max(0, Math.floor((MAX_SAVE_EDGE - x) * 1e6) / 1e6);
  }
  if (y + h > MAX_SAVE_EDGE) {
    h = Math.max(0, Math.floor((MAX_SAVE_EDGE - y) * 1e6) / 1e6);
  }
  return { x, y, w, h };
}

function sanitizeRect(raw: unknown): SlotRect | null {
  if (!raw || typeof raw !== "object") return null;
  const r = raw as Partial<SlotRect>;
  const x = Number(r.x);
  const y = Number(r.y);
  const w = Number(r.w);
  const h = Number(r.h);
  if (![x, y, w, h].every((value) => Number.isFinite(value))) return null;
  if (w <= 0 || h <= 0) return null;
  const x0 = clamp01(x);
  const y0 = clamp01(y);
  const x1 = clamp01(x + w);
  const y1 = clamp01(y + h);
  if (x1 - x0 <= 1e-6 || y1 - y0 <= 1e-6) return null;
  return rectFromCorners(x0, y0, x1, y1);
}

function isUsableRect(rect: SlotRect): boolean {
  return (
    Number.isFinite(rect.x) &&
    Number.isFinite(rect.y) &&
    Number.isFinite(rect.w) &&
    Number.isFinite(rect.h) &&
    rect.w > 0 &&
    rect.h > 0 &&
    rect.x >= 0 &&
    rect.y >= 0 &&
    rect.x + rect.w <= 1 &&
    rect.y + rect.h <= 1
  );
}

function toSaveRect(rect: SlotRect): SlotRect {
  return rectFromCorners(rect.x, rect.y, rect.x + rect.w, rect.y + rect.h);
}

function applyPercentRect(el: HTMLElement, rect: SlotRect): void {
  el.style.left = `${rect.x * 100}%`;
  el.style.top = `${rect.y * 100}%`;
  el.style.width = `${rect.w * 100}%`;
  el.style.height = `${rect.h * 100}%`;
}

function normalizeConfig(raw: unknown): ConfigWithRowMarks {
  const c = (raw && typeof raw === "object" ? raw : {}) as Partial<BuffMonitorConfig>;
  const numberOr = (value: unknown, fallback: number): number => {
    const n = Number(value);
    return Number.isFinite(n) ? n : fallback;
  };
  const intIn = (value: unknown, min: number, max: number, fallback: number): number => {
    return Math.min(max, Math.max(min, Math.round(numberOr(value, fallback))));
  };
  const rawRowMarks: unknown = (c as { row_marks?: unknown }).row_marks;
  const rowMarks = Array.isArray(rawRowMarks)
    ? rawRowMarks.map((item) => (typeof item === "string" ? item.trim() : ""))
    : [];
  return {
    enabled: c.enabled === true,
    fps: intIn(c.fps, 1, 15, 5),
    max_slots_per_row: intIn(c.max_slots_per_row, 1, 16, 8),
    icon_gap_px: intIn(c.icon_gap_px, 0, 64, 2),
    match_threshold: Math.min(1, Math.max(0, numberOr(c.match_threshold, 0.72))),
    buff_row_starts: Array.isArray(c.buff_row_starts) ? c.buff_row_starts : [],
    mark_slots: Array.isArray(c.mark_slots) ? c.mark_slots : [],
    row_marks: rowMarks,
  };
}

function validateFrame(raw: unknown): CalibrationFrame {
  if (!raw || typeof raw !== "object") throw new Error("后端返回的校准截图数据为空");
  const frame = raw as Partial<CalibrationFrame>;
  const width = Math.round(Number(frame.width));
  const height = Math.round(Number(frame.height));
  if (!Number.isFinite(width) || width <= 0 || !Number.isFinite(height) || height <= 0) {
    throw new Error("校准截图尺寸无效");
  }
  if (typeof frame.image_data_url !== "string" || frame.image_data_url.length === 0) {
    throw new Error("校准截图缺少 image_data_url");
  }
  return {
    width,
    height,
    image_data_url: frame.image_data_url,
    config: normalizeConfig(frame.config),
  };
}

function makeTarget(row: number, rowMarks: readonly string[]): Target {
  const mark = rowMarks[row] || DEFAULT_ROW_MARKS[row] || DEFAULT_ROW_MARKS[0];
  return { row, id: `buff:${row}`, label: `${row + 1}号位 ${mark} · Buff首格` };
}

function targetsForCount(count: PlayerCount, rowMarks: readonly string[]): Target[] {
  const list: Target[] = [];
  for (let row = 0; row < count; row++) {
    list.push(makeTarget(row, rowMarks));
  }
  return list;
}

function parseTargetId(
  id: string,
  count: PlayerCount,
  rowMarks: readonly string[]
): Target | null {
  const [kindRaw, rowRaw] = id.split(":");
  if (kindRaw !== "buff") return null;
  const row = Number(rowRaw);
  if (!Number.isInteger(row) || row < 0 || row >= count) return null;
  return makeTarget(row, rowMarks);
}

function setupOverlay(root: HTMLElement, frame: CalibrationFrame): OverlayHandle {
  const fw = frame.width;
  const fh = frame.height;
  const config = frame.config;

  const q = <T extends Element>(selector: string): T => {
    const el = root.querySelector<T>(selector);
    if (!el) throw new Error(`校准浮层缺少元素：${selector}`);
    return el;
  };

  const els: Elements = {
    bar: q<HTMLElement>(".cal-bar"),
    barBody: q<HTMLElement>(".cal-bar-body"),
    collapseBtn: q<HTMLButtonElement>(".cal-collapse"),
    summary: q<HTMLElement>(".cal-summary"),
    countGroup: q<HTMLElement>(".cal-seg"),
    targetsGroup: q<HTMLElement>(".cal-targets"),
    clearBtn: q<HTMLButtonElement>('[data-action="clear-current"]'),
    clearAllBtn: q<HTMLButtonElement>('[data-action="clear-all"]'),
    saveBtn: q<HTMLButtonElement>('[data-action="save"]'),
    cancelBtn: q<HTMLButtonElement>('[data-action="cancel"]'),
    stage: q<HTMLElement>(".cal-stage"),
    imageBox: q<HTMLElement>(".cal-image-box"),
    shot: q<HTMLImageElement>(".cal-shot"),
    gridLayer: q<HTMLElement>(".cal-grid-layer"),
    rectLayer: q<HTMLElement>(".cal-rect-layer"),
    crossLayer: q<HTMLElement>(".cal-cross-layer"),
    guideV: q<HTMLElement>(".cal-guide-v"),
    guideH: q<HTMLElement>(".cal-guide-h"),
    previewLayer: q<HTMLElement>(".cal-preview-layer"),
    dragRect: q<HTMLElement>(".cal-drag-rect"),
    dragSize: q<HTMLElement>(".cal-drag-size"),
    hintCurrent: q<HTMLElement>('[data-role="hint-current"]'),
    hintRes: q<HTMLElement>('[data-role="hint-res"]'),
    hintCursor: q<HTMLElement>('[data-role="hint-cursor"]'),
    toast: q<HTMLElement>('[data-role="toast"]'),
  };

  els.shot.src = frame.image_data_url;
  els.shot.draggable = false;

  const buffRects: Array<SlotRect | null> = [];
  for (let row = 0; row < MAX_PLAYERS; row++) {
    buffRects.push(sanitizeRect(frame.config.buff_row_starts?.[row]));
  }

  const configuredMarks = (frame.config as ConfigWithRowMarks).row_marks ?? [];
  const rowMarks: string[] = [];
  for (let row = 0; row < MAX_PLAYERS; row++) {
    const configured = typeof configuredMarks[row] === "string" ? configuredMarks[row].trim() : "";
    rowMarks.push(configured || DEFAULT_ROW_MARKS[row] || DEFAULT_ROW_MARKS[0]);
  }

  const existingRows = Array.isArray(frame.config.buff_row_starts)
    ? frame.config.buff_row_starts.length
    : 0;
  const initialCount: PlayerCount = existingRows > 3 ? 5 : 3;
  const initialOrder = targetsForCount(initialCount, rowMarks);
  const firstMissing = initialOrder.find((t) => buffRects[t.row] === null);
  const state: OverlayState = {
    playerCount: initialCount,
    rowMarks,
    current: firstMissing ?? initialOrder[0] ?? makeTarget(0, rowMarks),
    barCollapsed: false,
    saving: false,
    cancelling: false,
    locked: false,
    drag: null,
  };

  let toastTimer: number | null = null;
  let resizeObserver: ResizeObserver | null = null;
  let renderedCount: PlayerCount | null = null;
  let cleaned = false;

  const isBusy = (): boolean => state.saving || state.cancelling || state.locked;

  function showToast(message: string, kind: NoticeKind = "info", ttlMs?: number): void {
    if (cleaned) return;
    if (toastTimer !== null) {
      window.clearTimeout(toastTimer);
      toastTimer = null;
    }
    const ttl = ttlMs ?? (kind === "error" ? 5000 : 2600);
    els.toast.textContent = message;
    els.toast.className = `cal-toast is-${kind}`;
    els.toast.setAttribute("aria-live", kind === "error" ? "assertive" : "polite");
    els.toast.hidden = false;
    toastTimer = window.setTimeout(() => {
      toastTimer = null;
      els.toast.hidden = true;
    }, ttl);
  }

  function layoutImage(): void {
    const availW = Math.max(1, els.stage.clientWidth);
    const availH = Math.max(1, els.stage.clientHeight);
    const scale = Math.min(availW / fw, availH / fh);
    const displayW = Math.max(1, fw * scale);
    const displayH = Math.max(1, fh * scale);
    els.imageBox.style.width = `${displayW}px`;
    els.imageBox.style.height = `${displayH}px`;
    els.hintRes.textContent = `截图 ${fw}×${fh} · 显示 ${Math.round(scale * 100)}%`;
  }

  function handleResize(): void {
    layoutImage();
    renderCanvas();
  }

  function pointerToNorm(clientX: number, clientY: number): { x: number; y: number } {
    const bounds = els.imageBox.getBoundingClientRect();
    if (bounds.width <= 0 || bounds.height <= 0) return { x: 0, y: 0 };
    return {
      x: clamp01((clientX - bounds.left) / bounds.width),
      y: clamp01((clientY - bounds.top) / bounds.height),
    };
  }

  function isInsideImage(clientX: number, clientY: number): boolean {
    const bounds = els.imageBox.getBoundingClientRect();
    return (
      clientX >= bounds.left &&
      clientX <= bounds.right &&
      clientY >= bounds.top &&
      clientY <= bounds.bottom
    );
  }

  function updateCursorReadout(norm: { x: number; y: number } | null): void {
    if (!norm) {
      els.hintCursor.textContent = "光标 —";
      return;
    }
    const px = Math.max(0, Math.min(fw - 1, Math.round(norm.x * fw)));
    const py = Math.max(0, Math.min(fh - 1, Math.round(norm.y * fh)));
    els.hintCursor.textContent = `光标 ${px}, ${py} px`;
  }

  function positionGuides(x: number, y: number): void {
    els.guideV.style.left = `${clamp01(x) * 100}%`;
    els.guideH.style.top = `${clamp01(y) * 100}%`;
    els.crossLayer.hidden = false;
  }

  function hideCrosshair(): void {
    els.crossLayer.hidden = true;
  }

  function hideDragPreview(): void {
    els.previewLayer.hidden = true;
    els.imageBox.classList.remove("is-dragging");
  }

  function appendGridPreview(rect: SlotRect): void {
    const gapPx = Math.max(0, Math.round(config.icon_gap_px));
    const maxSlots = Math.max(1, Math.round(config.max_slots_per_row));
    if (maxSlots <= 1) return;
    // 与后端 monitor.rs 的切槽方式对齐：起点/宽高先取整到截图像素，步长 = 单格宽 + icon_gap_px。
    const startX = Math.round(rect.x * fw);
    const startY = Math.round(rect.y * fh);
    const cellW = Math.max(1, Math.round(rect.w * fw));
    const cellH = Math.max(1, Math.round(rect.h * fh));
    const step = cellW + gapPx;
    const frag = document.createDocumentFragment();
    for (let slot = 1; slot < maxSlots; slot++) {
      const cellX = startX + step * slot;
      if (cellX >= fw) break;
      const cell = document.createElement("div");
      cell.className = "cal-grid-cell";
      cell.dataset.slot = String(slot + 1);
      cell.style.left = `${(cellX / fw) * 100}%`;
      cell.style.top = `${(startY / fh) * 100}%`;
      cell.style.width = `${(cellW / fw) * 100}%`;
      cell.style.height = `${(cellH / fh) * 100}%`;
      frag.appendChild(cell);
    }
    els.gridLayer.appendChild(frag);
  }

  function makeRectElement(rect: SlotRect, row: number, isCurrent: boolean): HTMLElement {
    const el = document.createElement("div");
    el.className = `cal-rect${isCurrent ? " is-current" : ""}`;
    applyPercentRect(el, rect);
    // 标签避让：默认在上方；空间不够时回退到框内，靠右时右对齐，避免被画布边缘裁掉。
    const boxW = els.imageBox.clientWidth || fw;
    const boxH = els.imageBox.clientHeight || fh;
    const leftPx = rect.x * boxW;
    const topPx = rect.y * boxH;
    if (topPx < 28) el.classList.add("is-tag-inside");
    else el.classList.add("is-tag-above");
    if (boxW - leftPx < 130) el.classList.add("is-tag-right");
    const tag = document.createElement("span");
    tag.className = "cal-tag";
    const pxW = Math.max(1, Math.round(rect.w * fw));
    const pxH = Math.max(1, Math.round(rect.h * fh));
    const mark = state.rowMarks[row] || DEFAULT_ROW_MARKS[row] || DEFAULT_ROW_MARKS[0];
    tag.textContent = `${mark} · Buff首格 · ${pxW}×${pxH}px`;
    el.appendChild(tag);
    return el;
  }

  function renderCanvas(): void {
    els.gridLayer.textContent = "";
    els.rectLayer.textContent = "";
    const normal: HTMLElement[] = [];
    const current: HTMLElement[] = [];
    for (let row = 0; row < state.playerCount; row++) {
      const buffRect = buffRects[row];
      if (!buffRect) continue;
      appendGridPreview(buffRect);
      const isCurrent = state.current.row === row;
      const el = makeRectElement(buffRect, row, isCurrent);
      if (isCurrent) current.push(el);
      else normal.push(el);
    }
    for (const el of normal) els.rectLayer.appendChild(el);
    for (const el of current) els.rectLayer.appendChild(el);
  }

  function syncCountButtons(): void {
    els.countGroup.querySelectorAll<HTMLButtonElement>("[data-count]").forEach((btn) => {
      const count: PlayerCount = Number(btn.dataset.count) === 5 ? 5 : 3;
      const active = count === state.playerCount;
      btn.classList.toggle("is-active", active);
      btn.setAttribute("aria-pressed", String(active));
      btn.disabled = isBusy();
    });
  }

  function buildTargetButton(target: Target): HTMLButtonElement {
    const btn = document.createElement("button");
    btn.type = "button";
    btn.className = "cal-btn cal-target is-buff";
    btn.dataset.targetId = target.id;
    btn.setAttribute("aria-pressed", "false");
    const text = document.createElement("span");
    text.className = "cal-target-text";
    text.textContent = "Buff首格";
    const check = document.createElement("span");
    check.className = "cal-check";
    check.setAttribute("aria-hidden", "true");
    check.textContent = "✓";
    btn.append(text, check);
    return btn;
  }

  function buildMarkSelect(row: number): HTMLSelectElement {
    const select = document.createElement("select");
    select.className = "cal-mark-select";
    select.dataset.row = String(row);
    const options: string[] = [...MARK_OPTIONS];
    const current = state.rowMarks[row] || DEFAULT_ROW_MARKS[row] || DEFAULT_ROW_MARKS[0];
    if (!options.includes(current)) options.unshift(current);
    for (const mark of options) {
      const option = document.createElement("option");
      option.value = mark;
      option.textContent = mark;
      select.appendChild(option);
    }
    select.value = current;
    return select;
  }

  function renderTargetButtons(): void {
    renderedCount = state.playerCount;
    els.targetsGroup.textContent = "";
    const frag = document.createDocumentFragment();
    for (let row = 0; row < state.playerCount; row++) {
      const group = document.createElement("div");
      group.className = "cal-player";
      group.dataset.row = String(row);
      const label = document.createElement("span");
      label.className = "cal-player-label";
      label.textContent = `${row + 1}号位`;
      group.appendChild(label);
      group.appendChild(buildTargetButton(makeTarget(row, state.rowMarks)));
      group.appendChild(buildMarkSelect(row));
      frag.appendChild(group);
    }
    els.targetsGroup.appendChild(frag);
  }

  function syncTargetButtons(): void {
    if (renderedCount !== state.playerCount) renderTargetButtons();
    els.targetsGroup.querySelectorAll<HTMLButtonElement>(".cal-target").forEach((btn) => {
      const target = parseTargetId(btn.dataset.targetId ?? "", state.playerCount, state.rowMarks);
      if (!target) return;
      const filled = buffRects[target.row] !== null;
      const active = state.current.row === target.row;
      btn.classList.toggle("is-filled", filled);
      btn.classList.toggle("is-active", active);
      btn.setAttribute("aria-pressed", String(active));
      btn.setAttribute(
        "aria-label",
        `${target.label}${filled ? "，已框选" : "，未框选"}${active ? "，当前目标" : ""}`
      );
      btn.title = active ? `当前目标：${target.label}` : `选择 ${target.label} 进行框选`;
      btn.disabled = isBusy();
    });
    els.targetsGroup.querySelectorAll<HTMLSelectElement>(".cal-mark-select").forEach((select) => {
      const row = Number(select.dataset.row);
      if (!Number.isInteger(row) || row < 0 || row >= state.playerCount) return;
      const mark = state.rowMarks[row];
      if (select.value !== mark) select.value = mark;
      select.disabled = isBusy();
      select.setAttribute("aria-label", `${row + 1}号位标记：${mark}`);
      select.title = `选择 ${row + 1}号位的团队标记（当前：${mark}）`;
    });
  }

  function setRowMark(row: number, raw: string): void {
    if (isBusy()) return;
    if (!Number.isInteger(row) || row < 0 || row >= state.playerCount) return;
    const mark = raw.trim();
    if (!mark || !MARK_OPTIONS.includes(mark)) return;
    if (state.rowMarks[row] === mark) return;
    state.rowMarks[row] = mark;
    state.current = makeTarget(state.current.row, state.rowMarks);
    syncAll();
  }

  function syncBar(): void {
    els.bar.classList.toggle("is-collapsed", state.barCollapsed);
    els.barBody.hidden = state.barCollapsed;
    els.collapseBtn.textContent = state.barCollapsed ? "展开 ▼" : "收起 ▲";
    els.collapseBtn.title = state.barCollapsed ? "展开工具栏" : "收起工具栏";
    els.collapseBtn.setAttribute("aria-label", state.barCollapsed ? "展开工具栏" : "收起工具栏");
    els.collapseBtn.setAttribute("aria-expanded", String(!state.barCollapsed));
  }

  function syncSummary(): void {
    const targets = targetsForCount(state.playerCount, state.rowMarks);
    const current = makeTarget(state.current.row, state.rowMarks);
    const filled = targets.filter((t) => buffRects[t.row] !== null).length;
    const currentFilled = buffRects[current.row] !== null;
    els.summary.textContent = `当前：${current.label}${currentFilled ? "（已框选）" : ""} · 已框选 ${filled}/${targets.length}`;
    els.hintCurrent.textContent = `当前：${current.label}`;
  }

  function syncControls(): void {
    const busy = isBusy();
    els.saveBtn.disabled = busy;
    els.cancelBtn.disabled = busy;
    els.clearBtn.disabled = busy;
    els.clearAllBtn.disabled = busy;
  }

  function syncAll(): void {
    syncCountButtons();
    syncTargetButtons();
    syncBar();
    syncSummary();
    syncControls();
    renderCanvas();
  }

  function nextUnfilledTarget(fromRow: number): Target | null {
    const order = targetsForCount(state.playerCount, state.rowMarks);
    const index = order.findIndex((t) => t.row === fromRow);
    const start = index < 0 ? 0 : index + 1;
    for (let step = 0; step < order.length; step++) {
      const candidate = order[(start + step) % order.length];
      if (buffRects[candidate.row] === null) return candidate;
    }
    return null;
  }

  function commitRect(target: Target, rect: SlotRect): void {
    buffRects[target.row] = rect;
    const recorded = makeTarget(target.row, state.rowMarks);
    const next = nextUnfilledTarget(target.row);
    state.current = next ?? recorded;
    syncAll();
    if (next) {
      showToast(`已记录 ${recorded.label} → 下一目标：${next.label}`, "info");
    } else {
      const total = targetsForCount(state.playerCount, state.rowMarks).length;
      showToast(`已记录 ${recorded.label}（${total} 行已全部框选，按 Enter 保存）`, "ok", 3600);
    }
  }

  function selectTarget(id: string): void {
    if (isBusy()) return;
    const target = parseTargetId(id, state.playerCount, state.rowMarks);
    if (!target) return;
    if (state.current.row === target.row) return;
    state.current = target;
    syncAll();
  }

  function setPlayerCount(next: PlayerCount): void {
    if (isBusy() || state.playerCount === next) return;
    state.playerCount = next;
    if (state.current.row >= next) {
      const order = targetsForCount(next, state.rowMarks);
      state.current =
        order.find((t) => buffRects[t.row] === null) ?? order[0] ?? makeTarget(0, state.rowMarks);
    } else {
      state.current = makeTarget(state.current.row, state.rowMarks);
    }
    abortDrag();
    syncAll();
  }

  function clearCurrent(): void {
    if (isBusy()) return;
    const target = makeTarget(state.current.row, state.rowMarks);
    if (buffRects[target.row] === null) {
      showToast(`当前目标「${target.label}」尚未框选`, "info");
      return;
    }
    buffRects[target.row] = null;
    syncAll();
    showToast(`已清除 ${target.label} 的框选`, "info");
  }

  function clearAll(): void {
    if (isBusy()) return;
    let cleared = 0;
    for (let row = 0; row < MAX_PLAYERS; row++) {
      if (buffRects[row] !== null) {
        buffRects[row] = null;
        cleared++;
      }
    }
    if (cleared === 0) {
      showToast("当前没有已框选的 Buff 首格", "info");
      return;
    }
    syncAll();
    showToast(`已清空全部 ${cleared} 个 Buff 首格框选`, "info");
  }

  function renderDragPreview(drag: DragState): void {
    const rect = rectFromCorners(
      drag.startNorm.x,
      drag.startNorm.y,
      drag.currentNorm.x,
      drag.currentNorm.y
    );
    els.previewLayer.hidden = false;
    els.imageBox.classList.add("is-dragging");
    els.dragRect.className = "cal-drag-rect";
    applyPercentRect(els.dragRect, rect);
    const widthPx = Math.max(0, Math.round(rect.w * fw));
    const heightPx = Math.max(0, Math.round(rect.h * fh));
    els.dragSize.className = "cal-drag-size is-buff";
    els.dragSize.textContent = `${widthPx} × ${heightPx} px`;
    positionGuides(drag.currentNorm.x, drag.currentNorm.y);

    // 尺寸标签跟随光标并自动翻转到画布内侧，避免超出截图边界。
    const bounds = els.imageBox.getBoundingClientRect();
    const px = drag.currentNorm.x * bounds.width;
    const py = drag.currentNorm.y * bounds.height;
    const badgeW = els.dragSize.offsetWidth || 120;
    const badgeH = els.dragSize.offsetHeight || 24;
    let bx = px + 14;
    let by = py + 16;
    if (bx + badgeW > bounds.width - 6) bx = px - badgeW - 14;
    if (by + badgeH > bounds.height - 6) by = py - badgeH - 14;
    bx = Math.max(6, Math.min(Math.max(6, bounds.width - badgeW - 6), bx));
    by = Math.max(6, Math.min(Math.max(6, bounds.height - badgeH - 6), by));
    els.dragSize.style.left = `${bx}px`;
    els.dragSize.style.top = `${by}px`;
  }

  function abortDrag(): void {
    const drag = state.drag;
    if (!drag) return;
    state.drag = null;
    try {
      els.imageBox.releasePointerCapture(drag.pointerId);
    } catch {
      // 指针已释放或未捕获。
    }
    els.imageBox.classList.remove("is-dragging");
    hideDragPreview();
    hideCrosshair();
    updateCursorReadout(null);
  }

  function onPointerDown(event: PointerEvent): void {
    if (isBusy() || state.drag) return;
    if (event.pointerType === "mouse" && event.button !== 0) return;
    if (!event.isPrimary) return;
    event.preventDefault();
    const active = document.activeElement;
    if (active instanceof HTMLElement) active.blur();
    const start = pointerToNorm(event.clientX, event.clientY);
    state.drag = {
      pointerId: event.pointerId,
      startNorm: start,
      currentNorm: start,
      startClientX: event.clientX,
      startClientY: event.clientY,
      active: false,
      target: state.current,
    };
    try {
      els.imageBox.setPointerCapture(event.pointerId);
    } catch {
      // 某些环境不支持指针捕获，window 上的指针事件仍可兜底（此处保留默认行为）。
    }
    hideDragPreview();
    positionGuides(start.x, start.y);
    updateCursorReadout(start);
  }

  function onPointerMove(event: PointerEvent): void {
    const drag = state.drag;
    if (drag) {
      if (event.pointerId !== drag.pointerId) return;
      const norm = pointerToNorm(event.clientX, event.clientY);
      drag.currentNorm = norm;
      if (!drag.active) {
        const dx = event.clientX - drag.startClientX;
        const dy = event.clientY - drag.startClientY;
        if (Math.hypot(dx, dy) >= MIN_DRAG_PX) drag.active = true;
      }
      if (drag.active) renderDragPreview(drag);
      else positionGuides(norm.x, norm.y);
      updateCursorReadout(norm);
      return;
    }
    const norm = pointerToNorm(event.clientX, event.clientY);
    positionGuides(norm.x, norm.y);
    updateCursorReadout(norm);
  }

  function onPointerUp(event: PointerEvent): void {
    const drag = state.drag;
    if (!drag || event.pointerId !== drag.pointerId) return;
    state.drag = null;
    try {
      els.imageBox.releasePointerCapture(event.pointerId);
    } catch {
      // 忽略释放失败。
    }
    els.imageBox.classList.remove("is-dragging");
    hideDragPreview();
    const norm = pointerToNorm(event.clientX, event.clientY);
    const moved = Math.hypot(event.clientX - drag.startClientX, event.clientY - drag.startClientY);
    const wasDrag = drag.active || moved >= MIN_DRAG_PX;
    if (!wasDrag) {
      // 未达到拖拽阈值，视为普通点击：不覆盖已有框选，只保留悬停十字线。
      if (isInsideImage(event.clientX, event.clientY)) {
        positionGuides(norm.x, norm.y);
        updateCursorReadout(norm);
      } else {
        hideCrosshair();
        updateCursorReadout(null);
      }
      return;
    }
    const rect = rectFromCorners(drag.startNorm.x, drag.startNorm.y, norm.x, norm.y);
    if (isInsideImage(event.clientX, event.clientY)) {
      positionGuides(norm.x, norm.y);
      updateCursorReadout(norm);
    } else {
      hideCrosshair();
      updateCursorReadout(null);
    }
    if (!isUsableRect(rect)) {
      showToast("拖拽范围过小，未记录本次框选", "info");
      return;
    }
    commitRect(drag.target, rect);
  }

  function onPointerCancel(event: PointerEvent): void {
    const drag = state.drag;
    if (!drag || event.pointerId !== drag.pointerId) return;
    abortDrag();
  }

  function onLostPointerCapture(event: PointerEvent): void {
    const drag = state.drag;
    if (!drag || event.pointerId !== drag.pointerId) return;
    abortDrag();
  }

  function onPointerLeave(_event: PointerEvent): void {
    if (state.drag) return;
    hideCrosshair();
    updateCursorReadout(null);
  }

  function onWindowBlur(): void {
    if (state.drag) abortDrag();
  }

  function onContextMenu(event: Event): void {
    event.preventDefault();
  }

  function onToolbarClick(event: MouseEvent): void {
    const target = event.target;
    if (!(target instanceof Element)) return;
    const button = target.closest<HTMLButtonElement>("button");
    if (!button || !els.bar.contains(button) || button.disabled) return;
    if (button.dataset.count !== undefined) {
      setPlayerCount(Number(button.dataset.count) === 5 ? 5 : 3);
      return;
    }
    if (button.dataset.targetId !== undefined) {
      selectTarget(button.dataset.targetId);
      return;
    }
    switch (button.dataset.action) {
      case "toggle-bar":
        state.barCollapsed = !state.barCollapsed;
        syncBar();
        break;
      case "clear-current":
        clearCurrent();
        break;
      case "clear-all":
        clearAll();
        break;
      case "save":
        void handleSave();
        break;
      case "cancel":
        void handleCancel();
        break;
      default:
        break;
    }
  }

  function onToolbarChange(event: Event): void {
    const target = event.target;
    if (!(target instanceof HTMLSelectElement)) return;
    if (!target.classList.contains("cal-mark-select")) return;
    if (!els.bar.contains(target) || target.disabled) return;
    const row = Number(target.dataset.row);
    if (!Number.isInteger(row)) return;
    setRowMark(row, target.value);
  }

  async function handleSave(): Promise<void> {
    if (isBusy() || state.drag) return;
    const buffRowStarts: SlotRect[] = [];
    const rowMarks: string[] = [];
    for (let row = 0; row < state.playerCount; row++) {
      const buff = buffRects[row];
      if (!buff) continue;
      const buffOut = toSaveRect(buff);
      if (!isUsableRect(buffOut)) {
        showToast(`第 ${row + 1} 行 Buff 首格坐标无效，请重新框选`, "error");
        return;
      }
      buffRowStarts.push(buffOut);
      rowMarks.push(state.rowMarks[row]);
    }
    if (buffRowStarts.length === 0) {
      const order = targetsForCount(state.playerCount, state.rowMarks);
      const firstMissing = order.find((t) => buffRects[t.row] === null) ?? order[0];
      if (firstMissing) {
        state.current = firstMissing;
        syncAll();
        showToast(`请至少框选 1 个 Buff 首格（已定位到 ${firstMissing.label}）`, "error", 5000);
      } else {
        showToast("请至少框选 1 个 Buff 首格", "error", 5000);
      }
      return;
    }
    state.saving = true;
    syncAll();
    showToast("正在保存校准…", "info", 8000);
    try {
      await invoke("finish_buff_calibration", { buffRowStarts, rowMarks });
      if (cleaned) return;
      state.saving = false;
      state.locked = true;
      syncAll();
      showToast("校准已保存，正在关闭校准窗口…", "ok", 8000);
    } catch (err) {
      if (cleaned) return;
      state.saving = false;
      syncAll();
      showToast(`保存失败：${errorText(err)}`, "error", 6000);
    }
  }

  async function handleCancel(): Promise<void> {
    if (isBusy()) return;
    if (state.drag) {
      abortDrag();
      showToast("已取消本次拖拽（再次按 Esc 关闭校准窗口）", "info");
      return;
    }
    state.cancelling = true;
    syncAll();
    showToast("正在取消校准…", "info", 8000);
    try {
      await invoke("cancel_buff_calibration");
      if (cleaned) return;
      state.cancelling = false;
      state.locked = true;
      syncAll();
      showToast("已取消校准，正在关闭校准窗口…", "info", 8000);
    } catch (err) {
      if (cleaned) return;
      state.cancelling = false;
      syncAll();
      showToast(`取消失败：${errorText(err)}`, "error", 6000);
    }
  }

  function handleKey(event: KeyboardEvent): void {
    if (cleaned || event.defaultPrevented) return;
    if (event.ctrlKey || event.metaKey || event.altKey) return;
    if (event.key === "Enter") {
      event.preventDefault();
      if (event.repeat) return;
      if (state.drag) return;
      void handleSave();
      return;
    }
    if (event.key === "Escape" || event.key === "Esc") {
      event.preventDefault();
      if (event.repeat) return;
      void handleCancel();
    }
  }

  function onImageError(): void {
    showToast("校准截图加载失败，请检查后端返回的 image_data_url", "error", 8000);
  }

  els.bar.addEventListener("click", onToolbarClick);
  els.bar.addEventListener("change", onToolbarChange);
  els.imageBox.addEventListener("pointerdown", onPointerDown);
  els.imageBox.addEventListener("pointermove", onPointerMove);
  els.imageBox.addEventListener("pointerup", onPointerUp);
  els.imageBox.addEventListener("pointercancel", onPointerCancel);
  els.imageBox.addEventListener("pointerleave", onPointerLeave);
  els.imageBox.addEventListener("lostpointercapture", onLostPointerCapture);
  els.shot.addEventListener("error", onImageError);
  root.addEventListener("contextmenu", onContextMenu);
  window.addEventListener("blur", onWindowBlur);
  window.addEventListener("resize", handleResize);
  if (typeof ResizeObserver !== "undefined") {
    resizeObserver = new ResizeObserver(() => handleResize());
    resizeObserver.observe(els.stage);
  }

  layoutImage();
  syncAll();

  return {
    handleKey,
    cleanup(): void {
      if (cleaned) return;
      cleaned = true;
      if (toastTimer !== null) {
        window.clearTimeout(toastTimer);
        toastTimer = null;
      }
      resizeObserver?.disconnect();
      resizeObserver = null;
      window.removeEventListener("blur", onWindowBlur);
      window.removeEventListener("resize", handleResize);
    },
  };
}

let activeCleanup: (() => void) | null = null;

/**
 * 挂载全屏框选校准浮层。
 * 调用方（main.ts）在 `?mode=calibration` 时调用；Promise 在首帧截图载入并渲染完成后 resolve
 * （若载入失败则展示可重试的错误卡片后 resolve，不向调用方抛出未处理异常）。
 */
export async function mountCalibrationOverlay(root: HTMLElement): Promise<void> {
  activeCleanup?.();
  activeCleanup = null;
  ensureStyle();
  document.documentElement.classList.add(ROOT_CLASS);
  document.body.classList.add(ROOT_CLASS);

  let disposed = false;
  let overlayHandle: OverlayHandle | null = null;
  let bootError = false;
  let retryInFlight = false;
  let bootCancelling = false;
  let bootCancelled = false;
  let bootPendingCancel = false;

  const cleanup = (): void => {
    if (disposed) return;
    disposed = true;
    window.removeEventListener("keydown", onKeyDown);
    overlayHandle?.cleanup();
    overlayHandle = null;
    root.innerHTML = "";
    document.documentElement.classList.remove(ROOT_CLASS);
    document.body.classList.remove(ROOT_CLASS);
    if (activeCleanup === cleanup) activeCleanup = null;
  };
  activeCleanup = cleanup;

  const makeBootCard = (html: string): { card: HTMLElement; mount: () => void } => {
    root.innerHTML = "";
    const container = document.createElement("div");
    container.className = "cal";
    container.innerHTML = html;
    return {
      card: container,
      mount: () => {
        root.appendChild(container);
      },
    };
  };

  const showLoading = (): void => {
    bootError = false;
    bootPendingCancel = false;
    const view = makeBootCard(`<div class="cal-boot" role="status" aria-live="polite">
      <div class="cal-boot-card">
        <div class="cal-spinner" aria-hidden="true"></div>
        <div class="cal-boot-title">正在载入校准截图…</div>
        <div class="cal-boot-sub">读取当前屏幕画面与 Buff 监控配置</div>
      </div>
    </div>`);
    view.mount();
  };

  const showError = (message: string): void => {
    bootError = true;
    const view = makeBootCard(`<div class="cal-boot">
      <div class="cal-boot-card is-error" role="alert">
        <div class="cal-boot-title">无法载入校准截图</div>
        <div class="cal-boot-sub" data-role="error-text"></div>
        <div class="cal-boot-actions">
          <button type="button" class="cal-btn cal-btn-save" data-action="retry">重试 (Enter)</button>
          <button type="button" class="cal-btn" data-action="cancel">取消 (Esc)</button>
        </div>
      </div>
    </div>`);
    const textEl = view.card.querySelector<HTMLElement>('[data-role="error-text"]');
    if (textEl) textEl.textContent = message;
    view.card
      .querySelector<HTMLButtonElement>('[data-action="retry"]')
      ?.addEventListener("click", () => void load());
    view.card
      .querySelector<HTMLButtonElement>('[data-action="cancel"]')
      ?.addEventListener("click", () => void cancelFromBoot());
    view.mount();
  };

  const showCancelledBoot = (): void => {
    bootError = true;
    const view = makeBootCard(`<div class="cal-boot" role="status" aria-live="polite">
      <div class="cal-boot-card">
        <div class="cal-boot-title">已取消校准</div>
        <div class="cal-boot-sub">正在关闭窗口…</div>
      </div>
    </div>`);
    view.mount();
  };

  const cancelFromBoot = async (): Promise<void> => {
    if (disposed || bootCancelling || bootCancelled) return;
    bootCancelling = true;
    bootPendingCancel = true;
    try {
      await invoke("cancel_buff_calibration");
      if (disposed) return;
      bootCancelling = false;
      bootCancelled = true;
      showCancelledBoot();
    } catch (err) {
      if (disposed) return;
      bootCancelling = false;
      bootPendingCancel = false;
      showError(`取消失败：${errorText(err)}`);
    }
  };

  const mountFrameOverlay = (frame: CalibrationFrame): void => {
    root.innerHTML = "";
    const overlayRoot = document.createElement("div");
    overlayRoot.className = "cal";
    overlayRoot.innerHTML = OVERLAY_HTML;
    root.appendChild(overlayRoot);
    const handle = setupOverlay(overlayRoot, frame);
    overlayHandle = handle;
  };

  const load = async (): Promise<void> => {
    if (disposed || retryInFlight || bootPendingCancel || bootCancelled) return;
    retryInFlight = true;
    bootError = false;
    overlayHandle?.cleanup();
    overlayHandle = null;
    showLoading();
    let frame: CalibrationFrame;
    try {
      const raw = await invoke<CalibrationFrame>("get_calibration_frame");
      if (disposed || bootPendingCancel || bootCancelled) return;
      frame = validateFrame(raw);
    } catch (err) {
      if (disposed || bootPendingCancel || bootCancelled) return;
      retryInFlight = false;
      showError(errorText(err));
      return;
    }
    retryInFlight = false;
    if (!overlayHandle) {
      try {
        mountFrameOverlay(frame);
      } catch (err) {
        showError(errorText(err));
      }
    }
  };

  const onKeyDown = (event: KeyboardEvent): void => {
    if (disposed) return;
    if (overlayHandle) {
      overlayHandle.handleKey(event);
      return;
    }
    if (event.ctrlKey || event.metaKey || event.altKey) return;
    if (event.key === "Escape" || event.key === "Esc") {
      event.preventDefault();
      if (event.repeat || bootCancelled) return;
      void cancelFromBoot();
      return;
    }
    if (!bootError) return;
    if (event.key === "Enter") {
      event.preventDefault();
      if (event.repeat || retryInFlight || bootPendingCancel || bootCancelled) return;
      void load();
    }
  };

  window.addEventListener("keydown", onKeyDown);
  await load();
}
