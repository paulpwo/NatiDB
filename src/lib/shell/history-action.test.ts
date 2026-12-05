import { describe, expect, it, vi } from "vitest";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn(() => Promise.resolve([])) }));

import { rootActions } from "./actions";
import { historyPanel } from "../history/panel.svelte";

describe("Query history palette action", () => {
  it("is listed with its shortcut and opens the panel", async () => {
    historyPanel.open = false;
    const a = rootActions().find((x) => x.id === "query-history");
    expect(a?.label).toBe("Query history");
    expect(a?.shortcut).toMatch(/⇧H$|Shift\+H$/);
    await a!.run();
    expect(historyPanel.open).toBe(true);
  });
});
