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

const next = () => fireEvent.click(screen.getByRole("button", { name: "Next" }));
async function toAppearance() {
  await next();
  await next();
  await next();
}

describe("ConnectionDialog", () => {
  it("starts on the engine step with one card per engine and PostgreSQL selected", async () => {
    render(ConnectionDialog);
    connectionDialog.openNew();
    const radios = await screen.findAllByRole("radio");
    expect(radios.map((r) => r.textContent?.trim())).toEqual(["MySQL", "MariaDB", "PostgreSQL", "SQLite", "Redis"]);
    expect(screen.getByRole("radio", { name: "PostgreSQL" }).getAttribute("aria-checked")).toBe("true");
    expect(screen.getByRole("button", { name: "Engine" }).getAttribute("aria-current")).toBe("step");
  });

  it("picking a card changes the engine and its default port; arrow keys move the choice", async () => {
    render(ConnectionDialog);
    connectionDialog.openNew();
    await fireEvent.click(await screen.findByRole("radio", { name: "MySQL" }));
    expect(screen.getByRole("radio", { name: "MySQL" }).getAttribute("aria-checked")).toBe("true");
    await fireEvent.keyDown(screen.getByRole("radio", { name: "MySQL" }), { key: "ArrowRight" });
    expect(screen.getByRole("radio", { name: "MariaDB" }).getAttribute("aria-checked")).toBe("true");
    await fireEvent.click(screen.getByRole("radio", { name: "Redis" }));
    await next();
    expect((screen.getByLabelText("Port") as HTMLInputElement).value).toBe("6379");
  });

  it("Next validates the current step and stays put on errors", async () => {
    render(ConnectionDialog);
    connectionDialog.openNew();
    await screen.findAllByRole("radio");
    await next();
    await fireEvent.input(await screen.findByLabelText("Host"), { target: { value: "" } });
    await next();
    expect(await screen.findByText("Host is required.")).toBeTruthy();
    expect(screen.getByRole("button", { name: "Connection" }).getAttribute("aria-current")).toBe("step");
  });

  it("new connections can only jump back to visited steps; Back works", async () => {
    render(ConnectionDialog);
    connectionDialog.openNew();
    await screen.findAllByRole("radio");
    expect((screen.getByRole("button", { name: "Appearance" }) as HTMLButtonElement).disabled).toBe(true);
    await next();
    await next();
    expect((screen.getByRole("button", { name: "Security" }) as HTMLButtonElement).getAttribute("aria-current")).toBe("step");
    await fireEvent.click(screen.getByRole("button", { name: "Engine" }));
    expect(await screen.findAllByRole("radio")).toHaveLength(5);
    expect((screen.getByRole("button", { name: "Security" }) as HTMLButtonElement).disabled).toBe(false);
    await fireEvent.click(screen.getByRole("button", { name: "Next" }));
    await fireEvent.click(screen.getByRole("button", { name: "Back" }));
    expect(screen.getByRole("button", { name: "Engine" }).getAttribute("aria-current")).toBe("step");
  });

  it("rejects an empty name with an inline error and does not save", async () => {
    render(ConnectionDialog);
    connectionDialog.openNew();
    await screen.findAllByRole("radio");
    await toAppearance();
    await fireEvent.click(await screen.findByRole("button", { name: "Save" }));
    expect(await screen.findByText("Give the connection a name.")).toBeTruthy();
    expect(api.saveConnection).not.toHaveBeenCalled();
  });

  it("saves a new connection with the typed password as a secret", async () => {
    api.saveConnection.mockImplementation(async (c: object) => ({ ...c, id: "new" }));
    render(ConnectionDialog);
    connectionDialog.openNew();
    await screen.findAllByRole("radio");
    await next();
    await fireEvent.input(await screen.findByLabelText("Password"), { target: { value: "s3cret" } });
    await next();
    await next();
    await fireEvent.input(await screen.findByLabelText("Name"), { target: { value: "Prod" } });
    await fireEvent.click(screen.getByRole("button", { name: "Save" }));
    await waitFor(() => expect(api.saveConnection).toHaveBeenCalled());
    const [config, secrets] = api.saveConnection.mock.calls[0];
    expect(config).toMatchObject({ id: "", name: "Prod", engine: "postgres", port: 5432 });
    expect(secrets).toEqual({ password: "s3cret" });
    await waitFor(() => expect(connectionDialog.open).toBe(false));
  });

  it("editing opens on the connection step, allows any step and keeps the stored password", async () => {
    sessions.connections = [conn({ id: "c1", name: "Local" })];
    api.secretsPresence.mockResolvedValue({ password: true, sshPassword: false, sshKeyPassphrase: false });
    api.saveConnection.mockImplementation(async (c: object) => c);
    render(ConnectionDialog);
    await connectionDialog.openEdit("c1");
    expect(await screen.findByText("Saved in keychain")).toBeTruthy();
    expect((screen.getByRole("button", { name: "Appearance" }) as HTMLButtonElement).disabled).toBe(false);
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

  it("test connection shows elapsed time and server version, or the full error", async () => {
    api.testConnection.mockResolvedValueOnce({ ok: true, serverVersion: "17.0", message: null, elapsedMs: 42 });
    render(ConnectionDialog);
    connectionDialog.openNew();
    await screen.findAllByRole("radio");
    await toAppearance();
    await fireEvent.input(await screen.findByLabelText("Name"), { target: { value: "T" } });
    await fireEvent.click(screen.getByRole("button", { name: "Test connection" }));
    expect(await screen.findByText(/Connected in 42 ms · 17\.0/)).toBeTruthy();
    api.testConnection.mockRejectedValueOnce({ code: "database", message: "password authentication failed" });
    await fireEvent.click(screen.getByRole("button", { name: "Test connection" }));
    expect(await screen.findByText("password authentication failed")).toBeTruthy();
  });

  it("tests a connection before it has a name", async () => {
    api.testConnection.mockResolvedValueOnce({ ok: true, serverVersion: "8.4", message: null, elapsedMs: 7 });
    render(ConnectionDialog);
    connectionDialog.openNew();
    await screen.findAllByRole("radio");
    await toAppearance();
    await fireEvent.click(screen.getByRole("button", { name: "Test connection" }));
    expect(await screen.findByText(/Connected in 7 ms/)).toBeTruthy();
    expect(screen.queryByText("Give the connection a name.")).toBeNull();
    // The core validates the config it tests, so an unnamed draft is tested under a placeholder name.
    expect(api.testConnection.mock.calls[0][0].name).toBe("Connection test");
  });

  it("shows a long error in full, plus a protocol hint", async () => {
    const message =
      "database error: could not connect to localhost:3308: encountered unexpected or invalid data while reading the startup response from the server";
    api.testConnection.mockRejectedValueOnce({ code: "database", message });
    render(ConnectionDialog);
    connectionDialog.openNew();
    await screen.findAllByRole("radio");
    await toAppearance();
    await fireEvent.input(await screen.findByLabelText("Name"), { target: { value: "T" } });
    await fireEvent.click(screen.getByRole("button", { name: "Test connection" }));
    expect((await screen.findByText(message)).textContent).toBe(message);
    expect(screen.getByText("This port does not speak PostgreSQL. Is it a MySQL/MariaDB port?")).toBeTruthy();
  });

  it("SQLite swaps host/port for a file field and skips the security step", async () => {
    render(ConnectionDialog);
    connectionDialog.openNew();
    await fireEvent.click(await screen.findByRole("radio", { name: "SQLite" }));
    expect((screen.getByRole("button", { name: "Security" }) as HTMLButtonElement).disabled).toBe(true);
    await next();
    expect(await screen.findByLabelText("Database file")).toBeTruthy();
    expect(screen.queryByLabelText("Host")).toBeNull();
    await fireEvent.input(screen.getByLabelText("Database file"), { target: { value: "/tmp/a.db" } });
    await next();
    expect(screen.getByRole("button", { name: "Appearance" }).getAttribute("aria-current")).toBe("step");
  });
});
