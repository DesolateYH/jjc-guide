import { invoke, isTauri } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow, LogicalSize } from "@tauri-apps/api/window";
import "./overlay.css";
import { initAutoUpdate } from "./update";
import {
  applyFrontendData,
  refreshPickerOptions,
  renderCard,
  renderEmptyCard,
  renderManualTalentPicker,
  renderPicker,
  syncUpdateDrawer,
  whenClassIconsReady,
  pendingNapcatSave,
  renderTalentBar,
  hideTalentTooltip,
  hideSkillTooltip,
  type CardRenderOptions,
  type FrontendDataPayload,
  type TalentScan,
  type TalentMetrics,
  type TalentAssets,
} from "./ui";
import { knownTalentNames, replaceSlotName } from "./talent-edit";
import {
  pruneTalentsForEnemies,
  setClassTalentsInMap,
  toggleSelectedTalent,
  type ClassTalentOption,
} from "./talent-picker-state";
import { dismissToast, failToast, startToast, succeedToast } from "./toast";
import {
  renderMonitorHud,
  type BuffMonitorConfig,
  type BuffMonitorStatus,
  type EnemyStatusSnapshot,
} from "./monitor-hud";
import {
  enqueueVoicePayload,
  playVoiceNow,
  setVoiceVolume,
  type VoiceAudioPayload,
} from "./voice-player";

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
    <div id="monitor-hud"></div>
    <div id="talent-bar"></div>
    <div id="talent-picker"></div>
    <div id="card"></div>
  </div>
</div>`;
// 注意：Tauri 2 的 data-tauri-drag-region 需要 capabilities/default.json 放行
// "core:window:allow-start-dragging"（core:window:default 不包含该权限）。

// 与 data/classes.json 的 key 完全一致（心法名，而非门派名；热更新后会动态刷新）。
let ALL = [
  "丐帮", "明教", "藏剑", "天策", "太虚剑意", "霸刀", "蓬莱", "刀宗", "苍云", "段氏",
  "天罗", "无方", "冰心", "气纯", "莫问", "花间", "万灵", "毒经", "衍天", "惊羽",
  "奶花", "奶秀", "奶药", "奶歌", "奶毒",
];

let current: any = null;
let latestMetrics: unknown = null;
let talentSeq = 0;
let talentScan: TalentScan | null = null;
let talentMetrics: TalentMetrics | null = null;
// 已归属/手动选择的敌方奇穴映射（className -> talents），与后端 TalentState.assigned 同步。
let assignedTalents: Record<string, string[]> = {};
let openTalentPickerClass: string | null = null;
let talentPickerQuery = "";
let talentPickerOnlyGuide = false;
let talentPickerLoading = false;
let talentPickerSaving = false;
let talentPickerLoadSeq = 0;
const classTalentsCache = new Map<string, ClassTalentOption[]>();
// 奇穴图标/说明与阵容无关：启动后拉取一次并缓存；命令失败或返回空表时
// 归属条由 ui 自行退化为纯文字，不阻断识别流程。
let talentAssets: TalentAssets | null = null;
let talentAssetsTask: Promise<TalentAssets | null> | null = null;

function loadTalentAssets(force = false): Promise<TalentAssets | null> {
  if (force || !talentAssetsTask) {
    talentAssetsTask = invoke<TalentAssets>("get_talent_assets")
      .then((assets) => {
        talentAssets = assets ?? null;
        return talentAssets;
      })
      .catch(() => null)
      .then((assets) => {
        // 资产晚于扫描到达时补一次渲染，让已显示的归属条与手动选择器带上图标。
        if (assets && talentScan) refreshTalentBar();
        if (assets && openTalentPickerClass) refreshManualTalentPicker();
        return assets;
      });
  }
  return talentAssetsTask;
}

async function reloadFrontendData(): Promise<void> {
  if (!isTauri()) return;
  try {
    const data = await invoke<FrontendDataPayload>("get_frontend_data");
    applyFrontendData(data);
    if (Array.isArray(data.classes) && data.classes.length > 0) {
      ALL = data.classes;
    }
    const pickerEl = document.getElementById("picker");
    if (pickerEl) {
      refreshPickerOptions(pickerEl, data.combos ?? [], ALL);
    }
  } catch (e) {
    console.warn("get_frontend_data failed", e);
  }
  await loadTalentAssets(true);
}
// 推送配置快照（启动时读取）与最近一次推送结果行；cfg 为模块级，
// 任何 set_config 前都基于同一份快照合并，避免写回旧值。
let cfg: any = null;

function cardRoot(): HTMLElement {
  return document.getElementById("card")!;
}

function renderCurrent(opts?: Pick<CardRenderOptions, "preserveLongGuideOpen" | "autoOpenTalentSection">): void {
  if (current) {
    renderCard(cardRoot(), current, latestMetrics, {
      assignedTalents,
      openTalentClass: openTalentPickerClass,
      onToggleTalentPicker: (cls) => void toggleManualTalentPicker(cls),
      preserveLongGuideOpen: opts?.preserveLongGuideOpen,
      autoOpenTalentSection: opts?.autoOpenTalentSection,
    });
  } else {
    renderEmptyCard(cardRoot(), cfg?.hotkey, cfg?.talent_hotkey);
  }
}

function talentPickerRoot(): HTMLElement {
  return document.getElementById("talent-picker")!;
}

function closeManualTalentPicker(refreshCard = true): void {
  const wasOpen = openTalentPickerClass !== null;
  openTalentPickerClass = null;
  talentPickerQuery = "";
  talentPickerOnlyGuide = false;
  talentPickerLoading = false;
  talentPickerLoadSeq++;
  renderManualTalentPicker(talentPickerRoot(), null);
  if (wasOpen && refreshCard && current) {
    renderCurrent({ preserveLongGuideOpen: true });
  }
}

function refreshManualTalentPicker(): void {
  const el = talentPickerRoot();
  if (!openTalentPickerClass) {
    renderManualTalentPicker(el, null);
    return;
  }
  const cls = openTalentPickerClass;
  renderManualTalentPicker(el, {
    className: cls,
    options: classTalentsCache.get(cls) ?? [],
    selected: assignedTalents[cls] ?? [],
    loading: talentPickerLoading,
    saving: talentPickerSaving,
    query: talentPickerQuery,
    onlyWithGuide: talentPickerOnlyGuide,
    assets: talentAssets,
    onQueryChange: (q) => {
      talentPickerQuery = q;
      refreshManualTalentPicker();
    },
    onToggleOnlyGuide: (next) => {
      talentPickerOnlyGuide = next;
      refreshManualTalentPicker();
    },
    onToggleTalent: (name) => {
      const next = toggleSelectedTalent(assignedTalents[cls] ?? [], name);
      void commitClassTalents(cls, next);
    },
    onClear: () => {
      void commitClassTalents(cls, []);
    },
    onClose: () => {
      closeManualTalentPicker(true);
    },
  });
}

async function loadClassTalentsForPicker(cls: string, force = false): Promise<void> {
  const seq = ++talentPickerLoadSeq;
  if (!force && classTalentsCache.has(cls)) {
    talentPickerLoading = false;
    refreshManualTalentPicker();
    return;
  }
  talentPickerLoading = true;
  refreshManualTalentPicker();
  try {
    const [options, assigned] = await Promise.all([
      invoke<ClassTalentOption[]>("get_class_talents", { className: cls }),
      invoke<Record<string, string[]>>("get_assigned_talents").catch(() => null),
    ]);
    if (seq !== talentPickerLoadSeq || openTalentPickerClass !== cls) return;
    classTalentsCache.set(cls, Array.isArray(options) ? options : []);
    if (assigned && typeof assigned === "object") {
      assignedTalents = assigned;
    }
  } catch (e) {
    if (seq !== talentPickerLoadSeq) return;
    failToast("talent", "加载奇穴列表失败：" + String(e));
  } finally {
    if (seq === talentPickerLoadSeq && openTalentPickerClass === cls) {
      talentPickerLoading = false;
      refreshManualTalentPicker();
      if (current) renderCurrent({ preserveLongGuideOpen: true });
    }
  }
}

async function toggleManualTalentPicker(cls: string): Promise<void> {
  if (openTalentPickerClass === cls) {
    closeManualTalentPicker(true);
    return;
  }
  openTalentPickerClass = cls;
  talentPickerQuery = "";
  talentPickerOnlyGuide = false;
  if (current) renderCurrent({ preserveLongGuideOpen: true });
  // 即使命中缓存，打开时也顺带同步一次后端已归属奇穴，确保与自动识别结果完全一致。
  if (classTalentsCache.has(cls)) {
    talentPickerLoading = false;
    refreshManualTalentPicker();
    try {
      const assigned = await invoke<Record<string, string[]>>("get_assigned_talents");
      if (openTalentPickerClass === cls && assigned && typeof assigned === "object") {
        assignedTalents = assigned;
        refreshManualTalentPicker();
        if (current) renderCurrent({ preserveLongGuideOpen: true });
      }
    } catch {
      // 忽略同步失败，保留本地状态
    }
    return;
  }
  await loadClassTalentsForPicker(cls);
}

async function commitClassTalents(cls: string, nextTalents: string[]): Promise<void> {
  if (talentPickerSaving) return;
  const epoch = talentSeq;
  talentPickerSaving = true;
  refreshManualTalentPicker();
  try {
    const card: any = await invoke("set_class_talents", {
      className: cls,
      talents: nextTalents,
    });
    if (epoch !== talentSeq) return;
    current = card;
    assignedTalents = setClassTalentsInMap(assignedTalents, cls, nextTalents);
    renderCurrent({
      preserveLongGuideOpen: true,
      autoOpenTalentSection: nextTalents.length > 0,
    });
    succeedToast(
      "talent",
      nextTalents.length > 0
        ? `已更新${cls}奇穴（${nextTalents.length}）`
        : `已清空${cls}奇穴`
    );
  } catch (e) {
    if (epoch !== talentSeq) return;
    failToast("talent", "更新奇穴失败：" + String(e));
  } finally {
    talentPickerSaving = false;
    refreshManualTalentPicker();
  }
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
  const methodLabel =
    talentMetrics?.method === "windows-ocr"
      ? "OCR"
      : talentMetrics?.method === "icon-template"
        ? "模板"
        : "";
  const detail =
    talentMetrics && talentMetrics.seq === talentScan.seq
      ? [
          `耗时 ${talentMetrics.ms}ms`,
          methodLabel,
          talentMetrics.detected_class ? `心法 ${talentMetrics.detected_class}` : "",
          `画幅 ${talentMetrics.slot_profile}`,
        ]
          .filter(Boolean)
          .join(" · ")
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
    const submitted = knownTalentNames(scan.slots);
    const card: any = await invoke("assign_talents", {
      className: cls,
      talents: submitted,
    });
    if (epoch !== talentSeq) return; // 期间发生了阵容重置/新扫描，丢弃过期归属结果
    current = card;
    assignedTalents = setClassTalentsInMap(assignedTalents, cls, submitted);
    talentScan = null;
    talentMetrics = null;
    renderCurrent({ preserveLongGuideOpen: true, autoOpenTalentSection: true });
    refreshTalentBar();
    refreshManualTalentPicker();
    succeedToast("talent", `已归属到${cls}`);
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
  const warnBadge = document.getElementById("hotkeys-warn-badge");
  if (warnBadge) {
    const hasWarn = Array.from(
      document.querySelectorAll<HTMLElement>('[id^="hotkey-note-"]')
    ).some((el) => !el.hidden && (el.textContent?.trim().length ?? 0) > 0);
    warnBadge.hidden = !hasWarn;
  }
}

// 图标清单通常先于识别结果到达；若晚到则补一次渲染，让首张卡片也带上图标。
void whenClassIconsReady().then(() => renderCurrent({ preserveLongGuideOpen: true }));
// 奇穴资产同样后台预取；失败静默，不影响归属条的文字兜底。
void loadTalentAssets();

// 折叠时隐藏主体并将原生窗口精准收缩到拖动条尺寸，避免透明窗口下方残留占位区域与系统框线；
// 展开时完整恢复折叠前的逻辑宽高与可缩放状态。
const DEFAULT_EXPANDED_SIZE = { width: 420, height: 620 };
const EXPANDED_MIN_SIZE = { width: 300, height: 180 };
let expandedSize = { ...DEFAULT_EXPANDED_SIZE };
let collapseSeq = 0;

let setCollapsed: (collapsed: boolean) => void = () => {};

(() => {
  const shell = root.querySelector<HTMLElement>(".overlay");
  const dragbar = root.querySelector<HTMLElement>(".dragbar");
  const btn = root.querySelector<HTMLButtonElement>("#collapse");
  if (!shell || !btn) return;

  const syncWindowSize = async (collapsed: boolean, seq: number): Promise<void> => {
    if (!isTauri()) return;
    try {
      const win = getCurrentWindow();
      if (collapsed) {
        const [physSize, scale] = await Promise.all([win.innerSize(), win.scaleFactor()]);
        if (seq !== collapseSeq) return;
        const logical = physSize.toLogical(scale || 1);
        if (logical.width >= EXPANDED_MIN_SIZE.width && logical.height >= EXPANDED_MIN_SIZE.height) {
          expandedSize = {
            width: Math.round(logical.width),
            height: Math.round(logical.height),
          };
        }
        const collapsedHeight = Math.max(
          24,
          Math.ceil(dragbar?.getBoundingClientRect().height || 28)
        );
        // Windows 下未显式指定 minSize 时 WM_GETMINMAXINFO 会按 SM_CYMINTRACK（~39px）钳制高度；
        // 先放开最小尺寸再收缩并锁定不可缩放，确保窗口紧贴标题栏。
        await win.setMinSize(new LogicalSize(1, 1));
        if (seq !== collapseSeq) return;
        await win.setSize(new LogicalSize(expandedSize.width, collapsedHeight));
        if (seq !== collapseSeq) return;
        await win.setResizable(false);
      } else {
        await win.setResizable(true);
        if (seq !== collapseSeq) return;
        await win.setMinSize(new LogicalSize(EXPANDED_MIN_SIZE.width, EXPANDED_MIN_SIZE.height));
        if (seq !== collapseSeq) return;
        await win.setSize(new LogicalSize(expandedSize.width, expandedSize.height));
      }
    } catch (err) {
      console.error("toggle overlay window size failed", err);
    }
  };

  setCollapsed = (collapsed: boolean): void => {
    const already = shell.classList.contains("collapsed");
    if (already === collapsed) return;
    if (collapsed) {
      hideSkillTooltip();
      hideTalentTooltip();
      closeManualTalentPicker(false);
    }
    shell.classList.toggle("collapsed", collapsed);
    document.body.classList.toggle("is-collapsed", collapsed);
    btn.textContent = collapsed ? "+" : "−";
    btn.title = collapsed ? "展开" : "折叠";
    btn.setAttribute("aria-label", collapsed ? "展开面板" : "折叠面板");
    btn.setAttribute("aria-expanded", String(!collapsed));
    const seq = ++collapseSeq;
    void syncWindowSize(collapsed, seq);
  };

  // 阻止拖动区域吞掉按钮的 mousedown。
  btn.addEventListener("mousedown", (e) => e.stopPropagation());
  btn.addEventListener("click", () => {
    setCollapsed(!shell.classList.contains("collapsed"));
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

const updateController = initAutoUpdate({
  onBeforeOpenPanel: () => setCollapsed(false),
  onDataUpdated: async (info) => {
    classTalentsCache.clear();
    await reloadFrontendData();
    if (current && Array.isArray(current.enemies) && current.enemies.length > 0) {
      try {
        current = await invoke("manual_analyze", { enemies: current.enemies });
      } catch (e) {
        console.warn("refresh current card after data update failed", e);
      }
    }
    if (openTalentPickerClass) {
      void loadClassTalentsForPicker(openTalentPickerClass, true);
    }
    renderCurrent({ preserveLongGuideOpen: true });
    succeedToast("update", `攻略数据已更新至 ${info.dataVersion}`);
  },
});

// 「推」按钮：先声明供下方启动 IIFE 按配置控显隐，事件绑定在文件尾部。
const pushBtn = root.querySelector<HTMLButtonElement>("#push")!;

(async () => {
  cfg = await invoke("get_config");
  pushBtn.hidden = !cfg?.napcat?.enabled;
  await reloadFrontendData();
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
        cfg = { ...cfg, own_combo: own || null };
        await invoke("set_config", { cfg });
        const card = await invoke("manual_analyze", { enemies });
        if (seq !== manualSeq) return;
        current = card;
        // 切换某个敌方槽位心法时，仅清理不再属于新阵容的旧奇穴，保留未变更槽位的已选奇穴。
        assignedTalents = pruneTalentsForEnemies(assignedTalents, enemies);
        if (openTalentPickerClass && !enemies.includes(openTalentPickerClass)) {
          closeManualTalentPicker(false);
        }
        talentScan = null;
        talentMetrics = null;
        talentSeq++; // 手动纠正作废在途奇穴扫描
        refreshTalentBar();
        refreshManualTalentPicker();
        dismissToast("talent"); // 旧奇穴动作已被本次阵容调整作废
        succeedToast("manual", "攻略已更新");
        renderCurrent({ preserveLongGuideOpen: true });
        void syncMonitorLineup(enemies);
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
      if (!current) renderCurrent(); // 尚未出卡时同步更新空状态快捷键提示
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
    },
    {
      onCheckUpdate: () => updateController.checkAll(true),
      onOpenUpdatePanel: () => updateController.openPanel(),
    }
  );

  const pickerEl = document.getElementById("picker")!;
  updateController.subscribe((snap) => {
    syncUpdateDrawer(pickerEl, {
      appVersion: snap.versionInfo?.appVersion ?? "",
      dataVersion: snap.versionInfo?.dataVersion ?? "",
      dataSource: snap.versionInfo?.dataSource ?? "",
      checking: snap.checking,
      statusText: snap.statusText,
      hasUpdate: snap.hasUpdate,
      badge: snap.badge,
    });
  });

  renderCurrent();
  await refreshHotkeyStatus();
})();

listen("trigger-analyze", () => {
  // 开始新一轮识别时先清掉旧置信度与旧局奇穴，避免新卡片短暂配旧数据。
  latestMetrics = null;
  assignedTalents = {};
  closeManualTalentPicker(false);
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
  assignedTalents = {};
  closeManualTalentPicker(false);
  renderCurrent();
  talentScan = null;
  talentMetrics = null;
  talentSeq++; // 后端已重置状态，前端同步清条并作废在途 seq
  refreshTalentBar();
  dismissToast("talent");
  const scannedEnemies = Array.isArray(current?.enemies) ? current.enemies : [];
  void syncMonitorLineup(scannedEnemies);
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

// ================= JJC 实时 Buff 语音监控 HUD =================
const DEFAULT_BUFF_MONITOR_CONFIG: BuffMonitorConfig = {
  enabled: false,
  fps: 5,
  max_slots_per_row: 8,
  icon_gap_px: 2,
  match_threshold: 0.72,
  buff_row_starts: [],
  mark_slots: [],
  volume: 1.0,
};

let monitorStatus: BuffMonitorStatus = {
  running: false,
  snapshots: [],
  rules_loaded: 0,
  voice_clips: 0,
  templates_loaded: 0,
};
let monitorCollapsed = false;
let latestLineupEnemies: string[] = [];

function currentLineupEnemies(): string[] {
  if (latestLineupEnemies.length > 0) return latestLineupEnemies;
  if (Array.isArray(current?.enemies)) return current.enemies;
  return [];
}

async function syncMonitorLineup(enemies: string[]): Promise<void> {
  latestLineupEnemies = Array.isArray(enemies) ? [...enemies] : [];
  if (isTauri() && monitorStatus.running) {
    try {
      monitorStatus = await invoke<BuffMonitorStatus>("start_buff_monitor", {
        enemies: latestLineupEnemies,
      });
    } catch (err) {
      console.warn("syncMonitorLineup failed", err);
    }
  }
  refreshMonitorHud();
}

function currentMonitorConfig(): BuffMonitorConfig {
  return cfg?.buff_monitor ?? DEFAULT_BUFF_MONITOR_CONFIG;
}

function refreshMonitorHud(): void {
  const el = document.getElementById("monitor-hud");
  if (!el) return;
  renderMonitorHud(el, {
    status: monitorStatus,
    config: currentMonitorConfig(),
    collapsed: monitorCollapsed,
    availableClasses: ALL,
    lineupEnemies: currentLineupEnemies(),
    onToggleCollapsed: (next) => {
      monitorCollapsed = next;
      refreshMonitorHud();
    },
    onToggleMonitor: async (nextRunning) => {
      if (!isTauri()) return;
      try {
        if (nextRunning) {
          const enemies = currentLineupEnemies();
          monitorStatus = await invoke<BuffMonitorStatus>("start_buff_monitor", {
            enemies: enemies.length > 0 ? enemies : undefined,
          });
          monitorCollapsed = false;
          succeedToast("monitor", `语音监控已开启（加载 ${monitorStatus.templates_loaded} 模板）`);
        } else {
          monitorStatus = await invoke<BuffMonitorStatus>("stop_buff_monitor");
          succeedToast("monitor", "语音监控已停止");
        }
        refreshMonitorHud();
      } catch (e) {
        failToast("monitor", "监控切换失败：" + String(e));
      }
    },
    onResetCd: async () => {
      if (!isTauri()) return;
      try {
        const enemies = currentLineupEnemies();
        monitorStatus = await invoke<BuffMonitorStatus>("reset_buff_monitor", {
          enemies: enemies.length > 0 ? enemies : undefined,
        });
        succeedToast("monitor", "已重置本局敌方 CD");
        refreshMonitorHud();
      } catch (e) {
        failToast("monitor", "重置失败：" + String(e));
      }
    },
    onChangeRowClass: async (slot, className) => {
      if (!isTauri()) return;
      try {
        const enemies = currentLineupEnemies();
        monitorStatus = await invoke<BuffMonitorStatus>("set_monitor_row_class", {
          slot,
          className,
          enemies: enemies.length > 0 ? enemies : undefined,
        });
        if (cfg) {
          const nextRowClasses = [...(currentMonitorConfig().row_classes ?? [])];
          while (nextRowClasses.length <= slot) nextRowClasses.push("");
          nextRowClasses[slot] = className;
          cfg = {
            ...cfg,
            buff_monitor: { ...currentMonitorConfig(), row_classes: nextRowClasses },
          };
        }
        const label = className || "自动";
        succeedToast("monitor", `标点职业已设为：${label}`);
        refreshMonitorHud();
      } catch (e) {
        failToast("monitor", "设置标点职业失败：" + String(e));
      }
    },
    onTestVoice: async () => {
      if (!isTauri()) return;
      try {
        const payload = await invoke<VoiceAudioPayload>("test_voice_alert", {
          target: "白云",
          kind: "burst",
        });
        await playVoiceNow(payload);
        succeedToast("monitor", `已试听：${payload.text}`);
      } catch (e) {
        failToast("monitor", "语音试听失败：" + String(e));
      }
    },
    onOpenBoxCalibration: async () => {
      if (!isTauri()) return;
      try {
        await invoke("open_buff_calibration");
      } catch (e) {
        failToast("monitor", "打开框选校准失败：" + String(e));
      }
    },
    onChangeVolume: async (volume, commit) => {
      setVoiceVolume(volume);
      if (cfg) {
        cfg = {
          ...cfg,
          buff_monitor: { ...currentMonitorConfig(), volume },
        };
      }
      if (!commit || !isTauri()) return;
      try {
        const latest = cfg ?? (await invoke<any>("get_config"));
        const merged = {
          ...latest,
          buff_monitor: { ...(latest?.buff_monitor ?? DEFAULT_BUFF_MONITOR_CONFIG), volume },
        };
        await invoke("set_config", { cfg: merged });
        cfg = merged;
      } catch (e) {
        failToast("monitor", "保存音量失败：" + String(e));
      }
    },
    onSaveConfig: async (nextMonitorCfg) => {
      if (!isTauri()) return;
      try {
        const latest = cfg ?? (await invoke<any>("get_config"));
        const merged = { ...latest, buff_monitor: nextMonitorCfg };
        await invoke("set_config", { cfg: merged });
        cfg = merged;
        succeedToast("monitor", "Buff 监控坐标已保存");
        refreshMonitorHud();
      } catch (e) {
        failToast("monitor", "保存坐标失败：" + String(e));
      }
    },
  });
}

if (isTauri()) {
  Promise.all([
    invoke<BuffMonitorStatus>("get_buff_monitor_status").catch(() => monitorStatus),
    invoke<any>("get_config").catch(() => null),
  ]).then(([st, loadedCfg]) => {
    monitorStatus = st;
    if (loadedCfg) {
      cfg = loadedCfg;
      setVoiceVolume(loadedCfg?.buff_monitor?.volume ?? 1.0);
    }
    refreshMonitorHud();
  });

  listen<EnemyStatusSnapshot[]>("buff-monitor-status", (e) => {
    monitorStatus = { ...monitorStatus, running: true, snapshots: e.payload ?? [] };
    refreshMonitorHud();
  });

  listen<VoiceAudioPayload>("buff-voice-play", (e) => {
    if (e.payload) {
      void enqueueVoicePayload(e.payload);
    }
  });

  listen<BuffMonitorConfig>("buff-calibration-saved", async (e) => {
    if (e.payload) {
      if (cfg) {
        cfg = { ...cfg, buff_monitor: e.payload };
      }
      succeedToast("monitor", `框选校准已保存（${e.payload.buff_row_starts.length} 行）`);
      if (monitorStatus.running) {
        try {
          const enemies = Array.isArray(current?.enemies) ? current.enemies : undefined;
          monitorStatus = await invoke<BuffMonitorStatus>("start_buff_monitor", { enemies });
        } catch (err) {
          failToast("monitor", "应用新坐标失败：" + String(err));
        }
      }
      refreshMonitorHud();
    }
  });
} else {
  refreshMonitorHud();
}
