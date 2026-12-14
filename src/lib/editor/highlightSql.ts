/*
 * Static SQL highlighting for read-only text (the DDL in the Structure view): parses with the engine's
 * CodeMirror dialect and returns classed spans, so no editor instance is mounted. Colors come from the
 * --syn-* tokens through the tok-* classes.
 */
import { highlightCode, tagHighlighter, tags as t } from "@lezer/highlight";
import type { Engine } from "../api/types";
import { dialectFor } from "./dialects";

export interface SqlSpan {
  text: string;
  cls: string;
}

const highlighter = tagHighlighter([
  { tag: [t.keyword, t.standard(t.keyword)], class: "tok-keyword" },
  { tag: t.special(t.string), class: "tok-ident" },
  { tag: t.string, class: "tok-string" },
  { tag: [t.number, t.bool, t.null], class: "tok-number" },
  { tag: [t.lineComment, t.blockComment, t.comment], class: "tok-comment" },
  { tag: [t.typeName, t.className, t.definition(t.typeName)], class: "tok-type" },
  { tag: [t.function(t.variableName), t.standard(t.name)], class: "tok-function" },
  { tag: [t.operator, t.punctuation, t.separator, t.paren, t.bracket], class: "tok-operator" },
]);

export function highlightSql(code: string, engine: Engine | null | undefined): SqlSpan[] {
  if (!code) return [];
  const tree = dialectFor(engine).language.parser.parse(code);
  const out: SqlSpan[] = [];
  highlightCode(
    code,
    tree,
    highlighter,
    (text, cls) => out.push({ text, cls }),
    () => out.push({ text: "\n", cls: "" }),
  );
  return out;
}
