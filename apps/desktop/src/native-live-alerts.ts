import { decodeNativeReceivedNotice, isNativeHistoryBusy, type NativeReceived, type NativeReceivedTarget } from "./native-text-history.ts";

type Target = NativeReceivedTarget & { action: string };
export type AlertKind = "mention" | "message";
type Options = {
  current: (target: Target) => boolean;
  classify: (target: Target) => Promise<AlertKind | null>;
  enabled: (kind: AlertKind, target: Target) => boolean;
  play: (kind: AlertKind, target: Target) => void;
};

const READ_INTERVAL = 250;
const SOUND_WINDOW = 750;
const MAX_AGE = 5_000;
const MAX_LANES = 8;
const MAX_QUEUED = 4;
const MAX_READS = 2;
const MAX_RETRIES = 2;

type Job = { target: Target; options: Options; expires: number; retries: number };
type Lane = {
  queue: Job[];
  reading?: Job;
  readAfter: number;
  ordinary?: { job: Job; at: number };
  lastSound?: { kind: AlertKind; until: number };
};

function transient(failure: unknown) {
  const message = failure instanceof Error ? failure.message : failure;
  return isNativeHistoryBusy(failure) || message === "Chat membership is busy. Retry the request."
    || message === "The workspace view changed while the request was finishing.";
}

/** Live hints carry no presentation. Pace scoped reads per admission and retain a short
 * window for a classified mention to take priority over an ordinary cue. */
export class NativeLiveAlerts {
  private readonly seen = new Set<string>();
  private readonly lanes = new Map<string, Lane>();
  private reads = 0;
  private timer: ReturnType<typeof setTimeout> | undefined;
  private disposed = false;
  private readonly now: () => number;

  constructor(now = () => performance.now()) {
    this.now = now;
  }

  dispose() {
    this.disposed = true;
    clearTimeout(this.timer);
    this.lanes.clear();
    this.seen.clear();
  }

  receive(payload: unknown, options: Options) {
    let notice: NativeReceivedTarget;
    try { notice = decodeNativeReceivedNotice(payload); } catch { return; }
    if (this.disposed || !notice.action) return;
    const target = { ...notice, action: notice.action };
    if (this.seen.has(this.key(target)) || !options.current(target)) return;
    let lane = this.lanes.get(target.context);
    if (!lane) {
      if (this.lanes.size >= MAX_LANES) return;
      lane = { queue: [], readAfter: 0 };
      this.lanes.set(target.context, lane);
    }
    // Capacity, cooldown and in-flight deduplication are separate from replay protection.
    // Ineligible, expired and saturated hints never claim a completed action.
    if (lane.queue.length + Number(!!lane.reading) >= MAX_QUEUED || lane.reading?.target.action === target.action
      || lane.queue.some(job => job.target.action === target.action)) return;
    lane.queue.push({ target, options, expires: this.now() + MAX_AGE, retries: 0 });
    this.pump();
  }

  private key(target: Target) {
    return target.context + ":" + target.action;
  }

  private live(job: Job, now: number) {
    return !this.disposed && now < job.expires && job.options.current(job.target);
  }

  private play(lane: Lane, job: Job, kind: AlertKind, now: number) {
    const last = lane.lastSound;
    // Allow a mention discovered after the ordinary cue has already played to
    // supersede it. Repeated mentions and ordinary traffic still coalesce.
    if (last && now < last.until && (kind === "message" || last.kind === "mention")) return;
    if (!this.live(job, now) || !job.options.enabled(kind, job.target)) return;
    lane.lastSound = { kind, until: now + SOUND_WINDOW };
    job.options.play(kind, job.target);
  }

  private pump() {
    clearTimeout(this.timer);
    if (this.disposed) return;
    const now = this.now();
    let wake = Infinity;
    const ready: {lane: Lane; job: Job}[] = [];
    for (const [context, lane] of this.lanes) {
      lane.queue = lane.queue.filter(job => this.live(job, now));
      for (const job of lane.queue) wake = Math.min(wake, job.expires);
      if (lane.ordinary) {
        if (!this.live(lane.ordinary.job, now)) lane.ordinary = undefined;
        else if (lane.ordinary.at <= now) {
          this.play(lane, lane.ordinary.job, "message", now);
          lane.ordinary = undefined;
        } else wake = Math.min(wake, lane.ordinary.at);
      }
      const next = lane.queue[0];
      if (next && !lane.reading) {
        if (lane.readAfter <= now) ready.push({lane, job: next});
        else wake = Math.min(wake, lane.readAfter);
      }
      if (!lane.reading && !lane.queue.length && !lane.ordinary) {
        const until = Math.max(lane.readAfter, lane.lastSound?.until ?? 0);
        if (until <= now) this.lanes.delete(context);
        else wake = Math.min(wake, until);
      }
    }
    // A busy group can fill its own lane without overtaking other groups' older hints.
    ready.sort((a, b) => a.job.expires - b.job.expires);
    for (const {lane, job} of ready.slice(0, MAX_READS - this.reads)) {
      lane.queue.shift();
      lane.reading = job;
      lane.readAfter = now + READ_INTERVAL;
      this.reads++;
      void this.read(lane, job);
    }
    if (wake !== Infinity) this.timer = setTimeout(() => this.pump(), wake - now);
  }

  private async read(lane: Lane, job: Job) {
    const { target, options } = job;
    try {
      const kind = await Promise.resolve().then(() => this.live(job, this.now()) ? options.classify(target) : null);
      const now = this.now();
      if (!this.live(job, now)) return;
      this.seen.add(this.key(target));
      if (this.seen.size > 256) this.seen.delete(this.seen.values().next().value!);
      if (!kind || !options.enabled(kind, target)) return;
      if (kind === "mention") {
        lane.ordinary = undefined;
        this.play(lane, job, kind, now);
      } else if (!lane.ordinary && now >= (lane.lastSound?.until ?? 0)) {
        lane.ordinary = { job, at: now + SOUND_WINDOW };
      }
    } catch (failure) {
      // Give other hints a turn even when this action is repeatedly busy.
      if (transient(failure) && job.retries < MAX_RETRIES && this.live(job, this.now())) {
        job.retries++;
        lane.queue.push(job);
      }
    } finally {
      lane.reading = undefined;
      this.reads--;
      this.pump();
    }
  }
}

/** Text and signer come only from a fresh, scoped local projection, never from the event.
 * A received copy of our own Create and a separately reviewed post cannot ring. */
export function incomingAlertKind(message: NativeReceived | null, mySigner: string, myMention: string, isReplyToMe: boolean): AlertKind | null {
  if (!message?.presentation || !mySigner || message.presentation.signer === mySigner || message.replyAllowed === false) return null;
  return (myMention && message.text.includes(`@[${myMention}]`)) || isReplyToMe ? "mention" : "message";
}
