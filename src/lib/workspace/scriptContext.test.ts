import { beforeEach, describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen, waitFor } from "@testing-library/svelte";

const meta = vi.hoisted(() => ({
  listObjects: vi.fn(),
  completionSchema: vi.fn(),
  describeTable: vi.fn(),
}));
vi.mock("../api/meta", () => meta);
vi.mock("../api/query", () => ({
  execute: vi.fn(),
  fetchPage: vi.fn(),
  closeQuery: vi.fn(async () => {}),
  cancel: vi.fn(),
}));
const files = vi.hoisted(() => ({
  listRecentScripts: vi.fn(async () => []),
  newScript: vi.fn(),
  readScript: vi.fn(async () => ""),
  writeScript: vi.fn(),
  loadWorkspace: vi.fn(async () => null),
  saveWorkspace: vi.fn(async () => {}),
  setScriptContext: vi.fn(async () => ({})),
}));
vi.mock("../api/files", () => files);
// CodeMirror is irrelevant here: the toolbar and the tab strip are under test.
vi.mock("../editor/SqlEditor.svelte", () => ({ default: null }));

import { conn } from "../connections/fixtures";
import { sessions } from "../state/sessions.svelte";
import { workspace, type WorkspaceTab } from "../state/workspace.svelte";
import SqlTab from "./SqlTab.svelte";
import TabStrip from "./TabStrip.svelte";

const prod = conn({ id: "prod", name: "talent-prod", engine: "mysql", color: "#aa3322", database: "main" });
const pg = conn({ id: "pg", name: "analytics", engine: "postgres", database: "warehouse" });
const lite = conn({ id: "lite", name: "local", engine: "sqlite" });

function addTab(over: Partial<WorkspaceTab> = {}): WorkspaceTab {
  const tab: WorkspaceTab = { id: "t1", kind: "sql", title: "Script-1", connectionId: "prod", path: "/s/Script-1.sql", dirty: false, ...over };
  workspace.tabs = [tab];
  workspace.activeId = tab.id;
  return workspace.tabs[0];
}

beforeEach(() => {
  vi.clearAllMocks();
  sessions.connections = [prod, pg, lite];
  sessions.sessions = {
    prod: { sessionId: "sp", connectionId: "prod", engine: "mysql", serverVersion: "8" },
    pg: { sessionId: "sg", connectionId: "pg", engine: "postgres", serverVersion: "17" },
  };
  meta.completionSchema.mockResolvedValue({ tables: [] });
  meta.listObjects.mockImplementation(async (_s: string, parent: unknown) =>
    parent === null
      ? [{ kind: "database", name: "main" }, { kind: "database", name: "dev" }]
      : [{ kind: "schema", name: "public" }, { kind: "schema", name: "sales" }],
  );
  files.setScriptContext.mockResolvedValue({});
});

describe("auto-connect", () => {
  it("connects the active script's connection so autocomplete works before the first run", async () => {
    sessions.sessions = {};
    const ensure = vi.spyOn(sessions, "ensureSession").mockImplementation(async (id: string) => {
      const info = { sessionId: "sp", connectionId: id, engine: "mysql" as const, serverVersion: "8" };
      sessions.sessions = { ...sessions.sessions, [id]: info };
      return info;
    });
    render(SqlTab, { tab: addTab() });
    await waitFor(() => expect(ensure).toHaveBeenCalledWith("prod"));
    await waitFor(() => expect(meta.completionSchema).toHaveBeenCalled());
    expect(ensure).toHaveBeenCalledTimes(1);
    ensure.mockRestore();
  });

  it("does not connect a script tab that is not visible", async () => {
    sessions.sessions = {};
    const ensure = vi.spyOn(sessions, "ensureSession");
    const tab = addTab();
    workspace.activeId = "other";
    render(SqlTab, { tab });
    await new Promise((r) => setTimeout(r, 20));
    expect(ensure).not.toHaveBeenCalled();
    ensure.mockRestore();
  });
});

describe("toolbar pickers", () => {
  it("lists the databases with the stored one selected and updates the binding on pick", async () => {
    const tab = addTab({ database: "dev" });
    render(SqlTab, { tab });
    const picker = (await screen.findByLabelText("Database")).querySelector("select")!;
    await waitFor(() => expect([...picker.options].map((o) => o.value)).toEqual(["", "main", "dev"]));
    expect(picker.value).toBe("dev");
    await fireEvent.change(picker, { target: { value: "main" } });
    expect(workspace.tabs[0].database).toBe("main");
    expect(files.setScriptContext).toHaveBeenCalledWith("/s/Script-1.sql", "prod", "main");
  });

  it("falls back to the connection's configured database", async () => {
    render(SqlTab, { tab: addTab() });
    const picker = (await screen.findByLabelText("Database")).querySelector("select")!;
    expect(picker.value).toBe("main");
  });

  it("lists schemas for Postgres and passes the chosen one to autocomplete", async () => {
    render(SqlTab, { tab: addTab({ connectionId: "pg", database: "sales" }) });
    const picker = (await screen.findByLabelText("Schema")).querySelector("select")!;
    await waitFor(() => expect(picker.options.length).toBe(3));
    expect(meta.listObjects).toHaveBeenCalledWith("sg", { database: "warehouse", schema: null, name: "warehouse" }, "schema");
    await waitFor(() => expect(meta.completionSchema).toHaveBeenCalledWith("sg", "sales"));
  });

  it("switching the connection picker rebinds the script and resets its database", async () => {
    const tab = addTab({ database: "dev" });
    render(SqlTab, { tab });
    const conns = (await screen.findByLabelText("Connection")).querySelector("select")!;
    await fireEvent.change(conns, { target: { value: "pg" } });
    expect(workspace.tabs[0]).toMatchObject({ connectionId: "pg", database: undefined });
    expect(files.setScriptContext).toHaveBeenCalledWith("/s/Script-1.sql", "pg", null);
  });

  it("shows only the connection for SQLite", async () => {
    render(SqlTab, { tab: addTab({ connectionId: "lite" }) });
    await screen.findByLabelText("Connection");
    expect(screen.queryByLabelText("Database")).toBeNull();
    expect(screen.queryByLabelText("Schema")).toBeNull();
  });

  it("keeps the Run, Run script and Refresh schema buttons", async () => {
    render(SqlTab, { tab: addTab() });
    for (const name of ["Run", "Run script", "Refresh schema"]) {
      expect(await screen.findByRole("button", { name })).toBeTruthy();
    }
  });
});

describe("tab title", () => {
  it("shows the connection and database on table tabs so the same table from two databases can be told apart", () => {
    workspace.tabs = [
      { id: "b", kind: "table", title: "users", connectionId: "prod", object: { database: "main", schema: null, name: "users" }, dirty: false },
      { id: "c", kind: "table", title: "users", connectionId: "pg", object: { database: "warehouse", schema: "sales", name: "users" }, dirty: false },
    ];
    workspace.activeId = "b";
    render(TabStrip, { onNew: () => {} });
    expect(screen.getAllByTestId("tab-connection").map((n) => n.textContent)).toEqual(["talent-prod", "analytics"]);
    expect(screen.getAllByTestId("tab-database").map((n) => n.textContent)).toEqual(["main", "warehouse.sales"]);
    const tabs = screen.getAllByRole("tab");
    expect(tabs[0].getAttribute("title")).toBe("talent-prod › main › users");
  });

  it("shows the connection name in its color before the script name on SQL tabs", () => {
    workspace.tabs = [
      { id: "a", kind: "sql", title: "Script-1", connectionId: "prod", path: "/s/a.sql", dirty: false },
      { id: "b", kind: "table", title: "users", connectionId: "prod", dirty: false },
    ];
    workspace.activeId = "a";
    render(TabStrip, { onNew: () => {} });
    const names = screen.getAllByTestId("tab-connection");
    expect(names).toHaveLength(2);
    expect(screen.queryAllByTestId("tab-database")).toHaveLength(0);
    expect(names[0].textContent).toBe("talent-prod");
    expect(names[0].style.color).not.toBe("");
    expect(names[0].nextElementSibling?.textContent).toBe("Script-1");
  });
});
