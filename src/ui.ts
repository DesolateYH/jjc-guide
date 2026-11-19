// 悬浮窗 UI：预设选择器（手动校正宿主）+ 攻略卡渲染。
// 数据来自本地可信的 kb-j3 内容，MVP 阶段用 innerHTML 拼接；外部链接加了
// rel="noopener noreferrer"。

// 与 data/matchups.json 中 enemy_type 的取值完全一致 —— 成套攻略要求精确匹配。
const ENEMY_TYPES = ["双近战菜刀", "远程法刀 / 封内队", "带奶控杀队", "内战"];

export function renderPicker(
  root: HTMLElement,
  cfg: any,
  all: string[],
  onChange: (own: string, enemies: string[], enemyType: string) => void
): void {
  const opts = ["策藏", "冰蓬", "策蓬"]
    .map((c) => `<option ${c === cfg.own_combo ? "selected" : ""}>${c}</option>`)
    .join("");
  const slots = [0, 1, 2]
    .map(
      (i) =>
        `<select class="enemy-slot" data-i="${i}"><option value="">未知</option>${all
          .map((x) => `<option>${x}</option>`)
          .join("")}</select>`
    )
    .join("");
  const types = ENEMY_TYPES.map((t) => `<option>${t}</option>`).join("");

  const bar = document.createElement("div");
  bar.className = "picker";
  bar.innerHTML = `<div class="row"><label>己方</label><select id="own">${opts}</select></div>
    <div class="row"><label>敌方类型</label><select id="etype">${types}</select></div>
    <div class="row"><label>敌方心法</label>${slots}</div>
    <button id="apply">应用</button>`;
  root.appendChild(bar);

  bar.querySelector("#apply")!.addEventListener("click", () => {
    const own = (bar.querySelector("#own") as HTMLSelectElement).value;
    const enemyType = (bar.querySelector("#etype") as HTMLSelectElement).value;
    const enemies = [...bar.querySelectorAll<HTMLSelectElement>(".enemy-slot")]
      .map((s) => s.value)
      .filter(Boolean);
    onChange(own, enemies, enemyType);
  });
}

export function renderCard(root: HTMLElement, card: any): void {
  const tier = card.tier === "成套攻略" ? "✅ 成套攻略" : "⚠️ " + card.tier;
  const sections = (card.sections ?? [])
    .map(
      (s: any) =>
        `<details open><summary>${s.title}</summary><ul>${(s.points ?? [])
          .map(
            (p: any) =>
              `<li>${p.text}${
                p.source
                  ? ` <a href="${p.source}" target="_blank" rel="noopener noreferrer">出处</a>`
                  : ""
              }${p.freshness ? ` <small>(${p.freshness})</small>` : ""}</li>`
          )
          .join("")}</ul></details>`
    )
    .join("");
  root.innerHTML = `<div class="panel"><div class="hdr">${tier} · 己方 ${card.own_combo} · 敌方 ${(
    card.enemies ?? []
  ).join(" / ")}${card.enemy_type ? ` · ${card.enemy_type}` : ""}</div>${sections}</div>`;
}
