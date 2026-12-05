<script lang="ts">
  /*
   * "Ask AI" panel docked over the top of a script's editor. It asks the backend for SQL (queries, or data changes
   * marked with a warning) for the script's bound connection and hands the finished text to `onInsert`. Nothing here ever runs a query.
   */
  import { Mic, Send, Sparkles, Square, X } from "lucide-svelte";
  import { onDestroy, onMount } from "svelte";
  import { AI_PROGRESS_EVENT, aiCancel, aiGenerate, aiKeyPresence, aiTranscribe } from "../api/ai";
  import type { AiKeyPresence, AiProgress, AiProvider, AiRejectedQuery, ConnectionConfig, TranscriptionProvider } from "../api/types";
  import { settings } from "../settings/settings.svelte";
  import { settingsScreen } from "../settings/screenState.svelte";
  import { sessions } from "../state/sessions.svelte";
  import { askAi } from "./askState.svelte";
  import { startRecording, type Recording } from "./recorder";

  interface Props {
    tabId: string;
    connection: ConnectionConfig | undefined;
    database: string | null;
    onInsert: (text: string) => void;
    onClose: () => void;
  }
  let { tabId, connection, database, onInsert, onClose }: Props = $props();

  const PROVIDER_NAMES: Record<AiProvider | TranscriptionProvider, string> = {
    anthropic: "Anthropic",
    openai: "OpenAI",
    xai: "xAI",
    compatible: "OpenAI-compatible",
    groq: "Groq",
  };

  let box: HTMLTextAreaElement | undefined;
  let prompt = $state("");
  let presence = $state<AiKeyPresence | null>(null);
  let lines = $state<string[]>([]);
  let running = $state(false);
  let error = $state<string | null>(null);
  let rejected = $state<AiRejectedQuery[]>([]);
  let notes = $state<string | null>(null);
  let voice = $state<"idle" | "recording" | "transcribing">("idle");
  let seconds = $state(0);
  let voiceError = $state<string | null>(null);

  let activeRequest: string | null = null;
  let stopRequested = false;
  let recording: Recording | null = null;
  let destroyed = false;
  let ticker: ReturnType<typeof setInterval> | undefined;

  const provider = $derived(settings.values.aiProvider);
  const transcription = $derived(settings.values.aiTranscription);
  // An OpenAI-compatible endpoint (Ollama, LM Studio) may run without a key.
  const keyMissing = $derived(presence !== null && provider !== "compatible" && !presence[provider]);
  const sampling = $derived(!!connection && settings.values.aiSampleConnections.includes(connection.id));
  const target = $derived(connection ? `${connection.name} ▸ ${database ?? "default database"}` : "");
  const busy = $derived(running || voice !== "idle");
  const canSend = $derived(!!connection && !keyMissing && prompt.trim() !== "" && !busy);

  async function loadPresence(): Promise<AiKeyPresence | null> {
    try {
      presence = await aiKeyPresence();
    } catch {
      /* unknown: the backend reports a missing key itself */
    }
    return presence;
  }

  onMount(() => void loadPresence());
  // A key added in Settings is picked up as soon as the screen closes.
  $effect(() => {
    if (!settingsScreen.isOpen) void loadPresence();
  });
  $effect(() => {
    void askAi.focusTick;
    box?.focus();
  });

  const message = (e: unknown) => (e as { message?: string })?.message ?? String(e);
  const requestId = () => globalThis.crypto?.randomUUID?.() ?? `ai-${Date.now()}-${Math.random().toString(36).slice(2)}`;

  /** Subscribes to the backend progress feed, keeping only this request's lines. */
  async function listenProgress(id: string): Promise<() => void> {
    try {
      const { listen } = await import("@tauri-apps/api/event");
      return await listen<AiProgress>(AI_PROGRESS_EVENT, (e) => {
        if (e.payload.requestId === id) lines = [...lines, e.payload.message];
      });
    } catch {
      return () => {};
    }
  }

  async function generate() {
    if (!canSend || !connection) return;
    const id = requestId();
    activeRequest = id;
    stopRequested = false;
    running = true;
    error = null;
    rejected = [];
    notes = null;
    lines = [];
    let unlisten = () => {};
    try {
      unlisten = await listenProgress(id);
      const session = sessions.sessionFor(connection.id) ?? (await sessions.ensureSession(connection.id));
      if (stopRequested) throw { code: "cancelled", message: "cancelled" };
      const result = await aiGenerate({
        requestId: id,
        sessionId: session.sessionId,
        database,
        prompt: prompt.trim(),
        config: { provider, model: settings.values.aiModel, baseUrl: provider === "compatible" ? settings.values.aiBaseUrl || null : null },
        allowSamples: sampling,
      });
      // A result that arrives after Stop or after the panel went away is dropped, never inserted.
      if (stopRequested) {
        error = "Stopped";
        return;
      }
      if (destroyed || activeRequest !== id) return;
      activeRequest = null;
      running = false;
      const inserted = result.text.trim() !== "";
      if (inserted) onInsert(result.text);
      else if (result.rejected.length === 0) error = "The assistant did not return any query.";
      rejected = result.rejected;
      notes = result.notes;
      if (inserted && result.rejected.length === 0) onClose();
    } catch (e) {
      error = (e as { code?: string })?.code === "cancelled" ? "Stopped" : message(e);
    } finally {
      unlisten();
      activeRequest = null;
      running = false;
    }
  }

  async function stop() {
    stopRequested = true;
    if (!activeRequest) return;
    try {
      await aiCancel(activeRequest);
    } catch (e) {
      error = message(e);
    }
  }

  function micMessage(e: unknown): string {
    const name = (e as { name?: string })?.name;
    if (name === "NotAllowedError" || name === "SecurityError") {
      return "Microphone access was denied. Allow NatiDB to use the microphone in your system settings.";
    }
    if (name === "NotFoundError") return "No microphone was found.";
    return `Could not start recording: ${message(e)}`;
  }

  async function startVoice() {
    voiceError = null;
    if (transcription === "off") return;
    const keys = presence ?? (await loadPresence());
    if (keys && !keys[transcription]) {
      voiceError = `Add your ${PROVIDER_NAMES[transcription]} API key in Settings > AI to use voice notes.`;
      return;
    }
    try {
      const rec = await startRecording({
        onLimit: () => {
          if (!destroyed) void finishVoice();
        },
      });
      // The panel closed while the permission prompt was open: release the mic right away.
      if (destroyed) {
        rec.cancel();
        return;
      }
      recording = rec;
    } catch (e) {
      if (!destroyed) voiceError = micMessage(e);
      return;
    }
    seconds = 0;
    voice = "recording";
    ticker = setInterval(() => seconds++, 1000);
  }

  /** Ends the recording and puts the transcript in the prompt for review; it never sends it. */
  async function finishVoice() {
    const current = recording;
    if (!current || voice !== "recording") return;
    recording = null;
    clearInterval(ticker);
    voice = "transcribing";
    try {
      const audio = await current.stop();
      if (!audio || !audio.audioBase64) throw { message: "No audio was captured." };
      const text = await aiTranscribe({ provider: transcription as TranscriptionProvider, audioBase64: audio.audioBase64, mime: audio.mime, language: null });
      prompt = prompt.trim() ? `${prompt.trim()} ${text}` : text;
      box?.focus();
    } catch (e) {
      voiceError = message(e);
    } finally {
      voice = "idle";
    }
  }

  function close() {
    if (activeRequest) void stop();
    onClose();
  }

  function onBoxKey(e: KeyboardEvent) {
    // The native menu binds Cmd+Enter to Run Statement; prevent the default so only Send runs here.
    if (e.key === "Enter" && (e.metaKey || e.ctrlKey)) {
      e.preventDefault();
      void generate();
    }
  }

  onDestroy(() => {
    destroyed = true;
    clearInterval(ticker);
    recording?.cancel();
    if (activeRequest) void aiCancel(activeRequest).catch(() => {});
  });

  const clock = $derived(`${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, "0")}`);
</script>

<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<section class="ask" aria-label="Ask AI" data-tab={tabId} onkeydown={(e) => e.key === "Escape" && (e.stopPropagation(), close())}>
  <header>
    <Sparkles size={14} />
    <strong>Ask AI</strong>
    {#if connection}<span class="target">{target}</span>{/if}
    <span class="spacer"></span>
    {#if connection}
      <span class="muted">Sample values: {sampling ? "on" : "off"}</span>
      <button class="link" onclick={() => settingsScreen.open("ai")}>Settings &gt; AI</button>
    {/if}
    <button class="icon" aria-label="Close" onclick={close}><X size={14} /></button>
  </header>

  {#if !connection}
    <p class="note">Ask AI needs a connection. Pick one in the toolbar to let it read your tables.</p>
  {/if}
  {#if keyMissing}
    <p class="note warn">
      <span>Add your {PROVIDER_NAMES[provider]} API key in Settings &gt; AI</span>
      <button class="link" onclick={() => settingsScreen.open("ai")}>Open Settings</button>
    </p>
  {/if}

  <textarea
    bind:this={box}
    bind:value={prompt}
    rows="3"
    placeholder="Describe the query you need…"
    onkeydown={onBoxKey}
  ></textarea>

  <div class="actions">
    {#if voice === "recording"}
      <span class="rec" aria-live="polite">Recording {clock}</span>
      <button class="btn" aria-label="Stop recording" onclick={() => void finishVoice()}><Square size={12} />Stop</button>
    {:else if voice === "transcribing"}
      <span class="muted">Transcribing…</span>
    {:else if transcription !== "off"}
      <button class="btn" aria-label="Record voice note" disabled={running} onclick={() => void startVoice()}><Mic size={13} /></button>
    {/if}
    <span class="spacer"></span>
    {#if running}
      <button class="btn stop" onclick={() => void stop()}>Stop</button>
    {/if}
    <button class="btn primary" disabled={!canSend} onclick={() => void generate()} title="Send (Cmd/Ctrl+Enter)"><Send size={12} />Send</button>
  </div>

  {#if voiceError}<p class="note warn">{voiceError}</p>{/if}
  {#if running || lines.length}
    <ul class="progress" aria-label="Progress">
      {#each lines as line, i (i)}<li>{line}</li>{/each}
      {#if running}<li class="muted">Working…</li>{/if}
    </ul>
  {/if}
  {#if error}<p class="note" class:warn={error !== "Stopped"} role="status">{error}</p>{/if}
  {#if rejected.length === 1}
    <p class="note warn">1 query was dropped because it is not allowed: {rejected[0].reason}</p>
  {:else if rejected.length > 1}
    <div class="note warn">
      <p>{rejected.length} queries were dropped because they are not allowed:</p>
      <ul>{#each rejected as r, i (i)}<li>{r.title}: {r.reason}</li>{/each}</ul>
    </div>
  {/if}
  {#if notes}<p class="note">{notes}</p>{/if}
</section>

<style>
  .ask {
    position: absolute;
    top: 8px;
    left: 8px;
    right: 8px;
    z-index: 5;
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 8px 10px;
    border: 1px solid var(--border-strong);
    border-radius: var(--radius);
    background: var(--bg-elevated);
    box-shadow: 0 6px 20px color-mix(in srgb, var(--fg) 18%, transparent);
    font-size: 12px;
    max-height: calc(100% - 16px);
    overflow: auto;
  }
  header,
  .actions {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .target {
    color: var(--fg-muted);
    font-family: var(--font-mono, monospace);
  }
  .spacer {
    flex: 1;
  }
  .muted {
    color: var(--fg-muted);
  }
  textarea {
    width: 100%;
    resize: vertical;
    padding: 6px 8px;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--bg);
    color: var(--fg);
    font: inherit;
  }
  .btn,
  .icon {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    height: 26px;
    padding: 0 10px;
    border: 1px solid var(--border);
    border-radius: var(--radius);
  }
  .icon {
    padding: 0 6px;
    border-color: transparent;
  }
  .btn:hover:not(:disabled),
  .icon:hover {
    background: color-mix(in srgb, var(--fg) 8%, transparent);
  }
  .btn:disabled {
    opacity: 0.5;
  }
  .btn.primary {
    background: var(--accent);
    border-color: var(--accent);
    color: var(--accent-fg);
    font-weight: 600;
  }
  .btn.stop {
    border-color: var(--danger);
    color: var(--danger);
  }
  .link {
    color: var(--accent);
    text-decoration: underline;
  }
  .rec {
    color: var(--danger);
    font-variant-numeric: tabular-nums;
  }
  .note {
    margin: 0;
    display: flex;
    gap: 8px;
    align-items: baseline;
    flex-wrap: wrap;
    color: var(--fg-muted);
  }
  .note.warn {
    color: var(--warning);
  }
  .progress,
  .note ul {
    margin: 0;
    padding-left: 16px;
    color: var(--fg-muted);
  }
</style>
