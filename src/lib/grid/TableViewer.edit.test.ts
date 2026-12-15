/* Table viewer flows (S6 lazy paging, S11 editing) with the backend commands mocked. */
import { fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { Cell, ColumnInfo, TablePage } from "../api/types";

const conn = { engine: "postgres" as const, readOnly: false };

vi.mock("../api/query", () => ({
  tablePage: vi.fn(),
  applyTableEdits: vi.fn(),
  previewTableEdits: vi.fn(),
}));
vi.mock("../api/meta", async (orig) => ({ ...(await orig<object>()), describeTable: vi.fn() }));
vi.mock("../state/sessions.svelte", () => ({
  sessions: {
    connectionById: () => conn,
    ensureSession: async () => ({ sessionId: "s1", connectionId: "c1" }),
  },
}));

import { describeTable } from "../api/meta";
import { applyTableEdits, previewTableEdits, tablePage } from "../api/query";
import TableViewer from "../workspace/TableViewer.svelte";

const columns = [
  { name: "id", typeName: "integer" },
  { name: "note", typeName: "text" },
];
const rows: Cell[][] = [
  [1, "one"],
  [2, "two"],
];
const object = { database: null, schema: "public", name: "items" };
const tab = { id: "t1", connectionId: "c1", object } as never;

function info(pk: boolean): { columns: ColumnInfo[] } {
  const col = (name: string, typeName: string, primaryKey: boolean): ColumnInfo => ({
    name,
    typeName,
    nullable: true,
    default: null,
    primaryKey,
    comment: null,
  });
  return { columns: [col("id", "integer", pk), col("note", "text", false)] };
}

function page(rowSet: Cell[][] = rows, hasMore = false): TablePage {
  return { columns, rows: rowSet.map((r) => [...r]), hasMore, truncated: false, elapsedMs: 1 };
}

beforeEach(() => {
  conn.readOnly = false;
  for (const f of [tablePage, applyTableEdits, previewTableEdits, describeTable]) vi.mocked(f).mockReset();
  vi.mocked(tablePage).mockResolvedValue(page());
  vi.mocked(describeTable).mockResolvedValue(info(true) as never);
  vi.mocked(previewTableEdits).mockResolvedValue(['UPDATE "public"."items" SET "note" = \'ONE\' WHERE "id" = 1']);
  vi.mocked(applyTableEdits).mockResolvedValue({ ok: true, statements: 1, rowsAffected: 1, failure: null });
  Object.defineProperty(HTMLElement.prototype, "clientHeight", { configurable: true, get: () => 400 });
  vi.stubGlobal("ResizeObserver", class { observe() {} disconnect() {} unobserve() {} });
});

const cell = (c: HTMLElement, r: number, col: number) =>
  c.querySelector<HTMLElement>(`[data-r="${r}"] [data-c="${col}"]`)!;

/** The toolbar's Add row button is always there; it enables once the table details say rows can be told apart. */
const addRowEnabled = () =>
  waitFor(() => expect((screen.getByRole("button", { name: "Add row" }) as HTMLButtonElement).disabled).toBe(false));

async function edited(c: HTMLElement) {
  await waitFor(() => expect(cell(c, 0, 1)).toBeTruthy());
  await addRowEnabled();
  await fireEvent.dblClick(cell(c, 0, 1));
  const input = c.querySelector<HTMLInputElement>("input.editor")!;
  await fireEvent.input(input, { target: { value: "ONE" } });
  await fireEvent.keyDown(input, { key: "Enter" });
}

describe("table viewer lazy paging (S6)", () => {
  const request = (n: number) => vi.mocked(tablePage).mock.calls[n][1];
  const big = (from: number, n: number): Cell[][] => Array.from({ length: n }, (_, i) => [from + i, "n" + (from + i)]);

  it("opening a table reads one page on the metadata pool and nothing else", async () => {
    const { container } = render(TableViewer, { tab });
    await waitFor(() => expect(cell(container, 0, 1)).toBeTruthy());
    expect(tablePage).toHaveBeenCalledTimes(1);
    expect(vi.mocked(tablePage).mock.calls[0][0]).toBe("s1");
    expect(request(0)).toEqual({ object, filter: null, sort: [], offset: 0, limit: 500 });
  });

  it("fetches the next page only when scrolling near the end, one at a time", async () => {
    let release!: (p: TablePage) => void;
    vi.mocked(tablePage)
      .mockResolvedValueOnce(page(big(0, 500), true))
      .mockReturnValueOnce(new Promise<TablePage>((r) => (release = r)));
    const { container } = render(TableViewer, { tab });
    await waitFor(() => expect(cell(container, 0, 1)).toBeTruthy());
    expect(tablePage).toHaveBeenCalledTimes(1);
    const viewport = container.querySelector<HTMLElement>(".viewport")!;
    viewport.scrollTop = 26 * 450;
    await fireEvent.scroll(viewport);
    await waitFor(() => expect(tablePage).toHaveBeenCalledTimes(2));
    expect(request(1)).toMatchObject({ offset: 500, limit: 500 });
    await fireEvent.scroll(viewport);
    expect(tablePage).toHaveBeenCalledTimes(2);
    release(page(big(500, 3), false));
    await waitFor(() => expect(screen.getByText("503")).toBeTruthy());
  });

  it("sort and the WHERE filter re-query from offset 0", async () => {
    const { container } = render(TableViewer, { tab });
    await waitFor(() => expect(cell(container, 0, 1)).toBeTruthy());
    await fireEvent.click(container.querySelector('[role="columnheader"][title^="note"]')!);
    await waitFor(() => expect(tablePage).toHaveBeenCalledTimes(2));
    expect(request(1)).toMatchObject({ offset: 0, sort: [{ column: "note", desc: false }] });
    await fireEvent.input(container.querySelector("input[type=text]")!, { target: { value: "id > 1" } });
    await fireEvent.click(screen.getByRole("button", { name: "Apply" }));
    await waitFor(() => expect(tablePage).toHaveBeenCalledTimes(3));
    expect(request(2)).toMatchObject({ offset: 0, filter: "id > 1", sort: [{ column: "note", desc: false }] });
  });

  it("refuses a filter with a statement terminator without calling the backend", async () => {
    const { container } = render(TableViewer, { tab });
    await waitFor(() => expect(cell(container, 0, 1)).toBeTruthy());
    await fireEvent.input(container.querySelector("input[type=text]")!, { target: { value: "1=1; drop table t" } });
    await fireEvent.click(screen.getByRole("button", { name: "Apply" }));
    expect(await screen.findByText(/single expression/)).toBeTruthy();
    expect(tablePage).toHaveBeenCalledTimes(1);
  });

  it("shows a backend error instead of an empty grid", async () => {
    vi.mocked(tablePage).mockRejectedValueOnce({ code: "database", message: "relation does not exist" });
    render(TableViewer, { tab });
    expect((await screen.findByRole("alert")).textContent).toContain("relation does not exist");
  });
});

describe("table viewer inline editing (S11)", () => {
  it("shows the bottom bar only while there are pending changes", async () => {
    const { container } = render(TableViewer, { tab });
    await waitFor(() => expect(cell(container, 0, 1)).toBeTruthy());
    expect(screen.queryByText(/pending change/)).toBeNull();
    expect((screen.getByRole("button", { name: "Save" }) as HTMLButtonElement).disabled).toBe(true);
    await edited(container);
    expect(await screen.findByText("1 pending change")).toBeTruthy();
    expect((screen.getByRole("button", { name: "Save" }) as HTMLButtonElement).disabled).toBe(false);
    expect(cell(container, 0, 1).classList.contains("changed")).toBe(true);
    await fireEvent.click(screen.getByRole("button", { name: "Cancel changes" }));
    await waitFor(() => expect(screen.queryByText(/pending change/)).toBeNull());
    expect(cell(container, 0, 1).textContent).toBe("one");
  });

  it("Save previews the statements and sends nothing until Confirm; Cancel keeps the changes", async () => {
    const { container } = render(TableViewer, { tab });
    await edited(container);
    await fireEvent.click(await screen.findByRole("button", { name: "Save" }));
    const dialog = await screen.findByRole("dialog");
    expect(dialog.textContent).toContain("SET \"note\" = 'ONE' WHERE \"id\" = 1");
    expect(vi.mocked(previewTableEdits).mock.calls[0][2]).toEqual({
      updates: [{ key: [{ column: "id", value: 1 }], set: [{ column: "note", value: "ONE" }] }],
      inserts: [],
      deletes: [],
    });
    expect(applyTableEdits).not.toHaveBeenCalled();
    await fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(applyTableEdits).not.toHaveBeenCalled();
    expect(screen.getByText("1 pending change")).toBeTruthy();
    expect(cell(container, 0, 1).textContent).toBe("ONE");
  });

  it("refuses to edit a binary cell and says why (JD-S7)", async () => {
    vi.mocked(tablePage).mockResolvedValue({
      ...page([[1, "0xdeadbeef"]]),
      columns: [columns[0], { name: "note", typeName: "bytea" }],
    });
    const { container } = render(TableViewer, { tab });
    await waitFor(() => expect(cell(container, 0, 1)).toBeTruthy());
    await addRowEnabled();
    await fireEvent.dblClick(cell(container, 0, 1));
    expect(container.querySelector("input.editor")).toBeNull();
    expect((await screen.findByText(/Binary values cannot be edited/)).textContent).toBeTruthy();
  });

  it("Confirm applies once, clears the changes and reloads the first page", async () => {
    const { container } = render(TableViewer, { tab });
    await edited(container);
    await fireEvent.click(await screen.findByRole("button", { name: "Save" }));
    await screen.findByRole("dialog");
    await fireEvent.click(screen.getByRole("button", { name: "Confirm" }));
    await waitFor(() => expect(applyTableEdits).toHaveBeenCalledTimes(1));
    expect(vi.mocked(applyTableEdits).mock.calls[0].slice(0, 2)).toEqual(["s1", object]);
    await waitFor(() => expect(screen.queryByText(/pending change/)).toBeNull());
    await waitFor(() => expect(tablePage).toHaveBeenCalledTimes(2));
    expect(vi.mocked(tablePage).mock.calls[1][1]).toMatchObject({ offset: 0 });
  });

  it("keeps the changes and shows the failing statement when the apply rolls back", async () => {
    vi.mocked(applyTableEdits).mockResolvedValue({
      ok: false,
      statements: 0,
      rowsAffected: 0,
      failure: { index: 0, applied: 0, statement: "UPDATE t SET x = 1", message: "duplicate key" },
    });
    const { container } = render(TableViewer, { tab });
    await edited(container);
    await fireEvent.click(await screen.findByRole("button", { name: "Save" }));
    await screen.findByRole("dialog");
    await fireEvent.click(screen.getByRole("button", { name: "Confirm" }));
    const alert = await screen.findByRole("alert");
    expect(alert.textContent).toContain("duplicate key");
    expect(alert.textContent).toContain("UPDATE t SET x = 1");
    expect(tablePage).toHaveBeenCalledTimes(1);
    expect(screen.getByRole("dialog")).toBeTruthy();
  });

  it("a partial save on a non-transactional engine shows the backend message, clears edits and reloads (R2-9)", async () => {
    const message = "Duplicate entry; the MyISAM storage engine is not transactional, so the statements before this one stay saved";
    vi.mocked(applyTableEdits).mockResolvedValue({
      ok: false,
      statements: 1,
      rowsAffected: 1,
      failure: { index: 1, applied: 1, statement: "UPDATE t SET x = 2", message },
    });
    const { container } = render(TableViewer, { tab });
    await edited(container);
    await fireEvent.click(await screen.findByRole("button", { name: "Save" }));
    await screen.findByRole("dialog");
    await fireEvent.click(screen.getByRole("button", { name: "Confirm" }));
    const alert = await screen.findByRole("alert");
    expect(alert.textContent).toContain("stay saved");
    expect(alert.textContent).not.toContain("nothing was saved");
    await waitFor(() => expect(tablePage).toHaveBeenCalledTimes(2));
    expect(vi.mocked(tablePage).mock.calls[1][1]).toMatchObject({ offset: 0 });
    await waitFor(() => expect(screen.queryByText(/pending change/)).toBeNull());
  });

  it("Delete marks a row and an Add row button appends an input row", async () => {
    const { container } = render(TableViewer, { tab });
    await waitFor(() => expect(cell(container, 1, -1)).toBeTruthy());
    await addRowEnabled();
    await fireEvent.pointerDown(cell(container, 1, -1), { button: 0 });
    await fireEvent.keyDown(container.querySelector(".viewport")!, { key: "Delete" });
    expect(await screen.findByText("1 pending change")).toBeTruthy();
    await fireEvent.click(screen.getByRole("button", { name: "Add row" }));
    expect(await screen.findByText("2 pending changes")).toBeTruthy();
    expect(container.querySelectorAll(".newrows input")).toHaveLength(2);
  });

  it("is read-only with a hint for tables without a primary key", async () => {
    vi.mocked(describeTable).mockResolvedValue(info(false) as never);
    const { container } = render(TableViewer, { tab });
    await waitFor(() => expect(screen.getAllByText(/no primary key/).length).toBeGreaterThan(0));
    expect((screen.getByRole("button", { name: "Add row" }) as HTMLButtonElement).disabled).toBe(true);
    await fireEvent.dblClick(cell(container, 0, 1));
    expect(container.querySelector("input.editor")).toBeNull();
  });

  it("a restored tab whose first table-details read fails becomes editable on its own (S10)", async () => {
    vi.mocked(describeTable).mockRejectedValueOnce(new Error("pool timed out"));
    const { container } = render(TableViewer, { tab });
    await addRowEnabled();
    expect(container.querySelector(".ro")).toBeNull();
    await edited(container);
    expect(await screen.findByText("1 pending change")).toBeTruthy();
  });

  it("while table details keep failing it shows a visible read-only badge with the error and a Retry button (S10)", async () => {
    vi.mocked(describeTable)
      .mockRejectedValueOnce(new Error("pool timed out"))
      .mockRejectedValueOnce(new Error("pool timed out"));
    const { container } = render(TableViewer, { tab });
    await waitFor(() => expect(container.querySelector(".ro")?.textContent).toMatch(/table details are not available/));
    // The badge is visible (lock + warning style) and carries the backend error in its tooltip.
    const ro = container.querySelector<HTMLElement>(".ro")!;
    expect(ro.title).toContain("pool timed out");
    await fireEvent.click(screen.getByRole("button", { name: "Retry" }));
    await addRowEnabled();
    expect(container.querySelector(".ro")).toBeNull();
    await edited(container);
    expect(await screen.findByText("1 pending change")).toBeTruthy();
  });

  it("a refresh after a failed table-details read retries it (S10)", async () => {
    vi.mocked(describeTable)
      .mockRejectedValueOnce(new Error("pool timed out"))
      .mockRejectedValueOnce(new Error("pool timed out"));
    const { container } = render(TableViewer, { tab });
    await waitFor(() => expect(container.querySelector(".ro")).not.toBeNull());
    await fireEvent.click(screen.getByRole("button", { name: "Refresh" }));
    await addRowEnabled();
    expect(container.querySelector(".ro")).toBeNull();
  });

  it("is read-only with a hint on read-only connections", async () => {
    conn.readOnly = true;
    const { container } = render(TableViewer, { tab });
    await waitFor(() => expect(screen.getAllByText(/Read-only connection/).length).toBeGreaterThan(0));
    await fireEvent.dblClick(cell(container, 0, 1));
    expect(container.querySelector("input.editor")).toBeNull();
    expect((screen.getByRole("button", { name: "Add row" }) as HTMLButtonElement).disabled).toBe(true);
  });
});

describe("TableViewer keyboard focus", () => {
  it("opening the table hands the keyboard to the grid on its first row", async () => {
    const { workspace } = await import("../state/workspace.svelte");
    workspace.activeId = "t1";
    try {
      const { container } = render(TableViewer, { props: { tab } });
      await waitFor(() => expect(document.activeElement).toBe(container.querySelector(".viewport")));
      const selectedRows = () => [...new Set([...container.querySelectorAll(".cell.selected")].map((e) => e.closest<HTMLElement>("[data-r]")!.dataset.r))];
      expect(selectedRows()).toEqual(["0"]);
      await fireEvent.keyDown(document.activeElement!, { key: "ArrowDown" });
      expect(selectedRows()).toEqual(["1"]);
    } finally {
      workspace.activeId = null;
    }
  });
});
