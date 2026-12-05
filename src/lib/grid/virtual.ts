/* Pure math for the virtualized grid: visible window, fetch trigger, column sizing. */
import type { Cell, Column, Engine } from "../api/types";

export interface Range {
  start: number;
  /** Exclusive. */
  end: number;
}

export function totalHeight(rowCount: number, rowHeight: number): number {
  return rowCount * rowHeight;
}

/** Rows to put in the DOM: the viewport plus `overscan` rows on both sides, clamped to the data. */
export function visibleRange(
  scrollTop: number,
  viewportHeight: number,
  rowHeight: number,
  rowCount: number,
  overscan = 8,
): Range {
  if (rowCount <= 0 || rowHeight <= 0) return { start: 0, end: 0 };
  const top = Math.max(0, scrollTop);
  const first = Math.floor(top / rowHeight);
  const last = Math.ceil((top + Math.max(0, viewportHeight)) / rowHeight);
  return {
    start: Math.max(0, Math.min(rowCount, first - overscan)),
    end: Math.min(rowCount, Math.max(first, last) + overscan),
  };
}

/** True when the window reaches the last `threshold` loaded rows and more can be fetched. */
export function needsMore(end: number, loaded: number, done: boolean, threshold = 100): boolean {
  return !done && end >= loaded - threshold;
}

const NUMERIC_TYPE = /(int|serial|dec|numeric|number|float|double|real|money)/i;

export function isNumericColumn(col: Column, rows: Cell[][], index: number): boolean {
  if (NUMERIC_TYPE.test(col.typeName)) return true;
  for (let r = 0; r < Math.min(rows.length, 50); r++) {
    const v = rows[r][index];
    if (v !== null && v !== undefined) return typeof v === "number";
  }
  return false;
}

export function cellText(v: Cell | undefined): string {
  if (v === null || v === undefined) return "";
  return typeof v === "string" ? v : String(v);
}

export interface WidthOptions {
  charWidth?: number;
  padding?: number;
  min?: number;
  max?: number;
  sample?: number;
}

/** Room the header needs: name, the smaller type label with its gap, and the sort arrow. */
function headerWidth(c: Column, charWidth: number, padding: number): number {
  const type = c.typeName ? c.typeName.length * charWidth * 0.85 + 6 : 0;
  return c.name.length * charWidth + type + 18 + padding;
}

/** Column widths in px: the wider of the header and the first rows of the first page. */
export function autoColumnWidths(columns: Column[], rows: Cell[][], o: WidthOptions = {}): number[] {
  const { charWidth = 7.8, padding = 28, min = 72, max = 420, sample = 60 } = o;
  return columns.map((c, i) => {
    let chars = 0;
    const limit = Math.min(rows.length, sample);
    for (let r = 0; r < limit; r++) {
      const v = rows[r][i];
      const len = v === null || v === undefined ? 4 : Math.min(cellText(v).length, 80);
      if (len > chars) chars = len;
    }
    const wanted = Math.max(headerWidth(c, charWidth, padding), chars * charWidth + padding);
    return Math.round(Math.min(max, Math.max(min, wanted)));
  });
}

export type DateFormat = "iso-space" | "iso-t" | "locale";

const DATE_TIME_TYPE = /(timestamp|datetime)/i;
const ISO_DATE_TIME = /^(\d{4}-\d{2}-\d{2})T(?=\d{2}:)/;

/**
 * Cell text for display. By default date-time columns drop the ISO "T" separator
 * ("2026-12-05 01:10:44"; fraction and offset stay); "iso-t" keeps the raw text and "locale"
 * uses the user's locale (unparseable text is shown as ISO with a space). Copies and exports
 * use the raw value, not this.
 */
export function displayValue(v: Cell | undefined, typeName: string, dateFormat: DateFormat = "iso-space"): string {
  const s = cellText(v);
  if (typeof v !== "string" || !DATE_TIME_TYPE.test(typeName) || dateFormat === "iso-t") return s;
  if (dateFormat === "locale") {
    const d = new Date(s);
    if (!Number.isNaN(d.getTime())) return d.toLocaleString();
  }
  return s.replace(ISO_DATE_TIME, "$1 ");
}

/** Status line count: exact when the result is done, "N+" while more pages remain. */
export function rowCountLabel(count: number, done: boolean): string {
  return `${count.toLocaleString("en-US")}${done ? "" : "+"} row${count === 1 && done ? "" : "s"}`;
}

/** The backend cuts string values at 64 KiB of UTF-8 (on a character boundary). */
export const TRUNCATED_BYTES = 64 * 1024;
/** A cut at a character boundary can leave up to 3 bytes short of the limit. */
const TRUNCATED_MIN_BYTES = TRUNCATED_BYTES - 4;
/** A page that reported a cut makes cells above this size untrustworthy for editing. */
export const LONG_CELL_BYTES = 8 * 1024;

/** UTF-8 byte length of a string, without allocating for short strings. */
export function utf8Length(s: string): number {
  let bytes = 0;
  for (let i = 0; i < s.length; i++) {
    const c = s.charCodeAt(i);
    if (c < 0x80) bytes += 1;
    else if (c < 0x800) bytes += 2;
    else if (c >= 0xd800 && c <= 0xdbff && i + 1 < s.length && (s.charCodeAt(i + 1) & 0xfc00) === 0xdc00) {
      bytes += 4;
      i++;
    } else bytes += 3;
  }
  return bytes;
}

/** True for values that look cut at 64 KiB; measured in bytes because the backend cuts bytes. */
export function isTruncatedValue(v: Cell | undefined): boolean {
  // At most 3 bytes per UTF-16 unit, so shorter strings cannot reach the limit.
  if (typeof v !== "string" || v.length * 3 < TRUNCATED_MIN_BYTES) return false;
  return utf8Length(v) >= TRUNCATED_MIN_BYTES;
}

const BINARY_TYPE = /(blob|binary|bytea)/i;
const MYSQL_BINARY_TYPE = /(^bit\b|geometry|point|linestring|polygon)/i;

/**
 * Binary, blob and bytea columns arrive as "0x..." text that cannot be written back faithfully.
 * MySQL/MariaDB BIT and spatial types do too, but on Postgres (text-rendered BIT, POINT, POLYGON)
 * and SQLite they are plain text and stay editable. Without an engine the check is conservative.
 */
export function isBinaryColumn(col: Column | undefined, engine?: Engine): boolean {
  if (!col) return false;
  const type = col.typeName.trim();
  if (BINARY_TYPE.test(type)) return true;
  const mysqlLike = engine === undefined || engine === "mysql" || engine === "mariadb";
  return mysqlLike && MYSQL_BINARY_TYPE.test(type);
}

/** Declared types whose values are really text (SQLite affinity rule plus common text-like types). */
const TEXT_TYPE = /(char|clob|text|string|enum|json|uuid|xml|name)/i;

/**
 * SQLite BLOB values can sit in a column with no declared type (or a non-text one) and arrive as
 * "0x..." hex; writing that text back would replace the bytes with a string.
 */
function looksLikeUntypedBlob(col: Column | undefined, value: Cell | undefined): boolean {
  if (!col || typeof value !== "string" || !/^0x(?:[0-9a-f]{2})*$/i.test(value)) return false;
  const type = col.typeName.trim();
  return type === "" || !TEXT_TYPE.test(type);
}

/** Why a cell cannot be edited in place, or null when it can. */
export function editBlockReason(
  col: Column | undefined,
  value: Cell | undefined,
  pageTruncated: boolean,
  engine?: Engine,
): string | null {
  if (isBinaryColumn(col, engine) || looksLikeUntypedBlob(col, value)) return "Binary values cannot be edited here: the grid shows them as hex text.";
  if (isTruncatedValue(value)) return "This value was cut at 64 KiB and would be saved truncated.";
  if (pageTruncated && typeof value === "string" && value.length * 3 >= LONG_CELL_BYTES && utf8Length(value) >= LONG_CELL_BYTES) {
    return "This result contains values cut at 64 KiB; long cells are read-only until the table is reloaded.";
  }
  return null;
}
