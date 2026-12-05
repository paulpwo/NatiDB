import { render } from "@testing-library/svelte";
import { tick } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { Cell, Column, Page } from "../api/types";

vi.mock("../api/query", () => ({
  fetchPage: vi.fn(),
  closeQuery: vi.fn(async () => {}),
}));

import { fetchPage } from "../api/query";
import ResultGrid from "./ResultGrid.svelte";
import { ResultSource } from "./resultSource.svelte";

const ROW_HEIGHT = 26;
const cols: Column[] = ["id", "name", "email", "created", "score"].map((name) => ({ name, typeName: "text" }));

function page(from: number, n: number, done = false): Page {
  const rows: Cell[][] = [];
  for (let i = 0; i < n; i++) {
    const id = from + i;
    rows.push([id, `name-${id}`, `user${id}@example.com`, "2026-12-05T01:10:44", id % 7 === 0 ? null : id * 3]);
  }
  return { rows, done, truncated: false };
}

beforeEach(() => {
  vi.mocked(fetchPage).mockReset();
  Object.defineProperty(HTMLElement.prototype, "clientHeight", { configurable: true, get: () => 400 });
  vi.stubGlobal(
    "ResizeObserver",
    class {
      observe() {}
      disconnect() {}
      unobserve() {}
    },
  );
  vi.stubGlobal("requestAnimationFrame", (cb: FrameRequestCallback) => setTimeout(() => cb(0), 0) as unknown as number);
  vi.stubGlobal("cancelAnimationFrame", (id: number) => clearTimeout(id));
});

afterEach(() => vi.unstubAllGlobals());

const settle = () => new Promise<void>((r) => setTimeout(r, 5)).then(tick);

async function scrollToRow(viewport: HTMLElement, row: number) {
  Object.defineProperty(viewport, "scrollTop", { configurable: true, value: row * ROW_HEIGHT });
  viewport.dispatchEvent(new Event("scroll"));
  await settle();
}

const rowEls = (c: HTMLElement) => Array.from(c.querySelectorAll<HTMLElement>('[role="row"][data-r]'));

describe("ResultGrid memory shape (F4, S6)", () => {
  it("keeps the DOM bounded by viewport plus overscan while 150,000 rows load", async () => {
    // Every later page returns instantly, like a fast local cursor.
    let next = 500;
    vi.mocked(fetchPage).mockImplementation(async () => {
      const p = page(next, 500, next + 500 >= 150_000);
      next += 500;
      return p;
    });
    const src = new ResultSource("q", cols, page(0, 500));
    const { container } = render(ResultGrid, { source: src });
    await settle();
    while (!src.done) await src.loadMore();
    await settle();
    expect(src.count).toBe(150_000);
    const rows = rowEls(container);
    // 400px / 26px = 16 visible, plus 10 overscan on each side.
    expect(rows.length).toBeGreaterThan(0);
    expect(rows.length).toBeLessThanOrEqual(Math.ceil(400 / ROW_HEIGHT) + 2 * 10 + 1);
    expect(container.querySelectorAll(".cell").length).toBeLessThan(40 * 6);
  });

  it("recycles row elements while scrolling instead of creating new ones", async () => {
    const src = new ResultSource("q", cols, page(0, 500));
    const { container } = render(ResultGrid, { source: src });
    await settle();
    const viewport = container.querySelector<HTMLElement>(".viewport")!;
    const everSeen = new Set<Element>(rowEls(container));
    for (const row of [100, 200, 300, 400, 150, 0, 480]) {
      await scrollToRow(viewport, row);
      for (const el of rowEls(container)) everSeen.add(el);
    }
    // Seven jumps over 500 rows touched at most one pool of elements (visible + 2 x overscan + 2).
    expect(everSeen.size).toBeLessThanOrEqual(Math.ceil(400 / ROW_HEIGHT) + 2 * 10 + 2);
    // The recycled elements show the new rows.
    await scrollToRow(viewport, 200);
    const at205 = rowEls(container).find((el) => el.dataset.r === "205")!;
    expect(at205.textContent).toContain("name-205");
    expect(at205.textContent).not.toContain("name-480");
  });
});

describe("ResultGrid lazy paging (S6)", () => {
  it("opens with the first page only and fetches one more page at a time near the end", async () => {
    const src = new ResultSource("q", cols, page(0, 500));
    const { container } = render(ResultGrid, { source: src });
    await settle();
    // Opening fetched nothing beyond the page that came with the result.
    expect(fetchPage).toHaveBeenCalledTimes(0);
    expect(src.count).toBe(500);
    const viewport = container.querySelector<HTMLElement>(".viewport")!;
    await scrollToRow(viewport, 300);
    expect(fetchPage).toHaveBeenCalledTimes(0);

    let release!: (p: Page) => void;
    vi.mocked(fetchPage).mockReturnValueOnce(new Promise<Page>((r) => (release = r)));
    await scrollToRow(viewport, 450);
    expect(fetchPage).toHaveBeenCalledTimes(1);
    // More scrolling near the end while the fetch is in flight never starts a second one.
    await scrollToRow(viewport, 455);
    await scrollToRow(viewport, 460);
    expect(fetchPage).toHaveBeenCalledTimes(1);

    release(page(500, 500));
    await settle();
    expect(src.count).toBe(1000);
    expect(fetchPage).toHaveBeenCalledTimes(1);

    vi.mocked(fetchPage).mockResolvedValueOnce(page(1000, 500, true));
    await scrollToRow(viewport, 950);
    expect(fetchPage).toHaveBeenCalledTimes(2);
    await settle();
    expect(src.done).toBe(true);
  });
});
