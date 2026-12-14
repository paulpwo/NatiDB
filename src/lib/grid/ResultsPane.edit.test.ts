/* Script results: a single-table SELECT that includes the primary key is editable like a table tab. */
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { Cell, Column, ColumnInfo, StatementResult } from "../api/types";

const conn = { engine: "mysql" as "mysql" | "postgres", readOnly: false };
const api = vi.hoisted(() => ({
  execute: vi.fn(),
  cancel: vi.fn(async () => {}),
  fetchPage: vi.fn(),
  closeQuery: vi.fn(async () => {}),
  previewTableEdits: vi.fn(),
  applyTableEdits: vi.fn(),
}));
vi.mock("../api/query", () => api);
vi.mock("../api/meta", async (orig) => ({ ...(await orig<object>()), describeTable: vi.fn() }));
vi.mock("../ui/confirm.svelte", () => ({ confirmAsk: vi.fn(async () => true) }));
vi.mock("../state/sessions.svelte", () => ({
  sessions: {
    connectionById: () => conn,
    ensureSession: async (id: string) => ({ sessionId: "s-" + id, connectionId: id }),
  },
}));

import { describeTable } from "../api/meta";
import { settings } from "../settings/settings.svelte";
import { QueryRunner } from "../workspace/runner.svelte";
import ResultsPane from "./ResultsPane.svelte";

const col = (name: string, primaryKey: boolean): ColumnInfo => ({
  name,
  typeName: "text",
  nullable: true,
  default: null,
  primaryKey,
  comment: null,
});
const tableInfo = (pk = true) => ({ columns: [col("id", pk), col("note", false)] });
const cell = (c: HTMLElement, r: number, n: number) => c.querySelector<HTMLElement>(`[data-r="${r}"] [data-c="${n}"]`)!;

function result(sql: string, columns: Column[], rows: Cell[][]): StatementResult[] {
  return [{ kind: "rows", sql, queryId: "q1", columns, firstPage: { rows, done: true, truncated: false }, elapsedMs: 3 }];
}
const idNote = [
  { name: "id", typeName: "int" },
  { name: "note", typeName: "text" },
];
const data: Cell[][] = [
  [1, "one"],
  [2, "two"],
];

beforeEach(() => {
  localStorage.clear();
  settings.reset();
  localStorage.clear();
  conn.readOnly = false;
  conn.engine = "mysql";
  for (const f of Object.values(api)) f.mockReset();
  api.cancel.mockResolvedValue(undefined);
  api.closeQuery.mockResolvedValue(undefined);
  api.previewTableEdits.mockResolvedValue(["UPDATE `shop`.`items` SET `note` = 'ONE' WHERE `id` = 1"]);
  api.applyTableEdits.mockResolvedValue({ ok: true, statements: 1, rowsAffected: 1, failure: null });
  vi.mocked(describeTable).mockReset();
  vi.mocked(describeTable).mockResolvedValue(tableInfo() as never);
  Object.defineProperty(HTMLElement.prototype, "clientHeight", { configurable: true, get: () => 400 });
  vi.stubGlobal("ResizeObserver", class { observe() {} disconnect() {} unobserve() {} });
});

async function ran(sql: string, columns: Column[] = idNote, rows: Cell[][] = data) {
  api.execute.mockResolvedValue(result(sql, columns, rows));
  const runner = new QueryRunner();
  const view = render(ResultsPane, { props: { runner } });
  await runner.run("c1", sql, "shop");
  await waitFor(() => expect(cell(view.container, 0, 0)).toBeTruthy());
  return { runner, ...view };
}

async function typeInto(c: HTMLElement, r: number, n: number, value: string) {
  await fireEvent.dblClick(cell(c, r, n));
  const input = c.querySelector<HTMLInputElement>("input.editor");
  if (!input) return false;
  await fireEvent.input(input, { target: { value } });
  await fireEvent.keyDown(input, { key: "Enter" });
  return true;
}

describe("editable script results", () => {
  it("edits a cell of a single-table select and saves it through the table's reference", async () => {
    const { container } = await ran("select id, note from items where id < 10");
    await waitFor(() => expect((screen.getByRole("button", { name: "Add row" }) as HTMLButtonElement).disabled).toBe(false));
    expect(describeTable).toHaveBeenCalledWith("s-c1", { database: "shop", schema: null, name: "items" });
    expect(await typeInto(container, 0, 1, "ONE")).toBe(true);
    await fireEvent.click(screen.getByRole("button", { name: "Save" }));
    await waitFor(() => expect(api.previewTableEdits).toHaveBeenCalled());
    expect(api.previewTableEdits.mock.calls[0][1]).toEqual({ database: "shop", schema: null, name: "items" });
    expect(api.previewTableEdits.mock.calls[0][2]).toEqual({
      updates: [{ key: [{ column: "id", value: 1 }], set: [{ column: "note", value: "ONE" }] }],
      inserts: [],
      deletes: [],
    });
    expect(api.applyTableEdits).not.toHaveBeenCalled();
    await fireEvent.click(await screen.findByRole("button", { name: "Confirm" }));
    await waitFor(() => expect(api.applyTableEdits).toHaveBeenCalledTimes(1));
    // The statement runs again so the grid shows what was saved.
    await waitFor(() => expect(api.execute).toHaveBeenCalledTimes(2));
    expect(api.execute.mock.calls[1][1]).toBe("select id, note from items where id < 10");
  });

  it("routes Postgres scripts through the schema", async () => {
    conn.engine = "postgres";
    await ran('select * from public."Items"');
    await waitFor(() => expect(describeTable).toHaveBeenCalled());
    expect(describeTable).toHaveBeenCalledWith("s-c1", { database: null, schema: "public", name: "Items" });
  });

  it("only mapped table columns can be edited: an aliased column and an expression are refused", async () => {
    const cols = [
      { name: "id", typeName: "int" },
      { name: "n", typeName: "text" },
      { name: "up", typeName: "text" },
    ];
    const { container } = await ran("select id, note as n, upper(note) as up from items", cols, [[1, "one", "ONE"]]);
    await waitFor(() => expect((screen.getByRole("button", { name: "Add row" }) as HTMLButtonElement).disabled).toBe(true));
    expect(await typeInto(container, 0, 1, "x")).toBe(false);
    expect(await typeInto(container, 0, 2, "x")).toBe(false);
    expect(await typeInto(container, 0, 0, "7")).toBe(true);
  });

  it("stays read-only with a reason for a join and keeps the query-result row actions off", async () => {
    const { container } = await ran("select * from items i join other o on o.id = i.id");
    expect(await screen.findByText("Read-only: joins cannot be edited.")).toBeTruthy();
    expect(describeTable).not.toHaveBeenCalled();
    expect(await typeInto(container, 0, 1, "x")).toBe(false);
    const add = screen.getByRole("button", { name: "Add row" }) as HTMLButtonElement;
    expect(add.disabled).toBe(true);
    expect(document.getElementById(add.getAttribute("aria-describedby")!)?.textContent).toBe("Query results are not editable.");
  });

  it("is read-only when the result leaves out the primary key", async () => {
    const { container } = await ran("select note from items", [{ name: "note", typeName: "text" }], [["one"]]);
    expect(await screen.findByText(/does not include every primary key column/)).toBeTruthy();
    expect(await typeInto(container, 0, 0, "x")).toBe(false);
  });

  it("respects read-only connections without describing the table", async () => {
    conn.readOnly = true;
    const { container } = await ran("select id, note from items");
    expect(await screen.findByText("Read-only connection: editing is disabled.")).toBeTruthy();
    expect(describeTable).not.toHaveBeenCalled();
    expect(await typeInto(container, 0, 1, "x")).toBe(false);
  });
});

describe("a run that moves the current database or schema", () => {
  async function ranScript(script: string, stmt: string, engine: "mysql" | "postgres" = "mysql") {
    conn.engine = engine;
    api.execute.mockResolvedValue(result(stmt, idNote, data));
    const runner = new QueryRunner();
    const view = render(ResultsPane, { props: { runner } });
    await runner.run("c1", script, "shop");
    await waitFor(() => expect(cell(view.container, 0, 0)).toBeTruthy());
    return view;
  }

  it("USE before an unqualified SELECT makes the result read-only with a reason", async () => {
    const { container } = await ranScript("USE other; SELECT * FROM t", "SELECT * FROM t");
    expect(await screen.findByText(/earlier statement .* current database or schema/i)).toBeTruthy();
    expect(describeTable).not.toHaveBeenCalled();
    expect(await typeInto(container, 0, 1, "x")).toBe(false);
  });

  it("SET search_path, set_config and RESET also count on Postgres", async () => {
    for (const pre of ["SET search_path TO other", "select set_config('search_path','other',false)", "RESET search_path", "DISCARD ALL"]) {
      cleanup();
      vi.mocked(describeTable).mockClear();
      const { container } = await ranScript(`${pre}; select * from t`, "select * from t", "postgres");
      await waitFor(() => expect(screen.getByText(/current database or schema/i)).toBeTruthy());
      expect(describeTable).not.toHaveBeenCalled();
      expect(await typeInto(container, 0, 1, "x")).toBe(false);
    }
  });

  it("a qualified table is still editable after a USE, and a USE after the SELECT does not matter", async () => {
    const a = await ranScript("USE other; SELECT * FROM shop.t", "SELECT * FROM shop.t");
    await waitFor(() => expect(describeTable).toHaveBeenCalled());
    expect(describeTable).toHaveBeenCalledWith("s-c1", { database: "shop", schema: null, name: "t" });
    await waitFor(() => expect((screen.getByRole("button", { name: "Add row" }) as HTMLButtonElement).disabled).toBe(false));
    expect(await typeInto(a.container, 0, 1, "x")).toBe(true);
    cleanup();
    vi.mocked(describeTable).mockClear();
    const b = await ranScript("SELECT * FROM t; USE other", "SELECT * FROM t");
    await waitFor(() => expect(describeTable).toHaveBeenCalledWith("s-c1", { database: "shop", schema: null, name: "t" }));
    await waitFor(() => expect((screen.getByRole("button", { name: "Add row" }) as HTMLButtonElement).disabled).toBe(false));
    expect(await typeInto(b.container, 0, 1, "x")).toBe(true);
  });
});
