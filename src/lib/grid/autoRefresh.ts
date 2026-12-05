/*
 * Timer behind the toolbar's auto-refresh. One timeout at a time: the next one is armed only after
 * the refresh finished, so runs never overlap. A tick is skipped (and re-armed) while `canRun` is
 * false, which is how editing and pending changes pause it. Deactivating (tab hidden or closed)
 * clears the timer outright.
 */
export interface AutoRefreshOptions {
  run: () => void | Promise<void>;
  /** False pauses the refresh for this tick (pending edits, a cell being edited, a run in flight). */
  canRun: () => boolean;
}

export class AutoRefresh {
  private timer: ReturnType<typeof setTimeout> | undefined;
  private seconds = 0;
  private active = true;
  private disposed = false;

  constructor(private readonly opts: AutoRefreshOptions) {}

  /** Interval in seconds; 0 turns it off. */
  setInterval(seconds: number): void {
    this.seconds = seconds;
    this.arm();
  }

  get interval(): number {
    return this.seconds;
  }

  /** False while the tab is hidden: the timer is cleared and comes back when it shows again. */
  setActive(active: boolean): void {
    this.active = active;
    this.arm();
  }

  get scheduled(): boolean {
    return this.timer !== undefined;
  }

  dispose(): void {
    this.disposed = true;
    this.clear();
  }

  private clear(): void {
    if (this.timer !== undefined) clearTimeout(this.timer);
    this.timer = undefined;
  }

  private arm(): void {
    this.clear();
    if (this.disposed || !this.active || this.seconds <= 0) return;
    this.timer = setTimeout(() => void this.tick(), this.seconds * 1000);
  }

  private async tick(): Promise<void> {
    this.timer = undefined;
    if (this.disposed || !this.active || this.seconds <= 0) return;
    if (this.opts.canRun()) {
      try {
        await this.opts.run();
      } catch (e) {
        console.warn("auto-refresh failed", e);
      }
    }
    this.arm();
  }
}
