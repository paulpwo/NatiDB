import { call } from "./invoke";
import type {
  ApplyResult,
  DbObjectRef,
  Page,
  StatementResult,
  TableEdits,
  TablePage,
  TablePageRequest,
} from "./types";

/**
 * Runs a script; stops at the first error unless continueOnError is true. `database` is the
 * MySQL/MariaDB database or Postgres schema to run in (the backend switches the editor
 * connection when needed; SQLite ignores it).
 */
export const execute = (
  sessionId: string,
  sql: string,
  pageSize: number,
  continueOnError = false,
  database?: string,
) =>
  call<StatementResult[]>(
    "execute",
    database ? { sessionId, sql, pageSize, continueOnError, database } : { sessionId, sql, pageSize, continueOnError },
  );

export const fetchPage = (queryId: string, pageSize: number) =>
  call<Page>("fetch_page", { queryId, pageSize });

export const closeQuery = (queryId: string) => call<void>("close_query", { queryId });

export const cancel = (sessionId: string) => call<void>("cancel", { sessionId });

/** Applies the pending table edits in one transaction; a failure rolls everything back. */
export const applyTableEdits = (sessionId: string, object: DbObjectRef, edits: TableEdits) =>
  call<ApplyResult>("apply_table_edits", { sessionId, object, edits });

/** The statements applyTableEdits would run, with values rendered for review. */
export const previewTableEdits = (sessionId: string, object: DbObjectRef, edits: TableEdits) =>
  call<string[]>("preview_table_edits", { sessionId, object, edits });

/** Total rows of a table (with the same filter); only call it on an explicit user action. */
export const tableCount = (sessionId: string, object: DbObjectRef, filter: string | null) =>
  call<number>("table_count", { sessionId, object, filter });

/** One LIMIT/OFFSET page of a table on the metadata pool (never the editor connection). */
export const tablePage = (sessionId: string, request: TablePageRequest) =>
  call<TablePage>("table_page", { sessionId, request });
