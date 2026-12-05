/* Command palette open state. "themes" mode lists themes with live preview. */

export type PaletteMode = "root" | "themes";

class PaletteState {
  open = $state(false);
  mode = $state<PaletteMode>("root");

  show(mode: PaletteMode = "root"): void {
    this.mode = mode;
    this.open = true;
  }

  close(): void {
    this.open = false;
  }

  toggle(): void {
    if (this.open) this.close();
    else this.show("root");
  }
}

export const palette = new PaletteState();
