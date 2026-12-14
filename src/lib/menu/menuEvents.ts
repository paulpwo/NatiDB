/*
 * Native menu dispatcher: the Rust side emits one `menu` event whose payload is the item id (src-tauri/src/menu.rs).
 * Each id maps to the action the command palette already uses, or to the same store call the in-app shortcut makes.
 */
import { pickExternalScript } from "../api/files";
import { askAi } from "../ai/askState.svelte";
import { historyPanel } from "../history/panel.svelte";
import { rootActions } from "../shell/actions";
import { palette } from "../shell/palette.svelte";
import { workspace } from "../state/workspace.svelte";
import { toast } from "../ui/toast.svelte";
import { editorFor } from "./editorBridge";
import { ISSUE_URL, REPO_URL, openExternal } from "./external";
import { inDesktopShell } from "./ownership";
import { zoom } from "../settings/zoom";

export const MENU_EVENT = "menu";

/** Runs a palette action by id. */
const palette_ = (id: string) => async () => {
  await rootActions().find((a) => a.id === id)?.run();
};

async function openScript(): Promise<void> {
  try {
    const file = await pickExternalScript();
    if (file) await workspace.openScript(file.path, file.connectionId);
  } catch (e) {
    toast.error(e instanceof Error ? e.message : String((e as { message?: string }).message ?? e));
  }
}

const HANDLERS: Record<string, () => void | Promise<void>> = {
  settings: palette_("settings"),
  "check-updates": palette_("check-updates"),
  "new-connection": palette_("new-connection"),
  "new-script": palette_("new-script"),
  "toggle-sidebar": palette_("toggle-sidebar"),
  "open-script": openScript,
  save: () => {
    const tab = workspace.active;
    if (tab) return workspace.saveNow(tab.id);
  },
  // Closes the active tab; with no tab it does nothing (the window is never closed from here).
  "close-tab": () => {
    const tab = workspace.active;
    if (tab) workspace.close(tab.id);
  },
  "command-palette": () => palette.toggle(),
  "query-history": () => historyPanel.toggle(),
  "run-statement": () => editorFor(workspace.activeId)?.runStatement(),
  "run-script": () => editorFor(workspace.activeId)?.runScript(),
  // Opens the Ask AI panel on the active script tab; other tab kinds have no editor to write into.
  "ask-ai": () => {
    const tab = workspace.active;
    if (tab?.kind === "sql") askAi.open(tab.id);
  },
  "zoom-in": () => zoom("in"),
  "zoom-out": () => zoom("out"),
  "zoom-reset": () => zoom("reset"),
  "help-github": async () => void (await openExternal(REPO_URL)),
  "help-issue": async () => void (await openExternal(ISSUE_URL)),
};

export async function dispatchMenu(id: string): Promise<void> {
  await HANDLERS[id]?.();
}

/** Subscribes to the menu event (desktop only). Returns the unsubscribe function. */
export async function listenMenu(): Promise<() => void> {
  if (!inDesktopShell()) return () => {};
  const { listen } = await import("@tauri-apps/api/event");
  return await listen<string>(MENU_EVENT, (e) => void dispatchMenu(e.payload));
}
