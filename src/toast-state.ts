// 动作提示（toast）的纯状态：不碰 DOM，便于单测。
// 约定：数组第 0 项为最新提示；同一 id 视为同一动作，重复 start/finish 只更新不叠加。

export type ToastPhase = "loading" | "success" | "error";

export type ToastItem = {
  id: string;
  text: string;
  phase: ToastPhase;
};

export const MAX_TOASTS = 3;

function upsert(state: ToastItem[], item: ToastItem): ToastItem[] {
  return [item, ...state.filter((t) => t.id !== item.id)].slice(0, MAX_TOASTS);
}

/** 动作开始：新增/更新为 loading，并移到最前。 */
export function startToast(
  state: ToastItem[],
  id: string,
  text: string
): ToastItem[] {
  return upsert(state, { id, text, phase: "loading" });
}

/** 动作结束：更新为 success/error，并移到最前；未知 id 也补上，避免丢结果。 */
export function finishToast(
  state: ToastItem[],
  id: string,
  phase: Exclude<ToastPhase, "loading">,
  text: string
): ToastItem[] {
  return upsert(state, { id, text, phase });
}

/** 手动关闭/动作被新流程取代。未知 id 无副作用。 */
export function dismissToast(state: ToastItem[], id: string): ToastItem[] {
  return state.filter((t) => t.id !== id);
}
