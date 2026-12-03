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
