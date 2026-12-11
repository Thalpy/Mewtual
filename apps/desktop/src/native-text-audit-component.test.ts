import test from "node:test";
import assert from "node:assert/strict";
import { flushSync, mount, unmount } from "svelte";
import NativeTextAudit from "./NativeTextAudit.svelte";
import type { NativeAuditRecord, NativeHeldDecision, NativeHeldPost, NativeOriginal } from "./native-text-history.ts";
import { createVisualNativeTextFixture } from "./visual-native-text-fixture.ts";

test("the Chat V2 owner audit renders saved edits as text and clears them when closed", async () => {
  const invokeFixture = createVisualNativeTextFixture();
  const calls: Record<string, unknown>[] = [];
  let pauseOwn = false;
  let paginateOwn = false;
  let finishOwn: (() => void) | undefined;
  let heldDecision: NativeHeldDecision = { status: "undecided" };
  const native = {
    async invoke(command: string, args: Record<string, unknown>) {
      calls.push(args);
      const reply = invokeFixture(command, args);
      assert.ok(reply.handled);
      if (typeof args.auditAction === "string") {
        const records = (reply.value as { items: NativeAuditRecord[] }).items;
        const edit = records.find(record => record.body.kind === "edit")?.body;
        if (edit?.kind === "edit") edit.text += " <img src=x onerror=alert(1)>";
      }
      if ("heldAfter" in args) {
        const items = (reply.value as { items: NativeHeldPost[] | null }).items;
        for (const item of items ?? []) item.decision = heldDecision;
      }
      if ("start" in args && pauseOwn) {
        await new Promise<void>(resolve => { finishOwn = resolve; });
      }
      if ("start" in args && paginateOwn) {
        const create = "b1".repeat(32);
        const actions: NativeOriginal["body"][] = [
          { kind: "edit", create, text: "The earlier local edit." },
          { kind: "delete", create },
          { kind: "join", create },
        ];
        const items: NativeOriginal[] = args.start === "8" ? actions.map((body, index) => ({
          ordinal: String(8 + index), action: String(index + 1).repeat(64),
          signer: "c1".repeat(32), channel: "1", presented_ms: "1787227200000", status: "submitted", body,
        })) : [];
        return { backend: "text-v2", scope: "own-saved-originals",
          next: args.start === "0" ? "8" : "12", end_exclusive: "12", items };
      }
      return reply.value;
    },
  };
  Object.defineProperty(window, "__TAURI_INTERNALS__", { value: native, configurable: true });
  Object.defineProperty(globalThis, "HTMLMediaElement", { value: window.HTMLMediaElement, configurable: true });
  const target = document.createElement("div");
  document.body.append(target);
  const instance = mount(NativeTextAudit, {
    target,
    props: { server: 1, channel: "1", context: "a1".repeat(32),
      onReview: async (scope, item, choice) => {
        assert.deepEqual(scope, { server: 1, channel: "1", context: "a1".repeat(32) });
        assert.equal(item.decision.status, "undecided");
        assert.equal(choice, "reject");
        heldDecision = { status: "selected", choice: "reject", decisionBodyId: "ab".repeat(32), streamEntryId: "cd".repeat(32) };
        return "superseded";
      } },
  });
  const button = (text: string) => {
    const found = [...target.querySelectorAll("button")].find(node => node.textContent?.trim() === text);
    assert.ok(found, `missing button ${text}`);
    return found;
  };
  const settle = async () => {
    for (let i = 0; i < 8; i++) {
      await Promise.resolve();
      flushSync();
    }
  };
  try {
    await settle();
    const dialog = target.querySelector("dialog");
    assert.ok(dialog);
    // jsdom models the DOM but leaves the browser's modal methods unimplemented.
    dialog.showModal = () => dialog.setAttribute("open", "");
    dialog.close = () => dialog.removeAttribute("open");
    button("Chat history").click();
    await settle();
    assert.ok(dialog.open);
    assert.match(dialog.textContent ?? "", /A message recovered after reconnecting/);
    button("View changes").click();
    await settle();
    assert.match(dialog.textContent ?? "", /A retained edit from the same device/);
    assert.match(dialog.textContent ?? "", /<img src=x onerror=alert\(1\)>/);
    assert.equal(dialog.querySelector("img"), null);
    assert.match(dialog.textContent ?? "", /Signed record details/);
    assert.deepEqual(calls.map(call => call.auditAction), [null, "d3".repeat(32)]);
    button("Saved on this device").click();
    await settle();
    assert.match(dialog.textContent ?? "", /A message saved on this device/);
    assert.match(dialog.textContent ?? "", /Saved here/);
    assert.match(dialog.textContent ?? "", /Held on this device/);
    assert.doesNotMatch(dialog.textContent ?? "", /A retained edit from the same device/);
    assert.deepEqual(calls.at(-1), {
      server: 1, channel: "1", expectedContext: "a1".repeat(32),
      start: "0", endExclusive: null, limit: 8,
    });
    pauseOwn = true;
    button("Saved on this device").click();
    await settle();
    assert.equal(typeof finishOwn, "function");
    button("Received history").click();
    await settle();
    finishOwn?.();
    await settle();
    assert.match(dialog.textContent ?? "", /A message recovered after reconnecting/);
    assert.doesNotMatch(dialog.textContent ?? "", /A message saved on this device/);
    paginateOwn = true;
    pauseOwn = false;
    button("Saved on this device").click();
    await settle();
    assert.match(dialog.textContent ?? "", /No originals saved on this device on this page/);
    button("Next page").click();
    await settle();
    assert.equal(calls.at(-1)?.start, "8");
    assert.equal(calls.at(-1)?.endExclusive, "12");
    assert.match(dialog.textContent ?? "", /The earlier local edit/);
    assert.match(dialog.textContent ?? "", /Deletion/);
    assert.match(dialog.textContent ?? "", /Combined revisions/);
    assert.match(dialog.textContent ?? "", /Submitted/);
    pauseOwn = true;
    paginateOwn = false;
    finishOwn = undefined;
    button("First page").click();
    await settle();
    assert.equal(typeof finishOwn, "function");
    button("Close").click();
    finishOwn?.();
    await settle();
    assert.doesNotMatch(dialog.textContent ?? "", /The earlier local edit/);
    assert.ok(!dialog.open);
    assert.doesNotMatch(dialog.textContent ?? "", /A message saved on this device/);
    assert.doesNotMatch(dialog.textContent ?? "", /A retained edit from the same device/);
    button("Chat history").click();
    dialog.dispatchEvent(new window.Event("close"));
    await settle();
    assert.ok(dialog.open);
    assert.match(dialog.textContent ?? "", /A message recovered after reconnecting/);
    button("Held posts").click();
    await settle();
    assert.match(dialog.textContent ?? "", /A late post held for review/);
    assert.match(dialog.textContent ?? "", /Awaiting review/);
    assert.deepEqual(calls.at(-1), {
      server: 1, channel: "1", expectedContext: "a1".repeat(32), heldAfter: null, limit: 2,
    });
    button("Reject").click();
    await settle();
    assert.match(dialog.textContent ?? "", /Rejected/);
    assert.match(dialog.textContent ?? "", /Review the current post/);
    assert.equal(button("Reopen").disabled, false);
    assert.ok([...dialog.querySelectorAll("button")].every(item => item.textContent?.trim() !== "Approve"));
    button("Close").click();
    await settle();
    assert.doesNotMatch(dialog.textContent ?? "", /A late post held for review/);
  } finally {
    await unmount(instance);
    target.remove();
    Reflect.deleteProperty(window, "__TAURI_INTERNALS__");
    Reflect.deleteProperty(globalThis, "HTMLMediaElement");
  }
});

test("the founder checks an explicit connected holder and refreshes only the original Held posts view", async () => {
  const fixture = createVisualNativeTextFixture();
  const context = "a1".repeat(32);
  const admission = "dd".repeat(32);
  const contact = "c2".repeat(242);
  const calls: Array<{ command: string; args: Record<string, unknown> }> = [];
  let finishCheck: ((result: unknown) => void) | undefined;
  let held = false;
  let failFirstHeldRead = true;
  let live = true;
  Object.defineProperty(window, "__TAURI_INTERNALS__", { configurable: true, value: {
    async invoke(command: string, args: Record<string, unknown>) {
      calls.push({ command, args });
      const reply = fixture(command, args);
      assert.ok(reply.handled);
      if (command === "check_native_chat_removed_posts") {
        return new Promise(resolve => { finishCheck = resolve; });
      }
      if ("heldAfter" in args) {
        if (failFirstHeldRead) {
          failFirstHeldRead = false;
          throw new Error("Held page read failed");
        }
        if (!held) return { ...(reply.value as object), items: [] };
      }
      return reply.value;
    },
  } });
  Object.defineProperty(globalThis, "HTMLMediaElement", { value: window.HTMLMediaElement, configurable: true });
  Object.defineProperty(globalThis, "MutationObserver", { value: window.MutationObserver, configurable: true });
  const root = document.createElement("div");
  document.body.append(root);
  const instance = mount(NativeTextAudit, {
    target: root,
    props: { server: 1, channel: "1", context, reviewRemovals: [{ admission, epoch: "3", fingerprint: "dc".repeat(8) }], isUiLive: () => live },
  });
  const settle = async () => {
    for (let work = 0; work < 8; work++) { await Promise.resolve(); flushSync(); }
  };
  const button = (label: string) => {
    const found = [...root.querySelectorAll("button")].find(node => node.textContent?.trim() === label);
    assert.ok(found, `missing button ${label}`);
    return found;
  };
  const paste = async () => {
    const select = root.querySelector("select")!;
    const input = root.querySelector("input")!;
    select.value = admission;
    select.dispatchEvent(new window.Event("change", { bubbles: true }));
    input.value = contact;
    input.dispatchEvent(new window.Event("input", { bubbles: true }));
    await settle();
  };
  const checks = () => calls.filter(call => call.command === "check_native_chat_removed_posts");
  try {
    await settle();
    const dialog = root.querySelector("dialog")!;
    dialog.showModal = () => dialog.setAttribute("open", "");
    dialog.close = () => dialog.removeAttribute("open");
    button("Chat history").click();
    button("Held posts").click();
    await settle();
    assert.equal(checks().length, 0);
    assert.equal(button("Check device for posts").disabled, true);

    await paste();
    button("Check device for posts").click();
    await settle();
    assert.deepEqual(checks(), [{ command: "check_native_chat_removed_posts", args: {
      server: 1, expectedContext: context, expectedAdmission: admission, contact,
    } }]);
    assert.equal(root.querySelector("input")?.value, "");
    assert.ok(button("Checking device…").disabled);
    assert.ok(button("Retry").disabled, "a failed page retry cannot displace the current check");
    const waiting = calls.length;
    button("Retry").click();
    assert.equal(calls.length, waiting);
    button("Received history").click();
    await settle();
    const before = calls.length;
    finishCheck?.({ complete: true, held: 1, alreadyInHistory: 0, unavailable: 0 });
    await settle();
    assert.equal(calls.length, before, "a late result cannot reload another tab");
    assert.doesNotMatch(dialog.textContent ?? "", /Device check finished/);

    button("Held posts").click();
    await settle();
    await paste();
    button("Check device for posts").click();
    await settle();
    held = true;
    finishCheck?.({ complete: false, held: 1, alreadyInHistory: 0, unavailable: 1 });
    await settle();
    assert.match(dialog.textContent ?? "", /Device check incomplete/);
    assert.match(dialog.textContent ?? "", /1 post held for review/);
    assert.match(dialog.textContent ?? "", /A late post held for review/);
    assert.deepEqual(calls.at(-1)?.args, {
      server: 1, channel: "1", expectedContext: context, heldAfter: null, limit: 2,
    });

    await paste();
    button("Check device for posts").click();
    await settle();
    finishCheck?.({ complete: true, held: 1, alreadyInHistory: 0, unavailable: 1 });
    await settle();
    assert.match(dialog.textContent ?? "", /Could not confirm the device check/);
    assert.match(dialog.textContent ?? "", /A late post held for review/);

    await paste();
    button("Check device for posts").click();
    await settle();
    live = false;
    const beforeLock = calls.length;
    finishCheck?.({ complete: true, held: 1, alreadyInHistory: 0, unavailable: 0 });
    await settle();
    assert.equal(calls.length, beforeLock);
    assert.doesNotMatch(dialog.textContent ?? "", /Device check finished/);
    assert.ok(calls.every(call => call.command !== "decide_native_chat_held_post"));
  } finally {
    await unmount(instance);
    root.remove();
    Reflect.deleteProperty(window, "__TAURI_INTERNALS__");
    Reflect.deleteProperty(globalThis, "HTMLMediaElement");
    Reflect.deleteProperty(globalThis, "MutationObserver");
  }
});
