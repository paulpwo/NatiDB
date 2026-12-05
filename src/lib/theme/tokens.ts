/*
 * Theme token model. Color tokens vary per theme; layout tokens (type scale, radii, density)
 * are shared and applied together so every component reads one set of custom properties.
 */

export const COLOR_TOKENS = [
  "--bg",
  "--bg-elevated",
  "--bg-sunken",
  "--bg-hover",
  "--bg-active",
  "--fg",
  "--fg-muted",
  "--fg-subtle",
  "--border",
  "--border-strong",
  "--accent",
  "--accent-fg",
  "--accent-soft",
  "--danger",
  "--warning",
  "--success",
  "--selection",
  "--grid-stripe",
  "--grid-header",
  "--syn-keyword",
  "--syn-string",
  "--syn-number",
  "--syn-comment",
  "--syn-function",
  "--syn-operator",
  "--syn-type",
  "--syn-table",
  "--syn-column",
  "--syn-alias",
  "--syn-schema",
] as const;

export type ColorToken = (typeof COLOR_TOKENS)[number];
export type ThemeColors = Record<ColorToken, string>;
export type ThemeKind = "dark" | "light";

export interface Theme {
  id: string;
  name: string;
  kind: ThemeKind;
  colors: ThemeColors;
  builtin: boolean;
}

/** Non-color tokens shared by every theme. */
export const LAYOUT_TOKENS: Record<string, string> = {
  "--font-ui": '"Inter Variable", system-ui, -apple-system, "Segoe UI", sans-serif',
  "--font-mono": '"JetBrains Mono Variable", ui-monospace, "SF Mono", Menlo, monospace',
  "--font-size": "13px",
  "--font-size-editor": "13.5px",
  "--fs-xs": "11px",
  "--fs-sm": "12px",
  "--fs-base": "13px",
  "--fs-md": "14px",
  "--fs-lg": "16px",
  "--fs-xl": "20px",
  "--radius-sm": "4px",
  "--radius": "6px",
  "--radius-lg": "10px",
  "--row-height": "26px",
  "--control-height": "28px",
  "--shadow-sm": "0 1px 2px rgb(0 0 0 / 0.18)",
  "--shadow": "0 2px 6px rgb(0 0 0 / 0.16), 0 8px 24px rgb(0 0 0 / 0.14)",
  "--shadow-lg": "0 12px 40px rgb(0 0 0 / 0.32), 0 2px 8px rgb(0 0 0 / 0.18)",
  "--focus-ring": "0 0 0 2px var(--bg), 0 0 0 4px color-mix(in srgb, var(--accent) 70%, transparent)",
  "--ease": "cubic-bezier(0.2, 0, 0, 1)",
};
