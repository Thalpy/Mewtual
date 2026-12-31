<script lang="ts">
  import { onDestroy } from "svelte";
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
  let notice = $state("");
  const status = {
    starting: "Starting voice…",
    waiting: "Waiting for the other device and a connection…",
    connecting: "Connecting audio…",
    connected: "Voice connected",
  };

  export function choose() {
    if (session || !current(server, context, channel, mount) || !peers.length) return;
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
    };
    const ledger = mount;
    const devices = { mic, output };
    const call: NativeVoiceSession = new NativeVoiceSession(target, {
      request: request => invoke<VoiceReply>("native_voice_call", { ...request }),
      rtc: (failed, fresh) => new NativeVoiceRtc(failed, fresh, devices),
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
    session = call;
    busy(true);
    talk(false);
    interval = setInterval(() => void call.tick(), 1000);
    void call.tick();
  }

  $effect(() => {
    if (!current(server, context, channel, mount) || (selected && !peer)) end();
  });
</script>

<svelte:window onpagehide={end} />

<dialog bind:this={dialog} aria-labelledby="native-voice-title" oncancel={end}>
  <h2 id="native-voice-title">Two-person voice call</h2>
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
  <p>Both of you must open Voice in this channel and choose each other. Stay in this chat during the call.</p>
  <p>Direct audio uses your microphone and shares network addresses with the other device. Some networks may block the connection.</p>
  {#if talkKey}<p>Push to talk is on. Hold {talkKey} to speak.</p>{/if}
  <div class="actions">
    <button type="button" class="ghost" onclick={end}>Cancel</button>
    <button type="button" class="primary" disabled={!peer || !!session} onclick={start}>Start voice</button>
  </div>
</dialog>

{#if session}
  <div class="voice">
    <span role="status">{status[phase]} · <bdi>{peer?.name}</bdi> {peer?.fingerprint}
      {#if talkKey && !muted} · {held ? "Talk key held" : "Hold " + talkKey + " to speak"}{/if}
    </span>
    <button type="button" class="ghost small" onclick={() => {
      muted = !muted;
      talk(held);
    }}>{muted ? "Unmute" : "Mute"}</button>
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
  .voice { padding: .5rem 1rem; border-bottom: 1px solid var(--border); font-size: .875rem; }
  .voice span { flex: 1; min-width: 0; overflow-wrap: anywhere; }
</style>
