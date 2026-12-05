<script lang="ts">
  import { Download } from "lucide-svelte";
  import { Button } from "../ui";
  import { updates } from "./updates";
  import type { UpdateService } from "./service.svelte";

  // Non-blocking card in the bottom-right corner. Nothing downloads until the user clicks the button.
  let { service = updates }: { service?: UpdateService } = $props();

  const mb = (n: number) => (n / 1024 / 1024).toFixed(1);
  let busy = $derived(service.phase === "downloading");
</script>

{#if service.promptOpen && service.info}
  <div class="card" role="dialog" aria-label="Update available" aria-live="polite">
    <header>
      <span class="ico"><Download size={16} /></span>
      <div class="head">
        <h2>NatiDB {service.info.version} is available</h2>
        <p class="sub">You have {service.info.currentVersion}</p>
      </div>
    </header>

    {#if service.phase === "available" || service.phase === "error"}
      {#if service.info.notes}<pre class="notes">{service.info.notes}</pre>{/if}
    {/if}

    {#if busy}
      <div class="progress" role="progressbar" aria-valuemin={0} aria-valuemax={100} aria-valuenow={service.percent ?? undefined} aria-label="Download progress">
        <div class="bar" class:indeterminate={service.percent === null} style:width={service.percent === null ? "40%" : `${service.percent}%`}></div>
      </div>
      <p class="sub">
        {#if service.percent !== null && service.total}
          {mb(service.downloaded)} / {mb(service.total)} MB · {service.percent}%
        {:else}
          {mb(service.downloaded)} MB downloaded
        {/if}
      </p>
    {/if}

    {#if service.phase === "error"}<p class="err" role="alert">{service.error}</p>{/if}
    {#if service.phase === "ready"}<p class="sub">The update is installed. Restart to start using it.</p>{/if}

    <footer>
      {#if service.phase === "available"}
        <Button variant="primary" onclick={() => void service.install()}>Download and install</Button>
        <Button onclick={() => service.later()}>Later</Button>
        <Button variant="ghost" onclick={() => service.skip()}>Skip this version</Button>
      {:else if service.phase === "downloading"}
        <Button variant="primary" disabled>Downloading…</Button>
      {:else if service.phase === "ready"}
        <Button variant="primary" onclick={() => void service.restart()}>Restart now</Button>
        <Button onclick={() => service.later()}>Later</Button>
      {:else if service.phase === "error"}
        <Button variant="primary" onclick={() => void (service.error?.startsWith("Could not restart") ? service.restart() : service.install())}>Retry</Button>
        <Button onclick={() => service.later()}>Later</Button>
      {/if}
    </footer>
  </div>
{/if}

<style>
  .card {
    position: fixed;
    right: 16px;
    bottom: 36px;
    z-index: 79;
    width: 360px;
    max-width: calc(100vw - 32px);
    display: flex;
    flex-direction: column;
    gap: 10px;
    padding: 14px;
    background: var(--bg-elevated);
    color: var(--fg);
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-lg);
    box-shadow: var(--shadow-lg);
  }
  header {
    display: flex;
    gap: 10px;
    align-items: flex-start;
  }
  .ico {
    display: inline-flex;
    margin-top: 2px;
    color: var(--accent);
  }
  h2 {
    margin: 0;
    font-size: var(--fs-md);
    font-weight: 600;
  }
  .sub {
    margin: 0;
    font-size: var(--fs-sm);
    color: var(--fg-muted);
  }
  .notes {
    margin: 0;
    max-height: 160px;
    overflow: auto;
    padding: 8px 10px;
    background: var(--bg-sunken);
    border: 1px solid var(--border);
    border-radius: var(--radius);
    font: inherit;
    font-size: var(--fs-sm);
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    user-select: text;
  }
  .progress {
    height: 6px;
    background: var(--bg-sunken);
    border-radius: 3px;
    overflow: hidden;
  }
  .bar {
    height: 100%;
    background: var(--accent);
    transition: width 0.15s var(--ease);
  }
  .bar.indeterminate {
    animation: slide 1.2s ease-in-out infinite;
  }
  @keyframes slide {
    0% { margin-left: -40%; }
    100% { margin-left: 100%; }
  }
  .err {
    margin: 0;
    font-size: var(--fs-sm);
    color: var(--danger);
    overflow-wrap: anywhere;
  }
  footer {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }
</style>
