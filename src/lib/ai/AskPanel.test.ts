import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/svelte";

const api = vi.hoisted(() => ({
  AI_PROGRESS_EVENT: "ai-progress",
  aiKeyPresence: vi.fn(),
  aiGenerate: vi.fn(),
  aiCancel: vi.fn(),
  aiTranscribe: vi.fn(),
}));
vi.mock("../api/ai", () => api);

// Fake Tauri event bus: tests push payloads through emit().
const bus = vi.hoisted(() => ({ handlers: [] as Array<(e: { payload: unknown }) => void>, unlisten: vi.fn() }));
vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn(async (_name: string, h: (e: { payload: unknown }) => void) => {
    bus.handlers.push(h);
    return () => {
      bus.unlisten();
      bus.handlers = bus.handlers.filter((x) => x !== h);
    };
  }),
}));
const emit = (payload: unknown) => bus.handlers.forEach((h) => h({ payload }));

import { conn } from "../connections/fixtures";
import { settings } from "../settings/settings.svelte";
import { settingsScreen } from "../settings/screenState.svelte";
import { sessions } from "../state/sessions.svelte";
import AskPanel from "./AskPanel.svelte";
import { askAi } from "./askState.svelte";

const local = conn({ id: "c1", name: "Local MySQL", engine: "mysql" });
const allKeys = { anthropic: true, openai: true, xai: true, compatible: true, groq: true };
const result = (over = {}) => ({ queries: [], rejected: [], text: "-- q\nSELECT 1;", notes: null, ...over });

let onInsert = vi.fn();
let onClose = vi.fn();

function mount(over: Record<string, unknown> = {}) {
  return render(AskPanel, { tabId: "t1", connection: local, database: "natidb", onInsert, onClose, ...over });
}
const box = () => screen.getByPlaceholderText("Describe the query you need…") as HTMLTextAreaElement;
const send = () => screen.getByRole("button", { name: "Send" }) as HTMLButtonElement;
const type = async (text: string) => fireEvent.input(box(), { target: { value: text } });

beforeEach(() => {
  vi.clearAllMocks();
  bus.handlers = [];
  onInsert = vi.fn();
  onClose = vi.fn();
  sessions.connections = [local];
  sessions.sessions = { c1: { sessionId: "s1", connectionId: "c1", engine: "mysql", serverVersion: "8" } };
  settings.set("aiProvider", "anthropic");
  settings.set("aiModel", "");
  settings.set("aiBaseUrl", "");
  settings.set("aiTranscription", "openai");
  settings.set("aiSampleConnections", ["c1"]);
  api.aiKeyPresence.mockResolvedValue({ ...allKeys });
  api.aiGenerate.mockResolvedValue(result());
  api.aiCancel.mockResolvedValue(undefined);
  askAi.close();
});
afterEach(() => {
  cleanup();
  settingsScreen.close();
  vi.unstubAllGlobals();
});

describe("context", () => {
  it("shows the bound connection and database, and the sample values switch", async () => {
    mount();
    expect(screen.getByText("Local MySQL ▸ natidb")).toBeTruthy();
    expect(screen.getByText("Sample values: on")).toBeTruthy();
  });

  it("reports sample values off when the connection is not listed", async () => {
    settings.set("aiSampleConnections", []);
    mount();
    expect(screen.getByText("Sample values: off")).toBeTruthy();
  });

  it("the sample indicator links to Settings > AI", async () => {
    mount();
    await fireEvent.click(screen.getByRole("button", { name: "Settings > AI" }));
    expect(settingsScreen.isOpen).toBe(true);
  });

  it("without a bound connection it explains and disables Send", async () => {
    mount({ connection: undefined, database: null });
    await type("hello");
    expect(screen.getByText(/needs a connection/i)).toBeTruthy();
    expect(send().disabled).toBe(true);
  });

  it("a missing key shows the settings link and disables Send", async () => {
    api.aiKeyPresence.mockResolvedValue({ ...allKeys, anthropic: false });
    mount();
    await type("hello");
    await screen.findByText("Add your Anthropic API key in Settings > AI");
    expect(send().disabled).toBe(true);
    await fireEvent.click(screen.getByRole("button", { name: "Open Settings" }));
    expect(settingsScreen.isOpen).toBe(true);
  });

  it("the OpenAI-compatible provider works without a key (Ollama)", async () => {
    settings.set("aiProvider", "compatible");
    api.aiKeyPresence.mockResolvedValue({ ...allKeys, compatible: false });
    mount();
    await type("hello");
    await screen.findByText("Sample values: on");
    expect(screen.queryByText(/API key in Settings/)).toBeNull();
    expect(send().disabled).toBe(false);
  });

  it("Send is disabled for an empty prompt", async () => {
    mount();
    await screen.findByText("Sample values: on");
    expect(send().disabled).toBe(true);
  });
});

describe("generate", () => {
  it("builds the request from settings and the tab context", async () => {
    settings.set("aiModel", "claude-sonnet-5-5");
    mount();
    await type("last users");
    await fireEvent.click(send());
    await waitFor(() => expect(api.aiGenerate).toHaveBeenCalledOnce());
    const req = api.aiGenerate.mock.calls[0][0];
    expect(req).toMatchObject({
      sessionId: "s1",
      database: "natidb",
      prompt: "last users",
      config: { provider: "anthropic", model: "claude-sonnet-5-5", baseUrl: null },
      allowSamples: true,
    });
    expect(typeof req.requestId).toBe("string");
    expect(req.requestId.length).toBeGreaterThan(8);
  });

  it("allowSamples is false for a connection that is not listed, and compatible sends its base URL", async () => {
    settings.set("aiSampleConnections", ["other"]);
    settings.set("aiProvider", "compatible");
    settings.set("aiBaseUrl", "http://localhost:11434/v1");
    mount();
    await type("x");
    await fireEvent.click(send());
    await waitFor(() => expect(api.aiGenerate).toHaveBeenCalled());
    expect(api.aiGenerate.mock.calls[0][0]).toMatchObject({
      allowSamples: false,
      config: { provider: "compatible", baseUrl: "http://localhost:11434/v1" },
    });
  });

  it("connects the tab's session when none is open", async () => {
    sessions.sessions = {};
    const ensure = vi.spyOn(sessions, "ensureSession").mockResolvedValue({
      sessionId: "fresh", connectionId: "c1", engine: "mysql", serverVersion: "8",
    });
    mount();
    await type("x");
    await fireEvent.click(send());
    await waitFor(() => expect(api.aiGenerate).toHaveBeenCalled());
    expect(ensure).toHaveBeenCalledWith("c1");
    expect(api.aiGenerate.mock.calls[0][0].sessionId).toBe("fresh");
  });

  it("renders progress lines for its own requestId only and unlistens when done", async () => {
    let finish: (r: unknown) => void = () => {};
    api.aiGenerate.mockImplementation(() => new Promise((r) => (finish = r)));
    mount();
    await type("x");
    await fireEvent.click(send());
    await waitFor(() => expect(api.aiGenerate).toHaveBeenCalled());
    const id = api.aiGenerate.mock.calls[0][0].requestId;
    emit({ requestId: id, message: "Reading tables" });
    emit({ requestId: "someone-else", message: "Foreign line" });
    await screen.findByText("Reading tables");
    expect(screen.queryByText("Foreign line")).toBeNull();
    finish(result());
    await waitFor(() => expect(bus.unlisten).toHaveBeenCalled());
  });

  it("Stop cancels the request and shows Stopped", async () => {
    api.aiGenerate.mockImplementation(
      () => new Promise((_r, rej) => api.aiCancel.mockImplementation(async () => rej({ code: "cancelled", message: "cancelled" }))),
    );
    mount();
    await type("x");
    await fireEvent.click(send());
    await waitFor(() => expect(api.aiGenerate).toHaveBeenCalled());
    const id = api.aiGenerate.mock.calls[0][0].requestId;
    await fireEvent.click(await screen.findByRole("button", { name: "Stop" }));
    expect(api.aiCancel).toHaveBeenCalledWith(id);
    await screen.findByText("Stopped");
    expect(onInsert).not.toHaveBeenCalled();
    expect(box().value).toBe("x");
  });

  it("never inserts a result that arrives after Stop", async () => {
    let finish: (r: unknown) => void = () => {};
    api.aiGenerate.mockImplementation(() => new Promise((r) => (finish = r)));
    mount();
    await type("x");
    await fireEvent.click(send());
    await waitFor(() => expect(api.aiGenerate).toHaveBeenCalled());
    await fireEvent.click(await screen.findByRole("button", { name: "Stop" }));
    await waitFor(() => expect(api.aiCancel).toHaveBeenCalled());
    finish(result());
    await waitFor(() => expect((send() as HTMLButtonElement).disabled).toBe(false));
    expect(onInsert).not.toHaveBeenCalled();
    expect(onClose).not.toHaveBeenCalled();
  });

  it("never inserts a result that arrives after the panel was destroyed", async () => {
    let finish: (r: unknown) => void = () => {};
    api.aiGenerate.mockImplementation(() => new Promise((r) => (finish = r)));
    const view = mount();
    await type("x");
    await fireEvent.click(send());
    await waitFor(() => expect(api.aiGenerate).toHaveBeenCalled());
    view.unmount();
    finish(result());
    await new Promise((r) => setTimeout(r, 20));
    expect(onInsert).not.toHaveBeenCalled();
  });

  it("shows other errors inline and keeps the prompt", async () => {
    api.aiGenerate.mockRejectedValue({ code: "ai", message: "Rate limited" });
    mount();
    await type("x");
    await fireEvent.click(send());
    await screen.findByText("Rate limited");
    expect(box().value).toBe("x");
    expect(onClose).not.toHaveBeenCalled();
  });

  it("inserts the text once and closes when nothing was rejected", async () => {
    mount();
    await type("x");
    await fireEvent.click(send());
    await waitFor(() => expect(onClose).toHaveBeenCalled());
    expect(onInsert).toHaveBeenCalledExactlyOnceWith("-- q\nSELECT 1;");
  });

  it("keeps the panel open and lists rejected queries and notes", async () => {
    api.aiGenerate.mockResolvedValue(
      result({ rejected: [{ title: "Cleanup", reason: "DELETE is not read-only" }], notes: "Assumed UTC" }),
    );
    mount();
    await type("x");
    await fireEvent.click(send());
    await screen.findByText(/1 query was dropped because it is not a single read-only query: DELETE is not read-only/);
    expect(screen.getByText(/Assumed UTC/)).toBeTruthy();
    expect(onInsert).toHaveBeenCalledOnce();
    expect(onClose).not.toHaveBeenCalled();
    expect(box().value).toBe("x");
  });

  it("does not insert when every query was rejected", async () => {
    api.aiGenerate.mockResolvedValue(result({ text: "", rejected: [{ title: "a", reason: "r" }] }));
    mount();
    await type("x");
    await fireEvent.click(send());
    await screen.findByText(/dropped/);
    expect(onInsert).not.toHaveBeenCalled();
  });

  it("Ctrl+Enter sends without reaching the run shortcut; Escape closes", async () => {
    mount();
    await type("x");
    const ev = new KeyboardEvent("keydown", { key: "Enter", ctrlKey: true, bubbles: true, cancelable: true });
    box().dispatchEvent(ev);
    expect(ev.defaultPrevented).toBe(true);
    await waitFor(() => expect(api.aiGenerate).toHaveBeenCalledOnce());
    await fireEvent.keyDown(box(), { key: "Escape" });
    expect(onClose).toHaveBeenCalled();
  });
});

describe("voice notes", () => {
  const stopTrack = vi.fn();
  class FakeRecorder {
    static isTypeSupported = (m: string) => m === "audio/webm";
    mimeType: string;
    ondataavailable: ((e: { data: Blob }) => void) | null = null;
    onstop: (() => void) | null = null;
    constructor(public stream: unknown, opts?: { mimeType?: string }) {
      this.mimeType = opts?.mimeType ?? "";
    }
    start() {}
    stop() {
      this.ondataavailable?.({ data: new Blob(["abc"], { type: this.mimeType }) });
      this.onstop?.();
    }
  }
  function stubMic(getUserMedia = vi.fn(async () => ({ getTracks: () => [{ stop: stopTrack }] }))) {
    vi.stubGlobal("MediaRecorder", FakeRecorder);
    Object.defineProperty(navigator, "mediaDevices", { value: { getUserMedia }, configurable: true });
    return getUserMedia;
  }

  it("hides the mic when transcription is off", async () => {
    settings.set("aiTranscription", "off");
    mount();
    await screen.findByText("Sample values: on");
    expect(screen.queryByRole("button", { name: "Record voice note" })).toBeNull();
  });

  it("records, transcribes into the textarea without sending, and releases the mic", async () => {
    stubMic();
    api.aiTranscribe.mockResolvedValue("last users");
    mount();
    await fireEvent.click(await screen.findByRole("button", { name: "Record voice note" }));
    await fireEvent.click(await screen.findByRole("button", { name: "Stop recording" }));
    await waitFor(() => expect(box().value).toBe("last users"));
    expect(api.aiTranscribe).toHaveBeenCalledWith({
      provider: "openai",
      audioBase64: btoa("abc"),
      mime: "audio/webm",
      language: null,
    });
    expect(stopTrack).toHaveBeenCalled();
    expect(api.aiGenerate).not.toHaveBeenCalled();
  });

  it("a mic that opens after the panel was destroyed is released and never uploaded", async () => {
    let grant: (s: unknown) => void = () => {};
    const gum = vi.fn(() => new Promise((r) => (grant = r)));
    stubMic(gum as never);
    const view = mount();
    await fireEvent.click(await screen.findByRole("button", { name: "Record voice note" }));
    await waitFor(() => expect(gum).toHaveBeenCalled());
    view.unmount();
    grant({ getTracks: () => [{ stop: stopTrack }] });
    await waitFor(() => expect(stopTrack).toHaveBeenCalled());
    expect(api.aiTranscribe).not.toHaveBeenCalled();
  });

  it("shows a clear message when microphone permission is denied", async () => {
    stubMic(vi.fn(async () => Promise.reject(Object.assign(new Error("no"), { name: "NotAllowedError" }))));
    mount();
    await fireEvent.click(await screen.findByRole("button", { name: "Record voice note" }));
    await screen.findByText(/Microphone access was denied/);
  });

  it("asks for the transcription key when it is missing", async () => {
    stubMic();
    api.aiKeyPresence.mockResolvedValue({ ...allKeys, openai: false });
    mount();
    await fireEvent.click(await screen.findByRole("button", { name: "Record voice note" }));
    await screen.findByText(/Add your OpenAI API key in Settings > AI to use voice notes/);
    expect(api.aiTranscribe).not.toHaveBeenCalled();
  });

  it("shows transcription errors inline", async () => {
    stubMic();
    api.aiTranscribe.mockRejectedValue({ code: "ai", message: "Whisper failed" });
    mount();
    await fireEvent.click(await screen.findByRole("button", { name: "Record voice note" }));
    await fireEvent.click(await screen.findByRole("button", { name: "Stop recording" }));
    await screen.findByText("Whisper failed");
  });
});
