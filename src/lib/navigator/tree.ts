/*
 * Navigator tree as a flat row list. The tree is flattened (folders > connections > objects)
 * so the view can window it: thousands of tables cost one array, not thousands of components.
 */
import type { ConnectionConfig, DbObject, DbObjectRef } from "../api/types";
import type { NavFolder } from "../settings/schema";

export interface NodeData {
  state: "loading" | "ok" | "error";
  items: DbObject[];
  error?: string;
}

export interface RowInput {
  connections: ConnectionConfig[];
  query: string;
  /** Expanded connection ("c:<id>") and object keys. */
  expanded: Set<string>;
  /** Folder keys ("f:<name>") the user collapsed; folders start open. */
  collapsedFolders: Set<string>;
  /** Loaded children per connection key or object key. */
  nodes: Record<string, NodeData>;
  connected: Set<string>;
  connecting: Set<string>;
  /** Stored folders: they show even when empty and carry a color. */
  folders?: NavFolder[];
}

export interface FolderRow {
  type: "folder";
  key: string;
  name: string;
  depth: number;
  expanded: boolean;
  count: number;
  color: string | null;
}
export interface ConnectionRow {
  type: "connection";
  key: string;
  nodeKey: string;
  depth: number;
  connection: ConnectionConfig;
  expanded: boolean;
  expandable: boolean;
  connected: boolean;
  connecting: boolean;
}
export interface ObjectRow {
  type: "object";
  key: string;
  connectionId: string;
  depth: number;
  object: DbObject;
  expandable: boolean;
  expanded: boolean;
}
export interface StatusRow {
  type: "status";
  key: string;
  depth: number;
  status: "loading" | "error" | "empty";
  message?: string;
}
export type NavRow = FolderRow | ConnectionRow | ObjectRow | StatusRow;

export const connectionKey = (id: string) => `c:${id}`;
export const folderKey = (name: string) => `f:${name}`;

export function objectKey(connectionId: string, o: DbObject): string {
  return `o:${connectionId}/${o.kind}/${o.database ?? ""}/${o.schema ?? ""}/${o.name}`;
}

/** Databases and schemas hold other objects; everything else is a leaf. */
export const isContainer = (o: DbObject) => o.kind === "database" || o.kind === "schema";

/** Reference passed to list_objects as the parent of a container. */
export function parentRefOf(o: DbObject): DbObjectRef {
  return o.kind === "database"
    ? { database: o.name, schema: null, name: o.name }
    : { database: o.database, schema: o.name, name: o.name };
}

const hit = (text: string | null | undefined, q: string) => !!text && text.toLowerCase().includes(q);

function connectionMatches(c: ConnectionConfig, q: string) {
  return hit(c.name, q) || hit(c.host, q) || hit(c.folder, q) || hit(c.database, q) || hit(c.sqlitePath, q);
}

/** True when a loaded descendant of this node matches the query. */
function hasLoadedMatch(input: RowInput, connectionId: string, nodeKey: string, q: string): boolean {
  const node = input.nodes[nodeKey];
  if (!node) return false;
  return node.items.some(
    (o) => hit(o.name, q) || (isContainer(o) && hasLoadedMatch(input, connectionId, objectKey(connectionId, o), q)),
  );
}

function emitChildren(
  out: NavRow[],
  input: RowInput,
  connectionId: string,
  nodeKey: string,
  depth: number,
  q: string | null,
) {
  const node = input.nodes[nodeKey];
  if (!node) return;
  if (!q) {
    if (node.state === "loading") out.push({ type: "status", key: nodeKey + "#s", depth, status: "loading" });
    else if (node.state === "error")
      out.push({ type: "status", key: nodeKey + "#s", depth, status: "error", message: node.error });
    else if (node.items.length === 0) out.push({ type: "status", key: nodeKey + "#s", depth, status: "empty" });
  }
  for (const object of node.items) {
    const key = objectKey(connectionId, object);
    const container = isContainer(object);
    const selfHit = !!q && hit(object.name, q);
    const descendantHit = !!q && container && hasLoadedMatch(input, connectionId, key, q);
    if (q && !selfHit && !descendantHit) continue;
    const expanded = container && (input.expanded.has(key) || descendantHit);
    out.push({ type: "object", key, connectionId, depth, object, expandable: container, expanded });
    if (expanded) emitChildren(out, input, connectionId, key, depth + 1, descendantHit ? q : null);
  }
}

export function buildRows(input: RowInput): NavRow[] {
  const q = input.query.trim().toLowerCase();
  const folders = new Map<string, ConnectionConfig[]>();
  const loose: ConnectionConfig[] = [];
  const colors = new Map<string, string | null>();
  for (const f of input.folders ?? []) {
    folders.set(f.name, []);
    colors.set(f.name, f.color);
  }
  for (const c of input.connections) {
    if (c.folder) {
      const list = folders.get(c.folder);
      if (list) list.push(c);
      else folders.set(c.folder, [c]);
    } else loose.push(c);
  }

  const out: NavRow[] = [];
  const emitConnection = (c: ConnectionConfig, depth: number): boolean => {
    const nodeKey = connectionKey(c.id);
    const nameHit = !q || connectionMatches(c, q);
    const objectHit = !nameHit && hasLoadedMatch(input, c.id, nodeKey, q);
    if (!nameHit && !objectHit) return false;
    const expandable = c.engine !== "redis";
    const expanded = expandable && (input.expanded.has(nodeKey) || objectHit);
    out.push({
      type: "connection",
      key: c.id,
      nodeKey,
      depth,
      connection: c,
      expanded,
      expandable,
      connected: input.connected.has(c.id),
      connecting: input.connecting.has(c.id),
    });
    if (expanded) emitChildren(out, input, c.id, nodeKey, depth + 1, objectHit ? q : null);
    return true;
  };

  for (const name of [...folders.keys()].sort((a, b) => a.localeCompare(b))) {
    const members = folders.get(name)!;
    const key = folderKey(name);
    const folderRowAt = out.length;
    const open = !input.collapsedFolders.has(key);
    out.push({ type: "folder", key, name, depth: 0, expanded: open, count: members.length, color: colors.get(name) ?? null });
    // A filter opens every folder that still has a match and drops the rest.
    let shown = 0;
    if (open || q) for (const c of members) if (emitConnection(c, 1)) shown++;
    if (q && shown === 0 && !(members.length === 0 && hit(name, q))) out.splice(folderRowAt, 1);
    else if (q) (out[folderRowAt] as FolderRow).expanded = true;
  }
  for (const c of loose) emitConnection(c, 0);
  return out;
}
