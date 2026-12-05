/* Promise-based confirmation: `await confirmAsk({...})` resolves true on confirm. */

export interface ConfirmRequest {
  title: string;
  message: string;
  confirmLabel?: string;
  danger?: boolean;
}

class ConfirmState {
  request = $state<ConfirmRequest | null>(null);
  #resolve: ((ok: boolean) => void) | null = null;

  ask(request: ConfirmRequest): Promise<boolean> {
    this.#resolve?.(false);
    this.request = request;
    return new Promise((resolve) => (this.#resolve = resolve));
  }

  answer(ok: boolean): void {
    this.#resolve?.(ok);
    this.#resolve = null;
    this.request = null;
  }
}

export const confirmState = new ConfirmState();
export const confirmAsk = (request: ConfirmRequest) => confirmState.ask(request);
