import { validSdp } from "./native-voice-rtc-profile.ts";

// Native Chat V2 direct voice. The backend authenticates the exact pair and
// owns membership and liveness. Only the scoped command carries SDP. Never
// publish descriptions, device choices or raw invoke failures to the UI.
export interface VoiceTarget {
  server: number;
  expectedContext: string;
  channel: string;
  peer: string;
  admission: string;
  attempt: string;
  // Camera is a separate bilateral choice pinned for the entire attempt.
  // Omit this field on audio calls to retain their exact command shape.
  video?: true;
}
export type VoiceRequest = VoiceTarget & {
  action: "start" | "poll" | "offer" | "answer" | "end";
  sdp?: string;
};
export type VoiceReply = {
  phase: "waiting" | "offer" | "answer" | "accept" | "active" | "ended";
  sdp?: string | null;
};
export type VoiceState = "starting" | "waiting" | "connecting" | "connected";
export interface VoiceRtc {
  offer(): Promise<string>;
  answer(offer: string): Promise<string>;
  accept(answer: string): Promise<void>;
  connected(): boolean;
  mute(muted: boolean): void;
  camera(enabled: boolean): void;
  close(): void;
}
interface Hooks {
  request: (request: VoiceRequest) => Promise<VoiceReply>;
  rtc: (failed: () => void, current: () => boolean) => VoiceRtc;
  current: () => boolean;
  state: (state: VoiceState) => void;
  ended: (message: string) => void;
  now: () => number;
}

export function voiceAttemptId(): string {
  return Array.from(crypto.getRandomValues(new Uint8Array(16)), b => b.toString(16).padStart(2, "0")).join("");
}

const LOST = "Call connection lost. Check that both members are online and try again.";
const MEDIA = "Audio setup failed. Check microphone access and your connection.";
const VIDEO = "Video setup failed. Check camera and microphone access and your connection.";
const WATCHDOG = 15_000;
const SETUP_LIMIT = 90_000;

/**
 * One explicit attempt. tick() is driven every second, even with a browser
 * permission dialog outstanding. Only one ordinary invoke can be outstanding.
 * End bypasses the queue so it can retire a hung start or call operation.
 */
export class NativeVoiceSession {
  private readonly target: VoiceTarget;
  private readonly hooks: Hooks;
  private readonly began: number;
  private seen: number;
  private stopped = false;
  private started = false;
  private sending = false;
  private rtc?: VoiceRtc;
  private side?: "offer" | "answer";
  private received?: string;
  private submission?: { action: "offer" | "answer"; sdp: string };
  private submitted = false;
  private applied = false;
  private wasConnected = false;
  private muted = false;
  private cameraEnabled = true;

  constructor(target: VoiceTarget, hooks: Hooks) {
    this.target = { ...target };
    this.hooks = hooks;
    this.began = this.seen = hooks.now();
  }

  private fresh = () => {
    const now = this.hooks.now();
    return !this.stopped && this.hooks.current() && now >= this.seen && now - this.seen < WATCHDOG
      && (this.wasConnected || now - this.began < SETUP_LIMIT);
  };

  mute(muted: boolean) {
    if (!this.fresh()) return this.end(LOST);
    this.muted = muted;
    this.rtc?.mute(muted);
  }

  camera(enabled: boolean) {
    if (!this.target.video) return;
    if (!this.fresh()) return this.end(LOST);
    this.cameraEnabled = enabled;
    this.rtc?.camera(enabled);
  }

  end(message = "") {
    if (this.stopped) return;
    this.stopped = true;
    this.submission = undefined;
    this.received = undefined;
    this.rtc?.close();
    this.rtc = undefined;
    this.hooks.ended(message);
    void this.notifyEnd();
  }

  private async notifyEnd() {
    // End is exact and idempotent. If the native owner is already gone,
    // teardown is complete locally and its heartbeat will expire remotely.
    try {
      await this.hooks.request({ ...this.target, action: "end" });
    } catch { /* The view or vault may already be closed. */ }
  }

  /** Enforce deadlines without starting signalling. A room can be waiting
   * for presence and therefore unable to safely advance this attempt. */
  checkExpiry() {
    if (!this.fresh()) this.end(LOST);
  }

  async tick() {
    this.checkExpiry();
    if (this.stopped || this.sending) return;
    this.sending = true;
    const request: VoiceRequest = this.submission
      ? { ...this.target, ...this.submission }
      : { ...this.target, action: this.started ? "poll" : "start" };
    try {
      const reply = await this.hooks.request(request);
      if (this.stopped) {
        // A cancelled start can finish after the original End reached Rust.
        if (request.action === "start") void this.notifyEnd();
        return;
      }
      if (!this.fresh()) return this.end(LOST);
      this.started = true;
      this.seen = this.hooks.now();
      if (request.action === "offer" || request.action === "answer") {
        this.submission = undefined;
        this.submitted = true;
      }
      this.advance(reply);
    } catch (error) {
      // Busy retries the exact operation, including its original SDP. Busy
      // is not a heartbeat and may never extend the watchdog.
      if (error !== "Voice busy." || !this.fresh()) this.end(LOST);
    } finally {
      this.sending = false;
    }
  }

  private advance(reply: VoiceReply) {
    const { phase, sdp } = reply;
    if (phase === "ended") return this.end(this.target.video ? "Video call ended." : "Voice call ended.");
    if (phase !== "answer" && phase !== "accept" && sdp != null) return this.end(LOST);
    if (phase === "waiting") {
      // The offerer waits a second time, this time for the peer’s answer.
      if (this.side === "offer" && this.submitted && !this.received) return this.hooks.state("connecting");
      if (this.side) return this.end(LOST);
      return this.hooks.state("waiting");
    }
    if (phase === "offer" || phase === "answer") {
      if (this.submitted || (phase === "answer" && !validSdp(sdp, this.target.video))) return this.end(LOST);
      if (this.side && (this.side !== phase || this.received !== (sdp ?? undefined))) return this.end(LOST);
      if (!this.side) {
        this.side = phase;
        this.received = sdp ?? undefined;
        const rtc = this.hooks.rtc(() => this.end(this.target.video ? VIDEO : MEDIA), this.fresh);
        if (this.stopped) return rtc.close();
        this.rtc = rtc;
        this.rtc.mute(this.muted);
        if (this.target.video) this.rtc.camera(this.cameraEnabled);
        void this.prepare(this.rtc, phase, this.received);
      }
    } else if (phase === "accept") {
      if (!this.submitted || this.side !== "offer" || !this.rtc || !validSdp(sdp, this.target.video)) return this.end(LOST);
      if (this.received && this.received !== sdp) return this.end(LOST);
      if (!this.received) {
        this.received = sdp;
        void this.accept(this.rtc, sdp);
      }
    } else if (phase !== "active" || !this.submitted || !this.rtc || (this.side === "offer" && !this.received)) {
      return this.end(LOST);
    }
    if (!this.fresh()) return this.end(LOST);
    const connected = this.submitted && (this.side === "answer" || this.applied) && !!this.rtc?.connected();
    if (this.wasConnected && !connected) return this.end(LOST);
    this.wasConnected = connected;
    this.hooks.state(connected ? "connected" : "connecting");
  }

  private async prepare(rtc: VoiceRtc, action: "offer" | "answer", offer?: string) {
    try {
      const sdp = await (action === "offer" ? rtc.offer() : rtc.answer(offer!));
      if (!this.fresh() || !validSdp(sdp, this.target.video)) return this.end(this.target.video ? VIDEO : MEDIA);
      this.submission = { action, sdp };
    } catch { this.end(this.target.video ? VIDEO : MEDIA); }
  }

  private async accept(rtc: VoiceRtc, answer: string) {
    try {
      await rtc.accept(answer);
      if (!this.fresh()) return this.end(LOST);
      this.applied = true;
    } catch { this.end(this.target.video ? VIDEO : MEDIA); }
  }
}
