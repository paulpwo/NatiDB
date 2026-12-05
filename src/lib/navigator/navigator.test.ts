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
});
