import test from "node:test";
import assert from "node:assert/strict";
import { updatePanelHtml } from "../src/update-panel.ts";
import { initialUpdateState } from "../src/update-state.ts";

test("available 显示版本、说明和下载按钮", () => {
  const html = updatePanelHtml({
    ...initialUpdateState,
    phase: "available",
    version: "0.1.1",
    notes: "fix",
  });
  assert.match(html, /0\.1\.1/);
  assert.match(html, /fix/);
  assert.match(html, /data-action="download"/);
});

test("downloading 显示进度百分比", () => {
  const html = updatePanelHtml({
    ...initialUpdateState,
    phase: "downloading",
    version: "0.1.1",
    downloaded: 50,
    total: 100,
  });
  assert.match(html, /50%/);
  assert.match(html, /width:50%/);
});

test("ready 显示安装按钮，portable 显示下载页按钮", () => {
  const ready = updatePanelHtml({
    ...initialUpdateState,
    phase: "ready",
    version: "0.1.1",
  });
  assert.match(ready, /data-action="install"/);

  const portable = updatePanelHtml({
    ...initialUpdateState,
    phase: "portable",
    version: "0.1.1",
  });
  assert.match(portable, /data-action="open-download"/);
});

test("error 转义错误文本", () => {
  const html = updatePanelHtml({
    ...initialUpdateState,
    phase: "error",
    error: "<boom>",
  });
  assert.match(html, /&lt;boom&gt;/);
  assert.doesNotMatch(html, /<boom>/);
});

test("idle / checking 不渲染内容", () => {
  assert.equal(updatePanelHtml(initialUpdateState), "");
  assert.equal(
    updatePanelHtml({ ...initialUpdateState, phase: "checking" }),
    ""
  );
});
