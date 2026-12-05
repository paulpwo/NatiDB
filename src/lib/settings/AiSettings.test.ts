import { fireEvent, render, screen, within } from "@testing-library/svelte";
import { tick } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

vi.mock("@tauri-apps/api/app", () => ({ getVersion: vi.fn(async () => "1.2.3") }));
vi.mock("../api/ai", () => ({
  aiKeyPresence: vi.fn(),
  aiSetKey: vi.fn(),
  aiListModels: vi.fn(),
  aiTest: vi.fn(),
}));
vi.mock("../ui/confirm.svelte", async (orig) => ({
  ...(await orig<typeof import("../ui/confirm.svelte")>()),
  confirmAsk: vi.fn(async () => true),
}));

import { aiKeyPresence, aiListModels, aiSetKey, aiTest } from "../api/ai";
import { sessions } from "../state/sessions.svelte";
import { aiKeys } from "./aiKeys.svelte";
import { DEFAULTS, filterRows, validateValue } from "./schema";
import { SettingsState, SETTINGS_KEY, settings } from "./settings.svelte";
import { settingsScreen } from "./screenState.svelte";
import SettingsScreen from "./SettingsScreen.svelte";

const NO_KEYS = { anthropic: false, openai: false, xai: false, compatible: false, groq: false };
const SECRET = "sk-ant-super-secret-123";

beforeEach(() => {
  localStorage.clear();
  settings.reset();
  aiKeys.presence = { ...NO_KEYS };
  vi.mocked(aiKeyPresence).mockReset().mockResolvedValue({ ...NO_KEYS });
  vi.mocked(aiSetKey).mockReset().mockResolvedValue(undefined);
  vi.mocked(aiListModels).mockReset().mockResolvedValue([]);
  vi.mocked(aiTest).mockReset();
  sessions.connections = [];
});
afterEach(() => {
  settingsScreen.close();
  localStorage.clear();
});

async function openAi() {
  const view = render(SettingsScreen);
  settingsScreen.open();
  await tick();
  await fireEvent.click(screen.getByRole("tab", { name: "AI" }));
  await tick();
  return view;
}
const settle = () => vi.waitFor(() => expect(vi.mocked(aiKeyPresence)).toHaveBeenCalled());

describe("AI section", () => {
  it("is listed before About and renders its rows in order", async () => {
    await openAi();
    const tabs = screen.getAllByRole("tab").map((t) => t.textContent);
    expect(tabs.indexOf("AI")).toBe(tabs.indexOf("About") - 1);
    const labels = ["Provider", "API key", "Model", "Test key", "Voice notes", "Sample values"];
    const text = screen.getByRole("tabpanel").textContent ?? "";
    let at = -1;
    for (const l of labels) {
      const i = text.indexOf(l, at + 1);
      expect(i, l).toBeGreaterThan(at);
      at = i;
    }
  });

  it("provider switch shows the base URL only for the compatible endpoint, and validates it", async () => {
    await openAi();
    expect(screen.queryByLabelText("Base URL")).toBeNull();
    await fireEvent.change(screen.getByLabelText("Provider"), { target: { value: "compatible" } });
    const url = screen.getByLabelText("Base URL") as HTMLInputElement;
    await fireEvent.input(url, { target: { value: "ftp://nope" } });
    expect(screen.getByText(/http:\/\/ or https:\/\//)).toBeTruthy();
    expect(settings.values.aiBaseUrl).toBe("");
    await fireEvent.input(url, { target: { value: "https://api.groq.com/openai/v1" } });
    expect(settings.values.aiBaseUrl).toBe("https://api.groq.com/openai/v1");
    await fireEvent.change(screen.getByLabelText("Provider"), { target: { value: "openai" } });
    expect(screen.queryByLabelText("Base URL")).toBeNull();
  });

  it("saving a key calls aiSetKey, clears the field and never renders the key", async () => {
    const { container } = await openAi();
    await settle();
    const field = screen.getByLabelText("API key") as HTMLInputElement;
    expect(field.type).toBe("password");
    await fireEvent.input(field, { target: { value: SECRET } });
    const keyRow = field.closest(".row") as HTMLElement;
    await fireEvent.click(within(keyRow).getByRole("button", { name: "Save" }));
    await vi.waitFor(() => expect(aiSetKey).toHaveBeenCalledWith("anthropic", SECRET));
    await vi.waitFor(() => expect((screen.getByLabelText("API key") as HTMLInputElement).value).toBe(""));
    expect(container.ownerDocument.body.innerHTML).not.toContain(SECRET);
    expect(localStorage.getItem(SETTINGS_KEY) ?? "").not.toContain(SECRET);
    expect(screen.getByText("Saved in Keychain")).toBeTruthy();
  });

  it("shows 'Saved in Keychain' from presence and Remove deletes the key", async () => {
    vi.mocked(aiKeyPresence).mockResolvedValue({ ...NO_KEYS, anthropic: true });
    await openAi();
    expect(await screen.findByText("Saved in Keychain")).toBeTruthy();
    expect((screen.getByLabelText("API key") as HTMLInputElement).value).toBe("");
    const keyRow = screen.getByLabelText("API key").closest(".row") as HTMLElement;
    await fireEvent.click(within(keyRow).getByRole("button", { name: "Remove" }));
    await vi.waitFor(() => expect(aiSetKey).toHaveBeenCalledWith("anthropic", null));
    await vi.waitFor(() => expect(screen.queryByText("Saved in Keychain")).toBeNull());
  });

  it("Anthropic shows the default and suggested models before any listing", async () => {
    await openAi();
    const list = screen.getByLabelText("Model list") as HTMLSelectElement;
    const opts = within(list).getAllByRole("option").map((o) => o.textContent);
    expect(opts).toEqual(["Default (claude-opus-5-5)", "claude-opus-5-5", "claude-sonnet-5-5 (cheaper)", "claude-haiku-5-5 (cheapest)"]);
    expect(aiListModels).not.toHaveBeenCalled();
  });

  it("loads the model list when a key exists, refreshes on demand, and accepts free text", async () => {
    vi.mocked(aiKeyPresence).mockResolvedValue({ ...NO_KEYS, anthropic: true });
    vi.mocked(aiListModels).mockResolvedValue(["claude-x-1"]);
    await openAi();
    await vi.waitFor(() => expect(aiListModels).toHaveBeenCalledWith({ provider: "anthropic", model: "", baseUrl: null }));
    expect(await screen.findByRole("option", { name: "claude-x-1" })).toBeTruthy();
    await fireEvent.change(screen.getByLabelText("Model list"), { target: { value: "claude-x-1" } });
    expect(settings.values.aiModel).toBe("claude-x-1");
    vi.mocked(aiListModels).mockClear();
    await fireEvent.click(screen.getByRole("button", { name: "Refresh models" }));
    await vi.waitFor(() => expect(aiListModels).toHaveBeenCalledTimes(1));
    await fireEvent.input(screen.getByLabelText("Model"), { target: { value: "my-custom-model" } });
    expect(settings.values.aiModel).toBe("my-custom-model");
  });

  it("Test key shows the result inline", async () => {
    vi.mocked(aiKeyPresence).mockResolvedValue({ ...NO_KEYS, anthropic: true });
    vi.mocked(aiTest).mockResolvedValueOnce({ ok: true, message: "Key works" });
    await openAi();
    const btn = await screen.findByRole("button", { name: "Test key" });
    await vi.waitFor(() => expect((btn as HTMLButtonElement).disabled).toBe(false));
    await fireEvent.click(btn);
    expect(await screen.findByText("OK: Key works")).toBeTruthy();
    expect(aiTest).toHaveBeenCalledWith({ provider: "anthropic", model: "", baseUrl: null });
    vi.mocked(aiTest).mockResolvedValueOnce({ ok: false, message: "401 unauthorized" });
    await fireEvent.click(screen.getByRole("button", { name: "Test key" }));
    expect(await screen.findByText("Error: 401 unauthorized")).toBeTruthy();
  });

  it("the voice key row follows the transcription service and saves under its own key", async () => {
    await openAi();
    expect(screen.getByText(/OpenAI reuses the OpenAI key/)).toBeTruthy();
    // Default: Anthropic chat and OpenAI voice notes, so the OpenAI key needs its own field.
    await fireEvent.input(screen.getByLabelText("OpenAI API key (voice notes)"), { target: { value: "sk-oa" } });
    let row = screen.getByLabelText("OpenAI API key (voice notes)").closest(".row") as HTMLElement;
    await fireEvent.click(within(row).getByRole("button", { name: "Save" }));
    await vi.waitFor(() => expect(aiSetKey).toHaveBeenCalledWith("openai", "sk-oa"));
    await fireEvent.change(screen.getByLabelText("Voice notes"), { target: { value: "groq" } });
    expect(settings.values.aiTranscription).toBe("groq");
    await fireEvent.input(screen.getByLabelText("Groq API key (voice notes)"), { target: { value: "gsk_abc" } });
    row = screen.getByLabelText("Groq API key (voice notes)").closest(".row") as HTMLElement;
    await fireEvent.click(within(row).getByRole("button", { name: "Save" }));
    await vi.waitFor(() => expect(aiSetKey).toHaveBeenCalledWith("groq", "gsk_abc"));
    await fireEvent.change(screen.getByLabelText("Voice notes"), { target: { value: "off" } });
    expect(screen.queryByLabelText(/API key \(voice notes\)/)).toBeNull();
  });

  it("no separate voice key row when voice notes reuse the chat provider's key", async () => {
    settings.set("aiProvider", "openai");
    await openAi();
    expect(screen.queryByLabelText(/API key \(voice notes\)/)).toBeNull();
  });

  it("the OpenAI-compatible provider can list models and test without a key", async () => {
    settings.set("aiProvider", "compatible");
    settings.set("aiBaseUrl", "http://localhost:11434/v1");
    await openAi();
    const test = await screen.findByRole("button", { name: "Test key" });
    expect((test as HTMLButtonElement).disabled).toBe(false);
    expect((screen.getByRole("button", { name: "Refresh models" }) as HTMLButtonElement).disabled).toBe(false);
    await vi.waitFor(() => expect(aiListModels).toHaveBeenCalled());
  });

  it("sample switches update aiSampleConnections", async () => {
    sessions.connections = [
      { id: "c1", name: "Prod", color: "#ff0000" },
      { id: "c2", name: "Staging", color: null },
    ] as never;
    await openAi();
    expect(screen.getByText(/up to 50 distinct values/)).toBeTruthy();
    const prod = screen.getByRole("switch", { name: /Prod/ }) as HTMLInputElement;
    expect(prod.checked).toBe(false);
    await fireEvent.click(prod);
    expect(settings.values.aiSampleConnections).toEqual(["c1"]);
    await fireEvent.click(screen.getByRole("switch", { name: /Staging/ }));
    expect(settings.values.aiSampleConnections).toEqual(["c1", "c2"]);
    await fireEvent.click(prod);
    expect(settings.values.aiSampleConnections).toEqual(["c2"]);
  });

  it("sample switches list only SQL connections, never Redis", async () => {
    sessions.connections = [
      { id: "c1", name: "Prod", color: null, engine: "mysql" },
      { id: "r1", name: "Cache", color: null, engine: "redis" },
    ] as never;
    await openAi();
    expect(screen.getByRole("switch", { name: /Prod/ })).toBeTruthy();
    expect(screen.queryByRole("switch", { name: /Cache/ })).toBeNull();
  });

  it("sample values say so when there is no SQL connection", async () => {
    sessions.connections = [{ id: "r1", name: "Cache", color: null, engine: "redis" }] as never;
    await openAi();
    expect(screen.queryByRole("switch", { name: /Cache/ })).toBeNull();
    expect(screen.getByText("No SQL connections yet.")).toBeTruthy();
  });

  it("section reset restores the AI defaults", async () => {
    await openAi();
    settings.set("aiProvider", "xai");
    settings.set("aiSampleConnections", ["c1"]);
    await fireEvent.click(screen.getByRole("button", { name: "Reset section" }));
    await vi.waitFor(() => expect(settings.values.aiProvider).toBe("anthropic"));
    expect(settings.values.aiSampleConnections).toEqual([]);
  });

  it("search finds the AI rows by keyword", async () => {
    await openAi();
    const box = screen.getByRole("searchbox", { name: "Search settings" });
    for (const [word, label] of [["claude", "Provider"], ["grok", "Provider"], ["voice", "Voice notes"], ["model", "Model"], ["api", "API key"], ["xai", "API key"]]) {
      await fireEvent.input(box, { target: { value: word } });
      expect(screen.getByLabelText(label), word).toBeTruthy();
    }
    await fireEvent.input(box, { target: { value: "openai" } });
    expect(screen.getByLabelText("Provider")).toBeTruthy();
  });
});

describe("AI settings store", () => {
  it("defaults, persistence and validation", () => {
    expect(new SettingsState().values.aiSampleConnections).toEqual([]);
    const s = new SettingsState();
    s.set("aiProvider", "xai");
    s.set("aiModel", "  grok-4  ");
    s.set("aiTranscription", "groq");
    s.set("aiSampleConnections", ["a", 3, "b"]);
    const again = new SettingsState().values;
    expect(again.aiProvider).toBe("xai");
    expect(again.aiModel).toBe("grok-4");
    expect(again.aiTranscription).toBe("groq");
    expect(again.aiSampleConnections).toEqual(["a", "b"]);
  });

  it("rejects bad values, keeps unknown connection ids at load, and never stores a key", () => {
    expect(validateValue("aiProvider", "nope")).toBe(DEFAULTS.aiProvider);
    expect(validateValue("aiTranscription", "x")).toBe("openai");
    expect(validateValue("aiBaseUrl", "javascript:alert(1)")).toBe("");
    expect(validateValue("aiBaseUrl", "http://localhost:11434/v1")).toBe("http://localhost:11434/v1");
    expect(validateValue("aiSampleConnections", "c1")).toEqual([]);
    localStorage.setItem(SETTINGS_KEY, JSON.stringify({ version: 1, values: { aiSampleConnections: ["ghost-id"] } }));
    expect(new SettingsState().values.aiSampleConnections).toEqual(["ghost-id"]);
  });

  it("reset restores the AI keys without sharing the default array", () => {
    const s = new SettingsState();
    s.set("aiSampleConnections", ["x"]);
    s.reset("ai");
    expect(s.values.aiSampleConnections).toEqual([]);
    s.values.aiSampleConnections.push("y");
    expect(DEFAULTS.aiSampleConnections).toEqual([]);
  });

  it("search keywords reach the AI rows", () => {
    for (const w of ["ai", "openai", "anthropic", "claude", "grok", "xai", "key", "api", "voice", "model"]) {
      expect(filterRows(w).some((r) => r.section === "ai"), w).toBe(true);
    }
  });
});

describe("opening Settings on the AI section", () => {
  it("settingsScreen.open('ai') shows the AI section without clicking its tab", async () => {
    render(SettingsScreen);
    settingsScreen.open("ai");
    await tick();
    expect(screen.getByRole("tab", { name: "AI" }).getAttribute("aria-selected")).toBe("true");
    await settle();
  });

  it("a plain open() keeps the section the user was on", async () => {
    render(SettingsScreen);
    settingsScreen.open("ai");
    await tick();
    settingsScreen.close();
    await tick();
    settingsScreen.open();
    await tick();
    expect(screen.getByRole("tab", { name: "AI" }).getAttribute("aria-selected")).toBe("true");
    await settle();
  });
});
