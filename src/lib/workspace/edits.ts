/*
 * Pending changes of the table viewer (S11): edited cells, rows marked for deletion and new rows.
 * Plain TypeScript with a subscribe hook, so the grid and the edit bar re-render without deep
 * reactive state. Rows are identified by their index in the loaded result and carry the primary
 * key captured when they were first touched, so a reload never makes a change hit another row.
 */
import type { Cell, Column, ColumnValue, TableEdits, TableInfo } from "../api/types";

/** Whether two cells hold the same value; numbers and their text form count as equal. */
function same(a: Cell | undefined, b: Cell | undefined): boolean {
  if (a === null || b === null) return a === b;
  if (a === undefined || b === undefined) return a === b;
  return a === b || String(a) === String(b);
}

interface RowChange {
  key: ColumnValue[];
  cells: Map<number, Cell>;
}

export class PendingEdits {
  private updates = new Map<number, RowChange>();
  private deletes = new Map<number, ColumnValue[]>();
  /** New rows, one value per result column; undefined leaves the column to its server default. */
  newRows: (Cell | undefined)[][] = [];
  private listeners = new Set<() => void>();

  /**
   * `pkIndexes` are the primary key columns' positions in `columns`. `editable` is an optional
   * per-column mask (script results: only plain table columns can be edited); null allows all.
   */
  constructor(
    readonly columns: Column[],
    readonly pkIndexes: number[],
    readonly editable: boolean[] | null = null,
  ) {}

  /** Whether result column `c` may be edited. */
  canEdit(c: number): boolean {
    return this.editable ? !!this.editable[c] : true;
  }

  subscribe(fn: () => void): () => void {
    this.listeners.add(fn);
    return () => this.listeners.delete(fn);
  }

  private changed(): void {
    for (const fn of [...this.listeners]) fn();
  }

  private keyOf(row: Cell[]): ColumnValue[] {
    return this.pkIndexes.map((i) => ({ column: this.columns[i].name, value: row[i] }));
  }

  /** The value to show for a loaded cell: the pending one when it was edited. */
  valueAt(r: number, c: number, original: Cell): Cell {
    const change = this.updates.get(r);
    return change?.cells.has(c) ? (change.cells.get(c) as Cell) : original;
  }

  isChanged(r: number, c: number): boolean {
    return !!this.updates.get(r)?.cells.has(c);
  }

  isDeleted(r: number): boolean {
    return this.deletes.has(r);
  }

  /** Sets a loaded cell; setting it back to the original value removes the change. */
  setCell(r: number, c: number, value: Cell, row: Cell[]): void {
    // A column that is not a plain table column (script results) is never written.
    if (!this.canEdit(c)) return;
    let change = this.updates.get(r);
    if (same(value, row[c])) {
      change?.cells.delete(c);
      if (change && change.cells.size === 0) this.updates.delete(r);
    } else {
      if (!change) this.updates.set(r, (change = { key: this.keyOf(row), cells: new Map() }));
      change.cells.set(c, value);
    }
    this.changed();
  }

  /** Marks rows for deletion, or unmarks them when every one of them is already marked. */
  toggleDelete(rows: number[], rowAt: (r: number) => Cell[]): void {
    const allMarked = rows.length > 0 && rows.every((r) => this.deletes.has(r));
    for (const r of rows) {
      if (allMarked) this.deletes.delete(r);
      else if (!this.deletes.has(r)) this.deletes.set(r, this.keyOf(rowAt(r)));
    }
    this.changed();
  }

  addRow(): number {
    this.newRows.push(new Array<Cell | undefined>(this.columns.length).fill(undefined));
    this.changed();
    return this.newRows.length - 1;
  }

  /** Appends a new row pre-filled with `values` (undefined leaves a column to its default). */
  addRowWith(values: (Cell | undefined)[]): number {
    this.newRows.push(this.columns.map((_, c) => values[c]));
    this.changed();
    return this.newRows.length - 1;
  }

  /**
   * Re-points the pending updates and deletes at the rows of a reloaded result, matching them by
   * primary key (row positions shift after a partial save). A change whose row is no longer
   * loaded stays pending, parked under a negative index: it is still saved, just not shown.
   */
  rebase(rows: Cell[][]): void {
    const keyText = (values: Cell[]) => JSON.stringify(values.map((v) => (v === null || v === undefined ? null : String(v))));
    const position = new Map<string, number>();
    rows.forEach((row, i) => position.set(keyText(this.pkIndexes.map((c) => row[c])), i));
    let parked = -1;
    const move = <T,>(from: Map<number, T>, keyOf: (v: T) => ColumnValue[]): Map<number, T> => {
      const to = new Map<number, T>();
      for (const [, v] of from) to.set(position.get(keyText(keyOf(v).map((k) => k.value))) ?? parked--, v);
      return to;
    };
    this.updates = move(this.updates, (ch) => ch.key);
    this.deletes = move(this.deletes, (key) => key);
    this.changed();
  }

  /**
   * Forgets the first `n` statements of `build()` (updates by row, then inserts, then deletes):
   * they were already saved by a non-transactional engine. The failed edit and every later one
   * stay pending. Returns how many changes (as counted by `count`) were dropped.
   */
  dropApplied(n: number): number {
    const before = this.count;
    let left = n;
    for (const r of [...this.updates.keys()].filter((r) => !this.deletes.has(r)).sort((a, b) => a - b)) {
      if (left-- <= 0) break;
      this.updates.delete(r);
    }
    const inserts = Math.min(Math.max(left, 0), this.newRows.length);
    this.newRows.splice(0, inserts);
    left -= inserts;
    for (const r of [...this.deletes.keys()].sort((a, b) => a - b)) {
      if (left-- <= 0) break;
      this.deletes.delete(r);
    }
    this.changed();
    return before - this.count;
  }

  setNewCell(i: number, c: number, value: Cell | undefined): void {
    if (!this.newRows[i]) return;
    this.newRows[i][c] = value;
    this.changed();
  }

  removeNewRow(i: number): void {
    this.newRows.splice(i, 1);
    this.changed();
  }

  /** Number of pending changes: edited cells (of rows not being deleted), deleted rows, new rows. */
  get count(): number {
    let n = this.deletes.size + this.newRows.length;
    for (const [r, change] of this.updates) if (!this.deletes.has(r)) n += change.cells.size;
    return n;
  }

  clear(): void {
    this.updates.clear();
    this.deletes.clear();
    this.newRows = [];
    this.changed();
  }

  /** The payload of `apply_table_edits`. */
  build(): TableEdits {
    const updates = [...this.updates]
      .filter(([r]) => !this.deletes.has(r))
      .sort(([a], [b]) => a - b)
      .map(([, ch]) => ({
        key: ch.key,
        set: [...ch.cells]
          .sort(([a], [b]) => a - b)
          .map(([c, value]) => ({ column: this.columns[c].name, value })),
      }));
    const inserts = this.newRows.map((row) => ({
      values: row.flatMap((value, c) => (value === undefined ? [] : [{ column: this.columns[c].name, value }])),
    }));
    const deletes = [...this.deletes].sort(([a], [b]) => a - b).map(([, key]) => ({ key }));
    return { updates, inserts, deletes };
  }
}

export interface Editability {
  editable: boolean;
  pkIndexes: number[];
  /** Why the grid is read-only; null when editable. */
  reason: string | null;
  /** Per result column: may it be edited? Null when every column can (a table tab). */
  editableColumns?: boolean[] | null;
  /** Result column names spelled as the table spells them; set only with a column map. */
  columnNames?: string[] | null;
}

/**
 * Decides whether a table's result can be edited and where its primary key sits in the result.
 * `mapped` (script results) names the table column behind each result column, null where there is
 * none; then only mapped columns are editable and the key is looked up through the map.
 */
export function editability(
  info: TableInfo | null,
  columns: Column[],
  readOnly: boolean,
  mapped?: (string | null)[],
): Editability {
  const no = (reason: string): Editability => ({ editable: false, pkIndexes: [], reason });
  if (readOnly) return no("Read-only connection: editing is disabled.");
  if (!info) return no("Read-only: table details are not available.");
  const pk = info.columns.filter((c) => c.primaryKey).map((c) => c.name);
  if (pk.length === 0) return no("Read-only: this table has no primary key, so rows cannot be told apart.");
  if (!mapped) {
    const pkIndexes = pk.map((name) => columns.findIndex((c) => c.name === name));
    if (pkIndexes.includes(-1)) return no("Read-only: the result does not include every primary key column.");
    return { editable: true, pkIndexes, reason: null };
  }
  const resolved = columns.map((_, i) => {
    const want = mapped[i]?.toLowerCase();
    return want ? (info.columns.find((c) => c.name.toLowerCase() === want)?.name ?? null) : null;
  });
  const pkIndexes = pk.map((name) => resolved.indexOf(name));
  if (pkIndexes.includes(-1)) return no("Read-only: the result does not include every primary key column.");
  return {
    editable: true,
    pkIndexes,
    reason: null,
    editableColumns: resolved.map((n) => n !== null),
    columnNames: resolved.map((n, i) => n ?? columns[i].name),
  };
}
