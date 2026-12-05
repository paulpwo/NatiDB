import { beforeEach, describe, expect, it, vi } from "vitest";

const query = vi.hoisted(() => ({ fetchPage: vi.fn(), closeQuery: vi.fn() }));
vi.mock("../api/query", () => query);

import { exportResult, type ExportDeps } from "./exportRun";
import { ResultSource } from "./resultSource.svelte";

const cols = [
  { name: "id", typeName: "int" },
  { name: "v", typeName: "text" },
];

function source() {
  return new ResultSource("q1", cols, { rows: [[1, "a"]], done: false, truncated: false }, 2);
}

/** Collects what the native side would write to disk. */
function fakeDeps(over: Partial<ExportDeps> = {}) {
  const chunks: string[] = [];
  const deps = {
    begin: vi.fn(async (name: string) => ({ id: "h1", path: "/out/" + name })),
    append: vi.fn(async (_id: string, chunk: string) => void chunks.push(chunk)),
    finish: vi.fn(async () => {}),
    abort: vi.fn(async () => {}),
    ...over,
  } satisfies ExportDeps;
  return { deps, text: () => chunks.join("") };
}

describe("exportResult (JD-S6)", () => {
  beforeEach(() => {
    query.fetchPage.mockReset();
    query.closeQuery.mockReset();
  });

  it("streams the loaded rows and each further page without growing the grid source", async () => {
    query.fetchPage
      .mockResolvedValueOnce({ rows: [[2, "b,c"], [3, null]], done: false, truncated: false })
      .mockResolvedValueOnce({ rows: [[4, 'q"']], done: true, truncated: false });
    const src = source();
    const progress: number[] = [];
    const { deps, text } = fakeDeps({ onProgress: (n) => progress.push(n), chunkRows: 2 });
    const out = await exportResult(src, "csv", deps);
    expect(out).toEqual({ status: "done", path: "/out/result.csv", rows: 4, truncated: false });
    expect(deps.begin).toHaveBeenCalledWith("result.csv", "csv");
    expect(query.fetchPage).toHaveBeenCalledWith("q1", 2);
    expect(text()).toBe('id,v\r\n1,a\r\n2,"b,c"\r\n3,\r\n4,"q"""\r\n');
    // Rows went to the file in chunks of two and never into the grid's array.
    expect(vi.mocked(deps.append).mock.calls.length).toBeGreaterThan(2);
    expect(src.rows).toHaveLength(1);
    expect(deps.finish).toHaveBeenCalledWith("h1");
    expect(deps.abort).not.toHaveBeenCalled();
    expect(progress.at(-1)).toBe(4);
    // The cursor is drained: the grid says so instead of silently stopping.
    expect(src.done).toBe(true);
    expect(src.error).toMatch(/Run the query again/);
  });

  it("writes JSON identical to a one-shot serialization, whatever the chunking", async () => {
    query.fetchPage.mockResolvedValueOnce({ rows: [[2, null]], done: true, truncated: false });
    const { deps, text } = fakeDeps({ chunkRows: 1 });
    await exportResult(source(), "json", deps);
    expect(text()).toBe('[\n  {"id": 1, "v": "a"},\n  {"id": 2, "v": null}\n]\n');
    expect(JSON.parse(text())).toEqual([
      { id: 1, v: "a" },
      { id: 2, v: null },
    ]);
  });

  it("writes [] for an empty JSON result", async () => {
    const empty = new ResultSource("q", cols, { rows: [], done: true, truncated: false });
    const { deps, text } = fakeDeps();
    await exportResult(empty, "json", deps);
    expect(text()).toBe("[]\n");
  });

  it("does nothing when the save dialog is cancelled", async () => {
    const { deps } = fakeDeps({ begin: vi.fn(async () => null) });
    expect(await exportResult(source(), "json", deps)).toEqual({ status: "cancelled" });
    expect(query.fetchPage).not.toHaveBeenCalled();
    expect(deps.append).not.toHaveBeenCalled();
  });

  it("aborts the partial file when a page cannot be fetched", async () => {
    query.fetchPage.mockRejectedValue({ code: "database", message: "cursor lost" });
    const { deps } = fakeDeps();
    await expect(exportResult(source(), "csv", deps)).rejects.toThrow("cursor lost");
    expect(deps.abort).toHaveBeenCalledWith("h1");
    expect(deps.finish).not.toHaveBeenCalled();
  });

  it("aborts and reports cancelled when the user cancels mid-export", async () => {
    let cancelled = false;
    query.fetchPage.mockImplementation(async () => {
      cancelled = true;
      return { rows: [[2, "b"]], done: false, truncated: false };
    });
    const { deps } = fakeDeps({ isCancelled: () => cancelled });
    expect(await exportResult(source(), "csv", deps)).toEqual({ status: "cancelled" });
    expect(deps.abort).toHaveBeenCalledWith("h1");
    expect(deps.finish).not.toHaveBeenCalled();
  });

  it("reports when any exported cell was cut at 64 KiB", async () => {
    query.fetchPage.mockResolvedValueOnce({ rows: [[2, "x"]], done: true, truncated: true });
    const { deps } = fakeDeps();
    const out = await exportResult(source(), "csv", deps);
    expect(out).toMatchObject({ status: "done", truncated: true });
  });
});
