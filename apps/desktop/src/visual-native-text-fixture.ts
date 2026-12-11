import {initialServerProfile, type MemberProfile, type ServerProfile} from "./native-server-profile.ts";
import { VISUAL_SAVED_FILES } from "./visual-transfers-fixture.ts";
import { visualStudioFixtureResponse } from "./visual-studio-fixture.ts";
import type { NativeAuditRecord, NativeHeldPost, NativeOriginal, NativeOwnRevision, NativeReceived } from "./native-text-history.ts";

/** Development-only IPC data for the actual Native Text App route. This models
 * local saves and a recovered projection. A new fixture owns a
 * fresh journal and rows so browser interactions cannot affect another tab. */
export function createVisualNativeTextFixture(empty = false, joined = false, departed = false, privateAlias = false) {
  const context = "a1".repeat(32);
  const server = { backend: "text-v2", server: 1, context, channel: "1", name: "Lantern Room", display_name: "Rowan", is_dm: false };
  const servers = empty ? [] : [server];
  const archived: NativeReceived | null = empty ? null : {
    action: "d3".repeat(32),
    text: "A message recovered after reconnecting. ||surprise ending||",
    certainty: "provisional",
  };
  const auditRecords: NativeAuditRecord[] = archived ? [
    { action: archived.action, signer: "d2".repeat(32), admission: "b4".repeat(32), original_digest: "e1".repeat(32),
      presented_ms: "1787227201000", parents: ["b1".repeat(32)], body: { kind: "create", text: archived.text, reply_to: "b1".repeat(32) } },
    { action: "d4".repeat(32), signer: "d2".repeat(32), admission: "b4".repeat(32), original_digest: "e2".repeat(32),
      presented_ms: "1787227201001", parents: [archived.action],
      body: { kind: "edit", create: archived.action, text: "A retained edit from the same device." } },
  ] : [];
  const departureDeletion: NativeAuditRecord | undefined = auditRecords[1] && {
    ...auditRecords[1], action: "d5".repeat(32), original_digest: "e3".repeat(32),
    parents: [auditRecords[1].action], body: { kind: "delete", create: auditRecords[0].action },
  };
  const fileRows = new Map<string, {name:string;path:string;mime:string;size:number;data:string;expires:number|null;manifest_version:number[];listing_id:number[]}>();
  const savedTransfers = empty ? [] : [structuredClone(VISUAL_SAVED_FILES[0].file)];
  const uploads = new Map<string,{mime:string;size:number;data:string}>();
  const ownSubject = {admission:"b3".repeat(32), signer:"c1".repeat(32), identity:"cfdf1729d2a105065f6451a28012ee0eb5aecf1696bef3880a609f01800fb2d4"};
  const peerSubject = {admission:"b4".repeat(32), signer:"d2".repeat(32), identity:"431611662315b44d15429a3ed18e69f230e292012fa05ed63c9ef4e67466cef0"};
  const serverProfiles:Record<string,MemberProfile> = empty ? {} : {
    [peerSubject.admission]: {...peerSubject, version:"ab".repeat(32), profile:{...initialServerProfile("Ember"),
      description:privateAlias ? "I make ||flipnotes||." : "I make flipnotes."}},
  };
  let profileRevision = 0;
  let fileNumber = 0;
  const events = new Map<string, {id:string;version:string;title:string;body:string;image:string;start_ts:number;end_ts:number;mine:boolean;author:string}>();
  type Announcement={privateDraft?:boolean;id:string;target:string;author:string;text:string;ts:number;edited:number;reply_to:string;pinned:boolean;mine:boolean;reactions:{emoji:string;by:string[]}[]};
  const announcements=new Map<string,Announcement>();
  let newsObject=0;
  const newsReceipts=new Map<string,string>();
  const newsAuthor="c1".repeat(8);
  // The joined fixture represents a founder who has already opened the noticeboard.
  let membersMayPost=joined, grantSerial=joined ? 1 : 0;
  const postingGrant=()=>membersMayPost ? grantSerial.toString(16).padStart(64,"0") : null;
  const eventReceipts = new Map<string,string>();
  const wikiPages = new Map<string, string>();
  const wikiTargets = new Map<string,string>(), wikiMeta = new Map<string,string>();
  const wikiReceipts = new Map<string,string>();
  const savedBodyTargets = new Map<string,string>();
  const renamedTargets = new Map<string,string>();
  let wikiSerial=0, reviewDays=0;
  const nextWikiId=()=>(++wikiSerial).toString(16).padStart(64,"0");
  const wikiHistory = new Map<string, Array<{ id: string; author: string; ts: number; body: string; kind: string }>>();
  let generation = 0;
  let archiveOpen = false;
  const held: NativeHeldPost = {
    caseId: "da".repeat(32), action: "db".repeat(32), signer: "dc".repeat(32),
    admission: "dd".repeat(32), originalDigest: "de".repeat(32), removalHeader: "df".repeat(32),
    removalEpoch: "3",
    decision: { status: "undecided" },
    body: { kind: "create", text: "A late post held for review.", reply_to: null },
  };
  const rows: NativeOriginal[] = empty ? [] : [
    { ordinal: "0", action: "b1".repeat(32), signer: "c1".repeat(32), channel: "1", presented_ms: "1787227200000", status: "pending",
      body: { kind: "create", text: "A message saved on this device.", reply_to: null } },
    { ordinal: "1", action: "b2".repeat(32), signer: "c1".repeat(32), channel: "1", presented_ms: "1787227200001", status: "held",
      body: { kind: "create", text: "A second saved message, with a longer line to check wrapping at the desktop window size.", reply_to: null } },
  ];
  const receipts = new Map<string, { request: string; ordinal: string }>();
  const reviewReceipts = new Map<string, { request: string; response: Record<string, unknown> }>();
  const revisions = new Map<string, NativeOwnRevision>();
  for (const row of rows) {
    if (row.body.kind === "create") revisions.set(row.action, { revision: row.action, text: row.body.text, status: row.status });
  }
  let ui = JSON.stringify({ version: 4, ...(privateAlias && {nativeLocalLabels:{[context]:{personal:"Private Rowan"}}}), drafts: empty ? {} : { "1:1": "A deterministic composer draft" }, nativeTextIntents: {} });
  return (command: string, args: Record<string, unknown>): { handled: true; value: unknown } | { handled: false } => {
    const result = (value: unknown) => ({ handled: true as const, value });
    if (departed) {
      if (command === "resume_session") return result(null);
      if (command === "lock_session") {
        archiveOpen = false;
        return result({ generation: String(++generation), continuity_error: null });
      }
      if (command === "unlock" || command === "open_departed_chat_archive") {
        if (args.passphrase !== "fixture password" || args.expectedUiGeneration !== String(generation)) {
          throw new Error("Could not unlock saved history.");
        }
        if (command === "unlock") {
          // The native resolver rejects with a string value.
          return result(Promise.reject("You left this conversation on this device. Its saved chat history is still here."));
        }
        archiveOpen = true;
        return result({ generation: String(generation), canAudit: true });
      }
      if (command === "get_departed_chat_history") {
        const target = args.target;
        if (!archiveOpen || args.expectedUiGeneration !== String(generation)
          || args.after !== null || (target !== null && target !== archived?.action)) {
          throw new Error("Could not read saved history.");
        }
        const items = target === null ? auditRecords.slice(0, 1)
          : [...auditRecords, ...(departureDeletion ? [departureDeletion] : [])];
        return result(structuredClone({ backend: "text-v2", scope: "selected-shared-history-audit", target, next: null, items }));
      }
      return { handled: false };
    }
    if (command === "watch_native_studio_pixels") {
      if (!servers.length || args.server !== server.server || args.expectedContext !== server.context) throw new Error("The selected drawing changed.");
      return result(null);
    }
    if (command === "studio_list" || command === "studio_read" || command === "request_blob_bounded") {
      if (!servers.length || args.expectedContext !== context || args.server !== server.server || args.channel !== server.channel) throw Error("Studio membership changed.");
      return visualStudioFixtureResponse(command,args,1787227200000);
    }
    if (command === "resume_session") return result(structuredClone({ backend: "text-v2", servers }));
    if (command === "get_ui_state") return result(ui);
    if (command === "save_ui_state") { ui = String(args.json); return result(null); }
    if (["get_native_workspace_files", "get_native_workspace_transfers", "forget_saved_file", "read_native_workspace_file", "begin_file_upload", "set_file_expiry", "delete_file"].includes(command)) {
      if (!servers.length || args.server !== server.server || args.expectedContext !== server.context) throw new Error("The selected workspace changed.");
      if (command === "get_native_workspace_transfers") return result({downloads:[],saved:{state:"ok",files:structuredClone(savedTransfers)}});
      if (command === "forget_saved_file") {
        const index = savedTransfers.findIndex(file => file.id === args.entry);
        if (index >= 0) savedTransfers.splice(index, 1);
        return result(null);
      }
      if (command === "get_native_workspace_files") return result({has_peers:false,files:[...fileRows].map(([cid,{data,...row}])=>({
        ...row,cid,held:1,total:1,author:"c1".repeat(8),author_identity:"c1".repeat(32),author_verified:true,expires_known:true,
      }))});
      if (command === "read_native_workspace_file") {
        const file=fileRows.get(String(args.cid));
        if (!file || file.size > Number(args.maxBytes)) throw new Error("File unavailable.");
        return result(btoa(file.data));
      }
      if (command === "set_file_expiry" || command === "delete_file") {
        const cid = String(args.cid), file = fileRows.get(cid);
        if (!file || JSON.stringify(args.manifestVersion) !== JSON.stringify(file.manifest_version)) {
          throw new Error("The selected file changed.");
        }
        if (command === "set_file_expiry") {
          if (args.path !== file.path || JSON.stringify(args.listingId) !== JSON.stringify(file.listing_id)) {
            throw new Error("The selected listing changed.");
          }
          file.expires = args.expires === null ? null : Number(args.expires);
        } else {
          if (joined) throw new Error("Only the founder can remove a listing.");
          fileRows.delete(cid);
        }
        return result(null);
      }
      const token=String(++fileNumber);
      uploads.set(token,{mime:String(args.mime),size:Number(args.size),data:""});
      return result({token,chunkTotal:1,sliceBytes:64*1024});
    }
    if (command === "push_file_chunk" || command === "finish_file_upload" || command === "cancel_file_upload") {
      const token=String(args.token), upload=uploads.get(token);
      if (args.server !== server.server || !upload) throw new Error("Upload unavailable.");
      if (command==="cancel_file_upload") { uploads.delete(token); return result(null); }
      if (command==="push_file_chunk") {
        if (upload.data.length !== args.offset) throw new Error("Upload offset changed.");
        upload.data+=atob(String(args.data));
        return result(null);
      }
      if (upload.size !== upload.data.length) throw new Error("Upload incomplete.");
      // The token belongs to this particular upload even if another picker started later.
      const cid=Number(token).toString(16).padStart(64,"0");
      const bytes = Array.from({length:32}, (_,i)=>parseInt(cid.slice(i*2,i*2+2),16));
      fileRows.set(cid,{...upload,name:String(args.name),path:String(args.path),expires:null,
        manifest_version:bytes,listing_id:bytes.map(n=>n^0xa5)});
      uploads.delete(token);
      return result(cid);
    }
    if (command==="get_native_workspace_announcements" || command==="apply_native_workspace_announcement") {
      if (!servers.length || args.server!==server.server || args.expectedContext!==server.context) throw new Error("The selected workspace changed.");
      if (command==="get_native_workspace_announcements") return result(structuredClone({rows:[...announcements.values()].reverse(),membersMayPost,postingGrant:postingGrant(),moderator:!joined,identity:"c1".repeat(32)}));
      const edit=args.edit as {kind:string;text?:string;id?:string;on?:boolean;emoji?:string;expectedTarget?:string;postingGrant?:string};
      const token=String(args.token),digest=JSON.stringify(edit);
      if (newsReceipts.has(token)) {
        if (newsReceipts.get(token)!==digest) throw new Error("The original announcement changed.");
        return result(false);
      }
      const post=announcements.get(String(edit.id));
      const stale = !!edit.expectedTarget && edit.expectedTarget !== post?.target;
      const privateEdit = joined && edit.kind === "edit" && stale;
      if (!privateEdit && (edit.kind === "edit" || edit.kind === "delete") && stale) return result(false);
      if (privateEdit || (edit.kind==="post" && (!joined || membersMayPost || edit.postingGrant))) announcements.set(token,{privateDraft:privateEdit || (!!edit.postingGrant && edit.postingGrant!==postingGrant()),id:token,target:(++newsObject).toString(16).padStart(64,"0"),author:newsAuthor,text:String(edit.text),mine:true,ts:1787227200000+announcements.size,edited:0,pinned:false,reactions:[],reply_to:""});
      else if (edit.kind==="policy" && !joined) {membersMayPost=!!edit.on;grantSerial++;}
      else if (edit.kind==="edit" && post?.mine) {post.text=String(edit.text);post.edited=1787227200500;}
      else if (edit.kind==="pin" && post && !joined) post.pinned=!!edit.on;
      else if (edit.kind==="reaction" && edit.expectedTarget && edit.expectedTarget!==post?.target) return result(false);
      else if (edit.kind === "reaction" && post?.privateDraft) return result(false);
      else if (edit.kind==="reaction" && post) {
        post.reactions=post.reactions.filter(r=>r.emoji!==edit.emoji);
        if(edit.on) post.reactions.push({emoji:String(edit.emoji),by:["c1".repeat(32)]});
      }
      else if (edit.kind==="delete" && post && (!joined || post.mine)) announcements.delete(post.id);
      else throw new Error("Announcement change refused.");
      newsReceipts.set(token,digest);
      return result(false);
    }
    if (["get_native_workspace_events","create_native_workspace_event","delete_native_workspace_event"].includes(command)) {
      if (!servers.length || args.server !== server.server || args.expectedContext !== server.context) throw new Error("The selected calendar changed.");
      if (command === "get_native_workspace_events") return result(structuredClone([...events.values()].sort((a,b)=>a.start_ts-b.start_ts || a.id.localeCompare(b.id))));
      if (command === "delete_native_workspace_event") {
        if (typeof args.version !== "string" || !/^[0-9a-f]{64}$/.test(args.version)) throw new Error("Invalid event version");
        const row = events.get(String(args.id));
        if (row?.version === args.version) events.delete(row.id);
        return result(false);
      }
      if (typeof args.token !== "string" || !/^[a-f0-9]{32}$/.test(args.token) || typeof args.title !== "string" || !args.title.trim()) throw new Error("Invalid event");
      const id = args.token.repeat(2);
      const row = {id,version:id,title:args.title.trim(),body:String(args.body),image:String(args.image),start_ts:Number(args.startTs),
        end_ts:Number(args.endTs),mine:true,author:"c1".repeat(8)};
      const signature = JSON.stringify(row);
      if (eventReceipts.has(id) && eventReceipts.get(id) !== signature) throw new Error("The original event changed.");
      if (!eventReceipts.has(id)) {eventReceipts.set(id,signature);events.set(id,row);}
      return result(false);
    }
    if (command === "get_native_workspace_wiki" || command === "save_native_workspace_wiki" || command === "apply_native_workspace_wiki") {
      if (!servers.length || args.server !== server.server || args.expectedContext !== server.context)
        throw new Error("The selected Wiki changed.");
      if (command === "get_native_workspace_wiki") {
        return result({ pages: Object.fromEntries(wikiPages), meta: Object.fromEntries(wikiMeta), targets: Object.fromEntries(wikiTargets), moderator: !joined, reviewDays, pending: [],
          history: typeof args.page === "string" ? structuredClone(wikiHistory.get(args.page) ?? []) : [] });
      }
      if (command === "apply_native_workspace_wiki") {
        const edit=args.edit as Record<string,unknown>;
        if (!edit || typeof args.token!=="string" || !/^[a-f0-9]{32}$/.test(args.token)) throw new Error("Invalid Wiki command");
        const signature=JSON.stringify(edit);
        if (args.returnRenameTarget !== undefined && (args.returnRenameTarget !== true || edit.kind !== "rename"))
          throw new Error("Invalid Wiki receipt request");
        const receipt = () => result(args.returnRenameTarget
          ? { proposed:false, target:renamedTargets.get(String(args.token)) ?? null } : false);
        if(wikiReceipts.has(args.token)){
          if(wikiReceipts.get(args.token)!==signature)throw new Error("The Wiki command changed.");
          return receipt();
        }
        if(edit.kind==="reviewDays"){
          if(joined || !Number.isInteger(edit.days) || Number(edit.days)<0 || Number(edit.days)>30) throw new Error("Invalid review window");
          reviewDays=Number(edit.days);
        }else{
          const page=String(edit.page),body=wikiPages.get(page);
          if(body===undefined || !edit.target || wikiTargets.get(page)!==edit.target)throw new Error("The page changed.");
          const history=wikiHistory.get(page) ?? [];
          const revision={id:nextWikiId(),author:"c1".repeat(8),ts:1787227200000+wikiSerial,body,kind:String(edit.kind)};
          if(edit.kind==="format" && (edit.format==="md" || edit.format==="wiki")) wikiMeta.set(page,edit.format);
          else if(edit.kind==="restore"){
            const selected=history.find(r=>r.id===edit.rev && r.kind!=="reject");
            if(!selected || (joined && reviewDays>0)) throw new Error("Unavailable fixture revision.");
            wikiPages.set(page,selected.body);
            history.push({...revision,kind:"rollback",body:selected.body});
          }else if((edit.kind==="rename" || edit.kind==="delete") && (!joined || reviewDays===0)){
            if(edit.kind==="rename"){
              const to=String(edit.to).trim();
              if(!to || wikiPages.has(to))throw new Error("Invalid Wiki name.");
              const target = nextWikiId();
              wikiPages.set(to,body); wikiTargets.set(to,target);
              renamedTargets.set(args.token,target);
              if(wikiMeta.has(page))wikiMeta.set(to,wikiMeta.get(page)!);
              wikiHistory.set(to,[...(wikiHistory.get(to)??[]),revision]);
            }else history.push(revision);
            wikiPages.delete(page); wikiTargets.delete(page); wikiMeta.delete(page);
          }else throw new Error("Unsupported Wiki management fixture action.");
        }
        wikiReceipts.set(args.token,signature);
        return receipt();
      }
      if (typeof args.page !== "string" || !args.page.trim() || typeof args.body !== "string"
        || typeof args.token !== "string" || !/^[a-f0-9]{32}$/.test(args.token)) throw new Error("Invalid Wiki edit");
      const history = wikiHistory.get(args.page) ?? [];
      const revId=args.token.repeat(2);
      const existing = history.find(rev => rev.id === revId);
      if (existing && existing.body !== args.body) throw new Error("The Wiki edit changed.");
      const bodyIntent = JSON.stringify([args.page,args.target,args.body]);
      const receipt = "body/" + args.token;
      if (wikiReceipts.has(receipt)) {
        if (wikiReceipts.get(receipt)!==bodyIntent) throw new Error("The Wiki edit changed.");
        return result({proposed:false,target:savedBodyTargets.get(receipt)});
      }
      if (args.target !== (wikiTargets.get(args.page) ?? null)) throw new Error("The selected page changed.");
      wikiReceipts.set(receipt,bodyIntent);
      if (!existing) {
        if(!wikiTargets.has(args.page)) wikiTargets.set(args.page,nextWikiId());
        wikiPages.set(args.page, args.body);
        history.push({ id: revId, author: "c1".repeat(8), ts: 1787227200000 + history.length, kind: "edit", body: args.body });
        wikiHistory.set(args.page, history);
      }
      const target = wikiTargets.get(args.page)!;
      savedBodyTargets.set(receipt,target);
      return result({proposed:false,target});
    }
    if ((command === "get_native_server_profile" || command === "set_native_server_profile") && args.server === 1 && args.expectedContext === server.context && servers.length) {
      if (command === "get_native_server_profile") return result(typeof args.admission === "string" ? serverProfiles[args.admission] ?? null
        : Object.fromEntries(Object.values(serverProfiles).map(p => [p.admission,p.version])));
      const row = {...ownSubject,version:(++profileRevision).toString(16).padStart(64,"0"),profile:structuredClone(args.profile) as ServerProfile};
      serverProfiles[row.admission] = row;
      return result(row);
    }
    if (command === "get_native_chat_members" && args.server === 1 && args.expectedContext === server.context && servers.length) {
      return result({ ownSigner: "c1".repeat(32), canRemove: false, canRememberFounderRoute: joined,
        reviewRemovals: joined || empty ? [] : [{ admission: held.admission, epoch: held.removalEpoch, fingerprint: "dc".repeat(8) }], members: [
        { admission: "b3".repeat(32), identity: "cfdf1729d2a105065f6451a28012ee0eb5aecf1696bef3880a609f01800fb2d4", fingerprint: "cfdf1729d2a10506", you: true, founder: !joined },
        ...(empty ? [] : [{ admission: "b4".repeat(32), identity: "431611662315b44d15429a3ed18e69f230e292012fa05ed63c9ef4e67466cef0", fingerprint: "431611662315b44d", you: false, founder: joined }]),
      ] });
    }
    if (command === "mint_invite_fresh") {
      if (joined || !servers.length || args.server !== 1 || args.expectedContext !== server.context || Object.keys(args).length !== 2) throw new Error("Invalid native founder invitation");
      return result("c5".repeat(64));
    }
    if (command === "share_native_chat_contact") {
      if (!servers.length || Object.keys(args).length !== 2 || args.server !== 1 || args.expectedContext !== server.context) {
        throw new Error("Could not share a contact for this conversation.");
      }
      return result("c4".repeat(242));
    }
    if (command === "check_native_chat_removed_posts") {
      if (joined || !servers.length || Object.keys(args).length !== 4 || args.server !== 1
        || args.expectedContext !== server.context || args.expectedAdmission !== held.admission
        || args.contact !== "c2".repeat(242)) {
        throw new Error("Could not check this device for posts.");
      }
      return result({ complete: true, held: 1, alreadyInHistory: 0, unavailable: 0 });
    }
    if (command === "remember_native_chat_founder_route" || command === "forget_native_chat_founder_route") {
      const remember = command === "remember_native_chat_founder_route";
      if (!joined || !servers.length || args.server !== 1 || args.expectedContext !== server.context
        || (remember
          ? Object.keys(args).length !== 4 || typeof args.inviteHex !== "string" || !args.inviteHex
            || typeof args.approvedHost !== "string" || !args.approvedHost
          : Object.keys(args).length !== 2)) {
        throw new Error("Invalid founder address request for this conversation");
      }
      return result(null);
    }
    if (command === "found_server") {
      if (servers.length && servers[0].context !== args.requestId) throw new Error("Native Text visual fixture already has a group");
      server.context=String(args.requestId);server.name=String(args.serverName);server.display_name=String(args.displayName);
      if (!servers.length) servers.push(server);
      return result({backend:"text-v2",server:1,context:server.context,channel:"1",is_dm:false});
    }
    if (command === "decide_native_chat_held_post") {
      if (!servers.length || args.server !== 1 || args.channel !== "1" || args.expectedContext !== server.context
        || args.caseId !== held.caseId || args.action !== held.action || args.originalDigest !== held.originalDigest
        || args.removalHeader !== held.removalHeader || args.removalEpoch !== held.removalEpoch
        || typeof args.intent !== "string" || !/^[0-9a-f]{32}$/.test(args.intent)) {
        throw new Error("Invalid review decision for this conversation");
      }
      const request = JSON.stringify([args.caseId, args.originalDigest, args.previousDecision, args.choice]);
      const saved = reviewReceipts.get(args.intent);
      if (saved) {
        if (saved.request !== request) throw new Error("The saved decision request changed");
        return result(structuredClone(saved.response));
      }
      const current = held.decision;
      const previous = current.status === "selected" ? current.decisionBodyId : null;
      const choice = args.choice;
      if (args.previousDecision !== previous || current.status === "unavailable"
        || (current.status === "selected" && current.choice === "approve")
        || (current.status === "selected" && current.choice === "reject"
          ? choice !== "reopen"
          : choice !== "approve" && choice !== "reject")) {
        throw new Error("The review decision changed");
      }
      const step = (reviewReceipts.size + 1).toString(16).padStart(63, "0");
      const decisionBodyId = `a${step}`, streamEntryId = `b${step}`;
      held.decision = { status: "selected", choice: choice as "approve" | "reject" | "reopen", decisionBodyId, streamEntryId };
      const response = { status: "saved", caseId: held.caseId, intent: args.intent, choice, decisionBodyId, streamEntryId };
      reviewReceipts.set(args.intent, { request, response });
      return result(structuredClone(response));
    }
    if (["get_message_page", "send_message", "edit_message", "delete_message"].includes(command)) {
      if (args.server !== 1 || args.channel !== "1" || args.expectedContext !== server.context || !servers.length) throw new Error("Unknown Native Text fixture conversation");
      if (command === "get_message_page") {
        if ("reviewedAfter" in args) {
          if (args.reviewedAfter !== null) throw new Error("Invalid Native Text fixture reviewed cursor");
          return result({ backend: "text-v2", scope: "reviewed-archive-index",
            status: "unavailable", ids: [], next: null });
        }
        if ("heldAfter" in args) {
          if (args.heldAfter !== null || args.limit !== 2) {
            throw new Error("Invalid Native Text fixture held-post request");
          }
          return result({ backend: "text-v2", scope: "selected-held-posts",
            next: null, items: [structuredClone(held)], unavailable: 0 });
        }
        if ("auditAction" in args) {
          if (args.limit !== 8 || args.auditAfter !== null || (args.auditAction !== null && args.auditAction !== archived?.action)) {
            throw new Error("Invalid Native Text fixture audit request");
          }
          return result({ backend: "text-v2", scope: "selected-shared-history-audit", target: args.auditAction,
            next: null, items: structuredClone(args.auditAction === null ? auditRecords.slice(0, 1) : auditRecords) });
        }
        if (typeof args.ownAction === "string") {
          return result({ backend: "text-v2", scope: "own-message-revision", action: args.ownAction, scanning: false, item: revisions.get(args.ownAction) ?? null });
        }
        if ("archiveAfter" in args) {
          if (args.limit !== 8 || (args.archiveAfter !== null && args.archiveAfter !== archived?.action)) {
            throw new Error("Invalid Native Text fixture archive cursor");
          }
          const ids = args.archiveAfter === null && archived ? [archived.action] : [];
          return result({ backend: "text-v2", scope: "received-archive-index", available: !empty, ids, more: false });
        }
        if ("archivedAction" in args) {
          const item = archived?.action === args.archivedAction ? archived : null;
          const original = auditRecords[0];
          const presentation = original?.body.kind === "create" && {
            signer: original.signer, presented_ms: original.presented_ms, reply_to: original.body.reply_to,
            ...(args.presentation === "signed-reply" ? { author_admission: original.admission } : {}),
            ...(args.presentation === "signed-reply" && original.body.reply_to ? { reply_admission: original.admission } : {}),
          };
          return result({ backend: "text-v2", scope: "received-archive", item: item && presentation && (args.presentation === true || args.presentation === "signed-reply")
            ? { ...item, presentation } : item });
        }
        const end = args.latest === true || args.endExclusive === null ? rows.length : Number(args.endExclusive);
        const start = args.latest === true ? Math.max(0, end - Number(args.limit)) : Number(args.start);
        const next = Math.min(end, start + Number(args.limit));
        return result(structuredClone({ backend: "text-v2", scope: "own-saved-originals", next: String(next), end_exclusive: String(end), items: rows.slice(start, next) }));
      }
      const token = String(args.retryToken), text = String(args.text);
      const request = JSON.stringify([command, text, args.messageId, args.expectedRevision, args.replyTo]);
      const prior = receipts.get(token);
      if (prior && prior.request !== request) throw new Error("Native Text fixture retry conflict");
      const ordinal = prior?.ordinal ?? String(rows.length);
      if (!prior) {
        let body: NativeOriginal["body"];
        if (command === "send_message") {
          body = { kind: "create", text, reply_to: typeof args.replyTo === "string" ? args.replyTo : null };
          revisions.set(token, { revision: token, text, status: "pending" });
        } else {
          const create = String(args.messageId), revision = revisions.get(create);
          if (!revision || revision.revision !== args.expectedRevision) throw new Error("The saved message changed.");
          if (command === "edit_message") {
            body = { kind: "edit", create, text };
            revisions.set(create, { revision: token, text, status: "pending" });
          } else {
            body = { kind: "delete", create };
            revisions.delete(create);
          }
        }
        receipts.set(token, { request, ordinal });
        rows.push({ ordinal, action: token, signer: "c1".repeat(32), channel: "1", presented_ms: String(1787227202000 + rows.length), status: "pending", body });
      }
      return result({ backend: "text-v2", disposition: "saved-local", retry_token: token, message_id: token, ordinal });
    }
    // Accidentally entering a Legacy server read must remain visible during
    // visual validation. Global app/settings commands keep their usual mocks.
    if ("server" in args) throw new Error(`Legacy server command in Native Text fixture: ${command}`);
    return { handled: false };
  };
}
