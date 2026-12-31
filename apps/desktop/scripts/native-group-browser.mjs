// Page function for native-voice-rtc-browser.mjs --group [--video].
// Keep this self-contained: the launcher sends the function into Chromium.
// The three controllers use distinct synthetic devices on the same page.
export async function checkGroup(native, video) {
  const ids = [0, 1, 2];
  const others = i => ids.filter(j => i !== j);
  const identity = i => ("0" + (i + 1)).repeat(32);
  const admission = i => ("a" + (i + 1)).repeat(32);
  const frequencies = [380, 620, 940];
  const context = new AudioContext();
  const sources = [], speakers = [], timers = [], states = [], sessions = [];
  const starts = new Set(), ends = new Set(), signals = new Map();
  let stage = "initialization", failed = false, consenting = false;
  const wait = async (label, test, ms = 8000) => {
    stage = label;
    const deadline = performance.now() + ms;
    while (!test()) {
      if (failed || performance.now() > deadline) throw new Error();
      await new Promise(resolve => setTimeout(resolve, 40));
    }
  };
  const player = () => {
    const element = document.createElement("video");
    element.muted = element.playsInline = true;
    document.body.appendChild(element);
    return element;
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
      if (!consenting || i === undefined || sources[i] || !!constraints.video !== video ||
          (video && constraints.video.deviceId?.exact !== "camera" + i)) {
        failed = true;
        throw new Error();
      }
      const oscillator = context.createOscillator(), { stream } = oscillator.connect(context.createMediaStreamDestination());
      oscillator.frequency.value = frequencies[i];
      oscillator.start();
      if (video) stream.addTrack(camera(i));
      sources[i] = { oscillator, tracks: stream.getTracks() };
      return stream;
    },
  });
  // A virtual sink identifies the receiving peer even if captures complete
  // out of order. The source of each stream is determined by its actual tone.
  globalThis.Audio = class extends Audio {
    constructor() { super(); speakers.push(this); }
    async setSinkId(id) { this.device = id; }
    get sinkId() { return this.device; }
  };
  // Only one command may be in flight on the untagged native pipe.
  let serial = Promise.resolve();
  function invoke(request) {
    serial = serial.then(() => new Promise(resolve => {
      globalThis.resolveVoice = resolve;
      globalThis.invokeVoice(JSON.stringify(request));
    }));
    return serial;
  }
  // Standalone runs use the same controllers and six real peer connections,
  // replacing only the native signalling transport.
  function stub(index, peer, action, sdp) {
    if (action === "end") return { phase: "ended" };
    if (starts.size < 6) return { phase: "waiting" };
    const key = [index, peer].sort().join("-");
    if (!signals.has(key)) signals.set(key, {});
    const signal = signals.get(key);
    if (action === "offer" || action === "answer") signal[action] = sdp;
    if (index < peer) return signal.answer ? { phase: "accept", sdp: signal.answer }
      : { phase: signal.offer ? "waiting" : "offer" };
    if (!signal.offer) return { phase: "waiting" };
    return signal.answer ? { phase: "active" } : { phase: "answer", sdp: signal.offer };
  }
  function makePeer(index) {
    const [first, second] = others(index);
    const attempt = identity(index).slice(0, 32);
    return new VoiceRtcCheck.NativeGroupSession({
      server: 1, channel: "1", expectedContext: "01".repeat(32), attempt,
      peer: identity(first), admission: admission(first),
      otherPeer: identity(second), otherAdmission: admission(second),
      ...(video ? { video: true } : {}),
    }, {
      request: async request => {
        const { action, sdp } = request;
        const peer = others(index).find(i => identity(i) === request.peer);
        const otherPeer = 3 - index - peer;
        if (peer === undefined || request.otherPeer !== identity(otherPeer) ||
            request.admission !== admission(peer) || request.otherAdmission !== admission(otherPeer) ||
            request.attempt !== attempt || request.video !== (video ? true : undefined)) throw new Error();
        const key = index + "-" + peer;
        if (action === "start") starts.add(key);
        const result = native
          ? await invoke({ index, peer, otherPeer, attempt, action, sdp, video: request.video })
          : stub(index, peer, action, sdp);
        if (!consenting && result.phase !== "waiting") failed = true;
        if (action === "end" && result.phase === "ended") ends.add(key);
        return result;
      },
      rtc: () => VoiceRtcCheck.createGroupRtc(screens[index], {
        mic: "mic" + index, camera: "camera" + index, output: "sink" + index,
      }),
      now: () => performance.now(), current: () => true,
      state: state => { states[index] = state; },
      ended: message => { if (message) failed = true; },
    });
  }
  const analyse = speaker => {
    if (speaker.paused || speaker.muted || !speaker.volume) throw new Error();
    const analyser = context.createAnalyser(), sink = context.createGain();
    analyser.fftSize = 4096;
    analyser.smoothingTimeConstant = 0;
    sink.gain.value = 0;
    context.createMediaStreamSource(speaker.srcObject).connect(analyser);
    analyser.connect(sink).connect(context.destination);
    const bins = new Float32Array(analyser.frequencyBinCount);
    return i => {
      analyser.getFloatFrequencyData(bins);
      return bins[Math.round(frequencies[i] * analyser.fftSize / context.sampleRate)] > -35;
    };
  };
  try {
    await context.resume();
    sessions.push(...ids.map(makePeer));
    stage = "waiting for third consent";
    for (let round = 0; round < 2; round++) {
      await sessions[0].tick();
      await sessions[1].tick();
      await new Promise(resolve => setTimeout(resolve, native ? 1000 : 100));
    }
    if (failed || starts.size !== 4 || sources.length) throw new Error();
    consenting = true;
    const poll = setInterval(() => {
      for (const session of sessions) void session.tick();
    }, native ? 1000 : 100);
    timers.push(poll);
    await wait("three connected controllers", () => ids.every(i => states[i] === "connected"), native ? 75000 : 12000);
    if (speakers.length !== 6 || !ids.every(i => sources[i])) throw new Error();
    const receivers = ids.map(i => speakers.filter(s => s.sinkId === "sink" + i).map(analyse));
    const audio = muted => ids.every(i => receivers[i].length === 2 && ids.every(j =>
      receivers[i].filter(hears => hears(j)).length === Number(i !== j && j !== muted)));
    await wait("six directed tones", () => audio());
    sessions[1].mute(true);
    await wait("mute across both legs", () => audio(1));
    sessions[1].mute(false);
    await wait("restore both legs", () => audio());
    if (video) {
      const probe = document.createElement("canvas").getContext("2d", { willReadFrequently: true });
      const shows = (element, source) => {
        if (!element.muted || element.paused || !element.playsInline || element.readyState < 2) return false;
        probe.drawImage(element, element.videoWidth / 2, element.videoHeight / 2, 1, 1, 0, 0, 1, 1);
        const pixel = probe.getImageData(0, 0, 1, 1).data;
        return ids.every(i => i === source ? pixel[i] > 170 : pixel[i] < 70);
      };
      const pictures = paused => audio() && ids.every(i =>
        (paused === i || shows(screens[i].local, i)) &&
        others(i).every((j, leg) => shows(screens[i].remote[leg], j === paused ? -1 : j)));
      await wait("six directed video streams", () => pictures());
      sessions[1].camera(false);
      await wait("camera black on both legs", () => pictures(1));
      sessions[1].camera(true);
      await wait("camera restored on both legs", () => pictures());
    }
    clearInterval(poll);
    for (const session of sessions) session.end();
    await wait("six native hangups", () => ends.size === 6);
    stage = "device and player teardown";
    const players = [...speakers, ...(video ? screens.flatMap(s => [s.local, ...s.remote]) : [])];
    if (failed || players.some(p => !p.paused || p.srcObject) ||
        sources.some(source => source.tracks.some(track => track.readyState !== "ended"))) throw new Error();
    return true;
  } catch {
    // Never return raw exceptions, descriptions or device values over CDP.
    return stage;
  } finally {
    for (const timer of timers) clearInterval(timer);
    for (const session of sessions) session.end();
    for (const source of sources) source?.oscillator.stop();
    await context.close();
  }
}
