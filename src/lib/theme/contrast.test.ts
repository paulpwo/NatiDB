import { describe, expect, it } from "vitest";
import { contrastRatio } from "./contrast";
import { BUILTIN_THEMES } from "./builtin";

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
    for (const n of ["NatiDB Dark", "NatiDB Light", "Midnight", "Polar", "Solarized Dark", "Solarized Light"]) {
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
