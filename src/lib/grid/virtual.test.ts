import { describe, expect, it } from "vitest";
import {
  autoColumnWidths,
  displayValue,
  editBlockReason,
  isNumericColumn,
  isTruncatedValue,
  needsMore,
  rowCountLabel,
  totalHeight,
  visibleRange,
} from "./virtual";

describe("visibleRange", () => {
  it("covers the viewport plus overscan", () => {
    // Rows 10..14 are visible at 26px; overscan 8 on both sides.
    expect(visibleRange(260, 130, 26, 100000, 8)).toEqual({ start: 2, end: 23 });
  });

  it("clamps at both ends of the data", () => {
    expect(visibleRange(0, 130, 26, 100000, 8)).toEqual({ start: 0, end: 13 });
    expect(visibleRange(26 * 99990, 260, 26, 100000, 8)).toEqual({ start: 99982, end: 100000 });
    expect(visibleRange(1e9, 260, 26, 50, 8)).toEqual({ start: 50, end: 50 });
  });

  it("handles empty data and zero viewport", () => {
    expect(visibleRange(0, 500, 26, 0)).toEqual({ start: 0, end: 0 });
    expect(visibleRange(52, 0, 26, 100, 0)).toEqual({ start: 2, end: 2 });
  });

  it("keeps the DOM small at 1M rows", () => {
    const r = visibleRange(26 * 500000, 800, 26, 1_000_000, 10);
    expect(r.end - r.start).toBeLessThan(60);
    expect(totalHeight(1_000_000, 26)).toBe(26_000_000);
  });
});

describe("needsMore", () => {
  it("fires near the end of loaded rows unless the result is done", () => {
    expect(needsMore(450, 500, false, 100)).toBe(true);
    expect(needsMore(300, 500, false, 100)).toBe(false);
    expect(needsMore(500, 500, true, 100)).toBe(false);
  });
});

describe("columns", () => {
  it("sizes columns from the header and sampled rows within bounds", () => {
    const cols = [
      { name: "id", typeName: "int" },
      { name: "email", typeName: "text" },
      { name: "bio", typeName: "text" },
    ];
    const rows = [
      [1, "a@b.co", "x".repeat(500)],
      [22, "someone.long@example.com", null],
    ];
    const w = autoColumnWidths(cols, rows, { charWidth: 8, padding: 20, min: 60, max: 300 });
    expect(w[0]).toBeGreaterThanOrEqual(60);
    expect(w[1]).toBe(24 * 8 + 20);
    expect(w[2]).toBe(300);
  });

  it("fits the header (name plus type label) even when the values are short", () => {
    // F1: a header like "origin_airport  character varying" was cut to "or…".
    const cols = [
      { name: "origin_airport", typeName: "character varying" },
      { name: "id", typeName: "int" },
    ];
    const rows = [["JFK", 1]];
    const o = { charWidth: 8, padding: 20, min: 60, max: 420 };
    const w = autoColumnWidths(cols, rows, o);
    // Name and type text, the gap between them, the sort arrow and the cell padding.
    expect(w[0]).toBeGreaterThanOrEqual(("origin_airport".length + "character varying".length) * 8 * 0.85);
    const wide = autoColumnWidths([{ name: "x".repeat(200), typeName: "text" }], [["a"]], o);
    expect(wide[0]).toBe(420);
    const narrow = autoColumnWidths([{ name: "a", typeName: "" }], [["b"]], o);
    expect(narrow[0]).toBe(60);
    // Longer values still win over a short header.
    expect(autoColumnWidths([{ name: "a", typeName: "text" }], [["y".repeat(40)]], o)[0]).toBe(40 * 8 + 20);
  });

  it("detects numeric columns by type or by the first value", () => {
    expect(isNumericColumn({ name: "a", typeName: "BIGINT" }, [], 0)).toBe(true);
    expect(isNumericColumn({ name: "a", typeName: "" }, [[null], [3]], 0)).toBe(true);
    expect(isNumericColumn({ name: "a", typeName: "text" }, [["1"]], 0)).toBe(false);
  });

  it("marks values at the 64 KiB cut", () => {
    expect(isTruncatedValue("x".repeat(65536))).toBe(true);
    expect(isTruncatedValue("x".repeat(10))).toBe(false);
    expect(isTruncatedValue(null)).toBe(false);
  });

  it("measures the cut in UTF-8 bytes, so multi-byte values are caught (JD-S1)", () => {
    expect(isTruncatedValue("日".repeat(21845))).toBe(true); // 65535 bytes, 21845 UTF-16 units
    expect(isTruncatedValue("日".repeat(21000))).toBe(false); // 63000 bytes
    expect(isTruncatedValue("😀".repeat(16383))).toBe(true); // 65532 bytes in surrogate pairs
    expect(isTruncatedValue("é".repeat(32766))).toBe(true); // 65532 bytes
  });
});

describe("displayValue (F2)", () => {
  it("drops the ISO T separator for date-time types and keeps fraction and offset", () => {
    expect(displayValue("2026-12-05T01:10:44", "timestamp")).toBe("2026-12-05 01:10:44");
    expect(displayValue("2026-12-05T01:10:44.123456", "DATETIME")).toBe("2026-12-05 01:10:44.123456");
    expect(displayValue("2026-12-05T01:10:44.5+02:00", "timestamp with time zone")).toBe("2026-12-05 01:10:44.5+02:00");
    expect(displayValue("2026-12-05T01:10:44Z", "timestamptz")).toBe("2026-12-05 01:10:44Z");
  });

  it("leaves dates, times, other types, null and non-ISO text alone", () => {
    expect(displayValue("2026-12-05", "date")).toBe("2026-12-05");
    expect(displayValue("01:10:44", "time")).toBe("01:10:44");
    // A text column that merely holds an ISO string keeps it as stored.
    expect(displayValue("2026-12-05T01:10:44", "text")).toBe("2026-12-05T01:10:44");
    expect(displayValue("not-a-dateTime", "timestamp")).toBe("not-a-dateTime");
    expect(displayValue(null, "timestamp")).toBe("");
    expect(displayValue(42, "int")).toBe("42");
  });
});

describe("rowCountLabel (F3)", () => {
  it("shows N rows when done and N+ rows while more remain", () => {
    expect(rowCountLabel(1500, true)).toBe("1,500 rows");
    expect(rowCountLabel(1500, false)).toBe("1,500+ rows");
    expect(rowCountLabel(1, true)).toBe("1 row");
    expect(rowCountLabel(0, true)).toBe("0 rows");
  });
});

describe("editBlockReason binary-like columns (R2-5)", () => {
  const col = (typeName: string) => ({ name: "c", typeName });
  it.each(["BIT", "bit(8)", "GEOMETRY", "POINT", "LINESTRING", "POLYGON", "MULTIPOINT", "MULTILINESTRING", "MULTIPOLYGON", "GEOMETRYCOLLECTION", "BLOB", "varbinary", "bytea"])(
    "blocks %s",
    (t) => {
      expect(editBlockReason(col(t), "0x01", false)).toMatch(/cannot be edited/);
    },
  );
  it("blocks a hex-string value in a SQLite column with an empty or non-text declared type", () => {
    expect(editBlockReason(col(""), "0xDEADBEEF", false)).toMatch(/cannot be edited/);
    expect(editBlockReason(col("NUMERIC"), "0xDEADBEEF", false)).toMatch(/cannot be edited/);
  });
  it("keeps text columns and ordinary values editable", () => {
    expect(editBlockReason(col("TEXT"), "0xDEADBEEF", false)).toBeNull();
    expect(editBlockReason(col("varchar(20)"), "0x41", false)).toBeNull();
    expect(editBlockReason(col(""), "hello", false)).toBeNull();
    expect(editBlockReason(col("integer"), 5, false)).toBeNull();
    expect(editBlockReason(col("int"), null, false)).toBeNull();
  });
});

describe("binary-like types depend on the engine (F-3)", () => {
  const col = (typeName: string) => ({ name: "c", typeName });

  it("BIT and spatial types are binary on MySQL and MariaDB only", () => {
    for (const t of ["bit(8)", "geometry", "point", "linestring", "polygon"]) {
      expect(editBlockReason(col(t), "0x01", false, "mysql")).toMatch(/cannot be edited/);
      expect(editBlockReason(col(t), "0x01", false, "mariadb")).toMatch(/cannot be edited/);
    }
  });

  it("stay editable on Postgres, where they are rendered as text", () => {
    expect(editBlockReason(col("bit(3)"), "101", false, "postgres")).toBeNull();
    expect(editBlockReason(col("point"), "(1,2)", false, "postgres")).toBeNull();
    expect(editBlockReason(col("polygon"), "((0,0),(1,1))", false, "postgres")).toBeNull();
  });

  it("blob, binary and bytea are binary everywhere; the untyped-column rule still applies on SQLite", () => {
    for (const e of ["mysql", "postgres", "sqlite"] as const) {
      expect(editBlockReason(col("bytea"), "0x01", false, e)).toMatch(/cannot be edited/);
      expect(editBlockReason(col("BLOB"), "0x01", false, e)).toMatch(/cannot be edited/);
    }
    expect(editBlockReason(col(""), "0xDEADBEEF", false, "sqlite")).toMatch(/cannot be edited/);
    expect(editBlockReason(col("TEXT"), "0xDEADBEEF", false, "sqlite")).toBeNull();
    expect(editBlockReason(col("bit(3)"), "5", false, "sqlite")).toBeNull();
  });
});
