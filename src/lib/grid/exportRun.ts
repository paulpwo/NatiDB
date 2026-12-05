/*
 * Export flow: the native save dialog (in Rust) yields a handle, rows are serialized in chunks
 * and appended to the file as they arrive, so memory stays flat however large the result is.
 */
import type { ExportHandle } from "../api/types";
import { csvHeader, csvRows, JsonArrayWriter } from "./exporters";
import type { ExportableSource } from "./gridSource";

export type ExportFormat = "csv" | "json";

export const EXPORT_CHUNK_ROWS = 5000;

export interface ExportDeps {
  begin: (defaultName: string, format: ExportFormat) => Promise<ExportHandle | null>;
  append: (id: string, chunk: string) => Promise<void>;
  finish: (id: string) => Promise<void>;
  abort: (id: string) => Promise<void>;
  onProgress?: (exported: number) => void;
  /** Polled between chunks; true stops the export and deletes the partial file. */
  isCancelled?: () => boolean;
  chunkRows?: number;
}

export type ExportOutcome =
  | { status: "cancelled" }
  | { status: "done"; path: string; rows: number; truncated: boolean };

/** Exports every row of the source. Resolves "cancelled" when the dialog or the export was cancelled. */
export async function exportResult(
  source: ExportableSource,
  format: ExportFormat,
  deps: ExportDeps,
): Promise<ExportOutcome> {
  const handle = await deps.begin(`result.${format}`, format);
  if (!handle) return { status: "cancelled" };
  const chunkRows = deps.chunkRows ?? EXPORT_CHUNK_ROWS;
  const json = format === "json" ? new JsonArrayWriter(source.columns) : null;
  let exported = 0;
  let truncated = false;
  try {
    if (!json) await deps.append(handle.id, csvHeader(source.columns));
    let pending: ExportableSource["rows"] = [];
    const flush = async () => {
      if (pending.length === 0) return;
      const rows = pending;
      pending = [];
      await deps.append(handle.id, json ? json.chunk(rows) : csvRows(rows));
      exported += rows.length;
      deps.onProgress?.(exported);
    };
    for await (const batch of source.exportBatches(chunkRows)) {
      if (deps.isCancelled?.()) throw new CancelledExport();
      truncated ||= batch.truncated;
      for (const row of batch.rows) {
        pending.push(row);
        if (pending.length >= chunkRows) await flush();
      }
    }
    if (deps.isCancelled?.()) throw new CancelledExport();
    await flush();
    if (json) await deps.append(handle.id, json.end());
    await deps.finish(handle.id);
    return { status: "done", path: handle.path, rows: exported, truncated };
  } catch (e) {
    await deps.abort(handle.id).catch(() => {});
    if (e instanceof CancelledExport) return { status: "cancelled" };
    throw e;
  }
}

class CancelledExport extends Error {}
