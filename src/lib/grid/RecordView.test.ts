import { fireEvent, render } from "@testing-library/svelte";
import { tick } from "svelte";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { Cell, Column } from "../api/types";
import { PendingEdits } from "../workspace/edits";

vi.mock("../api/query", () => ({ fetchPage: vi.fn(), closeQuery: vi.fn(async () => {}) }));

import RecordView from "./RecordView.svelte";
import { ResultSource } from "./resultSource.svelte";

const cols: Column[] = [
  { name: "id", typeName: "int" },
  { name: "note", typeName: "text" },
  { name: "blob", typeName: "bytea" },
];
const rows: Cell[][] = [
  [1, "one", "\\xdead"],
  [2, null, "\\xbeef"],
  [3, "line1\nline2", "\\x00"],
];

function setup(editable = true, row = 0) {
  const source = new ResultSource("q", cols, { rows: rows.map((r) => [...r]), done: true, truncated: false });
  const pending = new PendingEdits(cols, [0]);
  const onSave = vi.fn();
  const onBlocked = vi.fn();
  const view = render(RecordView, {
    source,
    row,
    engine: "postgres",
    onBlocked,
    editing: editable ? { pending, onSave } : null,
  });
  const field = (name: string) => view.container.querySelector<HTMLInputElement | HTMLTextAreaElement>(`[data-field="${name}"]`)!;
  const pos = () => view.container.querySelector(".position")!.textContent;
  return { source, pending, onSave, onBlocked, field, pos, ...view };
}

beforeEach(() => vi.unstubAllGlobals());

describe("RecordView (S3)", () => {
  it("shows the current row as a form with name, type and value, and a position label", async () => {
    const g = setup();
    await tick();
    expect(g.container.textContent).toContain("note");
    expect(g.container.textContent).toContain("text");
    expect(g.field("id").value).toBe("1");
    expect(g.field("note").value).toBe("one");
    expect(g.pos()).toBe("Row 1 of 3");
  });

  it("navigates with the buttons and the keyboard when no field is focused", async () => {
    const g = setup();
    await tick();
    await fireEvent.click(g.getByRole("button", { name: "Next row" }));
    expect(g.pos()).toBe("Row 2 of 3");
    expect(g.field("note").value).toBe("");
    expect(g.field("note").placeholder).toBe("NULL");
    const root = g.container.querySelector<HTMLElement>(".record")!;
    await fireEvent.keyDown(root, { key: "ArrowDown" });
    expect(g.pos()).toBe("Row 3 of 3");
    expect((g.getByRole("button", { name: "Next row" }) as HTMLButtonElement).disabled).toBe(true);
    await fireEvent.keyDown(root, { key: "PageUp" });
    expect(g.pos()).toBe("Row 2 of 3");
    // Arrow keys inside a field belong to the field.
    await fireEvent.keyDown(g.field("note"), { key: "ArrowUp" });
    expect(g.pos()).toBe("Row 2 of 3");
    await fireEvent.keyDown(root, { key: "ArrowUp" });
    await fireEvent.keyDown(root, { key: "ArrowUp" });
    expect(g.pos()).toBe("Row 1 of 3");
    expect((g.getByRole("button", { name: "Previous row" }) as HTMLButtonElement).disabled).toBe(true);
  });

  it("left and right arrows go to the previous and next record (S11)", async () => {
    const g = setup();
    await tick();
    const root = g.container.querySelector<HTMLElement>(".record")!;
    await fireEvent.keyDown(root, { key: "ArrowRight" });
    expect(g.pos()).toBe("Row 2 of 3");
    await fireEvent.keyDown(root, { key: "ArrowRight" });
    expect(g.pos()).toBe("Row 3 of 3");
    await fireEvent.keyDown(root, { key: "ArrowRight" });
    expect(g.pos()).toBe("Row 3 of 3");
    await fireEvent.keyDown(root, { key: "ArrowLeft" });
    expect(g.pos()).toBe("Row 2 of 3");
    // Inside a field the arrows move the text cursor, not the record.
    await fireEvent.keyDown(g.field("id"), { key: "ArrowLeft" });
    expect(g.pos()).toBe("Row 2 of 3");
  });

  it("takes the keyboard focus when it opens, so the arrows work at once", async () => {
    const g = setup();
    await tick();
    expect(document.activeElement).toBe(g.container.querySelector(".record"));
  });

  it("uses a textarea for multi-line text", async () => {
    const g = setup(true, 2);
    await tick();
    expect(g.field("note").tagName).toBe("TEXTAREA");
    expect(g.field("note").value).toBe("line1\nline2");
    expect(g.field("id").tagName).toBe("INPUT");
  });

  it("commits an edit through PendingEdits and styles the field as changed", async () => {
    const g = setup();
    await tick();
    await fireEvent.input(g.field("note"), { target: { value: "ONE" } });
    await fireEvent.change(g.field("note"));
    await tick();
    expect(g.pending.count).toBe(1);
    expect(g.pending.build().updates[0]).toEqual({
      key: [{ column: "id", value: 1 }],
      set: [{ column: "note", value: "ONE" }],
    });
    expect(g.field("note").closest(".field")!.classList.contains("changed")).toBe(true);
    expect(g.field("id").closest(".field")!.classList.contains("changed")).toBe(false);
    // The loaded row stays untouched.
    expect(g.source.rows[0][1]).toBe("one");
  });

  it("the NULL toggle sets and clears NULL", async () => {
    const g = setup();
    await tick();
    await fireEvent.click(g.getByRole("button", { name: "Set note to NULL" }));
    await tick();
    expect(g.pending.build().updates[0].set).toEqual([{ column: "note", value: null }]);
    expect(g.field("note").placeholder).toBe("NULL");
    await fireEvent.click(g.getByRole("button", { name: "Set note to NULL" }));
    await tick();
    expect(g.pending.build().updates[0].set).toEqual([{ column: "note", value: "" }]);
  });

  it("binary values are read-only and report the reason", async () => {
    const g = setup();
    await tick();
    expect(g.field("blob").readOnly).toBe(true);
    await fireEvent.focus(g.field("blob"));
    await fireEvent.dblClick(g.field("blob"));
    expect(g.onBlocked).toHaveBeenCalledWith(expect.stringContaining("Binary"));
  });

  it("without editing the fields are read-only and nothing is written", async () => {
    const g = setup(false);
    await tick();
    expect(g.field("note").readOnly).toBe(true);
    expect(g.field("note").value).toBe("one");
    expect(g.container.querySelector("button[aria-label^='Set ']")).toBeNull();
    expect(g.pending.count).toBe(0);
  });

  it("an empty result shows a message instead of fields", async () => {
    const source = new ResultSource("q", cols, { rows: [], done: true, truncated: false });
    const view = render(RecordView, { source, row: 0 });
    await tick();
    expect(view.container.textContent).toContain("No rows");
    expect(view.container.querySelector("[data-field]")).toBeNull();
  });
});

describe("RecordView with a per-column mask (script results)", () => {
  it("a column that is not a plain table column is read-only: nothing is written and no NULL toggle", async () => {
    const source = new ResultSource("q", cols, { rows: rows.map((r) => [...r]), done: true, truncated: false });
    const pending = new PendingEdits(cols, [0], [true, false, false]);
    const view = render(RecordView, { source, row: 0, engine: "postgres", editing: { pending, onSave: vi.fn() } });
    await tick();
    const field = (n: string) => view.container.querySelector<HTMLInputElement>(`[data-field="${n}"]`)!;
    expect(field("note").readOnly).toBe(true);
    expect(field("id").readOnly).toBe(false);
    await fireEvent.input(field("note"), { target: { value: "hacked" } });
    await fireEvent.change(field("note"), { target: { value: "hacked" } });
    await tick();
    expect(pending.count).toBe(0);
    expect(view.container.querySelector("button[aria-label='Set note to NULL']")).toBeNull();
  });
});
