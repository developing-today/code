# Mirror Market

A street market has a row of stalls on each side. Every stall hangs a sign showing its ware, a letter, and which way the sign faces, `<` or `>`. **GOAL:** make your south row (`Yours`) match the `Mirror` row — the north row read right to left, with every sign turned around — within the trade limit (twice par plus two). Running out of trades loses the street; solving on the last trade still wins.

A trade mirrors a span of your stalls. The stalls in it swap ends, and every sign in it turns. Trading the same pair twice puts the display back, and picking the same stall for both ends turns just that one sign. Every trade ever made counts toward the limit and the score, including one taken back with Undo.

The view declares its controls verbatim, e.g. `Buttons: [Left] [Right] [Trade] [Hint] [Level] [Help]` at the start of a street, with `[Undo]`/`[Reset]` appearing once there is something to take back or retry and `[Hint]` disappearing once hints run out, `Buttons: [Next] [Reset] [Help]` after a win, and `Buttons: [Reset] [Help]` after a loss. Every label works exactly as typed, and the same commands drive the text box and Quake terminal: matching is case-insensitive and trimmed, with aliases `A`/`D` or `<`/`>` to move (wrapping), `X`/`Trade`/`Pick`/`Enter` to pick then mirror a span, `H`/`Hint`, `U`/`Undo`, `V`/`Level`, `R`/`Reset`, `N`/`Next`, and `G`/`Help`. Unknown commands answer `ERROR: Unknown command` and blocked ones (Next before a win, Level after the first trade or hint, Undo with nothing to undo, Hint with none left) answer a `NOTICE:` note, changing no game state. The `Match` line marks each stall that already matches with `ok`, stall numbers are shown, and a `DANGER` line warns when over par, out of hints, or down to two trades left, so nothing depends on colour.

**Hint** stages the span whose mirror leaves the most stalls matching (Trade then makes it, Undo lets go) for 50 points, deducted from the recorded score; re-asking for the span already staged is free, and hints run out (two on the Tutorial, three otherwise). Hint debt survives Reset, a loss, and a snapshot — peeking then resetting cannot shed it or refresh the allowance. **Level** before any trade or hint picks the difficulty. The Tutorial is a four-stall street, two trades from solved, in eight seed variants (seed 0 is the original street; ware rotation, facings, and the mixing spans turn with the seed, and no variant starts solved or one trade away). Normal has five stalls and Hard has six. Those are dealt from the seed: the north row is shuffled, and your row starts as its reflection, mixed by random trades. Par is the number of mixing trades, at least three on Normal and five on Hard, and a street that would end one trade from solved gets another. Because the mix is made of trades, every street can be solved within par, well inside the limit.

The recorded score is 500 for a solve plus 25 for every trade under twice the par, minus 50 per hint and 100 per reset, floored at 100; a loss scores 0. The live score is 100 per matching stall, minus 25 per trade over par, 50 per hint, and 100 per reset. A solve is graded S-F against par, hints, and resets (S needs no hints, no resets, and at most par trades; D/E/F are solves after 3-4/5-9/10+ resets, and a loss is F). **Reset** retries the same seed and difficulty as a new attempt — the attempt count is kept on the tape and across Level changes, so it cannot be cycled away. After a win, **Next** deals the next seed one level harder (capped at Hard) with a clean attempt count. Saves hold the seed, the level and every input as one canonical key, at most 600, and restore replays them; legacy `MM1` tapes restore unchanged, and carried hint debt rides the tape as `!` codes after the reset codes.

## Manifest and platforms

`app.toml` declares `id = "mirror-market"`, `version = "0.2.0"`, `primary_genre = "puzzle"`, `genres = ["puzzle", "logic"]`, `[program] kind = "roc-world"` (`source = "program/"`), and web adapter route `/mirror-market` (`mode = "adapter"`):

- **Supported platforms:** `roc-world` (`program/main.roc`), `roc-web-wasm` (`web/main.roc`, bundle `web/mirror-market-web.wasm`), `roc-stdio` (`stdio/main.roc`, where sending `records` prints the JSON `records` output), `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh`
- **Surface & execution:** `default_surface = "text"`, `line_mode = true`, `purity = "pure"`, `permissions = []` (`game/Game.roc` returns `wants = |_m| "{}"`)
- **Snapshots:** `MM1` tape format (`Tape.write` / `Tape.replay`, up to 600 inputs, falling back to `init(0)` on invalid input)

## Build and test

From the repository root (remote CI / Fleet runner inside `nix develop ./pkgs/id` is the supported verification path; `game/Game.roc` contains 60 inline `expect` checks):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/mirror-market/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/mirror-market/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/mirror-market/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/mirror-market/stdio/build.sh
```

All three `build.sh` scripts delegate to `pkgs/id/scripts/build-midway.sh`.

## Host ABI & Platform Contracts

`mirror-market` targets three Roc platform bindings sharing `game/Game.roc` (`app.toml` declares `kind = "roc-world"`, `source = "program/"`, `route = "/mirror-market"`, `wasm_bundle = "web/mirror-market-web.wasm"`, `default_surface = "text"`, `line_mode = true`, `purity = "pure"`, and `permissions = []`):

- **Server / multi-surface host (`program/main.roc` -> `Game.program` at `game/Game.roc:56`)**: binds [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc) and implements the `roc-world` host ABI documented in [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md) for `roc-world`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh`.
- **Browser WebAssembly (`web/main.roc` -> `Game.program` at `game/Game.roc:56`)**: binds [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc) and implements the `roc-web-wasm` browser ABI documented in [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md) (`mode = "adapter"`).
- **Line-oriented stdio (`stdio/main.roc` -> `Inspect.stdio(Game.program)` via [`id-midway-kit`](../../packages/id-midway-kit/package.roc))**: binds [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc) targeting the native `x64musl` 3-callback `roc-stdio` host (`roc_init`, `roc_update`, `roc_view`; see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md) and [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)), backed by the same `game/Game.roc` state machine (plus the `records` inspection command).
- **Host subscriptions & capability requests**: `game/Game.roc:372-373` defines `wants = |_m| "{}"` (no host subscriptions or outbound requests), matching `purity = "pure"` and `permissions = []` in `app.toml` under the [WANTS protocol](../../crates/id-caps/WANTS_PROTOCOL.md).

## Scheduled Checks & Fleet Registry

Recurring CI verification covering the `mirror-market` Roc Plaza puzzle app (`pkgs/id/apps/mirror-market`) is cataloged in the [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md):

- [ID Roc Game Checks](../../../../.github/workflows/id-roc-game.yml) (`17 7 * * *` UTC daily)
- [ID Workspace Checks](../../../../.github/workflows/id-check.yml) (`41 8 * * *` UTC daily)

## Manifest Drift & Census Verification

- **Manifest & source alignment:** Audited line-by-line against [`app.toml`](app.toml) (`id = "mirror-market"`, `name = "Mirror Market"`, `version = "0.2.0"`, `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/mirror-market-web.wasm"`, `purity = "pure"`, `permissions = []`), `game/Game.roc` (`program` at `game/Game.roc:46-56`, `wants = |_m| "{}"` at `L372-373`, `layout` at `L504-505`, `records` at `L507-508`, `snapshot` at `L533-534`, `restore` at `L536-537`, and 60 inline `expect` checks), and `program/` / `web/` / `stdio/` midway build wrappers (`pkgs/id/scripts/build-midway.sh`).
- **Census & exchange contract:** Verify with `python3 pkgs/id/scripts/roc_app_census.py` (see [`roc_app_census.py`](../../scripts/roc_app_census.py)) inside `nix develop ./pkgs/id`; patch-series coordination follows [Patch-Series Exchange Contract](../../../../doc/living/patch-series-exchange.md).
