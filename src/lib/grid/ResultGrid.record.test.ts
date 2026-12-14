import { fireEvent, render } from "@testing-library/svelte";
import { tick } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { Cell, Column } from "../api/types";
import { PendingEdits } from "../workspace/edits";

vi.mock("../api/query", () => ({ fetchPage: vi.fn(), closeQuery: vi.fn(async () => {}) }));

import ResultGrid from "./ResultGrid.svelte";
import { ResultSource } from "./resultSource.svelte";

const cols: Column[] = [
  { name: "id", typeName: "int" },
  { name: "note", typeName: "text" },
];
const rows: Cell[][] = [
  [1, "one"],
  [2, "two"],
  [3, "three"],
];

beforeEach(() => {
  Object.defineProperty(HTMLElement.prototype, "clientHeight", { configurable: true, get: () => 400 });
  vi.stubGlobal("ResizeObserver", class { observe() {} disconnect() {} unobserve() {} });
  vi.stubGlobal("requestAnimationFrame", (cb: FrameRequestCallback) => setTimeout(() => cb(0), 0) as unknown as number);
});
afterEach(() => vi.unstubAllGlobals());

function setup(props: Record<string, unknown> = {}) {
  const source = new ResultSource("q", cols, { rows: rows.map((r) => [...r]), done: true, truncated: false });
  const pending = new PendingEdits(cols, [0]);
  const view = render(ResultGrid, { source, editing: { pending, onSave: vi.fn() }, ...props });
  const viewport = () => view.container.querySelector<HTMLElement>(".viewport")!;
  const record = () => view.container.querySelector<HTMLElement>(".record");
  return { source, pending, viewport, record, ...view };
}

describe("ResultGrid record mode (S3)", () => {
  it("keeps showing the grid when recordMode is off", async () => {
    const g = setup();
    await tick();
    expect(g.record()).toBeNull();
    expect(g.viewport().hidden).toBe(false);
    expect(g.container.querySelector('[data-r="1"]')).not.toBeNull();
  });

  it("renders the record view instead of the grid when recordMode is on", async () => {
    const g = setup({ recordMode: true });
    await tick();
    expect(g.record()).not.toBeNull();
    expect(g.viewport().hidden).toBe(true);
    expect(g.container.querySelector(".position")!.textContent).toBe("Row 1 of 3");
  });

  it("opens on the selected row of the grid", async () => {
    const g = setup();
    await tick();
    const num = g.container.querySelector<HTMLElement>('[data-r="1"] [data-c="-1"]')!;
    await fireEvent.pointerDown(num, { button: 0 });
    await fireEvent.pointerUp(num);
    await g.rerender({ recordMode: true });
    await tick();
    expect(g.container.querySelector(".position")!.textContent).toBe("Row 2 of 3");
  });

  it("edits made in the record view reach the same PendingEdits", async () => {
    const g = setup({ recordMode: true });
    await tick();
    const note = g.container.querySelector<HTMLInputElement>('[data-field="note"]')!;
    await fireEvent.input(note, { target: { value: "ONE" } });
    await fireEvent.change(note);
    expect(g.pending.count).toBe(1);
  });
});
