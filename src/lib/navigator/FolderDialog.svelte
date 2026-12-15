<script lang="ts">
  import { untrack } from "svelte";
  import { Button, ColorSwatchPicker, Dialog, Input, Select } from "../ui";
  import { sessions } from "../state/sessions.svelte";
  import { settings } from "../settings/settings.svelte";
  import { folderDialog, navigator } from "./nav-state.svelte";

  const ROOT = "";
  const NEW = "\u0000new";

  let name = $state("");
  let color = $state<string | null>(null);
  let target = $state(ROOT);
  let error = $state("");
  let busy = $state(false);
  // Bumped on every open so the swatch picker re-reads its initial color.
  let epoch = $state(0);

  const mode = $derived(folderDialog.mode);
  const title = $derived(
    mode === "new" ? "New folder" : mode === "rename" ? "Rename folder" : mode === "color" ? "Folder color" : "Move to folder",
  );
  const submitLabel = $derived(mode === "new" ? "Create" : mode === "rename" ? "Rename" : mode === "color" ? "Save" : "Move");
  const options = $derived([
    { value: ROOT, label: "No folder (root)" },
    ...navigator.folderNames().map((f) => ({ value: f, label: f })),
    { value: NEW, label: "New folder…" },
  ]);

  // Reset the form whenever the dialog opens. Only `open` is tracked: the reset writes state
  // (epoch, name, color) that would otherwise re-run this effect in a loop and break the form.
  $effect(() => {
    if (!folderDialog.open) return;
    untrack(() => {
      epoch++;
      error = "";
      busy = false;
      color = null;
      name = mode === "rename" ? folderDialog.folder : "";
      if (mode === "color") color = settings.values.navFolders.find((f) => f.name === folderDialog.folder)?.color ?? null;
      if (mode === "move") target = sessions.connectionById(folderDialog.connectionId)?.folder ?? ROOT;
    });
  });

  async function submit(e?: Event) {
    e?.preventDefault();
    if (busy) return;
    busy = true;
    let result: string | null = null;
    if (mode === "new") result = navigator.createFolder(name, color);
    else if (mode === "rename") result = await navigator.renameFolder(folderDialog.folder, name);
    else if (mode === "color") navigator.setFolderColor(folderDialog.folder, color);
    else if (target === NEW) {
      result = navigator.createFolder(name, color);
      if (!result) await navigator.moveConnection(folderDialog.connectionId, name.trim());
    } else await navigator.moveConnection(folderDialog.connectionId, target === ROOT ? null : target);
    busy = false;
    if (result) error = result;
    else folderDialog.open = false;
  }
</script>

<Dialog bind:open={folderDialog.open} {title} width={380}>
  <form id="folder-form" class="form" onsubmit={submit}>
    {#if mode === "color"}
      <p class="hint">Color for <strong>{folderDialog.folder}</strong>.</p>
      {#key epoch}<ColorSwatchPicker bind:value={color} label="Folder color" />{/key}
    {:else if mode === "move"}
      <Select label="Folder" bind:value={target} {options} />
    {/if}
    {#if mode === "new" || mode === "rename" || (mode === "move" && target === NEW)}
      <Input label="Folder name" bind:value={name} error={error || undefined} placeholder="Folder name" autocomplete="off" />
    {/if}
    {#if mode === "new" || (mode === "move" && target === NEW)}
      {#key epoch}<ColorSwatchPicker bind:value={color} label="Color (optional)" />{/key}
    {/if}
    {#if error && mode !== "new" && mode !== "rename" && !(mode === "move" && target === NEW)}
      <p class="error" role="alert">{error}</p>
    {/if}
  </form>
  {#snippet footer()}
    <span class="spacer"></span>
    <Button variant="ghost" onclick={() => (folderDialog.open = false)}>Cancel</Button>
    <Button variant="primary" type="submit" form="folder-form" disabled={busy}>{submitLabel}</Button>
  {/snippet}
</Dialog>

<style>
  .form {
    display: flex;
    flex-direction: column;
    gap: 14px;
  }
  .spacer {
    flex: 1;
  }
  .hint {
    margin: 0;
    color: var(--fg-muted);
  }
  .hint strong {
    color: var(--fg);
  }
  .error {
    margin: 0;
    color: var(--danger);
    font-size: var(--fs-sm);
  }
</style>
