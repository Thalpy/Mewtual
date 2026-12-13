# Visible history and Score responsiveness verification (#192)

The scheduler reduces the initial visible-read and explicit-page delay from
160 ms to 16 ms. The number of requested timer milliseconds is not measured
wall-clock improvement. A completed partial revision IPC is a safe UI yield:
if a composer press is sealing or its deferred Create is ready, the current
selection releases the UI reader and the existing writer effect may dispatch.
The partial response does not authorize a body or edit controls. Native
admission, scan bounds, signed identity, session retirement, and retry backoff
are unchanged. The writer cannot preempt an active native request. Existing
recovered/ambiguous intents still follow their regular backoff.

## Automated checks (not a native desktop benchmark)

From `apps/desktop`, after `npm ci`:

```sh
node --experimental-strip-types --import ./scripts/test-dom.mjs --import ./scripts/test-svelte.mjs --test src/native-text-history.test.ts src/native-text-app.test.ts src/native-saved-chat.test.ts src/score-editor.test.ts src/score-gestures.test.ts scripts/flow-expressions.test.mjs
npm run check
```

On Windows, with Edge available and `target/` present at the repository root:

```powershell
$env:FLOW_SCENARIO = "native-text"
npm run test:flows
```

This drives the mounted Svelte App and real renderer timer with deterministic
mock IPC. In the empty-group flow, a send sealed during a partial selected read
takes the next turn; a further send does the same during a viewport-triggered
read. Two receipt notices arriving during that write retire the affected
selection and cause one recheck after the save. The original action is
reselected afterwards and the next draft survives.
It is not evidence of native IPC or disk latency.

From the repository root, on both Windows and Linux:

```sh
cargo test --locked --manifest-path apps/desktop/src-tauri/Cargo.toml --lib native_text::tests::native_text_history_send_during_a_populated_revision_scan -- --test-threads=1 --exact --nocapture
```

The test deliberately holds native admission, requires a Busy refusal without
a second worker, retries the original token after the reader releases, and
checks exactly one saved Create and the selected revision. Elapsed time and
retry counts are diagnostic; don't replace correctness assertions with
machine-dependent timing thresholds. The focused membership workflow runs
this case on both platforms.

## Native desktop A/B acceptance

Do this on a reconciled candidate containing the reviewed #193 row-contention
fixes and #194 receiver/publishing changes, preserving the independent review
scopes. Compare matching builds of that candidate, one with the first missing
body/explicit-page interval at 160 ms and one at 16 ms (change only that literal
in NativeSavedChat.svelte). If comparing against the original base as well,
report that separately; other changes confound attribution. Do not ship a
debug toggle or log content, tokens, key material, paths, or peer identities.

- Use equivalent copies of a synthetic test vault on each run; never duplicate
  an active real identity onto another device. Record OS, build SHA, hardware,
  disk type, power mode, window visibility and network conditions. Test Windows
  WebView2 and Linux WebKitGTK with the same workload within each platform.
- Open an eight-Create tail; open a sparse tail and navigate earlier to an older
  Create with many subsequent revisions (up to the existing 2,048-ordinal
  search budget). Include the case of a send arriving during a multi-request
  revision scan and between visible jobs, while background native work is
  active. Repeat with an unresolved/ambiguous sealed intent on its existing
  retry schedule, lock/switch during a scan, and reconnect after a save.
  Retry two retained mutations and seal a new Create while the first target
  is being reselected. Test partial and complete replies with a burst of
  receipt notices. Check the same token saves once before the next target,
  invalidated controls stay hidden and surviving notices resume in the same view.
  With an older unresolved Create and a later press for that conversation,
  keep issuing receipt notices less than five seconds apart. Hold one reader
  over the deadline. Check that its release admits the original token first,
  the later press saves once in order and an actual failure backs off.
- Alternate order and perform at least 30 independent runs per workload/build
  after warm-up. Record time to first and all visible checked bodies, press to
  durable saved-local receipt, p50/p95 and worst observed values, Busy counts,
  retries, IPC count, CPU and frame time. Distinguish scheduled delay from
  actual elapsed time; retain the workload and repeat counts with the results.
  Verify no duplicate Create, lost sealed intent, raw-original substitution,
  stale selection after switch, or overlap of admitted native reads/writes.
- Faster reads are accepted only if writer latency and contention do not
  materially deteriorate beyond observed run-to-run variation. If they do,
  investigate native admission and the existing retry schedule; do not raise
  deadlines, loosen authorization or spin on Busy to make a chart pass.

## Optional Score interaction profile

Use the same low-spec devices and a real WebView. Build a valid dense score
near 4,096 onsets across 256 steps, including overlapping holds across layers
and off-page destinations; use a 64-step (1,600-cell) zoom. Drag selections
of 128 and larger valid phrases with playback running, then test remote
destination/source edits, cancellation, a valid drop and undo. Capture p95
pointer-to-paint and release-to-commit latency, allocations, long frames and CPU.
Check unchanged diagnostics are not recomputed on ordinary moves, pickup dimming
is immediate, invalid drops write nothing, and admitted edits preserve layer and
conflict guards. Compare matching base/candidate workloads; profile before
adding more caching or imperative DOM work.

## Integration gate

Compare CI failures by test and error cause, including inherited Voice V2
three-peer admission failures. Re-run relevant native membership, history,
renderer and Studio gates after reconciling sibling changes; do not silently
filter tests or extend native deadlines. Keep #192 draft until the actual
native A/B results and combined CI disposition are recorded. This document
does not assert that those measurements or gates have passed.

### CI comparison before the arbitration fix

- Linux Tauri on [the original base](https://github.com/Thalpy/Mewtual/actions/runs/48841919823/job/150184001640)
  failed 26 cases. [0486031](https://github.com/Thalpy/Mewtual/actions/runs/48920076998/job/150456898299)
  failed 54. Eleven test names overlap, including cold founder history,
  governing batch recovery, profile relay and Studio sharing. The other 43
  failures require individual attribution. The PR changes no production Rust.
- The Windows root removed-Create survivor case failed on both revisions.
  The reviewed head also failed mounted join and invite recovery on Windows,
  and the survivor and mounted join cases on Ubuntu. The
  [focused Windows run](https://github.com/Thalpy/Mewtual/actions/runs/48920076988/job/150456897156)
  includes a Busy error during founder route consent and retry refusals
  during join/rejoin. Ubuntu failed linked review rejoin. Keep these in the
  native integration gate with #193 and #194.
- After #191, [main](https://github.com/Thalpy/Mewtual/actions/runs/49129517650/job/151129068580)
  and [e85a607 CI](https://github.com/Thalpy/Mewtual/actions/runs/49131002825/job/151133834309)
  both failed the same four mounted Studio cases before Linux Tauri ran.
  The two affected jsdom suites now supply cancellable animation frames like
  the Studio surface tests. This test environment fix supplies no evidence
  about native contention.
