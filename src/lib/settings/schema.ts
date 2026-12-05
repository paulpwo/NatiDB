/*
 * Setting definitions (S15): one table drives validation, defaults, the settings screen, the
 * search box and "reset". Adding a setting means adding one entry here.
 */
import { CODE_SCHEME_OPTIONS, MATCH_THEME_ID } from "../editor/codeSchemes";
import type { DateFormat } from "../grid/virtual";

export type SectionId = "appearance" | "editor" | "results" | "updates" | "about";

export const SECTIONS: { id: SectionId; label: string }[] = [
  { id: "appearance", label: "Appearance" },
  { id: "editor", label: "Editor" },
  { id: "results", label: "Results" },
  { id: "updates", label: "Updates" },
  { id: "about", label: "About" },
];

export type GridDensity = "compact" | "comfortable" | "spacious";
export type UiFont = "inter" | "system";
export type CodeFont = "jetbrains" | "system";

export interface SettingsValues {
  uiFontSize: number;
  editorFontSize: number;
  gridFontSize: number;
  gridDensity: GridDensity;
  uiFont: UiFont;
  codeFont: CodeFont;
  /** Id of a code color scheme, or "theme" to follow the app theme. */
  codeScheme: string;
  editorLineHeight: number;
  tabSize: number;
  insertSpaces: boolean;
  wordWrap: boolean;
  lineNumbers: boolean;
  highlightActiveLine: boolean;
  autosaveMs: number;
  autocomplete: boolean;
  fetchSize: number;
  showNull: boolean;
  dateFormat: DateFormat;
  maxColumnWidth: number;
  autoUpdate: boolean;
  /** AI query assistant. Keys live in the OS keychain, never here. */
  aiProvider: "anthropic" | "openai" | "xai" | "compatible";
  /** Empty = the provider default model. */
  aiModel: string;
  /** Base URL of the OpenAI-compatible endpoint ("compatible" provider only). */
  aiBaseUrl: string;
  /** Speech-to-text service for voice notes; "off" hides the mic button. */
  aiTranscription: "openai" | "groq" | "off";
  /** Connection ids whose sample values the agent may read (opt-in, empty by default). */
  aiSampleConnections: string[];
}

export type SettingKey = keyof SettingsValues;

interface Base {
  section: SectionId;
  label: string;
  description: string;
  /** Extra words the search box matches besides the label. */
  keywords?: string;
}

export interface NumberDef extends Base {
  kind: "number";
  key: SettingKey;
  min: number;
  max: number;
  /** Granularity; values snap to it. */
  step: number;
  unit?: string;
  /** Show a slider next to the number box. */
  slider?: boolean;
}
export interface BooleanDef extends Base {
  kind: "boolean";
  key: SettingKey;
}
export interface ChoiceDef extends Base {
  kind: "choice";
  key: SettingKey;
  options: { value: string; label: string }[];
}
export type ValueDef = NumberDef | BooleanDef | ChoiceDef;

/** Rows that are not stored in the settings object: theme state lives in the theme store. */
export interface CustomDef extends Base {
  kind: "theme" | "followSystem" | "about";
  key: string;
}
export type RowDef = ValueDef | CustomDef;

export const DEFAULTS: SettingsValues = {
  uiFontSize: 13,
  editorFontSize: 13.5,
  gridFontSize: 13,
  gridDensity: "comfortable",
  uiFont: "inter",
  codeFont: "jetbrains",
  codeScheme: MATCH_THEME_ID,
  editorLineHeight: 1.6,
  tabSize: 4,
  insertSpaces: true,
  wordWrap: false,
  lineNumbers: true,
  highlightActiveLine: true,
  autosaveMs: 500,
  autocomplete: true,
  fetchSize: 500,
  showNull: true,
  dateFormat: "iso-space",
  maxColumnWidth: 420,
  autoUpdate: true,
  aiProvider: "anthropic",
  aiModel: "",
  aiBaseUrl: "",
  aiTranscription: "openai",
  aiSampleConnections: [],
};

export const VALUE_DEFS: ValueDef[] = [
  { section: "appearance", kind: "number", key: "uiFontSize", label: "UI font size", description: "Size of menus, sidebar and dialogs.", keywords: "text interface", min: 11, max: 18, step: 1, unit: "px", slider: true },
  { section: "appearance", kind: "number", key: "editorFontSize", label: "Editor font size", description: "Size of SQL text in the editor.", keywords: "code sql", min: 10, max: 24, step: 0.5, unit: "px", slider: true },
  { section: "appearance", kind: "number", key: "gridFontSize", label: "Results grid font size", description: "Size of cell text in result grids.", keywords: "cells data", min: 10, max: 20, step: 0.5, unit: "px", slider: true },
  {
    section: "appearance", kind: "choice", key: "gridDensity", label: "Grid density", description: "Row height of result grids.", keywords: "row height spacing",
    options: [
      { value: "compact", label: "Compact" },
      { value: "comfortable", label: "Comfortable" },
      { value: "spacious", label: "Spacious" },
    ],
  },
  {
    section: "appearance", kind: "choice", key: "uiFont", label: "UI font family", description: "Font for interface text.", keywords: "typeface inter system",
    options: [
      { value: "inter", label: "Inter (bundled)" },
      { value: "system", label: "System" },
    ],
  },
  {
    section: "appearance", kind: "choice", key: "codeFont", label: "Code font family", description: "Font for the editor and cell data.", keywords: "typeface monospace jetbrains mono system",
    options: [
      { value: "jetbrains", label: "JetBrains Mono (bundled)" },
      { value: "system", label: "System monospace" },
    ],
  },
  { section: "appearance", kind: "number", key: "editorLineHeight", label: "Editor line height", description: "Space between editor lines, as a multiple of the font size.", keywords: "spacing leading", min: 1.3, max: 2, step: 0.05, slider: true },
  {
    section: "editor", kind: "choice", key: "codeScheme", label: "Code colors", description: "Colors of SQL text in the editor. Match app theme follows the theme; a scheme keeps its own colors in every theme.", keywords: "syntax highlighting scheme theme graphite paper",
    options: CODE_SCHEME_OPTIONS,
  },
  {
    section: "editor", kind: "choice", key: "tabSize", label: "Tab size", description: "Width of a tab stop, in spaces.", keywords: "indent indentation",
    options: [
      { value: "2", label: "2" },
      { value: "4", label: "4" },
      { value: "8", label: "8" },
    ],
  },
  { section: "editor", kind: "boolean", key: "insertSpaces", label: "Insert spaces instead of tabs", description: "Indent with spaces when pressing Tab.", keywords: "tabs indent" },
  { section: "editor", kind: "boolean", key: "wordWrap", label: "Word wrap", description: "Wrap long lines instead of scrolling sideways.", keywords: "wrapping lines" },
  { section: "editor", kind: "boolean", key: "lineNumbers", label: "Line numbers", description: "Show the line number gutter.", keywords: "gutter" },
  { section: "editor", kind: "boolean", key: "highlightActiveLine", label: "Highlight active line", description: "Tint the line that has the caret.", keywords: "current line" },
  { section: "editor", kind: "number", key: "autosaveMs", label: "Autosave delay", description: "Wait after the last keystroke before the script file is saved.", keywords: "save debounce", min: 300, max: 5000, step: 100, unit: "ms" },
  { section: "editor", kind: "boolean", key: "autocomplete", label: "Autocomplete while typing", description: "Open suggestions as you type; Ctrl+Space still opens them on demand.", keywords: "completion suggestions intellisense" },
  { section: "results", kind: "number", key: "fetchSize", label: "Default fetch size", description: "Rows loaded per page. The results toolbar can still change it.", keywords: "page rows limit", min: 1, max: 50_000, step: 1, unit: "rows" },
  { section: "results", kind: "boolean", key: "showNull", label: "Show NULL as text", description: "Write NULL in empty database values; off leaves the cell blank.", keywords: "null empty" },
  {
    section: "results", kind: "choice", key: "dateFormat", label: "Date format", description: "How timestamp and datetime cells are shown. Copy and export keep the raw value.", keywords: "time timestamp datetime iso locale",
    options: [
      { value: "iso-space", label: "ISO with space (2026-12-05 01:10:44)" },
      { value: "iso-t", label: "ISO with T (2026-12-05T01:10:44)" },
      { value: "locale", label: "Locale" },
    ],
  },
  { section: "results", kind: "number", key: "maxColumnWidth", label: "Max column width", description: "Widest a column may start out when auto-sized.", keywords: "width size", min: 120, max: 1200, step: 10, unit: "px" },
  { section: "updates", kind: "boolean", key: "autoUpdate", label: "Check for updates automatically", description: "Look for a new version at startup, at most every few hours.", keywords: "updater upgrade version" },
];

export const CUSTOM_DEFS: CustomDef[] = [
  { section: "appearance", kind: "theme", key: "theme", label: "Theme", description: "Colors of the whole app, editor and grid.", keywords: "dark light colors" },
  { section: "appearance", kind: "followSystem", key: "followSystem", label: "Follow system appearance", description: "Switch between the light and dark theme with the operating system.", keywords: "os automatic dark light" },
  { section: "about", kind: "about", key: "about", label: "About NatiDB", description: "Version, source code and license.", keywords: "version license repository github" },
];

/** Screen order: theme rows lead the appearance section. */
export const ROWS: RowDef[] = [...CUSTOM_DEFS.slice(0, 2), ...VALUE_DEFS, CUSTOM_DEFS[2]];

const DEF_BY_KEY = new Map<string, ValueDef>(VALUE_DEFS.map((d) => [d.key, d]));
export const defFor = (key: SettingKey): ValueDef => DEF_BY_KEY.get(key)!;

function snap(n: number, def: NumberDef): number {
  const clamped = Math.min(def.max, Math.max(def.min, n));
  const decimals = (String(def.step).split(".")[1] ?? "").length;
  const snapped = def.min + Math.round((clamped - def.min) / def.step) * def.step;
  return Number(Math.min(def.max, snapped).toFixed(decimals));
}

/** A valid value for the setting: numbers are clamped and snapped, anything unusable becomes the default. */
export function validateValue<K extends SettingKey>(key: K, raw: unknown): SettingsValues[K] {
  const def = defFor(key);
  const fallback = DEFAULTS[key];
  if (def.kind === "number") {
    const n = typeof raw === "string" && raw.trim() !== "" ? Number(raw) : raw;
    return (typeof n === "number" && Number.isFinite(n) ? snap(n, def) : fallback) as SettingsValues[K];
  }
  if (def.kind === "boolean") return (typeof raw === "boolean" ? raw : fallback) as SettingsValues[K];
  const text = typeof raw === "number" ? String(raw) : raw;
  const ok = typeof text === "string" && def.options.some((o) => o.value === text);
  if (!ok) return fallback;
  return (typeof fallback === "number" ? Number(text) : text) as SettingsValues[K];
}

/** Rows whose name, description or keywords contain every word of the query. */
export function filterRows(query: string, rows: RowDef[] = ROWS): RowDef[] {
  const words = query.toLowerCase().split(/\s+/).filter(Boolean);
  if (words.length === 0) return rows;
  return rows.filter((r) => {
    const hay = `${r.label} ${r.keywords ?? ""}`.toLowerCase();
    return words.every((w) => hay.includes(w));
  });
}

/** Defaults for one section's stored settings (the theme rows are reset by the store's caller). */
export function sectionKeys(section: SectionId): SettingKey[] {
  return VALUE_DEFS.filter((d) => d.section === section).map((d) => d.key);
}
