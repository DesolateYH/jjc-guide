export type UpdatePhase =
  | "idle"
  | "checking"
  | "available"
  | "downloading"
  | "ready"
  | "installing"
  | "portable"
  | "error";

export type UpdateState = {
  phase: UpdatePhase;
  version: string;
  notes: string;
  downloaded: number;
  total: number;
  error: string;
};

export type UpdateEvent =
  | { type: "check-started" }
  | { type: "update-available"; version: string; notes?: string }
  | { type: "no-update" }
  | { type: "portable-update"; version: string; notes?: string }
  | { type: "download-started" }
  | { type: "download-progress"; chunkLength: number; contentLength?: number }
  | { type: "download-finished" }
  | { type: "install-started" }
  | { type: "failed"; message: string }
  | { type: "dismissed" };

export const initialUpdateState: UpdateState = {
  phase: "idle",
  version: "",
  notes: "",
  downloaded: 0,
  total: 0,
  error: "",
};

export function reduceUpdateState(state: UpdateState, event: UpdateEvent): UpdateState {
  switch (event.type) {
    case "check-started":
      return { ...initialUpdateState, phase: "checking" };
    case "update-available":
      return {
        ...initialUpdateState,
        phase: "available",
        version: event.version,
        notes: event.notes ?? "",
      };
    case "no-update":
      return { ...initialUpdateState };
    case "portable-update":
      return {
        ...initialUpdateState,
        phase: "portable",
        version: event.version,
        notes: event.notes ?? "",
      };
    case "download-started":
      return { ...state, phase: "downloading", downloaded: 0, total: 0, error: "" };
    case "download-progress":
      return {
        ...state,
        phase: "downloading",
        downloaded: state.downloaded + event.chunkLength,
        total: event.contentLength ?? state.total,
      };
    case "download-finished":
      return { ...state, phase: "ready" };
    case "install-started":
      return { ...state, phase: "installing", error: "" };
    case "failed":
      return { ...state, phase: "error", error: event.message };
    case "dismissed":
      return { ...initialUpdateState };
  }
}

export function progressPercent(state: UpdateState): number {
  if (state.total <= 0) return 0;
  const percent = (state.downloaded / state.total) * 100;
  return Math.max(0, Math.min(100, Math.round(percent)));
}
