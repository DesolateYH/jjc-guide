import test from "node:test";
import assert from "node:assert/strict";
import {
  DEFAULT_FIVE_MARKS,
  MAX_MONITOR_SLOTS,
  buildMonitorRows,
  defaultMarkForSlot,
  formatNextCd,
  formatSkillCd,
  monitorEmptyStateText,
  monitorRowCountFromConfig,
  recommendedRects1920x1080,
  summarizeMonitorHeader,
  visibleMonitorSlots,
} from "../src/monitor-hud.ts";
import { MAX_VOICE_VOLUME, getVoiceVolume, setVoiceVolume } from "../src/voice-player.ts";

function skill(overrides = {}) {
  return {
    name: "啸日",
    remaining_charges: 2,
    max_charges: 2,
    next_ready_secs: 0,
    ...overrides,
  };
}

function enemy(overrides = {}) {
  return {
    slot: 0,
    class_name: "藏剑",
    target_label: "白云",
    active_buffs: [],
    stun_breaks: [],
    catchable: false,
    ...overrides,
  };
}

function status(overrides = {}) {
  return {
    running: false,
    snapshots: [],
    rules_loaded: 0,
    voice_clips: 0,
    templates_loaded: 0,
    ...overrides,
  };
}

test("formatSkillCd 满层显示 技能名 n/n 且不带 CD 后缀", () => {
  assert.equal(
    formatSkillCd(skill({ remaining_charges: 2, max_charges: 2, next_ready_secs: 0 })),
    "啸日 2/2"
  );
  // 满层时即便快照残留正秒数也不显示冷却。
  assert.equal(
    formatSkillCd(skill({ remaining_charges: 3, max_charges: 3, next_ready_secs: 9.8 })),
    "啸日 3/3"
  );
});

test("formatSkillCd 单层冷却显示剩余充能与向上取整的秒数", () => {
  assert.equal(
    formatSkillCd(skill({ remaining_charges: 1, max_charges: 2, next_ready_secs: 11.2 })),
    "啸日 1/2 (12s)"
  );
  assert.equal(
    formatSkillCd(skill({ name: "凭虚御风", remaining_charges: 2, max_charges: 3, next_ready_secs: 7 })),
    "凭虚御风 2/3 (7s)"
  );
});

test("formatSkillCd 多层全部转空时显示 0/n 与当前层 CD", () => {
  assert.equal(
    formatSkillCd(skill({ remaining_charges: 0, max_charges: 2, next_ready_secs: 24 })),
    "啸日 0/2 (24s)"
  );
  assert.equal(
    formatSkillCd(skill({ name: "无惧", remaining_charges: 0, max_charges: 1, next_ready_secs: 18.4 })),
    "无惧 0/1 (19s)"
  );
});

test("formatSkillCd 不足 1 秒仍向上取整，非法秒数兜底为 0s", () => {
  assert.equal(
    formatSkillCd(skill({ remaining_charges: 0, max_charges: 2, next_ready_secs: 0.05 })),
    "啸日 0/2 (1s)"
  );
  assert.equal(
    formatSkillCd(skill({ remaining_charges: 0, max_charges: 2, next_ready_secs: -3 })),
    "啸日 0/2 (0s)"
  );
  assert.equal(
    formatSkillCd(skill({ remaining_charges: 0, max_charges: 2, next_ready_secs: Number.NaN })),
    "啸日 0/2 (0s)"
  );
});

test("formatSkillCd 异常充能数值被收敛到合法区间", () => {
  // 后端 max_charges 至少为 1；前端对异常快照同样避免出现 0/0。
  assert.equal(
    formatSkillCd(skill({ remaining_charges: 0, max_charges: 0, next_ready_secs: 5 })),
    "啸日 0/1 (5s)"
  );
  // 剩余层数超过上限时按满层处理。
  assert.equal(
    formatSkillCd(skill({ remaining_charges: 5, max_charges: 2, next_ready_secs: 5 })),
    "啸日 2/2"
  );
});

test("summarizeMonitorHeader 运行中显示规则数、语音数与可抓数 0", () => {
  const text = summarizeMonitorHeader(
    status({ running: true, rules_loaded: 8, voice_clips: 20 })
  );
  assert.equal(text, "运行中 · 规则 8 / 语音 20 · 可抓 0");
});

test("summarizeMonitorHeader 已停止时明确显示 已停止", () => {
  const text = summarizeMonitorHeader(
    status({ running: false, rules_loaded: 5, voice_clips: 12 })
  );
  assert.equal(text, "已停止 · 规则 5 / 语音 12 · 可抓 0");
  assert.match(text, /已停止/);
  assert.doesNotMatch(text, /运行中/);
});

test("summarizeMonitorHeader 统计存在可抓目标的数量", () => {
  const text = summarizeMonitorHeader(
    status({
      running: true,
      rules_loaded: 5,
      voice_clips: 12,
      snapshots: [
        enemy({ slot: 0, target_label: "白云", catchable: true }),
        enemy({ slot: 1, target_label: "小剑", catchable: false }),
        enemy({ slot: 2, target_label: "天策", catchable: false }),
      ],
    })
  );
  assert.equal(text, "运行中 · 规则 5 / 语音 12 · 可抓 1");
});

test("summarizeMonitorHeader 多个可抓目标逐个计数", () => {
  const text = summarizeMonitorHeader(
    status({
      running: true,
      rules_loaded: 5,
      voice_clips: 12,
      snapshots: [
        enemy({ slot: 0, target_label: "白云", catchable: true }),
        enemy({ slot: 1, target_label: "小剑", catchable: true }),
        enemy({ slot: 2, target_label: "藏剑", catchable: false }),
      ],
    })
  );
  assert.equal(text, "运行中 · 规则 5 / 语音 12 · 可抓 2");
});

test("summarizeMonitorHeader 对缺失或非法计数兜底为 0", () => {
  const text = summarizeMonitorHeader(
    status({
      running: true,
      rules_loaded: undefined,
      voice_clips: -4,
      snapshots: undefined,
    })
  );
  assert.equal(text, "运行中 · 规则 0 / 语音 0 · 可抓 0");
});

test("summarizeMonitorHeader 统计 5 个敌方目标中的多个可抓目标", () => {
  const text = summarizeMonitorHeader(
    status({
      running: true,
      rules_loaded: 5,
      voice_clips: 12,
      snapshots: [
        enemy({ slot: 0, target_label: "白云", class_name: "藏剑", catchable: true }),
        enemy({ slot: 1, target_label: "小剑", class_name: "天策", catchable: false }),
        enemy({ slot: 2, target_label: "斧头", class_name: "万花", catchable: true }),
        enemy({ slot: 3, target_label: "钩子", class_name: "丐帮", catchable: true }),
        enemy({ slot: 4, target_label: "红鼓", class_name: "苍云", catchable: false }),
      ],
    })
  );
  assert.equal(text, "运行中 · 规则 5 / 语音 12 · 可抓 3");
});

test("visibleMonitorSlots 为 5 个敌方目标返回 5 行", () => {
  const snapshots = Array.from({ length: 5 }, (_, slot) =>
    enemy({ slot, target_label: `${slot + 1}号位` })
  );
  assert.deepEqual(visibleMonitorSlots(snapshots), [0, 1, 2, 3, 4]);
  assert.equal(visibleMonitorSlots(snapshots).length, MAX_MONITOR_SLOTS);
});

test("visibleMonitorSlots 超过 5 个目标时截断为最多 5 行", () => {
  const snapshots = Array.from({ length: 7 }, (_, slot) => enemy({ slot }));
  assert.deepEqual(visibleMonitorSlots(snapshots), [0, 1, 2, 3, 4]);
});

test("visibleMonitorSlots 缺少 slot 时按数组下标回退，无快照时返回空", () => {
  assert.deepEqual(visibleMonitorSlots([]), []);
  assert.deepEqual(visibleMonitorSlots(undefined), []);
  assert.deepEqual(
    visibleMonitorSlots([
      { ...enemy(), slot: undefined, target_label: "无名" },
      { ...enemy(), slot: 3, target_label: "四号" },
    ]),
    [0, 3]
  );
});

test("无快照时提示等待识别或开启监控", () => {
  assert.match(monitorEmptyStateText(true), /等待识别/);
  assert.match(monitorEmptyStateText(false), /开启/);
});

test("recommendedRects1920x1080 默认 3 人 3 行且与显式传 3 一致", () => {
  const three = recommendedRects1920x1080();
  assert.equal(three.buff_row_starts.length, 3);
  assert.equal(three.mark_slots.length, 3);
  assert.deepEqual(three, recommendedRects1920x1080(3));
});

test("recommendedRects1920x1080(5) 返回 5 行，前 3 行与 3 人一致", () => {
  const three = recommendedRects1920x1080(3);
  const five = recommendedRects1920x1080(5);
  assert.equal(five.buff_row_starts.length, 5);
  assert.equal(five.mark_slots.length, 5);
  assert.deepEqual(five.buff_row_starts.slice(0, 3), three.buff_row_starts);
  assert.deepEqual(five.mark_slots.slice(0, 3), three.mark_slots);
  assert.ok(five.buff_row_starts[3].y > five.buff_row_starts[2].y);
  assert.ok(five.buff_row_starts[4].y > five.buff_row_starts[3].y);
  assert.equal(recommendedRects1920x1080(8).buff_row_starts.length, MAX_MONITOR_SLOTS);
});

test("monitorRowCountFromConfig 根据已保存配置推断 3 人或 5 人", () => {
  const base = {
    enabled: true,
    fps: 5,
    max_slots_per_row: 8,
    icon_gap_px: 2,
    match_threshold: 0.72,
  };
  const three = recommendedRects1920x1080(3);
  const five = recommendedRects1920x1080(5);
  assert.equal(monitorRowCountFromConfig(undefined), 3);
  assert.equal(
    monitorRowCountFromConfig({ ...base, buff_row_starts: [], mark_slots: [] }),
    3
  );
  assert.equal(
    monitorRowCountFromConfig({
      ...base,
      buff_row_starts: three.buff_row_starts,
      mark_slots: three.mark_slots,
    }),
    3
  );
  assert.equal(
    monitorRowCountFromConfig({
      ...base,
      buff_row_starts: five.buff_row_starts,
      mark_slots: five.mark_slots,
    }),
    5
  );
  assert.equal(
    monitorRowCountFromConfig({
      ...base,
      buff_row_starts: [],
      mark_slots: five.mark_slots,
    }),
    5
  );
});

test("DEFAULT_FIVE_MARKS 固定为 5 个默认团队标记", () => {
  assert.deepEqual([...DEFAULT_FIVE_MARKS], ["白云", "小剑", "斧头", "钩子", "红鼓"]);
  assert.equal(DEFAULT_FIVE_MARKS.length, MAX_MONITOR_SLOTS);
});

test("defaultMarkForSlot 按槽位返回默认标记并对越界兜底", () => {
  assert.deepEqual(
    Array.from({ length: MAX_MONITOR_SLOTS }, (_, slot) => defaultMarkForSlot(slot)),
    [...DEFAULT_FIVE_MARKS]
  );
  assert.equal(defaultMarkForSlot(9), "10号位");
  assert.equal(defaultMarkForSlot(Number.NaN), "标记");
});

test("formatNextCd 无数据/非法秒数显示 —", () => {
  assert.equal(formatNextCd(null), "—");
  assert.equal(formatNextCd(undefined), "—");
  assert.equal(formatNextCd(Number.NaN), "—");
  assert.equal(formatNextCd(Number.POSITIVE_INFINITY), "—");
});

test("formatNextCd 0 秒显示就绪并附带满层/可用技能", () => {
  const burst = skill({ name: "莺鸣柳", remaining_charges: 1, max_charges: 1, next_ready_secs: 0 });
  assert.equal(formatNextCd(0), "就绪");
  assert.equal(formatNextCd(0, [burst]), "就绪 · 莺鸣柳 1/1");
  // 多个可用技能时优先满层、层数更多的技能，并附带 +N 折叠计数。
  assert.equal(
    formatNextCd(0, [
      skill({ name: "啸日", remaining_charges: 1, max_charges: 2, next_ready_secs: 0 }),
      skill({ name: "凭虚御风", remaining_charges: 2, max_charges: 2, next_ready_secs: 0 }),
    ]),
    "就绪 · 凭虚御风 2/2 +1"
  );
  // 负数按已就绪处理；0 层冷却中的技能不参与可用技能选择。
  assert.equal(
    formatNextCd(-2, [
      skill({ name: "啸日", remaining_charges: 0, max_charges: 2, next_ready_secs: 5 }),
      skill({ name: "无惧", remaining_charges: 1, max_charges: 1, next_ready_secs: 0 }),
    ]),
    "就绪 · 无惧 1/1"
  );
});

test("formatNextCd 正秒数向上取整并附带最快转好的技能与充能", () => {
  assert.equal(formatNextCd(18), "18s");
  assert.equal(formatNextCd(0.05), "1s");
  assert.equal(
    formatNextCd(12.1, [
      skill({ name: "啸日", remaining_charges: 0, max_charges: 2, next_ready_secs: 12.1 }),
    ]),
    "13s · 啸日 0/2"
  );
  assert.equal(
    formatNextCd(18.2, [
      skill({ name: "无惧", remaining_charges: 0, max_charges: 1, next_ready_secs: 18.2 }),
      skill({ name: "啸日", remaining_charges: 0, max_charges: 2, next_ready_secs: 11.4 }),
    ]),
    "19s · 啸日 0/2 +1"
  );
  // 异常 max_charges 仍收敛为合法充能显示。
  assert.equal(
    formatNextCd(5, [
      skill({ name: "啸日", remaining_charges: 0, max_charges: 0, next_ready_secs: 5 }),
    ]),
    "5s · 啸日 0/1"
  );
});

test("buildMonitorRows 无快照或未识别出标记时不展示空行", () => {
  assert.deepEqual(buildMonitorRows(undefined), []);
  assert.deepEqual(buildMonitorRows([]), []);
  assert.deepEqual(
    buildMonitorRows([enemy({ slot: 0, mark_label: "", class_name: "藏剑" })]),
    []
  );
});

test("buildMonitorRows 只展示已识别出标点的槽位", () => {
  const rows = buildMonitorRows([
    enemy({ slot: 4, mark_label: "飞镖", class_name: "苍云" }),
    enemy({ slot: 1, mark_label: "棒槌", class_name: "天策" }),
    enemy({ slot: 3, mark_label: "", class_name: "丐帮" }),
  ]);
  assert.equal(rows.length, 2);
  assert.equal(rows[0].slot, 1);
  assert.equal(rows[0].markLabel, "棒槌");
  assert.equal(rows[0].className, "天策");
  assert.equal(rows[1].slot, 4);
  assert.equal(rows[1].markLabel, "飞镖");
  assert.equal(rows[1].className, "苍云");
});

test("buildMonitorRows 展示正在进行的爆发/解控与下个 CD 文本和状态", () => {
  const rows = buildMonitorRows([
    enemy({
      slot: 2,
      mark_label: "斧头",
      class_name: "藏剑",
      active_bursts: ["莺鸣柳"],
      active_defenses: ["啸日"],
      burst_skills: [
        skill({ name: "莺鸣柳", remaining_charges: 1, max_charges: 1, next_ready_secs: 0 }),
      ],
      stun_breaks: [
        skill({ name: "啸日", remaining_charges: 0, max_charges: 2, next_ready_secs: 12.1 }),
      ],
      next_burst_ready_secs: 0,
      next_stun_break_ready_secs: 12.1,
      catchable: true,
    }),
  ]);
  assert.equal(rows.length, 1);
  const row = rows[0];
  assert.equal(row.slot, 2);
  assert.equal(row.markLabel, "斧头");
  assert.equal(row.className, "藏剑");
  assert.equal(row.catchable, true);
  assert.deepEqual(row.activeBursts, ["莺鸣柳"]);
  assert.deepEqual(row.activeDefenses, ["啸日"]);
  assert.equal(row.burstCdText, "就绪 · 莺鸣柳 1/1");
  assert.equal(row.burstCdState, "ready");
  assert.equal(row.stunBreakCdText, "13s · 啸日 0/2");
  assert.equal(row.stunBreakCdState, "cooling");
});

test("buildMonitorRows 冷却中的爆发 CD 与无数据解控回退", () => {
  const rows = buildMonitorRows([
    enemy({
      slot: 0,
      mark_label: "白云",
      burst_skills: [
        skill({ name: "风来吴山", remaining_charges: 0, max_charges: 1, next_ready_secs: 17.2 }),
      ],
      next_burst_ready_secs: 17.2,
      next_stun_break_ready_secs: null,
    }),
  ]);
  assert.equal(rows[0].burstCdText, "18s · 风来吴山 0/1");
  assert.equal(rows[0].burstCdState, "cooling");
  assert.equal(rows[0].stunBreakCdText, "—");
  assert.equal(rows[0].stunBreakCdState, "unknown");
  assert.equal(rows[0].catchable, false);
});

test("setVoiceVolume 支持 0~2.0（0%~200%）区间并钳制越界值", () => {
  assert.equal(MAX_VOICE_VOLUME, 2.0);
  setVoiceVolume(1.5);
  assert.equal(getVoiceVolume(), 1.5);
  setVoiceVolume(2.0);
  assert.equal(getVoiceVolume(), 2.0);
  setVoiceVolume(2.8);
  assert.equal(getVoiceVolume(), 2.0);
  setVoiceVolume(-0.5);
  assert.equal(getVoiceVolume(), 0);
  setVoiceVolume(Number.NaN);
  assert.equal(getVoiceVolume(), 0);
  setVoiceVolume(1.0);
  assert.equal(getVoiceVolume(), 1.0);
});
