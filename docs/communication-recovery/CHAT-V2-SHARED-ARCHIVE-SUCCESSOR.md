# Chat V2 shared history beyond the current archive limit

The native received archive currently accepts up to 2,048 selected records
and 256 MiB for its one mounted scope. It enumerates physical files to enforce both limits.
Its relay retains an in-memory list proportional to the archive and can copy
overlapping generations for different peers. Exact history also replays transitive dependencies
under the hot/ancestry limits. Raising the record limit alone would increase
memory and scan time while leaving those other limits in place.

The archive is additive. A received operation that passes the selected group,
channel, Admission, signature and dependency checks keeps its complete
original. Edits, Deletes and Join operations change the derived view. Their
individual signed records remain readable in the authorized audit. A
separate received review receipt can display an explicitly approved post.
The ordinary archive must prove an exact healthy absence before allowing
that receipt to supply the display.

## Storage and compatibility

### Fresh RangesV2 rollout

The next alpha storage increment targets fresh RangesV2 archives. Pre-release
Chat V2 history is disposable under the current product decision. Populated
ID8 conversion is parked and can be reconsidered if a supported upgrade needs
it. The shipping desktop still selects ID8. Keep the current 2,048-record and
256 MiB limits through the first RangesV2 rollout so storage selection and
capacity changes can be verified independently.

1. **Wire the fresh native path.** Use `retry_with_indexed_ranges` for a fresh
   declaration and `open_for_ranges_native_startup` for supported plain range
   recovery. Use `open_for_ranges_review_native_startup` for registered A1
   ordinary ID12 enrollment and recovery. Dispatch from authenticated vault
   state and admit the row only after its declaration or recovery finishes.
   Retain the shared ID8 descriptor and marker that the review and JOIN proofs
   bind. Complete founder review and installed A2 admission and recovery before
   selecting RangesV2 as the general default.

2. **Design an explicit alpha chat reset.** Show the user which test groups and
   local chat history the reset will discard, including drafts and retries for
   those groups. Require confirmation before changing the vault. Record which
   identity, settings, Studio projects and other data share the selected group
   and preserve them through supported storage boundaries. Where those boundaries
   are unavailable, start a separate preview vault and keep the existing vault
   available for its other data. Retire the old native row, transport and queued
   writers before switching. Use an authenticated transition that can resume after
   interruption and expose a complete old or new state. Write new governance
   records through the existing authenticated paths and preserve the original
   vault through the transition.

3. **Start a fresh authenticated group for reset chat.** Have peers join through
   a fresh invitation and start independent outboxes, pending sends and dependency
   frontiers for the new group. A local archive clear within the old group can be
   repopulated by its outboxes or by peers through gossip, exact history fetch and
   catch-up. A fresh group identity separates those signed operations from the
   new conversation. Test a peer that reconnects with the old archive, pending
   sends and cached offers, and verify the new conversation remains independent.

4. **Prove ordinary use and restart recovery.** Follow the
   [fresh default checklist](#fresh-default-at-current-limits) on Windows and
   Linux. Reuse the `archive-ranges`, `ranges-archive-predecessor`,
   `linked-rejoin-predecessor` and native membership lanes.

5. **Raise capacity in a separate increment.** Set candidate record and byte
   budgets from measurements. Rework the explicit tree-height, paid workspace,
   WAL and physical-file bounds before raising the limits. Exercise writes beyond
   2,048 records and 256 MiB, deeper trees, quota exhaustion, saved retry, cold
   reopen, and target and Admission queries. Measure disk, memory, lookup and
   catch-up costs with concurrent sends on Windows and Linux. Reuse the 20- and
   50-member TCP fixtures and the deferred catch-up test as complementary
   workloads. Report setup, reopen and transfer timings separately. Use the
   historical observations as context for choosing and comparing workloads.
   See the [acceptance evidence](CHAT-FILES-VOICE-ACCEPTANCE.md#historical-scale-and-recovery-observations).

Keep the shipping and new archive paths explicit until the fresh profile passes
desktop acceptance. Once RangesV2 is the supported baseline, audit remaining
experimental entry points and remove unused compatibility code after verifying
that supported vaults and refusal-before-write checks still pass.

### Existing storage invariants

An explicit opened profile can add the ordinary ID12 receiver to a
registered first admission with an empty RangesV2 archive. Its distinct
claim covers both encrypted catalogs, the exact indexed marker and keyed
empty Head, and the original registry, pin, Pending and Welcome files.
The same synced Stage supplies the selected successor after interruption.

The focused Windows test used a mounted TCP Welcome, interrupted the
claim, Stage and selected catalog, and recovered the original Stage.
It also rejected a late scratch and an equal-byte Stage replacement
without adopting either file. The existing ordinary ID12 marker format
is preserved. The new profile still needs native desktop wiring and
acceptance with both ordinary history and an approved review receipt.

Keep the original signed bundle and stable vault/group/Profile/tenure/channel
scope, including its stable creation identity. Replace the bounded directory inventory with a versioned critical
archive descriptor and an authenticated, scope-bound selector. The selector
contains exact index roots and account totals. An authenticated empty
selector is required to prove emptiness. Missing or malformed required
root, path, record or directory must hold the affected read or write.

Use the existing bounded private-index traversal and exact rewrite checks.
Index exact ActionIds separately from Create targets. A target directory
points to bounded pages of its revisions and can paginate Create targets.
An exact Admission index supports the separate removed-post inventory.
A general hash of a composite key cannot supply a same-target range.

Before a write, reserve the complete maximum path and immutable output work
and check physical quota. Select one authenticated successor after holding
and syncing the exact original bundle, index pages and bounded WAL. Keep
the old and new selector identities and exact original in the WAL proof.
An interrupted writer can select the same covered values. Retry uses the
same ActionId and exact canonical original once covered. Incomplete or
contradictory evidence stays held. Reclaim only derived pages after proving
they are no longer selected, and account for pages still held by readers.
Signed originals remain in the archive.

Use a critical companion descriptor with its own authenticated tag and
marker domain. Bind the vault/root, the exact existing ID8 entry digest,
and the indexed layout. Preserving ID8 also preserves the descriptor and
marker keys used by the existing review journals. The first new vault
selects the companion using an exact one-entry declaration before its
first native row. Directory presence alone supplies no format authority.

A fresh v2 mount needs operational exact append and point reads, target
audit, and the existing projection and catch-up behavior before it is
selected by default. The catalog preserves both the original ID8 entry and its exact companion
through later declarations. A later fresh A2 can bind the resulting Current as its
original frame.

New binaries must explicitly recognize the new descriptor. Prove the
predecessor refuses it before any archive cleanup or mutation.

### Deferred populated archive conversion

If populated conversion is needed later, a migration from the first layout
scans its at-most-2,048 entries in paid, restartable
batches, under an immobile original scope. It checks the exact selected
selector to bundle relationship and copies each corresponding original
or retains an exact link to that original. Keep the existing format and
its originals intact through the first migration increment. Switch
authority only after the full verified census and new roots are covered.
This cannot reconstruct a pair already absent from both old selectors
and bundles before migration.

Same-vault rejoin persists a commitment to the complete encrypted catalog
frame, including after installing the A2 row. A critical catalog migration
must preserve that original proof or use an explicitly authorized
predecessor witness. Keep active rejoin stages and installed A2 catalogs
outside the first migration unless that additional format has been
implemented and verified. The first increment can use fresh vaults and
exact eligible pre-rejoin mounts.

### Initial storage implementation

The development opener selects ID13 explicitly on an empty ID8 vault
before exposing a native row. It keeps the original mounted ID8 marker
and directory. A private file covers the exact seed before the shared
governance claim becomes visible. That claim binds the initial index
Head, companion marker and exact catalog successor. A reopening owner
rechecks the original native registry and joined-pin files before
finishing the selected outputs.

The opener can retire a recognized torn private scratch while the empty
base and all other selectors remain intact. A framing-complete corrupt
seed stays preserved. An authentic ciphertext with a damaged length
also stays preserved. Both archive modes retain the current record and
byte limits. Normal desktop startup continues to use ID8. Existing ID9
vaults and later review declarations still need compatibility work
before the indexed layout can become the default.

The focused Windows run passed 22 tests on the current Chat V2 base.
It covered the exact declaration and restart, conflicting rejoin
evidence before promotion, retained index and bundle identity, WAL
recovery, and pages of at most eight scanned rows. A filtered empty
page advances past the rows it scanned. Local projection and audit compatibility
queries still collect a capped result from these pages.

Ordinary indexed archive discovery now uses the actual
mounted Store page reader. It scans at most eight raw locator rows per work
debit and reopens each offered signed original under the current verifier.
Each approved peer retains only its current and previous paid exact offer,
bound to the same connection, Admission, governing head, epoch and channel.
A filtered-empty page can still advance. An ordinary sweep can continue on a
newer authenticated Head of the same owner if its original upper and last
raw locator still match exactly. Each work turn scans at most eight raw rows.
Unknown or expired tokens refuse. A retained retry verifies every offered
locator and current author delegation before returning the same IDs and token.
A failed old retry preserves the current forward cursor. A later Start can
find additions behind the cursor or above the original upper bound.
The native request/reply format and known-ID exact fetch remain unchanged.
The normal ID8 catalogue is unchanged. If eligible retired Admissions exist,
their separately paid removed-review compatibility catalogue still uses the
existing 2,048-record bound; ordinary indexed readiness does not wait for that
optional catalogue or use it. No Admission-range index is introduced here.
Healthy remaining compatibility work still requests immediate bounded local
turns. Its initial capped locator census can occupy the same row worker for
one blocking turn; the independent readiness flag is not a latency guarantee
during that old compatibility operation.

The Windows checks passed eight focused relay and physical cases and 18
indexed engine and seed cases. These include real mounted Store pages and
unit tests for two-offer lifetime and cancellation. Focused append and
delayed-reply cases now exercise the relay cursor over the real archive
engine. Target and Admission indexes and native multi-peer acceptance remain
requirements for the fresh default at the current limits.

A three-vault TCP fixture passed on Windows in 185 seconds. It selects ID13
on the third vault
before its first Source and A1 Pending. The two other vaults keep ID8. It uses
their actual admitted signing, publication, receiving and archive selection to
give that holder 17 distinct originals, then checks three real authenticated
inventory replies, current/previous retries, stale-token refusal without a new
successful locator page, and an exact signed original over the same TCP route.
The scoped implementation rejects that unknown token before Store admission;
the fixed scalar probe itself records only successful mounted scans. The fetched
operation is already in the requester's own outbox, so this establishes the
holder's selected body/provenance rather than first discovery of unknown data.
The fixture also retains a parked page through actual Source/TCP retirement
and checks the exact indexed Head and reachability of all selected point records
after cold reopen, rather than comparing every signed envelope digest anew.
The shared scenario retains its deliberate old-writer compatibility edit before
a later valid Delete completes the durable ancestry; the exact fetched Create
uses the fully ordinary admitted send/receive/archive path. The fixed scalar
test probe changes no production result or admission.
The expanded Windows fixture published a signed 18th action between pages
two and three over the same TCP connection. It finished the original sweep
at its fixed cutoff and retried the prior offer without another locator scan.
It also started a new sweep and verified all 18 selected locators after cold
reopen. All 15 focused App regressions passed in this append run.
Genuine removed-author filtered-empty TCP progress still needs a separate
fourth-current-role case; no synthetic membership or new founder request API
is used to claim that coverage.

The current binary wrote four mixed-version fixtures and reopened the three
indexed fixtures. The separate Windows and Linux CI gate checks the pinned
ID8 binary against a covered claim by itself, a complete catalog Stage, and
selected ID13. Each refusal must preserve all fixture paths and bytes. The
same offline probe must open the ID8 control before the new binary recovers
the three indexed states. The hosted Windows and Linux predecessor runs
both passed at `c191574b`.
[Predecessor CI](https://github.com/Thalpy/Mewtual/actions/runs/46138562676).

## Publication and recovery

### Explicit fresh range engine draft

The next mounted engine uses a separate v2 Head and encrypted WAL. The
existing ID8 and ID13-v1 readers, declarations, default selection,
2,048-record limit and 256 MiB account remain unchanged. The fresh-only
`retry_with_indexed_ranges` continuation declares ID13 version 2 before any
native row, retaining the same physical vault, ID8 marker and directory.
Its descriptor, keyed marker and complete declaration seed have separate
v2 domains. The private seed prefix starts with a different byte so a v1
torn-scratch classifier cannot mistake it for its own partial write.
JOIN writers retain the exact companion version as well as its payload.

`open_for_ranges_native_startup` configures that exact family before cold
inspection. A selected v2 Current is negatively checked before unrelated
recovery. The next cold-open increment retains an authenticated ordinary
JOIN pair through native inspection and the common authorized settler. Its
typed loan fixes duplicate versus successor, holds the exact original
Current and Stage, and advances only after the actual common unlink or
rename. The same ID8/ID13 marker and selected archive Head remain held
through final mounting. It loads only settled original pins and a complete
Welcome; it cannot repair a second Pending/index/SDK operation while that
ordinary Stage exists. Unknown, partial, mismatched or other-mode stages,
and conflicting native, rejoin or review work stay preserved and refuse
before writes. The default and older nonindexed openers are unchanged.
The new real warm-stage fault and cold selection tests have not yet run;
registered-A1 coverage still needs the corresponding real TCP fixture.
An authenticated pre-row v2 claim
can complete its exact declaration outputs.
An unknown, corrupt or other-format claim stays held. A proven incomplete
private preclaim scratch can retire while its exact pristine ID8 parent
remains, but that attempt returns refusal and exposes no range owner.
Automatic re-declaration from that bare ID8 is not implemented. The actual
retained cold selection must be v2 before the final cold-tail proof; it
cannot fall back to an exposed ID8 or v1 owner.

The physical issuer uses the engine's typed `IndexedRangesLayout`, initial
Head prepare/verify and exact retained capture directly. It retains the
same-file Current/marker/Head comparison across warm installation and cold
repair. Full output and final Stage bytes are reproved after slow parent
checks, including before the shared v1/v2 catalog rename. No file presence,
decoded label, native command or default boot selects the new profile.
Installed A2, ID9, ID10–12, populated ID8 and existing ID13-v1 migration
remain excluded. The unused Store-only range wrappers are deferred. The
Admission query variant and its final query-specific negative are now used
by the separate founder-only removed-review provider draft. Existing
production target/point/append dispatch stays paired with the engine.

One Head selects the canonical Action tree, a target directory and an
Admission directory. Each directory points to a separately kind- and
range-bound ActionId bucket. Secondary values reference the same canonical
locator; there is still exactly one original signed bundle. An append covers
five closed COW paths in one transaction. Directory replacement checks its
exact old value, and saved retry checks both secondary links. Independent
canonical point reads remain usable if an unrelated secondary path is damaged;
damaged range reads never become empty or complete-save evidence.

The unchanged record cap proves every selected root/bucket has height at most
one: the existing geometry needs at least 3,072 keys for height two. The v2
format checks that bound and derives two-node paths and at most five outputs
per role. Its full encrypted WAL fits the existing physical file limit.
Raising the quota requires changing and revalidating these explicit geometry,
workspace and file bounds; no outbox limit was increased. Full WAL AEAD binds
layout and scope and keeps target/Admission path summaries out of plaintext.

Paid target and Admission pages scan at most eight raw rows. A cursor binds
the same owner, exact retained Head, scope and query. Create-target directory
pages can be empty while advancing: an Edit/Delete/Join may arrive before its
Create, and only an actual selected `Body::Create` sets the monotone Create
flag. Every emitted secondary row is checked against the full canonical
locator under that same Head. These pages are local historical DATA, with no
membership, currentness, authoring or serving grant. The mounted Store retains
its independent physical/final publication checks. Current compatibility
projection still collects a capped complete target result.

All 13 focused Windows App checks passed. Six engine tests cover the five
tree paths, filtered-empty progress, exact original reopen, encrypted WAL
crash cuts, missing secondary paths, cursor isolation and payment refusal.
Five physical tests cover fresh issuance, mounted point and target reads,
claim recovery, corruption, cross-mode refusal and a late in-place Stage
change. The serializer preserves the exact companion version and payload.
A three-vault TCP test selected the range profile on the third vault
before its first Pending. It continued inventory during a signed append,
verified exact retries and reopened the same Head with all 18 originals.
The manual `ranges-archive-predecessor` CI lane pins the actual ActionV1
source at `4f1294c37bfb9164ca43726d040c316b1dbb3a56`. It opens genuine
ID8 and ActionV1 controls. Both predecessor openers must refuse the
RangesV2 claim, synced declaration Stage, selected archive, and ordinary
JOIN Stage without changing any fixture names, bytes, or file identities.
The current reader must then recover each original fixture, including the
same selected Stage files and the exact saved original. The fresh default
requires hosted predecessor acceptance, long-target replay and removed-review
paging at the current limits. Higher-quota acceptance belongs to the later
capacity increment.

Ordinary exact lookup, selection and audit must use the same verified
custody after the migration. Preserve the strict read and the narrower
sibling read used for already selected local ancestry while unrelated WAL
exists. Preserve the ordinary negative proof used by the review display.
Presence of a reviewed or local outbox original is not an ordinary
selected receipt.

Live projection and serving can keep bounded hot state. To replay very
long target branches, use a bounded continuation over the authenticated
target and ancestry graph, or persist independently checked local effects
that can be proved against that graph. The existing Core rules are the
oracle for the maximal undominated edit, Join traversal and Delete
precedence. Keep the exact target root through publication so a new
relevant Delete suppresses a prepared older display. Unrelated additions
may advance independently.

Page relay inventory by globally ordered exact ActionIds. Share the
selected read root across authorized peers and keep paid bounded cursor
and offer state per peer. A continuation on a newer root must recheck its
original locator bounds. A previous offer cannot authorize newly selected
entries. A removed-Admission query
uses the authorized per-Admission range and exact prior offer. Rejected
or reopened review bodies remain in the founder's local journal.

## Required evidence

### Fresh default at current limits

- Exercise the actual Windows and Linux desktop startup dispatcher, including
  packaged smoke tests. Verify signed send and receive, paging, offline sync,
  Edit and Delete selection, authorized audit and removed-review paging.
- Exercise founder operation, first and later Join, member removal and
  installed A2 rejoin. Cold-reopen registered A1 through ordinary ID12 review
  claim, Stage and selected-catalog cuts. Verify the exact selected originals
  and review receiver after recovery.
- Exercise interruption at each durable declaration, reset and WAL boundary.
  Verify exact retry, quota and payment refusal before writes, forged or
  missing locators and bundles, vault/channel separation, stale publication and
  unrelated WAL handling. Retain the original evidence on failure.
- Use a real predecessor against ordinary controls and new format fixtures.
  Verify refusal before writes and reopen supported rejoin states with the
  current reader while preserving their exact bindings.
- Hold delayed old deliveries and writes across the reset and exercise a
  returning peer with old outboxes and cached offers. Reopen a saved Studio
  project and representative other workspace data afterwards. Check that only
  the intended chat scope changes.
- Exercise 20–50-member partitions and restarts over the live protocol.
  Compare the exact signed operation union and current projections and
  report per-turn work, paid memory and eligible unrelated progress.
  Confirm original history is recoverable when peers leave and return.

### Later capacity increase

- Write and cold-reopen workloads beyond the 2,048-record and 256 MiB limits.
  Verify exact originals across authors, superseded edits and deleted Creates.
  Compare ordinary results against Core across deep chains and concurrent edits.
- Validate the deeper-tree geometry and its paid workspace, WAL and physical
  file bounds at the new limits. Repeat the quota, retry and crash checks and
  measure selected storage, projection and live relay together while sends
  continue. Report setup, reopen and transfer timings separately.

### Admission-range provider draft (28 November; new tests pending)

The explicit RangesV2 provider now reads only the authorized removed
Admission's bucket through the actual mounted Store. It pays one bounded
work turn for at most eight raw rows and retains only current/previous exact
offers, their original query/continuation, eligible signed IDs and strict
selected-read observation. The whole-archive compatibility census is skipped
for this mode. ID8/ID13-v1 keep the prior capped catalogue and old-offer policy.
Only the already selected live founder, exact frozen Admission/Remove/epoch,
original connection and channel can enter this path. Every page/retry and
fetch independently reopens actual originals and checks removed-Create
delegation; an unknown/unoffered token cannot trigger a locator scan.

A filtered-empty page has an offer and may carry a continuation. Authenticated
bucket absence is an empty first page; a missing selected directory/leaf is
a failure. Range pages never use ordinary relay recertification. Any checked
read-revision change (including a no-op/uncertain writer) returns Stale; a
fresh Start is needed. The native founder drains each page's originals before
advancing, so the two-offer window supports that existing driver. Completion
under sustained writes remains unproved. Optional range failure/pressure
does not turn ordinary canonical data into unavailable review evidence.

Two mounted Store tests and three bounded provider-state tests are authored.
A new disjoint-seed three-vault TCP variant selects v2 on the survivor before
its first Pending, serves exact removed originals without a census and
reopens the founder's ID10 audit. It compares full signed-envelope digests and
drains actual Sources. It ends before ID12 approval delivery, which remains
outside the fresh range profile. These six tests and full suites have not
run in the implementation session; the coordinator owns the serial queue.
Filtered-empty authenticated TCP, all missing-secondary/native cancellation
cuts and high-traffic completion remain additional acceptance evidence.
Cached replies reprove the retained Head/read revision and actual bodies, not
all child-path identities. A changed readable body set conservatively retires
the sweep and needs a fresh Start. Body scratch-pressure or cancellation
reported inside the old body visitor still has a generic failure diagnostic;
final source/root cancellation checks remain independent.
