/** One direct, audio-only WebRTC negotiation. Native signalling owns consent,
 * peer identity, freshness, membership and retirement. Only pass authenticated
 * descriptions, and close this owner synchronously when that authority ends.
 * A peer sees gathered host candidates. There are no third-party ICE servers. */
import { voiceAudioSdpShape, type VoiceAudioSdpShape } from "./voice-audio-profile.ts";
import { voiceSdpUtf8 } from "./voice-sdp-action.ts";

const unavailable = (): never => { throw new Error("Voice connection unavailable"); };

// The browser permission prompt is not abortable. Even if an attempt ends,
// avoid accumulating prompts and retained continuations across calls.
let requestingMicrophone = false;

// A signed offer is still peer-controlled input to the browser's ICE
// implementation. Restrict both SDK paths to an intentionally small LAN
// profile. UUID mDNS names are opaque, not proof of the eventual address.
function lanHost(address: string): boolean {
  if (/^[a-f0-9]{8}-(?:[a-f0-9]{4}-){3}[a-f0-9]{12}\.local$/.test(address)) return true;
  if (/^f[cd][a-f0-9]{2}:[a-f0-9:]+$/.test(address)) {
    // URL's IPv6 parser both validates and canonicalizes compressed forms.
    return new URL(`http://[${address}]/`).hostname === `[${address}]`;
  }
  if (!/^(?:0|[1-9]\d{0,2})(?:\.(?:0|[1-9]\d{0,2})){3}$/.test(address)) return false;
  const octets = address.split(".").map(Number);
  const [a, b] = octets;
  return octets.every(n => n <= 255) && octets[3] !== 255 &&
    (a === 10 || (a === 172 && b >= 16 && b <= 31) || (a === 192 && b === 168));
}

function checkCandidate(line: string, mid: string): void {
  // Match complete tokens with single ASCII spaces. Do not let a permissive
  // parser infer a different destination, or pass unrelated raddr/rport.
  const fields = line.split(" ");
  const [foundation, component, protocol, priority, address, port, typ, kind] = fields;
  if (!/^a=candidate:[a-zA-Z0-9+/]{1,32}$/.test(foundation) || component !== "1" ||
      !["udp", "tcp"].includes(protocol) || !/^[1-9]\d{0,9}$/.test(priority) ||
      Number(priority) > 0xffffffff || !lanHost(address) ||
      !/^[1-9]\d{0,4}$/.test(port) || Number(port) > 65535 || typ !== "typ" || kind !== "host") unavailable();
  const seen = new Set<string>();
  for (let i = 8; i < fields.length; i += 2) {
    const name = fields[i], value = fields[i + 1];
    if (!value || seen.has(name)) unavailable();
    seen.add(name);
    if (name === "tcptype") {
      if (protocol !== "tcp" || !["active", "passive", "so"].includes(value)) unavailable();
    } else if (name === "ufrag") {
      if (!/^[a-zA-Z0-9+/]{4,256}$/.test(value)) unavailable();
    } else if (!["generation", "network-id", "network-cost"].includes(name) || !/^\d{1,10}$/.test(value)) {
      unavailable();
    }
  }
  if (protocol === "tcp" && !seen.has("tcptype")) unavailable();
  const candidate = new RTCIceCandidate({ candidate: line.slice(2), sdpMid: mid });
  if (candidate.type !== "host" || candidate.address !== address ||
      candidate.protocol !== protocol || candidate.port !== Number(port)) unavailable();
}

function validate(text: string, offer: VoiceAudioSdpShape | null): VoiceAudioSdpShape {
  voiceSdpUtf8(text).fill(0);
  const shape = voiceAudioSdpShape(text, offer);
  // This profile does not negotiate listen-only, ICE restarts or trickled
  // candidates. A peer must supply at least one direct host candidate.
  let candidates = 0;
  for (const line of text.split(/\r?\n/)) {
    if (/^a=(sendonly|recvonly|inactive)$/.test(line)) return unavailable();
    if (!line.startsWith("a=")) continue;
    if (/^a=\s|\t/.test(line)) return unavailable();
    if (!/^a=candidate/i.test(line)) continue;
    if (++candidates > 32) return unavailable();
    checkCandidate(line, shape.mid);
  }
  if (!candidates) return unavailable();
  return shape;
}

export type NativeCallDevices = Readonly<{ mic: string; output: string }>;

// Missing/default IDs use the system setting. Explicit IDs must never fall
// back to a different microphone or speaker without consent.
function deviceConstraint(id: string) {
  return id && id !== "default" ? { deviceId: { exact: id } } : {};
}

type Phase = "new" | "negotiating" | "offered" | "ready" | "closed";

export class NativeVoiceRtc {
  private phase: Phase = "new";
  private pc: RTCPeerConnection | null = null;
  private offerShape: VoiceAudioSdpShape | null = null;
  private microphone: MediaStreamTrack | null = null;
  private speaker: HTMLAudioElement | null = null;
  private muted = false;
  private sending = false;
  private playing = false;
  private readonly devices: NativeCallDevices;
  private timer: ReturnType<typeof setTimeout> | undefined;
  private cancelGather: (() => void) | null = null;
  private readonly onFailure: (reason: string) => void;
  private readonly current: () => boolean;

  constructor(onFailure: (reason: string) => void, current: () => boolean = () => true,
      devices?: NativeCallDevices) {
    this.devices = { mic: "", output: "", ...devices };
    this.onFailure = onFailure;
    this.current = current;
  }

  private live(): boolean {
    if (this.phase === "closed") return false;
    try { return this.current(); } catch { return false; }
  }

  private requireLive(): void {
    if (!this.live()) { this.close(); unavailable(); }
  }

  private fail(reason: string): void {
    if (this.phase === "closed") return;
    this.close();
    this.onFailure(reason);
  }

  private begin(): RTCPeerConnection {
    this.requireLive();
    if (this.phase !== "new") return unavailable();
    this.phase = "negotiating";
    const pc = new RTCPeerConnection({ bundlePolicy: "max-bundle", iceServers: [] });
    this.pc = pc;
    this.requireLive();
    this.timer = setTimeout(() => this.fail("Voice connection timed out"), 30_000);
    pc.onconnectionstatechange = () => {
      if (!this.live()) { this.close(); return; }
      this.stopDeadlineIfConnected();
      if (["failed", "disconnected", "closed"].includes(pc.connectionState)) {
        this.fail("Voice connection lost");
      }
    };
    pc.ondatachannel = event => {
      event.channel.close();
      this.fail("Unexpected voice data channel");
    };
    return pc;
  }

  private async local(pc: RTCPeerConnection, type: "offer" | "answer"): Promise<string> {
    this.requireLive();
    await pc.setLocalDescription();
    this.requireLive();
    if (pc.iceGatheringState !== "complete") {
      await new Promise<void>((resolve, reject) => {
        pc.onicegatheringstatechange = () => {
          if (pc.iceGatheringState === "complete") resolve();
        };
        this.cancelGather = () => reject(new Error("Voice gathering cancelled"));
      }).finally(() => {
        pc.onicegatheringstatechange = null;
        this.cancelGather = null;
      });
    }
    this.requireLive();
    const desc = pc.localDescription;
    if (!desc || desc.type !== type) return unavailable();
    const shape = validate(desc.sdp, this.offerShape);
    if (type === "offer") this.offerShape = shape;
    this.requireLive();
    return desc.sdp;
  }

  async offer(): Promise<string> {
    try {
      const pc = this.begin();
      pc.addTransceiver("audio", { direction: "sendrecv" });
      const sdp = await this.local(pc, "offer");
      this.requireLive();
      this.phase = "offered";
      return sdp;
    } catch {
      this.fail("Could not create the voice offer");
      return unavailable();
    }
  }

  async answer(offer: string): Promise<string> {
    try {
      this.requireLive();
      this.offerShape = validate(offer, null);
      const pc = this.begin();
      await pc.setRemoteDescription({ type: "offer", sdp: offer });
      this.requireLive();
      // Reuse the transceiver the offer created. Adding another audio
      // transceiver would silently negotiate an unsupported second section.
      this.audio(pc).direction = "sendrecv";
      const answer = await this.local(pc, "answer");
      await this.activate(pc);
      this.requireLive();
      return answer;
    } catch {
      this.fail("Could not answer the voice call");
      return unavailable();
    }
  }

  async accept(answer: string): Promise<void> {
    try {
      this.requireLive();
      const pc = this.pc;
      if (!pc || this.phase !== "offered" || !this.offerShape) return unavailable();
      this.phase = "negotiating";
      validate(answer, this.offerShape);
      this.requireLive();
      await pc.setRemoteDescription({ type: "answer", sdp: answer });
      await this.activate(pc);
      this.requireLive();
    } catch {
      this.fail("Could not accept the voice answer");
      return unavailable();
    }
  }

  private audio(pc: RTCPeerConnection): RTCRtpTransceiver {
    const all = pc.getTransceivers();
    const audio = all[0];
    if (all.length !== 1 || !audio || audio.mid !== this.offerShape?.mid ||
        audio.receiver.track.kind !== "audio" || audio.receiver.track.readyState !== "live") return unavailable();
    return audio;
  }

  private async activate(pc: RTCPeerConnection): Promise<void> {
    this.requireLive();
    const audio = this.audio(pc);
    if (audio.currentDirection !== "sendrecv" || pc.signalingState !== "stable" ||
        requestingMicrophone) return unavailable();
    const remote = audio.receiver.track;
    remote.onended = () => this.fail("Remote voice track ended");
    let stream: MediaStream;
    requestingMicrophone = true;
    try {
      stream = await navigator.mediaDevices.getUserMedia({
        audio: { ...deviceConstraint(this.devices.mic),
          echoCancellation: true, noiseSuppression: true, autoGainControl: true }, video: false,
      });
    } catch {
      this.fail("Microphone access unavailable");
      return unavailable();
    } finally {
      requestingMicrophone = false;
    }
    // A late grant is still an actual open device. Dispose every returned
    // track before leaving a retired attempt, including malformed streams.
    const tracks = stream.getTracks();
    const mic = tracks[0];
    if (tracks.length !== 1 || !mic || mic.kind !== "audio" || mic.readyState !== "live" || !this.live()) {
      for (const track of tracks) track.stop();
      return unavailable();
    }
    this.microphone = mic;
    mic.enabled = false;
    mic.onended = () => this.fail("Microphone disconnected");
    this.requireLive();
    const speaker = new Audio();
    if (this.devices.output && this.devices.output !== "default") {
      await speaker.setSinkId(this.devices.output);
      this.requireLive();
      if (speaker.sinkId !== this.devices.output) return unavailable();
    }
    await audio.sender.replaceTrack(mic);
    this.requireLive();
    if (this.audio(pc) !== audio || audio.currentDirection !== "sendrecv" ||
        audio.sender.track !== mic || mic.readyState !== "live") return unavailable();

    this.speaker = speaker;
    speaker.srcObject = new MediaStream([remote]); // streamless ontrack is legal
    speaker.onerror = () => this.fail("Voice playback failed");
    this.phase = "ready";
    // The answering peer cannot receive packets until its answer has gone
    // out. Awaiting play() here would deadlock both sides of the exchange.
    void speaker.play().then(() => {
      if (!this.live()) { this.close(); return; }
      this.playing = true;
      this.stopDeadlineIfConnected();
    }, () => this.fail("Voice playback was blocked"));
    this.requireLive();
    this.sending = true;
    mic.enabled = !this.muted;
    this.stopDeadlineIfConnected();
  }

  private stopDeadlineIfConnected(): void {
    if (this.connected()) clearTimeout(this.timer);
  }

  mute(muted: boolean): void {
    if (!this.live()) { this.close(); return; }
    this.muted = muted;
    if (this.microphone) this.microphone.enabled = this.sending && !muted;
  }

  /** Indicates a connected transport and running player. Silence is legal. */
  connected(): boolean {
    if (!this.live()) { this.close(); return false; }
    return this.phase === "ready" && this.sending && this.playing &&
      this.pc?.connectionState === "connected" && this.microphone?.readyState === "live";
  }

  close(): void {
    if (this.phase === "closed") return;
    this.phase = "closed";
    clearTimeout(this.timer);
    this.cancelGather?.();
    this.cancelGather = null;
    const mic = this.microphone, speaker = this.speaker, pc = this.pc;
    this.microphone = this.speaker = this.pc = this.offerShape = null;
    if (mic) {
      mic.onended = null;
      mic.enabled = false;
      mic.stop();
    }
    if (speaker) {
      speaker.onerror = null;
      speaker.pause();
      speaker.srcObject = null;
    }
    if (pc) {
      pc.onconnectionstatechange = pc.ondatachannel = pc.onicegatheringstatechange = null;
      for (const receiver of pc.getReceivers()) receiver.track.onended = null;
      pc.close();
    }
  }
}
