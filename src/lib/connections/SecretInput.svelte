<script lang="ts">
  import { KeyRound } from "lucide-svelte";
  import { Button, Input } from "../ui";
  import type { SecretField } from "./form";

  // Write-only secret. A stored secret is never shown: the field says it is in the keychain,
  // typing replaces it and "Remove" deletes it (SecretsInput: omitted keeps, "" deletes).
  let { field = $bindable(), label, saved }: { field: SecretField; label: string; saved: boolean } = $props();

  const hasStored = $derived(saved && !field.clear);
</script>

<div class="secret">
  <Input
    {label}
    type="password"
    autocomplete="off"
    bind:value={field.value}
    oninput={() => ((field.touched = true), (field.clear = false))}
    placeholder={hasStored ? "Unchanged" : field.clear ? "Will be removed on save" : "Not set"}
  >
    {#snippet leading()}
      {#if hasStored}<span class="badge" title="Saved in the OS keychain"><KeyRound size={13} /></span>{/if}
    {/snippet}
    {#snippet trailing()}
      {#if saved && !field.clear}
        <Button size="sm" variant="ghost" onclick={() => ((field.clear = true), (field.value = ""), (field.touched = true))}>Remove</Button>
      {:else if field.clear}
        <Button size="sm" variant="ghost" onclick={() => ((field.clear = false), (field.touched = false))}>Undo</Button>
      {/if}
    {/snippet}
  </Input>
  {#if hasStored}
    <span class="note"><KeyRound size={11} /> Saved in keychain</span>
  {/if}
</div>

<style>
  .secret {
    display: flex;
    flex-direction: column;
    gap: 3px;
  }
  .badge {
    display: inline-flex;
    color: var(--success);
    padding-left: 6px;
  }
  .note {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    font-size: var(--fs-xs);
    color: var(--success);
  }
</style>
