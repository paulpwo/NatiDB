/* SELECT generation for the table viewer, with identifier quoting per engine. */
import type { DbObjectRef, Engine } from "../api/types";
import { splitStatements, optionsFor } from "../editor/splitter";

export function quoteIdent(engine: Engine, name: string): string {
  if (engine === "mysql" || engine === "mariadb") return "`" + name.replace(/`/g, "``") + "`";
  return '"' + name.replace(/"/g, '""') + '"';
}

/** Qualified name as each engine addresses it: MySQL by database, PostgreSQL/SQLite by schema. */
export function qualifiedName(engine: Engine, ref: DbObjectRef): string {
  const scope = engine === "mysql" || engine === "mariadb" ? ref.database : ref.schema;
  return (scope ? quoteIdent(engine, scope) + "." : "") + quoteIdent(engine, ref.name);
}

export interface TableQueryOptions {
  orderBy?: { column: string; dir: "asc" | "desc" } | null;
  where?: string;
}

export function buildSelect(engine: Engine, ref: DbObjectRef, opts: TableQueryOptions = {}): string {
  let sql = `SELECT * FROM ${qualifiedName(engine, ref)}`;
  const where = opts.where?.trim();
  if (where) sql += ` WHERE ${where}`;
  if (opts.orderBy) {
    sql += ` ORDER BY ${quoteIdent(engine, opts.orderBy.column)} ${opts.orderBy.dir === "desc" ? "DESC" : "ASC"}`;
  }
  return sql;
}

/** The filter box takes one boolean expression; anything that would add a statement is refused. */
export function validateFilter(engine: Engine, where: string): string | null {
  const text = where.trim();
  if (!text) return null;
  if (splitStatements(`SELECT 1 WHERE ${text}`, optionsFor(engine)).length !== 1) {
    return "The filter must be a single expression (no semicolons).";
  }
  return null;
}

/** Click cycle on a column header: ascending, descending, off. */
export function nextSort(
  current: { column: string; dir: "asc" | "desc" } | null,
  column: string,
): { column: string; dir: "asc" | "desc" } | null {
  if (!current || current.column !== column) return { column, dir: "asc" };
  return current.dir === "asc" ? { column, dir: "desc" } : null;
}
