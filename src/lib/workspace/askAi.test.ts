import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/svelte";

const ai = vi.hoisted(() => ({
  AI_PROGRESS_EVENT: "ai-progress",
  aiKeyPresence: vi.fn(),
  aiGenerate: vi.fn(),
  aiCancel: vi.fn(),
  aiTranscribe: vi.fn(),
}));
vi.mock("../api/ai", () => ai);
vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn(async () => () => {}) }));
vi.mock("../api/meta", () => ({ listObjects: vi.fn(async () => []), completionSchema: vi.fn(async () => ({ tables: [] })), describeTable: vi.fn() }));
const query = vi.hoisted(() => ({ execute: vi.fn(), fetchPage: vi.fn(), closeQuery: vi.fn(async () => {}), cancel: vi.fn() }));
vi.mock("../api/query", () => query);
vi.mock("../api/files", () => ({
  listRecentScripts: vi.fn(async () => []),
  newScript: vi.fn(),
  readScript: vi.fn(async () => ""),
  writeScript: vi.fn(),
  loadWorkspace: vi.fn(async () => null),
  saveWorkspace: vi.fn(async () => {}),
  setScriptContext: vi.fn(async () => ({})),
}));

import { askAi } from "../ai/askState.svelte";
import { conn } from "../connections/fixtures";
import { dispatchMenu } from "../menu/menuEvents";
import { sessions } from "../state/sessions.svelte";
import { workspace, type WorkspaceTab } from "../state/workspace.svelte";
import SqlTab from "./SqlTab.svelte";

const local = conn({ id: "c1", name: "Local MySQL", engine: "mysql", database: "natidb" });

function addTab(): WorkspaceTab {
  const tab: WorkspaceTab = { id: "t1", kind: "sql", title: "S", connectionId: "c1", path: "/s.sql", dirty: false };
  workspace.tabs = [tab];
  workspace.activeId = tab.id;
  workspace.setContent?.(tab.id, "select 1;");
  return workspace.tabs[0];
}

beforeEach(() => {
  vi.clearAllMocks();
  askAi.close();
  sessions.connections = [local];
  sessions.sessions = { c1: { sessionId: "s1", connectionId: "c1", engine: "mysql", serverVersion: "8" } };
  ai.aiKeyPresence.mockResolvedValue({ anthropic: true, openai: true, xai: true, compatible: true, groq: true });
});
afterEach(() => {
  cleanup();
  askAi.close();
});

describe("Ask AI in the script tab", () => {
  it("the toolbar button opens the panel on this tab", async () => {
    render(SqlTab, { tab: addTab() });
    expect(screen.queryByPlaceholderText("Describe the query you need…")).toBeNull();
    await fireEvent.click(screen.getByRole("button", { name: /Ask AI/ }));
    expect(await screen.findByPlaceholderText("Describe the query you need…")).toBeTruthy();
    expect(screen.getByText("Local MySQL ▸ natidb")).toBeTruthy();
  });

  it("the menu event opens the panel", async () => {
    render(SqlTab, { tab: addTab() });
    await dispatchMenu("ask-ai");
    expect(await screen.findByPlaceholderText("Describe the query you need…")).toBeTruthy();
  });

  it("inserts the generated text into the script and never executes anything", async () => {
    ai.aiGenerate.mockResolvedValue({ queries: [], rejected: [], text: "-- top users\nSELECT 2;", notes: null });
    const tab = addTab();
    render(SqlTab, { tab });
    await waitFor(() => expect(document.querySelector(".cm-content")).toBeTruthy());
    await fireEvent.click(screen.getByRole("button", { name: /Ask AI/ }));
    await fireEvent.input(await screen.findByPlaceholderText("Describe the query you need…"), { target: { value: "top users" } });
    await fireEvent.click(screen.getByRole("button", { name: "Send" }));
    await waitFor(() => expect(workspace.contentOf(tab.id)).toContain("SELECT 2;"));
    expect(workspace.contentOf(tab.id)).toContain("select 1;");
    await waitFor(() => expect(screen.queryByPlaceholderText("Describe the query you need…")).toBeNull());
    expect(query.execute).not.toHaveBeenCalled();
    expect(query.fetchPage).not.toHaveBeenCalled();
  });
});
