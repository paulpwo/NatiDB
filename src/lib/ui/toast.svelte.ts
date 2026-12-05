/* App-wide toast queue. Components push messages; <ToastHost> renders them. */

export type ToastKind = "info" | "success" | "warning" | "error";

export interface ToastItem {
  id: number;
  kind: ToastKind;
  message: string;
}

class ToastState {
  items = $state<ToastItem[]>([]);
  #next = 1;

  push(kind: ToastKind, message: string, ms = kind === "error" ? 7000 : 3500): number {
    const id = this.#next++;
    this.items.push({ id, kind, message });
    if (ms > 0) setTimeout(() => this.dismiss(id), ms);
    return id;
  }

  info = (message: string) => this.push("info", message);
  success = (message: string) => this.push("success", message);
  warning = (message: string) => this.push("warning", message, 7000);
  error = (message: string) => this.push("error", message);

  dismiss(id: number): void {
    this.items = this.items.filter((t) => t.id !== id);
  }
}

export const toast = new ToastState();
