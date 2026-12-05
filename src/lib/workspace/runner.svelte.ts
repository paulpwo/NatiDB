/* Runs SQL for one editor tab and keeps its results; owned by the workspace store. */
import { toAppError } from "../api/invoke";
import { cancel, execute } from "../api/query";
import { ResultSource } from "../grid/resultSource.svelte";
import { loadFetchSize } from "../grid/toolbarLogic";
import { sessions } from "../state/sessions.svelte";
import { queueFor, type Ticket } from "./sessionQueue";

export type ResultView =
  | { id: number; kind: "rows"; sql: string; elapsedMs: number; source: ResultSource }
  | { id: number; kind: "affected"; sql: string; elapsedMs: number; rowsAffected: number }
  | { id: number; kind: "error"; sql: string; message: string };

let nextResultId = 1;
const CANCELLED_QUEUED = "Cancelled before it started.";

export class QueryRunner {
  results = $state.raw<ResultView[]>([]);
  activeIndex = $state(0);
  /** True from Run until the results arrive, including time spent waiting in the queue. */
  running = $state(false);
  /** True while another tab's batch holds the connection and this one waits its turn. */
  queued = $state(false);
  /** Wall time of the last run in ms, including connect and transfer of the first page. */
  wallMs = $state<number | null>(null);
  /** When the last run finished (the status line prints it). */
  finishedAt = $state<Date | null>(null);
  /** The script and connection of the last run: what Refresh executes again. */
  lastRun = $state.raw<{ connectionId: string | null; sql: string; database?: string } | null>(null);
  private sessionId: string | null = null;
  private ticket: Ticket | null = null;
  /** The batch is on the server (not just queued): only then may Cancel reach the backend. */
  private executing = false;
  private cancelRequested = false;

  /** `database`: the script's database (MySQL/MariaDB) or schema (Postgres), if it has one. */
  async run(connectionId: string | null, sql: string, database?: string): Promise<void> {
    if (this.running) return;
    if (!sql.trim()) return;
    this.lastRun = database ? { connectionId, sql, database } : { connectionId, sql };
    this.running = true;
    this.cancelRequested = false;
    const started = performance.now();
    await this.releaseResults();
    let ticket: Ticket | null = null;
    try {
      if (!connectionId) throw new Error("Choose a connection for this script first.");
      const session = await sessions.ensureSession(connectionId);
      this.sessionId = session.sessionId;
      if (this.cancelRequested) throw new Error(CANCELLED_QUEUED);
      ticket = queueFor(session.sessionId).enqueue();
      this.ticket = ticket;
      this.queued = ticket.state === "waiting";
      if (!(await ticket.ready)) throw new Error(CANCELLED_QUEUED);
      this.queued = false;
      this.executing = true;
      const pageSize = loadFetchSize();
      const out = database
        ? await execute(session.sessionId, sql, pageSize, false, database)
        : await execute(session.sessionId, sql, pageSize, false);
      this.results = out.map((r): ResultView => {
        const id = nextResultId++;
        if (r.kind === "rows") {
          return {
            id,
            kind: "rows",
            sql: r.sql,
            elapsedMs: r.elapsedMs,
            source: new ResultSource(r.queryId, r.columns, r.firstPage, pageSize),
          };
        }
        if (r.kind === "affected") {
          return { id, kind: "affected", sql: r.sql, elapsedMs: r.elapsedMs, rowsAffected: r.rowsAffected };
        }
        return { id, kind: "error", sql: r.sql, message: r.message };
      });
    } catch (e) {
      const message = e instanceof Error ? e.message : toAppError(e).message;
      this.results = [{ id: nextResultId++, kind: "error", sql, message }];
    } finally {
      this.executing = false;
      this.queued = false;
      this.ticket = null;
      ticket?.release();
      this.activeIndex = 0;
      this.wallMs = Math.round(performance.now() - started);
      this.finishedAt = new Date();
      this.running = false;
    }
  }

  /** Executes the last script again (the toolbar's Refresh and auto-refresh). */
  async rerun(): Promise<void> {
    if (this.lastRun) await this.run(this.lastRun.connectionId, this.lastRun.sql, this.lastRun.database);
  }

  /**
   * Stops this tab's batch. A queued batch is just removed from the queue; the backend cancel is
   * sent only when this batch is the one running, so it never kills another tab's statement.
   */
  async cancel(): Promise<void> {
    if (!this.running) return;
    if (this.ticket?.cancelQueued()) return;
    if (!this.executing) {
      // Still connecting: skip the run once the session is ready.
      this.cancelRequested = true;
      return;
    }
    if (!this.sessionId) return;
    try {
      await cancel(this.sessionId);
    } catch (e) {
      console.warn("cancel failed", toAppError(e).message);
    }
  }

  private async releaseResults(): Promise<void> {
    const old = this.results;
    this.results = [];
    await Promise.all(old.map((r) => (r.kind === "rows" ? r.source.close() : undefined)));
  }

  /** Closes every cursor; called when the tab closes. */
  dispose(): void {
    void this.releaseResults();
  }
}
