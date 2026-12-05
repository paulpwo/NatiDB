import { render } from "@testing-library/svelte";
import { tick } from "svelte";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import SqlEditor from "../editor/SqlEditor.svelte";
import { CODE_SCHEMES } from "../editor/codeSchemes";
import { DEFAULTS, ROWS, validateValue } from "./schema";
import { SETTINGS_KEY, SettingsState, settings } from "./settings.svelte";

beforeEach(() => localStorage.clear());
afterEach(() => {
  settings.reset();
  localStorage.clear();
});

describe("codeScheme setting", () => {
  it("defaults to matching the app theme", () => {
    expect(DEFAULTS.codeScheme).toBe("theme");
    expect(new SettingsState().values.codeScheme).toBe("theme");
  });

  it("lives in Settings > Editor as 'Code colors' with every scheme as an option", () => {
    const row = ROWS.find((r) => r.key === "codeScheme");
    expect(row?.section).toBe("editor");
    expect(row?.label).toBe("Code colors");
    expect(row?.kind === "choice" && row.options.map((o) => o.value)).toEqual(["theme", ...CODE_SCHEMES.map((s) => s.id)]);
  });

  it("validates and persists the choice", () => {
    expect(validateValue("codeScheme", "graphite")).toBe("graphite");
    expect(validateValue("codeScheme", "nope")).toBe("theme");
    const s = new SettingsState();
    s.set("codeScheme", "graphite");
    expect(JSON.parse(localStorage.getItem(SETTINGS_KEY)!).values.codeScheme).toBe("graphite");
    expect(new SettingsState().values.codeScheme).toBe("graphite");
  });
});

describe("SqlEditor applies the code scheme to the editor element only", () => {
  const props = {
    initial: "select 1",
    engine: null,
    schema: null,
    running: false,
    onChange() {},
    onCursor() {},
    onRunStatement() {},
    onRunAll() {},
    onCancel() {},
    onSave() {},
  };

  it("sets the scheme variables on the editor host and not on the root", async () => {
    const { container } = render(SqlEditor, props);
    const host = container.querySelector<HTMLElement>(".sql-editor")!;
    expect(host.style.getPropertyValue("--code-bg")).toBe("");

    settings.set("codeScheme", "graphite");
    await tick();
    expect(host.style.getPropertyValue("--code-bg")).toBe("#2b2b2b");
    expect(host.style.getPropertyValue("--syn-keyword-weight")).toBe("700");
    expect(document.documentElement.style.getPropertyValue("--code-bg")).toBe("");

    settings.set("codeScheme", "theme");
    await tick();
    expect(host.style.getPropertyValue("--code-bg")).toBe("");
  });
});
