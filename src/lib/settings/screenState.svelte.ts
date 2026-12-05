/* Open state of the settings screen. */
import type { SectionId } from "./schema";
import { settings } from "./settings.svelte";

class SettingsScreenState {
  isOpen = $state(false);
  /** Section the next open should show (e.g. "ai" from the Ask AI panel); consumed by the screen. */
  requested = $state<SectionId | null>(null);

  open(section?: SectionId): void {
    // The results toolbar may have changed the fetch size since the screen was last shown.
    settings.syncExternal();
    if (section) this.requested = section;
    this.isOpen = true;
  }

  close(): void {
    this.isOpen = false;
  }

  toggle(): void {
    if (this.isOpen) this.close();
    else this.open();
  }
}

export const settingsScreen = new SettingsScreenState();
