<script lang="ts">
  import { CircleAlert, CircleCheck, Info, TriangleAlert, X } from "lucide-svelte";
  import { toast } from "./toast.svelte";
</script>

<div class="host" aria-live="polite" aria-atomic="false">
  {#each toast.items as t (t.id)}
    <div class="toast {t.kind}" role={t.kind === "error" ? "alert" : "status"}>
      <span class="ico">
        {#if t.kind === "error"}<CircleAlert size={16} />{:else if t.kind === "warning"}<TriangleAlert size={16} />{:else if t.kind === "success"}<CircleCheck size={16} />{:else}<Info size={16} />{/if}
      </span>
      <span class="msg">{t.message}</span>
      <button type="button" aria-label="Dismiss" onclick={() => toast.dismiss(t.id)}><X size={13} /></button>
    </div>
  {/each}
</div>

<style>
  .host {
    position: fixed;
    right: 16px;
    bottom: 36px;
    z-index: 80;
    display: flex;
    flex-direction: column;
    gap: 8px;
    max-width: 380px;
    pointer-events: none;
  }
  .toast {
    pointer-events: auto;
    display: flex;
    align-items: flex-start;
    gap: 10px;
    padding: 10px 10px 10px 12px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-lg);
    box-shadow: var(--shadow);
    animation: in 0.18s var(--ease);
    user-select: text;
  }
  .ico {
    display: inline-flex;
    margin-top: 1px;
    color: var(--accent);
  }
  .error .ico {
    color: var(--danger);
  }
  .warning .ico {
    color: var(--warning);
  }
  .success .ico {
    color: var(--success);
  }
  .msg {
    flex: 1;
    min-width: 0;
    overflow-wrap: anywhere;
  }
  button {
    display: inline-grid;
    place-items: center;
    width: 20px;
    height: 20px;
    border-radius: var(--radius-sm);
    color: var(--fg-muted);
  }
  button:hover {
    background: var(--bg-hover);
    color: var(--fg);
  }
  @keyframes in {
    from {
      opacity: 0;
      transform: translateY(8px);
    }
  }
  @media (prefers-reduced-motion: reduce) {
    .toast {
      animation: none;
    }
  }
</style>
