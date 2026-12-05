import { afterEach, describe, expect, it, vi } from "vitest";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn(() => Promise.resolve([])) }));

import { askAi } from "../ai/askState.svelte";
import { workspace } from "../state/workspace.svelte";
import { dispatchMenu } from "./menuEvents";

afterEach(() => {
  vi.restoreAllMocks();
  askAi.close();
});

describe("ask-ai menu item", () => {
  it("opens the panel on the active script tab", async () => {
    vi.spyOn(workspace, "active", "get").mockReturnValue({ id: "t1", kind: "sql" } as never);
    await dispatchMenu("ask-ai");
    expect(askAi.openTabId).toBe("t1");
  });

  it("does nothing without a script tab (no tab, or a table tab)", async () => {
    const active = vi.spyOn(workspace, "active", "get").mockReturnValue(undefined);
    await dispatchMenu("ask-ai");
    expect(askAi.openTabId).toBeNull();
    active.mockReturnValue({ id: "t2", kind: "table" } as never);
    await dispatchMenu("ask-ai");
    expect(askAi.openTabId).toBeNull();
  });
});
