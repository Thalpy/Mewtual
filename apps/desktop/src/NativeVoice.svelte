<script lang="ts">
  import { onDestroy, tick } from "svelte";
  import { invoke } from "@tauri-apps/api/core";
  import { NativeVoiceRtc } from "./native-voice-rtc.ts";
  import { NativeVoiceSession, voiceAttemptId, type VoiceReply, type VoiceState } from "./native-voice-session.ts";

  type Peer = { name: string; identity: string; fingerprint: string; admission: string };
  let { server, context, channel, mount, peers, current, busy, talkKey, mic, output }: {
    server: number; context: string; channel: string; mount: number; peers: Peer[];
    current: (server: number, context: string, channel: string, mount: number) => boolean;
    busy: (active: boolean) => void;
    talkKey: string; mic: string; output: string;
  } = $props();

  let dialog: HTMLDialogElement;
  let selected = $state("");
  const key = (peer: Peer) => peer.identity + ":" + peer.admission;
  const peer = $derived(peers.find(p => key(p) === selected));
  let session = $state.raw<NativeVoiceSession>();
  let interval: ReturnType<typeof setInterval> | undefined;
  let phase = $state<VoiceState>("starting");
  let muted = $state(false);
  let held = $state(false);

  // Always combine the explicit mute with push to talk, including the
  // period before RTC exists and while device permission is outstanding.
  export function talk(pressed: boolean) {
    held = !!talkKey && pressed;
    session?.mute(muted || (!!talkKey && !held));
  }
  let video = $state(false);
  let cameraEnabled = $state(false);
  let local = $state<HTMLVideoElement>();
  let remote = $state<HTMLVideoElement>();
  let notice = $state("");
  const status = {
    starting: "Starting voice…",
    waiting: "Waiting for the other device and a connection…",
    connecting: "Connecting audio…",
    connected: "Voice connected",
  };

  const videoStatus = {
    starting: "Starting video…",
    waiting: "Waiting for the other device and a connection…",
    connecting: "Connecting video…",
    connected: "Video connected",
  };

  export function choose(withVideo = false) {
    if (session || dialog.open || !current(server, context, channel, mount) || !peers.length) return;
    video = withVideo;
    notice = "";
    selected = peers.length === 1 ? key(peers[0]) : "";
    dialog.showModal();
  }

  export function end() {
    if (dialog?.open) dialog.close();
    session?.end();
    selected = "";
  }
  onDestroy(end);

  // Snapshot all routing inputs at consent. A profile refresh may change
  // display names but must never retarget an in-flight call.
  function start() {
    if (session || !dialog.open || !peer || !current(server, context, channel, mount)) return;
    const target = {
      server, expectedContext: context, channel, peer: peer.identity,
      admission: peer.admission, attempt: voiceAttemptId(),
      ...(video ? { video: true as const } : {}),
    };
    const ledger = mount;
    const devices = { mic, output, camera: "" };
    const call: NativeVoiceSession = new NativeVoiceSession(target, {
      request: request => invoke<VoiceReply>("native_voice_call", { ...request }),
      rtc: (failed, fresh) => {
        // Never downgrade an agreed video call if its view has been lost.
        if (!target.video) return new NativeVoiceRtc(failed, fresh, undefined, devices);
        if (!local || !remote) throw new Error("Video view unavailable");
        return new NativeVoiceRtc(failed, fresh, { local, remote }, devices);
      },
      now: Date.now,
      current: () => session === call && current(target.server, target.expectedContext, target.channel, ledger)
        && peer?.identity === target.peer && peer.admission === target.admission,
      state: next => { phase = next; },
      ended: message => {
        clearInterval(interval);
        session = undefined;
        busy(false);
        selected = "";
        notice = message;
      },
    });
    dialog.close();
    phase = "starting";
    muted = false;
    cameraEnabled = video;
    session = call;
    busy(true);
    interval = setInterval(() => void call.tick(), 1000);
    talk(false);
    // A start can already have a peer waiting. Bind both video sinks first.
    if (video) void tick().then(() => call.tick());
    else void call.tick();
  }

  $effect(() => {
    if (!current(server, context, channel, mount) || (selected && !peer)) end();
  });
</script>

<svelte:window onpagehide={end} />

<dialog bind:this={dialog} aria-labelledby="native-voice-title" oncancel={end}>
  <h2 id="native-voice-title">Two-person {video ? "video" : "voice"} call</h2>
  <label>Call a device
    <select bind:value={selected}>
      <option value="" disabled>Choose a member</option>
      {#each peers as p (key(p))}
        <option value={key(p)}>{p.name} · {p.fingerprint}</option>
      {/each}
    </select>
  </label>
  {#if peer}
    <p>Device identity <code>{peer.identity}</code></p>
  {/if}
  <p>Both of you must open {video ? "Video" : "Voice"} in this channel and choose each other. Stay in this chat during the call.</p>
  <p>This direct call uses your {video ? "camera and microphone" : "microphone"} and shares network addresses with the other device. Some networks may block the connection.</p>
  {#if video}<p>Pausing video sends black frames. End the call to release the camera.</p>{/if}
  {#if talkKey}<p>Push to talk is on. Hold {talkKey} to speak.</p>{/if}
  <div class="actions">
    <button type="button" class="ghost" onclick={end}>Cancel</button>
    <button type="button" class="primary" disabled={!peer || !!session} onclick={start}>Start {video ? "video" : "voice"}</button>
  </div>
</dialog>

{#if session}
  {#if video}
    <div class="video-pair">
      <figure>
        <video bind:this={remote} muted playsinline aria-label="Remote video"></video>
        <figcaption><bdi>{peer?.name}</bdi></figcaption>
      </figure>
      <figure>
        <video bind:this={local} muted playsinline aria-label="Local preview"></video>
        <figcaption>{cameraEnabled ? "You" : "Video paused"}</figcaption>
      </figure>
    </div>
  {/if}
  <div class="voice">
    <span role="status">{video ? videoStatus[phase] : status[phase]} · <bdi>{peer?.name}</bdi> {peer?.fingerprint}
      {#if talkKey && !muted} · {held ? "Talk key held" : "Hold " + talkKey + " to speak"}{/if}
    </span>
    <button type="button" class="ghost small" onclick={() => {
      muted = !muted;
      talk(held);
    }}>{muted ? "Unmute" : "Mute"}</button>
    {#if video}
      <button type="button" class="ghost small" onclick={() => {
        cameraEnabled = !cameraEnabled;
        session?.camera(cameraEnabled);
      }}>{cameraEnabled ? "Pause video" : "Resume video"}</button>
    {/if}
    <button type="button" class="danger small" onclick={end}>End call</button>
  </div>
{:else if notice}
  <div class="voice">
    <span role="status">{notice}</span>
    <button type="button" class="ghost small" onclick={() => notice = ""}>Dismiss</button>
  </div>
{/if}

<style>
  dialog { width: min(26rem, 85vw); padding: 1.2rem; color: inherit; background: var(--panel); border: 1px solid var(--border); border-radius: 12px; }
  dialog::backdrop { background: #0008; }
  h2 { margin: 0 0 1rem; font-size: 1.15rem; }
  select { display: block; width: 100%; margin-top: .4rem; }
  code { display: block; overflow-wrap: anywhere; user-select: text; }
  .actions, .voice { display: flex; align-items: center; justify-content: flex-end; gap: .5rem; }
  .video-pair { display: grid; grid-template-columns: minmax(0, 2fr) minmax(0, 1fr); gap: .4rem; }
  figure { margin: 0; position: relative; overflow: hidden; border-radius: 8px; background: #000; }
  video { display: block; width: 100%; height: clamp(6rem, 22vh, 16rem); object-fit: contain; }
  figcaption { position: absolute; left: .3rem; bottom: .3rem; max-width: 90%; overflow: hidden; white-space: nowrap; text-overflow: ellipsis; background: #000b; color: white; padding: .15rem .3rem; font-size: .8rem; }
  .voice { flex-wrap: wrap; padding: .5rem 1rem; border-bottom: 1px solid var(--border); font-size: .875rem; }
  .voice span { flex: 1; min-width: 8rem; overflow-wrap: anywhere; }
</style>
