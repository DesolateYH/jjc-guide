import test from "node:test";
import assert from "node:assert/strict";
import { buildLatestJson } from "../tools/lib/latest-json.mjs";

test("生成 Tauri v2 latest.json 结构", () => {
  const result = buildLatestJson({
    version: "0.1.1",
    notes: "修复若干问题",
    pubDate: "2026-11-23T12:00:00Z",
    signature: "sig-content",
    url: "https://gitee.com/x/y/releases/download/v0.1.1/app-setup.exe",
  });

  assert.deepEqual(result, {
    version: "0.1.1",
    notes: "修复若干问题",
    pub_date: "2026-11-23T12:00:00Z",
    platforms: {
      "windows-x86_64": {
        signature: "sig-content",
        url: "https://gitee.com/x/y/releases/download/v0.1.1/app-setup.exe",
      },
    },
  });
});

test("缺少签名或 URL 时抛错", () => {
  assert.throws(() => buildLatestJson({ version: "0.1.1", url: "https://x" }), /signature/);
  assert.throws(() => buildLatestJson({ version: "0.1.1", signature: "s" }), /url/);
});

test("签名内容会去掉首尾空白", () => {
  const result = buildLatestJson({
    version: "0.1.1",
    signature: "  sig  \n",
    url: "https://x",
  });
  assert.equal(result.platforms["windows-x86_64"].signature, "sig");
});
