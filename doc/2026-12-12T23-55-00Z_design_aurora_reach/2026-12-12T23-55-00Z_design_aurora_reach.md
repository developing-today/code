# Aurora Reach

## One world, local work

Sailing uses one continuous 4096 × 4096 torus with 4096 geographic sectors. Every sector contains 16 lighthouses. A boat has a crew color and a heading. Personal voyages, course rewards and save replay belong to the pure Roc app. The shared goal is relighting all 65,536 beacons. Any sailor can help. A crossing changes who receives the boat's position, never the world or its coordinate system.

The public Launchpad worker maps a validated sector number to a stable SQLite Durable Object via the existing STORE binding. A player opens one active WebSocket and watches nearby sectors near the edge. Sectors keep a single durable bit mask. Presence is ephemeral. A new position supersedes the previous one. Movement never needs a central directory or a database write. A sector emits at most one coalesced view per 200 ms during motion. Very crowded sectors rotate samples of 64 boats while reporting the total population. Limit each object to 128 active boats and 256 total sockets. A rejected boat can sail away and reconnect. This is an area limit, not a promise of unlimited crowd density. Standard WebSockets keep an active sector resident. Time out stale sessions, stop idle timers and release empty sectors.

## Private expeditions

The browser can also host a separate, invited Iroh network on the same chart. Each participating computer can invite other sailors. Use the existing pinned Iroh WebAssembly package and fixed public relays, with explicit user action. Invitations are fragments. Do not send them, accounts or browser saves to the game server. Exchange bounded position and beacon events between peers. On entering an area, request its current lights. Duplicate or reordered lighting events converge by bitwise union. Private sightings do not write to public storage. Private peers are trusted collaborators. There is no competitive score authority, global live roster or durable Iroh service.

## Validation

Use Fleet for actual workerd socket tests, synthetic peer topology tests, browser navigation, live relay probes and Roc host fixtures. Record observed counts separately. Emulated sessions on one runner do not measure public internet throughput or relay capacity. Run the load driver against an isolated local binding on a runner, never against Launchpad.
