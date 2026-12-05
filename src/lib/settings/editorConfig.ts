/*
 * Editor behavior driven by the settings. Each group sits in its own compartment so a change
 * reconfigures the live CodeMirror view (no reopening tabs). Fonts and line height are CSS
 * variables read by the editor theme, so they need no compartment.
 */
import { autocompletion } from "@codemirror/autocomplete";
import { indentUnit } from "@codemirror/language";
import { Compartment, EditorState, type Extension, type StateEffect } from "@codemirror/state";
import { EditorView, highlightActiveLine, lineNumbers } from "@codemirror/view";
import type { SettingsValues } from "./schema";

type EditorValues = Pick<SettingsValues, "tabSize" | "insertSpaces" | "wordWrap" | "lineNumbers" | "highlightActiveLine" | "autocomplete">;

export function createEditorSettings() {
  const tabs = new Compartment();
  const wrap = new Compartment();
  const gutter = new Compartment();
  const active = new Compartment();
  const complete = new Compartment();

  const parts = (v: EditorValues) => ({
    tabs: [EditorState.tabSize.of(v.tabSize), indentUnit.of(v.insertSpaces ? " ".repeat(v.tabSize) : "\t")],
    wrap: v.wordWrap ? EditorView.lineWrapping : [],
    gutter: v.lineNumbers ? lineNumbers() : [],
    active: v.highlightActiveLine ? highlightActiveLine() : [],
    complete: autocompletion({ activateOnTyping: v.autocomplete }),
  });

  return {
    /** Initial extensions, one compartment per setting group. */
    extensions(v: EditorValues): Extension[] {
      const p = parts(v);
      return [tabs.of(p.tabs), wrap.of(p.wrap), gutter.of(p.gutter), active.of(p.active), complete.of(p.complete)];
    },
    /** Effects to dispatch on a live view after the settings changed. */
    effects(v: EditorValues): StateEffect<unknown>[] {
      const p = parts(v);
      return [tabs.reconfigure(p.tabs), wrap.reconfigure(p.wrap), gutter.reconfigure(p.gutter), active.reconfigure(p.active), complete.reconfigure(p.complete)];
    },
  };
}
