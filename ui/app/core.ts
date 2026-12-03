import { invoke } from "@tauri-apps/api/core";

export type AppInfo = {
  readonly name: string;
  readonly version: string;
};

function isAppInfo(value: unknown): value is AppInfo {
  return (
    typeof value === "object" &&
    value !== null &&
    "name" in value &&
    typeof value.name === "string" &&
    "version" in value &&
    typeof value.version === "string"
  );
}

/** Asks the Rust core who it is. Proves the UI-to-core boundary works. */
export async function fetchAppInfo(): Promise<AppInfo> {
  const reply: unknown = await invoke("app_info");
  if (!isAppInfo(reply)) {
    throw new Error("app_info returned an unexpected shape");
  }
  return reply;
}

/** The monitor the stage covers, in physical pixels. */
export type StageMonitor = {
  readonly name: string;
  readonly x: number;
  readonly y: number;
  readonly width: number;
  readonly height: number;
  readonly scaleFactor: number;
};

export type StageStatus =
  | { readonly kind: "hidden" }
  | { readonly kind: "locked"; readonly monitor: StageMonitor };

function isStageMonitor(value: unknown): value is StageMonitor {
  return (
    typeof value === "object" &&
    value !== null &&
    "name" in value &&
    typeof value.name === "string" &&
    "x" in value &&
    typeof value.x === "number" &&
    "y" in value &&
    typeof value.y === "number" &&
    "width" in value &&
    typeof value.width === "number" &&
    "height" in value &&
    typeof value.height === "number" &&
    "scaleFactor" in value &&
    typeof value.scaleFactor === "number"
  );
}

function isStageStatus(value: unknown): value is StageStatus {
  if (typeof value !== "object" || value === null || !("kind" in value)) {
    return false;
  }
  switch (value.kind) {
    case "hidden":
      return true;
    case "locked":
      return "monitor" in value && isStageMonitor(value.monitor);
    default:
      return false;
  }
}

function expectStageStatus(reply: unknown, command: string): StageStatus {
  if (!isStageStatus(reply)) {
    throw new Error(`${command} returned an unexpected shape`);
  }
  return reply;
}

/** Asks the core whether the stage window exists. */
export async function fetchStageStatus(): Promise<StageStatus> {
  return expectStageStatus(await invoke("stage_state"), "stage_state");
}

/** Asks the core to show or hide the stage. Safe to repeat. */
export async function setStageVisible(visible: boolean): Promise<StageStatus> {
  return expectStageStatus(await invoke("set_stage_visible", { visible }), "set_stage_visible");
}
