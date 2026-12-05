/* Update flow: check GitHub Releases through the Tauri updater, ask the user, then download, install and restart.
 * Plugin calls sit behind UpdaterAdapter so the logic is testable without Tauri. */

export const KEY_AUTO = "natidb.update.auto";
export const KEY_LAST_CHECK = "natidb.update.lastCheck";
export const KEY_SKIP = "natidb.update.skip";
export const CHECK_INTERVAL_MS = 6 * 60 * 60 * 1000;
export const STARTUP_DELAY_MS = 10_000;

export type DownloadEvent =
  | { event: "Started"; data: { contentLength?: number } }
  | { event: "Progress"; data: { chunkLength: number } }
  | { event: "Finished" };

export interface UpdateHandle {
  version: string;
  currentVersion: string;
  body?: string;
  downloadAndInstall(onEvent: (e: DownloadEvent) => void): Promise<void>;
}

export interface UpdaterAdapter {
  check(): Promise<UpdateHandle | null>;
  relaunch(): Promise<void>;
}

export interface KeyValueStore {
  getItem(key: string): string | null;
  setItem(key: string, value: string): void;
}

export type Phase = "idle" | "checking" | "available" | "downloading" | "ready" | "error";

export interface CheckResult {
  kind: "up-to-date" | "available" | "error";
  message: string;
}

const errText = (e: unknown) => (e instanceof Error ? e.message : String(e));

export class UpdateService {
  phase = $state<Phase>("idle");
  promptOpen = $state(false);
  info = $state<{ version: string; currentVersion: string; notes: string } | null>(null);
  downloaded = $state(0);
  total = $state<number | null>(null);
  error = $state<string | null>(null);
  autoEnabled = $state(true);

  #handle: UpdateHandle | null = null;
  #busy = false;

  constructor(
    private adapter: UpdaterAdapter,
    private store: KeyValueStore,
    private now: () => number,
    /** Writes unsaved scripts to disk before the app restarts. */
    private flush: () => Promise<void>,
  ) {
    this.autoEnabled = this.#read(KEY_AUTO) !== "off";
  }

  /** Download progress in percent, or null while the total size is unknown. */
  get percent(): number | null {
    if (!this.total) return null;
    return Math.min(100, Math.round((this.downloaded / this.total) * 100));
  }

  #read(key: string): string | null {
    try {
      return this.store.getItem(key);
    } catch {
      return null;
    }
  }

  #write(key: string, value: string): void {
    try {
      this.store.setItem(key, value);
    } catch {
      /* storage unavailable: the setting just does not persist */
    }
  }

  setAuto(on: boolean): void {
    this.autoEnabled = on;
    this.#write(KEY_AUTO, on ? "on" : "off");
  }

  /** Runs the background check when it is enabled and not throttled. Returns whether it hit the network. */
  async autoCheck(): Promise<boolean> {
    if (!this.autoEnabled || this.#busy || this.phase !== "idle") return false;
    const last = Number(this.#read(KEY_LAST_CHECK) ?? 0);
    if (last && this.now() - last < CHECK_INTERVAL_MS) return false;
    this.#write(KEY_LAST_CHECK, String(this.now()));
    this.#busy = true;
    try {
      const handle = await this.adapter.check();
      if (handle && handle.version !== this.#read(KEY_SKIP)) this.#offer(handle);
    } catch (e) {
      console.warn("Update check failed:", errText(e));
    } finally {
      this.#busy = false;
    }
    return true;
  }

  /** Starts the automatic check after the startup delay; returns a cancel function. */
  scheduleStartupCheck(delay = STARTUP_DELAY_MS): () => void {
    const id = setTimeout(() => void this.autoCheck(), delay);
    return () => clearTimeout(id);
  }

  /** User-triggered check: ignores the throttle and the skipped version, always returns a result to show. */
  async checkManual(): Promise<CheckResult> {
    if (this.phase === "downloading" || this.#busy) return { kind: "available", message: "An update is already in progress." };
    if (this.phase === "available" || this.phase === "ready") {
      this.promptOpen = true;
      return { kind: "available", message: `NatiDB ${this.info?.version} is available.` };
    }
    this.#busy = true;
    this.#write(KEY_LAST_CHECK, String(this.now()));
    try {
      const handle = await this.adapter.check();
      if (!handle) return { kind: "up-to-date", message: "NatiDB is up to date." };
      this.#offer(handle);
      return { kind: "available", message: `NatiDB ${handle.version} is available.` };
    } catch (e) {
      return { kind: "error", message: `Could not check for updates: ${errText(e)}` };
    } finally {
      this.#busy = false;
    }
  }

  #offer(handle: UpdateHandle): void {
    this.#handle = handle;
    this.info = { version: handle.version, currentVersion: handle.currentVersion, notes: handle.body ?? "" };
    this.error = null;
    this.phase = "available";
    this.promptOpen = true;
  }

  /** Downloads and installs the offered update. A second call while one runs is ignored. */
  async install(): Promise<void> {
    if (!this.#handle || this.phase === "downloading" || this.phase === "ready") return;
    this.phase = "downloading";
    this.error = null;
    this.downloaded = 0;
    this.total = null;
    try {
      await this.#handle.downloadAndInstall((e) => {
        if (e.event === "Started") this.total = e.data.contentLength ?? null;
        else if (e.event === "Progress") this.downloaded += e.data.chunkLength;
      });
      this.phase = "ready";
    } catch (e) {
      this.error = errText(e);
      this.phase = "error";
    }
  }

  /** Saves scripts first so nothing is lost, then relaunches into the new version. */
  async restart(): Promise<void> {
    if (this.phase !== "ready") return;
    try {
      await this.flush();
      await this.adapter.relaunch();
    } catch (e) {
      this.error = `Could not restart: ${errText(e)}`;
      this.phase = "error";
    }
  }

  /** Hides the prompt; the offer stays so a manual check can bring it back. */
  later(): void {
    this.promptOpen = false;
  }

  skip(): void {
    if (this.info) this.#write(KEY_SKIP, this.info.version);
    this.promptOpen = false;
    this.phase = "idle";
    this.#handle = null;
  }
}
