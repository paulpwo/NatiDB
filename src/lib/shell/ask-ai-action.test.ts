import { afterEach, describe, expect, it, vi } from "vitest";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn(() => Promise.resolve([])) }));

import { askAi } from "../ai/askState.svelte";
import { workspace } from "../state/workspace.svelte";
import { rootActions } from "./actions";

afterEach(() => {
  vi.restoreAllMocks();
  askAi.close();
});

describe("Ask AI palette action", () => {
  it("is listed as Ask AI… with the Cmd/Ctrl+I shortcut and opens the panel on the active script", async () => {
    vi.spyOn(workspace, "active", "get").mockReturnValue({ id: "t1", kind: "sql" } as never);
    const a = rootActions().find((x) => x.id === "ask-ai");
    expect(a?.label).toBe("Ask AI…");
    expect(a?.shortcut).toMatch(/I$/);
    await a!.run();
    expect(askAi.openTabId).toBe("t1");
  });

  it("does nothing when the active tab is not a script", async () => {
    vi.spyOn(workspace, "active", "get").mockReturnValue({ id: "t2", kind: "table" } as never);
    await rootActions().find((x) => x.id === "ask-ai")!.run();
    expect(askAi.openTabId).toBeNull();
  });
});
