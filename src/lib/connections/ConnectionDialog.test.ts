import { beforeEach, describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen, waitFor } from "@testing-library/svelte";

const api = vi.hoisted(() => ({
  listConnections: vi.fn(),
  connect: vi.fn(),
  disconnect: vi.fn(),
  saveConnection: vi.fn(),
  deleteConnection: vi.fn(),
  testConnection: vi.fn(),
  secretsPresence: vi.fn(),
  toAppError: (e: { message: string }) => e,
}));
vi.mock("../api", () => api);

import { sessions } from "../state/sessions.svelte";
import { connectionDialog } from "./dialog.svelte";
import { conn } from "./fixtures";
import ConnectionDialog from "./ConnectionDialog.svelte";

beforeEach(() => {
  Object.values(api).forEach((f) => typeof f === "function" && "mockReset" in f && f.mockReset());
  sessions.connections = [];
  sessions.sessions = {};
  connectionDialog.open = false;
});

describe("ConnectionDialog", () => {
  it("rejects an empty form with inline errors and does not save", async () => {
    render(ConnectionDialog);
    connectionDialog.openNew();
    await fireEvent.click(await screen.findByRole("button", { name: "Save" }));
    expect(await screen.findByText("Give the connection a name.")).toBeTruthy();
    expect(api.saveConnection).not.toHaveBeenCalled();
  });

  it("saves a new connection with the typed password as a secret", async () => {
    api.saveConnection.mockImplementation(async (c: object) => ({ ...c, id: "new" }));
    render(ConnectionDialog);
    connectionDialog.openNew();
    await fireEvent.input(await screen.findByLabelText("Name"), { target: { value: "Prod" } });
    await fireEvent.input(screen.getByLabelText("Password"), { target: { value: "s3cret" } });
    await fireEvent.click(screen.getByRole("button", { name: "Save" }));
    await waitFor(() => expect(api.saveConnection).toHaveBeenCalled());
    const [config, secrets] = api.saveConnection.mock.calls[0];
    expect(config).toMatchObject({ id: "", name: "Prod", engine: "postgres", port: 5432 });
    expect(secrets).toEqual({ password: "s3cret" });
    await waitFor(() => expect(connectionDialog.open).toBe(false));
  });

  it("editing keeps the stored password (empty secrets) and shows the keychain indicator", async () => {
    sessions.connections = [conn({ id: "c1", name: "Local" })];
    api.secretsPresence.mockResolvedValue({ password: true, sshPassword: false, sshKeyPassphrase: false });
    api.saveConnection.mockImplementation(async (c: object) => c);
    render(ConnectionDialog);
    await connectionDialog.openEdit("c1");
    expect(await screen.findByText("Saved in keychain")).toBeTruthy();
    await fireEvent.click(screen.getByRole("button", { name: "Save" }));
    await waitFor(() => expect(api.saveConnection).toHaveBeenCalled());
    expect(api.saveConnection.mock.calls[0][1]).toEqual({});
  });

  it("Remove deletes the stored password on save (empty string)", async () => {
    sessions.connections = [conn({ id: "c1", name: "Local" })];
    api.secretsPresence.mockResolvedValue({ password: true, sshPassword: false, sshKeyPassphrase: false });
    api.saveConnection.mockImplementation(async (c: object) => c);
    render(ConnectionDialog);
    await connectionDialog.openEdit("c1");
    await screen.findByText("Saved in keychain");
    await fireEvent.click(screen.getByRole("button", { name: "Remove" }));
    await fireEvent.click(screen.getByRole("button", { name: "Save" }));
    await waitFor(() => expect(api.saveConnection).toHaveBeenCalled());
    expect(api.saveConnection.mock.calls[0][1]).toEqual({ password: "" });
  });

  it("test connection shows elapsed time and server version, or the error", async () => {
    api.testConnection.mockResolvedValueOnce({ ok: true, serverVersion: "17.0", message: null, elapsedMs: 42 });
    render(ConnectionDialog);
    connectionDialog.openNew();
    await fireEvent.input(await screen.findByLabelText("Name"), { target: { value: "T" } });
    await fireEvent.click(screen.getByRole("button", { name: "Test connection" }));
    expect(await screen.findByText(/Connected in 42 ms · 17\.0/)).toBeTruthy();
    api.testConnection.mockRejectedValueOnce({ code: "database", message: "password authentication failed" });
    await fireEvent.click(screen.getByRole("button", { name: "Test connection" }));
    expect(await screen.findByText("password authentication failed")).toBeTruthy();
  });

  it("switching the engine to SQLite swaps host/port for a file field and hides ssh/tls", async () => {
    render(ConnectionDialog);
    connectionDialog.openNew();
    const engine = (await screen.findByLabelText("Engine")) as HTMLSelectElement;
    await fireEvent.change(engine, { target: { value: "sqlite" } });
    expect(await screen.findByLabelText("Database file")).toBeTruthy();
    expect(screen.queryByLabelText("Host")).toBeNull();
    expect((screen.getByRole("tab", { name: "SSH tunnel" }) as HTMLButtonElement).disabled).toBe(true);
  });
});
