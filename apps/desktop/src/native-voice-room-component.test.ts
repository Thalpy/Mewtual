import test from "node:test";
import assert from "node:assert/strict";
import { flushSync, mount, unmount } from "svelte";
import { NativeVoiceRtc } from "./native-voice-rtc.ts";
import NativeVoice from "./NativeVoice.svelte";
import type { RoomMember, RoomRequest } from "./native-voice-room.ts";

for (const mode of ["solo", "voice", "video", "direct", "retry"]) test("channel Join voice: " + mode, async t => {
  const requests: RoomRequest[] = [], changes: boolean[] = [];
  const video = mode === "video";
  const members: RoomMember[] = [];
  const native = {
    async invoke(command: string, args: RoomRequest) {
      assert.equal(command, "native_voice_call");
      requests.push(args);
      if (mode === "retry" && args.action === "start") return { phase: "answer", sdp: "offer" };
      if (mode === "retry" && args.action === "answer") return { phase: "active" };
      return args.action === "room" ? { phase: "room", members, full: false } : { phase: "waiting" };
    },
  };
  Object.defineProperty(window, "__TAURI_INTERNALS__", { value: native, configurable: true });
  Object.defineProperty(globalThis, "HTMLMediaElement", { value: window.HTMLMediaElement, configurable: true });
  Object.defineProperty(globalThis, "MutationObserver", { value: window.MutationObserver, configurable: true });
  const peers = mode === "solo" ? [] : ["a", "b"].map(id => ({
    name: "Alex", fingerprint: id.repeat(16), identity: id.repeat(64), admission: ("1" + id).repeat(32),
  }));
  const target = document.createElement("div");
  document.body.append(target);
  const instance = mount(NativeVoice, {
    target,
    props: { server: 7, context: "f".repeat(64), channel: "9", mount: 1, peers,
      talkKey: "Space", mic: "", output: "", current: () => true, busy: active => changes.push(active) },
  });
  const settle = async () => {
    for (let i = 0; i < 20; i++) await Promise.resolve();
    flushSync();
  };
  try {
    flushSync();
    const dialog = target.querySelector("dialog")!;
    dialog.showModal = () => dialog.setAttribute("open", "");
    dialog.close = () => dialog.removeAttribute("open");
    instance.join();
    flushSync();
    const button = dialog.querySelector<HTMLButtonElement>("button.primary")!;
    assert.equal(button.textContent?.trim(), "Join room");
    assert.equal(button.disabled, false);
    assert.match(dialog.textContent!, /network addresses/);
    assert.match(dialog.textContent!, /Hold Space/);
    assert.equal(dialog.querySelector("select"), null);
    assert.equal(requests.length, 0);
    const camera = dialog.querySelector<HTMLInputElement>('input[type="checkbox"]')!;
    assert.equal(camera.checked, false);
    if (mode === "direct") {
      dialog.querySelector<HTMLButtonElement>(".direct")!.click();
      flushSync();
      assert.ok(dialog.querySelector("select"));
      assert.equal(requests.length, 0);
      return;
    }
    if (video) camera.click();
    t.mock.timers.enable({ apis: ["setInterval", "Date"], now: 100_000 });
    let captures = 0;
    if (mode === "retry") {
      t.mock.method(NativeVoiceRtc.prototype, "answer", async () => {
        if (++captures < 3) throw new Error("private device name");
        return "answer";
      });
      t.mock.method(NativeVoiceRtc.prototype, "connected", () => true);
    }
    button.click();
    await settle();
    const status = () => target.querySelector('[role="status"]')!.textContent!;
    assert.match(status(), /Waiting for others/);
    assert.equal(requests.length, 1);
    assert.deepEqual(requests[0], { server: 7, expectedContext: "f".repeat(64), channel: "9",
      attempt: requests[0].attempt, action: "room", ...(video ? { video: true } : {}) });
    if (mode === "retry") {
      const p = peers[0];
      members.push({ peer: p.identity, admission: p.admission, nonce: p.identity, video: false });
      t.mock.timers.tick(1000);
      await settle();
      assert.match(status(), /Retrying/);
      assert.doesNotMatch(status(), /Voice & Calls|private device name/);
      t.mock.timers.tick(1000);
      await settle();
      assert.match(status(), /permissions/);
      assert.match(status(), /Voice & Calls/);
      assert.doesNotMatch(target.textContent!, /private device name/);
      for (let i = 0; i < 3; i++) {
        t.mock.timers.tick(1000);
        await settle();
      }
      assert.equal(captures, 3);
      assert.match(status(), /Voice connected/);
      assert.doesNotMatch(status(), /Voice & Calls|permissions/);
      return;
    }
    for (const p of peers) {
      members.push({ peer: p.identity, admission: p.admission, nonce: p.identity, video: true });
      t.mock.timers.tick(1000);
      await settle();
      assert.ok(status().includes(p.fingerprint));
      assert.ok(status().includes(p.name));
      if (video) {
        const tile = target.querySelectorAll("figcaption")[members.length - 1];
        assert.equal(tile.title, p.identity);
        assert.equal(tile.textContent, "#" + members.length + " Alex");
        assert.ok(status().includes(tile.textContent + " " + p.fingerprint));
      }
      assert.equal(target.querySelectorAll(".video-pair:not(.concealed) figure:not(.concealed)").length, video ? members.length + 1 : 0);
    }
    members.splice(0);
    t.mock.timers.tick(1000);
    await settle();
    assert.match(status(), /Waiting for others/);
    const leave = [...target.querySelectorAll("button")].find(b => b.textContent === "Leave voice")!;
    leave.click();
    await settle();
    assert.equal(requests.at(-1)?.action, "leave");
    assert.equal(requests.at(-1)?.attempt, requests[0].attempt);
    assert.deepEqual(changes, [true, false]);
  } finally {
    await unmount(instance);
    target.remove();
    Reflect.deleteProperty(window, "__TAURI_INTERNALS__");
  }
});
