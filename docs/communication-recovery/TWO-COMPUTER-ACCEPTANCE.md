# Two-computer communication acceptance

The independent two-computer run remains open. Voice V2 remains disabled.
The native/browser fixtures use controlled RTC objects. Audible WebView
and physical-network behavior still need to be checked on independent
desktops.

## Record the build and test conditions

Use disposable accounts and a test server. Record the exact commit and binary hash on each
computer, OS/WebView versions, network type, enabled protocol mode, and UTC start/end times.
Use builds from the same commit and with the same protocol settings for the initial run.
Use the same binary on hosts with matching platforms. Retain diagnostics locally;
review them for private addresses, identities and message content before sharing them.

Two computers can establish an endpoint-to-endpoint baseline across separate networks. They
cannot by themselves prove an independently hosted member bridge, bridge replacement, or
fairness for another group under bridge load. Those cases need additional isolated member
processes and enforced, recorded network rules. Do not infer a forbidden A-C path from a
diagram, a failed direct dial, or a selected candidate label alone.

## Entry conditions

- The chosen head has matching complete root, native and frontend results, static/build
  checks and adversarial review. Record failures and dependency advisories without waivers.
- For voice V2 cases, production App setup/cleanup, native-authorized SDP/ICE, actual RTC adoption,
  microphone tracks and immutable legacy exclusion must exist. A test-only broker script or
  the contract call driver does not satisfy this condition. Do not manually turn on the
  production switch to bypass missing implementation.
- For member-media cases, the authenticated relay, scoped authorization, expiry/revocation,
  bounded transport and endpoint key isolation must be implemented. The loopback TURN
  experiment is useful feasibility evidence, not this implementation.
- Have a rollback build and a fresh test profile available. Preserve the original profiles
  when testing upgrades; never substitute a fresh profile for a claimed migration result.

## Text Chat V2

Use a reviewed Chat V2 acceptance build after the text gates pass. Start
with a founder and one member on separate networks and independent vaults.
Keep the voice and media entry conditions for their own cases.

Install **Mewtual Chat V2 Preview** on each test computer. Close any previous
preview before upgrading. Existing preview vaults keep the same application
identifier, `com.catcoms.desktop.chat-v2-preview`. On a first install, create
a test vault and group. Install updates by hand and record the exact version.

Use a patched preview for live network testing and run final acceptance
on the exact candidate after the entry conditions pass. Alpha 21 shipped
with a Snow version affected by the 1 December security advisory.
[Alpha 21 preview](https://github.com/Thalpy/Mewtual/releases/tag/v0.3.0-alpha.21)
· [Snow advisory](https://github.com/mcginty/snow/security/advisories/GHSA-hxgq-9wwm-g797).

For the founder-offline check, use three separate vaults. Give each joining
member only the founder's invitation and address. Wait for both to reach the same
membership epoch and for a direct, authenticated connection between the two ordinary
members. Record whether it formed automatically before anyone shared a member
contact or entered another address. If a contact was supplied, that run verifies
delivery over an established connection. The native three-vault regression supplies
a member address explicitly. With the founder offline, it interrupts the author's
app after a signed Flipnote edit, reopens it, and verifies that the other member
automatically fetches the exact frame and keeps it across its own restart.
The automatic discovery regression also restarts both ordinary members and verifies
Wiki delivery with the founder offline. Across the internet, record whether a
reachable member or a previously verified public address was available.

With the direct connection established, close the founder process. Send a new
chat message and publish an announcement on a board the founder had already opened.
Edit the announcement and delete it. Check each change on the other member before
starting the founder again. Upload a previously unseen file and download it from
the other peer. Create a Wiki page or a Studio score, edit it from the second
member and reopen both vaults. Capture whether the member connection and missed
changes recover by themselves after restart.

1. Create the group on the founder and join from the member using the
   approved founder address. On the member, use **Connect and remember**
   to retain that route. Save a message and a reply in each direction.
   Confirm that the receiver sees the other device's message and author.
2. Disconnect the member. On both devices, reply to a previously shared
   message, edit an existing message you authored and delete another.
   Close and reopen the member while disconnected. Restore the network
   and check that both devices converge without resending. Check the
   visible replies, edits and deletions after closing and reopening both
   applications again.
3. In the founder's server settings, enable **Chat debug details**.
   Open **Chat history** in the member list and check the originals, edits and
   deletions. On the member, confirm the founder's audit controls and
   records are unavailable. Record whether retained originals match
   the actions originally authored.
4. With the member connected, reopen the founder and remove the member.
   Check that the member sees the removal and loses its composer. Use
   a fresh invitation to rejoin the same device. Verify the new
   membership can send and that selected historical replies still
   display after a solo reopen.

5. At the end, locally leave the conversation on the founder. Close and
   reopen the app, unlock the departed vault and choose **Open saved
   history**. Compare the original, edit and deletion to the earlier
   founder audit. Lock the view, confirm the records clear and reopen
   it using the passphrase again.

Record which passes used a restored route and which required an explicit
connection, along with disconnect and recovery times. Use additional
isolated peers for the alternate-helper and 20- and 50-member scenarios.

## Cases and evidence

| Case | Procedure | Pass evidence |
| --- | --- | --- |
| Existing call baseline | Join the same room on the two computers, speak in both directions, leave and rejoin. Repeat after switching the active server. | Actual audible audio both ways; no old peer or audio after leaving; exact build and protocol mode recorded. This is legacy evidence while V2 is off. |
| Direct V2 | After its entry conditions pass, join simultaneously, exchange speech and supported data-channel traffic, then leave/rejoin one endpoint. | Native-authorized SDP/ICE reaches actual RTC, audible bidirectional audio, and fresh join/offer ownership. Delayed old signals cannot close or mutate the replacement. |
| Reordering and interruption | Delay/duplicate signalling with the test transport; briefly disconnect one network; reconnect without pressing repair controls. Lock/unlock and switch servers while work is in flight. | Bounded automatic recovery, responsive chat, no cross-session effects or duplicate peers. No success is reported solely because a local request was submitted. |
| Forced TURN | Apply rules that forbid direct endpoint media and retain the permitted TURN route. Speak both ways, interrupt that route, then restore it. | Recorded rules and selected candidate pair, received packet progression and audible audio; truthful unavailable state during interruption; automatic recovery or a clearly recorded bounded failure. |
| Member bridge | Put A and C on separate networks, forbid their direct signalling/media edge and allow only B as a member helper. B does not join the room. Replace B with D while endpoints remain joined. | Endpoint receipt and audible traffic through the enforced graph, recovery via D, relay-only members receive no endpoint media keys, and revoked/expired scope cannot forward new traffic. Requires additional isolated member processes. |
| Peer isolation | Keep A-B media active while A negotiates with C. Expire or fail only C, then negotiate another permitted peer. | B's actual Current/audio progresses throughout; failed work remains bounded and paid until real drainage; no global teardown or silently stranded pending row. |
| Combined load | During a call, send chat in another group and transfer a file through its permitted providers. Interrupt and restore the bridge. | Measured progress for the other group, exact chat ledger recovery and verified file bytes. Record durable transfer/restart evidence separately; verify that the tested binary includes the external-download integration from #75. |
| Version and rollback | Pair the candidate with the supported older build, then restore the candidate. Repeat with an interrupted call. | Explicit compatible behavior or refusal; no legacy packet mutates an upgraded session and no silent protocol downgrade. Record profile and persistence compatibility. |

For each case retain the timestamped steps, outcome, sanitized diagnostics, actual selected
network path, audio observation from both users, and any reproduction. An empty error log,
queue acknowledgement or matching UI participant list is insufficient evidence of delivery.
Do not record microphone content unless both participants consent.

## Current blockers and ownership

The reviewed integration stack, including the three-coordinator reproduction from #73,
is integrated on main through `0685a6b6` at the user's request. The reproduction's
last recorded result is failing; the combined source still requires hosted validation. See
[multi-peer admission](VOICE-MULTIPEER-ADMISSION-NEXT.md). Existing controlled two-peer
results do not establish production audio, automatic multi-peer progress or member relay.

External-download and dependency repairs are included in the integrated history. Validate
the exact binary/source and current audits before recording a new result. Physical audio,
network and multi-device acceptance remain unrun.
