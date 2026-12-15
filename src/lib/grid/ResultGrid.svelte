<script lang="ts">
  /*
   * Virtualized results grid. Rows are absolutely positioned at a fixed height and only the
   * visible window plus overscan is in the DOM, in a fixed pool of recycled row elements;
   * scroll work is throttled to animation frames. Plain-array rows keep 100k+ results cheap;
   * source.version triggers redraws.
   *
   * With an `editing` prop (table viewer, tables with a primary key) cells can be edited in
   * place: double-click or Enter edits, Delete marks rows, new rows sit under the header.
   * Nothing is written here: changes go to the PendingEdits and are saved from the edit bar.
   */
  import { onMount } from "svelte";
  import type { Cell, Engine } from "../api/types";
  import { ROW_HEIGHTS } from "../settings/cssVars";
  import { settings } from "../settings/settings.svelte";
  import type { PendingEdits } from "../workspace/edits";
  import { normalizeRange, rangeToTsv, type CellRange } from "./exporters";
  import type { GridSource } from "./gridSource";
  import RecordView from "./RecordView.svelte";
  import {
    autoColumnWidths,
    cellText,
    displayValue,
    isNumericColumn,
    editBlockReason,
    isBinaryColumn,
    isTruncatedValue,
    needsMore,
    totalHeight,
    visibleRange,
  } from "./virtual";

  interface Props {
    source: GridSource;
    /** Sort indicator and click handler; omitted for plain query results. */
    sort?: { column: string; dir: "asc" | "desc" } | null;
    onSort?: (column: string) => void;
    /** Pending changes and the save shortcut; omitted (or null) for a read-only grid. */
    editing?: { pending: PendingEdits; onSave: () => void } | null;
    /** Called with the reason when an edit is refused (binary or truncated values). */
    onBlocked?: (reason: string) => void;
    /** Absolute position of the first loaded row; row numbers start from it (page navigation). */
    rowOffset?: number;
    /** Engine of the connection: BIT and spatial cells are binary on MySQL/MariaDB only. */
    engine?: Engine;
    /** Called with the number of selected rows whenever the selection changes. */
    onSelection?: (rows: number) => void;
    /** Show the current row as a form (RecordView) instead of the grid; the toolbar toggles it. */
    recordMode?: boolean;
    /** Take the keyboard on mount (a result the user just opened or ran), unless they are typing elsewhere. */
    autofocus?: boolean;
  }
  let {
    source,
    sort = null,
    onSort,
    editing = null,
    onBlocked,
    rowOffset = 0,
    engine,
    onSelection,
    recordMode = $bindable(false),
    autofocus = false,
  }: Props = $props();

  // Row height follows the density setting; the pool and positions are recomputed live.
  const ROW_HEIGHT = $derived(ROW_HEIGHTS[settings.values.gridDensity]);
  const OVERSCAN = 10;
  const NUM_WIDTH = 52;
  const DISPLAY_LIMIT = 300;

  let viewport: HTMLDivElement;
  let scrollTop = $state(0);
  let viewportHeight = $state(400);
  let widths = $state<number[]>([]);
  let selection = $state<CellRange | null>(null);
  let dragging = false;
  let frame = 0;

  // Edit state: the cell being edited, its draft, and a tick bumped on every PendingEdits change.
  let editCell = $state<{ r: number; c: number } | null>(null);
  let draft = $state({ text: "", isNull: false });
  let editTick = $state(0);
  const pend = $derived(editing?.pending ?? null);

  const numeric = $derived(source.columns.map((c, i) => isNumericColumn(c, source.rows, i)));
  const range = $derived.by(() => {
    void source.version;
    return visibleRange(scrollTop, viewportHeight, ROW_HEIGHT, source.count, OVERSCAN);
  });
  /*
   * Row elements are recycled: a fixed pool of slots, where row r always lives in slot r % pool.
   * Scrolling only rewrites the text and position of existing elements, so the DOM neither
   * grows nor churns however far the user scrolls (F4).
   */
  const pool = $derived(Math.ceil(viewportHeight / ROW_HEIGHT) + 2 * OVERSCAN + 2);
  const slots = $derived.by(() => {
    void source.version;
    // A slot with no row in the window stays in the DOM, hidden, so its element is reused later.
    const out = Array.from({ length: Math.min(pool, source.count) }, (_, slot) => ({ slot, r: -1 }));
    for (let r = range.start; r < range.end; r++) out[r % pool].r = r;
    return out;
  });
  const gridCols = $derived(`${NUM_WIDTH}px ${widths.map((w) => w + "px").join(" ")}`);
  const contentWidth = $derived(NUM_WIDTH + widths.reduce((a, b) => a + b, 0));
  const sel = $derived(selection ? normalizeRange(selection) : null);

  // Column widths come from the first page of each source.
  $effect.pre(() => {
    widths = autoColumnWidths(source.columns, source.rows, { max: settings.values.maxColumnWidth });
  });

  // The record view opens on the selected row and hands its row back to the grid selection on exit.
  // The grid stays mounted (hidden) so scroll position, widths and selection survive the switch.
  let recordRow = $state(0);
  let wasRecord = false;
  $effect(() => {
    if (recordMode === wasRecord) return;
    wasRecord = recordMode;
    if (recordMode) recordRow = Math.min(sel?.r1 ?? 0, Math.max(0, source.count - 1));
    else if (source.rows[recordRow]) selection = { r1: recordRow, r2: recordRow, c1: 0, c2: Math.max(0, source.columns.length - 1) };
  });

  // Tell the toolbar how many rows are selected (it enables edit, duplicate and delete from it).
  $effect(() => {
    onSelection?.(sel ? sel.r2 - sel.r1 + 1 : 0);
  });

  // Fetch the next page when the window gets near the end of what is loaded.
  $effect(() => {
    if (needsMore(range.end, source.count, source.done) && !source.loading) void source.loadMore();
  });

  // Re-render when the pending changes move.
  $effect(() => {
    if (!pend) return;
    return pend.subscribe(() => editTick++);
  });

  // A row recycled out of the window ends its edit instead of leaving the draft behind.
  $effect(() => {
    if (editCell && (editCell.r < range.start || editCell.r >= range.end)) commitEdit();
  });

  onMount(() => {
    // A result starts with its first row selected, so the arrow keys move from there without a click.
    if (!selection && source.count > 0 && source.columns.length > 0) selection = wholeRow(0);
    if (autofocus) focus();
    viewportHeight = viewport.clientHeight;
    const ro = new ResizeObserver(() => (viewportHeight = viewport.clientHeight));
    ro.observe(viewport);
    return () => {
      ro.disconnect();
      cancelAnimationFrame(frame);
    };
  });

  function onScroll() {
    if (frame) return;
    frame = requestAnimationFrame(() => {
      frame = 0;
      scrollTop = viewport.scrollTop;
    });
  }

  function show(v: Cell | undefined, c: number): string {
    const s = displayValue(v, source.columns[c]?.typeName ?? "", settings.values.dateFormat);
    return s.length > DISPLAY_LIMIT ? s.slice(0, DISPLAY_LIMIT) + "…" : s;
  }

  /** The loaded value, or the pending edit of it. */
  function valueOf(r: number, c: number, original: Cell): Cell {
    void editTick;
    return pend ? pend.valueAt(r, c, original) : original;
  }
  const isChanged = (r: number, c: number) => (void editTick, !!pend?.isChanged(r, c));
  const isDeleted = (r: number) => (void editTick, !!pend?.isDeleted(r));

  function cellAt(target: EventTarget | null): { r: number; c: number } | null {
    const el = (target as HTMLElement | null)?.closest<HTMLElement>("[data-c]");
    if (!el) return null;
    const row = el.closest<HTMLElement>("[data-r]");
    if (!row) return null;
    return { r: Number(row.dataset.r), c: Number(el.dataset.c) };
  }

  const inEditor = (t: EventTarget | null) => !!(t as HTMLElement | null)?.closest?.(".editor, .editor-null");

  function down(e: PointerEvent) {
    if (e.button !== 0 || inEditor(e.target)) return;
    const hit = cellAt(e.target);
    if (!hit) return;
    if (editCell) commitEdit();
    // The row-number cell (c = -1) selects the whole row.
    const full = hit.c < 0;
    const start = { r1: hit.r, r2: hit.r, c1: full ? 0 : hit.c, c2: full ? source.columns.length - 1 : hit.c };
    selection = e.shiftKey && selection ? { ...selection, r2: hit.r, c2: full ? source.columns.length - 1 : hit.c } : start;
    dragging = true;
    viewport.focus();
  }

  function move(e: PointerEvent) {
    if (!dragging || !selection) return;
    const hit = cellAt(document.elementFromPoint(e.clientX, e.clientY));
    if (hit && hit.c >= 0) selection = { ...selection, r2: hit.r, c2: hit.c };
  }

  function up() {
    dragging = false;
  }

  async function copy() {
    if (!selection) return;
    await navigator.clipboard.writeText(rangeToTsv(source.rows, selection));
  }

  // ---- inline editing ----

  function startEdit(r: number, c: number) {
    if (!pend || c < 0) return;
    // Script results: only plain table columns map back to something that can be saved.
    if (!pend.canEdit(c)) return onBlocked?.("This column is not a plain table column, so it cannot be edited.");
    const row = source.rows[r];
    if (!row) return;
    const current = valueOf(r, c, row[c]);
    // Binary cells and values cut at 64 KiB would be saved corrupted: never offer them for editing.
    const blocked = editBlockReason(source.columns[c], row[c], source.truncated, engine);
    if (blocked) return onBlocked?.(blocked);
    editCell = { r, c };
    draft = { text: current === null ? "" : cellText(current), isNull: current === null };
  }

  function commitEdit() {
    if (!editCell || !pend) {
      editCell = null;
      return;
    }
    const { r, c } = editCell;
    editCell = null;
    const row = source.rows[r];
    if (row) pend.setCell(r, c, draft.isNull ? null : draft.text, row);
    viewport?.focus();
  }

  function cancelEdit() {
    editCell = null;
    viewport?.focus();
  }

  function focusEditor(node: HTMLInputElement) {
    node.focus();
    node.select();
  }

  function editorKey(e: KeyboardEvent) {
    const mod = e.metaKey || e.ctrlKey;
    if (e.key === "Enter") {
      e.preventDefault();
      commitEdit();
    } else if (e.key === "Escape") {
      e.preventDefault();
      cancelEdit();
    } else if (mod && e.shiftKey && e.key.toLowerCase() === "n") {
      e.preventDefault();
      draft.isNull = !draft.isNull;
    } else if (mod && e.key.toLowerCase() === "s") {
      e.preventDefault();
      commitEdit();
      editing?.onSave();
    }
  }

  function newCellKey(e: KeyboardEvent, i: number, c: number) {
    const mod = e.metaKey || e.ctrlKey;
    if (mod && e.shiftKey && e.key.toLowerCase() === "n") {
      e.preventDefault();
      pend?.setNewCell(i, c, pend.newRows[i][c] === null ? undefined : null);
    } else if (mod && e.key.toLowerCase() === "s") {
      e.preventDefault();
      editing?.onSave();
    }
  }

  function newCellInput(e: Event, i: number, c: number) {
    const v = (e.currentTarget as HTMLInputElement).value;
    pend?.setNewCell(i, c, v === "" ? undefined : v);
  }

  // ---- keyboard navigation (like a spreadsheet) ----

  const ARROWS: Record<string, [number, number]> = {
    ArrowUp: [-1, 0],
    ArrowDown: [1, 0],
    ArrowLeft: [0, -1],
    ArrowRight: [0, 1],
  };

  /*
   * Arrows move the selected cell, keeping its column on up/down and its row on left/right;
   * a whole selected row (the starting state, or a row-number click) moves as a whole row on
   * up/down. Shift+arrow grows the selection from where it started. With nothing selected, the
   * first row is selected. Moving past the last loaded row is stopped; scrolling there loads more.
   */
  function moveSelection(dr: number, dc: number, extend: boolean) {
    if (source.count === 0 || source.columns.length === 0) return;
    if (!selection) {
      selection = wholeRow(0);
      return revealCell(0, 0);
    }
    const clampR = (r: number) => Math.max(0, Math.min(source.count - 1, r));
    const clampC = (c: number) => Math.max(0, Math.min(source.columns.length - 1, c));
    if (extend) {
      const r = clampR(selection.r2 + dr);
      const c = clampC(selection.c2 + dc);
      selection = { ...selection, r2: r, c2: c };
      return revealCell(r, c);
    }
    if (dc === 0 && isWholeRow(selection)) {
      const r = clampR(selection.r1 + dr);
      selection = wholeRow(r);
      return revealCell(r, 0);
    }
    const r = clampR(selection.r1 + dr);
    const c = clampC(selection.c1 + dc);
    selection = { r1: r, c1: c, r2: r, c2: c };
    revealCell(r, c);
  }

  const wholeRow = (r: number): CellRange => ({ r1: r, c1: 0, r2: r, c2: source.columns.length - 1 });
  function isWholeRow(s: CellRange): boolean {
    const n = normalizeRange(s);
    return n.r1 === n.r2 && n.c1 === 0 && n.c2 === source.columns.length - 1 && source.columns.length > 1;
  }

  /** Scrolls the viewport just enough to show cell (r, c) below the sticky header. */
  function revealCell(r: number, c: number) {
    if (!viewport) return;
    const body = viewport.querySelector<HTMLElement>(".body");
    const sticky = ROW_HEIGHT + (viewport.querySelector<HTMLElement>(".newrows")?.offsetHeight ?? 0);
    const top = (body?.offsetTop ?? ROW_HEIGHT) + r * ROW_HEIGHT;
    const height = viewport.clientHeight;
    if (top - sticky < viewport.scrollTop) viewport.scrollTop = Math.max(0, top - sticky);
    else if (top + ROW_HEIGHT > viewport.scrollTop + height) viewport.scrollTop = top + ROW_HEIGHT - height;
    scrollTop = viewport.scrollTop;
    const left = NUM_WIDTH + widths.slice(0, c).reduce((a, b) => a + b, 0);
    const width = widths[c] ?? 0;
    const visible = viewport.clientWidth;
    if (!visible) return;
    if (left - NUM_WIDTH < viewport.scrollLeft) viewport.scrollLeft = Math.max(0, left - NUM_WIDTH);
    else if (left + width > viewport.scrollLeft + visible) viewport.scrollLeft = left + width - visible;
  }

  function key(e: KeyboardEvent) {
    const mod = e.metaKey || e.ctrlKey;
    const k = e.key.toLowerCase();
    if (inEditor(e.target) || (e.target as HTMLElement).tagName === "INPUT") return;
    if (mod && k === "c") {
      e.preventDefault();
      void copy();
    } else if (mod && k === "a") {
      e.preventDefault();
      selection = { r1: 0, c1: 0, r2: Math.max(0, source.count - 1), c2: Math.max(0, source.columns.length - 1) };
    } else if (e.key in ARROWS && !mod && !e.altKey) {
      e.preventDefault();
      const [dr, dc] = ARROWS[e.key];
      moveSelection(dr, dc, e.shiftKey);
    } else if (!editing) {
      return;
    } else if (mod && k === "s") {
      e.preventDefault();
      editing.onSave();
    } else if (mod && e.shiftKey && k === "n" && sel) {
      e.preventDefault();
      const row = source.rows[sel.r1];
      if (row) pend?.setCell(sel.r1, sel.c1, null, row);
    } else if (e.key === "Enter" && sel && !mod) {
      e.preventDefault();
      startEdit(sel.r1, sel.c1);
    } else if ((e.key === "Delete" || e.key === "Backspace") && sel && !mod) {
      e.preventDefault();
      deleteSelected();
    }
  }

  // ---- actions for the results toolbar (bound through bind:this) ----

  /** Indexes (in the loaded rows) of the selected rows. */
  export function selectedRows(): number[] {
    if (!sel) return [];
    const out: number[] = [];
    for (let r = sel.r1; r <= sel.r2; r++) if (source.rows[r]) out.push(r);
    return out;
  }

  /** Marks the selected rows for deletion (or unmarks them when all are already marked). */
  export function deleteSelected(): void {
    const picked = selectedRows();
    if (picked.length) pend?.toggleDelete(picked, (r) => source.rows[r]);
  }

  /** Starts editing the selected cell (the first one of the selection). */
  export function editSelected(): void {
    if (sel) startEdit(sel.r1, sel.c1);
  }

  /**
   * Gives the grid the keyboard. Never takes it from a text field (filter, cell editor) or an
   * open dialog: only from places where arrow keys have nothing else to do.
   */
  export function focus(): void {
    if (!viewport || recordMode) return;
    const at = document.activeElement as HTMLElement | null;
    if (at && at !== document.body) {
      if (at.closest('[role="dialog"], [role="alertdialog"], [aria-modal="true"]')) return;
      if (at.tagName === "INPUT" || at.tagName === "TEXTAREA" || at.tagName === "SELECT") return;
    }
    viewport.focus({ preventScroll: true });
  }

  export function scrollToTop(): void {
    viewport?.scrollTo?.({ top: 0 });
    scrollTop = 0;
  }

  /** True while a cell editor is open (an auto-refresh must not pull the rows from under it). */
  export function isEditing(): boolean {
    return editCell !== null;
  }

  function dblclick(e: MouseEvent) {
    const hit = cellAt(e.target);
    if (hit && editing && !inEditor(e.target)) startEdit(hit.r, hit.c);
  }

  function resize(e: PointerEvent, col: number) {
    e.stopPropagation();
    const startX = e.clientX;
    const startW = widths[col];
    const target = e.currentTarget as HTMLElement;
    target.setPointerCapture(e.pointerId);
    const onMove = (ev: PointerEvent) => {
      widths[col] = Math.max(48, Math.round(startW + ev.clientX - startX));
    };
    const onUp = () => {
      target.removeEventListener("pointermove", onMove);
      target.removeEventListener("pointerup", onUp);
    };
    target.addEventListener("pointermove", onMove);
    target.addEventListener("pointerup", onUp);
  }

  const inSel = (r: number, c: number) => !!sel && r >= sel.r1 && r <= sel.r2 && c >= sel.c1 && c <= sel.c2;
</script>

{#if recordMode}
  <RecordView {source} bind:row={recordRow} {editing} {engine} {onBlocked} />
{/if}

<!-- svelte-ignore a11y_no_noninteractive_tabindex -->
<div
  class="viewport"
  hidden={recordMode}
  bind:this={viewport}
  onscroll={onScroll}
  onpointerdown={down}
  onpointermove={move}
  onpointerup={up}
  ondblclick={dblclick}
  onkeydown={key}
  role="grid"
  tabindex="0"
  aria-rowcount={source.count}
  aria-colcount={source.columns.length}
>
  <div class="header" style:grid-template-columns={gridCols} style:width="{contentWidth}px" role="row">
    <div class="hcell num" role="columnheader"></div>
    {#each source.columns as col, c (c)}
      <div
        class="hcell"
        class:right={numeric[c]}
        class:sortable={!!onSort}
        role="columnheader"
        aria-sort={sort?.column === col.name ? (sort.dir === "asc" ? "ascending" : "descending") : "none"}
        title="{col.name} ({col.typeName})"
        onclick={() => onSort?.(col.name)}
        onkeydown={(e) => (e.key === "Enter" ? onSort?.(col.name) : undefined)}
        tabindex={onSort ? 0 : -1}
      >
        <span class="name">{col.name}</span>
        {#if sort?.column === col.name}<span class="arrow">{sort.dir === "asc" ? "▲" : "▼"}</span>{/if}
        <span class="type">{col.typeName}</span>
        <!-- svelte-ignore a11y_no_static_element_interactions, a11y_click_events_have_key_events -->
        <span class="grip" onpointerdown={(e) => resize(e, c)} onclick={(e) => e.stopPropagation()}></span>
      </div>
    {/each}
  </div>

  {#if pend && (void editTick, pend.newRows.length > 0)}
    <div class="newrows" style:width="{contentWidth}px">
      {#each pend.newRows as nrow, i (i)}
        <div class="row new" role="row" style:grid-template-columns={gridCols}>
          <div class="cell num">
            <button type="button" class="rm" aria-label="Remove new row" onclick={() => pend?.removeNewRow(i)}>×</button>
          </div>
          {#each source.columns as col, c (c)}
            <div class="cell" class:changed={nrow[c] !== undefined}>
              <input
                autocorrect="off"
                autocapitalize="off"
                class="new-input"
                type="text"
                spellcheck="false"
                autocomplete="off"
                disabled={isBinaryColumn(col, engine)}
                title={isBinaryColumn(col, engine) ? "Binary values cannot be entered here" : undefined}
                aria-label="New row {i + 1}, {col.name}"
                placeholder={nrow[c] === null ? "NULL" : "default"}
                value={nrow[c] === undefined || nrow[c] === null ? "" : cellText(nrow[c])}
                oninput={(e) => newCellInput(e, i, c)}
                onkeydown={(e) => newCellKey(e, i, c)}
              />
            </div>
          {/each}
        </div>
      {/each}
    </div>
  {/if}

  <div class="body" style:height="{totalHeight(source.count, ROW_HEIGHT)}px" style:width="{contentWidth}px">
    {#each slots as { slot, r } (slot)}
      {@const row = r >= 0 ? source.rows[r] : undefined}
      <div
        class="row"
        class:stripe={r % 2 === 1}
        class:deleted={!!row && isDeleted(r)}
        hidden={!row}
        data-r={row ? r : undefined}
        role="row"
        style:transform="translateY({r * ROW_HEIGHT}px)"
        style:grid-template-columns={gridCols}
      >
        <div class="cell num" data-c="-1" role="rowheader">{row ? r + 1 + rowOffset : ""}</div>
        {#each row ?? [] as v, c (c)}
          {@const shown = valueOf(r, c, v)}
          <div
            class="cell"
            class:right={numeric[c]}
            class:selected={inSel(r, c)}
            class:null={shown === null}
            class:trunc={isTruncatedValue(v)}
            class:changed={isChanged(r, c)}
            class:editing={editCell?.r === r && editCell?.c === c}
            data-c={c}
            role="gridcell"
            title={isTruncatedValue(v) ? "Value truncated at 64 KiB" : undefined}
          >
            {#if editCell?.r === r && editCell?.c === c}
              <input
                autocorrect="off"
                autocapitalize="off"
                class="editor"
                type="text"
                spellcheck="false"
                autocomplete="off"
                aria-label="Edit {source.columns[c].name}"
                placeholder={draft.isNull ? "NULL" : ""}
                bind:value={draft.text}
                oninput={() => (draft.isNull = false)}
                onkeydown={editorKey}
                use:focusEditor
              />
              <button
                type="button"
                class="editor-null"
                class:on={draft.isNull}
                aria-label="Set NULL"
                title="Set NULL (Ctrl/Cmd+Shift+N)"
                onmousedown={(e) => e.preventDefault()}
                onclick={() => (draft.isNull = !draft.isNull)}>NULL</button
              >
            {:else if shown === null}{settings.values.showNull ? "NULL" : ""}{:else}{show(shown, c)}{/if}
          </div>
        {/each}
      </div>
    {/each}
  </div>
  {#if source.loading}
    <div class="loading" role="status">Loading more rows…</div>
  {/if}
</div>

<style>
  .viewport {
    position: relative;
    height: 100%;
    overflow: auto;
    background: var(--bg);
    font-family: var(--font-mono);
    font-size: var(--fs-grid, 13px);
    outline: none;
  }
  .viewport:focus-visible {
    box-shadow: inset var(--focus-ring);
  }
  .header {
    position: sticky;
    top: 0;
    z-index: 2;
    display: grid;
    height: var(--row-height, 26px);
    background: var(--grid-header);
    border-bottom: 1px solid var(--border);
    font-family: var(--font-ui);
    font-weight: 600;
  }
  .hcell {
    position: relative;
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 0 10px;
    overflow: hidden;
    white-space: nowrap;
    border-right: 1px solid var(--border);
    color: var(--fg);
  }
  .hcell.sortable {
    cursor: pointer;
  }
  .hcell.sortable:hover {
    background: color-mix(in srgb, var(--fg) 6%, transparent);
  }
  .hcell.right {
    justify-content: flex-end;
  }
  .hcell .name {
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .hcell .type {
    flex: none;
    font-weight: 400;
    font-size: 11px;
    color: var(--fg-muted);
  }
  .arrow {
    flex: none;
    font-size: 9px;
    color: var(--accent);
  }
  .grip {
    position: absolute;
    top: 0;
    right: -3px;
    bottom: 0;
    width: 7px;
    cursor: col-resize;
    z-index: 1;
  }
  .grip:hover {
    background: color-mix(in srgb, var(--accent) 45%, transparent);
  }
  .body {
    position: relative;
  }
  .row {
    position: absolute;
    top: 0;
    left: 0;
    right: 0;
    display: grid;
    height: var(--row-height, 26px);
  }
  .row.deleted {
    background: color-mix(in srgb, var(--danger) 14%, transparent);
    text-decoration: line-through;
    color: var(--fg-muted);
  }
  .cell.changed {
    background: color-mix(in srgb, var(--warning) 22%, transparent);
  }
  .cell.editing {
    position: relative;
    padding: 0;
    overflow: visible;
    background: var(--bg-elevated);
    box-shadow: inset 0 0 0 1.5px var(--accent);
  }
  .editor {
    width: 100%;
    height: 100%;
    padding: 0 44px 0 10px;
    border: 0;
    outline: none;
    background: transparent;
    color: var(--fg);
    font: inherit;
  }
  .editor-null {
    position: absolute;
    top: 3px;
    right: 3px;
    bottom: 3px;
    padding: 0 6px;
    border: 1px solid var(--border);
    border-radius: 4px;
    background: var(--bg-sunken);
    color: var(--fg-muted);
    font-family: var(--font-ui);
    font-size: 10px;
    line-height: 1;
  }
  .editor-null.on {
    background: var(--accent);
    border-color: var(--accent);
    color: var(--accent-fg);
  }
  .newrows {
    position: sticky;
    top: var(--row-height, 26px);
    z-index: 2;
    max-height: calc(var(--row-height, 26px) * 4);
    overflow: auto;
    background: var(--bg-elevated);
    border-bottom: 2px solid var(--accent);
  }
  .newrows .row {
    position: relative;
    transform: none;
  }
  .new-input {
    width: 100%;
    height: 100%;
    padding: 0;
    border: 0;
    outline: none;
    background: transparent;
    color: var(--fg);
    font: inherit;
  }
  .new-input::placeholder {
    color: var(--fg-muted);
    font-style: italic;
  }
  .rm {
    padding: 0 6px;
    color: var(--fg-muted);
    font-size: 14px;
    line-height: 1;
  }
  .rm:hover {
    color: var(--danger);
  }
  .row[hidden] {
    display: none;
  }
  .row.stripe {
    background: var(--grid-stripe);
  }
  .cell {
    padding: 0 10px;
    line-height: var(--row-height, 26px);
    overflow: hidden;
    white-space: pre;
    text-overflow: ellipsis;
    border-right: 1px solid color-mix(in srgb, var(--border) 55%, transparent);
    user-select: none;
  }
  .cell.right {
    text-align: right;
    font-variant-numeric: tabular-nums;
  }
  .cell.null {
    color: var(--fg-muted);
    font-style: italic;
  }
  .cell.trunc {
    box-shadow: inset 2px 0 0 var(--warning);
  }
  .cell.selected {
    background: var(--selection);
  }
  .num {
    position: sticky;
    left: 0;
    z-index: 1;
    padding: 0 8px;
    text-align: right;
    color: var(--fg-muted);
    background: var(--grid-header);
    font-size: 11px;
  }
  .header .num {
    z-index: 3;
  }
  .loading {
    position: sticky;
    bottom: 8px;
    left: 8px;
    width: max-content;
    padding: 2px 10px;
    border-radius: var(--radius);
    background: var(--bg-elevated);
    border: 1px solid var(--border);
    color: var(--fg-muted);
    font-family: var(--font-ui);
    font-size: 11.5px;
  }
</style>
