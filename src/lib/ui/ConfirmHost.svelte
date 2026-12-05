<script lang="ts">
  import Button from "./Button.svelte";
  import Dialog from "./Dialog.svelte";
  import { confirmState } from "./confirm.svelte";

  let open = $state(false);
  $effect(() => {
    open = confirmState.request !== null;
  });
</script>

<Dialog bind:open title={confirmState.request?.title ?? ""} width={400} onclose={() => confirmState.answer(false)} initialFocus="[data-cancel]">
  <p>{confirmState.request?.message}</p>
  {#snippet footer()}
    <span class="grow"></span>
    <Button data-cancel onclick={() => confirmState.answer(false)}>Cancel</Button>
    <Button variant={confirmState.request?.danger ? "danger" : "primary"} onclick={() => confirmState.answer(true)}>
      {confirmState.request?.confirmLabel ?? "Confirm"}
    </Button>
  {/snippet}
</Dialog>

<style>
  p {
    margin: 0;
    color: var(--fg-muted);
    line-height: 1.55;
  }
  .grow {
    flex: 1;
  }
</style>
