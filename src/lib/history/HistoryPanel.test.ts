import { beforeEach, describe, expect, it, vi } from "vitest";
import { render, screen, fireEvent, waitFor } from "@testing-library/svelte";

const { historyList, workspace, toast } = vi.hoisted(() => ({
  historyList: vi.fn(),
  workspace: {
    active: { connectionId: "c1" } as { connectionId: string } | undefined,
    activeId: "tab-new" as string | null,
    openNewScript: vi.fn(),
    setContent: vi.fn(),
  },
  toast: { success: vi.fn(), error: vi.fn(), info: vi.fn() },
}));
vi.mock("../api/history", () => ({ historyList }));
vi.mock("../state/workspace.svelte", () => ({ workspace }));
vi.mock("../ui/toast.svelte", () => ({ toast }));

import HistoryPanel from "./HistoryPanel.svelte";
import { historyPanel } from "./panel.svelte";
import type { HistoryEntry } from "../api/types";

function entry(over: Partial<HistoryEntry>): HistoryEntry {
  return {
    id: "e1",
    connectionId: "c1",
    sql: "SELECT 1",
    executedAt: new Date(Date.now() - 120_000).toISOString(),
    elapsedMs: 12,
    ok: true,
    rows: 1,
    ...over,
  };
}

const sample = [
  entry({ id: "e2", sql: "SELECT * FROM users WHERE id = 2" }),
  entry({ id: "e1", sql: "UPDATE broken SET x = 1", ok: false, rows: null, elapsedMs: 0 }),
];

let writeText: ReturnType<typeof vi.fn>;

beforeEach(() => {
  historyPanel.open = false;
  historyList.mockReset().mockResolvedValue(sample);
  workspace.active = { connectionId: "c1" };
  workspace.activeId = "tab-new";
  workspace.openNewScript.mockReset().mockResolvedValue(undefined);
  workspace.setContent.mockReset();
  toast.success.mockReset();
  toast.error.mockReset();
  writeText = vi.fn().mockResolvedValue(undefined);
  Object.defineProperty(navigator, "clipboard", { value: { writeText }, configurable: true });
});

describe("HistoryPanel", () => {
  it("is closed until opened, then lists the active connection's entries newest first", async () => {
    render(HistoryPanel);
    expect(screen.queryByRole("dialog", { name: "Query history" })).toBeNull();
    historyPanel.show();
    const rows = await screen.findAllByRole("option");
    expect(rows).toHaveLength(2);
    expect(historyList).toHaveBeenCalledWith("c1", expect.any(Number), undefined);
    expect(rows[0].textContent).toContain("SELECT * FROM users WHERE id = 2");
    expect(rows[0].textContent).toContain("2 min ago");
    expect(rows[0].textContent).toContain("12 ms");
    expect(rows[0].getAttribute("data-ok")).toBe("true");
    expect(rows[1].getAttribute("data-ok")).toBe("false");
  });

  it("Ctrl+Shift+H toggles it", async () => {
    render(HistoryPanel);
    await fireEvent.keyDown(window, { key: "H", ctrlKey: true, shiftKey: true });
    expect(await screen.findByRole("dialog", { name: "Query history" })).toBeTruthy();
    await fireEvent.keyDown(window, { key: "H", metaKey: true, shiftKey: true });
    expect(screen.queryByRole("dialog", { name: "Query history" })).toBeNull();
  });

  it("filters through the backend as the user types", async () => {
    render(HistoryPanel);
    historyPanel.show();
    await screen.findAllByRole("option");
    historyList.mockResolvedValue([sample[0]]);
    await fireEvent.input(screen.getByRole("searchbox", { name: "Search history" }), { target: { value: " users " } });
    await waitFor(() => expect(historyList).toHaveBeenLastCalledWith("c1", expect.any(Number), "users"));
    await waitFor(() => expect(screen.getAllByRole("option")).toHaveLength(1));
  });

  it("selecting an entry copies its SQL and offers Open in new script", async () => {
    render(HistoryPanel);
    historyPanel.show();
    const rows = await screen.findAllByRole("option");
    expect(screen.queryByRole("button", { name: "Open in new script" })).toBeNull();
    await fireEvent.click(rows[0]);
    expect(writeText).toHaveBeenCalledWith("SELECT * FROM users WHERE id = 2");
    await waitFor(() => expect(toast.success).toHaveBeenCalled());
    await fireEvent.click(screen.getByRole("button", { name: "Open in new script" }));
    await waitFor(() => expect(workspace.openNewScript).toHaveBeenCalledWith("c1", "SELECT * FROM users WHERE id = 2"));
    expect(screen.queryByRole("dialog", { name: "Query history" })).toBeNull();
  });

  it("shows an empty state, a no-connection state and load errors", async () => {
    historyList.mockResolvedValue([]);
    render(HistoryPanel);
    historyPanel.show();
    expect(await screen.findByText("No queries yet.")).toBeTruthy();
    historyPanel.close();
    workspace.active = undefined;
    historyList.mockClear();
    historyPanel.show();
    expect(await screen.findByText("Open a script or table on a connection to see its history.")).toBeTruthy();
    expect(historyList).not.toHaveBeenCalled();
    historyPanel.close();
    workspace.active = { connectionId: "c1" };
    historyList.mockRejectedValue({ code: "io", message: "disk gone" });
    historyPanel.show();
    expect(await screen.findByText("disk gone")).toBeTruthy();
  });

  it("Escape closes it", async () => {
    render(HistoryPanel);
    historyPanel.show();
    await screen.findAllByRole("option");
    await fireEvent.keyDown(screen.getByRole("searchbox"), { key: "Escape" });
    expect(historyPanel.open).toBe(false);
  });
});
