// Optional, synthetic LAN endpoint for the Rust two-vault harness. Install
// @roamhq/wrtc@0.10.0 outside the repository. Its Node bindings provide an
// actual ICE/DTLS/SRTP transport without opening physical media devices.
import { createRequire } from "node:module";
import { webcrypto } from "node:crypto";
import { createInterface } from "node:readline";
import { isIPv4 } from "node:net";
import { fileURLToPath } from "node:url";
import { setTimeout as sleep } from "node:timers/promises";
import { build } from "esbuild";

let stage = "bootstrap";
let abort = () => {};
let failing = false;
function fail() {
  if (failing) return;
  failing = true;
  // A parent can disappear with both output pipes blocked. Never wait on
  // a native reply or an unbounded diagnostic flush in the failure path.
  setTimeout(() => process.exit(1), 250);
  try { abort(); } catch { /* No success verdict after failed cleanup. */ }
  // Native errors and invalid IPC input can contain descriptions and identifiers.
  process.stderr.write("LAN audio endpoint failed at " + stage + "\n", () => process.exit(1));
}
process.on("uncaughtException", fail);
process.on("unhandledRejection", fail);
function check(ok) { if (!ok) throw new Error("LAN check failed"); }

function privateV4(ip) {
  if (!isIPv4(ip)) return false;
  const [a, b, , d] = ip.split(".").map(Number);
  return d !== 255 && (a === 10 || (a === 172 && b >= 16 && b <= 31) || (a === 192 && b === 168));
}

// wrtc copies candidate dictionary fields instead of parsing the candidate
// string as a browser does. Only support numeric private host endpoints.
// NativeVoiceRtc still validates complete lines, extension fields and the
// parsed destination before passing any remote description to libwebrtc.
function host(candidate) {
  const match = /^candidate:[a-zA-Z0-9+/]{1,32} 1 (udp|tcp) [1-9]\d{0,9} ([0-9.]+) ([1-9]\d{0,4}) typ host(?: |$)/.exec(candidate);
  if (!match || !privateV4(match[2]) || Number(match[3]) > 65535) return null;
  return { protocol: match[1], address: match[2], port: Number(match[3]), type: "host" };
}

// Keep references across failed attempts. In particular the last peer
// connection closing says nothing about an earlier, abandoned connection.
function teardownAudit(token) {
  const connections = new Set(), ended = new Set();
  let left = false;
  return {
    track(pc) { connections.add(pc); },
    reply(request, reply) {
      if (reply?.phase !== "ended") return;
      if (request.action === "end" && request.room === token) ended.add(request.attempt);
      if (request.action === "leave" && request.attempt === token) left = true;
    },
    released(attempt) {
      return left && ended.has(attempt) && connections.size > 0 &&
        [...connections].every(pc => pc.connectionState === "closed");
    },
    // Only after failure: never fix up a missing production close before checking it.
    abort() {
      for (const pc of connections) if (pc.connectionState !== "closed") pc.close();
    },
  };
}

function installAudio(wrtc, founder, audit) {
  const [sendHz, sendAck, receiveHz, receiveAck] = founder
    ? [440, 1270, 880, 1530] : [880, 1530, 440, 1270];
  const { RTCAudioSource, RTCAudioSink } = wrtc.nonstandard;
  const active = new Set();
  const players = new Set();
  let pc;
  globalThis.MediaStream = wrtc.MediaStream;
  globalThis.RTCIceCandidate = class extends wrtc.RTCIceCandidate {
    constructor(init) {
      const endpoint = host(init.candidate);
      check(endpoint);
      super({ ...init, ...endpoint });
    }
  };
  globalThis.RTCPeerConnection = class extends wrtc.RTCPeerConnection {
    constructor(config) {
      super(config);
      pc = this;
      audit.track(this);
      // Node also gathers loopback/public addresses. Only advertise this
      // test's private local IPv4 candidates. Never edit remote input.
      return new Proxy(this, {
        get(target, key) {
          if (key !== "localDescription") {
            const value = target[key];
            return typeof value === "function" ? value.bind(target) : value;
          }
          const desc = target.localDescription;
          if (!desc) return null;
          const sdp = desc.sdp.split("\r\n").filter(line =>
            !line.startsWith("a=candidate:") || host(line.slice(2))).join("\r\n");
          return { type: desc.type, sdp };
        },
      });
    }
    async setLocalDescription(description) {
      // This binding predates implicit offer/answer generation.
      const desc = description ?? await (this.signalingState === "have-remote-offer"
        ? this.createAnswer() : this.createOffer());
      return super.setLocalDescription(desc);
    }
  };

  Object.defineProperty(globalThis, "navigator", { value: { mediaDevices: {
    async getUserMedia({ audio, video }) {
      check(audio && video === false);
      const source = new RTCAudioSource();
      const track = source.createTrack();
      const rate = 48000;
      let offset = 0;
      active.add(track);
      const timer = setInterval(() => {
        if (track.readyState !== "live") {
          clearInterval(timer);
          active.delete(track);
          return;
        }
        const acknowledgement = [...players].some(player => player.baseMs >= 2000);
        const samples = new Int16Array(480);
        for (let i = 0; i < samples.length; i++) {
          const time = 2 * Math.PI * offset++ / rate;
          const ack = acknowledgement ? Math.sin(time * sendAck) : 0;
          samples[i] = Math.round(0.22 * 32767 * (Math.sin(time * sendHz) + ack));
        }
        source.onData({ samples, sampleRate: rate, bitsPerSample: 16, channelCount: 1, numberOfFrames: samples.length });
      }, 10);
      return new wrtc.MediaStream([track]);
    },
  } }, configurable: true });

  globalThis.Audio = class {
    paused = true;
    baseMs = 0;
    bothMs = 0;
    async play() {
      const [track] = this.srcObject.getAudioTracks();
      check(track?.readyState === "live");
      this.sink = new RTCAudioSink(track);
      this.paused = false;
      players.add(this);
      this.sink.ondata = ({ samples, sampleRate, channelCount, numberOfFrames }) => {
        // Require positive evidence of the remote frequency. Silence,
        // local loopback, and packet counters alone cannot pass this check.
        let sin = 0, cos = 0, ackSin = 0, ackCos = 0, energy = 0;
        for (let i = 0; i < numberOfFrames; i++) {
          const x = samples[i * channelCount];
          const phase = 2 * Math.PI * receiveHz * i / sampleRate;
          sin += x * Math.sin(phase);
          cos += x * Math.cos(phase);
          const ack = 2 * Math.PI * receiveAck * i / sampleRate;
          ackSin += x * Math.sin(ack);
          ackCos += x * Math.cos(ack);
          energy += x * x;
        }
        // Project onto the two expected sinusoids. Each carries about
        // half the energy once the far side acknowledges our base tone.
        const present = (s, c) => energy > numberOfFrames * 40000 &&
          2 * (s * s + c * c) > 0.22 * numberOfFrames * energy;
        if (present(sin, cos)) {
          const ms = 1000 * numberOfFrames / sampleRate;
          this.baseMs += ms;
          if (this.baseMs >= 2000 && present(ackSin, ackCos)) this.bothMs += ms;
        }
      };
    }
    pause() {
      this.paused = true;
      this.sink?.stop();
      players.delete(this);
    }
  };
  return {
    player: () => players.size === 1 ? [...players][0] : null,
    abort() {
      for (const player of players) player.pause();
      for (const track of active) track.stop();
    },
    released: () => players.size === 0 && [...active].every(t => t.readyState === "ended"),
    async stats() {
      check(pc?.connectionState === "connected");
      const stats = [...(await pc.getStats()).values()];
      const incoming = stats.find(s => s.type === "inbound-rtp");
      const outgoing = stats.find(s => s.type === "outbound-rtp");
      check(incoming?.bytesReceived > 0 && incoming.packetsReceived > 0);
      check(outgoing?.bytesSent > 0 && outgoing.packetsSent > 0);
      const transport = stats.find(s => s.type === "transport");
      for (const field of ["dtlsState", "dtlsCipher", "srtpCipher"]) {
        if (/^[A-Za-z0-9_-]{1,80}$/.test(transport?.[field] ?? "")) console.error("LAN", field, transport[field]);
      }
      console.error("LAN RTP packets received", incoming.packetsReceived, "sent", outgoing.packetsSent);
      return { received: incoming.packetsReceived, sent: outgoing.packetsSent };
    },
  };
}

async function main() {
  check(!process.stdin.isTTY && !process.stdout.isTTY && process.env.MEWTUAL_LAN_WRTC);
  let finished = false;
  const lines = createInterface({ input: process.stdin });
  lines.once("close", () => { if (!finished) fail(); });
  const input = lines[Symbol.asyncIterator]();
  check((await input.next()).value === "READY");
  const require = createRequire(process.env.MEWTUAL_LAN_WRTC + "/package.json");
  const wrtc = require("@roamhq/wrtc");
  if (!globalThis.crypto) globalThis.crypto = webcrypto;
  const desktop = fileURLToPath(new URL("..", import.meta.url));
  const bundle = await build({ stdin: { contents: `
    export { NativeVoiceRoom } from "./src/native-voice-room.ts";
    export { NativeVoiceRtc } from "./src/native-voice-rtc.ts";
    export { voiceAttemptId } from "./src/native-voice-session.ts";
  `, resolveDir: desktop, loader: "ts" }, bundle: true, format: "esm",
    platform: "node", write: false, target: "es2022", logLevel: "silent" });
  const { NativeVoiceRoom, NativeVoiceRtc, voiceAttemptId } =
    await import("data:text/javascript;base64," + Buffer.from(bundle.outputFiles[0].contents).toString("base64"));

  let serial = 0;
  const pending = new Map();
  function invoke(data) {
    check(!failing && pending.size < 16);
    return new Promise((resolve, reject) => {
      const id = ++serial;
      pending.set(id, { resolve, reject });
      process.stdout.write(JSON.stringify({ id, ...data }) + "\n");
    });
  }
  void (async () => {
    for (;;) {
      const line = await input.next();
      if (line.done && finished) return;
      check(!line.done);
      const result = JSON.parse(line.value);
      const task = pending.get(result.id);
      check(task && pending.delete(result.id));
      if (result.error !== undefined) task.reject(result.error === "Voice busy." ? "Voice busy." : "Unavailable");
      else task.resolve(result.reply);
    }
  })().catch(fail);

  const setup = await invoke({ bootstrap: true });
  check(setup.allowed.length === 1 && setup.allowed[0].peer !== setup.identity);
  const role = process.env.MEWTUAL_LAN_ROLE;
  check(role === "founder" || role === "joiner");
  const token = voiceAttemptId();
  const audit = teardownAudit(token);
  const audio = installAudio(wrtc, role === "founder", audit);
  let snapshot, ended = false, latestAttempt, measuredAttempt;
  const room = new NativeVoiceRoom({ ...setup.target, attempt: token }, {
    now: () => performance.now(),
    request: async request => {
      if (request.action === "start") latestAttempt = request.attempt;
      const result = await invoke({ request });
      audit.reply(request, result);
      return result;
    },
    current: () => !ended,
    allowed: member => setup.allowed.some(m => member.peer === m.peer && member.admission === m.admission),
    state: next => { snapshot = next; },
    ended: () => { ended = true; },
    rtc: (failed, fresh, video) => {
      check(!video);
      return new NativeVoiceRtc(failed, fresh);
    },
    groupRtc: () => { throw new Error("Unexpected group"); },
  });
  stage = "room";
  const tick = setInterval(() => void room.tick(), 500);
  abort = () => {
    clearInterval(tick);
    room.end();
    audio.abort();
    audit.abort();
  };
  try {
    void room.tick();
    const deadline = performance.now() + 100000;
    while (snapshot?.phase !== "connected" || !(audio.player()?.baseMs >= 2000)) {
      check(!ended && performance.now() < deadline);
      stage = snapshot?.phase ?? "joining";
      await sleep(100);
    }
    stage = "remote acknowledgement";
    const player = audio.player();
    measuredAttempt = latestAttempt;
    check(measuredAttempt);
    const before = await audio.stats();
    while (player.bothMs < 1000) {
      check(!ended && audio.player() === player && performance.now() < deadline);
      await sleep(50);
    }
    stage = "RTP growth";
    const after = await audio.stats();
    check(measuredAttempt === latestAttempt && audio.player() === player &&
      after.sent > before.sent && after.received > before.received);
    // The other endpoint may still be completing its own measurement.
    clearInterval(tick);
    await sleep(3000);
  } finally {
    clearInterval(tick);
    room.end();
  }
  stage = "leave";
  const end = performance.now() + 5000;
  while (pending.size && performance.now() < end) await sleep(50);
  check(!failing && !pending.size && audit.released(measuredAttempt) && audio.released());
  finished = true;
  lines.close();
  process.stdout.write('{"done":true}\n', error => process.exit(error || failing ? 1 : 0));
}

// Run with --self-test without installing wrtc. Use an inert close and
// a stale End to reproduce two independent false-success cases.
function testTeardown() {
  const audit = teardownAudit("room");
  const abandoned = { connectionState: "connected", close() {} };
  const current = { connectionState: "closed" };
  audit.track(abandoned);
  audit.track(current);
  const reply = { phase: "ended" };
  audit.reply({ action: "end", room: "room", attempt: "old" }, reply);
  abandoned.close();
  audit.reply({ action: "leave", attempt: "room" }, reply);
  check(!audit.released("old"));
  abandoned.connectionState = "closed";
  check(!audit.released("retry"));
  audit.reply({ action: "end", room: "room", attempt: "retry" }, reply);
  check(audit.released("retry"));

  const other = teardownAudit("other");
  other.track(current);
  other.reply({ action: "end", room: "other", attempt: "call" }, reply);
  other.reply({ action: "leave", attempt: "wrong" }, reply);
  check(!other.released("call"));
}

if (process.argv[2] === "--self-test") {
  testTeardown();
} else {
  setTimeout(fail, 125000);
  main().catch(fail);
}
