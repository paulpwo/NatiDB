<script lang="ts">
  /* Editor tabs and their content. Inactive SQL and table tabs stay mounted (hidden) to keep editor and results state;
     hidden Redis tabs are unmounted so they run no listeners. */
  import { onMount, type Component } from "svelte";
  import { ownedByMenu } from "../menu";
  import { sessions } from "../state/sessions.svelte";
  import { workspace } from "../state/workspace.svelte";
  import SqlTab from "./SqlTab.svelte";
  import TabStrip from "./TabStrip.svelte";
  import TableViewer from "./TableViewer.svelte";
  import Welcome from "./Welcome.svelte";

  onMount(() => {
    // The shell may already have restored the tabs; only do it once.
    if (workspace.tabs.length === 0) void workspace.restore().catch((e) => console.warn("workspace: restore failed", e));
    const flush = () => void workspace.saveNow();
    window.addEventListener("beforeunload", flush);
    return () => window.removeEventListener("beforeunload", flush);
  });

  function newScript() {
    void workspace.openNewScript(workspace.active?.connectionId ?? null);
  }

  function onKey(e: KeyboardEvent) {
    // On desktop the menu owns Close Tab, New Script and Save; handling them here too would run them twice.
    if (ownedByMenu(e)) return;
    if (!(e.metaKey || e.ctrlKey) || e.altKey) return;
    const key = e.key.toLowerCase();
    if (key === "w" && workspace.active) {
      e.preventDefault();
      workspace.close(workspace.active.id);
    } else if (key === "t" && !e.shiftKey) {
      e.preventDefault();
      newScript();
    } else if (key === "s" && workspace.active) {
      e.preventDefault();
      void workspace.saveNow(workspace.active.id);
    }
  }

  // The Redis view loads on the first Redis tab.
  let Redis = $state<Component<{ connectionId: string }> | null>(null);
  $effect(() => {
    if (!Redis && workspace.tabs.some((t) => t.kind === "redis")) {
      void import("../redis/RedisView.svelte").then((m) => (Redis = m.default as unknown as Component<{ connectionId: string }>));
    }
  });

  const colorOf = (id: string | null) => sessions.connectionById(id)?.color;
</script>

<svelte:window onkeydown={onKey} />

<section class="workspace" aria-label="Workspace">
  {#if workspace.tabs.length > 0}
    <TabStrip onNew={newScript} />
    <div class="stage">
      {#each workspace.tabs as tab (tab.id)}
        <div
          class="tabpane"
          class:hidden={tab.id !== workspace.activeId}
          role="tabpanel"
          style:--conn-color={colorOf(tab.connectionId) ?? "transparent"}
        >
          {#if tab.kind === "sql"}
            <SqlTab {tab} />
          {:else if tab.kind === "table"}
            <TableViewer {tab} />
          {:else if tab.connectionId && Redis && tab.id === workspace.activeId}
            <!-- Unmounted while hidden: its key list listens to window resize and holds scan state in the session. -->
            <Redis connectionId={tab.connectionId} />
          {/if}
        </div>
      {/each}
    </div>
  {:else}
    <Welcome />
  {/if}
</section>

<style>
  .workspace {
    display: flex;
    flex-direction: column;
    height: 100%;
    min-height: 0;
    background: var(--bg);
  }
  .stage {
    flex: 1;
    min-height: 0;
    position: relative;
  }
  .tabpane {
    position: absolute;
    inset: 0;
  }
  .hidden {
    display: none;
  }
</style>
