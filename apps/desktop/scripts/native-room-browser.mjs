// Page function for native-voice-rtc-browser.mjs --room [--video].
// Each controller joins once. Only the controller decides when a change
// in room presence requires a different media session.
export async function checkRoom(native, video) {
  const ids = [0, 1, 2], pending = new Map();
  let serial = 0, failed = false, stage = "bootstrap";
  globalThis.resolveVoice = ({ id, reply, error }) => {
    const request = pending.get(id);
    if (!request || !pending.delete(id)) throw new Error("Unmatched room response");
    if (error !== undefined) request.reject(error);
    else request.resolve(reply);
  };
  const invoke = (index, data) => new Promise((resolve, reject) => {
    const id = ++serial;
    pending.set(id, { resolve, reject });
    globalThis.invokeVoice(JSON.stringify({ id, index, ...data }));
  });

  // Standalone checks provide a local roster and signalling substitute.
  // Native checks load each vault's own real row and forward all fields.
  const enrolled = new Set(), signals = new Map();
  const member = i => ({
    peer: ("0" + (i + 1)).repeat(32), admission: ("a" + i).repeat(32),
    nonce: ("b" + i).repeat(32), video,
  });
  function stub(i, { action, peer, sdp, otherPeer }) {
    if (action === "room") {
      enrolled.add(i);
      return { phase: "room", full: false, members: ids.filter(j => j !== i && enrolled.has(j)).map(member) };
    }
    if (action === "leave") enrolled.delete(i);
    if (action === "end" || action === "leave") return { phase: "ended" };
    const j = ids.find(j => member(j).peer === peer);
    const key = [i, j].sort().join("-") + (otherPeer || "");
    if (!signals.has(key)) signals.set(key, {});
    const signal = signals.get(key);
    if (action === "offer" || action === "answer") signal[action] = sdp;
    if (i < j) return signal.answer ? { phase: "accept", sdp: signal.answer }
      : { phase: signal.offer ? "waiting" : "offer" };
    if (!signal.offer) return { phase: "waiting" };
    return signal.answer ? { phase: "active" } : { phase: "answer", sdp: signal.offer };
  }
  const setup = await Promise.all(ids.map(i => native ? invoke(i, { bootstrap: true }) : {
    identity: member(i).peer, allowed: ids.filter(j => i !== j).map(member),
    target: { server: 1, channel: "1", expectedContext: "01".repeat(32) },
  }));

  const context = new AudioContext(), tones = [380, 620, 940];
  const sources = [], speakers = [], timers = [], analysers = new WeakMap();
  const rooms = [], states = [], polls = [0, 0, 0], left = new Set();
  const player = () => {
    const v = document.createElement("video");
    v.muted = v.playsInline = true;
    document.body.appendChild(v);
    return v;
  };
  const screens = ids.map(() => video ? { local: player(), remote: [player(), player()] } : undefined);
  const camera = i => {
    const canvas = document.createElement("canvas");
    canvas.width = 320;
    canvas.height = 180;
    const brush = canvas.getContext("2d");
    let frame = 0;
    const draw = () => {
      brush.fillStyle = ["red", "lime", "blue"][i];
      brush.fillRect(0, 0, 320, 180);
      brush.fillStyle = "white";
      brush.fillRect((frame++ * 8) % 320, 0, 16, 16);
    };
    const [track] = canvas.captureStream(15).getVideoTracks();
    draw();
    timers.push(setInterval(draw, 65));
    return track;
  };
  Object.defineProperty(navigator.mediaDevices, "getUserMedia", {
    value: async constraints => {
      const i = ids.find(i => constraints.audio?.deviceId?.exact === "mic" + i);
      if (i === undefined || !rooms[i] || !!constraints.video !== video ||
          (video && constraints.video.deviceId?.exact !== "camera" + i)) {
        failed = true;
        throw new Error();
      }
      const oscillator = context.createOscillator(), destination = context.createMediaStreamDestination();
      oscillator.frequency.value = tones[i];
      oscillator.connect(destination);
      oscillator.start();
      if (video) destination.stream.addTrack(camera(i));
      sources.push({ i, oscillator, tracks: destination.stream.getTracks() });
      return destination.stream;
    },
  });
  globalThis.Audio = class extends Audio {
    constructor() { super(); speakers.push(this); }
    async setSinkId(id) { this.device = id; }
    get sinkId() { return this.device; }
  };
  function join(i) {
    const devices = { mic: "mic" + i, output: "sink" + i, camera: "camera" + i };
    const target = { ...setup[i].target, attempt: VoiceRtcCheck.voiceAttemptId(), ...(video ? { video: true } : {}) };
    const session = new VoiceRtcCheck.NativeVoiceRoom(target, {
      request: async request => {
        const reply = native ? await invoke(i, { request }) : stub(i, request);
        if (request.action === "room") polls[i]++;
        if (request.action === "leave") left.add(i);
        return reply;
      },
      current: () => rooms[i] === session,
      allowed: m => setup[i].allowed.some(a => a.peer === m.peer && a.admission === m.admission),
      state: snapshot => { states[i] = snapshot; },
      ended: message => { if (message) failed = true; },
      rtc: (fail, fresh, show) => new VoiceRtcCheck.NativeVoiceRtc(fail, fresh,
        show ? { local: screens[i].local, remote: screens[i].remote[0] } : undefined, devices),
      groupRtc: show => VoiceRtcCheck.createGroupRtc(show ? screens[i] : undefined, devices),
      now: () => performance.now(),
    });
    rooms[i] = session;
    void session.tick();
  }
  function leave(i) {
    rooms[i].end();
    rooms[i] = undefined;
  }
  const wait = async (label, test, ms = native ? 65_000 : 12_000) => {
    stage = label;
    const deadline = performance.now() + ms;
    while (!test()) {
      if (failed || performance.now() > deadline) throw new Error();
      await new Promise(resolve => setTimeout(resolve, 60));
    }
  };
  function hears(speaker, source) {
    let analyser = analysers.get(speaker);
    if (!analyser) {
      analyser = context.createAnalyser();
      analyser.fftSize = 4096;
      analyser.smoothingTimeConstant = 0;
      const sink = context.createGain();
      sink.gain.value = 0;
      context.createMediaStreamSource(speaker.srcObject).connect(analyser);
      analyser.connect(sink).connect(context.destination);
      analysers.set(speaker, analyser);
    }
    const bins = new Float32Array(analyser.frequencyBinCount);
    analyser.getFloatFrequencyData(bins);
    return bins[Math.round(tones[source] * analyser.fftSize / context.sampleRate)] > -35;
  }
  const probe = document.createElement("canvas").getContext("2d", { willReadFrequently: true });
  function shows(element, source) {
    if (element.paused || !element.muted || !element.playsInline || element.readyState < 2) return false;
    probe.drawImage(element, element.videoWidth / 2, element.videoHeight / 2, 1, 1, 0, 0, 1, 1);
    const pixel = probe.getImageData(0, 0, 1, 1).data;
    return ids.every(i => i === source ? pixel[i] > 170 : pixel[i] < 70);
  }
  // Inspect delivered media and the current peer identities. A stale connected
  // indicator or continued playback from a departed device cannot pass.
  function connected(active, muted) {
    const live = speakers.filter(s => s.srcObject);
    if (live.length !== active.length * (active.length - 1)) return false;
    return active.every(i => {
      const state = states[i], others = active.filter(j => j !== i);
      if (state?.phase !== "connected" || state.members.length !== others.length || state.video !== video) return false;
      const outputs = live.filter(s => s.sinkId === "sink" + i);
      return outputs.length === others.length && outputs.every(s => !s.paused && !s.muted && s.volume) &&
        ids.every(j => outputs.filter(s => hears(s, j)).length === Number(others.includes(j) && j !== muted)) &&
        others.every(j => {
          const seat = state.members.findIndex(m => m.peer === setup[j].identity);
          return seat >= 0 && (!video || shows(screens[i].remote[seat], j));
        });
    });
  }
  const released = () => sources.every(s => s.tracks.every(t => t.readyState === "ended")) &&
    speakers.every(s => s.paused && !s.srcObject) &&
    (!video || screens.every(s => [s.local, ...s.remote].every(v => v.paused && !v.srcObject)));
  try {
    await context.resume();
    timers.push(setInterval(() => {
      for (const room of rooms) if (room) void room.tick();
    }, native ? 1000 : 120));
    join(0);
    await wait("alone", () => states[0]?.phase === "alone" && polls[0] >= 2);
    if (sources.length || speakers.length) throw new Error();
    join(1);
    await wait("initial pair", () => connected([0, 1]));
    rooms[0].mute(true);
    await wait("first pair muted", () => connected([0, 1], 0));
    join(2);
    await wait("trio retaining mute", () => connected(ids, 0));
    rooms[0].mute(false);
    await wait("six directions", () => connected(ids));
    leave(1);
    await wait("remaining pair", () => left.has(1) && connected([0, 2]));
    leave(2);
    await wait("alone again", () => left.has(2) && states[0]?.phase === "alone" && released());
    leave(0);
    await wait("three leaves", () => left.size === 3 && !pending.size && released());
    if (failed) throw new Error();
    return true;
  } catch {
    // Diagnostics intentionally exclude all descriptions, device IDs and errors.
    return stage;
  } finally {
    for (const timer of timers) clearInterval(timer);
    for (const room of rooms) room?.end();
    for (const source of sources) source.oscillator.stop();
    await context.close();
  }
}
