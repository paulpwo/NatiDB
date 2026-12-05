<script lang="ts">
  import Dialog from "./Dialog.svelte";
  let open = $state(false);
</script>

<button onclick={() => (open = true)}>Open</button>
<Dialog bind:open title="Harness">
  <label>First <input aria-label="First" /></label>
  {#snippet footer()}<button>Done</button>{/snippet}
</Dialog>
