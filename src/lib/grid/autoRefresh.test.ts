/* T11 / S13: auto-refresh scheduling and pausing with fake timers. */
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { AutoRefresh } from "./autoRefresh";

beforeEach(() => vi.useFakeTimers());
afterEach(() => vi.useRealTimers());

function setup(canRun = () => true) {
  const run = vi.fn(async () => {});
  const timer = new AutoRefresh({ run, canRun });
  return { run, timer };
}

describe("AutoRefresh", () => {
  it("does nothing while off", async () => {
    const { run, timer } = setup();
    expect(timer.scheduled).toBe(false);
    await vi.advanceTimersByTimeAsync(120_000);
    expect(run).not.toHaveBeenCalled();
  });

  it("runs every interval once turned on and stops when turned off", async () => {
    const { run, timer } = setup();
    timer.setInterval(5);
    await vi.advanceTimersByTimeAsync(4_999);
    expect(run).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(1);
    expect(run).toHaveBeenCalledTimes(1);
    await vi.advanceTimersByTimeAsync(10_000);
    expect(run).toHaveBeenCalledTimes(3);
    timer.setInterval(0);
    expect(timer.scheduled).toBe(false);
    await vi.advanceTimersByTimeAsync(60_000);
    expect(run).toHaveBeenCalledTimes(3);
  });

  it("changing the interval restarts the countdown", async () => {
    const { run, timer } = setup();
    timer.setInterval(30);
    await vi.advanceTimersByTimeAsync(20_000);
    timer.setInterval(10);
    await vi.advanceTimersByTimeAsync(9_999);
    expect(run).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(1);
    expect(run).toHaveBeenCalledTimes(1);
  });

  it("skips ticks while editing or with pending changes, then resumes", async () => {
    let blocked = true;
    const { run, timer } = setup(() => !blocked);
    timer.setInterval(5);
    await vi.advanceTimersByTimeAsync(15_000);
    expect(run).not.toHaveBeenCalled();
    expect(timer.scheduled).toBe(true);
    blocked = false;
    await vi.advanceTimersByTimeAsync(5_000);
    expect(run).toHaveBeenCalledTimes(1);
  });

  it("clears the timer while the tab is hidden and re-arms it when shown", async () => {
    const { run, timer } = setup();
    timer.setInterval(10);
    timer.setActive(false);
    expect(timer.scheduled).toBe(false);
    await vi.advanceTimersByTimeAsync(60_000);
    expect(run).not.toHaveBeenCalled();
    timer.setActive(true);
    await vi.advanceTimersByTimeAsync(10_000);
    expect(run).toHaveBeenCalledTimes(1);
  });

  it("never overlaps: the next tick is armed after a slow refresh finishes", async () => {
    let release!: () => void;
    const run = vi.fn(() => new Promise<void>((r) => (release = r)));
    const timer = new AutoRefresh({ run, canRun: () => true });
    timer.setInterval(5);
    await vi.advanceTimersByTimeAsync(5_000);
    expect(run).toHaveBeenCalledTimes(1);
    await vi.advanceTimersByTimeAsync(30_000);
    expect(run).toHaveBeenCalledTimes(1);
    release();
    await vi.advanceTimersByTimeAsync(5_000);
    expect(run).toHaveBeenCalledTimes(2);
  });

  it("dispose clears everything for good", async () => {
    const { run, timer } = setup();
    timer.setInterval(5);
    timer.dispose();
    timer.setInterval(5);
    timer.setActive(true);
    await vi.advanceTimersByTimeAsync(60_000);
    expect(run).not.toHaveBeenCalled();
  });

  it("a failing refresh does not stop the schedule", async () => {
    const warn = vi.spyOn(console, "warn").mockImplementation(() => {});
    const run = vi.fn().mockRejectedValueOnce(new Error("boom")).mockResolvedValue(undefined);
    const timer = new AutoRefresh({ run, canRun: () => true });
    timer.setInterval(5);
    await vi.advanceTimersByTimeAsync(10_000);
    expect(run).toHaveBeenCalledTimes(2);
    warn.mockRestore();
  });
});
