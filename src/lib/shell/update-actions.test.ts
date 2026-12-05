import { describe, expect, it, vi } from "vitest";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn(() => Promise.resolve([])) }));

import { rootActions } from "./actions";
import { updates } from "../updater/updates";

describe("update palette actions", () => {
  it("lists both actions", () => {
    const ids = rootActions().map((a) => a.id);
    expect(ids).toContain("check-updates");
    expect(ids).toContain("toggle-auto-update");
    expect(rootActions().find((a) => a.id === "check-updates")?.label).toBe("Check for updates…");
  });

  it("toggles automatic checks", async () => {
    const before = updates.autoEnabled;
    await rootActions().find((a) => a.id === "toggle-auto-update")!.run();
    expect(updates.autoEnabled).toBe(!before);
    updates.setAuto(before);
  });
});
