import { afterEach, describe, expect, it, vi } from "vitest";
import { startRecording, pickMime } from "./recorder";

const stopTrack = vi.fn();
class FakeRecorder {
  static types = ["audio/mp4"];
  static isTypeSupported = (m: string) => FakeRecorder.types.includes(m);
  mimeType: string;
  ondataavailable: ((e: { data: Blob }) => void) | null = null;
  onstop: (() => void) | null = null;
  constructor(public stream: unknown, opts?: { mimeType?: string }) {
    this.mimeType = opts?.mimeType ?? "";
  }
  start() {}
  stop() {
    this.ondataavailable?.({ data: new Blob(["x"], { type: this.mimeType }) });
    this.onstop?.();
  }
}
function stub() {
  vi.stubGlobal("MediaRecorder", FakeRecorder);
  Object.defineProperty(navigator, "mediaDevices", {
    value: { getUserMedia: vi.fn(async () => ({ getTracks: () => [{ stop: stopTrack }] })) },
    configurable: true,
  });
}
afterEach(() => {
  vi.unstubAllGlobals();
  stopTrack.mockClear();
  FakeRecorder.types = ["audio/mp4"];
});

describe("recorder", () => {
  it("prefers webm and falls back to mp4", () => {
    stub();
    expect(pickMime()).toBe("audio/mp4");
    FakeRecorder.types = ["audio/webm", "audio/mp4"];
    expect(pickMime()).toBe("audio/webm");
  });

  it("stop resolves the audio with a codec-free mime and releases the tracks", async () => {
    stub();
    const rec = await startRecording();
    const out = await rec.stop();
    expect(out!.mime).toBe("audio/mp4");
    expect(out!.audioBase64).toBe(btoa("x"));
    expect(stopTrack).toHaveBeenCalled();
  });

  it("stops by itself at the maximum length", async () => {
    stub();
    const onLimit = vi.fn();
    const rec = await startRecording({ maxMs: 20, onLimit });
    await vi.waitFor(() => expect(onLimit).toHaveBeenCalled());
    expect(stopTrack).toHaveBeenCalled();
    expect((await rec.stop())!.audioBase64).toBe(btoa("x"));
  });

  it("releases the mic when the recorder cannot be created or started", async () => {
    stub();
    class Broken extends FakeRecorder {
      constructor() {
        super({});
        throw new Error("unsupported");
      }
    }
    vi.stubGlobal("MediaRecorder", Broken);
    await expect(startRecording()).rejects.toThrow("unsupported");
    expect(stopTrack).toHaveBeenCalled();
    stopTrack.mockClear();
    class NoStart extends FakeRecorder {
      start() {
        throw new Error("cannot start");
      }
    }
    vi.stubGlobal("MediaRecorder", NoStart);
    await expect(startRecording()).rejects.toThrow("cannot start");
    expect(stopTrack).toHaveBeenCalled();
  });

  it("cancel releases the tracks and never resolves audio", async () => {
    stub();
    const rec = await startRecording();
    rec.cancel();
    expect(stopTrack).toHaveBeenCalled();
  });
});
