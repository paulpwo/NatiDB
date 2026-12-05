import { fireEvent, render, screen } from "@testing-library/svelte";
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
  { name: "created", typeName: "timestamp" },
];
const rows: Cell[][] = [
  [1, "one", "2026-12-05T01:10:44"],
  [2, "two", "2026-12-06T02:20:55"],
  [3, "x".repeat(65536), null],
];

beforeEach(() => {
  Object.defineProperty(HTMLElement.prototype, "clientHeight", { configurable: true, get: () => 400 });
  vi.stubGlobal("ResizeObserver", class { observe() {} disconnect() {} unobserve() {} });
  vi.stubGlobal("requestAnimationFrame", (cb: FrameRequestCallback) => setTimeout(() => cb(0), 0) as unknown as number);
});
afterEach(() => vi.unstubAllGlobals());

function setup(editable = true) {
  const source = new ResultSource("q", cols, { rows: rows.map((r) => [...r]), done: true, truncated: false });
  const pending = new PendingEdits(cols, [0]);
  const onSave = vi.fn();
  const view = render(ResultGrid, { source, editing: editable ? { pending, onSave } : null });
  const viewport = view.container.querySelector<HTMLElement>(".viewport")!;
  const cell = (r: number, c: number) =>
    view.container.querySelector<HTMLElement>(`[data-r="${r}"] [data-c="${c}"]`)!;
  const row = (r: number) => view.container.querySelector<HTMLElement>(`[data-r="${r}"]`)!;
  const editor = () => view.container.querySelector<HTMLInputElement>("input.editor");
  return { source, pending, onSave, viewport, cell, row, editor, ...view };
}

describe("ResultGrid inline editing (S11)", () => {
  it("double-click enters edit mode with the raw value; read-only grids ignore it", async () => {
    const g = setup();
    await tick();
    expect(g.editor()).toBeNull();
    await fireEvent.dblClick(g.cell(0, 1));
    expect(g.editor()).not.toBeNull();
    expect(g.editor()!.value).toBe("one");
    // The display drops the ISO T, the editor keeps the stored text.
    expect(g.cell(0, 2).textContent).toBe("2026-12-05 01:10:44");
    await fireEvent.keyDown(g.editor()!, { key: "Escape" });
    await fireEvent.dblClick(g.cell(0, 2));
    expect(g.editor()!.value).toBe("2026-12-05T01:10:44");
    g.unmount();

    const ro = setup(false);
    await tick();
    await fireEvent.dblClick(ro.cell(0, 1));
    expect(ro.editor()).toBeNull();
  });

  it("Enter commits the new value, highlights the cell and records the change", async () => {
    const g = setup();
    await tick();
    await fireEvent.dblClick(g.cell(1, 1));
    await fireEvent.input(g.editor()!, { target: { value: "TWO" } });
    await fireEvent.keyDown(g.editor()!, { key: "Enter" });
    await tick();
    expect(g.editor()).toBeNull();
    expect(g.cell(1, 1).textContent).toBe("TWO");
    expect(g.cell(1, 1).classList.contains("changed")).toBe(true);
    expect(g.cell(1, 0).classList.contains("changed")).toBe(false);
    expect(g.pending.count).toBe(1);
    expect(g.pending.build().updates[0]).toEqual({
      key: [{ column: "id", value: 2 }],
      set: [{ column: "note", value: "TWO" }],
    });
    // The loaded row itself is untouched (copy and export keep the raw value).
    expect(g.source.rows[1][1]).toBe("two");
  });

  it("Escape discards the draft", async () => {
    const g = setup();
    await tick();
    await fireEvent.dblClick(g.cell(0, 1));
    await fireEvent.input(g.editor()!, { target: { value: "nope" } });
    await fireEvent.keyDown(g.editor()!, { key: "Escape" });
    await tick();
    expect(g.editor()).toBeNull();
    expect(g.pending.count).toBe(0);
    expect(g.cell(0, 1).textContent).toBe("one");
  });

  it("the NULL button and Ctrl+Shift+N set the cell to NULL", async () => {
    const g = setup();
    await tick();
    await fireEvent.dblClick(g.cell(0, 1));
    await fireEvent.click(screen.getByRole("button", { name: "Set NULL" }));
    await fireEvent.keyDown(g.editor()!, { key: "Enter" });
    await tick();
    expect(g.cell(0, 1).textContent).toBe("NULL");
    expect(g.pending.build().updates[0].set).toEqual([{ column: "note", value: null }]);

    await fireEvent.dblClick(g.cell(1, 1));
    await fireEvent.keyDown(g.editor()!, { key: "N", ctrlKey: true, shiftKey: true });
    await fireEvent.keyDown(g.editor()!, { key: "Enter" });
    await tick();
    expect(g.pending.build().updates[1].set).toEqual([{ column: "note", value: null }]);
  });

  it("Enter on a selected cell starts editing", async () => {
    const g = setup();
    await tick();
    await fireEvent.pointerDown(g.cell(1, 1), { button: 0 });
    await fireEvent.pointerUp(g.cell(1, 1));
    await fireEvent.keyDown(g.viewport, { key: "Enter" });
    expect(g.editor()?.value).toBe("two");
  });

  it("Delete marks the selected rows and Delete again unmarks them", async () => {
    const g = setup();
    await tick();
    await fireEvent.pointerDown(g.cell(0, -1), { button: 0 });
    await fireEvent.pointerUp(g.cell(0, -1));
    await fireEvent.keyDown(g.viewport, { key: "Delete" });
    await tick();
    expect(g.row(0).classList.contains("deleted")).toBe(true);
    expect(g.row(1).classList.contains("deleted")).toBe(false);
    expect(g.pending.build().deletes).toEqual([{ key: [{ column: "id", value: 1 }] }]);
    await fireEvent.keyDown(g.viewport, { key: "Delete" });
    await tick();
    expect(g.row(0).classList.contains("deleted")).toBe(false);
    expect(g.pending.count).toBe(0);
  });

  it("Cmd/Ctrl+S asks to save", async () => {
    const g = setup();
    await tick();
    await fireEvent.keyDown(g.viewport, { key: "s", metaKey: true });
    await fireEvent.keyDown(g.viewport, { key: "s", ctrlKey: true });
    expect(g.onSave).toHaveBeenCalledTimes(2);
  });

  it("refuses to edit a value the backend cut at 64 KiB", async () => {
    const g = setup();
    await tick();
    await fireEvent.dblClick(g.cell(2, 1));
    expect(g.editor()).toBeNull();
  });

  it("refuses a cut value measured in UTF-8 bytes, not UTF-16 length (JD-S1)", async () => {
    // 21845 CJK characters are 65535 bytes: what a 64 KiB cut leaves, but only 21845 UTF-16 units.
    const cut = "日".repeat(21845);
    const onBlocked = vi.fn();
    const source = new ResultSource("q", cols, { rows: [[1, cut, null]], done: true, truncated: true });
    const view = render(ResultGrid, { source, editing: { pending: new PendingEdits(cols, [0]), onSave: vi.fn() }, onBlocked });
    await tick();
    await fireEvent.dblClick(view.container.querySelector<HTMLElement>('[data-r="0"] [data-c="1"]')!);
    expect(view.container.querySelector("input.editor")).toBeNull();
    expect(onBlocked).toHaveBeenCalledWith(expect.stringContaining("64 KiB"));
  });

  it("refuses long cells when the page reported a cut, but short cells stay editable (JD-S1)", async () => {
    const long = "é".repeat(5000); // 10000 bytes
    const source = new ResultSource("q", cols, { rows: [[1, long, null], [2, "short", null]], done: true, truncated: true });
    const onBlocked = vi.fn();
    const view = render(ResultGrid, { source, editing: { pending: new PendingEdits(cols, [0]), onSave: vi.fn() }, onBlocked });
    await tick();
    const cell = (r: number, c: number) => view.container.querySelector<HTMLElement>(`[data-r="${r}"] [data-c="${c}"]`)!;
    await fireEvent.dblClick(cell(0, 1));
    expect(view.container.querySelector("input.editor")).toBeNull();
    expect(onBlocked).toHaveBeenCalledTimes(1);
    await fireEvent.dblClick(cell(1, 1));
    expect(view.container.querySelector<HTMLInputElement>("input.editor")?.value).toBe("short");
  });

  it("binary cells are not editable and say why (JD-S7)", async () => {
    const bcols: Column[] = [
      { name: "id", typeName: "int" },
      { name: "data", typeName: "bytea" },
    ];
    const onBlocked = vi.fn();
    const source = new ResultSource("q", bcols, { rows: [[1, "0xdeadbeef"]], done: true, truncated: false });
    const pending = new PendingEdits(bcols, [0]);
    const view = render(ResultGrid, { source, editing: { pending, onSave: vi.fn() }, onBlocked });
    await tick();
    await fireEvent.dblClick(view.container.querySelector<HTMLElement>('[data-r="0"] [data-c="1"]')!);
    expect(view.container.querySelector("input.editor")).toBeNull();
    expect(onBlocked).toHaveBeenCalledWith(expect.stringMatching(/[Bb]inary/));
    expect(pending.count).toBe(0);
    pending.addRow();
    await tick();
    const inputs = view.container.querySelectorAll<HTMLInputElement>(".newrows input");
    expect(inputs[1].disabled).toBe(true);
    expect(inputs[0].disabled).toBe(false);
  });

  it("renders new rows as inputs; empty ones stay out of the insert", async () => {
    const g = setup();
    await tick();
    g.pending.addRow();
    await tick();
    const inputs = g.container.querySelectorAll<HTMLInputElement>(".newrows input");
    expect(inputs).toHaveLength(3);
    await fireEvent.input(inputs[1], { target: { value: "fresh" } });
    expect(g.pending.build().inserts).toEqual([{ values: [{ column: "note", value: "fresh" }] }]);
    await fireEvent.click(screen.getByRole("button", { name: "Remove new row" }));
    await tick();
    expect(g.pending.newRows).toHaveLength(0);
    expect(g.container.querySelectorAll(".newrows input")).toHaveLength(0);
  });
});
