/* What the grid and the export flow need from a set of rows, however it is fetched. */
import type { Cell, Column } from "../api/types";

export interface GridSource {
  readonly columns: Column[];
  /** Loaded rows; appended in place, `version` tells readers when. */
  readonly rows: Cell[][];
  readonly count: number;
  readonly version: number;
  readonly done: boolean;
  readonly loading: boolean;
  /** True when a value over 64 KiB was cut in any loaded page. */
  readonly truncated: boolean;
  readonly error: string | null;
  loadMore(): Promise<void>;
  /** Loads every remaining page. */
  loadAll(): Promise<void>;
}

export interface ExportBatch {
  rows: Cell[][];
  /** True when a value in this batch was cut at 64 KiB. */
  truncated: boolean;
}

/** A source that can stream every row (loaded ones first) without growing the grid's rows. */
export interface ExportableSource extends GridSource {
  exportBatches(maxRows: number): AsyncGenerator<ExportBatch>;
}
