import { invoke } from "@tauri-apps/api/core";
import type { AppError } from "./types";

/** Typed wrapper over Tauri's invoke; rejections are always AppError. */
export async function call<T>(command: string, args?: Record<string, unknown>): Promise<T> {
  try {
    return await invoke<T>(command, args);
  } catch (e) {
    throw toAppError(e);
  }
}

export function toAppError(e: unknown): AppError {
  if (e && typeof e === "object" && "code" in e && "message" in e) return e as AppError;
  return { code: "other", message: String(e) };
}
