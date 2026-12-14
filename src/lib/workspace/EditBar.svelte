<script lang="ts">
  /*
   * Save flow of the table viewer (S11), headless since the results toolbar owns the buttons:
   * `save()` opens the confirmation dialog at once, asks the backend for the exact statements and
   * fills them in when they arrive; Confirm stays disabled until then and applies them. `loading` and `error` are bindable so the toolbar can show them.
   */
  import { toAppError } from "../api/invoke";

  interface Props {
    count: number;
    /** The statements that would run, values rendered for reading. */
    loadPreview: () => Promise<string[]>;
    /** Applies the changes; resolves to an error message, or null on success. */
    onConfirm: () => Promise<string | null>;
    /** True while the preview is being read. */
    loading?: boolean;
    /** Why the preview could not be built; null otherwise. */
    error?: string | null;
  }
  let { count, loadPreview, onConfirm, loading = $bindable(false), error = $bindable(null) }: Props = $props();

  let dialog = $state<{ statements: string[] | null; error: string | null; applying: boolean } | null>(null);

  /** Opens the confirmation dialog; also bound to Cmd/Ctrl+S in the grid. */
  export async function save(): Promise<void> {
    if (count === 0 || loading || dialog) return;
    loading = true;
    error = null;
    dialog = { statements: null, error: null, applying: false };
    const shown = dialog; // the reactive proxy, so late results can tell whether this dialog is still open
    try {
      const statements = await loadPreview();
      if (dialog === shown) shown.statements = statements;
    } catch (e) {
      if (dialog === shown) shown.error = e instanceof Error ? e.message : toAppError(e).message;
    } finally {
      loading = false;
    }
  }

  async function confirm() {
    if (!dialog || dialog.applying || !dialog.statements) return;
    dialog.applying = true;
    dialog.error = null;
    const failure = await onConfirm();
    if (failure === null) dialog = null;
    else if (dialog) {
      dialog.error = failure;
      dialog.applying = false;
    }
  }

  function cancel() {
    if (dialog?.applying) return;
    dialog = null;
  }
</script>

{#if dialog}
  <div class="scrim" role="presentation">
    <div
      class="dialog"
      role="dialog"
      aria-modal="true"
      aria-labelledby="editbar-title"
      tabindex="-1"
      onkeydown={(e) => (e.key === "Escape" ? cancel() : undefined)}
    >
      <h2 id="editbar-title">
        {#if dialog.statements}Review {dialog.statements.length} statement{dialog.statements.length === 1 ? "" : "s"}{:else}Review changes{/if}
      </h2>
      <p class="note">They run in one transaction; if one fails, nothing is saved. Values are shown for review, execution uses bound parameters.</p>
      {#if dialog.statements}
        <ol class="sql">
          {#each dialog.statements as s, i (i)}<li><code>{s}</code></li>{/each}
        </ol>
      {:else if !dialog.error}
        <p class="loading" role="status">Loading SQL preview…</p>
      {/if}
      {#if dialog.error}<p class="err" role="alert">{dialog.error}</p>{/if}
      <div class="actions">
        <button type="button" class="btn" onclick={cancel} disabled={dialog.applying}>Cancel</button>
        <button type="button" class="btn primary" onclick={confirm} disabled={dialog.applying || !dialog.statements}>
          {dialog.applying ? "Saving…" : "Confirm"}
        </button>
      </div>
    </div>
  </div>
{/if}

<style>
  .err {
    color: var(--danger);
    font-size: 12px;
  }
  .btn {
    padding: 3px 14px;
    border: 1px solid var(--border);
    border-radius: var(--radius);
  }
  .btn:hover:not(:disabled) {
    background: color-mix(in srgb, var(--fg) 8%, transparent);
  }
  .btn:disabled {
    opacity: 0.5;
  }
  .btn.primary {
    background: var(--accent);
    border-color: var(--accent);
    color: var(--accent-fg);
  }
  .btn.primary:hover:not(:disabled) {
    background: var(--accent);
    filter: brightness(1.08);
  }
  .scrim {
    position: fixed;
    inset: 0;
    z-index: 50;
    display: grid;
    place-items: center;
    background: color-mix(in srgb, var(--bg) 55%, transparent);
  }
  .dialog {
    display: flex;
    flex-direction: column;
    gap: 8px;
    width: min(720px, 90vw);
    max-height: 80vh;
    padding: 16px;
    border: 1px solid var(--border);
    border-radius: 8px;
    background: var(--bg-elevated);
    box-shadow: var(--shadow);
  }
  h2 {
    margin: 0;
    font-size: 14px;
  }
  .loading {
    margin: 0;
    padding: 8px;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--bg-sunken);
    color: var(--fg-muted);
    font-size: 12px;
  }
  .note {
    margin: 0;
    color: var(--fg-muted);
    font-size: 12px;
  }
  .sql {
    margin: 0;
    padding: 8px 8px 8px 28px;
    overflow: auto;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--bg-sunken);
    font-family: var(--font-mono);
    font-size: 12px;
  }
  .sql li {
    margin: 2px 0;
    white-space: pre-wrap;
    word-break: break-all;
  }
  .actions {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
  }
</style>
