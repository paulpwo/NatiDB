/*
 * Open editor tabs and the active tab. Owner: T6.
 * The navigator (T5) and the status bar read and call only the members declared here.
 *
 * Script text lives in `buffers` (plain map, not reactive: the editor owns the live document).
 * Typing marks the tab dirty and autosaves the file after the last change (S2; delay from the settings, 500 ms by default); any tab
 * change schedules a 300 ms debounced write of workspace.json so the next launch reopens the same
 * tabs, in order, with connection, cursor and scroll.
 */
import * as files from "../api/files";
import { toAppError } from "../api/invoke";
import type { DbObjectRef, TabState } from "../api/types";
import { settings } from "../settings/settings.svelte";
import { QueryRunner } from "../workspace/runner.svelte";
import { sessions } from "./sessions.svelte";

export type WorkspaceTabKind = "sql" | "table" | "redis";

export interface WorkspaceTab {
  id: string;
  kind: WorkspaceTabKind;
  title: string;
  /** Connection the tab runs against; null for a script not bound yet. */
  connectionId: string | null;
  /** Database (MySQL/MariaDB) or schema (Postgres) a script runs in; unset = the connection default. */
  database?: string;
  /** Script file path for "sql" tabs. */
  path?: string;
  /** Table or view for "table" tabs. */
  object?: DbObjectRef;
  dirty: boolean;
  /** Caret offset and scroll position restored on startup. */
  cursor?: number;
  scrollTop?: number;
  /** Last autosave failure, shown on the tab. */
  saveError?: string;
}

const PERSIST_MS = 300;
const RECENT_LOOKUP = 500;

let idCounter = 0;
function newId(): string {
  idCounter++;
  return `t${Date.now().toString(36)}${idCounter.toString(36)}`;
}

function baseName(path: string): string {
  const name = path.split(/[\\/]/).pop() ?? path;
  return name.replace(/\.sql$/i, "");
}

function sameObject(a: DbObjectRef | undefined, b: DbObjectRef): boolean {
  return !!a && a.name === b.name && a.schema === b.schema && a.database === b.database;
}

/** Database a script starts in when none is stored: the connection's configured one (MySQL family). */
export function defaultDatabase(connectionId: string | null | undefined): string | undefined {
  const c = sessions.connectionById(connectionId);
  if (!c || (c.engine !== "mysql" && c.engine !== "mariadb")) return undefined;
  return c.database || undefined;
}

export class WorkspaceState {
  tabs = $state<WorkspaceTab[]>([]);
  activeId = $state<string | null>(null);

  private buffers = new Map<string, string>();
  private runners = new Map<string, QueryRunner>();
  private autosaveTimers = new Map<string, ReturnType<typeof setTimeout>>();
  private persistTimer: ReturnType<typeof setTimeout> | null = null;
  private restoring = false;

  get active(): WorkspaceTab | undefined {
    return this.tabs.find((t) => t.id === this.activeId);
  }

  /** Database a tab runs in: its own binding, else the connection's configured database. */
  databaseOf(tab: WorkspaceTab): string | undefined {
    return tab.database ?? defaultDatabase(tab.connectionId);
  }

  /** Current text of a script tab. */
  contentOf(tabId: string): string {
    return this.buffers.get(tabId) ?? "";
  }

  /** Query runner (results, running state) of a tab; created on first use. */
  runnerFor(tabId: string): QueryRunner {
    let r = this.runners.get(tabId);
    if (!r) {
      r = new QueryRunner();
      this.runners.set(tabId, r);
    }
    return r;
  }

  activate(tabId: string): void {
    if (this.activeId === tabId || !this.tabs.some((t) => t.id === tabId)) return;
    this.activeId = tabId;
    this.schedulePersist();
  }

  /**
   * Creates a new .sql script bound to the connection and opens it. Initial content is written to
   * the file and put in the buffer before the tab exists, so the editor mounts showing it.
   */
  async openNewScript(connectionId: string | null, content = "", database?: string): Promise<void> {
    const file = await (database ? files.newScript(connectionId, database) : files.newScript(connectionId));
    let saved = true;
    if (content) {
      try {
        await files.writeScript(file.path, content);
      } catch {
        // The tab still opens with the text; it stays dirty so autosave retries.
        saved = false;
      }
    }
    const id = this.addSqlTab(file.path, file.connectionId ?? connectionId, content, file.database ?? database);
    if (!saved) {
      const tab = this.tabs.find((t) => t.id === id);
      if (tab) this.setContent(id, content);
    }
  }

  /** Opens an existing script file (or focuses its tab). */
  async openScript(path: string, connectionId?: string | null, database?: string): Promise<void> {
    const open = this.tabs.find((t) => t.kind === "sql" && t.path === path);
    if (open) {
      this.activate(open.id);
      return;
    }
    const text = await files.readScript(path);
    let binding = connectionId;
    let db = database;
    if (binding === undefined) {
      const recent = await files.listRecentScripts(RECENT_LOOKUP).catch(() => []);
      const found = recent.find((f) => f.path === path);
      binding = found?.connectionId ?? null;
      db = found?.database;
    }
    this.addSqlTab(path, binding, text, db);
  }

  /** Opens the data viewer for a table or view. */
  openTable(connectionId: string, object: DbObjectRef): void {
    const open = this.tabs.find(
      (t) => t.kind === "table" && t.connectionId === connectionId && sameObject(t.object, object),
    );
    if (open) return this.activate(open.id);
    this.push({ id: newId(), kind: "table", title: object.name, connectionId, object: { ...object }, dirty: false });
  }

  /** Opens the Redis browser for a Redis connection (renders src/lib/redis/RedisView.svelte). */
  openRedis(connectionId: string): void {
    const open = this.tabs.find((t) => t.kind === "redis" && t.connectionId === connectionId);
    if (open) return this.activate(open.id);
    this.push({
      id: newId(),
      kind: "redis",
      title: sessions.connectionById(connectionId)?.name ?? "Redis",
      connectionId,
      dirty: false,
    });
  }

  close(tabId: string): void {
    const idx = this.tabs.findIndex((t) => t.id === tabId);
    if (idx < 0) return;
    const tab = this.tabs[idx];
    // Flush pending typing before the buffer goes away.
    if (tab.kind === "sql" && tab.dirty) void this.saveNow(tabId).finally(() => this.buffers.delete(tabId));
    else this.buffers.delete(tabId);
    this.clearAutosave(tabId);
    this.runners.get(tabId)?.dispose();
    this.runners.delete(tabId);
    this.tabs.splice(idx, 1);
    if (this.activeId === tabId) {
      this.activeId = (this.tabs[idx] ?? this.tabs[idx - 1])?.id ?? null;
    }
    this.schedulePersist();
  }

  /** Moves a tab (drag and drop in the tab strip). */
  reorder(from: number, to: number): void {
    if (from === to || from < 0 || from >= this.tabs.length) return;
    const target = Math.max(0, Math.min(this.tabs.length - 1, to));
    const [tab] = this.tabs.splice(from, 1);
    this.tabs.splice(target, 0, tab);
    this.schedulePersist();
  }

  /** Binds a script tab to another connection; its database goes back to that connection's default. */
  setConnection(tabId: string, connectionId: string | null): void {
    const tab = this.tabs.find((t) => t.id === tabId);
    if (!tab || tab.connectionId === connectionId) return;
    tab.connectionId = connectionId;
    tab.database = undefined;
    this.rememberContext(tab);
    this.schedulePersist();
  }

  /** Picks the database (or schema) a script tab runs in. */
  setDatabase(tabId: string, database: string | undefined): void {
    const tab = this.tabs.find((t) => t.id === tabId);
    if (!tab || tab.kind !== "sql" || tab.database === database) return;
    tab.database = database;
    this.rememberContext(tab);
    this.schedulePersist();
  }

  /** Stores the binding in the recent list, so reopening the script from there restores it. */
  private rememberContext(tab: WorkspaceTab): void {
    if (tab.kind !== "sql" || !tab.path) return;
    files.setScriptContext(tab.path, tab.connectionId, tab.database ?? null).catch((e) => {
      console.warn("workspace: could not remember the script context", toAppError(e).message);
    });
  }

  updateCursor(tabId: string, cursor: number, scrollTop?: number): void {
    const tab = this.tabs.find((t) => t.id === tabId);
    if (!tab) return;
    if (tab.cursor === cursor && (scrollTop === undefined || tab.scrollTop === scrollTop)) return;
    tab.cursor = cursor;
    if (scrollTop !== undefined) tab.scrollTop = scrollTop;
    this.schedulePersist();
  }

  /** Editor change: keep the text, mark dirty and (re)start the autosave (delay read from the settings now). */
  setContent(tabId: string, text: string): void {
    const tab = this.tabs.find((t) => t.id === tabId);
    if (!tab || tab.kind !== "sql") return;
    this.buffers.set(tabId, text);
    if (!tab.dirty) tab.dirty = true;
    this.clearAutosave(tabId);
    this.autosaveTimers.set(
      tabId,
      setTimeout(() => void this.saveNow(tabId), settings.values.autosaveMs),
    );
  }

  /** Writes the script now (Cmd/Ctrl+S, close, autosave). Without an id it saves every dirty tab. */
  async saveNow(tabId?: string): Promise<void> {
    if (tabId === undefined) {
      await Promise.all(this.tabs.filter((t) => t.dirty).map((t) => this.saveNow(t.id)));
      return;
    }
    this.clearAutosave(tabId);
    const tab = this.tabs.find((t) => t.id === tabId);
    const text = this.buffers.get(tabId);
    if (!tab || tab.kind !== "sql" || !tab.path || text === undefined) return;
    try {
      await files.writeScript(tab.path, text);
      tab.saveError = undefined;
      // Text typed during the write keeps the tab dirty; its own autosave is already queued.
      if (this.buffers.get(tabId) === text) tab.dirty = false;
    } catch (e) {
      tab.saveError = toAppError(e).message;
    }
  }

  /** Reopens the tabs of the last run (S2). Called once at startup. */
  async restore(): Promise<void> {
    this.restoring = true;
    try {
      const saved = await files.loadWorkspace().catch(() => null);
      const restored: WorkspaceTab[] = [];
      for (const t of saved?.tabs ?? []) {
        const tab = await this.restoreTab(t);
        if (tab) restored.push(tab);
      }
      this.tabs = restored;
      this.activeId = restored.find((t) => t.id === saved?.activeTab)?.id ?? restored[0]?.id ?? null;
    } finally {
      this.restoring = false;
    }
    if (this.tabs.length > 0) return;
    // Nothing saved (or every file vanished): most recent script, else an empty unbound one.
    const recent = await files.listRecentScripts(1).catch(() => []);
    if (recent[0]) await this.openScript(recent[0].path, recent[0].connectionId, recent[0].database);
    else await this.openNewScript(null);
  }

  private async restoreTab(t: TabState): Promise<WorkspaceTab | null> {
    const base = { id: t.id, connectionId: t.connectionId, database: t.database, dirty: false };
    if (t.kind === "sql" && t.path) {
      try {
        this.buffers.set(t.id, await files.readScript(t.path));
      } catch (e) {
        console.warn(`workspace: dropping ${t.path}: ${toAppError(e).message}`);
        return null;
      }
      return {
        ...base,
        kind: "sql",
        title: baseName(t.path),
        path: t.path,
        cursor: t.cursor ?? undefined,
        scrollTop: t.scrollTop ?? undefined,
      };
    }
    if (t.kind === "table" && t.object) {
      return { ...base, kind: "table", title: t.object.name, object: t.object };
    }
    if (t.kind === "redis" && t.connectionId) {
      return { ...base, kind: "redis", title: sessions.connectionById(t.connectionId)?.name ?? "Redis" };
    }
    return null;
  }

  private addSqlTab(path: string, connectionId: string | null, text: string, database?: string): string {
    const id = newId();
    this.buffers.set(id, text);
    this.push({ id, kind: "sql", title: baseName(path), connectionId, database, path, dirty: false });
    return id;
  }

  private push(tab: WorkspaceTab): void {
    this.tabs.push(tab);
    this.activeId = tab.id;
    this.schedulePersist();
  }

  private clearAutosave(tabId: string): void {
    const timer = this.autosaveTimers.get(tabId);
    if (timer) clearTimeout(timer);
    this.autosaveTimers.delete(tabId);
  }

  private schedulePersist(): void {
    if (this.restoring) return;
    if (this.persistTimer) clearTimeout(this.persistTimer);
    this.persistTimer = setTimeout(() => void this.persistNow(), PERSIST_MS);
  }

  /** Writes workspace.json, keeping the sidebar width and theme another unit stored there. */
  async persistNow(): Promise<void> {
    if (this.persistTimer) clearTimeout(this.persistTimer);
    this.persistTimer = null;
    const current = await files.loadWorkspace().catch(() => null);
    const tabs: TabState[] = this.tabs.map((t) => ({
      id: t.id,
      kind: t.kind,
      path: t.path ?? null,
      connectionId: t.connectionId,
      cursor: t.cursor ?? null,
      scrollTop: t.scrollTop ?? null,
      object: t.object ?? null,
      ...(t.database ? { database: t.database } : {}),
    }));
    try {
      await files.saveWorkspace({
        tabs,
        activeTab: this.activeId,
        sidebarWidth: current?.sidebarWidth ?? 280,
        theme: current?.theme ?? "natidb-dark",
      });
    } catch (e) {
      console.warn("workspace: save failed", toAppError(e).message);
    }
  }
}

export const workspace = new WorkspaceState();
