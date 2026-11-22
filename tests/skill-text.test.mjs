import test from "node:test";
import assert from "node:assert/strict";
import {
  cleanOfficialDesc,
  expandBuffTags,
  normalizeDesc,
  stripConditionalBlocks,
} from "../tools/lib/skill-text.mjs";

function buffLookup(id, level) {
  const table = {
    "1903:0": "不受招式控制",
    "2065:0": "闪躲几率提高50%",
    "1728:1": "外功会心几率提高20%",
  };
  return table[`${id}:${level}`];
}

test("去掉 TALENT / TALENT_CORE / EnchantID 条件块，保留基础描述", () => {
  const raw =
    "对目标造成伤害。<TALENT 2737 1 施展招式时受到的伤害降低33%>" +
    "<TALENT 6544 1 减伤效果提高35%，期间施展“听雷”可以额外造成<SUB 14609 33>外功伤害>" +
    "<TALENT_CORE 42468 1>" +
    "<EnchantID 10104 若命中单一目标则使下一跳伤害提高5%>" +
    "描述结束。";

  assert.equal(stripConditionalBlocks(raw), "对目标造成伤害。描述结束。");
});

test("展开 BUFF 描述标签，丢弃 time 和无法识别的时间占位", () => {
  const raw =
    "获得“啸日”气劲，<BUFF 1903 0 desc>，持续12秒，" +
    "并获得“莺鸣”效果：<BUFF 1728 1 desc>，持续<BUFF 1728 3 time>。" +
    "另有<BUFF atMaxRage>剑气。";

  assert.equal(
    expandBuffTags(raw, buffLookup),
    "获得“啸日”气劲，不受招式控制，持续12秒，" +
      "并获得“莺鸣”效果：外功会心几率提高20%，持续一段时间。另有剑气。"
  );
});

test("伤害/治疗数值占位被去掉后不留下“造成点伤害”", () => {
  assert.equal(
    normalizeDesc("造成<SUB 1 0>点外功伤害，每2秒受到点毒性伤害，恢复点气血值。"),
    "造成外功伤害，每2秒受到毒性伤害，恢复气血值。"
  );
});

test("清理残留标签、字面量换行、空括号和重复标点", () => {
  const raw =
    "造成<SUB 1590 0>外功伤害，附加<SKILL PhysicsDamage>点伤害。\\n\\n" +
    "每点身法化解9.5()点伤害。<TALENT 1 1 x>：。剑气最大值提高点。";

  assert.equal(
    normalizeDesc(raw),
    "造成外功伤害，附加伤害。\n\n每点身法化解9.5点伤害。剑气最大值提高。"
  );
});

test("完整清洗：先去掉条件块，再展开 BUFF，最后清理残留", () => {
  const raw =
    "快速切换藏剑内功心法。当切换成“山居剑意”时，解除所有控制，" +
    "并获得“啸日”气劲，<BUFF 1903 0 desc>，持续12秒。" +
    "<TALENT 18313 1 使自身周围20尺内的小队成员体会剑中之境>" +
    "<TALENT 18305 1 “问水诀”下施展“啸日”，则使下一个“听雷”附带3秒定身效果>";

  assert.equal(
    cleanOfficialDesc(raw, buffLookup),
    "快速切换藏剑内功心法。当切换成“山居剑意”时，解除所有控制，" +
      "并获得“啸日”气劲，不受招式控制，持续12秒。"
  );
});

test("缺失 buff 文本时删掉标签而不是留下怪异标点", () => {
  const raw = "获得护盾：<BUFF 9999 0 desc>。";
  assert.equal(cleanOfficialDesc(raw, buffLookup), "获得护盾。");
});

test("空输入返回空字符串", () => {
  assert.equal(cleanOfficialDesc("", buffLookup), "");
  assert.equal(cleanOfficialDesc(undefined, buffLookup), "");
});
