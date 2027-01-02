# Chat V2 multi-peer liveness: source audit and first regression increment

13 December 2026. Baseline main `9b436559`. This is a draft test-only increment;
no runtime fixes, wire changes, new capacity, altered protocol deadlines or
Voice V2 activation. The Rust tests are authored, not run in the review
environment. Hosted CI and adversarial re-review are required.

## What differs from Voice V2

The ordinary text producer saves an exact signed original before its local
receipt (`native_text/sending.rs`); the member outbox recovers the same request
token and retains publication debt separately from peer receipt
(`CHAT-V2-MEMBER-OUTBOX.md`). Text therefore does not need two simultaneously
matched negotiation slots. This does not prove fairness or deadlock freedom.
A missing parent, unavailable sender, row permit, selected archive write,
membership rollover, exhausted quota or uncertain commit can still impede progress.

## Source-backed findings and ownership

| ID | Observation and consequence | Existing work / next gate |
| --- | --- | --- |
| L1 | `connected.rs::attach_joined_dependency_provider` and startup share bounded row/metadata custody with history and receive. A refused worker must retry on the same current row; no positive recovery on stale authority. | #193 replacement-only FIFO, #194 startup claim/backoff. Integrate both without removing the original contention probe or retry limits. |
| L2 | `receiving.rs` resolves missing dependencies through a bounded exchange; a stalled original can cause head-of-line blocking. Distinguish receive admission, dependency wait and durable archive selection. | #194 one dependency exchange and two waiting originals; verify with a deliberately held dependency and an unrelated signed Create. |
| L3 | `sending.rs::retry_preparation` and commit/table admission may return Busy; local SavedLocal and driver acknowledgement are not peer receipt. | #193 exact retry changes; #194 publication yield. New repeated-burst acceptance checks local save, remote exact original and same-token retry. |
| L4 | Founder Join/discovery scheduling (`connected/founder_turn.rs`) has a bounded preference; history/catch-up scheduling uses targeted turns. Local ordering tests do not establish global fairness across groups or a silent route. | Preserve existing fairness tests; add bounded multi-group test with a parked original and verified healthy progress, without bypassing admission. |
| L5 | Current received archive is bounded (2,048 records / 256 MiB; 256 pages per ordinary sweep as described in #194). This is a durable capacity limitation, not a reason to clear replay history. | #190 RangesV2 design; separate storage implementation. Full-archive refusal, crash/reopen and actual byte/position return remain separate acceptance. |

CI distinction: #193 head `0e7b63d3` workspace jobs passed, but the focused Windows
Chat V2 job ([logs](https://github.com/Thalpy/Mewtual/actions/runs/48950124700/job/150555129851))
failed dependency-provider reopen and two rejoin cases. The latest Linux desktop
job ([logs](https://github.com/Thalpy/Mewtual/actions/runs/48950124654/job/150555090037))
had an initiating Voice fixture failure and subsequent recovery-fixture shutdown
refusals; do not count those as independent text defects. Historical 20/50-member
passes and failures are revision-specific in CHAT-FILES-VOICE-ACCEPTANCE.md.
#194 is open and has not established current-source acceptance. This branch
targets main independently so it can be rebased after #193/#194; do not duplicate
their pending runtime fixes here.

## New executable scenarios

Use the existing genuine founder + independent joined vault enrolment, exact MLS
epoch agreement, distinct admissions, native IPC and TCP. Existing partition
tests keep their same enrollment, writes and assertions. Four new scheduled
cases run at total group sizes 3, 8, 20 and 50 (including the founder).
Two full-group concurrent bursts plus one after actual founder shutdown
therefore exercise 3/8/20/50, then 2/7/19/49 live writers. Each original is a
reply to a previously checked common parent. All writer futures are polled
together, not sequentially awaited; one local-save cutoff per wave. Each
joined author's action is observed by an independent joined reader (two where
there are at least three joined peers). The founder's actions have two readers
and a cross-check against its original durable outbox bytes. Every observed
signer admission must match, independent duplicate observations must agree on
the signed byte digest, action identities are unique across all waves, and a
rotating author's same-token retry must recover the exact ID. All observation
futures are polled together with the existing scale selection and separate
readback bounds. Ordinary observation failures close the original desktops
before asserting. Harness panic/timeout is not successful cleanup.

This is repeated burst coverage, not an all-to-all or infinite-load guarantee.
It does not force a particular peer route or prove exclusion of every
alternative LAN route; it does not inject a silent connected peer, held
dependency, lock/replacement or another-group pressure. The deadlines apply
to save/observation phases, not a new end-to-end latency SLA. The existing
five-node and 20/50 partition tests remain separate and unchanged in intent.

## Execute

Workflow Chat V2 integration test execution, dispatch scopes
`native-scale-liveness-3`, `native-scale-liveness-8`,
`native-scale-liveness-20`, `native-scale-liveness-50`.
Each selects exactly one ignored test through the existing exact-filter runner
on both platforms (or its existing explicit Linux-only option), with the
ordinary profile and unchanged guard/timeout. The small harness polling
regression runs as an ordinary library unit. Run 3 and 8 first, then 20 and 50;
record head SHA, platform, profile and full logs. Do not count skipped,
cancelled, zero-selected-test or compilation-only jobs as acceptance.

## Follow-on adversarial matrix (not implemented by this leaf)

1. Hold one genuine dependency exchange; require a different sender's valid
   Create and exact remote archive receipt before releasing it. Then recover
   the original parent, verify both signed actions and no duplicate effects.
2. Park an original local row/metadata owner under repeated foreground sends;
   require queued dependency/history work to enter without starvation, and
   release all credits only after actual destruction. Race lock and replacement.
3. Keep an authenticated silent route connected while two other members send;
   prove the healthy pair's progress before silent expiry, no repeated fresh
   authority, and exact original retry after recovery.
4. Repeat in two independently mounted groups with shared process pressure;
   prove group B progresses while group A is blocked, and cancellation never
   releases a still-held owner.
5. Exercise outbox/received-archive quotas and restart, including original
   ambiguous acknowledgements, unchanged token, exact persisted bytes, full
   archive refusal and recovered convergence. Do not raise limits just to pass.
6. Continuous mixed traffic (send/edit/delete, history reads, membership
   catch-up and partial disconnects) with per-author progress windows,
   bounded queues and actual physical return. Extend to every recipient only
   with explicit measured fixture cost; do not substitute local receipts for
   remote durable selection.

No new production defect is asserted without a deterministic reproduction.
