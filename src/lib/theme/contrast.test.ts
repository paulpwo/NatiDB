import { describe, expect, it } from "vitest";
import { contrastRatio } from "./contrast";
import { CODE_SCHEMES } from "../editor/codeSchemes";
import { BUILTIN_THEMES } from "./builtin";
import { COLOR_TOKENS } from "./tokens";

const SYNTAX = COLOR_TOKENS.filter((t) => t.startsWith("--syn-"));

const PAIRS: [string, string][] = [
  ["--fg", "--bg"],
  ["--fg-muted", "--bg"],
  ["--fg", "--bg-elevated"],
  ["--accent-fg", "--accent"],
];

describe("contrastRatio", () => {
  it("matches the WCAG reference values", () => {
    expect(contrastRatio("#000000", "#ffffff")).toBeCloseTo(21, 1);
    expect(contrastRatio("#ffffff", "#ffffff")).toBeCloseTo(1, 5);
    expect(contrastRatio("#777", "#fff")).toBeCloseTo(4.48, 1);
  });

  it("blends translucent colors is not needed: rejects non-hex input", () => {
    expect(() => contrastRatio("rebeccapurple", "#fff")).toThrow();
  });
});

describe("built-in themes", () => {
  it("ships at least six themes with the required ids", () => {
    const names = BUILTIN_THEMES.map((t) => t.name);
    for (const n of ["NatiDB Dark", "Nebula", "NatiDB Light", "Midnight", "Polar", "Solarized Dark", "Solarized Light"]) {
      expect(names).toContain(n);
    }
    expect(BUILTIN_THEMES[0].name).toBe("NatiDB Dark");
  });

  for (const theme of BUILTIN_THEMES) {
    for (const [fg, bg] of PAIRS) {
      it(`${theme.name}: ${fg} on ${bg} is at least 4.5:1`, () => {
        const ratio = contrastRatio(theme.colors[fg as keyof typeof theme.colors], theme.colors[bg as keyof typeof theme.colors]);
        expect(ratio).toBeGreaterThanOrEqual(4.5);
      });
    }
  }
});

describe("syntax colors", () => {
  it("every theme defines the semantic SQL tokens", () => {
    for (const t of ["--syn-table", "--syn-column", "--syn-alias", "--syn-schema"]) expect(SYNTAX).toContain(t);
  });

  for (const theme of BUILTIN_THEMES) {
    for (const token of SYNTAX) {
      it(`${theme.name}: ${token} on --bg is at least 4.5:1`, () => {
        expect(contrastRatio(theme.colors[token], theme.colors["--bg"])).toBeGreaterThanOrEqual(4.5);
      });
    }
  }

  it("themes use distinct hues for table, column, alias and schema", () => {
    for (const theme of BUILTIN_THEMES) {
      const set = new Set(["--syn-table", "--syn-column", "--syn-alias", "--syn-schema"].map((t) => theme.colors[t as keyof typeof theme.colors]));
      expect(set.size, theme.name).toBe(4);
    }
  });
});

describe("code schemes", () => {
  for (const scheme of CODE_SCHEMES) {
    for (const token of [...SYNTAX, "--code-fg", "--code-gutter"]) {
      it(`${scheme.name}: ${token} on --code-bg is at least 4.5:1`, () => {
        expect(contrastRatio(scheme.colors[token as keyof typeof scheme.colors], scheme.colors["--code-bg"])).toBeGreaterThanOrEqual(4.5);
      });
    }
  }
});
