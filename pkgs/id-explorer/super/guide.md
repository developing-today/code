# Running and extending Super

Enter from the Super link on Launchpad or open `/try/super/`. The hotel uses the same public origin as the game player. A separate private Explorer deployment can serve the shell without gaining access to the official world.

## First visit

Walk with WASD, the arrow keys or the left thumb pad. Use X or tap a nearby object. Space jumps and Shift runs. Hold Run while moving and jump just before reaching a pitch rail. Walk north around the reception desk for the arcade. Check the desk for help, stop at the bar for a drink or visit the patch counter to make jackets using room stamps.

Press **R** or choose **Read the room** from the hotel menu for a short list of nearby landmarks and directions. Close the panel to walk or use X. If the browser cannot draw the hotel, this [text view](room-text.md) opens automatically. Individual games may still need graphics.

Choose **Private contact** beside a visitor in the hotel menu to add a private nickname or a star. Manage your local list in **My friends**. It does not create a mutual friendship or send anyone a notification. [Contact settings](contacts.md) and [future hotel roles](roles.md) describe the limits.

Press Enter or Chat to send a public message. The hotel records messages and movement. The menu shows who is present, lets you mute someone and opens your route journal. Display names and jacket colors are chosen by visitors. Do not use them as proof of identity.

At the reception desk, signed-in visitors can open Postcards. Pick a contact and allow mail. When both people have allowed each other, either can leave a postcard, including while the recipient is away. Open the desk to collect or delete mail. Mail expires after 30 days. A contact block applies to postcards. Mute room chat separately from the hotel menu.

Try the Rally machine in the first bank. Practice is local. The shared match has six alternating turns. Another visitor can watch the active player from the menu. Pausing a practice run allows one-tick steps. The personal record book separates these from ordinary play. Shared turns are scored by the server. Signed-in players can opt into the court top ten and remove their listing. Cloud replay backup requires a signed-in account and explicit opt-in.

At a Launchpad cabinet like **Comet Rally**, walk up until its **X** prompt names the game, then press **X** or tap the cabinet. Comet Rally opens the shared Launchpad player; start with **Throttle** (W) and steer with **Left** or **Right** (A or D). This is a separate game from the hotel's shared Rally match. Choose **Close game and return to hotel** (×) to resume walking in the arcade without reloading the hotel. On touch screens, see [Super on a phone](../../../doc/super/phone.md) for tap-to-walk and full-screen controls.

Across the center aisle, play Lanterns with F and J or tap the two pads. Drift is slower than Rush. You can retry the same chart, watch a replay or step through the actions. The record is personal.

In the Launchpad player, eligible solo games have an optional recording control. Bricks, Paddle Ball, Pacifism and Asteroids provide board views. Other supported games show events. See [solo replay limits](../player/run-trail.md).

## A room for your group

Sign in to Launchpad and open **Hotel menu → Rooms → My room**. Your room starts closed. Name it and choose visitors from your contacts or copy an invite. Anyone signed in with a valid link can use it until you revoke it or block them. **Leave room** returns to the public hotel. These rooms record activity too. [Room controls](places.md), [admission and limits](places-server.md) and [two-account checks](signed-smoke.md).

## Your room controls

The hotel menu has dances, a hat tip and stickers. Use **Room safety** to manage blocks. Block prevents room chat both ways for 30 days and hides the visitor on your screen. They can still see you in the public hotel. Signed-in visitors can report a recent message. Reports expire after seven days. There is no automatic penalty or guarantee of staff review. See [retention and limits](safety.md).

In **Route journal**, choose **Around me** to scrub the last minute of nearby motion. A yellow ring marks you. The surrounding bodies omit names, text and profile details. The preview uses a simplified floor plan. It is sampled in this tab and is never uploaded. Reloading discards it. Clearing the journal also clears this buffer. New movement starts a fresh buffer.

Use **Dress booth** at the bar to change the fabrics, table and rug. The sample is private until you share. In the hall, try a dance grid or a lantern layout. See [event controls](events.md), [shared objects](table-authority.md) and [station history](registration.md).

## Integration map

[Make your first playable cabinet](new-cabinet.md) with one generator command. Start with a courier game, change the rules, and check the replay before adding a listing.

| Change                         | Starting point                                                                                                       | Check                                                                                              |
| ------------------------------ | -------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------- |
| Add a web app to the warehouse | Register its first-party listing in Launchpad, then inspect the route allowlist in play.mjs                          | Unique ID, same-origin route, safe framing, return and offline behavior                            |
| Promote a cabinet              | Check the base order in play.mjs and pinned titles in curation.mjs. An accepted closure can refresh the other titles | 24 distinct titles, correct touch controls, no self-launch                                         |
| Record a game                  | Follow [the run SDK example](sdk.md) and the [Lanterns implementation](lanterns.md)                                  | Recompute every frame, mutate an input, reject replay drift                                        |
| Add a score view               | Use [personal records](boards.md) and a versioned scoring rule                                                       | Separate offline, assisted and changed-setting runs, configure a trusted issuer for official ranks |
| Build an interactive prop      | Add a footprint in floor.mjs and an action in main.mjs                                                               | Test adjacent reachability and keep a passage open                                                 |
| Share the prop                 | Define a bounded schema and authorization in world.mjs, subscribe with watch and submit via write                    | Conflict, disconnect, restart, hostile payload and two-user checks                                 |
| Change a festival              | Edit wardrobe.mjs packs and pass skin to the painter and sound engine                                                | Unchanged geometry, receipts and save compatibility                                                |
| Store a large object           | Feed a byte stream to writeSegments and persist its trusted root after every block has a receipt                     | Range integrity, cancellation, quotas and orphan cleanup                                           |

See [the acceptance ledger](../../../doc/super/README.md), [transport](tube.md), [room authority](sync.md), [account changes](auth.md), [storage and capacity](history.md), [floor](floor.md), [art](art.md), [atmosphere](atmosphere.md) and [shared games](backroom.md). Keep all first-party browser dependencies in build-starter.sh and sw.mjs. Test, benchmark and authority modules stay out of browser assets.

## Verification

Use Fleet against a pushed revision. Start in pkgs/id-explorer on a Node 24 Linux runner with npm and unzip. Run `npm install` and `npm run test:super`. The workerd integration uses `node super/websocket.mjs`. The browser probes require playwright-core and CHROME_BIN pointing to Chromium. Run `node super/smoke.mjs` and `node super/travel-smoke.mjs`. The latter stubs the network for predictable travel, and the separate Worker probe exercises two real sockets against isolated SQLite. The [online test](online-smoke.mjs) connects two browsers to a local Worker. Run the [release check](release-smoke.mjs) against the public URL only after deployment. It creates ordinary temporary guest presence and no messages or game edits.

## Release and rollback

The existing id-explorer workflow builds the staged assets, publishes the public Worker, and checks its version and catalog. Check the live Super HTML, module types, catalog entry, CSP and WebSocket handshake separately. The new SQLite migration is additive. Preserve SuperWorld and its namespace during failures. For an emergency disablement, hide the listing and link and return 503 from the socket route. Never discard the namespace to roll back a visual defect.
