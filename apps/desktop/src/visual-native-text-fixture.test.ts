import assert from "node:assert/strict";
import test from "node:test";
import { createVisualNativeTextFixture } from "./visual-native-text-fixture.ts";
import { decodeRestoredChatSession } from "./native-text-session.ts";
import { decodeNativeOriginalPage, readNativeHeldPosts, readNativeReceivedArchive } from "./native-text-history.ts";

test("File Properties needs the original manifest and listing even after another upload begins", () => {
  const fixture = createVisualNativeTextFixture();
  const scope = {server: 1, expectedContext: "a1".repeat(32)};
  const call = (cmd: string, args: Record<string, unknown> = {}) => {
    const reply = fixture(cmd, {...scope,...args});
    assert.ok(reply.handled);
    return reply.value;
  };
  const begin = () => (call("begin_file_upload", {size:1,mime:"text/plain"}) as {token:string}).token;
  const publish = (token:string) => {
    call("push_file_chunk", {token,offset:0,data:btoa("x")});
    return call("finish_file_upload", {token,name:"notes",path:"/"});
  };
  const a = begin(), b = begin();
  assert.notEqual(publish(b), publish(a));
  const list = () => (call("get_native_workspace_files") as {files:{cid:string;manifest_version:number[];listing_id:number[];expires:number|null}[]}).files;
  const [first, second] = list();
  const target = {cid:first.cid,path:"/",manifestVersion:first.manifest_version,listingId:first.listing_id};
  assert.throws(()=>call("set_file_expiry",{...target,listingId:second.listing_id,expires:1234}));
  assert.throws(()=>call("delete_file",{...target,manifestVersion:second.manifest_version}));
  call("set_file_expiry",{...target,expires:1234});
  assert.equal(list()[0].expires,1234);
  call("delete_file",target);
  assert.deepEqual(list().map(row=>row.cid),[second.cid]);
});

test("Event create retries use their original row and cannot resurrect a deleted event", () => {
  const invoke = createVisualNativeTextFixture();
  const scope = {server:1,expectedContext:"a1".repeat(32)};
  const draft = {...scope,title:"Picnic",body:"Bring tea",startTs:1000,endTs:0,image:"",token:"ad".repeat(16)};
  const list = () => invoke("get_native_workspace_events",scope).value as {id:string;version:string;mine:boolean}[];
  invoke("create_native_workspace_event",draft);
  invoke("create_native_workspace_event",draft);
  assert.equal(list().length,1);
  assert.equal(list()[0].mine,true);
  assert.throws(()=>invoke("create_native_workspace_event",{...draft,title:"Other"}));
  assert.throws(()=>invoke("get_native_workspace_events",{...scope,expectedContext:"ff".repeat(32)}));
  const rendered = list()[0];
  invoke("delete_native_workspace_event",{...scope,id:rendered.id,version:"ff".repeat(32)});
  assert.equal(list().length,1);
  invoke("delete_native_workspace_event",{...scope,id:rendered.id,version:rendered.version});
  invoke("create_native_workspace_event",draft);
  assert.deepEqual(list(),[]);
});

test("V2 announcement reactions use the shown post object and repeat the original click", () => {
  const invoke = createVisualNativeTextFixture();
  const scope = {server:1,expectedContext:"a1".repeat(32)};
  const apply = (token:string, edit:object) => invoke("apply_native_workspace_announcement", {...scope,token,edit});
  const read = () => (invoke("get_native_workspace_announcements", scope).value as
    {rows:{id:string;target:string;reactions:{emoji:string;by:string[]}[]}[]}).rows[0];
  apply("aa".repeat(16), {kind:"post",text:"Meet at noon"});
  const {id, target} = read();
  assert.match(target,/^[a-f0-9]{64}$/);
  const reaction = {kind:"reaction",id,expectedTarget:target,emoji:"tea",on:true};
  apply("bb".repeat(16), {...reaction,expectedTarget:"ff".repeat(32)});
  assert.deepEqual(read().reactions, []);
  apply("cc".repeat(16),reaction);
  apply("cc".repeat(16),reaction);
  assert.deepEqual(read().reactions,[{emoji:"tea",by:["c1".repeat(32)]}]);
  apply("dd".repeat(16),{...reaction,on:false});
  assert.deepEqual(read().reactions,[]);
});

test("the joined noticeboard binds published posts and keeps a stale save private", () => {
  const invoke=createVisualNativeTextFixture(false,true);
  const scope={server:1,expectedContext:"a1".repeat(32)};
  const read=()=>invoke("get_native_workspace_announcements",scope).value as {
    postingGrant:string,rows:{id:string,target:string,text:string,privateDraft:boolean,reactions:unknown[]}[]};
  const apply=(token:string,edit:object)=>invoke("apply_native_workspace_announcement",{...scope,token,edit});
  const grant=read().postingGrant;
  assert.match(grant,/^[0-9a-f]{64}$/);
  apply("10".repeat(16),{kind:"post",text:"Member notice",postingGrant:grant});
  const posted=read().rows[0];
  assert.equal(posted.privateDraft,false);
  const stale={kind:"edit",id:posted.id,expectedTarget:"ff".repeat(32),text:"Detached edit"};
  apply("11".repeat(16),stale);
  apply("11".repeat(16),stale);
  const [draft,original]=read().rows;
  assert.equal(draft.privateDraft,true);
  assert.equal(draft.text,"Detached edit");
  assert.equal(original.text,"Member notice");
  apply("12".repeat(16),{kind:"reaction",id:draft.id,expectedTarget:draft.target,emoji:"tea",on:true});
  assert.deepEqual(read().rows[0].reactions,[]);
});

test("Wiki reads, edits and duplicate saves select the exact native fixture row", () => {
  const invoke = createVisualNativeTextFixture();
  const scope = { server: 1, expectedContext: "a1".repeat(32), page: "Home" };
  const save = { ...scope, target:null, token: "ab".repeat(16), body: "Saved once" };
  const original = invoke("save_native_workspace_wiki",save);
  assert.deepEqual(invoke("save_native_workspace_wiki",save),original);
  assert.deepEqual(original.value,{proposed:false,target:"1".padStart(64,"0")});
  const read = invoke("get_native_workspace_wiki", scope);
  assert.ok(read.handled);
  const value = read.value as { pages: Record<string, string>; history: unknown[] };
  assert.equal(value.pages.Home, save.body);
  assert.equal(value.history.length, 1);
  const target=(read.value as {targets:Record<string,string>}).targets.Home;
  const rename={server:scope.server,expectedContext:scope.expectedContext,token:"cd".repeat(16),
    edit:{kind:"rename",page:"Home",target,to:"Book"}};
  assert.equal(invoke("apply_native_workspace_wiki",rename).value,false);
  const renamed=invoke("apply_native_workspace_wiki",{...rename,returnRenameTarget:true}).value as {target:string};
  assert.equal(renamed.target,(invoke("get_native_workspace_wiki",scope).value as {targets:Record<string,string>}).targets.Book);
  assert.notEqual(renamed.target,target);
  const after=invoke("get_native_workspace_wiki",scope);
  assert.ok(after.handled);
  assert.deepEqual((after.value as {pages:unknown}).pages,{Book:save.body});
  invoke("save_native_workspace_wiki",save); // Exact retry still belongs to the first operation.
  assert.throws(()=>invoke("save_native_workspace_wiki",{...save,target,token:"ef".repeat(16)}));
  assert.deepEqual((invoke("get_native_workspace_wiki",scope).value as {pages:unknown}).pages,{Book:save.body});
  assert.throws(()=>invoke("apply_native_workspace_wiki",{...rename,token:"ee".repeat(16)}));
  assert.throws(() => invoke("get_native_workspace_wiki", { ...scope, expectedContext: "ff".repeat(32) }));
});

test("Native Text visual data uses the real decoders and never falls back to Legacy server reads", async () => {
  const fixture = createVisualNativeTextFixture();
  const call = (name: string, args: Record<string, unknown> = {}) => { const result = fixture(name, args); assert.ok(result.handled); return result.value; };
  const session = decodeRestoredChatSession(call("resume_session"));
  assert.equal(session?.backend, "text-v2"); if (session?.backend !== "text-v2") return;
  const row = session.servers[0];
  const args = { server: row.server, channel: row.channel, expectedContext: row.context };
  const contactArgs = { server: row.server, expectedContext: row.context };
  assert.equal(call("share_native_chat_contact", contactArgs), "c4".repeat(242));
  assert.throws(() => fixture("share_native_chat_contact", { ...contactArgs, expectedContext: "other" }), /Could not share/);
  const page = decodeNativeOriginalPage(call("get_message_page", { ...args, start: "0", endExclusive: null, limit: 8 }), "0", null, "1");
  assert.equal(page.items.length, 2);
  const archive = await readNativeReceivedArchive(
    async (command, args) => call(command, args),
    { server: row.server, channel: row.channel, context: row.context },
    () => true,
    null,
  );
  assert.equal(archive?.items[0]?.text, "A message recovered after reconnecting. ||surprise ending||");
  assert.deepEqual(archive?.covered, archive?.ids);
  assert.throws(() => fixture("get_members", { server: 1 }), /Legacy server command/);
  assert.throws(() => fixture("get_message_page", { ...args, expectedContext: "wrong" }), /Unknown Native/);
  const scope = { server: row.server, channel: row.channel, context: row.context };
  const readHeld = () => readNativeHeldPosts(async (command, args) => call(command, args), scope, null, () => true);
  const held = (await readHeld())?.items?.[0];
  assert.ok(held && held.decision.status === "undecided");
  const decision = { ...args, caseId: held.caseId, action: held.action, originalDigest: held.originalDigest,
    removalHeader: held.removalHeader, removalEpoch: held.removalEpoch, previousDecision: null,
    choice: "reject", intent: "9a".repeat(16) };
  const savedDecision = call("decide_native_chat_held_post", decision);
  assert.deepEqual(call("decide_native_chat_held_post", decision), savedDecision);
  assert.throws(() => call("decide_native_chat_held_post", { ...decision, choice: "approve" }), /saved decision request changed/);
  const reviewed = (await readHeld())?.items?.[0]?.decision;
  assert.equal(reviewed?.status === "selected" && reviewed.choice, "reject");
  const token = "d1".repeat(32);
  const saved = call("send_message", { ...args, retryToken: token, text: "Saved by the visual check" });
  assert.deepEqual(call("send_message", { ...args, retryToken: token, text: "Saved by the visual check" }), saved);
  assert.throws(() => call("send_message", { ...args, retryToken: token, text: "Changed" }), /retry conflict/);
  const after = decodeNativeOriginalPage(call("get_message_page", { ...args, start: "0", endExclusive: null, limit: 8 }), "0", null, "1");
  assert.equal(after.items.length, 3); assert.equal(after.items[2].action, token);
  call("save_ui_state", { json: '{"version":4}' }); assert.equal(call("get_ui_state"), '{"version":4}');
  const empty = createVisualNativeTextFixture(true)("resume_session", {});
  assert.ok(empty.handled); assert.deepEqual(decodeRestoredChatSession(empty.value), { backend: "text-v2", servers: [] });
});

test("the V2 Transfers list clears only the saved entry of the selected membership", () => {
  const fixture = createVisualNativeTextFixture();
  const scope = { server: 1, expectedContext: "a1".repeat(32) };
  const saved = () => (fixture("get_native_workspace_transfers", scope).value as {saved:{files:{id:string}[]}}).saved.files;
  const original = saved();
  assert.equal(original.length, 1);
  const entry = original[0].id;
  assert.throws(() => fixture("forget_saved_file", {...scope, expectedContext:"00".repeat(32), entry}));
  assert.deepEqual(saved(), original);
  assert.equal(fixture("forget_saved_file", {...scope, entry}).value, null);
  assert.equal(fixture("forget_saved_file", {...scope, entry}).value, null);
  assert.deepEqual(saved(), []);
});

test("native settings fixture identifies the local signer used in signed chat projections", () => {
  const invoke = createVisualNativeTextFixture();
  const roster = invoke("get_native_chat_members", {server:1,expectedContext:"a1".repeat(32)});
  assert.ok(roster.handled);
  const snapshot = roster.value as { ownSigner: string; members: { you: boolean; identity: string }[] };
  assert.equal(snapshot.ownSigner, "c1".repeat(32));
  assert.equal(snapshot.members.find(row => row.you)?.identity, "cfdf1729d2a105065f6451a28012ee0eb5aecf1696bef3880a609f01800fb2d4");
});
