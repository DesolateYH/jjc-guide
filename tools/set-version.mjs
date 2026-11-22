import { readFileSync, writeFileSync } from "node:fs";
import {
  normalizeVersion,
  replaceCargoVersion,
  replaceJsonVersion,
} from "./lib/version.mjs";

const input = process.argv[2] || process.env.GITHUB_REF_NAME;
if (!input) {
  console.error("用法: node tools/set-version.mjs v0.1.1");
  process.exitCode = 1;
} else {
  const version = normalizeVersion(input);
  const targets = [
    ["../package.json", replaceJsonVersion],
    ["../src-tauri/tauri.conf.json", replaceJsonVersion],
    ["../src-tauri/Cargo.toml", replaceCargoVersion],
  ];

  for (const [relativePath, replacer] of targets) {
    const file = new URL(relativePath, import.meta.url);
    writeFileSync(file, replacer(readFileSync(file, "utf8"), version));
    console.log(`${relativePath.replace("../", "")} -> ${version}`);
  }
}
