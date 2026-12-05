import type { ThemeDef } from "../api";
import { reapplySettingsVars } from "../settings/cssVars";
import { BUILTIN_THEMES, DEFAULT_LIGHT_ID, DEFAULT_THEME_ID } from "./builtin";
import { COLOR_TOKENS, LAYOUT_TOKENS, type Theme, type ThemeColors } from "./tokens";

/** Writes the theme's tokens on the root element plus data-theme and color-scheme. */
export function applyTheme(theme: Theme, root: HTMLElement = document.documentElement): void {
  const style = root.style;
  for (const [name, value] of Object.entries(LAYOUT_TOKENS)) style.setProperty(name, value);
  for (const name of COLOR_TOKENS) style.setProperty(name, theme.colors[name]);
  // Font sizes, families and row height come from the user's settings, not from the theme.
  reapplySettingsVars(root);
  style.colorScheme = theme.kind;
  root.dataset.theme = theme.id;
}

/** Completes a user theme with the built-in theme of the same kind, so it is a full token set. */
export function mergeUserTheme(def: ThemeDef): Theme {
  const base = BUILTIN_THEMES.find((t) => t.id === (def.kind === "light" ? DEFAULT_LIGHT_ID : DEFAULT_THEME_ID))!;
  const colors: ThemeColors = { ...base.colors };
  for (const [key, value] of Object.entries(def.colors)) {
    if ((COLOR_TOKENS as readonly string[]).includes(key)) colors[key as keyof ThemeColors] = value;
  }
  return { id: def.id, name: def.name, kind: def.kind, colors, builtin: false };
}
