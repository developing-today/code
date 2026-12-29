# ID game worlds

[Play Midway](https://id-launchpad.developing-today.workers.dev/try/player/?app=midway) · [Store](https://id-launchpad.developing-today.workers.dev/try/store/) · [Download offline games](https://id-launchpad.developing-today.workers.dev/try/midway.download) · [Implementation plan](../../.opencode/plans/id-game-worlds.md)

## Start a game

The same shelf includes 51 Midway games, 32 earlier games and interactive simulations, and [Bloom Commons](https://id-launchpad.developing-today.workers.dev/try/player/?app=garden). Try a card game with a short first round, a puzzle, a long colony simulation or a two-seat race. **Two players** filters by rules and **Friend links** filters by network support. These filters overlap. A friend can share controls in a solo game. Eight additional tables offer one to four local seats with computer players. Their private hands and turn scheduler remain local. The optional league is a separate, self-reported ranking.

Choose a title to see its controls. Tap the board where supported, press a pad button, or use the keyboard. Some games have a command line as well. **Browse** returns to the shelf without replacing the current game until another title is selected. Choose the text view to inspect the original game state. The download bundles the 83 local game programs into one HTML file for a modern WebAssembly browser. Open it in a browser with local file access. The online garden, sign-in and network sessions require the hosted edition.

## Rendering and feedback

The browser reads the same Roc state used by other hosts. Hit areas track the drawn figures at the displayed scale, including letterboxing. The renderer keeps the guest's original view available. The animation overlay uses move differences to animate actors, rolls, captures and selections. It does not advance play, intercept taps or change saved state. It limits simultaneous effects, respects reduced motion and stops when there is nothing to animate. Desktop, tablet and phone use the same module. This release adds browser capabilities and makes no new native console claims.

The store generates three views per local title from deterministic, freshly initialized games. [Playthroughs](../../pkgs/id/examples/roc-web-wasm/test/playthroughs.mjs) and [legacy moves](../../pkgs/id-explorer/legacy-plays.mjs) drive the actual guests at packaging time. An opening, an intermediate position and a later position pass through the game renderer. A separate set of three garden examples uses the same drawing code as the public garden. No private games, profiles, screenshots or save files are collected. Store lists draw covers near the viewport, and browsing does not start 83 guests.

## Identity and sessions

A player can enter as a guest or use the same Launchpad account as the store. The hosted player reads a minimal account response from the same origin. A nickname, badge colour and recent results are stored in the browser under the appropriate local profile. They do not follow an account onto another device. Saves remain in their respective games and existing export controls. Peer names are casual aliases. Neither a name nor an invitation proves an account identity.

In a supported game open the friend controls and send the invitation privately. A fresh game starts once both browsers join. Leaving restores the preceding local game. Use two tabs on one device or opt in to Iroh for an encrypted browser connection through a public relay. In a board game a completed turn can pass control. A simultaneous game can reserve different controls. A solo game can share one set. A link is for one friend, not a public server or a ranked match. The 52 supported games exchange constrained moves and ticks with sequence and state checks. The peer library loads only on request. The relay can throttle traffic. Do not use the shared-seed protocol for a concealed hand against an untrusted opponent. Casino games use in-game scores only. See the [protocol and transport tests](../../pkgs/id-explorer/player/club/peers.md).

## One continuous public game

Bloom Commons has 1,024 plots with 1,024 planting spaces each. Anyone can plant one of four flowers, water a bud and collect nectar from a bloom. A plant is permanent. Each flower provides one shared collection per UTC day, so the world keeps supplying nectar after every tile has bloomed. The guide, world map, plot selection, zoom, retry indicator and totals work in the browser. A change is durable when accepted by the server. A closed tab cannot retry pending changes.

A plot has exactly one writer among 16 SQLite-backed Durable Objects. It applies up to 24 ordered actions per request to the latest plot inside one transaction. The release uses [Roc rules](../../pkgs/id/examples/bloom-commons/main.roc) to materialize all 108 transitions once per isolate. Batches cannot regress a tile, score a flower twice or replay yesterday's harvest. The client reads one plot, refreshes after becoming visible and batches drag gestures. Cached totals are approximate while players update individual plots. The global view aggregates counts, avoiding a read of every cell. This layout limits each operation to one small plot and a bounded batch.

A million addressable tiles do not imply a million simultaneous actors. The [worker exercise](../../pkgs/id-explorer/test/garden-worker.mjs) checks concurrent requests, every plot and competing harvests in isolation. For a larger exercise, [fill the entire garden](../../pkgs/id/examples/bloom-commons/full-world.mjs) with 1,024 synthetic guests, then have them all try to harvest one flower. The [replay benchmark](../../pkgs/id-explorer/test/atlas-perf.mjs) measures guest updates and restoration on a Linux runner. These exercises do not measure a phone's frame time or the capacity of a live region.

## Other worlds worth scaling

[Loomdeep Realms](https://id-launchpad.developing-today.workers.dev/try/realms/) already offers persistent halls. Keep its long-running economy separate from quick friend matches. These additional designs are candidates for future work.

| Game          | Shared resource and ownership                                                                                 | Test before opening a large world                                                      |
| ------------- | ------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------- |
| Territory     | Own a district per shard and exchange border claims at fixed epochs.                                          | Replay competing boundary claims in both arrival orders. Prove no duplicate ownership. |
| Delta Works   | Publish catchment outflow once per tick and move only a summary downstream.                                   | Conserve water through flooded districts, retries and delayed neighbours.              |
| Cells         | Simulate active chunks, share border rows and skip sleeping regions.                                          | Compare a million-cell tiled world to the single-grid rules over many generations.     |
| Lantern Karts | Race a few live drivers. Let thousands compete asynchronously using verified input replays and nearby ghosts. | Re-simulate every accepted finish and cap ghosts streamed to a slow phone.             |

For a 1,000-player target measure 1,000 distinct clients, sustained and burst traffic, an intentionally crowded plot and even distribution. Track write latency, errors, cache hits, storage growth, redraw time and billing. First use isolated objects and synthetic identities. Stop increasing load on rising backlog or lost updates. A public relay is unsuitable for that exercise.
