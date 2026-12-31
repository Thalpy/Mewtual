/** One direct, explicitly scoped audio or audio+video WebRTC negotiation. Native signalling owns consent,
 * peer identity, freshness, membership and retirement. Only pass authenticated
 * descriptions, and close this owner synchronously when that authority ends.
 * A peer sees gathered host candidates. There are no third-party ICE servers. */
import { nativeVideoShape, type NativeCallShape } from "./native-voice-rtc-profile.ts";
import { voiceAudioSdpShape } from "./voice-audio-profile.ts";
import { voiceSdpUtf8 } from "./voice-sdp-action.ts";

const unavailable = (): never => { throw new Error("Voice connection unavailable"); };

// The browser permission prompt is not abortable. Even if an attempt ends,
// avoid accumulating prompts and retained continuations across calls.
let requestingDevices = false;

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

function validate(text: string, offer: NativeCallShape | null, video: boolean): NativeCallShape {
  if (!video) voiceSdpUtf8(text).fill(0);
  const shape: NativeCallShape = video ? nativeVideoShape(text, offer) : voiceAudioSdpShape(text, offer);
  // This profile does not negotiate listen-only, ICE restarts or trickled
  // candidates. A peer must supply at least one direct host candidate.
  let candidates = 0, hasAudioHost = false;
  let mid: string | undefined;
  for (const line of text.split(/\r?\n/)) {
    if (line.startsWith("m=audio ")) mid = shape.mid;
    if (line.startsWith("m=video ")) mid = shape.videoMid;
    if (/^a=(sendonly|recvonly|inactive)$/.test(line)) return unavailable();
    if (!line.startsWith("a=")) continue;
    if (/^a=\s|\t/.test(line)) return unavailable();
    if (!/^a=candidate/i.test(line)) continue;
    if (!mid || ++candidates > 32) return unavailable();
    if (mid === shape.mid) hasAudioHost = true;
    checkCandidate(line, mid);
  }
  if (!hasAudioHost) return unavailable();
  return shape;
}

export type NativeVideoPlayers = Readonly<{ local: HTMLVideoElement; remote: HTMLVideoElement }>;

export type NativeCallDevices = Readonly<{ mic: string; output: string; camera: string }>;

// Missing/default IDs use the system setting. Explicit IDs must never fall
// back to a different microphone, camera or speaker without consent.
function deviceConstraint(id: string) {
  return id && id !== "default" ? { deviceId: { exact: id } } : {};
}

/** Optional owner of both links in a three-member call. Each link gets
 * exclusive disabled clones and releases them on close. Only the owner
 * controls the original capture and the group-wide transmission gate. */
export interface GroupMedia {
  readonly preview: boolean;
  capture(request: () => Promise<MediaStream>): Promise<MediaStream>;
  ready(enable: () => void): void;
  close(): void;
}

type Phase = "new" | "negotiating" | "offered" | "ready" | "closed";

export class NativeVoiceRtc {
  private phase: Phase = "new";
  private pc: RTCPeerConnection | null = null;
  private readonly video?: NativeVideoPlayers;
  private cameraTrack: MediaStreamTrack | null = null;
  private cameraEnabled = true;
  private readonly players = new Map<HTMLMediaElement, MediaStream>();
  private offerShape: NativeCallShape | null = null;
  private microphone: MediaStreamTrack | null = null;
  private muted = false;
  private sending = false;
  private playing = 0;
  private readonly devices: NativeCallDevices;
  private readonly group?: GroupMedia;
  private timer: ReturnType<typeof setTimeout> | undefined;
  private cancelGather: (() => void) | null = null;
  private readonly onFailure: (reason: string) => void;
  private readonly current: () => boolean;

  constructor(onFailure: (reason: string) => void, current: () => boolean = () => true,
      video?: NativeVideoPlayers, devices?: NativeCallDevices, group?: GroupMedia) {
    this.group = group;
    this.devices = { mic: "", output: "", camera: "", ...devices };
    if (video !== undefined) {
      if (!video?.local || !video.remote || video.local === video.remote) unavailable();
      this.video = { local: video.local, remote: video.remote };
    }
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
      if ((this.group && this.sending && pc.connectionState !== "connected") ||
          ["failed", "disconnected", "closed"].includes(pc.connectionState)) {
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
    const shape = validate(desc.sdp, this.offerShape, !!this.video);
    if (type === "offer") this.offerShape = shape;
    this.requireLive();
    return desc.sdp;
  }

  async offer(): Promise<string> {
    try {
      const pc = this.begin();
      pc.addTransceiver("audio", { direction: "sendrecv" });
      if (this.video) pc.addTransceiver("video", { direction: "sendrecv" });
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
      this.offerShape = validate(offer, null, !!this.video);
      const pc = this.begin();
      await pc.setRemoteDescription({ type: "offer", sdp: offer });
      this.requireLive();
      // Reuse exactly the transceivers the authorized offer created.
      for (const endpoint of this.endpoints(pc)) endpoint.direction = "sendrecv";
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
      validate(answer, this.offerShape, !!this.video);
      this.requireLive();
      await pc.setRemoteDescription({ type: "answer", sdp: answer });
      await this.activate(pc);
      this.requireLive();
    } catch {
      this.fail("Could not accept the voice answer");
      return unavailable();
    }
  }

  private endpoints(pc: RTCPeerConnection): RTCRtpTransceiver[] {
    const all = pc.getTransceivers();
    const shape = this.offerShape;
    if (!shape || all.length !== (this.video ? 2 : 1)) return unavailable();
    const audio = all.find(t => t.mid === shape.mid);
    if (!audio || audio.receiver.track.kind !== "audio" ||
        audio.receiver.track.readyState !== "live") return unavailable();
    if (!this.video) return [audio];
    const video = all.find(t => t.mid === shape.videoMid);
    if (!video || video.receiver.track.kind !== "video" ||
        video.receiver.track.readyState !== "live") return unavailable();
    return [audio, video];
  }

  private play(player: HTMLMediaElement, track: MediaStreamTrack): void {
    // Use the exact track even when ontrack carried no stream. Keep local
    // and remote video silent. Only the remote audio goes to the speaker.
    const stream = new MediaStream([track]);
    this.players.set(player, stream);
    player.srcObject = stream;
    player.onerror = () => this.fail("Call playback failed");
    void player.play().then(() => {
      if (!this.live()) { this.close(); return; }
      this.playing++;
      this.stopDeadlineIfConnected();
    }, () => this.fail("Voice playback was blocked"));
  }

  private async captureDevices(): Promise<MediaStream> {
    this.requireLive();
    if (requestingDevices) return unavailable();
    requestingDevices = true;
    try {
      return await navigator.mediaDevices.getUserMedia({
        audio: { ...deviceConstraint(this.devices.mic),
          echoCancellation: true, noiseSuppression: true, autoGainControl: true },
        video: this.video ? { ...deviceConstraint(this.devices.camera),
          width: { ideal: 640 }, height: { ideal: 360 }, frameRate: { ideal: 24 } } : false,
      });
    } finally {
      requestingDevices = false;
    }
  }

  private async activate(pc: RTCPeerConnection): Promise<void> {
    this.requireLive();
    const endpoints = this.endpoints(pc);
    if (endpoints.some(t => t.currentDirection !== "sendrecv") ||
        pc.signalingState !== "stable") return unavailable();
    for (const endpoint of endpoints) {
      endpoint.receiver.track.onended = () => this.fail("Remote call track ended");
    }
    let stream: MediaStream;
    try {
      const request = () => this.captureDevices();
      stream = await (this.group ? this.group.capture(request) : request());
    } catch {
      this.fail(this.video ? "Camera or microphone access unavailable" : "Microphone access unavailable");
      return unavailable();
    }
    // A late grant still opens real devices. Never degrade to a partial
    // stream or transmit one track while the other is still attaching.
    const tracks = stream.getTracks();
    const mic = tracks.find(t => t.kind === "audio");
    const camera = tracks.find(t => t.kind === "video");
    if (tracks.length !== endpoints.length || !mic || !!camera !== !!this.video ||
        tracks.some(track => track.readyState !== "live") || !this.live()) {
      for (const track of tracks) track.stop();
      return unavailable();
    }
    this.microphone = mic;
    this.cameraTrack = camera ?? null;
    const ordered = camera ? [mic, camera] : [mic];
    for (const track of ordered) {
      track.enabled = false;
      track.onended = () => this.fail("Call device disconnected");
    }
    this.requireLive();
    const speaker = new Audio();
    if (this.devices.output && this.devices.output !== "default") {
      await speaker.setSinkId(this.devices.output);
      this.requireLive();
      if (speaker.sinkId !== this.devices.output) return unavailable();
    }
    for (const [index, endpoint] of endpoints.entries()) {
      this.requireLive();
      await endpoint.sender.replaceTrack(ordered[index]);
    }
    this.requireLive();
    if (this.endpoints(pc).some((t, i) => t !== endpoints[i] || t.currentDirection !== "sendrecv" ||
        t.sender.track !== ordered[i] || ordered[i].readyState !== "live")) return unavailable();

    this.phase = "ready";
    // The answering peer cannot receive packets until its answer has gone
    // out. Awaiting play() here would deadlock both sides of the exchange.
    this.play(speaker, endpoints[0].receiver.track);
    if (this.video && camera) {
      const { local, remote } = this.video;
      for (const player of [local, remote]) {
        player.playsInline = true;
        player.muted = true;
      }
      if (!this.group || this.group.preview) this.play(local, camera);
      this.play(remote, endpoints[1].receiver.track);
    }

    this.requireLive();
    const enable = () => {
      this.requireLive();
      this.sending = true;
      mic.enabled = !this.muted;
      if (camera) camera.enabled = this.cameraEnabled;
      this.stopDeadlineIfConnected();
    };
    // Return the answer even when our other edge is still negotiating.
    // Waiting for both answers here would deadlock a three-way handshake.
    if (this.group) this.group.ready(enable);
    else enable();
  }

  private stopDeadlineIfConnected(): void {
    if (this.sending && this.connected()) clearTimeout(this.timer);
  }

  mute(muted: boolean): void {
    if (!this.live()) { this.close(); return; }
    this.muted = muted;
    if (this.microphone) this.microphone.enabled = this.sending && !muted;
  }

  /** Gates the sender and local preview together, independently of mute.
   * Retain ownership of the camera until the call ends. */
  camera(enabled: boolean): void {
    if (!this.live()) { this.close(); return; }
    this.cameraEnabled = enabled;
    if (this.cameraTrack) this.cameraTrack.enabled = this.sending && enabled;
  }

  /** Indicates a connected transport and running player. Silence is legal. */
  connected(): boolean {
    if (!this.live()) { this.close(); return false; }
    // A resolved play() only describes startup. A WebView may pause an
    // element later, or a new view may have replaced its owned stream.
    for (const [player, stream] of this.players) {
      if (player.paused || player.srcObject !== stream) return false;
    }
    // Group senders are deliberately disabled until both links have live
    // playback and native acknowledgement. Silence and black frames let the
    // player and transport become ready without first exposing real media.
    return this.phase === "ready" && (this.sending || !!this.group) && this.playing === this.players.size &&
      this.pc?.connectionState === "connected" && this.microphone?.readyState === "live" &&
      (!this.video || this.cameraTrack?.readyState === "live");
  }

  close(): void {
    if (this.phase === "closed") return;
    this.phase = "closed";
    this.group?.close();
    clearTimeout(this.timer);
    this.cancelGather?.();
    this.cancelGather = null;
    const pc = this.pc;
    for (const track of [this.microphone, this.cameraTrack]) {
      if (!track) continue;
      track.onended = null;
      track.enabled = false;
      track.stop();
    }
    this.microphone = this.cameraTrack = this.pc = this.offerShape = null;
    // A newer UI generation may already own a reused video element.
    for (const [player, stream] of this.players) {
      if (player.srcObject !== stream) continue;
      player.onerror = null;
      player.pause();
      player.srcObject = null;
    }
    this.players.clear();
    if (pc) {
      pc.onconnectionstatechange = pc.ondatachannel = pc.onicegatheringstatechange = null;
      for (const receiver of pc.getReceivers()) receiver.track.onended = null;
      pc.close();
    }
  }
}
