import assert from "node:assert/strict";
import test from "node:test";
import { NativeVoiceRtc } from "./native-voice-rtc.ts";

const sdp = [
  "v=0", "a=group:BUNDLE 0", "m=audio 9 UDP/TLS/RTP/SAVPF 111", "a=mid:0",
  "a=rtcp-mux", "a=sendrecv", "a=candidate:1 1 udp 2122260223 192.168.1.2 50000 typ host", "",
].join("\r\n");

function setup(t) {
  const failures = [];
  const mic = {
    kind: "audio", readyState: "live", enabled: true,
    stop() { this.readyState = "ended"; },
  };
  const requested = Promise.withResolvers();
  const attached = Promise.withResolvers();
  const state = {
    current: true, peers: 0, applied: 0, prompts: 0, closed: 0,
    permission: Promise.resolve({ getTracks: () => [mic] }),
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
      getReceivers() { return [audio.receiver]; }
      getTransceivers() { return [audio]; }
      addTransceiver(kind) { assert.equal(kind, "audio"); return audio; }
      async setRemoteDescription(desc) { state.applied++; this.remote = desc; }
      async setLocalDescription() { this.localDescription = { type: this.remote ? "answer" : "offer", sdp }; }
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
      assert.equal(constraints.video, false);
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
    const rtc = new NativeVoiceRtc(reason => failures.push(reason), () => state.current, devices);
    t.after(() => rtc.close());
    return rtc;
  };
  return { state, failures, create, mic, audio, requested: requested.promise, attached: attached.promise };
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
