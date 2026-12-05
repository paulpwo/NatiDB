/* CodeMirror theme built only from the CSS custom properties of the active theme. */
import { HighlightStyle, syntaxHighlighting } from "@codemirror/language";
import { EditorView } from "@codemirror/view";
import { tags as t } from "@lezer/highlight";

export const editorTheme = EditorView.theme({
  "&": {
    height: "100%",
    color: "var(--code-fg, var(--fg))",
    backgroundColor: "var(--code-bg, var(--bg))",
    fontSize: "var(--fs-editor, 13.5px)",
  },
  ".cm-scroller": { fontFamily: "var(--font-mono)", lineHeight: "var(--editor-line-height, 1.6)", overflow: "auto" },
  ".cm-content": { caretColor: "var(--code-fg, var(--accent))", padding: "8px 0" },
  ".cm-cursor, .cm-dropCursor": { borderLeftColor: "var(--accent)", borderLeftWidth: "2px" },
  "&.cm-focused": { outline: "none" },
  "&.cm-focused .cm-selectionBackground, .cm-selectionBackground, .cm-content ::selection": {
    backgroundColor: "var(--code-selection, var(--selection))",
  },
  ".cm-activeLine": { backgroundColor: "color-mix(in srgb, var(--code-fg, var(--fg)) 6%, transparent)" },
  ".cm-gutters": {
    backgroundColor: "var(--code-bg, var(--bg))",
    color: "var(--code-gutter, var(--fg-muted))",
    border: "none",
    paddingRight: "4px",
  },
  ".cm-activeLineGutter": { backgroundColor: "transparent", color: "var(--code-fg, var(--fg))" },
  ".cm-sql-schema": { color: "var(--syn-schema)" },
  ".cm-sql-table": { color: "var(--syn-table)" },
  ".cm-sql-alias": { color: "var(--syn-alias)", fontStyle: "italic" },
  ".cm-sql-column": { color: "var(--syn-column)" },
  ".cm-sql-colalias": { color: "var(--syn-column)", fontStyle: "italic" },
  ".cm-matchingBracket": {
    backgroundColor: "color-mix(in srgb, var(--accent) 28%, transparent)",
    outline: "1px solid color-mix(in srgb, var(--accent) 55%, transparent)",
  },
  ".cm-tooltip": {
    backgroundColor: "var(--bg-elevated)",
    border: "1px solid var(--border)",
    borderRadius: "var(--radius)",
    boxShadow: "var(--shadow)",
    color: "var(--fg)",
  },
  ".cm-tooltip-autocomplete > ul": { fontFamily: "var(--font-mono)", fontSize: "calc(var(--fs-editor, 13.5px) - 1px)" },
  ".cm-tooltip-autocomplete ul li[aria-selected]": {
    backgroundColor: "var(--selection)",
    color: "var(--fg)",
  },
  ".cm-completionDetail": { color: "var(--fg-muted)" },
  ".cm-panels": { backgroundColor: "var(--bg-elevated)", color: "var(--fg)", borderColor: "var(--border)" },
  ".cm-panels-top": { borderBottom: "1px solid var(--border)" },
  ".cm-searchMatch": { backgroundColor: "color-mix(in srgb, var(--warning) 30%, transparent)" },
  ".cm-searchMatch-selected": { backgroundColor: "color-mix(in srgb, var(--warning) 55%, transparent)" },
  ".cm-textfield": {
    backgroundColor: "var(--bg-sunken)",
    border: "1px solid var(--border)",
    borderRadius: "4px",
    color: "var(--fg)",
  },
  ".cm-button": {
    backgroundImage: "none",
    backgroundColor: "var(--bg-sunken)",
    border: "1px solid var(--border)",
    borderRadius: "4px",
    color: "var(--fg)",
  },
});

const highlight = HighlightStyle.define([
  { tag: [t.keyword, t.standard(t.keyword)], color: "var(--syn-keyword)", fontWeight: "var(--syn-keyword-weight, normal)" },
  { tag: [t.string, t.special(t.string)], color: "var(--syn-string)", fontWeight: "var(--syn-string-weight, normal)" },
  { tag: [t.number, t.bool, t.null], color: "var(--syn-number)" },
  { tag: [t.lineComment, t.blockComment, t.comment], color: "var(--syn-comment)", fontStyle: "italic" },
  { tag: [t.function(t.variableName), t.standard(t.name)], color: "var(--syn-function)" },
  { tag: [t.operator, t.punctuation, t.separator], color: "var(--syn-operator)" },
  { tag: [t.typeName, t.className, t.definition(t.typeName)], color: "var(--syn-type)" },
]);

export const editorHighlighting = syntaxHighlighting(highlight);
