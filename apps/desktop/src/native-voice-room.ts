import {
  NativeVoiceSession, voiceAttemptId, type VoiceReply, type VoiceRequest, type VoiceRtc, type VoiceState,
} from "./native-voice-session.ts";
import { NativeGroupSession, type GroupRequest } from "./native-group-session.ts";

export type RoomTarget = {
  server: number; expectedContext: string; channel: string; attempt: string; video?: true;
};
export type RoomMember = { peer: string; admission: string; video: boolean; nonce: string };
export type RoomPresence = { phase: "room"; members: RoomMember[]; full: boolean };
export type RoomRequest = (RoomTarget & { action: "room" | "leave" })
  | ((VoiceRequest | GroupRequest) & { room: string });
export type RoomSnapshot = {
  phase: "joining" | "alone" | "syncing" | "connecting" | "connected" | "retrying";
  members: RoomMember[];
  video: boolean;
  setupHint?: boolean;
};
type GroupMedia = ReturnType<ConstructorParameters<typeof NativeGroupSession>[1]["rtc"]>;
interface Hooks {
  request: (request: RoomRequest) => Promise<RoomPresence | VoiceReply>;
  current: () => boolean;
  allowed: (member: RoomMember) => boolean;
  state: (snapshot: RoomSnapshot) => void;
  ended: (message: string) => void;
  rtc: (failed: () => void, fresh: () => boolean, video: boolean) => VoiceRtc;
  groupRtc: (video: boolean) => GroupMedia;
  now: () => number;
  attemptId?: () => string;
}

const LOST = "Lost contact with the voice room. Join again to reconnect.";
const FULL = "This room is full. Up to three devices can join.";
const hex = (value: unknown) => typeof value === "string" && /^[0-9a-f]{64}$/.test(value);

/** A locally joined channel outlives any particular pair or trio. The room
 * token is only an IPC handle. Every roster change, reconnect or fresh peer
 * nonce creates an independent media attempt, even for the same devices. */
export class NativeVoiceRoom {
  private readonly target: RoomTarget;
  private readonly hooks: Hooks;
  private seen: number;
  private stopped = false;
  private polling = false;
  private media?: NativeVoiceSession | NativeGroupSession;
  private members: RoomMember[] = [];
  private video = false;
  private muted = false;
  private cameraEnabled: boolean;
  private previous = "";
  private retryAt = 0;
  private backoff = 1000;
  private failedSetups = 0;

  constructor(target: RoomTarget, hooks: Hooks) {
    this.target = { ...target };
    this.hooks = hooks;
    this.seen = hooks.now();
    this.cameraEnabled = !!target.video;
  }

  private fresh = () => {
    const now = this.hooks.now();
    return !this.stopped && this.hooks.current() && now >= this.seen && now - this.seen < 15_000;
  };

  private report(phase: RoomSnapshot["phase"]) {
    if (!this.stopped) this.hooks.state({
      phase, video: this.video, members: this.members.map(m => ({ ...m })),
      ...(this.failedSetups >= 2 ? { setupHint: true } : {}),
    });
  }

  mute(muted: boolean) {
    if (!this.fresh()) return this.end(LOST);
    this.muted = muted;
    this.media?.mute(muted);
  }

  camera(enabled: boolean) {
    if (!this.target.video) return;
    if (!this.fresh()) return this.end(LOST);
    this.cameraEnabled = enabled;
    this.media?.camera(enabled);
  }

  private retire() {
    const old = this.media;
    this.media = undefined;
    old?.end();
    this.retryAt = 0;
    this.backoff = 1000;
    this.failedSetups = 0;
  }

  end(message = "") {
    if (this.stopped) return;
    this.stopped = true;
    this.retire();
    this.members = [];
    this.hooks.ended(message);
    void this.leave();
  }

  private async leave() {
    try { await this.hooks.request({ ...this.target, action: "leave" }); }
    catch { /* Native presence also expires if the vault or window went away. */ }
  }

  /** Release media on a roster update before waiting for the next poll. */
  refreshRoster() {
    if (!this.fresh()) return this.end(LOST);
    if (this.members.some(member => !this.hooks.allowed(member))) this.syncing();
  }

  /** Drive once per second. Presence has its own watchdog and remains live
   * during permission prompts, peer failure and media re-negotiation. */
  async tick() {
    if (!this.fresh()) return this.end(LOST);
    if (this.members.some(member => !this.hooks.allowed(member))) this.syncing();
    // The latest presence success says nothing about the lifetime of
    // either media leg. Expire before all presence waits and Busy paths.
    // Only the successful presence path below may start or poll media.
    this.media?.checkExpiry();
    if (this.polling) return;
    this.polling = true;
    try {
      const reply = await this.hooks.request({ ...this.target, action: "room" });
      if (this.stopped) {
        // A join may have reached Rust after our first leave.
        void this.leave();
        return;
      }
      if (!this.fresh() || reply.phase !== "room" || typeof reply.full !== "boolean"
          || !Array.isArray(reply.members)) return this.end(LOST);
      if (reply.full || reply.members.length > 2) return this.end(FULL);
      if (!reply.members.every(m => m && hex(m.peer) && hex(m.admission) && hex(m.nonce) && typeof m.video === "boolean")
          || new Set(reply.members.map(m => m.peer)).size !== reply.members.length
          || new Set(reply.members.map(m => m.admission)).size !== reply.members.length) return this.end(LOST);
      this.seen = this.hooks.now();
      this.update(reply.members);
    } catch (error) {
      if (error !== "Voice busy." || !this.fresh()) this.end(LOST);
      return;
    } finally {
      this.polling = false;
    }
    // Each child already serializes its invokes. A stalled old media turn
    // cannot keep us enrolled in a cohort that presence has since replaced.
    await this.media?.tick();
  }

  private syncing() {
    this.retire();
    this.members = [];
    this.video = false;
    this.report("syncing");
  }

  private update(list: RoomMember[]) {
    if (list.some(member => !this.hooks.allowed(member))) return this.syncing();
    // Stable seat order prevents swapping the displayed remote video labels.
    const next = list.map(m => ({ ...m })).sort((a, b) => a.peer < b.peer ? -1 : 1);
    const video = !!this.target.video && next.length > 0 && next.every(m => m.video);
    const changed = video !== this.video || next.length !== this.members.length || next.some((m, i) => {
      const old = this.members[i];
      return m.peer !== old.peer || m.admission !== old.admission || m.nonce !== old.nonce;
    });
    if (changed) this.retire();
    this.members = next;
    this.video = video;
    if (!next.length) return this.report("alone");
    if (this.media || this.hooks.now() < this.retryAt) return;
    const attempt = (this.hooks.attemptId ?? voiceAttemptId)();
    if (!/^[0-9a-f]{32}$/.test(attempt) || attempt === this.target.attempt || attempt === this.previous) {
      return this.end(LOST);
    }
    this.previous = attempt;
    const { server, expectedContext, channel } = this.target;
    const [first, second] = next;
    const target = { server, expectedContext, channel, peer: first.peer, admission: first.admission, attempt,
      ...(video ? { video: true as const } : {}) };
    let connected = false;
    const hooks = {
      now: this.hooks.now,
      request: async (request: VoiceRequest | GroupRequest): Promise<VoiceReply> => {
        // Late End still names the old exact attempt; it cannot retire its successor.
        const reply = await this.hooks.request({ ...request, room: this.target.attempt });
        if (reply.phase === "room") throw new Error("Invalid media response");
        return reply;
      },
      current: (): boolean => this.fresh() && this.media === call && this.members.every(m => this.hooks.allowed(m)),
      state: (state: VoiceState) => {
        if (this.media !== call) return;
        if (state === "connected") {
          connected = true;
          this.failedSetups = 0;
          this.backoff = 1000;
        }
        this.report(state === "connected" ? "connected" : "connecting");
      },
      ended: () => {
        if (this.media !== call) return;
        this.media = undefined;
        // Only count attempts that never connected. Never surface raw
        // device or transport failures from the child in the room UI.
        if (!connected) this.failedSetups = Math.min(2, this.failedSetups + 1);
        this.retryAt = this.hooks.now() + this.backoff;
        this.backoff = Math.min(30_000, 2 * this.backoff);
        this.report("retrying");
      },
    };
    const call: NativeVoiceSession | NativeGroupSession = second
      ? new NativeGroupSession({ ...target, otherPeer: second.peer, otherAdmission: second.admission },
        { ...hooks, rtc: () => this.hooks.groupRtc(video) })
      : new NativeVoiceSession(target, { ...hooks, rtc: (failed, fresh) => this.hooks.rtc(failed, fresh, video) });
    this.media = call;
    // Restore both gates before the first negotiation, not after a grant.
    call.mute(this.muted);
    if (video) call.camera(this.cameraEnabled);
    this.report("connecting");
  }
}
