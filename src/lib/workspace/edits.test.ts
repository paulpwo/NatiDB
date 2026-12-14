import { describe, expect, it } from "vitest";
import type { Cell, Column, TableInfo } from "../api/types";
import { PendingEdits, editability } from "./edits";

const columns: Column[] = [
  { name: "id", typeName: "int" },
  { name: "note", typeName: "text" },
  { name: "qty", typeName: "int" },
];
const rows: Cell[][] = [
  [1, "one", 10],
  [2, "two", null],
  [3, "three", 30],
];

const fresh = () => new PendingEdits(columns, [0]);

describe("PendingEdits cells", () => {
  it("records a changed cell with the row's primary key and shows it instead of the original", () => {
    const p = fresh();
    p.setCell(1, 1, "TWO", rows[1]);
    expect(p.valueAt(1, 1, "two")).toBe("TWO");
    expect(p.valueAt(1, 2, null)).toBeNull();
    expect(p.isChanged(1, 1)).toBe(true);
    expect(p.isChanged(1, 2)).toBe(false);
    expect(p.count).toBe(1);
    expect(p.build()).toEqual({
      updates: [{ key: [{ column: "id", value: 2 }], set: [{ column: "note", value: "TWO" }] }],
      inserts: [],
      deletes: [],
    });
  });

  it("drops the change when the value is set back to the original (number vs text compare equal)", () => {
    const p = fresh();
    p.setCell(0, 2, "11", rows[0]);
    expect(p.count).toBe(1);
    p.setCell(0, 2, "10", rows[0]);
    expect(p.count).toBe(0);
    expect(p.build()).toEqual({ updates: [], inserts: [], deletes: [] });
    // NULL is not the text "null" and not an empty string.
    p.setCell(1, 2, null, rows[1]);
    expect(p.count).toBe(0);
    p.setCell(1, 2, "", rows[1]);
    expect(p.count).toBe(1);
  });

  it("groups several cells of one row into one update", () => {
    const p = fresh();
    p.setCell(0, 1, "x", rows[0]);
    p.setCell(0, 2, null, rows[0]);
    expect(p.count).toBe(2);
    const b = p.build();
    expect(b.updates).toHaveLength(1);
    expect(b.updates[0].set).toEqual([
      { column: "note", value: "x" },
      { column: "qty", value: null },
    ]);
  });
});

describe("PendingEdits deletes and inserts", () => {
  it("toggles deletion for a set of rows and lets a delete win over edits of that row", () => {
    const p = fresh();
    p.setCell(0, 1, "x", rows[0]);
    p.toggleDelete([0, 2], (r) => rows[r]);
    expect(p.isDeleted(0) && p.isDeleted(2) && !p.isDeleted(1)).toBe(true);
    const b = p.build();
    expect(b.updates).toEqual([]);
    expect(b.deletes).toEqual([
      { key: [{ column: "id", value: 1 }] },
      { key: [{ column: "id", value: 3 }] },
    ]);
    p.toggleDelete([0, 2], (r) => rows[r]);
    expect(p.isDeleted(0)).toBe(false);
    expect(p.build().updates).toHaveLength(1);
  });

  it("adds, fills and removes new rows; empty cells fall back to the server default", () => {
    const p = fresh();
    const i = p.addRow();
    expect(p.newRows).toHaveLength(1);
    p.setNewCell(i, 1, "hello");
    p.setNewCell(i, 2, null);
    expect(p.build().inserts).toEqual([
      {
        values: [
          { column: "note", value: "hello" },
          { column: "qty", value: null },
        ],
      },
    ]);
    // Clearing a cell (undefined) omits the column again.
    p.setNewCell(i, 2, undefined);
    expect(p.build().inserts[0].values).toEqual([{ column: "note", value: "hello" }]);
    expect(p.count).toBe(1);
    p.removeNewRow(i);
    expect(p.newRows).toHaveLength(0);
    expect(p.count).toBe(0);
  });

  it("counts cells, deleted rows and new rows, and clear resets everything", () => {
    const p = fresh();
    p.setCell(0, 1, "a", rows[0]);
    p.setCell(0, 2, 1, rows[0]);
    p.toggleDelete([1], (r) => rows[r]);
    p.addRow();
    expect(p.count).toBe(4);
    p.clear();
    expect(p.count).toBe(0);
    expect(p.newRows).toHaveLength(0);
  });

  it("notifies subscribers on every change until they unsubscribe", () => {
    const p = fresh();
    let n = 0;
    const off = p.subscribe(() => n++);
    p.setCell(0, 1, "a", rows[0]);
    p.addRow();
    p.clear();
    expect(n).toBe(3);
    off();
    p.addRow();
    expect(n).toBe(3);
  });
});

const info = (pk: string[]): TableInfo => ({
  object: { database: null, schema: null, name: "t" },
  columns: columns.map((c) => ({
    name: c.name,
    typeName: c.typeName,
    nullable: true,
    default: null,
    primaryKey: pk.includes(c.name),
    comment: null,
  })),
  indexes: [],
  rowEstimate: null,
  ddl: null,
});

describe("editability", () => {
  it("is editable with a primary key present in the result", () => {
    expect(editability(info(["id"]), columns, false)).toEqual({ editable: true, pkIndexes: [0], reason: null });
    expect(editability(info(["id", "qty"]), columns, false).pkIndexes).toEqual([0, 2]);
  });

  it("is read-only with a hint for read-only connections, no primary key, or a hidden key column", () => {
    const ro = editability(info(["id"]), columns, true);
    expect(ro.editable).toBe(false);
    expect(ro.reason).toMatch(/read-only connection/i);
    const nopk = editability(info([]), columns, false);
    expect(nopk.editable).toBe(false);
    expect(nopk.reason).toMatch(/no primary key/i);
    const hidden = editability(info(["id"]), [columns[1], columns[2]], false);
    expect(hidden.editable).toBe(false);
    expect(hidden.reason).toMatch(/primary key column/i);
    expect(editability(null, columns, false).editable).toBe(false);
  });
});

describe("addRowWith and dropApplied (T11)", () => {
  const cols = [
    { name: "id", typeName: "integer" },
    { name: "note", typeName: "text" },
  ];
  const rowsData: Cell[][] = [
    [1, "a"],
    [2, "b"],
    [3, "c"],
  ];

  it("addRowWith pre-fills a new row and leaves undefined columns to their default", () => {
    const p = new PendingEdits(cols, [0]);
    const i = p.addRowWith([undefined, "copy"]);
    expect(p.newRows[i]).toEqual([undefined, "copy"]);
    expect(p.build().inserts).toEqual([{ values: [{ column: "note", value: "copy" }] }]);
  });

  it("dropApplied forgets the first n statements in build order and keeps the rest pending", () => {
    const p = new PendingEdits(cols, [0]);
    p.setCell(0, 1, "A", rowsData[0]);
    p.setCell(1, 1, "B", rowsData[1]);
    p.addRowWith([undefined, "new"]);
    p.toggleDelete([2], (r) => rowsData[r]);
    expect(p.build().updates).toHaveLength(2);
    // Statements: update row 0, update row 1, insert, delete row 2. The third one failed.
    const dropped = p.dropApplied(2);
    expect(dropped).toBe(2);
    expect(p.count).toBe(2);
    expect(p.isChanged(0, 1)).toBe(false);
    expect(p.isChanged(1, 1)).toBe(false);
    expect(p.newRows).toHaveLength(1);
    expect(p.isDeleted(2)).toBe(true);
    expect(p.dropApplied(2)).toBe(2);
    expect(p.count).toBe(0);
  });

  it("rebase re-points pending changes at the reloaded rows by primary key", () => {
    const p = new PendingEdits(cols, [0]);
    p.setCell(2, 1, "C", rowsData[2]);
    p.toggleDelete([1], (r) => rowsData[r]);
    // Row 0 was saved and is gone: every remaining row moved up by one.
    p.rebase([rowsData[1], rowsData[2]]);
    expect(p.isChanged(1, 1)).toBe(true);
    expect(p.isDeleted(0)).toBe(true);
    expect(p.build().updates[0].key).toEqual([{ column: "id", value: 3 }]);
    expect(p.count).toBe(2);
  });

  it("rebase keeps a change whose row is no longer loaded", () => {
    const p = new PendingEdits(cols, [0]);
    p.setCell(2, 1, "C", rowsData[2]);
    p.rebase([rowsData[0]]);
    expect(p.count).toBe(1);
    expect(p.isChanged(2, 1)).toBe(false);
    expect(p.build().updates).toHaveLength(1);
  });

  it("counts changes, not statements: a two-cell update drops two changes", () => {
    const p = new PendingEdits(cols, [0]);
    p.setCell(0, 0, 10, rowsData[0]);
    p.setCell(0, 1, "z", rowsData[0]);
    expect(p.dropApplied(1)).toBe(2);
    expect(p.count).toBe(0);
  });
});

describe("per-column editability (script results)", () => {
  const info: TableInfo = {
    object: { database: null, schema: null, name: "t" },
    columns: [
      { name: "id", typeName: "int", nullable: false, default: null, primaryKey: true, comment: null },
      { name: "Note", typeName: "text", nullable: true, default: null, primaryKey: false, comment: null },
    ],
    indexes: [],
    rowEstimate: null,
    ddl: null,
  };
  const result: Column[] = [
    { name: "id", typeName: "int" },
    { name: "n", typeName: "text" },
    { name: "note", typeName: "text" },
  ];

  it("without a column map a table result keeps its old behavior: every column editable, no mask", () => {
    const e = editability(info, [result[0], { name: "Note", typeName: "text" }], false);
    expect(e).toMatchObject({ editable: true, pkIndexes: [0], reason: null });
    expect(e.editableColumns ?? null).toBeNull();
    expect(new PendingEdits(result, [0]).canEdit(1)).toBe(true);
  });

  it("with a map, only mapped table columns are editable and names resolve to the table's spelling", () => {
    const e = editability(info, result, false, ["id", null, "NOTE"]);
    expect(e.editable).toBe(true);
    expect(e.pkIndexes).toEqual([0]);
    expect(e.editableColumns).toEqual([true, false, true]);
    expect(e.columnNames).toEqual(["id", "n", "Note"]);
  });

  it("a column that is not in the table is not editable", () => {
    expect(editability(info, result, false, ["id", null, "ghost"]).editableColumns).toEqual([true, false, false]);
  });

  it("stays read-only when the map leaves the primary key out", () => {
    const e = editability(info, result, false, [null, null, "Note"]);
    expect(e.editable).toBe(false);
    expect(e.reason).toMatch(/primary key/);
  });

  it("PendingEdits.canEdit follows the mask and build uses the given names", () => {
    const named = result.map((c, i) => ({ ...c, name: ["id", "n", "Note"][i] }));
    const p = new PendingEdits(named, [0], [true, false, true]);
    expect(p.canEdit(0)).toBe(true);
    expect(p.canEdit(1)).toBe(false);
    p.setCell(0, 2, "x", [1, "a", "b"]);
    expect(p.build().updates[0].set).toEqual([{ column: "Note", value: "x" }]);
  });
});

describe("setCell on a column that cannot be edited", () => {
  it("is a no-op: nothing is pending and a record-view or shortcut edit cannot write the wrong column", () => {
    const p = new PendingEdits(
      [
        { name: "id", typeName: "int" },
        { name: "b", typeName: "text" },
      ],
      [0],
      [true, false],
    );
    p.setCell(0, 1, "x", [1, "orig"]);
    expect(p.count).toBe(0);
    expect(p.build().updates).toEqual([]);
    p.setCell(0, 0, 5, [1, "orig"]);
    expect(p.count).toBe(1);
  });
});
