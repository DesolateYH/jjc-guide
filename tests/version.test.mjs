import test from "node:test";
import assert from "node:assert/strict";
import {
  normalizeVersion,
  replaceCargoVersion,
  replaceJsonVersion,
} from "../tools/lib/version.mjs";

test("normalizeVersion 接受带 v 的 SemVer", () => {
  assert.equal(normalizeVersion("v0.1.1"), "0.1.1");
  assert.equal(normalizeVersion(" 0.2.0 "), "0.2.0");
});

test("normalizeVersion 拒绝非法版本", () => {
  assert.throws(() => normalizeVersion("v0.1"), /非法版本号/);
  assert.throws(() => normalizeVersion("release-1"), /非法版本号/);
});

test("replaceJsonVersion 只改 version", () => {
  const input = JSON.stringify({ name: "jjc-guide", version: "0.1.0" }, null, 2) + "\n";
  const output = replaceJsonVersion(input, "0.2.0");
  assert.deepEqual(JSON.parse(output), { name: "jjc-guide", version: "0.2.0" });
});

test("replaceCargoVersion 只改 [package] 的 version", () => {
  const input = [
    "[package]",
    'name = "jjc-guide"',
    'version = "0.1.0"',
    'edition = "2021"',
    "",
    "[dependencies]",
    'serde = { version = "1", features = ["derive"] }',
  ].join("\n");

  const output = replaceCargoVersion(input, "0.2.0");
  assert.match(output, /\[package\][\s\S]*version = "0\.2\.0"/);
  assert.match(output, /serde = \{ version = "1"/);
  assert.doesNotMatch(output, /\[package\][\s\S]*version = "0\.1\.0"/);
});
