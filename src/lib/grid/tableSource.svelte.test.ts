import { beforeEach, describe, expect, it, vi } from "vitest";
import type { Cell, TablePage } from "../api/types";

vi.mock("../api/query", () => ({ tablePage: vi.fn() }));
import { tablePage } from "../api/query";
import { TablePageSource } from "./tableSource.svelte";

const columns = [{ name: "id", typeName: "int" }];
const object = { database: null, schema: null, name: "t" };
const query = { sessionId: "s", object, filter: null, sort: [] };

function rows(from: number, n: number): Cell[][] {
  return Array.from({ length: n }, (_, i) => [from + i]);
}
/** A fake table of `total` rows served by offset/limit. */
function serve(total: number) {
  vi.mocked(tablePage).mockImplementation(async (_s, r) => {
    const n = Math.max(0, Math.min(r.limit, total - r.offset));
    return { columns, rows: rows(r.offset, n), hasMore: r.offset + n < total, truncated: false, elapsedMs: 1 } satisfies TablePage;
  });
}

beforeEach(() => {
  vi.mocked(tablePage).mockReset();
});

describe("TablePageSource", () => {
  it("appends pages by offset and stops when the backend says there is no more", async () => {
    serve(25);
    const src = await TablePageSource.open(query, 10);
    expect(src.count).toBe(10);
    await src.loadMore();
    await src.loadMore();
    expect(src.count).toBe(25);
    expect(src.done).toBe(true);
    await src.loadMore();
    expect(tablePage).toHaveBeenCalledTimes(3);
    expect(vi.mocked(tablePage).mock.calls.map((c) => c[1].offset)).toEqual([0, 10, 20]);
  });

  it("reload re-reads from offset 0 in place and keeps as many rows as were loaded", async () => {
    serve(40);
    const src = await TablePageSource.open(query, 10);
    await src.loadMore();
    await src.loadMore();
    const array = src.rows;
    vi.mocked(tablePage).mockClear();
    await src.reload(src.count);
    expect(src.rows).toBe(array);
    expect(src.count).toBe(30);
    expect(vi.mocked(tablePage).mock.calls.map((c) => c[1].offset)).toEqual([0, 10, 20]);
  });

  it("exports the loaded rows then the rest without growing the grid rows", async () => {
    serve(25);
    const src = await TablePageSource.open(query, 10);
    const seen: number[] = [];
    for await (const b of src.exportBatches(4)) for (const r of b.rows) seen.push(r[0] as number);
    expect(seen).toEqual(Array.from({ length: 25 }, (_, i) => i));
    expect(src.count).toBe(10);
  });
});
