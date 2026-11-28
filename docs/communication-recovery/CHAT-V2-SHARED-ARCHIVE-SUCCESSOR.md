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
predecessor refuses it before any archive cleanup or mutation. A migration
from the first layout scans its at-most-2,048 entries in paid, restartable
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
necessary before raising the archive limit or selecting this backing by default.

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
the three indexed states. The hosted Windows predecessor run passed at
`c191574b`. The Linux job is pending.
[Predecessor CI](https://github.com/Thalpy/Mewtual/actions/runs/46138562676).

## Publication and recovery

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

- Write and cold-reopen more than 2,048 small signed operations across
  authors. Verify every exact original, including superseded edits and
  deleted Creates, remains available to the authorized audit. Compare
  ordinary results against Core across deep chains and concurrent edits.
- Exercise quota and payment refusal before the first write, every
  irreversible migration and index cut, exact retry, forged or missing
  locator and bundle, vault/channel separation, stale target publication
  and an unrelated WAL. Retain old evidence on every failure.
- Use a real predecessor executable against fixtures with and without the
  successor. Reopen applicable fixtures with staged and installed rejoin
  evidence to prove the first migration leaves the original frame intact.
- Exercise 20–50-member partitions and restarts over the live protocol.
  Compare the exact signed operation union and current projections and
  report per-turn work, paid memory and eligible unrelated progress.
  Confirm original history is recoverable when peers leave and return.

The current 2,048-record quota, compatibility projection and removed-review
catalogues remain release constraints until selected storage, projection and
live relay are verified together.
