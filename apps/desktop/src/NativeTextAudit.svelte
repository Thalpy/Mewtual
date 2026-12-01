<script lang="ts">
  import { onDestroy } from "svelte";
  import { invoke } from "@tauri-apps/api/core";
  import {
    checkNativeRemovedPosts, isNativeReviewContact, readNativeAudit, readNativeHeldPosts, readNativeOriginalPage,
    type NativeAuditPage, type NativeHeldPage, type NativeHeldPost, type NativeHistoryTarget, type NativeOriginalPage,
    type NativeReviewRemoval,
  } from "./native-text-history.ts";
  import type { NativeReviewDisposition } from "./native-text-driver.ts";
  import type { NativeReviewChoice, NativeTextReviewIntent } from "./native-text-intents.ts";

  let { server, channel, context, reviewRemovals = [], isUiLive = () => true, pendingReview = null, onReview, onRetryReview }: {
    server: number; channel: string; context: string;
    reviewRemovals?: readonly NativeReviewRemoval[];
    isUiLive?: () => boolean;
    pendingReview?: NativeTextReviewIntent | null;
    onReview?: (target: NativeHistoryTarget, item: NativeHeldPost, choice: NativeReviewChoice) => Promise<NativeReviewDisposition | null>;
    onRetryReview?: (intent: NativeTextReviewIntent) => Promise<NativeReviewDisposition | null>;
  } = $props();
  let dialog: HTMLDialogElement;
  let target = $state<string | null>(null);
  let after = $state<string | null>(null);
  let listAfter: string | null = null;
  let page = $state<NativeAuditPage | null>(null);
  let localPage = $state<NativeOriginalPage | null>(null);
  let heldPage = $state<NativeHeldPage | null>(null);
  let heldAfter = $state<string | null>(null);
  let localCursor = $state<{ next: string; end: string | null }>({ next: "0", end: null });
  let view = $state<"received" | "local" | "held">("received");
  let loading = $state(false);
  let deciding = $state(false);
  let checking = $state(false);
  let reviewAdmission = $state("");
  let reviewContact = $state("");
  let canCheck = $derived(!checking && !loading && !deciding && isUiLive()
    && reviewRemovals.some(item => item.admission === reviewAdmission)
    && isNativeReviewContact(reviewContact.trim()));
  let decisionStatus = $state("");
  let failure = $state("");
  let request = 0;

  async function load(action: string | null, cursor: string | null) {
    const original = ++request;
    const current = () => original === request && dialog.open;
    view = "received";
    reviewContact = "";
    localPage = null;
    heldPage = null;
    target = action;
    after = cursor;
    page = null;
    loading = true;
    failure = "";
    try {
      const result = await readNativeAudit(invoke, { server, channel, context }, action, cursor, current);
      if (current()) page = result;
    } catch {
      if (current()) failure = "Could not read saved history. Try again.";
    } finally {
      if (current()) loading = false;
    }
  }

  async function loadLocal(cursor: { next: string; end: string | null } = { next: "0", end: null }) {
    const original = ++request;
    const current = () => original === request && dialog.open;
    view = "local";
    reviewContact = "";
    localCursor = cursor;
    page = null;
    localPage = null;
    heldPage = null;
    loading = true;
    failure = "";
    try {
      const result = await readNativeOriginalPage(invoke, { server, channel, context }, current, cursor);
      if (current()) localPage = result;
    } catch {
      if (current()) failure = "Could not read messages saved on this device. Try again.";
    } finally {
      if (current()) loading = false;
    }
  }

  async function loadHeld(cursor: string | null = null, notice = "") {
    if (checking) return;
    const original = ++request;
    const current = () => original === request && dialog.open;
    view = "held";
    heldAfter = cursor;
    page = null;
    localPage = null;
    heldPage = null;
    loading = true;
    deciding = false;
    decisionStatus = notice;
    failure = "";
    try {
      const result = await readNativeHeldPosts(invoke, { server, channel, context }, cursor, current);
      if (current()) heldPage = result;
    } catch {
      if (current()) failure = "Could not read held posts.";
    } finally {
      if (current()) loading = false;
    }
  }

  async function submitDecision(save: () => Promise<NativeReviewDisposition | null>) {
    if (deciding || checking) return;
    const original = ++request;
    const current = () => original === request && dialog.open && view === "held";
    deciding = true;
    decisionStatus = "";
    let outcome: NativeReviewDisposition | null = null;
    try {
      outcome = await save();
    } catch {
      if (current()) decisionStatus = "Could not confirm the decision. Retry the same decision.";
    } finally {
      if (current()) deciding = false;
    }
    if (outcome && current()) await loadHeld(null, outcome === "superseded" ? "The decision changed. Review the current post." : "");
  }

  function decide(item: NativeHeldPost, choice: NativeReviewChoice) {
    const submit = onReview;
    if (!submit) return;
    const target = { server, channel, context };
    void submitDecision(() => submit(target, item, choice));
  }

  async function checkDevice() {
    if (!canCheck || !dialog.open || view !== "held" || !isUiLive()) return;
    const original = ++request;
    const originalTarget = { server, channel, context };
    const current = () => original === request && dialog.open && view === "held" && isUiLive()
      && server === originalTarget.server && channel === originalTarget.channel && context === originalTarget.context;
    const admission = reviewAdmission;
    const contact = reviewContact.trim();
    reviewContact = "";
    checking = true;
    decisionStatus = "";
    let notice: string;
    try {
      const result = await checkNativeRemovedPosts(invoke, originalTarget, admission, contact, current);
      if (!result) return;
      const status = result.complete ? "Device check finished." : "Device check incomplete.";
      const posts = result.held === 1 ? "post" : "posts";
      notice = `${status} ${result.held} ${posts} held for review. ${result.alreadyInHistory} already in chat history.`;
    } catch {
      notice = "Could not confirm the device check.";
    } finally {
      // Keep one in-flight check even if the user switches tabs. Its result
      // cannot update a later view, but native may already have saved a hold.
      checking = false;
    }
    if (current()) await loadHeld(null, notice);
  }

  function clear() {
    request++;
    page = null;
    localPage = null;
    heldPage = null;
    heldAfter = null;
    reviewAdmission = "";
    reviewContact = "";
    loading = false;
    deciding = false;
    decisionStatus = "";
    failure = "";
  }

  onDestroy(clear);

  const labels = { create: "Original message", edit: "Edit", delete: "Deletion", join: "Combined revisions" };
  const localStatus = { pending: "Saved here", submitted: "Submitted", held: "Held on this device" };
  const reviewChoice = { approve: "Approved", reject: "Rejected", reopen: "Reopened" };
</script>

<button type="button" class="ghost small" onclick={() => {
  dialog.showModal();
  void load(null, null);
}}>Chat history</button>

<dialog bind:this={dialog} onclose={(event) => { if (!event.currentTarget.open) clear(); }} aria-labelledby="native-audit-title">
  <header>
    <h2 id="native-audit-title">Chat history</h2>
    <button type="button" class="ghost small" onclick={() => { clear(); dialog.close(); }}>Close</button>
  </header>
  <div class="history-sources" role="group" aria-label="History source">
    <button type="button" class="ghost small" aria-pressed={view === "received"} onclick={() => void load(null, null)}>Received history</button>
    <button type="button" class="ghost small" aria-pressed={view === "local"} onclick={() => void loadLocal()}>Saved on this device</button>
    <button type="button" class="ghost small" disabled={checking} aria-pressed={view === "held"} onclick={() => void loadHeld()}>Held posts</button>
  </div>
  {#if view === "received" && target}
    <button type="button" class="ghost small" onclick={() => void load(null, listAfter)}>Back to messages</button>
  {/if}
  <div aria-busy={loading}>
    {#if view === "held" && decisionStatus}
      <p role="status">{decisionStatus}</p>
    {/if}
    {#if view === "held" && pendingReview && onRetryReview}
      {@const original = pendingReview}
      {@const retry = onRetryReview}
      <button type="button" class="ghost small" disabled={deciding || checking}
        onclick={() => void submitDecision(() => retry(original))}>Retry decision</button>
    {/if}
    {#if view === "held" && reviewRemovals.length}
      <form class="check-device" onsubmit={(event) => { event.preventDefault(); void checkDevice(); }}>
        <label>Removed membership
          <select bind:value={reviewAdmission} disabled={checking}>
            <option value="">Choose a removal</option>
            {#each reviewRemovals as removal (removal.admission)}
              <option value={removal.admission}>{removal.fingerprint} · Removed at update {removal.epoch}</option>
            {/each}
          </select>
        </label>
        <label>Connected member’s contact code
          <input type="text" bind:value={reviewContact} maxlength="512" autocomplete="off" spellcheck="false" disabled={checking} />
        </label>
        <button type="submit" class="ghost small" disabled={!canCheck}>{checking ? "Checking device…" : "Check device for posts"}</button>
      </form>
    {/if}
    {#if loading}
      <p role="status">Loading history…</p>
    {:else if failure}
      <p role="status">{failure}</p>
      <button type="button" class="ghost small" disabled={view === "held" && checking} onclick={() => {
        if (view === "held") void loadHeld();
        else if (view === "local") void loadLocal(localCursor);
        else void load(target, after);
      }}>Retry</button>
    {:else if view === "held" && heldPage}
      {#if heldPage.items === null}
        <p>Held posts are unavailable on this device.</p>
      {:else}
        {#if heldPage.unavailable}
          <p role="status">Some posts on this page could not be verified.</p>
        {:else if heldPage.items.length === 0}
          <p>No held posts on this page.</p>
        {/if}
        {#if heldPage.items.length}
          <ul>
            {#each heldPage.items as item (item.caseId)}
              <li>
                <strong>{item.decision.status === "selected"
                  ? reviewChoice[item.decision.choice]
                  : item.decision.status === "undecided" ? "Awaiting review" : "Review status unavailable"}</strong>
                <p class="message">{item.body.text}</p>
                {#if onReview && !pendingReview}
                  {#if item.decision.status === "undecided" || (item.decision.status === "selected" && item.decision.choice === "reopen")}
                    <button type="button" class="ghost small" disabled={deciding || checking} onclick={() => decide(item, "approve")}>Approve</button>
                    <button type="button" class="ghost small" disabled={deciding || checking} onclick={() => decide(item, "reject")}>Reject</button>
                  {:else if item.decision.status === "selected" && item.decision.choice === "reject"}
                    <button type="button" class="ghost small" disabled={deciding || checking} onclick={() => decide(item, "reopen")}>Reopen</button>
                  {/if}
                {/if}
                <details>
                  <summary>Signed record details</summary>
                  <dl>
                    <dt>Device key</dt><dd>{item.signer}</dd>
                    <dt>Membership record</dt><dd>{item.admission}</dd>
                    <dt>Message action</dt><dd>{item.action}</dd>
                    <dt>Original digest</dt><dd>{item.originalDigest}</dd>
                    <dt>Removal record</dt><dd>{item.removalHeader}</dd>
                    {#if item.body.reply_to}<dt>Reply to</dt><dd>{item.body.reply_to}</dd>{/if}
                  </dl>
                </details>
              </li>
            {/each}
          </ul>
        {/if}
        {#if heldPage.next}
          {@const next = heldPage.next}
          <button type="button" class="ghost small" disabled={checking} onclick={() => void loadHeld(next)}>Next page</button>
        {/if}
        {#if heldAfter}
          <button type="button" class="ghost small" disabled={checking} onclick={() => void loadHeld()}>First page</button>
        {/if}
      {/if}
    {:else if view === "local" && localPage}
      {#if localPage.items.length === 0}
        <p>No originals saved on this device on this page.</p>
      {:else}
        <ul>
          {#each localPage.items as entry (entry.action)}
            <li>
              <strong>{labels[entry.body.kind]}</strong>
              <span class="disposition">{localStatus[entry.status]}</span>
              {#if "text" in entry.body}<p class="message">{entry.body.text}</p>{/if}
              <details>
                <summary>Saved record details</summary>
                <dl>
                  <dt>Device key</dt><dd>{entry.signer}</dd>
                  <dt>Message action</dt><dd>{entry.action}</dd>
                  {#if entry.body.kind !== "create"}
                    <dt>Original message</dt><dd>{entry.body.create}</dd>
                  {/if}
                </dl>
              </details>
            </li>
          {/each}
        </ul>
      {/if}
      {#if localPage.next !== localPage.end_exclusive}
        {@const cursor = { next: localPage.next, end: localPage.end_exclusive }}
        <button type="button" class="ghost small" onclick={() => void loadLocal(cursor)}>Next page</button>
      {/if}
      {#if localCursor.next !== "0"}
        <button type="button" class="ghost small" onclick={() => void loadLocal()}>First page</button>
      {/if}
    {:else if page?.items === null}
      <p>No received history is available on this device.</p>
    {:else if page?.items?.length === 0}
      <p>No saved entries on this page.</p>
    {:else if page}
      <ul>
        {#each page.items ?? [] as entry (entry.action)}
          <li>
            {#if target}
              <strong>{labels[entry.body.kind]}</strong>
              {#if "text" in entry.body}<p class="message">{entry.body.text}</p>{/if}
              <details>
                <summary>Signed record details</summary>
                <dl>
                  <dt>Device key</dt><dd>{entry.signer}</dd>
                  <dt>Membership record</dt><dd>{entry.admission}</dd>
                  <dt>Message action</dt><dd>{entry.action}</dd>
                  <dt>Original digest</dt><dd>{entry.original_digest}</dd>
                  {#if entry.parents.length}
                    <dt>Previous actions</dt><dd>{entry.parents.join(", ")}</dd>
                  {/if}
                </dl>
              </details>
            {:else if entry.body.kind === "create"}
              <button type="button" class="ghost small" onclick={() => {
                listAfter = after;
                void load(entry.action, null);
              }}>View changes</button>
              <p class="message">{entry.body.text}</p>
            {/if}
          </li>
        {/each}
      </ul>
      {#if page.next}
        {@const next = page.next}
        <button type="button" class="ghost small" onclick={() => void load(target, next)}>Next page</button>
      {/if}
      {#if after}
        <button type="button" class="ghost small" onclick={() => void load(target, null)}>First page</button>
      {/if}
    {/if}
  </div>
</dialog>

<style>
  dialog {
    box-sizing: border-box;
    width: min(38rem, calc(100% - 2rem));
    max-height: calc(100% - 2rem);
    padding: 1rem;
    border: 1px solid var(--line, #3b3746);
    border-radius: .75rem;
    color: var(--text, #eeeaf4);
    background: var(--panel, #211d2c);
  }
  dialog::backdrop { background: #100d17b3; }
  header { display: flex; align-items: center; justify-content: space-between; gap: 1rem; }
  h2 { margin: 0; }
  .history-sources { display: flex; flex-wrap: wrap; gap: .4rem; margin: .8rem 0; }
  .history-sources [aria-pressed="true"] { border-color: var(--accent, #729ccf); }
  .check-device { display: grid; gap: .6rem; margin-block: .8rem; }
  .check-device label { display: grid; gap: .25rem; }
  .check-device button { justify-self: start; }
  .disposition { margin-inline-start: .6rem; }
  ul { list-style: none; margin: 1rem 0; padding: 0; }
  li { padding: .7rem 0; border-top: 1px solid var(--line, #3b3746); }
  .message { white-space: pre-wrap; overflow-wrap: anywhere; }
  dd { margin: 0 0 .45rem; overflow-wrap: anywhere; font-family: monospace; }
</style>
