import test from "node:test";
import assert from "node:assert/strict";
import { decodeNativeOriginalPage, decodeNativeOwnMessage, decodeNativeReceived, decodeNativeReceivedNotice, readNativeAudit, readNativeHeldPosts, readNativeOriginals, readNativeOwnMessage, readNativeReviewedArchive, removeNativeReceived } from "./native-text-history.ts";
import { checkNativeRemovedPosts, decodeNativeReviewRemovals, nativeLeaveHistoryDisclosure, openNativeDepartedArchive, readNativeDepartedArchive } from "./native-text-history.ts";
import { readNativeCreateExtension, mergeNativeOriginalWindow, nativeInboxEntries, type NativeOriginal, type NativeOriginalPage, type NativeReceived } from "./native-text-history.ts";
import { keepNewestReceived, mergeNativeArchive, NATIVE_CLOCK_GRACE_MS, NATIVE_RECEIVED_LIMIT, NativeTimelineOrder, type NativeReceivedClaims } from "./native-text-history.ts";

test("Leave discloses member history access even when the roster is unavailable", () => {
  assert.match(nativeLeaveHistoryDisclosure(true), /reopen saved messages as the founder/);
  assert.match(nativeLeaveHistoryDisclosure(false), /lose access to it in the app/);
  assert.match(nativeLeaveHistoryDisclosure(undefined), /Only founders can reopen/);
  for (const role of [true, false, undefined]) {
    assert.match(nativeLeaveHistoryDisclosure(role), /keeps your encrypted history on this device/);
  }
});

test("moving the native history window in either direction preserves overlap, bounds and filtered gaps", () => {
  function page(start: number, next: number) {
    const items: NativeOriginal[] = Array.from({length: next - start}, (_, i) => ({
      ordinal: String(start + i), action: (start + i + 1).toString(16).padStart(64, "0"),
      signer: "02".repeat(32), channel: "1", presented_ms: "0", status: "submitted",
      body: {kind: "create", text: String(start + i), reply_to: null},
    }));
    return {start: String(start), next: String(next), end: "600", items};
  }
  const latest = page(344, 600);
  const earlier = mergeNativeOriginalWindow(latest, page(220, 348), true);
  assert.deepEqual(earlier, page(220, 476));
  assert.deepEqual(mergeNativeOriginalWindow(earlier, page(476, 600), false), latest);
  const gap = {...page(100, 140), items: []};
  assert.deepEqual(mergeNativeOriginalWindow(latest, gap, true), gap);
  const newSnapshot = {...page(400, 450), end: "601"};
  assert.deepEqual(mergeNativeOriginalWindow(latest, newSnapshot, true), newSnapshot);
});
test("native Inbox matches current scoped replies and bracketed mentions after merging visible projections", () => {
  const own: NativeOriginal = { ordinal:"0", action:"01".repeat(32), signer:"02".repeat(32), channel:"1",
    presented_ms:"0", status:"pending", body:{kind:"create",reply_to:null,text:"My message"} };
  const received = (action:string, text:string, reply_to:string|null, time:string): NativeReceived => ({
    action:action.repeat(32), text, certainty:"proven", presentation:{signer:"93".repeat(32),reply_to,presented_ms:time},
  });
  const archived = received("a1","Hi @[Rowan]",null,"5");
  const edit = {...archived,text:"A changed message"};
  const reply = received("a2","Answer",own.action,"9");
  const mention = received("a3","Hello @[Rowan]",null,"10");
  const echo = {...mention,action:own.action};
  assert.deepEqual(nativeInboxEntries([own],[archived,edit,reply,mention,echo,received("a4","Rowan",null,"15")],"Rowan"),
    [{message:mention,mention:true,reply:false},{message:reply,mention:false,reply:true}]);
  const renamed = received("a4","Hi @[Captain Rowan]",null,"11");
  assert.deepEqual(nativeInboxEntries([own],[mention,renamed,received("a5","Hi @[private]",null,"12")],["Rowan","Captain Rowan"]).map(entry=>entry.message),[renamed,mention]);
  assert.deepEqual(nativeInboxEntries([], [reply], "Rowan"), []);
  assert.deepEqual(nativeInboxEntries([own], [], "Rowan"), []);
});
const item={ordinal:"0",action:"01".repeat(32),signer:"02".repeat(32),channel:"9",presented_ms:"18446744073709551615",status:"pending",body:{kind:"create",text:"original",reply_to:null}};
test("departed audit binds the original native lock generation and discards late history", async () => {
  const archive = { generation: "18446744073709551615", canAudit: true };
  const opened = await openNativeDepartedArchive(async (command, args) => {
    assert.equal(command, "open_departed_chat_archive");
    assert.deepEqual(args, { passphrase: "secret", expectedUiGeneration: archive.generation });
    return archive;
  }, "secret", archive.generation, () => true);
  assert.deepEqual(opened, archive);
  await assert.rejects(openNativeDepartedArchive(async () => ({ ...archive, generation: "12" }),
    "secret", archive.generation, () => true));
  assert.equal(await readNativeDepartedArchive(async () => assert.fail("former member audit"),
    { ...archive, canAudit: false }, null, null, () => true), null);
  const reply = { backend: "text-v2", scope: "selected-shared-history-audit", target: null, next: null, items: [] };
  assert.deepEqual(await readNativeDepartedArchive(async (command, args) => {
    assert.equal(command, "get_departed_chat_history");
    assert.deepEqual(args, { expectedUiGeneration: archive.generation, target: null, after: null });
    return reply;
  }, archive, null, null, () => true), { items: [], next: null });
  let current = true;
  assert.equal(await readNativeDepartedArchive(async () => { current = false; return reply; },
    archive, null, null, () => current), null);
});
test("the founder audit reader binds each revision and drops replies for a departed view", async () => {
  const scope = { server: 1, channel: "9", context: "03".repeat(32) };
  const create = { action: item.action, signer: item.signer, original_digest: "04".repeat(32),
    admission: "05".repeat(32), presented_ms: item.presented_ms, parents: [], body: item.body };
  const deletion = { ...create, action: "11".repeat(32), parents: [create.action], body: { kind: "delete", create: create.action } };
  const reply = { backend: "text-v2", scope: "selected-shared-history-audit", target: create.action,
    next: null, items: [create, deletion] };
  const read = await readNativeAudit(async (command, args) => {
    assert.equal(command, "get_message_page");
    assert.deepEqual(args, { server: 1, channel: "9", expectedContext: scope.context, auditAction: create.action, auditAfter: null, limit: 8 });
    return reply;
  }, scope, create.action, null, () => true);
  assert.deepEqual(read, { items: [create, deletion], next: null });
  for (const invalid of [
    { ...reply, next: deletion.action },
    { ...reply, items: [deletion, create] },
    { ...reply, items: [create, { ...deletion, body: { ...deletion.body, create: item.signer } }] },
    { ...reply, target: item.signer },
  ]) {
    await assert.rejects(readNativeAudit(async () => invalid, scope, create.action, null, () => true));
  }
  let current = true;
  assert.equal(await readNativeAudit(async () => { current = false; return reply; }, scope, create.action, null, () => current), null);
});
test("native own-history keeps lossless cursors and rejects foreign scope or malformed bodies",()=>{
 const page={backend:"text-v2",scope:"own-saved-originals",next:"1",end_exclusive:"18446744073709551615",items:[item]};
 assert.deepEqual(decodeNativeOriginalPage(page,"0",null,"9"),page);
 for(const patch of [{backend:"legacy"},{scope:"group"},{next:"0"},{next:"01"},{next:"18446744073709551616"},{extra:true}])assert.throws(()=>decodeNativeOriginalPage({...page,...patch},"0",null,"9"));
 for(const patch of [{channel:"8"},{ordinal:"1"},{status:"received"},{body:{kind:"create",text:"",reply_to:null}},{body:{kind:"future"}},{body:{...item.body,text:"\ud800"}}])assert.throws(()=>decodeNativeOriginalPage({...page,items:[{...item,...patch}]},"0",null,"9"));
 assert.throws(()=>decodeNativeOriginalPage(page,"0","2","9"));
});

test("reviewed history advances a filtered page and reads each exact body independently", async () => {
  const target = { server: 1, channel: "9", context: "03".repeat(32) };
  const cursor = "a".repeat(438);
  const index = { backend: "text-v2", scope: "reviewed-archive-index", status: "current", ids: [], next: cursor };
  const action = "be".repeat(32);
  const body = { action, certainty: "proven", replyAllowed: false, text: "Recovered approved post" };
  const calls: Record<string, unknown>[] = [];
  const invoke = async (_command: string, args: Record<string, unknown>) => {
    calls.push(args);
    if (args.reviewedAfter === null) return index;
    if (args.reviewedAfter === cursor) return { ...index, ids: [action], next: null };
    assert.equal(args.archivedAction, action);
    return { backend: "text-v2", scope: "received-archive", item: body };
  };
  const first = await readNativeReviewedArchive(invoke, target, () => true, null);
  assert.equal(first?.next, cursor);
  assert.deepEqual(first?.items, []);
  const next = await readNativeReviewedArchive(invoke, target, () => true, cursor);
  assert.deepEqual(next?.items, [body]);
  assert.equal(next?.next, null);
  assert.equal(calls.length, 3);
  await assert.rejects(readNativeReviewedArchive(async () => ({ ...index, ids: [action, action] }), target, () => true, null));
  await assert.rejects(readNativeReviewedArchive(async () => ({ ...index, status: "stale" }), target, () => true, null));
  const stale = await readNativeReviewedArchive(async () => ({ ...index, status: "stale", next: null }), target, () => true, cursor);
  assert.equal(stale?.status, "stale");
});

test("held review pages advance across an unavailable window and reject stale or mixed results", async () => {
  const target = { server: 1, channel: "9", context: "03".repeat(32) };
  const cursor = "04".repeat(32);
  const reply = { backend: "text-v2", scope: "selected-held-posts", next: cursor, items: [], unavailable: 2 };
  const first = await readNativeHeldPosts(async (command, args) => {
    assert.equal(command, "get_message_page");
    assert.deepEqual(args, { server: 1, channel: "9", expectedContext: target.context, heldAfter: null, limit: 2 });
    return reply;
  }, target, null, () => true);
  assert.deepEqual(first, { items: [], next: cursor, unavailable: 2 });
  await assert.rejects(readNativeHeldPosts(async () => reply, target, cursor, () => true));
  await assert.rejects(readNativeHeldPosts(async () => ({ ...reply, items: null }), target, null, () => true));
  const held = { caseId: cursor, action: item.action, signer: item.signer, body: item.body,
    admission: "05".repeat(32), originalDigest: "06".repeat(32), removalHeader: "07".repeat(32), removalEpoch: "3",
    decision: { status: "undecided" } };
  const second = { ...reply, next: null, items: [held], unavailable: 0 };
  assert.deepEqual(await readNativeHeldPosts(async () => second, target, cursor, () => true),
    { next: null, items: [held], unavailable: 0 });
  await assert.rejects(readNativeHeldPosts(async () => ({ ...second, items: [held, held] }), target, cursor, () => true));
  const selected = { ...held, decision: { status: "selected", choice: "approve",
    decisionBodyId: "0a".repeat(32), streamEntryId: "0b".repeat(32) } };
  assert.deepEqual(await readNativeHeldPosts(async () => ({ ...second, items: [selected] }), target, cursor, () => true),
    { next: null, items: [selected], unavailable: 0 });
  await assert.rejects(readNativeHeldPosts(async () => ({ ...second, items: [
    { ...selected, decision: { ...selected.decision, decisionBodyId: "0".repeat(64) } },
  ] }), target, cursor, () => true));
  let current = true;
  assert.equal(await readNativeHeldPosts(async () => {
    current = false;
    return second;
  }, target, cursor, () => current), null);
});
test("removed-post device checks accept bounded counts and exact historical membership IDs", async () => {
  const target = { server: 1, channel: "9", context: "03".repeat(32) };
  const removal = { admission: "04".repeat(32), epoch: "3", fingerprint: "05".repeat(8) };
  assert.deepEqual(decodeNativeReviewRemovals([removal]), [removal]);
  for (const invalid of [[removal, removal], [{ ...removal, epoch: "0" }],
    [{ ...removal, admission: "00".repeat(32) }], [{ ...removal, fingerprint: "05" }],
    Array.from({ length: 65 }, () => removal)]) {
    assert.throws(() => decodeNativeReviewRemovals(invalid));
  }
  const contact = "c2".repeat(242);
  const reply = { complete: true, held: 1, alreadyInHistory: 2, unavailable: 0 };
  assert.deepEqual(await checkNativeRemovedPosts(async (command, args) => {
    assert.equal(command, "check_native_chat_removed_posts");
    assert.deepEqual(args, { server: 1, expectedContext: target.context, expectedAdmission: removal.admission, contact });
    return reply;
  }, target, removal.admission, contact, () => true), reply);
  for (const invalid of [{ ...reply, unavailable: 1 }, { ...reply, held: -1 },
    { ...reply, held: 2048 }, { ...reply, held: 0.5 }, { ...reply, original: "unsolicited" }]) {
    await assert.rejects(checkNativeRemovedPosts(async () => invalid, target, removal.admission, contact, () => true));
  }
  assert.equal(await checkNativeRemovedPosts(async () => assert.fail("retired view"),
    target, removal.admission, contact, () => false), null);
});
test("one filtered range advances the context cursor without chasing the next page",async()=>{
 const target = {server:1,channel:"9",context:"03".repeat(32)};
 let calls = 0;
 const result=await readNativeOriginals(async(_cmd,args)=>{
   calls++;
   assert.equal(args.endExclusive,"9");assert.equal(args.start,"0");
   return {backend:"text-v2",scope:"own-saved-originals",next:"8",end_exclusive:"9",items:[]};
 },target,()=>true,{next:"0",end:"9"});
 assert.equal(calls,1);
 assert.deepEqual(result,{start:"0",next:"8",end:"9",items:[]});
});
test("native tail rejects a partial window and discards a replaced view's late response",async()=>{
 const target = {server:1,channel:"9",context:"03".repeat(32)};
 await assert.rejects(readNativeOriginals(async()=>({
   backend:"text-v2",scope:"own-saved-originals",next:"999",end_exclusive:"1000",items:[],
 }),target,()=>true));
 let current=true;assert.equal(await readNativeOriginals(async()=>{current=false;return{};},target,()=>current),null);
});

test("a live received projection binds its action and remains within the native view limit", () => {
  const notice = { server: 7, channel: "9", context: "03".repeat(32), action: item.action };
  assert.deepEqual(decodeNativeReceivedNotice(notice), notice);
  assert.throws(() => decodeNativeReceivedNotice({ ...notice, text: "unsolicited plaintext" }));
  // A checkpoint of the user's own message is marked, and always names it.
  assert.deepEqual(decodeNativeReceivedNotice({ ...notice, own: true }), { ...notice, own: true });
  for (const invalid of [{ own: false }, { own: "true" }, { own: true, action: null }])
    assert.throws(() => decodeNativeReceivedNotice({ ...notice, ...invalid }));
  const first = { action: item.action, text: "received", certainty: "provisional" };
  const reply = { backend: "text-v2", scope: "received-live", item: first };
  assert.deepEqual(decodeNativeReceived(reply, item.action), first);
  assert.throws(() => decodeNativeReceived(reply, item.signer));
  assert.throws(() => decodeNativeReceived({ ...reply, item: { ...first, certainty: "saved-local" } }, item.action));
  const current = Array.from({ length: 64 }, (_, i) => ({
    action: i.toString(16).padStart(64, "0"),
    text: "received",
    certainty: "provisional" as const,
  }));
  const inserted = keepNewestReceived([...current, decodeNativeReceived(reply, item.action)!]);
  assert.equal(inserted.length, 64);
  assert.deepEqual(inserted.at(-1), first);
  const removed = removeNativeReceived(inserted, item.action);
  assert.deepEqual(removed, inserted.slice(0, -1));
  assert.equal(removeNativeReceived(removed, item.action), removed, "nothing to remove changes nothing on screen");
});

test("a full received window evicts by presentation time, not by arrival or ActionId order", () => {
  const at = (n: number, ms?: number) => ({ action: n.toString(16).padStart(64, "0"), text: "post", certainty: "proven" as const,
    ...(ms !== undefined && { presentation: { signer: item.signer, presented_ms: String(ms), reply_to: null } }) });
  const newest = at(0, 9_000);
  const full = [newest, ...Array.from({ length: 63 }, (_, n) => at(n + 1, 100 + n))];
  const kept = keepNewestReceived([...full, at(99, 500)]);
  assert.equal(kept.length, 64);
  assert.ok(kept.includes(newest));
  assert.ok(!kept.some(row => row.presentation?.presented_ms === "100"));
  // Without a signed time a row cannot claim to be recent.
  assert.ok(!keepNewestReceived([...full, at(98)]).some(row => !row.presentation));
});

const NOW = 1_800_000_000_000;
const honest = "a0".repeat(32), other = "b0".repeat(32);
/** Rows of one author. `from` keeps the action IDs of two calls apart. */
const posts = (from: number, signer: string, times: number[]): NativeReceived[] => times.map((ms, n) => ({
  action: (from + n).toString(16).padStart(64, "0"), text: String(ms), certainty: "proven",
  presentation: { signer, presented_ms: String(ms), reply_to: null } }));
const by = (rows: NativeReceived[], signer: string) => rows.filter(row => row.presentation?.signer === signer);
const range = (length: number, at: (n: number) => number) => Array.from({ length }, (_, n) => at(n));

test("a time far in the future is no claim to be recent", () => {
  // Without a bounded time these 64 rows would leave the honest author only a share.
  const future = posts(0, other, range(64, n => NOW + NATIVE_CLOCK_GRACE_MS + 1 + n));
  const current = posts(1_000, honest, range(40, n => NOW - n));
  const rows = [...future, ...current];
  const kept = keepNewestReceived(rows, 64, NOW);
  assert.equal(kept.length, 64);
  assert.deepEqual(by(kept, honest), current, "every current message stays");
  assert.deepEqual(kept, rows.filter(row => kept.includes(row)), "rows keep their order and their signed time");
  // One current row against a full window of dated ones, as in the review.
  assert.ok(keepNewestReceived([...future, current[0]], 64, NOW).includes(current[0]));
  // The largest time that the wire allows is not special.
  const wild = future.map(row => ({ ...row, presentation: { ...row.presentation!, presented_ms: "18446744073709551615" } }));
  assert.deepEqual(by(keepNewestReceived([...wild, ...current], 64, NOW), honest), current);
  // A clock that runs a little fast is ordinary.
  const fast = posts(0, other, [NOW + NATIVE_CLOCK_GRACE_MS]);
  assert.ok(keepNewestReceived([...posts(1_000, honest, range(64, n => NOW - n)), ...fast], 64, NOW).includes(fast[0]));
});

test("an author with a slow clock keeps their newest messages, and so does everyone for a reader with one", () => {
  const busy = posts(0, honest, range(200, n => NOW - n));
  const slow = posts(1_000, other, range(20, n => NOW - 86_400_000 - n));
  const kept = keepNewestReceived([...busy, ...slow], 64, NOW);
  assert.equal(kept.length, 64);
  assert.deepEqual(by(kept, other), slow.slice(0, 16), "half of the window, shared by two authors");
  assert.deepEqual(by(kept, honest), busy.slice(0, 48), "the rest still goes to the newest rows");
  // The reader's own clock is a day behind, so every recent row looks dated ahead.
  const late = keepNewestReceived([...busy, ...slow], 64, NOW - 86_400_000);
  assert.ok(late.includes(busy[0]) && late.includes(slow[0]));
});

test("a reader whose clock is a day behind still keeps the newest messages, and rows that are not ahead come first", () => {
  const behind = NOW - 86_400_000;
  // Every row looks dated ahead here. ActionIds say nothing about the times.
  const recent = posts(0, honest, range(200, n => NOW - (n * 7919) % 200));
  const times = (rows: NativeReceived[]) => rows.map(row => Number(row.presentation!.presented_ms)).sort((a, b) => b - a);
  assert.deepEqual(times(keepNewestReceived(recent, 64, behind)), range(64, n => NOW - n));
  // The rows that this clock can believe rank above the unshared rest of the others.
  const older = posts(1_000, other, range(40, n => behind - n));
  const kept = keepNewestReceived([...recent, ...older], 64, behind);
  assert.deepEqual(by(kept, other), older);
  assert.deepEqual(times(by(kept, honest)), range(24, n => NOW - n));
});

test("a flood of honest times cannot take the other authors' share, and ties are settled the same way every time", () => {
  const flood = posts(0, other, range(500, () => NOW));
  const quiet = posts(1_000, honest, range(30, n => NOW - 60_000 - n));
  const kept = keepNewestReceived([...flood, ...quiet], 64, NOW);
  assert.deepEqual(by(kept, honest), quiet.slice(0, 16));
  assert.equal(by(kept, other).length, 48, "the flood still gets the unshared half");
  const reversed = keepNewestReceived([...flood, ...quiet].reverse(), 64, NOW);
  assert.deepEqual(new Set(reversed), new Set(kept));
  // More authors than places: still a full window and never more.
  const crowd = range(100, n => n).flatMap(n => posts(n, n.toString(16).padStart(64, "c"), [NOW - n]));
  assert.deepEqual(keepNewestReceived(crowd, 64, NOW), crowd.slice(0, 64));
});

test("many silent authors cannot push the current conversation out of the window", () => {
  const signer = (n: number) => n.toString(16).padStart(64, "c");
  // Sixty people wrote once, a year ago. Two others talk now.
  const silent = range(60, n => n).flatMap(n => posts(n, signer(n), [NOW - 31_536_000_000 - n]));
  const talk = [...posts(1_000, honest, range(20, n => NOW - 2 * n)), ...posts(2_000, other, range(20, n => NOW - 2 * n - 1))];
  const kept = keepNewestReceived([...silent, ...talk], 64, NOW);
  assert.equal(kept.length, 64);
  // Two of the 32 shared places are theirs. They win the unshared half by time.
  const times = [...by(kept, honest), ...by(kept, other)].map(row => Number(row.presentation!.presented_ms)).sort((a, b) => b - a);
  assert.deepEqual(times, range(34, n => NOW - n));
  // With as many authors as shared places, everyone still has one.
  const fewer = [...silent.slice(0, 30), ...talk];
  const all = keepNewestReceived(fewer, 64, NOW);
  assert.equal(new Set(all.map(row => row.presentation!.signer)).size, 32);
});

test("missing rows are read newest first, not in the order of the shares", () => {
  const busy = posts(0, honest, range(60, n => NOW - n));
  const silent = posts(1_000, other, range(3, n => NOW - 31_536_000_000 - n));
  const ahead = posts(2_000, "c0".repeat(32), [NOW + 86_400_000]);
  const rows = [...silent, ...ahead, ...busy];
  const start = { items: [] as NativeReceived[], known: new Map() as NativeReceivedClaims, wanted: [] as string[], truncated: false };
  const read = mergeNativeArchive(start, rows, [], NOW);
  // A rescan starts from the remembered times alone.
  const again = mergeNativeArchive({ ...start, known: read.known }, [], [], NOW);
  assert.deepEqual(again.wanted, [...busy, ...silent, ...ahead].map(row => row.action));
});

test("merging one body at a time ends at the window that all of the signed times give", () => {
  const rows = [...posts(0, honest, range(150, n => NOW - (n * 7919) % 150)), ...posts(500, other, range(30, n => NOW - 86_400_000 - n)),
    ...posts(800, "c0".repeat(32), range(5, n => NOW + 86_400_000 + n))];
  const start = { items: [] as NativeReceived[], known: new Map() as NativeReceivedClaims, wanted: [] as string[], truncated: false };
  for (const order of [rows, [...rows].reverse()]) {
    let archive = { ...start, known: new Map() as NativeReceivedClaims };
    for (const row of order) archive = mergeNativeArchive(archive, [row], [row.action], NOW);
    // An evicted row can belong again. It is named, never shown from memory.
    const window = new Set([...archive.items.map(row => row.action), ...archive.wanted]);
    assert.deepEqual(window, new Set(keepNewestReceived(rows, 64, NOW).map(row => row.action)));
    assert.equal(archive.truncated, true);
    archive = mergeNativeArchive(archive, rows.filter(row => archive.wanted.includes(row.action)), [], NOW);
    assert.deepEqual(archive.wanted, []);
    assert.equal(archive.items.length, 64);
  }
});

test("a body that changes nothing on screen leaves the same archive object behind", () => {
  const start = { items: [] as NativeReceived[], reviewed: [] as NativeReceived[], known: new Map() as NativeReceivedClaims,
    wanted: [] as string[], truncated: false, fill: false };
  const recent = posts(100, honest, range(64, n => NOW - n));
  const full = mergeNativeArchive(start, recent, [], NOW);
  const [first, second] = posts(0, honest, [5, 6]);
  const offered = mergeNativeArchive(full, [first], [first.action], NOW);
  assert.equal(offered.truncated, true, "the first older row puts the button on offer");
  assert.equal(mergeNativeArchive(offered, [second], [second.action], NOW), offered);
  assert.equal(offered.known.size, 66, "its time is remembered all the same");
  const less = mergeNativeArchive(offered, [], [recent[0].action], NOW);
  assert.equal(less.items.length, 63);
  assert.deepEqual(less.wanted, [second.action], "a deletion names the next row and does not invent its text");
  assert.deepEqual([offered.fill, less.fill], [false, true], "a named row is always asked for");
  assert.equal(mergeNativeArchive(less, [], [second.action, first.action], NOW).fill, false, "with nothing left to name, the reads end");
  // Memory follows the native record limit.
  const huge = mergeNativeArchive(start, posts(10_000, honest, range(NATIVE_RECEIVED_LIMIT + 10, n => NOW - n)), [], NOW);
  assert.equal(huge.known.size, NATIVE_RECEIVED_LIMIT);
});

const YEAR = 365 * 86_400_000;
/** Rows as the pane gives them to the timeline. */
const shown = (rows: NativeReceived[], live = false, received = true) => rows.map(row => ({
  action: row.action, signer: row.presentation?.signer, stamp: row.presentation?.presented_ms, received, live }));
const actions = (rows: { action: string }[]) => rows.map(row => row.action);

test("a dozen messages dated years ahead stay above the newest one from somebody else", () => {
  const order = new NativeTimelineOrder();
  const future = shown(posts(0, other, range(12, n => NOW + YEAR + n)));
  const current = shown(posts(100, honest, [NOW - 1_000]));
  const all = [...future, ...current];
  const first = order.arrange(all, true, NOW);
  assert.deepEqual(actions(first), actions(all), "the current message is last");
  assert.deepEqual(first.map(row => row.misdated), [...range(12, () => 1).map(() => true), false]);
  assert.equal(first[0].stamp, future[0].stamp, "the signed time is left alone");
  // Messages that arrive now go to the end, whatever their date says.
  const next = shown(posts(200, honest, [NOW + 2_000]), true);
  const late = shown(posts(300, other, [NOW + YEAR + 50]), true);
  order.arrange([...all, ...next], true, NOW + 2_000);
  const open = [...all, ...next, ...late];
  assert.deepEqual(actions(order.arrange(open, true, NOW + 3_000)), actions(open));
  // A rescan drops the rows and brings them back in another order, from the archive.
  order.arrange([], false, NOW + 4_000);
  order.arrange([...late, ...current].map(row => ({ ...row, live: false })), false, NOW + 5_000);
  assert.deepEqual(actions(order.arrange([...open].reverse(), true, NOW + 6_000)), actions(open));
  // The date being reached at last moves nothing either.
  assert.deepEqual(actions(order.arrange(open, true, NOW + 2 * YEAR)), actions(open));
});

test("stored messages with an impossible time alternate with the newest others, and a wider window keeps them in place", () => {
  const order = new NativeTimelineOrder();
  const [h4, h3, h2, h1] = shown(posts(100, honest, [NOW - 4_000, NOW - 3_000, NOW - 2_000, NOW - 1_000]));
  const [f1, f2] = shown(posts(0, other, [NOW + YEAR + 1, NOW + YEAR + 2]));
  // The opening scan can still bring in newer messages, so nothing is fixed yet.
  assert.deepEqual(actions(order.arrange([f1, f2, h4, h3], false, NOW)), actions([f1, h4, f2, h3]));
  const settled = [h4, h3, f1, h2, f2, h1];
  assert.deepEqual(actions(order.arrange([f1, f2, h4, h3, h2, h1], true, NOW)), actions(settled));
  const [old] = shown(posts(200, honest, [NOW - 9_000]));
  const [f0] = shown(posts(300, other, [NOW + YEAR]));
  const wider = [old, h4, f0, h3, f1, h2, f2, h1];
  for (const ready of [false, true])
    assert.deepEqual(actions(order.arrange([f0, old, ...settled], ready, NOW + 60_000)), actions(wider));
  // Without the message it was placed above, a row still does not move.
  assert.deepEqual(actions(order.arrange(wider.filter(row => row !== h2), true, NOW + 60_000)), actions(wider.filter(row => row !== h2)));
});

test("a newer stored message dated ahead stays below the older ones of its sender, and moves nothing", () => {
  const order = new NativeTimelineOrder();
  const h = shown(posts(100, honest, range(24, n => NOW - 24_000 + n * 1_000)));
  const [f0, f1, f2, f3] = shown(posts(0, other, range(4, n => NOW + YEAR + n)));
  const [g1, g2] = shown(posts(50, "c0".repeat(32), [NOW + 2 * YEAR, NOW + 2 * YEAR + 1]));
  const opened = [h[0], h[1], f1, h[2], g2, h[3]];
  assert.deepEqual(actions(order.arrange([f1, g2, ...h.slice(0, 4)], true, NOW)), actions(opened));
  // No notice brought f2, so a scan finds it after twenty other messages. The
  // older g1 of another sender belongs far above it and must not pull it along.
  const later = [h[0], h[1], f1, g1, h[2], g2, ...h.slice(3, 23), f2, h[23]];
  for (const ready of [false, true])
    assert.deepEqual(actions(order.arrange([f2, g1, ...opened, ...h.slice(4)], ready, NOW + 60_000)), actions(later));
  // A wider window still puts the older one above, and a row without a newer
  // message to stand above stays just after the last one of its sender.
  const wider = [h[0], f0, h[1], ...later.slice(2, -1), f3, h[23]];
  assert.deepEqual(actions(order.arrange([f3, f0, ...later], true, NOW + 120_000)), actions(wider));
});

test("own messages and ordinary times keep the signed order exactly", () => {
  const order = new NativeTimelineOrder();
  const fast = shown(posts(0, other, [NOW + NATIVE_CLOCK_GRACE_MS]));
  const mine = shown(posts(10, "d0".repeat(32), [NOW - 5, NOW + YEAR]), false, false);
  const plain = shown(posts(20, honest, [NOW - 5, NOW]));
  const undated = shown([{ action: "ff".repeat(32), text: "Old reply", certainty: "proven" }]);
  const arranged = order.arrange([...undated, ...mine, ...fast, ...plain], true, NOW);
  // Equal times go by ActionId, and a row without a time is last.
  assert.deepEqual(actions(arranged), actions([mine[0], ...plain, ...fast, mine[1], ...undated]));
  assert.ok(arranged.every(row => !row.misdated));
  // With nothing else to stand above, a dated-ahead row is simply shown.
  const alone = shown(posts(30, other, [NOW + YEAR, NOW + YEAR + 1]));
  assert.deepEqual(actions(new NativeTimelineOrder().arrange(alone, true, NOW)), actions(alone));
});

test("an authenticated empty edit is a readable received body", () => {
  const reply = { backend: "text-v2", scope: "received-archive", item: { action: item.action, text: "", certainty: "proven" } };
  assert.equal(decodeNativeReceived(reply, item.action, "received-archive")?.text, "");
  assert.throws(() => decodeNativeReceived({ ...reply, item: { ...reply.item, text: null } }, item.action, "received-archive"));
});

test("delivery disclosure requires an ordinary reply with a valid admission", () => {
  const source = "ba".repeat(32);
  const read = (meta: Record<string,unknown>, only = false) => decodeNativeReceived({
    backend:"text-v2",scope:"received-archive",item:{
      action:source,text:"response",certainty:"proven",presentation:meta,...(only ? {replyAllowed:false} : {}),
    }
  }, source, "received-archive");
  const meta = {signer:source,presented_ms:"10",reply_to:"11".repeat(32),reply_admission:"ab".repeat(32)};
  assert.equal(read(meta)?.presentation?.reply_admission,meta.reply_admission);
  assert.throws(() => read({...meta,reply_admission:"truncated"}));
  assert.throws(() => read({...meta,reply_to:null}));
  assert.throws(() => read(meta,true));
});

test("message presentation accepts canonical signed metadata and preserves review-only decisions", () => {
  const presentation = { signer: "2a".repeat(32), presented_ms: "18446744073709551615", reply_to: item.action };
  const read = (metadata: unknown) => decodeNativeReceived({backend: "text-v2", scope: "received-archive",
    item: { action: item.action, text: "post", certainty: "proven", replyAllowed: false, presentation: metadata }}, item.action, "received-archive");
  assert.deepEqual(read(presentation)?.presentation, presentation);
  assert.equal(read(presentation)?.replyAllowed, false);
  for (const invalid of [{...presentation, signer:"short"}, {...presentation, reply_to:1}, {...presentation, presented_ms:"18446744073709551616"}]) {
    assert.throws(() => read(invalid));
  }
});

test("opening a long outbox reads its newest saved message and can revisit older pages", async () => {
  const starts: number[] = [];
  const read = async (_command: string, args: Record<string, unknown>) => {
    const start = args.latest === true ? 292 : Number(args.start), next = Math.min(300, start + 8);
    starts.push(start);
    return {backend:"text-v2",scope:"own-saved-originals",next:String(next),end_exclusive:"300",
      items: Array.from({length:next-start}, (_,i) => ({ ...item, ordinal:String(start+i), action:(start+i).toString(16).padStart(64,"0") })) };
  };
  const target = {server:1,channel:item.channel,context:"03".repeat(32)};
  const tail = await readNativeOriginals(read, target, () => true);
  assert.equal(tail?.items.at(-1)?.ordinal,"299");
  assert.deepEqual(starts,[292]);
  const older = await readNativeOriginals(read, target, () => true, {next:"284",end:"300"});
  assert.equal(older?.next,tail?.start);
});

test("own message reads bind the Create and keep partial and retired plaintext out of the UI", async () => {
  const target = { server: 1, channel: "9", context: "03".repeat(32) };
  const selected = { backend: "text-v2", scope: "own-message-revision", action: item.action, scanning: false,
    item: { revision: "7a".repeat(32), text: "exact edited text", status: "submitted" } };
  assert.deepEqual(decodeNativeOwnMessage(selected, item.action), { scanning: false, item: selected.item });
  assert.throws(() => decodeNativeOwnMessage(selected, item.signer));
  assert.throws(() => decodeNativeOwnMessage({ ...selected, scanning: true }, item.action));
  const holder = "bb".repeat(32);
  assert.deepEqual(decodeNativeOwnMessage({ ...selected, item:{...selected.item, holders:[holder]} }, item.action).item?.holders, [holder]);
  for (const holders of [[holder,holder],["bad"], Array(65).fill(holder),null]) {
    assert.throws(() => decodeNativeOwnMessage({...selected,item:{...selected.item,holders}},item.action));
  }
  let calls = 0;
  const scanning = await readNativeOwnMessage(async (_command, args) => {
    calls++;
    assert.deepEqual(args, { server: 1, channel: "9", expectedContext: target.context, ownAction: item.action, presentation: "confirmed-copies" });
    return { ...selected, scanning: true, item: null };
  }, target, item.action, () => true);
  assert.equal(calls, 16);
  assert.deepEqual(scanning, { scanning: true, item: null });
  let pausedCalls = 0;
  const pause = await readNativeOwnMessage(async () => {
    pausedCalls++;
    return { ...selected, scanning: true, item: null };
  }, target, item.action, () => true, () => true);
  assert.equal(pausedCalls, 1, "a waiting writer gets the turn after the first partial IPC");
  assert.deepEqual(pause, { scanning: true, item: null });
  assert.deepEqual(await readNativeOwnMessage(async () => selected, target, item.action, () => true, () => true),
    decodeNativeOwnMessage(selected, item.action), "a completed selection is still returned");
  let current = true;
  assert.equal(await readNativeOwnMessage(async () => { current = false; return selected; }, target, item.action, () => current), null);
  current = true;
  assert.equal(await readNativeOwnMessage(async () => {
    current = false;
    return { ...selected, scanning: true, item: null };
  }, target, item.action, () => current, () => true), null, "retirement wins over a writer yield");
});

test("a verified extension preserves a complete tail across filtered pages and checks every Create receipt", async () => {
  const target = { server: 1, channel: "3", context: "10".repeat(32) };
  const first: NativeOriginal = { ...item, channel: target.channel, status: "pending", body: { kind: "create", text: "original", reply_to: null } };
  const previous = { start: "0", next: "8", end: "8", items: [first] };
  const edit: NativeOriginal = { ...first, ordinal: "8", action: "aa".repeat(32), body: { kind: "edit", create: first.action, text: "edited" } };
  const adds = [9, 17].map(ordinal => ({ ...first, ordinal: String(ordinal), action: ordinal.toString(16).padStart(2, "0").repeat(32) }));
  const page = (next: string, items: NativeOriginal[]): NativeOriginalPage => ({ backend: "text-v2", scope: "own-saved-originals", next, end_exclusive: "18", items });
  const pages = [page("16", [edit, adds[0]]), page("18", [adds[1]])];
  const calls: unknown[] = [], mutations: unknown[] = [];
  const extend = (second: NativeOriginalPage, receipts = [first, ...adds], window = previous) => readNativeCreateExtension(async (_, args) => {
    calls.push(args);
    return args.start === "8" ? pages[0] : second;
  }, target, () => true, window, receipts, changes => mutations.push([...changes]));
  const extended = await extend(pages[1]);
  assert.deepEqual(extended, { window: { start: "0", next: "18", end: "18", items: [first, edit, ...adds] }, latest: adds[1].action });
  assert.deepEqual(calls, ["8", "16"].map(start => ({ server: 1, channel: "3", expectedContext: target.context, start, endExclusive: start === "8" ? null : "18", limit: 8 })));
  assert.deepEqual(mutations, [[[first.action, edit.action]]]);
  assert.equal(await extend(page("18", [])), null, "a receipt cannot be hidden by filtering");
  assert.equal(await extend(page("18", [{ ...adds[1], action: "ff".repeat(32) }])), null);
  assert.equal(await extend(page("18", [{ ...adds[1], body: { kind: "delete", create: first.action } }])), null);
  assert.equal(await extend(pages[1], adds, { ...previous, next: "7" }), null);
  assert.equal(await extend(pages[1], [{ ...adds[1], ordinal: "40" }]), null);
  assert.equal(calls.length, 8, "past windows and over-budget extensions do not read native pages");
  let current = true;
  assert.equal(await readNativeCreateExtension(async () => { current = false; return pages[0]; }, target,
    () => current, previous, adds, () => assert.fail("a retired page cannot invalidate selections")), null);
  const known: unknown[] = [];
  assert.equal(await readNativeCreateExtension(async () => ({ ...pages[0], end_exclusive: "80" }), target,
    () => true, previous, adds, changes => known.push([...changes])), null);
  assert.deepEqual(known, [[[first.action, edit.action]]], "an oversized delta still invalidates the observed mutation");
});
