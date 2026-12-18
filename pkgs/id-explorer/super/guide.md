# Running and extending Super

Enter from the Super link on Launchpad or open `/try/super/`. The hotel uses the same public origin as the game player. A separate private Explorer deployment can serve the shell without gaining access to the official world.

## First visit

Walk with WASD, the arrow keys or the left thumb pad. Use X or tap a nearby object. Space jumps and Shift runs. Hold Run while moving and jump just before reaching a pitch rail. Walk north around the reception desk for the arcade. Check the desk for help, stop at the bar for a drink or visit the patch counter to make jackets using room stamps.

Press Enter or Chat to send a public message. The hotel records messages and movement. The menu shows who is present, lets you mute someone and opens your route journal. Display names and jacket colors are chosen by visitors. Do not use them as proof of identity.

Try the Rally machine in the first bank. Practice is local. The shared match has six alternating turns. Another visitor can watch the active player from the menu. Pausing a practice run allows one-tick steps. The personal record book separates these from ordinary play. Cloud replay backup requires a signed-in account and explicit opt-in.

## Integration map

| Change                         | Starting point                                                                                    | Check                                                                                              |
| ------------------------------ | ------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------- |
| Add a web app to the warehouse | Register its first-party listing in Launchpad, then inspect the route allowlist in play.mjs       | Unique ID, same-origin route, safe framing, return and offline behavior                            |
| Promote a cabinet              | Adjust the ordered selection in catalog() in play.mjs                                             | 24 distinct titles, correct touch controls, no self-launch                                         |
| Record a game                  | Follow [the run SDK example](sdk.md) and the Rally reducer                                        | Recompute every frame, mutate an input, reject replay drift                                        |
| Add a score view               | Use [personal records](boards.md) and a versioned scoring rule                                    | Separate offline, assisted and changed-setting runs, configure a trusted issuer for official ranks |
| Build an interactive prop      | Add a footprint in floor.mjs and an action in main.mjs                                            | Test adjacent reachability and keep a passage open                                                 |
| Share the prop                 | Define a bounded schema and authorization in world.mjs, subscribe with watch and submit via write | Conflict, disconnect, restart, hostile payload and two-user checks                                 |
| Change a festival              | Edit wardrobe.mjs packs and pass skin to the painter and sound engine                             | Unchanged geometry, receipts and save compatibility                                                |
| Store a large object           | Feed a byte stream to writeSegments and persist its trusted root after every block has a receipt  | Range integrity, cancellation, quotas and orphan cleanup                                           |

See [the acceptance ledger](../../../doc/super/README.md), [transport](tube.md), [room authority](sync.md), [storage and capacity](history.md), [floor](floor.md), [art](art.md), [atmosphere](atmosphere.md) and [shared games](backroom.md). Keep all first-party browser dependencies in build-starter.sh and sw.mjs. Test, benchmark and authority modules stay out of browser assets.

## Verification

Use Fleet against a pushed revision. Start in pkgs/id-explorer on a Node 24 Linux runner with npm and unzip. Run `node --test super/*.test.mjs test/super.test.mjs`. The workerd integration uses `npm install` then `node super/websocket.mjs`. The browser probes require playwright-core and CHROME_BIN pointing to Chromium. Run `node super/smoke.mjs` and `node super/travel-smoke.mjs`. The latter stubs the network for predictable travel, and the separate Worker probe exercises two real sockets against isolated SQLite. No test needs production writes.

## Release and rollback

The existing id-explorer workflow builds the staged assets, publishes the public Worker, and checks its version and catalog. Check the live Super HTML, module types, catalog entry, CSP and WebSocket handshake separately. The new SQLite migration is additive. Preserve SuperWorld and its namespace during failures. For an emergency disablement, hide the listing and link and return 503 from the socket route. Never discard the namespace to roll back a visual defect.
