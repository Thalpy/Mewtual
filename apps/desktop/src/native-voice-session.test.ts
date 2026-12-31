import test from "node:test";
import assert from "node:assert/strict";
import {
  NativeVoiceSession, voiceAttemptId, type VoiceReply, type VoiceRequest, type VoiceRtc, type VoiceState,
} from "./native-voice-session.ts";

const target = {
  server: 4, expectedContext: "scope", channel: "9007199254740993",
  peer: "a".repeat(64), admission: "b".repeat(64), attempt: "c".repeat(32),
};
type Step = VoiceReply | Promise<VoiceReply> | string;
function harness(...steps: Step[]) {
  return makeHarness(false, ...steps);
}
function makeHarness(video: boolean, ...steps: Step[]) {
  let now = 0, current = true;
  const requests: VoiceRequest[] = [], events: string[] = [], states: VoiceState[] = [], ended: string[] = [];
  let failure = () => {}, fresh = () => false;
  const rtc: VoiceRtc = {
    async offer() { events.push("offer"); return "local offer"; },
    async answer(sdp) { events.push("answer " + sdp); return "local answer"; },
    async accept(sdp) { events.push("accept " + sdp); },
    mute(muted) { events.push("mute " + muted); },
    camera(enabled) { events.push("camera " + enabled); },
    close() { events.push("close"); },
    connected: () => false,
  };
  const call = new NativeVoiceSession(video ? { ...target, video: true } : target, {
    request: async request => {
      requests.push(request);
      if (request.action === "end") return { phase: "ended" };
      const step = steps.shift();
      if (!step || typeof step === "string") throw step;
      return step;
    },
    rtc: (failed, valid) => {
      events.push("create");
      failure = failed;
      fresh = valid;
      return rtc;
    },
    current: () => current,
    now: () => now,
    state: state => states.push(state),
    ended: message => ended.push(message),
  });
  return {
    call, rtc, events, requests, states, ended,
    advance: (ms: number) => { now += ms; }, retire: () => { current = false; },
    fail: () => failure(), fresh: () => fresh(),
  };
}
const waiting = { phase: "waiting" } as const;
const offer = { phase: "offer" } as const;
const answer = { phase: "answer", sdp: "remote offer" } as const;
const accept = { phase: "accept", sdp: "remote answer" } as const;
const active = { phase: "active" } as const;

test("no RTC until mutual selection, one offer and one accept, connected only after live RTC", async () => {
  assert.match(voiceAttemptId(), /^[0-9a-f]{32}$/);
  const h = harness("Voice busy.", waiting, offer, "Voice busy.", waiting, accept, accept, accept);
  const { call, rtc, events, requests, states } = h;
  await call.tick();
  await call.tick();
  assert.deepEqual([...events], []);
  assert.deepEqual(states, ["waiting"]);
  call.mute(true);
  await call.tick();
  await call.tick();
  await call.tick();
  assert.deepEqual(requests.slice(0, 5), [
    { ...target, action: "start" }, { ...target, action: "start" }, { ...target, action: "poll" },
    { ...target, action: "offer", sdp: "local offer" }, { ...target, action: "offer", sdp: "local offer" },
  ]);
  await call.tick();
  assert.equal(states.at(-1), "connecting");
  rtc.connected = () => true;
  await call.tick();
  assert.equal(states.at(-1), "connected");
  call.mute(false);
  rtc.connected = () => false;
  await call.tick();
  call.end();
  assert.deepEqual(events, ["create", "mute true", "offer", "accept remote answer", "mute false", "close"]);
  assert.deepEqual(requests.at(-1), { ...target, action: "end" });
  assert.equal(h.ended.length, 1);
});

test("heartbeat continues during permission prompt, submits one answer and handles peer end", async () => {
  const h = harness(answer, answer, answer, active, { phase: "ended" });
  let grant!: (sdp: string) => void;
  h.rtc.answer = sdp => {
    h.events.push("answer " + sdp);
    return new Promise(resolve => { grant = resolve; });
  };
  for (let i = 0; i < 3; i++) {
    h.advance(8000);
    await h.call.tick();
  }
  assert.deepEqual(h.events, ["create", "mute false", "answer remote offer"]);
  grant("local answer");
  await Promise.resolve();
  h.rtc.connected = () => true;
  await h.call.tick();
  assert.deepEqual(h.requests.at(-1), { ...target, action: "answer", sdp: "local answer" });
  assert.equal(h.states.at(-1), "connected");
  await h.call.tick();
  assert.deepEqual(h.ended, ["Voice call ended."]);
  assert.equal(h.events.at(-1), "close");
});

test("hung poll never overlaps, times out, and cannot revive stale audio", async () => {
  let resolve!: (reply: VoiceReply) => void;
  const h = harness(offer, new Promise<VoiceReply>(done => { resolve = done; }));
  await h.call.tick();
  const pending = h.call.tick();
  await h.call.tick();
  assert.equal(h.requests.length, 2);
  h.advance(15_000);
  assert.equal(h.fresh(), false);
  await h.call.tick();
  assert.equal(h.events.at(-1), "close");
  resolve(accept);
  await pending;
  assert.deepEqual(h.requests.map(r => r.action), ["start", "offer", "end"]);
  assert.equal(h.events.some(e => e.startsWith("accept")), false);
});

test("cancelled start finishing after end gets another exact end", async () => {
  let resolve!: (reply: VoiceReply) => void;
  const h = harness(new Promise<VoiceReply>(done => { resolve = done; }));
  const pending = h.call.tick();
  h.call.end();
  resolve(answer);
  await pending;
  assert.deepEqual(h.requests.map(r => r.action), ["start", "end", "end"]);
  assert.deepEqual(h.events, []);
});

test("lost scope, media failure and late permission cannot submit audio", async () => {
  for (const reason of ["retire", "failure", "cancel"]) {
    const h = harness(answer);
    let grant!: (sdp: string) => void;
    h.rtc.answer = () => new Promise(resolve => { grant = resolve; });
    await h.call.tick();
    if (reason === "retire") h.retire();
    if (reason === "failure") h.fail();
    if (reason === "cancel") h.call.end();
    assert.equal(h.fresh(), false);
    grant("late");
    await Promise.resolve();
    await h.call.tick();
    assert.deepEqual(h.requests.map(r => r.action), ["start", "end"]);
    assert.equal(h.events.at(-1), "close");
    assert.equal(h.ended.length, 1);
  }
});

test("busy never renews liveness, long waiting expires even with successful polls", async () => {
  const h = harness(waiting, "Voice busy.", "Voice busy.");
  await h.call.tick();
  h.advance(14_000);
  await h.call.tick();
  h.advance(1000);
  await h.call.tick();
  assert.deepEqual(h.requests.map(r => r.action), ["start", "poll", "end"]);
  const pending = harness(...Array(10).fill(waiting));
  for (let i = 0; i < 10; i++) {
    pending.advance(10_000);
    await pending.call.tick();
  }
  assert.equal(pending.ended.length, 1);
});

test("unexpected phase, switched answer, oversize SDP and raw native errors fail closed", async () => {
  for (const step of [active, accept, { phase: "answer" as const, sdp: "x".repeat(8193) }, "Voice busy. private"]) {
    const h = harness(step);
    await h.call.tick();
    assert.deepEqual(h.events, []);
    assert.equal(h.ended.length, 1);
    assert.doesNotMatch(h.ended[0], /private/);
  }
  const h = harness(offer, waiting, accept, { phase: "accept", sdp: "different" });
  for (let i = 0; i < 4; i++) await h.call.tick();
  assert.equal(h.events.at(-1), "close");
  assert.equal(h.events.includes("accept different"), false);
});

test("video consent persists on every action and camera pause survives setup and busy retry", async () => {
  const h = makeHarness(true, waiting, offer, "Voice busy.", waiting, accept, accept);
  h.rtc.offer = async () => "v".repeat(16384);
  await h.call.tick();
  h.call.camera(false);
  assert.equal(h.events.length, 0);
  await h.call.tick();
  assert.deepEqual(h.events, ["create", "mute false", "camera false"]);
  for (let i = 0; i < 4; i++) await h.call.tick();
  h.call.camera(true);
  h.call.end();
  assert.deepEqual(h.events.slice(-3), ["accept remote answer", "camera true", "close"]);
  assert.deepEqual(h.requests.map(r => r.action), ["start", "poll", "offer", "offer", "poll", "poll", "end"]);
  assert.ok(h.requests.every(r => r.video === true));
});

test("video description byte limit applies in both directions, voice never enables video", async () => {
  const large = "v".repeat(16384);
  const h = makeHarness(true, { phase: "answer", sdp: large }, active);
  await h.call.tick();
  await h.call.tick();
  assert.equal(h.requests[1].video, true);
  assert.equal(h.requests[1].action, "answer");
  h.call.end();
  for (const video of [true, false]) {
    const sdp = video ? large.slice(1) + "é" : large;
    const oversized = makeHarness(video, { phase: "answer", sdp });
    await oversized.call.tick();
    assert.equal(oversized.events.length, 0);
    assert.equal(oversized.ended.length, 1);
    const local = makeHarness(video, offer);
    local.rtc.offer = async () => sdp;
    local.call.camera(true);
    await local.call.tick();
    assert.equal(local.events.at(-1), "close");
    assert.deepEqual(local.requests.map(r => r.action), ["start", "end"]);
    if (!video) assert.ok(local.events.every(e => !e.startsWith("camera")));
  }
});
