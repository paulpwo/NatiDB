<script lang="ts">
  /* Small colored label for a Redis key type. Colors come from the theme's syntax tokens. */
  let { kind }: { kind: string } = $props();

  const COLORS: Record<string, string> = {
    string: "var(--syn-string)",
    hash: "var(--syn-function)",
    list: "var(--syn-keyword)",
    set: "var(--syn-type)",
    zset: "var(--syn-number)",
    stream: "var(--syn-operator)",
  };
  const color = $derived(COLORS[kind] ?? "var(--fg-muted)");
</script>

<span class="badge" style:--badge={color}>{kind}</span>

<style>
  .badge {
    display: inline-block;
    min-width: 44px;
    padding: 1px 6px;
    border-radius: 4px;
    font-size: 10.5px;
    font-weight: 600;
    letter-spacing: 0.02em;
    text-align: center;
    line-height: 16px;
    color: var(--badge);
    background: color-mix(in srgb, var(--badge) 14%, transparent);
  }
</style>
