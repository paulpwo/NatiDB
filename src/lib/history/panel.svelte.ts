/* Open state of the query history panel. */

class HistoryPanelState {
  open = $state(false);

  show(): void {
    this.open = true;
  }

  close(): void {
    this.open = false;
  }

  toggle(): void {
    this.open = !this.open;
  }
}

export const historyPanel = new HistoryPanelState();
