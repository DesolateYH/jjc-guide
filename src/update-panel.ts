import { progressPercent, type UpdateState } from "./update-state.ts";

const HTML_ESCAPES: Record<string, string> = {
  "&": "&amp;",
  "<": "&lt;",
  ">": "&gt;",
  '"': "&quot;",
  "'": "&#39;",
};

function escapeHtml(value: string): string {
  return value.replace(/[&<>"']/g, (ch) => HTML_ESCAPES[ch] ?? ch);
}

export function updatePanelHtml(state: UpdateState): string {
  switch (state.phase) {
    case "available":
      return `<div class="update-title">新版本 ${escapeHtml(state.version)}</div>${
        state.notes ? `<div class="update-notes">${escapeHtml(state.notes)}</div>` : ""
      }<div class="update-actions"><button type="button" data-action="download">下载更新</button><button type="button" data-action="later">稍后</button></div>`;
    case "downloading": {
      const percent = progressPercent(state);
      return `<div class="update-title">正在下载 ${escapeHtml(state.version)}</div><div class="update-progress"><div class="update-progress-fill" style="width:${percent}%"></div></div><div class="update-hint">${percent}%</div>`;
    }
    case "ready":
      return `<div class="update-title">新版本 ${escapeHtml(state.version)} 已下载</div><div class="update-actions"><button type="button" data-action="install">立即重启</button><button type="button" data-action="later">稍后</button></div>`;
    case "installing":
      return `<div class="update-title">正在安装，请稍候…</div>`;
    case "portable":
      return `<div class="update-title">新版本 ${escapeHtml(state.version)}</div><div class="update-notes">便携版请手动下载新版本。</div><div class="update-actions"><button type="button" data-action="open-download">打开下载页</button><button type="button" data-action="later">稍后</button></div>`;
    case "error":
      return `<div class="update-title">更新失败</div><div class="update-error">${escapeHtml(state.error)}</div><div class="update-actions"><button type="button" data-action="retry">重试</button><button type="button" data-action="later">关闭</button></div>`;
    default:
      return "";
  }
}
