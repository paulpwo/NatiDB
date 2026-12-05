/*
 * Code color schemes: palettes for the SQL editor that do not follow the app theme. A scheme is a
 * set of custom properties written on the editor element only (see SqlEditor), overriding the
 * --syn-* tokens of the active theme plus the editor surface (--code-*). "Match app theme"
 * writes nothing, so the editor keeps reading the theme.
 */

export const MATCH_THEME_ID = "theme";

export const CODE_COLOR_KEYS = [
  "--code-bg",
  "--code-fg",
  "--code-gutter",
  "--code-selection",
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

export type CodeColorKey = (typeof CODE_COLOR_KEYS)[number];

export interface CodeScheme {
  id: string;
  name: string;
  kind: "dark" | "light";
  colors: Record<CodeColorKey, string>;
  /** font-weight of keywords and strings; the theme default is normal. */
  keywordWeight: string;
  stringWeight: string;
}

export const CODE_SCHEMES: CodeScheme[] = [
  {
    // Dark gray surface, steel-blue bold keywords, orange schemas, violet tables, teal columns.
    id: "graphite",
    name: "Graphite",
    kind: "dark",
    keywordWeight: "700",
    stringWeight: "700",
    colors: {
      "--code-bg": "#2b2b2b",
      "--code-fg": "#c8c8c8",
      "--code-gutter": "#939393",
      "--code-selection": "#214283",
      "--syn-keyword": "#6a9fd8",
      "--syn-string": "#e5c46e",
      "--syn-number": "#d8d8d8",
      "--syn-comment": "#6fae72",
      "--syn-function": "#d0d0d0",
      "--syn-operator": "#c4c4c4",
      "--syn-type": "#98a8bd",
      "--syn-table": "#b48be0",
      "--syn-column": "#4ec9b0",
      "--syn-alias": "#c3a2ec",
      "--syn-schema": "#d9915a",
    },
  },
  {
    id: "paper",
    name: "Paper",
    kind: "light",
    keywordWeight: "700",
    stringWeight: "400",
    colors: {
      "--code-bg": "#fdfdfb",
      "--code-fg": "#24292f",
      "--code-gutter": "#666d76",
      "--code-selection": "#cfe0fb",
      "--syn-keyword": "#1f5fb8",
      "--syn-string": "#8a6100",
      "--syn-number": "#3f3f46",
      "--syn-comment": "#2f7a3a",
      "--syn-function": "#2b2b2b",
      "--syn-operator": "#4b4b4b",
      "--syn-type": "#4d5b70",
      "--syn-table": "#7c3fb8",
      "--syn-column": "#0b7a6b",
      "--syn-alias": "#6b34a8",
      "--syn-schema": "#b0541c",
    },
  },
];

export const CODE_SCHEME_OPTIONS: { value: string; label: string }[] = [
  { value: MATCH_THEME_ID, label: "Match app theme" },
  ...CODE_SCHEMES.map((s) => ({ value: s.id, label: s.name })),
];

/** Custom properties of a scheme; empty for "Match app theme" or an unknown id. */
export function codeSchemeVars(id: string): Record<string, string> {
  const scheme = CODE_SCHEMES.find((s) => s.id === id);
  if (!scheme) return {};
  return {
    ...scheme.colors,
    "--syn-keyword-weight": scheme.keywordWeight,
    "--syn-string-weight": scheme.stringWeight,
  };
}

/** The same variables as an inline style declaration for the editor element. */
export function codeSchemeStyle(id: string): string {
  return Object.entries(codeSchemeVars(id))
    .map(([name, value]) => `${name}: ${value};`)
    .join(" ");
}
