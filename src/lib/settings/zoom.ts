/*
 * App zoom (Cmd/Ctrl + plus, minus, zero): steps the UI, editor and grid font sizes together, clamped to
 * each setting's range, and stores them through the settings store like the Settings screen does.
 */
import { DEFAULTS, defFor, type NumberDef } from "./schema";
import { settings } from "./settings.svelte";

export type ZoomDirection = "in" | "out" | "reset";

const KEYS = ["uiFontSize", "editorFontSize", "gridFontSize"] as const;
type ZoomKey = (typeof KEYS)[number];
export type FontSizes = Record<ZoomKey, number>;

export function zoomedSizes(current: FontSizes, dir: ZoomDirection): FontSizes {
  const next = {} as FontSizes;
  for (const key of KEYS) {
    if (dir === "reset") {
      next[key] = DEFAULTS[key];
      continue;
    }
    const def = defFor(key) as NumberDef;
    const value = current[key] + (dir === "in" ? 1 : -1);
    next[key] = Math.min(def.max ?? value, Math.max(def.min ?? value, value));
  }
  return next;
}

export function zoom(dir: ZoomDirection): void {
  const next = zoomedSizes(settings.values, dir);
  for (const key of KEYS) if (settings.values[key] !== next[key]) settings.set(key, next[key]);
}

/** The zoom direction of a keydown (Cmd/Ctrl with +, =, -, 0 or the numpad keys), or null. */
export function isZoomKey(e: KeyboardEvent): ZoomDirection | null {
  if (!(e.metaKey || e.ctrlKey) || e.altKey) return null;
  if (e.key === "+" || e.key === "=" || e.code === "NumpadAdd") return "in";
  if (e.key === "-" || e.key === "_" || e.code === "NumpadSubtract") return "out";
  if (e.key === "0" || e.code === "Numpad0") return "reset";
  return null;
}
