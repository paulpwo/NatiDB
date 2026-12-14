<script lang="ts" module>
  export interface StatusNote {
    text: string;
    title?: string;
    warn?: boolean;
  }
</script>

<script lang="ts">
  /*
   * Bottom toolbar of a result view (S13), shared by the table viewer and the SQL results pane:
   * refresh with auto-refresh, save/cancel of pending edits, row actions, page navigation, export,
   * fetch size and row count, with the DBeaver-style status line underneath. It only renders state
   * and reports clicks; the owner of the rows decides what each action does.
   */
  import {
    Calculator,
    ChevronDown,
    ChevronLeft,
    ChevronRight,
    ChevronsDown,
    ChevronsLeft,
    ChevronsRight,
    Copy,
    Pencil,
    Plus,
    RefreshCw,
    Rows3,
    Save,
    Trash2,
    Undo2,
  } from "lucide-svelte";
  import DropdownMenu from "../ui/DropdownMenu.svelte";
  import IconButton from "../ui/IconButton.svelte";
  import ExportButtons from "./ExportButtons.svelte";
  import type { ExportableSource } from "./gridSource";
  import {
    AUTO_REFRESH_OPTIONS,
    normalizeFetchSize,
    saveStates,
    type NavKind,
    type NavStates,
    type RowActionStates,
  } from "./toolbarLogic";

  interface Props {
    kind: "table" | "sql";
    source: ExportableSource | null;
    refreshing?: boolean;
    onRefresh: () => void;
    /** Seconds; 0 is Off. */
    autoRefresh: number;
    /** Why auto-refresh cannot be used for what is shown; null when it can. */
    autoRefreshBlocked?: string | null;
    onAutoRefresh: (seconds: number) => void;
    pendingCount?: number;
    saving?: boolean;
    /** Preview or save problem shown next to the pending-changes counter. */
    saveError?: string | null;
    onSave?: () => void;
    onCancelChanges?: () => void;
    rowActions: RowActionStates;
    onEdit: () => void;
    onAdd: () => void;
    onDuplicate: () => void;
    onDelete: () => void;
    nav: NavStates;
    onNav: (action: NavKind | "fetchAll") => void;
    fetchSize: number;
    onFetchSize: (n: number) => void;
    badge: { text: string; canCalculate: boolean };
    counting?: boolean;
    onCalculate: () => void;
    statusLine: string;
    notes?: StatusNote[];
    /** Record (form) view instead of the grid; the owner binds it to its ResultGrid. */
    recordMode?: boolean;
  }
  let {
    kind,
    source,
    refreshing = false,
    onRefresh,
    autoRefresh,
    autoRefreshBlocked = null,
    onAutoRefresh,
    pendingCount = 0,
    saving = false,
    saveError = null,
    onSave,
    onCancelChanges,
    rowActions,
    onEdit,
    onAdd,
    onDuplicate,
    onDelete,
    nav,
    onNav,
    fetchSize,
    onFetchSize,
    badge,
    counting = false,
    onCalculate,
    statusLine,
    notes = [],
    recordMode = $bindable(false),
  }: Props = $props();

  const save = $derived(saveStates({ pendingCount, saving }));
  let draft = $state<string | null>(null);

  function commitFetchSize() {
    const n = normalizeFetchSize(draft ?? "");
    draft = null;
    if (n !== null && n !== fetchSize) onFetchSize(n);
  }

  const autoItems = $derived(
    AUTO_REFRESH_OPTIONS.map((o) => ({
      value: String(o.seconds),
      label: o.label,
      checked: o.seconds === autoRefresh,
      disabled: o.seconds > 0 && !!autoRefreshBlocked,
    })),
  );
</script>

<div class="toolbar" role="toolbar" aria-label="Results toolbar">
  <div class="group">
    <IconButton
      label="Record view"
      size="sm"
      placement="top"
      active={recordMode}
      aria-pressed={recordMode}
      onclick={() => (recordMode = !recordMode)}
    >
      <Rows3 size={15} />
    </IconButton>
    <IconButton label="Refresh" size="sm" placement="top" onclick={onRefresh} disabled={refreshing}>
      <span class:spin={refreshing}><RefreshCw size={15} /></span>
    </IconButton>
    <DropdownMenu
      label="Auto-refresh"
      items={autoItems}
      onselect={(v) => onAutoRefresh(Number(v))}
      disabledReason={autoRefreshBlocked ?? undefined}
    >
      <ChevronDown size={13} />{#if autoRefresh > 0}<span class="auto">{autoRefresh} s</span>{/if}
    </DropdownMenu>
  </div>

  {#if kind === "table"}
    <span class="sep" aria-hidden="true"></span>
    <div class="group">
      <IconButton
        label="Save"
        size="sm"
        variant={pendingCount > 0 && !save.save.disabled ? "primary" : "default"}
        placement="top"
        disabled={save.save.disabled}
        disabledReason={save.save.reason}
        onclick={() => onSave?.()}
      >
        <Save size={15} />
      </IconButton>
      <IconButton
        label="Cancel changes"
        size="sm"
        placement="top"
        disabled={save.cancel.disabled}
        disabledReason={save.cancel.reason}
        onclick={() => onCancelChanges?.()}
      >
        <Undo2 size={15} />
      </IconButton>
      {#if pendingCount > 0}
        <span class="pending">{pendingCount} pending change{pendingCount === 1 ? "" : "s"}</span>
      {/if}
      {#if saveError}<span class="err" role="alert">{saveError}</span>{/if}
    </div>
  {/if}

  <span class="sep" aria-hidden="true"></span>
  <div class="group">
    <IconButton label="Edit cell" size="sm" placement="top" disabled={rowActions.edit.disabled} disabledReason={rowActions.edit.reason} onclick={onEdit}>
      <Pencil size={15} />
    </IconButton>
    <IconButton label="Add row" size="sm" placement="top" disabled={rowActions.add.disabled} disabledReason={rowActions.add.reason} onclick={onAdd}>
      <Plus size={15} />
    </IconButton>
    <IconButton label="Duplicate row" size="sm" placement="top" disabled={rowActions.duplicate.disabled} disabledReason={rowActions.duplicate.reason} onclick={onDuplicate}>
      <Copy size={15} />
    </IconButton>
    <IconButton label="Delete rows" size="sm" placement="top" disabled={rowActions.delete.disabled} disabledReason={rowActions.delete.reason} onclick={onDelete}>
      <Trash2 size={15} />
    </IconButton>
  </div>

  <span class="sep" aria-hidden="true"></span>
  <div class="group">
    <IconButton label="First page" size="sm" placement="top" disabled={nav.first.disabled} disabledReason={nav.first.reason} onclick={() => onNav("first")}>
      <ChevronsLeft size={15} />
    </IconButton>
    <IconButton label="Previous page" size="sm" placement="top" disabled={nav.prev.disabled} disabledReason={nav.prev.reason} onclick={() => onNav("prev")}>
      <ChevronLeft size={15} />
    </IconButton>
    <IconButton label="Next page" size="sm" placement="top" disabled={nav.next.disabled} disabledReason={nav.next.reason} onclick={() => onNav("next")}>
      <ChevronRight size={15} />
    </IconButton>
    <IconButton label="Last page" size="sm" placement="top" disabled={nav.last.disabled} disabledReason={nav.last.reason} onclick={() => onNav("last")}>
      <ChevronsRight size={15} />
    </IconButton>
    <IconButton label="Fetch all rows" size="sm" placement="top" disabled={nav.fetchAll.disabled} disabledReason={nav.fetchAll.reason} onclick={() => onNav("fetchAll")}>
      <ChevronsDown size={15} />
    </IconButton>
  </div>

  <span class="sep" aria-hidden="true"></span>
  <div class="group">
    {#if source}<ExportButtons {source} />{/if}
  </div>

  <span class="spacer"></span>

  <div class="group right">
    <label class="fetch">
      <span>Fetch size</span>
      <input
        autocorrect="off"
        autocapitalize="off"
        type="text"
        inputmode="numeric"
        autocomplete="off"
        spellcheck="false"
        aria-label="Fetch size"
        value={draft ?? String(fetchSize)}
        oninput={(e) => (draft = e.currentTarget.value)}
        onblur={commitFetchSize}
        onkeydown={(e) => {
          if (e.key === "Enter") commitFetchSize();
          else if (e.key === "Escape") draft = null;
        }}
      />
    </label>
    {#if badge.canCalculate}
      <button
        type="button"
        class="badge calc"
        aria-label="Calculate total row count"
        title="Calculate the total number of rows"
        disabled={counting}
        onclick={onCalculate}
      >
        {counting ? "…" : badge.text}<Calculator size={12} />
      </button>
    {:else}
      <span class="badge" title="Row count">{badge.text}</span>
    {/if}
  </div>
</div>

<div class="statusline" role="status">
  <span class="line">{statusLine}</span>
  {#each notes as n (n.text)}
    <span class="note" class:warn={n.warn} title={n.title}>{n.text}</span>
  {/each}
</div>

<style>
  .toolbar {
    display: flex;
    align-items: center;
    gap: 6px;
    min-height: 36px;
    padding: 3px 8px;
    border-top: 1px solid var(--border);
    background: var(--bg-elevated);
    overflow-x: auto;
    overflow-y: hidden;
  }
  .group {
    display: flex;
    align-items: center;
    gap: 2px;
    flex: none;
  }
  .sep {
    flex: none;
    width: 1px;
    height: 18px;
    background: var(--border);
  }
  .spacer {
    flex: 1;
    min-width: 8px;
  }
  .spin :global(svg) {
    animation: spin 0.8s linear infinite;
  }
  @keyframes spin {
    to {
      transform: rotate(360deg);
    }
  }
  .auto {
    font-size: var(--fs-xs);
    font-variant-numeric: tabular-nums;
    color: var(--accent);
  }
  .pending {
    margin-left: 6px;
    font-size: var(--fs-sm);
    font-weight: 600;
    color: var(--accent);
    white-space: nowrap;
  }
  .err {
    margin-left: 6px;
    font-size: var(--fs-xs);
    color: var(--danger);
  }
  .fetch {
    display: flex;
    align-items: center;
    gap: 6px;
    font-size: var(--fs-xs);
    color: var(--fg-muted);
  }
  .fetch input {
    width: 64px;
    height: 24px;
    padding: 0 8px;
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-sm);
    background: var(--bg-sunken);
    color: var(--fg);
    font-family: var(--font-mono);
    font-size: var(--fs-sm);
    text-align: right;
    font-variant-numeric: tabular-nums;
  }
  .fetch input:focus-visible {
    border-color: var(--accent);
    outline: none;
  }
  .badge {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    height: 22px;
    padding: 0 8px;
    border-radius: 11px;
    background: var(--bg-sunken);
    border: 1px solid var(--border);
    color: var(--fg);
    font-family: var(--font-mono);
    font-size: var(--fs-xs);
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
  }
  .badge.calc {
    cursor: pointer;
    color: var(--fg-muted);
  }
  .badge.calc:hover:not(:disabled) {
    color: var(--fg);
    border-color: var(--accent);
  }
  .statusline {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 4px 14px;
    min-height: 24px;
    padding: 2px 10px;
    border-top: 1px solid var(--border);
    background: var(--bg-elevated);
    color: var(--fg-muted);
    font-size: var(--fs-xs);
    font-variant-numeric: tabular-nums;
  }
  .note.warn {
    color: var(--warning);
  }
</style>
