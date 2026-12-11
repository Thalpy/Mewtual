<script lang="ts">
  import { untrack } from "svelte";

  let { fieldLabel, current, original, save }: {
    fieldLabel: string;
    current: string;
    original: string;
    save: (name: string) => Promise<void>;
  } = $props();

  // The parent keys each editor by admission. A background roster update cannot reset typing.
  let draft = $state(untrack(() => current));
  let saving = $state(false);
  let status = $state("");
  async function commit(value: string) {
    if (saving) return;
    saving = true;
    status = "";
    try {
      await save(value === original ? "" : value);
      draft = value || original;
      status = "Saved";
    } catch (reason) {
      status = reason instanceof Error ? reason.message : String(reason);
    } finally {
      saving = false;
    }
  }
</script>

<form class="rename-row" onsubmit={(event) => { event.preventDefault(); void commit(draft.trim()); }}>
  <input aria-label={fieldLabel} bind:value={draft} maxlength="64" disabled={saving} oninput={() => (status = "")} />
  <button class="ghost small" disabled={saving || !draft.trim() || draft.trim() === current}>Save</button>
  {#if current !== original}
    <button type="button" class="ghost small" disabled={saving} onclick={() => void commit("")}>Restore original</button>
  {/if}
</form>
{#if status}<p class="muted small" role="status">{status}</p>{/if}
