import { call } from "./invoke";
import type { HistoryEntry } from "./types";

/** Newest first. `query` is a case-insensitive substring filter on the SQL text. */
export const historyList = (connectionId: string, limit: number, query?: string) =>
  call<HistoryEntry[]>("history_list", query ? { connectionId, limit, query } : { connectionId, limit });

export const historyAdd = (entry: HistoryEntry) => call<void>("history_add", { entry });
