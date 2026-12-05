/* The only file that talks to the Tauri updater and process plugins. Loaded lazily so the startup bundle stays small. */
import type { UpdaterAdapter } from "./service.svelte";

export const tauriUpdater: UpdaterAdapter = {
  async check() {
    const { check } = await import("@tauri-apps/plugin-updater");
    const update = await check();
    if (!update) return null;
    return {
      version: update.version,
      currentVersion: update.currentVersion,
      body: update.body,
      downloadAndInstall: (onEvent) => update.downloadAndInstall(onEvent),
    };
  },
  async relaunch() {
    const { relaunch } = await import("@tauri-apps/plugin-process");
    await relaunch();
  },
};
