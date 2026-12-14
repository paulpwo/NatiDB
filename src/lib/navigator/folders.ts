/*
 * Pure helpers for sidebar folders. Folders are derived from ConnectionConfig.folder and
 * completed by the stored list in settings (empty folders and colors).
 */
import type { ConnectionConfig } from "../api/types";
import type { NavFolder } from "../settings/schema";

/** A user-facing message when the name cannot be used, null when it is fine. `current` is the folder being renamed. */
export function folderNameError(name: string, existing: string[], current?: string): string | null {
  const wanted = name.trim();
  if (wanted === "") return "Enter a folder name.";
  const lower = wanted.toLowerCase();
  const clash = existing.find((e) => e.toLowerCase() === lower && e !== current);
  return clash ? `A folder named "${clash}" already exists.` : null;
}

/** Every folder name, from connections and from the stored list, sorted like the sidebar. */
export function folderNames(connections: ConnectionConfig[], stored: NavFolder[]): string[] {
  const names = new Set<string>(stored.map((f) => f.name));
  for (const c of connections) if (c.folder) names.add(c.folder);
  return [...names].sort((a, b) => a.localeCompare(b));
}
