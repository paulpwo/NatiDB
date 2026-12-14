/*
 * Connections and open sessions, shared by the navigator, the workspace and the status bar.
 * Owner: T5. Other units only call the members declared here; the signatures are the seam.
 */
import { connect, deleteConnection, disconnect, listConnections, saveConnection } from "../api";
import { toast } from "../ui/toast.svelte";
import type { ConnectionConfig, SecretsInput, SessionInfo } from "../api/types";

class SessionsState {
  /** Saved connections, in display order. */
  connections = $state<ConnectionConfig[]>([]);
  /** Open sessions keyed by connection id. */
  sessions = $state<Record<string, SessionInfo>>({});
  /** Connection ids with a connect in flight. */
  connecting = $state<Record<string, true>>({});

  #pending = new Map<string, Promise<SessionInfo>>();

  connectionById(id: string | null | undefined): ConnectionConfig | undefined {
    return id ? this.connections.find((c) => c.id === id) : undefined;
  }

  sessionFor(connectionId: string | null | undefined): SessionInfo | undefined {
    return connectionId ? this.sessions[connectionId] : undefined;
  }

  isConnecting(connectionId: string): boolean {
    return connectionId in this.connecting;
  }

  /** Loads saved connections from the backend. */
  async load(): Promise<void> {
    this.connections = await listConnections();
  }

  /** Returns the open session for a connection, connecting first when needed. */
  async ensureSession(connectionId: string): Promise<SessionInfo> {
    const open = this.sessions[connectionId];
    if (open) return open;
    const inFlight = this.#pending.get(connectionId);
    if (inFlight) return inFlight;

    this.connecting[connectionId] = true;
    const attempt = connect(connectionId)
      .then((info) => {
        this.sessions[connectionId] = info;
        if (info.notice) toast.warning(info.notice);
        return info;
      })
      .finally(() => {
        this.#pending.delete(connectionId);
        delete this.connecting[connectionId];
      });
    this.#pending.set(connectionId, attempt);
    return attempt;
  }

  async disconnect(connectionId: string): Promise<void> {
    const session = this.sessions[connectionId];
    if (!session) return;
    await disconnect(session.sessionId);
    delete this.sessions[connectionId];
  }

  /** Saves a connection (empty id = new) and keeps the list in sync. Secrets: undefined keeps, "" deletes. */
  async save(config: ConnectionConfig, secrets: SecretsInput): Promise<ConnectionConfig> {
    const saved = await saveConnection(config, secrets);
    const at = this.connections.findIndex((c) => c.id === saved.id);
    if (at >= 0) this.connections[at] = saved;
    else this.connections.push(saved);
    return saved;
  }

  /** Moves a connection into a folder (null = root). Secrets are untouched. */
  async setFolder(connectionId: string, folder: string | null): Promise<ConnectionConfig | undefined> {
    const c = this.connectionById(connectionId);
    if (!c) return undefined;
    return this.save({ ...$state.snapshot(c), folder }, {});
  }

  /** Closes the session, deletes the connection and its secrets. */
  async remove(connectionId: string): Promise<void> {
    await this.disconnect(connectionId);
    await deleteConnection(connectionId);
    this.connections = this.connections.filter((c) => c.id !== connectionId);
  }

  /** Saves a copy. Secrets are write-only, so the copy starts without them. */
  async duplicate(connectionId: string): Promise<ConnectionConfig | undefined> {
    const original = this.connectionById(connectionId);
    if (!original) return undefined;
    return this.save({ ...structuredClone($state.snapshot(original)), id: "", name: `${original.name} (copy)` }, {});
  }
}

export const sessions = new SessionsState();
