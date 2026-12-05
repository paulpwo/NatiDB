import { describe, expect, it, vi } from "vitest";
import { KEY_AUTO, KEY_LAST_CHECK, KEY_SKIP, CHECK_INTERVAL_MS, UpdateService, type UpdateHandle, type UpdaterAdapter } from "./service.svelte";

function fakeStorage(init: Record<string, string> = {}) {
  const m = new Map(Object.entries(init));
  return { getItem: (k: string) => m.get(k) ?? null, setItem: (k: string, v: string) => void m.set(k, v), map: m };
}

function handle(over: Partial<UpdateHandle> = {}): UpdateHandle {
  return {
    version: "0.2.0",
    currentVersion: "0.1.0",
    body: "Notes",
    downloadAndInstall: vi.fn(async (cb) => {
      cb({ event: "Started", data: { contentLength: 200 } });
      cb({ event: "Progress", data: { chunkLength: 50 } });
      cb({ event: "Finished" });
    }),
    ...over,
  };
}

function setup(opts: { update?: UpdateHandle | null; storage?: Record<string, string>; now?: number; checkError?: Error; flush?: () => Promise<void> } = {}) {
  const adapter: UpdaterAdapter = {
    check: vi.fn(async () => {
      if (opts.checkError) throw opts.checkError;
      return opts.update === undefined ? handle() : opts.update;
    }),
    relaunch: vi.fn(async () => {}),
  };
  const storage = fakeStorage(opts.storage);
  const flush = opts.flush ?? vi.fn(async () => {});
  const now = { t: opts.now ?? 1_000_000_000 };
  const svc = new UpdateService(adapter, storage, () => now.t, flush);
  return { adapter, storage, flush, svc, now };
}

describe("automatic check gating", () => {
  it("does nothing when automatic checks are off", async () => {
    const { svc, adapter } = setup({ storage: { [KEY_AUTO]: "off" } });
    expect(await svc.autoCheck()).toBe(false);
    expect(adapter.check).not.toHaveBeenCalled();
  });

  it("is on by default and records the check time", async () => {
    const { svc, adapter, storage, now } = setup();
    expect(svc.autoEnabled).toBe(true);
    await svc.autoCheck();
    expect(adapter.check).toHaveBeenCalledTimes(1);
    expect(storage.map.get(KEY_LAST_CHECK)).toBe(String(now.t));
  });

  it("skips when the last check was under 6 hours ago and runs again after", async () => {
    const { svc, adapter, now } = setup({ storage: { [KEY_LAST_CHECK]: String(1_000_000_000 - CHECK_INTERVAL_MS + 1000) } });
    expect(await svc.autoCheck()).toBe(false);
    expect(adapter.check).not.toHaveBeenCalled();
    now.t += 2000;
    expect(await svc.autoCheck()).toBe(true);
    expect(adapter.check).toHaveBeenCalledTimes(1);
  });

  it("does not prompt for a skipped version but prompts for a newer one", async () => {
    const a = setup({ storage: { [KEY_SKIP]: "0.2.0" } });
    await a.svc.autoCheck();
    expect(a.svc.promptOpen).toBe(false);
    const b = setup({ storage: { [KEY_SKIP]: "0.1.5" } });
    await b.svc.autoCheck();
    expect(b.svc.promptOpen).toBe(true);
  });

  it("stays silent on network errors", async () => {
    const warn = vi.spyOn(console, "warn").mockImplementation(() => {});
    const { svc } = setup({ checkError: new Error("offline") });
    await svc.autoCheck();
    expect(svc.promptOpen).toBe(false);
    expect(svc.phase).toBe("idle");
    expect(warn).toHaveBeenCalled();
    warn.mockRestore();
  });
});

describe("prompt and install", () => {
  it("prompts only when a newer version exists", async () => {
    const { svc } = setup({ update: null });
    await svc.autoCheck();
    expect(svc.promptOpen).toBe(false);
    const b = setup();
    await b.svc.autoCheck();
    expect(b.svc.promptOpen).toBe(true);
    expect(b.svc.info?.version).toBe("0.2.0");
  });

  it("downloads nothing until the user chooses to", async () => {
    const u = handle();
    const { svc } = setup({ update: u });
    await svc.autoCheck();
    expect(u.downloadAndInstall).not.toHaveBeenCalled();
    await svc.install();
    expect(u.downloadAndInstall).toHaveBeenCalledTimes(1);
    expect(svc.phase).toBe("ready");
  });

  it("computes progress from the byte counts", async () => {
    let cb!: (e: unknown) => void;
    let done!: () => void;
    const u = handle({
      downloadAndInstall: vi.fn((c) => {
        cb = c as typeof cb;
        return new Promise<void>((r) => (done = r));
      }),
    });
    const { svc } = setup({ update: u });
    await svc.autoCheck();
    const p = svc.install();
    cb({ event: "Started", data: { contentLength: 400 } });
    cb({ event: "Progress", data: { chunkLength: 100 } });
    expect(svc.downloaded).toBe(100);
    expect(svc.total).toBe(400);
    expect(svc.percent).toBe(25);
    cb({ event: "Progress", data: { chunkLength: 100 } });
    expect(svc.percent).toBe(50);
    done();
    await p;
  });

  it("has no percent when the size is unknown", async () => {
    let cb!: (e: unknown) => void;
    let done!: () => void;
    const u = handle({ downloadAndInstall: vi.fn((c) => ((cb = c as typeof cb), new Promise<void>((r) => (done = r)))) });
    const { svc } = setup({ update: u });
    await svc.autoCheck();
    const p = svc.install();
    cb({ event: "Started", data: {} });
    cb({ event: "Progress", data: { chunkLength: 10 } });
    expect(svc.percent).toBeNull();
    done();
    await p;
  });

  it("cannot be started twice", async () => {
    let done!: () => void;
    const u = handle({ downloadAndInstall: vi.fn(() => new Promise<void>((r) => (done = r))) });
    const { svc } = setup({ update: u });
    await svc.autoCheck();
    const first = svc.install();
    await svc.install();
    expect(u.downloadAndInstall).toHaveBeenCalledTimes(1);
    done();
    await first;
  });

  it("shows the error and retries", async () => {
    const fail = vi.fn().mockRejectedValueOnce(new Error("disk full")).mockResolvedValueOnce(undefined);
    const { svc } = setup({ update: handle({ downloadAndInstall: fail }) });
    await svc.autoCheck();
    await svc.install();
    expect(svc.phase).toBe("error");
    expect(svc.error).toContain("disk full");
    await svc.install();
    expect(svc.phase).toBe("ready");
    expect(fail).toHaveBeenCalledTimes(2);
  });

  it("restart flushes scripts and then relaunches", async () => {
    const order: string[] = [];
    const { svc, adapter } = setup({ flush: async () => void order.push("flush") });
    (adapter.relaunch as ReturnType<typeof vi.fn>).mockImplementation(async () => void order.push("relaunch"));
    await svc.autoCheck();
    await svc.install();
    await svc.restart();
    expect(order).toEqual(["flush", "relaunch"]);
  });

  it("does not relaunch when the flush fails", async () => {
    const { svc, adapter } = setup({ flush: async () => { throw new Error("write failed"); } });
    await svc.autoCheck();
    await svc.install();
    await svc.restart();
    expect(adapter.relaunch).not.toHaveBeenCalled();
    expect(svc.phase).toBe("error");
  });

  it("Skip remembers the version and closes; Later only closes", async () => {
    const a = setup();
    await a.svc.autoCheck();
    a.svc.later();
    expect(a.svc.promptOpen).toBe(false);
    expect(a.storage.map.has(KEY_SKIP)).toBe(false);
    a.svc.skip();
    expect(a.storage.map.get(KEY_SKIP)).toBe("0.2.0");
  });
});

describe("manual check", () => {
  it("reports up to date", async () => {
    const { svc } = setup({ update: null });
    const r = await svc.checkManual();
    expect(r).toEqual({ kind: "up-to-date", message: "NatiDB is up to date." });
  });

  it("reports an error", async () => {
    const { svc } = setup({ checkError: new Error("offline") });
    const r = await svc.checkManual();
    expect(r.kind).toBe("error");
    expect(r.message).toContain("offline");
  });

  it("opens the prompt even for a skipped version, ignoring the throttle", async () => {
    const { svc, adapter } = setup({ storage: { [KEY_SKIP]: "0.2.0", [KEY_LAST_CHECK]: "1000000000" } });
    const r = await svc.checkManual();
    expect(adapter.check).toHaveBeenCalledTimes(1);
    expect(r.kind).toBe("available");
    expect(r.message).toBe("NatiDB 0.2.0 is available.");
    expect(svc.promptOpen).toBe(true);
  });

  it("toggles automatic checks", () => {
    const { svc, storage } = setup();
    svc.setAuto(false);
    expect(svc.autoEnabled).toBe(false);
    expect(storage.map.get(KEY_AUTO)).toBe("off");
    svc.setAuto(true);
    expect(svc.autoEnabled).toBe(true);
  });
});
