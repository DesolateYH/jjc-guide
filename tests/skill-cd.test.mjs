import test from "node:test";
import assert from "node:assert/strict";
import { fillQuickrefCds, formatCdMs, isKnownCd } from "../tools/lib/skill-cd.mjs";

function row({ id, name, icon, desc = "技能描述。", simple = "技能。", level = "1" }) {
  return {
    SkillID: id,
    Name: name,
    IconID: icon,
    Desc: desc,
    SimpleDesc: simple,
    Level: level,
  };
}

test("调息毫秒格式化成秒；0 和 GCD 级别显示无", () => {
  assert.equal(formatCdMs(12000), "12s");
  assert.equal(formatCdMs(31000), "31s");
  assert.equal(formatCdMs(2500), "2.5s");
  assert.equal(formatCdMs(1500), "无");
  assert.equal(formatCdMs(1000), "无");
  assert.equal(formatCdMs(0), "无");
  assert.equal(formatCdMs(undefined), "");
});

test("识别已有具体 CD，未知值不算已知", () => {
  assert.equal(isKnownCd("24s"), true);
  assert.equal(isKnownCd("无"), true);
  assert.equal(isKnownCd("28–35s"), true);
  assert.equal(isKnownCd(""), false);
  assert.equal(isKnownCd("CD?"), false);
  assert.equal(isKnownCd("CD暂缺"), false);
  assert.equal(isKnownCd("未知"), false);
});

test("补齐时保留已有具体 CD，只填空值和未知值", () => {
  const rows = [
    row({ id: "1", name: "啸日", icon: "2369" }),
    row({ id: "2", name: "莺鸣柳", icon: "2388" }),
  ];
  const cdTable = {
    "1": { cdMs: 12000, name: "啸日" },
    "2": { cdMs: 90000, name: "莺鸣柳" },
  };
  const quickref = {
    A: {
      skills: [
        { name: "啸日", cd: "24s", icon: "/skills/2369.png" },
        { name: "莺鸣柳", cd: "", icon: "/skills/2388.png" },
      ],
    },
  };

  const result = fillQuickrefCds(quickref, rows, cdTable);

  assert.equal(quickref.A.skills[0].cd, "24s");
  assert.equal(quickref.A.skills[1].cd, "90s");
  assert.deepEqual(result.filled, ["莺鸣柳"]);
  assert.deepEqual(result.unresolved, []);
});

test("同名技能已有 CD 时，其他职业的空值复用它", () => {
  const rows = [
    row({ id: "3", name: "心无旁骛", icon: "3222" }),
  ];
  const cdTable = {
    "3": { cdMs: 75000, name: "心无旁骛" },
  };
  const quickref = {
    天罗: { skills: [{ name: "心无旁骛", cd: "50s", icon: "/skills/3222.png" }] },
    惊羽: { skills: [{ name: "心无旁骛", cd: "", icon: "/skills/3222.png" }] },
  };

  fillQuickrefCds(quickref, rows, cdTable);

  assert.equal(quickref.惊羽.skills[0].cd, "50s");
});

test("没有官方调息数据时保留空值，交给前端显示 CD?", () => {
  const rows = [row({ id: "4", name: "碧海逍遥", icon: "10842" })];
  const quickref = {
    蓬莱: { skills: [{ name: "碧海逍遥", cd: "", icon: "/skills/10842.png" }] },
  };

  const result = fillQuickrefCds(quickref, rows, {});

  assert.equal(quickref.蓬莱.skills[0].cd, "");
  assert.deepEqual(result.filled, []);
  assert.deepEqual(result.unresolved, ["碧海逍遥"]);
});

test("官方 CD 为 0 时写成无，避免显示 CD?", () => {
  const rows = [row({ id: "5", name: "龙牙", icon: "637" })];
  const cdTable = { "5": { cdMs: 0, name: "龙牙" } };
  const quickref = {
    天策: { skills: [{ name: "龙牙", cd: "", icon: "/skills/637.png" }] },
  };

  fillQuickrefCds(quickref, rows, cdTable);

  assert.equal(quickref.天策.skills[0].cd, "无");
});

test("SkillID 对不上时按同名技能兜底", () => {
  const rows = [row({ id: "31003", name: "宫", icon: "7178" })];
  const cdTable = {
    "14303": { cdMs: 0, name: "宫", icon: "https://icon.jx3box.com/icon/7173.png" },
    "41196": { cdMs: 0, name: "宫", icon: "https://dl.pvp.xoyo.com/prod/icons/skill/ChangGe/1.png" },
  };
  const quickref = {
    奶歌: { skills: [{ name: "宫", cd: "", icon: "/skills/7178.png" }] },
  };

  fillQuickrefCds(quickref, rows, cdTable);

  assert.equal(quickref.奶歌.skills[0].cd, "无");
});

test("同名多版本时优先匹配相同的 JX3Box 图标 ID", () => {
  const rows = [row({ id: "99999", name: "鸿蒙天禁", icon: "13878" })];
  const cdTable = {
    "24385": { cdMs: 60000, name: "鸿蒙天禁", icon: "https://icon.jx3box.com/icon/13878.png" },
    "33038": { cdMs: 65000, name: "鸿蒙天禁", icon: "https://dl.pvp.xoyo.com/prod/icons/skill/YanTian/1.png" },
  };
  const quickref = {
    衍天: { skills: [{ name: "鸿蒙天禁", cd: "", icon: "/skills/13878.png" }] },
  };

  fillQuickrefCds(quickref, rows, cdTable);

  assert.equal(quickref.衍天.skills[0].cd, "60s");
});
