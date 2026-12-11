import type { NativeTextCreateIntent, NativeTextIntents } from "./native-text-intents.ts";

/** Captured before any await for a specific press. Matching user text alone
 * cannot identify that draft after the user has typed it a second time. */
export type ComposerPress = { key: string; current(): boolean; retire(): void };

/** Callbacks belong to the UI session that captured the press. After restart
 * every remaining draft is independent: matching text cannot identify a press. */
export class NativeComposer {
  private presses = new Map<string, ComposerPress>();

  // Only this mount knows that a sealed press has never reached native. Lost
  // replies and restored intents stay on the regular retry/backoff schedule.
  private firstAttempts = new Set<string>();

  clear() {
    this.presses.clear();
    this.firstAttempts.clear();
  }
  deferFirst(token: string) { this.firstAttempts.add(token); }
  takeAttempt(token: string) { return this.firstAttempts.delete(token); }
  readyFirst(intent: NativeTextCreateIntent, intents: NativeTextIntents) {
    return this.firstAttempts.has(intent.token) && !earlierCreatePending(intents, intent);
  }
  mayReuse(token: string) { return this.presses.get(token)?.current() ?? false; }
  capture(token: string, press: ComposerPress | undefined, intents: NativeTextIntents) {
    for (const key of this.presses.keys()) if (!intents[key]) this.presses.delete(key);
    if (press && !this.presses.has(token)) this.presses.set(token, press);
  }
  acknowledge(token: string) {
    if (!this.presses.has(token)) return;
    const press = this.presses.get(token);
    if (press?.current()) press.retire();
    this.presses.delete(token);
  }
  snapshot(intents: NativeTextIntents, drafts: Record<string, string>) {
    const remaining = { ...drafts };
    for (const [token, press] of this.presses) {
      if (intents[token]?.kind !== "create") continue;
      // The journal and removal of the exact draft are one encrypted write.
      // A failed write leaves the original input available in the live UI.
      if (press.current()) remaining[press.key] = "";
    }
    return remaining;
  }
}

/** JSON preserves insertion order for these 64-character token keys. An older
 * unresolved operation in this conversation gets the first native signing turn. */
export function earlierCreatePending(intents: NativeTextIntents, intent: NativeTextCreateIntent): boolean {
  for (const other of Object.values(intents)) {
    if (other.token === intent.token) break;
    if (other.kind === "create" && other.server === intent.server && other.channel === intent.channel
      && other.expectedContext === intent.expectedContext) return true;
  }
  return false;
}
