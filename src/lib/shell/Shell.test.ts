import { beforeEach, describe, expect, it, vi } from "vitest";
import { render, screen, fireEvent, within } from "@testing-library/svelte";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn(() => Promise.resolve([])) }));

import App from "../../App.svelte";
import { shell } from "./shell-state.svelte";

beforeEach(() => {
  localStorage.clear();
  shell.sidebarVisible = true;
  shell.sidebarWidth = 280;
});

describe("App shell", () => {
  it("renders sidebar, workspace and status bar", () => {
    render(App);
    expect(screen.getByText("Connections")).toBeTruthy();
    expect(screen.getByText("Open a connection to start.")).toBeTruthy();
    expect(screen.getByText("Ready")).toBeTruthy();
  });

  it("resizes the sidebar with the keyboard within bounds", async () => {
    render(App);
    const sep = screen.getByRole("separator");
    expect(sep.getAttribute("aria-valuenow")).toBe("280");
    await fireEvent.keyDown(sep, { key: "ArrowRight" });
    expect(sep.getAttribute("aria-valuenow")).toBe("296");
    for (let i = 0; i < 40; i++) await fireEvent.keyDown(sep, { key: "ArrowLeft" });
    expect(sep.getAttribute("aria-valuenow")).toBe("200");
    expect(localStorage.getItem("natidb.sidebarWidth")).toBe("200");
  });

  it("Ctrl+B toggles the sidebar and Ctrl+K opens the command palette", async () => {
    render(App);
    await fireEvent.keyDown(window, { key: "b", ctrlKey: true });
    expect(screen.queryByRole("separator")).toBeNull();
    await fireEvent.keyDown(window, { key: "b", ctrlKey: true });
    expect(screen.getByRole("separator")).toBeTruthy();
    await fireEvent.keyDown(window, { key: "k", ctrlKey: true });
    // The palette chunk loads on first use.
    expect(await screen.findByRole("dialog", { name: "Command palette" })).toBeTruthy();
    const list = within(screen.getByRole("listbox"));
    expect(list.getByText("New connection")).toBeTruthy();
    expect(list.getByText("Switch theme…")).toBeTruthy();
    expect(list.getByText("Toggle sidebar")).toBeTruthy();
    expect(list.getByText("New script")).toBeTruthy();
  });
});
