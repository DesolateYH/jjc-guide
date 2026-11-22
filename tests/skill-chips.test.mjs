import test from "node:test";
import assert from "node:assert/strict";
import {
  displayCd,
  selectLineSkills,
  skillDescription,
} from "../src/skill-chips.ts";

test("只保留当前行文字里出现的技能，并按出现顺序排列", () => {
  const skills = [
    { name: "啸日", cd: "24s", text: "啸日说明" },
    { name: "霞流宝石", cd: "60s", text: "霞流宝石说明" },
    { name: "片玉", cd: "150s", text: "片玉说明" },
  ];
  const text = "片玉CD时最脆；啸日2层用完之后再抓。";

  assert.deepEqual(
    selectLineSkills(skills, text).map((s) => s.name),
    ["片玉", "啸日"]
  );
});

test("同一个技能在数据里重复时只保留一次", () => {
  const skills = [
    { name: "啸日", cd: "24s", text: "a" },
    { name: "啸日", cd: "24s", text: "b" },
    { name: "片玉", cd: "150s", text: "c" },
  ];

  assert.deepEqual(
    selectLineSkills(skills, "啸日和片玉").map((s) => s.name),
    ["啸日", "片玉"]
  );
});

test("单字技能名也能命中", () => {
  const skills = [
    { name: "御", cd: "", text: "御说明" },
    { name: "灭", cd: "", text: "灭说明" },
    { name: "守如山", cd: "90s", text: "守如山说明" },
  ];
  const text = "免控只靠突3s、御、任驰骋5s，苍生赛季灭已无免控。";

  assert.deepEqual(
    selectLineSkills(skills, text).map((s) => s.name),
    ["御", "灭"]
  );
});

test("单字技能出现在更长的技能名里时不算单独提到", () => {
  const skills = [
    { name: "羽", cd: "", text: "羽说明" },
    { name: "青霄飞羽", cd: "", text: "青霄飞羽说明" },
  ];

  assert.deepEqual(
    selectLineSkills(skills, "青霄飞羽浮空6秒但不可移动").map((s) => s.name),
    ["青霄飞羽"]
  );
  assert.deepEqual(
    selectLineSkills(skills, "3羽用完后，青霄飞羽浮空").map((s) => s.name),
    ["羽", "青霄飞羽"]
  );
});

test("空名字不参与匹配，避免匹配到任意文字", () => {
  const skills = [
    { name: "", cd: "", text: "空名字" },
    { name: "片玉", cd: "150s", text: "片玉说明" },
  ];

  assert.deepEqual(
    selectLineSkills(skills, "这里没有那个技能").map((s) => s.name),
    []
  );
  assert.deepEqual(
    selectLineSkills(skills, "这里只有片玉").map((s) => s.name),
    ["片玉"]
  );
});

test("没有任何提及时返回空数组", () => {
  const skills = [{ name: "啸日", cd: "24s", text: "a" }];

  assert.deepEqual(selectLineSkills(skills, "完全无关的文字"), []);
});

test("官方描述优先于现有 KB 文本", () => {
  const skill = {
    name: "啸日",
    cd: "24s",
    text: "啸日 24s/2层（解控+免控8s）【旧·待复核】",
  };

  assert.equal(
    skillDescription(skill, { name: "啸日", desc: "解除所有控制。" }),
    "解除所有控制。"
  );
});

test("没有官方描述时回退到现有 KB 文本", () => {
  const skill = { name: "铃鹿", cd: "", text: "铃鹿 19s 免控【苍】" };

  assert.equal(skillDescription(skill, undefined), "铃鹿 19s 免控【苍】");
  assert.equal(skillDescription(skill, { name: "铃鹿", desc: "   " }), "铃鹿 19s 免控【苍】");
});

test("官方描述和 KB 文本都为空时给出明确占位", () => {
  assert.equal(skillDescription({ name: "某技能", cd: "", text: "" }, undefined), "暂无描述");
});

test("已知 CD 原样显示，未知 CD 用 CD? 占位", () => {
  assert.equal(displayCd("24s"), "24s");
  assert.equal(displayCd(" 24s "), "24s");
  assert.equal(displayCd("无"), "无");
  assert.equal(displayCd(""), "CD?");
  assert.equal(displayCd("CD?"), "CD?");
  assert.equal(displayCd("CD暂缺"), "CD?");
  assert.equal(displayCd("未知"), "CD?");
  assert.equal(displayCd(undefined), "CD?");
});
