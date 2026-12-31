import test from "node:test";
import assert from "node:assert/strict";
import { NativeVoiceRoom, type RoomMember, type RoomPresence, type RoomRequest, type RoomSnapshot } from "./native-voice-room.ts";
import type { VoiceReply, VoiceRtc } from "./native-voice-session.ts";

const scope = { server: 1, expectedContext: "0a".repeat(32), channel: "121", attempt: "fa".repeat(16) };
const a = { peer: "a".repeat(64), admission: "1".repeat(64), nonce: "3".repeat(64), video: true };
const b = { peer: "b".repeat(64), admission: "2".repeat(64), nonce: "4".repeat(64), video: true };
const present = (...members: RoomMember[]): RoomPresence => ({ phase: "room", full: false, members });
const wait = { phase: "waiting" } as const;
function harness(video = false) {
  let id = 0, now = 0;
  const requests: RoomRequest[] = [], states: RoomSnapshot[] = [], ended: string[] = [], events: string[] = [];
  const config = {
    current: true, allowed: true, busyPeer: "", presence: present() as RoomPresence | Promise<RoomPresence> | string,
    media: wait as VoiceReply | Promise<VoiceReply> | string, failed: () => {},
  };
  function edge(): VoiceRtc {
    return {
      offer: async () => { events.push("offer"); return "offer"; },
      answer: async () => "answer",
      accept: async () => {},
      mute: value => events.push("mute " + value),
      camera: value => events.push("camera " + value),
      connected: () => true,
      close: () => events.push("close"),
    };
  }
  const room = new NativeVoiceRoom(video ? { ...scope, video: true } : scope, {
    now: () => now, attemptId: () => (++id).toString(16).padStart(32, "0"),
    current: () => config.current, allowed: () => config.allowed,
    request: async request => {
      requests.push(request);
      if (request.action === "leave" || request.action === "end") return { phase: "ended" };
      if ("peer" in request && request.peer === config.busyPeer) throw "Voice busy.";
      const result = request.action === "room" ? config.presence : config.media;
      if (typeof result === "string") throw result;
      return result;
    },
    state: state => states.push(state), ended: message => ended.push(message),
    rtc: (failed, _fresh, video) => {
      config.failed = failed;
      events.push("pair " + video);
      return edge();
    },
    groupRtc: video => {
      events.push("group " + video);
      return { edge, startSending: () => true, close: () => events.push("close group") };
    },
  });
  return { requests, events, states, ended, config, room, advance: (ms: number) => { now += ms; } };
}

test("room outlives pair and trio media, binds a fresh attempt per change and stable seats", async () => {
  const h = harness(true);
  await h.room.tick();
  assert.deepEqual(h.requests, [{ ...scope, action: "room", video: true }]);
  assert.equal(h.states.at(-1)?.phase, "alone");
  assert.equal(h.events.length, 0);
  h.config.presence = present(a);
  await h.room.tick();
  h.config.presence = present(b, a);
  await h.room.tick();
  assert.deepEqual(h.states.at(-1)?.members, [a, b]);
  h.config.presence = present(a, b);
  await h.room.tick();
  h.config.presence = present(b);
  await h.room.tick();
  h.config.presence = present();
  await h.room.tick();
  assert.equal(h.states.at(-1)?.phase, "alone");
  assert.equal(h.ended.length, 0);
  assert.equal(h.events.filter(e => e === "close group").length, 1);
  const media = h.requests.filter(r => "room" in r);
  assert.ok(media.every(r => r.room === scope.attempt && r.attempt !== scope.attempt && r.video === true));
  const starts = media.filter(r => r.action === "start");
  assert.deepEqual(starts.map(r => r.peer), [a.peer, a.peer, b.peer, b.peer]);
  assert.equal(new Set(starts.map(r => r.attempt)).size, 3);
  assert.deepEqual(starts.map(r => "otherPeer" in r ? r.otherPeer : ""), ["", b.peer, a.peer, ""]);
  assert.equal(media.filter(r => r.action === "end").length, 4);
  h.room.end();
  assert.deepEqual(h.requests.at(-1), { ...scope, action: "leave", video: true });
});

test("video requires unanimous opt-in, camera pause and push-to-talk survive every restart", async () => {
  const h = harness(true);
  h.room.camera(false);
  h.room.mute(true);
  h.config.media = { phase: "offer" };
  h.config.presence = present({ ...a, video: false });
  await h.room.tick();
  assert.deepEqual(h.events, ["pair false", "mute true", "offer"]);
  h.config.presence = present(a);
  await h.room.tick();
  assert.deepEqual(h.events.slice(-5), ["close", "pair true", "mute true", "camera false", "offer"]);
  h.config.presence = present(a, b);
  await h.room.tick();
  assert.deepEqual(h.events.slice(-7), ["group true", "mute true", "camera false", "offer", "mute true", "camera false", "offer"]);
  h.config.presence = present({ ...a, video: false }, b);
  await h.room.tick();
  assert.equal(h.states.at(-1)?.video, false);
  assert.equal(h.events.includes("camera true"), false);
  h.room.end();
});

test("peer rejoin and peer failures reconnect, locally selected voice never upgrades", async () => {
  const h = harness();
  h.config.presence = present(a);
  h.config.media = { phase: "offer" };
  await h.room.tick();
  const oldFailure = h.config.failed;
  oldFailure();
  assert.equal(h.states.at(-1)?.phase, "retrying");
  await h.room.tick();
  assert.equal(h.requests.filter(r => r.action === "start").length, 1);
  h.advance(1000);
  await h.room.tick();
  h.config.presence = present({ ...a, nonce: "7".repeat(64) });
  await h.room.tick();
  oldFailure();
  assert.equal(h.requests.filter(r => r.action === "start").length, 3);
  assert.ok(h.requests.every(r => !("video" in r)));
  assert.equal(h.ended.length, 0);
  assert.equal(h.states.at(-1)?.phase, "connecting");
  h.room.end();
});

test("full, malformed and duplicate room membership all leave without creating media", async () => {
  for (const presence of [{ ...present(), full: true }, present(a, b, a), present(a, a),
    present({ ...a, nonce: "" }), present({ ...a, admission: "" }), present({ ...a, peer: "" })]) {
    const h = harness();
    h.config.presence = presence;
    await h.room.tick();
    assert.deepEqual(h.requests.map(r => r.action), ["room", "leave"]);
    assert.equal(h.ended.length, 1);
    assert.equal(h.events.length, 0);
  }
});

test("unresolved roster retires media until current again, route loss always leaves", async () => {
  const h = harness();
  h.config.media = { phase: "offer" };
  h.config.presence = present(a);
  await h.room.tick();
  h.config.allowed = false;
  await h.room.tick();
  assert.equal(h.events.at(-1), "close");
  assert.deepEqual(h.states.at(-1), { members: [], video: false, phase: "syncing" });
  h.config.allowed = true;
  await h.room.tick();
  assert.equal(h.requests.filter(r => r.action === "start").length, 2);
  h.config.current = false;
  await h.room.tick();
  assert.equal(h.requests.at(-1)?.action, "leave");
});

test("pending join cannot undo Leave and busy or hung presence never renews liveness", async () => {
  for (const cancel of [true, false]) {
    const h = harness();
    let resolve!: (p: RoomPresence) => void;
    h.config.presence = new Promise<RoomPresence>(done => { resolve = done; });
    const pending = h.room.tick();
    await h.room.tick();
    if (cancel) h.room.end();
    else { h.advance(15_000); await h.room.tick(); }
    resolve(present(a));
    await pending;
    assert.deepEqual(h.requests.map(r => r.action), ["room", "leave", "leave"]);
    assert.equal(h.ended.length, 1);
  }
  const h = harness();
  h.config.presence = "Voice busy.";
  await h.room.tick();
  h.advance(15_000);
  await h.room.tick();
  assert.equal(h.requests.at(-1)?.action, "leave");
});

test("stale media result cannot outlive a peer departure or close the next attempt", async () => {
  const h = harness();
  let resolve!: (reply: VoiceReply) => void;
  h.config.presence = present(a);
  h.config.media = new Promise<VoiceReply>(done => { resolve = done; });
  const pending = h.room.tick();
  for (let i = 0; i < 5; i++) await Promise.resolve();
  h.config.presence = present(b);
  h.config.media = wait;
  await h.room.tick();
  resolve({ phase: "offer" });
  await pending;
  assert.equal(h.events.length, 0);
  assert.deepEqual(h.states.at(-1)?.members, [b]);
  assert.equal(h.requests.at(-1)?.attempt, h.requests[1].attempt);
  assert.equal(h.ended.length, 0);
  h.room.end();
});

for (const group of [false, true]) for (const hung of [false, true]) {
  test(`media expires before ${hung ? "hung" : "busy"} presence on ${group ? "one group leg" : "a pair"}`, async () => {
    const h = harness(true);
    const roster = group ? present(a, b) : present(a);
    h.config.presence = roster;
    h.config.media = { phase: "answer", sdp: "offer" };
    await h.room.tick();
    h.config.media = { phase: "active" };
    await h.room.tick();
    assert.equal(h.states.at(-1)?.phase, "connected");

    // Presence and (in a group) the other leg succeed at t=14. The
    // first leg has had no successful response since t=0.
    h.config.busyPeer = a.peer;
    h.advance(14_000);
    await h.room.tick();
    assert.equal(h.states.at(-1)?.phase, "connected");
    let release!: (p: RoomPresence) => void;
    h.config.presence = hung ? new Promise<RoomPresence>(done => { release = done; }) : "Voice busy.";
    const blocked = h.room.tick();
    if (!hung) await blocked;
    const sent = h.requests.length;
    h.advance(1000);
    const expiry = h.room.tick();
    // Synchronous teardown must not wait for a presence reply or drive a
    // new poll on a stale view. The room itself remains enrolled.
    assert.equal(h.events.filter(event => event === "close").length, group ? 2 : 1);
    assert.equal(h.states.at(-1)?.phase, "retrying");
    assert.equal(h.ended.length, 0);
    assert.ok(h.requests.slice(sent).every(r => r.action === "room" || r.action === "end"));
    if (hung) release(roster);
    await Promise.all([blocked, expiry]);
    assert.equal(h.states.at(-1)?.phase, "retrying");
    assert.equal(h.requests.filter(r => r.action === "start").length, group ? 2 : 1);
    h.room.end();
  });
}
