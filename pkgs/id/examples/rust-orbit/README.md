# Orbit Arcade

Orbit Arcade is a manually ticked [Plaza ABI v1](../roc-world/ABI.md) world
(`plaza_guest!(Orbit)`) for `orbit-arcade/edge-descent` (#13606). On a 4×4
board the cannon `A` sits on the bottom row at (2,3). One target `T` starts at
(3,0), and the formation heads east. The wave starts at the end of tick 3. Steer
the cannon by at most one lane and fire before the formation reaches the cannon
row.

The level has one cannon seat. Each order is a steer/fire pair for the next
logical tick; order and piece ids must be 1–16 bytes of ASCII alphanumerics,
`-`, or `_`:

- `{"kind":"QueueControls","id":"q4","for_tick":4,"steer":1,"fire":true}` queues an order (`queued`). `steer` is -1, 0 or 1. Calling `QueueControls` when the wave is not `active` returns `refused-phase`.
- Sending the same order again, or `{"kind":"Redeliver","ref":"q4"}`, leaves exactly one order (`already-folded`), before or after its tick. `Redeliver` returns `unknown-ref` for an unseen id and `refused` if `ref` is missing or not a string.
- A second distinct order for the same tick is `refused-occupied`. An order for any tick but the next one is `refused-tick`.
- `{"kind":"Tick","number":4}` advances the one logical clock to tick 4. A tick that already ran is `already-advanced`, ticking outside the `active` phase is `refused-phase`, and skipping ahead is `refused-gap`. Any `event` tag is host journal metadata that the guest does not read.
- `{"kind":"RenderFrames","count":120}` is `presentation-only`. Redraws and views never advance the simulation.
- `{"kind":"NewWave"}` starts the level layout again once a wave is over (`new-wave`), keeping the tick and score; calling it while `active` returns `refused-phase`.
- Non-UTF-8/invalid JSON, unknown `kind`, or malformed fields return `refused` and leave state unchanged.

A tick applies the order's steering (clamped at the board edges) and spawns a shot at the cannon for a requested fire. Then every shot moves north one square, and shots leaving the board are discarded. On every fourth tick the formation moves one column (`shift`). If any target would leave the board, the whole formation descends one row and reverses instead (`descend`). Collisions are resolved at the resulting positions in stable shot-ID order, and each defeated target scores 10 once. No targets left is `wave-clear`; a target on the cannon row is `overrun`. The outcome names what happened, joined in that order (for example `steer-fire-and-descend` or `hit-T-and-clear`), or `advanced` when a tick produces no notable sub-events.

The wave asks the host for no timer or other capability, so ticks are manual. Host events (participant 0) never drive it. `records` publishes the domain state as JSON with keys `tick`, `cannon` (`[x,3]`), `targets` (`[{"id":...,"at":[x,y]}]`), `formation_direction` (`"E"` or `"W"`), `shots`, `pending` (`[{"id":...,"for_tick":...,"steer":...,"fire":...}]`), `score`, `phase` (`"active"`, `"wave-clear"`, or `"overrun"`), and `outcome`. `snapshot` adds `"v":1` and `"folded":[...]` (bounded to at most 32 FIFO order ids, `FOLDED_LIMIT = 32`), which is host deduplication memory rather than domain state. Restoring a snapshot into a fresh instance gives byte-identical records, view and snapshot. Snapshots failing validation (wrong version, cannon not on row 3, invalid `formation_direction`, `pending.len() > 1` or `for_tick != tick + 1`, more than 16 targets/shots or invalid ids, or more than 32 / invalid `folded` ids) restore the starting level; `outcome` strings are truncated to 64 characters on restore. `view` is presentation only: a 32×8 `plaza_sdk::screen::Screen` JSON document showing `"Orbit Arcade"`, the 4×4 text grid (`A` cannon, `T` target, `|` shot, `.` empty), `tick=<t> score=<s> heading=<E|W>`, the queued next order (`next t<n> steer=<±s> fire=<yes|no>` or `next: no order`), and `<phase> <outcome>` (`-` when empty).

## Build and verify

From this directory, on a development machine with the `wasm32-unknown-unknown` target installed:

```sh
cargo test --locked
cargo build --release --locked --target wasm32-unknown-unknown
node verify-edge-descent.mjs target/wasm32-unknown-unknown/release/rust_orbit.wasm
```

The regular ID host plays the same module in the `id-worlds` sandbox test:

```sh
cd ../..
ORBIT_WASM="$PWD/examples/rust-orbit/target/wasm32-unknown-unknown/release/rust_orbit.wasm" \
  cargo test -p id-worlds --lib built_orbit -- --ignored
```

## Run

```sh
id serve --world --world-admin-token "$WORLD_ADMIN" \
  --world-module target/wasm32-unknown-unknown/release/rust_orbit.wasm
```

Join with an authorized `id world join` session and send an input such as `{"kind":"QueueControls","id":"q4","for_tick":4,"steer":1,"fire":true}`, then `{"kind":"Tick","number":4}`.

## Scheduled CI coverage

Scheduled validation for `pkgs/id` (including this Rust orbit world example) is tracked in the [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md) and runs via [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml) (`id`, daily at `08:41 UTC` via `41 8 * * *`, plus `workflow_dispatch`, with `10`–`360` minute per-job timeouts).
