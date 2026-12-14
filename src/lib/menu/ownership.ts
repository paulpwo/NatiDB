/*
 * Who handles a shortcut shared by the native menu and the in-app key handlers.
 * In the desktop shell the menu accelerator is the single owner and the in-app handlers ignore the event, so an
 * action never runs twice. In a plain browser (dev, tests) there is no menu and the in-app handlers keep the keys.
 */

export function inDesktopShell(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

const PLAIN = new Set(["k", "b", "t", "s", "w", "o", "enter", ",", "=", "-", "0"]);
const SHIFTED = new Set(["h", "enter", "n"]);

/** True when the keydown is a menu accelerator that the native menu already handles. */
export function ownedByMenu(e: KeyboardEvent): boolean {
  if (!inDesktopShell()) return false;
  if (!(e.metaKey || e.ctrlKey) || e.altKey) return false;
  const key = e.key.toLowerCase();
  return e.shiftKey ? SHIFTED.has(key) : PLAIN.has(key);
}
