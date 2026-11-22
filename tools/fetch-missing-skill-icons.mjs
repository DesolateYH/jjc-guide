// 补齐 public/skills 下缺失的技能图标。图标来自 JX3Box 图标库，文件名为
// 官方技能表的 IconID；已存在的文件不覆盖。
import { existsSync, readFileSync, writeFileSync } from "node:fs";

const ICON_BASE = "https://icon.jx3box.com/icon";
const PNG_SIGNATURE = Buffer.from([0x89, 0x50, 0x4e, 0x47]);

function loadQuickref() {
  return JSON.parse(
    readFileSync(new URL("../data/quickref.json", import.meta.url), "utf8")
  );
}

function iconPath(icon) {
  return new URL(`../public${icon}`, import.meta.url);
}

async function main() {
  const quickref = loadQuickref();
  const icons = new Set();

  for (const ref of Object.values(quickref)) {
    for (const skill of ref.skills ?? []) {
      if (typeof skill.icon === "string" && skill.icon.startsWith("/skills/")) {
        icons.add(skill.icon);
      }
    }
  }

  const missing = [...icons].filter((icon) => !existsSync(iconPath(icon)));
  if (missing.length === 0) {
    console.log("所有技能图标都已存在。");
    return;
  }

  let downloaded = 0;
  for (const icon of missing.sort()) {
    const id = /\/(\d+)\.png$/.exec(icon)?.[1];
    if (!id) {
      console.error(`跳过非法图标路径：${icon}`);
      process.exitCode = 1;
      continue;
    }

    const url = `${ICON_BASE}/${id}.png`;
    const res = await fetch(url, { headers: { "User-Agent": "jjc-guide-build" } });
    if (!res.ok) {
      console.error(`下载失败 ${url}: HTTP ${res.status}`);
      process.exitCode = 1;
      continue;
    }

    const buffer = Buffer.from(await res.arrayBuffer());
    if (!buffer.subarray(0, 4).equals(PNG_SIGNATURE)) {
      console.error(`下载内容不是 PNG：${url}`);
      process.exitCode = 1;
      continue;
    }

    writeFileSync(iconPath(icon), buffer);
    downloaded++;
    console.log(`已下载 ${icon}`);
  }

  console.log(`完成：新增 ${downloaded} 个图标，缺失 ${missing.length} 个。`);
}

main().catch((error) => {
  console.error(error);
  process.exitCode = 1;
});
