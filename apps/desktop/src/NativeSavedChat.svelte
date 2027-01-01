<script lang="ts">
  import type { MessageFrameMotion } from "./message-frame.ts";
  import type { ServerProfile } from "./native-server-profile.ts";
  import { onDestroy, tick, untrack, type Snippet } from "svelte";
  import { nativeSearchText, nativeMessagePreview, renderNativeMessage } from "./render.ts";
  import { MAX_NATIVE_TEXT_INTENTS, nativeTextTooLong } from "./native-text-intents.ts";
  import { deliveryClass, deliveryGlyph } from "./delivery.ts";
  import { currentOtherAdmissions, NATIVE_ORIGINAL_PAGE_SIZE, NATIVE_RECEIVED_LIMIT, NativeTimelineOrder, signedReplyCounts } from "./native-text-history.ts";
  import type { NativeArchiveGaps, NativeOriginal, NativeOwnMessage, NativeReceived } from "./native-text-history";

  // Outgoing status describes the selected revision's local outbox entry.
  // The blue double tick belongs to authenticated full-roster delivery evidence.
  const outboxMarks = {
    pending: { g: "✓", cls: "d-part", tip: "Saved on this device. Sending is pending." },
    submitted: { g: "✓", cls: "d-ok", tip: "Sent from this device. Peer receipt is unconfirmed." },
    held: { g: "!", cls: "d-none", tip: "Saved on this device. This revision was held from sending." },
  } as const;
  const receivedMarks = {
    provisional: { g: "?", cls: "d-part", tip: "Received on this device. Verification is provisional." },
    proven: { g: "✓", cls: "d-ok", tip: "Received and verified on this device." },
  } as const;
  // The wire allows times that no calendar can show.
  const LAST_DATE_MS = 8640000000000000;
  /** An ordinary row shows only hours and minutes, which would hide a wrong date.
   * Not every reader can reach the title of the mark, so the date is beside it. */
  function claimedDate(stamp: string | undefined) {
    const ms = Number(stamp);
    return ms <= LAST_DATE_MS ? new Date(ms).toLocaleDateString(undefined, { dateStyle: "medium" }) : null;
  }
  function clockNote(stamp: string | undefined) {
    const note = "This sender's clock looks wrong", ms = Number(stamp);
    if (!(ms <= LAST_DATE_MS)) return note;
    return `${note}. It says ${new Date(ms).toLocaleString(undefined, { dateStyle: "full", timeStyle: "short" })}.`;
  }
  let { controls, journalFull = false, onEmojiReply, openReference, rows, roster, profileFor, face, displayAuthor, frameFor, layers, openAuthor, own = {}, readOwn, mutate, received = [], archive = null, archiveOwed = false, readArchive, retryReceived, loading, loaded, failure, more, text, busy, composerBusy, send, refresh, loadMore, change, replyTo = null, reply, debug = false, ownCursor, author = "You", mentionName = "", openLink, openFile, channel = "general", formatTime = () => "", earlier = false, ownStart, ownEnd, readEarlier, retryFailed, diagnostic = "", pending = [], inboxJump = null, saveFailed = false, saveIssues = {}, documentVisible = true, changing = [], order = new NativeTimelineOrder() }: {
    controls?: Snippet;
    journalFull?: boolean;
    onEmojiReply?: (action: string, emoji: string) => void;
    openReference?: (kind: "wiki" | "event" | "status", id: string) => void;
    profileFor?: (own: boolean, admission?: string, signer?: string) => ServerProfile | undefined;
    layers?: Snippet<[ServerProfile | undefined]>;
    frameFor?: (profile:ServerProfile | undefined, own:boolean, arriving:boolean) => {bubble:string; motion:MessageFrameMotion; style:string};
    openAuthor?: (own:boolean, admission?:string, signer?:string) => void;
    face?: Snippet<[ServerProfile | undefined,string]>;
    displayAuthor?: Snippet<[ServerProfile | undefined,string]>;
    roster?: readonly { admission: string; you: boolean }[];
    rows: NativeOriginal[]; received?: NativeReceived[]; loading: boolean; loaded:boolean;failure:string|null;more: boolean; text: string; busy: boolean;
    debug?: boolean; ownCursor?: string;
    author?: string; channel?: string; formatTime?: (ms: number) => string;
    mentionName?: string | string[]; openLink?: (url: string) => void; openFile?: (cid: string) => void;
    earlier?: boolean; ownStart?: string; ownEnd?: string; readEarlier?: (background?: boolean) => void; retryFailed?: () => void;
    documentVisible?: boolean;
    diagnostic?: string; pending?: string[];
    /** Revisions that a queued edit or deletion is about to replace. */
    changing?: string[];
    /** The places of rows dated ahead. App keeps them while this pane is unmounted. */
    order?: NativeTimelineOrder;
    saveIssues?: Record<string, import("./native-text-driver").NativeSaveIssue>;
    inboxJump?: string | null;
    composerBusy?: boolean;
    saveFailed?: boolean;
    own?: Record<string, NativeOwnMessage>;
    readOwn?: (action: string) => void;
    /** Return false when the change was not retained. The form then stays open. */
    mutate?: (action: string, revision: string, text: string | null) => unknown;
    archive?: { items: NativeReceived[]; note: string | null; loading: boolean; more: boolean;
      after?: string | null; reviewedAfter?: string | null; retry?: boolean; unsettled?: boolean; atCapacity?: boolean;
      /** Set once the reader has widened the window. */
      limit?: number;
      /** Rows still waiting for a body. The first one shows the scan's progress after the index ends. */
      wanted?: string[];
      /** What the scan could not read, and whether it stopped trying for any of it. */
      gaps?: NativeArchiveGaps } | null;
    /** A scan from the first page is still to come. A waiting message goes before it. */
    archiveOwed?: boolean;
    readArchive?: (append: boolean) => void;
    /** Ask again for the messages that the last scan gave up and for those that
     * wait for a save. False if only a new scan can find them. */
    retryReceived?: () => boolean;
    send: () => void; refresh: () => void; loadMore: () => void; change: (value: string) => void;
    replyTo?: string | null; reply?: (action: string | null) => void;
  } = $props();
  function activateText(event: MouseEvent | KeyboardEvent) {
    if (!(event.target instanceof Element)) return;
    const control = event.target.closest<HTMLElement>("[data-spoiler]:not(.revealed), [data-fx-conceal]:not(.revealed)")
      ?? event.target.closest<HTMLElement>("[data-external-url], [data-native-file], [data-native-wiki], [data-native-status], [data-native-event]");
    if (!control || !viewport.contains(control)) return;
    const url = control.dataset.externalUrl;
    if ("key" in event && (event.repeat || !(event.key === "Enter" || (!url && event.key === " ")))) return;
    event.preventDefault();
    if (control.dataset.nativeFile) openFile?.(control.dataset.nativeFile);
    else if (control.dataset.nativeWiki) openReference?.("wiki", control.dataset.nativeWiki);
    else if (control.dataset.nativeStatus) openReference?.("status", control.dataset.nativeStatus);
    else if (control.dataset.nativeEvent) openReference?.("event", control.dataset.nativeEvent);
    else if (url) openLink?.(url);
    else {
      control.classList.add("revealed");
      control.removeAttribute("aria-label");
      control.firstElementChild?.removeAttribute("aria-hidden");
    }
  }
  function messageControls(node: HTMLElement) {
    node.addEventListener("click", activateText);
    node.addEventListener("keydown", activateText);
    return { destroy() {
      node.removeEventListener("click", activateText);
      node.removeEventListener("keydown", activateText);
    } };
  }
  // Echoes belong only to this mounted conversation. The token correlates a
  // local press with its checked native result; it is never a reply/edit ID.
  type Echo = { token: string; text: string; action: string | null };
  let echoes = $state.raw<Echo[]>([]);
  export function startEcho(token: string, text: string) {
    if (retired || echoes.some(echo => echo.token === token)) return;
    echoes = [...echoes, {token, text, action:null}].slice(-MAX_NATIVE_TEXT_INTENTS);
  }
  export function finishEcho(token: string, action: string | null) {
    if (retired || !echoes.some(echo => echo.token === token)) return;
    echoes = action === null ? echoes.filter(echo => echo.token !== token)
      : echoes.map(echo => echo.token === token ? {...echo, action} : echo);
  }
  export function reconcileEchoWindow(rows: NativeOriginal[]) {
    if (retired || !echoes.some(echo => echo.action !== null)) return;
    // A successful window may no longer contain a saved Create (e.g. paging
    // into older history). Keep the provisional text only for covered Creates.
    const creates = new Set(rows.filter(row => row.body.kind === "create").map(row => row.action));
    echoes = echoes.filter(echo => !echo.action || creates.has(echo.action));
  }
  export function dismissEchoAction(action: string) {
    if (!retired && echoes.some(echo => echo.action === action)) echoes = echoes.filter(echo => echo.action !== action);
  }

  const ownRows = $derived(rows.filter(row => row.body.kind === "create"));
  function showOwn(action: string) {
    const selected = own[action];
    return !selected || selected.scanning || selected.item !== null;
  }
  const shownOwn = $derived(ownRows.filter(row => showOwn(row.action)));
  // Live projections supersede archived copies. Exclude every local ordinal
  // (including hidden revisions) before using this index for reply quotes.
  const localActions = $derived(new Set(rows.map(row => row.action)));
  const incomingByAction = $derived.by(() => {
    const index = new Map<string, NativeReceived>();
    for (const item of [...(archive?.items ?? []), ...received]) {
      if (!localActions.has(item.action)) index.set(item.action, item);
    }
    return index;
  });
  const incoming = $derived([...incomingByAction.values()]);
  const visibleEchoes = $derived(echoes.filter(echo => !echo.action || (
    (!own[echo.action] || own[echo.action].scanning) && !incomingByAction.has(echo.action)
    && !rows.some(row => (row.body.kind === "edit" || row.body.kind === "delete") && row.body.create === echo.action)
  )));
  // A selected edit, deletion or received copy permanently supersedes the
  // local preview. A Busy response or an unfinished scan carries no such fact.
  $effect(() => { if (visibleEchoes.length !== echoes.length) echoes = visibleEchoes; });
  const otherPending = $derived(pending.filter(token => !visibleEchoes.some(echo => echo.token === token)).length);
  // Only pending tokens in this exact conversation can explain a delayed save.
  const issues = $derived(pending.map(token => saveIssues[token]));
  const echoActions = $derived(new Set(visibleEchoes.map(echo => echo.action)));
  const replyCounts = $derived(signedReplyCounts(roster, incoming));
  const otherAdmissions = $derived(currentOtherAdmissions(roster));
  function ownMark(revision: string, status: keyof typeof outboxMarks, holders: readonly string[] = []) {
    const replies = replyCounts.get(revision);
    const copies = new Set(holders.filter(holder => otherAdmissions.has(holder)));
    const count = new Set([...copies, ...(replies ?? [])]).size;
    if (!count || status === "held") return outboxMarks[status];
    const peers = otherAdmissions.size;
    const replyOnly = count - copies.size;
    let tip = peers === 1 ? "The other member replied to this message." : `${count} of ${peers} other members replied to this message.`;
    if (copies.size) {
      tip = peers === 1 ? "The other member returned a verified copy of this revision."
        : `${copies.size} of ${peers} other members returned a verified copy of this revision.`;
      if (replyOnly) tip += ` ${replyOnly} more ${replyOnly === 1 ? "member" : "members"} replied to this message.`;
    }
    const verdict = count === peers ? "everyone" : "partial";
    return {
      g: deliveryGlyph(verdict), cls: deliveryClass(verdict),
      tip,
    };
  }
  // Timestamps order the display only. The native owner alone chooses revisions,
  // permissions and reply targets. Historical replies with no clock sort last.
  // Sort only when the underlying window changes. Resolving one visible
  // revision can hide a row, but cannot change any Create's position.
  const settled = $derived(!archive || (!archive.loading && !archive.more && !archive.wanted?.length));
  const liveActions = $derived(new Set(received.map(item => item.action)));
  const ordered = $derived(order.arrange([
    ...ownRows.map(row => ({ action: row.action, original: row, item: null, stamp: row.presented_ms, signer: row.signer, received: false, live: false })),
    ...incoming.map(item => ({ action: item.action, original: null, item, stamp: item.presentation?.presented_ms,
      signer: item.presentation?.signer, received: true, live: liveActions.has(item.action) })),
  ], settled));
  const timeline = $derived(ordered.filter(row => !row.original || (showOwn(row.action) && !echoActions.has(row.action))));
  let viewport: HTMLUListElement;
  let visible = $state.raw(new Set<string>());
  let attempts = $state.raw(new Map<string, number>());
  let pageBudget = $state(16);
  // Native serves the received archive in hash order, so the newest message can
  // be in any page. Each scan has its own budget for the whole bounded archive.
  // Neither the scroll position nor the sixteen-page budget can end it early.
  // One pass over the index and one body for every row are enough for any scan.
  const archivePageLimit = NATIVE_RECEIVED_LIMIT / 4;
  let archiveBudget = $state(archivePageLimit);
  // `more` is still false while App reads the first page, so only the cursor
  // shows that a new scan has begun. A wider window keeps the cursor and only
  // fetches more bodies.
  const archiveStart = $derived(!archive?.after);
  const archiveLimit = $derived(archive?.limit);
  $effect(() => { void archiveStart; void archiveLimit; archiveBudget = archivePageLimit; });
  // The number of skipped records is part of the key, so rereads that succeed do
  // not use up the tries. A read that fails or is busy keeps its back-off.
  const archiveKey = $derived(`archive:${archive?.after}/${archive?.reviewedAfter}/${archive?.wanted?.[0]}/${archive?.gaps?.skipped.length ?? 0}`);
  // Older rows are on their way. This stays true between the pages of a scan and
  // through its short retries, so the top line does not flicker. It gives way to
  // the button when the scan stops trying, so the reader can ask again.
  const loadingOlder = $derived(!!archive?.more && (earlier || !!archive.limit)
    && (archive.loading || (archiveBudget > 0 && (attempts.get(archiveKey) ?? 0) < 3)));
  // The scan gave up on a message that is in the archive. While any of them still
  // has a turn left, nothing is said. A deleted or hidden message is read without
  // an error, so it is never counted here.
  const unreadable = $derived(!!archive?.gaps?.missing && !archive.gaps.skipped.length);
  // Retain the previous 16 × 128 ordinal search reach for sparse own history.
  // Each smaller visit releases the native lane before scheduling another.
  const sparseSearchLimit = Number(2048n / NATIVE_ORIGINAL_PAGE_SIZE);
  let sparseSearchBudget = $state(sparseSearchLimit);
  // Renew the automatic budget only for a new snapshot. A focus event or
  // repeated retry cannot start another full scan of the same snapshot.
  $effect(() => {
    void ownEnd;
    sparseSearchBudget = sparseSearchLimit;
  });
  function sparseDelay() {
    const visited = sparseSearchLimit - sparseSearchBudget;
    // A nearby Create appears quickly. Longer searches gradually leave more
    // time for queued sends, Studio and other work between native turns.
    return visited < 4 ? 16 : visited < 16 ? 50 : visited < 64 ? 100 : 200;
  }
  let reading = $state(false);
  const unfinishedScan = $derived(!!archive && !!(archive.more || archive.retry));
  // The scan has more to read but has used up its tries, so it now waits a minute.
  // An empty chat would look broken for that long, and a half loaded one complete.
  const stalled = $derived(unfinishedScan && !!readArchive && !archive?.loading && !reading
    && ((attempts.get(archiveKey) ?? 0) >= 3 || archiveBudget <= 0));
  // The reader pressed the refresh button and that scan has not ended yet.
  let refreshing = $state(false);
  // That scan brought everything in. Said for a moment, then the line is empty.
  let refreshed = $state(false);
  // What the button is for, besides its own scan. A full history does not take it
  // away: changes to messages that are already saved can still arrive.
  const needsRefresh = $derived(unreadable || stalled || !!archive?.unsettled);
  let refreshButton = $state<HTMLButtonElement>();
  $effect(() => {
    if (archive?.loading || (unfinishedScan && !stalled)) return;
    const done = !needsRefresh, complete = done && !!archive && !archive.unsettled && !archiveOwed;
    untrack(() => {
      if (!refreshing) return;
      // The button goes now. Its focus would fall back to the top of the app, so
      // hand it to the message list. That has to happen before the next line.
      if (done && refreshButton && document.activeElement === refreshButton) focusMessages();
      refreshed = complete;
      refreshing = false;
    });
  });
  function focusMessages() {
    const list = viewport;
    // Focusable for this one visit only, so that Tab finds the list as before.
    list.tabIndex = -1;
    list.addEventListener("blur", () => list.removeAttribute("tabindex"), { once: true });
    list.focus({ preventScroll: true });
  }
  $effect(() => {
    if (!refreshed) return;
    const timer = setTimeout(() => { refreshed = false; }, 5000);
    return () => clearTimeout(timer);
  });
  function refreshReceived() {
    if (refreshing) return;
    refreshing = true;
    refreshed = false;
    // A stalled scan goes on from where it is. One that gave messages up reads
    // those again and keeps the rest on screen. Any other one starts over.
    const resumed = stalled;
    resume();
    if (!resumed && !retryReceived?.()) readArchive?.(false);
  }
  let scanning = $state("");
  // Remember which snapshot was searched. Replaying the scanned edits forward
  // could evict the recovered Create from the bounded window and start a loop.
  let searchedEnd = $state<string | null>(null);
  const searchedBack = $derived(searchedEnd === (ownEnd ?? ""));
  // Live notices may also update an existing projection. Animate only the first
  // appearance of a live action, never a backfilled archive or initial mount.
  let previousLive: Set<string> | undefined;
  let liveArrivals = $state.raw(new Set<string>());
  $effect(() => {
    const live = new Set(received.map(message => message.action));
    if (previousLive) liveArrivals = new Set([...live].filter(id => !previousLive!.has(id)));
    previousLive = live;
  });
  let retired = false;
  onDestroy(() => { retired = true; echoes = []; clearTimeout(gestureTimer); });
  let followTail = true;
  type Edge = "earlier" | "newer";
  let edgeRequest = $state<Edge | null>(null);
  let gesture: Edge | "scrollbar" | null = null;
  let gestureTimer: ReturnType<typeof setTimeout> | undefined;
  let lastTop = 0;
  let touchY = 0;
  let inputRevision = 0;
  // A request can outlive the scan it waited for. If that scan found nothing
  // older, drop it, or it would widen the window at some later moment.
  $effect(() => { if (edgeRequest === "earlier" && !earlier && !loadingOlder) edgeRequest = null; });
  function noteDirection(edge: Edge) {
    inputRevision++;
    gesture = edge;
    clearTimeout(gestureTimer);
    gestureTimer = setTimeout(() => { if (gesture === edge) gesture = null; }, 350);
    pageBudget = 16;
    if (edgeRequest !== edge) edgeRequest = null;
    checkEdge(edge);
  }
  function checkEdge(edge: Edge) {
    if (!viewport) return;
    if (edge === "earlier" && earlier && viewport.scrollTop <= 32) edgeRequest = edge;
    if (edge === "newer" && more && viewport.scrollHeight - viewport.clientHeight - viewport.scrollTop <= 32) edgeRequest = edge;
  }
  function scrolled(event: Event) {
    // Chromium can deliver a queued scroll while Inbox replaces this list.
    // Its old element has no authority to page the newly selected timeline.
    if (retired || !viewport || event.currentTarget !== viewport) return;
    const top = viewport.scrollTop;
    followTail = !more && viewport.scrollHeight - viewport.clientHeight - top < 32;
    // Scroll anchoring, an Inbox jump and our own initial scroll also emit
    // scroll events. Only a reader gesture can request another window.
    if (gesture === "scrollbar") {
      if (top !== lastTop) checkEdge(top < lastTop ? "earlier" : "newer");
    } else if (gesture) checkEdge(gesture);
    lastTop = top;
  }
  function noteScrollKey(event: KeyboardEvent) {
    if (event.target !== viewport || event.defaultPrevented || event.altKey || event.ctrlKey || event.metaKey) return;
    if (["PageUp", "ArrowUp", "Home"].includes(event.key)) noteDirection("earlier");
    if (["PageDown", "ArrowDown", "End"].includes(event.key)) noteDirection("newer");
  }
  function beginScrollbar(event: PointerEvent) {
    if (event.target !== viewport || event.pointerType === "touch" || event.button !== 0) return;
    const left = viewport.getBoundingClientRect().left + viewport.clientLeft;
    if (event.clientX >= left && event.clientX < left + viewport.clientWidth) return;
    gesture = "scrollbar";
    inputRevision++;
  }
  function endScrollbar() {
    if (gesture === "scrollbar") gesture = null;
  }
  async function readEdge(edge: Edge) {
    edgeRequest = null;
    gesture = null;
    const revision = inputRevision;
    followTail = false;
    searchedEnd = ownEnd ?? "";
    // Keep the boundary message on screen in either direction, including
    // when the bounded window drops rows from its opposite end.
    const bounds = viewport.getBoundingClientRect();
    const rows = [...viewport.querySelectorAll<HTMLElement>("li[id]")];
    if (edge === "newer") rows.reverse();
    const anchor = rows.find(row => {
      const rect = row.getBoundingClientRect();
      return rect.bottom > bounds.top && rect.top < bounds.bottom;
    });
    const top = anchor?.getBoundingClientRect().top;
    if (edge === "newer") await loadMore();
    else await readEarlier?.();
    await tick();
    if (!retired && revision === inputRevision && anchor && viewport.contains(anchor) && top !== undefined) {
      viewport.scrollTop += anchor.getBoundingClientRect().top - top;
    }
  }

  async function readSparsePage() {
    const start = ownStart, end = ownEnd;
    await readEarlier?.(true);
    if (!retired && ownEnd === end && ownStart !== start) searchedEnd = end ?? "";
  }
  $effect.pre(() => {
    // Keep the conversation at its latest message until the reader scrolls away.
    // A historical page arriving must not move someone who is reading upthread.
    void timeline; void visibleEchoes;
    // Opening an Inbox reply owns the scroll position until the reader returns to the tail.
    if (inboxJump) { followTail = false; gesture = null; }
    const list = viewport;
    if (list && followTail) void tick().then(() => { if (!retired && followTail) list.scrollTop = list.scrollHeight; });
  });

  // Fetch selected revisions only for rows near the viewport. Never render a raw
  // original as a placeholder: an edit or deletion may already supersede it.
  function dueSelection(action: string) {
    const selected = own[action];
    return !selected || selected.scanning || selected.refreshPending || pollDue.has(action);
  }
  // Keep watching a readable pending row too. Its tick can still change.
  function needsSelection(action: string) {
    return dueSelection(action) || own[action]?.item?.status === "pending";
  }

  // Native sends a notice when an outbox entry settles, and App rereads that row
  // at once. This slow poll is only for a notice that was lost. It rereads
  // visible pending rows through the same serial scheduler, and stops when they
  // settle, the chat hides or a row has used its own budget. Scrolling a row
  // away and back does not renew that budget. Only `resume` does.
  const pollLimit = 30;
  let pollDue = $state.raw(new Set<string>());
  let polled = $state.raw(new Map<string, number>());
  const pollKey = $derived(shownOwn.filter(row => visible.has(row.action) && own[row.action]?.item?.status === "pending"
    && (polled.get(row.action) ?? 0) < pollLimit).map(row => row.action).join());
  $effect(() => {
    if (!pollKey || !readOwn || !documentVisible) return;
    const waiting = pollKey.split(","), spent = polled;
    // Ordinary sends settle within seconds. A row's first poll comes sooner.
    const fresh = waiting.filter(action => !spent.has(action));
    const actions = fresh.length ? fresh : waiting;
    const timer = setTimeout(() => {
      pollDue = new Set(actions);
      // Keep counts only for loaded rows that may still be waiting. That bounds
      // the map, and a row that settled and was edited later can be polled again.
      const open = ownRows.map(row => row.action)
        .filter(action => { const status = own[action]?.item?.status; return !status || status === "pending"; });
      polled = new Map(open.filter(action => spent.has(action) || pollDue.has(action))
        .map(action => [action, (spent.get(action) ?? 0) + Number(pollDue.has(action))]));
    }, fresh.length ? 20000 : 60000);
    return () => clearTimeout(timer);
  });

  function observe(node: HTMLElement, initial: string | null) {
    let stop: (() => void) | undefined;
    let watched: string | null = null;
    function update(key: string | null) {
      // Svelte can call this again with the same key. Starting over would
      // briefly mark a row on screen as hidden and delay its read.
      if (key === watched) return;
      watched = key;
      stop?.();
      stop = undefined;
      if (key === null) return;
      let active = true;
      const mark = (value: boolean) => {
        if (visible.has(key) === value) return;
        const next = new Set(visible);
        if (value) next.add(key); else next.delete(key);
        visible = next;
      };
      const observer = typeof IntersectionObserver === "undefined" ? null : new IntersectionObserver(([entry]) => {
        if (active) mark(entry.isIntersecting);
      }, { root: node.closest(".native-saved-rows"), rootMargin: "100px" });
      if (observer) observer.observe(node); else mark(true);
      stop = () => { active = false; observer?.disconnect(); mark(false); };
    }
    update(initial);
    return { update, destroy() { stop?.(); } };
  }

  // Keep physical requests serial. An unchanged cursor/revision gets three
  // spaced attempts. A stream of advancing empty pages also has a finite budget.
  const work = $derived.by(() => {
    const jobs: { key: string; run: () => void; page?: boolean; archivePage?: boolean; sparseSearch?: boolean; interactive?: boolean; missingBody?: boolean }[] = [];
    if (failure) jobs.push({ key: "originals:" + (ownCursor ?? ""), run: retryFailed ?? refresh });
    for (const row of shownOwn) {
      if (visible.has(row.action) && readOwn && dueSelection(row.action)) {
        jobs.push({ key: row.action, run: () => readOwn?.(row.action), missingBody: !own[row.action] });
      }
    }
    // An edit-only own tail may refer to a Create well before this window.
    // Received rows cannot satisfy the search for a local Create candidate.
    // A running scan leaves no turn to widen the received window. When own history
    // has nothing older either, a request for more waits until the scan ends.
    if (!failure && edgeRequest === "earlier" && earlier && readEarlier && (!loadingOlder || (ownStart && ownStart !== "0"))) {
      jobs.push({ key: "reader-earlier:" + ownStart, run: () => readEdge("earlier"), page: true, interactive: true });
    } else if (!failure && edgeRequest === "newer" && more) {
      jobs.push({ key: "reader-newer:" + ownCursor, run: () => readEdge("newer"), page: true, interactive: true });
    } else if (!failure && !shownOwn.length && readEarlier && ownStart && ownStart !== "0") {
      jobs.push({ key: "earlier:" + ownStart, run: readSparsePage, sparseSearch: true });
    } else if (visible.has("next") && more && !failure && !searchedBack) {
      jobs.push({ key: "originals:" + ownCursor, run: loadMore, page: true });
    }
    if (archive && readArchive && (archive.retry || archive.more)) {
      jobs.push({ key: archiveKey, run: () => readArchive?.(true), archivePage: true });
    }
    return jobs;
  });
  // Native keeps one revision scan, and a read of another message starts it over.
  // Finish it first, also while its row still shows the text read before.
  function unfinished(action: string) {
    const selected = own[action];
    return !!selected && (selected.scanning || !!selected.partial);
  }
  // One turn covers up to 128 later operations. The limit is for an outbox that
  // stays occupied: native reports that as an unfinished scan too, and the other
  // rows must still get their turn.
  const scanTurns = 32;
  const nextRead = $derived.by(() => {
    const eligible = work.filter(job => (attempts.get(job.key) ?? 0) < 3 && (!job.page || pageBudget > 0)
      && (!job.archivePage || archiveBudget > 0) && (!job.sparseSearch || sparseSearchBudget > 0));
    return eligible.find(job => job.interactive)
      ?? work.find(job => job.key === scanning && unfinished(job.key) && (attempts.get(job.key) ?? 0) < scanTurns)
      ?? eligible.filter(job => !job.sparseSearch).sort((a,b) => (attempts.get(a.key) ?? 0) - (attempts.get(b.key) ?? 0))[0]
      ?? eligible.find(job => job.sparseSearch);
  });
  function renewReads() {
    pageBudget = 16;
    archiveBudget = Math.max(archiveBudget, 16);
    attempts = new Map();
  }
  // The reader came back or asked for something. Pending rows get a new budget
  // here only, so that the quiet retry below cannot keep polling them forever.
  function resume() {
    renewReads();
    polled = new Map();
  }
  // Some read has used up its tries. This is a plain yes or no on purpose: the
  // timer below starts when it turns true, and nothing else may move it. The poll
  // of a pending message comes round as often, and would put it off each time.
  const resting = $derived(work.some(job => {
    const count = attempts.get(job.key) ?? 0;
    if (job.key === scanning && unfinished(job.key) && count < scanTurns) return false;
    return job.sparseSearch ? sparseSearchBudget > 0 && count >= 3
      : count >= 3 || (!!job.page && pageBudget <= 0) || (!!job.archivePage && archiveBudget <= 0);
  }));
  $effect(() => {
    // Sustained contention gets a quiet, slow retry; no open dialog owns recovery.
    if (!resting || !documentVisible) return;
    const timer = setTimeout(renewReads, 60000);
    return () => clearTimeout(timer);
  });
  $effect(() => {
    const job = nextRead;
    if (!job || !documentVisible || reading || loading || busy || archive?.loading) return;
    const count = attempts.get(job.key) ?? 0;
    // Yield between serial reads so a queued send can take the next turn.
    // Only the first visible body read or explicit page gesture gets the
    // short delay. Keep background polls, scans and retry backoff separate.
    const firstDelay = job.sparseSearch ? sparseDelay() : job.interactive || job.missingBody ? 16 : 160;
    const timer = setTimeout(async () => {
      if (retired || !documentVisible || document.visibilityState === "hidden" || job !== nextRead || busy || loading || archive?.loading) return;
      reading = true;
      // Keep only currently actionable keys. Resolved/deleted rows release their budget.
      const retained = new Map(work.map(task => [task.key, attempts.get(task.key) ?? 0]));
      retained.set(job.key, count + 1);
      attempts = retained;
      if (job.page) pageBudget--;
      if (job.archivePage) archiveBudget--;
      // One read answers a poll. A failed one waits for the next slow turn.
      if (pollDue.has(job.key)) pollDue = new Set([...pollDue].filter(action => action !== job.key));
      if (job.sparseSearch) sparseSearchBudget--;
      try {
        await job.run();
        if (!retired) {
          // A page the reader asked for leaves the native scan where it is.
          if (!job.interactive) scanning = unfinished(job.key) ? job.key : "";
          // A later append can request another poll of the same pending tick.
          // Each successful selection finishes its own retry budget. So does a
          // scan that ended: its next fault is a new one and gets quick tries.
          if (job.archivePage ? !unfinishedScan : own[job.key] && !dueSelection(job.key)) {
            const remaining = new Map(attempts);
            remaining.delete(job.key);
            attempts = remaining;
          }
        }
      } finally { if (!retired) reading = false; }
    }, [firstDelay, 800, 3200][Math.min(2, count)]);
    return () => clearTimeout(timer);
  });
  const replyText = $derived((replyTo && own[replyTo]?.item?.text)
    || received.find(row => row.action === replyTo)?.text || archive?.items.find(row => row.action === replyTo)?.text);
  let changeTarget = $state<{ action: string; revision: string; editing: boolean } | null>(null);
  let editText = $state("");
  function begin(action: string, revision: string, text: string | null) {
    changeTarget = { action, revision, editing: text !== null };
    editText = text ?? "";
  }
  function cancel() {
    changeTarget = null;
    editText = "";
  }
  $effect(() => {
    // A receipt retires the projection until it is read again. Only a completed
    // selection of another revision, or a deletion, ends an edit in progress.
    const selected = changeTarget && own[changeTarget.action];
    if (selected && !selected.scanning && selected.item?.revision !== changeTarget?.revision) cancel();
  });
  // Never pass an oversized replacement through the persisted-request decoder.
  // It reports a corrupt journal and cannot recover text cleared by cancel().
  const editOversize = $derived(nativeTextTooLong(editText));
  function submit() {
    if (busy || journalFull || !changeTarget || !mutate || own[changeTarget.action]?.item?.revision !== changeTarget.revision) return;
    const { action, revision, editing } = changeTarget;
    if (editing && (!editText.trim() || editOversize)) return;
    const value = editing ? editText : null;
    // Close only after the change is retained. The queue can be full, or a read
    // can have started since the button was drawn.
    if (mutate(action, revision, value) !== false) cancel();
  }
  // Pins are bounded action IDs for this mounted conversation only. Never
  // retain old bodies or expose hidden text in a search result.
  let pins = $state<string[]>([]);
  let findMode = $state<"search" | "pins" | null>(null);
  let findInput = $state<HTMLInputElement>();
  let query = $state("");
  let selectedAction = $state<string>();
  // Own bodies are fetched on demand near the viewport. A zero count
  // must not imply those unread rows were searched.
  const unsearched = $derived(findMode === "search"
    ? timeline.filter(row => row.original && !own[row.action]?.item).length : 0);
  // Cache only within the current view. Typing in the search field does
  // not reparse every message, and closing search releases the index.
  // Weak keys do not keep retired rows alive. A receipt or neighbouring
  // body loading should not reparse every unchanged message.
  const searchCache = new WeakMap<object, { source: string; text: string }>();
  const searchable = $derived.by(() => {
    if (findMode !== "search") return new Map<string,string>();
    const index = new Map<string,string>();
    for (const row of timeline) {
      const item = row.original ? own[row.action]?.item : row.item;
      if (!item?.text) continue;
      let entry = searchCache.get(item);
      if (entry?.source !== item.text) {
        entry = { source: item.text, text: nativeSearchText(item.text).toLowerCase() };
        searchCache.set(item, entry);
      }
      index.set(row.action, entry.text);
    }
    return index;
  });
  const hits = $derived.by(() => {
    if (!findMode) return [];
    const term = query.trim().toLowerCase();
    return timeline.filter(row => findMode === "pins"
      ? pins.includes(row.action) && !!(row.original ? own[row.action]?.item?.text : row.item?.text)
      : term && searchable.get(row.action)?.includes(term));
  });
  // Loading an earlier body must not move a selected result.
  const matchIndex = $derived(Math.max(0, hits.findIndex(row => row.action === selectedAction)));
  const selectedHit = $derived(hits[matchIndex]?.action);
  function revealHit() {
    if (!selectedHit) return;
    selectedAction = selectedHit;
    followTail = false;
    gesture = null;
    document.getElementById("native-message-" + selectedHit)?.scrollIntoView({block:"center"});
    // No scroll event fires if the last match is already visible.
    if (viewport) followTail = !more && viewport.scrollHeight - viewport.clientHeight - viewport.scrollTop < 32;
  }
  export function openFind(pinned = false, initial = "") {
    findMode = pinned ? "pins" : "search";
    query = initial;
    selectedAction = undefined;
    void tick().then(() => { findInput?.focus(); if (pinned || initial) revealHit(); });
  }
  function nextHit(step: number) {
    if (!hits.length) return;
    selectedAction = hits[(matchIndex + step + hits.length) % hits.length].action;
    revealHit();
  }
  function submitMessage() {
    if (!(composerBusy ?? busy) && text.trim()) send();
  }
</script>

<svelte:window ononline={resume} onfocus={resume} onkeydown={noteScrollKey} onpointerup={endScrollbar} onpointercancel={endScrollbar}/>
<section class="native-saved-chat" aria-label="Chat messages">
  {#if debug}
    <aside aria-label="Chat diagnostics">
      {#if failure}<p>{failure}</p>{/if}
      {#if archive?.note}<p>{archive.note}</p>{/if}
      {#if diagnostic}<p>{diagnostic}</p>{/if}
      <button onclick={() => { resume(); refresh(); }} disabled={busy || loading || archive?.loading}>Refresh local messages</button>
      {#if readArchive}<button onclick={() => { resume(); readArchive?.(false); }} disabled={busy || loading || archive?.loading}>Refresh received messages</button>{/if}
    </aside>
  {/if}
  {#if findMode}
    <div class="native-find">
      {#if findMode === "search"}
        <input type="search" aria-label="Search loaded messages" placeholder="Search loaded messages" bind:this={findInput}
          value={query} oninput={e => { query=e.currentTarget.value; selectedAction=undefined; void tick().then(revealHit); }}
          onkeydown={e => {
            if (e.key === "Escape") { e.stopPropagation(); findMode=null; }
            if (e.key === "Enter") nextHit(e.shiftKey ? -1 : 1);
          }} />
      {:else}<span>Pins in this view</span>{/if}
      <small role="status">{hits.length ? (matchIndex % hits.length) + 1 : 0} / {hits.length}{#if unsearched}{" "}({unsearched} not searched){/if}</small>
      <button type="button" class="ghost small" aria-label="Previous match" disabled={!hits.length} onclick={() => nextHit(-1)}>↑</button>
      <button type="button" class="ghost small" aria-label="Next match" disabled={!hits.length} onclick={() => nextHit(1)}>↓</button>
      <button type="button" class="ghost small" aria-label="Close search" onclick={() => findMode=null}>×</button>
    </div>
  {/if}
  <ul class="native-saved-rows messages" aria-busy={loading} bind:this={viewport} use:messageControls
    onwheel={(e) => { if (e.deltaY) noteDirection(e.deltaY < 0 ? "earlier" : "newer"); }}
    onpointerdown={beginScrollbar}
    ontouchstart={(e) => { touchY = e.touches[0]?.clientY ?? 0; }}
    ontouchmove={(e) => { const y = e.touches[0]?.clientY; if (y !== undefined && y !== touchY) { noteDirection(y > touchY ? "earlier" : "newer"); touchY = y; } }}
    onscroll={scrolled}>
    <!-- One element for both states and never disabled, so that a reader who
         pressed it from the keyboard keeps their focus. A press during a scan
         reads the next page of own history between two pages of the scan, or
         waits until the scan ends. -->
    {#if (earlier || loadingOlder) && readEarlier}<li class="message-window-edge"><button class="ghost small" class:loading-older={loadingOlder} aria-busy={loadingOlder}
      onclick={() => { resume(); edgeRequest = "earlier"; }}>{loadingOlder ? "Loading older messages" : "Earlier messages"}</button></li>{/if}
    {#if failure && !timeline.length && !visibleEchoes.length}<li class="muted" role="status">Couldn’t load your messages.</li>
    {:else if !timeline.length && !visibleEchoes.length && (!loaded || loading || archive?.loading || archiveOwed || (unfinishedScan && !stalled))}<li class="muted">Loading messages…</li>
    {:else if !timeline.length && !visibleEchoes.length && !earlier && !more && !archive?.more && !archive?.retry && !archive?.unsettled && !unreadable && loaded}<li class="muted">No messages on this device yet.</li>{/if}
    {#each timeline as row (row.action)}
      {@const view = row.original ? own[row.action]?.item : null}
      {@const mark = view ? ownMark(view.revision, view.status, view.holders) : row.item ? receivedMarks[row.item.certainty] : null}
      {@const signer = row.item?.presentation?.signer}
      {@const profile = profileFor?.(!!row.original, row.item?.presentation?.author_admission, row.original?.signer ?? signer)}
      {@const name = profile?.name || (row.original ? author : signer?.slice(0, 12) ?? "Member")}
      {@const frame = frameFor?.(profile,!!row.original,liveArrivals.has(row.action))}
      {@const parent = row.original?.body.kind === "create" ? row.original.body.reply_to : row.item?.presentation?.reply_to}
      <!-- Primitive dependencies keep unrelated arrivals and receipt updates
           out of Markdown parsing, sanitization and concealed quote parsing. -->
      {@const body = view?.text ?? row.item?.text ?? ""}
      {@const quote = parent ? own[parent]?.item?.text ?? incomingByAction.get(parent)?.text ?? "Earlier message" : null}
      {@const stamp = row.stamp}
      <li id={"native-message-" + row.action} class:own-message={!!row.original} class:search-current={selectedHit === row.action}
        class={frame?.motion && frame.motion !== "none" ? "message-arrival arrival-" + frame.motion : ""}
        class:has-bubble={!!frame?.bubble} style={frame?.style}
        use:observe={row.original && readOwn && needsSelection(row.action) ? row.action : null}>
        <span class="t t-head"><button type="button" class="gutter-avatar" disabled={!openAuthor || (!row.original && !profile)} title="View profile" onclick={() => openAuthor?.(!!row.original,row.item?.presentation?.author_admission,signer)}>{#if face}{@render face(profile,name)}{:else}<span class="avatar fallback">{name.slice(0,1).toUpperCase()}</span>{/if}</button></span>
        <div class="m-body">
          {#if frame?.bubble && layers}{@render layers(profile)}{/if}
          <span class="author"><strong title={signer}>{#if displayAuthor}{@render displayAuthor(profile,name)}{:else}{name}{/if}</strong>
            {#if stamp && Number(stamp) <= LAST_DATE_MS}<span class="time">{formatTime(Number(stamp))}</span>{/if}
            {#if row.misdated}{@const note = clockNote(stamp)}{@const date = claimedDate(stamp)}{#if date}<span class="time">{date}</span>{/if}<span class="clock-mark" role="img" aria-label={note} title={note}>◷</span>{/if}
            {#if mark}<span class={"dtick " + mark.cls} role="img" aria-label={mark.tip} title={mark.tip}>{mark.g}</span>{/if}
          </span>
          {#if quote !== null}<span class="reply-quote">↰ {quote ? nativeMessagePreview(quote, 80) : "Empty message"}</span>{/if}
          {#if view && changeTarget?.action === row.action && changeTarget.revision === view.revision}
            <form class="msg-edit" onsubmit={(event) => { event.preventDefault(); submit(); }}>
              {#if changeTarget.editing}<textarea aria-label="Edit message" bind:value={editText}></textarea>{:else}<p>Delete this message?</p>{/if}
              <button type="submit" disabled={busy || journalFull || (changeTarget.editing && (!editText.trim() || editOversize))}>{changeTarget.editing ? "Save edit" : "Delete message"}</button>
              {#if journalFull}<small role="status">Wait for pending changes to save before continuing.</small>{/if}
              {#if changeTarget.editing && editOversize}<small role="alert">Shorten the edit to 8,192 UTF-8 bytes or fewer.</small>{/if}
              <button type="button" onclick={cancel}>Cancel</button>
            </form>
          {:else if view || row.item}
            {#if body}<span class="text">{@html renderNativeMessage(body, mentionName)}</span>{:else}<span class="text muted">Empty message</span>{/if}
            <div class="msg-actions">
              {#if reply && row.item?.replyAllowed !== false}<button class="msg-action" title="Reply" aria-label="Reply" onclick={() => reply?.(row.action)} disabled={busy}>↰</button>{/if}
              {#if onEmojiReply && row.item?.replyAllowed !== false}
                <button type="button" class="msg-action" title="Reply with 👍 in your draft" aria-label="Emoji reply" disabled={busy || !!text || !!replyTo} onclick={() => onEmojiReply?.(row.action, "👍")}>👍</button>
              {/if}
              <button type="button" class="msg-action" title="Pin for this view (up to 64)" aria-label="Pin for this view"
                aria-pressed={pins.includes(row.action)} disabled={!pins.includes(row.action) && pins.length >= 64}
                onclick={() => pins = pins.includes(row.action) ? pins.filter(id => id !== row.action) : [...pins, row.action]}>⚑</button>
              {#if mutate && view}
                <!-- A second change would name the revision that the queued one is
                     about to replace, and its typed text would be lost. -->
                {@const queued = changing.includes(view.revision)}
                <button class="msg-action" title={queued ? "Wait for the last change to be saved" : "Edit"} aria-label="Edit" onclick={() => begin(row.action, view.revision, view.text)} disabled={busy || queued}>✎</button>
                <button class="msg-action" title={queued ? "Wait for the last change to be saved" : "Delete"} aria-label="Delete" onclick={() => begin(row.action, view.revision, null)} disabled={busy || queued}>×</button>
              {/if}
            </div>
          {:else if readOwn}<small>Loading message…</small>{/if}
        </div>
      </li>
    {/each}
    {#each visibleEchoes as echo (echo.token)}
      {@const profile = profileFor?.(true)}
      {@const frame = frameFor?.(profile,true,true)}
      {@const detail = echo.action ? "Saved on this device. Loading the message." : "Saving on this device…"}
      <li class={"own-message outgoing-echo " + (frame?.motion && frame.motion !== "none" ? "message-arrival arrival-" + frame.motion : "")} class:has-bubble={!!frame?.bubble} style={frame?.style} use:observe={echo.action && needsSelection(echo.action) ? echo.action : null}>
        <span class="t t-head"><span class="gutter-avatar">{#if face}{@render face(profile,author)}{:else}<span class="avatar fallback">{author.slice(0,1).toUpperCase()}</span>{/if}</span></span>
        <div class="m-body">
          {#if frame?.bubble && layers}{@render layers(profile)}{/if}
          <span class="author"><strong>{#if displayAuthor}{@render displayAuthor(profile,author)}{:else}{author}{/if}</strong><span class={"dtick " + outboxMarks.pending.cls} role="img" aria-label={detail} title={detail}>{echo.action ? outboxMarks.pending.g : "~"}</span></span>
          <span class="text">{nativeMessagePreview(echo.text, echo.text.length)}</span>
        </div>
      </li>
    {/each}
    {#if more || archive?.more}<li class="page-end message-window-edge" use:observe={"next"}>
      {#if more && searchedBack && timeline.length}<button class="ghost small" disabled={busy || loading} onclick={() => { resume(); edgeRequest = "newer"; }}>Newer messages</button>{/if}
    </li>{/if}
    {#if debug && work.length && !nextRead && !busy && !reading && !archive?.loading}
      <li class="message-window-edge"><button onclick={resume}>Retry loading messages</button></li>
    {/if}
  </ul>
  <!-- Separate conditions: a full history must not hide the refresh button. -->
  {#if archive?.atCapacity}<small class="history-full" role="status"><span aria-hidden="true">⚠</span><span>Received history is full on this device. New messages, edits and deletions may be missing.</span></small>{/if}
  {#if archive?.unsettled}
    <small role="status">Received changes are waiting to be saved. Some messages may be missing.</small>
  {/if}
  <!-- Always in the page, and empty at most times. A screen reader only announces
       a change inside an element that it already knows. -->
  <small class="muted" role="status">{refreshing ? "Loading received messages"
    : unreadable ? "Some received messages could not be loaded." : stalled ? "Some received messages are still to come. Trying again soon."
    : refreshed ? "Received messages loaded" : ""}</small>
  <!-- The button stays enabled during its own scan, so that a reader who pressed
       it from the keyboard keeps their focus. -->
  {#if (refreshing || needsRefresh) && readArchive}
    <button class="ghost small" bind:this={refreshButton} aria-busy={refreshing} disabled={!refreshing && (busy || archive?.loading)}
      onclick={refreshReceived}>Refresh received messages</button>
  {/if}
  {#if saveFailed}<small class="muted" role="status">Couldn’t update the message queue on this device. Retrying automatically.</small>
  {:else if issues.includes("capacity")}<small role="status">The local outbox has reached a storage or queue limit. Your changes are queued for retry.</small>
  {:else if issues.includes("unavailable")}<small role="status">The local chat store is unavailable. Your changes are queued for retry.</small>
  {:else if issues.includes("busy")}<small class="muted" role="status">Chat is busy. Retrying automatically.</small>
  {:else if otherPending}<small class="muted" role="status">{otherPending === 1 ? "One message change awaiting confirmation" : `${otherPending} message changes awaiting confirmation`}</small>{/if}
  {#if replyTo && reply}
    <div class="native-reply" role="status">
      <span>{replyText ? `Replying to ${nativeMessagePreview(replyText, 80)}` : "Replying to a message"}</span>
      <button type="button" onclick={() => reply(null)} disabled={busy}>Cancel reply</button>
    </div>
  {/if}
  {#if controls}
    {@render controls()}
  {:else}
  <form class="composer" aria-label="Compose message" aria-busy={composerBusy ?? busy} onsubmit={(event) => { event.preventDefault(); submitMessage(); }}>
    <div class="composer-entry">
      <textarea class="composer-input" rows="1" aria-label="Message" placeholder={"Message #" + channel} value={text} oninput={(event) => change(event.currentTarget.value)}
        onkeydown={(event) => { if (event.key === "Enter" && !event.shiftKey && !event.isComposing && event.keyCode !== 229) { event.preventDefault(); if (!event.repeat) submitMessage(); } }}></textarea>
      {#if !text}<span class="c-hint">enter to send · shift+enter newline</span>{/if}
    </div>
    <button type="submit" disabled={(composerBusy ?? busy) || !text.trim()}>Send</button>
  </form>
  {/if}
</section>

<style>
  .native-find{display:flex;align-items:center;gap:.35rem;padding:.4rem;flex-wrap:wrap}
  .native-find input,.native-find span{flex:1;min-width:5rem}
  .search-current{outline:1px solid var(--accent);outline-offset:-2px}
  .msg-action[aria-pressed=true]{color:var(--accent)}
  .native-saved-chat{display:flex;flex:1;flex-direction:column;min-height:0;min-width:0}
  aside{padding:.5rem;border-bottom:1px solid var(--border-soft)}
  .text{white-space:pre-wrap}.avatar.fallback{background:var(--accent-dim);color:var(--text)}
  .loading-older,.loading-older:hover{background:none;border-color:transparent;color:var(--muted)}
  .clock-mark{color:var(--muted);font-size:.72rem;line-height:1;cursor:help}
  .page-end{min-height:1px}
  .history-full{display:flex;gap:.45rem;align-items:baseline;padding:.35rem .6rem;border-left:2px solid var(--warn);background:var(--warn-dim);color:var(--warn)}
  .native-reply{display:flex;gap:.75rem;align-items:center;justify-content:space-between}.native-reply span{overflow:hidden;text-overflow:ellipsis;white-space:nowrap}
</style>
