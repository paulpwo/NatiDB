import { flushSync } from "svelte";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { Cell, Column, Page } from "../api/types";

vi.mock("../api/query", () => ({
  fetchPage: vi.fn(),
  closeQuery: vi.fn(async () => {}),
}));

import { fetchPage } from "../api/query";
import { ResultSource } from "./resultSource.svelte";

const cols: Column[] = [{ name: "id", typeName: "int" }];

function page(from: number, n: number, done: boolean): Page {
  const rows: Cell[][] = [];
  for (let i = 0; i < n; i++) rows.push([from + i]);
  return { rows, done, truncated: false };
}

beforeEach(() => vi.mocked(fetchPage).mockReset());

describe("ResultSource", () => {
  it("notifies readers of count and done when a page is appended (F3: the counter was stuck)", async () => {
    const src = new ResultSource("q1", cols, page(0, 500, false));
    const seen: string[] = [];
    const stop = $effect.root(() => {
      $effect(() => {
        seen.push(`${src.count}/${src.done}`);
      });
    });
    flushSync();
    vi.mocked(fetchPage).mockResolvedValueOnce(page(500, 500, false)).mockResolvedValueOnce(page(1000, 20, true));
    await src.loadMore();
    flushSync();
    await src.loadMore();
    flushSync();
    stop();
    expect(seen).toEqual(["500/false", "1000/false", "1020/true"]);
  });

  it("shares one in-flight fetch between concurrent callers and never fetches past done", async () => {
    const src = new ResultSource("q2", cols, page(0, 500, false));
    let release!: (p: Page) => void;
    vi.mocked(fetchPage).mockReturnValueOnce(new Promise<Page>((r) => (release = r)));
    const a = src.loadMore();
    const b = src.loadMore();
    expect(fetchPage).toHaveBeenCalledTimes(1);
    expect(fetchPage).toHaveBeenCalledWith("q2", 500);
    release(page(500, 3, true));
    await Promise.all([a, b]);
    expect(src.count).toBe(503);
    await src.loadMore();
    expect(fetchPage).toHaveBeenCalledTimes(1);
  });
});
