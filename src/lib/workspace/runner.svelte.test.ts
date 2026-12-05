/* Per-connection execution queue (JD-S3): tabs share one backend session. */
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { Page, StatementResult } from "../api/types";

const api = vi.hoisted(() => ({
  execute: vi.fn(),
  cancel: vi.fn(async () => {}),
  fetchPage: vi.fn(),
  closeQuery: vi.fn(async () => {}),
}));
vi.mock("../api/query", () => api);
vi.mock("../state/sessions.svelte", () => ({
  sessions: { ensureSession: async (id: string) => ({ sessionId: "s-" + id, connectionId: id }) },
}));

import { QueryRunner } from "./runner.svelte";

const affected = (sql: string): StatementResult[] => [{ kind: "affected", sql, rowsAffected: 1, elapsedMs: 1 }];

function deferred<T>() {
  let resolve!: (v: T) => void;
  const promise = new Promise<T>((r) => (resolve = r));
  return { promise, resolve };
}
const tick = () => new Promise((r) => setTimeout(r, 0));

beforeEach(() => {
  api.execute.mockReset();
  api.cancel.mockReset().mockResolvedValue(undefined);
  api.fetchPage.mockReset();
  api.closeQuery.mockReset().mockResolvedValue(undefined);
});

describe("QueryRunner database context", () => {
  it("passes the script's database to execute and reuses it on rerun", async () => {
    api.execute.mockResolvedValue(affected("select 1"));
    const r = new QueryRunner();
    await r.run("c1-ctx", "select 1", "shop");
    expect(api.execute).toHaveBeenLastCalledWith("s-c1-ctx", "select 1", expect.any(Number), false, "shop");
    await r.rerun();
    expect(api.execute).toHaveBeenLastCalledWith("s-c1-ctx", "select 1", expect.any(Number), false, "shop");
    await r.run("c1-ctx", "select 2");
    expect(api.execute).toHaveBeenLastCalledWith("s-c1-ctx", "select 2", expect.any(Number), false);
  });
});

describe("QueryRunner execution queue", () => {
  it("runs one batch at a time per connection and starts the next when the first ends", async () => {
    const c1 = "c1-1";
    const first = deferred<StatementResult[]>();
    api.execute.mockReturnValueOnce(first.promise).mockResolvedValueOnce(affected("select 2"));
    const a = new QueryRunner();
    const b = new QueryRunner();
    const pa = a.run(c1, "select 1");
    const pb = b.run(c1, "select 2");
    await tick();
    expect(api.execute).toHaveBeenCalledTimes(1);
    expect(b.running).toBe(true);
    expect(b.queued).toBe(true);
    first.resolve(affected("select 1"));
    await Promise.all([pa, pb]);
    expect(api.execute).toHaveBeenCalledTimes(2);
    expect(b.queued).toBe(false);
    expect(b.results[0].kind).toBe("affected");
  });

  it("different connections do not wait for each other", async () => {
    const c1 = "c1-2";
    const c2 = "c2-2";
    api.execute.mockReturnValue(new Promise(() => {}));
    void new QueryRunner().run(c1, "select 1");
    void new QueryRunner().run(c2, "select 1");
    await tick();
    expect(api.execute).toHaveBeenCalledTimes(2);
  });

  it("Cancel in a queued tab removes it without calling the backend cancel", async () => {
    const c1 = "c1-3";
    const first = deferred<StatementResult[]>();
    api.execute.mockReturnValueOnce(first.promise);
    const a = new QueryRunner();
    const b = new QueryRunner();
    const pa = a.run(c1, "select 1");
    const pb = b.run(c1, "select 2");
    await tick();
    await b.cancel();
    await pb;
    expect(api.cancel).not.toHaveBeenCalled();
    expect(b.running).toBe(false);
    expect(b.queued).toBe(false);
    first.resolve(affected("select 1"));
    await pa;
    expect(api.execute).toHaveBeenCalledTimes(1);
  });

  it("Cancel calls the backend cancel only for the batch that is running", async () => {
    const c1 = "c1-4";
    const first = deferred<StatementResult[]>();
    api.execute.mockReturnValueOnce(first.promise);
    const a = new QueryRunner();
    const b = new QueryRunner();
    const pa = a.run(c1, "select 1");
    void b.run(c1, "select 2");
    await tick();
    await a.cancel();
    expect(api.cancel).toHaveBeenCalledTimes(1);
    expect(api.cancel).toHaveBeenCalledWith("s-" + c1);
    first.resolve([{ kind: "error", sql: "select 1", message: "cancelled" }]);
    await pa;
  });

  it("a cancelled queue entry does not block the batches behind it", async () => {
    const c1 = "c1-5";
    const first = deferred<StatementResult[]>();
    api.execute.mockReturnValueOnce(first.promise).mockResolvedValueOnce(affected("select 3"));
    const a = new QueryRunner();
    const b = new QueryRunner();
    const c = new QueryRunner();
    const pa = a.run(c1, "select 1");
    const pb = b.run(c1, "select 2");
    const pc = c.run(c1, "select 3");
    await tick();
    await b.cancel();
    first.resolve(affected("select 1"));
    await Promise.all([pa, pb, pc]);
    expect(api.execute.mock.calls.map((x) => x[1])).toEqual(["select 1", "select 3"]);
  });
});

describe("result retired by another query (JD-S3)", () => {
  it("shows why the grid stopped when fetch_page reports not_found", async () => {
    const { ResultSource } = await import("../grid/resultSource.svelte");
    api.fetchPage.mockRejectedValue({ code: "not_found", message: "query q1" });
    const page: Page = { rows: [[1]], done: false, truncated: false };
    const src = new ResultSource("q1", [{ name: "id", typeName: "int" }], page);
    await src.loadMore();
    expect(src.error).toBe("Result closed by another query on this connection");
    expect(src.done).toBe(true);
  });
});
