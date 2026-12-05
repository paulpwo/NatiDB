/*
 * Context-aware SQL completion, DBeaver style:
 * - after FROM / JOIN / UPDATE / INTO / TABLE (and commas in a FROM list) it offers table names,
 *   ranked above keywords, as soon as the space is typed;
 * - elsewhere it offers the columns of the tables the statement references (by name or alias),
 *   then tables, then keywords;
 * - "table." / "alias." / "schema." paths go to CodeMirror's schema source.
 */
import type { Completion, CompletionContext, CompletionResult, CompletionSource } from "@codemirror/autocomplete";
import { keywordCompletionSource, schemaCompletionSource, type SQLDialect } from "@codemirror/lang-sql";
import { statementAt, type SplitOptions } from "./splitter";

/** Keywords after which a table name is expected. */
const TABLE_KEYWORDS = new Set(["from", "join", "update", "into", "table", "describe", "desc", "truncate"]);
/** Words that end a FROM list or cannot be an alias. */
export const RESERVED = new Set([
  "where", "group", "order", "having", "limit", "offset", "on", "using", "join", "inner", "left", "right", "full",
  "outer", "cross", "natural", "union", "except", "intersect", "set", "values", "select", "from", "as", "window",
  "returning", "for", "lateral", "straight_join", "fetch", "into", "and", "or", "not",
]);

const BOOST_TABLE_CONTEXT = 50;
const BOOST_COLUMN = 30;
const BOOST_TABLE = 10;

export interface Token {
  text: string;
  from: number;
  kind: "word" | "quoted" | "punct";
}

/** Minimal tokenizer: words, quoted identifiers, punctuation; skips strings and comments. */
export function tokenize(sql: string): Token[] {
  const out: Token[] = [];
  let i = 0;
  while (i < sql.length) {
    const c = sql[i];
    if (/\s/.test(c)) {
      i++;
    } else if (c === "-" && sql[i + 1] === "-") {
      while (i < sql.length && sql[i] !== "\n") i++;
    } else if (c === "#") {
      while (i < sql.length && sql[i] !== "\n") i++;
    } else if (c === "/" && sql[i + 1] === "*") {
      const end = sql.indexOf("*/", i + 2);
      i = end < 0 ? sql.length : end + 2;
    } else if (c === "'") {
      i++;
      while (i < sql.length && sql[i] !== "'") i += sql[i] === "\\" ? 2 : 1;
      i++;
    } else if (c === '"' || c === "`" || c === "[") {
      const close = c === "[" ? "]" : c;
      const end = sql.indexOf(close, i + 1);
      const stop = end < 0 ? sql.length : end;
      out.push({ text: sql.slice(i + 1, stop), from: i, kind: "quoted" });
      i = stop + 1;
    } else if (/[\w$]/.test(c)) {
      const start = i;
      while (i < sql.length && /[\w$]/.test(sql[i])) i++;
      out.push({ text: sql.slice(start, i), from: start, kind: "word" });
    } else {
      out.push({ text: c, from: i, kind: "punct" });
      i++;
    }
  }
  return out;
}

const isName = (t: Token | undefined) => !!t && (t.kind === "quoted" || (t.kind === "word" && !/^\d/.test(t.text)));

export interface TableRef {
  /** Path as written, e.g. ["public", "users"]. */
  path: string[];
  alias: string | null;
}

/** A table reference with the tokens it was read from, for position-aware consumers. */
export interface TableRefSpan extends TableRef {
  pathTokens: Token[];
  aliasToken: Token | null;
}

/** Tables a statement reads or writes, with their aliases. */
export function referencedTables(sql: string): TableRef[] {
  return scanTableRefs(tokenize(sql)).map(({ path, alias }) => ({ path, alias }));
}

/** Table references of an already tokenized statement, with token positions. */
export function scanTableRefs(toks: Token[]): TableRefSpan[] {
  const refs: TableRefSpan[] = [];
  let i = 0;
  while (i < toks.length) {
    const kw = toks[i].kind === "word" ? toks[i].text.toLowerCase() : "";
    if (!TABLE_KEYWORDS.has(kw)) {
      i++;
      continue;
    }
    const inFromList = kw === "from";
    i++;
    for (;;) {
      if (!isName(toks[i]) || (toks[i].kind === "word" && RESERVED.has(toks[i].text.toLowerCase()))) break;
      const path = [toks[i].text];
      const pathTokens = [toks[i]];
      i++;
      while (toks[i]?.text === "." && isName(toks[i + 1])) {
        path.push(toks[i + 1].text);
        pathTokens.push(toks[i + 1]);
        i += 2;
      }
      let alias: string | null = null;
      let aliasToken: Token | null = null;
      if (toks[i]?.kind === "word" && toks[i].text.toLowerCase() === "as" && isName(toks[i + 1])) {
        aliasToken = toks[i + 1];
        i += 2;
      } else if (isName(toks[i]) && !(toks[i].kind === "word" && RESERVED.has(toks[i].text.toLowerCase()))) {
        aliasToken = toks[i];
        i++;
      }
      alias = aliasToken?.text ?? null;
      refs.push({ path, alias, pathTokens, aliasToken });
      if (inFromList && toks[i]?.text === ",") {
        i++;
        continue;
      }
      break;
    }
  }
  return refs;
}

/** True when the word at the caret is where a table name goes (after FROM, JOIN, ..., or a FROM-list comma). */
function expectsTable(toks: Token[]): boolean {
  const prev = toks[toks.length - 1];
  if (!prev) return false;
  if (prev.kind === "word" && TABLE_KEYWORDS.has(prev.text.toLowerCase())) return true;
  if (prev.text !== ",") return false;
  // Comma: walk back over "name [alias]," groups to see whether this is a FROM list.
  for (let i = toks.length - 2; i >= 0; i--) {
    const t = toks[i];
    if (t.kind === "word" && t.text.toLowerCase() === "from") return true;
    if (t.kind === "punct" && t.text !== "," && t.text !== ".") return false;
    if (t.kind === "word" && RESERVED.has(t.text.toLowerCase())) return false;
  }
  return false;
}

interface SchemaIndex {
  /** Lower-cased lookup key ("users" or "public.users") to its columns. */
  byKey: Map<string, { label: string; columns: string[] }>;
  tables: Completion[];
  tableContext: Completion[];
}

function indexSchema(schema: Record<string, string[]>): SchemaIndex {
  const byKey = new Map<string, { label: string; columns: string[] }>();
  const names = new Set<string>();
  const namespaces = new Set<string>();
  for (const [key, columns] of Object.entries(schema)) {
    byKey.set(key.toLowerCase(), { label: key.split(".").pop() ?? key, columns });
    const dot = key.lastIndexOf(".");
    if (dot < 0) names.add(key);
    else namespaces.add(key.slice(0, dot));
  }
  const tableOptions = (boost: number): Completion[] => [
    ...[...names].map((label) => ({ label, type: "type", detail: "table", boost })),
    ...[...namespaces].filter((n) => !names.has(n)).map((label) => ({ label, type: "namespace", detail: "schema", boost: boost - 5 })),
  ];
  return { byKey, tables: tableOptions(BOOST_TABLE), tableContext: tableOptions(BOOST_TABLE_CONTEXT) };
}

function columnsOf(index: SchemaIndex, refs: TableRef[]): Completion[] {
  const seen = new Map<string, Completion>();
  for (const ref of refs) {
    const key = ref.path.join(".").toLowerCase();
    const hit = index.byKey.get(key) ?? index.byKey.get(ref.path[ref.path.length - 1].toLowerCase());
    if (!hit) continue;
    const owner = ref.alias ?? hit.label;
    for (const col of hit.columns) {
      const prev = seen.get(col);
      if (prev) prev.detail = `${prev.detail}, ${owner}`;
      else seen.set(col, { label: col, type: "property", detail: owner, boost: BOOST_COLUMN });
    }
  }
  return [...seen.values()];
}

/**
 * "x." that CodeMirror's schema source could not resolve: an alias of a schema-qualified table
 * ("FROM natidb.orders o ... o.") or a MySQL database qualifier ("natidb."), since MySQL tables
 * come without a schema in the completion data.
 */
function qualifiedFallback(
  ctx: CompletionContext,
  from: number,
  index: SchemaIndex,
  splitOptions: SplitOptions,
): CompletionResult | null {
  const qualifier = ctx.state.sliceDoc(Math.max(0, from - 200), from - 1).match(/([\w$]+)$/)?.[1]?.toLowerCase();
  if (!qualifier) return null;
  const doc = ctx.state.doc.toString();
  const stmt = statementAt(doc, ctx.pos, splitOptions);
  const refs = referencedTables(stmt ? doc.slice(stmt.start, Math.max(stmt.end, ctx.pos)) : doc);
  const ref =
    refs.find((r) => r.alias?.toLowerCase() === qualifier) ??
    refs.find((r) => r.path[r.path.length - 1].toLowerCase() === qualifier);
  if (ref) return { from, options: columnsOf(index, [ref]), validFor: /^[\w$]*$/ };
  if (index.byKey.has(qualifier)) return null;
  return { from, options: index.tables, validFor: /^[\w$]*$/ };
}

/** One completion source for the SQL editor: keywords plus schema-aware tables and columns. */
export function sqlCompletionSource(
  dialect: SQLDialect,
  schema: Record<string, string[]> | null,
  splitOptions: SplitOptions,
): CompletionSource {
  const sqlKeywords = keywordCompletionSource(dialect, true);
  // Keywords never follow a dot ("db." / "alias."): only names do.
  const keywords: CompletionSource = (ctx) => {
    const word = ctx.matchBefore(/[\w$]*$/);
    const from = word ? word.from : ctx.pos;
    return ctx.state.sliceDoc(Math.max(0, from - 1), from) === "." ? null : sqlKeywords(ctx);
  };
  if (!schema || Object.keys(schema).length === 0) return keywords;
  const paths = schemaCompletionSource({ dialect, schema });
  const index = indexSchema(schema);

  return async (ctx: CompletionContext): Promise<CompletionResult | null> => {
    const word = ctx.matchBefore(/[\w$]*$/);
    const from = word ? word.from : ctx.pos;
    const before = ctx.state.sliceDoc(Math.max(0, from - 1), from);
    // "users." / "u." / "public." and quoted identifiers: CodeMirror's schema source resolves those.
    if (before === '"' || before === "`") return paths(ctx);
    if (before === ".") {
      const resolved = (await paths(ctx)) as CompletionResult | null;
      if (resolved && resolved.options.length > 0) return resolved;
      return qualifiedFallback(ctx, from, index, splitOptions) ?? resolved;
    }

    const doc = ctx.state.doc.toString();
    const stmt = statementAt(doc, ctx.pos, splitOptions);
    const stmtStart = stmt && stmt.start <= from ? stmt.start : from;
    const head = tokenize(doc.slice(stmtStart, from));
    const tableSlot = expectsTable(head);
    const typed = word && word.from < word.to;
    if (!typed && !ctx.explicit && !tableSlot) return null;

    if (tableSlot) {
      return { from, options: index.tableContext, validFor: /^[\w$]*$/ };
    }
    const stmtText = stmt ? doc.slice(stmt.start, Math.max(stmt.end, ctx.pos)) : doc;
    const cut = from - (stmt?.start ?? 0);
    const refs = referencedTables(stmtText.slice(0, cut) + " " + stmtText.slice(cut + (ctx.pos - from)));
    const kw = (await keywords(ctx)) as CompletionResult | null;
    const aliases: Completion[] = refs
      .filter((r) => r.alias)
      .map((r) => ({ label: r.alias as string, type: "variable", detail: r.path.join("."), boost: BOOST_COLUMN - 5 }));
    return {
      from,
      options: [...columnsOf(index, refs), ...aliases, ...index.tables, ...(kw?.options ?? [])],
      validFor: /^[\w$]*$/,
    };
  };
}
