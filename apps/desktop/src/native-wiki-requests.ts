/** One mounted Wiki. Bound concurrent reads, and keep the last pressed Save
 * behind an in-flight save of the same page so contention cannot reorder them. */
export function nativeWikiRequests(now = () => performance.now()) {
  type Job = { body: string; run: () => Promise<boolean>; result: Promise<boolean>; resolve: (v: boolean) => void; reject: (e: unknown) => void };
  type Lane = { current: Job; next?: Job };
  const lanes = new Map<string, Lane>();
  const reads = new Map<string, Promise<unknown>>();
  // A summary already contains every page body and incarnation. Keep at most one
  // per mount. Its key includes the native context, view generation and revision.
  // Local change events can be missed. A click never extends the five-second
  // window, so later navigation will revalidate even without a notification.
  let summary: { key: string; result: Promise<unknown>; until: number } | undefined;
  let generation = 0;
  let refresh: { pending: boolean; result: Promise<void> } | undefined;
  function retire() {
    generation++;
    summary = undefined;
    refresh = undefined;
    for (const lane of lanes.values()) lane.next?.reject(new Error("The selected Wiki changed."));
    lanes.clear();
    reads.clear();
  }
  async function drain(page: string, lane: Lane) {
    while (lanes.get(page) === lane) {
      const job = lane.current;
      try { job.resolve(await job.run()); } catch (e) { job.reject(e); }
      if (lanes.get(page) !== lane) return;
      if (!lane.next) { lanes.delete(page); return; }
      lane.current = lane.next;
      lane.next = undefined;
    }
  }
  return {
    retire,
    // Remote catch-up may invalidate dozens of pages while one slow native
    // read is outstanding. Only the visible, still-mounted pane earns a rerun.
    changed(visible: () => boolean, run: () => Promise<void>): Promise<void> {
      if (!visible()) return Promise.resolve();
      if (refresh) {
        refresh.pending = true;
        return refresh.result;
      }
      const job = { pending: true, result: Promise.resolve() };
      refresh = job;
      job.result = Promise.resolve().then(async () => {
        while (job === refresh && job.pending && visible()) {
          job.pending = false;
          await run();
        }
      }).finally(() => { if (refresh === job) refresh = undefined; });
      return job.result;
    },
    read<T>(key: string, run: () => Promise<T>, summaryMode?: "refresh" | "reuse",
      reusable: (result: T) => boolean = () => true): Promise<T> {
      const same = reads.get(key);
      if (same) return same as Promise<T>;
      if (summaryMode === "reuse" && summary?.key === key && now() < summary.until) return summary.result as Promise<T>;
      if (reads.size >= 16) return Promise.reject(new Error("Too many Wiki pages are opening."));
      const start = generation;
      const job = run().finally(() => { if (start === generation && reads.get(key) === job) reads.delete(key); });
      if (summaryMode) {
        const entry = { key, result: job, until: 0 };
        summary = entry;
        const forget = () => { if (summary === entry) summary = undefined; };
        void job.then(value => {
          if (reusable(value)) entry.until = now() + 5_000;
          else forget();
        }, forget);
      }
      reads.set(key, job);
      return job;
    },
    save(page: string, body: string, run: () => Promise<boolean>): Promise<boolean> {
      const lane = lanes.get(page);
      const last = lane?.next ?? lane?.current;
      if (last?.body === body) return last.result;
      if (!lane && lanes.size >= 16) return Promise.reject(new Error("Too many Wiki edits are saving."));
      let resolve!: Job["resolve"], reject!: Job["reject"];
      const result = new Promise<boolean>((yes, no) => { resolve = yes; reject = no; });
      const job = { body, run, result, resolve, reject };
      if (lane) {
        lane.next?.reject(new Error("A newer Wiki save replaced this one."));
        lane.next = job;
      } else {
        const active = { current: job };
        lanes.set(page, active);
        void drain(page, active);
      }
      return result;
    },
  };
}


/** A transient membership/readback conflict can follow a durable local save.
 * Call the exact captured request until it settles or its owning view retires. */
export async function retryWorkspaceRequest<T>(
  current: () => boolean, request: () => Promise<T>,
  wait: (delay: number) => Promise<void> = delay => new Promise(resolve => setTimeout(resolve, delay)),
): Promise<T> {
  let delay = 50;
  while (current()) {
    try {
      const result = await request();
      if (current()) return result;
      break;
    } catch (failure) {
      if (!current()) break;
      const detail = String(failure);
      if (!detail.includes("Chat membership is busy.") &&
          !detail.includes("The workspace view changed while the request was finishing.")) throw failure;
      await wait(delay);
      delay = Math.min(1500, delay * 2);
    }
  }
  throw new Error("The selected workspace changed.");
}
