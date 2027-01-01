# Drift Haven

Play [Sky Courier](https://id-launchpad.developing-today.workers.dev/try/haven/) or [visit Dock 1](https://id-launchpad.developing-today.workers.dev/try/haven/?dock=1). For a game night, open [Crew Calls](../crew/README.md) from a dock and share an invitation. The same dock links to [Signal Loom](../signal/README.md). Share a puzzle number to compare solutions.

## First delivery

1. Buy four food at Fern, fly to Ember and sell them. Your 24 credits become 48.
2. Buy four ore and fly to Halo. Selling brings you to 76. Your companion grows and your hold expands.
3. Buy three prisms, take them to Fern and sell them. You finish with 97 credits in three flights.
4. Select **Start next voyage** for a new route. The command-line and Plaza hosts use the [same Roc program](../../id/apps/sky-courier/README.md).

Solo progress saves in this browser profile. Save a file before clearing your browser or switching devices. Anyone using the same profile can read that save. File imports require a matching round trip through the game and confirmation before replacement.

## Play together

Choose **Shared dock** on public Launchpad. Sign in with your Launchpad account and explicitly join to take a berth. Fellow residents can visit cabins, wave, trade and gift goods. Light successive beacons by completing three supply bars. Every contribution earns a star. At two, four and six stars, select new decor. The next beacon costs more every third round until each bar needs six goods.

- Each dock has 64 places. Choose among 64 docks, each backed by an independent SQLite object. This makes 4,096 berths across the service. It does not establish a concurrent traffic limit. Friends with the same dock link see the same world. Anyone with the link can read it, including the most recent 16 events. Call signs are assigned per dock. Cabin art, stars, offers and activity are public. Chat and forum links open public named rooms.
- You start with one unit of each good and six energy. Each gather costs one energy. One charge returns each minute up to six. Hold at most 30 per good, including a reserved offer. A single offer reserves one unit until you cancel or a neighbor accepts. Leaving clears the berth, stock and offer and starts a ten-minute wait to rejoin. A full dock can reuse the oldest berth after 30 days without a dock action.
- Each confirmed action checks the account and revision in one transaction on that dock’s SQLite Durable Object. When you gather supplies, neighbors can gather at the same time. Your private cabin revision changes after your actions, incoming gifts, trades and guestbook changes. Shared actions and older clients still require the exact dock revision. A stale action refreshes the view without repeating the purchase or spending another charge. No unattended timers or writes. While the dock is open, updates refresh about every 15 seconds, stopping after five idle minutes. A matching private view can skip the download until a dock action, activity expiry, energy change or account switch. While active neighbors gather, the browser keeps the shared roster and refreshes your balances and dock revision. This also keeps the controls in place during background updates. Use **Refresh** to check changes.
- Jump to **Neighbors**, visit a cabin and sign the guestbook with a preset greeting. Each cabin shows the six most recent visitors who signed, one public entry per visitor. Visitors can change or retract their own greeting. Owners can clear their guestbook. Leaving the dock removes your entries.
- Open the crew puzzle from a dock and finish in 150 turns or fewer to post a score. The Worker replays each move and keeps only your best turn count for that beacon. The first solution earns one star. Lighting the beacon starts a new board. A regular challenge link stays independent of the scoreboard.
- Solo credit, cargo and file imports stay separate. The public world accepts only game actions. A companion chosen in your public cabin is independent of the one on your ship.

## Play without a connection

Download Sky Courier from **How to play & keep your voyage**, Signal Loom from **How to play & controls**, or Crew Calls from the planner footer. Open each HTML file in a browser with JavaScript enabled. It contains the application alone. Move an existing voyage using **Save to file** and **Open voyage**. Shared docks and links sent to friends open the public website online.

## Compatible refreshes

The optional `X-Haven-View` response header identifies one public projection and viewer seat. A client holding the complete frame may echo that header on a read or action in the same dock. When the JSON includes `reuse`, match it to the saved and returned headers, retain the public fields and replace `version`, `signedIn` and `me` from the reply. On a mismatch, clear both validators and request a full GET. Never repeat a purchase or gather automatically. The independent ETag still covers the entire private frame.

Older clients receive complete frames. New public activity, an expired badge, a different seat, an unknown hint or a cold start also causes a complete response. The hint grants no account or command privileges.

## Verification

Run through Fleet from `pkgs/id-explorer` in the existing Chromium shell with dependencies installed.

```sh
node --experimental-transform-types --test test/*.test.mjs
bash test/haven-browser.sh
# Optional loopback run, Node 24 with at least 8192 file descriptors
node test/haven-concurrency.mjs
```

The focused script stages only the three activities and one Roc module. It exercises disposable passkeys and local workerd storage. The full browser test can also run after `bash build-starter.sh` with `node test/haven-browser.mjs`. No live dock writes are needed.

## Client module API (`address.mjs`, `dock.mjs`, `scene.mjs`)

- **`address.mjs`**: `lastDock` (`64`) sets the valid dock ceiling; `dockNumber(raw)` parses `1..64` (matching `/^[1-9][0-9]?$/`) and returns `0` for missing or invalid inputs so only the UI defaults them.
- **`dock.mjs`**: `setupDock(pets, goods)` initializes the shared-dock UI controller, polling loop, and account/refresh controls.
- **`scene.mjs`**: `sceneSvg(state)` produces deterministic, non-animated SVG postcard markup (`haven-` paint-server prefix) for standalone store art; `drawScene(node, state)` renders into a DOM node with a unique per-render prefix and respects `prefers-reduced-motion: reduce`.
