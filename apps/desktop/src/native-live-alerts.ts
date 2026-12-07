import { decodeNativeReceivedNotice, type NativeReceived, type NativeReceivedTarget } from "./native-text-history.ts";

type Target = NativeReceivedTarget & { action: string };
export type AlertKind = "mention" | "message";
type Options = {
  current: (target: Target) => boolean;
  now: () => number;
  classify: (target: Target) => Promise<AlertKind | null>;
  play: (kind: AlertKind, target: Target) => void;
};

/** A live cue is best effort. Namespace the replay cache by admission and bound both pending
 * reads and audible bursts. No archive invalidation, historical scan or own receipt enters here. */
export class NativeLiveAlerts {
  private readonly seen = new Set<string>();
  private readonly pending = new Set<string>();
  private readonly lastRead = new Map<string, number>();

  async receive(payload: unknown, options: Options) {
    let notice: NativeReceivedTarget;
    try { notice = decodeNativeReceivedNotice(payload); } catch { return; }
    if (!notice.action) return;
    const target = { ...notice, action: notice.action };
    const key = target.context + ":" + target.action;
    if (this.seen.has(key)) return;
    this.seen.add(key);
    if (this.seen.size > 256) this.seen.delete(this.seen.values().next().value!);
    const now = options.now();
    if (!options.current(target) || this.pending.has(target.context) || this.pending.size >= 2 || now - (this.lastRead.get(target.context) ?? -Infinity) < 750) return;
    this.pending.add(target.context);
    this.lastRead.delete(target.context);
    this.lastRead.set(target.context, now);
    if (this.lastRead.size > 2) this.lastRead.delete(this.lastRead.keys().next().value!);
    try {
      const kind = await options.classify(target);
      if (kind && options.current(target)) options.play(kind, target);
    } catch { /* A busy or retired vault cannot substantiate an alert. */ }
    finally { this.pending.delete(target.context); }
  }
}

/** Text and signer come only from a fresh, scoped local projection, never from the event.
 * A received copy of our own Create and a separately reviewed post cannot ring. */
export function incomingAlertKind(message: NativeReceived | null, mySigner: string, myMention: string, isReplyToMe: boolean): AlertKind | null {
  if (!message?.presentation || !mySigner || message.presentation.signer === mySigner || message.replyAllowed === false) return null;
  return (myMention && message.text.includes(`@[${myMention}]`)) || isReplyToMe ? "mention" : "message";
}
