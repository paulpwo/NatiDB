/*
 * Navigator state: which nodes are open, what each one loaded, and the actions behind the
 * context menu. Rows come from the pure buildRows(); this class only feeds it.
 */
import { SvelteSet } from "svelte/reactivity";
import { listObjects, toAppError } from "../api";
import type { DbObject, DbObjectRef } from "../api/types";
import { toast } from "../ui/toast.svelte";
import { sessions } from "../state/sessions.svelte";
import { workspace } from "../state/workspace.svelte";
import {
  buildRows,
  connectionKey,
  isContainer,
  objectKey,
  parentRefOf,
  type NavRow,
  type NodeData,
} from "./tree";

const errorMessage = (e: unknown) => toAppError(e).message;

export class NavigatorState {
  query = $state("");
  selectedKey = $state<string | null>(null);
  expanded = new SvelteSet<string>();
  collapsedFolders = new SvelteSet<string>();
  /** Replaced immutably: thousands of loaded objects must not become deep proxies. */
  nodes = $state.raw<Record<string, NodeData>>({});

  rows = $derived.by<NavRow[]>(() =>
    buildRows({
      connections: sessions.connections,
      query: this.query,
      expanded: this.expanded,
      collapsedFolders: this.collapsedFolders,
      nodes: this.nodes,
      connected: new Set(Object.keys(sessions.sessions)),
      connecting: new Set(Object.keys(sessions.connecting)),
    }),
  );

  #setNode(key: string, data: NodeData) {
    this.nodes = { ...this.nodes, [key]: data };
  }

  toggleFolder(key: string): void {
    if (this.collapsedFolders.has(key)) this.collapsedFolders.delete(key);
    else this.collapsedFolders.add(key);
  }

  async toggle(row: NavRow): Promise<void> {
    if (row.type === "folder") return this.toggleFolder(row.key);
    if (row.type === "connection") {
      if (!row.expandable) return;
      return row.expanded && this.expanded.has(row.nodeKey) ? this.#collapse(row.nodeKey) : this.#expandConnection(row.connection.id);
    }
    if (row.type === "object" && row.expandable) {
      if (this.expanded.has(row.key)) return this.#collapse(row.key);
      this.expanded.add(row.key);
      if (this.nodes[row.key]?.state !== "ok") await this.#loadChildren(row.connectionId, row.object);
    }
  }

  /** Double-click / Enter: open tables and views, the Redis browser, or toggle a container. */
  async activate(row: NavRow): Promise<void> {
    if (row.type === "object") {
      const o = row.object;
      if (o.kind === "table" || o.kind === "view" || o.kind === "materializedView") {
        workspace.openTable(row.connectionId, { database: o.database, schema: o.schema, name: o.name });
      } else await this.toggle(row);
      return;
    }
    if (row.type === "connection" && row.connection.engine === "redis") {
      try {
        await sessions.ensureSession(row.connection.id);
        workspace.openRedis(row.connection.id);
      } catch (e) {
        toast.error(`${row.connection.name}: ${errorMessage(e)}`);
      }
      return;
    }
    await this.toggle(row);
  }

  /** Connects (when needed) and opens the connection node. */
  async connect(connectionId: string): Promise<void> {
    const c = sessions.connectionById(connectionId);
    if (c?.engine === "redis") {
      try {
        await sessions.ensureSession(connectionId);
      } catch (e) {
        toast.error(`${c.name}: ${errorMessage(e)}`);
      }
      return;
    }
    await this.#expandConnection(connectionId);
  }

  async disconnect(connectionId: string): Promise<void> {
    try {
      await sessions.disconnect(connectionId);
    } catch (e) {
      toast.error(errorMessage(e));
    }
    this.forget(connectionId);
  }

  /** Drops what was loaded for a connection and reloads the nodes that were open. */
  async refresh(connectionId: string): Promise<void> {
    if (!sessions.sessionFor(connectionId)) return;
    const open = [...this.expanded].filter((k) => k.startsWith(`o:${connectionId}/`));
    await this.#loadRoot(connectionId);
    const reload = async (items: DbObject[]) => {
      for (const o of items) {
        if (!isContainer(o) || !open.includes(objectKey(connectionId, o))) continue;
        await this.#loadChildren(connectionId, o);
        await reload(this.nodes[objectKey(connectionId, o)]?.items ?? []);
      }
    };
    await reload(this.nodes[connectionKey(connectionId)]?.items ?? []);
  }

  async clipboard(text: string): Promise<void> {
    try {
      await globalThis.navigator.clipboard.writeText(text);
      toast.info(`Copied ${text}`);
    } catch {
      toast.error("Clipboard is not available.");
    }
  }

  /** New script bound to the connection and, from a database/schema/table node, to that database. */
  async newScript(connectionId: string, database?: string): Promise<void> {
    try {
      if (database) await workspace.openNewScript(connectionId, "", database);
      else await workspace.openNewScript(connectionId);
    } catch (e) {
      toast.error(errorMessage(e));
    }
  }

  async #expandConnection(connectionId: string) {
    const key = connectionKey(connectionId);
    this.expanded.add(key);
    if (this.nodes[key]?.state !== "ok") await this.#loadRoot(connectionId);
  }

  #collapse(key: string) {
    this.expanded.delete(key);
  }

  async #loadRoot(connectionId: string) {
    const key = connectionKey(connectionId);
    this.#setNode(key, { state: "loading", items: [] });
    try {
      const session = await sessions.ensureSession(connectionId);
      this.#setNode(key, { state: "ok", items: await listObjects(session.sessionId, null, null) });
    } catch (e) {
      this.#setNode(key, { state: "error", items: [], error: errorMessage(e) });
    }
  }

  async #loadChildren(connectionId: string, parent: DbObject) {
    const key = objectKey(connectionId, parent);
    this.#setNode(key, { state: "loading", items: [] });
    try {
      const session = await sessions.ensureSession(connectionId);
      const ref: DbObjectRef = parentRefOf(parent);
      this.#setNode(key, { state: "ok", items: await listObjects(session.sessionId, ref, null) });
    } catch (e) {
      this.#setNode(key, { state: "error", items: [], error: errorMessage(e) });
    }
  }

  /** Drops the loaded tree and open state of a connection (after disconnect or delete). */
  forget(connectionId: string) {
    const own = (k: string) => k === connectionKey(connectionId) || k.startsWith(`o:${connectionId}/`);
    for (const k of [...this.expanded]) if (own(k)) this.expanded.delete(k);
    this.nodes = Object.fromEntries(Object.entries(this.nodes).filter(([k]) => !own(k)));
  }
}

export const navigator = new NavigatorState();
