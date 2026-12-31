import test from "node:test";
import assert from "node:assert/strict";
import { flushSync, mount, unmount } from "svelte";
import NativeVoice from "./NativeVoice.svelte";
import type { GroupRequest } from "./native-group-session.ts";

for (const video of [false, true]) test("explicit three-way selection on " + (video ? "video" : "voice"), async () => {
  const requests: GroupRequest[] = [], changes: boolean[] = [];
  const native = {
    async invoke(command: string, args: GroupRequest) {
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
  const instance = mount(NativeVoice, {
    target,
    props: { server: 7, context: "f".repeat(64), channel: "9", mount: 1, peers,
      talkKey: "Space", mic: "", output: "", current: () => true, busy: active => changes.push(active) },
  });
  try {
    flushSync();
    const dialog = target.querySelector("dialog")!;
    dialog.showModal = () => dialog.setAttribute("open", "");
    dialog.close = () => dialog.removeAttribute("open");
    instance.choose(video);
    flushSync();
    const selects = [...dialog.querySelectorAll("select")];
    const choose = (i: number, index: number) => {
      selects[i].selectedIndex = index;
      selects[i].dispatchEvent(new window.Event("change"));
      flushSync();
    };
    const button = dialog.querySelector<HTMLButtonElement>("button.primary")!;
    assert.equal(selects.length, 2);
    assert.equal(button.disabled, true);
    choose(0, 1);
    assert.equal(selects[1].options[1].disabled, true);
    choose(1, 1);
    assert.equal(button.disabled, true);
    button.click();
    assert.equal(requests.length, 0);
    choose(1, 2);
    assert.equal(button.textContent?.trim(), video ? "Start group video" : "Start group voice");
    assert.match(dialog.textContent!, /All three of you/);
    assert.match(dialog.textContent!, /both other devices/);
    assert.equal(dialog.textContent!.includes("default camera"), video);
    assert.match(dialog.textContent!, /Hold Space/);
    for (const p of peers) assert.ok(dialog.textContent!.includes(p.identity));
    button.click();
    for (let i = 0; i < 15; i++) await Promise.resolve();
    flushSync();
    assert.equal(requests.length, 2);
    assert.match(target.querySelector('[role="status"]')!.textContent!, /Waiting for both devices/);
    assert.equal(target.querySelectorAll("video").length, video ? 3 : 0);
    if (video) {
      const captions = [...target.querySelectorAll("figcaption")];
      const labels = [...target.querySelectorAll<HTMLElement>('[role="status"] bdi[title]')];
      peers.forEach((p, i) => {
        assert.equal(captions[i].title, p.identity);
        assert.equal(captions[i].textContent, "#" + (i + 1) + " Identical");
        assert.equal(labels[i].title, p.identity);
        assert.equal(labels[i].textContent, captions[i].textContent + " " + p.fingerprint);
      });
    }
    instance.talk(true);
    instance.talk(false);
    instance.end();
    flushSync();
    assert.deepEqual(requests.map(r => r.action), ["start", "start", "end", "end"]);
    requests.forEach((request, i) => {
      const first = peers[i % 2], second = peers[1 - i % 2];
      assert.deepEqual(request, { server: 7, expectedContext: "f".repeat(64), channel: "9",
        peer: first.identity, admission: first.admission,
        otherPeer: second.identity, otherAdmission: second.admission,
        attempt: requests[0].attempt, action: i < 2 ? "start" : "end", ...(video ? { video: true } : {}) });
    });
    assert.deepEqual(changes, [true, false]);
    assert.equal(target.querySelectorAll("video").length, 0);
    instance.choose(false);
    flushSync();
    assert.equal(selects[1].value, "");
    assert.equal(button.disabled, true);
  } finally {
    await unmount(instance);
    target.remove();
    Reflect.deleteProperty(window, "__TAURI_INTERNALS__");
  }
});
