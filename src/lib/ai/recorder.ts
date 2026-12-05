/* Microphone capture for voice notes: MediaRecorder with a hard time limit and guaranteed mic release. */

/** A voice note longer than this is cut and transcribed as it is. */
export const MAX_RECORDING_MS = 120_000;

export interface RecordedAudio {
  audioBase64: string;
  /** MIME type without codec parameters, as the transcription API expects. */
  mime: string;
}

export interface Recording {
  /** Ends the recording; resolves the audio, or null when it was cancelled. */
  stop(): Promise<RecordedAudio | null>;
  /** Drops the audio and releases the microphone. */
  cancel(): void;
}

/** webm where the engine can record it, else mp4 (WebKit). */
export function pickMime(): string {
  const recorder = (globalThis as { MediaRecorder?: { isTypeSupported?: (m: string) => boolean } }).MediaRecorder;
  return recorder?.isTypeSupported?.("audio/webm") ? "audio/webm" : "audio/mp4";
}

function toBase64(blob: Blob): Promise<string> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(String(reader.result).split(",")[1] ?? "");
    reader.onerror = () => reject(reader.error);
    reader.readAsDataURL(blob);
  });
}

export async function startRecording(opts: { maxMs?: number; onLimit?: () => void } = {}): Promise<Recording> {
  const stream = await navigator.mediaDevices.getUserMedia({ audio: true });
  const requested = pickMime();
  const release = () => stream.getTracks().forEach((t) => t.stop());
  let recorder: MediaRecorder;
  try {
    recorder = new MediaRecorder(stream, { mimeType: requested });
  } catch (e) {
    release();
    throw e;
  }
  const chunks: Blob[] = [];
  let cancelled = false;
  let stopped = false;
  let finish: (v: RecordedAudio | null) => void = () => {};
  const done = new Promise<RecordedAudio | null>((resolve) => (finish = resolve));

  const halt = () => {
    if (stopped) return;
    stopped = true;
    clearTimeout(timer);
    recorder.stop();
  };

  recorder.ondataavailable = (e) => {
    if (e.data.size > 0) chunks.push(e.data);
  };
  recorder.onstop = () => {
    release();
    if (cancelled) return finish(null);
    const type = recorder.mimeType || requested;
    const blob = new Blob(chunks, { type });
    toBase64(blob).then(
      (audioBase64) => finish({ audioBase64, mime: type.split(";")[0] }),
      () => finish({ audioBase64: "", mime: type.split(";")[0] }),
    );
  };

  const timer = setTimeout(() => {
    halt();
    opts.onLimit?.();
  }, opts.maxMs ?? MAX_RECORDING_MS);
  try {
    recorder.start();
  } catch (e) {
    clearTimeout(timer);
    release();
    throw e;
  }

  return {
    stop: () => {
      halt();
      return done;
    },
    cancel: () => {
      cancelled = true;
      halt();
      release();
    },
  };
}
