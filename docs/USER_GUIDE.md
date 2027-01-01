# Mewtual; User Guide

Mewtual is a **peer-to-peer, end-to-end-encrypted, invite-only** group chat. There are
**no accounts and no central servers**; you talk directly to other members, and every
"server" is its own encrypted group that lives on the members' own devices.

This guide covers the **desktop app** (`apps/desktop`).

The Chat V2 preview creates peer-to-peer groups. The founder approves membership changes. For chat, files and workspace edits, the founder is another peer. Two members with a direct connection can continue working together while the founder is offline. Dedicated server mode is unavailable in this preview.

You can save messages offline. A local check mark confirms a save on this
device. Peer confirmation requires contact with another member. If the
outbox reaches its limit, keep the queued changes and reconnect so the app
can retry them. A separate **Received history is full** warning means newer
messages, edits or deletions may be missing on this device. Reconnecting alone cannot
expand that archive.

If Alice and Bob each join through the founder, both learn how to reach the founder. The preview does not automatically introduce Alice to Bob. If the founder closes the app before they establish another route, they lose contact with each other.

The founder can open the Announcements board to everyone. If the board closes while you are typing, saving keeps your words as a private draft. An announcement shared during a network split can later appear as **Withdrawn from feed**. Members who received it earlier may still have its original text.

---

## 1. Running the app

**From a release build (to share with others):**

```sh
cd apps/desktop
npm install
npm run build
npm run tauri build -- --bundles nsis
```

Send the installer beneath `src-tauri/target/release/bundle/nsis/`. The unsigned alpha may
trigger a Windows SmartScreen warning. The recipient needs the **WebView2 runtime** (built into
Windows 11; a free installer for older Windows). Use `--no-bundle` instead only when you
specifically need a local portable executable.

Opening a development executable directly can show **localhost refused to connect**. It expects
Vite on port 1420. The packaged desktop app and the standalone **Mewtual-Chat-V2.exe** preview
include the UI and open without Vite.

**For development:**

```sh
cd apps/desktop
npm install
npm run tauri dev
```

**Two desktop instances on one machine are not currently possible.** Every instance resolves the
same app-data folder (there is no data-directory override), and the first one to open the vault
takes an exclusive lock on it before it even unseals; a second instance stops at *"the vault is
busy in another application process; try again"*. Running the built exe alongside `tauri dev`
fails for the same reason.

What does work for a two-member check:

```sh
cargo run -p catcomsctl -- demo
```

from the repository root; it drives found → invite → join → chat end to end in one process.
[`TWO-CLIENT-TESTING.md`](TWO-CLIENT-TESTING.md) lays out the rest of the levels, including two
real CLI processes over TCP and two isolated networks.

---

## 2. First launch & your vault secret

On launch, Mewtual asks for a **vault secret**. This isn't an account; it is the input that
**encrypts everything on this device at rest**. A passphrase is the recommended option; the
setup screen also offers a drawn multi-factor **sigil** or a played **melody**.

- **First run:** the secret you enter *becomes* your vault secret. There is **no recovery**; if
  you forget it, the local data is unreadable.
- **Later runs:** enter the same secret to unlock. Your servers, channels, history,
  profiles, files, wiki, and roles all come back; **readable offline**, even before any
  other member is online.

Everything on disk (group state, messages, files, avatars) is sealed under this passphrase
(Argon2id + XChaCha20-Poly1305). A stolen laptop or a copied app-data folder is opaque
without it.

Use **Settings → Vault & Lock → Change vault secret** to authenticate with the current passphrase,
sigil or melody and choose any new method. The change atomically rewraps the same random root key
under a fresh Argon2 salt; it does not decrypt or bulk-rewrite server data. Older backups are not
revoked and continue to require the secret they had when they were exported.

To add another computer or device without pretending both are the same cryptographic device,
open **Settings → Devices → Link a new device**. The two devices compare a short code; the grant
can travel by paste, QR or sound. The new device receives its own key and joins each granted
server when that server's owner is online to serialize the admission safely. Owners can inspect
linked devices under **Server settings → Devices**, and you can revoke your own companions there.

Use **Settings → Backup & Recovery** to create a coherent encrypted copy of the unlocked vault in
your Downloads folder. The copy remains protected by the same vault secret, so keep that secret
separately. No plaintext is exported, but the new copy is an additional offline guessing target and
exposes filesystem metadata such as names, sizes, timestamps and layout; it also preserves old state
and keys even if they are later deleted from the live vault. One-click restore is deliberately not
offered yet: replacing a live vault safely needs a locked-screen, staged verification and rollback
flow. Keep the exported folder intact until that flow lands.

---

## 3. Quick start

1. **Found a server**; name it and pick a palette (step 1), then choose **Friend mesh** or
   **Community node** (step 2; see §5) and click **Found server**.
2. **Invite a friend**; right-click the server icon → **Server settings → Invites** →
   **Copy invite** (or use the invite button under the member list). Invites are single-use;
   click **Generate new invite** whenever you need another one.
3. **They join**; your friend opens Mewtual, sets a passphrase and pastes the invite into the
   join box. Pasting it reads the code back to them before anything is dialled: the signature,
   when it expires, and how many routes it carries. If the invite offers member switchboards,
   a checkbox asks whether they will allow that fallback, and the button says which it is;
   **Join directly** without it, **Join with fallback** with it. Then the attempt draws itself
   as it runs (§11).

You're now in a shared, encrypted `#general` channel. Type and send.

---

## 4. The layout

The Chat V2 preview opens these seven tabs in one group per vault. Private DMs and
multi-group navigation still need V2 support. Hover over a message tick to see its delivery state.

In Chat V2, use the composer toolbar to format text, insert emoji or attach a file.
You can also paste or drop files. Type @ to pick a member. Messages and edits have an 8,192-byte
UTF-8 limit, so some emoji use more space than letters.

Ctrl+F searches the messages loaded in this conversation. Pins are temporary bookmarks
for this view. The thumbs-up button prepares a reply for you to send. Other members
won't see your pins or a shared reaction count. Check **Settings → Pending messages**
for outstanding V2 requests. Retry only when the conversation is available.
After an interrupted group creation, choose **Resume creating** on the start screen
to continue with the saved group name. Keep Mewtual open until the group appears,
because resuming works only while the app stays open. A line beside the button
reminds you. The one exception is an error that says the group is saved and asks you
to close Mewtual and open it again. Otherwise, if it closes or crashes after
setup has begun to save the group, this version cannot open the vault again. It tells
you that your vault secret is correct and that creating a server was interrupted. The
vault stays locked and its files are kept. Unlocking alone won't create a group.

The full layout described below also covers the older chat mode. Its DMs, additional
groups, voice calls and shared pins are unavailable in this preview.

- **Left rail**; your servers (one icon each), **DMs**, the cross-server **Inbox / News** feed,
  **Server Space** (the orbit icon), **＋** to add one, and **💬** to send feedback
  (a bug report or feature request: **File on GitHub** opens a prefilled issue on the tracker in
  your browser for you to review and submit, and **Copy report** puts the same text on your
  clipboard if you would rather send it another way) + **⚙** for Settings.
- **Updates**; a few seconds after launch Mewtual asks GitHub whether a newer release exists. If
  one does, a card appears bottom right with the release notes and three choices: **Update and
  restart**, **Later** (it asks again next launch), or **Skip this version** (it never asks about
  that one again). Nothing installs unless you press Update, and **Settings → Updates** can check
  on demand, including for a version you skipped.
- **Sidebar**; the server's channels and its member list (with role badges). Owners/admins also have
  a dedicated **Moderation** button. Compact **Storage** / **Connectivity** controls form one bottom
  stack immediately above your profile; DMs omit the server-governance controls.
- **Main pane surfaces**; **Chat · Files · Announcements · Wiki · Events · Studio · Transfers**,
  plus the operations surfaces (**Moderation**, **Storage**, **Connectivity**) opened from the
  sidebar. A DM has no Announcements tab. **Profile** is *not* in the strip; open it from your own
  name at the bottom of the sidebar (or **Settings → My Profile**). On the Gate 6 candidate,
  **Studio** uses saved, collaborative channel documents for flipnotes and scores. An ordinary
  saved edit is provisional until the owner confirms its checkpoint; an explicitly local-only
  draft is not shared history. Keep uncertain Save requests for their exact retry.
  Click one to switch. If that list feels like a lot, **Settings → Feature Guide** is a searchable
  map with direct **Open** buttons.
- **Top-bar ticker**; new announcements, wiki changes, events, and messages that notify you crawl
  across the full space between **Forward** and **Minimise**. Each item appears only once in an
  unlocked session. Hover or keyboard-focus a headline to pause it; click it to open the exact
  item (including switching server/channel and flashing a message). Non-message headlines use the
  short three-pip news cue configured under **Settings → Notifications**; the **♪** chip in a
  server's **Announcements** header is a shortcut to that server's own switch.

### Studio: flipnotes, sound and music

Open a channel's **Studio**, then choose **new flipnote** or **new score**. Art uses the existing
frame editor. Scores use a paged sixteenth-step grid: choose a recipe or drum, enter the creator's
note hold, and place notes. Conflicts, removed values and out-of-range cells remain inspectable;
unready music is not silently shortened or exported with missing notes.

In a flipnote's **Sound** tab, add a recipe from the existing Jam library and choose the marker's
note and authored hold in milliseconds. You can also explicitly import a local `emoji-sound:v1`
JSON file (4KiB maximum); this is not a shared verified emoji catalog. The **Music** tab links a
Score in the same group/channel. **Play** is local; looping is opt-in. Deafen, leaving a call,
locking, navigation and membership changes stop playback rather than automatically resuming it.

**Publish .pixa** saves a validated immutable animation/audio package, then separately submits
its Studio reference as an ordinary Save. The published blob and the reference Save are different
outcomes; the UI retains a publication acknowledgement if the reference fails. Saved references
can read back and preview/play/download/share their exact package. **Download .pixa** only asks
the browser to save a file; it is not a publication or a native saved-path acknowledgement.
**Save GIF** writes a local visual-only file and reports its real path; it contains no sound.
Scores download/share as `.jamtake`, using the existing take player.

Recovery **Restore** adds absent content without overwriting; **Copy** is an explicit per-item
replacement/removal, not an atomic restore or proof that every conflict alternative was preserved.
Unavailable media remains an honest refusal. Recovery/draft backups are private recovery formats,
not playable `.pixa` files. Direct Closing Save and unfinished native repair controls remain unavailable.
Gate 6 is owner-accepted. Global/shared-deck PIXA viewing remains unavailable; audible hardware
and two desktop UI release observations need separate evidence. See the
[current acceptance ledger](GATE7-ACCEPTANCE.md) and [UI contract handoff](GATE7-UI-HANDOFF.md).

### Server Space

- Open the 360° server room from the rail's orbit button or with **Ctrl/Cmd+O**. Drag empty
  space to look around; drag a server to move it; hold on empty space and draw a loop to lasso
  several servers. Drops make room automatically, so icons do not overlap.
- **Billboard signals**; a server whose announcements you haven't read wears a **herald**: a slow
  ripple plus a small **◈ N** count at the billboard's bottom left. The other corners keep their
  own signals (unread chat top right, a mention flare top left, voice bottom right). **Hover** a
  billboard for a small card showing that server's latest announcement; clicking is unchanged and
  enters the server. With motion effects off, the ripple is a static ring.
- Create named **neighbourhoods** in **Settings → Server Space**. Every neighbourhood then
  appears in the panel inside Space, even while it is empty. Press its **＋** to add or remove
  servers, click its name to look at it, or drag a server directly onto its panel row or floating
  label. Adding an unplaced server hangs it in that neighbourhood automatically.
- Press **T** for the server tray; its per-server neighbourhood menu is another way to assign
  one while arranging the room. **Arrange neighbourhoods** gives each group its own region.
- Entering a server uses a short focus-and-zoom transition with an original painted-portal
  sound. Both the zoom and the entry sound can be switched off independently in
  **Settings → Server Space**; the sound also follows the app's global sound preference.

### Right-click menus & keyboard shortcuts
- **Right-click** almost anything for quick actions: a **message** (copy text, quote, copy
  sender), a **wiki page** (open, **post a link to it in chat**, copy link), a **file** (open
  details, download, post to chat, copy address, delete), a **member** (copy fingerprint,
  make/demote admin, remove; owner), or a **server icon** (copy invite, settings, leave).
- **Keyboard**: **Enter** sends, **Shift+Enter** adds a newline; **Esc** closes the topmost
  menu/panel; **Ctrl/Cmd+1–8** switch surfaces (1 chat, 2 files, 3 announcements, 4 wiki,
  5 profile, 6 transfers, 7 events, 8 studio); **Ctrl/Cmd+K** opens the quick switcher for
  channels, surfaces, servers and DMs; **Ctrl/Cmd+L** locks; **Ctrl/Cmd+O** opens Server Space.
- **Going back**; **Alt+←** / **Alt+→** walk the places you have been, the way a browser or a
  file manager does, and a mouse's **thumb buttons** do the same thing. Inside Server Space,
  **Ctrl/Cmd+Z** undoes a layout change and **Ctrl/Cmd+Shift+Z** redoes it.
- The **member list** and **wiki page list** get a search box once they grow; server icons show
  an **unread badge**.

### Searching a conversation
- **Ctrl/Cmd+F** (or the 🔍 in the channel header) searches the open conversation. Matches
  highlight in place; **Enter / Shift+Enter** (or ↑ / ↓) step through them, with an _n / m_
  counter. **Esc** closes it.
- **Filters** (the button in the search bar, or **Ctrl/Cmd+Shift+F** to open straight into it)
  narrow it further; they combine, and they work **with or without** any typed text:
  - **In**: this channel (the default), **all channels** in this server, or one you pick.
  - **From** a member · **Mentions** a member; both are type-to-filter boxes: start typing a
    name, pick with ↑ / ↓ + Enter or a click, empty the box to drop the filter.
  - **When**: **After** / **Before** a date, with **Today** / **7d** / **30d** shortcuts.
  - **Has**: image · video · audio · file (a non-media attachment) · link.
  - **Is**: reply · has replies · pinned · edited · mentions me · from me.
  - **Reactions**: any · ones you reacted to · a specific emoji.
  - **Match**: **Aa** for case-sensitive, **Whole word** to stop `cat` matching `catalogue`.
- **Sort** the results **oldest / newest first**, by sender **name (A–Z)**, by **most reactions**
  or by **most replies**. The result list under the filters shows each hit (channel, sender,
  time, snippet); clicking one jumps to it; **including into another channel**, which keeps
  the search open so you can carry on stepping. ↑ / ↓ follow the same order.
- Search covers the messages **loaded** for the conversations in scope; the backlog you've
  pulled, not the whole of history that other members still hold. Channels other than the open
  one are read once when you set the scope, so a message posted there mid-search shows up after
  you reopen the search.
- Mentions are matched on the **name in the marker**, so a member who has since renamed matches
  under the name they were mentioned by.

### Channels
- Every server starts with **#general**. Create/join a channel by typing its name into
  **join #channel…**. Anyone who opens the same name lands in the same channel.
- A **dot** marks unread. Opening a channel pulls its **backlog** from another member.
- Members connect at different times, so a message written this morning can reach you tonight
  and sort into history you had already read. Those rows get an **arrived late** divider and a
  hairline, and the channel header shows **↑ N arrived late** to jump to the earliest; a row is
  forgotten once it has actually been on screen in front of you. The marker is on by default and
  is yours alone, per server: **Settings → Appearance → Missed history**.
- Long channels initially mount only the latest messages so scrolling and new arrivals stay
  responsive. Scroll to an edge or use **Load older/newer messages**; search, reply and unread
  jumps mount a bounded window around their target automatically.
- Per-channel drafts and read positions are encrypted in the local vault. They survive a normal
  restart, are cleared from memory when you lock, and are never copied into plaintext browser
  storage. This continuity is local to this device; it is not synced to other members.

### Profile message studios
- Custom message frame backgrounds are temporarily disabled in live chats while their rendering
  cost is investigated. The studio, preview, and saved profile choice remain available, so no
  configuration is lost; message arrival choices are unaffected.
- Open **Profile** (or **Settings → My Profile**) for the **Message Frame Studio**. Pick a
  surface and one of five chassis, then build an ordered stack of scan, pulse, trace, and flicker
  layers. Each layer can be tuned, reordered, temporarily disabled, reset, or removed. Scan uses
  one shared top-to-bottom sweep across the visible message stack and appears only inside frames
  whose authors enabled it; Trace follows the bottom edge of the message box. Tune opacity and
  signal-edge strength while the side preview renders the same layered chat
  markup. Consecutive messages from you share one continuous frame without overlapping layers,
  and the frame adds only a small inset around the text rather than widening the message lane.
- **Message Arrival Studio** on the same card chooses how newly received posts from you arrive:
  still, glide, fly in, pop, or drift. Duration, travel or scale depth, starting visibility, entry
  direction, and response curve are configurable. It affects only genuinely new rows from your
  profile, not another member's posts or history when a channel opens. The side preview loops the
  draft and offers **Replay** so the short entrance can be checked immediately.
- These choices travel with your server profile. Under **Settings → Appearance**, the local
  **arrivals** control still works: disabling it suppresses every member's entrance on this
  device. The **Flatten other members' custom message frames** checkbox beside it is greyed out
  for as long as frames are paused, and reads *"Custom message frames are temporarily disabled in
  live chats"* instead; there is nothing to flatten while nobody's frames render. It comes back
  with the feature, and neither control ever changes what other members see.

### DMs, friends, Inbox & News
- Open **DMs** from the left rail to create a private 1:1, redeem a friend code, sort friends by
  recent/activity/reconnect, or accept an authenticated friend request from someone you share a
  server with. A DM is its own encrypted two-member server, keeping that identity unlinkable from
  your other communities.
- Open **Inbox** for every message that mentions you or replies to you across all servers and DMs.
  Switch it to **News** for recent announcements and upcoming events across your communities.
- In **News**, every announcement you haven't read is highlighted in the list, and **Mark all read**
  clears them across every server at once. **Filter chips** (**All · Announcements · Events**, plus a
  server picker once you're in more than one) narrow the list, a **Pinned** section carries each
  server's latest pinned announcement, and clicking any row lands on the exact post and flashes it
  rather than just opening the surface.
- The rail's **Inbox** badge counts your outstanding mentions plus each unread announcement. Events
  never raise it; an event's time is when it *starts*, not when it was written, so it can't honestly
  be something you haven't seen. The ticker and the news cue still announce event changes.

### Notification sounds

- **Settings → Notifications** has a device-wide sound master plus separate **Messages**,
  **Mentions & replies**, and **News ticker** switches. Each category can use its built-in cue or
  a local custom MP3/WAV/OGG/WebM/M4A/AAC/FLAC file (up to 8 seconds / 384 KiB).
- Open **Server settings → Notifications** to leave each category on **Inherit global**, force it
  **On/Off for this server**, choose the built-in cue, or import a custom tone just for that
  server. Both panels show the effective enabled/disabled state and tone source.
- Voice-room banners remain individually switchable per server on that page and use the server's
  effective **Mentions & replies** tone. All custom files and preferences stay on this device;
  they are never sent to other members.

### Rich text, links, emoji & text effects
- **Markdown** works: `**bold**`, `*italic*`, `` `code` ``, lists, `> quotes`, links.
- **`[[Page Name]]`** links to a wiki page, and **`[[Page Name|shown text]]`** links it under
  different text (click to open; a **red** link means it doesn't exist yet; click to create it).
- **`:code:`** inserts a custom emoji (see Files → emoji below). The 😀 button in the
  composer opens a picker.
- **Link cards**; a reference that sits **on a line of its own** unfurls into a small card
  showing what it points at: the opening of a wiki page, a file's size and who shared it, a
  announcement's text, an event's time and description, plus a picture where there is one. A
  reference written *inside* a sentence stays an inline chip, so your prose isn't broken up
  (and a bulleted list of links stays a list).
  Clicking a card opens the thing it describes; right-clicking one offers its actions.
- **Text effects** work in chat (including edits), profile bios, announcements, wiki prose,
  and event titles/details. Highlight some words and the floating **Aa** strip appears above
  the selection. Its previews show the real effect, ordered by the effects you apply most on this
  device; hover one for a plain-language explanation and click it to apply. **+** unfolds the
  whole catalog in place as a sectioned, searchable grid (it opens below the selection when there
  is no room above). The **Aa FX** button beside each editor opens the full catalog dialog even
  when nothing is selected.
- The copyable form is `[fx:cyber]signal online[/fx]`. The catalog includes shaky and wavy
  motion, rainbow sparkles, one-shot Speakese that pops in letter by letter with phoneme-varied
  voice blips, The Red Truth's sharp metal strike and rising/falling noise-wash entrance,
  entry-shed petals on Perfect Cherry Blossom, a glyph-scrambling Decrypt, Heartbeat, and Jelly
  in Motion; angry flame, gloom, Frost, gold Legendary, Whisper, and Void in Mood; cyber and CRT
  signals plus Hologram, Neon, Corrupted, and a click-per-letter Teletype in Signal; a Utility set
  of click-to-reveal Censored and Blur spoilers, Highlighter, keycap Key, pill Tag, Fine print,
  Shout, and Spaced; and a broad set of named pride flags. Catalog sections fold shut and stay
  that way until you reopen them; searching opens every matching section. The catalog's copy
  button makes markup easy to move between
  surfaces without memorising it. Existing `[fx:animalese]...[/fx]` posts still render as Speakese.
- Under **Settings → Appearance → Message text effects**, choose **Full**, **Low**, or **Plain**.
  Full effects can animate, respond to the pointer, and play quiet effect audio. Low keeps static
  colour/type cues but has no movement, pointer response, petal shedding, or effect audio. Plain shows
  ordinary text. Your operating-system reduced-motion setting forces Low, and censored or blurred
  text remains concealed in every mode until you reveal it. Utility effects are static everywhere.
- The ten original quick effects have defaults from **Alt+Shift+1** through **Alt+Shift+0**;
  **The Red Truth** uses **Alt+Shift+R** and **Perfect Cherry Blossom** uses **Alt+Shift+C**. Open
  **Settings → Keybinds → Text-effect shortcuts** to change, clear, or reset any effect's binding,
  including every pride variant. Bindings are local to this device and require Ctrl/Cmd or Alt,
  so ordinary typing is never captured.

### Sharing media (drag-and-drop embeds)
- **Drag an image, video, or audio file onto the chat box** (or use the 📎 button) and it
  **embeds inline** in your message. The same works in the Announcements composer and the Wiki
  editor. Embedded files are stored in the fileshare (under `embed/…` or `wiki/<page>/…`).
- **Click an embedded image to view it full screen**; Esc or a click outside closes it, and
  **Actual size** switches between fit-to-window and 1:1. **Right-click** an image for
  **Properties** (size, type, who shared it, where it's used), **Download**, its address, and
  the message's own actions.
- **A link to one of the supported services, on a line of its own**, becomes a player card. Seven
  hosts are allowed to render one: Spotify, YouTube, SoundCloud, Vimeo, Mixcloud, Apple Music and
  Bluesky. By default none of them loads by itself: you get a chip naming the service, and clicking
  it is what contacts them.
  **Settings → Chat & Media → Load these cards without asking** turns the chips off and lets them
  open on sight. It is one switch covering all seven, not a per-service or per-server choice, and it
  applies on this device everywhere; a service added to the list in a later build is covered by the
  same switch without being asked for again. The trade is that each of those companies then learns
  your address and what you are looking at for every such link that scrolls past, with no way for
  them to tell it was not you who chose it. Either way the frame keeps talking to the service for
  as long as it is on screen, so it unloads when you scroll away, switch to another
  tab, or minimise the window, and comes back when you return. A Spotify card usually plays a short
  preview: full tracks need that device to be signed in to Spotify Premium. A link written inside a
  sentence stays an ordinary link.

---

## 5. Connecting across a network

### Who carries the traffic (step 2 of founding)

The v0.20 founding form offers two ways for group members to reach each other.
The Chat V2 alpha.21 preview creates a Friend mesh.

- **Friend mesh** lets reachable members connect to one another. A member that holds missed
  messages can help another catch up after the founder goes offline. The group can keep working
  with a partial mesh. Direct connections expose the peers' IP addresses to each other.
  Devices on the same LAN can connect using a reachable LAN address.
- **Community node** (a decentralised server you run); everyone connects through an always-on
  machine of yours. It forwards encrypted traffic, keeps members' addresses from each other, and
  serves signed snapshots so catch-up works when nobody else is online. It holds no group keys,
  but its operator sees who is a member, who talks to whom, when, and how much. A removal holds
  rather than depending on goodwill. Best for bigger communities and people you don't know.

Picking **Community node** reveals **Your node's address** and the **Found server** button stays
disabled until you fill it in; set the node up with `catcomsctl relay` (below) and paste the line
it prints. If you don't have a node yet, the pane says so itself: pick Friend mesh instead.

**Chat V2 alpha.21 preview.** In Friend mesh, the founder approves membership
changes. Connected members can talk, exchange files and calendar events, and edit the same Wiki or
Studio score while the founder is offline. Two members who have only connected
to the founder still need a route to each other. This preview currently requires
the contact controls for that first direct connection. Once connected, members
catch up automatically on the data their sharing settings allow. Members can also add
or remove their own emoji on a shared announcement while the founder is offline.
A group with just its founder can work locally.

### Addresses (Advanced: connectivity)

Under the two cards, the **Advanced: connectivity** fold holds the optional address fields.
How others reach you:

| Where the other person is | What to enter |
|---|---|
| **Same machine** (a second app window) | Not possible; one machine holds one vault, one process (§1). |
| **Same Wi-Fi / LAN** | Your **LAN IP** (e.g. `192.168.1.5`) in *Known address*. |
| **Over the internet (port-forward)** | Your **public IP** (or `host:port`) in *Known address*, and forward that TCP port. |
| **Over the internet (automatic)** | Leave the fold's fields blank; Mewtual tries UPnP, IPv4 PCP/NAT-PMP, and IPv6 PCP firewall pinholes on its stable port. |
| **Over the internet (mapping unavailable)** | A **relay**; see below. |

Find your LAN IP with `ipconfig` (Windows) / `ip addr` (Linux). The invite carries every
address you advertise; the joiner dials all of them and the one that works wins. If you leave
the fields blank, Mewtual also gives UPnP IGD, IPv4 PCP/NAT-PMP and IPv6 PCP a chance to obtain
TCP and UDP/QUIC routes from a cooperative home router. On IPv6, PCP opens the router firewall for
the exact global listener address rather than translating it. This is best effort: a mapping still
needs AutoNAT verification, and double NAT, CGNAT or an upstream firewall may keep it unreachable.
The Connectivity assistant shows which protocol/transport answered and preserves its failure
reason (including a non-public/CGNAT upstream address or a missing IPv6 gateway). “IPv6 pinhole
granted” is deliberately not “reachable”: the host firewall, an upstream firewall, or the other
peer's IPv6 connectivity may still fail. When a lease expires, its verified mapping state and any
mapping-derived/NPTv6 address are withdrawn from the live bootstrap and peer record. A matching
global listener address can remain as an unverified candidate because the IPv6 address itself is
still configured even though its router pinhole closed. The next invite displayed reflects that
current state. A signed code
you already copied cannot be rewritten, so relay/rendezvous fallbacks still matter.

The server's network identity and port persist across restarts. Opening **Server settings →
Invites** refreshes an unused invite when its reachable-address set has changed. Generate a new
invite after the previous one is consumed, or whenever you want to deliberately replace it.
Ordinary founder invites expire after one hour; standing switchboard routes inside an assisted
invite expire much sooner.

In v0.20 Friend mesh, the original inviter is one of several possible routes. Mewtual keeps the newest signed
IPv4/IPv6 candidate record for each member, polls a bounded sample of known connections through
authenticated peer exchange, and retries unavailable members with increasing randomized delays.
A newly signed address update is tried immediately. Any reachable member can supply the current
records for the rest of the group, so reconnecting through one member is enough to start healing
the address book and catching up missed messages. “Offline” in the roster means this device has no
live authenticated connection from your current vantage point; another member may still reach it.
Mewtual also watches the operating system for route and IPv4/IPv6 interface changes. Moving between
networks or receiving a new dynamic address normally republishes a fresh signed record after a
short settling delay, without restarting the app. A roughly-minute check remains active in case the
operating system notification is unavailable or missed.

Mewtual does not keep probing every historical public IP forever. Dynamic addresses can be
reassigned to another subscriber, so the latest signed record replaces withdrawn addresses while
retaining all IPv4/IPv6 routes that member currently advertises. If every member has only stale
routes and there is no reachable rendezvous, relay, switchboard or out-of-band reply, the group
cannot discover a new address from nothing.

### Two-way connection reply

If none of the inviter's routes answers, the join screen can produce a
`mewtual-reply-v1:` code for the next 60 seconds. Send it back through the same human chat and keep
both applications open. The named inviter pastes it into **One-time connection help**, in the
**Connectivity assistant** (the sidebar's **Connect** button, under the channel list); the same
box also sits under **Server settings → Invites**, as *"If their join fails: meet in the middle"*.
An eligible current member that is already connected to that inviter can do the same. Mewtual validates at most four public TCP/QUIC candidates and repeatedly dials
them. Every callback must prove possession of the code before the joiner sends its bearer invite or
KeyPackage, and only the invite's named inviter can sign the Welcome.

This is signalling and NAT punching, not a relay. It often helps QUIC through ordinary home NAT,
but requires overlapping 60-second sessions and cannot reliably cross symmetric NAT or CGNAT.
Anyone who saw the original bearer invite can also make a valid reply, so replacing a different
active joiner requires explicit confirmation.

### Member switchboards

An established group can use a reachable current member as a short admission bridge without a
Mewtual-operated server. Hosting is **off by default** and is enabled per device/server in the
**Connectivity assistant** (the sidebar's **Connect** button), under **GROUP HOSTING**: the
button reads **Offer to host from this device**, and **Stop hosting** once it is on. It is greyed
out on a device whose own routes don't qualify, and says why when you hover it. A standing host
publishes a two-minute signed
candidate offer. Fresh assisted invites can endorse up to three such members; when a recipient
pastes one, Mewtual previews the fallback and asks permission before contacting any member after
the direct attempt fails.

The switchboard forwards only the bounded admission exchange to the invite's named inviter, then
applies the same MLS Add before it becomes the new member's first encrypted sync path. It cannot
admit someone or forge/read the inviter-signed Welcome. It is already a group member, so helping
grants no additional content access, but it learns the joiner's IP address/timing and spends
bandwidth. Assisted invite recipients learn the host's stable device/transport identities and
advertised candidate addresses. Turning hosting off refuses new forwards immediately; cached or
already-copied offers can remain dial-visible only until their short signed deadline.

A signed offer is not proof that its address currently works. Switchboards help only once a group
has a reachable third member. If the founder and first joiner are both unreachable, they still need
a public IPv6/manual/router mapping, a configured relay, or another mutually reachable third party.

### Using a relay (no port-forwarding)

A relay is a helper node on a reachable host that forwards **encrypted** traffic between two
peers behind NATs. It is **zero-knowledge**; it only routes ciphertext.

1. On a reachable host, run `cargo run -p catcomsctl -- relay --port 4000`. It prints its
   address, e.g. `/ip4/203.0.113.9/tcp/4000/p2p/12D3KooW…`.
2. When founding, paste that line into **Relay node** (inside **Advanced: connectivity**) if you
   chose Friend mesh, or into **Your node's address** if you chose Community node. The field the
   pane shows follows the choice you made in step 2.
3. Share the invite as usual; your friend joins **through the relay from anywhere**.

### Using rendezvous discovery

A rendezvous node helps members find one another without putting a member's hard-coded address in
the invite. Set a default under **Settings → Network**, or paste one into **Introducer node**
under **Advanced: connectivity** while founding (which is also saved as your default). The desktop
registers the founder, discovers them when a valid invite is pasted, and keeps re-registering after
the join so members can reconnect after a restart. The rendezvous sees opaque namespaces and
network metadata, not group keys or plaintext. It is not a public directory: the invite is still
required and remains single-use.

---

## 6. Files, folders & custom emoji

The **Files** tab is a folder browser:

- **Share a file here** uploads into the current folder; **＋ new folder** organises them.
  Uploads (everywhere: files, chat, announcements, wiki) show **toast notifications** for each step,
  and sharing a file whose **content already exists** on the server reuses the existing copy
  instead of storing a duplicate.
- **Click a file to open its info pane (Properties)**; a preview (for images/video/audio),
  whether it's already on your device or will be fetched from a peer, who uploaded it, its
  size, type and folder, plus a **Download** button. Owners and admins also get a two-click
  **Delete** there (deleting unlists the file for everyone; members who already downloaded it
  keep their copy). You can also **right-click any embedded image/video/audio or file chip**
  in chat, announcements, or a wiki page and pick **Properties**.
- Properties also shows **Circulates until**; every shared file gets a **30-day circulation
  window**. Today this date is displayed only: nothing acts on it yet. The uploader or an
  owner/admin can switch a listing to **Never expires**. A file **embedded in a wiki page never
  expires** either (marked 📌 in the file list); and **Used in** lists exactly where the file
  appears: the wiki pages (click to open) plus chat/announcement reference counts. Circulation
  is about the server as a whole; it is not a promise that your device keeps the bytes (see
  **Cache on this device** below).
- Files are **end-to-end encrypted**: stored as ciphertext under a per-group key, sealed at
  rest, and only members can open them.

### Cache on this device

Files you open, play or save stay in an encrypted cache on this device, so they show again
without fetching, and this device can send them to other members who ask. A download joins the
cache only once it has been saved to your folder; one still in progress, or one you remove from
Transfers, does not. Each server has its own
**cache limit on this device**, set in **Server settings → Storage** (1 GiB to 1 TiB, or no limit;
5 GiB unless you change it, or more if the cache was already bigger when you updated).

- When the cache is over its limit, the files **shared longest ago leave first**; when you last
  opened a file does not matter. Anyone who still has a file that left can send it again.
- These always stay: files you **Keep**, files **you shared from this device** (signed uploads;
  very old unsigned ones are not covered), files **Studio** work still uses, files opened, played
  or transferring in the last ten minutes, and unfinished downloads.
- **Never expires** and wiki embeds keep a file in circulation, but they do not stop your cache
  from dropping it. Use **Keep** to hold a copy here. A checked Keep copy replaces the cache's
  duplicate, so releasing that Keep copy removes the file from this device.
- The status bar shows the open server's **cache** bar. Past 90% it turns amber and says how many
  files are **leaving soon**: the files the next tenth of the limit would push out. Click it to
  change the limit. Lowering the limit below what is cached asks first, then removes the oldest
  files straight away.
- Without a check that someone else still has a file, a small limit can drop the last copy any
  member has. Your own uploads are never dropped, which covers the usual case.
- **Leaving a server** removes its cached files, Keep copies and unfinished downloads from this
  device after a confirmation that names them (or says it could not check), and reports the
  space freed. Files saved to your folders are untouched, and anything Studio still uses stays.
  If some files cannot be removed, Mewtual tries again after the next unlock; if the server's
  files are in use again (you rejoined), they stay.

**Custom emoji** live in the `emoji/` folder. Add one in **Server settings → Emoji & Stickers**:
type a `code`, choose its display size and upload an image. Then anyone types `:code:` to use it.

### Saving a file to your computer

**Download** saves into your Downloads folder; **Save as** lets you pick the folder and name. While
a file is being written it sits beside its final name as `<name>.mewtual-part` (or `<name>.part`),
and only a fully verified file ever gets the real name. On most local drives an interrupted save
(Lock, Pause, closing the app) can be **resumed** later from the Transfers list.

In **Transfers**, each file you are downloading or saving has one row, grouped as **Needs you**
(something stopped and waits for your choice), **In progress** and **Saved**. A row shows how much
has arrived or been written, such as "3.1 MB / 12.4 MB" and "12 of 40 chunks", and a short
sentence when it needs you (elsewhere that sentence is the tooltip of the small symbol before the
name). Its controls sit on the name line: the main action as an icon (green play to resume, pause,
retry or save, or a folder to **Show in folder** on a saved file), a **⋯** button with every other
action (Save as, Save new copy, Save another copy, Keep), and a red **✕** to **Remove** (or
**Clear** a saved row). Every icon has a tooltip and a name for screen readers, and the ⋯ menu
works from the keyboard. **Remove** asks you to confirm first, because it deletes the progress and
any partly saved file Mewtual created; on a row that is already being removed, ✕ simply tries
again.

Where it works:

- **Resumable:** NTFS on Windows (ReFS also works but is not verified); ext4, xfs, btrfs, f2fs and
  tmpfs on Linux when they record file creation times; local APFS or HFS+ drives on macOS (not
  verified yet).
- **Saved, but not resumable:** network folders (SMB shares, mapped drives, NFS) and other
  filesystems Mewtual cannot identify. An interrupted save there starts again. On Linux and macOS
  a network or FUSE folder that cannot make hard links fails only at the end of the save.
- **Refused before anything is written:** FAT and exFAT drives (many USB sticks and SD cards),
  because they cannot make the link Mewtual publishes a finished file with. On Linux, saving also
  needs `/proc`, which every normal desktop has.
- **Cloud folders** (OneDrive, Dropbox and similar) work, but the provider uploads the partly
  saved file as it is written.

Mewtual only ever deletes a partly saved file it can prove is its own. On Linux and macOS it
deletes nothing automatically in a folder that other accounts on the computer can change, nor on a
network or FUSE drive; it says so, and you can delete the leftover `.mewtual-part` or `.part` file
yourself. A folder that gives your own per-user group write access (a umask of 002) still counts
as yours on Linux when the system's account files show that nobody else is in that group and no
access list gives anyone else write access; if that cannot be shown (for example accounts that
come from a directory service, or Mewtual running in a container), and always on macOS, Mewtual
treats the folder as shared.

Once a file is saved, Mewtual drops its private encrypted copy and remembers where the file went
on this device, for each server: the **Saved** group lists your finished saves, newest first, with
the date and whether the file went to your Downloads folder or another folder. These rows survive
restarts. When Transfers is open Mewtual checks each listed file, read-only, and says when it is no
longer there or a different file now has its name. These rows use the same controls as the others:
the folder icon (**Show in folder**) opens your file manager with the file selected after the same
check; once the file is gone, the main icon is **Save again** instead, which saves a fresh copy
(while the file is still shared); **⋯** offers **Save another copy**; and the red **✕** is
**Clear**, which only forgets the row without asking (the file stays where it is). Files saved to a
network folder, or by a save that could not be resumed there, are listed but cannot be checked.
Files you have saved show a small **Saved** mark in chat, in the Files list and in the file details;
the mark comes from this list and says what this device recorded, not whether the file is still
there. Saving the same file twice makes two copies and two rows. Leaving a server forgets its list;
the saved files stay where they are.

**Remember saved files** (Server settings → Storage, on this device, for that server) sets how
many saves the list keeps: 16 to 4096 files, 256 unless you change it. When the list is full, a
new save makes Mewtual forget the oldest entry. Choosing a lower number forgets the oldest entries
beyond it; Mewtual tells you how many before you confirm, and the files themselves stay where they
are. A higher number keeps every entry. With very long folder paths the list may keep somewhat
fewer entries than the number, since it also has a size limit.

**Replace my older saved copy** (Settings → Chat & Media → Saved files, off by default, on this
device for every server): when you save a file again, Mewtual replaces the copy it saved before,
if it can prove that copy is its own and still unchanged (same file, same content, one name, not
read-only, in the same folder as the new copy) and the new copy is still there. When you saved
with one click from the chat or Transfers (straight into Downloads), the new copy then takes the
old name; a name you typed in **Save as** is kept, and so is the name of a save that was
interrupted and then resumed. If the older copy cannot be proven (it was changed, renamed, is
read-only, has another name, sits in another folder, is a cloud placeholder, or on Linux and macOS
it or its folder can be changed by other accounts), Mewtual keeps it, saves the new copy beside it
as usual and says why. Replacing removes the old copy as a whole,
including any tags or other properties another program added to it.

A **Saved** row of the older kind, with its private copy still kept, appears only when the tidy-up
after a save did not finish, for example when the temporary `.mewtual-part` name could not be
removed yet, or the app was locked or closed at that moment. Such a row keeps its private copy until
you clear it, and clearing it also forgets the copy from the list. When
Transfers is open, Mewtual checks the file of each Saved row. If it is no longer there, or a
different file now has its name, the row says so and offers **Save again**, which saves a new copy
from that private copy under a free name. If the file could not be checked (the drive is unplugged,
for example), the row still says Saved and adds that it could not check. **Show in folder** opens
your file manager with the saved file selected (on Linux, its folder), after the same check.
**Clear** on a Saved row checks the file once more first: it clears at once only when the file is
still there, and otherwise asks you to confirm, because the private copy may then be the only one
left. If Mewtual cannot finish removing a file it created for a save (the folder is unplugged,
for example), its ⋯ menu offers **Keep the file** when every part of that file had been written,
or **Keep partly saved file** when not; either leaves the file where it is and drops the row.

If you choose **Save as** for a file and its save has not started yet, Mewtual remembers that
place. The file's save item in the chat and file menus, the image viewer and the file pane then
reads **Save to chosen place** instead of **Download** until that save begins.

### What loads by itself, and how big it may be

**Server settings → File Trust** carries two separate things that both answer "what may files do
here". The first is a **server** rule, the second is **yours alone**.

- **Largest file members may share**; the owner or an admin sets a per-server cap, and everyone
  is held to it. The page names the current figure and the range the protocol can carry. Raising
  it lets members commit each other to bigger downloads. Lowering it does not withdraw files that
  were already shared. Members who can't change it are simply told what the limit is.
- **Automatic fetch and decoding on this device**; three modes decide what a surface may fetch
  and hand to a decoder *without a click*:
  - **On demand**; nothing loads until you click it.
  - **Media only**; pictures, audio and video from the group load, and everything else waits.
    **This is the default**, because it is what most people mean by "show me the pictures".
  - **Everyone**; every member's shared file loads. External URLs stay click-only regardless.
- **Per-person overrides** sit under the modes and beat whichever mode is set: **Always load**
  fetches that person's files even under On demand, **Never load** keeps them click-only even
  under Everyone. Both are addressed to a full device identity, not a display name.
- This choice is local and vault-sealed. It does not endorse anyone to anybody else, nobody is
  told what you picked, and it never blocks an explicit Load, Play, Open or Download.
- Be aware what the default buys: an allowlisted type, a matching container signature, an
  authenticated ciphertext and a verified content id together prove the bytes are the ones the
  sender meant to send. None of them prove that *decoding* them is safe, and a current member can
  mean to send something hostile. Move to **On demand** if that trade isn't one you want.

---

## 7. Wiki, announcements, events & calls

- **Wiki**; collaborative pages, each written in **Markdown or Wikitext** (a per-page
  `md / wiki` switch in Edit mode, shared with every member; wikitext gives you
  `== headings ==`, `'''bold'''`, `{| … |}` tables, MediaWiki-style). `[[links]]` between
  pages (with `[[Page|display text]]` piping, in chat too); pages with **3+ headings get an
  automatic Contents box** (`__TOC__` forces it, `__NOTOC__` hides it); hover a heading in
  Read mode to **edit that section**; `#REDIRECT [[Target]]` pages forward readers; a **What
  links here** list; **rename/delete** in the page header; an editor **toolbar + live
  preview**; drag images/video/audio into the editor (or use the toolbar 📎) to embed them
  **at the caret**, and the toolbar's **+ insert** opens the same picker as the chat composer
  (link/embed shared files, announcements, other pages, events). Files embedded in a wiki page
  are **pinned; they never drop out of circulation**. The **?** button shows in-app
  formatting help. Same-page edits from two members merge character-by-character.
- **Infobox**; the summary card that floats at a page's top right, Wikipedia-style. Write one
  `{{Infobox …}}` block (the **▤** toolbar button drops the skeleton in), with `| key = value`
  lines: `title`, `image` and `caption` are the card's own chrome, every other line becomes a
  labelled row **in the order you wrote them**, and a line with an empty value becomes a
  section band. Values take the usual markup: `[[links]]`, `:emoji:`, bold. The picture must be
  a real embed (drop a file in the editor or use **+ insert**, then move the marker onto the
  `image =` line), which is also what keeps it **pinned** so it never expires. One infobox per
  page, and it works the same in Markdown and Wikitext pages.
- **Organising pages**; put `/` in a page name (`Guides/Setup/Linux`) and the sidebar nests
  it under **collapsible folders**; the standard wiki-subpage scheme, so the page list never
  becomes one giant flat wall. Folders are just shared name prefixes: nothing extra to
  create, and a folder disappears with its last page. The search box still matches full
  names.
- **Page history**; every page has a **history** button (page header): each revision with
  **who wrote it, when, and what changed** (a line diff against the previous revision), plus
  renames, deletes, approvals and rollbacks. Select a revision and **restore this version**
  to roll the page back; a restore is recorded as a new revision, so nothing is ever erased.
- **Edit review** (optional, per server); an owner/admin can set a **review window** (1–30
  days) in the wiki sidebar's **Review** section. While it's on, a plain member's save
  becomes a **pending change**: the page stays as-is until an **owner/admin approves it**
  (it publishes immediately) or **declines it** (recorded in history, never published).
  **Unreviewed changes auto-publish when the window lapses**, so an absent moderator can't
  silence the wiki forever. Admins see the queue (with diffs) under **Review** above the
  page list; authors see an "awaiting review" note on the page. While review is on,
  rename/delete are owner/admin-only, and files embedded in pending edits stay pinned.
- **Announcements**; a per-server feed of short community updates, with the same rich text, text
  effects and media embeds as chat. **Who may post** is the first chip in the surface header: the
  **owner and admins** by default, and an owner/admin can click it to switch that server to
  **anyone may post**. The setting travels with the server like the wiki's review window, and it is
  the same honest-client enforcement as deleting a message (§8), not a key-level permission.
- **Reacting, editing, pinning**; anyone can **react** to an announcement (the chat emoji picker,
  server custom emoji included); its **author** can edit it, which shows the same edited mark chat
  uses; the **author, the owner or an admin** can delete it; and an owner/admin can **pin** posts
  into a highlighted block at the top of the feed. A **NEW** divider sits above the announcements
  you haven't read and the surface's tab carries their count; opening the surface marks them read.
  The header's second chip (**♪**) turns this server's three-pip news cue on or off for you; it's
  the same **News ticker** switch as **Server settings → Notifications**, just closer to hand. It
  stays on this device and no other member sees or shares it.
- **Events**; a per-server calendar (**Ctrl+7**). Any member can add one with a title,
  start/end time, description and an optional **image**; the image is shared like any other
  file and shows on the event itself and on every link to it. The event's author, an owner or
  an admin can delete it. Upcoming events also appear in the cross-server **News** feed.

### Voice, video & shared play

- Choose **Join voice** in a chat channel's header. Voice rooms belong to channels and remain
  active while you move around the app. The call stage provides mute/deafen, per-person volume,
  input/output device selection, camera and screen sharing.
- **Push to talk** is under **Settings → Voice & Calls → Microphone**. **Open** keeps the
  microphone live whenever you are unmuted; **Push to talk** opens it only while a key is held.
  Set the **Talk key** first (the mode can't be picked without one) and **Clear** returns you to
  Open. It works while Mewtual has focus and deliberately does *not* register a system-wide
  shortcut, so a key you hold while playing something stays that game's key. Muting still
  silences the microphone whatever the key is doing.
- **Instruments** opens Keys and Pads surfaces that also accept computer-keyboard or Web MIDI
  input; notes and drum hits are shared live with the room. In Pads mode, MIDI uses the General
  MIDI drum notes for kick, snare, rim, clap, hats, toms, ride and crash. A shared **metronome**
  gives the room one grid to play against, and a patch editor shapes your own sound (oscillator,
  filter, ADSR envelope) and announces the recipe so everyone hears you the same way.
- **Takes**; the **TAKES** fold on the instrument panel records what the room is playing. A take
  is the note events everyone is already hearing, not audio. Pressing **REC** starts recording
  straight away; nobody else is asked first, and nobody else can stop it. What the room does get is
  visibility: while it runs, the whole room is shown that a take is being recorded. If the set of
  people in the call changes, the take pauses, because a take's participant list is part of what it
  claims to be; you can then stop it or put the original set back. **STOP · KEEP** keeps a take
  and **DISCARD** throws it away; a
  **N lost** chip is shown when events went missing in transit, and the take keeps the holes
  rather than hiding them. Kept takes can be renamed, replayed locally through your own synth
  (nothing is re-sent), saved as **sheet music** (an SVG in your Downloads folder), or shared into
  the encrypted fileshare as a `.jamtake` that the Jukebox can then queue. **Anything you do not
  share dies with the call**; the fold says so, as *"N kept · end with the call"*.
- The **Jukebox** queues
  audio or saved jam takes already circulating in the server's Files area, so it does not upload a
  second copy. Its local volume slider applies equally to ordinary media and synthesized jam-take
  playback. Whoever pressed last is the DJ and
  everyone hears the same position; the deck's own play button starts the queue from the top, and
  a track comes off the queue once the room has heard it through. **Add from share** can be
  narrowed to audio, video or takes. A video plays on the deck's own screen in the voice stage, or
  full size in the focus view; audio needs no picture and plays with the deck folded or the stage
  collapsed. The same panel's **LINK** tab queues a track by link instead of from the share:
  **YouTube, SoundCloud and Vimeo**. It works differently in one way worth knowing: nothing is
  shared through the server, so it uses none of your fileshare and cannot expire out of it, and
  everyone who plays it fetches it from that service themselves after being asked. The room still
  shares one transport, so play, pause and skip move everybody together. A SoundCloud track plays
  with no picture, like any other audio.

  Only those three can be queued, and the reason is the same for the rest: keeping a room together
  needs a player that will take a seek and say where it has got to, and the others do not offer
  both. Spotify additionally only plays a preview of about thirty seconds unless that device is
  signed in to Spotify Premium. Paste one of those links here and the panel says so rather than
  queueing something nobody can play; in chat they still become player cards.
- A hardware **MIDI controller** is set up under **Settings → Devices → MIDI controllers**. That
  panel lists every input the system reports, says which ones are routed, shows the messages
  arriving in a live monitor, and carries step-by-step setup and troubleshooting help. Controllers
  often publish several ports and only one carries the keys, so **input routing** can pin a single
  port; every connected input is the default. Devices may be plugged in at any time, and
  **Rescan** covers a controller that was still enumerating when the app asked. The same
  controller plays the **melody unlock lock**; the sustain pedal is honoured for the call
  instrument only, because the lock's secret depends on how notes were held.
- Media uses a peer-to-peer WebRTC mesh with authenticated signalling. STUN is configured under
  **Settings → Voice & Calls**; optional personal or server-provided TURN relays still-encrypted
  media when a direct media path cannot be made. Large rooms multiply every sender's upload, so
  the current mesh is intended for small groups.

---

## 8. Moderation, operations & server settings

Owners and admins can open **Moderation** in a server's sidebar. A lane-based activity graph shows
the flow between moderators and members; **View user** narrows both it and the chronological detail
scroll below to messages/events involving one person. Ordinary members do not see or navigate to
the moderation plane; when a kick case needs community input they receive a focused vote card in
chat instead.

- Owners and admins can select individual messages or **Shift-click a range**, enter a public
  reason, and **Warn & collapse** them. Other members see a compact warning marker and can expand
  the preserved message for context. A warning is a signed, immutable snapshot; deleting the live
  post later does not silently erase the evidence. Batch deletion requires a second confirmation.
- A moderator can make a removal case and attach signed warnings concerning that member. Members
  vote **yes/no** in public; the tally is advisory. Only the owner can resolve the case and only an
  owner-authorized MLS removal can actually remove the member and rotate the group keys.
- Signatures and signer attribution are verified when the timeline is read. Moderator authority is
  checked against the current owner-signed roles, so a forged or currently unauthorized entry is
  displayed as ignored rather than treated as policy. See `THREAT-MODEL.md` for the remaining
  honest-client enforcement boundary.

The two compact operations buttons above your profile provide local, evidence-based diagnostics:

- **Storage** verifies every file manifest and referenced encrypted chunk on this device. The first
  visit per server runs once per app process and saves that point-in-time report; revisiting it or
  receiving a file event does not quietly rescan. It breaks the inventory down by media type,
  wiki-pinned content and largest files, clearly separating exact verified ciphertext bytes from
  local/logical size estimates. Chunks of other members' files that this device never fetched, or
  dropped under its cache limit, count as **not cached on this device**, which is normal; only
  chunks missing from your own uploads count as damage. **Repair from peers** is the explicit
  exception to "no fetching": it fetches corrupt chunks and chunks missing from your own uploads
  through the authenticated, content-address-checked member path and replaces the cached report
  after verifying again. It leaves merely uncached files alone (opening them fetches what they
  need). It cannot invent bytes when no reachable member holds them or repair an invalid
  manifest. The same health summary is explicitly available in **Transfers**.
- **Connectivity** opens the **Connectivity assistant**, which explains what this device can
  actually observe: connected members, the current path evidence and existing network settings. It
  does not promise global reachability from a local observation. **Copy diagnostic** provides the
  same bounded report for troubleshooting, and **Retry group routes now** redials by hand. This is
  also where **GROUP HOSTING** and **One-time connection help** live (§5).

**Settings → Diagnostics → Open debug console** opens the in-app console: the frontend and native
log as it happens, in sections (network, voice, storage and the rest) you can filter by level and
by text, with **Copy report** for the view on screen. Its **capture mode** decides how much is kept
in the first place; **Safe** destroys literal addresses before they are ever recorded, and the more
revealing modes say what they add before you turn them on. Prefer the console to the raw log file,
which is not filtered at all (§10).

Right-click the server icon and open **Server settings**:

- The **owner** is the server's founder. Owners can **promote/demote admins** (member list);
  roles show as badges in the sidebar.
- **What roles do today:** the owner is cryptographically anchored (it's the group's MLS
  committer), and an admin grant is **signed by the owner**, so a member **cannot forge** an
  admin role; the badges are trustworthy against tampering.
- **Removal:** the owner can remove a member under **Server settings → Members**. This is a real
  MLS removal: it advances the epoch, rotates discovery secrets and cascades to that member's
  linked devices.
- **What roles do NOT do yet (be aware):** roles are *not* a full access-control system.
  Everyone in a server can read everything in it (they hold the group key); a role does not
  restrict what a member can see. Treat roles as **trusted designation + moderation controls**,
  not a hard content-permission wall.
- **Livery** is the server's published look: its icon, a base palette, and (under the same panel)
  banner, accent, tint, corners, typography, background pattern and a cursor. An owner or admin
  edits it and presses **Publish livery**; **Remove livery** takes it back off. It is step 1 of
  founding, so most servers have one from the start. Whatever the palette, **green, gold and red
  keep their jobs** (presence, mentions, danger). Any member can decline it for themselves under
  **Settings → Appearance → Livery** by unticking *Follow this server's livery*; that is yours
  alone and nobody is told.
- **Badges** are small chips an owner or admin pins beside a member's name; role names are
  reserved, so a badge can never impersonate *owner* or *admin*.
- **Join Log** records every join request *this device* answered since it started, newest first,
  and why each one was refused, matched to the invite you sent by its invite code. The person
  joining is only ever told "rejected", deliberately: the reason is never put on the wire, so
  nobody can probe your invites. It is the other half of that, and it is the page the app tells a
  stuck joiner to ask you to open. Nothing in it survives closing the app.

---

## 9. Multiple servers

You can be in **several servers at once**; the left **rail** shows them.

- **Found** or **Join** adds one and switches to it; **＋** opens the form again.
- A **dot** on an icon means new activity. **Server settings → Leave Server** removes one (the
  server icon's own right-click menu has **Leave** as a shortcut).

Each server is a separate encrypted group with its own channels, members, profiles, files,
wiki, and roles; they share nothing.

---

## 10. What's protected (and what isn't)

**Protected:**

- **Message + file content** is end-to-end encrypted (MLS / RFC 9420) with **forward secrecy**
  and **post-compromise security**. Files are additionally encrypted under a per-group key.
- **At rest:** everything on disk is sealed under your launch passphrase (Argon2id +
  XChaCha20-Poly1305). A stolen disk / copied app-data folder is opaque without it.
- **Membership is invite-only.** Invites are **single-use** and **bound to one device**.
- **Relays are zero-knowledge**; they route only ciphertext.
- **Admin roles can't be forged**; grants are owner-signed (§8).

**Not protected / be aware:**

- **At-rest, not anti-malware.** Encryption protects a stolen disk, not a live compromise;
  while the app runs, keys are unsealed in memory. Same envelope as Signal-desktop. A
  keylogger capturing your passphrase, or malware running as you, defeats it.
- **Lock closes the app command window, not the network node.** Ctrl/Cmd+L clears frontend
  plaintext and native commands refuse reads/mutations until you unlock again, while the native
  actors may stay online to receive encrypted updates. It is not a defence against malware that
  already controls the process or operating system.
- **Metadata.** Peers/relays can observe *that* you communicate (timing, IPs), not *what*.
- **Raw debug logs need review before sharing.** The optional file in **Settings → Diagnostics** is
  not filtered through the in-app console's Safe capture. It may contain arbitrary frontend
  console/error and native app/tracing prose, including names, message fragments, filenames and
  paths, URLs, addresses, identifiers, tokens, serialized objects and stack traces. Inspect the
  actual file and share it only with someone you trust. Automatic public diagnostic issues use a
  separate minimized report.
- **Remote images contact their host.** An HTTP(S) image pasted into chat is lazy-loaded with no
  referrer, but its host can still see your IP and request timing. Files shared through Mewtual's
  encrypted fileshare do not make that third-party request. External URLs stay click-only under
  every **File Trust** mode (§6); what that setting changes is what *members'* shared files may
  fetch and decode without a click, and its default (**Media only**) hands pictures, audio and
  video to the platform decoders with no gesture from you. Choose **On demand** if you would
  rather that never happened.
- **A jam take is the room's playing, and the room is asked first.** Recording arms rather than
  starts: it waits until every participant's app consents, and shows that it is recording to
  everyone. A take holds note events, not audio, and unless you share it into the fileshare it
  dies with the call (§7).
- **Display names aren't identities.** Members are cryptographically identified by their
  **device fingerprint** (shown in the member list), not their chosen name. **Settings →
  Verification** shows your own fingerprint for the open server and lists everyone you have
  verified there. Compare fingerprints out of band (read one over a call, or in person), then mark
  the person verified from their context menu. Fingerprints are per-server identities, and a
  verified mark is local to you and this server: nobody is told.
- **Roles aren't access control** (§8); being a "member" vs "admin" doesn't change what
  content you can read; everyone in the group can read the group.
- **You trust whoever invited you** and the members already in the server.

---

## 11. Troubleshooting

- **"Can't reach the page" on another machine** → you sent a *debug* build. Send a **release**
  build (§1).
- **Forgot your passphrase** → there is no recovery; the local data is unreadable. Start fresh
  (set a new passphrase; re-found / re-join with an invite).
- **Can't connect over a network** → check the founder advertised a reachable address, the TCP
  port is forwarded, or use a **relay** (§5). Both peers must be running while connecting.
- **A join that doesn't land** → the join screen shows the attempt rather than a spinner. Beside
  the invite box, a diagram draws **YOU** and **THEM** with one line per route, each named by kind
  (never by address or person), lit as it is tried and annotated with why it failed. When every
  route is exhausted it turns into a verdict with what to do next, in order: the 60-second
  **reply code** to send back through the same chat (§5), asking them to check their app is
  actually open, and, if the invite carried switchboards and you declined them, allowing the
  member fallback and pressing Join again. A join that reached them and was *refused* says so
  differently: only their app knows why, and it asks you to have them open
  **Server settings → Join Log** (§8), because the reason is deliberately never sent back to you.
- **An unused invite stopped working** → open **Server settings → Invites** while the owner is
  online and generate a fresh one; the owner's current reachable addresses are folded into it.
- **An avatar / file / embed shows as unavailable** → the member who has it may be offline; it
  appears once a peer holding it is reachable.
- **A rendezvous invite still needs to be pasted** → expected: rendezvous discovers the member's
  address, but it does not replace the single-use authorization carried by the invite (§5).

---

For the project's architecture, security design, and roadmap, see
[`ARCHITECTURE.md`](ARCHITECTURE.md), [`design-persistence.md`](design-persistence.md), and
[`HANDOVER.md`](HANDOVER.md).
