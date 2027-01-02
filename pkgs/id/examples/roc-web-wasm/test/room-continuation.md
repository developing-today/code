# Recover concurrent Roc duels after process death

Run the same two-seat Loomdeep expedition and Tide Lines match as the [guest continuation check](cold-continuation.md). This experiment adds a process boundary, persistent loopback connections and a SQLite writer. Its purpose is to find the first point at which a lost response, a restart or a larger population changes a game.

## Reproduce

Use Fleet on Linux with Node 24. From the repository root dispatch the following command against the revision under review. The driver binds only an ephemeral loopback port. Its sole option, `--endurance`, extends the largest level from 320 to 4,096 events per room and adds a restart at event 4,095. It creates synthetic players and a temporary database for each size. No deployed server or user account participates.

```sh
cd pkgs/id
nix-shell ../id-explorer/starter-tools.nix --run 'set -eu
for app in loomdeep tide-lines; do
  bash apps/$app/web/build.sh
  bash apps/$app/program/build.sh
done
node examples/roc-web-wasm/test/room-continuation.mjs --endurance'
```

The first level runs one Loomdeep duel. Subsequent levels split rooms equally between the two titles. Each player has a persistent connection and a distinct seat ID. A room also has one watcher and, for Loomdeep, a clock. Another watcher reads its initial view, then stops consuming responses. The program counts players, watchers and clocks separately. One room holds two players at most.

## What counts as success

1. The parent advances one continuous [roc-web-wasm ABI v1](../ABI.md) guest per room with a deterministic input tape. Loomdeep must keep both owners, follow its expected seasonal clock and preserve a pending order. Each completed Tide Lines match must give X a win in seven placements. Player IDs differ between rooms so a swapped checkpoint cannot silently pass.
2. A child process runs compiled [Plaza ABI v1](../../roc-world/ABI.md) guests (`plaza_snapshot`/`plaza_restore`, compared against the parent's `web_snapshot`/`web_view`/`web_records`/`web_wants` outputs). It persists the seat roster once and stores the current guest snapshot, event number and most recent command together in one SQLite row per room. A transaction uses WAL and full synchronization. A commit number is local to its room.
3. At events 3, 255, 256 and 257 the child commits all rooms but sends no client acknowledgements. The parent checks the committed state, sends SIGKILL and waits for exit. The next process receives the database path and the next cut number. It has to recover the roster and every guest from disk. Both players and the watcher must see their original shared screen. Each restored guest starts with a different seed.
4. Retry the lost command under the same seat and number. Expect one receipt and zero additional writes. Reject a changed player command, the other seat's replay, an input from a watcher, a player-generated clock tick, a skipped number and a request for another room. Compare all later acknowledged snapshots by SHA-256. Compare exact snapshots, records, subscriptions and player screens at cuts and at the finish.
5. Stop at the first mismatch, a five-second round, three consecutive rounds taking at least one second each, a 120-second level (360 seconds for the extended level), or a sampled sum of parent and child peak RSS above 1.5 GiB. Each snapshot must stay below 2,048 bytes. Reproduce a failure with its logged population, event, room and input. No randomized play or live service is required.

## Read the measurements

- The standard run sends 320 rounds at each level with one command outstanding per room. The next round waits for all rooms. A slow commit affects the whole round. This sets an upper bound on outstanding work and cannot establish throughput under an unbounded queue.
- `inputCommitMs` compares the client send and the return of SQLite's committing statement on the same Linux monotonic clock. `playerAckMs` includes the reply and state digest. Clock acknowledgements and the parent's notification of intentionally lost replies are separate. Reconnection starts just before killing the previous process and ends at each player's first correct screen, including process startup, loads and roster lookup.
- `durableUpdates` counts committed game row changes. Roster setup is excluded. The 250 ms idle sample must add zero rows. These are logical changes. Physical writes can differ. The database measure samples the file plus WAL, excluding shared memory. Peak child RSS includes the Node runtime. `tcpBytes` sums client socket counters, excluding packet headers, unread kernel buffers and the observer IPC channel.
- A paused reader tests isolation. Its buffers may absorb the entire trace. The experiment does not establish the point of TCP backpressure. These guests expose one shared screen per room. Private per-seat content, wide-area connections, Iroh route changes, host power failure and the production World service each require separate trials.

## Host ABI & Platform Contract

- **Parent/child ABI parity:** Pairs a continuous 14-export [`roc-web-wasm` ABI v1](../ABI.md) parent guest (`web_abi_version() -> 1`, `web_snapshot`, `web_view`, `web_records`, `web_wants`) with a SQLite-backed 16-export [Plaza ABI v1](../../roc-world/ABI.md) child guest (`plaza_abi_version() -> 1`, `plaza_compiler_dialect_version() -> 1`, `plaza_state_codec_version() -> 1`, `plaza_snapshot`/`plaza_restore`).
- **Capability & wants governance:** Subscription outputs verified across SIGKILL recovery cuts conform to [`WANTS_PROTOCOL.md`](../../../crates/id-caps/WANTS_PROTOCOL.md) and [`ABI.md#capability-protocol`](../../roc-world/ABI.md#capability-protocol).
- **Peer stdio contract:** Distinct from the 3-callback native `x64musl` and `arm64musl` stdio platform ([`../../roc-stdio/platform.roc`](../../roc-stdio/platform.roc)), which does not emit browser records or Wasm snapshots.

## Fleet Schedule & CI References

- [Fleet Schedule Registry](../../../../../doc/fleet-schedule-registry.md) — canonical inventory of scheduled CI workflows and fleet automation cadences.
- [ID Workspace Checks](../../../../../.github/workflows/id-check.yml) — scheduled daily at `41 8 * * *` (`08:41 UTC`) plus `workflow_dispatch`.
- [ID Roc Game Checks](../../../../../.github/workflows/id-roc-game.yml) — scheduled daily at `17 7 * * *` (`07:17 UTC`) plus `workflow_dispatch`.
- [Patch-Series Exchange Contract](../../../../../doc/living/patch-series-exchange.md) — flat `r3` Drive patch-series publication and verification contract.
