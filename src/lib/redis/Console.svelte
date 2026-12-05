<script lang="ts">
  /* Command console: redis-cli style input with history (up/down) and rendered replies. */
  import { tick } from "svelte";
  import Terminal from "lucide-svelte/icons/terminal";
  import { formatReply, isErrorReply } from "./format";

  let { onRun, disabled = false }: { onRun: (line: string) => Promise<unknown>; disabled?: boolean } = $props();

  type Entry = { id: number; line: string; text: string; failed: boolean };

  let entries = $state<Entry[]>([]);
  let draft = $state("");
  let running = $state(false);
  let output = $state<HTMLDivElement>();
  let input = $state<HTMLInputElement>();
  let nextId = 0;
  // History is newest-last; cursor === history.length means "the draft".
  let history: string[] = [];
  let cursor = 0;
  let stashed = "";

  async function submit() {
    const line = draft.trim();
    if (!line || running || disabled) return;
    if (history[history.length - 1] !== line) history.push(line);
    cursor = history.length;
    draft = "";
    running = true;
    let text: string;
    let failed = false;
    try {
      const reply = await onRun(line);
      text = formatReply(reply);
      failed = isErrorReply(reply);
    } catch (e) {
      const err = e as { code?: string; message?: string };
      const message = err?.message ?? String(e);
      // A read-only connection refuses writes before they reach the server.
      text = err?.code === "read_only" ? `(read-only connection) ${message}` : `(error) ${message}`;
      failed = true;
    }
    entries.push({ id: nextId++, line, text, failed });
    running = false;
    await tick();
    if (output) output.scrollTop = output.scrollHeight;
    input?.focus();
  }

  function onKeydown(e: KeyboardEvent) {
    if (e.key === "Enter") {
      e.preventDefault();
      void submit();
    } else if (e.key === "ArrowUp" && history.length > 0) {
      e.preventDefault();
      if (cursor === history.length) stashed = draft;
      cursor = Math.max(0, cursor - 1);
      draft = history[cursor];
    } else if (e.key === "ArrowDown" && cursor < history.length) {
      e.preventDefault();
      cursor += 1;
      draft = cursor === history.length ? stashed : history[cursor];
    }
  }
</script>

<section class="console" aria-label="Command console">
  <header>
    <Terminal size={14} />
    <span>Console</span>
    {#if entries.length > 0}
      <button class="clear" onclick={() => (entries = [])}>Clear</button>
    {/if}
  </header>
  <div class="output mono" bind:this={output} aria-live="polite">
    {#each entries as e (e.id)}
      <div class="entry">
        <div class="line"><span class="prompt">&gt;</span> {e.line}</div>
        <pre class="reply" class:failed={e.failed}>{e.text}</pre>
      </div>
    {/each}
  </div>
  <div class="prompt-row">
    <span class="prompt mono" aria-hidden="true">&gt;</span>
    <input
      autocorrect="off"
      class="mono"
      bind:this={input}
      bind:value={draft}
      onkeydown={onKeydown}
      placeholder={'SET key "value"'}
      aria-label="Redis command"
      spellcheck="false"
      autocomplete="off"
      autocapitalize="off"
      disabled={disabled}
    />
  </div>
</section>

<style>
  .console {
    display: flex;
    flex-direction: column;
    height: 100%;
    min-height: 0;
    background: var(--bg-sunken);
  }
  header {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 6px 14px;
    border-bottom: 1px solid var(--border);
    color: var(--fg-muted);
    font-size: 12px;
    font-weight: 600;
  }
  .clear {
    margin-left: auto;
    padding: 1px 8px;
    border-radius: 4px;
    font-weight: 500;
    color: var(--fg-muted);
    cursor: pointer;
  }
  .clear:hover {
    background: var(--selection);
    color: var(--fg);
  }
  .output {
    flex: 1;
    min-height: 0;
    overflow: auto;
    padding: 8px 14px;
    font-size: 12.5px;
    user-select: text;
    -webkit-user-select: text;
  }
  .entry {
    margin-bottom: 8px;
  }
  .line {
    color: var(--fg);
    font-weight: 500;
    overflow-wrap: anywhere;
  }
  .prompt {
    color: var(--accent);
  }
  .reply {
    margin: 2px 0 0;
    padding-left: 14px;
    color: var(--fg-muted);
    font: inherit;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }
  .reply.failed {
    color: var(--danger);
  }
  .prompt-row {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 8px 14px;
    border-top: 1px solid var(--border);
    background: var(--bg-elevated);
  }
  input {
    flex: 1;
    min-width: 0;
    border: 0;
    outline: none;
    background: transparent;
    font-size: 13px;
  }
  input::placeholder {
    color: var(--fg-muted);
    opacity: 0.7;
  }
  .prompt-row:focus-within {
    box-shadow: inset 0 1px 0 var(--accent);
  }
</style>
