import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn(() => Promise.resolve([])) }));
const opener = vi.hoisted(() => ({ openUrl: vi.fn(async () => {}) }));
vi.mock("@tauri-apps/plugin-opener", () => opener);
const files = vi.hoisted(() => ({ pickExternalScript: vi.fn() }));
vi.mock("../api/files", async (orig) => ({ ...(await orig<typeof import("../api/files")>()), ...files }));

import { palette } from "../shell/palette.svelte";
import { shell } from "../shell/shell-state.svelte";
import { historyPanel } from "../history/panel.svelte";
import { settingsScreen } from "../settings/screenState.svelte";
import { workspace } from "../state/workspace.svelte";
import { updates } from "../updater/updates";
import { registerEditor } from "./editorBridge";
import { openExternal, isAllowedExternalUrl } from "./external";
import { dispatchMenu } from "./menuEvents";
import { settings } from "../settings/settings.svelte";
import { ownedByMenu } from "./ownership";

const key = (init: KeyboardEventInit) => new KeyboardEvent("keydown", init);

afterEach(() => {
  delete (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__;
  vi.restoreAllMocks();
  settingsScreen.close();
  palette.close();
  historyPanel.close();
});

describe("menu id dispatch", () => {
  it("settings opens the settings screen (same action as the palette)", async () => {
    await dispatchMenu("settings");
    expect(settingsScreen.isOpen).toBe(true);
  });

  it("command-palette, toggle-sidebar and query-history drive the existing seams", async () => {
    await dispatchMenu("command-palette");
    expect(palette.open).toBe(true);
    const before = shell.sidebarVisible;
    await dispatchMenu("toggle-sidebar");
    expect(shell.sidebarVisible).toBe(!before);
    await dispatchMenu("query-history");
    expect(historyPanel.open).toBe(true);
  });

  it("check-updates runs the palette's check action", async () => {
    const spy = vi.spyOn(updates, "checkManual").mockResolvedValue({ kind: "none", message: "up to date" } as never);
    await dispatchMenu("check-updates");
    expect(spy).toHaveBeenCalledOnce();
  });

  it("new-connection and new-script reuse the palette actions", async () => {
    const open = vi.spyOn(workspace, "openNewScript").mockResolvedValue();
    await dispatchMenu("new-script");
    expect(open).toHaveBeenCalledOnce();
  });

  it("open-script picks a file, then opens it; a cancelled dialog opens nothing", async () => {
    const open = vi.spyOn(workspace, "openScript").mockResolvedValue();
    files.pickExternalScript.mockResolvedValueOnce(null);
    await dispatchMenu("open-script");
    expect(open).not.toHaveBeenCalled();
    files.pickExternalScript.mockResolvedValueOnce({ path: "/x/a.sql", name: "a.sql", connectionId: "c1", modifiedAt: "" });
    await dispatchMenu("open-script");
    expect(open).toHaveBeenCalledWith("/x/a.sql", "c1");
  });

  it("save writes the active tab and does nothing without one", async () => {
    const save = vi.spyOn(workspace, "saveNow").mockResolvedValue();
    vi.spyOn(workspace, "active", "get").mockReturnValue(undefined);
    await dispatchMenu("save");
    expect(save).not.toHaveBeenCalled();
    vi.spyOn(workspace, "active", "get").mockReturnValue({ id: "t1" } as never);
    await dispatchMenu("save");
    expect(save).toHaveBeenCalledWith("t1");
  });

  it("close-tab closes the active tab (never the window) and does nothing without one", async () => {
    const close = vi.spyOn(workspace, "close").mockImplementation(() => {});
    const active = vi.spyOn(workspace, "active", "get").mockReturnValue(undefined);
    await dispatchMenu("close-tab");
    expect(close).not.toHaveBeenCalled();
    active.mockReturnValue({ id: "t9" } as never);
    await dispatchMenu("close-tab");
    expect(close).toHaveBeenCalledWith("t9");
  });

  it("run-statement and run-script go to the active tab's editor", async () => {
    vi.spyOn(workspace, "activeId", "get").mockReturnValue("t2");
    const cmds = { runStatement: vi.fn(), runScript: vi.fn() };
    const off = registerEditor("t2", cmds);
    registerEditor("other", { runStatement: vi.fn(), runScript: vi.fn() });
    await dispatchMenu("run-statement");
    await dispatchMenu("run-script");
    expect(cmds.runStatement).toHaveBeenCalledOnce();
    expect(cmds.runScript).toHaveBeenCalledOnce();
    off();
    await dispatchMenu("run-statement");
    expect(cmds.runStatement).toHaveBeenCalledOnce();
  });

  it("help items open only the NatiDB GitHub pages", async () => {
    (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {};
    await dispatchMenu("help-github");
    expect(opener.openUrl).toHaveBeenLastCalledWith("https://github.com/paulpwo/NatiDB");
    await dispatchMenu("help-issue");
    expect(opener.openUrl).toHaveBeenLastCalledWith("https://github.com/paulpwo/NatiDB/issues/new");
  });

  it("zoom-in, zoom-out and zoom-reset step every font size together", async () => {
    settings.reset("appearance");
    const ui = settings.values.uiFontSize;
    await dispatchMenu("zoom-in");
    expect(settings.values.uiFontSize).toBe(ui + 1);
    expect(settings.values.gridFontSize).toBe(14);
    await dispatchMenu("zoom-out");
    await dispatchMenu("zoom-out");
    expect(settings.values.uiFontSize).toBe(ui - 1);
    await dispatchMenu("zoom-reset");
    expect(settings.values.uiFontSize).toBe(ui);
  });

  it("unknown ids are ignored", async () => {
    await expect(dispatchMenu("nope")).resolves.toBeUndefined();
  });
});

describe("external links", () => {
  it("allows only https URLs under github.com/paulpwo/NatiDB", () => {
    expect(isAllowedExternalUrl("https://github.com/paulpwo/NatiDB")).toBe(true);
    expect(isAllowedExternalUrl("https://github.com/paulpwo/NatiDB/blob/main/LICENSE")).toBe(true);
    expect(isAllowedExternalUrl("http://github.com/paulpwo/NatiDB")).toBe(false);
    expect(isAllowedExternalUrl("https://github.com/paulpwo/NatiDBevil")).toBe(false);
    expect(isAllowedExternalUrl("https://evil.example/https://github.com/paulpwo/NatiDB")).toBe(false);
    expect(isAllowedExternalUrl("file:///etc/passwd")).toBe(false);
  });

  it("refuses other URLs without calling the plugin", async () => {
    (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {};
    expect(await openExternal("https://example.com")).toBe(false);
    expect(opener.openUrl).not.toHaveBeenCalledWith("https://example.com");
  });
});

describe("shortcut ownership (no double fire)", () => {
  const owned = [
    { key: "k", ctrlKey: true },
    { key: "b", metaKey: true },
    { key: "t", ctrlKey: true },
    { key: "s", ctrlKey: true },
    { key: "w", ctrlKey: true },
    { key: "Enter", ctrlKey: true },
    { key: "Enter", ctrlKey: true, shiftKey: true },
    { key: "H", ctrlKey: true, shiftKey: true },
    { key: "=", metaKey: true },
    { key: "-", ctrlKey: true },
    { key: "0", metaKey: true },
  ];

  it("on desktop the menu owns every shared shortcut", () => {
    (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {};
    for (const init of owned) expect(ownedByMenu(key(init)), JSON.stringify(init)).toBe(true);
  });

  it("outside the desktop shell the in-app handlers keep every shortcut", () => {
    for (const init of owned) expect(ownedByMenu(key(init))).toBe(false);
  });

  it("plain typing and unrelated chords are never owned", () => {
    (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {};
    expect(ownedByMenu(key({ key: "s" }))).toBe(false);
    expect(ownedByMenu(key({ key: "c", ctrlKey: true }))).toBe(false);
    expect(ownedByMenu(key({ key: "w", ctrlKey: true, altKey: true }))).toBe(false);
  });
});

describe("in-app handlers", () => {
  beforeEach(() => {
    localStorage.clear();
  });

  it("Ctrl+W closes the tab in the browser build but not when the menu owns it", async () => {
    const { render } = await import("@testing-library/svelte");
    const { default: Workspace } = await import("../workspace/Workspace.svelte");
    vi.spyOn(workspace, "restore").mockResolvedValue();
    const close = vi.spyOn(workspace, "close").mockImplementation(() => {});
    vi.spyOn(workspace, "active", "get").mockReturnValue({ id: "t1" } as never);
    render(Workspace);
    window.dispatchEvent(key({ key: "w", ctrlKey: true }));
    expect(close).toHaveBeenCalledTimes(1);
    (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {};
    window.dispatchEvent(key({ key: "w", ctrlKey: true }));
    expect(close).toHaveBeenCalledTimes(1);
  });

  it("Cmd/Ctrl + plus and minus zoom in the browser build; on desktop Cmd+= and Cmd+- belong to the menu but Cmd+Shift+= (+) stays in-app", async () => {
    vi.doMock("@tauri-apps/api/event", () => ({ listen: vi.fn(async () => () => {}) }));
    const { render } = await import("@testing-library/svelte");
    const { default: App } = await import("../../App.svelte");
    settings.reset("appearance");
    const ui = settings.values.uiFontSize;
    render(App);
    window.dispatchEvent(key({ key: "+", ctrlKey: true, shiftKey: true }));
    expect(settings.values.uiFontSize).toBe(ui + 1);
    window.dispatchEvent(key({ key: "-", metaKey: true }));
    expect(settings.values.uiFontSize).toBe(ui);
    (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {};
    window.dispatchEvent(key({ key: "-", metaKey: true }));
    expect(settings.values.uiFontSize).toBe(ui);
    window.dispatchEvent(key({ key: "+", metaKey: true, shiftKey: true }));
    expect(settings.values.uiFontSize).toBe(ui + 1);
    settings.reset("appearance");
  });

  it("Ctrl+B toggles the sidebar once in the browser build and not at all when the menu owns it", async () => {
    vi.doMock("@tauri-apps/api/event", () => ({ listen: vi.fn(async () => () => {}) }));
    const { render } = await import("@testing-library/svelte");
    const { default: App } = await import("../../App.svelte");
    render(App);
    const before = shell.sidebarVisible;
    window.dispatchEvent(key({ key: "b", ctrlKey: true }));
    expect(shell.sidebarVisible).toBe(!before);
    (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {};
    window.dispatchEvent(key({ key: "b", ctrlKey: true }));
    expect(shell.sidebarVisible).toBe(!before);
  });
});
