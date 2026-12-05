/* T11 / S13: the results toolbar's pure rules (button states, navigation, fetch size, status line). */
import { beforeEach, describe, expect, it } from "vitest";
import type { Cell, Column } from "../api/types";
import {
  AUTO_REFRESH_OPTIONS,
  DEFAULT_FETCH_SIZE,
  FETCH_SIZE_KEY,
  MAX_FETCH_SIZE,
  duplicateValues,
  formatStatusLine,
  isReadQuery,
  loadFetchSize,
  navState,
  navTarget,
  normalizeFetchSize,
  rowActionStates,
  rowCountBadge,
  saveFetchSize,
  saveStates,
} from "./toolbarLogic";

const memory = () => {
  const m = new Map<string, string>();
  return { getItem: (k: string) => m.get(k) ?? null, setItem: (k: string, v: string) => void m.set(k, v), m };
};

describe("fetch size", () => {
  it("accepts integers in range, clamps out-of-range numbers and rejects non-numbers", () => {
    expect(normalizeFetchSize("200")).toBe(200);
    expect(normalizeFetchSize(" 1 ")).toBe(1);
    expect(normalizeFetchSize("0")).toBe(1);
    expect(normalizeFetchSize("-5")).toBe(1);
    expect(normalizeFetchSize("50000")).toBe(50_000);
    expect(normalizeFetchSize("999999")).toBe(MAX_FETCH_SIZE);
    expect(normalizeFetchSize("12.7")).toBe(12);
    expect(normalizeFetchSize("")).toBeNull();
    expect(normalizeFetchSize("abc")).toBeNull();
  });

  it("defaults to 500 and persists under natidb.fetchSize", () => {
    const s = memory();
    expect(FETCH_SIZE_KEY).toBe("natidb.fetchSize");
    expect(loadFetchSize(s)).toBe(DEFAULT_FETCH_SIZE);
    expect(DEFAULT_FETCH_SIZE).toBe(500);
    expect(saveFetchSize(250, s)).toBe(250);
    expect(s.m.get("natidb.fetchSize")).toBe("250");
    expect(loadFetchSize(s)).toBe(250);
    expect(saveFetchSize(10_000_000, s)).toBe(50_000);
    s.m.set(FETCH_SIZE_KEY, "garbage");
    expect(loadFetchSize(s)).toBe(500);
  });

  it("survives a storage that throws", () => {
    const bad = {
      getItem: () => {
        throw new Error("denied");
      },
      setItem: () => {
        throw new Error("denied");
      },
    };
    expect(loadFetchSize(bad)).toBe(500);
    expect(saveFetchSize(300, bad)).toBe(300);
  });
});

describe("navigation offsets", () => {
  const base = { offset: 0, loaded: 100, pageSize: 100, total: null as number | null, done: false };

  it("next continues after the loaded rows, previous goes back one page, first is 0", () => {
    expect(navTarget("next", base)).toBe(100);
    expect(navTarget("next", { ...base, offset: 300, loaded: 100 })).toBe(400);
    expect(navTarget("prev", { ...base, offset: 300 })).toBe(200);
    expect(navTarget("prev", { ...base, offset: 50 })).toBe(0);
    expect(navTarget("prev", base)).toBeNull();
    expect(navTarget("first", { ...base, offset: 300 })).toBe(0);
  });

  it("last needs the total and lands on the last page start", () => {
    expect(navTarget("last", base)).toBeNull();
    expect(navTarget("last", { ...base, total: 1050 })).toBe(1000);
    expect(navTarget("last", { ...base, total: 1000 })).toBe(900);
    expect(navTarget("last", { ...base, total: 0 })).toBe(0);
  });

  it("next is unavailable once the source is done", () => {
    expect(navTarget("next", { ...base, done: true })).toBeNull();
  });

  it("button states: first page of a long table", () => {
    const s = navState({ ...base, loading: false, busy: false, kind: "table" });
    expect(s.first.disabled).toBe(false);
    expect(s.prev.disabled).toBe(true);
    expect(s.next.disabled).toBe(false);
    expect(s.last.disabled).toBe(false);
    expect(s.fetchAll.disabled).toBe(false);
  });

  it("button states: everything loaded", () => {
    const s = navState({ ...base, done: true, loaded: 40, loading: false, busy: false, kind: "table" });
    expect(s.next.disabled).toBe(true);
    expect(s.last.disabled).toBe(true);
    expect(s.fetchAll.disabled).toBe(true);
  });

  it("button states: on the last page with a known total", () => {
    const s = navState({ ...base, offset: 1000, loaded: 50, total: 1050, done: true, loading: false, busy: false, kind: "table" });
    expect(s.prev.disabled).toBe(false);
    expect(s.last.disabled).toBe(true);
  });

  it("button states: busy disables every button", () => {
    const s = navState({ ...base, loading: false, busy: true, kind: "table" });
    for (const b of [s.first, s.prev, s.next, s.last, s.fetchAll]) expect(b.disabled).toBe(true);
  });

  it("query results only move forward: previous and last say why", () => {
    const s = navState({ ...base, offset: 0, loading: false, busy: false, kind: "sql" });
    expect(s.prev.disabled).toBe(true);
    expect(s.prev.reason).toMatch(/forward/);
    expect(s.last.disabled).toBe(true);
    expect(s.last.reason).toMatch(/forward/);
    expect(s.next.disabled).toBe(false);
    expect(s.first.disabled).toBe(false);
  });
});

describe("row count badge", () => {
  it("shows N when done and N+ while more remain, counting from the window start", () => {
    expect(rowCountBadge({ count: 200, offset: 0, done: true, total: null })).toEqual({ text: "200", canCalculate: false });
    expect(rowCountBadge({ count: 200, offset: 0, done: false, total: null })).toEqual({ text: "200+", canCalculate: true });
    expect(rowCountBadge({ count: 500, offset: 1000, done: false, total: null })).toEqual({ text: "1,500+", canCalculate: true });
  });

  it("shows the total once counted", () => {
    expect(rowCountBadge({ count: 500, offset: 0, done: false, total: 12_345 })).toEqual({ text: "12,345", canCalculate: false });
  });
});

describe("status line", () => {
  const at = new Date(2026, 11, 4, 20, 32, 16);

  it("matches DBeaver's wording", () => {
    expect(formatStatusLine({ kind: "fetched", rows: 200, totalMs: 498, fetchMs: 28, at })).toBe(
      "200 row(s) fetched - 0.498s (0.028s fetch), on 2026-12-04 at 20:32:16",
    );
  });

  it("pads dates and rounds to milliseconds", () => {
    expect(formatStatusLine({ kind: "fetched", rows: 0, totalMs: 1234.567, fetchMs: 0, at: new Date(2026, 0, 5, 3, 4, 5) })).toBe(
      "0 row(s) fetched - 1.235s (0.000s fetch), on 2026-01-05 at 03:04:05",
    );
  });

  it("statements without rows say affected and carry no fetch time", () => {
    expect(formatStatusLine({ kind: "affected", rows: 3, totalMs: 12 })).toBe("3 row(s) affected - 0.012s");
  });
});

describe("row actions", () => {
  const ok = { kind: "table" as const, editable: true, reason: null, selectedRows: 1, busy: false };

  it("are enabled on an editable table with a selected row", () => {
    const s = rowActionStates(ok);
    for (const b of [s.edit, s.add, s.duplicate, s.delete]) expect(b.disabled).toBe(false);
  });

  it("need a selection except add", () => {
    const s = rowActionStates({ ...ok, selectedRows: 0 });
    expect(s.add.disabled).toBe(false);
    for (const b of [s.edit, s.duplicate, s.delete]) {
      expect(b.disabled).toBe(true);
      expect(b.reason).toMatch(/Select/);
    }
  });

  it("edit and duplicate want exactly one row", () => {
    const s = rowActionStates({ ...ok, selectedRows: 3 });
    expect(s.edit.disabled).toBe(true);
    expect(s.duplicate.disabled).toBe(true);
    expect(s.delete.disabled).toBe(false);
  });

  it("carry the editability reason for read-only connections and tables without a primary key", () => {
    for (const reason of ["Read-only connection: editing is disabled.", "Read-only: this table has no primary key, so rows cannot be told apart."]) {
      const s = rowActionStates({ ...ok, editable: false, reason });
      for (const b of [s.edit, s.add, s.duplicate, s.delete]) {
        expect(b.disabled).toBe(true);
        expect(b.reason).toBe(reason);
      }
    }
  });

  it("are disabled for SQL results", () => {
    const s = rowActionStates({ ...ok, kind: "sql", editable: false, reason: null });
    for (const b of [s.edit, s.add, s.duplicate, s.delete]) {
      expect(b.disabled).toBe(true);
      expect(b.reason).toMatch(/query results/i);
    }
  });
});

describe("save and cancel", () => {
  it("are disabled with a reason while nothing is pending", () => {
    const s = saveStates({ pendingCount: 0, saving: false });
    expect(s.save).toEqual({ disabled: true, reason: "Nothing to save." });
    expect(s.cancel.disabled).toBe(true);
  });

  it("are enabled with pending changes and locked while saving", () => {
    expect(saveStates({ pendingCount: 2, saving: false })).toEqual({ save: { disabled: false }, cancel: { disabled: false } });
    expect(saveStates({ pendingCount: 2, saving: true }).save.disabled).toBe(true);
  });
});

describe("duplicate row", () => {
  const columns: Column[] = [
    { name: "id", typeName: "integer" },
    { name: "note", typeName: "text" },
    { name: "blob", typeName: "bytea" },
    { name: "tenant", typeName: "integer" },
  ];

  it("copies every value except primary key columns (left to the server default)", () => {
    const row: Cell[] = [7, "hello", "0xdead", null];
    expect(duplicateValues(row, columns, [0])).toEqual([undefined, "hello", undefined, null]);
  });

  it("keeps BIT and spatial values on Postgres, where they are text", () => {
    const cols: Column[] = [
      { name: "id", typeName: "integer" },
      { name: "flags", typeName: "bit(3)" },
    ];
    expect(duplicateValues([1, "101"], cols, [0], "postgres")).toEqual([undefined, "101"]);
    expect(duplicateValues([1, "0x05"], cols, [0], "mysql")).toEqual([undefined, undefined]);
  });

  it("leaves every column of a composite primary key out", () => {
    const row: Cell[] = [7, "x", "0x00", 9];
    expect(duplicateValues(row, columns, [0, 3])).toEqual([undefined, "x", undefined, undefined]);
  });
});

describe("auto-refresh options and statement kind", () => {
  it("offers Off, 5, 10, 30 and 60 seconds", () => {
    expect(AUTO_REFRESH_OPTIONS.map((o) => o.seconds)).toEqual([0, 5, 10, 30, 60]);
    expect(AUTO_REFRESH_OPTIONS[0].label).toBe("Off");
    expect(AUTO_REFRESH_OPTIONS[1].label).toBe("5 s");
  });

  it("only read statements may be re-run on a timer", () => {
    expect(isReadQuery("select * from t")).toBe(true);
    expect(isReadQuery("  -- note\n SELECT 1; select 2")).toBe(true);
    expect(isReadQuery("SHOW TABLES")).toBe(true);
    expect(isReadQuery("explain select 1")).toBe(true);
    expect(isReadQuery("delete from t")).toBe(false);
    expect(isReadQuery("select 1; delete from t")).toBe(false);
    expect(isReadQuery("with x as (delete from t returning *) select * from x")).toBe(false);
    expect(isReadQuery("")).toBe(false);
  });
});

beforeEach(() => undefined);
