# Pipe Puzzle

Turn pipe tiles on a 7 by 5 grid so water from the source (the `>` on the left edge) reaches the drain (the `>` on the right edge). Each seed first lays a route of straights and corners from source to drain, then fills the other squares and turns every tile at random, so every grid can be solved by rotation alone. The view never shows the seed or the route.

WASD moves the cursor `[ ]`. X turns the tile under it a quarter turn clockwise. Crosses never need turning, and a square the water has filled is locked. The water front is shown as `( )`. U undoes the last turned tile (wherever the cursor has wandered) for 5 points. G buys a hint — the first mis-set route tile and the sides it must open — at most three per run at 50 points each; buying one starts the clock and locks the level, so the free DANGER warning (which only names the leaking square) is the only unpaid lookahead.

Your first real move (cursor, turn, undo, pour or hint; rejected inputs and Help do not start it) starts the clock. The water waits eight beats, then enters one square every four beats on Easy, three on Normal or two on Hard. V before play picks the level. F pours one square at once. Water that meets a closed side, a filled square, or the grid edge anywhere but the drain ends the run. Only real inputs and beats count toward the 600-input timeout: junk and other rejected inputs are taped for exact restore but cannot time a run out or pad a snapshot past its restore bound.

Each filled square earns 10 points; reaching the drain adds 200 plus 5 for every square poured early, minus 50 per hint and 5 per undo. The total scales with level (Easy half, Normal full, Hard three halves), so farming Easy pays less. Reset and `R` (rematch) replay the same puzzle and level, but each retry of a started or finished run divides the score (first rematch half, then a third, and so on), so a memorised route cannot be farmed at full value; resetting a pristine board is free, and resetting a fresh rematch changes nothing rather than clearing the discount. After a run ends, `N` jumps the seed by 37 (coprime to the 90 seeds, so it still cycles every puzzle but never walks +1 through a memorised sequence), raises the level after a win (capped at Hard) and eases it after a loss (floored at Easy). Grades run S (clean, unhinted, mostly poured first-try win on Normal or Hard), A–D for other wins as hints/retries accumulate, and D–F for losses by squares filled.

Saves use legacy `PP1` tapes (`Tape.write` / `Tape.replay` over 90 seeds, 3 levels, and a 1200-code replay bound: at most 600 real inputs plus at most 600 taped rejected-input/help markers and retry codes; malformed saves fall back to `init(0)`). Old tapes replay unchanged — they carry no hint (`g`) or retry (`y`) codes, and their undo was taped as `xxx`, which still counter-turns. A hand-written tape can only replay moves a player could have made, at the score and grade those moves earn; any tape that does not re-snapshot identically is rejected. In the terminal, enter `tick` (or `.`) for one beat.

## Platforms and build

`app.toml` (`id = "pipe-puzzle"`, `name = "Pipe Puzzle"`, `version = "0.1.0"`, `primary_genre = "puzzle"`, `genres = ["puzzle", "logic"]`, `[program]` `kind = "roc-world"` / `source = "program/"`, `[interfaces.web]` `mode = "adapter"` / `route = "/pipe-puzzle"`) declares `roc-world`, `roc-web-wasm`, and `roc-stdio` with `default_surface = "text"`, `line_mode = true`, `purity = "impure"`, `permissions = ["time.tick"]`, and `wasm_bundle = "web/pipe-puzzle-web.wasm"`. In `game/Game.roc`, `Game.program` exports `init`, `update`, `view`, `layout`, `records` (`Record.completion` with `filled`, `pours`, `beats`, `hints`, `undos`, and `attempts` fields), `wants`, `snapshot`, and `restore`. `wants` delegates to `RocCap.beat_subscription(started(m) and m.phase == "in_progress", 500)` (`time.tick:500` once a real move starts the run, excluding rejected inputs and Help) and `game/Game.roc` defines 46 `expect` checks.

From the repository root using the `pkgs/id` Nix development shell:

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/pipe-puzzle/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/pipe-puzzle/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/pipe-puzzle/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/pipe-puzzle/stdio/build.sh
```

Click/tap a tile to rotate it (the cursor walks there). The verbatim, state-aware button row under the board is `Buttons: [Up] [Left] [Down] [Right] [Rotate] [Undo] [Pour] [Hint] [Level] [Reset]` before play starts, `Buttons: [Up] [Left] [Down] [Right] [Rotate] [Undo] [Pour] [Hint] [Reset] [Help]` during play, and `Buttons: [Next] [Rematch] [Help]` after a win or loss; every label works as a click at its exact span and as typed text. WASD/arrow keys, `X`/`U`/`F`/`G`/`V`/`R`/`N`/`H`, and case-insensitive word aliases (`rotate`, `undo`, `pour`, `hint`, `level`, `rematch`, `next`, `help`, `reset`) also work as text input.

## Host ABI & Platform Contracts

- **Host & capability specs:** Conforms to the [`roc-world` ABI](../../examples/roc-world/ABI.md) ([capability protocol](../../examples/roc-world/ABI.md#capability-protocol)), the [`roc-web-wasm` ABI](../../examples/roc-web-wasm/ABI.md) ([capability protocol](../../examples/roc-web-wasm/ABI.md#capability-protocol)), [`roc-stdio/README.md`](../../examples/roc-stdio/README.md) (driven by [`stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)), and the [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) capability contract.
- **Adapter entrypoints:** `program/main.roc` (`../../../examples/roc-world/platform.roc`) and `web/main.roc` (`../../../examples/roc-web-wasm/platform.roc`) expose `Game.program` (`game/Game.roc:55-65`); `stdio/main.roc` (`../../../examples/roc-stdio/platform.roc`) wraps `Game.program` with `Inspect.stdio(Game.program)` from `id-midway-kit`.
- **Capability declarations:** [`app.toml`](app.toml) lines 22–23 declare `purity = "impure"` and `permissions = ["time.tick"]`, matching `game/Game.roc:564-565` (`wants = |m| RocCap.beat_subscription(started(m) and m.phase == "in_progress", 500)`, exercised by the inline `wants` `expect` block at `game/Game.roc:776-781` with the `wants` assertion on line 780; 46 inline `expect` checks total).
- **Build wrapper contract:** `program/build.sh`, `web/build.sh`, and `stdio/build.sh` enforce a zero-argument interface (exiting with status `2` on unexpected arguments) and delegate to [`../../scripts/build-midway.sh`](../../scripts/build-midway.sh).

## Manifest Drift Audit

- **Audited at:** `b0d0a6e4e58ab03e6ba151d0f337c8207fb5d276` (`2027-01-01T13:18:38Z` / `2027-01-01T07:18:38-06:00`, model `Gemini`)
- **Manifest check:** `app.toml` matches `game/Game.roc` (`wants` at lines 564–565 calling `RocCap.beat_subscription`, `purity = "impure"`, `permissions = ["time.tick"]`).
- **Doc fixes:** Updated stale inline `expect` count (`45` -> `46`) in both references.
