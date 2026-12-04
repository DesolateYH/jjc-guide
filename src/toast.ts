// 浮动动作提示：固定在拖动条下方，不参与布局；同一动作 id 只保留一条。
import {
  dismissToast as dismissState,
  finishToast,
  startToast as startState,
  type ToastItem,
} from "./toast-state";

const SUCCESS_TTL_MS = 2500;

let items: ToastItem[] = [];
let stack: HTMLElement | null = null;
const timers = new Map<string, ReturnType<typeof setTimeout>>();

function ensureStack(): HTMLElement {
  if (stack) return stack;
  const el = document.createElement("div");
  el.id = "toast-stack";
  el.setAttribute("role", "status");
  el.setAttribute("aria-live", "polite");
  el.setAttribute("aria-atomic", "false");
  document.body.appendChild(el);
  stack = el;
  return el;
}

function clearTimer(id: string): void {
  const timer = timers.get(id);
  if (timer) {
    clearTimeout(timer);
    timers.delete(id);
  }
}

function render(): void {
  const el = ensureStack();
  el.textContent = "";
  for (const item of items) {
    const toast = document.createElement("div");
    toast.className = `toast toast--${item.phase}`;
    toast.dataset.id = item.id;

    const icon = document.createElement("span");
    icon.className = "toast-icon";
    icon.setAttribute("aria-hidden", "true");
    if (item.phase === "loading") {
      const spinner = document.createElement("span");
      spinner.className = "toast-spinner";
      icon.appendChild(spinner);
    } else {
      icon.textContent = item.phase === "success" ? "✓" : "✗";
    }

    const msg = document.createElement("span");
    msg.className = "toast-msg";
    msg.textContent = item.text;

    toast.append(icon, msg);
    if (item.phase === "error") {
      const close = document.createElement("button");
      close.type = "button";
      close.className = "toast-close";
      close.setAttribute("aria-label", "关闭提示");
      close.textContent = "×";
      close.addEventListener("click", () => dismissToast(item.id));
      toast.appendChild(close);
    }
    el.appendChild(toast);
  }
}

/** 动作开始（loading），同一 id 会覆盖上一条。 */
export function startToast(id: string, text: string): void {
  clearTimer(id);
  items = startState(items, id, text);
  render();
}

/** 动作成功：2.5s 后自动消失。 */
export function succeedToast(id: string, text: string): void {
  clearTimer(id);
  items = finishToast(items, id, "success", text);
  render();
  timers.set(
    id,
    setTimeout(() => {
      timers.delete(id);
      items = dismissState(items, id);
      render();
    }, SUCCESS_TTL_MS)
  );
}

/** 动作失败：保留到同 id 重试或手动关闭。 */
export function failToast(id: string, text: string): void {
  clearTimer(id);
  items = finishToast(items, id, "error", text);
  render();
}

/** 关闭指定提示（动作被新流程取代时也用它）。 */
export function dismissToast(id: string): void {
  clearTimer(id);
  items = dismissState(items, id);
  render();
}
