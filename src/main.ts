import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import "./overlay.css";

const app = document.getElementById("app")!;
app.innerHTML = `<div class="panel" id="root">JJC 攻略助手就绪 · 按 Ctrl+Shift+G 识别</div>`;

// Task 5 内联的最小渲染；Task 6 的 ui.ts 会替换成完整版本。
function renderCard(root: HTMLElement, card: any): void {
  const tier = card.tier === "成套攻略" ? "✅ 成套攻略" : "⚠️ " + card.tier;
  const enemies = (card.enemies ?? []).join(" / ");
  const sections = (card.sections ?? [])
    .map(
      (s: any) =>
        `<details open><summary>${s.title}</summary><ul>${(s.points ?? [])
          .map(
            (p: any) =>
              `<li>${p.text}${
                p.source ? ` <a href="${p.source}" target="_blank">出处</a>` : ""
              }${p.freshness ? ` <small>(${p.freshness})</small>` : ""}</li>`
          )
          .join("")}</ul></details>`
    )
    .join("");
  root.innerHTML = `<div class="panel"><div class="hdr">${tier} · 己方 ${card.own_combo} · 敌方 ${enemies}</div>${sections}</div>`;
}

function showError(msg: string): void {
  const root = document.getElementById("root");
  if (root) root.textContent = "错误：" + msg;
}

listen("trigger-analyze", () => {
  invoke("analyze").catch((e) => showError(String(e)));
});

listen("analysis-result", (e: any) => {
  const root = document.getElementById("root");
  if (root) renderCard(root, e.payload);
});
