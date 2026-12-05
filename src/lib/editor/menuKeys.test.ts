/*
 * In the desktop shell the native menu owns shortcuts like Cmd+W, and the editor owns Run/Save.
 * Regression: the editor used to swallow every menu key (preventDefault), so WebKit never handed
 * Cmd+Enter to the menu and nothing ran.
 */
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { render, cleanup } from "@testing-library/svelte";
import { tick } from "svelte";
import SqlEditor from "./SqlEditor.svelte";

// jsdom reports a non-Mac platform, so CodeMirror's "Mod" is Ctrl here (Cmd on macOS).

function press(el: Element, init: KeyboardEventInit) {
  const e = new KeyboardEvent("keydown", { bubbles: true, cancelable: true, ...init });
  el.dispatchEvent(e);
  return e;
}

describe("editor shortcuts in the desktop shell", () => {
  beforeEach(() => {
    (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {};
  });
  afterEach(() => {
    cleanup();
    delete (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__;
  });

  async function mount() {
    const props = {
      initial: "select 1",
      engine: "mysql" as const,
      schema: null,
      running: false,
      onChange: vi.fn(),
      onCursor: vi.fn(),
      onRunStatement: vi.fn(),
      onRunAll: vi.fn(),
      onCancel: vi.fn(),
      onSave: vi.fn(),
    };
    const { container } = render(SqlEditor, { props });
    await tick();
    const content = container.querySelector(".cm-content");
    if (!content) throw new Error("editor did not mount");
    return { props, content };
  }

  it("Cmd+Enter runs the statement once", async () => {
    const { props, content } = await mount();
    press(content, { key: "Enter", ctrlKey: true });
    expect(props.onRunStatement).toHaveBeenCalledTimes(1);
    expect(props.onRunStatement).toHaveBeenCalledWith("select 1");
  });

  it("Cmd+Shift+Enter runs the script and Cmd+S saves", async () => {
    const { props, content } = await mount();
    press(content, { key: "Enter", ctrlKey: true, shiftKey: true });
    press(content, { key: "s", ctrlKey: true });
    expect(props.onRunAll).toHaveBeenCalledTimes(1);
    expect(props.onSave).toHaveBeenCalledTimes(1);
  });

  it("leaves menu-only shortcuts un-prevented so the native menu receives them", async () => {
    const { content } = await mount();
    for (const key of ["w", "t", "k", "b", "o", ","]) {
      expect(press(content, { key, ctrlKey: true }).defaultPrevented, key).toBe(false);
    }
  });
});
