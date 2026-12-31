import test from "node:test";
import { readFileSync } from "node:fs";
import { stripTypeScriptTypes } from "node:module";
import { keyLabel, parsePushToTalk, pushToTalkEvent } from "./push-to-talk.ts";
import assert from "node:assert/strict";
import { flushSync, mount, unmount } from "svelte";
import NativeVoice from "./NativeVoice.svelte";
import { NativeVoiceRtc } from "./native-voice-rtc.ts";
import type { VoiceRequest } from "./native-voice-session.ts";

for (const video of [false, true]) test(`explicit ${video ? "video" : "voice"} selection binds full identity and admission until unmount`, async () => {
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
    props: { server: 7, context: "f".repeat(64), channel: "9", mount: 1, peers, talkKey: "", mic: "", output: "",
      current: () => current, busy: (active: boolean) => { changes.push(active); } },
  });
  try {
    flushSync();
    const dialog = target.querySelector("dialog")!;
    dialog.showModal = () => dialog.setAttribute("open", "");
    dialog.close = () => dialog.removeAttribute("open");
    instance.choose(video);
    instance.choose(!video); // A second click cannot switch a visible consent dialog.
    flushSync();
    const button = dialog.querySelector<HTMLButtonElement>("button.primary")!;
    assert.equal(button.disabled, true);
    const select = dialog.querySelector("select")!;
    select.selectedIndex = 2;
    select.dispatchEvent(new window.Event("change"));
    flushSync();
    assert.match(dialog.textContent!, /network addresses/);
    assert.equal(dialog.textContent!.includes("microphone and the default camera"), video);
    assert.equal(button.textContent!.trim(), video ? "Start video" : "Start voice");
    assert.equal(target.querySelectorAll("video").length, 0);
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
      peer: peers[1].identity, admission: peers[1].admission, attempt: requests[0].attempt, action: "start", ...(video ? { video: true } : {}) });
    const streams = [...target.querySelectorAll("video")];
    assert.equal(streams.length, video ? 2 : 0);
    if (video) {
      assert.ok(streams.every(stream => stream.muted && stream.playsInline));
      const pause = [...target.querySelectorAll("button")].find(b => b.textContent === "Pause video")!;
      pause.click();
      flushSync();
      assert.equal(pause.textContent, "Resume video");
      assert.ok(streams.every(stream => stream.isConnected));
    }
    assert.match(target.querySelector('[role="status"]')!.textContent!, /Waiting for the other device and a connection…/);
  } finally {
    await unmount(instance);
    target.remove();
    Reflect.deleteProperty(window, "__TAURI_INTERNALS__");
  }
  assert.deepEqual(requests[1], { ...requests[0], action: "end" });
  assert.deepEqual(changes, [true, false]);
});

for (const video of [false, true]) test("native push to talk starts silent and never overrides explicit mute" + (video ? " on video" : " on voice"), async t => {
  const gates: boolean[] = [];
  const native = { async invoke(_command: string, args: VoiceRequest) {
    assert.ok(!("mic" in args) && !("output" in args));
    return { phase: "offer" };
  } };
  Object.defineProperty(window, "__TAURI_INTERNALS__", { value: native, configurable: true });
  Object.defineProperty(globalThis, "HTMLMediaElement", { value: window.HTMLMediaElement, configurable: true });
  Object.defineProperty(globalThis, "MutationObserver", { value: window.MutationObserver, configurable: true });
  t.mock.method(NativeVoiceRtc.prototype, "offer", async () => "offer");
  t.mock.method(NativeVoiceRtc.prototype, "mute", (muted: boolean) => gates.push(muted));
  t.mock.method(NativeVoiceRtc.prototype, "camera", () => {});
  t.mock.method(NativeVoiceRtc.prototype, "close", () => {});
  const target = document.createElement("div");
  document.body.append(target);
  const instance = mount(NativeVoice, {
    target, props: { server: 7, context: "f".repeat(64), channel: "9", mount: 1,
      peers: [{ name: "Ember", fingerprint: "abcdef", identity: "a".repeat(64), admission: "b".repeat(64) }],
      current: () => true, busy: () => {}, talkKey: "Space", mic: "chosen mic", output: "chosen output" },
  });
  try {
    flushSync();
    const dialog = target.querySelector("dialog")!;
    dialog.showModal = () => dialog.setAttribute("open", "");
    dialog.close = () => dialog.removeAttribute("open");
    instance.choose(video);
    flushSync();
    assert.match(dialog.textContent!, /Hold Space/);
    dialog.querySelector<HTMLButtonElement>("button.primary")!.click();
    for (let i = 0; i < 10; i++) await Promise.resolve();
    flushSync();
    assert.deepEqual(gates, [true]);
    const mute = [...target.querySelectorAll("button")].find(b => b.textContent === "Mute")!;
    instance.talk(true);
    instance.talk(false);
    mute.click();
    instance.talk(true);
    instance.talk(false);
    mute.click();
    assert.deepEqual(gates, [true, false, true, true, true, true, true]);
    instance.talk(true);
    instance.end();
    instance.talk(true);
    assert.equal(gates.length, 8);
  } finally {
    await unmount(instance);
    target.remove();
    Reflect.deleteProperty(window, "__TAURI_INTERNALS__");
  }
});

test("native hold requires a focused trusted key, closes on release and retires on mode change", () => {
  const app = readFileSync(new URL("./App.svelte", import.meta.url), "utf8");
  const source = app.slice(app.indexOf("  function savePushToTalk("), app.indexOf("  function joinActiveVoice("));
  const gates: Array<boolean | string> = [];
  const scope = {
    pushToTalk: { mode: "ptt", key: "Space" }, pushToTalkEvent, parsePushToTalk,
    inCall: false, nativeVoiceBusy: true, pttHeld: false, pttCapturing: false,
    document: { hasFocus: () => true, hidden: false },
    nativeVoice: { talk: (held: boolean) => gates.push(held), end: () => gates.push("end") },
    applyMicGate() {}, pushInstState() {}, localStorage: { setItem() {} }, PTT_KEY: "test",
  };
  const handlers = new Function("scope", `with (scope) {
    ${stripTypeScriptTypes(source)}
    return {onPttKeyDown, onPttKeyUp, releasePtt, savePushToTalk};
  }`)(scope);
  const press = { code: "Space", isTrusted: true, preventDefault() {} };
  handlers.onPttKeyDown({ ...press, target: { tagName: "INPUT" } });
  handlers.onPttKeyDown({ ...press, isTrusted: false });
  scope.document.hidden = true;
  handlers.onPttKeyDown(press);
  scope.document.hidden = false;
  handlers.onPttKeyDown(press);
  handlers.onPttKeyUp({ ...press, target: { tagName: "INPUT" } });
  handlers.onPttKeyDown(press);
  handlers.releasePtt();
  handlers.onPttKeyDown({ ...press, repeat: true });
  handlers.savePushToTalk({ mode: "open", key: "Space" });
  assert.deepEqual(gates, [true, false, true, false, "end"]);
  assert.match(app, /window\.addEventListener\("keyup", onPttKeyUp, true\)/);
  assert.match(app, /const onBlur = \(\) => \{[^}]+releasePtt\(\)/);
  assert.match(app, /if \(!documentVisible\) releasePtt\(\)/);
});

test("malformed talk key never selects open mic and saved device reset refuses live calls", () => {
  const app = readFileSync(new URL("./App.svelte", import.meta.url), "utf8");
  const source = app.slice(app.indexOf("  function nativeTalkKey()"), app.indexOf("  function savePushToTalk("));
  const devices: string[] = [];
  const scope = {
    pushToTalk: parsePushToTalk({ mode: "ptt", key: "Key" }), keyLabel,
    inCall: false, nativeVoiceBusy: true,
    setMicDevice: (id: string) => devices.push("mic:" + id),
    setSpkDevice: (id: string) => devices.push("speaker:" + id),
  };
  const handlers = new Function("scope", `with (scope) {
    ${stripTypeScriptTypes(source)}
    return {nativeTalkKey, resetSavedCallDevices};
  }`)(scope);
  assert.equal(keyLabel(scope.pushToTalk.key), "");
  assert.equal(handlers.nativeTalkKey(), "your talk key");
  assert.match(app, /talkKey=\{nativeTalkKey\(\)\}/);
  scope.pushToTalk.mode = "open";
  assert.equal(handlers.nativeTalkKey(), "");
  handlers.resetSavedCallDevices();
  scope.nativeVoiceBusy = false;
  scope.inCall = true;
  handlers.resetSavedCallDevices();
  assert.equal(devices.length, 0);
  scope.inCall = false;
  handlers.resetSavedCallDevices();
  assert.deepEqual(devices, ["mic:", "speaker:"]);
});
