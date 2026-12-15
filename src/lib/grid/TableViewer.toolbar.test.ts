/* T11 / S13: the results toolbar inside the table viewer, with the backend commands mocked. */
import { fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { Cell, ColumnInfo, TablePage } from "../api/types";

const conn = { engine: "postgres" as const, readOnly: false };

vi.mock("../api/query", () => ({
  tablePage: vi.fn(),
  tableCount: vi.fn(),
  applyTableEdits: vi.fn(),
  previewTableEdits: vi.fn(),
}));
vi.mock("../api/meta", async (orig) => ({ ...(await orig<object>()), describeTable: vi.fn() }));
vi.mock("../ui/confirm.svelte", () => ({ confirmAsk: vi.fn(async () => true) }));
vi.mock("../state/sessions.svelte", () => ({
  sessions: {
    connectionById: () => conn,
    ensureSession: async () => ({ sessionId: "s1", connectionId: "c1" }),
  },
}));

import { describeTable } from "../api/meta";
import { applyTableEdits, previewTableEdits, tableCount, tablePage } from "../api/query";
import { settings } from "../settings/settings.svelte";
import { confirmAsk } from "../ui/confirm.svelte";
import TableViewer from "../workspace/TableViewer.svelte";

const columns = [
  { name: "id", typeName: "integer" },
  { name: "note", typeName: "text" },
];
const object = { database: null, schema: "public", name: "items" };
const tab = { id: "t1", connectionId: "c1", object } as never;
const block = (from: number, n: number): Cell[][] => Array.from({ length: n }, (_, i) => [from + i, "n" + (from + i)]);

function page(rows: Cell[][], hasMore = false, extra: Partial<TablePage> = {}): TablePage {
  return { columns, rows: rows.map((r) => [...r]), hasMore, truncated: false, elapsedMs: 28, ...extra };
}

function info(): { columns: ColumnInfo[] } {
  const col = (name: string, typeName: string, primaryKey: boolean): ColumnInfo => ({
    name,
    typeName,
    nullable: true,
    default: null,
    primaryKey,
    comment: null,
  });
  return { columns: [col("id", "integer", true), col("note", "text", false)] };
}

const cell = (c: HTMLElement, r: number, col: number) => c.querySelector<HTMLElement>(`[data-r="${r}"] [data-c="${col}"]`)!;
const button = (name: string) => screen.getByRole("button", { name }) as HTMLButtonElement;
const request = (n: number) => vi.mocked(tablePage).mock.calls[n][1];

beforeEach(() => {
  conn.readOnly = false;
  localStorage.clear();
  settings.reset();
  localStorage.clear();
  for (const f of [tablePage, tableCount, applyTableEdits, previewTableEdits, describeTable, confirmAsk]) vi.mocked(f).mockReset();
  vi.mocked(confirmAsk).mockResolvedValue(true);
  vi.mocked(tablePage).mockImplementation(async (_s, req) => page(block(req.offset, Math.min(req.limit, 1234 - req.offset)), req.offset + req.limit < 1234));
  vi.mocked(tableCount).mockResolvedValue(1234);
  vi.mocked(describeTable).mockResolvedValue(info() as never);
  vi.mocked(previewTableEdits).mockResolvedValue(["UPDATE ..."]);
  Object.defineProperty(HTMLElement.prototype, "clientHeight", { configurable: true, get: () => 400 });
  vi.stubGlobal("ResizeObserver", class { observe() {} disconnect() {} unobserve() {} });
});

async function opened() {
  const view = render(TableViewer, { tab });
  await waitFor(() => expect(cell(view.container, 0, 1)).toBeTruthy());
  await waitFor(() => expect(button("Add row").disabled).toBe(false));
  return view;
}

describe("record view", () => {
  it("the toolbar's Record view button swaps the grid for the one-row form and back", async () => {
    await opened();
    expect(screen.queryByRole("form", { name: "Record view" })).toBeNull();
    await fireEvent.click(button("Record view"));
    await waitFor(() => expect(screen.getByRole("form", { name: "Record view" })).toBeTruthy());
    expect(screen.getByText(/Row 1 of/)).toBeTruthy();
    await fireEvent.click(button("Record view"));
    await waitFor(() => expect(screen.queryByRole("form", { name: "Record view" })).toBeNull());
  });
});

describe("page navigation", () => {
  it("never counts rows on its own", async () => {
    await opened();
    expect(tableCount).not.toHaveBeenCalled();
    expect(screen.getByText("500+")).toBeTruthy();
  });

  it("next, previous and first move the window and the row numbers follow", async () => {
    const { container } = await opened();
    expect(button("Previous page").disabled).toBe(true);
    await fireEvent.click(button("Next page"));
    await waitFor(() => expect(tablePage).toHaveBeenCalledTimes(2));
    expect(request(1)).toMatchObject({ offset: 500, limit: 500 });
    await waitFor(() => expect(container.querySelector('[data-r="0"] .num')?.textContent).toBe("501"));
    expect(tableCount).not.toHaveBeenCalled();
    await fireEvent.click(button("Previous page"));
    await waitFor(() => expect(tablePage).toHaveBeenCalledTimes(3));
    expect(request(2)).toMatchObject({ offset: 0 });
    await waitFor(() => expect(container.querySelector('[data-r="0"] .num')?.textContent).toBe("1"));
  });

  it("Last counts once, then jumps to the last page start", async () => {
    await opened();
    await fireEvent.click(button("Last page"));
    await waitFor(() => expect(tablePage).toHaveBeenCalledTimes(2));
    expect(tableCount).toHaveBeenCalledTimes(1);
    expect(vi.mocked(tableCount).mock.calls[0]).toEqual(["s1", object, null]);
    expect(request(1)).toMatchObject({ offset: 1000 });
    await waitFor(() => expect(screen.getByText("1,234")).toBeTruthy());
    await fireEvent.click(button("First page"));
    await waitFor(() => expect(tablePage).toHaveBeenCalledTimes(3));
    expect(request(2)).toMatchObject({ offset: 0 });
    expect(tableCount).toHaveBeenCalledTimes(1);
  });

  it("the row-count badge calculates the total only when asked", async () => {
    await opened();
    await fireEvent.click(button("Calculate total row count"));
    await waitFor(() => expect(screen.getByText("1,234")).toBeTruthy());
    expect(tableCount).toHaveBeenCalledTimes(1);
  });

  it("the count uses the applied filter", async () => {
    const { container } = await opened();
    await fireEvent.input(container.querySelector("input[type=text]")!, { target: { value: "id > 5" } });
    await fireEvent.click(screen.getByRole("button", { name: "Apply" }));
    await waitFor(() => expect(tablePage).toHaveBeenCalledTimes(2));
    await fireEvent.click(button("Calculate total row count"));
    await waitFor(() => expect(tableCount).toHaveBeenCalledTimes(1));
    expect(vi.mocked(tableCount).mock.calls[0][2]).toBe("id > 5");
  });

  it("fetch all asks first, shows the known total, then loads every page", async () => {
    await opened();
    await fireEvent.click(button("Calculate total row count"));
    await waitFor(() => expect(screen.getByText("1,234")).toBeTruthy());
    await fireEvent.click(button("Fetch all rows"));
    await waitFor(() => expect(confirmAsk).toHaveBeenCalledTimes(1));
    expect(vi.mocked(confirmAsk).mock.calls[0][0].message).toContain("1,234");
    await waitFor(() => expect(tablePage).toHaveBeenCalledTimes(3));
    expect(request(1)).toMatchObject({ offset: 500 });
    expect(request(2)).toMatchObject({ offset: 1000 });
    await waitFor(() => expect(button("Fetch all rows").disabled).toBe(true));
  });

  it("declining the fetch-all confirmation loads nothing", async () => {
    vi.mocked(confirmAsk).mockResolvedValue(false);
    await opened();
    await fireEvent.click(button("Fetch all rows"));
    await waitFor(() => expect(confirmAsk).toHaveBeenCalledTimes(1));
    expect(vi.mocked(confirmAsk).mock.calls[0][0].message).toMatch(/not known/);
    expect(tablePage).toHaveBeenCalledTimes(1);
  });
});

describe("fetch size", () => {
  const field = () => screen.getByRole("textbox", { name: "Fetch size" }) as HTMLInputElement;

  it("defaults to 500, persists a new size and reloads with it", async () => {
    await opened();
    expect(field().value).toBe("500");
    await fireEvent.input(field(), { target: { value: "100" } });
    await fireEvent.keyDown(field(), { key: "Enter" });
    await waitFor(() => expect(tablePage).toHaveBeenCalledTimes(2));
    expect(request(1)).toMatchObject({ offset: 0, limit: 100 });
    expect(localStorage.getItem("natidb.fetchSize")).toBe("100");
  });

  it("clamps out-of-range values and drops text that is not a number", async () => {
    await opened();
    await fireEvent.input(field(), { target: { value: "999999" } });
    await fireEvent.blur(field());
    await waitFor(() => expect(tablePage).toHaveBeenCalledTimes(2));
    expect(request(1).limit).toBe(50_000);
    await waitFor(() => expect(field().value).toBe("50000"));
    await fireEvent.input(field(), { target: { value: "lots" } });
    await fireEvent.blur(field());
    expect(field().value).toBe("50000");
    expect(tablePage).toHaveBeenCalledTimes(2);
  });

  it("reacts to the fetch size changed in the settings screen", async () => {
    await opened();
    settings.set("fetchSize", 100);
    // The mocked page ignores the limit, so the lazy loader may ask for one more page: only the reload matters here.
    await waitFor(() => expect(vi.mocked(tablePage).mock.calls.length).toBeGreaterThanOrEqual(2));
    expect(request(1)).toMatchObject({ offset: 0, limit: 100 });
    await waitFor(() => expect(field().value).toBe("100"));
  });

  it("starts from the stored size", async () => {
    localStorage.setItem("natidb.fetchSize", "200");
    render(TableViewer, { tab });
    await waitFor(() => expect(tablePage).toHaveBeenCalledTimes(1));
    expect(request(0).limit).toBe(200);
  });
});

describe("refresh and status line", () => {
  it("Refresh re-reads the current window in place", async () => {
    const { container } = await opened();
    await fireEvent.click(button("Next page"));
    await waitFor(() => expect(tablePage).toHaveBeenCalledTimes(2));
    await waitFor(() => expect(container.querySelector('[data-r="0"] .num')?.textContent).toBe("501"));
    await fireEvent.click(button("Refresh"));
    await waitFor(() => expect(tablePage).toHaveBeenCalledTimes(3));
    expect(request(2)).toMatchObject({ offset: 500, limit: 500 });
    expect(container.querySelector('[data-r="0"] .num')?.textContent).toBe("501");
  });

  it("Refresh waits for pending changes instead of dropping them", async () => {
    const { container } = await opened();
    await fireEvent.dblClick(cell(container, 0, 1));
    const input = container.querySelector<HTMLInputElement>("input.editor")!;
    await fireEvent.input(input, { target: { value: "X" } });
    await fireEvent.keyDown(input, { key: "Enter" });
    await screen.findByText("1 pending change");
    await fireEvent.click(button("Refresh"));
    expect(await screen.findByText(/Save or discard the pending changes first/)).toBeTruthy();
    expect(tablePage).toHaveBeenCalledTimes(1);
  });

  it("prints the DBeaver-style status line", async () => {
    await opened();
    expect(
      screen.getByText(/^500 row\(s\) fetched - \d+\.\d{3}s \(0\.028s fetch\), on \d{4}-\d{2}-\d{2} at \d{2}:\d{2}:\d{2}$/),
    ).toBeTruthy();
  });

  it("offers the auto-refresh choices", async () => {
    await opened();
    await fireEvent.click(button("Auto-refresh"));
    const items = screen.getAllByRole("menuitemradio").map((i) => i.textContent?.replace("✓", "").trim());
    expect(items).toEqual(["Off", "5 s", "10 s", "30 s", "60 s"]);
    expect(screen.getByRole("menuitemradio", { name: /Off/ }).getAttribute("aria-checked")).toBe("true");
  });
});

describe("row actions", () => {
  it("duplicate row copies the values but leaves the primary key to the server", async () => {
    const { container } = await opened();
    // The first row starts selected, so the row actions are ready before any click.
    await waitFor(() => expect(button("Duplicate row").disabled).toBe(false));
    await fireEvent.pointerDown(cell(container, 1, -1), { button: 0 });
    await waitFor(() => expect(button("Duplicate row").disabled).toBe(false));
    await fireEvent.click(button("Duplicate row"));
    const inputs = await waitFor(() => {
      const found = container.querySelectorAll<HTMLInputElement>(".newrows input");
      expect(found).toHaveLength(2);
      return found;
    });
    expect(inputs[0].value).toBe("");
    expect(inputs[1].value).toBe("n1");
    expect(await screen.findByText("1 pending change")).toBeTruthy();
  });

  it("Delete rows marks the selection and Save/Cancel follow the pending state", async () => {
    const { container } = await opened();
    await waitFor(() => expect(button("Delete rows").disabled).toBe(false));
    await fireEvent.pointerDown(cell(container, 0, -1), { button: 0 });
    await waitFor(() => expect(button("Delete rows").disabled).toBe(false));
    await fireEvent.click(button("Delete rows"));
    expect(await screen.findByText("1 pending change")).toBeTruthy();
    expect(button("Save").disabled).toBe(false);
    await fireEvent.click(button("Cancel changes"));
    await waitFor(() => expect(screen.queryByText(/pending change/)).toBeNull());
    expect(button("Save").disabled).toBe(true);
  });

  it("explains why editing is off on a read-only connection", async () => {
    conn.readOnly = true;
    await waitFor(() => undefined);
    render(TableViewer, { tab });
    await waitFor(() => expect(screen.getAllByText(/Read-only connection/).length).toBeGreaterThan(0));
    for (const name of ["Edit cell", "Add row", "Duplicate row", "Delete rows"]) {
      const b = button(name);
      expect(b.disabled).toBe(true);
      const why = b.getAttribute("aria-describedby");
      expect(document.getElementById(why!)?.textContent).toMatch(/Read-only connection/);
    }
  });
});

describe("partial save on a non-transactional engine (F-4)", () => {
  it("drops only the statements that ran, keeps the rest pending and says how many", async () => {
    const message = "Duplicate entry; the MyISAM storage engine is not transactional, so the statements before this one stay saved";
    vi.mocked(applyTableEdits).mockResolvedValue({
      ok: false,
      statements: 1,
      rowsAffected: 1,
      failure: { index: 1, applied: 1, statement: "UPDATE t SET note = 'B' WHERE id = 1", message },
    });
    // After the reload the first row holds its saved value.
    const { container } = await opened();
    for (const r of [0, 1]) {
      await fireEvent.dblClick(cell(container, r, 1));
      const input = container.querySelector<HTMLInputElement>("input.editor")!;
      await fireEvent.input(input, { target: { value: r === 0 ? "A" : "B" } });
      await fireEvent.keyDown(input, { key: "Enter" });
    }
    expect(await screen.findByText("2 pending changes")).toBeTruthy();
    await fireEvent.click(button("Save"));
    await screen.findByRole("dialog");
    await fireEvent.click(screen.getByRole("button", { name: "Confirm" }));
    const alert = await screen.findByRole("alert");
    expect(alert.textContent).toContain("1 change saved, 1 still pending");
    await waitFor(() => expect(tablePage).toHaveBeenCalledTimes(2));
    expect(await screen.findByText("1 pending change")).toBeTruthy();
    expect(button("Save").disabled).toBe(false);
  });
});

describe("unstable order hint (F-2)", () => {
  it("tells the user that page order may change when the table has no primary key or row id", async () => {
    vi.mocked(tablePage).mockResolvedValue(page(block(0, 3), false, { unstableOrder: true }));
    render(TableViewer, { tab });
    expect(await screen.findByText("No primary key: page order may change between pages")).toBeTruthy();
  });

  it("stays quiet otherwise", async () => {
    await opened();
    expect(screen.queryByText(/page order may change/)).toBeNull();
  });
});
