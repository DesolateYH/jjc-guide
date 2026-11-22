import { invoke, isTauri } from "@tauri-apps/api/core";
import { openUrl } from "@tauri-apps/plugin-opener";
import { check, type Update } from "@tauri-apps/plugin-updater";
import { updatePanelHtml } from "./update-panel.ts";
import {
  initialUpdateState,
  reduceUpdateState,
  type UpdateState,
} from "./update-state.ts";

const DOWNLOAD_PAGE =
  "https://gitee.com/DesolateYH/jjc-guide-releases/releases/latest";
const CHECK_DELAY_MS = 10_000;
const VISIBLE_PHASES = new Set([
  "available",
  "downloading",
  "ready",
  "installing",
  "portable",
  "error",
]);

export async function initAutoUpdate(): Promise<void> {
  if (!isTauri()) return;

  const button = document.querySelector<HTMLButtonElement>("#update");
  const panel = document.querySelector<HTMLDivElement>("#update-panel");
  if (!button || !panel) return;

  let state: UpdateState = initialUpdateState;
  let update: Update | null = null;
  let panelOpen = false;
  let dismissed = false;

  const visible = (): boolean =>
    !dismissed && VISIBLE_PHASES.has(state.phase);

  const render = (): void => {
    button.hidden = !visible();
    if (state.version) button.title = `新版本 ${state.version}`;

    if (!visible() || !panelOpen) {
      panel.hidden = true;
      return;
    }

    panel.hidden = false;
    panel.innerHTML = updatePanelHtml(state);
    panel
      .querySelectorAll<HTMLButtonElement>("button[data-action]")
      .forEach((el) => {
        el.addEventListener("click", () => {
          void handleAction(el.dataset.action ?? "");
        });
      });
  };

  const handleAction = async (action: string): Promise<void> => {
    if (action === "later") {
      dismissed = true;
      panelOpen = false;
      render();
      return;
    }

    if (action === "open-download") {
      await openUrl(DOWNLOAD_PAGE);
      dismissed = true;
      panelOpen = false;
      render();
      return;
    }

    if (action === "retry") {
      state = initialUpdateState;
      update = null;
      dismissed = false;
      panelOpen = true;
      await checkNow();
      return;
    }

    if (!update) return;

    if (action === "download") {
      state = reduceUpdateState(state, { type: "download-started" });
      render();
      try {
        await update.download((event) => {
          if (event.event === "Started") {
            state = reduceUpdateState(state, {
              type: "download-progress",
              chunkLength: 0,
              contentLength: event.data.contentLength,
            });
          } else if (event.event === "Progress") {
            state = reduceUpdateState(state, {
              type: "download-progress",
              chunkLength: event.data.chunkLength,
            });
          } else if (event.event === "Finished") {
            state = reduceUpdateState(state, { type: "download-finished" });
          }
          render();
        });
        if (state.phase === "downloading") {
          state = reduceUpdateState(state, { type: "download-finished" });
        }
        render();
      } catch (error) {
        state = reduceUpdateState(state, { type: "failed", message: String(error) });
        render();
      }
      return;
    }

    if (action === "install") {
      state = reduceUpdateState(state, { type: "install-started" });
      render();
      try {
        await update.install({ restartAfterInstall: true });
      } catch (error) {
        state = reduceUpdateState(state, { type: "failed", message: String(error) });
        render();
      }
    }
  };

  const checkNow = async (): Promise<void> => {
    state = reduceUpdateState(state, { type: "check-started" });
    render();
    try {
      const portable = await invoke<boolean>("is_portable");
      update = await check();
      if (!update) {
        state = reduceUpdateState(state, { type: "no-update" });
        render();
        return;
      }
      state = reduceUpdateState(
        state,
        portable
          ? {
              type: "portable-update",
              version: update.version,
              notes: update.body,
            }
          : {
              type: "update-available",
              version: update.version,
              notes: update.body,
            }
      );
      render();
    } catch (error) {
      console.warn("update check failed", error);
      state = reduceUpdateState(state, { type: "no-update" });
      render();
    }
  };

  button.addEventListener("mousedown", (event) => event.stopPropagation());
  button.addEventListener("click", () => {
    if (!visible()) return;
    panelOpen = !panelOpen;
    dismissed = false;
    render();
  });

  window.setTimeout(() => {
    void checkNow();
  }, CHECK_DELAY_MS);
}
