# Mewtual: message flow and micelle convergence

## Sending from the V2 desktop composer

Pressing Enter displays the local text immediately with a provisional `~` and
seals the exact message, reply target and retry token in the vault. After the
checked local save receipt, a single `✓` identifies the saved preview. Peer
delivery has its own indicators. The composer can accept the next press
once the first draft has been sealed, while one native writer signs the messages
in order. Only this mounted conversation displays a provisional row. A failed
seal leaves the original draft editable. An ambiguous reply retires the
preview and keeps the sealed request for automatic recovery. A checked local
receipt identifies the real action, whose selected revision supplies its text,
message controls and delivery tick.
If a history read already owns the native operation, the open view starts the
first send as soon as that read finishes. Earlier Creates in the same conversation
keep their order. That first dispatch reuses the successful seal from this
mount. An uncertain reply, failed save or restart uses the regular
retry schedule with the original token.

After saving one or more Creates at a loaded tail, the desktop verifies the
intervening ordinal range against exact receipts in up to four eight-operation
native pages, with a shared Busy retry limit. It appends the verified range and preserves earlier rows within
the window limit. Known edits, deletions and joins retire any older selected
revisions. Their checked selections supply the text and controls. A previously
pending tick is rechecked when its row comes into view. An unproven range or
changed view uses the normal history read.

Opening the conversation reads one page of up to eight saved originals directly
from the authenticated outbox tail. The newest Create gets an immediate
selected-revision read when the send queue is idle. Other rows resolve their
current revision as they enter the viewport. The UI yields for 16 ms before
a first read of a missing visible body or a reader-requested page. Background
delivery checks still start at 160 ms and retries back off as before.
The 16 ms yield applies between UI jobs. Selecting an older Create can
take up to 16 native requests within one job. Each scan reads up to eight
later ordinals. A partial scan supplies no message body.
If the composer is sealing a press or a fresh deferred Create is ready,
the reader returns its partial result at the next completed IPC boundary,
releases the lane, and lets the existing ordered writer effect dispatch.
After a mutation batch the reader checks for a waiting writer before each
target, even after a complete reply. All affected bodies and controls retire
before the first selection. A notice about an own message starts another
selection of that row alone. Native sends one after every checkpoint, and most
of them move only the tick, so a finished selection stays on screen meanwhile.
Its text stays readable, and a deleted row stays hidden even if the new read is
partial or fails. The exception is a row whose edit or deletion is still in the
local queue. Its text may already be out of date and goes at once.
The text on screen also goes as soon as native reports an edit or deletion as
saved, before the journal cleanup and before the next queued change. The row
then shows that it is loading until its new revision is read. While a change to
the revision on screen is queued, Edit and Delete are disabled on that message,
because a second change would name the revision that the first one is about to
replace.
Native marks a notice about the user's own message with `own: true`. It sends one
after trying the outbox checkpoint, unless that certainly changed nothing, and
one when a peer confirms a copy. The notice only asks for a new read, and that
read decides the tick.
When this view holds no received copy of that message, the app reads and
changes nothing else for it, and a running archive scan keeps its progress.
The app coalesces pending own receipts by loaded Create and
admits one at a time behind the writer, checking the current view and window.
A Busy reply leaves the visible row for ordinary viewport backoff.
History and own-message reads no longer restart the ordinary retry timer.
If it expires during a read, the current request finishes before the due pass
takes the lane. Reader occupation consumes no attempt. Actual retries keep
the existing exponential backoff and session retirement cancels a due wake.
Earlier and later pages use the fixed end of the selected window and release
the read lane between requests.
When the loaded own history contains no Create candidate, the browser searches
backward even if received or archived messages are visible. It pauses
progressively between pages and stops when it finds a candidate, reaches
ordinal zero or attempts 2,048 ordinal slots for the current snapshot in the
mounted chat view. Recovered Creates still need a selected revision for display.
It pauses while the window is hidden. Explicit navigation, visible selections
and queued sends can take turns between these background reads.
A standalone edit or deletion in the open conversation keeps that window and
cursor. The same applies when retrying only edits or deletions. The desktop
reselects the affected Creates. The checked revision supplies the updated
body, and a confirmed empty selection hides the row.
Received archive rows appear as their individual guarded reads succeed. The
archive cursor advances only after the full batch is checked.
Archive pages are ordered by action hash, not by time, so the newest received
message can be in any page. The visible chat therefore scans the whole bounded
archive one page at a time and keeps a window of 64 rows, chosen by signed
time. A time more than five minutes ahead of this device's clock counts as no
claim to be recent. Such rows rank below the others, and among themselves by
signed time, so a reader with a slow clock still gets the newest messages. Half
of the window is shared equally between authors, each with their own newest rows.
With more authors than places in that half, it goes to the newest of those rows.
Until the scan ends, a newer row can still appear. When an edit, a deletion or a
newer row leaves a place in the window without its text, the app reads that
message by itself.

Rows are shown by signed time. A received row dated more than those five
minutes ahead would stay at the end of the chat for as long as its date is
ahead, so it gets a place of its own:

- One that arrives while the conversation is open goes where it arrived.
- One that was already stored has no known arrival time here. Such rows
  alternate with the newest other messages, one just above each, and the rows
  of one signer keep the order in which they were signed.

Places are provisional until the opening scan ends. After that they stay as they
are while the conversation is selected, through rescans, a wider window and
visits to the Inbox, files or wiki. Nothing stores them. Choosing a group in the
server list, a lock or a removal forgets them, so such a row
can sit elsewhere after that. If this device's own clock is fast, such a row can
stay below newer messages until the real time reaches its place. The row still
shows its signed time of day, and the signed date beside it unless no calendar
can show it. A small mark says "This sender's clock looks wrong". The user's own
rows and all other rows keep the order of their signed times. Inbox entries are
still ordered by signed time.

The scan remembers signers and signed times, never text, for the open
conversation. A rescan reads only bodies that are new or belong in the window,
and those of deleted or hidden messages. It does not remember the latter as
empty: it often follows a lost notice, and that notice could have made one
visible. Beside each index page it also reads up to eight rows of the window, newest
first, so the messages that were on screen return first. A switch, lock or
removal forgets the remembered times. Chat V2 shows one group with one channel
per vault so far, so choosing that group again is the only such switch.

"Earlier messages" widens the window by 64 and reads only those bodies, along
with the next page of own history. Approved posts that were already read are
kept. Their list is read again only if the narrower window had dropped one.
Pressed while a scan is running, the button reads the next page of own history
between two scan pages. If own history has nothing older, the press waits until
the scan ends and is dropped if there is nothing more to show. The wider window
survives a rescan of the same conversation. A page that fails three times for a
reason other than contention is passed, and its records are read again after
the scan, up to three times each. Pages of approved posts follow the same rule.
If one of the two lists itself cannot be read six times in a row, the scan gives
up the rest of that list. A failure counts only in a turn in which the other
list did not move on. Such turns follow each other within a second, and a brief
fault would otherwise use up every try. A message whose read after a notice
fails joins the same rereads, because that notice took its row off the screen.
So does one whose read has met nothing but contention for two seconds. A record
that had no such read yet gets one beside the next page of the scan, unless the
page itself brings it in, so a long scan does not keep it off the screen. That
early read does not count as one of the three, which wait until both lists end.
If anything is still missing then, a line under the chat says "Some received
messages could not be loaded." and offers a refresh. That button and "Earlier
messages" try those records again by name, along with those that wait for a save,
and the rows on screen stay. They go through a list again only if that list was
given up, or if the names of both kinds do not fit into 64 places. Only 64
changes that wait for a save keep a name. With more of them, "Earlier messages"
in a cut off chat reads those 64, and the refresh button starts a new scan, in
which the rows leave the screen until they are read again. Contention
never counts, and deleted and hidden messages are not missing. Nor is a message
whose edit or deletion is not saved yet: it holds no page, and the line "Received
changes are waiting to be saved." covers it until the notice that follows the save.
A group of the older layout has no archive. There the reads by name, also those
for "Earlier messages", look among the live messages instead. A scan that has used
up its quick tries waits a minute, whatever else the chat reads meanwhile. The
line then says "Some received messages are still to come. Trying again soon."
and the button goes on at once.

As a fallback for a lost notice, a visible pending own row is read again after
20 seconds and then each minute, at most 30 times per message until the reader
returns to the window or asks for more. Native keeps one unfinished search for
the latest revision of an own message, and a read of another message starts it
over. The chat therefore finishes one such search before it begins the next,
while the row keeps the text read before. A search that fails, whose row leaves
the screen, or that is still unfinished after 32 turns lets the others go first.

## Chat V2 connection bootstrap

On an active multi-member native row, peer discovery runs beside workspace
delivery. A same-link IPv4 handshake, a public referral through any reachable
current member, or a previously authenticated public reconnect hint can bring
up the direct Noise connection. Bilateral membership Discovery then admits the
peer through the same paths used by chat catch-up, Files and Studio. The
founder can leave after the membership change has reached the participating
peers. The first mutual Discovery confirmation on a new connection wakes
workspace replay so documents saved before verification reach the new reader.
Each journal finishes its current pass before rewinding. A newly verified peer
only needs a replay of entries already published. A local save wakes even a
previously empty journal. Routine confirmations preserve both cursors and idle
deadlines. Voice runs its own signaling, admission and media negotiation.
The desktop voice admission path currently requires a legacy server actor.

The joined saved-contact and founder restore loops run their first check
after 500 ms. An interface change or first verified Discovery confirmation
can wake both loops after a three-second minimum wait between passes.
Failed dials use waits of 5, 10 and then 15 seconds, plus up to a second of
jitter. Quiet passes use the 15-second interval with jitter. Every dial still
requires the original saved consent and an available scheduler slot.

## Native Chat V2 publication and live recovery

An original local save can succeed offline. The durable outbox admits up
to 512 pending operations, subject to independent byte, object and future
checkpoint space. Reads remain bounded to eight. The worker releases the
row between publications, yields after success and pauses for 250 ms after
four consecutive durable checkpoints. A continuation takes only a free row.
Contention returns it to the paced retry path. Saved-route refreshes also
take only a free row and defer contention until their next coalesced pass.
A failed attempt keeps its retry
delay. A local checkpoint alone provides no evidence of receipt.

A row lock, server table or metadata slot is often occupied for a few
milliseconds. Each step waits that out before it gives up:

- A send prepares and admits its message as one step, for up to two seconds
  across the whole command and always at least one retry, under one token. It
  gives up the row before each pause and queues for it again, so other work gets
  its turn. The pauses grow from 25 to 250 ms. A refused admission started no
  save, so the retry cannot store the message twice. If the time runs out, the
  answer is that chat is busy. A send behind another message that is sealed but
  not saved gets that answer at once. Only a repeat of that other message can
  finish it, and it needs the one command permit that this send holds. The
  composer then backs off and repeats the same request. A reply to a received
  message first reads that message from the local archive. If the archive is busy,
  the reply waits it out in the same way. A missing or damaged message is final.
  A save wakes the publisher at once, also when reading its receipt stays busy
  and the command answers that chat is busy.
- The publisher repeats preparation and checkpointing for about 1.6 seconds
  each. It releases the row between tries. A busy lock, a running save or a
  spent payment account leaves the submitted receipt with the publisher, so
  within that time a message already on the wire is not sent again. After a
  checkpoint that was recorded, or whose outcome is unknown, it asks the window
  to read that one message again. The notice does not say that anybody received
  it. One exception cuts these tries short: inside a burst, a message after the
  first takes the row only if it is free. If another job has the row at such a
  try, the message waits for the ordinary five-second retry, so that a burst
  cannot hold up other work.
- A joined receiver repeats its local steps with the same frame or original. Each
  step has its own limit of about two seconds. Opening the frame and staging the
  message in the live ledger are one step, so a parent lookup that meets a busy
  outbox repeats both. Only a short refusal by the archive is repeated, at the
  check before the write or at the write itself. A damaged or full archive is
  not. For a missing parent, the local replay, the preparation of the request
  and the opening of the reply are separate steps. They send one request and
  keep the fetched reply between tries, as long as it is current. A founder
  repeats capture, frame open and the archive write within one limit of about
  two seconds. That includes a message it verified whose archive write was
  refused for a moment. The pauses between tries grow from 25 to 250 ms. A frame
  that still cannot be saved leaves a history hint, also after a lookup that
  stayed busy. A frame that fails authentication is not repeated and leaves no
  hint.
- A founder's archive sweep that fetched a missing parent while the archive was
  busy keeps it and saves it on a later turn, ahead of its child and without a
  second request, for as long as the reply and the sweep are current.

A checkpoint may run while the next message is parked as prepared or refused.
A full outbox depends on this: only a checkpoint frees the slot that message
needs. The parked original keeps its token and signature and is sealed again
against the new head.

On joined startup, a missing source or receiver credit is retried after
100 ms with exponential backoff capped at one second. The original row
claim also covers a provider waiting for UI credit. Lock and replacement
cancel this work. Once attached, live ingestion authenticates each frame
and stages it under the row turn. A child waiting for dependencies can
enter a two-place queue. One resolver rechecks the original against the
current ledger before fetching missing parents. During a network wait
ingress can still stage unrelated actions. A full queue or unresolved
chain leaves a bounded history hint. The same applies to attachment loss
during repair and local failures after authentication, including rollover.
If only the ledger expired, a still-current original can use one fresh
preparation. A carrier that retires while its frame is being handled leaves
only the publisher hint. If it retires while the frame is still queued, the
publisher is unknown too, and the row records an unnamed loss. When a live
subscription is replaced, its queue and hints go with it. The row counts that as
one unnamed loss, which can bring the next history sweeps forward under the same
30-second limit as any other loss without a name. Hints
carry no authorization and retire with the row. Ordinary projection still requires
verified dependencies and the applicable archive checks.

The archive inventory counts selected revisions, including edits and
deletions. A checked full page can flag the local limit. An unsettled live
change may prompt another index read even after the last page. A failed
check can retry twice after 15 and 30 seconds. A below-cap index cannot
clear a pending save warning or establish that an append will fit.
A rescan of the same conversation drops old bodies but keeps unresolved
IDs and the diagnostic timer. A checked body read settles its ID. Lock,
removal and view retirement clear the diagnostic state. Both ordinary
requesters limit each sweep to the number of eight-record pages needed
for the current 2,048-record archive. Reopening requires fresh authorization
and starts a new sweep.

## Workspace catch-up alongside chat

The native group also has a separate blinded workspace subscription on the original mesh.
It transports epoch-sealed workspace changes. The founder signs its original changes.
A member can also sign an additive file listing, a Wiki body proposal or edit, a calendar event creation or removal, a new announcement under the founder's open posting grant, its author's edit or deletion, or an emoji reaction on a shared announcement. Connected members exchange these changes while the founder is offline. A receiver
checks the admission and the MLS signer and reconstructs the permitted change. A founder
can subsequently certify that exact original for historical catch-up after its author leaves.
A signed change binds the inner document type, group and profile. Each receiver stores the original in its current admission's
journal and invalidates that tab. These journals, their replay cursors and local file availability
do not advance a chat receipt. The chat timeline shows remote confirmation only when the backend
has actual evidence for the message. An ordinary signed reply authenticates its
author's admission and names the exact parent Create. On an existing authenticated connection the sender can ask that peer to
return one of the sender's own signed revisions. Both the founder and joined
members can answer. The positive response contains the exact signed bytes from
the receiver's selected ordinary archive. A peer holding a separately approved
archive can also return an exact original from a page it offered. Either kind of
evidence can count a current admission once. Editing requires new evidence for
the edit. Held posts, inventory IDs and local submission do not credit a peer.
The sender keeps up to 256 inactive exact holder observations outside the
64 actively probed revisions. A successful return makes that peer eligible
for another revision at the next one-second probe opportunity. Negative
answers retain the existing backoff. There is no batch receipt on the wire.
A group with one member can save and reopen its own work
while peer-dependent publication waits in the background.

Opening a shared file with missing bytes uses a current Discovery grant for the founder
or another connected member. Each attempt gives one holder a bounded time to supply the
whole chunk. The member requests consecutive windows for one signed ciphertext reference and
rechecks the group, manifest, chunk address and file-key authentication before caching
it. A complete read also checks the file's plaintext CID. This traffic can progress
independently of the chat timeline and cannot confirm delivery of a chat message.

A Studio provider retains the same incoming request during brief local contention.
It charges the authenticated peer once per admitted query and keeps the prepared
answer through a busy final membership check. Its original deadline, connection
and grant still govern the reply.

Direct Studio and Files requests select reachable holders by authenticated membership and by
their current transport connection. The founder uses the same data paths as other holders.
A common founder connection alone does not introduce all the other peers. To keep working
after the founder disconnects, an ordinary member needs a route to a remaining member.

The native Chat V2 joined path can request a bounded page of missed action
IDs from a current member over an existing approved connection. The
ordinary history worker accepts a verified temporary discovery grant or a
manually approved contact. It fetches each original on the exact dependency
path and rechecks its signature and dependencies before archiving it.
The joined responder retains an accepted request when a short server table
lookup is busy. It releases the row before retrying under the same request
expiry, connection and row identity. One paid exact fetch per joined row
keeps its queue place until the original preparation or ancestry
deadline. This gives preparation up to 15 seconds across all attempts
for the same entry, including FIFO wait and proof.
An A1 provider holds its checked registry inventory while preparing an
exact own-outbox or archive reply and rechecks the same original files
before handing it to the responder. A2 uses the full rejoin proof.
Inventory can run while that fetch waits. A retired page cancels the
wait. A timely checked exchange gets up to the original ten-second
wire window once preparation returns, still subject to the same page
and active ancestry cutoff. A timely reply gets one local replay
window of up to 15 seconds from receipt, capped by that ancestry.
The single inventory task also keeps its row queue position
until its bounded admission period ends or a continuation page retires.
The native receiver can queue eight ciphertext frames while it verifies
and saves a message. Each frame keeps its existing delivery budget charge.
When several publishers lose live delivery on one row, bounded distinct
hints keep the oldest eligible publisher's own-outbox turn. Repeated
losses from one publisher keep its place. An unavailable publisher
cannot block a queued eligible turn. The transport inbox keeps up to 64
distinct publishers for its receiver, so losses during one slow save stay
separate. A publisher here is only a gossip signing key, so invented keys can
fill either queue. A full hint queue drops publishers that are not current
contacts. A named loss brings that contact's resting own-outbox sweep forward
to the usual retry delay of five seconds, at most once every 30 seconds for
each contact. Any loss that arrives without a usable name does the same for
every contact, at most once every 30 seconds for the row. A sweep that is
running, or whose request is in flight, also gets the hint. It then looks at the
newest posts within the limits below, instead of reaching them last.
A message verified in memory but not saved to the archive also leaves a
hint. On a joined row the pinned founder can be hinted for its own outbox.
This opens no archive access to it. A founder keeps a hint that arrives
during that holder's sweep and rechecks the holder after five seconds,
without the longer quiet delay. A loss without a name buys each holder one
early sweep in the same way, but does not restart its quiet delay. An early
sweep that gets no answer counts as that sweep.
If a live-gossip loss hint selects an own-outbox inventory whose
request times out, the worker can prioritize that same outbox once
after an ordinary discovery turn and the usual request backoff. An
ordinary turn for the same outbox also uses the retry. The next
attempt prepares a fresh request under the current approval.

A joined member's own-outbox sweep starts with the first page, which proves the
outbox's current end. If that end changed since the last complete sweep, or a
loss hint is pending, the worker next reads up to three of the newest
eight-entry windows. Without a hint it stops early when a window offers nothing it
lacks. A hint means that something is missing, perhaps just below newer posts that
did arrive, so it uses all three. The
full ascending walk then covers every position up to the end proven when the
sweep opened. A newest entry that cannot be saved yet does not defer the sweep
if its whole window lies below that end, because the walk offers it again. A hint
that arrives during the walk can
add one refresh of the end and up to three newest windows. Posts added after the
walk reached its end are asked for in the same way. A full slice of four
ascending pages, or the end of the walk, must come before each such detour. The
hint is spent only when a newest window has arrived, or when the fresh end shows
nothing newer or the walk itself reaches that end.

An open page takes one of eight page places on the row. An own-outbox sweep gives
its place back after about eight pages, or after three failed requests for the
next page of its walk. It keeps its position and continues there after five
seconds. A long outbox, or an invented end, therefore cannot keep a place. An
archive sweep does keep its place until its list ends, so archive sweeps together
can hold at most six. The other two are left for own-outbox sweeps, including one
that a loss hint brings forward. Own-outbox sweeps can use all eight.
An own-outbox page also expires when its connection or approval changes. The sweep
then keeps its position, and opens that page's window again if it may have unread
entries. If the walk had ended and a hint was being answered, a new sweep starts
instead. The next first page is a new request with every check repeated. An
approved contact that stays away keeps its position through those retries. A
contact known only through Discovery, and the pinned founder's own outbox, leave
the candidate list when they disconnect, so their walk starts over. So does one
with a wrong page, an end that moved backwards or a full archive.
A completed sweep rests for thirty seconds, or five if it left an entry behind,
unless a hint brings it forward. Messages added after the sweep opened and older
than the newest windows are left for the next sweep. Archive lists are ordered by
action ID and have no newest end.

When the received archive reaches its record or byte limit, a save is refused
before anything is written. The row then stops fetching originals for five
minutes and tries again with the next one it needs. Only a save that wrote a new
record ends the pause early and clears the notice. A chat that is already open
keeps showing the warning until it next reads its archive index. A message that was
already saved still succeeds when it is offered again, even in a full archive, so it
proves no free space and changes neither. The refusal is remembered only while the
row stays mounted. After a restart the notice returns with the next refused save,
or at once if the archive is at a limit. Archive pages are still read, because
they confirm which contacts hold this device's own messages. Own-outbox pages are
not requested during the pause. A founder keeps its position in each, and a joined
member starts each walk over. A lost live frame does not bring a founder's next
sweep forward then. Nothing is evicted.

A joined member with a message ready to send reserves one wire publication
before sealing it. The original transport retains that reservation and its
memory charge. The two local preparation slots remain available during the
network wait for a contact, a governing reply or a history read. Lock revokes the session. Source retirement waits for the original
wire operation to release custody.

The founder can also learn unknown ordinary action IDs from an approved
holder. A newly created or reopened founder automatically looks for reachable holders. The holder independently approves access to its archive on that connection. Current signed Discovery binds the holder to
the exact Noise connection. The holder independently checks its own
approval whenever the founder asks for a page or an archived original. Optional
archive pages and exact replies alternate on one existing outbound
slot. Live ancestry keeps its own slot. The original receiver checks
one paid archive response per local turn, validates the signed author
and dependencies and selects the same durable archive used for audit.

A holder's own posts are not in its received archive. After a holder serves its
first archive page on a connection, the founder also pages that holder's own
outbox and fetches each offered post as the holder's exact own original. Later
rounds read the holder's whole archive first. A loss that names a resting holder
lets its own outbox follow one archive page again, at most once for each completed
archive sweep, so repeated losses cannot stop the archive. The reply must carry the
holder's own Admission. This lets a founder recover an author's post when only
that author is online. The author must have approved the founder's contact. A
member who only joined by invite has not done so and still refuses both lists.
`Submitted` and a local publication checkpoint mean that the author's transport
accepted the post. They do not show that the founder received it, and the author
does not send it again. If the offered post is the holder's own edit or deletion
and its original post is missing too, the founder asks the same outbox for that
post. Any other missing parent is requested from the holder's archive. A fetched
edit can expire while its parent is fetched and saved. The founder then asks for
that edit once more in the same page, and again only after another new record was
saved for it.

Each founder own-outbox sweep looks at up to three of the newest pages first and
then walks the outbox from its oldest entry. Entries that the founder already has
cost only a local check, and one turn can pass several of them. A slice ends after
eight pages. The founder then gives the open sweep to other holders and continues
from the same position after five seconds. Each slice first asks for the current
end, so posts added since are looked at before the walk goes on. The position
lasts until the connection or the group's selected governing head changes, for
example when a member joins. After 256 pages in all, the holder's archive has
its next turn. A brief refusal gets three short retries before the walk starts
over. An own-outbox page never confirms a second copy.

On an ordinary offered ID, local coverage and request preparation use the
same checked physical receiver. A paid reply keeps its row queue position
across replay turns. Once the response is staged, the original row permit
covers one fresh App capture and one bounded ancestry or selection slice.
A paid own-outbox original can run its first read-only ancestor slice
while staging still holds the checked registry. A selected archive miss
keeps that exact ancestor for the normal continuation, which can consult
the local outbox. The cached slice result is available after the registry
recheck and remains scoped to the original reply and deadline. The final
selector independently proves durable ancestry before writing.
A busy or incomplete slice yields the same paid stage and its original
deadline for the next turn. When a verified original needs another
ancestor, the worker can keep that original in its one suspended slot.
It can replace an older stage from the same inventory page and entry.
Resuming still requires the original signed bytes, scope and deadline.
An older original may need a fresh checked fetch after this substitution.
Catalogue maintenance backs off when it cannot acquire the row
and continues any partial batch that made progress. The desktop worker
rotates bounded turns through approved contacts. It reserves an archive
change only after the durable dependency and exact record checks, just
before the writer can enter. An admitted write with an uncertain result
keeps its exact change for reconciliation. Joined message reads use
the guarded archive first, including when a delayed live notice concerns a recovered
deletion. Local dependency replay also uses the selected archive first. A checked
miss can fall through to the original outbox. A missed founder original can enter this path through the
founder's own outbox after both sides verify current signed contacts on the
same connected peer lifetime. The original invite supplies the expected
founder route. Neither recovery nor paging requires the message's live
gossip to arrive. A joined receiver with a known ActionId can also fetch the signed
original from a different approved archive holder. The holder's authenticated
connection carries the reply, and the author's original signature and open
Admission determine whether it can enter the archive. The desktop can
discover unknown IDs in a holder's bounded archive inventory and fetch each
offered original on the same approved connection. A founder waiting to read that
archive joins the row's local work queue. A live frame can interrupt the wait.
The archive releases the row before any network exchange, and a busy row
cannot extend the original reply's expiry. It will revisit a deferred
entry when the required ancestors are available.
The opt-in indexed holder can continue its ordinary inventory while new
messages arrive. Each continuation verifies the last raw locator and the
first page's fixed upper locator under the current archive Head. A fresh
sweep can find records inserted behind the earlier cursor. The caller and
holder keep the original grant for any continuation. An equal current
grant can authorize a new sweep after the old one is retired.
The opt-in range holder uses a separate strict Admission snapshot for
removed-post review. It proves the original founder and selected Remove
before paging that Admission, reopens and verifies each offered signed
Create, and serves exact originals only through its provider-issued offer.
It keeps at most the current and previous offers and does no archive-wide
census for this mode. An empty filtered page may still advance. Archive read
revision changes require a fresh review Start; ordinary relay's additive
continuation rules do not renew a removed-review page. Legacy holders retain
their bounded catalogue path. No reviewed original becomes ordinary history
or a moderation decision merely because it was fetched.
One ordinary discovery turn can confirm up to three contiguous offers
that are already covered locally. It uses the same verified page and
checked local row for the slice. The first missing offer still uses a
single exact fetch. An active ancestry traversal keeps its original
single-record path, and a retired page supplies no cursor progress.
An active exact fetch or its retained local replay defers new review
polls and local archive catalogue maintenance. The next idle turn
considers due maintenance before starting another exact fetch.
A member that is itself catching up can put off its archive catalogue for
up to thirty seconds. It refuses archive pages until the catalogue exists.
A requester that gets such a quick refusal therefore asks again every five
seconds for at least that long before it returns to the thirty second
rescan. Two members that reconnect together both depend on this. A peer
that stays silent, or has no saved posts to list, still gets three tries.
Ordinary inventory and work already in progress keep their own turns.
[Chat V2 discovery flow](communication-recovery/CHAT-V2-ORDINARY-MEMBER-PATH.md#discovering-missed-originals-from-a-joined-member).

Before requesting history under a newer governing epoch, a joined
member can request the signed successor to its selected parent. A
connected founder can answer up to four already admitted polls with
identical request bytes from one fresh archive check. Each reply uses its own
original connection and delivery budget. A disconnected requester
cannot retire another responder in the batch. The governing queue at
each provider holds up to eight pending requests. The founder's scan
skips retired positions and selects at most four responders including
the lead. Other live polls keep their queue positions.
If the lead disconnects while waiting for the local row, an already queued
matching responder can keep that exact FIFO position. Its own connection,
payment and deadline still apply.
The founder's connected listener can omit an exact poll at its current
tip before reserving a pending position. It uses the same bounded
in-memory check as the worker after dequeue. When that check is
unavailable, the original queue limit and checked response path apply.
After its original row turn and capture, the worker also omits a
reply when the idle warm founder has no installed governing Head.
This skips blocking dispatch. An installed or recovered founder
still checks each reply through the original App path.
An idle joined row waits five seconds before polling. A transport
omission or expired local wait increases the interval to ten and then
fifteen seconds. Each locally selected governing frontier can count a
total of one request window of completed connected waits toward its
cooldowns. Each wait is used once, and an ordinary poll leaves at least
five seconds after completion. An exhausted frontier waits the full
interval. Durably selecting a signed successor restores the allowance.
With just the pinned founder as a candidate, that advance also allows
one poll after a second on the same connection. The next poll uses the
ordinary delay. A route replacement restores the five-second cadence
and keeps the amount already used. A received reply awaiting local
verification keeps its normal retry and authority. An omission does
not prove that the requested
successor is absent.
After its first checked capture, the same worker can defer a periodic
poll before the row queue when its original founder is disconnected and
no helper is approved. A connected or uncertain route still takes the
row queue and prepares a fresh authenticated request.

The founder can let an already waiting Join pass one Discovery or history
inventory turn before row capture. The same request keeps its responder
and deadline and rejoins the queue. Each class keeps its ordinary place
after yielding until a request of that class succeeds, even across expiry
or provider reattachment. A background founder outbox retry can also
requeue once before capture. Save wakes and checkpoints keep their place.
On the original warm founder, Discovery can also defer until the first
save binds the outbox. The joined member retries on its usual cadence
and the grant then covers only that founder's outbox.

After same-device rejoin, A2 can render a selected A1 reply while offline
if its parent is only in the original device's outbox. The archive verifies
the same selected A1 removal and the parent's covered, signed original
before replay. A1 outbox ancestry supplies no independent message entry.

The disabled Chat V2 path can exchange one founder review header or one
covered approval over the current authenticated connection. Header reads
use a group-wide exporter and proceed across the founder's open channels.
Automatic remote review polling begins once the verified local prefix
contains a Remove. Before then, the worker still checks the local
journal and its frozen state on the periodic tip turn. An explicitly
addressed review query follows its regular authorization checks.
An approval additionally names the post's channel and exact entry. The
original founder retains Reject and Reopen bodies. The joined source
checks the decision's exact membership anchor and the approval's Remove
against its own selected prefix. A founder can reopen its own selected
outbox to verify a reply parent after restart. A joined receiver covers the
exact approved original after its public case and ordinary reply ancestry
are verified. This receipt leaves ordinary history unchanged.
An exact joined history lookup with a verified ordinary archive miss can
read the covered approval and render it through the original native
source. A separate bounded history cursor discovers the selected review
receipt IDs for that conversation, including after reopen. Each ID still
requires its own exact guarded body read.
When the original founder connection is available, the joined worker
polls the next selected header and occasionally rechecks the current tip.
This shares a single inventory slot with ordinary discovery. Exact
ordinary history requests retain their own lower slot.
An A1 joined desktop can restore that connection from its explicit saved
founder address. It uses the signed original peer and TCP port, rechecks
live membership, then releases its local row permit before dialing.
When the row has established that standing consent is disabled, the
periodic worker skips the restore before taking the row. A successful
Remember enables the checked restore path on that row.
The original invitation and normal Join alone retain only the peer hint.
[Review flow](communication-recovery/CHAT-OWNER-V2-REVIEW-DECISION.md#founder-review-stream).

Security prerequisite: an incoming subscription retries retained publication
only for its exact canonical topic. Other retained originals preserve their
ownership/order and normal periodic retry; wire and delivery claims below are
unchanged. [Scope](communication-recovery/MAIN-SECURITY-PREREQUISITE.md).

Disabled native V2 invite continuation (15 November): the original runtime can
prepare one unsigned invite through its same member verifier and actual
Current4 checks. Its output is hash/expiry DATA and contains no usable contact,
signed invite or covering receipt. No join/message transport changes follow;
the active network flow below remains Legacy.
[Producer status](communication-recovery/CHAT-V2-INVITE-ISSUER.md).

Status: a **trace of what the code does today**. It began as a trace written before any change;
sections 1 to 5 have since been brought back in line with the fixes recorded in sections 8 to 11,
so the trace and the fix log describe the same code. It records the send path, the live receive
path, the anti-entropy (catch-up) path, and how those behave when the group splits into independent
sub-groups that talk separately and later meet. It also records what the existing tests actually
prove, and what is still an open question.

Named functions and types are cited by symbol and linked to their file, without a line fragment.
That is deliberate: this document has repeatedly pinned line numbers that rotted within a commit
or two of being written, and a symbol name survives what a line number does not. Line numbers
remain only where there is no symbol to name, chiefly individual tests.

"Micelle" here means: a subset of members that is mutually reachable for a while, writes history,
and is later joined to another such subset by a single member that can reach both. No member is
assumed to be a server, and no member is assumed to survive.

Nothing in this document is a plan. Section 8 lists the hazards; deciding what to do about them is
separate work.

---

## Chat history adversarial continuation (20 October)

The disabled Native Text frontend now seals an exact critical4 intent before
local save, retries the same token automatically and reads bounded pages of its
own saved originals. Backend mode is explicit even for an empty vault. There is
still no V2 second-member delivery or shared projection, so the live network
trace below remains Legacy. [Current native flow](communication-recovery/CHAT-V2-NATIVE-SESSION.md).

15 November disabled native V2 continuation: original-runtime member preparation
signs once into namespace5; final admission holds actual native custody through
the local save and restores the runtime afterward. Its own-history reader also
includes settled originals, using fixed bounded ordinal pages. This Root path
does not publish a message or receive another member's history. The checked
native founder/plain-send and own-history routes are implemented behind the
disabled switch; frontend integration and V2 transport remain unfinished. The
active desktop send path below still uses the legacy durable transaction.
[Implementation and evidence](communication-recovery/CHAT-V2-NATIVE-TEXT-OPERATIONS.md).

MLS key epochs do not reset the chat operation graph. The additive ledger, causal edit/delete
rules, newly found message-addressing and failed-page cursor defects, compatibility-conscious
writer check, and remaining audit/equivocation limits are traced in
[CHAT-HISTORY-CONVERGENCE](communication-recovery/CHAT-HISTORY-CONVERGENCE.md).
Its ten-epoch test explicitly delivers recovery; it is not new automatic network acceptance.
The dated evidence in the acceptance ledger takes precedence over older coverage summaries here.

## Quiet receipts and sole-owner responsiveness (19 October)

24 October reconnect continuation: event, cadence and shutdown captures now serialize their
claims observation, latest sealed-route merge and live-route command enqueue per numeric
server ID. They use a dedicated lock after snapshot persistence, then recheck local policy.
This prevents an earlier incomplete descriptor snapshot deleting a newly saved bridge route,
or a late old command replacing the newer vector. The Actor processes those enqueued commands
in order; actual dials retain all current membership/descriptor/endpoint checks. Cold Noise
acceptance establishes route use, not application catch-up or an authenticated chat exchange.
Current validation/failure boundaries are in HANDOVER.

A genuinely new bound member endpoint requests one coalesced reconciliation pass for documents
already open at authentication. This is independent of the restore's first-source latch: its
connection may have arrived before it was authorized as a source. The async owner drains that
obligation through the existing rotating bounded queue. Scheduling and selection recheck current
membership/connectivity; the flag itself grants no route or dial authority. Repeated proofs of
the same binding create no new pass, and proofs before any document opens create no future wake.
The 30-second owned fallback, original response waits, source cooldowns and cursors remain intact.

Serving a current authenticated `KIND_CATCHUP_SINCE` request can also expose a reverse gap: its
bounded frontier names changes this already-open document does not hold. One best-effort reverse
read is admitted per document/full member per30seconds without verified progress, under a256-entry
table. A fully accepted signed incremental response importing new original operations re-arms only
that same document/authenticated responder. This lets successive bubble acquisitions reopen a
completed search without waiting for a timer. Empty/duplicate/cursor-only replies, local edits,
other-source imports and rejected tails cannot refill that allowance. Known ancestors cause no wake; unknown hashes are hints, never evidence that valid operations exist. An unexpired
full table refuses hints while normal serving continues. A full recovery queue likewise retains
existing work and falls back to periodic reconciliation; prompt saturated admission is not claimed.
Only that requester's previous completeness answer is forgotten. A pending older response retains
a dirty-completeness bit, including through legacy Full fallback, so an old empty answer cannot
close the newer obligation. Membership, current epoch and actual connectivity are rechecked;
responses still pass the existing request binding, encryption and original signed-operation checks.


A newly verified live or catch-up operation can queue its bounded exact author/document/change
receipt. `queue_automatic_notifications` admits receipts and repair forwards into the existing
bounded detached pool; it never waits for a local notification ACK before polling inbound work.
Their persistent class turn changes only after successful admission, with at most four admissions
per owner turn. Busy passes preserve the class owed capacity and the original outbox intents.
This prevents continuous receipt traffic taking every newly released slot before repair forwards.

The notification captures the current signed descriptor, roster/path evidence, original connection
lease and deadline. The same Flight stays charged through actual lower retirement, including after
outer cancellation. Queue admission and local driver ACK create no remote delivery evidence. Only
an actual authenticated receipt matching a bounded recent target can change that evidence. These
best-effort notifications add no dial authority and promise no delivery under unavailable paths.

`RecoveryProgress` reports the retained catch-up kind, first-polled wait age and configured wait
limit. Reading these observations starts no work and cannot renew a wait. They distinguish an
unstarted preparation from an overdue unpolled response, without claiming remote wire receipt.
The six-client fixture independently bounds history, sealed-store, recovery and route observations;
a store timeout no longer hides an otherwise responsive actor.

## 1. Layer map

| Layer | Crate / file | Owns |
|---|---|---|
| Product | `crates/catcoms-app` | chat semantics: message ids, timestamps, ordering, delivery display |
| Sync | `crates/catcoms-sync` | topics, gossip, request/response, catch-up scheduling, membership |
| Replication | `crates/catcoms-replication` | the CRDT document, the signed op log, seal/open, catch-up bundles |
| Crypto / MLS | `crates/catcoms-crypto`, `crates/catcoms-mls` | device identity, group epochs, channel key derivation |
| Transport | `crates/catcoms-rt`, `crates/catcoms-net` | `MeshTransport`: pub/sub plus addressed request/response |

There is no server and no broker. A chat channel is one `EncryptedDoc`: an Automerge document plus
an append-only `Vec<SignedOp>` of the inner-signed changes that built it
([doc.rs:45-71](../crates/catcoms-replication/src/doc.rs#L45-L71)).

---

## 2. Sending a message

### Current desktop send transaction (29 October)

The desktop `send_message` command uses
[`durable_chat::send`](../apps/desktop/src-tauri/src/durable_chat.rs), not the ordinary
`Server::send_reply`/`post` path traced below. The UI saves a sealed pending request with one
stable retry token before dispatch. The actor prepares the original signed operation outside
exportable history, then the native caller obtains the exact server incarnation, persistence
serializer, UI-session and mounted-store custody. The
[`durable chat transaction`](../crates/catcoms-app/src/durable_chat.rs) saves the complete
candidate snapshot before installing the history or publishing that operation.

Successful desktop acceptance therefore means a covering encrypted local save completed.
A failed save leaves the preparation unaccepted and unexportable; an ambiguous/lost reply must
retry the SAME token and request. The saved retry receipt and publication obligation recover
the original operation across restart. Publication may retry those original bytes; it must not
author a replacement message. A post-rename storage failure can be ambiguous, so it is never
evidence that the original operation does not exist.

Received operations still use the background snapshot path in section 3. Their receipt or
visibility alone is not proof of a completed local save.

The desktop's durable caller-intent path also covers text edits and deletions. It prepares one exact
signed operation outside the exportable graph, then crosses the encrypted server snapshot barrier
before acceptance/publication. Identical-text edits save a no-op frontier receipt; exact-token Stop
saves a negative terminal and never removes saved history. Post-rename uncertainty blocks ordinary
snapshots until the original operation/terminal is repaired additively with latest received history.
The ordinary persistence worker owns this repair while UI is locked. The low-level trace below still
describes the non-durable compatibility APIs; it is not the desktop acceptance contract. R6 remains.

### Ordinary product/sync post path

1. **Product builds the row.** [`Server::send_reply`](../crates/catcoms-app/src/lib.rs#L3993)
   mints a random message id, takes this device's fingerprint, and stamps a timestamp from
   [`next_message_ts`](../crates/catcoms-app/src/lib.rs#L3983). That stamp is
   `max(now, newest_seen + 1)`, capped at `now + CLOCK_SKEW_GRACE_MS`: a bounded Lamport-style step
   over the wall clock, so a device with a slow clock cannot post into the past and a device with a
   wild clock cannot drag the group's timeline forward permanently.

2. **Sync accepts the edit.** [`ChannelSync::post`](../crates/catcoms-sync/src/lib.rs)
   requires the document to be open, then calls
   [`EncryptedDoc::edit_tracked`](../crates/catcoms-replication/src/doc.rs).

3. **Replication signs and seals.** `edit_tracked` applies the Automerge edit, commits, takes the
   last local change, wraps its raw bytes in a `SignedOp` signed by the author's Ed25519 device key
   over `(doc_type, doc_id, author_pubkey, delta)`
   ([op.rs:166-186](../crates/catcoms-replication/src/op.rs#L166-L186)), then seals that under the
   current epoch's channel key with size quantization
   ([op.rs:339](../crates/catcoms-replication/src/op.rs#L339)). The op is recorded in the local log
   before anything is sent.

4. **Sync publishes.** `post` publishes the sealed bytes on the document's gossip topic for the
   **current routing label**. A publish failure is deliberately *not* an error: the op already
   exists in the document and the log, so it is queued in the bounded outbox for the next tick and
   is recoverable through ordinary catch-up regardless.

5. **Product tracks it.** [`track_delivery_target`](../crates/catcoms-sync/src/lib.rs) plus a
   bounded per-channel ring of `(message id, change hash)` so the UI can later ask who holds it.

**For ordinary `post`, the acceptance point is the local edit, not the broadcast.** This is stated explicitly in
`post`'s own comment, immediately above its signature. Everything that can
legitimately refuse a write (unopened document, missing routing secret, seal or Automerge failure)
happens before the op exists; past that the operation is accepted in memory and servable.
The later background snapshot is a separate durability boundary. This is not the current desktop
new-message acceptance contract described above. A later save or UI-refresh failure must not
invite authoring the same operation again.

**Transport retries and a new authored action are different.** Outbox and durable-publication
retries retain the original signed operation. The desktop additionally uses its persisted
token-to-request binding to prevent an uncertain caller retry from creating another message.

The desktop's durable caller-intent path separately retains a sealed retry identity when a
native response is uncertain. Its vault-wide **Settings > Pending messages** manager can
recover text to a saved draft or explicitly stop future retries, even when the original
conversation is gone. A resolution releases pending capacity only after its replacement
continuity record saves. It never retracts an accepted message or publishes a replacement;
legacy and uncertain outcomes carry a duplicate warning. See
[the pending-intent contract](communication-recovery/PENDING-RETRY.md) for the dispatch
barrier, bounded recovery storage and session/race checks.

---

## 3. Receiving live (gossip)

The networking driver queues application delivery without awaiting its bounded application sink
inside the swarm handler. Responses, connection retirement and local command acknowledgements
therefore continue during application congestion. If gossip cannot be retained, or its original
carrier connection retires while it waits, a coalesced `RecoveryNeeded` event schedules commit
catch-up and document reconciliation. It is a local loss signal, not authenticated evidence of
a particular sender, membership change or missing epoch. Payload, lifecycle and recovery delivery
rotate fairly; ordinary signed/MLS checks below still decide what may be applied.

[`on_gossip`](../crates/catcoms-sync/src/lib.rs) decodes the `SealedOp` and then:

- **Document not open locally: dropped.** A node only ingests (and therefore only later relays)
  documents it has opened. See section 8, H2.
- **`sealed.epoch == current`** ->
  [`ingest_current`](../crates/catcoms-sync/src/lib.rs): decrypt with the current channel
  key, verify the inner signature, apply, and queue a delivery receipt.
- **`sealed.epoch < current`** ->
  [`ingest_past`](../crates/catcoms-sync/src/lib.rs): use a retained past-epoch key if the
  epoch is still inside the window (`max_past_epochs`, default 8); otherwise **enqueue a document
  catch-up** rather than dropping the message silently.
- **`sealed.epoch > current`** ->
  [`ingest_future`](../crates/catcoms-sync/src/lib.rs): this node is behind on membership
  commits. It chases the commits *and* the document, and deliberately does not ask the peer whose
  op revealed the gap to fill it.

All three converge on
[`apply_signed_tracked`](../crates/catcoms-replication/src/doc.rs), which:

- drops duplicates by op content hash (`self.applied`),
- verifies the author signature and that the pubkey content-addresses the claimed device,
- calls `load_incremental`, so **a change whose dependencies have not arrived yet is buffered by
  Automerge rather than rejected**,
- and pushes the op into `self.log` regardless of who authored it.

That last point is the property the whole micelle story rests on. See section 4.

Received history also needs a local snapshot before it survives a restart. At each actor owner
turn, an independent `SnapshotVersions` tracker compares the current open-document identities and
operation counts plus the MLS epoch. It emits native-only `SnapshotNeeded` even when a valid
signed operation leaves displayed rows unchanged or membership changes leave the same roster
count. The tracker replaces its map, costs O(open documents), and does not serialize message bodies.

The native event consumer marks the exact server incarnation dirty before the UI lock gate and
wakes a separate, coalescing persistence worker. That worker requests an initial save and batches
later wakes in fixed 250-ms windows using existing snapshot tickets and the shared per-server
write lock. The durable desktop send transaction uses that lock directly, without a snapshot ticket.
It can write to the mounted encrypted store while the UI is locked. Failures stay dirty for a
later wake or discovery retry. The consumer never waits on the actor for snapshot I/O, avoiding a
cycle with the actor's bounded event channel. A marker is not a completed-save acknowledgement;
received work can still be lost if the actor or process stops before a covering write completes.

---

## 4. Receiving after a gap: the anti-entropy path

This is the path that matters for micelles. Gossip only carries live edits; it replays nothing.

Quiet connected discovery first requests missed MLS commits at its current epoch using the
existing kind2 exchange. This exposes a lost removal broadcast before future chat is required to
reveal the gap. Preparation and detached waiting use the same bounded maintenance scheduler as
PEX/finalization; only the originating Root validates and applies the signed reply. Process
admission preserves one FIFO turn per Actor across cancelled select observations;
queued work holds no signed context and samples it only after an actual grant. Empty/failed
probes continue ordinary discovery. Applied epochs publish member and role updates even when
remove+add leaves the count unchanged, and request ordinary sealed snapshot persistence. A
1024-record work cap is separate from the released 16 MiB byte cap; default logs hold 256.

### 4.1 The requester states what it holds

[`sync_frontier(max)`](../crates/catcoms-replication/src/doc.rs) returns the Automerge heads
**plus the immediate parents of those heads**, deduplicated, capped at
`MAX_CATCHUP_SINCE_HEADS` (512).

Order is **not** meaningful. `sync_frontier`'s own doc comment still claims the truncated list is
"newest first"; `AutoCommit::get_heads` sorts by hash, so which heads survive truncation is
arbitrary. That is harmless now (see section 8, P1: truncation can no longer strand anyone), and
correcting the comment is item 5 of section 11.

The parents matter for exactly the micelle case: a member that wrote while isolated has a head
nobody else has ever seen, and a peer that cannot resolve a hash cannot subtract anything behind
it. Naming the parents gives the serving peer a hash it does know.

### 4.2 The serving peer computes the difference

[`serve_catchup_since`](../crates/catcoms-sync/src/lib.rs) authenticates the requester as a
current member, then:

- If it does not hold the document at all, it answers `CATCHUP_SINCE_ABSENT`. This is
  deliberately distinct from "you have everything I have", because those mean opposite things.
- Otherwise a cursor-capable request calls
  [`export_catchup_page`](../crates/catcoms-replication/src/doc.rs). Older requests use
  `export_legacy_catchup_page`, preserving their unbounded ancestry walk because they have no
  continuation for a bounded scan that found only duplicates.

`export_catchup_page(&have_heads, from, budget, ..)` resolves named heads against its own canonical
graph. Locally derived ancestor certificates let it skip exact ranges of **the local signed-op
log from position `from`** without inspecting each operation. A recent head on a long linear
history certifies its whole prefix even after older certificates have been evicted. An incomplete
certificate falls back to a conservative bounded dependency walk. Unknown heads exclude nothing.
Each page charges at most 2,048 hash/edge/range steps and inspects at most 256 uncertified log
positions, sealing missing operations until `budget` bytes are spent. It returns the operations
and the next position, or `None` when the log ran out. The
[cache and fallback limits](communication-recovery/PAGING.md) do not promise optimal transfer
cost for every fragmented DAG or an evicted old head.

Resuming by position is the whole point of the paged form. `export_catchup_since` recomputes the
entire difference on every call, so a caller that can only send a prefix of it sends the *same*
prefix every time; see section 8, P1 for the starvation that produced.

**The log is walked whole, across pages. Authorship is irrelevant.** A node serves ops authored by
members it has never met, on the strength of holding them. A head the server has never seen
excludes nothing and is simply ignored. This is what makes the protocol epidemic rather than
origin-only: B can hand C messages written by A, and C can then hand them to E, whether or not A
is alive, reachable, or still a member.

The answer's marker depends on both the walk and what the requester can parse:

- nothing left to serve -> `CATCHUP_SINCE_UNDERSTOOD`;
- more to serve **and the request carried the (optional, trailing) cursor field** ->
  `CATCHUP_SINCE_PAGE`, with a 20-byte cursor in front of the bundle;
- more to serve and the request carried no cursor field at all, i.e. a build that predates paging
  -> `CATCHUP_SINCE_MORE`, exactly the frame it has always received.

The cursor is `provider(16) ‖ position(4)`, where `provider` is the serving node's per-runtime id.
A position means something only against the log that issued it, so a cursor replayed to the wrong
peer, or to the same peer after a restart, is recognised as foreign and the walk restarts from
zero rather than skipping history.

The answer is signed and bound to the exact request (requester pubkey, timestamp, nonce, epoch,
peer id), so a relay cannot forge or replay one.

### 4.3 The requester applies and decides whether it is done

[`request_catchup_since`](../crates/catcoms-sync/src/lib.rs) checks the responder is a
current member, verifies the request-bound signature, and then reads a five-state vocabulary:

| Answer | Meaning | Effect |
|---|---|---|
| `1` `UNDERSTOOD` | "you now have everything I have" | may complete the sweep (see below) |
| `2` `MORE` | "I withheld some; ask again" | remembered as a continuation, TTL 600s |
| `3` `ABSENT` | "I am not in this document" | this source set aside; the gap is untouched |
| `4` `PAGE` | "here is a page, resume at this cursor" | cursor stored per `(doc, peer)`; ask again |
| unknown marker | a newer build | fall back to whole-history catch-up |

`PAGE` and `MORE` are the same claim ("I withheld some") in two dialects, and which one arrives is
decided by this node's own request rather than by the peer: a request carrying the cursor field
gets `PAGE`, a request without it gets `MORE`. Either one, when the round actually applied
something, clears the stall, is remembered as a continuation, and restarts the sweep.

They differ in how a round that applied *nothing* is judged:

- a non-empty `PAGE` whose cursor advanced is real work and is **not** counted against the source.
  It is a page of ops this node already holds but could not name, which is exactly what a frontier
  wider than its cap produces; the walk is consuming the peer's log and will reach the end of it. It
  is deliberately not treated as a continuation claim either, because the peer chooses its own
  positions.
- a bounded scan can legitimately return an empty advancing `PAGE`. The requester grants at most
  eight such pages per document/provider before counting them against the existing non-progress
  bound. Repeating a position or rotating provider stamps does not replenish that grace. This
  bounds a peer's invented progress while allowing conservative scans to cross duplicate regions.
- a `MORE` that applies nothing always counts, because that path recomputes from the frontier and
  can therefore repeat identically forever. That is the shape the non-progress bound exists for.

The unknown-marker row is genuinely for a *future* marker. It is not the row `PAGE` falls into.

Completion is **not** one peer's word. `note_source_checked` /
[`unchecked_source_exists`](../crates/catcoms-sync/src/lib.rs) keep a per-document set of
sources that have answered *at the current document version* (version = op count). A document is
only declared converged when every **connected, both-ends-bound proven member** has said
"you have everything I have" at that version. Any op that actually lands resets the sweep, because
every earlier answer described a state this node has now passed.

Abuse bounds: a peer claiming `MORE` while moving the frontier nowhere is tolerated for
`MAX_NONPROGRESSING_CATCHUP_ROUNDS` (8) rounds and then deprioritised; a source that fails a
document is cooled for at least 30s for that document only (opposite request directions use
30s/31s to break simultaneous timeout retries); a `MORE` claim can only be discharged by its
claimant or by real progress, so one member cannot end another's continuation by answering.

### 4.4 What triggers a sweep

- **A proven member connects.**
  [`sweep_docs_on_reconnect`](../crates/catcoms-sync/src/lib.rs) queues a catch-up for
  **every open document**. The membership gate here is load-bearing and was added because sweeping
  on any connection aimed catch-up at mid-join peers and deadlocked real joins.
- **A restored node proves its first member.** A node restored from disk has an empty proven-peer
  set and so cannot sweep on its first reconnect; `first_proof_sweep_owed` runs the sweep at the
  moment a member is first proven instead.
- **A gap is observed live.** Evicted past epoch, or a future-epoch op.
- **A channel is discovered.** The actor opens newly listed channels and immediately catches them
  up ([actor.rs:5056-5070](../crates/catcoms-app/src/actor.rs#L5056-L5070)).
- **The UI opens a channel.** `request_catchup_best`, which queues on failure rather than
  giving the channel one chance.
- **The owner reaches its quiet reconciliation deadline.** A current local member with at least
  one actual connected, both-ends-bound member source arms a thirty-second wake through its
  injected monotonic Clock. It survives cancelled owner polls and cannot be renewed by UI reads.
  The deadline gets one bounded local turn even while inbound events remain ready, then ordinary
  event/response fairness continues. Removal, loss of eligible sources or clock-domain exhaustion
  disables that wake; it grants no dial or membership authority.
- **The discovery cadence or successful unlock wakes the actor.** `schedule_reconciliation`
  revisits completed exchanges with current connected members. A neighbor may have acquired
  older history from another member while our local document and their socket stayed unchanged.
  The sweep rotates through open documents within the existing queue limit and preserves active
  transfers and source cooldowns. Cooling queued work can also wake on the injected clock;
  another live message is not required to resume it. A full queue can park one inactive open-document
  task to give the next document a bounded turn; its source cursors, continuation claims and
  cooldowns remain retained. Opposite peer-order directions use 30- and 31-second minimum
  retry delays to break simultaneous reciprocal timeout cycles. The source picker's live tier
  also checks a current transport snapshot so a delayed disconnect event cannot make a departed
  source outrank a live alternative. The owner retains one original request/nonce/response wait
  across cancelled polls and polls incoming events alongside it, so a suspended outbound catch-up
  does not prevent answering another member's request.

### 4.5 Coverage

At startup the actor opens the shared channel index and then **every channel listed in it**
([actor.rs:3427-3438](../crates/catcoms-app/src/actor.rs#L3427-L3438)), so relaying is not gated on
a user visiting a channel.

---

## 5. The micelle scenarios, traced

| Scenario | What happens | Verdict |
|---|---|---|
| A+B talk, C+D talk separately | Two concurrent Automerge branches of the same document | Both valid |
| B later meets C | Both call `sync_frontier`, both page `export_catchup_page` over their **whole** log | Exchanged, including A's and D's ops |
| B then disappears | C already pushed A's and B's ops into its own `log` on import | C can still propagate them |
| D meets E | Same mechanism, one hop further out | Transitive |
| Partitions reconnect repeatedly | `applied` content-hash set plus Automerge change-hash dedup | Idempotent |
| Both sides wrote concurrently | Automerge merge; no snapshot replaces a branch | Concurrent heads preserved |
| Original sender never returns | Authorship is carried in the op, not in the connection | Ops keep flowing |
| Peers connect only briefly | The catch-up task outlives the attempt and is requeued on failure | Resumes |
| Clocks disagree | Timestamps affect **display order only**, never which ops survive | Safe for convergence |
| Membership or keys change during the partition | Current-key resealing/retained history tested across ten Adds and author removal; see the 20 October trace | Broad automatic network acceptance remains incomplete |

The three-micelle case (B and C meet, then C and E meet, B and E never meet, several original
authors gone) follows from the same property: every node's log is the union of what it has ever
accepted, and every node serves that union.

### 5.1 A product consequence worth stating explicitly

Chat rows are sorted **stably by timestamp**, not by the merge's list order
([lib.rs:631-649](../crates/catcoms-app/src/lib.rs#L631-L649)). That was a deliberate fix: a member
that is behind appends after the last row *it* knows about, so on merge a Saturday burst could sit
above Wednesday.

The consequence for micelles is that healed history **interleaves into the past**. When B and C
reconnect after three days apart, C does not get a block of new messages at the bottom; it gets
B's messages inserted where they were written. The unread boundary, day dividers, paged reads and
the "latest own message" delivery anchor all take their meaning from this order. This is correct
and deterministic, and it is also the thing a user is most likely to find surprising after a long
split.

---

## 6. What "delivered" means here

Two independent kinds of positive evidence, both within the current roster:

- an authenticated `KIND_DELIVERY_RECEIPT` naming the exact change hash, queued by a recipient
  when it applies an op ([sync/lib.rs:8077](../crates/catcoms-sync/src/lib.rs#L8077)); and
- a causally descending change, computed in one DAG pass by
  [`holders_of`](../crates/catcoms-replication/src/doc.rs), where attribution comes from the
  **signed** op envelope, not the Automerge actor id.

These are historical receipt confirmations, not a receiver disk-flush acknowledgement.
An authenticated receipt is the member's self-report, not independent proof of current storage.
The recipient can queue its receipt before the background covering snapshot finishes; an abrupt
receiver crash can lose that tail. Neither evidence type proves durable custody on another device.

The UI verdict function [`deliveryVerdict`](../apps/desktop/src/delivery.ts#L59) maps evidence to
`pending | waiting | partial | everyone | queued`, or to silence. It refuses to invent a negative:
a red state requires a measurement that the message cannot leave at all
(`anyPeer === false`), and evidence of arrival is never overridden by a later reading of the
network.

Note what this is not. It is not a claim about members who are not currently reachable, and counts
can legitimately fall when the roster changes.

---

## 7. What the existing tests actually prove

Proven today:

- incremental catch-up sends exactly the difference, an unseen head excludes nothing, and a member
  holding nothing is told everything
  ([doc.rs:1242-1313](../crates/catcoms-replication/src/doc.rs#L1242-L1313));
- a history larger than one response converges over several bounded rounds, and a single operation
  larger than one chunk is still served
  ([sync/lib.rs:16869](../crates/catcoms-sync/src/lib.rs#L16869),
  [:16967](../crates/catcoms-sync/src/lib.rs#L16967));
- a peer without the document cannot close a gap another peer proved
  ([sync/lib.rs:17791](../crates/catcoms-sync/src/lib.rs#L17791));
- a reconnect forgets what that source said before it left
  ([sync/lib.rs:18379](../crates/catcoms-sync/src/lib.rs#L18379));
- a quiet recipient queues a receipt for an op learned through catch-up
  ([sync/lib.rs:18951](../crates/catcoms-sync/src/lib.rs#L18951));
- an unproven peer connecting does not trigger the reconnect sweep
  ([sync/lib.rs:16448](../crates/catcoms-sync/src/lib.rs#L16448));
- ops sealed just before an epoch advance still open; past the window they fall back to catch-up
  ([tests/sync.rs:520](../crates/catcoms-sync/tests/sync.rs#L520),
  [:583](../crates/catcoms-sync/tests/sync.rs#L583));
- fork resolution: concurrent removes resolve to one winner, three-way forks collapse, a
  non-committing member converges on the winner
  ([tests/sync.rs:824-1065](../crates/catcoms-sync/tests/sync.rs#L824-L1065)).

**Added since this document was first written** (each verified by breaking the invariant it
guards, not merely by passing):

- **Third-party transitive relay, end to end**, and the **chained multi-micelle heal**:
  `three_micelles_heal_in_a_chain_and_converge_without_their_authors` in
  `crates/catcoms-sync/tests/sync.rs`. Asserts the intermediate state before the authors die, which
  is what makes the relay chain unambiguous. Breaking it: an author filter on the export the
  serving path runs (`export_catchup_page`) fails the first heal, 1 op instead of 2.
- **A frontier wider than its cap**: two tests in `crates/catcoms-replication/src/doc.rs`. See
  section 8, P1, which is now confirmed rather than suspected.
- **Divergent clocks across a heal**:
  `divergent_clocks_converge_and_cannot_park_the_read_boundary` in `crates/catcoms-app`.

**Still not covered by any test:**

1. **The broader automatic network heal across a partition-local membership change.** The new
   ten-epoch replication test covers unchanged signatures, retained branches, removal and restart
   with explicitly delivered commits/history; it does not establish the automatic scheduler path.
   See section 8, P2 and the dated acceptance ledger for scenario-specific network evidence.
2. **Epidemic relay for the P1 document family**, which section 8 records as a deliberate scope
   limit rather than a defect. A test would pin the limit, not close it.
3. **The remaining presentation surfaces downstream of the timestamp sort**: day dividers,
   scroll-to-bottom, notification previews, conversation-list ordering.
4. **Recovery from a stranded membership chain.** The state is now detectable (section 8, P0) and
   nothing acts on it: there is no UI for it and no repair path.

---

## 8. Open questions and hazards, ranked

Ranking agreed after review. The data plane is not the risk; the remaining uncertainty is in the
control plane and in how two independently reasonable bounds compose.

| Priority | Concern | Assessment |
|---|---|---|
| P0 | Stale member stranded past the commit window, **silently** | **Now typed and reported**; recovery itself still manual |
| P1 | >64 frontier heads vs the 8 non-progress rounds | **Fixed**: cap raised, and catch-up pages by position |
| P1 | Epidemic relay does not extend to the P1 document family | A real limit on the micelle guarantee |
| P2 | Membership change inside a partition | Control-plane semantics not established |
| P3 | Timestamp ordering after a heal | Data converges; UI integrity is the exposure |
| P3 | "Converged" means "with everyone reachable" | Correct semantics; dangerous only if overinterpreted |
| P4 | Buffered-but-not-in-`heads()` | Regression coverage, not present evidence of a defect |

### P0. Long-partition routing recovery (was H1). Mechanism works; the failure is now reportable.

The feared liveness failure **does not occur in the ordinary case**, and the design anticipated it
explicitly:

- [`maybe_probe_for_missed_commits`](../crates/catcoms-sync/src/lib.rs) fires on every
  `PeerConnected` for any non-committer, enqueuing a commit catch-up from this node's own epoch.
  Its own comment states the reason: rotation made topics label-specific, so a member that has
  fallen behind no longer receives the live topic and would have no reactive trigger, and commit
  catch-up is point-to-point so it "recovers us regardless of how far behind we are".
- [`authenticate_request`](../crates/catcoms-sync/src/lib.rs) checks roster membership,
  wall-clock freshness and the signature. It binds `req_epoch` into the transcript but **never
  compares it against the server's current epoch**. A stale-but-still-rostered member is therefore
  not locked out of the control plane by its staleness.

So Alice at label `L` with the group at `L+3` heals as follows: connect to any current member,
request commit catch-up point-to-point (topic-independent), apply the commits in order,
`rotate_routing_secret` bumps her label once per removal commit, `needs_resync` resubscribes her to
the current topics, and the ordinary document sweep then runs.

**The residual is narrower than feared and entirely undiagnosed.** Two bounds define a dead zone:

- serving side, [`SyncConfig::max_commit_log`](../crates/catcoms-sync/src/lib.rs) = 256.
  `serve_commit_catchup` filters `commit_epoch >= from_epoch`; if the requester's epoch predates
  the oldest retained record, everything served starts *above* it.
- receiving side, [`SyncConfig::max_commit_gap`](../crates/catcoms-sync/src/lib.rs) = 1024.
  `buffer_future_commit` drops any record further ahead than that before it is buffered.

Which gives two distinct stranded states:

| Gap behind | What happens | Evidence produced |
|---|---|---|
| <= 256 | Heals normally, unless a missed Add's KeyPackage has expired since (below) | ordinary debug logs |
| 257 to 1024 | Records buffer, `drain_pending_commits` cannot chain them | one `tracing::warn!` |
| > 1024 | Records dropped before buffering; `pending_commits` stays empty | **nothing at all** |

A third way to be stuck inside 256 (26 October, `docs/design-mls-leaf-lifetime.md` section 6):
openmls re-checks an added KeyPackage's lifetime against the wall clock when the Add is processed,
so a member offline for longer than that KeyPackage's remaining lifetime (at least 30 days since
admission enforces a floor; about 84 for honest joiners) cannot apply the Add however close the
gap is. Catch-up then reports it wrongly: as `Stranded` with a `MembershipChainGap` if later records
followed in the same answer, or as `Verified { applied: 0 }` if the Add was the newest. A typed
outcome for "offered at my epoch, refused" is a follow-up.

That warn said "a full rejoin/snapshot is needed" and was the only occurrence of the condition
anywhere: not a typed state, not a `SyncStats` counter, not an event, not in diagnostics, not in the
UI. And in the `> 1024` band it did not fire at all, because its guard required a non-empty
`pending_commits`. The two bands are easy to conflate and the easier one to construct is the one
that proves less; a test for either is not a test for the other.

Worse, both stranded states returned `CommitCatchupOutcome::Verified { applied: 0 }`, which the
drain read as `closed` when nothing was buffered. That is byte-for-byte the same conclusion as an
honest "you are already up to date". The `Empty` variant already carried a doc comment flagging
exactly this class of conflation; this was a second instance of it, one level up.

So the accurate statement of the risk was not "she can never reach the data plane". It was: **when
she genuinely is stranded, nothing in the system knows.** The node showed as connected, in the
roster, apparently syncing, and would never converge.

**What the fix changed.** That state is now named rather than inferred from an absence:

- `CommitCatchupOutcome::Stranded { lowest_available }` is returned when a source's bundle still
  begins above this node's epoch after draining. The lowest offered epoch is taken from the records
  as they arrive rather than from `pending_commits` afterwards, which is what covers the
  `> max_commit_gap` band that previously produced no evidence at all.
- `MembershipChainGap` records it with the epoch it was observed at, reachable through
  `ChannelSync::membership_chain_gap()`. It is discarded on read once the epoch moves, so a repair
  through any route retires it without that route needing to know this state exists. Repeated
  observations keep the *best* offer, because a shorter gap is a better chance of repair and two
  peers with different retention are telling this node how far back it would have to be repaired.
  `SyncStats::commit_chain_gaps_observed` counts it once per epoch stuck at.
- The drain no longer reads it as a completed exchange. That was the half with a cost rather than a
  missing signal: the task retired itself, the source was left unmarked, and nobody else was asked,
  when a member with a longer log might have been one drain away.

**Still open, deliberately.** This is detectability only. No recovery is attempted, nothing is
surfaced in the desktop UI yet, and a gap is evidence from the sources actually reached rather than
a claim about the group. Deciding what recovery to offer (and whether a rejoin can be made safe) is
separate work.

### P1. Frontier truncation composing with the non-progress bound (was H4). FIXED.

Two tests in `crates/catcoms-replication/src/doc.rs` established this, and it has since been fixed
in two moves: the cap was raised to 512 heads, and `KIND_CATCHUP_SINCE` gained a paging cursor. The
diagnosis below is kept because it is what the regression tests assert against; see the end of this
section for what the fix changed.

The composition was real, and the consequence was worse than a deprioritised source: above one
chunk it starved the requester.

```
frontier capped at 64 hashes
        v
requester cannot fully describe what it holds        [proven: 80 heads, 64 nameable]
        v
serving peer legitimately resends the unnamed branches   [proven: 16 ops, all duplicates]
        v
dedup drops them: zero newly applied, frontier unmoved    [proven: the next round is identical]
        v
the peer walks its own log in order, so the operation the
requester actually needs sits BEHIND that duplicate block  [proven: it is last of 17]
        v
a size-capped answer is a prefix of the duplicates, forever
```

The measured cost is exact: with the cap in place the answer is 17 operations, 16 of them
duplicates; with the cap removed it is 1, which is precisely what was needed. The duplicate block
grows with the number of concurrent writers while the useful payload stays at one operation.

**The boundary matters.** Below `MAX_CATCHUP_CHUNK` the server answers `CATCHUP_SINCE_UNDERSTOOD`,
whose handler calls `clear_catchup_stall` *before* anything else, so the non-progress counter never
increments and small histories are unaffected. The counter only advances on the
`CATCHUP_SINCE_MORE` path. The hazard therefore needs a duplicate block larger than one chunk,
which needs enough concurrent writers that the cap bites and enough content behind the unnamed
heads to fill 256 KiB. Rare, but it is a livelock rather than an inefficiency: every source holding
the same history answers the same way, so no other peer rescues it.

**What the fix changed.**

- `MAX_CATCHUP_SINCE_HEADS` is 512, not 64. The cost this bound was thought to protect turned out
  not to be there: the subtraction walk visits each change once, so it is `O(document)` from any
  number of heads, and 512 hashes frame to about 18 KiB against a 64 KiB request bound. This does
  not remove the failure mode, it moves the threshold past any realistic group.
- `KIND_CATCHUP_SINCE` carries an optional continuation, and a truncated answer comes back as
  `CATCHUP_SINCE_PAGE` with a 20-byte cursor naming where in the serving peer's log to resume.
  `EncryptedDoc::export_catchup_page` walks from that position, so duplicates are consumed rather
  than re-offered and every exchange is progress at any frontier width. That is the actual fix.
- The cursor is stamped with a per-runtime provider id. A position means something only against the
  log that issued it, so one replayed to the wrong peer (or to the same peer after a restart) is
  recognised as foreign and the walk starts again rather than skipping history. Removing that check
  makes a foreign cursor skip 14 operations in the regression test.
- A round that applies nothing but advances the walk no longer counts against the source. A round
  that repeats with no way to advance still does, because that is the shape the bound is for.

Both halves are additive on the wire. A build that predates paging sends no continuation field, and
that frame decodes and is answered exactly as before; it is never sent a `CATCHUP_SINCE_PAGE`,
because only a request carrying the field gets one.

### P1. Epidemic relay does not extend to the P1 document family (was H2). Traced; scope confirmed.

For the **v1 document types the epidemic claim holds broadly**. The actor opens, at startup:
ChannelIndex, every listed Channel, Profile, Livery, Badges, Devices, FileIndex, Status, Calendar,
Wiki, MemberRoles and Moderation ([actor.rs:3427-3505](../crates/catcoms-app/src/actor.rs#L3427-L3505)).
DMs are not a separate stack at all: a DM is a two-person server
([design-dms-friends.md](design-dms-friends.md)), so it runs the same actor startup and inherits
the same coverage.

The genuine gap is the **epoch-managed P1 types**: `StudioIndex`, `StudioObject`, `PostReplies`,
`DocRegistry`. These never enter the legacy `docs` map, and
[`apply_signed_tracked`](../crates/catcoms-replication/src/doc.rs) refuses them outright with
`EpochScope`. They replicate through a different protocol (kinds 20 to 25), whose carrier set is
deliberately bounded: at most 16 recent-target watches, installed only after successful explicit
Studio access, and explicitly volatile across restart (see ARCHITECTURE section 2).

So the precise limit on the micelle property is: **a bridge peer relays everything it holds for the
v1 document family, and relays a Studio object only if it happened to have opened it.** That is a
deliberate design choice, not a defect, but it means the sentence "B is the only surviving bridge,
so B preserves everything" is true for chat and false for Create-suite content. Worth deciding
whether that is the intended product promise.

### P2. Membership change inside a partition

If one micelle performs a removal while split, the two halves rotate labels independently and the
complete automatic control-plane heal is not established by the new replication test. That test
crosses a linear ten-Add chain, removes an author and preserves their original signed history
through current-key relay/restart, with explicit delivery. Independently conflicting membership
branches and the broader automatic network matrix remain separate acceptance work. P0 concerns
a member falling behind the available *linear* commit archive.

### P3. Ordering after a heal (was H5). Tested; better defended than expected.

Covered by `divergent_clocks_converge_and_cannot_park_the_read_boundary` in `catcoms-app`.
Convergence is clean, a year-ahead stamp cannot become the read ceiling, and the bounded Lamport
step in `next_message_ts` keeps one bad clock from dragging the group's timeline.

The one finding worth recording is a **cross-layer contract that was only implicit**. A message
that heals into the past arrives after the reader's mark was taken but sorts before it, and the
native cursor rule is positional (`index > cursor`), so `unread_summary` does not count it. What
reports it is [`lateArrivals`](../apps/desktop/src/unread.ts#L369) on the desktop, which exists for
exactly this and is covered by `apps/desktop/src/latepast.test.ts`. The division is deliberate and
load-bearing rather than decorative: without the frontend half, a healed arrival is silently
already-read. The native test now pins that, so the two halves cannot drift apart quietly.

Remaining, untested, and lower value: the other surfaces downstream of the sort (day dividers,
scroll-to-bottom, notification previews, conversation-list ordering).

### P3. "Converged" is scoped to reachable peers (was H3)

`unchecked_source_exists` counts only connected proven members. That is the right engineering
answer, since you cannot wait on the unreachable. Confirm nothing in the UI or in security-relevant
code presents it as a group-wide fact.

### P4. Buffered changes are held but invisible (was H6)

A change whose dependencies have not arrived is kept in the log and is re-servable, but does not
appear in `heads()`, so `doc_version` (op count) and the frontier disagree about it briefly. No
case found where this is wrong. Noted because it is the kind of invariant a later refactor breaks
quietly.

---

## 9. Corrections to earlier assumptions

Recorded because they were stated with more confidence than the code supports, and someone reading
old notes will otherwise re-derive them.

- **There is no `MeshEvent`, and no `prev_hash`, `ttl_ms` or `key_epoch` field.** Grep confirms
  none of these exist anywhere in the repo. There is no group-wide linear hash chain to fork:
  causality is Automerge's change DAG, and per-op authenticity is the inner Ed25519 signature.
  There is no TTL that can expire chat history out of the log.
- **`delivery.ts` is not a retry state machine.** It has no `sent`/`retrying`/`failed` states, no
  ten-minute cutoff, and no resend. It is a pure function from evidence to a display verdict
  ([delivery.ts:59](../apps/desktop/src/delivery.ts#L59)). The duplicate-message-after-retry
  hazard described in earlier notes is avoided by retrying the same original operation/token,
  rather than authoring a replacement message.
- **Delivery evidence is not a bare local-accept claim.** `post` returning success does mean only
  "accepted locally", and that is documented as intentional, but the UI does not render that as
  delivered: `waiting` is the state for "sent, no receipt confirmation yet", and `everyone`
  requires positive per-member evidence.

---

## 10. Next steps, in order

**Status: everything listed here is done.** What remains is in section 11.

### 10.1 The chained three-micelle test (DONE)

Home: `crates/catcoms-sync/tests/sync.rs` over the deterministic `MemNetwork`.

```
converge:   A B | C D | E F      (one group, all six at the same state)
partition:  [A B]  [C D]  [E F]

writes:     A -> a1      C -> g1      E -> e1
            B -> b1      D -> d1      F -> f1

assert intermediates BEFORE anyone dies:
            B holds a1
            C holds d1
            E holds f1

kill permanently: A, D, F

heal 1:     B <-> C      wait for convergence
assert:     B and C each hold exactly {a1, b1, g1, d1}

disconnect B  (B and E must never communicate)

heal 2:     C <-> E      wait for convergence
assert:     C and E each hold exactly {a1, b1, g1, d1, e1, f1}

reconnect:  B <- C -> E
assert:     identical Automerge head sets AND identical message id sets everywhere
```

The intermediate assertions are the point. Establishing that C held `a1` *before* B disappeared is
what makes E's later receipt of `a1` unambiguous evidence of the chain

```
A authored -> B relayed -> C stored third-party history -> B gone -> C re-relayed -> E received
```

rather than E having quietly obtained it from A or B. Without that assertion the test can pass for
the wrong reason.

**Second variant (DONE):** `a_heal_interrupted_midway_resumes_and_keeps_what_was_written_during_it`
breaks the link partway through a chunked exchange, has both sides write while unreachable, and
reconnects them on a hub neither has used, which also covers the paging cursor's deliberate
impermanence.

Worth recording what that test does *not* guard, because the first sabotage attempt failed to break
it: disabling deduplication changes nothing there. The resumed walk subtracts correctly and never
re-offers what the first round delivered, so there is nothing for deduplication to absorb. Its
operation-count assertion is about the log not growing past what was written. What it does catch is
a serving peer subtracting its own frontier instead of the requester's.

### 10.2 The frontier-vs-non-progress test (DONE, and it found something)

`a_frontier_wider_than_its_cap_makes_a_peer_resend_history_already_held` and
`a_truncated_frontier_puts_the_missing_operation_behind_a_wall_of_duplicates`, both in
`crates/catcoms-replication/src/doc.rs`.

The composition is real. It is also worse than "an honest source gets deprioritised": because the
serving peer walks its own log in order and the sync layer sends a size-capped prefix, the
operation the requester needs sits behind the duplicate block, so a chunk budget too small to
clear that block never delivers it at all. Section 8, P1 has the measured numbers and the boundary
condition that keeps small histories safe.

### 10.3 Type the stranded-member state (P0). DONE.

`CommitCatchupOutcome::Stranded`, `MembershipChainGap` and
`ChannelSync::membership_chain_gap()`. Section 8, P0 has the detail. Detectability only: no
recovery is attempted, and nothing is surfaced in the desktop UI yet.

One thing worth carrying forward from writing its tests. The first drain-path test used the band
where records buffer, and in that band `pending_commits` is non-empty, so the drain's completion
test already failed for an unrelated reason and sabotaging the new rule changed nothing. Only the
beyond-`max_commit_gap` band exercises it. A test for either of these two bands is not a test for
the other, and the one that is easier to construct is the one that proves less.

### 10.4 The clock-skew test (DONE)

`divergent_clocks_converge_and_cannot_park_the_read_boundary` in `crates/catcoms-app`. See section
8, P3 for the cross-layer contract it turned up.

### 10.5 Fix the frontier cap (DONE)

The chosen fix was the interim cap raise plus a paging cursor, and the shape of the cursor was not
invented for it: the registry page path (`KIND_REGISTRY_PAGE`) already solved the same problem, and
`RegistryPageRequest`'s own comment anticipated the wide-frontier case. `RegistryFrontier` clears a
frontier past its cap rather than truncating it, and `RegistryPageCursor` advances by position past
what it has already emitted. Section 8, P1 records what was ported and what was left behind.

Two of the four options considered are recorded as rejected, because the reasoning is worth
keeping:

- **Clear a wide frontier to empty instead of truncating it, on its own.** Sound in the registry,
  where a cursor exists, and strictly worse without one: with nothing subtracted and no way to
  resume, every round returns the oldest chunk of history forever.
- **Stop counting all-duplicate rounds as non-progress, on its own.** This was listed as an option
  in an earlier revision of this document and it is not one. It stops an honest source being
  deprioritised, but the requester still never receives the operation, so the starvation is
  untouched. It is now part of the fix rather than the whole of it.

One thing this did not fix. `sync_frontier`'s doc comment claims the truncated list is "newest
first, so a truncated list still describes the most useful part". `AutoCommit::get_heads` sorts by
hash (`automerge-0.10.0/src/automerge.rs:1280`), so which heads survive truncation is arbitrary.
Harmless now that truncation cannot strand anyone, but the comment still overstates what the order
gives you.

---

## 11. What is left

Nothing here is blocking, and none of it is a defect in the data plane. In rough order of value:

1. **Surface the stranded membership chain.** It is detectable and nothing looks at it: no UI, no
   diagnostics row, no repair path. The honest first step is showing the user "this server cannot
   catch up and needs to be rejoined", because the alternative is a client that looks healthy
   forever. Deciding whether an automatic rejoin can be made safe is the larger question behind it.
2. **Membership change inside a partition** (section 8, P2). The one remaining untraced area, and
   the only one that is a protocol question rather than a product one.
3. **Decide the P1 document family's relay promise** (section 8, P1). "B is the only surviving
   bridge, so B preserves everything" is true for chat and false for Create-suite content. That may
   be the right answer; it should be a decision rather than an accident.
4. **The presentation surfaces downstream of the timestamp sort**, which the clock-skew test
   deliberately stopped short of.
5. **Correct `sync_frontier`'s ordering comment**, per above.

### 11.1 Post-Gate-4 reuse and chat-hardening note

Music, shared drawing and other live creative tools should not invent a second group protocol.
They can reuse chat's MLS membership, signed transport envelopes, Automerge/gossip and paged
catch-up for small live collaboration events. Large mutable projects, rendered assets and durable
recovery should reuse Studio's bounded blobs, checkpoints, ownership/tenure rules and repair
machinery. In other words: chat supplies the live room; Studio supplies the durable project.

A higher-resolution Draw Together mode is therefore a format, chunking and resource-bound change,
not a reason to duplicate identity or networking. It still needs explicit pixel/blob ceilings,
bounded decode/render work and checkpoint/recovery tests before those larger limits are enabled.

That reuse does not mean chat already has Studio's semantic depth. Keep these post-Gate-4 items
explicit:

- `THREAT-MODEL.md` R6: a modified client can still forge displayed message authors or raw
  edit/delete/react/pin semantics because the signed delta is not yet bound to those meanings;
- membership changes made independently on both sides of a partition remain untraced (section 8,
  P2); and
- a stranded membership chain is detected but has no desktop surface or safe repair/rejoin flow.

These are later chat-hardening/product items. They are not retroactive Gate 4 blockers and should
not be folded into native Studio exposure merely to make this gate larger.
