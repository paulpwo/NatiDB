import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, render } from "@testing-library/svelte";
import { blockInsertion } from "./insert";
import SqlEditor from "../editor/SqlEditor.svelte";

describe("blockInsertion", () => {
  it("adds a blank line before and after when the cursor sits in the middle of text", () => {
    const r = blockInsertion("select 1;\nselect 2;", 9, "-- a\nSELECT 3;");
    expect(r.insert).toBe("\n\n-- a\nSELECT 3;\n");
    expect(r.start).toBe(2);
  });

  it("adds nothing before in an empty script and one newline after", () => {
    const r = blockInsertion("", 0, "SELECT 1;");
    expect(r.insert).toBe("SELECT 1;\n");
    expect(r.start).toBe(0);
  });

  it("reuses blank lines that already exist", () => {
    const doc = "select 1;\n\n\nselect 2;";
    // Caret on the first blank line: one newline completes the blank line before; two follow already.
    const r = blockInsertion(doc, 10, "SELECT 3;");
    expect(r.insert).toBe("\nSELECT 3;");
  });

  it("trims the block's own trailing newlines", () => {
    expect(blockInsertion("", 0, "SELECT 1;\n\n").insert).toBe("SELECT 1;\n");
  });
});

describe("SqlEditor.insertBlockAtCursor", () => {
  afterEach(cleanup);
  const props = (over = {}) => ({
    initial: "select 1;\nselect 2;",
    engine: "mysql" as const,
    schema: null,
    running: false,
    cursor: 9,
    onChange: vi.fn(),
    onCursor: vi.fn(),
    onRunStatement: vi.fn(),
    onRunAll: vi.fn(),
    onCancel: vi.fn(),
    onSave: vi.fn(),
    ...over,
  });

  it("inserts at the cursor as one transaction that a single undo removes", async () => {
    const p = props();
    const { component, container } = render(SqlEditor, p);
    (component as unknown as { insertBlockAtCursor(t: string): void }).insertBlockAtCursor("-- a\nSELECT 3;");
    expect((component as unknown as { scriptText(): string }).scriptText()).toBe("select 1;\n\n-- a\nSELECT 3;\n\nselect 2;");
    const content = container.querySelector(".cm-content")!;
    content.dispatchEvent(new KeyboardEvent("keydown", { key: "z", ctrlKey: true, bubbles: true, cancelable: true }));
    expect((component as unknown as { scriptText(): string }).scriptText()).toBe("select 1;\nselect 2;");
  });

  it("Mod-i asks for the assistant and does not select the parent syntax node", async () => {
    const onAskAi = vi.fn();
    (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {};
    const { container } = render(SqlEditor, props({ onAskAi }));
    const ev = new KeyboardEvent("keydown", { key: "i", ctrlKey: true, bubbles: true, cancelable: true });
    container.querySelector(".cm-content")!.dispatchEvent(ev);
    delete (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__;
    expect(onAskAi).toHaveBeenCalledOnce();
    expect(ev.defaultPrevented).toBe(true);
  });
});
