/**
 * Review ledger for every command exposed by the desktop IPC bridge.
 *
 * This does not grant authority. Rust and `catcoms-app` remain the enforcement points. Its job is
 * to make the exposed surface enumerable: the companion test fails whenever a command is added,
 * removed or invoked without updating this review classification.
 *
 * That claim was false for the whole life of the Studio feature. The test read `lib.rs` alone and
 * matched only bare registrations, so the fourteen commands registered by module path, from
 * `creative_blobs.rs`, `studio.rs` and `studio/recovery.rs`, were invisible to it: never counted,
 * never classified, never checked for the session gate. The extraction now walks every native
 * source, accepts a path-qualified registration, and asserts a floor on what it finds, because an
 * extractor that sees nothing and one that sees everything produce the same green run when the
 * ledger is written from whatever the extractor saw.
 */
export const TAURI_COMMAND_GROUPS = {
  privileged_chat_history: {
    boundary: "Retained originals can contain deleted content. Main-window ACL, original native UI/registry scope and current Actor moderation authority gate bounded reads; legacy signatures do not prove group membership.",
    // These two commands use the synchronous router so custody is captured before Tauri
    // schedules an async task. The companion audit explicitly includes that router inventory.
    commands: ["get_admin_chat_ledger", "get_admin_chat_ledger_detail"],
  },
  local_session_and_vault: {
    boundary: "Local vault/session state; secrets and filesystem paths must remain native-side.",
    commands: [
      "vault_exists", "resume_session", "lock_session", "close_vault_window", "unlock", "get_ui_state", "save_ui_state",
      "open_departed_chat_archive",
      // Called from the OS close handler even when the vault gate is already visible. It does not
      // bypass the session boundary: native code unconditionally closes that boundary under the
      // commit mutex before it may destroy the sole main webview. A first continuity error defers
      // destruction, and only a repeated close acknowledges loss of that latest UI snapshot.
      // Inline-download cancellation is also deliberately available while locked. It returns no
      // existence bit and can only destroy a bounded operation registration / actor future.
      "cancel_inline_download",
      // Exact ephemeral revocation/settlement only. These must work after lock or remount;
      // they expose no existence bit and never authorize fresh engine/network work.
      "end_call_mapping_owner", "end_voice_owner", "settle_voice_crypto",
      // Selected-key cleanup can close one paid selection before a delayed admission and
      // waits for actual publication drainage; it never returns engine/network authority.
      "settle_voice_join_key",
      // Exact admitted terminal history and ACK/settlement survive lock. Only
      // first activation/key admission/publication may create work, behind the
      // original UI-generation and immutable admitted-profile checks in Rust.
      "prepare_admitted_voice_owner", "activate_admitted_voice_owner",
      "acknowledge_admitted_voice_activation", "admit_admitted_voice_join_key",
      "admit_admitted_physical_voice_join_key",
      "publish_admitted_voice_join_key", "settle_admitted_voice_join_key",
      "acknowledge_admitted_voice_key_publication",
      // Exact original-channel cleanup must survive lock, End and lost setup/final replies.
      // It accepts no drain flag, private bytes or replacement generation; setup still gates
      // the unlocked session and native selected owner before RNG or channel admission.
      "setup_voice_channel", "settle_voice_channel_setup", "collect_voice_channel",
      // Separate admitted physical bootstrap; no pilot/Ready/RTC conversion.
      // Native setup crosses current UI/profile fences; exact negative cleanup
      // deliberately survives End/lock without creating a replacement row.
      "setup_admitted_voice_channel", "settle_admitted_voice_channel_setup", "collect_admitted_voice_channel",
      "observe_admitted_voice_channel", "acknowledge_admitted_voice_channel",
      // Read existing original-channel work metadata after End/lock so unseen Pending can
      // be cleaned up. It cannot admit work, fetch payloads or assert actual drainage.
      "read_voice_channel_work",
      // CAS lifecycle and bounded engine admission, independent of optional router grants.
      // Selected-key admission recovers its original permit until settlement; publication
      // installs only that accepted owner's frozen public point through the actual actor.
      "admit_voice_join_key", "publish_voice_join_key",
      "prepare_voice_controller", "prepare_voice_owner", "activate_voice_owner", "admit_voice_crypto",
      "prepare_call_mapping_controller", "prepare_call_mapping_owner", "activate_call_mapping_owner",
      "create_backup", "change_vault_secret", "get_debug_logging", "set_debug_logging",
      // Emits a marked record and re-reads the sink's health, so Settings can report what the
      // writer is doing rather than what the preference asked for. Gated like the pair above.
      "test_debug_logging",
      // Writes frontend lines into the diagnostics pipeline and nothing else. Deliberately
      // outside the unlocked-session gate: the errors most worth capturing are the ones from
      // startup and from unlock itself failing, which happen before there is a session to check.
      // Both are rate-limited natively, because the webview is the least trustworthy producer
      // this process has and a render loop must cost a counter rather than a disk.
      "log_ui", "log_ui_batch",
      // Structured observations from the webview: a stable code, a section, a phase and a trace,
      // so the half of an operation that happens in the webview is readable alongside the half
      // that happens natively. Shares log_ui's rate limiter and its bootstrap exemption, and
      // cannot mint an arbitrary event code: the webview's code travels as a bounded field.
      "record_ui_events",
      // Reads this session's in-memory diagnostics ring for the debug console, and clears the
      // view. Unlike log_ui these ARE gated on an unlocked session: the ring holds peer addresses
      // and stable identifiers, which a locked app must not show to whoever picks the machine up.
      "get_console_log", "clear_console_log",
      // Reads and changes what the diagnostics capture: the mode, and each section's level.
      // Gated with the reads for the same reason and one more. Enhanced and Full decide whether
      // literal addresses are rendered at all, so being able to set them is being able to widen
      // what every later export contains; that is not a decision a locked machine may make. The
      // setting is never persisted, so nothing here survives a restart.
      "get_capture_config", "set_capture_mode", "set_section_capture", "reset_section_capture",
      // set_capture_mode also emits `capture-changed`, so the webview stops producing records when
      // capture is off rather than sending them over for the native side to discard.
      //
      // Where the event stream has got to: two counters, no content. Read before the webview
      // installs its listeners so it can tell what it missed while it was not listening, which an
      // F5 or a hot reload opens a window for while the native process keeps emitting.
      "get_event_cursor",
      // What every supervised background task is doing: a kind, a state and a cause. No content,
      // and the server ids it names are ones the caller already has. Read so the console can show
      // that something stopped working after the log line saying so has aged out of the ring.
      "get_task_health",
      // Writes a diagnostics report next to the debug log. The text is composed by the console so
      // the file matches what was on screen, redaction included; the file NAME is built natively
      // and never taken from the webview, because a caller-supplied name is a path traversal.
      "save_diagnostics_report", "validate_diagnostics_report",
    ],
  },
  server_lifecycle_and_membership: {
    boundary: "Signed invites, bounded pre-join reply dialing, group membership and role-changing operations; protocol checks are authoritative.",
    commands: [
      "found_server", "preview_invite", "join_server", "rejoin_server", "apply_join_reply", "leave_server", "leave_native_chat_server", "get_invite", "mint_invite_fresh",
      "set_admin", "remove_member", "revoke_device",
      // Native removal binds the exact current admission. Direct contact uses a
      // member-signed offer and the numeric host explicitly approved in the UI.
      "get_native_chat_members", "remove_native_chat_member", "share_native_chat_contact", "connect_native_chat_contact",
      "forget_native_chat_contacts", "check_native_chat_removed_posts", "decide_native_chat_held_post",
      "remember_native_chat_founder_route", "forget_native_chat_founder_route",
    ],
  },
  authenticated_server_reads: {
    boundary: "Read projections from a registered per-server actor; never bypass MLS/CRDT validation.",
    commands: [
      "get_channels", "durable_send_context", "get_members", "get_profiles", "get_livery", "get_badges", "get_devices",
      // Context/immutable target metadata only; native mutation admission rechecks authority.
      "durable_mutation_context",
      // Exact actor's authenticated mode; fenced against lock and replacement, no authority write.
      "group_communication_mode",
      "get_files", "get_storage_health", "get_cache_status", "get_online_members", "get_delivery", "dm_stats",
      "get_dm_requests", "file_available", "get_kept_files", "get_private_downloads",
      // Read-only check of a Saved row's file: one of four words, never a path; bounded natively.
      "check_saved_download",
      // PR #56: this device's saved-files list as display data (entry IDs, CIDs, file names, when
      // and whether Downloads; never a folder or identity), and its bounded read-only batch check.
      "get_saved_files", "check_saved_files",
      // The list's "Remember saved files" setting and how many entries it holds: numbers only.
      "get_saved_files_limit",
      "get_file_usage", "get_wiki_pinned_cids", "get_statuses",
      "get_native_server_profile", "get_events", "get_wiki_pages", "get_native_workspace_wiki", "get_native_workspace_events", "get_native_workspace_announcements", "get_native_workspace_files", "get_native_workspace_transfers", "read_native_workspace_file", "get_wiki_map", "get_wiki_page", "get_wiki_meta",
      "watch_native_studio_pixels",
      "get_wiki_history", "get_wiki_pending", "get_wiki_review_days", "get_roles", "get_moderation",
      // The server's upload cap, off the file index document every member already reads. The
      // webview uses it to refuse an over-large file with a useful sentence; the native side
      // enforces the same bound, so this is presentation rather than authorization.
      "get_file_size_limit",
      // Whether plain members may post to this server's announcement feed. One boolean off the
      // feed document every member already reads, so it exposes nothing `get_statuses` did not.
      // The webview uses it to decide whether to draw a composer, which is presentation: the
      // refusal for a member posting into a closed feed is native, and arrives as an error.
      "get_status_policy",
      "get_join_attempts", "get_connectivity", "get_call_transport", "get_switchboard_status", "set_switchboard_offered", "get_channel_topic", "get_jukebox", "get_inbox",
      // Local reachability state for the debug console: which members this node holds a record
      // for, the addresses those records advertise, and where the dial backoff has got to.
      // Addresses of *members*, which this node already holds and already dials; no new exposure
      // beyond the debug log, and gated on an unlocked session like every read here.
      "get_member_routes",
      // Route booleans + the mapping status line only; concrete addresses stay native-side.
      "check_invite_routes",
      "get_messages",
      // The newest few rows of one channel plus an "addressed to me" bit per row, for the
      // arrival ticker: the same text `get_messages` serves, bounded instead of the whole log.
      "get_message_tail",
      "get_messages_by_id",
      // A bounded, contiguous slice of one channel around an anchor (tail / message id / index),
      // with per-row reply context: the paged replacement for reading the whole log.
      "get_message_page",
      "get_departed_chat_history",
      // The pinned rows of one channel by name, so a paged client need not scan for the flag.
      "get_pinned_messages",
      // Counts and timestamps only, no message text: the projection unread badges are rebuilt
      // from after a lock or a restart, neither of which the live event stream survives.
      "get_channel_heads",
      // Studio document reads. Both go through that module's single custody fence, which takes the
      // unlocked-session generation, the actor and a vault lease before it reads, and discards the
      // answer if the session locked or the server was replaced while it was being built.
      // `studio_list` returns one channel's object index and `studio_read` one flipnote document.
      // Neither is a settled or tidied view: the projection deliberately keeps every conflicting
      // register value, every tombstone and every over-cap marker, so what reaches the webview is
      // the full CRDT state of a document every member of this server can already read. The only
      // ceiling is a 32 MiB refusal on the encoded view, which fails rather than quietly dropping
      // the conflict evidence to fit.
      "studio_list", "studio_read",
      // Overlay reads are local-vault evidence, never settlement authority. Lifecycle is the
      // structural row; read/export return retained draft/archive bytes; copy preview derives one
      // proposed ordinary edit but writes nothing. The Unconfirmed ticket is only an identity the
      // write must echo: the actor re-mints from the live preview at every later stage.
      "studio_overlay_read", "studio_overlay_lifecycle",
      "studio_overlay_archive_read", "studio_overlay_archive_export", "studio_overlay_export",
      "studio_overlay_copy_preview", "studio_unconfirmed_overlay_save_begin",
      // Retained Studio history, all of it local vault content. `studio_recovery_list` is metadata
      // only: at most three snapshots with their epoch, size and why each was retained.
      // `studio_recovery_read` returns one snapshot's projection, and `studio_recovery_export`
      // returns that snapshot's canonical envelope as base64, which is the retained bytes rather
      // than a rendering of them. All three are the historical form of content this device already
      // holds; none reaches the network, and the export bytes stay private until the same final
      // session-and-instance recheck every read here passes.
      "studio_recovery_list", "studio_recovery_read", "studio_recovery_export",
      "studio_fault_read",
      "studio_closing_overlay_save_begin",
      // Preview belongs with the reads because it is one: it recomputes a restore plan from saved
      // typed content and emits no settlement notice. It also hands back the canonical body the
      // caller would echo to `studio_recovery_apply`, which is not authority to save it. The actor
      // recomputes eligibility and revalidates that body when the apply arrives, so a webview that
      // edits what preview gave it gets a refusal rather than a write of its own composition.
      "studio_recovery_preview",
      // Bounded content-addressed fetch, and the one command here that hands the renderer raw blob
      // bytes: base64 of whatever the CID names, up to the caller's declared maximum and never
      // past the native 9 MiB ceiling. The bytes are peer-authored, so the honest description is
      // that another member's blob becomes readable by the webview through this call. What bounds
      // it is the address rather than any filter on the content: storage verifies the CID, the
      // responder signed a request-bound response, exactly one known peer is asked, and a refusal
      // is never retried against a second provider. Callers still require the exact declared
      // length and validate their own format before rendering, because a matching CID says who
      // could not have altered the bytes, not what they mean.
      "request_blob_bounded",
    ],
  },
  authenticated_content_writes: {
    boundary: "Member/content mutations through the actor; validate sizes, ids and wire-safe fields natively.",
    commands: [
      "open_channel", "set_native_server_profile", "set_profile", "repair_storage", "send_dm_invite",
      // The streamed upload replaces the old single-shot add_file: begin reserves a slot, each
      // push seals exactly one chunk into the vault, finish publishes the index entry, cancel
      // releases the reservation and collects whatever was sealed. Same authority as add_file
      // had, split so neither the webview nor the server actor is occupied for a whole file.
      "begin_file_upload", "push_file_chunk", "finish_file_upload", "cancel_file_upload",
      // A cancellable inline read registers under the unlocked-session gate; cancellation remains
      // callable while locking because it only destroys bounded operation authority and work.
      "begin_inline_download", "download_file",
      "send_call_signal", "dismiss_dm_request", "create_event",
      "apply_native_workspace_wiki", "save_native_workspace_wiki", "create_native_workspace_event", "apply_native_workspace_announcement", "delete_native_workspace_event", "save_wiki_page", "send_message", "edit_message", "delete_message", "toggle_reaction",
      // Saves the exact original chat token's negative terminal; never accepts a new mutation.
      "stop_durable_chat",
      // `jukebox_add_link` queues a video id rather than a content address. It has the same
      // authority as `jukebox_add` and reaches no network of its own: whether a listener ever
      // fetches what it names is that listener's decision, taken locally at play time.
      "set_channel_topic", "jukebox_add", "jukebox_add_link", "jukebox_remove",
      // The announcement feed's counterparts to the three above, and gated the same way. An edit
      // is author-only; a delete is the author's or a moderator's; a reaction is every member's,
      // because reading the feed is the one thing everyone does and reacting is how they answer.
      // Each is checked natively against the caller's own fingerprint and role, so the ⋯ menu the
      // webview draws narrows what is offered and never what is permitted. That check is only
      // worth anything if the id names one post, so an empty one is refused natively too: it is
      // what every post written before ids existed carries, which makes it an address for
      // whichever of them the feed happens to hold first rather than for one the caller chose.
      "edit_status", "delete_status", "toggle_status_reaction",
      // Studio document writes, through the same custody fence as the Studio reads and all of them
      // ordinary member authority: the actor requires that the caller is a current member with a
      // live signature key and that the channel exists, and nothing else. There is no role check
      // anywhere in the Studio path, which is worth saying plainly here, because `studio_apply_index`
      // carries the index operations and those include deleting and re-titling an object another
      // member created. What that costs the caller is a tombstone with their own id on it rather
      // than a silent removal: the projection keeps the evidence, so such a write is attributable
      // rather than prevented. Bodies are capped at 64 KiB natively and again at the protocol's
      // operation bound, ids must be exactly 32 lowercase hex characters, and the channel must be
      // canonical decimal, so an id or a channel is never a way to address something else.
      "studio_create", "studio_apply", "studio_apply_index",
      // Several Score edits in one actor visit. Each item is the same signed operation a lone
      // `studio_apply` would carry, with the same 64 KiB body cap, so the batch grants no authority
      // a sequence of single Applies lacks. Natively it is Score-only and bounded before any body is
      // decoded (1 to 64 items, 256 KiB of bodies, distinct nonces). It is not atomic: an item that
      // is refused names itself, and the items before it stay saved.
      "studio_apply_batch",
      // Manual local-draft lifecycle. Archive adds lossless local evidence; release and disposal
      // can destroy it only with exact typed identities/confirmation; copy apply is re-planned
      // against current source and destination bytes. None grants owner, receipt or handoff
      // authority, and every response remains fenced by the unlocked session/actor generation.
      "studio_overlay_archive", "studio_overlay_archive_release",
      "studio_overlay_copy_apply", "studio_overlay_dispose",
      // Preview-local Save persists only this device's Unconfirmed draft. It cannot create an
      // installed source, receipt or handoff and it rechecks membership, preview, basis and full
      // request identity at commit. Pending/busy retries resend the exact request.
      "studio_unconfirmed_overlay_save",
      // The bytes half of a flipnote frame. It validates the PIX grammar, then seals one immutable
      // blob into this device's persistent blob store and returns its address. It publishes no
      // frame, index entry or expiry, so a failed call can leave an orphan blob but can never
      // justify a reference to one. The blob does become servable to any member who learns the
      // CID, which is what makes this a write to shared state rather than a local cache fill. The
      // encoded input is refused on length before base64 allocates anything.
      "publish_pix",
      // Same immutable content-only boundary for complete, native-validated PIXA animations.
      // No export record or expiry is written; the real persistent blob CID follows promotion
      // and flush. Inline concurrency/cancellation and session/server fences remain in force.
      "publish_pixa",
      // Restoring historical Studio content is an ordinary save, not a privileged rewind. The
      // renderer names a retained snapshot and echoes preview's canonical body back; the actor
      // recomputes eligibility against the current projection, refuses when the expected
      // projection fingerprint no longer matches, and writes the result as a new edit authored by
      // the caller under a caller-supplied nonce. Re-previewing is a new decision and needs a new
      // nonce, so an exact retry is idempotent while a rewritten body is not a way to publish
      // history under someone else's authorship.
      "studio_recovery_apply",
      // Owner-only decision over the actual current receipt pair. Actor/store derive tenure,
      // signing and recovery under custody; scheduling never acknowledges completed repair.
      "studio_fault_repair",
      // Closing local-only draft Save derives the actual saved signed close under custody;
      // exact terminal retries precede current source/tenure/media admission. No shared Apply.
      "studio_closing_overlay_save",
      // The discoverability half of a restore, separately retryable because the save above can
      // land while this does not. It moves this device's Studio registry checkpoint pointer and
      // accepts no epoch from the webview: the actor chooses it, and refuses to rewind a pointer
      // onto a newer checkpoint.
      "studio_recovery_restore_pointer",
      // The one Studio command that destroys content. Acknowledging an eviction warning drops the
      // oldest retained snapshot and promotes the staged one, and what it drops is local: the
      // group holds no copy of an excluded version to fetch back. No role gates it, because
      // retention is this device's own. What gates it is exact agreement: the caller must name
      // both the oldest and the staged snapshot the warning showed, so an acknowledgement composed
      // from a stale listing refuses instead of evicting a version the user was never warned
      // about, and an exact retry of the acknowledgement they did see stays safe.
      "studio_recovery_acknowledge",
    ],
  },
  policy_controlled_writes: {
    boundary: "Role/author/policy-sensitive mutations; UI visibility is never authorization.",
    commands: [
      // `rename_server` is the LOCAL rail label and needs no role. `set_shared_server_name`
      // publishes the group's own name to every member and is owner/admin, enforced natively in
      // the same place the livery and icon are: the settings page only hides the control.
      "rename_server", "set_shared_server_name",
      // The server's upload cap. Owner/admin natively, and bounded natively at both ends: the
      // page cannot set it above the protocol ceiling by sending a larger number.
      "set_file_size_limit",
      "set_livery", "set_server_icon", "set_server_cursor", "set_server_banner", "set_member_badge",
      // Per-file local consent, reserved disk quota, full verification and native lock cancellation.
      // Forget only releases this device's separate copy; shared metadata grants no such authority.
      "keep_file", "request_kept_file", "set_kept_paused", "forget_kept_file", "retry_kept_file",
      // Private encrypted progress, independent of Keep; exact revision/grant CAS, no paths/keys.
      "set_private_download_paused", "retry_private_download", "cancel_private_download",
      // PR #56: this device's saved-files list. Forget drops one entry by its random ID (the file
      // is never touched); reset writes an empty list only while native reads the record as
      // damaged, never over a newer version's. Neither takes a path or reaches a file.
      "forget_saved_file", "reset_saved_files",
      // How many saved files the list remembers: clamped natively into 16 to 4096 whatever the
      // page sends, sealed per device. Lowering forgets the oldest entries (never a file), and a
      // preview (`apply: false`) changes nothing.
      "set_saved_files_limit",
      // This device's cache limit for one server: range-checked natively (1 GB to 1 TB or none),
      // sealed before the actor applies it. Never replicated; pins still protect Keep, Studio,
      // Downloads, own uploads and files in use whatever the page sends.
      "set_cache_limit",
      "delete_file", "set_file_expiry", "delete_event", "set_wiki_format", "delete_wiki_page",
      "rename_wiki_page", "set_wiki_review_days", "approve_wiki_edit", "reject_wiki_edit",
      "restore_wiki_page", "warn_message", "create_kick_case", "cast_kick_vote",
      "resolve_kick_case", "set_pin",
      // Pinning an announcement is `set_pin` for the other feed, and owner/admin exactly as that
      // one is. The policy write is the sharper of the two: it decides who may post to the feed
      // at all, for every member of the server, so it is owner/admin natively and the chip that
      // toggles it is drawn from the same role read rather than from the policy it is changing.
      "set_status_pin", "set_status_policy",
      // Posting an announcement sits with the pair above rather than with ordinary content writes,
      // because it is not a mutation every member may make. It is owner/admin unless
      // `set_status_policy` has opened this server's feed, so what it costs is decided by a role
      // and a policy read natively; the composer the webview draws only narrows what is offered.
      "post_status",
    ],
  },
  media_key_material: {
    boundary: "Call signalling/key material exposed to the trusted webview only for the active server.",
    commands: ["call_media_key", "native_voice_call"],
  },
  router_boundary: {
    boundary: "Best-effort router port mappings for the active call's media sockets; exact caller-named ports, bounded leases, no other router state.",
    commands: [
      "map_call_port", "unmap_call_port",
      // Reads this machine's own LAN address, so the webview can recognise the ICE host
      // candidates it gathered on virtual adapters (VirtualBox, WSL, Hyper-V) and stop sending
      // peers addresses none of them can reach. Discloses nothing new: the same address is
      // already inside every host candidate the call plane signals, and the page is the one
      // that gathered it. Takes no argument and touches no other network state.
      "default_route_address",
    ],
  },
  mesh_repair_boundary: {
    boundary: "User-triggered member-route retry and out-of-band recovery; current-roster signatures, canonical routes and shared endpoint/process budgets remain authoritative.",
    commands: [
      // The webview supplies only the registered server id. The actor selects current signed
      // records and cannot be made to dial a caller-supplied address, peer id or descriptor.
      "manual_fallback_redial",
      // Mint exposes this device's bounded direct listener candidates in a short-lived signed code.
      // Apply accepts an untrusted pasted string, but it cannot admit membership: the native actor
      // verifies group/device/transport binding, current roster membership, expiry and address
      // grammar before a bounded dial, then Noise authentication remains the connection boundary.
      "mint_member_recovery", "apply_member_recovery",
    ],
  },
  device_pairing: {
    boundary: "Single-use, SAS-confirmed, passphrase-sealed device grant ceremony.",
    commands: [
      "pairing_begin", "pairing_read", "pairing_mint", "pairing_decline", "pairing_open", "pairing_join",
    ],
  },
  operating_system_boundary: {
    boundary: "URLs and files cross into the OS; exact allowlists, bounds and non-shell launch/write paths required.",
    commands: [
      "open_issue_url", "open_public_diagnostics_issue", "open_external_url", "save_and_open_space_guide", "save_space_layout",
      // Sheet-music export: frontend-rendered SVG only (name shape + document prefix pinned
      // native-side), so peer bytes can never ride it into Downloads.
      "save_jam_sheet",
      // Local visual-only GIF from a fully validated PIXA container, never raw arbitrary bytes.
      // One raster at a time, bounded output, fixed safe Downloads name, and exact unlocked
      // session/server incarnation rechecked after worker completion through save and reveal.
      "export_studio_gif",
      // Atomic public-diagnostics launcher. It accepts no report/title/URL payload: native code
      // reads the bounded ring, renders the typed allowlist, constructs the exact fixed tracker URL
      // and launches it. Only the exact full publication envelope is returned for clipboard fallback
      // when the URL needs a bounded excerpt.
      // Writes a shared file to Downloads by streaming it from the actor: the name is sanitized
      // native-side and the reserved path is the only thing that reaches the webview. Its
      // `saveAs` flag makes native open the OS "Save as" dialog itself; no path, folder or name
      // ever comes from the renderer (its signature is pinned by a test).
      "save_group_file",
      // Show a Saved row's file in the system file manager, selected (never opened or run),
      // after the same bounded read-only identity check as `check_saved_download`. It takes only
      // the Download ID and revision; the path stays native and only fixed refusals come back.
      "reveal_saved_download",
      // PR #56: the same for a saved-files list entry, by its random entry ID only.
      "reveal_saved_file",
    ],
  },
} as const;

export const REVIEWED_TAURI_COMMANDS = Object.freeze(
  Object.values(TAURI_COMMAND_GROUPS).flatMap((group) => group.commands),
);
