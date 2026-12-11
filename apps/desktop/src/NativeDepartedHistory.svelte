<script lang="ts">
  import { onDestroy, onMount } from "svelte";
  import { invoke } from "@tauri-apps/api/core";
  import {
    readNativeDepartedArchive, type NativeAuditPage, type NativeDepartedArchive,
  } from "./native-text-history.ts";

  let { archive, isCurrent, onLock }: {
    archive: NativeDepartedArchive;
    isCurrent: (generation: string) => boolean;
    onLock: () => void;
  } = $props();
  let page = $state<NativeAuditPage | null>(null);
  let target = $state<string | null>(null);
  let after = $state<string | null>(null);
  let loading = $state(false);
  let failed = $state(false);
  let request = 0;
  let messagesCursor: string | null = null;
  const labels = { create: "Original message", edit: "Edit", delete: "Deletion", join: "Combined revisions" };

  async function load(action: string | null, cursor: string | null) {
    const original = ++request;
    const generation = archive.generation;
    const current = () => original === request && isCurrent(generation);
    target = action;
    after = cursor;
    page = null;
    failed = false;
    loading = true;
    try {
      const result = await readNativeDepartedArchive(invoke, archive, action, cursor, current);
      if (current()) page = result;
    } catch {
      if (current()) failed = true;
    } finally {
      if (current()) loading = false;
    }
  }

  onMount(() => {
    if (archive.canAudit) void load(null, null);
  });
  onDestroy(() => { request += 1; });
</script>

<section class="departed-history" aria-label={archive.canAudit ? "Saved chat history" : "Closed conversation"}>
  <header>
    <h2>{archive.canAudit ? "Saved chat history" : "Conversation closed"}</h2>
    <button type="button" class="ghost small" onclick={onLock}>Lock</button>
  </header>
  {#if archive.canAudit}
    {#if target}
      <button type="button" class="ghost small" onclick={() => load(null, messagesCursor)}>Back to messages</button>
    {/if}
    {#if after !== null && !loading}
      <button type="button" class="ghost small" onclick={() => load(target, null)}>First page</button>
    {/if}
    {#if loading}
      <p class="muted" role="status">Reading saved messages…</p>
    {:else if failed || page?.items === null}
      <p class="error" role="status">Could not read saved messages.</p>
      <button type="button" class="ghost small" onclick={() => load(target, after)}>Try again</button>
    {:else if page?.items}
      {#if page.items.length === 0 && after === null}
        <p class="muted">No saved messages.</p>
      {/if}
      <ul>
        {#each page.items as item (item.action)}
          <li>
            <div>{labels[item.body.kind]}</div>
            {#if "text" in item.body}<p>{item.body.text}</p>{/if}
            {#if target !== null}
              <details>
                <summary>Signed record details</summary>
                <dl>
                  <dt>Device key</dt><dd>{item.signer}</dd>
                  <dt>Membership record</dt><dd>{item.admission}</dd>
                  <dt>Message action</dt><dd>{item.action}</dd>
                  <dt>Original digest</dt><dd>{item.original_digest}</dd>
                  {#if item.parents.length}
                    <dt>Previous actions</dt><dd>{item.parents.join(", ")}</dd>
                  {/if}
                </dl>
              </details>
            {/if}
            {#if target === null}
              <button type="button" class="ghost small" onclick={() => {
                messagesCursor = after;
                void load(item.action, null);
              }}>View revisions</button>
            {/if}
          </li>
        {/each}
      </ul>
      {#if page.next}
        <button type="button" class="ghost small" onclick={() => load(target, page?.next ?? null)}>
          {target ? "More revisions" : "More messages"}
        </button>
      {/if}
    {/if}
  {:else}
    <p class="muted">You left this conversation on this device. Your encrypted history stays here. Member history is unavailable to read after leaving.</p>
  {/if}
</section>

<style>
  .departed-history { width: min(100%, 38rem); }
  header { display: flex; align-items: center; justify-content: space-between; gap: 1rem; }
  ul { display: grid; gap: 0.65rem; padding: 0; list-style: none; }
  li { padding: 0.65rem 0; border-bottom: 1px solid var(--border); }
  li p { white-space: pre-wrap; overflow-wrap: anywhere; }
  dd { margin-inline-start: 0; overflow-wrap: anywhere; }
</style>
