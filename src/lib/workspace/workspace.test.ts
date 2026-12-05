import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const files = vi.hoisted(() => ({
  listRecentScripts: vi.fn(),
  newScript: vi.fn(),
  readScript: vi.fn(),
  writeScript: vi.fn(),
  loadWorkspace: vi.fn(),
  saveWorkspace: vi.fn(),
  setScriptContext: vi.fn(),
}));
vi.mock("../api/files", () => files);
vi.mock("../api/query", () => ({
  execute: vi.fn(),
  fetchPage: vi.fn(),
  closeQuery: vi.fn(() => Promise.resolve()),
  cancel: vi.fn(),
}));

import { WorkspaceState } from "../state/workspace.svelte";
import type { WorkspaceState as Saved } from "../api/types";

const saved = (over: Partial<Saved> = {}): Saved => ({
  tabs: [],
  activeTab: null,
  sidebarWidth: 333,
  theme: "natidb-light",
  ...over,
});

const script = (n: number, connectionId: string | null = null) => ({
  path: `/s/Script-${n}.sql`,
  name: `Script-${n}.sql`,
  connectionId,
  modifiedAt: "2026-12-04T00:00:00.000Z",
});

beforeEach(() => {
  vi.useFakeTimers();
  for (const f of Object.values(files)) f.mockReset();
  files.saveWorkspace.mockResolvedValue(undefined);
  files.setScriptContext.mockResolvedValue(script(1));
  files.writeScript.mockImplementation((path: string) => Promise.resolve({ ...script(1), path }));
  files.loadWorkspace.mockResolvedValue(saved());
  files.listRecentScripts.mockResolvedValue([]);
});

afterEach(() => {
  vi.useRealTimers();
});

describe("restore", () => {
  it("reopens every saved tab in order with content, binding, cursor, scroll and active tab", async () => {
    files.loadWorkspace.mockResolvedValue(
      saved({
        tabs: [
          { id: "a", kind: "sql", path: "/s/Script-1.sql", connectionId: "c1", cursor: 5, scrollTop: 120, object: null },
          { id: "b", kind: "table", path: null, connectionId: "c1", cursor: null, scrollTop: null, object: { database: null, schema: "public", name: "users" } },
          { id: "c", kind: "redis", path: null, connectionId: "r1", cursor: null, scrollTop: null, object: null },
          { id: "d", kind: "sql", path: "/s/Script-2.sql", connectionId: null, cursor: 0, scrollTop: 0, object: null },
        ],
        activeTab: "b",
      }),
    );
    files.readScript.mockImplementation((p: string) => Promise.resolve(`-- ${p}`));
    const ws = new WorkspaceState();
    await ws.restore();
    expect(ws.tabs.map((t) => [t.id, t.kind])).toEqual([["a", "sql"], ["b", "table"], ["c", "redis"], ["d", "sql"]]);
    expect(ws.activeId).toBe("b");
    const a = ws.tabs[0];
    expect(a).toMatchObject({ connectionId: "c1", path: "/s/Script-1.sql", cursor: 5, scrollTop: 120, dirty: false, title: "Script-1" });
    expect(ws.contentOf("a")).toBe("-- /s/Script-1.sql");
    expect(ws.tabs[1].object?.name).toBe("users");
    // Restoring alone does not rewrite the workspace file.
    await vi.advanceTimersByTimeAsync(1000);
    expect(files.saveWorkspace).not.toHaveBeenCalled();
  });

  it("drops a missing script with a console warning and falls back to the first tab", async () => {
    const warn = vi.spyOn(console, "warn").mockImplementation(() => {});
    files.loadWorkspace.mockResolvedValue(
      saved({
        tabs: [
          { id: "gone", kind: "sql", path: "/s/gone.sql", connectionId: null, cursor: null, scrollTop: null, object: null },
          { id: "ok", kind: "sql", path: "/s/ok.sql", connectionId: null, cursor: null, scrollTop: null, object: null },
        ],
        activeTab: "gone",
      }),
    );
    files.readScript.mockImplementation((p: string) =>
      p.endsWith("gone.sql") ? Promise.reject({ code: "not_found", message: "x" }) : Promise.resolve("select 1"),
    );
    const ws = new WorkspaceState();
    await ws.restore();
    expect(ws.tabs.map((t) => t.id)).toEqual(["ok"]);
    expect(ws.activeId).toBe("ok");
    expect(warn).toHaveBeenCalledOnce();
    warn.mockRestore();
  });

  it("opens the most recent script when nothing was saved", async () => {
    files.listRecentScripts.mockResolvedValue([script(7, "c9"), script(3)]);
    files.readScript.mockResolvedValue("select 7");
    const ws = new WorkspaceState();
    await ws.restore();
    expect(ws.tabs).toHaveLength(1);
    expect(ws.tabs[0]).toMatchObject({ path: "/s/Script-7.sql", connectionId: "c9" });
    expect(ws.activeId).toBe(ws.tabs[0].id);
    expect(ws.contentOf(ws.tabs[0].id)).toBe("select 7");
  });

  it("opens an empty unbound script when there is nothing at all", async () => {
    files.newScript.mockResolvedValue(script(1));
    files.readScript.mockResolvedValue("");
    const ws = new WorkspaceState();
    await ws.restore();
    expect(files.newScript).toHaveBeenCalledWith(null);
    expect(ws.tabs).toHaveLength(1);
    expect(ws.tabs[0].connectionId).toBeNull();
  });
});

describe("openNewScript with initial content (T8H gap)", () => {
  it("writes the content to the file and has it in the buffer before the editor mounts", async () => {
    files.newScript.mockResolvedValue(script(1, "c1"));
    const ws = new WorkspaceState();
    await ws.openNewScript("c1", "SELECT * FROM users");
    const tab = ws.tabs[0];
    expect(ws.contentOf(tab.id)).toBe("SELECT * FROM users");
    expect(files.writeScript).toHaveBeenCalledWith("/s/Script-1.sql", "SELECT * FROM users");
    expect(tab.dirty).toBe(false);
  });

  it("keeps a failed initial write visible but still opens the tab with the text", async () => {
    files.newScript.mockResolvedValue(script(1, "c1"));
    files.writeScript.mockRejectedValue({ code: "io", message: "disk full" });
    const ws = new WorkspaceState();
    await ws.openNewScript("c1", "SELECT 2");
    expect(ws.contentOf(ws.tabs[0].id)).toBe("SELECT 2");
    expect(ws.tabs[0].dirty).toBe(true);
  });

  it("without content it does not write", async () => {
    files.newScript.mockResolvedValue(script(1, "c1"));
    const ws = new WorkspaceState();
    await ws.openNewScript("c1");
    expect(files.writeScript).not.toHaveBeenCalled();
    expect(ws.contentOf(ws.tabs[0].id)).toBe("");
  });
});

describe("persistence", () => {
  it("debounces workspace saves by 300 ms and keeps the sidebar width and theme", async () => {
    files.newScript.mockResolvedValue(script(1, "c1"));
    files.readScript.mockResolvedValue("");
    const ws = new WorkspaceState();
    await ws.openNewScript("c1");
    ws.updateCursor(ws.tabs[0].id, 42, 10);
    ws.updateCursor(ws.tabs[0].id, 43, 12);
    await vi.advanceTimersByTimeAsync(299);
    expect(files.saveWorkspace).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(2);
    expect(files.saveWorkspace).toHaveBeenCalledOnce();
    const state = files.saveWorkspace.mock.calls[0][0] as Saved;
    expect(state.sidebarWidth).toBe(333);
    expect(state.theme).toBe("natidb-light");
    expect(state.activeTab).toBe(ws.activeId);
    expect(state.tabs).toEqual([
      { id: ws.tabs[0].id, kind: "sql", path: "/s/Script-1.sql", connectionId: "c1", cursor: 43, scrollTop: 12, object: null },
    ]);
  });

  it("persists a connection change, a reorder and a close", async () => {
    files.newScript.mockResolvedValueOnce(script(1)).mockResolvedValueOnce(script(2));
    files.readScript.mockResolvedValue("");
    const ws = new WorkspaceState();
    await ws.openNewScript(null);
    await ws.openNewScript(null);
    const [a, b] = ws.tabs.map((t) => t.id);
    ws.setConnection(a, "c5");
    ws.reorder(0, 1);
    expect(ws.tabs.map((t) => t.id)).toEqual([b, a]);
    await vi.advanceTimersByTimeAsync(400);
    let state = files.saveWorkspace.mock.calls.at(-1)![0] as Saved;
    expect(state.tabs.map((t) => [t.id, t.connectionId])).toEqual([[b, null], [a, "c5"]]);
    ws.close(a);
    await vi.advanceTimersByTimeAsync(400);
    state = files.saveWorkspace.mock.calls.at(-1)![0] as Saved;
    expect(state.tabs.map((t) => t.id)).toEqual([b]);
    expect(state.activeTab).toBe(b);
  });
});

describe("autosave", () => {
  it("writes the script 500 ms after typing stops and clears the dirty mark", async () => {
    files.newScript.mockResolvedValue(script(1));
    files.readScript.mockResolvedValue("");
    const ws = new WorkspaceState();
    await ws.openNewScript(null);
    const id = ws.tabs[0].id;
    ws.setContent(id, "select");
    expect(ws.tabs[0].dirty).toBe(true);
    await vi.advanceTimersByTimeAsync(400);
    ws.setContent(id, "select 1");
    await vi.advanceTimersByTimeAsync(400);
    expect(files.writeScript).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(101);
    expect(files.writeScript).toHaveBeenCalledOnce();
    expect(files.writeScript).toHaveBeenCalledWith("/s/Script-1.sql", "select 1");
    expect(ws.tabs[0].dirty).toBe(false);
  });

  it("uses the autosave delay from the settings, read when the save is scheduled", async () => {
    const { settings } = await import("../settings/settings.svelte");
    files.newScript.mockResolvedValue(script(1));
    files.readScript.mockResolvedValue("");
    const ws = new WorkspaceState();
    await ws.openNewScript(null);
    const id = ws.tabs[0].id;
    settings.set("autosaveMs", 2000);
    try {
      ws.setContent(id, "select 2");
      await vi.advanceTimersByTimeAsync(1900);
      expect(files.writeScript).not.toHaveBeenCalled();
      await vi.advanceTimersByTimeAsync(101);
      expect(files.writeScript).toHaveBeenCalledOnce();
    } finally {
      settings.reset("editor");
    }
  });

  it("keeps the dirty mark when the write fails and when text changed during the write", async () => {
    files.newScript.mockResolvedValue(script(1));
    files.readScript.mockResolvedValue("");
    const ws = new WorkspaceState();
    await ws.openNewScript(null);
    const id = ws.tabs[0].id;
    files.writeScript.mockRejectedValueOnce({ code: "io", message: "disk full" });
    ws.setContent(id, "x");
    await vi.advanceTimersByTimeAsync(600);
    expect(ws.tabs[0].dirty).toBe(true);
    expect(ws.tabs[0].saveError).toContain("disk full");
    await ws.saveNow(id);
    expect(ws.tabs[0].dirty).toBe(false);
    expect(ws.tabs[0].saveError).toBeUndefined();
  });

  it("closing a dirty tab saves it first", async () => {
    files.newScript.mockResolvedValue(script(1));
    files.readScript.mockResolvedValue("");
    const ws = new WorkspaceState();
    await ws.openNewScript(null);
    const id = ws.tabs[0].id;
    ws.setContent(id, "select 5");
    ws.close(id);
    await vi.advanceTimersByTimeAsync(0);
    expect(files.writeScript).toHaveBeenCalledWith("/s/Script-1.sql", "select 5");
    expect(ws.tabs).toHaveLength(0);
    expect(ws.activeId).toBeNull();
  });
});

describe("opening tabs", () => {
  it("focuses an already open script instead of duplicating it", async () => {
    files.readScript.mockResolvedValue("a");
    files.listRecentScripts.mockResolvedValue([script(1, "c3")]);
    const ws = new WorkspaceState();
    await ws.openScript("/s/Script-1.sql");
    await ws.openScript("/s/Script-1.sql");
    expect(ws.tabs).toHaveLength(1);
    expect(ws.tabs[0].connectionId).toBe("c3");
  });

  it("deduplicates table and redis tabs per connection and object", () => {
    const ws = new WorkspaceState();
    const ref = { database: "d", schema: null, name: "t" };
    ws.openTable("c1", ref);
    ws.openTable("c1", { ...ref });
    ws.openTable("c2", ref);
    ws.openRedis("r1");
    ws.openRedis("r1");
    expect(ws.tabs.map((t) => t.kind)).toEqual(["table", "table", "redis"]);
    expect(ws.tabs[0].title).toBe("t");
    expect(ws.active?.kind).toBe("redis");
  });
});

describe("script context (connection + database)", () => {
  it("persists the database in workspace.json and the recent list, and restores it", async () => {
    files.newScript.mockResolvedValue(script(1, "c1"));
    files.readScript.mockResolvedValue("");
    const ws = new WorkspaceState();
    await ws.openNewScript("c1");
    const id = ws.tabs[0].id;
    ws.setDatabase(id, "shop");
    expect(files.setScriptContext).toHaveBeenCalledWith("/s/Script-1.sql", "c1", "shop");
    await vi.advanceTimersByTimeAsync(400);
    const state = files.saveWorkspace.mock.calls.at(-1)![0] as Saved;
    expect(state.tabs[0]).toMatchObject({ connectionId: "c1", database: "shop" });

    files.loadWorkspace.mockResolvedValue(state);
    const again = new WorkspaceState();
    await again.restore();
    expect(again.tabs[0]).toMatchObject({ connectionId: "c1", database: "shop" });
  });

  it("restores the database when a script is reopened from the recent list", async () => {
    files.listRecentScripts.mockResolvedValue([{ ...script(4, "c2"), database: "sales" }]);
    files.readScript.mockResolvedValue("select 1");
    const ws = new WorkspaceState();
    await ws.openScript("/s/Script-4.sql");
    expect(ws.tabs[0]).toMatchObject({ connectionId: "c2", database: "sales" });
  });

  it("a workspace saved without a database still loads", async () => {
    files.loadWorkspace.mockResolvedValue(
      saved({ tabs: [{ id: "a", kind: "sql", path: "/s/a.sql", connectionId: "c1", cursor: null, scrollTop: null, object: null }] }),
    );
    files.readScript.mockResolvedValue("");
    const ws = new WorkspaceState();
    await ws.restore();
    expect(ws.tabs[0].database).toBeUndefined();
  });

  it("changing the connection resets the database to that connection's default", async () => {
    files.newScript.mockResolvedValue(script(1, "c1"));
    files.readScript.mockResolvedValue("");
    const ws = new WorkspaceState();
    await ws.openNewScript("c1", "", "shop");
    expect(files.newScript).toHaveBeenCalledWith("c1", "shop");
    ws.setConnection(ws.tabs[0].id, "c2");
    expect(ws.tabs[0].database).toBeUndefined();
    expect(files.setScriptContext).toHaveBeenLastCalledWith("/s/Script-1.sql", "c2", null);
  });
});
