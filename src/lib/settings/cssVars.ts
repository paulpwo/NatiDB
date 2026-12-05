/*
 * CSS custom properties derived from the settings. They live on :root next to the theme tokens;
 * applyTheme re-asserts them after it rewrites the layout tokens, so a theme change never
 * resets a font size.
 */
import type { GridDensity, SettingsValues } from "./schema";

export const ROW_HEIGHTS: Record<GridDensity, number> = { compact: 22, comfortable: 26, spacious: 32 };

const UI_FONT = '"Inter Variable", system-ui, -apple-system, "Segoe UI", sans-serif';
const UI_SYSTEM = 'system-ui, -apple-system, "Segoe UI", sans-serif';
const CODE_FONT = '"JetBrains Mono Variable", ui-monospace, "SF Mono", Menlo, monospace';
const CODE_SYSTEM = 'ui-monospace, "SF Mono", Menlo, Consolas, "Liberation Mono", monospace';

const px = (n: number) => `${n}px`;

export function settingsVars(v: SettingsValues): Record<string, string> {
  const ui = v.uiFontSize;
  return {
    "--fs-ui": px(ui),
    "--font-size": px(ui),
    "--fs-xs": px(ui - 2),
    "--fs-sm": px(ui - 1),
    "--fs-base": px(ui),
    "--fs-md": px(ui + 1),
    "--fs-lg": px(ui + 3),
    "--fs-xl": px(ui + 7),
    "--control-height": px(Math.round((ui * 28) / 13)),
    "--fs-editor": px(v.editorFontSize),
    "--font-size-editor": px(v.editorFontSize),
    "--fs-grid": px(v.gridFontSize),
    "--editor-line-height": String(v.editorLineHeight),
    "--row-height": px(ROW_HEIGHTS[v.gridDensity]),
    "--font-ui": v.uiFont === "system" ? UI_SYSTEM : UI_FONT,
    "--font-mono": v.codeFont === "system" ? CODE_SYSTEM : CODE_FONT,
  };
}

let current: Record<string, string> = {};

/** Remembers the variables and writes them on the root element. */
export function paintSettingsVars(vars: Record<string, string>, root: HTMLElement = document.documentElement): void {
  current = vars;
  reapplySettingsVars(root);
}

/** Writes the last painted variables again (used after a theme rewrites the layout tokens). */
export function reapplySettingsVars(root: HTMLElement = document.documentElement): void {
  for (const [name, value] of Object.entries(current)) root.style.setProperty(name, value);
}
