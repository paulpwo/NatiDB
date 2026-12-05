/* Autocomplete schema: fetched once per session, cached, refreshable. */
import { completionSchema } from "../api/meta";
import type { CompletionSchema } from "../api/types";

const cache = new Map<string, Promise<CompletionSchema>>();

/** Cached per session; a failed fetch is not cached so the next call retries. */
export function loadCompletionSchema(sessionId: string, refresh = false): Promise<CompletionSchema> {
  const hit = cache.get(sessionId);
  if (hit && !refresh) return hit;
  const pending = completionSchema(sessionId, null);
  cache.set(sessionId, pending);
  pending.catch(() => {
    if (cache.get(sessionId) === pending) cache.delete(sessionId);
  });
  return pending;
}

export function forgetCompletionSchema(sessionId: string): void {
  cache.delete(sessionId);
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
