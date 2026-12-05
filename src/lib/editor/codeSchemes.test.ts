import { describe, expect, it } from "vitest";
import { CODE_SCHEMES, CODE_SCHEME_OPTIONS, MATCH_THEME_ID, codeSchemeStyle, codeSchemeVars } from "./codeSchemes";

describe("code schemes", () => {
  it("offers Match app theme first and then the built-in schemes", () => {
    expect(CODE_SCHEME_OPTIONS[0]).toEqual({ value: MATCH_THEME_ID, label: "Match app theme" });
    const names = CODE_SCHEMES.map((s) => s.name);
    expect(names).toContain("Graphite");
    expect(names).toContain("Paper");
    expect(names.join(" ").toLowerCase()).not.toContain("dbeaver");
    expect(CODE_SCHEME_OPTIONS.map((o) => o.value)).toEqual([MATCH_THEME_ID, ...CODE_SCHEMES.map((s) => s.id)]);
  });

  it("matching the app theme overrides nothing", () => {
    expect(codeSchemeVars(MATCH_THEME_ID)).toEqual({});
    expect(codeSchemeVars("does-not-exist")).toEqual({});
    expect(codeSchemeStyle(MATCH_THEME_ID)).toBe("");
  });

  it("Graphite sets editor surface, every syntax token and bold keywords and strings", () => {
    const v = codeSchemeVars("graphite");
    expect(v["--code-bg"]).toBe("#2b2b2b");
    for (const k of ["--code-fg", "--code-gutter", "--code-selection", "--syn-keyword", "--syn-string", "--syn-number",
      "--syn-comment", "--syn-function", "--syn-operator", "--syn-type", "--syn-table", "--syn-column", "--syn-alias", "--syn-schema"]) {
      expect(v[k], k).toMatch(/^#[0-9a-f]{6}$/i);
    }
    expect(v["--syn-keyword-weight"]).toBe("700");
    expect(v["--syn-string-weight"]).toBe("700");
  });

  it("serializes the variables as an inline style declaration", () => {
    const style = codeSchemeStyle("graphite");
    expect(style).toContain("--code-bg: #2b2b2b;");
    expect(style).toContain("--syn-keyword-weight: 700;");
  });
});
