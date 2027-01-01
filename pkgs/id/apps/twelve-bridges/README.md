# Twelve Bridges

A crossing duel. Play hotseat (both players share one screen) or type `cpu` before the first crossing for solo play against the CPU, which plays B and replies inside your keypress. Solo cannot be toggled mid-game, so a losing side can never be handed to (or taken from) the CPU.

Nine islands sit in a three by three grid, joined by twelve bridges painted red (`r`), gold (`g`) or teal (`t`). Player A starts top left and player B bottom right.

- Each turn the mover draws a colour card from a shared, seeded deck of twelve.
- The mover must cross a bridge of the drawn colour when one leads from their island. With none, any bridge will do.
- Nobody may cross onto the rival's island.
- The crossed bridge burns behind the mover.

Before each draw the mover is checked. A player with no bridge left to cross is trapped and loses at once, before the next card is drawn. Every crossing burns a bridge, so a game lasts at most twelve crossings.

The view's `Buttons:` row lists only the commands valid right now, verbatim as typed in the text box or terminal: `a`/`d` pick among the bridges that may be crossed (shown in brackets on the map), `x` crosses the picked bridge, `cpu` toggles solo before the first crossing or after a game, `next` deals the next seed after a game, and `reset` forfeits. Arrow keys and a few aliases (`left`, `right`, `cross`, `solo`, `n`, `c`) also work. Crossing the drawn colour scores 100 and a wild crossing 50; trapping your rival adds a win bonus of 300 plus 50 per level of A-win streak carried into the game, and the winner is graded S/A/B/C on their total. `next` after an A win raises the streak (capped at 9), a B win breaks it, and `reset` — available only once a crossing is on the tape — drops the streak and jumps to a fresh seed instead of replaying a memorised deck. Seeds span 9000 values. Saves use `TB3` (four-digit seed, cursor, CPU flag, streak, one letter per crossed bridge; legacy `TB2` and `TB1` saves still restore) and restore replays and checks every crossing, including that every B crossing in a CPU game is the move the CPU itself would have made.

## Manifest, capabilities, and protocol

Declared in `app.toml` (`id = "twelve-bridges"`, `name = "Twelve Bridges"`, `version = "0.1.0"`, `primary_genre = "board"`, `genres = ["board", "strategy"]`, `[program] kind = "roc-world"`, `source = "program/"`) and implemented in `game/Game.roc` (41 inline `expect` checks):

- **Web route:** `/twelve-bridges` (`[interfaces.web]` `mode = "adapter"`, `wasm_bundle = "web/twelve-bridges-web.wasm"`).
- **Platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh` (`default_surface = "text"`, `line_mode = true`).
- **Purity & capabilities:** `purity = "pure"`, `permissions = []`; `wants` always returns `{}`.
- **Additional commands:** `reset` forfeits the streak and jumps to a fresh seed (only once a crossing is on the tape); host events (`pid == 0`) and unknown or currently-invalid commands are ignored without mutating state. In `stdio` mode (`stdio/main.roc`), entering `records` prints the JSON records snapshot until the next input.
- **Records & snapshots:** `records` emits `turns`, `draws`, `bridges`, `score_a`, `score_b`, `streak`, `grade`, `cpu`, and `app_result` (`app_id: "twelve-bridges"`, `result_kind: "match"`, `players: ["A", "B"]`, `outcome`, `summary`). Snapshots use the `TB3<seed+1000><cursor><cpu><streak><tape>` format (one bridge letter `a`–`l` per crossing; legacy `TB2<seed+10><cursor><cpu><tape>` and `TB1<seed+10><cursor><tape>` accepted) and fall back to `init(0)` on any illegal or tampered tape, including a CPU tape whose B crossings are not the CPU's own moves.

## Build and test

From the repository root inside the pinned `pkgs/id` Nix development shell:

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/twelve-bridges/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/twelve-bridges/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/twelve-bridges/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/twelve-bridges/stdio/build.sh
```

## Host ABI & Platform Contracts

- **`roc-world` ABI ([`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md), [`platform.roc`](../../examples/roc-world/platform.roc)):** `program/main.roc` (`line 10`) exposes `Game.program` (`game/Game.roc:30-40`; `[program] kind = "roc-world"`, `source = "program/"`).
- **`roc-web-wasm` ABI ([`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md), [`platform.roc`](../../examples/roc-web-wasm/platform.roc)):** `web/main.roc` (`line 17`) exposes `Game.program` (`wasm_bundle = "web/twelve-bridges-web.wasm"`, web adapter route `/twelve-bridges`).
- **`roc-stdio` target ([`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md), [`platform.roc`](../../examples/roc-stdio/platform.roc), [`stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)):** `stdio/main.roc` (`line 12`) exposes `Inspect.stdio(Game.program)` via [`id-midway-kit/package.roc`](../../packages/id-midway-kit/package.roc) (`default_surface = "text"`, `line_mode = true`).
- **Capability & purity contract:** `app.toml` declares `purity = "pure"` and `permissions = []`, matching `wants = |_m| "{}"` at `game/Game.roc:270-271` under [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) (zero runtime ABI drift).
