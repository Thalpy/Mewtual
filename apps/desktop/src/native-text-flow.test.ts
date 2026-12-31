// Regressions for what the reader and the writer keep across the native text
// boundary. Each runs App's own functions through the shared fixture.
import test from "node:test";
import assert from "node:assert/strict";
import { pendingManagerApp, deferred, settle } from "./pending-manager-fixture.test.ts";

const context = "03".repeat(32), signer = "02".repeat(32);
const id = (n: number) => n.toString(16).padStart(64, "0");
const own = { ordinal: "0", action: "01".repeat(32), signer, channel: "9", presented_ms: "123", status: "pending",
  body: { kind: "create", text: "original", reply_to: null } };
const savedReply = (args: Record<string, unknown>) =>
  ({ backend: "text-v2", disposition: "saved-local", retry_token: args.retryToken, message_id: own.action, ordinal: "0" });
const body = (action: string, ms: number, scope = "received-archive") => ({ backend: "text-v2", scope,
  item: { action, text: `at ${ms}`, certainty: "proven", presentation: { signer, presented_ms: String(ms), reply_to: null } } });
const index = (ids: string[], more: boolean) =>
  ({ backend: "text-v2", scope: "received-archive-index", available: true, ids, more });
const selected = (status: string, text = "original") => ({ backend: "text-v2", scope: "own-message-revision",
  action: own.action, scanning: false, item: { revision: own.action, text, status } });

async function openChat(initial: unknown = {}) {
  const app = pendingManagerApp(initial);
  await app.hydrate();
  app.nativeConversation(7, "9", context);
  return app;
}

/** Serve an archive in ActionId order, as native does, whatever its times are. */
async function scan(app: Awaited<ReturnType<typeof openChat>>, times: number[], first = false) {
  for (let start = 0; start < times.length; start += 8) {
    const page = times.slice(start, start + 8);
    app.nativeArchivePages(index(page.map((_, n) => id(start + n)), start + 8 < times.length),
      ...page.map((ms, n) => body(id(start + n), ms)));
    await app.nativeArchiveRefresh(!first || start > 0);
  }
}

async function openOwn(app: Awaited<ReturnType<typeof openChat>>, status = "submitted") {
  app.nativeHistory({ backend: "text-v2", scope: "own-saved-originals", next: "1", end_exclusive: "1", items: [own] });
  app.nativeOwnHistory(selected(status));
  await app.nativeRefresh();
  if (!app.nativeOwn().messages[own.action]) await app.nativeReadOwn(own.action);
  assert.equal(app.nativeOwn().messages[own.action].item.text, "original");
}

test("the archive window keeps the newest message even when its ActionId sorts first", async () => {
  const app = await openChat();
  // The first record is the newest of 72. Paging by hash used to evict it.
  await scan(app, Array.from({ length: 72 }, (_, n) => n === 0 ? 9_000 : n), true);
  const shown = app.archive().items.map((item: { text: string }) => item.text);
  assert.equal(shown.length, 64);
  assert.ok(shown.includes("at 9000"));
  assert.ok(!shown.includes("at 1"), "the oldest rows make room");
  assert.equal(app.archive().truncated, true);
  app.done();
});

test("earlier messages widen the archive window instead of looping over the same rows", async () => {
  const app = await openChat();
  const times = Array.from({ length: 72 }, (_, n) => n === 0 ? 9_000 : n);
  await scan(app, times, true);
  app.olderArchive();
  assert.equal(app.archive()?.items.length, 64, "the reader keeps the rows on screen");
  assert.equal(app.archive().after, null);
  assert.equal(app.archive().more, true);
  await scan(app, times);
  assert.equal(app.archive().items.length, 72);
  assert.equal(app.archive().truncated, false, "nothing older is left to offer");
  app.done();
});

test("a live row evicted by newer arrivals stays reachable", async () => {
  const app = await openChat();
  app.nativeArchivePages(index([], false));
  await app.nativeArchiveRefresh();
  // The newest arrives first, then 64 older posts finish catching up.
  const times = [9_000, ...Array.from({ length: 64 }, (_, n) => n + 1)];
  app.nativeHistory(...times.map((ms, n) => body(id(n), ms, "received-live")));
  for (let n = 0; n < times.length; n++)
    await app.receiveNotice({ server: 7, channel: "9", context, action: id(n) });
  const live = app.received().map((item: { text: string }) => item.text);
  assert.equal(live.length, 64);
  assert.ok(live.includes("at 9000"));
  assert.deepEqual(app.archive().items.map((item: { text: string }) => item.text), ["at 1"]);

  // A window that is already full drops its oldest row and says so.
  await scan(app, Array.from({ length: 64 }, (_, n) => 5_000 + n), true);
  assert.equal(app.archive().truncated, false);
  const more = Array.from({ length: 65 }, (_, n) => 100 + n);
  app.nativeHistory(...more.map((ms, n) => body(id(1_000 + n), ms, "received-live")));
  for (let n = 0; n < more.length; n++)
    await app.receiveNotice({ server: 7, channel: "9", context, action: id(1_000 + n) });
  assert.equal(app.archive().items.length, 64);
  assert.equal(app.archive().truncated, true);
  app.done();
});

for (const reply of [null, "05".repeat(32)]) {
  test(`a send sealed after a server switch clears its ${reply ? "reply" : "message"} draft`, async () => {
    const app = await openChat();
    const seal = deferred();
    app.compose("original");
    if (reply) app.reply(reply);
    app.holdSave(seal.promise);
    app.answer(async args => savedReply(args));
    const sending = app.manualSend();
    app.switchNative(8, "10", "06".repeat(32));
    seal.resolve();
    await sending;
    await settle();
    assert.equal(app.state().submissions[0].args.replyTo, reply);
    assert.equal(app.state().drafts["7:9"] ?? "", "", "the sent text must not come back as a draft");
    app.done();
  });
}

test("a draft edited after the press survives the switch and the seal", async () => {
  const app = await openChat();
  const seal = deferred();
  app.compose("original");
  app.holdSave(seal.promise);
  app.answer(async args => savedReply(args));
  const sending = app.manualSend();
  app.compose("original, and more");
  app.switchNative(8, "10", "06".repeat(32));
  seal.resolve();
  await sending;
  await settle();
  assert.equal(app.state().drafts["7:9"], "original, and more");
  app.done();
});

test("an oversized message or edit is refused in plain words before it is queued", async () => {
  const app = await openChat();
  await openOwn(app);
  const long = "🐈".repeat(2049); // 8,196 bytes in 4,098 UTF-16 units
  app.compose(long);
  assert.equal(await app.manualSend(), "refused");
  assert.match(app.state().error, /8,192/);
  assert.equal(app.state().draft, long);
  assert.equal(await app.submitNativeChange(own.action, own.action, long), false);
  await settle();
  assert.match(app.state().error, /8,192/);
  assert.deepEqual(app.state().nativeTextIntents, {});
  assert.equal(app.nativeOwn().messages[own.action].item.text, "original");
  app.answer(async args => savedReply(args));
  assert.equal(await app.submitNativeChange(own.action, own.action, "🐈".repeat(2048)), true, "the exact limit is allowed");
  await settle();
  app.done();
});

test("a full queue reports that an edit was not kept and leaves its row readable", async () => {
  const nativeTextIntents = Object.fromEntries(Array.from({ length: 16 }, (_, n) => {
    const token = id(n + 1);
    return [token, { kind: "create", token, server: 7, channel: "9", expectedContext: context, text: `queued ${n}` }];
  }));
  const app = await openChat({ version: 4, nativeTextIntents });
  await openOwn(app);
  assert.equal(await app.submitNativeChange(own.action, own.action, "typed edit"), false);
  await settle();
  assert.match(app.state().error, /16 chat changes/);
  assert.equal(Object.keys(app.state().nativeTextIntents).length, 16);
  assert.equal(app.nativeOwn().messages[own.action].item.text, "original");
  app.done();
});

test("archive paging passes a record that keeps failing, retries it later and then stops", async () => {
  const app = await openChat();
  const failure = () => new Error("The saved message could not be opened.");
  const ids = Array.from({ length: 8 }, (_, n) => id(n));
  const page = () => app.nativeArchivePages(index(ids, true), failure(), ...ids.slice(1).map((action, n) => body(action, n + 1)));
  for (let turn = 0; turn < 3; turn++) {
    assert.equal(app.archive()?.after ?? null, null, "a possibly transient failure holds the page first");
    page();
    await app.nativeArchiveRefresh(turn > 0);
  }
  assert.equal(app.archive().after, ids[7]);
  assert.match(app.archive().note, /could not be loaded/);
  app.nativeArchivePages(index([id(20)], false), body(id(20), 20));
  await app.nativeArchiveRefresh(true);
  assert.equal(app.archive().items.length, 8, "later history is no longer hidden");
  assert.equal(app.archive().more, false);
  assert.equal(app.archive().retry, true);
  let turns = 0;
  while (app.archive().retry && turns < 20) {
    app.nativeArchivePages(failure());
    await app.nativeArchiveRefresh(true);
    turns++;
  }
  assert.ok(turns > 0 && turns < 10, `${turns} bounded retries`);
  assert.match(app.archive().note, /could not be loaded/, "the gap stays disclosed");
  app.done();
});

test("a passed record appears once a later retry succeeds", async () => {
  const app = await openChat();
  for (let turn = 0; turn < 3; turn++) {
    app.nativeArchivePages(index([id(1)], false), new Error("The saved message could not be opened."));
    await app.nativeArchiveRefresh(turn > 0);
  }
  app.nativeArchivePages(body(id(1), 1));
  await app.nativeArchiveRefresh(true);
  assert.equal(app.nativeArchiveCalls().at(-1).archivedAction, id(1));
  assert.equal(app.archive().items.length, 1);
  assert.equal(app.archive().retry, false);
  assert.equal(app.archive().note, null);
  app.done();
});

test("a busy record always holds the page, however often it is retried", async () => {
  const app = await openChat();
  const busy = new Error("Chat history is busy. Try again.");
  for (let turn = 0; turn < 5; turn++) {
    app.nativeArchivePages(index([id(1), id(2)], true), new Error("The saved message could not be opened."), busy, busy, busy, busy);
    await app.nativeArchiveRefresh(turn > 0);
    assert.equal(app.archive().after, null);
    assert.equal(app.archive().retry, true);
  }
  app.done();
});

test("a pending recheck keeps the message readable through contention and partial scans", async () => {
  const app = await openChat();
  await openOwn(app, "pending");
  app.nativeOwnHistory(new Error("Chat history is busy. Try again."));
  await app.nativeReadOwn(own.action);
  assert.equal(app.nativeOwn().messages[own.action]?.item?.text, "original");
  app.nativeOwnHistory(...Array.from({ length: 16 }, () => ({ ...selected("pending"), scanning: true, item: null })));
  await app.nativeReadOwn(own.action);
  assert.equal(app.nativeOwn().messages[own.action].item?.text, "original");
  assert.equal(app.nativeOwn().messages[own.action].refreshPending, true, "an unfinished scan is continued");
  app.nativeOwnHistory(selected("submitted"));
  await app.nativeReadOwn(own.action);
  assert.deepEqual(app.nativeOwn().messages[own.action], { scanning: false, item: selected("submitted").item });
  app.done();
});
