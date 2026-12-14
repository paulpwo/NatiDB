<script lang="ts">
  import { Cable, Copy, Eye, FolderInput, FolderPlus, Palette, Pencil, Plug, RefreshCw, Search, SquareTerminal, Trash2, Unplug, X } from "lucide-svelte";
  import { connectionDialog } from "../connections/dialog.svelte";
  import type { DbObject } from "../api/types";
  import { sessions } from "../state/sessions.svelte";
  import { Button, confirmAsk, contextMenu, toast, type MenuItem } from "../ui";
  import { settings } from "../settings/settings.svelte";
  import FolderDialog from "./FolderDialog.svelte";
  import { folderDialog, navigator } from "./nav-state.svelte";
  import NavRowView from "./NavRowView.svelte";
  import { isContainer, type NavRow } from "./tree";

  const ROW = 28;
  const OVERSCAN = 10;

  let scrollTop = $state(0);
  let viewport = $state(600);
  let scroller = $state<HTMLElement>();

  const rows = $derived(navigator.rows);
  const first = $derived(Math.max(0, Math.floor(scrollTop / ROW) - OVERSCAN));
  const last = $derived(Math.min(rows.length, Math.ceil((scrollTop + viewport) / ROW) + OVERSCAN));
  const visible = $derived(rows.slice(first, last));
  const selectedIndex = $derived(rows.findIndex((r) => r.key === navigator.selectedKey));

  function select(index: number) {
    const row = rows[index];
    if (!row) return;
    navigator.selectedKey = row.key;
    if (!scroller) return;
    const top = index * ROW;
    if (top < scroller.scrollTop) scroller.scrollTop = top;
    else if (top + ROW > scroller.scrollTop + scroller.clientHeight) scroller.scrollTop = top + ROW - scroller.clientHeight;
  }

  function onKey(e: KeyboardEvent) {
    const row = rows[selectedIndex];
    if (e.key === "ArrowDown") select(Math.min(rows.length - 1, selectedIndex + 1));
    else if (e.key === "ArrowUp") select(Math.max(0, selectedIndex - 1));
    else if (e.key === "Home") select(0);
    else if (e.key === "End") select(rows.length - 1);
    else if (e.key === "Enter" && row) navigator.activate(row);
    else if (e.key === "ArrowRight" && row && "expanded" in row && !row.expanded) navigator.toggle(row);
    else if (e.key === "ArrowLeft" && row && "expanded" in row && row.expanded) navigator.toggle(row);
    else if (e.key === "F2" && row?.type === "folder") folderDialog.show("rename", row.name);
    else if (e.key === "F5" && row && row.type !== "status" && row.type !== "folder") navigator.refresh(row.type === "connection" ? row.connection.id : row.connectionId);
    else return;
    e.preventDefault();
  }

  function menuFor(row: NavRow): MenuItem[] {
    if (row.type === "folder") {
      return [
        { label: "New connection in folder", icon: FolderPlus, onselect: () => connectionDialog.openNew(row.name) },
        { label: "New folder…", icon: FolderPlus, onselect: () => folderDialog.show("new") },
        { separator: true },
        { label: "Rename folder…", icon: Pencil, onselect: () => folderDialog.show("rename", row.name) },
        { label: "Folder color…", icon: Palette, onselect: () => folderDialog.show("color", row.name) },
        { label: "Delete folder…", icon: Trash2, danger: true, onselect: () => navigator.deleteFolder(row.name) },
      ];
    }
    if (row.type === "connection") {
      const c = row.connection;
      const sql = c.engine !== "redis";
      return [
        row.connected
          ? { label: "Disconnect", icon: Unplug, onselect: () => navigator.disconnect(c.id) }
          : { label: "Connect", icon: Plug, onselect: () => navigator.connect(c.id) },
        ...(sql ? [{ label: "New SQL script", icon: SquareTerminal, onselect: () => navigator.newScript(c.id) }] : []),
        ...(sql ? [{ label: "Refresh", icon: RefreshCw, disabled: !row.connected, onselect: () => navigator.refresh(c.id) }] : []),
        { separator: true },
        { label: "Move to folder…", icon: FolderInput, onselect: () => folderDialog.show("move", c.id) },
        { label: "Edit…", icon: Pencil, onselect: () => connectionDialog.openEdit(c.id) },
        { label: "Duplicate", icon: Copy, onselect: () => duplicate(c.id) },
        { label: "Delete…", icon: Trash2, danger: true, onselect: () => remove(c.id, c.name) },
      ];
    }
    if (row.type === "object") {
      const o = row.object;
      const items: MenuItem[] = [];
      if (o.kind === "table" || o.kind === "view" || o.kind === "materializedView") {
        items.push({ label: "Open data", icon: Eye, onselect: () => navigator.activate(row) });
        items.push({ label: "New SQL script", icon: SquareTerminal, onselect: () => navigator.newScript(row.connectionId, scriptDatabase(row.connectionId, o)) });
      } else if (o.kind === "database" || o.kind === "schema") {
        items.push({ label: "New SQL script", icon: SquareTerminal, onselect: () => navigator.newScript(row.connectionId, scriptDatabase(row.connectionId, o)) });
      }
      if (isContainer(o)) items.push({ label: "Refresh connection", icon: RefreshCw, onselect: () => navigator.refresh(row.connectionId) });
      items.push({ label: "Copy name", icon: Copy, onselect: () => navigator.clipboard(o.name) });
      return items;
    }
    return [];
  }

  /** The database (MySQL family) or schema (Postgres) a node belongs to, for a new script. */
  function scriptDatabase(connectionId: string, o: DbObject): string | undefined {
    const engine = sessions.connectionById(connectionId)?.engine;
    if (engine === "postgres") return o.kind === "schema" ? o.name : (o.schema ?? undefined);
    if (engine === "mysql" || engine === "mariadb") return o.kind === "database" ? o.name : (o.database ?? undefined);
    return undefined;
  }

  async function duplicate(id: string) {
    try {
      await sessions.duplicate(id);
      toast.info("Duplicated. Passwords are not copied: edit the copy to set them.");
    } catch (e) {
      toast.error(e instanceof Error ? e.message : (e as { message: string }).message);
    }
  }

  async function remove(id: string, name: string) {
    const ok = await confirmAsk({
      title: "Delete connection",
      message: `Delete "${name}"? Its saved passwords are removed from the keychain too. Your .sql scripts stay on disk.`,
      confirmLabel: "Delete",
      danger: true,
    });
    if (!ok) return;
    try {
      navigator.forget(id);
      await sessions.remove(id);
    } catch (e) {
      toast.error((e as { message: string }).message);
    }
  }

  /** Empty space of the sidebar: rows handle their own menu and mark the event as handled. */
  function emptyContext(e: MouseEvent) {
    if (e.defaultPrevented) return;
    contextMenu.open(e, [{ label: "New folder…", icon: FolderPlus, onselect: () => folderDialog.show("new") }]);
  }

  function rowContext(e: MouseEvent, row: NavRow) {
    navigator.selectedKey = row.key;
    const items = menuFor(row);
    if (items.length) contextMenu.open(e, items);
  }
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="navigator" oncontextmenu={emptyContext}>
  <div class="filter">
    <Search size={13} />
    <input
      autocorrect="off"
      autocapitalize="off"
      spellcheck="false"
      type="text"
      placeholder="Filter connections and tables"
      aria-label="Filter connections and tables"
      bind:value={navigator.query}
      onkeydown={(e) => e.key === "Escape" && (navigator.query = "")}
    />
    {#if navigator.query}
      <button type="button" aria-label="Clear filter" onclick={() => (navigator.query = "")}><X size={13} /></button>
    {/if}
  </div>

  {#if sessions.connections.length === 0 && settings.values.navFolders.length === 0}
    <div class="empty">
      <Cable size={22} />
      <p class="title">No connections yet</p>
      <p>Add a PostgreSQL, MySQL, MariaDB, SQLite or Redis connection to get started.</p>
      <Button variant="primary" onclick={() => connectionDialog.openNew()}>New connection</Button>
    </div>
  {:else if rows.length === 0}
    <p class="nomatch">No matches for “{navigator.query}”.</p>
  {:else}
    <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
    <div
      class="scroller"
      role="tree"
      aria-label="Connections"
      tabindex="0"
      aria-activedescendant={navigator.selectedKey ? "nav-" + navigator.selectedKey : undefined}
      bind:this={scroller}
      bind:clientHeight={viewport}
      onscroll={(e) => (scrollTop = e.currentTarget.scrollTop)}
      onkeydown={onKey}
    >
      <div class="spacer" style:height="{rows.length * ROW}px">
        <div class="window" style:transform="translateY({first * ROW}px)">
          {#each visible as row (row.key)}
            <NavRowView
              {row}
              selected={navigator.selectedKey === row.key}
              onselect={() => (navigator.selectedKey = row.key)}
              ontoggle={() => navigator.toggle(row)}
              onactivate={() => navigator.activate(row)}
              oncontext={(e) => rowContext(e, row)}
            />
          {/each}
        </div>
      </div>
    </div>
  {/if}
</div>

<FolderDialog />

<style>
  .navigator {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
  }
  .filter {
    display: flex;
    align-items: center;
    gap: 6px;
    margin: 0 10px 6px;
    padding: 0 8px;
    height: 28px;
    background: var(--bg-sunken);
    border: 1px solid var(--border);
    border-radius: var(--radius);
    color: var(--fg-subtle);
  }
  .filter:focus-within {
    border-color: var(--accent);
    box-shadow: var(--focus-ring);
  }
  .filter input {
    flex: 1;
    min-width: 0;
    background: none;
    border: 0;
    outline: none;
    box-shadow: none;
    color: var(--fg);
  }
  .filter input::placeholder {
    color: var(--fg-subtle);
  }
  .filter button {
    display: inline-grid;
    place-items: center;
    color: var(--fg-muted);
  }
  .scroller {
    flex: 1;
    min-height: 0;
    overflow: auto;
    outline: none;
  }
  .scroller:focus-visible {
    box-shadow: inset 0 0 0 1px var(--accent);
  }
  .spacer {
    position: relative;
  }
  .window {
    will-change: transform;
  }
  .empty {
    display: grid;
    justify-items: center;
    gap: 6px;
    padding: 36px 20px;
    text-align: center;
    color: var(--fg-muted);
  }
  .empty p {
    margin: 0;
    max-width: 220px;
    line-height: 1.5;
  }
  .empty .title {
    color: var(--fg);
    font-weight: 600;
    margin-top: 4px;
  }
  .empty :global(.btn) {
    margin-top: 10px;
  }
  .nomatch {
    margin: 16px 14px;
    color: var(--fg-muted);
  }
</style>
