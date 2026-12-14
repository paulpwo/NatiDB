/*
 * Finds the table a script's SELECT reads from, so its result can be edited like a table tab.
 * A column carries only a name and a type, so the answer comes from the statement text: a
 * deliberately small recognizer for `SELECT <list> FROM [db.|schema.]table [alias] [WHERE ...]
 * [ORDER BY ...] [LIMIT ...]`. Anything else (joins, subqueries, set operations, grouping,
 * DISTINCT, WITH, aggregates) is rejected with a reason, so an unknown shape is never editable.
 */
import type { Column, DbObjectRef, Engine } from "../api/types";
import { optionsFor, splitStatements } from "../editor/splitter";

export interface Ident {
  name: string;
  quoted: boolean;
}

export type SelectItem = { kind: "star" } | { kind: "column"; name: Ident } | { kind: "other" };

export interface SelectTarget {
  /** Database (MySQL/MariaDB) or schema (Postgres, SQLite) written before the table, if any. */
  qualifier: Ident | null;
  table: Ident;
  /** One entry per select-list item, in order. */
  items: SelectItem[];
}

/** `reason` is null when the statement is not a SELECT at all (nothing worth explaining). */
export type ParseResult = { ok: true; target: SelectTarget } | { ok: false; reason: string | null };

interface Tok {
  t: "word" | "ident" | "str" | "num" | "punct";
  v: string;
}

/** MySQL-family servers: a double-quoted word is a string literal, not an identifier. */
const isMysqlFamily = (engine?: Engine) => engine === "mysql" || engine === "mariadb";

/** `hinted`: a `/*!` or `/*+` comment was seen; MySQL executes (or acts on) its content. */
function tokenize(sql: string, engine?: Engine): { toks: Tok[]; hinted: boolean } {
  const out: Tok[] = [];
  let hinted = false;
  let i = 0;
  const n = sql.length;
  while (i < n) {
    const ch = sql[i];
    if (/\s/.test(ch)) i++;
    else if (ch === "-" && sql[i + 1] === "-") {
      while (i < n && sql[i] !== "\n") i++;
    } else if (ch === "/" && sql[i + 1] === "*") {
      if (sql[i + 2] === "!" || sql[i + 2] === "+") hinted = true;
      const end = sql.indexOf("*/", i + 2);
      i = end < 0 ? n : end + 2;
    } else if (ch === "'" || ch === '"' || ch === "`") {
      let j = i + 1;
      let text = "";
      while (j < n) {
        if (sql[j] === ch) {
          if (sql[j + 1] === ch) {
            text += ch;
            j += 2;
            continue;
          }
          break;
        }
        text += sql[j++];
      }
      const literal = ch === "'" || (ch === '"' && isMysqlFamily(engine));
      out.push({ t: literal ? "str" : "ident", v: text });
      i = j + 1;
    } else if (/[A-Za-z_]/.test(ch)) {
      let j = i + 1;
      while (j < n && /[\w$]/.test(sql[j])) j++;
      out.push({ t: "word", v: sql.slice(i, j) });
      i = j;
    } else if (/[0-9]/.test(ch)) {
      let j = i + 1;
      while (j < n && /[\w.]/.test(sql[j])) j++;
      out.push({ t: "num", v: sql.slice(i, j) });
      i = j;
    } else {
      out.push({ t: "punct", v: ch });
      i++;
    }
  }
  return { toks: out, hinted };
}

const isWord = (tok: Tok | undefined, ...words: string[]) =>
  !!tok && tok.t === "word" && words.includes(tok.v.toLowerCase());
const isPunct = (tok: Tok | undefined, v: string) => !!tok && tok.t === "punct" && tok.v === v;
const isName = (tok: Tok | undefined) => !!tok && (tok.t === "word" || tok.t === "ident");
const ident = (tok: Tok): Ident => ({ name: tok.v, quoted: tok.t === "ident" });

const AGGREGATES = new Set(["count", "sum", "avg", "min", "max", "group_concat", "string_agg", "array_agg", "json_agg", "bool_and", "bool_or", "every", "total"]);
const FORBIDDEN: Record<string, string> = {
  join: "joins",
  union: "UNION queries",
  intersect: "INTERSECT queries",
  except: "EXCEPT queries",
  group: "GROUP BY queries",
  having: "HAVING queries",
  distinct: "DISTINCT queries",
  with: "WITH queries",
  select: "subqueries",
};
const TAIL = ["where", "order", "limit", "offset", "fetch", "for", "lock", "window"];

const no = (what: string): ParseResult => ({ ok: false, reason: `Read-only: ${what} cannot be edited.` });

export function parseSelectTarget(sql: string, engine?: Engine): ParseResult {
  const lexed = tokenize(sql, engine);
  let toks = lexed.toks;
  while (isPunct(toks[toks.length - 1], ";")) toks = toks.slice(0, -1);
  if (isWord(toks[0], "with")) return no("WITH queries");
  if (!isWord(toks[0], "select")) return { ok: false, reason: null };
  if (lexed.hinted) return no("a statement with optimizer or versioned comments");
  if (toks.some((t) => isPunct(t, ";"))) return no("a script with several statements");

  for (let i = 1; i < toks.length; i++) {
    const t = toks[i];
    if (t.t !== "word") continue;
    const what = FORBIDDEN[t.v.toLowerCase()];
    if (what) return no(what);
    if (AGGREGATES.has(t.v.toLowerCase()) && isPunct(toks[i + 1], "(")) return no("aggregate queries");
  }

  // The select list ends at the first FROM outside parentheses.
  let depth = 0;
  let from = -1;
  for (let i = 1; i < toks.length && from < 0; i++) {
    if (isPunct(toks[i], "(")) depth++;
    else if (isPunct(toks[i], ")")) depth--;
    else if (depth === 0 && isWord(toks[i], "from")) from = i;
  }
  if (from < 0) return no("a SELECT without a FROM table");
  const listToks = toks.slice(1, from);
  const rest = toks.slice(from + 1);

  // Table reference: [qualifier .] table [[AS] alias], nothing else before the tail clauses.
  let p = 0;
  if (isPunct(rest[p], "(")) return no("a subquery");
  if (!isName(rest[p])) return no("this SELECT");
  let qualifier: Ident | null = null;
  let table = ident(rest[p++]);
  if (isPunct(rest[p], ".")) {
    if (!isName(rest[p + 1])) return no("this SELECT");
    qualifier = table;
    table = ident(rest[p + 1]);
    p += 2;
    if (isPunct(rest[p], ".")) return no("a three-part table name");
  }
  let alias: Ident | null = null;
  if (isWord(rest[p], "as") && isName(rest[p + 1])) {
    alias = ident(rest[p + 1]);
    p += 2;
  } else if (isName(rest[p]) && !(rest[p].t === "word" && TAIL.includes(rest[p].v.toLowerCase()))) {
    alias = ident(rest[p++]);
  }
  if (isPunct(rest[p], ",")) return no("a join");
  if (p < rest.length && !(rest[p].t === "word" && TAIL.includes(rest[p].v.toLowerCase()))) return no("this SELECT");

  const scope = new Set([table.name.toLowerCase(), ...(alias ? [alias.name.toLowerCase()] : [])]);
  const items = splitItems(listToks).map((it): SelectItem => classify(it, scope));
  if (items.length === 0) return no("this SELECT");
  return { ok: true, target: { qualifier, table, items } };
}

function splitItems(toks: Tok[]): Tok[][] {
  const out: Tok[][] = [];
  let cur: Tok[] = [];
  let depth = 0;
  for (const t of toks) {
    if (isPunct(t, "(")) depth++;
    else if (isPunct(t, ")")) depth--;
    if (depth === 0 && isPunct(t, ",")) {
      out.push(cur);
      cur = [];
    } else cur.push(t);
  }
  if (cur.length) out.push(cur);
  return out;
}

function classify(it: Tok[], scope: Set<string>): SelectItem {
  if (it.length === 1 && isPunct(it[0], "*")) return { kind: "star" };
  const inScope = (tok: Tok) => scope.has(tok.v.toLowerCase());
  if (it.length === 3 && isName(it[0]) && isPunct(it[1], ".") && isPunct(it[2], "*") && inScope(it[0])) return { kind: "star" };
  if (it.length === 1 && isName(it[0])) return { kind: "column", name: ident(it[0]) };
  if (it.length === 3 && isName(it[0]) && isPunct(it[1], ".") && isName(it[2]) && inScope(it[0])) {
    return { kind: "column", name: ident(it[2]) };
  }
  return { kind: "other" };
}

export type ColumnMapping = { ok: true; names: (string | null)[] } | { ok: false; reason: string };

/**
 * The table column behind each result column (null: not a plain table column, so not editable).
 * With `*` the result is matched by name; without it, select item i is result column i.
 */
export function mapResultColumns(target: SelectTarget, columns: Column[]): ColumnMapping {
  const items = target.items;
  if (items.some((i) => i.kind === "star")) {
    if (items.some((i) => i.kind === "other")) {
      return { ok: false, reason: "Read-only: * mixed with expressions or aliased columns cannot be edited." };
    }
    const seen = new Set<string>();
    for (const c of columns) {
      const k = c.name.toLowerCase();
      if (seen.has(k)) return { ok: false, reason: "Read-only: the result repeats a column name, so cells cannot be matched to the table." };
      seen.add(k);
    }
    return { ok: true, names: columns.map((c) => c.name) };
  }
  if (items.length !== columns.length) {
    return { ok: false, reason: "Read-only: the result does not match the select list." };
  }
  const seen = new Set<string>();
  const names = items.map((item) => {
    if (item.kind !== "column") return null;
    const k = item.name.name.toLowerCase();
    if (seen.has(k)) return null;
    seen.add(k);
    return item.name.name;
  });
  return { ok: true, names };
}

/** The table reference `describe_table` and `apply_table_edits` expect, for the script's engine and database. */
export function objectRefFor(engine: Engine, target: SelectTarget, scriptDatabase?: string): DbObjectRef {
  const fold = (id: Ident) => (engine === "postgres" && !id.quoted ? id.name.toLowerCase() : id.name);
  const qualifier = target.qualifier ? fold(target.qualifier) : null;
  const name = fold(target.table);
  if (engine === "mysql" || engine === "mariadb") {
    return { database: qualifier ?? scriptDatabase ?? null, schema: null, name };
  }
  if (engine === "postgres") return { database: null, schema: qualifier ?? scriptDatabase ?? null, name };
  return { database: null, schema: qualifier, name };
}

/** A statement that can change which database or schema unqualified names resolve to. */
function movesContext(sql: string): boolean {
  const first = /^[A-Za-z_]+/.exec(sql.trim())?.[0].toLowerCase();
  return first === "use" || first === "set" || first === "reset" || first === "discard" || /\bset_config\s*\(/i.test(sql);
}

/**
 * Whether a statement of `script` before `statement` (the one whose result is shown) may have
 * moved the connection's current database or schema (USE, SET, RESET, DISCARD, set_config), so
 * an unqualified table name no longer means what the script's database says. When the statement
 * cannot be found in the script, every statement counts as "before".
 */
export function contextMovedBefore(script: string, statement: string, engine?: Engine): boolean {
  const norm = (s: string) => s.trim().replace(/;+\s*$/, "").trim();
  const ranges = splitStatements(script, optionsFor(engine));
  const want = norm(statement);
  let at = ranges.length;
  for (let i = ranges.length - 1; i >= 0; i--) {
    if (norm(ranges[i].text) === want) {
      at = i;
      break;
    }
  }
  return ranges.slice(0, at).some((r) => movesContext(r.text));
}
