<script lang="ts">
  import { FolderOpen } from "lucide-svelte";
  import { Input, IconButton } from "../ui";
  import { pickFile } from "./pick";

  let {
    value = $bindable<string | null>(null),
    label,
    placeholder = "No file chosen",
    error,
    title = "Choose a file",
  }: { value?: string | null; label: string; placeholder?: string; error?: string; title?: string } = $props();

  let text = $state(value ?? "");
  $effect(() => {
    text = value ?? "";
  });

  async function browse() {
    const path = await pickFile(title);
    if (path) value = path;
  }
</script>

<Input {label} {placeholder} {error} bind:value={text} oninput={() => (value = text.trim() === "" ? null : text)}>
  {#snippet trailing()}
    <IconButton label="Browse for {label.toLowerCase()}" size="sm" onclick={browse}><FolderOpen size={14} /></IconButton>
  {/snippet}
</Input>
