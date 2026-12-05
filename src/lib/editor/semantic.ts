/*
 * Semantic SQL highlighting: colors identifiers by the role they play (schema, table, table alias,
 * column, column alias), which the lezer grammar cannot tell apart. Roles come from the same
 * tokenizer and FROM/JOIN slot detection the completion uses, plus the completion schema when the
 * editor has one. Only the statements around the visible ranges are scanned.
 */
import { RangeSetBuilder, type Extension } from "@codemirror/state";
import { Decoration, EditorView, ViewPlugin, type DecorationSet, type ViewUpdate } from "@codemirror/view";
import { RESERVED, scanTableRefs, tokenize, type Token } from "./sqlCompletion";

export type SemanticRole = "schema" | "table" | "alias" | "column" | "colalias";

export interface SemanticSpan {
  from: number;
  to: number;
  role: SemanticRole;
}

type Schema = Record<string, string[]>;

/** Words that are never identifiers even when a schema happens to have a column of that name. */
const NOT_IDENTIFIERS = new Set([
  ...RESERVED, "distinct", "all", "any", "case", "when", "then", "else", "end", "null", "true", "false", "is", "in",
  "like", "ilike", "between", "exists", "asc", "desc", "by", "with", "insert", "delete", "update", "create", "drop",
  "alter", "table", "view", "index", "if", "default", "primary", "key", "references", "constraint", "over",
  "partition", "rows", "range", "unbounded", "preceding", "following", "current", "row",
]);
const CAST_FUNCTIONS = new Set(["cast", "try_cast", "safe_cast", "convert"]);
/** Chars scanned beyond a visible range to find the statement boundary. */
const BOUNDARY_SCAN = 20_000;

interface SchemaIndex {
  /** Lower-cased "table" or "schema.table" to its lower-cased column names. */
  columns: Map<string, Set<string>>;
  /** Lower-cased schema/database names. */
  namespaces: Set<string>;
}

const indexes = new WeakMap<Schema, SchemaIndex>();

function indexOf(schema: Schema): SchemaIndex {
  let index = indexes.get(schema);
  if (!index) {
    index = { columns: new Map(), namespaces: new Set() };
    for (const [key, cols] of Object.entries(schema)) {
      index.columns.set(key.toLowerCase(), new Set(cols.map((c) => c.toLowerCase())));
      const dot = key.lastIndexOf(".");
      if (dot > 0) index.namespaces.add(key.slice(0, dot).toLowerCase());
    }
    indexes.set(schema, index);
  }
  return index;
}

const isName = (t: Token | undefined): t is Token =>
  !!t && (t.kind === "quoted" || (t.kind === "word" && !/^\d/.test(t.text)));
const lower = (t: Token) => t.text.toLowerCase();
const isKeyword = (t: Token) => t.kind === "word" && NOT_IDENTIFIERS.has(lower(t));
/** Source length of a token; quoted names carry their quotes. */
const lengthOf = (t: Token) => (t.kind === "quoted" ? t.text.length + 2 : t.text.length);

function classifyStatement(toks: Token[], index: SchemaIndex | null, offset: number, out: SemanticSpan[]): void {
  const refs = scanTableRefs(toks);
  const slots = new Map<number, SemanticRole>();
  const aliases = new Set<string>();
  const tables = new Set<string>();
  const namespaces = new Set<string>(index?.namespaces);
  const columns = new Set<string>();
  for (const ref of refs) {
    const last = ref.pathTokens.length - 1;
    ref.pathTokens.forEach((t, i) => slots.set(t.from, i === last ? "table" : "schema"));
    tables.add(ref.path[last].toLowerCase());
    if (last > 0) namespaces.add(ref.path.slice(0, last).join(".").toLowerCase());
    if (ref.aliasToken && !(ref.aliasToken.kind === "word" && RESERVED.has(lower(ref.aliasToken)))) {
      slots.set(ref.aliasToken.from, "alias");
      aliases.add(lower(ref.aliasToken));
    }
    const hit = index?.columns.get(ref.path.join(".").toLowerCase()) ?? index?.columns.get(ref.path[last].toLowerCase());
    for (const c of hit ?? []) columns.add(c);
  }

  // Column aliases: the name after AS outside a table slot, unless it is the type of a CAST.
  const colAliases = new Set<string>();
  const colAliasAt = new Set<number>();
  const casts: boolean[] = [];
  toks.forEach((t, i) => {
    if (t.text === "(") casts.push(CAST_FUNCTIONS.has(toks[i - 1]?.text.toLowerCase() ?? ""));
    else if (t.text === ")") casts.pop();
    else if (t.kind === "word" && lower(t) === "as" && !casts[casts.length - 1]) {
      const next = toks[i + 1];
      if (isName(next) && !slots.has(next.from) && !isKeyword(next)) {
        colAliases.add(lower(next));
        colAliasAt.add(next.from);
      }
    }
  });

  const push = (t: Token, role: SemanticRole) =>
    out.push({ from: offset + t.from, to: offset + t.from + lengthOf(t), role });

  for (let i = 0; i < toks.length; i++) {
    const t = toks[i];
    if (!isName(t)) continue;
    const slot = slots.get(t.from);
    if (slot) {
      push(t, slot);
      continue;
    }
    // Collect a dotted chain: a.b.c
    const chain = [t];
    while (toks[i + 1]?.text === "." && isName(toks[i + 2])) {
      chain.push(toks[i + 2]);
      i += 2;
    }
    const isCall = toks[i + 1]?.text === "(";
    if (chain.length === 1) {
      if (isCall || isKeyword(t)) continue;
      if (colAliasAt.has(t.from) || colAliases.has(lower(t))) push(t, "colalias");
      else if (columns.has(lower(t))) push(t, "column");
      continue;
    }
    const qualifiers = chain.slice(0, -1);
    const tail = chain[chain.length - 1];
    if (qualifiers.length === 1) {
      const q = qualifiers[0];
      const key = lower(q);
      if (aliases.has(key)) push(q, "alias");
      else if (tables.has(key) || (!isCall && index?.columns.has(key))) push(q, "table");
      else if (namespaces.has(key) || isCall) push(q, "schema");
      else push(q, "alias");
    } else {
      qualifiers.forEach((q, n) => push(q, n === qualifiers.length - 1 ? "table" : "schema"));
    }
    if (!isCall) push(tail, "column");
  }
}

/** Roles of the identifiers in sql, in source order; offsets are relative to sql. */
export function classifyIdentifiers(sql: string, schema: Schema | null = null): SemanticSpan[] {
  const index = schema && Object.keys(schema).length > 0 ? indexOf(schema) : null;
  const out: SemanticSpan[] = [];
  let statement: Token[] = [];
  for (const t of tokenize(sql)) {
    if (t.kind === "punct" && t.text === ";") {
      classifyStatement(statement, index, 0, out);
      statement = [];
    } else statement.push(t);
  }
  classifyStatement(statement, index, 0, out);
  return out;
}

/** Visible ranges widened to whole statements (bounded), merged and ordered. */
function windows(view: EditorView): { from: number; to: number }[] {
  const doc = view.state.doc;
  const merged: { from: number; to: number }[] = [];
  for (const r of view.visibleRanges) {
    const lo = Math.max(0, r.from - BOUNDARY_SCAN);
    const semi = doc.sliceString(lo, r.from).lastIndexOf(";");
    const from = semi < 0 ? lo : lo + semi + 1;
    const hi = Math.min(doc.length, r.to + BOUNDARY_SCAN);
    const next = doc.sliceString(r.to, hi).indexOf(";");
    const to = next < 0 ? hi : r.to + next + 1;
    const prev = merged[merged.length - 1];
    if (prev && from <= prev.to) prev.to = Math.max(prev.to, to);
    else merged.push({ from, to });
  }
  return merged;
}

const marks: Record<SemanticRole, Decoration> = {
  schema: Decoration.mark({ class: "cm-sql-schema" }),
  table: Decoration.mark({ class: "cm-sql-table" }),
  alias: Decoration.mark({ class: "cm-sql-alias" }),
  column: Decoration.mark({ class: "cm-sql-column" }),
  colalias: Decoration.mark({ class: "cm-sql-colalias" }),
};

/** CodeMirror extension that decorates identifiers by role; pass the completion schema when known. */
export function semanticHighlighting(schema: Schema | null): Extension {
  const build = (view: EditorView): DecorationSet => {
    const builder = new RangeSetBuilder<Decoration>();
    for (const win of windows(view)) {
      const text = view.state.doc.sliceString(win.from, win.to);
      for (const span of classifyIdentifiers(text, schema)) {
        builder.add(win.from + span.from, Math.min(win.to, win.from + span.to), marks[span.role]);
      }
    }
    return builder.finish();
  };
  return ViewPlugin.fromClass(
    class {
      decorations: DecorationSet;
      constructor(view: EditorView) {
        this.decorations = build(view);
      }
      update(u: ViewUpdate) {
        if (u.docChanged || u.viewportChanged) this.decorations = build(u.view);
      }
    },
    { decorations: (v) => v.decorations },
  );
}
