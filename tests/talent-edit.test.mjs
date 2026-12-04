import test from "node:test";
import assert from "node:assert/strict";
import {
  inferTalentClass,
  isValidTalentName,
  knownTalentNames,
  replaceSlotName,
  talentAlternatives,
} from "../src/talent-edit.ts";

const catalog = {
  classes: {
    甲: {
      slots: [
        {
          slot: 1,
          talents: [
            { name: "破风", description: "破风说明" },
            { name: "御风", description: "御风说明" },
          ],
        },
        { slot: 2, talents: [{ name: "回风", description: "回风说明" }] },
      ],
    },
    乙: {
      slots: [
        { slot: 1, talents: [{ name: "惊鸿", description: "惊鸿说明" }] },
        { slot: 2, talents: [{ name: "鹤归", description: "鹤归说明" }] },
      ],
    },
  },
};

test("replaceSlotName 只改指定槽位并标记手动设置", () => {
  const slots = [
    { name: "破风", score: 0.9, matched: true },
    { name: null, score: 0, matched: false },
  ];
  const next = replaceSlotName(slots, 1, " 御风 ");

  assert.deepEqual(next[1], { name: "御风", score: 0, matched: false, manual: true });
  assert.deepEqual(next[0], slots[0], "其他槽位保持原样");
  assert.equal(slots[1].name, null, "不修改原数组");
  assert.notEqual(next, slots, "返回新数组");
});

test("replaceSlotName 的空白输入视为未识别，越界索引返回原样拷贝", () => {
  const slots = [{ name: "破风", manual: true }];

  assert.deepEqual(replaceSlotName(slots, 0, "   "), [
    { name: null, score: 0, matched: false, manual: true },
  ]);
  const untouched = replaceSlotName(slots, 3, "御风");
  assert.deepEqual(untouched, slots);
  assert.notEqual(untouched, slots);
  assert.deepEqual(replaceSlotName(slots, -1, "御风"), slots);
  assert.deepEqual(replaceSlotName(slots, 0.5, "御风"), slots);
});

test("replaceSlotName 替换已识别槽时清除旧置信度", () => {
  const slots = [{ name: "破风", score: 0.93, matched: true }];
  const next = replaceSlotName(slots, 0, "御风");
  assert.deepEqual(next[0], {
    name: "御风",
    score: 0,
    matched: false,
    manual: true,
  });
});

test("isValidTalentName 拒绝 HTML 与超长输入", () => {
  assert.ok(isValidTalentName("偃守孤旌"));
  assert.ok(isValidTalentName("破风"));
  assert.ok(!isValidTalentName("<svg/onload=alert(1)>"));
  assert.ok(!isValidTalentName('"><img src=x>'));
  assert.ok(!isValidTalentName("奇".repeat(25)));
  assert.ok(!isValidTalentName("   "));
});

test("非法名称不能写入槽位，也不会进入归属名单", () => {
  const slots = [{ name: "破风", score: 0.9, matched: true }];
  assert.deepEqual(replaceSlotName(slots, 0, "<img>"), slots);
  assert.deepEqual(
    knownTalentNames([{ name: "<img>" }, { name: "御风" }]),
    ["御风"]
  );
});

test("knownTalentNames 去空白并丢弃 null/未知/空项", () => {
  assert.deepEqual(
    knownTalentNames([
      { name: " 破风 " },
      { name: null },
      { name: "未知" },
      { name: "   " },
      { name: undefined },
      { name: "御风" },
    ]),
    ["破风", "御风"]
  );
});

test("knownTalentNames 保留顺序与重复项（按实际占用槽位提交）", () => {
  assert.deepEqual(
    knownTalentNames([{ name: "御风" }, { name: " 破风 " }, { name: "破风" }]),
    ["御风", "破风", "破风"]
  );
});

test("inferTalentClass 按目录命中数取多数", () => {
  assert.equal(inferTalentClass(["破风", "御风", "回风", "惊鸿"], catalog), "甲");
  assert.equal(inferTalentClass(["惊鸿", "鹤归", "破风"], catalog), "乙");
});

test("inferTalentClass 同票取目录顺序靠前者，重复名不刷票", () => {
  assert.equal(inferTalentClass(["破风", "惊鸿"], catalog), "甲");
  // 若重复名计两次，甲会是 2:2 平票；去重后乙以 2:1 胜出。
  assert.equal(inferTalentClass(["破风", "破风", "惊鸿", "鹤归"], catalog), "乙");
});

test("inferTalentClass 无命中或空输入返回 null", () => {
  assert.equal(inferTalentClass([], catalog), null);
  assert.equal(inferTalentClass(["未知", "   ", "不存在的奇穴"], catalog), null);
  assert.equal(inferTalentClass(["破风"], null), null);
  assert.equal(inferTalentClass(["破风"], { classes: {} }), null);
});

test("talentAlternatives 按槽号返回目录候选", () => {
  assert.deepEqual(
    talentAlternatives(catalog, "甲", 0).map((talent) => talent.name),
    ["破风", "御风"]
  );
  assert.deepEqual(
    talentAlternatives(catalog, "甲", 1).map((talent) => talent.name),
    ["回风"]
  );
  assert.deepEqual(talentAlternatives(catalog, "甲", 8), []);
  assert.deepEqual(talentAlternatives(catalog, "不存在", 0), []);
  assert.deepEqual(talentAlternatives(catalog, null, 0), []);
});

test("talentAlternatives 缺少 slot 字段时退回数组下标", () => {
  const noSlotNumbers = {
    classes: { 甲: { slots: [{ talents: [{ name: "破风" }] }] } },
  };
  assert.deepEqual(
    talentAlternatives(noSlotNumbers, "甲", 0).map((talent) => talent.name),
    ["破风"]
  );
});
