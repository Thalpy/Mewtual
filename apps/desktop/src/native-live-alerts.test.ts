import assert from "node:assert/strict";
import test from "node:test";
import { NativeLiveAlerts, incomingAlertKind } from "./native-live-alerts.ts";
import type { NativeReceived } from "./native-text-history.ts";

const notice = { server: 1, context: "a1".repeat(32), channel: "1", action: "b1".repeat(32) };
const peer = "c1".repeat(32), me = "d1".repeat(32);
const message: NativeReceived = { action: notice.action, text: "hi", certainty: "proven", presentation: { signer: peer, presented_ms: "123", reply_to: null } };

test("live alerts classify the selected incoming message and ignore self and held projections", () => {
  assert.equal(incomingAlertKind(message, me, "Rowan", false), "message");
  assert.equal(incomingAlertKind(message, me, "Rowan", true), "mention");
  assert.equal(incomingAlertKind({...message, text: "hi @[Rowan]"}, me, "Rowan", false), "mention");
  assert.equal(incomingAlertKind(message, peer, "Rowan", false), null);
  assert.equal(incomingAlertKind({...message, replyAllowed: false}, me, "Rowan", false), null);
  assert.equal(incomingAlertKind(null, me, "Rowan", false), null);
});

test("only an eligible live event sounds once, and a lock while reading stays silent", async () => {
  const alerts = new NativeLiveAlerts();
  let current = true, time = 0, reads = 0;
  const sounds: string[] = [];
  const options = { now: () => time, current: () => current, classify: async () => { reads++; return "message" as const; }, play: (kind: string) => sounds.push(kind) };
  await alerts.receive({...notice, action: null}, options);
  await alerts.receive({...notice, text: "unsolicited"}, options);
  await alerts.receive(notice, options);
  await alerts.receive(notice, options);
  time = 1000;
  await alerts.receive({...notice, action:"e1".repeat(32)}, {...options, classify: async () => { current = false; return "mention"; }});
  await alerts.receive({...notice, action:"f1".repeat(32)}, options);
  assert.equal(reads, 1);
  assert.deepEqual(sounds, ["message"]);
});

test("concurrent server bursts keep independent cooldowns and a muted group uses no read", async () => {
  const alerts = new NativeLiveAlerts();
  const other = { ...notice, server: 2, context: "99".repeat(32) };
  const sounds: number[] = [];
  const options = { now: () => 42, current: () => true, classify: async () => "mention" as const,
    play: (_kind: string, target: {server: number}) => sounds.push(target.server) };
  let mutedReads = 0;
  await alerts.receive({...other, action: "33".repeat(32)}, { ...options, current: () => false, classify: async () => { mutedReads++; return "message"; } });
  assert.equal(mutedReads, 0);
  await alerts.receive(notice, options);
  await alerts.receive(other, options);
  await alerts.receive({...notice, action:"11".repeat(32)}, options);
  assert.deepEqual(sounds, [1, 2]);
});
