/*
 * Pure rules behind the results toolbar (S13): fetch size, page navigation, button states,
 * the row-count badge, the status line and the duplicate-row copy. No DOM, so each rule is
 * unit-tested on its own and both result views (table viewer, SQL results) share them.
 */
import type { Cell, Column, Engine } from "../api/types";
import { isBinaryColumn, isTruncatedValue } from "./virtual";

// ---- fetch size ----

export const FETCH_SIZE_KEY = "natidb.fetchSize";
export const DEFAULT_FETCH_SIZE = 500;
export const MIN_FETCH_SIZE = 1;
export const MAX_FETCH_SIZE = 50_000;

export interface KeyValueStore {
  getItem(key: string): string | null;
  setItem(key: string, value: string): void;
}

const defaultStore = (): KeyValueStore | null => {
  try {
    return globalThis.localStorage ?? null;
  } catch {
    return null;
  }
};

/** Parses what the user typed: numbers are truncated to an integer and clamped, anything else is null. */
export function normalizeFetchSize(text: string): number | null {
  const t = text.trim();
  if (!/^-?\d+(\.\d+)?$/.test(t)) return null;
  return Math.min(MAX_FETCH_SIZE, Math.max(MIN_FETCH_SIZE, Math.trunc(Number(t))));
}

/** The stored fetch size, or the default when nothing valid is stored. */
export function loadFetchSize(store: KeyValueStore | null = defaultStore()): number {
  try {
    const raw = store?.getItem(FETCH_SIZE_KEY);
    return (raw == null ? null : normalizeFetchSize(raw)) ?? DEFAULT_FETCH_SIZE;
  } catch {
    return DEFAULT_FETCH_SIZE;
  }
}

/** Stores the (clamped) fetch size and returns it; a failing storage still returns the value. */
export function saveFetchSize(n: number, store: KeyValueStore | null = defaultStore()): number {
  const size = normalizeFetchSize(String(n)) ?? DEFAULT_FETCH_SIZE;
  try {
    store?.setItem(FETCH_SIZE_KEY, String(size));
  } catch {
    // Private mode or a full quota: the value still applies to this session.
  }
  return size;
}

// ---- auto-refresh ----

export const AUTO_REFRESH_OPTIONS = [
  { seconds: 0, label: "Off" },
  { seconds: 5, label: "5 s" },
  { seconds: 10, label: "10 s" },
  { seconds: 30, label: "30 s" },
  { seconds: 60, label: "60 s" },
] as const;

/**
 * True when every statement of the script only reads. A timer re-runs the script, so anything
 * that could write (DELETE, a WITH that hides one, PRAGMA...) is refused: fail closed.
 */
export function isReadQuery(sql: string): boolean {
  const stripped = sql.replace(/\/\*[\s\S]*?\*\//g, " ").replace(/--[^\n]*/g, " ");
  const parts = stripped.split(";").map((s) => s.trim()).filter(Boolean);
  if (parts.length === 0) return false;
  const READ = new Set(["select", "show", "describe", "desc", "explain", "values", "table"]);
  return parts.every((p) => READ.has(/^[a-z]+/i.exec(p)?.[0].toLowerCase() ?? ""));
}

// ---- navigation ----

export type NavKind = "first" | "prev" | "next" | "last";

export interface NavInput {
  /** Absolute position of the first loaded row. */
  offset: number;
  loaded: number;
  pageSize: number;
  /** Counted total, or null while unknown. */
  total: number | null;
  /** True once the last row of the source is loaded. */
  done: boolean;
}

/** Total known by a count, or implied by having loaded the end of the source. */
const knownTotal = (s: NavInput): number | null => s.total ?? (s.done ? s.offset + s.loaded : null);

/** Offset of the last page of `total` rows. */
export const lastPageOffset = (total: number, pageSize: number): number =>
  total <= 0 ? 0 : Math.floor((total - 1) / pageSize) * pageSize;

/**
 * Where the window should start for a navigation action, or null when it is not possible
 * (already there, or "last" with an unknown total). "next" continues after the rows already loaded.
 */
export function navTarget(kind: NavKind, s: NavInput): number | null {
  switch (kind) {
    case "first":
      return 0;
    case "prev":
      return s.offset > 0 ? Math.max(0, s.offset - s.pageSize) : null;
    case "next":
      return s.done ? null : s.offset + s.loaded;
    case "last": {
      const total = s.total;
      return total == null ? null : lastPageOffset(total, s.pageSize);
    }
  }
}

export interface ButtonState {
  disabled: boolean;
  /** Why it is disabled; shown in the tooltip. */
  reason?: string;
}

const on: ButtonState = { disabled: false };
const off = (reason: string): ButtonState => ({ disabled: true, reason });

export interface NavStates {
  first: ButtonState;
  prev: ButtonState;
  next: ButtonState;
  last: ButtonState;
  fetchAll: ButtonState;
}

export function navState(s: NavInput & { kind: "table" | "sql"; loading: boolean; busy: boolean }): NavStates {
  if (s.busy || s.loading) {
    const wait = off("Loading…");
    return { first: wait, prev: wait, next: wait, last: wait, fetchAll: wait };
  }
  const forwardOnly = off("Query results only move forward.");
  const total = knownTotal(s);
  const atLast = total != null && s.offset >= lastPageOffset(total, s.pageSize);
  return {
    first: on,
    prev: s.kind === "sql" ? forwardOnly : s.offset > 0 ? on : off("Already on the first page."),
    next: s.done ? off("All rows are loaded.") : on,
    last: s.kind === "sql" ? forwardOnly : atLast ? off("Already on the last page.") : on,
    fetchAll: s.done ? off("All rows are loaded.") : on,
  };
}

// ---- row-count badge ----

export interface BadgeInput {
  count: number;
  offset: number;
  done: boolean;
  total: number | null;
}

/** "N" when all rows are in, "N+" while more remain, the real total once counted. */
export function rowCountBadge(s: BadgeInput): { text: string; canCalculate: boolean } {
  const n = (v: number) => v.toLocaleString("en-US");
  if (s.total != null) return { text: n(s.total), canCalculate: false };
  const upTo = s.offset + s.count;
  return s.done ? { text: n(upTo), canCalculate: false } : { text: n(upTo) + "+", canCalculate: true };
}

// ---- status line ----

const pad = (n: number) => String(n).padStart(2, "0");
const seconds = (ms: number) => (ms / 1000).toFixed(3) + "s";

export type StatusInput =
  | { kind: "fetched"; rows: number; totalMs: number; fetchMs: number; at: Date }
  | { kind: "affected"; rows: number; totalMs: number };

/** "200 row(s) fetched - 0.498s (0.028s fetch), on 2026-12-04 at 20:32:16". */
export function formatStatusLine(s: StatusInput): string {
  if (s.kind === "affected") return `${s.rows} row(s) affected - ${seconds(s.totalMs)}`;
  const d = s.at;
  const date = `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
  const time = `${pad(d.getHours())}:${pad(d.getMinutes())}:${pad(d.getSeconds())}`;
  return `${s.rows} row(s) fetched - ${seconds(s.totalMs)} (${seconds(s.fetchMs)} fetch), on ${date} at ${time}`;
}

// ---- row actions ----

export interface RowActionStates {
  edit: ButtonState;
  add: ButtonState;
  duplicate: ButtonState;
  delete: ButtonState;
}

export interface RowActionInput {
  kind: "table" | "sql";
  editable: boolean;
  /** The editability reason (read-only connection, no primary key...). */
  reason: string | null;
  selectedRows: number;
  busy: boolean;
}

export function rowActionStates(s: RowActionInput): RowActionStates {
  const blocked =
    s.kind === "sql"
      ? "Query results are not editable."
      : !s.editable
        ? (s.reason ?? "This table cannot be edited.")
        : s.busy
          ? "Wait for the current operation to finish."
          : null;
  if (blocked) {
    const b = off(blocked);
    return { edit: b, add: b, duplicate: b, delete: b };
  }
  const one = (): ButtonState =>
    s.selectedRows === 0 ? off("Select a row first.") : s.selectedRows > 1 ? off("Select a single row.") : on;
  return {
    edit: one(),
    add: on,
    duplicate: one(),
    delete: s.selectedRows === 0 ? off("Select a row first.") : on,
  };
}

export interface SaveStates {
  save: ButtonState;
  cancel: ButtonState;
}

/** Save and Cancel are always shown in the table viewer; they work only with pending changes. */
export function saveStates(s: { pendingCount: number; saving: boolean }): SaveStates {
  if (s.pendingCount === 0) {
    const none = off("Nothing to save.");
    return { save: none, cancel: none };
  }
  if (s.saving) {
    const wait = off("Saving…");
    return { save: wait, cancel: wait };
  }
  return { save: on, cancel: on };
}

/**
 * Values for a duplicate of `row`: everything except primary key columns, which stay undefined
 * so the server assigns them. Binary and cut values are left out too (they cannot be written back).
 */
export function duplicateValues(
  row: Cell[],
  columns: Column[],
  pkIndexes: number[],
  engine?: Engine,
): (Cell | undefined)[] {
  return row.map((v, c) => {
    if (pkIndexes.includes(c) || isBinaryColumn(columns[c], engine) || isTruncatedValue(v)) return undefined;
    return v;
  });
}
