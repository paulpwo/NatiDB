/*
 * Rows of one query result, loaded page by page. Rows live in a plain array (not deep reactive
 * state) so 100k+ rows stay cheap; `version` tells the grid when to redraw.
 */
import { closeQuery, fetchPage } from "../api/query";
import { toAppError } from "../api/invoke";
import type { Cell, Column, Page } from "../api/types";
import type { ExportableSource, ExportBatch } from "./gridSource";

export const PAGE_SIZE = 500;
export const RETIRED_MESSAGE = "Result closed by another query on this connection";

export class ResultSource implements ExportableSource {
  readonly columns: Column[];
  readonly queryId: string;
  /** Rows per fetch_page; follows the toolbar's fetch size. */
  pageSize: number;
  rows: Cell[][];
  done = $state(false);
  loading = $state(false);
  truncated = $state(false);
  error = $state<string | null>(null);
  /** Bumped whenever rows are appended. */
  version = $state(0);
  private closed = false;

  constructor(queryId: string, columns: Column[], first: Page, pageSize = PAGE_SIZE) {
    this.queryId = queryId;
    this.columns = columns;
    this.pageSize = pageSize;
    this.rows = first.rows;
    this.done = first.done;
    this.truncated = first.truncated;
  }

  /** Reads `version` so anything showing the count (status line, grid) updates on each page. */
  get count(): number {
    void this.version;
    return this.rows.length;
  }

  /** Fetches the next page; concurrent calls share the one in flight. */
  async loadMore(): Promise<void> {
    if (this.done || this.loading || this.closed) return;
    this.loading = true;
    try {
      const page = await fetchPage(this.queryId, this.pageSize);
      if (this.closed) return;
      // Appending in place keeps the array identity; the version tells the grid.
      for (const row of page.rows) this.rows.push(row);
      this.done = page.done;
      this.truncated = this.truncated || page.truncated;
      this.version++;
    } catch (e) {
      const err = toAppError(e);
      // Another tab's execution on the same session retires this cursor.
      this.error = err.code === "not_found" ? RETIRED_MESSAGE : err.message;
      this.done = true;
    } finally {
      this.loading = false;
    }
  }

  /** Loads every remaining page (the caller has confirmed). Stops at the end or on an error. */
  async loadAll(): Promise<void> {
    while (!this.done && !this.closed) {
      while (this.loading) await new Promise((r) => setTimeout(r, 10));
      if (this.done || this.closed) break;
      await this.loadMore();
      if (this.error) break;
    }
  }

  /**
   * Streams the loaded rows and then every remaining page straight from the cursor, without
   * appending them to `rows`. The cursor ends up drained, so afterwards the grid cannot load more:
   * it reports that through `error`.
   */
  async *exportBatches(maxRows: number): AsyncGenerator<ExportBatch> {
    while (this.loading) await new Promise((r) => setTimeout(r, 10));
    if (this.closed) throw new Error("This result was closed.");
    this.loading = true;
    let drained = false;
    try {
      const loaded = this.rows.length;
      for (let from = 0; from < loaded; from += maxRows) {
        yield { rows: this.rows.slice(from, Math.min(loaded, from + maxRows)), truncated: this.truncated };
      }
      while (!this.done && !this.closed) {
        drained = true;
        let page;
        try {
          page = await fetchPage(this.queryId, this.pageSize);
        } catch (e) {
          const err = toAppError(e);
          throw new Error(err.code === "not_found" ? RETIRED_MESSAGE : err.message);
        }
        if (page.done) this.done = true;
        yield { rows: page.rows, truncated: page.truncated };
      }
    } finally {
      if (drained) {
        // Rows past the loaded ones went to the file only; browsing them needs a new run.
        this.done = true;
        this.error ??= "Export read the rest of this result. Run the query again to browse it.";
        this.version++;
      }
      this.loading = false;
    }
  }

  /** Releases the server-side cursor. */
  async close(): Promise<void> {
    if (this.closed) return;
    this.closed = true;
    try {
      await closeQuery(this.queryId);
    } catch {
      // The cursor may already be gone (connection closed); nothing to recover.
    }
  }
}
