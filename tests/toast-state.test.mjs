import test from "node:test";
import assert from "node:assert/strict";
import {
  MAX_TOASTS,
  dismissToast,
  finishToast,
  startToast,
} from "../src/toast-state.ts";

test("start 新增 loading toast", () => {
  const state = startToast([], "lineup", "正在识别阵容…");
  assert.deepEqual(state, [
    { id: "lineup", text: "正在识别阵容…", phase: "loading" },
  ]);
});

test("同一动作 start 去重并移到最前", () => {
  let state = startToast([], "lineup", "旧");
  state = startToast(state, "push", "正在推送…");
  state = startToast(state, "lineup", "新");
  assert.deepEqual(state, [
    { id: "lineup", text: "新", phase: "loading" },
    { id: "push", text: "正在推送…", phase: "loading" },
  ]);
});

test("finish 更新状态/文案并移到最前", () => {
  let state = startToast([], "push", "正在推送…");
  state = startToast(state, "lineup", "正在识别阵容…");
  state = finishToast(state, "push", "success", "✓ 已发送到群");
  assert.deepEqual(state, [
    { id: "push", text: "✓ 已发送到群", phase: "success" },
    { id: "lineup", text: "正在识别阵容…", phase: "loading" },
  ]);
});

test("finish 未知 id 也能新增（不丢结果）", () => {
  const state = finishToast([], "push", "error", "✗ 推送失败");
  assert.deepEqual(state, [
    { id: "push", text: "✗ 推送失败", phase: "error" },
  ]);
});

test("最多保留 MAX_TOASTS 条，超出丢弃最旧", () => {
  let state = [];
  for (const id of ["a", "b", "c", "d"]) {
    state = startToast(state, id, id);
  }
  assert.equal(state.length, MAX_TOASTS);
  assert.deepEqual(
    state.map((t) => t.id),
    ["d", "c", "b"]
  );
});

test("dismiss 移除指定 toast，未知 id 无副作用", () => {
  let state = startToast([], "lineup", "x");
  state = startToast(state, "push", "y");
  const next = dismissToast(state, "lineup");
  assert.deepEqual(next, [{ id: "push", text: "y", phase: "loading" }]);
  assert.deepEqual(dismissToast(next, "nope"), next);
});
