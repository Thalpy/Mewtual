# Mewtual; Interfaces & Hooks Schema

## Chat V2 communications

The optional `relay` setting of a local `found_server` request may name a
TCP peer as `/dns4/relay.example/tcp/443/p2p/<peer-id>`. The `dns` and `dns6`
forms are also accepted. A malformed address or unsupported named route is
omitted with a generic log warning. The sealed request and retry identity
still include the original setting. A successful creation proves no relay
reservation or connection. These named-route restrictions do not change
legacy non-DNS input. A parsed literal address, including a bare TCP socket
without a pinned peer, still goes through the existing bootstrap dialer.
Only use trusted operator settings.

For the `received-archive-index` reply to `get_message_page`, optional
`atCapacity: true` means the checked archive reached its record or byte cap.
Only an available archive can report it. Omitting the field preserves the
ordinary reply shape and makes no promise that the next append will fit.
An unsettled live projection can trigger an index-only check, at most once
in 15 seconds on the current page. This check does not advance the cursor.

The desktop recognizes three exact local save refusals for pending Create,
Edit and Delete requests. They leave the original retry token in place.

| Native refusal | Composer meaning |
| --- | --- |
| Chat is busy. Retry with the same message. | Temporary contention |
| The local outbox has reached a storage or queue limit. | Local capacity |
| The local chat store is unavailable. | Unavailable local store |

Neither a refusal nor an ambiguous IPC outcome establishes peer availability.
These notices are ephemeral. The exact save receipt still controls success.

## Native server profiles

The main window opens the selected server’s profile editor from its sidebar avatar.
Both commands take the mounted server and expected context. `get_native_server_profile`
returns an admission-to-version map, or the current signed profile for one admission.
`set_native_server_profile` takes only presentation fields and returns the durable
local record. The selected device supplies the author. A received ordinary chat
projection may include `author_admission` alongside its full signer. Reviewed
history and older projections can omit it.

## Desktop V2 settings and notification hints

The unlocked native roster includes `ownSigner`, the local admission's public
Ed25519 key. Its derived device ID remains the roster identity. A direct
accepted Create can emit `chat-v2-live-create` to the main window with the
same server, channel, context and action fields as a cache invalidation.
The UI queues a bounded set of live hints and re-reads the guarded projection
before choosing a local notification tone. An enabled mention or reply takes
priority over ordinary traffic in the same sound window. This event carries
no plaintext and records no delivery acknowledgement.

## Native V2 member introductions

The native desktop negotiates `/mewtual/member-introductions/1` on an existing
Noise connection to the founder or another verified group member. One bounded
request offers the sender's own public TCP endpoint and asks for one more
member's endpoint. Each end checks the exact membership head, MLS epoch, signed
member contact and Noise identity. An active router mapping supplies its actual
external port. Upgrading one client leaves older clients' document and chat
protocols usable.

IPv4 local discovery uses encrypted fixed-size datagrams on administratively
scoped multicast group `239.255.77.86`, UDP port `45986`, TTL 1. Group members
with a private or loopback TCP listener can discover each other at the same
membership head even after a cold start. Two fresh unicast challenges bind the
source socket before a TCP attempt. Neither discovery path exposes a renderer
command. The native debug log records connection attempts.

## V2 direct Join

A verified `preview_invite` response carries the native vault's decimal
`join_generation`. The desktop echoes it as `expectedJoinGeneration` on
`join_server`. An invocation for a different generation is refused before
work is scheduled. Older six-field callers keep their original contract.

For a generation-bound call, `Chat is busy preparing to join.` means local
admission returned before any worker, disk write or dial. The form can retry
the same confirmed request. Other errors retain their usual meaning, including
Busy returned after work started.

## V2 message delivery marks

An individual `get_message_page` request with `ownAction` can request
`presentation: "confirmed-copies"`. When a verified holder returned the selected
revision, `item.holders` lists its admission as lowercase hex. The field is
omitted for empty evidence and older request shapes. Ordinary replies independently
identify their parent and signing admission. The UI counts the union against the
current roster. A scoped `chat-v2-received` notice makes the UI reselect the
affected message. Its event payload cannot itself credit a peer.

The author-copy peer request uses the member dependency transport's optional
inventory slot. Its two wire tags, exporter domains and exact request digest
are separate from both ancestry fetches and archive relay. The encrypted query
names only one outgoing ActionId. The authenticated holder can return that
requester's exact ordinary Create or Edit. Both roles use the original Discovery
grant and Noise connection. An empty response backs off from 15 seconds and an
unsupported request from 30 seconds, up to 15 minutes. A fresh revision, a new
authenticated connection or a specific new archive offer can be checked sooner.
Unsupported peers simply leave the mark unconfirmed.

## V2 workspace surfaces

The original Files, Announcements, Wiki, Events, Studio and Transfers panes select
the native group using the server number and its opaque `expectedContext`.
Document commands accept the original page, announcement, calendar and file-index
schemas. Writes with request tokens retain the same token across retries. Accepted
persisted revisions invalidate only the matching workspace and document. The visible
pane coalesces refreshes during catch-up. Opening another pane reads its current
durable projection.
The Events pane accepts a member's create and delete commands on the selected
group. Two directly connected members can exchange those events while the
founder is offline. Removing an event applies to the creations visible to its
author at the time of deletion. A native delete carries the rendered `id` and
`version`. If that version changed, the pane refreshes and preserves the new
row. The creating admission can delete its own
portable events. Older local-only member events keep their local delete action.

The V2 noticeboard returns `postingGrant` for an open board. A member composer captures that grant when typing begins. A member post sends it with its original request token. Edit and delete send `expectedTarget` from the row originally selected. A member's text submitted after its grant or edit target has changed is saved locally as `privateDraft`. A previously shared creation missed by closure returns as `withdrawn` only to its creating admission. Other readers see the shared feed. The returned `mine` flag accounts for the original admission on portable rows.

A V2 announcement row includes its opaque post-object `target`. Reaction writes capture
that value as `expectedTarget`, together with the post ID, emoji, desired state and original
request token. If the post was replaced before the click was saved, the feed refreshes.
Earlier four-field callers keep their local member operation. They cannot supersede a
conflicting portable reaction or publish an unbound click to other members.

Wiki management requests use `apply_native_workspace_wiki` with the original
context, edit and retry token. Structural changes name the page and its opaque
target from the rendered Wiki snapshot. The signed receipt retains the original
direct-save or review outcome across replays, decisions and expiry.
A rename can also request `returnRenameTarget: true`. Its reply includes `proposed`
and the destination Text object's `target` from the signed rename change. Replay
returns that same target after deletion or replacement. Other callers keep the
original boolean reply.
Body saves use the same selection rule. The editor sends a page target or an
explicit null when creating a page. Its signed receipt returns the original
proposal disposition and committed page target. Queued edits to that draft
inherit the identity acknowledged for the first save. A replacement page
cannot inherit pending edits even if it has the same name and content.

File previews and Downloads can supply the selected row's 32-byte `manifestVersion`.
Native verifies it against a current group-attested listing with the requested CID.
Legacy CID-only references continue to require compatible MIME and chunk layouts.
An offline member Wiki proposal uses the largest safe JavaScript integer as its
waiting deadline until the selected group founder timestamps the proposal. The
review pane displays "Awaiting review" during that interval.

Studio accepts the original `studio_list`, `studio_read`, `studio_create`,
`studio_apply`, `studio_apply_batch` and `studio_apply_index` arguments. Native
requests add `expectedContext` and must name the selected channel. The original
`publish_pix`, `publish_pixa` and `request_blob_bounded` commands take that
same context and channel on V2. A successful local publication returns the
verified content ID and byte count. A document edit separately saves its signed
reference. A local save reports local publication.

Connected Studio request kind 36 also carries a separately tagged, one-shot PIX
query. Its authenticated request binds the group, channel, document incarnation,
frame, selected operation, CID and exact byte count. A capable holder returns
the verified PIX bytes or an empty authenticated answer. Ordinary metadata
pages retain their original format and request and reply keys. Older peers
continue exchanging metadata. The mounted drawing calls
`watch_native_studio_pixels(server, expectedContext, channel, object, visit, active)`
with a fresh 16-byte visit token. Only that visit may clear the current selection.
Closing the editor cancels its pending media work, including while Studio's storage
worker is busy. The ordinary bounded blob command reads the installed pixels.

A V2 file upload receives an opaque token at Begin. Chunk requests retain its
original server, vault, admission and declared size. Finish verifies the full
plaintext CID and publishes the original attested file manifest. The Files view
distinguishes a known listing from locally held chunks. Save and Save as verify
the selected manifest through publication of the completed external file. The
Transfers pane projects local saved records without grant or filesystem paths.
Clear accepts the original context and entry ID, rereads the private list, and
removes only that record. Repeating Clear succeeds and the exported file stays on disk.
Joined members fetch missing chunks on demand from the founder or a connected member with a current, signed Discovery grant. Each chunk starts on one holder and all of its pages use the same connection and admission. A retry with another holder restarts that chunk at byte zero.
Connected request kind 35 selects an exact signed manifest, chunk and byte offset. An
older peer can decline this optional request. A compact request (at most 512 bytes)
receives up to 256 KiB of ciphertext plus authenticated framing. Only verified local
chunks count towards the presence shown in Properties. Listing edits include the
manifest version. Editing an expiry also selects the stable row ID so aliases can
have independent expiry dates.

The optional literal `resumeOnly: true` on `remove_native_chat_member`
requests continuation of the reopened founder's already entered removal for
the exact `expectedAdmission`. A warm row, a different admission or a completed
operation refuses. Omitting the field preserves the confirmed removal command.
The desktop re-reads the roster after a lost reply and checks pending work
even when the members sidebar is closed. The founder also invalidates the
roster after a verified Join could have changed membership, including when the
requester disconnects before receiving its Welcome.

An exact native `receivedAction` or `archivedAction` read may request
`presentation: true`. A visible message then includes the original Create's
signing key, unsigned decimal millisecond timestamp and nullable reply ID in
`item.presentation`. A caller can instead request `presentation: "signed-reply"`
to receive the optional `reply_admission` alongside those fields. Only a
visible, ordinarily authorized signed Create with a reply parent supplies
that admission. Archives exposing a review-only projection omit it. The timestamp orders the chat display. Native selection
and authorization continue to determine which body can be shown. Suppressed
messages return a null item. Omitting the option preserves the original IPC schema.

The encrypted desktop UI state saves a Create request and removes its original
draft in the same write if the input revision still matches. Retrying that
token after restart leaves the currently saved draft intact. Older v4 journals
can contain a pending request and a draft with identical text. Their history
does not identify the press that produced the draft, so the client preserves it.

In the selected native Chat V2 mode, the locked main window can open an
already departed vault using its passphrase and the exact native Lock
generation. The reply reports whether that vault can show founder audit.
The founder can page through the selected message originals and revisions.
An ordinary member can open the closed-conversation view. Their encrypted
history stays on disk, and the app tells them before leaving that they lose
in-app access to it. When the roster is unavailable, the confirmation states
that only founders can reopen messages after leaving.

`leave_native_chat_server` admits up to four IPC observers, including retries
of the same departure. Additional observers receive Busy. Lock retires the
original UI observer and waits separately for any already admitted departure.
The archive uses the same bounded audit-page schema as the active founder
view, with no server ID or filesystem path supplied by the renderer.
Opening the archive leaves the ordinary vault session locked. Lock and
window close release the viewer and wait for its older file work. After
a lost Open reply, a fresh Lock and passphrase can open a new viewer.

Native Chat V2 Found reports the one-server limit when the selected
registry has allocated its founder slot to another request. The slot
can hold an existing founder or a setup in progress. The original
request keeps its retry path. The check runs before writing a new
Pending row or network file.
Native Chat V2 Join reports an existing founder when the authenticated
registry already contains a native founder birth. It checks the original
vault and UI generation at reply. This refusal precedes the saved Join
request and any connection attempt. Both roles still use a single-scope
archive and moderation layout.
The first native Join can repeat the same covered request after a lower
timeout on the original connection. The first two submissions share one
20-second receive window after connection approval. If the repeat ends
at or after that cutoff, a lower terminal result can authorize one final
send of the same signed request. That send and its reply must fit within
30 seconds of the original receive start. Earlier replies expire with
their phase. Closing the original UI, vault or connection ends all work.
Direct Join and same-device Rejoin use one submission.

A completed native Remove keeps its selected result while waiting up to
two seconds for the original UI to receive it. The row and key guards
are released before it waits. If the confirmation expires, the original
UI can refresh the member list to see the saved removal.

The member list and Held posts check use the same two-second reply
wait. The member list reflects the verified prefix read by that command.
The Held posts reply reports the completed check. Waiting to show it
issues no new requests and leaves the check's work deadline in place.

A governing poll can receive no reply when the original warm runtime
has no installed Head. After admitting the row, the native worker can
omit blocking response work for that state. An omission provides no
evidence about the presence of a successor.

An admitted Share contact command retries pre-sign Busy for up to five
seconds from the first refusal. Each retry joins the ordinary row queue
with the original UI and selected row. Once signing starts, the command
uses its result and returns the checked signed snapshot. Lock can retire
a pending retry or the final reply.

The opt-in RangesV2 removed-review provider uses the existing wire purposes
and messages. Only the original pinned founder on its current authenticated
connection can request an exact old Admission/selected Remove. A provider
offer is mandatory even for an empty page; at most eight raw Admission rows
are examined per charge. Only exact signed Creates passing the current
frozen-delegation check are offered. V2 retains the current and previous
exact offers; older tokens refuse. Lost replies retry the same retained IDs,
offer and continuation. A changed selected-read revision, including some
uncertain/no-op writes, refuses the checkpoint and needs a fresh Start.
The legacy ID8/ID13-v1 catalogue and its older-offer behavior are unchanged.
This interface grants no ordinary projection or decision authority and is
under focused validation with Chat V2 still disabled.

Native Chat V2 selected-message reads accept a Create ID and resolve its
complete current archive snapshot. The body is withheld if the snapshot
is incomplete, damaged or stale. Temporary resource pressure can be
retried. Audit and discovery continuations remain paged.
If selected ordinary history establishes an exact miss, a joined lookup
can read the same Create ID from a covered approval receipt. The native
reply uses the same message schema. The approval lookup also requires
the correct channel and the still-selected receipt and governing history.
Ordinary archive pages still enumerate their own selected operations.

Chat V2 history discovery uses the existing connected dependency class with
its own authenticated page format. The joined-source methods prepare a page
request, open its exact response, and fetch an offered ID on the same lease.
Governing catch-up captures a separate typed kind-33 exchange with one
outbound slot per native mesh. The exchange keeps the original peer
connection generation and cancellation custody through lower retirement.
The desktop waits for the existing ten-second transport bound. Dropping
its waiter earlier would leave paid network and responder work outstanding.
Exact history, history inventory and discovery each keep their own slot.
For a history inventory page the desktop also waits for the original
exchange up to the existing ten-second transport bound.
Passive discovery waits for its original exchange within that same
transport bound. Its row is available to other work during the wait.
An exact history request also observes that bound within its entry
deadline. A timely paid reply keeps one fixed local replay deadline
from receipt, capped by the existing deadline of any active ancestry walk.
Pages expose at most eight IDs and keep a fixed provider-local end per sweep.
The original founder uses these same pages once the requester proves its
current Admission and actual Noise peer in the signed Discovery exchange.
The founder answers using its original native MemberContact key cut. The
original warm host can defer Discovery until its governing Head installs
and its member lane binds an outbox or shares a contact in that UI
session. The invite-route grant applies to the founder's clean own
outbox. The joined row
needs the pinned founder peer and Admission and keeps the grant separate
from its archive, governing and review approvals. After all connections
to the peer are lost, a new authenticated discovery proof is required.
The existing `chat-v2-received` notice invalidates that target after recovery.
The joined `receivedAction` read keeps its schema and uses a guarded archive
projection before falling back to the live ledger.
Joined and founder archive selection require the exact signed ancestry
to be durable. They look in the selected shared archive before using the
own outbox for eligible current-member ancestors. A retired ancestor
requires its exact local selected original and the same verifier's
frozen Admission. A missing original defers the selection. An ancestry
read never settles an unfinished archive write.
Local archive display also rechecks originals against the exact Admission
from a selected Remove. It keeps the existing visibility and provisional
certainty across removal. The same check applies after reopening the vault.
The display view supplies no signing plan or wire authorization. An exact
target read must include every selected revision within its current bound
before it can display text.
An exact archive fetch uses separate request and reply domains on that
connected dependency class. The holder and requester must both retain
current contact approval. The reply carries the selected signed original
and its author Admission. The own-outbox page and fetch contracts are
unchanged.
Archive pages use separate authenticated request and reply domains. They
carry sorted ActionIds and an opaque continuation pinned to the original
approved connection and scope. Page-derived exact requests keep that
connection and approval. The native worker schedules both sweep types.
A founder can request ordinary archive pages from a current connected
holder that it verified through signed Discovery. The holder must
independently approve the founder's contact. Each request rechecks the
original grant. The founder uses the same signed-original and durable
ancestry checks when selecting recovered history. Its optional
requests use the existing history inventory slot. Each paid reply
retains its wire-receipt deadline across local turns. The founder
keeps at most two open sweeps and gives each page bounded local work.
An aging cursor gets its turn ahead of work that could let it expire.
Expired cursors release their slots and recovery checks that holder again.
The opt-in indexed backing drafts the same wire pages directly from its exact
selected root, retaining only current and previous offers per peer. A sweep
can advance on a newer Head of the same owner after verifying both of its
original locator bounds. Records inserted behind the cursor or above the
original cutoff appear on a later sweep. Retries of a retained continuation
return the same IDs and token after rechecking the exact locators and author
delegation. ID8, known-ID fetch and the separate capped removed-review
catalogue keep their existing contracts.
An archive stage can issue an opaque missing-parent ticket after an exact
local miss. Only its original page can use the ticket. The worker drops
the original stage before requesting the parent and compares the child's
signed bytes and Admission before retrying it.

The founder can read selected received history through `get_message_page`
with `auditAction` (null for Creates, or an exact Create ActionId),
`auditAfter` (null or an ActionId) and a limit of 1 to 8. The request uses
the same exact server, channel and native context as other history reads.
It returns the full signed device identity, stored Admission, original
digest, parents and operation body. `items: null` means the archive is
unavailable. ActionId cursors order each captured page independently of
device timestamps. Refresh from the first page to include records whose
IDs precede an earlier cursor.

The same command offers a separate founder-held page using `heldAfter`
(null for the first window) and a limit of 1 to 2. It returns the exact
signed Create's display fields and Remove coordinates. `items: null`
means storage is unavailable, and `unavailable` counts gaps in the
window. A page may advance beyond a damaged record. A 32-byte
continuation token expires five minutes after publication and binds
the original session, row, channel and audit revision. The renderer
restarts at the first window when a continuation becomes stale.

The original joined source can request a signed review header by group
sequence, or a covered approval by sequence, signed entry ID and channel.
This uses the original invite founder's current authenticated connection.
The founder independently checks the requester's current signed member
contact. Header reads use the inventory scheduling slot. The approval
response carries the exact signed post and frozen Remove coordinates.
An empty reply gives no durable conclusion about the stream. The joined
worker uses the selected journal's next ordinal and may recheck its tip.
It uses the already installed original founder route and retains no row
permit across the network wait. Header coverage sends no renderer notice.
An approval body still needs a separate exact request.

The founder-only held-post storage entry accepts an exact original,
the current verifier's removed-Create evidence and its host scope.
It returns the same retained case for a verified semantic retry.
An original already selected in ordinary history produces no hold.
A damaged or unavailable ordinary archive leaves the attempt unresolved.
The main-window command `check_native_chat_removed_posts` uses the
exact `server`, `expectedContext`, `expectedAdmission` and signed
`contact`. The channel comes from the captured native row. It needs
the original warm or recovered founder with an installed governing Head
and an already connected signed contact from the current prefix.
It returns `held`, `alreadyInHistory`,
`unavailable` and `complete` for this bounded device check. Counts of
verified outcomes are unique within a check. Completion covers the
holder's offered pages in the original 60-second invocation. The held
count can include a case already selected. No post text or history
receipt is returned. One independent slot bounds these checks without
occupying the ordinary send or unlock slot during transport waits.
The founder's selected roster includes up to 64 `reviewRemovals`
with the exact `admission`, decimal-string removal `epoch` and
the same short `fingerprint` used in the current member list.
The Held posts view uses these choices for an explicit check of a
connected device. It refreshes the local held window after a partial
or uncertain check. Joined and pending-removal rosters list no choices.

Cold founder invitation issuance can report that the native registry is
busy. Retrying the same row at that parent uses the original journal and
any already covered signature. An epoch-zero founder uses the same
invite journal as the original warm founder. An incomplete or unreadable
journal still refuses issuance. The first Join uses the existing signed
request and first Welcome format over the reserved native connection.
An interrupted selection can finish with the exact saved request and
return the original Welcome.

Joined contact consent is optional on the native connect command. The
original four-field request connects once. An explicit `remember` boolean
can add a bounded, encrypted native approval. `forget_native_chat_contacts`
uses the same server and exact context and clears remembered approvals for
that row.
[Request and cursor contract](communication-recovery/CHAT-V2-ORDINARY-MEMBER-PATH.md#discovering-missed-originals-from-a-joined-member).

16 November Score/voice integration candidate: this branch combines the reviewed
Score and voice admission history with the newer Chat/security and Studio save
baseline. The entries below retain each branch's evidence; they do not establish
fresh combined acceptance. Both V2 switches remain disabled. Combined focused and
full CI checks are pending, and physical two-computer audio/network acceptance
remains open.


`SeededProtocolRng` bridges the upstream AutoNAT rand-core0.10 seed/fork API.
The ordinary application RNG seam remains unchanged; child forks advance the
parent and do not clone state. Security runners use their own bounded exact-test
guard, independent of unfinished native/Chat V2 modules.
[Contract and pending checks](communication-recovery/MAIN-SECURITY-PREREQUISITE.md).

The stage-lifetime continuation distinguishes actual admitted SDK work from
closed cached DATA. `finish_admitted_add_data_native` needs the original real
AddSdk End; closed retirement proves Cell completion, permanently blocks SDK
continuation and returns cut metadata/Ends for outside-writer disposal.
Fresh-stage cuts require exact source/purpose, never-entered/current admission
and retained eligibility. Only an actual returned local refusal before a
primitive may permit reauthorization; unknown native/key entry stays terminal.
Root still must supply new saved-intent/current authorization and its original
Runtime cleanup before counter waiting. No production caller is added here.
[Contract](communication-recovery/CHAT-V2-FOUNDER-GOVERNED-RUNTIME.md).

The library governed Add request now freezes authenticated Invite/JoinRequest
and bounded exact package bytes before native SDK entry. First execution uses
the original retained Clock; exact retries reuse that admitted time and the
same candidate. Routing plaintext binds original L0/policy and the signed
request, and seals under the real merged candidate's epoch key with the same
retained RNG. This supplies no Root invitation/nonce authorization, covering
save, joined Source or production installation.
[Exact framing and ownership](communication-recovery/CHAT-V2-FOUNDER-GOVERNED-RUNTIME.md).

The constructor-selected governed-native Current group guard rechecks actual
mounted4 via `validate_mounted_governance_layout_under_archive_root`, borrowing
its SAME held Root before final pin/directory/Source negatives. This preserves
the original marker identity/content and lock order without creating Source4
or Add authority. [Contract and evidence](communication-recovery/CHAT-V2-FOUNDER-GOVERNED-RUNTIME.md).

The library-only `PreparedV2FounderGovernanceNode` keeps one whole original warm
node and private Add candidate. All three native cuts bind one retained source;
actual End custody follows the candidate through cleanup. There is no public
production install, Root covering receipt or native dispatcher. Existing
genesis checks remain strict. [Contract and integration requirements](communication-recovery/CHAT-V2-FOUNDER-GOVERNED-RUNTIME.md).

Its Welcome signature uses separate purpose slot7. The spec/preimage derive
only from that pending request, actual Cell and materialized Add. Core's pure
unsigned encoder grants no signing permission. Raw64 is cached at the bounded
native primitive; materialization/retries use it without another key call.
Root covering intent/final response release remain unimplemented.

`NativeTextVaultUpgrade::prepare_governance` consumes only its private,
unexposed Selected3 owner. The resulting `NativeTextGovernanceUpgrade` retains
the original UI/source/native close owners through declaration4 and its final
consuming proof; an arbitrary empty facade cannot enter this path.
`NativeTextGovernedStorage::open` explicitly selects combined4/5/native3 cold
metadata handling and exposes only a row count. It supplies no signer, Source,
SDK, native-command admission or cold operational facade. Ordinary native3
and standard governance openers retain their stricter, separate grammars.
[Recovery and ownership contract](communication-recovery/CHAT-V2-GOVERNED-NATIVE-STORAGE.md).

`PreparedTextCurrentAdd::prepare_install_into` keeps exclusive original receiver
and candidate-slot loans after full SDK preflight. `install` only swaps whole
halves and returns opaque retired custody; caller must dispose outside writers.
This library API grants no Source, native or covering-save authority.
[Contract](communication-recovery/CHAT-V2-ADD-OWNERSHIP.md).

Core now has independent V2 invite/request/Welcome binding DATA codecs under
validation. They separate wire-KP/reference/credential and public-plan/sealed-
transfer domains, and bind Welcome to the actual signed Add issuer. They create
no pin, prefix selection, SDK outcome, native or Source authority and have no
registered consumer. [Contract and pending evidence](communication-recovery/CHAT-V2-JOIN-BINDINGS.md).

Native unlock/resume has a closed `text-v2` envelope even for zero rows; Legacy
keeps its existing array. Native save receipts now encode u64 ordinals as
decimal strings. The App seals critical4 native intents before dispatch and
uses separate bounded own-original history. No DTO grants native authority.
[Session/UI contract and limitations](communication-recovery/CHAT-V2-NATIVE-SESSION.md).

Critical UI continuity4 retains native32-byte retry requests separately from
Legacy pending sends. Unknown native entries refuse the whole envelope;
the format never grants signing authority. Paired validation is in progress.
[Contract](communication-recovery/CHAT-V2-NATIVE-CONTINUITY.md).

Native `get_message_page` now has a distinct own-saved-originals response. Its
u64 cursors are decimal strings; channel filtering never changes the underlying
context-wide continuation. Actual installed-object checks gate final replies.
The `latest: true` request carries only server, channel, expectedContext and
limit alongside that flag. It serves the final 1–8 ordinals at the selected
end through the same response contract. Range reads carry the existing
exclusive end to page backward or forward. Own-original bodies still need a
selected-revision read for display.
[Contract and pending validation](communication-recovery/CHAT-V2-NATIVE-HISTORY.md).

The disabled native founder route takes a stable 32-byte request ID; plain send
takes a stable 32-byte retry token plus exact context/channel/body. These differ
from Legacy's retry grammar and cannot silently fall through to its actor.
Actual native row/mount/generation/full-account checks authorize final local
save; the returned context is only correlation DATA. Whole-close keeps native
rows until original Source/SDK/physical drainage completes outside native guards.
[Contract and pending validation](communication-recovery/CHAT-V2-NATIVE-DISPATCH.md).

`NativeChatSourceOwner::close_handle` issues only the original negative counter
fence. Root's paid runtime selection exposes `close_original_cached`; it performs
no IO, allocation, wait or notification and confers no positive authority.
Actual owner retirement and key/SDK/TCP drainage remain separate.
[Native dispatch work](communication-recovery/CHAT-V2-NATIVE-DISPATCH.md).

Native text operations provide a paid weak original-runtime association from
the actual retained stored founder, plus original member prepare/final-admit
wrappers. An admitted save owns native custody before its runtime restoration
tail; erased custody boxes authenticate nothing. Row IDs and recovered DATA
supply no owner. Bounded stored-original pages include the settled prefix and
retain an exclusive end ordinal across continuations. Host preparation may
initialize/recover its exact context; the engine read itself never writes.
The actual native factory and real TextV2 row installation remain in progress.
[Contract](communication-recovery/CHAT-V2-NATIVE-TEXT-OPERATIONS.md).

Native warm bootstrap now privately pairs its original facade and removable
Sources. Cached same-allocation comparison supports replacement refusal only.
Close composes actual bootstrap, Source/SDK/TCP and metadata/UI retirement;
native commands and Chat V2 remain disabled/incomplete.
[Contract and pending checks](communication-recovery/CHAT-V2-NATIVE-SOURCE-CONTROLLER.md).

Original metadata/authentication and UI-state work now have a distinct closed
drain under validation. Nine focused cases passed, including a post-CAS capture
wakeup race fixed after review. This is separate from Source/SDK/TCP and actual
facade disposal; native close integration and Chat V2 remain unfinished.
[Contract and pending checks](communication-recovery/CHAT-V2-NATIVE-WORK-DRAIN.md).

Native text creation and retirement now have owning two-phase work captures
under validation. Admitted preparations participate in original closure even
when no row exists. Ten new regressions and all 56 affected source tests passed;
the native controller/commands
and wider Chat V2 remain unfinished and disabled.
[Contract and pending checks](communication-recovery/CHAT-V2-NATIVE-SOURCE-CAPTURE.md).

Whole native text Source retirement is under validation. Cleanup now separates
original key work, whole SDK/body destruction and original TCP drainage, retaining
the same canonical evidence across lost workers. All 46 affected source tests
passed; adversarial review is clear. The native consumer and wider
Chat V2 remain unfinished and disabled.
[Contract and pending checks](communication-recovery/CHAT-V2-NATIVE-SOURCE-RETIREMENT.md).

Native text transport now retains actual TCP key-task custody through teardown.
The affected networking package passed 208 tests and strict Clippy; the Root
source/admission cohort passed 37 cases. Native commands, canonical
retirement, joined sources and Chat V2 acceptance remain unfinished and disabled.
[Scope and evidence](communication-recovery/CHAT-V2-NATIVE-TCP-LIFETIME.md).

Native text authoring is adding the original device/network/whole founder and
Native4 activation dependencies. The current source cohort passed 33 local
regressions; broader gates and the actual native command consumer remain open.
Chat V2 stays disabled and incomplete. [Scope and pending acceptance](communication-recovery/CHAT-V2-NATIVE-AUTHORING.md).

Native lock snapshots now have bounded synchronous DATA custody, original-mount
retry, exact close acknowledgements and response-bound warning receipts under
adversarial validation. Chat V2 stays off; operational text authoring and
acceptance remain unfinished. This continuation supersedes the older snapshot
status paragraphs below. [Contract and pending evidence](communication-recovery/CHAT-V2-NATIVE-UI-SNAPSHOTS.md).

## Prior disabled checkpoints (before lock-snapshot integration)

prepare_ui_state_for_original retains an opaque authenticated-mount check
through IO/publication. same_original compares the original Host allocation;
it grants no current UI or SDK authority.
[Contract and pending evidence](communication-recovery/CHAT-V2-NATIVE-UI-TARGET.md).

NativeUiStatePreparation is an infallible owning capture. Its Read/Saved results
retain original physical custody and unique credit through native publication;
no raw Store/Current or command authority escapes. Lock continuity remains open.
[Contract and pending evidence](communication-recovery/CHAT-V2-NATIVE-UI-STATE.md).

`prepare_native_authentication(credit)` now returns an infallible owning capture,
including Busy/closed/version2 refusals. Outside guards, verify validates the
original pool and secret, destroys whole physical work, and returns an opaque
non-Clone NativeTextVaultAuthenticationCheck. Its cached checks grant no authority.
[Capture and lifetime contract](communication-recovery/CHAT-V2-NATIVE-AUTH-CHECK.md).

`NativeTextUiRetirementDrain` is a non-cloneable negative-only observation of
one original fixed retirement batch. It grants no owner, key or reopen access.
Native installs it before publishing its coalesced task and requires CLOSED+zero
before failed-task recovery; current-Root probing follows every completion.
[Lifecycle contract](communication-recovery/CHAT-V2-NATIVE-UI-LIFECYCLE.md).

`NativeRegistryInstallation::prepare_fresh` is the distinct fresh-only owning
storage constructor. `NativeTextVaultUpgrade` consumes genuine index2 custody
through selected3; it supplies no raw Store/Current or Source/SDK extractor.
`prepare_native_authentication` captures one finite original physical/Host task
for blocking same-mounted-key verification and final negative checks. The actual
native consumer remains off and does not yet implement text authoring or UI
continuity. [Boundary](communication-recovery/CHAT-V2-NATIVE-WARM-FACTORY.md).

`catcoms_rt::SeededProtocolRng` bridges only the upstream seeded/forkable rand-core
0.10 protocol API. Production seeds it through the existing 0.6 OS seam; ordinary
application RNG interfaces remain unchanged. Debug is redacted and there is no
ambient Default or Clone. It grants no native, identity or signing authority.
[Migration and pending evidence](communication-recovery/NETWORK-SECURITY-MIGRATION.md).

The private normal3 `refresh_legacy_invite_data` method stores already-minted
active Legacy invite DATA. Its whole tagged request is retained in Rename's
original cell, using the same revision, physical custody and outgoing debt.
It provides no native command, minting or SDK authority.
[Contract and pending evidence](communication-recovery/CHAT-V2-NATIVE-INDEX3-INVITE.md).

The private index3 Store can capture one affine `MetadataWork` for its original
physical allocation. Fixed negative capture is atomic/Arc-only; actual count and
Rename still acquire the same cell and original claims. The capsule exposes no
raw Store/Current, full index, Source or SDK credential. Its last acknowledgement
releases its slot after physical destruction; completed debt keeps its separate
claim/session custody. Actual native retirement consumers remain unfinished.
[Private contract](communication-recovery/CHAT-V2-NATIVE-INDEX3-PHYSICAL-WORK.md).

Private `native_registry::lifecycle` now has a storage-only owning upgrade and
strict cold opener under validation. `PreparedUpgrade::admit` keeps the whole
original index2 allocation and issues both distinct claims under its catalog
mutex. `Upgrade` retains them through exact I/O and the concrete Current handoff;
post-installation refusal keeps the same installed handler and debt for retry.
Its opaque result exposes an exclusively borrowed row count, no raw Store,
native issuer, Source, SDK grant or generic publisher. Preparation still performs
no writes. Cold inspection retains the original selected files and required JOIN
catalog role through the common opener; first-torn cleanup leaving2 refuses the
strict3 open. The private normal3 metadata method retains one exact Rename in
a poisoned-on-unwind cell and returns finite completed debt whose last field
releases the claim after actual retirement. Cold normal3 recovery retains its
original IO evidence through exposure. This is under validation; actual native
consumers remain unfinished.
[Metadata/WAL contract](communication-recovery/CHAT-V2-NATIVE-INDEX3-WAL.md).
[Contract and remaining work](communication-recovery/CHAT-V2-NATIVE-INDEX3-DESIGN.md).

Warm saved-source SDK reopen has a distinct `NativeChatWarmSdkReopenCut` and
single-operation `NativeChatSdkRestoreEnds`. The private Root path requires
evidence borrowed from the real completed warm handoff and its exact paid read;
the corresponding Sync entry checks original negatives and enters immediately
before the actual SDK loader. Native callers cannot select library fallback.
The owning driver caches the returned seed with all fees before late checks.
This is epoch-zero warm reopen only; cold Current restore, background protocol
entry and the checked native factory remain separate unfinished consumers.

`NativeChatSourceOwner::close` is SC-only admission closure. Its preissued
`observe_retirement` is negative key-work state; consuming retire/Drop notify
outside guards, even after an idle pre-close. None proves durable Leave, worker
or SDK/physical teardown.

The opaque native index store now serializes concrete count/lookup projections
with its retained Pending transaction and outgoing-buffer retirement. No owned
index, raw Store/Current, generic publisher or SDK grant escapes. Completed
storage debt moves out for destruction after guards; exact cold recovery handles
poisoned warm custody. [Internal contract](communication-recovery/CHAT-V2-NATIVE-INDEX-CELL.md).

RT now separates infallible `prepare_session` capture from allocating/checking
`NativeChatUiSessionPreparation::finish` outside guards. The private Root kernel
consumes independently paid invocation metadata and canonicalizes generations.
Its fixed retirement result carries a batch only for Started; AlreadyRetiring
and KeyWorkDrained carry no temporary payment references. These are lifecycle
components, not a native command credential. [Contract](communication-recovery/CHAT-V2-NATIVE-UI-GENERATIONS.md).

The closed native key purposes and affine lifecycle owners are defined in
`catcoms-rt::native_chat_key`. Root privately carries NativeRequired through the
whole founder/member Host and accepts concrete prepared cuts. Cached Sync raw
remains DATA, requiring current Root/native checks. The checked native command
factory is unfinished. [Ordering and limits](communication-recovery/CHAT-V2-NATIVE-KEY-CUTS.md).

Net's `seeded_transport_identity_data(&[u8;32])` returns only bounded public
`SeededTransportIdentityData`: the full canonical Ed25519 protobuf public key,
canonical libp2p/Phase-0 IDs and a domain-separated full-key commitment. It uses
the actual transport key builder, starts no socket/task and grants no native or
SDK authority. The native reservation must still preserve its original seed and
compare the actual constructed Mesh owner before handing it to a founder.

`NativeIndexPolicy`, `NativeIndexUpgrade::{prepare,retry,into_index_store}` and
`NativeIndexStore::{open,row_count_data,lookup_creation_data}` are the distinct
namespace7/v2 storage APIs. The upgrade consumes a genuine opaque v1 G1 owner;
no Store/Current getter or generic row-publish API is exposed. Status is historical
DATA, never native/runtime authority. The actual native founder transaction consumer remains
unfinished. [Contract and validation](communication-recovery/CHAT-V2-NATIVE-INDEX2-STORAGE.md).
Its affine facade closes admission before releasing a private reference-counted
physical allocation. No public physical loan, raw Store or Current is exposed;
physical custody alone can finish retained index DATA, never issue new work.

Sync's `begin_owner_v2_founder_signing` and
`prepare_owner_v2_founder_retained(&mut RetainedFounderSigning)` retain separate
purpose/full-key/canonical-byte primitive results on the same original source.
Root owns that signer and its separate invoice in SourcePhase::Signing until a
complete FrozenFounder replaces it. The stateless API remains compatible; neither
API is native authorization. Future NativeRequired must use distinct concrete
Profile/Header cuts rather than either combined library method.

`NativeRegistryPolicy`, `NativeRegistryInstallation::{prepare,retry,into_native_registry}`
and `NativeRegistryStore::{open,row_count_data}` implement the private physical
namespace7 transaction described in the [installation contract](communication-recovery/CHAT-V2-NATIVE-REGISTRY-INSTALLATION.md).
Only that opaque opener installs the private paid handler; there is no public
Current-policy setter, raw Store/Current escape or native command credential.
Shared DATA reads serialize their single prepaid inventory. The declaration
installs only the exact migrated legacy rows; index-update/native backend admission
remain separate work. A DATA codec is never a native row producer.

`NativeRegistryPreparationPolicy` and `PreparedNativeRegistryMigration::open`
provide the non-writing startup preparation described in the
[native registry contract](communication-recovery/CHAT-V2-NATIVE-REGISTRY-PREPARATION.md).
The policy's independent full invoice precedes prerequisite opening. The opaque
product retains its original private mount and exact input/candidate ownership;
it exposes only historical row-count DATA and concrete original-input revalidation.
It grants no physical writer, namespace7 handler, native row, key or runtime.

The new `V2CurrentLayoutStore::prepare_fresh_v2_text_founder` consumes original
runtime inputs only through a closed owning producer. Its product retains the
whole Host and creator and exposes concrete member-save operations plus bounded
historical binding DATA. It supplies no native credential, row or cold owner.
The exact grammar/payment/refusal and reservation-bridge contract is in
[the fresh-founder driver](communication-recovery/CHAT-V2-FRESH-FOUNDER-DRIVER.md);
focused compilation and execution pass on Linux and Windows at6308c992.

## Governance capability (7 November; private metadata handler)

Critical namespace4/version1 is reserved for a distinct private governance layout.
Its immutable descriptor binds the same vault/root and a domain-separated digest
of the exact namespace3 descriptor. The declaration codec appends exactly
this entry to a whole-catalog successor, preserving every prior entry byte for byte.
Existing Current3/default readers refuse4 in either fixed catalog before settlement
or cleanup. A separate concrete private Current4 opener now declares and validates
that metadata, preserving all prior payloads and both complete catalog frames in
its recovery seed. Its25 current focused tests pass. It supplies historical DATA; a Source4
owner, governance request writer and effect authority remain separate unfinished
consumers. [Format and recovery boundary](communication-recovery/CHAT-V2-GOVERNANCE-CAPABILITY.md).

Declaration first syncs an owned empty legacy fixed stage and its parent before
new-only seed/marker outputs. Warm promotion owns no replacement-stage cleanup;
only a cold independently captured exact duplicate has that role. Actual older-
binary acceptance is the separate predecessor gate, not a modern-reader unit result.

## Joined-member source seams (12 November; authored, not executed, no consumer yet)

Agent C's narrow Core/Sync seams for the future joined (non-founder) V2 source. Nothing
consumes them yet. They add no wire or persistence format, and grant no membership, selection,
signing or save authority.

- **Core reads:** `ReplayMath::mls_epoch_data`, `V2AuthenticatedAdmission::is_open_data` and
  `V2OrdinarySigningPlan::require_open_data`. Each is a lock-free observation. The
  `V2HostSelectionExpectation` contract now names the private joined Root consumer and the
  facts it must establish first.
- **Join facts:** `ChannelSync::take_v2_joined_join_facts(&RegistrySyncInstance)` returns
  `(V2JoinFacts, V2JoinedSourceFence)` once, to the original invite-joined incarnation.
  - The facts are the consumed KP reference, credential digest, join epoch and post-Welcome
    authenticator, captured in `finish_join`.
  - They are never serialized. Founder, restored and companion-device nodes have none.
  - The take is mutually exclusive with the v1 `install_owner_direct_add_checkpoint`,
    whichever comes first.
- **`V2JoinedSourceFence`:**
  - Readers: `is_closed` (an atomic), `observe_data` and `transition_data`. Writers:
    `install_selected` (only a finalized node state) and `cancel` / `record_fork`. Checks:
    `require_authorized` and `admit_final` (`try_lock`; the returned custody is held while
    the save-source end is issued).
  - Every merge through `with_observed_mls_transition` / `_commit` / `_add` brackets the
    fence and records one finalized `V2AppliedTransition`: commit digest, epochs, post-merge
    authenticator, `DeviceId` delta and own-active.
  - A bytes-less change, a non-contiguous bracket or a ring overflow is a terminal
    `HistoryGap`.

[Design](communication-recovery/CHAT-V2-JOINED-SOURCE-COORDINATION.md).

## Ordinary-member signer (11 November; focused checks passed, inactive)

Store-private and inactive. `PreparedV2TextHost::retry_sign_member_request` authors one
`V2MemberSignRequest { token, channel, body, parents, dependencies }` as the founder acting
as an ordinary member and caches a `MemberSignedOriginal`; `take_member_signed_original`,
`restore_member_signed_original`, `finish_member_request_saved(token, receipt ActionId)`
(returns whether the saved original is the lent one), `abandon_member_request` and
`forget_lent_member_request` hand it to and from the member outbox. Parents are the
request's exact list (at most 64 entries as supplied, then sorted and deduped; a Create
names exactly its reply target); the composer must persist what it sent. Sync exposes
`V2MemberDraftInputs` and three seams on
both `UnboundV2GenesisNode` and `ChannelSync`; MLS exposes
`MlsDevice::sign_retained_ed25519_bounded`. No wire or persistence format changes.
[Contract](communication-recovery/CHAT-V2-ORDINARY-MEMBER-SIGNER.md).

## Critical namespace5: member outbox layout (11 November; focused storage tests passed)

Namespace5/version1 declares the ordinary-member outbox layout, independently of
governance4. Both declarations now insert one entry at its sorted position, so either
order works ([.., 3, 4, 5] in both cases) and existing ID4 declaration bytes are
unchanged. `V2MemberOutboxPolicy::new(pool, max_pending, max_live_bytes,
max_live_objects, max_contexts, persistent_capacity)` and
`V2CurrentLayoutPolicy::with_member_outbox(policy)` install the only handler that reads
ID5; every other opener refuses it and its fixed artifacts before cleanup. JOIN
re-encoders preserve ID5 exactly. The mount grants no member source, save or governance
authority. [Format and recovery](communication-recovery/CHAT-V2-MEMBER-OUTBOX.md).

## Member save (11 November; focused root cases passed, no native caller)

Public root API for the native consumer (no Tauri types in root):

All 18 Windows save cases pass after correcting the no-prepared-work refusal
mismatch. [Current evidence and incomplete native/restart boundaries](HANDOVER.md).

- `PreparedV2TextHost::prepare_member_save(layout, V2MemberSignRequest, &session, rng)`
  -> `Result<V2MemberSaveOutcome, V2MemberSaveRefusal>`. Phase 1, on the blocking pool
  WITHOUT the UI commit guard: lookup before signing, sign, preseal. `Saved { action,
  ordinal }` or `Ready`. `session` is a negative only.
- `PreparedV2TextHost::admit_member_save(layout, token, MemberSaveNativeAdmission)` ->
  `Result<MemberSaveJob, (MemberSaveNativeAdmission, V2MemberSaveRefusal)>`. Phase 2,
  under the UI commit guard: no IO, no wait, native authority checked last.
- `MemberSaveNativeAdmission::new(custody: impl Send + 'static, session)`: `custody` is
  the native checked custody (owned UI commit guard plus row/persistence custody), erased
  and dropped LAST after the job's IO; it is not authentication.
- `MemberSaveJob::run(self) -> MemberSaveJobReport { SavedLocal | Uncertain }`; `Send +
  'static`, moved into `spawn_blocking` with no await after admission. Dropping it unrun
  de-admits without IO.
- `V2MemberSignRequest` and `V2MemberDependency` are now public borrowed DATA.

`V2MemberSaveRefusal`: `Unavailable`, `Busy`, `Retained { token }` (another request's
original is retained for this context; resume that token), `Conflict` (including any
same-token retry with changed DATA), `Pressure`, `Signing`, `Unresolved`, `Incomplete`,
`Failed`, `Cancelled`, `Stale`; none means a write happened or "absent". `Retained` is
not terminal: while another token's original is retained, even an exact retry of an
already saved token reports it, so the composer resumes the named token first. The outbox
engine key is the vault database key (unchanged format). No wire or persistence format
changes. [Save path](communication-recovery/CHAT-V2-MEMBER-OUTBOX.md).

## Ordinary member outbox (8 November; storage-only)

`store::persistence::v2_member_outbox` is store-private and inactive. Its exclusive
owner exposes exact token lookup, prepaid append preparation, finite admitted
save/recovery and bounded debt/checkpoint operations. Existing-token receipts and
conflicts precede pending pressure. Debt batches bind context, front and exact
immutable entries so unrelated appends need not invalidate submission in flight.
Only a contiguous submitted/Held prefix advances; audit and request receipts stay.

Signed-original DATA and final save admission are distinct. The production parent
(`from_mount`) and the final-edge admission issuer are now the member-save path above;
test fixtures still grant storage durability only. Work retains the actual vault lease
and payments through IO/cleanup. Append additionally commits bounded quota for future
checkpoints; this is not disk preallocation or peer durability.
[Methods, invoices and recovery rules](communication-recovery/CHAT-V2-MEMBER-OUTBOX.md).

## Operational private text byte codes (6 November; implementation in progress)

The private text WAL uses its existing `catcoms/private-chat-text-wal/v1\0` tag,
u16 version1 and separate WAL key/complete-frame-ID domains. Its closed variant byte
is WORK=1, WD=2 or WC=3. WORK's operation byte is Retain A=1, Unsigned I=2,
Raw signature S=3 or Accept B=4. Unknown values refuse; they never select an older
parser or mean an empty workspace. WORK cleanup is None=0, Carry=1 or Final=2;
A/I/S carry their original retirement roots, while B requires its exact precomputed
final plan and WD/WC chain. These numeric assignments supplement the reviewed physical
FORMAT's symbolic fields; they do not change existing genesis or legacy formats.

An index-capture DATA commitment uses the literal
`catcoms/private-chat-text-index-capture/v1\0`, followed by b32 Cid, one role byte
(Directory=1, Token=2, Publication=3), and the exact canonical Empty/Present root
descriptor. Neither this hash nor a decoded WAL issues a source, complete miss,
signing, scratch-disposal, selection or reclamation permission. Actual Current,
original source, selected parent, paid work, lane and physical barriers remain required.

The first retained-A physical consumer derives immutable names only within the SAME
held `text.pages` namespace: Action/Cipher/Manifest/Token pages use
`p-<64 lowercase hex ID>.bin`, Archive uses `h-<64 lowercase hex ID>.bin`, and the
Retain control uses `a-<64 lowercase hex ID>.bin`. It accepts no path field or filename
alias. Other control roles remain refused until their distinct consumer is implemented.

The unsigned-I consumer adds only `i-<64 lowercase hex Intent ID>.bin` beneath the
SAME held `text.pages` directory. It preserves H_A and all three selected roots;
only a separate fresh commit may select O_I. This at-rest name grants no signer access.

The SAME owning I cell may resume an original interrupted Stage through a fresh actual
SAME-I Stage admission. Full original W_A is checked before a pre-MAIN I-WAL stage;
full own W_I is checked before I/head.stage output. Only a previously cached-created
fixed/content-addressed slot may complete a present bounded exact proper prefix of
its frozen ciphertext, using suffix append, file sync, full comparison and named/parent
barriers. Its recorded native ID is a refusal filter, never proof of incarnation or
independent repair authority. Missing, replaced, nonregular, oversized or different
prefix objects are preserved/refused. Pre-MAIN I work additionally requires no recorded
or actual dependent I/head/seed stage. No MAIN/selected O is appended in place, no
unknown file is adopted and no nonce/SDK/key operation is repeated. This warm path is
separate from cold authenticated-control reconstruction and scratch disposal; it cannot
select O_I or replace the fresh Commit edge.

The raw-S consumer adds exactly `s-<64 lowercase hex Signature ID>.bin` beneath
that SAME held directory, using the existing Signature kind's complete-frame ID.
It reads raw64 only from the SAME actual opaque SDK plan retained by whole I; no
caller signature/preimage, signing retry, Header materialization or model setter is
accepted. S preserves H_A, all three roots, public parent, queues and original I/Txn;
only its distinct fresh commit may select O_S. The same owning S Stage may also finish
its own recorded, present, regular, bounded exact ciphertext prefix after full original
W_I or own W_S verification. It appends only the missing suffix, then checks file sync,
full bytes, names and parent barriers. A recorded native ID is only a refusal filter;
missing, replaced, unknown or different outputs are preserved. No signer, new nonce,
new SDK preparation or quota grant follows. Cold reconstruction remains separate.

The first-B implementation adds only `u-<64 lowercase hex Publication ID>.bin`
for publication controls beneath the SAME held `text.pages`; all new private index,
record, node, Header/body and manifest pages use the existing `p-` family, and H_B
uses `h-`. No alternative spelling or caller path is accepted. Its current closed
source-initial issuer consumes the whole actual S and its cached verified Core candidate;
it does not accept a Header, model, raw signature or caller-provided Empty tree.
The actual completed Directory query must prove the founder's first empty accepted
prefix and the candidate must append exactly one leaf. First-B WD/WC now have their
distinct physical consumers and focused Windows tests. Later-message/general COW,
cold operational reopen and activation remain separate incomplete consumers.

B stages its complete original W_B and parent barrier before writing any immutable
output. Fresh Commit compares that complete journal and every exact new artifact
before selecting O_B. The flat SavedB closure keeps only O_B and its new artifact/source
facts, so its proof does not reopen old Directory/T_A/I/S objects that the exact future
WD plan retires. Before Core advance/finalization, a separate current fence additionally
holds full original W_B and proves reserved stage absences; a historical SavedB alone
is not advance, retirement, publication or next-message authority. WD/WC require their
own actual source, reader/work drain, exact-list effects and named barriers.

For this first-B profile, actual retirement closes all four old roots in the same
bounded native registry, waits for the real logical and physical reader Ends, and
detaches those exact generation objects outside the writer. A distinct deletion
admission then persists its exact original WD and parent barrier before unlinking
the two replaced private index pages plus the original I/S controls. Public-history
pages remain. Both named-open and already-unlinked Files drain before the finite
deletion lease and writer End release. Ready-for-completion DATA grants no WC right:
a new Current admission proves the same WD, selected B, final basis, drained roots,
all four absences and idle physical work before WC selection. An uncertain rename
is recovered only through the recorded native object and exact original bytes.
The private publication-index tree uses `p-`; publication records use `u-`.
This first retirement plan contains no publication-index entry.

## Nonissuing founder replay and live binding (6 November)

`V2FounderReplayCursor::from_genesis` verifies complete historical genesis against an
independently selected HOST expectation. `replay_append` checks the same actual signatures,
parent, context and derived image as the active verifier; failure leaves its original
model unchanged and success returns old-model debt for destruction outside host writers.
It has no snapshot/model initializer or effect-producing API. Host read/cancellation and
actual resource payments remain separate obligations.

`V2FounderPrefixVerifier::bind_replayed` borrows an outside-owned cursor Option, selected
Header/state expectation, live group and origin. It checks every fallible predicate before
consuming the same cursor, using an already paid private identity. Failure preserves the
cursor and cannot destroy the caller's last origin payment. Root must independently prove
the exact selected physical lineage and fresh original Current ownership first. This API
does not establish that the actual App cold adapter or multi-member protocol is complete.

## V2 founder acceptance and raw-signature interface (6 November; library only)

Core exposes explicit trusted-HOST genesis/selection expectations, one opaque owning
Append candidate, exact Create semantics and same-original-group accepted Create tokens.
Neither HOST constructor certifies its source or storage durability; the real Root adapter
must supply its independent pin and actual selected receipt. Sync's exact-plan observation
does not borrow the mutable preparation; only the raw sign occurs under host writers.
Inert consuming handoff can recover existing bytes after a late negative without keys or
source callbacks. No wire/dispatcher activation follows.

`PreparedV2AppendData::borrow_existing_raw_signature_data` checks the exact opaque plan
observation before borrowing an existing raw64, including after a post-cut failure. It
does no source, node, signer, replay or allocation work, and keeps the whole original
preparation alive. Absent raw stays an error; another plan is rejected even if its bytes
would match. This DATA loan grants no selected S receipt or completed Header authority.
[Full contract and limits](communication-recovery/CHAT-V2-FOUNDER-PROJECTION-ISSUER.md).

`borrow_existing_materialized_append_data` similarly checks that exact opaque plan
before borrowing its already cached Header and immutable action/record/body/image,
including after a failed post-materialization source check. Missing raw or Header
remains an error. This historical DATA loan invokes no source, node, key, encoding,
allocation or replay. Root first proves genuine selected S, releases writers, then
materializes the original Header if missing and derives ONE candidate using its SAME
paid verifier. The candidate is cached before late checks. Neither output supplies
SavedB, verifier advancement, projection support or publication permission.

## Complete-seed no-row continuation (6 November; focused Windows tests pass)

`PreparedColdV2GenesisPreInitializing<T,R>` provides inert `new`, owning `retry` and checked
`take_current`, returning the existing unexposed repaired Current type. It requires the
complete original activation journal and absent pin/head/stage; its private actual vacancy,
Born owner and durable row1 roles cannot be constructed from a planned Record. Errors retain
the same graph/runtime/task/owner; normalization requires the actual converted preparation.
The first native inventory profile is Windows-only and refuses other platforms before
new fees or effects. All 15 Windows regressions pass; the two other-platform refusal bodies
and full acceptance remain open. No raw Store/SDK/node, Fresh grant or operational caller is added.
[Contract](communication-recovery/CHAT-V2-GENESIS-COMPLETE-PREINIT.md).

## Cold Initializing1 continuation (6 November; focused validation passes)

`PreparedColdV2GenesisInitializing<T,R>` owns an actual independently restored source/SDK,
the caller's runtime inputs, exact cold capture, registered task, scope owner and installed
writer through every refusal. `retry` repairs only the authenticated original candidates
and persists Current2 after their barriers. `take_current` repeats the final concrete proof
before returning `UnexposedRepairedV2GenesisCurrent<T,R>`, whose public surface is immutable
`data` and `validate_original`. It exposes no Store, SDK, raw node, authoring or runnable
handle. This distinct family retains its recovery seed until its same-owner
`retry_seed_settlement(layout, rng)` completes the existing paid covering/unlink/settled
reader path. The actual repaired scope/writer/head remain distinct; cleanup has no conversion
to an older warm or unowned-cold receipt. Five focused Windows tests and two existing-family
compatibility tests pass; full gates remain open. The
complete historical Initializing1 capture remains test-only, while the actual task-free
read role now also serves this new partial-repair consumer. The profile is Windows-only;
focused tests, strict root lint and native compilation pass. Complete suites and larger
capacity cases remain open, and live/native Chat V2 remains disabled.
[Ownership and refusal contract](communication-recovery/CHAT-V2-GENESIS-INITIALIZING-REPAIR.md).

## Retained genesis cleanup (6 November; library only)

Actual `UnexposedV2GenesisCurrent`, `UnexposedColdV2GenesisCurrent` and
`UnexposedRepairedV2GenesisCurrent` provide
`retry_seed_settlement(layout, rng)`. It retains the same node/source/SDK, scope/task/writer
and exact cleanup state on refusal. Only original seed-present owners can start it; already
absent cold recovery remains independently valid and does not fabricate a cleanup receipt.
After admitted unlink, `validate_original` selects its actual cached settled proof before any
old mandatory-seed validator. The private non-generic owner loan, paid immutable resources
loan and distinct covering/settled roles expose no raw Store/node/SDK or runnable authority.
The first cleanup profile supports the audited Windows native inventory only; unsupported
platforms refuse before preparation/payment. Production compilation and13 Windows focused
regressions pass; full-suite and native activation evidence remain separate open gates.
[Concrete contract](communication-recovery/CHAT-V2-GENESIS-SEED-SETTLEMENT.md).

## Complete genesis Current recovery wrappers (6 November)

`store::PreparedColdV2GenesisCurrent<T,R>` consumes an actual paid restored genesis seed
and runtime inputs. `retry` uses only the explicit `V2CurrentLayoutStore`; a refusal retains
the same source, task, mounted owner, writer, receipt and node. `take_current` repeats the
full original physical/installed-generation proof before moving those owners into
`UnexposedColdV2GenesisCurrent<T,R>`. Its recovery/DATA operations are immutable `data`,
`validate_original` and the separately described original-seed cleanup retry. All task, guard,
receipt, resource and raw node constructors stay private.
This supports complete genesis Current2. The Windows-only seed-absent extension independently
verifies the original pin/head/source and a closed directory inventory, then completes a new
covering scope write EVEN CLEAN before final output. Present malformed/partial seeds, later
heads, replacement objects or cancellation refuse; they do not fall back to genesis. Initializing1
read roles remain test-only. These APIs do not activate Chat V2 or expose message sending.
Current validation is recorded in [HANDOVER](HANDOVER.md); older UNRUN entries below are dated
implementation history.

## Opaque physical ID3 opener (5 November; authored, UNRUN)

`PreparedV2CurrentLayoutStore` owns the original private physical declaration and returns
`V2CurrentLayoutStore` only after its actual barriers. The completed wrapper exposes historical
`read_saved_bootstrap_source_data`; it has no public raw Store conversion, callback, group write,
SDK/server or Current API. Explicit shared-pool, canonical-filename and fixed-file policies are
installed before common opening. Default/Pending/ID2-only openers still reject ID3 before older
cleaners. Fifteen regressions are authored UNRUN, with compiled validation owned by primary.
[Exact contract](communication-recovery/CHAT-V2-CURRENT-LAYOUT-OPENER.md).

## Negative group-lineage bounds (5 November; authored, UNRUN)

`chat_admission::group_lineage::ChatAdmissionGroupBounds` owns separately prepaid complete
group/signer endpoint keys. The actual archive pre-row consumer checks the managed clean loaded
table/owners by borrowed BTree range, rejecting every same-group phase/signer. The future
`require_no_foreign` remains cfg(test), admits dirty SAME-table negative comparison only, and
cannot grant an own scope or a durability result. [Seven UNRUN regressions/contract](communication-recovery/CHAT-V2-GROUP-LINEAGE.md).

## Fixed negative Current destinations (5 November; authored, UNRUN)

The old ID2 physical inspector refuses `chat-critical-namespaces.current.seed` or
`chat-owner-v2/current-layout.bin` before older cleaners. Only the separate opaque physical
opener supports ID3 declaration/historical DATA. A group path
is literal `g-` plus the complete signer-independent vault/root/group hash; any presence fences
old captures/readers/positive savers for every signer. New founder source preparation also checks
the actual fixed-five retained JOIN catalog by group. No public Current or group-write API is
added. Eleven regressions are authored UNRUN; no execution readiness is claimed.
[Exact negative-only boundary](communication-recovery/CHAT-V2-GROUP-EXCLUSION.md).

## Closed initial SDK graph admission (5 November; authored, UNRUN)

An explicit local `OwnerEvidenceBudget::with_closed_sdk_restore` opts original private canonical
restores into the pinned13-row founder/first-Add decoder. The same original account reserves one
actual non-Clone graph fee per overlapping child/parent before SDK entry. Whole-row borrowed
shape/geometry preflight precedes SIGNER; every actual getter repeats under its values guard,
with monotonic container-layout/copy/work counters. Same payment stays last in BOTH device/group
through private decode and actual ready/OwnedOwnerServer handoff. Completed/cancelled policy has
no legacy fallback, and later mutative SDK calls refuse before SDK entry. Default legacy paths
keep their grammar. All25 tests are authored UNRUN; no compiler/tests/build. Initialized/live
ratchets, operation admission, public root2/native integration and whole-host/provider budgets
remain open. [Exact consumer/remaining gates](communication-recovery/CHAT-OWNER-SDK-RESTORE-CONSUMER.md).


## Negative founder input preflight (5 November; authored, unexecuted)

`MlsDevice::preflight_fresh_founder_input` bounds the CURRENT signature-only device/provider shape
before a new App factory can clone its signer or let group SDK work grow an old provider. One actual
provider guard covers physical backing/row-capacity admission and comparison to the exact SDK's
canonical one-signature row. Pinned Ed25519/Basic credential, bounded private/public32 TLS and a
fixed challenge check precede the tiny expected-store comparison. A signature-only restored device
may pass; this is no device-history/Fresh/Current witness. Its32KiB named scratch allowance must
be paid by the real caller. Seven SDK regressions remain UNRUN; design and static actual review
are clear. The actual App grant/intent/source save and its fees remain separate unfinished work.

## Reserved private archive destinations (5 November; unexecuted)

`chat-owner-v2` and `chat-critical-namespaces.archive.seed` are reserved fixed Store names.
The currently supported default/Pending-only constructors reject their presence before old
gates/cleaners, including orphan objects before new-vault creation. The separate explicit
`PreparedArchiveBootstrapStore` opens a NEW existing-v6 physical Store privately and completes
the exact seed/stage/marker/current transaction before `into_store`. No incomplete borrowed
Store, exposed-store conversion, source-save/SDK/Current or native command is added. Thirteen
new regressions are UNRUN. [Exact API/physical contract](communication-recovery/CHAT-ARCHIVE-NAMESPACE-DECLARATION.md).

## Original founder bootstrap source DATA (5 November; authored, unexecuted)

`FounderBootstrapPreparation::from_archive` consumes the actual already-prepared founder/archive
owner, deriving its complete context from the SAME source and original host reservation. The
new default-None `planned_revision_data` is captured once; local process revisions cannot stand
in for durable admission lineage. One separately keyed source ciphertext is cached before the
final negative check, then transferred once as `PreparedBootstrapSource`. Detached ciphertext
access needs no live creator and supplies no write permission. The cold DATA reader takes an
independently retained full context+SourceId, checks framing/AEAD/raw S0 digest and borrowed schema,
then real original Profile/genesis record/manifest consistency, without SDK/serde restoration.
No App/native command, actual source saver, namespace handler, fee, Saved/Current or activation
is added. A separate unit/refusal-only `validate_transferred_source` repeats original context/ID/
key/source checks after ciphertext moves into host custody; it enables no second output or I/O.
Twelve regressions remain UNRUN. [Grammar, APIs and separate buffer inventories](communication-recovery/CHAT-OWNER-BOOTSTRAP-SOURCE-CONTAINER.md).

## Shared outer catalog DATA (5 November; authored, unexecuted)

The private `catalog_envelope` parser returns fixed borrowed descriptor DATA after full bounded
outer framing/EOF. Unknown descriptor parsing grants no handler: Pending-only still accepts
exactly JOIN1/version1 and refuses ID2/unknown. Default Empty remains exact. Its extra fixed
metadata enters the actual configured read reservation. Five regressions are UNRUN.
[Contract and remaining consuming checks](communication-recovery/CHAT-CRITICAL-CATALOG-ENVELOPE.md).

## Actual original genesis archive DATA (5 November; authored, unexecuted)

`FounderArchivePreparation::from_cached_source` consumes a real cached-S0 `FrozenFounder` with
its original required managed reservation, returning the same source on pre-candidate refusal.
Preparation caches exact Genesis3 record/manifest ciphertext under one original domain/key
binding. Checked views repeat complete source/S0/negative observations; they are not an atomic
host admission, mounted-key proof, fee, Saved/Current or native command. Six tests are UNRUN.
[Exact API, package and remaining host boundary](communication-recovery/CHAT-OWNER-V2-GENESIS-ARCHIVE-PREPARATION.md).

## Bounded private index node/query DATA (5 November; authored, unexecuted)

`chat::cold_index` encodes borrowed two-scope index nodes and opens actual sealed root/child DATA
under external expected IDs/context. `IndexQueryData` preserves its original key/root through
private child steps, checking full count/height/min/max/interval context on each opened edge.
Directory Unknown/Empty/Present are distinct; a missing directory entry is incomplete. Action
claims, including incomplete/conflict hints, remain present. Structural `NoActionKey` is DATA,
never complete absence. No actual Store/root capture, I/O/namespace, accepted-history issuer,
balanced-tree writer, WAL/GC or native command is supplied. Ten regressions remain UNRUN.
[Exact grammar, source limitations and parent/child memory overlap](communication-recovery/CHAT-OWNER-ACCEPTED-INDEX-NODES.md).

## One original founder private S0 DATA (5 November; authored, unexecuted)

`FounderSnapshotLimits` provides checked closed initial-source bounds, never payment or Current.
`FrozenFounder::cache_private_snapshot` captures ONE zeroizing exact secret S0 after original
Fresh/scope/public checks and stricter nonmutating initialization preflight. It compares that
capture to the current provider and every serialized outer field before retaining it. Immutable
`borrow_private_snapshot_for_covering_save` refuses an uncached or mismatching source and returns
borrowed private bytes/digest/limits only. Public borrows also perform exact cache/source checks.
Retries retain the same bytes/digest; changed limits cannot replace them. The MLS comparer holds
the actual provider guard through physical backing/payload admission and ordered exact row equality,
with no cloned provider or fresh encoded MLS output. Bounded metadata field encoding remains
allowed on comparison. No v1 saver/restore gate, App/native command or archive namespace is widened.
Actual host fee and atomic source/key/scope commit remain required. Ten regressions remain UNRUN.
[Exact API, resource invoice and limits](communication-recovery/CHAT-OWNER-V2-FOUNDER-S0.md).

## Private typed record-page DATA (5 November; authored, unexecuted)

`cold_records::{RecordBatch, BatchBinding, RecordSource, encode_record_batch}` uses shared manifest
roles/operations and explicit external Profile/vault DATA. Genesis and HeaderBody pages bind real
typed records; Acceptance pages require the actual Append and an exact channel/CID leaf bijection.
`HeaderRow` retains the exact signed envelope AND full canonical public image, with actual signature
and complete field/state commitment binding. Public wire bytes are unchanged. Strict framing and
bounded row scratch precede output allocation; all supplied signed representations verify before
semantic ordering/duplicate handling. Returned rows are DATA, with sanitized diagnostics, not a
source, historical/read authority, selected prefix or Current capability. No I/O or namespace
handler is added. Ten regressions remain UNRUN. See the [exact grammar and compound scratch
inventory](communication-recovery/CHAT-OWNER-PRIVATE-RECORDS.md).

## Private manifest DATA links (5 November; authored, unexecuted)

`cold_manifest::{ManifestPage, ManifestSpec, encode_manifest}` borrows bounded per-operation
descriptors, separate original private-head labels and exact prior/result public-header IDs.
`check_data_successor` checks external-label/context/sequence consistency ONLY; it authenticates
no mounted source, inner contents, selected chain, paid control reserve or historical/current
authority. There is no I/O/namespace handler. Seven regressions remain UNRUN.
[Exact grammar and remaining consumers](communication-recovery/CHAT-OWNER-PRIVATE-MANIFEST.md).

## Private encrypted page DATA (5 November; authored, unexecuted)

`private_chat_page::{PreparedPrivateChatPage, PrivateChatPageId, open_private_chat_page}` owns
one exact original encrypted candidate or returns zeroizing untrusted inner bytes. The dedicated
derived encryption key and distinct ciphertext ID are not BlobStore/file or authority interfaces.
No paths, namespace handler, physical account, canonical head or admin permission is added.
[Exact frame, resource obligations and unrun regressions](communication-recovery/CHAT-OWNER-PRIVATE-SEALED-PAGE.md).

## Public V2 replay math DATA (5 November; authored, unexecuted)

`ReplayMath::from_genesis` receives explicit typed Profile/Founder/header1/image DATA. Signature
and image consistency do not select that caller's root. `derive_successor(&self, ...)` derives a
bounded candidate `StepData`, with append nodes or exact cut DATA, without advancing the base.
Only internally derived per-admission frontiers/tip headers govern the math. It issues no Current,
lookup-complete, paid-control, saved, root-provenance or projection capability. Review refuses until
real case/accepted-prefix evidence exists; no bool/callback can stand in for it. The actual governor
must process known-parent signed contradictions before body availability and retain its original
root/group/native barriers. This DATA helper does none of that mutation or source selection.

## Private V2 genesis DATA source (5 November; authored, unexecuted)

`ChannelSync::prepare_owner_v2_founder` accepts only its actual original opaque fresh creation,
not a Profile/raw snapshot/roster or save boolean. `PreparedFounder::freeze` consumes that private
preparation; `FrozenFounder::borrow_for_covering_save` repeats original source/scope checks and
returns bounded public DATA only. The future actual host must prepay, retain original native
admission and cover the exact records before protocol/UI export. No App/native command, Saved or
publication grant exists here. V1 profiles/tails are never reinterpreted; public replay is separate.

## Private signed-action chunk data (5 November; authored, unexecuted)

`cold_actions` prepares exact signature-checked originals and exposes borrowed chunk parsing plus
complete assembly against external expected vault/group/Profile/ActionCID/original digest. Digest
and geometry checks precede assembled allocation; actual signature/semantic CID follows. This
grants no historical/current authority or privileged read. Six regressions remain UNRUN.
[Format and complete caller-resource obligations](communication-recovery/CHAT-OWNER-COLD-ACTION-PAGES.md).

## Explicit catalog read account (5 November; authored, unexecuted)

`CriticalCatalogReadPool` clones share one caller-configured hardcap. The actual configured
`ServerStore::open_with_catalog_read_pool` acquires a non-Clone original debit before catalog
buffer allocation and retains it with both classified sources/files through their barriers.
The Store's pool handle is not itself prepaid credit; subsequent reads reserve again. Ordinary
open keeps the prior Empty512 policy, and both openers still refuse every nonempty namespace.
This adds neither native/global/UI admission nor a join/archive handler. Five regressions are
authored/UNRUN during the pause. [Exact resource boundary](communication-recovery/CHAT-CRITICAL-CATALOG-READ-POOL.md).

## Public v2 result-state data (5 November; authored, unexecuted)

`chat::owner_state` adds a bounded public image and data/crypto genesis/successor/header binding.
It selects no current owner/MLS/case state and issues no authority. Header state remains32 bytes;
its public image is at most9244 bytes, with64 CURRENT canonical slots and retained-history fold.
Tip-header identity is derived separately to avoid a self-CID cycle. Six regressions are authored
and UNRUN. [Exact grammar and remaining gates](communication-recovery/CHAT-OWNER-V2-PUBLIC-STATE.md).

## Closed owner Add source checkpoint (5 November; tests paused)

`OwnedOwnerServer::run_owner_checkpoint_once` is a narrow trusted App host, not a renderer command
or production rollout flag. Original Saved/current/head custody authorizes private first Add and
the exact canonical v2 successor; `ManagedOwnerOperationBinding` is the host-only synchronous
save/install seam, never implementable from decoded scalar labels. The exact local operation
tail retains immutable request/result/commit metadata, no dead Responder or native observer.
`validate_owner_operation_parent` is negative-only sealed-local recovery validation, returns no
publisher/fresh admission and constructs no second transport-owning Sync.

`RequestCancellation::retain_custody` composes original resource owners without replacing the
original receiver or effect authority. Trusted callers prepay its fixed pair and call it once
per bounded lower attempt; it is not permission to grow a recursive custody chain. The original
reply driver and queued publication retain the accounting even after caller input/future drop.
Local publish classification neither clears the durable commit/result nor proves remote receipt.
Exact old v1 bytes and exact-v4 S1/negative recovery remain unchanged; gen2 uses a distinct strict
snapshot tag and requires the supported mounted owner-operation format, full tail and parent CAS.
Known v5/v6 positive-format checks use `requires_owner_operations()` only inside the actual
mounted Store/permit path. The helper alone authenticates no catalog: the constructor has already
required the supported EMPTY v6 catalog. The selected member fixture binds its actual transport
once using `bind_direct_transport`, then borrows that same owner for `finish_direct` retries.

Authenticated native founder startup can finish a first Add from its
complete signed response journal, or reconstruct the exact response
packet from the preceding signed Welcome record when Stage is absent.
A bounded private recovery file holds
the concatenated sealed first-Add selector and archive. Their existing
authentication binds both frames to the original promoted seed and
journal, including the exact sealed Response. Startup syncs this copy
before completing a missing Response or a matching partial Response.
It then covers the canonical selector and archive.
The member's original connected request and signed Welcome format stay
the same. The selected child continues to use the normal cold reader.
Later Add uses the same recovery ordering, with all files addressed
under the digest of its original parent and the full bounded governing
delivery checked before recovery writes.

## Retained direct client source (5 November; authored, unexecuted)

`OwnerCheckpointJoinAttempt::bind_direct_transport` now consumes into a typed bound attempt;
its mutable `finish_direct(rng, clock, name)` keeps ONE actual transport/lifecycle prefix and exact
request/private pre-join source on error or dropped future. Its real original creation fee remains
attached. Replies authenticate and frame before a new candidate provider; invalid SDK/routing
processing cannot consume the master. The actual selected-KP completion and original capture
still precede private handoff, then canonical Current/Saved/writer barriers remain unchanged.
No raw recovered-source constructor or durable join namespace exists. Final retained provider
postflight and sixteen-event cooperative turns precede handoff. Twelve regressions are authored/
UNRUN; native fixtures must bind transport once. [Exact scope](communication-recovery/CHAT-RETAINED-DIRECT-JOIN.md).

## Private node-page data (5 November; authored, unexecuted)

`chat::cold_nodes::{NodePage, encode_node_page}` is a bounded borrowed codec, not a file service
or retained/authenticated source. The6578-byte cap, before/after-derived u128 positions and exact
leaf/body/every-node checks are described in the
[node contract](communication-recovery/CHAT-OWNER-COLD-NODE-PAGE.md). Six regressions are authored
and UNRUN. The archive/catalog handler and production authority consumer remain absent.

## Empty critical namespace catalog (5 November; authored, unexecuted)

`ServerStore::into_critical_namespace_store` consumes the private Store and crosses the actual
supported v5 inventories, sealed Empty catalog and SAME-DEK v6 wrapper barriers before return.
Constructor inspection authenticates current AND stage before older gates/cleaners, including
with an older authentic wrapper. Missing mandatory metadata or ANY nonempty/unknown candidate
refuses with bytes preserved. V6 is sticky; exact v4 negative/stage exceptions remain v4. No join
journal/archive namespace or active native issuer is supported. Thirteen App/four Storage tests
are authored and UNRUN during the compilation pause. [Contract and rollback limits](communication-recovery/CHAT-CRITICAL-NAMESPACE-CATALOG-V6.md).

## Chat V2 review-decision data

The original A1 registration can retain its pinned founder identity in a
separate optional AEAD sidecar. Its fixed stage and record contain only the
original zero-address reservation and exact registration scope, leaving all
existing pin, Pending, invitation, Current, ID9 and ID12 formats unchanged.
Registration attempts to cover it from the same parked outcome before native
CAS, using create-new final output. Optional IO failure preserves its bytes
and does not replace the independent Pending/Welcome registration proof or
block registration. Cancellation still refuses the original publication.
Cold A1 installs only an inert PeerId, with no host/IP or dial capability.
The original signed commitment and selected local registration are rechecked;
an unreadable optional file leaves ordinary startup available without a hint.
A crash may leave final and Stage together: only byte-identical fully
authenticated copies can supply the inert hint, and cold read repairs neither.
An ID9/A2 owner never inherits this file's route interpretation.

`remember_native_chat_founder_route` is a main-window command on the exact
selected joined A1 row. It takes `server`, `expectedContext`, the original
accepted `inviteHex`, and a user-approved numeric `approvedHost`. The
accepted invite can be older than its join expiry because this starts no
new join. The app saves an encrypted standing address only after observing
the authenticated outbound socket to that exact signed TCP endpoint.
If a live connection uses a different route, the app can preserve that
connection and decline to remember the new endpoint.
`forget_native_chat_founder_route` takes only `server` and
`expectedContext`. It revokes pending retries before covering a clear in
the same optional file. Both commands return JSON null on success.
`get_native_chat_members` advertises the A1 control with
`canRememberFounderRoute`; each mutation still checks the original
registration, current membership, source and UI generation.

`share_native_chat_contact` returns the signed contact snapshot from the
original joined or founder row. The original founder automatically checks for eligible archive holders while its membership is active. Brief
contention during reply delivery keeps the
same signed body within that invocation. A lock request or source
replacement before the final check revokes the pending reply. The
recipient checks the contact against its current governing membership.

The same roster command can return `pendingRemoval` for a reopened
founder whose original Remove still needs to finish. In that case
`members` is empty and `canRemove` is false. The control retries
`remove_native_chat_member` with the original `expectedAdmission` on
the same `server` and `expectedContext`. A current founder command is
required on every retry. The selected roster returns `pendingRemoval`
as null. A completed retry returns JSON null.

`NativeTextRoster::voice_pair(peer, admission)` returns comparison data for
one possible two-person call: the signed profile, governing tip, epoch and
both device admissions, ordered by device ID. Both members can derive an
equal pair from their own selected roster. It returns nothing for a mismatched
or ambiguous admission, a group with only its genesis row, or a founder whose
Remove is unfinished, whether the founder is live or reopened. The pair does
not name a channel and grants no signalling, dialling or media access.
[Two-person voice](#native-chat-v2-two-person-voice) uses this comparison
alongside the installed channel, a live connection and a local selection.

A caller must read a new roster and ask for the pair again before every
effect, and stop if it gets nothing or a different pair. An unchanged tip and
epoch are not enough, because a founder that begins a Remove keeps both until
it finishes. Equal pairs do not prove current membership either: a member that
has not applied the Remove can still agree with the removed device.

`NativeVoiceAttempt` holds that local comparison for one channel. The
native caller must supply the original installed row's cancellation and
the channel checked against that row. Dropping the attempt ends it. Before
each effect the caller must check the original installation, then pass a
newly read roster and channel to `recheck`. Pass `None` on lost authority.
A mismatch permanently cancels earlier tokens, including requests still
queued in the transport. This cannot recall bytes already sent. A new
attempt has an independent lifetime even for an identical pair. These
tokens do not authorize participation or prove the peer has consented.

Cold startup can complete a Remove from the original signed Archive and
Head Stage in a covered private recovery copy. It checks both outputs
against the retained journal and membership before restoring the founder
row. This needs no new Remove command or signature. Conflicting output
bytes or a missing journal record keep the incomplete selection held.

`owner_bodies::ReviewDecisionBody` binds one complete target, stable case ID, intent nonce, decision
and exact previous body ID in at most665bytes. It checks data transitions and actual action/header
signatures, not selected-current case state or owner/root provenance. A later selected Approve can
support REVIEWED admission without mutating a frozen LOG cut; Reject/Reopen are never positive.
The distinct `ExactReviewDecisionBody` adds the complete signed original digest and exact selected
Remove Header and epoch. Its predecessor is the previous exact wrapper body ID. Approval checks
rederived reply ancestry under the current verifier. `ReviewStreamEntry` supplies the separately
signed position and exact membership anchor, using the pinned founder key. The audit record
proof can recheck the signed original and frozen removal without evaluating parent readiness
or storage durability. The internal ID11 declaration consumes a verified founder's ID10
catalog and keeps all preceding descriptors exact. Native founder startup covers
each missing declaration and reopens the selected catalog before exposing a source.
Once the journal is selected, its separately
classified transaction files can refuse review without changing the original
founder history path. The initial review request names the exact expected case, original digest,
Remove and stable intent. The original recovered member source can cover its first
signature through a dedicated native key cut. The exact retained signature can be
recovered after a later membership change if its original Header is still in the
selected lineage. A separate Rust operation selects the first private decision after
covering its authenticated write-ahead file, exact record and journal head. The
head commits separate intent and case indexes. A fresh first review starts at
the authenticated empty head covered by the declaration. A later request binds
the exact previous case decision and the original encrypted journal head.
The held-post audit also returns an independently guarded current status
of unavailable, proven undecided, or selected with its exact
decision-body ID, public stream-entry ID and choice. This read uses the
selected keyed Case index and retains its paid native file evidence through
the combined hold and decision publication guard. A missing or damaged
required case proof, legacy status, or an interrupted transaction leaves
the held original readable with unavailable decision status. The audit
does no signing or repair.
After the first selected Add, the same audit and connected public review
reply routes accept the original mounted warm founder. The warm writer
rechecks its selected membership and exact retained predecessors before
serving a historical decision anchor.
The original mounted founder can also fetch and hold the exact removed
Create through an approved peer connection. It uses the same protected
ReviewDecision purpose and private transaction as a recovered founder.
The native recovered-founder operation supports independent cases and
Reject, Reopen and Approve transitions. Exact retry looks up the original
intent before consulting the latest case. The main-window
`decide_native_chat_held_post` command binds the original row, channel, case,
action, signed-original digest, Remove, choice, previous decision-body ID
and a 16-byte intent. Its response describes that exact saved decision.
The history view can approve or reject an undecided or reopened case and
reopen a rejected case. It seals the exact request in critical4 before
invocation. Only a matching saved result or an authenticated no-admission
response can retire that request.
Joined callers can select a
checked public header from the original connected response. The recipient
journal reports a covered header, duplicate, missing predecessor or frozen
review lane. An exact approved body is available over the founder route.
The joined recipient can save the original as an encrypted review receipt
after the selected header, historical Remove and reply parent agree. Its
result distinguishes saved, duplicate, waiting for a header, waiting for a
reply parent and frozen. Exact-ID display requires an independent guarded
lookup. The joined worker scans approved headers for its attached channel
and can refresh an active view after a receipt is selected. The separate
`reviewedAfter` history cursor is opaque, scoped to the original joined row
and channel, and valid for the selected approval root. Every exact body
read checks ordinary history first. A stale cursor restarts review history
while the ordinary cursor continues.
[Exact contract](communication-recovery/CHAT-OWNER-V2-REVIEW-DECISION.md).

## Guarded current chat projection core (5 November; authored, unexecuted)

`ChatLedger::projection` / `causal_heads` remain semantic/audit-only with unchanged raw snapshots.
The new default-closed view, `guarded_projection` and `projectable_causal_heads` use opaque original
current-effect tokens and expose results only inside `with_publication`. The original lease must
remain held through final synchronous native resolution after UI/registry guards. View/admission
revokers are negative-only; Drop never waits, while must-use close completion uses nonblocking
writer probes and must be retained/polled before acknowledging drain. Nested replacements share
the actual ledger barrier. `ProjectionGroup::begin_view` additionally creates only a negative group
lifetime; `begin_projection_view_in` binds the exact original group before channel work. All
bound publications/mutations retain group -> ledger guards, and must-use group close completion
cannot acknowledge ahead of either. Group cancellation reaches all attached channels without
enumeration. The unbound begin API is core-only and must be refused by a future production issuer.
Each Delete's fixed negative capsule survives runtime proof loss and
clears only through an opaque exact complete-current resolution. No positive issuer/decoder,
durable capsule format or native/UI adapter is implemented. Forty-two new tests are authored and
unexecuted; see [the exact core contract](communication-recovery/CHAT-V2-PROJECTION-ADMISSION.md).

## V2 Profile and ordinary Admission labels (5 November; inactive)

`chat::owner_profile` now implements closed signed v2 Profile framing (379/494-byte semantic/
envelope caps) and unsigned Admission bodies (490-byte cap). Fixed delegation is text MEMBER23,
with64 CURRENT slots and no lifetime-admission cutoff. Stable Grant/Basis IDs bind exact Profile,
Admission incarnation, full subject and realm. Action matching creates no historical authority.
Founder/genesis checks require the actual exact Founder body and signed first header; Add checks
remain crypto/data consistency, with known-parent/common-prefix and original mounted provenance
still separate. No positive semantic/projection token or live producer is added. Twelve regressions
are authored/unrun. [Exact contract](communication-recovery/CHAT-OWNER-V2-PROFILE-ADMISSION.md).

## Historical package data (5 November; inactive owner prerequisite)

The data-only KeyPackage identity helpers include a historical extractor that does not verify a KP,
its signatures or lifetime and cannot admit it. Its exact caps and current/historical contract are in
[CHAT-OWNER-HISTORICAL-KP-DATA](communication-recovery/CHAT-OWNER-HISTORICAL-KP-DATA.md). The covering
owner-result consumer remains open; ordinary new-admission checks are unchanged.
## Scalable owner successor-header prerequisite (5 November; inactive)

`chat::owner_header` is a separate closed v2 signed-data codec. It retains no cache or root and
does not change action/v1 or owner-fact/v1 bytes. Semantic IDs exclude signature bytes, while every
representation needs its own actual signature check. `verify_successor_of` verifies BOTH signatures
and exact group/profile/full issuer/tenure, parent ID and checked next sequence; it creates no
Current, membership or publication witness. Production genesis, Profile/tenure provenance, complete body/state
grammar, cold persistence and native dispatch remain unfinished. Encoded maxima are 520 / 634 bytes;
tests are authored/unrun under the compilation pause. [Exact contract](communication-recovery/CHAT-OWNER-V2-HEADER-FORMAT.md).

## Exact initial owner stage restore (5 November; authored, unexecuted)

The same opaque `prepare_owner_evidence_restore` entry first uses canonical bytes and only falls
back to its fixed original stage under exact v4/Fresh+Initializing custody. Its source captures a
private Canonical/InitialStage location; no public path, saved boolean or raw restore constructor
exists. `validate_owner_initialization_chain(profile, founder, subject)` is negative-only Sync
validation against the actual captured immutable pin, before stage/Current promotion. It installs
no runtime; the Saved+Current+writer bind repeats verification. Subordinate format checks use the
already-held permit's format instead of recursively locking the Store. Retained exact pending
candidate plus original plaintext governs every retry, including canonical visible after a failed
move/parent barrier. Current alone cannot issue Saved. Unknown, foreign, retired and v5 source
cannot authorize this S1 promotion. Seventeen new regressions are authored/unexecuted. Actual member
App-stage acceptance still needs its genuine owner-side producer; host/SDK activation remains open.
See [the narrow stage contract](communication-recovery/CHAT-OWNER-STAGED-INITIALIZATION-RECOVERY.md).

## Private canonical owner initialization (5 November; inactive checkpoint)

The Store's founder, destination-member and restart APIs now consume actual private Server/MLS
sources. A founder retains one original preparation and frozen secret snapshot across save errors;
only the original durable Current scope, canonical saved head and registered writer can produce
`OwnedOwnerServer`. There is no public bare-Server extraction or native activation adapter.
The member path captures its expected immutable root before the real selected-KeyPackage join,
then compares original owner facts against that actual completion before the same canonical save.
The owner-side covering Add/save-before-Welcome path remains unfinished, so this client interface
does not yet form a usable production join or prove that a remote device saved anything.

`prepare_owner_evidence_restore` classifies before accepting a transport: Current, Initializing,
Retired offline evidence, or an opaque UnexposedInitialization negative preparation. The last case
requires an exact Fresh Initializing row with no registered writer or canonical/staged source.
Its retry saves retirement under original admission, pool/head and Store custody. It cannot undo
Current, adopt a replacement mount, invent missing history or make a Server. A private creator
before writer registration can lose to that negative transition and must refuse its old source
after acquiring the pool. Orphan stages are preserved and charged during startup inventory.
Exact v4 first-stage repair is integrated as described above. Native automatic startup handling
and closed-lineage reporting remain open.

The exact-pinned MLS storage patch exposes actual table backing under the existing provider guard.
The bounded encoder separately admits output and retained Vec capacities; the bounded provider
decoder preflights count, payload and a conservative pinned table layout before allocation. Legacy
framing and the existing strict restored-device/group check are shared. These functions are not
Current/save witnesses and do not bound OpenMLS's nested typed JSON/group heap expansion.
The canonical budget covers private initialization/restore overlap only; active-server runtime
admission is a separate gate. New checkpoint tests are authored but unexecuted during the user's
compilation pause. [Kernel scope](communication-recovery/CHAT-OWNER-CANONICAL-KERNEL-CHECKPOINT.md)
and [operation contract](communication-recovery/CHAT-OWNER-OPERATION-TAIL.md) retain the remaining
membership, scalable public archive, compatibility and activation gates.

`ServerStore::into_owner_operations_store` now consumes the original pre-exposure Store, prepares
the supported v4 inventories, saves fixed sealed activation intent and rewraps the SAME DEK as v5.
Any failure drops/revokes that original mount; no borrowed half-upgraded Store is returned. The
constructor recognizes current/staged intent before ordinary inventory cleaners and automatically
finishes a supported pending transition only after authenticating existing mandatory inventories.
The marker is intent, never a Current/save witness. V5 is sticky through supported activation and
passphrase changes. The exact v4 source-absent negative initializer remains v4-only. Tests for this
new gate are authored but unexecuted; it creates no operation-tail codec, membership response or
active host. [V5 contract and rollback limits](communication-recovery/CHAT-OWNER-OPERATIONS-VAULT-V5.md).

## Privileged retained-original reader (5 November; partial ledger)

`get_admin_chat_ledger({server,cursor,limit})` and
`get_admin_chat_ledger_detail({server,rowId,expectedRevision,frameOffset})` are the only commands
in the synchronous admin-history router. Tauri's main-window command ACL applies before the router,
which captures the original UI generation and actual registry row/Actor before scheduling. Both
commands require current locally verified owner/admin authority in the Actor. The public legacy
`get_moderation` endpoint is unchanged and does not expose retained deleted originals.

One native pane owns an independent cancellation scope and a shared 64 MiB logical metadata budget;
eight in-flight reads are allowed. Capturing a native history read for another server, lock or
registry-row retirement revokes the old scope, and
cancelled queued reads release their slots before an unrelated Actor Ready completes. The cache
does not retain an Actor sender. Actor cache expiry uses the injected monotonic clock. Native's
final reply checks its original UI commit, registry instance, actual Actor and cancellation scope.

Responses are closed DTO variants: Page, Detail, Stale or Unavailable. A stale response names a
revision obtained from the actual authorized Actor, never a fabricated reset value. Pages contain
at most 32 original rows; raw frames are read in exact chunks of at most 64 KiB. Decoded text has a
separate 64 KiB expansion budget and JSON encoding is capped before growth at 1 MiB. Large counters
remain canonical decimal strings; byte offsets must be JavaScript-safe integers. Unsupported or
oversized decoding does not hide the bounded raw original. Byte limits are logical owned-buffer
limits, not a claim about Tauri/JavaScript engine heap allocation.

The renderer retains one page and one chunk, not an accumulating full-history array. Each mounted
reader captures original server/session/view scalars; the parent remounts on reactive view scope or
role change and unmounts on lock/hydration. Negative scope observations clear newer positive replies
too. Names resolve against complete signer identity; short fingerprints are display abbreviations.
All original text is rendered inert. Legacy group binding/membership remains unproven, and every
response reports incomplete graph coverage, inactive typed authority and unknown unattributed
changes. [Native contract and limits](communication-recovery/CHAT-ADMIN-NATIVE-READ.md).

## Borrowed Automerge inventory prerequisite (30 October; partial consumer integrated)

The pinned 0.10.0 dependency has a narrow temporary local observer patch, shared by root and native
workspaces. `Automerge` and `AutoCommit` expose borrowed `applied_change_hashes()` and
`queued_changes()` plus expected-constant-time `has_applied_change()`. These inspect existing
storage without whole-history metadata, graph clones, applied-change reconstruction or transaction
closing. Queue entries have exact retained raw change bytes; applied hashes do not promise an
original signed envelope or reconstructible bounded raw detail.

`history_instance_id()` is an opaque nonserialized replacement identity: token copies compare equal,
while New/load/Clone/fork get fresh identities. Ordinary mutation keeps it, so it is not a mutation
revision or MVCC. Queue positions can change or drain when parents arrive. A host must use its own
mutation/policy/incarnation guards, take fresh borrows each turn and refuse pending local operations
without committing them. These APIs grant no admin permission, historical authorship or complete
ledger claim. [Pinned source and exact patch inventory](../vendor/automerge/MEWTUAL-PATCH.md).

The same patch exposes `root_value_metadata(key, limits)` for small trusted ROOT fields in an
untrusted document. Normal Automerge `get` already copies scalar content, so a length check after
it cannot bound large Bytes/String allocation. The metadata-only preflight uses the same current
unisolated winner, caps operation/key-column work first, and reads only kind/length columns. Metadata
alone cannot bound get's losing scalar decoding or actor-ID copy: bounded readers use `root_bytes`
instead, which enforces kind/length before borrowing only the exact winning Bytes slice. Pending
operations are left open; isolated views explicitly refuse rather than build a graph clock or
substitute current metadata. These helpers do not verify a roster signature or grant reader rights.

## Retained signed-log prefix inspection (30 October; production reader in progress)

`EncryptedDoc::signed_history_index(max_records)` captures an immutable upper bound of the private
append-only original log without cloning the graph or original payloads. The host prepays the
aggregate metadata quota, including tree/row/key overhead and the incremental hasher, and supplies
session, current full-key role, namespace and Actor/store authorization before every read. The
index grants none of those permissions. New appends do not restart the captured prefix; a restored
or replaced document has a new nonserialized allocation identity and refuses old references.

Each `advance` hashes at most 512 KiB, completes at most 128 originals, admits at most 512 KiB
of signature-preimage bytes and performs at most 16 signature checks. These are logical work
charges; the host's memory reservation separately covers allocator capacity. Oversized originals resume their
hash rather than encode/clone the whole frame. Large or unsupported verification terminates with
an explicit not-checked label. Pages contain at most 32 fixed metadata rows in complete-frame CID
order; exact detail chunks remain capped at 64 KiB. Identical complete frames deduplicate, whereas
different signatures, messages, concurrent branches and edits remain distinct originals.

Completion is **only this captured signed-log prefix**. It says nothing about unsigned/unattributed
applied changes, orphan queues, membership or full-ledger coverage. Graph observation and the
complete graph reader remains in progress. The bounded signed-original Actor/native/App consumer
is described above. A known row count must use completed unique
rows, not the physical captured record count. No getter closes an AutoCommit transaction.

## Native unlock generation contract (30 October)

`lock_session` returns `{ continuity_error, generation }`, where `generation` is the canonical
unsigned-u64 decimal text captured by that exact native lock registration, including when the
continuity save reports an error. `unlock` requires `expectedUiGeneration` as a String alongside
the unchanged passphrase and optional trace. Missing, noncanonical or out-of-range values refuse;
there is no fallback to the native generation current when the task finally starts. The value
correlates stale work and is not a capability: real passphrase verification still applies.

The first poll checks the supplied original generation before any await/authentication/KDF, and
that same value and original voice ticket flow through mounted authentication and cold restore's
existing final barriers. Cold first entry must establish a real native lock barrier too. The
frontend first joins and validates any prior barrier before retiring it, then obtains one fresh native
barrier with a null snapshot for each authentication. Null preserves native pending continuity bytes.
Only the still-current UI attempt may consume that completed generation; a rejected bridge result
retains the original JavaScript snapshot, and a malformed present result never falls back to a new
proof. Native scheduling order is not inferred from JavaScript call order. Close's internal saved
error report does not mint an unlock token, so its surviving window cannot reuse a cached old token.

## Critical UI continuity v3 (30 October)

This is the local sealed UI envelope, not a chat wire or typed-ledger protocol version. Native
accepts only versions1,2,3; unknown successors refuse. Native Send/Edit/Delete/Stop validation and
their retry bindings are unchanged. Ordinary mutation/Stop custody requires minimumv2.

Version3 protects retained Send payloads and reply IDs that older v2 frontends silently omitted.
The updated reader retains recognizable original requests within the existing count/aggregate
budgets, quarantines native-invalid payloads without positive/Stop dispatch, and supports explicit
lossless movement to nonretry saved copies. Native-valid replies beyond the older reader's128
UTF-16-unit bound also requirev3 before sealing. New admission validates complete native payload
bounds and well-formed Unicode before context/queue admission; it does not rewrite old originals.

When loading requiresv3, the original root's version is upgraded and a covering write through the
existing continuity-save chain must succeed before UI readiness or new frontend dispatch. Every
already-v3 load repeats that write: merely reading bytes left by a failed post-rename save is not
durability evidence. Failure preserves the sealed original for retry. Captured-session checks and
the ordered save chain prevent a superseded load from installing stale state. Later mutation/Stop
saves cannot downgradev3, including after its queues empty. This gate does not retract or fence
native publication of an original request that was already admitted independently.
Version3 is consumed by this recovery grammar; a future critical admin-review journal must use
a further successor or a separately sealed format that existing writers cannot overwrite.

## Durable chat covering-transaction effects (30 October)

Sync effect-aware commit/Stop/repair/fence APIs return ephemeral `ChatCommitEffects` only after a
covering snapshot is durably saved and its complete candidate installed. This includes implicit
repairs outside the selected request's channel. Exact newly committed Send metadata carries original
token/binding/context/channel/message ID/real change hash; no text, payload, new receipt or permission.
The application installs both recent-message and receipt-target bookkeeping synchronously before
lease release/reply/publication. Actor refreshes every affected channel, filtering unchanged actual
projections. Failed writes return no successful effects while retaining SnapshotNeeded repair work.
Existing public compatibility wrappers/native replies/persisted and signing bytes remain unchanged.
Receipt capacity counts the distinct live/possibly-installed token union, including never-authored
uncertain Stops. New tokens are refused at the cap, while exact existing negative retries and repair
remain admissible; covering merge and encoder independently enforce the decoder's existing count
limit before candidate/output allocation. No receipt is evicted or reclassified as absent.
Tracking is still bounded/session-local and intentionally forgotten after restart. Real Store/Actor/
quiet-peer effects regressions passed in the primary's five-test focused run, followed by the seven-
test app effects/cap batch and the sync cap regression. Actual effects reviews are clear. Current
complete-suite results and limitations are recorded in [HANDOVER.md](HANDOVER.md).

## Retained-history inspection primitives (30 October; partial consumer integrated)

`SignedOpFrame` borrows one immutable original SignedOp. Checked length, `visit_chunk` and
`read_chunk` reproduce the existing exact frame without a full encode allocation. A visit/copy
is at most64 KiB, supports the exact-end empty chunk, and rejects an out-of-range offset before
calling the visitor. The caller must preserve original record/revision identity across visits.
Legacy-only `verify_signature` bounds its contiguous preimage at256 KiB; larger/domain-bearing
records return explicit not-checked, while malformed keys/signatures return invalid. Even valid
does not prove group, epoch, membership or moderator authority.

`history_inspection::inspect_legacy_change` is a read-only raw observer, not admission. It checks
the64 KiB raw ceiling and separate actor/RLE/cell/predecessor/string budgets before parsing,
including actor-table reference bounds; checksum validation precedes expanded decoding. Results
are Decoded, Unsupported, TooLarge or Invalid. Refusal keeps exact raw bytes readable and changes
no document or ingestion policy. Expanded actor-name cloning has its own bounded cost beyond
the raw ceiling. These primitives supply no authorization themselves. The bounded Server/Actor,
native DTO and admin panel consumers are described above; complete graph/typed coverage is open.
## Closed initial owner restore (5 November; authored, unexecuted)

The opaque canonical generation-1 source captures `OwnerInitializationRestoreLimits` from the SAME
configured budget that issued its retained read fee. Private App restore consumes those exact limits
through `ChannelSync::restore_owner_initialization`; no later caller chooses a larger cap. Borrowed
outer/checkpoint metadata and owner-fact count scans precede the common decoder's first clone. Its
bounded MLS strategy preflights nested provider storage before provider allocation/SDK load, using
`restore_server_provider_bounded` once. Unsupported history, receipts, aliases,
responses and later tails refuse with `OwnerInitializationUnsupported`, preserving original source.
Legacy generic restore behavior and bytes are unchanged. Syntax-only signed-fact preflight is not
signature verification or authority. Exact original pin, Current, file/parent and head/writer barriers
still govern final transfer. This does not support generation-2 operation snapshots, SDK typed-heap
accounting, active-host resource admission or production activation. Eleven regressions are authored;
compilation/tests/builds remain paused. See the
[closed restore contract](communication-recovery/CHAT-OWNER-CHECKPOINT-RESTORE-BOUND.md).

## Dormant owner-fact semantic verifier (30 October)

`owner_facts::OwnerProfileExpectation::from_trusted_host` is explicit host trust configuration,
with no decoder or source-authentication claim. `verify_basis(Profile, OwnerBasisFacts, covered)`
verifies exact original root/admission/grant/basis and all selected same-root/realm target bundles
before returning ordinary `VerifiedAuthorityBasis`. At most65 direct target bundles/199 small-fact
signature checks; no recursive expansion, saved verified bit or rights inheritance. It returns no
admission/acceptance/finality/current-role/export permit. Existing action bytes and snapshot bytes
are unchanged; restore still requires original proofs again. The active adapter must obtain the
expectation from the mounted immutable pin, never a returned Profile/current roster. New tests are
authored pending primary execution; owner archive/canonical save and native activation remain gated.

## Dormant managed local authoring scope (29 October; not activated)

`sync::local_chat_scope` adds a strict optional snapshot tail and the existing opaque 32-byte
context's epoch-independent derivation. The native request/RPC shapes, v1 send/mutation binding
domains and v1 receipt encoder remain unchanged. Stable preparations explicitly retain original
signed bytes through the existing durable v2 format. Exact accepted legacy publication uses a
separate bounded alias in the new tail; its token, original context, binding and signed operation
do not change. Tail/alias decode alone never creates a runtime permit.

`ManagedChatScopeBinding` is a trusted Rust host seam, implemented in production only by the
opaque mounted-store `ChatAdmissionBinding`. Arbitrary implementations are not authenticated by
sync; a new production implementation requires authorization review. Saved labels and generic
cancellation channels are not issuers. Managed-vault consumers must call
`require_managed_chat_scope` before any await/run/publication, including no-tail legacy restore,
then validate independent lineage and complete saved-before-exposure initialization before binding.
The current desktop does not yet activate this integration. See
[`CHAT-STABLE-AUTHORING-SCOPE-NEXT.md`](communication-recovery/CHAT-STABLE-AUTHORING-SCOPE-NEXT.md).

Its base `ManagedChatScopeReservation` is also implemented by opaque Initializing preparation
and carries only original lifetime observation/revocation. Attach it before any Initializing owner
run; Current binding must match that same runtime dummy identity. The dummy allocation keeps no
publisher/Store alive. Weak negative handles target their original owner, never a logical-key
lookup, and invalidate all aliases without acquiring the admission/evidence writers. Captures
and preparations retain this original liveness; a private own-issued retry slot preserves exact
pre-rename debt without accepting a later revoked completion. The primary's isolated app/sync
all-feature test metadata check passed for this negative-custody source. Focused runtime passed
Store admission 16/16, scope 9/9 and join 3/3; it has no native activation at this checkpoint.

Trusted Store children can use `ChatAdmissionStoragePermit` while the outer admission writer
is already held. Its closed Initializing/Current mode, original Store/group/full signer, nonce,
revision, dummy owner identity and composed weak observer cannot be constructed from saved
labels. The non-Clone, nonserialized, non-Send permit is confined to a higher-ranked synchronous
callback. An owner-head saver must acquire its subordinate writer and revalidate the permit
immediately before I/O; recursively entering an admission API would deadlock. Initializing permits
cover private storage only; publication still requires the separately returned Current binding
after the inventory barrier, with the same runtime owner. Existing public storage callbacks remain
wrappers. This permit continuation is uncompiled/unexecuted pending primary validation.

The next classified-open source continuation returns opaque storage `OpenedVault` keys plus a
closed `VaultFormat` from the SAME authenticated wrapper bytes; a later raw header query cannot
replace it. Managed reads cross a real vault-root directory barrier. `ServerStore::open` validates
the bounded mandatory inventory before exposing a mount, refuses missing/corrupt managed metadata,
and refuses a legacy wrapper paired with already-issued nonempty lineage. Empty legacy staging
stays inert. `chat_vault_format()` exposes only authenticated mounted metadata, never a permit.
This continuation is uncompiled/unexecuted and does not activate defaults, classify a raw no-tail
Server by itself, or supply the still-required Store-backed restore/fresh factories/native hooks.

The tail has closed Active/Retired/Initializing phases. Initializing carries the exact reserved
domain/nonce while original recovery spans turns, has no aliases or runtime authority, and must
be saved before exposing that instance to any negative/background writer. Resume it against the
same sealed inventory reservation. Active requires every accepted old-context pending operation
to have its exact alias; unknown phases refuse. A later Stop may save in Initializing without
promoting Current. Host uncertainty repair must preserve the whole candidate and original custody.

Accepted legacy original recovery is resumable, limited per step to 128 archive entries and 512 KiB
of body comparisons per obligation, with at most 32 pending obligations. It reads exact retained
signed envelopes and never decompresses the archive during metadata staging. Advance staging
outside final save leases and retry unfinished work on another owner turn; missing/contradictory
evidence refuses whole promotion. A pending uncertain Stop must be repaired first.

## Inactive exact Delete approval contract (29 October; validation pending)

`ChatLedger::approve_delete(ActionId, VerifiedDeleteApproval)` attaches one opaque externally
verified positive decision to an already imported exact semantic Delete. It binds that action's
Create target, realm, full signer, basis and grant. Mismatches and unknown actions refuse without
state changes; identical normalized facts are equivalent duplicates. A missing approval is
`Pending(ModerationApproval)` and approval alone grants no ordinary member permission. Cross-author
Delete additionally requires ordinary SELF_DELETE and all existing dependency/causal checks; own
Delete keeps its existing SELF_DELETE or bare DELETE_ANY behavior. The unchanged three-argument
restore API does not restore approvals; callers supply them again before bounded advance can admit
moderation. No signing/snapshot/wire bytes or production constructor/decoder are introduced.


## Inactive typed-chat restore contract (29 October)

`chat::ChatLedger::restore(bytes, limits, &[(ActionId, VerifiedAuthorityBasis)])`
imports original signed evidence, applies externally verified authority to each exact
action, then requires explicit bounded `advance`. A missing parent's coverage stays
with its action; unrelated actions' coverage is never combined into one capped witness.
Decoding cannot construct authority. Snapshots are plaintext at this internal API;
native sealed persistence, certificate producers and live dispatch do not exist yet.
This typed-core API does not change legacy wire/persistence readers.
[Full contract and limits](communication-recovery/CHAT-TYPED-CORE.md).

## Durable local chat mutations (29 October; validation in progress)

Desktop edit/delete now require a retained caller token, original `expectedContext` and immutable
`target` returned by `durable_mutation_context`. Their responses use the send result envelope
and a closed disposition: `committed`, `stopped-before-commit`, `stopped-after-commit`, or `stopped-retired`.
`accepted` requires a durable committed operation/no-op. A pending storage reply never authorizes
renderer acceptance or a PERSISTED diagnostic. Exact saved receipts replay before target/role
reads, while every ordinary uncommitted mutation repeats current membership, target and permission.

`stop_durable_chat` binds the complete original send/edit/delete request. It saves its terminal
before releasing the native reservation. Saved operations remain additive history. A same-text edit
saves real frontier heads and creates no signed change or edited timestamp. Durable-chat storage
stays v1 byte-for-byte for legacy send-only rows and becomes sticky v2 for mutation/no-op/explicit
Stop. UI continuity v2 is likewise sticky, so older readers reject rather than replay edit text as
a post. A `stopped-retired` result means a vault-sealed numeric-server/exact-token retry fence was durably saved after the
original Actor was absent; whether the original request committed is unknown. Its history may
already have been sent/applied. Retired fences survive Leave and are globally bounded/non-evicting.
Positive native final custody checks them, and restored matching saved publication/reservations are
stopped and saved before Actor spawn. Malformed fence state refuses admission/restore. A visible
post-rename fence is rewritten before any durable Stop acknowledgement. The low-level
`Server::edit_message/delete_message` APIs remain non-durable compatibility APIs.

## Admitted operation31 draft (29 October; uncompiled)

The admitted physical profile has separate version12 SetupAck/Register/Observe/
Cancel Control and fixed10/59-byte request/response codecs. SetupAck is g0 only;
all other kinds are nonzero. It never routes through old Status/operations1–30.
The separate Slot retains affine Root/native capacity, not role/Ready/SDK-return
authority. Native guards/tests/review remain pending; the trusted driver sender
is not connected. [Exact grammar and custody](communication-recovery/VOICE-ADMITTED-SLOT.md).

## Distinct admitted native ledger claim (29 October; inactive)

`reserve_admitted_parent` reserves one actual32-slot ledger position/serial for
the original admitted published key, physical Session identity and generation.
The affine claim has no Existing lookup, Row or effect API. Future Slot attachment
must separately recheck NativeActive/UI/current selection; future consumption
must move the SAME stamp/payments. [Exact scope](communication-recovery/VOICE-ADMITTED-NATIVE-PARENT.md).

## Admitted protocol support (29 October; focused draft, OFF)

Root has distinct endpoint and direct-helper ensure/refresh/observe APIs. Only the
actual selected NativeActive original/Presence may create a query; endpoint evidence
comes from its original Watcher. Opaque refresh identity closes q1 before q2 source
publication. Observed feature bits are historical observations, never Availability,
consent or reservation. Twelve focused cases pass. Opaque HelperOwner/SourceOwner
aliases now retain the SAME outside Group payer; they dereference the ledger body,
never its Arc. Actual body/header destruction precedes payment return. The complete
Group graph prepays4KiB, including empty-ledger and counter-backing custody, even
while OFF. Focused ownership checks pass; strict lint/full integration remain pending.
[Exact API ownership and pending gates](communication-recovery/VOICE-CONTROL-QUERY-SUPPORT.md).

## Voice route ownership (29 October; focused passes)

First fallible Root voice attachment prepays4KiB for the shared64-row route registry
before publishing VoiceRuntime; subsequent attachment reuses it. No wire or public
Source API changes. Route rows retain the original Lower/verification sponsor until
actual route destruction, then release it outside guards. The plain registry fee
survives Vec deallocation. Prepared/driver owners keep the SAME payer after authority
even after Root retirement; public rt signatures and wire bytes are unchanged. Quiet
housekeeping releases idle process-wide Crypto custody. Crypto/Forward/route caps stay unchanged; see
[the exact scope and pending validation](communication-recovery/VOICE-ROUTE-REGISTRY-CUSTODY.md).
## Inert admitted neutral preparation (29 October; inactive)

`ChannelSync::prepare_admitted_voice_admission_step` accepts the actual original
admitted grant/activation, optional exact admitted observer, generation and original
RPC payment. It takes no peer/role. `AdmittedAdmissionPrepared::into_parts` returns
the affine registration independently of a later neutral-capacity refusal; native
must retain it for exact retry. `None` requests a new registration and does not
recover a lost native reply. These types cannot become an Existing HIGH preclaim.
No public consume, role binding, Availability, Ready or RTC permission is supplied.
See [the exact contract and remaining consumers](communication-recovery/VOICE-NEUTRAL-ADMISSION.md).

## Admitted native key commands (29 October; inactive call path)

The main webview has seven distinct commands: `prepare_admitted_voice_owner`,
`activate_admitted_voice_owner`, `acknowledge_admitted_voice_activation`,
`admit_admitted_voice_join_key`, `publish_admitted_voice_join_key`,
`acknowledge_admitted_voice_key_publication` and `settle_admitted_voice_join_key`.
They select only the issuer-sealed admitted profile. Existing command names cannot
adopt these owners, keys or grants. Admission freezes one executor/permit/join and
publication validates and freezes the original uncompressed P-256 public point.

Publication returns a closed JSON union tagged `kind`: `accepted`, `rejected`,
`closed` or `not-started`. Every variant identifies the original owner, executor,
permit and join; accepted additionally carries `keyRef`. Known Root refusal is
distinct from work that closed without a known outcome. A missing record proves
nothing. Historical accepted output does not grant present-time admission or RTC
permission. Explicit result acknowledgement precedes SDK settlement in the browser,
so a lost acknowledgement reply can recover the original retained cell.

Broker ABI52's `selectAdmittedJoinKey` uses a distinct opaque key handle and the
exact branded `voiceAdmittedJoinKeyNative` adapter, sharing the existing bounded
provider queue and ledger. The brand prevents accidental mixing, not hostile code
in the same JavaScript realm. No private key crosses IPC. These commands and the
browser adapter do not implement the operational agreement/KDF/Ready/RTC path.
See [native custody](communication-recovery/VOICE-ADMITTED-KEY.md) and
[browser custody](communication-recovery/VOICE-ADMITTED-BROWSER-KEY.md).

## Admitted key presence (29 October; draft, inactive)

Trusted Root `start_admitted_voice_presence(grant, original, join, point)` accepts
only the exact current selected NativeActive original and canonical native tuple.
Exact retries return an opaque historical AdmittedPresenceReceipt; changed tuples
refuse. Its `matches` authenticates original/Weak grant/tuple identity without granting
present-time permission. Native supplies prior on-curve validation and rechecks its
current Handle before a positive reply. Shared discovery adds no wire profile claim,
renderer signer or old packet authority. Full operational round consumption remains
open; see [the scoped contract](communication-recovery/VOICE-ADMITTED-PRESENCE.md).

## Trusted call activation (29 October; inactive call path)

`ServerActor::prepare_admitted_voice_call` returns one original inert Root pair and its
paid exact-Actor control. Selection/clear publish canonical outcomes through original Work
and real retirement, not an invoke waiter's lifetime. The distinct native commands
above now connect this adapter. Existing key/endpoint APIs cannot consume its admitted
grant. These APIs supply no operation31, agreement, Ready or SDP/RTC permission.

Native result recovery reuses one canonical Cell. Explicit ACK and actual Root/argument/
execution return are separate requirements for Forget. Recovery requires equality with
the exact current checked serial on one shared return stamp; future/stale values and
overflow refuse. `Closed` and Stop ACK mean terminal effects are fenced, not physical
task/permit return. See [the activation contract](communication-recovery/VOICE-CALL-ACTIVATION.md)
and [mailbox contract](communication-recovery/ACTOR-MAILBOX-RETIREMENT.md).

## Normal Actor stop versus command return (29 October; focused checks pass)

`ServerActor::stop_and_wait` acknowledges terminal first-effects closure. `AppEvent::Closed`
also does not certify mailbox, callback or task return. Normal Actor task completion joins
the SAME closed mailbox's outstanding pre-close permits and drops late commands through
their existing negative destructors, even while ordinary handles remain alive. No command
is applied during this final drain. No API/wire/payment limit changes. Abort/panic cleanup
does not gain that join guarantee; see [the custody note](communication-recovery/ACTOR-MAILBOX-RETIREMENT.md).

## Exact media request closure (29 October; inactive)

Positive native media requests carry a private exact-peer/driver snapshot into the
existing physical framing checks. It is not renderer/native wire input or new authority.
Individual Close fences queued or encrypting requests before first fetch, while original
Close/Release/history recovery and indexed siblings retain their existing routes.
Retained broker ABI51 refuses ABI50 and earlier without publishing a second pool or
waking incompatible work; original cleanup remains callable. Public method signatures,
native command/wire formats, deadlines and caps are unchanged. See
[the scoped contract and tests](communication-recovery/VOICE-MEDIA-PEER-FENCE.md).

## Admitted wire codec draft (29 October; no public interface)

The private `voice_v2::admitted_wire` leaf implements borrowed signature/syntax views
for proposed tags7/8/9, fixed A503/R and transcript/KDF input bytes. It adds no production
signer, envelope/Source adapter, IPC operation or native admission proof. Existing enums,
tags1-6, SDP profile1 and their canonical encoders are unchanged. New profile2 is accepted
only inside this inactive separate grammar. See [the codec note](communication-recovery/VOICE-ADMITTED-WIRE-CODEC.md)
for exact draft Terminal allocations, limits and unimplemented operational contracts.

## Local V2 budget and native parent claim (28 October; inactive)

`voiceBrowserBudget(groupKiB)` accepts safe integer KiB values from 256 through 1024.
The default is 512 KiB/group; the aggregate stays 2 MiB and an individual generic job
stays at most 256 KiB. Copy caller fields once into the original immutable ledger policy
before work allocation. `windowVoiceCryptoBroker` ABI51 refuses older brokers or a changed
requested policy without replacing the original ledger. Original cleanup remains callable.
No settings UI/persistence or live resizing is provided. Peer/server metadata is not a
source for this local policy. `nativeConfiguredAdmissionAppCalls` selects admission mode
before channel construction and preclaims after the original29/30 pre-ACK probe; its
App `ready` still asserts bootstrap only.

`Ledger::reserve_parent` is native-only and returns an affine inert claim bound to exact
Ledger, selected allocation, physical Session and generation. It holds a checked serial,
one of the same32 ledger positions, Row2,304 bytes and the original PreparedPhase2KiB.
It supplies no selector, Action or consumption API. Every allocator excludes its stamp;
actual owners/payments return before reuse. Current native Reserved requires this claim
and original Root capacity. Version11 bytes are unchanged, so an older version11 Reserved
reply cannot establish support for future operational native-row consumption.

`ReservationRefusal` is fixed historical diagnostic data from the deciding Resources
mutex: requested bytes, original group/process counts/limits and cap/table/invalid flags.
It contains no group identifier or owner and is never serialized to peers/renderer.
The observing SDP preparation preserves all existing admission and ownership checks.
Native harness records it only after unlocking, keyed to original parent and physical
request; absent/contended observations confer no result. It grants no admission/refund.

## Local native capacity Control (28 October; implementation draft, V2 inactive)

Physical operation30/version11 is distinct from mode-only operation29. Its exact10-byte
request is version11, kind0/Register or1/Observe or2/Cancel, then a nonzero big-endian u64
capacity generation. Header admission requires Control class, the SAME physical Session
logical ID and26 ciphertext bytes before counters or RowId parsing. The encrypted body
uses only version11; no mode/legacy decoder fallback exists.

The59-byte response is version11, state, echoed requested generation, canonical generation,
cancellation floor (three big-endian u64s), incarnation-present0/1 and32 public Root-RNG
incarnation bytes. Absent bytes are zero; present all-zero randomness is valid. States are
0/Unstarted,1/Preparing,2/Waiting,3/Reserved,4/Closing,5/Returned,6/Closed,7/Uncertain,
8/Superseded. This is a capacity observation, not Ready, peer orientation, a native ledger
position, bilateral agreement or RTC permission. Mode29 continues to use ordinal1;
capacity30 uses its independently advancing generation.

All30 requests require an existing admission-mode pin. Register additionally requires an
uncanceled pin and completed setup ACK. Observe creates no work and never selects a mode.
Cancel/Observe remain available before ACK, after canceled pin and after End. Register's
local capacity refusal projects retained state; it does not manufacture a return receipt.
Skipped/future/wrapped ordinals refuse before floor mutation; a previously staged immediate
successor remains observable when whole-session close wins before Pending installation.

Reserved refers only to requested==canonical, current matching original capacity and no
reclamation. Returned requires the requested generation's actual owned work/output/capacity
return plus its cancellation fence. Superseded requires requested<canonical and floor>=requested;
canonical advancement already certified that old return. Closed requires terminal fencing
AND Slot collection. Closing/Uncertain, Unstarted and Waiting are not return certificates.
None of these certificates proves browser SDK/IO drainage or task/Actor payer refund.

Browser codecs bind the echoed request and full-width ordinals, reject changed present
incarnations, and allow omitted destroyed identities only on negative snapshots. The retained
owner must preserve its remembered identity across omission. Intrinsic fixed views and32-byte
numeric copying prevent caller properties/subarray/species from substituting unauthenticated
or unbounded input. Shared Rust/TypeScript vectors are included in the container context.
`VoiceCryptoBroker.nativeAdmissionChannel` fixes mode before constructor publication and
completes/recover mode29 before ACK9 in the same serialized turn. Remounts coalesce only
the exact selected key/native adapter/transport/mode; a retained pilot cannot be upgraded
or vice versa. `preclaimNativeNegotiation` installs its paired kind/ordinal before any
subscription callout on this mode. `nativeNegotiationCapacity` exposes only the current
authenticated capacity snapshot. Public retirement detaches immediately; its private
negative driver retains the original128KiB and twelve rows until native Returned,
Superseded or Closed AND actual physical/driver/cell/unsubscribe return. Closing/Uncertain
never refund. The SAME separately paid8KiB Session coordinator keeps the remembered
incarnation across omitted negative identities and increments only after actual return.
Unstarted retries Register at the same ordinal; no observation buys a new native task.
Mode29 End cancellation always uses ordinal1 before capacity30 cancellation. Fresh Register
rechecks original owner/claim/ordinal before first fetch and after every SDK await. Only
negative operations retain post-retirement routing. Pilot conversion/work/lifecycle refuse
this mode. Retained broker ABI49 uses the unchanged window symbol. Signed Ready, native
ledger/SDP/RTC integration and production activation remain open.

Before ACK the admission constructor also requires a pure30/Observe1 probe with exact
Unstarted/request1/canonical0/floor0/absent-incarnation. Mode29 support alone does not
establish capacity30 support. Lost/unsupported/malformed probes cannot ACK or charge
a128KiB/twelve-row preclaim; the original channel remains recoverable/closable. Probe
success is capability metadata, never capacity, Work, Ready or future availability.
ABI49 refuses retained pre-probe48 producers without replacing their original cleanup.

The admission coordinator pays separate one-shot cadence/IO-deadline custody. Unknown
schedule results retain their original callback; failed cancellation retains its original
handle. Only IO terminal finally publishes its cancellation retry guard, so availability
cannot disarm a live5s deadline. A separate fault observer promptly fences positive work
and aborts the captured original controller; notification does not join timer or fetch
cancellation. Frame return joins both. Inline/invalid cadence waits for explicit availability
instead of certifying elapsed time. Clock faults permit one immediate negative recovery
transition, then no automatic polling until availability/End. Pre-ACK faults close the
original channel even when no browser preclaim exists.

## Native admission custody draft (28 October; V2 inactive)

The bootstrap Row now retains a canonical generation, cancellation floor, exact Actor Work,
one original affine outcome and the same Root registration across capacity retries. This
API is exposed by the fixed Control adapter above. One persistent8KiB task owns the
physical Session's actual native position. Repeated Register observations coalesce; local
Busy retains the same candidate and host nudges do not requeue an accepted invocation.
Per-generation Returned certifies that generation's work/capacity return, not task refund.

Final attachment rechecks actual mounted/unlocked state, selected owner, original server
instance and exact Session/generation under UI -> Coordinator -> Row. Ordinary Cancel
preserves the registration for the next canonical generation. Whole-mode/End closure is
terminal. End fences first effects before collection and preserves authenticated Control
while original work remains. Unexpected task destruction retains its same position/funding;
negative recovery and shutdown drain original owners outside native guards before release.

Operation29/version10 remains mode-only. The operation30/version11 adapter is described above;
native ledger reservation and signed Ready remain open. Existing
Row metadata was8KiB at this draft; the29 October complete retired-Session
inventory correction now prepays10KiB. Control12KiB and all group/process limits
remain unchanged. V2 stays OFF.

## Local admission mode selection (28 October; V2 inactive)

Physical Control operation29/version10 uses the exact Session as its header logical ID,
with10 plaintext bytes: version10, mode0/Register or1/Observe or2/Cancel, then big-endian
u64 ordinal. Canonical native admission currently accepts only ordinal1. The18-byte reply
is version10, state0/unselected or1/pinned or2/canceled or3/closed, selected ordinal and
cancellation floor as big-endian u64s. It proves neither Root registration nor capacity,
native ledger availability, peer orientation, signed Ready or protocol effect.

First Register OR Cancel selects admission only before original setup ACK. Selection and
ACK serialize under the same native Row.state. A first post-ACK selection refuses without
mutation; exact existing selection survives retry/ACK/cancellation. Observe never selects.
Pilot producers require ACK completed and admission unselected at final publication.
The capacity-only browser constructor above selects this mode; production activation
remains off. This local operation number is not a P2P wire kind.

## Actor admission invocation draft (28 October; not native IPC)

`AdmissionRpcPermit` reserves a fixed4KiB from the canonical selected group/pool.
Root checks exact pool/scope before minting. `prepare_voice_admission_step` returns an
affine registration independently of HIGH capacity failure; an existing observer never
requests a replacement registration. Neither output is native permission.

`ServerActor::try_queue_voice_admission` is nonblocking. Publisher `accepted(work)` must
install exact custody before enqueue. `completed(result, work)` stages the same original
outcome synchronously outside Root Group/Policy guards. `refused(error, Some(work))`
marks never-entered queued/prepared destruction; None marks pre-enqueue refusal. Actual
retirement follows that callback. `VoiceAdmissionWork` gives exact identity and callback
retirement observations only. The native Publisher's Drop after Root entry must preserve
uncertainty; it cannot report absence or remint. Native must separately validate the
concrete Publisher inventory, canonical Session/generation and final UI fence. The
canonical native capacity adapter and its wire grammar remain unimplemented; mode-only
operation29 above supplies neither capacity nor live readiness.

## Root admission preparation (28 October; draft leaf, not live IPC)

`ChannelSync::prepare_voice_admission_session(grant)` mints an opaque affine
`RootAdmissionSession` for the actual current participant. Native canonical Pending
must coalesce that call and retain the same owner across lost replies; calling it
again intentionally creates a different registration. `observer()` retains the
same paid core. Scope/local identity, join/key, leases, epoch and concrete pool
identity come from the Root, never a renderer. Owner Drop closes registration.

`reserve_voice_high_preclaim(grant, observer, generation)` reserves HIGH layout
only after reborrowing current LocalJoin pools and rechecking the original registration.
The result has no action/effect/consume API. `cancel_through(g)` is a negative-only
monotone fence; native must validate its canonical expected ordinal first. Zero refuses,
MAX exhausts registration, and stale cancellation cannot clear a later generation.
Neither cancellation nor a false current observation proves actual capacity return.

No Actor/IPC command, signed availability, native ledger row, bilateral round or
production call is implemented by these APIs. HIGH capacity does not establish the
future requester's DeviceId orientation. The separate3KiB payment covers a measured2,168B
Windows graph including complete watch allocations. All86 focused admission tests
and strict Root Clippy pass; complete suites remain pending. Existing wire grammars
and Broker46 remain unchanged on this Root-only leaf.
## Browser preclaim contract (28 October; Broker47, V2 inactive)

`preclaimNativeNegotiation(owner, channel, key)` returns an opaque inert capacity
handle with only pure state inspection and negative retirement. It coalesces the
original allocation; no deadline, timer or native availability follows. Existing
128KiB/twelve-row/group intake capacity is paid before publication/subscription.
`nativeDerivationFromPreclaim` accepts only that broker's exact original handle and
selected key/channel/negotiation. It transfers the same envelope into the ordinary
authenticated Input path; it cannot manufacture a native Action or bypass its checks.
Validation refusal leaves an unstarted claim reusable. Successful conversion starts
one original15s window and returns its actual Intake handle; subsequent retries retain
that Intake. The old preclaim handle becomes detached and cannot close its replacement.
End joins actual conversion/callback dispatch before refunding. Native canonical
Session/ordinal registration and signed bilateral admission remain separate requirements.
The retained broker ABI is47 on the same window symbol; older ownership requires reload.

## Compact local media encoding (28 October; App V2 inactive)

`VoiceMediaEncoding` stores a private canonical226-byte original request and an
independently materialized parent row. Its methods preserve Control28/version9 bytes
and return fresh226/82-byte bodies; disposal invalidates only that private template.
The media driver creates it after publication, repeats End's close fence, then clears
full-original ownership before RPC. Its timer forwarder has a separate lexical scope.
This is local storage/encoding only: fresh authenticated Current, exact PC adoption,
actual cleanup joins and the unchanged8KiB media payment remain required. The640-byte
component inventory grants no extra capacity or audio partition.

## Detached capture payment (28 October; inactive composition)

The internal capture budget returns `release`, one-shot `trackTask(actualFinalizer)` and
`noTaskEntered`. The helper tracks its original void finalizer immediately after publication,
before deferred SDK entry. Neither absence of a task nor timeout permits no-task completion
after construction. The payment has no broker/Call/native-owner/channel/SDK backedge and
stores no Promise. Fixed-group custody joins both actual finalizer return and capsule release.
The same4KiB process pool can conservatively bind one active and one orphan group, sharing
same-group references; its8KiB capsule remains charged to the immutable original group.
All ordinary broker work and detached payments use the same ledger and unchanged limits.
This internal contract adds no IPC/wire authority and is not yet an App audio factory.

## Inert V2 capacity contract (28 October; candidate, inactive)

The opaque affine `ChainCapacity` has no Clone, serialization, budget accessor or renderer
command. Internal reserve takes exact Resources/action/packet pools, group and role, and
creates capacity only. Internal consume requires the caller's CURRENT pools again, a live
native Binding and matching group/role. A replacement LocalJoin has fresh packet/action
pools; equal labels cannot adopt the previous join's prepayment. Validation compares owners
without borrowing/refunding positions. Successful consume charges no new ordinary bytes and
moves the original Binding deadline unchanged. Failed validation or abandonment returns the
original owners; it grants no browser, engine, packet or RTC authority.

The same private group claim must accompany Workflow, independent preparation/transfer and
Exchange. Fixed history and retirement observations do not retain it. Exact registry stamps
never cross IPC or the wire. Metadata remains funded through the final publisher and Box
deallocation. The existing Ready4KiB fee stays held while genuine old work owns the claim.
No wire/persistence/profile or IPC change is made. Native preclaim registration, bilateral
Request/Grant/Commit and activation are not provided by this API; App V2 remains OFF.

## Owned microphone device setting (27 October; inactive)

The capture helper materializes admitted device IDs in bounded numeric UTF16 chunks after
its original8KiB fee and before asynchronous SDK setup. Pending constraints cannot retain
a large caller substring backing. Code units remain exact. Copy/join/SDK inventories are
6080/6432/5664 bytes under the unchanged8192-byte capsule; fixed4KiB pool/caps are unchanged.
End during copying prevents SDK admission, and proven pre-SDK copy refusal releases only
the exact original capsule. Broker46/facade3 and native/wire formats are unchanged. V2 does
not construct the helper yet; actual private media Current/PC provenance and audio wiring
remain required. Logical owned graphs exclude borrowed synchronous input/opaque VM heaps.

## Bounded RTC string copies (27 October; Broker46, inactive)

The existing five-field local-settings contract is unchanged. After length admission,
URLs/usernames/credentials are materialized in256-unit numeric chunks before parsing or
snapshot retention; UTF16 code units are preserved exactly. No source graph or substring
backing is retained. Invalid lengths refuse before copying, and End during a copy refuses
publication. Snapshot inventory now includes bounded copy/rope metadata and serial scratch
under the unchanged64KiB fee. Broker46 refuses retained45; facade bundle3 is unchanged.


## Source audio profile contract (27 October; Broker45, inactive)

`VoiceSdpRtcOwner` now enforces `voiceAudioSdpShape` after its existing byte bound and before
HIGH's constructor/remote SDK call, and on gathered local output before export. Answers
retain the original offer's MID/protocol. The supported frontend shape is one nonzero UDP
RTP audio section with MID/rtcp-mux and optional matching singleton BUNDLE. This does not
add a native/wire audio-profile guarantee or validate ICE URLs, codecs or DTLS.

The private Source caches only independently materialized ASCII MID/protocol metadata:
224 bytes inside the unchanged 16 KiB book. Temporary parser/answer scratch is separately
counted in the serial text stage. The exported byte constants document that inventory;
they grant no new capacity. Broker45 refuses retained44; facade bundle3 has no shape change.
Original owner/PC/configuration identity, actual SDK joins and cleanup remain required.


## RTC answer preference and audio helper contracts (27 October; inactive)

Broker44 requires reload for retained43 code; facade bundle3's shape is unchanged. The
original HIGH answer now uses the SAME single audio transceiver with preferred sendrecv,
after fresh native14 and before setLocalDescription. No new round, sender track or native
capability is created. Runtime currentDirection still decides the supported media direction.

`VoiceAudioCapturePool` is an internal, currently unconstructed helper: the future broker
must prepay its4KiB fixed window inventory and accepted-group binding before session creation.
Its lazy8KiB capture payment must be a synchronous atomic shared-ledger/group adapter,
never a Call/native/N/Phase closure. It snapshots actual independent media status/shared
clock, and its detached OS request retains only paid SDK inputs and its original capsule.
End permits a new listen-only selector; pending/failed old cleanup keeps the original fee.

`voiceAudioSdpShape` takes original already8KiB UTF8-bounded text and returns only frozen
MID/protocol metadata. It rejects extra/rejected media sections and unsupported framing,
requires one audio MID/rtcp-mux and optional matching singleton BUNDLE, and checks answer
MID/protocol against the offer. Its UDP-only frontend profile leaves full negotiation to
the SDK; caller currentness/runtime receiver checks and production wiring remain required.
`test:voice-rtc-browser` checks actual browser direction negotiation with controlled
admission. It requests no microphone and is not native/WebView/physical acceptance.

## Configured App-call factory (27 October; Broker43, facade3, inactive)

`nativeConfiguredAppCalls(native, selected, ipc, source, transport?)` explicitly selects
configuration support; the existing `nativeAppCalls` keeps its unconfigured contract.
`windowVoiceAppCalls(invoke, host?, source?)` retains the exact source/broker allocation.
Older broker APIs and retained facade bundle2 require reload; invalid source values
refuse without falling back to direct ICE. A source must read only local device settings
and must not capture old call/native/negotiation state. App does not yet instantiate it.

The synchronous source returns `stun`, `turn`, `username`, `credential`, and `policy`
(`all` or `relay`). Capture reads only these fields once, bounds their combined strings
to4096 UTF16 units, admits at most8 URI tokens, and never retains the returned graph.
Relay-only requires TURN and omits STUN. Bad settings refuse with credential-free errors.
Native14 still controls the PC/Ready/profile boundary; it does not authenticate URLs.

The separate64KiB fee is charged before constructors/callbacks, bound to the accepted group
before capture, and retained through actual lease/SDK/native/cadence cleanup. Fixed process
payment remains for window lifetime. Frontend256KiB/group and2MiB/process caps are unchanged.
Internal opaque leases expose no settings or PC. Loan return is negative custody release,
not a present-time native/media grant. Source-to-media transfer preserves the same PC/loan.

## Root history validation completed (27 October; source daf4ca91, App OFF)

The terminal Root-history implementation below now passes complete validation: Root3691
passed/24 existing ignores; native890 library+5 ACL passed; frontend3101 passed. Strict
Root/native Clippy, both formatting checks, native cargo check, current-native construction
scan, no-ambient, frontend static checks and production build35.22s pass. Root ran on the
byte-identical runtime/Cargo/lock/toolchain inputs in the warm custody checkout. Native and
Root gates ran serially; the full Root run finished27 October00:46 UTC. Read-only design,
adversarial review and re-review have no remaining actionable finding.

Fresh dependency audit still FAILS inherited RUSTSEC-2026-0387/crypto-bigint0.5.5; no waiver.
No setup/window/send/friend change was made, so startup/flow gates were not rerun for this
inactive slice. Actual authenticated-facade WebView, production App/audio/renewal, member
media relay and combined/physical acceptance remain open. One desktop is available.
This supersedes the older pending-gate status below for source daf4ca91 only; later browser
changes require their own checks. It does not enable V2 or complete the programme.


## Original Plan Root history collection (26 October; inactive, gates pending)

Trusted Rust `ProtectedCryptoPlan::action_history(&PlanRetirement)` captures an opaque
one-pointer `PlanActionHistory` only for the SAME allocation after irreversible whole-plan
closure and actual old/successor drainage. Native retains it in the independently funded
media entry before parent removal. `request_collection()` is permitted only after native
checks its exact issued-and-ACKed Plan-kind proof AND its removal scratch really returns.
The method merely latches existing Root maintenance work. `is_collected()` requires that
request, zero actual fixed funding owners and continued real plan drainage; no current
lease/Clock/renderer boolean substitutes for that observation.

Mode8's positive receipt now certifies native row destruction AND actual Root fixed-record
return. Capacity is retryable on the SAME capability. Once requested, forgetting is
irreversible: registered-action wrappers can refuse after unlinking while external owners
still delay completion. Direct historical metadata on their actual Action remains. No
new wire fields, cap/attempt/identity/deadline resets or new actor RPC are introduced.

## Native call facade (26 October; Broker42, App inactive)

`windowVoiceAppCalls(invoke)` retains the exact native adapters/broker/controller across
remounts; changed invoke or incompatible retained code requires reload. Its version2 retained
bundle stores the actual broker allocation. Cached lookup also validates that broker's API/
version before reuse; an absent/null/swapped slot refuses BEFORE constructing any pool.
The broker reference is sampled once, including for unsupported accessor-backed bundles.
Version1 facade state requires reload; original negative cleanup remains available.
`prepare(server,
room)` returns an opaque call with `start`, `resume`, `close` and a fixed phase snapshot.
One active/closing original is retained; an equal room reuses it and a conflicting room
cannot allocate until actual closure returns. `start` coalesces; uncertain activation
retries only its original candidate. `close` is negative first and joins actual work.
`ready` records authenticated channel/bootstrap/lifecycle installation only: no current
native/RTC/media or connected-state authority is implied. App must close originals on lock,
room replacement and teardown. The App does not yet instantiate this facade.

`retireNativeOwner(originalOwner)` coalesces exact-owner teardown and finds internally
published keys/channels even without a returned handle. It joins actual key settlement,
queue-job return/release and channel collection, not an early retired observer outcome.
No generic plaintext IPC, native command, wire field or allowance is added. Broker41 HMR
requires reload. The facade's separate8KiB process reservation remains for window lifetime;
its accepted-group charge is released only after complete original cleanup.

## Broker41 failed media cleanup (26 October; inactive)

`retireFailedNativeNegotiation` also accepts its exact attached un-compacted media allocation.
Plan/generation/driver identity must match the registry; stale or foreign records cannot
select another peer. Calls coalesce across owner and SDK callbacks. Completion joins actual
media/SDK/framed work and original native releases and Plan-final/ACK; a void return after
End or a compaction winner grants no fresh negotiation. Advancement still checks its full
original quiescence/history barrier. Session counters, fixed history and native budgets stay.

`VoiceNativeMedia.close` publishes its private closed/status state and owning negotiation's
negative state before source/SDK/cancel callbacks. A throwing observer still runs actual
close attempts; refusal retains debt for joined cleanup. Broker40 HMR requires reload.
The native wire/API is unchanged. Native execution of this browser extension is pending;
controlled RTC evidence cannot establish actual WebView audio or production App activation.

## Root whole-plan latch (26 October; private runtime state)

`retire_all` additionally makes this exact plan's old confirmation caches terminal.
`close_successor_effects` remains key-only and does not stop old confirmation retries.
The private monotone flag fits the existing fixed PlanBinding payment; chain metadata
guards pass. No wire/persistence field, opcode, public capability or capacity is added.
Maintenance preserves established pairs, replay/counters and independent SDP/media.
Source authority checks the latch even before Control actually closes; idle-record removal
cannot replenish a source attempt. Actual Input/Source/Lower/ACK custody still gates drainage.

## Broker40 original Plan closing intent (26 October; inactive)

`close-plan` can now latch its SAME original Session intent while nested custody awaits
Release. This is an irreversible closing operation, never a harmless readiness query.
Original parent Return/settlement, closed children, exact selection/Session, final-kind
and native media/Source gates remain. No new opcode, field, attempt or capacity is added.
Its Pending reply certifies only the closing fence. Issued proof/ACK still require complete
original release and actual drainage; direct history and fixed row payments remain.

Original Claim/key/storage/SDK requests recover installed history after closure. Missing
frozen history returns Unauthorized before Actor preparation; it cannot create an absent
obligation. Unreleased Claim history is Closing/remaining0. Browser failed-plan cleanup
uses these admission-shaped requests only after exact authenticated Plan Pending/final IO
and its body-clearing finally have returned. An ambiguous/Capacity/wrong-kind fence reply
must repeat the same intent first. This supersedes Broker39's uncertain-admission quarantine
for attached plans with no per-N media record; all other restrictions below remain.
HMR broker39 requires reload. App activation and physical acceptance remain unfinished.

## Broker39 failed-plan retirement and outstanding work (26 October; inactive)

`retireFailedNativeNegotiation(owner, channel, originalPlan)` is negative-only for an attached
original plan with no per-N media record. Calls coalesce. A void return is not a fresh grant;
`advanceNativeNegotiation` requires exact Plan-final/ACK, actual worker return and the full
old-generation quiescence barrier. Uncertain positive admission remains retained/quarantined;
owner/Session End still owns its cleanup. Fixed chain/action history and Root budgets remain.
Broker38 HMR requires reload. This must ship with the matching native outstanding-work
semantics before production activation; an older backend can keep returning retired metadata.

Native `readWork` now selects outstanding work. It omits exact parent/descendant subtrees only
after original Plan-kind final issuance and ACK certified full retirement. Pending, unissued,
unACKed and Phase-kind histories remain visible/blocking. Direct original history lookup is
unchanged; absence from `readWork` never proves browser cleanup. Wire fields/opcodes are
unchanged. Both queries refuse Capacity on certification parent/child try-lock contention;
the projection's chosen-descriptor/index locks retain their existing blocking behavior.
Immutable issued proof avoids reinterpreting Root try-lock contention as an
unretired historical parent.

## Broker38 lifecycle observer (26 October; inactive)

`observeNativeLifecycle(owner, channel, selectedKey)` requires the same live original
selected key/channel/owner allocations and authenticated Ready setup. Repeated calls return
the same observer. Its `close()` stops and joins scheduling, not native uncertainty or the
Session itself; normal channel/owner End still owns cleanup. The one 2 KiB lifecycle graph
is admitted before publication and stays charged until Session collection. Broker37 HMR
state requires reload. Native IPC/wire grammar and existing effect grants are unchanged.

Scheduling snapshots contain only an opaque generation, public plan handle and closed
stage enum. A void leaf return may be busy/refused: the scheduler reobserves actual state.
The PC scheduling getter reports retained history only; it cannot authorize RTC mutation.

## Variable capacity admission before Derive (26 October; inactive)

Protected chain creation can now refuse for its complete variable192KiB core plus32KiB Ready
requirement before publishing Derive. The confirmation lender still permits only96KiB through
a private direct escrow. `prepare_sdp_capacity` reuses the SAME core/Ready; it cannot allocate a
second224KiB ordinary envelope after Finish. Its fallible metadata/slot admission remains a
proven local refusal with no attempt refund or deadline extension. An untransferred prepared
value does not own close rights. Actual transfer repeats allocation identity and moves the
single closing owner to the affine ticket, then Exchange. Abandoning that ticket closes unused
capacity while genuine old debts remain paid. Public wire/IPC grammar is unchanged. Fixed
origin/member admission and operational replacement remain separate constraints.

## Broker37 Input retirement fence (26 October; inactive)

Only the exact original Input intake may cancel its physical request. Queueing actionBusy
is not request ownership. Expired/cancelled queued Input never reaches transport; a started
Input retains original payment through actual return/cancellation. Every final callback is
followed by an original intake/generation check. Public APIs and native wire grammar remain
unchanged. HMR36 requires reload; App V2 remains OFF.

## Broker36 explicit next negotiation (26 October; inactive)

`advanceNativeNegotiation(owner, channel, originalPlan): boolean` recognizes only an exact
compacted plan in the original Session. False leaves ownership unchanged. True either
observes its prior transition or publishes one fresh browser owner after actual original
compaction completion and all old flights/gates have returned. It confers no native action,
key, SDP, RTC or current-media authority. Copied/unset plans do not match; stale callbacks
retain their old generation. Session keys and request/response counters are unchanged.

Compacted media APIs resolve the original registry record, independently of the current
negotiation. End closes all drivers synchronously before cleanup. Record2KiB transfers from
original fixed history; per-driver8KiB refunds follow real cleanup-worker return. The shared
retry flight has a sole timer owner. HMR35 or a missing advance API requires reload. Native
wire formats and caps are unchanged. Native/TCP two-peer acceptance and precompaction failure
isolation remain open;16 records does not imply16 supported Root negotiations. App V2 is OFF.

## Broker35 local execution and captured negotiation contract (26 October; inactive)

This changes retained browser internals only; incompatible HMR brokers require reload.
Public channel handles, native wire formats and authority checks are unchanged. Private
`reserveEngine` obtains one affine SDK position before native engine admission, and before
SDP Input. A queued cancellation returns no loan; a granted loan ends only after actual
SDK/digest return. Existing native attempts and byte custody are independent of this local
execution grant. Bootstrap uses the same loan outside the shared codec. Every Session keeps
its own keys/counters; framing and cleanup requests take individual shared FIFO turns.
One active plus18 waiting requests is a resource bound, not a supported peer-count or
latency promise. Two retained Sessions still progress; their provider work now serializes.
Captured negotiation generations fence late work before intake/publication. New per-pair
admission is still blocked. HANDOVER records current validation and unresolved acceptance.

## Broker33 explicit browser history compaction (26 October; inactive)

`compactNativeNegotiation(owner, channel, plan): Promise<boolean>` requires exact original
objects, completed negotiation retirement and authenticated native mode8 collection. One
coalesced flight joins actual browser custody; true is historical reclamation, not current
media permission or another peer admission. Capacity/loss returns false with original fees
held. After success, only the exact original inert plan can address existing media/history;
null, undefined and copied handles fail. Action handles remain terminal. HMR32 is refused.

Compaction transfers1KiB from existing fixed custody without recharge. Heavy worker return
precedes the separate refund finalizer. End joins compaction after closing the peer; actual
channel collection releases the retained marker fee. Session keys/counters never reset, and
canLink remains blocked. HANDOVER records passing extended native HTTP proof and the passing current full Native rerun.

## Broker32 terminal handle contract after End (26 October; inactive)

After actual disposal, retained plan handles report noncurrent and close idempotently. Action
and intake attempts return shared retired observations, inspect is retired, derivation pair is
null and confirmation row is null. Previously returned receipts remain historical observations.
No old handle starts native work or targets another negotiation. Detached targets retain no
native/chain/SDK graph. Fixed fees remain until entered dispatch and actual cleanup return;
IPC activity reaching zero alone is not a terminal-disposal join. Broker31 HMR is refused while
funded. This adds no live compaction or second negotiation admission; HANDOVER records limits.

## Broker31 native-history observation (26 October; inactive)

`collectNativeNegotiationHistory(owner, channel, chain): Promise<boolean>` requires exact
original objects and completed variable negotiation retirement. True is same-claim historical
native collection, never current authority or browser-history refund. False retains pending/
unknown state. All callers share ONE paid observation while its actual IO is held; publication
precedes callback seams. End joins it after closing the real peer. A completed observation
requires no replacement admission. Broker30 HMR is refused without waking its funded state.

Live negotiation retirement yields the physical lane between complete cleanup requests,
including encode/decode/body-clear finally. The original negotiation flight/payment remain
owned until all exact final gates finish. End keeps its lane-owned cleanup default and joins
the retirement flight first. Positive joined Detach fences old negotiation before pump/SDK
joins; this is negative-only and does not accelerate refund or media authority.

The request uses existing Control28/version9 mode8 and unchanged caps. The real HTTP fixture
now covers pending original rows and a lost completed reply, plus same-peer Current afterward;
HANDOVER records exact passing/pending results. Browser handle detachment and composition remain open.

## Native RetireHistory mode8 (26 October; inactive)

Compact Control28/version9 mode8 uses the existing82B parent/Action/media-proof request.
Only its actual indexed original Session may request native history retirement. Exact native
Plan-kind final issuance/ACK and drainage precede its latch. Capacity means pending ownership;
only after actual removal and destructor return does the same request receive a39B historical
admitted receipt with current=false and no retirement-time observation. A lost success can be
recovered from the same paid entry; missing rows alone never imply success. Older natives
refuse mode8. Current/Close/Release remain indexed after old-row removal.

This neither marks physical Session collected nor refunds browser history. Native Begin must
reject the original selector even under another physical Session for the same original grant/
executor/lease. Discovery skips that compact history. Actual mode8 HTTP/browser acceptance is
still pending; the current integration invokes the trusted Target directly. See HANDOVER.

## Broker30 and original media Detach (25 October; inactive)

`retireNativeNegotiation(owner, channel, chain)` joins one exact original retirement flight.
It needs adopted media, authenticated Current with original Source remaining zero, positive
Detach, actual old IO/SDK/Source/Lower return and native Plan-final/ACK before 64 KiB refund.
Lost/refused Detach retains the original claim/payment. End closes the same peer before
joining retirement. Broker29 HMR is refused without replacing or waking its funded pool.

New compact Control28/version9 mode7 uses the existing 82-byte parent/Action/proof form and
39-byte receipt. Other modes and caps are unchanged; older natives refuse mode7. Migration
publishes an independent index and parent tombstone, never fake Released state. Every mode
checks that index before old-parent lookup. Fresh Current still requires actual mounted UI,
selected owner, Session, Ledger and Root authority; negative cleanup grants no currentness.
Fixed history/shared keys/counters stay paid. Shared Session composition and activation are
still absent. HANDOVER states exact validation and limitations.

## Broker29 original media handoff (25 October; inactive pilot)

`completeNativeMediaHandoff(owner, channel, chain)` requires the exact retained original
channel/chain and completed two-direction RTC round. Its `Promise<void>` joins one attempt;
it is not a success receipt. Repetition uses the same prepaid 8 KiB driver and native claim.
Control28 codecs and wire sizes are unchanged. Broker28 HMR state is refused without waking
or replacing its funded pool because its cleanup shape lacks the new media obligation.

The driver first recovers/adopts the original native claim, then obtains compact Current.
Its transfer window gives an authoritative true/false result to the original RTC predicate;
only outside that window may ordinary old Ready checks apply. Freshness remains bounded
by request-start+5s and the first acquisition by its original 5s deadline. Close/Release
must join before old SDK/parent cleanup. No new public PC, connected flag, Source completion
or multiparty contract is exposed. Native acceptance failures remain open in HANDOVER.

## Inactive browser media custody leaves (25 October)

`VoiceSdpRtcOwner::prepareMediaDestination` creates at most one inert same-original
destination. Trusted callers must prepay its independent record before construction and
native Admit. `transferInto` requires both SDK directions complete, no flight/gather/local
buffer, live original currentness and an unclosed never-adopted exact destination. All
provider and ordinary-field reads precede the final private ownership gates. The atomic
tail moves the actual peer and severs the old current closure; it exposes no raw PC.
Destination Close is negative; drain requires actual synchronous close return. A throwing
provider keeps peer custody for retry. No caller currently invokes this production handoff.

`VoiceMediaStatus` is passive metadata only. `begin(now)` publishes one opaque original
attempt; `finish` accepts only that exact completion token. A fresh authenticated current
receipt can grant at most requestStart+5000ms, independent of SDP Source expiry. Capacity
does not extend an older deadline; Close/expiry never reopen. Close leaves an outstanding
flight pending. It stores no executor, callback, timer, Clock or native capability; actual
framing/authentication, payment and real-PC revocation execution still need a driver.

## Original native media Control28/version9 (25 October; browser consumer open)

The authenticated parent header selects the original derive row. The full226B form carries
version9, mode0Admit/1Resolve/2Close/3Release and the original225B SDP Begin bindings without
its version byte. The82B compact form carries version9, mode4Current/5Close/6Release, the
48B original Action and32B media proof. Compact forms require the actual stored claim;
recomputing public proof bytes creates no claim or permission. All forms are Control-only,
within the unchanged256B plaintext/272B ciphertext cap. No general Data/SDP fallback exists.

Replies are39B `[9,0,flags,proof32,retireInMsU32]`,2B absent `[9,1]`, or a closed4B version9
refusal. Flag bits are admitted1/closed2/released4/current8; historical results never set
current. `retireInMs=0xffffffff` denotes no current native-clock observation, not permission
to retain a peer indefinitely. Other values describe the ORIGINAL Source expiry remaining,
including0 after expiry/revocation. A current admitted media connection may outlive that
negotiation expiry; call/pair/session/policy/epoch and its own Close still revoke it.

The native media producer uses the original4096B task plus original4096B Actor RPC payment,
apart from the independent8KiB record. Its final admission repeats exact registered Seal/
Open rows, canonical acceptance/ACK/settlement/localDrained, actual Root Open Applied and
original live key/SDK under native UI/Coordinator/Route/ordered-row fences. Resolve recovers
the same claim after a lost reply. Close/Release are irreversible even before attachment;
Release is distinct from actual worker retirement and, once browser transfer exists, must
follow that actual PC's drainage. Admitted media blocks premature old negotiation cleanup
until original expiry, revocation or media Close. Browser codecs exist; the retained broker
does not yet call op28 or transfer its private PC. The API is not an App activation claim.

## Root first-media admission (25 October; no native/browser consumer yet)

`InitialSdpIntent::prepare_media` creates one inert, independently funded `SdpMedia` only
from the actual same-intent accepted/settled/ACKed Seal/Open and Open Applied. It partitions
original unused phase backing once; retain the SAME preparation across refusal/uncertainty.
No strong Intent/Phase/Action/Exchange/native-row edge is retained. The weak Intent's complete
allocation is covered by media metadata through last Drop; fixed PlanBinding keeps its fee.

`ChannelSync::with_voice_initial_media_admission` lends a nonescaping consuming
`MediaAdmission` on the sole Actor. Native final UI/Coordinator/route/registered-row gates
must surround commit and require live original key/SDK plus both canonical localDrained rows.
Commit repeats actual Root try Group/Policy and original Ready/effect/successor currency.
`ServerActor::try_queue_voice_initial_media` uses a separate original Phase Copy for its
measured4096B envelope; the concrete native publisher/output needs its own payment. Queue
capacity refusal is local; actual queue/callback/output custody persists until actual return.

Only admitted media currentness ignores old negotiation expiry/cleanup. It still binds original
call/pair/actor/session/policy/epoch and its irreversible close; historical admission grants no
new effect. The8KiB child has4KiB fixed metadata and8192-4096-Reservation-header remaining bytes,
not4KiB of work. No production general work lender is exposed. Native command/claim, actual
browser peer transfer and bounded revocation execution still need implementation and evidence.

## Independent prepaid reservation partition (25 October; no media authority)

`Reservation::partition_retained(group, bytes)` creates one independent finite budget from
unused ordinary backing. Scope/open/available/provenance and one-shot checks precede mutation;
no ordinary headroom is required. The child's Arc/reservation metadata is kept non-lendable
inside the requested amount, and payload loans retain their own child's fee after close.
It has no parent/Phase/Exchange/custody reference. Existing slot and pool-identity limits apply.

Prepare outside final native/Group/Policy guards, prepay consumer metadata and retain the same
child on retryable refusal. A dropped child refunds the pool without restoring parent capacity.
Weak indexes need independent allocation payment/removal discipline. This API supplies capacity
only; it proves neither native authority, SDK/IO drainage, media adoption nor round retirement.
There is no wire/IPC change and no production consumer yet.

## Authenticated native SDP service dispatch (25 October)

The existing closed version8 grammar15-27 is now selected by the native HTTP service after
MAC and exact operation/class/length checks. Large15/19/20 obtain original SDP row/phase/
Session/PC capacity permits before allocation or nonce debit, never generic Data fallback.
Fixed Control can debit before typed encrypted-owner refusal; it must remain usable for
exact24/25/27 cleanup/history after End. Header admission grants no engine, publication or RTC
authority; original final native/Root checks remain mandatory in the selected handler.

Broker28's original single-round composer now interoperates with that service across two
real processes and blocked TCP through an unjoined member. RTC is controlled, and canonical
native terminal/Applied/drain observations are the oracle. Exact distinct Result/first-Return/
Applied response losses preserve the original keys/actions/peer. App V2 selection remains
off; real WebView/WebRTC/media, renewed rounds, multi-peer and relay acceptance remain open.
Older blanket native15-27-refusal statements below describe superseded checkpoints.

## Private original RTC round composition (25 October)

`completeNativeSdpRtcRound(owner, channel, chain)` joins progress for the exact existing
owner/channel/chain; repeat the same call after retryable refusal. It returns no description,
peer or authority and does not promise connected media. One original PC/Ready/deadline/key/
storage/SDK supports Offer and Answer with two pre-reserved rows. The first Action must reach
actual accepted SDK completion, settle/ACK and canonical live24 before the next Action; Open
also requires actual RTC success and canonical Applied. HIGH Answer uses new actual14;
LOW Answer application uses fresh false26. Uncertain replies retain the original identities.

Live24 closes only its Action, preserving the PC; End still closes/joins the real peer before
Return and shared release. Broker28 rejects older HMR state. First-Offer leaf methods remain
available before composition advances. Shipping15-27 and App V2 activation remain refused.
Controlled RTC/native providers do not establish native/WebView interoperability or media.
This supersedes the first-Offer-only limitation below for this private composition method.

## Private concrete first-Offer RTC interface (25 October)

`prepareNativeSdpRtc(owner, channel, chain)` requires the exact retained owner/channel/chain
and returns only a joined void attempt. It never returns a description, SDK peer or receipt
as effect permission. LOW obtains a fresh actual14 before one concrete local SDK attempt;
its getter text becomes one private UTF8 slot before Begin. HIGH joins fresh false26 before
one remote SDK attempt, then reports true26 only after success. Unknown replies retain the
same action/peer/output; an old Applied observation cannot start RTC again. End joins the
actual SDK promise before Return and native release. Broker shape27 rejects older HMR owners.

This private interface covers the first Offer only. HIGH Answer/LOW Answer Open, later
rounds and production App/native dispatch remain incomplete. Shipping15-27 stay refused.
Controlled-provider browser tests do not establish native/WebView or physical acceptance.
This section supersedes older first-Offer RTC TODOs below.

## Private native SDP delivery26 (25 October)

The existing version8 Control grammar selects the original Open row/parent/full Action and
an applied boolean. false requests fresh current admission; true records the trusted original
browser executor's successful RTC completion. Native cannot infer that completion from an
Open receipt, SDK crypto settlement, a timeout or a lost reply. A first true requires prior
admission and current authority; exact already-Applied true recovers history after closure.

The public Root wrapper checks original lease/scope/group/local/resources before history;
a fresh call also checks the exact current grant allocation. Native matches actual Action
and delivery allocations plus selector before lexical final admission. Result is canonical
fixed220B history or a fixed refusal, not a reusable RTC permit. Shipping15-27 remain refused.
Browser RTC execution and its actual promise/string ownership are still pending.

## Private browser first-Offer SDK integration (25 October)

`prepareNativeSdpCrypto` accepts the exact existing owner/channel/chain. LOW supplies its
initial bounded Offer string once; HIGH supplies null to discover its incoming Offer.
Retries supply null and join the same retained job. The result is `Promise<void>`, never
plaintext, an RTC object or effect permission. It is not called by production App activation.
HIGH Answer and LOW Answer Open are not implemented by this first-Offer interface.

The job uses original15/16/27,17,18,19/20/21,22/23/24 framing without generic Data widening.
Its Input loan transfers only after actual physical cleanup and a fresh same-PC fence.
SDK runs once after native18; Result retries reuse its exact bytes/tag. Native23 follows
actual SDK/digest and last Result-RPC settlement, independently of receipt/ACK/Return.
Pending Begin retries preserve original bytes until native attaches an Action. Successful
Open plaintext remains private and paid; only a future fresh delivery26 may authorize RTC.
The retained broker shape is26 and reserves both row slots before any unknown Begin.

## Private browser SDP Input reader/decoder (25 October; staged)

`readVoiceIpcSdpInputResponse` requires the original authentication callback to verify
the exact response/request/session/position MAC and replay counter before returning fixed
header fields. Only direction1/op17 Control<=272B or class2<=9,232B can allocate a body.
The prefix is144B, EOF probe1B, and actual cancellation is joined. Generic readers retain
their original2,064B maximum; no public caller-selected ceiling was introduced.

`decodeVoiceSdpInput` consumes exact v8/tag3 plaintext and expected original bindings.
It validates purpose/role/profile/generations/u64 sequence/engine formula/lengths, and
returns two borrowed views of the same exact non-shared, non-resizable ArrayBuffer.
The caller owes exclusive paid custody through every async use and exactly one clearer;
Readonly/frozen metadata does not make byte views immutable. This is not an engine or RTC
permit. The first-Offer owner above now wires it into the retained broker. Input Open16 remains legal; native
opcode20 now represents exact empty plaintext independently of AEAD failure.

## Private SDP ACK22 and settlement23 (25 October)

Both controls authenticate the same original Session and full registered row/Action.
ACK22 supplies the actual native receipt digest, excluding mutable retirement observations;
a wrong digest never acknowledges or settles. Settlement23 reports the original executor's
actual SDK/last Result-RPC drainage and irreversibly closes engine admission. Either order
is legal; terminal input compacts only after ACK and settlement; no-terminal input
retires on settlement without ACK. Exact fixed reply loss is
retryable after End/lock without current permission. Root clocks/credit destruction run
outside native guards. No browser-supplied CLOSED/counter flag is used as proof of drainage.
The private handler is staged behind the shipping family's unchanged refusal gate.

## Empty successful native Open Result (25 October; disabled opcode20)

Opcode20's closed class2 payload is0..8KiB, preserving the exact successful result of a
legal tag-only Open. Opcode21 remains distinct metadata-only AuthenticationFailed.
Root independently requires the original Action's ciphertext-length-minus16 bytes and
actual tag; the wider lower bound is no permission to change that exact expected output.
SealBegin remains nonempty, quotas and generic Data/Control limits are unchanged, and
SDP/RTC validity remains downstream. Production admission is still disabled.

## Scoped SDP Result contract (25 October; private opcodes19/20/21)

`submit_voice_sdp_result_scoped` and `submit_voice_sdp_open_result_scoped` lend
`SdpResultAdmission` only after original Clock/hash/signature/capacity preparation.
`matches` compares actual Action allocation plus `SdpResultIdentity` (bytes tag versus
closed AEAD failure); equal serialized labels cannot substitute ownership. Commit returns
only unit; the enclosing factory retains owned preparation and returns canonical metadata.
A no-op hook refuses; an exact terminal retry may bypass/drop an unused hook successfully.
Native must release lexical guards before hook return, not retain UI in Result output.

`queue_voice_sdp_result_scoped` eagerly claims one `VoiceSdpResultInput` and constructs
ordered paid work before returning its sender. It uses one original Body/metadata RPC,
not another reply channel or output copy. Its exact4KiB inventory includes Root history/
hash survivors; pending scratch has a checked original-engine inventory. Opcode19 sealed
bytes and20 Open plaintext use existing-row authenticated class2 intake;21 is closed
metadata-only failure with the same Task custody. All return fixed version8 history/refusal,
with engine settlement/ACK/Return/delivery separate. Shipping Host still refuses them.
See HANDOVER for current evidence and incomplete browser execution/RTC activation.

## Scoped SDP engine gate and private permit (25 October; disabled family)

`ChannelSync::with_voice_sdp_engine_admission` lends one `SdpEngineAdmission` after original
capacity/Actor/Action-clock preparation. Native verifies `belongs_to_action` against its
indexed original allocation before consuming commit. `SdpEngineRead::History` is metadata
only; `Permit` names the same serial and credit, never permission to invoke SDK twice.
Pending commit checks actual current MLS/room/participant under Engine then Group/Policy.

`ServerActor::try_queue_voice_sdp_engine` takes a separately paid4KiB Copy and consuming
`VoiceSdpEnginePublisher`. Full is local Capacity, stopped is uncertain. Ordered payment
and callback retirement share the established Input lifecycle primitive. The concrete
native publisher pays its own Task, tries original UI/Coordinator/route/index/row fences,
and releases UI before hook return. No admitted engine guard survives in output custody.

Opcode18's private version8/tag4 permit is78 bytes: row16, Action serial/version/tag48,
original permit8 and engine bytes4, plus the two-byte prefix. It is authenticated against
the exact original request. `decodeVoiceSdpEngineReply` binds expected row/Action/tag/charge,
retains only fixed scalars, and also accepts canonical original History/refusal. Generic
SDP Control and confirmation decoders do not accept this permit grammar. The private
first-Offer browser owner now consumes it; the shipping Host still refuses the family.
Fresh RTC delivery remains open.

## Scoped original SDP publication (25 October; trusted Rust-only)

The three `ChannelSync::prepare_voice_*_recorded_scoped` factories lend one synchronous
`SdpPublicationAdmission` after all original Clock and fallible preparation. Its lifetime
cannot escape the actual Actor call. `belongs_to_outcome` compares the original entered
Writer allocation; `observed_time` returns captured samples, not current authority.
Consuming `commit` returns only `Result<(), VoiceError>`: no owned Action/preparation is
destroyed beneath a native refusal. A committed positive Outcome remains positive even
when the callback subsequently errors. Existing recorded APIs commit immediately.

`VoiceSdpPublication` is a consuming paid native hook. `VoiceSdpRecordedInput` selects the
original Offer body, Answer body/delivery or Open Copy before enqueue. The named
`VoiceSdpRecordedQueue` boxes only a successfully constructed original sender, paid by
the same RPC contribution. Its last Work anchor covers backing destruction after Ready
or cancellation. Refused input constructs no sender/backing. The native Task separately
pays its actual Worker, publisher and output; neither account substitutes for the other.

Native final commit binds the actual original row/Outcome/intent/Session/PC/funding and
retains UI/physical custody through collection. No UI gate spans queued Root clocks.
Production still rejects the entire SDP opcode family. This supersedes the earlier Begin
admission limitation below; no browser engine/result/RTC integration is enabled.

## Private native Input descriptor (25 October; not enabled)

The staged authenticated opcode17 Input adapter returns version8/tag3 Data: a fixed277-byte
original-provenance descriptor followed by original AAD and input. It includes the native
row/parent, Action tuple, intent round and Ready/key/SDK/storage/PC bindings, operation kind,
sequence and exact engine requirement. The writer validates the affine loan against the
actual target Action after all short guards release. CryptoFlight and CryptoAction serials
are distinct; neither substitutes for the other. No browser decoder or SDK consumes this
response yet. Production Host rejects opcode17 with the rest of the SDP family.

A9,232-byte original response Copy covers the maximum9,080-byte encrypted frame. Data
keeps the admitted loan, actual UI commit, physical position, Actor Work and separate Task
through collection. History/refusal keep no new read authority. Known closed/settled rows
recover canonical history without allocating a new Phase Copy, after actual callback
retirement. Full mailbox/copy capacity is local retryable refusal; stale/closed provenance
cannot gain another original input or cross a Session.

TaskCopy::wait_other_native_io_collected is a trusted lifecycle observation on its own
bound counter. Its caller must retain original Registration plus the exclusive physical
request so no other same-purpose IO can enter. It retains its own payment, grants no current
authority, and makes no refund/absence/whole-row-drainage claim. Every actual counter Drop
notifies after original keepalive, credit and Phase retirement, including while still open.

## Scoped SDP Input admission (25 October; trusted Rust-only interface)

`ChannelSync::with_voice_sdp_input_admission(grant, intent, action, publish)` invokes one
synchronous hook on the actual Actor. Its lifetime-bound `SdpInputAdmission::commit` returns
historical `CryptoHandoffStatus` or non-Clone `SdpAdmittedInput`. Current failure is deferred
until commit so a terminal/settlement racing preparation can recover metadata first.
All Clock callbacks run before the hook; commit only try-locks Engine/input/Group/Policy.
It creates no engine permit, signed packet, token mutation or RTC permission. Native must
check its actual original Session/row/SDK/PC and hold real UI publication custody at commit.

`ServerActor::try_queue_voice_sdp_input` accepts one separately paid trusted publisher and
original RPC Copy. It reserves the existing mailbox without waiting. Full invokes the same
hook's Capacity refusal; stopped invokes Stopped. The consuming hook must retain returned
`VoiceSdpInputWork` through actual output collection. `wait_retired()` separately observes
that the actual scoped Actor callback returned, unwound, or its never-applied command was
destroyed. This monotone lifecycle signal is not publication absence, output collection,
UI/physical release or current authority. A History consumer must also release its own
native publication guards before callback-bearing canonical recovery. Its concrete/native graph
and response are separately funded, not justified by a trait-reported byte count. No native
HTTP producer or browser Input grammar is connected by this checkpoint; SDP dispatch stays
refused. An already admitted input owner may finish through later End/epoch changes and
does not authorize a subsequent read or engine/RTC effect.

## Staged SDP controls (25 October)

The private version8 SDP adapters implement original Begin/Resolve/History/Return only.
History is220 bytes; missing-purpose is20 bytes and distinguishes requested close intent
from drainage; refusal is a closed4-byte union. Shared native/browser vectors bind the
original parent, purpose, optional row and Resolve close request. No v1 fallback exists.
Production Host admission still refuses this family. SDP Input/engine/result/delivery/
ACK/settlement and the private original-key SDK remain pending.

ServerActor::try_queue_voice_v2_context reserves the existing bounded mailbox synchronously,
then returns its original read-only receiver. Full is pre-admission Capacity; closed is
Stopped. Actual query results retain the existing Context/String contract. A query is no
call/action authorization, and an abandoned read has no native publication/drainage claim.

## SDP terminal history without retained plaintext (25 October; staged)

`CryptoAction::recover_sdp_open_history` accepts only the actual original Open Action and
returns no input. It observes original time outside Engine, returns Capacity on lock
contention, and yields the actual receipt plus original delivery Arc, or a snapshot miss.
Only a separately authenticated native row may expose it; it grants no fresh RTC effect.
Native `ResolvedRow::sdp_history` repeats original Session/Action and terminal identity,
retaining the paid Row and its actual delivery through fixed metadata serialization.
Version8 history is220 bytes, separate from v1: no-action negative collection does not
invent engine settlement; Pending may already contain its actual published Action.
The browser decoder validates a once-captured parent/purpose/row expectation and returns
only bounded owned metadata. These leaves are not installed in production HTTP dispatch.

## Original native SDP submission (25 October; private producer)

`ResolvedRow::resume_sdp_action` returns an affine Registration only for the same indexed
parent/child allocation, purpose, body commitment, fee, intent and authenticated Session.
It repeats original UI/SDK/PC/deadline admission and requires no existing worker/observer.
Only Idle/NeverEntered/explicit Capacity can retry; it does not reset outcome or handoff.
`Preparation::new` binds TaskCopy and body/metadata to the exact original native counter.
`launch` takes the actual UI publication guard after original Actor preflight and returns
an opaque observer. Dropping it detaches actual work; no abort method is exposed.

`Incoming::sdp_body` redecodes version8 to select the final bounded payload, checks actual
intent and row-counter allocation, and consumes its one Storage::Sdp buffer. It cannot
extract twice. `VoiceSdpBody` construction refusal restores the same opened buffer,
cipher/plain lengths and affine reply. Buffer/Body counter accessors prove original
collection identity only and grant no effect, input, SDK or RTC authority. Production
HTTP dispatch remains closed until the complete native vertical and private SDK exist.


A missing first Offer/Answer receipt reports temporary Capacity only for the same current
original pair/room/intent within its unchanged deadline. Exact known Action recovery stays
before current refusal. A known receipt with absent input is still Unauthorized; consumed
or expired data is never reconstructed. Delayed P2P arrival can therefore retry the original
native Open row without weakening authentication or creating another round.

## Canonical native SDP outcome (25 October; HTTP/SDK handlers pending)

Each native Pending/Live/Drained row now retains the SAME original Root outcome. Candidate
preparation validates/hash-commits input and prepays outside guards. Installation repeats
exact intent Arc, funding Arc and body commitment after Index uniqueness, before allocating
one outcome and one row. Registration.publication_writer obtains only that canonical slot's
affine Writer; mark_handoff checks its exact allocation and PreRoot state alongside current
Session/SDK/PC/Ready admission. Equal labels or another funded same-intent slot do not pass.

After worker loss, try_compact_sdp recovers a Published Action from that slot outside native
guards, then reconciles actual Root status. No Actor lookup, new Copy, current grant or
storage reopen is needed for that history. Native capture accepts only the slot's SAME
actual Action. Negative compaction rereads is_proven_unpublished under final Index/State
after CLOSED+zero IO and worker/observer retirement. Idle/NeverEntered/explicit normal
Refused can establish absence; InFlight/Uncertain cannot. Existing Actions still require
actual unstarted retirement or real engine settlement and receipt ACK. Drained retains the
original outcome and fixed fee; retired variable owners drop outside guards.

The complete fixed graph fits the existing2304B per-purpose fee and64KiB phase envelope.
No new handler or live feature activation follows from these Rust leaves. A future async
producer must keep Registration or bound paid IO through Writer retirement; bare Writer
Drop supplies no notification. Notification-only SDP waiting remains unsupported.

## Original SDP publication outcome (25 October; native row integration pending)

Rust-only recorded LOW Offer, HIGH Answer and Open Actor APIs take an affine
`sdp::publication::Writer` from the original `Prepared`/`Outcome`. They eagerly construct
the complete Command/Pending wrappers before returning the send future. The same original
body/metadata Copy funds command, reply and collection; cancellation never creates a new
slot or substitutes an unlocked/current flag. Refusal drops Writer before the last Copy.
The fixed RPC inventory includes the eager constructor graph as well as returned futures;
the existing4096B RPC and64KiB native phase limits are unchanged.

Each original intent irreversibly chooses Recorded or Unrecorded publication. Prepared
validates actual fee/effect/purpose before selecting Recorded. Unrecorded factories choose
only in their last fallible check, before their first final-tail mutation. Opposite-profile
cached recovery refuses too. Candidate loss, Capacity and End cannot reset this profile.
This isolates the paths but does not replace native's one canonical row/slot per purpose.

Root records the SAME actual Action before activation/input destruction. Outcome history
distinguishes Idle, InFlight, NeverEntered, explicit normal Refused, Uncertain and Published.
After Root entry, an interrupted invocation stays Uncertain unless the actual tail recorded
publication. This fixed observation is not a new effect grant, SDK permission, IO drainage,
engine settlement or receipt ACK. Native production row installation/reconciliation and
HTTP dispatch still require integration; all staged SDP endpoints remain refused.

## Staged SDP request grammar (25 October; production dispatch closed)

Canonical native/browser framing adds separate class2 SDP and version8 plaintext. The service
rejects this whole family before allocation/counter debit until native row/action handlers
exist. The browser pilot reader still caps2064B; its live broker does not use these codecs.

|Opcode|Request class/plaintext bytes|Meaning|
|---|---|---|
|15|SDP /227+1..8192|SealBegin: original parent identity, length, complete SDP|
|16|Control /225|OpenBegin: native selects actual admitted incoming input|
|17|Control /66|Input for actual row/action|
|18|Control /70|Exact action and engine byte declaration|
|19|SDP /100+17..8208|Exact sealed result/tag|
|20|SDP /100+0..8192|Exact opened result/tag|
|21|Control /66|Authentication failure; no fabricated plaintext|
|22|Control /98|Exact original result ACK digest|
|23|Control /66|Original action settlement|
|24,25|Control /18|Original row Return or History|
|26|Control /67|Original Open delivery admission/completion union|
|27|Control /227|Resolve/close parent+purpose after a lost Begin reply|

Begin/Resolve repeat original parent Action48B, handshake/key/storage sequence/proof, SDK
generation/proof and PC proof. Header logical is the full parent RowId. Later prefixes carry
parent RowId and closed Seal/Open purpose; Header logical is a distinct action RowId. They
carry no role, Ready, round, timestamp, selector or input token. Native must derive these
from SAME stored original PC/action allocations. Resolve has no Action sentinel or SDP body.

Only request15/19/20 and eventual Input17 data responses permit class2. Control stays256B,
generic Data2048B and confirmation results528B. Ciphertext adds the16B AEAD tag. HTTP's
absolute8435B request ceiling is syntax only; actual MAC/class/shape/capacity admission must
precede allocation. Input's reserved9232B response ceiling still needs its encoder/inventory.

`ledger::sdp_begin_intake` / `AuthenticatedRequest::admit_sdp` are capacity-only leaves.
Their affine permit binds full immutable Header, actual physical position/Session allocation,
original Phase/intent and Runtime clock. The Buffer reserves backing bytes plus4096B RPC
metadata before allocation/debit. Generic optional confirmation Phase cannot substitute.
Full encrypted identities must still be checked after AEAD before Pending/action publication;
those handlers remain unimplemented. Bad AEAD spends nonces but closes neither fee nor PC.

## Rust-only SDP Actor bodies and RPCs (24 October; native producer pending)

VoiceSdpBody::from_buffer consumes the original sdp_handoff::Buffer, a bounded range and
actual InitialSdpIntent. Every refusal returns that same Buffer through into_parts. Native
must include backing capacity plus VOICE_SDP_RPC_METADATA_BYTES4096 in the original Copy
before allocation and install actual publication custody before queueing. One body funds
one actual flight through returned completion collection. There is no Clone/raw Vec export.

ServerActor queue_voice_sdp_offer/answer/open, sealed_result/opened_result,
authentication_failed and delivery_admission/completion call the existing typed Root APIs.
The returned VoiceSdpPending exists only after successful mailbox enqueue. complete() returns
an opaque VoiceSdpCompletion whose result() borrows metadata; it retains the original work
until Drop. Metadata-only commands need their own original intent-matching Copy,4KiB payment
and publication keepalive. Action result/delivery commands also require actual intent identity.

VOICE_SDP_RPC_FIXED_BYTES models aligned Body/Work Arc allocations, actual Actor/App envelopes,
pending/completion values and bounded oneshot bookkeeping. Native must use
voice_sdp_rpc_bytes(actual_future_size): common storage plus the maximum of eager
construction and the actual returned future, which occupy separate ownership phases.
Independent TaskCopy pays its own native publication/worker graph;
it cannot attach a keepalive or turn into a body Copy. No native wire opcode/body class,
browser ABI change or live voice enablement is added by this Actor increment.

## Protected HIGH Answer completion (24 October; Root-only integration)

complete_voice_sdp_delivery takes the actual registered Open action and SAME SdpDelivery.
Fresh completion requires prior admission and current original Actor/room/epoch/call/PC.
The fixed record advances Prepared0 -> Admitted1 -> Applied2 with monotone operations;
was_applied is historical metadata, not SDK attestation, drainage or standing authority.
The eventual authenticated native row may recover this same history after a lost reply.
Only the original private browser SDK-success producer may request fresh completion.

prepare_voice_high_sdp_answer requires that original applied record and PC intent, deriving
OfferId/round from the actual accepted Offer. It recovers the same action on exact plaintext
retry, including after compaction. Generic packet reservation refuses every protected round
kind; the private LOW first-Offer and HIGH applied-Answer factories are the only writers.
Existing confirmation and unprofiled packet contracts are unchanged. Native/browser complete
SDP grammar and actual SDK/RTC consumption are still unfinished.

## Typed Root SDP actions (24 October; native/browser endpoint pending)

Trusted Root APIs prepare_voice_low_sdp_offer, prepare_voice_sdp_open and
submit_voice_sdp_result require the actual CallGrant and original InitialSdpIntent/action
allocations. No renderer token/header/role may select an input. CryptoOperation adds
SealSdp/OpenSdp with separately typed borrowed inputs and8208/8192 output ceilings.
These additions do not widen generic Data2048 or confirmation528 endpoints; those endpoints
explicitly exclude SDP. No new native/browser SDP grammar is exposed by this Root increment.

LOW Offer publication reserves one future Answer position in the same Root256-identity
namespace used by public/encrypted ingress. PacketSlot claims are separate. Protected Answer
dispatch records SdpAdmission and recovers it before replay/token work; a receipt is not a
decrypt result or delivery grant. Actual installed PC closure and its fixed Ready deadline
bound both Offer and Answer receipts. Source requires the original packet's fixed PC binding.

Root seal results prepare their signature outside Engine and publish signed cache plus exact
terminal metadata before Source can queue it after real crypto settlement. Exact terminal
lookup uses native original-clock observations and no callback under Engine/Group/Policy.
Root submit_voice_sdp_open_result accepts a closed SdpOpenOutput: exact bounded plaintext plus
its native-checked hash, or AuthenticationFailed with no fabricated plaintext. It publishes
Opened/Rejected and original token consumption together. Opened also publishes a fixed
SdpDelivery allocation; recover_sdp_open_result returns that SAME allocation before input/token
checks, including after End through an independently authenticated native registered action.
No Root plaintext result cache exists. admit_voice_sdp_delivery separately validates the current
original grant/Actor/room/epoch/PC. Its idempotent reply names ONE logical effect, not another
affine permit on every retry. Native must retain the original record, and the broker must latch
SDK-started once before invoking the exact PC. was_admitted is history, never current permission.
The native/browser SDP endpoints and RTC consumer remain unfinished.

## Initial PC-intent Control14 (24 October; consumers not enabled)

The original authenticated Header supplies the full parent RowId. Request version7 is:
action serial/version(u64 BE each), inputTag32, handshake32, KeyClaim proof32, positive round
sequence u64, storage proof32, SDK generation u64, SDK proof32, kind byte (0 Admit /1 Close).
Both requests are194B; no renderer Ready/role/PC generation/time is accepted. Close needs no
previous PC reply, allowing cleanup after lost admission. Current admission accepts round1
and derives native PC generation1 from original Root evidence.

Reply starts version7,state,identity-present. States0/1/2 mean Preparing/Admitted/Closed.
Present identity appends generation1(u64 BE) and native proof32 (43B total). Admitted additionally
requires profile1, LOW-role byte0/1, actual Ready ID32 and positive remaining-ms u64 (85B total,
at most30,000ms). Closed may have absent identity (3B); Preparing and Admitted may not. Missing
Ready is never encoded as zero; an actual zero-valued ID remains ordinary data in Admitted.
Shared native/browser vectors:voice_handoff/requests/pc-vectors.json. Control256B and generic
Data2048B bounds are unchanged. The browser applies request-start+remaining conservatively;
a decoded observation alone is not RTC, key, action or delivery permission.

`ServerActor::queue_voice_initial_sdp_intent` returns an opaque observer only after mailbox
admission. One original prepaid Copy stays with Command/Pending/Completion through last Drop,
including stopped/cancelled sends and synchronous reply consumption. Exact Root intent recovery
still precedes new admission; Admitted requires current native UI/selection/SDK/phase/time.
Browser ABI25 exposes prepareNativePcIntent(owner, originalChannel, originalChain):Promise<void>
only after separate12/13 custody. It joins an attempted/coalesced flight, not a returned effect
grant; a busy channel defers it. Refusal/lost replies preserve exact Close. Close authenticates
original obligations without needing an admission reply, precedes SDK/storage/key release and
must return version7 Closed. ABI24 is refused before wakes or a replacement pool. Actual SDP
data/action/delivery endpoints and the browser RTC consumer remain unfinished.

## Native initial Ready progression (24 October)

ServerActor::prepare_voice_high_ready_connected accepts only the original CallGrant/handshake.
Root recovers existing frozen helpers first; otherwise it chooses at most two current bound,
connected member devices, excluding both endpoints and ambiguous peer aliases. No renderer
helper list, route dial or negotiated capability is implied. Exact retries keep the original
Root capacity/artifact/Source budget. Actual KeyClaim adoption schedules this through the
existing native position; LOW's native Ready admission is still necessary before extraction.

Opcode12 grammar is unchanged. A first Prepare returns authenticated Capacity until the
original native KeyClaim records actual core/old-Workflow drainage. That milestone is private
capacity history, not PC/SDP/RTC permission. Opcode11 exact Release first irreversibly closes
that same Root binding's successor effects, while exact cleanup/recovery remains available.
ServerGroup::has_local_device reads its borrowed actual local MLS leaf; active native voice
contexts additionally check is_active and the current authenticated policy.

## Native SDK custody opcode13 (24 October; no RTC permission)

Control request version6 is: original parent action serial/version(u64 BE each), inputTag32,
handshake32, KeyClaim proof32, positive round sequence(u64 BE), storage proof32, kind byte.
Admit kind0 ends there (154B); Release kind1 appends original SDK generation(u64 BE) and
SDK proof32 (194B). Header names the full original parent RowId; no renderer selector is used.
Current native admission accepts round1 and issues SDK custody generation1. That generation
identifies the release obligation; it is NOT an RTC peer generation or an effect permit.

Reply210B: version6, state byte, parent RowId16, original action serial/version/tag, handshake32,
key proof32, round sequence u64, storage proof32, SDK generation u64, SDK proof32. States1/2/3
mean Held/Closing/Released. Held records custody only. Exact recovery precedes current admission
checks; Release requires the same actual Session/base/storage/generation/proof even after End.
Native/browser shared vectors are voice_handoff/requests/sdk-vectors.json. Existing Data2048B
and Control12KiB limits remain unchanged. The fixed SDK wrapper has an explicit512B allowance
inside native storage metadata; no native/group envelope increases.

Browser24 prepareNativeSdpHandoff joins an attempted/coalesced custody-only flight and exposes
no SDP plaintext, callback or PC constructor. It prepays64KiB before publishing the pending
intent, uses the original channel/counters, and releases SDK before storage/key/Claim/Final.
Full native core composition and effect/RTC authorization remain separate unfinished boundaries.

## Native SDP storage control (24 October; no SDK/RTC permission)

Authenticated opcode 12 uses Control only and full original parent RowId in its Header.
Request version 5 is: action serial(u64 BE), version(u64 BE), inputTag32, handshake32,
original KeyClaim receipt32, positive round sequence(u64 BE), kind byte. Prepare kind 0
ends there (122B total); Release kind 1 appends the original storage proof32 (154B).
Current native admission accepts sequence 1 only. There is no renderer selector, peer, epoch,
time, Ready ID or PC-generation authority in this storage-only request.

A 170 B reply is version 5, state byte, parent RowId16, action serial/version/tag, handshake32,
key receipt32, sequence u64 and storage proof32. State 0 = Preparing,1 = Funded,2 = Closing,3 = Drained.
These are storage observations only. Exact recovery precedes current-UI checks; first intent
and final arm both use native UI -> Coordinator -> Route -> try-Index/row admission. Release
closes effects first, then an owned cleanup ticket retires capacity outside native guards.
No SDK permission follows from Funded. Existing Input/Result Data limits remain2048B.
Shared native/browser vectors live in voice_handoff/requests/sdp-vectors.json.

## Ready and SDP round wire forms (24 October; closed initial profile)

`Body::PairReadyRound` has body tag6: the unchanged ReadyHeader, a positive big-endian u64 native round sequence, then one profile byte.
Profile1 means CompleteSdpV1; unknown values and zero sequences refuse. Current one-shot native
factories issue and admit only sequence1. A larger signed number cannot replace a round or renew work. Body5 remains byte compatible but cannot
satisfy protected native readiness. Both forms remain excluded from generic public intake.

Encrypted OfferRound8/AnswerRound9 preserve the common header through optional OfferId, then
append profile1 and the length-prefixed32-byte native HIGH Ready message ID (37B total).
Kinds1-7 have no suffix and retain exact original grammar. OfferRound requires LOW to HIGH;
AnswerRound requires HIGH to LOW and the original LOW OfferId. Expected round/profile comes
from native publication/admission, never an IPC selector. Wrong-round/legacy input refuses
before replay/token/origin publication, including use of ordinary verification capacity.
Protected mode is pinned before reservation and cannot fall back to separate ICE or old Bye
when capacity is unavailable or a round retires.

Maximum AAD579B, exchange188,521/196,608B, signed Ready692B and Ready peak32,644/32,768B are
measured by focused composition/encoding guards. This is not a native/browser SDK interface;
SDP input/result/RTC grants and automatic application progression remain unimplemented.


## Established-key retention opcode11 (24 October)

The authenticated local channel adds operation11/version4 alongside unchanged operation10.
Adopt218B/Release250B bind the exact original parent RowId, full selector/action/handshake and
old Claim receipt; Release also needs the new receipt. Reply234B includes Current/Closing/
Released, parent/action/handshake/epoch, native Finish ID/hash, old Claim receipt and new proof.
Current is a retention snapshot with no cross-clock deadline or effect permission. Shared native/
browser vectors pin full-u64 fields and closed grammar. Header MAC/class/length checks still
precede body allocation/counter debit; only Control is admitted, within unchanged limits.

Trusted Rust `ProtectedCryptoPlan::established_key_custody` accepts only the SAME opaque
ConfirmationCustody and native Clock observation while its old window is current. The adapter
must attach its actual original Session/parent/Claim and distinct release obligation. Historical
`contains_established_keys` compares actual fixed allocation identity; neither API grants SDK,
crypto, packet or RTC effects. Existing Claim/Release/deadline is never relabelled or renewed.
Browser23 rejects retained22 on HMR without replacing its paid unresolved pool. New typed SDP
handoff and fresh native round/delivery authority remain absent; V2 activation stays unavailable.

## Application actor Ready controls (24 October)

`ServerActor` exposes the existing native `prepare_voice_high_ready`, `queue_voice_high_ready`,
`prepay_voice_low_sdp` and `prepare_voice_low_sdp` through its bounded endpoint mailbox. HIGH
helpers use `[Option<DeviceId>; 2]`; a sparse `[None, Some(_)]` is malformed. Every command
retains the exact original CallGrant. Retryable/lost replies recover existing Root custody;
no renderer packet, signer, clock or new attempt allowance is accepted. A pre-execution closed
reply skips work. LOW's boolean still observes actual old Workflow drainage only. Automatic
application Ready scheduling, browser key adoption and SDP/RTC authority are separate consumers.

## LOW Ready native admission and capacity APIs (24 October)

Ready has a dedicated Root intake branch; it cannot obtain a generic public receipt. Exact
original protected LOW Finish/epoch/endpoints/joins/keys/helper choice and current native owners
produce one recoverable fixed admission. Shared-ID content/kind collisions refuse before effects.
Retries before/after registered transfer return the SAME receipt without a new origin debit or
deadline. The plain1600B history fee issues no action row; both original SDP positions survive.

`ChannelSync::prepay_voice_low_sdp(grant, handshake)` prepares endpoint origin rows and original
inert capacity after local native Finish. It does not accept Ready or stop Finish retries.
`prepare_voice_low_sdp(grant, handshake)` requires actual native Ready, keeps the SAME owner on
retryable refusal, and returns a boolean observing actual old Workflow drainage. It grants no
browser key adoption, SDP activation or RTC authority. Unknown/retired/wrong-role handshakes
refuse rather than panic. Application maintenance does not call these APIs yet.

Actual ingress and reply work hold the original verifier lane through their real last Drop.
After registered transfer, only exact accepted Ready retries may borrow the inactive successor's
Crypto quota. Ordinary requester bookkeeping still needs its existing ordinary fee: first
arrival through a new helper may wait for capacity. Original Finish and signed Ready bounds do
not renew on retry, wall rollback or phase preparation. Old confirmation action deadlines stay
unchanged. A dedicated original-key native/browser SDP phase remains the next interface.

## Native Ready Source queue and response verification (24 October)

`ChannelSync::queue_voice_high_ready(grant, handshake)` queues only the prepared original HIGH
Ready under the actual affine call, room and epoch. It accepts no caller packet, hash, signer,
clock or producer. `Ok(false)` is the first Source admission; `Ok(true)` recovers the exact
existing record without new origin work or attempts. A cache without its exact Root receipt
position, closed/expired work, another call or a changed native epoch is refused. Automatic
application maintenance does not call this API yet; LOW Ready/SDP consumers are still missing.

Ready has a dedicated private Source activity and independent original Producer budgets. Its
native stamping clock/deadline is retained across retries. Direct endpoint ACKs and helper
custody ACKs are delivery metadata, not causal completion. Three exhausted attempts remain
retained until irreversible completion/expiry/closure and actual flights finish. The native
first-Offer transaction consumes the receipt position and activates last; the position observer
cancels pending work but cancellation alone is not LOW readiness evidence. Real Lower and
request-authority ownership remains charged even after the Source map no longer contains it.

Final ACK verification uses an unbound response-only ticket check: hash/time preparation occurs
before nonblocking Group/Policy acquisition, followed by pure exact binding/current predicates.
Driver-bound incoming tickets are refused by this helper, retaining their separate admission
checks. Ready's full retained Source fee is4267B and total declared peak32,599B within32KiB.

## Root HIGH preparation and native first-Offer admission (24 October)

`ChannelSync::prepare_voice_high_ready(grant, handshake, helpers)` validates the actual affine
native call/room/epoch, reserves a combined endpoint receipt position, and prepares the original
HIGH receiver and immutable Ready intent. `Ok(true)` means prepared; `Ok(false)` means this pair
already has first-Offer history. Neither value means Ready was sent or RTC connected. Transient
refusal retains original capacity/identity; an unused namespace position is returned on failure.
Application maintenance does not call this API yet.

Root encrypted ingress now routes an Offer to the exact protected native pair/Ready owner.
It stages a native token/input and fixed recoverable receipt before the final original-issuer
transaction. That commit publishes token, replay, responder OfferId/role, event, receipt and
activation together. Direct and selected-helper exact retries recover the SAME token/receipt;
unselected helpers and shared-ID content/kind changes refuse before any new effect. Cached
history does not recreate an input after consumption and is not AEAD or RTC authority. Active
quiet cleanup releases native live owners; real external owners keep their paid custody.
SDP work remains bounded by original Finish, first Offer+20s and applicable packet bounds.
LOW Ready, causal Source and authenticated browser SDP/RTC consumers are still pending. Earlier
preparation interfaces below retain their historical scope; this section describes the new path.

## Native receive preparation and Ready intent (24 October; unscheduled)

`LocalJoin::install_high_ready_receive` is a native Rust-only preparation API. It retains the
same original inbox/cache/signature across final contention, then commits a fixed Ready intent
marker under actual native Group/Policy and pure current-owner checks. Capacity is acquired
before those guards. Only an affine SignedReadyStamp from the original signed cache can
prepare that marker; the caller cannot choose IDs or times. Marker publication spends no
origin packet allowance; eventual paid Source admission owns that debit.

The private HighReceive prepares/retains one exact original LOW Offer using its already-held
incoming slot and RemotePacket bytes. This is capacity custody, not native token/replay/origin,
AEAD or RTC success. Its future caller MUST retain actual ingress-ticket scratch throughout
canonical preparation/hash work. Unpublished abandonment destroys buffers before making the
same slot reusable. A retained claim never rearms. All larger native/SDK effects remain absent.

Runtime may select a restricted verification loan only through a bounded exact first-Offer
peek after the marker. Normal requester/process work, signature and final admission are still
required. It samples Clock before try-Group/Policy and returns retryable Capacity if busy.
Maintenance does not call this API; normal Ready/SDP ingress remains fail-closed until its
recoverable native receipt/token consumers and causal Source/LOW admission are implemented.

## Native Ready preparation (24 October; unscheduled)

`prepare_high_sdp_successor` retains one independently quotaed Ready Producer/cache capacity
before final native admission. Failed byte payment leaves issuance unused; actual cache Drop
never resets successful issuance. Native endpoint/helper row prepayment verifies actual Group
membership, policy and epoch, after immutable helper retry classification and before reserve
extraction. Existing bucket allowances are preserved.

`prepare_high_ready_artifact` is a native Rust preparation API returning only success/error.
It retains the artifact privately in Pair and exports no packet, Vec, Source or receive handle.
Actual old-Workflow drainage precedes signing. The original Runtime Clock sets firstMono and
`min(15s, original Finish time remaining)` once. Stamp precedes both signer callbacks; returned
public key/device must match the original announcement. Signing errors, invalid identity,
expiry and final Group/Policy contention cannot renew ID/times or trigger cached re-signing.
`final_owner` permits only pure original UI/session checks under Group -> Policy.

No application scheduling, Ready publication, receive installation, LOW causal admission or
SDP/RTC action is supplied by these APIs. Ready Source must require HIGH's actual old-Workflow
drainage, bounded receive installation, publication marker and fresh native authority, then
pay before cloning this same native artifact. LOW Ready admission and SDP/RTC are downstream
missing consumers. Remote skew never extends the local deadline.

## Successor packet claims (24 October)

Extraction now moves original packet-reservation closing rights rather than subreserving
only currently unused positions. Private `prepare_packet_claims` retries the same parents
after cache retirement and retains both one-row children on success. Slot lenders compare
the original pair/direction and table identity and require native activation. PacketLedger
still owns exact OfferId authorization. Neither lender falls back to ordinary capacity.
Successor slots retain Exchange through actual return, including separated consumed input.
Old confirmation retirement remains synchronous inside an actual LocalJoin borrow; a future
detached retirement task would need an independent original fixed-plan metadata anchor.

## Prepared Ready capacity and terminal HIGH cache cleanup (24 October)

`prepare_sdp_capacity` now pays a separate32KiB Ready envelope before extracting the original
lane/slots. A refusal rolls back payment and leaves old confirmation usable. Closing the
original row reserve during that preparation reports Unauthorized, rather than temporary
slot Capacity; genuine slot pressure remains Capacity. Dedicated internal capacity-only
Producer lenders now exist; they expose no Ready protocol effect. The original affine owner
carries both reservations through whole-plan cleanup.

Private HIGH cache cleanup requires actual native Finish history, irreversible old closure,
the same scope/local/join/key and actual call allocation. Outgoing ownership also compares
the actual original PlanBinding. Only matching protected confirmation cache rows are removed;
pair counters/replay, native results and admission histories remain. Source prunes the same
terminal HIGH producer only after actual flights drain. LOW and unrelated rows are preserved.

## Whole-plan cleanup observation (24 October)

`ConfirmationControl::retire_all` irreversibly fences successor preparation/lending and
returns PlanRetirement. Its `is_drained` requires both actual old Workflow destruction and
actual last successor-capacity destruction, including a preparation or extracted ticket
which has not become an Exchange. `is_plan_drained` is the corresponding pure observation;
before closure its caller must independently fence new admission. Native orphan collection
already requires the original dead lease. Native Parent Final uses this combined witness.

`ConfirmationRetirement::is_drained`, `ConfirmationControl::is_drained` and successor
`confirmation_drained` retain their old-Workflow-only meaning. Do not substitute them for
whole-plan cleanup or make them wait for the successor: that would deadlock causal Ready.
Future Ready/Lower/ACK owners must retain the same Exchange one way through actual Drop,
or explicitly extend the original lifetime count. No wire or persistence format changes.

## Original channel key custody (24 October; no SDP/RTC authority)

Authenticated opcode10 uses a separate version3 Control body, exact parent RowId and
original selector/action/handshake. Claim186B and Release218B accept no renderer clock,
Finish evidence or claimed confirmation boolean. The214B reply binds original parent,
action, handshake, epoch, native signed Finish ID/hash, first native until, remaining time
and one original-session receipt. Borrowed has1..30000ms; Closing/Released have zero.
The existing fail-closed opcode/version/class/length/header checks precede counter debit.

First Claim resolves the actual indexed original plan/Control after child Return and holds
the actual UI commit, Coordinator and Route admission through the final nonblocking latch.
It freezes confirmation adoption and creates one retained Release obligation. Recovery of
an existing Claim and exact Release work after End/lock/expiry without a current grant;
neither can create a replacement Claim. Normal Plan-final/closure requires Release and
actual Root drainage independently. Physical abandoned-owner GC is separate and requires
the exact collected Session, dead lease and actual last-owner/Root drainage evidence.

Broker22 keeps custody separate from old confirmation admission. Only authenticated Finish
Input arms its once-bounded provisional ceiling before SDK callbacks. Actual SDK/result/
settlement/Return precedes Claim. Request-start plus native remaining time only shrinks local
custody; native until is never compared with JS time. Cleanup retains original framing keys,
counters and receipts through lost Claim/Release replies and releases before Plan-final.
This command carries no SDP/ICE plaintext and issues no successor/RTC or activation authority.

## Original native key-custody proof at463a4e1a (historical checkpoint)

`ProtectedCryptoPlan::confirmation_custody(control, native_mono)` returns an opaque fixed
ConfirmationCustody only for the identical original plan/Control allocation after actual
native Finish publication. It retains no Workflow. Exact native call/pair/actor/session/policy
epoch cells and the original immutable Finish window fence `remaining_at`. Native must sample
its own Clock outside gates; renderer time is not accepted. Old phase Closed after HIGH
extraction is expected and grants no renewed confirmation authority. `contains_custody`
compares original allocation identity; copied FinishEvidence cannot construct this proof.

This trusted Rust API is not itself an authenticated browser receipt. The opcode10 adapter
described above now supplies original parent/Session/UI admission, actual Return/children
drainage, adoption freeze, retained uncertainty and Release-gated Plan-final. It does not
provide Ready/SDP/RTC activation authority. Separate successor-close/drainage is implemented
by the whole-plan API described above.

## Native high-side pending successor (24 October; unscheduled)

`LocalJoin::prepare_high_sdp_successor` accepts only the original protected HIGH pair after
native Finish-open. Exact actor/session/policy cells, call/pair allocations, protected epoch,
binding and immutable native Finish window remain mandatory at the final native fence.
Its sorted helper choice is immutable and checked against actual native Group membership.
Reserved and Transferred live in Pair before a fallible return. Capacity retries preserve the
same owner; End/expiry does not recreate it. Returned SdpSuccessor exposes only original
confirmation drainage and first-window metadata, never Exchange, budgets, keys or RTC.
It is no IPC command and application maintenance does not call it. Causal Ready, browser key
phase transfer and activation are still missing. LOW has no equivalent extraction factory.

## SDP phase retention (24 October)

`prepare_sdp_exchange` can reuse the exact live owner, but cannot replace a closed owner
still retained by external handles, prepared input, or actual Lower custody. Drop those real
owners before retrying; closing alone does not establish retirement. The ledger releases its
own closed entry during retry without clearing pair/replay/sequence/action history. No wire
or persistence format changes, readiness permission, or new attempt allowance follow.

## Original native Finish evidence (24 October)

`ConfirmationControl::confirmed_finish()` returns read-only `FinishEvidence` only after a
successful application-bound Finish result. Its message ID/hash identify the native signed
object; `transition_until()` is the first monotonic transfer-custody expiry. Evidence remains
readable after End/expiry and grants no current action, Ready, SDP, key or RTC authority.
Both native collectors preserve original capacity until this30-second window expires or
original actor/session/policy/pair authority closes. Original action and Source deadlines
are unchanged. Successor/Ready factories must check time/current authority at final admission;
an open capacity handle or historical evidence cannot substitute for that check.

## Signed Ready wire value (24 October; admission unavailable)

`Body::PairReady { header: ReadyHeader }` uses tag5. It binds original epoch, high issuer,
low target, both joins/key references, handshake and native signed Finish ID/object hash.
The signed helper list is strictly increasing with at most two non-endpoint members. Current
route authorization checks epoch, all helpers and policy; a helper permit must name a listed
helper. Existing tags/domains/version are unchanged. This is public signed metadata, not a
native Ready receipt. Both endpoint intake paths currently refuse it; generic public queues
and ordinary SourceActivity cannot substitute for the pending exact native admission.

## Affine successor capacity (24 October; capacity only)

`ConfirmationControl::prepare_sdp_capacity()` prepays one192KiB envelope and moves two
unissued positions into a child of the ORIGINAL action reservation. It creates no Crypto
position or readiness deadline. Keep that exact non-Clone owner through retries; another
preparation refuses until abandonment. `transfer_sdp_capacity(prepared)` atomically closes
the original Control/Workflow and moves its idle Crypto lane. Busy/pre-effect refusal returns
the SAME preparation. The opaque ticket exposes only original confirmation retirement and
closes an unadopted lane on Drop. It retains no Workflow or protocol/RTC authority. Native
Exchange adoption, causal Ready and browser key transfer are still absent; UI stays off.

## Serial native work consumer (24 October; validation in progress)

Broker21 adds `observeNativeWork(owner, channel, selectedKey)`. The exact accepted selected
key and original broker/channel allocations plus authenticated Ready are required. Repeated
observation returns the same retained observer; `close()` is irreversible. It consumes existing
public descriptors through strict validation and original authenticated Input/admission/results,
without fresh factory requests or inferred pair readiness. Only one parent and current child
are supported. Child completion resolves its exact retained intake, not the latest continuation.
End joins the actual metadata/attempt owner outside the execution lane before SDK drainage and
serial cleanup. This is not replayable `VoiceV2Native.events`, SDP/ICE or UI activation.

## Original work cleanup contract (24 October; validation in progress)

Broker21 retains Broker20's metadata adapter2 contract, including `readWork(owner, executor, fromSlot)` mapped
to existing main-window `read_voice_channel_work`. This public metadata remains available
after End/lock and never grants an action or RTC effect. Close-first `settleSetup` now stops
first effects under the native UI commit even if outstanding work returns Capacity; cleanup
routing stays open. Attached parents require exact issued/ACKed final delivery before normal
closure. Actual broker SDK/RPC drainage precedes unseen-work history/Settle/ACK/Return and
separate Plan-final2. Unknown/empty/Pending/refused remain distinct. No wire tag or grammar
changes here; application V2 activation and the full VoiceV2Native adapter remain unavailable.

## Application-bound effects and native scheduling (24 October; validation in progress)

`BoundServer::bind_application` now selects normal typed authenticated action/final dispatch
using its retained weak native Context. No renderer/body flag enables effects; each adapter
still resolves its original selected owner, parent/action and final UI commit. Context-free
`bind` remains Status-only. Header authentication and the closed `requests::wire_shape`
predicate precede counter debit; Data Result additionally resolves the original paid Phase.
The test-only Input contention injection remains absent from shipping builds.

`voice_participant_peer_snapshot(grant, permit)` transfers one affine4KiB payment through
the Actor request and actual output. It returns the native context epoch and at most64 proven
peer handles; no serialization or owned-Vec extraction exists. One waiter is admitted before
the oneshot. Scope, original grant/watch and resource provenance are checked by Root. Caller
loss or Actor stop cannot refund a still-owned command, waiter or retained output.

Maintenance produces exact Pending Derive retries, new proven Derive work, actual returned
confirmation continuations and actual incoming snapshot actions under one native position.
Those8KiB workers retain their original UI commit through shared Actor publication. Metadata
remains observation only; Input/admission/result/ACK/settlement/Return authenticate separately.
`VoiceCryptoBroker.returnNativeDerivation(owner, channel, chain)` requires those exact retained
allocations, coalesces actual settlement/Return and preserves keys. New flights are refused
after retirement; End drains existing ones before final cleanup. Broker21 rejects incompatible
retained older brokers. This is not `VoiceV2Native.events`, SDP/ICE or live RTC activation.

## Existing native work snapshots (24 October; inactive integration)

Main-window `read_voice_channel_work(owner, executor, fromSlot)` accepts canonical original
owner/executor and a numeric0..32 slot. It returns one fixed public `snapshot` containing
`nextSlot` and nullable `work`. Work has original RowId, full native purpose (including the
strong original parent's selector for a child), distinct preparation state and optional
action/version/inputTag. RowIds and all u64s retain canonical hex/decimal-string forms.
Attached means an action identity was registered, including after ordinary compaction;
it does not assert a live Phase or fresh Input. Current state needs authenticated history.
`voice-ipc-work.ts` validates the closed shape and exact request selection, slot relation,
state/action consistency and impossible self/parent/trigger references. Metadata never
authenticates an action or replaces native Input/admission/result/cleanup receipts.

This is synchronous existing-history observation, deliberately available after End/lock on
the original main-window capability. Registry provenance and its paid serial projection
precede the bounded32-slot ledger scan; no lazy owner factory, live-grant upgrade, Actor
request, payload or new work is involved. The same8KiB original bootstrap row funds either
setup or work serialization into one hard-capped2,304B JSON body. Exact projected Row/parent
owners remain paid until serialization; the reply does not retain the process ledger/index.

`nextSlot` is a scan hint, not `VoiceV2Native.events(lease, after)`. Pending may become attached
without changing RowId, so callers must rescan. Empty is not absence or drainage evidence;
cleanup must first drain admitted production, then recover/close actual Pending or attached
rows before channel settlement. Broker21 implements cleanup and explicit single-pair forward
consumption. The complete production events/multi-peer adapter remains unimplemented.

## Native pair confirmation observation (23 October; inactive integration)

`ChannelSync::voice_pair_confirmation(&Arc<CallGrant>, PairSelector, handshake)` and the
typed bounded `ServerActor` request return `VoicePairConfirmation::{Confirming, Established}`.
Only an existing protected pair belonging to that actual participant's original grant and
implicit watcher can answer. Peer, remote join/key reference, handshake and creation epoch
must match; the protected epoch must still equal the current native context epoch. Current
actor, membership, policy, room incarnation and call/watch/pair leases are rechecked.

The fixed result is local observation, never a capability, remote delivery receipt or SDP/RTC
admission. Low becomes Established on signing Finish; high only after committing its open.
An Established answer must not retire Finish retry custody. Healthy repeated observation
creates no persistent owner, charge, action, packet, deadline renewal or revision wake. The
member predicate copies only two booleans; control/directory validation, reconciliation and
context eligibility retain their normal roster allocations;
the Actor wrapper retains its ordinary bounded mailbox/oneshot overhead. Clock callbacks and
expiry retirement run outside final Group/Policy guards, which use a fresh sample and refuse
contention. Reply loss requires requerying the same identity, never inferring establishment.
This adds no Tauri command, serialized byte path, wire or persistence format.

## Authenticated browser child row and private interoperability fixture (23 October)

`VoiceChannelConfirmationHandle.row()` returns its cached authenticated native RowId or
null. Caller-supplied continuation hints never authenticate that value. An authenticated
Begin/Input/history response may establish the original row; Pending establishes lookup
identity only, not action admission or pair readiness. Native Respond still independently
requires its original same-parent accepted Opened action. Broker21 refuses older retained
HMR shapes rather than adopting an incompatible handle.

A normal application-bound listener selects exact v1/v2 native adapters only after real Header
authentication and AEAD opening. Result Data allocation resolves the original Phase before
allocation. Two separate test-only Node processes use that actual dispatcher, broker, WebCrypto,
non-extractable selected keys and HTTP/BYOB transport. Their fixed 4KiB control frames carry
only public selection/bootstrap/work metadata, never Input, Result, keys or SDP bytes.
The Node Origin shim supplies no evidence about packaged WebView/CSP/ACL behavior.
Current Windows test measurements include its negative seam and exact post-preflight
sequence observer: physical Control 12,228B/12KiB, complete service 24,664B/32KiB. The observer
proves preparation of that request only; actual UI/Actor admission is separately tested.

## Private native-origin Derive (23 October; draft)

`factory::native::produce_derivation(Context, Route, PairSelector)` is a private Rust entry,
not a Tauri command. It returns an opaque non-Clone future yielding native completion and
bounded RowId metadata. It exposes no Tokio abort handle, key/Input/result bytes, action
grant or browser drainage flag. Dropping the observer detaches the actual paid task.

The actual Route must be indexed by this Context's canonical channel registry. A live
Route from another registry is refused even with the same selected owner allocation.
Fresh native selection/generation/server/grant/live-Route checks still precede Pending
and Actor work. One native position per original Session has an8KiB ordinary payment
covering complete preparation/task/output before its first await. The physical4KiB task
and shared pool limits are unchanged. Native payment and canonical routing persist through
actual output collection; shutdown cannot infer native idle from physical idle alone.

## Child admission uses the original final fence (23 October; combined draft)

Parent and child engine adapters share UI-commit -> try-Coordinator -> try-Route -> try-Engine
after the original Clock sample. Actual original-lender capacity preparation precedes that
sample. Contention refuses with Capacity and retries resample without deadline renewal.
The child borrowing decoder/original parent resolver validates the exact action and finishes
before constructing the pending async frame; only the resolved child/byte count or serialized
history survives. Construction performs no Actor query/Work/engine admission. Whole returned
future/output remains additive with its later final-admission or sealing call frame; the
earlier synchronous graph includes actual reconciliation snapshots. Candidate/lender metadata
remains explicit. Combined focused measurement is12,220B/12,288B Control, child admission3,446B;
the complete native gate passes759 tests at9109f20d. This does not activate production dispatch.

## Child Result preparation custody (23 October; inactive adapter)

The original authenticated Incoming and child Work reserve the existing8KiB Data task
before asynchronous binding/UI preparation. This is capacity ownership, never an engine
or publication grant. One shared physical/payment allocation survives every worker/output
refusal too; its actual UI commit is installed while uniquely owned before Body/Actor sharing.
Historical lookup stays synchronous without Work/task admission. The original output Buffer
still transfers directly, and no browser/drainage fact is inferred from local task completion.
The ordered Worker retains Work before publication/Incoming across all cancellation points.
Current complete Control measures12,220B/12,288B; the Result task retains its8,192B guard. Production dispatch
and complete native/browser integration remain disabled and unaccepted.
## Retained child browser continuation (23 October; inactive draft)

`nativeConfirmationFromChannel(owner, channel, plan, purpose, row?, identity?)` requires the
original selected broker/channel. Supply both authenticated child hints to continue a known
row/action, or omit both to recover first/lost Begin on the same prepaid descriptor. Unknown,
Pending(row) and attached(row, action) remain distinct; Pending grants no action authority.
The closed Start/Respond/Incoming purpose is a lookup hint, not native authority. At most nine
child descriptors use one shared original parent selector, pair and immutable request deadline.
Native result metadata cannot establish remote confirmation or RTC readiness.

Actual Derive engine/read/result drainage and its ordinary Return precede lending the same
phase to a child. The original action/input binding, native permit and exact output survive
uncertain RPCs. Child ACK/settlement/Return precede parent Plan-final cleanup and key collection.
Every descriptor retains its global fixed row position, including when no ActionRecord exists;
transfer to an ActionRecord consumes that exact claim, never a second allocation or early refund.
End drains actual local SDK/read/cancel work before handing unresolved history to the original
channel driver. Begin(false) and exact child Return precede parent Plan-final; refusal alone
does not prove absence. Fixed history and row claims survive until actual channel unlink and
owner retirement, in either order. Broker17 refuses earlier retained HMR shapes.
The structural buffer/row inventories are declared
application custody, not a bound on JavaScript/WebCrypto implementation heap or allocator slack.

## Child Begin adoption (23 October; inactive draft)

Existing v2 Begin8(true) now has a separate inactive native executor. Start/Respond resolve
the original indexed parent and use the existing counted factory. Incoming(role) takes one
bounded native snapshot and adopts only its actual original Decrypt action matching that role
and opaque plan. Missing input returns a retryable Capacity refusal without reserving a child
from the role alone. Exact known-publication attachment retries use the SAME indexed child,
without snapshot dependency or another Actor factory. Begin(false) remains read-only history.
The production listener does not dispatch this executor. HANDOVER records pending validation.

## Confirmation child Input/result adapters (23 October; inactive draft)

Input tag7 has a430B fixed prefix with child RowId, original action identity, ORIGINAL parent
RowId, full protected binding, engine bytes, native-selected role/direction and sequence, then
u16 AAD/body lengths and borrowed bytes. Chain identity remains the original parent's serial.
The browser decoder requires the exact original bootstrap/binding and preserves u64/u128 values.
These fields describe the actual Root input; they cannot create an action, token or parent.
The actual InputCustody/Work remains with the Data reply through collection.

Separate inactive adapters admit only the actual Root engine permit, ACK the exact retained
receipt, settle the original action and Return the child loan. Result3 moves the original opened
Data Buffer into the Actor body. Its exact action/operation/output is resolved again natively;
the original UI commit orders first publication against lock. Shared native custody follows the
actual body/command/completed reply even after the worker is lost. Historical results are past
metadata only. No effect opcode is enabled in the production listener. HANDOVER distinguishes
passing Input checks from pending Result and complete-suite validation.

An exact child Return also closes uncertain native Pending preparation after its actual
factory/output has drained. Its ClosedPending reply deliberately retains no Action and
asserts neither engine settlement nor Phase/Root drainage. This enables parent Plan-final;
it never changes Return into a whole-plan retirement or proves an absent Root publication.

## Separate confirmation child request grammar (23 October; inactive draft)

Child requests use version2, the unchanged104B parent pair selector, original16B parent RowId,
then closed purpose:0 Start(None),1 Start(previous32),2 Respond(trigger RowId16),3 Incoming(role1..9).
The existing operation suffix follows unchanged. Begin8 requires zero header RowId; later
operations require a canonical non-parent child RowId. Result3 requires Data, all others Control.
Only Return0 is permitted for a child; Retire1, ClosePlan2, Status9 and FinalAck7 refuse. There
is no fallback to v1. The Rust decoder borrows output from the original admitted body; browser
encoding allocates only its one caller-prepaid exact frame. The largest supported Control/Data
plaintext is234/764B. Shared36 vectors preserve full u64 serials and every purpose/action form.

The new inactive Begin8(false) child-history handler checks actual original Session, full
parent selector/RowId, indexed parent allocation, selected owner and exact descendant purpose.
It permits only child Sealed/Opened/Rejected outcomes, not Derived. Missing history and retry=true
refuse without any factory, loan or Actor call. Production admission remains unchanged: only
Status9 and v1 existing-history Begin8(false). See HANDOVER for source-specific validation.

## Original Plan-final adapter (23 October; validated inactive integration)

The inactive authenticated grammar extends existing ClosePhase opcode6 with distinct mode2
`ClosePlan`. Mode0 Return and mode1 Phase Retire retain their exact bytes and immutable meaning;
the existing synchronous Phase handlers reject mode2. A separate async adapter resolves the
full Derive purpose/header RowId on the original Session and holds the actual application UI
commit through Plan intent and Root retirement. Neither new factories nor a Phase loan are
needed. It remains valid cleanup after End/lock, but cannot install intent after normal close.

Plan final receipts use kind2 in the existing100B layout, with a distinct proof domain. Generic
FinalAck7 accepts only the stored issuance, original Session and exact proof. Browser decoding
must explicitly expect `retire-plan`; default Phase decoding still rejects kind2. Shared Rust/TS
vectors cover Pending/Issued/ACK. All251 focused native handoff and724 complete native tests pass; HANDOVER records the
complete validation scope. Production loopback admission still permits only Status9/existing-history Begin8(false).
Child framing/results, browser key/Phase transfer and live RTC integration remain incomplete.

Retained browser broker14 uses separate Plan cleanup only after authenticated Phase-Unauthorized
and exact settled/localDrained metadata. Lost or Pending Phase replies retain mode1. Once mode2
is selected it cannot revert; issuance and ACK decode with that same mode. Original keys/counters
remain through final ACK and native setup/channel preflight. Old HMR pools refuse reload rather
than create a second allocator. Framed browser mocks pass; this is still inactive native dispatch.

## Native confirmation child checkpoint (23 October; inactive integration)

The inactive native ledger adds original-parent `Start(predecessor)`, `Respond(trigger-row)`
and actual incoming-action registration. These are trusted Rust factories, not new IPC opcodes.
Every child retains its actual indexed Derive parent and uses that parent's opaque Root plan.
Reservation and whole-plan retirement serialize under Index -> parent State. Native attachment
claims the actual Action and role in that same transaction before fallible description/loan
binding. A stored publication skips Actor work on retry and keeps its original preparation.
Fixed native row cost is2,304B, still32 shared positions; group/process limits are unchanged.

Roles1/4/7 are Hello,2/5/8 Proof and3/6/9 Finish. Direction follows the original low/high role;
10/11 remain reserved and unsupported. Explicit Start predecessors use the prior actual Hello
reservation id, including an unsealed/failed candidate. Response uses the actual same-parent
accepted decrypt Action, retained through local Return/compaction; high-side Finish has none.
A child can only Return. Original-parent Plan-final intent after earlier Returns is implemented
in the newer inactive adapter draft above; its framed browser cleanup is implemented; complete child/browser key transfer remains open.

`Root::voice_confirmation_actions` and the typed ServerActor method return up to four original
pending Arcs fairly without dequeueing or issuing authority. Trusted native callers transfer one
affine4KiB snapshot permit into the call. Its bounded RPC waiter and actual command/output share
paid custody until both collect, including Actor stop and Root refusal. Output exposes borrowed
actions only; returning the same permit first destroys its actual32-handle backing Vec. The current Actor membership map is borrowed,
not copied. Actual registration, current native selection, Root engine/result checks and eventual
RTC admission remain independent. `ProtectedCryptoPlan::handshake` exposes fixed historical
binding only. Neither method reconstructs an action, token or key from renderer metadata.

No new production listener/desktop activation path is enabled. Focused/layout and complete combined
checks pass; see HANDOVER for its separate checkout and evidence scope.

## Native handoff continuation work (23 October)

The native owner has accepted the renderer contract in
[VOICE-V2-NATIVE-HANDOFF-CONTRACT.md](communication-recovery/VOICE-V2-NATIVE-HANDOFF-CONTRACT.md).
Its implementation is still incomplete. The current branch adds canonical Derive Input
(tag5,541B fixed plus transcript), actual admission permits (tag6,78B), original action
ACK/settlement and browser post-End final exchange. These adapters remain outside production
dispatch; the current whitelist is still Status9 and existing-history Begin8(false).

Input binds original RowId/action/context/points/engine size, exact u128 room and decimal u64s.
Root chain generation is distinct from UI generation, and native monotonic deadlines are not
browser time. Browser v13 prepays one affine128KiB intake before Data read and transfers it
without renewing its15s deadline. One original terminal plan is pinned per pilot channel.
End cleanup retains original framing keys/counters through native final issuance and ACK;
ordinary Return remains immutable and native preflight independently authorizes channel close.
The original Derive row now retains opaque protected-plan provenance and a separate native-only
`ConfirmationControl` across ordinary compaction. Returning an action's loan does not close its
plan. End can occur before any successor exists; channel closure and history collection therefore
also require the original Workflow's actual retirement publisher. Trusted `retire_plan` consumes
that original control outside native locks after local drainage, settlement and receipt ACK.
It never relabels Phase Return, reconstructs authority by ID or treats weak-zero as drainage.
No renderer opcode exposes this whole-plan cleanup operation yet.
No complete confirmation continuation, SDP/ICE/RTC or WebView acceptance follows from this.

Trusted Rust actor controls now include routing, original-participant peer observation and
cleanup-only stop by the actual CallGrant allocation. Native End captures that original grant
before revocation; a lost admitted stop reply does not suppress cleanup, and an old/foreign
stop cannot remove a replacement. Stop is not a proof of SDK/input/transport drainage.

The Root also excludes legacy call ingress/egress for a server with a live V2 participant,
even during routing pause, and clears prequeued legacy writers at publication. The accepted
contract documents this coarse server scope and the separate App generation fence.

## Native engine admission under contention (23 October)

`CryptoAction::with_engine_admission` prepares a candidate Crypto credit from its original
lender before sampling the original Clock. Resource/Workflow/reservation waits occur before
that sample. The scoped final opportunity uses only nonblocking UI commit, Coordinator, Route
and Engine acquisitions, in that order. Contention refuses with retryable Capacity and an exact
retry samples time again. Current generation/selection, original leases, deadline, bytes and
settlement/terminal checks remain mandatory. An existing permit returns its original serial;
a local capacity refusal reconciles a permit concurrently installed after preflight.

The same prepared credit moves into Engine exactly once. An unused candidate remains outside
the native callback, so its potentially blocking destructor runs after all final guards drop.
This is retirement of provably unstarted local preparation, not a refund of an admitted engine
or transport attempt. No wire/persistence format, deadline, work limit or production switch changes.

## Integrated V2 routing and call contract (23 October)

VoiceRouting is an explicitly local Root control with Disabled as its default. Opt-in normal
dispatch/scheduling uses existing authenticated V2 endpoint/source/helper admission. Changing
to or from Direct revokes the affected runtime policy lease; Disabled/Forwarding pauses do not
convert or end it. No desktop caller enables this switch.

VoiceV2Call's native interface requires exact-retry start/submit/end and non-dequeueing event
pulls; these commands are not implemented by this integration. Events and RTC effects bind
exact join, peer allocation and OfferId; submission reports local admission, never delivery.
App mode pinning excludes legacy writers into a V2 join, but voiceV2Activation is unavailable.
The native handoff whitelist remains Status9 and existing-history Begin8(false). Input/permit,
SDP/ICE actions, authenticated post-End browser final exchange and real WebView acceptance
remain prerequisites. VOICE-V2-CALL-DRIVER.md records the complete incoming contract.

## Inactive terminal closure and final receipt (23 October)

ClosePhase6 requires version1, complete104B purpose and one mode byte:0 returns the original
action phase;1 retires the original whole confirmation plan. Plaintext is106B. The105B mode-less
shape was never enabled in production and now refuses. First choice is immutable while copies
remain. Pending supports only ordinary local closure, never whole-Workflow retirement.

The inactive finalization adapter authenticates original Session/Control, complete purpose and
exact header RowId before terminal Close6 or FinalAck7. Phase admission requires actual native
engine settlement and any actual terminal receipt ACK. It takes no Work/Input. One gated
non-waiting compaction visit shares the sole visitor with wait_compacted; delayed copies/Root
owners yield Pending/refusal rather than parking a listener on a non-notifying Root snapshot.

Separate final replies are100B: version1/tag4, RowId16, action serial8/version8/inputTag32,
mode1 (terminal=1), disposition1 (0Pending/1Issued/2Acknowledged), proof32. Pending padding is
zero. Noncanonical fields and contradictory ACK-without-proof refuse in release. Browser
decoding requires expected row/action; an expected proof additionally requires Acknowledged
with that proof. The242B history schema remains unchanged and grants no engine admission.

Native intent retains the SAME independent SessionIdentity allocation. Stored issuance names
original transcript/full purpose/RowId/action/mode. ACK compares that exact stored proof and
allocation after End/lock or lost replies; normal channel closure requires final ACK. GC still
requires original physical identity, dead lease, original Root readiness and sole indexed
ownership; it need not invent ACK to discard unreachable history. No new opcode is enabled.

## Native final snapshot and browser cleanup retry (22 October)

`ResolvedRow::confirmation_status() -> Result<ConfirmationStatus, VoiceError>` reads the
original Live Phase or the same final-intent Phase retained after local compaction. Unknown
or removed IDs are errors; Pending/ClosedPending/ordinary continuation report NotRequested,
never fabricated Root Drained. This native-only snapshot is absent from the 242-byte history
wire schema. It is neither final issuance, authorization nor a notification API.

Compaction preserves that original paid Phase before detaching Live. Channel closure and
history GC separately require requested final retirement readiness. No observer clone,
transfer gap or fresh reservation exists; existing layout guards include the retained pointer.

Broker v12 automatically retries only already-started `settleSetup`/`collectChannel` cleanup
after an actual rejected RPC. One original driver owns one injected-Clock wait, coalesced
with availability on the same Signal. A completed refusal starts the next one-second
interval; no missed-tick replay or pending-RPC overlap occurs. Success cancels the timer;
stale callbacks cannot wake a successor. Older retained brokers through v11 refuse adoption.

Actual SDK/read/linked-chain drainage still precedes cleanup. General action retries remain
availability-driven. This does not implement authenticated post-End action/final exchange,
final issuance/ACK or a production Actor/MLS/WebView action flow. HANDOVER owns test evidence.


## Retained history transport (22 October)

VoiceCryptoBroker.recoverChannelHistory(owner, channel, purpose, expectedRow=null) requires the
actual retained owner allocation/channel handle and an already established original Session.
It is deliberately non-async so identical pending queries return the SAME stored Promise.
The exact peer/join/keyRef/epoch selector is copied/validated; null expectedRow is only first
unknown-ID recovery. A canonical existing RowId pins subsequent metadata. Unready or occupied
history returns busy without setup, ordinary admission or another queue/driver. Status during
history returns uncertain. v11 retained brokers reject incompatible older HMR state.

The private wire is Begin8, Control, zero logical header,106 plaintext/122 cipher bytes,
retry=false. Only the application-context service admits it beside unchanged Status9; a server
without that context refuses before counter/body admission. Native resolves the original paid
purpose without a live-grant upgrade or factory rearm. Response is Control with3 or242 plaintext
bytes (19/258 cipher); Rust/TypeScript share replies/vectors.json. Canonical exact u64 decimal
strings, RowId, action/receipt identity, fixed padding/flags and native opaque receipt digest
are checked. The digest is no browser-created Root receipt or ACK authority. localDrained means
local Phase only. Other generic outcomes are codec compatibility, not enabled effect handlers.

Original session MAC/AEAD/request binding and monotonic spent TX/RX apply. A malformed opened
body still spends RX. End can resolve an observer retired while actual SDK/read cancellation,
query/body/key and original paid position remain retained. History refusal closed/stopped/error
never retires the channel, acknowledges setup or refunds its payment. No raw-key/frame API,
replacement Session, factory/input/result/ACK/settlement/close/final request is exposed here.
HANDOVER records focused evidence and pending complete gates; live V2/RTC remains incomplete.

## Original variable Workflow observation (22 October)

HandoffLoan::retire_confirmation_observed consumes the original loan, closes its original
confirmation plan and returns a native-only non-Clone ConfirmationRetirement. The existing
retire_confirmation unit API delegates and drops that observer; ordinary loan Drop still closes
no plan. is_drained observes only the original VARIABLE Workflow's actual last-field retirement.
It grants no key, engine, packet, call, RTC or replacement-plan authority. Fixed history and
independent packet slots are outside this signal's scope.

is_drained() -> bool is a monotonic snapshot only, with no waiter, wakeup or scheduling guarantee.
OBSERVER_MEMORY_BYTES is pointer-sized caller witness storage, not wire size or a new reserve.
The unchanged2KiB retained graph pays the flag and final publisher. Workflow and HistoryPlan
borrow the SAME original pool from their binding's metadata credit; all pool-identity checks
remain exact. Native must also count its enclosing state/task/output in existing paid control
capacity and retain this SAME witness across cancellation. Missing proof cannot be recreated
by handshake ID. The inactive native Phase retains the SAME witness in original paid State before publishing
local completion. confirmation_status distinguishes no final intent (NotRequested), original
closure still outstanding (Closing), stored witness not yet ready (Draining), and actual
variable retirement (Drained). It allocates nothing and invokes no Clock/grant/Root callback.
is_drained still reports only LOCAL16KiB return. Existing compaction may drop Phase/witness;
absence is never full-retirement proof. Production consumption, final-proof capture/transfer
and bounded native retry coordination remain unimplemented.

## Native channel/action history collection (22 October)

Registry::collect_retired receives the actual native action Ledger. When the original channel
row is physically removable (closed, setup finished, dead lease, no independent Session/public
or Row owners), it transfers a private CollectedChannel witness outside Registry locks. Only
bootstrap can construct that witness; it has no renderer constructor or serialized identity.
Ledger remembers it only for the same original grant allocation/executor/lease. A subsequent
bounded sweep removes only Body::Drained or explicit ClosedPending, plus dead lease plus recorded proof plus sole indexed
Row ownership. It runs on every collection hook, including an empty registry, so late metadata
handles cannot strand the one-shot evidence. Missing history is still an error, not a drained
status. Neither index serial resets when a slot is reused.

Both explicit setup-failure cleanup and final channel collection hold the original UI commit
across original-selection lookup, Ledger::channel_may_close and routing closure. Every matching
action must already be compacted or explicitly closed as a native Pending; Capacity leaves Control available for its ACK/settlement/phase
cleanup. This is not browser SDK or full Root Workflow drainage proof. Production action
transport remains unfinished; the listener still serves Status only.

The inactive Pending ClosePhase adapter checks the actual opened Incoming belongs to the Route
Session, then resolves the SAME header RowId and complete decrypted purpose through the actual
native Ledger. An active Registration refuses. PendingStatus::Closing fences Begin while
actual local preparation retires outside native guards; Closed { actor_handoff } preserves
that observed native handoff marker and never recreates a factory on retry. This local terminal
has action=None, receipt=None, engine.settled=false, acknowledged=false and drained=false.
wait_compacted may return that explicit local closure; callers MUST inspect its disposition
instead of treating success as attached-Phase/Root compaction. Slot/serial/pointer checks reject
removed native handles even on repeated closure. No renderer bool, grant upgrade, task, Clock
or new variable loan is accepted. Actual retained-broker SDK/RPC drainage must precede the
request; authentication alone does not prove it. Browser wiring and Root-independent cleanup
still remain open.

## App-owned public bootstrap and status channel (21 October)

`setup_voice_channel({owner, executor})` requires the unlocked session and actual selected
native owner/executor/generation. A failed/unstarted/finished service refuses before RNG or
registry admission. It returns exactly Ready{owner,executor,kind,port,transcript},
Pending{owner,executor,kind}, or Closed{owner,executor,kind,nativeSetupDrained}. IDs are the
canonical voice- plus sixteen lowercase hex digits and 64 lowercase executor hex digits.
The transcript is fixed public metadata; native ECDH/framing keys are never exported.

`settle_voice_channel_setup({owner,executor})` and `collect_voice_channel({owner,executor})`
are main-window-only, exact original-identity cleanup and remain usable after lock/End.
Their void success requires native Closed and actually drained setup. Unknown retired no-work
is decided under UI commit; active same-owner/wrong-executor requests cannot invent it. Neither
command accepts a drain flag, caller-selected Session/port or replacement generation.

`windowVoiceIpcNative(invoke)` retains the actual stateless adapter object across remounts.
Use it with the retained `VoiceCryptoBroker.nativeChannel(owner,key,native)` and the original
accepted selected-key handle. An incompatible retained invoke/adapter or v7/v8 broker refuses
rather than installing another pool. `status()` coalesces its current physical attempt; later
attempts spend fresh TX on the same allocator. `close()` waits for actual SDK/read/cancel work,
then exact setup settlement, buffer disposal and final channel collection.

Every successful public setup variant owns the same original Row projection guard through
consuming IpcResponse conversion. JSON is written into one hard-capped 2,304-byte allocation;
hex uses fixed 2,048-byte scratch. Delayed Closed/Pending replies remain paid after End/collection
and cannot overlap Ready projections. Stock framework/WebView copies after handoff are excluded
from this application-copy bound. Private/action bytes must use the authenticated channel.

The app binds before window creation and adds only its exact http://127.0.0.1:port connect-src.
The service accepts only the validated fixed native origin and literal Host, POST/OPTIONS
`/voice/v2`, canonical framing and the original five-second connection deadline. HTTP 200 body
starts with 144 lowercase admission bytes, then ciphertext; Status has 19 cipher bytes and
Content-Length 163. Preflight 204 has neither body nor Content-Length. BYOB prefix authentication
and RX debit precede body allocation. Browser IO expiry aborts, then awaits actual cancellation.

The private native factory takes Context + the actual original SelectedHandoffOwner Arc and
PairSelector. Context upgrades the nine actual state owners and reuses AppState's borrowed UI
gate; it accepts no cached unlocked flag, serialized grant or alternate mutex. Its exact actor
query is shared with ordinary native commands. Early/final supplied-selection checks are pure,
including when no local selected snapshot exists. Broad upgraded context drops outside guards
before the admitted worker spawns. The worker retains original actor/grant/commit/work/payment.
The IO state's weak context and retained inline allocations are included in a64KiB process
payment within the same2MiB process ceiling. The measured complete graph is49,120B on Windows
and49,040B on Linux; runtime still rejects a graph exceeding its actual payment. No command or opcode was
added for this private factory. Final channel-closure, action delivery and browser drainage
remain separate preconditions.

Status plaintext is version1 + original 16-byte Session + 32-byte transcript hash. Its only
reply is version1 + Ready1/Closed2 + native-setup-drained0/1. This grants no action, remote room,
pair or RTC authority. Native routing is fenced before final closure; independent header/reply/
public owners retain their capacity until actual drop, and a dead original lease precedes slot
reuse. Factory/action delivery, receipt ACK, settlement and final phase collection remain open.

## Internal channel bootstrap candidate (21 October)

Native-only voice_handoff::bootstrap::ensure resolves the actual selected owner/executor and
matching actor device before constructing one retained ECDH setup. It returns Pending, one
shared immutable Ready output, or Closed with native_setup_drained. That last field describes
native construction only, never browser/provider cleanup. No renderer command accepts it.
The transcript uses closed version/suite1, exact big-endian fields and bounded UTF8/raw-group
lengths; voice-ipc-bootstrap.ts validates public metadata against the original selection but
creates no key, Session or counter. ECDH/framing keys remain private to their native owner.
Actual renderer serialization, IO, browser crypto/ACK and action transfer are not implemented.

## Process-only retained capacity (21 October)

`Resources::charge_process_retained(bytes)` returns a noncloneable `ProcessRetainedCredit`
for trusted native fixed process infrastructure. Zero, oversize and capacity refusal change
no accounting. Bytes share the existing2MiB process cap with group credits; no group record
or Crypto/Forward slot is created. The owner exposes no partition/conversion/early-release
API. An adapter must prepay its measured infrastructure peak, including owner/task overhead,
before allocation/bind and retain the credit through actual task/output collection. It cannot
pay for group/member payloads or authorize protocol work. Aggregate `counts().0` includes it.

## Disabled native handoff framing candidate (21 October)

The private native codec in voice_handoff/channel and pure browser voice-ipc-frame.ts agree on
40-byte headers,144 lowercase-hex admission characters, big-endian nonzero u64 sequences and
the domain `Mewtual native voice handoff v1`. Directional HKDF labels separate header HMAC and
AES-256-GCM body keys. A response authenticates responseHeader || exactOriginalRequestHeader.
The local framing format is not a member wire packet or new room/signalling authority.

Requests use operations Input1, Admit2, Result3, ReceiptAck4, Settle5, ClosePhase6, FinalAck7,
BeginDerive8 and Status9. Only Result requests and Input responses may use Data (up to2064
cipher bytes). Result requests require Data; all other bodies use Control (up to272 cipher
bytes). Input responses may instead carry Control. The minimum body is the16-byte AEAD tag.
Slot is1..64; magic/version/reserved bytes and HTTP Content-Length are exact. Unknown fields,
classes and noncanonical values refuse before admission. TypeScript sequences remain bigint.

Session owns one physical position from fixed header scratch to completed reply collection.
Header MAC/class/length and data capacity precede RX/TX debit. Once admitted, either counter
stays spent on body failure, cancellation or reply loss. Consuming PreparedReply prevents a
second encryption under its issued response nonce. Actual data owns its original Phase; control
uses separate paid capacity. The browser codec authenticates nothing and creates no Session.
Session seed export, bootstrap ownership, actual IO deadlines and actor/browser transfer are
still unimplemented; no listener/command/CSP/live dispatch is enabled by this candidate.

## Validated protected native handoff loan (21 October)

CryptoAction::protected_binding returns immutable native-selected metadata, including after
input compaction. Its original fixed PlanBinding remains charged; projection equality supplies
no engine/result/RTC authority. borrow_handoff(bytes) accepts a trusted adapter's measured peak
and returns an affine HandoffLoan from its existing Workflow. Terminal/settled/expired work,
unsupported budgets, bounds and occupied/capacity lanes refuse without spending identity.
Retain the original loan across uncertain delivery; drop only after actual work/copies drain,
outside Engine/Coordinator/final native guards. Historical retries cannot borrow fresh capacity.

readVoiceIpcBody requires exclusive Response ownership, authenticated metadata and a prepaid
enclosing flight. It returns an owned<=2064-byte buffer after exact BYOB intake, EOF checking
and cancellation/release. The caller owns and charges that buffer until its own drainage.
Errors are fixed metadata. No serialized action constructor or byte-bearing command was added.

Native-only SelectedHandoffOwner comes from the actual published generation and retains Weak
grant identity, fixed original lifecycle binding and a separate paid record. Ledger::begin
reserves row and Phase metadata before pair/derivation factories; mark_handoff precedes the
actor await. Lost/Stopped replies retain that exact counted purpose. attach verifies the actual
Root Action and original pair binding and installs it before returning an ID. No renderer may
register an action by copying fields. The pilot supports derivation only, with 32 total rows.

Ledger::resolve(original_selected, complete_purpose, row_id) and the independent
Ledger::lookup_original(original_selected, complete_purpose) are the cross-module native
operational lookups. The latter scans only the finite32-row index after a lost Begin reply,
when no caller-known RowId exists. It returns Option<ResolvedRow>; None is only absence of a
retained matching row, never proof of drainage. ResolvedRow::id returns fixed reply metadata.
Slot/serial is a hint, not authority: the actual Weak<CallGrant> allocation,
executor, original CallLease allocation and entire peer/join/key/epoch selector must match.
It returns a native-only ResolvedRow retaining the actual paid row; it is neither serialized
nor a once-only worker token. Physical callers must bound simultaneous handles in their own
existing payments. Raw ID-taking status/work/ACK/settle/cleanup helpers are module-private.
Resolution deliberately works after End and actual grant destruction so exact history cleanup
cannot be stranded. Work rechecks the original lease under State immediately before copy and
worker admission; this does not replace final channel/UI/Root first-effect fences.
Original-purpose lookup runs no Clock, charge, grant upgrade or factory admission and changes
no Pending state. It must remain separate from a currently authorized retry through begin:
an idle handed-off Pending factory can resume on the same row/serial, while history after End
cannot re-arm work. No renderer command or channel opcode exposes either lookup yet.

ResolvedRow::reconcile, acknowledge and settle are bounded metadata-only native operations, including
after End/phase closure. They never reloan variable capacity or admit computation. settle and
Phase::close require actual selected-browser/provider/RPC drainage established by the future
authenticated adapter. No IPC accepts a boolean assertion of that proof. compact retains exact
nonreusable historical evidence while removing strong Action/Phase/Grant owners. Independent
terminal control/reply prepayment and final delivery ACK/collection are not implemented yet.

## Selected join-key bootstrap (21 October, complete gates passed)

Main-window commands `admit_voice_join_key(owner, executor)` and
`publish_voice_join_key(owner, executor, permit, publicKey)` carry fixed public metadata only.
The executor is a canonical 32-byte hex identity retained by one browser broker; publicKey is
exactly 65 SEC1 bytes encoded as canonical hex. Admission returns the original native permit/
join and either admitted or closed history. A different executor gets typed refused metadata
with its requested owner/executor and empty permit/join; it owes no settlement and cannot touch
the original generation. Browser selection returns unavailable so its driver can replace the
join, rather than retaining an uncertain engine lane. A closed response cannot reconstruct private keys
or authorize recomputation. Publication fixes its original point before actual actor handoff;
successful exact retries return the same native key reference, including after settlement.

`settle_voice_join_key(owner, executorId)` also works while locked. It closes one paid current-
owner selection even if a delayed admission has not run, or recognizes an exact existing
selection after retirement. An unknown retired owner allocates nothing. Its promise resolves
only after any actual native publisher drains; it grants no engine, signing or RTC authority.
The retained WebCrypto broker's `selectJoinKey` coalesces computation and uncertain replies,
preserves the same key through temporary publication Capacity, and never uses generic fresh-
token generate admission. Compatibility key APIs remain available for existing fixtures.
Complete native/frontend gates, check/build/startup and rendered flows pass; the handover records
exact source provenance and the unchanged-root evidence. Ordinary V2 dispatch and the application
call driver remain disabled.

## Accepted native voice activation retries (21 October, complete gates passed)

`activate_voice_owner(candidate)` can recover that exact currently installed controller or call
after a lost accepted reply. It returns the original owner/group/join metadata; it creates no
new nonce, key, lease or protocol authority. Recovery checks actual retained controller/grant
allocations, the original UI generation and server incarnation after actor/commit waits. It
does not recover Ended, locked, replaced or otherwise revoked installations. A controller retry
preserves its current call. Concurrent duplicates share the first accepted installation; they
cannot replay activation side effects. Pending candidates keep their existing TTL/CAS refusal.
Native admission borrows its temporary grant and consumes it only on success; all refusal and
duplicate-recovery cleanup occurs after Coordinator/UI guards. Normal V2/RTC remains disabled.
The cumulative source passes the complete root, native and frontend suites plus native build/
startup, static and rendered-flow checks; see the current handover for counts and provenance.
Pending validation descriptions in older sections below are historical.

## Native protected pair factory (21 October, full gates pending)

Root::prepare_voice_pair(&Arc<CallGrant>, PairSelector) and its typed ServerActor wrapper accept
the expected peer device, remote join/key reference and epoch. They resolve original watch proof
natively; callers cannot supply a FreshPeer or choose an unrelated explicit watcher. PairReceipt
contains fixed handshake/peer/role metadata only. Exact retry retains original pair/deadline,
including when discovery expired or a different join was proved. It cannot create browser keys.
Only first publication emits a revision. A mismatched creation epoch refuses; automatic native
join/phase replacement remains a separate driver obligation. Existing compatibility APIs and
wire/storage formats are unchanged; no serialized commands, live dispatch or RTC are enabled.

ActorOwner::source_context now reports retryable Capacity for native lock contention before
returning a snapshot. Source batches preserve already-prepared jobs on that local refusal.
All 426 focused Root voice tests,10 actor tests and the external API test pass, zero failures.
Complete backend gates remain pending; no live V2 integration or enablement is claimed.

## Body-free ServerActor voice API (21 October, full gates pending)

ServerActor exposes start_voice_endpoint, start_voice_watch, voice_watch_peers,
voice_endpoint_changes, prepare_voice_derivation, commit_voice_derivation_result,
start_voice_confirmation and respond_voice_confirmation. These trusted Rust APIs retain actual
affine grants/actions and return native charged owners, not renderer DTOs. VoiceEndpointCommand
is an opaque public envelope with private variants; VoiceEndpointError exposes Protocol(error)
and Stopped so callers can distinguish capacity from uncertain actor/reply loss without parsing
text. A closed reply is skipped before effects; reply loss after admission never rolls back
native history. A lost watch reply drops precisely its abandoned affine observer.

The existing mailbox bounds admitted envelopes only. The future native IPC adapter must own
bounded waiting requests, projections, copy accounting and exact retry/ACK/settlement custody.
No Tauri commands or byte-bearing result requests are introduced. Existing Root derivation
requires a proven native pair; production pair orchestration is still missing. Stop ACK now
follows local voice revocation and queued-reply retirement, independently of Closed delivery.

## Root derivation (21 October, focused checks passed)

`Root::prepare_voice_derivation(grant, handshake)` returns the exact charged CryptoAction for
row zero of an already proven native pair. `Root::commit_voice_derivation_result(grant, action,
tag)` accepts only that action's empty output marker after actual engine admission. Both require
the original registered CallGrant and current native actor/session/room/epoch. Equal IDs and
replacement joins cannot adopt the action. Exact metadata recovery does not reconstruct input
or browser keys; production orphan-history/ACK/settlement custody remains a separate adapter.
These are native Rust APIs, not exposed serialized commands. Verification is recorded in handover.

## Root confirmation results (21 October, validation pending)

`Root::submit_voice_confirmation_result(grant, action, ciphertext, tag)` and
`Root::commit_voice_confirmation_result(grant, action, plaintext, tag)` require actual native
CallGrant and retained CryptoAction allocations. Equal serialized IDs cannot adopt another owner.
Exact terminal recovery returns metadata; first effects cross the original actor/session/room/
epoch boundary after fallible preparation. No command, wire format or persistence format changes.

A private affine loan conserves the admitted engine charge through native preparation.
`settle_engine` fences first effects immediately, while `is_settled` and terminal status remain
false until the loan drains. Exact ACK and settlement remain independent. All 389 focused voice tests and unchanged layout guards pass; complete gates remain pending; production registration/IPC, derivation and SDP integration remain separate work.

## Protected browser confirmation seam (21 October, not production IPC)

`registerProtectedConfirmation(owner, chain, native, input)` accepts the exact native action,
chain binding, immutable row, role/kind, decimal sequence, AAD/body and engine-byte allowance.
An identical projection recovers its handle; changed inputs or a spent row refuse before native
admission. The adapter must resolve the original native action and authorize first effects again.
Handles expose terminal metadata, never plaintext or fresh RTC authority.

`VoiceProtectedConfirmationNative` supplies exact admit/commit/settle. Tagged and tagless terminal
admission replies are history only; they cannot settle an earlier browser's engine. Completed
output remains owned through uncertain result replies. A future bounded driver must retry rows
after derivation readiness and retry older uncertain handles as well as new follow-ups. Broker
version6 refuses older retained pools. No production command or native IPC consumer is added.

## Protected confirmation response (21 October, awaiting validation)

`Root::respond_voice_confirmation(grant, handshake, trigger)` takes an actual retained
`Arc<CryptoAction>`, not caller-supplied terminal fields. It repeats the same current native
call/room/member/epoch boundary as start. The native-only LocalJoin factory chooses Proof or
Finish from the exact accepted input and existing native response state. Cached output identities
are recovered before current-trigger checks, allocations or RNG; they retain their original
packet/action/chain gates. Unknown, rejected, foreign and unproduced superseded triggers refuse.
Protected incoming Proof/Finish have distinct pair/chain inbox authority for bounded classification;
no changed wire/storage format or exposed browser command is introduced. This increment is not
yet through complete combined gates; all 365 focused voice tests pass. It does not enable V2
dispatch or RTC.

## Native protected local start (21 October, pending validation)

`Root::start_voice_confirmation(&Arc<CallGrant>, handshake, predecessor)` recognizes the exact
native affine call owner, current directory room, member/epoch view and original participant.
It prepares protected capacity only for an already proven pristine pair. `predecessor = None`
always identifies the first start; `Some(packet_id)` always identifies that exact predecessor's
successor. Repeated requests recover the original registered action, including after terminal
input compaction; no public payload or identifier manufactures fresh engine/send authority.

`LocalJoin::start_protected_hello` is a native-only consumer. Its final local origin has no
IngressTicket or incoming quota. Packet, action and fixed history publication occurs together;
local refusal before admission leaves the candidate/sequence/nonce unchanged. Original packet,
action and chain revocation occupy three bounded CryptoAuthority positions. Layout guards pass
within the original row budget. No browser command or wire/storage format changed.

This increment passes all 352 focused voice tests and read-only adversarial review; complete
combined gates remain pending. It exposes no native IPC, browser protected seal or live V2
dispatch. The earlier inactive checkpoints remain below.

## Native streamed-upload publication (20 October)

`begin_file_upload` captures the native UI-session generation before actor awaits. Each registered
token retains that generation and the exact original server actor/registry instance. Chunk, tail
and publication admission cannot adopt a replacement unlocked session or server with the same ID.
No command arguments or saved formats changed.

Final admission acquires the owned UI-session commit guard before removing the token and repeats
the original generation/actor checks after waiting for the uploads map. Refusal discards sealed
chunks through the original actor. An opaque admitted upload moves directly into a detached
publication worker, without another await. Losing the invoke waiter does not cancel that worker
or release its guard; lock waits for actual actor publication or its failure cleanup.

The actor-event drain uses a separate short fence for Studio/Settlement emission. It never waits
for the long publication guard. It captures the UI generation before awaiting native state and
holds exact registry/event guards through synchronous emission. Lock revokes detached owners
before awaiting that fence, crosses and releases it, then waits for publication. Thus a full
actor event sink cannot deadlock an admitted upload against its own event consumer. An emission
already admitted can finish after the request, but must finish before lock completion.
An incoming close snapshot enters native pending custody and the session becomes nonresumable
before either fence wait. Cancelling the native lock future there leaves the exact bytes for a
later snapshot-less close; malformed state still refuses destruction until loss is acknowledged.

The worker releases commit before ordinary exact-instance persistence. `leave_server` acquires the
per-server persistence lock before commit, so holding commit through that persistence would invert
the lock order. Persistence remains owned by the worker after caller loss. Publication admission
does not claim crash-atomic storage or guaranteed receipt by another peer. Retiring stale/replaced
uploads cleans their actual staged chunks on quota refusal as well as successful registration.

## Chat writer and failed-page admission (20 October, continuation)

Legacy replication now returns `ReplError::ActorMismatch` when a parsed change's 32-byte writer
actor differs from its verified signed author. The refusal precedes graph/log mutation. Other
historical actor lengths remain compatible; saved previously poisoned graphs are not migrated.
The signed wire and persistence bytes are unchanged. Catch-up publishes a new page cursor or
completion only after successful bundle import; an accepted prefix retains recovery work and
invalidates earlier completeness answers even when a later frame is rejected. See
[CHAT-HISTORY-CONVERGENCE](communication-recovery/CHAT-HISTORY-CONVERGENCE.md) for evidence and limits.

## File route recovery observations (20 October)

`CompletedBlobFetch::effect_scope` retains an opaque original bridge observation through AEAD.
Only the original `ChannelSync::blob_effect_status` can classify it as Current, RouteChanged or
Retired; callers cannot construct it or supply a replacement authority. Classification samples
the injected clock before final original-origin checks and validates the Root instance, committed
MLS view and helper identity. Full `RequestAuthority` remains false for both noncurrent states.
`BlobPageOutcome::RouteChanged` carries no payload and is a local observation, not a wire status.
`BridgeError::Unavailable` identifies proven pre-handoff route loss; no durable debit is refunded.
The actor may retry a current parent operation, without accepting the old page or bad-key verdict.

Inactive voice Root scheduling limits source/helper batches to its free route-registry positions
before spending ledger attempts. Actual retained gates count even after revocation. This avoids
registry-capacity attempt loss; it does not refund other preparation or ambiguous network failures.
An exact authenticated target ACK from a still-current direct flight confirms its immutable packet
even after a helper hedge. Old negative/helper responses cannot undo that confirmation; broadcast
ACKs still establish only one recipient's admission. This does not enable live V2.

## Upload batch and asynchronous UI ownership (19 October)

`canStartUpload` admits one review/upload batch of at most32 files. Pick/drop/paste paths check
before converting a FileList; the admitted batch sets `uploading` before its first await and owns
it until its actual finally, including across lock/close. The generic `VideoReviewQueue` has a
separate16-request total cap (open plus waiting); overflow immediately resolves `skip` without
retaining a request. App's earlier admission provides the visible busy/size refusal.

Chat, announcement, wiki and Files upload continuations retain the original UI-session generation
and require unlocked, ready and no close in flight before uploading, attaching or reporting a
completion. Wiki attachment additionally requires the original `wikiPane()` identity. The review
scope includes session, close and readiness; native close also retires reviews synchronously before
the first Save await, so abandoning a close cannot revive an earlier batch.

`leaveServer` captures the UI-session generation before its Save gate and stores an exact operation
object once native leave starts. A completion may clear only its own operation and may change
trust/server/Studio state only in its original session. Moving between views alone does not cancel
an authorized background-server leave. Announcement results similarly fence both their session and
original view before clearing matching text or presenting an error. No wire or persistence change.

## Browser protected derivation contract (19 October, inactive)

`VoiceCryptoBroker.createJoinKeyHandle` creates an opaque, non-extractable-key handle on that
exact surviving broker. `bindJoinKey` captures the accepted native local join/key/public point
once; browser bookkeeping itself grants no native authority. `prepareChain` freezes the complete
native binding and derivation setup, original browser deadline and combined row/byte/execution
reservation. Exact live repulls return the same plan; closed pair stamps cannot reprepare.
`registerProtectedDerivation` consumes only row0 and returns one continuing handle. Native engine
admission receives exactly `3 * transcript.length + 4096 + 256`, independently of browser pricing.

An accepted receipt exposes locally computed keys only while that exact plan/owner remains live.
Historical native acceptance without those keys remains history-only. Ordinary crypto/confirmation
entry points refuse protected pairs until their typed consumers exist. The browser transcript
bound is987 bytes: both HKDF direction labels plus the transcript must fit the1024-byte info limit
of the tested Node/OpenSSL WebCrypto implementation. The current native canonical pair transcript
fits; this changes no signed wire format. Larger projections refuse before engine admission.

Broker v5 refuses older HMR pools rather than creating overlapping engine budgets. The native
adapter is still a contract exercised by simulated fault responses, not implemented action IPC.
Any future serialized chain ID must resolve to the original native registered object/lease.

## Voice action history checkpoint (19 October, Rust only)

`LocalJoin::prepare_crypto_chain` returns an opaque inactive native plan for one proven pair.
It reserves twelve local fixed rows/slots, a confirmation-only 96 KiB variable envelope and
work lanes. It also protects packet positions from the actual ledger's existing 32-row tables:
low-side 3 input/6 output, high-side 6 input/3 output. The actual native pair role selects this
profile. Ordinary rows share these pools and cannot consume reserved positions. Close releases
only unused claims; a retained actual loan keeps its position until retirement. These are
capacity claims. The private high-side Hello consumer now uses its original packet/event claims;
other protected roles still have no consumer.
Repeated live preparation returns the same owner; after close that pair cannot
prepare again. `chain_derivation_action` consumes row0; high-side Hello consumes one of rows1/4/7,
at most once per candidate even if its plaintext is malformed. The fixed receipt owns no payload
or Workflow and shares its row with the actual decrypt action, including its effect allocation.
The Root's public and encrypted queues share issuer/MessageId/hash classification and 256 total
entries. Exact Hello admission retries precede token/nonce-floor gates and return original custody,
not a second action. Final Group -> Policy -> try-History refusal returns existing `Capacity`
without origin debit; retry samples native time afresh. Unsupported encrypted roles still refuse.
Selecting protection requires a pristine pair; a valid selection survives reservation refusal
and ordinary confirmation APIs cannot process it. Both first-result directions require the
captured chain epoch; exact stored terminal receipts are recovered before that pending check.
Preparation grants no network/engine/browser/RTC readiness, candidate/origin debit or packet.
`PreparedChain::close` revokes pending action eligibility, releases unused capacity and retires
proven unstarted actions. Uncertain admitted work and actual input readers remain charged.
Closed handles/row issues retain their shared 2 KiB fixed metadata charge through last drop,
independently of the group progress owner. Exact history remains recoverable; a first derive
result independently checks the captured epoch even without another prepare or pull.

`CryptoAction::recover_result(bytes,tag)` rehashes the exact bounded engine output and returns
only a previously recorded receipt. `terminal_status()` instead returns one action-fence snapshot
of actual settlement and optional receipt, without requiring browser output that End may have
destroyed. Neither operation can perform a first transition or grant signing/delivery/RTC access.
Native callers must independently authorize the exact previously registered action. The native
cfg(test) model retains at most32 combined pending/terminal rows across owner replacement; exact
receipt ACK excludes dynamic retirement, latches before settlement and cannot recreate a removed
terminal action. Production registration, IPC authorization and serialized reply-copy custody are
still absent. See `communication-recovery/VOICE-NATIVE-RESULTS-NEXT.md` before exposing this seam.

`CryptoAction::input()` returns an owned `CryptoInputLease`; borrowed inputs cannot outlive
their paid buffers. Exact `acknowledge_result` plus actual engine settlement releases the
action's input reference, in either order. Existing input leases retain the original bytes and
credit until their last drop. Immutable operation/output bounds, serials, terminal history and
engine fences remain in the original32-record table. Historical metadata recovery still works;
the compatibility sending API refuses after compaction rather than reconstructing send bytes.
This releases only input custody, not IPC copies, RTC strings or an unsettled engine permit.

The pending engine lender is permanently removed by settlement. Proven unstarted retirement
also removes unused input; an admitted uncertain engine cannot use that path. Settled work with
no terminal result may compact its input because first-result publication is permanently fenced.
Accepted/rejected terminal input still requires ACK. Exchange actions prepare fixed history
without live phase custody and consume one affine per-direction issue permit at publication;
only unpublished abandonment returns it. These are disabled Rust ownership boundaries, not
whole-chain/native IPC/browser readiness.

Confirmation token admission now binds its native Hello floor or actual attempt and original
pair deadline in `PreparedInbound` before replay/token publication. `InboundAdmission::check_at`
requires that binding for all three confirmation kinds, including inside the final origin check.
The generic `PacketLedger::admit_inbound` consequently refuses confirmation packets; native
confirmation callers use LocalJoin's bound preparation. Preparation grants no action/engine,
consumes no replay/candidate/origin allowance, and does not reserve a complete continuation chain.

## Private download commands (19 October, implementation in progress)

`save_group_file(server,cid,name,resume?,expectedIntent?,operation?)` first acquires encrypted
private progress and verifies the whole file, then exports natively to a freshly resolved
Downloads destination. Resume selects a saved Download ID and exact intent CAS; it accepts no
manifest, key, plaintext offset, absolute path or caller allowance. `operation` is only an inert
bounded progress-correlation string echoed in `download-progress.cancellation`, never authority.
`get_private_downloads` returns at most32 closed metadata rows: ID/CID, decimal-string intent and
grant, phase label and whole-chunk counts. `set_private_download_paused`, `retry_private_download`
and `cancel_private_download` mutate only that saved local owner under the original native session/
entry fence. Retry uses the existing exact latest-receipt CAS contract. Metadata updates are
owner-specific and coalesced around actual actor progress, so a same-CID Keep cannot mask them.
Completed ciphertext is private; only native `DownloadReady`/export leases can read it. Successful
external publication remains committed if encrypted cleanup fails, with a visible warning. Since
cache housekeeping, a published save's chunks are promoted into the shared cache at
`finish_download_export` (see the cache housekeeping section); nothing propagates earlier.

## Journaled external Download export (21 October; Save as and review fixes 22 October; focused checks, full suites pending)

Supersedes the "fresh destination only" export above for saves that can be journaled. Design,
crash table and review dispositions:
[EXTERNAL-DOWNLOAD-RESUME](communication-recovery/EXTERNAL-DOWNLOAD-RESUME.md).

Renderer commands (no new command names):

- `save_group_file(..., freshCopy?, saveAs?)`: `freshCopy` requires `resume` and `expectedIntent`.
  It removes the partly saved file native can prove it created, forgets that journal under the
  intent CAS, then saves a separate file. `saveAs` is a flag only: native opens the OS dialog
  itself (at most one at a time, starting in Downloads or at the OS default when none resolves),
  validates the result and remembers the choice in the sealed record; the command's parameter
  list is pinned by a test so no path, folder or destination parameter can be added. A Save as on
  a file whose saved record already has a journal is refused before anything is resumed. A start
  that names no record (no `resume`: the chat's one-click Download from a stale list) is refused
  with "This file is being saved right now. Its progress is in Transfers." while that file's
  journaled save is running (`ExportView::Writing { active: true }`), instead of resuming the
  record and interrupting the save (fix-the-lows round); an interrupted save still resumes.
  Closing the dialog returns exactly "Save as was cancelled." with nothing started. A plain
  Resume first runs a destination preflight (before any allowance is spent on re-verification);
  it may return a verified saved result directly when the file was already published before a
  crash. The result adds `inDownloads: true` only when the saved file sits directly in the
  resolved Downloads folder (fresh, resumed and recovered saves alike); absence asserts nothing.
  The renderer names Downloads only for an expected first one-click save that carries the flag,
  so a stale renderer list or a journal at a place chosen earlier can never be announced as
  "Downloads". Every other command's save result never carries it.
- `cancel_private_download(server, download, keepPartial?) -> Option<String>`: with a journal,
  removal is two-step (durable Deleting, native removal of only the proven partial, then release).
  `keepPartial` releases the record and leaves the file. The returned notice says when a file of
  the save stays on disk. Busy while another removal or Save new copy of the same Download is
  running. A failed proven removal leaves the row in `removing`. Its error and Keep's "already
  gone" notice have a saved-row form (a Clear of a published save removes only a temporary copy of
  the saved file) and name only "Keep": the renderer labels Keep "Keep the file" when the row's
  `savedChunks` equals `totalChunks`, else "Keep partly saved file" (fix-the-lows round).
- `get_private_downloads` rows add `savedChunks` (journal checkpoint), `chosenPlace` (boolean) and
  the statuses `saving`, `save-interrupted`, `save-paused`, `destination-unavailable`,
  `destination-changed` and `saved`. Rows never carry a path, file name or file identity.
  Transfers UX (PR #51): rows also carry `receivedBytes`, `savedBytes` and `totalBytes` (plaintext
  byte counts from the saved manifest and the journal's written bytes; all `null` together when
  native cannot read the manifest) and `savedTo` on a saved row: `"downloads"` when the published
  journal's recorded folder equals the resolved Downloads folder exactly, `"other"` when the
  journal was read and its folder differs, `null` when that cannot be told (no resolvable
  Downloads folder, an unreadable journal) and on every other row. The journal reads run outside
  the session commit guard, followed by a generation check. The renderer accepts rows without
  these fields as unknown and names no folder for `null`.
- `reveal_saved_download(server, download, expectedIntent) -> ()` (Transfers UX, `os-facing`,
  main window only): the same fenced, bounded, read-only identity check as `check_saved_download`
  (check slot, 3 s sanctioned-clock wait, same revision and Saved journal before and after, UI
  session and server entry unchanged), then the system file manager shows the saved file selected
  (Windows `explorer /select,"<path>"` passed raw so a comma cannot split it, macOS `open -R`,
  other Unix the folder through `xdg-open` with a trailing `/`; native `reveal_command` builds
  each form, refuses a Windows path with `"`, and on that other Unix a path with no parent
  folder). It never
  opens or runs the file and never returns its path. Refusals are fixed sentences: missing ("The
  saved file is no longer there."), replaced ("Another file is at the saved name now, so Mewtual
  did not show it."), could not check, could not open the folder, or the stale-download text.
  Storage: `saved_file_path(&ExportJournal) -> Result<PathBuf, SavedPresence>` and
  `ExportJournal::is_in_folder(&Path)`, both native-only.
- Renderer (fix-the-lows round): `privateDownloadChatLabel(row)` labels the plain save item (file
  and embed menus, image viewer, file pane) "Save to chosen place" while the file's listed row
  remembers a Save as choice that item would use, else "Download". Clear of a Saved row runs
  `check_saved_download` again before it skips the confirmation (the button is `aria-busy` while
  it runs), and asks unless the answer is `present`.
- Renderer (compact rows, 27 October): `compactControls(view)` in `transfer-rows.ts` arranges a
  row's actions into `{ primary, remove, menu }` (the primary icon, the red x, the "more" menu
  with separators); every action of the view appears exactly once. `SavedRowView` adds
  `showWhy` (the sentence is visible on NEEDS YOU rows only) and `statusTitle` (the status
  symbol's tooltip). The x of a Removing row no longer confirms (it retries a removal already
  confirmed). No native command changed.
- Saved-files list (PR #56, [design](design-saved-files-list.md)). Record: `servers/<id>.saved`,
  sealed under the vault `db_key`, version 1 or 2 plaintext (domain `mewtual/saved-files`, version
  byte, owner = group id followed by this device's member id; version 1 holds up to 256 entries and
  1 MiB and is written whenever the list fits, version 2 the same layout up to 4096 entries and
  16 MiB; each entry an ID, the plaintext CID, size, saved time, platform, folder, file name and,
  for a journaled save, folder and file identities). "Remember saved files": `servers/<id>.saved-limit`,
  sealed likewise (domain `mewtual/saved-files-limit`, version 1, the same owner, a u32 within 16 to
  4096); the list keeps at most that many entries and `limit * 4 KiB` bytes, and is read with at most
  `max(1 MiB, limit * 4 KiB)` plus the seal. `ServerStore::{save_saved_files, load_saved_files,
  reset_saved_files, save_saved_files_limit, load_saved_files_limit}`; `load_saved_files` answers
  `SavedFilesLoad::{Missing, Found, Newer, Damaged, Unavailable}` and only the first two may be
  written over; `load_saved_files_limit` answers `SavedLimitLoad::{Missing (default 256), Found,
  Unreadable}`; `remove_server` deletes both. Storage: `kept::{SavedFiles, SavedFile, SavedFileId,
  SavedLocation, SavedLimit, NoCandidate, saved_file_presence, saved_file_location, ReplaceRequest,
  ReplaceOutcome, ReplaceRefusal, replace_older_copy, drop_first_name, FirstNameDrop}` and
  `ExportPlan::{cid, total}`; `SavedFiles::record` takes the setting, `trim` and `trimmed_by` lower it.
  Commands (main window only, none takes a path): `get_saved_files(server) -> { state: "ok" |
  "newer" | "damaged" | "unavailable", files: [{ id, cid, name, savedAt, size, savedTo, checkable
  }] }` (account-read, newest first); `check_saved_files(server) -> [{ id, name, check }]`
  (account-read; one blocking worker with a check slot, at most 5 s, entries not reached left out,
  answers only for entries unchanged afterwards); `reveal_saved_file(server, entry)` (os-facing;
  `reveal_saved_download`'s check, fences and refusals over an entry); `forget_saved_file(server,
  entry)` (account-write; never touches the file); `reset_saved_files(server)` (account-write;
  only while the record reads as damaged); `get_saved_files_limit(server) -> { state: "ok" |
  "unreadable", limit, listed, min, max, default }` (account-read; numbers only) and
  `set_saved_files_limit(server, limit, apply, expectedForgets) -> { limit, forgets, applied }`
  (account-write; clamped natively; `apply: false` changes nothing and says how many of the oldest
  entries the choice forgets; `apply: true` needs `expectedForgets` and holds only while the choice
  still forgets exactly that many; lowering trims the list before storing the setting; while the
  list cannot be read only a choice that keeps every entry is accepted). `save_group_file` gains `replaceOlder` (a flag) and its
  result may carry these notes in `warning`: not listed, replaced, or why the older copy was not
  replaced. Private download rows gain `savedEntry` (saved rows only: the list entry with the
  published journal's identity, which the renderer draws as that row). Clear of a Saved row
  (`cancel_private_download`) also forgets that entry once the record is released. Renderer:
  `saved-files.ts` (validation, `savedListRows`, `savedListRowView` with `statusTitle` and `gone`,
  `liveTransferShown`, the mark and the replace preference, `localStorage` key
  `catcoms.saves.replaceOlder`); `transfer-rows.ts` `compactListControls(view)` arranges a list
  row like `compactControls` (Show in folder or, once gone, Save again as the primary; Save another
  copy in the menu; Clear as the x) with `SavedListRowAction`, and `CompactControl(s)` take the
  row's action type as a parameter.

Rust interfaces:

- `catcoms_storage::kept::ExportFile` performs every external effect (create, create_chosen,
  probe, reopen, accept, checkpoint, prepare_publication, link, finish) on an owned value native
  moves into `spawn_blocking`; it holds no store borrow and holds an exclusive OS lock on its file.
  `ExportPlan` binds chunk sizes and the plaintext CID from `DownloadReady::export_plan()` (one
  empty chunk is the empty file). `SavedCandidate::verify`, `remove_partial` (typed
  `PartialRemoval` with notices), `partial_presence`, `flush_destination` and
  `ChosenDestination::{validate, create_unjournaled}` are the only other external entry points.
  Every creation with a captured folder identity re-reads it after creating its partial and
  refuses a swapped folder; creation also requires the partial's name to hold the new partial (a
  read-only check made with the identity recheck through one held folder handle on both
  platforms). Another folder or object there, or a path leading to no folder, is the
  changed-folder refusal; a check that could not be made is `ExportError::Local` ("the new file in
  that folder could not be checked (<system reason>)"), never `Unsupported` (fix-the-lows round,
  re-review LOW-C).
  The held folder is kept through creation, and on Windows a refused creation removes its empty
  partial relative to it (`HeldFolder::remove_session`, re-review LOW-a).
- The non-resumable fallback writer (native `stream_download_staged`, used when a fresh save
  cannot be journaled) also runs its staging, writes, sync, cleanup and publication link on the
  blocking pool, and `SaveSource::liveness` is rechecked when each queued staging or write worker
  starts. The media check of the published file runs on the pool before the session commit guard.
  On the async side an open session (`ExportFile`, or the fallback writer's file) lives in
  `OnPool`, so an early return or error closes it on the pool too. No destination file I/O runs
  on an async worker in either writer.
- `ChosenDestination::preflight` (read-only) and `DownloadPreflight::planned()` let an explicit
  Resume check a remembered choice before re-verification; `confirm_staging_links` is the shared
  link probe for non-journaled reservations (chosen place and one-click Downloads).
- PR51 review (22 October): the external entry points that create, probe or remove take
  `rng: &mut dyn catcoms_rt::CryptoRngCore` (`ExportFile::create`/`create_chosen`/`finish`/
  `discard`, `ChosenDestination::create_unjournaled`, `confirm_staging_links`, `remove_partial`),
  because Unix removal renames a name aside to a random name first; native passes `OsCryptoRng`.
  `remove_partial(journal, published, rng)` deletes a Published record's staging name only once
  its final name is proven ours; otherwise nothing is deleted and the outcome says what was seen
  (`PartialRemoval::KeptOnlyCopy`, `SavedNameReplaced`, `SavedFileMissing`, `Unchecked` for a
  name that cannot be checked right now). It adds `SharedFolder` (Unix: nothing deleted where
  other accounts can or may modify the folder, network and FUSE filesystems included, and only
  for a name verified ours); `PartialRemoval::cleared_staging()` describes whether no staging name
  of ours can remain, and `ExportFile::finish` now returns the `PartialRemoval`; native's
  `after_publication` keeps the Published record only for `Unchecked`/`FolderUnreachable` (or a
  failed worker) and otherwise releases it with `notice(true)`. For writers without a journal (native's fallback writer, the GIF export,
  `write_download`): `session_id(&File) -> SessionId` (in-session volume and file index, or device
  and inode; never persisted, Debug redacted), `remove_if_session(folder, leaf, id, rng) ->
  SessionRemoval` (`Removed`, `Missing`, `NotOurs`, `SharedFolder`; an error means it could not
  check or delete), `session_at(path, id) -> SessionAt` (read-only; native says "delete it
  yourself" only for `Ours`), `publish_unjournaled(&File, staging, final) -> io::Result<()>`,
  which names exactly the object behind the held handle (Linux/Android: `/proc/self/fd` link;
  Windows: delete-denying pin across the link; macOS: path link plus post-link check),
  `flush_folder(folder)` (best effort, after the guard) and `create_folder(folder)` (Unix 0755).
  Native `SaveSource::publish_verified` receives the staging handle (`&mut OnPool<File>`) and only
  links; the writer settles the staging name afterwards outside the guard, and
  `stream_download_to_disk`/`_to_chosen` return `(path, note)` so a temporary copy that had to stay
  is reported with the saved result. `ExportPorts::flush(journal)` is the folder flush the export
  sequence runs after the link and before Published or RecoverPublished (the Resume preflight's
  recovery flushes too).
- Second user review (R2-, 23 October): the renderer tracks Pause/Remove/Keep (and the
  pre-acquisition part of Resume) per download ID (`privateDownloadBusy` is a map), so a stalled
  Remove never disables other rows. `choose_destination` holds the one-dialog turn only while the
  chooser runs and validates afterwards on a bounded pool (`choose_destination_with` is its test
  seam; `VALIDATION_BUSY` when four checks are still stalled). `report_left_behind` attaches Save
  new copy's old-partial notice to every result after the abandon, success or failure.
  `ChoiceRefusal::NoLinks` (Unix: FAT, vfat, exFAT refused at validation). `DownloadReady::
  export_custody()` (catcoms-app, read-only) feeds `OnPool::with_custody`, so a session closed on
  the blocking pool keeps the export permit until the close finishes (`ExportPorts::custody`,
  `SaveSource::custody`).
- User decisions (23 October): new renderer command `check_saved_download(server, download,
  expectedIntent) -> "present" | "missing" | "replaced" | "unknown"` (`account-read`, main window
  only; read-only, bounded by two check slots and a 3 s sanctioned-clock wait that covers waiting
  for a slot, no session commit guard while waiting; an error when the row's revision or Saved
  journal changed, or the UI session or server entry changed (the stale-download text, or the
  session fence's own text), which the renderer treats as "unknown"; never a path; the renderer
  asks for one row at a time). Renderer:
  `checkedSavedCheck`, and `privateDownloadDetail`/`privateDownloadActions` take the row's check
  (Save again for `missing`/`replaced`, which is the existing `fresh` action). Storage:
  `saved_presence(&ExportJournal) -> SavedPresence` (`Ours`, `Missing`, `Replaced`, `Unknown`).
  Unix removal treats a group-writable folder as private only without an extended POSIX ACL and
  for a user-private group proven from `/etc/passwd`, `/etc/group`, `/etc/nsswitch.conf`, the
  systemd userdb locations and the process's user namespace (internal `group_is_private`,
  `load_account_files`).
  Contracts and the support matrix:
  [EXTERNAL-DOWNLOAD-RESUME](communication-recovery/EXTERNAL-DOWNLOAD-RESUME.md#pr51-review-user-at-86664d94-design-note).
- Remove, Keep partly saved file and Save new copy share one process-wide cleanup claim per
  (server, Download ID); plain Resume takes it only around its intent change, never across its
  destination preflight. Keep's presence check is best effort (bounded wait, Unknown without a
  free slot) and never makes the release wait on the destination. `DownloadPreflight::planned()`
  reports a remembered choice only for a Completed record.
- `DownloadStore` adds `download_export_state`, `begin/resume/checkpoint/publish_download_export`
  (export-lease fenced), `download_observation` plus `recover/halt_download_export` (fenced by an
  `ExportFence`: the preflight observation or the export lease, plus an exact journal CAS),
  `retire_download_export` and `abandon_download_export` (intent CAS), `plan_download_destination`
  (current run) and `download_planned_destination`, and `finish_download_cleanup`.
  `cancel_download` returns `Option<ExportState>`: `Some` means Deleting is durable and external
  cleanup is pending. `finish_download_export` refuses a Writing journal and is a no-op once the
  record is released.
- `ServerActor::download_export_transition` (now also `Halt` and `RecoverPublished`),
  `download_preflight`/`download_export_edge` (fenced by the `DownloadPreflight` observation),
  `retire_download_export` and `acquire_download_to` (remembers a Save as choice before network
  work) carry the original native invocation `RequestCancellation`; the actor refuses them once it
  is cancelled. `DownloadReady::planned()` names where a fresh export goes.
- Persistence: sealed domain `mewtual/download-transfer/v2` (V1 body plus a closed export journal
  and an optional planned destination; amended before release, no v3). Only the edges that start
  an export or remember a choice upgrade V1; V2-to-V1 is refused.

## Native member catalog interface (19 October)

`ServerGroup::observe_member_catalog` performs trusted native O(roster) observation once per
committed epoch; existing `member_count` reuses it. It must not be called to repair a missing view
on an untrusted page/request path. `current_member_catalog` returns only an already current view,
without scanning. `MemberCatalogView::validate` checks exact group-object identity and epoch;
`start` creates an opaque cursor. `page` proposes a new cursor plus at most four sorted distinct
`MemberCatalogEntry` values after at most64 raw leaf positions. Its fixed exclusions are actual
requester C and helper B. Count occupied leaves before exclusions, and treat empty/`!complete`
as Yield. `MemberCatalogEntry::validate` rechecks its original leaf/key with the same bounded
indexed accessor. Stale instance/epoch, unsupported copied shapes and inconsistent observations
are typed errors. No wire or persistence format changes.

Before `member_at` copies, the exact native observation must attest32-byte signature AND HPKE
keys, and the borrowed credential must fit4KiB. The first native observation/load is not bounded
by that page limit. These APIs grant no active-membership or file/route authority. Root
preparation additionally preserves the original native/read/epoch scope and finite budget.
The sync requester retains one exact proposal, scoped to one search identity and ticket, and at
most16 helper/variant positions. `begin_file_bridge_catalog` requires captured native read/Root
authority; trusted Rust reads without that origin remain direct-only. `next_file_bridge_choice`
yields bounded helper/source catalog turns. `prepare_file_bridge_page` reserves route custody
before durable work debit; `commit_file_bridge_page` consumes coverage afterward. Opaque choices
cannot cross reads, become current after moving on, or revive across a helper PeerId cycle.
`refresh_file_bridge_choice` preserves the retried source batch while minting a new route ticket.
Returned response authority remains mandatory after AEAD on both accepted and rejected outcomes.

## Connected file-source dispatch checkpoint (19 October)

Kind30 now dispatches a bounded source read with `NativeFileService`: the native host supplies
the original account/exact-entry cancellation and the actor supplies its current file generation.
No attachment, inactive authenticated P2P policy, unbound sender or missing actual connection
lease refuses service. The Root verifies immediate B and original C against their current MLS
signature keys; only B needs the unique bound descriptor/Noise route. Forwarded C gains no route
standing. Existing kinds5/27 and their direct-request authentication remain unchanged.

The Root owns the pending proof/responder through cancellation of outer polls. Source completions
have a fourth rotating turn alongside catch-up, events and recovery submissions. A prepared task
exports the same opaque40MiB source reservation before native execution; task, deferred metadata,
completion and actual lower response each retain it until their own retirement. A worker panic
or timeout does not refund a still-owned response, and Root retirement does not refund a worker.
Present replies retain the exact two-second read deadline and current storage fence at actual
driver admission, independently of the reply-wait lifetime. Timeout/capacity responses are bounded
signed Unavailable observations under the original eight-second scope; Absent describes a past
read, not proof that the server has no copy. Helper29 also dispatches under the native/policy
gates. It reserves one1MiB chain/full original C, at most4/group and8/process, plus a complete
five-record route plan against128 slots/Root before nonce/work commit. Up to four named current
sources are tried serially, with monotonic positions and exact selected-source key/signature
checks. Final Found retains both parent C and selected A's two-second scope. Skipped, unsupported,
invalid or temporary failures produce Unavailable unless a later source succeeds; only all
actually checked signed Absent replies produce the helper's Absent observation. Original source
Bytes clones and outgoing response inputs retain custody even when final admission refuses.
The native requester now uses this bridge after direct-provider exhaustion for explicit reads,
Keep and private Download acquisition. Four actual TCP/native scenarios cover those paths and
interrupted helper replacement; the communication ledger records their exact restart boundary.

## Congested transport delivery and automatic repair submissions (PR 48 revision)

`EncryptedDoc::knows_changes` performs read-only exact change lookup, including ancestors; it
neither imports changes nor treats unknown hashes as valid operations. Sync uses it only after
existing authenticated Since decoding (at most 512 hashes), for a best-effort reciprocal recovery
hint on an already-held document. The 256-entry hint table binds document/full DeviceId, preserving
its 30-second budget across transport identity changes. Original pending waits retain a dirty
completeness bit through compatibility fallback; older replies cannot retire newer admitted work.
No wire encoding, signed transcript, import validation or dial permission changes. A fully
accepted signed incremental answer that imports new original operations
re-arms only its exact document/authenticated responder. No re-arm follows empty/duplicate/
cursor-only replies, local edits, another provider or partial-error imports; the verified prefix
still remains in history and retains its recovery obligation.

Automatic delivery receipts use the same bounded detached submission owner as repair forwards.
No local notification ACK precedes owned inbound/response polling. A persistent class turn changes
only after successful admission, with four new notification admissions per owner turn; a Busy
pass preserves intents and priority. Queue admission proves neither wire submission nor delivery.
`RecoveryProgress.pending_kind`, `pending_wait_age_ms` and `pending_wait_limit_ms` are read-only
first-poll observations of the retained catch-up wait, independent of its preparation and receipt.

The production driver dispatches application events without awaiting the application sink inside
its swarm handler. A 64-payload queue and at most 640 last-announced/latest-actual lifecycle rows
per driver reconcile connection generations. Payload, lifecycle and coalesced RecoveryNeeded
wakes rotate fairly. Dropped/expired-carrier gossip requests ordinary reconciliation; this wake
grants no membership, source, or missing-epoch authority. Never-announced transient connections
may coalesce away. Announced disconnect/empty paths precede replacement connect/current paths;
inbound requests remain bound to their original driver connection lease.

Declared payload/response custody is capped at 64 MiB/driver and 128 MiB/process, with 1024 bytes
metadata allowance per record, 320/1024 records, and 16/64 inbound requests. Each peer retains
the released two ordinary owners plus one reserved owner shared by maintenance kinds 2/4/12/26.
Ordinary requests include notifications and data recovery. A tag selects capacity only and cannot
bypass the normal application authentication. Both classes retain their exact owner through
actual payload/responder/lower retirement; neither is one allowance per message kind. This
protects membership/finalization from two ordinary peer owners, not general request fairness.
The per-peer count increases from two to three: six distinct Noise identities can occupy a
driver's sixteen aggregate slots, compared with eight before. Aggregate request, byte and
record limits remain unchanged; no delivery guarantee follows from local notification submission.
Actual Bytes clones, responders, completed response futures and lower response sends retain their
credits until last ownership ends. A legal 16 MiB request and its response copies fit. Overload
drops/refuses a request honestly; it never invents an empty or signed successful response. These
caps exclude existing libp2p framing/socket allocations and independent application allocations.
Command batches are limited to 32 per driver turn so queued commands cannot starve swarm events.

Server's cached-dial, mesh-repair and reciprocal wrappers now admit bounded immutable jobs;
they return local job counts and do not await driver ACKs. The sync selector rotates their
completions with inbound events and catch-up. Jobs capture exact Root epoch/policy revision,
current descriptor references, expiry and (for notifications) connected proof/driver lease.
Synchronous authority observation and driver admission reject stale work; a stale completion
does not change peer health. Pre-commit refunds bind to an opaque planning-window owner, even
for same-instant zero-length windows. Committed/uncertain lower submissions stay charged.

There are 32 submission owners/server and 64/process. This bounds queued dial submission/ACK
work, not sockets, which keep their existing driver limits. Notification owners additionally
remain charged through actual lower response/failure. notify_connected_cancellable returns a
local driver ACK only; the driver discards response payloads instead of retaining application
answers. Unsupported transports refuse this seam. Busy outbox entries wait for actual shared
retirement; stale entries are discarded without blocking unrelated helpers. Standalone immediate
sync methods remain available. Local reconnect and explicit manual redial retain their existing
immediate ACK paths; they are not part of this detachment claim.

Blob provider selection admits four peers per search batch, independent of the existing four
server/eight process/one peer attempt permits. Each chunk/round retains a tried set capped at
320 peers, rotating beyond absent or busy preferred peers. Busy candidates stay queued while
unused batches are searched. Actual transport connectivity is checked independently of ranking;
whole/page preparation still requires a known or current-member candidate, and authenticated
responses still bind requester, provider when known, group, epoch, request, CID and exact page.
An opening failure rejects the exact FileRef encoding, preserving alternatives with different
wrapped keys to the same ciphertext. Existing deadlines, retry rounds and page bounds remain.

## Detached connected member maintenance (2026-10-18)

`ChannelSync::prepare_member_maintenance(peer, kind)` returns an affine pending Commits, PEX,
Finalize or Offer request, or None when current connected/policy eligibility is absent. `execute` accepts
actual-retirement custody via `RequestCancellation`, uses connected-only transport admission and
injected absolute deadlines (3 seconds Commits/PEX/Offer, 2 seconds Finalize), and caps a retained response
before decoding. `complete_member_maintenance` authenticates on the exact original sync owner.
Typed `Superseded` denotes local epoch/policy/descriptor/connection/incarnation change; `Failed`
denotes transport/deadline/validation failure. Only the latter authorizes ordinary peer backoff.
Negative empty-offer cache removal requires the same current owner checks as positive evidence.
The transport's existing larger frame-allocation ceiling remains separate from these response caps.
Production preparation captures `MeshTransport::connection_lease(peer)`, an opaque aggregate
connection incarnation revoked by the driver before disconnect publication. A late ordered edge
does not close a newly captured live lease. `supports_connection_leases()` distinguishes current
disconnection from unsupported legacy transport seams; only the latter retain event-only fencing.

The product actor queues each stage without awaiting its network response. Sixteen bounded peer
chains, four waiters/chain, two lower flights/server and four/process are retained through actual
lower release. Discovery coalesced onto explicit finalization survives waiter cancellation; later
explicit callers receive a fresh exchange rather than a cached success. Admission retains one
FIFO process acquisition per Actor across cancelled select observations.
The waiting admission holds no additional local flight, signed context or request; preparation follows the actual
grant. Empty, locally saturated or wholly lower-busy queues release unused admission, including
assigned but unobserved grants. Actual Lower ownership remains independent. Original async sync-owner
wrappers and released kind 2/4/12/26 grammars remain available. Commits uses the existing current-
epoch request and exact request-bound response, with unchanged unbound signer evidence; kind26
remains the separate endpoint-bound exchange. Commit responses retain the existing 16 MiB byte
ceiling and now have a 1024-record work ceiling before per-record allocation/application/promotion; serving
larger retained logs takes successive current-epoch polls. Empty/failed probes continue discovery.
Actual epoch changes publish member/role/routing consequences even when roster count is unchanged.
Two/four actual flights permit at most 32/64 MiB retained answers, plus bounded decoder scratch.
Quiet membership selection is independent of PEX failure backoff. At most four currently
connected, endpoint-bound current-member paths rotate in stable order every 30 monotonic
seconds; a repeated command cannot accelerate it or forgive PEX failure. Poll-only work is
autonomous, shares the existing flight/chain limits, and ends after Commits unless an explicit
fresh finalization waiter exists. A pending new poll runs after the full chain's owed Offer;
an upgrade past Commits preserves a full new discovery obligation.

`member_finalization_ready_peers()` reports outbound kind26 completion for the original live
connection lease, member/device, epoch and policy. Legacy transports without leases use existing
event-fenced fallback. This session-only scheduling table has at most320 rows; serving alone does
not mark readiness. Historical `finalized_member_peers()` retains its separate dual-key binding
meaning for conflict protection and sealing authenticated outbound listener observations.
`member_finalization_work()` also considers known members in the transport's actual connected
snapshot, including inbound-only edges, without requiring outbound route evidence or starting a
dial. It chooses at most two unmet targets per pass and preserves its fair cursor. The native
capture worker uses current readiness for early skips and spaces its second try by at least the
one-second serving interval on either peer order. Existing discovery capacity and rate gates apply.

`take_local_reconnect_wake()` consumes one session-only scheduling hint from actual aggregate
loss of a bound current P2P member. Unknown endpoints, duplicate consumed edges and stale edges
while a replacement driver connection is live do not arm it. The product actor owns at most two
additional local-route retry opportunities (+5s, +20s normally), with an original 25s expiry and
60s re-arm cooldown; repeated hints neither extend nor replenish them. It spends each turn before
awaiting and rechecks current member-mesh eligibility. The existing exact sealed-route/roster and
shared endpoint budgets remain authoritative; no quota is reset. A local driver acknowledgement
wait ends after 250ms, without reclaiming any permits already owned by a queued command. No file
read, native session or retained manifest becomes dial authority. Ordinary native cadence remains
the fallback, including when the endpoint's existing two-attempt/minute quota denies these turns.
O(1) `peer_record_revision()` counts
actual stored signed-descriptor changes and feeds `SnapshotNeeded`; ordinary liveness and exact
duplicate descriptors do not increment it. The counter is ephemeral and adds no persistence field.

## Native ephemeral voice ownership foundation (2026-10-18)

Trusted Rust transport seams remain inert: `handle_voice_transport_request` and
`verify_voice_transport_response` enforce closed role-bound kind28 frames/ACKs. The former binds
its typed prepared reply to the original responder; raw response extraction exists only in unit
oracles. Custody-backed Bytes and the actual driver's serialized copy retain the same original
verification credit and exact helper/public admission receipt through final retirement. An
observing five-second request gate and original route/epoch/proof/descriptor/connection gate
remain distinct from reply-wait cancellation. A cached HelperQueued observation must retain its
FIRST actor, issuer/helper, targeted member when applicable, room and effective permit lifetime.
Replacement authority or a longer retry permit cannot adopt those bytes. Previously the inert
test model reported cached status after actor replacement; it now refuses that positive receipt
while preserving packet identity and spent allowance. `prepare_voice_forwards`
and `prepare_voice_sources` return at most four affine requests each, subject to the same four-group/
eight-process actual lower-flight pool; `execute` takes a cancellation receiver and owns the
exact lower flight. `complete_voice_forward` authenticates on the original Root with current
driver connection, actor/member/policy, room and packet authority. HelperQueued is custody only;
EndpointAdmitted can come only from the original envelope's exact final endpoint. These functions
are neither request dispatch nor WebView commands. Legacy kind8 is unchanged. See the V2 decision
for buffer/work limits and the remaining scheduling/endpoint/browser integration requirements.

`complete_voice_source` and `complete_voice_forward` return `VoiceCompletionFailure<T>` on
failure. Capacity and RateLimited preserve the exact affine completion in `into_retry()`;
retrying it does not submit another request or spend another Source attempt. Other failures are
terminal. `into_error()` explicitly abandons retry custody. A retained native completion acquires
its verification credit before rate debits, so a busy prepaid lane does not drain requester
allowance. Fresh untrusted ingress still pays requester/process work before verification, and
every retried completion repeats connection, Root, member, policy and packet authority checks.

`LocalJoin::prepare_sdp_exchange` requires an established native pair, the actor's actual shared
OriginLimits, and at most two fixed current helper identities. It prepays endpoint/helper records
without spending or resetting traffic buckets, then reserves192KiB, one Crypto lane, two
Forward lanes and two slots from the existing combined 32-action queue. Refusal precedes a local
SDP nonce or incoming positive admission. The exchange permits one local and one remote SDP
(8 KiB maximum each), one Source record and two actual lower holders. The first admitted Offer
pins its OfferId and initiator/responder role; crossed Offers refuse before ACK or replay commit.
Idle readiness lasts at most 30 seconds; the first SDP starts an immutable 20-second work window.
Effect-bearing grants enforce those deadlines even if collection is delayed. Capacity loans and
terminal records retain their actual bytes/slots after retirement. `Exchange` encryption/decryption
budgets and its bounded native result owner confer capacity only; general SDP crypto-action
factories, browser-copy custody, historical receipts and RTC dispatch remain unimplemented.

Native Rust lifecycle seams now include `start_voice_watch(room, parent)`, `validate_voice_watch`,
`start_voice_endpoint(Arc<CallGrant>, native_join, public_key)` and `voice_endpoint_changes`.
They are not IPC commands. Watch grants are affine native custody; Root keeps no strong owner.
Parent consent is bound before lending clones. An endpoint recognizes the actual actor/policy and
room child registries, keeps only Weak call-grant identity plus revocation handles, and owns one
LocalJoin/implicit watcher. Exact same-grant/key retries do not recreate its allocator. Last native
grant drop revokes work without a Root turn. Metadata wakes coalesce through a watch channel;
recoverable payload pull and encrypted ingress/confirmation/negotiation IPC remain unimplemented.
`pump_voice_endpoint` and `voice_watch_peers` are trusted Rust public-control seams, also absent
from normal dispatch/IPC. Their bounded queue captures exact original native recipients before
origin allowance commits; cached retries cannot be adopted by replacement watchers. Announcements
are candidates, not presence. Only fresh native challenge/proof validation returns `FreshPeer`.
`Runtime::collect_expired` is independent of session authority and retains group membership/epoch
evidence. `collect_expired_voice` runs at the actor's absolute housekeeping deadline. Neither
collector resets packet replay/sequence state or releases credits held by actual lower work.

Pending native crypto factories now return opaque `CryptoAuthority`: `pair_derivation_authority`,
`confirmation_encryption_authority`, `packet_encryption_authority` and `incoming_crypto_authority`.
They validate actual retained native pair/action/reservation/token state; PairSetup/CryptoFlight
data alone is insufficient. Signing closes only the pending encryption lease, preserving exact
cached submit/source eligibility. Token consume/expiry closes pending decrypt. Proof/Finish bind
the admitting confirmation attempt; Hello binds a stable native accepted-sequence floor, allowing
a queued newer Hello to survive earlier progress. The final native commit repeats these checks.
These are trusted Rust pending-work seams, not IPC or historical-result receipt authority.
The inert CryptoAction queue now stores small post-transition `CryptoResultReceipt` metadata:
accepted derivation/seal/open or closed rejection, native SHA-256 output tag and retirement bit.
Exact lookup precedes pending-token and engine-settlement checks. History captures the original
clock, pair/attempt and deadlines; it creates no new dispatch authority. Endpoint/OfferId,
continuation, native IPC and RTC integration remain unimplemented.

The standalone browser broker v4 exposes registerConfirmation and an immutable attempt/inspect/
retire handle. It retains exact owner/pair/action/version/native input and one computation across
lost replies, within a combined 32-record cap and the ordinary broker's byte/engine budgets.
Closed confirmation outcomes expose no plaintext and confer no fresh RTC/pair authority.
Explicit owner retirement is irreversible and wakes observers; actual work drains before native
settlement. Temporary shared queue pressure returns busy and permits a later exact attempt.
Trusted LocalJoin factories now issue opaque CryptoAction owners for proven-pair derivation and
exact native confirmation encryption/decryption. Their combined 32-record queue includes terminal
identities and rotating non-dequeueing pulls of at most four. Native Coordinator registration
and its admit/settle registry currently compile only for contract tests until the result owner
and browser IPC adapter are integrated; they are not production native enforcement. That model
requires the actual call lease, authenticated scope and exact process resource pool. Admission
stores one actual engine permit before replying; repeated admission reuses it. Settlement
permanently closes delayed admission, and first sign/closed-confirmation wrappers use that same
fence. End closes unstarted actions without refunding admitted work. A ByteBudget reservation may
close unused bytes only; outstanding loans retain actual bytes/slots through their own release.
The sync typed-action factories remain inert production Rust seams. The required VoiceConfirmationNative admitAction/commitConfirmation/
settleAction interface is not implemented native IPC. Small exact historical success/rejection
receipts exist in the inert Rust seam; pre-ingress queue/origin transactions and their complete
browser/native handoff remain outstanding. Never adapt through ordinary fresh-token
admission or general Pair.open. Native/WebView and SDP/ICE result-lease integration remain open.

Main-window-only commands, not yet used by the live call UI:

| Command | Contract |
| --- | --- |
| `prepare_voice_controller()` | Unlocked UI generation; returns one expiring CAS candidate. |
| `prepare_voice_owner({controller,server,room})` | Known directory room as canonical decimal u128; captures exact actor/group/policy/UI generation. |
| `activate_voice_owner({candidate})` | Revalidates and CAS-activates; returns `{owner,group,join}`, with null group/join for a controller and 64 lowercase hex strings for a call. |
| `end_voice_owner({owner})` | Exact idempotent revocation, including while locked; no existence bit or crypto refund. |
| `admit_voice_crypto({owner,operation,bytes})` | `generate|derive|encrypt|decrypt`, bounded bytes and exact current owner; returns one process-retained operation token. |
| `settle_voice_crypto({token})` | Exact actual-settlement report, including after lock; no existence bit and no replacement refund. |

Controllers also own an irreversible parent lease for explicit observers; replacement, End, lock
and native coordinator Drop revoke it synchronously. Starting a call preserves the controller.
Eight prepared candidates expire after 30 monotonic seconds. The process admits eight active-or-
uncertain crypto operations, four/group, with shared declared-byte limits of 2 MiB/process and
512KiB/native group. The independent browser ledger remains256KiB/group. Generate/derive/encrypt/decrypt declarations are bounded respectively to
128/4352/36864/36880 bytes. These commands grant resources, not packet signatures, forwarding,
microphone consent or decrypted delivery. A current actor query is only a snapshot; future
protocol effects must check authority again in their actor turn. No live V2 request kind or
delivery/confirmation IPC is implemented yet. See [the V2 contract](communication-recovery/VOICE-SIGNALLING-V2.md).

Internal Rust `PrepareVoiceActor` returns an inactive registration tied to the exact process
Runtime and captured session ticket. Native registers it under its exact row guard before
publication; competing installation differs from optional expiry/capacity refusal. Retained
actors receive fresh registrations on mounted unlock. Internal `VoiceCallGrant` returns affine
reply custody tied to the current room/policy, so canceled replies revoke their child lease.
Production grant custody retains the room owner and 256 declared bytes until its actual last
holder drops, including after lock, actor replacement or room deletion.
These handles are not serialized or supplied by the webview. The trusted Rust `CallGrant::from_lease`
adapter adds custody only; it is not a membership authorization factory. Production IPC obtains
grants from the actual product actor. Voice attachment failures leave that row unavailable for
V2 and retry on a later unlock, while ordinary authenticated vault/chat access continues.
## Score layers and additive merging (2026-10-20)

Owner decisions: one note per sound per cell; concurrent edits merge by adding and nothing blocks
playback; every sound (and the drum kit) can be shown, ghosted or hidden in the composer. The full
contract is `docs/design-score-layers.md`; this is the interface summary.

- Wire: two new Score operations, `{"op":"set_note","row","step","value"}` and
  `{"layer":"d"|<64 hex>,"op":"clear_note","row","step"}`, stored at `n/{step}:{row}/{layer}`
  (`MAX_KEY_BYTES` 73). A note's layer is its sound id; every drum is in layer `d`. Older builds
  refuse them as malformed and pause Studio sync for that server: everyone editing together must
  update first. New builds author only these for notes; `clear_cell` still removes a legacy note.
- Merge: legacy `c/` cells and sounds keep removal wins and a live legacy cell plays only its
  selected value. Layer slots are add wins: every distinct live value plays, a concurrent clear
  removes only what its author saw. A slot's shown value is the selected one when live, else the
  live alternative with the lowest source op id (`layerShownValue`).
- What plays (`score-voices.ts`, mirrored by Rust readiness and pinned by
  `studio-score-readiness-v1.json`): candidates, clipped to the grid (`len` written only above 1),
  identical voices collapsed across slots, canonical order, then skips (after the 4096th, a sound not
  among the first 64, a start at or past the end). Readiness flags are diagnostics only: `conflict`
  means distinct values, `overlap` only within one row and one sound, computed by an O(n) sweep.
  Nothing refuses Play, download, share or post. `ScorePlayback.skipped` counts what does not sound.
- Bridge DTO: a score with layer slots adds `layers: {"S:R/L": {cleared, register}}` and
  `readiness.layers`; a score without them keeps the exact earlier shape. The renderer refuses a
  view whose `readiness.layers[key].conflict` disagrees with that slot's distinct live values
  (absent counts as false), since the composer's several-versions guard reads that flag.
- Exporter input: `notes: {step,row,value}[]` (or the older `cells` record). Overlapping holds of
  one pitch each take the lowest free lane (lane `k >= 1` nonce from `catcoms-score-voice:v1`);
  a clean score exports byte-identically.
- Studio playback of a document may hold 48 notes at once (`JAM_DOCUMENT_HELD_MAX`); jukebox decks
  and received takes keep 16 per performer. Under the 64-voice ceiling that leaves 16 held voices
  for all live performers together while a document plays locally. Attacks refused for want of a
  voice (`source-held`, `room-held`) are counted once each per start
  (`StudioPlaybackController.refused`); `StudioAudioState.refused` is the larger of the pass under
  way and the one before it (0 when nothing plays), and `ScoreEditor`'s `refused` prop shows it as
  "N not played" (`data-score-refused`) while the score plays.
- A Flipnote's linked Score resolves the same additive way: its PIXA carries what the score plays
  instead of refusing on the score's readiness (declared change; the Flipnote's own frames and
  sound still refuse on conflicts).
- Recovery: `RecoveryChoice` gains `{kind:"scoreNote",step,row,layer,value}`; native restores the
  version's shown value with `set_note` (or `clear_note`).
- Composer: the grid edits one shown note per cell (the chosen sound's first) and
  `scoreSurfaceOps` turns each gesture into layered ops, writes before clears and each note's new
  place before its old key is overwritten, so a refusal part way never deletes a note. `onop`
  carries a gesture id (`scoreGestureId`); `applyScoreOp(object, op, gesture)` links the records
  (session-private, never persisted), and discarding a refused write removes the gesture's later
  records in that lane, writes and clears alike. After a restore the links are gone, so discarding
  a restored note write instead holds the restored note edits behind it as `blocked` cards for the
  member. Phrase moves emit their sets against the direction of travel. Editing a legacy note
  moves it into its layer (`set_note`, then
  `clear_cell`); undo restores a legacy cell where it was (`set_cell`). Visibility is per viewer,
  never written, and hiding does not mute. Only a shown sound takes new notes; a ghosted sound is
  outlines that other sounds can be written over. Every write, undo, redo and review action
  included, reaches only shown sounds. A layered slot with several different live values is not
  moved, resized, rewritten, undone or redone over (`scoreOpSeveralValues`, read from readiness
  `conflict`); choosing a version in the review list (which exempts only that key) or erasing it on
  the grid is how it changes. A hold past the end is not edited until it is shortened (one Shorten
  press brings it to the end) or the score is lengthened; an undo or redo that would write a hold
  past the current end is refused before it is queued (native refuses it too) and waits for a
  longer score. A legacy `set_cell` counts as reaching both the sound it writes and the sound the
  cell holds now.

## Score additions re-saved after an epoch move (2026-10-20)

Owner decision. A queued Score addition (`set_cell`, `set_note`, `set_patch`) whose document history moved
under it is saved again on its own: "Shared history changed" at admission, or native's
"epoch studio: edit belongs to a retired epoch". It is saved into the current epoch as a fresh edit
with a new nonce, in its lane position, with its label, and no card. This is an exception to the
`NEEDS_DECISION` rule below for these Score records only (`scheduleAutoReauthor`).

- It applies only to an ordinary Score Apply proven not written (`canReauthor`) while the
  document's current route is ordinary.
- After the native refusal it re-reads the document first.
- One job per document collects every record refused in the same turn (a refused batch), shares
  that one read, re-saves them in lane order and pumps once, so they leave as one batch again.
- It is bounded to `AUTO_REAUTHOR_MAX` (3) per edit chain. After that the record is the member's,
  with "Save as a new edit".
- While it is pending, `resaving(id)` is true: `saveTally()` counts the record as retrying,
  `needsDecision` is false, and the banner offers no buttons.
- Clears (`clear_cell`, `clear_note`), header changes and sound removals keep their card.
  Re-authored on a newer history, they could remove or override a collaborator's addition unseen.
  A legacy note moved into its layer is a `set_note` (re-saved) and a `clear_cell` (kept): until
  the member decides, the note plays from both places.
- Flipnote and Index records keep their card.
- A reset, lock or scope change drops pending jobs.

## Studio automatic retries and saved departure (28 October integration)

Automatic exact retries from the19 October proposal are retained. Departure keeps the
accepted definite-Save barrier described below; it does not close the editor on uncertainty.
Retries add no wire or persistence format. Batched IPC also needs its native ACL grant:
`studio_apply_batch` is now in `security/command-policy.json` (account-write, main),
`capabilities/main.json` and the reviewed ledger. Before that, Tauri refused every batch with
"studio_apply_batch not allowed. Command not found".

- **Automatic exact resend.** A Save that failed (`uncertain` or `blocked`) is resent by
  `StudioSession` itself after 1, 2, 4, 8, 15, 30 and 60 s (`AUTO_RETRY_MS`), through the same
  `retry(id)` the member's "Retry now" uses: the same nonce, epoch and body, in lane order. It runs in
  production only (`autosaveMs > 0`). It covers Create, document and Index Applies, and
  ordinary-route frames. Some failures stay with the member: restored work until something sends it,
  the local-draft and recovery routes, and refusals no resend can change (`NEEDS_DECISION`).
  Restored work is sent by an explicit Save or retry, or by the Save barrier before leaving its
  document/Studio, changing channel or posting to chat. An external channel-prop change alone
  never sends restored held work. Once explicitly released it is resent like any other save. The
  refusals that need a decision are "Shared history changed", "The server for these saved edits
  changed", "edit belongs to a retired epoch", "object already exists", "already occurs in the
  index", "Studio requires current membership", "local device is not a current member" and
  "unknown Studio channel". `retry(id)` refuses those too, because an exact resend after a changed
  history would skip admission and could then never be saved as a new edit. A new no-write class,
  `NATIVE_REFUSED_BEFORE_WRITE`, covers two refusals that native makes ahead of its intent barrier,
  so they settle known not written and can be saved as a new edit. One is exactly
  "epoch studio: edit belongs to a retired epoch". The other is a batch whose first item met that
  refusal. Any other wording, a later batch item, or a record already uncertain stays uncertain.
  studio-native-no-write.test.ts pins the texts and the ordering to the Rust sources. `needsDecision(id)` and `canRetry(id)` tell surfaces whether to offer
  Retry; "Save as a new edit" becomes the primary action when Retry is not offered. After the last
  pause the record stays failed and is shown as the member's. `autoRetryAt(id)` (a `now()` timestamp or null) and `saveTally()`
  (`{left, retrying, stuck}`) are display only. A reset, lock or scope change cancels every pending
  resend. Exact resend is safe because native answers an operation it already holds as saved
  (`validate_local_edit`'s held check), and a request refused before dispatch never ran.
- **Batches.** A record that was already sent once (`attempts !== 0` or `mayHaveCommitted`) never
  rides a batch, as head or member. A batch refused as a whole therefore resolves item by item.
- **Leaving a document** (`navigate`) stages the drawing and awaits definite Saves for its
  document lane, including edits made while waiting. Refusal keeps the original editor. After
  that lane drains, its shared Index halves may be released without awaiting their independent
  receipts. Original navigation ownership is checked again before opening the next document.
- **Leaving the Studio.** `studioHasPending()` stages the drawing and includes every retained
  record, including inflight and uncertain work. App's exit host awaits `studioSave`; failed Save
  vetoes departure. Posting to chat also awaits Save and rechecks its original scope afterward.
  The explicit `sendBeforeLeaving()`/`sendStudio()` utility still releases records without
  waiting, but the App departure/post paths do not use it. `trackStudioSaves()` displays remaining
  background work as a toast with a progress bar that ends "Studio edits saved", or warns
  when an edit needs the member. A lock, a reset, or a queue emptied by the member's own discards
  (`saveTally().discarded`) ends it silently, so an emptied queue is never claimed as saved. Any
  change of view away from the Studio can track remaining saves. Window close also awaits every
  receipt (`saveBeforeLeaving`) and refuses at the first failure.
- **Changing channel under queued work.** `setStudioScope` no longer changes scope while the session
  `retainsWork`. It returns false without releasing held work. `studioScopeWaiting(server, channel)` drives a
  `data-scope-wait` panel in both surfaces: the sidebar hides the old channel's list and its "new"
  buttons, and the editor shows the count left and names the edits that will not save on their own,
  with Retry (only where it can move them) and Discard. It has no bulk "save as a new edit": edits
  the document changed under are reviewed in their own channel, never re-saved unseen. The surfaces re-ask on every change, and the switch happens when the last record lands.
  Held queued work is labelled as waiting and has an explicit Save action; that action uses the
  original request identities and never retries/reauthors a blocked request. One operation-owned
  token bounds Save waiters. Source generation/scope, displayed destination and panel lifetime
  fence late clicks/notices. A new actual scope advances the ordinary navigation generation;
  an old App route cannot become current again when the switch lands. Window close (`closing`)
  also defers the switch.
- **A restored snapshot for another channel** (`pendingRestoredScope`) refuses every new edit until
  its channel opens. The editor shows a card that says so, with `discardRestoredDraft()` behind a
  confirmation, for a channel that can no longer be opened.
- **Playback is never refused by save status.** `prepareScorePlayback(object)` defaults to playback;
  `prepareScoreTake` (download, share, chat) passes `playback: false`. `prepareFlipnotePixa(object,
  {playback})` defaults to false; Play passes true. Playback of a flipnote whose linked Score still
  has queued edits builds the take from that Score's working projection. Exports still refuse while a
  save of the document has failed ("This document has an edit that did not save…") or the linked
  Score is still saving.
- **Words.** `studio-save-words.ts` decides what a person reads: `saveProblemText(error, uncertain)`,
  `saveHeadline(label, {retrying, uncertain, others})` ("Not confirmed yet: score recipe, 5 more
  waiting", "Not saved: fps"), `retryText`, and `saveToast(tally, total, discardedSince)`. The exact
  native text stays on the record and in the banner's tooltip. Buttons: "Retry now", "Reload and
  retry", "Save as a new edit" (rendered only when allowed), "Discard" / "Really discard?". The
  awaited-Save rejections are "A Studio edit is not saved yet (or not confirmed yet). The Studio is
  trying again on its own.", "A Studio edit is not confirmed. Retry or discard it in the Studio."
  and "A Studio edit was not saved. Retry or discard it in the Studio.". A stuck edit's words claim
  neither saved nor failed ("needs you").

## Optional desktop invite refresh (2026-10-18)

`get_invite(server)` returns `null` when there is no stored invite or this exact current device
has the member role. Background network refreshes therefore withdraw any retained code without
raising an invite-permission error. The native bridge checks the full device identity's role
before refresh and again after it completes, including failures during demotion. Missing role
state and operational failures for a permitted device remain errors. The stored code is retained
for existing network/restart state; this optional read does not grant or revoke admission.
Explicit `mint_invite_fresh` remains owner/admin gated, and join-time authorization is unchanged.
Roles on non-owner devices still have the existing published-roster freshness limitations.

## Studio departure scope, restored-work reach and App exit routes (2026-10-18)

(The28 October integration preserves this departure barrier. Bounded automatic retries and
the independent Index lane continue as described above; they do not authorize an early switch.)

`StudioSession.navigate(action)` (sidebar and Music) saves only the document being left: records
in that document's lane must reach a definite receipt or the open is vetoed. With no document open
nothing is left, so nothing is saved first. Records held for any other document keep their state,
so opening a restored document never requires its own held work to save. Restored work is sent
only by explicit Save or retry, or by leaving its own document. That document's departure Save
awaits its own lane first. Only then does it release, without awaiting, its records in the shared
Index lane.

Two save workers run at once (`SAVE_WORKERS`), at most one per lane, with each lane's records
still in queue order. A document lane and the shared Index lane can therefore both be in flight,
so a departure's document Save (including an edit made while leaving) does not wait on its own
Index half's receipt. Workers are not reserved per lane: two other lanes, such as a Create and
another document's Save, can hold both, and the next Save then waits for one of them to answer.
The most recently started Save still awaited has its records go ahead of other lanes' runnable
heads, but it does not preempt a save already in flight. A record taken by a worker is marked
synchronously, because it stays `queued` through its admission read, so no second worker takes it.

This is renderer scheduling only. The server's actor runs Studio operations one at a time, so an
Index operation that is slow inside the actor still delays the document's Save there. More
workers would buy nothing natively and would compete for the bridge's four shared inline slots.
Every Studio IPC call holds one of those slots for its round trip, as do blob fetches, chat inline
downloads and the native receiver's passes.

Three native refusals are raised before execution, that is before the execution lease is
transferred to the actor, so the operation never runs and nothing of it can have been written. (The
actor may already have signalled Ready, as it always has in the storage-busy case, but it receives
no lease and so does not execute.)

- "Studio actor busy; retry": the 5 s rendezvous was lost.
- "too many inline downloads are already active": the slot pool was full.
- "Studio storage busy; retry the same request": `authorize`'s locks were busy before the lease
  was sent.

`nativeNoWrite` classifies exactly these. A queued Save, or the plain document or Index read
(`refreshDoc`, `refreshIndex`), refused this way is resent automatically, the same request after
250, 500 and 1000 ms, without counting the visit unless an earlier attempt was already uncertain
(see below). Beneath that layer, every native call the Studio session makes first repeats a
storage-busy refusal itself, with the identical request, five times after 40, 80, 160, 320 and
640 ms (`busyRetrying`, `studio-busy.ts`). The other two texts are not repeated there. The overlay,
recovery, fault and blob reads get only that storage-busy repeat and are not resent by the session.
A refusal that outlasts it shows as their ordinary read error until the next refresh. The
backoffs total 1.75 s, but "Studio actor busy" itself arrives only after its 5 s rendezvous, so a
Save refused that way four times takes about 22 s and a departure's 10 s timeout reports it as
still saving. A Save that stays storage-busy makes 4 × 6 calls of its request over about 6.7 s. Only
when the resends are used up does the Save settle. A batched Score Save (`studio_apply_batch`)
refused this way is resent whole: its members wait queued and uncounted behind the head, and
settle with it only when the resends are used up. Each item keeps its nonce and body across the
resends, but a resent batch can also carry edits queued while it waited. It settles as not written
only when no earlier attempt of it was uncertain. It then stays uncounted, so the member's retry is
admitted afresh against the current history, and reauthor is available subject to the record
kind's usual restrictions. A record whose earlier attempt was uncertain (it failed after dispatch,
and the member retried its exact request) stays uncertain, keeps its original request and cannot
be reauthored. Later refusals cannot show what that first attempt did. Every other native error
raised by a document write stays uncertain, including the few rarer refusals that also precede
the lease (a server change before commit, a cancelled request, a lease-send expiry); that errs
toward "may have committed". An error raised before the visit reached its document write (the
frame's pixel publication, a local-draft ticket, an explicit access read, the admission checks)
settles as not written and uncounted whatever its text, because nothing of the edit was sent;
an earlier uncertain delivery stays uncertain. `studio-native-no-write.test.ts` pins all three
texts to their single pre-execution sites in the Rust sources.
A partial departure Save leaves the shared five-second deadline running for uncovered records.
`saveBeforeLeaving()` (leaving a channel, a server, or the window when the continuity snapshot
cannot carry the work) still covers every record; leaving only the Studio surface uses
`preserveForDeparture()` and a sealed continuity snapshot instead (studio-exit.ts `preserve`).
Before a first delivery, admission reads a record's document when no view of it is held
(restored or evicted) and compares the authoring binding with that fresh view. That read runs
while the record is still `queued` and uncounted, so a lock during it restores the record as
unsent. A snapshot taken while a record is `inflight` restores it as uncertain only when it may
have reached its write (a frame or local-draft edit whose request identity exists, or any other
kind); one still publishing pixels or awaiting its ticket restores as queued and uncounted. An
unreadable document ("could not read"), a read overtaken by a newer one ("still reading"), an
unread channel Index and a changed server group are all refused as no-write without counting an
attempt, so a retry is admitted afresh.
A preview-local (Unconfirmed or Closing) Save answered `pending` or `busy` is continued with the
identical request until saved, for at most 20 s of elapsed time on the session clock (native
visits included) and never more visits than the backoff schedule allows; only then does it settle,
uncertain if any visit answered `pending`, not written if every visit answered `busy`.

`studio-exit.ts` `createStudioExit(host)` is the gate for App routes that change the main pane
directly (`view`, the inbox, DM home, the add-server and vault-change screens). `begin()` claims
navigation for one user action and returns a `StudioRoute`: `current()` (no newer action, lock,
reload or Studio channel/server change since: the claim includes the Studio session's lease),
`leave()` (may this action change the main pane now, saving first when the Studio is on screen
with work) and `scope()` (the same for a channel/server change, counting any retained edit). None
of the three renews the claim, and a departure runs at most 16 Saves before refusing. An action
that awaits anything carries its route across the await and asks `leave()` again right before
the screen changes, so a response that outlived a newer action is discarded and work drawn
meanwhile is saved first. Because moving the channel under a mounted Studio ends the lease, a
composite action changes the surface before the channel. `release()` is `begin().leave()` and
`leaveThen(go)` runs `go(route)` synchronously when nothing needs saving, only while the claim
is current and window close is not in progress. Close holds navigation even after all edits have
saved. A successful awaited Save is a snapshot, not a reservation of the next microtask: both
the gate's deferred callback and every App continuation recheck current ownership and close
immediately before changing flags. A navigation call made
without a route after an await is a new action of its own; `studio-exit-routes.test.ts` lists the
few such calls (a completed join, channel reconciliation, a lost moderation permission) with their
reasons, and every other one carries its function's route.

In App, `switchView(v, route?)`, `switchServer(id, committed?, route?)`, `switchTo(id, keepSearch?,
route?)`, `openWikiPage(name, opts?, route?)` and `openStatusRef(id, route?)` take the action's
route (a standalone call begins its own). `switchServer`/`switchTo` resolve `Promise<boolean>`
(false when the switch never happened) and stay synchronous up to their first await when the route
is current and the Studio holds nothing. `switchServer` resolves after the new server's batch
read; `committed` runs in the turn it commits. Composite routes use `arriveAtServer(id, route)`.
Every `openServerSettings` request begins a route, including one for the server already on
screen, so a newer request retires an older one still waiting to switch; the dialog opens in
the committed turn for the requested, still-current request only. Like any newer action it also
retires other in-flight navigation (a pending sidebar open, a deferred tab change). `openWikiPage`
resolves `true` only when it opened a page; Rename, Delete and new-page edit mode act only on the
page their own request opened. No IPC, wire or persistence format changes.

A delayed wiki rename captures the original unlocked server/view generation and exact displayed
page generation. Clear, successful open (including the same name) and rename reconciliation each
advance that page identity. Reconciliation may rename only the unchanged original page, even
when its navigation action has retired; it cannot relabel a replacement page or expose an old
rename result after lock/server replacement. Channel-open completions likewise check the original
unlocked scope and current route before adding to the current sidebar or displaying an error.

A server whose native session has ended accepts no Studio Save, so moving off it never waits on
one. App's `serverGone(id, left)` handles both a leave and a closure:

1. It retires the Studio's scope for that server without saving (`StudioSession.retireServer`).
2. It takes a forced edge to no server.
3. It begins a fresh `switchServer` to the next server. With the scope retired, that switch has
   nothing to save.

`server-closed` arrives through `serverClosed(id)`. The stopping actor emits it before
`leave_server` returns, so while that server's leave is in flight (`leavingServers`) the event
only records itself, and the leave's outcome decides:

- If `leave_server` succeeds, it is a leave (`left`).
- If it fails after the actor stopped, it is a closure.

Otherwise the event is a closure.

A closure keeps the server's unsaved records as a restored draft (`keep`, the same encoding lock
uses), and an interrupted delivery comes back uncertain. The draft waits until that channel is
open again. A lock does not restart a stopped actor: the node stays online and the next unlock
lists the server again, still stopped. In practice, then, the draft waits until Mewtual restarts,
and it is persisted in the continuity snapshot until then. Like any waiting draft it refuses new
Studio edits meanwhile. The Studio sidebar shows it (`StudioSession.waitingDraft`) with an armed
discard (`discardWaitingDraft()`), which also frees a draft whose channel was deleted.

A leave drops the server's records, along with any waiting restored draft for it, which could
never install. A toast names the server and says which happened, including a stroke that could not
be kept ("partial").

`leaveServer` settles first. With unsaved Studio work for that server, it runs the Save gate
(`route.scope()`) while the actor can still take it. If that Save refuses, so does the leave; if a
newer action retires the attempt, a toast says the leave was cancelled. With a restored draft for
that server still waiting for its channel, it refuses and asks the member to save or discard the
draft there. A draft App holds before the Studio loads is matched by its `scope.server`. Neither
`leaveServer` nor `serverGone` touches the session while locked, and a leave error never replaces
the lock screen's message.

During a window close, `serverGone` still retires the scope: the close's input hold is kept, and a
snapshot the close takes afterwards carries the kept draft. If the close is abandoned, the app is
on no server, not the removed one. When a lock's continuity capture fails, the lock still proceeds
and the lock screen keeps the "latest Studio edits could not be saved" warning (`error`).

`preparePixa` (Play, `.pixa` download, Post, a published version, GIF export) captures the
working model and, in the same turn, each of its frames' unsaved PIX. It then prepares from those,
so an autosave receipt landing during a frame read cannot turn a `draft:` placeholder into a CID
lookup.

Studio's editor renders a document's retained requests whatever its read state: with no model
(read error, absent, still reading), attention records keep their exact retry and armed discard
beside the read error. Restored queued records awaiting an explicit Save
(`StudioSession.awaitsExplicitSave(id)`) show a Save and armed discard in every editor state. A
Save inside a document's editor is `StudioSession.saveDocument(id)`: it releases and awaits only
that document's records, so other documents' restored work stays held and another document's
failure cannot refuse it. "That document's records" is `affectedObject(s) === id`, which also
drives `pendingFor(id)` and the sidebar's held rows. An ordinary Index record names the entry as
`object`. A Closing or Unconfirmed Index record keeps the channel Index as its native target
(`object: null`, unchanged) and names the entry in `op.object`; an Index recovery record of one
entry names it in `edit.choice.id`. Both halves of a rename are therefore one document's work on
every route. The Index lane is shared, so one of these Index
records can sit behind another document's failed, uncertain or restored-held Index record. The
Save then refuses at once and names that record ("waits behind an unsaved edit (…)"); what could
run was released and still runs. Leaving a document also releases, without awaiting, its records
in the Index lane, so the departure never waits on that shared lane. Playback and export treat a
document as a draft only for its own content records; Index records about it never put media on
the draft path, though their failures still refuse it. A discard confirmation is armed for one
record in one state and lapses when that record's status changes.

## Studio local working state and Save boundaries (2026-10-18)

`StudioSession` production `autosaveMs=5000` stages ordinary edits locally. `workingModel`,
`workingScore` and `workingIndex` are display/preview projections, distinct from authenticated
`doc.view` and raw registers. `save()` stages the current raster and awaits a fixed revision;
`saveBeforeLeaving()` additionally captures edits made while awaiting ACKs and vetoes navigation
on failure or timeout. `beforeSave` stages interrupted strokes without ending playback. Default
zero-delay constructor/injected-IPC seams retain immediate behavior for existing unit tests;
buffer regressions explicitly use the production delay. No protocol/batch command is added.

Optional UI continuity `studioDraft` is a versioned JSON string containing original scope/group,
owned base64 PIX and complete queue/retry requests. Decode is closed and bounded; invalid data
rejects loading rather than silently deleting one retry. Queue restoration never supplies native
authority or automatically dispatches. The native envelope retains a 1 MiB non-Studio budget,
adds a 12 MiB Studio sub-budget and a 16 MiB combined physical/plaintext cap. Older envelopes
without the field remain valid; older binaries with a 1 MiB cap may refuse a larger new envelope.

## Studio Save delivery and editor switching (2026-10-18)

Document Read and Create/Apply use separate native latest-request lanes. A Save supersedes older
document projections and Save responses; a later refresh supersedes projections only. Both retain
UI-session, actor-incarnation and cancellation checks. This changes no IPC payload or wire format.
Frontend read-admission serials distinguish receipt completion from projection currency. A later
read prevents an older ACK from replacing its view; awaited reconciliation runs before dependent
Saves. Opening a newly created document with `read:false` does not advance those serials.
`StudioSession.beforeDocumentClose` flushes the mounted editor before a different document replaces
it; a synchronous refusal vetoes switching. Enqueued saves keep their original pixels and retry
identity after navigation. The sidebar's Open indicator describes the one current editor, not the
protocol's persistent Open epoch phase.

## Studio sync observation event (2026-10-18)

`studio-sync-state` carries
`{server,instance,sequence,paused,cause,detail}`. `instance` and `sequence` are canonical decimal
u64 strings, never JavaScript numbers. The native server incarnation orders replaced actors;
sequence orders states within one actor. `cause` is `"background"|"incoming"|null`; detail is
the actual local failure bounded to 512 characters at origin (the frontend accepts at most 2048).
Resumed observations have null cause/detail. These fields are private local diagnostics, not
settlement evidence, peer identity or authoring authority.

Actor emits the new state before the retained legacy `studio-receive-paused` event. Whole-run
successful explicit access emits current state, including the initial healthy sequence-zero state;
failed access and read-only fault/lifecycle inspection do not imply resume. The frontend ignores
older incarnations/sequences and duplicate events, and uses legacy Read/Save inference only until
an authoritative observation exists. Up to 128 recent locally selected server observations survive
channel/server navigation; reset/lock clears all private details. Cold/evicted scopes immediately
read Index to reconcile current state; their previous ordering watermark is unavailable until
fresh state arrives. No receiver event creates an invalidation/read feedback loop.

PIXA inline previews and Studio Post to chat reuse the contracts described in
[GATE7-UI-HANDOFF](GATE7-UI-HANDOFF.md): streamed fileshare upload returns the attachment CID;
publication of a separate Studio reference remains a different action.

## Gate 7 UI completion candidate (2026-10-17)

The current [UI handoff](GATE7-UI-HANDOFF.md) supersedes historical absence claims for PIXA
deck/global viewing, explicit repair and direct Closing local-draft Save. New main-window commands:

- `studio_fault_read({server,channel,object?,objectKind?,scope:"source"|"registry"})` returns the
  actual source/derived Registry bucket, source phase, two candidate receipt hashes and their
  close/seed/epoch labels, current `mayDecide/blockedBy`, held repair and last local attempt.
- `studio_fault_repair({...target,scope,decision:{receiptA,receiptB,selected}})` accepts no receipt
  bytes, tenure, sequence, author or seed. The existing actor/store derives these and rechecks the
  current durable owner and candidate pair. `{kind:"faultRepairStarted",start:"scheduled"|"busy",
  refreshRequired:true}` is scheduling evidence only. Withheld scheduled/dropped replies are uncertain.
- `studio_closing_overlay_save_begin({...target})` returns `closingOverlaySaveTicket` with exact
  basis/branch and `provenance:"closing"`, or a typed `closingOverlaySave` refusal.
- `studio_closing_overlay_save({...target,save:{basis,branch,nonce,body}})` retains existing Flow-S
  saved/pending/busy/paused/refused/disposed/handedOff vocabulary, with a distinct Closing envelope
  and saved provenance. Saved means localOnly/provisional, never a shared Apply or receipt. Exact
  accepted/terminal retries precede current close/source/tenure admission. Fresh work requires the
  actual signed close held in this vault's owner journal; ordinary peers generally lack it.

`download_file` now accepts optional `maxBytes`, which can only tighten its native 16-MiB cap.
The authenticated manifest plan is checked before allocation/fetch. PIXA callers request9MiB,
check listing/encoded/decoded lengths and use the complete existing PIXA parser. Shared deck PIXA
reuses existing queue/CID/offset/pause/DJ transport; old builds cannot render the new media kind.
No wire or persistence format is added. File details exposes the global viewer from Files and
chat/wiki references; Play uses the same archival engine and authored music/SFX horizon.

Verification remains in [GATE7-ACCEPTANCE](GATE7-ACCEPTANCE.md); these contracts alone do not
establish audible hardware or two-desktop release evidence.

## Gate 7 current caller contract (2026-10-17)

Gate 6 is owner-accepted and merged at `82631a81`. [GATE7-UI-HANDOFF](GATE7-UI-HANDOFF.md)
maps every current canonical Studio surface to its production command/event, bounds and
recovery/retry behavior. Explicit Score family binding and all nine settlement states apply.
No new native repair or direct Closing Save command is exposed. Dated records below remain
checkpoint evidence; [GATE7-ACCEPTANCE](GATE7-ACCEPTANCE.md) records the new verification.

## Gate 6 caller checkpoint (2026-10-14)

Score/Sound/linked Music/PIXA/GIF production callers and the existing `.jamtake` archival consumer
are connected in the candidate. The leaf codec contracts below remain pure APIs, not a claim
that native/UI integration is still absent. [FLIPNOTE-UI-HOOKS](FLIPNOTE-UI-HOOKS.md) is the
current caller inventory; [GATE6-ACCEPTANCE](GATE6-ACCEPTANCE.md) distinguishes implemented
checkpoints from the clear cumulative code review, passing complete local suites/startup and
still-pending hosted/Linux CI evidence.
Gate 4's bounded lifecycle P5 promotion remains accepted; direct Closing Save/unfinished native
repair commands, transferable Unconfirmed drafts and automatic Score historical OBJECT replay
are not introduced.

## Gate 6 typed native document access (2026-10-14)

Existing Studio object commands and every draft/recovery/copy lifecycle command accept optional
`objectKind: "flipnote" | "score"`; omission preserves the legacy art meaning. Unknown values
and a kind without an object refuse. Copy destinations carry their own optional discriminator.
Score Create uses the same durable object-then-Index workflow, current-member checks, exact
retry ownership and native custody as art. Score settlement events and Copy preview targets
include additive `objectKind:"score"`; old art/Index shapes remain unchanged.

Native content retains authored optional headers, raw register winners/alternatives/removals and
derived readiness. Sound records retain canonical operation bodies including `duration_ms`.
Missing-frame/patch readiness lists name the affected SFX ids, not missing target ids. Ordinary,
awaiting-receipt and historical views include `group`, hex of the authenticated logical group;
it is never reconstructed from a numeric UI server alias. Manual Score choices and additive
Restore/explicit Copy rules are documented in `GATE6-ACTIVATION-DESIGN.md`. Direct Closing Save
and unfinished native repair commands remain unavailable; no P5 authority is added.

Rebuilt local-draft inspection additionally carries `contentEpoch` (decimal) and `group` from
that exact displayed projection, not the live base. Missing rebuild content carries neither;
old backends lacking these fields cannot justify a local-draft playable export derivation.

Local SetExport requires the exact CID/length of a held, fully validated PIXA package, promoted
durably before any reference intent/source is written. It performs no network fetch. A failed
record Save may leave a published orphan, not a successful export record.

Explicit Flipnote sound recovery uses `{kind:"soundRecord",value:<64-lowercase-hex opId>}` to
name an operation from authenticated historical content. The reviewed frontend enumerates one
effective value/removal per physical slot for whole-version walks; it does not replay every
retained alternative. Backend SoundRecord recovery is implemented/bounded-reviewed at `1d888287`;
see [GATE6-SOUND-RECOVERY](GATE6-SOUND-RECOVERY.md) for exact Restore/Copy and media/link custody rules.
Raw alternatives remain evidence, not an automatic branch-preservation proof.

## Gate 6 native export interfaces (2026-10-14)

`publish_pixa({server,bytesB64})->{cid,bytes}` publishes fully validated persistent animation
content only. `export_studio_gif({server,bytesB64})->{path,displayed,warning,contentValidation}`
writes a fixed-name local visual-only GIF; reveal failure returns a saved-path warning. Both
retain inline cancellation/session/server-incarnation fences. `creative::validate_pixa` returns
borrowed encoded-frame spans only after whole-container validation. Exact bounds, canonical
take semantics and GIF timing/save contract are in `GATE6-NATIVE-EXPORT.md`.

## Gate 6 Flipnote sound core (2026-10-14)

`FlipnoteOp::SetSfx` now requires creator-authored `duration_ms:u32` in1..600000. Typed frame
projection exposes `sound:FrameSoundState`, complete raw `records` with source/value conflicts,
effective `sfx()/patches()/exports()` and `score()` accessors, plus `sound_readiness()`. Retained
records are distinct from active prefixes4096/64/8. Sound uses existing signed P1 mutation and
exact checkpoint/recovery preflight, an optional canonical trailer preserving art-only bytes,
and complete retained export CID enumeration. See `GATE6-FRAME-SOUND.md` for property grammar,
seed omission and DTO obligations. Native sound DTO integration is now implemented and reviewed;
production consumer/UI composition is connected and bounded-reviewed. Explicit SoundRecord
backend recovery is separately reviewed; final combined verification remains pending at the ledger checkpoint.

## Exact device admin authority (security update, 2026-10-13)

Current moderation-record roles also use the verified full signing-device identity.
Legacy origin labels supply attribution only, without inheriting an origin's admin
or owner authority. Historical-role proof and append-only audit completeness remain open.

After a failed role save, the owner must retry a valid role change to complete
the save and unblock delegation; a background snapshot alone does not acknowledge it.
Completed admission recovery remains nonce/KeyPackage-bound, not original-inviter-bound.

`set_admin` takes a canonical 64-lowercase-hex `identity` at the desktop boundary,
then `DeviceId` through actor/app/sync. Grants require current membership; revokes are
idempotent. `get_roles` maps full identity strings to roles. Admin grants are per device,
without companion inheritance. Native changes block delegated admission until an exact
generation has a covering successful save; save failures report an unsaved change.

Published rosters use `catcoms/role-roster/v2`, retain group/generation/owner binding,
and encode sorted distinct 32-byte identities. V1 never grants roles. Snapshots write
an empty legacy roster and a strict `catcoms/admin-authority/v2` tail. Legacy grants
are discarded even for unique current matches. Older strict readers reject the new tail;
upgrade owners and admin clients together. Downgrading old backups remains unsafe.


A reference for the **seams** (dependency-injection hooks) and the key public APIs.
Signatures are abbreviated; see the source for exact generics/lifetimes. This is the
contract a new contributor (or agent) builds against.

The native `send_message` command returns `{ accepted: true, persistence }` after actor acceptance.
`persistence.status` is `durable`, `pending` (with `snapshot_failed`, `store_unavailable`, or
`write_failed` reason), or `superseded` for a replaced server incarnation. Only `durable` confirms
a covering local snapshot; none asserts remote custody or delivery. Pending writes keep their
dirty ticket for the existing discovery worker to retry. The frontend must not resubmit an
accepted message because persistence or a later view refresh failed. Successful warm unlock
wakes that same coalescing worker; duplicate already-open unlocks do not create a new actor.

`AppEvent::SnapshotNeeded` is a native persistence request with no renderer payload. An independent
actor tracker compares the MLS epoch and current open legacy-document identities/operation counts
at owner-turn boundaries, including after a partially applied sync tick is cancelled by a command.
It costs O(open documents), reads no message bodies, and replaces the tracked map so removed ids
are released. Reads and snapshot commands alone do not produce another invalidation.

The native event consumer marks the exact server incarnation dirty before the UI lock gate and
wakes one separate snapshot worker; it never awaits the actor for a snapshot itself. The worker
requests an initial save, then coalesces subsequent wakes in fixed 250-ms windows through the same
ticket/write locks. Discovery also retries failed writes. Neither a marker nor the batching window
confirms a completed save: an abrupt stop before the write remains nondurable. This supplements
existing persistence triggers and leaves Studio's separate persistence barriers intact.

---

## 1. The seams (the load-bearing hooks)

Everything above these is generic over them, so the whole stack runs unchanged over
test impls (in-memory, deterministic) or production impls (OS / libp2p).

### `Clock`; injected time  *(catcoms-rt)*
```rust
pub trait Clock: Send + Sync + Debug {
    fn now_ms(&self) -> u64;       // signed/absolute Unix time
    fn monotonic_ms(&self) -> u64; // elapsed-time leases and retries
}
pub struct SystemClock;                         // the ONLY OS-clock reader
pub struct ManualClock;  fn new(start_ms) -> Self;  advance_ms(delta)->u64;  set_ms(v);  set_wall_ms(v);
```
Rule: no other code reads the OS clock. Pass `&dyn Clock` / `Box<dyn Clock + Send>`.

### RNG; injected randomness  *(catcoms-rt)*
```rust
pub use rand_core::{CryptoRng, CryptoRngCore, RngCore};
pub struct OsCryptoRng;   // the ONLY OS-RNG source; impl CryptoRngCore
```
Rule: take `&mut impl CryptoRngCore` (or generic `R: CryptoRngCore`). `Box<dyn
CryptoRngCore>` does **not** satisfy the bound (CryptoRng isn't forwarded through
`&mut dyn`); be generic over the concrete RNG instead (see `ChannelSync<T, R>`).

### `MeshTransport`; pub/sub + request/response  *(catcoms-rt)*
```rust
pub trait MeshTransport: Send + Sync {
    fn local_peer(&self) -> PeerId;
    fn connection_snapshot(&self) -> Vec<PeerConnectionSnapshot>; // bounded, present-time; default empty
    async fn subscribe(&self, topic: Topic) -> Result<(), TransportError>;
    async fn unsubscribe(&self, topic: Topic) -> Result<(), TransportError>;
    async fn publish(&self, topic: Topic, data: Bytes) -> Result<(), TransportError>;
    async fn publish_once(&self, topic: Topic, data: Bytes) -> Result<PublishSubmission, PublishOnceError>; // fail-closed default
    async fn request(&self, peer: PeerId, proto: ProtocolId, data: Bytes) -> Result<Bytes, TransportError>;
    async fn request_cancellable(&self, peer: PeerId, proto: ProtocolId, data: Bytes, cancellation: RequestCancellation) -> Result<Bytes, TransportError>; // NO default, deliberately
    async fn request_connected(&self, peer: PeerId, proto: ProtocolId, data: Bytes) -> Result<Bytes, TransportError>; // fail-closed default
    async fn request_connected_cancellable(&self, peer: PeerId, proto: ProtocolId, data: Bytes, cancellation: RequestCancellation) -> Result<Bytes, TransportError>; // fail-closed default
    async fn notify(&self, peer: PeerId, proto: ProtocolId, data: Bytes) -> Result<(), TransportError>;
    async fn notify_connected(&self, peer: PeerId, proto: ProtocolId, data: Bytes) -> Result<(), TransportError>; // fail-closed default
    async fn notify_connected_cancellable(&self, peer: PeerId, proto: ProtocolId, data: Bytes, cancellation: RequestCancellation) -> Result<(), TransportError>; // fail-closed default; local ACK, actual lower custody, discard reply
    async fn next_event(&self) -> Option<TransportEvent>;   // single-consumer
    async fn rendezvous_register(&self, namespace:&str, rz_node:&[u8]) -> Result<(),TransportError>;
    async fn rendezvous_discover(&self, namespace:&str, rz_node:&[u8]) -> Result<(),TransportError>;
    async fn dial_addr(&self, addr:&str) -> Result<(),TransportError>;
    async fn dial_addr_outcome(&self, addr:&str) -> Result<DialSubmission,TransportError>; // dial WITH actor acknowledgement; defaults to dial_addr + Submitted
    async fn dial_permit(&self, permit:BoxedDialPermit) -> Result<DialSubmission,TransportError>;
    async fn dial_peer_batch(&self, peer:PeerId, addrs:&[String]) -> Result<Vec<DialSubmission>,TransportError>; // 1..=2, direct, terminal peer-bound
    async fn dial_peer_permits(&self, peer:PeerId, permits:Vec<BoxedDialPermit>) -> Result<Vec<DialSubmission>,TransportError>;
    async fn add_external_addr(&self, addr:&str) -> Result<(),TransportError>;
    async fn next_discovered(&self) -> Option<DiscoveredPeer>; // default never resolves
    async fn next_registered(&self) -> Option<RendezvousRegistration>; // exact node/ns + granted TTL; default never resolves
    async fn evict_peer(&self, peer: PeerId) -> Result<(),TransportError>;   // default INERT, not an error
    async fn unevict_peer(&self, peer: PeerId) -> Result<(),TransportError>; // readmission is an authenticated group event, never a timer
}
pub struct PeerId([u8;32]);   fn from_u64(n)->Self; fn as_bytes()->&[u8;32];
pub struct Topic(Bytes);      fn new(impl Into<Bytes>)->Self; fn as_bytes()->&[u8];
pub struct ProtocolId(pub &'static str);
pub enum TransportEvent {
    RecoveryNeeded, // coalesced local loss/congestion wake; no remote authority
    Gossip { topic: Topic, from: PeerId, data: Bytes },
    Request { from: PeerId, proto: ProtocolId, data: Bytes, responder: Responder },
    PeerConnected(PeerId),
    PeerPathsChanged { peer: PeerId, active: Vec<ConnectionPath>, newly_established: Option<ConnectionPath> },
    PeerDisconnected(PeerId),
}
pub struct ConnectionPath { family: ConnectionFamily, transport: ConnectionTransport,
                             direction: ConnectionDirection }
pub struct PeerConnectionSnapshot { peer: PeerId, active: Vec<ConnectionPath> }
pub struct AuthenticatedDialRoute { peer: PeerId, address: String } // catcoms-net only; local-sensitive
pub const MAX_CONNECTED_PEER_SNAPSHOT: usize = 320;
pub const MAX_CONNECTION_PATH_SNAPSHOT: usize = 64;
pub enum ConnectionFamily { Ipv4, Ipv6, Dns, Memory, Unknown }
pub enum ConnectionTransport { Tcp, QuicV1, WebSocket, CircuitRelay, Memory, Unknown }
pub enum ConnectionDirection { Dialer, Listener }
pub struct Responder;  fn respond(self, Bytes);  fn try_respond(self, Bytes) -> Result<(), TransportError>;
    fn is_current(&self) -> bool;
    fn cancellation_authority(&self) -> Arc<dyn RequestAuthority>; async fn cancelled(&self);
    fn channel() -> (Responder, ResponderRx);
    fn channel_owned(SharedRequestKeepalive, Arc<dyn RequestAuthority>, Arc<dyn ResponseBudget>) -> (Responder, ResponderRx);
pub struct ResponderRx; async fn recv(self) -> Option<Bytes>; async fn recv_owned(self) -> Option<ResponderReply>;
pub struct ResponderReply; fn data(&self) -> &Bytes; fn keepalive(&self) -> Option<SharedRequestKeepalive>; fn into_bytes(self) -> Bytes;
pub trait ResponseBudget: Send + Sync + Debug { fn retain(self: Arc<Self>, actual_bytes: usize) -> Result<SharedRequestKeepalive, TransportError>; }
pub enum TransportError { Unreachable(PeerId), Timeout(PeerId), Closed, Cancelled, NoResponse, InvalidDialBatch }
pub enum PublishSubmission { Submitted, Duplicate } // local driver/cache evidence, NEVER delivery
pub enum PublishOnceError { Unsupported, TooLarge, Busy, Closed, NoPeers, QueuesFull, Failed }
pub trait DialPermit: Send + Debug { fn address(&self)->&str; fn commit_if_current(self:Box<Self>)->Option<String>; }
pub type BoxedDialPermit = Box<dyn DialPermit>;
```
Two notes on the trailing methods, because their defaults carry the contract:

- **`request_cancellable` has no default on purpose.** Every transport must state where the
  keepalive lives after the caller retires the request; an inherited wrapper around `request` is
  unsafe when that future can transfer work into a lower actor before it is dropped.
  `request_connected_cancellable` fails closed for the same reason plus the connected one: a
  provider fallback must neither redial an old route nor recycle concurrency while a cancelled
  stream is still owned below the caller.
  `supports_connected_cancellable_requests()` defaults to false independently of connection
  leases. MeshService and MemNetwork advertise their actual implementations; wrappers must
  forward both flag and method. A future durable caller checks this trusted local capability
  before spending an execution unit, then still checks the actual route and original authority.
  The flag grants no remote trust, success, network allowance, or journal activation by itself.
- **`evict_peer`/`unevict_peer` default to inert rather than to an error.** A transport with no
  notion of a connection (the in-memory test network) cannot honour them, and a failure here must
  never abort a removal already committed to the MLS group. Eviction is defence in depth on top of
  key rotation, never the thing that keeps a removed member out: the peer id it acts on is a
  member's own claim, so the caller owns the checks (see `ChannelSync::queue_eviction`) and an
  implementor must refuse to evict a peer its own configuration relies on. `unevict_peer` exists
  because removal is not the end of a relationship here: re-invite is a shipped flow, transport
  identity is stable across restarts, and without it a re-invited member's join times out at the
  connection handler with nothing to diagnose. Membership decides when it fires; elapsed time is
  not evidence of anything.

Implementations:
- **`MemNetwork`** (tests): `let hub = Hub::new(); let net = hub.join(PeerId::from_u64(n));`
- **`MeshService`** (prod, catcoms-net): `spawn(swarm)` / `new_memory(listen, dial)` /
  `new_tcp(...)`; `build_memory_swarm()` / `build_tcp_swarm()`. Maps `PeerId`↔libp2p
  PeerId, hex-encodes topics, and holds a publication for a retry **only when the failure it got
  can pass**: no subscriber yet, or every peer's send queue momentarily full. A message too large,
  an unsignable one or a failed transform is reported and dropped rather than queued behind a
  retry that cannot help it, and a duplicate is already published. Held payloads are retried both
  on a `Subscribed` event and on `PENDING_PUBLISH_RETRY` (2 s), because a fully subscribed mesh
  produces no further subscription events, and are bounded by `MAX_PENDING_PUBLISH` (256) and
  `MAX_PENDING_PUBLISH_BYTES` (8 MiB), oldest dropped first. The queue is a bridge across a
  transient failure, not durable storage: what matters past it is recovered by document catch-up.
  **`publish_once` is a separate, driver-acknowledged path:** one synchronous gossip attempt,
  never the legacy `pending_publish` retry queue. Unsupported transports fail closed rather than
  fall back to `publish`. `MeshService` admits at most 16 queued/being-attempted commands, each
  with at most 512 KiB of payload and 64 topic bytes; capacity is acquired before compact-copying
  slices, and a full command queue returns `Busy` without waiting. A cancelled queued command
  keeps its capacity until drained. This bounds owned pending payloads to 8 MiB plus 1 KiB of
  topics, excluding caller inputs and already-admitted gossip state. The gossip configuration
  may reject a payload below this API ceiling; its limits are unchanged.

  Dropping the caller future closes its acknowledgement receiver. The driver checks that receiver
  immediately before its synchronous attempt; a drop observed then suppresses work. After that
  admission boundary, cancellation/acknowledgement loss cannot retract it. Even `NoPeers` or
  `QueuesFull` can leave normal libp2p cache effects (its cache insertion precedes some refusals).
  `Duplicate` is distinct from `Submitted` and proves neither delivery nor a successful prior
  send. `Closed` may mean unknown submission, not rollback. No outcome retires a P1 intent.
  `MemNetwork` implements immediate bounded fan-out, reports `NoPeers` when no other live
  subscriber accepts it, and has no deferred retry; it does not model libp2p cache/queue behaviour.
  The cooperative registry sender below uses this seam; actor ownership, native lifecycle
  cancellation and automatic replay wakeups remain unimplemented.

  `request_connected` / `notify_connected` are deliberately narrow repair sends: the actor
  succeeds only when its current peer map and `Swarm::is_connected` both say
  the transport is live. Unlike ordinary `request_control`, it never consults `recent_peers` and
  cannot implicitly redial after the shared scheduler denied a new socket attempt.
  `dial_peer_batch` accepts one or two direct multiaddrs and revalidates inside the actor that each
  has a terminal libp2p peer whose Phase-0 id equals the addressed `PeerId`; empty, oversized,
  relayed, bare, or substituted batches fail before `dial_gated` can start work.
  Discovery- and recovery-policy dials use `dial_permit` / `dial_peer_permits` instead. Production
  transfers each non-cloneable generation-bound permit into the actor command before awaiting a
  reply. Already-connected, duplicate, or already-dialling suppression drops and refunds it there;
  the actor owns the pending-infrastructure ledger and commits only immediately before inserting the
  exact member endpoint into the pending path or calling `Swarm::dial` for infrastructure. Caller
  cancellation therefore cannot refund a queued command, and a permit whose monotonic deadline has
  passed or whose scheduler window was replaced can neither start nor alter the new counters.
  A transport using the default fallback commits before its first await and may conservatively
  spend on later failure, but cannot over-refund work that escaped the caller.
  `PeerConnected`/`PeerDisconnected` retain their legacy one-edge aggregate meaning.
  `PeerPathsChanged` follows them on the same ordered event stream and also fires when a second
  connection upgrades/refines a path without changing aggregate liveness. It carries no address or
  physical-connection count. Relay/WebSocket semantics win over their TCP carrier; IPv4-mapped IPv6
  normalizes to IPv4. Connection limits bound the actor ledger (320 global/eight per peer), and
  duplicate coarse close snapshots are suppressed. Each genuine establishment still emits a
  snapshot to timestamp historical success, so intense connection churn can consume the bounded
  256-event channel and backpressure the single swarm actor; limits bound memory but do not erase
  that availability residual.
  `connection_snapshot()` is the non-consuming handoff seam: admission/relay/rendezvous waits use
  `MeshService::wait_for_*_connected` over its coalesced watch, leaving every ordered event for the
  eventual owner. The admission routines that must inspect pushed proof/Welcome requests on that
  stream coalesce any lifecycle events they dequeue into a bounded
  `PreOwnerConnectionHandoff`; the newly constructed `ChannelSync` adopts its final live table once
  before draining later queued events. Because the legacy query snapshot and event stream have no
  shared revision watermark, `ChannelSync` never seeds from `connection_snapshot()` directly. A
  stopped actor returns an empty snapshot / `Closed`, never Tokio watch's retained last value.
  `MeshHandle::authenticated_dial_routes()` is a separate, address-bearing watch over currently
  live **outbound direct IP** connections whose remote PeerId completed Noise authentication. It
  never contains inbound ephemeral source ports, DNS or relay circuits and is not exposed through
  the address-free `MeshTransport` snapshot. The desktop may retain at most two routes for the
  named inviter after successful direct admission; these values are local-sensitive reconnect
  hints, not membership, device-to-transport binding, presence, or future reachability proof.
  `catcoms-sync` increments a session-local member-route revision only when a current member's
  path, record, dial-scheduler state, or verdict can change. `catcoms-app` compares that revision
  and emits `AppEvent::MemberRoutesChanged` / Tauri `member-routes-changed` without rebuilding the
  O(roster × addresses) projection after every sync. Unclaimed Noise-peer churn retains only its
  bounded evidence and does not bump the UI revision. Time-derived cooldown/history expiry does
  not mutate that revision, so the visible Connectivity view also refreshes at most once a minute;
  the debug console already uses a bounded poll.
  - **NAT traversal:** `listen_on(circuit)` / `next_listen_addr()` reserve a relay
    circuit; `next_direct_upgrade()` surfaces a DCUtR hole-punch. Infra nodes:
    `build_relay_swarm()`/`run_relay(...)`, `build_rendezvous_swarm()`/`run_rendezvous(...)`.
    `MeshBehaviour` also runs an AutoNAT v2 client; `next_autonat_snapshot()` or the
    single-consumer `take_autonat_snapshots()` returns a bounded `AutoNatSnapshot` containing the
    latest `AutoNatResult` for each candidate/server pair. Results remain scoped to one candidate,
    server and test, are pruned when that route is withdrawn, and are accepted only while the
    address has a live configured or router-mapping owner. Relay/rendezvous swarms can serve v2
    dial-backs only after the operator's experimental `--enable-autonat` opt-in; ordinary members
    never do. `GuardedAutoNatServer` tags every upstream callback dial before the derived
    behaviour sees it. Its first-declared guard rejects peer-less/non-direct/DNS/circuit/private
    targets, requires the target literal to equal the exact inbound-connection source IP, and
    charges bounded node/source-prefix/peer buckets before a transport socket is opened.
    Connection-scoped source observations are refreshed by requests and removed on close.
    Router mapping is coalesced current state: `next_port_mapping_snapshot()` or the
    single-consumer `take_port_mapping_snapshots()` yields a bounded `PortMappingSnapshot` of live
    leases and scoped failures labelled by UPnP, PCP or NAT-PMP, TCP or UDP/QUIC, and an optional
    exact local-address owner. `None` is the legacy IPv4/default-gateway path; `Some(IpV6)` is an
    independently managed PCPv6 firewall pinhole, so IPv4 and multiple interfaces cannot collide.
    PCPv6 uses an internal narrow RFC 6887 MAP client because pinned `portmapper` 0.19 is
    IPv4-only: it sends an exact 60-byte MAP request, accepts aligned option-bearing responses up
    to the protocol bound, binds the exact global listener address, and selects the scoped default
    router from the operating system's IPv6 route table and native interface index. It requests
    five-minute TCP/UDP leases, honors the router-assigned lifetime up to a 24-hour sanity cap,
    renews on an injected monotonic clock with the same 96-bit nonce, and sends a best-effort
    lifetime-zero delete on listener removal. A slow/late
    consumer may skip intermediate retries but cannot resurrect an expired current route. Only
    globally routable mappings are offered to AutoNAT/the swarm; duplicate mapping and
    manual-forward owners are reference-counted. Worker generations make buffered events from a
    removed/replaced listener inert. `take_relay_address_snapshots()` similarly
    exposes the live circuit-listener set so reservation expiry is withdrawn. The product layer
    updates the live bootstrap/peer record and re-mints the next displayed invite after any set
    change.
    `MeshService`/`MeshHandle::remove_external_address(addr)` withdraws one caller-configured
    owner while preserving an identical active router-mapping owner. The desktop's discovery timer
    uses this with a route-source poll: changed raw IPv4/IPv6 entries update the aggregate
    owner map, AutoNAT/rendezvous external set, Connectivity, and one new signed peer-record epoch
    before that pass's PEX. One process-wide `netwatch` monitor wakes every server after a bounded
    debounce when the native route/interface state changes. It uses platform notifications rather
    than a second fast poll; the normal discovery poll remains the recovery path if monitoring is
    unavailable or misses an event.
    PCPv6 tracks Epoch for every response and randomizes rapid renewal after a restart signal, but
    each transport/interface worker observes that signal independently; it is not a full
    gateway-wide RFC ANNOUNCE coordinator.
    Already copied signed invite strings are immutable and cannot be rewritten after lease loss.
    `next_listener_snapshot()` reports only concrete listener addresses accepted by Swarm.
    `take_mesh_observation_snapshots()` exposes bounded per-connected-peer Identify observations
    for diagnostics only. Those outbound-source observations never enter invites, peer records,
    AutoNAT candidate sets or dial plans: TCP source ports are normally ephemeral and a peer can
    lie.
  - **Discovery (6e-3d):** `rendezvous_register(namespace, rz_node)` /
    `rendezvous_discover(namespace, rz_node)`; `next_registered()` and `next_discovered()`
    surface results. Discovered records (`Discovered { peer, addresses, namespace }`) are
    **never auto-dialed**; a higher layer (`catcoms-discovery`) decides whether to dial;
    the surfaced-record queue is per-Discover-response capped. `add_external_address(addr)`
    lets a directly-reachable node register without a relay. `dial(addr)` queues a runtime dial;
    the actor refuses it unless the address has a terminal peer id (there is no bare fallback).
    Free fn `validate_rendezvous_addrs(&[String]) -> Vec<RendezvousTarget>` (reject
    `/p2p-circuit`, require exactly one `/p2p/`, distinct PeerIds).

### Peer-bound route parsing and endpoint scheduling  *(catcoms-discovery)*

```rust
pub fn parse_peer_dial_route(addr:&str, expected_peer:&[u8;32]) -> Option<ParsedPeerRoute>;
pub struct CanonicalDialPeer; // Phase-0 terminal transport id; constructible only by the parser
pub enum DialRouteKind {
    Direct,
    Relay { relay_peer:CanonicalDialPeer, target_peer:CanonicalDialPeer },
}
pub struct ParsedPeerRoute {
    pub host:RouteHost, pub principal:CanonicalDialPeer,
    pub kind:DialRouteKind, pub endpoint:DialEndpoint,
}
pub enum RouteHost { Ip(IpAddr), Dns(String) }
pub struct EndpointDialConfig {
    pub window_ms:u64, pub process_limit:u32, pub server_limit:u32,
    pub peer_limit:u32, pub endpoint_limit:u32, pub prefix_limit:u32,
}
pub struct EndpointDialScheduler; // cloneable; clones share one bounded transient counter set
  new(EndpointDialConfig) -> Self;
  new_with_clock(EndpointDialConfig, Arc<dyn Clock>) -> Self;
  reserve(&self, server:&[u8], endpoints:&[DialEndpoint]) -> Vec<String>;
  reserve_permits(&self, server:&[u8], endpoints:&[DialEndpoint])
    -> Vec<EndpointDialPermit>; // non-cloneable and bound to one accounting generation

pub trait DialPermit { // `catcoms-rt`; object-safe transport ownership seam
  address(&self) -> &str;
  commit_if_current(self:Box<Self>) -> Option<String>;
}
MeshTransport::dial_permit(BoxedDialPermit) -> DialSubmission;
MeshTransport::dial_peer_permits(PeerId, Vec<BoxedDialPermit>) -> Vec<DialSubmission>;
```

The parser accepts only canonical, non-zero raw TCP or root-path WebSocket TCP (exactly `/ws`,
`/wss`, or `/tls/ws`; non-root paths, SNI, and standalone/mixed TLS shapes are not product transports)
or UDP/QUIC-v1 routes, plus the explicit single-relay circuit form. A direct route has exactly one
terminal `/p2p/<PeerId>`; a circuit has one relay id and one terminal target. The terminal id's
Phase-0 hash must equal `expected_peer`, with nothing trailing. Syntax and identity binding are
separate from host trust: PEX/cache/member inputs additionally refuse DNS and dangerous local,
private, link-local, multicast and transitional ranges (the sync test vocabulary deliberately
retains non-routed documentation/benchmark literals); invite rendezvous and switchboards use the
stricter global-literal classifier. Direct invite bootstraps deliberately retain bounded
LAN/loopback support.

`DiscoveryPolicy::dial_budget` counts returned addresses, not peers. The desktop creates one
`EndpointDialScheduler`, installs a clone into every server before cached redial, and applies it to
untrusted post-join discovery plus pre-join invite/rendezvous/switchboard routes, repeated two-way
reply callbacks, and direct companion-grant redemption. Trusted operator-configured infrastructure
connections have separate validation/lifecycle paths and are not universally mediated by this API.
Defaults grant at most 32 endpoints per 60-second process window, 8 per server, 4 per canonical
`(server, Phase-0 peer)`, 2 per direct physical socket or authenticated relay/target circuit, and 8
per IPv4 `/24`, IPv6 `/48`, or DNS host. The parser embeds the canonical peer principal in the opaque
endpoint; callers cannot supply a device id or raw libp2p id as an accounting alias. Direct-socket
and prefix keys exclude the claimed PeerId and descriptor sequence. Separate relay-circuit keys keep
unrelated targets at one relay from exhausting each other's two-attempt cap; the shared relay host is
bounded at prefix/process scope rather than by a separate outer-socket lease. A shared denial is
refunded to the local policy because no dial command was submitted. Scheduler state is session-only
and uses one scheduler-owned `Clock::monotonic_ms` timeline. A permit is transferred into the
production transport actor before the caller awaits; duplicate/already-connected/already-dialling
  pre-commit suppression refunds it, while a deadline- and generation-current commit happens immediately before
pending/socket submission. Infrastructure targets have an actor-owned pending ledger that is
shared with member routes later reclassified as infrastructure and released on immediate refusal,
connection, or outgoing failure. Constructor routes are grouped by terminal peer into one
known-peer address race and seed that ledger before the actor starts. Immediate transport refusal
after commit is reported separately from suppression: it remains conservatively charged in both the
shared scheduler and local discovery policy, but does not manufacture a successful attempt/cooldown.
Deadline and generation checks prevent queued expired work from starting and
delayed command drops from refunding a newer window. A process-wide in-flight/concurrency lease
remains future hardening. Pre-join invite
rendezvous seeds are capped at two distinct validated nodes so infrastructure cannot exhaust the
per-server window before the discovered inviter is dialed.

### `SecureKeyStore`; at-rest DEK protection, tiered  *(catcoms-crypto)*
```rust
pub trait SecureKeyStore: Debug {
    fn tier(&self) -> KeyTier;
    fn seal_dek(&self, dek: &Dek, rng: &mut dyn CryptoRngCore) -> Result<SealedBlob, KeystoreError>;
    fn unseal_dek(&self, blob: &SealedBlob) -> Result<Dek, KeystoreError>;
}
pub enum KeyTier { Hardware{attested:bool}, OsSoftware, Passphrase, None }  fn strength()->u8;
pub fn requires_passphrase_confirmation(prev: KeyTier, cur: KeyTier) -> bool;  // downgrade guard
pub struct PassphraseKeyStore; fn derive(passphrase, salt) -> Result<Self>;     // Argon2id
pub struct InMemoryKeyStore;   fn generate(rng) -> Self;
```
(OS-native impls; Secret Service / DPAPI / Android Keystore; are platform-phase work.)

### `HolderOracle`; fresh replica count  *(catcoms-storage)*
```rust
pub trait HolderOracle { fn reachable_holder_count(&self, cid: &Cid) -> usize; }
```
Injected into GC so it never evicts the last copy. (Network-backed impl is later.)

### `BlobStore`; content-addressed bytes  *(catcoms-storage)*
```rust
pub trait BlobStore {
    fn put(&mut self, bytes: &[u8]) -> Result<Cid, StorageError>;       // cid = Cid::of(bytes); replaces a corrupt record at that cid
    fn get(&self, cid: &Cid) -> Result<Option<Vec<u8>>, StorageError>;  // integrity-checked
    fn has(&self, cid: &Cid) -> bool;                                  // cheap existence hint only; NOT proof of integrity
    fn delete(&mut self, cid: &Cid) -> Result<bool, StorageError>;
    fn cids(&self) -> Vec<Cid>;
}
pub struct MemoryBlobStore;  pub struct FsBlobStore;  fn open(dir) -> Result<Self>;
```

Cache housekeeping (PR #55) adds defaulted methods; stores without a size-limited cache refuse or
answer `None`, which callers treat as "do not evict":

```rust
fn cache_scan(&mut self, recover: bool) -> Result<CacheScanReport>; // metadata-only scan; `recover` = mount
fn cache_index(&self) -> Option<CacheIndex>;     // sizes + mount set + complete; None before a scan
fn cache_usage(&self) -> Option<CacheUsage>;     // running total, cheap every actor turn
fn protected_cids(&self) -> Option<BTreeSet<Cid>>; // Studio pins + live holds; None = unknown
fn retained_chunks(&self) -> BTreeSet<Cid>;      // chunks of checked, completed Keep copies
SealingBlobStore::open_cache(dir, key, rng)      // primary only: incoming/ + sync + rename writes;
                                                 // holds <dir>/attach.lock shared; VaultBusy while
                                                 // a cleanup holds it exclusively
SealingBlobStore::open_cache_under(dir, key, rng, &AttachExclusive) // cleanup's own handle
```

`catcoms_storage::cache` holds the temp naming (`<cid>.<pid>.<mount generation>.<seq>`, live
generations registered process-wide), the scan, the attach lock (`attach_exclusive` →
`AttachAttempt::{Held, Busy, Failed}`, `remove_attach_lock`; every primary handle holds it shared,
so an exclusive hold proves the namespace unattached, which the Keep lease cannot: a second attach
of a group gets no lease), and the leave-cleanup steps (`write_leaving_marker`,
`has_leaving_marker`, `finish_leaving`, `leaving_namespaces`, `remove_scratch`, `lock_kept`,
`remove_kept_tree`), each returning freed bytes and failures without following links. `catcoms_app::cache_plan::plan` is the pure eviction planner and
`catcoms_app::cache_housekeeping` the actor-side runtime (`CacheLimit`, `CacheStatus`,
`CachePause`, `CacheSetting`). `ServerStore` gains `save_cache_setting` / `load_cache_setting`
(sealed `servers/<id>.storage`, version 1: group, limit or none, origin; a record for another group
reads as missing), `cache_namespace_dir`, `blobs_root`, `cache_only_blob_store(key, &held)` and
`begin_leave_cleanup` (`LeaveBegin::{Ready, NoMarker, Busy, Unavailable}`; `Busy` deletes nothing
and keeps the marker; `LeaveCleanup::delete_batch` / `finish` → `LeaveReport`). Actor commands:
`SetCacheLimit`, `CacheStatus`, `CacheProtectionChanged`; events `CacheStatusChanged`,
`CacheNeedsStudioScan`. Desktop commands: `get_cache_status(server)` (account-read) and
`set_cache_limit(server, bytes|null)` (account-write, 1 GiB to 1 TiB or null, sealed before the
actor applies it); event `cache-status { server, status }`; `leave_server` now returns
`{ freed_bytes, kept_bytes, failed, cleaned }`. `StorageHealth` gains `not_cached_chunks`; `missing_chunks`
counts only this device's own uploads, and Repair fetches only those and unreadable chunks.

Saved files propagate only once saved (owner decision 2): `acquire_download` (network or the
restart recheck) writes only the private store. `read_download_chunk` additionally stages the
chunk's ciphertext in the primary cache's `staging/` unless already held (invisible to
`has_blob`/`get_blob`/serving/`file_available`). `finish_download_export(ready)`, which native
calls only after the save published, releases the record and then promotes those staged chunks
into the shared cache if the lease was still current and the release succeeded, otherwise drops
them. `cancel_download(id)` drops whatever that Download staged. Stage/promote failures are logged
and never fail the call. A Download that is in progress, paused, failed, cancelled or removed
therefore never makes this device a source.

---

## 2. Identity & crypto  *(catcoms-crypto)*

```rust
pub struct DeviceId([u8;32]);   // = BLAKE3("catcoms/device-id/v1" ‖ ed25519_pubkey)
  fn from_verifying_key(&VerifyingKey)->Self;  fn from_public_key_bytes(&[u8])->Self;
  fn from_bytes([u8;32])->Self;  fn as_bytes()->&[u8;32];
pub struct UserId([u8;32]);     // = BLAKE3("catcoms/user-id/v1" ‖ account_pubkey)

pub struct DeviceKeypair;  generate(rng); from_seed(&[u8;32]); seed()->[u8;32];
  verifying_key(); device_id(); sign(&[u8])->[u8;64];
pub fn verify(&VerifyingKey, msg, &[u8;64]) -> bool;                 // strict
pub fn verify_with_public_bytes(pubkey: &[u8], msg, &[u8;64]) -> bool;

// Multi-device pairing (design-multi-device.md v2: origin device is the identity root,
// chain depth 1, no account key; the v1 account-rooted chain module was deleted; all
// domains here are /v2 so no v1 statement can cross-verify).
pub const MAX_DEVICE_NAME_BYTES; pub const MAX_CERT_GROUP_ID_BYTES; pub const SAS_DIGITS/SAS_MODULUS;
pub fn validate_device_name(&str) -> Result<(), PairingError>;   // bounds + control/bidi/zero-width rejects
pub fn sas(new_device_pk:&[u8;32], pairing_nonce:&[u8;32], origin_id:&DeviceId) -> u32; // 6-digit SAS
pub struct PairingRequest { new_device_pk:[u8;32], pairing_nonce:[u8;32] }  new(rng); new_device_id(); sas(origin); encode/decode;
pub struct DeviceCertificate { origin_id, origin_public_key:[u8;32], new_device_id, group_id, device_name, issued_ts_ms, signature }
  issue(&DeviceKeypair, new_device_id, group_id, name, now_ms); verify(&expected_origin);  // group-bound; carry-the-pubkey
pub struct DeviceRevocation { origin_id, origin_public_key, revoked_device_id, rev_ts_ms, signature }  issue/verify (self-revoke allowed);
pub struct MasterHandoff { origin_id, origin_public_key, new_master_device_id, master_seq, ts_ms, signature }  issue/verify (monotonic seq enforced by consumers);

// One key hierarchy.
pub struct Dek;  generate(rng); from_bytes([u8;32]); expose_bytes()->&[u8;32]; subkey(label)->[u8;32];
pub struct KeyHierarchy;  new(Dek); db_key(); mls_seal_key(); blob_key();   // HKDF subkeys
pub struct SealedBlob { pub nonce:[u8;24], pub ciphertext:Vec<u8> }
pub fn seal(wrap_key:&[u8;32], plaintext, rng:&mut dyn CryptoRngCore) -> Result<SealedBlob>;  // XChaCha20-Poly1305
pub fn unseal(wrap_key:&[u8;32], &SealedBlob) -> Result<Vec<u8>>;
```

---

## 3. MLS group + invites  *(catcoms-mls)*

```rust
pub const CIPHERSUITE: Ciphersuite;   // MLS_128_DHKEMX25519_CHACHA20POLY1305_SHA256_Ed25519 (0x0003)

pub struct MlsDevice;   // a device's MLS leaf identity (owns its openmls provider)
  generate() -> Result<Self>;  device_id();  public_key_bytes()->Vec<u8>;  sign(&[u8])->Result<[u8;64]>;
  key_package() -> Result<KeyPackage>;
  key_package_for_invite(group_id, nonce:[u8;16]) -> Result<KeyPackage>;   // credential bound to (group, nonce)
  parse_key_package(&[u8]) -> Result<KeyPackage>;                          // validate one off the wire (identification only)
  parse_admitted_key_package(&[u8], now_ms) -> Result<KeyPackage>;         // every ADMISSION path; now_ms from the Clock.
    // Also refuses a KeyPackage that expires within 30 days of now_ms (MIN_ADMITTED_KEY_PACKAGE_LIFETIME_MS,
    // InviteError::KeyPackageExpiresTooSoon) or spans more than 84 days + 1 hour (KeyPackageLifetimeTooLong):
    // every member re-checks an added KeyPackage's lifetime when it processes the Add, including when replaying it.
pub fn serialize_key_package(&KeyPackage) -> Result<Vec<u8>>;

pub struct ServerGroup;   // one MLS group == one server
  create(&MlsDevice) -> Result<Self>;
  join(&MlsDevice, welcome_bytes) -> Result<Self>;   // does NOT check leaf lifetimes in the received tree
    // (openmls skip_lifetime_validation): quiet members' KeyPackage leaves outlive their 84 days.
    // Every other tree/GroupInfo check still runs. docs/design-mls-leaf-lifetime.md.
  add_member(&mut, &MlsDevice, KeyPackage) -> Result<AddOutcome>;
  add_member_via_invite(&mut, &MlsDevice, KeyPackage, &InviteToken, &mut InviteLedger, now_ms) -> Result<AddOutcome>;
  remove_member(&mut, &MlsDevice, &DeviceId) -> Result<()>;
  mint_invite(&MlsDevice, nonce:[u8;16], expires_at_ms, bootstrap:Vec<String>) -> Result<InviteToken>;
  mint_invite_with_rendezvous(&MlsDevice, nonce, expires_at_ms, bootstrap, rendezvous:Vec<String>) -> Result<InviteToken>;  // pre-validate via catcoms_net::validate_rendezvous_addrs
  designated_committer() -> Option<DeviceId>;   // lowest leaf index
  is_designated_committer(&MlsDevice) -> bool;
  create_application_message(&mut, &MlsDevice, &[u8]) -> Result<Vec<u8>>;
  process_incoming(&mut, &MlsDevice, &[u8]) -> Result<Incoming>;   // applies commits / app msgs; Ok is "processed", not "a commit merged"
  apply_commit(&mut, &MlsDevice, &[u8], expected_epoch) -> Result<AppliedCommit>;   // the ONLY entry for commit records:
    // Ok iff exactly one PrivateMessage commit for this group built at expected_epoch (== current) merged.
    // Header checks run before decryption; refusals are MlsError::NotACommit(CommitRefusal). docs/design-mls-commit-log.md.
  channel_secret(&MlsDevice, DocType, doc_id:u128) -> Result<[u8;32]>;   // per-doc content key (epoch exporter)
  metadata_secret(&MlsDevice, DocType, doc_id:u128) -> Result<[u8;32]>;  // network identifiers (separate label)
  epoch()->u64; group_id()->Vec<u8>; member_count(); member_device_ids(); contains_device(&DeviceId);
pub struct AddOutcome { pub welcome:Vec<u8>, pub commit:Vec<u8>, pub commit_epoch:u64 }
pub enum Incoming { Application(Vec<u8>), CommitApplied, Other }
pub struct AppliedCommit { pub removed: bool }
pub enum CommitRefusal { NotProtocolMessage, NotCiphertext, NotCommitContent(&str), WrongGroup,
                         WrongEpoch { expected, found, current }, NotStagedCommit }
pub fn commit_header(&[u8]) -> Result<CommitHeader { group_id, epoch }, CommitRefusal>;   // header only, exact parse, no state
pub fn check_commit_header(&[u8], group_id, expected_epoch, current_epoch) -> Result<(), CommitRefusal>;   // apply_commit's own pre-check
// feature "test-support" (dev-dependency only): ServerGroup::test_self_update_proposal / test_external_commit fixtures.

pub struct InviteToken {           // pasteable, single-use, device-bound capability (INVITE_DOMAIN v2)
    pub group_id:Vec<u8>, pub inviter_device_id:DeviceId, pub inviter_public_key:Vec<u8>,
    pub invite_nonce:[u8;16], pub expires_at_ms:u64, pub bootstrap:Vec<String>,
    pub rendezvous:Vec<String>,    // 6e-3d-9: signature-bound rendezvous infra multiaddrs
    pub signature:[u8;64] }
  encode()->Vec<u8>; decode(&[u8])->Result<Self>;   // both address vectors length-prefixed + capped
  verify(inviter_pubkey)->bool;  verify_self()->bool;  verify_inviter_signature(msg, &[u8;64])->bool;
pub struct MembershipCredential { device_id, group_id, invite_nonce }  encode()/decode();  // the MLS leaf credential binding
pub struct InviteLedger;  new(); revoke(nonce); is_consumed(&nonce); is_revoked(&nonce);
  check(&InviteToken, now_ms) -> Result<(),InviteError>;  consume(nonce) -> Result<(),InviteError>;
```

`catcoms-net::JoinReply` is the short-lived return channel for a failed one-way dial. Its
`mewtual-reply-v1:` text embeds the complete signed `InviteToken` permit, the joiner's transport
PeerId, a fresh joiner nonce, absolute expiry, at most four direct public TCP/QUIC candidates and
an invite-nonce-derived MAC. Decode/verify is size-, shape-, identity- and clock-bounded before
any dial; candidate `/p2p` suffixes are reconstructed from the authenticated joiner PeerId rather
than accepted from text.

---

## 4. Encrypted CRDT replication  *(catcoms-replication)*

```rust
pub struct SignedOp { doc_type:DocType, doc_id:u128, author_device:DeviceId, author_pubkey:Vec<u8>, delta:Vec<u8>, domain_op:Option<Vec<u8>>, signature:[u8;64] }
  sign(&MlsDevice, DocType, doc_id, delta:Vec<u8>) -> Result<Self>;  sign_domain(..., &DomainOp)->Result<Self>;
  verify()->bool;  encode()/decode();  hash()->[u8;32];
pub struct SealedOp { doc_type:DocType, doc_id:u128, epoch:u64, blob:SealedBlob }
  seal(&SignedOp, &ServerGroup, &MlsDevice, rng) -> Result<Self>;  open(channel_key:&[u8;32]) -> Result<SignedOp>;
  encode()->Vec<u8>; decode(&[u8])->Result<Self>;

pub struct EncryptedDoc;   // automerge doc + signed-op log
  new(DocType, doc_id, actor:&DeviceId) -> Self;  doc()->&AutoCommit;  op_count();
  edit(&mut, &MlsDevice, &ServerGroup, rng, FnOnce(&mut AutoCommit)->Result<(),AutomergeError>) -> Result<SealedOp>;
  ingest(&mut, &SealedOp, &ServerGroup, &MlsDevice) -> Result<bool>;   // verify+apply; dedup; epoch must == current
  ingest_with_key(&mut, &SealedOp, key:&[u8;32]) -> Result<bool>;      // open with a caller-supplied (past-epoch) key; inner sig still verified
  heads() -> Vec<[u8;32]>;                     // automerge heads
  sync_frontier(max) -> Vec<[u8;32]>;          // heads PLUS their immediate parents, deduped, capped at `max`
    // Order is NOT meaningful despite the doc comment's "newest first": `AutoCommit::get_heads`
    // sorts by hash, so which heads survive truncation is arbitrary. Callers pass
    // `MAX_CATCHUP_SINCE_HEADS` (512). Naming the parents is what keeps the exchange incremental
    // for a member that wrote while unreachable and so holds a head nobody else has seen.
  holders_of(&[ChangeHash]) -> Vec<Vec<DeviceId>>;  // one DAG pass; attribution from the SIGNED op, not the actor id
  snapshot() -> Result<Vec<u8>>;  restore(&[u8]) -> Result<EncryptedDoc>;  // see restore_for_actor for P1 edits
  export_catchup(&ServerGroup, &MlsDevice, rng) -> Result<Vec<SealedOp>>;   // re-sealed under current epoch
  export_catchup_since(&mut, have_heads:&[[u8;32]], &ServerGroup, &MlsDevice, rng) -> Result<Vec<SealedOp>>;
    // The whole difference, unbounded and unresumable. NO production caller: the sync layer serves
    // every request through `export_catchup_page`. Retained because the replication and sync tests
    // assert the subtraction against it.
  export_catchup_page(&mut, have_heads:&[[u8;32]], from:usize, budget:usize, &ServerGroup, &MlsDevice, rng)
      -> Result<(Vec<SealedOp>, Option<usize>)>;   // ops, plus where to resume (None = log exhausted)
    // The function the whole catch-up path now runs on. Walks the closure behind every head it can
    // resolve, then walks THIS node's append-only log from `from`, sealing what is not in that
    // closure until `budget` is spent. Resuming by position is the point: `export_catchup_since`
    // recomputes the entire difference every call, so a caller that can only send a prefix sends
    // the SAME prefix every time, and with a truncated frontier that prefix is history the
    // requester already holds. A page may legitimately be empty and still return a resume point,
    // because a run of already-held ops is skipped rather than sent. A position is meaningful only
    // against the log that produced it; the sync layer binds each one to the peer and runtime that
    // minted it (see KIND_CATCHUP_SINCE).
  import_catchup(&mut, &[SealedOp], &ServerGroup, &MlsDevice) -> Result<usize>;
  restore_for_actor(snapshot, &DeviceId) -> Result<EncryptedDoc>; // required before post-restart P1 edits
  from_checkpoint(&VerifiedCheckpoint, &DeviceId) -> Result<EncryptedDoc>; // one receipt-authorized seed, empty user-op log
  checkpoint_origin() -> Option<&CheckpointOrigin>; checkpoint_bytes() -> Result<Option<Vec<u8>>>;
  edit_domain_gated(&mut, &LogicalDocument, &EpochGate, ..., &DomainOp, edit) -> Result<(SealedOp,ChangeHash)>;
  ingest_domain_gated(&mut, &LogicalDocument, &EpochGate, &SealedOp, ...) -> Result<Admission>;

pub struct LogicalDocument { server_id:Vec<u8>, doc_type:DocType, logical_key:Vec<u8> }
pub struct CloseRecord;      // authority and the real dependency-closed signed log validate together
pub struct Receipt;          // owner-signed close + seed + first-tenure inherited checkpoint
pub struct VerifiedReceipt;  // opaque capability returned only by owner/tenure verification
pub struct ReceiptRepair;    // owner-signed selection after visible receipt equivocation
pub struct ReceiptHeadProof; // nonce/requester-bound owner selection; verifies to VerifiedReceipt
pub struct OwnerReceiptJournal; // persist-before-publish high-water + one in-flight decision
pub struct ReceiptBook;      // ingest_and_seal atomically updates receipt state and its epoch gate
pub struct EpochGate;        // server/document/id-bound Open -> Closing/Settled/Fault boundary
pub struct IntentLedger;     // bounded vault-sealed local operations retained until receipted
pub struct RecoverySlots;    // two retained typed snapshots + one crash-resumable staged slot
pub struct CheckpointSeed;   // deterministic raw change candidate, at most 2 MiB; building gives no authority
  build(&LogicalDocument, checkpoint_epoch, close_hash, typed_writer) -> Result<Self>;
  verify(&VerifiedReceipt, raw_bytes, typed_validator) -> Result<VerifiedCheckpoint>;
pub struct VerifiedCheckpoint; // opaque, immutable receipt/hash/schema-verified seed
// P1 v2 raw changes are pre-scanned for bounded RLE/string/predecessor work; compressed changes
// reject. New inbound P1 authors must match a current member's full signing key, not only its relay.
pub struct CheckpointOrigin; // logical scope, epoch, close and seed hashes retained in vault snapshots
// Both checked P1 paths preflight the prospective materialization before gate admission/state swap:
EncryptedDoc::edit_domain_preflight_gated(..., typed_change_validator, projection_preflight);
EncryptedDoc::ingest_domain_preflight_gated(..., typed_change_validator, projection_preflight);
// catcoms_replication::studio (codecs, typed projections/checkpoints + P1 core consumers):
pub enum IndexOp;       // put_object, tombstone_object, set_title, set_expiry
  encode() -> Result<Vec<u8>>; decode(canonical_body) -> Result<Self>;
  decode_domain(&LogicalDocument, &DomainOp, verified_outer_author:&DeviceId) -> Result<Self>;
pub enum FlipnoteOp;    // frame, sfx, patch, export and discriminated header operations
  encode() -> Result<Vec<u8>>; decode(canonical_body) -> Result<Self>;
  decode_domain(&LogicalDocument, &DomainOp) -> Result<Self>;
pub enum ScoreOp;       // static set_cell, clear_cell, set_patch, remove_patch, set_header
  encode() -> Result<Vec<u8>>; decode(canonical_body) -> Result<Self>;
  decode_domain(&LogicalDocument, &DomainOp) -> Result<Self>;
pub enum ScoreCell { Note { patch:[u8;32], len:Option<u16> }, Drum { pad:u8 } }
pub enum ScoreHeader { Title(String), Bpm(u16), Bpb(u8), Steps(u16) }
// Score envelope decoding also requires a 16-byte object key. Omitted len retains its bytes and
// means one step; explicit len is 1..256-step. Coordinates are step 0..255, row 0..24. Headers:
// BPM 40..240, BPB 1..8, steps 1..256. This codec adds no StudioTarget::Score or native writer.
// Caller selects trusted root kind; shared title/patch shapes cannot establish it. Actual score
// extent, missing recipes, overlaps, caps, causal admission and recovery remain stateful work.
pub enum StudioExpiry { Unrecorded, Never, At(u64) } // absent / null / integer; zero is At(0)
pub struct StudioPatch; // private validated jam descriptor plus the existing SHA-256 identity
  new(&serde_json::Value) -> Result<Self>; id() -> [u8;32]; value() -> &serde_json::Value;
studio_index_document(server_id:&[u8], channel:[u8;16]) -> Result<LogicalDocument>;
pub struct StudioIndexProjection; // objects (64), overflow, deleted_objects, tombstones with sources
  read(&LogicalDocument, epoch:u64, &AutoCommit) -> Result<Self>; document() -> &LogicalDocument;
pub struct IndexEntry; // creations sorted by op id, mutable title/expiry IndexRegisters
pub struct IndexRegister<T>; // selected IndexValue<T> + concurrent conflicts sorted by op id
pub struct IndexValue<T>; // value + IndexSource (derived op id, asserted full author, nonce)
pub struct IndexCreation; // kind/title/created_by/ts/three-state expiry, before any mutable writes
validate_index_change(&LogicalDocument, epoch:u64, &DomainOp, &Change, before:&AutoCommit) -> Result<()>;
// Pure semantic callback; epoch > 0 requires the typed immutable seed at change.deps().
// The change actor must be independently bound to the signed current author by P1. `before`
// is accepted authenticated history, never a peer-supplied snapshot. Targets/predecessors are
// checked at change.deps(), including overflow/deleted evidence, not the receiver's merged view.
// This callback alone is not admission; StudioTarget adds exact checkpoint/recovery preflight.
flipnote_document(server_id:&[u8], object:[u8;16]) -> Result<LogicalDocument>;
pub struct FlipnoteFrameProjection; // art subset: all frames/tombstones, live timeline, cap flags
  read(&LogicalDocument, channel:[u8;16], epoch:u64, &AutoCommit) -> Result<Self>;
  document() -> &LogicalDocument; insertion_order() -> &[[u8;32]]; // includes hidden anchor nodes
pub struct FrameEntry; // insertion candidates + pixel-replacement register (actual AM winner)
pub struct FrameInsertion; // after/anchor/before, blob, checkpoint:bool (normalized seed position)
pub struct FrameBlob; // cid:[u8;32], bytes:u64; declarations, not available/valid PIX proof
pub struct FrameSource; // derived op id, asserted full author/nonce/timestamp (safe integer ms)
pub struct FrameValue<T>; pub struct FrameRegister<T>; // source/value and selected/conflicts
pub struct FrameLimits; // count/bytes flags; cumulative over-cap suffix remains in timeline
validate_frame_change(&LogicalDocument, channel:[u8;16], epoch:u64, &DomainOp, &Change, before:&AutoCommit) -> Result<()>;
// Pure art callback: insert/remove/replace frame, title/fps only. Derives both origins
// at change.deps(), including hidden direct children; full actor and canonical envelope/metadata
// must match the record. Fresh markers and exact same-property predecessors are mandatory.
// Assumes authenticated accepted history plus P1 signed actor/member/server/physical checks.
// Over-cap targets still exist semantically (notably for trimming); this is not aggregate edit
// policy, checkpoint preflight, blob validation or a production Studio edit/ingest adapter.
// Title/fps registers are optional until set; no fabricated author for empty-title/12-fps defaults.
// Historical art-only checkpoint reader shape; current sound trailers/Score targets are above.
// Frames includes deleted/over-cap entries and all live CID alternatives. This reader applies no
// expiry/retention policy; the store guard is described under Creative byte-reference protection.
// Index record provenance is internally consistent, not independently authenticated. Read checks
// every live concurrent value and returns all deletion/overflow evidence, but cannot detect hidden
// historical deletion/forgery by inspecting current state alone. It is not an admission callback.
// JSON integers must be JS-safe and nonnegative where applicable; frame/export bytes are
// declarations, not proof of a blob. Expected server/type/root-kind and verified outer author
// come from the caller's authenticated context. Decoding checks no Automerge delta, aggregate
// state, receipt or persistence barrier. No bridge serialization or Studio command is added.
StudioIndexProjection::checkpoint(close:[u8;32]) -> Result<CheckpointSeed>;
StudioIndexProjection::verify_checkpoint(&VerifiedReceipt, bytes:&[u8]) -> Result<VerifiedCheckpoint>;
FlipnoteFrameProjection::checkpoint(close:[u8;32]) -> Result<CheckpointSeed>;
FlipnoteFrameProjection::verify_checkpoint(&VerifiedReceipt, channel:[u8;16], bytes:&[u8]) -> Result<VerifiedCheckpoint>;
pub enum StudioProjection { Index(StudioIndexProjection), Flipnote(Box<FlipnoteFrameProjection>) }
  document(); epoch(); channel(); checkpoint(close:[u8;32]);
pub enum StudioTarget { Index { channel:[u8;16] }, Flipnote { channel:[u8;16], object:[u8;16] } }
  document(server:&[u8]) -> Result<LogicalDocument>; channel() -> [u8;16];
  read(&LogicalDocument, epoch:u64, &AutoCommit) -> Result<StudioProjection>;
  edit(&mut EncryptedDoc, &EpochGate, &MlsDevice, &ServerGroup, &mut impl CryptoRngCore,
       &DomainOp, ts:u64) -> Result<SealedOp>;
  ingest(&mut EncryptedDoc, &EpochGate, &SealedOp, &ServerGroup, &MlsDevice) -> Result<Admission>;
// Core only: caller MUST persist intent before edit, save accounted document/log/gate before
// publication and use retained-log body-checked reseal for retry. NoChange is not durable success.
// Local insertion refuses cap growth; remote concurrency retains deterministic overflow.
// BOTH paths preflight actual encoded 2 MiB seed and 6 MiB complete recovery including op bodies.
pub struct StudioRecovery; // private complete projection/operations; redacted Debug
  snapshot(&StudioProjection, base_close:Option<[u8;32]>, RecoveryReason,
           selecting_receipt:[u8;32], &BTreeMap<[u8;32],LocalIntent>) -> Result<RecoverySnapshot>;
  from_snapshot(&RecoverySnapshot, expected:&LogicalDocument, channel:[u8;16]) -> Result<Self>;
  projection() -> &StudioProjection; operations() -> &BTreeMap<[u8;32],LocalIntent>;
  selecting_receipt() -> [u8;32];
// Source base-close is absent exactly at epoch zero. For Rewound, selecting_receipt is the
// SOURCE opening hash (zero at epoch zero), never the destination: frozen-source bytes must
// stay stable on retarget. For Excluded it names the receipt selecting this source's closure.
// Constructors validate bounded canonical content, NOT arbitrary provenance/receipt currency.
// The complete payload retains every conflict/deletion author/hidden origin and supplied op body;
// generic elements/conflicts/tombstones arrays stay empty; applied_ops exactly matches payload ops.
// catcoms_replication::registry (first typed consumer; no automatic settlement yet):
pub struct PointerKey;        // type + bounded logical key; deterministic bucket()
pub enum RegistryOp { Put { key:PointerKey, epoch:u64 }, Tombstone { key:PointerKey } }
pub struct RegistryProjection; // admitted pointers, explicit overflow and tombstones
  read(...); checkpoint(close_hash); verify_checkpoint(&VerifiedReceipt, bucket, raw_bytes);
pub struct RegistryRecovery; // typed, local-only recovery; content-redacted Debug
  from_snapshot(&RecoverySnapshot, &LogicalDocument, bucket) -> Result<Self>;
  projection(); receipt_hash(); excluded_operations(); // historical evidence, not replay permission
registry_document(server_id, bucket) -> Result<LogicalDocument>;
edit_registry(..., &DomainOp) -> Result<SealedOp>; ingest_registry(...) -> Result<Admission>;
checkpoint_registry_close(...) -> Result<(CheckpointSeed, ClosureStats)>; // verified named closure, source untouched
// catcoms_replication::registry_epoch; one exclusively owned restart unit, not a disk adapter:
pub struct RegistryEpoch; // private EncryptedDoc + EpochGate + ReceiptBook + opening receipt
  new(&ServerGroup, bucket, actor:DeviceId) -> Result<Self>;
  from_checkpoint(&ServerGroup, bucket, actor, Receipt, expected_tenure_start, seed) -> Result<Self>;
  opened_by(&Receipt) -> bool; // exact opening receipt, Open/Closing only; no durability proof
  checkpoint_successor(&RegistrySettlementPlan, &ServerGroup, expected_tenure_start) -> Result<Self>;
  // Separately constructs seed-backed successor preserving the receipt book; source untouched.
  edit(&MlsDevice, &ServerGroup, rng, &DomainOp) -> Result<SealedOp>;
  validate_local_edit(&MlsDevice, &ServerGroup, &DomainOp) -> Result<()>;
  retains_local_operation(&MlsDevice, &ServerGroup, &DomainOp) -> Result<bool>; // exact signed log, not marker
  edit_or_reseal(&MlsDevice, &ServerGroup, rng, &DomainOp) -> Result<SealedOp>;
  ingest(&SealedOp, &ServerGroup, &MlsDevice) -> Result<Admission>;
  seal(Receipt, &ServerGroup, expected_tenure_start) -> Result<ReceiptIngest>; // retains full source
  prepare_settlement(&CloseRecord, &ServerGroup, expected_tenure_start) -> Result<RegistrySettlementPlan>;
  begin_checkpoint_adoption(Receipt, &ServerGroup, expected_tenure_start) -> Result<ReceiptIngest>;
  // Seals but retains the whole source, including distant/rewound selections. Persist Fault
  // outcomes before reporting failure. Scope/tenure must come from fresh discovery in networking.
  prepare_checkpoint_adoption(&Receipt, raw_seed, &ServerGroup, expected_tenure_start) -> Result<RegistryAdoptionPlan>;
  adopted_successor(&RegistryAdoptionPlan, &ServerGroup, expected_tenure_start) -> Result<Self>;
  // Construction only: store must save recovery and finish warnings BEFORE replacing source.
  doc_id(); epoch(); phase(); op_count(); quarantined_len(); projection(); // detached/read-only
  snapshot() -> Result<Vec<u8>>; // raw seed + signed log + gate/book, v1 ordinary / v2 adoption
  restore(vault_authenticated_bytes, &ServerGroup, expected_bucket, actor) -> Result<Self>;
  validate_vault_snapshot(vault_authenticated_bytes, server_id, bucket) -> Result<usize>;
  storage_protocol_bytes() -> Result<usize>; // exact receipt-only bytes, not declared usage
// Restore is local-only, not network authorization. Caller journals intent before edit and
// atomically vault-persists the unit before publishing/acknowledging. No mutable handles escape;
// This core builder does not prune/replace the source or acknowledge recovery. The store
// transaction below does; live orchestration and fault repair are still separate work.
pub struct RegistrySettlementPlan; // private, computation-only, content-redacted Debug
  receipt(); checkpoint(); source_projection(); // immutable references
  included_operation_ids(); included_operations(); excluded_operations(); // full envelopes; no replay authority
  source_version() -> [u8;32]; matches_source(&mut RegistryEpoch) -> Result<bool>;
  source_base_close() -> Option<[u8;32]>; // close that opened the source, not its successor
  recovery_snapshot() -> Result<Option<RecoverySnapshot>>; // bounded, not persisted
pub struct RegistryAdoptionPlan; // private, typed, content-redacted; never a durable/network permit
  receipt(); checkpoint(); matches_source(&mut RegistryEpoch) -> Result<bool>;
  recovery_snapshot() -> Option<&RecoverySnapshot>; // complete prior version, no intent retirement
// Adoption restart uses an isolated book v3, rejected by ordinary ReceiptBook::decode. Rewound
// registry recovery retains all source operations plus seed pointers/overflow/tombstones, up to
// terminal epoch 4096. receipt_hash() names the SOURCE opening (zero for epoch zero). Its bytes
// are independent of destination receipts and quarantine, preserving eviction-warning identity.
```

---

## 5. Storage & retention  *(catcoms-storage)*

### Studio checkpoint/recovery bytes (Index and art subset)

These are typed P1 payloads, not new receipts or network mutations. A checkpoint contains the
existing immutable Index/art headers and exactly one immutable `_studio/seed` bytes field.
It contains no authored operation records or intent markers. P1's raw-change hash verification
is followed by a typed canonical rebuild; a matching owner signature alone does not admit extra
fields, trailing bytes or a noncanonical seed. Two golden vectors pin the entire raw change.

The private codec uses the existing wire encoder: unsigned big-endian integers, u32 byte-length
prefixes (including fixed-size ids), u32 collection counts, and one-byte option tags 0/1. Payload
headers are version byte 1, server bytes, document tag as u64, logical-key bytes, channel[16], and
epoch u64. Sources are full author[32] and nonce[16], plus asserted timestamp u64 for art;
operation ids are derived, never encoded as trusted ids. A register writes selected source/value
first, then conflicts in ascending derived-id order. Selected values are not reselected by hash.
Index creation values contain kind byte (0 flipnote, 1 score), UTF-8 title, creator[32], timestamp
u64 and expiry (0 absent, 1 never, 2 followed by timestamp u64). Index payloads encode ordered
objects, overflow, deleted objects, then ordered tombstones with all deletion sources. Each entry
has ordered creation values followed by title and expiry registers.

Art payloads encode optional title/fps registers, ordered frame entries, then ordered tombstones.
Each frame has ordered insertion values and its pixel register. Insertions carry a checkpoint
0/1 flag, optional after[16]/anchor[32]/before[32], and a blob (CID[32], bytes u64). FPS is one
byte. Compact seeds keep only the admitted object/playable-frame prefix, no tombstones, selected
values and up to three alternatives in at most 1024 fields. Art field priority is title, fps,
then frame-id order (insertion then pixels). All retained births normalize onto the live timeline
chain with checkpoint=true; original gaps remain in recovery. Subsequent ordinary root registers
override baseline fallbacks and cannot cite the seed property's predecessor or reuse its sources.

Recovery's generic arrays are empty except `applied_ops`. Its typed payload is version byte 1,
receipt provenance[32], ordered operations (full author plus canonical DomainOp bytes), then a
length-framed complete projection as above. `applied_ops` must exactly equal the operation keys.
The complete outer envelope, not only its projection, must fit 6 MiB. Source opening close is
absent exactly in epoch zero. Rewound provenance is the SOURCE opening receipt (zero for epoch
zero); Excluded provenance identifies the closure-selecting receipt. The current constructor
expects authenticated frozen-source inputs and supplies no persistence or retirement barrier.

### Studio owned epoch and vault Save/Load (Index/art only)

`catcoms_replication::studio::StudioEpoch` privately owns the document, actor, gate, ordinary
receipt book and optional opening receipt. `new` opens deterministic epoch zero;
`from_checkpoint` verifies the current-owner receipt and typed expected seed into a separate
unit, not a replacement/deletion permit. `restore` accepts only authenticated local vault bytes,
revalidates historical signatures/causal mutations/seed/gate and refreshes the current quota owner.
Removed authors remain readable but cannot author or reseal new output. `validate_local_edit`
checks scope, current local membership, open phase, exact retained-envelope equality and (for new
work) causal/cap/exact checkpoint-plus-recovery preflight. `edit_or_reseal` requires a preceding
durable intent and a subsequent whole-unit save before publication. `ingest` and `seal` share its
exclusive ownership; a delayed conflicting opening receipt cannot hide behind a newer high-water.
There is no mutable document/gate escape or arbitrary replacement method. The adjacent
settlement preparation methods below construct a separate successor but never install it.

### Studio owner-close and adjacent settlement preparation (Gate 4, core only)

`StudioEpoch` now exposes these typed consumers of the existing P1 close/receipt machinery:

```rust
new_owner_decision(&mut self, &ServerGroup, &MlsDevice, tenure:u64, previous:Option<&Receipt>)
  -> Result<StudioOwnerDecision, ReplError>;
resume_owner_decision(&mut self, &ServerGroup, &MlsDevice, tenure:u64, &Receipt, &CloseRecord)
  -> Result<StudioOwnerDecision, ReplError>;
prepare_settlement(&mut self, &CloseRecord, &ServerGroup, tenure:u64)
  -> Result<StudioSettlementPlan, ReplError>;
checkpoint_successor(&mut self, &StudioSettlementPlan, &ServerGroup, tenure:u64)
  -> Result<StudioEpoch, ReplError>;
```

These methods accept only the privately owned, typed-admitted Studio source. The new decision
uses every current head (more than 64 refuses), the existing authenticated dependency closure
and lower/hard budgets, then the existing typed canonical checkpoint builder. It never signs
the current projection as a substitute for the named closure. Tenure is independently supplied
by the caller. First-tenure inheritance comes from the installed opening; later decisions must
repeat the checked journal baseline. Studio does not inherit Registry's 4096-epoch ceiling.

`StudioOwnerDecision` exposes only the immutable `receipt()` and `close()`. The store integration
must atomically persist this exact pair before sealing/publishing. A resumed pair is revalidated,
not regenerated after newer Open edits; an installed retry cannot reseed subsequent edits.

`StudioSettlementPlan` requires ordinary Closing, not adoption/Fault, and the exact held receipt.
It exposes the verified checkpoint, full source projection, complete included/excluded
author-plus-domain envelopes, optional bounded recovery snapshot and `matches_source`.
The local source fingerprint covers the whole normalized restart unit, including quarantine,
gate and receipt state, and is not a wire id or storage permission. Retirement must compare
included full envelopes, not only nonce-derived ids. Excluded envelopes grant no authority to
replay as their authors. Recovery is required for excluded operations OR evidence omitted by
the actual typed compactor, including deleted/over-cap content, fifth conflict alternatives and
original art insertion gaps. Thus a fully included art close may still need a recovery slot.

`checkpoint_successor` rechecks that entire source and current receipt authority and carries
the receipt book's repair anti-replay state into a **separate** unit. It does not replace or
prune the source. Durable owner journaling, recovery-first replacement, included-intent retirement,
publication, automatic scheduling and native recovery commands still require Gate 4 integration.
This slice changes no wire/seed/vault format or native command/event. Frontend availability is
tracked in [FLIPNOTE-UI-HOOKS](FLIPNOTE-UI-HOOKS.md).

### Studio vault representation (Index/art)

The version-1 plaintext snapshot is: `u8(1)`, length-framed channel[16], opening receipt (or empty),
raw checkpoint (or empty), receipt book, gate, then u32 operation count and each length-framed
complete SignedOp. All integers/framing use `catcoms_wire::Encoder`; there is no compressed
Automerge save. The cap is `MAX_STUDIO_EPOCH_SNAPSHOT_BYTES`, the sum of existing component
caps plus count/framing overhead; each component, signed-op total and operation count are also
checked before reconstruction. `validate_vault_snapshot` returns only classified protocol bytes,
not a writable capability or network proof.

`ServerStore` exposes:

- `scan_epoch_storage_with_studio` / `cleanup_epoch_storage_staging_with_studio`: explicit
  `RecoveryOwnerReceiptsIntentsRegistryAndStudio` coverage. Earlier APIs keep narrower coverage.
  `EpochRecordKind::Studio` and `studio_records` identify the fifth family. Only canonical
  unpublished temporary siblings are cleanup targets; final records and intents are never deleted.
- `studio_storage_budget(server, group, inventory) -> EpochStudioBudget`: consumes the freshness
  of one completed five-family scan to compose existing storage/global-intent budgets. The
  non-Clone wrapper is bound to the mount/server/full group. A new mint supersedes the previous
  wrapper; every attempt entering the checked Studio budget and five-family cleanup invalidates
  captured scans. Early schema/authority rejection leaves their freshness unchanged.
  This requires sole coordinator ownership with no interleaved raw registry/recovery/owner
  writes; it does not account blobs or legacy snapshots. Failed/uncertain I/O requires rescanning.
- `load_studio_epoch(server, group, target, device) -> Option<EpochStudioState>`: authenticated,
  bounded read-only restore; `None` means actual absence, never malformed/unreadable state.
  The detached state exposes doc id, epoch, phase, op/quarantine counts and typed projection.
  `contains_exact_operation(author, domain)` checks the complete retained signed envelope for
  Create retry recognition; historical presence grants no current membership or edit permission.
- `edit_studio_epoch(server, group, target, expected_doc_id, device, operation, ts, rng, budget)`
  returns `(SealedOp, EpochStudioState)` only after the intent then source durability barriers.
  Preserve concrete epoch id, nonce and complete envelope across retry. Source presence/absence
  must match the scanned ledger before any intent write. New-operation validation/preflight also
  precedes journaling. A second-barrier failure can retain a replayable intent without a saved
  edit; it returns no output. An exact retained retry flushes the unchanged intent/source files.
- `ingest_studio_epoch(... sealed, rng, budget)` returns saved `(Admission, state)`; ciphertext
  is bounded before decryption. Duplicate/Late results also cross a save/flush barrier, and Late
  is quarantine, not an edit acknowledgement.
- `seal_studio_epoch(... receipt, tenure_start, rng, budget)` verifies current receipt authority
  before disk work, then saves receipt/book/gate including typed Fault outcomes with full source
  history retained. It requires an existing source and independently established tenure context;
  it neither issues receipts nor settles, prunes, repairs or installs checkpoint replacements.

One path per numeric server/full group/type/logical id is
`servers/<BLAKE3(scope)>.studio-epoch`. Scope is the length-framed
`catcoms/epoch-studio-store/v1` domain, u64 server, framed full group, u16 type and framed 16-byte
logical key. Channel is checked inside the sealed wrapper, not an alternate object filename.
Plaintext wraps framed scope, channel and snapshot; vault framing adds 40 physical bytes.
The store caps both path metadata and actual bounded reads, authenticates the seal and verifies
scope/name consistency during inventory. Receipt-book growth, opening receipt and closing gate
hash charge protocol; user/seed/metadata/quarantine bytes charge content. Atomic replacements
reserve old-plus-new peak bytes; unchanged files are flushed without rewriting. File sync is
followed by parent sync on Unix and Windows; unsupported targets retain atomic replacement without
a directory-flush guarantee.

These store APIs are not network-send permits. The explicit native adapter below coordinates
local indexing and blob/reference ordering. Conservative byte-reference protection is described
below; automatic sync, expiry enforcement and recovery installation remain separate work.

### Creative byte-reference protection (Index/art, gate 2)

`ServerStore::creative_pinned_cids(&mut self) -> Result<CreativeReferences>` runs the existing
five-family inventory with reference collection explicitly enabled. It authenticates complete
Studio sources, pending local intent ledgers, and both retained/staged typed recovery. Studio
references include current alternatives, the verified seed-only projection, and every retained
signed operation. Sequential replacements, hidden/deleted/over-cap frames and old checkpoint
values still hold their pixels. No blob body is fetched or read during enumeration.

Linked Studio sources additionally require authenticated handoff metadata matching numeric server,
full group/type/logical scope and complete target. The scan collects these relationships from its
existing bounded reads and checks them before installing references. A missing file, ordinary
ledger or mismatched target leaves protection unknown and prevents pixel reclamation (HANDOFF-002).

`CreativeReferences::{len,is_empty,for_group(&[u8])}` reports the full-group union across native
numeric server aliases. This detached report is not a deletion permit; its Debug shows counts
only. The current rail is 65,536 distinct `(group,CID)` entries. Overflow, incomplete traversal,
unpublished metadata siblings, malformed/unsupported typed records, or stale generation returns
an error and keeps reclamation disabled. Ordinary accounting scans do NOT install a hold set.

Every persistent handle from `ServerStore::blob_store` wraps the kept-copy adapter in the same
mount's guard. Valid namespace keys are 1..512 ASCII alphanumeric/`-`/`_`; full group namespaces
are hex, with hex case aliases sharing protection. Separators cannot retarget a protected folder.
Fresh mounts may prove an empty set by bounded absence of all reserved P1 filenames; restored
P1 state starts Unknown. Studio access refreshes Unknown on its existing blocking worker before
holding/verifying a new PIX CID. Failed refresh still permits healthy reads, but never deletion;
normal mutation accounting independently checks disk state. An explicit complete scan can also
refresh it. This adds no native command or UI rendering work.

Before Studio source, intent and recovery persistence, holds grow monotonically. Failure does
not release them. Only a fresh exclusive successful scan can subtract them after the relevant
durable records are actually gone. The blob guard holds its mutex through synchronous deletion;
store drop revokes stale handles. `BlobStore::delete`/sync `delete_blob` return true only when a
held copy was removed; false may mean pinned, and Unknown returns an error. Current unlisting
and upload-discard paths tolerate retained bytes, so successful unlisting is not reclaimed space.
Kept-copy release acts on its separate copy; staging discard never removes held blobs.

This is conservative physical byte-liveness, not expiry/circulation enforcement. A tombstone or
deadline alone does not make a still-retained checkpoint, history, intent or recovery version
expendable. The Gate 6 candidate enumerates actual retained sound/export CIDs through typed
source/seed/intent/recovery state; body-codec hash extraction alone is not that coverage. Doodle
projection support remains deferred. Unknown future
typed recovery fails closed. Dense-source latency and blob quota/expiry remain separate limits.

### Native Studio recovery (gate 4 integration)

P1 core repair now uses `ReceiptRepair::sign_in_tenure` and
`verify_current_owner(group, expected_issuer_tenure_start)`. V1 decoding/hashing stays compatible
but is not live authority. `ReceiptBook::apply_repair` takes the same independent tenure and
returns `(Applied | Duplicate, losing_receipt)`; an exact duplicate preserves later progress,
and an active different fault refuses it. Repair-sequence monotonicity is scoped to the signed,
independently authenticated issuer tenure: same-tenure gaps are valid, replay is stale, and a real
successor tenure starts at one even if historical state retained `u64::MAX`. MAX in the current
issuer tenure returns `RepairSequenceExhausted` before signing or B1 mutation. The existing repair
and book encodings are unchanged. The latest full signed evidence survives book
encoding/checkpoint copies under the existing 8 KiB cap. The trusted head-service source context
now carries the one archived Observed-tenure witness from the same durable owner snapshot. Shared
Studio/Registry admission checks an exact retained attestation first, otherwise requires the pair's
full owner key/start/tenure id to match the live or archived tuple and records the admission origin.
Both head adapters authenticate the exact source and its physical inventory, persist B0, and only
then ask whether that source may serve a head. A valid Registry Fault therefore retains the report
but still refuses service; failed or uncertain B0 takes precedence over that expected refusal, and
the prepared adapter does not reconstruct the source. Historical evidence never becomes a live
source seal or current-tenure overflow hold. Native repair commands remain unregistered.

Studio repair execution is a detached job, never a call inside the request (Agent 3 design 10.3).
`RepairFault` answers `StudioControlResponse::RepairStarted { target, scope, start }`. Here `start`
is `Scheduled`, either newly or because the identical decision's job is already running, or `Busy`:
another repair job is running or the shared preparation pool is full, nothing was reserved, and the
caller asks again. Nothing has been decided or written when the reply is sent. The native encoding
is `kind: "faultRepairStarted"` with `start: "scheduled" | "busy"` and `refreshRequired: true`.

When a decision cannot start at all, for example because the source cannot be captured,
`RepairFault` returns that error instead; asking again would fail the same way. The job's
outcome reaches the renderer only through the fault view:
- `blockedBy: "scheduled"` while the job or its worker still owns the target;
- `lastAttempt` afterwards, for every way the job ends: the store's repair outcome, or
  `outcome: "failed"` with bounded text when it was abandoned (owner tenure or MLS epoch moved,
  catch-up paused, cancelled), found the document changed mid-rebuild, or failed. A new decision
  clears the previous report, so it is never shown as the new one's outcome. The report is
  volatile, local and bounded.

`RepairRegistryFault` follows the same contract for the target's Registry bucket. It answers
`RepairStarted` with `scope: RegistryBucket(bucket)`, and its outcome is read through that
bucket's fault view. Registry Flow D, the owner's resume of a held bucket decision and the owed
bucket replacement are the same job, scoped to the bucket. Whether a bucket owes a replacement
is classified from the retained prepared page provider, never by restoring the bucket inside the
request; a held owner decision is read from the bounded owner record. While the provider is
cold or stale, a fetched bucket pass is deferred, not installed.
While a job owns a target, foreground `Apply` and `ApplyOverlayCopy` into it are refused for retry.
While a job owns a bucket, Registry maintenance, pointer refresh and page persistence skip it.

`studio_recovery_list`, `studio_recovery_read`, `studio_recovery_export`, and
`studio_recovery_acknowledge` use the same actor/native custody as Save. They authenticate all
retained/staged typed recovery slots; historical reads/backup export do not invent a current view.
Exact oldest/staged ids bind the eviction acknowledgement. Export is canonical P1 recovery bytes,
not `.pixa`, an archive of referenced blobs or an implemented import.

`studio_recovery_preview` proposes one historical domain choice from a saved snapshot and the
current full conflict-preserving projection. `studio_recovery_apply` requires exact snapshot,
choice/mode, current epoch, projection fingerprint, fresh nonce and canonical body. It rechecks
all historical deletion evidence and routes Ready through normal Save, including local PIX,
complete-envelope, intent, projection and storage checks. Exact current-log own-envelope retries
precede the evicted selected-snapshot/stale-preview checks; a pending intent alone is insufficient.
Copy explicitly replaces mutable fields/deletes; Restore is additive. Index creation uses the
restoring member's verified identity and independently checks actual same-channel target existence.

`studio_recovery_restore_pointer` is a separate accounted, retryable Registry step. Its epoch
comes from the checked saved target, never the UI. Explicit consent can re-put a historical
Registry tombstone after rotation, not override a current tombstone or a newer pointer. Cold
local access retains ordinary Index-read art-cache preservation; remote service cold rails are
unchanged. Content Save can succeed while this step is blocked. All results remain provisional.
Commands, exact JSON choices/results, retry and partial-sequence rules are in
[FLIPNOTE-UI-HOOKS](FLIPNOTE-UI-HOOKS.md). No frontend component is part of these adapters.

The watched Studio worker also replays only this device's retained intent envelopes, using
all historical selections plus a fresh full current projection and ordinary Save/publication.
Stable-id dependencies are topologically ordered; competing mutable choices are held, not
hash-ranked. Unsafe replay may move to manual recovery only after the same complete envelopes
are verified and flushed in retained/staged recovery, before exact accounted ledger removal.
Missing recovery evidence remains pending, and current-log operations cannot use that removal
path. This is manual recovery under the existing two-snapshot limits, not receipt finality.

`AppEvent::SettlementChanged {target, state}` forwards as `settlement-changed` with
`{server, docType, logicalKey, channel, object, state}`. Scope encoding matches the guide;
the seven implemented strings are `open`, `closing`, `settled`, `fault`, `recoveryAvailable`,
`recoveryEvictionPending`, `refreshRequired`. Phase/recovery observations are independent.
The bounded/coalesced queue drains only after Server/vault custody is released, through the
existing native incarnation guard. Read-only controls emit nothing; failures after possible
mutation still invalidate. Clients re-read actual listings rather than infer finality from events.

### Native Studio Save/Load (gate 2, Index/art only)

These commands require the unlocked session and an existing current server/channel. `server`
is the native numeric server id; `channel` is its canonical decimal u128 string. Object ids,
operation nonces and physical `epochId` are exactly 32 lowercase hex characters. Preserve the
nonce and complete request across retries; do not generate another operation on a busy error.

| Command | Arguments besides `server`, `channel` | Result |
|---|---|---|
| `studio_list` | None | Index view; an absent Index is empty epoch zero, not a created file. |
| `studio_read` | `object` | Flipnote view, or `null` for actual absence. Corrupt/unreadable state rejects. |
| `studio_create` | `object`, `nonce`, `title`, `createdAtMs` | Saved Flipnote view. Creates its title then puts the Index entry with actual full author and unrecorded expiry. |
| `studio_apply` | `object`, `epochId`, `nonce`, `body` | Updated Flipnote view. `body` is the canonical JSON **string**, not an Automerge change or object. |
| `studio_apply_index` | `epochId`, `nonce`, `body` | Updated Index view using canonical IndexOp JSON string. |
| `studio_apply_batch` | `object`, `epochId`, `objectKind:"score"`, `operations:[{nonce, body}, …]` | Updated Score view after ONE transaction for 1..64 Score operations (256 KiB of bodies in all, distinct nonces). Each item is its own signed operation, so an exact retry reseals accepted items. Not atomic: a refused item names itself ("item k of n") and the items before it are saved. Score targets only. |

Create's `createdAtMs` must be a nonnegative JS-safe integer. Both complete operation envelopes
must fit the existing 64 KiB limit, not just their title/body alone. Create currently targets
epoch zero for the new object and the actual current locally checked Index epoch. An absent Index
still starts at epoch zero. No peer-supplied pointer or renderer field chooses that Index epoch.
The two writes are **not atomic**: index/storage refusal can leave an unlisted object. Retry the
same object, nonce, title and timestamp to complete it. Only an exact saved initial operation
permits an existing object; a new nonce must use Apply instead. An exact retry after a later
rename/deletion does not undo that change. Closing/Fault and stale physical-epoch edits reject.
On a Create error, the initiating caller should reread its known object id before retrying;
an uncertain/partial write is not reported through a durable-success event.

Apply supports InsertFrame, RemoveFrame, ReplaceFrame and Title/Fps headers, and the Gate 6
candidate adds typed SFX/recipes/score-link/export operations and an explicit Score family.
IndexOp retains its closed grammar and live-author creator
binding. Local Insert/Replace first requires the actual held PIX blob at the declared length,
valid PIX1 and exactly 192x144 dimensions; it re-promotes/flushes before saving the reference.
Use `publish_pix` below first; a placeholder CID or missing blob is an error, not a fetch request.

Every successful view has this envelope (read/apply use the same shape):

```text
{ v: 1, epochId: hex32, epoch: decimalString, channel: decimalString,
  publication: "local", provisional: true,
  phase: "open" | "closing" | "settled" | "fault", content: ... }
```

`epochId` is opaque; carry it from the read into Apply. The epoch **number** is a string to avoid
JS precision loss. Phase is the stored P1 gate phase, not proof that every displayed edit has an
owner receipt or reached a peer. Successful mutations now attempt initial one-shot publication
as described below; `publication: "local"` remains a local durability acknowledgement, not a
delivery claim. This adapter does not retire intents or drive settlement.
IPC encoding over 32 MiB rejects rather than silently dropping conflict evidence.

Index `content` has `kind: "index"`, maps `objects`, `overflow`, `deletedObjects`, and `tombstones`
keyed by hex object id. Each entry retains `creations: [{value, source}]` plus title/expiry
registers. A register is `{selected: {value, source}, conflicts: [{value, source}]}`.
Creation values contain kind, title, `createdBy`, `ts` and expiry. Expiry is discriminated:
`{kind:"unrecorded"}`, `{kind:"never"}`, or `{kind:"at",ms}`; zero is a timestamp, never Never.

Flipnote `content` has `kind: "flipnote"`, nullable title/fps registers, `timeline: hexId[]`,
`declaredFrameBytes`, `overCap: {frameId:{count,bytes}}`, `tombstones`, and `frames`.
Frames retain `pixels` registers with `{cid:hex64, bytes}` values and all insertion
`{value,source}` alternatives; insertion values contain `checkpoint`, nullable `after`, `anchor`,
`before` ids, and `blob`. Do not discard hidden/deleted/conflicting values when adapting this view.
Sources contain full `author:hex64`, `opId:hex64`, `nonce:hex32`; frame sources also retain `ts`.
Tombstone maps contain source arrays. This is not the fixture store's flattened root format.

`AppEvent::StudioUpdated {channel, object}` forwards as `studio-updated` with
`{server, channel:decimalString, object:hex32|null}` after a successful local mutation or newly
Accepted remote edit's durable barrier; null means
Index-only. **Every event invalidates that channel's Index**, and a non-null object additionally
invalidates that object: local Create changes both without emitting two events. Remote Create
records arrive independently, so their two events have no cross-document order guarantee.
Duplicates, quarantine and failed ingest emit no update. This is not a settlement notification.
The bridge fences both Studio event types below against the original server incarnation and
current unlocked UI generation through synchronous emission.

Internally `ServerActor::studio_begin(StudioRequest) -> StudioReady` uses a bounded queue with
no vault guard. The actor's Ready lease window is five injected-clock seconds; expiry is checked
again when a lease arrives. Native Ready waiting also has a five-second bound and reuses four
native operation slots. Every post-Ready lock acquisition is fail-fast. A trusted local
`StudioVaultLease` holds the sole mounted store plus numeric-server persistence, UI commit and
registry-incarnation guards. The actor moves its sole live Server into a finite blocking worker,
checks current channel/membership and saves its current server snapshot before intent/source
writes. The worker retains custody across invoke/actor cancellation; a running save may finish,
but UI/session/incarnation checks suppress stale responses. Panic stops the actor. Guards drop
after the bounded initial send and before reply/event waits. Bounded scans/restores are not a measured latency promise. The shared
reference guard above protects saved pixels from existing cache-reclamation paths, not disk
corruption, arbitrary external filesystem edits or expiry enforcement. No UI adapter is installed.

Successful Apply saves one private packet returned by `edit_studio_epoch`; successful Create
saves at most two (object then Index). Only complete transaction success, including the final
projection read, permits the batch to leave the blocking worker. The actor retains the same
Server/store/native lease while calling the existing `publish_local_studio_once`, with fresh
full-author/MLS/routing checks and one aggregate two-second injected-clock deadline. No second
save, durable packet outbox or new retry journal is introduced. Read never triggers publication.
The explicit saved-op retry adapter below remains for later retries, not the just-finished Save.

Native cancellation and its operation-slot keepalive now travel in `StudioVaultLease`.
Pre-cancelled work refuses; a save already running can finish, but cancellation/reply closure
suppresses later sends and interrupts pending publication. Native then suppresses cancelled or
stale responses. Send failure/NoPeers/Duplicate/timeout never turn successful local Save into
failure or retire an intent. A cancelled response can be uncertain: reread and retry the SAME
operation. Transport admission may already have happened; cancellation does not prove no bytes
escaped. Residual lower-driver work uses existing transport slots after the native lease drops.

Two Create sends are not remote atomicity or discovery: a peer not yet watching the object can
miss its first packet. Catch-up/discovery and reconnect retries remain unwired. Automatic recent
target receive is now integrated below, with a conservative small-vault service rail.

Successful Read/Create/Apply retains checked source descriptors in an actor-owned, 16-target
recent-use watch set. Create watches both object and Index. Read of an absent object watches only
its deterministic epoch zero; it does not create a file or infer a remote current epoch. Same
logical target/mount/epoch reuse preserves its queue; replacement/eviction explicitly unwatches.
Subscription reconciliation shares the existing aggregate two-second send deadline; failure
does not undo a local Save or claim subscription/delivery success. Read publishes no content.

`ServerActor::studio_pending()` is a coalesced boolean scheduling hint, not a UI event or authority.
One supervised native worker per exact installed actor drives `studio_receive_begin()` through
the SAME Ready/lease/four-slot/cancellation path. The event consumer never waits for this work.
Each pass selects one queued watch round-robin, verifies current mount/channel/member/MLS before
disk work, scans the existing five-family inventory, saves the current server snapshot, then
calls the existing durable receive adapter. No locks survive into reply/event awaits or pacing.
The minimum delay between completed attempts and the next attempt is one injected-clock second;
pending false/true churn cannot bypass it. Locked/busy native custody retains queued packets.

Automatic inventory has LOCAL service rails of 1024 visited directory entries, 64 P1 records,
8 MiB aggregate authenticated record bytes and 256 KiB aggregate cold validation bytes. A
mount-local LRU of up to 65 536 entries (`MAX_ACCOUNTED_RECORDS`) memoizes every family's pure
accounting validation, with an Intents record's inventory facts, so a hit's
`EpochStorageInventoryEntry::intent_facts()` equals a fresh scan's; an inventory-issuing finish (`EpochStorageScan::finish`,
`finish_epoch_inventory_job`, `finish_epoch_storage_scan`) prunes entries for records the scan did
not find, within its own coverage. The reference-scan finish does not prune. A hit needs a
fresh bounded read/unseal, scope/filename binding, and exact complete-wrapper digest plus size;
it never reuses a complete inventory or budget. `EpochStorageScanProgress.reused_records` and
`uncached_bytes` report reuse and physical bytes charged to cold validation. Reference scans
always enumerate actual CIDs, even when footprint metadata is warm. Ordinary complete scans
(including normal Save) warm this cache; reopening the vault clears it. Explicit Read also warms
the particular verified Studio record's footprint, not unrelated histories.
An unfamiliar oversized record rejects before authentication; a changed same-size candidate
rejects above the cold rail before reconstruction. A cold selected mutable Studio source separately
refuses above 256 KiB before inventory/snapshot/restore, even with warm footprint metadata. These rails
cover the whole mounted vault, including unrelated registry records. An incomplete inventory
never authorizes a write. Scan/snapshot/ingest failure pauses background receive until successful
explicit Studio access; new traffic cannot restart it. Pre-drain failure retains the packet;
an ingest error may already have consumed it. `studio-receive-paused` carries `{server}` once on
that transition; UI should warn and offer explicit reopen/retry, not call it a settlement fault
or proof of local corruption. Authenticated missing-dependency/causal-invalid input can also pause.
The retained legacy warning is supplemented by the ordered `studio-sync-state` contract above;
the UI no longer infers a current pause from a stale legacy event after observing that contract.
The mounted store now retains at most one verified owned Studio source of at most 8 MiB encoded
input. `with_studio_source` reuses it for explicit views; an independent Index/list refresh preserves
opened art while warming only the Index footprint. `receive_studio_step_reusing` takes the unit
and freshly reads/unseals/hashes the full actual wrapper, checking physical size, exact scope,
mount, actor, current group/MLS and the newly inventoried footprint before normal typed ingest.
The 8 MiB source read is additional to the inventory scan; it is not an aggregate per-pass I/O
or resident-memory promise. The retained unit is moved, not cloned into a second slot or separately
persisted; normal transient typed-preflight drafts are unchanged. Failed
ingest/write/flush drops it; successful unchanged flush keeps the previous physical stamp and
changed writes stamp exactly the successful encoded bytes. Explicit views may cold-load changed
records; automatic receive never falls back to a large cold restore. Remount starts cold.
Small other-target packets do not evict opened art. This is not 16 warm source slots, a new
storage owner, or automatic checkpoint installation.
The existing document/wire caps and manual Save are unchanged. Cold dense sources remain costly.
These are work bounds, not a latency guarantee; fresh typed preflight and snapshot serialization
still run per packet. No pixels are fetched, no delivery ack
is emitted and no intent is retired. Existing event backpressure can still stall the actor.

### Studio operation exchange (gate 3, cooperative Index/art adapter)

`catcoms_app::studio_exchange` extends the saved sources above with explicit transport calls:

- `watch_studio_epoch(store, server, target) -> ServerStudioWatch` loads a checked concrete
  source, or chooses deterministic epoch zero only on actual absence. It validates the current
  channel/local member and binds full logical target, physical vault mount, numeric server,
  sync incarnation and watch generation. It writes no source and performs no discovery.
- `flush_studio_subscriptions()` uses the existing cancel-safe routing-topic reconciler.
  `unwatch_studio_epoch(&watch)` immediately revokes that exact generation and queued bytes;
  asynchronous unsubscription follows. Dropping the watch alone does not unsubscribe. A stale
  mount's handle may revoke itself, never a newer replacement.
- `receive_studio_step(store, watch, budget) -> Option<StudioReceived>` consumes at most one
  authenticated packet and returns `Admission` plus `EpochStudioState` only after accounted
  `ingest_studio_epoch` persistence. `Accepted`, `Duplicate`, `Quarantined` and
  `RejectedQuarantineFull` retain their existing meanings. Queueing is not admission; quarantine
  is not a timeline edit. Missing dependencies, bad channel roots and storage errors emit no ack.
- `send_saved_studio_once(store, server, target, expected_doc_id, operation, budget)` requires
  an exact OWN full DomainOp already in the saved source. It cannot create an edit, accept an
  unsaved nonce/body, or send another member's operation. Existing exact retry checks Open and
  current membership, flushes intent/source, and reseals for current MLS/routing before the
  existing one-shot transport attempt. Submitted is local driver admission, not delivery. No
  result, cancellation or refusal retires the intent or queues ciphertext for later retry.

The low-level sync `StudioWatch`/publish seam is trusted-local, not a UI capability. There is one
slot per `(type, logical key)`, at most 16 watches; a conflicting channel binding for one object
replaces the slot and revokes old traffic rather than creating another logical document. All
Studio-tagged gossip is intercepted before legacy document ingestion, even unwatched/malformed
traffic. No legacy delivery receipt, accepted counter or catch-up fallback is earned.

The Studio inbox holds at most 16 copied sealed packets, each at most 256 KiB + 78 envelope
bytes. Its separate aggregate pre-authentication allowance is 50/s, burst 200; post-authentication
debt is 10/s, burst 50 per full author/type/logical key with at most 4096 rows. Only fully refilled
rows can be removed. Rewatch, channel rebinding and epoch rotation do not refund debt. These
fixed allowances are additional to the existing registry inbox, not a shared fairness promise.
Current full local/author membership and MLS are checked at enqueue and again before drain;
grandfather routing topics do not authorize old-MLS ciphertext. Signature/body checks do not
prove the frame root's channel: the existing typed durable gate does that before source creation.

These remain **cooperative backend calls**; the native runtime above now drives initial send
and bounded recent-target receive through them.
Callers must retain exclusive Server/store plus native persistence/UI/incarnation custody across
the send await. Source restoration/persistence is synchronous and not latency-qualified;
larger-vault automatic service still requires safe inventory/source reuse and measured evidence.
Rotation requires a new
checked watch; receipt/seed discovery and checkpoint installation are not supplied by these calls.
Dropped traffic needs explicit saved-op retry or future catch-up. No pixels are auto-fetched and no
receipt or settlement event is produced. The native
Save result stays `publication: "local"`; UI adapters and canonical rendering remain user-owned.

### Studio operation pages and automatic same-epoch catch-up (gate 3)

`catcoms_replication::studio::catchup::StudioPageProvider` is a thin typed wrapper over the
existing registry page engine, not a second continuation algorithm. `StudioFrontier`,
`StudioPageRequest`, `StudioOpPage`, `StudioPageCursor` and `StudioPageOutcome` alias its shared
framing/outcomes. `StudioEpoch::catchup_frontier()` returns accepted heads and verified seed;
more than 64 heads becomes [] rather than truncating branches. `page(&StudioEpoch, group,
device, request, rng)` reads only accepted typed history and reseals current-author operations
under current MLS. It mutates no source or receipt and transfers no seed/vault snapshot.

Studio's cursor MAC uses `catcoms/studio-page-cursor/v1`, length-framed group/logical-key/provider/
requester, actual u16 document tag, length-framed 16-byte channel, then the existing concrete-id,
initial-heads/seed and payload framing. Registry's domain/framing/golden bytes remain unchanged.
The shared prefix digest retains its existing domain and length-framed signed-envelope walk.
Bounds remain 64 sorted unique heads, 32 operations, 512 KiB summed `4 + SealedOp::encode().len()`,
81-byte cursor and a non-renewing ten-minute monotonic lifetime. The provider checks current full
provider/requester membership on every call. Remaining missing removed-author history produces
`HistoricalAuthorizationRequired`; a mismatched seed produces `CheckpointRequired`, never an
implicit installation. Unknown heads/wrong concrete epoch/expired cursor produce `Restart`.
Fault refuses; read-only Closing history can still be paged. Prefix completion is not currency.

`ServerStore::serve_studio_page(server, group, target, device, provider, request, rng)` checks
bounded fields, full membership, MAC and expiry before source I/O, then requires the existing
one-slot source with exact authenticated wrapper/context matching. Cold/stale/missing sources
are local preparation errors, not empty success or a cold fallback. A successful explicit Studio
view can prepare the slot; Index-refresh/art-priority and the 8-MiB encoded-input limit still apply.
This API is trusted-local: its caller authenticates requester transport identity, bounds provider
instances/rates, supplies current actor/MLS/native custody and remints the secret on runtime/mount
restart. The provider object is not a mount-bound app capability or registered network handler.

`ServerStore::ingest_studio_page(server, group, target, expected_doc_id, device, operations,
rng, budget) -> StudioPageAdmission { accepted, duplicates, frontier }` uses the same checked
owned source as live ingest, fresh five-family accounting and existing author/DAG/domain/projection
preflight for every operation. The exact target must be Open, including empty or duplicate pages;
each nonempty envelope must use the current MLS epoch. Only the whole valid page crosses one
atomic source write. Duplicate/empty pages flush existing file/parent bytes before returning.
Actually absent empty epoch zero remains absent; a source recorded as present in the storage
inventory but missing on disk fails accounting. A StudioIndex listing alone is not stored history.
The resulting frontier comes from the saved state, not the provider. Changed or previously warm
sources return to the existing one-slot policy; an unchanged cold flush need not warm that slot.
Cold admission still refuses sources above 256 KiB, with no large implicit preparation.

An invalid middle operation leaves durable bytes unchanged and discards a consumed warm unit.
An I/O error instead may leave either old bytes or the entire new page; it returns no saved-page
acknowledgement. Reconcile uncertain accounting and retry the SAME page/cursor. No operation
creates or retires an own intent. The caller must not advance its cursor on error or replace the
ORIGINAL request heads/seed with the returned frontier mid-pass; that would invalidate the MAC.

Additive request kind **23** now carries Studio pages through the **same** kind-20 Registry
pending queue, pre-auth/per-full-device/service rates and four outbound/four receive slots.
Registry kinds 20-22 and their golden bytes are unchanged. Studio's query is version 1, u16
tag (15/16), fixed 16-byte channel and object (zero for Index), then concrete u128 id and the
existing heads/seed/cursor fields. Its response domain is `catcoms/studio-page-response/v1`.
Request authentication binds the actual endpoint to the full current member identity; responses
bind that exact provider, requester, group/MLS epoch, query and endpoint. Signed envelopes and
decoded pages are bounded before typed admission. Queued requests expire after five seconds.

`Server::begin_studio_receive`, `prepare_studio_receive_step`, `complete_studio_receive_step`
and `persist_studio_receive_step` own one original frontier, cursor and retained page. Prepare
returns a non-cloneable `StudioPageAttempt`; `fetch()` owns no Server, MLS secrets or vault lease.
Connected-only cancellable transport uses a fixed ten-second attempt deadline, including queued
time, and capacity follows a submitted lower-driver request through cancellation. Completion
rechecks runtime/watch/channel/member/provider/MLS; persistence rechecks mount and current
authority. A pass has a fixed ten-minute lifetime, one-second request/write pacing, at most
20,001 pages / 20,000 operations / 16 MiB received work, and one empty-head restart fallback.
The same page survives a failed save; cursor progress follows durability only.

The existing actor/native Studio receiver drives these adapters automatically for its recent
16 watches and up to four proven connected member endpoints. One tracked network attempt and
one preparation waiter per actor leave it free to serve the other peer. Native's injected-clock
five-second idle wake permits silent reconnect/missed-last-edit repair; it adds no actor timer
arm (existing command-versus-legacy-outbox cancellation debt is unchanged). Bounded gossip/service/client turns prevent either direction from
monopolizing the receiver. Accepted durable page edits emit the existing `StudioUpdated` event.
Network/context supersession backs off for a fresh pass; real storage/admission failures retain
the existing explicit-access-only pause and `StudioReceivePaused` diagnostic.

Cold watched sources are captured under native custody with an 8-MiB encoded-input bound,
verified off-actor, then attached to the **existing sole source slot** after exact wrapper,
mount/server, actor, owner and MLS checks. Registry and Studio share four process preparation
slots, held through actual blocking-worker termination and result custody even if the waiter is
cancelled. Healthy supersession discards a result, not a sticky disk fault. The original bounded
inventory rails still apply; unrelated uncached history may require explicit access. These are
not latency or resident-heap promises.

**Automatic Index/art joining is now driven by this same receiver.** Recently accessed targets
discover a Registry checkpoint and then the current owner's Studio head/seed and open tail.
The actor/native command/event surface is unchanged. A prefix alone never establishes currency.

`ChannelSync::enable_epoch_service` is a local unlocked-lifecycle opt-in, independent of receive
watches. `reserve_epoch_service_interest` prepays one exact queued head/seed/page request using
that family's existing service bucket. Its opaque, non-cloneable token binds runtime, enable
generation, request identity, scope and fixed queue expiry. Preparation leaves the request in
its original bounded queue; cancellation cannot refund debt or capture it twice. Disabling clears
pending service authority, not rate debt. `serve_epoch_{head,seed,page}_interest` reuses the same
authenticated responders, owner-proof checks and completion barriers without charging twice.
Neither source lookup nor background preparation creates/retargets a user's receive watch.

The existing idle worker can prepare unopened saved keys. Registry preparation reuses its owned
page provider and warms only the existing exact-wrapper inventory metadata LRU; no second graph
or accounting owner is added. Installed Registry graphs release their process permit at a fixed
30-second local deadline. Owner snapshot persistence runs once per mount/MLS observation and
retries failures every 30 seconds, independent of incoming queries. Discovery copies the original
Studio watch generation and discards late work after supersession/channel removal. A saved
Closing source re-enters discovery after ordinary Read on restart; expired proof reacquisition
requires no additional action. A large local Registry is prepared for accounting, but adoption
of that large bucket and automatic Registry operation-tail replay remain Gate 4. Its checkpoint
is not labelled a current pointer projection. Unrelated cold inventory retains the existing rail.

### Studio checkpoint discovery and installation (cooperative, kinds 24/25)

`CheckpointTarget::{Registry(bucket), Studio(target)}` extends the existing head/seed engine,
not its finality model. Registry kind 21/22 wire bytes and signature domains are unchanged.
Studio uses kind 24 (`catcoms/studio-head-response/v1`) and kind 25
(`catcoms/studio-seed-response/v1`). Its head query is `v:u8=1, type:u16=15|16,
channel:bytes16, object:bytes16, nonce:bytes16` (63 bytes); its seed query replaces nonce with
`concrete_id:u128, expected_change_hash:bytes32` (95 bytes). Bytes are u32-length framed,
integers big-endian, and Index object bytes must all be zero. Both queries retain the 256-byte
pre-parse inner cap and authenticated outer framing; replies reuse the bounded Registry answer
envelopes. Seed AEAD uses the actual Studio type and concrete epoch, not DocRegistry. Exact
Automerge hash verification precedes decoding; typed validation then checks root and channel.

`Server::prepare_checkpoint_discovery` captures target, mount and numeric server; its returned
`CheckpointDiscoveryAttempt::fetch` holds no Server or vault. `complete_checkpoint_discovery`
checks the same mount/server/channel plus sync's runtime, MLS, full identities, proven endpoint,
deadline and newest prepared attempt. Only an actual fresh current-owner proof yields the opaque
`ServerCheckpointFetch`; `Hint` is never an installation or seed-fetch grant. Unknown requester
tenure can be learned from the verified owner's proof, but unknown provider tenure cannot mint
an owner snapshot. A later failed/hint request does not revoke an already verified selection;
preparing a later same-target attempt does revoke the older in-flight completion. Another valid
owner selection revokes the old seed handle even when the receipt hash is equal.

`prepare_checkpoint_seed_fetch` / `complete_checkpoint_seed_fetch` similarly detach expected-hash
I/O, with immutable selection and attempt identities. All these detached calls are connected-only;
the existing cooperative Registry request wrappers now also use that narrower policy instead of
implicitly dialing a previously proven endpoint. Current-member proof is still required BEFORE
disclosing any logical key. Four head-outbound, four seed-outbound and four retained seed slots
are shared across Registry and Studio. Unpolled jobs, completed results and cancelled lower-driver
streams keep their slots. Seed handles retain the original 60-second lifetime, three attempts and
one-second spacing; each request has a fixed ten-second deadline starting at preparation. Weak
generation maps are reaped on preparation/selection so arbitrary Studio keys cannot grow them
forever. The same pending queues and per-identity/global debt are reused, with at most sixteen
Studio logical head/seed registrations in addition to the 256 fixed Registry buckets.

`watch_studio_checkpoint` registers head/seed service without changing the concrete receive watch.
`serve_studio_head_step` reads only the sole prepared, authenticated, inventory-matched Studio
source, checks the pending-preferred owner journal, flushes the source and re-saves the exact
journal decision before signing. The reusable `ServerOwnerSnapshot` must already have been
prepared by local persistence work. It is never created by a remote query. Only checked reply
handoff completes publication; a later write failure cannot retract the reply and exact retry
republishes the same receipt. Missing indexed/corrupt/faulted state refuses; real absent state
can return a hint with no receipt, never an authoritative empty document. Cold service refuses
before body allocation and requires separate preparation, not per-request history rebuilding.
`serve_studio_seed_step` serves only the installed opening's exact seed, even during Closing;
a selected newer receipt is not evidence that its successor seed exists.

`install_studio_seed_step` accepts only that private current selection under exclusive runtime
and vault custody. It uses the existing five-family `EpochStudioBudget` and returns the same
`Installed`, `AlreadyInstalled`, `AwaitingSeed`, `RecoveryPending`, `Fault` and `Stale` outcomes
as Registry. Full source Closing/Fault is saved first, typed whole-version recovery second,
separate successor last. No intent retires on adoption. Source-only crashes, failed writes and
third-snapshot warnings resume safely; exact installed retries preserve later edits. Studio
adoption uses restart version 2 while ordinary Studio version 1 remains unchanged. Registry's
4,096-epoch lineage ceiling applies only to Registry, not to Studio restart verification.
The caller retains the returned source, replaces its concrete watch only after durable success,
then pages the open tail. No actor/native scheduler or UI command is added by these adapters.

### Creative blob seam (C0c, independent of Studio/P1 metadata)

- Native `publish_pix({server, bytesB64}) -> {cid, bytes}` calls
  `ServerActor::publish_pix` / `Server::publish_pix`. Rust validates PIX1 (64 KiB encoded cap),
  then `ChannelSync::publish_blob_bounded` stages, verifies, promotes and flushes before returning
  the actual BLAKE3 address of the PIX bytes. This does **not** publish a Studio/file/chat record.
  The caller publishes references only after success. A promoted orphan may remain after failure;
  failures must not delete a held CID that another reference could use. Filesystem blobs are
  file-synced, plus containing directories on Unix, matching the existing vault platform seam;
  this is not a new cross-platform sudden-power-loss guarantee. Unix blob-directory creation
  also flushes ancestor entries, including on a retry after failed creation. `publish_pix` refuses
  a process-local memory store (including the production disk-attachment fallback).
- Native `request_blob_bounded({server, cid, maxBytes}) -> {bytes_b64, bytes} | null` calls the
  same-named actor/Server/sync methods. CID syntax is exactly 64 lowercase hex digits; `maxBytes`
  is an integer in 0..9 MiB, normally the reference's declared byte length. Local reads check the
  opened file's size before allocation (sealed frame overhead is 40 bytes). One selected peer is
  asked if missing/corrupt; signed response framing, declared limit, current membership,
  request-bound signature and CID all validate before storage. Refusals have no provider fallback.
  Null is unavailable, errors reject. **Consumers must also require exact byte equality and decode
  their format before rendering.** The transport still buffers its existing capped response;
  the caller-specific network bound is post-transport, before blob body copy/hash/storage.
- Both commands reuse the four native inline-download slots, lock cancellation and transport
  accounting keepalives. Response conversion rechecks unlock generation and server incarnation.
  Neither command triggers passive fetches, installs a UI cache, emits Studio updates, pins content,
  defines expiry or provides aggregate storage admission. Those remain separate integration work.
- `BlobStore::get_bounded(cid, max_bytes)` and `promote_staged_bounded(cid, max_bytes)` are required
  store methods, not default fallbacks to unbounded reads. Ordinary fetched-blob `put` dedup also
  checks an existing file using the incoming length. Legacy unbounded reads/promotions remain for
  existing consumers; callers needing declared-size protection must use the bounded seam.

```rust
pub struct Cid([u8;32]);  of(bytes)->Self; from_bytes/as_bytes/to_hex/from_hex;   // BLAKE3 over CIPHERTEXT
pub struct FileRef { plaintext_cid, ciphertext_cid, wrapped_key:SealedBlob, size, mime }  encode()/decode();
pub fn seal_file(plaintext, mime, wrap_key:&[u8;32], rng) -> Result<(FileRef, Vec<u8>)>;   // per-file content key + wrap nonce
pub fn open_file(stored:&[u8], &FileRef, wrap_key:&[u8;32]) -> Result<Vec<u8>>;

pub enum Expiry { Never, After(u64) }   pub enum BlobKind { InlineMedia, File }   pub struct ServerId(Vec<u8>);
pub struct ExpiryPolicy;  with_global(ms); set_server(ServerId, ms); set_file(Cid, Expiry); effective(&Cid,&ServerId)->Expiry;
pub struct RetentionIndex;  new(ExpiryPolicy);  insert(cid, server, size, kind, now, rng);  touch/set_pinned/get;
  deadline(&Cid)->Option<u64>; is_expired(&Cid, now); blob_state(&store,&oracle,&Cid)->BlobState;
  gc(&mut store, &oracle, now, min_holders) -> Result<GcReport>;       // decorrelated + holder-probed
  clear_older_than(&mut store, &oracle, age, now, min_holders, force) -> Result<GcReport>;
  rehydrate(&mut store, &Cid, bytes) -> Result<()>;
pub enum BlobState { Available, EvictedRefetchable, MissingNoHolder, Unknown }
```

---

## 6. Channel sync (the integration layer)  *(catcoms-sync)*

```rust
pub struct ChannelSync<T: MeshTransport, R: CryptoRngCore>;
  new(transport:T, group:ServerGroup, device:MlsDevice, rng:R, clock:Box<dyn Clock + Send>) -> Self;  // founder
  new_joined(transport, group, device, rng, clock, routing:RoutingState) -> Self;  // a JOINER: adopts the transferred routing state (6e-3d-2a)
  set_config(SyncConfig);                                  // override recovery/key-window bounds
  async subscribe_control() -> Result<()>;                 // receive membership commits (member-only topic)
  epoch() -> u64;   routing_label() -> u64;   stats() -> SyncStats;
  membership_chain_gap() -> Option<MembershipChainGap>;    // a chain no reached source could complete for us
  // `None` is the ordinary answer and asserts nothing: a node that has spoken to nobody reports
  // exactly what an up-to-date one does. The record is discarded on read once the epoch has moved,
  // so a repair through ANY route retires it without that route having to know this state exists.
  rendezvous_namespaces(rz_peer:&[u8]) -> Vec<String>;     // blinded namespaces to register/discover under (current + grandfathered)
  mint_invite(nonce:[u8;16], expires_at_ms, bootstrap) -> Result<InviteToken>;
  mint_invite_with_rendezvous(nonce, expires_at_ms, bootstrap, rendezvous:Vec<String>) -> Result<InviteToken>;  // 6e-3d-9
  async open_channel(DocType, doc_id) -> Result<()>;       // create doc + subscribe its ns_secret_L-keyed topic
  document_versions() -> impl Iterator<Item = ((DocType, u128), u64)>; // raw open-document op counts for snapshot invalidation
  async post(DocType, doc_id, FnOnce(&mut AutoCommit)->Result<(),AutomergeError>) -> Result<()>;  // edit, then gossip; Ok once the EDIT applied
  async run_once() -> Result<bool>;                        // drain outbox + recovery + sub-resync; then handle ONE event
  async request_catchup(peer:PeerId, DocType, doc_id) -> Result<usize>;        // incremental where possible; see KIND_CATCHUP_SINCE
  async request_commit_catchup(peer:PeerId, from_epoch:u64) -> Result<usize>;  // missed-commit recovery (ordered replay, SIGNED response)
  // 6e-3d-6 pre-dial member tag (keyed by ns_secret_L): a discoverer rejects a Sybil/forged record before dialing.
  membership_tag(rz_peer:&[u8], slot:u64, peer_id:&[u8], seq:u64) -> Option<[u8;16]>;
  verify_membership_tag(rz_peer:&[u8], namespace:&str, peer_id:&[u8], seq:u64, tag:&[u8;16]) -> bool;
  // 6e-3d-7 member PEX: members supply each other dialable, self-signed peer records.
  publish_self_record(addresses:Vec<String>, seq:u64) -> Result<()>;  ingest_peer_record(PeerDescriptor) -> bool;
  async request_pex(peer:PeerId) -> Result<usize>;  known_peer_records() -> Vec<PeerDescriptor>;  peer_record(&DeviceId) -> Option<&PeerDescriptor>;
  async request_pex_connected(peer:PeerId) -> Result<usize>; // same verification; never implicitly redial a temporary admission contact
  schedule_reconciliation() -> usize; // paced bounded sweep; owned run_once timer retries quiet docs every 30s; preserves pending cursors/cooldowns
  // Cross-session redial: newest roster-checked cached records are policy-ranked. Equal address
  // epochs retry with bounded monotonic exponential backoff+jitter; a newer signed seq or a live
  // connect/disconnect lifecycle resets the delay. Old public IPs are not unioned indefinitely.
  set_endpoint_dial_scheduler(EndpointDialScheduler); // inject one process-shared final dial gate
  set_local_reconnect_routes(Vec<(PeerId,String)>);    // sealed desktop hints; direct literal IP only, transient in ChannelSync
  async dial_local_reconnect_routes() -> usize;        // exact current roster claim + shared scheduler rechecked before dial
  mint_member_recovery_code(Vec<String>) -> Result<MemberRecoveryCode>; // current member signs <=4 current direct listener routes
  verify_member_recovery_code(&str) -> Result<MemberRecoveryVerified>; // pure group/member/time/exact-device-peer/address validation
  async apply_member_recovery_code(&str) -> Result<MemberRecoveryApplied>; // verifies group/member/time/peer binding, then scheduler-charged dial
  cache_known_records() -> usize;  async dial_cached_peers() -> usize;
  async drive_mesh_repair() -> usize;               // one bounded target: ≤2 connected-only probes, optional reciprocal request
  async drive_pending_reciprocal() -> usize;        // target-side exact-descriptor direct batch submission
  async manual_fallback_redial() -> ManualRedialOutcome; // anti-click cooldown; preserves policy/process scheduler
  async drive_discovery();                          // periodic discovery + TTL-aware registration renewal
  async next_postjoin_discovery_event() -> Option<PostJoinDiscoveryEvent>;
  note_rendezvous_registered(RendezvousRegistration) -> bool;
  track_delivery_target(DocType, doc_id, ChangeHash); // bounded exact targets eligible for an explicit receipt
  peers_with_changes(DocType, doc_id, &[ChangeHash]) -> Vec<Vec<String>>; // causal authors union authenticated receipts
  authorize_join_helper(joiner:PeerId, invite_nonce:[u8;16], inviter_device:DeviceId,
                        target:PeerId, expires_at_ms:u64) -> bool;
  doc(DocType, doc_id) -> Option<&EncryptedDoc>;  local_peer() -> PeerId;  transport() -> &T;  // transport(): the discovery/dial layer above ChannelSync

// 6e-3d-9 free fn: the pre-join rendezvous namespace, derivable from the invite ALONE
// (BLAKE3-keyed off derive_key(invite_nonce), bound to group + rz_peer); so a joiner
// discovers the inviter with no group secret and no hard-coded address.
pub fn join_namespace(group_id:&[u8], invite_nonce:&[u8;16], rz_peer:&[u8]) -> String;
// A member's self-signed, dialable peer record (PEX entry / discovery candidate). Every address
// must be canonical, public-IP based, and terminate in the libp2p id whose Phase-0 hash is peer_id.
pub struct PeerDescriptor { pub device_pubkey:Vec<u8>, pub peer_id:[u8;32], pub addresses:Vec<String>, pub seq:u64, pub signature:[u8;64] }
  verify_self() -> bool;

// Bounds (all hard caps; Default suits a desktop node). past:8, commit_log:256,
// pending:256, gap:1024, peers:64, catchup_queue:256, outbox:256, committer_rank:0, stage_window:250.
pub struct SyncConfig { max_past_epochs:u64, max_commit_log:usize, max_pending_commits:usize,
                        max_commit_gap:u64, max_known_peers:usize, max_catchup_queue:usize, max_outbox:usize,
                        // 0 = strict single-committer (the synchronous fast path); >=1 admits concurrent
                        // committers within that many leaf ranks and enables staged fork resolution.
                        max_committer_rank:u32,
                        // Contest window (ms, injected clock) before adopting the lowest-`commit_id`
                        // same-epoch commit. Only read when max_committer_rank >= 1.
                        stage_decision_window_ms:u64 }
pub struct SyncStats { commits_applied, commits_buffered, commits_served, commit_catchups_requested,
                       commit_records_refused /* signed records whose bytes were not this epoch's commit */,
                       commit_chain_gaps_observed /* once per epoch stuck at, not per exchange */,
                       ops_ingested, ops_recovered_past_epoch, ops_dropped_future_epoch, ops_dropped_old_epoch,
                       doc_catchups_requested, requests_rejected,
                       forks_resolved, forks_lost /*our staged commit lost the tie-break*/,
                       forks_too_deep /*base-fingerprint mismatch*/ : u64,
                       /* gauges: */ past_keys_retained, pending_commits, commit_log_len,
                       known_peers /*untrusted candidates*/, member_peers /*proven members*/ : usize }

// The membership chain this node cannot complete: it has missed more removals than any reached
// peer still retains, so it is connected, in the roster, and permanently unable to converge.
// Evidence from the sources actually asked, never a claim about the group; `lowest_available`
// keeps the BEST (lowest) offer seen at this epoch, because a shorter gap is a better chance of
// repair. Detectability only: nothing recovers from it yet. See MESSAGE-FLOW section 8, P0.
pub struct MembershipChainGap { current_epoch:u64, lowest_available:u64, observed_at_ms:u64 }
  missing_commits() -> u64;   // lowest_available.saturating_sub(current_epoch)

// RoutingState: the routing label L + retained ns_secret_L history, transferred to a
// joiner in the join response (sealed, signature-bound). Opaque; pass to new_joined.
pub struct RoutingState;

pub async fn request_join<T: MeshTransport>(transport:&T, inviter:PeerId, device:&MlsDevice, invite:&InviteToken)
    -> Result<(ServerGroup, RoutingState), SyncError>;  // join over the wire; authenticates the inviter (binds the sealed routing transfer) + rechecks group_id
pub async fn request_join_from_reply<T: MeshTransport>(transport:&T, first_contact:PeerId, inviter:PeerId,
    device:&MlsDevice, invite:&InviteToken, reply_joiner_nonce:[u8;16], reply_joiner_peer:&[u8],
    clock:&dyn Clock, expires_at_ms:u64)
    -> Result<(ServerGroup, RoutingState, PeerId), SyncError>;  // proves each contact before disclosing the bearer invite; ignores hostile contacts until an inviter-signed Welcome arrives
pub async fn request_join_from_switchboards<T: MeshTransport>(transport:&T, first_contact:PeerId,
    allowed_contacts:&[(PeerId,u64)], inviter:PeerId, device:&MlsDevice, invite:&InviteToken,
    signed_join_plan:&[u8], clock:&dyn Clock)
    -> Result<(ServerGroup, RoutingState, PeerId), SyncError>;

// Additive standing-assistance wire types. PeerDescriptor v1 remains byte-for-byte strict.
pub struct SwitchboardOffer { group_id, device_pubkey, peer_id, addresses, seq, expires_at_ms, signature }
pub struct SwitchboardRoute { offer:SwitchboardOffer }
pub struct InviteJoinPlan { invite:InviteToken, inviter_peer, switchboards, signature }
// The desktop labels the outer envelope `mewtual-invite-v3:`. New clients accept both that form
// and plain invite hex; old strict readers reject v3 rather than silently confusing helpers with
// the inviter. Each route retains the helper's own signed two-minute offer under the inviter's
// outer endorsement, so the inviter cannot replace its addresses or extend consent. A helper
// requires local opt-in plus a live exact inviter peer record, checks both signatures and the
// deadline, forwards only KIND_JOIN/KIND_WELCOME, and applies the resulting Add before returning
// the inviter-signed Welcome.
```

**Recovery internals (private to `catcoms-sync`, for orientation):** `commit_log`
(VecDeque, served to peers) · `pending_commits` (BTreeMap, out-of-order buffer,
ordered replay when the gap fills) · `past_keys` (BTreeMap `(DocType,doc_id,epoch)`
→ `Zeroizing<[u8;32]>`, captured by `snapshot_epoch_keys` *before* each advance) ·
`routing_secrets` (BTreeMap `L → Zeroizing<[u8;32]>`, `{L-2,L-1,L}`, the source of the
blinded topics + namespaces) · **two-pool peers:** `known_peers` (untrusted candidates)
vs `member_peers` (promoted via a verifying *signed* catch-up; preferred). Each transient
`member_peers` entry retains the roster `DeviceId` that signed its request-bound response, so an
MLS removal invalidates the departed signer's proof without discarding unaffected live peers ·
`catchup_queue`.

---

## 6b. Discovery & eclipse-resistance  *(catcoms-discovery; pure, no I/O, no ambient time/RNG)*

```rust
// The ONLY thing that decides what to dial; the net Actor never auto-dials. Ranks
// candidates into a bounded dial plan and consumes a Clock-paced, RNG-jittered budget.
pub struct DiscoveryPolicy;  new() / with_config(PolicyConfig);  remaining_budget()->u32;
  plan(candidates:Vec<Candidate>, roster_size:usize, &dyn Clock, &mut impl CryptoRngCore) -> Vec<PlannedDial>;
  // ranking: tag-verified member > multi-rendezvous corroboration > cache > raw junk (never dropped);
  // ≤1 trust root/rendezvous; round-robin interleave; roster clamp; seq-freshness (drop stale/replayed).
pub enum Source { Rendezvous(PeerKey), Pex(PeerKey), Cache }   pub type PeerKey = Vec<u8>;
pub enum FreshnessPrincipal { Device(PeerKey), Transport(PeerKey) }
pub struct Candidate { peer:PeerKey /*canonical transport merge/dial key*/, addresses:Vec<String>,
                       source:Source, freshness:FreshnessPrincipal, seq:u64, tag_verified:bool }
// `seq` is compared only within its verified signer domain: device-signed PeerDescriptor cache
// rows use Device(device id); transport-signed rendezvous PeerRecords use Transport(peer id).
pub struct PlannedDial { peer:PeerKey, addresses:Vec<String> }
pub struct PolicyConfig { dial_budget, window_ms, jitter_ms, roster_headroom, min_dial_slots, max_addresses, max_tracked_peers }

// Advisory eclipse warning; NEVER gates messaging or a Remove (it has no gate path).
pub struct EclipseDetector;  new(EclipseConfig);  level()->EclipseLevel;  observe(EclipseObservation, &dyn Clock)->EclipseLevel;
pub enum EclipseLevel { Ok, Caution }
pub struct EclipseObservation { roster_size /*R*/, reachable_devices /*D, incl self*/, trust_roots /*S*/ : usize }
pub struct EclipseConfig { roster_floor, min_reach:f64, min_sources, grace_ms, clear_ms }  // suspect = R>floor && (D-1)/(R-1)<min_reach && S<min_sources, hysteretic

// Cross-session cache of proven members (first-contact eclipse). SQLCipher backing deferred.
pub struct AddressCache;  new(CacheConfig);  insert(CachedPeer, &mut impl CryptoRngCore);  get(&PeerKey)->Option<&CachedPeer>;  candidates()->Vec<CachedPeer>;
  to_bytes(&[u8;32])->Vec<u8>;  from_bytes(&[u8], &[u8;32], CacheConfig)->Result<Self,CacheError>;  // BLAKE3 keyed tag → tamper-detected (constant-time) on load
pub struct CachedPeer { peer:PeerKey /*device-id storage key; not Candidate.peer*/, addresses:Vec<String>, seq:u64, record:Vec<u8> }
```

---

## 7. Wire formats & protocol kinds (the on-wire schema)

All multi-byte ints big-endian; all variable fields length-prefixed (`catcoms-wire`).

- **Routing-keyed derivations** (6e-3d): every gossip topic + rendezvous string is now
  `BLAKE3_keyed(ns_secret_L, …)` over a **canonical length-prefixed** preimage (so an
  invite-holding non-member can't compute them; they rotate on member **removal** via the
  label `L`). Channel topic: `keyed(ns_secret_L, "catcoms/topic/v2" ‖ group_id ‖ u64 slot ‖ u16 type ‖ u128 id)`.
  Control topic: `keyed(ns_secret_L, "catcoms/control/v3" ‖ group_id ‖ u64 slot)`.
  Rendezvous namespace: `"catcoms1-" ‖ hex(keyed(ns_secret_L, "…/rendezvous/ns/v1" ‖ group_id ‖ slot ‖ rz_peer)[..20])`.
  Pre-dial **membership tag**: `keyed(ns_secret_L, "catcoms/rz-tag/v1" ‖ group_id ‖ slot ‖ rz_peer ‖ peer_id ‖ u64 seq)[..16]`.
  Pre-join **`join_ns`**: `"catcoms1-" ‖ hex(keyed(derive_key("…/join-rz/hkdf/v1", invite_nonce), "catcoms/join-rz/v1" ‖ group_id ‖ rz_peer)[..20])`.
- **`SealedOp`** (gossip payload): `u16 doc_type ‖ u128 doc_id ‖ u64 epoch ‖ bytes nonce(24) ‖ bytes ciphertext`.
  Ciphertext = XChaCha20-Poly1305 of the encoded `SignedOp` under `channel_secret(doc,epoch)`.
  - **The edit is the acceptance point, not the broadcast.** Everything that can legitimately
    refuse a `post` happens before the edit is applied: an unopened document, a missing routing
    secret, a sealing or automerge failure. Past that the operation exists with a stable change
    hash in a document this process will serve and persist, so a refused *publication* is a
    delivery still owed rather than a failed post; it is queued in the same bounded `outbox` as a
    membership commit and retried on the next tick. Reporting it as an error told every caller
    above that nothing had happened while something had: the app layer skipped delivery tracking,
    the actor skipped its UI delta and the desktop skipped its save, while the message sat in the
    channel, so retyping it minted a second copy under a new id and both surfaced later. After
    the transport's own classification (see `MeshService`), the only publication failure that
    still reaches this layer is the command channel being closed, i.e. a send racing shutdown.
- **`CommitRecord`** (control payload): `bytes group_id ‖ u64 commit_epoch ‖ bytes committer_device(32) ‖ bytes mls_commit ‖ bytes base_auth(32) ‖ bytes committer_sig(64)`.
- **Request/response** (`ProtocolId("/catcoms/rr/1")`): first payload byte = **kind**:
  - `0` KIND_CATCHUP; **authed** body wrapping `u16 doc_type ‖ u128 doc_id`; response = op bundle,
    bare, with **no marker byte in front of it**. This is the shape every build understands, and
    it is frozen: it predates `KIND_CATCHUP_SINCE` and is the only catch-up a peer built before
    that kind existed can ask for or parse. It carries no way to say "there is more", so it is
    capped at the 16 MiB response ceiling rather than at the paging chunk: a peer that cannot be
    told to page has nothing that re-asks after a short answer, and its only route back would be
    the next gossiped op whose dependencies it lacks. Because of that ceiling it gets its own
    deadline, `FULL_CATCHUP_REQUEST_MS`, sized to the same ~1 Mb/s floor the chunk budget leaves;
    `CATCHUP_REQUEST_MS` applied to a legal maximum response would demand roughly 67 Mb/s. Two
    current peers never spend that deadline on each other, because this request is only reached
    when the paged one came back empty or with a marker we do not know.
  - `19` KIND_CATCHUP_SINCE; **authed** body wrapping `u16 doc_type ‖ u128 doc_id ‖ u32 count(≤512) ‖
    32-byte change hashes ‖ [u8 1 ‖ bytes continuation(0 or 20)]`; response = `[marker] ‖ op bundle`,
    or `[marker] ‖ 20-byte cursor ‖ op bundle` for marker `4`. It carries only the ops behind the
    server's frontier and not behind the hashes named. The hashes are the requester's automerge heads **plus
    their immediate ancestors** (`EncryptedDoc::sync_frontier`): a member that wrote while it could
    not reach anyone has a head nobody else has seen, and a peer that cannot see a hash can subtract
    nothing behind it, so naming the parents keeps the exchange incremental. Sound because holding a
    change means holding its dependencies, so anything causally behind a named hash is already held.
    A hash the server does not know selects nothing. Members-only on exactly the same terms as
    `KIND_CATCHUP`. `MAX_CATCHUP_SINCE_HEADS` is **512**, and the decoder refuses a larger claimed
    count before allocating for it; 512 hashes frame to about 18 KiB against a 64 KiB request bound,
    and the serving-side subtraction visits each change once, so it is `O(document)` from any
    number of heads.
  - **The `KIND_CATCHUP_SINCE` continuation field is trailing and OPTIONAL**, and that is the whole
    of its compatibility story. `encode_catchup_since_req(doc_type, doc_id, heads, cursor)` appends
    a `1` tag and then either 20 bytes or nothing; `decode_catchup_since_req` returns
    `Option<Option<CatchupCursor>>`, where `None` is a build that predates paging (a legal frame,
    answered exactly as it always was), `Some(None)` is a paging-capable requester starting a fresh
    walk, and `Some(Some(_))` is one continuing an existing walk. The absent cursor is deliberately
    not encoded as twenty zero bytes: that would travel as a real position zero under a provider
    stamp nobody minted.
  - **The cursor** is `CATCHUP_CURSOR_BYTES` = 20: `provider(16) ‖ position(4, big-endian)`. It is a
    position in the **serving** node's append-only log, opaque to the requester and meaningful only
    to the node that minted it. `provider` is that node's per-runtime id, so a cursor replayed to a
    different peer, or to the same peer after a restart, is recognised as foreign and the walk
    restarts at zero rather than skipping history. It is deliberately **not** authenticated: a
    forged position can only make a server skip operations the forger then does not receive. The
    requester holds one cursor per `(doc_type, doc_id, peer)` and sends only that peer's own, which
    is the half of the fence it owns.
  - **The authenticated request binds the transport peer it is sent from**, for
    `KIND_CATCHUP_SINCE` and **only** for it. The requester's own peer id goes into the request
    transcript, and the server rebuilds it from where the bytes actually arrived, so a request
    relayed verbatim by a third endpoint fails to verify rather than being answered on that
    endpoint's behalf. Without it, an endpoint could forward a member's live request to a real
    member, collect the answer signed against it, and present that answer as evidence about
    itself.
    A transcript is what a signature is over, so adding a field to one changes what an older build
    computes: `KIND_PEX` and `KIND_COMMIT_CATCHUP` exist on the released build and keep signing
    exactly what it signs, or a mixed pair fails in both directions — and a commit catch-up that
    stops verifying is a member stuck at an old epoch, unable to open anything sealed under the
    new one. They instead stop being a way to *prove* anything about a transport peer: a proof from
    them is recorded as unbound (see `ProvenMemberPeer::bound`). An unbound proof may **prefer** a
    source and nothing else: it cannot be an obligation a document's search waits on, cannot let an
    unsigned empty legacy answer discharge one, and cannot displace a binding proved at both ends
    on either axis (the same device from another peer, or another device at the same peer). A
    refusal is decided before anything is touched, so a claim that will be refused cannot clear the
    state it was going to replace on the way to being refused; an accepted replacement carries the
    displaced identity's continuation claim with it rather than leaving one naming an endpoint the
    member no longer answers at. Reciprocal forwarding is excluded from binding for a different
    reason: it relays on somebody's behalf by design.
    **Not yet gated on `bound`:** `proven_member_path`, `has_proven_connected_member_peer` and the
    reconnect sweep still accept an unbound proof, as they did before this work. PEX is how most
    peers become proven at all, so requiring a bound proof there would leave a node with no member
    path until a document catch-up happened; tightening it is its own change with its own behaviour
    to re-establish, and is tracked with the periodic anti-entropy work.
  - **The `KIND_CATCHUP_SINCE` response is responder-signed**, like commit catch-up, PEX and blob
    fetch: `bytes responder_pubkey ‖ bytes signature(64) ‖ bytes answer`, where `answer` is
    `[marker] ‖ op bundle` and the signature covers a transcript under
    `catcoms/doc-catchup-resp/v1` binding the group id, the **requester's** key, the **responder's
    transport peer**, and the request's timestamp, nonce and epoch. The requester rebuilds the
    responder peer from the one it actually contacted, so an answer cannot be attributed to an
    endpoint other than the one that produced it. The bundle inside is capped at
    `MAX_SIGNED_CATCHUP_BUNDLE`, the response ceiling less the envelope, because the ceiling
    limits the frame that leaves the node rather than the bundle within it: sizing the bundle to
    the whole ceiling produced answers that were legal to build and impossible to send. The requester rejects an answer whose signer is not a current
    roster member, or whose signature does not verify against the request it actually sent. Sealed
    operations authenticate their own authors, but an **empty** bundle carries no such proof and
    the marker in front of it is durable control state: it can end a search, open a claim on a
    document, or push the requester between sources. Catch-up sources are deliberately drawn from
    untrusted candidates as well as proven members, so that state carries membership proof of its
    own. An empty response is the one reply that needs none, because it asserts nothing.
  - **`KIND_CATCHUP_SINCE` response markers**, which are a continuation signal and not a version:
    - `1` `CATCHUP_SINCE_UNDERSTOOD`: this bundle is everything the server was holding for you.
    - `2` `CATCHUP_SINCE_MORE`: the bundle was cut to the budget and unsent ops remain; ask again.
      This is the answer a request that carried **no** continuation field gets, and the requester
      it is aimed at recomputes its difference from its frontier every round, so this marker can
      legitimately repeat forever. That is the shape `MAX_NONPROGRESSING_CATCHUP_ROUNDS` exists for.
    - `4` `CATCHUP_SINCE_PAGE`: as `2`, and the answer begins with the 20-byte cursor naming where
      in **this** server's log to resume. Sent **only** to a request that carried the continuation
      field, so a build that predates paging can never receive one; that is what makes both halves
      of the change additive on the wire. The requester stores the cursor against
      `(doc_type, doc_id, peer)` and replays it in its next request to that peer.
      A `4` that carries operations and whose cursor advanced is real work and is **not**
      counted against the source, even if every operation in it was already held: the walk is
      consuming the server's log and will reach the end of it. Progress is the **conjunction**, so
      a `4` is counted whenever **either** half fails: an empty bundle **or** a cursor that did not
      advance. An empty page is a peer minting positions for nothing even when its cursor moved,
      because a conforming pager only stops early on a full budget and so cannot emit an empty page
      alongside "there is more"; it keeps counting.
      The server's own walk is fenced per runtime: a cursor whose
      `provider` is not this process restarts the walk at zero rather than being honoured, because
      acting on somebody else's position would skip history the requester would never be offered
      again.
    - empty response (no marker at all): "I do not know this kind". A peer built before kind 19
      existed answers every unknown kind this way, which is how a requester detects it and re-asks
      with `KIND_CATCHUP`.
    - **any other first byte**: treated exactly like the empty response, i.e. as a peer that
      cannot page for us, and never as a malformed response. A malformed reading would propagate
      out of `request_catchup` and take the whole-history fallback with it, stranding the document
      against a peer that was answering perfectly well. This is what lets a later build add a
      marker without breaking the population installed today. It is a defensive downgrade, not a
      guarantee of convergence: what it buys is another route to try, and the fallback it takes is
      the compatibility grammar with the costs described under `KIND_CATCHUP`.
    - `3` `CATCHUP_SINCE_ABSENT`: understood, and this peer does not hold the document at all.
      Deliberately **not** `1` with an empty bundle, and deliberately not silence. Silence reads as
      an older build and takes the compatibility path; `1` reads as "the document is complete",
      which retires the gap on the strength of an answer that was never about it. Peer selection is
      group-wide, not per document, so the best source known can easily be an honest member who
      never opened that channel. The requester keeps the task, sets that source aside, and asks
      somebody else.
    - **Only the peer that claimed a continuation can retire it.** A `2` **that moved the
      requester's frontier** records that peer as the claimant for the document (for
      `CATCHUP_CONTINUATION_TTL_MS` of elapsed time, so a claimant that never returns cannot pin
      the task forever). While that claim stands, a `1` from any *other* peer does not close the
      task: it says what that peer has, not what the claimant was withholding. The drain also asks
      the claimant first. Without this, one peer's zero-progress completion erased another's proven
      continuation, and a modified peer could skip the non-progress bound entirely by answering `1`
      instead of `2`.
    - A `2` that moved nothing neither mints nor refreshes a claim, and exhausting the
      non-progress budget **revokes** the claim as well as cooling the peer off. Otherwise a
      claimant could keep a document open indefinitely by answering "ask me again" on a timer:
      the cooldown paused it, the ten-minute claim was renewed on its next round, and no other
      source's completion could ever end the search.
    - **`1` with an empty bundle is one source's answer, not the group's.** A member that has
      opened the channel but not yet caught it up holds a real, empty document, so it answers `1`
      rather than `3`, and that answer is true and useless. Each such answer marks that source as
      checked at the current local version; the document is treated as caught up only once every
      eligible source has said it at the same version, and any answer that moves the version
      starts the sweep again. A later member connection is a natural reason for another sweep.
      **A cooling source still owes the sweep an answer**: being unavailable for a moment is not
      the same as having answered, and treating it as the same lost a document to an ordinary
      schedule (a cancelled tick cools the peer it was mid-request with, and the next empty replica
      to answer would find nobody outstanding). The picker excludes both cooling and
      already-checked sources from an attempt; only the second is a discharged obligation. Only
      **proven** members are owed to, so an unproven candidate cannot pin a sweep open by staying
      connected and saying nothing; the exception is a node with **no** proven source at all
      (a fresh join or restore), where nothing that answers has proved it was entitled to, so each
      connected candidate is asked once before the search can end.
      A source's answers are forgotten when it **reconnects** and when it is **newly proven**.
      Otherwise a peer could leave, write something, return, and be excluded from the very sweep
      its reconnect queued; and a peer that was only a candidate when it answered would keep that
      answer after becoming a source the sweep must hear from. Forgetting only forgets: queueing
      the work is left to `sweep_docs_on_reconnect`, which declines to aim a whole-node sweep at a
      peer that has not proved it can serve one.
      **A restore also sweeps, once, on its first bound proof.** `member_peers` is session-local,
      so a node that restores with documents on disk reaches its first connection with nothing
      proven and correctly declines the sweep there; `restore` records the obligation
      (`first_proof_sweep_owed`, set only when a snapshot brought documents back) and
      `promote_member_peer_bound` discharges it. Without that, recovery depended on a further
      connection edge that a stable link never produces, and a room that stayed quiet remained as
      short as the restore left it for the whole session; restoring, opening one channel and
      finding the rest still short is the user-visible shape.
      Two conditions, both load-bearing. **Bound only**, because a bound proof is exactly a peer
      that has served *this node* a document catch-up, so its membership check ran and passed:
      PEX and commit catch-up promote unbound, a peer still mid-join answers both, and sweeping
      on those aims members-only recovery at the joiner and blocks the loop on a reply it cannot
      give; that is the connection-time deadlock reached one step later. **Once, and only after a
      restore**, because a session that founded or joined has nothing older than itself to
      recover, and a whole node's documents in front of its discovery and presence work costs
      those the ticks they converge in.
      **Quiet sources are revisited.** The owned `run_once` wait retains a monotonic 30-second
      reconciliation deadline across caller cancellation. A due timer schedules one bounded turn
      before ready network input, then ordinary event/response/submission rotation resumes. It
      requires active local membership, an open document and an actually connected bound current
      member. Read-only diagnostics cannot arm or renew it. Existing source cooldowns, cursors,
      pending request identities and queue limits remain authoritative; clock overflow disables
      the timer rather than creating a perpetually ready loop.
      One member device holds at most one proof, and one transport peer at most one device, so a
      device cannot manufacture sweep obligations or evict honest proofs by answering from many
      identities.
    - **A `1` that carried operations discharges only its own sender's claim.** Carrying content
      proves that peer had something to give, not that it knows what a different peer is still
      withholding, so it restarts the version sweep but leaves another peer's claim standing.
    - **`KIND_CATCHUP` answers go through the same rule.** Its bundle is bare and unsigned, so an
      empty one cannot say who sent it: a zero-operation legacy answer marks the source checked
      only when that transport peer already carries an authenticated current-member binding, and
      otherwise just cools it and continues. Without that, declining to page and then answering
      with nothing was a way around the whole state machine, available to any peer on the wire.
    - Continuation is the **server's** answer, because only it knows what it withheld. A requester
      that inferred it from "did I apply anything" stopped on a chunk of ops it already held, and
      on a chunk that could carry nothing because the next op was larger than the budget.
  - **`KIND_CATCHUP_SINCE` serves are capped at `MAX_CATCHUP_CHUNK` (256 KiB)**, not at the 16 MiB
    a response may legally reach. The cap is what makes `CATCHUP_REQUEST_MS` a deadlock bound
    rather than a throughput requirement: without it, a valid connection that could not move a
    whole history inside the deadline would time out, retry, and time out again, so a large gap
    could never converge at all. A non-empty remainder always serves **at least one op**, up to the
    16 MiB ceiling, so an individually oversized op travels alone instead of being silently
    withheld: a bundle of zero ops is how the wire says "nothing for you", and a peer still holding
    something must never send one.
  - **Requester termination and non-progress.** The exchange ends on `1`. A `2` that applied
    nothing is legitimate (the frontier on the wire is capped, so an honest peer can replay a
    prefix already held), so it is believed and asked again; but an unbroken run of
    `MAX_NONPROGRESSING_CATCHUP_ROUNDS` (8) such rounds from one peer for one document marks that
    peer under a per-document cooldown, so the next drain prefers another source. That bounds the
    one loop an authenticated member can drive by itself, where every answer says "ask me again"
    and no answer carries anything usable. The run resets the moment that peer applies anything.
    Per document rather than globally on purpose: a peer that cannot serve one document may be the
    only holder of another, and the global failed set is cleared by any inbound traffic from that
    peer, so it could never be a durable statement about a document anyway.
  - **Request order, always**: `KIND_CATCHUP_SINCE` first, *including* when the frontier is empty
    (which subtracts nothing and so asks for everything, still in bounded chunks), falling back to
    `KIND_CATCHUP` only on an empty or unrecognised-marker response. Asking the paged way only
    when there was something to subtract sent the commonest case there is, a freshly opened or
    freshly joined document, to the largest response in the protocol under the shortest deadline.
  - **A detected gap stays owned until it is filled.** The queue keeps the task across every
    outcome that is not an authoritative "that is everything": a timeout, a refusal, a malformed
    answer and an exhausted non-progress allowance all mark the peer and leave the work queued for
    the next drain to hand to another source. The task in flight lives in `catchup_inflight` on
    the synchronizer rather than on the stack, because the actor cancels its tick whenever a
    command arrives, and a quiet document has no later inbound op to rediscover a lost gap with.
    A restored task is put back ahead of the queue cap, since it was admitted before the drain took
    it and the command that cancelled the tick may have taken its slot.
  - **A UI-facing catch-up never waits on the compatibility request.** `request_catchup` (what the
    open-channel and explicit catch-up commands call, awaited inline by the actor) stops after the
    paged attempt and queues the document instead; only the drain follows through to `KIND_CATCHUP`
    and its two-minute deadline. Otherwise a peer that answers "I cannot page" and then withholds
    could hold a server's actor, and everything it serves, for that whole window. `request_catchup`
    also queues the document when its own attempt fails, so a named request made outside the drain
    (an explicit catch-up, a channel discovered through a join contact) does not lose the gap to a
    timeout or a malformed answer.
  - `1` KIND_JOIN; body `bytes invite.encode() ‖ bytes key_package`; response =
    `[JOIN_READY] ‖ bytes welcome ‖ bytes signature(64) ‖ bytes sealed_routing` (the admitter signs
    `join_transcript = "catcoms/join-resp/v1" ‖ group_id ‖ nonce ‖ welcome ‖ sealed_routing`). Not member-authed.
  - `2` KIND_COMMIT_CATCHUP; **authed** body wrapping `u64 from_epoch`; response is **responder-signed**:
    `bytes responder_pubkey ‖ bytes sig(64) ‖ bytes bundle`, sig over `"catcoms/catchup-resp/v1" ‖ group_id ‖ requester_pubkey ‖ u64 req_ts ‖ nonce(16) ‖ u64 req_epoch ‖ bundle`.
    The drain judges the exchange by what it **established** (`CommitCatchupOutcome`), not by how
    far the epoch moved: `Verified` (a current member signed a decodable bundle), `Empty` (no
    bundle at all) or `Unanswered` (failed, timed out, oversized, undecodable, or not signed by a
    current member). Only an answer can retire a task. A non-committer's proactive probe on
    `PeerConnected` carries no proven gap and a restarted node has nothing buffered, so every
    other term of "finished" is already true there; treating a timeout as a completion meant an
    ordinary member that missed an epoch while offline discarded its own recovery on the way back.
    `Empty` still counts as an answer, because it is exactly what an up-to-date member sends: the
    wire does not distinguish "nothing from `from_epoch`" from "refused", and the variant is kept
    separate so that conflation is visible where it is relied on.
  - `4` KIND_PEX (6e-3d-7); **authed** body (empty); response responder-signed like commit catch-up but under
    `"catcoms/pex-resp/v1"`; bundle = `u32 count(≤64) ‖ len-prefixed PeerDescriptor`s, each self-signed under `"catcoms/peer-record/v1"`.
  - `14` KIND_RECIPROCAL_FORWARD; authed exact requester/target descriptor references + random
    attempt + expiry. A proven connected helper checks both live paths, rate-limits, signs the
    original frame and queues kind 15 delivery. The sender does not await the response.
  - `15` KIND_RECIPROCAL_DELIVERY; connected-only helper-attested original kind-14 frame. The
    target rechecks helper/requester membership, both exact current descriptors, signature,
    expiry/replay/rate bounds, then queues a later direct peer-bound dial intent.
  - `16` KIND_INDIRECT_PROBE; authed exact target descriptor + attempt + expiry. A connected helper
    queues kind 17 from current proven path state and never dials.
  - `17` KIND_INDIRECT_RESULT; separately authed exact target hash + echoed attempt + boolean. It
    is accepted only from the pending proven helper while the target descriptor remains current.
    Two distinct negatives are suspicion only; one positive may queue kind 14 through that helper.
    Target scheduling remains one descriptor per pass with at most two helpers. After the initial
    priority choice, a session-local full-device-ID cursor rotates through all eligible retained
    records; only a confirmed local probe admission advances it, immediately before any later
    helper await. No negative result or descriptor refresh resets it. Frame grammars, helper rate
    allowances and the independent reciprocal-submission return count are unchanged.
  - `18` KIND_DELIVERY_RECEIPT; connected-only authed document type, document id, and 32-byte
    change hash. A receiver queues it only when that exact signed op is newly applied, and the
    sender accepts it only for one of its bounded recent targets. Duplicates are inert; unknown
    hashes cannot allocate state. It proves that member device received the op, never that a human
    displayed or read it.
  - **Authed body** (members-only gate): `bytes inner ‖ bytes requester_pubkey ‖ u64 timestamp_ms ‖ bytes nonce(16) ‖ u64 req_epoch ‖ bytes signature(64)`,
    signature over `"catcoms/catchup-auth/v1" ‖ group_id ‖ u16 kind ‖ inner ‖ requester_pubkey ‖ timestamp_ms ‖ nonce ‖ req_epoch`.
    Served only if `requester_pubkey` content-addresses a **current member**, the timestamp is fresh (`MAX_REQUEST_AGE_MS` 60s),
    and the signature verifies. The per-request **nonce + epoch** (6e-3d-6) bind the responder's signed reply to *this exact*
    request, so a captured response cannot be replayed (closes the same-ms `ts`-collision window).
  - Caps: requests 64 KiB; responses 16 MiB (catch-up) / **512 KiB (PEX)**; bundle element counts capped.
- **`InviteToken`** signed payload (v2): `"catcoms/invite/v2" ‖ group_id ‖ inviter_device_id ‖ inviter_public_key ‖ nonce ‖ u64 expires ‖ u32 n ‖ n×bootstrap_str ‖ u32 m ‖ m×rendezvous_str`, then `signature(64)`.

**Member recovery code.** The text prefix is `mewtual-reconnect-v1:` followed by the hex encoding
of a canonical group id, member device public key, transport peer, candidate list, nonce, issue and
expiry times, and the member signature. The whole text is at most 8 KiB, has at most four 512-byte
direct literal-IP TCP/QUIC candidates, lives exactly ten minutes, and tolerates at most 30 seconds
of future skew. Every route terminates in the signed transport peer; the signing device must still
be in the receiver's current MLS roster. This is not an invite or a membership operation.

## 8. `DocType` tags (stable; only append)
`Channel=1, Wiki=2, Status=3, Calendar=4, InviteLedger=5, MemberRoles=6, FileIndex=7, Routing=8,
Profile=9, Livery=10, Badges=11, Devices=12, ChannelIndex=13, Moderation=14,
StudioIndex=15, StudioObject=16, PostReplies=17, DocRegistry=18`.
Exporter context = `u16 tag ‖ u128 doc_id` (18 bytes, fixed-width → injective). `Routing` has no content
doc; it feeds the **metadata** exporter label to derive the per-removal `ns_secret_L`.

`Status` document compatibility is additive. Older posts remain maps in the root `messages` list.
New posts are message-schema maps stored directly at distinct root keys
`"status_post/" ‖ random_post_id`; readers and post mutators accept both layouts. The keyed layout
avoids concurrent first authors independently creating conflicting `messages` list objects and
silently hiding one branch after merge. Status readers enumerate **all** legacy `messages`
conflicts with Automerge `get_all`, so an already-conflicted old feed recovers both branches.
Addressable ids are exactly 32 lowercase hex characters and must resolve to exactly one object
across both layouts; ambiguous/malformed keyed rows are hidden and mutations fail closed. Feed
order is materialized deterministically by `(timestamp, post_id)`. The root `members_may_post`
scalar remains the posting-policy field. Mixed-version limitation: older clients know only the
legacy list and therefore do not display posts authored in the keyed layout; clients must upgrade
to participate in the new status feed. New clients intentionally do not dual-write, because doing
so would recreate both the container race and cross-layout id ambiguity.

---

## 9. Moderation, storage health and desktop continuity  *(catcoms-app / Tauri bridge)*

```rust
pub struct StorageHealth {
    listed_files:usize, referenced_chunks:usize, verified_chunks:usize,
    missing_chunks:usize, unreadable_chunks:usize, invalid_manifests:usize,
    verified_bytes:u64, has_peers:bool,
}
pub struct StorageRepair { attempted_chunks:usize, recovered_chunks:usize, health:StorageHealth }
impl Server {
    fn storage_health(&self) -> StorageHealth;
    async fn repair_storage(&mut self) -> Result<StorageRepair,AppError>;

    async fn open_moderation(&mut self) -> Result<(),AppError>;
    async fn request_moderation_catchup(&mut self, peer:PeerId) -> Result<usize,AppError>;
    fn moderation_state(&self) -> ModerationState;
    async fn warn_message(&mut self, channel:u128, message_id:&str, reason:&str) -> Result<String,AppError>;
    async fn create_kick_case(&mut self, target:&str, reason:&str, evidence_ids:&[String]) -> Result<String,AppError>;
    async fn cast_kick_vote(&mut self, case_id:&str, yes:bool) -> Result<(),AppError>;
    async fn resolve_kick_case(&mut self, case_id:&str, remove:bool) -> Result<(),AppError>;
    fn delivery_snapshot(&mut self, channel:u128) -> DeliverySnapshot;
}
pub struct DeliverySnapshot { revision:u64, states:Vec<DeliveryState> }
impl ServerStore {
    fn open(dir:impl AsRef<Path>, passphrase:&[u8], rng:&mut impl CryptoRngCore) -> Result<Self,AppError>; // owns lifetime installation lock
    fn verify_passphrase(&self, passphrase:&[u8]) -> Result<(),AppError>; // verify-only; no second mount
    fn save_ui_state(&self, json:&[u8], rng:&mut impl CryptoRngCore) -> Result<(),AppError>; // ≤1 MiB, vault-sealed + atomic
    fn load_ui_state(&self) -> Result<Vec<u8>,AppError>;
    fn load_epoch_recovery(&self, server:u64, document:&LogicalDocument) -> Result<EpochRecoveryState,AppError>;
    fn update_epoch_recovery(&mut self, server:u64, document:&LogicalDocument, action:EpochRecoveryAction,
        clock:&dyn Clock, rng:&mut impl CryptoRngCore) -> Result<EpochRecoveryUpdate,AppError>;
    fn backup_source_dir(&self) -> &Path;
    fn change_passphrase(&self, current:&[u8], new:&[u8], rng:&mut impl CryptoRngCore) -> Result<(),AppError>;
}
```

`catcoms_app::store::{EpochRecoveryAction, EpochRecoveryState, EpochRecoveryUpdate}` persist P1's
recovery slots, not settlement itself. Actions are `Stage(RecoverySnapshot)`,
`Acknowledge { oldest_snapshot, staged_snapshot }`, and `AdvanceTime`. State exposes read-only
`retained()`, `staged()` and `eviction_pending()`; the update returns that saved state and the
`RecoveryTransition`. Full local-server/group/type/key scope is inside the sealed record as well
as its domain-separated filename derivation. Exclusive mutable store access serializes reload,
transition and replacement. Even idempotent retries re-save before returning, including exact
acknowledgement retries after `CommittedButNotDurable`; stale acknowledgements cannot promote a
newer warning. Reading alone never expires recovery. The registry store installation below now
uses it before checkpoint selection/source pruning; actor/bridge, live inventory bootstrap and
removal cleanup remain unwired.

`catcoms_app::store::epoch_budget` adds `StorageScope`, `Footprint`, `StorageRecord`,
`Replacement`, `WritePurpose`, `EpochStorageBudget`, and `BudgetError`. A budget is constructed or
reconciled from a **complete trusted local inventory**, including temporary/orphan records. Its
1984 MiB content, 16 MiB protocol and 48 MiB settlement pools sum to 2 GiB. `reserve` verifies
permanent and peak old+replacement+scratch occupancy without early deletion credit, marks the
budget unready before returning an exclusive guard, and rejects another document while staged
bytes pin the reserve. `commit` follows successful durable I/O; `cancel_before_write` is valid only
before I/O. Dropped/forgotten guards or uncertain writes require reconciliation. There is a local
65,536-record metadata rail; it does not alter replicated registry admission. Empty crash-orphan
files consume a slot too. An over-rail inventory refuses reconciliation until bounded cleanup;
discarding entries from accounting to fit the rail is not safe.

`ServerStore::epoch_recovery_inventory_record(server, document)` returns **one** authenticated
physical inventory entry, not a complete inventory. `update_epoch_recovery_accounted` takes the
same arguments as the low-level save plus `&mut EpochStorageBudget`, verifies the old pool split
and owner, reserves the entire replacement, saves, then commits counters. Failed reads/writes
invalidate accounting; matching lengths alone do not prove a matching pool split. The existing
`update_epoch_recovery` remains explicitly unaccounted for bootstrap/tooling. A coordinator must
own the sole budget, exclude unaccounted writers, and provide complete inventory discovery before
production use; this API alone neither enforces a vault-wide policy nor settles multiple records.

`ServerStore::scan_epoch_recovery(&mut self)` returns an `EpochRecoveryScan` borrowing the store
exclusively through all steps. `step()` visits at most 64 directory entries and authenticates at
most one bounded recovery record; it returns count-only `RecoveryScanProgress`. EOF alone permits
`finish()` to return `EpochRecoveryInventory`. Errors, exhausted rails and caught parser panics
permanently poison a scan. The job caps all traversal at 131,072 entries (ignored legacy files
included), recovery files plus temporaries at 65,536, and total authenticated bytes at that record
count times the per-record sealed cap. It stores metadata only, not recovery bodies.

Discovery verifies the sealed full server/group/type/key scope and its canonical filename without
consulting the current server registry, so removed-server recovery is not omitted. Canonical
staging siblings are observed, not promoted/deleted; their bodies are never read. Attribution uses
verified destinations after EOF, independent of traversal order. `records_for_server(server,
group)` returns **recovery-only** storage inputs and refuses if any orphan lacks a verified
destination. Known temporary bytes are settlement scratch, even when empty; incompatible pinned
documents or over-cap usage still refuse budget construction until cleanup. The completed view is
not a write lease or a complete P1 inventory: the future coordinator must exclude intervening
writes, inventory all other managed types and resolve orphan cleanup before production wiring.

`ServerStore::cleanup_epoch_recovery_staging(&mut self)` returns an exclusive
`EpochRecoveryCleanup`. Its count-only `step()` result, `RecoveryCleanupProgress`, names visited
entries, removed files and their **observed ciphertext bytes**, not filesystem free space. Each
step visits at most 64 names, with the same 131,072-entry traversal rail as inventory, and removes
only exact canonical recovery-write staging siblings. It does not read bodies or touch published
recovery files, even corrupt ones; logical staged snapshots stay inside their final record.
Failure/panic poisons completion and can leave partial deletions. Every successful batch/EOF,
including an empty retry, runs the existing parent sync (Unix and Windows durability). A successful
EOF means that traversal ended, not that directory iteration during deletion found every orphan.
`into_inventory()` requires successful EOF and transfers the exclusive borrow to a fresh scan;
callers repeat cleanup if necessary and reconcile complete current inventories before refunding
any budget. This standalone operation has no startup, actor/bridge or network invocation yet.

`ServerStore::{load_epoch_owner_receipts, prepare_epoch_owner_receipt,
mark_epoch_owner_receipt_published}` add the owner-local publication journal. Preparation takes a
local server id, signed `Receipt`, current `ServerGroup`, externally observed tenure-start epoch,
RNG and complete `EpochStorageBudget`; completion takes server/document, exact receipt hash, RNG
and budget. Both reload and atomically replace under exclusive store access, returning
`EpochOwnerReceiptState` only after save success. Its `pending()` and `published()` references are
historical state, not current-authority capabilities. Exact completed retries preserve any newer
pending decision and re-save; a strictly newer verified tenure can replace an older pending decision,
but same-tenure conflicting choices reject. `OwnerReceiptJournal::published()` exposes the latest
high-water receipt; the journal wire encoding is unchanged.

The outer owner-vault record now has an optional v2 decision extension after its existing framed
journal: `u8=2, receipt_hash:bytes32, close_record:bytes` (u32 length framing). It retains one exact
close for the pending-preferred receipt, including after publication completion until a newer
decision replaces it. No-extension legacy records retain their bytes; older readers reject the
extension. Decode checks the exact selected receipt hash, close hash/epoch/server/type, canonical
close bounds, and no trailing fields. Current authority, close signature and closure/seed eligibility
are rechecked before use, not inferred from inventory. The plaintext record cap is 8,448 bytes;
the sealed physical cap is 8,488 bytes. These protocol bytes and replacement peak stay accounted.
`EpochOwnerReceiptState::close_for(receipt)` returns historical provenance only. Re-saving the same
receipt or completing its publication keeps its close; a genuinely different selected legacy
receipt cannot inherit old heads.

`Server::rotate_registry_owner_step(store, server, bucket, snapshot, budget, intents)` requires the
current mount/server-bound `ServerOwnerSnapshot`. Sync's `with_durable_owner_snapshot` checks the
actual runtime/MLS/full owner/observed tenure before lending exclusive context; Unknown or stale
snapshots never reach disk mutation. The store flushes its complete source and verifies both
inventories, then uses `RegistryEpoch::{new_owner_decision,resume_owner_decision}`. A new decision
requires Open, no fault/adoption, epoch below 4096 and at most 64 complete heads; normal close and
typed seed validation establish eligibility. Inheritance derives from the actual installed opening
at succession and repeats the owner's published baseline within its tenure.

The exact close and receipt are saved together before sealing; the existing recovery-first adjacent
installer then runs. A pending choice (or published-but-not-installed choice) resumes from its saved
heads, never current heads. Results are `Installed { publication_pending }`,
`AlreadyInstalled { publication_pending }`, `RecoveryPending`, `Fault`, or `DecisionNeedsClose`
for a legacy irrevocable choice without close provenance. Errors do not grant progress. Exact
installed retries preserve newer edits, and post-journal/pre-seal edits are included in recovery.
This explicit rotation step is not a publisher. Kind-21 `serve_registry_head_step` now completes
the exact journal attempt after a checked owner-proof handoff, permitting a later eligible rotation.
`Responder::try_respond` returns the actual local reply-channel send result; legacy `respond`
continues to discard it. Success means accepted by that channel, not driver admission or delivery.
Sync's additive `serve_receipt_head_with_handoff` returns `ReceiptHeadServed::{Hint, Owner}`;
only a successful fresh proof response mints the private, non-Clone `ReceiptHeadHandoff`. Its
receipt/bucket, runtime, MLS epoch, full owner, observed tenure, watch generation and request expiry
are rechecked by `with_receipt_head_handoff` before lending the exact receipt to completion.
The Server consumes it immediately, retaining its mount/server/store/budget borrow without await.
A hint, expired authority or dropped reply channel cannot complete publication. A later completion
write error cannot retract the reply; uncertain writes invalidate accounting, and restart/retry
re-hands off the same decision before durably recording completion. The legacy sync serving wrapper
discards handoff evidence and never completes a store by itself. A pending decision still blocks a
different one until checked completion.

Gate 4 adds a second, local completion route: the current owner's exact installed Open checkpoint
must match the durable journal, provide the expected seed, and cross unchanged source/journal flush
barriers before completing that same pending slot. `published` thus means checked reply handoff OR
checked local installed-head availability, never remote possession. Studio's
`Server::{rotate_studio_owner_step,complete_studio_owner_availability}` uses the same current
`ServerOwnerSnapshot`; the existing native idle worker drives recent watched targets at a local
five-second cadence. Registry maintenance refreshes pointers from actual source epoch numbers and
uses the existing signed kind-20 page format through detached, connected-only requests. A changed
saved Registry wrapper is memoized in the existing exact authenticated inventory LRU before another
Studio turn. Fault/Closing never admits an ordinary operation-tail pass; held pages recheck that
phase before storage. These are Rust/runtime hooks, not new renderer commands or completed Gate 4.

The bounded sealed `.owner-receipts` record binds local server/group/type/key. Permanent bytes
charge protocol allowance; replacement copies borrow the same logical-document settlement reserve
as recovery records. `epoch_owner_receipt_inventory_record` observes one final file only; the combined
inventory below covers its namespace and orphan temporaries. The sole coordinator and network
publication remain deferred; the recovery-only scanner still excludes owner files. Before actual sending,
the publisher must re-prepare/re-save the exact choice and recheck current owner, tenure and session.
The explicit registry rotation path now validates the close and deterministic seed before signing;
other managed types still need their own adapters. File-sync and atomic replacement use the
existing store primitive, with parent-directory durability on Unix and Windows.

`scan_epoch_storage()` returns `EpochStorageScan`; `cleanup_epoch_storage_staging()` returns
`EpochStorageCleanup`. These share the recovery engine and its unchanged aggregate traversal,
metadata and per-step rails, but include both `.recovery` and `.owner-receipts` files. `coverage()`
on cleanup, scan and completed `EpochStorageInventory` is fixed as
`EpochInventoryCoverage::RecoveryAndOwnerReceipts`; the old recovery-only APIs return
`RecoveryOnly`. The old recovery type names remain aliases of the common types. None means all P1
storage or a continuing write lease. `EpochStorageScanProgress` retains `recovery_records` and adds
`owner_receipt_records`; each step authenticates at most one body TOTAL. Each namespace uses its
own bounded reader, scope domain and schema. `EpochStorageInventoryEntry::kind` and
`EpochStorageOrphan::kind()` expose the physical family; orphan attribution keys on both that kind
and digest. Owner final bytes charge protocol allowance; owner temporaries charge settlement
scratch to their authenticated destination's shared logical-document owner. Unknown ownership in
either covered family blocks per-server composition. Owner journals are historical vault state:
inventory never requires current-owner authorization and never grants publication authority.

Combined cleanup removes only canonical unpublished staging siblings, never saved pending/published
journals or recovery slots. Failure can leave partial removals; empty retries still sync. Its
`into_inventory()` keeps both exclusive access and coverage unchanged. Recovery-only APIs continue
ignoring even malformed owner-only aliases (while charging traversal); combined APIs reject them.
Other managed families, sole-writer admission, startup/actor/network integration and retention of
saved records remain separate work. No cleanup operation is automatically invoked yet.

`ServerStore::load_epoch_intents(server, document)` returns read-only `EpochIntentState::pending()`
entries in derived-id order. `prepare_epoch_intent(server, document, operation, device, group, rng,
server_budget, intent_budget)` reloads, verifies the local device's current roster signing key and
group, checks the domain envelope bounds/scope, and durably adds one intent before returning.
The caller must validate type-specific semantics first. There is no public raw-save or retirement
API. Exact duplicate intents preserve newer entries and sync the authenticated unchanged final
file plus parent without rewriting; sync-only admission reserves no bytes. New entries use ordinary
content replacement accounting. Reads alone do not repair an uncertain save or authorize replay
as a different author. File and parent durability are the existing file-sync plus
Unix/Windows-parent-sync model.

The new explicit `scan_epoch_storage_with_intents` and
`cleanup_epoch_storage_staging_with_intents` APIs return the same incremental jobs with fixed
`EpochInventoryCoverage::RecoveryOwnerReceiptsAndIntents`. Earlier APIs still exclude intents,
even malformed intent-only aliases. `EpochRecordKind::Intents` identifies `.intents` finals and
staging siblings; `EpochStorageScanProgress::intent_records` counts authenticated ledgers.
Namespace-specific bounds and `(kind, digest)` orphan attribution apply unchanged. Intent final
AND temporary bytes charge content, never settlement. Saved ledgers are never cleanup targets.

`EpochIntentBudget::from_inventory(&completed_inventory)` requires coverage including these three families,
counts intent files across ALL servers in the vault, and includes unknown-owner temporaries.
`reconcile` blocks the old budget on failure; `bytes()` is observed physical occupancy. The
64 MiB cap (`MAX_VAULT_INTENT_BYTES`) includes sealing/framing and peak temporary copies, a
conservative interpretation of the design's payload cap; the 65,536-record rail counts empty
intent temporaries too. A private process-local mount/generation token is retained by inventories
and budgets, and replaced before intent write/sync/cleanup I/O: duplicate budgets, prior-session
budgets and stale completed inventories cannot authorize another intent update. Exact flush
retries need neither replacement headroom nor a new RNG nonce. Both accounting guards remain
unready after errors/panics, with no guessed refunds. The token does not track other file families:
their metadata/admission and the sole complete per-server budget remain coordinator work.
`IntentLedger::document()` exposes its full scope for the enclosing store decoder's equality check.

This is a persist-before-edit prerequisite, not live editing or automatic replay. The registry
adapter below now invokes it; retirement still requires checkpoint/recovery persistence and no
actor/network path invokes these adapters yet.

#### Closing overlay foundation (Gate 4, no native command)

The design passed user review at `d576af2` on 2026-09-14. The bounded implementation adds
`Server::prepare_studio_closing_overlay` and `Server::save_studio_closing_overlay` as explicit
Rust adapters under caller-owned exclusive Server/store custody. Tenure comes only from the
device's own observation (`Server::observed_owner_tenure`, a `StudioOwnerTenure` of `Known`,
`Imported` or `Unknown`); request data cannot supply it. Preparation requires `Known` and refuses
the other two with different messages. Save only *reads* it, because exact retries and terminal
acknowledgements must succeed without it (V8); its authoring stages, S1b and the commit, require
it at their own points. A checked `StudioClosingOverlayBasis` derives from the actual Closing
source and its settlement plan.

Preparation returns a `StudioOverlaySaveTicket { basis, branch }`. The branch is the
branch-generation identity the Save must name: the live branch if there is one, otherwise the one
the next admission would open, derived by `StudioOverlayState::request_branch_id` and never by the
caller. Save takes the basis fingerprint, that branch and a canonical domain operation. A retry
must resend its original request's branch: after a transfer or disposal, a fresh ticket names the
*next* branch. Timestamps come from the runtime clock and are preserved on exact retries.

The result is one of:
- `StudioOverlaySave::Local(StudioLocalDraft)` for newly accepted work;
- `StudioOverlaySave::Acknowledged { basis, accepted }` for an exact retry of an operation the
  live branch already accepted;
- `StudioOverlaySave::HandedOff(StudioHandoffOutcome)` for a retry of a transferred operation;
- `StudioOverlaySave::Disposed(StudioOverlayDisposal)` for a retry of an operation in the most
  recently disposed branch.

The last three are terminal acknowledgements that accept nothing and open no branch.

`Acknowledged` carries the stored branch's basis fingerprint and accepted count, the same values
a rebuilt draft would report. It is flush-only and does **not** rebuild the draft, which costs the
branch's whole depth. A caller that wants the projection reads it explicitly, through
`local_draft()` or the overlay read path.

A request naming a branch no admission would open is refused as stale. A handoff is shared pending
history, not receipt finality. No actor/native overlay command or automatic promotion/disposition
is enabled by these internal adapters.

(Until 2026-10-09 an exact retry returned `Local` with a full draft, rebuilt under custody; design
18.3 review, F1.)

`EpochIntentState::overlay()` exposes immutable acceptance metadata and `local_draft()` rebuilds
the local projection. The existing ledger's encoding is unchanged. Its enclosing record is
either the exact original scope/ledger form or that form followed by `u8(2)` and a length-prefixed
overlay extension. The extension's version 1 encodes target kind/channel, local author, source
physical ID/version, exact receipt/seed, next sequence and ordered accepted entries. Each entry
binds operation ID, complete-envelope hash, sequence and original timestamp. The decoder requires
matching complete ledger entries and canonical reconstruction; unknown/trailing forms reject.
Older decoders fail closed on extended records. Restoring this data cannot mint a fresh basis.

One branch, at most 256 overlay entries, a 2 MiB seed and 64 KiB metadata must fit together with
the ledger inside the unchanged 5 MiB + 1024 plaintext record bound. Existing operation, physical
intent and per-server content ceilings still apply, including replacement peaks and orphan
temporaries. Inventory protects base-only pixels as well as every pending operation's references.
Accepted retries can flush the exact final record at full capacity after the source advances,
but still require current local membership and exact target/basis/envelope identity. New appends
require the same eligible Closing source. Failed ordinary Saves are never upgraded into overlays.
Ordinary Apply rejects annotated IDs, and both receipt/manual retirement hold annotated entries.
See [the overlay review record](GATE4-CLOSING-OVERLAY-REVIEW.md) for remaining integration obligations.

The foundation implementation and OVERLAY-TEST-001 correction are accepted at `b1b0ec9` / `65db6ac`.
[The accepted handoff design](GATE4-OVERLAY-HANDOFF-REVIEW.md) is being implemented and tested.
The user accepts `dd2fbc0` and closes HANDOFF-001. The explicit Rust-only
`Server::handoff_studio_overlay(store, server, target, basis, budget)` obtains live tenure from sync.
It transfers the complete branch only into its pristine independently verified installed successor.
Prepared metadata, one complete signed source replacement, and compact completed metadata cross
three separate durability barriers. Pending ledger entries remain for ordinary receipt settlement.
Interrupted attempts resolve complete signed-operation hashes or retain the full branch; an absent
manifest returns durably to Active. No prefix replay or automatic rebase occurs.

New writes use inner extension version 2: mandatory complete target, optional Active/Prepared
branch, optional completed acknowledgement with its own matching target, and monotonic retry floor.
Version 1 remains readable without rewriting on read. The same seed, combined metadata, complete
record, physical intent and server budgets apply. Completed retries compare the full target before
source lookup, sync reservation or acknowledgement, including after ordinary ledger retirement.

The local Studio source wrapper additionally accepts a trailing `u8(1)` indicating that its intent
metadata is required. The common writer retains this link across successor/adoption replacements;
old wrappers without a link remain byte-compatible. The link counts as ordinary content and makes
missing handoff metadata an error after restart. It is a local integrity dependency, not network
authority. Generic page/current-tail service holds Prepared sources, and completed records are
flushed before publication or normal source rewrites. Rotation/adoption resolve Prepared before
journal/recovery/retirement work; the common source writer also fences evidence loss.

The bounded store handoff is accepted; HANDOFF-002 is closed. `studio_overlay_read` and the manual
lifecycle family are separately accepted, with INSPECTION-TEST-001 and the bounded lifecycle review
closed. The isolated completion candidate registers those commands plus ticketed Unconfirmed Save;
repair commands and a direct Closing Save remain unavailable. Automatic Closing handoff scheduling
exists, but its selector memoizes Unconfirmed history as quiet rather than attempting to transfer it.

#### Awaiting-tenure overlay Save slice (Gate 4 completion candidate)

The internal app/store path generalizes Flow S over an owned typed Closing or Unconfirmed basis.
`prepare_studio_unconfirmed_overlay` proves the installed source absent against the current
five-family inventory, mints a basis only through the current complete prepared preview, repeats
absence before deriving the branch, and returns only the basis fingerprint plus branch identity.
Classification remains provenance-independent, so terminal acknowledgements and exact accepted
retries precede preview/source/media work. New authoring re-mints the preview at S1b, captures the
exact authenticated Intents version and context, plans off custody, then at S3 rechecks mount,
server, complete target, member/device key, owner, MLS epoch, exact record bytes and source absence
before re-minting the preview and writing.

The actor's parked-request key is exact rather than advisory: it includes target, provenance,
basis fingerprint, branch identity and a domain-separated BLAKE3 digest of the complete canonical
`DomainOp::encode()` bytes (nonce, type, logical key and body). A different request may finish the
parked plan to prevent an abandoned caller holding the actor slot, but it returns busy and cannot
claim that plan's outcome as its own. The exact request is then answered from durable state.

Live Unconfirmed work is limited to three branches per numeric server, 8 MiB of exact
physical Intents bytes per mounted vault and 64 accepted operations per branch. A fresh complete
inventory derives the live counters from authenticated provenance and charged bytes. Replacement
preflight subtracts the authenticated old charge; counters change only after a successful durable
write, and disposal releases the live charge only after its terminal replacement succeeds.
The tally lives in `EpochIntentBudget`, so every successful ordinary or Flow S replacement updates
the same record charge. The 8 MiB share is Flow S admission policy rather than a hard vault
invariant: ordinary edits beside a live branch may take the tally over the share, after which new
Unconfirmed growth refuses until headroom returns.
Unconfirmed provenance grants no handoff, signing, receipt, installed-source or publication
authority. The shared baseline has real Index and Flipnote preview coverage, 8.6 reconciliation,
an actor/store restart regression, the actor Save and native result conversion types. The isolated
completion candidate exposes that existing actor boundary as two commands:

- `studio_unconfirmed_overlay_save_begin({server, channel, object?})` returns either the current
  `basis`, `branch` and target in an `unconfirmedOverlaySaveTicket`, or a typed `refused` result
  when no ticket was minted and the visit is known not to have written;
- `studio_unconfirmed_overlay_save({server, channel, object?, save:{basis, branch, nonce, body}})`
  returns `saved`, `pending`, `busy`, `paused`, `refused`, `disposed` or `handedOff` without
  collapsing refusal reasons.

The request is frozen before Save is invoked. `busy` is known not to have written, while `pending`
means the detached Save may still land and is presented as uncertain; both retain the same request.
`paused` is known not to have written and requires successful explicit document access before the
same request is sent again; a `newTicket` refusal permits
only an explicit re-author that mints a fresh ticket and nonce; `none` is not retried. The UI
re-reads the overlay and displays its projection as local-only while preserving the base preview's
awaiting-tenure status. Preview Create remains unavailable because it is a two-target operation and
there is no atomic Unconfirmed route for both the Index and the new document.

The same lifecycle family is available for both Flipnote and Index local drafts; an Index target
omits `object` on every request, including the destination embedded in an exact copy Apply. Native
final-delivery fences classify a completed archive, archive release, disposal and copy Apply as
uncertain rather than a clean refusal. Release/disposal callers reconcile lifecycle before acting
again; copy retains and retries the exact prepared edit. Copy's C4 freshness checks are the narrow
exception: an epoch/projection/object refusal before the publication transaction returns
`overlayCopyRefused { reason: "stalePreview", retry: "repreview", written: false }`. A first clean
refusal permits an explicit new preview and fresh nonce. It may also be cancelled locally using
that refused proposal's exact nonce. Clean cancellation deletes only its retained frontend entry,
sends no native command and releases the bounded slot because C4 has proved the attempt wrote
nothing; a stale nonce cannot cancel a replacement. If an earlier delivery of that same Apply was
ambiguous, the session keeps the earlier request uncertain and byte-identical even when a later
exact retry receives this clean refusal; the later answer cannot prove whether the earlier attempt
committed. Outstanding Copy status/actions render independently of the source branch, so disposal,
transfer and navigation do not hide the exact-retry control. When that exact uncertain request can
no longer make progress, the user may instead use a two-step **stop tracking** action. It deletes
only the session's retained frontend request, sends no native command, and explicitly warns that
the Copy may already have landed. The confirmation is bound to the frozen nonce, so a stale
confirmation cannot forget a newer uncertain Copy; a new Copy, if the source is still available,
starts with a fresh preview and nonce.

The same candidate registers `studio_overlay_lifecycle`, `studio_overlay_export`,
`studio_overlay_archive`, `studio_overlay_archive_read`, `studio_overlay_archive_export`,
`studio_overlay_archive_release`, `studio_overlay_copy_preview`, `studio_overlay_copy_apply` and
`studio_overlay_dispose` beside the existing `studio_overlay_read`. Read/export/copy-preview are
read-class commands. Archive, release, copy-apply, dispose and Unconfirmed Save are write-class
commands. Discard and archive release require their exact literal confirmations. Copy Apply uses
one previewed ordinary edit and retains it across uncertain delivery; it never consumes or mutates
the source branch. Explicit Save re-authoring is available only for a typed known-no-write entry,
re-evaluates the document's current ordinary/Unconfirmed route, and creates a fresh queue identity.
An ambiguous Save keeps its old route, epoch, nonce and body until exact retry or explicit discard.
These commands grant no repair, handoff or source authority.

The reviewed [prepared-signing checkpoint](GATE4-HANDOFF-SIGNING-REVIEW.md) adds:

```rust
StudioOverlayState::handoff_authority(&self, &MlsDevice, &ServerGroup, observed_tenure)
    -> Result<StudioHandoffAuthority, ReplError>;
StudioOverlayState::prepare_handoff_detached(self, StudioEpoch, IntentLedger, StudioHandoffAuthority)
    -> Result<StudioHandoffSigning, ReplError>;
StudioHandoffSigning::remaining(&self) -> usize;
StudioHandoffSigning::sign_next(&mut self, &MlsDevice, &ServerGroup, observed_tenure)
    -> Result<bool, ReplError>; // one private signature, or false when already complete
StudioHandoffSigning::finish(self) -> Result<StudioHandoffCandidate, ReplError>;
```

Authority capture borrows live secrets only for public-context validation. Preparation and finish
own authenticated private input and take no device/group secrets; signing rechecks original live
context on each turn. No signed prefix escapes. The existing synchronous `prepare_handoff`
adapter uses these stages too. Runtime callers still owe original shared-permit ownership and
current incarnation/mount/full source-and-intent stamps before signing and durable commit.

### Durable registry edits, sealing and checkpoint installation (P1, runtime-wired)

`ServerStore` now exposes:

```rust
load_registry_epoch(server, &ServerGroup, bucket:u8, &MlsDevice)
  -> Result<Option<EpochRegistryState>, AppError>;
edit_registry_epoch(server, &ServerGroup, bucket, expected_doc_id:u128, &MlsDevice, DomainOp, rng,
                    &mut EpochStorageBudget, &mut EpochIntentBudget)
  -> Result<(SealedOp, EpochRegistryState), AppError>;
ingest_registry_epoch(server, &ServerGroup, bucket, &MlsDevice, &SealedOp, rng, &mut EpochStorageBudget)
  -> Result<(Admission, EpochRegistryState), AppError>;
seal_registry_epoch(server, &ServerGroup, bucket, &MlsDevice, Receipt, tenure_start, rng, &mut EpochStorageBudget)
  -> Result<(ReceiptIngest, EpochRegistryState), AppError>;
plan_registry_settlement(server, &ServerGroup, bucket, &MlsDevice, close_bytes, tenure_start)
  -> Result<RegistrySettlementPlan, AppError>;
stage_registry_recovery(server, &ServerGroup, bucket, &MlsDevice, close_bytes, tenure_start,
                        &dyn Clock, rng, &mut EpochStorageBudget)
  -> Result<Option<EpochRecoveryUpdate>, AppError>;
install_registry_checkpoint(server, &ServerGroup, bucket, &MlsDevice, receipt_bytes, close_bytes,
                            tenure_start, &dyn Clock, rng, &mut EpochStorageBudget,
                            &mut EpochIntentBudget)
  -> Result<(RegistryInstallOutcome, EpochRegistryState), AppError>;
replay_registry_intent(server, &ServerGroup, bucket, expected_doc_id:u128, &MlsDevice,
                       intent_id:[u8;32], rng, &mut EpochStorageBudget, &mut EpochIntentBudget)
  -> Result<(RegistryReplayOutcome, EpochRegistryState), AppError>;
begin_registry_replay(server, &ServerGroup, bucket, expected_doc_id:u128, &MlsDevice,
                      &mut EpochStorageBudget, &mut EpochIntentBudget)
  -> Result<RegistryReplayPass, AppError>;
step_registry_replay(&mut RegistryReplayPass, &ServerGroup, &MlsDevice, &dyn Clock, rng,
                     &mut EpochStorageBudget, &mut EpochIntentBudget)
  -> Result<RegistryReplayStep, AppError>;
```

`EpochRegistryState` exposes only `doc_id`, `epoch`, `phase`, `op_count`, `quarantined_len` and a detached
`projection`; no mutable document or arbitrary-save API escapes. Records are versioned,
scope-bound, vault-sealed `.registry-epoch` files. Every mutation reloads and validates the full
signed source under one exclusive store borrow, checks its exact accounting record, and saves
before returning the outcome. Missing ingress may create epoch zero only. A receipt requires
current owner/tenure and bucket verification before disk work; a normally absent source refuses
without invalidating accounting, whereas loss of an inventoried source requires reconciliation.
Sealing retains all source history; saved post-seal quarantine hashes are NOT accepted edits.

Settlement preparation is read-only and accepts a canonical close of at most 4 KiB before disk
work. It reloads the checked vault unit, requires Closing and the exact selected current-owner/
tenure receipt, reconstructs only its dependency-complete closure and verifies the deterministic
seed against the receipt's expected hash. Missing source/heads, malformed closes, another close
from a current member, a wrong seed, stale authority and Fault all refuse without writes.
The plan retains the full source projection (including overflow/tombstones), included operation
ids plus their full envelopes and excluded accepted author-bound domain operations in canonical id order. Quarantined
late bodies are not accepted source work. Excluded peer operations are recovery evidence, never
permission to journal or replay as that peer. The plan's Debug excludes all content.

`source_version` fingerprints the entire normalized local restart unit, not just its receipt:
peers with the same receipt can have different excluded edits. It is serialization-version
dependent and is not a wire id, currency proof or durability/installation permit. Settlement
must reload/revalidate authority and the source version under the document gate, preflight and
persist typed recovery, then install. A plan does not guarantee the eventual recovery encoding
fits its byte cap/reservation. This API does not replace a source, write recovery, retire intents,
or finish settlement; the source remains Closing and fully retained.

`stage_registry_recovery` takes no stale plan: it reloads and verifies the source's exact accounting
record, recomputes the plan, then validates every existing registry recovery slot before a nonempty
save through the
accounted recovery adapter. It holds the exclusive store borrow throughout, with no await or source
mutation. None means no excluded operations, overflow or tombstones need a new snapshot; it is not
an installation permit or a health check of old recovery files, which that path does not load.
Some returns the saved slots/warning only after durable replacement.
`EvictionPending` still holds future installation in Closing. Exact retries preserve snapshot ids
and the warning deadline even if late packets added quarantine hashes. Failed I/O poisons accounting
and grants no success; the source remains intact. A content-full first/second snapshot may still
refuse, without crediting future source deletion. Settlement-wide capacity reservation is later.

`install_registry_checkpoint` requires bounded canonical receipt/close bytes, the exact held
current-owner decision and independently observed tenure. Under one exclusive store borrow it
flushes the checked source, validates/account-checks old recovery even for an empty new plan,
saves needed typed recovery, then holds any eviction warning. `RecoveryPending` is not success
at installing: callers surface the existing saved warning and its acknowledgement/timer actions.
Next it compares receipt-covered intent ids AND full author/domain envelopes, saves monotonic
included-only retirement, reloads/rechecks the entire source version and atomically selects the
verified successor seed. The receipt book (including repair anti-replay state) is preserved.
`Installed` returns only after the final vault barrier. Until replacement the durable Closing
source proves why included intents are final; excluded/unaccepted intents are never retired.

On an exact opening-receipt retry, `AlreadyInstalled` flushes the actual successor unchanged,
even if newer edits or a newer closing receipt arrived. It does not repeat old retirement or
reinstall the seed. Fault and stale/other receipt scopes refuse. Failed writes/flushes poison the
affected inventories; reconcile actual files before retry. No new journal or record family is
introduced. Full-quota progress is still limited by per-record content reservations and the
64-MiB physical intent ceiling: a shrinking ledger also needs its full replacement copy. This
store transaction does not itself schedule replay, repair, discovery or networking; the Gate 4
actor layer now connects those responsibilities behind separate authority, capacity and detached-
work gates.

Delayed current-owner equivocation against the retained opening receipt faults the successor
even while a newer receipt seals it. Accepted content, seed, opening receipt and high-water are
retained. Restart requires one fault-evidence member to equal that seed's exact opening receipt;
unrelated older evidence refuses. ReceiptBook v2 encodes only the new case of a retained newer
high-water above the opening-epoch pair; ordinary books remain v1, new readers accept both, and
old readers reject v2 rather than dropping its fault. No network receipt encoding changes.

Registry recovery has a versioned typed payload inside the unchanged generic `RecoverySnapshot` v1.
It carries the full source pointers, overflow and pointer-key tombstones, selected receipt hash,
and excluded author-bound domain operations; `applied_ops` is the sorted source-operation id union.
The outer base-close is the close that opened the source (None at epoch zero). Generic collection
metadata arrays are empty: registry keys are not Studio random element ids. Snapshot identity omits
the ephemeral whole-source fingerprint, quarantine and quota-owner metadata. The exact aggregate
6-MiB cap is checked before payload allocation/persistence; decoding validates the full wrapper,
scope, canonical ordering, disjoint key sets, bounds and excluded-id membership in `applied_ops`.
`RecoverySnapshot` Debug now redacts content even when nested in a generic Option/Result. These are
vault-local records, not independently signed replay requests. Rewound whole-version records are
saved by the scoped registry adoption installer below. Pointer verification and Restore remain
separate operations. Repair-specific typed records and the bounded actor/bridge integration are
wired by the Gate 4 runtime; this recovery payload does not itself grant their authority.

Local editing uses two ordered barriers under the exclusive store borrow: validate the canonical
registry operation and current local author, save/flush its intent, then reload, apply and save/flush
the registry epoch. The nonce/envelope and captured concrete `expected_doc_id` are supplied by
the caller and MUST stay unchanged on retry. The id is checked before journaling and again before
the final gated edit; a retired-epoch retry refuses instead of creating a second edit after its
old log/markers were pruned. Deliberate author-owned replay targets the newly read concrete id.
`validate_local_edit` checks scope, canonical body, actor/membership, Open/epoch ceiling and any
retained-id conflict before journaling. It is not a storage or prospective projection permit.
`edit_or_reseal` repeats those checks and either authors normally through the typed projection
preflight or reseals the exact retained signed change, never reauthoring it against newer heads.
Because ids omit the body, a retained id's full envelope is compared even if no local ledger exists.

No ciphertext escapes until both records cross their barriers. A later failure keeps the already
saved intent for retry/recovery; a marker never retires it. Closing/Fault refuses both new local edits
and retries without adding intents. Restored intents must be replayed only by their original author;
this API accepts new local operations, not a foreign author's replay authorization. It prepares
ciphertext under the current MLS epoch but does not send it. The cooperative sender below owns
server-instance, membership, MLS and Open checks; native session cancellation remains its caller's
responsibility before live integration.

`replay_registry_intent` performs one bounded replay step from the saved ledger, without accepting
a body/nonce from its caller. The original author must equal the actual device, still a current
member. Unknown ids, missing/stale concrete epochs, Closing/Fault, malformed slots and mismatched
inventories refuse without new intents or outbound ciphertext. Both server and vault-intent
inventories are checked, including freshness, before the decision; every retained/staged recovery
slot is type-checked/accounted even for an exact retry. Prepared uses the normal two-barrier edit
path, preserving the saved envelope and returning ciphertext only after intent/epoch durability.

`RegistryReplayOutcome` is `Prepared(SealedOp)` or `Held(RegistryReplayHold)`; Debug redacts the
ciphertext/content. New authoring is held with `DeletedPointer` on current or retained/staged
tombstones, or `SupersededPointer` when a current admitted/overflow hint exceeds the saved Put's
epoch. Deletion takes precedence. Held retains the intent and source bytes, is not an ack or
finality/durability claim for that intent, and must not be immediately auto-looped. Registry keys
are stable and intents lack origin epochs: a deliberate later re-put can conservatively need
manual recovery. Missing deletion evidence after two-slot eviction is best-effort, not proof a key
was never deleted. No saved envelope is silently rewritten to "catch up" its hint.

An exact authenticated CURRENT signed-log match (full author/envelope, never just a marker)
instead reseals the original change unchanged, even after deletion or a higher hint. It cannot
overwrite newer state and is required to retry a Tombstone after a failed post-rename flush.
Scope, membership, Open, all recovery validation and both durability barriers still apply.
This one-step API neither schedules/sends replay nor retires intents, repairs forks or implements
Restore; those remain separate actor/transport/recovery work.

The optional `RegistryReplayPass` is a cooperative driver around that single-intent API, not a
worker or transport outbox. Begin checks current local membership and both ledger inventories,
then retains only that author's sorted saved ids, at most 10,000 / 320,000 id payload bytes in a
boxed slice. It does NOT read/flush the source or prove the captured concrete id is current/Open.
Every actual step reloads all enforcement state through `replay_registry_intent`. New intents are
outside the snapshot; disappearance of a selected id pauses rather than implying finality.

`RegistryReplayStep` is `Complete`, `Wait { retry_at_ms }`, `Paused`, `AwaitingSubmission`,
`Held { intent_id, reason, state }` or `Prepared { intent_id, ticket, op, state }`. At most one
actual replay runs per step. A monotonic 100-ms PER-PASS deadline is charged before calling replay,
including failed attempts. Checked deadline arithmetic refuses exhaustion before work, and Paused
is installed before any error/unwind can escape. Waiting/paused/complete/awaiting steps do no disk
work. This is neither a global rate limit nor a bound on how many passes the future actor creates.

Prepared waits for an exact `RegistryReplayTicket`; its private fresh allocation identifies ONE
attempt, so stale/cross-pass/duplicate acknowledgements cannot advance. `pass.submitted(&ticket)`
advances after the caller acknowledges local transport submission, not delivery. It retires nothing
and cannot establish that sending was authorized. `pass.retry_submission(&ticket)` invalidates the
ticket without advancing; the next eligible attempt reseals the same saved operation using the
existing current-member and Open checks. `pass.retry_failed()` resumes a paused id without resetting
its deadline or repairing budgets. No timeout skips work. Losing a ticket requires dropping and
restarting the pass; durable intents/logs preserve exact retry semantics.

`pass.progress()` reports selected/visited/submitted/held counts, with visited = submitted + held.
Complete means the original ids were traversed, possibly with holds, NOT that the current ledger
is empty, all edits were sent or any edit is final. Held advances once but preserves the intent for
explicit recovery. Dropping/restarting may revisit previously submitted work; it never retires it.

Passes are non-cloneable and bound to numeric server, full group/device, bucket, concrete epoch and
a stable private physical-mount token, separate from rotating budget freshness. Wrong mount/group/
device calls refuse without consuming the pass. This token is NOT a native unlock/server-incarnation
lease: explicit UI lock can keep the vault mounted. Raw pass consumers must cancel lifecycle-stale
passes and recheck session/incarnation/membership/MLS epoch/Open immediately before sending. No
ciphertext is retained in the pass; pass/step/ticket Debug redacts ids, scope and content.

`Server::{begin_registry_replay, send_registry_replay_step}` adds a cooperative sender. Begin takes
the store, numeric server, bucket, concrete document id and both inventories, then returns a private
`ServerRegistryReplay` bound immediately to this exact `ChannelSync` instance. Restoring even the
same group/device mints a new process-local token and refuses an old cursor before preparation.
The cursor exposes only `progress()` and `retry_failed()`, not raw submission tickets or packets.
One async step takes exclusive Server/store/cursor/budget borrows and returns
`RegistryReplaySendStep::{Complete, Wait, Paused, Held, Attempt}`. Attempt carries the intent id,
`Result<PublishSubmission, SyncError>` and saved registry state; Debug omits ids and content.

Preparation uses the Server's actual group/device/Clock/RNG through synchronous trusted-local
`ChannelSync::with_registry_context`, not caller-provided snapshots. Exclusive borrows remain held
through awaited dispatch, excluding interleaving changes to known local membership and the store
gate. This is not proof of remote currency or native UI-unlock authority. Immediately after
Prepared, a private guard owns the exact ticket: only Submitted advances; Duplicate, error, future
drop and unwind invalidate the attempt without skipping its saved id or resetting its 100-ms
deadline. No result retires an intent. A later attempt reruns store checks and freshly seals the
same saved operation. Cancellation after driver admission is ambiguous, not rollback.

`ChannelSync::publish_local_registry_once(expected_doc_id, SealedOp)` rejects wrong type/id/MLS
epoch, oversized ciphertext, non-current local membership, invalid signatures and nonlocal full
authors. It opens and validates the canonical registry domain envelope under the actual group,
then uses the current blinded DocRegistry topic and awaits `publish_once` without an outbox or a
legacy document-map entry. `SyncError::Publication` preserves the transport's typed refusal.
This low-level trusted API does not itself establish Open/durability; the Server adapter obtains
the packet from the checked store while retaining exclusive access. `RegistrySyncInstance` uses
allocation identity, not equality of token contents, and is neither persisted nor sent.

There is no autonomous worker, driver deadline, aggregate pass scheduler, native lock cancellation,
managed catch-up or automatic wakeup yet. The existing gossip-size limit can refuse
an otherwise accepted P1 operation; this slice changes no transport limit or wire format.

### Opt-in registry gossip receive (P1, not actor-owned yet)

`Server::watch_registry_epoch(&ServerStore, server:u64, bucket:u8)` synchronously returns an opaque
`ServerRegistryWatch`. It reads the checked local current epoch, falling back to deterministic epoch
zero only for an absent record; it creates no file and proves no remote currency. The handle binds
numeric server, physical mount, full group through the exact sync instance, bucket, concrete id and
a fresh installation generation. There is one desired watch per bucket (at most 256). Rewatching
even the same id clears its old queued packets and invalidates its old handle. Dropping a handle
alone does not unsubscribe; use `unwatch_registry_epoch(&watch)` or replace it. Revocation needs
only the exact sync/watch generation, not the old mount, so it still works after a vault reopen;
only ingestion requires the physical mount to match.

The next `sync_once` reconciles desired subscriptions before reading network events. Optional
`flush_registry_subscriptions().await` performs reconciliation without waiting for an event.
Current and retained routing-window topics are included without opening a generic document.
Reconciliation tracks each successful subscription and one uncertain in-flight subscribe, undoing
the latter on retry before recomputing desired topics. Unsubscribes likewise remove their local
subscription claim and retain an uncertain topic before awaiting, so a same-topic rewatch after
cancellation cannot remain silently unsubscribed. The retry flag remains armed across errors
and cancellation, and revoked watches reject traffic immediately, even before unsubscribe finishes.
This also fixes lost retry/cleanup ownership for interrupted ordinary routing subscriptions.

`sync_once` intercepts registry-tagged frames before legacy ingestion. Encoded frames above
256 KiB + 78 bytes reject before SealedOp decode; scope, current MLS epoch, AEAD, full current
signed author, local membership, canonical domain/bucket and exact watched blinded topic must
validate before enqueueing. A global pre-auth token bucket allows 50/s with burst 200, across ALL
senders, before cryptographic work. Verified full-author + concrete-document rows allow 10/s with
burst 50. At most 4096 rows exist, and only fully refilled rows are reclaimed; watch changes cannot
reset debt. Refill uses injected monotonic time, saturating arithmetic and no wall-clock credit.
The global ceiling also implies the design's per-device server ceiling but is intentionally stricter:
one sender can exhaust it for everyone. It is a bounded-work rail, not a fairness guarantee.

The inbox retains at most 16 compact SealedOps (16 x (256 KiB + 20) ciphertext bytes plus fixed
metadata), never the transport Bytes backing allocation or decrypted bodies. Thus at most 16
documents have queued/active validation work; the store drain itself is synchronous and serial.
`receive_registry_step(&mut ServerStore, &watch, &mut EpochStorageBudget)` consumes at most one
packet for the exact handle. It rechecks watch/mount/instance, current receiver/author and MLS
before calling the existing durable `ingest_registry_epoch` with the captured server/bucket and
actual group/device/RNG. It returns `Option<RegistryReceived { admission, state }>` only after the
store's barrier. Accepted, Duplicate, Quarantined and RejectedQuarantineFull remain distinct. No
network delivery receipt, local-author intent, or legacy accepted-op statistic is produced.
Watch/result Debug redacts scope/content. Low-level `ChannelSync::{watch_registry,
registry_watch_is_current, unwatch_registry, drain_registry_inbound}` are trusted local adapters,
not independently authoritative store APIs. Only their app wrapper checks physical-mount binding.

Errors/unwinds consume only the volatile packet and grant no acknowledgement; queue overflow,
invalid/stale packets and unregistered traffic are dropped. Past/future MLS epochs do not enter
legacy catch-up or past-key paths. Retrying the original author's saved operation or future managed
catch-up must recover drops; neither is automatically scheduled yet. Watches/inboxes/rate debt are
process-local and reset on sync restore; no wire or persistence format changes. Live actor/native
store ownership, lifecycle cancellation and automatic discovery/catch-up scheduling remain
unimplemented; the cooperative network adapters are described below. A rotated persisted epoch
needs a newly installed watch, never a retargeted old handle.

### Cooperative registry catch-up page serving

`Server::begin_registry_page_provider(&ServerStore, server:u64, bucket:u8)` returns an opaque,
non-cloneable `ServerRegistryPageProvider` with a random provider-local MAC key. It binds the
exact sync instance, physical mount, captured numeric server and bucket; it reads/creates no
document and subscribes no topic. Drop on runtime/mount replacement. This is not a native lock
lease, a network request registration or an aggregate provider-count limit.

`begin_registry_page_preparation(&ServerStore, &mut provider)` captures bounded authenticated
vault bytes and returns an optional opaque job. Release store/actor locks before awaiting
`job.rebuild()` on a Tokio worker; reacquire current lifecycle custody and call
`finish_registry_page_preparation(&ServerStore, &mut provider, result)` to attach it. No live
MLS/device keys enter the worker. Four process-wide slots cover captures, queued/running workers,
detached results and retained sources, including cancelled callers and remounts. Refresh drops
the old cache first and supersedes earlier jobs; it preserves the provider's cursor MAC key.
Actual absence returns None; capacity/corruption are errors. Attachment checks current membership,
runtime/mount, preparation generation and the exact complete authenticated saved record.

`serve_registry_page(&ServerStore, &mut provider, RegistryPageRequest)` reuses the prepared
read-only source and returns `RegistryPageOutcome::{Page, Restart, CheckpointRequired,
HistoricalAuthorizationRequired}` or an error. The request carries a full requester device id,
concrete doc id, at most 64 strictly sorted unique initial heads, optional claimed verified seed
hash and optional 81-byte opaque cursor. Runtime/mount and current local/requester membership,
field caps, cursor HMAC and expiry are checked before source I/O. The current concrete id and
seed match are checked against the prepared source. Each page rereads/unseals/hashes the bounded
complete saved record, including receipt book and gate, without replaying history. Cold/stale/
missing sources require explicit LOCAL preparation; they are errors, not wire Restart or empty
success. Corruption also errors and drops the cache. Fault refuses. Closing history may be read
without opening its gate. `has_prepared_source()` is local cache presence, not verified currency.
The network adapter likewise never starts a rebuild; its caller prepares before consuming work.

The low-level `RegistryPageProvider` uses HMAC-SHA256 over length-framed provider/requester,
full group/logical/type/concrete scope, initial heads/seed and a version-1 cursor payload:
`version:u8, frozen_count:u32, next_position:u32, issued_monotonic_ms:u64, prefix_digest:32,
mac:32`. Integers are big-endian. The prefix digest includes the seed hash and length-framed
signed envelopes in accepted-log order. This provider-local order is already dependency-complete;
it need not equal another peer's order. MAC comparison uses the library's constant-time verify.
The ephemeral key is zeroized on drop and must be reminted across runtime restarts. The fixed
ten-minute expiry is not renewed by continuation; wall-clock changes grant no credit.

Repeat the ORIGINAL heads/seed on every continuation. Unknown heads restart. The frozen count
and digest allow append-only growth or byte-identical source reload, but refuse changed prefixes.
Returned pages subtract the initial ancestor closure and advance by cursor position, including
already emitted dependencies. A requester with more than 64 heads can begin at [] (plus its
verified seed if rotated) and deduplicate repeats. A page contains at most 32 freshly current-MLS
sealed operations and 512 KiB summed `4 + SealedOp::encode().len()`; cursor/response envelope
bytes are extra. Any nonterminal page emits at least one operation. No plaintext seed, vault
snapshot, quarantined body or old ciphertext is exported. `next:None` means the captured prefix
ended, not that later edits do not exist or that the provider is current. Debug redacts identities,
scope, cursor bytes and content.

Missing removed-author operations in the REMAINING page range produce
`HistoricalAuthorizationRequired`, never omission or impersonation. Previously emitted cursor
positions and initial ancestors are claimed held history, so author removal after delivery need
not block later descendants. These are not possession proofs: a conforming requester derives its
heads/seed from verified state and continues only after persisting a dependency-complete page.

Saved-source reconstruction uses the applied change graph's metadata for Boolean dependency and
duplicate presence checks; queued changes and serialized metadata grant no admission. It also has
an internal exact-frontier optimization: after authenticating each operation and checking its
dependencies, the restore loop compares them with all actual current
Automerge heads. Only exact equality permits current-view property reads; other views retain
historical reads. The exact-frontier path need not reconstruct each dependency again for the
semantic validator's redundant presence check. No wire/snapshot field enables it, no prefix is
truncated, and all signatures, semantic checks, gate verification and final projection preflight
still run. See `P1-PERFORMANCE.md`
for measured costs rather than inferring latency from the byte cap. Gate 4 wires archived-Observed
authority admission and bounded automatic receiver scheduling through separate app-layer witnesses
and detached jobs. Cooperative durable receive, keyed head/seed exchange and explicit registry
installation are described below; none is authorized by the saved-source optimization itself.

The direct trusted-local page API imposes no aggregate call-rate limit. One prepared call rereads
the bounded saved record, then walks its bounded change index/ancestor sets. It grants no delivery
acknowledgement, intent retirement, saved mutation or finality. Network callers use the adapter below.

### Independently observed owner tenure

`ChannelSync::observed_owner_tenure_start() -> Option<u64>` reports local evidence about the
current designated committer. `Some(0)` is the locally observed founding tenure; None means
unknown, never an implicit zero. Only an actually applied owner change establishes a new start
at the resulting MLS epoch. Same-owner commits preserve both knowledge and Unknown. All inbound,
staged winner/loser/applier, synchronous removal, invite Add and companion Add paths observe the
actual group before propagating the helper's result, including an error following a merge.

The sync snapshot appends one length-framed version-1 tenure tail after direct-admission results:
`version:u8=1, observed_epoch:u64, owner:bytes, start:bytes`. Integers are big-endian; each `bytes`
has a u32 length. Owner is empty or the full 32-byte identity, start is empty or 8-byte epoch.
The body cap is 57 bytes. Observed epoch/owner must match the MLS snapshot exactly; a known
start requires an owner and cannot exceed that epoch. Missing tail alone loads as Unknown;
partial, malformed or trailing data rejects. New snapshots always encode the tail, including
Unknown. Older binaries reject the new tail; backward reading of old snapshots is supported,
not downgrade compatibility. Existing peer-address extraction stops before this appended data.

Current snapshots follow the tenure frame with the authenticated group-policy pin and durable-chat
state, then an optional member-finalization correlation frame. Its version-1 body contains a u32
count and at most 512 device/transport pairs (two length-prefixed 32-byte identities each; 36,869
inner bytes maximum). Canonical device order, unique peers, exact lengths and full consumption are
required. Absence loads an empty correlation map; malformed/unknown data rejects. Current P2P
permission, membership and descriptor conflicts are checked on restore. These are admitted retry
correlations only, with no live proof, addresses or dial authority. An older reader rejects the
new trailing frame, even with zero entries; reopening after a new write requires the new reader.

Welcome joins start Unknown, even if the new device fills the lowest leaf and becomes owner.
Legacy upgrades and such owners may remain Unknown indefinitely across same-owner commits.
Do not recover availability by assigning the current epoch or copying a receipt's own tenure.
The observation is not a publication permit: a proof publisher must flush this exact
MLS snapshot and the irrevocable owner decision, check fault/current membership, and recheck
tenure at signing/submission. The cooperative publisher below implements that boundary; the
getter alone issues no proof or editing lease.

### Keyed registry receipt-head discovery (cooperative, kind 21)

`Server::watch_registry_head(store, server, bucket)` registers a logical registry bucket without
loading/creating a file or subscribing to an epoch topic. `unwatch_registry_head` revokes its
exact runtime/generation even after a mount closes. A watch binds the physical mount and captured
numeric server. It survives registry rotation; replacement drops its queued requests, not rate debt.

`Server::request_registry_head(peer, bucket)` requires an already bound current full-member
endpoint before disclosing the key. Sync derives the logical key and mints a fresh nonce from
the injected RNG on EVERY request. The inner bytes are `v:u8=1, type:u16=18, key:bytes32,
nonce:bytes16` (59 bytes, hard pre-parse cap 256); integers are big-endian and bytes are u32-length
framed. Existing authenticated-request framing binds kind 21, group, current MLS epoch, actual
transport requester, signature key, timestamp, nonce and entire inner query. No concrete epoch
id is required. Unsupported/refused empty responses mean None, not an empty document or fallback.

`ReceiptHeadAnswer { receipt, repair, proof }` encodes `v:u8=1` then three length-framed optional
records in that order; empty fields mean None and each non-empty canonical record is at most
1024 bytes. The answer cap is 3085 bytes, plus 108 bytes for the signed response envelope. The
`catcoms/receipt-head-response/v1` transcript binds the complete query, requester auth, group,
provider transport and answer. Caps apply after transport frame buffering, before copying or
parsing records. Scope, trailing bytes and proof/receipt hash mismatch reject. Fresh proof
acceptance also requires the response signer to be the current owner, the exact internally minted
nonce/full requester, and independently known tenure when available. Repair records remain hints,
not authority by themselves. The Gate 4 provider can return its exact durably applied repair; an
absent or ineligible repair is encoded as None and never synthesized from a report.

`Server::prepare_owner_head_snapshot(store, server)` is EXPLICIT LOCAL persistence work: it saves
the current whole-server snapshot and returns `ServerOwnerSnapshot` only after its durable write.
Never invoke it as a consequence of a remote query: legacy whole-server serialization is not
bounded by P1's per-query budget. The permit binds runtime, MLS epoch, full owner, independently
observed tenure, mount and numeric server. It can be reused across buckets until any of these
changes. Unknown tenure or save failure yields no permit. Runtime/lock ownership discards it on
lifecycle replacement; Gate 4's actor runtime schedules that lifecycle under the same scope fences.

`serve_registry_head_step(store, watch, optional_snapshot, budget)` drains one authenticated
request. It never serializes or writes the whole-server snapshot. Source/journal reads check the
complete inventory; a disappeared indexed file or corrupt/faulted source cannot turn into None.
The owner prefers its pending decision over published state. A fresh proof requires a current
snapshot permit and EXACT agreement with the checked source head; otherwise the selection is only
a hint, never a fresh proof of an older fallback. Before signing, the source file and parent flush
and the exact journal choice is re-saved through accounted persistence. Failed/uncertain writes
send no success and require budget reconciliation. Signing/handoff recheck request lifetime and
authority after synchronous I/O. A checked owner-proof handoff now durably completes that exact
publication attempt; a failure in this later completion cannot retract the response. Discovery
never changes the source, retires intents, prunes history or installs a checkpoint. The proof says which receipt the owner
selected now, not that its seed is available/verified, and provides no lease.

Per runtime, head discovery independently retains at most eight requests, one per full requester,
with a fixed five-second queue lifetime; preauth is 10/s burst 20, requester service 1/s burst 2
with at most 4096 debt rows, and aggregate source work 2/s burst 4. Registrations are at most 256.
Four outbound request permits remain charged until transport actually releases them after
cancellation. The receiver deadline is ten seconds and is checked even if a ready response wins
the timer race. These limits are separate from registry-page limits and reset on process restart.
The saved registry rebuild is bounded by its existing epoch cap, not a constant-time operation;
maximum-source latency remains an acceptance check before automatic scheduling.

### Expected-hash registry seed exchange (cooperative, kind 22)

`Server::watch_registry_seed(store, server, bucket)` / `unwatch_registry_seed(watch)` register
logical buckets with runtime/watch-generation/mount/server binding, independently of head and
operation watches. `serve_registry_seed_step(store, watch, budget)` drains at most one bounded
authenticated request through the checked vault source. A missing bucket or mismatched concrete
id/hash returns unavailable. A lost indexed file, corruption or Fault is an error. The provider
reads the installed opening seed, even during Closing; the latest next receipt is not evidence
that its seed is installed. No generation from close candidates, fallback lookup, source write,
head advancement or owner-journal publication occurs.

`Server::discover_registry_seed(store, server, peer, bucket).await` first reserves retained capacity,
then performs fresh keyed head discovery. It returns None for unsupported/refused transport,
`ServerRegistrySeedDiscovery::Hint(ReceiptHeadAnswer)` for provisional records, or
`Selected(ServerRegistrySeedFetch)` for a current owner's verified selection. The opaque non-Clone
pass contains immutable verified receipt provenance minted inside actual kind-21 verification;
there is no constructor accepting public receipt/proof fields. It captures runtime, current MLS,
full requester/owner, tenure, per-bucket supersession token, mount and numeric server. Another
fresh owner selection for that bucket revokes prior passes, including one selecting the same hash.
Raw `request_registry_head` calls participate in this supersession too. Hints do not revoke.
This cooperative discovery API still holds its `&ServerStore` borrow across the await, although
it reads only the mount token. It is not yet a detached actor job; fetch itself borrows no store.

`fetch_registry_seed_step(pass, peer).await` attempts a fetch from a separately proven current
member endpoint. True means exact typed seed bytes are retained in memory, not installed or
currently authoritative. False means unsupported/refused/unavailable, never an empty seed.
`registry_seed_ready(store, server, pass)` additionally checks runtime/MLS/owner/supersession,
expiry and exact mount/server now; it is not a settlement chip or a lease. The sync-only trusted
`with_registry_seed(pass, callback)` rechecks context and lends the immutable receipt, verified
seed, bucket and tenure under exclusive sync ownership. `with_registry_seed_selection` performs
the same check but permits absent seed bytes, so receipt/fault persistence need not wait on a
provider. Neither callback alone is a store API. Discovery/fetch creates no receiver epoch or recovery.

`Server::install_registry_seed_step(store, server, pass, budget)` is the explicit accounted vault
transaction. It rechecks the physical mount/numeric server and fresh selection at entry, then holds
exclusive sync/store borrows throughout synchronous persistence. The receiver's injected runtime
Clock supplies recovery time; caller or peer timestamps cannot extend freshness. It returns
`(RegistryAdoptionOutcome, EpochRegistryState)` only after the corresponding save/flush barrier:

- `AwaitingSeed`: full source and selected receipt saved Closing; expected seed still absent.
- `RecoveryPending`: full source remains Closing while a staged eviction warning waits.
- `Fault`: conflicting receipt evidence saved independently of missing/invalid seed or recovery.
- `Stale`: an older same-tenure selection did not replace local high-water evidence.
- `Installed`: typed whole-source recovery saved before atomic successor replacement.
- `AlreadyInstalled`: actual successor flushed without reseeding, even if it has newer edits.

Invalid inventory (including a missing indexed source), wrong typed seed or failed/uncertain I/O
returns an error, not a success label. Recovery must be typed and inventory-matched; existing
warnings are never reset by retargeting. A restarted/expired pass requires fresh head discovery
and seed fetch to resume. Exact opening retries need no seed bytes and do not touch recovery.
Adoption retires no intents: a seed value alone is not evidence an author's operation was final.
The caller must explicitly watch the installed concrete epoch and begin a fresh receive pass;
old watches and already queued old-epoch pages cannot save into its successor. This is neither a
lease nor automatic scheduling. Existing conservative per-record/reserve limits still apply;
settlement progress at the full server quota is not yet guaranteed.

Query v1: `v:u8=1, type:u16=18, logical_key:bytes32, concrete_id:u128, seed_hash:bytes32` (91 bytes,
cap 256). Integers are big-endian and bytes u32-length framed. The authenticated request binds
kind 22, group, current MLS, timestamp, nonce, requester key and actual requester transport.
The expected hash is an Automerge change hash, NOT a blob CID. The signed response uses
`catcoms/registry-seed-response/v1`, binding request auth, actual provider transport, exact query
and sealed body. The standard `key:bytes32, signature:bytes64, body:bytes` envelope costs 108 bytes.
An empty signed body means unavailable. Otherwise it is existing `encode_sealed`: nonce:bytes24
and ciphertext:bytes, with plaintext padded via `OP_PAD_FLOOR=512` / `OP_PAD_CEILING=1048576`.
The raw seed cap is 2,097,152 bytes; sealed body cap 2,097,204 and response cap 2,097,312. Limits
apply after transport frame buffering, before copying or decrypting the body. Canonical padding
and expected raw hash/checksum reject before Automerge parsing; exact change metadata and typed
registry projection validation follow. Other members can re-seal the same seed in current MLS.

There are four retained passes per runtime, acquired before head discovery. Each owns at most
one seed, has a fixed 60-second receiver-monotonic lifetime and at most three attempts spaced
one second apart. Invalid replies and cancellation spend attempts. Revocation/expiry does not
free capacity while a caller holds the old pass. Four independent outgoing transport slots follow
driver termination, not caller cancellation, and each request expires after at most ten seconds.
Provider limits: 256 logical watches, eight five-second metadata requests, one per full identity,
10/s burst-20 preauth, 1/s burst-2 per requester (4096 debt rows), 1/s burst-2 aggregate source work.
Watch replacement does not reset rate debt. Crypto/parser temporaries and a bounded source rebuild
are additional to the four retained raw-seed bodies. Provider responder handoff is not delivery;
the four outgoing client slots do not account for provider transport response buffers. Automatic
actor/lock scheduling is connected through the Gate 4 detached runtime. Dense-source latency
acceptance remains unfinished and is not implied by the byte caps.

### Authenticated registry page exchange (cooperative, kind 20)

`Server::request_registry_page(peer, RegistryPageQuery)` requests exactly one unadmitted page.
The endpoint must already have a transport-bound proof for a current full device identity;
candidate discovery is not permission to disclose registry identifiers. The requester signs
with its actual device. Kind 20 uses the existing authenticated-request envelope, including
actual requester transport peer binding. Current MLS epoch and exact current member public keys
are required at queue and source-read time; old request kinds retain their compatible transcripts.

The version-1 inner query is canonical big-endian:
`version:u8=1, bucket:u8, doc_id:u128, head_count:u8, heads:[bytes32], seed:bytes, cursor:bytes`.
Every `bytes` field has a u32 length prefix. Heads are strictly increasing, unique and at most
64; seed is empty or 32 bytes, cursor empty or 81 version-1 bytes. No trailing data is accepted.
The inner cap is 2444 bytes and authenticated body cap 2588 bytes (plus one kind byte).
Requester identity is derived solely from the verified outer signature, never a body field.

`run_once` queues requests only for an exact installed registry watch. There are at most eight
pending responders per sync instance and one per full requester across all buckets, with a
five-second monotonic admission lifetime. Replacement/unwatch drops that bucket's queue.
Global pre-authentication work is limited to 10 requests/sec, burst 20; each verified full
requester gets 1/sec, burst 2, with at most 4096 debt rows. Replacement and cancellation do not
reset debt; only fully refilled rows are reclaimed. Source callbacks additionally share a 2/sec,
burst-4 rail across all watches. Expiry is swept on enqueue/drain; stale records can remain
bounded in an idle queue but can never be served after expiry. Refusals/errors drop the responder.

`Server::serve_registry_request_step(store, provider, watch)` drains one request through the
checked saved source. The provider must match the watch's captured numeric server, bucket,
runtime and physical mount. Scope checks happen before queue consumption; current membership,
MLS epoch, freshness, watch generation and service budget are checked before source I/O.
`None` means no eligible work, including throttling. `Some(())` means a response was handed to
the responder, NOT delivery. Cancelled requesters may still cause bounded source work because
Responder does not expose cancellation. No source mutation, intent retirement or generic ack occurs.

Answer bytes are `version:u8=1, status:u8`. Status 1=Restart, 2=CheckpointRequired and
3=HistoricalAuthorizationRequired end there. Status 0 adds `op_count:u8`, length-framed
SealedOps and one length-framed optional cursor. At most 32 ops and 512 KiB of framed ops are
allowed; each op must match DocRegistry, concrete id and current MLS epoch. Empty nonterminal
pages reject. Signed framing is `[provider_pubkey:bytes32, signature:bytes64, answer:bytes]`.
The answer cap is 524376 bytes, signed response cap 524484 bytes. The latter is checked after
the transport has buffered its globally bounded frame but before payload copies/signature work.

The response signature uses `catcoms/registry-page-response/v1` in the existing length-framed
signed-response transcript (group, requester key, timestamp, nonce, request epoch), with a bound
bundle of length-framed actual provider PeerId, entire canonical query and entire answer. The
client requires the same full device that proved the selected endpoint. Tampered, relayed or
cross-query responses cannot become a page. An empty unsigned response means unsupported/refused,
not an empty document; there is no legacy catch-up fallback. Decrypted author/projection/DAG
admission is still the durable receiver's job; it must save all operations before using `next`.

One outbound request has a ten-second injected-clock deadline. Four fixed per-sync permits are
retained by `RequestCancellation` accounting until the transport actually releases its work;
dropping or timing out the caller publishes cancellation but does not recycle a live stream's
permit. No retry, durable receive cursor, actor/native scheduler or receipt/seed discovery is
provided by this exchange alone.

### Durable registry receiver continuation (cooperative)

`Server::begin_registry_receive(store, watch, peer, budget)` checks the exact runtime/watch,
numeric server/bucket, physical vault mount and proven current provider device, then reserves
one of four live receiver permits before I/O. It verifies/flushes the saved Open epoch against
the sole complete storage budget. An absent deterministic epoch zero remains absent. The pass
captures sorted saved heads (empty when there are more than 64) and the verified seed hash.

`fetch_registry_receive_step(pass)` requests at most one page with no vault borrow or write.
`persist_registry_receive_step(store, pass, budget)` validates the whole dependency-ordered page
in a detached epoch and saves it through one accounted atomic replacement before advancing its
cursor. An invalid middle op saves none of the page. Exact duplicates sync unchanged bytes;
even a terminal-empty page verifies current Open/id, inventory and flushes held bytes. Uncertain
writes pause with the same page/cursor retained; reconcile accounting before explicit `retry()`.
MLS advance discards stale ciphertext into RestartRequired, without saving or advancing.

States are Ready, PageReady, Paused, PrefixComplete, RestartRequired, CheckpointRequired,
HistoricalAuthorizationRequired and Stopped. Only Paused is retryable; a pending page retries
storage, otherwise network. Cancellation arms Paused before awaiting and never refunds work.
Initial unknown heads can cause a single empty-head fallback on Restart, preserving the verified
seed, provider, lifetime and attempts. Restart after any received page is held, not a reset loop.
PrefixComplete describes one provider's frozen prefix, never currency, finality or delivery.

Each pass holds at most one 512-KiB framed page and a private 81-byte cursor, with a fixed
ten-minute receiver-monotonic lifetime. Request and persistence attempts each pace at one second
and cap at 20001; received work caps at 20001 pages, 20000 operations and 16 MiB framed bytes,
including duplicates. Authority/watch replacement stops retained passes but does not free their
four-slot ownership until Drop. Current full requester/provider identities recheck before work
and after network; persistence also rechecks physical mount and current MLS. Dropping/restarting
loses traversal only: new passes derive saved heads, never trust a durable remote cursor. These
are per-runtime/pass bounds, not the future actor's aggregate scheduling or UI-lock policy.

### Registry persistence and inventory constraints

Public receipt fields and ciphertext are capped before encoding/decryption. Changed state uses
an accounted atomic replacement; identical pre/post mutation snapshots instead sync the unchanged
authenticated file and parent. Both snapshots use the restored current owner: refreshing this
derived quota owner alone needs no copy at the content cap. Actual old bytes remain accounted and
flushed, and each restore derives the owner again. Failed writes, flushes or unwinds grant no
success and poison accounting until reconciliation. A loaded state alone grants no acknowledgement
after an uncertain rename. The existing durability model remains file sync plus Unix/Windows
parent sync.

Peer-writable history, seed and metadata charge ordinary content. Only exact receipt-book growth,
the opening receipt and the optional gate receipt hash charge protocol allowance; an owner seal
therefore remains admissible at the content ceiling if protocol/settlement headroom remains.
`RegistryEpoch::validate_vault_snapshot` shares full restart validation but returns ONLY that
computed receipt byte count. It requires authenticated local bytes, not a current owner, and
grants neither an editable object nor network authority.

`scan_epoch_storage_with_registry` and `cleanup_epoch_storage_staging_with_registry` opt into
`EpochInventoryCoverage::RecoveryOwnerReceiptsIntentsAndRegistry`. Older coverage stays unchanged.
`EpochRecordKind::Registry` and progress `registry_records` identify this fourth family; cleanup
keeps the same coverage through its rescan and also invalidates intent freshness tokens. Final
records are never cleanup targets. Unpublished registry temporaries conservatively charge content
regardless of their intended mutation; a receipt-copy orphan at the content ceiling may require
explicit cleanup before reconciliation. Unresolved ownership still blocks server composition.

These APIs require the caller's sole complete server budget; inventory is not a continuing write
lease. Checked installation/retirement and single-intent replay are implemented at the store layer.
The cooperative adapters supply live gossip, durable paged catch-up, keyed registry head/seed
exchange and recovery-first registry installation, not autonomous scheduling or actor/Studio wiring.
Each mutation rebuilds a
bounded saved graph (local editing also checks the source before journaling); the receiver applies
the ingress rails above, while aggregate actor-owned scheduling remains to be integrated.

`get_delivery(server,channel)` and `delivery-changed` both carry the actor-issued `revision` beside
the complete bounded `states` array. The webview accepts only a strictly newer revision for its
current server/channel view, so a delayed query completion or event cannot replace fresher receipt
evidence. Revisions are process-local ordering tokens, not persisted delivery evidence.

Diagnostic events similarly carry their capture-time `capture_mode` and `capture_epoch`. Before a
Safe event enters the hub, literal `AddressValue` bytes are removed, arbitrary `SafeText` and legacy
`BridgedMessage` values are replaced by fixed typed placeholders, runtime field names become ordinal
slots, and targets are reduced to a closed component-root allowlist. Later viewer changes therefore
cannot recover those discarded strings. Every rendered row carries its capture mode and epoch;
mixed-history reports name both the current setting and all epochs actually present.
Native event envelopes use `__seq`, `__ord`, `__gen`, optional `__trace`, and optional
`__trace_proof`. Webview-origin trace hex is untrusted and is reduced to a session-local token before
ring admission. `__trace_proof` is an opaque, trace-bound MAC under the diagnostic session salt; it
allows an unchanged native trace to return through `record_ui_events` without becoming
`H(H(trace))`. It is neither diagnostic data nor authority, is never persisted/rendered, and a
missing/invalid proof causes normalization rather than trust. After Tauri has decoded an invoke's
JSON body, structured UI commands retain at most 256 events and 32 ordered fields per event;
omitted fields increment the canonical row's dropped-field count. This is a ring/command work bound,
not a pre-parse IPC byte limit.
The optional `catcoms-log` debug file is a separate raw tracing sink, not an export of this Safe
ring. It can retain arbitrary native tracing and frontend console/error prose—including names,
message fragments, paths, URLs, tokens, serialized objects, and stacks—whenever a call site emits
them. Its rate, line, queue, rotation, and session-size bounds limit work and retention; they do not
provide content minimization. Users must review that file before sharing it.
`set_capture_mode` preserves per-section levels, while the separate `reset_section_capture` command
restores recommended levels. Turning capture Off stops new admission but does not retroactively erase
bounded history. Local Copy/Save reports are honestly labelled and receive validator disclosure
findings. `open_public_diagnostics_issue` accepts no webview payload: native code renders the ring
through a canonical allowlist, validates it, builds the fixed tracker title/body/URL, and launches
that exact URL atomically. Targets, wall-clock time, addresses, runtime field names, user prose and
legacy tracing events are absent from its report by construction. Each included public row states
its capture mode and epoch, so a mixed-history clipboard fallback cannot imply one privacy setting
for bytes admitted under another. Only the URL excerpt is bounded;
when it is shortened, the exact full publication envelope is returned for clipboard review.

The version-1 UI-continuity JSON retains the required `drafts` and `readMarks` objects and may also
carry `statusCursors` plus bounded per-server `fileTrustPolicies`. Each file policy is local to this
installation (`on-demand`, `specific` with exact authenticated full device identities, or `everyone`),
vault-sealed with the other continuity state, and never enters group replication or the wire.
Missing/malformed policy data decodes to on-demand. It governs passive media fetch/decoding only;
an explicit Load/Play/Open/Download action is a separate user grant. Third-party HTTP(S) image
URLs always require that explicit grant because they have no authenticated file origin.

`lock_session(ui_state_json)` closes the native UI-session boundary unconditionally and resolves to
`{ continuity_error: string | null }`. A non-null error means locking completed but the final bounded
continuity snapshot did not persist; it is deliberately not an IPC rejection, because the webview
must distinguish confirmed locking from an ambiguous bridge failure. Ctrl+L retains its immutable
snapshot. `close_vault_window(ui_state_json, discard_continuity_error)` repeats the idempotent lock
under the same native commit mutex and owns the lock-before-destroy ordering. The newest exact
snapshot is registered in a native pending transaction before either lock waits on the session
mutexes, so a snapshot-less close after a webview remount consumes that transaction and its outcome
instead of overtaking it. The first continuity failure leaves a confirmed-locked warning visible;
repeating close acknowledges losing only that latest screen snapshot. An ambiguous bridge failure
destroys the main webview directly or restarts the process rather than presenting an unverified
visual lock. Unlock waits for any outstanding Ctrl+L request before authenticating a new generation.
If native locking retained a validated snapshot after a write failure, unlock retries those exact
bytes under the same commit boundary and keeps IPC locked while persistence is still unavailable.
A newer lock generation is never retired by an older unlock attempt. Malformed snapshots are not
retryable: the first unlock surfaces their loss and a deliberate repeat acknowledges only that
latest invalid screen state.

New file-index rows append `signer_key` and `signature` fields. The signature domain
`catcoms/file-entry-attestation/v1` length-prefixes the stable group id, name, claimed author,
normalized path, and encoded `FileManifest`/legacy `FileRef`. Readers recompute the signer device
fingerprint, require it to equal `author`, and verify the signature before exposing
`author_verified=true` plus the signer's full `DeviceId`. The eight-hex-character fingerprint is
display-only; `specific` authorization compares the full identity. Missing fields are the
backward-compatible legacy shape and remain downloadable, but a `specific` local trust policy must
not auto-load them. Readers and writers cap the index at 256 rows and bound each signed field before
clone/decode/verification, containing malicious replicated-index work.

`ServerNet` record version 3 adds a reconnect-policy tag after the version-2 switchboard flag:
`Disabled`, `AuthorizedPeer(peer_id)`, or `LegacyPending`, followed by at most two
`ReconnectRoute { peer_id, address }` rows. A row is valid only under `AuthorizedPeer` and must name
that exact peer. Version 4 appends an optional `pending_recovery_peer` plus the signed code's
absolute expiry. Versions 1 and 2 decode with an empty route list and `LegacyPending`; version 3
decodes with no pending recovery. Without authenticated P2P permission, helper/reply/switchboard
admissions retain `Disabled`, while a successful direct admission permits only its named inviter
as `AuthorizedPeer`. Version 5 adds `MemberMesh` for authenticated P2P groups; version 6 retains up
to eight current members with two routes each inside an exact 8-KiB encoded route budget. Each
address is capped at 512 bytes and the
entire record remains vault-sealed and atomically replaced. Every `ServerStore` record uses the
same durability primitive: write and sync a sibling staging file, rename it over the destination,
then sync the parent directory on Unix and Windows. Abrupt termination before rename therefore
retains the complete authenticated predecessor; after rename readers see the complete replacement. Staging
siblings are destination-specific, unique per invocation and opened with create-new semantics, so
concurrent record types cannot alias and a pre-planted symlink is not followed. A parent-directory
sync failure is reported distinctly as `CommittedButNotDurable`: the replacement is already visible
and a retry is safe. Logical read-modify-write operations still require serialization to prevent a
stale last writer from replacing newer state. `ServerStore::open` additionally acquires a
non-blocking OS session lock before unsealing and holds it for the store's lifetime. The actual
guard additionally supports a resource-only `VaultPhysicalWorkLease` for already-admitted running
I/O: its private shared File keeps that SAME OS lock until the last physical job drains, even
after Store destruction. It exposes no keys, File/path, mount, admission or Current authority;
inert debt/observers must never retain it. The actual source-worker consumer remains a separate
integration gate. [Lease contract and four UNRUN tests](communication-recovery/VAULT-PHYSICAL-WORK-SESSION-LEASE.md).
A second
desktop process therefore receives `VaultBusy` instead of mounting duplicate MLS, invite-ledger
and transport actors from the same snapshot. Normal last guard/physical-loan drop and abrupt
process termination release the OS lock. An explicitly UI-locked webview re-authenticates with `verify_passphrase`, under the
short vault transaction lock, rather than trying to mount a second `ServerStore` in its own native
process; a wrong passphrase still leaves the IPC boundary locked.

The rows are installation-local: they never enter the group snapshot, PEX, rendezvous, or webview,
and reconnect diagnostics retain route shape rather than the private coordinate. Reload installs
them into `ChannelSync`, which reparses the canonical terminal peer binding, permits literal-IP raw
TCP/QUIC (including private/loopback) but rejects DNS, relay, WebSocket, link-local, multicast,
unspecified and IPv4 0/8 or 240/4 hosts, requires exactly one current roster record to claim that
transport peer, skips live/self peers, and spends the same process-wide endpoint scheduler as other
untrusted recovery dials. Every completed admission makes one bounded connected-only PEX request
before the first post-join snapshot. Direct admission can thereby retain the descriptor needed
by its sealed route; reply/helper admission learns records without acquiring route authority.
On the discovery cadence, an authorized record may refresh only that inviter. `LegacyPending` may
promote once only when the group has exactly one other member and exactly one unique live member
claim; its captured route must additionally be private/loopback. A non-empty observation replaces
and installs the bounded hints; an empty observation does not erase them merely because the remote
app is closed. These narrow migration rules apply to legacy groups. Authenticated P2P admission
also performs a connected two-way signed member-finalization exchange, which can prove the
callback dialer's peer before immediate close. Its bounded capture worker retries unfinished
observed members without granting authority to an unverified endpoint.

Orderly close performs local capture only: unfinished peer verification is saved retry work and
does not require a network response. The final actor barrier still saves accepted history before
freezing; failed local snapshot/network writes or stale custody refuse close. Initial admission
and restored-server projections expose an absent saved outgoing route without claiming the group
cannot reconnect: inbound connections and discovery may still recover it. See
[the offline-close contract](communication-recovery/OFFLINE-CLOSE.md).

Applying a member recovery code first verifies its group, signature, current roster membership,
exact unique device→transport record, deadline and route grammar **without dialing**. While the UI
session commit gate is held, the desktop atomically seals only that peer and deadline as pending;
the previous `ReconnectPolicy` and proven routes remain intact. Applying then repeats validation
and submits scheduler-charged dials. A coalesced worker installed for both new and restored servers
may promote the pending peer only before the deadline and only from this process's bounded recent
outbound Noise-authenticated route evidence. Establish+close therefore cannot erase proof before a
vault wait completes. Promotion atomically changes `ReconnectPolicy` and installs the exact route;
a pasted candidate alone never becomes durable. Recovery may retain a safe public direct literal,
while ordinary legacy migration remains private/loopback-only. The Tauri commands are
`mint_member_recovery(server) -> {code,expires_at_ms,candidate_count}` and
`apply_member_recovery(server,code) -> {fingerprint,submitted_routes}`. A successful apply result
means bounded dial attempts were submitted, not that the member is connected.

`storage_health` counts a chunk as verified only after its storage seal/content address and the
file-layer decryption both succeed. `repair_storage` explicitly fetches repairable missing or
unreadable referenced chunks over the authenticated blob path and verifies again; `has()` alone
must never short-circuit repair. Over-cap contradictory exact references remain unreadable without
a fetch because the same content address cannot reconcile different wrapped keys.

The Tauri `get_storage_health(server)` command adds a cached, deduplicated inventory projection:
`checked_at_ms`, unique/logical/local-estimated/pinned totals, category rows, the ten largest
files, and `local_files`, the deduplicated files whose complete encrypted chunk set is held by this
installation. The Storage pane can pass one of those rows through the existing authenticated
`save_group_file` path. That explicit “Unlock copy” action verifies/decrypts the managed chunks and
creates a separate, non-overwriting plaintext Downloads file; it does not alter or remove the
vault-encrypted copy. Its final no-replace publication and reveal are authorized by the exact unlock
generation that began the export; locking, then unlocking again, cannot revive the old operation.
Chunk health is keyed by the exact encoded `FileRef`, and the inventory joins
that verdict to the exact manifest in one actor snapshot; a reused ciphertext or plaintext CID
cannot borrow another row's successful verification. `StorageHealth.resolvable_manifest_versions`
contains exact digests admitted by the shared bounded manifest resolver; this is compatibility
metadata, not a possession verdict. Inventory selects a complete exact-verified local variant only
when all differing same-CID manifests are compatible, so a healthy repair can appear in `local_files`
alongside an unavailable original. Incompatible sets stay excluded. Authentication attempts are
capped at four distinct exact references per ciphertext
CID; a larger contradictory set fails that CID and every dependent manifest closed instead of
multiplying large-blob decryption work. It performs at most one ordinary scan per server per
unlocked UI session (the cache survives HMR but explicit lock clears it). Cache publication is
bound to both the exact UI generation and process-local server incarnation; a removed/reinstalled
server id cannot inherit a late old scan. The webview applies the same unlocked exact-view gate to
deferred results. Only `repair_storage(server)` replaces that cache after its mandatory post-repair
verification.

Media presented to the WebView uses an exact inert MIME allow-list and must have a matching common
image/audio/video container signature in authenticated chunk zero; SVG, mismatches and unrecognized
containers receive a bodyless scheme denial instead of relying on `application/octet-stream` or
`nosniff`, because media elements may still sniff an opaque response. The validated head and each
decrypted chunk cache are bound to the complete sorted set of current encrypted manifest digests
(single-manifest identities retain their prior digest). Up to four variants may coexist only if
total size, MIME and ordered plaintext chunk CID/size/MIME agree. Every request re-resolves this set,
and each fallback is independently opened against its own exact reference, so a claimed plaintext
CID cannot inherit a stale MIME decision. Downloads, plans and media share this resolution policy;
all local alternatives are tried before bounded sequential provider attempts. Upload dedup requires
complete verified local possession; otherwise publication retains fresh staged chunks and posts an
attested repair. Only a verified local-device row at the same name/path/CID can be replaced, preserving
its expiry. A new repair row has a fresh default expiry. No wire or persistence encoding changes.
Every head/chunk cache access and URI-responder publication is bound to the initiating unlocked UI
generation; explicit lock clears cached plaintext and a delayed actor read can publish only a
bodyless denial afterward. Plaintext exports report `contentValidation` as `matched`, `mismatch`,
`unrecognized`, or absent for a
non-media file after inspecting a fixed 64-byte prefix. This is bounded type evidence, not full
bitstream validation or a claim that the platform decoder/external application is safe.

Moderation uses one server-wide `DocType::Moderation` document (`doc_id=0`). Events and votes have
their own canonical, group-bound Ed25519 signatures in addition to the replicated-op envelope.
Warning evidence is a bounded immutable message snapshot. Readers separately expose signature
validity and authorization; signer→origin attribution and the current owner-signed role state are
checked before an event can affect the honest UI. Votes are one current origin identity per case;
departed identities remain attributable but are ineligible for the live tally. Votes are advisory.
Only `resolve_kick_case(remove=true)` by the owner reaches the existing
protocol-enforced MLS removal path.

The bridge's `create_backup` snapshots every actor, persists the registry/snapshots, then copies
the sealed store into a fresh non-overwriting directory under Downloads while holding the store
lock. It refuses symbolic links and special files. This is an encrypted export under the existing
vault secret, not a secret-reset mechanism; automated restore is deferred until it can run while
locked with staged verification and rollback.

The bridge's `change_vault_secret(current_secret,new_secret)` holds the store mutex and calls
`ServerStore::change_passphrase`. The storage layer authenticates the current wrapper and atomically
rewraps the unchanged root DEK under a fresh salt/nonce. A sibling OS file lock serializes both
first creation and rewrap across desktop processes; unique create-new staging, file sync, rename and
Unix directory sync then publish the wrapper without shared-temp aliasing. Lock contention fails
promptly as `VaultBusy` so a suspended process cannot hang another app's unlock command. This short
transaction lock is distinct from the lifetime installation lock described above. Existing derived
data keys do not rotate; older exported vaults remain bound to their old secret.

New and replacement vault secrets are non-empty and capped at 4096 bytes before Argon2 work. Vault
wrapper v1 feeds that bounded secret directly to Argon2. For compatibility only, an existing v1
wrapper may be opened with a 4097..65536-byte legacy secret; the first successful open atomically
rewrites the fixed-size wrapper as v2, which domain-separates and BLAKE3-normalizes that long secret
to a fixed KDF input. Secrets above 64 KiB are rejected. This migration is intentionally
forward-only: a v1-only older binary does not understand the v2 wrapper, so a user who triggers the
legacy-long migration must return to a v2-capable build rather than roll back. Both versions are
exactly 89 bytes; other lengths are rejected before allocation/decryption.

---

## 10. Channel deltas & unread state  *(catcoms-app / Tauri bridge / desktop)*

```rust
pub struct ChannelChange {          // WHAT moved, carried by every ChannelUpdated
    messages_appended: bool,        // a message id that was not there before: a real arrival
    messages_changed: bool,         // the log re-rendered without one: edit/delete/reaction/pin
    topic: bool,
    jukebox: bool,
}
pub enum AppEvent {
    SnapshotNeeded,                 // native snapshot request; no rendered change or completed-save claim
    ChannelUpdated { channel: u128, change: ChannelChange },
    /* … */
}

pub struct ChannelHead {            // one per directory channel; no message text
    channel: u128, count: u64, latest_ts: u64,
    latest_incoming_ts: u64,        // newest message THIS device did not write (0 if none)
    latest_incoming_id: String,
}
impl Server { fn channel_heads(&self) -> Vec<ChannelHead>; }
impl ServerActor { async fn channel_heads(&self) -> Vec<ChannelHead>; }
```

One channel document holds the message log, the topic and the jukebox queue, so an untyped "it
changed" event is ambiguous exactly where the UI needs certainty. **Only `messages_appended` may
create unread state**; the other three refresh what is on screen and nothing else. The actor keeps
a per-channel signature of the three parts plus the set of message ids, and an arrival is "an id
never seen before" rather than a count that grew: a concurrent append+delete batch or a catch-up
merge can leave the count untouched. First sight of a channel reports nothing, because the UI
fetches messages when it opens one. The bridge forwards the flags on the `channel-updated` payload
(`messages_appended`, `messages_changed`, `topic`, `jukebox`).

### The jukebox queue: two kinds of entry

```rust
pub struct JukeEntry {
    pub id: String, pub cid: String, pub name: String,
    pub author: String, pub added_ms: u64,
    pub source: String, // "" = a shared file; else one of JUKE_LINK_SOURCES
    pub link: String,   // the provider's track id or path; empty for a file entry
}
impl Server {
    // cid: 1..=128 lowercase hex, shape-checked only (the blob may still be in flight)
    async fn jukebox_add(&mut self, channel: u128, cid: &str, name: &str) -> Result<String, AppError>;
    // link: 1..=64 URL-safe base64 chars; reaches no network and checks no provider
    async fn jukebox_add_link(&mut self, channel: u128, source: &str, link: &str, name: &str)
        -> Result<String, AppError>;
}
```

An entry names **exactly one** way of getting the track. A file entry is content the group holds,
addressed by `cid` and served out of the vault; a linked entry names a video on a third party's
service and has no `cid`, because nothing here holds it and each listener fetches it themselves.
`source` and `link` are written only for a linked entry, so a file entry is byte-for-byte the
document older builds wrote and their absence reads as "file".

`JUKE_LINK_SOURCES` is the closed set of linked sources: `youtube`, `soundcloud`, `vimeo`. A
source is on it only if its player takes a seek **and** reports where it has got to, which is what
keeping a room together needs; Spotify, Mixcloud, Apple Music and Bluesky are chat cards only.

`read_jukebox` is the boundary, not the add call: a peer writes the channel document directly. It
skips any entry that is not exactly one well-formed kind, which means a `source` outside that set,
a linked entry whose `link` is not the storable alphabet, and (deliberately) an entry carrying
**both** a `cid` and a `link`. Resolving that last case either way would be this device deciding
what a peer meant by two claims that disagree about who fetches what from where. Both kinds share
the one `MAX_JUKEBOX_ENTRIES` cap.

The link's **storage** check is an alphabet, not a format: up to four `/`-joined segments of
URL-safe base64 within a length budget, with empty and dot-only segments refused. The separator is
permitted because not every provider addresses a track by one token (a SoundCloud track IS a path,
and reaches its widget percent-encoded in a query rather than in a path); the segment rules are
what stop a link escaping the part of an address it is written into. The exact eleven-character
YouTube id shape is checked in the frontend (`youtube.ts`), next to the code that builds an address
from it, so a change at the provider's end cannot make stored entries unreadable. The call-transport
frame carries `link` alongside `cid` and re-validates it at the edge to the exact id shape, rejecting
a frame that names both.

The signature is recomputed only for a channel whose document **moved**. `Server::doc_version(doc_type,
doc_id)` is the number of signed ops applied to a document this session (O(1); every content change,
local or remote, live or caught up, is exactly one op, and duplicates never count), and the actor keeps
the last version it projected for every document it watches. A network event that touched nothing a
projection reads costs no document walk; before this, every gossip frame, presence blip and receipt
re-materialized every open channel plus the status feed, wiki, roles and (Ed25519-verified)
moderation records. Membership-derived projections (roles, moderation) also re-read on an epoch or
member-count change, and the wiki keeps its full compare while a review is pending, because a pending
edit auto-accepts at its deadline with no op written. Delivery snapshots are deliberately **not**
gated: every tick still dirties every open channel (the recompute is throttled to one second per
channel and short-circuits when this device has no recent own messages), because the one-second
delivery timer that this arms is also what cancels a sync tick blocked in an outbound request.
The actor's `select!` drops the in-flight `sync_once` future whenever the timer or a command
fires; without that wake, two members that simultaneously issue a request to each other (a doc
catch-up one way, PEX the other) each sit on the other's inbound request until the request
timeout, and `process_recovery_e2e` fails. `Server::messages` is served from a per-channel materialization
cached under the same version (`with_messages` borrows it without copying), so the actor's change
check, `get_messages`, the unread heads and the inbox share one walk per change.

**Paged history** (`docs/design-native-paging.md`). The webview no longer reads a channel whole:
`get_message_page(server, channel, anchor, before, after, unread?)` (`Server::message_page`) returns
one contiguous slice `{version, total, start, anchor_index, rows, unread}` around an anchor
(`{kind:"tail"}`, `{kind:"id", id}`, `{kind:"index", index}`, `{kind:"first_reply_to", id}`), with
`before`/`after` rows either side (each clamped to 2048 at the bridge). Ids are the durable anchor
(they survive concurrent inserts, edits and deletes around them); an id that names no current row
yields `anchor_index: null` and no rows, and the client re-anchors by index. Every row carries
`targets_me`, `reply_count` and `reply_to_preview` (`{id, author, text[..200]}` of the parent),
resolved natively against the whole channel. `get_pinned_messages(server, channel)` returns the
pinned rows by name. `get_messages` remains for the explicit whole-history readers (server-wide
search corpus, moderation timeline).

**Only the newest page response may be applied.** Every path that can replace the loaded slice
(open, refresh, reveal, jump, re-anchor) awaits a promise, and those settle in whatever order the
actor and the bridge produce them; checking only that the server and channel are unchanged let a
slow older response overwrite a newer one and put the reader back on stale rows. `PageAdmission`
(`message-paging.ts`) issues one token per request, `applyPage` refuses any other, and leaving the
conversation invalidates every outstanding request. Deliberately not a comparison of `version`: two
requests can carry the same version and still need an order.

**A channel's rows are read in timestamp order, from every conflicting `messages` list.** Two
things the CRDT does not do for us, both of which reached users:

- The list is created lazily by whoever posts first, so two members posting before either has seen
  the other's creation op each make one. Automerge keeps both and `get(ROOT, MESSAGES)` returns
  only one, leaving the other member's posts in the document and unreachable. This is the defect
  the status feed escaped by moving to distinct root keys; channels did not. Reads now take every
  conflicting list. Writes still use the one `get` returns, so writers converge on a single list
  as soon as they have seen each other. Editing, deleting, reacting and pinning now resolve a
  unique visible ID across every list, including a losing first-writer list. Ambiguous duplicate
  IDs are refused before product authorization or mutation. If a non-list root conflict wins,
  appending reuses an existing valid list instead of replacing and hiding observed history.
- A send appends at the end of the list *as the sending replica sees it*, so a member that is
  behind appends after the last row it knows about. When the missing history arrives, the two are
  concurrent insertions and the merge orders them by a rule that knows nothing about when anything
  was said: a day of messages could sit above two earlier days. Rows are therefore sorted by `ts`
  with a **stable** sort, so ties keep the merge's own deterministic order — which for the case
  that produces ties, one person typing faster than the clock ticks, is the order they were sent
  in. Adding the id as a tiebreak would replace that with alphabetical order.

**A send is stamped `max(now, newest_seen + 1)`** (`Server::next_message_ts`), not with the wall
clock alone. Because the order above is the timestamp order, a device whose clock runs behind wrote
straight into the past: what it said appeared above conversation that had already happened, and a
reply sorted above its own parent. Reconnecting is where that became visible rather than subtle,
since catch-up hands a returning member a block of history whose newest row is later than their own
clock and everything they then say lands inside it. A Lamport-style step over the wall clock fixes
causality without needing the clocks to agree: when they do agree it is exactly `now`, and when they
do not, a message still sorts under everything its sender had already seen. It is **bounded** by
`CLOCK_SKEW_GRACE_MS` past this device's own clock — the same grace the unread ceiling applies —
so one member whose clock is far in the future cannot drag a group's whole timeline forward with no
way back; past that bound the message sorts under the out-of-range row instead of chasing it. This
is still not a causal ordering key: two members who both send while neither has seen the other order
by their clocks alone.

**A `channel-updated` delta names the rows that arrived** (`arrivals`, capped at 32 ids, in the
order they now read), because with rows in timestamp order an arrival is not always the last row:
a delayed message, or one from a device whose clock is behind, lands wherever its stamp says.
Anything describing an arrival reads those ids; taking the end of the list describes whatever is
newest, which after such an arrival is a message the reader has very likely already seen.

`get_messages_by_id(server, channel, ids)` (`Server::messages_by_id`) reads those rows, wherever
they sort, each with the same `targets_me` bit `get_message_tail` carries. Knowing an arrival's id
is no use if the query cannot reach it: a delayed row can sort arbitrarily far back, so neither a
bounded tail nor the page the reader has loaded is guaranteed to contain it, and searching those
and falling back to the last row announces a message already announced. Ids naming no row come
back absent, which is how a caller learns a row was deleted rather than substituting another for
it. Classification comes from the arriving row's own `targets_me`, not from
`addressed_after_cursor`: that scan answers over the rows past the read mark, and a message that
sorts before the mark is not among them, so a delayed mention read as an ordinary message.

**Still open, and the reason this does not close the whole "buried message" report:** the unread
summary decides by position, so a message that arrives with a timestamp below the read mark sorts
before it and is counted as read. Before rows were ordered, a late arrival usually appended after
the mark and was counted; ordering them made that case worse rather than better. Fixing it needs
observation state — what this device had actually seen when the mark was set — rather than a
better ordering, since a genuinely unseen message can legitimately belong earlier in the
conversation. The `arrivals` ids above are the signal that work should build on.

This is not a causal ordering key: two senders' clocks can still disagree, and a reply can still
sort above its parent if they disagree badly enough. What it guarantees is that every member
renders the same conversation in the same order, and that paging, day dividers, the unread
boundary, the notification tail and the delivery anchor all mean the same thing, because they all
read this one order.

With an `unread` probe (`{divider_id | null, divider_ts | null, now_ms}`: the client's frozen read
cursor, its timestamp, and its own clock) the page also carries `{ceiling_ts, first_index, count}`
over the whole channel, so a client holding one slice still places the divider and counts past it.
**`divider_id` is the cursor**, matching the durable badge in `unread.ts`: when it names a row,
everything after that row that somebody else wrote is unread, which needs no clock and so cannot be
fooled by two messages sharing a millisecond or by a sender whose clock ran backwards. The
timestamp rule (`readCeiling`/`effectiveTs`, five-minute grace, own rows never count) applies only
when there is no usable cursor: a read mark written before ids existed, or one whose message has
since been deleted.

`get_message_tail(server, channel, limit, afterId, afterTs)` (`Server::message_tail`) returns the
newest `limit` rows (oldest first, `limit` clamped to 1..=256 at the bridge) each with a
`targets_me` flag, plus `addressed_after_cursor`. The flag on a row is an `@[my name]` mention under
the composer's normalization, or a reply to one of my messages, with the parent resolved against the
**whole** channel. `addressed_after_cursor` answers the same question over **every** row after the
cursor (normally the channel's read mark), carried or not: one catch-up or one busy minute can
append more messages than a tail holds, and a mention followed by that many ordinary messages must
still ring. `afterId` is the cursor; `afterTs` is what is left of it once the message it named has
been deleted, and decides on its own in that case. Only a cursor with neither means nothing has been
read here, where the whole channel counts; without `afterTs` a deleted read mark read as exactly
that, so an old mention rang again on every arrival, forever.
It exists for the arrival ticker, which runs for every arrival in every channel not on screen and
used to fetch that channel's entire history to read its last row.

`get_channel_heads(server)` is how unread badges survive what the event stream cannot. Actor
notifications are deliberately dropped at the native boundary while the vault is locked, and a
restart begins with no event history at all, so anything that arrived in the meantime has no event
left to raise a badge. The desktop compares each head's `latest_incoming_ts` with its own durable
read marks at unlock, at resume and after each server's channel directory settles.

**Read marks are never advanced by a refresh.** The desktop's `chatIsObserved` predicate
(`unread.ts`, pure and unit-tested) requires the chat surface to be the active one, no takeover
overlay or call focus surface over it, the window focused, `document.visibilityState === "visible"`
and the log pinned to its newest row. Anything else marks the selected channel unread exactly as an
inactive one would. Notification noise uses the same predicate with the scroll condition relaxed,
so reading history stays unread but stays quiet.

A message timestamp is the **sender's** clock. `readCeiling(timestamps, now)` is the newest
timestamp present that is within `CLOCK_SKEW_GRACE_MS` (5 min) of this machine's clock, and
`effectiveTs` pulls anything above it down to it. Read cursors, the unread divider, mention
detection and the inbox's unseen test all measure the clamped value, so one broken or hostile clock
can neither park the cursor in the future (hiding every later message) nor stick as a permanently
unread row. Wall time remains display metadata only.

The single record of a server's outstanding activity is its `unread` channel-id list. The rail
badge, the orbit glow and the DM circle's dot are all derived from it, so no separate mutable
"activity" flag can disagree with the channel list.

---

## 11. Adaptive screen-share signalling  *(desktop WebRTC)*

Call signalling's existing authenticated peer state adds an optional `rx` field with exactly one
of `720`, `1080`, `1440`, or `2160`. Older senders ignore it; newer receivers default an absent or
invalid field to 1080p. In automatic mode the receiver computes the largest 16:9 physical-pixel
surface fitting the current Mewtual window, rounds it to the nearest bucket, and keeps the prior
bucket through a 72-pixel midpoint dead band. Exact window and monitor dimensions never leave the
device.

Screen capture settings are local and persisted as resolution (720p/1080p/1440p/2160p), frame rate
(15/24/30/60), quality priority, and a 0.5--50 Mbps full-resolution per-peer cap. For each connected
viewer the sender chooses `min(capture_height, rx)`, parks that edge, applies
`scaleResolutionDownBy`, `maxBitrate`, `maxFramerate`, and degradation preference to the independent
`RTCRtpSender`, and attaches the screen track only after success. Resize/settings bursts retain one
active plus one overwriteable pending mutation per sender. A rejected cap leaves that edge paused;
if it cannot be parked, screen sharing stops rather than sending uncapped. The panel shows per-peer
and aggregate estimates excluding audio/protocol overhead. The WebView performs the actual
compressed encoding and may vary below the cap. Codec preferences are H.265/HEVC, AV1, VP9, H.264,
then VP8 when exposed by the runtime; the UI labels only the codec observed in WebRTC outbound
stats as negotiated.

## 12. In-call jam layer; patches, drums, clock, takes  *(desktop WebRTC; contract `jam:v2`)*

Everything below rides the existing negotiated per-peer data channel (`"inst"`, id 7, ordered),
carrying JSON text frames. Notes stay EVENTS, never audio: each receiver synthesizes locally, and
the receiver is sovereign; it owns the final gain, a master limiter, per-peer mute buses, the
Deafen gate (hard: gates rendering, releases every ringing voice including local previews, and
destroys buffered room-effect state), an 8 s release-time
ceiling, and forced node teardown. Two prerequisites land before any of this ships: Deafen must
actually gate instrument rendering, and roster revocation must tear down the removed member's call
connections (`removePeer`), not merely refresh lists. All constants here are mirrored as named
exports in `apps/desktop/src/jam-contract.ts`; the validator, the tests, and this section cite
that one module so numbers cannot drift.

That last sentence was **false when it was written**, and is worth recording as a defect rather
than read as an assumption. The module claimed to be the single source of truth for the patch
bounds and was not: the editor knobs and four separate scopes each held their own copies of 24, 50,
5000, 8000, 18000, 1200 and 100. Nothing was wrong while the copies agreed, which is exactly the
condition under which the next change to one of them goes unnoticed. `PATCH_PARAM` in
`jam-contract.ts` is now that table, shaped like the patch itself: a knob spreads its entry
(`...PATCH_PARAM.e.a`) and a scope divides by `.max`, so a bound has one place to change. Wave
indices and the two mode lists are deliberately not in it, being enumerations rather than ranges.

**Authenticated channel seam.** Opening an authenticated peer's inst channel mints one opaque
`JamSourceChannel` capability. That exact channel's callbacks close over it and every patch, note,
drum, and metronome delivery must present it; a callback may never recover authority from a
sender-controlled field or fingerprint string. Reopen replaces the capability before accepting
new events, while removal tombstones it before teardown. Work that starts or finishes under an old
capability cannot recreate source state, consume the replacement's sequence, change its patch
session, or render. Patch hashing is serialized in ordered-channel receipt order and rechecks the
capability after WebCrypto completes. Serialization is scoped to that exact channel capability,
so a stalled digest from a disconnected generation cannot block its replacement. A per-generation causal queue extends ordered channel
delivery across asynchronous patch and drum digests, so a dependent note can never overtake its
announce. Outbound events similarly carry one immutable, fully hashed publication object through
the wire frame, local renderer and recorder; each edge emits that exact prerequisite announcement
before its dependent events. Distinct global recipe changes are sender-paced to at least 2 s
apart (editor churn coalesces onto the latest draft), matching the receiver's patch bucket; a new
edge may recover exactly one byte-identical current recipe that this peer's call-epoch budget and
engine previously hash-verified. That reconnect exception spends the persistent all-frame budget
but neither a patch token nor another digest; any distinct frame still spends the persistent patch
bucket, so reconnect cannot mint descriptor/hash allowance.
Only one local publication digest runs while at most the latest draft waits, and that coalescer is
replaced on leaving so a stalled old call cannot head-of-line block the next call.
An unopened edge retains **no musical events**: when it opens, it sends only the current patch
announcement and begins with fresh live traffic. This intentionally records one transient-loss
gap instead of collapsing seconds of history into an instantaneous receiver-budget burst or
separating a held note from its release. A future sustain-across-connect feature requires a newly
sequenced bounded held-state snapshot, not historical edge replay. Local input waiting for its
first immutable publication is capped at 256 events and drops an overflowed transient as a unit.
The inbound async lane is likewise capped at 256 pending operations; overflow receive-mutes that
source rather than retaining an unbounded digest backlog.

**Frame admission (before parse).** Any delivered frame over 1024 bytes is rejected before parsing; after parse,
every type except `t:"p"` must still fit 200 bytes. Each peer has an all-frame token bucket
(refill 80/s, burst 160) charged BEFORE `JSON.parse` for every frame, valid or not; an empty
bucket drops the frame. A peer whose bucket stays exhausted for 10 cumulative seconds inside a
rolling minute is auto-muted receive-side for the rest of the call (their held notes release, the
UI says so, manual unmute allowed). The musical bucket is unchanged: 30 note-ons/s, burst 60,
note-offs never charged. Auto-mute does not freeze consent or media state: exact bounded `t:"s"`
frames retain a separate pre-parse control lane (refill 2/s, burst 4); no jam frame or unknown
extension can use that lane.
The main peer budget and auto-mute state belong to the authenticated full device identity (64-hex,
section 13; it was the 8-hex fingerprint before Gate 5) for the local
call epoch, not to one reconnectable channel: reconnecting cannot refill its bursts or clear an
auto-mute. Only the receiver's explicit unmute resets it; leaving clears the call epoch.

**Messages.** `t:"s"` is unchanged. Note v2: `{t:"n",on:1,n:0..127,w:<legacy wave>,p?:<id>,q}` and
`{t:"n",on:0,n,q}`. `q` is a per-sender uint32, monotonically increasing across all note and drum
events for one jam session (session = one `sn`, below); gaps mean lost events, which recorders
record and live rendering ignores. `w` MUST always be one of the four legacy waves so old builds
render something; `p` is honoured only after a validated announce matched it, else the receiver
falls back to `w`. Drum hit: `{t:"d",n:<pad 0..9>,q}`. A distinct type is required for mixed
versions: an old build ignores it, whereas `t:"n",d:1` would make that build hold inaudible MIDI
notes 0..9 forever because drums deliberately have no note-off. Patch announce:
`{t:"p",v:1,id:<64 hex>,sn:<16 hex>,d:{descriptor}}`,
sent on channel open and on patch change, rate-limited to 1 per 2 s (burst 3). `sn` is a random
per-call-join sender-session nonce; all-zero is reserved for the tagged legacy receive path and
rejects on v2 frames. A changed `sn` resets that sender's `q` domain. The receiver
validates the descriptor, canonicalizes, hashes, and requires the hash to equal `id`, else the
whole announce is discarded (legacy `w` continues). Per-peer validated-patch cache: 4 entries, LRU.
"Legacy timbres only" is a receive-side preference and signals nothing on the wire.
For the other mixed-version direction, a new receiver accepts only the exact pre-v2 note shapes
`{t:"n",on:1,n,w}` / `{t:"n",on:0,n}` and normalizes them onto a receive-only legacy session and
local sequence counter bound to that authenticated channel generation. Extra fields still reject;
legacy note-ons spend the same musical bucket and receive the same held/watchdog limits. This
compatibility path cannot announce patches, drums, metronome state, or takes.

**`jam-patch:v1` descriptor.** One fixed topology; data interpreted by a receiver-controlled
synthesizer. No arbitrary nodes or edges, no feedback routing, no AudioWorklet/WASM/scripts, no
samples, no external assets, no user automation curves; these are explicit non-goals, not
omissions. All values are integers; unknown fields REJECT (strictness keeps the hash meaningful).
Fields, in canonical order: `v` (literal 1); `o`: 1..3 oscillators, each
`{w:0..3 sin/tri/sqr/saw, t:-24..24 semitones, c:-50..50 cents, l:0..100}`; `e`:
`{a:0..5000, d:0..5000, s:0..100, r:0..8000}` (ms / percent); `f`:
`{m:0..2 LP/HP/BP, c:20..18000 Hz, q:0..100, e:-100..100}`; `l` (LFO):
`{r:1..1200 centi-Hz, d:0..100, t:0..2 off/cutoff/pitch}` (pitch depth caps at +/-25 cents); `x`
(sends): `{c:0..100, d:0..100, r:0..100}` into receiver-owned room-level chorus/delay/reverb
buses (fixed implementations; never one effect network per patch). Canonical serialization is
JSON with exactly these keys in exactly this order and no whitespace; the id is the full 64
lowercase hex characters of SHA-256 over the UTF-8 bytes. Truncating it to 64 bits would permit
generic collisions after roughly 2^32 work for no useful wire saving. Ids are immutable: editing mints a new id, and no id's
meaning is ever redefined. Validation is identical regardless of source: wire, local storage,
import, or take playback.

**Renderer contract `mewtual-synth:v1`.** Voice graph, fixed: oscillator stack, voice gain
(envelope), filter (envelope + LFO), per-peer instrument bus (mute/Deafen/level), dry plus sends
to the room effect buses, master limiter, destination. The contract promises stable parameter
meanings and topology, NOT identical samples; platform and implementation may colour the sound. A
materially different interpretation is `mewtual-synth:v2`, never a silent change to v1. Oscillator
levels are normalized as a blend under a receiver-owned 0.11 voice peak (all-zero is silent);
filter Q maps linearly to 0.1..18, filter-envelope amount to +/-6 octaves, cutoff LFO depth to up to
0..4 octaves (further reduced when needed to keep the whole envelope/LFO sweep within 20 Hz and
45% of sample rate), pitch LFO depth to 0..25 cents, and each effect send to 0..1 gain (raised from 0..0.5 on
2026-09-06: stacked with the effects' own wet returns, a maxed send arrived about 16 dB under the
dry signal, so the knobs moved and nothing was audibly different). The room master is
0.72 into a fixed compressor/limiter (-12 dB threshold, 6 dB knee, 12:1 ratio, 3 ms attack,
250 ms release). The receiver also clamps filter frequency to 45% of its sample rate, and floors
every release ramp at `JAM_VOICE_DECLICK_SECONDS` (8 ms), because a patch may legally ask for a
release of 0 and cutting a sustained waveform mid-cycle is a step discontinuity. That floor is
applied by one calculation (`effectiveReleaseSeconds`) shared by the note-off, the audio-clock
watchdog and the take transport's end-of-log horizon; a floor only some paths honour is not one.
These are **renderer** levels, not descriptor semantics: a patch id names a recipe, and
`mewtual-synth:v1` has never promised identical audio across builds, so a peer on an older build
hears the older amounts of the same recipe.
Deafen disconnects the entire old room graph rather than merely zeroing its master, so buffered
delay feedback cannot reappear after undeafening. Short call UI cues never create or resume a
suspended context, are cancelled by Deafen and leave, overlap at most four voices globally, and
share one receiver-owned limiter instead of connecting oscillators directly to the destination.

**Voice allocation.** A voice is one sounding note; every slot is sized for the worst permitted
patch (3 oscillators + filter + LFO), so there is no abstract cost model. Per-peer held cap stays
16; all reconnect lanes attributed to one performer inside a take share that cap. Playback uses
an engine-minted owner domain per validated take/participant, not the recorder-attested label, so
a take that claims a live fingerprint can neither consume that live peer's allowance nor choke or
preferentially steal its tails. The global ceiling is 64 voices, release and drum tails included. Allocation at the ceiling
steals the requesting sender's own oldest RELEASING tail first, then the oldest releasing tail
globally; if every voice is genuinely held, the new note is rejected; a held voice is never
stolen (fairness: stealing must not be a griefing mechanism). Stealing and every teardown path
disconnect all nodes and cancel all voice-owned scheduled automation, not merely `stop()`. A remote note held
over 30 s auto-releases (watchdog: a lost note-off may never drone). The separate Gate 6
`prepareArchivalPlayback` capability binds a complete validated take/SFX log and gives only its
bound event indices their remaining authored hold, up to 600000 ms; raw local/remote `noteOn`
keeps the 30-second limit. Audio-clock and allocator deadlines agree. The connected
`StudioPlaybackController`/`JamTakeTransport` callers have explicit local-gesture starts, remote
no-resume, scope/generation cancellation, truthful natural-EOF versus cancellation/failure,
one-running/one-latest preparation and at most 128 combined events per tick. Same-pitch SFX have
independent lanes but share one bounded engine-owned fairness domain; source cleanup is itself
scheduled bounded work. See [`GATE6-PLAYBACK.md`](GATE6-PLAYBACK.md) for the integration contract.
Repeated note-on for an already
held `(source,note)` is rejected, while a same-pitch note may be retriggered once the prior voice is
a releasing tail. On an inst-channel reopen the receiver replaces that channel's capability,
clears that peer's held state, and both sides re-announce state + patch via the existing `onopen`
push.

**`jam-kit:v1` drums.** Ten fixed pads: 0 kick, 1 snare, 2 rim, 3 clap, 4 closed hat, 5 open hat,
6 low tom, 7 high tom, 8 ride, 9 crash. Recipes are receiver-owned under the renderer contract;
max tail 3000 ms; tails occupy voices. Choke groups are SOURCE-SCOPED: pad 4 chokes pad 5 from
the same sender only. Noise is seeded deterministically per event from the canonical JSON array
SHA-256(`["catcoms-jam-drum:v1",callChannelId,senderFp,sn,q,pad]`); `callChannelId` is the
shared channel identifier, never the device-local bridge server number. Take playback retrieves
that stable call id and original performer from an opaque engine-validated archival capability,
while its synthetic channel remains only the sequencing, lifecycle, bus and mute authority; an
engine-minted take/participant owner aggregates allocator fairness, pending-work budgets and choke across
reconnect lanes without trusting the stored performer label as live authority. The seed selects the same
recipe, not identical audio. One digest per opaque channel generation commits in event order, with
32 active globally; stale-channel work cannot head-of-line block its replacement. Pending work is
independently bounded at 256 per engine-owned performer and 512 globally. Live, remote and take
integration applies causal backpressure instead of treating those bounds as ordinary event drops;
disposing an engine resolves all work that has not begun. No allocator slot/node is created until
the digest finishes and the channel, session, Deafen and audio-state checks pass again. Deafen and
per-source mute advance App admission generations on both gate edges and engine render generations
when work is revoked, so neither a frame retained by the outer causal queue nor an older digest can
exploit an on→off ABA transition to emerge after the receiver reopens audio. Local input captures the
same admission generation before asynchronous patch publication. Keys vs Pads is local presentation;
the wire carries only events.

**Metronome + clock.** While inactive, the first valid authenticated
`on:1` edge becomes the anchor; while active, other senders cannot supersede it. The anchor leaving
or sending `on:0` stops the metronome (dumb failover: anyone restarts under their own revision
domain). `{t:"m",v:1,sn,on:0|1,rev,bpm:40..240,bpb:1..8,org}` where `org` is beat-0 in the anchor's clock
domain; `rev` is uint32 monotonic only within that authenticated `(sender,sn)` session and tempo
revisions under 2 s apart are dropped. A newer `on:0` is a lifecycle edge and bypasses that
throttle, so a quick start/stop cannot strand remote clicks. This prevents a foreign
`rev=0xffffffff` from wedging every future
anchor. Simultaneous starts may choose differently until stopped; the metronome is coordination,
not Byzantine consensus. Offset estimation is
NTP-style over `{t:"c",q,tx}` / `{t:"c",r,tx,rx}` probes (1/s, burst 4); a correction beyond
+/-2000 ms from an already established estimate marks the clock unsynced and the click runs
local-only. Incoming probes have the same dedicated 1/s, burst-4 bucket before any reply, and
replies are accepted only once against one of at most four exact outstanding `(q,tx)` probes.
The lowest-RTT estimate is selected only from the latest eight samples so ordinary drift can age
out an old minimum. The first finite offset is not clamped because separate `performance.now()` clocks
have arbitrary origins. Clicks are scheduled against `AudioContext.currentTime` with a 150 ms
lookahead scheduler (webview timers throttle unfocused). A suspended context creates no click
nodes, cancels any already-scheduled lookahead nodes, and advances past missed beats before resume
instead of replaying them. This clock feeds ONLY the jam layer:
never authorization, expiry, freshness,
or persistence.

**`jam-take:v1` recordings *(phase 5; durable commitments remain phase 6)*.** Header
`{v:1, group, call, met:{bpm,bpb}, parts:[fingerprints], lanes:[{src:<parts index>,sn}],
patches:[full descriptors]}`. A note-on event carries `{ms,lane,n,on:1,w,p?:<patch index>,q}`;
note-off carries `{ms,lane,n,on:0,q}`; drum hit carries `{ms,lane,n:<pad>,d:1,q}`. The lane keeps
the authenticated source and its sequence/seed nonce together across reconnects, while the patch
index and legacy wave make the take independently playable. Events are stamped on the receiver's
local monotonic take timeline when the authenticated event is admitted. Caps: 10 minutes,
20 000 events, 512 KiB serialized, 16 participants, 64 lanes and 64 patches; group/call/performer
identity strings are each capped at 256 UTF-8 bytes.
Session nonce `sn` must be a primitive string of exactly 16 lowercase hex characters; numbers,
arrays and boxed strings are not coerced. This rule is shared by recorder admission and take imports.
Playback validates
and hashes the bounded patch table once per take into an engine-owned archival table; it does not
multiply work by lanes or force archival recipes through the live peer's four-entry LRU. Across
rapid replacements, one preparation runs and only the latest waits; superseded work checks
cancellation between hashes, and leaving replaces the coalescer. At end-of-log, the scheduler first
moves any unmatched held note into its ordinary release envelope. Source teardown then waits for
the longest receiver-bounded patch/drum tail used by the take (up to 8 s), so a legal final release
is not truncated and a missing final note-off cannot sustain until hard teardown. Playback dispatches
at most 128 overdue events per macrotask pass and awaits each asynchronous drum before advancing,
so a valid dense/seeked take cannot monopolize the WebView, overflow the bounded digest lane, or
launch its whole event log concurrently. Each lane's `src` derives from the
authenticated channel at record time, never from a sender-supplied event field; `q` gaps are
surfaced, and the guarantee is
"musically aligned given the events received", not bit-identical.

**Seeking a take reconstructs what it is HOLDING, not just what happens next.** Starting at the
first event whose `ms` reaches the offset is right for the schedule and wrong for the sound: a take
holding one chord from 0 ms to 10 s, joined at 5 s, has no due event at all until the key-ups
arrive, so a listener joining the jukebox deck mid-track heard silence where a chord was sounding
and then a run of note-offs for voices nobody had opened. The longer the note, the longer the
silence, which is exactly backwards. `planTakeSeek(take, offsetMs)` (`jam-playback.ts`) therefore
folds the earlier events into held state and returns `{ next, sounding }`:

- `next` is the first event index the ordinary scheduler owns, i.e. everything at or after the seek
  point;
- `sounding` is the note-ons before it that no note-off has closed, **in log order**, each with the
  `ageMs` it has already been held. Held state uses one slot per `(lane, pitch)`, the same
  single-slot rule the engine applies to a live voice, so a re-struck pitch revives once. Log order
  preserves each lane's `q` ordering, which the take validator has already proved is strictly
  increasing, so the engine's own duplicate/gap sequencing is satisfied with no renumbering.

`JamNoteInput.ageMs` is the receiving half: optional, non-negative and finite (anything else is
rejected as `invalid`), it back-dates the envelope's automation origin **clamped to attack plus
decay**, so a revived voice arrives at the level it has reached instead of re-attacking, and a
seek far past a note's decay cannot rewind past the sustain it would be sitting in. Live playing
never sets it; zero and absent are an ordinary note starting now.

**Drums are deliberately not revived.** A pad is a one-shot: its tail is the end of a sound whose
transient has already gone, so firing a whole fresh crash because its 3-second tail happens to
cross the seek point would insert an attack the take does not contain. `planTakeSeek` skips drum
events when folding.

**Takes require no consent, and `JamTakeRecorder` has no consent API.** Unanimous consent was
removed deliberately, and this paragraph used to describe it as live. A take is not a recording of
anybody: it holds the note events the jam layer already broadcasts to every ear in the room, each
receiver synthesizes them locally, and playing one back plays the same synthesizer everyone was
already hearing. No microphone, no voice, no audio of any kind is captured. Requiring the whole
call to agree first treated it as though it were a recording of the room, and made keeping the riff
that just happened need unanimity. What survives is:

- **Recording state is still visible to the whole call**, broadcast on the coarse call-state
  heartbeat (`off | arming | recording | paused`). Honest-client disclosure, not prevention.
- **Membership is still enforced**, because a take's participant set is part of what it claims to
  be. `membershipChanged(current)` pauses the take on ANY change to the participant set
  (`paused-membership`); the UI may stop it or restore the exact set, and only a set that matches
  the frozen header resumes. A pause that interrupts recording bumps the generation.
- **The lease is still monotonic and uninterrupted-interval scoped.** `leaseGeneration()` is
  captured with an admitted event before any async queue or digest; `acceptsLease(generation)`
  admits an append only while the recorder is `recording` under that same generation. Note, drum
  and later digest completion can append only under that exact lease, so an event received before
  a recording→paused→recording cycle cannot drift into the later interval.
- **Pauses retain the take's original monotonic time origin**, so resumed events cannot move
  backward.

Takes remain ephemeral first: the recorder, the playback deck and every kept take die with the
call. `rc` is now a constant `1` on every heartbeat rather than a consent bit: nothing gates
arming, starting or appending on a peer's `rc`, and arming is transient because the App starts the
recorder in the same pass that constructs it. One vestigial "waiting for the room" line in the
takes panel still reads `rc` off peer metadata; it is unreachable in practice and is the last
thing left to remove.
Saved takes go through the existing sealed blob + expiry + sharing machinery as an
application-specific format with its own type: the player re-runs this section's patch validator,
never hands bytes to a generic media decoder, never creates or resumes suspended audio from remote
transport, and byte-caps raw take text before
JSON parsing. Jukebox ingress also rejects a listing above 512 KiB before whole-file fetch, bounds
base64 before decode, and retains at most eight validated takes per call.
Every whole-file take load is serialized/coalesced to one running plus one latest request. Its
continuation is bound to the exact call lifecycle lease, server, channel and deck CID, and current
listing/size/trust admission is rerun after download before parsing, caching or starting playback.
Before `download_file`, the take path reserves one `begin_inline_download(cancellation)` token;
`cancel_inline_download(cancellation)` is observed inside the detached chunk wait, not merely
at the JavaScript continuation. Cancellation acknowledgement promptly retires the old JavaScript
coordinator slot. If libp2p already submitted a request, a shared native keepalive leaves that
registration charged until the exact request responds, fails, or times out; at most four such
lower requests exist process-wide, so four withholding debts deliberately pause new inline reads
instead of growing work without bound. Registrations use a small inert id grammar and exact
generation/RAII identity; caller ids include a cryptographic per-WebView nonce before resettable
call/sequence counters, so a reloaded view cannot collide with an active predecessor. Registration
holds the exact UI-session commit guard; explicit lock
signals every active slot and drops every unclaimed one. An unclaimed begin-only slot may be
displaced at the cap so a webview reload cannot starve it, including replacement by the same id.
Ordinary callers may omit `download_file.cancellation` for command compatibility, but native code
still assigns those reads a reserved, lock-cancellable slot under the same process-wide cap.
Tokenized `download-progress` carries that exact cancellation id; take UI accepts it only for the
current call lease, server and CID. Tokenless compatibility/media progress cannot impersonate a
take, so a queued old-group provider fingerprint cannot enter a replacement deck.
Sheet output floors
durations after one sixteenth but uses one sixteenth as the explicit visible minimum for shorter
taps. Native export accepts only the inert versioned renderer grammar and holds the exact UI
generation guard through plaintext write and reveal. Performer labels in v1 shared takes are
honestly presented as recorder-attested; the current `group` field is only a recorder-local scope
marker because the frontend does not yet receive the stable group id. It is not a durable binding;
durable attribution is phase 6, one signature per participant over the domain
`catcoms-jam-take-commitment:v1` and `{take id, stable group id, call id, device, aggregate hash of
all that participant's session lanes}`, which also exposes unrepaired gaps and prevents a
commitment being replayed into another group.
Phase 6 remains blocked until the native bridge exposes that stable group id.

**`jam-patch:v1` in the share (`.jampatch`, `application/x-mewtual-jampatch`).** A patch announce
tells the room how to render YOUR notes for the length of a call; it gives nobody a copy of the
sound and nobody a way to play through it themselves, so passing a patch to a friend meant reading
the knobs out loud. A patch can therefore be sealed into a server's share, through the same blob +
expiry + sharing machinery as a take. The file is exactly the canonical `jam-patch:v1` JSON the
wire announce carries and nothing else, so the ONE validator (`validateJamPatch`) admits both and a
downloaded patch can never be a shape the synth has not already agreed to render; the name is the
file's name, because a recipe has no identity of its own beyond its id. Ingress is bounded twice:
the listed size is refused above `JAM_PATCH_FILE_MAX_BYTES` (4 KiB) before the whole-file fetch, and
the transport string and its decoded length are refused again before `JSON.parse`. A loaded patch is
kept in the same twelve-slot local library as a saved one (`JAM_SAVED_PATCHES_MAX = 12`) and
becomes the loader's own sound.

**That cap REFUSES; it does not evict.** `keepSavedPatch(library, name, patch, max)` returns
`null` when the library is full and nothing may be written. It used to end in a `.slice(-12)` on an
append, which is a silent FIFO wearing a bound's clothes: the thirteenth save destroyed the oldest
recipe, and so did a shared patch arriving late enough to be kept-but-not-selected, and a caller
could not even report it because an eviction and a clean save looked identical from the outside.
Replacing an existing **name** is always allowed, full or not, because typing a name the library
already has is a request to overwrite that one tile; nothing else is. `uniqueSavedName` is what
lands an import on a free label rather than on somebody else's, so the two rules compose: an import
at the cap is refused instead of quietly taking the oldest patch's slot. `JAM_PATCH_NAME_MAX_CHARS`
is a second, unrelated twelve: how much of a name a tile can show. The two are free to move apart.

### Bounded file fetch and kept-copy contracts

`MeshTransport::request_connected_cancellable` fails closed by default and requires a live connection
at actual driver admission. `ChannelSync::{prepare_blob_fetch, authenticate_blob_fetch,
complete_blob_fetch}` split one opaque authenticated attempt from actor-owned validation/storage.
`ServerActor::{fetch_file_chunk_cancellable, read_file_range}` use bounded detached network workers;
ranges above `CHUNK_BYTES` are rejected before I/O. See [limits and lifecycle](design-file-reliability.md).

The local-only `get_kept_files(server)`, `keep_file(server,cid,cancellation)` and
`forget_kept_file(server,cid)` commands expose explicit device ownership. The new
`retry_kept_file(server,cid,transfer,expected_grant,request)` grants a fixed native allowance only
to the exact exhausted transfer. Identities are canonical fixed-length lowercase hex; grants and
receipts are canonical decimal u64 strings, never JavaScript Numbers. Retry/Forget serialize with
actor replacement and reject result publication after an intervening UI lock request.
`request_kept_file(server,cid)` returns after local background admission, not verification; inventory
and FilesUpdated report progress. `set_kept_paused(server,cid,transfer,expected_intent,paused)`
changes only persistent user intent with a checked decimal u64 revision (zero only for old V2).
A same-value explicit command still advances intent; stale CAS refuses. The native unlock generation
and irreversible watch token follow background work to actual lower admission. No frontend view
owns this token and a later unlock cannot revive it. The existing completion-oriented `keep_file`
remains for completed-copy checks with a native `begin_inline_download` lease; lock/Stop checking
cancels that exact runtime lease without releasing saved ownership. Inventory returns bounded
CID/version/checked rows plus conservative allocated bytes and a fixed local limit, never saved
wrapped manifests or keys. A separate `transfers` projection reports exact CID/version, transfer
identity, phase, whole-part counts, running/exhausted/user-paused/blocked flags, decimal intent
and grant identities; partial progress is
never projected as a completed copy. Existing copies load unchecked and can be explicitly checked/repaired
from their saved manifest after unlisting. They do not enter `files()` or authorize media heads.
The additive `BlobStore` keep methods fail closed on unsupported stores. `KeptBlobStore` reserves,
verifies, flushes and separately owns copies; ordinary put/delete/staging target primary storage.
New-format stores require immutable native `KeepScope { group, device }` before retained effects.
Opaque process-local `KeepRun` and prepaid `KeepWork` never cross IPC. Pause invalidates a run while
retaining sealed progress/allowance; explicit release records Deleting before cleanup. Exact Retry
receipts are historical metadata and cannot manufacture a runtime run or refill an active grant.
The native-only `kept_saved_plans`, `begin_keep_variants` and `fallback_keep` seams carry opaque
original candidate ownership; they do not cross IPC. The app validates all saved manifests and
the original set before starting work. A successful fallback returns a fresh exact run/plan only
after selection publication, preserving global intent/allowance and revoking old lower effects.
Completed projections remain bound to the committed winner. Old exact-only records are not enriched.
See the file contract for migration, directory barriers, execution ceilings and current resume limits.
Remote confirmations and holder-aware retention are not part of this interface. Size-limited cache
eviction (PR #55) never touches Keep copies; it pins in-progress Keeps and drops a cache duplicate
only for a completed copy checked in this mount (see `BlobStore::retained_chunks` above).

### Pre-upload video editing (frontend only)

`embedMedia` (chat and announcement composers), `wikiEmbed` and `uploadFile` (Files tab) in
App.svelte send each video whose declared type is `video/mp4`, `video/quicktime` or `video/webm`
(`editableContainer`) through `reviewForUpload` → `reviewVideo(file, position, scope, context)`
before upload, one at a time, when the WebView has WebCodecs (`webCodecsAvailable`) and the batch
was not started with Shift (`asIs`: Shift+drop, or Shift+click on the picker label via the
`shiftPick` action; see `upload-intent.ts`, which also explains why paste has no Shift form).
Other files, and every file in a WebView without WebCodecs, upload exactly as before. No native
command is added or changed; the main window's `dragDropEnabled` is `false` so file drops reach
the page, `installFileDropGuard(window, document)` handles drops outside every zone (see the threat
model; its iframe rule and the `.shift-pick` rule are in `drag-drop.css`, imported by `main.ts`,
never inline), every file drop zone's `dragover` is `acceptFileDrag` (files only, effect `copy`),
and every drop handler returns early on a drop that carries no files.

- `VideoEditorContext` is `"chat" | "status" | "wiki" | "files"`, required on both the editor and
  `VideoReviewQueue.request`. `editorWords(context)` gives the editor's ONE action ("post now" in
  chat and announcements, "embed" in the wiki, "upload" in Files), its past tense for messages, and
  `posts`: whether that action also sends. There is no separate attach, "as is" or "don't upload";
  leaving is the ×/Esc, which asks "Discard this clip?" when anything was trimmed, removed or cut.
- A result with `post: true` makes `embedMedia` snapshot the composer (`composerState`: text, and
  for chat the reply target) when the editor answers, attach the file, and then call
  `postFromComposer` only if the composer is unchanged; that runs `send()` or `postStatus()` and
  returns `{started, settled}`: whether a send actually started (each sets its in-flight flag
  before its first await), and a promise that resolves (never rejects) to what it came to. In a
  batch the next file waits for `settled`, so it is attached to the emptied composer, not added to
  the message being sent; a move away while the send runs ends the batch there (2026-10-20
  review). `send()` and `postStatus()` resolve to a `SendOutcome` (`message-send.ts`): `refused`
  (nothing submitted); `failed` (nothing sealed, or a definite refusal with no earlier ambiguous
  attempt, including a fresh not-accepted superseded result); `sent` (accepted and saved durably);
  `uncertain` (may have gone or will by itself: accepted without a durable save, a not-accepted
  pending result, a throw whose sealed identity stays pending and retries quietly, a throw after
  dispatch that is not a definite native refusal even if Pending messages resolved the entry
  meanwhile, an earlier ambiguous attempt even when this retry is definitely refused, or an
  identity taken over by a lock or the pending-message work). `send()` keeps this press's dispatch
  evidence (`mayHaveGone`, set by `submitPendingSend`'s `onDispatch`) separate from its original
  prior-attempt uncertainty (`priorMayHaveGone`), never reconstructing either from a later queue
  lookup. Composer and background retry warnings retain that earlier uncertainty too.
  `sendRefusedUnaccepted` separately identifies native non-acceptance, including
  `CHAT_SEND_CAPACITY` and `CHAT_SEND_DOCUMENT_PENDING`. These allow a retained entry to retry,
  but prove THIS attempt absent once its entry is resolved; they cannot erase an earlier
  ambiguous attempt. An
  announcement is never `uncertain`. The
  toast reports that outcome, before a move away ends the batch, and never the composer's
  contents, which cannot tell a sent message whose draft was kept from an unsent one: "sent",
  "not confirmed yet: don't send it again", "not sent" (an announcement: "may not have posted:
  check the feed before posting again", since `post_status` has no retry token), "not sent yet:
  press Send when ready", besides "not sent: the message changed" before a send.
  `postStatus()` now refuses re-entry (`statusPosting`) and clears the box only if it still holds
  what was posted.
- `VIDEO_EDITOR_SHORTCUTS` (`video-editor-ui.ts`) is the Keybinds page's "Video editor" list.
- `VideoEditor.svelte` props: `file`, `capBytes` (the server's `fileSizeLimit`, else the 1 GiB
  protocol ceiling), optional `position` ("2 of 3"), `context`, `onfinish(result)`, `passKey(e)`
  (keys the modal lets through to the app: App passes Lock and push-to-talk), and test seams
  `probe`/`exporter`/`thumbnails`. `onfinish` fires exactly once; an editor unmounted before it
  answered answers `skip` on its way out.
- `VideoEditorResult` (`video-export.ts`): `{kind:"original", post?}` uploads the picked bytes
  unchanged; `{kind:"edited", file, post?}` uploads a re-encode named
  `editedFileName(name, container)` with type `video/mp4` or `video/webm`; `{kind:"skip"}` uploads
  nothing for that file.
- `VideoReviewQueue` (`video-review.ts`) is the host side: one editor open at a time, later
  requests wait their turn (they never close the open one), `finish(id, result)` ignores any id
  but the open review's, and `rescope(scope)` settles every review bound to an old scope as
  `skip`, reporting the closed editor's context for the message. App mounts the editor in a keyed
  `{#each}` so each instance answers under its own id.
- `embedMedia`, `wikiEmbed` and `uploadFile` bind a batch to `videoEditorScope` (lock state, server,
  channel) and to `videoScopeEpoch` (bumped on every scope change, so a round trip away and back
  still counts); the wiki batch also to its page and the Files batch to its folder. Each checks
  before every item, after every review and after every upload. Once anything has
  changed, nothing more is reviewed or uploaded and nothing is attached to the composer now on
  screen; toasts say so (not on lock), including for queued reviews dropped by the change.
  Mouse back/forward buttons do nothing while an editor is open.
- The editor is modal at z-index 59: below the call bar, incoming-call prompt and floating call
  stage (60), above ordinary overlays. It keeps focus (a backdrop press, focus landing outside,
  and focus dropping to `<body>` when a focused control is disabled all return it), yields focus
  to the next queued editor, suppresses context menus over itself, and stops every key except
  those `passKey` lets through. App's `videoEditorPassKey` passes Ctrl/Cmd+L and an unmodified
  push-to-talk press only; the editor `preventDefault`s a passed unmodified key so it cannot also
  press a focused button.
- `video-edit.ts` is the pure model (cuts, removed pieces, trim handles, undo/redo, the export
  plan and per-frame/per-chunk mapping). `video-export.ts` owns the Mediabunny pipeline:
  `probeVideo`, `filmstrip`, `exportEditedVideo`, and `CappedBytes`. The export rejects with
  `ExportCanceledError`, `OutputTooLargeError`, or an `Error` whose message is a sentence for the
  person; library errors are replaced by a generic sentence and kept on `cause`.
- Mediabunny (MPL-2.0, pinned 1.61.3) is imported dynamically, so it is a separate chunk loaded
  only when an editor opens. See the threat model's pre-upload video editing boundary.

**Clip maker (2026-10-20).** The editor edits a `ClipDoc` (`clip-doc.ts`): `layers[0]` is the
picked video with its cut list and defines the output timeline; `layers[1..2]` are added videos,
picture in picture; `overlays` (text in a chat text effect, or a picture) carry keyframes; `audio`
items are music or sound effects. All times except layer 0's own are OUTPUT time. Media is
referenced by `source` id into the session's `MediaBin` (`clip-media.ts`; `"base"` is the picked
file). The host contract is unchanged except for one optional prop and one test seam:

- `music?: ClipMusicSource | null` (`clip-music.ts`): `list()` gives the channel's visible Studio
  songs `{id, title}`; `load(id)` gives `{take, gridMs}` from `scorePlaybackFromNative`, or rejects
  with the Studio's own sentence (unresolved conflicts, missing recipe). `load` lists the index
  again first and refuses a song that is no longer offered (expired or deleted since the list was
  shown) before reading its content, and the editor asks `list` once more when a composed clip is
  posted (`checkSongsOffered`), refusing the post with a sentence if a song the clip sounds is gone
  or the list cannot be read. Songs are kept in the bin under `songKey(id)`. App builds it with
  `studioMusic(ipc, {server, channel}, myIdentity)` for the active channel when there is one and an
  identity; the editor is closed by `videoEditorScope` on any channel change, so a review never
  reads another channel. Read only when the Music tab opens.
- `composer?` defaults to `exportClip(doc, media, {capBytes, signal, onProgress, container, name})`
  (`clip-export.ts`), with the same rejections as `exportEditedVideo`.
- Outcome rule: `isUntouched(doc)` gives `original`; `!needsCompositor(doc)` (only layer 0's cuts
  changed) gives `edited` from `exportEditedVideo(file, layers[0].edit)`; anything else gives
  `edited` from `composer`. `VideoEditorResult` is unchanged.
- Keys added: R (record motion for the selected overlay), L (library), and Delete removes the
  selected overlay, sound or layer before it falls back to the piece. Keys typed into the
  inspector's fields, sliders or the effect list are theirs: no editor shortcut fires.
- Files dropped on the editor go onto the clip (by type; refused types and over-size files get a
  footer notice) and never reach the page behind it.
- Heavy work (a song's read and render, a picture, sound or `.jamtake` decode) runs one job at a
  time across every editor (`JobQueue` in `clip-media.ts`, one instance in `VideoEditor.svelte`'s
  module script). Each job is admitted against the bin before it allocates (`MediaBin.room`, passed
  as `admit` to `renderTakeOffline`, `decodeSoundFile` and `decodeImageFile`), and a job reached
  after its editor answered does nothing. `JobQueue.run(job, signal, stage)` holds the queue
  until the job settles. `signal` aborting (the editor answered, or "stop adding") lets go of it
  sooner by its `JobStage` at that moment: `"light"` (nothing large allocated yet, e.g. waiting
  on an IPC read) at once and uncounted; `"heavy"` (admitted, holding a decode's output) only
  while fewer than `looseLimit` (1) heavy jobs let go of early are unsettled, otherwise it keeps
  its turn until one ends or it settles itself; `"pinned"` (an offline render) never. The
  editor's `heavy(gone, job)` hands the job a `HeavyStep`: `admit` (the bin's room check; passing
  it makes the job heavy) and `rendering()` (pins it). An abort never lets later jobs past one
  queued before it. `JobQueue.loose` reports the unsettled early releases. The post button is
  disabled ("Still adding to the clip") while any add is pending, with a "stop adding" button
  beside it that gives up on every pending add (each drops its result and its job's signal
  aborts). A file dropped while "Discard this clip?" shows is kept from the page but not added.
  `decodeImageFile(file, admit?, signal?)` checks `signal` after every await and closes what it
  holds before rejecting. `mixClipSound`'s `SoundLoader` now receives the mix's `signal`.

## 13. Call identity and Flipnote frame claims  *(Gate 5; desktop WebRTC; docs/GATE5-DESIGN.md)*

**Call signal identity (C0d).** `KIND_CALL_SIGNAL`'s wire is unchanged: the sender's Ed25519 key is
already in the authenticated request, and the receiver derives `DeviceId` from it.

- **Sync.** `ChannelSync::take_call_signals() -> Vec<(DeviceId, Vec<u8>)>` queues and drains the
  full verified id. Queue fairness keeps one share per `DeviceId`, with ties going to the lowest id.
  `send_call_signal(&DeviceId, payload) -> Result<bool>` returns `Ok(false)` unless `target` is a
  current member with a signed peer record stored under exactly that id (`peer_for_device`).
- **Actor.** `AppEvent::CallSignal { from, from_fp, payload }`. `from` is `DeviceId::to_string()`,
  64 lowercase hex, which is the `MemberView::identity` encoding. `from_fp` is the 8-hex
  `roles::fingerprint` of the same id, for display only. `ServerActor::send_call_signal(target:
  String, payload)` parses `target` with `DeviceId::from_canonical_hex`, which accepts exactly
  64 lowercase hex, and returns `Err` before queuing anything else.
- **Bridge.** The `call-signal` event payload is `{server, from, from_fp, payload(base64)}`. Command
  `send_call_signal({server, target, payload, trace?}) -> bool` refuses a malformed `target` with
  `VOICE.SIGNAL.FAILED`. `true` establishes local transport submission, not receipt or media
  connectivity. Successful commands record `VOICE.SIGNAL.SUBMITTED`; the former
  `VOICE.SIGNAL.DELIVERED` label in historical logs did not establish recipient delivery either.
- **Frontend.** It refuses an event unless `from` is 64 lowercase hex and `from_fp ===
  from.slice(0, 8)` (diagnostic `VOICE.SIGNAL.BAD_SENDER`).
  - Every call authority, session, budget, consent, claim and slot key is `from`.
  - Display, per-peer volume/instrument trims (`catcoms.call.*level.<fp>`) and logs use the
    fingerprint of that identity.
  - Jam drum seed material and `jam-take:v1` `parts` keep the fingerprint label from section 12, so
    their contract and golden behaviour are unchanged.
- **Legacy route.** `peer_for_fingerprint` serves DM invites only and returns no route when more
  than one current member carries the fingerprint.

**Optional router-mapped ICE routes (communication update, 18 October 2026).**
`prepare_call_mapping_controller() -> candidate` followed by
`activate_call_mapping_owner({candidate}) -> owner` claims one unlocked webview mount. After
resume/unlock this retires its predecessor even if the new UI never joins a room.
`prepare_call_mapping_owner({controller, server, room}) -> candidate` captures the current
native revision and binds the UI generation, server actor incarnation, group and room. Activation
compares that revision; a delayed prepare/activate cannot revoke a newer owner.
`end_call_mapping_owner({owner})` revokes exactly that candidate/controller/call, including pending
acquisitions. Its return is an authority barrier, not confirmed router deletion.

`map_call_port({owner, port, address?}) -> {grant, ip, port, mechanism, confirmed}` reserves a
physical port and native worker before router I/O. It revalidates the UI commit/session, registry
incarnation and exact call owner before returning a grant. `unmap_call_port({owner, grant})`
releases only that exact attempt; the old port-only command contract is unsupported. Lock and
server leave revoke native ownership. IPC cancellation does not cancel the responsible worker.
Frontend use additionally requires the exact call join, mapping slot and RTC peer; component
destruction tears down the old call, peer connections and captured tracks.

There are at most 8 prepared candidates (30-second monotonic expiry) and 64 process port slots.
Acquisition, cleanup and uncertain retirement all retain their slots. Acknowledged IGD deletion
at the original granting gateway refunds a slot; ambiguous IGD results and legacy PCP/NAT-PMP
worker retirement quarantine the port and capacity until process exit. This survives lock,
account changes and remount. At capacity, optional router mapping refuses while STUN/TURN still
operate. A definite IGD Add refusal is also conservatively classified uncertain; fallback is only
allowed after clean pre-mutation failure or acknowledged Add followed by successful deletion.
PCP/NAT-PMP tries one advertised protocol, because Client drop exposes no joined shutdown.
Router state can survive until lease expiry, including after process restart; no immediate
physical closure, native audio route or kernel proof of WebRTC socket ownership is implied.
See [the custody decision and evidence](communication-recovery/CALL-MAPPINGS.md).

**`draw` data channel.** `pc.createDataChannel("draw", {negotiated: true, id: 8, ordered: true})`
is created per peer connection beside `inst` (id 7), before the first offer. Older builds never open
it.

- **Capability.** Each generation gets an opaque `RtSourceChannel<"draw">` (`rt-admission.ts`) for
  the authenticated peer identity, minted when the peer connection is created. Reopen replaces it;
  close, removal and the end of the call retire it.
- **Admission.** Every delivery is charged against the identity's call-epoch gate before any parse:
  - UTF-8 cap of 1024 bytes;
  - all-frame bucket refilling 80/s with burst 160;
  - auto-mute after 10 s exhausted inside a rolling 60 s, for the rest of the call. Reconnecting
    does not reset it.
  - Then a frame must fit 200 bytes before `JSON.parse`.
  - Only `t:"c"` is accepted; any other `t` is charged and refused.

**Claim frame** (`draw-claims.ts`): exactly these seven keys, in any order.

```
{"t":"c","sn":<16 lowercase hex, not all zero>,"q":<integer 0..0xfffffffe>,
 "obj":<32 lowercase hex>,"fr":<32 lowercase hex>,"on":0|1,"ask":0|1}
```

The four `on`/`ask` combinations:

| `on` | `ask` | Meaning |
|---|---|---|
| 1 | 0 | Claim, or refresh of a claim |
| 0 | 1 | Ask |
| 0 | 0 | Release; also Pass |
| 1 | 1 | Malformed |

**Receiver rules:**

- **Session and sequence.** Per capability, the first valid frame binds `sn`. Within it `q` must
  strictly increase (`replay`). A new `sn` drops that capability's entries and retires the old one.
  A retired `sn` is refused (`stale-session`), as is a fifth `sn` on one capability
  (`session-limit`). A refused frame changes nothing.
- **Entries.** Keyed by `(sender identity, obj, fr)`. A Claim replaces that sender's Ask and vice
  versa; a Release deletes both.
- **Expiry.** An entry lives while less than `CLAIM_TTL_MS` (90 000 ms) has passed since its last
  accepted receipt on the receiver's monotonic clock.
- **Caps.** At most `CLAIM_MAX_LIVE_PER_SENDER` (4) live entries per sender. Claims and Asks spend a
  per-identity bucket refilling 2/s with burst 10; Releases are never charged.
- **Collisions.** Every live claimant is shown, sorted by identity. Two or more, counting this
  device, is "contested". Nothing resolves them.
- **Unreachable.** While a peer's connection is not "connected" (disconnected or failed):
  - its entries are hidden from every view and from the Pass check, but keep expiring;
  - its well-formed deliveries are held after being charged (refusal `held`), and malformed ones
    are refused. At most `DRAW_HOLD_MAX` (32) are held: on overflow, a frame superseded by a later
    held frame for the same (obj, fr) goes first, otherwise the oldest;
  - nothing is sent to it.

  When this side sees "connected" again, its live entries reappear and the held frames are applied
  in arrival order. They are aged from arrival and charged against the claim bucket at arrival.
  A link that never recovers stays suspended (the app restarts ICE on the same connection) until
  the peer is removed or the call ends.
- **Clearing.** A peer's entries (and anything held) are dropped at once when:
  - its channel closes or is replaced;
  - it is removed (bye, roster revocation, closed);
  - it is auto-muted;
  - the call ends.

**Sender rules:**

- `sn` is minted once per call join from the injected RNG. Every frame offered to an edge takes the
  next `q`, so each edge sees a strictly increasing subsequence. Exhausting `q` rotates `sn`. The
  claim and ask then count as untold on every edge, and are re-sent under the new session.
- **Delivery.** Each edge records, per frame, what its transport *took*: `send` returned true and
  did not throw. The app's `send` refuses on a channel that is not open, and a full buffer throws
  `OperationError`.
  - Every action, 1 s tick and recovery reconciles that record with what this device asserts.
  - What the edge lacks is sent. What it took and I no longer assert gets a Release.
  - A record of something I no longer assert is kept until the edge takes its Release, however old
    (the frame may still be in flight after an outage). A late Release is a no-op.
  - A refused or throwing send changes nothing and is retried next time, on that edge only.
  - Records are bounded (`DRAW_TOLD_MAX`, 8).
- The claim is refreshed on each edge `CLAIM_RESEND_MS` (30 000 ms) after that edge took it. An
  edge that opens is told my claim and ask. An edge that recovers is told what changed meanwhile.
- Each Ask is sent once to each edge, when it takes it, and never refreshed. A record the edge
  took before that Ask was made (an earlier Ask on the same frame) does not count.
- Claims and Asks are paced by a mirror of each receiver's claim bucket, kept per peer identity
  for the call, as the receiver keeps it. A burst coalesces to the latest claim, and a refused
  send is refunded.
- **Pass.** A holder's Pass is a Release, plus local suppression of auto-claim on that frame until
  the selection moves to another frame. An asker takes a frame only when an explicit Release of a
  live claim arrives from its holder while the asker's own Ask is live and nobody else claims it.
  A holder moving on also sends such a Release, so it hands the frame over too.

**Studio contract.**

- `Studio.svelte` receives `claims: StudioClaimSnapshot | null` and `claimActions:
  StudioClaimActions`.
  - The snapshot is a frozen `{self, entries, local, asksOnMine}`.
  - The actions are `select`, `claim`, `autoClaim`, `release`, `ask`, `cancelAsk` and `pass`.
- The app supplies a snapshot only while `inCall && activeServerId === callServer && view ===
  "studio"`. Every asserting action re-checks that scope, and losing the scope releases the claim and
  cancels the ask.
- Painting calls `autoClaim` unless that frame is already claimed. Every selection change calls
  `select`, which releases a claim and cancels an ask for any other frame and lapses Pass
  suppression.
- The app rebuilds the snapshot only when the session's `rev` moves, or once a second while a
  countdown is live. A refused or no-op frame does no view work.
- A draw auto-mute records `VOICE.DRAW.ABUSE_MUTED`, with no identity or content.
- No Studio edit, save or native path consults claims.
- **Wiring.** `draw-wiring.ts` binds an edge:
  - `openDrawEdge` creates the channel, mints the capability, and routes `onopen` (live
    generation only), `onmessage` and `onclose`;
  - `drawConnectionState` maps "connected" on an open channel to `edgeReady`, and any state other
    than new, connecting or connected to `peerUnreachable`.

  `App.svelte` and `scripts/claims-webrtc-check.mjs` both use it.

## 14. Gate 6 export codecs and connected candidate

`apps/desktop/src/studio-export.ts` provides `exportScoreTake`, `exportFlipnoteTake` and
`studioPatchUnion`. Inputs are resolved export views, not native admission capabilities.
Score input is `{id,bpm,bpb,steps,patches,cells}`: object id is 32 lowercase hex, headers use
the creative design ranges, cell keys are canonical `step:row`, and values are exactly
`{k:"n",p:<patch id>,len?:<sixteenth steps>,vol?:1..100}` or `{k:"d",pad:0..9}`. Note length is 1 through
the remaining score steps; absent `len` preserves the original one-step draft. `vol` is the note's
authored level in percent of its recipe; absent means full level and is kept absent (the exported
take's note-on carries it as `v`). Superseded 2026-10-20 (see "Score layers and additive merging"
at the top): input may instead be `notes: {step,row,value}[]`, overlapping holds play on their own
lanes instead of refusing, and the connected consumer no longer refuses on readiness; it exports
what `score-voices.ts` plays and counts the rest as skipped. Patch keys must equal the existing
jam recipe hashes. Up to 4096 notes and 64 recipes are accepted. Notes beyond the requested score
length refuse at this leaf (callers clip or skip them first). Flipnote frames still refuse on
unresolved overflow/conflicts.

Context carries `{group,exporter}`. `group` must come from the stable backend group identifier,
not a local numeric server alias; the helper can enforce only scalar-text/UTF-8 size bounds.
`exporter` is the full 64-hex device identity and is a content label, not live authority.
Flipnote epoch is a u64-bounded `bigint`; numeric or noncanonical string alternatives are not
accepted by the leaf API. Framed SHA-256 and raw object-id/u64 bytes follow creative design 2.0.
The no-score and score call/lane derivations are pinned by `studio-export-v1.json`.

Score patch ids sort ascending; distinct SFX patches sort ascending after them. Shared ids
deduplicate only identical verified recipes. More than 64 union entries refuses. Note-on `p`
indices retain their score meaning after the append; its required legacy `w` follows the first
oscillator. Notes use integer sixteenth-step timing, note-offs precede note-ons at equal times,
and the final sorted events receive `q` from zero. Every take passes the unchanged jukebox
`validateJamTake` validator. All mutable inputs are copied before hashing can yield.

`pixa.ts::encodePixa/decodePixa` implement design 2.16's `PIXA` layout. Low-level SFX entries
are `{frame,patch,note,durationMs}`, with zero-based frame/patch indices and authored hold
duration in 1..600000 ms. An emoji sound source supplies its existing validated `len`.
`exportFlipnotePixa` accepts resolved stable-id frames/SFX, checks their links, sorts SFX by
ascending source id and builds
the patch-indexed take before encoding. It does not fetch blobs or prove their CIDs.

Caps are 999 frames, 64 KiB per PIX frame, 8 MiB summed frames, a 512-KiB canonical take,
4096/eight-byte SFX entries (32 KiB) and 9 MiB whole package. The unreleased SFX layout adds
u32 LE duration to the earlier four-byte draft; strict framing refuses that old layout when
SFX is present, while empty-SFX packages are unchanged. All frames are validated 192x144
PIX1. Decode bounds and copies one owned input snapshot, then checks complete framing before any
raster is decoded; Buffer/subclass/shared-memory input cannot change validated bytes afterward.
It expands one PIX at a time for validation and returns owned encoded frames. Strict UTF-8 and
equality to the take validator's
normalized, canonical Studio JSON reject duplicate fields and alternate byte spellings. Trailing
bytes, invalid SFX indices/notes, missing recipes and malformed PIX/takes refuse.

The leaf helpers do not perform native calls or own persistence. Connected session/native callers
now enforce current scope/readiness, actual held CID/length custody and durable promotion before
publishing a separate reference. `publish_pixa` and `export_studio_gif` are documented above.
A PIXA is playable-content packaging, distinct from recovery/draft backups; browser download
requests, blob custody, provisional reference Save and native GIF saved-path acknowledgement are
different outcomes and must not be reported interchangeably.

Authored durations now reach the same engine through engine-minted archival event capabilities,
including the existing local/shared `.jamtake` consumer; raw live notes keep the 30s lost-off
watchdog. Combined events/seek reconstruction are bounded per tick, suspended remote playback
cannot resume the context and pending download cancellation survives Deafen/navigation edges.
Shared-deck PIXA, a global viewer and bounded silent inline previews are implemented through the
existing transport/file-reader/StudioAudioSession paths; see the current Gate 7 handoff above.

The static Rust `ScoreOp` codec and frontend types are reused by the implemented typed Score
target/native/session path. Shared canonical vectors and exact bounds remain documented in
`GATE6-SCORE-CONTRACT.md`; final evidence after the reviewed SoundRecord backend recovery correction
are in `GATE6-ACCEPTANCE.md`, not inferred from this codec contract.

The stateful continuation adds `StudioTarget::Score` and `StudioProjection::Score` in core P1.
Optional authored title/BPM/BPB/step registers preserve complete winner/alternatives. Absent
values default to empty/120/4/16 without invented provenance. Cell/recipe slots retain a raw
register of optional values; any live removal makes effective presence false. Clear and remove
on absent slots record intent. Later Sets supersede exact observed same-property predecessors,
not unseen removals. Readiness flags conflicts, overlap, missing recipes, extent and cap overflow
(diagnostics only since 2026-10-20; layered notes are add wins, see the top section).
Score snapshots use explicit payload prefix2, and score restart units require trailing family2
even when pristine. Existing Index/art bytes are unchanged. See `GATE6-STATE-DESIGN.md`.
The native diagnostic shape `kind:"score"` uses optional header registers and cell/patch maps
whose entries contain `{removed,register}`; `removed` is not inferred from raw selected content.
Exposing these core types alone grants no request/wire authority; the candidate's explicit native
family/custody path is described above. Unsupported adapters refuse rather than falling back to art.



### Owned bounded blob-read preparation (19 October)

`BlobStore::prepare_read_bounded(cid, max_bytes)` returns a native-only `BlobReadPlan`. The caller
must reserve `BlobReadPlan::memory_bound(max_bytes)` **before** preparation, retain that exact
credit through actual blocking execution/result/page construction, and revalidate its own original
request/group/lifecycle authority and `BlobReadResult::is_current()` before any signing or effect.
Preparation does no disk I/O; `run(self)` performs bounded blocking read, at-rest opening and CID
verification. Results expose only borrowed bytes and their current storage fence. No paths, keys,
serialization or clone API escape to the caller. A sealed worker holds only its zeroizing native
at-rest key, never MLS/device/file-wrap keys or a store borrow.

Bounds: max 16 MiB, 33 captured sources (primary plus completed retained owners), compact 4096-byte
path capacity, eight parent fences, aggregate resident snapshots at most the declared maximum.
The explicit buffer/metadata ceiling is `4 * (max_bytes + 41) + 256 KiB`; it excludes allocator/OS
and unrelated process overhead. An 8 MiB + 44-byte file chunk needs more than 32 MiB. Captured
errors use a closed no-heap representation. Store/winner loss, deletion, poisoning and scope loss
retire pending/result fences; private partial candidates never enter public preparation.
`ProtectedBlobs` forwards this and all three V4 Keep methods through the native store factory.
These primitives alone start no worker and enable no indirect service.

`Responder::cancellation_authority` is transport reply lifetime only. Receiver Drop revokes it
synchronously; `cancelled` also observes original ingress loss. Successful receive/transfer retires
it BEFORE the network response send. Drivers retain their original ingress authority for that send
and retain all actual request/response credits independently. It grants no membership or deadline;
deferred service must compose those checks. Fire-and-forget notifications can have no receiver and
must not be rejected by a blanket reply-lifetime filter.


`catcoms_sync::file_service::read::SourceReadRuntime` adds actual capacity custody around that
primitive: `new(Arc<dyn FileReadExecutor>)`, `prepare(group, &dyn BlobStore, &Cid, max_bytes, Arc<dyn RequestAuthority>)` and
`start(FileReadTask) -> FileReadFuture`. All public runtime constructors reuse the process-static
pool. It reserves 40 MiB before preparation, at most one per full group and two process-wide;
`max_bytes` is at most 8 MiB + 44 bytes. `FileReadTask::run(self)` transfers the same affine owner
to `FileReadCompletion`, whose result is borrowed only. The app executor factory
`catcoms_app::file_source::runtime()` uses real `spawn_blocking` and retains the whole task even
when the returned observer disappears. These APIs are native-only, never serialized or exposed
as commands. They grant no membership/request/session authority and activate no new service.


Transport now reserves `FILE_BRIDGE_KIND = 29`, `FILE_SOURCE_KIND = 30`,
`FILE_SERVICE_REQUEST_MAX_BYTES = 2 KiB` and `FILE_SERVICE_RESPONSE_MAX_BYTES = 72 KiB` in
`catcoms-rt`. These are capacity classification, not handler registration or forwarding authority.
`BytesCodec` captures a value-only limit on each pinned libp2p request/response substream, resets
it for every request (including empty/legacy), rejects new requests after at most header + kind,
and rejects response lengths before allocation. Oversized writes fail before header output. Old
5/27 and other legacy reads keep the 16 MiB limit; local writes above that existing peer-readable
limit now fail earlier rather than writing a frame every released reader would reject. Unknown
new kinds still receive ordinary empty refusal from an application without the handler.


Source read authority is now mandatory before reservation/snapshot and at the actual worker read
admission. Task/completion retain that same observing authority, without retaining its revocation
publisher, Root/store or signing keys. `SourceReadError::Revoked` is distinct from absent/error
storage. A completion retains its result and credit after revocation; `result()` is a checked
borrow and may return Revoked, but cannot recall a previously returned borrow. Fresh checks at the
actual signing/send edge remain mandatory. Already-admitted blocking I/O cannot be recalled.


The native-only `file_service::wire` types define four v1 signature domains: original grant,
one-hop delivery, source page and helper wrapper. **The normative v1 grant hash is BLAKE3 over
the complete raw signed kind 29 frame**, including its tag, canonical body, requester key and
signature. Changing this digest or its input is a wire compatibility change. Each response binds
that hash; the source/helper body need not repeat its original fields. Canonical maximum complete
sizes are 707, 893, 65,691 and 65,842 bytes respectively. Parsed fields are immutable borrowed views;
parsing does not verify a signature or authorize current service. Explicit signature verification
still does not establish current membership, binding, replay/rate admission or a file read intent.
No new kind is dispatched. The proposal records the remaining activation requirements.


### Connected file-service admission policy (inert)

`AdmissionRuntime::process()` is the sole production constructor; full-device/group quotas and
replay rows survive Root/executor replacement. `admit_ingress` spends actual authenticated
sender precrypto capacity and returns an affine exact-frame/native-scope ticket. `verify` checks
closed shapes and C/B signatures, not current membership. `preflight` reserves nothing; acquire
actual resources and revalidate current native scope before atomic `commit`. Commit either debits
all identities/aggregates and records the original nonce or changes none of those work rows.
Ingress charges are separate. No refund follows an ambiguous handoff. Clock sampling, pruning
and commit share one mutex; deadlines use this runtime's monotonic clock. Exact limits and
restart semantics are in [the bridge proposal](communication-recovery/FILE-BRIDGE-NEXT.md).
This API does not activate kinds 29/30 or grant Root/native/member/connection authority.


### Final response effect authority

`Responder::try_respond_with_authority(bytes, observer)` adds an optional native effect gate,
checked before response capacity admission, at receive, and again by the real driver's final
copy/send admission. `ResponderReply::is_current()` is independent of original transport ingress;
drivers check both. `data`/`into_bytes` and custody transfer do not grant authorization. Legacy
`try_respond` keeps its behavior. The final observer must exclude reply-lifetime cancellation: that
wait lifetime ends when the driver receives the response, before network sending. Deferred work
uses scope plus reply lifetime; final response uses scope alone. Revocation cannot recall an
already admitted send or refund still-owned byte clones, lower requests or response copies.


### Existing file-job lifecycle observers

`ChannelSync::file_effect_authority()` captures an observing Root/member/policy generation and
refuses inactive membership. It grants no manifest, destination, peer standing, execution budget
or new bridge permission. Observed MLS/policy transitions retire old observers before optional
voice returns; Root Drop closes its first-field publisher. Existing legacy direct reads retain
their current compatibility eligibility. File jobs retain the same observer through local steps,
retries, lower admission and completion.

The actor adds its own unique generation, retired before stop acknowledgement, terminal event
wait or freeze Ready/lease wait. Nonterminal freeze/ack cancellation issues a fresh generation,
never restoring old work. Native background Keep attachment additionally composes the exact
registry entry with the full account-generation cancellation object. Entry replacement/removal
retires under the checked row guard, before a removed row is returned across later awaits;
Drop is a backstop. This native attachment is not yet used by every external/manual download
command or the unimplemented connected file service. Actual lower credits are separate from
all these effect observers and remain owned until actual retirement.


### Actual service-response capacity and source observation

`Responder::try_respond_with_custody(bytes, effect, service_owner)` preserves both independent
driver response capacity and prepaid service ownership through original Bytes clones and the
actual native pending response. Bytes ownership alone would end at the driver's Vec copy.
The explicit service owner grants no authorization, refunds or additional transport capacity.

`FileReadCompletion::storage_is_current()` observes only a verified positive result's weak
store/winner fence; no bytes, native permission or wake are supplied. It ignores work authority
by design: reply receive retires that lifetime before final send. A sender must compose this
storage observation with its independent native/Root/member/deadline gate, while retaining the
whole completion as actual response custody. Missing/error false is not an absence assertion.

The inert `HelperCapacity::process()` singleton reserves at most4/full group,8/process and1 per
original full device/group. A non-Clone HelperChain mints at most four affine HelperAttempt
tokens; timeout/source rotation cannot reset them. The eventual pending-request builder must
consume each token once; exported keepalive is accounting only, never submission authority.
`into_response_custody` consumes the outer chain and transfers the same credit. A1MiB charge
covers a conditional944KiB explicit-buffer envelope; active-handler allocation auditing remains
required. These APIs do not enable kinds29/30 or establish indirect file availability.


### Requested native file-read ownership (19 October checkpoint)

Native inline download, streamed save and media requests capture the authorization generation
before their first authorization await and retain the exact registry-row/account observer across
actor queueing and every chunk. `read_file_range_cancellable` carries that scope through
`ReadFileRange`; the compatibility `read_file_range` wrapper has no native authority and is for
non-native callers. Composition preserves the complete caller cancellation and identical lower
keepalive. Local/network AEAD opening rechecks the original scope before storage admission.
Media head/cache and final scheme response, saved-file inspection/reveal, and progress retain
that original scope. A later unlock or registry replacement never authorizes old work. Refusal
after a saved file was already published does not delete that verified file.

Separate whole-job custody admits at most4 read jobs/actor and8/process, without waiting, before
staging/head/range allocation or durable Keep run/debit. Sleeps and local/network continuations
retain the owner until all job buffers retire. Actual lower attempts keep their independent4/8
custody through real transport retirement; upper cancellation does not refund them.

### Owned native confirmation result bridge (22 October continuation)

Trusted Rust only: `ServerActor::submit_voice_confirmation_result(grant, action, &body, tag)`
and `commit_voice_confirmation_result(...)` forward sealed/opened results to the existing Root
methods. `VoiceConfirmationBody::from_owner` accepts a trusted prepaid native owner, at most
128 inline bytes/alignment64 and528 result bytes. It has no public Clone, serialization,
mutable bytes or extraction API. The caller must fund the actual backing allocation and the
4KiB fixed actor contribution for its entire lifetime; a size cap does not bound nested heaps.
Construction invokes the owner's slice callback once, outside all guards. Root receives only
the cached immutable slice and independently validates actual native grant/action/tag.

A single body Flight refuses concurrent queueing or reuse while a completed output remains
uncollected. `VoiceConfirmationCompletion::result()` returns small exact outcome metadata;
the Completion retains its actual original body until collection. Capacity/Stopped does not
consume the caller's body or permit recomputation. A receipt is never a drainage assertion.
Native `Phase::result_body` prepays from the original Phase and returns the same Buffer on
range, foreign-Phase or local capacity refusal. Detached task/physical Session ownership still
needs its own bounded accounting in the unfinished dispatcher.

`HandoffLoan::retire_confirmation(self)` closes only its ORIGINAL confirmation plan. It is a
native capability, not a handshake-ID lookup or SDP transfer. Existing input/engine/lower/copy
owners may still hold the96KiB Workflow. `Phase::close_confirmation` cannot relabel an ordinary
already-draining close as full-plan retirement. A local phase-drained bit is not full Workflow
release. This bridge adds no Tauri command, renderer result API or live dispatch.

### Private action framing and native physical collection (22 October continuation)

Native `Incoming::result_body` requires an actually opened Result/Data frame and an exact native
output range within its plaintext. It pins the original Phase Buffer in VoiceConfirmationBody;
range, foreign-Phase and local capacity refusals preserve the same allocation, bytes and request
metadata. The remaining request retains its original one-use reply nonce. This API does not
resolve purpose/action authority or fund a detached dispatcher task.

The inactive `requests` codec and `voice-ipc-actions.ts` encode version1 plus the complete peer,
join, key reference and u64 epoch. Input/Close are105 bytes; Begin106 (canonical retry flag);
Admit157; Result187 plus at most528 output bytes; receipt ACK185; Settle153; FinalACK137.
Action-bearing requests include original serial/version/input tag. All integers are big-endian;
browser u64 values are canonical decimal strings, never numbers. Truncation, trailing bytes,
unknown versions/flags and zero action serial/version refuse. Existing authenticated framing
supplies operation and RowId; this decoder authenticates nothing. Begin's routing convention and
full same-header/purpose/action enforcement are still dispatcher work. Receipt digests have a
closed binary outcome/error encoding, omit retired and must match the retained native receipt.
An ACK digest never constructs a Root receipt or grants new protocol authority.

Service shutdown permanently closes Registry and physical Session admission, drops its listener,
and waits for actual original physical owners, including detached work/completed replies found
through retirement witnesses. No native guards or UIcommit cross that await. One existing
process-paid service task supervises the fixed64 Session positions sequentially; no extra queue
or per-Session task is spawned. This adds neither an action command nor browser drainage proof.

`derivation_result::commit(context, route, incoming)` is an inactive trusted-native executor,
not a Tauri command. It requires the actual already-opened Result/Data request from that Route's
Session. Complete purpose and action identity resolve against its SAME authenticated header RowId.
Nonempty output or a wrong empty-output digest refuses before Work. Existing receipt recovery
takes no additional data/task contribution or grant upgrade. Current actor admission repeats
the original UI-generation/selection/channel fences and owns UIcommit through actor completion.
Its detached Worker/Response keeps the original Work,8KiB task contribution and inline request
until actual collection; Work/task custody drops before the physical Header. `into_parts`
returns fixed result metadata plus the still-owned original request for its single Control reply.
No timeout, caller cancellation, receipt or native task completion acknowledges browser drainage.
This executor has no listener consumer and does not implement the seal/open result path.

## Original SDP row custody (25 October; inactive native adapter)

Native SDP action entries use the same bounded32-slot Index as confirmation entries, with
separate Pending/Live/Drained bodies and one fixed2304B history fee per original Seal/Open.
A borrowed candidate hashes bounded exact Seal bytes with Root's canonical BLAKE3 domain
before native admission guards. Installation repeats original Session/parent/selection/
KeyClaim/SDK/PC/purpose identities and current native/Root intent fences. Equal renderer
labels cannot manufacture these original allocations. Generic confirmation work projection
excludes SDP entries rather than treating plan(None) as obligation-free.

Parent purpose closure is latched before lookup, including when no child entry exists.
Resolve then reports identity/close intent only; absence is not a negative Actor publication
witness. Exact late publication capture needs no current permission, but attachment checks
the retained plaintext commitment. A mismatch retains the same original Action, closes IO
and refuses SDK exposure. Known unstarted work may retire through Root's negative-only gate;
unknown handed-off work cannot. Actual workers/observers/IO/engine/ACK still gate compaction.
These Rust-only primitives do not dispatch opcodes15..27 or expose browser Input/RTC grants.

### Sealed inactive checkpoint join-source DATA

`PreparedDirectJoin::seal_source` binds the exact actual never-started client source once to its
immutable journal context; same key/binding retries reuse identical encrypted bytes. First request
poll, completed or recovered state closes sealing. `SealedDirectJoinSource` imports bounded
ciphertext only; `RecoveredDirectJoinSource::open` authenticates and checks complete framing,
original canonical invite and actual stored selected private bundle. The recovered object exposes
inert labels only and NO finish/into-Prepared/plaintext adapter. It is not mounted journal/Fresh/
Current/Saved authority. Actual fees and mounted-source resume admission remain caller/next-stage
gates; legacy join bytes and expiry policy for new admission are unchanged. See
[sealed source contract](communication-recovery/CHAT-SEALED-DIRECT-JOIN-SOURCE.md).

### Explicit Pending-only join catalog checkpoint

The retained direct client has a private READY normalization/signature-only DATA boundary shared
by its existing legacy finisher. A valid inviter signature alone is not selected-package/routing
acceptance; the legacy consumer still runs every actual SDK/policy/provider check before completion.
Neither helper is public or turns a recovered source into a runnable Prepared object. The future
execution consumer still needs its actual original journal/arm/counter/retained-input owners.

`JournalledCheckpointJoinPreparation::activate_original_transport` consumes a saved Active source
and ONE actual T/trusted finite-checkpoint endpoint into `ActivatedCheckpointJoin<T>`. Failure
returns the SAME preparation/T. The wrapper exposes only original negative close/cancellation
and local route eligibility DATA, with no network/old-initializer/ready/source getter. A fixed
bounded predecessor exclusion is installed under original admission after actual catalog/file/
root confirmation; Store retains only weak task signals and an independent real metadata fee.
Same-revision rebind after Drop refuses. Pause closes its old original before scheduling IO;
only the exact later saved schedule may register a new task. This is not the execution-grant,
receipt, intent-backed scope or terminal handoff API. The registry grants no permission to call
old generic issuance. Future scope installation/terminal release requires its actual original
consumer and must preserve its live reservation sender through Current.

`PendingJoinCatalogPolicy` + `ServerStore::open_with_pending_join_catalog` configure only a NEW,
already-v6 physical mount. Default open stays Empty-only and old unjournalled checkpoint join
preparation is refused on configured mounts before reserve/mint. The actual ready-source
`prepare_journalled_owner_checkpoint_join` returns opaque DATA with save/pause/resume methods,
no transport/old-initializer/ready conversion. It coalesces exact retained invites/keys and keeps
uncertain ciphertext/original/fee in Store for exact retry. Whole catalog-v2 parent/generation
and source-basis CAS precede fixed I/O; no callback declares unknown namespaces supported.
ARCHIVE2/root-kind2 and non-Pending phases remain closed. See
[Pending contract](communication-recovery/CHAT-PENDING-JOIN-CATALOG-CHECKPOINT.md). All13 new
regressions remain UNRUN; native/SDK/global/activation and full cold-partial recovery stay open.


## Private checkpoint join arm and signed-input DATA boundary

The explicit Rust `CheckpointJoinExecutionPolicy` (or explicit composition with the actual
archive-bootstrap physical opener) selects JOIN1 descriptor-version2 before cleaners. Default,
Pending and archive-only readers still reject that version. This is finite OwnerFact-v1 root
kind1; it is not the production public-owner-v2 invite path.

A saved source moves through `ActivatedCheckpointJoin<T>::into_network_execution` to one actual
`CheckpointJoinNetwork<T>`. Initial grants and exact submission ordinals are saved before Sync
accepts a unique runtime ticket; `ensure_submission_armed` retries one genuine warm invocation
and `next_submission` explicitly spends another unit. Cold restore never mints an unstarted
ticket and exhaustion never renews a grant. All connected requests use original cancellation,
connection-lease/no-redial checks and lower-completion keepalive.

Sync's retained cell keeps inviter-signed INPUT DATA before any fallible journal save/return.
`persist_received_input` or Store's fixed-five `persist_retained_checkpoint_join_inputs` writes
that same encrypted DATA after caller Drop. The distinct ReceivedJoinInputPermit has only same-
physical-mount DATA authority: under final original serializers it admits exactly one Input
change with source/counters/schedule/other rows/descriptors unchanged. It never grants membership
or a writer. The host traits are trusted Rust boundaries; arbitrary implementations are trusted
code, not authenticated disk evidence. See CHAT-DESTINATION-JOIN-EXECUTION-SCHEMA.md for the
explicit remaining RetryGrant/SDK/Intent/Current/native/heap gates. All new tests remain UNRUN.


### Retained JOIN source exclusion at generic admission boundaries

A fixed-five per-key negative check reads the actual configured catalog current and Store-owned
pending candidate summaries under admission then catalog. An exact group/full-signer source
remains reserved when paused, after its worker drops, and on cold reopen before activation.
Generic preparation checks it before issued/dirty retry and before nonce/RNG work. Previously
captured finish/AlreadyCurrent, positive resolve and positive storage also check before any
covering callback or subordinate saver/head writer. Holding admission prevents a source from
appearing during the later synchronous effect, so subordinate permit validation does not acquire
catalog after a head lock. Retirement, same-original negative repair and unrelated-key work remain
available. This is negative exclusion, never an intent-backed scope/Current bypass. The actual
journal ScopeIntent consumer remains separate. Four additional regressions are authored UNRUN.

### Private original archive founder and saved intent

The concrete archive-bootstrap physical opener exposes `ArchiveFounderPolicy` and owned
`ArchiveFounderInputs<T,R>`, never a supplied Server/snapshot or decoded positive proof.
`prepare_archive_founder` binds one trusted local invocation32 to the full signer, bounded name
and immutable limits/allowance, returning either its original creator or inert Existing status
with the actual inputs returned. `advance` retains cached debit bytes and exact held-file debt;
only the original saved file/parent result and shared one-shot CAS admit `Server::found`.
Cold/foreign/matching-byte records cannot recreate a group. No actor or network starts here.

`into_ram_plan` preserves the same creator on refusal. `prepare_ram_plan` samples its nonce once
and registers a weak exclusion without creating a scope row. `save_founding_intent` keeps actual
source/admission/pins/canonical custody through the concrete target/link/journal barriers, with
Root rechecks after filesystem waits. Only an actual retained SavedFoundingIntent can replace
that exact transient exclusion; the original creator still owns the sole revocation life.
Completed metadata drains outside writers. The only public outcome is unexposed intent progress.
Scope attachment, source preparation/execution/save, closed-result recovery, Current and native
activation are separate unfinished consumers. All new compiled regressions remain UNRUN.

### Store-admitted JOIN catalog DATA repair

A separate private RetainedJoinDataRepairPermit matches the same actual mounted.pending runtime
identity plus original expected/next frame and plaintext commitments after admission->catalog.
It repairs only that previously admitted immutable output, even after its admission row retires;
clean loaded inventory, actual format/policy/mount/pin and whole-file/stage/root checks remain.
First admission still uses the original full row/task or restrictive genuine-input permit.
Repair cannot first-admit a source/counter, issue a ticket, renew a task, grant Current or refund
units. Cold parsed bytes cannot reconstruct the opaque runtime identity. Dirty negative inventory
must be repaired independently. Four additional regressions are authored UNRUN.

### Private saved-intent source preparation and RAM registration

`ArchiveFounderPlanning::into_source_preparation` preserves the original on early refusal and
creates `ArchiveFounderSourcePreparation<T,R>` before private scope mutation. Its closed phases
retain exact producer originals through staging, signed genesis, cached S0 and encrypted source.
`prepare_private_source` returns only unexposed in-memory progress; a consuming freeze refusal
closes the original and cannot sign again. The saved-only reservation has the same weak creator
revoker and Some(1) durable revision, without a new publisher or Current binding.

`register_private_source` reserves distinct real source custody before one-time detach. Actual
Transferred/source/context checks and borrowed writers govern Root registration, which moves
both complete ciphertext and fee from caller Options into inert Store RAM before any SP write.
Refusal preserves both Options; lost-handle recovery requires the same original registered cell.
No production cipher getter, cold source adopter or positive saved-source token is exposed.
SP/arms/source-file persistence, SDK restore, Current and native activation remain separate.
All eleven new compiled regressions remain UNRUN; static review is clear, not build validation.

`ArchiveFounderSourcePreparation::save_source_prepared` now caches an actual
`SavedBootstrapSourcePrepared` from the concrete Root small-journal writer. Complete source
ciphertext must already be in the same registered cell. Root caches immutable SP/seed frames,
admits their exact operation before first file mutation and records saved evidence only after
current/file/parent barriers. No external saved object points back from the cell into itself.
Lost local results use the same source/operation; neither parsed counters nor equal cold bytes
construct a result. Registered validation uses the exact admitted/saved SP file, while the FI
read API remains exact-FI-only. All full comparisons precede final current bytes/identity and
Root/negative proofs. This interface admits no large pass/source file, SDK restore or Current.
Eight additional regressions remain authored UNRUN; combined adversarial static review is clear.

`ArchiveFounderSourcePreparation::save_source_files` now consumes an actual original saved SP.
Before large I/O it persists a contiguous SP successor with the SAME full context/source/marker
and incremented original io_spent. Only a non-Clone preconstructed Work can run that arm; its
Drop abandons it, never reconstructs/refunds it from a count. Small ambiguity repairs the same
cached operation before another separately charged pass. All quota/metadata/output/session
resources precede debit; bounded already-paid DATA-opener allocations occur inside the pass.

The actual file pass runs outside all admission/pin/canonical/Root/registry/source-cell guards.
It owns the SAME physical session loan through blocking I/O/cleanup; idle output debt owns only
held file objects, never keys/session/task/publisher. Its historical completion is retained in
the actual cell. `SavedBootstrapSourceFiles::validate_original` requires the same cell, exact
latest saved arm/run, original root/target/source and named output identities/lengths plus final
negatives. Global result writers use only try_lock on the long output mutex, and perform no
full-frame read/hash/decrypt there. An old SavedSP remains an ancestor event receipt, never a
replacement for the actual selected current. This is warm, unexposed source progress; no cold
positive result, SourceSaved terminal record, head/scope Current or native creation is implied.
Thirteen new regressions are authored UNRUN; final actual-diff static review is clear.

`ArchiveFounderSourcePreparation::save_source_terminal` now creates the distinct actual
SourceSaved closure. Its private prepared witness retains the SAME completed run/saved arm and
named output objects before any top-journal change. It derives the exact tag5 terminal payload
from that actual parent, preserving context/source/marker/io_spent. No request frame, parsed
count, literal success flag or old saved event is accepted as completed work. The new opaque
saved-terminal result requires actual seed/stage/current/parent barriers; old SavedFiles remains
arm-current-only. Lost local handles first look up the exact actual prepared closure, before
any call to that old API. All metadata/control/event layouts (at most10 events) are explicitly
included in the same source-custody invoice. Registry handoff/retirement remains a later actual
Current consumer. Eight actual writer regressions are authored UNRUN; final static review is clear.
Cold terminal DATA is not a warm token, a write-budget refund or a paid typed SDK/Current read.

The explicit new-physical `ArchiveBootstrapCatalogPolicy::with_bootstrap_source_data_read`
enables `ServerStore::read_saved_bootstrap_source_data(group, full_signer)`. It uses actual
Root/target/control custody and a complete authenticated locator followed by independent
debit/full-marker/terminal validation. All four controls are classified; any stage/seed refuses.
One actual READ_FEE (3MAX_SOURCE_FRAME+1MiB fixed) precedes all small/large buffers. A shared
once-state is consumed before full read; failure does not revive it. A later trusted local call
is a NEW paid read, never a source-write refund. Source and both separate genesis pages are
verified outside Root with explicit capacities/EOF probe, then original controls/objects and
negatives are rechecked. Read-only Work has no Store/session; its ephemeral dbkey never enters
the retained capture. `RetainedBootstrapSourceData` owns opened DATA and the SAME last fee;
its borrower/validate_original do not issue Current, SDK payment or an IPC/native lease.
Downstream copied seed/node metadata needs its own actual retained payments. Nine reader tests
plus one locator regression remain authored UNRUN; actual code static review is clear.

`ServerStore::prepare_genesis_seed(source, GenesisSeedBudget)` is now the actual owning
read→SDK DATA consumer. It reserves independent SAME-pool provider/backing/payload/metadata
and SDK graph payments outside writers; the loader keeps its SDK fee last in both device/group.
Original source checks surround fee waits and decode. `RetainedBootstrapGenesisSeed` owns seed,
source and last non-SDK fee; accessors borrow only. `ReturnedBootstrapSourceData::into_parts`
returns that SAME source/read fee with a fixed `GenesisSeedRefusal`, not a growing SDK error.
No runtime/Current/native authority or owned raw-seed extractor exists. Later runtime methods
must acquire actual generic parts/refusal layouts before allocation and preserve all fees.
Six tests are authored UNRUN; final actual source static review is clear.

### Explicit original checkpoint retry continuation

`CheckpointJoinNetwork::ensure_retry_grant` is a trusted local ACTIVE-source action. It retains
ONE exact checked grant/revision target and outcome; repeated/lost returns do not create another
grant, and a changed limit refuses. `next_retry_grant` starts another explicit local action only
after completion. Paused/newer schedules and received INPUT refuse; this is not a remote command,
automatic timeout policy, SDK completion or Current. Original lifetime ordinal/latest arm remain.

First admission atomically reserves the exact new task identity and Store candidate under
admission->catalog BEFORE r2 becomes visible. The caller alone owns the new sender. Same-version
coalesced consumers cannot steal Reserved even after weak expiry. Only actual same-byte file/
rename/root barriers mark the private original outcome SavedData; repair cannot activate it.
Exact original-owner finalization additionally crosses current whole-file/root/source/pin gates
before Active. Registered task/cell ownership is retained before any fallible Sync attachment.

Sync's opaque continuation moves the same immutable source to a new cell reserved to the SAME
physical Bound identity, retaining its T/target/ordered prefix. Both bind claims stay true forever;
no alternate T or caller prefix is accepted. The old scope cannot adopt the new sender. Errors
return the same pending owner; close also cancels prospective owners. Strong resource metadata
is retained with the actual new context, and last owners drain outside original writers. Ten
regressions (7App+3Sync) are authored UNRUN; no native/SDK/root-kind2/global heap acceptance follows.


## Closed V2 genesis DATA seed (5 November; authored, UNRUN)

The actual sealed bootstrap opener retains its verified exact public genesis and whole source
identity. A separate `prepare_v2_genesis_seed` scans the complete closed S0 before its real paid
SDK load, requires epoch0/one founder and retains routing/file key/rendezvous/tenure/policy/scope
metadata. It creates no legacy synchronizer or runnable Server. Checked warm pairing moves the
original transport/clock Arcs, same RNG and actual Fresh lifetime only for the exact source and
original scope identity; cold runtime inputs create no Fresh. Final node assembly is field moves.
The node is DATA/resource ownership, not Current or publication. Root's actual SourceSaved,
pin/head/row/mount and original negative checks, all non-SDK lifetime fees, governor/live SDK
operations and native integration remain separate. All13 regressions are authored UNRUN;
compilation, tests and builds remain paused. [Boundary and invoice](communication-recovery/CHAT-V2-GENESIS-DATA-SEED.md).


## V2 seed exact-source DATA comparison (additional2 tests, UNRUN)

`UnboundV2GenesisSeed::check_opened_source_data(&OpenedBootstrapSourceData)` returns only
negative unit/error consistency for the full SourceId/context and exact retained public
representatives/image/frontier. It performs no encoding/allocation/SDK/pool/callback/mutation
and grants no SourceSaved, liveness, resource payment or Current authority. The actual paid
App reader and original Root/admission validation remain separate. Two focused regressions
are authored UNRUN; compilation/tests/builds remain paused.

## Original V2 genesis seed resource loan (5 November; authored, UNRUN)

`OriginalV2GenesisSeedObservation` is a private-constructor weak process identity. Its
`require_same_seed_data` compares the actual seed object, not source/CID labels, and returns
only negative consistency. It retains no SDK/source/resource/sender and cannot issue Current.
`UnboundV2GenesisNode::borrow_genesis_seed_data` exposes the same immutable closed seed after
owning pairing, with no SDK getter, run method, mutable access or extraction.

App's Store-private `GenesisSourceDataRef` loans that actual seed together with its SAME private
original read/provider/metadata resource bundle. Both SDK-seed and read identities are checked;
private constructors alone build the view. Actual retained seed access/validation uses it now.
The later owning Node/runtime consumer must loan both owners and repeat full Current/source/
writer/task proofs after pairing callbacks. Neither the loan nor graph payment supplies those
permissions. One new Sync identity regression plus one App cross-resource regression are UNRUN;
App runtime/Current/governor/native integration and compiled verification remain unfinished.
## Selected governing-history proof DATA (12 November; Core focused checks passed)

`V2GeneralPrefixVerifier` now maintains a private bounded selected-history
commitment. Candidates precompute node/frontier outputs; actual HOST selection
moves them and returns whole retired owners for outside-writer disposal. Public
tip/append/node getters are DATA, not selector/storage/Current capabilities.
`observe_proven_archived_header` verifies untrusted cold parent/child/path DATA
against that private tip, checks every signature representation, and retains
both valid siblings before a negative fork fence. It never issues positive
authority or reconstructs an opaque hot parent. `StaleTip` grants no retry IO.
See [the exact contract](communication-recovery/CHAT-V2-SELECTED-HISTORY-PROOFS.md).
Root durable record/node coupling, cold replay, historical custody and
contradiction restoration remain unimplemented prerequisites for eviction.

## Native V2 invite preparation (15 November)

`NativeTextMemberJob::prepare_invite_intent(token,lifetime,negative)` retains
the unsigned original on the SAME warm NativeRequired Host, using the original
transport reservation, existing member verifier and actual Current4 proof.
Its `(preimage hash, expiry)` return is DATA, not an invite or Saved receipt.
Sync's separate `JoinInvite` key tail requires Root covering/current admission
and is not called by this production preparation. The actual journal and
publication remain unfinished. [Contract](communication-recovery/CHAT-V2-INVITE-ISSUER.md).

The subsequent native save path also supports a founder restored at a covered
Add or Remove. The restored path uses the actual original Source and MLS
key, the original policy and TCP reservation, and the same selected-Head
journal. It returns the same covered packet on a cold retry. A fresh Join
still needs a cold Add writer. [Current contract](communication-recovery/CHAT-V2-INVITE-ISSUER.md).

## Native Chat V2 call transport

Connected request kind 37 reserves a separate slot on a native mesh for
ephemeral call control. A request carries its one-byte kind and at most
48 KiB of payload. The reply is bounded to 48 KiB. Call senders must use
`NativeCallExchange`. This typed exchange cannot dial. Each mesh permits four
outgoing exchanges, at most one per connected peer. Its lease covers sibling connections to the same
authenticated peer and expires when the last connection closes. Generic
mesh requests do not enforce these outbound guarantees. Inbound call requests have a separate
budget of four per mesh and eight per process. A dropped waiter does not
make the underlying work disappear.

The transport carries opaque bytes. It cannot establish room membership,
consent, freshness or media readiness. Founder and joined desktop receivers
attach alongside Discovery. They discard requests without a local attempt
on the same live row. Call messages stay out of chat and workspace replay.

The following constraints apply to each exchange.

- **Per-stream negotiation.** Native meshes offer `/catcoms/rr/1/calls/1`
  first and `/catcoms/rr/1` second. Both carry ordinary request frames.
  General meshes offer only the latter. Fallback may cost a negotiation
  round trip on older peers. The codec refuses kind 37 before writing even
  the length on fallback, since older versions could park an unknown frame
  indefinitely. The receiver checks after reading the length and kind,
  before allocating the payload. The service reports a refused write as
  `NoResponse`, which also covers other failures. Never retry via legacy
  signalling or infer call readiness from a successful negotiation.
- **Bounded concurrency.** The incoming queue has four places. Queued and
  lower-owned requests share a per-peer limit of one per mesh. A cancelled
  outbound exchange also retains its permit until the lower layer retires it.
  These limits apply to the authenticated transport peer across connections.
  They give no priority to members. Four stalled peers can still exhaust a
  mesh. Callers must handle refusal and avoid serial waits across peers.
- **Rate limits.** Each mesh admits at most eight incoming call requests per
  peer per fixed one-second window starting on first admission. The 64-entry
  table refuses new peers while full, retains live windows over reconnects
  and resets on mesh replacement. Adjacent windows can allow a double burst.

## Native Chat V2 two-person voice

Both users open the same mode (Voice or Video) in the same channel, select the other device
and start a call. There is one attempt per desktop. An unsolicited request
cannot start an attempt, ring a device or open a microphone. Signalling uses
[the connected call transport](#native-chat-v2-call-transport) with a signed
Discovery holder on the original authenticated connection. An unavailable
route can recover as Discovery runs. There is no call-specific dial,
forwarding, legacy fallback or offline delivery.

### Desktop command

The main window invokes `native_voice_call` with exactly these JSON fields.

| Field | Value |
| --- | --- |
| `server` | Nonzero local numeric server ID |
| `expectedContext` | Original row context, 32 bytes |
| `channel` | Canonical decimal string for the installed u128 channel |
| `peer`, `admission` | Full remote device ID and selected admission, 32 bytes each |
| `attempt` | Fresh nonzero 16-byte renderer correlation ID |
| `action` | `start`, `poll`, `offer`, `answer` or `end` |
| `video` | Omit for voice. Send `true` on every video action including End. |
| `sdp` | Required only for `offer` and `answer`, UTF-8 up to 8192 bytes for voice or 16384 for video |

Byte fields use lowercase hex. Repeat the entire key for each command.
`end` can cancel a pending start and returns phase `ended`. Retry
`Voice busy.` with the same operation while the local attempt is fresh.
A successful reply has a `phase`. While `waiting`, poll again. At `offer`,
create and submit the local offer. At `answer`, apply the supplied `sdp`
and submit the answer. At `accept`, apply the supplied answer once.
`active` means the answering side has submitted its description. Media
readiness requires separate checks in the renderer.

### Direct exchange

Before opening an incoming voice request, capture its cancellation
authority. Combine that waiter with the grant for local processing only.
Opening the request and sending the reply require the separate delivery
scope, because accepting a reply consumes its waiter before the write.
Retain the original row, grant and attempt through that write.

The lower device ID polls and offers. The higher ID replies and answers.
Each packet begins with ASCII `MV2A` for voice or `MV2V` for video.
A mode mismatch cannot complete the handshake. There is no upgrade or
downgrade during a call. Next come version byte 1, profile and selected
tip, epoch (u64), channel (u128), then both device/admission pairs in
ascending device order. IDs are 32 bytes and integers are big-endian.
Next come a one-byte sender role (1 for lower, 0 for higher), a fresh
32-byte native attempt nonce, the 32-byte echo of the other nonce, the
request sequence (u64), a one-byte description receipt flag and optional
SDP. The first request has a zero echo and no SDP. Each reply echoes
the request sequence. The sender repeats its one immutable description
until the other side acknowledges receipt. ICE candidates travel in the
gathered description. There is no trickle, renegotiation or ICE restart.
The browser requires one send/receive audio section and, for video only,
one following send/receive video section bundled with the audio. The
answer must preserve both media IDs. Each description needs 1–32 host
candidates. Each address must be canonical private IPv4 (RFC 1918,
excluding a final octet of 255), canonical lowercase unique-local IPv6
or a UUID-based `.local` mDNS name. The browser rejects the whole local
or remote description if any candidate falls outside that profile.

The native attempt requires UI activity within 15 seconds and allows
120 seconds for initial peer contact. After contact, the offerer can wait
up to 30 seconds between replies before receiving the first answer, while
it has no microphone or remote playback. Otherwise both sides require
peer contact within 15 seconds. The renderer independently limits setup to 90 seconds
and WebRTC negotiation to 30 seconds. Local End closes media immediately.
The other desktop learns of loss through connection failure or expiry.

### Three-device calls

For exactly three devices, add `otherPeer` and `otherAdmission` to every
`native_voice_call` command. Both are full 32-byte IDs in lowercase hex.
Each local participant uses one attempt ID and sends commands for each of
the two remote devices, swapping the peer and other fields on the second
leg. Both starts refer to the same slot. Ending either leg retires both.
The two remote device IDs and admissions must be distinct, selected in
the same roster as the caller and unchanged throughout negotiation.

Each of the three direct connections carries its own bilateral packets.
Prefix each with ASCII `MV2G`, version 1, the third device ID and admission,
its 32-byte attempt nonce (zero until known) and a byte indicating whether
both direct observations match both received third-device reports. Each
device uses one new native nonce for the group. Reports cannot replace the
direct exchange with that participant. Release descriptions to the renderer
only after both peers also confirm the same set. The pair and group formats
are disjoint. No forwarding, switching participants or fallback to a pair.

The browser uses one shared capture, two independent WebRTC connections,
one mute and one camera control. The session reports connected only after
both local connections succeed. Each participant must be able to reach
both others. This is a fixed three-way mesh without a conferencing server.

### Joining a Chat V2 voice room

Use `native_voice_call` with action `room` to join and poll, or `leave`
to exit. Supply server, expectedContext, channel and a fresh local attempt
token. Include video=true only for camera consent. No peer is selected.
The room reply carries phase=room, full and members (peer, admission,
nonce and video). Alone or awaiting agreement, members is empty. Each
change replaces the entire media attempt. Supply the enrollment token
as `room` alongside a distinct attempt on all child call commands.

On an existing authenticated member connection, MV2R version 1 carries
the selected profile, tip, big-endian epoch and channel, sender and
recipient device/admission pairs, sender video byte, 32-byte enrollment
nonce and fresh 32-byte challenge. The reply echoes that request and adds
the responder nonce, a byte (audio 0, video 1, full 2) and the BLAKE3
digest over MV2R/view/1 followed by the sorted device, admission, nonce
and video byte for each participant. Room media prefixes each inner
bilateral frame with MV2C version 1 and this 32-byte digest. The MV2G
envelope still surrounds each three-person leg. Direct mode is unchanged.

After independent challenges establish the room, an authenticated, fresh
exchange of media control with the matching view and nonce echo can renew
that peer's presence. An unconfirmed hello cannot renew it. Loss of agreement
revokes the current attempt through transport admission. Even if the same
participants agree again, they must negotiate fresh media.
