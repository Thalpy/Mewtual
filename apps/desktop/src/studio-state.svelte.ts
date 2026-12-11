// Shared studio state for the two places that show it: the contextual sidebar (StudioNav) and
// the content surface (Studio). One connected session per app session, pointed at the channel
// on screen; `rev` is bumped after every change so derived views re-read the plain-data session.
//
// The bump is deferred to a microtask and coalesced. A session call made from inside an effect
// (open, watch, want) therefore never makes that effect depend on the revision it changes, and
// a burst of session changes costs one re-read.

import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { StudioSession } from "./studio-session.ts";
import type { Hex32, StudioIpc } from "./studio-native.ts";
import type { SaveTally } from "./studio-save-words.ts";
import { decodeStudioDraft, encodeStudioDraft, type StudioDraft } from "./studio-draft.ts";
import { scoreSelectionMemory } from "./score-selection.ts";

const tauriIpc: StudioIpc = {
  invoke,
  listen: (name, handler) => listen(name, handler),
};
let ipcOverride: StudioIpc | null = null;
let testAutosaveMs = 0;

export const studio = $state({
  selected: "" as Hex32 | "",
  rev: 0,
});

let session: StudioSession | null = null;
let detach: (() => void) | null = null;
let bumpQueued = false;
let restoredDraft: StudioDraft | null = null;
/// Distinguishes sessions (the test seam replaces them), so an author token sealed for one
/// session can never match a fresh session's restarted counter.
let sessionSerial = 0;
/// The author token the most recent `studioDraftSnapshot` captured (see `studioSnapshotAuthor`).
let snapshotAuthor: string | null = null;
/// App-side listeners for retained-work changes; attached to whichever session exists.
const workListeners = new Set<() => void>();

function scheduleBump(): void {
  if (bumpQueued) return;
  bumpQueued = true;
  queueMicrotask(() => {
    bumpQueued = false;
    studio.rev++;
  });
}

/// The one session, created on first use. The identity is display context only (the backend
/// derives every author). Mounted views update the label together with their admitted scope.
export function ensureStudio(me: string): StudioSession {
  if (session) return session;
  session = new StudioSession({ ipc: ipcOverride ?? tauriIpc, me, autosaveMs: ipcOverride ? testAutosaveMs : 5000 });
  sessionSerial++;
  session.onChange(scheduleBump);
  session.onWorkChange(() => { for (const fn of workListeners) fn(); });
  if (restoredDraft) { session.restoreDraft(restoredDraft); restoredDraft = null; }
  void session.attach().then((d) => { detach = d; });
  return session;
}

function sameScope(server: number | null, channel: string, expectedContext?: string): boolean {
  const next = server === null || !channel ? null : { server, channel, ...(expectedContext ? {expectedContext} : {}) };
  const cur = session?.scope ?? null;
  return (cur === null && next === null) || (cur !== null && next !== null && cur.server === next.server && cur.channel === next.channel && cur.expectedContext === next.expectedContext);
}

/// Point the session at the channel on screen. A change closes the open document; the same scope
/// is a no-op. An external prop change cannot replace a scope with retained work. The normal
/// App departure saves first; this fallback waits without sending restored/held edits merely
/// because another surface mounted. A later save/discard wakes the surfaces to try again.
export function setStudioScope(server: number | null, channel: string, expectedContext?: string, me?: string): boolean {
  if (!session) return false;
  // The scoped roster can arrive after either view mounts. A view waiting for a
  // previous document to drain must never relabel that document's exports.
  if (sameScope(server, channel, expectedContext)) {
    if (me !== undefined) session.me = me;
    return true;
  }
  // While the window closes, the close owns the session: a switch now would throw inside the
  // surfaces' effects. Wait like a draining queue does; a cancelled close re-asks.
  if (session.closing) return false;
  if (session.retainsWork) return false;
  if (me !== undefined) session.me = me;
  session.setScope(server === null || !channel ? null : { server, channel, ...(expectedContext ? {expectedContext} : {}) });
  studio.selected = "";
  return true;
}

/// The Studio is waiting to show this channel until the previous channel's edits have saved (or
/// until a window close in progress lets go of the session).
export function studioScopeWaiting(server: number | null, channel: string, expectedContext?: string): boolean {
  // The readiness edge wakes the surfaces to re-ask once the queue/close drains.
  return !!session && !sameScope(server, channel, expectedContext) && (session.retainsWork || session.closing);
}

/// Lock or session end: forget everything held in the webview, including unsaved pixels.
export function resetStudio(): void {
  scoreSelectionMemory.clear(); // revoke late editor writers before reset/unmount callbacks
  session?.reset();
  restoredDraft = null;
  studio.selected = "";
  studio.rev++;
}

/** Window close waits for the mounted drawing and every definite Save receipt. */
export async function saveStudio(): Promise<void> { await session?.saveBeforeLeaving(); }
/** Leaving the Studio surface: stage the mounted drawing and hand every edit to the background
 * Save, without waiting for any receipt. Throws, and the caller must stay, only when the drawing
 * could not be staged. */
export function sendStudio(): void { session?.sendBeforeLeaving(); }
export function claimStudioNavigation(): () => boolean { return session?.claimNavigation() ?? (() => true); }
export function beginStudioClose(): void { session?.beginClose(); }
export function endStudioClose(): void { session?.endClose(); }
/** Departure must settle every retained edit, including in-flight, uncertain and failed work. */
export function studioHasPending(): boolean {
  try { session?.stageDrawing(); return !!session?.saves.length; }
  catch { return true; } // the hand-off reports the staging refusal without starting navigation
}
/// The server the Studio holds unsaved work for, and whether that work is a restored draft still
/// waiting for its channel (see StudioSession.workServer). Stages the drawing first, like
/// studioHasPending; a stroke that could not be staged counts as the scope's work.
export function studioWork(): { server: number; restored: boolean } | null {
  if (!session) return restoredDraft ? { server: restoredDraft.scope.server, restored: true } : null;
  let unstaged = false;
  try { session.stageDrawing(); } catch { unstaged = true; }
  return session.workServer(unstaged);
}
/// A server's native session ended; see StudioSession.retireServer. Also covers a restored draft
/// still waiting here for the session to be created.
export function retireStudioServer(server: number, keep: boolean): "none" | "kept" | "partial" | "dropped" {
  scoreSelectionMemory.retireServer(server);
  let outcome: "none" | "kept" | "partial" | "dropped" = "none";
  if (!keep && restoredDraft?.scope.server === server) { restoredDraft = null; outcome = "dropped"; }
  if (!session) return outcome;
  const scoped = session.scope?.server === server;
  const retired = session.retireServer(server, keep);
  if (scoped) { studio.selected = ""; studio.rev++; } // the retired scope's document is gone from the surface
  return retired === "none" ? outcome : retired;
}
/** Outstanding Studio saves, for the background-save toast; null before the Studio first loads.
 * `generation` changes on a lock or scope reset: the queue was then snapshotted or dropped, not
 * saved, so a watcher must stop rather than read the empty queue as success. */
export function studioSaveTally(): { tally: SaveTally; generation: number } | null {
  return session ? { tally: session.saveTally(), generation: session.generation } : null;
}
/** Call `fn` after every session change; returns the unsubscribe. A no-op before the first load. */
export function onStudioChange(fn: () => void): () => void { return session?.onChange(fn) ?? (() => {}); }
export function studioDraftSnapshot(): string | null {
  session?.stageDrawing();
  const json = session?.draftSnapshot() ?? (restoredDraft ? encodeStudioDraft(restoredDraft) : null);
  // Captured after staging and encoding, in the same turn: this is exactly the authoring the
  // returned JSON holds. App records it once the vault confirms the snapshot that carried it.
  snapshotAuthor = authorToken();
  return json;
}

function authorToken(): string { return `${sessionSerial}:${session?.authorRevision ?? 0}`; }

/// The author token of the last snapshot `studioDraftSnapshot` built. App reads it right after it
/// builds a continuity snapshot and keeps it as "sealed" only when that write succeeds.
export function studioSnapshotAuthor(): string | null { return snapshotAuthor; }

/// The current author token, after staging the mounted drawing. Null when that stroke cannot be
/// staged: it exists only on the canvas, so no sealed snapshot can hold it.
export function studioAuthorToken(): string | null {
  try { session?.stageDrawing(); } catch { return null; }
  return authorToken();
}

/// Notified when the session's retained work changes (records, pixels, statuses, retry identity),
/// never for reads or blob arrivals. App uses it to checkpoint that work in the sealed continuity
/// snapshot without waiting for a lock or an unrelated save.
export function onStudioWork(fn: () => void): () => void {
  workListeners.add(fn);
  return () => { workListeners.delete(fn); };
}

/// Leaving the Studio surface: stage the drawing and send queued edits (see
/// StudioSession.preserveForDeparture). Throws when the drawing cannot be staged. Resolves with the
/// number of records still held; the caller must seal a continuity snapshot before it leaves.
export async function preserveStudio(settleMs = 0): Promise<number> {
  return await session?.preserveForDeparture(settleMs) ?? 0;
}
export function restoreStudioDraft(json: string | null): void {
  if (!json) return;
  const draft = decodeStudioDraft(json);
  if (session) session.restoreDraft(draft); else restoredDraft = draft;
}

export function detachStudio(): void {
  detach?.();
  detach = null;
}

/// Test seam: the bridge the next session is built on. Disposes the current session so the
/// surfaces build a fresh one against it.
export function useStudioIpc(ipc: StudioIpc | null, autosaveMs = 0): void {
  disposeStudio();
  ipcOverride = ipc;
  testAutosaveMs = autosaveMs;
}

export function disposeStudio(): void {
  scoreSelectionMemory.clear();
  detachStudio();
  session?.reset();
  session = null;
  studio.selected = "";
  studio.rev++;
}

export function bump(): void {
  studio.rev++;
}
