// 用官方 PVP 接口的调息数据补齐 data/quickref.json 里缺失的 CD。
// 已有具体 CD 的条目不会被覆盖；查不到的留空，前端显示 CD?。
import { existsSync, mkdirSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { fillQuickrefCds } from "./lib/skill-cd.mjs";

const CD_URL =
  "https://raw.githubusercontent.com/gyorkluu/jx3-pvp-analyzer/main/backend/data/skill-cd.json";

const CACHE_DIR = new URL("./.cache/jx3box-pvp/", import.meta.url);
const SKILL_CACHE = new URL("./.cache/jx3box-talent/skill.txt", import.meta.url);

async function ensureCached(filename, url) {
  const target = new URL(filename, CACHE_DIR);
  if (existsSync(target) && statSync(target).size > 0) {
    console.log(`使用缓存 ${target.pathname}`);
    return target;
  }

  console.log(`下载 ${url}`);
  const res = await fetch(url, { headers: { "User-Agent": "jjc-guide-build" } });
  if (!res.ok) {
    throw new Error(`下载失败 HTTP ${res.status}: ${url}`);
  }

  const buffer = Buffer.from(await res.arrayBuffer());
  mkdirSync(CACHE_DIR, { recursive: true });
  writeFileSync(target, buffer);
  return target;
}

function decodeTable(buffer) {
  try {
    return new TextDecoder("gbk", { fatal: true }).decode(buffer);
  } catch {
    return new TextDecoder("utf-8").decode(buffer);
  }
}

function parseTable(text) {
  const lines = text.split(/\r?\n/);
  const header = lines[0].split("\t");
  const rows = [];

  for (const line of lines.slice(1)) {
    if (!line) continue;
    const cols = line.split("\t");
    const row = {};
    for (let i = 0; i < header.length; i++) {
      row[header[i]] = cols[i] ?? "";
    }
    rows.push(row);
  }

  return rows;
}

async function main() {
  if (!existsSync(SKILL_CACHE)) {
    throw new Error(
      "缺少官方技能表缓存，请先运行 npm run build:skill-info 生成描述数据"
    );
  }

  const quickrefPath = new URL("../data/quickref.json", import.meta.url);
  const quickref = JSON.parse(readFileSync(quickrefPath, "utf8"));
  const rows = parseTable(decodeTable(readFileSync(SKILL_CACHE)));

  const cdPath = await ensureCached("skill-cd.json", CD_URL);
  const cdTable = JSON.parse(readFileSync(cdPath, "utf8"));

  const { filled, unresolved } = fillQuickrefCds(quickref, rows, cdTable);

  writeFileSync(quickrefPath, JSON.stringify(quickref, null, 2) + "\n");

  console.log(`已补齐 ${filled.length} 条技能 CD`);

  const uniqueUnresolved = [...new Set(unresolved)];
  if (uniqueUnresolved.length > 0) {
    console.log(`仍缺少官方 CD（前端显示 CD?）：${uniqueUnresolved.join("、")}`);
  }
}

main().catch((error) => {
  console.error(error);
  process.exitCode = 1;
});
