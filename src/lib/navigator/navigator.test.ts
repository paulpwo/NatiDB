import { beforeEach, describe, expect, it, vi } from "vitest";
import type { DbObject } from "../api/types";
import { conn } from "../connections/fixtures";

const api = vi.hoisted(() => ({
  listObjects: vi.fn(),
  connect: vi.fn(),
  disconnect: vi.fn(),
  listConnections: vi.fn(),
  saveConnection: vi.fn(),
  deleteConnection: vi.fn(),
  toAppError: (e: { message: string }) => e,
}));
const ws = vi.hoisted(() => ({
  workspace: { openTable: vi.fn(), openRedis: vi.fn(), openNewScript: vi.fn(async () => {}) },
}));
vi.mock("../api", () => api);
vi.mock("../state/workspace.svelte", () => ws);

import { sessions } from "../state/sessions.svelte";
import { settings } from "../settings/settings.svelte";
const confirm = vi.hoisted(() => ({ confirmAsk: vi.fn(async () => true) }));
vi.mock("../ui/confirm.svelte", () => confirm);
import { NavigatorState } from "./nav-state.svelte";

const table = (name: string): DbObject => ({ kind: "table", name, schema: "public", database: null, comment: null });
const schema = (name: string): DbObject => ({ kind: "schema", name, schema: null, database: null, comment: null });

let nav: NavigatorState;

beforeEach(() => {
  Object.values(api).forEach((f) => typeof f === "function" && "mockReset" in f && f.mockReset());
  Object.values(ws.workspace).forEach((f) => f.mockClear());
  api.connect.mockImplementation(async (id: string) => ({ sessionId: "s-" + id, connectionId: id, engine: "postgres", serverVersion: "17" }));
  sessions.connections = [conn({ id: "p", name: "PG" }), conn({ id: "r", name: "Cache", engine: "redis" })];
  sessions.sessions = {};
  api.saveConnection.mockImplementation(async (c: unknown) => c);
  confirm.confirmAsk.mockClear();
  localStorage.clear();
  settings.set("navFolders", []);
  nav = new NavigatorState();
});

const row = (key: string) => nav.rows.find((r) => r.key === key)!;

describe("NavigatorState", () => {
  it("expanding a connection connects, lists the root once and shows the objects", async () => {
    api.listObjects.mockResolvedValue([schema("public")]);
    await nav.toggle(row("p"));
    expect(api.connect).toHaveBeenCalledWith("p");
    expect(api.listObjects).toHaveBeenCalledWith("s-p", null, null);
    expect(nav.rows.map((r) => r.type)).toEqual(["connection", "object", "connection"]);
    await nav.toggle(row("p"));
    await nav.toggle(row("p"));
    expect(api.listObjects).toHaveBeenCalledTimes(1);
  });

  it("shows the loading row while the list is in flight", async () => {
    let done!: (v: DbObject[]) => void;
    api.listObjects.mockReturnValue(new Promise((r) => (done = r)));
    const p = nav.toggle(row("p"));
    await vi.waitFor(() => expect(nav.rows[1]).toMatchObject({ type: "status", status: "loading" }));
    done([]);
    await p;
    expect(nav.rows[1]).toMatchObject({ status: "empty" });
  });

  it("shows a connect error inline and retries on the next expand", async () => {
    api.connect.mockRejectedValueOnce({ code: "database", message: "refused" });
    await nav.toggle(row("p"));
    expect(nav.rows[1]).toMatchObject({ type: "status", status: "error", message: "refused" });
    api.listObjects.mockResolvedValue([table("users")]);
    await nav.toggle(row("p")); // collapse
    await nav.toggle(row("p")); // expand again
    expect(nav.rows[1]).toMatchObject({ type: "object" });
  });

  it("lazy-loads the children of a schema with its parent reference", async () => {
    api.listObjects.mockResolvedValueOnce([schema("public")]).mockResolvedValueOnce([table("users")]);
    await nav.toggle(row("p"));
    const schemaRow = nav.rows[1];
    await nav.toggle(schemaRow);
    expect(api.listObjects).toHaveBeenLastCalledWith("s-p", { database: null, schema: "public", name: "public" }, null);
    expect(nav.rows.map((r) => r.type === "object" && r.object.name)).toContain("users");
  });

  it("double-click opens tables and views, redis opens the browser", async () => {
    api.listObjects.mockResolvedValue([table("users")]);
    await nav.toggle(row("p"));
    await nav.activate(nav.rows[1]);
    expect(ws.workspace.openTable).toHaveBeenCalledWith("p", { database: null, schema: "public", name: "users" });
    await nav.activate(row("r"));
    expect(api.connect).toHaveBeenCalledWith("r");
    expect(ws.workspace.openRedis).toHaveBeenCalledWith("r");
  });

  it("disconnect forgets the loaded tree and collapses the connection", async () => {
    api.listObjects.mockResolvedValue([table("users")]);
    await nav.toggle(row("p"));
    await nav.disconnect("p");
    expect(api.disconnect).toHaveBeenCalledWith("s-p");
    expect(nav.rows).toHaveLength(2);
    expect(nav.nodes["c:p"]).toBeUndefined();
  });

  it("refresh reloads an open connection", async () => {
    api.listObjects.mockResolvedValueOnce([table("a")]).mockResolvedValueOnce([table("a"), table("b")]);
    await nav.toggle(row("p"));
    await nav.refresh("p");
    expect(nav.rows.filter((r) => r.type === "object")).toHaveLength(2);
  });

  it("the filter box narrows the rows", async () => {
    nav.query = "cache";
    expect(nav.rows.map((r) => r.key)).toEqual(["r"]);
  });

  it("folders collapse and expand", () => {
    sessions.connections = [conn({ id: "p", folder: "Work" })];
    expect(nav.rows).toHaveLength(2);
    nav.toggleFolder("f:Work");
    expect(nav.rows).toHaveLength(1);
  });

  it("opens a new SQL script for a connection", async () => {
    await nav.newScript("p");
    expect(ws.workspace.openNewScript).toHaveBeenCalledWith("p");
  });

  it("opens a new SQL script bound to the database of the node", async () => {
    await nav.newScript("p", "shop");
    expect(ws.workspace.openNewScript).toHaveBeenCalledWith("p", "", "shop");
  });

  describe("folders", () => {
    beforeEach(() => {
      sessions.connections = [conn({ id: "a", name: "Alpha", folder: "Work" }), conn({ id: "b", name: "Beta", folder: "Work" }), conn({ id: "c", name: "Gamma" })];
    });

    it("creates an empty folder that shows and persists", () => {
      expect(nav.createFolder(" Archive ", "#30a46c")).toBeNull();
      expect(nav.rows[0]).toMatchObject({ type: "folder", name: "Archive", count: 0, color: "#30a46c" });
      expect(settings.values.navFolders).toEqual([{ name: "Archive", color: "#30a46c" }]);
    });

    it("rejects empty names and names of existing folders, case-insensitively", () => {
      expect(nav.createFolder("  ")).toBe("Enter a folder name.");
      expect(nav.createFolder("work")).toBe('A folder named "Work" already exists.');
      expect(settings.values.navFolders).toEqual([]);
    });

    it("renames a folder for every connection in it and keeps its color and collapsed state", async () => {
      settings.set("navFolders", [{ name: "Work", color: "#e5484d" }]);
      nav.toggleFolder("f:Work");
      expect(await nav.renameFolder("Work", "Office")).toBeNull();
      expect(api.saveConnection).toHaveBeenCalledTimes(2);
      expect(api.saveConnection).toHaveBeenCalledWith(expect.objectContaining({ id: "a", folder: "Office" }), {});
      expect(sessions.connections.map((c) => c.folder)).toEqual(["Office", "Office", null]);
      expect(settings.values.navFolders).toEqual([{ name: "Office", color: "#e5484d" }]);
      expect(nav.rows[0]).toMatchObject({ type: "folder", name: "Office", color: "#e5484d", expanded: false });
    });

    it("rename rejects empty names and other folders' names without touching anything", async () => {
      settings.set("navFolders", [{ name: "Archive", color: null }]);
      expect(await nav.renameFolder("Work", "")).toBe("Enter a folder name.");
      expect(await nav.renameFolder("Work", "archive")).toBe('A folder named "Archive" already exists.');
      expect(api.saveConnection).not.toHaveBeenCalled();
    });

    it("sets and clears a folder color; the folder persists", () => {
      nav.setFolderColor("Work", "#3e63dd");
      expect(nav.rows[0]).toMatchObject({ name: "Work", color: "#3e63dd" });
      nav.setFolderColor("Work", null);
      expect(nav.rows[0]).toMatchObject({ name: "Work", color: null });
      nav.createFolder("Empty");
      nav.setFolderColor("Empty", null);
      expect(settings.values.navFolders).toEqual([{ name: "Empty", color: null }]);
    });

    it("deletes an empty folder without asking", async () => {
      nav.createFolder("Empty");
      expect(await nav.deleteFolder("Empty")).toBe(true);
      expect(confirm.confirmAsk).not.toHaveBeenCalled();
      expect(settings.values.navFolders).toEqual([]);
    });

    it("deleting a folder with connections moves them to the root after confirmation", async () => {
      nav.setFolderColor("Work", "#3e63dd");
      expect(await nav.deleteFolder("Work")).toBe(true);
      expect(confirm.confirmAsk).toHaveBeenCalledOnce();
      expect(sessions.connections.map((c) => c.folder)).toEqual([null, null, null]);
      expect(settings.values.navFolders).toEqual([]);
    });

    it("keeps the folder when the confirmation is declined", async () => {
      confirm.confirmAsk.mockResolvedValueOnce(false);
      expect(await nav.deleteFolder("Work")).toBe(false);
      expect(sessions.connections.map((c) => c.folder)).toEqual(["Work", "Work", null]);
    });

    it("moves a connection into a folder, to a new folder, or back to the root", async () => {
      await nav.moveConnection("c", "Work");
      expect(sessions.connectionById("c")?.folder).toBe("Work");
      await nav.moveConnection("c", null);
      expect(sessions.connectionById("c")?.folder).toBeNull();
    });
  });
});
