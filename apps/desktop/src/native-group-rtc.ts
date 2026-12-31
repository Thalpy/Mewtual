/** Three-member calls have two authenticated direct links per local user.
 * Native consent and membership cover the entire group. The UI constructs
 * both edges before signalling, and closes this owner on any loss of consent. */
import { NativeVoiceRtc, type GroupMedia } from "./native-voice-rtc.ts";

type EdgeIndex = 0 | 1;
type GroupVideo = Readonly<{
  local: HTMLVideoElement;
  remote: readonly [HTMLVideoElement, HTMLVideoElement];
}>;
type Edge = {
  rtc: NativeVoiceRtc;
  fresh: () => boolean;
  failed: () => void;
  enable?: () => void;
};

function unavailable(): never { throw new Error("Group call unavailable"); }

/** No device or network effects until offer/answer. One permission request
 * supplies both links. No microphone or camera frames go out until both
 * native sessions have acknowledged signalling and both transports and
 * players are simultaneously live. */
export function createGroupRtc(video?: GroupVideo,
    devices?: Readonly<{ mic: string; output: string; camera?: string }>) {
  const selected = { mic: devices?.mic ?? "", output: devices?.output ?? "", camera: devices?.camera ?? "" };
  const local = video?.local;
  const remotes = video ? [...video.remote] : [];
  if (video && (!local || !remotes[0] || !remotes[1] || remotes.length !== 2 ||
      new Set([local, ...remotes]).size !== 3)) unavailable();

  const edges = new Map<EdgeIndex, Edge>();
  const owned = new Set<MediaStreamTrack>();
  let devicesReady: Promise<MediaStreamTrack[]> | undefined;
  let closed = false;
  let sending = false;

  function current() {
    if (closed) return false;
    try {
      for (const edge of edges.values()) if (!edge.fresh()) return false;
      return !closed;
    } catch { return false; }
  }

  function close() {
    if (closed) return;
    closed = true;
    // Also cover the microtask handoff between returning a clone and the
    // consuming edge adopting it. stop() does not dispatch an ended event.
    for (const track of owned) {
      track.onended = null;
      track.enabled = false;
      track.stop();
    }
    owned.clear();
    devicesReady = undefined;
    for (const edge of edges.values()) edge.rtc.close();
    edges.clear();
  }

  function sourceEnded() {
    if (closed) return;
    const notify = edges.get(0)?.failed;
    close();
    notify?.();
  }

  async function acquire(request: () => Promise<MediaStream>) {
    const tracks = (await request()).getTracks();
    // The browser can resolve a permission prompt after hangup. Do not
    // publish the original stream, even briefly, to a sender or preview.
    if (!current() || tracks.length !== (local ? 2 : 1) ||
        !tracks.some(t => t.kind === "audio") || (local && !tracks.some(t => t.kind === "video")) ||
        tracks.some(t => t.readyState !== "live")) {
      for (const track of tracks) track.stop();
      return unavailable();
    }
    for (const track of tracks) {
      owned.add(track);
      track.enabled = false;
      track.onended = sourceEnded;
    }
    return tracks;
  }

  async function capture(request: () => Promise<MediaStream>) {
    if (edges.size !== 2 || !current()) return unavailable();
    const originals = await (devicesReady ??= acquire(request));
    if (!current()) return unavailable();
    const clones = originals.map(track => {
      if (track.readyState !== "live") return unavailable();
      const clone = track.clone();
      owned.add(clone);
      clone.enabled = false;
      return clone;
    });
    return new MediaStream(clones);
  }

  function ready(index: EdgeIndex, enable: () => void) {
    const edge = edges.get(index);
    if (!edge || edge.enable || !current()) return unavailable();
    // Attachment precedes answer submission. Register the disabled clones
    // here and let the session release them only after both native replies.
    edge.enable = enable;
  }

  function startSending(): boolean {
    const first = edges.get(0), second = edges.get(1);
    if (!current() || !first?.enable || !second?.enable ||
        !first.rtc.connected() || !second.rtc.connected()) return false;
    if (!sending) {
      // No awaits between the live checks and applying the latest user gates.
      first.enable();
      second.enable();
      sending = true;
    }
    return true;
  }

  function edge(index: EdgeIndex, failed: () => void, fresh: () => boolean): NativeVoiceRtc {
    if (closed || (index !== 0 && index !== 1) || edges.has(index)) return unavailable();
    const media: GroupMedia = { capture, preview: index === 0, ready: fn => ready(index, fn), close };
    const players = local ? { local, remote: remotes[index] } : undefined;
    const rtc = new NativeVoiceRtc(failed, current, players, selected, media);
    edges.set(index, { rtc, failed, fresh });
    return rtc;
  }
  return { edge, startSending, close };
}
