import test from "node:test";
import assert from "node:assert/strict";
import {readFileSync} from "node:fs";
import ts from "typescript";
import {decodeRestoredChatSession} from "./native-text-session.ts";
import {createStudioExit} from "./studio-exit.ts";
import {deferred,settle} from "./pending-manager-fixture.test.ts";
const source=readFileSync(new URL("./App.svelte",import.meta.url),"utf8");
const script=source.slice(source.indexOf(">")+1,source.indexOf("</script>"));
const parsed=ts.createSourceFile("App.ts",script,ts.ScriptTarget.Latest,true,ts.ScriptKind.TS);
function production(name:string){const node=parsed.statements.find(node=>ts.isFunctionDeclaration(node)&&node.name?.text===name);assert.ok(node,`actual App ${name}`);return ts.transpile(node.getText(parsed),{target:ts.ScriptTarget.ES2022});}
const row={backend:"text-v2",server:1,context:"01".repeat(32),channel:"9",name:"Group",display_name:"Catte",is_dm:false};
const exitStart=source.indexOf("  const studioExit = createStudioExit({"),exitEnd=source.indexOf("  const leaveStudioThen",exitStart);
assert.ok(exitStart>0&&exitEnd>exitStart);
const actualExit=ts.transpile(source.slice(exitStart,exitEnd),{target:ts.ScriptTarget.ES2022});
test("actual restore sequences first native read before retry and preserves empty native mode",async()=>{
 for(const rows of [[row],[]]){
  const gate=deferred();const calls:string[]=[];
  const f=new Function("decodeRestoredChatSession","createStudioExit","gate","calls",`
    let locked=true,windowCloseInFlight=false,servers=[],chatBackend=null,uiStateLoadGeneration=0,startTab="join",uiSessionRetired=false,nativeRejoinRequired=false;
    let studioNavigation=0,view="chat",studioHasWork=null,studioClaimNavigation=null,studioSave=null;
    // Invite input is outside this restore fixture. Its lifecycle is exercised in native-text-app.test.ts.
    const clearJoinForm=()=>{};
    ${actualExit}
    const callMappingSession={claimController(){calls.push("legacy-call");}},toast=()=>{},sessionStorage={removeItem(){}};
    async function loadUiContinuity(){};
    async function switchServer(_id,_committed,route){if(!route.current())return false;calls.push("read-start");await gate.promise;calls.push("read-end");return true;}
    async function retryNativeTextRequests(){if(calls.includes("read-start")&&!calls.includes("read-end"))throw new Error("one native read is already active");calls.push("retry");}
    const rebuildAllUnread=()=>calls.push("legacy-unread"),retryPendingSends=()=>calls.push("legacy-retry"),loadNews=()=>calls.push("legacy-news");
    const refreshAllDmRequests=()=>calls.push("legacy-dm"),loadInbox=()=>calls.push("legacy-inbox"),refreshAllServerIcons=()=>calls.push("legacy-icons");
    ${production("restoreReloaded")}
    return{restore:restoreReloaded,state:()=>({chatBackend,servers,startTab})};
  `)(decodeRestoredChatSession,createStudioExit,gate,calls);
  assert.equal(f.restore({backend:"text-v2",servers:rows}),true);await settle();
  assert.deepEqual(calls,rows.length?["read-start"]:["retry"]);
  assert.equal(f.state().chatBackend,"text-v2");assert.equal(f.state().startTab,"found");gate.resolve();await settle();
  assert.deepEqual(calls,rows.length?["read-start","read-end","retry"]:["retry"]);
 }
});

test("actual removed-vault restore makes no chat or continuity request", () => {
  const inspect = new Function("decodeRestoredChatSession", `
    let locked=true,windowCloseInFlight=false,servers=[],chatBackend=null,uiStateLoadGeneration=0,startTab="join",uiSessionRetired=false,nativeRejoinRequired=false,uiStateReady=false;
    const clearJoinForm=()=>{}, sessionStorage={removeItem(){}};
    ${production("restoreReloaded")}
    const restored=restoreReloaded({backend:"text-v2",servers:[],recovery:"removed"});
    return {restored,locked,uiStateReady,nativeRejoinRequired,servers,generation:uiStateLoadGeneration};
  `)(decodeRestoredChatSession);
  assert.deepEqual(inspect, {
    restored: true, locked: false, uiStateReady: false, nativeRejoinRequired: true, servers: [], generation: 1,
  });
});

test("the actual rejoin form scopes the approved host and discards a late checkpoint after lock", async () => {
  const gate = deferred();
  const calls: unknown[] = [];
  const fixture = new Function("gate", "calls", `
    let locked=false,nativeRejoinRequired=true,windowCloseInFlight=false,uiStateLoadGeneration=1;
    let rejoinInvite="  aabb  ",rejoinHost=" 127.0.0.1 ",rejoinBusy=false,rejoinRestart=false,rejoinNotice="";
    const invoke=(command,payload)=>{calls.push([command,payload]);return gate.promise;};
    ${production("submitNativeRejoin")}
    ${production("resetNativeRejoin")}
    return {submit:submitNativeRejoin,lock(){locked=true;uiStateLoadGeneration++;resetNativeRejoin();},
      state:()=>({rejoinInvite,rejoinHost,rejoinBusy,rejoinRestart,rejoinNotice})};
  `)(gate, calls);
  const active = fixture.submit();
  await fixture.submit();
  assert.deepEqual(calls, [["rejoin_server", { inviteHex: "aabb", approvedHost: "127.0.0.1" }]]);
  fixture.lock();
  gate.resolve({ step: "restart-to-activate" });
  await active;
  assert.deepEqual(fixture.state(), {
    rejoinInvite: "", rejoinHost: "", rejoinBusy: false, rejoinRestart: false, rejoinNotice: "",
  });
});

test("actual Native startup actions cannot enter Legacy joining or DMs",async()=>{
 const f=new Function(`let chatBackend="text-v2",startTab="found",activeServerId=null;
   ${["join","applyJoinReply","newDm","addFriend","openNewDm","openAddFriend","enterDmHome","openInbox","addChannel","channelMenu"].map(production).join("\n")}
   return async()=>{await join();await applyJoinReply();await newDm();await addFriend();await addChannel();if(channelMenu({id:"1",name:"general"}).length)throw new Error("Legacy channel menu");openNewDm();openAddFriend();enterDmHome();openInbox();return startTab;};
 `)();
 assert.equal(await f(),"found");
});
// Contract change (Dec 2026): V2 used to get its own single-column form, and the start tabs were
// legacy-only, so arrow keys were refused for V2. V2 now shares the wide tabbed surface; the
// safety property moved from "V2 never sees the tabs" to "every V2 control on them routes to a
// V2 command", which the source checks below pin.
test("Native start tabs switch with the keyboard and route to V2 commands only",()=>{
 const focused:string[]=[];
 const f=new Function("document",`let chatBackend="text-v2",startTab="found";
   ${production("startTabArrows")}
   return ()=>{const prevented=[];startTabArrows({key:"ArrowLeft",preventDefault(){prevented.push(1);}});const afterLeft=startTab;
     startTabArrows({key:"Enter",preventDefault(){prevented.push(2);}});return {afterLeft,afterEnter:startTab,prevented};};
 `)({getElementById:(id:string)=>({focus(){focused.push(id);}})});
 assert.deepEqual(f(),{afterLeft:"join",afterEnter:"join",prevented:[1]});
 assert.deepEqual(focused,["start-tab-join"]);
 // The separate V2 form is gone; the shared surface decides per control.
 assert.ok(!source.includes('chatBackend === "text-v2" && (servers.length === 0 || showAdd)'));
 assert.ok(source.includes('{@const v2 = chatBackend === "text-v2"}'));
 const start=source.indexOf('{@const v2 = chatBackend === "text-v2"}');
 const end=source.indexOf("{:else}\n",source.indexOf('{#if error}<p class="muted" style="color:#ff6b6b"',start));
 assert.ok(start>=0&&end>start);
 const surface=source.slice(start,end);
 // The V2 join button calls joinNative; the legacy `join` is only reachable from the non-V2 branch.
 assert.match(surface,/\{#if v2\}[\s\S]*?<button onclick=\{joinNative\}/);
 assert.match(surface,/\{:else\}\s*<button onclick=\{join\} disabled=\{busy \|\| !joinInvite/);
 // Pairing and the connection check (legacy commands) sit behind `{#if !v2}`.
 const strip=surface.indexOf('<div class="st-secondary">');
 assert.ok(strip>0&&/\{#if !v2\}\s*$/.test(surface.slice(0,strip)));
});
test("V2 Inbox and news shortcuts cannot dispatch legacy News reads",async()=>{
 const run=new Function(`let chatBackend="text-v2",activeServerId=1,locked=false,uiStateReady=true,nativeSelectedRemoved=false;
   let showSettings=true,dmHome=false,inboxView=false,inboxMode="mentions";
   const leaveStudioThen=enter=>enter();
   ${["openInbox","openFeatureTarget","loadNews"].map(production).join("\n")}
   return async()=>{openFeatureTarget("news");await loadNews();openFeatureTarget("inbox");return {inboxView,inboxMode};};`)();
 assert.deepEqual(await run(),{inboxView:true,inboxMode:"mentions"});
});
test("actual native navigation and visible-view timer never request Legacy surfaces",async()=>{
 const tickStart=source.indexOf("    const tick = setInterval(() => {");const tickEnd=source.indexOf("    }, 60_000);",tickStart);assert.ok(tickStart>=0&&tickEnd>tickStart);
 const tick=ts.transpile(`async function tick(){${source.slice(source.indexOf("{",tickStart)+1,tickEnd)}}`,{target:ts.ScriptTarget.ES2022});
 const f=new Function(`
    let cur={id:1,backend:"text-v2",context:"mounted"},servers=[cur],chatBackend="text-v2",activeServerId=1,serverSettingsPage="overview",view="chat",windowCloseInFlight=false,nowTick=0;
    let uiStateReady=true,nativeSelectedRemoved=false,nativeSettingsContext=null,nativeSettingsVisit=0,nativeSettingsInvite="",nativeInviteError="",showServerSettings=false,setSearch="";
    const nativeSettingsPages=[{id:"overview"}];
    let viewGeneration=1,menu=null,files=[],hasPeers=false,fileInfo=null;
    const calls=[], fileInventoryGate={begin:()=>1,current:(_n,unlocked)=>unlocked};
    const unlockedViewCurrent=()=>true,nativeWikiRequest=(_server,read)=>read(cur.context);
    const invoke=(cmd,args)=>{
      if(cmd==="get_native_workspace_files" && args.server===1 && args.expectedContext==="mounted"){
        calls.push(cmd);return Promise.resolve({files:[],has_peers:false});
      }
      calls.push("legacy-ipc");throw new Error("unsupported Native IPC: "+cmd);
    };
    const studioExit={begin:()=>({current:()=>true})},pruneTicker=()=>{},memberRoutesVisible=()=>true,refreshMemberRoutes=()=>invoke();
    let cacheStatusSeq=0,cacheStatus={},locked=false;
    let spaceOpen=false,spaceEnterTimer,spaceEntering,spaceEntryPhase,spaceLasso,spaceCarried,spaceTrayPinned,spaceTrayHeld,spaceDrag,
      spaceSearch,spaceSearchOpen,spaceClusterOpen,spaceClusterDrop,spaceHeraldHover;
    const spaceState={placements:{}},stopSpaceCameraTween=()=>{},separatePlacements=p=>p,spaceMinSeparation=()=>0,saveSpace=()=>{};
    const refreshSpaceAccents=invoke,refreshSpacePresence=invoke,loadInbox=invoke,loadNews=invoke;
    ${["switchView","openServerSettings","seedServerSettings","selectServerSettingsPage","toggleSpace","reconcileNativeFileInfo","nativeTransfersVisible","refreshFiles","refreshConnectivity","ensureWikiMap","refreshCacheStatus","refreshChannels","rebuildUnread","refreshDelivery"].map(production).join("\n")}
    ${tick}
    return{run:async()=>{switchView("files");switchView("connectivity");switchView("studio");openServerSettings(1);toggleSpace();await refreshFiles();await refreshConnectivity();await ensureWikiMap();await refreshCacheStatus();await refreshChannels(1);await rebuildUnread(1);await refreshDelivery();view="connectivity";await tick();return {calls,spaceOpen,showServerSettings,nativeSettingsContext};}};
 `)();
 assert.deepEqual(await f.run(),{calls:["get_native_workspace_files","get_native_workspace_files"],spaceOpen:true,showServerSettings:true,nativeSettingsContext:"mounted"});
});

test("a native invitation and a late mint error belong only to the founder's Invites visit", async () => {
  for (const result of ["success", "failed", "closed", "closed-error", "removed", "reopened", "busy", "busy-close", "busy-limit"]) {
    const response = deferred<string>();
    let attempts = 0;
    const state = {
      activeServerId: 1, cur: { backend: "text-v2", context: "mounted", invite: "" }, viewGeneration: 1,
      nativeSettingsVisit: 1, showServerSettings: true, serverSettingsPage: "invites", nativeSettingsContext: "mounted",
      windowCloseInFlight: false, unlockedViewCurrent: () => true, nativeConversationRemoved: () => false,
      nativeSettingsSelf: { founder: true }, mintingInvite: false, nativeSettingsInvite: "", nativeInviteError: "",
      errorText: String,
      setTimeout(done: () => void) {
        if (result === "busy-close") state.nativeSettingsVisit++;
        done();
      },
      nativeChatDebug: false, invoke(command: string, args: unknown) {
        attempts++;
        assert.equal(command, "mint_invite_fresh");
        assert.deepEqual(args, { server: 1, expectedContext: "mounted" });
        if (result.startsWith("busy") && (attempts === 1 || result === "busy-limit")) {
          return Promise.reject("Invitations are busy. Retry the same request.");
        }
        return response.promise;
      },
    };
    const generate = new Function("state", `with(state){${production("generateInvite")};return generateInvite;}`)(state);
    const pending = generate();
    if (result.startsWith("closed")) state.showServerSettings = false;
    if (result === "removed") state.nativeConversationRemoved = () => true;
    if (result === "reopened") state.nativeSettingsVisit++;
    if (result === "failed" || result === "closed-error") response.reject(new Error("internal reason"));
    else response.resolve("single-use-bearer");
    await pending;
    assert.equal(attempts, result === "busy-limit" ? 9 : result === "busy" ? 2 : 1);
    assert.equal(state.nativeSettingsInvite, result === "success" || result === "busy" ? "single-use-bearer" : "");
    assert.equal(!!state.nativeInviteError, result === "failed" || result === "busy-limit");
    assert.equal(state.cur.invite, "");
    assert.equal(state.mintingInvite, false);
  }
});
