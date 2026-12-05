/* Open state of the settings screen. */
import { settings } from "./settings.svelte";

class SettingsScreenState {
  isOpen = $state(false);

  open(): void {
    // The results toolbar may have changed the fetch size since the screen was last shown.
    settings.syncExternal();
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
