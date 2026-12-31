import test from "node:test";
import assert from "node:assert/strict";
import { NativeGroupSession, type GroupRequest } from "./native-group-session.ts";
import type { VoiceReply, VoiceState } from "./native-voice-session.ts";

const target = {
  server: 1, expectedContext: "e".repeat(64), channel: "777", attempt: "0a".repeat(16),
  peer: "a".repeat(64), admission: "b".repeat(64), otherPeer: "c".repeat(64), otherAdmission: "d".repeat(64),
};
type Reply = VoiceReply | Promise<VoiceReply> | string;
const offer = { phase: "offer" } as const;
const waiting = { phase: "waiting" } as const;
const answer = { phase: "answer", sdp: "offer" } as const;
const accept = { phase: "accept", sdp: "answer" } as const;
const active = { phase: "active" } as const;

function harness(a: Reply[], b: Reply[], video = true) {
  let current = true;
  let now = 0;
  const requests: GroupRequest[] = [], states: VoiceState[] = [], events: string[] = [], ended: string[] = [];
  const fail: Array<() => void> = [], valid: Array<() => boolean> = [];
  const connected = [false, false];
  const call = new NativeGroupSession(video ? { ...target, video: true } : target, {
    current: () => current,
    request: async r => {
      requests.push(r);
      if (r.action === "end") return { phase: "ended" };
      const reply = (r.peer === target.peer ? a : b).shift();
      if (!reply || typeof reply === "string") throw reply;
      return reply;
    },
    now: () => now,
    ended: message => ended.push(message),
    state: next => states.push(next),
    rtc: () => ({
      edge(i, failed, fresh) {
        fail[i] = failed;
        valid[i] = fresh;
        events.push("edge " + i);
        return {
          offer: async () => { events.push("offer " + i); return "local offer"; },
          answer: async sdp => { events.push("answer " + i + " " + sdp); return "local answer"; },
          accept: async sdp => { events.push("accept " + i + " " + sdp); },
          mute: muted => events.push("mute " + i + " " + muted),
          camera: enabled => events.push("camera " + i + " " + enabled),
          connected: () => connected[i],
          close: () => events.push("close " + i),
        };
      },
      startSending() { events.push("start sending"); return true; },
      close: () => events.push("close group"),
    }),
  });
  return { call, requests, states, events, ended, fail, valid, connected,
    advance: (ms: number) => { now += ms; }, retire: () => { current = false; } };
}

test("group pins both other admissions, rotates first attempt and shares media controls", async () => {
  const h = harness([offer, waiting, accept, accept, accept], [answer, active, active, active, active]);
  h.call.mute(true);
  h.call.camera(false);
  await h.call.tick();
  assert.deepEqual(h.events.slice(0, 2), ["edge 0", "edge 1"]);
  for (const i of [0, 1]) {
    assert.ok(h.events.includes("mute " + i + " true"));
    assert.ok(h.events.includes("camera " + i + " false"));
  }
  h.connected[0] = true;
  for (let i = 0; i < 3; i++) await h.call.tick();
  assert.ok(!h.states.includes("connected"));
  assert.ok(!h.events.includes("start sending"));
  h.connected[1] = true;
  await h.call.tick();
  assert.equal(h.states.at(-1), "connected");
  assert.ok(h.events.includes("start sending"));
  assert.deepEqual(h.requests.slice(0, 4).map(r => [r.peer, r.action]),
    [[target.peer, "start"], [target.otherPeer, "start"], [target.otherPeer, "answer"], [target.peer, "offer"]]);
  h.call.mute(false);
  h.call.camera(true);
  assert.deepEqual(h.events.slice(-4), ["mute 0 false", "mute 1 false", "camera 0 true", "camera 1 true"]);
  h.fail[1]();
  h.call.end();
  assert.equal(h.ended.length, 1);
  assert.equal(h.events.filter(e => e === "close group").length, 1);
  assert.deepEqual(h.requests.slice(-2).map(r => r.action), ["end", "end"]);
  for (const request of h.requests) {
    const { action, sdp, ...scope } = request;
    assert.deepEqual(scope, request.peer === target.peer ? { ...target, video: true }
      : { ...target, video: true, peer: target.otherPeer, admission: target.otherAdmission,
          otherPeer: target.peer, otherAdmission: target.admission });
  }
});

test("no overlapping polls, hung first start cannot prevent expiry or exact End on both legs", async () => {
  let finish!: (reply: VoiceReply) => void;
  const h = harness([new Promise<VoiceReply>(resolve => { finish = resolve; })], [waiting], false);
  const pending = h.call.tick();
  await h.call.tick();
  assert.equal(h.requests.length, 1);
  h.advance(15_000);
  await h.call.tick();
  assert.deepEqual(h.requests.map(r => r.action), ["start", "end", "end"]);
  assert.ok(h.requests.every(r => !("video" in r)));
  finish(offer);
  await pending;
  assert.equal(h.events.includes("offer 0"), false);
  assert.equal(h.requests.at(-1)?.action, "end");
  assert.equal(h.ended.length, 1);
});

test("one busy leg cannot borrow the other peer's heartbeat or downgrade into a pair", async () => {
  const h = harness([waiting, waiting, waiting], ["Voice busy.", "Voice busy.", waiting]);
  await h.call.tick();
  h.advance(10_000);
  await h.call.tick();
  h.advance(5_000);
  await h.call.tick();
  assert.deepEqual(h.events, ["edge 0", "edge 1", "close group"]);
  assert.equal(h.ended.length, 1);
});

test("roster loss and peer departure terminate the whole group, even before media", async () => {
  for (const retired of [false, true]) {
    const h = harness([waiting, waiting], [waiting, { phase: "ended" }]);
    await h.call.tick();
    if (retired) h.retire();
    await h.call.tick();
    assert.ok(h.valid.every(fresh => !fresh()));
    assert.equal(h.ended.length, 1);
    assert.deepEqual(h.requests.slice(-2).map(r => r.peer), [target.peer, target.otherPeer]);
  }
});

test("a busy leg cannot lend a stale connected player to the other leg", async () => {
  const busy = Promise.withResolvers();
  const h = harness([answer, active, busy.promise], [answer, active, active]);
  await h.call.tick();
  h.connected[0] = true;
  await h.call.tick();
  const pending = h.call.tick();
  h.connected[0] = false;
  h.connected[1] = true;
  busy.reject("Voice busy.");
  await pending;
  assert.ok(!h.states.includes("connected"));
  assert.ok(!h.events.includes("start sending"));
  assert.equal(h.ended.length, 1);
  assert.ok(h.events.includes("close group"));
  assert.ok(h.events.includes("close 0") && h.events.includes("close 1"));
});
