import test from "node:test";
import assert from "node:assert/strict";
import { buildSkillInfo, pickSkillRow } from "../tools/lib/skill-info.mjs";

function row({
  id = "1",
  level = "1",
  icon = "100",
  name = "测试",
  desc = "",
  simple = "",
} = {}) {
  return {
    SkillID: id,
    Level: level,
    IconID: icon,
    Name: name,
    Desc: desc,
    SimpleDesc: simple,
  };
}

test("图标和名字都匹配时优先选它，即使同名行描述更长", () => {
  const rows = [
    row({ id: "10", icon: "100", name: "啸日", desc: "短描述。" }),
    row({ id: "11", icon: "200", name: "啸日", desc: "这是一个更长的同名描述。" }),
  ];

  assert.equal(
    pickSkillRow(rows, { name: "啸日", iconId: "100" })?.SkillID,
    "10"
  );
});

test("图标改版时仍能按名字找到官方描述", () => {
  const rows = [
    row({ id: "20", icon: "102143", name: "万隙一斩", desc: "一段：冲向目标。" }),
  ];

  assert.equal(
    pickSkillRow(rows, { name: "万隙一斩", iconId: "28316" })?.SkillID,
    "20"
  );
});

test("跳过测试技能、默认图标和空描述", () => {
  const rows = [
    row({ name: "御", desc: "测试技能" }),
    row({ icon: "13", name: "御", desc: "完全抵御一次伤害。" }),
    row({ icon: "1454", name: "御", desc: "" }),
  ];

  assert.equal(pickSkillRow(rows, { name: "御", iconId: "1454" }), null);
});

test("找不到可用官方行时返回 null", () => {
  assert.equal(pickSkillRow([], { name: "铃鹿", iconId: "" }), null);
});

test("生成技能信息时使用清洗后的官方描述，并按名字索引", () => {
  const rows = [
    row({
      icon: "2369",
      name: "啸日",
      desc: "解除所有控制，<BUFF 1903 0 desc>，持续12秒。<TALENT 1 1 额外效果>",
    }),
    row({
      icon: "999",
      name: "测试技能",
      desc: "测试技能",
    }),
  ];
  const buffLookup = (id, level) =>
    id === "1903" && level === "0" ? "不受招式控制" : undefined;

  assert.deepEqual(
    buildSkillInfo(
      [
        { name: "啸日", icon: "/skills/2369.png" },
        { name: "铃鹿", icon: "" },
      ],
      rows,
      buffLookup
    ),
    {
      啸日: {
        name: "啸日",
        desc: "解除所有控制，不受招式控制，持续12秒。",
      },
    }
  );
});

test("图标路径能正确取出图标 ID", () => {
  const rows = [
    row({ icon: "620", name: "坐忘无我", desc: "化解受到的伤害。" }),
  ];
  const info = buildSkillInfo(
    [{ name: "坐忘无我", icon: "/skills/620.png" }],
    rows,
    () => undefined
  );

  assert.equal(info["坐忘无我"].desc, "化解受到的伤害。");
});
