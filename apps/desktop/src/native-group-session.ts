import {
  NativeVoiceSession, type VoiceReply, type VoiceRequest, type VoiceRtc, type VoiceState, type VoiceTarget,
} from "./native-voice-session.ts";

type Index = 0 | 1;
type Third = { otherPeer: string; otherAdmission: string };
export type GroupTarget = VoiceTarget & Third;
export type GroupRequest = VoiceRequest & Third;
interface GroupMedia {
  edge(index: Index, failed: () => void, fresh: () => boolean): VoiceRtc;
  startSending(): boolean;
  close(): void;
}
interface Hooks {
  request: (request: GroupRequest) => Promise<VoiceReply>;
  rtc: () => GroupMedia;
  current: () => boolean;
  state: (state: VoiceState) => void;
  ended: (message: string) => void;
  now: () => number;
}

const LOST = "Group call ended. Check that all three devices are online and try again.";

/**
 * A three-device call owns two exact pair sessions. Each request contains
 * the complete roster and the same attempt. The native side binds the trio
 * to the handshake. A peer's loss always ends the entire attempt.
 */
export class NativeGroupSession {
  private readonly hooks: Hooks;
  private readonly sessions: [NativeVoiceSession, NativeVoiceSession];
  private readonly states: [VoiceState, VoiceState] = ["starting", "starting"];
  private readonly seen: [number, number];
  private media?: GroupMedia;
  private readonly edges: VoiceRtc[] = [];
  private readonly ready: Array<() => boolean> = [];
  private readonly failed: Array<() => void> = [];
  private stopped = false;
  private polling = false;
  private first: Index = 0;

  constructor(target: GroupTarget, hooks: Hooks) {
    const { otherPeer, otherAdmission, ...pair } = target;
    if (pair.peer === otherPeer || pair.admission === otherAdmission) throw new Error("Choose two distinct devices");
    this.hooks = hooks;
    const now = hooks.now();
    this.seen = [now, now];
    const leg = (i: Index, peer: string, admission: string, third: Third) =>
      new NativeVoiceSession({ ...pair, peer, admission }, {
        current: this.fresh,
        now: hooks.now,
        request: request => hooks.request({ ...request, ...third }),
        rtc: (failed, valid) => {
          this.failed[i] = failed;
          this.ready[i] = valid;
          return this.edges[i];
        },
        state: state => {
          if (this.stopped) return;
          this.seen[i] = hooks.now();
          this.states[i] = state;
          // One leg may be Busy while its previously running player has
          // stopped. Never combine two cached states into a live group.
          if (!this.liveEdges()) return this.end(LOST);
          if (this.states.every(s => s === "connected")) {
            if (!this.fresh() || !this.media?.startSending()) return this.end(LOST);
            hooks.state("connected");
          } else {
            hooks.state(this.states.some(s => s === "waiting" || s === "starting") ? "waiting" : "connecting");
          }
        },
        ended: message => this.end(message),
      });
    this.sessions = [
      leg(0, pair.peer, pair.admission, { otherPeer, otherAdmission }),
      leg(1, otherPeer, otherAdmission, { otherPeer: pair.peer, otherAdmission: pair.admission }),
    ];
  }

  // A stalled invoke on one edge must not prevent the other edge expiring.
  // Only an accepted state from that specific edge renews its watchdog.
  private fresh = () => {
    const now = this.hooks.now();
    return !this.stopped && this.hooks.current()
      && this.seen.every(time => now >= time && now - time < 15_000);
  };

  private liveEdges(): boolean {
    return this.states.every((state, i) => state !== "connected" || this.edges[i].connected());
  }

  /** Check both leg deadlines even when presence or another invoke is pending. */
  checkExpiry() {
    if (!this.fresh() || !this.liveEdges()) return this.end(LOST);
    for (const session of this.sessions) session.checkExpiry();
  }

  async tick() {
    this.checkExpiry();
    if (this.stopped || this.polling) return;
    this.polling = true;
    try {
      if (!this.media) {
        // Construct both owners before any negotiation. These constructors
        // perform no capture. Shared media enables senders only as a pair.
        this.media = this.hooks.rtc();
        for (const i of [0, 1] as const) {
          const failed = () => {
            const notify = this.failed[i];
            if (notify) notify();
            else this.end(LOST);
          };
          this.edges[i] = this.media.edge(i, failed, () => this.fresh() && (this.ready[i]?.() ?? true));
          if (this.stopped) return;
        }
      }
      const first = this.first;
      this.first = first === 0 ? 1 : 0;
      await this.sessions[first].tick();
      if (!this.stopped) await this.sessions[this.first].tick();
    } catch {
      this.end(LOST);
    } finally {
      this.polling = false;
    }
  }

  mute(muted: boolean) {
    for (const session of this.sessions) session.mute(muted);
  }

  camera(enabled: boolean) {
    for (const session of this.sessions) session.camera(enabled);
  }

  end(message = "") {
    if (this.stopped) return;
    this.stopped = true;
    // Both scoped End commands bypass serial polling, even on a hung start.
    this.media?.close();
    for (const session of this.sessions) session.end();
    this.hooks.ended(message);
  }
}
