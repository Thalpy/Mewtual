// Run with node scripts/native-voice-rtc-browser.mjs after npm ci.
// Default mode uses a stub signalling transport and synthetic microphones.
// Add --video for cameras. --group uses a fixed trio. --room exercises joining and leaving.
// --lan runs one audio endpoint per host with --native-stdio and MEWTUAL_LAN_ROLE.
// --native-stdio is reserved for the Rust vault harnesses. It passes private
// SDP via the owned debugger and anonymous pipes. Never log descriptions.
import { createInterface } from "node:readline";
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync } from "node:fs";
import { createServer } from "node:http";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { build } from "esbuild";
import { ownedDebuggerEndpoint } from "./flow-processes.mjs";
import { ownedRtcBrowserCleanup, installRtcBrowserSignals, watchRtcBrowserParent } from "./voice-rtc-browser-process.mjs";

const lan = process.argv.includes("--lan");
const role = process.env.MEWTUAL_LAN_ROLE;
const group = process.argv.includes("--group");
const room = lan || process.argv.includes("--room");
if (group && room) throw new Error("Choose either group or room");
const native = process.argv.includes("--native-stdio");
const video = process.argv.includes("--video");
if (lan && (!native || video || !["founder", "joiner"].includes(role))) {
  throw new Error("Expected an audio-only native LAN harness with an explicit role");
}
if (native && (process.stdin.isTTY || process.stdout.isTTY)) throw new Error("Expected vault harness");
const lines = native ? createInterface({ input: process.stdin }) : null;
const replies = lines?.[Symbol.asyncIterator]();
if (native && (await replies.next()).value !== "READY") throw new Error("Missing vault harness");

const desktop = fileURLToPath(new URL("..", import.meta.url));
const target = fileURLToPath(new URL("../../../target/", import.meta.url));
const sleep = ms => new Promise(yes => setTimeout(yes, ms));
const browserPath = [process.env.EDGE_PATH, process.env.CHROME_PATH,
  "/usr/bin/google-chrome", "/usr/bin/chromium", "/usr/bin/chromium-browser", "/usr/bin/microsoft-edge",
  "C:/Program Files/Google/Chrome/Application/chrome.exe",
  "C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe",
  "C:/Program Files/Microsoft/Edge/Application/msedge.exe",
].filter(Boolean).find(existsSync);
if (!browserPath) throw new Error("Set EDGE_PATH or CHROME_PATH to a Chromium browser");

const bundle = await build({ stdin: { contents: `
  export { NativeVoiceSession, voiceAttemptId } from "./src/native-voice-session.ts";
  export { NativeVoiceRtc } from "./src/native-voice-rtc.ts";
  ${group || room ? `
    export { createGroupRtc } from "./src/native-group-rtc.ts";
    export { NativeGroupSession } from "./src/native-group-session.ts";
  ` : ""}
  ${room ? 'export { NativeVoiceRoom } from "./src/native-voice-room.ts";' : ""}
`, resolveDir: desktop, loader: "ts" }, bundle: true, format: "iife",
  globalName: "VoiceRtcCheck", write: false, target: "es2022" });
const server = createServer((_request, response) => {
  response.setHeader("Content-Type", "text/html; charset=utf-8");
  response.end("<!doctype html><script>" + bundle.outputFiles[0].text + "</script>");
});
await new Promise(yes => server.listen(0, "127.0.0.1", yes));
const url = `http://127.0.0.1:${server.address().port}/`;
mkdirSync(target, { recursive: true });
const profile = mkdtempSync(join(target, "voice-rtc-edge-"));
let browser, socket;
const cleanup = ownedRtcBrowserCleanup({ getChild: () => browser, getSocket: () => socket, server, profile, target, waitMs: 15_000 });
const removeSignals = installRtcBrowserSignals(cleanup);
// Rust grants 155s for LAN media and another 25s to join after EOF.
// Bound the entire browser lifetime, including debugger startup, so a
// stalled page cannot exhaust the parent's cleanup reserve.
const parent = native ? watchRtcBrowserParent({
  input: process.stdin, output: process.stdout, cleanup, timeoutMs: lan ? 120_000 : undefined,
}) : null;
let serial = 0;
const pending = new Map();
function send(method, params = {}, timeout = room ? 250_000 : native ? 100_000 : 40_000) {
  return new Promise((yes, no) => {
    const id = ++serial;
    const timer = setTimeout(() => { pending.delete(id); no(new Error(`CDP ${method} timed out`)); }, timeout);
    pending.set(id, { finish(message) {
      clearTimeout(timer);
      if (message.error) no(new Error(`CDP ${method} refused`)); else yes(message);
    }, reject() { clearTimeout(timer); no(new Error("Owned RTC browser disconnected")); } });
    socket.send(JSON.stringify({ id, method, params }));
  });
}
async function evaluate(expression) {
  const reply = await send("Runtime.evaluate", { expression, userGesture: true, awaitPromise: true, returnByValue: true });
  if (reply.result.exceptionDetails) throw new Error("RTC browser check failed: " + reply.result.exceptionDetails.text);
  return reply.result.result.value;
}

// Room vaults run concurrently. Route out-of-order replies back to the
// requesting execution context. Pair and fixed group calls are serialized.
const roomContexts = new Map();
async function relay({ payload, executionContextId }) {
  if (room) {
    const { id } = JSON.parse(payload);
    if (!Number.isSafeInteger(id) || roomContexts.has(id) || roomContexts.size >= 48) throw new Error("Invalid room request");
    const { index, request } = JSON.parse(payload);
    roomContexts.set(id, { executionContextId, index, action: request?.action });
  }
  process.stdout.write(payload + "\n");
  const response = await replies.next();
  if (response.done) throw new Error("Voice command pipe closed");
  const value = JSON.parse(response.value);
  if (room) {
    const context = roomContexts.get(value.id);
    executionContextId = context?.executionContextId;
    if (!lan) console.error("Room bridge", context?.index, context?.action, value.reply?.phase ?? (value.error === "Voice busy." ? "busy" : "other"), value.reply?.members?.length ?? "-");
    if (!roomContexts.delete(value.id)) throw new Error("Unknown room response");
  } else {
    const { index, action } = JSON.parse(payload);
    console.error("Voice bridge", index, action, value.phase);
  }
  const reply = await send("Runtime.evaluate", {
    expression: "globalThis.resolveVoice(" + JSON.stringify(value) + ")",
    contextId: executionContextId,
  });
  if (reply.result.exceptionDetails) throw new Error("Voice command delivery failed");
}

try {
  if (parent?.aborted) throw new Error("Vault harness disconnected");
  // The LAN test needs the browser's ordinary microphone-authorized host
  // gathering path. Use Chromium's synthetic devices in this isolated test
  // profile only. The page also checks the fake input before opening it.
  const fakeMedia = lan ? ["--use-fake-device-for-media-stream", "--use-fake-ui-for-media-stream"] : [];
  browser = spawn(browserPath, [...fakeMedia, "--headless=new", "--mute-audio", "--no-first-run", "--no-default-browser-check",
    "--disable-extensions", "--disable-background-networking", "--disable-component-update", "--disable-background-timer-throttling", "--disable-renderer-backgrounding",
    "--disable-backgrounding-occluded-windows", "--remote-debugging-port=0", "--user-data-dir=" + profile, url,
  ], { windowsHide: true, stdio: "ignore" });
  let failure = null;
  browser.on("error", error => { failure = error; });
  browser.on("exit", () => { failure = new Error("Owned RTC browser exited"); });
  const endpoint = await ownedDebuggerEndpoint(profile, () => failure);
  let page = null;
  const deadline = Date.now() + 10_000;
  while (!page && Date.now() < deadline) {
    if (failure) throw failure;
    const pages = await (await fetch(endpoint + "/json/list", { signal: AbortSignal.timeout(2000) })).json();
    page = pages.find(item => item.type === "page" && item.url === url);
    if (!page) await sleep(50);
  }
  if (!page) throw new Error("Owned RTC page did not appear");
  socket = new WebSocket(page.webSocketDebuggerUrl);
  await new Promise((yes, no) => {
    const timer = setTimeout(() => no(new Error("RTC debugger socket did not open")), 10_000);
    socket.onopen = () => { clearTimeout(timer); yes(); };
    socket.onerror = () => { clearTimeout(timer); no(new Error("RTC debugger socket refused")); };
  });
  socket.onmessage = event => {
    const message = JSON.parse(event.data), original = pending.get(message.id);
    if (native && message.method === "Runtime.bindingCalled" && message.params.name === "invokeVoice") {
      void relay(message.params).catch(() => socket.close());
    }
    if (original) { pending.delete(message.id); original.finish(message); }
  };
  socket.onclose = () => { for (const original of pending.values()) original.reject(); pending.clear(); };
  await send("Runtime.enable"); await send("Page.enable");
  let ready = false;
  const bundleDeadline = Date.now() + 10_000;
  while (!ready && Date.now() < bundleDeadline) {
    try { ready = await evaluate("typeof VoiceRtcCheck === 'object'"); } catch { /* navigation replaced the blank context */ }
    if (!ready) await sleep(50);
  }
  if (!ready) throw new Error("Owned RTC bundle did not become ready");

  if (native) await send("Runtime.addBinding", { name: "invokeVoice" });

  // Replace physical devices only. The shipped engine owns both
  // PeerConnections, gathered SDP, senders, receivers and playback.
  async function checkMedia(useNative, useVideo) {
    const wait = async (predicate, label, ms = 8000) => {
      const until = performance.now() + ms;
      while (!predicate()) {
        if (failures.length || performance.now() > until) throw new Error(label + " " + states.join("/") + " " + failures.join("/"));
        await new Promise(resolve => setTimeout(resolve, 40));
      }
    };
    const context = new AudioContext(), inputs = [], outputs = [], failures = [];
    const OriginalAudio = globalThis.Audio;
    globalThis.Audio = class extends OriginalAudio {
      constructor() { super(); outputs.push(this); }
    };
    const frequencies = [440, 880];
    const player = () => {
      const element = document.createElement("video");
      element.muted = element.playsInline = true;
      document.body.appendChild(element);
      return element;
    };
    const screens = useVideo ? [0, 1].map(() => ({ local: player(), remote: player() })) : [];
    const cameras = [];
    function makeCamera() {
      const canvas = document.createElement("canvas");
      canvas.width = 320;
      canvas.height = 180;
      const brush = canvas.getContext("2d");
      // The answerer captures first (red). Animate a strip away from the
      // sample point to keep fresh frames arriving through the encoder.
      const colour = cameras.length ? "lime" : "red";
      let frame = 0;
      const paint = () => {
        brush.fillStyle = colour;
        brush.fillRect(0, 0, 320, 180);
        brush.fillStyle = "white";
        brush.fillRect((frame++ * 8) % 320, 0, 16, 16);
      };
      const [track] = canvas.captureStream(15).getVideoTracks();
      paint();
      cameras.push({ track, timer: setInterval(paint, 65) });
      return track;
    }
    Object.defineProperty(navigator.mediaDevices, "getUserMedia", {
      value: async constraints => {
        if (!constraints.audio || !!constraints.video !== useVideo || inputs.length >= 2) throw new Error("Unexpected capture");
        const oscillator = context.createOscillator(), destination = context.createMediaStreamDestination();
        oscillator.frequency.value = frequencies[inputs.length];
        oscillator.connect(destination);
        oscillator.start();
        inputs.push({ oscillator, track: destination.stream.getAudioTracks()[0] });
        if (useVideo) destination.stream.addTrack(makeCamera());
        return destination.stream;
      },
    });
    // Two serialized calls may overlap a poll or End at the controller.
    // Keep just one request outstanding on the untagged pipe. The Rust
    // harness supplies its own real row, peer, admission and attempt fields.
    let serial = Promise.resolve();
    function invoke(request) {
      serial = serial.then(() => new Promise(resolve => {
        globalThis.resolveVoice = resolve;
        globalThis.invokeVoice(JSON.stringify(request));
      }));
      return serial;
    }
    let offer, answer;
    const states = ["", ""], ended = [false, false];
    const makePeer = index => new VoiceRtcCheck.NativeVoiceSession({
      server: 1, channel: "1", expectedContext: "01".repeat(32), peer: (index ? "11" : "22").repeat(32),
      admission: (index ? "33" : "44").repeat(32), attempt: VoiceRtcCheck.voiceAttemptId(),
      ...(useVideo ? { video: true } : {}),
    }, {
      request: async ({ action, sdp, video }) => {
        if (video !== (useVideo ? true : undefined)) throw new Error("Consent mode changed");
        if (action === "end") {
          const result = useNative ? await invoke({ index, action, video }) : { phase: "ended" };
          ended[index] = result.phase === "ended";
          return result;
        }
        if (action === "offer") {
          if (index !== 0 || offer || !sdp || inputs.length) throw new Error("Unexpected offer or early capture");
          offer = sdp;
        }
        if (action === "answer") {
          if (index !== 1 || answer || !sdp || inputs.length !== 1) throw new Error("Unexpected answer");
          answer = sdp;
        }
        if (useNative) return invoke({ index, action, sdp, video });
        if (index === 0) return answer ? { phase: "accept", sdp: answer } :
          { phase: offer ? "waiting" : "offer" };
        if (!offer) return { phase: "waiting" };
        return answer ? { phase: "active" } : { phase: "answer", sdp: offer };
      },
      rtc: (failed, current) => new VoiceRtcCheck.NativeVoiceRtc(failed, current, screens[index]),
      now: () => performance.now(), current: () => !ended[index],
      state: value => { states[index] = value; },
      ended: message => { if (message) failures.push(message); },
    });
    const caller = makePeer(0), callee = makePeer(1);
    const poll = setInterval(() => { void caller.tick(); void callee.tick(); }, useNative ? 1000 : 100);
    try {
      await context.resume();
      await wait(() => states.every(state => state === "connected"), "Connection", useNative ? 70_000 : 8000);
      const analysers = outputs.map(output => {
        if (output.paused || output.muted || output.volume === 0) throw new Error("Player not active");
        const analyser = context.createAnalyser(), sink = context.createGain();
        analyser.fftSize = 4096;
        analyser.smoothingTimeConstant = 0;
        sink.gain.value = 0;
        context.createMediaStreamSource(output.srcObject).connect(analyser);
        analyser.connect(sink).connect(context.destination);
        return analyser;
      });
      // Receiver zero is the callee. A local loopback would swap the two
      // expected frequencies and cannot satisfy the test.
      const hears = (index, hz) => {
        const analyser = analysers[index];
        const bins = new Float32Array(analyser.frequencyBinCount);
        analyser.getFloatFrequencyData(bins);
        const at = Math.round(hz * analyser.fftSize / context.sampleRate);
        return bins[at] > -35;
      };
      const both = () => hears(0, 880) && hears(1, 440);
      await wait(both, "Two different tones");
      caller.mute(true);
      await wait(() => !hears(0, 880) && hears(1, 440), "One-way mute");
      caller.mute(false);
      await wait(both, "Resume");
      if (useVideo) {
        // Sample decoded playback, not the generated canvases or sender tracks.
        // Verify one camera goes black while both microphones and the other
        // camera keep working, then require colour again after resuming.
        const probe = document.createElement("canvas").getContext("2d", { willReadFrequently: true });
        const shows = (element, colour) => {
          if (element.paused || !element.muted || !element.playsInline || element.readyState < 2) return false;
          probe.drawImage(element, element.videoWidth / 2, element.videoHeight / 2, 1, 1, 0, 0, 1, 1);
          const [r, g, b] = probe.getImageData(0, 0, 1, 1).data;
          if (colour === "red") return r > 170 && g < 70 && b < 70;
          if (colour === "green") return g > 170 && r < 70 && b < 70;
          return Math.max(r, g, b) < 40;
        };
        const [a, b] = screens;
        const live = () => both() && shows(a.local, "green") && shows(a.remote, "red")
          && shows(b.local, "red") && shows(b.remote, "green");
        await wait(live, "Both video directions");
        caller.camera(false);
        await wait(() => both() && shows(a.remote, "red") && shows(b.remote, "black"), "Camera off");
        caller.camera(true);
        await wait(live, "Camera on");
      }
      clearInterval(poll);
      caller.end();
      callee.end();
      await wait(() => ended.every(Boolean), "End");
      return {
        tones: frequencies, mutedAndResumed: true, failures,
        videoChecked: useVideo,
        camerasStopped: cameras.length === (useVideo ? 2 : 0) && cameras.every(({ track }) => track.readyState === "ended"),
        screensReleased: screens.every(({ local, remote }) => [local, remote].every(v => v.paused && !v.srcObject)),
        devicesStopped: inputs.length === 2 && inputs.every(({ track }) => track.readyState === "ended"),
        bothEnded: ended.every(Boolean),
        playbackReleased: outputs.length === 2 && outputs.every(element => element.paused && !element.srcObject),
      };
    } finally {
      clearInterval(poll);
      caller.end();
      callee.end();
      for (const { oscillator } of inputs) oscillator.stop();
      for (const { timer } of cameras) clearInterval(timer);
      await context.close();
    }
  }

  const check = lan ? (await import("./native-lan-browser.mjs")).checkLan
    : room ? (await import("./native-room-browser.mjs")).checkRoom
    : group ? (await import("./native-group-browser.mjs")).checkGroup : checkMedia;
  const args = lan ? JSON.stringify(role) : `${native},${video}`;
  const result = await evaluate(`(${check.toString()})(${args})`);
  if (lan) {
    // The only allowed diagnostics are locally generated counters, protocol
    // names and fixed stages. Do not emit the underlying WebRTC stats.
    console.error("LAN audio", role, result?.stage);
    console.error("LAN RTP packets received", result?.received, "sent", result?.sent);
    for (const field of ["dtlsState", "dtlsCipher", "srtpCipher"]) {
      if (result?.[field]) console.error("LAN", field, result[field]);
    }
    assert.equal(result?.ok, true);
  } else if (group || room) assert.equal(result, true);
  else assert.deepEqual(result, {
    tones: [440, 880], mutedAndResumed: true, failures: [], devicesStopped: true, playbackReleased: true, bothEnded: true,
    videoChecked: video, camerasStopped: true, screensReleased: true,
  });

} finally {
  // Prefer graceful browser shutdown before the shared forced-exit fallback.
  if (!parent?.aborted && socket?.readyState === WebSocket.OPEN && browser.exitCode === null) {
    const exited = new Promise(resolve => browser.once("exit", resolve));
    try { await send("Browser.close", {}, 3000); } catch { /* closing the socket may win */ }
    await Promise.race([exited, new Promise(resolve => setTimeout(resolve, 12_000).unref())]);
  }
  try { await cleanup(); } finally {
    parent?.dispose();
    lines?.close();
    if (native) process.stdin.destroy();
    removeSignals();
  }
  if (parent?.aborted) throw new Error("Vault harness aborted");
}
if (native) process.stdout.write(JSON.stringify({ done: true }) + "\n");
else if (room) console.log("Joined alone, connected two then three participants, recovered the pair and left cleanly.");
else if (group) console.log(`All six audio${video ? " and video" : ""} directions, controls and teardown passed.`);
else if (video) console.log("Two peers exchanged distinct tones and video, muted, paused camera, resumed and released all tracks.");
else console.log("Two browser peers received distinct audio tones, muted, resumed and released both tracks.");
