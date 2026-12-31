/** Native video consists of two sendrecv transceivers sharing one bundled
 * transport. No upgrade/downgrade, renegotiation or data channel is allowed.
 * Only the MID tokens cross turns. Leave codec, ICE and DTLS parsing to the
 * browser, and re-check the actual negotiated endpoints before capture. */
import type { VoiceAudioSdpShape } from "./voice-audio-profile.ts";

export type NativeCallShape = VoiceAudioSdpShape & { readonly videoMid?: string };

const unsupported = (): never => { throw new Error("Unsupported video description"); };

// Keep the session and WebRTC admission paths on the same UTF-8 budget.
// The native command and wire decoders enforce their limits independently.
const VIDEO_SDP_BYTES = 16 * 1024;
const AUDIO_SDP_BYTES = 8 * 1024;
export function validSdp(text: unknown, video = false): text is string {
  const limit = video ? VIDEO_SDP_BYTES : AUDIO_SDP_BYTES;
  if (typeof text !== "string" || !text.length || text.length > limit) return false;
  const bytes = new Uint8Array(Math.min(text.length * 3, limit));
  const { read } = new TextEncoder().encodeInto(text, bytes);
  bytes.fill(0);
  return read === text.length;
}

export function nativeVideoShape(text: string, offer: NativeCallShape | null): NativeCallShape {
  if (!validSdp(text, true)) return unsupported();

  let mids: string[] = [];
  let section = -1, hasMid = false, mux = false, duplex = false;
  let videoZero = false, bundleOnly = false;
  const complete = () => hasMid && mux && duplex;
  for (const line of text.split(/\r?\n/)) {
    if (!line) continue;
    if (!/^[a-z]=/.test(line) || /[\x00-\x1f\x7f]/.test(line)) return unsupported();
    if (line.startsWith("m=")) {
      if (section >= 0 && !complete()) return unsupported();
      const match = /^m=(audio|video) (0|[1-9]\d{0,4}) UDP\/TLS\/RTP\/SAVPF (?:\d{1,3} )*\d{1,3}$/.exec(line);
      if (!match || match[1] !== ["audio", "video"][++section] || !mids.length) return unsupported();
      const port = Number(match[2]);
      if (port > 65535 || (!port && (section === 0 || offer))) return unsupported();
      videoZero = port === 0;
      hasMid = mux = duplex = false;
    } else if (/^a=group:/i.test(line)) {
      const match = /^a=group:BUNDLE ([a-zA-Z0-9_.-]{1,64}) ([a-zA-Z0-9_.-]{1,64})$/.exec(line);
      if (section !== -1 || mids.length || !match || match[1] === match[2]) return unsupported();
      mids = [match[1], match[2]];
      if (offer && (offer.mid !== mids[0] || offer.videoMid !== mids[1])) return unsupported();
    } else if (/^a=mid:/i.test(line)) {
      if (section < 0 || hasMid || line !== "a=mid:" + mids[section]) return unsupported();
      hasMid = true;
    } else if (line === "a=rtcp-mux") {
      if (section < 0 || mux) return unsupported();
      mux = true;
    } else if (/^a=(sendrecv|sendonly|recvonly|inactive)/i.test(line)) {
      if (section < 0 || duplex || line !== "a=sendrecv") return unsupported();
      duplex = true;
    } else if (/^a=bundle-only/i.test(line)) {
      if (section !== 1 || offer || bundleOnly || line !== "a=bundle-only") return unsupported();
      bundleOnly = true;
    }
  }
  // A zero port is normally rejection. In a max-bundle offer only, an
  // explicit bundle-only attribute binds video to the audio transport.
  if (section !== 1 || !complete() || (videoZero && !bundleOnly)) return unsupported();
  return { mid: mids[0], videoMid: mids[1], protocol: "UDP/TLS/RTP/SAVPF" };
}
