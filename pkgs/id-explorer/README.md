# id-explorer — the `id` web interface on Cloudflare

The browser UI for `id` (pkgs/id, WEB.md) deployed on the fleet
Cloudflare account as a **Worker + Container**: a thin Worker
(`src/index.ts`) serves browser apps directly and forwards workspace requests to a Cloudflare Container
running the `id` binary built with `--features web`. It is a server,
not a static site — Pages cannot host it.

Run the [local Launchpad](docs/local-launchpad.md) with a staged release, loopback HTTPS and persistent local storage.

- URL: https://id-explorer.developing-today.workers.dev
- Image: `registry.cloudflare.com/234b866b99ce2b142d7963d8d139cbfa/id-explorer:v1`
  is the registry alias. Each automated Explorer Worker release uses
  the exact image digest returned by its own push.
- The container runs its **own node identity and data dir** (`/data`
  in the image's entrypoint). It is a fresh public-network node with
  a browser UI — never a copy of, or a window into, any operator's
  node data.

## Live Roc sessions

Read the [session and replay guide](live/README.md) to compare local
simulation, guest and host roles, Cloudflare rooms and decentralized crews.
The [Launchpad session filter](https://id-launchpad.developing-today.workers.dev/try/store/?apps=1&mode=replay)
lists reviewed modes. For a larger shared ocean, open
[Free Sail](https://id-launchpad.developing-today.workers.dev/try/reach/#free)
and choose **Beacon Sprint**. Download your route in **Crew & ship** to
check it on another device and race its ghost.

[Driftline](https://id-launchpad.developing-today.workers.dev/try/live/) uses
the same Roc simulation for every host. Steer with a drag, the arrow keys,
WASD or a gamepad. Dash through rocks with Space, the on-screen button or A.

| Choose     | Who runs the simulation               | What to expect                                                                                     |
| ---------- | ------------------------------------- | -------------------------------------------------------------------------------------------------- |
| Start solo | This browser                          | Pause on blur. The downloadable HTML works offline.                                                |
| Pair tabs  | Inviting browser                      | Open the link in another window in the same profile. Keep both visible.                            |
| Iroh peer  | Inviting browser                      | Send a temporary link to another device. Keep the host active. Browser traffic uses an Iroh relay. |
| Cloud room | One Launchpad Durable Object per room | Both browsers submit controls. A pilot can rejoin while the other stays connected.                 |

Opening a link requires a separate Join action. Treat the link as an invitation
for anyone who holds it. Both seats must be filled to start. Cloud rooms expire
after 30 minutes or when empty. Reusing an empty room link starts a fresh session.
Peer runs end on disconnect. Only the solo best score is saved locally.

See the [live template and native host guide](../id/book/development/app-development.md).

## Development

Run the package's node test suites (`test/*.test.mjs`, `super/*.test.mjs`,
and `player/run-trail.test.mjs`) with:

```sh
npm test
```

That runs `node --test test/*.test.mjs super/*.test.mjs player/run-trail.test.mjs`
from this directory (use `npm run test:super` for the focused SuperWorld and
cabinet-cache subset, or `npm run test:namespace-claims` to build the
`graph/namespace-unicode` Wasm module and run the namespace proof/test suites);
it exits non-zero when any suite fails. Install the package dependencies first
(`npm install` or `bun install`) — several suites import the declared
dependencies. The live suites are included but skip their Wasm cases
unless `LIVE_WASM` is set, as described below; the browser checks below
need extra setup and are not part of `npm test`.

After staging the apps, run the compiled course and room checks with
`LIVE_WASM=built/try/live/driftline.wasm node --test test/live-*.test.mjs`.
With local Wrangler and Playwright, run
`LIVE_ORIGIN=http://127.0.0.1:8787 node test/live-browser.mjs`.
Set `LIVE_IROH=1` to include the external relay and `LIVE_PORTABLE` to the
absolute path of a downloaded HTML file for offline checks.

## Drift Haven

[Play Sky Courier](https://id-launchpad.developing-today.workers.dev/try/haven/) to learn the three trading routes. [Join a shared dock](https://id-launchpad.developing-today.workers.dev/try/haven/?dock=1) to visit cabins, barter, send gifts and build a beacon. [Signal Loom](https://id-launchpad.developing-today.workers.dev/try/signal/) lets friends compare their solutions on the same board. [Crew Calls](https://id-launchpad.developing-today.workers.dev/try/crew/) schedules game nights across time zones. See the [play guide and storage limits](haven/README.md).

## Mobile demo controls

Select **All apps** to filter by category or find an app by name or activity. Chat and Forums
open the public room first. The local demo below is a separate scratch
session. A local form submission only calls the bundled WebAssembly guest.
It never signs in, posts to the room or changes a private workspace.
Use the channel buttons for a local chat and **Reply locally** for a local
topic. In the public forum, an optional title is stored as the first line
of the message, separated from its body by a blank line. Replies link to
their parent ID and stay readable in clients that only support plain text.

Use the browser guest's records as the oracle for interaction checks. Opening
a nonempty view is insufficient. Check both form and toolbar actions, keyboard
and touch commands, and verify the local record changes without a network write.
Keep the list of executable modules in the build-time catalog. Include the
Notes Wall tutorial explicitly because it lives outside the app directory.

## Public graph

[Chat](https://id-launchpad.developing-today.workers.dev/try/player/?app=chat),
[Forums](https://id-launchpad.developing-today.workers.dev/try/player/?app=forums)
and [Connections](https://id-launchpad.developing-today.workers.dev/try/graph/)
share a public graph. Read as a guest. Sign in at the store to post under
your Launchpad ID. Send a message or publish a topic from the public composer. The
app's local input and records stay local. Switch rooms with `?room=your-room`.
For example, add `&room=books` to the chat link. Room names use 1–48 lower-case
ASCII letters, numbers, underscores or hyphens and start with a letter or digit.

In Chat, **Enter** sends and **Shift+Enter** inserts a line break. Messages
appear oldest first, with new arrivals at the bottom. Scroll up to read
history, then tap the new-message count to catch up. Under **More** you can
open a post link, quote a message in Forums or inspect its graph references.

**Live** means the public room is connected by WebSocket. The room actor
sends a notification after a graph commit. Clients read the messages from
the graph by sequence number, including any missed while disconnected.
**Checking for messages** means Chat is using short HTTP polls. Closing
the panel, hiding the page or losing connectivity pauses the live connection.
Private groups, peer destinations and Forums keep their own readers.

Choose **Topics** for original forum posts and **All posts** for recent activity.
**View replies** opens a post with its direct children. Follow a reply to open
a nested conversation. **Post link** opens a shareable room and post URL.
Unsent text stays on the device under the author, room and reply target.
Reopening a draft never posts it. If a response was lost, retry the unchanged
post to reuse the same request ID. The [Games directory](https://id-launchpad.developing-today.workers.dev/try/store/?category=games)
also accepts a search term such as `&q=cloud`.

The player uses the app ID by default and the platform examples use their
profile ID. Explicit peer, iroh, DNS, server or graph targets disable the
hosted fallback. These need their own transport in the native host. The
offline edition stays disconnected. Private Explorer has a read-only
bridge for public events. See [Activity and recent apps](ACTIVITY.md)
for filters, device history, measurements and D1 archive setup.
For native use see the [portable client](../id/scripts/graph/README.md).

### Linked conversations

Open **Discuss a link or object** in the public panel and enter a URL, an
`id:` reference or a published object ID. Connections also offers **Discuss
this object** after a successful fetch or publication. Anyone can read the
full address you post. Remove private parameters before sharing.

- **Read as forum** and **Read as chat** switch views of the same target.
- **Quote in forum** starts a topic citing a public post. **Quoted in Forum**
  takes you back from the comment to the topics that cite it.
- **Add category or image** accepts PNG, JPEG and WebP files up to 8 MiB or
  a public image ID. You can also paste a picture. Check its preview, then
  send with or without a caption. Only the re-encoded picture is uploaded.
  Drafts require you to reattach files after a reload. Tap a picture to open
  it or **Retry picture** if it fails to load. **Filter posts** narrows the timeline.
- Pinch, double-tap, use the wheel or press + and − to zoom. Drag to pan.
  **Fit** resets the view. **Download** saves the original or the current edit.
  The Android hosted app can hand downloads off to the system browser.
- Start with **Edit** on an upload preview or tap a posted picture. Drag in
  **Crop** and choose **Apply crop**. **Draw** offers pen colors, widths and
  **Undo**. Edits stay in memory. **Use edits** updates an attachment.
  **Add to message** prepares a draft, reusing the original graph ID when
  unchanged. Only sending the draft publishes it. Edits create a new image
  and leave the source post intact.
- **Groups** has its own composer and membership list. The host and all
  current members, including new members, can read prior messages. Group
  text and replies stay out of the public graph.

Native ID offers signed discussions at `/talk/threads?group=HEX`. Treat
signed native messages as public to peers that sync the event log.
See the [app integration guide](../../doc/2026-12-13T00-15-00Z_feature_linked_discussions/2026-12-13T00-15-00Z_feature_linked_discussions.md)
for the shared target format, membership rules and verification steps.

Run `node test/live-chat-browser.mjs` after staging the player. It exercises
separate HTTPS browser sessions against an isolated Worker, D1 and R2.
`test/chat-stream.test.mjs` checks socket admission and room isolation.

### Read API

Discover the endpoint at [/.well-known/id-graph](https://id-launchpad.developing-today.workers.dev/.well-known/id-graph).
Use GET on `/try/graph/api`. Omit credentials on cross-origin reads.
List results contain `items`, a `next` cursor and an optional signed-in
`viewer`. By default pass the cursor as `before` for older entries. For
`after` queries, pass it as `after` to continue in ascending order.
Keep the same room and filters while paging. A null cursor ends the page
sequence. Room items expose `hasReplies` without retrieving the replies. The
default page has 25 items, up to 50 with `limit`. IDs include the entire
`content/raw-blake3-256.` prefix and 64 lowercase hex digits.

| Query                                            | Result                                                                                   |
| ------------------------------------------------ | ---------------------------------------------------------------------------------------- |
| `?room=chat`, `?room=forum`, `?room=connections` | Public posts or collection cards with publisher ID and time                              |
| `?room=links&target=ID&details=1`                | Object discussion with quote, image and category details. URL-encode the target.         |
| `?room=forum&quoting=ID`                         | Forum posts that quote this public post                                                  |
| `?room=links&images=1&category=maps`             | Posts matching both filters                                                              |
| `?image=FILE_ID`                                 | Same-origin PNG or JPEG preview                                                          |
| `?room=forum&topics=1`                           | Top-level posts only                                                                     |
| `?room=forum&thread=ID`                          | The specified room's `parent` post and a page of immediate replies in `items`            |
| `?room=chat&after=SEQ`                           | Newer events in ascending order, starting after the given sequence                       |
| `?id=ID`                                         | Single descriptor or collection card                                                     |
| `?blob=FILE_ID`                                  | Verified content download by file descriptor ID or content ID                            |
| `?name=OWNER/PATH`, `&version=1.2`               | The object a name points at now, or at a version. Says which rule chose it               |
| `?name=OWNER/PATH&history=1`                     | Every binding of a name, newest first                                                    |
| `?names=ID`                                      | Names that point at this object now                                                      |
| `?hash=CONTENT_ID`                               | File descriptors naming the same bytes                                                   |
| `?node=ID&direction=both`                        | Adjacent links, optionally just `in` or `out`. Symmetric links appear in both directions |
| `?subject=ID`                                    | Typed properties, including properties of links                                          |
| `?member=ID`                                     | Collections containing the object                                                        |
| `?pack=ROOT&full=0`                              | Canonical references. Use `full=1` to require all source bytes                           |

### Names and app reads

A name is `<your public ID>/<path>`, for example `u-…/art/hero`. POST
`?names=1` with `{"name", "target", "version"}` to point it at an object that
is already in the graph. The version is optional and has up to three numbers.
The highest version wins, then the newest binding. Nothing is overwritten, so
old versions and past targets stay readable. Only the owner can move a name.

An app that declares the `graph.get` permission can request `{"ref"}` or
`{"name", "version"}`. The player checks the bytes against their hash, keeps
them in the browser and records the answer in the run. A replay uses that
record and never asks again. For a complete local run, the owner's replay
cache also keeps the exact target and any returned sequence, creation time,
namespace ID and claim ID. A local checksum ties these to the recorded
request and answer, including offline hits. This evidence stays out of
guest events, exports and uploads. It does not establish ranking eligibility.
Old saves without it still replay. Answers are limited to 44 KiB. See the
[plan](../../doc/2026-12-26T10-30-00Z_design_graph_native_apps/2026-12-26T10-30-00Z_design_graph_native_apps.md).

### Publishing and operations

Same-origin POST with a Launchpad session accepts JSON containing `room`,
`text`, a unique `nonce` (use a UUID) and optional `replyTo` in the same room.
Use `target`, `category`, `quote`, `image` or `imageData` for linked posts.
Include the expected `viewer` from a room read to detect a changed account.
Retry the identical request to get the same ID. Reply links point from child
to parent. POST binary `application/octet-stream` packs to `?room=connections`.
The server returns `{id}`. Reference packs include labels, annotations,
property values and source hints. They can resolve to content already public
under the same hash. Do not include private material. Publication is public
and append-only. This release has no end-user deletion or moderation UI.

The public Worker uses dedicated GRAPH D1 and GRAPH_BLOBS R2 bindings.
Wrangler provisions these on initial deploy. Never repoint either binding at
Explorer storage. Schema creation is idempotent. Anonymous reads bypass the
account actor. Check the deployed version, discovery document, a room read
and the Workers bindings after release. Roll back the Worker version without
dropping either data store. Preserve both bindings on subsequent deploys.

Provisional ceilings are 30 attempts per publisher per minute, 32 KiB of
UTF-8 per message and 250 objects / 8 MiB per pack. Payloads over 4 KiB
move to R2. These are request limits, not an aggregate storage budget.
Track D1 rows and R2 bytes, failed uploads and abuse before raising them.
See the [design record](../../doc/2026-12-12T07-00-00Z_architecture_public_graph/2026-12-12T07-00-00Z_architecture_public_graph.md)
for private tenants, replication, recovery and Turso tradeoffs.

## Launchpad

For app developers, [automatic reads and presence](LIVE-READS.md) covers
the shared refresh queue, retry timing, draft safety and visit lifecycle.

### Identity and sharing

[Open your account](https://id-launchpad.developing-today.workers.dev/try/store/?account=1)
in the browser you use for Launchpad. Android opens hosted apps inside Launchpad. Google and passkey
sign-in use a browser tab for verification. A one-time, six-digit code
approves an independent app session for the same ID. The public store, graph, Forums, Chat and Realms resolve the
same active publisher. The Access-protected Explorer has its own accounts.

Choose **Linked IDs**, then **Link another ID**. Prove the original ID,
prove a second ID and confirm mutual access. Each step expires after three
minutes. Either login can then switch to the other ID. This also grants
access to publish as that ID or its groups and to read its private library.
Only link your own accounts. Each ID can have eight direct links. Links
do not extend to friends of friends. Switching preserves the original
owner of every release, room post, follow and library entry. Switch back
to the login ID to disconnect. Switched sessions using that link end on
all devices. Browser-local saves remain on the device.

Passkeys and external Ed25519 signers work without a Google client. For
Google Identity Services, register a **Web application** OAuth client
with authorized JavaScript origin `https://id-launchpad.developing-today.workers.dev`.
Set the public GitHub Actions repository variable
`ID_LAUNCHPAD_GOOGLE_CLIENT_ID` and deploy. Leave it unset to omit Google.
Use a separate client for testing. A verified issuer and subject identify
the sign-in. Email never joins two IDs. The Worker stores a subject hash and
a random publisher ID. There is no Google client secret or refresh token.

Choose a publisher on a listing to see their catalog. **Follow publisher**
adds their releases to **Library → Following** for this ID. Your follow
list is private. **Share** and **Copy link** send a public listing or room
address. **Recent topics** reads public posts for the listing. Opening a
topic or sharing a link never publishes a message by itself.

See [Android](../id/android/README.md) for the native graph, offline
player and public catalog. The Android app uses the same listing IDs,
rooms and publisher URLs. Its bundled browser player has separate local
storage from the online edition.

### Browsing and publishing

Open [Launchpad](https://id-launchpad.developing-today.workers.dev/try/store/)
to browse without signing in. If you already use the Access-protected
Explorer, its **App store** opens a separate catalog. Search by title,
namespace, capability or alias. Select a release or use the arrow keys and Enter. **Library** keeps guest saves on this device. Signed-in saves sync to your ID
in this store. They are private to the account. A browser-only save from an
earlier version stays local until you choose **Sync this save**. Guest saves
stay separate. The library follows the publisher's listing even if a default
alias changes. **Updates** flags a change of version or package digest since
the last save. **Mark reviewed** records the current release without running
or downloading it. **My releases** includes group listings you can update.

Open [Chat](https://id-launchpad.developing-today.workers.dev/try/player/?app=chat)
or [Forums](https://id-launchpad.developing-today.workers.dev/try/player/?app=forums).
Read without signing in. Choose **Change room** to open another public room.
A private group has a separate membership and composer. **On this device**
opens the local workspace. Local entries are never posted automatically.

The **All apps** counter in `/try/store/` shows all visible runtime listings
(`entries().length`), not `src/packaged.json` alone. As of `2026-12-30` (repo
`6fbf8d1ae7`), `/try/store/api` serves **413** visible listings (`0` hidden):
**383** from `src/packaged.json` (`382` `pkgs/id/apps/*/app.toml` manifests +
`notes-wall`), **14** web-native/bundled app seeds (`crew-calls`, `driftline`,
`flight`, `garden`, `graph`, `peers`, `powder-gates`, `signal-loom`,
`skyline-roll`, `summit-circuit`, `super`, `table-workshop`, `warehouse-sim`,
`windward`), and **16** platform seeds (`web-wasm` + 15 in
`platforms/listings.mjs`). `discoverCatalog()` in `src/store.mjs` adds the
`super-backroom-pool` fixture when `includeFixtures = true` (the default;
**414** total, or **413** with `{ includeFixtures: false }`).
Earlier snapshots showing `All apps · 377` reflected a smaller pre-expansion
seed set combined with the same formula.

### Where your work goes

- The player reopens your latest device session by app and Launchpad ID.
  Guests use this browser profile’s shared guest session.
  **Library → On this device** finds local work by storage key. Clearing site
  data or leaving a private browsing session can remove it.
- An ordinary edit saves immediately. Timed games checkpoint periodically
  and on page hide. Real-time games reopen paused. Timers check overdue
  alarms on return. A live peer game stays separate from the solo save.
  Named deals and explicit destinations have separate automatic slots.
- **Session files & recovery** downloads or reopens an unencrypted session.
  Finish any drafts first. A version mismatch or invalid snapshot protects
  the old copy. Download the original before starting over. If another tab
  changed the save, download your open work before reloading.
- **Start over** removes automatic recovery, device history and local editor
  drafts for this app after confirmation. Separate checkpoints, public posts,
  private account backups and Midway slots stay intact.

### Returning to an app or game

Your last session opens automatically. Open **History & backup** and choose
**Open checkpoint** to return to your last committed changes. **Earlier
session** can recover the previous session. **Clear on device** removes
automatic recovery and history without touching manual slots or separate
drafts. Fixed deals and explicit destinations have device recovery only.
Timed games resume paused. Save drafts in the app first. The player records
committed changes, including applied notebook cells, local seats and deals.
Host alarms, live peer sessions, public discussions and empty snapshots are
outside this save. A snapshot including its metadata must fit in 512 KiB.

On public Launchpad, sign in before opening the app. Select **Back up this
app to Cloudflare** once per app version, ID and browser. The current
autosave and future changes then back up automatically. On another device,
sign in, open the same version and choose **Check backups**. Select a time
to restore it. If another device changed the head, choose its version or
**Keep this device’s copy**. A tab that lost a local write race must reload.
Turning off backup stops uploads. **Delete backups** removes the three
retained versions and turns backup off. Opening a manual save also turns
off automatic upload so another browser user’s data stays on the device.

Device sessions use browser storage with IndexedDB for large bodies. History uses IndexedDB. Guest, signed-in and unverified sessions have
separate keys. Local data is accessible to anyone with browser storage
access. Private backups use a per-account Durable Object and the native
graph pack format. Reads verify the app, owner and version, follow the
checkpoint link, verify the snapshot bytes and require an exact restore
in a separate Roc instance. No private objects enter the public graph.
Snapshots can contain earlier edits or deleted items. Keep a downloaded
copy of important work before clearing browser data or changing versions.

### Working with lists and linked notes

In [Checklist](https://id-launchpad.developing-today.workers.dev/try/player/?app=checklist),
enter a task and tap **Add task**. A blank ID generates a unique one. Tap
the checkbox to update progress. **Edit** exposes the title, ordering
and delete controls. Search works inside the selected completion filter.
Open **Paste a list or export Markdown** to review a plain list or Markdown
checkboxes. The preview skips duplicate titles and keeps existing tasks
unchanged. Imports commit together after validation. Export the filtered
list to share task titles and completion marks without IDs or author names.

In [Vault](https://id-launchpad.developing-today.workers.dev/try/player/?app=vault),
save a note containing `[[Trip]]` and tap **Trip** to start a linked note.
Save the new note to follow its backlink. The Markdown download holds
one note. Use **Manual checkpoint & app files** for the saved notes and links in the
whole vault. Vault also opens Markdown and text files as drafts. Save a
draft to include it in a backup. Checklist and Vault keep unfinished edits
on this device separately from the saved contents.

### Playing on a shared screen

In [Chess](https://id-launchpad.developing-today.workers.dev/try/player/?app=chess)
and Checkers, select a highlighted piece and then a highlighted landing.
The computer plays the other side unless you choose **Two players** at
the start. Seats switch after each completed turn. For Reversi and Connect
Four, choose a shared board, Easy or Tactical. **Save here** keeps both
the position and that opponent setting. Go ends after two passes. In
Mancala, the highlighted pits are playable and the banks count captured
seeds. These opponents and shared turns run on the current device.

### Games with friends

The [game shelf](https://id-launchpad.developing-today.workers.dev/try/player/?app=midway)
includes the earlier ID games and Midway releases. Each [store listing](https://id-launchpad.developing-today.workers.dev/try/store/?category=games)
has three previews. The [offline collection](https://id-launchpad.developing-today.workers.dev/try/midway.download)
contains 89 games in one HTML file. Choose **Text** for the original view
or **Art** for the illustrated board. Your Launchpad ID works across the
hosted collection. Nicknames, badge colours and personal results stay in
this browser.

Filter by **Friend links**, open a game and choose **Play with a friend**.
Use **Pair tabs** in a single browser or **Host Iroh β** for another device.
Share the link privately and have the other player select **Join**.
This starts a new session. Leaving brings back your local position.
On turn-based tables with a match result, both players see the outcome
and the host can restart for a rematch. Dismiss an unused invitation to
host your own table.
Some games offer shared controls, others use separate seats. See
[the invitation protocol](player/club/peers.md) for the relay limits.

[Bloom Commons](https://id-launchpad.developing-today.workers.dev/try/player/?app=garden)
is a shared online garden of 16,777,216 tiles. **Travel** takes you to the
same plot number in one of 16 regions. Each has a separate map, meetup
and daily gates. Existing links open Mill Meadow. **World** shows the
1,024 plots in your current region. A checkmark shows regions visited
in this tab. Wait for pending moves to finish before travelling.

Choose a plot with space, plant flowers, water
the buds and collect nectar. Flowers stay where you plant them. Each one
can be harvested once a day by the whole community.

Choose **Daily meetup** to join other visitors in your region or
**Start here** to follow a Bee Trail on your current plot. Each plot has
16 patterns. Plant on the gold marks, water the buds and gather nectar.
**Guide me** selects a tool and moves the cursor. Tap the tile or press
Space to make the move. **Copy link** opens the same patch for a friend.
Mint check marks show everyone's saved harvests. Each UTC midnight
refreshes the patterns and nectar. **Free play** restores unrestricted
gardening on the plot.

**Nectar run** gives the plot two daily crossings. Gather a continuous path
between the pink gates using side-adjacent flowers. Any route counts.
Gold marks the route with the fewest moves left, including work by other
gardeners. Gathered flowers cost zero moves. A bloom takes one, a bud two
and bare soil three. Start from opposite ends with a friend using **Copy
link** and the direction button. Press R to switch ends or G for guidance.

The [two-player browser check](test/garden-trails-browser.mjs) runs against
an isolated garden in Chromium, Firefox and WebKit. The [worker check](test/garden-worker.mjs)
counts omitted JSON bytes on unchanged plot and map reads, excluding
headers and compression. It also submits two sets of 2,048 simulated
clients with retries, distributed over all 1,024 plots and then concentrated
on one flower. Run `node test/garden-planner-browser.mjs` for shared
crossings, and `node test/progress-browser.mjs` after staging for recovery,
private history and Checklist imports in Chromium, Firefox and WebKit.
See [game worlds](../../doc/2026-12-12T21-40-00Z_design_id_game_worlds/2026-12-12T21-40-00Z_design_id_game_worlds.md)
for the design and [browser checks](test/worlds-release.mjs) for the
read-only release test.

### Longer games on Launchpad

[Cloud Cobbler](https://id-launchpad.developing-today.workers.dev/try/player/?app=cloud-cobbler)
starts with one gap. Stitch, then walk east three times. Use **Next sky**
to explore both lanes. The forecast shows when lightning will hit.
Collect every sunstone and stay within par for three stars in each of
twelve skies. **Undo** rewinds a move and **Retry** resets the current
sky. The campaign reopens at your last move.

[Basalt Borough](https://id-launchpad.developing-today.workers.dev/try/player/?app=basalt-borough)
starts with two stair projects. Queue each flight, use **Step** to build it,
then tap the gold gate. Later districts require mining and lighting beacons.
Each district awards one star plus a second if completed at or below par.
Retry resets only this district. Use **Manual checkpoint & app files** to
keep a copy locally or transfer it as a file.

[Midway](https://id-launchpad.developing-today.workers.dev/try/player/?app=midway)
has three independent slots per game version, online and in the offline
edition. **Load** pauses timed games. It keeps the current seat. Old single
checkpoints are available as A when compatible. The guest must reproduce
a checkpoint in a fresh instance before the player accepts it. The 512 KiB
limit includes metadata. Some games impose smaller limits. **Manage
checkpoints** can remove a single slot. Clearing A also clears the old
single checkpoint for that game. Browser storage may be unavailable for
local files. In that case a checkpoint lasts until the page closes.

**Focus** puts the board beside the controls on wide screens. Hold a
direction to move a cursor or steer in supported games. Building, jumps
and other actions still take one press per order.

On public card, dice and casino games, **Insert starting deal** adds
a replay link to your discussion draft. Only **Post publicly** publishes
it. A standalone deal URL on its own line in Chat or Forums also shows a
play link. The URL identifies the game and initial seed. Moves, private
copies and peer settings stay out of it. Each player gets a separate
local game. A shared seed makes draws reproducible and predictable.

### Midway players and scores

Use **Four players** in the gallery to find 12 games for a shared
device. Tap **Players** before the first move to cycle from one to four
people. The first seats are human. A computer fills each remaining seat.
Tap **Level** to switch between Normal, Hard and Easy. Keyboard players
can use **U** and **V** for the same settings. Computers take turns
automatically in Launchpad. In the terminal, **C** advances a computer
seat and **B** plays one practice move for a human.

| Game                                                  | What to try                                                                      |
| ----------------------------------------------------- | -------------------------------------------------------------------------------- |
| [Euchre Table](../id/apps/euchre-table/README.md)     | P1 and P3 partner against P2 and P4. Call trump, go alone, or pass. Play to ten. |
| [Harbor Auction](../id/apps/harbor-auction/README.md) | Save a high bid for a prize carried forward after a tie.                         |
| [Summit Bluff](../id/apps/summit-bluff/README.md)     | Raise the bid or challenge the last player in Liar’s Dice.                       |
| [Coral Casino](../id/apps/coral-casino/README.md)     | Play six rounds of Twenty-One with fictional chips.                              |
| [Quarry Four](../id/apps/quarry-four/README.md)       | Drop stones into columns and connect four before three rivals do.                |
| [Compass Flip](../id/apps/compass-flip/README.md)     | Trap multiple lines of discs in a single turn.                                   |
| [Citadel Race](../id/apps/citadel-race/README.md)     | Advance a pawn across the board or eliminate all rival armies.                   |
| [Domino Docks](../id/apps/domino-docks/README.md)     | Claim two adjacent crates, scoring extra for matching colors.                    |
| [Ice Crown](../id/apps/ice-crown/README.md)           | Close off a rival's path as the ice melts behind your skater.                    |
| [Brass Darts](../id/apps/brass-darts/README.md)       | Count down from 101 to zero with a double or a bull.                             |
| [Vault Dice](../id/apps/vault-dice/README.md)         | Save dice between rolls and decide when to spend each contract.                  |
| [Lantern Lanes](../id/apps/lantern-lanes/README.md)   | Adjust aim, spin and power to pick up a spare over ten frames.                   |

The solo games use the same level selector. Guide a growing tail past a
beetle in [Ribbon Rush](../id/apps/ribbon-rush/README.md) or catch
eight stars in [Orbit Sweep](../id/apps/orbit-sweep/README.md). Dig for chimes in
[Burrow Bell](../id/apps/burrow-bell/README.md), climb three towers in
[Volt Vault](../id/apps/volt-vault/README.md), or race two rivals in
[Comet Rally](../id/apps/comet-rally/README.md). For a puzzle, merge
shells through three inlets in [Tide Merge](../id/apps/tide-merge/README.md).
Explore two changing dungeon floors in
[Rune Caverns](../id/apps/rune-caverns/README.md). These games advance
one action at a time.

**Players & high scores** holds four local profiles. Assign one to P1
before starting, choose a name and portrait, then press **Apply**.
Switching profiles swaps seats. All 19 games share the portraits
and tile set. Checkpoints retain the seat order. On a shared device,
pass the screen before revealing the next hand or cup. Anyone with the
starting seed or save can reconstruct the deal.

Finishing a game records personal bests in this browser by game and
difficulty. Replaying the same finish cannot add points. Team members
share their team score. Games with only a win, draw or loss award two,
one or zero points. All scores are for play only.

On public Launchpad, open **Public standings** for the top 100. Sign
in and publish a P1 profile to share your name and avatar. Publishing
a score takes a second explicit action. Public scores are self-reported.
Use **Follow** next to a name, then **Following** to rank just those
players and yourself. Following lists are private. **Withdraw profile**
removes public scores and follow relationships across games while
leaving local saves intact. The offline edition keeps scores locally.

Use the discussion below a game for public conversation, or open Chat
and Forums for room messages and threaded replies. Sending a challenge
does not start a shared live game.

The release build reads every packaged ID app manifest. It fails if a
browser target is missing. The 14 calculators share one downloadable
offline edition. The Roc player loads only the selected module and keeps
the session on this device. Atlas Notes uses a sample collection and
Meeting Planner uses local calendar data. They do not connect to a private
Atlas index or calendar service.

Choose **Platforms** to try a host. Browser presenters run the protocol
demos locally. SSH and Telnet do not connect to a server. Native GUI
previews demonstrate the interaction model in the browser. Check each
listing for the native application or download and its limitations.

Choose **Publish** to upload a file under your ID or an authorized group.
Use **Copy my ID** to give a curator your publisher identifier. **Groups**
grants and revokes publishing rights for a group such as `g-artists`.
All group publishers can update a listing. A new version replaces its file
and manifest, retaining its ID, aliases and historical counts. Keep your
own archive. Without R2 the package limit is 1 MiB. With R2, larger uploads
stream to a private bucket up to 64 MiB per file. The R2 budget is
128 MiB per publisher and 2 GiB per catalog, including transfers in
progress. An upload uses a short-lived reservation. The store verifies
the file digest and rechecks publishing rights before switching releases.
A failed transfer leaves the previous download available. The Worker
reclaims expired transfers and superseded files. All visitors to the
selected store can download published packages.
Treat downloads as untrusted. Uploaded files never run in Explorer.
Publishers can link to an HTTPS app, cover and video, and add up to five
Markdown pages with headings, bullet lines, bold text and inline code.
Cover images load from the publisher's host. Descriptions and raw HTML
appear as text. For built-in platform support see the
[Roc launcher contract](../id/apps/launchpad/README.md).

The owner can **Feature** any listing or **Set default** to bind a short
alias. A default can move between publishers. A publisher link keeps its
original namespace. Use URL encoding for names, including embedded slashes.
Names are case-sensitive and use Unicode NFC.

- `/try/store/?alias=bill-split` follows the curator's choice.
- `/try/store/?namespace=id&name=bill-split` always opens the bundled app.
- `/try/store/?id=bill-split` uses its stable listing ID.
- `GET /try/store/api` returns the signed-in member's catalog, writable
  namespaces and aliases. Changes and downloads use same-origin JSON POST.

**Access and data.** No sign-in changes are needed for the owner. Personal
namespaces derive from the verified Cloudflare Access issuer and subject.
They are specific to this host and do not assert ownership of an Iroh key.
Additional members require admission by Cloudflare Access and a matching
email in the optional comma-separated `STORE_MEMBERS` Worker setting.
Those members may use the starter and store only. A group grant alone does
not admit anyone. Service identities cannot publish. The workspace retains
its existing owner restriction. The `Launchpad` SQLite Durable Object
persists catalog and package data separately from the ephemeral container.
The initial limits are 64 uploads per namespace, 256 in total and 4 MiB of
manifest data. The database stores one latest release per name.

### Community edition

Private Explorer and the [public community store](https://id-launchpad.developing-today.workers.dev/try/store/) have separate
catalogs. Private releases and grants stay in Explorer. The community
Worker has no container binding. Anyone can browse, launch and download
in that edition. Choose **Sign in** to create a passkey or use an existing
one. A new passkey creates a new ID. Keep access to it, as there is no
email recovery. To use an existing Ed25519 ID, sign the exact challenge
with your own signer and supply the public ID and signature in hex.
Never enter a private key. Sessions last seven days or until sign-out.

The release workflow provisions `id-launchpad-releases` if
needed, deploys the separate `id-launchpad` Worker, then binds the
Explorer owner's **Manage public store** view to its catalog. The
owner can hide and restore community listings. Removing bindings prevents access to
those downloads and does not delete the data or stop the public Worker.
The bucket must stay private. Public transfers and storage can incur
Cloudflare usage charges.

**Activity.** Counts are per listing. Downloads count file responses from
the store. Users are distinct signed-in accounts that started a session.
Checks renew every 30 seconds and expire after 90 seconds. One account
occupies one shard per listing. Peaks retain the largest simultaneous total
and the largest single-shard count. For external apps and native downloads,
check-ins are self-reported. End the session after use. A selected shard
labels the check-in. The launcher does not provision game servers or measure
frame rates. The publisher supplies audience, capacity and performance targets.

## Start with a browser app

Sign in and choose **Try ID apps** from the workspace navigation, or open
[Everyday apps](https://id-explorer.developing-today.workers.dev/try/).
These pages stay behind the existing Access check. Opening them does not
start the container.

- **Bill Split** divides a bill and tip, including leftover cents.
- **Recipe Scaler** resizes up to 32 ingredients from their original quantities.
- **Unit Price** compares two prices and package sizes in the same unit.
- **Savings Goal** turns a remaining balance into weekly amounts that add up exactly.
- **Sale Price** applies a discount and estimates tax on the reduced price.
- **Trip Cost** estimates fuel for a drive in miles and US gallons, then shares the cost to the cent.
- **Shift Hours** totals repeated shifts, including overnight work and unpaid breaks. It uses clock time without daylight saving adjustments.
- **Paint Plan** rounds up to whole cans after accounting for coats and extra coverage.
- **[Table Workshop](https://id-launchpad.developing-today.workers.dev/try/tables/)** previews delimited text, filters rows, chooses columns, removes duplicates and exports CSV or JSON locally. [Download the standalone HTML file](https://id-launchpad.developing-today.workers.dev/try/tables.download) to work offline. [Limits and file formats](tables/README.md).
- **Compare copies** opens a sample automatically. Open one or two ID bridge
  exports to compare signed changes and recover cited files. Choose **Missing
  from A** and download the selection. On the other device open the original
  as A and the download as B. Choose **All** to save a combined copy. This is
  a manual transfer of signed p2panda data. It does not start live sync.
  A saved filter
  is an ID Willow Area, with no access rights. See the
  [comparison contract](../../doc/2026-12-12T01-04-32Z_feature_peer_snapshot_explorer/2026-12-12T01-04-32Z_feature_peer_snapshot_explorer.md).
- **[Connections](https://id-explorer.developing-today.workers.dev/try/graph/)** opens [portable graph collections](../id/scripts/graph/README.md). Try the field notebook, add your own files, or merge a pack. Select an object to see up to six neighbors, then follow any relationship from the list. Add a link with an optional annotation. Download references or a complete copy before leaving. Reference packs still carry names, sources and annotations. Contents remain in memory in this tab. The editor accepts up to 1,000 objects and 16 MiB including the header.
- **[Flight Simulator](https://id-launchpad.developing-today.workers.dev/try/flight/)** starts two live flocks. Drag the numbered centers to steer or the flag to move a start. Use **New flock** for independent settings and **Flights** to resume a local save. Historical recordings open in [Flight Recorder](https://id-launchpad.developing-today.workers.dev/try/flight/recordings/).
- **[Sprite Studio](https://id-launchpad.developing-today.workers.dev/try/sprites/)** searches names, packs and tags. In **Browse packs**, choose **+ My packs** to pin a shortcut or **Add pack** to copy images locally. **Import → Open ZIP** supports older Android pickers. Use **Play saved sprite in Pacifism** or select **My sprites** in the game. Open both through **Live** on Android to share device storage. A browser and the bundled player each have separate storage.
- **Android sign-in** starts at **ID**. Choose **Create a device ID** for a new, app-only identity. Its private key stays in the app, so clearing app data or uninstalling can permanently lose it. To use an existing account, choose **Google, passkey or browser ID**, continue to the browser and approve the code shown by the app. Return to the app and reopen the room to post. Opening a page with **Browser** alone leaves the sign-in in the browser.

- **[Floor Pack](https://id-launchpad.developing-today.workers.dev/try/#floor-pack)** — Price whole boxes for a room.
- **[Drive Time](https://id-launchpad.developing-today.workers.dev/try/#drive-time)** — Include stops in an arrival estimate.
- **[Power Cost](https://id-launchpad.developing-today.workers.dev/try/#power-cost)** — Estimate appliance energy and cost.
- **[Focus Blocks](https://id-launchpad.developing-today.workers.dev/try/#focus-blocks)** — Schedule focused work and breaks.
- **[Reading Pace](https://id-launchpad.developing-today.workers.dev/try/#reading-pace)** — Spread remaining pages over your reading days.
- **[Print Fit](https://id-launchpad.developing-today.workers.dev/try/#print-fit)** — Compare fitting a full photo with filling the paper.

Try [Trip Cost](https://id-launchpad.developing-today.workers.dev/try/#trip-cost).
Choose **Pin result**, change the distance and calculate again. Pin the second
estimate to see both sets of numbers. **Use inputs** reopens any estimate.
Each calculator keeps up to eight pins in the current tab. To keep a comparison,
use **Download comparison (CSV)** and open the file in Table Workshop. To
recalculate on a different device, download the individual input file instead.

**Download all 14 calculators for offline use** produces a self-contained
HTML file with all 14 Roc modules, the browser runtime and clean examples.
It works without a network connection or ID account. The file has no
account information, saved inputs or links into the private workspace.
Browser storage for local HTML files varies. Use JSON downloads to
keep copies across browsers.

To check all 14 calculators across hosts, use Fleet with the Explorer
`starter-tools.nix` shell from `pkgs/id-explorer`. This compares worked
examples and subsequent edits with the native command-line apps. It also
requires snapshots to reopen in Plaza and then in a fresh web instance.

```sh
for app in $(node --input-type=module -e 'import { everyday } from "./starter/tools.mjs"; console.log(everyday.join(" "))'); do
  for target in web program stdio; do
    bash "../id/apps/$app/$target/build.sh"
  done
done
node test/everyday-hosts.mjs
node test/everyday-boundaries.mjs
```

Calculator inputs and pinned comparisons reopen in this browser. **Save here** keeps one copy per app
in this browser profile. **Forget saved** removes the saved version, leaving
the open form alone. **Download file** saves editable inputs as plain JSON.
Use **Open file** on another device to calculate again. Opening valid inputs
replaces the open form for that app and leaves the saved copy alone.
Clearing browser storage can remove saved inputs. Keep a downloaded copy
for anything important. The tools never upload your inputs or backups.

In [Launchpad](https://id-launchpad.developing-today.workers.dev/try/store/),
open **Checklist**, add a task and choose **Manual checkpoint & app files**. Save one copy here,
download a file, or send a file through the device share sheet where supported.
Choose **All apps → Saved in this browser** to find local app and calculator
copies. The directory checks storage keys only. The **Library** tab holds
bookmarks. Local copies remain accessible in this browser profile after sign-out.

To restore, open the same app and version and choose **Open saved** or **Open
file**. The player checks the file size (512 KiB maximum), checksum and exact
snapshot round trip in a fresh Roc instance before asking to replace the session.
Files are unencrypted. The checksum detects accidental damage and does not prove
who made the file. Transfer only trusted copies. Snapshots can include earlier
edits and deleted items. Finish drafts first. Only local chat and forum data
travel in these files. Public posts are separate.

**Download saved copy** exports the last browser save exactly as stored,
even when an update can no longer open it. **Download file** and **Share file**
use the current session instead. If **Replace saved** is blocked, download
both files and verify the saved copy in a compatible app version before
using **Remove saved**. The backup preserves damage too. It cannot convert
a save to a different version or recover data after the slot is removed.

The private Worker authenticates before the static binding for every path under
`/try/`. The page loads the shared WebWasmApp runtime and compiled Roc
modules on demand. No HTML is interpreted from a calculation or a file.
The production release contains only selected assets in `built/try`.
The native container remains the backend for all workspace routes.
The separate hosted-worker attachment audit does not run on a page view.

## Auth

From the visitor's side, sign-in is **Cloudflare Access only**:
open the URL, sign in with Google (the Access application "ID
Explorer" carries a single "Drew only" policy), and you are in the
app. There is no token step for a human — the two-step Access +
`?token=` paste flow from the first deployment was removed the same
night it shipped (Drew: "not workable").

How it works:

- Access authenticates the visitor at the edge and injects a signed
  JWT (`Cf-Access-Jwt-Assertion`). The Worker verifies it on every
  request against the Access team's published certs
  (`https://<team domain>/cdn-cgi/access/certs`): RS256 signature,
  issuer == the team domain, audience == this app's AUD, not
  expired. The team domain is a plain var in `wrangler.jsonc`
  (`ACCESS_TEAM_DOMAIN`); the AUD is resolved by `deploy.mjs` from
  the Access app record on every deploy and passed as a deploy-time
  var — read from its source of truth instead of copied into the
  repo, and the deploy fails if it cannot be resolved. If either
  coordinate is unset at runtime the Worker **fails closed
  (503)**. A request with no valid JWT is
  refused (403) and never reaches the container, and a verified
  user identity is admitted only when its email is the owner's —
  matching the Access policy. (An operator-issued Access service
  token also verifies — it authenticates only while an Access
  policy names it; that is the deployment-verification path, and
  the temporary policy is removed right after a check.)
- The id web security layer's token gate (pkgs/id WEB.md,
  "Security Layer") still guards the container itself, but the
  **Worker** now satisfies it: with identity established, the
  Worker sets `Authorization: Bearer <ID_WEB_TOKEN>` from its own
  secret on every proxied request (the security layer accepts the
  Bearer form on all routes, WebSocket handshakes included), so
  the token never reaches the browser. The Access assertion header
  is stripped before proxying.
- The token is a Worker secret, `ID_WEB_TOKEN`. The Worker also
  passes it to the container as the container's `ID_WEB_TOKEN` env
  var, which the `id` CLI reads natively; it **fails closed (503)
  before starting any container** while the secret is unset, so a
  deploy that forgets the secret exposes nothing.
- The token value lives in the vault under the name
  `id-explorer.web-token` (never in this repo). It is still needed:
  it is the source the Worker secret is set from
  (`deploy.sh secret`). Nobody signs in with it by hand any more.
- `--web-cookie-secure` is set in the image entrypoint: it declares
  the Worker's HTTPS termination in front of the plain-HTTP
  listener, which the security layer's Origin check requires, and
  marks the session cookie `Secure`.
- `POST /v1/runs` and the session surfaces refuse proxied requests
  by design (loopback clients only), so they stay unreachable
  through the Worker.

## Persistence — read this before trusting the node

Cloudflare Container disks are **ephemeral**: `/data` does not
survive a container restart (sleep, redeploy, platform move). The
node's identity and store reset with it. Treat this deployment as a
demo/explorer node whose contents are disposable; anything that
matters must live on a node with a real disk. `sleepAfter` is 10
minutes in `src/index.ts`.

## Deploy

Image and Worker releases run through GitHub Actions
([`.github/workflows/id-explorer-deploy.yml`](../../.github/workflows/id-explorer-deploy.yml)): the image is built in
Actions (no sandbox/laptop builds) and pushed to the account
registry, then the Worker is released with `deploy.mjs`. The push receipt
supplies a single SHA-256 digest for both attestation and deployment.
The release job passes it through `EXPLORER_IMAGE_DIGEST`. CI rejects a
missing digest or mismatched registry account. The generated config lives
beside `wrangler.jsonc` during the deploy and is removed afterwards. For
an operator dry run against a specific image, set `CLOUDFLARE_ACCOUNT_ID`
and `EXPLORER_IMAGE_DIGEST` to the account and `sha256:…` from the same
push. Without an explicit digest a local dry run uses the checked-in tag.
The workflow runs on pushes to `main` touching this package or the listed
starter paths, on published GitHub releases (`release: [published]`),
and on manual `workflow_dispatch`. Neither `wrangler.jsonc` (`id-explorer`)
nor `wrangler.launchpad.jsonc` (`id-launchpad`) declares any Cloudflare
Cron Triggers (no Surface 7 cron rows in [`doc/fleet-schedule-registry.md`](../../doc/fleet-schedule-registry.md)).
For other pkgs/id updates,
dispatch the workflow to pick up a newer `id`.

Launchpad checks the live revision inside the publisher lock for every
release, including manual runs. An older candidate is skipped by default.
For an intentional rollback, select `allow_rollback` on the manual
`main` dispatch. Only a verified ancestor can replace a newer release.
Unavailable or divergent history blocks the release even with that option.
The downstream Worker waits for the same lock and deploys only when its
own Launchpad revision is still live. Android-only recovery stays separate.

Before deploying by hand, build the starter bundle on a Linux Fleet
runner from the same commit. The Nix shell uses the ID lockfile and the
same pinned Roc compiler as both apps. Run from `pkgs/id-explorer`:

```sh
npm install --no-fund --no-audit
node --experimental-transform-types --test test/*.test.mjs ../id/peer-explorer/view.test.ts
nix-shell starter-tools.nix --run 'bash build-starter.sh'
node ../id/examples/roc-web-wasm/test/portions.mjs
node deploy.mjs --dry-run
```

For the optional end-to-end test (`playwright-core` `1.66.1` is already
declared in `package.json` `devDependencies` and installed by `npm install`), run
`nix-shell starter-tools.nix --arg browser true --run 'CHROME_BIN="$(command -v chromium)" node test/browser.mjs'`. Run `node test/store-browser.mjs` in the same environment for the two Launchpad viewport sizes. `node test/realms-browser.mjs` exercises Loomdeep with an isolated synthetic-user store and prints the exact checkout SHA and covered-app denominator; it never writes production data. That acceptance currently covers Loomdeep only, not the full packaged catalog.
It drives the compiled apps with a simulated static binding at phone and
desktop widths, with no account or production traffic.

Release commands from the repo root:

```bash
.github/workflows/id-explorer-deploy.yml   # dispatch: build + push + deploy
pkgs/id-explorer/deploy.sh                 # Worker only (wrangler deploy)
pkgs/id-explorer/deploy.sh secret          # (re)set the ID_WEB_TOKEN secret
pkgs/id-explorer/deploy.sh status          # what /version and /worker-marker answer
```

`deploy.sh` resolves the Cloudflare token by name
(`cloudflare.api-token-account-wide`) and the web token by name
(`id-explorer.web-token`) at run time; no secret is printed or
written to disk.

## Layout

- `Dockerfile` — multi-stage: Bun builds the web assets, Cargo
  builds `id --features web` (rustup honours pkgs/id's
  `rust-toolchain.toml`), slim runtime with the house image shape
  (absolute entrypoint, explicit PATH, bash + coreutils).
- `src/index.ts` — the Worker and the `IdExplorerContainer`
  Durable Object class.
- `wrangler.jsonc` — `id-explorer` Worker (`src/index.ts`, `STARTER` static
  assets from `./built`, `ID_EXPLORER` `IdExplorerContainer` + `STORE`
  `Launchpad` + cross-script `COMMUNITY` `PublicLaunchpad` Durable Objects,
  `PACKAGES` R2 bucket `id-launchpad-releases`; `VERSION` is deliberately
  unset here and stamped per release by `deploy.mjs` for `GET /version`,
  which falls back to `"unknown"` when unset).
- `wrangler.launchpad.jsonc` — `id-launchpad` Worker (`src/realms-release.ts`,
  `STARTER` static assets from `./built`, `STORE` `PublicLaunchpad` +
  `SUPER_WORLD` `SuperWorld` + `LEDGER` `CurrencyLedger` Durable Objects,
  `GRAPH` D1, `GRAPH_BLOBS` + `PACKAGES` R2; also deployed by
  `.github/workflows/id-explorer-deploy.yml` and tracked in
  `pm-stack/platform/workers.json`).
- `deploy.mjs` / `deploy.sh` — the release verbs (strict command
  line, #3352 pattern from pkgs/cf-container-hello).

## Target architecture — hosted multi-tenant explorer (Drew, 2026-12-07)

This deployment is **phase 1**: a single-tenant container running a
stock `id` node, gated by Cloudflare Access (the earlier `?token=` flow
was removed on 2026-12-08; see Deployment record below). Drew's product spec for the service
this becomes (recorded 2026-12-07; the follow-up design issue under
the ID programme epic carries the spec in full):

- The server partitions all data by user ID (multi-tenant).
- A new browser connection gets a random identity stored in a
  cookie (anonymous-first accounts).
- Anyone can access all PUBLIC id items.
- Each user gets PRIVATE storage up to 20 GB.
- Accounts can be MERGED (e.g. an anonymous cookie account merged
  into a signed-in account).
- SSO sign-in attaches to accounts: Google first, other providers
  later.

Phase 1 is deliberately shaped so the multi-tenant service can
replace the single-tenant container **without a URL change**: the
public name is the Worker (`id-explorer` on workers.dev), not the
container; the container behind it is disposable and holds no data
of record; no phase-1 state needs migrating (the node is fresh and
ephemeral by design). The multi-user service is a separate design +
build under the ID programme — it is not built into this deployment.

## Deployment record

- 2026-12-07: first deployment, live at
  https://id-explorer.developing-today.workers.dev.
  - Landed by PR #20765 (merge `4d5a327a8`), with three fix PRs from
    the first CI runs: #20771 (web build stage mirrors the whole
    pkgs/id tree — the web build imports pkgs/id/browser and reads
    pkgs/id/contract), #20772 (the workflow prefers the dedicated
    CLOUDFLARE_CONTAINERS_TOKEN repository secret — the shared
    CLOUDFLARE_API_TOKEN cannot mint registry push credentials),
    #20773 (wrangler resolved from the package devDependencies).
    First fully green pipeline run: Actions 47990777951 on merge
    `dd14af7d0`; image `id-explorer:v1` in the account registry;
    container application `id-explorer-idexplorercontainer`.
  - Exposure: Cloudflare Access application "ID Explorer"
    (`4ccb47c9-0137-41ab-8c82-3306fc06a135`) on the workers.dev
    hostname, single policy "Drew only" (allow
    drewrypope@gmail.com), in front of the id token gate
    (ID_WEB_TOKEN Worker secret, passed to the container as its
    ID_WEB_TOKEN env var; the value is stored by name in Bitwarden
    as `id-explorer.web-token`). Sign-in: pass Access with the
    Google account, then open the site once with `?token=<value>`
    appended; the `id_token` cookie carries it from there.
  - Verified from the outside (2026-12-08 ~05:20 UTC): GET /version
    reports the deployed commit; an unauthenticated request to the
    app is answered 401 by the token gate (and is now 302'd by
    Access before it even gets there); with the cookie the explorer
    UI serves (HTTP 200, "ID Default View"), the JS bundle
    (/assets/main.<hash>.js, ~3.6 MB) and CSS serve, /sw.js serves,
    and the /ws/tags WebSocket upgrades (101 Switching Protocols).
  - iroh connectivity works: minutes after first boot the node's
    peers page listed a peer discovered via gossip, last seen
    seconds earlier — the container reaches the relay/discovery
    network and participates. Expect a small peer count; the
    network is small.
  - Persistence — verified empirically, it does NOT persist: a
    marker file created through the UI (`persistence-probe.txt`)
    was gone after the container slept (sleepAfter 10m, instance
    count 0) and cold-started again; the store read "No files
    stored yet." Node identity and store reset on every container
    restart, as the Persistence section above says. (The check ran
    through a temporary Access service token + policy, both deleted
    immediately after; the app is back to the single Drew-only
    policy.)
  - Follow-up filed: #20766, the multi-tenant design under epic
    #2056 (see Target architecture above).

- 2026-12-08: Access-only sign-in deployed — the `?token=` paste
  flow is gone.
  - Landed by PR #21050 (merge `b9012f9c7`): the Worker verifies
    the Cloudflare Access JWT itself (RS256 against the Access
    JWKS; iss/aud/exp checked; owner email or a service token's
    common name admitted; fail-closed 503 when ID_WEB_TOKEN or the
    Access coordinates are unset) and presents ID_WEB_TOKEN to the
    container itself. `deploy.mjs` resolves ACCESS_AUD from the
    Access app record at deploy time and refuses to deploy when it
    cannot. Deploy run: Actions 48124011854 (success). The
    ID_WEB_TOKEN Worker secret was (re)set the same day from the
    Bitwarden secret named `id-explorer.web-token`.
  - Live verification of that build caught a real defect: the
    service-token identity was read from a `cn` claim, but
    Cloudflare's documented service-token payload carries the
    Client ID as `common_name` — a policy-admitted service token
    was rejected 403. Fixed by PR #21063 (merge `c3fe76ca8`);
    deploy run Actions 48132371693 (success).
  - Verified from the outside (2026-12-08 ~19:00 UTC, build
    `c3fe76ca8872`): an unauthenticated request is 302'd to Access;
    through a temporary Access service token + policy (both
    deleted immediately after), GET /version reports
    `c3fe76ca8872`, GET / serves the explorer UI (HTTP 200, "ID
    Default View") with no token prompt and no `?token=` link, and
    the /ws/tags WebSocket upgrades (101). /version moved from the
    phase-1 build to `b9012f9c749e` (#21050), then to
    `c3fe76ca8872` (#21063). The Access app is back to the single
    "Drew only" policy. Sign-in is now just: pass Access with the
    Google account and the app loads.

## Aurora Reach

Open [Aurora Reach](https://id-launchpad.developing-today.workers.dev/try/reach/) or choose the game in Launchpad. Wake Rush opens in Sunbreak Bay. Drag the stick or steer with WASD or the arrows. Tow three castaways back to the lighthouse before the clock expires. Combine several rescues for extra points. Press Dash or Space to break through a kraken's charge. Clear three bays to earn a faster lap. The run pauses in the background and resumes from a local checkpoint.

Choose **Turn-based rescue** for Last Rescue. Tap a castaway’s portrait to plot a course. Return two to the lighthouse to clear the bay, or try for all three and a moon pearl. A jump can carry you over a reef or through a strike. Take an upgrade into the next bay. The three-bay campaign saves locally. The logbook can race a completed run by replaying the other sailor’s commands.

Choose **Free sail** for the shared ocean. Existing meeting links open this mode directly. Sail east four steps from the training harbor for 125 points. Tap the water or mini chart to set a course. Hold a direction or use WASD for manual steering. The coordinates wrap in both directions. The next lighthouse and distance come from the same Roc guest on all hosts.

Open **Crew & ship** to select a hull, meet at coordinates or change networks. Travel starts a new leg without awarding points. Your route, hull, score and solo lights stay in this browser when storage is available.

- **Cloudflare** joins one public ocean. A new first-time visitor starts at one of 128 harbors. Share a meeting link to start together. A full sector reports crowding and retries while you can still sail away. Beacon progress is cooperative. Players can travel directly to any cell, so public lighting and local points are unsuitable as verified competitive results.
- **Host Iroh** creates an independent crew on the same map. After a link appears, copy it to a trusted sailor. They can open it and choose **Join**, or paste it under **Join an Iroh voyage**. Any member can invite more members. For larger networks, distribute invitations through different members. A single address accepts at most eight neighbors. Boat positions travel two links. Beacon progress spreads across the connected network and lives in memory. Losing a bridge can split a crew. Rejoin through an active member to catch up.
- **Offline** leaves either network. No game connection starts on page load. To build a single HTML file with the Roc guest and the pinned Iroh runtime, run `node reach-portable.mjs` after staging. Its Cloudflare button opens Launchpad at the current location. Its Iroh mode runs from the file and still needs internet access to the relays.

### Performance envelope

The Worker divides the 4096 × 4096 ocean into 64 × 64 sectors, each 64 cells wide. There is one public namespace across Launchpad and the Access-protected Explorer. The latter uses its existing COMMUNITY binding. Each client opens one WebSocket. Each active sector pools read-only subscriptions to at most eight neighbors. A boat receives at most four sector snapshots. Subscriptions end when their last local viewer leaves. Read-only sockets never subscribe again, so data cannot recirculate. Ordinary local updates are coalesced over 200 ms. Another 65 ms window combines nearby changes. Steering and animation run locally.

Each sector admits 128 active boats and 256 total sockets, rotating groups of at most 64 visible boats. Presence expires after inactivity. A newly lit beacon updates one SQLite mask. Sector sockets use the standard WebSocket API, so an active object stays resident and contributes to Worker duration. Check usage before a large public event.

### Verification on Fleet

Run from `pkgs/id-explorer` after installing Worker dependencies. Use the browser shell in `starter-tools.nix` with Chromium and Playwright for the browser tests. All load traffic stays inside a disposable workerd instance.

- `node --experimental-transform-types --test test/reach-*.test.mjs` checks the protocol, charts, rendering, reconnects, persistence, real-time bounds and a 4096-node simulated Iroh network.
- `node test/reach-load.mjs --players 4096 --shared` drives 128 sectors, checks six exact four-sector snapshots per player, then sends staggered movement for 30 seconds and waits for every view to agree. Use `--watchers` instead for the one-socket-per-sector comparison. Both exercises also cover crowd limits and seat recovery.
- After staging, run `node ../id/apps/aurora-reach/test-rescue.mjs > ../../fleet-output/routes.txt` with an existing output directory and built guest. Run `node test/surf-pilot.mjs` for the live steering oracle. Follow with `node reach-portable.mjs`, `node test/surf-browser.mjs` and `node test/rescue-browser.mjs` to play both campaigns on phone and desktop in `ID-Wake-Rush.html`. Run `node test/reach-portable.mjs --relay` for live file-to-file Free Sail.
- After `bash build-starter.sh`, run `node --experimental-transform-types test/reach-browser.mjs` for mobile and desktop against the Worker. Add `--relay` to also test crew invitations. Run `node --experimental-transform-types test/reach-relay.mjs --relay` for a three-peer chain and a new member after host loss. The opt-in relay tests contact the configured public Iroh relays.

### Scheduled CI coverage

Two scheduled GitHub Actions workflows exercise `pkgs/id-explorer` and are tracked in [`doc/fleet-schedule-registry.md`](../../doc/fleet-schedule-registry.md) (Surface 4):

- [`.github/workflows/vm-bench.yml`](../../.github/workflows/vm-bench.yml) runs nightly at `17 7 * * *` (07:17 UTC) and on `workflow_dispatch` (`timeout-minutes: 15`, Node 22 and Python 3.12). It runs `node --test pkgs/id/benchmarks/vm/run_vm_bench.test.mjs pkgs/id/benchmarks/vm/host-bridge.test.mjs pkgs/id-explorer/platforms/diagnostics-panel.test.mjs`, `python3 -m unittest pkgs/id/benchmarks/vm/test_vm_bench.py`, deterministic VM benchmarks via `pkgs/id/benchmarks/vm/run_vm_bench.mjs`, and regression checks via `pkgs/id/benchmarks/vm/check_regression.py`.
- [`.github/workflows/id-docs.yml`](../../.github/workflows/id-docs.yml) runs nightly at `17 7 * * *` (07:17 UTC), on `workflow_dispatch`, and on `pull_request` / `push` (`main`) when watched files change (including `pkgs/id-explorer/catalog.py`, `pkgs/id-explorer/services/**/index.html`, `pkgs/id-explorer/src/app-metadata.json`, and `pkgs/id-explorer/store/cabinet-icons/**/*.svg`). It builds the `.#id-docs` flake output ([`pkgs/id/docs.nix`](../id/docs.nix)) without deploying GitHub Pages.

Update [`doc/fleet-schedule-registry.md`](../../doc/fleet-schedule-registry.md) (Surface 4) in the same pass whenever these scheduled workflow triggers or watched paths change.
