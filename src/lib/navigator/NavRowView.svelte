<script lang="ts">
  import {
    ChevronRight, Database, Folder, FolderOpen, Layers, Eye, Table2, SquareFunction, Hash,
    Lock, LoaderCircle, TriangleAlert, Braces, Boxes,
  } from "lucide-svelte";
  import type { IconComponent } from "../ui/icon";
  import type { ObjectKind } from "../api/types";
  import type { NavRow } from "./tree";
  import EngineIcon from "../connections/EngineIcon.svelte";

  let {
    row,
    selected,
    onselect,
    ontoggle,
    onactivate,
    oncontext,
  }: {
    row: NavRow;
    selected: boolean;
    onselect: () => void;
    ontoggle: () => void;
    onactivate: () => void;
    oncontext: (e: MouseEvent) => void;
  } = $props();

  const KIND_ICON: Record<ObjectKind, IconComponent> = {
    database: Database,
    schema: Boxes,
    table: Table2,
    view: Eye,
    materializedView: Layers,
    function: SquareFunction,
    procedure: Braces,
    sequence: Hash,
  };

  const pad = $derived(10 + row.depth * 14);
</script>

<!-- svelte-ignore a11y_click_events_have_key_events -->
<div
  class="row {row.type}"
  class:selected
  role={row.type === "status" ? "none" : "treeitem"}
  id="nav-{row.key}"
  aria-level={row.depth + 1}
  aria-selected={row.type === "status" ? undefined : selected}
  aria-expanded={row.type === "folder" || (row.type !== "status" && "expandable" in row && row.expandable) ? row.expanded : undefined}
  style:padding-left="{pad}px"
  onclick={() => (onselect(), row.type === "folder" && ontoggle())}
  ondblclick={() => row.type !== "status" && onactivate()}
  oncontextmenu={oncontext}
>
  {#if row.type === "folder"}
    {#if row.color}<span class="stripe" style:background={row.color} aria-hidden="true"></span>{/if}
    <span class="chev" class:open={row.expanded}><ChevronRight size={13} /></span>
    <span class="folder-icon" style:color={row.color ?? undefined}>
      {#if row.expanded}<FolderOpen size={14} />{:else}<Folder size={14} />{/if}
    </span>
    <span class="name">{row.name}</span>
    <span class="count">{row.count}</span>
  {:else if row.type === "connection"}
    <span class="stripe" style:background={row.connection.color ?? "var(--border-strong)"} aria-hidden="true"></span>
    <span class="chev" class:open={row.expanded} class:none={!row.expandable} role="presentation" onclick={(e) => (e.stopPropagation(), onselect(), ontoggle())}><ChevronRight size={13} /></span>
    {#if true}
      <span class="engine" style:color={row.connection.color ?? undefined}><EngineIcon engine={row.connection.engine} size={14} mono /></span>
    {/if}
    <span class="name">{row.connection.name}</span>
    {#if row.connection.readOnly}<span class="meta" title="Read-only"><Lock size={11} /></span>{/if}
    {#if row.connecting}
      <span class="meta spin"><LoaderCircle size={12} /></span>
    {:else if row.connected}
      <span class="live" title="Connected"></span>
    {/if}
  {:else if row.type === "object"}
    <span class="chev" class:open={row.expanded} class:none={!row.expandable} role="presentation" onclick={(e) => (e.stopPropagation(), onselect(), ontoggle())}><ChevronRight size={13} /></span>
    {#if true}
      {@const Icon = KIND_ICON[row.object.kind]}
      <span class="kind {row.object.kind}"><Icon size={14} /></span>
    {/if}
    <span class="name" title={row.object.comment ?? row.object.name}>{row.object.name}</span>
  {:else if row.status === "loading"}
    <span class="chev none"></span>
    <span class="meta spin"><LoaderCircle size={12} /></span>
    <span class="note">Loading…</span>
  {:else if row.status === "error"}
    <span class="chev none"></span>
    <span class="err"><TriangleAlert size={13} /></span>
    <span class="note error" title={row.message}>{row.message ?? "Failed to load"}</span>
  {:else}
    <span class="chev none"></span>
    <span class="note">Nothing here</span>
  {/if}
</div>

<style>
  .row {
    position: relative;
    display: flex;
    align-items: center;
    gap: 6px;
    height: 28px;
    padding-right: 10px;
    color: var(--fg);
    white-space: nowrap;
  }
  .row:not(.status):hover {
    background: var(--bg-hover);
  }
  .row.selected {
    background: var(--bg-active);
  }
  .stripe {
    position: absolute;
    left: 0;
    top: 0;
    bottom: 0;
    width: 3px;
  }
  .chev {
    display: inline-grid;
    place-items: center;
    width: 14px;
    flex: none;
    color: var(--fg-subtle);
    transition: transform 0.12s var(--ease);
  }
  .chev.open {
    transform: rotate(90deg);
  }
  .chev.none {
    visibility: hidden;
  }
  .row :global(svg) {
    flex: none;
  }
  .name {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .folder {
    color: var(--fg-muted);
    font-size: var(--fs-xs);
    font-weight: 600;
    letter-spacing: 0.04em;
    text-transform: uppercase;
  }
  .folder-icon {
    display: inline-flex;
  }
  .folder .name {
    font-size: var(--fs-xs);
  }
  .count {
    color: var(--fg-subtle);
    font-size: var(--fs-xs);
    font-weight: 400;
  }
  .connection .name {
    font-weight: 550;
  }
  .engine,
  .kind {
    display: inline-flex;
    color: var(--fg-muted);
  }
  .kind.table {
    color: var(--syn-function);
  }
  .kind.view,
  .kind.materializedView {
    color: var(--syn-string);
  }
  .kind.schema,
  .kind.database {
    color: var(--syn-type);
  }
  .meta {
    display: inline-flex;
    color: var(--fg-subtle);
  }
  .live {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--success);
    flex: none;
  }
  .note {
    color: var(--fg-muted);
    font-size: var(--fs-sm);
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .note.error,
  .err {
    color: var(--danger);
  }
  .err {
    display: inline-flex;
  }
  .spin :global(svg) {
    animation: spin 0.9s linear infinite;
  }
  @keyframes spin {
    to {
      transform: rotate(360deg);
    }
  }
  @media (prefers-reduced-motion: reduce) {
    .spin :global(svg) {
      animation-duration: 3s;
    }
    .chev {
      transition: none;
    }
  }
</style>
