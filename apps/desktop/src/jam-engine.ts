import { JamVoiceAllocator, type JamAllocation, type JamVoiceEndReason } from "./jam-allocator.ts";
import { JamSourceChannelRegistry, type JamSourceChannel } from "./jam-channel.ts";
import {
  JAM_DRUM_SEED_DOMAIN,
  JAM_DRUM_DIGESTS_GLOBAL,
  JAM_DRUM_DIGESTS_PER_LANE,
  JAM_DRUM_PENDING_GLOBAL,
  JAM_DRUM_PENDING_PER_SOURCE,
  JAM_DRUM_NOISE_PERIOD_SAMPLES,
  JAM_DRUM_TAIL_MAX_MS,
  JAM_EFFECT_SEND_MAX_GAIN,
  JAM_FILTER_ENV_MAX_OCTAVES,
  JAM_FILTER_NYQUIST_RATIO,
  JAM_FILTER_Q_MAX,
  JAM_FILTER_Q_MIN,
  JAM_DOCUMENT_HELD_MAX,
  JAM_HELD_PER_PEER,
  JAM_VOICES_GLOBAL,
  JAM_KIT,
  JAM_LEGACY_SESSION_NONCE,
  JAM_LFO_CUTOFF_MAX_OCTAVES,
  JAM_LIMITER_ATTACK_SECONDS,
  JAM_LIMITER_KNEE_DB,
  JAM_LIMITER_RATIO,
  JAM_LIMITER_RELEASE_SECONDS,
  JAM_LIMITER_THRESHOLD_DB,
  JAM_MASTER_GAIN,
  JAM_PATCH_CACHE_PER_PEER,
  JAM_PATCH_ID_HEX_CHARS,
  JAM_RELEASE_CAP_MS,
  JAM_REMOTE_HOLD_MAX_MS,
  JAM_SEQUENCE_MAX,
  JAM_SESSION_NONCE_HEX_CHARS,
  TAKE_MAX_PATCHES,
  TAKE_ID_MAX_BYTES,
  TAKE_MAX_PARTICIPANTS,
  JAM_VOICE_DECLICK_SECONDS,
  JAM_VOICE_PEAK_GAIN,
  PATCH_FILTER_MODES,
  PATCH_LFO_DESTS,
  PATCH_LFO_PITCH_DEPTH_CENTS,
  PATCH_OSC_WAVES,
  type JamPatch,
  type LegacyWave,
} from "./jam-contract.ts";
import { jamPatchId, legacyJamPatch, validateJamPatch } from "./jam-patch.ts";
import { planJamArchivalPlayback, type JamArchivalAnimation, type JamArchivalPlan } from "./jam-archival-plan.ts";

export type JamSequenceResult = "first" | "next" | "gap" | "duplicate" | "no-session";
export type JamPatchInstallResult = "installed" | "cached" | "invalid-session" | "invalid-patch" |
  "hash-mismatch" | "stale-channel" | "disposed";

const PLAYBACK_PATCH_SET = Symbol("mewtual-jam-playback-patches");
/** Opaque, engine-validated archival patch table; callers cannot supply an unchecked recipe. */
export type JamPlaybackPatchSet = Readonly<{ [PLAYBACK_PATCH_SET]: true }>;
const ARCHIVAL_PLAYBACK = Symbol("mewtual-jam-archival-playback");
/** A bounded, owned event log; only its minting engine can dispatch it with authored long holds. */
export type JamArchivalPlayback = Readonly<{ [ARCHIVAL_PLAYBACK]: true }>;
type ArchivalPlaybackData = {
  capability: JamArchivalPlayback;
  plan: JamArchivalPlan;
  patches: JamPlaybackPatchSet;
  channels: Map<number, JamSourceChannel>;
  played: Set<number>;
  generation: number;
  sfxChannels: number;
  /** SFX belongs to the exporting take's first performer, not a second polyphony allowance. */
  sfxOwner: string;
  /** Receiver-owned gain for current and future lazy lanes; never a recipe/network field. */
  level: number;
  /** The performer's held-note cap for this playback: JAM_DOCUMENT_HELD_MAX for the Studio's own
   * document (prepareArchivalPlayback `document`), otherwise the per-performer default. */
  heldCap?: number;
};
type PlaybackPatchData = Readonly<{
  patches: readonly JamPatch[];
  ids: readonly string[];
  seedCallId?: string;
  seedSources?: readonly string[];
  /** Engine-minted fairness/choke domains; never derived from recorder-attested identity text. */
  owners?: readonly string[];
}>;

type ChannelProvenance = Readonly<{
  /** Engine-owned performer domain used for fairness and source-scoped musical behavior. */
  owner: string;
  /** Stable performer identity used only as deterministic drum seed material. */
  seedSource: string;
  /** Archival call scope. Live events continue to use their current trusted call scope. */
  seedCallId?: string;
  /** Prevents a lane bound for one validated take from being reused with another patch table. */
  playbackPatches?: JamPlaybackPatchSet;
}>;

export type JamPlaybackSeedProvenance = Readonly<{
  /** Stable call-channel id shared by the participants; never a device-local server handle. */
  callId: string;
  /** Validated take part identities indexed by the lane's `src`. */
  sources: readonly string[];
}>;

export type JamNoteInput = Readonly<{
  channel: JamSourceChannel;
  sequence: number;
  note: number;
  wave: LegacyWave;
  patchId?: string;
  remote?: boolean;
  /** Receiver-only admission result; false advances sequencing without constructing audio. */
  render?: boolean;
  /**
   * How long this note has already been held, for a voice that a take seek is bringing back.
   *
   * Take playback joined mid-track has to open voices for notes whose attack happened before the
   * offset. Zero, and the default, is an ordinary note starting now. Anything else back-dates the
   * envelope's origin so the voice arrives at the level it has already reached instead of
   * re-attacking. Live playing never sets it.
   */
  ageMs?: number;
  /**
   * The authored level of this one note as a 0..1 multiplier on the recipe's own oscillator
   * levels. A score note's `vol` (percent) arrives as `vol / 100` through the archival plan;
   * absent, and for live playing always, the voice plays the recipe as designed.
   */
  level?: number;
}>;

export type JamNoteOffInput = Readonly<{
  channel: JamSourceChannel;
  sequence: number;
  note: number;
}>;

export type JamDrumInput = Readonly<{
  callId: string;
  channel: JamSourceChannel;
  sessionNonce: string;
  sequence: number;
  pad: number;
  remote?: boolean;
  /** Receiver-only admission result; false advances sequencing without hashing or audio. */
  render?: boolean;
}>;

export type JamDrumSeedInput = Readonly<{
  /** Stable call-channel id shared across devices; reproducibility only, never authority. */
  callId: string;
  source: string;
  sessionNonce: string;
  sequence: number;
  pad: number;
}>;

export type JamPlayResult = Readonly<{
  ok: boolean;
  reason?: "invalid" | "channel" | "sequence" | "muted" | "duplicate" | "source-held" | "room-held" | "audio";
  sequence?: JamSequenceResult;
  usedPatch?: string;
  stolen?: readonly string[];
}>;

type PendingDrumJob = Readonly<{
  owner: string;
  channel: JamSourceChannel;
  roomGeneration: number;
  sourceGeneration: number;
  sequence: JamSequenceResult;
  run: () => Promise<JamPlayResult>;
  resolve: (result: JamPlayResult) => void;
}>;

/** True when an authenticated event advanced its source lane, even if local audio policy hid it. */
export function jamSequenceAccepted(result: JamPlayResult): boolean {
  return result.sequence === "first" || result.sequence === "next" || result.sequence === "gap";
}

type SourceState = {
  sessionNonce: string | null;
  lastSequence: number | null;
  patches: Map<string, JamPatch>;
  muted: boolean;
  /** Monotonic hard-gate epoch; pre-mute async work may never emerge after unmute. */
  renderGeneration: number;
  /** Receiver-owned linear gain applied equally to dry and every room send. */
  level: number;
};

type SourceBus = {
  dry: GainNode;
  chorus: GainNode;
  delay: GainNode;
  reverb: GainNode;
};

type VoiceRuntime = {
  id: string;
  /** Lifecycle/render lane; distinct reconnect lanes remain independently removable. */
  source: string;
  /** Engine-owned performer domain shared across that performer's archival reconnect lanes. */
  owner: string;
  remote: boolean;
  customPatch: boolean;
  kind: "note" | "drum";
  note: number;
  pad: number | null;
  output: GainNode;
  nodes: AudioNode[];
  sources: AudioScheduledSourceNode[];
  params: AudioParam[];
  released: boolean;
  finished: boolean;
  release: (seconds?: number) => void;
  teardown: (reason: JamVoiceEndReason) => void;
};

type RoomGraph = {
  dry: GainNode;
  chorus: GainNode;
  delay: GainNode;
  reverb: GainNode;
  master: GainNode;
  limiter: DynamicsCompressorNode;
  nodes: AudioNode[];
  sources: AudioScheduledSourceNode[];
};

const utf8 = new TextEncoder();

function boundedTakeIdentity(value: unknown): value is string {
  return typeof value === "string" && value.length > 0 && utf8.encode(value).byteLength <= TAKE_ID_MAX_BYTES;
}

function liveVoiceOwner(source: string): string {
  // Domain separation prevents an untrusted take identity from colliding with a live performer.
  return `live\u0000${source}`;
}

/** MIDI note to cycles/second; transposition happens before this conversion. */
function noteHz(note: number): number {
  return 440 * Math.pow(2, (note - 69) / 12);
}

function validSequence(value: number): boolean {
  return Number.isInteger(value) && value >= 0 && value <= JAM_SEQUENCE_MAX;
}

function validNonce(value: string): boolean {
  return new RegExp(`^[0-9a-f]{${JAM_SESSION_NONCE_HEX_CHARS}}$`).test(value);
}

function validWireNonce(value: string): boolean {
  return value !== JAM_LEGACY_SESSION_NONCE && validNonce(value);
}

function setGain(node: GainNode, value: number, at: number): void {
  try {
    node.gain.cancelScheduledValues(at);
    node.gain.setValueAtTime(value, at);
  } catch {
    node.gain.value = value;
  }
}

function holdAndCancel(param: AudioParam, at: number): void {
  try {
    if (typeof param.cancelAndHoldAtTime === "function") param.cancelAndHoldAtTime(at);
    else {
      const value = param.value;
      param.cancelScheduledValues(at);
      param.setValueAtTime(value, at);
    }
  } catch {
    // A node that already ended is about to be disconnected; no later automation can escape it.
  }
}

function stopSource(source: AudioScheduledSourceNode, at: number): void {
  try { source.stop(at); } catch { /* already stopped */ }
}

/**
 * How long a voice actually takes to reach silence, for a patch asking for `releaseMs`.
 *
 * One calculation, used by the ordinary note-off, by the audio-clock watchdog that ends a voice
 * whose note-off never arrived, and by the take transport deciding how long to hold a finished
 * take's graph open. They used to disagree: only the note-off applied the de-click floor, so a
 * zero-release patch faded over 8 ms when released by hand and was cut off as a step by the
 * watchdog, and the transport tore the graph down before the fade it had just asked for could
 * finish. A floor that only some of the paths honour is not a floor.
 */
export function effectiveReleaseSeconds(releaseMs: number): number {
  return Math.max(JAM_VOICE_DECLICK_SECONDS, Math.min(releaseMs, JAM_RELEASE_CAP_MS) / 1_000);
}

function disconnect(node: AudioNode): void {
  try { node.disconnect(); } catch { /* already disconnected */ }
}

function makeGain(ctx: AudioContext, value: number): GainNode {
  const gain = ctx.createGain();
  gain.gain.value = value;
  return gain;
}

function trackedGain(ctx: AudioContext, nodes: AudioNode[], value: number): GainNode {
  const gain = makeGain(ctx, value);
  nodes.push(gain);
  return gain;
}

/**
 * Receiver-owned Web Audio engine for the in-call instrument channel.
 *
 * App.svelte supplies authenticated source identities and already-bounded wire events. This class
 * owns every node after that seam: patch cache, voices, peer gates, room effects, master limiter,
 * watchdog releases and deterministic drum synthesis. No remote value can connect a new edge.
 */
export class JamEngine {
  readonly context: AudioContext;
  readonly sourceChannels: JamSourceChannelRegistry;
  private readonly allocator = new JamVoiceAllocator();
  private room: RoomGraph | null;
  private readonly destination: AudioNode;
  private readonly states = new Map<string, SourceState>();
  // Receipt ordering is scoped to one exact data-channel capability. A stalled digest from a
  // disconnected generation must not head-of-line block the replacement channel for that peer.
  private readonly patchInstallQueues = new WeakMap<JamSourceChannel, Promise<void>>();
  private readonly buses = new Map<string, SourceBus>();
  private readonly voices = new Map<string, VoiceRuntime>();
  private readonly playbackPatchSets = new WeakMap<JamPlaybackPatchSet, PlaybackPatchData>();
  /** One active archival transport per engine; preparing replacements cannot accumulate owners. */
  private archival: ArchivalPlaybackData | null = null;
  private archivalGeneration = 0;
  // Provenance is capability-bound and engine-owned. Neither a wire event nor a parsed take can
  // claim a different owner after the trusted App seam has opened its exact channel generation.
  private readonly channelProvenance = new WeakMap<JamSourceChannel, ChannelProvenance>();
  private drumDigests = 0;
  private drumPending = 0;
  private readonly drumActiveJobs = new Set<PendingDrumJob>();
  private readonly drumPendingBySource = new Map<string, number>();
  private readonly drumQueue: PendingDrumJob[] = [];
  private playbackOwnerGeneration = 0;
  private legacyOnly = false;
  private deafened = false;
  /** Monotonic Deafen epoch closes the Boolean on→off ABA hole for unresolved drum work. */
  private roomPolicyGeneration = 0;
  private disposed = false;

  constructor(
    context: AudioContext,
    nowMs: () => number = () => performance.now(),
    destination: AudioNode = context.destination,
    sourceChannels = new JamSourceChannelRegistry(),
    seedDrum: (input: JamDrumSeedInput) => Promise<number> = drumSeed,
    hashPatch: (patch: JamPatch) => Promise<string> = jamPatchId,
  ) {
    this.context = context;
    this.nowMs = nowMs;
    this.sourceChannels = sourceChannels;
    this.seedDrum = seedDrum;
    this.hashPatch = hashPatch;
    this.destination = destination;
    this.room = createRoomGraph(context, destination);
  }

  private readonly nowMs: () => number;
  private readonly seedDrum: (input: JamDrumSeedInput) => Promise<number>;
  private readonly hashPatch: (patch: JamPatch) => Promise<string>;

  /**
   * Mint the capability an exact authenticated data-channel callback must close over.
   *
   * `source` is the authority key: the peer's full authenticated identity in a call (Gate 5,
   * design-creative-suite.md 2.18), so it keys the capability registry, sequencing, voice
   * ownership and fairness. `seedLabel`, when given, is the jam:v2 performer label used ONLY as
   * drum seed material: INTERFACES.md 12 fixes that material as the sender's fingerprint, so a
   * room mixing builds still renders byte-identical noise for the same hit.
   */
  openSource(source: string, seedLabel?: string): JamSourceChannel {
    if (this.disposed) throw new Error("jam engine is disposed");
    if (seedLabel !== undefined && !boundedTakeIdentity(seedLabel)) throw new TypeError("invalid jam seed label");
    if (this.sourceChannels.current(source)) {
      this.releaseSource(source);
      const state = this.states.get(source);
      if (state) state.lastSequence = null;
    }
    const channel = this.sourceChannels.open(source);
    if (seedLabel !== undefined && seedLabel !== source) {
      this.channelProvenance.set(channel, { owner: liveVoiceOwner(source), seedSource: seedLabel });
    }
    return channel;
  }

  /**
   * Open the reserved local lane while retaining the authenticated self label for seeds. Callers
   * pass the same performer label (the fingerprint) peers derive for this device, so local echo
   * and every receiver seed the same noise.
   */
  openLocalSource(authenticatedSelf: string): JamSourceChannel {
    if (!boundedTakeIdentity(authenticatedSelf)) throw new TypeError("invalid local jam identity");
    const channel = this.openSource("me");
    this.channelProvenance.set(channel, {
      owner: liveVoiceOwner(authenticatedSelf),
      seedSource: authenticatedSelf,
    });
    return channel;
  }

  /**
   * Open one independently sequenced archival lane under its original performer's ownership.
   *
   * `source` is only a synthetic lifecycle key. Fairness, hat choke and deterministic seed
   * material come from the engine-validated take table and cannot be supplied on each event.
   */
  openPlaybackSource(
    source: string,
    patches: JamPlaybackPatchSet,
    part: number,
  ): JamSourceChannel | null {
    const table = this.playbackPatchSets.get(patches);
    if (
      this.disposed || !table?.seedCallId || !table.seedSources || !table.owners ||
      !Number.isInteger(part) || part < 0 || part >= table.seedSources.length
    ) return null;
    const channel = this.openSource(source);
    const seedSource = table.seedSources[part];
    this.channelProvenance.set(channel, {
      owner: table.owners[part],
      seedSource,
      seedCallId: table.seedCallId,
      playbackPatches: patches,
    });
    return channel;
  }

  /** A new sender nonce starts a new replay/sequence and patch-cache domain. */
  beginSourceSession(channel: JamSourceChannel, sessionNonce: string): boolean {
    if (!validWireNonce(sessionNonce)) return false;
    return this.activateSourceSession(channel, sessionNonce);
  }

  /** Explicit receive-only compatibility domain for an exact pre-v2 note channel. */
  beginLegacySourceSession(channel: JamSourceChannel): boolean {
    return this.activateSourceSession(channel, JAM_LEGACY_SESSION_NONCE);
  }

  private activateSourceSession(channel: JamSourceChannel, sessionNonce: string): boolean {
    if (this.disposed || !this.sourceChannels.isCurrent(channel) || !validNonce(sessionNonce)) return false;
    const source = channel.source;
    const state = this.state(source);
    if (state.sessionNonce === sessionNonce) return true;
    this.resetSource(source, true);
    state.sessionNonce = sessionNonce;
    return true;
  }

  installPatch(channel: JamSourceChannel, sessionNonce: string, id: string, candidate: unknown): Promise<JamPatchInstallResult> {
    if (this.disposed) return Promise.resolve("disposed");
    if (!this.sourceChannels.isCurrent(channel)) return Promise.resolve("stale-channel");
    const source = channel.source;
    // Hash announcements serially in ordered-channel receipt order. This avoids both completion
    // rollback and the opposite bug where a later rejected announce cancels an earlier valid one.
    const previous = this.patchInstallQueues.get(channel) ?? Promise.resolve();
    const operation = previous.then(() => this.installPatchNow(channel, sessionNonce, id, candidate));
    const tail = operation.then(() => undefined, () => undefined);
    this.patchInstallQueues.set(channel, tail);
    void tail.then(() => {
      if (this.patchInstallQueues.get(channel) === tail) this.patchInstallQueues.delete(channel);
    });
    return operation;
  }

  private async installPatchNow(
    channel: JamSourceChannel,
    sessionNonce: string,
    id: string,
    candidate: unknown,
  ): Promise<JamPatchInstallResult> {
    if (this.disposed) return "disposed";
    if (!this.sourceChannels.isCurrent(channel)) return "stale-channel";
    const source = channel.source;
    if (!validWireNonce(sessionNonce)) return "invalid-session";
    if (!new RegExp(`^[0-9a-f]{${JAM_PATCH_ID_HEX_CHARS}}$`).test(id)) return "hash-mismatch";
    const checked = validateJamPatch(candidate);
    if (!checked.ok) return "invalid-patch";
    let actualId: string;
    try { actualId = await this.hashPatch(checked.patch); } catch { return "invalid-patch"; }

    if (this.disposed) return "disposed";
    if (!this.sourceChannels.isCurrent(channel)) return "stale-channel";
    if (actualId !== id) {
      // A rejected announce has no causal effect: it cannot establish a sequence session, publish
      // a recorder descriptor, or reset an already established sender.
      return "hash-mismatch";
    }
    if (!this.beginSourceSession(channel, sessionNonce)) return "invalid-session";

    return this.cachePatch(source, id, checked.patch);
  }

  /**
   * Reinstall one exact frame previously hash-verified for this authenticated peer/call epoch.
   *
   * Only `JamFrameDecoder.verifiedReannounce` may select this trusted seam. The descriptor is
   * still structurally reconstructed, but the expensive hash need not be repeated after a normal
   * reconnect whose source state was removed. New/different frames always use `installPatch`.
   */
  installVerifiedReannounce(
    channel: JamSourceChannel,
    sessionNonce: string,
    id: string,
    candidate: unknown,
  ): JamPatchInstallResult {
    if (this.disposed) return "disposed";
    if (!this.sourceChannels.isCurrent(channel)) return "stale-channel";
    if (!validWireNonce(sessionNonce)) return "invalid-session";
    if (!new RegExp(`^[0-9a-f]{${JAM_PATCH_ID_HEX_CHARS}}$`).test(id)) return "hash-mismatch";
    const checked = validateJamPatch(candidate);
    if (!checked.ok) return "invalid-patch";
    if (!this.beginSourceSession(channel, sessionNonce)) return "invalid-session";
    return this.cachePatch(channel.source, id, checked.patch);
  }

  private cachePatch(source: string, id: string, patch: JamPatch): "installed" | "cached" {
    const cache = this.state(source).patches;
    if (cache.has(id)) {
      // Map insertion order is the LRU order; touching a valid immutable entry moves it newest.
      const existing = cache.get(id)!;
      cache.delete(id);
      cache.set(id, existing);
      return "cached";
    }
    cache.set(id, patch);
    while (cache.size > JAM_PATCH_CACHE_PER_PEER) cache.delete(cache.keys().next().value!);
    return "installed";
  }

  /**
   * Validate and hash an archival take's patch table once, independent of its lane count.
   *
   * Live peers intentionally retain only a four-entry LRU. A take is already globally bounded to
   * 64 descriptors and needs random access by event index, so forcing it through that LRU both
   * corrupts valid replay and multiplies hashing by lanes. The opaque result is owned by this
   * engine and can only select recipes that passed the wire/storage validator.
   */
  async preparePlaybackPatches(
    candidates: readonly unknown[],
    isCurrent: () => boolean = () => true,
    seedProvenance?: JamPlaybackSeedProvenance,
  ): Promise<JamPlaybackPatchSet | null> {
    if (
      this.disposed || !isCurrent() || !Array.isArray(candidates) || candidates.length > TAKE_MAX_PATCHES ||
      (seedProvenance && (
        !boundedTakeIdentity(seedProvenance.callId) ||
        !Array.isArray(seedProvenance.sources) || seedProvenance.sources.length < 1 ||
        seedProvenance.sources.length > TAKE_MAX_PARTICIPANTS ||
        seedProvenance.sources.some((source) => !boundedTakeIdentity(source))
      ))
    ) return null;
    const patches: JamPatch[] = [];
    const ids: string[] = [];
    for (const candidate of candidates) {
      if (this.disposed || !isCurrent()) return null;
      const checked = validateJamPatch(candidate);
      if (!checked.ok) return null;
      let id: string;
      try { id = await this.hashPatch(checked.patch); } catch { return null; }
      if (this.disposed || !isCurrent()) return null;
      patches.push(checked.patch);
      ids.push(id);
    }
    const set = Object.freeze({ [PLAYBACK_PATCH_SET]: true as const });
    const playbackOwnerGeneration = ++this.playbackOwnerGeneration;
    this.playbackPatchSets.set(set, {
      patches: Object.freeze(patches),
      ids: Object.freeze(ids),
      ...(seedProvenance ? {
        seedCallId: seedProvenance.callId,
        seedSources: Object.freeze([...seedProvenance.sources]),
        // These opaque domains aggregate one take performer's reconnect lanes while preventing
        // recorder-attested text from consuming or choking a same-named live performer's voices.
        owners: Object.freeze(seedProvenance.sources.map((_, part) =>
          `playback\u0000${playbackOwnerGeneration}\u0000${part}`)),
      } : {}),
    });
    return set;
  }

  /**
   * Mint long-hold authority from a complete validated immutable log, never a wire duration or
   * caller-selected patch/event. Hash preparation is bounded by the existing 64-recipe rail and
   * fenced against replacement and Deafen ABA even if a caller forgets its own continuation fence.
   */
  async prepareArchivalPlayback(
    take: unknown,
    animation: JamArchivalAnimation | undefined,
    isCurrent: () => boolean = () => true,
    /** The Studio playing its own document (studio-playback.ts): a layered score may hold up to
     * JAM_DOCUMENT_HELD_MAX notes. Jukebox decks and shared takes leave this unset. */
    opts: { document?: boolean } = {},
  ): Promise<JamArchivalPlayback | null> {
    if (this.disposed || this.deafened || !isCurrent()) return null;
    let plan: JamArchivalPlan;
    try { plan = planJamArchivalPlayback(take, animation); } catch { return null; }
    const generation = ++this.archivalGeneration;
    const roomGeneration = this.roomPolicyGeneration;
    const current = () => !this.disposed && !this.deafened && generation === this.archivalGeneration &&
      roomGeneration === this.roomPolicyGeneration && isCurrent();
    const patches = await this.preparePlaybackPatches(plan.take.patches, current, { callId: plan.take.call, sources: plan.take.parts });
    if (!patches || !current()) return null;
    const sfxOwner = this.playbackPatchSets.get(patches)?.owners?.[0];
    if (!sfxOwner) return null;
    this.closeArchival();
    const capability = Object.freeze({ [ARCHIVAL_PLAYBACK]: true as const });
    this.archival = { capability, plan, patches, channels: new Map(), played: new Set(), generation, sfxChannels: 0, sfxOwner, level: 1,
      ...(opts.document ? { heldCap: JAM_DOCUMENT_HELD_MAX } : {}) };
    return capability;
  }

  /** Read-only schedule for the exact currently owned capability, not a capability constructor. */
  archivalPlaybackPlan(capability: JamArchivalPlayback): JamArchivalPlan | null {
    return !this.disposed && !this.deafened && this.archival?.capability === capability ? this.archival.plan : null;
  }

  /** Change only this current archival owner's volume, including lanes not opened yet.
   * Exposing opaque playback gain instead of raw channels preserves source/owner provenance.
   * Replacement, Deafen and disposal invalidate this control just like event dispatch.
   */
  setArchivalPlaybackLevel(capability: JamArchivalPlayback, level: number): boolean {
    const archival = this.archival;
    if (!this.archivalPlaybackPlan(capability) || !archival || !Number.isFinite(level) || level < 0 || level > 1) return false;
    archival.level = level;
    for (const channel of archival.channels.values()) this.setSourceLevel(channel.source, level);
    return true;
  }

  /** Stop only this exact playback; stale async cleanup cannot retire its replacement. */
  revokeArchivalPlayback(capability: JamArchivalPlayback): boolean {
    if (this.archival?.capability !== capability) return false;
    this.archivalGeneration++;
    this.closeArchival();
    return true;
  }

  private closeArchival(): void {
    const archival = this.archival;
    this.archival = null;
    if (archival) for (const channel of archival.channels.values()) this.removeChannel(channel);
  }

  /**
   * Dispatch a bound log index once. Neither a renderer callback nor untrusted package metadata
   * can substitute a live channel, recipe, owner, sequence or longer hold. Late/seek attacks use
   * only the remaining authored duration; the same deadline reaches audio and allocator watchdogs.
   */
  playArchivalEvent(capability: JamArchivalPlayback, index: number, ageMs = 0): JamPlayResult | Promise<JamPlayResult> {
    const archival = this.archival;
    if (this.disposed || this.deafened || !archival || archival.capability !== capability) return { ok: false, reason: "channel" };
    if (!Number.isInteger(index) || index < 0 || index >= archival.plan.events.length || !Number.isFinite(ageMs) || ageMs < 0) return { ok: false, reason: "invalid" };
    if (archival.played.has(index)) return { ok: false, reason: "sequence" };
    const event = archival.plan.events[index];
    archival.played.add(index);
    const sfx = event.lane >= archival.plan.take.lanes.length;
    let channel = archival.channels.get(event.lane);
    if (event.kind === "cleanup") {
      if (channel) {
        this.removeChannel(channel); archival.channels.delete(event.lane); archival.sfxChannels--;
      }
      return { ok: true };
    }
    if (event.kind === "off") return channel ? this.noteOff({ channel, note: event.note, sequence: event.sequence }) : { ok: true };
    if (event.kind === "on" && ageMs >= event.holdMs!) return { ok: true };
    // A throttled archival tick cannot resurrect an already finished one-shot. Unlike a live
    // hit, its receiver-owned kit tail has an authored closing time; consume the index silently.
    if (event.kind === "drum" && ageMs >= JAM_KIT[event.note].tailMs) return { ok: true };
    if (!channel) {
      // A dense SFX file cannot leave thousands of idle source buses behind stolen release tails.
      // This receiver-owned lifecycle cap supplements, not replaces, the shared voice allocator.
      if (sfx && archival.sfxChannels >= JAM_VOICES_GLOBAL) return { ok: false, reason: "room-held" };
      const source = `archive\u0000${archival.generation}\u0000${event.lane}`;
      const lane = archival.plan.take.lanes[event.lane];
      channel = sfx ? this.openSource(source) : this.openPlaybackSource(source, archival.patches, lane.src) ?? undefined;
      if (!channel) return { ok: false, reason: "channel" };
      if (sfx) {
        this.channelProvenance.set(channel, {
          owner: archival.sfxOwner,
          seedSource: archival.plan.take.parts[0],
          seedCallId: archival.plan.take.call,
          playbackPatches: archival.patches,
        });
      }
      const nonce = sfx ? "0000000000000001" : lane.sn;
      const opened = nonce === JAM_LEGACY_SESSION_NONCE ? this.beginLegacySourceSession(channel) : this.beginSourceSession(channel, nonce);
      if (!opened) { this.removeChannel(channel); return { ok: false, reason: "channel" }; }
      archival.channels.set(event.lane, channel);
      this.setSourceLevel(channel.source, archival.level);
      if (sfx) archival.sfxChannels++;
    }
    if (event.kind === "drum") {
      const lane = archival.plan.take.lanes[event.lane];
      return this.drumWithDeadline({ callId: archival.plan.take.call, channel, sessionNonce: lane.sn, sequence: event.sequence, pad: event.note, remote: true },
        { patches: archival.patches, part: lane.src }, this.nowMs() + JAM_KIT[event.note].tailMs - ageMs);
    }
    const result = this.noteOnWithHold({ channel, sequence: event.sequence, note: event.note, wave: event.wave!, ageMs, remote: true,
      ...(event.level === undefined ? {} : { level: event.level }) },
      event.patch === undefined ? undefined : { patches: archival.patches, index: event.patch }, event.holdMs! - ageMs, archival.heldCap);
    if (sfx && !result.ok) {
      this.removeChannel(channel); archival.channels.delete(event.lane); archival.sfxChannels--;
    }
    return result;
  }

  /**
   * Return the exact validated live-cache recipe available to an authenticated event.
   *
   * Recorder integration uses this read-only view instead of maintaining a second LRU that can
   * drift from renderer touches. It deliberately does not touch recency: noteOn owns that policy.
   */
  patchForRecording(channel: JamSourceChannel, id: string): JamPatch | undefined {
    if (this.disposed || !this.sourceChannels.isCurrent(channel)) return undefined;
    return this.state(channel.source).patches.get(id);
  }

  noteOn(
    input: JamNoteInput,
    playback?: Readonly<{ patches: JamPlaybackPatchSet; index: number }>,
  ): JamPlayResult {
    return this.noteOnWithHold(input, playback, JAM_REMOTE_HOLD_MAX_MS);
  }

  private noteOnWithHold(
    input: JamNoteInput,
    playback: Readonly<{ patches: JamPlaybackPatchSet; index: number }> | undefined,
    holdMs: number,
    /** Only from the engine's own archival record (playArchivalEvent), never from an input. */
    heldCap?: number,
  ): JamPlayResult {
    if (
      this.disposed || !isMidiNote(input.note) || !isLegacyWave(input.wave) || !validSequence(input.sequence) ||
      (input.ageMs !== undefined && (!Number.isFinite(input.ageMs) || input.ageMs < 0)) ||
      (input.level !== undefined && !(Number.isFinite(input.level) && input.level >= 0 && input.level <= 1))
    ) {
      return { ok: false, reason: "invalid" };
    }
    const playbackTable = playback ? this.playbackPatchSets.get(playback.patches) : undefined;
    if (
      playback &&
      (!playbackTable || !Number.isInteger(playback.index) || playback.index < 0 || playback.index >= playbackTable.patches.length)
    ) return { ok: false, reason: "invalid" };
    if (!this.sourceChannels.isCurrent(input.channel)) return { ok: false, reason: "channel" };
    const source = input.channel.source;
    const provenance = this.channelProvenance.get(input.channel);
    if (playbackTable?.seedSources && provenance?.playbackPatches !== playback?.patches) {
      return { ok: false, reason: "invalid" };
    }
    const owner = provenance?.owner ?? liveVoiceOwner(source);
    const sequence = this.acceptSequence(source, input.sequence);
    if (sequence === "duplicate" || sequence === "no-session") return { ok: false, reason: "sequence", sequence };
    if (input.render === false || this.state(source).muted || this.deafened) {
      return { ok: false, reason: "muted", sequence };
    }
    // Remote input is not a user gesture and must never queue a surprise sound in a suspended
    // context. The UI resumes audio from a local gesture before admitting remote rendering.
    if (input.remote !== false && this.context.state !== "running") {
      return { ok: false, reason: "audio", sequence };
    }
    if (this.latestHeldNote(source, input.note)) return { ok: false, reason: "duplicate", sequence };

    const playbackPatch = playback && playbackTable
      ? { patch: playbackTable.patches[playback.index], id: playbackTable.ids[playback.index] }
      : null;
    const custom = !this.legacyOnly
      ? playbackPatch?.patch ?? (input.patchId ? this.state(source).patches.get(input.patchId) ?? null : null)
      : null;
    const patch = custom ?? legacyJamPatch(input.wave);
    const id = noteVoiceId(source, input.note, input.sequence);
    let runtime: VoiceRuntime | null = null;
    const allocation = this.allocator.allocate({
      id,
      source,
      owner,
      phase: "held",
      startedAtMs: this.nowMs(),
      holdMs,
      ...(heldCap === undefined ? {} : { heldCap }),
      teardown: (reason) => runtime?.teardown(reason),
    });
    if (!allocation.ok) return { ok: false, reason: allocation.reason, sequence };

    try {
      runtime = this.createPatchVoice(id, input, patch, !!custom, owner, holdMs);
      this.voices.set(id, runtime);
      // A failed duplicate/allocation/graph build never changes LRU recency. This lets recorder
      // integration query the same cache after the result without maintaining a fallible mirror.
      if (custom && !playbackPatch && input.patchId) this.touchPatch(source, input.patchId);
      return {
        ok: true,
        sequence,
        usedPatch: custom ? playbackPatch?.id ?? input.patchId : undefined,
        stolen: allocation.stolen,
      };
    } catch {
      this.allocator.finish(id);
      runtime?.teardown("stolen");
      return { ok: false, reason: "audio", sequence, stolen: allocation.stolen };
    }
  }

  noteOff(input: JamNoteOffInput): JamPlayResult {
    if (this.disposed || !isMidiNote(input.note) || !validSequence(input.sequence)) return { ok: false, reason: "invalid" };
    if (!this.sourceChannels.isCurrent(input.channel)) return { ok: false, reason: "channel" };
    const source = input.channel.source;
    const sequence = this.acceptSequence(source, input.sequence);
    if (sequence === "duplicate" || sequence === "no-session") return { ok: false, reason: "sequence", sequence };
    const voice = this.latestHeldNote(source, input.note);
    const id = voice?.id;
    if (!voice || !id || !this.allocator.release(id, this.nowMs())) return { ok: true, sequence };
    voice.release();
    return { ok: true, sequence };
  }

  async drum(
    input: JamDrumInput,
    playback?: Readonly<{ patches: JamPlaybackPatchSet; part: number }>,
  ): Promise<JamPlayResult> {
    return this.drumWithDeadline(input, playback);
  }

  /** Only the bound archival dispatcher supplies a deadline. Live hit behavior is unchanged. */
  private async drumWithDeadline(
    input: JamDrumInput,
    playback?: Readonly<{ patches: JamPlaybackPatchSet; part: number }>,
    expiresAtMs?: number,
  ): Promise<JamPlayResult> {
    const playbackTable = playback ? this.playbackPatchSets.get(playback.patches) : undefined;
    if (
      this.disposed || !Number.isInteger(input.pad) || input.pad < 0 || input.pad >= JAM_KIT.length ||
      !validSequence(input.sequence) || !validWireNonce(input.sessionNonce) || !boundedTakeIdentity(input.callId) ||
      (playback && (
        !playbackTable?.seedCallId || !playbackTable.seedSources || !Number.isInteger(playback.part) ||
        playback.part < 0 || playback.part >= playbackTable.seedSources.length
      ))
    ) return { ok: false, reason: "invalid" };
    if (!this.sourceChannels.isCurrent(input.channel)) return { ok: false, reason: "channel" };
    const source = input.channel.source;
    const provenance = this.channelProvenance.get(input.channel);
    if (
      playback && playbackTable && (
        provenance?.playbackPatches !== playback.patches ||
        provenance.seedSource !== playbackTable.seedSources?.[playback.part]
      )
    ) return { ok: false, reason: "invalid" };
    const owner = provenance?.owner ?? liveVoiceOwner(source);
    if (!this.beginSourceSession(input.channel, input.sessionNonce)) return { ok: false, reason: "invalid" };
    const sequence = this.acceptSequence(source, input.sequence);
    if (sequence === "duplicate" || sequence === "no-session") return { ok: false, reason: "sequence", sequence };
    if (input.render === false || this.state(source).muted || this.deafened) {
      return { ok: false, reason: "muted", sequence };
    }
    if (input.remote !== false && this.context.state !== "running") {
      return { ok: false, reason: "audio", sequence };
    }

    // Capture plain scalars before returning to the caller. The renderer never retains a mutable
    // sender object, and playback provenance remains the capability-bound value checked above.
    const queuedInput: JamDrumInput = { ...input };
    const seedInput: JamDrumSeedInput = {
      callId: provenance?.seedCallId ?? input.callId,
      source: provenance?.seedSource ?? source,
      sessionNonce: input.sessionNonce,
      sequence: input.sequence,
      pad: input.pad,
    };
    const roomGeneration = this.roomPolicyGeneration;
    const sourceGeneration = this.state(source).renderGeneration;
    let observedAtMs = expiresAtMs === undefined ? 0 : this.nowMs();
    const remainingTailMs = () => {
      if (expiresAtMs === undefined) return JAM_KIT[queuedInput.pad].tailMs;
      const now = this.nowMs();
      // Invalid/regressing receiver time refuses an archival attack, never renews its window.
      if (!Number.isFinite(now) || !Number.isFinite(observedAtMs) || !Number.isFinite(expiresAtMs) || now < observedAtMs) return 0;
      observedAtMs = now;
      return Math.max(0, expiresAtMs - now);
    };
    return this.enqueueDrum(owner, queuedInput.channel, roomGeneration, sourceGeneration, sequence, async () => {
      // A queued event may have lost its channel/session or receiver permission before hashing.
      // Check once before spending crypto work and again after the unavoidable await.
      const currentBeforeHash = this.currentDrumPolicy(queuedInput, source, roomGeneration, sourceGeneration);
      if (currentBeforeHash) return { ok: false, reason: currentBeforeHash, sequence };
      if (remainingTailMs() <= 0) return { ok: true, sequence };
      let seed: number;
      try { seed = await this.seedDrum(seedInput); }
      catch { return { ok: false, reason: "audio", sequence }; }

      const currentAfterHash = this.currentDrumPolicy(queuedInput, source, roomGeneration, sourceGeneration);
      if (currentAfterHash) return { ok: false, reason: currentAfterHash, sequence };
      const tailMs = remainingTailMs();
      if (tailMs <= 0) return { ok: true, sequence };

      const pad = JAM_KIT[queuedInput.pad];
      for (const voice of [...this.voices.values()]) {
        if (voice.owner === owner && voice.pad !== null && pad.chokes.includes(voice.pad)) voice.release(0.02);
      }
      // The opaque channel generation prevents stale cleanup from sharing an id with a replacement.
      const id = drumVoiceId(queuedInput.channel, queuedInput.sessionNonce, queuedInput.sequence);
      let runtime: VoiceRuntime | null = null;
      const allocation = this.allocator.allocate({
        id,
        source,
        owner,
        phase: "tail",
        startedAtMs: this.nowMs(),
        teardown: (reason) => runtime?.teardown(reason),
      });
      if (!allocation.ok) return { ok: false, reason: allocation.reason, sequence };

      try {
        runtime = this.createDrumVoice(id, queuedInput, seed, owner, tailMs);
        this.voices.set(id, runtime);
        return { ok: true, sequence, stolen: allocation.stolen };
      } catch {
        this.allocator.finish(id);
        runtime?.teardown("stolen");
        return { ok: false, reason: "audio", sequence, stolen: allocation.stolen };
      }
    });
  }

  /** Return the first receiver-owned condition that makes a queued drum event inert. */
  private currentDrumPolicy(
    input: JamDrumInput,
    source: string,
    roomGeneration: number,
    sourceGeneration: number,
  ): "channel" | "sequence" | "muted" | "audio" | null {
    if (this.disposed) return "muted";
    if (!this.sourceChannels.isCurrent(input.channel)) return "channel";
    const state = this.state(source);
    if (state.sessionNonce !== input.sessionNonce) return "sequence";
    if (
      input.render === false || state.muted || this.deafened || state.renderGeneration !== sourceGeneration ||
      this.roomPolicyGeneration !== roomGeneration
    ) return "muted";
    if (input.remote !== false && this.context.state !== "running") return "audio";
    return null;
  }

  /**
   * Admit deterministic drum work into a bounded, channel-generation-ordered scheduler.
   *
   * One active digest per opaque channel generation is intentional: resolving SHA-256 promises
   * out of order must not reverse that lane's musical order, while an obsolete channel must not
   * wedge its replacement. Stable owner identity is used only for pending-work fairness. App
   * playback serializes its cross-lane event log; live and remote inputs each have one causal lane.
   */
  private enqueueDrum(
    owner: string,
    channel: JamSourceChannel,
    roomGeneration: number,
    sourceGeneration: number,
    sequence: JamSequenceResult,
    run: () => Promise<JamPlayResult>,
  ): Promise<JamPlayResult> {
    const sourcePending = this.drumPendingBySource.get(owner) ?? 0;
    if (sourcePending >= JAM_DRUM_PENDING_PER_SOURCE) {
      return Promise.resolve({ ok: false, reason: "source-held", sequence });
    }
    if (this.drumPending >= JAM_DRUM_PENDING_GLOBAL) {
      return Promise.resolve({ ok: false, reason: "room-held", sequence });
    }
    this.drumPending += 1;
    this.drumPendingBySource.set(owner, sourcePending + 1);
    return new Promise((resolve) => {
      this.drumQueue.push({ owner, channel, roomGeneration, sourceGeneration, sequence, run, resolve });
      this.pumpDrumQueue();
    });
  }

  private pumpDrumQueue(): void {
    while (this.drumDigests < JAM_DRUM_DIGESTS_GLOBAL) {
      const index = this.drumQueue.findIndex((job) => [...this.drumActiveJobs].filter((active) =>
        active.channel === job.channel && active.roomGeneration === job.roomGeneration &&
        active.sourceGeneration === job.sourceGeneration).length < JAM_DRUM_DIGESTS_PER_LANE);
      if (index < 0) return;
      const [job] = this.drumQueue.splice(index, 1);
      this.drumDigests += 1;
      this.drumActiveJobs.add(job);
      void Promise.resolve()
        .then(job.run)
        .catch((): JamPlayResult => ({ ok: false, reason: "audio", sequence: job.sequence }))
        .then((result) => {
          this.drumDigests -= 1;
          this.drumActiveJobs.delete(job);
          this.drumPending -= 1;
          const remaining = (this.drumPendingBySource.get(job.owner) ?? 1) - 1;
          if (remaining > 0) this.drumPendingBySource.set(job.owner, remaining);
          else this.drumPendingBySource.delete(job.owner);
          job.resolve(result);
          this.pumpDrumQueue();
        });
    }
  }

  /** Drop work that has not started; active WebCrypto cannot be cancelled but remains bounded. */
  private cancelQueuedDrums(matches: (job: PendingDrumJob) => boolean = () => true): void {
    const queued: PendingDrumJob[] = [];
    for (let index = this.drumQueue.length - 1; index >= 0; index -= 1) {
      if (matches(this.drumQueue[index])) queued.push(...this.drumQueue.splice(index, 1));
    }
    for (const job of queued) {
      this.drumPending -= 1;
      const remaining = (this.drumPendingBySource.get(job.owner) ?? 1) - 1;
      if (remaining > 0) this.drumPendingBySource.set(job.owner, remaining);
      else this.drumPendingBySource.delete(job.owner);
      job.resolve({ ok: false, reason: "muted", sequence: job.sequence });
    }
  }

  /** Purely receiver-side; no state message is emitted or implied. */
  setLegacyOnly(enabled: boolean): void {
    if (this.legacyOnly === enabled) return;
    this.legacyOnly = enabled;
    if (!enabled) return;
    for (const voice of [...this.voices.values()]) {
      if (voice.remote && voice.customPatch) this.endImmediately(voice.id, "source-reset");
    }
  }

  setSourceMuted(source: string, muted: boolean): void {
    if (this.disposed) return;
    const state = this.state(source);
    if (muted && !state.muted) {
      state.renderGeneration += 1;
      this.cancelQueuedDrums((job) => job.channel.source === source);
    }
    state.muted = muted;
    const bus = this.buses.get(source);
    if (bus) for (const gate of Object.values(bus)) setGain(gate, muted ? 0 : state.level, this.context.currentTime);
    if (muted) this.releaseSource(source);
  }

  /**
   * Set a receiver-owned source level without changing sender state or the shared master.
   *
   * The jukebox uses this for synthetic take lanes: ordinary media and event-log playback then
   * obey the same local volume control without allowing a take to raise the global limiter input
   * above its validated 0..1 range. Invalid non-finite values fail closed and preserve the prior
   * level; muting remains authoritative over the stored level.
   */
  setSourceLevel(source: string, level: number): boolean {
    if (this.disposed || !Number.isFinite(level)) return false;
    const state = this.state(source);
    state.level = Math.min(1, Math.max(0, level));
    const bus = this.buses.get(source);
    if (bus) {
      const audibleLevel = state.muted ? 0 : state.level;
      for (const gate of Object.values(bus)) setGain(gate, audibleLevel, this.context.currentTime);
    }
    return true;
  }

  /**
   * Deafen is a hard room gate and tears down every voice, including local take previews.
   *
   * Muting only the master is insufficient: receiver-owned delays retain samples and could emit
   * them when the master reopened. Destroy the entire room graph while Deafened and construct a
   * fresh graph before accepting sound again, so old wet state has no path to the destination.
   */
  setDeafened(enabled: boolean): void {
    if (this.disposed || enabled === this.deafened) return;
    if (enabled) {
      this.roomPolicyGeneration += 1;
      this.deafened = true;
      this.archivalGeneration++;
      this.closeArchival();
      this.cancelQueuedDrums();
      const soundingSources = new Set([...this.voices.values()].map((voice) => voice.source));
      for (const source of soundingSources) this.releaseSource(source);
      for (const bus of this.buses.values()) disconnectSourceBus(bus);
      if (this.room) destroyRoomGraph(this.room, this.context.currentTime);
      this.room = null;
      return;
    }

    // Keep the engine logically Deafened until the complete replacement graph is ready. If a
    // browser node constructor/connect throws, the old wet graph is already gone and no partial
    // replacement is allowed to reach the destination.
    const replacement = createRoomGraph(this.context, this.destination);
    try {
      for (const bus of this.buses.values()) connectSourceBus(bus, replacement);
    } catch (error) {
      for (const bus of this.buses.values()) disconnectSourceBus(bus);
      destroyRoomGraph(replacement, this.context.currentTime);
      throw error;
    }
    this.room = replacement;
    this.deafened = false;
  }

  releaseSource(source: string): void {
    this.allocator.releaseSource(source);
    // Allocator callbacks normally delete runtimes; this is a defensive sweep for a partially
    // constructed browser node graph whose callback never became reachable.
    for (const voice of [...this.voices.values()]) {
      if (voice.source === source) voice.teardown("source-reset");
    }
  }

  /**
   * Move every held note on one exact playback channel into its ordinary release envelope.
   *
   * A recorder may stop while a performer still holds a key, so a valid take need not contain a
   * matching final note-off. Transport completion calls this once, then retains the channel for
   * the bounded tail instead of sustaining until a hard source teardown.
   */
  releaseChannelHeld(channel: JamSourceChannel): readonly string[] {
    if (this.disposed || !this.sourceChannels.isCurrent(channel)) return [];
    const released: string[] = [];
    for (const voice of this.voices.values()) {
      if (voice.source !== channel.source || voice.kind !== "note" || voice.released) continue;
      if (!this.allocator.release(voice.id, this.nowMs())) continue;
      voice.release();
      released.push(voice.id);
    }
    return released;
  }

  /**
   * Retire asynchronous render work for one exact current channel without muting future input.
   *
   * Local causal-queue overflow uses this as its engine-side cancellation seam. WebCrypto already
   * executing cannot be stopped, but its captured source generation fails after the await; queued
   * jobs resolve inertly and currently sounding notes enter their ordinary bounded release.
   */
  invalidateChannelRender(channel: JamSourceChannel): boolean {
    if (this.disposed || !this.sourceChannels.isCurrent(channel)) return false;
    const state = this.state(channel.source);
    state.renderGeneration += 1;
    this.cancelQueuedDrums((job) => job.channel === channel);
    this.releaseSource(channel.source);
    return true;
  }

  removeSource(source: string): void {
    this.sourceChannels.close(source);
    this.releaseSource(source);
    this.states.delete(source);
    const bus = this.buses.get(source);
    if (bus) for (const node of Object.values(bus)) disconnect(node);
    this.buses.delete(source);
  }

  /**
   * Remove a source only when the caller still owns its exact channel generation.
   *
   * Async take setup can finish after a replacement playback has opened the same synthetic
   * source name. Cleaning up by name in that case would tear down the replacement. The opaque
   * channel is therefore the authority for lifecycle cleanup, just as it is for note events.
   */
  removeChannel(channel: JamSourceChannel): boolean {
    if (this.disposed || !this.sourceChannels.isCurrent(channel)) return false;
    this.removeSource(channel.source);
    return true;
  }

  /** Timer-driven bookkeeping backup; audio-time watchdog automation remains authoritative. */
  sweepWatchdogs(nowMs = this.nowMs()): string[] {
    const expired = this.allocator.expiredHeld(nowMs);
    for (const id of expired) {
      if (this.allocator.release(id, nowMs)) this.voices.get(id)?.release();
    }
    return expired;
  }

  snapshot(): Readonly<{
    voices: ReturnType<JamVoiceAllocator["snapshot"]>;
    deafened: boolean;
    legacyOnly: boolean;
    mutedSources: readonly string[];
  }> {
    return {
      voices: this.allocator.snapshot(),
      deafened: this.deafened,
      legacyOnly: this.legacyOnly,
      mutedSources: [...this.states].filter(([, state]) => state.muted).map(([source]) => source),
    };
  }

  dispose(): void {
    if (this.disposed) return;
    this.archivalGeneration++;
    this.closeArchival();
    this.disposed = true;
    // A stalled digest must not retain every later closure after this call epoch is gone.
    this.cancelQueuedDrums();
    this.allocator.dispose();
    for (const voice of [...this.voices.values()]) voice.teardown("engine-dispose");
    for (const bus of this.buses.values()) for (const node of Object.values(bus)) disconnect(node);
    if (this.room) destroyRoomGraph(this.room, this.context.currentTime);
    this.room = null;
    this.voices.clear();
    this.buses.clear();
    this.states.clear();
    this.sourceChannels.clear();
  }

  private state(source: string): SourceState {
    let state = this.states.get(source);
    if (!state) {
      state = {
        sessionNonce: null,
        lastSequence: null,
        patches: new Map(),
        muted: false,
        renderGeneration: 0,
        level: 1,
      };
      this.states.set(source, state);
    }
    return state;
  }

  private resetSource(source: string, clearPatches: boolean): void {
    this.releaseSource(source);
    const state = this.state(source);
    state.lastSequence = null;
    if (clearPatches) state.patches.clear();
  }

  private acceptSequence(source: string, sequence: number): JamSequenceResult {
    const state = this.state(source);
    if (!state.sessionNonce) return "no-session";
    const previous = state.lastSequence;
    if (previous === null) {
      state.lastSequence = sequence;
      return "first";
    }
    if (sequence <= previous) return "duplicate";
    state.lastSequence = sequence;
    return sequence === previous + 1 ? "next" : "gap";
  }

  private touchPatch(source: string, id: string): JamPatch | null {
    const cache = this.state(source).patches;
    const patch = cache.get(id);
    if (!patch) return null;
    cache.delete(id);
    cache.set(id, patch);
    return patch;
  }

  private latestHeldNote(source: string, note: number): VoiceRuntime | null {
    let found: VoiceRuntime | null = null;
    // Map insertion order makes the last matching held runtime the most recent re-press. An old
    // watchdog/release tail for the same pitch must not block or consume the new key-up.
    for (const voice of this.voices.values()) {
      if (voice.source === source && voice.kind === "note" && voice.note === note && !voice.released) found = voice;
    }
    return found;
  }

  private sourceBus(source: string): SourceBus {
    let bus = this.buses.get(source);
    if (bus) return bus;
    const state = this.state(source);
    const nodes: AudioNode[] = [];
    try {
      bus = {
        dry: trackedGain(this.context, nodes, state.muted ? 0 : state.level),
        chorus: trackedGain(this.context, nodes, state.muted ? 0 : state.level),
        delay: trackedGain(this.context, nodes, state.muted ? 0 : state.level),
        reverb: trackedGain(this.context, nodes, state.muted ? 0 : state.level),
      };
      // noteOn/drum reject while Deafened, so a missing room here can only mean an invariant was
      // violated by a future call path. Fail closed rather than leave an unowned partial bus.
      if (!this.room) throw new Error("jam room graph is unavailable while Deafened");
      connectSourceBus(bus, this.room);
      this.buses.set(source, bus);
      return bus;
    } catch (error) {
      for (const node of nodes) disconnect(node);
      throw error;
    }
  }

  private createPatchVoice(
    id: string,
    input: JamNoteInput,
    patch: JamPatch,
    customPatch: boolean,
    owner: string,
    holdMs: number,
  ): VoiceRuntime {
    const ctx = this.context;
    if (input.remote === false && ctx.state === "suspended") void ctx.resume().catch(() => {});
    const now = ctx.currentTime;
    const attack = patch.e.a / 1_000;
    const decay = patch.e.d / 1_000;
    // The first transport tick or a seek can revive a note older than the AudioContext
    // itself. Start at its current envelope value and schedule only the remaining ramps.
    // Web Audio rejects negative timestamps and clamps past automation to the present.
    const age = (input.ageMs ?? 0) / 1_000;
    const sourceName = input.channel.source;
    const bus = this.sourceBus(sourceName);
    const nodes: AudioNode[] = [];
    const sources: AudioScheduledSourceNode[] = [];
    const params: AudioParam[] = [];
    try {
    const output = trackedGain(ctx, nodes, 1);
    params.push(output.gain);
    const filter = ctx.createBiquadFilter();
    nodes.push(filter);
    params.push(filter.frequency, filter.Q, filter.detune);
    filter.type = PATCH_FILTER_MODES[patch.f.m];
    filter.Q.setValueAtTime(JAM_FILTER_Q_MIN + (patch.f.q / 100) * (JAM_FILTER_Q_MAX - JAM_FILTER_Q_MIN), now);

    const releaseSeconds = effectiveReleaseSeconds(patch.e.r);
    const sustain = patch.e.s / 100;
    const envelopeLevel = (age: number) => JAM_VOICE_PEAK_GAIN * (age < attack && attack > 0 ? age / attack
      : age < attack + decay && decay > 0 ? 1 - (1 - sustain) * (age - attack) / decay : sustain);
    output.gain.setValueAtTime(envelopeLevel(age), now);
    // Short authored notes may close inside their attack/decay. Stop the envelope at that exact
    // level rather than jumping to sustain or leaving a later attack ramp beyond the key-up.
    const holdEndAge = age + holdMs / 1_000;
    if (age < attack) {
      const endAge = Math.min(attack, holdEndAge);
      const end = now + (endAge - age);
      output.gain.linearRampToValueAtTime(JAM_VOICE_PEAK_GAIN * endAge / attack, end);
      if (decay === 0 && endAge === attack) output.gain.setValueAtTime(JAM_VOICE_PEAK_GAIN * sustain, end);
    }
    if (decay > 0 && holdEndAge > attack && age < attack + decay) {
      const endAge = Math.min(attack + decay, holdEndAge);
      output.gain.linearRampToValueAtTime(envelopeLevel(endAge), now + (endAge - age));
    }

    const baseCutoff = Math.min(patch.f.c, ctx.sampleRate * JAM_FILTER_NYQUIST_RATIO);
    let envelopeCutoff = baseCutoff;
    const envOctaves = (patch.f.e / 100) * JAM_FILTER_ENV_MAX_OCTAVES;
    if (envOctaves !== 0) {
      const peak = Math.min(ctx.sampleRate * JAM_FILTER_NYQUIST_RATIO, Math.max(20, patch.f.c * Math.pow(2, envOctaves)));
      envelopeCutoff = peak;
      const peakAge = Math.max(attack, 0.001);
      const endAge = Math.max(attack + decay, 0.002);
      // Match the native exponential ramp when joining partway through a filter sweep.
      if (age < peakAge) {
        filter.frequency.setValueAtTime(baseCutoff * (peak / baseCutoff) ** (age / peakAge), now);
        filter.frequency.exponentialRampToValueAtTime(peak, now + (peakAge - age));
      } else if (age < endAge) {
        filter.frequency.setValueAtTime(peak * (baseCutoff / peak) ** ((age - peakAge) / (endAge - peakAge)), now);
      } else {
        filter.frequency.setValueAtTime(baseCutoff, now);
      }
      if (age < endAge) {
        const end = now + (endAge - age);
        if (endAge === peakAge) filter.frequency.setValueAtTime(baseCutoff, end);
        else filter.frequency.exponentialRampToValueAtTime(baseCutoff, end);
      }
    } else {
      filter.frequency.setValueAtTime(baseCutoff, now);
    }

    const levelSum = patch.o.reduce((sum, osc) => sum + osc.l, 0);
    // An authored note level scales the oscillator mix, not the envelope: attack, decay and
    // release keep their shape and the note is simply quieter, which is what a dynamic marking
    // means. Validated 0..1 at admission; absent is the recipe as designed.
    const noteLevel = input.level ?? 1;
    for (const descriptor of patch.o) {
      const oscillator = ctx.createOscillator();
      nodes.push(oscillator);
      sources.push(oscillator);
      params.push(oscillator.frequency, oscillator.detune);
      const level = trackedGain(ctx, nodes, levelSum > 0 ? (descriptor.l / levelSum) * noteLevel : 0);
      params.push(level.gain);
      oscillator.type = PATCH_OSC_WAVES[descriptor.w];
      oscillator.frequency.setValueAtTime(noteHz(input.note + descriptor.t), now);
      oscillator.detune.setValueAtTime(descriptor.c, now);
      oscillator.connect(level).connect(filter);
    }
    filter.connect(output);

    if (PATCH_LFO_DESTS[patch.l.t] !== "off" && patch.l.d > 0) {
      const lfo = ctx.createOscillator();
      nodes.push(lfo);
      sources.push(lfo);
      params.push(lfo.frequency, lfo.detune);
      const depth = trackedGain(ctx, nodes, 1);
      params.push(depth.gain);
      lfo.frequency.setValueAtTime(patch.l.r / 100, now);
      if (PATCH_LFO_DESTS[patch.l.t] === "cutoff") {
        const desired = (patch.l.d / 100) * JAM_LFO_CUTOFF_MAX_OCTAVES * 1_200;
        const minCutoff = Math.min(baseCutoff, envelopeCutoff);
        const maxCutoff = Math.max(baseCutoff, envelopeCutoff);
        const highHeadroom = Math.max(0, 1_200 * Math.log2((ctx.sampleRate * JAM_FILTER_NYQUIST_RATIO) / maxCutoff));
        const lowHeadroom = Math.max(0, 1_200 * Math.log2(minCutoff / 20));
        depth.gain.setValueAtTime(Math.min(desired, highHeadroom, lowHeadroom), now);
        lfo.connect(depth).connect(filter.detune);
      } else {
        depth.gain.setValueAtTime((patch.l.d / 100) * PATCH_LFO_PITCH_DEPTH_CENTS, now);
        lfo.connect(depth);
        for (const source of sources) if (isOscillator(source) && source !== lfo) depth.connect(source.detune);
      }
    }

    connectVoiceSends(ctx, output, bus, patch.x, nodes);
    const runtime = this.runtime({
      id,
      source: sourceName,
      owner,
      remote: input.remote !== false,
      customPatch,
      kind: "note",
      note: input.note,
      pad: null,
      output,
      nodes,
      sources,
      params,
      releaseSeconds,
      hardHoldSeconds: holdMs / 1_000,
      startAt: now,
      watchdogLevel: envelopeLevel(holdEndAge),
    });
    return runtime;
    } catch (error) {
      for (const source of sources) stopSource(source, ctx.currentTime);
      for (const param of params) holdAndCancel(param, ctx.currentTime);
      for (const node of nodes) disconnect(node);
      throw error;
    }
  }

  private createDrumVoice(id: string, input: JamDrumInput, seed: number, owner: string, remainingTailMs = JAM_KIT[input.pad].tailMs): VoiceRuntime {
    const ctx = this.context;
    if (input.remote === false && ctx.state === "suspended") void ctx.resume().catch(() => {});
    const at = ctx.currentTime;
    const pad = JAM_KIT[input.pad];
    // Hash/queue latency may shorten an archival hit, never move its stop beyond its kit tail.
    const tailSeconds = Math.min(remainingTailMs, pad.tailMs, JAM_DRUM_TAIL_MAX_MS) / 1_000;
    const sourceName = input.channel.source;
    const bus = this.sourceBus(sourceName);
    const nodes: AudioNode[] = [];
    const sources: AudioScheduledSourceNode[] = [];
    const params: AudioParam[] = [];
    try {
    const output = trackedGain(ctx, nodes, 1);
    params.push(output.gain);
    const filter = ctx.createBiquadFilter();
    nodes.push(filter);
    params.push(filter.frequency, filter.Q, filter.detune);

    const noise = ctx.createBufferSource();
    nodes.push(noise);
    sources.push(noise);
    const buffer = ctx.createBuffer(1, JAM_DRUM_NOISE_PERIOD_SAMPLES, ctx.sampleRate);
    fillNoise(buffer.getChannelData(0), seed);
    noise.buffer = buffer;
    noise.loop = true;
    noise.connect(filter);

    configureDrumFilter(filter, input.pad, at);
    if (input.pad === 0 || input.pad === 6 || input.pad === 7 || input.pad === 1) {
      const tone = ctx.createOscillator();
      nodes.push(tone);
      sources.push(tone);
      params.push(tone.frequency, tone.detune);
      const toneGain = trackedGain(ctx, nodes, input.pad === 1 ? 0.25 : 0.7);
      params.push(toneGain.gain);
      const base = input.pad === 0 ? 52 : input.pad === 6 ? 92 : input.pad === 7 ? 135 : 180;
      tone.frequency.setValueAtTime(base * 1.8, at);
      tone.frequency.exponentialRampToValueAtTime(base, at + Math.min(0.12, tailSeconds / 2));
      tone.connect(toneGain).connect(output);
    }
    filter.connect(output);
    output.gain.setValueAtTime(JAM_VOICE_PEAK_GAIN, at);
    output.gain.exponentialRampToValueAtTime(0.0001, at + Math.max(0.01, tailSeconds));
    connectVoiceSends(ctx, output, bus, drumSends(input.pad), nodes);

    const runtime = this.runtime({
      id,
      source: sourceName,
      owner,
      remote: input.remote !== false,
      customPatch: false,
      kind: "drum",
      note: input.pad,
      pad: input.pad,
      output,
      nodes,
      sources,
      params,
      releaseSeconds: 0.03,
      hardHoldSeconds: 0,
      startAt: at,
      oneShotSeconds: tailSeconds,
    });
    return runtime;
    } catch (error) {
      for (const source of sources) stopSource(source, ctx.currentTime);
      for (const param of params) holdAndCancel(param, ctx.currentTime);
      for (const node of nodes) disconnect(node);
      throw error;
    }
  }

  private runtime(input: {
    id: string;
    source: string;
    owner: string;
    remote: boolean;
    customPatch: boolean;
    kind: "note" | "drum";
    note: number;
    pad: number | null;
    output: GainNode;
    nodes: AudioNode[];
    sources: AudioScheduledSourceNode[];
    params: AudioParam[];
    releaseSeconds: number;
    hardHoldSeconds: number;
    startAt: number;
    watchdogLevel?: number;
    oneShotSeconds?: number;
  }): VoiceRuntime {
    // A render quantum can elapse while building the graph. The note's watchdog
    // and gain envelope must use the same origin, even for a very short note.
    const at = input.oneShotSeconds === undefined ? input.startAt : this.context.currentTime;
    let ended = 0;
    let releaseTriggered = false;
    const stopAt = at + (input.oneShotSeconds ?? input.hardHoldSeconds + input.releaseSeconds);
    const releaseAt = input.oneShotSeconds === undefined ? at + input.hardHoldSeconds : at;
    if (input.oneShotSeconds === undefined) {
      input.output.gain.setValueAtTime(input.watchdogLevel ?? input.output.gain.value, releaseAt);
      input.output.gain.linearRampToValueAtTime(0, stopAt);
    }

    const runtime: VoiceRuntime = {
      ...input,
      released: input.kind === "drum",
      finished: false,
      release: (seconds = input.releaseSeconds) => {
        if (runtime.finished || releaseTriggered) return;
        releaseTriggered = true;
        runtime.released = true;
        const now = this.context.currentTime;
        // A late note-off may shorten the watchdog tail, never cancel it and extend the hard stop.
        const remainingHardWindow = Math.max(0, stopAt - now);
        // The de-click floor sits INSIDE the hard window rather than beside it: a release of 0 must
        // still be a ramp (a step to silence on a sustained waveform is a click), but it may never
        // buy a voice more time than the watchdog already granted it.
        const ceiling = Math.min(JAM_RELEASE_CAP_MS / 1_000, remainingHardWindow);
        const bounded = Math.max(0, Math.min(Math.max(seconds, JAM_VOICE_DECLICK_SECONDS), ceiling));
        holdAndCancel(input.output.gain, now);
        input.output.gain.linearRampToValueAtTime(0, now + bounded);
        for (const source of input.sources) stopSource(source, now + bounded + 0.005);
      },
      teardown: (_reason) => {
        if (runtime.finished) return;
        runtime.finished = true;
        const now = this.context.currentTime;
        for (const param of input.params) holdAndCancel(param, now);
        setGain(input.output, 0, now);
        for (const source of input.sources) stopSource(source, now);
        // Disconnection is deliberately synchronous: a stopped source remains connected until its
        // scheduled end otherwise, so stealing would not actually reclaim the graph immediately.
        for (const node of input.nodes) disconnect(node);
        this.voices.delete(input.id);
      },
    };

    // Start each source, THEN schedule its stop. `stop()` on a source that has not started yet is
    // an InvalidStateError, and `stopSource` treats every throw as "already stopped", so scheduling
    // the stop first silently deleted the audio-clock deadline that every voice relies on to end
    // and clean itself up. A looping drum never reaches its declared tail on its own that way: its
    // gain decays to 0.0001 rather than to zero, so nothing else ends it, and its `onended`, its
    // graph disconnect and its allocator slot were all waiting on a stop that was never scheduled.
    // Starting here rather than in the callers is what makes the ordering impossible to get wrong
    // again: one place owns the whole start-then-stop pair.
    for (const source of input.sources) {
      source.onended = () => {
        ended += 1;
        if (ended < input.sources.length || runtime.finished) return;
        runtime.finished = true;
        for (const node of input.nodes) disconnect(node);
        this.voices.delete(input.id);
        this.allocator.finish(input.id);
      };
      source.start(input.startAt);
      stopSource(source, stopAt + 0.005);
    }
    return runtime;
  }

  private endImmediately(id: string, reason: JamVoiceEndReason): void {
    const voice = this.voices.get(id);
    if (!voice) return;
    this.allocator.finish(id);
    voice.teardown(reason);
  }
}

function connectSourceBus(bus: SourceBus, room: RoomGraph): void {
  bus.dry.connect(room.dry);
  bus.chorus.connect(room.chorus);
  bus.delay.connect(room.delay);
  bus.reverb.connect(room.reverb);
}

function disconnectSourceBus(bus: SourceBus): void {
  for (const node of Object.values(bus)) disconnect(node);
}

function destroyRoomGraph(room: RoomGraph, at: number): void {
  // Disconnecting every edge is what invalidates delay/reverb memory; stopping the LFO alone is
  // not sufficient because the echo node contains a receiver-owned feedback loop.
  for (const source of room.sources) stopSource(source, at);
  for (const node of room.nodes) disconnect(node);
}

function createRoomGraph(ctx: AudioContext, destination: AudioNode): RoomGraph {
  const nodes: AudioNode[] = [];
  const sources: AudioScheduledSourceNode[] = [];
  try {
  const dry = trackedGain(ctx, nodes, 1);
  const chorus = trackedGain(ctx, nodes, 1);
  const delay = trackedGain(ctx, nodes, 1);
  const reverb = trackedGain(ctx, nodes, 1);
  const master = trackedGain(ctx, nodes, JAM_MASTER_GAIN);
  const limiter = ctx.createDynamicsCompressor();
  nodes.push(limiter);
  limiter.threshold.value = JAM_LIMITER_THRESHOLD_DB;
  limiter.knee.value = JAM_LIMITER_KNEE_DB;
  limiter.ratio.value = JAM_LIMITER_RATIO;
  limiter.attack.value = JAM_LIMITER_ATTACK_SECONDS;
  limiter.release.value = JAM_LIMITER_RELEASE_SECONDS;
  dry.connect(master);

  // Wet returns are set against a dry path of 1. Chorus is the one that has to come back nearly
  // as loud as the dry signal, because the effect IS the interference between the two: a quiet
  // copy of a note is just a quiet copy, and at the old 0.32 (0.16 after the send ceiling) a
  // maxed chorus knob was 16 dB down and did nothing a person could hear.
  const chorusDelay = ctx.createDelay(0.05);
  nodes.push(chorusDelay);
  const chorusWet = trackedGain(ctx, nodes, 0.7);
  const chorusLfo = ctx.createOscillator();
  nodes.push(chorusLfo);
  sources.push(chorusLfo);
  const chorusDepth = trackedGain(ctx, nodes, 0.0035);
  chorusDelay.delayTime.value = 0.018;
  chorusLfo.frequency.value = 0.27;
  chorusLfo.connect(chorusDepth).connect(chorusDelay.delayTime);
  chorus.connect(chorusDelay).connect(chorusWet).connect(master);
  chorusLfo.start();

  // The echo's first repeat lands about 6 dB under the note that caused it, which is where a
  // repeat reads as a deliberate echo rather than as a room artifact. The feedback is unchanged:
  // it is what decides how many repeats there are, not how loud the first one is.
  const echo = ctx.createDelay(0.75);
  nodes.push(echo);
  const echoWet = trackedGain(ctx, nodes, 0.5);
  const echoFeedback = trackedGain(ctx, nodes, 0.22);
  echo.delayTime.value = 0.28;
  delay.connect(echo);
  echo.connect(echoWet).connect(master);
  echo.connect(echoFeedback).connect(echo);

  // Three early reflections, not a tail: this is a small room, and it is honest about being one.
  // Levels raised together so a maxed reverb send sits about 3 dB under the dry note; the spacing
  // and the count are unchanged, so the character is the same, only now loud enough to be one.
  for (const [seconds, level] of [[0.071, 0.3], [0.113, 0.24], [0.173, 0.17]] as const) {
    const tap = ctx.createDelay(0.25);
    nodes.push(tap);
    const wet = trackedGain(ctx, nodes, level);
    tap.delayTime.value = seconds;
    reverb.connect(tap).connect(wet).connect(master);
  }
  master.connect(limiter).connect(destination);
  return { dry, chorus, delay, reverb, master, limiter, nodes, sources };
  } catch (error) {
    // Constructor failure must not strand a partially connected room graph that no JamEngine
    // instance exists to dispose.
    for (const source of sources) stopSource(source, ctx.currentTime);
    for (const node of nodes) disconnect(node);
    throw error;
  }
}

function connectVoiceSends(
  ctx: AudioContext,
  output: GainNode,
  bus: SourceBus,
  sends: { c: number; d: number; r: number },
  nodes: AudioNode[],
): void {
  const dry = trackedGain(ctx, nodes, 1);
  const chorus = trackedGain(ctx, nodes, (sends.c / 100) * JAM_EFFECT_SEND_MAX_GAIN);
  const delay = trackedGain(ctx, nodes, (sends.d / 100) * JAM_EFFECT_SEND_MAX_GAIN);
  const reverb = trackedGain(ctx, nodes, (sends.r / 100) * JAM_EFFECT_SEND_MAX_GAIN);
  output.connect(dry).connect(bus.dry);
  output.connect(chorus).connect(bus.chorus);
  output.connect(delay).connect(bus.delay);
  output.connect(reverb).connect(bus.reverb);
}

function configureDrumFilter(filter: BiquadFilterNode, pad: number, at: number): void {
  if (pad === 0 || pad === 6 || pad === 7) {
    filter.type = "lowpass";
    filter.frequency.setValueAtTime(pad === 0 ? 500 : 1_200, at);
    filter.Q.setValueAtTime(1, at);
  } else if (pad === 1 || pad === 2 || pad === 3) {
    filter.type = "bandpass";
    filter.frequency.setValueAtTime(pad === 2 ? 2_400 : 1_800, at);
    filter.Q.setValueAtTime(0.8, at);
  } else {
    filter.type = "highpass";
    filter.frequency.setValueAtTime(pad >= 8 ? 4_500 : 6_500, at);
    filter.Q.setValueAtTime(0.7, at);
  }
}

function drumSends(pad: number): { c: number; d: number; r: number } {
  if (pad === 0) return { c: 0, d: 2, r: 4 };
  if (pad === 1 || pad === 3) return { c: 4, d: 4, r: 16 };
  if (pad >= 8) return { c: 7, d: 3, r: 20 };
  return { c: 3, d: 2, r: 9 };
}

function fillNoise(out: Float32Array, seed: number): void {
  let state = seed || 0x6d2b79f5;
  for (let index = 0; index < out.length; index += 1) {
    state ^= state << 13;
    state ^= state >>> 17;
    state ^= state << 5;
    out[index] = ((state >>> 0) / 0x8000_0000) - 1;
  }
}

/** Domain-separated, injectively serialized seed material. This is reproducibility, not entropy. */
export async function drumSeed(input: JamDrumSeedInput): Promise<number> {
  const material = JSON.stringify([
    JAM_DRUM_SEED_DOMAIN,
    input.callId,
    input.source,
    input.sessionNonce,
    input.sequence,
    input.pad,
  ]);
  const digest = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(material));
  return new DataView(digest).getUint32(0, false);
}

function noteVoiceId(source: string, note: number, sequence: number): string {
  return `${source}\u0000note:${note}:${sequence}`;
}

function drumVoiceId(channel: JamSourceChannel, nonce: string, sequence: number): string {
  return `${channel.source}\u0000drum:${channel.serial}:${nonce}:${sequence}`;
}

function isMidiNote(note: number): boolean {
  return Number.isInteger(note) && note >= 0 && note <= 127;
}

function isLegacyWave(value: string): value is LegacyWave {
  return value === "sine" || value === "triangle" || value === "square" || value === "sawtooth";
}

function isOscillator(source: AudioScheduledSourceNode): source is OscillatorNode {
  return "frequency" in source && "detune" in source;
}

// Compile-time pin: the allocator and engine must agree on the held-note boundary.
void JAM_HELD_PER_PEER;
