import assert from "node:assert/strict";
import test from "node:test";
import { NativeGroupSession } from "./native-group-session.ts";
import { createGroupRtc } from "./native-group-rtc.ts";

const audio = [
  "v=0", "a=group:BUNDLE 0", "m=audio 9 UDP/TLS/RTP/SAVPF 111", "a=mid:0",
  "a=rtcp-mux", "a=sendrecv", "a=candidate:1 1 udp 2122260223 192.168.1.2 50000 typ host", "",
].join("\r\n");
const av = audio.replace("BUNDLE 0", "BUNDLE 0 1") +
  "m=video 9 UDP/TLS/RTP/SAVPF 96\r\na=mid:1\r\na=rtcp-mux\r\na=sendrecv\r\n";

function setup(t, video = true, sessionOwnsEdges = false) {
  const state = { peers: [], prompts: 0, failures: 0, clones: [], current: [true, true] };
  const requested = Promise.withResolvers();
  function media(kind) {
    return {
      kind, readyState: "live", enabled: true,
      stop() { this.readyState = "ended"; },
      clone() {
        assert.equal(this.enabled, false);
        const track = media(kind);
        state.clones.push(track);
        return track;
      },
    };
  }
  const kinds = video ? ["audio", "video"] : ["audio"];
  const originals = kinds.map(media);
  const stream = { getTracks: () => originals };
  state.permission = Promise.resolve(stream);

  class Player {
    starts = 0;
    async play() { this.starts++; }
    pause() {}
  }
  const players = video ? { local: new Player(), remote: [new Player(), new Player()] } : undefined;
  const globals = {
    navigator: { mediaDevices: { getUserMedia: options => {
      state.prompts++;
      state.options = options;
      requested.resolve();
      return state.permission;
    } } },
    Audio: Player,
    MediaStream: class {
      constructor(tracks) { this.tracks = tracks; }
      getTracks() { return this.tracks; }
    },
    RTCIceCandidate: class {
      address = "192.168.1.2";
      port = 50000;
      type = "host";
      protocol = "udp";
    },
    RTCPeerConnection: class {
      constructor() { state.peers.push(this); }
      connectionState = "connected";
      signalingState = "stable";
      iceGatheringState = "complete";
      endpoints = kinds.map((kind, index) => ({
        mid: String(index), currentDirection: "sendrecv",
        receiver: { track: media(kind) },
        sender: {
          async replaceTrack(track) {
            assert.equal(track.enabled, false);
            this.track = track;
          },
        },
      }));
      getTransceivers() { return this.endpoints; }
      getReceivers() { return this.endpoints.map(t => t.receiver); }
      async setRemoteDescription() {}
      async setLocalDescription() { this.localDescription = { type: "answer", sdp: video ? av : audio }; }
      close() { this.connectionState = "closed"; }
    },
  };
  for (const [key, value] of Object.entries(globals)) {
    const previous = Object.getOwnPropertyDescriptor(globalThis, key);
    Object.defineProperty(globalThis, key, { configurable: true, value });
    t.after(() => previous ? Object.defineProperty(globalThis, key, previous) : delete globalThis[key]);
  }
  const group = createGroupRtc(players, { mic: "input", camera: "camera", output: "" });
  t.after(() => group.close());
  const [a, b] = sessionOwnsEdges ? [] : [0, 1].map(i => group.edge(i, () => state.failures++, () => state.current[i]));
  assert.equal(state.peers.length, 0);
  assert.equal(state.prompts, 0);
  return { group, state, players, a, b, originals, stream, requested: requested.promise };
}

test("one capture, one preview, two independent senders, no frames before both links are ready", async t => {
  const { group, a, b, originals, players, state } = setup(t);
  assert.throws(() => group.edge(0, () => {}, () => true));
  await b.answer(av);
  // Playback and transport can be ready independently of the send gate.
  assert.equal(b.connected(), true);
  assert.equal(group.startSending(), false);
  assert.equal(state.clones.length, 2);
  assert.ok([...originals, ...state.clones].every(track => !track.enabled));
  b.mute(false);
  b.camera(true);
  assert.ok(state.clones.every(track => !track.enabled));
  a.mute(true);
  b.mute(true);
  a.camera(false);
  b.camera(false);
  await a.answer(av);
  assert.ok(a.connected() && b.connected());
  assert.equal(group.startSending(), true);
  assert.equal(state.prompts, 1);
  assert.equal(state.options.audio.deviceId.exact, "input");
  assert.equal(state.options.video.deviceId.exact, "camera");
  assert.equal(new Set(state.clones).size, 4);
  assert.ok(state.clones.every(track => !track.enabled));
  for (const player of [players.local, ...players.remote]) assert.equal(player.starts, 1);
  a.camera(true);
  a.mute(false);
  b.camera(true);
  b.mute(false);
  assert.ok(originals.every(track => !track.enabled));
  assert.ok(state.clones.every(track => track.enabled));
  b.close();
  assert.ok([...originals, ...state.clones].every(track => track.readyState === "ended" && !track.enabled));
  assert.ok(state.peers.every(peer => peer.connectionState === "closed"));
  for (const player of [players.local, ...players.remote]) assert.equal(player.srcObject, null);
  assert.throws(() => group.edge(1, () => {}, () => true));
});

test("concurrent audio links share a single permission and device loss retires both", async t => {
  const { a, b, originals, state } = setup(t, false);
  await Promise.all([a.answer(audio), b.answer(audio)]);
  assert.equal(state.options.video, false);
  assert.equal(state.prompts, 1);
  assert.equal(state.clones.length, 2);
  assert.ok(a.connected() && b.connected());
  originals[0].onended();
  assert.equal(state.failures, 1);
  assert.ok(!a.connected() && !b.connected());
  assert.ok(state.clones.every(track => track.readyState === "ended"));
});

test("retirement during permission closes both and stops late grants before cloning", async t => {
  const { group, a, b, originals, state, stream, requested } = setup(t);
  const permission = Promise.withResolvers();
  state.permission = permission.promise;
  const attempts = Promise.allSettled([a.answer(av), b.answer(av)]);
  await requested;
  group.close();
  permission.resolve(stream);
  assert.ok((await attempts).every(result => result.status === "rejected"));
  assert.ok(originals.every(track => track.readyState === "ended"));
  assert.equal(state.prompts, 1);
  assert.equal(state.clones.length, 0);
  assert.equal(state.failures, 0);
});

test("loss of either peer authority makes even the other edge's unmute tear down both", async t => {
  const { a, b, originals, state } = setup(t);
  await Promise.all([a.answer(av), b.answer(av)]);
  state.current[1] = false;
  a.mute(false);
  assert.ok([...originals, ...state.clones].every(track => track.readyState === "ended"));
  assert.ok(!a.connected() && !b.connected());
});

test("a malformed second offer retires already attached, disabled first-link clones", async t => {
  const { a, b, originals, state } = setup(t);
  await a.answer(av);
  await assert.rejects(b.answer(audio));
  assert.equal(state.failures, 1);
  assert.ok([...originals, ...state.clones].every(track => track.readyState === "ended" && !track.enabled));
});

for (const outcome of ["connected", "failed", "end"]) {
  test(`a blocked second transport keeps both senders disabled through ${outcome}`, async t => {
    const { group, a, b, state, originals } = setup(t);
    const answers = Promise.all([a.answer(av), b.answer(av)]);
    const blocked = state.peers[1];
    blocked.connectionState = "connecting";
    await answers; // signalling must finish independently of the blocked link
    assert.equal(group.startSending(), false);
    a.mute(false);
    b.camera(true);
    assert.equal(state.clones.length, 4);
    assert.ok(state.clones.every(track => !track.enabled));
    if (outcome === "end") group.close();
    else {
      blocked.connectionState = outcome;
      blocked.onconnectionstatechange();
      if (outcome === "connected") {
        // Even both connected transports still need session acknowledgement.
        assert.ok(state.clones.every(track => !track.enabled));
        assert.equal(group.startSending(), true);
        assert.ok(state.clones.every(track => track.enabled));
        blocked.connectionState = "disconnected";
        blocked.onconnectionstatechange();
      }
    }
    assert.equal(state.failures, outcome === "end" ? 0 : 1);
    assert.ok([...state.clones, ...originals].every(t => !t.enabled && t.readyState === "ended"));
  });
}

test("a rejected group capture reports just the scoped, redacted device notice", async t => {
  const { group, state, requested } = setup(t, true, true);
  const denied = Promise.withResolvers();
  state.permission = denied.promise;
  const messages = [];
  const session = new NativeGroupSession({
    server: 1, channel: "1", expectedContext: "01".repeat(32), attempt: "02".repeat(16),
    peer: "03".repeat(32), admission: "04".repeat(32), otherPeer: "05".repeat(32),
    otherAdmission: "06".repeat(32), video: true,
  }, {
    current: () => true, now: () => 100, rtc: () => group,
    request: async () => ({ phase: "answer", sdp: av }),
    ended: message => messages.push(message), state: () => {},
  });
  await session.tick();
  await requested;
  denied.reject(new Error("private device identifier"));
  await new Promise(resolve => setImmediate(resolve));
  assert.deepEqual(messages, ["Video setup failed. Check camera and microphone access and your connection."]);
  assert.equal(state.prompts, 1);
  assert.ok(state.peers.every(peer => peer.connectionState === "closed"));
});
