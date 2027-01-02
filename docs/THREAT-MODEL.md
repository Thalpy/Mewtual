# Threat model; client integrity & enforcement boundaries

## Server profile presentation

An active member may choose a duplicate name, image, or bio. The signed record binds
the governance profile, group, admission, revision and presentation. Peers compare
the complete author key with the current admission before storing or relaying it.
Chat labels require the signed message’s admission and signer. Names and styling
grant no permissions. The receiver checks raster dimensions and caps compressed media
before display. Up to 64 current admissions have replaceable slots, each
with two encrypted banks. A relay may withhold an update. Peers converge once a
holder of the newer record can reach them. Removing a member stops future
distribution through the app and cannot retract media already seen or copied.
Recovery after a failed profile index flush is scoped to the mounted row and
keeps at most one revision digest and sequence per current admission. It needs a
fresh authenticated replay of the exact still-selected record and uses that
receive's publication guards. Pending invalidations live in memory for the
mounted row's synchronization worker, including subscription renewal.

## Automatic V2 route discovery

The native row derives a dedicated LAN AEAD key from the selected MLS metadata
exporter, group, profile, governing head and epoch. A one-member group cannot
enable this protocol. Network input cannot select the row or transfer a route
between groups. The receiving client verifies the current admission's signed
contact card and the proposed Noise key. LAN response packets also prove
possession of that Noise key on fresh challenges at the observed on-link UDP
source. Only the TCP port in the signed contact is eligible on this path.

A recovered member can lack the historical founder transport pin. Its workspace
can accept the genesis holder on a live connection after verifying the holder's
signed contact, the current genesis admission and the original profile and
creation. This provisional grant lives in a separate slot, confers no archive,
copy, or governing authority, and expires on disconnect, membership change,
or installation of a historical pin. A conflicting known pin rejects the proof.

Public introductions accept a single direct numeric public TCP socket.
A currently authorized introducer checks the subject's signed public offer
against the IP observed on their own authenticated stream. The recipient relies
on that introducer's observation. Colluding admitted peers can nominate a
third-party public socket within the shared dial budget. No history, file or
workspace grant follows from a route. Normal bilateral Discovery must succeed
on the resulting authenticated connection.

Each sender consents to recent referrals for three minutes and reconnects by
previously connected members for up to one day. An endpoint only enters the
bounded vault-encrypted restart cache after an exact outbound Noise connection
and current-group authorization. Locking the row, changing membership or
passing the signed expiry retires its authority. Private, loopback and
relay addresses cannot enter that cache. These mechanisms do not create a
publicly reachable endpoint through a restrictive NAT.

The local founder can explicitly name a relay during creation. The dialer
matches that exact name, family, TCP port and peer ID before querying the
configured resolver with an absolute name. Each resolved socket must pass
the public-address filter. A DNS answer can redirect a connection attempt
to another public host. Noise must still authenticate the configured peer.
The resolver can observe the hostname, and the destination can observe the
connection attempt. Join, learned contacts and referrals cannot supply new
names to this dialer. Resolver cleanup is outside the key-task drain guarantee.

Network changes and verified Discovery can bring forward a saved-route
check. Each loop coalesces notifications behind a three-second floor after
its initial pass. Dial and consent checks remain in force. Gossip loss hints
reorder checks for independently eligible history peers and can add a bounded
look at their newest entries. Their publisher is a gossip signing key, which
anyone able to publish on the topic can invent. Filling the hint queues with
such keys cannot hide a member's loss. It brings the ordinary sweeps of current
contacts forward, and a sweep that is already running looks at the newest posts
too, at most once every 30 seconds. A stalled
dependency can occupy one exchange and two queued paid originals per joined
receiver. Overflow can delay display until an authorized holder is reachable.
At the received archive limit, unconfirmed changes can still prevent
projection. The capacity notice reports a checked snapshot and cannot
guarantee timely detection of every failed append.

## Joined chat publication and source retirement

An admitted joined device can hold one paid outbound chat publication per
original source. Reserving it requires a live local preparation and a real
outbox item. The frame charge precedes sealing. The transport keeps the
charge, physical source custody and publication reservation while it owns
the operation. A stalled send leaves two local preparation slots available.
Closing the source atomically prevents new reservations. The source can
finish retiring only when both local preparations and the publication drain.

An archive inventory is only an offer of action IDs. To credit a silent holder,
the sender must open an exact response bound to the holder's original live grant
and connection. It compares the original signed bytes, including the signature,
to the digest of the selected local revision. The admission counted is the
authenticated holder's. The evidence means the holder could return that revision
at that time. The sender's current row actively tracks at most 64 revisions
and 64 holders per revision. Its separate FIFO keeps up to 256 inactive
holder observations in memory. Reuse requires the same channel, Create,
revision and digest of the signed bytes. These observations carry no
live grant and expire with the row. An author-copy request deliberately reveals the queried
ActionId to that connected current peer even if it missed the message. It
carries neither the original signature nor its digest. Both endpoints verify
the exact Discovery grant, channel, live admission and original connection.
Before disk access the provider charges a separate per-grant and process budget.
Missing and foreign records yield the same empty encrypted answer. A positive
response also requires a valid current signing delegation for the requester's
admission and the exact revision. The grant confers no inventory or forwarding
rights and never opens review-only history.

## Interrupted Chat V2 creation

Startup reports an interrupted creation only after the vault secret authenticates
the selected index. The index must hold exactly one Pending native founder row,
with no joined pins and no declared review storage. The row's network file must be
absent, or an exact prefix or the whole of the authenticated frame. Any other bytes
keep the ordinary refusal. The message confirms the secret to someone who already
entered it. It grants no authority to finish, abandon or replace the row.

An index rolled back to Pending before review storage was declared is not detected
and can show the same message. After review storage is declared, that rollback keeps
the ordinary refusal. Any later recovery action must repeat the whole proof while it
holds the exclusive vault session, and must not rely on this message.

## Workspace document and Studio boundaries

A Flipnote pixel reply requires a current peer grant, the playable selected frame
in an open document and an encrypted publication receipt for that exact reference.
A local edit reserves its receipt slot after validating the actual PIX. That
pending record carries the digest of the full local operation and cannot serve
pixels. A successful signed commit promotes it. Following interruption, a
request can finish promotion only with the original admission's matching local
intent and the identical signed operation in the current open document. Receiving the complete,
verified pixels from a peer can also earn it. A private upload and a remote
declaration with the same CID cannot create this receipt. Graph mutations revoke
prepared replies and the original peer grant fences egress. The recipient checks
the live selection, the 64 KiB limit, exact length, hash, format and 192 by 144
dimensions before storing the bytes. Content and receipts share one bounded
physical inventory. A crash between their writes leaves the frame eligible for retry.


An encrypted workspace frame can select four original document types. The
receiver checks the live V2 epoch, inner and outer type and ID, author signature,
signed group and profile origin, and bounded Automerge change before
choosing the current admission's journal. The workspace subscription has its
own resources on the existing mesh connection. Admitting a member makes the
founder's shared workspace revisions available to that member. Chat history
continues to follow its separate membership and history rules.

A calendar creation binds its full device, admission, group, profile, token and
normalized event fields. A member removal names exact creation hashes. Receivers
reconstruct the signed operation and check each observed creator and admission
before applying it. Missing creations can arrive on a later journal pass.
Independent creations with a reused token can coexist, and a removal only
covers the versions its author observed. A founder may certify an accepted
operation for later historical replay.

An ordinary member's file ADD or Wiki body save requires the current MLS signing key
and its exact Admission. Ordinary publishers need a signed Discovery grant on the physical
connection. The receiver reconstructs the restricted change before inserting it. The
founder's signed receipt can subsequently prove historical authorship after a departure.
For reviewed Wiki changes the founder signs the observation time, bound to the exact
original. An editor-supplied timestamp cannot start or shorten that review interval.

Studio borrows the selected member's original MLS device for a typed P1 operation.
The encrypted physical Studio store derives its keys from the authenticated parent
vault. It verifies the child identity, the member map and the native directory
identities. One account-wide inventory covers all original epoch families and
retired admissions. Creative media names and encryption keys are scoped to the
full admission. The account-wide limit includes unpublished media, with one
additional fixed crash-recovery staging slot. Reading a known content ID requires
the matching admission. A frame edit needs verified 192 by 144 PIX bytes. Signed
references and durable media are independent operations. The storage worker checks
membership again before publishing results to the window.

V2 file uploads and exports use the selected device and group file key. Decryption
checks each original reference and the full plaintext CID before external publication.
A member list, a signed listing and a local message submission each prove different
facts. File availability and compact message status indicators report only their
respective evidence.

A source accepts connected file reads only on the original live Discovery grant.
Every window binds the group and governing scope, both parties, manifest version,
chunk CID, index and offset. The reply key also binds the request. A physical read
pins the original vault and blob owner. Replacing the index, losing the selected
membership, or disconnecting invalidates its publication authority. One cached chunk
can serve successive windows for 30 seconds of inactivity and at most two minutes
total. The source admits at most 16 sealed pages per second per grant and 64 per
process. Rejected per-grant requests consume no aggregate egress allowance.

Automatic member removal recovery uses the current founder's exclusive
runtime loan to check the saved writer and its original admission before
continuing that same writer. A roster entry alone cannot authorize a fresh
removal through this recovery operation. Session and row retirement still
invalidate the native command. A settled or missing writer refuses.

The native Text V2 timeline can request a received post's signer, presentation
timestamp and reply reference alongside its text. The bridge releases these
fields inside the same publication guard as a visible live or archived body.
The timestamp sorts the display only. Reply, edit, review and membership
authority still come from the selected native context and revision.

Default native Text V2 startup can finish a local departure when an
authenticated claim binds both catalog frames and the original paid
registry. It selects the closure only for the matching original founder
or first joined row. It retains the exact encrypted predecessor and
archive. Ambiguous files are preserved and startup refuses. A local
departure supplies no governing membership evidence, transport authority,
or authorization to read the retained history. The App prepares one claim
for a supported original live row and consumes that preparation into
an admitted job under the original UI and row fence. The job commits
only after the original source drains. Each IPC observer uses one of four
slots, including when it shares an existing Leave. Lock retires the original
observers and independently waits for the admitted job to finish. A failed
storage cut requires cold reconciliation.

The explicit App archive opener authenticates the vault password, the
selected terminal catalog and the original paid registry. A founder
history page also requires the retained founder genesis and the exact
selected archive. A former joined member cannot request these pages.
The opener reads only an already selected terminal catalog and leaves
incomplete claims and archive WALs untouched. A page loses authority if
its original mount or the caller's observation is retired. Audit reads
give the viewer no membership, publication or network authority.

A cold native founder can prepare an ordinary save at epoch zero only
through the original sealed bootstrap graph, exact promoted genesis files,
the live founder Admission, and the native MemberAction key cut for this
row. Startup also proves the Add journal is empty before selecting
epoch zero. The blocking save rechecks the held files and Add fence under
its existing native commit custody before starting its outbox write.
A refusal leaves the same presealed request available for retry. Cold
first-invite issuance and first-Add execution have separate authorization
and persistence gates.

The opt-in RangesV2 removed-review provider narrows its selected archive by
the requested old Admission only after proving the original live founder,
the exact selected Remove/epoch, channel and original authenticated connection.
Its paid strict snapshot checks the secondary locator against the canonical
selected original, then rechecks the frozen delegation and actual signed
Create. It never reads ID10 held data or ID12 receipts as ordinary history.
The continuation can reveal the requested Admission's scanned volume,
including filtered non-Create rows, but does not enumerate unrelated authors.
Missing/damaged selected range files refuse rather than imply absence. This
optional path cannot disable independent ordinary canonical reads or relay.
Each sweep retains only two paid exact offers; older/foreign tokens refuse
before a new locator scan. Any selected-read revision change can invalidate
it, so progress under sustained archive writes is not guaranteed. This
provider remains disabled by default.

An explicit RangesV2 startup profile supports the ordinary review
receiver for a freshly registered first admission. Before covering the
declaration it checks the original native row, pin, Pending and Welcome,
and the authenticated empty indexed Head and companion marker. The
covered claim binds their authenticated contents and the two catalog
frames. Once cold recovery observes the files, it keeps those physical
identities through selection and retirement. It refuses a scratch that
appears after preflight or a Stage replaced after observation. The native
shipping profile remains unchanged. Installed A2 and populated archive
migration remain outside this profile.

The native Chat V2 founder can inspect the locally selected received
archive, including the exact original bodies of messages that were edited
or deleted. Native checks the original founder row, channel, authentication
and current membership before reading, then rechecks the source and UI
generation before releasing any data to the main renderer. Each audited
record is checked against its selected manifest and signed bytes. A pending
archive write or corrupt selected record refuses the page without settling
the write. This interface provides local signature and storage evidence.
It neither establishes group-wide delivery nor grants a new membership or
moderation permission. Members holding old ciphertext and keys may have
the same historical plaintext independently of this native UI restriction.

The removed-post hold proof verifies historical delegation against the
actual selected Remove before returning an exact signed envelope binding.
Automatic review polling uses the joined prefix's complete retained
removal history to decide when a remote query can advance. The periodic
local freeze check and the original verification of each review record
still apply.
It cannot import, serve or release a post. Waiting for a valid reply
parent changes no stored identity. A plaintext record's matching digest
and real signature do not authenticate its claimed removal or store
scope. A future host must obtain those from its own selected prefix and
encrypted case selection, then enforce current authorization for access.

The public review header authenticates the choice, a stable case ID and
commitment, and the exact case predecessor under the original founder
pin. This exposes decision choice, order and case correlation when served.
Private Reject and Reopen bodies are never valid approval records. The
recipient still has to prove the membership anchor, selected case and
original Remove before selecting an effect. Version 1 private headers
provide no public case transition evidence.

A portable announcement binds the founder's unique open-policy write, the current member's signing identity and admission, and the request token. Edit and delete additionally bind the original post object and its creating admission. Each receiver checks the exact signed change against its shared causal parents. At the first closure, the feed retains the creations that the founder had observed. Reopening the feed or witnessing a late creation cannot retroactively admit that post. Its original signed bytes can remain with peers and in historical catch-up. Only the creating admission sees it marked withdrawn. Subsequent local draft text stays in the origin vault. The journal reserves storage for member deletion, its future certificate and founder moderation.

A portable V2 announcement reaction authenticates the original member's admission
and restricts a change to that device's emoji on the exact post object it observed.
The receiving member reconstructs the expected change on authenticated, shareable
parents and compares its bytes with the signed original. Old private edits cannot
be used as dependencies. Concurrent deletion or replacement keeps the reaction
attached to its original object. A portable desired state takes precedence over an older
private reaction from that same signer on that object and emoji. Concurrent signed intents
from one equivocating device can change its own reaction. A retry token does not prove
that device issued only one intent. A founder may sign a historical witness for this
one accepted change. The vault reserves space for outstanding witnesses and feed
moderation before committing another edit.

Chat V2 history discovery can reveal IDs and the scanned ordinal range of a
current member's outbox to an authorized current peer with the channel
exporter. Authorization can come from an explicitly approved contact or a
temporary passive proof on the original attached native actor. The native
Source binds the contact Admission and original authenticated peer lifetime
into admission and revocation. The service reads one
paid window and excludes other channels, Admissions and Held originals.
The desktop's latest own-history request derives its end inside the original
authenticated outbox and uses the same eight-entry and response-byte bounds.
Received archive results pass their existing per-body publication checks before
display. A matching invalidation retires an already displayed body and prevents
an in-flight page from restoring it. A queued Create reuses its continuity
seal only on first dispatch in the same mounted UI session.

A Chat V2 message carries the time that its author signed. The signature proves
who wrote that time, and nothing checks that the time is true. A member with a
wrong or dishonest clock can:

- place a message anywhere among the older ones, or up to five minutes ahead;
- have messages dated further ahead alternate with the newest messages of
  others when a conversation is opened, one above each;
- sort its own replies and mentions first in the reader's Inbox, which goes by
  signed time.

Such a member cannot keep a message at the end of an open conversation: a row
dated more than five minutes ahead keeps a fixed place, and newer messages go
below it. Visits to the Inbox, files or wiki do not change that place. Choosing
a group in the server list and a lock do forget it. Nor can such a member take
the share of the 64 row window that is kept for the other authors, or change
what is verified, delivered or allowed. In a chat with more authors than places
in the shared half, not every author has a share. The reader sees
the signed time of day, the signed date when a calendar can show it, and a mark
that the sender's clock looks wrong. The mark compares that time with the
reader's own clock, so a reader whose clock is slow can see it on honest
messages. It is no evidence of bad intent. For a reader whose clock is fast, the
fixed place is ahead of the true time, so such a row can stay below newer
messages until the real time reaches it.

Staging a paid own-outbox reply can also read one bounded slice of the
selected local ancestry. The first-admission path holds and rechecks its
original registry files before releasing the private result. Rejoined rows
revalidate their full registration around the read. An archive miss leaves
the original ancestor pending. Any outbox
lookup that can settle an earlier WAL runs on the normal checked continuation.
Selection still requires fresh native admission and a full durable proof.
The native ancestry walk can retain one suspended staged original. A
replacement must belong to the same paid inventory page and offered entry.
Resumption still verifies the exact signed child and its original scope
and deadline.
The separate outbound governing slot leaves incoming per-peer and process
limits shared with ordinary requests. The responder still checks the
original request, governing proof and selected parent.

Once the governing worker owns its original row turn, it can share one
checked proof among up to four byte-identical requests. The founder can
scan up to eight original pending positions. A live different request keeps
its permit and stays ahead of later arrivals. Each peer may hold one live
governing credit, and every responder still has its own authenticated
scope, deadlines and lower credit. While the row is still queued, only
the first live queued request can keep a retired responder's turn.
After taking the row turn, a checked capture can omit the reply when
its idle original warm runtime has no installed governing Head. This
observation grants no key, response, or storage authority. The ordinary
verification still runs when the observation is unavailable.

The mounted native creation lookup decodes only its paid original
marker, index and catalog bytes. It keeps the original registry cell
and rechecks the named files and mount under the idle catalog guard
before returning the selected status or absence. Key preparation
then checks the exact current runtime, command and issuer as usual.

After a warm Join's lower responder retires, the founder can give one
already paid retry the same local row turn if the original host retained
the exact paid request after checking the signed invite and KeyPackage.
This preparation may still be in memory before the first reservation
write. Queue matching binds the
new responder to the same authenticated peer and uninterrupted transport
lease, protocol and complete request bytes. This is local scheduling
only. The new responder's own lease, deadline, native row, session keys
and App checks still gate every effect. No additional capacity is
reserved and a different queued request retains its original position.

A current Discovery or history inventory request on the original founder
can yield its row turn once before capture when an admitted Join is
waiting on that same source. It keeps the original lower responder,
deadline and payment when it rejoins the FIFO. The inventory tag is
only a scheduling hint. Each class independently keeps its ordinary
place until a live request of that class succeeds. Probe expiry and
provider reattachment keep that obligation. A background publication
retry can also rejoin the FIFO once before capture, without losing debt.
The Join still needs the full invite, key and request checks at entry.

The founder's responder keeps a separate bounded proof for each enrolled
requester. A signed Discovery card proves its current Admission and exact
connected Noise identity against the founder's selected verifier. The
grant lasts only for the original provider, verified governing selection,
and continuous authenticated peer lifetime. Concurrent sockets to the same
peer share that lifetime. Transport loss or a new UI or governing session
retires it. A cursor carries no authorization. The joined requester
retains its original grant and peer lifetime through paging and exact
reads. A cold joined row without its original saved founder hint will
still recover history from other verified members. A remote inventory
cannot initialize or settle an outbox. Local publication or authoring
must open the selected outbox first.

A warm founder answers signed Discovery after its governing Head installs,
including before it sends chat or creates any workspace documents. A fresh
outbox stays idle until authoring or publication binds the member lane.
The founder's own-outbox inventory still requires its original stored data.
Cold recovery and publication checkpoints retain their full storage checks.

Warm and reopened founders automatically look for eligible archive holders.
An empty group makes no archive request. A holder's denial or repeated quiet
sweeps back off to one minute. A fresh grant starts immediately and a live loss
can bring that publisher's next attempt forward. The holder independently
authorizes access to archived conversations.
The original session, exact Noise connection and current governing
membership fence each page, original and dependency. Optional archive
requests alternate on the existing inventory slot. Live ancestry keeps
its own slot. A checked reply's local window starts at wire receipt.
The founder rechecks the live author Admission and original
signature and selects durable ancestry before committing the original.

Once a holder has served an archive page, the founder also requests that
holder's own outbox. The holder applies the same contact approval to both lists,
so a holder that refuses its archive gets no own-outbox request. This list shows
the holder's total outbox length across channels and can include posts it has not
sent yet. Approved joined members can already see this. Every current member can
derive the reply key, so the founder accepts an own original only with the
holder's own Admission, besides the author signature, open Admission and ancestry
checks. An own-outbox page earns no copy receipt. A member that never approved the
founder's contact, including one that only joined by invite, still refuses both
lists, so its missed posts are not recovered this way.

The approval covers the lists, not the exact request for one of the holder's own
originals. For that request the holder checks that it opens with a key that only
current members of the group and channel can derive, that it names the two peers
of the live connection it arrived on, and that the ID is in the holder's own
outbox for that channel under its current Admission. A current member that knows
an ID, for example from a page served before the approval was withdrawn, can
therefore still fetch that post. Posts that the holder signed under another
Admission, and records in its archive, are not served this way.

The holder chooses the claimed end of its outbox. An own-outbox slice therefore
ends after a fixed small number of pages on both the founder and a joined member.
The sweep gives its place to other holders, keeps its position and continues after
a short rest, so a long outbox or an invented end cannot keep a place. On a joined
member, long archive lists can hold at most six of the eight page places, so they
cannot keep own-outbox sweeps waiting until they end. A position kept after a page
expires only orders requests. The next page repeats the route, approval and proof
checks. The founder
also gives that holder's archive its next turn after 256 own-outbox pages.

Native member gossip keeps up to eight frames in its original inbox.
Each frame pays for its retained bytes and a record through the shared
driver and process delivery budgets. A full inbox or budget still leaves
recovery work for the original receiver.
A native mesh refuses a request kind without its own lane before it takes a
request slot, record or byte. Nothing on a native row reads such requests, so
queuing them would hold the budget that Join, dependency and governing
requests need until the mesh was rebuilt. The refusal depends only on the
kind and on the mesh being native, which a peer can already tell. It reveals
no membership, lane or load. The transport still reads the bounded frame
before refusing it, and strangers can still compete for the lanes themselves.
On a native gossip drop the original joined worker retains bounded
scheduling hints for distinct authenticated transport publishers.
The publisher may differ from the signed message author. Repeated hints
keep the first arrival time. At capacity the queue preserves pending
hints, and an unapproved publisher can never take a turn.
The hint can reorder an already due own-outbox request to a currently
approved contact and leaves an ordinary discovery turn owed afterward.
Between ascending pages it can also add one refresh and up to three requests
for the newest windows, to the same contact and under the same route, proof,
payment and approval checks. A full ascending slice, or the end of the walk,
must run before another such detour, so repeated hints cannot stop the full
walk. A window's position comes only from a verified page and never passes the
end that page proved.
A contact can fill the received archive with valid signed messages. Nothing is
evicted and no limit is raised. The row reports the full archive and stops
fetching originals for five minutes at a time, so a full archive does not cause
continuous fetches. Only a save that wrote a new record ends this pause early or
clears the notice. An open chat shows that with its next archive read. Sending an
already saved message again does neither, because that save succeeds without needing
any space. The refusal is remembered only while
the row stays mounted. After a restart the notice returns with the next refused
save, or at once if the archive is at a limit.
The same original route, proof, payment and retry bounds still apply.
A timed-out nominated request leaves at most one temporary ordering
opportunity for the same own outbox, after an ordinary discovery turn
and the existing backoff. Omission from the current candidate snapshot
discards it, and fresh preparation checks live approval and the
original row before sending. Any selected turn for that outbox spends
an unexpired opportunity, and that attempt cannot renew it. The
worker retains no reply or route authority for the retry.
Replies authenticate only that request and offer no proof of global absence,
authorization to write, or remote custody. The receiver verifies signed
originals and dependencies before selecting an archive write. Archive relay
also requires an approved holder and the original author's still-open
Admission matching the original signature and delegation. Share retries
only pre-sign contention within the already admitted UI invocation. It
releases its row and checked capture before waiting for another turn.
The final signing and reply require the original live selection. Exact relay
requests read selected records without settling a pending archive write.
Exact own-outbox and archive responses from A1 retain the paid checked
registry inventory through preparation and recheck its original files
before consuming the responder. An exact own-outbox lookup may recover
its previously declared outbox WAL inside that outbox. It cannot
change the registry inventory or authorize a reply from A2. An installed
rejoin uses its full original registration checks.
The opt-in indexed relay draft keeps at most two paid offers per approved
peer and scans eight raw rows per turn. Under a newer authenticated Head of
the same owner it point-checks the full original cutoff and last raw locator
before scanning. An already issued continuation also requires exact checks
of its offered rows and current author delegation. The original and current
contact approvals and physical mount must still authorize the reply.
Legacy inventory replies also retain both grants through transport. On
the requesting side a continuation keeps its first grant independently
of the most recent call, so paging never extends an expired grant.
Tokens older than the retained windows or from a replaced connection refuse.
An approved current member can observe aggregate raw progress through empty
filtered pages; those pages expose neither filtered ActionIds nor bodies.
Records inserted behind the frontier or beyond the cutoff are visible in a
later sweep. The existing quota and disabled/default-ID8 boundary stay in place.
Relay replies and own-outbox replies use separate domains. The writer
checks each reachable ancestor against its exact selected local original and
verified Admission. This keeps a new write from relying on memory-only
proof or extending an earlier archive with a missing dependency. The walk
checks at most 63 paid originals separately. A parked page
releases its old UI invocation and full wire fee. Fresh effects recheck the
same original row and approval. One paid exact task can use up to 15
seconds for preparation, including FIFO wait and checks. Busy and
retryable failures keep that original preparation cutoff. A timely
checked request has up to ten seconds for the existing transport
exchange. A late proof cannot start a request. Each phase checks the
original page and remains subject to the active ancestry deadline.
The same live reply can then hold its local staging slot for up to 15
seconds from receipt. Capture retries do not renew either deadline. An
active ancestry walk keeps its original deadline across both phases.
Inventory work can run on its own slot.
The worker may suspend one already paid archive root while acquiring a
missing parent. The stage keeps its original approval, connection, row,
signed digest and earlier deadline. Its weak page reference cannot
revive a retired offer. A pre-write capacity refusal releases the
suspended stage and keeps any independently paid parent work. Fresh
refetch uses the original ancestry path and request limit. All resumed
writes still prove the durable ancestor closure before selection.
Retirement drops the queued observer. A started blocking cut retains the
permit and fees until it exits, and a discarded result cannot send.
Archive-first reads keep already deleted
bodies from reappearing through delayed live notices. A typed full-ledger
result allows one replacement of the transient receive cache on the same
mounted row. The worker drops the old paid ledger before admitting the
replacement, rechecks the caller and original carrier, and retries the
same input once. Replay can restore only previously selected signed local
evidence, within its existing work bounds. An older unmounted layout
cannot use this replacement path. A mounted projection uses the archive's
full selected target snapshot, opens each exact signed original, and
retains its observation until publication. Replay has a bound for the
selected archive and a separate 64-original bound for local outbox
ancestors. Each distinct original takes an allowance before retention.
A failed read cannot release partial text.
Mounted rows render only the selected archive. A notice without text marks
an affected Create dirty even when the corresponding write is uncertain.
The original row confirms exact selection or clean absence before
releasing the associated in-memory debt. An unknown write remains fenced.
A crash before an authenticated write exists still requires redelivery.
[Discovery contract](communication-recovery/CHAT-V2-ORDINARY-MEMBER-PATH.md#discovering-missed-originals-from-a-joined-member).

A current author can reference a verified and locally selected retired
original as a reply parent. Incoming current originals can use the same
locally selected evidence for older causal dependencies. Native and Core
bind that evidence to the exact signed bytes and frozen original
Admission. It grants no current author or mutation-target authority.
An unrelated complete, authenticated WAL can permit an exact local
ancestor read while peer and audit reads still refuse. An ambiguous or
same-original WAL defers the local read. Local verification cannot make
an unproven late post from a removed member eligible for delivery.

Founder review storage has its own scope-derived encryption and names.
Native startup requires the original founder source and held marker
before it accepts that selected namespace. A surviving rejoin journal
refuses this mount. A scoped directory and first covered case stay
bound to their original files on warm retry. The host holds the
ordinary archive gate during absence and selection. A corrupt or
unfinished ordinary record cannot grant that absence. None of these
storage checks issues an approval or an ordinary history effect.

The founder's checked roster can display exact retired Admission IDs,
device fingerprints and removal epochs from its original selected prefix.
These fields confer no review authority. The user selects one removal and supplies a current
signed holder contact. The backend checks the existing connection and
the holder's live Admission before a bounded review request. The contact
is not saved by this view. Counts apply to one holder's offered window.
Only the original UI session can receive the result. The hold and a
moderation decision remain separate effects.

A joined provider that has verified a removed Admission can prepare its
local review catalogue even if it has no ordinary archive peers. It
observes the removal when attaching the provider under the checked
prefix. The local worker owns the existing maintenance budget. A remote
review request only reads verified entries from a catalogue already
selected for that channel and governing Head.

Before exposing a recovered founder, startup can declare the namespace
under the existing predecessor-visible governance claim. Recovery
authenticates the exact old and new catalog and rechecks the unchanged
native files, founder source, joined pins and original history mount.
Only a recognized short private scratch can be discarded after proving
the original founder and absence of the shared claim, catalog Stage and
review outputs. The unauthenticated outer length classifies torn
scratch writes. It grants no authority to select a catalog. Complete
claims with invalid authentication are preserved.

An explicit profile can migrate a previously installed A2 to linked
recipient storage. Admission requires the exact retired A1 and active A2
graphs replayed in isolation and both selected membership transcripts.
The new claim uses an authenticated native governance envelope with a
separate kind and sealed inner payload. A prior native reader can
authenticate the envelope and refuses its unknown kind. The shared
claim and containing directory are synced before a receiver output is
created. Cold repair reproves the authenticated fixed role and
membership footprints without running the old repair paths. It checks
the actual selected file names and contents before retiring the claim.
The linked opener authenticates the one-entry insertion and old
encrypted digest and holds the predecessor through later native row
checks. This grants no fresh rejoin or TCP capability to A1. Default
startup continues to refuse the linked catalog.

A joined holder serves removed-member review only to the authenticated
transport peer from the pinned founder's original invite. It also
verifies the current Founder Admission and the exact historical
Removal in the chosen channel scope. Group exporter encryption and
a caller's metadata alone do not authorize review service. The
bounded inventory is built by local maintenance per former Admission.
The first offered IDs stay fixed for the life of the connection and
sweep. A retrieval must reprove the exact selected Create from an
unchanged offer. Remote review never performs ordinary archive recovery.

The original mounted founder accepts review replies through that same
approved connection and selected prefix. Native expiry, lock and row
replacement revoke the check and later disclosure of its result.
An offered ID is a retrieval hint. Only an exact authenticated Create
and the verified frozen Remove can supply withholding evidence. Reads
of the ordinary archive and own outbox establish local ancestry or
absence without applying unrelated pending writes. Only the
founder-only hold storage receives a new unproven original.

The founder-held audit requires a local authenticated receipt over
the exact retained ciphertext and selected ID10 marker. The writer
covers the body and its directory before making that receipt. A gap
in receipt storage leaves the exact body available for retry and
withholds it from the audit. The read keeps the original file handles
through the founder checkpoint checks, verifies their exact bytes and
names again, then releases the physical lease. Native final publication
orders the same audit revision and installed row against session lock.

A holder's archive page exposes eligible IDs to a reciprocally approved
peer on the original authenticated connection. Its continuation gives no
raw offset, author ID or unoffered ActionId. The cursor is replayable on
the same sweep to tolerate reply loss. The source rechecks the exact
selected files and the open Admission for each offered original. A fetched
original can carry references in its signed content. Those references
confer no authority on the referenced action.
The native worker can follow an exact unresolved dependency only after
verifying its child and checking the selected local stores. An original
page, approval and connection bound the request. Chains have a fixed
deadline, attempt cap and depth cap.

Authenticated cold founder startup can release a never-entered first Add
reservation. It proves the original promoted genesis and the held sealed
Fence and optional matching Request. Any SDK Entry, later record or
competing successor blocks release. It covers the Request unlink before
unlinking the Fence and syncs the selected directory before publishing
the recovered genesis row. These checks assume the original exclusive
vault and cooperative private-directory writers. Startup never reissues
an SDK operation from an ambiguous journal.

For same-device Chat V2 rejoin, the retired vault retains the exact
Attempt and Pending file handles across the exchange. It authenticates
and rechecks both files, the selected ID9 catalog, and the original A1
Remove. The A2 TCP loan binds the current UI generation, vault mount,
explicit numeric host and authenticated founder peer. The response must
verify against the original request and the Remove-to-Add prefix. The
returned delivery grants no MLS Welcome or active member authority.
The retired vault may cover the exact authenticated reply in a private
Received file. Warm retries retain its original identity and bytes.
Cold recovery checks the same selected request and delivery with a fresh
authorized UI capture. Torn records and replies missing their original
Pending pair are preserved. Neither permits generation of a new package.
The Welcome SDK requires a separate native cut and a durable
possible-entry fence bound to the held Received and Pending frames.
A verified complete Outcome recovers the closed graph. A cold
possible-entry without Outcome preserves the journal and does not
enter Welcome again. Index4 and a selected Core prefix are required
before the graph can serve an active membership. The initial prefix
record checks the exact paid, closed graph against the selected Add and
the replacement Admission. It binds the signed history to the held
Attempt, Pending, Received, SDK Attempt and Outcome. The prefix is
covered before its Core transition can finish. Its receipt is data and
cannot authorize native installation. A cold retry replays the original
inputs and refuses a torn or different prefix record. Index4 can then
cover one successor retaining the exact terminal A1 row and a distinct
A2 row. The writer binds the original Index3 frame and private prefix
within the original checked native cell. Cold recovery reconstructs
the intent only from held, authenticated Attempt and Pending files,
then rechecks the same parents and UI generation before returning.
An existing successor with a missing parent denies recovery before
any replacement prefix is written. The covered Index4 receipt grants
no live membership. Authenticated startup can use the private held
Index4 owner with its exact files, closed SDK graph and selected Core
prefix. When a replacement selector is present, or the authenticated
local journal indicates possible self-removal, startup verifies the
original removal in isolation without an A1 network listener. The
journal hint supplies no membership authority. A surviving selector
whose body is missing refuses before the old listener can start.
A2 gets its own native row, transport, source and governing context.
An older catalog with surviving rejoin records cannot issue an active
A1, idle or founder owner. This check detects partial rollback that
leaves those records. A coherent rollback of the whole vault is
outside this proof.

Before the first rejoin catalog write, the retired owner authenticates
the new invite against the sealed original donor. The old nonce, a
different anchor or policy, and an expired fresh invite refuse. The
same UI generation and invocation must separately admit the Stage
write and the rename. A warm response after a possible rename requires
an authenticated cold confirmation. It cannot publish an active row.

Recovered terminal A1 can open a native retired session after the same
vault's passphrase is verified. Its checked authorization is separate
from the ordinary UI fence. It grants no chat row, ordinary media
activation or legacy Store access. Native resume compares the exact
mounted owner and generation before replying. The same native lock
invalidates both gates, and close waits for any original retired
physical reader before dropping the vault.

The main-window rejoin command requires the exact retired authorization
and an explicitly approved numeric host. An admitted disk phase lends
the original affine vault to a blocking worker and parks its exact return
in a paid slot, including on unwind. Lock fences the generation before
it waits for older file custody. The network phase restores the Store
first and uses only the original cancellable TCP exchange. Irreversible
close also waits for that operation and its actual TCP actor. The full
network wait observes the original cancelled scope even before enqueue.
A pre-ID9 Current with later rejoin journals cannot replace their bound
catalog ciphertext. The command reports expiry only for a verified
invite without a saved request. A live row requires cold activation.

A warm retired writer can discard only its own held exact unentered
Attempt or SDK Attempt, with every subsequent role absent. It covers
the unlink on the held original parent and proves the name absent
before reuse. Cold ambiguous entry preserves the files. A successful
key operation can finish its own Pending or Outcome under its actual
retained entry permit after revocation. The old caller receives no
receipt and cannot start transport, prefix selection or publication.

Cold founder startup can complete a fully staged first Add, later Add or Remove after vault
authentication and replay under the original pin. It retains and rechecks
the new and previous named files throughout selection. After a later Add's
signed Response is covered, the same startup can reconstruct its outputs
from the eleven matched journal roles. It binds a sealed recovery copy to
the exact encrypted parent and verifies the signed Core chain and a closed
MLS snapshot before any output write. A complete conflicting copy or an
unexplained Stage is held for recovery. An admitted Remove needs either
its complete canonical outputs or its authenticated sealed output pair.

First-Add startup can reconstruct a missing Response when its original
Welcome signature and preceding journal are covered and no canonical
Stage exists. It validates the full first-Join envelope and closed MLS
state before writing. If a synced recovery copy contains the original
sealed Response, an existing partial Response must match those bytes
and keep its physical identity. The copy is synced before Response,
Stage and Archive. Resealing an absent Response uses only storage
randomness. The original signing and SDK operations are never retried
by this path.

The same completion rule applies to a later Add with the exact selected
parent. Startup verifies the whole predecessor chain and complete
governing delivery. Add and Remove retain their mutually exclusive
named journals. A missing Response beside a canonical Stage is still
held for recovery.

Warm Remove rechecks the original journal, Stage, Archive, parent and
live native authorization in the final selector callback. Replacing
its held Stage before this proof cannot select a new file even if the
replacement contains equal bytes.

Both live Remove writers cover a parent-specific sealed copy of the
Stage and Archive before writing either canonical file. Startup can
finish these exact outputs from this copy only after checking the original
Remove journal, signed governing replay and closed MLS state. A partial
canonical file keeps its identity and must match a prefix of the verified
bytes. Complete canonical files can prove themselves independently of the
copy. Cleanup of a held copy is optional after both canonical files and
their selection are durable. A damaged or substituted copy is preserved.
Both writers reserve capacity for these exact outputs before covering the
Header Attempt. Quota pressure can defer the SDK outcome before signing.

For fully staged membership, startup checks
the named parent, archive, stage and each journal record against their
authenticated bytes. It restores the closed MLS result and its matching
Core prefix before selecting the exact staged Head. Recovery draws no new
keys and issues no Welcome or live Source before durable selection. Missing,
replaced or conflicting journal files refuse staged selection and are preserved.
For the first Add the exact generation-1 Head and initial pages must
agree with the sealed promotion seed, and the final pre-rename check
requires the original unsuffixed Stage and journal files. An already
selected membership head continues to authenticate its self-contained journal
from the archive. Staged Remove also requires the original intent, SDK
entry, outcome and Header attempt, with their exact ciphertext links.
The intent must bind the removed Admission to the original Head. The
closed MLS state must agree with the signed replay. A competing Add
blocks the rename. After covering the prerequisite response or recovery
copy, the writers cover the unselected Head stage and then the exact
archive it names. Both recheck the held stage after the archive flush.
Without independently verified recovery material, startup preserves an
incomplete Stage whose archive is absent or damaged. The covering flush
adds no new source of authority.

Authenticated startup can also finish the first Add after the original
signed Welcome and its complete journal have been written. It checks
the sealed promotion, exact original genesis pages, all eleven journal
records and the closed SDK snapshot. It seals a private recovery copy
of both output frames before creating the canonical Stage or Archive.
A retry covers only the verified exact prefixes in their original
files. The Stage is directory-synced before creating the Archive. A
short scratch with no Stage can be retired only while the original
promoted Head and the complete original journal still verify. A
conflicting complete copy or output stays in place. The ordinary
staged proof remains available for an independently complete pair.
After its child or a descendant is selected, the recovery copy grants
no authority. Recovery reuses the existing MLS result, signed Header
and Welcome. Fresh randomness is limited to storage nonces.

The connected founder may use one fresh checked archive read for its
active governing request and up to three queued requests with identical
canonical bytes. Each queued responder keeps its original pending position
until the App hands off or refuses the replies. Each responder keeps its own
authenticated connection, cancellation and lower reply credit. The
founder holds its original row and runtime through the submissions and
stops proof work when no responder remains live. A bounded scan discards
retired positions and keeps the first live unequal request in its original
queue. The proof expires with the current turn and is never reused for
later requests.
The original founder row wait can keep its place if the lead retires and
another already admitted identical request is at the live queue front.
Each replacement occupies one of the same three extra positions, even if
it also retires. The source's own cancellation takes precedence. Each
survivor still needs its exact live request authority before proof and
lower transport submission.
The joined worker's pre-queue route observation holds weak references to
the original row, mount and TCP owner. It can suppress one periodic poll
only after checking the original cancellation, the absence of the founder
route and the absence of approved helpers. It cannot issue a route,
read a proof or authorize sending. Unknown or contended state goes through
the ordinary checked poll.
An authenticated cold startup may also retire an unentered Add
reservation. It verifies the original selected genesis or governing
archive, the exact parent-bound Fence and any Request, and no SDK Entry,
later stage or competing Remove. The same startup path distinguishes a
Remove Intent by its authenticated WAL version and role. The Intent must
bind the exact selected Head, archive and open nonfounder Admission.
Competing Request, Entry or later stage files prevent retirement.
Startup syncs each unlink before checking absence. The original selected
Head remains in place. A possible SDK Entry without a complete staged
child remains preserved for recovery.

After startup positively selects promoted genesis, its original native
owner can issue the first invite and handle the first Join. The original
physical Head and the unsuffixed journal are checked independently.
The owner checks both member-save lanes before covering the first Add
fence and retains the separate SDK, Header and Welcome key cuts. A
refusal before the fence was attempted can release the memory reservation
after rechecking strict genesis. Entered work stays with its exact request.
Once Head selects the first Add, other workers wait for the original
Core and MLS graph to transfer together. The last fallible source and
physical checks occur before either graph is moved. The ordinary reply
path then proves the selected archive before returning Welcome.

The reopened governed founder can start a Remove for an exact current
Admission under its original native row. It reserves the retired cut
before writing and uses separate Remove SDK and Header key cuts. The
original target remains fixed through a lost reply and a late Head
selection. An exact selected Remove can supply a retry receipt only for
the Admission in its signed body. The absence of a slot grants no
receipt. An interrupted live transaction exposes its original target to
the same authenticated founder for retry. That indication grants no key
or selector permission. Pending removal still blocks competing founder
mutations, and Source retirement drains the original close witness.
After a successful Remove, the native reply waits within the ordinary
membership confirmation budget. It rechecks the same vault, row and UI
generation with the session commit guard before publishing. Retiring
that session cancels the pending confirmation.

A saved rejoin request commits to the exact prior Remove Header, its target
Admission and the removal epoch. Its new prejoin provider contains only
the old device signer and a fresh KeyPackage. Welcome validation replays
the pinned prefix through the selected new Add and checks that the old
Remove occurs in that prefix. The same check runs before restoring a
sealed outcome. Ordinary first-pin paths refuse the new Pending format.
The retired native vault covers ID9 and reproves the original native
registry, pin, Pending, Welcome and terminal Remove before replacement
device entry. Its separate current UI generation grants one cut to reuse
the signer in a fresh provider. An authenticated attempt precedes that
cut. The covered Pending binds the exact same attempt, original removal
and private provider. Cold incomplete work remains on disk and does not
redraw a KeyPackage. The renderer and replacement row installation still
need their own paths. The retained coordinates grant no membership or
message write authority.

Cold joined-contact recovery begins with explicit local recurring consent.
The saved contact is tenant-bound and epoch-bound, and the current signed
Admission and expected peer must authenticate again. An outbound route to
the exact approved numeric address supplies a future dial target. Passive
consent requires a fresh authenticated connection and contains no dial
address. Forgetting the contacts revokes the original live approval.
Rolling the local contact file back to an earlier authentic version at the
same governing head can restore its previous consent.

The separate optional A1 founder-peer record is not contact consent. It
binds the complete original registration and only the original signed
zero-address reservation. Cold startup can recover its PeerId for use on
an independently authenticated existing connection; it retains no host/IP
and cannot dial. Stage-only, foreign, partial or malformed optional bytes
grant no hint. A complete final plus Stage grants a hint only when their
ciphertext is identical and authentic for the original A1 scope; the cold
reader retains both native identities and writes nothing. Create-new final
output preserves a racing destination. An optional failure does not block
the separately reverified original Join registration or ordinary startup;
ID9 declaration/A2 always refuses this A1 interpretation. The same-vault
component rollback boundary applies, but replaying this immutable original
hint supplies no membership, signing, message or new-connection permission.

An explicit A1 Remember can add one separate encrypted standing consent.
The accepted zero-address reservation supplies the original founder, peer
and signed TCP port. The local user supplies the numeric host. Saving also
requires a live outbound connection to that exact endpoint. An inbound
socket, another endpoint, or a replacement socket that preserves the peer
lease cannot complete that proof. Attached workers reprove the original
registration and current local and founder membership before using the
same bounded endpoint scheduler. Incomplete or unreadable optional bytes
grant no dial authority, and ID9/A2 use their own route proof.

Forget rotates the original row's approval before it writes the clear.
If the write fails, this mount keeps older approvals suppressed. A restart
before durable Forget can recover the last selected complete record if
there is no unresolved Stage. A cold rollback of authentic vault files
can also restore the earlier consent, under the same local rollback model
as existing member contact records.

16 November Score/voice integration candidate: this branch combines the reviewed
Score and voice admission history with the newer Chat/security and Studio save
baseline. The entries below retain each branch's evidence; they do not establish
fresh combined acceptance. Both V2 switches remain disabled. Combined focused and
full CI checks are pending, and physical two-computer audio/network acceptance
remains open.


The security prerequisite repairs the actual shipping DNS/gossip/QUIC and
xattr dependency graphs rather than leaving an unused repaired dependency
alongside vulnerable runtime versions. Subscription and packet limits remain
finite. Canonical topic-scoped retry prevents unrelated subscription events
from repeatedly signing every retained original. QUIC uses its explicit
AWS-LC provider while WebSocket retains public-PKI/ring verification; Net
installs no global provider. This does not prove a total TLS memory/work bound.
[Exact scope and pending evidence](communication-recovery/MAIN-SECURITY-PREREQUISITE.md).

The stage-lifetime continuation permits a completed closed SDK snapshot to
remain resident after its finite native key work drains. That is not Source,
SDK-body, physical-work or key-erasure completion. A partial resumable Cell
must retain its actual original AddSdk End; a spent cut alone is insufficient.
Retirement also releases old cut metadata to avoid pinning UI-generation fees.
Fresh native-stage authorization cannot reset request/SDK/key attempt state:
Attempting is set before RT entry, only returned Busy/Unavailable may prove a
known local pre-primitive refusal, and unknown/native/key entry cannot be
laundered by retry. Root must prove the same saved operation and current
parent/source for every new command. Its real cleanup/covering consumers are
still absent. [Exact boundary](communication-recovery/CHAT-V2-FOUNDER-GOVERNED-RUNTIME.md).

Each connected Text V2 governing provider can hold eight pending requests.
The founder can perform one fresh archive proof for up to four byte-identical requests.
The worker gathers them from one bounded queue snapshot after row admission.
While waiting for the row, only the first live queued request may continue
the turn of a retired identical responder. Noise transport identity limits
each peer to one governing request within the ordinary budget. The request
token still authorizes the governing successor. Every extra request holds
its own pending position through App handoff, pays separately for its
response, and rechecks its own lower responder lifetime before queueing
the bytes. Remaining requests keep their relative order ahead of later
arrivals. Full admission can still omit a response and the caller retries
within its existing bounded cadence.
After a joined row durably selects the next exact governing record, one
follow-up can use a one-second delay when the pinned founder is its sole
candidate. Preparation still checks the original row and current
connection. A replacement connection or a helper present in that
checked route selection discards the early turn before sending. The
next poll waits at least the ordinary five seconds. Omission backoff
continues to apply.

The disabled governed Add library now freezes both authenticated signed join
inputs and bounded exact package bytes before native SDK entry. The actual
retained Clock supplies first-admission time; cached retries cannot substitute
renderer time, different credential expectations or new routing randomness.
The original L0/file key and supported pinned policy are sealed only by the
same merged candidate. This is cryptographic/source consistency, not Root
invitation authorization, consumed-nonce evidence, saved membership, Welcome
release or joined Source provenance. A future joiner must strictly verify the
tagged V2 plaintext and every binding with no Legacy fallback.
[Contract and remaining boundaries](communication-recovery/CHAT-V2-FOUNDER-GOVERNED-RUNTIME.md).

Governed-native Current admission now revalidates its actual mounted4 owner,
retained marker and final same-file bytes under the already-held Root. A
missing marker, equal-byte replacement or post-authentication in-place mutation
cannot pass that additional check. Only the constructor-selected steady native
family enters it; parsed4 or temporary opening state cannot create authority.
This remains a namespace negative, not Source4 or a governing save receipt.
[Boundary and evidence](communication-recovery/CHAT-V2-FOUNDER-GOVERNED-RUNTIME.md).

The library-only governed founder owner preserves immutable genesis provenance
separately from actual installed SDK evidence. One pending Add owns three native
cuts bound to the same original source and keeps real Ends after all private
payloads. Constructor ambiguity cannot reset its debit; governing raw64 is
cached before late checks. No Root/native path constructs this owner yet.

The response uses a separate `JoinWelcome` purpose (appended slot7), never the
governing Header's spent cut. Its unsigned canonical preimage is frozen from
the same request/Cell/materialized Add; raw64 is cached before verification or
late cancellation. An uncertain entered key call cannot sign again. Root must
durably cover WelcomeIntent before entry and the actual installed response
before release; these library DATA interfaces implement neither authority.
Its future consumer requires durable outcome binding and cancelled-operation
cleanup before UI/key drainage; End counting alone would deadlock lock/close.
[Scope and remaining enforcement](communication-recovery/CHAT-V2-FOUNDER-GOVERNED-RUNTIME.md).

Combined governed-native startup authenticates exact index/marker frames and
retains their original file identities across catalog declaration and final
handoff. A matching namespace descriptor cannot authorize another mutable
index. Native seed2 has its own AEAD domain and no seed1 fallback. First-torn
cleanup only aborts on a separately verified pristine native3 baseline;
authenticated invalid/future data and changed/nonempty evidence are preserved.
The cold constructor keeps its actual observation or completed declaration
through final reads. Cached4 revocation follows the original mounted owner
without IO or locks. These storage checks establish no live membership,
Source4, native credential, signer or operational restart authority.
[Scope and acceptance](communication-recovery/CHAT-V2-GOVERNED-NATIVE-STORAGE.md).

The completed MLS Add ownership seam refuses foreign/stale receiver pairs and
keeps exclusive loans through its no-fail swaps. The returned retired owner
cannot execute or extract SDK state; the installed provider stays closed.
Root covering-save, Source and native admission remain independent and are
not implemented by this seam. [Boundary](communication-recovery/CHAT-V2-ADD-OWNERSHIP.md).

The new V2 join binding codecs are bounded cryptographic DATA only. A valid
signature or matching tuple neither selects a root nor establishes an MLS
Add/current source. Every representation is verified before link/duplicate use;
Welcome's governing issuer is checked independently of inviter/forwarder.
No consumer or protocol activation exists. [Scope and tests](communication-recovery/CHAT-V2-JOIN-BINDINGS.md).

A destroyed renderer component permanently refuses further continuity and
Native Text driver work. Retirement precedes potentially throwing cleanup.
This prevents old callbacks submitting stale journals after a warm remount;
it grants no native authority and does not cancel already-admitted work.
[Boundary and tests](communication-recovery/CHAT-V2-UI-RETIREMENT.md).

Native session listings retain the actual authentication/installed-object
association and independent copy payment through final delivery. Busy/stale
post-auth listing errors do not consume warning acknowledgement. The App keeps
backend mode independently of empty rows and seals exact native intents before
dispatch. Its local original list establishes neither shared history nor peer
delivery. [Current boundary, tests and remaining gaps](communication-recovery/CHAT-V2-NATIVE-SESSION.md).

Native retry continuity is caller DATA under sticky critical4, with whole-queue
refusal instead of lossy sanitization. It cannot reconstruct a cold signer or
replace native object/generation checks. [Scope and pending evidence](communication-recovery/CHAT-V2-NATIVE-CONTINUITY.md).

Native history plaintext is paid independently from its Root page before work,
serialized under a fixed cap and withheld after original mount/row/generation
replacement. The same final installed-object checks protect founder/send replies.
Local saved originals confer no publication, receipt or shared-projection claim.
[Boundary and pending checks](communication-recovery/CHAT-V2-NATIVE-HISTORY.md).

The disabled native sender uses original row/selection/incarnation/mount and full
account cancellation, independently of renderer correlation IDs. Its actual owned
UI guard survives local IO and lost observers. Counted final preparation never
awaits native guards; refusal releases native custody before Root restoration.
Native whole-close publishes irreversible global closure before fallible probes,
retains fenced rows across retries, and drains without Legacy UI/table guards.
Plaintext and payment share one whole blocking-work object, including unrun and
unwind paths. This supplies local-save enforcement only: transport, complete group
projection, cold operational restore and Chat V2 activation remain unfinished.
[Current boundary and evidence](communication-recovery/CHAT-V2-NATIVE-DISPATCH.md).

Native row closure must fence the original primitive counter, independently of
watch cancellation. Its opaque negative close handle retains that counter and
the original trusted payer, without an issuer/Host backlink; the actual Root
producer supplies fee-only custody. SC close runs no Waker and is not a
Leave/Retired, SDK-release or physical-erasure certificate. The backend/native
factory consumer remains unfinished and Chat V2 stays off.
[Scope and tests](communication-recovery/CHAT-V2-NATIVE-DISPATCH.md).

Native text member preparation selects the original runtime through fresh index
evidence and the original Entry's member cut. Numeric IDs, recovered row DATA
and erased custody boxes confer no signing or native UI authority. The owning
save/refusal frames release actual native custody before runtime restoration or
notification, retaining original payments throughout. The Root mutex tests do
not authenticate native AppState credentials; the checked native factory and
complete send/read integration remain unfinished and Chat V2 stays off.
Bounded history returns only this member's stored originals, including settled
items; empty publication debt never establishes empty history. Page ordinals
are DATA, statuses are local observations, and returned plaintext grants no
current source/UI authority. Host setup/recovery preserves unsaved custody and
does not sign, admit or publish on behalf of a read.
[Boundary and tests](communication-recovery/CHAT-V2-NATIVE-TEXT-OPERATIONS.md).

Native source-controller validation now separates actual bootstrap work and
returned plans from complete unlock tasks. Irreversible close follows continuity
admission, rejects replacement owners at each stage, and acknowledges disposal
after outside-guard destructors. Native authoring, joined authority and wider
Chat V2 acceptance remain open. [Boundary and pending evidence](communication-recovery/CHAT-V2-NATIVE-SOURCE-CONTROLLER.md).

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

The disabled native UI-state target path rejects a live foreign original before
sidecar IO, and checks the actual mounted facade before authorization mutations.
Shared UI counters and directory labels cannot establish original identity.
[Contract and pending evidence](communication-recovery/CHAT-V2-NATIVE-UI-TARGET.md).

The disabled native UI-state path fences old replies after actual lock registration,
keeps admitted IO custody after observer loss and distinguishes missing from
malformed records. It is logical-mount custody, not filesystem-path identity or
completed lock-snapshot continuity.
[Contract and pending evidence](communication-recovery/CHAT-V2-NATIVE-UI-STATE.md).

The disabled native authentication continuation retains original gate/Life/Host
negatives after destroying its actual physical work. It cannot keep a revoking
Owner/Sender alive, use a replacement mount, refund refusal credit under Store,
or turn successful key verification into UI/SDK authorization. The additional
Life heap allocation is explicitly included in funded-owner metadata.
[Boundary and pending tests](communication-recovery/CHAT-V2-NATIVE-AUTH-CHECK.md).

The disabled native text UI retirement path preserves original counter ownership
through lost waiters, dropped tasks and replacement mounts. It never substitutes
an empty replacement registry for the original CLOSED+zero proof. An outer close
fence prevents reauthentication between final drainage and destruction; snapshot
loss acknowledgement cannot bypass key work. SDK/physical shutdown and typed
continuity remain unproved.
[Contract and pending tests](communication-recovery/CHAT-V2-NATIVE-UI-LIFECYCLE.md).

The new disabled native warm text entry checks actual Tauri ACL/window and the
pre-schedule generation, verifies the same mounted critical key hierarchy under
one wrapper transaction and retains original whole-Host/physical negatives
through unlock commit. Fresh creation refuses all prior directory data under
its real vault session; a missing wrapper cannot mint a replacement identity.
It grants no operational founder, joined source, SDK or message capability.
UI continuity and cold operational restart remain unfinished and Chat V2 stays
off. [Limits and evidence](communication-recovery/CHAT-V2-NATIVE-WARM-FACTORY.md).

The network security migration replaces actual vulnerable DNS/gossipsub packages
and removes obsolete DNS exceptions, under validation. Finite subscription caps,
callback guards, Noise/peer identity and boxed transport composition remain.
AutoNAT uses an explicitly seeded, parent-advancing RT CSPRNG, never identical
cloned child streams. QUIC now requires explicit AWS-LC with hybrid key exchange;
WebSocket retains explicit ring and public-PKI name/trust checks. No process-wide
provider installation, smart-dial opt-in or complete TLS resource bound is added.
[Provider boundaries and required tests](communication-recovery/NETWORK-SECURITY-MIGRATION.md).

Normal3 Legacy invite refresh shares Rename's original metadata cell and
revision. Full tagged-input equality prevents cross-operation retry takeover;
the first bound check precedes IO/copy and the independent invoice explicitly
pays one maximum retained invite. Warm proof derives the sealed successor kind;
cold IO permits exactly Rename or Refresh, never an arbitrary non-cleanup kind.
This stores DATA, with native command/minting/join authority still unfinished.
[Contract and pending evidence](communication-recovery/CHAT-V2-NATIVE-INDEX3-INVITE.md).

Physical custody cannot reopen native index admission. Selected3's finite work
capsule retains the SAME original physical allocation; its slot acknowledgement
follows actual cell/Current destruction and retains a narrow payer with no
back-reference cycle. Active claim is not Idle: retained retry remains possible,
but fresh decode/preparation is still serialized and completed outgoing buffers
exclude new work. Whole-facade close precedes physical release.

Cached Current mount checks now borrow the original revocation atomic directly.
Creating a cancellation observer at that edge allocated/subscribed under final
guards; the new boolean creates no observer, weak upgrade or formatted error.
This is negative bookkeeping, not native/row/SDK authorization. The real native
producer and outside-guard retirement proof remain unfinished.
[Boundary and test status](communication-recovery/CHAT-V2-NATIVE-INDEX3-PHYSICAL-WORK.md).

Private index3 I/O retains an independently authenticated original archive/Current
marker pair, vault/root directories and physical mount negative. Complete new
inventory payment precedes capture. Exact identities/bytes are repeated at the
last replacement boundaries; promotion flags never replace directory barriers.
First-torn disposal requires full valid old2 roles plus a proof bound to the same
inventory, not just a decoder error. Empty-fence removal is covered again on every
retry before seed unlink. A supported authenticated JOIN stage from the initial
claim window is preserved in full; unknown or authenticated-invalid work refuses.
The private owning3 storage handoff is under validation. It holds distinct old2
and new3 claims through the actual catalog-locked handler installation. A closed
claim closes both gates before unlock; post-effect refusal cannot return an old2
owner. Completion requires a successful final directory barrier, not visible
unlink flags. Unwind closes admission before retained I/O; the original physical
session lease prevents a successor opener until finite retirement drains.

Cold3 inspection retains original evidence through the common Current/JOIN
opener. Its inventory-bound semantic proof requires the exact held JOIN successor
when one was authenticated; disappearance cannot become an old-catalog success.
No fresh capture substitutes for those identities at exposure. This remains
storage DATA and grants no SDK/native authority. The private normal3 inspector
now supports an exact Rename or Legacy invite-refresh successor, raw duplicate, qualified short
Stage or actual AEAD failure. Authenticated unsupported work stays untouched.
Its proof binds the same inventory and actual selected/Stage hashes; original
IO/cleanup survives common opening with no fresh post-effect adoption. A real
mutex poisons warm admitted work after unwind. Its original claim stays active
until completed files, buffers and finite session exclusion actually retire.
The native consumer is unfinished, so native-guard retirement is not established.
[Normal3 boundary](communication-recovery/CHAT-V2-NATIVE-INDEX3-WAL.md).

JOIN catalog rewrites must conserve an admitted native namespace's version and
descriptor together. Relabeling descriptor2 as entry version1 rejects a legitimate
write before IO; inferring a new version from a caller's mode would cross the
format boundary. The closed configured parser now retains the actual version
only after exact descriptor validation. The common writer requires a consistent
known pair and re-emits it unchanged. Existing1/2/3 parsing rules are unchanged;
this supplies no handler3, source, native command or SDK authority.

Native index upgrade rename flags record visible progress, not durable directory
coverage. A warm retry or cold mixed tuple must re-flush the exact selected index
and marker handles and their original directory before any nonempty catalog Stage
write. Otherwise a crash after catalog selection could expose a catalog whose
marker rename was never covered. Actual marker-rename fault regressions pin this
ordering for both retry paths; final post-selection barriers remain necessary.
This correction adds no new format, cleanup authority or native/SDK permission.

QUIC handshake/packet parsing occurs before MLS/member checks, so inactive Chat
V2 cannot mitigate those lower-stack vulnerabilities. The compatible patch set
updates actual locked libp2p-quic/quinn-proto/quinn-udp versions, preserves
unrelated resolution edges and keeps Tokio/rustls-ring. The UDP-only functional
test requires authenticated QUIC paths and exact-peer refusal after withdrawal;
it is neither exploit reproduction nor physical-network/joined-drain evidence.
The later network migration replaces the actual affected Hickory/PRUNE runtime
packages; both shipping audits now pass. Its native/full-suite and load evidence
remain separate requirements.
[Patch scope and primary sources](communication-recovery/QUIC-SECURITY-PATCHES.md).

The non-writing index2-to3 preparation requires atomic strong-and-weak physical
uniqueness, unpoisoned settled cell custody and the original gate. It independently
pays before reading or sealing, authenticates the held tuple, and repeats exact
object identities plus Current/catalog/Pending/gate negatives after sealing.
No stored readiness snapshot authorizes later admission. Refusal preserves the
original owner; whole prepared-owner destruction closes first, drains actual
files/buffers, then the old owner/invoice and new reservation. New3 scratch roles
are preserved/refused by readers without3 recovery. Writing still needs an old2
gate claim under the original catalog mutex, covering barriers, exact recovery
and a concrete3 handler. These missing consumers cannot be inferred from DATA.
The private intent decoder takes the independently observed expected Current;
it cannot infer trust from its own catalog. It validates borrowed bounded roles
before cloning output, rebuilds the exact catalog and full canonical converted
index, and checks both markers. Pre-authentication indeterminate size/framing
errors and authenticated empty/future/inconsistent records remain preserved;
only actual AEAD failure is classified unauthenticated. No decoder error grants
cleanup. A short self-created claim needs a separate held physical proof.

Index3 DATA cannot authorize a joined member or manufacture a migration. G1
accepts only predecessor shapes/revision0; a real owning upgrade must additionally
prove exact old-to-new bytes and held destinations. Imported Legacy receives no
invented birth receipt. Terminal/native initial bindings and group/DM class stay
immutable. Birth/metadata admission reserves mandatory future completion space,
so it cannot strand an earlier operation by consuming its terminal budget.
The private codec/converter has no physical opener or SDK/native grant; those
consumers and their persistence/resource proofs remain implementation work.

The warm native SDK reopen path must own the successful original SDK-drained
handoff, its saved terminal provenance and the same paid source read. A decoded
SourceSaved/Pending label, copied currentness flag or fresh SDK cut cannot issue
that evidence. A distinct UI/source counter entry follows semantic verification
at the actual loader. Partial Ends stay outside writers, and a returned graph is
cached with its fees before late cancellation checks. Reauthentication may reuse
that graph; it must not repeat the successful decode. This does not authorize
cold Pending, advanced Current, a background signer or native command activation.

A native source may now close key admission with SC atomics before acquiring
row/operation locks. Outside-guard retirement must still notify idle observers
when admission was already fenced. End counts preserve admitted work, and closing
one source does not revoke another. This is not a durable Leave or worker drain.

The mount-wide native index cell prevents a lost reply or IO refusal from
discarding its original claimed ciphertext. Every retained/disk Pending retry
compares the full frozen input, including the generated signer and network frame.
Outgoing completed buffers exclude new index allocations until their destructor
acknowledges retirement; a shared payer alone is not capacity. Poison never
resets to Idle. These private DATA roles grant no native/SDK authority.
[Enforcement and unfinished producer](communication-recovery/CHAT-V2-NATIVE-INDEX-CELL.md).

The private UI-generation registry cannot reopen a retired generation after GC.
Each competing preparation owns an independent actual reservation. Host/counter
metadata retains payment through unentered pins, and repeated retirement replies
hold no temporary records that could release the last payment under an outer
native guard. Eight focused Root cases and eighteen RT cases pass; the checked
Tauri/native producer is still absent. [Enforcement and gaps](communication-recovery/CHAT-V2-NATIVE-UI-GENERATIONS.md).

The Linux founder inventory uses a fixed paid getdents buffer, independently opened
original directory descriptors and exact borrowed names. Unknown/kind-mismatched
objects refuse without cleanup; named identities are repeated after enumeration.
This replaces early platform refusal with the same negative proof boundary, not
new source or write authority. Linux focused execution passes42 cases in run43407038976; complete exact-head
validation at053ac72a is still running.
[Contract](communication-recovery/CHAT-V2-LINUX-FOUNDER-INVENTORY.md).

Concrete native cuts precede actual SDK/Profile/Header/member primitive entry.
They require the same source, purpose, captured UI generation and live owners,
retaining partial/full Ends outside writers through caching and unwind. Cached
results supply no current authority; Root refuses library fallback even after
runtime transfer. Host atomics/test custody do not authenticate native commands.
The actual producer must bind the original mount/row/birth/full keys and publish
participating negatives sequentially consistently before activation.
[Enforcement and open boundaries](communication-recovery/CHAT-V2-NATIVE-KEY-CUTS.md).

Native7/v2 storage binds every successor to its original framed index parent and
preserves immutable birth receipts. Warm replacement re-proves its original
destination after large reads; cold repair cannot recreate missing committed
outputs or discard authenticated unknown DATA. Admission closes before files,
buffers, mount and exact payment retire. These storage properties supply no
native-session, SDK, key, joined-member or backend permission; those live consumers
remain incomplete. [Enforcement and limits](communication-recovery/CHAT-V2-NATIVE-INDEX2-STORAGE.md).
The admission facade and private physical custody have distinct lifetimes: a late
storage loan cannot reopen the original closed fence, while an already retained
index write can finish its exact WAL/barriers. The final physical drop retires
the mount; negative gate/claim metadata retains its exact invoice until released.
This proves no absent native issuer lifecycle and no all-JOIN-after-close drain.
The seeded transport commitment covers the full algorithm-tagged public key;
mutable routes/ports and encrypted-frame identities cannot substitute for it.

The retained Root bootstrap producer records each Profile/Header key entry before
the primitive and caches returned raw immediately. Unknown entered results are
terminal; invalid cached signatures or foreign original node/scope bindings cannot
trigger another key call. Consuming-freeze errors retain that cache without
reviving a retired source. This removes retry re-signing for one retained original;
it supplies no native/UI permission. NativeRequired and its concrete per-purpose
key cuts are still required before activation.
[Guarantee and limits](communication-recovery/CHAT-V2-RETAINED-BOOTSTRAP-SIGNING.md).

Private namespace7 initial installation now has an independent paid physical
handler. Ordinary openers remain fenced before older cleanup; the private existing-
vault route checks the authenticated format before any repair. Continuous actual
file/directory custody, exact seeded G1 mapping and late selected-tuple proofs
prevent replacement or stale initial evidence from selecting another index or
discarding needed recovery state. AEAD success, including empty plaintext, never
means disposable first-torn scratch. The narrow governance claim-window cleanup
removes only an unauthenticated native claim and never Stage or governance data.
This grants no native command/key/runtime authority and does not implement later
index CAS, cold operational ownership or general rollback resistance.
[Enforcement and limits](communication-recovery/CHAT-V2-NATIVE-REGISTRY-INSTALLATION.md).

The compatible gossip repair prevents unsolicited GRAFT controls from adding
remote subscriptions. Its real TCP receipt/regression fails on0.49.4 and passes
on0.49.5; the release's new2000/2000 incoming subscription count bounds are retained
and tested through actual traffic. This is not a global byte-budget or complete
gossip-resource proof: the inherited unknown-topic PRUNE backoff growth remains
HIGH. [Exact boundary and outstanding migration](communication-recovery/GOSSIP-GRAFT-REPAIR.md).

The compatible dependency repair preserves the existing sanitizer allow-list
and string-output mode. The POSIX ACL detector uses rustix's explicit size query
with the same fail-closed error folding; native tar's xattr dependency is updated
together to retain large-attribute/list behavior. New Linux regressions require
actual filesystem evidence. Nine Hickory and three low npm findings remain;
this is not clean audit or activation evidence.
[Versions and exact limits](communication-recovery/COMMUNICATION-DEPENDENCY-REPAIRS.md).

The native-registry preparation is a bounded read/seal transaction, not native
authorization or a physical commit. It owns a newly opened private Current3/member5
mount, retains exact original file/directory identities and authenticated bytes,
and refuses active/paused JOIN work, unknown artifacts, replacement associations
and late mount cancellation. All inputs and overlap have independent prepaid
capacity. Its candidate/index/marker/seed remain memory-only; later installation
still requires actual startup exclusion, physical recovery/CAS and command/key
admission. All existing openers refuse reserved native artifacts before older
cleaners. [Contract](communication-recovery/CHAT-V2-NATIVE-REGISTRY-PREPARATION.md).

The authored fresh-founder library bridge is reservation-only. It preserves
Sync's old owner-pointer check and combines complete original/Current negatives,
while actual stored Current/source/head/writer proofs validate the distinct
successor identity before and after bridge allocation. No callback, decoded
label or historical binding DATA can issue this bridge or a native row. There is
no native key/command admission or cold operational owner yet, and the new driver
has focused Linux/Windows execution evidence at6308c992.
[Contract and limits](communication-recovery/CHAT-V2-FRESH-FOUNDER-DRIVER.md).

The inactive joined-node source fence now distinguishes unverified input refusal
from a failed current-epoch MLS commit. The latter cannot leave the old selected
authority usable: it closes inside settlement before transitions are exposed as
idle. Positive gates also honor atomic-only unwind closure, even without mutex
poison. Original-node/digest-bound test faults exercise those boundaries; CI
execution is pending. These Sync seams supply no App joined source, independent
pin, governing-record selection or native save authority. See HANDOVER for the
remaining integration and archive prerequisites.

Owner-offline text is a separate required path: the fixed Profile founder signs
certification Headers, while members sign their own ordinary actions. The local
first-founder storage tests do not establish member send/outbox availability.
The general Core OPEN issuer and separate member-outbox storage now have focused
test coverage. Actual member source/signing and native integration remain
incomplete; Chat V2 stays disabled. [Current boundaries](HANDOVER.md).

The inactive member-outbox engine assumes the existing cooperative private-directory
and whole-component rollback model. Context/role-authenticated records, exact
request lookup, bounded WAL recovery and retained originals do not establish
membership authority. Unknown/foreign/corrupt state is preserved; IO failure never
means absence. After same-context removal/rejoin, A1 receipts remain historical
while A2 cannot adopt A1 publication debt. A same-device A2 replay of an
already selected archive item may authenticate
an A1 outbox original solely as that item's ancestor. The installed
predecessor, stable context and retired Core Remove must agree. The lookup
holds the original directory and covered Head, refuses pending recovery,
and rechecks the active native row before replay returns. It changes no
outbox state and grants no live publication or admission authority.
Submission checkpoints do not attest peer
receipt. Append reserves bounded checkpoint quota before admission and never evicts;
external ENOSPC, lowered policy or finite trie exhaustion can still stop progress.
Production source/UI admission and sender-state persistence remain required.

Its parent is the declared critical namespace5 (focused Linux/Windows storage cases
executed; see HANDOVER for current evidence). Only an opener
configured with the member-outbox handler reads ID5 or its seed, marker and parent
directory; every other opener refuses them before any cleaner.

Binaries that predate ID5 are fenced in two ways:
- during the declaration, by the same empty legacy catalog stage governance4 uses;
- afterwards, by their closed grammar.

The fence precedes every content-bearing member output, until the declaration commits or
its abandonment starts. A zero-byte claim of the seed name comes before the fence.
Predecessor refusal is checked in CI against the real `ce402364` code.

This is fail-closed refusal, not protection against a local process that rewrites the
private directory.

A first declaration seed that never authenticated is abandoned: the zero-byte fence and the
unauthenticated seed are unlinked, and the namespace is declared afresh. Two conditions
apply:
- **Only when nothing downstream exists:** no marker, no parent, and no ID5 in the
  authenticated current catalog.
- **Each unlink is proven before the next object is touched:** a barrier follows it, and the
  name must then read NotFound.

"Undeclared" never rests on the seed, and an authenticated but invalid seed is preserved.
Residuals are listed in the recovery design: bit rot in a complete seed before its marker
exists, other writers' zero-byte stages in the claim window, and future seed formats under
another key domain. Declaring ID5 grants no governance, member-source or save authority.
[Recovery design](communication-recovery/CHAT-V2-NAMESPACE5-RECOVERY.md).

Member saves (18 focused Windows save cases passed; no native caller).
See HANDOVER for the separate incomplete native/restart boundaries. The only issuer of a
save admission is the host's final edge: the member lane's own save-source end for the exact
prepared facts (bound context, token Lent with the ActionId, the request's historical
Admission), then cached mount negatives, then the native session authority as the
linearization point. Historical Admission labels are not present authority; the
joined-member source must still enforce the original Admission's current lifetime there.
The erased native custody is ownership, not authentication: root cannot verify it, so native
authorization rests on the native consumer's checked factory. Lookup runs before any signing
and a read failure is never absence. Store-scoped custody cells hold DATA only (never a
source end, lease or native guard); an uncertain, unwound or unrun save keeps its exact
original there and is resolved by recovery and lookup, never by signing again. A residual
panic inside pure DATA sealing can lose an in-hand original; the token is then retired after
an exact Absent lookup rather than re-signed. A same-token retry with changed DATA is always a
conflict, never reported as saved. The primary's M4 decision retains bounded plaintext
originals across a UI lock rather than discarding the only unsaved copy. This is DATA only:
lock revokes old native authority, and a later save/publication requires fresh actual native
generation/row and source checks. Retention never renews an earlier invocation or claims
RAM erasure at UI lock. Store/cache destruction and process loss remain distinct from local
durable save; no SavedLocal result is issued for memory-only custody.

## Ordinary-member signer (11 November; focused checks passed, inactive)

The founder acting as an ordinary member signs with the SAME retained device of its whole
genesis node under a Core plan from a general verifier, with no founder Header, Append,
export or ratchet. The verifier's HOST anchor comes from the authenticated original pin,
and the lane requires the selected O to be the empty generation-1 promotion, re-proved by
byte comparison under the Current guard before every Core admission. While it holds the
governing prefix is exactly genesis; when it stops holding, signing refuses. The lane
excludes founder Create on the same host, and the anchor refuses while a crash-left founder
WAL or WAL stage exists, so one token cannot be authored in two namespaces. Under Core's
held reader no IO, allocation, codec or SDK lookup runs: the request's draw cell must name
the exact node it was drawn on (seed Weak or sync incarnation), the Draft must carry that
cell's exact drawn time and nonce, the genesis scope cancellation flag must be clear, and
the retained key must equal the Draft signer, before the one key entry.
Raw64 is cached in the Plan before any late check; a completed original stays retrievable
as DATA after lock and grants no save or publication right. Not covered: nonfounder
sources, later governing prefixes, removal/rejoin in App, native command credentials,
save admission and pre-raw crash uncertainty.
[Contract](communication-recovery/CHAT-V2-ORDINARY-MEMBER-SIGNER.md).

## First operational A/I/S does not grant accepted history (7 November)

The disabled Windows library path requires genuine original Current and selected I
before its actual bounded raw-key call. Its held-file proof compares full original
W_I before and after the final source check. The returned signature is cached before
late negatives; retries reuse it. Only genuine selected S permits materializing that
same Header and deriving one candidate outside writers. A cached signature, historical
Saved receipt, Header or candidate cannot issue accepted projection or publication.
Actual first-B selection and same-verifier advance/finalization now pass focused Windows
tests. Old-reader closure/drain and distinct WD/WC physical retirement also pass their
kernel, worker and owning-Host regressions. First-request finish into the same flat
resident also passes focused lifecycle/payment tests; later-message and cold
operational recovery, multi-member authority and native
activation remain open.

Direct A/I/S validators reject another runtime's resources before allocating proof
scratch or opening payloads. The resource invoice keeps retained A/I/S state summed
and counts the complete serialized Current peak, including S's two nested proof
bundles. Same-original interrupted S completion requires the real Stage, full W_I or
own W_S and the original recorded, bounded exact ciphertext prefix. Native identity
alone grants no repair; missing, unknown and different files are preserved. This
provides no cold reconstruction, new nonce, repeated signing or fresh execution quota.
The checks do not address malicious local storage replacement beyond the existing
cooperative private-directory and whole-component rollback assumptions.

## Exact V2 founder acceptance is not root acquisition (6 November)

The nonissuing cold replay cursor contains verified historical facts, no live permission.
It has no raw-model initializer or effect-producing API. A one-time bind requires the exact
selected Header/state and new original group/source negatives before consuming the same
model. Old tokens/candidates cannot enter that path. The actual App must independently
prove its physical selected lineage and new Current ownership; parsed labels or matching
hashes alone are not that proof. Cold reader cancellation and resource bounds remain the
host's responsibility, and its actual cold adapter is still unfinished.

The bounded founder verifier requires independent HOST pin/genesis expectations; incoming
self-signed records must not choose that trust. Full signed lineage/image replay, exact
delegation and authenticated count/context/root inclusion precede Create support. Other
effects and membership/epoch changes refuse in this profile. Candidate installation consumes
the same derived model only after explicit actual-host selection; it supplies no App save
or native authorization. Original source negatives latch permanently and are rechecked
inside publication readers; actual close must still drain admitted readers. Raw signatures
are retained before late negatives and cannot be replaced during inert handoff. Actual App
payment/effect/cold/network composition remains an open enforcement boundary.
[Exact contract](communication-recovery/CHAT-V2-FOUNDER-PROJECTION-ISSUER.md).

## Complete pre-row journal requires actual birth ownership (6 November)

The no-row recovery reader authenticates the complete original journal under the same paid
SourceSaved/SDK, original files and group-wide absence. A new claim shares the fixed16 bound;
Scope caches its same nonce owner before row effects and captures an actual basis only after
the file+parent barrier. The successor uses an independent paid resource body and no strong
old-capture backlink. OnceLock precedes slot retirement; actual two-slot conversion precedes
outside-writer normalization/drain. A live warm task must now honor foreign group debt before
first row insertion. Missing/torn journals never fall back or get replaced by this path.
All 15 Windows regressions pass, including both live claim orderings and exact metadata-fee
retirement with the original Store/SDK still live. Other-platform execution, complete suites,
native/operational rollout and later cuts remain open.
[Failure matrix](communication-recovery/CHAT-V2-GENESIS-COMPLETE-PREINIT.md).

## Repaired owners keep their actual cleanup identity (6 November; library only)

Repaired Current2 cleanup uses a third closed owner/Scope/canonical branch, never a fabricated
warm or unowned-cold proof. Its file loan only borrows the original already-selected Files,
filled identities and candidate frames. It cannot reopen a path, initialize an identity or
keep a source/SDK graph alive. The same actual scope2 binding and installed kernel generation
guard the existing covering/unlink/settled worker. Admitted cleanup dispatch precedes all
old named-seed checks, preserving recovery after an uncertain unlink or parent barrier.
Five focused Windows regressions and two existing-family controls pass; native activation,
full suites and earlier-cut/operational recovery remain separate gates.

## Cold prefix completion needs authenticated journal AND actual Init1 ownership (6 November)

An empty or matching file does not grant repair permission. The new closed library path
requires an actual loaded unowned Initializing1 row, independent paid original SourceSaved/
SDK evidence, the complete authenticated original activation journal and bounded closed
inventory. Only its registered task, cached same-row owner, installed distinct writer and
fresh even-clean scope1 barrier may complete the exact pin/stage candidate. A selected File
is retained before identity/write; retries never reopen a failed object or truncate a suffix.
Current must be complete, stage/current coexistence refuses, and unknown/private work stays
preserved. Exact prefix comparisons precede final source/ID3/held-name proofs; the complete
stage is proved again before promotion. SavedHead is cached before Current2 changes, and
dirty retries retain the same owner/writer/head rather than replaying initialization.
This adds no fresh creation grant, SDK, nonce, warm Saved receipt or generic adopter. It
inherits the cooperative private-directory/session assumptions and only the audited Windows
native inventory profile. The complete-journal/no-row continuation is described above.
Full-suite and capacity acceptance, missing/torn first journals, later operational heads,
native rollout and external rollback anchoring remain open.
[Full contract and failure matrix](communication-recovery/CHAT-V2-GENESIS-INITIALIZING-REPAIR.md).

## Original seed deletion requires a covering Current2 barrier (6 November; library only)

A loaded clean scope table alone cannot authorize deletion of its activation recovery seed.
The actual owning node/source/task/writer must survive a NEW paid SAME-latest-table file and
vault-parent barrier under continuously held admission, followed by concrete canonical/Root
proofs. The exact original seed comparison precedes the final source/ID3/name proof; no later
large comparer can stale that proof before unlink. Private progress caches ambiguous effects;
retries never invoke the old mandatory-seed validator after admission. Foreign/equal replacement
objects, stages and unknown/private inventory remain preserved. New metadata retains paid
original files/observations, not source/SDK graphs or senders. The cooperative private-directory
and OS-session assumptions remain; this is not unlink-by-handle against a hostile filesystem.
Windows-only native bounds, full-suite validation, later-head/live/native activation and the
external rollback anchor remain explicit limits. All13 Windows regressions pass; the explicit
non-Windows refusal case remains unrun on this desktop.

## Seed-present genesis Current recovery (6 November; library only)

The explicit ID3 library opener can recover complete genesis Current2 using a new paid
source/SDK read plus independently authenticated original pin, head and activation seed.
An exact pending task excludes competing owners until its actual mounted scope owner is
recorded; that owner association precedes slot retirement. Binding requires the same installed
writer, not a matching receipt label. Cancellation and physical replacement remain negative
fences across retry and final extraction. Paid latest-table resync grants persistence only,
never a replacement owner or source allowance. The default/native paths remain disabled for
this protocol. The separate Windows-only seed-absent reader requires genuine absence under
the original directories, independently authenticated genesis pin/head/source, a complete
bounded inventory and a new covering scope write even when clean. The covering obligation
survives actual write errors and post-write proof failure; no present-seed error can select
this branch. The newer cleanup source checkpoint above has separate final review/execution
gates; later-head recovery and live authoring remain open. [Current evidence](HANDOVER.md).

## ID3 declaration is physical custody, not Current authority (5 November; authored, UNRUN)

The opt-in opener fully classifies current/stage/independent seed before cleaners and preserves
unknown sources. It repeats complete marker, catalog stage and original seed object identity
after large waits before promotion/seed removal. Cold partial first seed remains held/refused;
complete authenticated original seed permits only byte-exact physical repair. The completed
opaque wrapper exposes paid historical DATA only. Constructor key/index attribution comes from
actual authenticated non-evicting rows and a paid complete bounded walk; unknown files close new
vacancy, with no cleanup/absence inference. Same-DEK whole-component rollback and cooperative
private-directory assumptions remain. No group task/strong pending registry/typed guard/Current
issuer is supplied. Fifteen authored regressions remain UNRUN here; primary owns compiled checks.
[Exact assumptions and remaining work](communication-recovery/CHAT-V2-CURRENT-LAYOUT-OPENER.md).

## First genesis cannot ignore another signer's old group row (5 November; authored, UNRUN)

The archive pre-row path now checks ANY same-group loaded admission row/runtime owner before
registration/effects. A Retired/Current/Initializing row without pin/file is still history, not
vacancy for another signer. Original creator/source, exact table bytes and unrelated progress
are preserved. The separately paid bound keys support only negative range checks; no decoded
status or dirty inventory supplies Current. [Contract/seven UNRUN regressions](communication-recovery/CHAT-V2-GROUP-LINEAGE.md).

## Group reservation cannot be bypassed by another old signer (5 November; authored, UNRUN)

The original ID2 root now checks fixed group-wide `g-` presence before old per-signer target
lookup, including captures, pin/numeric readers and precaptured positive owners. Any unknown
presence is preserved/refused. New founder pre-row work also rejects any-signer retained JOIN
source/debt for that group before effects. This closes negative namespace omissions; it does
not yet supply the strong pending-mkdir registry or Current issuer. The separate physical ID3
opener supports declaration/historical DATA only. Actual original
Root/marker identities are rechecked; whole-component rollback and non-hostile private-directory
assumptions remain unchanged. Eleven authored tests are UNRUN during the compilation pause.
[Enforcement paths and limits](communication-recovery/CHAT-V2-GROUP-EXCLUSION.md).

## Closed initial SDK graph admission (5 November; focused validation in progress)

An explicit local `OwnerEvidenceBudget::with_closed_sdk_restore` opts original private canonical
restores into the pinned13-row founder/first-Add decoder. The same original account reserves one
actual non-Clone graph fee per overlapping child/parent before SDK entry. Whole-row borrowed
shape/geometry preflight precedes SIGNER; every actual getter repeats under its values guard,
with monotonic container-layout/copy/work counters. Same payment stays last in BOTH device/group
through private decode and actual ready/OwnedOwnerServer handoff. Completed/cancelled policy has
no legacy fallback, and later mutative SDK calls refuse before SDK entry. Default legacy paths
keep their grammar. The primary now owns resumed serial compiled validation; the four new
resumption-store regressions are authored UNRUN. Initialized/live
ratchets, operation admission, public root2/native integration and whole-host/provider budgets
remain open. [Exact consumer/remaining gates](communication-recovery/CHAT-OWNER-SDK-RESTORE-CONSUMER.md).

The pinned SDK's zero resumption join-config scalar does not mean the founder's actual store
is empty. Its genuine epoch0/max32 store retains one original32-byte secret; the first-Add
owner retains epochs0,1, while the selected Welcome/max0 store is empty. The closed scanner
preserves those bytes and cross-checks exact ordered prefix, count, cursor and wrapper shape
against the actual current epoch before SIGNER, resetting fixed per-row facts on every getter.
Unsupported or malformed histories refuse without source mutation or SDK entry. This does not
trim secrets, reserve32 tuple slots, raise the128KiB graph cap, admit later live histories, or
turn shape/resource acceptance into original-source/Current authority.


## Admitted physical work must retain the OS session (5 November; authored, unexecuted)

The session guard can now lend a non-Clone resource-only `VaultPhysicalWorkLease` retaining the
SAME private OS-locked File through a running job. Store/creator Drop still revokes authority;
the loan contains no Store, key, source or sender, and cannot grant Current or new work. Files,
results and all blocking cleanup must drain before the loan. Inert debt must not hold one.
This closes the primitive lifetime gap where a replacement mount could acquire the old lock
while an admitted syscall continued. The warm original source worker now consumes this loan;
its implementation and regressions remain unexecuted, and native/other writers are separate
integration work. Four primitive/session tests are authored UNRUN. Short vault
transaction locks and the existing non-hostile private-directory assumption are unchanged.
[Contract and evidence](communication-recovery/VAULT-PHYSICAL-WORK-SESSION-LEASE.md).

## Supplied founder device cannot smuggle an old provider into creation (5 November)

The new opt-in negative MLS input preflight refuses old group/KP/foreign rows, oversized actual
table backing (including tombstones) and spare Vec capacity before group creation or probe work.
Scheme/public length precedes generic tls_codec0.5 sizing; bounded canonical private/public32 and
a challenge signature check precede SDK row serialization. Owned temporary TLS/probe values are
wiped, including poison/early error; opaque SDK/serializer/allocator intermediates remain outside
that guarantee. A current canonical signature-only restored device may pass: actual fresh GROUP
provenance still requires the real creation event and original host grant/scope/save. No source
authority, memory lease, whole-SDK heap bound or native activation follows from the unit result.
Seven authored tests are UNRUN under the compilation pause; read-only design/actual review clear.

## Original archive namespace transaction (5 November; authored, unexecuted)

The explicit new-physical-open wrapper owns the actual Store and exact ciphertext/fee until
the separately keyed seed, stage, original directory/marker and current/parent barriers finish.
Unknown critical layout refuses before old cleaners. Complete cold seeds authorize only exact
known stage/marker prefix repair over their actual parent; partial first seeds remain held and
missing committed roots never become empty archives. No source/SDK/Fresh/Current is issued.
Per-target inventory brackets NotFound with actual root/marker identity and full-marker digest.
Old admission AND numeric adapters refuse present targets; numeric checks release pins before
root I/O and never reacquire admission. Foreign partial seeds stay unowned over repeated errors.
Thirteen regressions are UNRUN; static re-review is clear. The existing non-hostile live private-
vault-directory assumption remains; no exclusive-link/global-memory proof is claimed.
[Full contract](communication-recovery/CHAT-ARCHIVE-NAMESPACE-DECLARATION.md).

The private direct-join input check distinguishes a complete inviter-signed envelope from an
actual selected-KeyPackage/routing/policy completion. Sharing that negative DATA check does not
skip the existing SDK checks, mint an Accepted receipt, or expose recovered private state.

## Unsupported private archive files cannot imply absence (5 November; unexecuted)

The default and Pending-only openers reject the reserved private archive root and declaration
seed before old format gates or cleaners. Missing-vault opening checks them before creating a
new DEK. `symlink_metadata` preserves dangling/nonregular presence rather than interpreting it
as absence. No ARCHIVE2 consumer, repair, deletion or source authority is granted by this fence.
Two new constructor regressions remain UNRUN under the compilation pause.

## Original pre-row task exclusion (5 November; authored, unexecuted)

An absent or Retired local row has no live row publisher. Actual saved checkpoint tasks now
register their own weak negative under original admission/catalog checks before any future
network adapter. The registry owns no sender/source keys/transport/session and excludes old
generic issuance even after owner Drop; weak expiry is not proof of durable debt absence.
Exact row changes close only their captured basis, and unchanged old Retired/Current retries
cannot revoke a newer same-basis task. Pausing closes the original before fallible scheduling
IO. Retained metadata keeps its actual pool fee independently of the worker. This is negative
exclusion only: no network, scope advance or ready handoff is supplied. The eventual concrete
intent/terminal consumer must preserve its original live sender through its own Current
transition and reclaim only exact durably handed-off debt, never by status/timeout/expiry.
The thirteen current regressions remain UNRUN and native/global admission is not established.

## Original bootstrap ciphertext is not fresh provenance (5 November; authored, unexecuted)

Only an actual original cached-S0 founder/archive can construct the new private bootstrap
producer. Original physical Fresh/scope/watch checks and current full-S0 equality precede
nonce/key work and positive handoff. Host-planned durable revision is captured from the original
reservation; scalar labels and the local process revision cannot supply it. A cancellation after
sealing retains its unexposed exact ciphertext, preventing nonce resampling; transfer is once.
Detached bytes hold no original observer/key/creator and grant no continuing I/O authority.

Cold inspection authenticates the separately domain/key-separated frame against an external
full SourcePrepared context and complete SourceId. It checks raw secret S0 framing/digest/labels
and exact original signed genesis/page consistency, without importing Fresh or loading SDK/JSON.
The caller must independently retain that context BEFORE seedwrite, pay all large raw/plain/cipher
overlap, and enforce its original atomic save admission. No Store/fee/Current/native activation
is claimed by this Sync slice. [Limits and unrun evidence](communication-recovery/CHAT-OWNER-BOOTSTRAP-SOURCE-CONTAINER.md).

## Outer catalog data is not namespace support (5 November; authored, unexecuted)

Shared outer framing/hash parsing borrows up to16 bounded declarations. Specific authenticated
readers still inspect their exact supported set before any old cleanup; Pending-only rejects
ID2/unknown/mixed sources. The complete plaintext hash includes all descriptors, not only JOIN.
No parser flag can create handler support, mounted source or authority. Five tests remain UNRUN.
[Exact separation](communication-recovery/CHAT-CRITICAL-CATALOG-ENVELOPE.md).

## Original-source genesis page preparation (5 November; authored, unexecuted)

Actual founder/private-S0 preparation now consumes the bounded record/page/manifest codecs.
It requires the SAME opaque scope observation with captured managed label AND live reservation;
a matching scalar label, public Profile or equal restored node cannot mint it. Ciphertext is
cached once and cannot be retargeted by mutable source or domain/key replacement. Every checked
view repeats original lifetime and complete CURRENT source equality. Those observations do not
authorize I/O or remain atomic across a later host commit. The actual App still supplies original
mount/key/fee/scope/head/native custody and covering child barriers. Six regressions remain UNRUN.
[Exact contract](communication-recovery/CHAT-OWNER-V2-GENESIS-ARCHIVE-PREPARATION.md).

## Private index path DATA, without prefix authority (5 November; authored, unexecuted)

The node/query codec bounds borrowed framing/counts/values before variable ownership and binds
actual private ciphertext IDs, context, root summary and every selected child edge. Root/child
occupancy, sums<=u64, height<=9 and separator/key-span checks reject inconsistent labels. Query
key/root cannot be replaced at a child step. Reached Actions leaves check ALL claims against
carried public-leaf-count DATA; incomplete/conflict never becomes a miss, and Unknown never Empty.

Self-selected expected roots and directory metadata remain untrusted DATA. Ciphertext integrity,
receipt-hash agreement and structural misses do not create actual selected source, complete prefix,
historical authorization or Current. Actual producer/replay, original mounted source/head/negative
capture, result evidence, fees, seed/WAL and GC remain mandatory independent consumers. No namespace
or native I/O is enabled. Parent plaintext must remain paid during child opening; keeping extra
ancestors adds their full retained allocations. Ten regressions are authored UNRUN.
[Exact boundary](communication-recovery/CHAT-OWNER-ACCEPTED-INDEX-NODES.md).

## Original private founder snapshot equality (5 November; authored, unexecuted)

A cached V2 founder S0 is private DATA, not an epoch-zero/Fresh/current import. Every public or
private borrow retains original physical Fresh/scope negatives and exact public representations,
then compares the cached provider rows and ALL allowed outer snapshot fields with the current
source. An extra KeyPackage can change provider storage without changing epoch; the held-guard
backing/payload/count/row comparison catches it. Rendezvous/policy/routing/wrapping-key mismatches
also refuse; no resampling can overwrite the immutable cache. Finalization must be empty before
the shared encoder, so pruning cannot silently make the source fit. Unknown/v1 tails refuse.

This checks CURRENT exact equality, not all transient mutation history: metadata restored exactly
before observation may pass. Permanent Fresh/scope revocation remains separately enforced. A DATA
borrow can outlive external cancellation, so the eventual host must hold its original atomic
source/key/scope admission at actual storage/export. No fee, positive restore, v1 Saved grant or
ARCHIVE2 handler is created. Private snapshot/provider/metadata scratch is separate from the
founder64KiB public invoice; typed SDK, retained metadata spare capacity and active-host memory
remain separate gates. Ten regressions are authored UNRUN. [Contract](communication-recovery/CHAT-OWNER-V2-FOUNDER-S0.md).

## Private record-page content consistency (5 November; authored, unexecuted)

The bounded private record codec checks actual typed semantics, complete original-byte digests,
every supplied Profile/Header signature before duplicates, and composite Header/public-image
binding. Acceptance rows must form an exact channel/CID bijection with the supplied actual Append
inside its exact Profile/Admission context. Strict borrowed framing and fixed64 metadata avoid
attacker-count allocations or sorting. Private payloads are excluded from row Debug output.

These remain DATA checks. External Profile/vault/manifest labels do not establish root provenance,
selected-source completeness, actual MLS execution, governing transition validity, ordinary/action
rights, historical acceptance, cross-batch idempotency, read permission or Current. Public replay,
cold accepted/case lookup, original mounted closure and mandatory control payment remain necessary.
No ARCHIVE2 support or I/O path is added. The compound scratch inventory is separate from founder
fees and SDK/AEAD/file/replay heaps; it is not a physical reservation. Ten tests remain authored
UNRUN. [Exact boundary](communication-recovery/CHAT-OWNER-PRIVATE-RECORDS.md).

## Bounded private manifest consistency (5 November; authored, unexecuted)

Each manifest DATA segment commits only its bounded new descriptors and backward original
head/manifest references. New-head/self-ID cycles and unbounded complete-history lists are
excluded. Descriptor/hash/label consistency is not existence, inner signature, historical/current
authority, selected source or durability. Ordinary records must preserve the preceding public
header, governing records change it; actual semantic checks remain separate. Mandatory private
sequence/page/journal reserves and real inner Header state-image records are required before
archive activation. Seven regressions are UNRUN. [Contract](communication-recovery/CHAT-OWNER-PRIVATE-MANIFEST.md).

## Private page encryption boundary (5 November; authored, unexecuted)

Private chat pages use a dedicated BLAKE3-derived encryption key and strict complete frame ID,
not raw snapshot db-key ciphertext or public file Cids. Expected identity/framing precede owned
ciphertext copying and AEAD. A decryptable frame is untrusted DATA: the selected manifest/root,
inner vault/group/Profile/kind, real signatures/semantics and admin read authorization remain
consumer obligations. There is no actual archive namespace, writer or whole-host resource bound.
Five regressions are authored/UNRUN. [Exact boundary](communication-recovery/CHAT-OWNER-PRIVATE-SEALED-PAGE.md).

## Bounded V2 transition mathematics, without governing authority (5 November)

The new public replay-math initializer validates typed genesis/signatures/image but does not
authenticate the caller's root trust decision. Sequential immutable candidate derivation checks
whole expected public state, exact epochs/incarnations and each admission's own header/frontier.
No raw-current-snapshot import, lifetime64 cache, implicit first-arrival winner, mutable prefix,
Review default/absence callback or positive issuer is introduced. A repeated accepted leaf may
be mathematically consistent; complete cold per-admission/action lookup remains mandatory for
protocol idempotency. Checked sequence arithmetic is not prepaid mandatory-control capacity.

Known-parent contradictory headers still need separate original pinned-root/prefix and shared
group-negative closure BEFORE body checks; missing/invalid bodies cannot erase that evidence.
Unknown parents need bounded handling, not a new cache. Actual native source/cold completeness,
durable negative/control custody, semantic dependencies and projection issuance remain closed.
The1MiB logical math invoice is separate from the founder64KiB and does not bound allocator/RSS,
crypto/SDK/cold/global heaps. All ten regressions are authored/unrun, not production evidence.

## Actual V2 founder producer observation (5 November; source only)

The new Sync producer uses actual `found` completion plus private physical identity/receiver-only
negative lifetime and exact original private scope/reservation observation. Equal restored MLS
state or signed public Profile data cannot mint/adopt it; no sender/revoker/runtime is retained by
prepared output. Absent/nonoriginal/advanced source rejection precedes actual SDK roster checks;
inventory emptiness checks are O(1) before public signing/encoding. SDK roster work/heap are outside
the private-record invoice. Source and representation checks repeat before freeze/DATA borrow.
Those are observations, not atomic
publication admission. The actual host still needs original native creation fee/commit custody,
covering archive/head/current saves, contradiction/control handling and positive issuance before
export. No such App/production path is enabled. This proves local producer provenance only;
recipient historical public replay relies on the pinned finalizer's authenticated attestation,
not independent proof of private MLS execution or global freshness. Regressions remain UNRUN.

## Catalog read ownership (5 November; authored, unexecuted)

Configured App catalog reads reserve from one caller-owned shared hardcap before buffer entry.
The non-Clone fee holds the same strong account until both source files/copies/barriers drain;
pool cloning and Store replacement cannot mint those credits. Accounting loss latches closed,
and resource refusal never means absent journal or permission to initialize Empty. This logical
resource owner grants no namespace, owner or publication authority and is no process/global/
SDK/native/UI admission claim. The current handler remains Empty-only. Five regressions are
authored/UNRUN. [Contract](communication-recovery/CHAT-CRITICAL-CATALOG-READ-POOL.md).

## Public state commitment prerequisite (5 November; authored, unexecuted)

The v2 header's state digest now has a bounded public image: canonical current slots plus the
exact prior-state/parent/body fold. Private vault ciphertext IDs and signature representatives
cannot influence it; current tip HEADER identity is derived after signing to avoid self-reference.
Data/crypto binding verifies signatures and exact roots/fields but does NOT apply an MLS/body
transition, select a known prefix/current case or create mounted/current authority. The original
private producer must observe actual MLS operations; public replay still relies on the declared
pinned finalizer trust assumption, not independent proof of private execution. Current-issuer
removal/succession is unsupported. Six regressions remain UNRUN during the compilation pause.
See [the exact grammar and missing consumers](communication-recovery/CHAT-OWNER-V2-PUBLIC-STATE.md).

## Closed covering first Add and recovery (5 November; source only)

The new closed owner host orders actual original Current admission -> canonical head -> file
barrier -> private governed install -> consuming original response/publication. An uncertain
candidate blocks new host ticks and preserves its complete exact result; a later exact request
captures its own original writer/Responder, never adopts a dead previous wait. Local retirement
or mount/writer revocation preempts positive effects. This closed no-history host does not claim
the general receive-union/governing transaction or production activation.

Cold retained gen2 recovery authenticates both fixed sources, strict original parent/full tail,
actual bounded parent group/own signer/four retained facts and stable state before promotion.
Complete byte equality is required to unlink a duplicate. Every retry re-establishes actual
file/directory barriers; malformed/foreign stages refuse and stay intact. This relies on locally
sealed ORIGINAL trusted producer provenance, not cryptographic reapplication of the encrypted
own MLS commit, a portable public transition proof, or remote finality. Same-user disk rollback
and the previously documented authentic older vault-wrapper rollback boundary are unchanged.

Private-phase fees pay provider table/payload/serialization overlap and retained parent/outcome
scratch; they do not bound arbitrary SDK typed heaps or active Server/cache lifetimes. Fee phase
reduction occurs only after private payload Drop and unique original accounting ownership; it
never grants authority. Lower reply/publication custody preserves both original cancellation
and accounting. New regressions are authored/unrun while validation is explicitly paused.
The owner-operation metadata helper recognizes only known v5/v6 formats; actual Store constructor
catalog validation precedes every mounted permit. It cannot turn an unsupported namespace into
Empty, widen exact-v4 absence/S1 recovery, or grant Saved/current/head authority from a version.

## Private client retries (5 November; authored, unexecuted)

The private canonical join retains its original invite/KP/request and immutable secret source.
Only bounded, fully framed, pinned-signature replies reach a separately restored candidate; a
signed-invalid Welcome/routing/policy cannot consume the original keys. Real selected-KP/group/
policy checks still mint completion, with original mounted capture and later covering save gates.
No decoded source can construct Prepared/fresh custody, and another Store's fee cannot pay for
the source. This is in-process recovery only, with no durable journal or new-mount recovery issuer.
ONE typed transport and its consumed event prefix survive future cancellation; no new transport
can inherit that prefix by PeerId. Final raw provider postflight bounds retained output; sixteen-
event yields let timeout/cancellation poll under a flood. SDK transient heaps/work and lower
transport backing still require separate admission before activation. Twelve regressions are
authored/UNRUN. [Boundary](communication-recovery/CHAT-RETAINED-DIRECT-JOIN.md).

## Critical namespace fence prerequisite (5 November; authored, unexecuted)

Vault v6 binds its distinct KDF domain to a mandatory sealed critical catalog. The mounted host
authenticates BOTH fixed current/stage sources before old inventory cleanup; this implementation
accepts generation1/count0 only. Unknown/nonempty or malformed metadata cannot be ignored or
discarded, and an orphan catalog cannot trigger a new DEK. Supported consuming activation keeps
all older lineage/owner state; missing inventories refuse. This supports no join/archive records
and grants no fresh or historical authority. Authentic old-wrapper-alone/component catalog replay
is not prevented by external monotonic storage. Fixed requested buffer limits are not whole SDK
or process heap admission. Seventeen regressions are authored/UNRUN under the compilation pause.
See [the exact v6 boundary](communication-recovery/CHAT-CRITICAL-NAMESPACE-CATALOG-V6.md).

## Default-closed current chat effects (5 November; validation paused)

Historical Valid/ordinary rights are not current projection authority. The guarded ledger requires
an opaque exact action/context/original-view token; provisional effects also observe their original
admission lifetime. Closing A1 cannot renew it through A2 labels, while Proven A2 support survives
an unrelated A1 close after old publications drain. Scope cancellation/Drop never waits on its own
reader; explicit nonblocking completion cannot acknowledge drain ahead of an admitted callback.
Nested replacement views share the original barrier and remain pending until earlier replies end.
The same rule now covers one original group-wide lifetime across channels. Its O(1) negative
cancellation and actual group barrier precede each channel barrier; both are retained through
admitted publication and positive token/capsule mutation. A group-label match or fresh domain
cannot renew an old original lease. Capsule preflight freezes the complete effect, then rechecks
original liveness/revision before admission. A cancellation AFTER admission cannot change a
precomputed Delete remint into an empty capsule. Close completion waits for that mutation.

Each previously eligible Proven Delete keeps separate exact negative custody even if its Create
was still Provisional and no replica rendered it. Missing current proof suppresses body text;
runtime custody is not an accepted tombstone or a replica-local grandfathered branch. Clearing it
requires an opaque complete-current closure for the exact capsule and view. No production issuer,
critical durable negative journal or active native/UI gate exists yet. Raw semantic snapshots are
unchanged and restore guarded projection closed. Forty-two authored regressions remain unexecuted;
shared control/output memory and complete governing-inventory/native admission are separate gates.

## Historical package labels (5 November; inactive consumer prerequisite)

Raw historical KP extraction authenticates nothing and cannot construct a runnable/validated KP.
Only the independently pinned owner's original accepted reference/full subject/typed credential
and complete retained request/result chain may authenticate those labels. A changed KP signature
changes its exact SDK reference; no new admission may use this helper. Existing new-admission
signature/lifetime policy remains unchanged. The actual current OpenMLS 0.9.2 ordinary parser uses
wall time, so it must not be mistaken for time-independent accepted-result verification. The
[bounded data-only contract](communication-recovery/CHAT-OWNER-HISTORICAL-KP-DATA.md) preserves the
open whole-SDK heap and covering-consumer/physical-expiry acceptance limits.
## Stored SDK read error boundary (5 November; validation paused)

The local pinned MemoryStorage patch returns the existing serialization error for malformed
present typed/list JSON and for a queued-proposal reference without its companion row. Authentic
sealed source is still saved input, not evidence that every nested SDK shape is usable. A bad
read must refuse without a panic or silent omission; valid legacy encoding and missing optional
row behavior are preserved. No catch-unwind or allocation-limit claim follows from this change.
Generic typed JSON, secret-tree/ratchet and pending-commit heap/work admission remain separate
open Chat V2 gates. Three actual-restore regressions are authored and have not executed.

## Inactive exact first-owner stage recovery (5 November; validation paused)

An authenticated stage is still untrusted saved evidence, not fresh provenance or runtime custody.
The S1 fallback accepts only the actual mounted v4 namespace, canonical absence, exact independent
Fresh+Initializing lineage and captured immutable root. The closed decoder/actual local credential
and original pinned chain must pass before stage promotion or Current inventory. All fixed-name
I/O stays under original admission -> head; same pending metadata plus complete plaintext preserves
uncertain writes. Actual file/root/parent and Current covering barriers precede the sole new writer.
Negative revocation is checked at the actual move edge, and durable retirement waits behind an
already admitted saver. Same-vault reopening cannot renew old observers. Canonical presence blocks
stage fallback even when canonical parsing fails; foreign/unknown/v5 source is preserved/refused.

This is local state recovery only. A missing local stage does not establish that a remote owner
never performed an Add, and local reservation closure is not MLS removal or permission to remint
an invite. Genuine owner save-before-Welcome, original private join/KP custody, complete SDK heap
bounds, automatic native host admission and physical failure tests remain separate open gates.
The seventeen App-stage regressions are authored, not executed; actual-diff review is not runtime
evidence. See [the contract](communication-recovery/CHAT-OWNER-STAGED-INITIALIZATION-RECOVERY.md).
## Canonical owner checkpoint custody (5 November; inactive)

Numeric aliases and authenticated raw tails cannot create a fresh owner context. Private founding
and the destination member's actual selected-KP completion remain coupled to their original mounted
Store/admission. Immutable group/root pins, actual covering file+directory barriers, saved-head CAS
and original writer custody precede any ready transfer. A renamed but unsynced candidate retains
its whole exact uncertainty; it cannot be called absent, replaced by an older alias snapshot or
released as successful publication. A downloaded self-signed Profile cannot select its own root.

Source-absent Fresh Initializing recovery is strictly negative: it observes and rechecks the exact
original row, registered head and both canonical/staged paths under the real lock order. It retains
all source bytes and non-evicting lineage. A later Current or replacement mount refuses. A private
creator not yet registered may lose this race and must fail its post-pool observer check. Stage-only
repair is now limited to the exact v4 first-stage path above. Native automatic startup is
unfinished; missing bytes never prove complete empty history.

The bounded provider paths admit actual table backing and copied/retained byte buffers, preserving
the legacy format and strict restored-device/group check. They do not bound all SDK typed-deserialize
heap expansion, and transient canonical fees do not pay an active Server forever. Those remain
activation gates. Critical vault v5 and its fixed sealed activation intent are now implemented,
but uncompiled/unexecuted. The consuming upgrade prepares mandatory existing inventories before
the intent, then durably rewraps the same DEK. Cold open authenticates and repairs supported intent
before older stage cleaners. V5 without intent refuses; retained current/staged intent without a
vault refuses before new-DEK creation. Corrupt/nonfile artifacts also refuse. A genuine fresh
installation with neither vault nor intent still follows the ordinary creation path.
This fences ordinary older readers, not component rollback: replaying an authentic old wrapper
ALONE can reveal the preserved DEK to an old binary which ignores the new marker. Preventing that
requires an external monotonic anchor or a separately agreed full rekey. Unknown root-pin stages
remain preserved/refused, and v5 source-absent negative retirement stays closed until the actual
operation-journal absence fence exists. [Exact contract](communication-recovery/CHAT-OWNER-OPERATIONS-VAULT-V5.md).
The current v4 checkpoint and finite owner-fact profile must not enable long-lived production V2.
Owner-side covering membership, signed public root distribution, scalable history, decisions and
the active host remain separate unfinished boundaries. Current focused evidence is in HANDOVER;
none of these newly integrated checkpoint tests has executed during the compilation pause.

## Queued unlock versus a newer lock (30 October)

Tauri schedules async command futures, so a dispatched older unlock may first run after a newer
lock completes. Sampling the native generation inside that old task would adopt the cancellation
instead of being invalidated by it. Native unlock now requires the exact canonical generation
returned by the caller's actual completed native lock barrier. It compares that supplied value on
its first poll, before awaits/authentication/KDF, and keeps the same expected generation through all
finalization checks. A later lock therefore refuses the old authentication in either first-poll
order. The generation is correlation metadata, never an authentication capability; the original
passphrase, mount serialization, voice ownership and final commit checks remain mandatory.

Each frontend authentication first joins existing snapshot custody, then obtains one fresh native
lock barrier with a null snapshot. This prevents a surviving failed/deferred window close from leaving a stale
cached generation that rejects the next legitimate unlock. It never resets a newer pending
JavaScript snapshot merely because an older native close has completed. Rejected bridge results
retain JavaScript custody; fulfilled valid snapshots remain native-owned across wrong secrets and
cancellation until their exact bytes save successfully.

The focused regressions hold the actual shared production authentication future entirely unpolled,
complete a newer real lock, then verify immediate refusal for cold and mounted states. Real Store
mounted success/wrong-secret and controlled cold Store-open/finalization tests cover the other
ordering. They do not construct a Wry window or claim full WebView/reload/sweep execution. Production
cold restore still uses the unchanged real AppHandle continuation under the same held mount guard.

## Critical recovery-copy compatibility (30 October)

Old UI readers could seal Send payloads they later silently dropped, while invalid mutation
payloads could instead block the whole load. Recovery retains known original identities/payloads
within existing bounded sealed storage; it does not turn malformed input into authoring authority.
Native-invalid originals cannot enter positive or Stop IPC, and moving them to saved copies is
not evidence of native rejection, nonacceptance or a durable Stop.

The expanded retained Send grammar requires critical envelopev3. Existing v2 readers acceptv2
and can silently discard those copies, so retaining them under merely stickyv2 would be unsafe.
Older native/frontends must refusev3 rather than rewrite its contents. A real coveringv3 save,
including on every already-v3 hydration after possible post-rename failure, precedes UI readiness.
Normal later saves retain the higher version. This is local persistence compatibility; it neither
activates typed chat nor changes membership, signatures, network admission or native mutation limits.
The downgrade guarantee covers a fresh older reader and this frontend's ordered, monotone saves.
Native still accepts supported lower envelopes: it does not persist an independent monotone version
floor. A development-only mixed-bundle hot reload with an already admitted old writer is outside
that guarantee; packaged application updates restart native rather than overlap old/new bundles.

## Privileged retained-original history boundary (5 November; partial ledger)

Restored SignedOp presence is not proof of valid signature, containing document scope or historical
membership. The observer preserves malformed and foreign-scope originals for inspection. A bounded
valid legacy signature attributes the exact envelope; v1 does not sign the MLS group or epoch.
Historical Automerge actor names and today's mutable author/roster fields cannot upgrade it.

Read-only decoding is an untrusted-input boundary even when ordinary ingestion has other checks.
The raw observer refuses compressed chunks and excess raw/expanded work before Automerge parsing,
and checks actor-table references before its expanded conversion (which assumes valid references).
It explicitly validates the chunk checksum, which the pinned standalone Change parser does not.
These are observer safeguards, not relaxed ingestion or authority rules. Oversized originals remain
chunk-readable; their unavailable decode/verification status must never become positive evidence.
The integrated native read path uses the main-window ACL plus synchronous original UI/registry
capture before scheduling. Actual Actor current locally verified owner/admin checks precede cursor
or detail metadata. Independent account, registry-entry and pane cancellation is irreversible;
final plaintext reply publication checks the original UI commit and exact current Actor/row. Lock
cannot finish ahead of an already-admitted synchronous reply, and a lock/unlock cycle cannot adopt
old queued reads. Native cached observers do not retain Actor senders after row removal. This does
not solve global role freshness under partition: current local policy remains the R7 boundary.

This history view never resolves a friendly name by short fingerprint alone, including valid signatures from
a different complete identity with a colliding prefix. Invalid/unverified claims are labelled as
such. Legacy signatures do not prove group/epoch membership, and valid current roster entries do
not retroactively prove historical authorship. Exact original bytes remain distinguishable from
bounded decoded projection; unsupported input does not become verified evidence. Returned strings
are rendered as inert text, and server/session/role retirement clears the mounted reader's copies.

The current reader inventories retained signed originals only and always reports incomplete ledger
coverage. Applied unsigned/unattributed graph changes, orphan queues, typed actions and historical
owner facts/decisions are not silently classified absent. Logical read/metadata/response quotas and
finite prefix work prevent whole-history cloning; they do not claim a hard bound on opaque Tauri,
SDK or JavaScript runtime heaps. Focused real native lifecycle/ACL-dispatch and frontend tests passed;
complete continuation gates and the corrected browser scenario are deferred while compilation is
paused by the user. Current evidence and limits are recorded in HANDOVER.

## Dormant owner-attested ordinary basis verifier (30 October; validation pending)

The owner-fact checkpoint has a stateless verifier from an explicit host-configured expected
(group, full founder key, ProfileCID) and original signed Profile/Admission/RealmGrant/Basis facts
into ordinary semantic authority. The expectation constructor authenticates no provenance: the
future active adapter must obtain it only from the immutable mounted pin, and the staged second
member uses the actual-founder trusted handoff captured before join. Self-signed downloaded facts,
snapshot metadata and the current roster cannot choose their own root. Every direct covered basis
needs its independent exact admission/grant/basis chain under that same expected root/realm; a
signed list alone grants no unchecked coverage and no recursive expansion occurs.

This remains the conditional truthful non-equivocating owner attestation model, not public replay
of private MLS membership or a physical clock. It establishes neither exact-action acceptance nor
late-action approval, present office, publication or persistence. A historical A1 semantic witness
can remain valid after removal while that exact action is Held; A2 rejoin cannot reuse its grant.
Cross-author Delete still needs its separate exact approval. Active pin/archive/canonical owner
candidate and admission-aware projection adapters remain absent and production stays inactive.
The new stateless/actual-key tests are authored, not executed by the implementing/review agents.

## Dormant managed local lifetime boundary (29 October; host activation open)

The isolated stable-scope foundation distinguishes local admission custody from historical MLS
authority. A tail-bearing restore has metadata but no live publication observer. A managed host
must classify even a captured no-tail legacy snapshot before any owner run; tail absence is not
fresh admission evidence. Independent vault lineage, original mounted-store lifetime and an exact
active own leaf must all match before positive use. The desktop activation, original pre-await
capture coupling, metadata repair and durable Leave/offline-restore wiring remain open gates.

Queued managed chat carries its original observer to driver admission, with no generic publish
fallback. Actual local removal revokes it even if the synchronous transition unwinds. An already
admitted transport attempt may still retain its original bytes/cache; revocation cannot recall it.
Legacy publication migration associates only accepted, unstopped, unambiguous exact receipts;
it never upgrades unaccepted intents or manufactures a lost historical operation.

The independent admission fence prevents old-scope revival, not all snapshot rollback within a
still-Current admission. A captured current snapshot can omit a later live-Actor Stop/receipt
unless those facts or latest snapshot freshness are independently anchored. Rolling back all
authorizing records with the same DEK is also undetectable without an external monotonic anchor.
Neither limitation is claimed solved by this dormant foundation.

## Inactive exact moderation decision boundary (29 October; validation pending)

An ordinary historical grant is not a reusable permission to delete another signer's typed Create.
The inactive core now requires a separate exact positive approval bound to the complete semantic
Delete ID, Create, realm, full signer, basis and grant, alongside ordinary SELF_DELETE and causal
coverage. Missing approval remains pending; bad signatures, issuer pins and binding mismatches
cannot poison a later good proof or withdraw an accepted tombstone. Equivalent positive proofs
normalize to one fixed per-entry value, with no unknown-action cache. External governance must
resolve conflicts before creating an opaque approval; denial/revocation/quarantine policy is absent.
Snapshots never manufacture this permission and require explicit approval resupply after restart.
These are library/fixture boundaries only: production issuance, durable archive, live dispatch and
activation remain absent, and legacy R6 is unchanged.


## Typed chat witness boundary (29 October; inactive)

The separate `replication::chat` core verifies signatures before duplicate admission
and scopes typed actions to a deterministic realm, full signer and exact Create target.
Its opaque historical witness cannot be decoded from wire or a snapshot. Restore binds
each witness to one action; missing proof remains pending. Malformed snapshot counts
are checked before allocation. These are library boundaries, not a completed native
membership or moderation proof: historical certificate durability, revocation/succession
policy, migration and live dispatch remain absent. Legacy R6 is unchanged. Retaining
deleted contents does not cryptographically restrict their visibility to moderators.
[Evidence and unresolved boundaries](communication-recovery/CHAT-TYPED-CORE.md).

## Local mutation durability boundary (29 October; validation in progress)

A vault-level retired retry fence is an explicit historical-unknown terminal, never evidence that a
removed request did or did not commit. It uses the same complete native request binding and global
65,536-row/16 MiB plaintext limits, with no eviction. Store decode/authentication failures refuse all
positive admission and fenced restore. Unknown numeric IDs use one global serializer rather than
allocating per-id lock entries. A restored Actor retains that same serializer from fence read/apply
through registry installation or confirmed teardown; it cannot publish before a new orphan Stop
could race an unregistered incarnation. Applying a fence changes only exact matching saved/private
receipts and preserves their signed history. Context mismatch alone is not retirement evidence.


Desktop durable local edit/delete binds MLS group/channel, winning message id, containing list and
exact map object using canonical `(actor bytes, operation counter)` identities. Mutable text and
edited fields do not invalidate an original preparation. Duplicate/id-less/substituted targets
refuse. Where original signed creator evidence exists, scope/signature/range/full signer must agree;
modern missing or contradictory proof refuses, while genuinely unavailable legacy evidence remains
the documented honest-client boundary. A legacy v1 creator signature does not establish historical
MLS membership/group authority. This slice does **not** solve R6 or migrate raw chat history.

A post-rename parent-sync failure is possible installed history, including a possible stopped token.
It cannot be overwritten by an ordinary rollback snapshot, cleared by epoch change/lock, or turned
into a new operation. Exact-token negative repair merges the original operation into the latest live
receive graph and saves before installation. Stop never retracts already saved history and a no-op
receipt records a sampled local decision, not a promise that concurrent edits preserve displayed text.

## Admitted Slot draft (29 October; uncompiled, OFF)

Separate typed routes, original NativeActive/key/UI fences and sealed Actor
control are intended to prevent old-profile adoption and registration remint.
Entered uncertainty never becomes unstarted merely because Work returned.
Known candidates/payments survive local Busy; actual negative owner destruction
precedes slot reuse. These new native guards and lifecycle tests are unrun and
require adversarial review; Reserved is inert and no operational grant/Ready/RTC
consumer exists. [Draft scope and evidence](communication-recovery/VOICE-ADMITTED-SLOT.md).

## Admitted native reservation (29 October; inactive)

Admitted claims are a separate opaque family, sharing only the real allocator's
scalar stamp/final-return mechanism. Equal labels or copied RowId bytes cannot
create an Existing Row or claim. Actual owner/phase fees and retained identity
allocation precede final stamp reuse; End invalidates authority without refunding
still-held claims. No NativeActive or agreement is inferred from lease liveness.
The complete guard and pending execution boundary are recorded in
[the scoped contract](communication-recovery/VOICE-ADMITTED-NATIVE-PARENT.md).

## Control7 observation boundary (29 October; focused draft, OFF)

FreshPeer/helper ACKs cannot infer support. A Source Lower retains the exact live
query and selected signed helper observation; q2/End/epoch/reconnect closes stale
effects without refunding actual custody. Every original retains fresh affine8KiB
payment, with const coupling to aggregate lifetime64/group256/process. Shared
service/requester/issuer/Forward/route limits constrain duplicates and floods.
Native approved driver lifetime callbacks remain trusted and pure; arbitrary
reentrant custom transport authorities are outside this seam's guarantee. Twelve
focused cases/new-family graphs pass, including actual B→D/epoch refusal. The
inherited Group/Resources backing and escaping-ledger gap now has a focused
correction: strict same-payer wrappers outlive actual sponsored allocations,
Runtime installs ordered map retirement before revocation callbacks, and all
three empty-counter removals free/shrink backing under the pool fence. The full
3750/4096 invoice includes pinned H8 tombstone growth/shrink overlap. Strict lint
and full integration remain pending; this is a declared application graph, not
an allocator trace or proof of every generic Resources caller's sponsorship.
[Enforcement trace and unfinished security/operational gates](communication-recovery/VOICE-CONTROL-QUERY-SUPPORT.md).

## Route metadata tail custody (29 October; focused passes)

Raw Weak registry entries could retain RouteGate allocation after its internal payer
returned; zero strong count can race an unfinished destructor. Strong registry rows
with no escaping Weak now detach only at sole ownership, destroy Arc before outside
original payer and keep fixed backing independently paid. Early pruning avoids
stranding Crypto lanes on idle unjoined Roots; quiet collection covers cross-Root
process pressure. Outside prepared/driver owners destroy authority before original
payer after registry/Root retirement, including ordinary refused replies. Exact route/member/connection
gates and all bounds remain enforced. The new4KiB first-attachment graph and actual
destruction/rollover regressions pass focused execution. Complete suites and strict
lint remain pending; no V2 activation claim.
See [the scoped custody trace](communication-recovery/VOICE-ROUTE-REGISTRY-CUSTODY.md).
## Admitted neutral capacity (29 October; inactive)

The separate preparation requires the actual selected NativeActive Root residence,
original grant/lease/watch parent, current actor/epoch and original resource/pool/key
identity. Native phase closure is checked independently of the live bit. One paid
pool set belongs to Presence; escaped registrations/preclaims carry its SAME outside
payment. The preclaim destroys capacity before its observer/pool payer. Epoch/End
invalidates currency without refunding actual outstanding custody. Existing role
consumers refuse Neutral before decomposition. This does not enforce canonical
native generation, bilateral admission, RoundGate or operational RTC; those remain
unimplemented consumers. [Scope and measured evidence](communication-recovery/VOICE-NEUTRAL-ADMISSION.md).

## Original admitted key publication (29 October; inactive call path)

The native admitted commands require the original selected Root residence,
issuer-sealed admitted call profile, current UI generation and exact native
executor/permit/join. Public P-256 point validation precedes native tuple freezing.
Final publication is ordered against lock through the original UI commit guard;
the canonical paid task, not its invoke observer, holds that guard through actual
Actor work. Lock/unlock cannot revive earlier-generation positive authority.

Callback loss is uncertainty. Accepted and rejected results remain in the original
paid cell until explicit acknowledgement, actual task return and SDK settlement.
Typed `closed` is not a known Root rejection. `not-started` requires the retained
closed generation and proof that its publication never began; absence is not proof.
Known historical acceptance may survive End/lock but cannot authorize new work.
Task, Actor argument, Root residence and SDK return remain independent obligations.

The browser retains one original nonextractable key and retries the same native
identity. Its distinct handle cannot enter Existing KDF/channel factories; adapter
branding is not isolation from hostile JavaScript in the same realm. Inventory
guards cover application-owned logical graphs, not opaque SDK, allocator or
framework copies. V2 remains OFF; agreement, admitted KDF, Ready, SDP/RTC, relay and
physical acceptance remain separate unfinished boundaries. See the
[native](communication-recovery/VOICE-ADMITTED-KEY.md) and
[browser](communication-recovery/VOICE-ADMITTED-BROWSER-KEY.md) contracts.

## Admitted presence boundary (29 October; inactive draft)

The discovery-only admitted owner requires the SAME Root residence, current
NativeActive original and immutable first native join/key. Historical publication
receipts and shared FreshPeer liveness confer no remote profile support or round/RTC
authority. Existing packet factories remain rejecting. Ingress pins original watcher
recipients; replacement cannot adopt stale work. Dedicated admitted Ann/Proof Source
publication and lower flights check NativeActive independently of `live`, including
the first negative-store interval. Funding is external to Presence/proof Boxes and
survives actual deallocation. Ten corrected focused cases pass with the complete
8264/9216-byte presence guard and preallocation checks retained. Complete integration
validation remains pending. Operational agreement/consume/Ready/RTC/relay
are separate gates. See
[the scoped contract](communication-recovery/VOICE-ADMITTED-PRESENCE.md).

## Inactive admitted call selection and actual return (29 October)

An admitted profile belongs to the actual Root-issued child before any grant escapes;
renderer metadata cannot upgrade a healthy Existing join. Original Root instance, resources,
scope, grant, selected native owner and still-held UI generation/commit identity fence the
final selection. Epoch changes invalidate admitted children before deferred notifications.
Legacy and Existing endpoint writers cannot use the new profile during its keyless interval.

Queue acceptance, callback completion, weak absence and logical closure do not certify
argument return. Native canonical history keeps the same Work/outcome and payer. The outer
runner frees its execution Box before the shared exact stamped return; per-retry stamp
allocations cannot accumulate behind paused old destructors. Index backing frees before
its last payer, including revocation unwind. Explicit ACK remains independent of cleanup.
The earlier activation-only fee was 18 KiB; integrated deferred-owner custody now
requires 19 KiB within unchanged resource ceilings. This inventory covers
application-owned graphs, not allocator/RSS or synchronous empty Tokio-cell collection.
Normal old-family mailbox retirement joins pre-close permits; their abort/panic path is
still outside this correction. These private interfaces grant no live V2/RTC authority.
See [the scoped evidence](communication-recovery/VOICE-CALL-ACTIVATION.md).

## Normal terminal mailbox custody (29 October; focused checks pass)

Closing/dropping a Tokio bounded Receiver does not invalidate an already-held Permit's
unconditional send. With another Sender alive, dropping the Receiver can strand that late
command and its original Work/payment after task return. Normal terminal cleanup retains
the closed Receiver through event delivery, then negatively drains until `recv` returns
None, which joins pre-close permits. Root retirement stays before the event wait; late
commands are destroyed outside guards and never dispatched. Stop ACK/Closed are not actual
return certificates. Event backpressure or a stuck trusted producer can still delay task
retirement; no timeout refunds custody. Explicit task abort, unwind and panic-derived early
returns remain outside this normal-completion fix. See
[the scope and regressions](communication-recovery/ACTOR-MAILBOX-RETIREMENT.md).

## Individual media Close before first native fetch (29 October; inactive)

A live shared Session is not currentness for each retained peer. Positive media requests
snapshot the exact paid peer/driver before queueing; existing framing checks repeat that
registry/negative-state fence after reentrant owner callbacks and asynchronous boundaries,
including immediately before first fetch. Individual Close does not abort a sibling's
controller. Queued refusal spends no nonce; encryption already entered retains its spent
counter. Original negative recovery joins uncertain work and remains available after Close.
No native permission, retry grant, security limit or deadline changes. Broker ABI51 requires
reload for older classes while preserving their original ledger/cleanup; an HMR module
must not silently reuse the unfenced implementation. See
[the scoped evidence and remaining limits](communication-recovery/VOICE-MEDIA-PEER-FENCE.md).
This is an inactive handoff correction, not proof of operational V2 or audible media.

## Inactive admitted wire syntax (29 October; no authority consumer)

The new private codec checks exact signed bytes and bounded closed syntax, including
one positive signed Availability nested in a Request. It cannot recursively parse a
Request as a capability. Unknown terminal observation has no recorded result identity;
a Recorded digest binds immutable context and excludes current observed state and
wrapper time. These are syntax/hash properties, not current membership, query ownership,
replay protection, native committed-round admission or proof that a historical state is
current. Transcript point checks establish shape/reference only; actual original-key
ownership and on-curve import remain mandatory. No new production signing, routing or
profile activation exists. [The codec note](communication-recovery/VOICE-ADMITTED-WIRE-CODEC.md)
records draft wire allocations and outstanding operational/inventory gates. V2 remains OFF.

## Native row reservation and local browser policy (28 October; inactive)

The actual native parent claim adds no protocol permission. It binds one existing ledger
position/serial and original fees to the exact Ledger/selection/physical Session/generation.
Allocators cannot reuse its stamp until actual preparation and payment destruction.
Slot cancellation/reclamation must join it alongside Root capacity; no dummy selector or
Row makes unagreed work executable. Older version11 native responses did not reserve it;
future signed admission requires explicit support and role/agreement enforcement.

Browser ABI50 chooses a validated immutable local buffer budget before construction.
Default512KiB/group and selectable256-1024KiB remain below the unchanged2MiB aggregate;
individual jobs stay at256KiB and protocol/execution limits are independent. Changing
requested policy cannot replace a retained broker or erase unresolved work. Cleanup of
the original stays available. This policy measures application-owned buffers, not total
WebView/SDK/OS RAM. Incoming peer fields never select this policy. Settings UI/persistence
and live resizing are not implemented; future settings must use the local policy seam.

Byte-refusal diagnostics copy only bounded scalars under the SAME deciding pool mutex.
They retain no work/pool/group identifier and publish after unlocking. Native test
observations retain original parent/physical request identity; later stages cannot turn
old evidence into a current admission, return or refund. The Linux pressure source is
still unestablished; diagnostic evidence alone does not resolve it. V2 remains OFF.

## Local capacity observation draft (28 October; inactive)

Authenticated operation30/version11 is a strict Session-level Control grammar selected
before counter/RowId admission. It cannot select peers, roles, profiles, deadlines or action
identities. Every form requires the already-pinned mode; Register also requires original
setup ACK. Observe is noncreating and does not nudge Root factories. Root registration and
native capacity are never inferred from a successful mode29 reply or an empty snapshot.

Reply generation echo and canonical ordinal are separate: an old caller receives Superseded
instead of a successor's Reserved. Return certificates require the exact original Session,
cancellation fence and actual owned return/collection barriers. Native Closed is not browser
SDK/IO drainage. Root public incarnation is not the private physical Session nonce. Missing
negative incarnation cannot clear a remembered identity or authorize a replacement mint.

Ordinary cancellation at Pending->Actor acceptance now carries a distinct proven-unstarted
disposition. Generic Stopped remains terminal; whole-mode/End closure still overrides it.
This preserves a live original registration without refunding ambiguous entered work.

The browser decoder captures expected primitives once and reads intrinsic fixed buffer
metadata/numeric offsets. Caller getters, subarray, iterators or species cannot substitute
the authenticated body or expand a32-byte incarnation into an unbounded retained string.
The paired browser draft prepays its independent8KiB coordinator before constructor or
subscription callbacks. Immutable constructor mode prevents an old pilot producer sharing
the admission channel. A paired preclaim cannot be converted by pilot actions/lifecycle.
Local retirement detaches its public cell without refunding native ambiguity. The private
negative continuation uses the SAME channel/keys/ordinal and remains independent of the
status/End driver that waits for its drainage. No native certificate alone proves actual
browser SDK/IO/task/cell/subscription return. Register repeats exact owner/claim/ordinal
checks after SDK/Clock callbacks and before first fetch; negative cleanup alone may ignore
retired owner currency. These draft observations grant no signed Ready, native ledger
reservation, bilateral round, SDK/RTC or media authority. Production V2 remains OFF.

Admission cadence and physical IO deadlines retain the same known or unknown registration
through cancel failure or schedule-then-throw. Actual timer/callback return precedes frame
refund; late canceled callbacks retain only a detached capsule. Inline or invalid Clock
callbacks cannot certify elapsed cadence or spin the outer native polling loop. Clock
faults fence positive admission, including before ACK without a preclaim. After one bounded
negative attempt they require explicit availability, preserving original debt meanwhile.

## Native admission custody draft (28 October; inactive)

Canonical Slot admission coalesces the exact invocation in the original physical Row.
Only an exact never-entered Actor refusal permits a new factory attempt; lost observers,
entered unwind and staged outcomes never prove absence. A failed local attachment retains
the SAME HIGH candidate. Final publication checks the actual UI mutex, mounted Store and
resumable state, server instance, selected owner, registration and current generation.
No Root callback/Clock/factory or heavy destructor runs under that final native fence.

Actual retirement and actual resource return are separate. Reclamation destroys original
owners outside guards before clearing its marker. Pending work keeps authenticated Control
open after first effects close. Unexpected task destruction transfers the SAME native
position to its Row, which retains the original independent payment. Exclusive terminal
recovery cannot enqueue Root or publish capacity; service shutdown actively drains it before
physical idle. This prevents pressure-dependent replacement tasks and premature collection.

The draft has no browser capacity protocol, ledger preclaim or bilateral round. Capacity
does not establish peer orientation, signed Ready, SDP/RTC or media permission. V2 is OFF.

## Sticky local voice mode selection (28 October; inactive V2)

Authenticated Session-level Control29/version10 selects only a restrictive mode. First
selection requires outstanding setup ACK, while every pilot factory's final fence requires
ACK completed. ACK is monotone and selection is sticky under the SAME bootstrap State
mutex, so releasing that mutex cannot allow both a positive pilot check and later first pin.
Cancel-before-Register installs the same negative mode fence; late ACK cannot start pilot.
Observe is noncreating. Invalid/skipped/MAX ordinals refuse before any floor mutation.

Exact Session/class/length checks precede physical counter admission; malformed encrypted
plaintext cannot choose a legacy decoder or refund already reserved nonces. Cleanup/history
remains separately available after End. The fixed existing Row/Control inventories include
the new inline mode and synchronous handler. The mode reply contains no Root registration,
native capacity, Ready, bilateral agreement or RTC permission. Canonical Slot/worker and
browser/native cancellation pairing are still unimplemented; production V2 stays OFF.

## Actor admission staging draft (28 October; not activated)

The fixed RPC payer is opaque, exact-pool/scope checked and independent of registration
and native worker payments. Root returns the actual registration even under HIGH pressure
so capacity retry cannot refresh its public incarnation. Actor removes the consuming
publisher before Root entry: only a still-unused queued publisher proves never-entered
destruction. Entered unwind or unstaged result remains uncertain. Accepted Work is passed
to native before enqueue; queued-drop refusal retains that same retirement witness.
Actual callback retirement is not output collection or publication absence. No native
canonical Slot/Session/generation authority or readiness is implemented by this draft.
Concrete native graph inventories, integration barriers and full verification remain
pending. Byte/group/process ceilings and production V2 activation remain unchanged.

## Root admission registration (28 October; draft capacity-only leaf)

The new original registration binds actual Actor/local identity, scope, join/key,
call/watch allocations, immutable epoch observation and original Resources/action
pool. Current packet pools are reborrowed at HIGH reservation. Preparation samples
Root RNG outside native/Group/Policy guards and repeats current membership/gates
after allocation; failed owners drop outside the borrowed final fence.

The public incarnation is independently random, not a private native Session hash.
Opaque paid observers cannot manufacture registration. A cancellation floor only
denies uncommitted capacity: it neither returns an outstanding owner nor ends sibling
media. Registration owner Drop closes its own gate; the paired plain payment survives
actual core body destruction/deallocation. Call/epoch revocation remains independent.

These trusted Rust APIs do not implement the canonical native Session/generation
admission fence. Native must validate exact ordinal/allocation before invoking the
negative floor and must coalesce registration before Actor work. No signed grant,
LOW/HIGH agreement, native-row permission or protocol effect is exposed. The proposed
independent3KiB payment follows the initial guard's2,168B measurement/refusal of2KiB.
Corrected focused tests and read-only re-review pass; full suites remain pending. No live security or
availability guarantee follows. Wire formats and production V2 activation are unchanged.
## Inert browser admission capacity (28 October; inactive)

The original selected key/channel/negotiation may preclaim the SAME ordinary intake
envelope and group/row positions before native admission. Public handles expose no
capacity counters or effect operations; exact broker lookup and current allocation
checks precede transfer. Waiting creates no deadline, signed readiness, native row or
SDK work. Cancellation denies future conversion but returns no entered dispatch early.
Conversion preserves payment through both the old dispatch and new subscription tail;
reentrant End finds the published Intake and waits for the original conversion return.
Old listeners/handles are detached rather than redirected at the new Intake. Existing
caps are unchanged. This browser bookkeeping does not authorize a native Session/ordinal,
HIGH/LOW orientation, bilateral round, packet, media or relay. Broker47 refuses older
retained broker versions at the same window symbol. Production V2 remains OFF.

## V2 progression custody before bilateral admission (28 October; candidate)

The group progression gate follows an affine claim shared only by genuine original and
successor capacity owners. Removing a weak lookup, closing a plan, timeout or strong-zero
cannot admit a replacement while actual work/preparation remains. Its internal address is
an opaque registry identity, never network authority. A losing candidate remains unarmed:
allocator address reuse before the old final publisher clears cannot release that old slot.
The last private Arc is deallocated before publication; an outer plain credit stays paid
through publication and through each enclosing graph's destruction. No strong backedge from
Resources or payment into the work graph exists.

Inert reservation creates no protocol/time/effect authority. Consume requires the current
native Resources/action/packet owners as well as group/role/live Binding; a replaced join's
same-valued labels are insufficient. Slots are compared without an allocation/refund probe,
and original deadlines/allowances do not renew. Root2KiB is paid before packet wrappers and
retained through all its capacity objects. Ready4KiB pays the inert Box and claim until their
actual return. Existing ceilings remain; busy execution can still refuse conservatively.

Focused tests cover concurrency, equal-stamp refusal, old/successor return orders, full
ordinary pressure, foreign pools/role/group, exact position restoration, actual destruction
barriers and decomposition unwind. This does not authorize bilateral admission or establish
fair multi-peer progress. Signed incarnation/generation agreement, native registration,
failed-round collection/replay floors, live audio/relay and activation remain open.

## Native settings versus Lock and Leave (28 October; candidate)

Cache-limit and saved-file metadata commands carry the UI generation captured before
their first authorization await. They also capture the original server incarnation;
the cache command checks the exact actor identity at its synchronous sealed write.
A numeric server ID alone never authorizes a queued command against a replacement.

Mutations retain UI commit while taking Store then Servers, with a pure atomic
generation check after those waits. Lock registers its new generation before waiting
for commit, so a queued write cannot pass through an ordinary lock/unlock cycle.
UI commit also orders Leave's row removal and sealed-record deletion. Removal cannot
be followed by a stale `.storage` rewrite: a queued setter finds its original row gone.
The cache setter must not retain the actor snapshot persistence mutex while awaiting
UI commit. Registration owns UI while persisting a newly visible row; the opposite
order would deadlock both commands. The actual registration-shaped regression pins it.

After cache-setting admission, a retained worker owns serialization and
UI commit through the actual actor reply, independently of the IPC waiter. This is
required because dropping an actor reply receiver does not cancel its queued command.
Store and Servers are released before waiting for that reply: the actor's bounded
event consumer can need both. Registration's cache-setting adoption does not take
the setter serialization lock; it already owns UI commit and must not invert the order.
Saved-file mutations perform only synchronous sealed I/O under their retained guard;
background save-recording helpers keep their existing membership/incarnation rules.

Show-in-folder final admission also retains original UI commit. The Published download
journal/intent or saved-list entry is revalidated there, followed by exact server
incarnation and final atomic generation checks. Synchronous OS launch runs before
those guards drop. Slow filesystem identity probing remains outside commit, and no
Servers guard is held across actor I/O. Platform errors become a typed fixed failure;
private locations and raw path-containing errors never cross IPC.

These are local session and lifecycle boundaries, with no wire or persistence format
change. The 39 focused cache/saved tests and five negative/restored controls pass at
`5340c04a`. The registration/reveal follow-up passes all 51 focused tests and has no
remaining blocker/high/medium review finding. All seven expanded negative/restored
controls and strict native Clippy pass; complete combined validation remains pending.

## Native dependency follow-up (27 October; candidate)

The native graph now omits the updater's unused legacy ZIP extractor, uses patched H2,
updates Tauri's URL-pattern dependencies and replaces a yanked arithmetic patch. Official
updater input remains signed raw NSIS/AppImage artifacts. Generated authority and parser
tests cover remote-labelled loopback and deceptive URL boundaries; current capabilities
still grant no remote scope. A single GTK build-time maintenance decision is constrained
to reviewed stable macro versions/parents, with positive and mutation controls. It is not
a general security proof. [NATIVE-DEPENDENCY-AUDIT](communication-recovery/NATIVE-DEPENDENCY-AUDIT.md)
records source analysis, exact checkpoint, policy limits and validation boundaries.

## Expired KeyPackage leaves, Welcome joins and admission lifetimes (26 October, branch `mls-leaf-lifetime`)

Design and review: `docs/design-mls-leaf-lifetime.md`.

**Welcome joins no longer check leaf lifetimes in the received tree.** A leaf added from a
KeyPackage keeps that KeyPackage's lifetime (openmls default: 84 days) until its owner replaces it.
Only the designated committer commits and there is no MLS Update flow, so every other member's
leaf keeps its join-time lifetime. openmls's default join compared every such leaf with the wall
clock, so 84 days after a non-committer joined, every Welcome join to that group failed, for every
joiner. `ServerGroup::join` now uses openmls's `skip_lifetime_validation()` (RFC 9420 §7.3; openmls
#1810), on 0.8 and 0.9 alike.

- Unchanged: GroupInfo signature, tree hash, parent hashes, leaf signatures, capabilities,
  credentials and key uniqueness; the Welcome signature and group-id checks in `finish_join` and
  `finish_device_join`; the lifetime check on the KeyPackage being admitted (committer, and every
  member that processes the Add).
- What it costs: a joiner accepts a group in which some member has not rotated its leaf key for a
  long time. Every existing member already relies on that leaf, and refusing to join never
  removed it. A malicious inviter that fabricates a tree for its joiner can now also include
  KeyPackage leaves of any age. The joiner's own leaf no longer caps the Welcome's age at 84 days;
  the join flow's deadlines and single-use KeyPackage material do.
- Leaf refresh (member Update proposals committed by the committer) would also restore
  post-compromise security for quiet members. It needs the deferred 6d-2 proposal path and a
  catch-up format change; it is a follow-up.

**Admitted KeyPackages must stay valid for 30 days, and span no more than 84 days and 1 hour.**
A joiner chooses its own KeyPackage lifetime, and every member that processes the Add, including
one replaying it from the commit log, re-checks it against its own clock. A KeyPackage valid now
but expiring a minute later was admitted by the committer and then permanently refused by every
member that was offline: they stayed at the old epoch until re-invited. The five admission paths
(`admit_now`, the staged join, the admin-relayed add, `check_device_add`, `admit_device_now`) now
parse through `MlsDevice::parse_admitted_key_package(bytes, clock.now_ms())`, which refuses
`not_after < now + 30 days` (`KeyPackageExpiresTooSoon`) and a range above openmls's own unenforced
cap (`KeyPackageLifetimeTooLong`: a later openmls that enforced it would strand members the same
way). Honest KeyPackages (84 days, admitted within an hour) pass unless the joiner's clock lags
the committer's by more than about 54 days; each refusal is logged at warn. `not_before` is not
floored: a late one delays lagging-clock members until their clocks pass it and the next trigger
retries. An older committer does not enforce any of this.

**Residuals.**

- A member offline for longer than an added KeyPackage's remaining lifetime (at least 30 days;
  about 84 for honest joiners) still cannot replay that Add: openmls has no production switch for
  `process_message`. Commit catch-up then misreports it as `Stranded` (a `MembershipChainGap`
  blaming log retention) or as `Verified { applied: 0 }`. Remedy: re-invite.
- Each join that failed before this fix left a leaf nobody operates (the committer merged the Add
  and consumed the invite; the joiner's KeyPackage key was deleted by the refused attempt). The
  owner removes it through the ordinary removal path. A joiner still on an older build keeps
  creating these on groups with an expired leaf.
- A joiner on an older build still cannot join such a group.

## Commit log integrity (26 October, branch `mls-commit-log`)

Design and review: `docs/design-mls-commit-log.md`.

**What was open.** A commit record's committer signature covers whatever bytes the committer put in
`mls_commit`. `apply_commit_in_order` and both fork-contest apply branches treated any `Ok` from
`process_incoming` as an applied commit, and that includes application messages and proposals. So
an authorized committer (at the default rank 0, the owner) could put non-commits into every
member's 256-record commit log. That log is what catch-up serves, so it could push real commits
out and strand lagging members. A wrapped application message was also decrypted on the commit
path.

**Now.** Every *received* commit record (live, buffered, from catch-up, or a fork-contest winner)
is applied, recorded and counted only through `ServerGroup::apply_commit`; a node's own commits
are recorded after its own stage-and-merge, as before. Before any decryption `apply_commit`
refuses whatever is not exactly one `PrivateMessage` with content type `Commit`, for this group,
built at the record's epoch, which must be the current one. The cleartext header is bound into the
AEAD, so it cannot lie. It then runs the existing own-leaf, external-sender, credential-binding and
M-1 checks and merges. A refusal leaves the epoch, the log and `commits_applied` as they were. A
header refusal (not a commit for this group and epoch) also increments
`SyncStats::commit_records_refused`; openmls's own refusals of commit-shaped records (own-leaf,
M-1, credential binding, undecryptable) are logged but not counted there. On the in-order path the header check runs before
the past-key snapshot, so the key window is untouched too. The fork contest (rank >= 1) refuses a
record that is not a commit for its own label, so a wrapped non-commit cannot win the tie-break. A
restore drops such records from a persisted log. A real commit with bytes appended is refused too:
openmls's own parse ignores trailing bytes.

**Residuals.** Records are still buffered before authorization, so anyone who can publish on the
control topic can squat a future slot and stall commit recovery (pre-existing). At rank >= 1 (off
by default; R3 says not to raise it): an in-window committer can still win a contest with a
header-valid commit that does not apply; one that re-wraps the real candidate's bytes under its
own device can win, after which the real committer refuses its own commit (own-leaf rule) and is
stranded (pre-existing); and a contest mixing this build with older ones can split, because only
this build refuses a non-commit candidate. `committer_device` is not bound to the commit's MLS
sender, so the authorized committer can relay another member's (real) commit. Older peers still
log and serve non-commits; that costs this build only refused records, but those records still
take room in an older peer's log. No wire or storage format change.

## Crypto dependency boundary (24 October, update PR)

Plan of record and evidence: `docs/design-crypto-bigint-upgrade.md`.

**Curve25519 backend (RUSTSEC-2026-0620).** Both workspaces lock the 5.x
line to the upstream fix in 5.1.0. The Ed25519 2.2 dependency still
requires Curve25519-Dalek 4.1.3. That version compiles the affected
AVX-512 backend only under `cfg(nightly)`. The build script emits that
configuration only on nightly, and the supported toolchain and release
jobs pin stable Rust 1.94.0. The dependency audit exception relies on that
stable build. Its bans reject other affected stable releases and the
published prerelease families. Revisit the exception on compiler or
backend-flag changes, a new prerelease family, or removal of the 4.x
dependency. [RustSec advisory](https://rustsec.org/advisories/RUSTSEC-2026-0620.html)

**Native local-channel ECDH (RUSTSEC-2026-0387).** The voice bootstrap is the only place a secret
P-256 scalar exists in native code. It is reachable through the main-window `setup_voice_channel`
command, although no UI flow calls it yet. It now uses p256 0.14.0, whose arithmetic runs on
crypto-bigint 0.7.7, the fixed line. The transcript, point encodings, fixed-width shared secret and
HKDF are unchanged; the shared Rust/WebCrypto `vectors.json` still matches. The RNG bridge is an
infallible rand_core 0.6 to 0.10 adapter over the injected catcoms-rt RNG; it never seeds or
reaches the OS RNG, and a failing RNG still closes the original Pending purpose. p256 0.14 is no
more audited than 0.13 was; the limits recorded below for the bootstrap still apply.

**The remaining 0387 exception is fenced, not cleared.** crypto-bigint 0.5.5 stays compiled in
every released openmls RustCrypto backend, via p256/p384/k256 0.13. No secret reaches that code,
for three reasons:

- `catcoms-mls` pins one X25519/Ed25519 suite and signs with Ed25519 only.
- openmls 0.9.2 refuses a foreign-suite KeyPackage in an Add (ValSem105) and a Welcome whose suite
  differs from the KeyPackage (`CiphersuiteMismatch`), both before any HPKE operation.
- Peers can drive only public-key ECDSA verification.

`group/suite_refusal_tests.rs` pins each step. `deny.toml` ignores the advisory, and its
`[bans]` enforce four things in both workspaces (CI now also checks the desktop workspace's
bans):

- the fixed line stays at 0.7.6 or later, prereleases included;
- 0.5.x is confined to the reviewed backend crates, at their reviewed versions;
- `openmls` itself is pinned at 0.9.2;
- any new direct user of the 0.13 curve crates fails.

A new call *inside* `catcoms-mls` cannot be seen by bans. Adding a second suite or signature
scheme, or moving openmls, requires re-reading the design note first. Lock-file scanners
(`cargo audit`, GitHub alerts) still report 0.5.5; "cleared" is true for `cargo deny` only. Exit:
when openmls releases a backend on p256 0.14 (it needs Rust 1.94, the current toolchain), remove
the ignore and the curve bans.

**Own-leaf messages under openmls 0.9.** openmls 0.9 reports a PrivateMessage attributed to our own
leaf as a successful process (`OwnPrivateMessage` / `OwnPendingCommit`) where 0.8 erred. That covers
an echo of our own message, and also a forgery from any member who writes our leaf index into
the encrypted sender data. `ServerGroup::process_incoming` refuses both, as 0.8 did. Without that
refusal, the sync layer would record an unmerged or forged commit as applied while the epoch stayed
put. Two tests in `group/own_echo_tests.rs` fail without the refusal. The match now names every
variant, so an openmls upgrade that adds one fails to compile instead of degrading to "processed".

**Stored state.** State written by openmls 0.8.1 restores and works under 0.9.2: groups, signer,
PendingCommits (merge and abort), Welcomes and KeyPackage material. Frozen fixtures
(`persist/compat_tests.rs`) pin this. Their leaves never expire, so wall-clock time cannot fail
them. The reverse is not true: a group created **or joined** under 0.9.2 does not load in 0.8.x
(`MlsGroupJoinConfig` changed shape).

Downgrading a build below this change is therefore not just an inconvenience:

- the older build skips each such server at unlock;
- its next registry write (almost any action: founding, joining, leaving, renaming, a backup,
  even showing or copying an invite) rebuilds the registry from the servers it
  loaded, which drops those records;
- a later server can then reuse an orphaned id and overwrite its snapshot.

Reinstalling the newer build recovers them only if the older build changed nothing. Testers must
not downgrade. Servers that existed before the upgrade still load in either build. Keeping
unrestorable records, and not reusing their ids, is an app follow-up.

**Ambient time in snapshots.** openmls 0.9 stamps each epoch's `MessageSecrets` with
`SystemTime::now()`, so sealed snapshots and backups now record the local wall-clock time of epoch
changes. Nothing reads it under the default past-epoch policy (`MaxEpochs(0)`). Like openmls's own
RNG use, this sits outside the catcoms-rt seams, and the ambient gate does not scan dependencies.

## Owned microphone device setting (27 October; inactive)

The capture helper materializes admitted device IDs in bounded numeric UTF16 chunks after
its original8KiB fee and before asynchronous SDK setup. Pending constraints cannot retain
a large caller substring backing. Code units remain exact. Copy/join/SDK inventories are
6080/6432/5664 bytes under the unchanged8192-byte capsule; fixed4KiB pool/caps are unchanged.
End during copying prevents SDK admission, and proven pre-SDK copy refusal releases only
the exact original capsule. Broker46/facade3 and native/wire formats are unchanged. V2 does
not construct the helper yet; actual private media Current/PC provenance and audio wiring
remain required. Logical owned graphs exclude borrowed synchronous input/opaque VM heaps.

## Caller string backing in RTC configuration (27 October; inactive)

A bounded-looking setting can be a substring of an arbitrarily large caller string. The
configuration owner now detaches admitted URL/credential values through bounded numeric
UTF16 copies before persistent parsing/retention. This closes that backing-retention path
without normalizing credentials or increasing capacity. Reentrant End still prevents
publication; original PC/configuration/loan and currentness checks remain independent.
Native media Current is not a distinct server-enforced speaking/mute grant. App remains OFF.


## Frontend audio shape boundary (27 October; inactive)

Authenticated SDP can still contain unsupported media. The Source now rejects extra or
rejected audio/video/application sections before HIGH allocates its original PC, and checks
answers against its original offer MID/protocol. Local gathered output is checked before
publication. The SDK still validates full SDP/ICE/DTLS, and these checks neither authorize
remote candidate addresses nor replace native14/currentness or runtime track/direction
checks before audio actuation. App V2 remains OFF.

A short MID must not retain the previous full SDP backing into later crypto stages. Tokens
are materialized from bounded checked ASCII code values. The fixed original-offer record
and separate serial parser scratch have explicit executable inventories under existing
limits. This bounds application-owned live graphs, not opaque VM/SDK/GC heap or RSS.
Reentrant End after validation prevents construction; held actual SDK work remains joined
before cleanup can refund custody. Retained broker44 cannot silently bypass new checks.


## Audio direction and pending permission ownership (27 October; inactive)

Answer preference never authorizes microphone transmission. The Source changes only the
exact existing audio transceiver after fresh native14 and rechecks its original currentness
after getters/setters. Zero/extra/non-audio RTP transceivers refuse before answering.
getTransceivers excludes SCTP: this check alone does not reject an application section.
The separate unwired pre-SDK audio-profile guard remains necessary before HIGH allocates
its PC. Native CompleteSdpV1 is a transport profile, not native audio-shape authorization.

The inactive capture helper detaches pending permission work on End. Late results stop
all actual returned tracks and cannot enter a replacement session. Failed stop preserves
the original stream/payment for retry; local capture refusal is listen-only. Separate
module-level SDK and completion factories avoid retaining an old admission/Session wrapper
through conservative JS closure environments. The fixed4KiB pool pays the small post-SDK
refund tail; the8KiB capsule pays actual SDK inputs/master until return/stop. Broker payment
and actual audio-cell integration are still required; no present application mic guarantee
is claimed. Muting/stopping a master alone does not gate clones. Existing native/Source
attempts, caps, identities and deadlines are unchanged; Broker43 reload is required.

## Local ICE settings and exact SDK custody (27 October; inactive)

Untrusted invite/server relay hints must not enter the configured factory. It accepts only
a trusted local device adapter; native14 authenticates PC/Ready/profile, not URLs, credentials
or relay selection. This slice makes no native URL/SSRF or member-relay authorization claim.
Closed bounded STUN/TURN grammar,8-token/4096-unit limits and field-only reads precede
configuration copies; errors omit credentials. Caller and SDK mutation cannot change the
private snapshot or another peer's constructor dictionary. Relay-only never falls back.

Exact App-owner allocation controls loans; equal labels/manual channels cannot inherit
settings. Reentrant End during capture/admission/constructor fences publication and closes
any actually returned peer. The same PC and loan move atomically after joined native media
admission. Failed SDK close or a held original loan keeps group payment and cleanup pending;
source drainage cannot return a transferred loan. Separate64KiB configuration payment and
existing8KiB App payment precede use; no cap is raised. Retained broker43/facade3 checks
prevent old code silently ignoring relay settings. Opaque RTC/GC heap and real network/media
behavior remain outside this JS proof; App/renewal/audio/relay acceptance is still open.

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


## Root history certification versus real return (26 October; inactive, gates pending)

Whole closure, map absence, Arc counts, ordinary Return and elapsed time are insufficient
to forget Root terminal history. Only a same-Plan/same-retirement capability, exact native
issued/ACKed Plan proof and actual affine row-collector destruction can request it. Root
then requires settled/non-preparing/no-input/no-permit/no-lender and exact terminal ACK,
with try-lock refusal preserving history. Fixed-funding last-owner custody publishes only
after complete Credit destruction, including independent retained SDP-delivery observers.
Weak upgrades retain real Action/slot/funding and cannot make mode8 complete early.

Forgetting is irreversible; registry historical lookup may refuse during progress, without
granting a fresh action. Original chain/intent and issuance stamps, native tombstone, replay,
namespaces, packet counters, serials and Source attempts remain. SDP cache removal preserves
the closed first-namespace stamp. No label-only/legacy match, general terminal eviction,
attempt refund, capacity increase, or authority renewal is introduced. Other lifetime caps
and the inactive App/RTC/relay/physical boundaries remain separate.

## Retained bootstrap and End versus activation (26 October; inactive)

A component remount must not activate a second controller beside original unresolved work.
The new facade retains exact adapters and one active/closing call. A cached facade also
requires the same actual retained broker and its current version/API. Missing/null/deleted
or swapped slots refuse before pool construction. Sampling the expected broker once keeps
accessor-backed unsupported metadata from disabling that non-constructing check. Native prepare/activate
replies are closed-shape public metadata; only the original candidate retries. On End,
known native identities are revoked BEFORE joining activation, then again after its actual
return. Original-controller End fences unknown call preparation; a late returned candidate
is cancelled without activation. Native generation/actor/selection checks remain final.

An early key `retired` observation is not settlement or worker return. Exact-owner teardown
looks up internally retained owners; selected-key lookup and fixed/operation fees stay until
actual queue-job/position return. A constructor that throws after channel publication cannot
hide its paid cleanup. Independent8KiB metadata payment precedes invokes and group binding
precedes key admission; actual native/broker/cadence/handle finally precedes group refund.
Process payment stays for window lifetime. Bootstrap-ready is historical, never present-time
media. App/RTC/mic/CSP integration, renewal, relay and physical evidence remain separate.

## Own-media failure and reentrant cleanup (26 October; inactive)

An exact attached un-compacted media failure must not revoke an independent indexed peer.
Browser selection requires the original Plan, negotiation generation and driver allocation.
Its negative fence precedes SDK/cancel callbacks, which can reenter and request cleanup.
Worker publication coalesces after callbacks; real media/SDK/Current work and existing
compaction frames join outside the codec before releases and finalization. Losing a Phase
reply never authorizes relabelling it as Plan. Existing native Close/Release/history and
Plan certificate gates remain authoritative, including for lost media admission replies.

Cleanup clears only exact current references and removes an un-compacted registry owner
before actual driver refund. Successful compacted markers remain separately funded. End
joins this same failed worker before key destruction even when an original Current is held.
Throwing observers do not skip SDK close attempts; SDK refusal retains payment and retries
on the original cadence. Tests cover lost replies, compaction/End races and callback reentry.
Native execution remains pending; App/real RTC/tracks, renewal, relay and physical acceptance
are not claimed by this slice. Earlier blanket media fallback descriptions are historical.

## Closed-plan cache custody and Source re-admission (26 October)

An early native closing fence exposed real idle cache ownership before Ready: outgoing,
incoming credit and Source entries could retain a closed Workflow until signed expiry.
Explicit whole-plan retirement now marks those cache owners terminal under its original
binding. Key-only closure is deliberately distinct. Exact cache cleanup preserves the
established pair/pin, counters, replay and unrelated SDP/media; a defensive Scope refusal
leaves debt for expiry and never widens the lookup.

The whole-plan store precedes actual Control closure. Source authorization must read that
same latch, otherwise a retained old SourceActivity could recreate a pruned attempt record
while its old leases remain live. A deterministic pre-Control hook pins this refusal.
Source active-flight retention is unchanged. Real Lower keepalive and retained ACK authority
remain paid after map removal and keep retirement Pending until actual destruction; removing
cache ownership never certifies final delivery or drainage. No general attempt refund exists.

## Early Plan fence and uncertain native custody (26 October; inactive)

An ordinary admission-shaped retry on a live lease can create work that never began. A
failed attached browser negotiation therefore joins actual work and parent/child Returns,
then waits for its exact native Plan closing fence to return through authenticated framing
and finally before attempting receipt recovery. finalIntentStarted, a timeout, transport
loss or Capacity does not establish that fence. Each retry observes the SAME Plan intent;
it cannot relabel an ambiguous Phase intent or replenish attempts/deadlines.

Native closing keeps original Session/selection/child/Return gates and checks authoritative
native media/Source custody BEFORE mutation. Actual Root media admission and this fence
serialize on the same parent; root.was_admitted covers a lost publication reply. A live
Source refuses closure without changing the key's currency. On acceptance, the SAME
established-key binding is atomically closed before intent publication, fencing parked
Ready/SDP/SDK continuations. Control destruction stays outside native guards. Frozen missing
history refuses before Actor/candidate preparation; existing obligations remain recoverable.

No release, worker destruction or proof is inferred from closing. Final issuance retains
all_released, original Root drainage and independent executor/IO checks. A real allocated
SDK candidate or retained native copy must continue to block it until actual return. Native
execution evidence for this extension is pending. The earlier Broker39 quarantine-only
description below is historical; any-per-N-media fallback, unknown-parent quarantine and
App/physical limits remain current.

## Failed-plan certificates and admission ambiguity (26 October; inactive)

Plan-kind final issuance already requires original action Return, closed children and full
Root/SDK/IO retirement; ACK matches the issued proof and exact Session. The stored certificate
is irreversible. Every future obligation must join issuance before proof creation, and no
Begin/attach/Claim/key/storage/SDK/PC/child path may reopen it afterward. Native discovery uses
that historical witness with exact indexed/selected parent identity and actual parent Arcs
for descendants. It does not resample boolean Root Phase status: contention there can mean
false without reversing retirement. Certificate parent/child try-lock contention returns Capacity.
This is selection only, never authority to forget rows or admit an SDK/RTC effect.

Peer-local cleanup must not reuse ordinary Admit as a negative lookup while the lease is
live: a lost reply or a never-started request can otherwise create new Claim/key/storage/SDK
custody. This slice releases only observed obligations and quarantines uncertain admission.
A future native early closing intent must preserve original Return/child/Session/final-kind
checks and its own media/Source retirement barrier before permitting recovery. No Capacity,
timeout, missing row or local failure flag can certify that fence or reset an attempt.

Actual local workers and original final ACK/framed finally precede replacement. Exact parent
certification can supersede a quiet child's missing local Return observation, but cannot
supersede a running SDK/IO owner. Clearing retired adapters keeps old N out of the reused
fixed work envelope; its chain/action history remains paid until End. Indexed media remains
on its independent Current owner. Any per-N media record still falls back to Session End;
this is a known isolation gap, not proof of complete failed-peer or media recovery.

## Automatic voice scheduling is not authority (26 October; inactive)

The lifecycle observer must not turn stale stage metadata into a fresh native grant.
Every continuation repeats original generation/plan and negative fences after the final
owner callback; existing native-authenticated custody still authorizes each actual effect.
One paid observer/task/timer is coalesced per Session. Clock reentrancy, cancellation failure
and lost timer registration cannot refund live work or recursively schedule unbounded work.
Old callbacks cannot clear a newer registration. The observer keeps no complete old Phase,
BrowserChain, SDK or negotiation across compaction/refund.

Returning admission calls yield the shared codec separately so a new peer cannot monopolize
an established peer's refresh window across several requests. An individually stalled call
still has the unchanged physical deadline and may close old media; no freshness is invented.
Current terminal failure behavior still ends the whole Session before compaction, so this
change does not claim failed-peer isolation, operational renewal or production App activation.

## Voice phase capacity and abandoned transfers (26 October; inactive)

A peer must not force an already exposed confirmation chain to find a second full variable
SDP/Ready envelope under ordinary-pool pressure. Protected chain creation now prepays shared
192KiB core and32KiB Ready capacity before Derive exposure; direct96KiB escrow preserves the
original confirmation borrowing limit. This is capacity only, not protocol or RTC authority.

Preparation holds no closing right and cannot free or reconstruct the original backing on
refusal. The single close owner moves under Control/Workflow fences after exact core/Ready
allocation checks, before any callback-bearing outer destruction. Transferred-ticket loss
closes unused capacity even if no Exchange is built. Repeated old Workflow close cannot revoke
successor backing; actual old loan custody still gates confirmation retirement. No native
attempt, nonce, epoch, deadline, group ceiling or history budget is reset. This addresses the
variable-reservation overlap only. Ordinary fixed member/origin rows and complete native/App/
RTC/relay/physical acceptance remain separate requirements; V2 stays disabled.

## Shared-session cross-peer cancellation (26 October; inactive)

A queued next-peer intake must not abort an established peer's Current merely because its
local action flag is busy. Cancellation now identifies the actual original Input owner of
the physical controller. An abort-resistant transport cannot receive fresh expired Input
after a reentrant Clock/timer callback: the final native-request handoff repeats captured
intake/generation and negative fences. Global End still closes the whole Session. Actual
SDK/read/cancel owners remain paid until return; no nonce, native attempt or fee is refunded
by cancellation. Four framed regressions pin the two ordering cases and final callbacks.

## Successful shared-Session peer composition (26 October; inactive)

Compaction cannot authorize another generation until its full observer/finally returns.
Owner callbacks may reenter End; final publication repeats private negative/identity checks.
The original driver remains continuously owned by an exact paid record when the old per-pair
object is cleared. Compacted-peer failure affects only that driver; Global End closes every
actual peer before waiting. Fees remain through SDK/IO/timer and cleanup-worker return.

Multiple cleanup waiters share one published retry flight, not independent timer owners of
a mutable Signal. This prevents one joining scheduler failure from detaching another waiter's
wake. An affine private refund callback prevents bypassing the paid latch through a public
budget-decrement API. The2KiB record inventory includes finalizer/map/generation wrappers.
Root32-Action join history and native tombstones remain authoritative and are not reset.

Controlled framed/WebCrypto two-peer tests are not real Root/TCP or physical acceptance.
A failed precompaction negotiation still ends the Session; robust peer-local failure handling,
App activation/RTC tracks and relay remain open. App V2 remains OFF. HANDOVER has exact gates.

## Browser SDK/codec scheduling boundary (26 October; inactive)

Owner/Clock predicates can reenter admission or End. Ordinary execution reserves its
position before the owner predicate; SDK grants atomically check the same union of fixed
reservations and active work. Two retained channels do not create a third provider slot.
The global codec contains no selected Session keys/custody; each queued caller retains its
own original fee and parameters. A granted SDK loan remains owned across ignored observers,
provider stalls and End, through actual SDK/digest return. Queued borrows may be cancelled
before handoff, retaining metadata until their continuation returns. Native admission,
cryptographic authority, attempts and bytes are never refunded by returning a local slot.

A stalled bootstrap or protected/SDP provider cannot hold the shared codec. Controlled
actual-WebCrypto tests observe codec/provider peak2 and media refresh beyond one5s freshness
window. One actually stalled codec request can still expire media under the unchanged bound;
no peer-count/latency or physical-network guarantee follows from these tests. Per-negotiation
captured ownership fences stale async mutations; fresh multi-peer admission remains disabled.
App V2 stays OFF, and the inherited crypto-bigint advisory remains unresolved.

## Live browser-history compaction boundary (26 October; inactive)

Only exact original owner/channel/plan plus completed native mode8 history may start live
reclamation. Native absence alone is insufficient. A paid exclusive disposal owner fences
End's ordinary cleanup during actual cell/SDK/action/intake joins. Callback-bearing work ends
before final identity checks and private unlink/metadata commit. Null sentinels cannot stand
for a real plan. Historical completion cannot refresh media or authorize a replacement peer.

One inert original plan remains under transferred fixed custody; all old scalar final history
and native/chain adapters leave. The full original fee covers transaction snapshots through
actual heavy worker return; an independently scoped finalizer refunds once afterward. End
closes the real peer before joining this flight and native cleanup. Actual channel collection
releases the marker fee. Shared Session keys/nonces survive unchanged; second-pair admission
stays closed. Extended native HTTP execution passes; the full Native rerun passes879 tests. App V2 stays OFF.

## End-only browser handle detachment (26 October; inactive)

Caller-retained handles and queued timer callbacks must not pin unpaid native/SDK graphs after
End. Separate factory scopes capture detachable cells; negative publication precedes callback
reentry and entered synchronous dispatch joins before fixed-history refund. Native final/ACK
and actual SDK/IO joins remain independent prerequisites. Actual intake-to-chain ownership must
survive End between transfer and Ready publication; lookup/outcome absence is insufficient.
Subscription refusal can abandon only a proven-unstarted record, never active native work.
HMR31 cannot reuse the new disposal shape. This is not live reclamation or multiparty authority.

## Browser native-history observation (26 October; inactive)

Live cleanup cannot monopolize the physical lane across multiple returning requests and
starve media freshness. Each complete old RPC yields to an already queued Current, while a
single actually hung physical request remains subject to the unchanged freshness bound.
Positive joined Detach immediately makes the old negotiation noncurrent before metadata
joins, without changing its retained ownership/payment or independent media enforcement.

Native-history completion is accepted only on the exact original authenticated channel/claim,
after variable retirement. Historical receipts cannot refresh peer freshness or stand in for
current permission. Missing/refused/lost replies cannot refund fixed browser custody. One paid
observation coalesces repeated callers, including before callback seams; otherwise a held IPC
could accumulate unlimited Promise reactions. End closes the actual peer before joining held
IO/observation, and the refund fence requires both returned. HMR30 cannot reuse the incompatible
cleanup shape. Actual HTTP pending/lost-completion tests use controlled RTC, not audible media.
HANDOVER states remaining gates; App V2 and broader composition remain disabled/unimplemented.

## Native terminal-history removal boundary (26 October; inactive)

The live-lease GC exception requires an exact independently indexed claim, actual original
Session and native Plan-kind proof/ACK plus canonical Root drainage. An external row/projection
owner blocks removal. Compact full-selector history mirrors Key grant/executor/lease semantics
and remains through media Release until actual Session collection plus lease End, preventing
late Begin from recreating old work. Discovery must skip it as well as ordinary live rows.

Collection absence is not proof of destructor return. A nonwaiting affine ticket excludes
all competing/reentrant collectors through actual outside-Index destruction and completion.
History completion is distinct from physical Session collection; using the latter flag would
allow premature independent-claim GC. Maintenance supplies bounded progress, with no new byte
cap, parallel collector, SDK effect or attempt refund. Browser history is not refunded here.
HANDOVER distinguishes direct-Target tests from still-pending mode8 HTTP and real media proof.

## Indexed media and negotiation retirement (25 October; inactive)

Mode7 Detach repeats actual Session/selected owner/Ledger and original parent generation,
Action/proof, Root, expiry and producer gates. Candidates are borrowed through final guards
and destroyed outside them. Full-table refusal and winning Release cannot partially migrate.
The SAME independently paid Root survives without a strong old Row/Phase/Intent graph.
Negative history lasts until original Session collection and lease End; GC scratch is paid.
Current/Detach checks Store/resumable under actual UI commit, then Coordinator, preventing
same-generation unmount races. Foreign same-byte Session/Ledger cannot refresh the claim.
Browser refund requires positive authenticated Detach plus real old IO/SDK/Lower return and
native FinalACK. End closes the peer before joining cleanup. No general attempt refund or
history erasure exists. App V2 remains OFF; multi-peer, relay and physical claims remain open.
See HANDOVER for evidence and current gates.

## Inactive media driver enforcement (25 October)

The retained browser now actually consumes authenticated Control28 and moves the same
opaque peer only after a same-claim Current physical finally. A failed in-window media
check cannot fall back to old Ready. Independent browser payment precedes callbacks and
native admission. The old graph stays funded; no renderer success cancels Source retries.

Acquisition and refresh have absolute 5s bounds even during hung IO. Early notifications
rearm the unchanged deadline; invalid/rolled-back clocks close the actual peer. Timer
replacement fences cancellation/provider reentry. A scheduler that registers then throws
creates an unresolved debt, discharged only by that exact registration's callback. Old
callbacks cannot clear a newer debt. Failed cancellation/SDK close/native release retains
custody and payment. End stops the real peer before asynchronous cleanup waits.

Read-only driver review has no remaining blocker/high/medium. Native acceptance still has
intermittent failures under diagnosis; the inactive pilot is not activation, independent
index retirement, multiparty, relay or physical-media evidence. HANDOVER is authoritative
for current verification limits. Earlier missing-driver statements below are historical.

## Inactive browser media transfer and freshness leaves (25 October)

The affine RTC leaf binds a module-private destination to the exact original identity;
foreign/forged/closed destinations cannot take a peer. Ordinary bookkeeping getters are
treated as reentrant: every such read finishes before BOTH source and destination private
gates are checked. The transfer tail contains no callback, getter, allocation or await.
Old current closure and peer references are severed; old cleanup cannot close moved media.
The destination retains actual custody through a failed SDK close and cannot report early
drain from a reentrant cleanup. Opaque browser RTC heap is outside declared byte accounting.

The passive freshness gate does not authorize native effects. A future paid driver must
authenticate the exact physical reply and act on expiry/Close by closing the actual peer.
Only original request-start time bounds freshness; capacity/late positive replies cannot
revive expired state, and even finite floating-point clocks cannot round the5s bound up.
An outstanding request remains an obligation after Close. No broker funding, op28 consumer,
status/timer executor or native independent-index handoff is implemented by these leaves.
The old Ready-dependent current predicate still conservatively refuses late transfer;
an explicit admitted-media handoff policy is required before activation.

## Native media command and original-Source cleanup (25 October)

Control28 now enforces the previously required native consumer boundary. The fixed header
and exact closed grammar precede post-AEAD original Session/key/storage/SDK/PC binding.
The native claim is scoped to the actual Selected/Session allocations. Compact proof bytes
cannot create it, and historical admission cannot authorize another effect. First media
publication additionally requires both actual registered canonical drained rows and Root
Open Applied under native final fences plus the sole Actor's current Group/Policy gate.
An affine same-byte grant is rejected, not treated as the original Actor participant.

Native preparation exclusion and its fee precede partition. A transient refusal keeps the
same irreversible child. Close/Release racing attachment remain negative; receipt loss
cannot reset exclusion or create another media owner. Native callback/physical/task custody
survives immediate receiver disposal through actual consuming-sender return. Never-admitted
negative state creates no new SDK debt; admitted media still requires independent release.

Neither local RTC success nor a renderer connected flag may end still-authorized Answer
Source retries. All four ordinary old PC/SDK/storage/key cleanup paths reject that early
retirement. The native clock may observe original expiry without rebasing it; actual
Source/Lower/Actor work remains paid until return. This predicate is not physical media
revocation execution: op28 HTTP/MAC acceptance, browser affine PC transfer, bounded status
that closes the real peer, App/relay and physical acceptance remain open. Older Root-only
consumer TODOs below are superseded by this section, not claims of complete live V2.

## Detached media admission boundary (25 October; Root only)

An old accepted SDP receipt never grants a live media connection. The new inert media
preparation binds exact original Intent allocation and both actual canonical completed
Actions. First admission repeats current Ready/effect/open successor and original Root
Actor membership/policy under try Group/Policy, inside native's required original Session/
UI/key/SDK/registered-row gates. A prepared record cannot survive key release, expiry or
Close as a first effect. Current admitted media deliberately survives negotiation cleanup;
it retains original call/pair/actor/session/policy/epoch observations and an irreversible
own close gate. This predicate does not itself close a browser PC.

Its8KiB funding comes from original unused ordinary backing, without pool refund/recharge
or old Phase/Exchange/Action/row retention. The full weak Intent allocation stays paid.
Child-header and fixed metadata bytes are non-lendable; future native graphs must fit the
actual remainder. Actor queue/payment lifetime is distinct from native publication and
actual browser/SDK/Source/Lower drainage. No first native media command or browser adoption
exists yet; canonical localDrained/key-release/lost-reply gates and bounded physical-PC
revocation execution still require a consumer and acceptance before App activation.

## Detached prepaid capacity (25 October; consumer not activated)

Partitioning checks actual ordinary backing and refuses any reservation/lane/custody backedge.
It conserves pool/group charges and cannot reset the original one-shot split or global work
slots. The child retains non-lendable metadata through its last strong owner; surviving Weak
indexes must pay their own pinned allocation. Closing/dropping the parent cannot refund child
loans, and child drop cannot restore parent availability. Actual local credit covers the gap
between split publication and child allocation, including concurrent close and unwind.

This capacity operation grants no membership, packet, SDK, RTC, media or retirement authority.
The future consumer must reserve its own metadata, keep the same child across admission refusal,
and independently enforce current native scope and actual old-owner drainage before refunds.
No live-media consumer or acknowledgement wire feature is implemented by this primitive.

## Enabled authenticated handoff dispatch (25 October; App V2 still off)

SDP header MAC and closed wire shape precede every admission. Large15/19/20 require an
original registered Session/parent/row/phase/intent permit before allocation or counter debit;
that permit supplies capacity only. Fixed bounded Control rejects malformed encrypted owner/
purpose after debit and preserves post-End exact recovery. No generic Data fallback or
cached receipt can authorize a fresh engine/publication/RTC effect. Clock callbacks occur
outside the Coordinator guard, and every final native/Root authority gate stays unchanged.

Real browser/native HTTP/TCP tests use original accepted rows, Applied, settlement/ACK and
compaction as their success oracle. Test loss bookkeeping now binds each distinct Result and
the actual first Return to exact native rows; transient empty observations cannot be counted
as another action's evidence. RTC is controlled; no real WebView/media/physical guarantee is
implied. The earlier Ready timeout remains unattributed. Renewed rounds, arbitrary bridge
replacement, App activation, multi-peer/member media relay and combined acceptance remain
open. Older blanket service15-27-refusal statements below are superseded.

## First connected Ready route snapshot (25 October)

A first HIGH Ready may freeze empty helpers only when an authenticated current direct
endpoint route exists. Otherwise a usable connected member helper must exist before the
immutable choice is reserved. The bounded snapshot checks actual proof binding, matching
peer record, current connection lease, membership and unique member-to-peer association.
It grants no send/dial authority; final native/Root checks remain independent. Refusal creates
no Ready identity, signature, Source attempt or renewed deadline. Existing frozen choices
are never rewritten; later arbitrary route replacement still requires bounded renewal.

## Private round advancement and action-local return (25 October)

An accepted receipt alone cannot advance Offer to Answer. The original browser executor must
have completed its actual crypto SDK, settled and ACKed it, plus successful RTC/canonical
Applied for Open; then the SAME action24 must prove localDrained. Historical-only recovery,
rejection, no-terminal settlement and closed cleanup cannot substitute. The first Action/
adapter/history frame ends before constructing its successor. Composite exclusion spans
Return and Answer adoption; reentrant status cannot steal the prepared bytes or replace work.

Live24 closes only its Action, preserving the actual PC. End still fences/closes/joins RTC
before Return and shared native release. HIGH Answer's new14 and LOW Answer's fresh26 retain
the original finite Ready/PC deadline. No new rows, keys, capacity or renewed round is implied.
Tests control RTC/native providers; production15-27/App activation, real interoperability,
multi-peer/media relay and physical acceptance remain open. Earlier Answer TODOs below are
superseded only for this private single-round composer.

## Private first-Offer RTC effect ordering (25 October; production disabled)

Native metadata is not a reusable SDK permit. LOW must join a new actual14 and repeat
original-PC/Ready/deadline checks before creating/preparing its peer. HIGH must join fresh
false26 and repeat current admission before consuming Open. A separate once-started latch
prevents metadata retry from repeating RTC. True26 follows actual SDK success; syntax/provider
errors cannot become AEAD failure or invented Applied. End fences/ closes the actual peer,
then joins its actual promise before native release, even if the SDK hangs or rejects.

Composite exclusion covers callback-bearing local-buffer adoption. Absolute gathering
expiry includes provider registration time. Application text and known conversion copies
are separate serial-stage terms within64KiB, not claims about opaque SDK/GC/OS heap. Tests
control RTC/native providers; there is no physical media or complete native/WebView proof.
Answer/rounds, production dispatch/legacy isolation activation, multi-peer and relay remain
open. Shipping15-27 remain refused. Older first-Offer RTC TODOs below are superseded.

## Scoped SDP delivery and historical ownership (25 October; production disabled)

An old Admitted/Applied observation cannot authorize another RTC execution. Fresh false26
requires all original native row/Session/SDK/PC gates and current MLS/room/epoch/call/pair
checks, even after a previous success. A refusal stays refused; canonical old history cannot
mask it. Applied true is the original trusted executor's causal completion statement, not
proof that native observed a browser SDK promise. First true requires prior admission;
already-Applied true is metadata only and may recover after End/Return.

Before callback-bearing history access, the public Root wrapper checks actual original call
lease/scope, immutable Root group, local SDP device and resource allocation. Equal-scope
foreign leases and unrelated Roots cannot claim that history. Stable checks allocate/hash
nothing; native Clock/owner preparation precedes final guards. Task/RPC payment and physical
custody outlive synchronous send/callback return and actual output destruction separately.
Production SDP/RTC remain unavailable; no media/physical acceptance is implied.

## Browser first-Offer SDK ownership (25 October; production disabled)

Authenticated native history cannot authorize a new SDK execution or RTC effect. The
private first-Offer driver reserves its rows before Begin, preserves exact pending input,
latches SDK-started before WebCrypto and retains one output through uncertain Result RPCs.
Only actual AEAD OperationError is the closed authentication-failure domain; successful
empty Open remains a distinct byte result. Other provider failures close without inventing
plaintext or retrying the engine. Keys outlive PC rounds, so fresh same-PC/deadline checks
must independently precede SDK start after a delayed permit or lent execution position.

Reentrant Clock/owner callbacks cannot replace the original job. Input admission occurs
after physical cleanup, then a final callback-free flag fence. End joins real SDK/Result
work and original native cleanup before release; buffer clearing alone is not collection.
The fixed and serial-stage inventory remains inside the existing64KiB payment. Open's
private plaintext inbox is retained for later fresh delivery; a receipt is insufficient.
No production SDP dispatch, RTC integration, relay or physical media acceptance is claimed.

## Browser SDP Input boundaries (25 October; reader-only checkpoint)

The separate op17 reader cannot let a keyless stale loopback service select a large
application body before exact channel authentication. Wrong direction/op/class/length,
truncated/excess streams and cancellation reject under the original physical loan;
metadata comes only from the authenticated callback, never unbounded HTTP values.

The descriptor decoder binds the original native row/Action/PC/SDK/storage/Ready and
checks exact role, sequence and charge. Shared/resizable/subview backings are refused;
expected getters are snapshotted once and payload bytes are not copied. Borrowed views
still require exclusive ownership and paid backing through actual async settlement.
Neither decoding nor historical data grants engine/SDK/RTC/currentness. The first-Offer
owner above now transfers that loan after framed cleanup. Successful empty Open is not authentication
failure; its native/browser representation is now corrected, while a genuine tag-only
positive native case remains a test gap. No
complete SDK/RTC memory proof or audible/physical acceptance is claimed.

## Authenticated SDP cleanup is not SDK proof (25 October; disabled family)

Only the original authenticated local Session/selected row/full Action may ACK22 or
settle23. ACK compares the immutable actual receipt digest; it cannot create a terminal
or delivery. Historical settlement survives revocation but closes first admission/result
permanently. Same-Session physical custody excludes queued/uncollected native operations;
engine/input/credit destructors run after native guards release. The original trusted
browser executor still must join actual SDK and last Result-RPC promises before23.
Native cannot infer that join from a receipt, time, funding count, PC closure or lost reply.
No SDP dispatch, browser engine or RTC is enabled by these private controls.

## Native SDP Result ownership and uncertainty (25 October; disabled family)

An authenticated header only admits bounded capacity for an existing original native row.
Full Session/selected owner/parent/purpose/Action and actual output-tag binding precedes
first publication; hashing/signing/Clock callbacks precede native final fences. Root's
borrowed Result tail cannot escape the Actor call. The native final fence is lexical
through Engine/Group/Policy publication, then releases before callback cleanup/history.
No-op, refusal, unwind, stale PC or replaced owners cannot fabricate an accepted terminal.

Exact accepted/rejected history survives consumed tokens and lost replies without creating
another delivery or authorizing SDK/RTC use. AEAD failure is a distinct output domain and
never fabricated plaintext. Native Body and metadata keep one-way Task custody; original
payment survives synchronous sender completion and actual last-reference destruction.
Observer retirement or a fixed Control reply does not establish funding0, SDK settlement,
ACK, Return or fresh RTC authority. Explicit historical hashing and pending-engine peak
inventories preserve current bounds. Native TCP tests mock AEAD output; they do not prove
browser SDK execution, RTC, media isolation or physical acceptance. SDP stays disabled.

## Actual-Actor SDP engine currentness (25 October; production family refused)

The private SDP engine path no longer relies on generic permit admission as its only Root
authority. The actual Actor resolves the registered Action and original intent against
current MLS/room/watch/call/pair, then installs the prepaid permit under Engine and current
Group/Policy. Candidate payment precedes origin time; Action time is last. Terminal or
settled history wins after End without becoming a new engine permit. Exact retries use the
same engine; a future browser operation must latch SDK-started before invoking WebCrypto.

Native binds the indexed original row and compares actual Action allocation before effect.
Its UI guard ends before hook return so Root's unused-candidate cleanup cannot run beneath
retained UI output. Task/Actor/physical custody remains independently paid; callback return,
physical idle, serialized metadata and Task collection are not actual engine settlement.
The narrow version8/tag4 decoder rejects legacy and mismatched row/Action/charge data after
exact channel authentication. No generic reader limit or production opcode is widened.

Canonical history projection finishes before encoded reply serialization. The unchanged
whole Control guard passes at12,279/12,288B; no budget was raised to accommodate the adapter.
HANDOVER records current evidence and limits. Native maximum Open/terminal/stop combinations,
browser64KiB/SDK execution, Result/delivery/RTC, relay and physical acceptance remain open.

## Scoped Begin publication and paid queue backing (25 October; disabled SDP family)

Begin's earlier Clock-under-UI overlap is fixed in the private staged path. Root prepares
all callback-bearing work before lending its final publication tail on the actual Actor.
Native's original PreRoot mark-handoff gate does not span enqueue. Final try-only native
UI/store/Coordinator/route/index/row checks compare original Outcome, body commitment,
Session/SDK/PC/intent/Phase/funding before Root Group/Policy publication. Prepared owners
stay outside the hook; refusal and unwind destroy them only after short guards release.
Lock or PC close before final admission prevents publication; admitted output keeps UI
until actual collection. Lost replies never convert a published Outcome into absence.

A thin boxed sender is not sufficient memory evidence: its actual backing and retained
completed state must remain paid. The original RPC Work anchor is last after that Box,
and invalid preparation allocates no sender. Native Task custody remains independently
paid. Physical availability precedes the last Copy/payment retirement, so it cannot prove
collection. Actual original counter observation pins that distinction in native tests.

No production SDP action is enabled. Generic CryptoEngineAdmission does not independently
check actual Actor MLS/room/watch state; upcoming SDP engine admission must repeat those
checks under its own scoped final fence. The browser's generic response ceiling remains
too small for maximum SDP Input. Native Result, complete browser/RTC memory composition,
HIGH/Open native race coverage, relay and independent physical acceptance remain open.

## Concrete Input publication and sender retirement (25 October; disabled family)

The native Input publisher repeats actual mounted-store and resumable state after its queued
wait, inside the UI commit gate. Generation alone is insufficient: store removal without
generation change must also refuse. It binds the same original Session, row, Action/intent,
SDK/PC and funding counter; final Root checks still own current MLS/room/member/policy.
Actual loan identity is rechecked after short guards, preventing an independently supplied
same-intent Action from supplying different input. Data custody retains original bytes and
UI/physical exclusion through HTTP collection; it contains no whole-ledger or payment cycle.

An RPC reply may be collected before its sender retires. Historical Clock observations
must not race the sender's retained actual UI guard. The original producer therefore waits
on its SAME bound Task counter, without Clock or another Actor query, until other IO has
retired. Registration and physical-request exclusion stay intact through that wait and
unwind. The test-only FIFO barriers model actual Actor sender retirement, not a timeout.

A separate earlier Begin boundary still acquires UI custody before queued Root factories
observe Clock. This remains a pre-enable blocker; the new wait does not correct it. No
production SDP ingress is enabled, no complete browser/engine/RTC ownership composition is
claimed, and native Open/terminal/teardown adversarial coverage remains incomplete. Physical
audio/network acceptance still requires independent devices/networks unavailable here.

## Scoped SDP input freshness and custody (25 October; staged)

A retained PC/Ready intent alone cannot authorize SDP input. The new scoped Root admission
resolves the SAME registered Action and intent on the actual participant and compares the
actual MLS context with the paid Actor view. Final Engine -> input -> Group/Policy admission
uses only try-locks; terminal or settled history wins before current refusal. An unreconciled
MLS epoch change, original room/call/pair revocation, PC closure or expired Action refuses Data.

Original Action time is observed again after callback-bearing Actor preparation. A signed
incoming packet can expire earlier than Ready; only checking Ready at the later time would
admit expired input. Clocks remain outside native publication/Engine/Group/Policy guards.
The immutable admitted loan retains original paid bytes, including through later End; it
creates no crypto/RTC authority. Future native publication must keep the real UI commit,
physical position, exact row counter and independently paid response through collection.
App's ordered raw/queued aggregate keeps arguments paid even if Clock/refusal hooks unwind.
Actual native publisher/queue/output/Lock integration is still unimplemented; the production
SDP family remains refused. No wire, persistence or group/copy limit was widened.

## Staged SDP control boundary (25 October)

Private framed SDP controls retain exact original Session/parent/PC/purpose/body bindings.
Published or uncertain history never re-enqueues a producer. Premature HIGH Seal installs
no row, and callback-bearing history cannot lend a stale time sample to final admission.
Absent-purpose close is a purpose fence, never engine/SDK/storage drainage. The new bounded
context query is read-only existing Actor infrastructure, not effect or publication custody.
Production SDP action admission remains closed; this checkpoint establishes no RTC/media,
original-key browser execution or independent physical audio/network acceptance.

## SDP metadata-only result recovery (25 October; inactive transport family)

Original Open history requires no caller plaintext or reconstructed output. Root returns
only its existing terminal receipt and same fixed delivery observer; accepted/rejected
results cannot manufacture each other's delivery. Original time is sampled before Engine,
and contention is Capacity rather than a false negative. Native authenticates the exact
Session/parent/row before observation and rechecks Action allocation and receipt identity
afterward. Historical Applied/Admitted observations never grant another RTC invocation.
The separate v8 decoder snapshots expectation properties once, rejects noncanonical flags/
padding/cross-purpose records and retains no caller object graph or response backing.
Production SDP action admission remains refused pending the full HTTP/private SDK vertical.

## Native SDP producer cancellation and retry (25 October; inactive HTTP family)

A lost waiter is not cancellation or no-publication evidence. The paid native producer
exposes no raw task handle. Its queued command retains original body/metadata IO and actual
UI/physical publication custody; the canonical outcome recovers the same Action if the
observer disappears. Constructor failures also require this order: an ordered guard exists
before the first fallible operation, with Writer then Registration before body/physical/task
retirement. Partial metadata admission must not publish idle while the real worker remains.

Live retry uses the same row/outcome/body/Session/intent under original current/deadline
checks, and only after explicit Idle/NeverEntered/Capacity evidence. InFlight/Uncertain and
other refusals cannot re-enqueue. A same-Phase buffer on another native collection counter
is insufficient; zero-copy transfer and the producer both verify the exact fixed funding.
No capacity, deadline, slot or profile resets are introduced. A closed attached action still
requires Root's genuine unstarted retirement or actual engine settlement and receipt ACK.
These private leaves do not establish production HTTP, SDK/RTC or physical acceptance.


A missing first Offer/Answer receipt reports temporary Capacity only for the same current
original pair/room/intent within its unchanged deadline. Exact known Action recovery stays
before current refusal. A known receipt with absent input is still Unauthorized; consumed
or expired data is never reconstructed. Delayed P2P arrival can therefore retry the original
native Open row without weakening authentication or creating another round.

## Canonical outcome and native compaction (25 October; no live HTTP/SDK dispatch)

A fixed fee or same Phase cannot authorize a newly substituted outcome. Final native
installation compares exact intent/funding/body after shared-index uniqueness and allocates
one slot only then. Writer handoff checks that exact slot and PreRoot state; native capture
checks its actual published Arc. A changed SDP producer is refused before publication.
The previous post-publication mismatch fixture intentionally changes to test this stronger
contract; real admitted-engine settlement and late positive recovery remain covered.

Native reads positive outcome history outside guards and preserves the same Action before
fallible attachment. Pair pruning/End cannot remove it. A negative is checked freshly under
Index/State only after original IO CLOSED+zero and actual worker/observer retirement. An
entered ambiguous call stays unresolved. A reservation racing closure cannot return a
usable new Writer after the closed check; a pre-close returned Writer remains InFlight
until actual retirement. No absent Root action can acquire invented settled/ACK history.
The unchanged fixed fee pays Row/outcome/candidate/writer/history allocations, without a
Phase/Row/Copy/publication backedge from the outcome. Its real Action owns its separate
Root payment. Compaction retains the same fixed outcome and destroys variable owners
outside native guards.

These APIs alone do not provide an async SDP wake protocol. Production submission must
keep a real worker or original bound IO until its Writer retires; bare Writer Drop has no
Notify callback. Notification-only SDP waiting is still refused. HTTP/SDK/RTC activation
must not precede that worker/collection integration and full final acceptance.

## Lost SDP publication replies (25 October; production row integration pending)

Actor timeout, waiter loss, Pair pruning and End cannot prove that an action was absent.
The original fixed outcome retains the actual published Action independently. Its affine
Writer records success in Root's infallible tail before activation or input destruction;
ordinary prepublication Err is explicit negative evidence for that invocation. Unwind
after entry stays uncertain, including after native IO closure. No general attempt refund
or new publication authority follows from this history.

An irreversible intent profile excludes unrecorded factories once a validated recorded
candidate selects its path, and excludes later recorded candidates after an unrecorded
final admission wins. Cached paths check the same profile. Native still must enforce one
canonical slot per purpose and closed admission, actual worker/IO completion and Root
engine/ACK gates before using a negative for compaction. The production native integration
is unfinished; current tests exercise trusted Rust Actor calls under actual TCP PC custody.

Queued recorded calls own Writer within the whole Command before its paid Work. Both
oneshot halves retain Work. This ordering also holds for never-polled futures, failed or
cancelled sends and abandoned Actor commands. After destructuring, Actor explicitly drops
Writer before completing Work. Otherwise a synchronous final IO wake could observe stale
InFlight forever: Writer itself invokes no callback or later notification under Root locks.
The outcome retains no native Row/Phase/Copy/publication guard; its actual Action can still
own separately paid Root input until genuine settlement. Neither fee nor intent owns a
backedge to the outcome. Browser SDK/RTC and complete native slot graph remain pending.

## Staged native SDP intake (25 October; no live action/RTC dispatch)

The larger HTTP syntax ceiling is not permission to allocate/read that body. The service
currently refuses the whole staged SDP family before nonce debit/body reads. Closed opcodes
and classes prevent SDP from entering generic Data or confirmation parsers. The capacity
leaf separately binds actual selected allocation, indexed parent, stored Session identity,
key/SDK/PC and Phase. Its affine permit fixes the ENTIRE canonical Header and actual physical
position. Fresh original Runtime clock samples outside guards precede funding/copy/Vec;
an armed observer alone cannot replace the original finite PC deadline.

Concrete bound Copies retire bytes/publication/credit/Phase position before their independent
bounded IO counter. CLOSED+zero is irreversible, distinct from momentary zero on an open fee.
Whole finalization checks it; storage Drained cannot overtake the counter retirement gap.
Counter notification and credit/publication destruction run outside native/Phase guards,
including unwind. Fixed history funding has no Phase/Row/Copy/publication backedge.

These leaves do not issue action rows, prove SDK execution or enforce one RTC invocation.
The future adapters must persist Pending before Actor handoff and retain returned original
Actions before fallible current/attachment checks. Return closes only its purpose, without
revoking sibling work or inventing engine/ACK/SDK drainage. Private browser producer and
live V2 selection remain disabled.

## SDP Actor publication lifetime (24 October; no new renderer endpoint)

A submitting worker, waiter or socket can disappear while an independent Actor still owns
its command. Actual SDP body/metadata Copies therefore retain the original native publication
guard, not a copied session/open flag. The actual UI commit and physical position survive
queued work and uncollected results. They grant no effect authority. Every typed command
checks actual intent provenance and Root repeats current Actor/room/epoch/call/PC checks.

The publication custodian owns a separate original TaskCopy which cannot receive a keepalive:
the direct Publication -> funding Copy -> Publication cycle is unrepresentable through this
API. Body/RPC Copies may retain the custodian, which must not own those bytes/RPCs in return.
Permanent native history must retain neither. Destruction stays outside native/Root/Phase
guards; publication Drop may enter native locks. Bytes disappear before their Copy releases
its keepalive reference and own credit. Actual last publication destruction may happen later,
covered by its separate TaskCopy; Phase drainage waits for every actual Copy. A result
observation or timeout proves none of
these. The future native SDK producer and its complete worker graph remain unimplemented;
this custody mechanism alone is not authenticated admission or proof an RTC SDK ran.

## Applied delivery and HIGH Answer (24 October; no SDK attestation)

Signed Offer header admission alone cannot issue an Answer. The private HIGH factory requires
the actual accepted Open, SAME fixed delivery/admission/intent and monotone Applied history,
then repeats current original Actor/room/epoch/PC gates before publishing its action/draft/
sequence. Generic protected round reservation is closed even after Applied, preventing a
header-only or generic-ledger bypass. Equal serialized Offer/round labels do not establish
allocation identity. An old admission retry cannot undo Applied or reset the original round.

Applied is supplied by a trusted native completion API; its private authenticated browser
producer does not exist yet. Thus these Root checks establish ordering/recovery, not proof
of SDK execution. That producer must wait for the original successful SDK promise, preserve
one SDK-started latch and retain actual native/browser/PC owners through real destruction.
Failure/End must close the persisted phase, and cannot infer drainage or renew round1.

## Typed SDP action and Answer boundaries (24 October; Root integration only)

Original PC/Ready/round/Offer identity is attached to typed SDP actions and their outgoing
packet/Source authority. A direction issue can allocate only one fixed binding, and builders
must consume that exact binding. Changed Seal plaintext cannot recover the original action
after input compaction. Neither PC closure nor engine settlement re-arms a direction.

LOW cannot issue its first Offer through generic inactive lenders. A private affine loan
uses the original prepaid claims; final origin admission publishes role/sequence/action and
future Answer namespace before activation. Protected Answer intake validates the original
signed peer/Offer/round and frozen direct/helper route. Exact receipts precede replay/token
checks and retain no Exchange, Workflow or plaintext. Installed HIGH PC closure also refuses
first-Offer admission. Actual phase-close notifications and original Ready deadlines bound
receipt waits; closure never refunds held packet/engine/transport work.

The native protected-pair transaction selects its PacketLedger CompleteSdpV1 profile together
with LocalJoin.protected_epoch. Otherwise confirmation/Ready could succeed while SDP retained
the old mode. Compatibility registration remains distinct. Root integration tests exercise
this real creation path, not a manually profiled pair.

The new SDP result transaction captures original Clock observations before Engine, then uses
only try-locks and pure current-owner checks through Group/Policy. Both terminal recovery and
new receipts use those captured samples. Root Open separately records closed authentication
failure or invalid UTF8 as immutable Rejected without delivery; successful Open consumes the
original token and publishes one fixed delivery observation atomically. No plaintext is retained
by Root. Recovery returns the same observation after consumption/compaction and cannot restore
current permission. Fresh Root delivery admission requires the original Actor, room incarnation,
epoch, call, admission and PC. Its idempotent historical latch cannot enforce one SDK invocation
alone: the original native row and browser inbox must retain one SDK-started state across lost
replies and remounts. Their implementation remains open. Neither PC.close nor a terminal receipt
proves that SDK strings, descriptions, continuations or retained PC references drained. No
operational voice/relay or native/browser SDP-body authorization follows from this Root slice.

## Initial SDP-intent closure and lost replies (24 October; consumers pending)

Control14 authenticates original Session, full parent/action, handshake, key, storage and exact
SDK generation/proof before returning history or closing. Root derives Ready and role from its
actual original protected Pair; matching serialized labels cannot adopt another key or phase.
A current/expired historical intent cannot create a fresh generation or renew its first deadline.
Every eventual SDP/RTC effect still needs its own current native admission; none is exposed yet.

PC Close persists Phase closure even if an Actor reply is unknown. SDK Release and fresh PC
begin share the same row fence: Release-first refuses later admission; PC-first closes the
original phase before Released. Closure does not prove actual worker/SDK/engine/Copy drainage.
One shared original Copy pays queued Command, receiver and completion until both channel sides
are destroyed, including synchronous receiver finish before Sender::send returns. The fixed
Root intent has no Phase/row backedge and cannot retain a variable custody cycle. Native TCP,
whole-graph and browser RTC evidence remain separate required acceptance boundaries.

Browser ABI25 latches the PC duty before any admission callback, including Clock/crypto/fetch.
Any refusal may follow native publication and is never absence/release evidence. Only exact
authenticated version7 Closed clears the duty; unknown admission can close without a PC proof.
Admit rechecks owner currency through the original framed path; Close is cleanup after End.
End joins actual IO before PC/SDK/storage/key cleanup. Identity/Ready/role/profile observations
cannot replace one another and retries only shorten the conservative request-start deadline.
No effect/grant accessor or RTC constructor is exposed. Fixed history stays on the separately
paid64KiB subtree, and incompatible retained ABI24 cannot spawn a second execution pool.

## Ready scheduling and release ordering (24 October)

A renderer cannot turn Current key retention or local old-work drainage into early64KiB SDP
storage. Native records actual HIGH/LOW core drainage on the original Session/parent KeyClaim
before opcode12 can allocate. Fixed progress has no live SDK/RTC or fresh-round authority.
KeyRelease validates all original proofs, then atomically closes the same Root successor gate
BEFORE publishing Released. Workers parked at Actor waits and Source final admission cannot
publish from an earlier Current observation. Cancellation does not refund real Lower/SDK owners.

Ready's allocation-bounded validation compares actual current MLS epoch/policy/local-own-leaf
with the paid Actor view. Existing mutation hooks retain immediate revocation on successful
and partial-error transitions; validation never reconciles an old grant into renewed authority.
Directory mutation hooks observe local/gossip/catch-up changes before later awaits, including
prefix-applying failures. A current-member descriptor alone never establishes a helper: exact
bound proof, unique current-member peer relation and actual connection lease are required.
Helpers need not join the call. No compatible-version advertisement or live V2/RTC/media claim
follows from connected membership or this initial finite Ready progression.

## SDK custody cannot be erased by storage or transport cleanup (24 October)

Native SDK admission resolves the actual original Session/KeyClaim/storage proof and records
one paid inert candidate before final UI/selection/route admission. An unpublished candidate
blocks whole drainage until Drop. An installed obligation requires its exact SDK generation/
proof Release. Physical HTTP collection, KeyRelease, old expiry and storage state3 cannot
assert SDK drainage, including through orphan GC. Fixed custody retains neither Row nor
Phase/Session/crypto lane, so process shutdown need not await a dead WebView's impossible RPC.
No original-realm destruction proof is wired; abandoned fixed custody may remain until exit.

Browser24 installs its separately paid64KiB pending intent before RPC, preserves uncertain
identity across End/reload, and joins actual admission WebCrypto/IO finally outside the shared
lane before native SDK/storage/key release. A late Held cannot reopen local effects. SDK
custody is not an RTC grant; no generic callback/PC/SDP use is exposed. Application graph
inventory excludes opaque SDK/GC/OS heaps. Actual RTC/string/engine coexistence, native core
composition and live V2 remain unimplemented and must not be inferred from these releases.

## Native SDP storage authority and cleanup (24 October)

Equal peer/epoch labels cannot construct SDP storage custody: Root requires the actual
EstablishedKeyCustody PlanBinding, and native admission binds original Session, full parent
RowId/stored Derive purpose, action, handshake and KeyClaim proof. Preparing is inert; neither
Funded nor historical recovery authorizes SDK, key use, packet publication or RTC effects.
Original call/pair/epoch/whole-plan closure fences the paid observer irreversibly.

The fixed preparation marker precedes allocation, preventing Release/GC from claiming drainage
while a worker is still preparing. CloseTicket performs notifications/reserve return outside
native guards on normal return and unwind; quiet collection resumes closed intents. Real copies
remain charged until destruction. Before SDK admission, independent browser-SDK obligations
must gate normal finalization AND orphan GC: HTTP Session collection is not proof that a live
RTC promise drained. Opcode13 now enforces independent custody as described above;
actual RTC promise/effect integration remains unimplemented.

## Authenticated SDP round/profile isolation (24 October)

A delayed authenticated offer must not enter a replacement native receive promise. Protected
Ready now uses explicit body6/profile1 and a positive native u64 round number (initial1 only); Offer8/Answer9 authenticate its exact native Ready ID
in signature and AAD. A peer-supplied round is only a label until compared with the original
HIGH native publication or LOW native admission. Helpers enforce the same frozen helper list
and cannot upgrade old body5 to6. Old grammar still decodes for compatibility, but protected
endpoint admission refuses it. Unknown profiles are closed parse failures.

Native protected selection pins the pair's complete-SDP profile before capacity admission.
Retirement or memory pressure does not restore ordinary ICE/SDP/Bye writers. Wrong rounds
cannot use prepaid receive verification or the reserved Root namespace exemption, nor consume
replay/token/origin/receive state through ordinary verification. Original keys, sequence and
replay domains are unchanged. This leaf does not authorize browser SDK effects, renewed rounds
or media forwarding. Those integration boundaries and physical acceptance remain outstanding.


## Retention-only original key adoption (24 October)

Copied Finish metadata, a local Established boolean or a Current key receipt cannot authorize
SDP/RTC. First native key adoption requires exact opaque original Root Finish/PlanBinding,
finite original native time, original unreleased Claim/session/parent action, no final intent,
local actual drainage and final UI/selection/route gates. Recovery creates nothing and runs
before expired-window/UI checks so lost replies remain cleanable after End. Whole-plan close
and original epoch/session/policy/call/pair revocation end the Root retention observation.

Separate old/new release obligations block normal finalization. Actual dead-original-lease,
same-session physical collection and Root-drain evidence remain necessary for orphan cleanup.
Browser quarantine precedes its adoption RPC and retains only existing paid keys/history.
Unknown replies never rederive keys, reset nonce counters or grant SDK work. End closes locally
before delayed replies; authenticated Closing/Released are terminal. Actual SDK/continuation
finally gates old buffer return. Broker23 refuses older retained instances; HMR cannot silently
keep the old expiry lifecycle or allocate a second pool over its unresolved work. Independent
SDP authorization, round isolation, media relay and physical acceptance remain unimplemented.

## LOW causal Ready and exact retry custody (24 October)

A signed Ready alone cannot advance an ordinary/unconfirmed pair. Root requires its actual
original protected LOW native Finish identity/hash, epoch/joins/keys, native room/call/actor/
member/policy/session gates and the exact frozen helper route. Shared immutable-ID classification
precedes the final origin transaction. A fixed plain-funded1600B history receipt retains no
Workflow/Exchange/action/input/keys and drops original paid provenance LAST.

The unpaid selector parses only bounded borrowed/fixed fields; it creates no helper Vec and
certifies no signature. Both pre-transfer Workflow and post-transfer exact Ready retry lenders
still require normal request/process work, authentication, routing and native admission. A new
helper's ordinary requester fee cannot be bypassed by protected Crypto. No ACK or local Finish
can fabricate LOW readiness, refund attempts or renew its immutable Ready/Finish bounds.

Only exact native Ready stores the old-Source stop marker; packet revocation/destruction follows
outside final guards. Actual verifier/reply/handoff/Lower owners retain their real custody.
Extraction moves the same idle lane and action slots; it never infers drainage from weak-zero
or closes Await merely to clear Finish. Generic SDP/RTC stays inactive pending original-key
browser adoption. Operational progression, relay and physical acceptance are not established.

## Ready Source authority and transport acknowledgement (24 October)

A copied Ready or capacity owner cannot create Source authority. Only its original native
signed cache, installed receiver/intent and exact Root receipt position issue the private
binding. Its original call, epoch, room, helper choice, signature and stamping clock remain
current checks. There is no ordinary budget fallback. Rejected queue preparation and lost
replies cannot redraw identity/deadline or refill attempts. Direct/helper ACKs cannot complete
causal readiness; three exhausted live attempts remain recorded to prevent re-admission reset.

Actual first-Offer token/event/history publication precedes activation. Its receipt-position
observer, native closure and strict timeout cancel pending Ready work; cancellation is not
proof of acceptance. Native Source and final ACK checks sample clocks before nonblocking
Group/Policy guards. The response-only check rejects driver-bound tickets before callbacks;
it does not replace incoming driver admission. The original paid receiver/Producer remain
owned by actual Lower/request-authority lifetimes after record collection. The full Source
map/set graph and observer are included in existing32KiB capacity (32,599B declared peak).
Application Ready scheduling, LOW/browser SDP/RTC, relay and physical acceptance remain open.

## First-Offer native custody and recovery (24 October)

A signed packet/valid forwarding permit alone cannot activate protected HIGH. Native admission
requires the original confirmed pair, installed receiver/Ready intent, current native call,
room, actor, policy, epoch and the frozen helper selection. This helper restriction is enforced
again at final admission and cached recovery, even when ordinary Crypto verified the packet.
The shared immutable-ID classifier runs before replay/token preparation. One prepaid namespace
position prevents ordinary intake from stealing promised receipt capacity. Every fallible gate
precedes the final original-issuer debit; its apply tail publishes native token/input/replay/
OfferId/fixed history before activation. Lost replies cannot issue another input or token.

Fixed admission history has plain prepaid retained funding and no Exchange/receiver/input/
Workflow/progress-backed-credit ownership. Expiry/revocation removes native progress holders,
while real external inputs keep original capacity through actual Drop. No earlier-generation
call, session or epoch can revive that work. The native deadline is capped by original Finish
until authenticated browser SDP key-phase transfer exists. Native admission establishes input
custody, not successful decryption, RTC connection or audio. Ready transmission/application
activation stays off until causal Source, LOW Ready and browser consumers are integrated.

## Prepared receive custody does not activate SDP (24 October)

HIGH's bounded receive owner holds an actual original incoming slot and RemotePacket payment
outside Exchange. Exchange stores only observers, avoiding a self-custody cycle. Preparation
borrows that sole slot; rollback destroys old input BEFORE returning it, so concurrent callers
cannot overlap two payloads under one payment. Retained input keeps actual capacity through
last Drop and cannot rearm a spent claim. Original metadata limits remain unchanged.

Only the original cache's affine SignedReadyStamp can prepare a Ready intent marker; final
native current-owner/room/member/epoch checks precede its infallible publication. The marker
is not an origin debit, endpoint admission, token, AEAD result or RTC grant. A bounded peek may
select existing first-Offer verifier capacity, never authenticate input. Normal work budgets,
signatures and native final admission remain mandatory. Clock callbacks run outside native
guards; busy views refuse without waiting on an aging time sample. Generic lenders remain
inactive and production scheduling stays off. Causal Ready Source and native token/receipt
publication must be implemented before this intent can become a transmitted readiness promise.

## Inert Ready artifacts cannot promise receive readiness (24 October)

The separate Producer's native cache/Source/Lower/Crypto capacities are quotas, not effect
authority. Actual credits keep the original Exchange charged through last Drop. Affine paid
construction and an unforgeable exact-Exchange quota permit prevent raw constructor/lender
bypass. Producer stores no credited cache or child owner; the one-way ownership graph cannot
keep itself alive. Quiet native cleanup releases cached artifacts while real credits remain.

Only actual HIGH native Finish plus original call/epoch/native actor can prepare the cache.
Helper choices come from the actual native member view, not a permissive convenience callback;
changed retries fail before touching new origin rows. Preparation cannot reset rate buckets.
Signed-object construction checks its supplied signer against itself, so the cache separately
requires the original announcement identity. First fields freeze before signer callbacks and
survive failures. Both strict native monotonic time and original Finish bounds remain mandatory,
including wall rollback, signing delay, session close and final native-lock contention.

An inert signature alone authorizes no transport. It is not exposed to published Source
packets and cannot activate generic Exchange lenders. Ready publication must still install an
actual bounded receive owner and commit a marker after fresh native authorization. LOW causal
admission, SDP/ICE/RTC and relay remain open. UI V2 remains unavailable.

## Occupied original packet reservations (24 October)

All three retained HIGH Proof attempts may occupy every original outgoing claim. Successor
capacity must therefore move the original parents, retire obsolete caches, and split after
actual return; it cannot refund and reacquire from the shared table. Partial splitting is
rollback-safe and closes no live original parent. Unused closing rights return on ticket
abandonment. Actual successor slots retain Exchange even after payload custody disappears,
preventing premature whole-plan cleanup. Both direction lenders reject prepared-but-inactive
owners without consuming claims. This is capacity enforcement, not Ready, SDP/ICE or RTC.

## Ready prepayment cannot authorize a transition (24 October)

The new32KiB subtree is paid before successor extraction and remains inside original
SuccessorCustody. It shares existing Crypto/Lower lanes and creates no work positions. Dedicated
capacity-only Producer lenders now exist while generic SDP/effect lending remains inactive.
The maximum wire/declared peak and wrapper checks establish capacity, not protected receive
admission or RTC readiness. Native current-helper row preparation exists above. UI V2 remains off.

Prompt old-Workflow drainage removes only HIGH confirmation caches after actual native
Finish-open and permanent old-phase closure. LOW local Finish is not evidence that Ready
arrived. Source keeps actual flights/Lower owners; externally retained actual credits also
delay the original destructor witness. Exact original call/plan checks protect PacketLedger
cleanup, while incoming identity relies on the enforced one protected chain per handshake.
Counters, replay, immutable Finish and fixed result/admission histories are never reset.
This private cleanup runs outside Group/Policy, where destructors may safely return credits.

## Successor custody cannot outlive reported parent cleanup (24 October)

The original fixed binding closes successor admission before old Workflow retirement.
Preparation publishes one affine busy guard under the same Control fence before any
successor payment. Therefore a racing close cannot observe old Workflow drainage ahead
of an in-progress preparation. Failed payment and unpublished abandonment return actual
credits before releasing the guard; successful transfer carries it through the extracted
ticket and Exchange. Its last-field publisher follows actual resource/metadata destruction.

Native Parent Final and abandoned-browser GC use this combined witness independently of
browser Claim Release. An idle original parent retains only its fixed binding, never a
successor Arc/large weak allocation or a cycle. Old Workflow drainage is deliberately a
different observation and grants no readiness or new work. Future Ready/network owners
must preserve this same lifetime; they remain unimplemented.

## Original key custody cannot revive confirmation or authorize RTC (24 October)

Opcode10's first Claim requires actual original Session/plan/action/Finish identity and
current native UI/selection/epoch admission. Clock sampling precedes only try-lock final
gates; native does not wait with an aging remaining-time sample. A borrowed Claim freezes
new confirmation children and blocks normal final delivery until exact Release. A lost
reply after End remains recoverable as Closing history, never renewed custody. Equal
public Session fields do not substitute for its original allocation. Independent forced
GC requires exact physical collection, dead lease and actual Root/last-owner drainage;
it does not fabricate browser Release, terminal proof issuance or ACK.

Only fully authenticated native Finish Input can arm Broker22's provisional key custody.
The original confirmation deadline remains immutable and gates all old SDK/admission work.
Keys/counters/payment are retained once through actual SDK/IO/result/Return and native
Claim. A local accepted receipt is not required to recover an ambiguous native Finish.
Native absolute time stays opaque; request-start plus remaining time only shrinks the
first local ceiling. End/expiry drains real owners and exact original-session cleanup.
No extra key derivation or SDK lane is created. Browser inventories bound application
payloads/wrappers only, not JS/SDK heap or RSS. Whole-plan successor cleanup is implemented
above. Causal Ready, SDP/ICE/RTC, multi-peer and relay authorization remain unimplemented;
UI V2 is off.

## Inactive high successor cannot authorize SDP (24 October)

Original HIGH Finish-open may prepare and extract only its own affine capacity. LOW local
seal must not extract: that closes the old chain and would strand Finish delivery. The
successor privately retains original PlanBinding/call/pair/epoch/window provenance; expected
old-phase Closed is deliberately distinct from a live original actor/call/pair. Historical
FinishEvidence never authorizes this factory. No activation method exists, and all existing
Exchange lending surfaces require a pure activated observation which remains false here.
No inactive owner is installed in PacketLedger.sdp. Native Pair housekeeping and Pair Drop
own expiry/cleanup even when registry publication failed or an observation survives.
Browser original-key transfer, Ready authentication and RTC dispatch are still open boundaries.

## Retained phase identity (24 October)

Competing SDP preparation cannot replace the registered Exchange while any original actual
owner survives, including closed/prepared/Lower custody. Same-object registration is idempotent;
foreign pool/group registration refuses. Exact destructor cleanup cannot remove a successor's
index or leave a dead weak allocation retained by unrelated group credits after metadata refund.
This is resource ownership enforcement, not Ready, SDP authentication or RTC authority.

## Finish custody cannot renew protocol authority (24 October)

Actual protected Finish publication records native signed ID/hash and arms one30-second
transfer window in original fixed history. The Open/Await/Closed CAS orders both collectors
and explicit closure against publication; a refused arm changes no token, signed packet,
promotion or terminal result. History recovery cannot rearm. Native actor/session/policy
revocation cells and the protected pair gate remain original allocations; their complete
small bodies/Arc headers fit the fixed2KiB allowance. No weak actor allocation or Group/Source
graph is retained after its own payment drops. The epoch cell changes before fallible roster
updates, including unrelated additions that leave both endpoints present.

This preserves capacity only. Every old action, packet and Source keeps its original deadline
and attempts. No Ready/SDP/RTC authority is issued. Permanent capacity pressure may prevent
later readiness before bounded expiry. Future Ready/adoption must explicitly check its
original monotonic expiry and current native authority; a live capacity flag has no Clock.

## Ready codec does not admit a pair (24 October)

The new high-signed Ready header authenticates metadata, including exact epoch, original
Finish identity/hash and immutable helper list. Helpers may acknowledge bounded forwarding
custody, but both endpoint intake paths refuse Ready pending its exact protected admission.
A generic public receipt must never stand in for that transition. Future native Ready Source
must ignore endpoint transport ACKs as causal completion and require the authenticated exact
low-issued Offer witness. The codec exposes no SDP/ICE plaintext, key or RTC capability.

## Successor capacity is not readiness (24 October; integration in progress)

An original ConfirmationControl may extract its idle Crypto lane into an opaque affine
ticket after separate payment. It cannot authenticate Ready, sign, compute, dispatch SDP or
authorize RTC. Control/WorkflowState fence all old borrowers against extraction; an actual
preflight credit or handoff refuses transfer, and old input/Lower ownership still controls
retirement. Nested action reservations keep original pool identity through actual last Drop.
Future adoption must validate the actual original plan, pool, group, pair/call allocations,
epoch and causal Ready under final native authority. Equal metadata is insufficient. That
adoption and the bounded AwaitReady deadline are not implemented by this capacity leaf.

## Automatic original-work consumption (24 October; validation in progress)

Broker21's consumer requires the actual accepted key/channel and authenticated Ready. Native
metadata remains untrusted selection data: closed decoding and original authenticated action
adapters independently enforce purpose/parent/input identity. It pins one parent and exact
child handles; historical receipts never recreate keys or confer RTC permission. Admission
rechecks non-callback state after potentially reentrant owner predicates. One paid scan/parent/
child/task/wake replaces queues; Pending slots cannot enter the completed bitmap. End stops
adoption synchronously, joins actual read/attempt outside the physical lane, then uses original
SDK/cleanup custody. Stopped observers drop their callback/descriptor graph before close resolves.
Structural16KiB metadata accounting excludes opaque JS/SDK/GC allocations. Background timer
throttling and the original pair deadline remain live integration constraints; no deadline or
attempt budget is renewed to hide them. SDP/RTC/multi-peer/relay activation is still unavailable.

## Unseen native work at End (24 October; validation in progress)

Independent native production can create work before a browser descriptor exists. End alone
does not prove its engine unstarted or permit native blanket settlement. After actual known
SDK/RPC drainage the retained original browser authenticates metadata-selected history and
closes that exact work without Input or new crypto. A separate first-effect fence is ordered
against native publication by the original UI commit while Control routing remains available.
Normal closure cannot bypass an attached parent's final proof/ACK merely because Root drained.
Lost replies retain one deferred parent/current descriptor and any exact issued proof; children
are scanned before retrying a blocked parent. Metadata16KiB plus encrypted control8KiB are
prepaid before setup ACK; these are application graph bounds, not framework/SDK/GC/RSS claims.

Reconnect capture serializes current claims, sealed merge and live command enqueue per numeric
server ID, rechecking local permission after waiting. The lock grants no dial authority: current
membership, signed descriptor/endpoint binding and route parsing still apply at actual use.
An old asynchronous capture must not erase a newer saved direction or enqueue its stale live
vector afterward. HANDOVER distinguishes source-confirmed race and observed full-run failure.

## Application-bound handoff effects (24 October; validation in progress)

Authenticated loopback action/final dispatch and bounded native maintenance now exist in
ordinary application construction. UI V2 activation remains unavailable. The local Origin,
MAC and AEAD checks do not replace original grant/selection/parent/action, current generation,
route or Root authorization. Impossible authenticated class/length/logical combinations fail
before body allocation/counter debit; malformed admitted plaintext never refunds counters.
Status-only construction has no weak application Context and cannot dispatch these effects.

Native discovery snapshot permits use the original Resources/scope. Their affine payment
follows both caller waiter and actual Actor command/output, including stop/caller loss. One
paid native position includes parked discovery and final publication, so a slow old Actor
cannot occupy the Host scheduler or adopt a replacement join. Only actual authenticated Root
actions contained by the original plan can create Incoming children. Pending without a
publication cannot be retried from its role. A closed unseen parent records local preparation
closure; it never invents a receipt, Root absence or settlement.

Ordinary browser Derive Return retains actual SDK/settlement/Control ownership. End fences
new flights and awaits an admitted Return outside the shared execution lane before clearing
keys/unlinking history; activity must reach zero before collection. This preserves confirmation
keys only. Local Finish sealing is not remote Finish acceptance, and neither a historical
receipt nor pair status authorizes SDP/ICE/RTC. Those factories, causal ownership transfer,
browser/RTC budgeting, multi-peer reclamation and scoped media relay remain open boundaries.

## Historical work metadata IPC (24 October; inactive integration)

The new main-only read returns public original-channel work metadata, including historical
peer/join identifiers, after End/lock so an owning browser can discover unseen Pending.
It requires the canonical registry's retained owner/executor allocation; equal labels in a
replacement/foreign grant cannot select its ledger rows. No secret, Input/result bytes,
SDP, key, live grant or native admission is returned. Approval/other windows lack capability.

One serial projection shares the original setup payment. Full bounded reply/serialization
inventory must fit8KiB; the JSON allocation cannot grow beyond2,304B. Holding a reply retains
only its actual paid native Row/parent and channel Row, not the process Ledger/index or
unrelated work. Main-window framework copies after body handoff remain outside that bound.
No factories, timers, roster scans, Actor awaits or new execution allowance are admitted.
An empty scan cannot prove an in-flight producer absent; Pending is not attached and local
ClosedPending is not Root/SDK drainage. Decoder hints cannot create incoming work or RTC.
Automatic production delivery/cleanup and native SDP authorization remain separate gaps.

## Native confirmation observations (23 October; inactive integration)

Pair status cannot be supplied by the renderer or reconstructed by running a pair factory.
The native query binds the actual grant allocation, original implicit watcher and exact
existing protected peer/join/key/handshake/epoch. A new MLS epoch cannot adopt an old pair
by changing only the query's epoch. The final original Group/Policy fence repeats current
actor/member/room/call/watch/pin checks after callback-bearing Clock/expiry housekeeping.
Final-fence contention is retryable Capacity, not missing membership: the preliminary
member predicate snapshots only the local/selected-peer booleans from the reconciled Actor
view and propagates errors. It neither copies the MLS roster nor turns a failed native
view read into pair retirement. Healthy polling neither renews time nor produces revision feedback.

An Established snapshot describes this endpoint at that fence. Sender Finish signing does
not prove remote receipt, and the query must not release Finish retry custody or authorize
future SDP. Discovery expiry alone does not end an established pair. Production delivery,
RTC admission and packaged WebView integration remain separate unimplemented boundaries.

## Native/Node fixture boundary (23 October; no production activation)

The real blocked-TCP single-pair fixture now uses separate actual WebCrypto brokers and
native-authenticated HTTP, rather than shared test AES keys. It requires real original
Derive and all six confirmation receipts plus exact ACK/settlement/Return and End/final
collection. This narrows the cryptographic interoperability gap; it does not establish
packaged WebView policy, live work delivery, RTC or audible media. The continuation adds an
independent native pair observation described above; its current validation is in HANDOVER.

The effect dispatcher now runs in application-bound builds. Only the negative Input
contention flag is cfg(test). That flag
holds the real server-map mutex after authenticated v1 Input selection, forcing actual
preflight Capacity before Work/Input/Actor admission, then releases it before transmission.
The Node oracle retries the same intake only after a fresh authenticated Capacity observed
during that attempt. No refusal or timeout manufactures drainage, receipt, grant or deadline.
Unexplained uncertainty fails with bounded operation/length/refusal-code diagnostics; no
payload, key, Input or Result is logged. Actual child/pipe/stderr/service collection is
attempted on failures too, with an acknowledged-wedge regression that rejects EOF as success.

The lost-waiter fixture observes the actual authenticated request sequence after preflight;
independently sampled Arc counts cannot establish that boundary. Its cfg(test) marker grants
no admission. Current Windows debug measurements fit unchanged payments: complete service
24,664B/32KiB and physical Control 12,228B/12KiB including the test-only observer. These inventory application owners, not arbitrary SDK,
allocator, OS socket, thread-stack or RSS overhead. Other layouts must still pass the same
runtime guards. Supported multi-peer composition remains unvalidated.

## Native-origin task custody (23 October; inactive integration)

Private native Derive production pays its complete preparation/task/output before any await;
it cannot borrow an occupied browser Control envelope or fabricate Header authentication.
The actual Route must belong to this Context's canonical registry, not merely share selected
owner metadata or even the same selected allocation. Final generation, server, selection,
grant and live Route checks still precede Pending/Actor admission.

This standalone path reserves8KiB once, including preparation. The physical factory keeps
its existing4KiB publication-only payment and separately funded browser preparation. The
provisional native4KiB inventory refused at4,456B; it is not fit evidence. The distinct8KiB
guard and ordinary admission retain the same512KiB group/2MiB process caps and work/row
limits. Additional native payment reduces available ordinary capacity, and does not claim
supported multi-peer composition. The focused run passes 282 tests; the complete measured
graph is 4,456B within the distinct 8KiB payment. Five actual blocked-TCP confirmation
scenarios also pass. These do not establish browser interoperability or live RTC.

One affine native-busy position shares the original Session admission/shutdown mutex. Closing
admission fences both native and physical acquisition; shutdown waits for both owners. Their
credits remain independent. The native task/output retains the canonical Route for registry
discovery and last-owner GC. Its payment and work retire before native idle is signalled.
The opaque observer permits await or drop-to-detach, never ordinary caller-triggered task
abort after an Actor command has been queued. This is normal lifecycle ordering, not a claim
of crash durability or recovery after arbitrary runtime teardown. Strict native Clippy and
checking pass. Complete native validation passes 768 tests, and native build and actual
application startup pass on runtime 7edf9192. No production effect dispatcher is enabled.

## Child Control construction and collection (23 October; inactive adapter)

Begin's separately paid8KiB worker is constructed in synchronous launch only after its
original payment; the fixed Control await retains just its actual JoinHandle. Child engine
admission finishes pure identity/history/reconciliation before constructing its pending
future. The full returned future/output remains additive with final admission and sealing;
the earlier synchronous graph includes its original Incoming, actual snapshots and output.
Current whole Control measures12,220B within unchanged12,288B; no Box, added cap or omitted
live owner supplies this fit. These are application-owner bounds, not stack/allocator/SDK RSS.

The lookup constructor grants no Work/Actor/engine effect. Actual first admission still uses
fresh original time and nonblocking UI/Coordinator/Route/Engine fences. Actual Begin task
payment lasts through output collection/sealing, and physical custody through CompletedReply
collection. Actor shutdown may independently release room-directory payments; regressions
pin exact task release separately and preserve fully dropped-handler/snapshot coverage.

## Binding preflight lifetime (23 October; inactive native adapter)

Native factories, Input, engine admission and Result resolve their original Actor in a scoped
context, then await its binding query with that Actor alone. Store and registry ownership do
not cross this pre-admission query. The original commit handle is obtained only after the
query; UI wait likewise holds no upgraded app context. Final preparation freshly upgrades and
repeats existing generation, selection, server/Route and grant checks. Clock sampling remains
after blocking preparation and before the unchanged nonblocking final engine fences.

Server-map contention and pre-engine resumable/store contention return retryable Capacity
before effects or engine charge. They preserve original authority/deadlines and never refund an
ambiguous network attempt. Parked-query/caller-loss, Input UI-wait and actual contention/retry
regressions pass in the272-case focused native run. After publication admission the actual
commit/paid work still orders lock against that work until it drains.

An abandoned read-only binding query can remain in the Actor's separate64-entry metadata
mailbox after its unadmitted Input handler is cancelled. Physical idle proves that handler's
payload/position collection, not dequeue of every read-only Actor command. This existing Actor
queue baseline is independent of the native handoff inventory; effect workers retain their
actual task/payment/physical ownership through query and publication/output drainage.

## Lost child Begin and fixed browser custody (23 October; inactive draft)

First Begin publishes one original prepaid purpose before any transport/SDK callback. Unknown,
Pending(row) and attached(row, action) remain distinct; a Pending row never supplies an invented
engine identity. Only an authenticated response on the same Session can adopt the original row
and exact action. Retries preserve keys, counters, claim and the original deadline.

After End, actual SDK/read/cancel drainage completes independently of native cleanup. The same
channel driver uses history-only Begin(false), then exact Pending Return or attached settlement,
receipt ACK and Return. A refusal never proves absence. Parent Plan-final still checks every
actual child and atomically freezes new adoption; only its exact final issuance/ACK covers an
unknown absent child. The Session request floor and physical ownership fence a delayed old Begin.
Fixed history bytes and global row positions remain charged until actual channel unlink and
owner retirement, in either order; local buffer drainage does not refund retained metadata.

Framed WebCrypto mocks cover lost Begin/Return/final replies, Pending adoption, End during actual
transport, changed rows and occupied-slot pressure. Combined native verification and the complete
native/WebCrypto/RTC path remain pending. Production effect dispatch remains disabled.

## Detached Begin waiting for UI admission (23 October; combined native draft)

Start/Respond/Incoming Begin may outlive its socket caller. Its common confirmation factory
must not retain upgraded store/server/Coordinator/registry references during a parked UI
commit wait. Initial binding observation ends first, leaving only the original commit handle,
selected/parent identity and already-paid physical/task custody. After acquisition, it upgrades
the original weak context and repeats native generation/selection/server/Route/grant checks
before reserving a child or reaching Actor publication. Lock can win without a late adoption.
The framed caller-loss test observes that actual commit wait and baseline store ownership;
it passes on the combined source, including the759-test complete native gate at9109f20d.
Native/WebCrypto integration remains separate acceptance work. No production effect opcode is enabled.

## Result preparation cancellation (23 October; inactive adapter)

Early Work/task ownership cannot authorize an Actor effect. After scoped binding observation,
only the original UI-commit handle and weak context survive its parked wait; fresh original
UI/selection/Route checks follow. One unique lifecycle custody then receives that actual
commit before a Body/Actor clone exists. Every early refusal retains physical/task payment
through completed-output collection. An ordered Worker prevents cancellation from releasing
physical busy before actual Work retirement publishes its flag/copy drainage. Tests block that
real retirement fence and inspect the actual destructor's Arc progress, with no simulated
success/drainage bit. Accepted/rejected framed Root results and caller-loss TCP tests pass;
this establishes no live browser/RTC, multi-peer or physical-audio claim.
## Known-child continuation ownership (23 October; inactive browser draft)

A renderer child descriptor cannot create a native plan, row or token. The original selected
channel, parent/purpose/action binding and native Input/engine/result checks remain required.
Only the same derived pair is retained; retries cannot recreate keys, counters, deadlines or
budget. Historical receipt recovery starts no crypto work and confers no remote/RTC readiness.
Actual read/SDK/cancellation drainage, native settlement and ordinary child Return remain
independent. A history query releases only its shared execution gate before waiting for linked
child drainage; its actual original driver/copy payment remains until that driver completes.

End refunds only unused fixed positions. An idle, historical or failed-read child descriptor
keeps its own original row claim even without an ActionRecord. A claim transfers once to the
same actual record, or releases only when that descriptor's retained history is collected.
No uncertain descriptor can free a global slot while retaining its application metadata.
Both deadlock orderings and claim-transfer/no-record cases have framed WebCrypto regressions.
These mocks do not establish native IPC, SDK allocation bounds, SDP/ICE/RTC or physical acceptance.

## Incoming Begin ownership (23 October; inactive draft)

A renderer role never creates a token or native action. The Begin worker retains the original
physical request through one paid native snapshot and actual output collection, so caller loss
cannot repeatedly free the same channel while old snapshots remain queued. Snapshot ownership
is affine and independent of the additional paid task; its real Vec/permit is destroyed before
factory admission. The worker retains weak native context, not mounted storage. Read-only
snapshot waits hold no UI commit; subsequent actual factory admission repeats current UI,
selection/server/Route fences. Known publication retries compare actual indexed parent/child
allocations and full purpose under one Index. They neither create an unknown position nor
require settled input to reappear in the rotating snapshot. No new effect opcode is admitted
in production. Compilation, composition bounds and new cancellation/TCP tests remain pending.

## Child result publication custody (23 October; inactive draft)

Child Input/engine/result requests resolve the same actual Session, indexed original parent,
selected owner, exact purpose and native action. Native Root input chooses role/direction;
pair-flight and action serials are different counters and cannot establish provenance by
numeric equality. Engine admission retains Clock-before-UI-commit ordering. First result
publication retains the original UI commit through the Actor turn and actual output collection.

The result bytes move from the authenticated request into the actual pinned Actor owner. Its
shared native custody retains that commit, unique physical position and original task payment
independently of the submitting worker. Dropping an RPC/worker cannot make lock or shutdown
complete ahead of the queued command/body. The pinned owner stays within Root's existing128B
owner bound; its additional shared allocation is separately paid/countable in the task's8KiB.
Actor-body metadata still uses the existing4KiB allowance. Local refusal before enqueue restores
the same original buffer; ambiguous publication never refunds a nonce, engine or attempt.
Compilation, whole-graph measurement and new barrier/Rejected-result tests remain pending.
Production V2/effect dispatch, browser/RTC composition and multi-peer acceptance remain closed.

## Confirmation metadata is not authority (23 October; inactive draft)

The separate child grammar cannot enlarge v1 handler/request state or reinterpret a parent
request. Closed purpose tags and role1..9 select historical metadata only. Exact original
Session and full selector first resolve the original Derive parent; one Index guard then
rechecks its slot/serial/Arc and the child's selected owner, exact purpose and strong parent
Arc. Equal public labels, foreign ledgers/Sessions and changed header rows do not supply that
provenance. No State/Index guard survives callback-bearing Root reconciliation. End/lock or
missing plan control cannot strand read-only history, while unknown history never rearms work.
The original Incoming retains its physical payment through reply collection; no new ordinary
capacity or data Phase is required. Child terminal operations cannot close/ACK the whole plan.
Existing12KiB Control and group/process ceilings remain unchanged; the current measured graph
fits with36B headroom. Actual child Input/admission/results and complete future/SDK/RTC custody
remain separate unfinished gates. No new effect opcode or live V2 activation follows.

## Plan-final intent after ordinary Return (23 October; validated inactive adapter)

Separate mode2 intent cannot upgrade immutable Phase Return to Retire. It binds the actual
original canonical registry/session, selected allocation, full purpose and RowId. Cleanup may
outlive the current call grant, but cannot create a factory, admit an engine or revive a join.
Both normal closures use the same original UI commit: intent winning blocks close until exact
final ACK, while close winning rejects new intent. Forced shutdown remains independent and
does not invent ACK or Root readiness. Admission pays its identity lifetime by retaining the
actual Session until fixed Row custody exists; bootstrap/Row collection retains its original
physical identity provenance. A prior foreign witness is cleared when new intent is installed.

The unchanged12KiB Control and2,304B native Row guards now include actual adapter futures,
Admission, retirement ticket, replies and identity. All251 focused native handoff and724 complete native tests pass, including the new guards. Mode1 wire vectors remain unchanged; mode2 requires explicit browser expectation and
a separate proof domain. The public listener still rejects effect opcodes before Data admission.
This draft grants no production V2, browser/RTC, multi-peer or physical acceptance claim.

The retained browser latches separate Plan mode only after authenticated definite mode1 refusal
and exact settled/localDrained history. It never treats loss, Pending or another error as permission
to replace an intent. All later issuance/ACK decode against the latched mode, retaining original
keys/counters/parent descriptor. Mode2 refusal cannot bypass native preflight or permit early key
collection. Broker14 rejects old HMR shape; tests use actual WebCrypto with a framed native mock.

## Native confirmation child checkpoint (23 October; inactive integration)

Child purpose reservation, original-parent retirement and publication/role claims share the
native Index -> parent -> child ordering. Only child -> original parent strong ownership exists;
a bounded indexed scan excludes open descendants before the parent freezes adoption. Equal
public metadata cannot substitute a foreign original Root plan. Root still authenticates and
rechecks membership, epoch, room, actual call and exact incoming token for every effect.

Known Root publications survive local attachment pressure or missing input. Exact retries reuse
that Action and original preparation, without another factory, deadline, nonce or attempt grant.
Outgoing description comes from the actual Root input outside native guards. Local Pending
closure remains explicit local closure, never Root absence or whole-plan drainage. Ordinary
compaction retains an actual settled/ACKed Opened trigger for later first response; the native
projection's retired bit cannot override Root's actual current-trigger check.

Native fixed row payment grows from2,048B to2,304B before allocation (at most extra8KiB across32
rows). This reduces available capacity rather than increasing any attacker budget: group512KiB,
process2MiB,32 rows, Phase/Root-plan costs and work/rate/attempt limits remain unchanged. The
enlarged complete wrapper inventory passes the focused and complete native suites. No terminal/uncertain history eviction
or advertised16-peer composition follows. Child-only Return cannot mint chain-final proof.

The typed pending-action pull uses the exact current participant and paid Actor member map.
Its four original handles grant no engine or RTC authority. An affine4KiB permit pays the
bounded32-handle snapshot and RPC graph before allocation. One CAS-bounded waiter and the actual
command/output share that original payment: cancellation and Actor stop may collect either side
first. Both success/refusal output retain it; returning the same permit destroys the actual Vec
before reuse. No deadline, work or attempt allowance is returned. No stock IPC command accepts plaintext, keys or manufactured tokens.
Production stays disabled pending child framing/admission/results, actual browser/RTC, measured
composition and combined acceptance. Native test-provider AES-GCM is not WebView/physical proof.

## Shared native progress checkpoint (23 October; partial integration)

The continuation candidate shares two outgoing group positions across confirmation and SDP,
with an independent1KiB owner payment. Only actual Lower credits retain those positions after
phase close; closed idle inputs do not. Public/helper work may borrow an idle shared position
with its own ordinary bytes, without bypassing actual slot counts or authentication.

Protected outgoing packets carry their actual original Workflow into Source. The private
retained ACK view binds that payment to the same envelope and cached hash. Native verification
compares its pool/group/current allocation and live phase, never choosing a Workflow for public
ingress or falling back after refusal. Pair preparation also prepays both endpoint origin/
requester records before publication, without granting or resetting traffic allowance. These
rows keep their existing limits and60s retention independently of Workflow.

The native endpoint pass borrows only Published packet objects and funds Source's own payload
copy before allocation, with unchanged signature/activity/current-origin checks. Its private
member predicate borrows the paid Actor map and drops Group/Policy before Clock/Source reentry.
Its caller first reconciles MLS and observes the directory. The32-row scan admits at most four
new packets; up to32 bounded failed preparations may occur, rather than four total preparations.
Exact cached retries do not clone, spend origin quota again or reset deadlines/attempts. Permanent
native End permits idle map collection, but never refunds retained activity/authority/Lower custody.

Focused signed Source/native pump/authenticated Refused ACK/End evidence now passes, including
late actual Lower retirement. It is not positive remote decrypt or browser/RTC evidence. Full
validation and complete native/browser composition remain pending; production is disabled. See
the accepted handoff contract for remaining activation gates.

## Native signalling capacity policy revision (23 October; validated partial checkpoint)

The native group byte ceiling is now512KiB; the aggregate native process pool remains2MiB.
This pool accounts declared signalling owners, not total application RSS or opaque SDK/OS
allocations. The earlier provisional256KiB policy could not compose the retained native
channel/bootstrap/history/discovery owners with the supported SDP phase. Refusing healthy
incoming authentication while old Lower custody survives can exhaust a legitimate Answer's
immutable attempt budget, so that refusal is not the chosen memory-saving mechanism.

One group may now retain one quarter rather than one eighth of the process pool. Untrusted
bytes still need current member/peer/scope/epoch authority, cheap requester debits, verified
origin limits and atomic actual-owner capacity. Crypto4/group8/process, Forward4/group8/process,
record/action limits, replay protection, nonce counters, protocol isolation and last-owner
retirement rules are unchanged. A lost waiter or cancellation cannot refund an actual owner.
Authoritative exported limits now drive pressure tests; filling the former256KiB would no
longer exercise exhaustion. The two-group normal-dispatch regression checks sustained actual
source/helper work, authenticated progress for a second group, twelve watcher replacements with
exact native observer counts, atomic process exhaustion and recovery after actual last-owner release.

Root source framing also removes real copies: it borrows the original immutable packet and
uses exact-capacity canonical parents/final request frames. A private same-job ACK view
reuses its original cached hash; public ACK/ingress verification still hashes independently.
ACK role checks borrow the already-paid exact native Actor membership map under its Group/Policy
fences. They do not allocate a second roster Vec/HashSet inside the small verification ticket.
Two actual Lower lanes and full incoming verification remain funded. The Root-only declared
maximum is187,966B inside192KiB, before native/browser/RTC composition. Neither the policy
revision nor this arithmetic establishes16 simultaneous fully confirmed peers:32 Root actions,
protected12-row plans, native histories and the separate256KiB browser ledger still constrain
admission. Production remains disabled pending complete measured composition and integration.

## Native Derive custody and protocol isolation work (23 October)

The current branch's inactive Input adapter holds its actual CryptoInputLease, Work and
physical position through completed reply collection. Refusal/cancellation drops payload
owners before its last physical hold; ordinary-pool pressure cannot substitute a new loan.
Admission samples the original Clock outside native/Engine gates, then consumes one scoped,
non-escaping commit while UI/selection/route fences are held. Only its actual commit serial
becomes a permit. Settlement/revocation cannot reopen an engine or renew the original deadline.

Browser v13 prepays and pins one affine Derive intake before authenticated Data, retaining
payment until real SDK/read cancellation drains. Historical results cannot reconstruct keys.
After End, only exact original cleanup may use retained framing keys and monotonic counters;
final Pending never means retirement. Lost issuance/ACK replies retry the same native proof.
A prior ordinary Return cannot be upgraded to terminal intent. Bounded compaction can collect
that original returned phase after delayed copies drain; independent native preflight still
decides channel closure. A second distinct pilot plan cannot overwrite the first's cleanup.

Ordinary action Return can precede End without any successor action ever existing. The native
parent row therefore retains its original opaque plan and separate cleanup capability across
compaction. A weak reference to the exact paid Root control supplies no completion evidence:
only that plan's actual Workflow retirement publisher allows channel closure/GC. Explicit plan
retirement freezes later child adoption before closing outside native locks; it waits for actual
late inputs even after local Phase drainage. This remains a trusted Rust seam, not a new IPC action.

Native End captures the actual original call grant before revocation and stops only that
participant on its original actor. Old/foreign stops are harmless to a replacement. This is
logical cleanup, not a refund of real late input/engine/lower owners or a new final witness.

While a live V2 participant exists, Root drops all opaque legacy call signalling for that
server (including other-room/companion/juke traffic), clears prequeued writers at selection,
and refuses legacy egress. Routing pause preserves that exclusion. Observers/helpers do not
select endpoint protocol. App fences still reject already-emitted events and RTC callbacks.

Activation remains unavailable. The native group policy revision above removes the immediate
arithmetic obstacle; complete native/browser/RTC composition is still unproved. The accepted
[handoff contract](communication-recovery/VOICE-V2-NATIVE-HANDOFF-CONTRACT.md) records the required
phase redesign. This work establishes no live SDP/ICE, WebView/RTC, media relay or physical
audio/network acceptance; earlier dated sections describe their own historical checkpoints.

## Terminal delivery and physical collection (23 October)

First ordinary/terminal closure mode is immutable before delayed copies drain. Terminal intent
latches the original private SessionIdentity before Root closes. Hash equality, renderer IDs,
dead lease and actor_handoff Pending metadata cannot replace that allocation or mint a Root
retirement capability. Its separate fixed token retains no Session, framing key or Workflow.

A final proof is a deterministic name, not secret authority. Even an exact predicted proof
refuses ACK until native stores issuance after real compaction and Root retirement. Lost
issuance/ACK replies recover the same state. Normal setup/channel closure cannot overtake ACK.
ACK means receipt of issued proof, not that the browser read the ACK response or erased memory.

Forced shutdown may make ACK unreachable. Independent GC requires original dead lease, SAME
physical identity, Root readiness and last metadata-owner collection, without setting ACK.
A foreign equal-selected Session cannot supply this proof, including before intent was latched.
Every mutator checks indexed slot/serial/native Row allocation. Original retirement tickets
and displaced owners drop outside native guards. Existing enum space and caps pay the state.

The separate100B canonical Control grammar binds expected row/action/mode; Pending never means
retirement. The inactive adapter retains physical Incoming through response collection and
creates no data owner while waiting for its own drainage. Production rejects these opcodes.
Browser post-End key retention, Input/engine delivery, normal Actor/MLS/WebView action success,
live V2/RTC and physical media acceptance remain outside this increment.
## Saved-files list and "Replace my older saved copy" (26 October, PR #56)

Each server now has a sealed list of finished saves on this device, `servers/<id>.saved`, and an
opt-in setting that may replace Mewtual's own earlier copy of a file saved again
([design](design-saved-files-list.md)).

- **Local, sealed, native-written.** The list is sealed under the vault `db_key` like the other
  per-server records and never replicated. Only native writes it, only after a real publication,
  under the store lock and the registry lock for the server incarnation that saved (a save racing
  a leave or an account switch writes nothing). The record names the group and this device's
  member id, so a record left behind (an older build, a failed removal) never applies to a later
  membership. It holds folder paths, file names and file identities: new persisted metadata, sealed
  at rest, redacted from `Debug`, never sent to the renderer, logs or diagnostics.
- **Renderer surface.** `get_saved_files` returns entry IDs, CIDs, the saved file's own name,
  dates, sizes, "Downloads or another folder" and "checkable"; never a folder or identity.
  `check_saved_files` and `reveal_saved_file` are PR #51's bounded read-only identity checks (one
  blocking worker per batch, two check slots, a 5 s or 3 s bound); `reveal_saved_file` takes only
  an entry ID. `forget_saved_file` only drops an entry. `reset_saved_files` writes an empty list
  only while native reads the record as damaged. None takes a path.
- **Non-destructive with unknown records.** A newer version, a damaged record or one that cannot
  be read right now is never written over; saves are then not recorded and say so. Only leaving the
  server removes it (`remove_server`), and only a damaged one can be started anew by the user.
- **"Remember saved files" (16 to 4096, default 256).** A per-server, per-device setting sealed in
  its own record `servers/<id>.saved-limit` with the list's owner binding; a renderer value is
  clamped natively, so a compromised renderer can at most make the list remember 16 entries (it
  could already Clear every entry). The list's byte bound is 4 KiB per allowed entry, and the
  reader reads at most `max(1 MiB, limit * 4 KiB)` (16 MiB when the setting cannot be read), so a
  damaged or hostile record is never read unbounded. Lowering forgets the oldest entries only after
  the page showed how many and the user confirmed, holds only while it still forgets exactly that
  many, and trims the list before storing the setting; it never touches a file. While the list
  cannot be read, only a setting that keeps every entry is accepted; while the setting cannot be
  read, nothing is recorded (an unknown limit could forget entries).
- **Replace authority.** The setting is a renderer preference (`localStorage`) passed as
  `replace_older` on a save, so a compromised renderer can ask on every save. Native then deletes
  only an object that (a) the sealed list names as this server's earlier saved copy of the same
  file, recorded under the same lock as the new copy, (b) is that exact object by handle identity
  including birth time, (c) still has exactly the bytes Mewtual saved (length and plaintext CID,
  equal to the copy just published), (d) has one name, is not read-only and is not a reparse point
  of any kind, (e) sits in the same folder as the new copy, and on Unix that folder and file are
  not writable by other accounts, (f) only while the new copy, pinned before the check (a
  delete-denying pin on Windows, a descriptor elsewhere), still has its name, checked right before
  the delete and on Unix again before the unlink. Windows hashes and deletes through one handle
  that shares only reading; Unix hashes first, then renames aside, rechecks and unlinks. The new
  copy takes the old name only through a no-replace link, only when a fresh one-click save into
  Downloads asked for exactly that name (never a Save as name, a resumed journal or a recovered
  save), and its first name is removed only while the old name still holds it (held by a
  delete-denying pin on Windows). So flipping it can only delete Mewtual's own unchanged earlier
  output after an identical copy was published beside it and while that copy is still there, and
  it never renames a name the user typed. A copy that cannot be proven is kept and the save result
  says so.
- **Found while building it:** on Windows a delete-denying handle on one hard link does not stop
  another link of the same file from being deleted (share access is checked per name here). The
  replace pins the other name itself. PR #51's removal of a published row's `.mewtual-part` name
  had the same gap; #51 fixed it (`a670275f`, merged here through #55 at `d58c52c1`) with
  `remove_verified`'s `keep`, and the replace's first-name removal now uses that same `keep` rule
  rather than a separate path, so both deletes of a second name follow one implementation.
- **Residuals.** Replacing removes the old copy as a whole, including what the content check does
  not cover (alternate data streams, extended attributes, permissions, timestamps). On Unix a
  process of the same account that already had the old copy open could change it between the hash
  and the unlink, or remove the other name before the first name goes; timestamps are too coarse to
  see a same-size write in one tick. On Unix a descriptor does not keep the new copy's name, so a
  same-account process removing the new copy between the last check and the unlink leaves no copy
  at a name (Windows' pin closes that window). The pin shares writing, so a program may edit the
  new copy in place meanwhile; the old copy then goes beside a copy that is there but may differ. On Windows a writable memory mapping made before
  the check, or a read-only attribute set after it, is not covered by share modes. The list's bulk
  check can hold both PR #51 check slots for up to 5 s per call (bounded; a spamming renderer
  delays PR #51's checks and reveals). A Unix crash between the
  rename aside and the unlink leaves the old copy at a `mewtual-removing-` name (its entry stays,
  reading "missing"). "Every server" in the setting means every account using the same OS user.
  The ReFS file index and the other PR #51 limits apply unchanged.

## Cache housekeeping boundary (26 October, PR #55)

Each server's encrypted cache on a device (`blobs/<group>/`) now has a per-device size limit,
crash-safe writes and leave cleanup ([design](design-cache-housekeeping.md)).

- **Local only.** The limit, the eviction order and the pins are local. Nothing is replicated or
  sent to members, and there is no wire change: a member asking for an evicted chunk gets the
  same empty reply, Absent or Unavailable as for a chunk this device never held.
- **No holder probe.** Eviction does not check that another member still holds a file, so a small
  limit can drop the last copy anyone has. This device's own verified uploads are pinned, which
  covers the usual sole holder. Unsigned legacy uploads are not.
- **Members influence order, not pins.** Order is listing position: the newest live row naming a
  chunk. A member who can rewrite index rows at the CRDT level can reorder files or unlist them,
  which is no more than unlisting already allows. A claimed timestamp is never trusted. Wiki
  embeds and "Never expires" are circulation rules any member can set for everyone, so they are
  deliberately not cache pins. A hostile listing can name another blob as a chunk of an old fake
  file: profile images, pinned chunks and newer listings' chunks are protected, and anything
  else it names can leave early and is fetched again on demand.
- **Pins fail closed.** Keep in progress, Downloads, files in use, own uploads and Studio
  protection are chunk-address sets from their owners' saved plans. An unreadable index,
  unreadable Keep or Download plans, or unknown Studio protection pause eviction; rows past the
  256-row cap or a missing profile document skip only the unclaimed class, so one member cannot
  switch off everyone's limit. Studio's guard re-checks under its mutex through each unlink.
- **Keep duplicates.** A cache chunk is dropped in favour of a completed Keep copy only after that
  copy's whole-file check passed in this mount; after a restart the duplicate stays until a check
  succeeds.
- **Crash safety.** Primary cache writes go to `incoming/`, are synced and renamed, so a CID name
  never holds a torn record. There is no per-write directory flush: power loss can lose a renamed
  entry (fetched again), not tear it. Mount recovery removes temporary files no live handle owns
  and sealed records shorter than 40 bytes. Keep's own stores keep their earlier write path.
- **Saved files serve, once saved.** A private Download's chunks reach the shared cache only after
  its save published outside the app: export reads stage them invisibly, `FinishDownloadExport`
  promotes them, and Remove or a retired lease drops them. From then on a member asking can learn
  this device holds the file, as for any file it has displayed. An unfinished, failed or removed
  Download never makes this device a source.
- **Leave cleanup** runs under an in-process claim per group (attach waits on it), which a leave
  takes before it stops the server, while that server's handle still holds the Keep lease. Any
  handle still open at cleanup time therefore attached while the lease was held and has a faulted
  Keep store with no copies of its own, which is what makes keeping the marker on a busy namespace
  safe (residual: if the leaving server itself attached second and the lease owner has gone, a
  third attach could get a healthy Keep; that needs three attaches of one group in one mount).
  Alias rows left together run one after the other, and the last one cleans. It starts only
  if the marker is still present and it can take the namespace's `attach.lock` exclusively. Every
  primary cache handle holds that lock shared for its lifetime, including a second attach of the
  same group that could not get the Keep lease, so a rejoin or an unregistered join that attached
  first is never emptied. The exclusive hold and the Keep lease are kept to the end. A busy lock
  deletes nothing and keeps the marker (the holder may be the leaver's own handle still dropping),
  and a rejoin over a marker skips its scratch and `kept/` removal while another handle is open.
  It deletes only CIDs enumerated after a complete Studio scan, removes `kept/` wholesale, keeps
  its marker while anything failed, and resumes after an unlock in which every server restored.
  Leaving is confirmed in the UI with the Keep copies and unfinished Downloads it deletes, or a
  warning when those could not be checked.
- **Not claimed:** physical power-loss evidence, filesystem allocation (usage counts sealed file
  lengths), cleanup of caches left before this change, expiry enforcement, or the attach lock on
  NFS (Linux emulates `flock` there with per-process locks, so a second lock in the same process
  succeeds; the vault and Keep locks share that assumption).

## Switchable V2 voice transport and pinned call mode (22 October, branch only)

Kind-28 dispatch and the V2 scheduler (`catcoms-sync/src/voice_schedule.rs`) exist behind a local
`VoiceRouting` switch whose default is `Disabled`: kind 28 then gets the same empty reply as an
unknown kind, nothing is scheduled, and the attack surface is unchanged. No production caller
enables it. When enabled, admission is the existing reviewed seam (bound Noise peer and requester
work before signatures, exact-frame tickets, role-bound signed ACKs); the scheduler adds no
authority and dials nothing. `Forwarding` lets any current member under active authenticated
PeerToPeer policy act as a one-helper relay: it sees signed envelopes, metadata and ciphertext
sizes, never endpoint keys. Per-pass work is bounded (4 endpoint responses, 4 source and 4 helper
flights, 8 retained completions); helper edges wait 500 ms between their three attempts, and
source and helper flights take fair turns at the four shared per-group slots, so a bridge's own
traffic cannot starve helper custody it has acknowledged. The
switch can only narrow policy: any change involving `Direct` revokes the runtime policy lease and
ends live V2 joins, watchers, helper edges and pending replies (never converting them to legacy);
`Disabled` <-> `Forwarding` pauses service without ending native state. Default-on service still
needs the ADR's flood, mixed-version and real-topology gates.

The renderer pins `legacy` or `v2` per call join. A V2 join's room accepts no legacy writer: every
legacy hello, ping, offer, answer, ICE, bye and juke is excluded before presence or peer state
changes, malformed (non-string) rooms are refused before they can be coerced into a presence key,
and no legacy signal is sent to it, including hangups and broadcasts whose roster reads finish
after teardown. No join selects V2 until native activation exists, so
legacy calls keep their recipient/replay and arrival-time presence residuals unchanged.

## Native first-engine admission and frozen time (23 October)

Clock callbacks stay outside native and Engine guards. Capacity preparation from the original
lender may wait only before the final original-Clock sample; all later UI/Coordinator/Route/
Engine acquisitions refuse contention. A busy gate cannot carry a saved timestamp across the
deadline into first-work authority. Exact retries preserve the original permit/action identity
and do not charge another engine. Concurrently published permits are reconciled after a local
capacity refusal, then pass the same fresh-time and native checks.

The candidate is not an admitted permit. Final commit moves the same credit; refusals and races
dispose unused preparation outside final guards, including unwind. No Clock callback is moved
under a capacity/native mutex, no generic attempt refund exists, and no caller's deadline is
renewed. This inactive boundary does not establish live V2/RTC or physical acceptance.

## Preserving original retirement proof and bounded cleanup progress (22 October)

Local 16 KiB return cannot become whole 96 KiB retirement by dropping Phase. Final-intent
history retains the same paid Phase/observer; ordinary rows do not. No variable loan,
Action/Input/Workflow owner, witness reconstruction or new grant is introduced. Compaction
drops Live outside native guards before requiring Root readiness. Channel preflight and
independent GC reject final-unready proof; unknown/orphan rows remain errors and ClosedPending
cannot invent settlement or retirement.

Root's snapshot has no wake. Broker v12's existing cleanup waits use one injected-Clock timer
to resolve the same Signal as availability after an actual native refusal. No extra waiter
is abandoned on expiry, no callback starts work, and original wait identity fences cancelled
stale callbacks. Large clock jumps cause one retry, never a backlog; pending native RPCs are
not overlapped. SDK/read cancellation and linked drainage precede the first cleanup call.
Original payment remains through actual driver completion. HMR rejects old retained pools.
The 8 KiB structural wrapper inventory does not establish arbitrary JS/SDK/GC heap or RSS bounds.

Final dispatch remains disabled. Authenticated post-End final exchange/issuance/ACK must
retain the original Session/keys and compose with cleanup before routing closes. No new
normal Actor/MLS/WebView action, live V2/RTC, relay or physical acceptance follows.


## Read-only original-session history ingress (22 October)

Exposing history does not expose factory admission. The production whitelist admits only
Status9's original fixed setup grammar and context-backed Begin8(false), Control, zero logical
header and exact cipher length. Header MAC authenticates the SAME Session before counter/body
admission; AEAD then binds the complete selector to original native allocation/executor/lease.
A no-Context service, other opcode/class/length/logical binding or bad MAC refuses before debit.
Bad AEAD, replay and interrupted bodies cannot refund spent physical counters. History recovery
may observe an existing Root result but cannot create/rearm work, upgrade a grant or authorize
an actor effect. Missing records are refusal, never absence, settlement or final drainage proof.

The browser API checks original owner/channel allocation before predicates, copies exactly the
bounded purpose and rechecks retirement after callbacks. It requires existing keys/bootstrap,
reuses the original one-slot driver/shared SDK lane and retains all real work/payment after End.
No raw frame/key, caller-selected port or replacement constructor is exported. Valid native MAC
alone cannot bypass response direction/opcode/class/length/slot/logical/physical-request binding;
only then are original RX and bounded BYOB body admitted. Canonical metadata and optional exact
RowId are checked after AEAD. Refusal never closes the channel or returns setup/control payment.
The fixed opaque receipt digest is metadata, not browser authority to mint/ACK a Root receipt.

The new query/purpose/known wire/plaintext/metadata copies fit the original8KiB Control payload
inventory with wrapper allowance. This structural check does not bound arbitrary caller-retained
metadata, opaque SDK allocations, GC heaps or RSS. localDrained cannot establish whole original
Workflow retirement. Native final issuance/retry coordination, effect dispatch and normal
Actor/MLS browser handoff remain unfinished. Existing phase/effect adapters stay unexposed;
this change makes no live V2/RTC, relay or independent physical audio/network acceptance claim.

## Original variable Workflow retirement signal (22 October)

Final confirmation closure cannot be inferred from a returned16KiB loan, revoked grant, missing
row, timeout or Weak strong_count zero. The consuming original-loan observer instead retains
only the original fixed paid binding. A LAST Workflow field sets its separate readiness flag
after actual variable capacity fields drop. Credit byte/lane return must continue to precede
custody destruction; declaration order is an enforcement invariant. No other plan can write
this flag, and the witness has no constructor, Clone or effect-control conversion.

The observer is a monotonic snapshot only: it supplies no wakeup, waiter or scheduling guarantee.
It retains no plan lease or notification allocation. Payment precedes original lease/binding
allocation; no group/process cap is increased. Workflow and HistoryPlan borrow their exact
original pool through the immutable binding's metadata credit, preserving pool-identity checks
without duplicate pointers. Fixed metadata and independently loaned packet slots remain outside
this VARIABLE retirement claim.

The caller must pay its witness/enclosing state/task/output from existing fixed control memory
and preserve the sole original witness across cancellation. Missing proof, a timeout or revocation
never means drainage. Future retry coordination must use a bounded existing driver or injected
Clock cadence, without busy loops, per-query tasks or fresh reservations. Ordinary per-action
return keeps the plan open for Hello/Proof/Finish; final closure ends that plan. This API enables
no browser dispatch, SDP/RTC or live V2. The inactive native Phase stores the SAME witness in paid State before local completion,
retaining it across caller loss. Its separate final-plan snapshot invokes no Clock, grant,
Root callback or allocation. Ordinary-close-wins still refuses later relabelling. Existing
compaction may drop Phase and its proof; absence MUST NOT imply full variable retirement.
Production consumption, final-proof capture/transfer and retry coordination remain unfinished;
no physical acceptance follows.

## Original channel history reclamation (22 October)

Lost replies, FinalACK, timeout, End and a dead lease alone cannot evict an action purpose.
Otherwise an original Session still able to submit Begin could allocate a second Pending row.
Bootstrap alone creates an opaque witness when its original closed row has no live Session,
header, reply, setup ticket, public-output or Row owner and its lease is permanently dead.
The ledger accepts only matching original grant allocation/executor/lease and separately requires
actual Body::Drained or explicit local ClosedPending, plus sole indexed ownership. A foreign equal-label generation cannot collect
another original record. Proof is monotonic and survives delayed metadata owners; fixed sweeps
and non-resetting serials prevent late old IDs from aliasing replacement slots. Registry and
ledger locks do not overlap, and actual owners/resources drop outside their guards.

Explicit setup/final closure also checks every original action is compacted or explicitly closed
as a native Pending before cutting off
Control. The same original UI commit orders this check/closure against factory admission.
Refusal preserves Control and existing owners; a settled engine, acknowledged receipt or closed
browser alone is insufficient. Native Pending may hide an accepted Root pair after a lost actor
reply. The inactive Pending closer records a DISTINCT local terminal only after exact opened
Session/header RowId/full-purpose resolution, no active Registration, and actual local owner
destruction outside guards. Closing refuses concurrent Begin/close; Closed never re-arms a
factory and never asserts Root settlement or Phase drainage. Index/serial/Row-pointer validation
also rejects retained orphan handles after proven-unstarted removal and slot reuse. A completed
factory's physical position blocks a new ClosePhase even when Registration already became idle.
SDK/RPC drainage is a trusted retained-broker protocol precondition, not something AEAD proves.
Browser closure wiring, production opcode dispatch and full browser/Root Workflow drainage
remain open; no new live V2 or physical-media claim follows.

## App-owned bootstrap/status boundary (21 October)

The listener is now reachable during application lifetime. Its fixed process payment and
registry bind precede socket creation; its exact numeric port enters existing CSP before Tauri
creates windows. Mode selection uses Tauri's custom-protocol decision, not Rust debug mode.
Remote assets/windows, changed dev origins and unsupported HTTPS configuration refuse this
channel rather than widen CORS. Startup failure leaves other app functions available. Explicit
IO runtime entry avoids setup panics; Exit drains the actual status worker before SDK cleanup
and restart. An interrupted observer or concurrent finish cannot fabricate completed drainage.

The paid IO state holds nine Weak references to the actual native state, with no strong
AppState/AppHandle or registry/store/Coordinator owner in the process host. Every context upgrade
is all-or-nothing before factory admission; partial upgrades drain outside native fences. This
is lifetime access, not revocation. The same borrowed UI gate as ordinary IPC checks actual store
presence, original flags and generations after awaits. Weak references still retain inline Arc
allocations/control blocks. The current complete graph measures49,120B on Windows and49,040B
on Linux after Store growth; its64KiB payment reduces other available bytes within the
unchanged2MiB process cap. The actual-layout refusal remains. Context fields drop
before the original IO payment; uncollected task output retains its payment as before.

Factories accept the original native-selected Arc and use pure early/final checks of actual
cached allocation, grant/lease, generation and binding. A foreign equal-label selection cannot
materialize or pay for a local snapshot. Broad live context drops before detached actor work;
that work alone retains its original actor/selected/grant/commit/registration/credit. A lock
cannot finish ahead of an admitted actor request after caller loss. A future action handler must
also repeat actual channel closure under the same final UI commit; weak context or selection
provenance alone does not authorize effects or claim the channel stayed open.

The three fixed-metadata commands are granted only to main, with remote/restricted surfaces
excluded by the real ACL. Setup also requires unlocked session, selected native owner, original
generation and actor binding. Exact cleanup remains possible while locked; it cannot install
keys, revive an old generation or authorize a Root effect. Cleanup accepts no arbitrary drain
assertion. Its trusted retained broker awaits real setup/SDK/IO promises before calling it.

All successful setup variants borrow one original Row projection guard. Pending/Closed metadata
remain paid even if End and collection race their delayed serialization. Ready checks the exact
original credit. A hard-capped JSON writer prevents serializer capacity growth; combined graph,
hex scratch and allocation are checked against the prepaid 10 KiB Row allowance.
The complete retired Session weak-allocation tail raised the measured Windows
graph to9,080B; its former8KiB fee refused setup. Every inventory term remains,
and the existing64-row and group/process ceilings are unchanged. The updated fee
still needs the complete integration rerun. Arbitrary stock Tauri/WebView
public-metadata copies after handoff, SDK/GC heaps, allocator RSS and physical erasure are not
bounded by this payment. This narrow exception cannot carry secrets or action data.

The browser's retained v9 Session uses only its original selected key and executor. Constructor,
adapter identity and TX/RX floors survive remount; generic keys/seeds cannot construct another
channel. Native setup credit and the original control lane remain through actual SDK/read/cancel
work, within existing caps. Header MAC alone, timeout, End and caller loss never prove drainage.
Port takeover is hostile: fixed BYOB response prefix, MAC/AEAD/request binding and permanent replay
floors apply before body admission; redirects, credentials and arbitrary endpoints are refused.

Final closure fences new routing before detaching owners. Row collection requires a permanently
dead lease, no pending setup, unique registry Row ownership and zero strong Session/public owners.
Paid weak witnesses include headers and completed replies that hold no Row. Serial IDs never
reset; stale cleanup cannot affect a replacement. Late drops are reclaimed before new admission,
outside Coordinator. Uncertain history is never evicted for capacity.

The internal action ledger now resolves every cross-module operation against the actual
native-selected grant allocation, original lease, executor and full pair selector before
returning a native-only paid-row handle. Authentication of a channel or equality of public
fields cannot substitute another owner's row. Raw ID-taking operation helpers are private.
Historical resolution and exact receipt ACK/settlement do not upgrade a dead grant; data work
checks the original lease under State before copy/worker admission, including after waits.
This proves row provenance only. The future transport must still check actual channel closure,
current selection and UI generation at final effect admission, with Root's membership/epoch/
deadline checks. Repeated resolution is possible; physical callers must bound concurrent
handles in their existing payments rather than interpreting non-Clone as an admission gate.
An independent original-purpose lookup uses the same bounded index/provenance when a lost
factory reply supplied no RowId. It cannot allocate a row, re-arm a Pending worker, upgrade
a grant or treat missing history as drained. Explicit current-authority retry stays separate
and resumes only the same retained purpose/serial. End still permits historical lookup while
rejecting fresh work. Neither metadata lookup is exposed as a channel action by this increment.

Only Status is served. No factory/action input/result/ACK/settlement/final-delivery chain, live
V2/SDP/ICE/RTC, legacy-mode isolation or member media relay is enabled by this increment. Packaged
Windows committed document/reload, enforced CSP/CORS, public metadata and native shutdown checks
pass as recorded in HANDOVER; the probe requests no unlock and does not establish selected crypto
or action delivery. Linux/macOS WebViews and independent physical audio/network acceptance remain
unverified.

## Internal ECDH bootstrap boundary (21 October)

The candidate checks the actual selected-owner Arc, original UI generation and live lease at
final Session installation. Pending precedes injected RNG; error/unwind permanently closes
that purpose, so lost replies cannot reset counters or request another ephemeral key. Public
outputs share their original paid allocation. Native curve validation precedes secret scalar
work and transcript bindings separate roles/groups/devices/joins/executors/sessions. UTF8
decoding preserves a leading BOM rather than aliasing two owner identities.

ECDH is not remote authentication. Immutable native metadata must eventually arrive through
trusted main-window IPC and the actual selected browser private key. Later compromise of that
retained join key can recover recorded local exchanges; no forward-secrecy claim is made.
Pinned p256 has no independent arithmetic/assembly audit; stored-value Drop zeroization does
not cover arithmetic temporaries, SDK/provider heaps or compiler copies. Detailed source audit
is in communication-recovery/VOICE-NATIVE-RESULTS-NEXT.md. There is no listener or live path;
browser crypto funding, actual physical setup ACK/drainage and legacy isolation remain required.

## Fixed native infrastructure capacity (21 October)

The distinct process-retained credit shares the existing2MiB total with all groups. It is
capacity for trusted fixed native listener/router/task overhead only, with no group, Crypto
slot, forwarding lane, lending or effect authority. Group-scoped input, crypto and outputs
must not use it to bypass the512KiB native group cap. Retain it until actual infrastructure/output
drainage, including after cancellation or group retirement. It does not bound OS socket
buffers, SDK heaps or allocator metadata outside the adapter's documented measured charge.

## Disabled local framing candidate (21 October)

The native candidate authenticates canonical fixed-size headers before body admission. Closed
direction/operation/body-class rules, exact HTTP length and native slot binding precede variable
allocation and counter debit. Admitted invalid/truncated bodies and cancellation permanently
spend both physical counters. A consumed reply owner prevents outgoing nonce reuse; response
MAC/AEAD bind the exact original request. A single position stays paid through actual output
collection, independently of caller lifetime. Control replies do not borrow a closed data Phase.

This local MAC does not authenticate a remote member or authorize a Root effect. Pool/group
identity checks are capacity binding only; registered opaque Actions and current native owners
remain mandatory. No browser raw-seed Session constructor was introduced: the experiment's
resettable codec remains fixture-only. Native/browser bootstrap, SDK delivery custody, IO
deadlines and authenticated browser closure are separate open gates. No listener/CSP/ordinary
V2 ingress or RTC call has been enabled by the codec.

## Protected handoff custody prerequisite (21 October)

Waiter loss, End, expiry or engine settlement is not evidence of application-copy drainage.
HandoffLoan retains the original Workflow through its actual last owner; a chain-wide busy
bit covers sibling rows. Borrow samples callback-bearing Clock before Engine, then checks pure
original gates. It conserves the existing96KiB envelope and adds no Crypto slot. Shared paid
historical PlanBinding metadata supplies no progress, key or first-effect authority.

The candidate body reader requires BYOB on the actual fetched stream, with no oversized-chunk
default-reader fallback. Supplied views are bounded by authenticated length plus one EOF byte,
and read/cancel promises drain before return. It does not authenticate a channel, cover the
remaining flight or prove physical SDK/GC heap zeroization.

The disabled native ledger binds registration to the original published selected key and
actual opaque Root action, not equal renderer fields. It prepays fixed row/phase metadata
before factories and retains uncertain purposes across lost replies. Worker/data contribution
retirement precedes the sole phase notification. Bounded metadata-only recovery samples actual
action history outside native locks; reordered observations cannot erase a terminal result,
settlement or retirement. Compacted tombstones retain no strong Action/Phase/Grant. Selected
snapshots use Weak grants so Generation pruning cannot become affine last-drop under Coordinator.
Pending/live/drained rows share 32 positions; saturation refuses further pilot work without
evicting uncertain history. Actual actor/browser integration, authenticated browser closure,
prepaid terminal replies and complete physical copy accounting remain enablement requirements.

## Selected browser key-generation ownership (21 October, complete gates passed)

A new browser broker cannot adopt a still-admitted generation by repeating its native owner ID.
Native selects one executor per actual accepted owner/grant, preserves its original join/permit
and frozen public point, and returns closed history after settlement. Settlement-first closes a
paid selection before a delayed first admission. One record per owner, at most 32 retained
records, existing group/process Crypto limits and paid fixed metadata bound native custody.
Revocation, IPC loss and elapsed time never refund admitted work. A native publication worker
retains UI commit through actual actor completion; cancellation of its outer waiter cannot
release that ordering guard. A stale completion cannot finish a newer publication retry.

The main-window ACL alone exposes these fixed public bootstrap commands; there is no private-
key export/adoption, listener, CSP source or byte-bearing result command. The executor is
lifecycle bookkeeping within the trusted main window, not remote protocol authentication.
Application record charges do not claim physical SDK/GC or stock IPC allocation bounds. Normal
V2 ingress, RTC mode isolation, result/ACK/settlement IPC and SDP phase transfer remain separate
enablement requirements. Current complete-gate evidence and its provenance are in the handover.

## Native pair authority (21 October, full gates pending)

A peer/device ID alone cannot bind an uncertain pair request: it now also names remote join,
key reference and epoch. Root selects new evidence only from its actual implicit Watcher, and
final native admission observes the original call/session/room/member/epoch and immutable window.
Exact history cannot substitute a newly proved join, renew a failed pair or allocate keys/RTC.
Pair protection is selected at creation; later epoch changes cannot migrate old authority into
a fresh chain. A future automatic join/phase replacement must preserve actual consent and mode.

Provisional pins grant protection/capacity only, never traffic/source quota. Unpublished failure
revokes them after guards release. Ledger claim, Pair and serial publish in one native turn.
No callback-bearing membership or Clock function belongs under that final fence. Grant context
sampling now precedes Group/Policy, and source batch Capacity preserves earlier actual lower
jobs. All 426 focused Root voice tests pass, including original-clock revocation sweeps and
native contention/limit cases. No live V2/RTC/media or complete-gate claim follows. Physical
acceptance still lacks a second desktop. Foreign immutable contexts reject before membership
callbacks, preserving the original group's valid presence rather than revoking it.

## Native actor shutdown and voice controls (21 October, full gates pending)

Opaque native actor controls preserve allocation identity and never turn serialized IDs into
authority. They expose no browser/RTC or wire ingress. Reply loss is uncertain; fresh candidates
or replacement grants cannot be inferred from it. Watch reply loss drops its affine observer.
An admitted stop retires original Root-local actor/routes/endpoints and queued replies before
acknowledgment, regardless of Closed event backpressure or later ACK loss. A queued canceled stop
and canceled freeze preserve the original installation. Other groups sharing Runtime remain live.
Actual running preparation, held inputs and lower transport owners retain their charges until
drainage; shutdown provides no resource refund. Original CallGrant and revision owners are revoked.

Final forward authorization observes route/connection/room gates after callback-bearing Clock
and effect checks, including callbacks that retire the native Root. Deterministic regressions
exercise these orderings. A dedicated sync-error fault-injection test remains open. Production
pair orchestration, serialized native IPC/copy/settlement, SDP transfer, live V2/legacy isolation,
media relay and physical acceptance remain enablement blockers.

## Root derivation and late first publication (21 October, focused checks passed)

Derivation factories recognize original call/action/chain allocations. Final native origin
rechecks actor/session, room, member/epoch, original chain leases and deadline after injected
callbacks. Contention consumes neither the row-zero issue nor engine capacity; abandoned action
serials remain burned. A cached Derived marker grants no key reconstruction, signing or RTC
authority. Actual input/preparation custody remains charged until drainage, including settlement
and unwind; idle open-Workflow reservations are independently retained.

Late confirmation outputs must satisfy their original source/pair deadline as well as their
construction window before first signed publication or Finish promotion. The same pure fence
observes original SDP bounds where present. Historical published retries do not regain pending
or send authority. Native IPC/copy/settlement, SDP phase transfer, live isolation and media relay
remain enablement blockers; this increment changes no wire or persistence format.

## Native confirmation result admission (21 October, validation pending)

Private prepared signatures grant no source authority. Final Capacity retains the exact artifact
in its original row, without another signature for changed ciphertext. First Root seal/open
results recognize actual call/action allocations and recheck original actor/session/room/epoch/
pending gates after the last injected callback. Session revocation wins before child revocation
can acquire Policy; a still-live child alone cannot publish. History grants no fresh authority.

An affine preparation loan retains actual engine/input custody while signing, RNG and copies
run, including competing settlement or unwind. Settlement fences first effects immediately;
actual drained status and credit release wait for that loan. Token/slot/phase/credit destruction
and promotion cleanup occur outside result/native guards. No limits are raised. All 389 focused voice tests and unchanged layout guards pass. Complete gates remain pending;
these changes establish no IPC, RTC, media relay or physical acceptance.

## Protected browser computation (21 October, integration pending)

Protected native row projections cannot use ordinary keys or raw encryption/opening APIs.
Role/row/allowance checks precede owned copying, including TypedArray subclasses with aliasing
slice methods. Counters burn before encryption; failed crypto and repulls cannot reset them.
One prepaid serial execution position and fixed rows bound work independently of ordinary load.
Completed output remains charged across uncertain replies. Historical tagged/tagless admission
reports cannot compute, commit or settle another browser's engine. Chain close revokes keys but
retains actual running work through final promise/settlement drainage. Browser bookkeeping is not
protocol authority; native first-effect/IPC, phase transfer, live RTC/media remain unimplemented.

## Delayed protected follow-up classification (21 October, awaiting validation)

Protected Proof/Finish intake deliberately retains original pair/chain inbox authority across
nonce-attempt replacement. This replaces the earlier arrival-attempt binding for those protected
roles only. Three fixed identities per incoming role bound the work. A delayed plaintext echo
must match the current native nonce and response phase to progress; stale/malformed plaintext
consumes only its exact token and retains a closed rejection. Such rejected history has no
attachment to an unrelated current nonce attempt. Accepted progression captures its real attempt.

First response publication requires the actual accepted decrypt action, original native owners,
current accepted signed hash and native response kind. An old unproduced trigger cannot copy new
response state. A previously produced response can recover its exact action, whose original
revocation/deadline still prevents stale encryption/signing/sending. Old response engine retirement
runs after the current decrypt result fence returns; running work and lost-ACK custody remain
charged. All 365 focused voice tests pass and read-only re-review is clear. The original fixed
layout guards pass; bounded links/response pointers live in their paid input records. Complete
combined gates remain pending; no live V2/media claim follows.

## Protected local Hello publication (21 October, pending validation)

The low-side producer prepares actual packet/action/row owners before a dedicated local
Group -> Policy -> try-History publication. It has no fabricated incoming ticket and spends no
peer's incoming allowance. A delayed request names immutable predecessor history; None remains
the original request after every successor. Unknown/cross-pair predecessors and a fourth lane
refuse. Root recognition uses the actual call allocation and room incarnation, so equal join
bytes cannot adopt an older native action. Ordinary-active pairs cannot silently switch modes.

Three bounded canonical Hello plaintext hashes also prevent A -> B -> A nonce reuse from making
an old Proof answer a distinct new start. Protected receivers reject distinct signed Hello IDs
repeating an accepted nonce before replacing the attempt or accepted sequence floor. These
hashes use the existing Pair record allowance; exact original-ID retries remain recoverable.

Attempt replacement closes old packet/action gates before replacement becomes visible. Chain
closure also closes sealed source custody. Running engines and held inputs retain their actual
credit until settlement/release; fixed history holds no engine lender, input or Workflow. The
three independent pending crypto gates and low/high role history pass the unchanged fixed-layout
guards. No resource allowance has been raised.

Clock callbacks precede irreversible observations. Composite source work samples each original
clock rather than interpreting old packet deadlines using another monotonic origin. A busy later
effect must not discard previously prepared source jobs after their attempts were spent. New
regressions target these races, exact retries and original owner substitutions. Static re-review
has no remaining actionable finding; all 352 focused voice tests pass. Complete combined gates
remain pending. These constraints
are not evidence of live IPC, browser confirmation, Proof/Finish, SDP, relay or physical audio.

## Inactive confirmation packet capacity (20 October)

Native V2 packet tables count actual rows and unused workflow claims in the same immutable
32-position limits. Role-specific claims prevent ordinary packet pressure consuming promised
confirmation positions; reservations from a different table cannot be adopted. Close returns
unused capacity, while actual retained rows/loans and their byte custody retire independently.
This capacity prerequisite changes no signed wire/storage format or authorization check.
Private high-side Hello now composes protected packet/event allocation, three candidate history
lanes and atomic origin/token/action publication. The final fence samples native time before
nonblocking Group/Policy/History locks; contention has no replay/candidate/quota effect. Refusal
destruction runs outside those guards. Three malformed admitted Hellos still exhaust their lanes;
successful confirmation nonces are not the admission counter.

Public and encrypted IDs share one classifier before ledger effects. Admission ACK history binds
the original call, room incarnation, pair, chain, member and actor, independently of consumed
decrypt tokens. Root reply authority also enforces the original epoch/connection; the metadata
receipt alone is not a current-epoch authority. Equal join bytes cannot transfer an old receipt
to a replacement call. Room deletion/recreation and End permanently revoke original ownership.
The receipt's conserved row includes its separately allocated effect owner. History owns no
payload, engine or Workflow; actual retained work remains charged after cancellation.

Protection is selected only before ordinary confirmation activity, and selection remains after
capacity refusal. Both first confirmation-result directions reject an epoch change before any
first effect, while exact accepted/rejected history remains recoverable. Production IPC, other
protected roles, SDP transfer and live V2 remain open. Slot reservation or private Hello intake
alone is not whole-chain progress, browser readiness, live signalling or media evidence.

## Chat V2 archived originals after a Remove

A selected device-local history receipt binds the exact original bytes, scope
and author Admission. The mounted verifier checks its original selected
governing prefix and retains each actual removal cut within the existing
64-step membership bound. Archive display revalidates the signature and
causal dependencies against that verifier. It publishes only after checking
the captured archive observation and current native source again. A selected
Delete remains hidden and its signed original is still available to the
authorized local audit. A missing, changed or incomplete target fails the
read.

The archive view cannot sign or admit ordinary live effects. Local receipt
selection does not establish when another device received an original.
Remote originals under an obsolete Admission still require separate
authorization evidence. Local outbox ancestry carries no display effect.

The ID11 decision namespace succeeds only the founder's authenticated
ID10 catalog. Its recovery seed uses a separate key and domain. Declaration
retains the original ID10 marker and directory, shared history, pin and native
founder leaves through exact Stage selection. The declaration covers the
original authenticated empty decision head before Stage selection. A foreign claim, crossed
marker, unexpected entry or unsupported opener stops before the journal
can acquire authority. Once selected, ID11 prevents an ID10-only binary
from treating the vault as an older layout. Native startup provisions it
after covering and reopening the original ID10 declaration. The mounted
declaration supplies no decision or message admission. Once declared, a
damaged marker or directory leaves the optional mount unavailable and
prevents reprovisioning. Review checks its exact mount before classifying
transaction files. Recovery of an in-progress catalog declaration still
requires all of the original physical evidence.

The first review signature requires the original founder, exact witnessed
hold, the selected frozen admission and a strict ID8 absence check. A
successful dedicated native key entry is required before obtaining Raw.
Once obtained, that exact output can be covered after UI cancellation.
A same-vault warm retry can finish its own short file and an Attempt
provably left before its signer was called. Cold or ambiguous Attempt
has no permission to enter the key again. A file that is merely readable
is synced by its original identity before use. Result disclosure remains
bound to the current native command. Historical recovery may use an
earlier exact membership Header only for a retained signature. It must
prove that Header and MLS epoch in the selected lineage and recheck the
original current archive and held record.

The recipient ID12 journal has its own critical declaration, authenticated
selector and write-ahead file. The live source binds each new signed header
to the original pinned founder, current native row and selected membership
ancestry. Cold recovery can complete a covered metadata write with the
original pin and exact physical predecessor. New admission and display
require their own live proofs. The selector binds each lane's exact Head.
Missing files under a selected lane stop that lane's review, and an exact
signed contradiction freezes the lane. The ordinary message index stays
independent. Encrypted storage detects substitutions against a surviving
selector. Cold restoration of an earlier authenticated selector can select
the older Head when its exact index files survive. That can rewind the
remembered review freeze or storage allowance. An external monotonic
anchor would be needed to detect replay of the entire component.

A recipient approval receipt requires the same exact signed Approve under
both selected header indexes, the current joined source, its selected
historical Remove and an exact verified local reply parent when present.
The receipt preserves the original signed Create in its own encrypted
record and immutable action index. Its write-ahead tag covers the already
admitted effect. Recovery rechecks the old selector, exact immutable
outputs and the single index change before retiring the pending record.
Ordinary ID8 and publication authority remain separate.

An exact joined display can use a covered receipt after a healthy ID8
lookup establishes that the Create is absent. The selected case,
original signature and membership lineage are rechecked in a detached
archive view. At final native publication both the ordinary absence and
the group-specific receipt observation must still be current. A new
ordinary archive write or a conflicting review selection can revoke the
prepared view. The reviewed copy grants no authority to sign, mutate,
serve the post as an ordinary original, or supply a new reply parent.

The first private selection checks the same exact Raw, signing files
and held original under the founder loan. An authenticated write-ahead
file commits the encrypted immutable record, the intent and case index
pages, and the encrypted first head. These outputs are synced before the staged head is renamed and
covered. Only the pre-commit scratch name can classify a short frame
for replacement, and only while all selection outputs are absent.
After covering the exact selected head, recovery proves the immutable
record and both index pages before retiring the exact signing inputs.
The write-ahead file retires last, with a final absence check for the
inputs. Loss of the whole journal cannot supply a new empty baseline.
Later decisions bind the original encrypted head before key entry.
The pending append verifies both original selected index paths and
replays the exact copy-on-write edits. When the new head is covered, a
bounded path at each obsolete page's authenticated minimum proves it
unreachable before removal. The selected head and exact file handles
remain held through retirement. The immutable decision records stay
available for original-intent recovery. The connected route can disclose the
exact selected Approve proof to a current member. The joined member can
cover its own receipt for that original. Exact-ID display uses the
separate guarded archive path described above. A selected-only encrypted
receipt index can enumerate exact IDs on navigation or restart.

The background header poll uses the same original connected founder and
selected member prefix as the explicit request. The durable cursor is
scoped to the original pin. A cached local signed card stays on its
original native row and is revalidated against the selected membership
on every send. The same source can fetch an approved body by exact ordinal
and entry for its already attached channel. It keeps a bounded cache of
recent active-row receipts. Waiting for a parent leaves later approvals
eligible. An authenticated selected review freeze suppresses further
review work and invalidates the original row's displayed receipt data.
Receipt enumeration checks the original row, channel, membership view and
revision again at native publication. At most two selected entries are
inspected per page. Only the requested channel's IDs can leave native. The
fixed-width encrypted continuation can advance a filtered page without
exposing another channel's index key. First Join can declare the receiver
only after proving original warm registration. It preserves the exact
Pending, pin, Welcome, Outcome and native registry. Storage admitted
before a lock can finish without making the old native reply current.
The private warm native handler recognizes the exact review successors
of its original shared-history layout. This parsing capability gives no
rejoin or cold declaration recovery authority. Fresh Found retains the
original current file after each declaration. The protected row selector
requires both review mounts and the exact selected file before and after
reading the native row. A close between declarations prevents the stale
request from starting the next one.

A main-window decision command takes exact held-case coordinates and an
intent. It uses the original warm or recovered founder's own key and
signed Case index. The warm founder binds its protected signing scope to
the original issuer installed with its first Add.
The held-post status read checks the original hold and current decision
independently. Missing required files cannot prove an undecided case.
The original mounted warm founder also rechecks the exact current
membership and its authenticated archived predecessors when reading or
serving decisions from earlier epochs. The private journal and signed
requester retain their independent checks through the final response.
The result of a retried mutation belongs to that exact intent and may be
older than the case's current status. An authenticated miss in the Intent
index and a different selected revision of the exact case can retire a
superseded request. Outstanding signing controls, staged selection or
retained warm work defeat this proof. The renderer retains the same request
after an uncertain response or continuity write.

## Chat history admission and retained audit (20 October, continuation)

Legacy operation ingress now refuses a 32-byte Automerge actor that differs from its verified
signed author, before graph/log mutation. Historical actors of other lengths remain compatible,
including actual pre-rebind 16-byte restore history. This prevents another signer occupying a
modern device namespace; it does not repair previously poisoned graphs/snapshots, legacy actor
collisions or same-device equivocation. Failed catch-up pages preserve their prior cursor and
completion state; verified prefixes retain receipts and recovery work before a later error.

The message resolver now addresses all visible first-writer lists and refuses duplicated IDs.
This does not replace R6: raw channel operations still lack protocol-enforced message/moderator
semantics. Legacy signatures also lack original-group/membership-epoch binding. Retained deleted
content is available to members holding the history, not cryptographically restricted to a
moderator UI. See [the trace and adversarial findings](communication-recovery/CHAT-HISTORY-CONVERGENCE.md)
for current guarantees, explicit limitation tests, migration needs and acceptance boundaries.

## Recovery through connection churn (20 October)

Local bridge-connection retirement permits a bounded retry of an otherwise current read, never
acceptance of the retired response. Opaque typed observations repeat original Root, native,
membership/epoch and lifetime checks after authentication and AEAD. Both successful plaintext and
failed-AEAD verdicts are discarded on route change, preventing an obsolete helper from storing
bytes or selecting/blocking a saved variant. Original cancellation or membership retirement wins
over route recovery. Retry sweeps and helper identities remain bounded; durable work is not
refunded, and actual lower owners retain independent capacity after timeout/cancellation.

Disabled V2 may accept a delayed positive ACK after a newer hedge only for the same immutable
packet's exact authenticated target and still-live original flight. This grants no fresh session,
deadline, retry budget or room-wide receipt. Root signature/request/peer/role checks remain
mandatory, while obsolete negative/helper completions cannot lower confirmed evidence.

## Gate7 upload and session replacement boundaries (19 October)

The 20 October native continuation binds streamed-upload tokens to the original UI-session
generation and actual actor/registry instance. Final removal and publication hold the session
commit guard, with a synchronous generation recheck after the uploads-map await. Lock requests
publish their revocation before waiting for commit. Before admission they reject and clean the
staged data; after admission lock waits for the owned worker's actual publication/failure cleanup,
even when its caller disappears. A completed lock/unlock cannot revive an old token. Cleanup uses
the original actor rather than a replacement registry entry. Quota refusal also cleans uploads it
retired. Ordinary persistence follows guard release to preserve leave's existing lock order; the
worker retains that task, but this is not an abrupt-crash transaction or remote-custody guarantee.

Studio/Settlement notifications use a separate short event-emission fence. Their bounded actor
event consumer never waits for the long command commit guard, whose owner may itself need that
consumer to drain before publication can run. It captures the UI generation before any await,
then repeats generation/closed/incarnation checks under registry and event guards through
synchronous emission. Lock revokes call/mapping/read owners before its first await, crosses and
releases the event fence, then waits for command publication. An already admitted emission may
finish after a lock request; lock completion cannot overtake it. Native Studio vault custody must
still be dropped before any EventSink await, as the actor's Ready path already requires.
The pending UI snapshot and nonresumable state precede both fence waits. Cancelling that native
future cannot make a later snapshot-less close silently forget valid bytes or authorize destruction
after malformed state. This establishes the native cancellation boundary; WebView reload cancelling
a Tauri invoke is not assumed or demonstrated.

Browser batch admission bounds retained user-selected File objects to one batch of at most32,
with a separate16-request review-queue bound. These are renderer lifecycle bounds, not a byte
bound on browser media decoders or the operating system. The native file limits remain independent.

An earlier upload/review cannot insert into a reopened wiki pane, a replacement unlocked session,
or a composer after close captured continuity. Currency uses the actual pane identity and original
session generation, not equality of the visible page/server name. Close retires reviews before
awaiting any save. Old leave-server responses cannot force-retire new Studio work, change trust
settings, expose old errors or delete a replacement leave operation. Announcement completion uses
the same session/close boundary. In-flight native transfers still have their own authority checks;
discarding a browser continuation neither rolls back a shared file nor proves native cancellation.

## Inactive browser derivation boundary (19 October)

The browser v5 plan binds the exact owner, broker-generated private-key handle, accepted local
join/key/public point, native chain projection, both device/join/key identities, epoch, handshake,
generation, role, original deadlines and frozen pair setup. Coercible objects are refused for
closed string fields before publication. A serialized ID is not a native capability: eventual
IPC must resolve the original native action and repeat authority checks independently.

Protected derive-only keys refuse every ordinary encrypt/decrypt/confirmation fallback. Lost
native replies cannot rerun ECDH/HKDF; terminal native Derived history cannot reconstruct missing
keys. End/expiry closes pending eligibility but does not settle an actual promise. Ordinary pair
wrappers also repeat their pair fence at the final broker-to-caller handoff and clear withheld
plaintext if it closed in that microtask gap. These browser tests use real WebCrypto and mocked
native replies, with no claim of live native/WebView integration or complete IPC/COM-copy custody.

## Voice terminal history checkpoint (19 October, Rust only)

The inactive confirmation plan is capacity only. Its twelve fixed local rows/slots and 96 KiB
variable envelope cannot authorize an engine, signed packet, browser continuation or RTC effect.
Successful preparation is permanently stamped in the native pair, including after close;
unpublished row abandonment returns only that original unused row. Publication consumes its
identity irreversibly. Exact Resources/Slots owners, scope/epoch, local/remote join/key, call/pair
pin/generation, role and original deadline prevent cross-owner adoption. A first derive result
checks the captured epoch under its existing engine fence; historical lookup stays independent.
An irreversible chain lease also fences already-admitted pending effects after close.

One weak group Workflow index counts actual input/engine/lower custody across End. History and
closed control metadata do not hold it strongly. The shared fixed metadata owner retains its
plain 2 KiB charge until the last actual control/row/workflow owner drops. Quiet collection
snapshots weak indices before entering control/action locks; close visits engine fences only
after releasing control/history locks. `pair_current` inside first-result processing only
revokes the pair pin; collection closes unused capacity outside that engine fence. At this
checkpoint only derive used protected rows; native/browser registration, complete confirmation/SDP intake,
phase/copy accounting and live V2 remain open.

Past accepted and closed-rejected action results remain metadata after End and actual engine
settlement. Exact output recovery rehashes bytes; a separate terminal-status snapshot permits
receipt cleanup after those browser bytes have been destroyed. Status is not output validation
or effect authority. The cfg(test) native registry preserves unacknowledged history across owner
replacement with a combined32-row bound. ACK requires the immutable registered action/input/
output/outcome tuple, ignores changing retirement, and cannot refund an unsettled engine.
Production IPC must add independent account authorization and prepaid finite reply-copy custody;
the Rust receipt allowance does not cover queued Tauri/WebView copies. Live V2 remains disabled.

For an installed terminal result, exact receipt ACK and actual engine settlement are both
required before dropping the action's input reference. Owned input leases preserve real buffers and their original charge across that
compaction. The fixed history row, immutable output bound and permanent engine fence survive;
no action slot, allocator or signing permission is recreated. Ordinary non-Exchange retained
credits support one fixed two-part partition only, conserving the original byte charge.
This is not a refund of serialized replies, browser plaintext or actual unsettled work.

Exchange action history is separately prepaid without live phase custody. Variable input and
actual engine loans retain that custody; a pending engine lender is removed permanently at
settlement. Publication consumes a separate directional identity that compaction cannot return.
Unpublished abandonment may return its unused direction. Unstarted retirement requires both
no actual permit and no terminal result; a settled accepted/rejected action with a lost ACK is
not unstarted. Actual final settlement without a terminal result permanently excludes later
first effects and can release input. No held reader or uncertain engine is refunded by End.

Prepared confirmation ingress carries its actual native Hello floor/attempt and the original
pair deadline through the final origin check into the retained token. The ledger requires a
binding selected from the signed kind, so its generic application-only admission cannot publish
an unbound confirmation. Replacement, a superseding Hello and expiry refuse before replay,
serial or origin debit. This closes the token-binding seam only; full continuation/action/receipt
prepayment and native/browser activation remain unimplemented and V2 dispatch stays disabled.

## Private download/export boundary (19 October, implementation in progress)

Sealed Download ownership has its own domain and canonical random-ID directory, sharing the
retained quota and exclusive mount with Keeps. Purpose and full MLS group/device scope are checked
before pending-journal reconciliation. A CID match grants no cross-purpose cleanup or run access.
Public blob reads/source preparation exclude all Downloads, including completed copies (since cache
housekeeping, a Download whose save has published has its chunks promoted into the ordinary cache,
which does serve; the private record itself never does, and nothing propagates before that). Private
export requires exact issuing mount AND transfer-generation identity, saved chunk bounds and
whole-file verification. Original actor freeze/thaw, Root/epoch, account/entry, Pause/removal and
remount revoke old effects; cleanup of a committed export cannot remove a later verification run.
Four export owners survive queued plaintext replies independently of their canceled waiters.
After the cleanup await, returning a saved path still requires original native/actor/Root scope.
External file contents are flushed before no-clobber publication, but the destination directory
entry is not durably flushed. Successful export/cleanup therefore does not establish final-name
durability across host power loss; the native restart tests establish process-restart behavior.

Restart retains only encrypted whole-chunk acquisition progress and conservative spend. External
path/offset is never persisted and no startup flow may publish plaintext. Explicit resume resolves
a fresh destination under fresh authority. No-replace hard-link publication protects collisions,
not same-user tampering with the source staging path. A crash after publication but before cleanup
can leave an external file plus private progress; the UI discloses possible duplicate re-export.
This is not an exactly-once external receipt or a physical audio/network acceptance claim.

## Journaled external export boundary (21 October; Save as and review fixes 22 October)

For saves that can be journaled, this supersedes the statements above that no external path or
offset is persisted and that resume always uses a fresh destination; the non-resumable fallback
writer keeps those properties.

- **New persisted metadata.** The destination folder path, the staging and final leaf names, the
  partial's file identity (volume, file index or inode, birth time) and a remembered "Save as"
  folder and name live only inside the sealed Download record under the purpose-separated metadata
  key, and in native memory. They are redacted from Debug output and never reach renderer
  projections (which carry only a `chosenPlace` boolean), logs, diagnostics or error strings
  (pinned by tests).
- **Ownership proof.** A saved path is never authority. Ownership is proven by the identity of an
  open handle; leaf opens never follow a link or name-surrogate reparse point (a cloud placeholder,
  WOF or dedup tag is still the same file). Writes and truncation go through the session's own
  handle, which holds an exclusive OS lock, so a second writer is refused across mounts and
  processes. A byte mismatch inside the durable checkpoint halts as Changed and modifies nothing.
  The final name is never deleted, and publication is a no-replace hard link verified afterwards. A
  final name holding our identity is recorded as saved only after its content is verified
  read-only against the saved plan. Once a link may exist, the session never trims or writes.
- **Automatic deletion (PR51 H1, 22 October).** Every automatic delete of an external name (Remove,
  Save new copy, Clear of a saved row, the staging name after publication, failed-creation cleanup,
  the link-probe name, the fallback writer's and the GIF export's staging file, a small download
  whose write failed) deletes only the object it verified. No `unsafe` is added: the operating
  system calls come from vetted crates (`fs_at` on Windows, `rustix` on Unix). Windows opens the
  name with delete access and without delete sharing, without following a reparse point, verifies
  that handle and deletes through it, so nobody can rename, replace or delete the name meanwhile
  (guaranteed against every process); no attribute is ever changed, through a path or a handle.
  One exception: a creation refused after its folder recheck removes its own empty partial
  relative to the held folder handle (fix-the-lows round), and fs_at opens that name sharing
  delete, so another process could rename it between the check and the delete. The delete still
  goes through the handle whose identity was verified, so it can only remove that object, our
  never-published empty partial.
  Unix has no delete-by-inode, so the guarantee is narrower: **automatic deletion is guaranteed
  only against processes running as other accounts.** In a folder other accounts can modify (owner
  neither us nor root, or group- or other-writable without the sticky bit; a group-writable folder
  counts as private only when it is ours, its group is our primary group, it has no extended POSIX
  ACL (whose mask the group bits would then be), and the local account files prove that group has
  no other member, user decision of 23 October; membership that cannot be proven, as with
  directory services, systemd userdb or homed records, containers, user namespaces or on macOS,
  stays shared; `gshadow` members, group credentials granted by privileged launchers, `pam_group`
  (`/etc/security/group.conf`) or musl's `nscd` fallback (musl ignores `nsswitch.conf`), and
  groups kept by existing sessions are not visible and remain a root-configured residual) and on
  any network, FUSE or
  unrecognized filesystem (whose
  permissions this kernel does not decide; ACLs are not read), nothing is deleted automatically and
  the user is told to delete the leftover, but only after a read-only check that it still holds
  Mewtual's own file. Elsewhere the name is verified where it is (a foreign object is never moved),
  renamed relative to a pinned folder descriptor to an unguessable random name, verified again
  there, and unlinked only if it is still ours; otherwise it is put back without replacing
  anything, and a put-back that fails is an error that keeps the save tracked. A process running as
  the same account could swap that random name in the instant before the unlink, but such a process
  can already delete the file itself. A crash in between leaves our file at a `mewtual-removing-`
  name: a journaled save finds it later by identity, never by name; a writer without a journal has
  no record of it. Writers without a journal verify against the in-session number of the handle
  they still hold (without the handle only after a worker panic). A saved row whose final name is
  not proven ours deletes nothing on Clear. A published save's staging name (Clear, the cleanup
  right after publication, a recovered publication) is deleted only while the final name still
  holds the same file at the delete itself (published-staging review, 26 October): before that,
  a final name deleted between Clear's check and the staging delete left no copy anywhere. On
  Windows a handle denying delete sharing on one hard link does not stop another link of the
  same file being deleted, so the final name itself is opened with the delete-denying pin,
  verified and held across the delete, which closes the window on local NTFS (a network server
  may not enforce share modes). If that pin is refused with a sharing violation (a filesystem
  checking delete sharing per file, where the staging handle itself protects the final name, or
  another program holding the final name with delete access), the final name is verified without
  it right before the delete, leaving that instant. On Unix the final name is checked relative to
  the pinned folder immediately before `unlinkat`; a same-account process deleting it in that
  instant still leaves no copy. The same rule covers a copy an interrupted Clear left at a
  `mewtual-removing-` name, and such a copy of a saved file whose final name is gone is put back
  at its staging name rather than left hidden. If the final name is gone the staging copy is kept
  (on Unix put back at its name) and the user is told it is now the only copy, in the same folder
  with a name ending in `.mewtual-part`. The writers without a journal (the fallback writer, the
  GIF export) remove their staging name right after their own link without this check: no row or
  Clear exists there, and the window is between this process's link and its removal. Identity is
  still the only proof: a real identity
  collision (possible in principle on ReFS, whose 64-bit index is not guaranteed unique) could let
  Remove delete a foreign file.
- **Publication (PR51 M1).** Both writers give the final name to exactly the object behind the
  handle they verified. Linux and Android link that handle's descriptor through `/proc/self/fd`
  into the pinned folder (no `/proc`: no journal, and the fallback writer refuses before writing).
  The journaled session checks the pinned folder against its recorded identity; the writers without
  a journal have none, so they first check that the staging name inside the pinned folder holds
  their object, and a folder put at the path before publication gets nothing (the first PR51 M1
  change allowed that; the review of the Linux CI fix caught it). A staging name swapped after that
  check still cannot become the final name. The post-link check reads the final name through that
  same descriptor, so a folder swapped right after a real link does not make it read as changed.
  Windows holds a delete-denying pin on the staging name, checked to be our object, across the
  path-based link, which also blocks renaming its folders (but not retargeting a junction among
  its ancestors, which someone with write access to that junction could do; the save then halts,
  as Changed or Unavailable, and is never reported saved). macOS has no link by descriptor (narrowed): the link is by
  path, and the post-link check only guarantees that a foreign object at the final name is never
  reported as saved; it is then left alone with the staging name. On Linux a confinement policy
  (AppArmor, SELinux, snap, seccomp) can deny the descriptor link although `/proc` is present;
  such a save halts at publication after writing, truthfully.
- **Creation.** Creating a partial is path-based: every creation with a captured folder identity
  re-reads it afterwards and removes (verified as above) and refuses a partial that landed in a
  swapped folder; a swap and swap-back inside that window leaves at most an empty partial there,
  because creation then requires the partial's name to hold our own handle's object and refuses
  otherwise, even if a file was planted at our name. The recheck reads the folder identity and the
  name through one held folder handle (Unix: a descriptor and `openat`; Windows: a directory handle
  and fs_at's handle-relative open), so a third swap, or a junction retargeted on the way, cannot
  pass it. A check that finds another folder or another object, or a path that leads to no folder
  any more, is the changed-folder refusal; one that cannot be made (descriptor exhaustion, an I/O
  error, a folder its owner cannot read) says the new file could not be checked, with the
  system's reason; neither is ever a quiet switch to the non-resumable writer.
  The folder handle that passed is kept for the rest of creation: on Windows a junction retargeted
  after the recheck (the link probe then reports a changed folder) no longer strands our empty
  partial, which is removed relative to that handle, still only once its identity proves it ours.
  Before that, the Windows name check was the path-based link probe alone:
  retargeting a junction to another folder just before it let the whole plaintext be written into
  that folder, with publication then halting and Remove unable to clean it there (the
  coordinator's review L1). The Unix name check was lost when PR51 M3 replaced the Unix link probe
  with `fstatfs` and was restored after Linux CI caught it. Without a captured folder identity (an
  identity-less chosen folder, native's one-click Downloads reservation) only the path-based name
  check stands.
- **Filesystem support (PR51 M3, fail closed).** Unix journals only on filesystems `fstatfs`
  identifies as local with stable identities (ext2/3/4, xfs, btrfs, f2fs, tmpfs, each only when it
  reports birth times; APFS and HFS+ that are `MNT_LOCAL`); FAT, vfat and exFAT are refused before
  writing; network, FUSE, overlay and unrecognized filesystems get the non-resumable writer (which
  on a mount without hard links fails at publication and leaves the partial for the user). Windows has no vetted crate that reports
  the filesystem name, so FAT and exFAT are refused by the link probe, network folders (a
  `\\?\UNC\` canonical path, mapped drives included) get the non-resumable writer, and every other
  local volume is journaled on the 64-bit file index plus birth time: verified on NTFS only, ReFS
  unverified. The matrix is in `communication-recovery/EXTERNAL-DOWNLOAD-RESUME.md`.
- **New exposure.** A paused or interrupted export keeps partial plaintext in the destination
  folder as `<name>.mewtual-part` across lock and restart until it is resumed, completed, replaced
  by Save new copy or removed. While a session is open on Windows, other programs cannot read it.
- **Save as.** Native opens the OS dialog itself; the renderer sends only a flag and the command's
  parameter list is pinned so no path can be added. The chosen place authorizes saves of that one
  Download only: it stays the destination of every save of it (a later plain one-click Download
  of the same file included; its file and embed menu items, image viewer and file pane button then
  read "Save to chosen place" when the Transfers list shows the row, while the attachment chip,
  the .pixa viewer's button and Unlock copy still do not say so) until a save begins there, a
  newer Save as replaces it or the record is released. It is never logged (`rfd` logs only in backends this build does not compile), and
  persists only in the sealed record. An explicit Resume of a completed copy checks a remembered
  place read-only before spending allowance. An existing name is refused even if the dialog asked to
  replace it. The peer-chosen suggestion is sanitized (Windows device names including `COM¹` and
  `CONIN$`, and `%`, which the Windows dialog would expand into another path). Lock cannot close
  an open OS dialog, so the suggested name and folder stay on screen until the user closes it
  (the choice is then discarded); Lock does release the one-dialog turn, so a dialog that never
  answers cannot block later Save as attempts after Lock or a server replacement. The turn ends
  when the dialog answers; validating the picked place (which reads that folder and can stall on a
  dead share) runs afterwards with cancellation still observed, and a stalled check keeps one of
  four validation slots until the filesystem answers; with all four held, further Save as attempts
  are refused until one returns (second review R2-M2). If Save new copy abandons an old partial it
  cannot reach, the notice saying so travels with every later result of that save, failures
  included (R2-M3). A cloud-synced or shared chosen folder (for example OneDrive Desktop or Documents)
  uploads the partial plaintext and the probe name as they are written. A chosen folder inside the
  app's own data or vault folder is not refused (documented, not enforced).
- **Transfers rows and Show in folder (Transfers UX, PR #51).** The row projection now also
  carries plaintext byte counts (received, saved, declared total) and, for a saved row, one word
  saying whether its recorded folder is exactly the resolved Downloads folder. Sizes and that word
  only: no path, folder or file name reaches the renderer through them. `reveal_saved_download`
  is `os-facing`: it takes a Download ID and revision, runs the same bounded read-only identity
  check as the saved-file check, then asks the system file manager to show the file selected; it
  never opens or runs it and returns no path. The check and the reveal are separate steps, so
  another account able to rename entries in that folder could swap the name between them; the
  file manager then shows the swapped-in file selected, still without opening it. On Linux and
  other non-macOS Unix the reveal hands the folder to `xdg-open`, with a trailing `/`, so a
  launcher that resolves the path itself refuses a file swapped in for that folder in the same
  window instead of opening it; a launcher that normalizes the path first (GIO may drop the slash)
  would still open such a file (only someone able to rename the folder's parent could arrange it;
  the complete fix is the file manager's D-Bus `ShowItems`, a new dependency, not taken). A path
  with no parent folder is refused rather than handed to `xdg-open` itself. Windows passes the path
  quoted inside `/select,"<path>"` (raw, so it is not quoted twice), which keeps a comma in the
  saved name from splitting it; a path containing `"` (no Windows name can) is refused. A
  compromised renderer can call it repeatedly: the two saved-check slots bound how many checks run
  at once, not how many windows open, which matches opening links (`open_external_url` has no
  bound either); the windows show Mewtual's own saved files only.
- **Fences.** In-session journal transitions require the original export lease; the Resume
  preflight's edges require a preflight observation bound to the actor lifetime, Root authority,
  storage mount and transfer epoch, plus an exact journal CAS; all require the original native
  invocation. Writes finishing after Lock, freeze/thaw, remount, Pause, Remove or Save new copy
  persist nothing, and a recovered save returns its path only if still authorized after cleanup;
  that cleanup releases the record only while it is still the one recovered (no other cleanup
  holds the claim and the preflight's observation is current).
  Native rechecks the invocation and lease before every plaintext write attempt and again when a
  queued blocking step starts. A session that finds the file shorter than its verified offset
  stops instead of zero-extending. Publication and Pause/Remove/Lock serialize on the session
  commit guard. Remove, Keep partly saved file and Save new copy hold a process-wide claim per
  Download that outlives a dropped invocation until its delete ends, so Keep can never promise a
  file a pending delete may still remove; Save new copy retires every observer before deleting.
  Plain Resume takes that claim only around its intent change, so it cannot commit while a
  cleanup runs, and never holds it across destination reads that could hang; a Resume preflight
  started before a cleanup has its edges refused because the cleanup invalidated its observation.
- **Residual risks.** Filesystems without stable identities, birth times or locks (some SMB/FUSE)
  keep the non-resumable writer, which like the journaled path does its file work on the blocking
  pool, so a stalled share pins one blocking thread, not an async worker; FAT and exFAT are
  refused before writing. A volume whose device
  number changes across reboot reports Changed. The destination folder is flushed after the link
  and before Published is recorded (PR51 M2), but flushes are best effort, so power loss can still
  lose a just-published name on filesystems that ignore them; Transfers then checks a saved row's
  file (read-only, bounded, fenced by session and row revision; user decision of 23 October) and
  says when it is missing or replaced, offering an explicit Save again, and Clear keeps the
  staging name when that is the only copy and says so. The check reads the saved folder from native
  only; the renderer gets one of four words, never a path. A destination that
  hangs during the guarded link can delay Lock, as the existing writer could, and every other
  command that takes the process-wide session commit guard until the operating system gives up.
  The post-publication media check reads the destination outside that guard and off the async
  runtime. Remove keeps a
  partial it cannot check tracked as Removing; every other file it leaves on disk is reported to
  the user. Unix code is compile- and Clippy-checked for an Android target but never run on the
  Windows development host.
- **Retained store.** A record write refused by a full volume before its rename removes the torn
  successor (and an empty new transfer directory, or reports the refused directory creation)
  instead of poisoning the store; failures at or after the rename, a failed cleanup, and process
  crashes keep the existing fail-closed behavior. The released reader refuses a store containing
  any V2 record without changing a byte (verified with real fixtures).

## Public MLS source-catalog boundary (19 October)

Connected-peer snapshots and evictable descriptor tables are not complete MLS source rosters.
The new catalog has no permanent320/512-member cutoff. Each page examines at most64 raw leaf
positions and retains at most four distinct public signing keys, with no full-roster clone/sort.
An opaque native summary attests BOTH copied key lengths for one exact group instance/epoch;
a borrowed credential-length check precedes the indexed OpenMLS copy. Actual restored oversized
signature/HPKE and credential fixtures pin this ordering. MLS loading and initial native roster
observation can still copy/traverse the complete roster and are not covered by the page bound.

An inactive removed receiver may observe its current public tree; catalog validity must never
be treated as local membership, native account/entry, file intent, helper route or work allowance.
Same-epoch replacement groups reject old views, and normal self-removal advances the epoch and
retires old views. Caller cancellation and local Busy cannot consume an unstarted proposed
nonempty source batch; sparse empty pages must advance and yield. The live native requester now
captures original Root/native ownership. Signed helper and nested exact-source responses are
authenticated before staged ciphertext; both AEAD success and rejection repeat original job,
bridge-effect and KeepWork checks before storage or durable bad-candidate verdicts. Preparation
reserves route custody before durable debit; subsequent commitment consumes source coverage.
Local pacing and at most two later Unavailable sweeps preserve finite work without pretending
that a negative batch proves global absence. Four focused TCP/native bridge scenarios pass;
combined programme and physical network acceptance remain open.
Finite Keep allowance may expire
before a large catalog is exhausted; budget exhaustion must never be reported as global absence.

Streamed external publication now creates an absent destination with a same-filesystem hard link,
refusing collision without an overwriting fallback. Failure cleanup removes only staging, never
a destination another local action may have created. Successful linking remains committed even
if staging cleanup fails. This protects the destination-collision boundary, not against a same-user
process with authority to modify the source `.part`. The separate private Download journal above
implements encrypted acquisition resume, with a fresh external export rather than a saved path/offset.

## Connected file-source activation checkpoint (19 October)

Source kind30 requires current native account/exact entry, actor generation, Root membership/
epoch/policy and explicit authenticated P2P permission. An unknown/unbound sender cannot spend
an original requester's quota or start storage. Finite current-sender ingress debit precedes
signature work; current C/B MLS keys, fixed helper, exact local source, full group/epoch, signed
window and bounded freshness/replay/work checks precede read admission. A receives no claim of
a direct C connection. The captured B descriptor/proof/actual connection incarnation cannot be
refreshed by a replacement; native freeze/unlock likewise creates new work authority only.

The source worker carries no Root, mutable store or signing key. A process-stable source credit
is shared independently by the actual worker, pending metadata and final response. Cancellation
and panic cannot recycle another owner's memory allowance. Only current positive storage plus
native/Root/route scope and the exact two-second deadline authorize a Present send; reply receive
does not cancel that independent final gate. Synchronous final admission is the boundary: later
revocation cannot retract bytes already submitted. Signed negative replies establish observations,
not global absence or durable remote custody. Helper29 now serves exactly one authorized hop,
with one prepaid1MiB chain per original C/group,4/group and8/process. Its five route records are
reserved before admission; four timed-out lower requests cannot strand a later admitted child
or release the charge early. The selected source must equal the current named DeviceId AND
captured MLS key, not merely any signer listed in the grant. Final Found keeps that A's original
two-second scope and parent C scope, excluding reply lifetime. Lower bytes and output inputs
retain independent same-credit owners across final refusal and cloning. No dial, recursion,
URL fetch, cache write or file-wrap key crosses this worker. Requester/Keep and combined bridge
acceptance remain unfinished; none of this implements live voice V2 or media relay.

## Congested driver and queued recovery boundary (PR 48 revision)

A signed current-epoch Since requester can hint that a held document lacks its frontier. This
cannot open a document, create membership/source proof, dial a peer or authorize imported data.
Unknown hashes need not exist. Without verified progress, at most one hint/document/full member
is admitted each30seconds. A fully accepted signed incremental response which imports new
original signed operations re-arms only that document/authenticated responder. Empty/duplicate/
cursor-only replies, local edits, another source and partial-error imports cannot refill it.
A valid prefix still remains additive and queued for recovery after a rejected tail. The256
retained entries refuse new identities when full after expiry pruning; endpoint rotation cannot
refill the same member's budget. Actual connectivity/local membership are required. Hints
use the existing bounded recovery queue without evicting work; saturation can defer them until
periodic reconciliation. A dirty bit on an older owned wait prevents stale empty completion from
erasing newer admitted intent, even through legacy fallback or hint-table expiry. This adds bounded
retry work chosen by authenticated members; it establishes no universal latency or congestion SLA.

Application congestion cannot suspend swarm responses/connection revocation. Shared affine
credits bound declared queued ingress/response custody (64 MiB/driver, 128 MiB/process), with
separate count and per-peer stream limits. This is not a bound on libp2p codec/socket or total
application memory. Rejected requests fail honestly; local gossip loss requests ordinary signed
reconciliation and grants no authentication or freshness evidence. Old queued input is never
rebound to a same-peer replacement connection. Coalesced lifecycle events retain original issuer
versus carrier distinction, and recovery wakes cannot be starved by path churn.

The released two ordinary per-peer request owners are preserved, with one additional reserved
maintenance owner for kinds 2/4/12/26. The tag is an untrusted capacity hint, not an identity
or service grant; malformed and forged maintenance frames still fail normal Root checks.
All driver/process byte, record and request totals remain unchanged. Classification remains
charged through last actual payload/responder/lower ownership. This prevents ordinary traffic
occupying the membership owner, but does not establish progress for every request under
continuous competing notifications or bulk work; combined-load acceptance remains open.
The three-owner peer bound is an explicit denial-of-service tradeoff: six Noise identities can
fill a driver's sixteen total request slots, compared with eight at the old two-owner bound.
All sixteen still require actual last ownership to retire. Two ordinary owners preserve released
overlapping legacy signalling capacity, but neither classifies voice separately nor provides an
ACK/retry delivery guarantee for that protocol. Aggregate bytes/records can also cause refusal.

Automatic cached/reciprocal/probe work captures current Root, epoch/policy, descriptor and
connected proof/lease authority before transport waits. Driver admission rechecks it; Root
completion checks it again before peer-health effects. Pre-commit refunds bind to an opaque
original policy-window owner. Notification ACKs are local submission evidence only, and driver
reply disposal prevents a hostile helper accumulating unneeded answers in Root completions.
Actual lower custody survives waiter retirement. Local reconnect/manual immediate ACK paths
retain their existing authorization and limits and are outside the detached-wrapper claim.

File searches rotate beyond absent/busy preferred candidates without trusting them as holders.
Actual connected eligibility is separate from preference rank, and each chunk/round has a
320-peer tried cap while existing deadlines, page bounds and four/eight/one attempt limits stay
authoritative. Different wrapped keys for the same ciphertext are authenticated independently;
an opening failure rejects only the exact reference, including across retry rounds.

Quiet document reconciliation uses one owned monotonic 30-second timer, gated by active local
membership, open documents and an actual connected bound current member. It adds bounded
periodic requests to an existing member, without adding dial or membership authority. It
preserves source cooldowns, original request ownership and queue limits. Cancellation and ready
incoming traffic cannot indefinitely postpone a due local turn; deadline overflow disables the
wake. Diagnostics do not create work. This cadence reveals periodic activity to connected
members and does not guarantee progress when every eligible source is unavailable or malicious.

Automatic receipts cannot wait ahead of inbound event polling. Their detached jobs retain exact
member/descriptor/connection/deadline authority and actual lower custody in the existing 32-group/
64-process submission pool. A bounded persistent admission turn prevents receipt backlog from
monopolizing each newly released slot ahead of repair forwards; this does not establish broader
cross-group fairness or progress under all aggregate pressure. Busy intents remain queued, while
admitted best-effort notifications may still fail. Only authenticated remote receipt changes
confirmation evidence; local queue/ACK observations cannot do so.

## Detached discovery boundary (2026-10-18)

Connected maintenance holds no mutable MLS/store owner while waiting on peers. Driver authority
is prepared only after a real process grant. One FIFO semaphore acquisition per Actor survives
cancelled select observations, preventing already-busy actors from repeatedly taking a cold
actor's registered turn. Waiting holds no local flight, signed context or request. Unused
admission is released when no local work is eligible; actual Lower custody is never refunded.
Progress still depends on Actor polling and actual lower retirement; this is not a wall-time
guarantee or proof of fairness for other shared resource pools. Driver authority
and fresh actor completion reject old root, membership epoch, effective policy, known descriptor
replacement and disconnect/reconnect results before positive evidence or empty-offer deletion.
The first authenticated descriptor can be pinned while reciprocal finalization is outstanding;
subsequent replacement is irreversible. UI lock does not revoke ordinary authenticated discovery.
PEX still proves a current member signed a request-bound response, not the transport endpoint's
identity. No existing peer-bound authentication is relaxed and no private dial authority is added.
Quiet discovery also polls the released membership-commit exchange before data reconciliation.
Its independently paced rotating bound-member selection cannot be suppressed by PEX backoff.
The selector creates no new dial authority and changes neither request authentication nor PEX
health. Coalesced poll/full-discovery/finalization obligations share the existing bounded queue.

Historical endpoint-bound identity proofs remain conflict pins after disconnect; clearing them
would let weaker forwarded legacy evidence replace an offline member's transport binding.
They do not prove that a restarted member remembers this endpoint. Separate bounded readiness
records only verified outbound kind26 completion under its original live connection lease and
member/device/epoch/policy. Serving an old request cannot stamp readiness, and a held old reply
cannot adopt a replacement lease. Delayed disconnect events retain fresh live-generation readiness.
Known current member candidates on inbound-only connections may receive connected-only repair
work; arbitrary Noise peers gain no work, membership, file authorization or dial permission.
Unsupported legacy transports keep event-fenced scheduling rather than exact driver-generation
evidence. Listener persistence still requires actual local outbound Noise observations.

Actual loss of a bound current member may expedite two existing consented local-route dial
passes in the actor. One original 25s window and 60s re-arm cooldown coalesce member flaps without
extension, queued events or quota refunds. Normally the passes occur 5s and 20s after loss; late
owner polling cannot burst missed opportunities. Each due turn repeats current P2P/member
eligibility and uses the released exact-route/roster checks and process-wide endpoint limits.
Unknown Noise endpoints and stale driver-live disconnects cannot arm this hint. File reads
themselves still cannot dial. A 250ms local driver-acknowledgement deadline bounds the owner wait,
not the lifetime of an admitted command: its original driver-owned permits remain charged and
may complete once after caller timeout. Existing submitted sockets cannot be recalled. Budget
denial can still defer progress to normal discovery; this is bounded acceleration, not a promise
of connection or delivery. No extra PEX or persistence work is scheduled by the retry timer.
The membership-commit poll's exact request/nonce/epoch signature remains unbound endpoint evidence. Only existing MLS
authorization applies commits; removed requesters fail the serving peer's current roster gate.
Empty or failed probes cannot prove currency or suppress ordinary discovery. A separate 1024-
record cap precedes per-record allocation, promotion and MLS processing, alongside the existing 16 MiB
response cap. Older default peers retain at most 256 commits; larger configured legacy responses
above 1024 records refuse, while this build serves larger local logs over successive epoch polls.

Actual lower custody bounds two flights/server and four/process, including timed-out streams and
retained completions; per-target occupancy also excludes overlapping stages until actual release.
The worst case is 32 MiB/server and 64 MiB/process of retained answers; bounded signature/bundle/
record decoding scratch is additional, and the signature transcript is released before decoding.
Queues/waiters and one supersession refresh are bounded. Shared capacity retirement wakes only
queued actors. Signed-record mutation requests sealed core persistence independently of chat and
rendered route changes; duplicate/liveness events do not cause disk writes. Transport frames may
allocate up to the pre-existing lower frame ceiling before the narrower per-kind response cap.
Automatic cached dials and mesh repair now use the bounded detached submissions described above.
Local reconnect, explicit manual redial and rendezvous waits retain separate scheduling boundaries.

## Voice V2 implementation boundary (2026-10-18)

V2 foundations are not a live forwarding or endpoint-authentication guarantee. Typed native
resource admission bounds engine work and survives lost UI waiters; it grants no signing or
plaintext delivery authority. Current-member/directory/policy queries are snapshots, never
permissions retained over awaits. The native packet ledger has a one-time allocator claim per
join lease, exact ciphertext retry identity, bounded replay and exact AAD/sequence/ciphertext
delivery binding. Unused native watcher/active-join owners additionally reject stale challenges,
renewal regressions and removal/re-add reuse; a public announcement alone grants no liveness.
Root's native lifecycle registry now calls synchronous member retirement inside the actual observed
membership transaction, before re-add and fallible additions. Retained
presence clones remain revocable and charged after their visible row disappears. Its caller must
still connect the native presence/three-flight confirmation owners, current offer ownership and
actor-turn authority before exposing them through IPC. Native confirmation binds Submit to the
current action/reservation, keeps validated progress through capacity failure, and consumes only
opaque exact signed-flight receipts. Pair pins outlive roster refresh; only successful newer-pair
promotion retires old authority. These unused native paths do not themselves enable live calls.
The standalone WebCrypto broker does not make those decisions. Browser-managed randomness and
secret memory remain browser responsibilities; no RAM zeroization or signalling ratchet is claimed.
Legacy calls remain in use until V2 integration and compatibility acceptance; their existing
recipient/replay and arrival-time presence residuals are not closed by these unused codecs.

Process/helper foundations separately retain original-issuer limits and immutable helper
packet/final-edge replay state across controller and actor changes. Detached effects capture
irreversible actor/session/policy and both issuer/final-member generations; remove/re-add cannot
revive them. Desktop actor attachment now shares the exact process pool and captured session ticket;
native row removal and pre-await lock revoke old owners. A separately committed UI authorization
generation prevents an older unlock from clearing a newer lock while revocation hooks wait.
Voice attachment exhaustion never grants authority and does not block otherwise valid vault/chat
access. The directory-incarnation observer runs for newly accepted authenticated operations,
including compound deletion/recreation, buffered dependencies and prefix-applying errors. Local
no-op, remote duplicate and rejected operations cannot replay deletion authority. Narrow raw-column
budgets precede expanded-change allocation; this does not close legacy CRDT admission or R6
semantic-binding limitations. Driver authority checks are the lower
admission boundary; revocation cannot recall bytes already submitted. Actual lower/worker owners
retain affine flight capacity after cancellation. The V2 logical clock advances through wall
rollback using local monotonic elapsed time, so pruned protection cannot become valid again.
Clock corrections can impair interoperation; this protection is process-local and restart ends
all joins. No helper confidentiality/live-routing claim follows from this unused foundation.

The inert V2 transport seam bounds framing before copying/verification, charges requester/process
work before signatures, and checks the affine exact-frame admission again at final origin commit.
A helper's valid signature cannot claim final endpoint admission: status and responder are bound
to the original envelope's role/target. Typed prepared replies retain verification and exact first
helper/public admission custody through byte clones and the driver's serialized lower copy.
Original requester/actor/policy, route/epoch/descriptor/proof/connection and five-second admission
deadline suppress delayed sends; reply-wait retirement is deliberately excluded. Cached helper
bytes cannot adopt a replacement actor/room or extend their first permit to claim current custody.
Room fan-out receipt validity does not require every original edge to remain live. Driver-owned connection leases revoke before event queues
are drained, so same-peer disconnect/reconnect cannot revive queued helper or maintenance effects.
Native Root descriptor/proof/policy/epoch gates remain additional checks. Source work shares that
driver custody while retaining distinct attempt/ACK settlement, and encrypted source grants require
the exact native cached packet, current pair and current action. Controller/call parent revocation
closes watcher activity before another actor turn. The trusted public-control queue now commits
original allowance with exact native recipient custody; announcements alone never admit presence.
Encrypted endpoint delivery and UI V2 mode remain disabled. Legacy transports without connection-lease support retain event-time
maintenance fencing; upgraded helper work refuses them. Already submitted bytes cannot be recalled.

Affine production call grants retain their exact room allocation and 256 declared bytes through
actual last-owner drop. Synchronous revocation closes effects without refunding those bytes.
Room owns only lease revocation handles, so retained grant custody creates no ownership cycle.
The public Rust `from_lease` adapter is a trusted lifecycle boundary, not membership enforcement;
the production native bridge obtains charged grants from its exact product actor. Endpoint start
additionally recognizes exact actor/policy and room issuer registries. Root keeps only Weak call
custody, so losing the last native owner cannot leave its LocalJoin alive. Native public-key checks
are structural SEC1/key-reference checks; WebCrypto import must validate the curve point before
derivation/confirmation. Prepared encrypted ingress leaves replay and tokens unchanged until the
final origin transaction succeeds, but live Group/Policy endpoint admission is not yet connected.

Clock housekeeping can collect cold caches while locked but cannot reconstruct authority. Group
membership/epoch/revision evidence and native pair/replay/allocator tables survive collection;
live origin pair pins retain exact key bindings. Confirmation source work captures the original
deadline even when no collector runs. Source deadlines are immutable reservation properties,
with wall expiry checked independently. Actual lower/payload owners retain credits beyond cache
expiry, and uncertain WebCrypto operations have no TTL refund. No collector is entered through a
resource charge callback or while holding the process registry across ledger locks.

Pending crypto authority captures native pair/action/token revocation owners rather than trusting
public derivation/flight data. Sign and token consume retire pending engine eligibility; actual
engine/payload credits are independent. Native confirmation restart retires old Proof/Finish
tokens permanently, including attempts to obtain a new grant for that old token. Hello proposes
a new attempt and instead binds its native stored sequence to the pair's accepted floor. Only
closed validated native progress advances that floor; a lower completion cannot revoke a queued
newer Hello. Final token commit repeats the fence. No pending grant converts into historical
success. The future Endpoint queue still needs prepaid exact-result receipts, current OfferId/
attempt binding and native lost-reply recovery before these seams can enable live V2.
The inert browser confirmation registry now keeps exact frozen computation/result custody
through admission/commit uncertainty in the surviving broker, with a combined 32-record cap
and shared conservative byte/engine limits. Engine failure stays failed; temporary queue
pressure stays retryable. Full closed replies bind exact identity/input/result tags; no
confirmation plaintext reaches RTC and historical success grants no fresh pair authority.
Explicit retirement wakes callers while actual admission/engine/RPC promises retain custody.
Native Coordinator action registration/admission/settlement currently compiles only for contract
tests; it establishes no production IPC enforcement. The sync typed-action factories remain
inert production Rust seams. That native model checks exact opaque Root action, native call
lease/scope/process-pool registration and idempotent actual engine admission. Settlement latches
before a delayed admission, and first signing/closed-confirmation effects serialize against the
same fence. End/lock/replacement cannot refund an admitted engine. The combined native queue
retains at most 32 pending/terminal identities. Small terminal metadata now shares the action's
prepaid record and fence: native hashes exact bounded returned bytes, stores accepted and closed
rejected outcomes, and checks the original clock and post-transition owners on retry. A retired
receipt remains historical metadata; compatibility effect APIs reject it. Closed validation and
checked state preparation precede token consumption/signing, followed by infallible publication.
This seam has no browser commands or complete continuation/result dispatch integration.
A capacity reserve releases only unused bytes on close, preserving actual loans and
slots; closing it is not evidence that a workflow or uncertain engine has completed.

The narrow SDP foundation prepays192KiB, one Crypto lane, two Forward lanes, two continuation
slots and ordinary endpoint/helper origin records before a nonce or positive incoming admission.
It supports one local and one remote 8 KiB SDP, one Source record and two actual lower holders,
bound to one native pair/OfferId and fixed initiator/responder role. Crossed Offers refuse before
ACK or replay mutation. At most two current helper identities are immutable for that exchange;
changing a helper cannot allocate another protected lane or reset original traffic allowance.
Readiness and work deadlines cannot extend each other; actual lower/engine custody survives them.
A bounded zero-copy untrusted header peek can select only this existing exact capacity owner;
it authenticates nothing and cannot skip signature, membership, scope, replay or origin checks.
Retryable affine ACK completions retain their original request/response/authority and repeat
those checks; a busy reserved lane consumes no requester allowance. Native budget composition
tests do not prove browser-copy ownership, general SDP action integration or RTC delivery.
Full-chain integrated progress and native/browser/RTC result recovery remain requirements.
General Pair.open is not a live adapter path;
SDP/ICE still need native current-offer receipts and charged dispatch/result ownership.

## Pre-upload video editing boundary (2026-10-19)

A video added to the chat or announcement composer, a wiki page or the Files tab opens
`VideoEditor.svelte` before upload, unless Shift was held through the drop or the picker click.
This is a sender-side product feature with no protocol, wire or native-command change: the result
is an ordinary `File` that goes through the existing `begin_file_upload` path, limits and
magic-byte check.

What the honest sender's client guarantees:

- **Removed time is absent from the uploaded bytes.** An edited video is decoded and re-encoded
  from the kept frames only (`copy: false`); no packet is ever copied. A packet copy would have to
  start on a key frame and so could carry seconds of cut footage into the file, hidden from a
  player but present for anyone holding the bytes. A frame is encoded only for the part of its
  display time inside a kept range: a frame wholly inside removed time is never encoded, and the
  frame already on screen at a cut point (it began up to one frame earlier) opens the next range,
  which is also what the preview shows there. Mediabunny's encoder-support probe encodes one frame
  into a discarded null target that never reaches the output. Verified against real codecs in
  headless Edge (MP4, MOV, WebM), not only in unit tests.
- **Descriptive metadata is not carried into edited uploads.** The output container is written
  fresh with an empty tag set (`tags: {}`), so the source's title, comment and the location or
  device tags phone footage often carries are not copied. Checked end to end for title and
  comment; other tag kinds rely on the muxer writing only what it is given.
- **Output is bounded** by the server's upload limit (or the 1 GiB protocol ceiling while that is
  unread): `CappedBytes` refuses to grow past it and the export stops. Assembling the final Blob
  briefly holds about twice the output.
- **Parsing surface.** Decoding uses the WebView's own decoders, as previewing does. Mediabunny's
  JavaScript demuxer is new parsing surface on top of that; its worst case is a hung or crashed
  page, not code execution outside the WebView. The editor opens the sender's own pick, but that
  can be a video previously downloaded from a peer, so peer-authored bytes can reach it. Inbound
  inline media and the native-decode rule for images are not changed by this path.
- **Video with transparency is refused** before editing: Mediabunny would need blob-URL workers
  for it, which the CSP blocks. The test is whether the first packet carries alpha data, not the
  container's alpha flag (Chrome's recorder sets that on opaque canvas captures too). A file whose
  alpha only starts later fails at export, closed, with the generic message.

File drops (2026-10-19, follow-up): the main window now sets `dragDropEnabled: false`, so files
dropped from the OS reach the page's drop zones as HTML5 drops (with Tauri's default, wry handled
drops natively and switched external drops off for the whole webview). Three browser defaults come
with that, and `drop-guard.ts` closes each for drags that start outside the page:

- a file dropped outside every zone would navigate the webview to it; a link dropped anywhere
  that is not a text field would be followed (there is no back button in this window). An
  unaccepted `dragover` gets the drop effect `none` and the `drop` has its default prevented.
  Only enabled, writable text-entry fields keep their native text drop, and visible
  `<input type=file>` controls their native file drop; every other control (a checkbox, a slider,
  a read-only field) is guarded like the page, since the engine's fallback there is to navigate;
- a file released over an embedded third-party player (the `frame-src` sites) would be delivered
  to that site's page. While files are dragged over the window (from outside or from within the
  page) every iframe has `pointer-events: none`, so the drop lands on this page beneath it: in the
  chat that is the chat's own drop zone, which attaches it there; elsewhere it is refused. The
  rule is in `drag-drop.css`, a stylesheet loaded from the app's origin, because the shipped CSP
  carries a Tauri nonce in `style-src` that makes the browser ignore `'unsafe-inline'`: a
  `<style>` made at runtime or a `style=""` attribute would be refused in production while
  working in development and every test. The shield lifts on drop or dragend, on the first pointer
  event after the drag (none fire during one), or after 3 s with no drag event; it does not lift
  on a short silence, since `dragover` may come only every ~550 ms or only on movement.
  **Not covered**: a drag that enters the window directly over an iframe without crossing this
  page first is seen only by that frame;
- the drop zones accept file drags only, with the effect pinned to `copy`, and their drop handlers
  ignore anything that is not files, so text dropped on a composer or the wiki editor is the
  field's own native drop, and the source app never sees a "move".

The page receives only a dropped file's name and contents, never its path (Tauri's handler used to
deliver full paths, though nothing listened). Nothing native listened for Tauri's drag-drop events.
Whether a real OS drag reaches the zones, and whether `shiftKey` is set on such a drop, has not been
exercised by any automated check; unit tests pin the configuration, the guard, the shield and that
no production module builds a runtime `<style>`.

What it does not claim:

- An **unedited** upload sends the original bytes, metadata included, exactly as before this
  feature existed. That covers the editor's one action on an untouched clip, the original-file
  button when the editor cannot open a file or an export failed, and anything added with Shift.
- "Post now" sends the composer only if it still holds what it held when the editor answered
  (text and reply target; for an edited clip that is after the export, while the modal blocked
  typing); otherwise the video is attached and nothing is sent. It is the composer's own send, with
  its own guards, not a separate path.
- Nothing here is enforced against a modified client or verifiable by recipients: they receive a
  normal video and cannot tell whether, or how, it was edited. The original stays on the sender's
  disk; the editor never touches it.
- Re-encoding is lossy and may change codec (QuickTime becomes MP4/H.264; WebM becomes VP9/Opus).

Clip maker (2026-10-20). A clip with anything added (text, stickers, other videos, music, sounds)
or its own sound changed is drawn and mixed frame by frame by `exportClip` (`clip-export.ts`).
The properties above carry over, and for the same reasons:

- **Cut-out time is still absent.** Frames are drawn only at kept output times, from each video's
  kept source times (`layerSchedule`), and sound comes only from kept ranges (`soundPieces`).
  Checked in headless Edge frame by frame and by frequency, not only in unit tests. The file is
  written fresh from pixels and samples; no packet, tag or file name of any source reaches it (the
  output keeps the picked file's stem as its name, as before).
- **Media is local.** The clip maker reads files the person picks or drops from their own disk,
  emoji drawn by this window, sounds synthesised here (`clip-sfx.ts`), and Studio songs read from
  this device's own Studio store. Nothing is fetched and no `catcoms-media:` URL is read; server
  stickers and shared Files media are deliberately not offered yet. SVG and AVIF are refused as
  pictures. Every file is size-checked before decoding (`MEDIA_LIMITS`), and because bytes say
  little about decoded size, each is also bounded by what it decodes to, before decoding: a
  picture's dimensions are read from its header (`imageSize`; for a GIF, its screen grown to hold
  every frame, since the browser decodes a frame larger than the screen at the frame's size) and
  anything over 40 megapixels is refused, then kept at most 2048 px; a sound is decoded only as
  far as the clip can use (its length plus 30 s) and never past ten and a half minutes of samples
  at 48 kHz. Sound files are demuxed by Mediabunny (all its containers) and decoded by WebCodecs,
  the same surface as the video path; a codec WebCodecs lacks (ALAC, ADPCM) is refused, not
  played some other way. The session holds
  at most 64 media items and 1 GiB of decoded media. Counts in the document are bounded (24
  overlays, 32 sounds, 3 videos, 900 keys a path) and composed clips at 10 minutes and 1920 px.
  Those budgets are asked BEFORE anything large is made: decodes and song renders run one at a
  time through one queue shared by every editor (`JobQueue`), each admitted against its bin's
  remaining room before it allocates its output. The bound holds across editors, not only within
  one: closing an editor does not free what its running job holds, so an offline render (which
  cannot be interrupted, and holds its whole output until it ends) keeps its turn to the end
  however its editor went or whatever the person stopped. That rests on an assumption: a render
  always ends, because the engine's suspend callbacks and drum hashing all complete; a render
  that never ended would hold up every later heavy job until restart. A job that holds no media
  yet (waiting on a Studio read, say) is let go of as soon as its editor gives up on it, however
  many hang. A decode holding its output that stalls (a crafted file) can be let go of too, so it
  cannot block every later editor, but only one such job at a time; a second waits until the
  first ends, and since the queue runs in order, two stalled decodes block every later add in
  every editor (song reads and renders too) until restart. At most two jobs
  holding media are therefore unsettled at once, each within `MEDIA_LIMITS`. A
  cancelled editor starts no queued job, and a render, mix or decode cancelled part way never
  reports success, starts no further allocation, and releases the pictures it held. Posting waits
  until nothing is still being added, or until the person stops what is still pending. Added
  videos stay files in the bin (probed, decoded only frame by frame while previewing or
  exporting); limits on their size and length are a recorded follow-up.
- **Studio songs are peer-authored content** (the channel's Studio is shared). They go through the
  same validation and resolution as pressing play in the Studio (`scorePlaybackFromNative`,
  `planJamArchivalPlayback`, the take limits), and a song that cannot be resolved is refused with
  the Studio's sentence, never replaced by another version. Expired songs are not offered. A song
  is checked against the channel's index again when it is loaded and again when the clip is
  posted (`checkSongsOffered`), so one that expired or was deleted while the editor stayed open is
  not posted; one that expires while the clip itself is being exported still is. They are rendered by the real
  `JamEngine` into an `OfflineAudioContext` that is never connected to the speakers; the
  `runningView` proxy only tells that offline engine its context is running. Putting a song into
  a clip posted elsewhere on the same server is the person's own act, like quoting a message.
- **Text effects** are drawn from the app's own stylesheet rules, frozen per frame into SVG
  `foreignObject` images loaded as `data:` URLs (a `blob:` one would taint the canvas). Layout
  happens in an off-screen shadow root outside `<body>`, so the chat effect runtime never adopts
  it and nothing makes sound; the library's previews sit in `.text-fx-key-preview`, the runtime's
  silent picker-preview class. The page itself styles only through CSSOM and constructed
  stylesheets, which the shipped CSP allows. Each snapshot carries its own `<style>` element and
  `style=""` attribute INSIDE the SVG image: an image document is not governed by the page's
  `style-src`. Checked in Edge under the shipped policy with Tauri's runtime nonce added (the
  page's own inline style was refused in the same run, while the snapshot's styling applied).

It does not claim that recipients can tell how a clip was made, that emoji and text look the
same on every machine (they are drawn with the sender's fonts), or that two renders of the same
music are bit-identical (they differ by float rounding, about -140 dB).

## Volatile Studio edits and orderly lock recovery (2026-10-18)

Working editor projections are unconfirmed local intentions. They never replace authenticated
native views, causal registers, recovery evidence, group binding or authorization. Delayed first
delivery checks its original epoch/trust binding again after asynchronous preparation; exact
retries cannot silently adopt a new epoch or ticket. Only never-submitted entries coalesce.
Submitted identities and ambiguous outcomes remain immutable until ACK or explicit discard.

The encrypted UI continuity record may contain a bounded owned Studio queue for orderly lock
recovery: 512 records, 8 MiB of PIX file bytes, 12 MiB serialized Studio data, 16 MiB total envelope and
the original independent 1 MiB non-Studio allowance. Admission includes UTF-8, outer escaping and
future request/diagnostic reserve. Disk reads check physical size/regularity and use a bounded
read before authentication. Restore validates typed requests and original scope/group, holds
them until an explicit action (Save, retry, discard, or leaving the record's own document, which
saves it), and never restores a native view as authority. Opening a document never sends its held
records, and admission re-reads a document it holds no view of before comparing a record's
authoring binding; an unread or superseded read sends nothing and does not count as an attempt, so
a later retry is admitted afresh. No plaintext
browser fallback exists. Lock proceeds immediately even if raster staging/serialization fails;
the failure is disclosed and previous sealed continuity is preserved. A hard crash between a
native commit and continuity capture can still lose the latest receipt: this is not a write-ahead
log or crash-atomic Studio transaction. The existing lock coordinator retains its immutable
continuity argument until unlock for exact racing-close/retry ownership; clearing the editor is
not a RAM-zeroization claim. Older clients may reject envelopes over their old cap.

Local media previews validate the complete working composition and actual native group/channel;
failed/uncertain Save state is checked both before and after asynchronous preparation. An ACK of
the same pixels/music does not revoke playback; changed effective content, actual overlay binding,
settlement, membership and lock do. Data-only update notices re-read before semantic comparison.

## Closing retry and receive cardinality correction (2026-10-18)

An accepted Closing retry can bypass global inventory only to authenticate the actual scoped
intent file, match current local membership/author, typed envelope, basis and retained branch
evidence, then flush that same file and its parent unchanged. Terminal disposal also checks its
own historic provenance. No new acceptance, source mutation, ciphertext replacement or partial
budget is allowed on this path. Failed flushes return no acknowledgement and rotate both intent
and inventory freshness before I/O. New authoring and commits still require complete inventory.

Preserving a native Save receipt must not restore its older projection over a later Read. Frontend
actual-read serials fence that display update independently of acknowledgement, and reconciliation
is awaited before dependent first-frame work. Navigation-only fences are excluded from those
serials. A pre-Apply epoch refusal is known not written; an earlier ambiguous attempt remains
uncertain. Shared sound-file reads separately enforce a native 4 KiB cap, sixteen current recipes,
serial registration-aware cancellation and post-await scope/trust/listing/session checks.

The receive inventory's cumulative record ceiling is now 1,024, matching its existing directory
ceiling; 64 was incorrectly treated as sufficient for a vault containing several records per
document and multiple local servers. The 8 MiB authenticated-read and 256 KiB cold-validation
limits, restart accounting, per-cursor-step bound and detached worker pool remain. Existing
synchronous complete-scan callers may authenticate more small warm records in one custody visit;
they have no 250 ms guarantee. Resumable InventoryRuntime visits retain their existing deadline.

## Studio inline media and sync diagnostics (2026-10-18)

The existing Media preference now admits PIXA to its bounded application-owned decoder; filename
and MIME are screening hints, never proof of content, author or membership. Native authenticated
manifest caps, 9 MiB input limits and complete PIXA/PIX/take validation precede rendering or synth
admission. On-demand and author blocks remain effective. One inline manager serializes native
reads, retains two packages and 128 observed hosts, expands current rasters only and owns one
repaint timer. Silent visual loops do not resume audio. Sound requires a local gesture through
the existing StudioAudioSession. Token-owned teardown cannot stop a newer card's audio; failed
starts do not claim playing state. Late IO/audio results cannot repopulate revoked scopes.

Post to chat preserves draft text and normal durable Send identity. It uses the returned fileshare
CID, never a Studio blob address, after streamed upload. Navigation including ABA, membership,
lock, readiness and close intent fence every asynchronous composer mutation. A late upload can
remain a file without becoming a new unsaved draft after continuity has already been captured.

Sync pause reasons are bounded local diagnostics, cleared on resume and lock, and never authorize
repair or claim corruption/settlement. Whole explicit access must succeed before resume; old Read
ACKs cannot clear newer authoritative pauses. Lossless actor sequence/native incarnation order a
bounded cache of 128 locally selected server observations across navigation. Reset or eviction
forgets the watermark and requires a fresh successful Index read to reconcile current state;
the diagnostic UI does not claim replay protection beyond that cache/session boundary.

Owner repair remains an explicit decision between actual receipt candidates in Server settings.
Normal maintenance and already selected repair work resume automatically; neither the UI nor a
timer invents a winning receipt. Missing owner tenure history cannot be fixed by elapsed time.

## Gate 7 UI completion candidate boundary (2026-10-17)

Main-window repair commands now expose only the existing actor/store owner decision. The
renderer echoes two actual candidate receipt hashes and one selection; it cannot supply tenure,
receipt bytes, sequence or signing authority. The backend rederives the pair under custody and
requires current verified/durable owner authority. Scheduling is not completed repair. UI reads
and choices invalidate across source and Index/Registry notifications, including in-flight reads;
failed discovery never hides the scoped repair controls. Native reply loss after scheduling is
uncertain, not proof of no write. Restore/Copy remain ordinary content Saves, not fault clearing.

Closing Save is a distinct local draft route with exact basis/branch/nonce/body. The actual signed
close comes only from the local sealed owner journal and is rechecked against current source and
Known tenure for new authoring. Lookup failure is carried as data through terminal classification;
it cannot authorize a new capture and cannot strand an accepted retry. Captured plans retain only
that verified close and still recheck membership, tenure, source version, basis, target and media
possession at S3. Missing/legacy/repair-bearing close state refuses fresh work. Ordinary peers
usually lack that journal; UI availability is not universal. Local draft Save grants no receipt,
shared publication or new network authority; automatic reviewed handoff remains separate.

PIXA deck/global playback validates complete bounded packages and reuses the archival synth and
remote provenance. Declared MIME/filename and package labels are decoder hints, never membership
or author authority. Listing≤9MiB, native requested cap against authenticated plan, encoded and
decoded caps, complete codec checks, four native cancellation debts, one active/one replacement
read and at most two encoded packages bound the path. Only the current raster expands. Explicit
local gestures may resume audio; remote heartbeats cannot. Call/session/lock/membership/Deafen
and local suppression retire pending reads and playback; returning to a previous value does not
restore currency. The global viewer cancels on close/navigation and never auto-plays incoming files.

## Gate 7 evidence boundary (2026-10-17)

Gate 6 is owner-accepted and merged at `82631a81`. Gate 7 composes existing enforcement paths;
it adds no wire/persistence authority. [GATE7-ACCEPTANCE](GATE7-ACCEPTANCE.md) distinguishes
actor/vault, real TCP, native conversion and mocked frontend coverage. The composed rotation
test requires actual recovery-before-replacement, retains deleted SFX/export rejection even
under Copy, and exercises ordinary recipe recovery with exact retries and stale-preview refusal.
It does not convert backups into PIXA, publication into peer custody, or test engines into
audible hardware/platform evidence. Current UI obligations are in [GATE7-UI-HANDOFF](GATE7-UI-HANDOFF.md).

## Score layers: add wins and nothing blocks playback (2026-10-20)

Owner decisions (docs/design-score-layers.md). No new authority: `set_note`/`clear_note` are
admitted through the same membership, epoch, gate, causal-predecessor and one-entry-key checks as
`set_cell`, and an older build refuses them fail-closed.

- **Add wins.** A clear removes only the values its author saw. A malicious member can keep a note
  alive by re-adding it with stale predecessors, where under removal wins they could force a
  delete. Either way a member can already write any note; this changes which concurrent intent
  survives, not who may write. Legacy cells and sounds keep removal wins.
- **Nothing refuses a score.** Conflicts, overlaps, a sound that is gone, notes past the end and
  notes over the cap no longer block Play, download, share or post. What cannot play is skipped
  and counted in the composer's export list (the voices `score-voices.ts` skips);
  `ScorePlayback.skipped` also counts holds the exporter had no lane for, but nothing shows that
  number yet. The composer still lists every flag to review. A Flipnote's own frames and sound
  keep their refusals; its linked Score is resolved the same additive way, so a linked score with
  skipped notes now exports what plays instead of refusing the PIXA (a declared change).
- **Amplification.** One member can stack many concurrent values on one key (empty predecessors at a
  stale frontier, bounded by the per-device and per-epoch op budgets). Voice and overlap work is
  O(n log n) on both sides (an O(n) sweep after the sort; the old pairwise walk was quadratic, 24 s
  for 20,480 voices) and the exporter caps lanes at `TAKE_MAX_LANES`. Layer values are outside the
  shared conflict budget, so that budget cannot be spent to strip other members' notes.
- **The voice cap is shared, and one key can fill it.** The 4096 cap counts voices in canonical
  order. A modified client can write 4096 distinct values into ONE early slot (say `n/0:0/<sound>`,
  varying `len`/`vol`) from a stale frontier; every later voice then sorts past the cap, is skipped
  as `count`, and is dropped from the next checkpoint (recovery still holds it). Before layers this
  took 4096 distinct addresses. Local admission caps only the attacker's own honest client. This is
  an accepted residual risk of additive merging: a member can already clear or overwrite any note.
  A possible later mitigation is to count only the first few distinct values of one slot toward
  the cap.
- **Playback voices.** Studio playback of a document may hold 48 notes (`JAM_DOCUMENT_HELD_MAX`).
  It applies only to the local Studio owner of an archival playback; jukebox decks and received
  takes keep 16 per performer. Under the 64-voice ceiling, 48 leaves 16 held voices for all live
  performers together while a document plays locally, not 16 each. A recipient may hear fewer
  simultaneous holds than the author heard; the take is unchanged. Holds playback refuses for want
  of a voice are counted per pass and shown while the score plays ("N not played"); a held voice
  is still never stolen, so a room full of live performers' holds can silence a document's notes,
  and that is now visible rather than silent.
- **The composer does not overwrite versions the member has not seen.** A layered slot with several
  different live values shows one; a write or clear of its key replaces every value the member saw.
  The composer refuses any gesture that would do that (a move, resize, rewrite, and an undo or redo,
  whose clears would remove versions added since), unless it is the member's own erase on the grid
  or the review list acting on that one key. A member who stacks many values on a key can so make
  that note editable only through the review list or an erase. "Several values" is read from
  readiness, which counts a queued choice as the only value. The guard is in this composer only: a
  modified client, or native admission, accepts such a write as an ordinary edit of the key, as it
  always did.
- **Mixed versions.** The first layered note pauses Studio sync for every older-build member of the
  server, and an older-build tenure owner cannot close the epoch. Accepted; release notes say so.

## Score additions re-authored without a click (2026-10-20)

This is a new behaviour, not just a resend. After an epoch move the renderer authors a fresh Score
addition (new nonce, current epoch) for an edit the member made, without a click. That was the
owner's choice for collaborative scores.

- It grants no new authority. Native runs the full membership, epoch, gate and causal checks on the
  new edit.
- It is limited to additions (`set_cell`, `set_note`, `set_patch`) that are proven not written and
  on the ordinary route. It is bounded to three per edit and never crosses a reset or lock.
- It extends the design question in the next section. The re-authored addition is causally newer
  than whatever a collaborator wrote meanwhile at the same cell, so it can override that value. The
  member's working view showed their value throughout. Clears and header changes are not
  re-authored, so nothing a collaborator added is removed unseen.

## Studio save resend and the batch grant (2026-10-19, `[desync fixes]`)

- **ACL (SEC-IPC-001).** `studio_apply_batch` was registered but ungranted, so the app manifest
  denied it everywhere; that was the safe direction, but it broke every burst of Score edits. It is
  now granted to `main` only (account-write). It carries no authority a sequence of `studio_apply`
  calls lacks: each item is the same signed member operation under the same custody fence and 64 KiB
  cap, natively bounded to 64 items and 256 KiB, Score-only, and not atomic.
- **Automatic resend is replay of the member's own request, not new authority.** The renderer
  resends a failed Save byte-identically (nonce, epoch, body) after a bounded backoff (seven
  resends, about two minutes in all), and only for routes whose exact retry native recognises from
  the retained signed envelope (Create, Apply, Index Apply, ordinary frames). Native still runs the
  full membership, epoch and gate checks on every visit, so a resend cannot outlive a revoked member
  or a closed epoch. Resends never cross a reset, lock or scope change. Restored work is never
  resent before an explicit Save/retry or the Save barrier for document/Studio departure, channel
  navigation or chat posting. An external prop change alone cannot grant release. A refusal no resend can change (changed
  history, retired epoch, a server or membership that is gone, an id that already exists) is never
  resent, and the member's own Retry refuses it too. The amplification bound per failed record is
  seven resends. Each resend can itself be repeated by the two busy layers beneath it (at most 4 x 6
  calls) plus an admission read. At most one save is in flight per lane, and two in all.
- **Design question, not resolved here:** an automatic resend can arrive up to about two minutes
  after the edit, with no fresh admission check (an exact retry skips it by design). In a
  multi-member document it can then overwrite a peer's newer value in the same epoch without the
  member choosing to. A manual retry has always been able to do the same; the resend makes it
  happen without a click. The member's working view showed their value throughout.
- **One more "not written" classification.** "Not written" is what permits "Save as a new edit",
  which mints a fresh nonce, so a wrong classification could apply an edit twice. Only native's
  retired-epoch refusal is added, matched exactly, alone or as a batch's first item. Native raises
  it before the intent barrier, and batch items are applied in order. A test pins the text, its
  single producer, the ordering and the batch wrapper to the Rust sources. Anything else, including
  a later batch item or a record whose earlier attempt was uncertain, stays uncertain.
- **Departure retains the Save barrier.** Document switching, leaving the Studio and chat posting
  await their covered definite Saves. Refusal/uncertainty keeps the editor and original requests.
  A defensive external scope change holds restored edits without sending them. Its explicit Save
  uses one owned waiter token and the original source generation/scope and displayed destination;
  replacement, Lock/reset or panel destruction suppress stale UI effects. An admitted native Save
  may still finish. Window close also waits for its receipts. Records remain in the queue/lock
  snapshot until saved or explicitly discarded; no error is treated as rollback.

## Gate 6 enforcement checkpoint (2026-10-14; candidate at that date)

The candidate connects typed Score and complete Flipnote sound state to the existing causal/P1,
vault, native and UI paths. Parsing alone still grants no authority: explicit document-family
binding, current membership/tenure, exact retry, recovery preflight and durable custody remain
separate enforcement steps. [GATE6-ACCEPTANCE](GATE6-ACCEPTANCE.md) records bounded review pins
and passing complete local backend/native/startup verification, with hosted/Linux CI still pending;
old slice-only claims below describe
their original checkpoints, not current feature availability.

Archival playback reuses the existing synth through engine-minted capabilities bound to an owned,
validated schedule. Authored holds may exceed 30 seconds without weakening the live-call watchdog.
Scope/membership/lock/Deafen revoke admission, including a shared take still awaiting download or
approval; a remote heartbeat/unpause cannot recreate local consent. Natural completion is distinct
from failure, cancellation or revocation. Rendering and schedule expansion retain bounded work.
Native publication validates actual PIXA bytes; reference Save verifies exact held content.
Blob custody, provisional reference Save, a receipt, browser download and a saved local GIF are
different outcomes, not interchangeable success claims.

Frontend and backend SoundRecord recovery are separately implemented and bounded-reviewed;
final cumulative code review is clear and composed local suites/startup pass; hosted CI remains pending.
[GATE6-SOUND-RECOVERY](GATE6-SOUND-RECOVERY.md)
records exact historical selection, current link scope, media custody and permanent deletion rules.
An explicit selector may choose a retained historical alternative by operation id, but a whole-
version walk chooses one effective value/removal per slot, not all alternatives. Raw evidence
retention is not branch preservation; only archive preservation supplies that proof. Score
historical OBJECT replay stays manual and header-only Index Copy remains projection-level.
Gate 4's bounded lifecycle P5 promotion remains accepted, while direct Closing Save/unfinished
native repair commands remain absent and Unconfirmed drafts stay local/non-transferable.
Local emoji-sound import is not a verified shared catalog/chat-click feature. Shared-deck PIXA
consensus/global viewing and audible hardware/two-real-client release acceptance remain later work.

## Gate 6 native animation export boundary (2026-10-14)

Actual-byte PIXA publication validates whole framing, strict canonical take grammar, bounded
source labels/lanes/recipes/events, native PIX192x144 and authored SFX duration before the
existing persistent stage/promotion/flush. It creates no metadata authority. Local visual GIF
encodes one raster at a time under a32MiB writer and detached inline lease. Exact session and
server incarnation are rechecked through safe staged fixed-name publication/reveal; the commit
guard orders an admitted commit before a concurrent lock rather than undoing a committed export.
All ignored audio still validates. See `GATE6-NATIVE-EXPORT.md` for limits and honest durability.

## Gate 6 Flipnote sound core boundary (2026-10-14)

Sound Sets require an existing live frame and effective recipe at their sender's complete causal
frontier; receiver-only state cannot authorize them. Every mutation still uses exact signed P1
record/actor/body/key and same-property predecessor validation. A raw recipe Set winner cannot
override any live concurrent removal. Missing/deleted references after a valid concurrent edit
remain retained unready evidence, with cleanup available. Linked score ids and export declarations
grant no cross-object authority or blob-format/availability guarantee. Complete retained export
CIDs stay held even when deleted, expired, losing or overflow; patch hashes are not CIDs.

An optional sound snapshot trailer preserves complete records; empty trailers and source reuse
reject. Compaction omits whole removed slots, only under the existing recovery-before-replacement
barrier. Omitted historical deletions cannot be interpreted as proof of safe automatic replay.
The earlier native sound omission is closed: the shared fallible converter retains all admitted
sound evidence on ordinary, provisional, draft and recovery reads. A local Save refusal alone
would not have closed that ingress path. `GATE6-FRAME-SOUND.md` records the bounded core and DTO
reviews; connected UI composition and SoundRecord backend recovery have their own bounded reviews.
Final combined acceptance remains a separate obligation in the current ledger.

## Admin collision hardening (2026-10-13)

Current moderation-record roles also use the verified full signing-device identity.
Legacy origin labels supply attribution only, without inheriting an origin's admin
or owner authority. Historical-role proof and append-only audit completeness remain open.

The four-byte admin admission bypass in hardening item 7 is repaired on the separate
security branch: authoritative grants bind full current `DeviceId`s, with no companion
inheritance. Fresh Add rechecks permission after queueing. Legacy grants are discarded
without matching fingerprints; v2 rosters and versioned snapshot records use full IDs.
Native role-write failures leave delegated admissions blocked and report unsaved state.
Removal revokes exact grants and owner changes require fresh delegation.

The earlier R3 claim was overbroad on unpatched builds: a full-member collision twin
could invite an independent member. Updated owners reject that twin even if the genuine
admin has departed. An existing member can still disclose plaintext or certify ordinary
companions under the existing policy. Admission gives ordinary new-epoch capabilities,
not every historical MLS secret or other devices' private keys. A fixed-target search
has expected cost around 2^32 candidates under uniform hashing; no wall-clock benchmark
is claimed. Old builds/backups remain vulnerable; stale valid v2 roster replay remains
a badge/relay liveness issue, never an owner-local authority source.


This document tracks **what a modified ("hacked") client can and cannot do**. Mewtual is
peer-to-peer and open-source: anyone can run a build that ignores the UI's rules. The question
this document answers, action by action, is *which rules are enforced by cryptography / the
protocol (a modified client cannot break them) versus enforced only by the honest client (a
modified client can ignore them)*, and what we plan to do about each gap.

It is a **living backlog**. When a residual is closed, move it to the "Protocol-enforced"
table with the commit that closed it.

## Trust assumptions

- **Gate 6 export bytes are content, not authority.** The initial `studio-export.ts` and `pixa.ts`
  helpers validate resolved inputs, recipe hashes and exact framed derivations, then reuse the
  existing jam-take and PIX validators. They make no native calls and start no audio. `.pixa`
  checks the whole bound before copying one input snapshot, then component/count bounds and
  complete framing before raster decoding or individual frame copies. It rejects noncanonical/
  duplicate JSON and invalid UTF-8 and returns owned encoded frames, including for Buffer,
  typed-array subclass or shared-memory callers.
  Authored score holds and SFX durations are bounded and preserved, not derived from animation
  FPS. Overlapping score holds play on separate lanes (since 2026-10-20; see "Score layers" above).
  The connected candidate displays retained
  conflicts/readiness and uses opaque archival capabilities for authored holds beyond 30 seconds;
  raw live-call note admission retains its original watchdog.
  Export inputs are snapshotted before asynchronous hashing. Exporter/group labels do not prove
  membership, authorship of source edits, a receipt, publication or persistence. Current production
  callers separately enforce scope/readiness, actual CID/length binding, native validation and
  durability before publishing a reference. A leaf codec does not replace those checks.

- **Typed score parsing is not persistent score admission.** The Gate 6 `ScoreOp` codec reuses
  strict Studio parsing, recipe hash checks and complete-envelope bounds. It requires a fixed
  16-byte object key, but neither that key nor overlapping Flipnote title/patch body shapes prove
  a root kind, member, group or physical epoch. The separate typed ScoreTarget now enables
  stateful edits through causal/P1 validation, exact recovery/preflight, durable ownership and
  explicit native object-family binding; the codec itself is still not an admission capability.
  Numeric/array take session nonces now refuse in the shared recorder/import validator before
  regex coercion; this closes the external schema finding without changing legal take bytes.

- **Renderer access to retained Studio work is local authority, not protocol authority.** The Gate 4
  completion candidate registers the reviewed overlay lifecycle family and a ticketed Unconfirmed
  Save for awaiting-tenure previews. The session gate, command allow-list and actor/store custody
  still enforce the boundary if the renderer is modified. A ticket binds the local target, basis
  and branch; the request also freezes its nonce and canonical body. Exact retry cannot silently
  become a new edit, and a replacement ticket requires explicit re-authoring. The resulting branch
  is local-only and cannot become an installed source, owner receipt, handoff/signing authority or
  publication claim. Copy preview saves nothing; copy apply rechecks and writes one ordinary
  provisional edit. C4 reports a typed `written:false` stale-preview refusal only before entering
  publication. The honest session may explicitly preview again after that first clean refusal, but
  never uses a later clean refusal to erase an earlier may-have-committed Apply. The same exact
  nonce may cancel a first clean refusal locally, freeing only its bounded frontend slot and making
  no native call because the refusal proves nothing was written; a stale nonce cannot cancel its
  replacement. Save re-authoring likewise changes route/nonce only for a typed known-no-write
  attempt; ambiguous identities remain frozen unless the user explicitly stops tracking one
  through the separately worded two-step UI. That uncertain local-only action is also bound to the
  exact Copy nonce, performs no native mutation and does not claim to undo or disprove a Copy that
  may already have landed. Discard and archive release require exact confirmation literals. Direct
  Closing Save and native repair commands remain absent. A malicious renderer can request the
  exposed local actions and exhaust their documented bounded quotas, but cannot bypass their
  membership, tenure, freshness, storage, reference or destructive-confirmation checks.

- **A repair is bound to the repairing owner's tenure, not just their key.** The v2 repair
  transcript adds issuer tenure separately from the fault tenure. Live application checks the
  independently observed current tenure before exact-retry handling; old v1 remains historical
  only. The bounded book keeps full selected/losing evidence and the latest signed repair,
  revalidates them on restart, and screens its named loser across all three receipt paths.
  Different inherited baselines identify a losing branch; identical baselines do not reveal
  descendant ancestry. Third baselines still fault. New progress survives exact retries, and a
  newer fault cannot be cleared by replaying the old repair. The monotonic repair sequence is
  scoped to that authenticated issuer tenure, so a current owner can exhaust only its own tenure;
  checked allocation refuses at MAX before signing or persistence, while a verified successor
  starts at one. Unfinished source/journal provenance remains a cross-tenure barrier. No wire or
  persistence field changed. Latest-only retention is not an
  audit chain: a no-longer-covered old conflict may require another repair. The app-side candidate
  now consumes the one archived Observed witness only from a still-current durable sync snapshot,
  matches the receipts' full owner/start/tenure tuple, and seals a receiver-local exact-pair
  attestation before storage. Unknown, Imported, wrong and evicted unadmitted history remain
  unavailable by design. Registry head service authenticates and accounts its source before this
  B0 write, propagates every failed or uncertain write before classifying the source, and preserves
  Fault as a hard refusal afterward; prepared service does not cold-reconstruct that source. Studio
  head service keeps B0 ahead of its authoritative source read, so a Faulted or unprepared source
  still refuses service only after an independently authorized report is retained. A report
  naming exactly the pair the owner's source already carries a finished repair for is answered by
  that repair in the same response rather than staged again. This is declined only while no
  decision is held, the source is servable and carries the repair, and the repair verifies under
  the current tenure. Studio reads that repair from its warm, byte-verified source through a
  probe that cannot fail or delay B0. Otherwise the report stages as before, so a pair the owner
  can no longer answer stays decidable. Without this, a faulted peer's
  late reports reopened the decided pair: proof of the selected receipt stayed suppressed, so no
  newcomer could install the repaired document, and the view offered the pair for a second
  decision. Native repair remains unavailable.
  Studio fault repair executes only as Agent 3's detached job (design 10.3). Each actor runs one
  job at a time. A shared preparation-pool slot and a per-target live claim are reserved before
  any body read. The source is rebuilt detached, holding no store, vault key or MLS state. At
  commit the rebuild's context and plaintext digest are rechecked against disk and the unchanged
  authority-checked transaction runs. An offered repair is verified against the live owner and
  this device's authoring tenure before anything is captured, so a newcomer with `Unknown` or
  `Imported` tenure, or a repair signed by anyone but the current owner, costs no capture and
  holds nothing else. While a job owns a target, ordinary installs, page receive, owner rotation,
  preparation and foreground Apply into it defer or refuse. Own-operation replay and gossip
  ingest that needs source preparation wait through the same preparation check. Gossip ingest
  into an already warm source and Flow S, H and R writes (including the handoff's commit, H5, and
  Flow R's commit, R3) are not claim-checked; a change from them makes the rebuild stale, and the
  job writes nothing (an automatic job reruns; an explicit decision is reported abandoned, to be
  made again). S3 commits a rebuild only after installing it, and builds its storage budget only
  then, so a cold source over the receive scan's cold-byte limit is never validated inline.
  Registry bucket repair executes only as the same job, scoped to the bucket. This covers the
  explicit decision, Flow D, the owner's resume and the owed replacement. The bucket is captured
  as bounded authenticated bytes and rebuilt detached. At commit the issue/apply transaction
  receives the rebuild and uses it only if all of the following still match: mount, server,
  group, bucket, actor, designated owner, MLS epoch, plaintext digest and physical size, plus a
  fresh read verified against the live budget. Its writer re-reads the bytes once more before
  writing. The authority checks are the custody path's own: V5, channel, durable snapshot, owner
  refusal for Flow A, and `verify_current_owner`. Offered bucket repairs pass the same owner and
  authoring-tenure pre-check before capture as Studio's. Every failure or held outcome of an
  offered repair, Studio or Registry, at any stage (no local copy, a failed capture or rebuild, a
  rebuild gone stale, a held outcome, a failed commit), holds that repair rather than its target,
  so a replayed older repair cannot keep a target's legitimate replacement from being fetched. An
  offered repair that was applied and now needs the user (a recovery warning, a storage refusal)
  holds the document, since that hold is this device's own state. The same repair offered again
  while its job runs may complete that job's evidence; it is never trusted beyond what S3
  verifies.
  The router still classifies a pending replacement only from the exact-current verified source
  already retained by the bounded preparation boundary; a held owner decision is read from the
  bounded owner record. Missing, cold, stale, retargeted or unreadable preparation is unknown and
  defers the pass; it is never treated as proof that ordinary installation is safe. The owner's
  resume uses the same exact classification, falling back to the record's B3 flag only while the
  provider is unknown, so an install that landed just before a crash (its recycle lost) is
  resumed and recycled rather than waited on forever. Nothing on the repair path reconstructs
  the full Registry graph under custody to decide. Classification preparation is scheduled even
  when the local file is small. A custody-checked absent source is tracked separately and
  rechecked by path, so first installation can proceed without turning cold or stale state into
  a false absence claim. While a job owns a bucket, Registry maintenance, pointer refresh, page
  persistence and installs into it are skipped or deferred. A Studio-side pointer write is not
  claim-checked; like any other change, it makes the rebuild stale and the job writes nothing.
  The owner's automatic repair work is paced per target. A hold, a failure, a started
  repaired-seed fetch or a started resume job defers only that Studio target's or bucket's next
  owner-resume visit: by 60 s, doubling while it repeats, up to 15 min. Every persistent hold
  also backs off that target's automatic jobs. A terminal outcome, a new explicit decision, or the person
  acknowledging the document's recovery warning resets it. One held target therefore never
  delays another's resume, and the owner's resume work for a target whose seed no peer serves,
  or that needs the user, costs less and less. That pacing covers the owner's resume visits
  only. A repaired-seed fetch started any other way (from an answer that carries a repair, from
  the router, or after a job) is paced only by the single checkpoint slot and a hold, so a peer
  owing a seed nobody serves refetches it on every reporting discovery of that target, as it
  always has (an open follow-up). Nor is the pacing a global cap: K newly held targets can still
  start K seed fetches in their first minute, each holding the single checkpoint slot, and the
  deferral state lives in memory, so a restart starts every target afresh. A page fetched before
  an S3 that rewrote its source is dropped, never saved against the repaired source. After a
  crash between an owner's replacement install and its record's recycle, the router resumes the
  decision as soon as it finds the source owing nothing behind it. If no fetch can start (an
  owner alone has no peer at all), the owner resumes at once, and if a fetch comes to nothing,
  its next visit resumes, for a Studio source and a Registry bucket alike (including a bucket
  whose only watched document is stuck Prepared, whose provider is never prepared). So
  recovering an install already on the owner's disk never needs another device. The cost of that: an owner alone whose seed really is still owed, with its
  source evicted between visits, reruns a full detached rebuild once per deferral window (down to
  one per 15 min) although nothing has changed. It is bounded by the deferral and the shared pool.

- **Automatic recovery is conservative and author-local.** Studio replay checks the complete
  own envelope, every retained/staged historical selection and the fresh current projection.
  It never uses op-id sorting as causality or lets one older snapshot override a newer conflict.
  Replay shares bounded worker scheduling and ordinary Save authorization/publication. A cold
  large referenced object is held rather than reconstructed on the actor thread. Unsafe edits
  leave pending only after an actual full-envelope recovery record is re-flushed before the
  accounted ledger replacement; exact post-rename retries still sync. This user-approved manual
  disposition is not settlement and has the same two-snapshot eviction limits as explicit
  recovery. No-evidence intents remain pending. Existing accepted current-log operations cannot
  be manually retired by this path. Settlement events are invalidations, not authority or proof
  of receipt coverage; native session/incarnation guards also fence their delivery.

- **Local recovery is a new edit, not historical authority.** Explicit Studio Restore/Copy
  validates all sealed typed slots and current member/channel/epoch before using ordinary Save
  and its blob, intent, storage and one-shot publication checks. Original attribution remains
  separate from the restoring signer. Restore never overwrites; Copy requires an explicit choice,
  cannot replace immutable Index identity fields and cannot resurrect a retained deleted id.
  The complete current projection fences previews, and new historical tombstones are rechecked
  independently. Only an exact own envelope already in the current Open log bypasses re-preview;
  a pending intent, marker, known op id or matching visible value does not. Native JSON/base64
  conversion stays under final session/incarnation guards. Recovery backup export contains
  private historical content, not only visible pixels. Pointer restoration uses a separate
  explicit Registry write and actual saved source, never a renderer-supplied checkpoint. It can
  override valid historical deletion evidence after rotation, not a current tombstone. Partial
  recovery/pointer failure is reported, not silently promoted to complete or settled recovery.

- **Creative blob size bounds are per operation, not retention or automatic-load authority.**
  `publish_pix` validates the bounded PIX1 format and promotes verified bytes before returning a
  referenceable CID. `request_blob_bounded` bounds local/sealed reads, response body copies and
  storage by the caller's declaration (hard ceiling 9 MiB); the transport has already buffered its
  existing globally capped frame. Network responses retain current-member, request-signature and
  CID checks. Native calls share four inline slots with cancellation/transport keepalives and
  suppress stale results after unlock-generation or server-incarnation changes. Consumers must
  enforce exact record length, format and passive-fetch policy; no Studio auto-fetch is wired.
  These primitives neither pin blobs nor enforce a disk quota. An orphan can remain after a failed
  post-promotion flush; deleting a shared held CID to roll back would be unsafe. File flush plus
  Unix directory flush matches the vault seam, not a universal power-loss guarantee. P1 storage
  accounting and creative reference enumeration are not implied by this independent C0c seam.

- **Cryptographic core holds against modified clients.** End-to-end message confidentiality,
  membership authentication, forward/post-compromise secrecy, the owner anchor, and admin-grant
  authenticity are enforced by MLS + signatures, not by client behavior. A modified client
  cannot read messages it isn't entitled to, forge membership, forge an admin grant, or forge
  the owner identity.
- **A colluding malicious *majority* is out of scope** (as elsewhere in the design). We defend
  against a single modified client / member, not against the committer (owner) itself being
  malicious; the owner is the root of governance authority by construction.
- **Governance/policy actions vary.** Some are protocol-enforced; some are enforced only by the
  honest client today. The tables below are the source of truth.
- **Public reachability infrastructure is low-trust, not invisible.** A relay/rendezvous that
  serves AutoNAT v2 learns the requester's source address, candidate addresses, peer id and probe
  timing, and can withhold service or cause a false negative. It cannot forge a v2 positive merely
  by claiming success: the client accepts success only after the fresh callback returns its nonce.
  Ordinary members do not serve anonymous probes. The relay/rendezvous wrapper tags the upstream
  callback and a first-declared pre-socket guard accepts only one direct public TCP/QUIC literal
  whose IP exactly matches the request connection's source; it charges peer, source-prefix, node
  and concurrency limits before opening a socket. Exact-IP matching still permits bounded probes
  of other ports on the requester's shared NAT/CGNAT address, and the service retains metadata and
  egress cost, so it remains **experimental, disabled by default, and operator opt-in**.
  A successful callback proves only that the configured observer reached that exact candidate at
  that moment. Operator configuration also permits LAN/private infrastructure, so the product does
  not turn that result into the broader claim “reachable from the internet”.
- **Member switchboards are consented, bounded admission paths, not new authorities.** A standing
  host explicitly opts in per server; its complete two-minute self-signed offer is carried under
  the invite's named inviter endorsement, so the inviter cannot substitute routes or lengthen the
  helper's consent. A joiner explicitly consents before any helper address is dialled.
  The helper must be a current member with a live record-bound connection to that exact inviter.
  It forwards only bounded `JOIN`/`WELCOME` frames, applies the resulting Add before serving as the
  joiner's first sync path, and cannot forge the inviter-signed Welcome. It already has normal
  member plaintext access; helping grants no additional content authority. The host learns the
  joiner's IP/timing and spends bandwidth, while invite recipients learn the host's stable device
  and transport identities plus candidate addresses. Opt-out refuses new forwards immediately,
  but cached/already-copied signed offers remain dial-visible until their short expiry. A malicious
  member may sign an arbitrary *public* candidate: canonical terminal-peer binding plus endpoint,
  prefix, server and process caps bound the resulting scan surface, but the signature does not
  prove address ownership or live reachability.
- **Two-way replies authenticate possession of the bearer invite, not a person.** Candidates are
  public direct literals, capped at four and live for at most 60 seconds from receipt. Every callback
  contact proves the invite-derived reply channel before seeing the invite/KeyPackage; replacing a
  different joiner needs confirmation. Anyone who obtained the original invite can still form a
  valid reply or redeem it. Both apps must remain open during an overlapping window, and symmetric
  NAT/CGNAT can still make punching impossible. Each callback socket pass spends the shared
  endpoint budget; proof retries use a connected-only actor command, so a proof queued before the
  first connection completes can still use that live connection but cannot consult the ordinary
  recent-peer cache and silently redial after the scheduler denied a new socket attempt.
- **The local router is trusted only for a mapping candidate.** UPnP/PCP/NAT-PMP and PCPv6 firewall
  pinholes can expose this app's stable TCP and UDP/QUIC listeners and can return a wrong or stale
  public socket. PCPv6 accepts only a request-matched Global Unicast result from the exact scoped
  default router, but the pinhole remains open to arbitrary Internet sources because invite peers
  are not known in advance. Noise and connection limits still protect the listener; AutoNAT is the
  independent test before the UI calls the route verified. A malicious gateway can still cause
  denial of service or dead invites. The client requests five minutes but honors a larger
  router-assigned lifetime up to a 24-hour sanity cap; a crash can therefore leave the pinhole
  until that grant expires. Publishing a global IPv6 privacy address also makes that
  device/address visible to invite recipients, peers and the configured AutoNAT observer.
  Optional WebRTC UDP mappings additionally use native mount/call/grant custody rather than
  port-only release authority. Pending native work survives a lost IPC waiter through cleanup;
  lock, call end, remount and server-incarnation retirement revoke its installation authority.
  IGD cleanup retains the granting gateway, and post-Add validation failures retain custody.
  Uncertain router or legacy PCP/NAT-PMP worker results quarantine both port and capacity for
  the process lifetime (64 total slots); repeated End, lock or account change cannot refund
  them. This can exhaust the optional mapping aid while STUN/TURN continue. Client drop is not a
  joined shutdown or physical closure proof; router leases and pre-crash effects can survive
  process restart. The existing interface check does not prove kernel ownership of a named
  WebRTC socket. [The custody contract](communication-recovery/CALL-MAPPINGS.md) records these limits.
- **Discovery retries are availability aids, not proof of presence.** The current member roster and
  self-signature gate every cached record. Every route accepted from PEX/cache/rendezvous is parsed
  by one canonical grammar, must terminate in the exact signed/discovered transport peer, and is
  revalidated immediately before submission; the network actor refuses a peer-less dial instead
  of falling back to `Swarm::dial(address)`. A signature authenticates who chose a public socket,
  not ownership of that socket, so the local policy charges every address and one desktop-owned
  scheduler caps process, server, canonical Phase-0 peer, attempt, and IPv4 `/24`/IPv6 `/48`
  dial-command submissions.
  The parser embeds the principal into the opaque endpoint, preventing cache, rendezvous, and
  pre-join callers from selecting different byte representations for the same transport. Direct
  attempt/prefix/process keys do not include descriptor sequence or terminal PeerId, preventing
  those rotations from resetting the main scanner bounds. Relay attempts are keyed by relay and
  terminal target so unrelated circuits sharing a relay do not consume one two-attempt bucket; the
  relay host is instead bounded by prefix and process caps. Scheduler state is bounded and transient;
  restart resets it. It accounts submitted dial commands rather than actor-confirmed socket starts,
  and relay outer sockets have no separate exact-socket permit. Discovery endpoint permits are now
  actor-consumed, single-use, deadline-checked, and accounting-generation-bound. Reservation and
  commit share one injected monotonic clock; queued work cannot start after its window merely because
  no later reservation rolled the counters. Cancellation after command enqueue cannot refund queued
  work; actor-owned connected, member-duplicate, and pending-infrastructure checks refund before
  commit; and a late old-window drop cannot decrement current counters. A process-wide
  in-flight/concurrency lease remains future hardening.
  Direct routes carried by companion grants use the same canonical invite policy, must name one
  unambiguous contact, and spend this process budget across every grant in a bundle. Pre-join
  rendezvous uses at most two validated seeds so infrastructure routes cannot consume the entire
  per-server window before the actual inviter route.
  The sync classifier refuses DNS and dangerous local/private/transitional ranges but deliberately
  retains non-routed documentation/benchmark literals for deterministic tests; such a record can
  waste only bounded retry tokens and is not proof of a live public route.
  Failed current epochs retry with monotonic exponential backoff and jitter; a newly signed epoch
  is tried immediately. Each discovery pass also asks the local kernel which IPv4/IPv6 source it
  would route toward documentation-only destinations (UDP `connect` sends no packet), then
  republishes a changed raw route set. A process-wide native route/interface monitor normally
  triggers that operation after a short debounce; the discovery-period poll repairs a missed event
  or unavailable monitor. Exact ownership preserves an identical manual/mapping/relay route.
  The cache intentionally replaces rather than permanently unions withdrawn
  public IPs: an ISP may reassign an old address, and Noise authentication prevents impersonation
  but not the metadata/connection cost of probing its new holder. PEX success proves one live
  member connection at that moment; failure means only “not reachable from this device by this
  path,” never offline, removed, or malicious.
- **Typed member-route health describes a self-asserted claimed peer.** A member's device signature
  authenticates the `PeerDescriptor` fields it chose; it does not prove control of the transport
  key named in `peer_id`. A malicious member can claim an unrelated already-connected peer and
  make its own row inherit that peer's current coarse path evidence. The backend therefore uses
  `ClaimedPeer*` health variants, exports `binding=self_asserted`, attaches observations only to
  the signer/member's own row, clears history when the claimed transport identity is replaced or
  removed, and the UI preserves the caveat. A fresher address epoch for the same stable transport
  keeps that peer-scoped history; it is still labelled historical and carries no address. This is
  diagnostic evidence, never authorization, membership proof, “online,” or
  public reachability. The implemented reciprocal-dial repair is not a device↔transport dual-key
  challenge and does not strengthen it; a future explicit proof is required. Raw active snapshots and retained history are capped, deduplicated, session-only,
  monotonic-aged, and hidden after 24 hours. Transport churn can still backpressure the actor's
  bounded event queue; connection limits and duplicate-close suppression bound amplification but
  do not make it free. Unclaimed transport peers do not invalidate the member-only UI projection.
  A dial-scheduler row proves only that a policy-approved batch was submitted, not that every
  candidate reached the transport or failed, and the UI does not infer outbound IPv6 capability
  from inbound/public candidate observations. Current switchboards forward admission only and are
  not presented as a post-join repair path. Operational availability instead uses request-bound
  signed catch-up proof. That transient cache retains the current roster `DeviceId` that answered
  on each peer connection, so a removal prunes the departed signer without invalidating unaffected
  live member paths; every later request still authenticates independently.
- **Member-assisted repair is bounded signalling, not delegation of authority or traffic.** A
  helper answers SWIM-style probes only from its current session-proven connection table and never
  dials the target for a probe. Forwarding requires a current authenticated requester, exact
  current requester/target descriptor references, live proven paths to both, a short expiry and a
  per-device budget. The helper signs the original frame and queues connected-only delivery so an
  A→C→B cycle cannot nest actor waits. The target rechecks roster, descriptors, helper proof,
  signature, replay and rate limits, then submits at most two direct routes through the ordinary
  discovery and process scheduler. A descriptor replacement/removal cancels pending work; already
  submitted transport dials cannot be recalled. Signed negatives create only time-bounded
  suspicion and never change presence or MLS membership. The control plane reveals attempted peer
  pairs/timing to the selected helper, but no plaintext; ordinary participation does not make that
  helper a public listener or general relay.
  A stable highest-priority offline target must not monopolize probe selection after every
  authenticated negative. After initial priority, target order rotates over the full bounded
  descriptor set, retaining its cursor through refresh and local Busy. Each confirmed admission
  commits that cursor before another helper await can be cancelled. The cursor grants no
  membership/path authority, does not refund ambiguous handoffs and does not increase per-pass
  fan-out or shared helper budgets. Fair selection assumes a stable eligible set and local
  admission opportunities; continuous membership/route churn or capacity denial has no fixed
  recovery-time guarantee.
- **The desktop webview is trusted only while the UI session is unlocked.** An explicit lock keeps
  native actors online for background sync but closes all non-bootstrap Tauri commands. CSP and
  the main-window capability reduce injection reach; the native command gate is the enforcement
  layer, not the fact that Svelte hid or cleared a control.
- **Diagnostics have separate local-capture and public-disclosure boundaries.** Safe capture
  destructively replaces literal addresses, arbitrary runtime prose, runtime field names, and
  non-allowlisted targets before bounded ring storage; Enhanced and Full intentionally retain more
  local detail and still require review before sharing. Webview-origin trace ids are normalized
  under the process-local diagnostic salt; a native trace crossing back through the renderer is
  accepted unchanged only with its session/trace-bound proof, which is never stored or rendered.
  The optional raw debug file is a different sink and does not pass through Safe admission. Any
  native tracing or frontend console/error value that passes its target/level filter can reach disk,
  including names, message fragments, paths, URLs, tokens, serialized objects, and stack traces.
  Its size/rate bounds are availability and retention controls, not a privacy filter; the user must
  inspect the actual file before sharing it.
  After Tauri decodes an invoke body, structured UI commands retain at most 256 events and 32 fields
  per event. This does not impose a byte cap on Tauri's already-materialized JSON request: a compromised unlocked
  webview can still spend native parsing time/memory with an oversized request body, so a transport-
  level command payload cap remains an availability hardening item. An unlocked or compromised webview may ask
  native code to open the fixed public-diagnostics issue, but supplies no report, title, or URL:
  native code renders its closed allowlist, validates it, constructs the bounded tracker URL, and
  launches that exact value. A truncated URL does not claim the later clipboard attempt succeeded;
  the UI reports copy success only when the clipboard promise resolves. Ordinary user-authored
  feedback remains a separate exact-tracker launcher path and is not presented as automatic safe
  diagnostics.
- **Delivery receipts prove receipt by a member device, not attention by a person.** Only a newly
  applied, signature-verified op can queue a receipt, and it is sent as a connected-only
  member-authenticated request. The author records it only when its exact document/change hash is
  already in the bounded recent-target set; arbitrary hashes, duplicates and unauthenticated
  frames cannot allocate confirmation state. A recipient can withhold receipts or a modified
  current member can claim receipt without displaying content, so the UI says delivered/held and
  never read. Receipt traffic adds message-timing metadata to peers already participating in the
  encrypted group; it is not broadcast outside the group.
- **Recovery persistence is scoped and crash-retryable, not settlement authority.** P1 recovery
  records are vault-sealed and bind the local server id plus full group/type/logical-key scope;
  moving valid ciphertext between record paths is rejected. Reads are capped on the opened file,
  and a corrupt/oversized record is never replaced as if missing. Each exclusive store update
  saves the complete slot state before returning; a post-rename directory-sync failure reports
  committed-but-not-durable and exact completed-eviction ids permit a safe retry. Generic debug
  formatting excludes recovery content. The seven-day warning uses persisted receiver wall time,
  so local clock changes can affect its duration. There are three logical slots, not three physical
  copies during replacement: temporary ciphertext and crash-orphan siblings still require shared
  accounting/cleanup before network or settlement integration. Records currently remain after
  server removal, like held blobs; their retention lifecycle is not yet wired. No success from this
  standalone API authorizes pruning an epoch or claims a total Studio storage bound.
- **Storage admission relies on complete local inventory, not peer-supplied sizes.** The P1
  accounting boundary caps permanent and peak old/new/scratch occupancy with both reserves inside
  2 GiB. Staged bytes pin the reserve to their logical document. A reservation marks its budget
  unready before exposing a guard: dropping or forgetting that guard cannot restore unproven free
  space. Failed/uncertain I/O requires reconciliation, including all orphan temporary files.
  Accounted recovery saves compare the authenticated old record's full pool split and owner, not
  just length. The coordinator must own one budget per server and exclude unaccounted writers;
  fabricated/partial inventories or independent duplicate budgets are not an enforcement path.
  Complete managed-type inventory, cleanup and multi-record settlement remain unwired, so this is a tested
  admission primitive/adapter, not a claim that all current vault writes obey the Studio cap.
- **Recovery inventory does not turn leftover files into authority.** An exclusive borrowing scan
  authenticates canonical final records one at a time, bounds all directory traversal and retained
  metadata, and never returns a completed result after an error or caught parser panic. Recovery
  filename aliases are recognized case-insensitively and then rejected; symlinks/reparse points
  and redirected scan parents are refused. Orphan temporaries are never parsed, promoted or
  removed. Only an authenticated destination supplies ownership, and unresolved ownership blocks
  per-server inventory composition rather than inventing attribution. Debug output omits scopes,
  paths and content. The recovery-only API covers that namespace only; the explicit combined API
  also covers owner journals. Each result reports its fixed coverage, and its metadata becomes stale
  if the future coordinator permits writes after the scan. A malicious local process concurrently
  replacing filesystem paths is outside the mounted-store exclusion guarantee.
- **An inventory issued from a scan is checked against the vault as it is now, not only as the
  scan saw it.** Every five-family write rotates `inventory_generation` before its first I/O
  (I-4), and an owned scan cursor rechecks that token when it resumes, installs a detached
  validation and finishes, and the Studio budget mint checks it again. The type-level write guard
  does not cover a raw `std::fs` call, so `scripts/check-store-raw-fs.sh` in CI refuses raw
  filesystem mutation in non-test store code. A cursor held across custody visits also holds its
  directory stream while unrelated files in the same directory change, and some filesystems a
  vault can sit on (certain SMB and FUSE backends) do not keep a stream stable under that churn.
  Every finished inventory, budget or reference, is therefore confirmed against one fresh
  names-only listing and refused on any mismatch: an inventory job restarts, and a synchronous
  scan's caller gets an error, which pauses background receive. On such a filesystem Studio
  storage work can be refused, never budgeted from an undercount.
- **Replay's manual move holds a cursor across visits** (C-3 step 2, the first production path to).
  Its shared, turn-based inventory job keeps an owned cursor and its directory stream between the
  receiver's custody visits.
  - **How long:** until the first visit 30 s or more after its owner last asked for a budget,
    when the idle drop runs. That is about 35 s with the native 5 s idle wake.
  - **What is bounded:** a parked record's authenticated plaintext and its preparation permit are
    released at pause, at the lock reset and on context change. The job takes permits from the
    same four-slot process pool as catch-up preparation.
  - **Under writes:** a write by another actor charges the job's restart budget, and an exhausted
    budget backs off; this actor's own writes refresh it uncharged, within a cap. **Except a
    restart whose attempt warmed a record it found cold** (C-3 runtime 16.3): that is progress,
    since the next attempt finds the record warm, so it is not charged. Each record excuses at most
    one restart in a job's life, and a job has at most 64 restarts excused, so a peer writing
    between every turn still drives the job to back off once it has nothing cold left to warm.
    Each excused restart did at most one visit's bounded validation work, which the memo keeps.
  - **Errors:** a detached validation's error pauses background receive only if it is about bytes
    still current. An error about bytes a later write replaced restarts the job.
  - **Fallback:** a move that the job cannot serve within 60 s falls back to the synchronous scan
    it used before step 2. So the move, and its recovery notice, can be delayed by up to that
    long.
- **The other automatic Studio inventory owners remain synchronous, as measured debt** (C-3
  runtime 16.5). After production writers warm every record family, the sampled warm Registry and
  Studio accounting traversals spent about 0-8 ms in release profiling, and a real foreign writer
  overtaking a cold shared job leaves enough memo progress for the restarted job to mint on its
  next turn. These are host measurements, not an `INVENTORY_SLICE_MS` guarantee. A remount makes
  the memo cold: receive/catch-up retain their 1024-entry, 1024-record, 8 MiB and 256 KiB-cold
  fail-closed rails, while full-profile H1 and repair commits can still hold one custody visit for
  cold validation. Replay is the only production owner that keeps an inventory cursor across
  visits; a future latency gate must give H1/repair embedded ownership-aware jobs rather than
  borrowing a second pool permit.
- **A Studio handoff's final commit (H5) runs in one custody visit, accepted as technical debt**
  (decision 2026-10-09, `GATE4-AGENT-1-C3-RUNTIME.md` 15.14). It grows with the document and the
  local draft, both capped (999 frames, 256 draft operations). At both caps it measured about
  0.15 s, and once 0.25 s on a busy host, against a 0.125 s visit target. While it runs, the
  server's background work and Studio requests wait.
  - **What a member can do:** fill a shared Flipnote to the frame cap. The draft is the
    handing-off device's own, and a device hands off only documents it drafted on, so this buys
    at most one such pause per draft, with no amplification.
- **An interrupted handoff is resolved off custody (Flow R, design 6.4.2).** The source restore
  that used to run under custody, twice when the source was cold, now runs on a worker, and the
  commit performs exactly the synchronous resolver's writes behind a stamp.
  - **What a member can do:** send operations to the document while it is Prepared. That changes
    its source under the stamp, and the commit then falls back to the synchronous resolver in the
    same visit. On the actor that costs at most what resolution cost before Flow R, plus a
    discarded detached stage on a worker, once. The resolution completes there, so it cannot be
    repeated to hold the record Prepared.
  - **While the record is Prepared,** catch-up's rotation, client pass, Registry maintenance and
    replay skip that document rather than pausing receive. Replay also drops a pass it had
    already begun on the document, so the others keep replaying. No path resolves a record stuck
    on Hold, so these rails stay suspended for that document indefinitely; the eligibility view
    reports it as `PreparedStuck`.
  - **The suspension stays with the document.** Its pointer bucket is shared with other
    documents, and maintenance's turn is a held bucket decision's only ordinary resume route. So
    before skipping, Registry maintenance resumes that bucket's held owner decision, unless a
    repair job claims the bucket (Agent 3, PR #37). That resume reads only the bucket and its
    owner record, never the Prepared document's source, and an error there is recorded, never
    returned, so the skip still cannot pause receive. Until PR #37, a stuck document that was the
    only watched one in its bucket stranded the bucket's decision.
- **A budgeted scan holds custody for a bounded validation only, and a memoized validation is
  reused only for identical bytes.** Under a deadline, `validation_fits` admits a fresh validation
  inline only in accounting mode, and only for four families:
  - Recovery, to 64 KiB;
  - Intents, to 384 KiB, where the 25 ms cap binds;
  - OwnerReceipts, to 747 bytes;
  - DraftArchive, whose accounting does no size-dependent work.

  It also requires a measured worst rate, times four, to fit in what remains of the slice and in
  25 ms. Every other fresh validation detaches, including every fresh Registry and Studio
  validation; a memo hit is reused instead. The rates are from one host, in a release build, on
  the shapes measured. A peer able to make a much denser record than those shapes, or a much
  slower machine, lengthens an inline hold in proportion. For Recovery and OwnerReceipts the size
  envelopes keep it small; for Intents, the cap does. The validation memo holds every family's
  accounting record (C-3 runtime 15.2, M1), and for an Intents record its inventory facts too,
  keyed by filename hash, physical size and the blake3 digest of the authenticated plaintext, and
  a hit needs all three to match bytes a scan has just read. Validation is a pure function of
  those bytes for every family (OwnerReceipts verifies signatures over keys its own bytes carry),
  so a hit is what a fresh validation of the same bytes returns. **One deliberate
  relaxation:** a detached result refused because a write overtook it is still memoized, unless
  the memo already holds that record, so the restarted scan need not validate it again. The result
  never reaches an inventory, and validation is a pure function of those bytes, so a memo entry
  for bytes since rewritten is only a miss. A read evicts any entry its bytes contradict.
- **Recovery staging cleanup deletes unpublished attempts, never saved recovery versions.** Only
  strict canonical temporary sibling names under the mounted store's fixed parent are eligible,
  with regular/non-reparse checks and exclusive access for the whole bounded pass. No caller can
  supply an arbitrary target path. A first-write orphan without a destination is also unpublished:
  the writer consumes its staging name by rename before reporting success, and callers must keep
  durable source history/intents until that success. Cleanup does not parse/promote those bytes,
  delete logical staged snapshots, or authorize pruning. Errors and caught panics can leave
  partial removals, but never a completed pass or accounting credit. Retry runs the directory
  flush even when no siblings remain; this retains the existing Unix/Windows directory-durability
  guarantee, not a universal filesystem or hardware guarantee. A new inventory is mandatory after
  traversal because
  deletion can affect directory iteration. Observed deleted lengths are not promised reclaimed
  disk space. This API remains unwired to startup and network input.
- **Owner receipt persistence is a publication prerequisite, not proof of current authority.**
  A bounded vault-sealed journal binds the local server id and full group/type/key, retaining one
  high-water receipt and one pending decision. Preparation checks the canonical receipt, current
  owner signature and externally supplied tenure evidence, then charges peak replacement space
  and saves before returning. Exact publication-completion retries preserve a newer pending choice;
  a strictly later verified tenure may replace an unfinished old-tenure decision, never a conflicting
  choice within the same tenure. Corruption does not reset the journal. Failed/uncertain writes and
  caught writer panics block accounting until full reconciliation. Loading visible bytes alone
  grants no publication authority: re-save and recheck current owner/tenure/session at send. The
  registry rotation adapter now validates closure/seed before signing; the coordinator must discover/clean this separate
  namespace before constructing production budgets. The combined storage inventory/cleanup now
  covers that namespace alongside recovery. A temporary's ownership requires a verified destination
  with both the same namespace and digest, and owner bodies keep their own small pre-read cap.
  Cleanup can remove unpublished attempts only; saved pending/high-water decisions are never targets.
  The explicit registry owner driver and checked head-response preparation invoke it, but no
  automatic actor/startup scheduler owns those paths yet. Durability remains file-sync/atomic
  replacement plus Unix/Windows parent sync, not protection from device failure or restoration of
  an older vault backup.
- **Owner issuance resumes exact heads, not a new decision from changed content.** The explicit
  registry driver requires the current physical mount/server and a durable runtime/MLS/full-owner/
  tenure snapshot permit, not merely an observed tenure number. It validates and flushes the source
  plus owner inventory before deriving a close. All current heads participate (over 64 refuses),
  closure eligibility counts real signed user content, and the canonical typed seed derives from
  those heads before signing. Inheritance comes from the installed opening, not caller/UI fields.
  A bounded v2 extension in the owner vault record atomically binds one close to the selected receipt;
  old no-extension records are unchanged and old readers reject new extensions. The physical record
  cap grows to 8,488 bytes, still charged as protocol/reserve space. Decode proves structure/binding,
  not current authority; resume rechecks signature and exact receipted seed against the retained source.
  A crash after journaling but before sealing may leave later Open edits: the saved close is resumed
  byte-for-byte and excluded edits enter recovery. A legacy pending decision without that close holds,
  never regenerates. Exact installed retries preserve newer content. Installation labels publication
  pending rather than claiming a handoff or delivery. Kind-21 serving now records exact completion
  after the local reply channel accepts a freshly authorized owner proof. The private non-Clone
  token binds receipt, scope, runtime, MLS/full owner/tenure, watch and expiry; the Server consumes
  it synchronously with its original mount/server/store/budget. Dropped receivers and hints do not
  count. Channel acceptance proves neither transport-driver admission nor peer delivery; a later
  completion failure may follow an already visible reply. Uncertain writes block accounting and
  exact republication repairs restart. Gate 4 also completes an exact installed Open head locally,
  but only after current durable-owner authorization, matching journal/seed and actual source and
  journal flushes. This is discoverable local availability, not handoff or delivery; solo servers
  can therefore make the next decision without inventing an acknowledgement. The existing idle
  worker now drives watched Studio owner rotations and Registry maintenance. Universal full-quota
  progress remains unfinished; completion never bypasses recovery-first retirement. Valid Registry
  Fault state is accounted independently of its refusal to serve a head or receive a tail, so one
  faulted bucket cannot masquerade as corrupt inventory and pause unrelated Studio documents.
- **Saved local intents are replay data, not completion or impersonation authority.** The
  prepare-only vault adapter binds the local mount id and full group/type/key, checks the actual
  local device's current roster signing key, and saves before reporting success. It bounds public
  envelope fields before encoding and verifies the embedded ledger scope even when empty.
  Type-specific semantic validation remains the coordinator's job. There is no arbitrary-id
  public retirement API:
  neither a received operation nor its marker can delete a pending intent. New writes charge
  ordinary content and full replacement peak. A separate 64 MiB vault cap counts physical final
  intent bytes and all temporaries, including unknown ownership; a scan covering all three families
  is required. Mount/generation provenance rejects cross-vault, stale and duplicated budget use
  after intent write/sync/cleanup attempts. Both budgets fail closed after uncertain I/O.
  Exact retries sync an authenticated unchanged final and parent without a replacement copy,
  so a committed write at the cap can still pass its durability barrier. Cleanup removes only
  unpublished siblings, not saved intents, and still needs a fresh scan before credit is released.
  Parent sync is implemented on Unix and Windows; hostile local path replacement, device failure
  and backup rollback remain outside these guarantees. Storage admission across other record types,
  live settlement scheduling, replay and network/editor integration are still unwired. The checked
  registry store transaction below now performs receipt-covered retirement before source replacement.
- **Registry restart consistency is not settlement durability.** The `RegistryEpoch` coordinator
  rebuilds only a receipt-bound raw seed plus bounded, individually signed and schema-checked
  changes. It accepts no separately saved Automerge state that could introduce unsigned roots.
  Restored gate metadata must match every log operation's hash, id, full author and encoded size;
  lifecycle phase must agree with retained receipts. Local vault restore preserves historical
  authority after succession, never authorizes a newly received old-owner receipt, and refreshes
  the current quota-exempt owner before admission. Repeated late hashes cannot consume extra
  quarantine slots or make a snapshot undecodable. The restart codec assumes authenticated local
  vault bytes; it is not a wire authorization path. The store now attaches scope-bound encrypted
  registry records: inbound admission and receipt sealing reload/validate, reserve physical
  replacement space and save before returning. Exact retries sync unchanged authenticated bytes;
  failed writes/flushes require reconciliation and grant no acknowledgement. Receipt authority is
  checked before disk access; expected missing history is a fetch prerequisite, not corruption.
  Public ciphertext/receipt fields and physical records are capped before expensive processing.
  Peer-writable registry history charges content, not reserved receipt space; only exact receipt
  growth charges protocol, allowing a seal at the content cap while protocol/reserve space remains.
  Four-family inventory validates historical raw snapshots without granting mutable authority;
  cleanup removes only unpublished attempts, conservatively content-charged. This is not yet a
  production all-family budget coordinator, and Registry tail/pointer publication plus automatic
  owner rotation, succession and recovery control remain Gate 4 work. Per-mutation graph
  reconstruction is bounded, and the transport is now integrated behind the bounded, opt-in
  registry gossip inbox and the authenticated page/head/seed exchanges, which impose the queue,
  rate-row and packet caps (`catcoms-sync::registry_ingress`, `registry_catchup`,
  `checkpoint_exchange`); Studio's kinds 23/24/25 share those same queues, rates and capacity
  rather than adding their own. Enqueue is authentication, not document admission: the app still
  drains one packet at a time through its durable typed store.
  Local registry editing now joins the intent and epoch adapters under the exclusive store borrow:
  typed/current-author validation and full retained-id comparison precede intent persistence;
  ciphertext returns only after both intent and epoch saves/flushes. An interrupted publication
  retry reseals the exact signed change, not a new change against newer heads. Ids omit bodies,
  so equality requires the entire canonical envelope even when no local ledger exists yet.
  Post-restore/pre-mutation comparison ignores only normalization such as the current quota owner;
  a retry at the content cap still flushes the authenticated original file rather than copying it.
  A saved intent survives a later edit/save failure and is never retired by a marker. Closing/Fault
  refuses local publication preparation, and an author removed from the roster cannot retry.
  Returned ciphertext is not a permanent send permit: live transport must still recheck session,
  server incarnation, membership, MLS epoch and Open at send. Automatic replay must use the intent's
  original author. Callers must still persist excluded recovery before source retirement.
  Registry settlement preparation now checks the exact held current-owner receipt and named
  dependency closure, rebuilds its canonical seed and verifies the expected hash. Its immutable
  recovery inputs include excluded accepted operations with their verified authors, not replay
  permission or late quarantined content. A whole-source fingerprint distinguishes peers with
  identical receipts but different excluded work. Planning changes no durable state or quota-owner
  metadata and grants no installation/prune authority: the installation transaction must recheck source
  and authority under the gate and persist bounded typed recovery first. Recovery capacity is
  not implied by a successful plan, and stale-owner receipts fail preparation after succession.
  The typed registry staging adapter now recomputes that plan under exclusive store access,
  verifies the actual source footprint and (before a nonempty save) every existing typed recovery
  slot, and uses accounted
  durable recovery persistence. It never accepts a caller's stale plan or replaces the source.
  Recovery contains full pointer keys/tombstones/overflow and excluded author-attributed operations;
  decoding checks the generic wrapper too, but trusts authenticated local provenance rather than
  re-verifying discarded signatures. Snapshot ids exclude quarantine/owner-normalization metadata,
  so late traffic cannot churn slots or reset warning deadlines. Snapshot Debug is content-redacted.
  A successful stage still grants no installation/prune/replay permission; storage refusal or a
  pending third-slot warning leaves Closing history intact. This does not implement Restore,
  repair/rewind-specific typed recovery, automatic intent replay or settlement-wide reservation.
  The registry installation adapter now flushes the full checked Closing source, validates old
  recovery even for empty plans, saves needed recovery and holds any eviction warning before
  retiring receipt-covered intents and atomically selecting the successor. Retirement compares
  full author/domain envelopes, not just nonce-derived ids. Until replacement the durable source
  is the finality proof; excluded/unaccepted intents stay pending. Exact installed retries flush
  current successor bytes and never rerun old retirement or overwrite newer edits/seals. Local
  edit requests carry the captured concrete id, checked before journaling and before editing,
  preventing old Save retries from becoming new operations after source/marker retirement.
  Delayed same-tenure opening-receipt conflicts fault both Open and Closing successors while
  retaining high-water and accepted work. Restart binds historical fault evidence to the exact
  seed-opening receipt. ReceiptBook's bounded local v2 form preserves a newer high-water above
  that fault pair; old readers explicitly reject it, and ordinary v1 records stay compatible.
  Conservative per-record content reserves and physical intent replacement headroom can still
  refuse at full quota. No live actor/discovery, repair or automatic replay is wired. The existing
  file-sync plus Unix/Windows-parent-sync durability and local-path threat boundary apply.
- **Newcomer adoption preserves the whole source before replacement.** The registry core can seal a
  whole source against a distant or new-tenure checkpoint, retaining every signed operation.
  Ordinary restart remains v1; explicit adoption v2 contains an adoption-only bounded receipt
  book v3. Its decoder is not accepted by the ordinary book entry point. Restart still checks
  the actual original seed, signed log and gate metadata. Historical fault pairs must bind to
  the retained opening or prior target, not unrelated spliced receipts. Both anchors are screened
  before stale filtering; Fault preserves high-water evidence and blocks successor construction.
  Ordinary settlement rejects adoption mode even at an equal epoch. A separately constructed
  successor has one verified seed and carries repair anti-replay bookkeeping.

  Whole-source Rewound recovery includes seed-only pointers and terminal epoch 4096; exact outer
  caps still apply. Its identity excludes the destination receipt and quarantine, so retargets
  cannot reset eviction deadlines. The core alone never persists recovery, retires intents or
  replaces the source. The explicit Server/store installer now saves the source and successful
  typed Fault outcome independently of optional seed/recovery work, then saves typed recovery
  before atomic replacement. The physical mount/server, current full local member, MLS/owner/tenure,
  selection supersession and receiver-clock expiry are rechecked at admission under exclusive
  sync/store borrows; this is not a lease. Invalid/missing indexed records or uncertain I/O fail
  closed, never bypassing accounting even to save Fault. Recovery must be typed and inventoried;
  exact installed retries flush the actual successor without replacing newer edits. No intent is
  retired based on seed values. Old concrete watches and queued pages cannot save into the new
  epoch; the caller explicitly watches it and begins a fresh catch-up pass. A seven-
  day warning can outlive the 60-second fetch pass: resumption needs freshly scoped discovery,
  never a reconstructed permit from the saved receipt. Bounded historical evidence is not a
  complete owner audit chain; fault repair, automatic scheduling and universal full-quota
  settlement progress remain unfinished.
- **Registry replay preserves original authorship and exact retry identity.** The store's single-step
  replay accepts only a saved intent id plus a captured concrete epoch, never a supplied body or
  author. It verifies the actual current member is the saved author, the existing epoch is Open,
  both inventories match (including intent freshness), and every retained/staged recovery slot
  is typed and accounted. New authoring is held on current/recovered tombstones or a higher
  admitted/overflow pointer hint; holds retain the intent and are not delivery/finality acks.
  A full-envelope authenticated CURRENT-log match can reseal unchanged despite newer evidence,
  preserving post-rename Tombstone retries without reapplying effects. Markers and same-id/different
  bodies cannot invoke that exception. Both vault barriers still precede returned ciphertext.
  Stable keys and missing intent-origin epochs make holds deliberately conservative, including
  some legitimate later re-puts. Once two-slot recovery eviction forgets a deletion, its absence
  is not proof the key was never deleted; this protection is explicitly best-effort. The seam
  sends nothing, retires nothing, and does not implement a worker, live actor/transport checks or
  Restore. Its result Debug omits ciphertext/content. Per-call ledger/log/recovery work is bounded
  but repeated use still needs live scheduling/rate limits.
- **Replay traversal is not a delivery or lifecycle permit.** The cooperative registry pass keeps
  only a fixed, original-author id snapshot (at most 10,000 / 320,000 id payload bytes), and each
  actual attempt runs the existing checked store replay. Begin validates the ledger, not that the
  captured epoch is current/Open. A per-pass monotonic 100-ms deadline is charged before work;
  checked overflow refuses, errors/unwinds pause, and neither retries nor wall-clock corrections
  reset pacing. Prepared results wait for an opaque exact-attempt ticket; duplicate, stale or
  cross-pass acknowledgements never skip an id. A missing ticket has no timeout-success path:
  dropping/restarting preserves durable intents and exact-log retries. Traversal/submission never
  retires an intent or proves delivery/finality. Later additions require another pass, and missing
  selected ids pause even when normally retired by a receipt. Holds count as visited only.
  A private stable physical-mount token rejects use after reopen but is NOT a native UI-lock or
  server-incarnation permit (native lock may keep the store mounted). No ciphertext queue is held;
  Debug omits scope, ids and content. This is trusted local orchestration, not a peer-facing API.
  Gate 4's live actor integration adds aggregate pass/work limits, lifecycle cancellation and
  bounded wakeups outside this cursor; the cooperative sender adds the checks below.
- **The cooperative registry sender binds known local state, not remote currency.** Its cursor
  captures the exact sync-instance allocation at begin; a same-device/group restore refuses the
  old cursor. Exclusive sync/store borrows cover checked saved-intent preparation and awaited
  one-shot dispatch. The store verifies Open, full current author and both durability barriers;
  sync independently checks current full local identity, signature, MLS scope, canonical registry
  envelope and current blinded routing. No generic document is opened or retry outbox populated.
  The trusted local context/publication APIs do not independently grant Open or durable authority.
  A private exact-ticket guard advances only on Submitted. Duplicate, errors, cancellation and
  unwind preserve the saved id and charged deadline for fresh resealing; every outcome retains
  the durable intent. Cancellation after driver admission cannot retract gossip/cache effects.
  This cooperative backend call is not by itself live actor orchestration, a native lock lease, a
  bound on aggregate passes, a driver deadline or evidence that a remote receipt has already
  arrived. Gate 4 wires managed catch-up and bounded wakeups through separate actor custody and
  scheduling. Cursor/result Debug redact scope and content; the sync token is process-local and
  never persisted or transmitted.
- **Registry gossip authentication is not saved admission.** Explicit concrete-epoch watches use
  fresh sync/watch generations; their app handles also bind physical mount and captured local
  server/bucket. Rewatch/unwatch discards old queued packets without refunding rate debt. Desired
  watch installation is synchronous, and cancellation during subscription reconciliation retains
  one uncertain topic for cleanup/retry rather than losing ownership. Both subscribe and unsubscribe
  track their uncertain side effects before awaiting; same-topic rewatch cannot assume a cancelled
  unsubscribe left the topic subscribed. Revocation requires only the exact sync/watch generation,
  so a reopened mount cannot strand old watches; receive still requires its exact physical mount.
  Traffic must match a watched blinded topic, current MLS epoch, canonical registry domain/bucket,
  local current membership and a verified full current author. Registry-tagged bytes never fall
  into generic ingest/catch-up.
  Oversized frames reject before decode. A global pre-crypto 50/s, burst-200 rail bounds work across
  identities; per verified author/document is 10/s, burst 50, with 4096 debt rows reclaimed only
  when fully refilled. Monotonic arithmetic grants no wall-clock or watch-replacement credit.
  This shared global rail permits denial of receive capacity by one sender; it is not fairness.
  The queue owns at most 16 compact ciphertext vectors, each at most 256 KiB + 20 bytes, plus fixed
  metadata. It keeps no transport backing allocation or decrypted body. The explicit one-packet
  drain rechecks current watch/mount/instance/membership/MLS, then runs the existing typed gate and
  durable store barrier under exclusive access. Only that result reports Accepted/Duplicate/
  Quarantined/RejectedQuarantineFull; no legacy success statistic, network ack or receiver-authored
  intent is created. Errors or unwind consume volatile input only, not saved history. Drops due to
  quota, stale MLS, storage refusal or unknown watches require author retry or future catch-up.
  Past/future MLS reception and actor/native lifecycle ownership remain unwired. Current-MLS
  paged catch-up and registry discovery now have cooperative adapters, not automatic scheduling.
  Watches and rate debt are process-local, not restart-stable security policy or native lock leases.
- **Current owner identity alone is not current tenure.** Sync now independently tracks the
  owner transition it actually observed, saving it with the exact MLS group in one authenticated
  snapshot. Founding is known zero; old snapshots and Welcome joins remain Unknown, including
  a joiner that becomes owner through a recycled lowest leaf. All actual merge paths observe
  the resulting group before propagating even a post-merge helper error. Failed pre-merge work
  and same-owner commits cannot fabricate a new start. A missed hook or panic leaves a position
  mismatch: the getter reports Unknown and snapshot refuses instead of saving stale authority.
  A strict 57-byte versioned tail rejects wrong owner/epoch, partial fields or extra bytes;
  absence alone is legacy Unknown. Unknown may persist indefinitely and prevents fresh owner
  proof/rotation authority until independent evidence or a witnessed transition exists. It is
  never repaired by trusting the candidate receipt's tenure or substituting the current epoch.
  This is local evidence, not a durability grant. Runtime integration must flush the matching
  MLS snapshot/owner decision and recheck current membership, fault and tenure before signing
  a head proof. The cooperative kind-21 adapter implements this boundary; actor scheduling remains
  unwired. Cooperative registry expected-seed fetching is implemented below; explicit installation
  rechecks its private selection and follows the recovery-first transaction above.
- **Keyed head hints are not checkpoint installation or editing leases.** Kind 21 authenticates
  full current requester/provider identities and binds its logical key and internally minted
  request nonce before any source work. Fresh proof requires the current owner's endpoint and
  any independently known tenure; an old proof wrapped in a new member response cannot upgrade
  a hint. Explicit LOCAL whole-server snapshot preparation creates a lifecycle-bound permit;
  remote requests never trigger unbounded legacy snapshot serialization. Serving checks both
  inventories, rejects saved faults/corruption/lost indexed sources, and requires pending-preferred
  journal/source-head equality before bounded flush/re-save and signing. Missing/stale permits
  or disagreement yield hints only. One-shot proof establishes owner selection, not seed availability
  or validity. Source and intent state are unchanged; checked local reply-channel handoff can
  complete the exact owner publication journal, without proving driver admission or peer delivery.
  Eight fixed-lifetime queued requests,
  full-identity rates, four driver-owned outbound slots and source service rails bound resources;
  rate debt is process-local and Sybils still reach aggregate caps. Authenticated current-tenure
  repair bytes may be carried only after the exact replacement source is synchronized and the
  contextual owner record is re-saved durably. For Studio sources and Registry buckets alike,
  receiving-side repair application, owner continuation and repaired-seed installation run only
  as the detached job described under the Studio fault repair entry above, which holds shared
  preparation admission from capture through commit. Registry seed fetching
  and explicit recovery-first installation are implemented; head hints alone still authorize
  neither replacement nor an editing lease.
- **Registry page cursors are continuation claims, not remote possession or currency proofs.**
  Cooperative page serving binds an ephemeral HMAC-SHA256 key to the exact provider/requester,
  full group/logical/concrete scope, initial heads/seed, fixed accepted-log prefix and monotonic
  ten-minute lifetime. App handles additionally pin physical mount and sync instance; bounded
  request/MAC/current-member checks precede source I/O. Actual concrete-id matching follows the
  checked bucket load. At most 32 operations / 512 KiB of framed ciphertext are emitted per page,
  freshly sealed under current MLS without changing authorship. Already emitted positions and
  initial heads count as claimed held dependencies. Missing removed-author history cannot be
  laundered through a current provider; it reports that historical authorization is required.
  No seed is implicitly installed, source mutated, intent retired or receipt issued. Completion
  covers only the frozen prefix, not newer appends. Debug hides scope/content/cursors; the random
  provider secret is zeroized and never persisted or transmitted.
- **Prepared registry sources are local caches, not authority.** Capture authenticates the full
  bounded non-link vault record; a detached worker runs the same signed history, typed projection,
  gate and receipt-book checks as normal restore, without live authority keys. Installation checks
  preparation generation, current runtime/mount/member and exact saved bytes again. Every page
  rechecks the complete authenticated record (including gate/book), then uses current requester/
  provider/remaining-author membership and fresh MLS sealing. Stale, missing and corrupt sources
  never fall back to cached content. Cold/stale refusal is local, not a wire history claim.
  Four process-wide permits cover capture, queued/running work, detached results and retained
  sources; cancelling a future or remounting cannot refund a still-live body/job. Raw captures
  are zeroized on drop; reconstructed Automerge heap is not claimed to be securely zeroized.
  A cancelled blocking task may finish privately before its result is dropped, but never installs
  itself. Runtime integration must release actor/store locks before awaiting reconstruction,
  reacquire lifecycle custody for installation, and drop providers on lock/replacement. Automatic
  scheduling, fairness and hard wall-time/heap-byte guarantees remain outside this cache primitive.
- **Registry network pages are bounded member claims, not saved state.** Kind 20 binds requests
  to the actual requester transport peer and responses to the actual provider peer, whole query,
  group, requester key, request nonce/timestamp/MLS epoch and answer under a separate domain.
  Both full current member keys and current MLS epoch are checked; queued work rechecks before
  source I/O. Clients disclose registry ids/heads/cursors only to an already transport-bound
  current member endpoint. Eight pending responders, one per full requester across all buckets,
  expire for admission after five monotonic seconds. Independent global preauth (10/sec, burst 20),
  per-device (1/sec, burst 2, at most 4096 debt rows) and source-read (2/sec, burst 4) rails limit
  work. Watch replacement does not reset debt. A compromised member can consume those bounded
  resources or withhold data; fairness/proof of currency is not claimed. Response framing is
  capped at 524484 bytes after transport buffering but before body copies/signature work; decoded
  operations still require durable author/DAG/projection admission. No legacy fallback is allowed.
  The client publishes cancellation on drop/ten-second timeout and keeps at most four transport
  requests charged until the driver terminates them. Requester cancellation may not suppress an
  already queued provider read; responder handoff proves no delivery. No source is mutated or
  intent retired by paging. The receiver adapter below performs durable admission; runtime
  scheduling remains a separate integration requirement.
- **Receiver continuation advances only over saved pages, not provider assertions.** Four
  watch-bound passes per sync instance retain at most one 512-KiB page each, pinned to physical
  mount, requester and proven provider full identities. A detached batch validates every op
  through current author/DAG/projection/gate checks before one accounted atomic write. Invalid
  dependencies or a bad middle op persist no prefix. Duplicate and terminal-empty answers still
  verify inventory/current Open target and sync held bytes. A failed or uncertain save retains
  the page and old cursor, invalidates uncertain accounting and requires explicit retry after
  reconciliation. MLS advancement drops unusable pending ciphertext into a restart hold.
  Network cancellation leaves charged Paused state; one-second request/write pacing, a fixed
  ten-minute receiver-clock lifetime, 20001 request/write attempts and received-page ceiling,
  20000 received operations and 16 MiB total framed input bound repeated/duplicate work per pass.
  One initial empty-head fallback permits honest divergent edits without relaxing seed checks;
  repeated Restart or a restart after accepting a page holds instead of refunding work. Revocation
  stops work but retained handles keep their capacity until Drop. Saved progress survives restart;
  provider cursors are volatile claims, never persisted security state. This is not fair scheduling,
  proof of remote currency, owner finality, native lock enforcement or automatic runtime ownership.
- **One-shot publication limits application retries, not gossip lifetime.** `publish_once` waits
  for the driver's single attempt and bypasses Mewtual's legacy ciphertext retry queue. Production
  owns at most 16 compact 512-KiB payloads with 64-byte topics awaiting/entering this path, with
  non-waiting admission and capacity retained on cancelled queued commands until drained. The
  final closed-receiver check is the admission boundary: cancellation observed before it suppresses
  work; a race after it cannot retract the synchronous attempt. Normal libp2p caches and handler
  queues can retain bytes even after NoPeers/QueuesFull, and a lost acknowledgement is ambiguous.
  Submitted/Duplicate are not delivery or finality. This adds no identity, membership, epoch-gate,
  UI-lock or server-incarnation authority itself; the cooperative Server adapter owns its separate
  known-state checks. Native lifecycle policy and live scheduling remain required. Legacy
  publication behaviour and gossip limits are unchanged; input caps do not
  guarantee gossip accepts that size. This is a local API, not a new peer-controlled message kind.
- **Large checkpoints disclose their encoded size above the padding ceiling.** A P1 seed can be
  2 MiB. Once transported through the existing sealed-frame codec, a seed above 1 MiB receives
  no power-of-two padding bucket; group peers can estimate its size. The cooperative kind-22
  registry transport now uses that codec; it has no unpadded fallback below the ceiling.
  Seed parsing rejects compressed
  changes/document chunks before decode and checks the exact owner-receipted hash before loading
  Automerge. Registry pointer epochs remain hints: a large number authorizes no seed or history.
- **Checkpoint transport does not establish durable replacement authority.** Kind 22 requires
  a proven current full-member provider endpoint before disclosing the query. Its complete query,
  group, current MLS, requester and actual provider transport bind the signed response; the seed
  is separately group-encrypted under its concrete document key. A provider is not necessarily
  the selected owner. The client accepts a retained seed only through a private context minted
  within fresh kind-21 owner-proof verification, not public mutable receipt/proof fields. New
  authenticated owner discovery for that bucket, any MLS advance and runtime replacement revoke
  old contexts. Four retained non-Clone handles stay charged until Drop, even when stale; each
  has one 2-MiB seed, three attempts paced at one second, and a fixed 60-second lifetime beginning
  before discovery. Four separate network permits remain charged until the transport terminates
  after cancellation; each request has a ten-second deadline, checked after decode/validation too.
  These are resource/admission lifetimes, not leases or a promise that the owner cannot rotate.

  A provider retains eight metadata-only requests, one per full identity, for five seconds. Its
  independent global preauth (10/s burst 20), requester (1/s burst 2, 4096 debt rows), and source
  work (1/s burst 2) rails bound repeated reads. The source read verifies the complete registry
  inventory including absence and rejects corrupt/faulted units. Only the installed opening seed
  can be returned; a latest head whose successor is not installed is unavailable. No owner record,
  source, intent or receiver file is mutated. The response cap is 2,097,312 bytes after transport
  buffering but before body copies/decryption; it includes both sealed-blob length fields, nonce,
  tag, padding footer and signed-response framing. Temporary crypto/parser copies and one bounded
  source rebuild are additional to retained seed memory. Provider response handoff is not delivery;
  the four client slots do not account for bytes retained by the provider's transport driver.
  Withholding/flooding still harms bounded
  availability; fair scheduling and maximum-source latency remain acceptance work. A successful
  fetch is not finality, delivery acknowledgement or permission to prune. Explicit installation
  follows the source/recovery/replacement barriers above. Native vault-lock scheduling remains.
- **P1 bounds decoded changes as well as wire bytes.** Its v2 codec rejects compressed deltas
  and scans raw RLE columns without expansion before Automerge parsing. Action, cell, predecessor
  and expanded-string caps prevent small signed packets from declaring unbounded parser work.
  New operations require the inner author's current roster key, so resealing with a member's group
  key cannot mint shares for outsider identities. Registry validation binds predecessor ids to
  their causal root property; an allowed header write cannot hide a seed's protected slot through
  a cross-key predecessor. Typed Studio validators now provide corresponding causal semantic
  checks; generic callbacks are not an authorization policy by themselves.
  Studio body codecs enforce static operation grammar, complete envelope size and
  expected type/key; a `put_object` creator must match the supplied full verified author.
  The codecs alone are not live admission callbacks: no proof of membership, group binding,
  causal delta equivalence, aggregate projection caps, blob availability or persistence follows
  from decoding. Production writes use the separate typed causal/P1/store enforcement paths.
  Shared vectors pin valid Unicode-scalar titles, safe JSON integers, lowercase fixed-size ids,
  FileExpiry's three states and the existing declaration-order jam patch hash. Schema checking
  does not make a declared frame length or an indexed creator claim authenticated by itself.
  The read-only StudioIndex projection additionally checks scope against every live root value,
  recomputes record operation ids, rejects visible nonce/body equivocation, preserves insertion
  conflicts and removal provenance, and counts losing/deleted/over-cap content in its reader
  budget. It bounds already-parsed CRDT work (128,192 primitive ops, 6 MiB of visible keys/values),
  not wire parsing or retained signed history. Its asserted authors are still untrusted until
  a delta validator binds them to signed changes or a receipt-verified checkpoint.
  It cannot prove an immutable record was never causally overwritten, that a rename saw its
  target at the author's frontier, or that a missing tombstone was never deleted. The reader
  alone is neither signed admission nor checkpoint-size/recovery completeness verification.
  The original art-only Flipnote frame reader uses the same unauthenticated-claims boundary, with
  caller-supplied server scope and object/channel/epoch/dimension header checks, 188,192 primitive
  and 6 MiB reader bounds,
  and iterative cycle/missing-origin checks. Insertion op-id origins retain losing/deleted nodes;
  the signed causal validator must independently derive those origins and validate every
  property predecessor. Timestamp metadata is author-asserted, not an independent signed clock;
  it never orders frames or grants freshness. Over-cap/deleted frames retain all live CID evidence.
  The candidate adds complete sound/export records and a separate typed Score projection rather
  than treating their absence as empty art. Unknown unsupported state still refuses. A projection
  reader alone does not implement PIX verification, retention, signed admission or durable recovery.
  A separate `validate_index_change` checks Index deltas against the canonical
  domain operation and the author's complete dependency frontier. It binds record bytes to the
  change actor, requires fresh markers and immutable insertion/deletion/header writes, rejects
  deleted-id reuse and unknown targets, and requires exact same-property predecessor sets for
  mutable registers (including empty/partial/duplicate and cross-key predecessor rejection).
  Overflow objects remain valid targets; receiver-only creations do not. Concurrent deletion
  cannot invalidate a mutation justified by its own causal view. This callback assumes already
  authenticated accepted history; P1 still owns the signed actor/member/server/physical binding.
  It accepts checkpoint epochs only with the typed seed at the sender's dependency frontier;
  seedless epochs and mutation/reuse of immutable baseline provenance are rejected.
  The corresponding art callback `validate_frame_change` binds exact frame record
  bytes to the full change actor/domain envelope and derives insertion origins independently from
  a private historical projection at the complete dependency frontier. It includes hidden/deleted
  insertion nodes when selecting the first direct right child and never borrows a receiver-only
  smaller collision winner, creation, replacement predecessor or newly inserted sibling. Frame
  targets must be known and nondeleted at that frontier; observed-id reuse refuses, concurrent
  deletion remains compatible. Title/fps and pixel registers require exact predecessor sets.
  The existing public reader's erased-history rejection remains unchanged; only the private
  empty-head view can represent the empty past of a nonempty receiver, with unknown heads rejected.
  Historical queries retain the same byte/primitive bounds but repeat Automerge clock work;
  maximum-source latency is unmeasured and remains required before production scheduling. This
  callback alone grants no cap-edit policy or publication authority. Over-cap frames remain
  semantic targets so trimming is possible. `StudioTarget` now combines both validators with
  local cap policy and exact aggregate preflight through existing P1 gated edit/ingest. Concurrent
  ingress can retain a deterministic over-cap suffix; local edits cannot grow beyond its cap.
  Both paths encode the actual prospective 2 MiB Automerge checkpoint and complete 6 MiB recovery
  envelope including current operation bodies; refusal leaves document/log/gate unchanged.
  Borrowed value/count/aggregate checks precede cloning caller-mutable projections for topology
  reconstruction or compaction. The seed omits markers/tombstones/history and bounds conflicts
  to four values per field and 1024 fields without changing selected values. Whole-source recovery
  retains all alternatives/deletion authors/original positions and superseded operation bodies.
  Normalized seed positions are labelled, not misrepresented as original authored placement.
  The owner receipt/hash and canonical typed seed verifier remain independent requirements.
  Typed recovery validates source epoch/base-close consistency and uses source-stable opening
  provenance for Rewound, so retargeting cannot reset recovery ids and warning lifetimes. These
  codecs do not authenticate caller-invented provenance, persist evidence, retire intents or
  authorize pruning. The owned `StudioEpoch` now revalidates raw signed history, typed seed,
  opening/retained receipts and exact gate/log coherence on vault restore. Historical removed
  authors remain readable; every new edit requires current membership. The accounted Studio
  store verifies observed source presence OR absence against inventory before journaling an
  intent, then persists the whole source before returning prepared ciphertext. Receipt authority
  rejects before disk reconstruction; sealing/Fault results cross the same persistence barrier
  and never prune history. Uncertain writes/flushes poison accounting; retries compare complete
  envelopes and sync unchanged files rather than create another operation. Five-family inventory
  authenticates bounded Studio files and charges unpublished copies. Its mount-local generation
  fences stale/duplicate Studio budget handles, not interleaved raw writes by other P1 adapters:
  a sole coordinator remains required. Blobs/legacy snapshots are outside this inventory. No
  network snapshot authority, completed Studio settlement, live publication, retention guarantee
  or actor/native Save/Load follows from these store APIs alone.
  Awaiting-tenure overlay authoring is likewise an internal local-draft capability, not source or
  signing authority. New work requires checked source absence plus a current complete prepared
  preview at both authorization and commit; detached plans bind mount, numeric server, complete
  target, member key, owner, MLS epoch and exact authenticated Intents bytes. A parked request also
  binds target, provenance, basis, branch and a domain-separated digest of the full canonical
  operation, including its body. A mismatched request may finish the plan to release the bounded
  actor slot, but it receives only `Busy` and cannot claim another request's outcome.
  Unconfirmed history is excluded from automatic handoff and is capped at three live branches per
  numeric server, 8 MiB of authenticated physical Intents bytes per vault and 64 accepted
  operations per branch. Exact
  retry is classified before preview expiry, while any new operation after expiry refuses.
  Accounting changes only after a durable replacement and terminal disposal releases the live
  quota; fresh complete inventory reconstructs it. The common `EpochIntentBudget` writer tracks
  ordinary and Flow S replacements alike. The 8 MiB share is an admission limit on Unconfirmed
  growth, not a hard vault invariant: an ordinary edit can take the tally over the share, after
  which new Unconfirmed growth refuses until headroom returns. Gate 4 promotes P5 only for the
  reviewed lifecycle family and ticketed Unconfirmed Save: native commands and the Studio UI expose
  those local-authority operations behind the session gate and command allow-list. Direct Closing
  Save and unfinished repair commands remain unavailable; this exposure grants no source, signing,
  publication or settlement authority.
  The new explicit native Index/art transactions lend the sole mounted store only AFTER the
  actor's Ready rendezvous. Numeric-server persistence, UI commit and exact registry-incarnation
  locks are acquired without awaiting; a busy fence drops Ready and writes nothing. The blocking
  worker retains these guards and the sole live Server across caller/actor cancellation, saving
  the current MLS/device snapshot before Studio intents/source. Results recheck UI generation and
  server incarnation; guards drop before awaited events. A worker panic fails the actor closed.
  Current channel/member and complete-domain checks precede mutation I/O. Create accepts an
  existing object only as an exact retained-operation retry, never as a header-overwrite shortcut.
  Frame edits require exact declared-length, CID-valid, validated 192x144 PIX bytes in the mounted
  namespace and re-promote/flush before their reference. This is local byte existence, not remote
  possession. Create is two-file and can leave an unlisted
  object on index refusal. A cancelled operation already running may finish durably; cancellation
  suppresses stale results, not committed content. Finite scans/restores run off-executor but
  retain lifecycle locks and have no accepted-size latency guarantee. Views say local/provisional.
  Automatic receive, watched-owner settlement and detached repair run through their own actor
  authority/custody gates; the UI wiring exposes only the bounded local
  lifecycle/ticketed-Unconfirmed path above. Expiry remains enforced by store/actor checks rather
  than renderer timing.
  Successful native saves now attempt initial publication of at most two actual store-returned
  packets. Complete Save plus final-view success is required; partial Create exposes no batch.
  The same sole Server/store/native guards remain held from save through one-shot dispatch, so
  gate/membership/snapshot changes cannot interleave. Each packet still passes current full-author,
  MLS and routing checks. A shared two-second injected-clock deadline bounds added network wait,
  not save latency. Native cancellation/keepalive travel with the lease, preserving capacity while
  a cancelled worker finishes privately. Cancellation and reply closure are checked before/during
  sending; already admitted bytes cannot be retracted. After lease cancellation, residual driver
  work remains covered by existing transport publication slots. NoPeers/error/timeout/Duplicate
  do not erase local state or retire intents. Local/provisional views remain truthful because no
  delivery is claimed. Two Create packets do not make remote creation atomic or discover objects;
  unwatched objects still need discovery. Lost edits on watched same-epoch sources now use the
  automatic authenticated page catch-up described below; a page does not prove current finality.
  The new mount-shared persistent blob guard separately protects all retained Studio source and
  verified seed-only CIDs, pending intents and retained/staged typed recovery. A seed's hidden
  replacement value remains required even after a successor overwrites it. Writes union holds
  before I/O; uncertain writes never unpin. Only an explicit, complete, exclusive reference scan
  with the same mount/generation can replace the set. Full-group scope unions numeric aliases.
  Unknown/corrupt/unsupported/partial records and the 65,536-reference rail refuse reclamation,
  never authorize from a truncated list. A bounded absence-only P1 filename scan permits empty
  new mounts; restored mounts may defer GC until an explicit or Studio-triggered scan succeeds.
  The PIX pre-hold precedes exact read/promotion, and subsequent budget scans cannot erase it.
  The guard stays locked through actual synchronous deletion; store drop revokes stale handles.
  This covers existing unlist/upload-cleanup cache deletion, not arbitrary external filesystem
  mutation, storage corruption, a new blob quota or remote possession. Expiry/tombstones alone
  do not override still-retained recovery/history. No new durable format, finality or expiry policy
  is introduced; kept-copy release and non-held staging cleanup keep their separate semantics.
  Studio's owner-close and adjacent settlement preparation now reuse the existing P1 validators
  over its private typed-admitted source. Owner/group/full-key/independently observed tenure
  checks precede signing; an exact resumed decision uses the named dependency closure, never
  later live content. Malformed public Rust close/receipt fields are bounded before encoding.
  A settlement plan requires the exact held current-owner receipt in ordinary Closing, not
  adoption or Fault, and fingerprints the whole restart unit including quarantined input and
  repair state. It retains complete included/excluded author envelopes; nonce-derived ids alone
  are not enough to retire an intent. Recovery includes compaction omissions even when every
  operation was included, including deletions, overflow conflicts and original frame gaps.
  Constructing a separate successor preserves repair anti-replay state but grants no durable
  replacement, pruning, retirement or publication permission. The accounted owner journal,
  recovery-before-replacement barrier and runtime driving are still to be connected for Studio.
  No new wire/vault format, live rotation path or native recovery control is added by this slice.
  The explicit Studio exchange adapter now sends only an exact OWN operation already in the
  saved Open source, through current-member checks, both retry durability barriers, fresh MLS
  sealing and one-shot dispatch. It cannot create an unsaved edit or bypass native PIX ordering.
  Its opt-in inbox intercepts both Studio tags before legacy ingestion. It admits no document
  until the existing typed store validates channel-bound roots/causal changes/caps and persists.
  Current full local/author identity and MLS are checked again after queue delay. Logical watches
  are capped at 16, packets at 16 times (256 KiB + 78 bytes); channel/epoch replacement revokes
  old generations without resetting logical full-author debt. The separate Studio pre-auth bucket
  is 50/s burst 200; author/document buckets are 10/s burst 50 with 4096 rows, reclaiming only
  fully refilled rows. These are fixed extra rails, not cross-inbox fairness. No queued frame is
  an accepted edit, blob-possession assertion or delivery receipt. Cancellation/refusal keep
  durable intents and require explicit retry. Native automatic recent-target receive now uses
  the same lease/sole-Server worker, current snapshot-before-ingest ordering and typed store.
  Only checked local Read/Save descriptors add watches; incoming packets cannot choose a source.
  Same-target access preserves the inbox; 16-target eviction revokes it. One coalesced hint and
  one paced worker per exact native incarnation avoid per-packet tasks or event-consumer cycles.
  Current channel/mount/member/MLS checks precede disk work. A delayed old-actor update cannot be
  emitted under a replacement numeric server id; the UI/incarnation fence lasts through emission.
  Automatic inventory uses LOCAL limits of 1024 visited entries, 1024 records, 8 MiB aggregate
  authenticated reads and 256 KiB aggregate cold validation bytes, including unrelated saved P1
  sources. Its mount-local LRU stores every family's context-free accounting validation
  (C-3 runtime 15.2, M1). Every hit still authenticates the actual file and binds its scope/filename,
  full plaintext-wrapper digest and physical size, including gate/receipts/quarantine/history.
  That metadata LRU stores no key/plaintext/doc, completed inventory, membership decision or budget authority.
  **What it does hold beyond accounting:** for each Intents record, its inventory facts. For an
  Unconfirmed branch these include the preview provider's device id, the observed MLS epoch and
  the observation time. The same facts are in that record on this device's disk, and decrypted
  into memory by every scan of it, but the memo keeps them resident for the mount's life, UI
  lock included. That is a residual, not a new disclosure: nothing leaves the device.
  **Admission depends on history** (15.9, MEDIUM-4): warm bytes do not count against the cold
  rail for any family, so a vault receive refuses cold is admitted once its records are warm. A
  refused scan warms what it validated before reaching the rail, so a later attempt does less
  fresh work, and a remount makes the vault cold again. The rail still bounds each scan's fresh
  validation, which is its purpose. Warm bytes still count against the 8 MiB authenticated-read
  rail, since every hit reads and authenticates its file, so a vault admitted warm authenticates
  up to 8 MiB on each receive turn, where it used to stop at the cold rail.
  **Entries outlive their records until a complete covering scan prunes them**, which includes
  another member's Unconfirmed provider id after leaving a server.
  It holds up to `MAX_ACCOUNTED_RECORDS` (65 536) entries, so a complete scan never thrashes it,
  and every inventory-issuing scan, once complete, prunes the entries of records it did not find,
  within its own coverage (C-3 runtime design 15.3). About 300 bytes an entry (an Intents entry
  about 60 more, for its boxed inventory facts), so about 20 MiB at
  the bound, resident for the mount's life, UI lock included. **The bound is the only
  unconditional limit**, and it holds whatever puts an entry. Pruning keeps it near the vault's
  record count only as often as a covering scan completes, and some do not complete: receive's
  scan refuses any vault over 1024 records. Until one does, entries stay for records deleted since
  the last, including any a peer caused this device to store and then remove.
  New/staged files still count; reference scans cannot skip CID enumeration. Remount clears reuse.
  A large cold record refuses before read; a changed candidate above the cold rail refuses before
  reconstruction. Warm footprint metadata alone does not authorize a mutable target above its
  256 KiB cold source rail. Separately, the sole mounted store may retain one owned verified Studio
  graph/gate after explicit access or a successful receive. It is moved, not cloned, and its
  encoded source must be at most 8 MiB; this is NOT a resident-heap cap. Every take checks current
  actor/group/MLS and authenticates the full actual wrapper with exact scope, mount, size and digest,
  including gate/book/quarantine changes even when heads and file length match. Ingest still uses
  fresh inventory/budget verification and the existing typed gate/durable save. Failed takes drop
  the graph; unchanged flushes preserve its actual physical stamp, not normalized in-memory bytes.
  Explicit reads can rebuild a changed source; background receive cannot make that large cold
  fallback. Index refreshes preserve the opened art slot without retaining a second graph.
  No vault key is added to this retained unit; it contains plaintext document state like an open
  document. Remount drops it, and existing locked/busy/incarnation guards still govern access.
  A partial scan never grants storage admission. Scan/snapshot/ingest failure
  pauses until successful explicit access, emitting a non-settlement pause warning; inbound
  traffic cannot refund that hold. Busy/locked native access retains the bounded inbox; consumed
  bad or dropped packets still need retry/catch-up. The one-second pacing cannot be bypassed by
  pending-state churn. This bounds automatic work, not worst-case latency or full-size service;
  only one prepared active source is reusable and cold dense reconstruction remains expensive.
  Explicit Save warms inventory; Read warms only its actual Studio record and resumes a paused
  watch. The pause event has no user-owned UI listener yet.
  No pixels are fetched, no intent is retired, and no update is emitted for duplicate/quarantined
  input. Catch-up/seed discovery and bounded unopened-key service use this same coordinator;
  Gate 4 subsequently integrated automatic owner rotation and Registry tail/pointer publication.
  The Gate 6 candidate extends these existing paths with typed Score and complete sound/export
  validation; it does not grant authority to an untyped or silently truncated projection.
  Studio's cooperative page adapter now shares the existing prefix/ancestor walk rather than
  copying the registry protocol. A distinct cursor domain binds the actual Studio type/key and
  channel as well as full group/provider/requester/concrete epoch/initial heads/seed. Registry
  MAC bytes are unchanged. Page service checks authority/MAC/expiry before source I/O, then
  authenticates the full prepared wrapper without cold reconstruction. The low-level caller
  still owns requester transport authentication, provider mount/runtime lifetime, aggregate
  rates/instances and native custody: this object is not a new network or unlock capability.
  The same 32-op/512-KiB page limits, fixed expiry, current-member resealing and removed-author/
  checkpoint holds apply. A page never transfers a raw seed or authorizes replacement.
  Page ingest requires the exact Open target and current-MLS envelopes, moves the same checked
  graph, validates all entries and saves once. Bad middle input saves no prefix. Write uncertainty
  may leave old state or the complete new page; errors return no progress and require reconciled
  exact retry. Empty/duplicate pages still check accounting and flush actual held bytes; empty
  absence creates nothing. Saved counts/frontier grant no finality or intent retirement. Original
  request heads/seed must remain fixed for continuation; returned heads are for a later pass.
  Studio now uses additive authenticated page kind 23, a separate response domain and the same
  aggregate queues/rates/outbound/receiver slots as Registry pages. Full endpoint/member identity,
  current group/MLS, exact channel/key/watch and fixed request deadline are checked before serving
  and again at completion. Detached connected-only requests retain lower-driver capacity on
  cancellation; no actor/native lease is held while awaiting them. The existing native receiver
  drives paced same-epoch catch-up on a five-second idle wake as well as work hints, with bounded
  gossip/service/client turns and save-before-cursor progress. This is not proof of currency.
  Cold watched source captures are capped at 8 MiB encoded input and verified outside the actor;
  Registry and Studio share four process preparation permits through actual worker completion.
  Installation rechecks exact authenticated wrapper/mount/actor/owner/MLS; healthy supersession
  retries, corruption remains a sticky storage pause. The single source and bounded inventory
  limits remain. Unopened saved-key service and automatic Index/art discovery now run through
  that same unlocked actor/native receiver. An authenticated request remains in its original
  capped queue while one private exact-request interest prepays source work. Cancellation,
  expiry, enable-generation replacement or same-key request replacement cannot reuse that right;
  shared rate debt survives re-enable. Source work creates no receive watch or new authorization.
  Registry source graphs have a fixed 30-second retention deadline to free shared preparation
  slots on idle servers; running/queued workers and held results keep their permits until actual
  release. Prepared Registry sources and exact Studio-bootstrap installation results enter only
  the existing full-wrapper/digest/physical-size inventory LRU; unrelated Registry writes do not
  gain cache credit. A large local Registry can be prepared for accounting while its
  adoption is deferred; no size-only check credits storage or asserts content validity.
  Local owner snapshot failures retry on 30-second Clock cadence, never per query. Discovery
  prefers the proven connected owner before the four-peer cap, rechecks the original UI watch,
  and drops late work after watch/channel replacement. Fixed-expiry proof is reacquired for a
  saved Closing state, not extended. Recently accessed watches themselves remain volatile.
  Registry bootstrap is checkpoint-only; Registry tail/pointer publication, automatic owner
  rotation, succession and recovery controls remain Gate 4. Kinds 24/25 share Registry's authenticated head/seed engine and all
  its pending/rate/outbound/retained limits. Type, channel, object, full endpoint identities and
  exact request are bound separately from Registry; expected Automerge hash precedes typed
  seed decode. Only a fresh current-owner response mints private selection authority, never a
  public Hint or registry pointer. Completion checks runtime, mount/server, MLS, channel and
  attempt/selection freshness. A cancelled job retains both outbound and seed capacity in the
  driver, not just while its caller exists. Generations for arbitrary object keys are weak and
  reclaimed, with sixteen Studio service registrations per head/seed family. These and the older
  cooperative Registry wrappers now use connected-only requests, not implicit endpoint dialing.
  Studio adoption first saves the full Closing/Fault source, then typed recovery, then its
  separate successor. No intent retires from seed values. A staged third snapshot still holds
  settlement, failed I/O requires accounting reconciliation, and exact installed retry preserves
  newer edits. Normal restart v1 is unchanged; adoption v2 accepts legitimate Studio epochs above
  Registry's separate lineage ceiling. Owner proofs additionally require the prepared local MLS
  snapshot, exact saved source/journal agreement and both durability barriers. Warm-only source
  service cannot turn missing indexed files, corruption or a cold source into a valid empty head.
  Exact retry recognition belongs to the retained signed
  envelope/gate, not timestamps or marker-only success.
  Vault restoration tests dependency and duplicate presence using metadata from Automerge's
  applied graph, not a saved or peer-asserted index; unresolved queued changes do not count.
  It can use indexed current-view reads only when an authenticated change's
  complete dependency list exactly matches the actual current frontier. The restore loop derives
  that fact locally immediately before immutable validation; saved metadata or a peer cannot assert
  it. Only that path skips the semantic validator's already-proven dependency-presence check.
  Older/concurrent/proper-subset views still use historical reads. Property-specific predecessor
  checks and marker-only winner semantics are unchanged, as are live edit/ingest authorization.
- **Epoch-managed document operations above 1 MiB disclose their coarse size.** P1 bounds the
  domain envelope to 64 KiB and a whole signed operation to 256 KiB, so conforming creative and
  registry operations stay inside the existing sealed-op padding ladder. The generic legacy
  replication codec still permits larger Automerge operations: above the one-MiB padding ceiling
  they receive only the authenticated length footer, not another power-of-two bucket. A forwarding
  group member can therefore estimate such a legacy bulk edit's ciphertext size. Content remains
  encrypted, the network frame cap still bounds work, and P1 admission rejects the operation.
- **Adaptive stream resolution reveals only a coarse call preference.** A call participant sends
  one of four height buckets, not its exact window, monitor dimensions, or pixel ratio. The sender
  treats it as an advisory upper bound and independently caps each WebRTC encoding. Screen tracks
  stay parked until resolution, bitrate and frame-rate parameters apply; rejection pauses the edge
  or stops sharing if parking fails. A malicious
  receiver can request 4K but cannot raise the sender above the sender's own capture/bitrate cap.
  H.265 and other efficient codecs remain runtime-negotiated capabilities, not security
  guarantees. WebRTC encryption protects media in transit, while endpoint capture, decoding and
  the who-is-watching/timing/bitrate metadata remain trusted-endpoint and traffic-analysis risks.
  Shared audio is off by default. Surface audio is whatever the platform chooser grants and can
  accidentally include Mewtual's own playback; separate sources require a fresh chooser grant per
  source/session, discard the picked picture, and mix only their audio into one WebRTC track. A
  bounded 0--200% master and bounded per-source gains change that shared track only; overlapping
  boosts can clip and never grant a new capture source. At most eight explicit application-audio
  grants can be live, and the graph/output track is released when the last grant ends. The call microphone is a separate sender. The
  WebView/OS decides whether window/application audio is available, so this is not an OBS-equivalent
  native process-capture guarantee.
- **Jam events are untrusted member input rendered inside a receiver-owned, bounded synthesizer.**
  The jam engine does not authenticate peers itself: the identity used to mint its source-channel
  capability must come from the already authenticated call connection, never a sender-controlled
  frame field. Each callback must present the opaque capability minted for that exact generation;
  reopen/removal invalidates older queued callbacks before they can recreate sender state. Every data-channel
  delivery is size- and rate-charged before parsing; valid patches pass the same strict, unknown-
  field-rejecting validator regardless of whether they came from the wire, local storage, import,
  or take playback. A patch selects values inside one fixed topology and cannot introduce graph
  edges, code, samples, assets, or feedback. Per-peer held limits, a global tail-inclusive voice
  limit, release/hold watchdogs, and receiver-owned gates/limiter bound honest-renderer work and
  output. Take playback also releases unmatched held notes when the event log ends before its
  bounded tail teardown, rather than sustaining them for that whole grace period. A malicious
  member can still make bounded noise and a modified receiver can discard or
  reinterpret events. Remote events are not queued into a suspended audio context. A content hash
  promises the same recipe, not identical platform audio. Exact legacy note frames have a separate
  receive-only compatibility domain; they gain no patch, drum, clock, or recording authority.
  Ordered data-channel delivery is extended across asynchronous digests, and outbound wire,
  renderer and recorder events share one immutable published recipe. Unopened edges retain no
  musical history: open establishes only the current patch, then fresh live events begin. This
  chooses an explicit sequence gap over collapsing paced history into a receiver-budget burst or
  losing a release behind an accepted attack. Reconnects cannot reset the call-epoch peer budget or leave
  an old channel's digest blocking its replacement. A fresh channel gets one exact raw recipe
  reannouncement only when that peer/call budget previously observed the engine hash-verify it;
  this avoids another digest/token while distinct recipes still spend the persistent patch bucket.
  Sender publication pacing matches the receiver
  patch budget, while publication/playback preparation coalesce to one running plus one latest task,
  and take scheduler work and pending drum digests have separate per-pass/per-source/global caps.
  Drum work is channel-generation ordered with bounded backpressure: dense takes await it, local
  echoes share one causal event lane, and stale generation work cannot block its replacement.
  Local causal overflow advances a resettable queue generation, cancels queued/active engine work,
  and releases current local voices before a fresh queue admits more input; retained attacks cannot
  emerge later as a local burst.
  Monotonic room/source admission generations advance on both gate edges, and engine render
  generations advance on revocation, making Deafen and mute sticky for work already queued or
  hashing even if the user reopens audio before that work settles. Local input captures its room
  generation before asynchronous patch publication;
  the audible voice count is not treated as a bound on unresolved crypto work. Auto-muted music retains only a tiny separately rate-limited
  `t:"s"` lane so an instrument flood cannot freeze consent withdrawal or call state.
  Deafen and member removal are security-relevant integration points: shipment requires Deafen to
  destroy the instrument room graph (including buffered wet state) and release all voices including
  local previews. Remote-controlled call cues cannot create/resume suspended audio, have a global
  overlap cap and receiver limiter, and are cancelled at Deafen/leave. Roster revocation must close the removed
  member's call/data-channel connection. Recording consent and performer labels are honest-client
  coordination until the planned group-bound, domain-separated durable per-participant aggregate
  lane commitments exist; another endpoint can always record audio or events without announcing it.
  Within an honest renderer, take reconnect lanes attributed to one participant share allocator,
  choke and digest budgets. That owner is an engine-minted playback domain, not the unsigned stored
  label, so a forged label cannot consume or choke a same-named live member's voices. Local live
  seed material is bound to the authenticated self fingerprint rather than the reserved `me` lane.
  A recorder lease exists only for events received while its consent gate is already recording and
  binds the recorder's monotonic uninterrupted-recording generation before the App causal queue;
  withdrawal/restart invalidates pre-withdrawal work, and events received while paused have no
  lease. Disconnect retracts that edge's consent and reconnect must announce fresh consent.
  Shared-take ingress rejects oversize listings before whole-file download, bounds encoded bytes
  before decode, keeps a bounded per-call LRU, and serializes/coalesces downloads. Each take read
  has a native cancellation signal observed inside the detached chunk fetch; cancellation
  acknowledgement preempts the stale JavaScript slot, while a transport-owned keepalive retains
  its native charge until the exact submitted request responds, fails or times out. A four-request
  process cap and exact UI-generation cleanup therefore bound rapid call churn even against a
  withholding peer. Explicit lock cancels every slot, and unclaimed
  begin-only registrations are replaceable at the cap so reload cannot starve playback. Inline
  reads that omit a caller token receive an unforgeable native token under the same cap and lock
  cancellation, while caller tokens include a per-WebView random nonce so reset counters cannot
  collide with a still-active predecessor. The transport trait has no cancellable-request default:
  every implementation must declare the ownership rule. Both libp2p and in-memory queues retain
  accounting at their underlying owner; wrappers delegate, while test fakes that do not transfer
  it own no detached work. Compatibility or alternate transports therefore cannot silently inherit
  an unbounded path. A completion must
  still match the exact call lease/server/channel/deck and pass the current listing and trust policy;
  a fetch started in an old call cannot populate a later call even when both adopt the same CID.
  Tokenized progress is accepted only for that exact call/server/CID/token, and tokenless progress
  is excluded while a take is on deck, preventing queued old-group provider telemetry from
  repainting the replacement deck.
  The current take `group` value is device-local
  scope metadata, not the stable group binding needed by phase 6.
- **Call identity is the full verified device id (Gate 5, C0d).** The sync layer queues the
  32-byte `DeviceId` it derived from the signature key that authenticated a `KIND_CALL_SIGNAL`
  request; the actor, the bridge and the frontend carry it as 64 lowercase hex (`from`), with the
  8-hex fingerprint (`from_fp`) only as a display label of the same id. Outbound signals are
  addressed by full identity and route only through that exact current member's own signed record
  (`peer_for_device`); a malformed or 8-hex target is refused at the actor boundary. Queue fairness,
  frontend call maps, roster revocation, jam capabilities/budgets/voice ownership and draw claims
  all key on the full identity, so a member who grinds a device key sharing a victim's first four
  bytes (about 2^32 work) can no longer receive the victim's signals, take over its call edge,
  share its fairness bucket, alias its jam lane or claims, or shield a revoked device by sharing
  its fingerprint. The legacy fingerprint resolver (DM invites only) refuses an ambiguous
  fingerprint. **Residuals:** profiles, names and presence remain fingerprint-keyed app-wide, so a
  twin renders under the victim's name (call and Studio labels add a longer id slice and "shares a
  fingerprint" when two roster members collide) and an online twin makes the victim look online
  (addressing widens; routing does not); DM invites are still addressed and deduplicated by
  fingerprint, so a twin can replace a victim's pending friend request; jam drum seeds and
  `jam-take:v1` `parts` deliberately keep the published fingerprint label (reproducibility, not
  authority), and the recorder refuses a take whose participants share a label; the call-signal
  transcript binds neither recipient nor a nonce cache, so a member can re-deliver another member's
  signed signal (SDP, ICE, presence or `bye`) to a third member within the 60 s freshness window,
  which can briefly drop a rejoined peer's call edge and claims (DTLS still binds every media and
  data-channel endpoint); and `peer_for_device` inherits the documented peer-id squatting caveat of
  member records.
- **Flipnote frame claims are advisory coordination on the call `draw` channel (Gate 5).** A claim
  frame's authority is only the opaque per-generation capability minted for the authenticated peer
  identity; no frame field names a sender. Every delivery is charged before parsing against that
  identity's call-epoch gate (the jam `inst` limits: 1024-byte cap, 80/s burst 160, auto-mute after
  10 s exhausted in 60 s, which also retracts the peer's claims) and must fit 200 bytes before
  `JSON.parse`; the exact seven-key schema rejects everything else. Sequence numbers are bound to
  (capability, sender session): duplicates, reorders, retired sessions and a fifth session per
  capability are refused, and every check runs before any state changes. Claims and asks are
  bounded (4 live per sender, 2/s burst 10 per identity per call; releases uncharged) and expire
  90 s after their last receipt on the receiver's own monotonic clock. While a peer's connection
  is not "connected", its entries are hidden. Its deliveries are charged as usual and then held: at
  most 32, malformed ones refused, and all discarded on auto-mute. They are applied only when this
  side sees the link recover, so an unreachable peer cannot assert presence. Its entries are
  dropped when its channel closes or is replaced, when it is removed, or when the call ends. One
  claim session exists per call join. Only an explicit release of a live claim hands a
  frame to a live asker. The Studio asserts claims only while open on the call's own server, so a
  Studio browsed elsewhere cannot leak another server's object/frame ids or edit timing into the
  call (which would link per-server identities). Claims never gate an edit or a save, and no
  Studio edit, save or native path consults them. A modified client can claim every frame, never
  refresh or release, or ignore Pass; the cost to receivers is bounded as above and the honest UI
  shows such frames as claimed or contested, never locked. Older builds have no channel 8 and
  neither send nor see claims.
- **A shared file is authenticated bytes, not trusted content.** Explicit save streams into a
  non-overwriting `.part`, checks the declared size and whole-file content address, sanitizes the
  peer-provided name to one leaf, atomically publishes only after verification, and reveals it in
  the file manager without executing it or invoking a shell. This blocks path/argument injection,
  overwrite races, corrupt-provider substitution and automatic execution; it does **not** make the
  payload benign or protect an external application the user later opens it with from its own
  parser vulnerabilities. Inline image/video/audio loads through a CSP-limited, `nosniff`,
  range-bounded custom scheme but is still parsed by the platform WebView/media stack. The scheme
  emits a body only when a bounded container signature matches the exact allowlisted MIME; SVG,
  mismatch and unknown inputs receive a bodyless denial because an octet-stream body may still be
  media-sniffed. Cached heads/chunks bind to the complete sorted set of at most four compatible
  encrypted manifests rather than only the member-claimed plaintext CID. Alternative encryptions
  must agree on total size, MIME and ordered plaintext chunk CID/size/MIME; each alternative still
  passes its own ciphertext CID, wrapped-key AEAD, plaintext CID and length checks. Any incompatible
  claim or excess variant fails closed, and adding/removing a fallback invalidates the cache identity.
  Whole-file downloads retain their final plaintext hash check. Upload reuse requires complete local
  verification, not index presence. Before any decryption, reuse compares the index plan with the
  actual upload's size and ordered chunk identities, preventing a tiny upload from triggering a
  hostile repeated large-chunk plan. Re-upload publishes fresh ciphertext under fresh addresses;
  replacement is limited to a fully signature-verified local-device row at the same name/path/CID.
  Publication confirms local possession and index posting, never remote replication or retention.
  Cache access and the synchronous URI-responder
  publication are generation-gated, so a disk/network read that finishes after explicit lock
  cannot refill plaintext caches, reveal a stale size, or publish its already-built body. Storage
  inventory separately authenticates every exact encoded chunk reference and joins verdicts to an
  atomic manifest/listing snapshot. More than four distinct exact references for one ciphertext
  CID makes that CID and its dependent manifests unreadable without attempting unbounded repeated
  decryption. Native cache publication is additionally bound to the process-local server
  incarnation, while webview continuations require their exact still-unlocked view. A plaintext
  export's verified no-replace publication and reveal hold the same exact unlock-generation commit guard,
  so an older export cannot become visible after lock or a later unlock. Before a
  server is founded/joined, the user chooses local on-demand, specific-member, or everyone trust;
  the bounded per-server policy is vault-sealed. On-demand is the default. It leaves passive shared
  media, custom emoji, card thumbnails, event images and call-jukebox tracks inert;
  specific-member trust checks the file's authenticated full device identity. The short 32-bit
  fingerprint remains display-only. An explicit Load/Play/Open/Download click overrides the
  passive-fetch policy. Bytes fetched into the blob store occupy one authenticated,
  XChaCha20-Poly1305-sealed vault copy; explicit export creates a separate plaintext Downloads copy.
  This reduces unsolicited decoder exposure but does **not** sandbox a decoder or make a trusted
  member's file benign. Automatic whole-share mirroring remains unimplemented. The sealing disk
  store now has a per-server cache limit (see "Cache housekeeping boundary"), but that bounds the
  cache by dropping old listings, so mirroring everything would still churn the cache and
  amplify traffic; it is not enabled.
  Third-party HTTP(S) images always require a click, even under everyone mode: they have no file
  attestation, disclose the client address, and may target loopback/private-network services.
  **Third-party player frames** (cards in chat for any of the allow-listed embed hosts, and YouTube
  tracks on the jukebox deck) are the same class of exposure and are gated the same way, with one addition. Like
  a remote image they carry no attestation and disclose the client address; a queued video id is a
  claim by whoever queued it, and no device contacts the provider on a peer's behalf to check it.
  Unlike an image they keep running once loaded, so a grant to load cannot be the end of it: a card
  is mounted only while it is on screen in a visible window and reverts to an inert chip otherwise,
  and a deck frame is unmounted when the room leaves the track. Cards are click-only by default. A
  device-wide, vault-sealed **Chat & Media → load these cards without asking** preference (default
  off, and re-read as off whenever the sealed record is unreadable or the app is locked) replaces
  that click, and replaces only that click: it does not relax the on-screen/visible-window
  condition, because that condition is about frames running where nobody is looking rather than
  about permission. The preference is deliberately not per-server and not part of file trust: an
  embed's host set is fixed by the CSP so it cannot be aimed at loopback or a private LAN the way a
  remote image can, and it has no author attestation a per-member policy could act on, so the
  decision is only ever "may this device disclose itself to the allow-listed embed hosts without
  asking". Note the scope honestly: it is **one switch over the whole allow-list**, not a per-host
  or per-service consent, so every host in `frame-src` is covered by it, and adding a host extends
  an answer the member already gave rather than asking again. Deck playback of a linked video stays
  a per-track explicit approval regardless of this preference. `frame-src` admits exactly the
  allow-listed embed hosts in `tauri.conf.json`, **currently seven**: `open.spotify.com`,
  `www.youtube-nocookie.com`, `w.soundcloud.com`, `player.vimeo.com`, `player.mixcloud.com`,
  `embed.music.apple.com`, `embed.bsky.app`;
  no third-party **script** origin is admitted, so every deck frame is driven over postMessage
  rather than by loading a provider's API script into this document. Only three of the seven are
  deck sources at all (`youtube`, `soundcloud`, `vimeo`, enumerated natively as
  `JUKE_LINK_SOURCES`): a queue entry naming any other source is not a playable track and is
  skipped by the document reader, and a call-transport frame naming one is refused at the wire
  edge. A frame is
  sandboxed without `allow-top-navigation`, and replies from it are evidence (position, player
  state) that can move only the local player, never the room's transport. This narrows disclosure
  to a deliberate act per member per entity; it does **not** make the provider's player benign,
  and it does not conceal from the provider that this address watched that video at that time.
- **A sealed local reconnect route is a narrow continuation of a completed direct join, not LAN
  discovery or durable presence.** After direct admission, the joining installation may seal at
  most two literal-IP TCP/QUIC routes to the named inviter that were actually used by an outbound
  Noise-authenticated connection. Inbound ephemeral ports, DNS, relay circuits, untried invite
  candidates, WebSocket wrappers, and admission-only helper/reply/switchboard contacts are not
  retained. Durable `ReconnectPolicy` provenance prevents a new non-direct admission with no route
  from later being mistaken for migration consent. On every later dial the sync layer reparses the
  terminal peer binding, requires exactly one current roster member's signed descriptor to claim
  that transport peer, rejects removed/replaced/ambiguous claims, and charges the shared
  process/server/peer/endpoint/prefix budget. Every completed admission now makes one bounded
  best-effort PEX request over the existing connection, so the first snapshot can retain signed
  member descriptors even after a reply/helper join. This request fails if the connection closes;
  it cannot implicitly redial a temporary contact. Learning records is independent of local route
  authority and does not make the reply/helper path restart-safe by itself.

  The route remains self-asserted at the device-to-transport boundary: Noise proves control of the
  transport key, while the member's signed descriptor is the only link from that key to a device.
  It can be stale or unreachable and does not prove the person is online. The private address is
  vault-sealed, never put into PEX/rendezvous/the UI, and reconnect dial logs expose only address
  family and transport shape. Broader same-LAN discovery remains absent because naive mDNS would
  disclose peer identities and create an unauthenticated address-injection surface. Pre-v3 records
  decode as `LegacyPending` and can learn this hint only after one successful overlap in a group
  with exactly one other member and one unique signed transport claim. That one-time migration
  accepts private or loopback routes only, so public rendezvous and ambiguous/helper-bearing groups
  do not become durable by accident. If both peers are already isolated with no old hint, no local
  state can reconstruct the missing address; one fresh invite, rendezvous/relay path, or future mDNS
  discovery is still needed.

- **An out-of-band member recovery code is narrow dial consent, not new membership or route
  proof.** The code is group-bound, signed by a device that must still be in the current MLS roster,
  expires after ten minutes, and contains at most four terminal-peer-bound literal-IP TCP/QUIC
  routes. DNS, relay, WebSocket, unsafe host classes, foreign peer ids, wrong groups, future,
  expired and self codes fail before dialing; accepted candidates spend the shared endpoint,
  prefix, peer, server and process scheduler. Private/loopback addresses are intentionally allowed
  because the user explicitly transports the code and same-LAN address churn is the recovery case.
  The signer's exact transport peer must also be the unique peer in that device's current signed
  record; re-signing another member's peer is rejected. The signer can still direct bounded attempts
  at sockets it does not own, and the code exposes its candidate addresses to the recipient.
  Applying seals only expiring permission before dialing and preserves the prior proven contact.
  No pasted route becomes durable until outbound Noise authentication proves the peer; bounded
  process-local success evidence survives a short close edge long enough for the vault worker, but
  still requires the pending/authorized peer and a unique current roster claim. Expiry is rechecked
  under the final write lock. A code cannot repair an expired first-contact reply or make two
  NAT-isolated devices reachable without some viable route.

## Protocol- / crypto-enforced (a modified client CANNOT bypass)

| Guarantee | Mechanism | Where |
|---|---|---|
| Message confidentiality / integrity | MLS group encryption; only current members hold the key | `catcoms-mls`, `catcoms-replication` |
| Membership authenticity | MLS commits; joins admitted only via a signed invite + committer | `catcoms-sync::serve_join` |
| **Invite admission** | Two paths, both role-gated. Direct: the admitter must be the **named inviter** *and* an **authorized committer** (leaf rank ≤ `max_committer_rank`; at rank 0 that is exactly the owner). Relayed (Option C): a non-committer admin broadcasts a signed Add-request and the **owner** re-checks, before committing, that the requester **is** the invite's named inviter and that that inviter is owner/admin **right now** per the owner's local authoritative roster. A member who is neither **cannot get anyone admitted**, even with a self-minted invite. | `catcoms-sync::{serve_join_inner, on_add_request, inviter_is_authorized}` |
| Owner identity | Owner = MLS **designated committer** = lowest leaf index; cryptographic, not stored | `catcoms-mls::designated_committer` |
| Admin-set authenticity | Two copies, different jobs. The **authoritative** admin set is the owner's **local** `admin_roster`, which is not in the shared CRDT, so no member can write what the admission gate reads. The CRDT carries one **owner-signed whole-set roster** value (`gen ‖ owner_pk ‖ n ‖ fps ‖ sig`, signed over `ROLE_ROSTER_DOMAIN ‖ len(group_id) ‖ group_id ‖ gen ‖ n ‖ fps`), read fail-closed against the *current* owner's full device id, for **display/propagation and a relaying admin's reject-only pre-flight** - not per-fingerprint grants, and not admission. Scope of the guarantee: a modified client **cannot forge** a roster the reader accepts (that needs the owner's signing key) and cannot alter the set the owner admits from; it **can** delete the published copy or fill it with junk, which is cosmetic (reads fail open), and it **can** stale-replay a validly signed older copy, which is **not** cosmetic: that reads cleanly and denies a newly-promoted admin's relay until the owner republishes. Both are liveness only, because admission never consults this copy. See item 3's residual (no per-reader high-water). | `catcoms-sync::roles::read_published_roster`; `catcoms-sync::inviter_is_authorized` (owner-local `admin_roster`) |
| Member-removal authorization | Removal is **owner-only**: `request_remove` rejects a non-owner, and the committer ignores any inbound remove request whose requester isn't the owner (signature-verified, so a forged owner-claim fails). A modified member cannot get anyone removed. | `catcoms-sync` (on_remove_request gate + `request_remove` Unauthorized) |
| Forward secrecy on removal | A removal is a real MLS Remove commit → epoch advance + routing-secret rotation; the removed member is genuinely cut off | `catcoms-sync` removal path |
| Blob integrity | Content-addressed; served bytes are re-hashed against the requested CID before storing (no cache poisoning) | `catcoms-sync::request_blob` |
| File-at-rest encryption | Per-group file-wrap key; sealed at rest under the vault key | `catcoms-storage` (Phase 9h) |
| UI continuity and backup confidentiality | Drafts/read positions are vault-sealed and bounded; sealed records use destination-specific create-new siblings, file sync, rename and parent-directory sync on Unix and Windows, so concurrent record types cannot alias, pre-planted staging symlinks are rejected, and abrupt termination exposes a complete predecessor or replacement rather than a partial record. A failed post-rename directory flush is disclosed as committed-but-not-durable. Offline backup copies only the already-sealed vault tree without following links. Export creates another offline guessing target and exposes filesystem metadata; it does not weaken record encryption. Catastrophic filesystem/hardware failure and unsupported targets remain outside the directory-durability guarantee. | `catcoms-app::ServerStore`; desktop `create_backup` |
| Vault creation and secret rotation | A non-blocking OS-backed sibling lock serializes first creation and rewrap across processes; contention returns `VaultBusy` for retry instead of hanging behind a suspended process. The current wrapper is authenticated; the same root DEK is published through a unique create-new, file-synced staging sibling with rename and Unix directory sync, so concurrent app instances cannot return mismatched first-run DEKs or both report a conflicting rewrap. New/replacement secrets are capped at 4096 bytes. A v1 wrapper with a legacy 4097..65536-byte secret receives one bounded compatibility open and is atomically migrated to fixed-input v2; larger inputs are rejected. This intentionally loses downgrade compatibility with v1-only builds, not ciphertext confidentiality. Wrapper reads accept exactly 89 bytes and never allocate from a hostile file length. | `catcoms-storage::{open_or_create_vault,change_vault_passphrase}`; desktop `change_vault_secret` |
| Vault single-writer lifetime | `ServerStore::open` acquires a separate non-blocking OS session lock before unsealing. The Store and any concrete running physical-work loans retain the SAME File; only the last guard/loan drop or process exit releases it. A second desktop receives `VaultBusy`. A loan retains no Store/creator authority and must not live in inert debt; actual detached-worker integration is a separate gate. Explicit UI lock keeps the native mount but closes IPC; re-unlock performs verify-only authentication against `vault.bin`, and a wrong secret cannot reopen the session. This is same-host installation exclusion, not distributed consensus or protection from malware with the user's OS authority. | `catcoms-storage::{acquire_vault_session,VaultPhysicalWorkLease,verify_vault_passphrase}`; `catcoms-app::ServerStore`; desktop `unlock` |
| Desktop explicit-lock IPC boundary | Every non-bootstrap Tauri command requires both a mounted vault and an open UI session. Lock atomically saves bounded continuity state then closes the command boundary; actor events are dropped, late frontend/native cache publications are exact-generation gated, and plaintext export publication holds the exact-generation commit guard while actors continue native background network/persistence work. Native window-close attempts serialize, and a duplicate caller cannot overtake an unacknowledged continuity failure to destroy the window. | desktop `require_unlocked_session`; `require_ui_session_generation`; `lock_session`; `close_vault_window`; `forward_events` |
| Moderation-record attribution and field integrity | Each event/vote has a canonical group-bound Ed25519 signature; the reader verifies signer fingerprint and linked-device origin, so records cannot be altered or replayed into another server without detection | `catcoms-app::moderation` |
| Path traversal | Virtual file paths normalized (drops `.`/`..`/empty) so a path can't escape the share | `catcoms-app::normalize_path` |

## Honest-client / product-layer only (a modified client CAN bypass); the residual backlog

| # | Action | Honest-client gate | What a modified member could do | Severity | Status |
|---|---|---|---|---|---|
| ~~R1~~ | **Member-removal requests** |; | ~~The committer honored a removal request from any member without a role check.~~ **CLOSED:** removal is now owner-only at the protocol layer; `request_remove` rejects a non-owner, and the committer ignores any inbound remove request whose requester isn't the owner (verified by signature, so a forged owner-claim fails too). |; | **Closed**; `crates/catcoms-sync` (on_remove_request owner gate + request_remove Unauthorized) |
| R2 | **File deletion** | `Server::delete_file` gates on owner/admin role | A modified member could post a raw `FileIndex` delete op directly, unlisting any file. Low stakes; the content-addressed blob survives on every peer that holds it; nothing is destroyed. | **Low** | **Open**; close with the same committer-side role re-check, or accept (lowest stakes) |
| R3 | **Invite-minting permission** | `require_invite_permission` → `can_invite()` (Owner/Admin) gates `mint_invite` | A modified member can *mint* an invite token, **but it is useless against an updated owner**: admission is both rank-gated and role-gated (see the protocol table), so a non-committer cannot admit the joiner itself, and the owner rejects its relayed Add-request because the named inviter is not on the owner's local roster. | **None today** (single-committer) / **Medium** if multi-committer were enabled, where a second committer reads the shared published roster rather than the owner's local one (see item 3's residual) | **Closed at the protocol layer** for the shipped single-committer config; the committer-side inviter role re-check (`inviter_is_authorized`) is shipped and tested, so minting permission is no longer the load-bearing gate. Do not enable `max_committer_rank ≥ 1` |
| R4 | **Local role display** | `my_role()` drives which controls the UI shows | A modified client can paint itself as "admin/owner" **in its own UI**, but this grants **no real capability**; grants are owner-signed (unforgeable) and admission is rank-gated. Cosmetic only. | **Cosmetic** | Accepted; documented in-app |
| R5 | **Invite rate-limit / server policy** (planned) | An owner-set server-settings doc, respected by honest clients | A modified admin can ignore a mint rate-limit / expiry policy. It is a guardrail against *accidental* over-sharing by honest admins, **not** a control against a malicious admin. | **Soft guardrail** | Document the limitation in the UI when shipped |
| R6 | **Message edit / delete / react / pin** | `edit_message`/`delete_message` gate on `author == self` (own messages; delete also allows owner/admin moderation); `set_pin` gates on the owner/admin role; `toggle_reaction` keys the reaction by the caller's own fingerprint | A modified member could post a raw channel op editing/deleting/pinning **any** member's message, or forging a reaction under another member's fingerprint; the per-op inner signature signs the *delta*, not the semantic `author`/reactor/role (the same property that already lets a member forge a message's author on send). Low stakes; message content is not authenticated, by design. | **Low** | **Open**; accept (same posture as R2), or a later per-message author-binding hardening |
| R7 | **Moderation-log semantic authorization and completeness** | Product APIs gate warning/case creation to current owner/admin, resolution to owner, bind evidence to a currently visible message and same-target warning, and readers ignore invalid/unattributed/currently unauthorized records | A modified member can still submit raw Automerge changes that delete/overwrite moderation keys. A modified current admin can sign an invented evidence snapshot because the original message is not author-signed. Signatures make alteration and attribution failures detectable, but do **not** make the CRDT an append-only audit log or prove the signer's role at the historical instant. Votes never authorize removal; owner-only MLS removal remains enforced. | **Medium** (accountability), **None** for removal authority | **Open and disclosed**; historical role certificates plus a countersigned/hash-chained append-only log are the hardening path |
| R8 | **Flipnote frame claims, Ask and Pass** (Gate 5) | The honest Studio claims on paint, releases on navigation, re-checks the call-server scope and completes a Pass only after an explicit release | A modified call member can claim any frame, never refresh or release a claim, spam Asks, or ignore Pass. Claims are advisory by design: they never lock a frame or gate a save, expire 90 s after their last receipt on the receiver's clock, and are bounded per sender (4 live, 2/s) and per identity per call. | **Low** (coordination only) | **Accepted by design**; the UI says claims never lock a frame |

### Notes on the roles/committer entanglement and how "admin invites" were resolved

Reading the admission code surfaced a structural fact worth recording, because it shaped the
design that shipped:

- **Only the owner ever runs the MLS Add**, and that is deliberate: a second committer is a
  fork. So making admin invites work could not mean promoting admins to committers; it meant
  **connecting the roles model (Owner/Admin) to the admission model** without adding committers.
- That connection is the **committer-side inviter role re-check ("option b")**, and it is now
  **shipped**. An admin who mints an invite no longer strands the joiner: when the joiner
  connects to that admin, `serve_join_inner` sees the admin is above `max_committer_rank`,
  so instead of admitting it broadcasts a **signed Add-request** on the control topic and tells
  the joiner to wait for the pushed Welcome. The owner's `on_add_request` verifies the request
  signature, then re-checks that the requester **is** the invite's named inviter and that that
  inviter is owner/admin **right now** (`inviter_is_authorized`, read from the owner's local
  authoritative roster), and only then commits the Add. "Admins can invite" is therefore a
  working end-to-end path, not a UI affordance: `canInvite` in `App.svelte` is not gated off.
- The admin's own pre-flight check on that path is a **liveness courtesy, not a security gate**:
  it is reject-only against a *positively read* published roster, so a member who overwrites the
  published-roster scalar with junk cannot disable other admins' relays (`read_published_roster`
  returns `None` on anything it cannot verify, and `None` means relay anyway), and it can never
  admit anyone. The owner's local-roster check is the authoritative one. The case that does bite
  is a **stale but validly owner-signed** roster replayed into the CRDT: it verifies cleanly, is
  read as a positive omission, and suppresses a newly-promoted admin's relay until the owner
  republishes. That is liveness only, for the same reason: admission reads the owner's local
  `admin_roster`. It is the missing per-reader high-water named in item 3's residual below.

## Hardening backlog (the fixes)

1. **Committer-side requester/inviter role re-check (option "b")**; ✅ **DONE** for both removal
   (owner-only, see R1) and invite admission (R3). Before the owner commits an Add on behalf of
   an invite, `on_add_request` verifies the request signature, that the requester **is** the
   invite's named `inviter_device_id`, that the invite self-authenticates and targets this group,
   and that the inviter is authorized **right now** via `inviter_is_authorized`. It needed no
   invite-format change: the inviter's identity was already recoverable from the invite. Tested by
   `the_owner_admits_a_valid_admin_add_request`, `a_non_admin_add_request_is_rejected_by_the_owner`
   and `an_admin_relays_the_owner_admit_result_so_the_joiner_accepts`. Under `max_committer_rank ≥ 1`
   a second committer would have to re-check against the *published* roster instead of the owner's
   local one, which reopens the replay surface in item 3's residual; do not enable it.
2. **File-delete protocol gate (R2)**; optional; same re-check applied to `FileIndex` deletes,
   or accept the residual (lowest stakes).
3. **Replay-proof grant revocation**; ✅ **DONE + REVIEWED** (`design-grant-revocation.md`).
   Rather than a CRDT epoch/nonce, the authoritative admin set is kept **owner-local** (a
   persisted `admin_roster`); since only the owner admits (Option C), the admission gate
   (`inviter_is_authorized`) reads that local set, which a malicious member cannot write; so a
   demoted admin replaying or deleting its grant in the shared CRDT can no longer re-authorize
   itself. The CRDT now carries a single **owner-signed** `roster` value, which readers verify
   against the owner's key. It is **not** display-only: it is a reject-only liveness hint, read by
   a relaying admin's pre-flight (`published_roster_omits`) as well as by role display. A tampered
   or deleted copy is cosmetic, because verification is fail-open (`None` → relay anyway). A
   *stale-but-validly-signed* copy is not: it reads cleanly and denies a newly-promoted admin's
   relay until the owner republishes. Adversarial review: no blocking/should-fix findings.
   **Residual (one missing high-water, two consequences):** there is no per-reader high-water on
   the signed published roster. Today that costs **liveness only** (the stale-replay relay denial
   above), because admission reads the owner's local set. Under `max_committer_rank ≥ 1` a second
   committer would re-check against this published copy instead, and the same replay becomes an
   **admission** bypass. Do not enable concurrent committers. This **closes the GA gate** for admin invites (item 4).
4. **Make admin invites functional (R3)**; ✅ **DONE + REVIEWED; live end to end.** Design:
   Option C, "owner-serialized admin invites." An admin who wants to invite
   broadcasts a *signed Add-request* on the control topic (mirroring the R1 remove-request
   pattern); the **owner alone** runs the MLS Add after re-checking the inviter is Owner/Admin per
   the **owner's own local `admin_roster`**. This keeps `max_committer_rank = 0` (single committer
   → **no fork**), reuses the most-tested membership code + the existing two-phase Welcome-push.
   Shipped slices:
   (0) roster/grant logic moved into `catcoms-sync` (`roles::read_published_roster` for the
   display copy; the gate itself reads the owner's local roster, so a member cannot write what
   the gate consults - a local roster is not a zero-staleness read of the shared doc, it is a set
   only the owner edits) ✓;
   (1) the inviter-role re-check at admission ✓; (2) the `CTRL_ADD_REQUEST` op + `on_add_request`
   + the **Welcome-authentication chain** ✓; the load-bearing new crypto passed a focused
   adversarial review with **no blocking findings** (verified: no non-owner commit path; the
   no-substitution property holds; the admin re-signs the *identical* transcript only after
   verifying the owner's signature over it, and the joiner's `group_id` pin + MLS KeyPackage bind
   reject any substituted group; exactly-once admission across the hop). (3) actor/desktop wiring
   ✓: the Add-request queue (`add_request_queue`), the retransmit/expiry driver
   (`drive_outgoing_add_requests` over `outgoing_add_requests`) and the owner-side drain
   (`drain_add_request_queue`) all run on the normal tick, and the UI is **not** gated:
   `canInvite = myRole === "owner" || myRole === "admin"` in `App.svelte` shows the invite
   controls to admins.
   - *Rejected:* **Option A** (admins are committers / `max_committer_rank ≥ 1`); forces
     concurrent committers and the staged fork-resolution path's **I1 is still open**, so two
     admins admitting at once can permanently split the group. **Option B** (owner-admits-on-
     behalf via point-to-point forward); routing is a blocker without a new forward protocol +
     a rewritten Welcome trust anchor.
   - *Chosen variant: Option C + **offline Add-request queuing**.* The admin's signed
     Add-request sits on the control topic until the owner is next online; the joiner waits and
     is admitted when the owner finalizes. So an admin can create + hand out invites **with the
     owner offline** (admin-independent), and admission completes whenever the owner next syncs.
   - *Product implication:* admission finalizes **when the owner is next online**; admins are
     independent for minting/handing out invites, but the final MLS Add is owner-serialized so
     the group can't fork. Not a regression (today only the owner can admit at all). Owner-
     **never**-online concurrent admission is explicitly **out of scope**: it needs safe
     concurrent committers, i.e. closing **I1**, which is fundamental consensus (FLP/CAP); a
     multi-week-to-month redesign whose failure mode is a *permanent group split* (forward-
     secrecy/PCS defeated on the losing branch). Recommended against; do **not** enable
     `max_committer_rank ≥ 1`.
   - *Residual:* demotion **is** replay-proof in the shipped single-committer config: the owner's
     admission check reads its **local** `admin_roster` (item 3), which no member can write, so a
     demoted admin replaying or deleting its grant op in the shared CRDT cannot re-authorize
     itself. What remains is item 3's own residual, not a weaker demotion story: under
     `max_committer_rank ≥ 1` a second committer would have to fall back to the published roster
     and would need a per-reader high-water mark to stay replay-proof. Do not enable concurrent
     committers. Separately, admission still finalizes only when the owner is next online.
5. **Invite rate-limit as server policy (R5)**; owner-set, honest-client-enforced; ship with
   the limitation stated in the UI.
6. **Moderation-log completeness (R7)**; design a monotonic, hash-linked event log with historical
   owner-signed role evidence and a protocol-side append/delete policy before calling the timeline
   a tamper-proof audit trail. Preserve the existing invariant that a tally is never executable
   authority and only the owner removal path can mutate MLS membership.
7. **Fingerprint-keyed inviter authorization (FIXED on the separate security branch).**
   Unpatched Gate 5 owners authorize four-byte collision twins that are actual members.
   Updated owners use full per-device grants and final fresh-Add checks, with v2 signed
   rosters and explicit versioned authority persistence. Legacy grants are discarded,
   never matched to current members. Owner re-approval is required. See the security
   amendment above for impact, compatibility and the remaining relay liveness limitation.

## How to use this document

- When you add a governance/policy action, add a row to the right table and state its
  enforcement layer honestly.
- When the UI implies a rule is enforced, make sure the rule is either in the protocol table or
  carries an in-app note that it is advisory (as the roles panel already does).
- When a residual is closed, move it up with the commit hash.
- When a Tauri command is added or removed, update `apps/desktop/src/tauri-command-security.ts`;
  the frontend suite checks the ledger against the native handler and every literal invocation.

### Detached file reads and explicit kept copies

Gate 6's core score reader checks byte/primitive rails before materializing conflicts and uses
one complete causal frontier for headers, recipes, keys, alternatives and winners. Mutable
coordinates/hashes are not permanent frame tombstones: live removals dominate raw Set winners,
while later exact same-property edits can reuse observed cleared slots. Omitted removals and
conflicts require recovery-before-replacement. Explicit family tags prevent pristine score
restart data from becoming art; shared title/recipe body shapes never identify authority.
Typed reference inspection validates complete score envelopes before returning no CIDs. The
legacy operation inspector selects a static grammar union and fully validates Score-specific
cells/clears/musical headers before returning no CIDs; it grants no authority. Typed art inspection
still rejects Score bodies rather than inferring a document family from common body shapes.
The core codec itself grants no native/wire capability. The candidate connects its separate
typed target to existing native/wire custody; historical Score replay stays manual because
final absence cannot prove no intervening reusable-slot clear.

Network workers own only an opaque signed blob request. Completion rechecks the exact sync owner,
current group/epoch/local membership, expected provider, request nonce and response signature/CID;
the application rechecks its current manifest-set identity and cancellation before storage. Each
attempt owns independent server/process permits until actual transport retirement, even after an
application timeout. Connected-only admission cannot redial from cached routes. Responses and ranges
are bounded, and an abandoned worker explicitly signals cancellation before queued driver admission.

Explicit kept copies additionally reserve an exact full manifest before fetching, authenticate/open
bytes before writing directly into a separate sealed quota domain, and verify the ordered whole-file
CID before durable commit. Partial records remain charged until bounded cleanup succeeds. Exclusive
OS leases prevent two mounts from sweeping active work or forking quota accounting. Ordinary cache
GC and unsigned shared expiry cannot destroy local kept ownership. Startup resets verified evidence;
explicit Check and repair remains separate from media authorization and may use its saved exact
manifest after unlisting. UI lock cancels native leases and prevents stale inventory/results from
crossing the original session/actor-instance boundary. Remote copies remain unconfirmed.

New V2 retained journals have a distinct HKDF metadata key, separate from ordinary blob/chunk
sealing. The blob API accepts chosen plaintext; using its key for native intent would let an offline
attacker copy a legitimately sealed chosen record into the transfer namespace. The dedicated key,
full-group/DeviceId binding and canonical namespace prevent that substitution and quota aliases.
An exact successor journal, conservative two-slot reservation and absorbing Deleting state prevent
crash reconciliation from restoring an older grant or released copy. Legacy pending remains
cleanup-only. Whole-vault rollback by an attacker controlling all persisted state is not prevented.

Persistent Keep allowance is spent before dispatch; unused prepaid batches/slices are lost across
restart. Exhaustion requires an explicit idempotent native Retry CAS. Immutable runtime deadlines
and run revocation reach the transport admission seam, so delayed polling or same-CID replacement
cannot renew queued work. Replies still require the original current actor, manifest and membership
checks before storage. Directory barriers are exercised on this Windows desktop; injected failures
and process reopen do not establish physical power-loss durability. Automatic partial Keep resume
is scoped to a saved explicit intent and the exact unlocked native generation; lock retires old
lower admission even before asynchronous cleanup. One absolute 30-second wake rotates candidates;
providerless partial work does not spend slices or repeatedly hash a prefix. Persistent Pause and
integrity stops require explicit Resume, and exhaustion requires its separate Retry grant. V2
manual-only records remain effectively paused until explicit V3 migration; canonical old bytes
and valid old pending successors are preserved. Separate intent CAS fences stale Pause/Resume
without treating progress or budget grants as user order. Completed checks keep runtime stop
controls. V4 whole-variant fallback owns its immutable original compatible set, private progress
and separate committed winner. App admission/resume validates every saved plan, equivalence and
set digest before work. Selection retires the old run before journal publication, restarts the
whole plaintext hash and preserves all global budgets/intent. Actual lower permits retain their
owners independently. Bad verdicts require failure to open exact authenticated ciphertext; missing
keys refuse before admission and provider absence never excludes a candidate. Winner-only public
service prevents partial alternative leakage. V4's own 400 KiB slots and 512-leaf rail do not
reinterpret V2/V3 charges or enrich old saved plans. Indirect blob service remains unimplemented;
focused V4 integration verification and review are in progress.

These controls do not solve arbitrary inherited Automerge history allocation, Byzantine conflicting
index claims, permanent remote availability, continuous local disk health, or all legacy actor waits.
See [the detailed limits and follow-ups](design-file-reliability.md).


### Owned file-source read and deferred reply boundaries (19 October)

Bounded native read preparation captures only exact public storage sources and weak lifetime/
committed-winner fences. It opens no disk file on the sole sync actor. Explicit limits cover path
capacity, closed error metadata, snapshot capacity, source/parent counts and at-rest input/output;
ordinary allocation/OS overhead is not a process-wide cap. Future service must prepay scratch before
preparation, move that exact owner into actual blocking work and retain it with the result through
actor revalidation/page construction. A timeout cannot cancel disk I/O or refund a still-live owner.
A sealed worker retains a zeroizing native at-rest key; no MLS/device/file-wrap key or store borrow
is needed. Staging/private candidates cannot be served. Store/winner/scope retirement suppresses
stale results, but only a caller's fresh group/request checks can authorize a network signature.
No bridge activation or aggregate worker bound follows from this primitive alone.

Deferred reply authority now revokes synchronously on receiver Drop and follows original ingress.
Actual lower-driver admission can check that same owner, avoiding an asynchronous cancellation
propagation gap. This lifetime ends on response receive/transfer, not actual ResponseSent. Driver
send authority and queued/lower/response accounting remain independent; cancellation grants no
refund and exported lifetime grants no membership. Existing notification handling is unchanged.


The native source executor now enforces actual task/result custody with 40 MiB explicit charges,
one per full bounded group and two process-wide. Its pool survives runtime/executor replacement.
The blocking closure retains the whole affine task across observer cancellation; result, error,
absence and panic unwind release only actual ownership. Results cannot be extracted without their
credit. This closes the worker-custody prerequisite, not service authorization. Root/request/
native-session revalidation, bounded source/helper admission and outgoing page response custody
remain required before activation. An independent transport frame limit is also necessary:
application validation after a legacy-sized response allocation cannot justify a small page charge.


Reserved file-service kinds 29/30 now have transport-enforced 2 KiB request and 72 KiB complete
response frames. The codec inspects length and kind before new-request body allocation, and
remembers the class on the actual request/response substream so even a malicious responder cannot
force a legacy 16 MiB allocation. Limits are value-only per clone and reset for legacy/empty
requests. The pinned libp2p handler must continue pairing write-request/read-response or
read-request/write-response on that same clone. A real TCP hostile writer and concurrent legacy
requests pin this dependency. This enables no helper/source handler or new membership authority.


### Inert connected file-service admission (19 October)

The process-stable policy accepts native scope observations only after the caller authenticates
the actual immediate Noise sender. Precrypto limits charge that sender; a claimed original C
cannot spend C's work budget without a valid original signature. A source separately verifies
helper B and C and must still match both to current native membership. Immutable exact-frame
tickets do not supply current standing or a connection for forwarded C. Work admission debits
C, B and aggregate windows atomically; protective rows refuse capacity instead of evicting live
identities. Root replacement, epoch changes and reconnect cannot reset process rows.

Freshness is strictly below 20 seconds in either direction; replay rows last 40 monotonic seconds.
Serialized clock sampling advances the wall high-water mark with monotonic time, so rollback
cannot reopen an accepted grant at row expiry. Overflow/backward monotonic time and poisoned
admission state fail closed. Large clock corrections can refuse otherwise healthy service.
Process restart loses this service replay history; it is not durable exactly-once authorization
and cannot refill the origin's separately persistent Keep allowance. No handler is active yet.
Native entry/Root/membership/connection revocation, source hop deadlines, capacity custody and
final response checks remain required integration boundaries.


Optional final response authority now closes the queued-reply effect gap: the handler checks it
before budgeting/queueing, the receiver checks it, and the real driver checks it together with
original ingress immediately before copying/submitting. The last synchronous check defines
admission; later retirement cannot retract the send. It must observe native/group/deadline scope
without retaining its publisher or keys, and must exclude the already-retired reply-wait lifetime.
Existing byte clones and actual lower custody remain charged after revocation. This seam alone
activates no file handler or current membership authorization.


Existing direct file workers now observe the sole actor generation and original Root/member/
policy scope. This closes queued lower admission after observed MLS removal and after a stop
acknowledgement while the actor is retained by a full close-event sink. Revocable effects are
independent of actual lower credit custody. Reversible freeze and failed stop acknowledgement
create new actor generations; old local jobs, retries and results retain the retired observer.
Legacy direct provider permission remains unchanged. This Root scope does not cover strict
bridge descriptor/proof/connection identity, native entry ownership, or a new service dispatch.


Requested native reads additionally retain the original account generation and exact registry
row through actor queueing, local and network decryption, multi-chunk media/download/save, and
final plaintext publication. Generation capture precedes the first authorization await; a command
waiting through lock/unlock cannot adopt the new generation. Post-AEAD storage admission and
post-inspection/reveal checks observe the original authority synchronously. An already-admitted
synchronous storage/OS action cannot be recalled; verified files already published are retained
on subsequent refusal. Whole jobs (including peer-busy sleepers and staged range/search state)
are separately bounded4/actor and8/process, not just at actual lower request admission.

## Native action handoff custody (22 October continuation)

The native factory now accepts only an actual retained channel Route and derives selection
from that row. It repeats the row's open-state and original generation/selection checks under
the SAME UI commit used by trusted channel collection. A close which wins before admission
prevents work; admitted detached actor work retains that commit after caller loss. Request
labels, a valid channel MAC, RowId or historical receipt never replace current effect authority.

An opaque authenticated header may select only its original bounded result Phase before
body intake. The header is parsed/authenticated once and remains with its original physical
worker. After AEAD, the future dispatcher must resolve the SAME RowId and complete decrypted
purpose using the Route's selected owner before any operation. That dispatcher is not enabled.
Closed/missing Phase capacity never means native or browser work drained; historical control
recovery has a separate bounded path.

The trusted native result bridge pins the actual paid buffer without a byte copy. Slice-owner
callbacks run once before admission, outside protocol/native locks. One private actor Flight
per body prevents duplicate envelopes and uncollected outputs from sharing one fixed payment.
Actual queued commands/completions retain the original body after caller cancellation. Root's
grant/action/tag checks remain authoritative. This generic Rust constructor is for trusted
prepaid owners; its inline-size cap does not bound arbitrary nested heaps. It is not a renderer
API, authentication primitive, total heap/RSS bound or zeroization guarantee.

Plan closure and actual last-owner release remain distinct. Explicit original-loan retirement
cannot adopt a replacement Workflow or declare held inputs/lower work drained. Browser v10
shares actual channel/provider execution, retains each action's exact adapter, and keeps cleanup
transport until linked SDK/RPC work settles. Framed action/final ACK delivery, safe historical
collection, normal ingress, SDP/RTC, relay and independent physical acceptance remain open.

Process exit now closes new native physical admission and waits for original header/reply and
detached factory ownership before reporting service completion. Shutdown waits outside UIcommit
and native guards, while actors remain alive to complete admitted turns. A retired Session's
weak witness prevents socket loss or Row detachment from hiding live physical owners. This
barrier does not acknowledge browser SDK work, retire uncertain purpose history, or establish
full Workflow drainage; any future result worker must retain the same physical hold until its
actual Work/body/completion owners are collected.

The new private action plaintext grammar is not enabled at ingress. Its fixed selector/action
fields and strict bounds are parsing checks, not capabilities. A valid channel MAC still requires
the same original selected owner, header RowId and complete decrypted purpose/action at every
effect boundary. Receipt ACK identity excludes observational retirement; End cannot invalidate
an earlier exact transition ACK. Conversely, unknown/stale FinalACK cannot establish drainage,
and FinalACK cannot justify deleting purpose tombstones while that Session may still admit Begin.

The inactive derivation executor additionally requires pointer identity of the actual request
Session and Route. A valid MAC from another Session or a changed authenticated header RowId
cannot select the original action. Empty output/hash and the full native action tuple are
checked before Work. Historical recovery still owns a previously admitted Data body, but takes
no additional Phase loan/task or current grant. New result publication holds the original UIcommit
through the actual actor turn after caller loss. Structured drop order keeps Work/task retirement
ahead of physical idle; actor and Root remain responsible for current member/epoch/pair checks.
Synthetic-pair rejection tests do not establish successful production ingress or browser keys.

## Original SDP history and uncertain publication (25 October continuation)

Separate SDP native rows cannot inherit confirmation plan(None) collection defaults. Their
one-entry-per-original-parent/PC/purpose Index fence and original plain history fee bound
retained state; duplicate candidates cannot each allocate a Row on the same fee. A close
before RowId issuance permanently fences delayed fresh installation. The absence of a child
entry or a lost Actor reply never establishes that publication did not happen.

Native Seal capture compares Root's immutable exact-plaintext commitment, without an input
lease or current Clock grant. If a producer returns a provenanced Action for different bytes,
the adapter keeps that actual Action for cleanup but closes IO and refuses SDK attachment.
Root can retire only actually unstarted work; an admitted engine/terminal remains charged
until genuine settlement/ACK. Unknown handed-off Pending remains unresolved until a real
original recovery/negative witness exists. This is deliberately not production activation:
all staged SDP service operations still refuse before admission. No claim of functioning
browser SDP/ICE/RTC, media relay or independent physical audio acceptance follows.

### Retained checkpoint join-source envelope boundary

The inactive checkpoint source may now be sealed once before any request and read as authenticated
opaque secret DATA. Its immutable binding covers the original source context, exact request,
selected package reference, full signer and private master. Opening checks the actual retained
private bundle and historical credential binding without treating current expiry as a reason to
remint keys. It creates no public runnable/recovered join adapter: actual mounted catalog/source,
original row/intent, pin and negative worker lease remain mandatory future enforcement. Same-key
component replay and a caller holding the vault key are not resolved by encrypted data alone.
This slice enables neither JOIN1 nor native Chat V2 and makes no complete SDK/global memory claim.

### Configured Pending join source custody

The inactive configured JOIN1 checkpoint blocks the old App join factory before mint/send, saves
one exact original source under complete-parent/catalog and original admission CAS, and supports
five retained source DATA rows with at most one Active. No decoded scheduling/phase gives network,
Fresh, Current or ready authority. Exact same-key source coalescing cannot retarget root-kind1
into a public-owner-v2 Profile or replace the original package for a changed invite. In-process
partial repair uses an actual retained created File, regular same SessionId and exact-prefix
verification; unknown/foreign/cold partial sources preserve/refuse. This uses the existing
non-hostile live private-vault-directory assumption, not an exclusive/no-hardlink or external
export atomic-path guarantee. Source/worker/native activation and ScopeIntent/Frozen/terminal
publication remain separate; no earlier exact-v4 negative/S1 gate is widened. Full SDK/global
resource admission and physical cold-crash acceptance remain open.


### Private checkpoint execution custody (static implementation; not activated)

Saved arms are always possibly spent after restart. A new mount/task/connection/configuration
cannot reset a saved grant or deserialize a runtime submission ticket. One bound transport and
its exact connection lease carry the no-redial cancellable request; the lower completion retains
its original capacity after caller cancellation. Sync holds signed input in the actual registered
cell before persistence or return. Signed DATA is deliberately weaker than selected-KP/SDK or
membership acceptance. A separate physical-mount-only input permit may preserve that DATA after
row retirement, but proves exactly one Input change under both serializers and cannot mutate
counters, source, scope, schedule or descriptors. Unknown/cold partial stages remain preserved.
The live non-hostile-vault-directory assumption, logical-only pool invoice, full typed SDK heap,
public-owner-v2 root distribution, cold accepted completion and native activation remain open.
Compilation/tests/build are paused; authored adversarial regressions are UNRUN.

### Original archive founder debit and intent custody (inactive)

The private archive consumer requires the actual supplied fresh-device preflight before debit
or group SDK work. Original input ownership is retained on pre-SDK refusal. A complete immutable
spent debit is written/synced before the same creator can consume its one actual SDK admission;
lost local replies can replay only that still-unconsumed original result. Shared consumption,
same held object/full bytes, root directory/marker and original cancellation are checked after
waits. No cold count, equal ciphertext or replacement mount can mint a new SDK entry.

Actual source and admission→pins→canonical→Root custody order the target reservation, immutable
authenticated link, exact small seed/stage and promoted FoundingIntent. Store debt contains
ciphertext, inert original metadata/weak negatives and the original fee, never the creator's
sender/device/T/Server. Closing the creator fences positives while unknown debt survives. Exact
saved-result retirement frees only its own temporary slots; durable target presence keeps older
paths fenced. A created directory without its original handle remains unknown and is not adopted.
This uses the existing non-hostile live private-vault-directory assumption, not a new OS-level
exclusive-path/hardlink guarantee. Named logical fees do not bound all SDK/allocator/native heaps.
No scope row, saved source, Current, protocol rollout or native Chat V2 follows from this slice.
SourcePrepared/source writes, negative closure and complete SDK admission remain unfinished;
compiled regressions are authored UNRUN during the explicit pause.

The next private source owner is retained before RAM scope mutation; incomplete staging cannot
escape back to untouched Planning. Actual saved-only reservation, private producer phases and
one-time transfer bind the same original node/key/context/SourceId. A consuming freeze refusal
closes that creator. Complete detached cipher and separate real source payment move together to
Store RAM before SP mutation, with no fallible operation between final ownership moves and
insertion. Caller loss closes the source life while inert complete debt/fees remain. Original
node fees stay with the node. Final actual Root/session/marker checks follow full comparisons
and quota waits, then cheap negatives precede admission/return. This provides no durable source,
cold repair, execution arm, SDK restore, Current or native activation. Eleven new regressions
are authored UNRUN; combined static review is clear but no compiler or test has run.

The small SourcePrepared writer distinguishes cached proposals from actual original admitted
operations and completed saves. Its first successor is validated against the actual saved FI
parent and immutable full source context/ID. Strict own-file first-seed custody and independently
selected stage repair never accept equal foreign file identities as saved results. Actual SP
current proof replaces the old FI proof only for that same retained source operation; saved
rollback to FI refuses. All full source/S0 comparisons precede final exact current-byte/held-file
verification and Root/negative checks. The old FI read contract remains unchanged. There is no
new large-I/O, cold restore, scope Current or native authority. Eight regressions are authored
UNRUN; static source review is clear, not compiled validation.

The explicit private ACTIVE-only RetryGrant consumer reserves its original successor identity
with first catalog admission, so a genuine coalesced caller cannot steal a saved retry revision.
Only actual physical barriers mark that exact private SavedData outcome, and only its retained
original sender can finalize Active after current full-envelope/root/source checks. DATA repair
never activates. The same owned transport/prefix continues with a new context; bind claims do
not reset, old watchers remain closed, and dropped/error/paused owners cannot rebind the same
revision. No decoded grant or saved arm can reconstruct an unstarted ticket. Tests are UNRUN;
SDK/Accepted/ScopeIntent/Current and native rollout remain separate closed boundaries.
## Warm original bootstrap-source execution boundary (5 November; authored, unexecuted)

The warm source worker spends an exact original persistent SP I/O unit before every bounded
large pass, including verification of complete files. Counts, equal ciphertext and old saved
events cannot reconstruct Work or refund a lost/ambiguous pass. Actual complete cipher+fee and
created file objects survive caller loss. The real Work alone holds an ephemeral zeroizing
dbkey copy for the existing offline source/nested-page DATA opener and a non-authorizing loan
on the SAME physical vault lock; neither enters idle debt. That loan drains after actual file
work/cleanup, even after Store revocation, before a new mount can proceed.

Large file I/O holds no global authority writer. Those writers never wait on the long output
mutex; actual completed result collection uses try_lock and bounded named-object checks. A
retained historical writer outcome is insufficient alone: the actual latest journal, original
source/root/target/session and final negatives still govern any saved result. An ancestor SP
cannot become current after a later save. Completed same-object bytes rely on the existing
non-hostile live private-directory/vault-lock assumption; hostile local mutation is not newly
claimed to be prevented. Cold negative repair, terminal SourceSaved crash closure, Current and
production chat dispatch remain separate open boundaries. Thirteen regressions are authored but
unrun; final actual-diff static review is clear during the user's compilation pause.

The actual warm SourceSaved terminal writer now retains a concrete completed-run/arm/output
closure BEFORE changing its selected journal phase. An independent exact small-record save
then produces a distinct saved-terminal receipt. It cannot be reconstructed from tag5 DATA,
accept a foreign actual run, refund/restart an exhausted pass or stand in for Current. Old
SavedFiles remains arm-current-only, and lost terminal returns first recover their SAME actual
prepared closure. Final publication proves the actual candidate current and named outputs
after all comparator/Root waits; a merely valid old pending parent is insufficient. At most10
events plus actual closure/return/path overlap fit the explicit fixed metadata fee. Eight real
writer regressions are authored UNRUN with final actual-diff static review clear. Cold reads must still
obtain a NEW paid source/SDK capture; historical terminal evidence does not guarantee today's
file availability or give an old SDK/write arm back.

The paid cold DATA reader now performs a complete authenticated marker locator, then actual
independent debit/full-marker/SourceSaved checks and all four control classifications before
large work. Unknown stage/seed/control is held, never a reason to clean or infer absent history.
Its actual one-shot read payment3MAX_SOURCE_FRAME+1MiB precedes every buffer, including doubled
path capacities, exact EOF-probe buffers and separate page comparisons. Full source/public
verification and both separate genesis artifacts run outside Root; the final original mount,
small controls and named-object proof follows all full reads. Read-only Work cannot mutate or
hold the physical session; an old read refuses after Store Drop even if a new mount already
opened identical files. Retained opened DATA precedes its last fee and contains no Store/key/
session/sender. It is neither a latest host nor native disclosure authority. The actual Current
consumer must independently require namespace3, exact group pin/head/scope and separate actual
SDK/non-SDK lifetime fees. Nine reader+one locator regressions are authored UNRUN; actual static
code review is clear, all compilation/tests/builds remain paused.

The actual App source-to-SDK capsule now pays separate provider/backing/payload/metadata and
SDK graph debits from the original source's account. Graph reservations contain only the actual
resource fee plus immutable limits, no Store/key/source cycle. Both actual SDK halves retain
their shared SDK fee, and capsule field order retains non-SDK payments through graph/source
teardown. Source/mount/control checks surround resource waits and decode; no paid DATA graph
alone certifies Current or authorizes native disclosure. Fixed-reason owning refusals preserve
the original opened source without rereading or refunding source-write budget. Borrow-only
access prevents raw-seed extraction with premature metadata-fee release. Runtime attachment,
actual group pin/head/scope/native admission and live operation accounting remain separate.
Six regressions are authored UNRUN; final actual static review is clear during the pause.

The capsule's actual resource loan now binds BOTH original paid read and actual SDK seed
identities, including two loads of identical ciphertext. The separate seed identity is a tiny
private weak allocation, never a graph/publisher owner; its allowance is charged before it is
allocated and its weak metadata drains before the last resource fee. A borrowed post-pair
Sync seed exposes no SDK/mutable/run/owned escape. App's private two-owner loan must retain the
same support fees through final source/Current checks after pairing callbacks. Those actual
Current/runtime consumers remain unfinished; identity consistency is not publication or a
native disclosure grant. New exact-identity/cross-resource regressions are authored UNRUN.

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
## Selected-history cold proof boundary (12 November; Core focused checks passed)

An untrusted archive may omit, reorder or forge governing record/node DATA.
Core's new negative proof path uses only its private selected-history tip,
bound to verified pinned genesis, and checks all supplied signature bytes even
when semantic IDs agree. Bad/stale/foreign evidence cannot close the source or
grant authority. A confirmed signed sibling caches both originals before
closing. No raw frontier import or opaque parent reconstruction is exposed.
The existing hot-parent identity check remains unchanged. This adds no durable
archive: malicious omission can still deny progress, and Root must implement
bounded authenticated export, selected-write coupling and contradiction replay
before evicting hot evidence or claiming restart-safe fork detection. See
[the detailed boundary](communication-recovery/CHAT-V2-SELECTED-HISTORY-PROOFS.md).

## Native V2 invitation boundary (15 November)

Unsigned invite preparation now derives anchor/policy/draws from the same warm
node and route DATA from its actual retained transport reservation. A random
row identity is distinct from the transport-key commitment authenticated by
Birth. Current4 and the original founder Admission/selected G1 are rechecked
before and after draw. Zero certified contacts are encoded; a wildcard listener
or configured relay string is never treated as reachable-route evidence.
The separate native JoinInvite tail caches raw64 before late checks and cannot
renew unknown Clock/RNG/key entry. This supplies no SavedInvite/current Add or
publication authority. Durable KeyAttempt/cold no-resign, persistent quotas and
covering journal/IO admission remain unfinished. Chat V2 stays OFF.
[Detailed limits](communication-recovery/CHAT-V2-INVITE-ISSUER.md).

The subsequent cold issuer checks a covered Add or Remove, the exact original
pin and encrypted Head, and the restored founder's native JoinInvite cut.
If any journal file exists, all three exact records must authenticate and
link to one another before publication. A restart never retries the signer
after an incomplete attempt. The desktop keeps the original runtime loan
until the final row, vault and UI session checks. Fresh cold membership
admission still requires a separate governed Add.

For a later Add on the warm founder, full named-file and mounted-origin
checks bracket read-only replay of the selected governing archive. Every
step requires the original source and target directory, and verifies the
exact archive data. A replacement seed, pin, Head or archive still
causes refusal before a new reservation can be covered. Cold startup
and recovery keep their separate full checks during replay.

First Join recovery carries the original paid request and live UI, mount
and authenticated peer lease. After the initial receive deadline, the
client discards any late reply and observes the already-started second
request only for its transport terminal result. The actor removes that
request before one final connected send can start. Pending, cancelled
and pre-admission results do not grant a send. The final send carries
the same signed bytes and shares the absolute 30-second limit. The
founder uses its normal exact request and nonce checks for every attempt.
Transport custody keeps its own charge until the lower request retires,
including when the client has already stopped waiting.
