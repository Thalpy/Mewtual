/** Native own-original pages are not Legacy channel projections. Never turn
 * their context-wide ordinals into group totals, unread counts or receipts. */
export type NativeOriginal = {
  ordinal: string; action: string; signer: string; channel: string; presented_ms: string;
  status: "pending" | "submitted" | "held";
  body: { kind: "create"; text: string; reply_to: string | null } | { kind: "edit"; create: string; text: string }
    | { kind: "delete" | "join"; create: string };
};

/** The selected roster can be unavailable when the confirmation opens. */
export function nativeLeaveHistoryDisclosure(founder: boolean | undefined): string {
  const retained = "Leaving keeps your encrypted history on this device.";
  if (founder === true) return `${retained} You can reopen saved messages as the founder.`;
  if (founder === false) return `${retained} You lose access to it in the app after leaving.`;
  return `${retained} Only founders can reopen saved messages after leaving.`;
}
export type NativeOriginalPage = { backend: "text-v2"; scope: "own-saved-originals"; next: string; end_exclusive: string; items: NativeOriginal[] };
type OriginalWindow = { start: string; next: string; end: string; items: NativeOriginal[] };
export const NATIVE_ORIGINAL_PAGE_SIZE = 8n;

/** Keep the requested edge of one contiguous snapshot. Filtered pages can
 * advance the cursor without yielding a row. Only the ordinal intervals
 * establish overlap, including when an earlier read stops short of the old window. */
export function mergeNativeOriginalWindow(previous: OriginalWindow | null, page: OriginalWindow, earlier: boolean): OriginalWindow {
  let {start, next, end, items} = page;
  if (previous?.end === end) {
    if (earlier && BigInt(next) >= BigInt(previous.start) && BigInt(start) <= BigInt(previous.start)) {
      items = [...items, ...previous.items.filter(row => BigInt(row.ordinal) >= BigInt(next))];
      if (BigInt(previous.next) > BigInt(next)) next = previous.next;
    } else if (!earlier && start === previous.next) {
      items = [...previous.items, ...items];
      start = previous.start;
    }
  }
  if (items.length > 256) {
    if (earlier) {
      next = items[256].ordinal;
      items = items.slice(0, 256);
    } else {
      items = items.slice(-256);
      start = items[0].ordinal;
    }
  }
  return {start, next, end, items};
}
type CreateReceipt = { action: string; ordinal: string };
const CREATE_EXTENSION_PAGES = 4;
export type NativeReceivedTarget = { server: number; channel: string; context: string; action: string | null;
  /** The state of the user's own message may have changed, after an outbox checkpoint
   * was tried or a peer confirmed a copy. No message was received. */
  own?: true };
export type NativeReceived = { action: string; text: string; certainty: "provisional" | "proven"; replyAllowed?: false;
  presentation?: { signer: string; presented_ms: string; reply_to: string | null; reply_admission?: string; author_admission?: string } };
/** A signed ordinary reply depends on its exact parent Create. Count each current
 * admission once, even if it replied repeatedly or the same reply arrived twice.
 * A missing roster, a one-member group and an older projection supply no peer count. */
export function currentOtherAdmissions(roster: readonly { admission: string; you: boolean }[] | undefined) {
  if (!roster || roster.length < 2) return new Set<string>();
  const self = roster.filter(member => member.you);
  const others = new Set(roster.map(member => member.admission));
  if (self.length !== 1 || others.size !== roster.length) return new Set<string>();
  others.delete(self[0].admission);
  return others;
}

export function signedReplyCounts(roster: readonly { admission: string; you: boolean }[] | undefined, replies: readonly NativeReceived[]) {
  const confirmed = new Map<string, Set<string>>();
  const others = currentOtherAdmissions(roster);
  for (const reply of replies) {
    const target = reply.presentation?.reply_to, admission = reply.presentation?.reply_admission;
    if (reply.replyAllowed === false || !target || !admission || !others.has(admission)) continue;
    let witnesses = confirmed.get(target);
    if (!witnesses) {
      witnesses = new Set();
      confirmed.set(target, witnesses);
    }
    witnesses.add(admission);
  }
  return confirmed;
}
export type NativeOwnRevision = { revision: string; text: string; status: NativeOriginal["status"]; holders?: string[] };
export type NativeOwnMessage = { scanning: boolean; item: NativeOwnRevision | null;
  /** Renderer-only hint. A visible, previously pending tick needs a fresh native selection. */
  refreshPending?: true;
  /** Renderer-only hint beside `refreshPending`. That selection has begun and native
   * holds its position, while the text shown is still the one read before. */
  partial?: true;
};
/** Activity in already-published projections. Later lanes supersede earlier
 * ones before matching, so a live edit can also remove an archived mention. */
export function nativeInboxEntries(own: NativeOriginal[], incoming: NativeReceived[], mentionName: string | readonly string[]) {
  const ownCreates = new Set(own.filter(row => row.body.kind === "create").map(row => row.action));
  const entries = [];
  for (const message of new Map(incoming.map(row => [row.action, row])).values()) {
    if (ownCreates.has(message.action)) continue;
    const mention = (typeof mentionName === "string" ? [mentionName] : mentionName).some(name => name && message.text.includes(`@[${name}]`));
    const reply = !!message.presentation?.reply_to && ownCreates.has(message.presentation.reply_to);
    if (mention || reply) entries.push({ message, mention, reply });
  }
  return entries.sort((a, b) => {
    const left = BigInt(a.message.presentation?.presented_ms ?? "0");
    const right = BigInt(b.message.presentation?.presented_ms ?? "0");
    return left === right ? a.message.action.localeCompare(b.message.action) : left > right ? -1 : 1;
  });
}
export type NativeAuditRecord = {
  action: string; signer: string; admission: string; original_digest: string;
  presented_ms: string; parents: string[]; body: NativeOriginal["body"];
};
export type NativeAuditPage = { items: NativeAuditRecord[] | null; next: string | null };
export type NativeHeldDecision =
  | { status: "unavailable" | "undecided" }
  | { status: "selected"; choice: "approve" | "reject" | "reopen"; decisionBodyId: string; streamEntryId: string };
export type NativeHeldPost = {
  caseId: string; action: string; signer: string; admission: string; originalDigest: string;
  removalHeader: string; removalEpoch: string;
  decision: NativeHeldDecision;
  body: Extract<NativeOriginal["body"], { kind: "create" }>;
};
export type NativeHeldPage = { items: NativeHeldPost[] | null; next: string | null; unavailable: number };
export type NativeReviewRemoval = { admission: string; epoch: string; fingerprint: string };
export type NativeRemovedPostCheck = { complete: boolean; held: number; alreadyInHistory: number; unavailable: number };
const fail = (): never => { throw new Error("Saved messages could not be read. Try again."); };
const object = (value: unknown): Record<string, unknown> => { if (!value || typeof value !== "object" || Array.isArray(value)) return fail(); return value as Record<string, unknown>; };
function fields(value: Record<string, unknown>, expected: string[]) { if (Object.keys(value).length !== expected.length || expected.some(key => !Object.hasOwn(value, key))) fail(); }
function decimal(value: unknown, bits = 64): string { if (typeof value !== "string" || value.length > (bits === 64 ? 20 : 39) || !/^(0|[1-9][0-9]*)$/.test(value) || BigInt(value) > (1n << BigInt(bits)) - 1n) return fail(); return value; }
function hex(value: unknown): string { if (typeof value !== "string" || !/^[a-f0-9]{64}$/.test(value)) return fail(); return value; }
const encoder = new TextEncoder();
function text(value: unknown): string {
  if (typeof value !== "string" || value.length > 65536) return fail();
  for(let i=0;i<value.length;i++){const unit=value.charCodeAt(i);if(unit>=0xd800&&unit<=0xdbff){const next=value.charCodeAt(++i);if(!(next>=0xdc00&&next<=0xdfff))return fail();}else if(unit>=0xdc00&&unit<=0xdfff)return fail();}
  if(encoder.encode(value).length>65536)return fail();
  return value;
}

function decodeBody(raw: unknown): NativeOriginal["body"] {
  const body = object(raw);
  switch (body.kind) {
    case "create": {
      fields(body, ["kind", "text", "reply_to"]);
      const value = text(body.text);
      if (!value) return fail();
      return { kind: "create", text: value, reply_to: body.reply_to === null ? null : hex(body.reply_to) };
    }
    case "edit":
      fields(body, ["kind", "create", "text"]);
      return { kind: "edit", create: hex(body.create), text: text(body.text) };
    case "delete":
    case "join":
      fields(body, ["kind", "create"]);
      return { kind: body.kind, create: hex(body.create) };
    default: return fail();
  }
}

export function decodeNativeReceivedNotice(value: unknown): NativeReceivedTarget {
  const notice = object(value);
  const own = Object.hasOwn(notice, "own");
  fields(notice, ["server", "channel", "context", "action", ...(own ? ["own"] : [])]);
  if (own && (notice.own !== true || notice.action === null)) return fail();
  if (typeof notice.server !== "number" || !Number.isSafeInteger(notice.server) || notice.server < 1) return fail();
  return {
    server: notice.server,
    channel: decimal(notice.channel, 128),
    context: hex(notice.context),
    action: notice.action === null ? null : hex(notice.action),
    ...(own && { own: true as const }),
  };
}

export function decodeNativeReceived(
  value: unknown,
  expectedAction: string,
  scope: "received-live" | "received-archive" = "received-live",
): NativeReceived | null {
  const root = object(value);
  fields(root, ["backend", "scope", "item"]);
  if (root.backend !== "text-v2" || root.scope !== scope) return fail();
  if (root.item === null) return null;
  const row = object(root.item);
  const reviewedOnly = Object.hasOwn(row, "replyAllowed");
  const hasPresentation = Object.hasOwn(row, "presentation");
  fields(row, ["action", "text", "certainty", ...(reviewedOnly ? ["replyAllowed"] : []), ...(hasPresentation ? ["presentation"] : [])]);
  if (reviewedOnly && (row.replyAllowed !== false || row.certainty !== "proven")) return fail();
  const action = hex(row.action);
  if (action !== expectedAction || (row.certainty !== "provisional" && row.certainty !== "proven")) return fail();
  // Native accepts an edit to an empty body, and this reply does not say whether
  // the text came from a Create or an edit. Rejecting it would lose the row.
  const body = text(row.text);
  let presentation: NativeReceived["presentation"];
  if (hasPresentation) {
    const meta = object(row.presentation);
    const hasAdmission = Object.hasOwn(meta, "reply_admission");
    const hasAuthor = Object.hasOwn(meta,"author_admission");
    if (hasAuthor && reviewedOnly) return fail();
    fields(meta, [...(hasAuthor ? ["author_admission"] : []), "signer", "presented_ms", "reply_to", ...(hasAdmission ? ["reply_admission"] : [])]);
    if (hasAdmission && (reviewedOnly || meta.reply_to === null)) return fail();
    presentation = { signer: hex(meta.signer), presented_ms: decimal(meta.presented_ms), reply_to: meta.reply_to === null ? null : hex(meta.reply_to),
      ...(hasAuthor && { author_admission: hex(meta.author_admission) }),
      ...(hasAdmission && { reply_admission: hex(meta.reply_admission) }) };
  }
  return { action, text: body, certainty: row.certainty, ...(presentation && { presentation }), ...(reviewedOnly ? { replyAllowed: false as const } : {}) };
}

export type NativeHistoryTarget = { server: number; channel: string; context: string };
type NativeInvoke = (command: string, args: Record<string, unknown>) => Promise<unknown>;
export type NativeDepartedArchive = { generation: string; canAudit: boolean };

export function decodeNativeReviewRemovals(value: unknown): NativeReviewRemoval[] {
  if (value === undefined) return [];
  if (!Array.isArray(value) || value.length > 64) return fail();
  const seen = new Set<string>();
  return value.map(raw => {
    const row = object(raw);
    fields(row, ["admission", "epoch", "fingerprint"]);
    const admission = hex(row.admission);
    const epoch = decimal(row.epoch);
    const fingerprint = row.fingerprint;
    if (epoch === "0" || /^0+$/.test(admission) || seen.has(admission)
      || typeof fingerprint !== "string" || !/^[a-f0-9]{16}$/.test(fingerprint)) return fail();
    seen.add(admission);
    return { admission, epoch, fingerprint };
  });
}

export function isNativeReviewContact(value: string): boolean {
  // Native owns the exact signed format. This screen only screens out an
  // empty, oversized or visibly malformed paste.
  return value.length <= 512 && value.length % 2 === 0 && /^[a-f0-9]+$/.test(value);
}

export async function checkNativeRemovedPosts(
  invoke: NativeInvoke,
  target: NativeHistoryTarget,
  admission: string,
  contact: string,
  current: () => boolean,
): Promise<NativeRemovedPostCheck | null> {
  if (!current()) return null;
  if (!isNativeReviewContact(contact)) return fail();
  const raw = await invoke("check_native_chat_removed_posts", {
    server: target.server, expectedContext: target.context, expectedAdmission: hex(admission), contact,
  });
  if (!current()) return null;
  const result = object(raw);
  fields(result, ["complete", "held", "alreadyInHistory", "unavailable"]);
  const count = (value: unknown) => {
    if (typeof value !== "number" || !Number.isInteger(value) || value < 0 || value > 2048) return fail();
    return value;
  };
  const held = count(result.held);
  const alreadyInHistory = count(result.alreadyInHistory);
  const unavailable = count(result.unavailable);
  if (typeof result.complete !== "boolean" || (result.complete && unavailable > 0)
    || held + alreadyInHistory + unavailable > 2048) return fail();
  return { complete: result.complete, held, alreadyInHistory, unavailable };
}

export async function openNativeDepartedArchive(
  invoke: NativeInvoke,
  passphrase: string,
  generation: string,
  current: () => boolean,
): Promise<NativeDepartedArchive | null> {
  if (!current()) return null;
  const raw = await invoke("open_departed_chat_archive", { passphrase, expectedUiGeneration: generation });
  if (!current()) return null;
  const result = object(raw);
  fields(result, ["generation", "canAudit"]);
  if (decimal(result.generation) !== generation || typeof result.canAudit !== "boolean") return fail();
  return { generation, canAudit: result.canAudit };
}

export async function readNativeDepartedArchive(
  invoke: NativeInvoke,
  archive: NativeDepartedArchive,
  action: string | null,
  after: string | null,
  current: () => boolean,
): Promise<NativeAuditPage | null> {
  if (!archive.canAudit || !current()) return null;
  const raw = await invoke("get_departed_chat_history", {
    expectedUiGeneration: archive.generation, target: action, after,
  });
  return current() ? decodeAuditPage(raw, action, after) : null;
}

export async function readNativeAudit(
  invoke: NativeInvoke,
  target: NativeHistoryTarget,
  action: string | null,
  after: string | null,
  current: () => boolean,
): Promise<NativeAuditPage | null> {
  if (!current()) return null;
  const raw = await invoke("get_message_page", {
    server: target.server, channel: target.channel, expectedContext: target.context,
    auditAction: action, auditAfter: after, limit: 8,
  });
  if (!current()) return null;
  return decodeAuditPage(raw, action, after);
}

function decodeAuditPage(raw: unknown, action: string | null, after: string | null): NativeAuditPage {
  const result = object(raw);
  fields(result, ["backend", "scope", "target", "next", "items"]);
  if (result.backend !== "text-v2" || result.scope !== "selected-shared-history-audit"
    || result.target !== action) return fail();
  const next = result.next === null ? null : hex(result.next);
  if (result.items === null) {
    if (next !== null) return fail();
    return { items: null, next };
  }
  if (!Array.isArray(result.items) || result.items.length > 8) return fail();
  let previous = after;
  const items = result.items.map((raw): NativeAuditRecord => {
    const row = object(raw);
    fields(row, ["action", "signer", "admission", "original_digest", "presented_ms", "parents", "body"]);
    const id = hex(row.action);
    const body = decodeBody(row.body);
    if ((previous !== null && id <= previous)
      || (action === null && body.kind !== "create")
      || (action !== null && action !== (body.kind === "create" ? id : body.create))
      || !Array.isArray(row.parents) || row.parents.length > 64) return fail();
    previous = id;
    return { action: id, body, signer: hex(row.signer), admission: hex(row.admission),
      original_digest: hex(row.original_digest), presented_ms: decimal(row.presented_ms),
      parents: row.parents.map(hex) };
  });
  if (next !== null && (items.length !== 8 || next !== previous)) return fail();
  return { items, next };
}

export async function readNativeHeldPosts(
  invoke: NativeInvoke,
  target: NativeHistoryTarget,
  after: string | null,
  current: () => boolean,
): Promise<NativeHeldPage | null> {
  if (!current()) return null;
  const raw = await invoke("get_message_page", {
    server: target.server, channel: target.channel, expectedContext: target.context,
    heldAfter: after, limit: 2,
  });
  if (!current()) return null;
  const result = object(raw);
  fields(result, ["backend", "scope", "next", "items", "unavailable"]);
  if (result.backend !== "text-v2" || result.scope !== "selected-held-posts"
    || typeof result.unavailable !== "number" || !Number.isInteger(result.unavailable)
    || result.unavailable < 0 || result.unavailable > 512) return fail();
  const next = result.next === null ? null : hex(result.next);
  if (next !== null && next === after) return fail();
  if (result.items === null) {
    if (next !== null || result.unavailable !== 0) return fail();
    return { items: null, next, unavailable: 0 };
  }
  if (!Array.isArray(result.items) || result.items.length > 2) return fail();
  const seen = new Set<string>();
  const items = result.items.map((raw): NativeHeldPost => {
    const row = object(raw);
    fields(row, ["caseId", "action", "signer", "admission", "originalDigest", "removalHeader", "removalEpoch", "decision", "body"]);
    const caseId = hex(row.caseId);
    const body = decodeBody(row.body);
    const removalEpoch = decimal(row.removalEpoch);
    if (body.kind !== "create" || removalEpoch === "0" || seen.has(caseId)) return fail();
    seen.add(caseId);
    return {
      caseId, body, removalEpoch, decision: decodeHeldDecision(row.decision), action: hex(row.action), signer: hex(row.signer),
      admission: hex(row.admission), originalDigest: hex(row.originalDigest), removalHeader: hex(row.removalHeader),
    };
  });
  return { items, next, unavailable: result.unavailable };
}

function decodeHeldDecision(raw: unknown): NativeHeldDecision {
  const decision = object(raw);
  const status = decision.status;
  if (status === "unavailable" || status === "undecided") {
    fields(decision, ["status"]);
    return { status };
  }
  if (status !== "selected") return fail();
  fields(decision, ["status", "choice", "decisionBodyId", "streamEntryId"]);
  const choice = decision.choice;
  if (choice !== "approve" && choice !== "reject" && choice !== "reopen") return fail();
  const decisionBodyId = hex(decision.decisionBodyId), streamEntryId = hex(decision.streamEntryId);
  if (/^0+$/.test(decisionBodyId) || /^0+$/.test(streamEntryId)) return fail();
  return { status, choice, decisionBodyId, streamEntryId };
}

export function decodeNativeOwnMessage(value: unknown, target: string): NativeOwnMessage {
  const result = object(value);
  fields(result, ["backend", "scope", "action", "scanning", "item"]);
  if (result.backend !== "text-v2" || result.scope !== "own-message-revision"
    || hex(result.action) !== target || typeof result.scanning !== "boolean") return fail();
  if (result.item === null) return { scanning: result.scanning, item: null };
  if (result.scanning) return fail();
  const item = object(result.item);
  fields(item, "holders" in item ? ["revision", "text", "status", "holders"] : ["revision", "text", "status"]);
  const status = item.status;
  if (status !== "pending" && status !== "submitted" && status !== "held") return fail();
  let holders: string[] | undefined;
  if ("holders" in item) {
    if (status === "held" || !Array.isArray(item.holders) || item.holders.length > 64) return fail();
    holders = item.holders.map(hex);
    if (new Set(holders).size !== holders.length) return fail();
  }
  return { scanning: false, item: { revision: hex(item.revision), text: text(item.text), status, ...(holders ? { holders } : {}) } };
}

export async function readNativeOwnMessage(
  invoke: NativeInvoke,
  target: NativeHistoryTarget,
  action: string,
  current: () => boolean,
  yieldAfterPartial: () => boolean = () => false,
): Promise<NativeOwnMessage | null> {
  const address = { server: target.server, channel: target.channel, expectedContext: target.context, ownAction: action, presentation: "confirmed-copies" };
  for (let step = 0; step < 16; step++) {
    if (!current()) return null;
    const raw = await invoke("get_message_page", address);
    if (!current()) return null;
    const result = decodeNativeOwnMessage(raw, action);
    // A partial reply has released this IPC turn, not selected a revision.
    // Let a waiting writer take the next turn; the same action can be
    // reselected later under the then-current native snapshot and authority.
    if (!result.scanning || yieldAfterPartial()) return result;
  }
  return { scanning: true, item: null };
}

/** The short contention retry applies only to this exact local refusal. */
export function isNativeHistoryBusy(failure: unknown): boolean {
  return (failure instanceof Error ? failure.message : failure) === "Chat history is busy. Try again.";
}

/** A change to this message has arrived but is not on disk yet, for example
 * because the archive is full. The message is neither unreadable nor missing, and
 * native sends a notice once the change is saved. */
export function isNativeSaveWaiting(failure: unknown): boolean {
  return (failure instanceof Error ? failure.message : failure) === "A received change is waiting to be saved.";
}

/** Read the checked inventory without taking ownership of any message bodies. */
export async function readNativeReceivedIndex(
  invoke: NativeInvoke,
  target: NativeHistoryTarget,
  current: () => boolean,
  after: string | null,
): Promise<{ available: boolean; atCapacity?: boolean; ids: string[]; more: boolean } | null> {
  if (!current()) return null;
  const address = { server: target.server, channel: target.channel, expectedContext: target.context };
  const raw = await invoke("get_message_page", { ...address, archiveAfter: after, limit: 8 });
  if (!current()) return null;
  const root = object(raw);
  const atCapacity = root.atCapacity === true;
  fields(root, ["backend", "scope", "available", "ids", "more", ...(atCapacity ? ["atCapacity"] : [])]);
  if (root.backend !== "text-v2" || root.scope !== "received-archive-index"
    || typeof root.available !== "boolean" || typeof root.more !== "boolean"
    || !Array.isArray(root.ids) || root.ids.length > 8
    || (!root.available && (atCapacity || root.ids.length > 0)) || (root.more && root.ids.length !== 8)) return fail();
  const ids = root.ids.map(hex);
  let previous = after;
  for (const id of ids) {
    if (previous !== null && previous >= id) return fail();
    previous = id;
  }
  return { available: root.available, ids, more: root.more, ...(atCapacity ? { atCapacity } : {}) };
}

/** Fetch one bounded page, resolving each body under its own native guard.
 * A skipped body is not part of `covered`: nothing about it was checked. */
export async function readNativeReceivedArchive(
  invoke: NativeInvoke,
  target: NativeHistoryTarget,
  current: () => boolean,
  after: string | null,
  onVerified?: (id: string, item: NativeReceived | null) => void,
  skip: (id: string) => boolean = () => false,
) {
  const index = await readNativeReceivedIndex(invoke, target, current, after);
  if (!index || !current()) return null;
  const address = { server: target.server, channel: target.channel, expectedContext: target.context };
  const bodies = await readNativeArchiveBodies(invoke, address, index.ids, current, onVerified, skip);
  return bodies && { ...index, ...bodies };
}

// The cursor is the exact 219-byte sealed frame returned by native.
const reviewedCursor = /^[a-f0-9]{438}$/;

export async function readNativeReviewedArchive(
  invoke: NativeInvoke,
  target: NativeHistoryTarget,
  current: () => boolean,
  after: string | null,
) {
  if (!current()) return null;
  const address = { server: target.server, channel: target.channel, expectedContext: target.context };
  const raw = await invoke("get_message_page", { ...address, reviewedAfter: after });
  if (!current()) return null;
  const root = object(raw);
  fields(root, ["backend", "scope", "status", "ids", "next"]);
  const status = root.status;
  if (root.backend !== "text-v2" || root.scope !== "reviewed-archive-index"
    || (status !== "current" && status !== "unavailable" && status !== "stale")
    || !Array.isArray(root.ids) || root.ids.length > 2) return fail();
  const next = root.next;
  if (next !== null && (typeof next !== "string" || !reviewedCursor.test(next) || next === after)) return fail();
  if (status !== "current" && (root.ids.length !== 0 || next !== null)) return fail();
  const ids = root.ids.map(hex);
  if (new Set(ids).size !== ids.length) return fail();
  const bodies = await readNativeArchiveBodies(invoke, address, ids, current);
  return bodies && { status, next, ...bodies };
}

/** Re-read records that an earlier page had to leave behind. A group without an
 * archive holds its received messages in memory only. An archive read would then
 * find nothing, so `live` asks for the message itself, as a notice does. */
export function readNativeArchivedActions(
  invoke: NativeInvoke,
  target: NativeHistoryTarget,
  ids: string[],
  current: () => boolean,
  onVerified?: (id: string, item: NativeReceived | null) => void,
  live = false,
) {
  const address = { server: target.server, channel: target.channel, expectedContext: target.context };
  return readNativeArchiveBodies(invoke, address, ids, current, onVerified, undefined, live);
}

type NativeArchiveRead = { covered: string[]; failed: string[]; incomplete: boolean; blocked: boolean;
  /** Records with a change that is not saved yet. They hold no page and are not missing. */
  waiting?: string[];
  /** Whether the received list has a further page. */
  more?: boolean;
  /** The cursor of the next page of approved posts, or null after the last one. */
  next?: string | null };
/** One turn of a paged list. `"failed"` means that the list itself could not be
 * read for a reason other than contention, so nobody knows its next page. */
type NativeArchiveTurn = NativeArchiveRead | "failed" | null;
export type NativeArchiveGaps = {
  /** Consecutive failed reads of the page at the current cursor. */
  stalls: number;
  /** The same for the list of approved posts, which has its own cursor. */
  reviewStalls?: number;
  /** Records left behind, oldest failure first, with their later rereads. `early`
   * marks one that was already read in vain beside a page of a running scan. It
   * waits for the end of both lists, where its tries are counted. */
  skipped: { action: string; tries: number; early?: boolean }[];
  /** At least one record is no longer retried in this scan. */
  missing: boolean;
  /** The records behind `missing`, as far as they have a name and fit. */
  lost?: string[];
  /** More is missing than `lost` can name, so only the list can find it again. */
  relist?: boolean;
  /** The same for the list of approved posts. */
  relistReviewed?: boolean;
};
export const NATIVE_ARCHIVE_REREADS = 8;
/** Failed turns before a page is passed, and failed rereads before a record is
 * given up. The chat pane makes this many tries before its long pause. */
const ARCHIVE_TRIES = 3;
/** Failed turns before a list is given up. Nothing behind it can be read then, so
 * it gets a second round of tries after the pause of the chat pane. */
const ARCHIVE_LIST_TRIES = 2 * ARCHIVE_TRIES;

/** Count one turn of a list. `hold` keeps its cursor, `passed` names the records
 * to leave behind, and `ended` gives up the rest of the list. */
function archiveStall(stalls: number, turn: NativeArchiveTurn) {
  const passed: string[] = [];
  if (!turn || (turn !== "failed" && turn.blocked)) return { stalls, hold: !!turn, ended: false, passed };
  if (turn !== "failed" && !turn.incomplete) return { stalls: 0, hold: false, ended: false, passed };
  const next = stalls + 1, hold = next < (turn === "failed" ? ARCHIVE_LIST_TRIES : ARCHIVE_TRIES);
  if (hold) return { stalls: next, hold, ended: false, passed };
  return { stalls: 0, hold, ended: turn === "failed", passed: turn === "failed" ? passed : turn.failed };
}

/** Whether a turn took its list to a further page. Every list ends, so this cannot
 * go on for ever. */
const moved = (turn: NativeArchiveTurn) => !!turn && turn !== "failed" && !turn.blocked && !turn.incomplete
  && turn.more !== false && turn.next !== null;
/** The same turn without its failure. Like contention, it holds and counts nothing. */
const excused = (turn: NativeArchiveTurn): NativeArchiveTurn =>
  turn === "failed" || turn?.incomplete ? { covered: [], failed: [], incomplete: false, blocked: true } : turn;

/** Queue records for a later reread. The queue stays as small as the default
 * message window. What does not fit can only be found in the lists again. */
function leaveBehind(gaps: NativeArchiveGaps, actions: Iterable<string>): NativeArchiveGaps {
  const added = new Set(actions);
  for (const { action } of gaps.skipped) added.delete(action);
  if (!added.size) return gaps;
  const skipped = [...gaps.skipped, ...[...added].map(action => ({ action, tries: 0 }))];
  return skipped.length <= NATIVE_RECEIVED_WINDOW ? { ...gaps, skipped }
    : { ...gaps, skipped: skipped.slice(0, NATIVE_RECEIVED_WINDOW), missing: true, relist: true, relistReviewed: true };
}

/** How long the read after a notice repeats quickly while it meets contention. */
export const NATIVE_RECEIVED_BUSY_MS = 2_000;

/** A notice took this record off the screen and its own read then failed. The
 * scan may be past it, so give it the same bounded rereads as a skipped one.
 * `early` says that it was read in vain beside a page of a running scan. */
export function missNativeReceived(gaps: NativeArchiveGaps | undefined, action: string, early = false): NativeArchiveGaps {
  const queued = leaveBehind(gaps ?? { stalls: 0, skipped: [], missing: false }, [action]);
  return early ? { ...queued, skipped: queued.skipped.map(row => row.action === action ? { ...row, early } : row) } : queued;
}

/** A checked read answered for this record, so it is not missing any more. */
export function foundNativeReceived(gaps: NativeArchiveGaps | undefined, action: string): NativeArchiveGaps | undefined {
  if (!gaps?.lost?.includes(action) && !gaps?.skipped.some(row => row.action === action)) return gaps;
  const lost = gaps.lost?.filter(other => other !== action);
  return { ...gaps, lost, skipped: gaps.skipped.filter(row => row.action !== action),
    missing: !!lost?.length || !!gaps.relist || !!gaps.relistReviewed };
}

/** The reader asked for more, so everything that was given up gets another turn.
 * Known records are read by name. Only a list that was itself given up, or that
 * holds more than could be remembered, starts over: a full one has 256 pages.
 * `waiting` names records that wait for their save and get a read as well. */
export function retryNativeArchiveGaps(gaps: NativeArchiveGaps | undefined, waiting: Iterable<string> = []) {
  const names = [...gaps?.lost ?? [], ...waiting];
  if (!gaps?.missing && !names.length) return {};
  const queued = leaveBehind({ stalls: 0, skipped: gaps?.skipped ?? [], missing: false }, names);
  // The names may not all fit. The lists that start over now will find the rest.
  return { gaps: { stalls: 0, skipped: queued.skipped, missing: false }, retry: true,
    ...(gaps?.relist || queued.relist ? { after: null, more: true } : {}),
    ...(gaps?.relistReviewed || queued.relistReviewed ? { reviewedAfter: null } : {}) };
}

/** Decide whether an unreadable record still holds its page. A transient failure
 * deserves the exact cursor, but one permanently unreadable record must not hide
 * all history behind it. Busy says nothing about a record, so it always holds.
 * The list of approved posts follows the same rule beside the archive. Without
 * it, one bad entry there would keep the opening scan running for ever.
 *
 * The chat pane waits longer after each turn that changed nothing. A turn in
 * which one list moved on is followed at once, so a fault of the other list would
 * use up its tries within a second. Such a turn therefore counts no failure. */
export function nativeArchiveGaps(
  prior: NativeArchiveGaps | undefined,
  page: NativeArchiveTurn,
  reread: NativeArchiveRead | null,
  reviewed: NativeArchiveTurn = null,
): { gaps: NativeArchiveGaps; hold: boolean; ended: boolean; holdReview: boolean; reviewEnded: boolean } {
  const archiveMoved = moved(page) || !!reread?.covered.length, reviewMoved = moved(reviewed);
  const main = archiveStall(prior?.stalls ?? 0, reviewMoved ? excused(page) : page);
  const review = archiveStall(prior?.reviewStalls ?? 0, archiveMoved ? excused(reviewed) : reviewed);
  let gaps = leaveBehind({ ...(prior ?? { skipped: [], missing: false }), stalls: main.stalls, reviewStalls: review.stalls },
    [...main.passed, ...review.passed]);
  if (main.ended) gaps = { ...gaps, missing: true, relist: true };
  if (review.ended) gaps = { ...gaps, missing: true, relistReviewed: true };
  if (reread) {
    for (const action of [...reread.covered, ...reread.waiting ?? []]) gaps = foundNativeReceived(gaps, action) ?? gaps;
    // The records that were read and failed go to the end of the queue, wherever
    // they stood in it. Those that contention kept from being read stay in front.
    const failed = new Set(reread.failed);
    // A read beside a page of either list is an extra one. Counting it would
    // leave the record fewer tries after the scan, where the pauses grow.
    const tried = gaps.skipped.filter(row => failed.has(row.action))
      .map(row => page || reviewMoved ? { ...row, early: true } : { ...row, tries: row.tries + 1 });
    const again = tried.filter(row => row.tries < ARCHIVE_TRIES);
    gaps = { ...gaps, skipped: [...gaps.skipped.filter(row => !failed.has(row.action)), ...again] };
    const given = tried.filter(row => row.tries >= ARCHIVE_TRIES).map(row => row.action);
    if (given.length) {
      const lost = [...new Set([...gaps.lost ?? [], ...given])], full = lost.length > NATIVE_RECEIVED_WINDOW;
      gaps = { ...gaps, missing: true, lost: lost.slice(0, NATIVE_RECEIVED_WINDOW),
        ...(full && { relist: true, relistReviewed: true }) };
    }
  }
  return { gaps, hold: main.hold, ended: main.ended, holdReview: review.hold, reviewEnded: review.ended };
}

async function readNativeArchiveBodies(
  invoke: NativeInvoke,
  address: Record<string, unknown>,
  ids: string[],
  current: () => boolean,
  onVerified?: (id: string, item: NativeReceived | null) => void,
  skip: (id: string) => boolean = () => false,
  live = false,
) {
  const items: NativeReceived[] = [];
  const covered: string[] = [];
  const failed: string[] = [];
  const waiting: string[] = [];
  let blocked = false;
  for (const id of ids) {
    if (!current()) return null;
    // Ask just before each read. An earlier body can change what is needed.
    if (skip(id)) continue;
    try {
      const raw = await invoke("get_message_page",
        { ...address, [live ? "receivedAction" : "archivedAction"]: id, presentation: "signed-reply" });
      if (!current()) return null;
      const item = decodeNativeReceived(raw, id, live ? "received-live" : "received-archive");
      if (item) items.push(item);
      covered.push(id);
      onVerified?.(id, item);
    } catch (failure) {
      if (!current()) return null;
      if (isNativeHistoryBusy(failure)) {
        // Keep earlier guarded results, including deletions. The caller
        // leaves the cursor here so an exact retry can finish the page.
        blocked = true;
        break;
      }
      if (isNativeSaveWaiting(failure)) waiting.push(id);
      else failed.push(id);
    }
  }
  return { items, covered, failed, waiting, incomplete: failed.length > 0, blocked };
}

/** Rows shown at first, and added by each request for earlier messages. */
export const NATIVE_RECEIVED_WINDOW = 64;
/** Native retains at most this many received records for a conversation. */
export const NATIVE_RECEIVED_LIMIT = 2048;

/** How far past this device's clock a signed time still counts as recent. The
 * same grace as `CLOCK_SKEW_GRACE_MS` in `catcoms-app`. */
export const NATIVE_CLOCK_GRACE_MS = 5 * 60_000;

/** What a scan remembers about a received row: its signer and signed time, never
 * its text. This can rank a row but cannot show one. */
type ReceivedClaim = { signer: string | null; ms: number };
export type NativeReceivedClaims = Map<string, ReceivedClaim>;
// A u64 above 2^53 loses precision here, but it is far past any real clock.
const claimOf = (row: NativeReceived): ReceivedClaim =>
  ({ signer: row.presentation?.signer ?? null, ms: Number(row.presentation?.presented_ms ?? "-1") });

/** Order rows by their claim to a window of `limit` rows, strongest first.
 *
 * An author signs their own time and nothing checks it, so it decides only part
 * of the window:
 * - A time past our clock plus the grace is no claim to be recent. Such rows rank
 *   below all others of the unshared half. Among themselves they still go by
 *   signed time: for a reader whose own clock is slow they are the recent ones.
 * - Half of the window is shared out equally between the authors, and each fills
 *   their share with their own newest rows. A slow or wild clock, at either end,
 *   therefore cannot hide everything an author wrote. With more authors than
 *   places in that half, it goes to the newest rows among the authors' own newest
 *   ones, so people who left long ago cannot push out the current conversation.
 *
 * An author who posts many rows with honest times can still fill the other half.
 * Equal times go by ActionId, so that every scan makes the same choice. This
 * order picks rows only. What the reader sees keeps the signed time. */
function rankReceived(claims: Iterable<readonly [string, ReceivedClaim]>, limit: number, now: number): string[] {
  type Ranked = { action: string; ms: number; shared: boolean; ahead: boolean };
  const newestFirst = (a: Ranked, b: Ranked) => b.ms - a.ms || (a.action < b.action ? 1 : -1);
  const byTime = (a: Ranked, b: Ranked) => Number(a.ahead) - Number(b.ahead) || newestFirst(a, b);
  const authors = new Map<string | null, Ranked[]>();
  for (const [action, { signer, ms }] of claims) {
    const row = { action, ms, shared: false, ahead: ms > now + NATIVE_CLOCK_GRACE_MS };
    const own = authors.get(signer);
    if (own) own.push(row); else authors.set(signer, [row]);
  }
  const half = Math.floor(limit / 2), share = Math.max(1, Math.floor(half / authors.size));
  const shares: Ranked[] = [];
  for (const [signer, own] of authors) {
    // Rows without a signed time have no known author to share with.
    if (signer !== null) shares.push(...own.sort(newestFirst).slice(0, share));
  }
  for (const row of shares.sort(byTime).slice(0, half)) row.shared = true;
  return [...authors.values()].flat()
    .sort((a, b) => Number(b.shared) - Number(a.shared) || byTime(a, b))
    .map(row => row.action);
}

/** Bound a received window by age. Native pages by ActionId, which is a hash, so
 * neither position nor arrival says which rows are recent. Survivors keep their
 * order. */
export function keepNewestReceived(rows: NativeReceived[], limit = NATIVE_RECEIVED_WINDOW, now = Date.now()): NativeReceived[] {
  if (rows.length <= limit) return rows;
  const kept = new Set(rankReceived(rows.map(row => [row.action, claimOf(row)] as const), limit, now).slice(0, limit));
  return rows.filter(row => kept.has(row.action));
}

/** One message as the timeline orders it. `stamp` is the signed time, and `live`
 * says that a notice brought the row rather than a scan of the archive. */
type TimelineRow = { action: string; signer: string | undefined; stamp: string | undefined; received: boolean; live: boolean };

/** Orders the messages of one open conversation.
 *
 * Rows go by their signed time. Nothing checks that time, so a received row that
 * is dated past our clock plus the grace would sit at the end for as long as its
 * date is ahead, with every new message above it. Such a row keeps a place of
 * its own instead:
 * - One that arrives while the conversation is open goes where it arrived.
 * - For one that was already stored, nobody here knows when it arrived. These
 *   rows alternate with the newest other messages, one above each. A dozen of
 *   them then neither cover what others wrote nor drop out of sight themselves.
 *   Rows of one signer stay in the order in which they were signed.
 *
 * A place is settled once the opening scan is over and does not change after
 * that, whatever is read again. Only the order is touched here: the row still
 * shows its signed time, and `misdated` lets the view say why it sits there. */
export class NativeTimelineOrder {
  // The time that a misdated row sorts by. Null until the opening scan ends.
  private readonly places = new Map<string, bigint | null>();
  private opened = false;

  arrange<T extends TimelineRow>(rows: readonly T[], settled: boolean, now = Date.now()): (T & { misdated: boolean })[] {
    const limit = BigInt(now + NATIVE_CLOCK_GRACE_MS);
    const entries = rows.map(row => {
      const signed = row.stamp === undefined ? null : BigInt(row.stamp);
      if (row.received && signed !== null && signed > limit && !this.places.has(row.action)) {
        // Rows that are there when the view opens say nothing about their arrival.
        this.places.set(row.action, row.live && this.opened ? BigInt(now) : null);
      }
      const place = row.received ? this.places.get(row.action) : undefined;
      return { row: { ...row, misdated: place !== undefined }, signed, at: place === undefined ? signed : place, open: place === null };
    });
    this.opened = true;
    this.fill(entries, limit, BigInt(now));
    if (settled) for (const entry of entries) if (entry.open) this.places.set(entry.row.action, entry.at);
    // One sender can date any number of rows ahead. Forget the oldest places
    // long after native has let go of their rows.
    for (const action of this.places.keys()) {
      if (this.places.size <= 2 * NATIVE_RECEIVED_LIMIT) break;
      this.places.delete(action);
    }
    return entries.sort((a, b) => {
      // Historical replies without a signed time sort last.
      if (a.at === null || b.at === null) {
        if (a.at !== b.at) return a.at === null ? 1 : -1;
      } else if (a.at !== b.at) return a.at < b.at ? -1 : 1;
      // A place names the message that the row sits just above.
      else if (a.row.misdated !== b.row.misdated) return a.row.misdated ? -1 : 1;
      else if (a.signed !== b.signed) return a.signed! < b.signed! ? -1 : 1;
      return a.row.action < b.row.action ? -1 : Number(a.row.action !== b.row.action);
    }).map(entry => entry.row);
  }

  /** Give every row without a place the message that it sits above. */
  private fill(entries: { row: TimelineRow & { misdated: boolean }; signed: bigint | null; at: bigint | null; open: boolean }[],
    limit: bigint, now: bigint) {
    const waiting = entries.filter(entry => entry.open);
    if (!waiting.length) return;
    const slots = entries.filter(entry => !entry.row.misdated && entry.at !== null && entry.at <= limit).map(entry => entry.at!)
      .sort((a, b) => a < b ? -1 : Number(a > b));
    const oldest = slots[0];
    // Rows that already have a place never move. A wider window brings in rows
    // signed before them, and a missed notice one signed after them, so a new row
    // goes between the older and the newer rows of its own signer.
    const placed = new Map<string | undefined, typeof entries>();
    for (const entry of entries) {
      if (!entry.row.misdated || entry.open || entry.at === null) continue;
      const own = placed.get(entry.row.signer);
      if (own) own.push(entry); else placed.set(entry.row.signer, [entry]);
    }
    type Signed = Pick<(typeof entries)[number], "row" | "signed">;
    const newer = (a: Signed, b: Signed) => a.signed === b.signed ? a.row.action > b.row.action : a.signed! > b.signed!;
    // Newest first, so the last place given to a signer is above all their later ones.
    const last = new Map<string | undefined, bigint>();
    for (const entry of waiting.sort((a, b) => newer(a, b) ? -1 : 1)) {
      let above = last.get(entry.row.signer), below: bigint | undefined;
      for (const row of placed.get(entry.row.signer) ?? []) {
        const at = row.at!;
        if (newer(row, entry)) { if (above === undefined || at < above) above = at; }
        else if (below === undefined || at > below) below = at;
      }
      // Search anew for each row: the limits of one signer say nothing about another.
      let next = slots.length - 1;
      while (next >= 0 && above !== undefined && slots[next] >= above) next--;
      const at = next >= 0 && (below === undefined || slots[next] > below)
        ? slots.splice(next, 1)[0] : below ?? above ?? oldest ?? now;
      entry.at = at;
      last.set(entry.row.signer, at);
    }
  }
}

const sameList = (a: readonly unknown[], b: readonly unknown[]) => a.length === b.length && a.every((value, at) => value === b[at]);

/** Take the `retired` actions out of an archive window, merge `rows` into it and
 * choose the window again from everything the scan remembers.
 *
 * `known` is private to this conversation's archive state and is updated in
 * place: most rows of a long scan change nothing on screen, and then the same
 * archive object comes back so that nothing is drawn again. `wanted` lists the
 * rows that belong in the window but have no body here. Only native can supply
 * one. `fill` asks for the next read and is set here alone, so that no merge can
 * name a row that nothing then reads. It ends with `wanted`: a row that cannot be
 * read is retired after its bounded retries. `truncated` keeps older rows on
 * offer instead of silently dropping them. */
export function mergeNativeArchive<T extends { items: NativeReceived[]; reviewed?: NativeReceived[]; limit?: number;
  truncated?: boolean; known?: NativeReceivedClaims; wanted?: string[]; fill?: boolean }>(
  archive: T, rows: NativeReceived[], retired: readonly string[] = [], now = Date.now(),
): T {
  const limit = archive.limit ?? NATIVE_RECEIVED_WINDOW;
  const known = archive.known ?? new Map(archive.items.map(row => [row.action, claimOf(row)] as const));
  for (const action of retired) known.delete(action);
  for (const row of rows) known.set(row.action, claimOf(row));
  const ranked = rankReceived(known, limit, now);
  // Native holds no more records than this for a conversation.
  for (const action of ranked.splice(NATIVE_RECEIVED_LIMIT)) known.delete(action);
  const window = ranked.slice(0, limit), kept = new Set(window);
  const replaced = new Set([...retired, ...rows.map(row => row.action)]);
  const items = [...archive.items.filter(row => !replaced.has(row.action)), ...rows].filter(row => kept.has(row.action));
  const loaded = new Set(items.map(row => row.action));
  // Read the missing rows newest first. The shares come first in the ranking, and
  // one of them can be much older than the rows that the reader looks at.
  const msOf = (action: string) => known.get(action)!.ms;
  const ahead = (action: string) => Number(msOf(action) > now + NATIVE_CLOCK_GRACE_MS);
  const wanted = window.filter(action => !loaded.has(action)).sort((a, b) => ahead(a) - ahead(b) || msOf(b) - msOf(a));
  const fill = wanted.length > 0;
  const reviewed = archive.reviewed?.some(row => replaced.has(row.action))
    ? archive.reviewed.filter(row => !replaced.has(row.action)) : archive.reviewed;
  const truncated = !!archive.truncated || ranked.length > limit;
  if (archive.known && archive.wanted && reviewed === archive.reviewed && truncated === !!archive.truncated
    && fill === !!archive.fill && sameList(items, archive.items) && sameList(wanted, archive.wanted)) return archive;
  return { ...archive, items, known, wanted, fill, truncated, ...(reviewed && { reviewed }) };
}

/** Take one action out of the live rows. New rows enter through
 * `keepNewestReceived`. An action that is not there returns the same list, so
 * that nothing is drawn again. */
export function removeNativeReceived(rows: NativeReceived[], action: string): NativeReceived[] {
  return rows.some(row => row.action === action) ? rows.filter(row => row.action !== action) : rows;
}
export function decodeNativeOriginalPage(value: unknown, start: string, end: string | null, channel: string): NativeOriginalPage {
  const root = object(value); fields(root, ["backend", "scope", "next", "end_exclusive", "items"]);
  const next = decimal(root.next), exclusive = decimal(root.end_exclusive);
  if (root.backend !== "text-v2" || root.scope !== "own-saved-originals" || !Array.isArray(root.items) || root.items.length > 8
    || (end !== null && exclusive !== end) || BigInt(next) < BigInt(start) || BigInt(next) > BigInt(exclusive)
    || (BigInt(start) < BigInt(exclusive) && next === start)) return fail();
  let previous: bigint | null = null;
  const items = root.items.map(raw => {
    const row = object(raw); fields(row, ["ordinal", "action", "signer", "channel", "presented_ms", "status", "body"]);
    const ordinal = decimal(row.ordinal), actualChannel = decimal(row.channel, 128), presented_ms = decimal(row.presented_ms);
    if (actualChannel !== channel || BigInt(ordinal) < BigInt(start) || BigInt(ordinal) >= BigInt(next) || (previous !== null && BigInt(ordinal) <= previous)
      || typeof row.status !== "string" || !["pending", "submitted", "held"].includes(row.status)) return fail();
    previous = BigInt(ordinal);
    const parsed = decodeBody(row.body);
    return { ordinal, action: hex(row.action), signer: hex(row.signer), channel: actualChannel, presented_ms,
      status: row.status as NativeOriginal["status"], body: parsed };
  });
  return { backend: "text-v2", scope: "own-saved-originals", next, end_exclusive: exclusive, items };
}
/** One bounded page for the owner history view. The native own-outbox
 * command supplies only this device's originals for the current channel. */
export async function readNativeOriginalPage(
  invoke: NativeInvoke,
  target: NativeHistoryTarget,
  current: () => boolean,
  cursor: { next: string; end: string | null },
): Promise<NativeOriginalPage | null> {
  if (!current()) return null;
  const raw = await invoke("get_message_page", {
    server: target.server, channel: target.channel, expectedContext: target.context,
    start: cursor.next, endExclusive: cursor.end, limit: Number(NATIVE_ORIGINAL_PAGE_SIZE),
  });
  return current() ? decodeNativeOriginalPage(raw, cursor.next, cursor.end, target.channel) : null;
}

/** A receipt identifies a candidate Create. The scoped read must cover the
 * entire interval and find every exact receipt before publishing the window.
 * Other channels can leave holes in the page's context-wide ordinal range. */
export async function readNativeCreateExtension(
  invoke: NativeInvoke, target: NativeHistoryTarget, current: () => boolean,
  previous: OriginalWindow, receipts: readonly CreateReceipt[],
  invalidate: (mutations: ReadonlyMap<string, string>) => void,
): Promise<{ window: OriginalWindow; latest: string } | null> {
  if (previous.next !== previous.end || !receipts.length) return null;
  const expected = new Map<string, string>();
  let latest: CreateReceipt | undefined;
  for (const receipt of receipts) {
    if (BigInt(receipt.ordinal) < BigInt(previous.end)) {
      if (!previous.items.some(row => row.ordinal === receipt.ordinal && row.action === receipt.action && row.body.kind === "create")) return null;
      continue;
    }
    const original = expected.get(receipt.ordinal);
    if (original !== undefined && original !== receipt.action) return null;
    expected.set(receipt.ordinal, receipt.action);
    if (!latest || BigInt(receipt.ordinal) > BigInt(latest.ordinal)) latest = receipt;
  }
  const maximum = BigInt(CREATE_EXTENSION_PAGES) * NATIVE_ORIGINAL_PAGE_SIZE;
  const receiptEnd = latest ? BigInt(latest.ordinal) + 1n : BigInt(previous.end);
  if (receiptEnd - BigInt(previous.end) > maximum) return null;
  const items: NativeOriginal[] = [];
  let next = previous.end, end: string | null = null;
  for (let turn = 0; turn < CREATE_EXTENSION_PAGES && next !== end; turn++) {
    const page = await readNativeOriginalPage(invoke, target, current, { next, end });
    if (!page || !current()) return null;
    // The native end may also include a trailing operation whose reply was
    // lost. Pin the first observed end so a later writer cannot extend the scan.
    end ??= page.end_exclusive;
    const exclusive = BigInt(end);
    const step = BigInt(next) + NATIVE_ORIGINAL_PAGE_SIZE;
    if (page.next !== String(step < exclusive ? step : exclusive)) return null;
    // An authenticated deletion or edit invalidates an older projection even
    // if a later page fails and this extension cannot be installed.
    const mutations = new Map<string, string>();
    for (const row of page.items) {
      if (row.body.kind !== "create") mutations.set(row.body.create, row.action);
    }
    if (mutations.size) invalidate(mutations);
    if (exclusive < receiptEnd || exclusive - BigInt(previous.end) > maximum) return null;
    for (const row of page.items) {
      const action = expected.get(row.ordinal);
      if (action !== undefined) {
        if (row.action !== action || row.body.kind !== "create") return null;
        expected.delete(row.ordinal);
      }
      items.push(row);
    }
    next = page.next;
  }
  if (next !== end || expected.size) return null;
  const window = mergeNativeOriginalWindow({ ...previous, end }, { start: previous.end, next, end, items }, false);
  return { window, latest: latest?.action ?? receipts[receipts.length - 1].action };
}

/** Acquire one bounded window per turn so another chat operation can run
 * before the reader asks for more. The selected end is context-wide even when
 * no item belongs to this channel. */
export async function readNativeOriginals(
  invoke: NativeInvoke,
  target: NativeHistoryTarget, current: () => boolean,
  cursor: { next: string; end: string } | null = null,
): Promise<OriginalWindow | null> {
  if (cursor) {
    const page = await readNativeOriginalPage(invoke, target, current, cursor);
    return page && { start: cursor.next, next: page.next, end: page.end_exclusive, items: page.items };
  }
  if (!current()) return null;
  const raw = await invoke("get_message_page", {
    server: target.server, channel: target.channel, expectedContext: target.context,
    latest: true, limit: Number(NATIVE_ORIGINAL_PAGE_SIZE),
  });
  if (!current()) return null;
  const end = decimal(object(raw).end_exclusive);
  const selectedEnd = BigInt(end);
  const start = String(selectedEnd > NATIVE_ORIGINAL_PAGE_SIZE ? selectedEnd - NATIVE_ORIGINAL_PAGE_SIZE : 0n);
  const page = decodeNativeOriginalPage(raw, start, end, target.channel);
  if (page.next !== end) return fail();
  return { start, next: page.next, end, items: page.items };
}
