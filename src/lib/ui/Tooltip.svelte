<script lang="ts">
  import type { Snippet } from "svelte";

  // Hover/focus label shown after a short delay. The wrapped control keeps its own aria-label.
  let { text, placement = "bottom", children }: { text: string; placement?: "bottom" | "top" | "right"; children: Snippet } = $props();

  let visible = $state(false);
  let timer: ReturnType<typeof setTimeout> | undefined;

  function show() {
    clearTimeout(timer);
    timer = setTimeout(() => (visible = true), 450);
  }
  function hide() {
    clearTimeout(timer);
    visible = false;
  }
</script>

<span class="wrap" role="presentation" onmouseenter={show} onmouseleave={hide} onfocusin={show} onfocusout={hide}>
  {@render children()}
  {#if visible}
    <span class="tip {placement}" role="tooltip">{text}</span>
  {/if}
</span>

<style>
  .wrap {
    position: relative;
    display: inline-flex;
  }
  .tip {
    position: absolute;
    z-index: 60;
    padding: 4px 8px;
    border-radius: var(--radius-sm);
    background: var(--fg);
    color: var(--bg);
    font-size: var(--fs-xs);
    font-weight: 500;
    white-space: nowrap;
    pointer-events: none;
    box-shadow: var(--shadow-sm);
  }
  .bottom {
    top: calc(100% + 6px);
    left: 50%;
    transform: translateX(-50%);
  }
  .top {
    bottom: calc(100% + 6px);
    left: 50%;
    transform: translateX(-50%);
  }
  .right {
    left: calc(100% + 6px);
    top: 50%;
    transform: translateY(-50%);
  }
</style>
