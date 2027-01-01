import test from "node:test";
import assert from "node:assert/strict";
import { mount,unmount,flushSync,tick } from "svelte";
import { fromStore, writable } from "svelte/store";
import DOMPurify from "dompurify";
import NativeSavedChat from "./NativeSavedChat.svelte";
import { nativeArchiveGaps, NativeTimelineOrder, type NativeArchiveGaps, type NativeOriginal, type NativeOwnMessage, type NativeReceived } from "./native-text-history.ts";
const w=window as Window & typeof globalThis;
Object.assign(globalThis,{HTMLMediaElement:w.HTMLMediaElement,HTMLInputElement:w.HTMLInputElement,HTMLTextAreaElement:w.HTMLTextAreaElement,Event:w.Event});
test("native local history renders absence only after a complete successful empty read",async()=>{
 for(const state of [{loaded:false,more:false,failure:"Saved messages could not be loaded."},{loaded:true,more:true,failure:null},{loaded:true,more:false,failure:null}]){
  const target=document.createElement("div");document.body.append(target);
  const app=mount(NativeSavedChat,{target,props:{rows:[],loading:false,text:"",busy:false,send:()=>{},refresh:()=>{},loadMore:()=>{},change:()=>{},...state}});flushSync();
  assert.equal(target.textContent?.includes("No messages on this device yet"),state.loaded&&!state.more&&!state.failure);
  if(state.more)assert.ok(target.querySelector(".page-end"));
  if(state.failure)assert.match(target.textContent??"",/Couldn’t load your messages/);
  await unmount(app);target.remove();
 }
});

test("an edit-only tail searches more than sixteen earlier pages without hiding the Create", async () => {
  const target = document.createElement("div");
  const create: NativeOriginal = {
    ordinal: "0", action: "10".repeat(32), signer: "20".repeat(32), channel: "1",
    presented_ms: "1", status: "submitted", body: { kind: "create", text: "Original", reply_to: null },
  };
  const rows = [{ ...create, ordinal: "145", action: "30".repeat(32),
    body: { kind: "edit", create: create.action, text: "Edited" } } satisfies NativeOriginal];
  const cursor = writable(144);
  const start = fromStore(cursor);
  const requested: number[] = [];
  let found!: () => void;
  const reachedCreate = new Promise<void>(resolve => { found = resolve; });
  const app = mount(NativeSavedChat, { target, props: {
    get rows() { return start.current === 0 ? [create, ...rows] : rows; },
    get ownStart() { return String(start.current); },
    ownEnd: "152",
    own: { [create.action]: { scanning: false, item: { revision: rows[0].action, text: "Selected earlier message", status: "submitted" } } },
    loading: false, loaded: true, failure: null, more: false, earlier: true, text: "", busy: false,
    send() {}, refresh() {}, loadMore() {}, change() {},
    readEarlier() {
      requested.push(start.current);
      const next = start.current - 8;
      cursor.set(next);
      if (next === 0) found();
    },
  } });
  const timeout = AbortSignal.timeout(5000);
  try {
    await Promise.race([reachedCreate, new Promise<void>((_, reject) => {
      timeout.addEventListener("abort", () => reject(timeout.reason), { once: true });
    })]);
    flushSync();
    assert.equal(requested.length, 18);
    assert.match(target.textContent ?? "", /Selected earlier message/);
  } finally {
    await unmount(app);
  }
});

test("a full history warning leaves the unsettled line and its refresh button in place", async () => {
  const target = document.createElement("div");
  document.body.append(target);
  const reads: boolean[] = [];
  const app = mount(NativeSavedChat, { target, props: {
    rows: [], archive: { items: [], note: null, loading: false, more: false, atCapacity: true, unsettled: true },
    readArchive: (append: boolean) => { reads.push(append); },
    loading: false, loaded: true, failure: null, more: false, text: "", busy: false,
    send: () => {}, refresh: () => {}, loadMore: () => {}, change: () => {},
  } });
  try {
    flushSync();
    const full = target.querySelector<HTMLElement>(".history-full");
    assert.equal(full?.getAttribute("role"), "status");
    assert.match(full.textContent ?? "", /Received history is full on this device/);
    // The sign marks it as a warning without colour. Screen readers skip it.
    assert.equal(full.querySelector("[aria-hidden='true']")?.textContent, "⚠");
    const notices = [...target.querySelectorAll<HTMLElement>("small[role='status']")].map(item => item.textContent);
    assert.ok(notices.includes("Received changes are waiting to be saved. Some messages may be missing."));
    const refresh = [...target.querySelectorAll<HTMLButtonElement>("button")]
      .filter(button => button.textContent === "Refresh received messages");
    assert.equal(refresh.length, 1);
    reads.length = 0;
    refresh[0].click();
    flushSync();
    assert.ok(reads.includes(false), "the button rereads received messages from the start");
  } finally { await unmount(app); target.remove(); }
});

test("native chat displays an authenticated live projection with provisional status", async () => {
  const target = document.createElement("div");
  document.body.append(target);
  const app = mount(NativeSavedChat, { target, props: {
    rows: [], received: [{ action: "9a".repeat(32), text: "A received message", certainty: "provisional" }],
    archive: { items: [], note: null, loading: false, more: false },
    loading: false, loaded: true, failure: null, more: false, text: "", busy: false,
    send: () => {}, refresh: () => {}, loadMore: () => {}, change: () => {},
  } });
  flushSync();
  assert.match(target.textContent ?? "", /A received message/);
  const mark = target.querySelector<HTMLElement>(".author .dtick");
  assert.equal(mark?.title, "Received on this device. Verification is provisional.");
  assert.equal(mark.textContent, "?");
  assert.ok(mark.classList.contains("d-part"));
  assert.equal(mark.getAttribute("aria-label"), mark.title);
  assert.doesNotMatch(target.textContent ?? "", /provisional/i);
  assert.doesNotMatch(target.textContent ?? "", /Nothing saved here yet|Saved here/);
  assert.equal(target.querySelector("section[aria-label='Saved received messages']"), null);
  await unmount(app);
  target.remove();
});

test("ticks use the selected revision, explain each state on hover and never invent peer receipts", async () => {
  const target = document.createElement("div");
  const statuses = ["pending", "submitted", "held"] as const;
  const rows: NativeOriginal[] = statuses.map((_, index) => ({
    ordinal: String(index), action: String(index + 1).repeat(64), signer:"aa".repeat(32),
    channel:"1", presented_ms:"1", status:"submitted", body:{kind:"create", text:"Original", reply_to:null},
  }));
  const app = mount(NativeSavedChat, {target, props: {
    rows, own: Object.fromEntries(rows.map((row, index) => [row.action, {scanning:false,
      item:{revision:"f0".repeat(32), text:"Selected", status:statuses[index]}}])),
    received:[{action:"4".repeat(64), text:"From a member", certainty:"proven"}],
    loading:false, loaded:true, failure:null, more:false, busy:false, text:"",
    send(){}, refresh(){}, loadMore(){}, change(){},
  }});
  flushSync();
  const expected = [
    ["1", "✓", "d-part", "Saved on this device. Sending is pending."],
    ["2", "✓", "d-ok", "Sent from this device. Peer receipt is unconfirmed."],
    ["3", "!", "d-none", "Saved on this device. This revision was held from sending."],
    ["4", "✓", "d-ok", "Received and verified on this device."],
  ];
  for (const [id, glyph, color, detail] of expected) {
    const mark = target.querySelector<HTMLElement>("#native-message-" + id.repeat(64) + " .author .dtick");
    assert.equal(mark?.textContent, glyph);
    assert.ok(mark?.classList.contains(color));
    assert.equal(mark.title, detail);
    assert.equal(mark.getAttribute("aria-label"), detail);
    assert.ok(!target.textContent?.includes(detail), "no extra line of receipt text");
  }
  assert.equal(target.querySelector(".d-all"), null);
  await unmount(app);
});

test("signed replies confirm only the original Create for admissions still on this roster", async () => {
  const create = "11".repeat(32), a = "aa".repeat(32), b = "bb".repeat(32), me = "cc".repeat(32);
  const row: NativeOriginal = {ordinal:"0", action:create, signer:me, channel:"1", presented_ms:"1",
    status:"submitted", body:{kind:"create", text:"Question", reply_to:null}};
  const cases = [
    { peers:[a], replied:[], holders:[a], revision:create, expected:"d-all", detail:"The other member returned a verified copy of this revision." },
    { peers:[a,b], replied:[b], holders:[a], revision:create, expected:"d-all", detail:"1 of 2 other members returned a verified copy of this revision. 1 more member replied to this message." },
    { peers:[a,b], replied:[a], holders:[a], revision:create, expected:"d-part", detail:"1 of 2 other members returned a verified copy of this revision." },
    { peers:[b], replied:[], holders:[a], revision:create, expected:"d-ok" },
    { peers:[a], replied:[a], revision:create, expected:"d-all", detail:"The other member replied to this message." },
    { peers:[a,b], replied:[a,a], revision:create, expected:"d-part", detail:"1 of 2 other members replied to this message." },
    { peers:[a,b], replied:[a,b], revision:create, expected:"d-all", detail:"2 of 2 other members replied to this message." },
    { peers:[b], replied:[a], revision:create, expected:"d-ok" }, // same signer, new admission
    { peers:[a], replied:[a], revision:"55".repeat(32), expected:"d-ok" }, // later edit
    { peers:[], replied:[me], revision:create, expected:"d-ok" },
  ];
  for (const { peers, replied, revision, expected, detail, holders } of cases) {
    const target = document.createElement("div");
    const app = mount(NativeSavedChat, {target, props: {
      rows:[row], own:{[create]:{scanning:false,item:{revision,text:"Selected",status:"submitted",holders}}},
      roster:[{ admission:me, you:true }, ...peers.map(admission => ({admission, you:false}))],
      received:replied.map((admission,index) => ({action:(index+2).toString().repeat(64),text:"Reply",certainty:"provisional",
        presentation:{signer:"99".repeat(32),presented_ms:"2",reply_to:create,reply_admission:admission}})),
      loading:false,loaded:true,failure:null,more:false,busy:false,text:"",send(){},refresh(){},loadMore(){},change(){},
    }});
    flushSync();
    const mark = target.querySelector<HTMLElement>("#native-message-" + create + " .dtick");
    assert.ok(mark?.classList.contains(expected));
    if (detail) {
      assert.equal(mark.title, detail);
      assert.equal(mark.getAttribute("aria-label"), detail);
      assert.equal(mark.textContent, expected === "d-all" ? "\u2713\u2713" : "~");
    }
    await unmount(app);
  }
});

test("archived posts appear in the conversation and a partial page retries automatically", async (t) => {
  t.mock.timers.enable({ apis: ["setTimeout"] });
  const target = document.createElement("div");
  document.body.append(target);
  const calls: boolean[] = [];
  const app = mount(NativeSavedChat, { target, props: {
    rows: [], archive: {
      items: [{ action: "73".repeat(32), text: "Saved after receiving", certainty: "provisional" }],
      note: "Some saved received messages could not be loaded.", loading: false, more: true, retry: true,
    },
    readArchive: append => calls.push(append),
    loading: false, loaded: true, failure: null, more: false, text: "", busy: false,
    send: () => {}, refresh: () => {}, loadMore: () => {}, change: () => {},
  } });
  flushSync();
  assert.match(target.textContent ?? "", /Saved after receiving/);
  assert.equal(target.querySelector(".author .dtick")?.textContent, "?");
  assert.doesNotMatch(target.textContent ?? "", /Some saved received messages could not be loaded|No messages on this device/);
  t.mock.timers.tick(160);
  assert.deepEqual(calls, [true]);
  await unmount(app);
  target.remove();
});

test("native conversation formats the selected body and opens links only on deliberate activation", async () => {
  const target = document.createElement("div");
  document.body.append(target);
  const links: string[] = [];
  const app = mount(NativeSavedChat, { target, props: {
    rows: [], replyTo: "12".repeat(32), reply() {},
    received: [{action:"12".repeat(32), certainty:"proven",
      text:"**Bold** @[Rowan] ||concealed phrase|| [docs](https://example.test/a) ![picture](cid:abc) [[Home]]"},
      {action:"13".repeat(32), certainty:"proven", text:"Reply",
        presentation:{signer:"14".repeat(32),presented_ms:"2",reply_to:"12".repeat(32)}}],
    mentionName:"Rowan", openReference:(kind,id) => links.push(kind + ":" + id), openLink:url => links.push(url), loading:false, loaded:true, failure:null, more:false,
    text:"", busy:false, send(){}, refresh(){}, loadMore(){}, change(){},
  }});
  try {
    flushSync();
    const body = target.querySelector<HTMLElement>(`[id="native-message-${"12".repeat(32)}"] .m-body .text`)!;
    assert.equal(body.querySelector("strong")?.textContent, "Bold");
    assert.equal(body.querySelector(".mention-me")?.textContent, "@Rowan");
    assert.match(body.textContent!, /!\[picture\]\(cid:abc\).*Home/);
    assert.equal(body.querySelector("[data-native-wiki]")?.getAttribute("data-native-wiki"), "Home");
    assert.equal(body.querySelector("a[href], img, video, audio"), null);
    assert.deepEqual(links, []);
    body.querySelector<HTMLElement>("[data-native-wiki]")!.click();
    assert.deepEqual(links.splice(0), ["wiki:Home"]);
    const spoiler = body.querySelector<HTMLElement>("[data-spoiler]")!;
    for (const preview of [".native-reply", ".reply-quote"]) {
      assert.match(target.querySelector(preview)!.textContent!, /Hidden text/);
      assert.doesNotMatch(target.querySelector(preview)!.textContent!, /concealed phrase/);
    }
    assert.equal(spoiler.firstElementChild?.getAttribute("aria-hidden"), "true");
    assert.equal(spoiler.getAttribute("aria-label"), "Reveal hidden text");
    spoiler.dispatchEvent(new w.KeyboardEvent("keydown", {key:" ", bubbles:true, cancelable:true}));
    assert.ok(spoiler.classList.contains("revealed"));
    assert.equal(spoiler.firstElementChild?.hasAttribute("aria-hidden"), false);
    const link = body.querySelector<HTMLElement>('[role="link"]')!;
    link.click();
    link.dispatchEvent(new w.KeyboardEvent("keydown", {key:"Enter", bubbles:true, cancelable:true}));
    assert.deepEqual(links, ["https://example.test/a", "https://example.test/a"]);
  } finally { await unmount(app); target.remove(); }
});

test("receipt updates and archive arrivals only sanitize changed bodies and quotes", async t => {
  const sanitized = t.mock.method(DOMPurify, "sanitize");
  const target = document.createElement("div");
  const parent = "a1".repeat(32), child = "a2".repeat(32);
  const archived: NativeReceived = { action: parent, text: "Old copy", certainty: "proven" };
  const live = writable<NativeReceived[]>([{ ...archived, text: "**New** ||hidden||" }, {
    action: child, text: "@[Rowan]", certainty: "proven",
    presentation: { signer: "a3".repeat(32), presented_ms: "2", reply_to: parent },
  }]);
  const received = fromStore(live), name = writable("Rowan"), mention = fromStore(name);
  const app = mount(NativeSavedChat, { target, props: {
    rows: [], get received() { return received.current; }, get mentionName() { return mention.current; },
    archive: { items: [archived], note: null, more: false, loading: false },
    loading: false, loaded: true, failure: null, more: false, text: "", busy: false,
    send() {}, refresh() {}, loadMore() {}, change() {},
  } });
  try {
    flushSync();
    const quote = () => target.querySelector(".reply-quote")!.textContent!;
    assert.match(quote(), /New.*Hidden text/);
    assert.doesNotMatch(quote(), /Old copy|hidden/);
    assert.ok(target.querySelector(".mention-me"));
    const initial = sanitized.mock.callCount();
    assert.ok(initial >= 3, "both messages and the concealed quote went through the real sanitizer");
    live.update(items => items.map(item => ({ ...item, certainty: "provisional" })));
    flushSync();
    assert.equal(sanitized.mock.callCount(), initial);
    assert.match(target.querySelector(".dtick")!.getAttribute("title")!, /provisional/);
    live.update(items => [...items, { ...archived, action: "a4".repeat(32), text: "**Third**" }]);
    flushSync();
    assert.equal(sanitized.mock.callCount(), initial + 1);
    live.update(items => items.map(item => item.action === parent ? { ...item, text: "Edited" } : item));
    flushSync();
    assert.match(quote(), /Edited/);
    assert.equal(target.querySelector("[data-spoiler]"), null);
    name.set("Different");
    flushSync();
    assert.equal(target.querySelector(".mention-me"), null, "mention highlighting still follows the local name");
  } finally { await unmount(app); }
});

test("a founder without a received archive has a quiet chat and can inspect the result in debug", async (t) => {
  t.mock.timers.enable({ apis: ["setTimeout"] });
  for (const debug of [false, true]) {
    const target = document.createElement("div");
    const note = "This group has no received-message archive available.";
    const app = mount(NativeSavedChat, { target, props: {
      rows: [], archive: { items: [], more: false, loading: false, note },
      debug, loaded: true, loading: false, failure: null, more: false, text: "Hello", busy: false,
      readArchive: () => assert.fail("an unavailable archive is terminal"),
      change() {}, send() {}, refresh() {}, loadMore() {},
    } });
    flushSync();
    t.mock.timers.tick(10000);
    assert.equal(target.textContent?.includes(note), debug);
    assert.match(target.textContent ?? "", /No messages on this device yet/);
    assert.equal(target.querySelector<HTMLButtonElement>("form button")?.disabled, false);
    await unmount(app);
  }
});

test("background recovery backs off on a stuck cursor and cancels when the chat closes", async (t) => {
  t.mock.timers.enable({ apis: ["setTimeout"] });
  const target = document.createElement("div");
  const calls: boolean[] = [];
  const app = mount(NativeSavedChat, { target, props: {
    rows: [], archive: { items: [], more: false, retry: true, loading: false, note: "Busy" },
    loaded: true, loading: false, failure: null, more: false, text: "", busy: false,
    readArchive: append => calls.push(append), change() {}, send() {}, refresh() {}, loadMore() {},
  } });
  flushSync();
  for (const delay of [160, 800, 3200, 10000]) {
    t.mock.timers.tick(delay);
    await Promise.resolve();
    flushSync();
  }
  assert.deepEqual(calls, [true, true, true]);
  assert.doesNotMatch(target.textContent ?? "", /Retry loading messages/);
  window.dispatchEvent(new w.Event("focus"));
  flushSync();
  await unmount(app);
  t.mock.timers.tick(10000);
  assert.equal(calls.length, 3);
});

test("a widened archive scan finishes while the reader is at the top, past sixteen pages", async t => {
  t.mock.timers.enable({ apis: ["setTimeout"] });
  // The page-end marker is never on screen here.
  const globals = globalThis as { IntersectionObserver?: unknown };
  const previous = globals.IntersectionObserver;
  globals.IntersectionObserver = class { observe() {} disconnect() {} };
  const page = writable(0);
  const state = fromStore(page);
  const target = document.createElement("div");
  const app = mount(NativeSavedChat, { target, props: {
    rows: [], get archive() { return { items: [], note: null, loading: state.current === 0, more: state.current > 0 && state.current < 200,
      after: state.current ? String(state.current) : null, reviewedAfter: null }; },
    readArchive() { page.update(n => n + 1); },
    loaded: true, loading: false, failure: null, more: false, text: "", busy: false,
    change() {}, send() {}, refresh() {}, loadMore() {},
  } });
  try {
    flushSync();
    for (let scan = 0; scan < 2; scan++) {
      // App reads the first page itself, and a rescan starts over from it.
      page.set(0); flushSync();
      page.set(1); flushSync();
      for (let n = 0; n < 205; n++) { t.mock.timers.tick(200); await settleTimers(); }
      assert.equal(state.current, 200, `scan ${scan + 1} reaches the end`);
    }
  } finally { globals.IntersectionObserver = previous; await unmount(app); }
});

async function settleTimers() { for (let n = 0; n < 5; n++) await Promise.resolve(); flushSync(); }

function ownRow(action: string, status: NativeOriginal["status"] = "submitted"): NativeOriginal {
  return { ordinal: "0", action, signer: "22".repeat(32), channel: "1", presented_ms: "1", status,
    body: { kind: "create", text: "Before", reply_to: null } };
}

test("an edit form keeps its text until the change is retained", async () => {
  const target = document.createElement("div");
  document.body.append(target);
  const action = "17".repeat(32);
  const readable = { [action]: { scanning: false, item: { revision: action, text: "Before", status: "submitted" as const } } };
  const own = writable<Record<string, NativeOwnMessage>>(readable);
  const state = fromStore(own);
  let retained = false;
  const app = mount(NativeSavedChat, { target, props: {
    rows: [ownRow(action)], get own() { return state.current; }, mutate: () => retained,
    loading: false, loaded: true, failure: null, more: false, busy: false, text: "",
    send() {}, refresh() {}, loadMore() {}, change() {},
  } });
  const field = () => target.querySelector<HTMLTextAreaElement>(".msg-edit textarea");
  const submit = () => { field()!.form!.dispatchEvent(new Event("submit", { bubbles: true, cancelable: true })); flushSync(); };
  try {
    flushSync();
    target.querySelector<HTMLButtonElement>('[aria-label="Edit"]')!.click();
    flushSync();
    field()!.value = "A long considered edit";
    field()!.dispatchEvent(new Event("input", { bubbles: true }));
    submit();
    assert.equal(field()?.value, "A long considered edit", "a refused change stays in the form");
    // A delivery receipt retires the projection for a moment while it is read again.
    own.set({}); flushSync();
    own.set({ ...readable }); flushSync();
    assert.equal(field()?.value, "A long considered edit", "a receipt is not a new revision");
    retained = true;
    submit();
    assert.equal(field(), null);
  } finally { await unmount(app); target.remove(); }
});

test("an empty edited message says so instead of rendering a blank row", async () => {
  const target = document.createElement("div");
  const parent = "18".repeat(32), reply = "19".repeat(32);
  const app = mount(NativeSavedChat, { target, props: {
    rows: [], received: [{ action: parent, text: "", certainty: "proven" },
      { action: reply, text: "Reply", certainty: "proven", presentation: { signer: "22".repeat(32), presented_ms: "2", reply_to: parent } }],
    loading: false, loaded: true, failure: null, more: false, busy: false, text: "",
    send() {}, refresh() {}, loadMore() {}, change() {},
  } });
  flushSync();
  assert.equal(target.querySelector(`[id="native-message-${parent}"] .text`)?.textContent, "Empty message");
  assert.match(target.querySelector(".reply-quote")?.textContent ?? "", /Empty message/);
  await unmount(app);
});

test("a visible pending message is reread slowly until it settles, and not while hidden", async t => {
  t.mock.timers.enable({ apis: ["setTimeout"] });
  const action = "1a".repeat(32);
  const item = { revision: action, text: "Waiting", status: "pending" as NativeOriginal["status"] };
  const own = writable<Record<string, NativeOwnMessage>>({ [action]: { scanning: false, item } });
  const shown = writable(true);
  const state = fromStore(own), visible = fromStore(shown);
  let calls = 0;
  const target = document.createElement("div");
  const app = mount(NativeSavedChat, { target, props: {
    rows: [ownRow(action, "pending")], get own() { return state.current; }, get documentVisible() { return visible.current; },
    readOwn() { calls++; own.set({ [action]: { scanning: false, item: { ...item, status: calls === 3 ? "submitted" : "pending" } } }); },
    loading: false, loaded: true, failure: null, more: false, busy: false, text: "",
    send() {}, refresh() {}, loadMore() {}, change() {},
  } });
  const pass = async (seconds: number) => { for (let n = 0; n < seconds; n++) { t.mock.timers.tick(1000); await settleTimers(); } };
  try {
    flushSync();
    await pass(16);
    assert.equal(calls, 0, "ordinary settling has time to arrive first");
    await pass(8);
    assert.equal(calls, 1);
    shown.set(false); flushSync();
    await pass(300);
    assert.equal(calls, 1, "a hidden chat does not poll");
    shown.set(true); flushSync();
    await pass(65);
    assert.equal(calls, 2);
    await pass(65);
    assert.equal(calls, 3);
    await pass(300);
    assert.equal(calls, 3, "a settled message is left alone");
  } finally { await unmount(app); }
});

test("the poll of a pending message does not put off the retry of a stalled scan", async t => {
  t.mock.timers.enable({ apis: ["setTimeout"] });
  const action = "1e".repeat(32);
  let scans = 0, polls = 0;
  const app = mount(NativeSavedChat, { target: document.createElement("div"), props: {
    rows: [ownRow(action, "pending")],
    own: { [action]: { scanning: false, item: { revision: action, text: "Waiting", status: "pending" } } },
    archive: { items: [], note: null, loading: false, more: true, after: null }, readArchive() { scans++; },
    readOwn() { polls++; }, loading: false, loaded: true, failure: null, more: false, busy: false, text: "",
    send() {}, refresh() {}, loadMore() {}, change() {},
  } });
  const pass = async (seconds: number) => { for (let n = 0; n < seconds; n++) { t.mock.timers.tick(1000); await settleTimers(); } };
  try {
    flushSync();
    await pass(10);
    assert.equal(scans, 3);
    await pass(40);
    assert.deepEqual([scans, polls], [3, 1], "the scan rests while the poll goes on");
    await pass(50);
    assert.equal(scans, 6, "one minute is one minute");
  } finally { await unmount(app); }
});

test("a message that never settles stops being reread", async t => {
  t.mock.timers.enable({ apis: ["setTimeout"] });
  const action = "1b".repeat(32);
  let calls = 0;
  const app = mount(NativeSavedChat, { target: document.createElement("div"), props: {
    rows: [ownRow(action, "pending")],
    own: { [action]: { scanning: false, item: { revision: action, text: "Waiting", status: "pending" } } },
    readOwn() { calls++; }, loading: false, loaded: true, failure: null, more: false, busy: false, text: "",
    send() {}, refresh() {}, loadMore() {}, change() {},
  } });
  try {
    flushSync();
    for (let n = 0; n < 400; n++) { t.mock.timers.tick(10_000); await settleTimers(); }
    assert.ok(calls > 1 && calls <= 30, `${calls} rereads`);
  } finally { await unmount(app); }
});

test("scrolling a pending message out and back does not renew its rereads", async t => {
  t.mock.timers.enable({ apis: ["setTimeout"] });
  const globals = globalThis as { IntersectionObserver?: unknown };
  const previous = globals.IntersectionObserver;
  type Report = (entries: { isIntersecting: boolean }[]) => void;
  const observers = new Set<Report>();
  globals.IntersectionObserver = class {
    #report: Report;
    constructor(report: Report) { this.#report = report; }
    observe() { observers.add(this.#report); }
    disconnect() { observers.delete(this.#report); }
  };
  const action = "1c".repeat(32);
  let calls = 0;
  const app = mount(NativeSavedChat, { target: document.createElement("div"), props: {
    rows: [ownRow(action, "pending")],
    own: { [action]: { scanning: false, item: { revision: action, text: "Waiting", status: "pending" } } },
    readOwn() { calls++; }, loading: false, loaded: true, failure: null, more: false, busy: false, text: "",
    send() {}, refresh() {}, loadMore() {}, change() {},
  } });
  const onScreen = (isIntersecting: boolean) => { for (const report of [...observers]) report([{ isIntersecting }]); flushSync(); };
  const pass = async (ms: number) => { t.mock.timers.tick(ms); await settleTimers(); };
  try {
    flushSync();
    for (let round = 0; round < 45; round++) {
      onScreen(true);
      await pass(61_000); // the slow poll falls due
      await pass(200); // and the serial scheduler reads the row
      onScreen(false);
      await pass(200);
    }
    assert.equal(calls, 30);
  } finally { globals.IntersectionObserver = previous; await unmount(app); }
});

test("one line says that older messages are loading until the scan ends, and keeps the reader's focus", async t => {
  t.mock.timers.enable({ apis: ["setTimeout"] });
  const target = document.createElement("div");
  document.body.append(target);
  const page = (n: number, more = true) => ({ items: [], note: null, loading: false, more, after: String(n), reviewedAfter: null, limit: 128 });
  // A wider window is not known to be too small again until the scan fills it.
  const view = writable({ earlier: true, archive: page(1) });
  const state = fromStore(view);
  let answer: (() => void) | undefined, earlierReads = 0;
  const app = mount(NativeSavedChat, { target, props: {
    rows: [], received: [{ action: "1d".repeat(32), text: "Newest", certainty: "proven" }],
    get archive() { return state.current.archive; }, get earlier() { return state.current.earlier; },
    readArchive() {
      view.update(now => ({ ...now, archive: { ...now.archive, loading: true } }));
      return new Promise<void>(resolve => { answer = resolve; });
    },
    readEarlier() { earlierReads++; },
    loaded: true, loading: false, failure: null, more: false, text: "", busy: false,
    change() {}, send() {}, refresh() {}, loadMore() {},
  } });
  const pass = async (ms: number) => { t.mock.timers.tick(ms); await settleTimers(); };
  try {
    flushSync();
    const button = target.querySelector<HTMLButtonElement>(".message-window-edge button")!;
    button.focus();
    const loading = (when: string) => {
      assert.equal(target.querySelector(".message-window-edge button"), button, when);
      assert.equal(button.textContent, "Loading older messages", when);
      assert.equal(button.getAttribute("aria-busy"), "true", when);
      assert.equal(document.activeElement, button, when);
    };
    loading("before the first page");
    for (let n = 2; n < 6; n++) {
      answer = undefined;
      await pass(160);
      assert.ok(answer, `page ${n} is being read`);
      loading(`during page ${n}`);
      button.click();
      flushSync();
      view.set({ earlier: false, archive: page(n) });
      answer();
      await settleTimers();
      loading(`after page ${n}`);
    }
    assert.equal(earlierReads, 0, "a press waits while the scan has the only turn");
    view.set({ earlier: true, archive: page(6, false) });
    await settleTimers();
    assert.equal(target.querySelector(".message-window-edge button"), button);
    assert.equal(button.textContent, "Earlier messages");
    assert.equal(button.getAttribute("aria-busy"), "false");
    assert.equal(document.activeElement, button);
    await pass(16);
    assert.equal(earlierReads, 1, "the press is answered without another click");
    await pass(5000);
    assert.equal(earlierReads, 1, "and only once");
    button.click();
    flushSync();
    await pass(16);
    assert.equal(earlierReads, 2);
  } finally { await unmount(app); target.remove(); }
});

test("a press during a scan reads the next page of own history between two scan pages", async t => {
  t.mock.timers.enable({ apis: ["setTimeout"] });
  const target = document.createElement("div");
  let pages = 0;
  const reads: string[] = [];
  const view = writable({ start: "8", after: "0" });
  const state = fromStore(view);
  const app = mount(NativeSavedChat, { target, props: {
    rows: [ownRow("1f".repeat(32))], own: { ["1f".repeat(32)]: { scanning: false, item: { revision: "1f".repeat(32), text: "Mine", status: "submitted" } } },
    get ownStart() { return state.current.start; }, ownEnd: "16", earlier: true,
    get archive() { return { items: [], note: null, loading: false, more: true, after: state.current.after, reviewedAfter: null }; },
    readArchive() { reads.push("archive"); view.update(now => ({ ...now, after: String(++pages) })); },
    readEarlier() { reads.push("own"); view.update(now => ({ ...now, start: "0" })); },
    loaded: true, loading: false, failure: null, more: false, text: "", busy: false,
    change() {}, send() {}, refresh() {}, loadMore() {},
  } });
  const pass = async (ms: number) => { t.mock.timers.tick(ms); await settleTimers(); };
  try {
    flushSync();
    await pass(160);
    assert.deepEqual(reads, ["archive"]);
    const button = target.querySelector<HTMLButtonElement>(".message-window-edge button")!;
    assert.equal(button.textContent, "Loading older messages");
    button.click();
    flushSync();
    await pass(16);
    assert.deepEqual(reads, ["archive", "own"], "the press does not wait for the whole archive");
    await settleTimers();
    await pass(160);
    assert.deepEqual(reads, ["archive", "own", "archive"], "the scan goes on by itself");
    // Own history is read to its start. Only the scan can still find something.
    button.click();
    flushSync();
    await pass(160);
    assert.deepEqual(reads, ["archive", "own", "archive", "archive"]);
  } finally { await unmount(app); }
});

test("messages dated years ahead do not cover the newest one, and say that their clock is wrong", async () => {
  const target = document.createElement("div");
  const now = Date.now(), ahead = Date.UTC(2099, 5, 15);
  const row = (n: number, signer: string, ms: number, text: string): NativeReceived => ({ action: n.toString(16).padStart(64, "0"),
    text, certainty: "proven", presentation: { signer: signer.repeat(32), presented_ms: String(ms), reply_to: null } });
  const dated = Array.from({ length: 12 }, (_, n) => row(n + 1, "a1", ahead + n, `ahead ${n}`));
  const current = row(100, "b2", now - 60_000, "current");
  const archive = (items: NativeReceived[], more = false) => ({ items, note: null, loading: more, more, after: "1", reviewedAfter: null });
  const view = writable({ archive: archive([...dated, current]), received: [] as NativeReceived[] });
  const state = fromStore(view);
  const app = mount(NativeSavedChat, { target, props: {
    rows: [], get archive() { return state.current.archive; }, get received() { return state.current.received; },
    loaded: true, loading: false, failure: null, more: false, text: "", busy: false,
    change() {}, send() {}, refresh() {}, loadMore() {},
  } });
  const texts = () => [...target.querySelectorAll("li[id] .text")].map(node => node.textContent);
  const show = (next: ReturnType<typeof archive>, received: NativeReceived[]) => { view.set({ archive: next, received }); flushSync(); };
  try {
    flushSync();
    const opened = [...dated.map(item => item.text), "current"];
    assert.deepEqual(texts(), opened);
    for (const node of target.querySelectorAll("li[id]")) {
      const text = node.querySelector(".text")?.textContent;
      const marks = [...node.querySelectorAll(".clock-mark")];
      assert.equal(marks.length, text === "current" ? 0 : 1, `${text}`);
      assert.equal(node.querySelector(".author")?.textContent?.includes("2099"), text !== "current", "the claimed date is in plain sight");
      for (const mark of marks) {
        // The mark names the whole date and time for a screen reader.
        assert.match(mark.getAttribute("title") ?? "", /^This sender's clock looks wrong\. It says .*2099/);
        assert.equal(mark.getAttribute("aria-label"), mark.getAttribute("title"));
        assert.equal(mark.getAttribute("role"), "img");
      }
    }
    const next = row(101, "b2", now - 30_000, "next");
    show(archive([...dated, current]), [next]);
    assert.deepEqual(texts(), [...opened, "next"]);
    // A rescan drops every body and reads it again, in the order of the index.
    show(archive([], true), [next]);
    show(archive([current, dated[7]], true), [next]);
    show(archive([current, ...dated]), [next]);
    assert.deepEqual(texts(), [...opened, "next"], "a rescan moves nothing");
  } finally { await unmount(app); }
});

const post = (n: number, presented_ms: string, text: string): NativeReceived => ({ action: n.toString(16).padStart(64, "0"),
  text, certainty: "proven", presentation: { signer: "a1".repeat(32), presented_ms, reply_to: null } });

test("a time that no calendar can show falls back to the plain clock mark", async () => {
  const target = document.createElement("div");
  const app = mount(NativeSavedChat, { target, props: {
    rows: [], received: [post(1, "18446744073709551615", "wild")],
    loaded: true, loading: false, failure: null, more: false, text: "", busy: false,
    change() {}, send() {}, refresh() {}, loadMore() {},
  } });
  try {
    flushSync();
    const mark = target.querySelector(".clock-mark")!;
    assert.equal(mark.getAttribute("title"), "This sender's clock looks wrong");
    assert.equal(mark.getAttribute("aria-label"), "This sender's clock looks wrong");
    assert.equal(target.querySelector(".author .time"), null, "no date is made up");
  } finally { await unmount(app); }
});

test("leaving the chat and coming back keeps a message that is dated ahead in its place", async () => {
  const now = Date.now(), order = new NativeTimelineOrder();
  const ahead = post(1, String(now + 365 * 86_400_000), "ahead");
  const [before, next, last] = ["before", "next", "last"].map((text, n) => post(n + 2, String(now - 60_000 + n * 10_000), text));
  const visit = async (items: NativeReceived[], wanted: string[]) => {
    const target = document.createElement("div");
    const app = mount(NativeSavedChat, { target, props: {
      rows: [], archive: { items, note: null, loading: false, more: false, after: "1", wanted }, order,
      loaded: true, loading: false, failure: null, more: false, text: "", busy: false,
      change() {}, send() {}, refresh() {}, loadMore() {},
    } });
    try {
      flushSync();
      return [...target.querySelectorAll("li[id] .text")].map(node => node.textContent);
    } finally { await unmount(app); }
  };
  assert.deepEqual(await visit([ahead, before], []), ["ahead", "before"]);
  assert.deepEqual(await visit([ahead, before, next], []), ["ahead", "before", "next"]);
  // A deletion just named a row that still has to be read. That fixes no new
  // places, and it must not move the ones that are fixed.
  assert.deepEqual(await visit([ahead, before, next, last], ["0f".repeat(32)]), ["ahead", "before", "next", "last"]);
});

test("messages that the scan gave up on are announced, with a button to try again, and not before", async () => {
  const target = document.createElement("div");
  const gaps = writable<NativeArchiveGaps>({ stalls: 0, skipped: [], missing: false });
  const state = fromStore(gaps);
  const scans: boolean[] = [];
  const app = mount(NativeSavedChat, { target, props: {
    rows: [], get archive() { return { items: [post(1, "1", "readable")], note: null, loading: false, more: false, gaps: state.current }; },
    readArchive: append => scans.push(append),
    loaded: true, loading: false, failure: null, more: false, text: "", busy: false,
    change() {}, send() {}, refresh() {}, loadMore() {},
  } });
  const note = () => [...target.querySelectorAll('[role="status"]')].map(node => node.textContent)
    .filter(text => text === "Some received messages could not be loaded.").length;
  const button = () => [...target.querySelectorAll("button")].find(node => node.textContent === "Refresh received messages");
  try {
    flushSync();
    assert.deepEqual([note(), button()], [0, undefined], "a complete scan says nothing");
    const again = [{ action: "0e".repeat(32), tries: 1 }];
    for (const missing of [false, true]) {
      gaps.set({ stalls: 0, skipped: again, missing }); flushSync();
      assert.deepEqual([note(), button()], [0, undefined], "one of them is still tried again");
    }
    gaps.set({ stalls: 0, skipped: [], missing: true }); flushSync();
    assert.equal(note(), 1);
    assert.equal(target.querySelector("aside"), null, "the reader needs no diagnostics for this");
    button()!.click();
    assert.deepEqual(scans, [false], "the button asks for a new scan");
  } finally { await unmount(app); }
});

test("a scan that waits a minute says so, and its button goes on at once without losing the focus", async t => {
  t.mock.timers.enable({ apis: ["setTimeout"] });
  const target = document.createElement("div");
  document.body.append(target);
  const view = writable({ more: true, loading: false, missing: false });
  const state = fromStore(view);
  const ownRead = writable(false), busy = fromStore(ownRead);
  const reads: boolean[] = [];
  const app = mount(NativeSavedChat, { target, props: {
    rows: [], get archive() { return { items: [], note: null, loading: state.current.loading, more: state.current.more, after: null,
      gaps: { stalls: 0, skipped: [], missing: state.current.missing } }; },
    readArchive(append) { reads.push(!!append); if (!append) view.set({ more: false, loading: true, missing: false }); },
    loaded: true, loading: false, failure: null, more: false, text: "", get busy() { return busy.current; },
    change() {}, send() {}, refresh() {}, loadMore() {},
  } });
  const pass = async (seconds: number) => { for (let n = 0; n < seconds; n++) { t.mock.timers.tick(1000); await settleTimers(); } };
  const says = (text: string) => [...target.querySelectorAll('[role="status"]')].some(node => node.textContent === text);
  const button = () => [...target.querySelectorAll("button")].find(node => node.textContent === "Refresh received messages");
  try {
    flushSync();
    assert.equal(button(), undefined, "a scan that is still trying says nothing");
    await pass(10);
    assert.equal(reads.length, 3);
    assert.ok(says("Some received messages are still to come. Trying again soon."), target.textContent ?? "");
    button()!.focus();
    button()!.click(); flushSync();
    assert.ok(says("Loading received messages"));
    assert.equal(document.activeElement, button(), "the reader keeps their place");
    await pass(10);
    assert.deepEqual(reads, Array(6).fill(true), "the scan goes on instead of starting over");
    assert.ok(says("Some received messages are still to come. Trying again soon."));
    // The same button starts a new scan once this one has given up.
    view.set({ more: false, loading: false, missing: true }); flushSync();
    const pressed = button()!;
    assert.ok(says("Some received messages could not be loaded."));
    pressed.click(); flushSync();
    assert.equal(reads.at(-1), false);
    assert.ok(says("Loading received messages"));
    assert.deepEqual([button() === pressed, pressed.disabled, document.activeElement === pressed], [true, false, true]);
    // Between two pages the chat may read one of the reader's own rows.
    ownRead.set(true); flushSync();
    assert.deepEqual([pressed.disabled, document.activeElement === pressed], [false, true]);
    ownRead.set(false); flushSync();
    pressed.click(); flushSync();
    assert.equal(reads.length, 7, "a second press during the scan does nothing");
    const line = [...target.querySelectorAll('[role="status"]')].find(node => node.textContent === "Loading received messages");
    view.set({ more: false, loading: false, missing: false }); flushSync();
    assert.equal(button(), undefined);
    const list = target.querySelector<HTMLElement>(".native-saved-rows")!;
    assert.equal(document.activeElement, list, "the reader goes to the messages, not to the top of the app");
    assert.equal(line!.textContent, "Received messages loaded", "the same line says how it ended");
    list.blur();
    assert.equal(list.hasAttribute("tabindex"), false);
    await pass(6);
    assert.equal(line!.textContent, "");
  } finally { await unmount(app); target.remove(); }
});

test("a chat does not look empty while its first scan is still to come", async () => {
  const target = document.createElement("div");
  const owed = writable(true), state = fromStore(owed);
  const app = mount(NativeSavedChat, { target, props: {
    rows: [], archive: null, get archiveOwed() { return state.current; }, readArchive() {},
    loaded: true, loading: false, failure: null, more: false, text: "", busy: true,
    change() {}, send() {}, refresh() {}, loadMore() {},
  } });
  try {
    flushSync();
    assert.match(target.textContent ?? "", /Loading messages/);
    assert.doesNotMatch(target.textContent ?? "", /No messages on this device yet/);
    owed.set(false); flushSync();
    assert.match(target.textContent ?? "", /No messages on this device yet/);
  } finally { await unmount(app); }
});

test("an empty chat says that it is loading between the tries of its first scan", async () => {
  const target = document.createElement("div");
  const scan = writable({ more: true, retry: true }), state = fromStore(scan);
  const app = mount(NativeSavedChat, { target, props: {
    rows: [], get archive() { return { items: [], note: null, loading: false, ...state.current }; }, readArchive() {},
    loaded: true, loading: false, failure: null, more: false, text: "", busy: true,
    change() {}, send() {}, refresh() {}, loadMore() {},
  } });
  try {
    flushSync();
    assert.match(target.textContent ?? "", /Loading messages/);
    scan.set({ more: false, retry: false }); flushSync();
    assert.match(target.textContent ?? "", /No messages on this device yet/);
  } finally { await unmount(app); }
});

test("the refresh button reads messages that were given up again before it starts a new scan", async () => {
  const target = document.createElement("div");
  for (const named of [true, false]) {
    const reads: boolean[] = [];
    let retries = 0;
    const app = mount(NativeSavedChat, { target, props: {
      rows: [], archive: { items: [post(1, "1", "readable")], note: null, loading: false, more: false, retry: false,
        gaps: { stalls: 0, skipped: [], missing: true } },
      readArchive(append) { reads.push(!!append); },
      retryReceived() { retries++; return named; },
      loaded: true, loading: false, failure: null, more: false, text: "", busy: false,
      change() {}, send() {}, refresh() {}, loadMore() {},
    } });
    try {
      flushSync();
      [...target.querySelectorAll("button")].find(node => node.textContent === "Refresh received messages")!.click();
      flushSync();
      assert.deepEqual([retries, reads], [1, named ? [] : [false]], "a full scan is only for what has no name");
    } finally { await unmount(app); }
  }
});

test("rereads that make progress go on, and one that does not backs off", async t => {
  t.mock.timers.enable({ apis: ["setTimeout"] });
  const target = document.createElement("div");
  const skipped = (count: number) => Array.from({ length: count }, (_, n) => ({ action: n.toString(16).padStart(64, "0"), tries: 0 }));
  const gaps = writable<NativeArchiveGaps>({ stalls: 0, skipped: skipped(48), missing: false });
  const state = fromStore(gaps);
  let reads = 0, stuck = false;
  const app = mount(NativeSavedChat, { target, props: {
    rows: [], get archive() { return { items: [post(1, "1", "readable")], note: null, loading: false, more: false,
      retry: state.current.skipped.length > 0, gaps: state.current }; },
    readArchive() { reads++; if (!stuck) gaps.update(now => ({ ...now, skipped: now.skipped.slice(8) })); },
    loaded: true, loading: false, failure: null, more: false, text: "", busy: false,
    change() {}, send() {}, refresh() {}, loadMore() {},
  } });
  const pass = async (seconds: number) => { for (let n = 0; n < seconds; n++) { t.mock.timers.tick(1000); await settleTimers(); } };
  try {
    flushSync();
    await pass(20);
    assert.deepEqual([reads, state.current.skipped.length], [6, 0], "six turns without the long pause");
    // The same records fail every time, so the tries for them run out.
    stuck = true; reads = 0;
    gaps.set({ stalls: 0, skipped: skipped(5), missing: false }); flushSync();
    await pass(50);
    assert.equal(reads, 3);
  } finally { await unmount(app); }
});

test("a reread that succeeded leaves the quick tries of a later fault alone", async t => {
  t.mock.timers.enable({ apis: ["setTimeout"] });
  const target = document.createElement("div");
  const skipped = writable<{ action: string; tries: number }[]>([]);
  const state = fromStore(skipped);
  let reads = 0;
  const app = mount(NativeSavedChat, { target, props: {
    rows: [], get archive() { return { items: [post(1, "1", "readable")], note: null, loading: false, more: false,
      retry: state.current.length > 0, gaps: { stalls: 0, skipped: state.current, missing: false } }; },
    readArchive() { reads++; skipped.set([]); },
    loaded: true, loading: false, failure: null, more: false, text: "", busy: false,
    change() {}, send() {}, refresh() {}, loadMore() {},
  } });
  try {
    for (let fault = 1; fault <= 5; fault++) {
      skipped.set([{ action: "0e".repeat(32), tries: 0 }]); flushSync();
      t.mock.timers.tick(200); await settleTimers();
      assert.equal(reads, fault, `fault ${fault} is read again at once`);
    }
  } finally { await unmount(app); }
});

test("the reader hears about one unreadable record within seconds, but not because of a busy one", async t => {
  t.mock.timers.enable({ apis: ["setTimeout"] });
  for (const busy of [false, true]) {
    const target = document.createElement("div");
    const action = "0e".repeat(32);
    const gaps = writable<NativeArchiveGaps>({ stalls: 0, skipped: [{ action, tries: 0 }], missing: false });
    const state = fromStore(gaps);
    let reads = 0;
    const app = mount(NativeSavedChat, { target, props: {
      rows: [], get archive() { return { items: [post(1, "1", "readable")], note: null, loading: false, more: false,
        retry: state.current.skipped.length > 0, gaps: state.current }; },
      // App's own rule for a reread, without the command behind it.
      readArchive() {
        reads++;
        gaps.update(now => nativeArchiveGaps(now, null, { covered: [], failed: busy ? [] : [action], incomplete: !busy, blocked: busy }).gaps);
      },
      loaded: true, loading: false, failure: null, more: false, text: "", busy: false,
      change() {}, send() {}, refresh() {}, loadMore() {},
    } });
    const told = () => target.textContent?.includes("Some received messages could not be loaded.");
    try {
      flushSync();
      assert.equal(told(), false);
      for (let second = 0; second < 10; second++) { t.mock.timers.tick(1000); await settleTimers(); }
      assert.deepEqual([told(), reads], [!busy, 3], `busy ${busy}`);
    } finally { await unmount(app); }
  }
});

test("an approved list that cannot be read stops holding a message dated ahead at the end", async () => {
  const target = document.createElement("div");
  const now = Date.now(), ahead = post(1, String(now + 365 * 86_400_000), "ahead");
  const current = { ...post(2, String(now - 60_000), "current") }, next = post(3, String(now - 30_000), "next");
  // App shows the scan as running for as long as the approved list has a cursor.
  const view = writable({ more: true, received: [] as NativeReceived[] });
  const state = fromStore(view);
  const app = mount(NativeSavedChat, { target, props: {
    rows: [], get archive() { return { items: [ahead, current], note: null, loading: false, more: state.current.more, after: "1",
      gaps: { stalls: 0, skipped: [], missing: !state.current.more } }; },
    get received() { return state.current.received; },
    loaded: true, loading: false, failure: null, more: false, text: "", busy: false,
    change() {}, send() {}, refresh() {}, loadMore() {},
  } });
  const texts = () => [...target.querySelectorAll("li[id] .text")].map(node => node.textContent);
  try {
    flushSync();
    assert.deepEqual(texts(), ["ahead", "current"]);
    view.set({ more: false, received: [] }); flushSync();
    view.set({ more: false, received: [next] }); flushSync();
    assert.deepEqual(texts(), ["ahead", "current", "next"], "its place is fixed once the scan gives up");
  } finally { await unmount(app); }
});

test("a chat in which no saved message could be loaded does not say that there are none", async () => {
  const target = document.createElement("div");
  const gaps = writable<NativeArchiveGaps>({ stalls: 0, skipped: [], missing: true });
  const state = fromStore(gaps);
  const waiting = writable({ unsettled: false, atCapacity: false }), save = fromStore(waiting);
  const app = mount(NativeSavedChat, { target, props: {
    rows: [], get archive() { return { items: [], note: null, loading: false, more: false, retry: false, gaps: state.current, ...save.current }; },
    readArchive() {},
    loaded: true, loading: false, failure: null, more: false, text: "", busy: false,
    change() {}, send() {}, refresh() {}, loadMore() {},
  } });
  try {
    flushSync();
    assert.match(target.textContent ?? "", /Some received messages could not be loaded\./);
    assert.match(target.textContent ?? "", /Refresh received messages/);
    assert.doesNotMatch(target.textContent ?? "", /No messages on this device yet/);
    gaps.set({ stalls: 0, skipped: [], missing: false });
    // Its only message has a change that is not saved yet.
    for (const atCapacity of [false, true]) {
      waiting.set({ unsettled: true, atCapacity }); flushSync();
      assert.match(target.textContent ?? "", atCapacity ? /Received history is full/ : /waiting to be saved/);
      assert.doesNotMatch(target.textContent ?? "", /No messages on this device yet/);
    }
    waiting.set({ unsettled: false, atCapacity: false }); flushSync();
    assert.match(target.textContent ?? "", /No messages on this device yet/, "a chat that really is empty still says so");
  } finally { await unmount(app); }
});

test("a message with a queued change cannot be edited or deleted until that change has landed", async () => {
  const target = document.createElement("div");
  const action = "19".repeat(32), other = "1a".repeat(32);
  const item = (revision: string, text: string) => ({ scanning: false, item: { revision, text, status: "submitted" as const } });
  const view = writable({ changing: [action], own: { [action]: item(action, "Before"), [other]: item(other, "Another") } });
  const state = fromStore(view);
  const app = mount(NativeSavedChat, { target, props: {
    rows: [ownRow(action), ownRow(other)], get own() { return state.current.own; }, get changing() { return state.current.changing; },
    mutate: () => true, loaded: true, loading: false, failure: null, more: false, text: "", busy: false,
    change() {}, send() {}, refresh() {}, loadMore() {},
  } });
  const controls = (id: string) => ["Edit", "Delete"].map(label =>
    target.querySelector<HTMLButtonElement>(`#native-message-${id} [aria-label="${label}"]`)!);
  try {
    flushSync();
    for (const control of controls(action)) {
      assert.equal(control.disabled, true);
      assert.equal(control.title, "Wait for the last change to be saved");
      control.click(); flushSync();
      assert.equal(target.querySelector(".msg-edit"), null, "no text can be typed that the first edit would throw away");
    }
    assert.ok(controls(other).every(control => !control.disabled), "other messages are not affected");
    // The first edit has landed. A leftover request for the old revision is refused
    // for good, so it must not keep the reader from changing the message again.
    view.set({ changing: [action], own: { [action]: item("1b".repeat(32), "First edit"), [other]: item(other, "Another") } }); flushSync();
    assert.ok(controls(action).every(control => !control.disabled));
    controls(action)[0].click(); flushSync();
    assert.equal(target.querySelector<HTMLTextAreaElement>(".msg-edit textarea")?.value, "First edit");
  } finally { await unmount(app); }
});

test("a scan that keeps failing gives the earlier messages button back", async t => {
  t.mock.timers.enable({ apis: ["setTimeout"] });
  const target = document.createElement("div");
  let reads = 0, earlierReads = 0;
  const app = mount(NativeSavedChat, { target, props: {
    rows: [], received: [{ action: "1e".repeat(32), text: "Newest", certainty: "proven" }],
    archive: { items: [], note: null, loading: false, more: true, retry: true, after: "1", reviewedAfter: null },
    earlier: true, readArchive() { reads++; }, readEarlier() { earlierReads++; },
    loaded: true, loading: false, failure: null, more: false, text: "", busy: false,
    change() {}, send() {}, refresh() {}, loadMore() {},
  } });
  const label = () => target.querySelector(".message-window-edge button")?.textContent;
  const pass = async (ms: number) => { t.mock.timers.tick(ms); await settleTimers(); };
  try {
    flushSync();
    assert.equal(label(), "Loading older messages");
    for (const delay of [160, 800, 3200]) await pass(delay);
    assert.equal(reads, 3);
    assert.equal(label(), "Earlier messages");
    target.querySelector<HTMLButtonElement>(".message-window-edge button")!.click();
    flushSync();
    // The press renews the scan first. When that fails too, it is still honoured.
    for (const delay of [160, 800, 3200]) await pass(delay);
    assert.deepEqual([reads, earlierReads], [6, 0]);
    await pass(16);
    assert.equal(earlierReads, 1, "the reader can ask again");
  } finally { await unmount(app); }
});

test("the native reply control selects and clears the displayed action", async () => {
  const target = document.createElement("div");
  document.body.append(target);
  const action = "73".repeat(32);
  const selected: (string | null)[] = [];
  const app = mount(NativeSavedChat, { target, props: {
    rows: [], received: [{ action, text: "The exact parent", certainty: "provisional" }],
    loading: false, loaded: true, failure: null, more: false, text: "The reply", busy: false,
    send: () => {}, refresh: () => {}, loadMore: () => {}, change: () => {},
    replyTo: action, reply: value => selected.push(value),
  } });
  flushSync();
  assert.match(target.textContent ?? "", /Replying to The exact parent/);
  const buttons = [...target.querySelectorAll("button")];
  buttons.find(button => button.getAttribute("aria-label") === "Reply")!.click();
  buttons.find(button => button.textContent === "Cancel reply")!.click();
  assert.deepEqual(selected, [action, null]);
  await unmount(app);
  target.remove();
});

test("missing visible bodies yield briefly between serial reads and back off on a failed read", async t => {
  t.mock.timers.enable({ apis: ["setTimeout"] });
  const rows: NativeOriginal[] = ["31", "32"].map((id, i) => ({
    action: id.repeat(32), ordinal: String(i), signer: "33".repeat(32), channel: "1", presented_ms: String(i),
    status: "submitted", body: { kind: "create", text: "Unselected original", reply_to: null },
  }));
  const store = writable<Record<string, NativeOwnMessage>>({}), own = fromStore(store);
  const target = document.createElement("div"), reads: string[] = [];
  let release!: () => void;
  const first = new Promise<void>(resolve => { release = resolve; });
  const app = mount(NativeSavedChat, { target, props: {
    rows, get own() { return own.current; }, loading: false, loaded: true, failure: null, more: false, text: "", busy: false,
    async readOwn(action) {
      reads.push(action);
      if (reads.length === 1) await first;
      if (reads.length === 2) return; // no projection, as on Busy
      store.update(old => ({ ...old, [action]: { scanning: false, item: { revision: action, text: "Selected", status: "submitted" } } }));
    },
    change() {}, send() {}, refresh() {}, loadMore() {},
  } });
  const advance = async (ms: number) => { t.mock.timers.tick(ms); await tick(); await tick(); flushSync(); };
  try {
    flushSync();
    await advance(15);
    assert.equal(reads.length, 0);
    await advance(1);
    assert.deepEqual(reads, [rows[0].action]);
    await advance(1000);
    assert.equal(reads.length, 1, "never start a second read while the first one is pending");
    release();
    await advance(0);
    await advance(16);
    assert.deepEqual(reads, rows.map(row => row.action));
    assert.doesNotMatch(target.textContent!, /Unselected/);
    await advance(799);
    assert.equal(reads.length, 2);
    await advance(1);
    assert.equal(reads[2], rows[1].action);
    assert.equal(target.querySelectorAll(".own-message .text").length, 2);
  } finally { release(); await unmount(app); }
});

test("visible revisions finish the native single-target scan before switching rows", async t => {
  t.mock.timers.enable({ apis: ["setTimeout"] });
  const target = document.createElement("div");
  const rows: NativeOriginal[] = ["71", "72"].map((id, i) => ({
    action:id.repeat(32), ordinal:String(i), signer:"73".repeat(32), channel:"1", presented_ms:String(i),
    status:"pending", body:{kind:"create", text:"Never display a superseded original", reply_to:null},
  }));
  const store = writable<Record<string, NativeOwnMessage>>({});
  const own = fromStore(store);
  const reads: string[] = [];
  let last = "", count = 0;
  const app = mount(NativeSavedChat, {target, props:{
    rows, get own() {return own.current;}, loading:false, loaded:true, failure:null, more:false, busy:false, text:"",
    readOwn(action) {
      count = action === last ? count + 1 : 1;
      last = action; reads.push(action);
      store.update(old => ({...old, [action]: count < 4 ? {scanning:true, item:null}
        : {scanning:false, item:{revision:action, status:"pending", text:"Selected body"}}}));
    },
    send(){}, change(){}, refresh(){}, loadMore(){},
  }});
  flushSync();
  for (let turn = 0; turn < 8; turn++) {
    t.mock.timers.tick(4000); await Promise.resolve(); flushSync();
  }
  assert.deepEqual(reads, rows.flatMap(row => Array(4).fill(row.action)));
  assert.doesNotMatch(target.textContent ?? "", /superseded/);
  await unmount(app);
});

/** Two readable rows whose ticks are being read again. Native keeps one scan, so
 * a read of the other row starts it over. `answer` gives what App then stores. */
function recheckTwo(answer: (action: string, pages: number, shown: NativeOwnMessage) => NativeOwnMessage, paging = {}) {
  const all = ["74", "75"].map(id => ownRow(id.repeat(32)));
  const rows = writable(all), rowState = fromStore(rows);
  const own = writable<Record<string, NativeOwnMessage>>(Object.fromEntries(all.map(row => [row.action,
    { scanning: false, item: { revision: row.action, text: "Readable", status: "pending" }, refreshPending: true }])));
  const ownState = fromStore(own);
  const reads: string[] = [];
  let scan = { action: "", pages: 0 };
  const target = document.createElement("div");
  const app = mount(NativeSavedChat, { target, props: {
    get rows() { return rowState.current; }, get own() { return ownState.current; },
    readOwn(action) {
      reads.push(action);
      scan = { action, pages: scan.action === action ? scan.pages + 1 : 1 };
      own.update(old => ({ ...old, [action]: answer(action, scan.pages, old[action]) }));
    },
    loading: false, loaded: true, failure: null, more: false, busy: false, text: "",
    send() {}, refresh() {}, loadMore() {}, change() {}, ...paging,
  } });
  flushSync();
  const texts = () => [...target.querySelectorAll(".own-message .text")].map(node => node.textContent);
  const ticks = () => [...target.querySelectorAll(".own-message .dtick")].map(node => node.getAttribute("title"));
  return { a: all[0].action, b: all[1].action, rows, reads, texts, ticks, target, app };
}
const sent = (action: string): NativeOwnMessage =>
  ({ scanning: false, item: { revision: action, text: "Readable", status: "submitted" } });
const unfinishedScan = (shown: NativeOwnMessage): NativeOwnMessage => ({ ...shown, refreshPending: true, partial: true });

test("readable rows finish one native scan before the next one starts, and never lose their text", async t => {
  t.mock.timers.enable({ apis: ["setTimeout"] });
  const { a, b, reads, texts, ticks, app } = recheckTwo((action, pages, shown) =>
    pages < 4 ? unfinishedScan(shown) : sent(action));
  try {
    for (let turn = 0; turn < 10; turn++) {
      t.mock.timers.tick(4000); await settleTimers();
      assert.deepEqual(texts(), ["Readable", "Readable"]);
    }
    assert.deepEqual(reads, [a, a, a, a, b, b, b, b]);
    assert.ok(ticks().every(tip => tip === "Sent from this device. Peer receipt is unconfirmed."), "both ticks settle");
  } finally { await unmount(app); }
});

test("a page of older messages between two turns does not end a native scan", async t => {
  t.mock.timers.enable({ apis: ["setTimeout"] });
  let pages = 0;
  const { a, b, reads, target, app } = recheckTwo((action, turns, shown) => turns < 6 ? unfinishedScan(shown) : sent(action),
    { earlier: true, readEarlier() { pages++; } });
  const turns = async (count: number) => {
    for (let n = 0; n < count; n++) { t.mock.timers.tick(4000); await settleTimers(); }
  };
  try {
    await turns(3);
    assert.deepEqual(reads, [a, a, a]);
    target.querySelector(".native-saved-rows")!.dispatchEvent(new w.WheelEvent("wheel", { deltaY: -24, bubbles: true }));
    flushSync();
    await turns(14);
    assert.equal(pages, 1);
    assert.deepEqual(reads, [...Array(6).fill(a), ...Array(6).fill(b)]);
  } finally { await unmount(app); }
});

for (const end of ["fails", "is removed", "leaves the screen", "never ends"]) {
  test(`a readable row whose scan ${end} gives the next row its turn`, async t => {
    t.mock.timers.enable({ apis: ["setTimeout"] });
    const globals = globalThis as { IntersectionObserver?: unknown };
    const previous = globals.IntersectionObserver;
    type Report = (entries: { isIntersecting: boolean }[]) => void;
    const observers = new Map<string, Report>();
    globals.IntersectionObserver = class {
      #report: Report;
      constructor(report: Report) { this.#report = report; }
      observe(node: Element) { observers.set(node.id, this.#report); this.#report([{ isIntersecting: true }]); }
      disconnect() {}
    };
    const { a, b, rows, reads, app } = recheckTwo((action, pages, shown) => {
      if (reads[0] !== action) return sent(action);
      // App keeps a row that failed marked for another read, but takes its precedence away.
      return end === "fails" && pages === 2 ? { scanning: false, item: shown.item, refreshPending: true } : unfinishedScan(shown);
    });
    const turn = async () => { t.mock.timers.tick(4000); await settleTimers(); };
    try {
      await turn();
      assert.deepEqual(reads, [a]);
      if (end === "is removed") rows.update(all => all.filter(row => row.action !== a));
      if (end === "leaves the screen") observers.get("native-message-" + a)!([{ isIntersecting: false }]);
      flushSync();
      for (let turns = 0; turns < 40 && !reads.includes(b); turns++) await turn();
      const own = end === "never ends" ? 32 : end === "fails" ? 2 : 1;
      assert.deepEqual(reads, [...Array(own).fill(a), b]);
    } finally { globals.IntersectionObserver = previous; await unmount(app); }
  });
}

test("signed timestamps interleave local and received posts and Enter respects Shift and IME", async () => {
  const target = document.createElement("div");
  const action = "77".repeat(32);
  const rows: NativeOriginal[] = [{action, ordinal:"1", signer:"22".repeat(32), channel:"1",
    presented_ms:"20", status:"pending", body:{kind:"create",text:"Local",reply_to:null}}];
  let sends=0;
  const app=mount(NativeSavedChat, {target, props:{
    rows, own:{[action]:{scanning:false,item:{revision:action,status:"pending",text:"Local"}}},
    received:[{action:"aa".repeat(32), text:"Earlier", certainty:"proven",
      presentation:{signer:"98".repeat(32),presented_ms:"10",reply_to:null}}],
    loading:false, loaded:true, failure:null, more:false, busy:false, text:"Hello", send(){sends++;}, change(){}, refresh(){}, loadMore(){},
  }});
  flushSync();
  assert.deepEqual([...target.querySelectorAll(".m-body .text")].map(el=>el.textContent),["Earlier","Local"]);
  const field=target.querySelector("textarea")!;
  for(const options of [{shiftKey:true},{isComposing:true},{repeat:true},{}]) {
    field.dispatchEvent(new w.KeyboardEvent("keydown",{bubbles:true,cancelable:true,key:"Enter",...options}));
  }
  assert.equal(sends,1);
  await unmount(app);
});

test("the composer accepts a press while a history worker owns the read", async () => {
  const target = document.createElement("div");
  let sends = 0;
  const app = mount(NativeSavedChat, { target, props: {
    rows: [], loading: true, loaded: false, failure: null, more: false, text: "Send while reading",
    busy: true, composerBusy: false, send() { sends++; }, change() {}, refresh() {}, loadMore() {},
  } });
  flushSync();
  const form = target.querySelector<HTMLFormElement>('form[aria-label="Compose message"]')!;
  assert.equal(form.getAttribute("aria-busy"), "false");
  assert.equal(form.querySelector<HTMLButtonElement>('button[type="submit"]')!.disabled, false);
  form.dispatchEvent(new Event("submit", { bubbles: true, cancelable: true }));
  assert.equal(sends, 1);
  await unmount(app);
});

test("a queued scroll from the detached timeline cannot start a history read", async t => {
  const target = document.createElement("div");
  let reads = 0;
  const add = w.HTMLUListElement.prototype.addEventListener;
  let scroll: EventListener | null = null;
  t.mock.method(w.HTMLUListElement.prototype, "addEventListener", function (this: HTMLUListElement, type: string, listener: EventListener, options: AddEventListenerOptions) {
    if (type === "scroll") scroll = listener;
    return add.call(this, type, listener, options);
  });
  const app = mount(NativeSavedChat, {target, props: {
    rows:[], loaded:true, loading:false, failure:null, more:false, earlier:true, busy:false, text:"",
    readEarlier(){reads++;}, refresh(){}, loadMore(){}, change(){}, send(){},
  }});
  flushSync();
  const list = target.querySelector("ul")!;
  await unmount(app);
  const event = new w.Event("scroll");
  Object.defineProperty(event, "currentTarget", {value:list, configurable:true});
  assert.ok(scroll, "captured the real Svelte scroll listener");
  (scroll as EventListener).call(list, event);
  assert.equal(reads, 0);
});

test("an upward scroll at the history edge loads the preceding window once per gesture", async t => {
  t.mock.timers.enable({apis:["setTimeout"]});
  const target = document.createElement("div");
  const own: NativeOriginal = {
    ordinal: "120", action: "74".repeat(32), signer: "75".repeat(32), channel: "1", presented_ms: "1",
    status: "submitted", body: { kind: "create", text: "Local message", reply_to: null },
  };
  const peerAction = "73".repeat(32);
  let reads = 0;
  const app = mount(NativeSavedChat, {target, props: {
    // An already anchored local message isolates explicit scroll paging from sparse recovery.
    rows: [own], own: { [own.action]: { scanning: false, item: { revision: own.action, text: "Local message", status: "submitted" } } },
    received: [{action:peerAction, text:"Here", certainty:"proven"}],
    earlier:true, ownStart:"120", ownEnd:"240", loaded:true, loading:false, failure:null,
    more:false, busy:false, text:"", readEarlier(){reads++;}, refresh(){}, change(){}, send(){}, loadMore(){}, reply(){},
  }});
  flushSync();
  const list = target.querySelector("ul")!;
  list.scrollTop = 150;
  list.dispatchEvent(new Event("scroll"));
  target.querySelector(`#native-message-${peerAction} button[aria-label="Reply"]`)!.dispatchEvent(new w.MouseEvent("pointerdown", {bubbles:true}));
  list.scrollTop = 0;
  list.dispatchEvent(new Event("scroll"));
  flushSync();
  t.mock.timers.tick(5000);
  assert.equal(reads, 0);
  list.dispatchEvent(new w.WheelEvent("wheel",{deltaY:-24,bubbles:true}));
  flushSync();
  t.mock.timers.tick(16); // explicit navigation gets the same short yield as an empty visible row
  await Promise.resolve();
  flushSync();
  assert.equal(reads, 1);
  list.dispatchEvent(new Event("scroll"));
  t.mock.timers.tick(60000);
  assert.equal(reads, 1);
  await unmount(app);
});

test("paging forward keeps the last visible message at its reading position through far-end eviction", async t => {
  t.mock.timers.enable({apis:["setTimeout"]});
  const target = document.createElement("div");
  const page = writable(0);
  const start = fromStore(page);
  const all = Array.from({length:384}, (_, index) => ({
    action:(index + 1).toString(16).padStart(64, "0"), text:String(index), certainty:"proven" as const,
    presentation:{signer:"12".repeat(32), presented_ms:String(index), reply_to:null},
  }));
  const app = mount(NativeSavedChat, {target, props: {
    rows:[], get received(){return all.slice(start.current, start.current + 256);},
    get more(){return start.current === 0;}, loaded:true, loading:false, failure:null, busy:false, text:"",
    loadMore(){page.set(128);}, refresh(){}, change(){}, send(){},
  }});
  flushSync();
  await Promise.resolve();
  const list = target.querySelector("ul")!;
  Object.defineProperties(list, {scrollHeight:{value:2560}, clientHeight:{value:100}});
  list.getBoundingClientRect = () => ({top:0, bottom:100}) as DOMRect;
  for (const [i, el] of [...list.querySelectorAll("li[id]")].entries()) {
    el.getBoundingClientRect = () => {
      const top = (i - start.current) * 10 - list.scrollTop;
      return {top, bottom:top + 10} as DOMRect;
    };
  }
  list.scrollTop = 2460;
  list.dispatchEvent(new Event("scroll"));
  const last = list.querySelectorAll("li[id]")[255];
  assert.equal(last.getBoundingClientRect().top, 90);
  list.dispatchEvent(new w.WheelEvent("wheel", {deltaY:10, bubbles:true}));
  flushSync(); t.mock.timers.tick(160);
  for (let turn = 0; turn < 6; turn++) { await Promise.resolve(); flushSync(); }
  assert.equal(start.current, 128);
  assert.equal(list.contains(last), true);
  assert.equal(last.getBoundingClientRect().top, 90);
  await unmount(app);
});

test("an edit-only tail searches backward automatically without cycling forward", async t => {
  t.mock.timers.enable({apis:["setTimeout"]});
  const target=document.createElement("div");
  const original: NativeOriginal = {ordinal:"0", action:"81".repeat(32), signer:"82".repeat(32), channel:"1", presented_ms:"1",
    status:"pending", body:{kind:"create",text:"Original body",reply_to:null}};
  const edit: NativeOriginal = {...original,ordinal:"180",action:"84".repeat(32),body:{kind:"edit",create:original.action,text:"Edited body"}};
  const store=writable({start:"61",rows:[edit],more:false});
  const windowState=fromStore(store);
  let pages=0, forwards=0;
  const app=mount(NativeSavedChat,{target,props:{
    get rows(){return windowState.current.rows;}, get ownStart(){return windowState.current.start;},
    own:{[original.action]:{scanning:false,item:{revision:edit.action,text:"Latest edit",status:"pending"}}},
    get more(){return windowState.current.more;}, earlier:true, loaded:true, loading:false, failure:null,
    busy:false,text:"", send(){},change(){},refresh(){},loadMore(){forwards++;},
    readEarlier(){pages++;store.set({start:"0",rows:[original],more:true});},
  }});
  flushSync();t.mock.timers.tick(160);await Promise.resolve();flushSync();
  assert.equal(pages,1);
  assert.equal(target.querySelector(".m-body .text")?.textContent,"Latest edit");
  for (let turn=0; turn<4; turn++) {
    t.mock.timers.tick(60000); await Promise.resolve(); flushSync();
  }
  assert.equal(forwards,0);
  [...target.querySelectorAll("button")].find(button => button.textContent === "Newer messages")!.click();
  flushSync(); t.mock.timers.tick(160); await Promise.resolve(); flushSync();
  assert.equal(forwards,1);
  await unmount(app);
});

for (const peerTiming of ["is already visible", "appears from archive during the sparse timer"] as const) {
  test(`an edit-only own tail recovers its selected message when a peer row ${peerTiming}`, async t => {
    t.mock.timers.enable({ apis: ["setTimeout"] });
    const target = document.createElement("div");
    const create: NativeOriginal = {
      ordinal: "0", action: "81".repeat(32), signer: "82".repeat(32), channel: "1", presented_ms: "1",
      status: "submitted", body: { kind: "create", text: "Unselected original", reply_to: null },
    };
    const edits: NativeOriginal[] = Array.from({ length: 8 }, (_, index) => ({
      ...create, action: (90 + index).toString(16).repeat(32), ordinal: String(index + 1),
      body: { kind: "edit", create: create.action, text: "Unselected edit" },
    }));
    const peer: NativeReceived = { action: "b0".repeat(32), text: "Verified peer message", certainty: "proven" };
    const start = writable("1"), projection = writable<Record<string, NativeOwnMessage>>({});
    const archive = writable<NativeReceived[]>([]);
    const cursor = fromStore(start), own = fromStore(projection), archived = fromStore(archive);
    const reads: boolean[] = [], selections: string[] = [];
    const app = mount(NativeSavedChat, { target, props: {
      get rows() { return cursor.current === "0" ? [create, ...edits] : edits; },
      get ownStart() { return cursor.current; }, ownEnd: "9",
      get earlier() { return cursor.current !== "0"; },
      get own() { return own.current; },
      received: peerTiming === "is already visible" ? [peer] : [],
      get archive() { return { items: archived.current, note: null, loading: false, more: false }; },
      loading: false, loaded: true, failure: null, more: false, text: "", busy: false,
      send() {}, refresh() {}, loadMore() {}, change() {},
      readEarlier(background = false) { reads.push(background); start.set("0"); },
      readOwn(action) { selections.push(action); },
    } });
    const advance = async (ms: number) => {
      t.mock.timers.tick(ms);
      await tick(); await tick(); flushSync();
    };
    try {
      flushSync();
      await advance(15);
      assert.deepEqual(reads, []);
      if (peerTiming !== "is already visible") {
        assert.doesNotMatch(target.textContent ?? "", /Verified peer message/);
        archive.set([peer]); flushSync();
      }
      assert.match(target.textContent ?? "", /Verified peer message/);
      await advance(peerTiming === "is already visible" ? 1 : 16);
      assert.deepEqual(reads, [true]);
      assert.match(target.textContent ?? "", /Loading message…/);
      assert.doesNotMatch(target.textContent ?? "", /Unselected (original|edit)/);
      await advance(160);
      assert.deepEqual(selections, [create.action]);
      projection.set({ [create.action]: { scanning: false, item: {
        revision: edits[7].action, text: "Selected edited message", status: "submitted",
      } } });
      flushSync();
      assert.equal(target.querySelector(".own-message .text")?.textContent, "Selected edited message");
      assert.match(target.textContent ?? "", /Verified peer message/);
      assert.doesNotMatch(target.textContent ?? "", /Unselected (original|edit)/);
      await advance(120_000);
      assert.deepEqual(reads, [true], "ordinal zero ends automatic earlier reads");
    } finally { await unmount(app); }
  });
}

test("a 2,048-operation sparse search yields to interactive work and stops at its snapshot budget", async t => {
  t.mock.timers.enable({ apis: ["setTimeout"] });
  const target = document.createElement("div");
  const state = writable({ start: 4096, visible: true, busy: false });
  const selected = fromStore(state);
  const reads: boolean[] = [];
  const app = mount(NativeSavedChat, { target, props: {
    rows: [], get ownStart() { return String(selected.current.start); }, ownEnd: "4104",
    get documentVisible() { return selected.current.visible; }, get busy() { return selected.current.busy; },
    earlier: true, loaded: true, loading: false, failure: null, more: false, text: "",
    send() {}, change() {}, refresh() {}, loadMore() {},
    readEarlier(background = false) {
      reads.push(background);
      state.update(view => ({ ...view, start: view.start - 8 }));
    },
  } });
  const advance = async (ms: number) => {
    t.mock.timers.tick(ms);
    await tick(); await tick(); flushSync();
  };
  try {
    flushSync();
    await advance(15);
    assert.deepEqual(reads, [], "a sparse page never schedules at zero delay");
    await advance(1);
    assert.deepEqual(reads, [true]);
    state.update(view => ({ ...view, visible: false })); flushSync();
    await advance(60_000);
    assert.deepEqual(reads, [true], "a hidden window pauses the already scheduled scan");
    state.update(view => ({ ...view, visible: true, busy: true })); flushSync();
    await advance(1_000);
    assert.deepEqual(reads, [true], "a foreground operation has the next turn");
    state.update(view => ({ ...view, busy: false })); flushSync();
    [...target.querySelectorAll("button")].find(button => button.textContent === "Earlier messages")!.click();
    flushSync();
    await advance(15);
    assert.deepEqual(reads, [true], "the explicit page still yields before its 16 ms turn");
    await advance(1);
    assert.deepEqual(reads, [true, false], "an explicit earlier request replaces the scheduled background turn");

    for (let turn = 0; turn < 3; turn++) await advance(16);
    assert.equal(reads.length, 5);
    await advance(49);
    assert.equal(reads.length, 5, "a long traversal backs off across advancing pages");
    await advance(1);
    for (let turn = 5; turn < 256; turn++) await advance(200);
    assert.equal(reads.filter(Boolean).length, 256);
    assert.equal(selected.current.start, 2040);
    window.dispatchEvent(new Event("focus")); flushSync();
    await advance(120_000);
    assert.equal(reads.length, 257, "focus and quiet retries cannot replenish the same snapshot");
  } finally { await unmount(app); }
});

test("own message controls use the selected revision and hide original and deleted bodies", async () => {
  const target = document.createElement("div");
  document.body.append(target);
  const action = "24".repeat(32), revision = "25".repeat(32), deleted = "26".repeat(32);
  const rows: NativeOriginal[] = [action, deleted].map((action, ordinal) => ({
    action, ordinal: String(ordinal), signer: "93".repeat(32), channel: "1", presented_ms: "3", status: "pending",
    body: { kind: "create", text: `Historical body ${ordinal}`, reply_to: null },
  }));
  const changes: [string, string, string | null][] = [];
  const app = mount(NativeSavedChat, { target, props: {
    rows, own: { [action]: { scanning: false, item: { revision, text: "Selected edit", status: "pending" } },
      [deleted]: { scanning: false, item: null } },
    loading: false, loaded: true, failure: null, more: false, text: "", busy: false,
    send: () => {}, refresh: () => {}, loadMore: () => {}, change: () => {}, mutate: (...change) => changes.push(change),
  } });
  flushSync();
  assert.match(target.textContent ?? "", /Selected edit/);
  assert.doesNotMatch(target.textContent ?? "", /Historical body/);
  assert.equal(target.querySelectorAll(".own-message").length, 1);
  const click = (label: string) => {
    [...target.querySelectorAll("button")].find(button => (button.getAttribute("aria-label") ?? button.textContent) === label)!.click();
    flushSync();
  };
  const submit = () => {
    target.querySelector(".msg-edit")!.dispatchEvent(new Event("submit", { bubbles: true, cancelable: true }));
    flushSync();
  };
  click("Edit");
  const edit = target.querySelector<HTMLTextAreaElement>(".msg-edit textarea")!;
  assert.equal(edit.value, "Selected edit");
  edit.value = "Next edit";
  edit.dispatchEvent(new Event("input", { bubbles: true }));
  submit();
  click("Delete");
  assert.match(target.textContent ?? "", /Delete this message/);
  submit();
  assert.deepEqual(changes, [[action, revision, "Next edit"], [action, revision, null]]);
  await unmount(app);
  target.remove();
});

test("a visible pending tick rechecks its native selection while keeping the message readable", async t => {
  t.mock.timers.enable({apis:["setTimeout"]});
  const action = "de".repeat(32);
  const row: NativeOriginal = {action, ordinal:"0", channel:"3", signer:"ab".repeat(32), presented_ms:"0",
    status:"pending",body:{kind:"create",text:"original",reply_to:null}};
  const own = writable<Record<string, NativeOwnMessage>>({[action]: {refreshPending:true, scanning:false,
    item:{revision:action, text:"visible text", status:"pending"}}});
  const state = fromStore(own);
  const calls: string[] = [];
  const target = document.createElement("div"); document.body.append(target);
  const app = mount(NativeSavedChat, {target, props:{
    rows:[row], get own(){return state.current;}, readOwn(key) { calls.push(key);
      own.set({[action]:{scanning:false,item:{revision:action,text:"visible text",status:calls.length === 4 ? "submitted" : "pending"}}}); },
    loading:false,loaded:true,failure:null,more:false,text:"",busy:false,send(){},refresh(){},loadMore(){},change(){},
  }});
  flushSync();
  assert.equal(target.querySelector(".text")?.textContent, "visible text");
  for (let i = 0; i < 4; i++) {
    if (i) { own.update(rows => ({[action]:{...rows[action],refreshPending:true}})); flushSync(); }
    t.mock.timers.tick(159);
    assert.equal(calls.length, i, "a readable pending tick keeps its background delay");
    t.mock.timers.tick(1);
    for (let n=0; n<5; n++) await Promise.resolve();
    flushSync();
    assert.equal(calls.length,i+1);
  }
  assert.match(target.querySelector(".dtick")?.getAttribute("title") ?? "", /Sent from this device/);
  t.mock.timers.tick(3200); await Promise.resolve(); flushSync();
  assert.deepEqual(calls,Array(4).fill(action));
  await unmount(app); target.remove();
});

test("a mounted press shows an immediate provisional echo, preserves spoilers and yields only to its own selected action", async () => {
  type View = {rows:NativeOriginal[];own:Record<string, NativeOwnMessage>};
  const data=writable<View>({rows:[],own:{}}), current=fromStore(data);
  const target=document.createElement("div"); document.body.append(target);
  const app=mount(NativeSavedChat,{target,props:{ get rows(){return current.current.rows;},get own(){return current.current.own;},
    readOwn(){},loaded:true,loading:false,failure:null,more:false,text:"",busy:false,send(){},refresh(){},loadMore(){},change(){} }});
  const tokens=["aa".repeat(32),"bb".repeat(32)], action="cc".repeat(32);
  const body="Hi ||hidden words|| <img src=x> [file](cid:" + action + ")";
  const first={ordinal:"0",action,signer:"ee".repeat(32),channel:"1",presented_ms:"1",status:"pending",
    body:{kind:"create",text:body,reply_to:null}} satisfies NativeOriginal;
  app.startEcho(tokens[0],body); app.startEcho(tokens[1],body); flushSync();
  const echoRows=()=>[...target.querySelectorAll(".outgoing-echo")];
  assert.equal(echoRows().length,2);
  assert.equal(echoRows()[0].querySelector(".dtick")?.textContent,"~");
  assert.equal(echoRows()[0].querySelector(".dtick")?.getAttribute("aria-label"), "Saving on this device…");
  assert.match(echoRows()[0].textContent??"",/Hidden text/);
  assert.doesNotMatch(echoRows()[0].textContent??"",/hidden words/);
  assert.equal(echoRows()[0].querySelector("img,button,a,[data-native-file]"),null);
  assert.doesNotMatch(target.textContent??"",/No messages on this device/);
  app.finishEcho(tokens[0],action); data.set({rows:[first],own:{}}); flushSync();
  assert.equal(echoRows()[0].querySelector(".dtick")?.textContent, "✓");
  assert.equal(echoRows()[0].querySelector(".dtick")?.getAttribute("aria-label"), "Saved on this device. Loading the message.");
  assert.equal(echoRows()[1].querySelector(".dtick")?.textContent, "~");
  assert.equal(target.querySelectorAll(".own-message").length,2,"an unresolved selected row never duplicates its echo");
  app.reconcileEchoWindow([first]);
  data.set({rows:[first],own:{[action]:{scanning:true,item:null}}}); flushSync();
  assert.equal(echoRows().length,2,"an unfinished scan leaves the local text readable");
  data.set({rows:[first],own:{[action]:{scanning:false,item:null}}}); flushSync();
  assert.equal(echoRows().length,1,"native deletion supersedes original input immediately");
  data.set({rows:[],own:{}}); flushSync(); assert.equal(echoRows().length,1,"a verified deletion cannot resurrect on a later read");
  app.finishEcho(tokens[1],null); flushSync(); assert.equal(echoRows().length,0);
  await unmount(app); target.remove();
});

test("a rejected V2 edit stays editable and UTF-8 bytes determine the limit", async () => {
  const target = document.createElement("div");
  document.body.append(target);
  const action = "11".repeat(32);
  const changes: unknown[] = [];
  const app = mount(NativeSavedChat, { target, props: {
    rows:[{ordinal:"0", action, signer:"22".repeat(32), channel:"1", presented_ms:"1",
      status:"submitted", body:{kind:"create", text:"Before", reply_to:null}}],
    own:{[action]:{scanning:false,item:{revision:action,text:"Before",status:"submitted"}}},
    loading:false, loaded:true, failure:null, more:false, busy:false, text:"",
    send(){},refresh(){},loadMore(){},change(){},mutate(...args){changes.push(args);}
  }});
  try {
    flushSync();
    target.querySelector<HTMLButtonElement>('[aria-label="Edit"]')!.click();
    flushSync();
    const field = target.querySelector<HTMLTextAreaElement>(".msg-edit textarea")!;
    for (const size of [2049,2048]) {
      field.value = "🐱".repeat(size);
      field.dispatchEvent(new w.Event("input", {bubbles:true}));
      flushSync();
      field.form!.dispatchEvent(new w.Event("submit", {bubbles:true,cancelable:true}));
      flushSync();
      if (size === 2049) {
        assert.equal(changes.length,0);
        assert.equal(target.querySelector(".msg-edit textarea"),field);
        assert.equal(field.value,"🐱".repeat(size));
        assert.match(target.textContent ?? "", /8,192/);
      }
    }
    assert.deepEqual(changes,[[action,action,"🐱".repeat(2048)]]);
  } finally { await unmount(app); target.remove(); }
});
