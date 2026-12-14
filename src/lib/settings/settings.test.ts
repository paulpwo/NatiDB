import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { applyTheme } from "../theme/apply";
import { BUILTIN_THEMES } from "../theme/builtin";
import { displayValue } from "../grid/virtual";
import { DEFAULTS, ROWS, filterRows, validateValue } from "./schema";
import { SettingsState, SETTINGS_KEY } from "./settings.svelte";

const root = () => document.documentElement.style;

beforeEach(() => localStorage.clear());
afterEach(() => {
  localStorage.clear();
  root().cssText = "";
});

describe("load, validate, clamp", () => {
  it("uses defaults when nothing is stored", () => {
    expect(new SettingsState().values).toEqual(DEFAULTS);
  });

  it("uses defaults when the stored JSON is corrupt or the wrong shape", () => {
    localStorage.setItem(SETTINGS_KEY, "{not json");
    expect(new SettingsState().values).toEqual(DEFAULTS);
    localStorage.setItem(SETTINGS_KEY, JSON.stringify([1, 2]));
    expect(new SettingsState().values).toEqual(DEFAULTS);
  });

  it("clamps numbers, snaps to the step and replaces invalid values with defaults", () => {
    localStorage.setItem(
      SETTINGS_KEY,
      JSON.stringify({ version: 1, values: { uiFontSize: 99, editorFontSize: 3, gridFontSize: "x", tabSize: 3, gridDensity: "huge", wordWrap: "yes", autosaveMs: 100, editorLineHeight: 1.62 } }),
    );
    const v = new SettingsState().values;
    expect(v.uiFontSize).toBe(18);
    expect(v.editorFontSize).toBe(10);
    expect(v.gridFontSize).toBe(DEFAULTS.gridFontSize);
    expect(v.tabSize).toBe(DEFAULTS.tabSize);
    expect(v.gridDensity).toBe("comfortable");
    expect(v.wordWrap).toBe(false);
    expect(v.autosaveMs).toBe(300);
    expect(v.editorLineHeight).toBe(1.6);
  });

  it("validateValue accepts the documented ranges", () => {
    expect(validateValue("uiFontSize", 11)).toBe(11);
    expect(validateValue("editorFontSize", 24)).toBe(24);
    expect(validateValue("gridFontSize", 20)).toBe(20);
    expect(validateValue("editorLineHeight", 2)).toBe(2);
    expect(validateValue("autosaveMs", 5000)).toBe(5000);
    expect(validateValue("fetchSize", 50_000)).toBe(50_000);
    expect(validateValue("fetchSize", 0)).toBe(1);
    expect(validateValue("tabSize", "8")).toBe(8);
  });
});

describe("migration of the existing keys", () => {
  it("reads fetch size and auto-update from their legacy keys", () => {
    localStorage.setItem("natidb.fetchSize", "1200");
    localStorage.setItem("natidb.update.auto", "off");
    const v = new SettingsState().values;
    expect(v.fetchSize).toBe(1200);
    expect(v.autoUpdate).toBe(false);
  });

  it("the legacy fetch size key wins over a stale copy in the settings object", () => {
    localStorage.setItem(SETTINGS_KEY, JSON.stringify({ version: 1, values: { fetchSize: 100 } }));
    localStorage.setItem("natidb.fetchSize", "900");
    expect(new SettingsState().values.fetchSize).toBe(900);
  });

  it("ignores an invalid legacy fetch size", () => {
    localStorage.setItem("natidb.fetchSize", "abc");
    expect(new SettingsState().values.fetchSize).toBe(DEFAULTS.fetchSize);
  });

  it("writes the legacy keys the other features read", () => {
    const s = new SettingsState();
    s.set("fetchSize", 2500);
    expect(localStorage.getItem("natidb.fetchSize")).toBe("2500");
    s.set("autoUpdate", false);
    expect(localStorage.getItem("natidb.update.auto")).toBe("off");
    s.set("autoUpdate", true);
    expect(localStorage.getItem("natidb.update.auto")).toBe("on");
  });

  it("syncExternal picks up a fetch size changed from the results toolbar", () => {
    const s = new SettingsState();
    localStorage.setItem("natidb.fetchSize", "777");
    s.syncExternal();
    expect(s.values.fetchSize).toBe(777);
  });
});

describe("persistence", () => {
  it("saves versioned JSON and a new instance reads it back", () => {
    const s = new SettingsState();
    s.set("uiFontSize", 16);
    s.set("wordWrap", true);
    const stored = JSON.parse(localStorage.getItem(SETTINGS_KEY)!);
    expect(stored.version).toBe(1);
    expect(stored.values.uiFontSize).toBe(16);
    const again = new SettingsState();
    expect(again.values.uiFontSize).toBe(16);
    expect(again.values.wordWrap).toBe(true);
  });

  it("set clamps what it stores", () => {
    const s = new SettingsState();
    s.set("uiFontSize", 40);
    expect(s.values.uiFontSize).toBe(18);
  });
});

describe("CSS variables", () => {
  it("applies font sizes, families, row height and line height on :root", () => {
    const s = new SettingsState();
    s.set("uiFontSize", 16);
    s.set("editorFontSize", 18);
    s.set("gridFontSize", 15);
    s.set("gridDensity", "spacious");
    s.set("editorLineHeight", 1.8);
    s.set("uiFont", "system");
    s.set("codeFont", "system");
    expect(root().getPropertyValue("--fs-ui")).toBe("16px");
    expect(root().getPropertyValue("--font-size")).toBe("16px");
    expect(root().getPropertyValue("--fs-base")).toBe("16px");
    expect(root().getPropertyValue("--fs-editor")).toBe("18px");
    expect(root().getPropertyValue("--font-size-editor")).toBe("18px");
    expect(root().getPropertyValue("--fs-grid")).toBe("15px");
    expect(root().getPropertyValue("--row-height")).toBe("32px");
    expect(root().getPropertyValue("--editor-line-height")).toBe("1.8");
    expect(root().getPropertyValue("--font-ui")).not.toContain("Inter");
    expect(root().getPropertyValue("--font-mono")).not.toContain("JetBrains");
  });

  it("scales the whole type scale with the UI font size", () => {
    const s = new SettingsState();
    s.set("uiFontSize", 15);
    expect(root().getPropertyValue("--fs-sm")).toBe("14px");
    expect(root().getPropertyValue("--fs-md")).toBe("16px");
  });

  it("density maps to row heights", () => {
    const s = new SettingsState();
    s.set("gridDensity", "compact");
    expect(root().getPropertyValue("--row-height")).toBe("22px");
    s.set("gridDensity", "comfortable");
    expect(root().getPropertyValue("--row-height")).toBe("26px");
  });

  it("survives a theme change, which rewrites the layout tokens", () => {
    const s = new SettingsState();
    s.set("uiFontSize", 17);
    applyTheme(BUILTIN_THEMES[1]);
    expect(root().getPropertyValue("--fs-ui")).toBe("17px");
    expect(root().getPropertyValue("--font-size")).toBe("17px");
  });

  it("apply() paints the stored values at startup", () => {
    localStorage.setItem(SETTINGS_KEY, JSON.stringify({ version: 1, values: { gridFontSize: 17 } }));
    const s = new SettingsState();
    s.apply();
    expect(root().getPropertyValue("--fs-grid")).toBe("17px");
  });
});

describe("reset to defaults", () => {
  it("resets one section and leaves the others", () => {
    const s = new SettingsState();
    s.set("uiFontSize", 17);
    s.set("tabSize", 8);
    s.reset("appearance");
    expect(s.values.uiFontSize).toBe(DEFAULTS.uiFontSize);
    expect(s.values.tabSize).toBe(8);
    expect(root().getPropertyValue("--fs-ui")).toBe("13px");
  });

  it("resets everything and rewrites the legacy keys", () => {
    const s = new SettingsState();
    s.set("tabSize", 8);
    s.set("fetchSize", 9000);
    s.set("autoUpdate", false);
    s.reset();
    expect(s.values).toEqual(DEFAULTS);
    expect(localStorage.getItem("natidb.fetchSize")).toBe("500");
    expect(localStorage.getItem("natidb.update.auto")).toBe("on");
  });
});

describe("search filter", () => {
  const labels = (q: string) => filterRows(q).map((r) => r.label);

  it("returns every row for an empty query", () => {
    expect(labels("").length).toBeGreaterThan(15);
  });

  it("matches by name, case-insensitively", () => {
    expect(labels("FONT")).toEqual(
      expect.arrayContaining(["UI font size", "Editor font size", "Results grid font size", "UI font family", "Code font family"]),
    );
    expect(labels("font")).not.toContain("Tab size");
  });

  it("requires every word and finds keywords", () => {
    expect(labels("tab size")).toEqual(["Tab size"]);
    expect(labels("wrapping")).toEqual(["Word wrap"]);
    expect(labels("zzzz")).toEqual([]);
  });
});

describe("date format in the grid", () => {
  it("renders the three formats", () => {
    const iso = "2026-12-05T01:10:44";
    expect(displayValue(iso, "timestamp", "iso-space")).toBe("2026-12-05 01:10:44");
    expect(displayValue(iso, "timestamp", "iso-t")).toBe(iso);
    expect(displayValue(iso, "timestamp", "locale")).toBe(new Date(iso).toLocaleString());
    expect(displayValue(iso, "text", "locale")).toBe(iso);
    expect(displayValue("not a date", "timestamp", "locale")).toBe("not a date");
    expect(displayValue(iso, "timestamp")).toBe("2026-12-05 01:10:44");
  });
});

describe("navigator folders", () => {
  it("defaults to no stored folders", () => {
    expect(new SettingsState().values.navFolders).toEqual([]);
  });

  it("persists folders and normalizes what is loaded", () => {
    const st = new SettingsState();
    st.set("navFolders", [{ name: " Work ", color: "#E5484D" }, { name: "work", color: null }, { name: "", color: null }]);
    expect(st.values.navFolders).toEqual([{ name: "Work", color: "#e5484d" }]);
    expect(new SettingsState().values.navFolders).toEqual([{ name: "Work", color: "#e5484d" }]);
    localStorage.setItem(SETTINGS_KEY, JSON.stringify({ version: 1, values: { navFolders: "junk" } }));
    expect(new SettingsState().values.navFolders).toEqual([]);
  });

  it("is not part of the settings screen and survives reset", () => {
    expect(ROWS.some((r) => r.key === "navFolders")).toBe(false);
    const st = new SettingsState();
    st.set("navFolders", [{ name: "Work", color: null }]);
    st.reset();
    st.reset("appearance");
    expect(st.values.navFolders).toEqual([{ name: "Work", color: null }]);
  });
});
