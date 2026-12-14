<script lang="ts">
  import { FolderPlus, Plus } from "lucide-svelte";
  import { connectionDialog } from "../connections/dialog.svelte";
  import Navigator from "../navigator/Navigator.svelte";
  import { folderDialog } from "../navigator/nav-state.svelte";
  import { sessions } from "../state/sessions.svelte";
  import { IconButton } from "../ui";
</script>

<div class="sidebar">
  <header>
    <span class="title">Connections</span>
    <span class="count">{sessions.connections.length || ""}</span>
    <span class="grow"></span>
    <IconButton label="New folder" onclick={() => folderDialog.show("new")}><FolderPlus size={15} /></IconButton>
    <IconButton label="New connection" onclick={() => connectionDialog.openNew()}><Plus size={15} /></IconButton>
  </header>
  <Navigator />
</div>

<style>
  .sidebar {
    height: 100%;
    display: flex;
    flex-direction: column;
  }
  header {
    display: flex;
    align-items: center;
    gap: 8px;
    height: 42px;
    padding: 0 8px 0 14px;
    flex: none;
  }
  .title {
    font-size: var(--fs-xs);
    font-weight: 650;
    letter-spacing: 0.06em;
    text-transform: uppercase;
    color: var(--fg-muted);
  }
  .count {
    font-size: var(--fs-xs);
    color: var(--fg-subtle);
  }
  .grow {
    flex: 1;
  }
</style>
