import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import "./overlay.css";
import { renderCard, renderPicker } from "./ui";

const root = document.getElementById("app")!;
// 同步建立两个容器（选择器在上、攻略卡在下），避免事件在 get_config 返回前触发时
// #card 还不存在。
root.innerHTML = `<div id="picker"></div><div id="card"></div>`;
const ALL = [
  "天策", "藏剑", "冰心", "蓬莱", "纯阳", "万花", "七秀", "五毒", "明教", "丐帮",
  "霸刀", "苍云", "唐门", "长歌", "少林", "段氏", "万灵", "无方", "衍天", "刀宗", "药宗",
];
let current: any = null;

function cardRoot(): HTMLElement {
  return document.getElementById("card")!;
}

(async () => {
  const cfg: any = await invoke("get_config");
  renderPicker(
    document.getElementById("picker")!,
    cfg,
    ALL,
    async (own: string, enemies: string[], enemyType: string) => {
      await invoke("set_config", { cfg: { ...cfg, own_combo: own } });
      current = await invoke("manual_analyze", { enemies, enemy_type: enemyType });
      renderCard(cardRoot(), current);
    }
  );
})();

listen("trigger-analyze", () =>
  invoke("analyze").catch((e) => {
    cardRoot().textContent = "错误：" + e;
  })
);

listen("analysis-result", (e: any) => {
  current = e.payload;
  renderCard(cardRoot(), current);
});

listen("analysis-metrics", (e: any) =>
  console.log("analysis ms:", e.payload.ms, e.payload.enemies)
);
