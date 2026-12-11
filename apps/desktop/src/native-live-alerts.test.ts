import assert from "node:assert/strict";
import test, { type TestContext } from "node:test";
import { setImmediate } from "node:timers/promises";
import { NativeLiveAlerts, incomingAlertKind, type AlertKind } from "./native-live-alerts.ts";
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

function setup(t: TestContext) {
  t.mock.timers.enable({apis: ["setTimeout"]});
  let now = 0;
  const alerts = new NativeLiveAlerts(() => now);
  t.after(() => alerts.dispose());
  const advance = async (ms: number) => {
    now += ms;
    t.mock.timers.tick(ms);
    await setImmediate();
  };
  return { alerts, advance };
}

const mention = {...notice, action: "e1".repeat(32)};
const options = {
  current: () => true,
  classify: async (): Promise<AlertKind | null> => "message",
  enabled: () => true,
  play: () => {},
};

test("only an eligible live event sounds once, and a lock while reading stays silent", async (t) => {
  const { alerts, advance } = setup(t);
  let current = true, reads = 0;
  const sounds: AlertKind[] = [];
  const eligible = {...options, current: () => current,
    classify: async () => { reads++; return "message" as const; }, play: (kind: AlertKind) => sounds.push(kind) };
  alerts.receive({...notice, action: null}, eligible);
  alerts.receive({...notice, text: "unsolicited"}, eligible);
  alerts.receive(notice, eligible);
  await advance(0);
  alerts.receive(notice, eligible);
  await advance(750);
  alerts.receive(mention, {...eligible, classify: async () => { current = false; return "mention"; }});
  await advance(0);
  alerts.receive({...notice, action: "f1".repeat(32)}, eligible);
  await advance(1_000);
  assert.equal(reads, 1);
  assert.deepEqual(sounds, ["message"]);
});

test("concurrent server bursts keep independent cooldowns and a muted group uses no read", async (t) => {
  const { alerts, advance } = setup(t);
  const other = { ...notice, server: 2, context: "99".repeat(32) };
  const sounds: number[] = [];
  const audible = { ...options, classify: async () => "mention" as const,
    play: (_kind: string, target: {server: number}) => sounds.push(target.server) };
  let mutedReads = 0;
  alerts.receive({...other, action: "33".repeat(32)}, { ...audible, current: () => false, classify: async () => { mutedReads++; return "message"; } });
  alerts.receive(notice, audible);
  alerts.receive(other, audible);
  alerts.receive({...notice, action: "11".repeat(32)}, audible);
  await advance(0);
  await advance(250);
  assert.equal(mutedReads, 0);
  assert.deepEqual(sounds, [1, 2]);
});

for (const ordinaryEnabled of [false, true]) {
  test(`an enabled mention takes priority with ordinary sounds ${ordinaryEnabled ? "enabled" : "muted"}`, async (t) => {
    const { alerts, advance } = setup(t);
    const sounds: AlertKind[] = [];
    const audible = { ...options, enabled: (kind: AlertKind) => kind === "mention" || ordinaryEnabled,
      play: (kind: AlertKind) => sounds.push(kind) };
    alerts.receive(notice, audible);
    await advance(0);
    await advance(100);
    const second = { ...audible, classify: async () => "mention" as const };
    alerts.receive(mention, second);
    await advance(150);
    alerts.receive(mention, second);
    await advance(1_000);
    assert.deepEqual(sounds, ["mention"]);
  });
}

test("a mention waits behind an active read, retries history Busy, and rings once", async (t) => {
  const { alerts, advance } = setup(t);
  const first = Promise.withResolvers<null>();
  const sounds: AlertKind[] = [];
  let attempts = 0;
  const audible = { ...options, classify: async () => {
    if (++attempts === 1) throw "Chat history is busy. Try again.";
    return "mention" as const;
  }, play: (kind: AlertKind) => sounds.push(kind) };
  alerts.receive(notice, { ...options, classify: () => first.promise });
  alerts.receive(mention, audible);
  alerts.receive(mention, audible);
  await advance(250);
  assert.equal(attempts, 0);
  first.resolve(null);
  await advance(0);
  assert.equal(attempts, 1);
  await advance(250);
  assert.equal(attempts, 2);
  assert.deepEqual(sounds, ["mention"]);
});

test("a flood can retain only four jobs for one admission", async (t) => {
  const { alerts, advance } = setup(t);
  const first = Promise.withResolvers<null>();
  let reads = 0;
  const read = { ...options, classify: async () => { reads++; return first.promise; } };
  for (let i = 0; i < 12; i++) alerts.receive({...notice, action: i.toString(16).padStart(64, "0")}, read);
  await advance(0);
  assert.equal(reads, 1);
  first.resolve(null);
  await advance(0);
  for (let i = 0; i < 6; i++) await advance(250);
  assert.equal(reads, 4);
  // A hint that fell outside the bound was never recorded as classified.
  alerts.receive({...notice, action: "b".padStart(64, "0")}, read);
  await advance(0);
  assert.equal(reads, 5);
});

test("disposal cancels queued reads and deferred sounds", async (t) => {
  const { alerts, advance } = setup(t);
  let reads = 0;
  const read = { ...options, classify: async () => { reads++; return "message" as const; },
    play: () => assert.fail("The retired session sounded") };
  alerts.receive(notice, read);
  await advance(0);
  alerts.receive(mention, read);
  alerts.dispose();
  await advance(10_000);
  assert.equal(reads, 1);
});
