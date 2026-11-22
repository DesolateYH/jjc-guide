import test from "node:test";
import assert from "node:assert/strict";
import {
  initialUpdateState,
  progressPercent,
  reduceUpdateState,
} from "../src/update-state.ts";

test("发现安装版更新进入 available", () => {
  const state = reduceUpdateState(initialUpdateState, {
    type: "update-available",
    version: "0.1.1",
    notes: "notes",
  });
  assert.equal(state.phase, "available");
  assert.equal(state.version, "0.1.1");
  assert.equal(state.notes, "notes");
});

test("便携版进入 portable，不进入下载", () => {
  const state = reduceUpdateState(initialUpdateState, {
    type: "portable-update",
    version: "0.1.1",
  });
  assert.equal(state.phase, "portable");
});

test("下载进度累加并按总大小计算百分比", () => {
  let state = reduceUpdateState(initialUpdateState, { type: "download-started" });
  state = reduceUpdateState(state, {
    type: "download-progress",
    chunkLength: 0,
    contentLength: 100,
  });
  state = reduceUpdateState(state, {
    type: "download-progress",
    chunkLength: 40,
  });
  state = reduceUpdateState(state, {
    type: "download-progress",
    chunkLength: 60,
  });
  assert.equal(state.phase, "downloading");
  assert.equal(state.downloaded, 100);
  assert.equal(state.total, 100);
  assert.equal(progressPercent(state), 100);
});

test("进度在 0-100 之间", () => {
  const state = {
    ...initialUpdateState,
    phase: "downloading",
    downloaded: 150,
    total: 100,
  };
  assert.equal(progressPercent(state), 100);
  assert.equal(progressPercent({ ...state, downloaded: -5 }), 0);
  assert.equal(progressPercent({ ...state, total: 0 }), 0);
});

test("下载完成进入 ready，安装中进入 installing", () => {
  let state = reduceUpdateState(initialUpdateState, { type: "download-finished" });
  assert.equal(state.phase, "ready");
  state = reduceUpdateState(state, { type: "install-started" });
  assert.equal(state.phase, "installing");
});

test("失败和关闭状态", () => {
  const failed = reduceUpdateState(initialUpdateState, {
    type: "failed",
    message: "network",
  });
  assert.equal(failed.phase, "error");
  assert.equal(failed.error, "network");

  const dismissed = reduceUpdateState(
    { ...initialUpdateState, phase: "available", version: "0.1.1" },
    { type: "dismissed" }
  );
  assert.equal(dismissed.phase, "idle");
});
