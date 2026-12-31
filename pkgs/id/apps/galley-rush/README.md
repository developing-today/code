# Galley Rush

A deterministic two-cook hotseat game for the `id` world, browser WASM and
line-oriented host. Each round shows one kitchen ticket. Cook A and Cook B
lock a dish choice; the second lock resolves the single shared oven slot.
Matching the ticket scores a point. Any disagreement burns that one dish.
There is no timer, background tick, online seat assignment or hidden
information in this first slice.

## Play

Inputs are ASCII-trimmed before matching:

- Choose `0` (`soup`/`Soup`), `1` (`stew`/`Stew`), or `2` (`tart`/`Tart`) for the active cook.
- `tab`, `swap`, or `p` swaps the active cook until one of them locks a dish; then the other cook chooses. A cook can lock only once per round.
- Explicit cook claims are accepted as `a 0`, `a 1`, `a 2`, `a soup`/`A soup`, `a stew`/`A stew`, `a tart`/`A tart`, and the matching `b`/`B` forms.
- On touch, a primary pointer release click (`{"type":"pointer","event":"release","button":"primary","is_click":true,"x":0..2,"y":2}`) selects Soup (`0`), Stew (`1`), or Tart (`2`) for the active cook. Press, drag, secondary clicks, and off-row taps are ignored.
- At widths below 48 layout columns (`layout(model, width, height)`), the compact view keeps the ticket and all three recipe targets on short, stable rows for phone screens.
- The eight-round ticket sequence (`(seed + round - 1) % 3`) is derived from `seed % 1000000`. Six or more matched tickets saves the service at level 1 (`service_saved`); fewer yields `service_failed`. `next` after a win escalates the level (rush rounds start earlier; target 7/8 from level 3), after a loss it eases the level (floor 1).
- `r`, `R`, `reset`, or `RESET` restarts the shift with the same seed. Once service has started (or after `done`) a restart carries a 150+ pt charge — plus any hint spend — as debt subtracted from points for grading, so replaying a known seed or hint-then-reset is not free; an untouched shift resets free. Hints cost 25 then 75 pts, max two per shift. Junk/wrong-arity input is a loud `ERROR` with no gameplay change. Once `done` is true, `next` starts the next shift and other gameplay inputs are refused.
- The `roc-stdio` wrapper (`stdio/main.roc`) opens with `READY galley-rush round=1/8 cook=A`, accepts `records` or `state` (returns `Game.program.records`), `quit` or `exit` (returns `BYE galley-rush <records>`), and empty lines (re-renders `view`).

## Records, Wants, and Snapshots

- **`wants`**: Returns `"{}"` (pure; no host clock or capability requests).
- **`records`**: Emits JSON with `round`, `score`, `burnt`, `baked`, `active_cook` (`"A"` or `"B"`), `ticket` (`"Soup"`, `"Stew"`, or `"Tart"`), `done`, and `app_result` (`app_id: "galley-rush"`, `result_kind: "match"`, `players: ["Cook A", "Cook B"]`, `outcome` in `"in_progress" | "service_saved" | "service_failed"`, `summary`).
- **`snapshot` / `restore`**: Version-4 JSON save (`<= 512` UTF-8 bytes) containing `version` (`4`), `seed` (`0..=999999`), `round` (`1..=8`), `score`, `burnt`, `baked`, `claim_a`, `claim_b` (`9` when unlocked, `0..=2` when locked), `active` (`0` or `1`), `points`, `streak`, `best_streak`, `solo`, and bounded `level` (1..5), `debt` (<=1500), `hints` (<=2), `restarts`, `hint_round`. Legacy v1/v2/v3 saves restore with defaults. `restore` validates all counter and pending-claim invariants (including points + hint spend) and falls back to `init(0)` on invalid or oversized saves.

## Host ABI & Platform Contracts

Declared in [`app.toml`](app.toml) (`app.toml:22-23`) and verified against `game/Game.roc` and the host adapters (see [`roc-world/ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol), [`roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md), [`roc-stdio/README.md`](../../examples/roc-stdio/README.md), and [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)):

- **Manifest & Routing**: `id = "galley-rush"`, `name = "Galley Rush"`, `version = "0.1.0"`, `primary_genre = "arcade"`, `genres = ["arcade", "action"]`, `[program]` `kind = "roc-world"` (`source = "program/"`), `[interfaces.web]` `mode = "adapter"` (`route = "/galley-rush"`), `wasm_bundle = "web/galley-rush-web.wasm"`.
- **Supported Platforms**: `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh` (`default_surface = "text"`, `line_mode = true`). Hotseat only in this slice; it does not claim paired network seats.
- **Purity & Permissions**: `purity = "pure"`, `permissions = []`, matching `wants = |_model| "{}"` at `game/Game.roc:399` (33 inline `expect` tests).
- **Adapter Bindings**: `program/main.roc` (against [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc)) and `web/main.roc` (against [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc)) export `program = Game.program`; `stdio/main.roc` wraps `Game.program` in a custom line-oriented `program = { init, update, view }` against [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc), driven by [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig).

Build and test commands (from repository root):

```sh
nix develop ./pkgs/id --command roc check pkgs/id/apps/galley-rush/game/Game.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/galley-rush/game/main.roc
nix develop ./pkgs/id --command roc test pkgs/id/apps/galley-rush/game/main.roc
python3 pkgs/id/scripts/roc_app_census.py
nix develop ./pkgs/id --command bash -c 'cd pkgs/id/apps/galley-rush/program && ./build.sh'
nix develop ./pkgs/id --command bash -c 'cd pkgs/id/apps/galley-rush/web && ./build.sh'
nix develop ./pkgs/id --command bash -c 'cd pkgs/id/apps/galley-rush/stdio && ./build.sh'
```

Build and test the compiled hosts on Fleet; no generated WebAssembly binaries
are committed.

Second pass (lane UB): `solo` toggles a CPU cook who locks with you
(reads ticket names early, rush clues can fool it); `next` after service
starts a new shift instead of replaying identical tickets; `hint`
names the dish for 25 pts; goal/DANGER line tracks the 6-of-8 target;
invalid text input explains the choices. Snapshot v3 carries solo;
v1/v2 saves restore as two-cook.

Arcade-quarter pass (lane AAA): state-aware verbatim `Buttons:` rows (no unaffordable/spent `[Hint]`, no locked `[Swap]`/`[Solo]`), capped escalating hints, restart/hint debt surviving reset and snapshot restore, level escalation/ease on `next`, loss grade capped D/F (S needs 1450 effective pts), `records` shows only the clue in rush rounds, and loud zero-change `ERROR` for junk input. Snapshot v4; v1–v3 still restore.

## Scheduled Checks & Fleet Registry

Recurring CI verification covering the `galley-rush` Roc Plaza arcade app (`pkgs/id/apps/galley-rush`) is cataloged in the [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md) (manifest census via [`roc_app_census.py`](../../scripts/roc_app_census.py); patch-series handoff follows the [Patch-Series Exchange Contract](../../../../doc/living/patch-series-exchange.md)):

- [ID Roc Game Checks](../../../../.github/workflows/id-roc-game.yml) (`17 7 * * *` UTC daily)
- [ID Workspace Checks](../../../../.github/workflows/id-check.yml) (`41 8 * * *` UTC daily)

## Manifest Drift Audit

- **Audit Anchor:** `767c6aae9474` (`origin/main`)
- **Manifest (`app.toml`):** `id = "galley-rush"`, `name = "Galley Rush"`, `version = "0.1.0"`, `primary_genre = "arcade"`, `genres` = [`arcade`, `action`], `[program]` (`kind = "roc-world"`, `source = "program/"`), `[interfaces.web]` (`mode = "adapter"`, `route = "/galley-rush"`), `[platforms]` (all 8 standard targets, `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/galley-rush-web.wasm"`, `purity = "pure"`, `permissions = []`).
- **Source Verification:** `game/Game.roc` (862 lines) exports `program` (`L47`), declares `wants = |_model| "{}"` (`L398-399`), and defines 33 inline `expect` assertions (`L570-853`). Entrypoints `program/main.roc:L10` (`Game.program`), `web/main.roc:L10` (`Game.program`), and `stdio/main.roc:L10` (line-oriented `{ init, update, view }` wrapper over `Game.program`) match the manifest.
- **Drift Status:** No code-level manifest drift detected (static producer audit; `compiled_by_producer: false`).
