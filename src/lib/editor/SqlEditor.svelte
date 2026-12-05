<script lang="ts">
  /*
   * CodeMirror 6 editor for one script. The workspace store owns the text; this component reports
   * changes, caret/scroll and run requests, and never re-reads the text from props after mount.
   */
  import { closeBrackets, closeBracketsKeymap, completionKeymap } from "@codemirror/autocomplete";
  import { defaultKeymap, history, historyKeymap, indentWithTab } from "@codemirror/commands";
  import { bracketMatching, indentOnInput, LanguageSupport } from "@codemirror/language";
  import { highlightSelectionMatches, searchKeymap } from "@codemirror/search";
  import { Compartment, EditorState, Prec } from "@codemirror/state";
  import { drawSelection, EditorView, keymap } from "@codemirror/view";
  import { onMount } from "svelte";
  import { blockInsertion } from "../ai/insert";
  import type { Engine } from "../api/types";
  import { createEditorSettings } from "../settings/editorConfig";
  import { settings } from "../settings/settings.svelte";
  import { codeSchemeStyle } from "./codeSchemes";
  import { dialectFor } from "./dialects";
  import { semanticHighlighting } from "./semantic";
  import { sqlCompletionSource } from "./sqlCompletion";
  import { editorHighlighting, editorTheme } from "./theme";
  import { executableText, optionsFor, statementAt } from "./splitter";

  interface Props {
    initial: string;
    engine: Engine | null;
    /** Table name (also "schema.table") to columns, for autocomplete; null until loaded. */
    schema: Record<string, string[]> | null;
    running: boolean;
    cursor?: number;
    scrollTop?: number;
    onChange: (text: string) => void;
    onCursor: (cursor: number, scrollTop: number) => void;
    onRunStatement: (sql: string) => void;
    onRunAll: (sql: string) => void;
    onCancel: () => void;
    onSave: () => void;
    /** Cmd/Ctrl+I: open the Ask AI panel. */
    onAskAi?: () => void;
  }

  let {
    initial,
    engine,
    schema,
    running,
    cursor,
    scrollTop,
    onChange,
    onCursor,
    onRunStatement,
    onRunAll,
    onCancel,
    onSave,
    onAskAi,
  }: Props = $props();

  let host: HTMLDivElement;
  let view: EditorView | undefined;
  const language = new Compartment();
  const semantic = new Compartment();
  // Tab size, wrapping, line numbers, active line and autocomplete follow the settings live.
  const behavior = createEditorSettings();

  // SQL highlighting plus one completion source: keywords, tables after FROM/JOIN, columns of the
  // tables the statement uses, and table./alias. paths.
  const languageExtension = () => {
    const dialect = dialectFor(engine);
    return new LanguageSupport(
      dialect.language,
      dialect.language.data.of({ autocomplete: sqlCompletionSource(dialect, schema, optionsFor(engine)) }),
    );
  };

  /** Selected text when there is a selection, else the statement under the caret. */
  function currentStatement(v: EditorView): string {
    const sel = v.state.selection.main;
    if (!sel.empty) return v.state.sliceDoc(sel.from, sel.to);
    const found = statementAt(v.state.doc.toString(), sel.head, optionsFor(engine));
    return found ? executableText(found) : "";
  }

  export function focus() {
    view?.focus();
  }

  /** Text the Run button executes: the selection or the statement under the caret. */
  export function currentStatementText(): string {
    return view ? currentStatement(view) : "";
  }

  export function scriptText(): string {
    return view?.state.doc.toString() ?? "";
  }

  /**
   * Inserts an assistant block at the caret as one transaction (one undo), on its own lines, nothing selected,
   * scrolled into view. It never runs anything.
   */
  export function insertBlockAtCursor(text: string) {
    if (!view) return;
    const pos = view.state.selection.main.head;
    const { insert, start } = blockInsertion(view.state.doc.toString(), pos, text);
    const at = pos + start;
    view.dispatch({
      changes: { from: pos, insert },
      selection: { anchor: at },
      effects: EditorView.scrollIntoView(at, { y: "start", yMargin: 24 }),
      userEvent: "input.paste",
    });
    view.focus();
  }

  onMount(() => {
    const startPos = Math.min(cursor ?? 0, initial.length);
    let scrollFrame = 0;

    view = new EditorView({
      parent: host,
      state: EditorState.create({
        doc: initial,
        selection: { anchor: startPos },
        extensions: [
          // Run/Save keys are handled here; CodeMirror then prevents the event's default, so WebKit does not
          // also forward it to the native menu (one run). Keys the editor does not bind (Cmd+W, Cmd+T, Cmd+K, ...)
          // stay un-prevented and reach the menu. Swallowing them here (returning true) would preventDefault and
          // block the menu too, which made Cmd+Enter do nothing in the desktop app.
          Prec.highest(
            keymap.of([
              { key: "Mod-Enter", preventDefault: true, run: (v) => (onRunStatement(currentStatement(v)), true) },
              {
                key: "Mod-Shift-Enter",
                preventDefault: true,
                run: (v) => (onRunAll(v.state.doc.toString()), true),
              },
              { key: "Mod-s", preventDefault: true, run: () => (onSave(), true) },
              // Beats the default Mod-i (select parent syntax node); handled keys are prevented, so the menu does not fire twice.
              { key: "Mod-i", run: () => (onAskAi ? (onAskAi(), true) : false) },
              { key: "Escape", run: () => (running ? (onCancel(), true) : false) },
            ]),
          ),
          ...behavior.extensions(settings.values),
          history(),
          drawSelection(),
          indentOnInput(),
          bracketMatching(),
          closeBrackets(),
          highlightSelectionMatches(),
          keymap.of([
            ...closeBracketsKeymap,
            ...searchKeymap,
            ...historyKeymap,
            ...completionKeymap,
            indentWithTab,
            ...defaultKeymap,
          ]),
          language.of(languageExtension()),
          semantic.of(semanticHighlighting(schema)),
          editorTheme,
          editorHighlighting,
          EditorView.updateListener.of((u) => {
            if (u.docChanged) onChange(u.state.doc.toString());
            if (u.selectionSet || u.docChanged) {
              onCursor(u.state.selection.main.head, u.view.scrollDOM.scrollTop);
            }
          }),
        ],
      }),
    });

    view.scrollDOM.addEventListener(
      "scroll",
      () => {
        cancelAnimationFrame(scrollFrame);
        scrollFrame = requestAnimationFrame(() => {
          if (view) onCursor(view.state.selection.main.head, view.scrollDOM.scrollTop);
        });
      },
      { passive: true },
    );
    if (scrollTop) {
      requestAnimationFrame(() => {
        if (view) view.scrollDOM.scrollTop = scrollTop;
      });
    }

    return () => {
      cancelAnimationFrame(scrollFrame);
      view?.destroy();
      view = undefined;
    };
  });

  // Reconfigure the language when the engine changes or the schema arrives or is refreshed.
  $effect(() => {
    void engine;
    void schema;
    view?.dispatch({
      effects: [language.reconfigure(languageExtension()), semantic.reconfigure(semanticHighlighting(schema))],
    });
  });
  // Apply setting changes to the open editor without recreating it.
  $effect(() => {
    const effects = behavior.effects(settings.values);
    view?.dispatch({ effects });
  });
</script>

<!-- The code scheme variables live on this element only, so the rest of the app keeps its theme. -->
<div class="sql-editor" bind:this={host} style={codeSchemeStyle(settings.values.codeScheme)}></div>

<style>
  .sql-editor {
    height: 100%;
    min-height: 0;
    overflow: hidden;
  }
  .sql-editor :global(.cm-editor) {
    height: 100%;
  }
</style>
