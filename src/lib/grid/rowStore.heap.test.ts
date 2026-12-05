/*
 * Heap cost of the row store (F4, S6). Loads 150,000 rows of 5 short cells through the same path
 * the grid uses (fetchPage -> ResultSource.loadMore) and reports retained bytes per row.
 * Pages are JSON.parse'd like Tauri IPC responses. Run with --disableConsoleIntercept to see the line.
 */
import { describe, expect, it, vi } from "vitest";
import type { Column, Page } from "../api/types";

vi.mock("../api/query", () => ({
  fetchPage: vi.fn(),
  closeQuery: vi.fn(async () => {}),
}));

import { fetchPage } from "../api/query";
import { ResultSource } from "./resultSource.svelte";

/* The project has no Node type definitions, so the node modules are loaded untyped. */
const nodeModule = async (name: string) => (await import(/* @vite-ignore */ name)) as any;
const nodeProcess = (globalThis as any).process;
const v8 = await nodeModule("node:v8");
const vm = await nodeModule("node:vm");
v8.setFlagsFromString("--expose-gc");
const gc = vm.runInNewContext("gc") as () => void;

const ROWS = 150_000;
const PAGE = 500;
const cols: Column[] = ["id", "name", "email", "created", "score"].map((name) => ({ name, typeName: "text" }));

function pageJson(from: number): string {
  const rows = [];
  for (let i = 0; i < PAGE; i++) {
    const id = from + i;
    rows.push([id, `customer-${id}`, `user${id}@example.com`, "2026-12-05T01:10:44.123", id % 7 === 0 ? null : String(id * 3)]);
  }
  return JSON.stringify({ rows, done: from + PAGE >= ROWS, truncated: false });
}

function heap(): number {
  gc();
  gc();
  return nodeProcess.memoryUsage().heapUsed as number;
}

describe("row store heap", () => {
  it("retains under 1 KB per row for 150,000 rows of 5 short cells", async () => {
    let next = PAGE;
    vi.mocked(fetchPage).mockImplementation(async () => {
      const p = JSON.parse(pageJson(next)) as Page;
      next += PAGE;
      return p;
    });
    const before = heap();
    const src = new ResultSource("q", cols, JSON.parse(pageJson(0)) as Page);
    while (!src.done) await src.loadMore();
    const after = heap();
    expect(src.count).toBe(ROWS);
    const perRow = (after - before) / ROWS;
    console.info(`row store: ${ROWS} rows, ${((after - before) / 1048576).toFixed(1)} MiB retained, ${perRow.toFixed(0)} bytes/row`);
    expect(perRow).toBeLessThan(1024);
    expect(src.rows.length).toBe(ROWS);
  }, 60_000);
});
