import { describe, expect, it, vi } from "vitest";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn(() => Promise.resolve([])) }));

import { settingsScreen } from "../settings/screenState.svelte";
import { rootActions } from "./actions";

describe("settings palette action", () => {
  it("is listed as Settings… with the Cmd/Ctrl+, shortcut and opens the screen", async () => {
    const a = rootActions().find((x) => x.id === "settings");
    expect(a?.label).toBe("Settings…");
    expect(a?.shortcut).toMatch(/,$/);
    settingsScreen.close();
    await a!.run();
    expect(settingsScreen.isOpen).toBe(true);
    settingsScreen.close();
  });
});
