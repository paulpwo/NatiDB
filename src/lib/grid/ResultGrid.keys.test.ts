import { fireEvent, render } from "@testing-library/svelte";
import { tick } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { Cell, Column } from "../api/types";

vi.mock("../api/query", () => ({ fetchPage: vi.fn(), closeQuery: vi.fn(async () => {}) }));

import ResultGrid from "./ResultGrid.svelte";
import { ResultSource } from "./resultSource.svelte";

const cols: Column[] = [
  { name: "id", typeName: "int" },
  { name: "note", typeName: "text" },
  { name: "extra", typeName: "text" },
];
const rows: Cell[][] = [
  [1, "one", "a"],
  [2, "two", "b"],
  [3, "three", "c"],
];

beforeEach(() => {
  Object.defineProperty(HTMLElement.prototype, "clientHeight", { configurable: true, get: () => 400 });
  vi.stubGlobal("ResizeObserver", class { observe() {} disconnect() {} unobserve() {} });
  vi.stubGlobal("requestAnimationFrame", (cb: FrameRequestCallback) => setTimeout(() => cb(0), 0) as unknown as number);
});
afterEach(() => vi.unstubAllGlobals());

/** Read-only grid: arrow navigation must not depend on editing. */
function setup(props: Record<string, unknown> = {}) {
  const source = new ResultSource("q", cols, { rows: rows.map((r) => [...r]), done: true, truncated: false });
  const view = render(ResultGrid, { source, ...props });
  const viewport = () => view.container.querySelector<HTMLElement>(".viewport")!;
  const selected = () =>
    [...view.container.querySelectorAll<HTMLElement>(".cell.selected")].map(
      (el) => `${el.closest<HTMLElement>("[data-r]")!.dataset.r}:${el.dataset.c}`,
    );
  const click = async (r: number, c: number) => {
    const el = view.container.querySelector<HTMLElement>(`[data-r="${r}"] [data-c="${c}"]`)!;
    await fireEvent.pointerDown(el, { button: 0 });
    await fireEvent.pointerUp(el);
  };
  const press = async (key: string, opts: Record<string, unknown> = {}) => {
    await fireEvent.keyDown(viewport(), { key, ...opts });
    await tick();
  };
  return { selected, click, press, ...view };
}

describe("ResultGrid arrow keys (S11)", () => {
  it("up and down keep the column, like a spreadsheet", async () => {
    const g = setup();
    await tick();
    await g.click(0, 1);
    await g.press("ArrowDown");
    expect(g.selected()).toEqual(["1:1"]);
    await g.press("ArrowDown");
    await g.press("ArrowDown");
    expect(g.selected()).toEqual(["2:1"]);
    await g.press("ArrowUp");
    expect(g.selected()).toEqual(["1:1"]);
  });

  it("left and right move along the row and stop at its ends", async () => {
    const g = setup();
    await tick();
    await g.click(1, 1);
    await g.press("ArrowRight");
    expect(g.selected()).toEqual(["1:2"]);
    await g.press("ArrowRight");
    expect(g.selected()).toEqual(["1:2"]);
    await g.press("ArrowLeft");
    await g.press("ArrowLeft");
    await g.press("ArrowLeft");
    expect(g.selected()).toEqual(["1:0"]);
  });

  it("Shift+arrow grows the selection from the starting cell", async () => {
    const g = setup();
    await tick();
    await g.click(0, 1);
    await g.press("ArrowDown", { shiftKey: true });
    expect(g.selected()).toEqual(["0:1", "1:1"]);
    await g.press("ArrowDown");
    expect(g.selected()).toEqual(["1:1"]);
  });

  it("a new result starts with its whole first row selected, and up/down move the whole row", async () => {
    const g = setup();
    await tick();
    expect(g.selected()).toEqual(["0:0", "0:1", "0:2"]);
    await g.press("ArrowDown");
    expect(g.selected()).toEqual(["1:0", "1:1", "1:2"]);
    await g.press("ArrowUp");
    expect(g.selected()).toEqual(["0:0", "0:1", "0:2"]);
  });

  it("a row picked from its number keeps moving as a whole row", async () => {
    const g = setup();
    await tick();
    await g.click(1, -1);
    await g.press("ArrowDown");
    expect(g.selected()).toEqual(["2:0", "2:1", "2:2"]);
  });

  it("clicking a cell switches to moving that single cell", async () => {
    const g = setup();
    await tick();
    await g.click(0, 2);
    await g.press("ArrowDown");
    expect(g.selected()).toEqual(["1:2"]);
  });

  it("autofocus takes the keyboard without a click", async () => {
    const g = setup({ autofocus: true });
    await tick();
    const vp = g.container.querySelector<HTMLElement>(".viewport")!;
    expect(document.activeElement).toBe(vp);
    await fireEvent.keyDown(document.activeElement!, { key: "ArrowDown" });
    await tick();
    expect(g.selected()).toEqual(["1:0", "1:1", "1:2"]);
  });

  it("autofocus does not take focus from a text field or an open dialog", async () => {
    const field = document.createElement("input");
    document.body.appendChild(field);
    field.focus();
    setup({ autofocus: true });
    await tick();
    expect(document.activeElement).toBe(field);
    field.remove();

    const dialog = document.createElement("div");
    dialog.setAttribute("role", "dialog");
    const button = document.createElement("button");
    dialog.appendChild(button);
    document.body.appendChild(dialog);
    button.focus();
    setup({ autofocus: true });
    await tick();
    expect(document.activeElement).toBe(button);
    dialog.remove();
  });

  it("without autofocus the focus stays where it was", async () => {
    const g = setup();
    await tick();
    expect(document.activeElement).not.toBe(g.container.querySelector(".viewport"));
  });
});
