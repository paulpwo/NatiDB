import { indentUnit } from "@codemirror/language";
import { EditorState } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import { render } from "@testing-library/svelte";
import { tick } from "svelte";
import { afterEach, describe, expect, it } from "vitest";
import SqlEditor from "../editor/SqlEditor.svelte";
import { createEditorSettings } from "./editorConfig";
import { DEFAULTS } from "./schema";
import { settings } from "./settings.svelte";

afterEach(() => {
  settings.reset();
  localStorage.clear();
});

describe("editor compartments", () => {
  it("reconfigures a live view without recreating it", () => {
    const cfg = createEditorSettings();
    const view = new EditorView({
      state: EditorState.create({ doc: "select 1", extensions: cfg.extensions(DEFAULTS) }),
      parent: document.body,
    });
    expect(view.state.tabSize).toBe(4);
    expect(view.state.facet(indentUnit)).toBe("    ");
    expect(view.dom.querySelector(".cm-lineNumbers")).not.toBeNull();

    view.dispatch({ effects: cfg.effects({ ...DEFAULTS, tabSize: 8, insertSpaces: false, lineNumbers: false, wordWrap: true }) });
    expect(view.state.tabSize).toBe(8);
    expect(view.state.facet(indentUnit)).toBe("\t");
    expect(view.dom.querySelector(".cm-lineNumbers")).toBeNull();
    expect(view.contentDOM.classList.contains("cm-lineWrapping")).toBe(true);
    view.destroy();
  });
});

describe("SqlEditor follows the settings store", () => {
  const props = {
    initial: "select 1",
    engine: null,
    schema: null,
    running: false,
    onChange() {},
    onCursor() {},
    onRunStatement() {},
    onRunAll() {},
    onCancel() {},
    onSave() {},
  };

  it("toggles line numbers, wrapping and the active line live", async () => {
    const { container } = render(SqlEditor, props);
    expect(container.querySelector(".cm-lineNumbers")).not.toBeNull();
    expect(container.querySelector(".cm-activeLine")).not.toBeNull();
    expect(container.querySelector(".cm-lineWrapping")).toBeNull();

    settings.set("lineNumbers", false);
    settings.set("wordWrap", true);
    settings.set("highlightActiveLine", false);
    await tick();
    expect(container.querySelector(".cm-lineNumbers")).toBeNull();
    expect(container.querySelector(".cm-lineWrapping")).not.toBeNull();
    expect(container.querySelector(".cm-activeLine")).toBeNull();
  });
});
