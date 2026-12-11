import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import ts from "typescript";
import { fileInventoryRequests } from "./file-availability.ts";
import { retryWorkspaceRequest } from "./native-wiki-requests.ts";

// Exercise the actual Properties callbacks across two visits to one CID. The
// native Files tab can legitimately have only a listing for that same content.
const app = readFileSync(new URL("./App.svelte", import.meta.url), "utf8");
function section(start: string, end: string): string {
  const first = app.indexOf(start), last = app.indexOf(end, first);
  assert.ok(first !== -1 && last > first);
  return app.slice(first, last);
}
function pending() {
  let resolve!: (value: unknown) => void;
  const promise = new Promise<unknown>(done => { resolve = done; });
  return { promise, resolve };
}
function harness(mime: string, nativeBody?: string | "deferred") {
  const usage = pending(), availability = pending(), body = pending();
  const callbacks = [
    section("  function sameNativeListing(", "  async function toggleNeverExpires("),
    section("  async function openFileInfo(", "  /** From Properties"),
    section("  async function loadFileText(", "  // Index the loaded messages"),
  ].join("\n");
  const create = new Function("usage", "availability", "body", "mime", "nativeBody", ts.transpile(`
    let activeServerId=1, viewGeneration=1, cur={backend:"legacy",context:"first"}, fileInfoVisit=0;
    const f={cid:"identical",path:"docs",name:"a",author_identity:"author",listing_id:Array(32).fill(4),manifest_version:Array(32).fill(9),held:0,total:1,size:1,mime};
    let fileInfo, fileInfoAvail, fileInfoPreview, fileInfoPreviewError, confirmDeleteCid, fileInfoUsage,
      fileText, fileTextLines, fileTextMode, fileTextState, fileInfoBusy, fileInfoExpiryBusy;
    const fileTextKind=mime==="text/plain", TEXT_PREVIEW_MAX_BYTES=100;
    const cancelKeptTransfer=()=>{}, safeMime=(m)=>m==="image/png";
    const sharedMediaUrl=(cid,id)=>id+"/"+cid;
    const unlockedViewCurrent=(generation,id)=>generation===viewGeneration && id===activeServerId;
    const invoke=(command)=>command==="get_file_usage"?usage:availability;
    const invokeDebugged=()=>body;
    let presenceReads=0;
    const refreshFiles=()=>{presenceReads++;};
    const nativeWikiRequest=()=>nativeBody === "deferred" ? body : nativeBody ? Promise.resolve(nativeBody) : Promise.reject(new Error("Only the listing is here"));
    const decodeTextFile=()=>({ok:true,text:"private old plaintext",lines:1});
  ` + callbacks + `
    return {
      open:()=>openFileInfo(f), read:()=>loadFileText(f), presenceReads:()=>presenceReads,
      refresh:(changes)=>reconcileNativeFileInfo(changes.map(change=>({...f,...change}))),
      expiry:()=>fileInfo?.expires,
      switchServer:()=>{activeServerId=2; cur={backend:"text-v2",context:"second"};},
      lockReopen:()=>{viewGeneration++; closeFileInfo();},
      state:()=>({fileInfoUsage,fileInfoAvail,fileInfoPreview,fileText,fileTextState})
    };
  `, {target: ts.ScriptTarget.ES2022}));
  return { visit: create(usage.promise, availability.promise, body.promise, mime, nativeBody), usage, availability, body };
}
test("an old lookup cannot show another server's private page names, availability or media URL", async () => {
  const { visit, usage, availability } = harness("image/png");
  const old = visit.open();
  visit.switchServer();
  await visit.open();
  usage.resolve({wiki_pages:["private old page"]});
  availability.resolve(true);
  await old;
  assert.deepEqual(visit.state(), {fileInfoUsage:null,fileInfoAvail:false,fileInfoPreview:"2/identical",fileText:"",fileTextState:"none"});
});
test("an old text download cannot populate the locked and reopened Properties pane for the same CID", async () => {
  const { visit, usage, availability, body } = harness("text/plain");
  const old = visit.open();
  availability.resolve(true);
  await Promise.resolve(); // The old pane dispatches its text read.
  visit.lockReopen();
  visit.switchServer();
  await visit.open();
  body.resolve({value:"YQ=="});
  usage.resolve({wiki_pages:["old"]});
  await old;
  assert.deepEqual(visit.state(), {fileInfoUsage:null,fileInfoAvail:false,fileInfoPreview:"",fileText:"",fileTextState:"error"});
});
test("reading a native text share reloads its verified cache presence", async () => {
  const { visit } = harness("text/plain", "YQ==");
  visit.switchServer();
  await visit.open();
  assert.equal(visit.state().fileTextState, "ready");
  assert.equal(visit.presenceReads(), 1);
  assert.equal(visit.state().fileInfoAvail, false, "only a fresh inventory can confirm full local presence");
  assert.match(app, /backend === "text-v2" \? "Not cached here"/);
});
test("native Properties shows its recorded expiry and omits the pending legacy usage scan", () => {
  const properties = section("<dt>Folder</dt>", "<dt>Address</dt>");
  assert.match(properties, /text-v2" \? "Listing expiry"/);
  assert.match(properties, /\{#if cur\?\.backend !== "text-v2"\}\s*<dt>Used in<\/dt>[\s\S]*checking?[\s\S]*\{\/if\}/);
});


test("a current inventory updates expiry and retires a deleted or replaced native preview", async () => {
  for (const replacement of [[], [{listing_id:Array(32).fill(5)}], [{manifest_version:Array(32).fill(10)}]]) {
    const { visit, body } = harness("text/plain", "deferred");
    visit.switchServer();
    const reading = visit.open();
    visit.refresh([{expires:9876}]);
    assert.equal(visit.expiry(),9876);
    visit.refresh(replacement);
    body.resolve("YQ==");
    await reading;
    assert.deepEqual(visit.state(), {fileInfoUsage:null,fileInfoAvail:null,fileInfoPreview:"",fileText:"",fileTextState:"none"});
    assert.equal(visit.presenceReads(),0);
  }
});

function busyInventory(busyCommand: string, holdSuccessfulReply = false) {
  const waiting = pending(), resume = pending();
  const calls: string[] = [];
  const invoke = async (command: string) => {
    const first = !calls.includes(command);
    calls.push(command);
    if (command === busyCommand && first) {
      if (!holdSuccessfulReply) throw new Error("Chat membership is busy. Retry the request.");
      waiting.resolve(undefined);
      await resume.promise;
    }
    return command === "get_native_workspace_files"
      ? { files: [], has_peers: false } : { downloads: ["current"], saved: [] };
  };
  const retry = <T>(current: () => boolean, request: () => Promise<T>) =>
    retryWorkspaceRequest(current, request, async () => { waiting.resolve(undefined); await resume.promise; });
  const create = new Function("fileInventoryGate", "invoke", "retryWorkspaceRequest", ts.transpile(`
    const activeServerId = 1, viewGeneration = 2, cur = { backend: "text-v2", context: "group" };
    const unlockedViewCurrent = () => true, nativeSelectedRemoved = false, locked = false, dmHome = false;
    let view = "downloads", savedCheckVisit = 1, inboxView = false, spaceOpen = false;
    const reconcileNativeFileInfo = () => {}, checkedPrivateDownloads = x => x, checkedSavedFiles = x => x;
    const errorText = String;
    let files, hasPeers, privateDownloads, savedFiles, nativeChatDiagnostic = "", privateDownloadError = "";
    ${section("  async function nativeWikiRequest<", "  function readNativeWiki(")}
    ${section("  function nativeTransfersVisible()", "  // Returning from Inbox or Orbit")}
    ${section("  async function refreshFiles()", "  async function refreshStorageHealth()")}
    return {
      refreshFiles, state: () => [nativeChatDiagnostic, privateDownloadError, privateDownloads],
      leave(where) { view = where === "wiki" ? "wiki" : "downloads"; inboxView = where === "inbox"; spaceOpen = where === "orbit"; },
      reopen() { view = "downloads"; inboxView = false; spaceOpen = false; savedCheckVisit++; return refreshFiles(); },
    };
  `, { target: ts.ScriptTarget.ES2022 }));
  return { ui: create(fileInventoryRequests(), invoke, retry), calls, waiting: waiting.promise, resume };
}

test("superseded Files and Transfers reads stop retrying the busy native membership", async () => {
  for (const busyCommand of ["get_native_workspace_files", "get_native_workspace_transfers"]) {
    const { ui, calls, waiting, resume } = busyInventory(busyCommand);
    const obsolete = ui.refreshFiles();
    await waiting;
    await ui.refreshFiles();
    const afterNewRead = calls.length;
    resume.resolve(undefined);
    await obsolete;
    assert.equal(calls.length, afterNewRead, `obsolete ${busyCommand} retried after latest read completed`);
    assert.deepEqual(ui.state(), ["", "", ["current"]]);
  }
});

test("leaving Transfers retires its private read until the next visit", async () => {
  for (const where of ["wiki", "inbox", "orbit"]) {
    for (const heldReply of [false, true]) {
      const { ui, calls, waiting, resume } = busyInventory("get_native_workspace_transfers", heldReply);
      const obsolete = ui.refreshFiles();
      await waiting;
      ui.leave(where);
      resume.resolve(undefined);
      await obsolete;
      assert.deepEqual(calls, ["get_native_workspace_files", "get_native_workspace_transfers"]);
      assert.deepEqual(ui.state(), ["", "", undefined]);
      await ui.reopen();
      assert.deepEqual(ui.state(), ["", "", ["current"]]);
    }
  }
});
