import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import "./overlay.css";
import { renderCard, renderPicker, whenClassIconsReady } from "./ui";

const root = document.getElementById("app")!;
// 同步建立外壳：拖动条 + 折叠按钮常驻，选择器在上、攻略卡在下。
// 这样 get_config 返回前触发的事件也有稳定的 DOM 目标。
root.innerHTML = `<div class="overlay">
  <div class="dragbar" data-tauri-drag-region>
    <span class="dragbar-title" data-tauri-drag-region>JJC 攻略助手</span>
    <div class="dragbar-actions">
      <button id="collapse" class="collapse-btn" type="button" title="折叠" aria-label="折叠面板" aria-expanded="true">−</button>
      <button id="close" class="collapse-btn close-btn" type="button" title="关闭" aria-label="关闭攻略助手">×</button>
    </div>
  </div>
  <div class="overlay-body" id="overlay-body">
    <div id="picker"></div>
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

function cardRoot(): HTMLElement {
  return document.getElementById("card")!;
}

function renderCurrent(): void {
  if (current) renderCard(cardRoot(), current, latestMetrics);
}

// 图标清单通常先于识别结果到达；若晚到则补一次渲染，让首张卡片也带上图标。
void whenClassIconsReady().then(renderCurrent);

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
})();

(async () => {
  const cfg: any = await invoke("get_config");
  renderPicker(
    document.getElementById("picker")!,
    cfg,
    ALL,
    async (own: string, enemies: string[], enemyType: string) => {
      // 手动应用后旧识别结果立即失效。
      latestMetrics = null;
      renderCurrent();
      try {
        await invoke("set_config", { cfg: { ...cfg, own_combo: own } });
        current = await invoke("manual_analyze", { enemies, enemyType });
        renderCard(cardRoot(), current, null);
      } catch (e) {
        cardRoot().textContent = "错误：" + String(e);
      }
    }
  );
})();

listen("trigger-analyze", () => {
  // 开始新一轮识别时先清掉旧置信度，避免新卡片短暂配旧数据。
  latestMetrics = null;
  renderCurrent();
  invoke("analyze").catch((e) => {
    cardRoot().textContent = "错误：" + e;
  });
});

listen("analysis-result", (e: any) => {
  current = e.payload;
  renderCard(cardRoot(), current, latestMetrics);
});

listen("analysis-metrics", (e: any) => {
  latestMetrics = e.payload ?? null;
  renderCurrent();
});
