import { beforeEach, describe, expect, it, vi } from "vitest";
import type { ConnectionConfig, SessionInfo } from "../api/types";
import { conn } from "./fixtures";

const api = vi.hoisted(() => ({
  listConnections: vi.fn(),
  connect: vi.fn(),
  disconnect: vi.fn(),
  saveConnection: vi.fn(),
  deleteConnection: vi.fn(),
}));
vi.mock("../api", () => api);

import { sessions } from "../state/sessions.svelte";
import { toast } from "../ui/toast.svelte";

const info = (id: string): SessionInfo => ({
  sessionId: "s-" + id,
  connectionId: id,
  engine: "postgres",
  serverVersion: "17.0",
});

beforeEach(() => {
  Object.values(api).forEach((f) => f.mockReset());
  sessions.connections = [];
  sessions.sessions = {};
});

describe("session notice (R2-8)", () => {
  beforeEach(() => {
    toast.items = [];
  });
  it("shows the notice once as a warning toast when the connect returns one", async () => {
    api.connect.mockResolvedValue({ ...info("c1"), notice: "TLS fell back to plaintext" });
    await sessions.ensureSession("c1");
    await sessions.ensureSession("c1");
    expect(toast.items).toHaveLength(1);
    expect(toast.items[0]).toMatchObject({ kind: "warning", message: "TLS fell back to plaintext" });
  });
  it("shows no toast without a notice", async () => {
    api.connect.mockResolvedValue(info("c1"));
    await sessions.ensureSession("c1");
    expect(toast.items).toHaveLength(0);
  });
});

describe("sessions", () => {
  it("load fills the connections list", async () => {
    api.listConnections.mockResolvedValue([conn(), conn({ id: "c2", name: "Other" })]);
    await sessions.load();
    expect(sessions.connections.map((c) => c.id)).toEqual(["c1", "c2"]);
    expect(sessions.connectionById("c2")?.name).toBe("Other");
    expect(sessions.connectionById(null)).toBeUndefined();
  });

  it("ensureSession connects once and reuses the session", async () => {
    api.connect.mockResolvedValue(info("c1"));
    const a = await sessions.ensureSession("c1");
    const b = await sessions.ensureSession("c1");
    expect(a).toEqual(info("c1"));
    expect(b).toEqual(a);
    expect(api.connect).toHaveBeenCalledTimes(1);
    expect(sessions.sessionFor("c1")?.sessionId).toBe("s-c1");
  });

  it("concurrent ensureSession calls share one connect", async () => {
    let resolve!: (v: SessionInfo) => void;
    api.connect.mockReturnValue(new Promise<SessionInfo>((r) => (resolve = r)));
    const p1 = sessions.ensureSession("c1");
    const p2 = sessions.ensureSession("c1");
    expect(sessions.isConnecting("c1")).toBe(true);
    resolve(info("c1"));
    expect(await p1).toBe(await p2);
    expect(api.connect).toHaveBeenCalledTimes(1);
    expect(sessions.isConnecting("c1")).toBe(false);
  });

  it("a failed connect leaves no session and can be retried", async () => {
    api.connect.mockRejectedValueOnce({ code: "database", message: "refused" });
    await expect(sessions.ensureSession("c1")).rejects.toMatchObject({ message: "refused" });
    expect(sessions.sessionFor("c1")).toBeUndefined();
    api.connect.mockResolvedValue(info("c1"));
    await expect(sessions.ensureSession("c1")).resolves.toEqual(info("c1"));
  });

  it("disconnect closes the backend session and forgets it", async () => {
    api.connect.mockResolvedValue(info("c1"));
    await sessions.ensureSession("c1");
    await sessions.disconnect("c1");
    expect(api.disconnect).toHaveBeenCalledWith("s-c1");
    expect(sessions.sessionFor("c1")).toBeUndefined();
  });

  it("disconnect without a session is a no-op", async () => {
    await sessions.disconnect("nope");
    expect(api.disconnect).not.toHaveBeenCalled();
  });

  it("save inserts new connections and replaces edited ones in place", async () => {
    sessions.connections = [conn(), conn({ id: "c2", name: "B" })];
    api.saveConnection.mockResolvedValueOnce(conn({ name: "Renamed" }));
    const saved = await sessions.save(conn({ name: "Renamed" }), { password: "x" });
    expect(saved.name).toBe("Renamed");
    expect(api.saveConnection).toHaveBeenCalledWith(expect.objectContaining({ name: "Renamed" }), { password: "x" });
    expect(sessions.connections.map((c) => c.name)).toEqual(["Renamed", "B"]);
    api.saveConnection.mockResolvedValueOnce(conn({ id: "c3", name: "New" }));
    await sessions.save(conn({ id: "", name: "New" }), {});
    expect(sessions.connections.map((c) => c.id)).toEqual(["c1", "c2", "c3"]);
  });

  it("remove disconnects, deletes and drops the connection", async () => {
    sessions.connections = [conn(), conn({ id: "c2" })];
    api.connect.mockResolvedValue(info("c1"));
    await sessions.ensureSession("c1");
    await sessions.remove("c1");
    expect(api.disconnect).toHaveBeenCalledWith("s-c1");
    expect(api.deleteConnection).toHaveBeenCalledWith("c1");
    expect(sessions.connections.map((c) => c.id)).toEqual(["c2"]);
  });

  it("duplicate saves a copy with a new name and no id", async () => {
    sessions.connections = [conn({ name: "Prod", color: "#e5484d" })];
    api.saveConnection.mockImplementation(async (c: ConnectionConfig) => ({ ...c, id: "c9" }));
    const copy = await sessions.duplicate("c1");
    expect(api.saveConnection).toHaveBeenCalledWith(
      expect.objectContaining({ id: "", name: "Prod (copy)", color: "#e5484d" }),
      {},
    );
    expect(copy?.id).toBe("c9");
  });
});
