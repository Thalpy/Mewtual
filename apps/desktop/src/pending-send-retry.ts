/** One session-scoped wake for unresolved sealed intents, never one timer per message. */
export const PENDING_RETRY_INITIAL_MS = 5_000;
export const PENDING_RETRY_MAX_MS = 60_000;

export type RetryClock = {
  setTimeout(callback: () => void, delay: number): unknown;
  clearTimeout(handle: unknown): void;
};

const browserClock: RetryClock = {
  setTimeout: (callback, delay) => setTimeout(callback, delay),
  clearTimeout: handle => clearTimeout(handle as ReturnType<typeof setTimeout>),
};

export class PendingSendRetry {
  private run: (session: number) => Promise<void>;
  private clock: RetryClock;
  private session: number | null = null;
  private generation = 0;
  private hasWork = false;
  private busy = false;
  private running = false;
  private readerActive = false;
  private expired = false;

  /** A reader may finish its IPC, but should yield before another selection. */
  get due(): boolean { return this.expired; }
  private timer: unknown;
  private delay = PENDING_RETRY_INITIAL_MS;

  constructor(run: (session: number) => Promise<void>, clock: RetryClock = browserClock) {
    this.run = run;
    this.clock = clock;
  }

  /** Foreground work restarts the quiet period as before. Chat V2 readers
   * only block admission: a stream of receipts must not reset the deadline.
   * Releasing the reader can start a due pass synchronously. */
  update(session: number | null, hasWork: boolean, busy: boolean, readerActive = false): void {
    if (session !== this.session) {
      this.cancel();
      this.session = session;
    }
    this.hasWork = hasWork;
    this.busy = busy;
    this.readerActive = readerActive;
    if (!hasWork) this.delay = PENDING_RETRY_INITIAL_MS;
    if (session === null || !hasWork || busy) this.clearTimer();
    else if (this.expired) this.dispatch();
    else this.arm();
  }

  /** Invalidate callbacks already queued by the host as well as the outstanding timer. */
  cancel(): void {
    this.generation++;
    this.clearTimer();
    this.session = null;
    this.hasWork = false;
    this.busy = false;
    this.readerActive = false;
    this.running = false;
    this.delay = PENDING_RETRY_INITIAL_MS;
  }

  private clearTimer(): void {
    this.expired = false;
    if (this.timer !== undefined) this.clock.clearTimeout(this.timer);
    this.timer = undefined;
  }

  private arm(): void {
    if (this.timer !== undefined || this.running || this.session === null || !this.hasWork || this.busy) return;
    const generation = this.generation;
    const handle = this.clock.setTimeout(() => {
      if (generation !== this.generation || this.timer !== handle) return;
      this.timer = undefined;
      this.expired = true;
      this.dispatch();
    }, this.delay);
    this.timer = handle;
  }

  private dispatch(): void {
    if (this.readerActive || this.session === null || !this.hasWork || this.busy || this.running) return;
    const generation = this.generation;
    this.expired = false;
    this.running = true;
    // Only a real pass advances backoff. Expiry during a read neither
    // consumes the attempt nor schedules another timer while waiting.
    void this.run(this.session).catch(() => {}).finally(() => {
      if (generation !== this.generation) return;
      this.running = false;
      this.delay = this.hasWork ? Math.min(this.delay * 2, PENDING_RETRY_MAX_MS) : PENDING_RETRY_INITIAL_MS;
      this.arm();
    });
  }
}
