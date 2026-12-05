/*
 * Rows of a table viewer, read with LIMIT/OFFSET pages on the session's metadata pool (never a held
 * cursor). Same shape as ResultSource for the grid: rows live in a plain array and `version` tells
 * the grid when to redraw.
 */
import { tablePage } from "../api/query";
import { toAppError } from "../api/invoke";
import type { Cell, Column, DbObjectRef, TablePage, TableSort } from "../api/types";
import type { ExportableSource, ExportBatch } from "./gridSource";

export const TABLE_PAGE_SIZE = 500;
/** Upper bound of rows re-read to keep the scroll position after a save. */
const RELOAD_KEEP_MAX = 5000;

export interface TableQuery {
  sessionId: string;
  object: DbObjectRef;
  filter: string | null;
  sort: TableSort[];
  /** Absolute position of the first row of the window (page navigation); 0 by default. */
  offset?: number;
}

const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));

export class TablePageSource implements ExportableSource {
  columns: Column[];
  rows: Cell[][];
  done = $state(false);
  loading = $state(false);
  truncated = $state(false);
  error = $state<string | null>(null);
  version = $state(0);
  elapsedMs = $state(0);
  /** True when the server had no total order for this table, so pages may shift under changes. */
  unstableOrder = false;
  /** Absolute position of the first loaded row; the grid numbers rows from it. */
  readonly offset: number;

  constructor(
    private readonly query: TableQuery,
    first: TablePage,
    readonly pageSize = TABLE_PAGE_SIZE,
  ) {
    this.offset = query.offset ?? 0;
    this.unstableOrder = first.unstableOrder ?? false;
    this.columns = first.columns;
    this.rows = first.rows;
    this.done = !first.hasMore;
    this.truncated = first.truncated;
    this.elapsedMs = first.elapsedMs;
  }

  /** Reads the first page. */
  static async open(query: TableQuery, pageSize = TABLE_PAGE_SIZE): Promise<TablePageSource> {
    return new TablePageSource(query, await TablePageSource.fetch(query, query.offset ?? 0, pageSize), pageSize);
  }

  private static fetch(query: TableQuery, offset: number, limit: number): Promise<TablePage> {
    return tablePage(query.sessionId, {
      object: query.object,
      filter: query.filter,
      sort: query.sort,
      offset,
      limit,
    });
  }

  get count(): number {
    void this.version;
    return this.rows.length;
  }

  /** Next page; one fetch at a time, concurrent callers share the one in flight. */
  async loadMore(): Promise<void> {
    if (this.done || this.loading) return;
    this.loading = true;
    try {
      const page = await TablePageSource.fetch(this.query, this.offset + this.rows.length, this.pageSize);
      for (const row of page.rows) this.rows.push(row);
      this.done = !page.hasMore;
      this.truncated = this.truncated || page.truncated;
      this.version++;
    } catch (e) {
      this.error = toAppError(e).message;
      this.done = true;
    } finally {
      this.loading = false;
    }
  }

  /** Loads every remaining page (the caller has confirmed). Stops at the end or on an error. */
  async loadAll(): Promise<void> {
    while (!this.done) {
      while (this.loading) await sleep(10);
      if (this.done) break;
      await this.loadMore();
      if (this.error) break;
    }
  }

  /**
   * Re-reads from the window start in place, keeping at least `keepRows` rows (up to a cap) so the grid's
   * scroll position survives a save.
   */
  async reload(keepRows = 0): Promise<void> {
    while (this.loading) await sleep(10);
    this.loading = true;
    try {
      const want = Math.min(Math.max(keepRows, this.pageSize), RELOAD_KEEP_MAX);
      let page = await TablePageSource.fetch(this.query, this.offset, this.pageSize);
      const fresh = [...page.rows];
      let truncated = page.truncated;
      let elapsed = page.elapsedMs;
      this.unstableOrder = page.unstableOrder ?? false;
      while (page.hasMore && fresh.length < want) {
        page = await TablePageSource.fetch(this.query, this.offset + fresh.length, this.pageSize);
        fresh.push(...page.rows);
        truncated ||= page.truncated;
        elapsed += page.elapsedMs;
      }
      this.elapsedMs = elapsed;
      this.rows.splice(0, this.rows.length, ...fresh);
      this.columns = page.columns.length ? page.columns : this.columns;
      this.done = !page.hasMore;
      this.truncated = truncated;
      this.error = null;
      this.version++;
    } finally {
      this.loading = false;
    }
  }

  /** Loaded rows first, then the remaining pages straight from the database. */
  async *exportBatches(maxRows: number): AsyncGenerator<ExportBatch> {
    while (this.loading) await sleep(10);
    const loaded = this.rows.length;
    const wasDone = this.done;
    for (let from = 0; from < loaded; from += maxRows) {
      yield { rows: this.rows.slice(from, Math.min(loaded, from + maxRows)), truncated: this.truncated };
    }
    let offset = this.offset + loaded;
    let more = !wasDone;
    while (more) {
      const page = await TablePageSource.fetch(this.query, offset, Math.max(this.pageSize, 1000));
      offset += page.rows.length;
      more = page.hasMore && page.rows.length > 0;
      yield { rows: page.rows, truncated: page.truncated };
    }
  }
}
