<script lang="ts">
  /* Empty state: recent scripts and the two ways to start. */
  import { onMount } from "svelte";
  import { toAppError } from "../api/invoke";
  import { listRecentScripts } from "../api/files";
  import type { ScriptFile } from "../api/types";
  import { sessions } from "../state/sessions.svelte";
  import { workspace } from "../state/workspace.svelte";
  import { pickExternalScript } from "../api/files";

  let recent = $state<ScriptFile[]>([]);
  let error = $state<string | null>(null);

  onMount(() => {
    listRecentScripts(8).then(
      (r) => (recent = r),
      () => (recent = []),
    );
  });

  async function guarded(task: () => Promise<void>) {
    error = null;
    try {
      await task();
    } catch (e) {
      error = e instanceof Error ? e.message : toAppError(e).message;
    }
  }

  const openFile = () =>
    guarded(async () => {
      const file = await pickExternalScript();
      if (!file) return;
      await workspace.openScript(file.path, file.connectionId);
    });

  function ago(iso: string): string {
    const s = Math.max(0, (Date.now() - Date.parse(iso)) / 1000);
    if (s < 60) return "just now";
    if (s < 3600) return `${Math.floor(s / 60)} min ago`;
    if (s < 86400) return `${Math.floor(s / 3600)} h ago`;
    return `${Math.floor(s / 86400)} d ago`;
  }
</script>

<section class="welcome" aria-label="Workspace">
  <h1>NatiDB</h1>
  <p class="lead">Open a connection to start.</p>
  <div class="actions">
    <button class="btn primary" onclick={() => guarded(() => workspace.openNewScript(null))}>New script</button>
    <button class="btn" onclick={openFile}>Open file…</button>
  </div>
  {#if error}<p class="err" role="alert">{error}</p>{/if}
  {#if recent.length > 0}
    <h2>Recent scripts</h2>
    <ul>
      {#each recent as f (f.path)}
        {@const conn = sessions.connectionById(f.connectionId)}
        <li>
          <button class="item" onclick={() => guarded(() => workspace.openScript(f.path, f.connectionId))} title={f.path}>
            <span class="dot" style:background={conn?.color ?? "var(--border)"}></span>
            <span class="name">{f.name.replace(/\.sql$/i, "")}</span>
            <span class="meta">{conn?.name ?? "No connection"}</span>
            <span class="when">{ago(f.modifiedAt)}</span>
          </button>
        </li>
      {/each}
    </ul>
  {/if}
</section>

<style>
  .welcome {
    height: 100%;
    overflow: auto;
    display: flex;
    flex-direction: column;
    align-items: center;
    padding: 12vh 24px 24px;
  }
  h1 {
    margin: 0;
    font-size: 24px;
    font-weight: 650;
    letter-spacing: -0.01em;
  }
  .lead {
    margin: 4px 0 18px;
    color: var(--fg-muted);
  }
  .actions {
    display: flex;
    gap: 8px;
  }
  .btn {
    height: 30px;
    padding: 0 16px;
    border: 1px solid var(--border);
    border-radius: var(--radius);
  }
  .btn:hover {
    background: color-mix(in srgb, var(--fg) 8%, transparent);
  }
  .btn.primary {
    background: var(--accent);
    border-color: var(--accent);
    color: var(--accent-fg);
    font-weight: 600;
  }
  .err {
    color: var(--danger);
  }
  h2 {
    align-self: stretch;
    max-width: 560px;
    margin: 32px auto 8px;
    width: 100%;
    font-size: 11px;
    font-weight: 650;
    letter-spacing: 0.06em;
    text-transform: uppercase;
    color: var(--fg-muted);
  }
  ul {
    list-style: none;
    margin: 0;
    padding: 0;
    width: 100%;
    max-width: 560px;
  }
  .item {
    width: 100%;
    display: grid;
    grid-template-columns: 10px 1fr auto auto;
    align-items: center;
    gap: 12px;
    padding: 7px 10px;
    border-radius: var(--radius);
    text-align: left;
  }
  .item:hover {
    background: color-mix(in srgb, var(--fg) 7%, transparent);
  }
  .dot {
    width: 8px;
    height: 8px;
    border-radius: 50%;
  }
  .name {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .meta,
  .when {
    color: var(--fg-muted);
    font-size: 12px;
  }
</style>
