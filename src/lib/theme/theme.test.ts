import { beforeEach, describe, expect, it, vi } from "vitest";

const { listUserThemes } = vi.hoisted(() => ({ listUserThemes: vi.fn() }));
vi.mock("../api", () => ({ listUserThemes, themesDir: vi.fn(async () => "/cfg/themes") }));

import { ThemeState, STORAGE_KEY } from "./theme.svelte";
import { applyTheme, mergeUserTheme } from "./apply";
import { BUILTIN_THEMES } from "./builtin";

function mockSystem(dark: boolean) {
  const listeners = new Set<() => void>();
  const mql = {
    matches: dark,
    addEventListener: (_: string, cb: () => void) => listeners.add(cb),
    removeEventListener: (_: string, cb: () => void) => listeners.delete(cb),
  };
  vi.stubGlobal("matchMedia", () => mql);
  return {
    flip(next: boolean) {
      mql.matches = next;
      listeners.forEach((cb) => cb());
    },
  };
}

beforeEach(() => {
  localStorage.clear();
  document.documentElement.removeAttribute("style");
  document.documentElement.removeAttribute("data-theme");
  listUserThemes.mockReset().mockResolvedValue([]);
  mockSystem(true);
});

describe("applyTheme", () => {
  it("sets every token, data-theme and color-scheme on the root", () => {
    const light = BUILTIN_THEMES.find((t) => t.id === "natidb-light")!;
    applyTheme(light, document.documentElement);
    const root = document.documentElement;
    expect(root.dataset.theme).toBe("natidb-light");
    expect(root.style.colorScheme).toBe("light");
    expect(root.style.getPropertyValue("--bg")).toBe(light.colors["--bg"]);
    expect(root.style.getPropertyValue("--accent-fg")).toBe(light.colors["--accent-fg"]);
    expect(root.style.getPropertyValue("--row-height")).not.toBe("");
  });
});

describe("mergeUserTheme", () => {
  it("overlays the user's colors on the built-in theme of the same kind", () => {
    const t = mergeUserTheme({ id: "u", name: "U", kind: "light", colors: { "--bg": "#ffffff" } });
    expect(t.builtin).toBe(false);
    expect(t.colors["--bg"]).toBe("#ffffff");
    expect(t.colors["--fg"]).toBe(BUILTIN_THEMES.find((b) => b.id === "natidb-light")!.colors["--fg"]);
  });
});

describe("ThemeState", () => {
  it("defaults to NatiDB Dark and applies it", () => {
    const s = new ThemeState();
    s.init();
    expect(s.active.id).toBe("natidb-dark");
    expect(document.documentElement.dataset.theme).toBe("natidb-dark");
  });

  it("switches live and persists the choice in localStorage", () => {
    const s = new ThemeState();
    s.init();
    s.select("polar");
    expect(document.documentElement.dataset.theme).toBe("polar");
    expect(JSON.parse(localStorage.getItem(STORAGE_KEY)!)).toMatchObject({ id: "polar", followSystem: false });
    const again = new ThemeState();
    again.init();
    expect(again.active.id).toBe("polar");
  });

  it("falls back to the default when the stored theme no longer exists", () => {
    localStorage.setItem(STORAGE_KEY, JSON.stringify({ id: "gone", followSystem: false }));
    const s = new ThemeState();
    s.init();
    expect(s.active.id).toBe("natidb-dark");
  });

  it("ignores corrupt storage", () => {
    localStorage.setItem(STORAGE_KEY, "{oops");
    const s = new ThemeState();
    s.init();
    expect(s.active.id).toBe("natidb-dark");
  });

  it("follows the system light/dark pair and reacts to changes", () => {
    const sys = mockSystem(false);
    const s = new ThemeState();
    s.init();
    s.setFollowSystem(true);
    expect(s.active.id).toBe("natidb-light");
    sys.flip(true);
    expect(s.active.id).toBe("natidb-dark");
    expect(document.documentElement.dataset.theme).toBe("natidb-dark");
    s.select("midnight");
    expect(s.followSystem).toBe(false);
  });

  it("merges user themes into the picker and skips ids that clash with built-ins", async () => {
    listUserThemes.mockResolvedValue([
      { id: "mine", name: "Mine", kind: "dark", colors: { "--accent": "#ff00aa" } },
      { id: "polar", name: "Fake Polar", kind: "dark", colors: {} },
    ]);
    const s = new ThemeState();
    s.init();
    await s.loadUserThemes();
    expect(s.all.map((t) => t.id)).toContain("mine");
    expect(s.all.filter((t) => t.id === "polar")).toHaveLength(1);
    s.select("mine");
    expect(document.documentElement.style.getPropertyValue("--accent")).toBe("#ff00aa");
  });

  it("keeps a stored user theme selected once the user themes load", async () => {
    localStorage.setItem(STORAGE_KEY, JSON.stringify({ id: "mine", followSystem: false }));
    listUserThemes.mockResolvedValue([{ id: "mine", name: "Mine", kind: "dark", colors: { "--accent": "#ff00aa" } }]);
    const s = new ThemeState();
    s.init();
    expect(s.active.id).toBe("natidb-dark");
    await s.loadUserThemes();
    expect(s.active.id).toBe("mine");
  });
});
