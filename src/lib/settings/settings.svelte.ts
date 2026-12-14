/*
 * Typed, persisted user settings (S15). One object in localStorage "natidb.settings" (versioned,
 * validated and clamped on load, defaults when missing or corrupt), applied live.
 *
 * Two settings are read by other features through their own keys, so those keys stay the
 * source of truth: "natidb.fetchSize" (results toolbar) and "natidb.update.auto" (updater,
 * "off" disables). They are read on load and written whenever the user changes them here.
 * The theme is not duplicated: it stays in the theme store ("natidb.theme").
 */
import { paintSettingsVars, settingsVars } from "./cssVars";
import { DEFAULTS, VALUE_DEFS, defFor, sectionKeys, validateValue, type SectionId, type SettingKey, type SettingsValues } from "./schema";

export const SETTINGS_KEY = "natidb.settings";
export const SETTINGS_VERSION = 1;
const FETCH_KEY = "natidb.fetchSize";
const AUTO_UPDATE_KEY = "natidb.update.auto";

function read(key: string): string | null {
  try {
    return localStorage.getItem(key);
  } catch {
    return null;
  }
}

function write(key: string, value: string): void {
  try {
    localStorage.setItem(key, value);
  } catch {
    /* storage unavailable: the value lasts for this run only */
  }
}

function legacyFetchSize(): number | null {
  const raw = read(FETCH_KEY)?.trim();
  return raw != null && /^\d+(\.\d+)?$/.test(raw) ? validateValue("fetchSize", Number(raw)) : null;
}

function legacyAutoUpdate(): boolean | null {
  const raw = read(AUTO_UPDATE_KEY);
  return raw == null ? null : raw !== "off";
}

function loadValues(): SettingsValues {
  const values: SettingsValues = { ...DEFAULTS, aiSampleConnections: [], navFolders: [] };
  const raw = read(SETTINGS_KEY);
  if (raw) {
    try {
      const parsed: unknown = JSON.parse(raw);
      const stored = (parsed as { values?: unknown } | null)?.values;
      if (stored && typeof stored === "object" && !Array.isArray(stored)) {
        for (const def of VALUE_DEFS) {
          (values as unknown as Record<string, unknown>)[def.key] = validateValue(def.key, (stored as Record<string, unknown>)[def.key]);
        }
      }
    } catch {
      /* corrupt JSON: defaults */
    }
  }
  const fetchSize = legacyFetchSize();
  if (fetchSize !== null) values.fetchSize = fetchSize;
  const auto = legacyAutoUpdate();
  if (auto !== null) values.autoUpdate = auto;
  return values;
}

export class SettingsState {
  values = $state<SettingsValues>(loadValues());

  /** Validates, stores and applies one setting. */
  set<K extends SettingKey>(key: K, raw: unknown): SettingsValues[K] {
    const value = validateValue(key, raw);
    this.values[key] = value;
    this.#commit([key]);
    return value;
  }

  /** Restores defaults for one section, or for everything. */
  reset(section?: SectionId): void {
    // Sidebar folders are user data, not a preference: a reset never deletes them.
    const keys = section ? sectionKeys(section) : VALUE_DEFS.filter((d) => d.kind !== "folders").map((d) => d.key);
    for (const key of keys) (this.values as unknown as Record<string, unknown>)[key] = Array.isArray(DEFAULTS[key]) ? [...(DEFAULTS[key] as string[])] : DEFAULTS[key];
    this.#commit(keys);
  }

  /** Picks up values other features changed through their own keys (e.g. the toolbar's fetch size). */
  syncExternal(): void {
    const fetchSize = legacyFetchSize();
    if (fetchSize !== null) this.values.fetchSize = fetchSize;
    const auto = legacyAutoUpdate();
    if (auto !== null) this.values.autoUpdate = auto;
  }

  /** Paints the CSS variables; call once at startup. */
  apply(): void {
    paintSettingsVars(settingsVars(this.values));
  }

  label(key: SettingKey): string {
    return defFor(key).label;
  }

  #commit(changed: SettingKey[]): void {
    write(SETTINGS_KEY, JSON.stringify({ version: SETTINGS_VERSION, values: $state.snapshot(this.values) }));
    if (changed.includes("fetchSize")) write(FETCH_KEY, String(this.values.fetchSize));
    if (changed.includes("autoUpdate")) write(AUTO_UPDATE_KEY, this.values.autoUpdate ? "on" : "off");
    this.apply();
  }
}

export const settings = new SettingsState();

/** Call once at startup: loads the stored settings and paints them on :root. */
export function applySettings(): void {
  settings.syncExternal();
  settings.apply();
}
