/* Which script tab has the "Ask AI" panel open. The panel itself owns its prompt and request state. */

class AskAiState {
  openTabId = $state<string | null>(null);
  /** Bumped on every open request so an already-open panel takes focus again. */
  focusTick = $state(0);

  open(tabId: string): void {
    this.openTabId = tabId;
    this.focusTick++;
  }

  close(): void {
    this.openTabId = null;
  }
}

export const askAi = new AskAiState();
