// 从 JX3Box 提取的官方客户端技能表生成 data/skill-info.json。
// 原始表是 GBK；生成结果随前端一起打包，运行时不需要联网。
import { existsSync, mkdirSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { buildSkillInfo } from "./lib/skill-info.mjs";

const SKILL_URL =
  "https://raw.githubusercontent.com/JX3BOX/jx3box-talent/master/raw/skill.txt";
const BUFF_URL =
  "https://raw.githubusercontent.com/JX3BOX/jx3box-talent/master/raw/buff.txt";

const CACHE_DIR = new URL("./.cache/jx3box-talent/", import.meta.url);

async function ensureCached(filename, url) {
  const target = new URL(filename, CACHE_DIR);
  if (existsSync(target) && statSync(target).size > 0) {
    console.log(`使用缓存 ${target.pathname}`);
    return target;
  }

  console.log(`下载 ${url}`);
  const res = await fetch(url, {
    headers: { "User-Agent": "jjc-guide-build" },
  });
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

function makeBuffLookup(rows) {
  const exact = new Map();
  const firstLevel = new Map();

  for (const row of rows) {
    const id = row.BuffID ?? "";
    const level = row.Level ?? "";
    const desc = row.Desc ?? "";
    if (!id) continue;
    const key = `${id}:${level}`;
    if (!exact.has(key)) exact.set(key, desc);
    if (!firstLevel.has(id)) firstLevel.set(id, desc);
  }

  return (id, level) => exact.get(`${id}:${level}`) ?? firstLevel.get(id) ?? "";
}

function collectEntries(quickref) {
  const byName = new Map();

  for (const ref of Object.values(quickref)) {
    for (const skill of ref.skills ?? []) {
      const name = (skill.name ?? "").trim();
      if (!name) continue;

      const previous = byName.get(name);
      if (!previous || (!previous.icon && skill.icon)) {
        byName.set(name, { name, icon: skill.icon ?? "" });
      }
    }
  }

  return [...byName.values()];
}

async function main() {
  const quickref = JSON.parse(
    readFileSync(new URL("../data/quickref.json", import.meta.url), "utf8")
  );

  const skillPath = await ensureCached("skill.txt", SKILL_URL);
  const buffPath = await ensureCached("buff.txt", BUFF_URL);

  const skillRows = parseTable(decodeTable(readFileSync(skillPath)));
  const buffRows = parseTable(decodeTable(readFileSync(buffPath)));
  const buffLookup = makeBuffLookup(buffRows);

  const entries = collectEntries(quickref);
  const info = buildSkillInfo(entries, skillRows, buffLookup);

  const skills = {};
  for (const name of Object.keys(info).sort()) {
    skills[name] = info[name];
  }

  const output = {
    generatedAt: new Date().toISOString().slice(0, 10),
    source: [SKILL_URL, BUFF_URL],
    skills,
  };

  writeFileSync(
    new URL("../data/skill-info.json", import.meta.url),
    JSON.stringify(output, null, 2) + "\n"
  );

  const resolved = Object.keys(skills).length;
  console.log(`已生成 ${resolved}/${entries.length} 条官方技能描述`);

  const unresolved = entries
    .map((entry) => entry.name)
    .filter((name) => !skills[name]);
  if (unresolved.length > 0) {
    console.log(`官方表未收录（前端回退现有 KB 文本）：${unresolved.join("、")}`);
  }
}

main().catch((error) => {
  console.error(error);
  process.exitCode = 1;
});
