/*
 * Statement splitter used by "run statement under cursor". It is a port of the backend splitter
 * (crates/natidb-core/src/sql/split.rs) and must keep the same rules: quotes, comments, Postgres
 * dollar quotes, E'' strings and BEGIN ATOMIC bodies, MySQL DELIMITER lines and SQLite
 * CREATE TRIGGER ... BEGIN ... END bodies. Change both together.
 */
import type { Engine } from "../api/types";

export interface StatementRange {
  /** Offset of the first character of the statement (leading blanks and comments skipped). */
  start: number;
  /** Offset just after the last character (the terminating delimiter is excluded). */
  end: number;
  text: string;
  /** Statement delimiter in effect (";" unless a MySQL DELIMITER line changed it). */
  delimiter: string;
}

export interface SplitOptions {
  /** MySQL-family engines: backslash escapes in strings, "#" line comments, DELIMITER lines. */
  backslashEscapes?: boolean;
  hashComments?: boolean;
  delimiterLines?: boolean;
  /** MySQL needs a space or control character after "--" for it to start a comment. */
  dashNeedsSpace?: boolean;
  /** PostgreSQL: dollar quotes, nested block comments, E'' strings, BEGIN ATOMIC bodies. */
  dollarQuotes?: boolean;
  nestedComments?: boolean;
  escapeStrings?: boolean;
  atomicBodies?: boolean;
  /** SQLite: CREATE TRIGGER bodies run to the END that closes them. */
  triggerBodies?: boolean;
}

export function optionsFor(engine: Engine | null | undefined): SplitOptions {
  switch (engine) {
    case "mysql":
    case "mariadb":
      return { backslashEscapes: true, hashComments: true, delimiterLines: true, dashNeedsSpace: true };
    case "postgres":
      return { dollarQuotes: true, nestedComments: true, escapeStrings: true, atomicBodies: true };
    case "sqlite":
      return { triggerBodies: true };
    default:
      return {};
  }
}

function isIdent(code: number): boolean {
  return (
    (code >= 48 && code <= 57) || (code >= 65 && code <= 90) || (code >= 97 && code <= 122) || code === 95 || code >= 128
  );
}
function isDigit(code: number): boolean {
  return code >= 48 && code <= 57;
}
function isSpace(c: string | undefined): boolean {
  return c === " " || c === "\t" || c === "\n" || c === "\r" || c === "\f" || c === "\v";
}

export function splitStatements(sql: string, opts: SplitOptions = {}): StatementRange[] {
  const out: StatementRange[] = [];
  const n = sql.length;
  let i = 0;
  let delim = ";";
  /** First significant (non-blank, non-comment) offset of the current statement, or -1. */
  let first = -1;
  /** Offset after the last significant character of the current statement. */
  let last = -1;
  let head: string[] = [];
  let prevWord = "";
  let caseDepth = 0;
  let blockBody = false;
  let lastWasBlockEnd = false;

  const mark = (from: number, to: number) => {
    if (first < 0) first = from;
    last = to;
  };
  const flush = () => {
    if (first >= 0) out.push({ start: first, end: last, text: sql.slice(first, last), delimiter: delim });
    first = -1;
    last = -1;
    head = [];
    prevWord = "";
    caseDepth = 0;
    blockBody = false;
    lastWasBlockEnd = false;
  };

  /** MySQL client command: "DELIMITER <token>" alone on a line. Returns true when consumed. */
  const tryDelimiterLine = (): boolean => {
    let ls = i;
    while (ls > 0 && sql[ls - 1] !== "\n") ls--;
    for (let k = ls; k < i; k++) if (sql[k] !== " " && sql[k] !== "\t") return false;
    if (sql.slice(i, i + 9).toLowerCase() !== "delimiter" || !isSpace(sql[i + 9])) return false;
    let le = sql.indexOf("\n", i);
    if (le < 0) le = n;
    const arg = sql.slice(i + 9, le).trim();
    if (!arg) return false;
    delim = arg;
    i = Math.min(le + 1, n);
    return true;
  };

  const skipQuoted = (quote: string, backslash: boolean) => {
    i++;
    while (i < n) {
      const c = sql[i];
      if (backslash && c === "\\") i += 2;
      else if (c === quote) {
        if (sql[i + 1] === quote) i += 2;
        else {
          i++;
          return;
        }
      } else i++;
    }
    i = n;
  };

  const skipLine = () => {
    while (i < n && sql[i] !== "\n") i++;
  };

  const skipBlockComment = () => {
    let depth = 1;
    i += 2;
    while (i < n) {
      if (sql[i] === "*" && sql[i + 1] === "/") {
        depth--;
        i += 2;
        if (depth === 0) return;
      } else if (opts.nestedComments && sql[i] === "/" && sql[i + 1] === "*") {
        depth++;
        i += 2;
      } else i++;
    }
  };

  /** $tag$ ... $tag$ (tag may be empty). False for positional parameters like $1. */
  const tryDollarQuote = (): boolean => {
    if (i > 0 && isIdent(sql.charCodeAt(i - 1))) return false;
    let j = i + 1;
    if (j < n && isDigit(sql.charCodeAt(j))) return false;
    while (j < n && isIdent(sql.charCodeAt(j))) j++;
    if (sql[j] !== "$") return false;
    const tag = sql.slice(i, j + 1);
    const close = sql.indexOf(tag, j + 1);
    const end = close < 0 ? n : close + tag.length;
    mark(i, end);
    i = end;
    return true;
  };

  const isEscapeString = (): boolean =>
    !!opts.escapeStrings &&
    i > 0 &&
    (sql[i - 1] === "E" || sql[i - 1] === "e") &&
    (i < 2 || !isIdent(sql.charCodeAt(i - 2)));

  const word = () => {
    const start = i;
    while (i < n && isIdent(sql.charCodeAt(i))) i++;
    mark(start, i);
    const w = sql.slice(start, i).toLowerCase();
    if (head.length < 3) head.push(w);
    if (opts.triggerBodies && head[0] === "create" && head.includes("trigger") && w === "begin") blockBody = true;
    if (opts.atomicBodies && prevWord === "begin" && w === "atomic") blockBody = true;
    lastWasBlockEnd = false;
    if (w === "case") caseDepth++;
    else if (w === "end") {
      if (caseDepth > 0) caseDepth--;
      else lastWasBlockEnd = true;
    }
    prevWord = w;
  };

  while (i < n) {
    const c = sql[i];
    if (opts.delimiterLines && first < 0 && tryDelimiterLine()) continue;
    if (sql.startsWith(delim, i)) {
      if (blockBody && !lastWasBlockEnd) {
        // Delimiter inside a trigger / ATOMIC body: part of the statement.
        mark(i, i + delim.length);
        i += delim.length;
      } else {
        flush();
        i += delim.length;
      }
      continue;
    }
    if (c === "'") {
      const backslash = !!opts.backslashEscapes || isEscapeString();
      const s = i;
      skipQuoted("'", backslash);
      mark(s, i);
    } else if (c === '"' || c === "`") {
      const s = i;
      skipQuoted(c, c === '"' && !!opts.backslashEscapes);
      mark(s, i);
    } else if (
      c === "-" &&
      sql[i + 1] === "-" &&
      (!opts.dashNeedsSpace || i + 2 >= n || isSpace(sql[i + 2]) || sql.charCodeAt(i + 2) < 32)
    ) {
      skipLine();
    } else if (c === "#" && opts.hashComments) {
      skipLine();
    } else if (c === "/" && sql[i + 1] === "*") {
      skipBlockComment();
    } else if (c === "$" && opts.dollarQuotes && tryDollarQuote()) {
      // consumed
    } else if (isSpace(c)) {
      i++;
    } else if (isIdent(sql.charCodeAt(i))) {
      word();
    } else {
      mark(i, i + 1);
      i++;
    }
  }
  flush();
  return out;
}

/** Text to send to the backend for a statement: a custom delimiter must travel with it. */
export function executableText(s: StatementRange): string {
  return s.delimiter === ";" ? s.text : `DELIMITER ${s.delimiter}\n${s.text}`;
}

/**
 * Statement the cursor belongs to. In the gap after a statement the previous one wins when the
 * cursor is still on its last line; otherwise the next statement, else the previous one.
 */
export function statementAt(sql: string, cursor: number, opts: SplitOptions = {}): StatementRange | null {
  const all = splitStatements(sql, opts);
  if (all.length === 0) return null;
  const inside = all.find((s) => cursor >= s.start && cursor <= s.end);
  if (inside) return inside;
  const prev = [...all].reverse().find((s) => s.end < cursor);
  const following = all.find((s) => s.start > cursor);
  if (prev && !sql.slice(prev.end, cursor).includes("\n")) return prev;
  // A semicolon directly after the statement still belongs to it.
  if (prev && /^\s*;\s*$/.test(sql.slice(prev.end, cursor)) && !sql.slice(prev.end, cursor).includes("\n")) return prev;
  return following ?? prev ?? null;
}
