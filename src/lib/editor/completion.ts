/* Autocomplete schema: fetched once per session and database, cached, refreshable. */
import { completionSchema } from "../api/meta";
import type { CompletionSchema } from "../api/types";

const cache = new Map<string, Promise<CompletionSchema>>();

const keyOf = (sessionId: string, database: string | null) => `${sessionId}\u0000${database ?? ""}`;

/**
 * Cached per session and database (two scripts on one connection may use different databases);
 * a failed fetch is not cached so the next call retries.
 */
export function loadCompletionSchema(
  sessionId: string,
  refresh = false,
  database: string | null = null,
): Promise<CompletionSchema> {
  const key = keyOf(sessionId, database);
  const hit = cache.get(key);
  if (hit && !refresh) return hit;
  const pending = completionSchema(sessionId, database);
  cache.set(key, pending);
  pending.catch(() => {
    if (cache.get(key) === pending) cache.delete(key);
  });
  return pending;
}

/** Drops every cached database of a session (it was disconnected or its schema changed). */
export function forgetCompletionSchema(sessionId: string): void {
  const prefix = `${sessionId}\u0000`;
  for (const key of [...cache.keys()]) if (key.startsWith(prefix)) cache.delete(key);
}

/** Shape CodeMirror's SQL language expects: table name to columns, also as "schema.table". */
export function toSqlSchema(schema: CompletionSchema): Record<string, string[]> {
  const out: Record<string, string[]> = {};
  const add = (key: string, columns: string[]) => {
    const merged = new Set(out[key] ?? []);
    for (const c of columns) merged.add(c);
    out[key] = [...merged];
  };
  for (const t of schema.tables) {
    add(t.name, t.columns);
    if (t.schema) add(`${t.schema}.${t.name}`, t.columns);
  }
  return out;
}
