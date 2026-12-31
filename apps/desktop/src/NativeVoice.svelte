<script lang="ts">
  import { onDestroy, tick } from "svelte";
  import { invoke } from "@tauri-apps/api/core";
  import { NativeVoiceRoom, type RoomMember, type RoomPresence, type RoomSnapshot } from "./native-voice-room.ts";
  import { NativeGroupSession } from "./native-group-session.ts";
  import { createGroupRtc } from "./native-group-rtc.ts";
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
  let second = $state("");
  const other = $derived(peers.find(p => key(p) === second));
  const validPair = $derived(!second || (!!other && peer?.identity !== other.identity && peer?.admission !== other.admission));
  type Call = NativeVoiceSession | NativeGroupSession | NativeVoiceRoom;
  let session = $state.raw<Call>();
  let room = $state(false);
  let snapshot = $state.raw<RoomSnapshot>({ phase: "joining", members: [], video: false });
  const rosterPeer = (m: RoomMember) => peers.find(p => p.identity === m.peer && p.admission === m.admission);
  const participants = $derived(room ? snapshot.members.map(rosterPeer) : [peer, other]);
  const roomLabel = $derived({
    joining: "Joining voice room…",
    alone: "In voice · Waiting for others to join or connect…",
    syncing: "Checking room membership…",
    connecting: snapshot.video ? "Connecting video…" : "Connecting voice…",
    connected: snapshot.video ? "Video connected" : "Voice connected",
    retrying: "In voice · Retrying media connection…",
  }[snapshot.phase]);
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
  let remoteTwo = $state<HTMLVideoElement>();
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

  export function join() {
    if (session || dialog.open || !current(server, context, channel, mount)) return;
    room = true;
    video = false;
    selected = second = notice = "";
    dialog.showModal();
  }

  export function choose(withVideo = false) {
    if (session || dialog.open || !current(server, context, channel, mount) || !peers.length) return;
    second = "";
    room = false;
    video = withVideo;
    notice = "";
    selected = peers.length === 1 ? key(peers[0]) : "";
    dialog.showModal();
  }

  export function end() {
    if (dialog?.open) dialog.close();
    session?.end();
    selected = second = "";
  }
  onDestroy(end);

  function start() {
    if (session || !dialog.open || !current(server, context, channel, mount)) return;
    const target = {
      server, expectedContext: context, channel, attempt: voiceAttemptId(),
      ...(video ? { video: true as const } : {}),
    };
    const ledger = mount;
    const devices = { mic, output, camera: "" };
    const fresh = () => session === call && current(target.server, target.expectedContext, target.channel, ledger);
    const ended = (message: string) => {
      clearInterval(interval);
      session = undefined;
      busy(false);
      selected = second = "";
      snapshot = { phase: "joining", members: [], video: false };
      notice = message;
    };
    const rtc = (failed: () => void, valid: () => boolean, camera: boolean) => {
      if (!camera) return new NativeVoiceRtc(failed, valid, undefined, devices);
      if (!local || !remote) throw new Error("Video view unavailable");
      return new NativeVoiceRtc(failed, valid, { local, remote }, devices);
    };
    const groupRtc = (camera: boolean) => {
      if (!camera) return createGroupRtc(undefined, devices);
      if (!local || !remote || !remoteTwo) throw new Error("Group video view unavailable");
      return createGroupRtc({ local, remote: [remote, remoteTwo] }, devices);
    };

    let call: Call;
    if (room) {
      // The room retains consent across participant changes. Each media
      // attempt still has to match the current authenticated native roster.
      call = new NativeVoiceRoom(target, {
        now: Date.now, current: fresh, ended, rtc, groupRtc,
        request: request => invoke<RoomPresence | VoiceReply>("native_voice_call", { ...request }),
        allowed: member => !!rosterPeer(member),
        state: next => { snapshot = next; },
      });
    } else {
      if (!peer || !validPair || (second && !other)) return;
      // Direct calls retain their exact set of devices until hangup.
      const pair = { ...target, peer: peer.identity, admission: peer.admission };
      const third = other && { otherPeer: other.identity, otherAdmission: other.admission };
      const hooks = {
        now: Date.now, ended,
        current: () => fresh() && peer?.identity === pair.peer && peer.admission === pair.admission
          && other?.identity === third?.otherPeer && other?.admission === third?.otherAdmission,
        state: (next: VoiceState) => { phase = next; },
      };
      call = third
        ? new NativeGroupSession({ ...pair, ...third }, {
          ...hooks,
          request: request => invoke<VoiceReply>("native_voice_call", { ...request }),
          rtc: () => groupRtc(!!target.video),
        })
        : new NativeVoiceSession(pair, {
          ...hooks,
          request: request => invoke<VoiceReply>("native_voice_call", { ...request }),
          rtc: (failed, valid) => rtc(failed, valid, !!target.video),
        });
    }
    dialog.close();
    phase = "starting";
    muted = false;
    cameraEnabled = video;
    session = call;
    busy(true);
    interval = setInterval(() => void call.tick(), 1000);
    talk(false);
    // Bind all opted-in video sinks before the first poll. Keep them mounted
    // as participants change so a new attempt always gets its own live sinks.
    if (video) void tick().then(() => call.tick());
    else void call.tick();
  }

  $effect(() => {
    if (!current(server, context, channel, mount) || (selected && !peer) || (second && !other)) end();
    else if (session instanceof NativeVoiceRoom && snapshot.members.some(m => !rosterPeer(m))) session.refreshRoster();
  });
</script>

<svelte:window onpagehide={end} />

<dialog bind:this={dialog} aria-labelledby="native-voice-title" oncancel={end}>
  {#if room}
    <h2 id="native-voice-title">Join this channel’s voice room</h2>
    <p>Any member of this channel can join, up to three devices. Leaving this chat takes you out of the room.</p>
    <p>When others join, your microphone connects automatically and everyone in the room shares network addresses.</p>
    <label class="camera-choice"><input type="checkbox" bind:checked={video} /> Allow video with my default camera</label>
    {#if video}
      <p>Video starts when everyone opts in. Pausing sends black frames. Leave to release the camera.</p>
    {/if}
    {#if talkKey}<p>Push to talk is on. Hold {talkKey} to speak.</p>{/if}
    <div class="actions">
      {#if peers.length}
        <button type="button" class="ghost small direct" onclick={() => { dialog.close(); choose(video); }}>Choose devices instead</button>
      {/if}
      <button type="button" class="ghost" onclick={end}>Cancel</button>
      <button type="button" class="primary" disabled={!!session} onclick={start}>Join room</button>
    </div>
  {:else}
    <h2 id="native-voice-title">{second ? "Three-person" : "Two-person"} {video ? "video" : "voice"} call</h2>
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
    {#if peers.length > 1}
      <label>Third participant (optional)
        <select bind:value={second}>
          <option value="">Just the two of us</option>
          {#each peers as p (key(p))}
            <option value={key(p)} disabled={p.identity === peer?.identity || p.admission === peer?.admission}>{p.name} · {p.fingerprint}</option>
          {/each}
        </select>
      </label>
      {#if other}
        <p>Third device identity <code>{other.identity}</code></p>
        {#if !validPair}<p role="alert">Choose two different devices.</p>{/if}
      {/if}
    {/if}
    <p>{second ? "All three of you" : "Both of you"} must open Join voice, {video ? "enable video, " : ""}select Choose devices instead and choose {second ? "the other two devices" : "each other"}.</p>
    <p>This direct call uses your {video ? "microphone and the default camera" : "microphone"} and shares network addresses with {second ? "both other devices" : "the other device"}. Some networks may block the connection.</p>
    {#if video}<p>Pausing video sends black frames. End the call to release the camera.</p>{/if}
    {#if talkKey}<p>Push to talk is on. Hold {talkKey} to speak.</p>{/if}
    <div class="actions">
      <button type="button" class="ghost" onclick={end}>Cancel</button>
      <button type="button" class="primary" disabled={!peer || !validPair || !!session} onclick={start}>Start {second ? "group " : ""}{video ? "video" : "voice"}</button>
    </div>
  {/if}
</dialog>

{#if session}
  {#if video}
    <div class="video-pair" class:group={!!participants[1]} class:concealed={room && !snapshot.video}>
      <figure>
        <video bind:this={remote} muted playsinline aria-label="Remote video"></video>
        <figcaption title={participants[0]?.identity}>#1 <bdi>{participants[0]?.name}</bdi></figcaption>
      </figure>
      {#if room || other}
        <figure class:concealed={!participants[1]}>
          <video bind:this={remoteTwo} muted playsinline aria-label="Third participant video"></video>
          <figcaption title={participants[1]?.identity}>#2 <bdi>{participants[1]?.name}</bdi></figcaption>
        </figure>
      {/if}
      <figure>
        <video bind:this={local} muted playsinline aria-label="Local preview"></video>
        <figcaption>{cameraEnabled ? "You" : "Video paused"}</figcaption>
      </figure>
    </div>
  {/if}
  <div class="voice" class:group={room || !!other}>
    <span role="status">
      {room ? roomLabel : other && phase === "waiting" ? "Waiting for both devices and connections…" : video ? videoStatus[phase] : status[phase]}
      <!-- Seat order, never a profile name, identifies a remote player. -->
      {#each participants as participant, index}
        {#if participant}
          · <bdi title={participant.identity}>{video && (!room || snapshot.video) ? "#" + (index + 1) + " " : ""}<bdi>{participant.name}</bdi> {participant.fingerprint}</bdi>
        {/if}
      {/each}
      {#if room && snapshot.setupHint}
        · Check your connection, device permissions and audio devices in Voice &amp; Calls.
      {/if}
      {#if room && video && !snapshot.video && snapshot.members.length} · Video needs everyone’s consent{/if}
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
    <button type="button" class="danger small" onclick={end}>{room ? "Leave voice" : "End call"}</button>
  </div>
{:else if notice}
  <div class="voice">
    <span role="status">{notice}</span>
    <button type="button" class="ghost small" onclick={() => notice = ""}>Dismiss</button>
  </div>
{/if}

<style>
  dialog { width: min(30rem, 85vw); max-height: 94vh; overflow-y: auto; padding: 1.2rem; color: inherit; background: var(--panel); border: 1px solid var(--border); border-radius: 12px; }
  dialog::backdrop { background: #0008; }
  h2 { margin: 0 0 1rem; font-size: 1.15rem; }
  label { display: block; margin-top: .5rem; }
  select { display: block; width: 100%; margin-top: .4rem; }
  dialog p { margin: .65rem 0; }
  code { display: block; overflow-wrap: anywhere; user-select: text; }
  .direct { margin-right: auto; }
  .camera-choice { display: flex; align-items: center; gap: .5rem; margin: 1rem 0; }
  .camera-choice input { width: auto; flex: none; margin: 0; accent-color: var(--accent); }
  .video-pair.concealed, figure.concealed { display: none; }
  .actions, .voice { display: flex; align-items: center; justify-content: flex-end; gap: .5rem; flex-wrap: wrap; }
  .video-pair { display: grid; grid-template-columns: minmax(0, 2fr) minmax(0, 1fr); gap: .4rem; }
  .video-pair.group { grid-template-columns: repeat(3, minmax(0, 1fr)); }
  figure { margin: 0; position: relative; overflow: hidden; border-radius: 8px; background: #000; }
  video { display: block; width: 100%; height: clamp(6rem, 22vh, 16rem); object-fit: contain; }
  figcaption { position: absolute; left: .3rem; bottom: .3rem; max-width: 90%; overflow: hidden; white-space: nowrap; text-overflow: ellipsis; background: #000b; color: white; padding: .15rem .3rem; font-size: .8rem; }
  .voice { flex-wrap: wrap; padding: .5rem 1rem; border-bottom: 1px solid var(--border); font-size: .875rem; }
  .voice.group span { flex-basis: 100%; }
  .voice span { flex: 1; min-width: 8rem; overflow-wrap: anywhere; }
</style>
