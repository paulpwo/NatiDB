/*
 * Execution queue per backend session. Tabs of one connection share one session (and its single
 * editor connection and cursor), so only one statement batch may run at a time.
 */

export type TicketState = "waiting" | "running" | "done" | "cancelled";

export class Ticket {
  state: TicketState = "waiting";
  /** Resolves true when it is this ticket's turn, false when it was cancelled while waiting. */
  readonly ready: Promise<boolean>;
  private settle!: (turn: boolean) => void;

  constructor(private readonly queue: ExecutionQueue) {
    this.ready = new Promise<boolean>((r) => (this.settle = r));
  }

  /** @internal */
  start(): void {
    this.state = "running";
    this.settle(true);
  }

  /** Removes the ticket while it still waits; false when it already started. */
  cancelQueued(): boolean {
    if (this.state !== "waiting") return false;
    this.queue.remove(this);
    this.state = "cancelled";
    this.settle(false);
    return true;
  }

  /** Gives the turn to the next ticket; harmless unless the ticket is running. */
  release(): void {
    if (this.state !== "running") return;
    this.state = "done";
    this.queue.next();
  }
}

export class ExecutionQueue {
  private active = false;
  private waiting: Ticket[] = [];

  enqueue(): Ticket {
    const ticket = new Ticket(this);
    if (this.active) {
      this.waiting.push(ticket);
    } else {
      this.active = true;
      ticket.start();
    }
    return ticket;
  }

  /** @internal */
  remove(ticket: Ticket): void {
    this.waiting = this.waiting.filter((t) => t !== ticket);
  }

  /** @internal */
  next(): void {
    const following = this.waiting.shift();
    if (following) following.start();
    else this.active = false;
  }
}

const queues = new Map<string, ExecutionQueue>();

export function queueFor(sessionId: string): ExecutionQueue {
  let q = queues.get(sessionId);
  if (!q) queues.set(sessionId, (q = new ExecutionQueue()));
  return q;
}
