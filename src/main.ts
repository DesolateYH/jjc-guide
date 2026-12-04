import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import "./overlay.css";
import { initAutoUpdate } from "./update";
import { renderCard, renderPicker, whenClassIconsReady, pendingNapcatSave, renderTalentBar, hideTalentTooltip, type TalentScan, type TalentMetrics, type TalentAssets } from "./ui";
import { knownTalentNames, replaceSlotName } from "./talent-edit";
import { dismissToast, failToast, startToast, succeedToast } from "./toast";

const root = document.getElementById("app")!;
// 同步建立外壳：拖动条 + 折叠按钮常驻，选择器在上、攻略卡在下。
// 这样 get_config 返回前触发的事件也有稳定的 DOM 目标。
root.innerHTML = `<div class="overlay">
  <div class="dragbar" data-tauri-drag-region>
    <span class="dragbar-title" data-tauri-drag-region>JJC 攻略助手</span>
    <div class="dragbar-actions">
      <button id="update" class="collapse-btn update-btn" type="button" title="检查更新" aria-label="检查更新" hidden>↑</button>
      <button id="push" class="collapse-btn push-btn" type="button" title="发送到 QQ 群" aria-label="发送到 QQ 群" hidden>推</button>
      <button id="fontsize" class="collapse-btn font-btn" type="button" title="字体大小：标准" aria-label="调整字体大小">A</button>
      <button id="collapse" class="collapse-btn" type="button" title="折叠" aria-label="折叠面板" aria-expanded="true">−</button>
      <button id="close" class="collapse-btn close-btn" type="button" title="关闭" aria-label="关闭攻略助手">×</button>
    </div>
  </div>
  <div class="overlay-body" id="overlay-body">
    <div id="update-panel" class="update-panel" hidden aria-live="polite"></div>
    <div id="picker"></div>
    <div id="talent-bar"></div>
    <div id="card"></div>
  </div>
</div>`;
// 注意：Tauri 2 的 data-tauri-drag-region 需要 capabilities/default.json 放行
// "core:window:allow-start-dragging"（core:window:default 不包含该权限）。

// 与 data/classes.json 的 key 完全一致（心法名，而非门派名）。
const ALL = [
  "丐帮", "明教", "藏剑", "天策", "太虚剑意", "霸刀", "蓬莱", "刀宗", "苍云", "段氏",
  "天罗", "无方", "冰心", "气纯", "莫问", "花间", "万灵", "毒经", "衍天", "惊羽",
  "奶花", "奶秀", "奶药", "奶歌", "奶毒",
];

let current: any = null;
let latestMetrics: unknown = null;
let talentSeq = 0;
let talentScan: TalentScan | null = null;
let talentMetrics: TalentMetrics | null = null;
// 奇穴图标/说明与阵容无关：启动后拉取一次并缓存；命令失败或返回空表时
// 归属条由 ui 自行退化为纯文字，不阻断识别流程。
let talentAssets: TalentAssets | null = null;
let talentAssetsTask: Promise<TalentAssets | null> | null = null;

function loadTalentAssets(): Promise<TalentAssets | null> {
  if (!talentAssetsTask) {
    talentAssetsTask = invoke<TalentAssets>("get_talent_assets")
      .then((assets) => {
        talentAssets = assets ?? null;
        return talentAssets;
      })
      .catch(() => null)
      .then((assets) => {
        // 资产晚于扫描到达时补一次渲染，让已显示的归属条带上图标。
        if (assets && talentScan) refreshTalentBar();
        return assets;
      });
  }
  return talentAssetsTask;
}
// 推送配置快照（启动时读取）与最近一次推送结果行；cfg 为模块级，
// 任何 set_config 前都基于同一份快照合并，避免写回旧值。
let cfg: any = null;

function cardRoot(): HTMLElement {
  return document.getElementById("card")!;
}

function renderCurrent(): void {
  if (current) renderCard(cardRoot(), current, latestMetrics);
}

// 识别结果摘要：三个敌方槽位的名字，全未知时明确告知。
function enemySummary(card: any): string {
  const enemies: unknown = card?.enemies;
  return Array.isArray(enemies) && enemies.length > 0
    ? enemies.map((n) => String(n)).join(" / ")
    : "未识别到敌人";
}

function refreshTalentBar(): void {
  const el = document.getElementById("talent-bar")!;
  if (!talentScan) {
    hideTalentTooltip();
    el.innerHTML = "";
    return;
  }
  const detail =
    talentMetrics && talentMetrics.seq === talentScan.seq
      ? `耗时 ${talentMetrics.ms}ms · 槽位档案 ${talentMetrics.slot_profile}`
      : "";
  void renderTalentBar(
    el,
    talentScan,
    current?.enemies ?? [],
    detail,
    assignTalent,
    talentAssets,
    replaceTalentSlot
  );
}

// 手动校正槽位：更新当前扫描并重绘归属条；后续归属提交使用校正后的名单。
function replaceTalentSlot(slotIndex: number, name: string): void {
  if (!talentScan) return;
  talentScan = {
    ...talentScan,
    slots: replaceSlotName(talentScan.slots, slotIndex, name),
  };
  refreshTalentBar();
}

async function assignTalent(cls: string): Promise<void> {
  const scan = talentScan;
  if (!scan) return;
  const epoch = talentSeq; // 捕获不自增：只有热键/picker 的重置才会让 talentSeq++
  startToast("talent", "正在生成奇穴应对…");
  try {
    // 手动校正后的槽位名同样进入归属名单；空位数仍由后端按 9 - 名单长度计算。
    const card: any = await invoke("assign_talents", {
      className: cls,
      talents: knownTalentNames(scan.slots),
    });
    if (epoch !== talentSeq) return; // 期间发生了阵容重置/新扫描，丢弃过期归属结果
    current = card;
    talentScan = null;
    talentMetrics = null;
    renderCurrent();
    refreshTalentBar();
    succeedToast("talent", `已归属到${cls}`);

    // 归属成功即展开长攻略：新小节是本次操作的可见结果（评审 Task 8 Important #1，控制器决策）。
    if (current?.sections?.some((s: any) => s.title === "对方奇穴针对性应对")) {
      const toggle = document.querySelector<HTMLButtonElement>("#toggle-guide");
      const long = document.querySelector<HTMLElement>(".long-guide");
      if (toggle && long && long.hidden) {
        long.hidden = false;
        toggle.textContent = "收起完整攻略";
        toggle.setAttribute("aria-expanded", "true");
      }
    }
  } catch (e) {
    if (epoch !== talentSeq) return;
    refreshTalentBar(); // 重新启用归属按钮，便于原地重试
    failToast("talent", "归属失败：" + String(e));
  }
}

// 在对应热键输入框下方维护一行 picker-note 状态提示；text 为空则隐藏
// （保留节点，非移除，避免下次刷新反复重建 DOM），非空时以 is-warn 高亮。
function showHotkeyNote(field: "hotkey" | "talent_hotkey" | "push_hotkey", text: string): void {
  const input = document.querySelector<HTMLInputElement>(
    `#picker .hotkey-input[data-field="${field}"]`
  );
  const row = input?.closest(".row");
  if (!row) return;
  const id = `hotkey-note-${field}`;
  let note = document.getElementById(id);
  if (!note) {
    if (!text) return;
    note = document.createElement("div");
    note.id = id;
    note.className = "picker-note is-warn";
    row.insertAdjacentElement("afterend", note);
  }
  note.textContent = text;
  note.hidden = !text;
}

// 图标清单通常先于识别结果到达；若晚到则补一次渲染，让首张卡片也带上图标。
void whenClassIconsReady().then(renderCurrent);
// 奇穴资产同样后台预取；失败静默，不影响归属条的文字兜底。
void loadTalentAssets();

// 折叠只隐藏选择器与卡片，保留拖动条；窗口本身不做 resize（避免额外后端依赖）。
(() => {
  const shell = root.querySelector<HTMLElement>(".overlay");
  const btn = root.querySelector<HTMLButtonElement>("#collapse");
  if (!shell || !btn) return;

  // 阻止拖动区域吞掉按钮的 mousedown。
  btn.addEventListener("mousedown", (e) => e.stopPropagation());
  btn.addEventListener("click", () => {
    const collapsed = shell.classList.toggle("collapsed");
    btn.textContent = collapsed ? "+" : "−";
    btn.title = collapsed ? "展开" : "折叠";
    btn.setAttribute("aria-label", collapsed ? "展开面板" : "折叠面板");
    btn.setAttribute("aria-expanded", String(!collapsed));
  });

  const closeBtn = root.querySelector<HTMLButtonElement>("#close");
  closeBtn?.addEventListener("mousedown", (e) => e.stopPropagation());
  closeBtn?.addEventListener("click", () => {
    void getCurrentWindow().close().catch((err) => {
      console.error("close window failed", err);
    });
  });

  const fontBtn = root.querySelector<HTMLButtonElement>("#fontsize");
  if (fontBtn) {
    fontBtn.addEventListener("mousedown", (e) => e.stopPropagation());
    let level = 0;
    try {
      const saved = localStorage.getItem("jjc-font-level");
      level = saved === "large" ? 1 : saved === "xlarge" ? 2 : 0;
    } catch {
      level = 0;
    }
    const applyFont = (): void => {
      shell.classList.toggle("font-large", level === 1);
      shell.classList.toggle("font-xlarge", level === 2);
      fontBtn.textContent = level === 0 ? "A" : level === 1 ? "A+" : "A++";
      fontBtn.title =
        level === 0 ? "字体大小：标准" : level === 1 ? "字体大小：大" : "字体大小：特大";
      try {
        localStorage.setItem("jjc-font-level", level === 0 ? "normal" : level === 1 ? "large" : "xlarge");
      } catch {
        // localStorage 不可用时仅本次生效。
      }
    };
    fontBtn.addEventListener("click", () => {
      level = (level + 1) % 3;
      applyFont();
    });
    applyFont();
  }
})();

void initAutoUpdate();

// 「推」按钮：先声明供下方启动 IIFE 按配置控显隐，事件绑定在文件尾部。
const pushBtn = root.querySelector<HTMLButtonElement>("#push")!;

(async () => {
  cfg = await invoke("get_config");
  pushBtn.hidden = !cfg?.napcat?.enabled;
  let manualSeq = 0;

  // 热键注册状态：setup 期注册失败对用户可见的唯一途径。
  // 返回 [阵容热键, 奇穴热键] 是否真的注册成功。
  const refreshHotkeyStatus = async (): Promise<void> => {
    let status: [boolean, boolean];
    try {
      status = await invoke<[boolean, boolean]>("hotkey_status");
    } catch (e) {
      console.error("hotkey_status failed", e);
      return;
    }
    // 两个热键解析后相等（config.json 被手改）时：奇穴热键实际未生效，
    // 即使 is_registered 都返回 true 也要单独提示。
    const norm = (s: unknown): string =>
      typeof s === "string" ? s.trim().replace(/\s+/g, "").toLowerCase() : "";
    const duplicated =
      norm(cfg.hotkey).length > 0 && norm(cfg.hotkey) === norm(cfg.talent_hotkey);
    showHotkeyNote(
      "hotkey",
      status[0] ? "" : `⚠ ${cfg.hotkey} 未生效（可能被其他程序占用），重新按下组合键保存即可重试`
    );
    showHotkeyNote(
      "talent_hotkey",
      duplicated
        ? "⚠ 两个热键相同，奇穴热键未生效"
        : status[1]
          ? ""
          : `⚠ ${cfg.talent_hotkey} 未生效（可能被其他程序占用），重新按下组合键保存即可重试`
    );
  };

  renderPicker(
    document.getElementById("picker")!,
    cfg,
    ALL,
    async (own: string, enemies: string[]) => {
      // 手动修改后旧识别结果立即失效。快速连选时只应用最后一次结果。
      const seq = ++manualSeq;
      latestMetrics = null;
      renderCurrent();
      try {
        // 先回写本地快照再保存，否则后续任何 set_config 都会写回旧 own_combo。
        cfg = { ...cfg, own_combo: own };
        await invoke("set_config", { cfg });
        const card = await invoke("manual_analyze", { enemies });
        if (seq !== manualSeq) return;
        current = card;
        talentScan = null;
        talentMetrics = null;
        talentSeq++; // 手动纠正同样是阵容识别重置点，作废在途奇穴扫描
        refreshTalentBar();
        dismissToast("talent"); // 旧奇穴动作已被本次阵容重置作废
        succeedToast("manual", "攻略已更新");
        renderCard(cardRoot(), current, null);
      } catch (e) {
        failToast("manual", "更新攻略失败：" + String(e));
      }
    },
    async (field: "hotkey" | "talent_hotkey" | "push_hotkey", value: string) => {
      const next =
        field === "push_hotkey"
          ? { ...cfg, napcat: { ...cfg.napcat, push_hotkey: value } }
          : { ...cfg, [field]: value };
      await invoke("set_config", { cfg: next }); // 注册/校验失败时 reject，由 ui 回滚
      Object.assign(cfg, next); // 成功后同步本地快照，避免后续 set_config 写回旧热键
      await refreshHotkeyStatus(); // 保存后重新查询，刷新未生效提示
    },
    async (patch: {
      url?: string;
      token?: string;
      group_id?: number;
      enabled?: boolean;
    }) => {
      const next = { ...cfg, napcat: { ...cfg.napcat, ...patch } };
      await invoke("set_config", { cfg: next }); // 热键非法/冲突等失败 reject
      cfg = next;
      pushBtn.hidden = !cfg?.napcat?.enabled; // 启用状态变化即时控按钮显隐
    }
  );

  await refreshHotkeyStatus();
})();

listen("trigger-analyze", () => {
  // 开始新一轮识别时先清掉旧置信度，避免新卡片短暂配旧数据。
  latestMetrics = null;
  renderCurrent();
  talentScan = null;
  talentMetrics = null;
  talentSeq++; // 作废 in-flight 的奇穴扫描响应（质量评审 Task 4 Rec #1：与后端 reset 竞态）
  refreshTalentBar();
  dismissToast("talent"); // 阵容重置会作废旧扫描/归属，旧提示不再有效
  startToast("lineup", "正在识别阵容…");
  invoke<any>("analyze")
    .then((card) => {
      succeedToast("lineup", `阵容识别完成：${enemySummary(card)}`);
    })
    .catch((e) => {
      failToast("lineup", "阵容识别失败：" + String(e));
    });
});

listen("analysis-result", (e: any) => {
  current = e.payload;
  renderCurrent();
  talentScan = null;
  talentMetrics = null;
  talentSeq++; // 后端已重置状态，前端同步清条并作废在途 seq
  refreshTalentBar();
  dismissToast("talent");
});

listen("analysis-metrics", (e: any) => {
  latestMetrics = e.payload ?? null;
  renderCurrent();
});

listen("trigger-talent-analyze", () => {
  // 开始新一轮扫描：先清掉旧条与旧指标，错误也先隐藏。
  const el = document.getElementById("talent-bar")!;
  hideTalentTooltip();
  el.innerHTML = "";
  talentMetrics = null;
  talentScan = null;
  const seq = ++talentSeq;
  startToast("talent", "正在扫描奇穴…");
  invoke<TalentScan>("analyze_talents", { seq })
    .then((res: TalentScan) => {
      if (seq !== talentSeq) return; // 只应用最后一次结果（spec §8）
      talentScan = res;
      refreshTalentBar();
      const matched = res.slots.filter((s) => s.matched).length;
      succeedToast("talent", `奇穴识别完成（${matched}/${res.slots.length}）`);
    })
    .catch((e) => {
      if (seq !== talentSeq) return;
      hideTalentTooltip();
      el.innerHTML = "";
      failToast("talent", "奇穴识别失败：" + String(e));
    });
});

listen("talent-metrics", (e: any) => {
  talentMetrics = e.payload ?? null;
  if (talentScan) refreshTalentBar();
});

pushBtn.addEventListener("mousedown", (e) => e.stopPropagation());
pushBtn.addEventListener("click", async () => {
  if (pushBtn.disabled) return;
  pushBtn.disabled = true;
  const old = pushBtn.textContent;
  pushBtn.textContent = "…";
  try {
    await pendingNapcatSave; // 等进行中的配置保存落盘，避免推送读到旧配置
    await invoke("push_message");
    succeedToast("push", "已发送到群");
  } catch (e) {
    failToast("push", "推送失败：" + String(e));
  } finally {
    pushBtn.disabled = false;
    pushBtn.textContent = old;
  }
});

// 后端拿到推送防重守卫后发 push-started；按钮与热键共用同一提示。
listen("push-started", () => {
  startToast("push", "正在推送…");
});

// 全局热键推送的结果由后端 push-result 事件回传。
listen("push-result", (e: any) => {
  const p = e?.payload;
  if (p?.ok) succeedToast("push", "已发送到群");
  else failToast("push", "推送失败：" + String(p?.error ?? "未知错误"));
});
