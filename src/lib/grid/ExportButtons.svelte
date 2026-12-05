<script lang="ts">
  /* Export dropdown (CSV / JSON) of a result or table: streams to a file chosen in the native dialog. */
  import { Download } from "lucide-svelte";
  import { exportAbort, exportAppend, exportBegin, exportFinish } from "../api/files";
  import { toAppError } from "../api/invoke";
  import DropdownMenu from "../ui/DropdownMenu.svelte";
  import { toast } from "../ui/toast.svelte";
  import { exportResult, type ExportFormat } from "./exportRun";
  import type { ExportableSource } from "./gridSource";

  let { source }: { source: ExportableSource } = $props();

  let exported = $state<number | null>(null);
  let cancelRequested = false;
  let error = $state<string | null>(null);
  const busy = $derived(exported !== null);

  async function run(format: ExportFormat) {
    error = null;
    cancelRequested = false;
    exported = 0;
    try {
      const out = await exportResult(source, format, {
        begin: exportBegin,
        append: exportAppend,
        finish: exportFinish,
        abort: exportAbort,
        onProgress: (n) => (exported = n),
        isCancelled: () => cancelRequested,
      });
      if (out.status === "done") {
        const cut = out.truncated ? " Some values were cut at 64 KiB in the file." : "";
        toast.push("info", `Exported ${out.rows.toLocaleString()} rows to ${out.path}.${cut}`, out.truncated ? 10000 : 5000);
      }
    } catch (e) {
      error = e instanceof Error ? e.message : toAppError(e).message;
    } finally {
      exported = null;
    }
  }
</script>

{#if busy}
  <span class="muted" role="status">Exporting… {exported?.toLocaleString()} rows</span>
  <button type="button" class="btn" onclick={() => (cancelRequested = true)}>Cancel export</button>
{/if}
{#if error}<span class="warn" title={error}>Export failed: {error}</span>{/if}
<DropdownMenu
  label="Export data"
  disabled={busy}
  items={[
    { value: "csv", label: "CSV" },
    { value: "json", label: "JSON" },
  ]}
  onselect={(v) => void run(v as ExportFormat)}
>
  <Download size={15} /><span class="txt">Export</span>
</DropdownMenu>

<style>
  .btn {
    padding: 2px 10px;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    color: var(--fg);
    font-size: var(--fs-sm);
  }
  .btn:hover:not(:disabled) {
    background: var(--bg-hover);
  }
  .txt {
    font-size: var(--fs-sm);
  }
  .warn {
    color: var(--warning);
    font-size: var(--fs-sm);
  }
  .muted {
    color: var(--fg-muted);
    font-size: var(--fs-sm);
  }
</style>
