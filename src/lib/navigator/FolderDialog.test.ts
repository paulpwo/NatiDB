import { beforeEach, describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen } from "@testing-library/svelte";
import { tick } from "svelte";
import { conn } from "../connections/fixtures";

const api = vi.hoisted(() => ({
  listObjects: vi.fn(),
  connect: vi.fn(),
  disconnect: vi.fn(),
  listConnections: vi.fn(),
  saveConnection: vi.fn(),
  deleteConnection: vi.fn(),
  toAppError: (e: { message: string }) => e,
}));
vi.mock("../api", () => api);
vi.mock("../state/workspace.svelte", () => ({ workspace: {} }));

import { sessions } from "../state/sessions.svelte";
import { settings } from "../settings/settings.svelte";
import FolderDialog from "./FolderDialog.svelte";
import { folderDialog } from "./nav-state.svelte";

async function type(input: HTMLInputElement, text: string) {
  // Character by character, like a keyboard: each input event must keep what is already there.
  for (const ch of text) {
    input.value = input.value + ch;
    await fireEvent.input(input);
    await tick();
  }
}

beforeEach(() => {
  api.saveConnection.mockReset();
  api.saveConnection.mockImplementation(async (c: unknown) => c);
  sessions.connections = [conn({ id: "p", name: "PG" })];
  localStorage.clear();
  settings.set("navFolders", []);
  folderDialog.open = false;
});

describe("FolderDialog", () => {
  it("keeps the typed name and creates the folder", async () => {
    render(FolderDialog);
    folderDialog.show("new");
    const input = (await screen.findByLabelText("Folder name")) as HTMLInputElement;
    await type(input, "Prod");
    expect(input.value).toBe("Prod");
    await fireEvent.click(screen.getByRole("button", { name: "Create" }));
    await tick();
    expect(settings.values.navFolders.map((f) => f.name)).toEqual(["Prod"]);
    expect(folderDialog.open).toBe(false);
  });

  it("prefills the current name when renaming and keeps edits", async () => {
    settings.set("navFolders", [{ name: "Old", color: null }]);
    render(FolderDialog);
    folderDialog.show("rename", "Old");
    const input = (await screen.findByLabelText("Folder name")) as HTMLInputElement;
    expect(input.value).toBe("Old");
    await type(input, "er");
    expect(input.value).toBe("Older");
  });

  it("moves a connection into a folder created from the move dialog", async () => {
    render(FolderDialog);
    folderDialog.show("move", "p");
    const select = (await screen.findByLabelText("Folder")) as HTMLSelectElement;
    select.value = "\u0000new";
    await fireEvent.change(select);
    await tick();
    const input = (await screen.findByLabelText("Folder name")) as HTMLInputElement;
    await type(input, "Staging");
    expect(input.value).toBe("Staging");
    await fireEvent.click(screen.getByRole("button", { name: "Move" }));
    await vi.waitFor(() => expect(api.saveConnection).toHaveBeenCalled());
    expect(api.saveConnection.mock.calls[0][0]).toMatchObject({ id: "p", folder: "Staging" });
  });
});
