<script lang="ts">
  /*
   * Record (form) view of one row, like DBeaver's: a vertical list of fields instead of the grid.
   * It reads the current row straight from the source (nothing is copied) and, when the grid is
   * editable, commits through the same PendingEdits.setCell the grid uses, so a change made here
   * shows up in the grid and is saved from the same edit bar.
   */
  import { ChevronLeft, ChevronRight } from "lucide-svelte";
  import type { Cell, Engine } from "../api/types";
  import { settings } from "../settings/settings.svelte";
  import type { PendingEdits } from "../workspace/edits";
  import type { GridSource } from "./gridSource";
  import { cellText, displayValue, editBlockReason } from "./virtual";

  interface Props {
    source: GridSource;
    /** Index (in the loaded rows) of the row being shown. */
    row?: number;
    editing?: { pending: PendingEdits; onSave: () => void } | null;
    engine?: Engine;
    /** Called with the reason when a field cannot be edited and the user tries. */
    onBlocked?: (reason: string) => void;
  }
  let { source, row = $bindable(0), editing = null, engine, onBlocked }: Props = $props();

  const LONG_TEXT = 80;
  let tick = $state(0);
  const pend = $derived(editing?.pending ?? null);

  $effect(() => {
    if (!pend) return;
    return pend.subscribe(() => tick++);
  });

  // Keep the row inside what is loaded, and pull the next page when the user nears its end.
  $effect(() => {
    void source.version;
    if (source.count > 0 && row > source.count - 1) row = source.count - 1;
    if (row < 0) row = 0;
    if (!source.done && !source.loading && row >= source.count - 2) void source.loadMore();
  });

  const current = $derived.by(() => {
    void source.version;
    return source.rows[row];
  });
  const deleted = $derived((void tick, !!pend?.isDeleted(row)));
  const atEnd = $derived(row >= source.count - 1 && source.done);

  // Focus the form when it opens (the toggle button had it), so the arrow keys work right away.
  const focusOnOpen = (node: HTMLElement) => node.focus({ preventScroll: true });

  function go(delta: number) {
    const next = row + delta;
    if (next < 0 || next >= source.count) return;
    row = next;
  }

  const inField = (t: EventTarget | null) => {
    const tag = (t as HTMLElement | null)?.tagName;
    return tag === "INPUT" || tag === "TEXTAREA";
  };

  function key(e: KeyboardEvent) {
    const mod = e.metaKey || e.ctrlKey;
    if (inField(e.target)) {
      if (mod && e.key.toLowerCase() === "s" && editing) {
        e.preventDefault();
        // The change event of the focused field fires on blur: commit it first.
        (e.target as HTMLElement).blur();
        editing.onSave();
      }
      return;
    }
    // Right/down: next record; left/up: previous one (fields keep their own arrows while focused).
    if (e.key === "ArrowDown" || e.key === "ArrowRight" || e.key === "PageDown") {
      e.preventDefault();
      go(1);
    } else if (e.key === "ArrowUp" || e.key === "ArrowLeft" || e.key === "PageUp") {
      e.preventDefault();
      go(-1);
    } else if (mod && e.key.toLowerCase() === "s" && editing) {
      e.preventDefault();
      editing.onSave();
    }
  }

  const original = (c: number): Cell => current?.[c] ?? null;
  const shown = (c: number): Cell => (void tick, pend && current ? pend.valueAt(row, c, original(c)) : original(c));
  const blockedReason = (c: number) => editBlockReason(source.columns[c], original(c), source.truncated, engine);
  const editable = (c: number) => !!pend && pend.canEdit(c) && !!current && !deleted && !blockedReason(c);
  const changed = (c: number) => (void tick, !!pend?.isChanged(row, c));
  const useArea = (c: number) => {
    const v = original(c);
    return typeof v === "string" && (v.includes("\n") || v.length > LONG_TEXT);
  };

  function text(c: number): string {
    const v = shown(c);
    return editable(c) ? cellText(v) : displayValue(v, source.columns[c]?.typeName ?? "", settings.values.dateFormat);
  }

  function commit(c: number, value: Cell) {
    if (pend && current) pend.setCell(row, c, value, current);
  }

  function toggleNull(c: number) {
    commit(c, shown(c) === null ? "" : null);
  }

  function blocked(c: number) {
    const reason = blockedReason(c);
    if (reason) onBlocked?.(reason);
  }
</script>

<!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
<div class="record" role="form" aria-label="Record view" tabindex="0" onkeydown={key} use:focusOnOpen>
  <div class="nav">
    <button type="button" class="step" aria-label="Previous row" disabled={row <= 0} onclick={() => go(-1)}>
      <ChevronLeft size={15} />
    </button>
    <span class="position" role="status">{source.count === 0 ? "No rows" : `Row ${row + 1} of ${source.count}${source.done ? "" : "+"}`}</span>
    <button type="button" class="step" aria-label="Next row" disabled={atEnd} onclick={() => go(1)}>
      <ChevronRight size={15} />
    </button>
    {#if deleted}<span class="flag">Marked for deletion</span>{/if}
  </div>

  {#if !current}
    <p class="empty">No rows to show.</p>
  {:else}
    <div class="fields" class:deleted>
      {#each source.columns as col, c (c)}
        {@const v = shown(c)}
        {@const ro = !editable(c)}
        <div class="field" class:changed={changed(c)} class:null={v === null}>
          <label class="label" for="rv-{c}">
            <span class="name">{col.name}</span>
            <span class="type">{col.typeName}</span>
          </label>
          <div class="control">
            {#if useArea(c)}
              <textarea
                id="rv-{c}"
                data-field={col.name}
                autocorrect="off"
                autocapitalize="off"
                spellcheck="false"
                rows="4"
                readonly={ro}
                placeholder={v === null && settings.values.showNull ? "NULL" : ""}
                value={v === null ? "" : text(c)}
                onchange={(e) => commit(c, e.currentTarget.value)}
                ondblclick={() => ro && !deleted && blocked(c)}
              ></textarea>
            {:else}
              <input
                id="rv-{c}"
                data-field={col.name}
                type="text"
                autocorrect="off"
                autocapitalize="off"
                autocomplete="off"
                spellcheck="false"
                readonly={ro}
                title={ro && pend ? (blockedReason(c) ?? undefined) : undefined}
                placeholder={v === null && (settings.values.showNull || !ro) ? "NULL" : ""}
                value={v === null ? "" : text(c)}
                onchange={(e) => commit(c, e.currentTarget.value)}
                ondblclick={() => ro && !deleted && blocked(c)}
              />
            {/if}
            {#if !ro}
              <button
                type="button"
                class="nullbtn"
                class:on={v === null}
                aria-label="Set {col.name} to NULL"
                aria-pressed={v === null}
                title="Set NULL"
                onclick={() => toggleNull(c)}>NULL</button
              >
            {/if}
          </div>
        </div>
      {/each}
    </div>
  {/if}
</div>

<style>
  .record {
    height: 100%;
    overflow: auto;
    background: var(--bg);
    outline: none;
  }
  .record:focus-visible {
    box-shadow: inset var(--focus-ring);
  }
  .nav {
    position: sticky;
    top: 0;
    z-index: 1;
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 4px 10px;
    border-bottom: 1px solid var(--border);
    background: var(--grid-header);
    font-family: var(--font-ui);
    font-size: var(--fs-sm);
    color: var(--fg);
  }
  .position {
    min-width: 96px;
    text-align: center;
    font-variant-numeric: tabular-nums;
  }
  .step {
    display: inline-grid;
    place-items: center;
    width: 24px;
    height: 24px;
    border-radius: var(--radius-sm);
    color: var(--fg-muted);
  }
  .step:hover:not(:disabled) {
    background: var(--bg-hover);
    color: var(--fg);
  }
  .step:disabled {
    opacity: 0.45;
  }
  .flag {
    color: var(--danger);
    font-weight: 600;
  }
  .empty {
    margin: 0;
    padding: 16px;
    color: var(--fg-muted);
    font-family: var(--font-ui);
  }
  .fields {
    display: grid;
    grid-template-columns: minmax(120px, max-content) minmax(0, 1fr);
    max-width: 960px;
    padding: 8px 10px 16px;
  }
  .field {
    display: contents;
  }
  .label {
    display: flex;
    flex-direction: column;
    justify-content: center;
    gap: 1px;
    padding: 4px 14px 4px 0;
    font-family: var(--font-ui);
    overflow: hidden;
  }
  .name {
    font-weight: 600;
    color: var(--fg);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .type {
    font-size: 11px;
    color: var(--fg-muted);
  }
  .control {
    position: relative;
    display: flex;
    align-items: stretch;
    padding: 3px 0;
  }
  input,
  textarea {
    flex: 1;
    min-width: 0;
    padding: 4px 48px 4px 8px;
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    background: var(--bg-sunken);
    color: var(--fg);
    font-family: var(--font-mono);
    font-size: var(--fs-grid, 13px);
    resize: vertical;
  }
  input:focus-visible,
  textarea:focus-visible {
    border-color: var(--accent);
    outline: none;
  }
  input::placeholder,
  textarea::placeholder {
    color: var(--fg-muted);
    font-style: italic;
  }
  input:read-only,
  textarea:read-only {
    background: transparent;
  }
  .field.changed input,
  .field.changed textarea {
    background: color-mix(in srgb, var(--warning) 22%, transparent);
  }
  .fields.deleted input,
  .fields.deleted textarea {
    text-decoration: line-through;
    color: var(--fg-muted);
  }
  .nullbtn {
    position: absolute;
    top: 6px;
    right: 4px;
    bottom: 6px;
    padding: 0 6px;
    border: 1px solid var(--border);
    border-radius: 4px;
    background: var(--bg-sunken);
    color: var(--fg-muted);
    font-family: var(--font-ui);
    font-size: 10px;
    line-height: 1;
  }
  .nullbtn.on {
    background: var(--accent);
    border-color: var(--accent);
    color: var(--accent-fg);
  }
</style>
