/* Chrome state: sidebar visibility and width (width persisted in localStorage). */

const WIDTH_KEY = "natidb.sidebarWidth";
export const SIDEBAR_MIN = 200;
export const SIDEBAR_MAX = 560;
export const SIDEBAR_DEFAULT = 280;

function storedWidth(): number {
  try {
    const n = Number(localStorage.getItem(WIDTH_KEY));
    return Number.isFinite(n) && n >= SIDEBAR_MIN && n <= SIDEBAR_MAX ? n : SIDEBAR_DEFAULT;
  } catch {
    return SIDEBAR_DEFAULT;
  }
}

class ShellState {
  sidebarVisible = $state(true);
  sidebarWidth = $state(storedWidth());

  toggleSidebar(): void {
    this.sidebarVisible = !this.sidebarVisible;
  }

  /** Called when a resize ends so dragging does not write on every pointer move. */
  persistWidth(): void {
    try {
      localStorage.setItem(WIDTH_KEY, String(this.sidebarWidth));
    } catch {
      /* not persisted this run */
    }
  }
}

export const shell = new ShellState();
