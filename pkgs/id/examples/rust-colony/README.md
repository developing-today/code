# Colony

Colony is a [Plaza ABI v1](../roc-world/ABI.md) world (`plaza_guest!(ColonyWorld)`)
for `colony/two-deliveries` (#13605). A worker `@` hauls ore from a 4×2 board to
the stockpile `S` at (0,1). The worker starts at (1,1), with ore `*` at (1,0)
and (2,1). The pack holds one ore. Deliver two ore to the stockpile to meet the
supply goal.

Each input names an action and carries an `event` id (1–16 bytes of ASCII
alphanumerics, `-`, or `_`):

- `{"kind":"Mine","direction":"E","event":"m1"}` takes the ore in the adjacent square and leaves the worker in place (`extracted`). A full pack refuses (`pack-full`); no ore there is `empty`.
- `{"kind":"Walk","direction":"W","event":"w1"}` moves one square (`moved`). The board edge and ore squares are `blocked`.
- `{"kind":"Deposit","event":"d1"}` moves the carried ore to the stockpile (`stored`), only on the stockpile (`not-at-stockpile`) and only with ore in the pack (`empty`). The second delivery is `supply-goal-met` and the phase becomes `supplied`; after that every action is `already-supplied`.
- Directions are `N`, `E`, `S` and `W`. Non-UTF-8/invalid JSON or an input with a missing or invalid `event`, an unknown kind, or a bad direction is `refused` and changes nothing.

The two ore are conserved across the board, the pack and the stockpile. Delivering an `event` id already present in the bounded 32-entry FIFO replay window (`FOLDED_LIMIT = 32`) is `already-folded` and changes nothing, so a replayed delivery applies once (once full, the oldest recorded id is evicted on the next accepted event).

The colony asks the host for no timer or other capability (inheriting `plaza_sdk::World::wants`'s default `"{}"` via `plaza_wants`; see [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) and [`ABI.md#capability-protocol`](../roc-world/ABI.md#capability-protocol)), and host events (participant 0) never drive it. `records` publishes the domain state as JSON with keys `worker`, `ore_cells`, `pack_ore`, `stored_ore`, `phase` (`"working"` or `"supplied"`), and `outcome`. `snapshot` adds `"v":1` and `"folded":[...]` (at most 32 valid event ids), which is replay memory rather than domain state. Restoring a snapshot into a fresh instance gives byte-identical records, view and snapshot. A snapshot that fails validation (wrong version, out-of-bounds or duplicate `ore_cells`, ore under the worker, `pack_ore` outside `0..=1`, `stored_ore` outside `0..=2`, ore not conserved, a phase that does not match the stockpile, or more than 32 / invalid `folded` ids) restores the starting layout; `outcome` strings are truncated to 64 characters on restore. `view` is presentation only: a 32×6 `plaza_sdk::screen::Screen` JSON document showing the `"Colony"` header, the 4×2 grid, `pack=P/1 stored=S/2`, the `@ worker * ore S stockpile` legend, and `<phase> <outcome>` (`-` when empty).

The pure domain (`Colony::step`) is kept apart from the [Plaza ABI v1](../roc-world/ABI.md) entry points (`plaza_sdk::plaza_guest!`, exporting the 14 core `plaza_*` symbols plus `memory` and omitting the two optional paired guest-profile getters `plaza_compiler_dialect_version` and `plaza_state_codec_version` under legacy unprofiled admission), so the oracle tests check it directly as well as through the guest.

## Build and verify

From this directory, on a development machine with the `wasm32-unknown-unknown` target installed:

```sh
cargo test --locked
cargo build --release --locked --target wasm32-unknown-unknown
node verify-two-deliveries.mjs target/wasm32-unknown-unknown/release/rust_colony.wasm
```

The regular ID host plays the same module in the `id-worlds` sandbox test:

```sh
cd ../..
COLONY_WASM="$PWD/examples/rust-colony/target/wasm32-unknown-unknown/release/rust_colony.wasm" \
  cargo test -p id-worlds --all-features --lib built_colony -- --ignored
```

## Run

```sh
id serve --world --world-admin-token "$WORLD_ADMIN" \
  --world-module target/wasm32-unknown-unknown/release/rust_colony.wasm
```

Join with an authorized `id world join` session and send an input such as `{"kind":"Mine","direction":"E","event":"m1"}`.

## Package layout, unit tests & scheduled CI coverage

- **Standalone crate (`Cargo.toml`)**: Intentionally declares its own `[workspace]` (`resolver = "2"`, outside the `pkgs/id` workspace), builds `crate-type = ["cdylib", "rlib"]` with `[profile.release]` `opt-level = "s"` and `strip = true`, and depends solely on `plaza-sdk` (`../rust-world`). It has no `app.toml` manifest and is loaded directly as a world module via `id serve --world --world-module ...`.
- **Rust unit-test suite (`src/lib.rs`, `7` `#[test]` functions)**:
  - `two_deliveries_replays_the_fixture_oracle` — replays the `colony/two-deliveries` fixture oracle directly against `Colony::step`.
  - `ore_is_conserved_across_cells_pack_and_stockpile` — asserts the two-ore conservation invariant across board cells, pack, and stockpile.
  - `guest_replays_two_deliveries_through_the_plaza_entry_points` — exercises the same delivery flow through the `plaza_guest!` ABI entry points.
  - `replayed_events_fold_once_and_bad_input_is_refused` — verifies bounded FIFO `event` id deduplication (`FOLDED_LIMIT = 32`) and malformed-input refusal.
  - `walls_ore_and_the_stockpile_constrain_moves` — checks board-edge, ore-cell, and stockpile movement/deposit constraints.
  - `snapshot_round_trips_and_restore_is_total` — verifies byte-identical snapshot round-tripping and total fallback restore on invalid snapshots.
  - `view_is_presentation_only` — confirms `view` renders the 32×6 screen without mutating domain state.
- **Scheduled CI coverage**: Tracked in [`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md) and covered by the daily `id` check workflow ([`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml), `08:41 UTC` / `workflow_dispatch`).
