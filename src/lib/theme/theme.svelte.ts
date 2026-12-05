/*
 * Active theme, the picker list (built-in + user themes) and persistence.
 * The choice lives in localStorage "natidb.theme"; "follow system" maps the OS light/dark
 * preference onto a light/dark pair.
 */
import { listUserThemes, themesDir } from "../api";
import { applyTheme, mergeUserTheme } from "./apply";
import { BUILTIN_THEMES, DEFAULT_LIGHT_ID, DEFAULT_THEME_ID } from "./builtin";
import type { Theme } from "./tokens";

export const STORAGE_KEY = "natidb.theme";

interface Stored {
  id: string;
  followSystem: boolean;
  lightId: string;
  darkId: string;
}

export class ThemeState {
  userThemes = $state<Theme[]>([]);
  preferredId = $state(DEFAULT_THEME_ID);
  followSystem = $state(false);
  lightId = $state(DEFAULT_LIGHT_ID);
  darkId = $state(DEFAULT_THEME_ID);
  systemDark = $state(true);

  #media: MediaQueryList | null = null;

  all = $derived<Theme[]>([...BUILTIN_THEMES, ...this.userThemes]);

  /** The theme currently on screen. */
  active = $derived.by<Theme>(() => {
    const id = this.followSystem ? (this.systemDark ? this.darkId : this.lightId) : this.preferredId;
    return this.all.find((t) => t.id === id) ?? BUILTIN_THEMES[0];
  });

  /** Reads the stored choice, applies it and starts following the OS preference. */
  init(): void {
    if (this.#media) {
      this.#apply();
      return;
    }
    this.#restore();
    if (typeof matchMedia === "function") {
      this.#media = matchMedia("(prefers-color-scheme: dark)");
      this.systemDark = this.#media.matches;
      this.#media.addEventListener("change", () => {
        this.systemDark = this.#media?.matches ?? true;
        this.#apply();
      });
    }
    this.#apply();
  }

  select(id: string): void {
    const theme = this.all.find((t) => t.id === id);
    if (!theme) return;
    this.preferredId = id;
    this.followSystem = false;
    if (theme.kind === "light") this.lightId = id;
    else this.darkId = id;
    this.#commit();
  }

  setFollowSystem(on: boolean): void {
    this.followSystem = on;
    this.#commit();
  }

  /** Loads JSON themes from the themes folder; ids that clash with built-ins are ignored. */
  async loadUserThemes(): Promise<void> {
    try {
      const defs = await listUserThemes();
      const builtinIds = new Set(BUILTIN_THEMES.map((t) => t.id));
      this.userThemes = defs.filter((d) => !builtinIds.has(d.id)).map(mergeUserTheme);
    } catch {
      this.userThemes = [];
    }
    this.#apply();
  }

  themesFolder(): Promise<string> {
    return themesDir();
  }

  #restore(): void {
    try {
      const raw = localStorage.getItem(STORAGE_KEY);
      if (!raw) return;
      const s = JSON.parse(raw) as Partial<Stored>;
      if (typeof s.id === "string") this.preferredId = s.id;
      if (typeof s.followSystem === "boolean") this.followSystem = s.followSystem;
      if (typeof s.lightId === "string") this.lightId = s.lightId;
      if (typeof s.darkId === "string") this.darkId = s.darkId;
    } catch {
      /* corrupt storage: keep defaults */
    }
  }

  #commit(): void {
    const s: Stored = {
      id: this.preferredId,
      followSystem: this.followSystem,
      lightId: this.lightId,
      darkId: this.darkId,
    };
    try {
      localStorage.setItem(STORAGE_KEY, JSON.stringify(s));
    } catch {
      /* storage unavailable: the choice lasts for this run only */
    }
    this.#apply();
  }

  #apply(): void {
    applyTheme(this.active);
  }
}

export const theme = new ThemeState();
