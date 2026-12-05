import { fireEvent, render, screen, within } from "@testing-library/svelte";
import { tick } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

vi.mock("@tauri-apps/api/app", () => ({ getVersion: vi.fn(async () => "1.2.3") }));
vi.mock("../ui/confirm.svelte", async (orig) => ({
  ...(await orig<typeof import("../ui/confirm.svelte")>()),
  confirmAsk: vi.fn(async () => true),
}));

import { confirmAsk } from "../ui/confirm.svelte";
import { DEFAULTS } from "./schema";
import { settings } from "./settings.svelte";
import { settingsScreen } from "./screenState.svelte";
import SettingsScreen from "./SettingsScreen.svelte";

beforeEach(() => {
  localStorage.clear();
  settings.reset();
  vi.mocked(confirmAsk).mockClear();
});
afterEach(() => {
  settingsScreen.close();
  localStorage.clear();
});

async function openScreen() {
  const view = render(SettingsScreen);
  settingsScreen.open();
  await tick();
  return view;
}

describe("SettingsScreen", () => {
  it("renders nothing while closed and a dialog when opened and closed again", async () => {
    render(SettingsScreen);
    expect(screen.queryByRole("dialog")).toBeNull();
    settingsScreen.open();
    expect(settingsScreen.isOpen).toBe(true);
    expect(await screen.findByRole("dialog", { name: "Settings" })).toBeTruthy();
    settingsScreen.close();
    await tick();
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("Escape closes it", async () => {
    await openScreen();
    await fireEvent.keyDown(screen.getByRole("dialog"), { key: "Escape" });
    expect(settingsScreen.isOpen).toBe(false);
  });

  it("changing a number setting applies it live and clamps", async () => {
    await openScreen();
    const input = screen.getByLabelText("UI font size") as HTMLInputElement;
    await fireEvent.change(input, { target: { value: "16" } });
    expect(settings.values.uiFontSize).toBe(16);
    expect(document.documentElement.style.getPropertyValue("--fs-ui")).toBe("16px");
    await fireEvent.change(input, { target: { value: "99" } });
    expect(settings.values.uiFontSize).toBe(18);
    expect(input.value).toBe("18");
  });

  it("changing a choice and a switch updates the store", async () => {
    await openScreen();
    await fireEvent.change(screen.getByLabelText("Grid density"), { target: { value: "spacious" } });
    expect(settings.values.gridDensity).toBe("spacious");
    await fireEvent.click(screen.getByRole("tab", { name: "Editor" }));
    await fireEvent.click(screen.getByRole("switch", { name: "Word wrap" }));
    expect(settings.values.wordWrap).toBe(true);
    await fireEvent.click(screen.getByRole("tab", { name: "Updates" }));
    await fireEvent.click(screen.getByRole("switch", { name: "Check for updates automatically" }));
    expect(localStorage.getItem("natidb.update.auto")).toBe("off");
  });

  it("search filters settings by name", async () => {
    await openScreen();
    expect(screen.queryByLabelText("Tab size")).toBeNull();
    await fireEvent.input(screen.getByRole("searchbox", { name: "Search settings" }), { target: { value: "tab" } });
    expect(screen.getByLabelText("Tab size")).toBeTruthy();
    expect(screen.queryByLabelText("UI font size")).toBeNull();
    await fireEvent.input(screen.getByRole("searchbox", { name: "Search settings" }), { target: { value: "font" } });
    expect(screen.getByLabelText("UI font size")).toBeTruthy();
    expect(screen.getByLabelText("Code font family")).toBeTruthy();
    expect(screen.queryByLabelText("Tab size")).toBeNull();
    await fireEvent.input(screen.getByRole("searchbox", { name: "Search settings" }), { target: { value: "qqqq" } });
    expect(screen.getByText(/No settings match/)).toBeTruthy();
  });

  it("sections switch the visible settings", async () => {
    await openScreen();
    expect(screen.queryByLabelText("Tab size")).toBeNull();
    await fireEvent.click(screen.getByRole("tab", { name: "Editor" }));
    expect(screen.getByLabelText("Tab size")).toBeTruthy();
    expect(screen.queryByLabelText("UI font size")).toBeNull();
  });

  it("resets one section after confirmation, and not when declined", async () => {
    await openScreen();
    settings.set("uiFontSize", 17);
    vi.mocked(confirmAsk).mockResolvedValueOnce(false);
    await fireEvent.click(screen.getByRole("button", { name: "Reset section" }));
    await tick();
    expect(settings.values.uiFontSize).toBe(17);
    await fireEvent.click(screen.getByRole("button", { name: "Reset section" }));
    await vi.waitFor(() => expect(settings.values.uiFontSize).toBe(DEFAULTS.uiFontSize));
    expect(confirmAsk).toHaveBeenCalledTimes(2);
  });

  it("resets everything after confirmation", async () => {
    await openScreen();
    settings.set("tabSize", 8);
    settings.set("uiFontSize", 17);
    await fireEvent.click(screen.getByRole("button", { name: "Reset all to defaults" }));
    await vi.waitFor(() => expect(settings.values).toEqual(DEFAULTS));
  });

  it("About shows the app version", async () => {
    await openScreen();
    await fireEvent.click(screen.getByRole("tab", { name: "About" }));
    expect(await screen.findByText("1.2.3")).toBeTruthy();
    const dialog = screen.getByRole("dialog");
    expect(within(dialog).getAllByText(/github.com\/paulpwo\/NatiDB/).length).toBe(2);
  });

  it("About credits the developer", async () => {
    await openScreen();
    await fireEvent.click(screen.getByRole("tab", { name: "About" }));
    expect(await screen.findByText("Developer")).toBeTruthy();
    expect(screen.getByText("Paul Osinga")).toBeTruthy();
  });
});
