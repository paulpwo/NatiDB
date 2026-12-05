/* CSV and JSON serialization of a result, and TSV for clipboard ranges. */
import type { Cell, Column } from "../api/types";

function csvField(v: Cell | undefined): string {
  if (v === null || v === undefined) return "";
  const s = typeof v === "string" ? v : String(v);
  return /[",\r\n]/.test(s) || s !== s.trim() ? '"' + s.replace(/"/g, '""') + '"' : s;
}

/** CSV header line, CRLF-terminated. */
export function csvHeader(columns: Column[]): string {
  return columns.map((c) => csvField(c.name)).join(",") + "\r\n";
}

/** CSV data lines of a chunk of rows; chunks concatenate into one valid file. */
export function csvRows(rows: Cell[][]): string {
  let out = "";
  for (const row of rows) out += row.map(csvField).join(",") + "\r\n";
  return out;
}

/** RFC 4180: CRLF line ends, quotes doubled, NULL as an empty field. */
export function toCsv(columns: Column[], rows: Cell[][]): string {
  return csvHeader(columns) + csvRows(rows);
}

/** Keys of the JSON objects; repeated column names get a numeric suffix. */
export function uniqueKeys(columns: Column[]): string[] {
  const seen = new Map<string, number>();
  return columns.map((c) => {
    const n = (seen.get(c.name) ?? 0) + 1;
    seen.set(c.name, n);
    return n === 1 ? c.name : `${c.name}_${n}`;
  });
}

/**
 * Incremental JSON array writer: `chunk` for each batch of rows, then `end`. Output is identical
 * to toJson over all rows, however they are split.
 */
export class JsonArrayWriter {
  private readonly keys: string[];
  private any = false;

  constructor(columns: Column[]) {
    this.keys = uniqueKeys(columns).map((k) => JSON.stringify(k));
  }

  chunk(rows: Cell[][]): string {
    if (rows.length === 0) return "";
    const lines = rows.map(
      (row) => "  {" + this.keys.map((k, i) => `${k}: ${JSON.stringify(row[i] ?? null)}`).join(", ") + "}",
    );
    const text = (this.any ? ",\n" : "[\n") + lines.join(",\n");
    this.any = true;
    return text;
  }

  end(): string {
    return this.any ? "\n]\n" : "[]\n";
  }
}

/** Array of objects, one row per line so large exports stay diff- and grep-friendly. */
export function toJson(columns: Column[], rows: Cell[][]): string {
  const w = new JsonArrayWriter(columns);
  return w.chunk(rows) + w.end();
}

function tsvField(v: Cell | undefined): string {
  if (v === null || v === undefined) return "";
  const s = typeof v === "string" ? v : String(v);
  return /[\t\n\r"]/.test(s) ? '"' + s.replace(/"/g, '""') + '"' : s;
}

export interface CellRange {
  r1: number;
  c1: number;
  r2: number;
  c2: number;
}

export function normalizeRange(a: CellRange): CellRange {
  return {
    r1: Math.min(a.r1, a.r2),
    r2: Math.max(a.r1, a.r2),
    c1: Math.min(a.c1, a.c2),
    c2: Math.max(a.c1, a.c2),
  };
}

/** Tab-separated text of a cell range, ready for spreadsheets. */
export function rangeToTsv(rows: Cell[][], range: CellRange): string {
  const { r1, r2, c1, c2 } = normalizeRange(range);
  const lines: string[] = [];
  for (let r = r1; r <= Math.min(r2, rows.length - 1); r++) {
    const cells: string[] = [];
    for (let c = c1; c <= c2; c++) cells.push(tsvField(rows[r][c]));
    lines.push(cells.join("\t"));
  }
  return lines.join("\n");
}
