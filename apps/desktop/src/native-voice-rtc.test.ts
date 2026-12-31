import assert from "node:assert/strict";
import test from "node:test";
import { NativeVoiceSession } from "./native-voice-session.ts";
import { NativeVoiceRtc } from "./native-voice-rtc.ts";

const sdp = [
  "v=0", "a=group:BUNDLE 0", "m=audio 9 UDP/TLS/RTP/SAVPF 111", "a=mid:0",
  "a=rtcp-mux", "a=sendrecv", "a=candidate:1 1 udp 2122260223 192.168.1.2 50000 typ host", "",
].join("\r\n");

const av = sdp.replace("BUNDLE 0", "BUNDLE 0 1") +
  "m=video 9 UDP/TLS/RTP/SAVPF 96\r\na=mid:1\r\na=rtcp-mux\r\na=sendrecv\r\n";

function setup(t, video = false) {
  const failures = [];
  const mic = {
    kind: "audio", readyState: "live", enabled: true,
    stop() { this.readyState = "ended"; },
  };
  const camera = { ...mic, kind: "video" };
  const player = () => ({
    paused: true, srcObject: null,
    async play() { this.paused = false; },
    pause() { this.paused = true; },
  });
  const players = video ? { local: player(), remote: player() } : undefined;
  const requested = Promise.withResolvers();
  const attached = Promise.withResolvers();
  const state = {
    current: true, peers: 0, applied: 0, prompts: 0, closed: 0,
    permission: Promise.resolve({ getTracks: () => video ? [camera, mic] : [mic] }),
    plays: 0, setOutput: async () => {},
    replace: Promise.resolve(), play: async () => {},
  };
  const audio = {
    mid: "0", currentDirection: "sendrecv",
    sender: {
      track: null,
      async replaceTrack(track) {
        assert.equal(track.enabled, false);
        attached.resolve();
        await state.replace;
        this.track = track;
      },
    },
    receiver: { track: { kind: "audio", readyState: "live" } },
  };
  const visual = { ...audio, mid: "1", sender: { ...audio.sender },
    receiver: { track: { kind: "video", readyState: "live" } } };
  const globals = {
    RTCIceCandidate: class {
      constructor({ candidate }) {
        const fields = candidate.split(" ");
        this.type = fields[7];
        this.address = fields[4];
        this.protocol = fields[2];
        this.port = Number(fields[5]);
      }
    },
    RTCPeerConnection: class {
      constructor(config) { assert.deepEqual(config.iceServers, []); state.peers++; }
      signalingState = "stable";
      connectionState = "connected";
      iceGatheringState = "complete";
      getReceivers() { return this.getTransceivers().map(t => t.receiver); }
      getTransceivers() { return video ? [audio, visual] : [audio]; }
      addTransceiver(kind) { return kind === "audio" ? audio : visual; }
      async setRemoteDescription(desc) { state.applied++; this.remote = desc; }
      async setLocalDescription() { this.localDescription = { type: this.remote ? "answer" : "offer", sdp: video ? av : sdp }; }
      close() { state.closed++; }
    },
    Audio: class {
      async setSinkId(id) { await state.setOutput(); this.sinkId = state.sink = id; }
      play() { state.plays++; return state.play(); }
      pause() {}
    },
    MediaStream: class {},
    navigator: { mediaDevices: { getUserMedia(constraints) {
      state.prompts++;
      state.constraints = constraints;
      assert.equal(!!constraints.video, video);
      requested.resolve();
      return state.permission;
    } } },
  };
  for (const [key, value] of Object.entries(globals)) {
    const original = Object.getOwnPropertyDescriptor(globalThis, key);
    Object.defineProperty(globalThis, key, { configurable: true, value });
    t.after(() => original ? Object.defineProperty(globalThis, key, original) : delete globalThis[key]);
  }
  const create = devices => {
    const rtc = new NativeVoiceRtc(reason => failures.push(reason), () => state.current, players, devices);
    t.after(() => rtc.close());
    return rtc;
  };
  return { state, failures, create, mic, audio, visual, camera, players, requested: requested.promise, attached: attached.promise };
}

test("rejects wrong profile, byte overflow and non-direct offers before peer construction", async t => {
  const { create, state, failures } = setup(t);
  for (const invalid of [
    sdp + "m=video 9 UDP/TLS/RTP/SAVPF 96\r\n",
    sdp + "a=x:" + "é".repeat(4096) + "\r\n",
    sdp.replace("sendrecv", "recvonly"),
    sdp.replace("typ host", "typ relay"),
    sdp.slice(0, sdp.indexOf("a=candidate")),
  ]) await assert.rejects(create().answer(invalid), /^Error: Voice connection unavailable$/);
  assert.equal(state.peers, 0);
  assert.equal(state.prompts, 0);
  assert.deepEqual(failures, Array(5).fill("Could not answer the voice call"));
});

test("canonical private IPv4, ULA and browser UUID mDNS host candidates are supported", async t => {
  const { create, state } = setup(t);
  for (const address of ["10.0.0.1", "172.16.0.1", "172.31.99.1", "192.168.0.2", "fd12::1",
    "fc00:1::2", "1eb2ce15-7381-49c2-ba59-f3c2541edee1.local"]) {
    const rtc = create();
    await rtc.offer();
    await rtc.accept(sdp.replace("192.168.1.2", address));
    assert.equal(rtc.connected(), true);
    rtc.close();
    state.permission = Promise.resolve({ getTracks: () => [{
      kind: "audio", readyState: "live", stop() { this.readyState = "ended"; },
    }] });
  }
  assert.equal(state.applied, 7);
});

test("one valid candidate cannot hide a second unsafe host or alternate framing", async t => {
  const { create, state } = setup(t);
  const candidate = sdp.slice(sdp.indexOf("a=candidate"));
  const hosts = [
    "0.0.0.0", "127.0.0.1", "169.254.10.1", "172.15.255.1", "172.32.0.1", "224.0.0.1",
    "255.255.255.255", "192.168.1.255", "8.8.8.8", "10.256.0.1", "10.1", "010.0.0.1", "0x0a000001",
    "::", "::1", "ff01::1", "fe80::1", "fd00:0:0::1", "FD00::1", "fd00::1%eth0", "fc00:::1",
    "::ffff:10.0.0.1", "example.org", "peer.local", "1eb2ce15-7381-49c2-ba59-f3c2541edee1.local.org",
  ];
  const variants = [
    ...hosts.map(host => candidate.replace("192.168.1.2", host)),
    ...["Candidate:", " candidate:", "candidate :", "candidate:\t", "candidate::", "\tcandidate:"]
      .map(prefix => candidate.replace("candidate:", prefix)),
    candidate.replace(" udp ", "  udp "), candidate.replace(" udp ", "\tudp "),
    candidate.replace("host", "host raddr 8.8.8.8 rport 53"),
    candidate.replace("host", "host "), candidate.replace("host", "host generation 0 generation 1"),
  ];
  for (const extra of variants) await assert.rejects(create().answer(sdp + extra));
  assert.equal(state.peers, 0);
  const rtc = create();
  await rtc.offer();
  await assert.rejects(rtc.accept(sdp.replace("192.168.1.2", "8.8.8.8")));
  assert.equal(state.applied, 0);
  assert.equal(state.prompts, 0);
});

test("offer never opens a mic and a mismatched answer stays out of the browser", async t => {
  const { create, state } = setup(t);
  const rtc = create();
  await rtc.offer();
  await assert.rejects(rtc.accept(sdp.replace("BUNDLE 0", "BUNDLE 1").replace("mid:0", "mid:1")));
  assert.equal(state.applied, 0);
  assert.equal(state.prompts, 0);
  assert.equal(state.closed, 1);
});

test("runtime direction must allow two-way audio before requesting permission", async t => {
  const { create, audio, state } = setup(t);
  audio.currentDirection = "recvonly";
  await assert.rejects(create().answer(sdp));
  assert.equal(state.prompts, 0);
  assert.equal(state.closed, 1);
});

test("one outstanding prompt, with late device grant stopped after retirement", async t => {
  const { create, state, requested, failures, mic, audio } = setup(t);
  const grant = Promise.withResolvers();
  state.permission = grant.promise;
  const rtc = create();
  const first = rtc.answer(sdp);
  await requested;
  rtc.close();
  await assert.rejects(create().answer(sdp));
  assert.equal(state.prompts, 1);
  grant.resolve({ getTracks: () => [mic] });
  await assert.rejects(first);
  assert.equal(mic.readyState, "ended");
  assert.equal(audio.sender.track, null);
  assert.equal(failures.length, 1);
});

test("retirement while replacing a track cannot enable it on late completion", async t => {
  const { create, state, attached, mic } = setup(t);
  const replacement = Promise.withResolvers();
  state.replace = replacement.promise;
  const rtc = create();
  const answering = rtc.answer(sdp);
  await attached;
  state.current = false;
  replacement.resolve();
  await assert.rejects(answering);
  assert.equal(mic.readyState, "ended");
  assert.equal(mic.enabled, false);
  assert.equal(state.closed, 1);
});

test("mute survives activation and lost authority releases the mic", async t => {
  const { create, state, mic } = setup(t);
  const rtc = create();
  rtc.mute(true);
  await rtc.answer(sdp);
  assert.equal(rtc.connected(), true);
  assert.equal(mic.enabled, false);
  rtc.mute(false);
  assert.equal(mic.enabled, true);
  state.current = false;
  assert.equal(rtc.connected(), false);
  assert.equal(mic.readyState, "ended");
  rtc.close();
  assert.equal(state.closed, 1);
});

test("blocked playback terminates capture without echoing browser errors", async t => {
  const { create, state, mic, failures } = setup(t);
  state.play = async () => { throw new Error(sdp); };
  await assert.rejects(create().answer(sdp), /^Error: Voice connection unavailable$/);
  assert.equal(mic.readyState, "ended");
  assert.deepEqual(failures, ["Voice playback was blocked"]);
});

test("applies the selected microphone and speaker before attachment", async t => {
  const { create, state } = setup(t);
  const devices = { mic: "chosen-mic", output: "chosen-output" };
  const rtc = create(devices);
  devices.mic = devices.output = "later-change";
  await rtc.answer(sdp);
  assert.deepEqual(state.constraints.audio.deviceId, { exact: "chosen-mic" });
  assert.equal(state.constraints.video, false);
  assert.equal(state.sink, "chosen-output");
  assert.equal(rtc.connected(), true);
});

test("speaker routing failure cannot play over the default device or start sending", async t => {
  const { create, state, mic, audio } = setup(t);
  state.setOutput = async () => { throw new Error("device removed"); };
  await assert.rejects(create({ mic: "", output: "removed-output" }).answer(sdp));
  assert.equal(audio.sender.track, null);
  assert.equal(state.plays, 0);
  assert.equal(mic.readyState, "ended");
});

test("video is explicit, bound to both ordered mids and never silently downgraded", async t => {
  const { create, state } = setup(t, true);
  for (const invalid of [
    sdp, av.replace("BUNDLE 0 1", "BUNDLE 1 0"), av.replace("mid:1", "mid:0"),
    av.replace("m=video", "m=audio"), av.replace("video 9", "video 0"),
    av.replace("mid:1", "mid:1\r\na=mid:1"),
    av.replace("a=sendrecv", "a=inactive"), av.replace("a=rtcp-mux", "a=rtcp-rsize"),
    av + "m=application 9 UDP/DTLS/SCTP webrtc-datachannel\r\n",
    av + "a=x:" + "é".repeat(8192) + "\r\n",
    av + "a=candidate:2 1 udp 2122260223 8.8.8.8 50000 typ host\r\n",
  ]) await assert.rejects(create().answer(invalid));
  assert.equal(state.peers, 0);
  for (const answer of [
    sdp, av.replace("BUNDLE 0 1", "BUNDLE 0 2").replace("mid:1", "mid:2"),
    av.replace("video 9", "video 0") + "a=bundle-only\r\n",
  ]) {
    const rtc = create();
    await rtc.offer();
    await assert.rejects(rtc.accept(answer));
  }
  assert.equal(state.applied, 0);
  assert.equal(state.prompts, 0);
});

test("bundled video supports 16 KiB, muted previews, independent gates and release", async t => {
  const { create, state, mic, camera, players, visual } = setup(t, true);
  const rtc = create({ mic: "mic-id", camera: "camera-id", output: "speaker-id" });
  rtc.camera(false);
  const bundled = av.replace("video 9", "video 0") + "a=bundle-only\r\na=x:";
  await rtc.answer(bundled + "x".repeat(16384 - bundled.length - 2) + "\r\n");
  assert.equal(rtc.connected(), true);
  assert.equal(visual.sender.track, camera);
  assert.equal(camera.enabled, false);
  assert.equal(mic.enabled, true);
  assert.deepEqual(state.constraints.video.deviceId, { exact: "camera-id" });
  for (const element of Object.values(players)) {
    assert.ok(element.muted && element.playsInline && element.srcObject);
  }
  rtc.mute(true);
  rtc.camera(true);
  assert.equal(camera.enabled, true);
  assert.equal(mic.enabled, false);
  visual.receiver.track.onended();
  assert.equal(rtc.connected(), false);
  assert.equal(camera.readyState, "ended");
  assert.equal(mic.readyState, "ended");
  for (const element of Object.values(players)) assert.equal(element.srcObject, null);
});

test("video checks the actual transceiver and direction before any capture", async t => {
  const { create, state, visual } = setup(t, true);
  visual.currentDirection = "sendonly";
  await assert.rejects(create().answer(av));
  visual.currentDirection = "sendrecv";
  visual.receiver.track.kind = "audio";
  await assert.rejects(create().answer(av));
  assert.equal(state.prompts, 0);
});

test("late camera and microphone grants are both stopped on retirement", async t => {
  const { create, state, requested, camera, mic, audio, visual } = setup(t, true);
  const grant = Promise.withResolvers();
  state.permission = grant.promise;
  const rtc = create();
  const answer = rtc.answer(av);
  await requested;
  rtc.close();
  grant.resolve({ getTracks: () => [camera, mic] });
  await assert.rejects(answer);
  assert.equal(camera.readyState, "ended");
  assert.equal(mic.readyState, "ended");
  assert.equal(audio.sender.track, null);
  assert.equal(visual.sender.track, null);
});

test("a missing camera or rejected second sender cannot leave the microphone active", async t => {
  const { create, state, mic, visual, camera } = setup(t, true);
  const stray = { ...mic };
  state.permission = Promise.resolve({ getTracks: () => [stray] });
  await assert.rejects(create().answer(av));
  assert.equal(stray.readyState, "ended");
  state.permission = Promise.resolve({ getTracks: () => [mic, camera] });
  visual.sender.replaceTrack = async () => { throw new Error("refused"); };
  await assert.rejects(create().answer(av));
  assert.equal(mic.enabled, false);
  assert.equal(camera.enabled, false);
  assert.equal(mic.readyState, "ended");
  assert.equal(camera.readyState, "ended");
});

test("session and RTC share the UTF-8 limit, and a paused preview retires connected video", async t => {
  const { create, state, players, mic, camera } = setup(t, true);
  const prefix = av + "a=x:";
  const exact = prefix + "x".repeat(16384 - prefix.length - 4) + "é\r\n";
  const over = exact.replace("x:", "x:z");
  assert.equal(Buffer.byteLength(exact), 16384);
  assert.equal(Buffer.byteLength(over), 16385);
  const states = [];
  let created = 0;
  const session = offer => new NativeVoiceSession({
    server: 1, channel: "1", expectedContext: "01".repeat(32), peer: "02".repeat(32),
    admission: "03".repeat(32), attempt: "04".repeat(16), video: true,
  }, {
    request: async ({ action }) => action === "start" ? { phase: "answer", sdp: offer } : { phase: "active" },
    now: () => 1000, current: () => true, rtc: () => { created++; return create(); },
    state: value => states.push(value), ended: () => states.push("ended"),
  });

  // Both checks must reject independently, before constructing a peer.
  await assert.rejects(create().answer(over));
  await session(over).tick();
  assert.equal(created, 0);
  assert.equal(state.peers, 0);
  assert.equal(states.at(-1), "ended");

  const call = session(exact);
  t.after(() => call.end());
  await call.tick();
  await new Promise(resolve => setImmediate(resolve)); // finish asynchronous RTC answer
  await call.tick();
  assert.equal(states.at(-1), "connected");
  players.local.pause();
  assert.equal(state.closed, 0);
  await call.tick();
  assert.equal(states.at(-1), "ended");
  assert.equal(state.closed, 1);
  assert.equal(mic.readyState, "ended");
  assert.equal(camera.readyState, "ended");
});

test("a replaced stream is no longer evidence of healthy playback", async t => {
  const { create, players } = setup(t, true);
  const rtc = create();
  await rtc.answer(av);
  assert.ok(rtc.connected());
  const replacement = new MediaStream();
  players.remote.srcObject = replacement;
  assert.equal(rtc.connected(), false);
  rtc.close();
  assert.equal(players.remote.srcObject, replacement);
});
