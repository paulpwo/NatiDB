<script lang="ts">
  import { Lock, Palette } from "lucide-svelte";
  import { sessions } from "../state/sessions.svelte";
  import { workspace } from "../state/workspace.svelte";
  import { theme } from "../theme/theme.svelte";
  import { ENGINES } from "../connections/form";
  import { palette } from "./palette.svelte";

  // Read-only view of the session behind the active tab.
  const connection = $derived(sessions.connectionById(workspace.active?.connectionId));
  const session = $derived(sessions.sessionFor(connection?.id));
  const engine = $derived(connection ? ENGINES.find((e) => e.id === connection.engine)?.label : undefined);
</script>

{#if connection}
  <span class="item conn" title={connection.name}>
    <span class="dot" style:background={connection.color ?? "var(--fg-subtle)"}></span>
    <span class="strong">{connection.name}</span>
  </span>
  <span class="item">{engine}</span>
  <span class="item">{session ? "v" + session.serverVersion.replace(/^v/, "") : "Not connected"}</span>
  {#if connection.readOnly}<span class="item"><Lock size={11} /> Read-only</span>{/if}
{:else}
  <span class="item">Ready</span>
{/if}
<span class="spacer"></span>
<button type="button" class="item theme" onclick={() => palette.show("themes")} aria-label="Change theme">
  <Palette size={12} />
  {theme.active.name}
</button>
<kbd class="item hint">{navigator.platform.includes("Mac") ? "⌘" : "Ctrl+"}K</kbd>

<style>
  .item {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    white-space: nowrap;
  }
  .conn {
    min-width: 0;
  }
  .strong {
    color: var(--fg);
    font-weight: 550;
    overflow: hidden;
    text-overflow: ellipsis;
    max-width: 220px;
  }
  .dot {
    width: 8px;
    height: 8px;
    border-radius: 50%;
    flex: none;
  }
  .spacer {
    flex: 1;
  }
  .theme {
    height: 18px;
    padding: 0 6px;
    margin-right: -6px;
    border-radius: var(--radius-sm);
    color: var(--fg-muted);
  }
  .theme:hover {
    background: var(--bg-hover);
    color: var(--fg);
  }
  .hint {
    padding: 0 5px;
    height: 17px;
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-sm);
    font-family: var(--font-ui);
    font-size: var(--fs-xs);
    color: var(--fg-subtle);
  }
</style>
