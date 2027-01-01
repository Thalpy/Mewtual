// Regressions for what the reader and the writer keep across the native text
// boundary. Each runs App's own functions through the shared fixture.
import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import ts from "typescript";
import { flushSync, mount, unmount } from "svelte";
import { fromStore, writable } from "svelte/store";
import NativeSavedChat from "./NativeSavedChat.svelte";
import { retryNativeArchiveGaps, type NativeOriginal, type NativeOwnMessage } from "./native-text-history.ts";
import { pendingManagerApp, deferred, settle } from "./pending-manager-fixture.test.ts";
const w = window as Window & typeof globalThis;
Object.assign(globalThis, { HTMLMediaElement: w.HTMLMediaElement, HTMLInputElement: w.HTMLInputElement, HTMLTextAreaElement: w.HTMLTextAreaElement });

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

type App = Awaited<ReturnType<typeof openChat>>;
type ArchiveCall = { archiveAfter?: string | null; archivedAction?: string };

/** `count` received messages whose ActionIds say nothing about their age. */
const records = (count: number) => new Map(Array.from({ length: count }, (_, n) => {
  const ms = (n * 7919) % count + 1;
  return [id(n), body(id(n), ms)] as const;
}));

/** Answer every archive read from `stored`, as native does: an index in ActionId
 * order, and one body for each action. A deleted record has no body. */
function serve(app: App, stored: ReadonlyMap<string, unknown>) {
  const answer = { then(resolve: (value: unknown) => void) {
    const { archiveAfter: after, archivedAction: action } = app.nativeArchiveCalls().at(-1) as ArchiveCall;
    if (action) return resolve(stored.get(action) ?? { backend: "text-v2", scope: "received-archive", item: null });
    const rest = [...stored.keys()].sort().filter(key => !after || key > after);
    resolve(index(rest.slice(0, 8), rest.length > 8));
  } };
  app.nativeArchivePages(...Array.from({ length: 4_500 }, () => answer));
}

/** Let the pane's scheduler run until the scan has nothing left to read. */
async function finishScan(app: App) {
  let turns = 0;
  for (let page = app.archive(); (page.more || page.fill) && turns < 600; page = app.archive()) {
    await app.nativeArchiveRefresh(true);
    turns++;
  }
  assert.ok(turns < 600, "the scan ends");
}

/** Count the reads that `work` causes. */
async function archiveReads(app: App, work: () => Promise<unknown>) {
  const from = app.nativeArchiveCalls().length;
  await work();
  const calls = app.nativeArchiveCalls().slice(from) as ArchiveCall[];
  const bodies = calls.filter(call => "archivedAction" in call).length;
  return { bodies, pages: calls.length - bodies };
}

/** Native's full rescan notice, followed by the scan that it asks for. */
async function rescan(app: App) {
  await app.receiveNotice({ server: 7, channel: "9", context, action: null });
  assert.equal(app.archive().items.length, 0, "no remembered row is shown before native returns it");
  await app.loadRequestedNativeArchive();
  await finishScan(app);
}

const shownTimes = (app: App): number[] => app.archive().items
  .map((item: { presentation: { presented_ms: string } }) => Number(item.presentation.presented_ms))
  .sort((a: number, b: number) => b - a);
/** The `count` newest times when `records` numbers them up to `newest`. */
const newestTimes = (newest: number, count: number) => Array.from({ length: count }, (_, n) => newest - n);

/** Press "Earlier messages" with the callback that App really gives the pane. */
function readEarlier(app: App, background = false): Promise<void> {
  const source = readFileSync(new URL("./App.svelte", import.meta.url), "utf8");
  const callback = source.match(/readEarlier=\{(async \(background = false\) => \{[\s\S]*?\n {14}\})\}/);
  assert.ok(callback, "exercise the actual App callback");
  return new Function("nativeCursor", "refreshNativeHistory", "extendNativeArchive",
    ts.transpile(`const read = ${callback[1]};`, { target: ts.ScriptTarget.ES2022 }) + "\nreturn read;")(
    app.state().nativeCursor, app.nativeRefresh, app.olderArchive)(background);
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
  const { after } = app.archive();
  app.olderArchive();
  assert.equal(app.archive()?.items.length, 64, "the reader keeps the rows on screen");
  assert.equal(app.archive().limit, 128);
  assert.equal(app.archive().after, after, "the finished index is not read again");
  assert.equal(app.archive().more, false);
  assert.equal(app.archive().fill, true);
  // Only the eight rows that the first window left out, newest first.
  app.nativeArchivePages(...Array.from({ length: 8 }, (_, n) => body(id(8 - n), 8 - n)));
  assert.deepEqual(await archiveReads(app, () => app.nativeArchiveRefresh(true)), { bodies: 8, pages: 0 });
  assert.equal(app.archive().items.length, 72);
  assert.equal(app.archive().fill, false);
  assert.equal(app.archive().truncated, false, "nothing older is left to offer");
  app.done();
});

test("a member with a clock far ahead cannot push current messages out of the window", async () => {
  const app = await openChat();
  const now = Date.now(), wrong = "0a".repeat(32);
  const stored = new Map<string, ReturnType<typeof body>>();
  for (let n = 0; n < 100; n++) {
    const row = body(id(n), now + 365 * 86_400_000 + n);
    row.item.presentation.signer = wrong;
    stored.set(id(n), row);
  }
  for (let n = 100; n < 140; n++) stored.set(id(n), body(id(n), now - n));
  serve(app, stored);
  await app.nativeArchiveRefresh();
  await finishScan(app);
  const shown = app.archive().items as { text: string; presentation: { signer: string; presented_ms: string } }[];
  assert.equal(shown.length, 64);
  assert.equal(shown.filter(item => item.presentation.signer === signer).length, 40, "every honest row stays");
  const far = shown.find(item => item.presentation.signer === wrong)!;
  assert.ok(Number(far.presentation.presented_ms) > now, "the signed time that is shown is left alone");
  app.done();
});

test("one press on earlier messages widens received history and pages the user's own", async () => {
  const app = await openChat();
  const own = (next: string) => ({ backend: "text-v2", scope: "own-saved-originals", next, end_exclusive: "48", items: [] });
  app.nativeHistory(own("48"));
  await app.nativeRefresh();
  assert.equal(app.state().nativeCursor.start, "40");
  serve(app, records(72));
  await app.nativeArchiveRefresh();
  await finishScan(app);
  assert.equal(app.archive().items.length, 64);
  const starts = () => app.state().nativeHistoryCalls.slice(1).map((call: { start: string }) => call.start);
  // The pane's quiet search for an own row has no reader who asked for more.
  app.nativeHistory(own("40"));
  await readEarlier(app, true);
  assert.deepEqual(starts(), ["32"]);
  assert.equal(app.archive().limit, undefined);
  app.nativeHistory(own("32"));
  await readEarlier(app);
  assert.deepEqual(starts(), ["32", "24"]);
  assert.equal(app.archive().limit, 128, "the first press widens, not only the one after all own history");
  await finishScan(app);
  assert.equal(app.archive().items.length, 72);
  app.done();
});

test("a rescan of a full archive reads only the window, and a wider window only its new rows", async () => {
  const app = await openChat();
  const stored = records(2_048);
  serve(app, stored);
  assert.deepEqual(await archiveReads(app, async () => { await app.nativeArchiveRefresh(); await finishScan(app); }),
    { bodies: 2_048, pages: 256 });
  assert.deepEqual(shownTimes(app), newestTimes(2_048, 64));
  serve(app, stored);
  assert.deepEqual(await archiveReads(app, () => rescan(app)), { bodies: 64, pages: 256 });
  assert.deepEqual(shownTimes(app), newestTimes(2_048, 64));
  app.olderArchive();
  assert.deepEqual(await archiveReads(app, () => finishScan(app)), { bodies: 64, pages: 0 });
  assert.deepEqual(shownTimes(app), newestTimes(2_048, 128));
  assert.equal(app.archive().truncated, true);
  // Native no longer returns the three newest. The next rows take their places.
  for (const [action, row] of stored) if (Number(row.item.presentation.presented_ms) > 2_045) stored.delete(action);
  serve(app, stored);
  const { bodies } = await archiveReads(app, () => rescan(app));
  assert.ok(bodies < 150, `${bodies} bodies`);
  assert.deepEqual(shownTimes(app), newestTimes(2_045, 128));
  app.done();
});

test("a rescan keeps the wider window, and leaving the conversation forgets it", async () => {
  const app = await openChat();
  const stored = records(72);
  serve(app, stored);
  await app.nativeArchiveRefresh();
  await finishScan(app);
  app.olderArchive();
  await finishScan(app);
  assert.equal(app.archive().items.length, 72);
  await rescan(app);
  assert.equal(app.archive().limit, 128);
  assert.equal(app.archive().items.length, 72, "the rows the reader had opened come back");

  app.switchNative(8, "10", "06".repeat(32));
  app.requestNativeArchive();
  assert.equal(app.archive(), null);
  app.switchNative(7, "9", context);
  app.requestNativeArchive();
  serve(app, stored);
  const again = await archiveReads(app, async () => { await app.loadRequestedNativeArchive(); await finishScan(app); });
  assert.equal(again.bodies, 72, "no signed time is remembered across a switch");
  assert.equal(app.archive().items.length, 64, "another visit starts at the default window");
  app.lock();
  assert.equal(app.archive(), null, "a lock drops the signed times too");
  app.done();
});

test("asking for earlier messages leaves a running scan where it is", async () => {
  const app = await openChat();
  serve(app, records(200));
  const reads = await archiveReads(app, async () => {
    for (let n = 0; n < 12; n++) {
      await app.nativeArchiveRefresh(n > 0);
      const before = app.archive();
      app.olderArchive();
      assert.deepEqual(app.archive(), before);
    }
    assert.equal(app.archive().truncated, true, "the window was already full by then");
    await finishScan(app);
  });
  assert.deepEqual(reads, { bodies: 200, pages: 25 });
  assert.deepEqual(shownTimes(app), newestTimes(200, 64));
  app.done();
});

test("a notice for a pending message keeps it readable and rereads only that message", async () => {
  const app = await openChat();
  await openOwn(app, "pending");
  const before = app.nativeOwn().calls.length, history = app.state().nativeHistoryCalls.length;
  app.nativeOwnHistory(selected("submitted"));
  await app.receiveNotice({ server: 7, channel: "9", context, action: own.action });
  assert.equal(app.nativeOwn().messages[own.action].item.text, "original");
  assert.equal(app.nativeOwn().messages[own.action].item.status, "pending", "the notice itself proves nothing");
  app.syncRetry();
  await settle();
  assert.deepEqual(app.nativeOwn().messages[own.action], { scanning: false, item: selected("submitted").item });
  assert.equal(app.nativeOwn().calls.length, before + 1);
  assert.equal(app.state().nativeHistoryCalls.length, history, "no received copy was held, so none is read");
  assert.equal(app.nativeArchiveCalls().length, 0, "the archive is not scanned for it");
  app.done();
});

const checkpoint = { server: 7, channel: "9", context, action: own.action, own: true };

for (const status of ["submitted", "deleted"]) {
  test(`a checkpoint of a ${status} message changes nothing on screen while the row is read again`, async () => {
    const app = await openChat();
    const deletion = { ...selected("submitted"), item: null };
    await openOwn(app);
    if (status === "deleted") {
      app.nativeOwnHistory(deletion);
      await app.nativeReadOwn(own.action);
    }
    const view = writable<Record<string, NativeOwnMessage>>(app.nativeOwn().messages);
    const state = fromStore(view);
    const target = document.createElement("div");
    const pane = mount(NativeSavedChat, { target, props: {
      rows: [own as NativeOriginal], get own() { return state.current; }, readOwn() {},
      loading: false, loaded: true, failure: null, more: false, text: "", busy: false,
      send() {}, refresh() {}, loadMore() {}, change() {},
    } });
    const onScreen = () => {
      view.set(app.nativeOwn().messages);
      flushSync();
      return [...target.querySelectorAll(".own-message .m-body")].map(row => row.querySelector(".text")?.textContent ?? row.textContent);
    };
    const expected = status === "deleted" ? [] : ["original"];
    try {
      assert.deepEqual(onScreen(), expected);
      const waiting = () => new Error("Chat history is busy. Try again.");
      const partial = { ...deletion, scanning: true };
      // The first two rereads settle nothing. A deletion also outlasts a failed one.
      const rereads = [waiting(), ...Array.from({ length: 16 }, () => partial),
        ...(status === "deleted" ? [new Error("The saved message could not be opened.")] : []),
        status === "deleted" ? deletion : selected("submitted")];
      const before = app.nativeOwn().calls.length;
      app.nativeOwnHistory(...rereads);
      for (let read = 0; app.nativeOwn().calls.length < before + rereads.length; read++) {
        assert.ok(read < 4, "every reread is used");
        await app.receiveNotice(checkpoint);
        assert.deepEqual(onScreen(), expected, "before the reread");
        app.syncRetry();
        // Enough turns for all sixteen partial replies of one read.
        for (let turn = 0; turn < 10; turn++) await settle();
        assert.deepEqual(onScreen(), expected, "after the reread");
      }
      assert.equal(app.nativeOwn().messages[own.action].refreshPending, undefined);
    } finally { await unmount(pane); app.done(); }
  });
}

test("a notice for a message with an edit under way does not keep its old text", async () => {
  const app = await openChat();
  await openOwn(app);
  // The edit may be saved already, but its reply was uncertain.
  app.answer(async args => ({ backend: "text-v2", retry_token: args.retryToken, disposition: "uncertain" }));
  app.nativeOwnHistory(selected("submitted"));
  await app.nativeChange(own.action, own.action, "edited");
  assert.equal(Object.keys(app.state().nativeTextIntents).length, 1);
  assert.equal(app.nativeOwn().messages[own.action].item.text, "original");
  await app.receiveNotice(checkpoint);
  assert.equal(app.nativeOwn().messages[own.action], undefined);
  app.nativeOwnHistory(selected("pending", "edited"));
  await app.nativeReadOwn(own.action);
  assert.equal(app.nativeOwn().messages[own.action].item.text, "edited");
  app.done();
});

const turn = () => new Promise<void>(resolve => setImmediate(resolve));

for (const [change, kind] of [["an edit", "edit"], ["a deletion", "delete"], ["a deletion that was already seen", "delete"]] as const) {
  const seen = change.endsWith("seen");
  test(`${change} that is saved leaves no old text on screen while the next change is still sending`, async () => {
    const scope = { server: 7, channel: "9", expectedContext: context };
    const app = await openChat({ version: 4, nativeTextIntents: {
      [id(1)]: { kind, token: id(1), ...scope, messageId: own.action, expectedRevision: own.action,
        ...(kind === "edit" && { text: "edited" }) },
      [id(2)]: { kind: "create", token: id(2), ...scope, text: "next" },
    } });
    await openOwn(app);
    const settled = kind === "edit" ? selected("pending", "edited") : { ...selected("pending"), item: null };
    if (seen) {
      app.nativeOwnHistory(settled);
      await app.nativeReadOwn(own.action);
    }
    assert.deepEqual(app.nativeChanging(context), [own.action], "its controls wait while the change is queued");
    assert.deepEqual(app.nativeChanging("06".repeat(32)), []);

    const sending = deferred<unknown>();
    app.answer(async args => args.messageId ? { ...savedReply(args), message_id: id(3), ordinal: "1" } : sending.promise);
    const retry = app.nativeRetry();
    await turn();
    assert.equal(app.state().submissions.length, 2, "the second change holds the loop open");
    assert.deepEqual(app.nativeChanging(context), []);
    const gone = (when: string) => {
      const shown = app.nativeOwn().messages[own.action];
      if (seen) assert.equal(shown.item, null, `a deleted row stays hidden ${when}`);
      else assert.equal(shown, undefined, `the old text is gone ${when}`);
    };
    gone("at once");
    await app.receiveNotice(checkpoint);
    gone("after native's own notice");

    app.nativeHistory({ backend: "text-v2", scope: "own-saved-originals", next: "1", end_exclusive: "1", items: [own] });
    app.nativeOwnHistory(settled, settled);
    sending.resolve({ backend: "text-v2", retry_token: id(2), disposition: "uncertain" });
    await retry;
    await app.nativeReadOwn(own.action);
    assert.equal(app.nativeOwn().messages[own.action].item?.text ?? null, kind === "edit" ? "edited" : null);
    app.done();
  });
}

for (const kind of ["edit", "delete"] as const) {
  test(`a direct ${kind} takes the old text away before the journal cleanup is saved`, async () => {
    const app = await openChat();
    await openOwn(app);
    app.answer(async args => ({ ...savedReply(args), message_id: id(3), ordinal: "1" }));
    const cleanup = deferred();
    app.holdSave(Promise.resolve());
    app.holdSave(cleanup.promise);
    const changing = app.nativeChange(own.action, own.action, kind === "edit" ? "edited" : null);
    await turn();
    assert.equal(app.state().submissions.length, 1);
    assert.deepEqual(app.state().nativeTextIntents, {}, "the cleanup is under way");
    assert.equal(app.nativeOwn().messages[own.action], undefined);
    await app.receiveNotice(checkpoint);
    assert.equal(app.nativeOwn().messages[own.action], undefined, "a notice does not put it back");
    app.nativeOwnHistory(kind === "edit" ? selected("pending", "edited") : { ...selected("pending"), item: null });
    cleanup.resolve();
    await changing;
    assert.equal(app.nativeOwn().messages[own.action].item?.text ?? null, kind === "edit" ? "edited" : null);
    app.done();
  });
}

for (const unreadable of [false, true]) {
  test(`a deletion after the scan brings the next row into the window${unreadable ? ", also past one that cannot be read" : ""}`, async () => {
    const app = await openChat();
    const stored: Map<string, unknown> = records(80);
    const at = (ms: number) => id(Array.from({ length: 80 }, (_, n) => n).find(n => (n * 7919) % 80 + 1 === ms)!);
    serve(app, stored);
    await app.nativeArchiveRefresh();
    await finishScan(app);
    assert.deepEqual(shownTimes(app), newestTimes(80, 64));
    assert.equal(app.archive().fill, false);

    stored.delete(at(80));
    if (unreadable) stored.set(at(16), { malformed: true });
    serve(app, stored);
    app.nativeHistory({ backend: "text-v2", scope: "received-live", item: null });
    await app.receiveNotice({ server: 7, channel: "9", context, action: at(80) });
    assert.deepEqual(app.archive().wanted, [at(16)]);
    assert.equal(app.archive().fill, true, "the pane is asked to read it");
    const reads = await archiveReads(app, () => finishScan(app));
    assert.deepEqual(app.archive().wanted, [], "nothing is left open, so places are fixed again");
    if (!unreadable) {
      assert.deepEqual(reads, { bodies: 1, pages: 0 });
      assert.deepEqual(shownTimes(app), newestTimes(79, 64));
      assert.equal(app.archive().gaps.missing, false, "a deleted message is not a missing one");
    } else {
      assert.deepEqual(shownTimes(app), [...newestTimes(79, 63), 15]);
      let turns = 0;
      for (; app.archive().retry && turns < 20; turns++) await app.nativeArchiveRefresh(true);
      assert.ok(turns < 10, "the automatic reads end");
      assert.equal(app.archive().gaps.missing, true);
      assert.deepEqual(app.archive().gaps.skipped, []);
      assert.equal(app.archive().fill, false);
    }
    app.done();
  });
}

test("the timeline order of a conversation outlives its pane, and never reaches another conversation", async () => {
  const source = readFileSync(new URL("./App.svelte", import.meta.url), "utf8");
  assert.ok(source.includes("order={nativeTimelineOrder(activeServerId, cur.active, cur.context)}"), "App hands its order to the pane");
  assert.match(source, /function nativeTimelineOrder\([^{]*\{[^}]*\n {4}void nativeArchive;/, "a reset also reaches a pane that stays mounted");
  const app = await openChat();
  const order = app.timelineOrder(7, "9", context);
  assert.equal(app.timelineOrder(7, "9", context), order, "a pane that is mounted again finds its places");
  serve(app, records(8));
  await app.nativeArchiveRefresh();
  await rescan(app);
  assert.equal(app.timelineOrder(7, "9", context), order, "a rescan keeps them too");
  // Without an archive there is nothing to reset, so the address decides alone.
  const other = app.timelineOrder(8, "10", "06".repeat(32));
  assert.notEqual(other, order);
  assert.notEqual(app.timelineOrder(7, "9", context), order, "only one conversation is remembered");
  const again = app.timelineOrder(7, "9", context);
  app.lock();
  assert.notEqual(app.timelineOrder(7, "9", context), again, "a lock drops the order with the archive");
  app.done();
});

test("a draining outbox neither looks for received copies nor restarts the archive scan", async () => {
  const app = await openChat();
  await openOwn(app);
  const held = deferred<unknown>();
  app.nativeArchivePages(index([id(1)], false), held.promise);
  const reading = app.nativeArchiveRefresh();
  await settle();
  const reads = app.state().nativeHistoryCalls.length, selections = app.nativeOwn().calls.length;
  // One loaded message, and seventy that are further back than the open page.
  await app.receiveNotice(checkpoint);
  for (let n = 0; n < 70; n++) await app.receiveNotice({ ...checkpoint, action: id(5_000 + n) });
  await settle();
  held.resolve(body(id(1), 1));
  await reading;
  assert.equal(app.state().nativeHistoryCalls.length, reads, "nothing was received, so nothing is read");
  assert.deepEqual(shownTimes(app), [1], "the page that was being read still counts");
  assert.equal(app.archive().after, id(1));
  app.nativeOwnHistory(selected("submitted"));
  app.syncRetry();
  await settle();
  assert.equal(app.nativeOwn().calls.length, selections + 1, "only the loaded message is read again");
  app.done();
});

test("a rescan brings back the rows of the window beside its first pages", async () => {
  const app = await openChat();
  const stored = records(400);
  serve(app, stored);
  await app.nativeArchiveRefresh();
  await finishScan(app);
  assert.deepEqual(shownTimes(app), newestTimes(400, 64));
  await app.receiveNotice({ server: 7, channel: "9", context, action: null });
  serve(app, stored);
  const total = await archiveReads(app, async () => {
    const { pages } = await archiveReads(app, async () => {
      await app.loadRequestedNativeArchive();
      for (let turn = 1; turn < 8; turn++) await app.nativeArchiveRefresh(true);
    });
    assert.equal(pages, 8);
    assert.deepEqual(shownTimes(app), newestTimes(400, 64), "the window is back long before the scan ends");
    assert.equal(app.archive().more, true);
    await finishScan(app);
  });
  assert.deepEqual(total, { bodies: 64, pages: 50 }, "no body is read twice");
  app.done();
});

test("a wider window keeps the approved posts it has already read", async () => {
  const app = await openChat();
  serve(app, records(72));
  const list = { backend: "text-v2", scope: "reviewed-archive-index", status: "current" };
  app.nativeReviewedPages({ ...list, ids: [], next: "17".repeat(219) }, { ...list, ids: [], next: null });
  await app.nativeArchiveRefresh();
  await finishScan(app);
  assert.equal(app.nativeReviewedCalls().length, 2);
  app.olderArchive();
  assert.equal(app.archive().limit, 128);
  await finishScan(app);
  assert.equal(app.archive().items.length, 72);
  assert.equal(app.nativeReviewedCalls().length, 2, "the finished list is not read again");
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

for (const target of [null, "07".repeat(32)]) {
  test(`a reply sealed after leaving and coming back ${target ? "keeps the draft of a new reply" : "clears its draft"}`, async () => {
    const app = await openChat();
    const seal = deferred();
    app.compose("original");
    app.reply("05".repeat(32));
    app.holdSave(seal.promise);
    app.answer(async args => savedReply(args));
    const sending = app.manualSend();
    app.switchNative(8, "10", "06".repeat(32));
    app.switchNative(7, "9", context);
    assert.equal(app.state().draft, "original", "the switch brings the unsealed text back");
    if (target) app.reply(target);
    seal.resolve();
    await sending;
    await settle();
    assert.equal(app.state().submissions[0].args.replyTo, "05".repeat(32));
    assert.equal(app.state().draft, target ? "original" : "");
    assert.equal(app.state().drafts["7:9"] ?? "", target ? "original" : "");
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

const approvedList = (ids: string[], next: string | null) =>
  ({ backend: "text-v2", scope: "reviewed-archive-index", status: "current", ids, next });
/** What App tells the chat pane: the scan runs while either list has a cursor. */
const scanning = (app: App) => app.archive().more || app.archive().fill || app.archive().reviewedAfter !== undefined;

test("an approved post that cannot be read does not hide the ones behind it", async () => {
  const app = await openChat();
  const cursor = "17".repeat(219), bad = id(1), good = id(2), later = id(3);
  const failure = () => new Error("The saved message could not be opened.");
  app.nativeArchivePages(index([], false), failure(), body(good, 2));
  app.nativeReviewedPages(approvedList([bad, good], cursor));
  await app.nativeArchiveRefresh();
  // The opening turn was the first of three: the other list had nothing further.
  for (let turn = 1; turn < 3; turn++) {
    assert.equal(app.archive().reviewedAfter, null, "the cursor is held first");
    assert.equal(app.archive().gaps.skipped.length, 0);
    app.nativeArchivePages(failure(), body(good, 2));
    app.nativeReviewedPages(approvedList([bad, good], cursor));
    await app.nativeArchiveRefresh(true);
  }
  assert.equal(app.archive().reviewedAfter, cursor);
  assert.deepEqual(app.archive().gaps.skipped.map((row: { action: string }) => row.action), [bad]);
  // The passed post has its first reread beside the next page of the list.
  app.nativeArchivePages(failure(), body(later, 3));
  app.nativeReviewedPages(approvedList([later], null));
  await app.nativeArchiveRefresh(true);
  assert.equal(scanning(app), false);
  assert.deepEqual(app.archive().reviewed.map((item: { action: string }) => item.action), [good, later]);
  let turns = 0;
  for (; app.archive().retry && turns < 20; turns++) {
    app.nativeArchivePages(failure());
    await app.nativeArchiveRefresh(true);
  }
  assert.ok(turns < 10, `${turns} bounded rereads`);
  assert.deepEqual([app.archive().gaps.missing, app.archive().gaps.skipped], [true, []], "the reader is told");
  app.done();
});

for (const list of ["approved", "received"] as const) {
  test(`the scan ends when the ${list} list can never be read, and a new one tries again`, async () => {
    const app = await openChat();
    const broken = () => new Error(list === "approved" ? "Approved posts could not be read." : "Chat history could not be read. Try again.");
    const answer = () => {
      if (list === "approved") { app.nativeArchivePages(index([], false)); app.nativeReviewedPages(broken()); }
      else { app.nativeArchivePages(broken()); app.nativeReviewedPages(approvedList([], null)); }
    };
    answer();
    await app.nativeArchiveRefresh();
    assert.equal(scanning(app), true, "a fault may pass, so it is tried again");
    let turns = 1;
    for (; scanning(app) && turns < 40; turns++) { answer(); await app.nativeArchiveRefresh(true); }
    assert.ok(turns >= 6 && turns < 10, `${turns} bounded turns`);
    assert.deepEqual([app.archive().retry, app.archive().gaps.missing, app.archive().gaps.skipped], [false, true, []]);
    app.nativeArchivePages(index([id(1)], false), body(id(1), 1));
    app.nativeReviewedPages(approvedList([], null));
    await app.nativeArchiveRefresh();
    assert.deepEqual([scanning(app), app.archive().gaps.missing, app.archive().items.length], [false, false, 1]);
    app.done();
  });
}

test("a list that cannot be read for a while loses nothing as long as the other one moves on", async () => {
  const cursor = (n: number) => n.toString(16).padStart(438, "0");
  for (const list of ["approved", "received"] as const) {
    const app = await openChat();
    const broken = () => new Error("The saved message could not be opened.");
    for (let n = 0; n < 20; n++) {
      // Nine turns fail, which is more than either list may fail in a row.
      const fails = n < 9;
      if (list === "received") app.nativeArchivePages(fails ? broken() : index([id(1)], false), body(id(1), 1));
      else {
        const page = Array.from({ length: 8 }, (_, at) => n * 8 + at);
        app.nativeArchivePages(index(page.map(id), n < 18), ...page.map(at => body(id(at), at + 1)));
      }
      app.nativeReviewedPages(list === "approved" && fails ? broken()
        : approvedList([], list === "received" && n < 19 ? cursor(n + 1) : null));
      await app.nativeArchiveRefresh(n > 0);
      if (!scanning(app)) break;
    }
    assert.deepEqual([scanning(app), !!app.archive().gaps?.missing], [false, false], list);
    assert.ok(app.archive().items.length > 0, "the rows behind the fault are there");
    app.done();
  }
});

/** One received row that the finished opening scan put on screen. */
async function openReceived() {
  const app = await openChat();
  app.nativeArchivePages(index([id(1)], false), body(id(1), 1));
  await app.nativeArchiveRefresh();
  assert.equal(app.archive().items.length, 1);
  return app;
}
const received = { server: 7, channel: "9", context, action: id(1) };

test("a message whose read after a notice fails comes back, or the reader is told", async () => {
  const broken = () => new Error("The saved message could not be opened.");
  const app = await openReceived();
  app.nativeHistory(broken());
  await app.receiveNotice(received);
  assert.deepEqual([app.archive().items.length, app.archive().retry], [0, true], "another read is asked for");
  app.nativeArchivePages(body(id(1), 1));
  await app.nativeArchiveRefresh(true);
  assert.deepEqual([shownTimes(app), app.archive().retry, app.archive().gaps.missing], [[1], false, false]);
  // This time the fault lasts.
  app.nativeHistory(broken());
  await app.receiveNotice(received);
  let turns = 0;
  for (; app.archive().retry && turns < 20; turns++) {
    app.nativeArchivePages(broken());
    await app.nativeArchiveRefresh(true);
  }
  assert.ok(turns < 10, `${turns} bounded rereads`);
  assert.equal(app.archive().gaps.missing, true);
  // A reread that a later notice asked for takes the warning back.
  app.nativeHistory(broken());
  await app.receiveNotice(received);
  app.nativeArchivePages(body(id(1), 1));
  await app.nativeArchiveRefresh(true);
  assert.deepEqual([shownTimes(app), app.archive().gaps.missing], [[1], false]);
  // So does a notice whose own read succeeds.
  app.nativeHistory(broken());
  await app.receiveNotice(received);
  assert.equal(app.archive().retry, true);
  app.nativeHistory(body(id(1), 1, "received-live"));
  await app.receiveNotice(received);
  assert.deepEqual([app.received().length, app.archive().gaps.skipped], [1, []]);
  app.done();
});

test("a notice read that fails while an archive page is read keeps its next turn", async () => {
  const app = await openChat();
  app.nativeArchivePages(index([id(1)], false), body(id(1), 1));
  await app.nativeArchiveRefresh();
  const held = deferred<unknown>();
  app.nativeArchivePages(held.promise, body(id(1), 1));
  const reading = app.nativeArchiveRefresh();
  await turn();
  app.nativeHistory(new Error("The saved message could not be opened."));
  await app.receiveNotice({ ...received, action: id(5) });
  held.resolve(index([id(1)], false));
  await reading;
  assert.equal(app.archive().retry, true);
  assert.deepEqual(app.archive().gaps.skipped, [{ action: id(5), tries: 0 }]);
  app.nativeArchivePages(body(id(5), 5));
  await app.nativeArchiveRefresh(true);
  assert.deepEqual(shownTimes(app), [5, 1]);
  app.done();
});

test("a notice read that fails during a reread of the same message keeps that message's next turn", async () => {
  const app = await openChat();
  // The approved list fails too, so it still has a page to read afterwards.
  for (let n = 0; n < 3; n++) {
    app.nativeArchivePages(index([id(1)], false), new Error("The saved message could not be opened."));
    app.nativeReviewedPages(new Error("The approved posts could not be read."));
    await app.nativeArchiveRefresh(n > 0);
  }
  assert.deepEqual(app.archive().gaps.skipped.map((row: { action: string }) => row.action), [id(1)]);
  // The reread succeeds, and the same turn then waits for the approved posts.
  const held = deferred<unknown>();
  app.nativeArchivePages(body(id(1), 1));
  app.nativeReviewedPages(held.promise);
  const reading = app.nativeArchiveRefresh(true);
  await turn();
  app.nativeHistory(new Error("The saved message could not be opened."));
  await app.receiveNotice(received);
  held.resolve(approvedList([], null));
  await reading;
  assert.deepEqual([app.archive().gaps.skipped.map((row: { action: string }) => row.action), app.archive().retry], [[id(1)], true]);
  assert.equal(app.archive().items.length, 0, "the retired answer is not shown");
  app.nativeArchivePages(body(id(1), 1));
  await app.nativeArchiveRefresh(true);
  assert.deepEqual([shownTimes(app), app.archive().retry], [[1], false]);
  app.done();
});

test("a change that is still being saved does not hold its page or count as unreadable", async () => {
  const waiting = () => new Error("A received change is waiting to be saved.");
  const app = await openChat();
  app.nativeArchivePages(index([id(1), id(2)], false), waiting(), body(id(2), 2));
  await app.nativeArchiveRefresh();
  const { after, retry, unsettled, gaps, note } = app.archive();
  assert.deepEqual([after, retry, unsettled, gaps.missing, gaps.skipped, note], [id(2), false, true, false, [], null]);
  assert.deepEqual(shownTimes(app), [2]);
  // The notice that follows the save shows the message and ends the warning.
  app.nativeHistory(body(id(1), 1, "received-live"));
  await app.receiveNotice(received);
  assert.deepEqual([app.received().length, app.archive().unsettled], [1, false]);
  // A record that the scan had passed can turn out to be waiting, too.
  app.nativeHistory(new Error("The saved message could not be opened."));
  await app.receiveNotice(received);
  assert.equal(app.archive().retry, true);
  app.nativeArchivePages(waiting());
  await app.nativeArchiveRefresh(true);
  assert.deepEqual([app.archive().retry, app.archive().gaps.skipped, app.archive().unsettled], [false, [], true]);
  app.done();
});

test("a notice read that stays busy hands its message to the slower rereads", async () => {
  const app = await openReceived();
  const busy = () => new Error("Chat history is busy. Try again.");
  const before = app.state().nativeHistoryCalls.length;
  app.nativeHistory(...Array.from({ length: 200 }, busy));
  await app.receiveNotice(received);
  const reads = app.state().nativeHistoryCalls.length - before;
  assert.ok(reads > 1 && reads <= 21, `${reads} quick reads`);
  assert.deepEqual([app.archive().retry, app.archive().gaps.skipped], [true, [{ action: id(1), tries: 0 }]]);
  // Contention still counts as no fault, and the row returns once it ends.
  app.nativeArchivePages(...Array.from({ length: 4 }, busy));
  await app.nativeArchiveRefresh(true);
  assert.deepEqual([app.archive().retry, app.archive().gaps.skipped], [true, [{ action: id(1), tries: 0 }]]);
  app.nativeArchivePages(body(id(1), 1));
  await app.nativeArchiveRefresh(true);
  assert.deepEqual([shownTimes(app), app.archive().retry], [[1], false]);
  app.done();
});

test("asking again for a missing message also reads the ones that wait for a save", async () => {
  const broken = () => new Error("The saved message could not be opened.");
  const app = await openChat();
  for (let n = 0; n < 3; n++) {
    app.nativeArchivePages(index([id(1), id(2)], false), broken(), new Error("A received change is waiting to be saved."));
    await app.nativeArchiveRefresh(n > 0);
  }
  for (let n = 0; app.archive().retry && n < 20; n++) {
    app.nativeArchivePages(broken());
    await app.nativeArchiveRefresh(true);
  }
  assert.deepEqual([app.archive().gaps.lost, app.archive().unsettled], [[id(1)], true]);
  assert.equal(app.retryReceived(), true);
  // The notice for the second message was lost, but its save is done.
  app.nativeArchivePages(broken(), body(id(2), 2));
  await app.nativeArchiveRefresh(true);
  assert.deepEqual([shownTimes(app), app.archive().unsettled], [[2], false]);
  for (let n = 0; app.archive().retry && n < 20; n++) {
    app.nativeArchivePages(broken());
    await app.nativeArchiveRefresh(true);
  }
  assert.deepEqual(app.archive().gaps.lost, [id(1)]);
  app.done();
});

test("without an archive, a message whose notice read fails is read again among the live ones", async () => {
  const app = await openChat();
  app.nativeArchivePages({ ...index([], false), available: false });
  await app.nativeArchiveRefresh();
  app.nativeHistory(body(id(1), 1, "received-live"));
  await app.receiveNotice(received);
  assert.equal(app.received().length, 1);
  app.nativeHistory(new Error("The saved message could not be opened."));
  await app.receiveNotice(received);
  assert.deepEqual([app.received().length, app.archive().retry], [0, true]);
  const archived = app.nativeArchiveCalls().length;
  app.nativeHistory(body(id(1), 1, "received-live"));
  await app.nativeArchiveRefresh(true);
  assert.equal(app.state().nativeHistoryCalls.at(-1).receivedAction, id(1));
  assert.equal(app.nativeArchiveCalls().length, archived, "an archive read would find nothing");
  assert.deepEqual([app.received().length, app.archive().retry, app.archive().gaps.missing], [1, false, false]);
  // A fault that lasts still ends in the line that tells the reader.
  app.nativeHistory(new Error("The saved message could not be opened."));
  await app.receiveNotice(received);
  for (let n = 0; n < 3; n++) {
    app.nativeHistory(new Error("The saved message could not be opened."));
    await app.nativeArchiveRefresh(true);
  }
  assert.deepEqual([app.archive().retry, app.archive().gaps.missing], [false, true]);
  app.done();
});

test("a notice about an own message that is not loaded leaves the received messages alone", async () => {
  const app = await openReceived();
  const reads = app.state().nativeHistoryCalls.length;
  // A peer confirmed a copy of a message that is further back than the open page.
  await app.receiveNotice({ ...received, action: id(900), own: true });
  await settle();
  assert.equal(app.state().nativeHistoryCalls.length, reads);
  assert.deepEqual([app.archive().retry, app.archive().gaps.skipped, shownTimes(app)], [false, [], [1]]);
  app.done();
});

test("with one unreadable record, asking again does not walk the whole index again", async () => {
  const app = await openChat();
  const stored: Map<string, unknown> = records(512);
  // The oldest one, so that no window ever asks for it by itself.
  const [bad] = [...records(512)].find(([, row]) => row.item.presentation.presented_ms === "1")!;
  stored.set(bad, Promise.reject(new Error("The saved message could not be opened.")));
  (stored.get(bad) as Promise<unknown>).catch(() => {});
  serve(app, stored);
  const settleGaps = async () => {
    await finishScan(app);
    for (let n = 0; app.archive().retry && n < 20; n++) await app.nativeArchiveRefresh(true);
  };
  await app.nativeArchiveRefresh();
  await settleGaps();
  assert.deepEqual([app.archive().gaps.missing, app.archive().gaps.lost], [true, [bad]]);
  // "Refresh received messages" reads the lost record by name and keeps the rest.
  assert.equal(app.retryReceived(), true);
  assert.deepEqual(shownTimes(app), newestTimes(512, 64));
  assert.deepEqual(await archiveReads(app, settleGaps), { bodies: 3, pages: 0 });
  assert.deepEqual(app.archive().gaps.lost, [bad]);
  app.olderArchive();
  const { pages, bodies } = await archiveReads(app, settleGaps);
  assert.equal(pages, 0, "the index is not read again");
  assert.equal(bodies, 64 + 3, "the new rows and the bounded rereads");
  assert.deepEqual(shownTimes(app), newestTimes(512, 128));
  assert.equal(app.archive().gaps.missing, true, "the reader is still told");
  app.done();
});

test("a busy list holds the scan, however often it is retried", async () => {
  for (const list of ["approved", "received"] as const) {
    const app = await openChat();
    const busy = Array.from({ length: 8 }, () => new Error("Chat history is busy. Try again."));
    for (let turn = 0; turn < 8; turn++) {
      app.nativeArchivePages(...(list === "received" ? busy : [index([], false)]));
      app.nativeReviewedPages(...(list === "approved" ? busy : [approvedList([], null)]));
      await app.nativeArchiveRefresh(turn > 0);
      assert.equal(scanning(app), true, `${list}, turn ${turn}`);
      assert.equal(!!app.archive().gaps?.missing, false);
    }
    app.done();
  }
});

test("a turn whose retries are spent asks a busy second list once and then ends", async () => {
  const app = await openChat();
  const busy = (count: number) => Array.from({ length: count }, () => new Error("Chat history is busy. Try again."));
  app.nativeArchivePages(index([id(1)], false), ...busy(4));
  app.nativeReviewedPages(...busy(50));
  const before = app.state().nativeHistoryCalls.length + app.nativeArchiveCalls().length;
  await app.nativeArchiveRefresh();
  const { loading, retry, reviewedAfter } = app.archive();
  assert.deepEqual([loading, retry, reviewedAfter], [false, true, null]);
  const reads = app.state().nativeHistoryCalls.length + app.nativeArchiveCalls().length - before;
  assert.ok(reads <= 6, `${reads} reads in one turn`);
  app.done();
});

test("a message taken off the screen by a busy notice returns while a long scan still runs", async () => {
  const app = await openChat();
  const broken = () => new Error("The saved message could not be opened.");
  // Full pages of eight, each with more behind it.
  const page = (number: number) => {
    const ids = Array.from({ length: 8 }, (_, n) => number * 8 + n + 1);
    return [index(ids.map(id), true), ...ids.map(at => body(id(at), at))];
  };
  app.nativeArchivePages(...page(0));
  await app.nativeArchiveRefresh();
  app.nativeHistory(...Array.from({ length: 21 }, () => new Error("Chat history is busy. Try again.")));
  await app.receiveNotice(received);
  assert.equal(shownTimes(app).includes(1), false);
  app.nativeArchivePages(...page(1), body(id(1), 1));
  await app.nativeArchiveRefresh(true);
  assert.deepEqual([shownTimes(app).includes(1), shownTimes(app).length], [true, 16]);
  assert.deepEqual([app.archive().more, app.archive().gaps.skipped], [true, []]);
  // One that fails there waits for the end of the scan before its next try. The
  // read beside the page is an extra one, so all three tries are still left.
  app.nativeHistory(...Array.from({ length: 21 }, broken));
  await app.receiveNotice(received);
  for (const number of [2, 3]) {
    app.nativeArchivePages(...page(number), ...(number === 2 ? [broken()] : []));
    await app.nativeArchiveRefresh(true);
    assert.deepEqual(app.archive().gaps.skipped, [{ action: id(1), tries: 0, early: true }]);
  }
  app.nativeArchivePages(index([], false));
  await app.nativeArchiveRefresh(true);
  for (const answer of [broken(), broken(), body(id(1), 1)]) {
    assert.equal(app.archive().gaps.missing, false);
    app.nativeArchivePages(answer);
    await app.nativeArchiveRefresh(true);
  }
  assert.deepEqual([shownTimes(app).includes(1), app.archive().gaps.skipped], [true, []]);
  app.done();
});

test("a queued message that the next page brings in is read only once", async () => {
  const app = await openChat();
  const first = Array.from({ length: 8 }, (_, n) => n + 1);
  app.nativeArchivePages(index(first.map(id), true), ...first.map(at => body(id(at), at)));
  await app.nativeArchiveRefresh();
  app.nativeHistory(...Array.from({ length: 21 }, () => new Error("The saved message could not be opened.")));
  await app.receiveNotice({ ...received, action: id(9) });
  assert.deepEqual(app.archive().gaps.skipped, [{ action: id(9), tries: 0 }]);
  const before = app.nativeArchiveCalls().length;
  app.nativeArchivePages(index([id(9)], false), body(id(9), 9));
  await app.nativeArchiveRefresh(true);
  assert.equal(app.nativeArchiveCalls().length - before, 2, "one list and one body");
  assert.deepEqual([shownTimes(app).length, app.archive().gaps.skipped, app.archive().retry], [9, [], false]);
  app.done();
});

test("a wanted row that cannot be read does not hold back a queued message", async () => {
  const app = await openChat();
  const broken = () => new Error("The saved message could not be opened.");
  const page = (first: number) => {
    const ids = Array.from({ length: 8 }, (_, n) => first + n);
    return [index(ids.map(id), first < 25), ...ids.map(at => body(id(at), at))];
  };
  const rows = (...times: number[]) => times.map(at => body(id(at), at));
  for (const first of [1, 9, 17, 25]) {
    app.nativeArchivePages(...page(first));
    await app.nativeArchiveRefresh(first > 1);
  }
  // A new scan knows all 32 rows and, beside its pages, reads the newest first.
  // The newest of them is broken.
  app.nativeArchivePages(...page(1), broken(), ...rows(31, 30, 29, 28, 27, 26, 25));
  await app.nativeArchiveRefresh();
  assert.deepEqual(app.archive().gaps.skipped, [{ action: id(32), tries: 0, early: true }]);
  app.nativeHistory(...Array.from({ length: 21 }, broken));
  await app.receiveNotice({ ...received, action: id(28) });
  app.nativeArchivePages(...page(9), ...rows(24, 23, 22, 21, 20, 19, 18, 28));
  await app.nativeArchiveRefresh(true);
  assert.equal(shownTimes(app).includes(28), true, "seven wanted rows leave one place");
  assert.deepEqual(app.archive().gaps.skipped, [{ action: id(32), tries: 0, early: true }]);
  app.done();
});

test("a queued message is read once beside a long list of approved posts, and counted after it", async () => {
  const app = await openChat();
  const broken = () => new Error("The saved message could not be opened.");
  const cursor = (n: number) => n.toString(16).padStart(2, "0").repeat(219);
  app.nativeArchivePages(index([id(1)], false), body(id(1), 1));
  app.nativeReviewedPages(approvedList([], cursor(1)));
  await app.nativeArchiveRefresh();
  app.nativeHistory(...Array.from({ length: 21 }, broken));
  await app.receiveNotice(received);
  const before = app.nativeArchiveCalls().length;
  for (let n = 2; n < 7; n++) {
    if (n === 2) app.nativeArchivePages(broken());
    app.nativeReviewedPages(approvedList([], cursor(n)));
    await app.nativeArchiveRefresh(true);
  }
  assert.equal(app.nativeArchiveCalls().length - before, 1);
  app.nativeReviewedPages(approvedList([], null));
  await app.nativeArchiveRefresh(true);
  for (let turn = 0; turn < 3; turn++) {
    assert.deepEqual([app.archive().retry, app.archive().gaps.missing], [true, false]);
    app.nativeArchivePages(broken());
    await app.nativeArchiveRefresh(true);
  }
  assert.deepEqual([app.archive().gaps.missing, app.archive().gaps.skipped], [true, []]);
  app.done();
});

test("earlier messages also reads a change that waits for its save", async () => {
  const app = await openChat();
  const ids = Array.from({ length: 72 }, (_, n) => n + 1);
  for (let first = 0; first < ids.length; first += 8) {
    const page = ids.slice(first, first + 8);
    app.nativeArchivePages(index(page.map(id), first + 8 < ids.length),
      ...page.map(at => at === 65 ? new Error("A received change is waiting to be saved.") : body(id(at), at)));
    await app.nativeArchiveRefresh(first > 0);
  }
  assert.deepEqual([app.archive().truncated, app.archive().unsettled], [true, true]);
  app.olderArchive();
  assert.deepEqual(app.archive().gaps.skipped.map((row: { action: string }) => row.action), [id(65)]);
  app.done();
});

test("names that do not fit send the lists back to their start at once", () => {
  const names = (from: number) => Array.from({ length: 40 }, (_, n) => id(from + n));
  const few = retryNativeArchiveGaps({ stalls: 0, skipped: [], missing: true, lost: names(1) });
  assert.deepEqual([few.gaps?.skipped.length, few.more], [40, undefined]);
  const many = retryNativeArchiveGaps({ stalls: 0, skipped: [], missing: true, lost: names(1) }, names(100));
  assert.deepEqual([many.gaps?.skipped.length, many.after, many.more, many.reviewedAfter], [64, null, true, null]);
  assert.equal(many.gaps?.missing, false, "the new pass finds the rest");
});

test("a change that waits for its save is read by name, without a new scan", async () => {
  const app = await openChat();
  app.nativeArchivePages(index([id(1), id(2)], false), new Error("A received change is waiting to be saved."), body(id(2), 2));
  await app.nativeArchiveRefresh();
  assert.deepEqual([app.archive().unsettled, !!app.archive().gaps?.missing], [true, false]);
  assert.equal(app.retryReceived(), true);
  assert.deepEqual(shownTimes(app), [2], "the other rows stay");
  const before = app.nativeArchiveCalls().length;
  app.nativeArchivePages(body(id(1), 1));
  await app.nativeArchiveRefresh(true);
  const calls = app.nativeArchiveCalls().slice(before);
  assert.deepEqual(calls.map((call: { archivedAction?: string }) => call.archivedAction), [id(1)]);
  assert.deepEqual([shownTimes(app).sort(), app.archive().unsettled], [[1, 2], false]);
  assert.equal(app.retryReceived(), false, "nothing is left to read by name");
  app.done();
});

test("without an archive, earlier messages come back from the live ones", async () => {
  const app = await openChat();
  app.nativeArchivePages({ ...index([], false), available: false });
  await app.nativeArchiveRefresh();
  const all = Array.from({ length: 130 }, (_, n) => n + 1);
  for (const at of all) {
    app.nativeHistory(body(id(at), at, "received-live"));
    await app.receiveNotice({ ...received, action: id(at) });
  }
  const shown = () => new Set([...app.received(), ...app.archive().items].map((row: { action: string }) => row.action)).size;
  assert.ok(shown() < 130 && app.archive().truncated, `${shown()} rows before`);
  app.olderArchive();
  const archived = app.nativeArchiveCalls().length;
  for (let n = 0; app.archive().fill && n < 20; n++) {
    const wanted = app.archive().wanted.slice(0, 8);
    app.nativeHistory(...wanted.map((action: string) => body(action, all.find(at => id(at) === action)!, "received-live")));
    await app.nativeArchiveRefresh(true);
  }
  assert.equal(app.nativeArchiveCalls().length, archived, "an archive read would find nothing");
  assert.equal(shown(), 130);
  app.done();
});

test("a burst of notices during a reread does not lose the record's next turn", async () => {
  const app = await openChat();
  for (let turn = 0; turn < 3; turn++) {
    app.nativeArchivePages(index([id(1)], false), new Error("The saved message could not be opened."));
    await app.nativeArchiveRefresh(turn > 0);
  }
  assert.equal(app.archive().retry, true);
  const held = deferred();
  app.nativeArchivePages(held.promise);
  const reading = app.nativeArchiveRefresh(true);
  await turn();
  // Each targeted read ends before the next notice, so no rescan is asked for.
  for (let n = 0; n < 65; n++) {
    app.nativeHistory({ backend: "text-v2", scope: "received-live", item: null });
    await app.receiveNotice({ server: 7, channel: "9", context, action: id(100 + n) });
  }
  held.resolve(body(id(1), 1));
  await reading;
  assert.equal(app.archive().retry, true, "the retired read leaves its request behind");
  app.nativeArchivePages(body(id(1), 1));
  await app.nativeArchiveRefresh(true);
  assert.deepEqual([app.archive().items.length, app.archive().retry], [1, false]);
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

test("an unfinished recheck is marked, and a notice for another message does not replace its native scan", async () => {
  const app = await openChat();
  const other = { ...own, ordinal: "1", action: "05".repeat(32) };
  const at = (row: typeof own, status: string) =>
    ({ ...selected(status), action: row.action, item: { revision: row.action, text: "original", status } });
  app.nativeHistory({ backend: "text-v2", scope: "own-saved-originals", next: "2", end_exclusive: "2", items: [own, other] });
  app.nativeOwnHistory(at(other, "pending"), at(own, "pending"));
  await app.nativeRefresh();
  await app.nativeReadOwn(own.action);
  app.nativeOwnHistory(...Array.from({ length: 16 }, () => ({ ...at(own, "pending"), scanning: true, item: null })));
  await app.nativeReadOwn(own.action);
  const waiting = { scanning: false, item: at(own, "pending").item, refreshPending: true };
  assert.deepEqual(app.nativeOwn().messages[own.action], { ...waiting, partial: true });

  const reads = () => app.nativeOwn().calls.slice(before).map((call: { ownAction: string }) => call.ownAction);
  const before = app.nativeOwn().calls.length;
  const notice = async (action: string) => {
    await app.receiveNotice({ ...checkpoint, action });
    app.syncRetry();
    await settle();
  };
  await notice(other.action);
  assert.deepEqual(reads(), [], "a read of the other message would start the scan over");
  assert.deepEqual(app.nativeOwn().messages[other.action], { ...waiting, item: at(other, "pending").item },
    "the pane still finds that row marked");

  // The row's own notice continues its scan. A failure ends its precedence.
  app.nativeOwnHistory(new Error("Chat history is busy. Try again."), at(other, "submitted"), at(own, "submitted"));
  await notice(own.action);
  assert.deepEqual(app.nativeOwn().messages[own.action], waiting);
  await notice(other.action);
  await notice(own.action);
  assert.deepEqual(reads(), [own.action, other.action, own.action]);
  for (const row of [own, other])
    assert.deepEqual(app.nativeOwn().messages[row.action], { scanning: false, item: at(row, "submitted").item });
  app.done();
});
