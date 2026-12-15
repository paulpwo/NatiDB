/* T11 / S13: the results toolbar under the SQL results pane (query results, cursor-based). */
import { fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { Cell, StatementResult } from "../api/types";

const api = vi.hoisted(() => ({
  execute: vi.fn(),
  cancel: vi.fn(async () => {}),
  fetchPage: vi.fn(),
  closeQuery: vi.fn(async () => {}),
}));
vi.mock("../api/query", () => api);
vi.mock("../ui/confirm.svelte", () => ({ confirmAsk: vi.fn(async () => true) }));
vi.mock("../state/sessions.svelte", () => ({
  sessions: { ensureSession: async (id: string) => ({ sessionId: "s-" + id, connectionId: id }) },
}));

import { confirmAsk } from "../ui/confirm.svelte";
import { settings } from "../settings/settings.svelte";
import { QueryRunner } from "../workspace/runner.svelte";
import ResultsPane from "./ResultsPane.svelte";
import ResultsToolbar from "./ResultsToolbar.svelte";

const columns = [{ name: "id", typeName: "integer" }];
const block = (from: number, n: number): Cell[][] => Array.from({ length: n }, (_, i) => [from + i]);
const rows = (sql: string, n = 3, done = true): StatementResult[] => [
  { kind: "rows", sql, queryId: "q1", columns, firstPage: { rows: block(0, n), done, truncated: false }, elapsedMs: 28 },
];
const button = (name: string) => screen.getByRole("button", { name }) as HTMLButtonElement;

beforeEach(() => {
  localStorage.clear();
  settings.reset();
  localStorage.clear();
  for (const f of [api.execute, api.fetchPage, api.cancel, api.closeQuery, vi.mocked(confirmAsk)]) f.mockReset();
  api.cancel.mockResolvedValue(undefined);
  api.closeQuery.mockResolvedValue(undefined);
  vi.mocked(confirmAsk).mockResolvedValue(true);
  Object.defineProperty(HTMLElement.prototype, "clientHeight", { configurable: true, get: () => 400 });
  vi.stubGlobal("ResizeObserver", class { observe() {} disconnect() {} unobserve() {} });
});

async function ran(sql: string, result: StatementResult[]) {
  api.execute.mockResolvedValue(result);
  const runner = new QueryRunner();
  const view = render(ResultsPane, { props: { runner } });
  await runner.run("c1", sql);
  return { runner, ...view };
}

describe("SQL results toolbar", () => {
  it("prints the fetched status line and the row count", async () => {
    await ran("select id from t", rows("select id from t"));
    expect(
      await screen.findByText(/^3 row\(s\) fetched - \d+\.\d{3}s \(0\.028s fetch\), on \d{4}-\d{2}-\d{2} at \d{2}:\d{2}:\d{2}$/),
    ).toBeTruthy();
    expect(screen.getByTitle("Row count").textContent).toBe("3");
  });

  it("statements without rows print an affected status line", async () => {
    await ran("delete from t", [{ kind: "affected", sql: "delete from t", rowsAffected: 3, elapsedMs: 5 }]);
    expect(await screen.findByText(/^3 row\(s\) affected - \d+\.\d{3}s$/)).toBeTruthy();
  });

  it("row actions are disabled and say that query results are not editable", async () => {
    await ran("select id from t", rows("select id from t"));
    for (const name of ["Edit cell", "Add row", "Duplicate row", "Delete rows"]) {
      const b = button(name);
      expect(b.disabled).toBe(true);
      expect(document.getElementById(b.getAttribute("aria-describedby")!)?.textContent).toBe("Query results are not editable.");
    }
  });

  it("only moves forward: previous and last are disabled, next reads a page of the fetch size", async () => {
    localStorage.setItem("natidb.fetchSize", "200");
    const { runner } = await ran("select id from t", rows("select id from t", 200, false));
    expect(api.execute.mock.calls[0][2]).toBe(200);
    await waitFor(() => expect(button("Next page").disabled).toBe(false));
    expect(button("Previous page").disabled).toBe(true);
    expect(button("Last page").disabled).toBe(true);
    api.fetchPage.mockResolvedValue({ rows: block(200, 5), done: true, truncated: false });
    await fireEvent.click(button("Next page"));
    await waitFor(() => expect(api.fetchPage).toHaveBeenCalledWith("q1", 200));
    await waitFor(() => expect(button("Next page").disabled).toBe(true));
    const first = runner.results[0];
    expect(first.kind === "rows" && first.source.count).toBe(205);
  });

  it("fetch all asks for confirmation and drains the cursor", async () => {
    await ran("select id from t", rows("select id from t", 500, false));
    api.fetchPage
      .mockResolvedValueOnce({ rows: block(500, 500), done: false, truncated: false })
      .mockResolvedValueOnce({ rows: block(1000, 7), done: true, truncated: false });
    await fireEvent.click(button("Fetch all rows"));
    await waitFor(() => expect(confirmAsk).toHaveBeenCalledTimes(1));
    await waitFor(() => expect(api.fetchPage).toHaveBeenCalledTimes(2));
    await waitFor(() => expect(screen.getByText("1,007")).toBeTruthy());
  });

  it("follows the fetch size changed in the settings screen, for the field and the next page", async () => {
    const { runner } = await ran("select id from t", rows("select id from t", 3, false));
    await screen.findByText(/row\(s\) fetched/);
    settings.set("fetchSize", 40);
    await waitFor(() => expect((screen.getByRole("textbox", { name: "Fetch size" }) as HTMLInputElement).value).toBe("40"));
    const r = runner.results[0];
    expect(r.kind === "rows" && r.source.pageSize).toBe(40);
  });

  it("changing the fetch size persists it for the next page and the next run", async () => {
    await ran("select id from t", rows("select id from t", 500, false));
    const field = screen.getByRole("textbox", { name: "Fetch size" }) as HTMLInputElement;
    await fireEvent.input(field, { target: { value: "50" } });
    await fireEvent.keyDown(field, { key: "Enter" });
    expect(localStorage.getItem("natidb.fetchSize")).toBe("50");
    api.fetchPage.mockResolvedValue({ rows: block(500, 50), done: false, truncated: false });
    await fireEvent.click(button("Next page"));
    await waitFor(() => expect(api.fetchPage).toHaveBeenCalledWith("q1", 50));
  });

  it("Refresh executes the same script again", async () => {
    await ran("select id from t", rows("select id from t"));
    await fireEvent.click(button("Refresh"));
    await waitFor(() => expect(api.execute).toHaveBeenCalledTimes(2));
    expect(api.execute.mock.calls[1][1]).toBe("select id from t");
  });

  it("auto-refresh is offered for reads and refused for statements that could write", async () => {
    const { unmount } = await ran("select id from t", rows("select id from t"));
    await fireEvent.click(button("Auto-refresh"));
    expect((screen.getByRole("menuitemradio", { name: /5 s/ }) as HTMLButtonElement).disabled).toBe(false);
    unmount();
    await ran("delete from t", [{ kind: "affected", sql: "delete from t", rowsAffected: 1, elapsedMs: 1 }]);
    await fireEvent.click(button("Auto-refresh"));
    expect((screen.getByRole("menuitemradio", { name: /5 s/ }) as HTMLButtonElement).disabled).toBe(true);
    expect((screen.getByRole("menuitemradio", { name: /Off/ }) as HTMLButtonElement).disabled).toBe(false);
  });
});

describe("Results keyboard focus", () => {
  /** Stand-in for the SQL editor: focusable, but not a text field. */
  function editor() {
    const el = document.createElement("div");
    el.tabIndex = 0;
    document.body.appendChild(el);
    el.focus();
    return el;
  }
  const viewport = (c: HTMLElement) => c.querySelector<HTMLElement>(".viewport");

  it("a run hands the keyboard to the grid with the first row selected", async () => {
    const ed = editor();
    const { container } = await ran("select id from t", rows("select id from t"));
    await waitFor(() => expect(document.activeElement).toBe(viewport(container)));
    expect([...container.querySelectorAll(".cell.selected")].map((e) => e.closest<HTMLElement>("[data-r]")!.dataset.r)).toEqual(["0"]);
    await fireEvent.keyDown(document.activeElement!, { key: "ArrowDown" });
    expect([...container.querySelectorAll(".cell.selected")].map((e) => e.closest<HTMLElement>("[data-r]")!.dataset.r)).toEqual(["1"]);
    ed.remove();
  });

  it("an auto-refresh does not pull the keyboard out of the editor", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    try {
      const { container } = await ran("select id from t", rows("select id from t"));
      await waitFor(() => expect(viewport(container)).toBeTruthy());
      await fireEvent.click(button("Auto-refresh"));
      await fireEvent.click(screen.getByRole("menuitemradio", { name: /5 s/ }));
      const ed = editor();
      await vi.advanceTimersByTimeAsync(5100);
      await waitFor(() => expect(api.execute).toHaveBeenCalledTimes(2));
      await vi.advanceTimersByTimeAsync(50);
      expect(document.activeElement).toBe(ed);
      ed.remove();
    } finally {
      vi.useRealTimers();
    }
  });
});

describe("Results toolbar: record view toggle and Save emphasis (S3, S5)", () => {
  const off = { disabled: false };
  const actions = { edit: off, add: off, duplicate: off, delete: off };
  const navs = { first: off, prev: off, next: off, last: off, fetchAll: off };
  function bar(extra: Record<string, unknown> = {}) {
    return render(ResultsToolbar, {
      props: {
        kind: "table",
        source: null,
        onRefresh: () => {},
        autoRefresh: 0,
        onAutoRefresh: () => {},
        rowActions: actions,
        onEdit: () => {},
        onAdd: () => {},
        onDuplicate: () => {},
        onDelete: () => {},
        nav: navs,
        onNav: () => {},
        fetchSize: 200,
        onFetchSize: () => {},
        badge: { text: "3", canCalculate: false },
        onCalculate: () => {},
        statusLine: "",
        ...extra,
      } as never,
    });
  }

  it("has a Record view toggle that reflects and flips recordMode", async () => {
    bar({ recordMode: false });
    const toggle = button("Record view");
    expect(toggle.getAttribute("aria-pressed")).toBe("false");
    await fireEvent.click(toggle);
    expect(button("Record view").getAttribute("aria-pressed")).toBe("true");
    await fireEvent.click(button("Record view"));
    expect(button("Record view").getAttribute("aria-pressed")).toBe("false");
  });

  it("the toggle is available for SQL results too", () => {
    bar({ kind: "sql" });
    expect(button("Record view")).toBeTruthy();
  });

  it("Save uses the primary style only while there are pending changes", () => {
    const { rerender } = bar({ pendingCount: 2, onSave: () => {} });
    expect(button("Save").classList.contains("primary")).toBe(true);
    expect(document.querySelector(".pending")!.textContent).toContain("2 pending changes");
    return rerender({ pendingCount: 0 }).then(() => {
      expect(button("Save").classList.contains("primary")).toBe(false);
      expect(button("Save").disabled).toBe(true);
    });
  });

  it("Refresh keeps the default style", () => {
    bar({ pendingCount: 1 });
    expect(button("Refresh").classList.contains("primary")).toBe(false);
  });
});
