import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { compile } from "svelte/compiler";
import { pendingManagerApp, deferred, settle } from "./pending-manager-fixture.test.ts";
const context="03".repeat(32);
const row={ordinal:"0",action:"01".repeat(32),signer:"02".repeat(32),channel:"9",presented_ms:"123",status:"pending",body:{kind:"create",text:"original",reply_to:null}};
test("actual App Native send seals critical4 before its checked route and skips Legacy context lookup",async()=>{
 const app=pendingManagerApp({});await app.hydrate();app.nativeConversation(7,"9",context);app.type("original");
 app.nativeHistory({backend:"text-v2",scope:"own-saved-originals",next:"1",end_exclusive:"1",items:[row]});
 app.answer(async args=>({backend:"text-v2",disposition:"saved-local",retry_token:args.retryToken,message_id:row.action,ordinal:"0"}));
 assert.equal(await app.send(),"sent");const state=app.state();assert.equal(state.contextCalls,0);assert.equal(state.submissions.length,1);
 const sent=state.submissions[0];assert.equal(sent.sealed.version,4);const intent=Object.values(sent.sealed.nativeTextIntents)[0] as {token:string;text:string};
 assert.equal(intent.token,sent.args.retryToken);assert.equal(intent.text,"original");assert.equal(sent.args.expectedContext,context);
 assert.equal(state.draft,"");assert.deepEqual(state.nativeTextIntents,{});assert.equal(state.nativeOriginals.length,1);
 assert.equal(state.nativeHistoryCalls[0].expectedContext,context);assert.equal(state.nativeHistoryCalls[0].anchor,undefined);app.done();
});
test("actual App native seal failure keeps composer and exact intent without any invocation",async()=>{
 const app=pendingManagerApp({});await app.hydrate();app.nativeConversation(7,"9",context);app.type("original");app.failSaves(true);
 assert.equal(await app.send(),"uncertain");const state=app.state();assert.equal(state.draft,"original");assert.equal(state.submissions.length,0);assert.equal(state.contextCalls,0);assert.equal(Object.keys(state.nativeTextIntents).length,1);
 assert.deepEqual(app.unsavedCreates(),Object.keys(state.nativeTextIntents));app.done();
});
const token="04".repeat(32);
const retained={version:4,drafts:{"7:9":"original"},readMarks:{},nativeTextIntents:{[token]:{kind:"create",token,server:7,channel:"9",expectedContext:context,text:"original"}}};
const saved=(args:Record<string,unknown>)=>({backend:"text-v2",disposition:"saved-local",retry_token:args.retryToken,message_id:row.action,ordinal:"0"});
test("confirmed removal retires only the original conversation before native dispatch", async () => {
  const app = pendingManagerApp({});
  await app.hydrate();
  app.nativeConversation(7, "9", context);
  app.openFixtureWiki("Private title");
  app.type("keep this draft");
  const gate = deferred();
  app.holdSave(gate.promise);
  const send = app.send();
  await settle();
  assert.equal(app.state().writes.length, 1);
  const otherContext = "05".repeat(32);
  app.seedEventPane();
  app.receiveMembership({ server: 7, context: otherContext, removed: true });
  assert.equal(app.eventState().evTitle,"Private title");
  assert.equal(app.nativeRemoved(7, context), false);

  app.receiveMembership({ server: 7, context, removed: true });
  assert.deepEqual(app.eventState(), { events: [], evTitle:"", evBody:"", flashEventId:"", confirmDeleteEventId:"", eventSaving:false });
  assert.deepEqual(app.wikiContents(), [], "removal clears the open Wiki and its drafts synchronously");
  app.receiveMembership({ server: 7, context, removed: false });
  gate.resolve();
  assert.equal(await send, "uncertain");
  assert.equal(app.state().draft, "keep this draft");
  await app.nativeRetry();
  app.syncRetry();
  assert.deepEqual(app.retryTimers(), []);
  assert.equal(await app.send(), "refused");
  assert.equal(app.state().submissions.length, 0);
  const [retainedToken] = Object.keys(app.state().sealed.nativeTextIntents);
  assert.equal(app.state().sealed.nativeTextIntents[retainedToken].expectedContext, context);

  app.nativeConversation(7, "9", otherContext);
  app.type("different conversation");
  app.answer(async args => saved(args));
  assert.equal(await app.send(), "sent");
  assert.equal(app.state().submissions[0].args.expectedContext, otherContext);
  assert.deepEqual(Object.keys(app.state().sealed.nativeTextIntents), [retainedToken]);
  app.done();
});
test("native App seals only a mutation for its displayed revision and discards retired reads", async () => {
  const app = pendingManagerApp({});
  await app.hydrate();
  app.nativeConversation(7, "9", context);
  const history = { backend: "text-v2", scope: "own-saved-originals", next: "1", end_exclusive: "1", items: [row] };
  const revision = "09".repeat(32);
  const visible = { backend: "text-v2", scope: "own-message-revision", action: row.action, scanning: false,
    item: { revision, text: "Current text", status: "pending" } };
  app.nativeHistory(history);
  app.nativeOwnHistory({ ...visible, scanning: true, item: null }, visible);
  await app.nativeRefresh();
  assert.equal(app.nativeOwn().messages[row.action].item.revision, revision);
  assert.deepEqual(app.nativeOwn().calls, [0, 1].map(() => ({ server: 7, channel: "9", expectedContext: context, ownAction: row.action, presentation: "confirmed-copies" })));
  await app.nativeChange(row.action, row.action, "stale edit");
  assert.equal(app.state().submissions.length, 0);
  app.answer(async args => saved(args));
  const late = deferred<unknown>();
  app.nativeHistory(history);
  app.nativeOwnHistory(late.promise);
  const mutation = app.nativeChange(row.action, revision, "Next edit");
  await settle();
  const submit = app.state().submissions[0];
  assert.equal(submit.command, "edit_message");
  assert.equal(submit.args.expectedRevision, revision);
  assert.equal(submit.sealed.nativeTextIntents[submit.args.retryToken].expectedRevision, revision);
  app.retireFoundUiForReauth();
  late.resolve(visible);
  await mutation;
  assert.deepEqual(app.nativeOwn().messages, {});
  app.done();
});

test("saving an edit keeps the oldest of eight loaded messages visible and selectable", async () => {
  const app = pendingManagerApp({});
  await app.hydrate();
  app.nativeConversation(7, "9", context);
  const creates = Array.from({ length: 8 }, (_, i) => ({
    ...row, ordinal: String(i), action: (i + 1).toString(16).padStart(64, "0"),
  }));
  const first = creates[0];
  const page = (end: string, items: unknown[]) => ({
    backend: "text-v2", scope: "own-saved-originals", next: end, end_exclusive: end, items,
  });
  const selected = (revision: string, text: string) => ({
    backend: "text-v2", scope: "own-message-revision", action: first.action,
    scanning: false, item: { revision, text, status: "submitted" },
  });
  app.nativeHistory(page("8", creates));
  await app.nativeRefresh();
  app.nativeOwnHistory(selected(first.action, "original"));
  await app.nativeReadOwn(first.action);
  const before = app.state();

  const edit = { ...first, ordinal: "8", action: "aa".repeat(32),
    body: { kind: "edit", create: first.action, text: "The edited message" } };
  app.answer(async args => ({ ...saved(args), message_id: edit.action, ordinal: edit.ordinal }));
  // A replacement tail would contain the edit and omit its original message.
  app.nativeHistory(page("9", [...creates.slice(1), edit]));
  app.nativeOwnHistory(selected(edit.action, "The edited message"));
  await app.nativeChange(first.action, first.action, "The edited message");
  assert.deepEqual(app.state().nativeOriginals, before.nativeOriginals);
  assert.deepEqual(app.state().nativeCursor, before.nativeCursor);
  assert.equal(app.state().nativeHistoryCalls.length, 1);
  assert.equal(app.nativeOwn().calls.at(-1).ownAction, first.action);
  assert.equal(app.nativeOwn().messages[first.action].item.text, "The edited message");

  // The edited revision is selectable as the basis of the next mutation.
  app.answer(async args => ({ ...saved(args), message_id: "bb".repeat(32), ordinal: "9" }));
  app.nativeOwnHistory({ ...selected(edit.action, ""), item: null });
  await app.nativeChange(first.action, edit.action, null);
  assert.equal(app.state().submissions.at(-1).args.expectedRevision, edit.action);
  assert.deepEqual(app.nativeOwn().messages[first.action], { scanning: false, item: null });
  assert.deepEqual(app.state().nativeOriginals, before.nativeOriginals);
  assert.deepEqual(app.state().nativeCursor, before.nativeCursor);
  app.done();
});

async function retryPair() {
  const app = pendingManagerApp({});
  await app.hydrate();
  app.nativeConversation(7, "9", context);
  const second = { ...row, action: "12".repeat(32), ordinal: "1" };
  const selected = (action: string, text: string) => ({
    backend: "text-v2", scope: "own-message-revision", action,
    scanning: false, item: { revision: action, text, status: "submitted" },
  });
  app.nativeHistory({ backend: "text-v2", scope: "own-saved-originals", next: "2", end_exclusive: "2", items: [row, second] });
  app.nativeOwnHistory(selected(second.action, "second original"), selected(row.action, "first original"));
  await app.nativeRefresh();
  await app.nativeReadOwn(row.action);
  const originals = app.state().nativeOriginals;

  app.answer(async () => { throw new Error("uncertain save"); });
  app.nativeOwnHistory(selected(row.action, "first original"));
  await app.nativeChange(row.action, row.action, "new first message");
  app.nativeOwnHistory(selected(second.action, "second original"));
  await app.nativeChange(second.action, second.action, null);
  assert.equal(Object.keys(app.state().nativeTextIntents).length, 2);

  const firstRevision = "ab".repeat(32);
  app.answer(async args => args.messageId === row.action
    ? { ...saved(args), message_id: firstRevision, ordinal: "2" }
    : { ...saved(args), message_id: "cd".repeat(32), ordinal: "3" });
  return { app, second, selected, originals, firstRevision };
}

test("retrying two mutations retires both prior revisions before the first reselection finishes", async () => {
  const { app, second, selected, originals, firstRevision } = await retryPair();
  const firstRead = deferred<unknown>();
  app.nativeOwnHistory(firstRead.promise, { ...selected(second.action, ""), item: null });
  const retry = app.nativeRetry();
  // Let both writes and their journal cleanup settle while selection stays gated.
  await new Promise<void>(resolve => setImmediate(resolve));
  assert.equal(Object.keys(app.state().nativeTextIntents).length, 0);
  assert.equal(app.nativeOwn().calls.at(-1).ownAction, row.action);
  assert.deepEqual(app.nativeOwn().messages, {}, "neither stale revision is visible while the first read waits");

  firstRead.resolve({ ...selected(row.action, "new first message"),
    item: { revision: firstRevision, text: "new first message", status: "submitted" } });
  await retry;
  assert.equal(app.nativeOwn().messages[row.action].item.revision, firstRevision);
  assert.deepEqual(app.nativeOwn().messages[second.action], { scanning: false, item: null });
  assert.deepEqual(app.state().nativeOriginals, originals);
  assert.equal(app.state().nativeHistoryCalls.length, 1);
  app.done();
});

for (const partial of [true, false]) {
  test(`a sealed Create precedes the next mutation target and receipt burst after a ${partial ? "partial" : "complete"} selection`, async () => {
    const { app, second, selected, firstRevision } = await retryPair();
    try {
      const first = deferred<unknown>();
      app.nativeOwnHistory(first.promise);
      const retry = app.nativeRetry();
      await new Promise<void>(resolve => setImmediate(resolve));
      const reads = app.nativeOwn().calls.length;
      assert.equal(app.nativeOwn().calls.at(-1).ownAction, row.action);
      assert.deepEqual(app.nativeOwn().messages, {});
      const writes = app.state().submissions.length;
      app.type("original");
      assert.equal(await app.manualSend(), "uncertain");
      const [sealed] = Object.keys(app.state().sealed.nativeTextIntents);
      assert.ok(sealed);
      const edited = { ...selected(row.action, ""), item: { revision: firstRevision, text: "updated", status: "submitted" } };
      first.resolve(partial ? { ...edited, scanning: true, item: null } : edited);
      await retry;
      assert.equal(app.nativeOwn().calls.length, reads, "batch releases its owner before selecting the second target");
      assert.equal(app.nativeOwn().messages[second.action], undefined);

      const response = deferred<unknown>();
      app.answer(async () => response.promise);
      const notice = { server: 7, channel: "9", context };
      await app.receiveNotice({ ...notice, action: second.action });
      app.syncRetry();
      await settle();
      await app.receiveNotice({ ...notice, action: row.action });
      app.syncRetry();
      await settle();
      assert.equal(app.nativeOwn().calls.length, reads, "neither waiting nor active writer competes with receipt reads");
      assert.deepEqual(app.nativeOwn().messages, partial ? {}
        : { [row.action]: { scanning: false, item: edited.item, refreshPending: true } },
      "a receipt keeps only a finished selection while it waits to be read again");
      const added = { ...row, action: "ef".repeat(32), ordinal: "4" };
      app.nativeHistory({ backend: "text-v2", scope: "own-saved-originals", next: "5", end_exclusive: "5", items: [
        { ...row, ordinal: "2", action: firstRevision, body: { kind: "edit", create: row.action, text: "updated" } },
        { ...row, ordinal: "3", action: "cd".repeat(32), body: { kind: "delete", create: second.action } },
        added,
      ] });
      app.nativeOwnHistory(selected(added.action, "original"), { ...selected(second.action, ""), item: null }, edited);
      response.resolve({ ...saved({ retryToken: sealed }), message_id: added.action, ordinal: "4" });
      await new Promise<void>(resolve => setImmediate(resolve));
      app.syncRetry(); await settle();
      app.syncRetry(); await settle();
      assert.deepEqual(app.state().submissions.slice(writes).map((call: { args: { retryToken: string } }) => call.args.retryToken), [sealed]);
      assert.deepEqual(app.state().sealed.nativeTextIntents, {});
      assert.deepEqual(app.nativeOwn().calls.slice(reads).map((call: { ownAction: string }) => call.ownAction),
        [added.action, second.action, row.action]);
      assert.equal(app.nativeOwn().messages[second.action].item, null);
      assert.equal(app.nativeOwn().messages[row.action].item.revision, firstRevision);
    } finally { app.done(); }
  });
}

test("editing and retrying a mutation preserve the older window and reselect its target", async () => {
  const app = pendingManagerApp({});
  await app.hydrate();
  app.nativeConversation(7, "9", context);
  const creates = Array.from({ length: 16 }, (_, i) => ({
    ...row, ordinal: String(i), action: (i + 1).toString(16).padStart(64, "0"),
  }));
  const first = creates[0];
  const page = (next: string, items: typeof creates) => ({
    backend: "text-v2", scope: "own-saved-originals", next, end_exclusive: "24", items,
  });
  const selected = (revision: string, text: string) => ({
    backend: "text-v2", scope: "own-message-revision", action: first.action,
    scanning: false, item: { revision, text, status: "submitted" },
  });
  app.nativeHistory(page("24", []), page("16", creates.slice(8)), page("8", creates.slice(0, 8)));
  await app.nativeRefresh();
  await app.nativeRefresh(false, true, true);
  await app.nativeRefresh(false, true, true);
  app.nativeOwnHistory(selected(first.action, "original"));
  await app.nativeReadOwn(first.action);
  const before = app.state();

  app.answer(async args => ({ backend: "text-v2", retry_token: args.retryToken, disposition: "uncertain" }));
  app.nativeOwnHistory(selected(first.action, "original"));
  await app.nativeChange(first.action, first.action, "Retry this edit");
  const retryToken = app.state().submissions[0].args.retryToken;
  assert.deepEqual(app.state().nativeOriginals, before.nativeOriginals);
  assert.equal(app.nativeOwn().messages[first.action].item.revision, first.action);

  const edited = "bb".repeat(32);
  app.answer(async args => ({ ...saved(args), message_id: edited, ordinal: "26" }));
  app.nativeOwnHistory(new Error("Chat history is busy. Try again."));
  await app.nativeRetry();
  assert.equal(app.state().submissions[1].args.retryToken, retryToken);
  assert.equal(app.nativeOwn().messages[first.action], undefined, "Busy cannot retain the old selected revision");
  assert.deepEqual(app.state().nativeOriginals, before.nativeOriginals);
  assert.deepEqual(app.state().nativeCursor, before.nativeCursor);
  assert.equal(app.state().nativeHistoryCalls.length, 3);
  app.nativeOwnHistory(selected(edited, "Retry this edit"));
  await app.nativeReadOwn(first.action);
  assert.equal(app.nativeOwn().messages[first.action].item.text, "Retry this edit");
  app.done();
});

test("native composer and automatic retry carry the same sealed reply parent", async () => {
  const app = pendingManagerApp({});
  await app.hydrate();
  app.nativeConversation(7, "9", context);
  app.type("a reply");
  app.reply(row.action);
  app.answer(async args => ({ backend: "text-v2", disposition: "uncertain", retry_token: args.retryToken }));
  assert.equal(await app.send(), "uncertain");
  const first = app.state().submissions[0];
  const retryToken = String(first.args.retryToken);
  assert.equal(first.args.replyTo, row.action);
  assert.equal(first.sealed.nativeTextIntents[retryToken].replyTo, row.action);
  app.type("a reply");
  app.answer(async args => saved(args));
  await app.nativeRetry();
  const next = app.state();
  assert.equal(next.draft, "a reply", "the identical new plain draft is independent");
  assert.deepEqual(next.submissions[1].args, first.args);
  assert.deepEqual(next.nativeTextIntents, {});
  app.done();
});
test("actual native scheduler retries old v4 custody without guessing whether an identical restored draft was sent",async()=>{
 const app=pendingManagerApp(retained);await app.hydrate();app.nativeConversation(7,"9",context);app.answer(async args=>saved(args));
 app.syncRetry();assert.deepEqual(app.retryTimers(),[5000]);app.fireRetry();await settle();await settle();
 assert.equal(app.state().submissions.length,1);assert.equal(app.state().submissions[0].args.retryToken,token);
 assert.deepEqual(app.state().nativeTextIntents,{});assert.equal(app.state().draft,"original");
 assert.equal(app.state().submissions.length,1);app.done();
});
test("a restored token due during receipt reads owns the next turn before later same-room sends", async () => {
  const app = pendingManagerApp(retained);
  try {
    await app.hydrate();
    app.nativeConversation(7, "9", context);
    app.nativeHistory({ backend: "text-v2", scope: "own-saved-originals", next: "1", end_exclusive: "1", items: [row] });
    await app.nativeRefresh();
    app.type("later");
    assert.equal(await app.manualSend(), "uncertain");
    const later = Object.keys(app.state().sealed.nativeTextIntents).find(key => key !== token);
    assert.ok(later);
    app.syncRetry();
    const notice = { server: 7, channel: "9", context, action: row.action };
    for (let n = 0; n < 3; n++) {
      const held = deferred<unknown>();
      app.nativeOwnHistory(held.promise);
      await app.receiveNotice(notice);
      app.syncRetry(); app.syncRetry();
      assert.deepEqual(app.retryTimers(), [5000], "reader admission leaves the session timer armed");
      if (n === 2) {
        app.fireRetry();
        await app.receiveNotice(notice);
        app.syncRetry();
        assert.equal(app.state().submissions.length, 0);
      }
      held.resolve({ backend: "text-v2", scope: "own-message-revision", action: row.action, scanning: false, item: null });
      await settle();
      if (n !== 2) app.syncRetry();
    }
    const reads = app.nativeOwn().calls.length;
    const first = deferred<unknown>();
    app.answer(async args => args.retryToken === token ? first.promise
      : { ...saved(args), message_id: "ab".repeat(32), ordinal: "2" });
    app.syncRetry(); await settle();
    assert.equal(app.nativeOwn().calls.length, reads, "no next receipt while the writer is due");
    assert.equal(app.state().submissions[0].args.retryToken, token);
    first.resolve({ ...saved({ retryToken: token }), message_id: "ac".repeat(32), ordinal: "1" });
    await new Promise<void>(resolve => setImmediate(resolve));
    assert.deepEqual(app.state().submissions.map((call: { args: { retryToken: string } }) => call.args.retryToken), [token, later]);
    assert.deepEqual(app.state().sealed.nativeTextIntents, {});
  } finally { app.done(); }
});

test("native automatic retry owns admission and preserves a draft edited while its seal waits",async()=>{
 const app=pendingManagerApp(retained);await app.hydrate();app.nativeConversation(7,"9",context);const gate=deferred();app.holdSave(gate.promise);app.answer(async args=>saved(args));
 const retry=app.nativeRetry();await settle();app.type("different draft");
 assert.equal(await app.send(),"refused");assert.equal(app.state().submissions.length,0);
 gate.resolve();await retry;assert.equal(app.state().draft,"different draft");assert.equal(app.state().submissions.length,1);app.done();
});
test("an old native retry cannot block or finish a new generation's retry",async()=>{
 const app=pendingManagerApp(retained);await app.hydrate();app.nativeConversation(7,"9",context);
 const oldReply=deferred<unknown>(),newReply=deferred<unknown>();let calls=0;
 app.answer(async()=>++calls===1?oldReply.promise:newReply.promise);
 const old=app.nativeRetry();await settle();app.lock();await app.unlock();app.nativeConversation(7,"9",context);
 const newer=app.nativeRetry();await settle();assert.equal(app.state().submissions.length,2);
 assert.equal(app.state().submissions[1].args.retryToken,token);const generation=app.state().uiStateLoadGeneration;
 oldReply.resolve(saved(app.state().submissions[0].args));await old;
 assert.equal(app.state().nativeRetryGeneration,generation);assert.equal(await app.send(),"refused");
 newReply.resolve(saved(app.state().submissions[1].args));await newer;
 assert.equal(app.state().nativeRetryGeneration,null);assert.deepEqual(app.state().nativeTextIntents,{});app.done();
});
test("actual native history distinguishes a failed read and empty filtered progress from absence",async()=>{
 const app=pendingManagerApp({});await app.hydrate();app.nativeConversation(7,"9",context);app.nativeHistory(new Error("read failed"));await app.nativeRefresh();
 assert.equal(app.state().nativeHistoryLoaded,false);assert.match(app.state().nativeHistoryError!,/could not be loaded/);
 app.nativeHistory({backend:"text-v2",scope:"own-saved-originals",next:"1000",end_exclusive:"1000",items:[]});
 await app.nativeRefresh();assert.equal(app.state().nativeHistoryLoaded,true);assert.deepEqual(app.state().nativeCursor,{start:"992",next:"1000",end:"1000"});assert.deepEqual(app.state().nativeOriginals,[]);app.done();
});

test("received text is fetched for the exact installed view and discarded after retirement", async () => {
  const app = pendingManagerApp({});
  await app.hydrate();
  app.nativeConversation(7, "9", context);
  const notice = { server: 7, channel: "9", context, action: row.action };
  await app.receiveNotice({ ...notice, context: "aa".repeat(32) });
  assert.equal(app.state().nativeHistoryCalls.length, 0);
  const received = { action: row.action, text: "Remote original", certainty: "provisional" };
  const reply = { backend: "text-v2", scope: "received-live", item: received };
  app.nativeHistory(reply);
  await app.receiveNotice(notice);
  assert.deepEqual(app.state().nativeHistoryCalls[0], {
    server: 7, channel: "9", expectedContext: context, receivedAction: row.action, presentation: "signed-reply",
  });
  assert.deepEqual(app.received(), [received]);
  assert.deepEqual(app.state().nativeOriginals, []);

  const previousView = deferred<unknown>();
  app.nativeHistory(previousView.promise);
  const previous = app.receiveNotice(notice);
  await settle();
  await app.receiveNotice({ ...notice, action: null });
  previousView.resolve(reply);
  await previous;
  assert.deepEqual(app.received(), []);

  const pending = deferred<unknown>();
  app.nativeHistory(pending.promise);
  const read = app.receiveNotice(notice);
  await settle();
  app.retireFoundUiForReauth();
  pending.resolve(reply);
  await read;
  assert.deepEqual(app.received(), []);
  app.done();
});

test("retrying a failed earlier window keeps its requested cursor and snapshot end", async () => {
  const app=pendingManagerApp({});await app.hydrate();app.nativeConversation(7,"9",context);
  const page=(next:number) => ({backend:"text-v2",scope:"own-saved-originals",next:String(next),end_exclusive:"300",items:[]});
  app.nativeHistory(page(300));
  await app.nativeRefresh();
  assert.equal(app.state().nativeCursor.start,"292");
  app.nativeHistory(new Error("Read temporarily failed"));
  await app.nativeRefresh(false,true,true);
  assert.equal(app.state().nativeHistoryCalls.at(-1).start,"284");
  app.nativeHistory(page(292));
  await app.retryFailedNativeHistory();
  // Both reads covered adjacent ordinal ranges, even though they contained
  // no originals in this channel. Returning toward the tail needn't re-read them.
  assert.deepEqual(app.state().nativeCursor,{start:"284",next:"300",end:"300"});
  app.done();
});

test("received invalidations survive a Busy read and other actions wait for the same lane", async () => {
  const app = pendingManagerApp({});
  await app.hydrate();
  app.nativeConversation(7, "9", context);
  const notice = { server: 7, channel: "9", context, action: row.action };
  const other = "93".repeat(32);
  const reply = (action: string, text: string) => ({ backend: "text-v2", scope: "received-live", item: { action, text, certainty: "provisional" } });
  app.nativeHistory(reply(row.action, "Original"));
  await app.receiveNotice(notice);

  const blocked = deferred<unknown>();
  app.nativeHistory(blocked.promise, reply(other, "Second"), { backend: "text-v2", scope: "received-live", item: null });
  const changed = app.receiveNotice(notice);
  await settle();
  const queued = app.receiveNotice({ ...notice, action: other });
  await app.receiveNotice(notice);
  assert.deepEqual(app.received(), []);
  assert.deepEqual(app.state().nativeHistoryCalls.map((call: { receivedAction: string }) => call.receivedAction), [row.action, row.action]);
  blocked.reject(new Error("Chat history is busy. Try again."));
  await Promise.all([changed, queued]);
  assert.deepEqual(app.state().nativeHistoryCalls.map((call: { receivedAction: string }) => call.receivedAction), [row.action, row.action, other, row.action]);
  assert.deepEqual(app.received().map((item: { text: string }) => item.text), ["Second"]);
  app.done();
});

test("a recovered deletion supersedes an older live reply already in flight", async () => {
  const app = pendingManagerApp({});
  await app.hydrate();
  app.nativeConversation(7, "9", context);
  const notice = { server: 7, channel: "9", context, action: row.action };
  const previous = { backend: "text-v2", scope: "received-live",
    item: { action: row.action, text: "Before recovery", certainty: "provisional" } };
  const deleted = { ...previous, item: null };
  app.nativeHistory(previous);
  await app.receiveNotice(notice);
  assert.equal(app.received().length, 1);

  const delayed = deferred<unknown>();
  app.nativeHistory(delayed.promise, deleted);
  const originalRead = app.receiveNotice(notice);
  await settle();
  await app.receiveNotice(notice);
  assert.deepEqual(app.received(), []);
  delayed.resolve(previous);
  await originalRead;
  assert.deepEqual(app.received(), []);
  app.nativeHistory(deleted);
  await app.receiveNotice(notice);
  assert.deepEqual(app.received(), []);
  app.done();
});

test("invite preview retries only transient contention and never joins automatically", async () => {
  const app = pendingManagerApp({});
  await app.hydrate();
  app.setNativeJoin("original invitation", "127.0.0.1",
    new Error("Invite preview is busy. Try again."), { approved_host_required: true });
  await app.nativeJoin();
  assert.deepEqual(app.nativeJoinCalls().map((call: { command: string }) => call.command), ["preview_invite", "preview_invite"]);
  assert.equal(app.state().busy, false);
  assert.equal(app.state().activeServerId, null);
  app.done();
});

test("changing an invitation while its preview is busy abandons the old review", async () => {
  const app = pendingManagerApp({});
  await app.hydrate();
  app.setNativeJoin("original invitation", "", new Error("Invite preview is busy. Try again."));
  const old = app.nativeJoin();
  await settle();
  app.setNativeJoin("new invitation", "", { approved_host_required: true });
  await old;
  assert.equal(app.nativeJoinCalls().length,1);
  await app.nativeJoin();
  assert.deepEqual(app.nativeJoinCalls().map((call: { args: {inviteHex:string} }) => call.args.inviteHex), ["original invitation","new invitation"]);
  app.done();
});

test("locking clears a reviewed invitation, its host and private group label before another vault opens", async () => {
  const app = pendingManagerApp({});
  await app.hydrate();
  app.setNativeJoin("previous vault invitation", "127.0.0.1", {approved_host_required:true});
  await app.nativeJoin();
  app.nameJoinedGroup("private name");
  assert.equal(app.inviteForm().code,"previous vault invitation");
  app.lock();
  const cleared={invite:"",preview:null,code:"",host:"",name:"",error:""};
  assert.deepEqual(app.inviteForm(),cleared);
  await app.unlock();
  assert.deepEqual(app.inviteForm(),cleared);
  await app.nativeJoin();
  assert.equal(app.nativeJoinCalls().length,1);
  app.done();
});

test("a slow preview is single-flight and cannot repopulate the form after lock", async () => {
  const app = pendingManagerApp({});
  await app.hydrate();
  const slow=deferred<{approved_host_required:boolean}>();
  app.setNativeJoin("previous invitation", "127.0.0.1", slow.promise);
  const old=app.nativeJoin();
  await settle();
  assert.equal(app.state().busy,false);
  await app.nativeJoin();
  assert.equal(app.nativeJoinCalls().length,1);
  app.lock();
  await app.unlock();
  slow.resolve({approved_host_required:true});
  await old;
  assert.deepEqual(app.inviteForm(),{invite:"",preview:null,code:"",host:"",name:"",error:""});
  app.done();
});

test("a confirmed Join repeats an unstarted admission with the same preview and inputs", async () => {
  const app = pendingManagerApp({});
  await app.hydrate();
  const stamp = "9007199254740993";
  app.setNativeJoin("invitation", "127.0.0.1", {approved_host_required:true, join_generation:stamp},
    new Error("Chat is busy preparing to join."),
    {backend:"text-v2",server:7,context,channel:"9",name:"Group",display_name:"Catte",is_dm:false});
  await app.nativeJoin();
  await app.nativeJoin();
  const joins = app.nativeJoinCalls().filter((call: {command:string}) => call.command === "join_server");
  assert.equal(joins.length, 2);
  assert.equal(joins[0].args.expectedJoinGeneration, stamp);
  assert.deepEqual(joins[0].args, joins[1].args);
  assert.equal(app.state().activeServerId, 7);
  app.done();
});

test("a confirmed Join ignores a stale pre-admission refusal and never repeats a possibly started Join", async () => {
  const app = pendingManagerApp({});
  await app.hydrate();
  const preview = {approved_host_required:true, join_generation:"8"};
  app.setNativeJoin("invitation", "127.0.0.1", preview, new Error("Chat is busy. Retry the same invitation."));
  await app.nativeJoin();
  await app.nativeJoin();
  assert.equal(app.nativeJoinCalls().length, 2);
  assert.match(app.inviteForm().error, /Retry the same invitation/);

  const late = deferred<never>();
  app.setNativeJoin("other invitation", "127.0.0.1", preview, late.promise);
  await app.nativeJoin();
  const joining = app.nativeJoin();
  await settle();
  app.lock();
  await app.unlock();
  late.reject(new Error("Chat is busy preparing to join."));
  await joining;
  assert.equal(app.nativeJoinCalls().length, 4);
  assert.equal(app.inviteForm().error, "");
  app.done();
});

test("continuous local contention ends the confirmed Join without issuing a late dial", async t => {
  const app = pendingManagerApp({});
  await app.hydrate();
  const refusal = deferred<never>();
  app.setNativeJoin("invitation", "127.0.0.1", {approved_host_required:true, join_generation:"8"}, refusal.promise);
  await app.nativeJoin();
  let elapsed = 0;
  t.mock.method(performance, "now", () => elapsed);
  const joining = app.nativeJoin();
  elapsed = 29_999;
  refusal.reject(new Error("Chat is busy preparing to join."));
  await settle();
  elapsed = 30_001;
  await joining;
  assert.equal(app.nativeJoinCalls().length, 2);
  assert.match(app.inviteForm().error, /Joining hasn't started/);
  assert.equal(app.state().busy, false);
  app.done();
});

test("a permanent invite error returns from review without retrying or connecting", async () => {
  const app=pendingManagerApp({});
  await app.hydrate();
  app.setNativeJoin("expired invitation","127.0.0.1",new Error("This Chat V2 invite has expired."));
  await app.nativeJoin();
  assert.match(app.inviteForm().error,/expired/);
  assert.equal(app.nativeJoinCalls().length,1);
  app.done();
});

test("joining with an approved recovery preview starts history after the join releases Busy", async () => {
  const app = pendingManagerApp({});
  await app.hydrate();
  app.setNativeJoin("original invitation", "127.0.0.1",
    { approved_host_required: true, expires_at_ms: 1 },
    { backend: "text-v2", server: 7, context, channel: "9", name: "Joined group", display_name: "Catte", is_dm: false },
  );
  await app.nativeJoin();
  assert.deepEqual(app.nativeJoinCalls().map((call: { command: string }) => call.command), ["preview_invite"]);
  assert.equal(app.state().nativeHistoryCalls.length, 0);
  app.nativeHistory(new Error("Chat history is busy. Try again."));
  await app.nativeJoin();
  assert.deepEqual(app.nativeJoinCalls().map((call: { command: string }) => call.command), ["preview_invite", "join_server"]);
  assert.equal(app.nativeJoinCalls()[1].args.approvedHost, "127.0.0.1");
  assert.equal(app.state().activeServerId, 7);
  assert.deepEqual(app.state().nativeHistoryCalls.map((call: { expectedContext: string }) => call.expectedContext), [context, context]);
  assert.equal(app.state().nativeHistoryLoaded, true);
  app.done();
});

test("only a checked available inventory can report archive capacity", async () => {
  const app = pendingManagerApp({});
  await app.hydrate();
  app.nativeConversation(7, "9", context);
  const index = { backend: "text-v2", scope: "received-archive-index", available: true, ids: [], more: false };
  app.nativeArchivePages({ ...index, atCapacity: true });
  await app.nativeArchiveRefresh();
  assert.equal(app.archive().atCapacity, true);
  for (const invalid of [{ available: false, atCapacity: true }, { atCapacity: "true" }]) {
    app.nativeArchivePages({ ...index, ...invalid });
    await app.nativeArchiveRefresh();
    assert.match(app.archive().note, /could not be loaded/);
  }
  app.nativeArchivePages(index);
  await app.nativeArchiveRefresh();
  assert.equal(app.archive().atCapacity, undefined);
  app.done();
});

test("an unsettled live change can reveal capacity after the last page without rereading bodies", async () => {
  const app = pendingManagerApp({});
  await app.hydrate();
  app.nativeConversation(7, "9", context);
  const index = { backend: "text-v2", scope: "received-archive-index", available: true, ids: [], more: false };
  app.nativeArchivePages(index, { ...index, ids: [row.action], atCapacity: true });
  await app.nativeArchiveRefresh();
  const pending = new Error("A received change is waiting to be saved.");
  app.nativeHistory(pending, pending);
  const notice = { server: 7, channel: "9", context, action: row.action };
  await app.receiveNotice(notice);
  await settle();
  assert.equal(app.archive().atCapacity, true);
  await app.receiveNotice(notice);
  assert.equal(app.nativeArchiveCalls().length, 2);
  assert.equal(app.archive().after, null);
  app.done();
});

test("a live refusal during a page defers one capacity check and preserves the next cursor", async () => {
  const app = pendingManagerApp({});
  await app.hydrate();
  app.nativeConversation(7, "9", context);
  const ids = Array.from({ length: 8 }, (_, i) => i.toString(16).padStart(64, "0"));
  const index = { backend: "text-v2", scope: "received-archive-index", available: true, ids, more: true };
  const first = deferred<unknown>(), check = deferred<unknown>();
  const body = { backend: "text-v2", scope: "received-archive", item: null };
  app.nativeArchivePages(index, first.promise, ...ids.slice(1).map(() => body), check.promise,
    { ...index, ids: [], more: false });
  const page = app.nativeArchiveRefresh();
  await settle();
  const waiting = new Error("A received change is waiting to be saved.");
  app.nativeHistory(waiting, waiting, waiting);
  const notice = { server: 7, channel: "9", context, action: row.action };
  await app.receiveNotice(notice);
  await app.receiveNotice(notice);
  assert.equal(app.nativeArchiveCalls().length, 2);
  first.resolve(body);
  await page;
  assert.equal(app.archive().loading, true);
  assert.equal(app.archive().more, true);
  assert.equal(app.nativeArchiveCalls().length, 10);
  check.resolve(index);
  await settle();
  assert.equal(app.archive().loading, false);
  await app.nativeArchiveRefresh(true);
  assert.equal(app.nativeArchiveCalls()[10].archiveAfter, ids.at(-1));
  await app.receiveNotice(notice);
  assert.equal(app.nativeArchiveCalls().length, 11, "appending preserves the cooldown");
  app.done();
});

test("quiet Busy capacity checks retry once per floor and retire on lock", async t => {
  let now = 0;
  t.mock.method(performance, "now", () => now);
  for (const lock of [true, false]) {
    const app = pendingManagerApp({});
    await app.hydrate();
    app.nativeConversation(7, "9", context);
    const index = { backend: "text-v2", scope: "received-archive-index", available: true, ids: [], more: false };
    app.nativeArchivePages(index, new Error("Chat history is busy. Try again."), { ...index, atCapacity: true });
    await app.nativeArchiveRefresh();
    app.nativeHistory(new Error("A received change is waiting to be saved."));
    await app.receiveNotice({ server: 7, channel: "9", context, action: row.action });
    await settle();
    assert.equal(app.archive().unsettled, true);
    assert.equal(app.archive().atCapacity, undefined);
    if (lock) app.retireFoundUiForReauth();
    now += 15_000;
    assert.equal(app.fireCapacity(), lock ? 0 : 1);
    await settle();
    assert.equal(app.nativeArchiveCalls().length, lock ? 2 : 3);
    if (!lock) {
      assert.equal(app.archive().atCapacity, true);
      assert.equal(app.archive().after, null);
    }
    app.done();
  }
});

test("a below-cap index does not settle an append refusal, a checked live read does", async () => {
  const app = pendingManagerApp({});
  await app.hydrate();
  app.nativeConversation(7, "9", context);
  const index = { backend: "text-v2", scope: "received-archive-index", available: true, ids: [], more: false };
  app.nativeArchivePages(index, index);
  await app.nativeArchiveRefresh();
  const notice = { server: 7, channel: "9", context, action: row.action };
  app.nativeHistory(new Error("A received change is waiting to be saved."),
    { backend: "text-v2", scope: "received-live", item: null });
  await app.receiveNotice(notice);
  await settle();
  assert.equal(app.archive().unsettled, true);
  assert.equal(app.archive().atCapacity, undefined);
  await app.receiveNotice(notice);
  assert.equal(app.archive().unsettled, false);
  assert.equal(app.nativeArchiveCalls().length, 2);
  app.done();
});

test("a change that waits behind a limit that is already known is still announced", async () => {
  const app = pendingManagerApp({});
  await app.hydrate();
  app.nativeConversation(7, "9", context);
  app.nativeArchivePages({ backend: "text-v2", scope: "received-archive-index", available: true, ids: [], more: false, atCapacity: true });
  await app.nativeArchiveRefresh();
  assert.equal(app.archive().atCapacity, true);
  const notice = { server: 7, channel: "9", context, action: row.action };
  app.nativeHistory(new Error("A received change is waiting to be saved."),
    { backend: "text-v2", scope: "received-live", item: null });
  await app.receiveNotice(notice);
  await settle();
  // The pane shows the line and the refresh button from these two.
  assert.equal(app.archive().unsettled, true);
  assert.equal(app.archive().atCapacity, true);
  assert.equal(app.nativeArchiveCalls().length, 1, "the index cannot say more than it did");
  await app.receiveNotice(notice);
  assert.equal(app.archive().unsettled, false);
  app.done();
});

test("rescan keeps a missing Create warning and the original diagnostic floor", async t => {
  let now = 0;
  t.mock.method(performance, "now", () => now);
  for (const retire of ["none", "lock", "switch"]) {
    const app = pendingManagerApp({});
    await app.hydrate();
    app.nativeConversation(7, "9", context);
    const notice = { server: 7, channel: "9", context, action: row.action };
    const index = { backend: "text-v2", scope: "received-archive-index", available: true, ids: [], more: false };
    app.nativeArchivePages(index, new Error("Chat history is busy. Try again."), index, { ...index, atCapacity: true });
    await app.nativeArchiveRefresh();
    app.nativeHistory(new Error("A received change is waiting to be saved."));
    await app.receiveNotice(notice);
    await settle();
    const deadline = app.archive().capacityRetryAt;
    now += 5_000;
    await app.receiveNotice({ ...notice, action: null });
    app.requestNativeArchive();
    await app.loadRequestedNativeArchive();
    assert.equal(app.archive().unsettled, true);
    assert.deepEqual(app.archive().items, []);
    assert.equal(app.archive().capacityRetryAt, deadline);
    assert.equal(app.nativeArchiveCalls().length, 3);
    if (retire === "lock") app.retireFoundUiForReauth();
    if (retire === "switch") {
      app.nativeConversation(8, "9", context);
      app.requestNativeArchive();
    }
    now += 10_000;
    assert.equal(app.fireCapacity(), retire === "none" ? 1 : 0);
    await settle();
    if (retire === "none") assert.equal(app.archive().atCapacity, true);
    else assert.equal(app.archive(), null);
    app.done();
  }
});

test("failed rescan cannot restore an already checked live warning", async () => {
  const app = pendingManagerApp({});
  await app.hydrate();
  app.nativeConversation(7, "9", context);
  const notice = { server: 7, channel: "9", context, action: row.action };
  const index = { backend: "text-v2", scope: "received-archive-index", available: true, ids: [], more: false };
  const delayed = deferred<unknown>();
  app.nativeArchivePages(index, index, delayed.promise);
  await app.nativeArchiveRefresh();
  app.nativeHistory(new Error("A received change is waiting to be saved."),
    { backend: "text-v2", scope: "received-live", item: null });
  await app.receiveNotice(notice);
  await settle();
  const reading = app.nativeArchiveRefresh();
  await settle();
  await app.receiveNotice(notice);
  delayed.resolve({ malformed: true });
  await reading;
  assert.equal(app.archive().unsettled, false);
  assert.equal(app.archive().retry, true);
  app.done();
});

test("a delayed capacity result cannot follow its conversation through lock", async () => {
  const app = pendingManagerApp({});
  await app.hydrate();
  app.nativeConversation(7, "9", context);
  const index = { backend: "text-v2", scope: "received-archive-index", available: true, ids: [], more: false };
  const check = deferred<unknown>();
  app.nativeArchivePages(index, check.promise);
  await app.nativeArchiveRefresh();
  app.nativeHistory(new Error("A received change is waiting to be saved."));
  await app.receiveNotice({ server: 7, channel: "9", context, action: row.action });
  assert.equal(app.archive().loading, true);
  app.retireFoundUiForReauth();
  check.resolve({ ...index, atCapacity: true });
  await settle();
  assert.equal(app.archive(), null);
  app.done();
});

test("real App reads saved received bodies and suppresses them after a live change", async () => {
  const app = pendingManagerApp({});
  await app.hydrate();
  app.nativeConversation(7, "9", context);
  const index = { backend: "text-v2", scope: "received-archive-index", available: true, ids: [row.action], more: false };
  const item = { action: row.action, text: "Received before restart", certainty: "provisional" };
  const saved = { backend: "text-v2", scope: "received-archive", item };
  app.nativeArchivePages(index, saved);
  await app.nativeArchiveRefresh();
  assert.deepEqual(app.archive().items, [item]);
  assert.deepEqual(app.nativeArchiveCalls(), [
    { server: 7, channel: "9", expectedContext: context, archiveAfter: null, limit: 8 },
    { server: 7, channel: "9", expectedContext: context, archivedAction: row.action, presentation: "signed-reply" },
  ]);

  const pending = deferred<unknown>();
  app.nativeArchivePages(index, pending.promise);
  app.nativeHistory({ backend: "text-v2", scope: "received-live", item: null });
  const read = app.nativeArchiveRefresh();
  await settle();
  await app.receiveNotice({ server: 7, channel: "9", context, action: row.action });
  pending.resolve(saved);
  await read;
  assert.deepEqual(app.archive().items, []);
  app.nativeArchivePages(index, new Error("A received change is waiting to be saved."));
  await app.nativeArchiveRefresh();
  assert.deepEqual(app.archive().items, []);
  assert.deepEqual([app.archive().unsettled, app.archive().note], [true, null], "a change that is being saved is not unreadable");

  const retired = deferred<unknown>();
  app.nativeArchivePages(index, retired.promise);
  const old = app.nativeArchiveRefresh();
  await settle();
  app.retireFoundUiForReauth();
  retired.resolve(saved);
  await old;
  assert.equal(app.archive(), null);
  app.done();
});

test("the requested first archive page waits for an active send to retire", async () => {
  const app = pendingManagerApp({});
  await app.hydrate();
  app.nativeConversation(7, "9", context);
  app.type("Message in the previous conversation");
  const submitting = deferred<unknown>();
  app.answer(async () => submitting.promise);
  const send = app.send();
  await settle();
  assert.equal(app.state().submissions.length, 1);
  const replacement = "06".repeat(32);
  const item = { action: row.action, text: "Recovered in the new conversation", certainty: "provisional" };
  app.nativeConversation(8, "10", replacement);
  app.nativeArchivePages(
    { backend: "text-v2", scope: "received-archive-index", available: true, ids: [row.action], more: false },
    { backend: "text-v2", scope: "received-archive", item },
  );
  app.requestNativeArchive();
  await app.loadRequestedNativeArchive();
  assert.deepEqual(app.nativeArchiveCalls(), []);
  submitting.resolve(saved(app.state().submissions[0].args));
  await send;
  await app.loadRequestedNativeArchive();
  assert.deepEqual(app.archive().items, [item]);
  await app.loadRequestedNativeArchive();
  assert.equal(app.nativeArchiveCalls().length, 2);
  assert.ok(app.nativeArchiveCalls().every((args: Record<string, unknown>) => args.server === 8 && args.expectedContext === replacement));
  app.done();
});

test("a verified archive body is visible before the next read and cannot reappear after invalidation", async () => {
  const app = pendingManagerApp({});
  await app.hydrate();
  app.nativeConversation(7, "9", context);
  const first = { action: row.action, text: "Verified saved body", certainty: "proven" };
  const other = "11".repeat(32);
  const waiting = deferred<unknown>();
  app.nativeArchivePages(
    { backend: "text-v2", scope: "received-archive-index", available: true, ids: [first.action, other], more: false },
    { backend: "text-v2", scope: "received-archive", item: first },
    waiting.promise,
  );
  const reading = app.nativeArchiveRefresh();
  await settle();
  assert.deepEqual(app.archive().items, [first]);
  assert.equal(app.archive().after, null, "the page has not settled");
  app.nativeHistory({ backend: "text-v2", scope: "received-live", item: null });
  await app.receiveNotice({ server: 7, channel: "9", context, action: first.action });
  waiting.resolve({ backend: "text-v2", scope: "received-archive", item: null });
  await reading;
  assert.deepEqual(app.archive().items, []);
  assert.equal(app.archive().after, other);
  app.done();
});

test("an invalidation requests a fresh archive page and active removal retires its in-flight reply", async () => {
  const app = pendingManagerApp({});
  await app.hydrate();
  app.nativeConversation(7, "9", context);
  const notice = { server: 7, channel: "9", context, action: null };
  const index = { backend: "text-v2", scope: "received-archive-index", available: true, ids: [row.action], more: false };
  const item = { action: row.action, text: "Old saved text", certainty: "provisional" };
  const saved = { backend: "text-v2", scope: "received-archive", item };
  const delayed = deferred<unknown>();
  app.nativeArchivePages(index, delayed.promise);
  app.requestNativeArchive();
  const first = app.loadRequestedNativeArchive();
  await settle();
  await app.receiveNotice(notice);
  app.nativeArchivePages(index, { ...saved, item: null });
  await app.loadRequestedNativeArchive();
  await app.receiveNotice(notice);
  await app.loadRequestedNativeArchive();
  assert.equal(app.nativeArchiveCalls().length, 2, "only the retiring archive read may own IPC");
  delayed.resolve(saved);
  await first;
  await app.loadRequestedNativeArchive();
  assert.deepEqual(app.archive().items, []);

  const removed = deferred<unknown>();
  await app.receiveNotice(notice);
  app.nativeArchivePages(index, removed.promise);
  const last = app.loadRequestedNativeArchive();
  await settle();
  app.receiveMembership({ server: 7, context, removed: true });
  removed.resolve(saved);
  await last;
  assert.equal(app.archive(), null);
  await app.nativeArchiveRefresh();
  assert.equal(app.nativeArchiveCalls().length, 6);
  app.done();
});

test("a guarded archive deletion retires an older live reply even if a later body stays Busy", async () => {
  const app = pendingManagerApp({});
  await app.hydrate();
  app.nativeConversation(7, "9", context);
  const deleted = row.action;
  const other = "11".repeat(32);
  const old = { backend: "text-v2", scope: "received-live", item: { action: deleted, text: "Old live body", certainty: "provisional" } };
  const keep = { action: other, text: "Different live body", certainty: "provisional" };
  const notice = { server: 7, channel: "9", context };
  app.nativeHistory(old, { ...old, item: keep });
  await app.receiveNotice({ ...notice, action: deleted });
  await app.receiveNotice({ ...notice, action: other });
  const delayed = deferred<unknown>();
  app.nativeHistory(delayed.promise);
  const stale = app.receiveNotice({ ...notice, action: deleted });
  await settle();
  const busy = new Error("Chat history is busy. Try again.");
  app.nativeArchivePages(
    { backend: "text-v2", scope: "received-archive-index", available: true, ids: [deleted, other], more: false },
    { backend: "text-v2", scope: "received-archive", item: null },
    busy, busy, busy, busy,
  );
  await app.nativeArchiveRefresh();
  delayed.resolve(old);
  await stale;
  assert.deepEqual(app.received(), [keep]);
  assert.deepEqual(app.archive().items, []);
  assert.equal(app.archive().after, null);
  app.done();
});

test("an archive body that stays Busy preserves the cursor for an exact retry", async () => {
  const app = pendingManagerApp({});
  await app.hydrate();
  app.nativeConversation(7, "9", context);
  const index = { backend: "text-v2", scope: "received-archive-index", available: true, ids: [row.action], more: false };
  const busy = new Error("Chat history is busy. Try again.");
  app.nativeArchivePages(index, busy, busy, busy, busy);
  await app.nativeArchiveRefresh();
  assert.equal(app.archive().after, null);
  assert.match(app.archive().note, /could not be loaded/);
  assert.equal(app.nativeArchiveCalls().length, 5);
  const item = { action: row.action, text: "Retry uses the same cursor", certainty: "provisional" };
  app.nativeArchivePages(index, { backend: "text-v2", scope: "received-archive", item });
  await app.nativeArchiveRefresh();
  assert.equal(app.nativeArchiveCalls()[5].archiveAfter, null);
  assert.deepEqual(app.archive().items, [item]);
  app.done();
});

test("the capped archive window can revisit its first posts after paging past 64", async () => {
  const app = pendingManagerApp({});
  await app.hydrate();
  app.nativeConversation(7,"9",context);
  const id = (n: number) => n.toString(16).padStart(64,"0");
  const body = (action: string) => ({backend:"text-v2",scope:"received-archive",item:{action,text:action,certainty:"proven"}});
  for (let start=0; start<=64; start+=8) {
    const ids = Array.from({length:8}, (_,i) => id(start+i));
    app.nativeArchivePages({backend:"text-v2",scope:"received-archive-index",available:true,ids,more:start<64}, ...ids.map(body));
    await app.nativeArchiveRefresh(start>0);
  }
  assert.equal(app.archive().truncated,true);
  assert.equal(app.archive().items.length,64);
  assert.ok(!app.archive().items.some((item: {action: string}) => item.action === id(0)));
  // A rescan leaves rows outside the window alone. Only a wider window asks for
  // them, and rows without a signed time go by ActionId from the highest.
  app.olderArchive();
  app.nativeArchivePages(...Array.from({length:8}, (_,i) => body(id(7-i))));
  await app.nativeArchiveRefresh(true);
  assert.equal(app.archive().items.length,72);
  assert.ok(app.archive().items.some((item: {action: string}) => item.action === id(0)));
  assert.equal(app.archive().truncated,false);
  app.done();
});

test("an own receipt survives a full incoming queue and a late first revision read", async () => {
  const app = pendingManagerApp({});
  await app.hydrate();
  app.nativeConversation(7, "9", context);
  const original = { ...row, action: "ee".repeat(32) };
  app.nativeHistory({backend:"text-v2",scope:"own-saved-originals",next:"1",end_exclusive:"1",items:[original]});
  const first = deferred<unknown>();
  const selection = {backend:"text-v2",scope:"own-message-revision",action:original.action,scanning:false,
    item:{revision:original.action,text:"original",status:"submitted"}};
  const holder = "ab".repeat(32);
  app.nativeOwnHistory(first.promise, {...selection,item:{...selection.item,holders:[holder]}});
  const loading = app.nativeRefresh();
  await settle();
  const busy = deferred<unknown>();
  app.nativeHistory(busy.promise);
  const notice = { server:7, channel:"9", context };
  const incoming = Array.from({length:64}, (_, n) =>
    app.receiveNotice({...notice,action:n.toString(16).padStart(64,"0")}));
  await settle();
  await app.receiveNotice({...notice, action:original.action});
  await settle();
  app.syncRetry();
  assert.equal(app.nativeOwn().calls.length, 1, "the receipt waits for the history owner");
  first.resolve(selection);
  await loading;
  assert.equal(app.nativeOwn().messages[original.action], undefined, "the superseded reply stays retired");
  app.syncRetry();
  await settle();
  assert.deepEqual(app.nativeOwn().messages[original.action]?.item.holders,[holder]);
  busy.resolve(null);
  await Promise.all(incoming);
  app.done();
});

test("receipt debt coalesces, leaves Busy to viewport backoff and retires on a view change", async () => {
  const app = pendingManagerApp({});
  try {
    await app.hydrate();
    app.nativeConversation(7, "9", context);
    app.nativeHistory({ backend: "text-v2", scope: "own-saved-originals", next: "1", end_exclusive: "1", items: [row] });
    await app.nativeRefresh();
    const notice = { server: 7, channel: "9", context, action: row.action };
    await app.receiveNotice(notice);
    await app.receiveNotice(notice);
    app.nativeOwnHistory(new Error("Chat history is busy. Try again."));
    app.syncRetry(); await settle();
    app.syncRetry(); await settle();
    assert.equal(app.nativeOwn().calls.length, 2, "only one receipt attempt after the initial read");
    const hidden = { scanning: false, item: null, refreshPending: true };
    assert.deepEqual(app.nativeOwn().messages[row.action], hidden, "a deleted message stays hidden");

    const late = deferred<unknown>();
    app.nativeOwnHistory(late.promise);
    await app.receiveNotice(notice);
    app.syncRetry(); await settle();
    await app.receiveNotice(notice);
    app.nativeConversation(8, "9", "af".repeat(32));
    late.resolve({ backend: "text-v2", scope: "own-message-revision", action: row.action, scanning: false,
      item: { revision: row.action, text: "old view", status: "submitted" } });
    await settle();
    app.syncRetry(); await settle();
    assert.equal(app.nativeOwn().calls.length, 3, "a queued notice cannot select against the new view");
    // This fixture's navigation does not clear the selections, as App's does.
    assert.deepEqual(app.nativeOwn().messages, { [row.action]: hidden }, "the old view's late text is not shown");
  } finally { app.done(); }
});

test("an invalidation that cannot enter the full live queue schedules a fresh guarded page", async () => {
  const app = pendingManagerApp({});
  await app.hydrate();
  app.nativeConversation(7, "9", context);
  const notice = { server: 7, channel: "9", context };
  const action = "ff".repeat(32);
  const item = { action, text: "The selected saved body", certainty: "provisional" };
  const index = { backend: "text-v2", scope: "received-archive-index", available: true, ids: [action], more: false };
  const delayed = deferred<unknown>();
  app.nativeArchivePages(index, delayed.promise);
  const archive = app.nativeArchiveRefresh();
  await settle();

  const busy = deferred<unknown>();
  app.nativeHistory(busy.promise);
  const live = Array.from({ length: 64 }, (_, index) =>
    app.receiveNotice({ ...notice, action: index.toString(16).padStart(2, "0").repeat(32) }),
  );
  await settle();
  await app.receiveNotice({ ...notice, action });
  assert.equal(app.archive(), null);
  await app.loadRequestedNativeArchive();
  assert.equal(app.nativeArchiveCalls().length, 2);

  app.nativeArchivePages(index, { backend: "text-v2", scope: "received-archive", item });
  delayed.resolve({ backend: "text-v2", scope: "received-archive", item: { ...item, text: "Older body" } });
  busy.resolve({ backend: "text-v2", scope: "received-live", item: null });
  await archive;
  await Promise.all(live);
  await app.loadRequestedNativeArchive();
  assert.deepEqual(app.archive().items, [item]);
  app.done();
});

test("Send seals the draft during a stalled history read and the scheduler dispatches its exact token after the read",async()=>{
 const app=pendingManagerApp({});await app.hydrate();app.nativeConversation(7,"9",context);app.type("New message");const gate=deferred<unknown>();
 app.nativeHistory(gate.promise);const read=app.nativeRefresh();await settle();app.syncRetry();
 assert.equal(app.state().nativeHistoryLoading,true);assert.deepEqual(app.retryTimers(),[]);app.fireRetry();await settle();
 assert.equal(await app.send(),"uncertain");await app.nativeRetry();assert.equal(app.state().submissions.length,0);
 assert.equal(app.state().draft,"");
 const [queued] = Object.values(app.state().nativeTextIntents) as {token:string;text:string}[];
 assert.equal(queued.text,"New message");
 app.type("Next draft");
 gate.resolve({backend:"text-v2",scope:"own-saved-originals",next:"0",end_exclusive:"0",items:[]});await read;
 app.answer(async args=>saved(args));app.syncRetry();await settle();await settle();
 assert.equal(app.state().submissions.length,1);assert.equal(app.state().submissions[0].args.retryToken,queued.token);
 assert.equal(app.state().draft,"Next draft");app.done();
});
test("identical queued replies stay distinct, keep press order and leave an identical unsent draft alone",async()=>{
  const app=pendingManagerApp({}); await app.hydrate(); app.nativeConversation(7,"9",context);
  const gate=deferred<unknown>();
  app.nativeHistory(gate.promise);
  const read=app.nativeRefresh(); await settle();
  for (let press=0; press<2; press++) {
    app.type("yes"); app.reply(row.action);
    assert.equal(await app.send(),"uncertain");
  }
  const tokens=Object.keys(app.state().nativeTextIntents);
  assert.equal(tokens.length,2);
  assert.equal(app.state().sealed.drafts["7:9"],"");
  gate.resolve({backend:"text-v2",scope:"own-saved-originals",next:"0",end_exclusive:"0",items:[]});
  await read;
  app.type("after"); assert.equal(await app.send(),"uncertain");
  assert.equal(app.state().submissions.length,0);
  app.type("yes"); app.reply(row.action);
  app.answer(async args=>saved(args)); await app.nativeRetry();
  const sent=app.state().submissions.map((entry:{args:Record<string,unknown>})=>entry.args);
  assert.deepEqual(sent.map((args:Record<string,unknown>)=>args.text),["yes","yes","after"]);
  assert.deepEqual(sent.slice(0,2).map((args:Record<string,unknown>)=>args.retryToken),tokens);
  assert.equal(app.state().draft,"yes");
  app.done();
});
test("a restarted queued Create never consumes a subsequently saved identical draft",async()=>{
  const app=pendingManagerApp(retained);
  await app.hydrate(); app.nativeConversation(7,"9",context);
  app.answer(async args=>saved(args)); await app.nativeRetry();
  assert.equal(app.state().draft,"original");
  assert.equal(app.state().submissions.length,1);
  app.done();
});

test("empty Native restore requires an explicit choice before resuming a saved Found",async()=>{
 const founder="05".repeat(32);const app=pendingManagerApp({version:4,nativeTextIntents:{[founder]:{kind:"found",token:founder,displayName:"Catte",serverName:"Group",advertise:"",relay:"",rendezvous:"",isDm:false}}});
 app.answer(async()=>({backend:"text-v2",server:7,context:founder,channel:"9",is_dm:false}));
 assert.equal(app.restoreNative({backend:"text-v2",servers:[]}),true);for(let i=0;i<8;i++)await settle();
 assert.equal(app.state().submissions.length,0);
 await app.nativeRetry();
 assert.equal(app.state().submissions.length,0);
 app.answer(async () => { throw new Error("Reopen the vault to finish setup."); });
 await app.nativeRetry(false,founder);
 assert.match(app.state().error, /Reopen the vault/);
 assert.ok(app.state().nativeTextIntents[founder]);
 app.answer(async()=>({backend:"text-v2",server:7,context:founder,channel:"9",is_dm:false}));
 await app.nativeRetry(false,founder);
 assert.equal(app.state().error, "");
 assert.deepEqual(app.state().submissions.map((entry: {args:{requestId:string}}) => entry.args.requestId), [founder, founder]);
 assert.equal(app.state().startTab,"found");assert.equal(app.state().activeServerId,7);assert.equal(app.state().submissions.length,2);
 assert.equal(app.state().submissions[0].command,"found_server");assert.equal(app.state().contextCalls,0);
 assert.equal(app.state().nativeHistoryLoaded,true);assert.equal(app.state().nativeHistoryCalls.length,1);app.done();
});

/** The Resume creating block of App.svelte itself, compiled and mounted alone.
 * Returns what it shows for these unfinished requests. */
async function resumeCreatingBlock(props: { servers: unknown[]; nativeTextIntents: Record<string, unknown> }) {
  const app = readFileSync(new URL("./App.svelte", import.meta.url), "utf8");
  const from = app.indexOf("{#if v2 && !servers.length}"), to = app.indexOf("{#if !v2}", from);
  assert.ok(from >= 0 && to > from, "find the Resume creating block");
  const { js } = compile(`<script>
    let { v2, servers, nativeTextIntents, busy, nativeRetryGeneration, sending, retryNativeTextRequests } = $props();
  </script>${app.slice(from, to)}`, { name: "ResumeCreating", filename: "ResumeCreating.svelte", generate: "client", runes: true });
  // The output is a module. Hand it the same client runtime that mount uses.
  const code = js.code.replace(/^import .*$/gm, "").replace("export default function", "function");
  const block = new Function("$", `${code}\nreturn ResumeCreating;`)(await import("svelte/internal/client"));
  const { mount, unmount, flushSync } = await import("svelte");
  const target = document.createElement("div");
  const mounted = mount(block, { target, props: { v2: true, busy: false, nativeRetryGeneration: null, sending: false,
    retryNativeTextRequests() {}, ...props } });
  flushSync();
  const shown = { buttons: [...target.querySelectorAll("button")].map(button => button.textContent?.trim()),
    advice: target.querySelector("small")?.textContent ?? null };
  await unmount(mounted);
  return shown;
}

test("a creation refused behind the lock still asks to keep the app open after unlocking", async () => {
  const app = pendingManagerApp({});
  await app.hydrate();
  app.nativeEmptyVault();
  const nothing = { buttons: [], advice: null };
  assert.deepEqual(await resumeCreatingBlock({ servers: [], nativeTextIntents: app.state().nativeTextIntents }), nothing,
    "an empty vault has nothing to warn about");

  const reply = deferred<unknown>();
  app.answer(() => reply.promise);
  const create = app.nativeFound();
  await settle();
  assert.equal(app.state().submissions[0].command, "found_server");
  app.lock();
  reply.reject("Chat setup was interrupted. Retry with the same request. Keep Mewtual open until setup finishes. Closing it first can leave this vault unable to open.");
  await create;
  await app.unlock();
  app.nativeEmptyVault();

  // The refusal arrived behind the lock, so its advice was never on screen.
  assert.equal(app.state().error, "");
  const { nativeTextIntents } = app.state();
  const shown = { buttons: ["Resume creating Group"],
    advice: "Keep Mewtual open until this group appears, unless an error asks you to close it. Closing it first can leave this vault unable to open." };
  assert.deepEqual(await resumeCreatingBlock({ servers: [], nativeTextIntents }), shown);
  // Neither another waiting request nor a group that already opened gets it.
  assert.deepEqual(await resumeCreatingBlock({ servers: [], nativeTextIntents: retained.nativeTextIntents }), nothing);
  assert.deepEqual(await resumeCreatingBlock({ servers: [{ id: 7 }], nativeTextIntents }), nothing);
  app.done();
});

test("external history and a new selection wait for a send or retry's actual native invocation to retire",async()=>{
 for(const retry of [false,true]){
  const app=pendingManagerApp(retry?retained:{});await app.hydrate();app.nativeConversation(7,"9",context);app.type("original");
  const reply=deferred<unknown>();app.answer(async()=>reply.promise);const write=retry?app.nativeRetry():app.send();await settle();
  await app.nativeRefresh(true);assert.equal(app.state().nativeHistoryCalls.length,0);
  const replacement="06".repeat(32);app.nativeConversation(8,"10",replacement);await app.nativeRefresh();
  assert.equal(app.state().nativeHistoryCalls.length,0);
  reply.resolve(saved(app.state().submissions[0].args));await write;
  assert.equal(app.state().nativeHistoryCalls.length,1);assert.equal(app.state().nativeHistoryCalls[0].server,8);
  assert.equal(app.state().nativeHistoryCalls[0].expectedContext,replacement);app.done();
 }
});

test("a mounted V2 group refuses another creation before retaining a retry", async () => {
  const app = pendingManagerApp({});
  await app.hydrate();
  app.nativeConversation(7,"9",context);
  await app.nativeFound();
  assert.equal(app.state().submissions.length, 0);
  assert.deepEqual(app.state().nativeTextIntents, {});
  app.done();
});

test("a delayed old Found cannot release its replacement generation's busy owner",async()=>{
 // Creation now requires the empty vault screen, including after reauthentication.
 const app=pendingManagerApp({});await app.hydrate();app.nativeEmptyVault();
 const oldReply=deferred<unknown>(),newReply=deferred<unknown>();let calls=0;
 app.answer(async()=>++calls===1?oldReply.promise:newReply.promise);
 const old=app.nativeFound();await settle();assert.equal(app.state().submissions.length,1);assert.equal(app.state().busy,true);
 app.retireFoundUiForReauth();assert.equal(app.state().busy,false,"production native lock redaction releases the old UI immediately");
 const current=app.nativeFound();await settle();assert.equal(app.state().submissions.length,2);assert.equal(app.state().busy,true);
 const response=(index:number)=>({backend:"text-v2",server:8,context:app.state().submissions[index].args.requestId,channel:"9",is_dm:false});
 oldReply.resolve(response(0));await old;assert.equal(app.state().busy,true,"old finally must preserve the live replacement owner");
 newReply.resolve(response(1));await current;assert.equal(app.state().busy,false);app.done();
});


test("actual App retains ordinary history while a stale reviewed cursor restarts", async () => {
  const app = pendingManagerApp({});
  await app.hydrate();
  app.nativeConversation(7, "9", context);
  const ordinary = { action: row.action, text: "Ordinary history", certainty: "proven" };
  const approved = { action: "12".repeat(32), text: "Approved after removal", certainty: "proven", replyAllowed: false };
  const cursor = "17".repeat(219);
  const index = { backend: "text-v2", scope: "reviewed-archive-index" };
  const body = { backend: "text-v2", scope: "received-archive" };
  app.nativeArchivePages(
    { backend: "text-v2", scope: "received-archive-index", available: true, ids: [ordinary.action], more: false },
    { ...body, item: ordinary },
  );
  app.nativeReviewedPages({ ...index, status: "current", ids: [], next: cursor });
  await app.nativeArchiveRefresh();
  assert.deepEqual(app.archive().items, [ordinary]);
  assert.deepEqual(app.archive().reviewed, []);
  assert.equal(app.archive().reviewedAfter, cursor);

  app.nativeReviewedPages(
    { ...index, status: "stale", ids: [], next: null },
    { ...index, status: "current", ids: [approved.action], next: null },
  );
  app.nativeArchivePages({ ...body, item: approved });
  await app.nativeArchiveRefresh(true);
  assert.deepEqual(app.nativeReviewedCalls().map((args: Record<string, unknown>) => args.reviewedAfter), [null, cursor, null]);
  assert.equal(app.nativeArchiveCalls().length, 3, "ordinary pagination did not restart");
  assert.deepEqual(app.archive().items, [ordinary]);
  assert.deepEqual(app.archive().reviewed, [approved]);
  assert.equal(app.archive().reviewedAfter, undefined);
  app.done();
});

test("actual App review uses the exact native fields and serializes review across navigation", async () => {
  const app = pendingManagerApp({});
  await app.hydrate();
  app.nativeConversation(7, "9", context);
  const original = { server: 7, channel: "9", context };
  const held = { caseId: "21".repeat(32), action: row.action, originalDigest: "22".repeat(32),
    removalHeader: "23".repeat(32), removalEpoch: "4", decision: { status: "undecided" } };
  const reply = deferred<unknown>();
  app.answer(() => reply.promise);
  const write = deferred();
  app.holdSave(write.promise);
  const first = app.nativeDecide(original, held, "reject");
  await settle();
  assert.equal(app.state().submissions.length, 0);
  write.resolve();
  await settle();
  const call = app.state().submissions[0];
  assert.equal(call.command, "decide_native_chat_held_post");
  const [intent] = Object.values(call.sealed.nativeTextIntents) as { token: string }[];
  assert.deepEqual(call.args, {
    server: 7, channel: "9", expectedContext: context, caseId: held.caseId, action: held.action,
    originalDigest: held.originalDigest, removalHeader: held.removalHeader, removalEpoch: "4",
    previousDecision: null, choice: "reject", intent: intent.token.slice(32),
  });
  const second = { server: 8, channel: "10", context: "31".repeat(32) };
  app.nativeConversation(second.server, second.channel, second.context);
  assert.equal(await app.nativeDecide(second, held, "approve"), null);
  assert.equal(app.state().submissions.length, 1);
  reply.resolve({ status: "superseded", intent: call.args.intent, caseId: held.caseId, choice: "reject" });
  assert.equal(await first, "superseded");
  assert.deepEqual(app.state().sealed.nativeTextIntents, {});
  app.answer(async args => ({ status: "saved", intent: args.intent, caseId: args.caseId, choice: args.choice,
    decisionBodyId: "24".repeat(32), streamEntryId: "25".repeat(32) }));
  assert.equal(await app.nativeDecide(second, held, "approve"), "saved");
  assert.equal(app.state().submissions.length, 2);
  assert.notEqual(app.state().submissions[1].args.intent, call.args.intent);
  app.done();
});


test("an old-generation founder reply cannot release a new generation's exact decision retry", async () => {
  const app = pendingManagerApp({});
  await app.hydrate();
  app.nativeConversation(7, "9", context);
  const scope = { server: 7, channel: "9", context };
  const held = { caseId: "21".repeat(32), action: row.action, originalDigest: "22".repeat(32),
    removalHeader: "23".repeat(32), removalEpoch: "4", decision: { status: "undecided" } };
  const old = deferred<unknown>(), replacement = deferred<unknown>();
  let calls = 0;
  app.answer(() => (++calls === 1 ? old : replacement).promise);
  const first = app.nativeDecide(scope, held, "reject");
  await settle();
  const call = app.state().submissions[0];
  const [intent] = Object.values(call.sealed.nativeTextIntents);
  const receipt = { status: "saved", intent: call.args.intent, caseId: held.caseId, choice: "reject",
    decisionBodyId: "24".repeat(32), streamEntryId: "25".repeat(32) };
  app.lock();
  await app.unlock();
  app.nativeConversation(7, "9", context);
  const second = app.nativeRetryDecision(intent);
  await settle();
  assert.deepEqual(app.state().submissions[1].args, call.args);
  old.resolve(receipt);
  assert.equal(await first, null);
  assert.equal(await app.nativeRetryDecision(intent), null);
  assert.equal(app.state().submissions.length, 2);
  assert.deepEqual(Object.values(app.state().sealed.nativeTextIntents), [intent]);
  replacement.resolve(receipt);
  assert.equal(await second, "saved");
  assert.deepEqual(app.state().sealed.nativeTextIntents, {});
  app.done();
});

test("a send at a loaded tail reads only the appended original and its selected revision", async () => {
  const app = pendingManagerApp({});
  await app.hydrate();
  app.nativeConversation(7, "9", context);
  const page = (next: string, items: typeof row[]) => ({
    backend: "text-v2", scope: "own-saved-originals", next, end_exclusive: next, items,
  });
  const revision = (item: typeof row) => ({
    backend: "text-v2", scope: "own-message-revision", action: item.action, scanning: false,
    item: { revision: item.action, text: item.body.text, status: "submitted" },
  });
  const second = { ...row, ordinal: "1", action: "0a".repeat(32), body: { ...row.body, text: "second" } };
  app.nativeHistory(page("1", [row]));
  app.nativeOwnHistory(revision(row));
  await app.nativeRefresh();
  app.type("second");
  app.answer(async args => ({ ...saved(args), message_id: second.action, ordinal: "1" }));
  app.nativeHistory(page("2", [second]));
  app.nativeOwnHistory(revision(second));
  assert.equal(await app.send(), "sent");
  assert.deepEqual(app.state().nativeHistoryCalls.map((call: {start?: string; latest?: true}) => call.latest ? "latest" : call.start), ["latest", "1"]);
  assert.deepEqual(app.nativeOwn().calls.map((call: { ownAction: string }) => call.ownAction), [row.action, second.action]);
  assert.deepEqual(app.state().nativeOriginals.map((item: typeof row) => item.action), [row.action, second.action]);
  assert.equal(app.nativeOwn().messages[row.action].item.text, "original");
  assert.equal(app.nativeOwn().messages[second.action].item.text, "second");
  app.done();
});

test("editing the oldest loaded message and sending a batch keeps its selected revision and earlier rows", async () => {
  const app = pendingManagerApp({});
  await app.hydrate();
  app.nativeConversation(7, "9", context);
  const create = (ordinal: number, text: string) => ({ ...row, ordinal: String(ordinal),
    action: (ordinal + 1).toString(16).padStart(64, "0"), body: { ...row.body, text } });
  const originals = Array.from({ length: 8 }, (_, i) => create(i, `Message ${i}`));
  const [first] = originals;
  const revision = (create: typeof row, revision = create.action, text = create.body.text) => ({
    backend: "text-v2", scope: "own-message-revision", action: create.action,
    scanning: false, item: { revision, text, status: "submitted" },
  });
  const page = (end: string, items: unknown[]) => ({ backend: "text-v2", scope: "own-saved-originals", next: end, end_exclusive: end, items });
  app.nativeHistory(page("8", originals));
  app.nativeOwnHistory(revision(originals[7]), revision(first));
  await app.nativeRefresh();
  await app.nativeReadOwn(first.action);
  const edit = { ...create(8, "unused"), body: { kind: "edit", create: first.action, text: "Edited first" } };
  app.answer(async args => ({ ...saved(args), message_id: edit.action, ordinal: edit.ordinal }));
  app.nativeOwnHistory(revision(first, edit.action, edit.body.text));
  await app.nativeChange(first.action, first.action, edit.body.text);

  const sent = [create(9, "First send"), create(10, "Queued one"), create(11, "Queued two"), create(12, "Lost reply")];
  const inFlight = deferred<void>();
  app.answer(async args => {
    const exact = sent.find(message => message.body.text === args.text)!;
    if (exact === sent[0]) await inFlight.promise;
    if (exact === sent[3]) return { backend: "text-v2", retry_token: args.retryToken, disposition: "uncertain" };
    return { ...saved(args), message_id: exact.action, ordinal: exact.ordinal };
  });
  app.type(sent[0].body.text);
  const firstSend = app.manualSend();
  await settle();
  for (const message of sent.slice(1)) {
    app.type(message.body.text);
    assert.equal(await app.manualSend(), "uncertain");
  }
  app.nativeHistory(page("10", [edit, sent[0]]), page("13", sent.slice(1)));
  app.nativeOwnHistory(revision(sent[0]), revision(sent[2]));
  inFlight.resolve();
  assert.equal(await firstSend, "sent");
  await app.nativeRetry();
  assert.deepEqual(app.state().nativeHistoryCalls.map(({ latest, start, endExclusive, limit }: { latest?: boolean; start?: string; endExclusive?: string; limit: number }) =>
    [latest ? "latest" : start, endExclusive, limit]), [["latest", undefined, 8], ["8", null, 8], ["10", null, 8]]);
  assert.deepEqual(app.state().nativeOriginals.map(({ action }: typeof row) => action), [...originals, edit, ...sent].map(message => message.action));
  assert.equal(app.nativeOwn().messages[first.action].item.text, "Edited first");
  assert.equal(Object.values(app.state().nativeTextIntents).length, 1, "the native page discovers the existing row while the lost receipt still needs exact retry");
  app.answer(async args => ({ ...saved(args), message_id: "ba".repeat(32), ordinal: "13" }));
  app.nativeOwnHistory(revision(first, "ba".repeat(32), "Edited again"));
  await app.nativeChange(first.action, edit.action, "Edited again");
  assert.equal(app.state().submissions.at(-1).args.expectedRevision, edit.action);
  app.done();
});

test("a first send queued behind a history read extends that tail as soon as the reader retires", async () => {
  const app = pendingManagerApp({});
  await app.hydrate();
  app.nativeConversation(7, "9", context);
  const gate = deferred<unknown>();
  const second = { ...row, ordinal: "1", action: "0b".repeat(32) };
  app.nativeHistory(gate.promise, { backend: "text-v2", scope: "own-saved-originals", next: "2", end_exclusive: "2", items: [second] });
  const reading = app.nativeRefresh();
  app.type("original");
  assert.equal(await app.send(), "uncertain");
  const [token] = Object.keys(app.state().sealed.nativeTextIntents);
  app.answer(async args => ({ ...saved(args), message_id: second.action, ordinal: "1" }));
  gate.resolve({ backend: "text-v2", scope: "own-saved-originals", next: "1", end_exclusive: "1", items: [row] });
  await reading;
  const retirement = deferred();
  app.holdSave(retirement.promise);
  app.syncRetry();
  await settle(); await settle();
  // The first dispatch already has a sealed intent. Its IPC must reach native
  // while only the post-receipt retirement save is still blocked.
  assert.deepEqual(app.state().submissions.map((call: {args: {retryToken: string}}) => call.args.retryToken), [token]);
  retirement.resolve();
  await settle(); await settle();
  assert.deepEqual(app.state().nativeHistoryCalls.map((call: {start?: string; latest?: true}) => call.latest ? "latest" : call.start), ["latest", "1"]);
  assert.deepEqual(app.nativeOwn().calls.map((call: {ownAction: string}) => call.ownAction), [second.action]);
  assert.equal(app.state().nativeRetryGeneration, null);
  app.done();
});

test("a send sealed during a multi-request selection gets the next IPC turn before the unfinished reader resumes", async () => {
  const app = pendingManagerApp({});
  try {
    await app.hydrate();
    app.nativeConversation(7, "9", context);
    const rows = Array.from({ length: 19 }, (_, i) => ({
      ...row, ordinal: String(i), action: (i + 1).toString(16).padStart(64, "0"),
    }));
    const page = (next: number, items: typeof rows, end = 18) => ({
      backend: "text-v2", scope: "own-saved-originals", next: String(next), end_exclusive: String(end), items,
    });
    const selected = (i: number) => ({
      backend: "text-v2", scope: "own-message-revision", action: rows[i].action, scanning: false,
      item: { revision: rows[i].action, text: "original", status: "pending" },
    });
    app.nativeHistory(page(18, rows.slice(10, 18)), page(10, rows.slice(2, 10)), page(8, rows.slice(0, 8)));
    app.nativeOwnHistory(selected(17));
    await app.nativeRefresh();
    await app.nativeRefresh(false, true, true);
    await app.nativeRefresh(false, true, true);

    // Seventeen later ordinals take three native requests in the absence of
    // a writer. Hold the second response until the composer seals a new send.
    const scanning = { ...selected(0), scanning: true, item: null };
    const second = deferred<unknown>();
    app.nativeOwnHistory(scanning, second.promise, selected(18), selected(0));
    const reading = app.nativeReadOwn(rows[0].action);
    await settle();
    assert.deepEqual(app.nativeOwn().calls.map((c: { ownAction: string }) => c.ownAction),
      [rows[17].action, rows[0].action, rows[0].action]);
    app.type("original");
    assert.equal(await app.manualSend(), "uncertain");
    const [token] = Object.keys(app.state().sealed.nativeTextIntents);
    assert.ok(token);
    app.syncRetry();
    await settle();
    assert.equal(app.state().submissions.length, 0);
    assert.equal(app.nativeOwn().messages[rows[0].action], undefined, "a partial scan cannot publish a body");
    app.answer(async args => ({ ...saved(args), message_id: rows[18].action, ordinal: "18" }));
    app.nativeHistory(page(19, [rows[18]], 19));
    second.resolve(scanning);
    await reading;
    assert.deepEqual(app.nativeOwn().calls.map((c: { ownAction: string }) => c.ownAction),
      [rows[17].action, rows[0].action, rows[0].action], "do not start a third native scan with a sealed send waiting");
    assert.deepEqual(app.nativeOwn().messages[rows[0].action], { scanning: true, item: null });
    app.syncRetry(); // The mounted browser flow also covers the real reactive wake.
    await settle(); await settle();
    assert.deepEqual(app.state().submissions.map((call: { args: { retryToken: string } }) => call.args.retryToken), [token]);
    assert.equal(app.nativeOwn().messages[rows[18].action].item.revision, rows[18].action);
    assert.equal(app.state().nativeOriginals.length, 19);
    assert.equal(app.nativeOwn().messages[rows[0].action].item, null, "the intervening save grants no selected body");
    await app.nativeReadOwn(rows[0].action);
    assert.equal(app.nativeOwn().messages[rows[0].action].item.revision, rows[0].action);
    assert.deepEqual(app.nativeOwn().calls.map((c: { ownAction: string }) => c.ownAction),
      [rows[17].action, rows[0].action, rows[0].action, rows[18].action, rows[0].action]);
  } finally { app.done(); }
});

test("a failed first attempt returns to backoff without waking another unresolved send early", async () => {
  const app = pendingManagerApp({});
  await app.hydrate();
  app.nativeConversation(7, "9", context);
  const gate = deferred<unknown>();
  app.nativeHistory(gate.promise);
  const read = app.nativeRefresh();
  for (const text of ["first", "second"]) { app.type(text); await app.send(); }
  app.answer(async args => ({ backend: "text-v2", retry_token: args.retryToken, disposition: "uncertain" }));
  gate.resolve({ backend: "text-v2", scope: "own-saved-originals", next: "0", end_exclusive: "0", items: [] });
  await read;
  app.syncRetry(); await settle(); await settle();
  app.syncRetry(); await settle();
  assert.deepEqual(app.state().submissions.map((call: {args: {text: string}}) => call.args.text), ["first"]);
  assert.deepEqual(app.retryTimers(), [5000]);
  app.answer(async args => saved(args)); app.fireRetry(); await settle(); await settle(); await settle();
  assert.deepEqual(app.state().submissions.map((call: {args: {text: string}}) => call.args.text), ["first", "first", "second"]);
  assert.equal(app.state().submissions[0].args.retryToken, app.state().submissions[1].args.retryToken);
  app.done();
});

test("appending the tenth message leaves a visible recheck for an older pending tick", async () => {
  const app = pendingManagerApp({});
  await app.hydrate(); app.nativeConversation(7, "9", context);
  const makeRow = (n: number) => ({...row, action: (n + 1).toString(16).padStart(64, "0"), ordinal:String(n)});
  const rows = Array.from({length:10}, (_, i) => makeRow(i));
  const page = (next: number, end: number, items: typeof rows) => ({
    backend:"text-v2",scope:"own-saved-originals",next:String(next),end_exclusive:String(end),items,
  });
  const selection = (i: number) => ({ backend:"text-v2",scope:"own-message-revision",action:rows[i].action,scanning:false,
    item:{revision:rows[i].action,text:"verified text",status:i === 0 ? "pending" : "submitted"} });
  app.nativeHistory(page(8,8,rows.slice(0,8)));
  app.nativeOwnHistory(selection(7));
  await app.nativeRefresh();
  assert.equal(app.nativeOwn().calls.length,1,"opening eagerly selects only the newest Create");
  for (let i = 6; i >= 0; i--) {
    app.nativeOwnHistory(selection(i));
    await app.nativeReadOwn(rows[i].action);
  }
  for (const i of [8,9]) {
    app.type("original");
    app.answer(async args => ({...saved(args),message_id:rows[i].action,ordinal:String(i)}));
    app.nativeHistory(page(i+1,i+1,[rows[i]])); app.nativeOwnHistory(selection(i));
    assert.equal(await app.send(),"sent");
  }
  const own = app.nativeOwn();
  assert.equal(own.calls.length,10);
  assert.equal(own.messages[rows[0].action].refreshPending,true);
  assert.equal(own.messages[rows[0].action].item.text,"verified text");
  assert.equal(own.messages[rows[1].action].refreshPending,undefined);
  app.nativeOwnHistory(new Error("Chat history is busy. Try again."));
  await app.nativeReadOwn(rows[0].action);
  assert.deepEqual(app.nativeOwn().messages[rows[0].action],own.messages[rows[0].action]);
  const receipt = deferred<unknown>();
  app.nativeOwnHistory(receipt.promise);
  const received = app.receiveNotice({server:7,channel:"9",context,action:rows[0].action});
  app.syncRetry();
  await settle();
  const callsAtReceipt = app.nativeOwn().calls.length;
  await app.nativeReadOwn(rows[0].action);
  assert.equal(app.nativeOwn().calls.length, callsAtReceipt, "a viewport recheck leaves an active receipt read in charge");
  receipt.resolve({...selection(0),item:{...selection(0).item,status:"submitted"}});
  await received; await settle();
  assert.equal(app.nativeOwn().messages[rows[0].action].item.status,"submitted");
  assert.equal(app.nativeOwn().messages[rows[0].action].refreshPending,undefined);
  app.done();
});

test("V2 oversized sends keep the draft and do not enter the journal, including Post now", async () => {
  const app = pendingManagerApp({});
  await app.hydrate(); app.nativeConversation(7, "9", context);
  app.type("🐈".repeat(2049));
  assert.equal(await app.manualSend(), "refused");
  assert.equal(await app.send(), "refused");
  assert.match(app.state().error, /8,192 UTF-8 bytes/);
  assert.equal(app.state().draft, "🐈".repeat(2049));
  assert.deepEqual(Object.keys(app.state().nativeTextIntents), []);
  assert.equal(app.state().submissions.length, 0);
  app.answer(async args => saved(args));
  app.type("🐈".repeat(2048));
  assert.equal(await app.manualSend(), "sent");
  assert.equal(app.state().submissions.length, 1);
  app.done();
});

test("a second manual Enter seals during native signing without taking the writer or swallowing the next draft", async () => {
  const app = pendingManagerApp({});
  await app.hydrate(); app.nativeConversation(7,"9",context);
  const firstSeal = deferred(), nativeReply = deferred<unknown>(), secondSeal = deferred();
  app.holdSave(firstSeal.promise);
  app.answer(async () => nativeReply.promise);
  app.type("repeat"); const first = app.manualSend();
  await settle();
  assert.equal(await app.manualSend(), "refused", "one press owns its original draft until sealed");
  firstSeal.resolve(); await settle();
  const original = app.state().submissions[0].args;
  assert.equal(app.nativeManualBusy(),false);
  app.type("repeat"); app.holdSave(secondSeal.promise);
  const second = app.manualSend();
  await settle();
  assert.equal(await app.manualSend(), "refused");
  app.type("still typing");
  nativeReply.resolve(saved(original)); await settle();
  app.syncRetry();
  assert.equal(app.state().submissions.length,1);
  secondSeal.resolve(); assert.equal(await second,"uncertain");
  await first; app.answer(async args => saved(args)); app.syncRetry();
  await settle(); await settle();
  const calls = app.state().submissions;
  assert.deepEqual(calls.map((call:{args:{text:string}}) => call.args.text), ["repeat","repeat"]);
  assert.notEqual(calls[0].args.retryToken,calls[1].args.retryToken);
  assert.equal(app.state().draft,"still typing");
  assert.deepEqual(app.state().nativeTextIntents,{});
  app.done();
});

test("a full journal reserves the prior writer's slot while its cleanup can still fail", async () => {
  const held = Object.fromEntries(Array.from({length:15},(_,i) => {
    const token=(i+1).toString(16).padStart(64,"0");
    return [token,{kind:"create",token,server:8,channel:"9",expectedContext:"ff".repeat(32),text:"older"}];
  }));
  const app=pendingManagerApp({version:4,nativeTextIntents:held});
  await app.hydrate(); app.nativeConversation(7,"9",context);
  const nativeReply=deferred<unknown>(), cleanup=deferred();
  const confirmations: (string | null)[] = [];
  app.mountNativeChat({startEcho() {}, finishEcho(_token: string, action: string | null) { confirmations.push(action); },
    reconcileEchoWindow() {}, dismissEchoAction() {}});
  app.answer(async () => nativeReply.promise);
  app.type("the sixteenth"); const outgoing=app.manualSend(); await settle();
  const first=app.state().submissions[0].args;
  app.holdSave(cleanup.promise); nativeReply.resolve(saved(first)); await settle();
  assert.equal(Object.keys(app.state().nativeTextIntents).length,15);
  assert.deepEqual(confirmations, [saved(first).message_id], "the checked receipt confirms the echo before cleanup returns");
  app.type("another"); assert.equal(await app.manualSend(),"refused");
  assert.equal(app.state().draft,"another");

  // The audit panel can submit a different operation against the same journal.
  const heldPost = { caseId: "21".repeat(32), action: row.action, originalDigest: "22".repeat(32),
    removalHeader: "23".repeat(32), removalEpoch: "4", decision: { status: "undecided" } };
  const decision = app.nativeDecide({server:7,channel:"9",context},heldPost,"reject");
  const rejected = assert.rejects(decision, /16 chat changes/);
  await settle();
  assert.equal(Object.keys(app.state().nativeTextIntents).length,15, "the review cannot claim a retiring send's slot");
  cleanup.reject(new Error("disk busy")); await outgoing; await rejected;
  assert.equal(Object.keys(app.state().nativeTextIntents).length,16);
  assert.ok(app.state().nativeTextIntents[first.retryToken]); app.done();
});

test("fresh echoes start on the press, clear on a failed seal or ambiguous send, and never reappear on automatic retry", async () => {
  const app=pendingManagerApp({});
  await app.hydrate(); app.nativeConversation(7,"9",context);
  const starts: string[]=[], finishes: [string,string|null][]=[];
  app.mountNativeChat({startEcho(token:string) {starts.push(token);}, finishEcho(token:string,action:string|null){finishes.push([token,action]);},reconcileEchoWindow(){},dismissEchoAction(){}});
  const seal=deferred(); app.holdSave(seal.promise); app.type("with a draft");
  const first=app.manualSend();
  assert.equal(starts.length,1,"feedback in the same turn as Enter");
  assert.equal(app.state().submissions.length,0);
  seal.reject(new Error("drive busy")); assert.equal(await first,"uncertain");
  assert.deepEqual(finishes,[[starts[0],null]]); assert.equal(app.state().draft,"with a draft");
  app.answer(async args=>({backend:"text-v2",disposition:"uncertain",retry_token:args.retryToken}));
  assert.equal(await app.manualSend(),"uncertain");
  assert.deepEqual(starts,[starts[0],starts[0]],"the failed seal retained its original token");
  assert.deepEqual(finishes[1],[starts[0],null]);
  assert.equal(app.state().draft,"");
  app.answer(async args=>saved(args)); await app.nativeRetry();
  assert.equal(starts.length,2,"recovery cannot create a fresh visual press");
  assert.equal(app.state().submissions[1].args.retryToken,starts[0]); app.done();
});

test("a transient selection failure keeps a saved echo for its viewport retry", async () => {
  const app=pendingManagerApp({});
  await app.hydrate(); app.nativeConversation(7,"9",context);
  let bound: string|null=null, dismissed=false;
  app.mountNativeChat({startEcho(){},finishEcho(_token:string,action:string|null){bound=action;},
    reconcileEchoWindow(rows: typeof row[]){if(bound && !rows.some(item=>item.action === bound)) dismissed=true;},
    dismissEchoAction(){dismissed=true;}});
  const page={backend:"text-v2",scope:"own-saved-originals",next:"1",end_exclusive:"1",items:[row]};
  app.nativeHistory(page); app.nativeOwnHistory(new Error("Chat history is busy. Try again."));
  app.type("original"); app.answer(async args=>saved(args)); assert.equal(await app.manualSend(),"sent");
  assert.equal(bound,row.action); assert.equal(dismissed,false);
  app.nativeOwnHistory({backend:"text-v2",scope:"own-message-revision",action:row.action,scanning:false,
    item:{revision:row.action,status:"submitted",text:"original"}});
  await app.nativeReadOwn(row.action); assert.equal(app.nativeOwn().messages[row.action].item.text,"original"); app.done();
});
