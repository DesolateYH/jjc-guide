import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const info = JSON.parse(
  fs.readFileSync(path.join(root, "data", "talent-info.json"), "utf8")
);
const iconCatalog = JSON.parse(
  fs.readFileSync(path.join(root, "data", "talent_icons", "talent_icons.json"), "utf8")
);

const CLASS_NAMES = ["气纯", "天策", "苍云"];
const SLOT_NUMBERS = [1, 2, 3, 4, 5, 6, 7, 8, 9];
const OFFICIAL_HOSTS = new Set(["jx3tc.xoyobox.com", "jx3.xoyo.com"]);

// talent_icons.json 按面板从左到右排列，每职业 9 项
function recognizedNames() {
  const byClass = new Map(CLASS_NAMES.map((name) => [name, []]));
  for (const icon of iconCatalog) {
    const className = icon.id.split("/")[0];
    if (byClass.has(className)) byClass.get(className).push(icon.name);
  }
  return byClass;
}

test("版本与 3 个职业", () => {
  assert.equal(info.version, 1);
  assert.deepEqual(Object.keys(info.classes).sort(), [...CLASS_NAMES].sort());
});

test("每个职业恰好 9 个槽位，槽号 1..9 顺序排列", () => {
  for (const className of CLASS_NAMES) {
    const slots = info.classes[className].slots;
    assert.equal(slots.length, 9, `${className} 槽位数`);
    assert.deepEqual(slots.map((slot) => slot.slot), SLOT_NUMBERS, `${className} 槽号`);
  }
});

test("9 个识别名都出现在对应槽位", () => {
  const byClass = recognizedNames();
  for (const className of CLASS_NAMES) {
    const names = byClass.get(className);
    assert.equal(names.length, 9, `${className} 识别模板数`);
    info.classes[className].slots.forEach((slot, index) => {
      const talentNames = slot.talents.map((talent) => talent.name);
      assert.ok(
        talentNames.includes(names[index]),
        `${className} 第 ${index + 1} 槽缺少识别名「${names[index]}」，实际：${talentNames.join("、")}`
      );
    });
  }
});

test("奇穴名非空、描述/来源为字符串、槽内无重名", () => {
  for (const className of CLASS_NAMES) {
    for (const slot of info.classes[className].slots) {
      assert.ok(slot.talents.length > 0, `${className} 第 ${slot.slot} 槽为空`);
      const seen = new Set();
      for (const talent of slot.talents) {
        assert.equal(typeof talent.name, "string", `${className} 第 ${slot.slot} 槽 name 类型`);
        assert.ok(
          talent.name.trim().length > 0,
          `${className} 第 ${slot.slot} 槽存在空奇穴名`
        );
        assert.equal(
          typeof talent.description,
          "string",
          `${className}/${talent.name} description 类型`
        );
        assert.equal(typeof talent.source, "string", `${className}/${talent.name} source 类型`);
        assert.ok(
          !seen.has(talent.name),
          `${className} 第 ${slot.slot} 槽重复奇穴「${talent.name}」`
        );
        seen.add(talent.name);
      }
    }
  }
});

test("来源只允许官方 URL、KB（非官方）或空字符串", () => {
  for (const className of CLASS_NAMES) {
    for (const slot of info.classes[className].slots) {
      for (const talent of slot.talents) {
        const { source, description } = talent;
        if (source === "" || source === "KB（非官方）") continue;
        assert.match(
          source,
          /^https:\/\//,
          `${className}/${talent.name} 来源格式异常：${source}`
        );
        const host = new URL(source).hostname;
        assert.ok(
          OFFICIAL_HOSTS.has(host),
          `${className}/${talent.name} 非官方来源不能标成 URL：${source}`
        );
        assert.ok(
          description.length > 0,
          `${className}/${talent.name} 官方来源缺描述`
        );
      }
    }
  }
});

test("苍云第 3 槽使用官方正名并能命中攻略条目", () => {
  const slot = info.classes["苍云"].slots.find((item) => item.slot === 3);
  assert.ok(slot.talents.some((talent) => talent.name === "偃守孤旌"));
  assert.ok(!slot.talents.some((talent) => talent.name === "偃守孤城"));
  assert.ok(iconCatalog.some((icon) => icon.id === "苍云/偃守孤旌"));
  const guides = JSON.parse(
    fs.readFileSync(path.join(root, "data", "talents.json"), "utf8")
  );
  const hit = Object.values(guides).some((bucket) =>
    (bucket.talents ?? []).some((entry) => entry.name === "偃守孤旌")
  );
  assert.ok(hit, "攻略数据应包含「偃守孤旌」条目");
});

test("混合来源描述保留全部官方 URL", () => {
  const entries = [];
  for (const className of CLASS_NAMES) {
    for (const slot of info.classes[className].slots) {
      for (const talent of slot.talents) {
        if (talent.name === "卷千旗") entries.push(talent);
      }
    }
  }
  assert.ok(entries.length > 0, "应存在卷千旗条目");
  for (const entry of entries) {
    assert.ok(Array.isArray(entry.sources), "卷千旗应有 sources 数组");
    assert.ok(entry.sources.length >= 2, "卷千旗描述合并了多个官方来源");
    for (const source of entry.sources) {
      assert.match(source, /^https:\/\//);
    }
  }
});
