import test from "node:test";
import assert from "node:assert/strict";
import { flushSync, mount, unmount } from "svelte";
import NativeVoice from "./NativeVoice.svelte";
import type { VoiceRequest } from "./native-voice-session.ts";

test("explicit selection routes a single voice attempt by full identity and admission, retired on unmount", async () => {
  const requests: VoiceRequest[] = [], changes: boolean[] = [];
  const native = {
    async invoke(command: string, args: VoiceRequest) {
      assert.equal(command, "native_voice_call");
      requests.push(args);
      return { phase: "waiting" };
    },
  };
  Object.defineProperty(window, "__TAURI_INTERNALS__", { value: native, configurable: true });
  Object.defineProperty(globalThis, "HTMLMediaElement", { value: window.HTMLMediaElement, configurable: true });
  Object.defineProperty(globalThis, "MutationObserver", { value: window.MutationObserver, configurable: true });
  const peers = ["a", "b"].map(id => ({
    name: "Identical", fingerprint: "12345678", identity: id.repeat(64), admission: ("1" + id).repeat(32),
  }));
  const target = document.createElement("div");
  document.body.append(target);
  let current = true;
  const instance = mount(NativeVoice, {
    target,
    props: { server: 7, context: "f".repeat(64), channel: "9", mount: 1, peers,
      current: () => current, busy: (active: boolean) => { changes.push(active); } },
  });
  try {
    flushSync();
    const dialog = target.querySelector("dialog")!;
    dialog.showModal = () => dialog.setAttribute("open", "");
    dialog.close = () => dialog.removeAttribute("open");
    instance.choose();
    flushSync();
    const button = dialog.querySelector<HTMLButtonElement>("button.primary")!;
    assert.equal(button.disabled, true);
    const select = dialog.querySelector("select")!;
    select.selectedIndex = 2;
    select.dispatchEvent(new window.Event("change"));
    flushSync();
    assert.match(dialog.textContent!, /network addresses/);
    assert.ok(dialog.textContent!.includes(peers[1].identity));
    current = false;
    button.click();
    assert.equal(requests.length, 0);
    current = true;
    button.click();
    button.click();
    for (let i = 0; i < 5; i++) await Promise.resolve();
    flushSync();
    assert.equal(requests.length, 1);
    assert.deepEqual(requests[0], { server: 7, expectedContext: "f".repeat(64), channel: "9",
      peer: peers[1].identity, admission: peers[1].admission, attempt: requests[0].attempt, action: "start" });
    assert.match(target.querySelector('[role="status"]')!.textContent!, /Waiting/);
  } finally {
    await unmount(instance);
    target.remove();
    Reflect.deleteProperty(window, "__TAURI_INTERNALS__");
  }
  assert.deepEqual(requests[1], { ...requests[0], action: "end" });
  assert.deepEqual(changes, [true, false]);
});
