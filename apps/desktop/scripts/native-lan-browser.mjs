// Runs inside the isolated Chromium page. One real NativeVoiceRoom and
// one WebRTC connection per host. No SDP, addresses or IDs leave via logs.
export async function checkLan(role) {
  const founder = role === "founder";
  const [base, ack, remoteBase, remoteAck] = founder ? [440, 1270, 880, 1530] : [880, 1530, 440, 1270];
  const pending = new Map(), sources = [];
  const result = { ok: false, stage: "bootstrap", sent: 0, received: 0 };
  let serial = 0, failed = false, stopping = false, left = false, ended = false;
  let room, capture, output, connection, context, poll, input, phase;
  const sleep = ms => new Promise(resolve => setTimeout(resolve, ms));
  const ensure = condition => { if (!condition) throw new Error("LAN check failed"); };
  globalThis.resolveVoice = ({ id, reply, error }) => {
    const operation = pending.get(id);
    ensure(operation && pending.delete(id));
    if (error !== undefined) operation.reject(error);
    else operation.resolve(reply);
  };
  const invoke = data => new Promise((resolve, reject) => {
    const id = ++serial;
    pending.set(id, { resolve, reject });
    globalThis.invokeVoice(JSON.stringify({ id, ...data }));
  });

  async function wait(stage, condition, ms) {
    result.stage = stage;
    const deadline = performance.now() + ms;
    while (!condition()) {
      ensure(!failed && performance.now() < deadline);
      await sleep(50);
    }
    ensure(!failed);
  }
  async function stats() {
    const reports = await connection.getStats();
    const name = value => /^[A-Za-z0-9_-]{1,96}$/.test(value ?? "") ? value : undefined;
    for (const row of reports.values()) {
      if (row.type === "transport") {
        result.dtlsState = name(row.dtlsState);
        result.dtlsCipher = name(row.dtlsCipher);
        result.srtpCipher = name(row.srtpCipher);
      } else if (row.kind === "audio" && row.type === "inbound-rtp") result.received = row.packetsReceived;
      else if (row.kind === "audio" && row.type === "outbound-rtp") result.sent = row.packetsSent;
    }
  }

  try {
    const { target, allowed, identity } = await invoke({ bootstrap: true });
    ensure(allowed.length === 1 && allowed[0].peer !== identity && !target.video);
    result.stage = "synthetic device";
    // Never request a default device. The browser is launched with Chromium's
    // fake capture service; fail closed if it did not expose the named input.
    const devices = await navigator.mediaDevices.enumerateDevices();
    const fake = devices.find(device => device.kind === "audioinput" && device.deviceId &&
      device.deviceId !== "default" && /^Fake .*Audio Input/i.test(device.label));
    ensure(fake);
    capture = await navigator.mediaDevices.getUserMedia({
      audio: { deviceId: { exact: fake.deviceId } }, video: false,
    });
    ensure(capture.getTracks().length === 1 && capture.getAudioTracks()[0]?.label === fake.label);
    // The fake source is never attached. Its grant lets Chromium use normal
    // microphone-authorized gathering without overriding browser ICE policy.
    context = new AudioContext();
    await context.resume();
    const destination = context.createMediaStreamDestination();
    function tone(hz) {
      const oscillator = context.createOscillator(), gain = context.createGain();
      gain.gain.value = 0.22;
      oscillator.frequency.value = hz;
      oscillator.connect(gain).connect(destination);
      oscillator.start();
      sources.push(oscillator);
    }
    Object.defineProperty(navigator.mediaDevices, "getUserMedia", {
      value: async constraints => {
        ensure(!input && constraints.audio && !constraints.video);
        tone(base);
        input = destination.stream.getAudioTracks()[0];
        return destination.stream;
      },
    });
    globalThis.Audio = class extends Audio {
      constructor() { super(); ensure(!output); output = this; }
    };
    globalThis.RTCPeerConnection = class extends RTCPeerConnection {
      constructor(config) { ensure(!connection); super(config); connection = this; }
    };
    room = new VoiceRtcCheck.NativeVoiceRoom({ ...target, attempt: VoiceRtcCheck.voiceAttemptId() }, {
      request: async request => {
        const reply = await invoke({ request });
        if (request.action === "leave") left = true;
        if (request.action === "end") ended = true;
        return reply;
      },
      current: () => !stopping,
      now: () => performance.now(),
      state: state => {
        phase = state.phase;
        if (state.video || phase === "retrying" || phase === "syncing") failed = true;
      },
      allowed: m => m.peer === allowed[0].peer && m.admission === allowed[0].admission,
      ended: () => { if (!stopping) failed = true; },
      rtc: (fail, current, video) => {
        ensure(!video);
        return new VoiceRtcCheck.NativeVoiceRtc(fail, current);
      },
      groupRtc: () => { throw new Error("Unexpected group"); },
    });
    poll = setInterval(() => void room.tick(), 1000);
    void room.tick();
    await wait("connecting", () => phase === "connected", 145_000);
    ensure(output?.srcObject && connection?.connectionState === "connected");
    const sink = context.createGain(), analyser = context.createAnalyser();
    sink.gain.value = 0;
    analyser.fftSize = 4096;
    analyser.smoothingTimeConstant = 0;
    const stream = output.srcObject;
    context.createMediaStreamSource(stream).connect(analyser);
    analyser.connect(sink).connect(context.destination);
    const spectrum = new Float32Array(analyser.frequencyBinCount);
    const hears = hz => spectrum[Math.round(hz * analyser.fftSize / context.sampleRate)] > -38;
    const healthy = () => phase === "connected" && connection.connectionState === "connected" &&
      output.srcObject === stream && !output.paused && input?.readyState === "live" && input.enabled;
    async function listen(label, duration, withAck) {
      let since;
      await wait(label, () => {
        ensure(healthy());
        analyser.getFloatFrequencyData(spectrum);
        if (!hears(remoteBase) || (withAck && !hears(remoteAck))) since = undefined;
        else since ??= performance.now();
        return since !== undefined && performance.now() - since >= duration;
      }, 20_000);
    }
    await stats();
    const sent = result.sent, received = result.received;
    await listen("remote tone", 2000, false);
    // Publish a distinct second tone only after decoding the peer's base
    // tone. A local loopback cannot satisfy either role's frequency checks.
    tone(ack);
    await listen("remote acknowledgement", 1000, true);
    await stats();
    result.stage = "transport";
    ensure(result.sent - sent >= 20 && result.received - received >= 20 && result.dtlsState === "connected");

    // Continue transmitting through the peer's own final measurement.
    clearInterval(poll);
    await wait("draining", () => !pending.size, 5000);
    await sleep(3000);
    stopping = true;
    room.end();
    await wait("teardown", () => ended && left && !pending.size, 10_000);
    ensure(input.readyState === "ended" && !output.srcObject && output.paused && connection.connectionState === "closed");
    result.stage = "complete";
    result.ok = true;
  } catch {
    // Only a fixed stage and sanitized transport counters cross the debugger.
    try { if (connection) await stats(); } catch { /* transport may already be gone */ }
  } finally {
    clearInterval(poll);
    stopping = true;
    room?.end();
    for (const track of capture?.getTracks() ?? []) track.stop();
    for (const source of sources) source.stop();
    await context?.close();
  }
  return result;
}
