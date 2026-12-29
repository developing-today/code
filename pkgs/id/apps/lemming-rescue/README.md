# Lemming Rescue

Ten lemmings drop from the hatch (`H`), one every four beats, and march forward. They step up a single block, turn around at a taller wall or a blocker, and fall when the ground runs out. A fall of more than four cells kills a lemming unless it holds a floater, water (`~`) drowns it, and the exit (`E`) saves it. The board always carries a `GOAL:` line (quota, how many still to save, how many more can be lost) and a `DANGER:` line (the worst thing about to happen, or that there is none).

Play is driven by the state-aware button row under the board, whose labels are typed commands verbatim — `Buttons: [start] [level] [reset]` before the hatch opens, then `Buttons: [left] [right] [block] [build] [dig] [float] [wait] [giveup] [reset]` (with `[finish]` added once the quota is home), and `Buttons: [next] [rematch] [level] [reset]` when the run ends. Single keys and bare words are aliases for the same commands (`x` start, `v` level, `a`/`d` pick the previous/next lemming still on the field — the picked one shows as `@` — `b` block/release, `u` build, `g` dig, `f` float, `w` wait one beat, `q` give up, `n` next, `r` rematch), so button-only, text-box and terminal play all drive the same game. `[block]` turns the picked walker into a blocker that sends the others back, and pressing it again releases the blocker for free; `[build]` lays four bricks ahead of the picked walker where a gap waits below; `[dig]` clears diggable blocks (`#`) straight down until it reaches air or steel (`=`); `[float]` gives any lemming a floater. Every refused input — before the hatch opens, during the run and after it ends, empty and unknown commands included — says why and spends no skill budget.

Difficulty sets the quota and the per-skill budget: Easy saves 5 of 10 with three of each skill, Normal 7 with two, Hard 9 with two. `[level]` before play (or after a run) cycles the difficulty; `[reset]` restarts keeping the seed, difficulty and stage, and `[rematch]` retries the same setup after a run. The run's seed picks one of three levels, and every beat moves the lemmings in the order they came out, so the same inputs always replay the same run. `[next]` after a run moves to the next seed: a win steps the difficulty up, and a win on Hard steps the stage up instead, shortening the clock from 300 beats by 30 per stage (120 at the last stage); a loss keeps its difficulty and stage. A run also ends the moment the quota is out of reach, `[finish]` banks a win as soon as the quota is home instead of waiting for the rest, and `[giveup]` loses on the spot.

Each lemming home is worth 100 points. A win adds 20 for every unused skill, a point for every beat left on the stage clock, 100 for each difficulty step above Easy and 50 for each stage past the first; a win banked by filling the 1000-input tape forfeits the time bonus. The end-of-run grade runs S to F: ten home is S, a win with two to spare over the quota (or nine home) is A, any other win B, a loss within two of the quota C, three or more home D, otherwise F. Beats run every 250 ms once the hatch opens; in the terminal, `[wait]` (or `tick`) advances one beat by hand. Saves replay at most 1000 inputs, beats and refusals included, and a stage past the first rides on the save as an additive suffix, so earlier saves still restore exactly.

## Platforms and build

Declared in `app.toml` (`id = "lemming-rescue"`, `name = "Lemming Rescue"`, `version = "0.1.0"`, `primary_genre = "puzzle"`, `genres = ["puzzle", "strategy"]`, `[program] kind = "roc-world"` with `source = "program/"`, `[interfaces.web] mode = "adapter"` at route `/lemming-rescue`):

- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`
- **Surface & bundle:** `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/lemming-rescue-web.wasm"`
- **Purity & permissions:** `purity = "impure"`, `permissions = ["time.tick"]`
- **Host capability subscription (`wants`):** `game/Game.roc` exports the 8-field `program` record (`init`, `update`, `view`, `layout`, `records`, `wants`, `snapshot`, `restore`) and calls `RocCap.beat_subscription(m.started and m.phase == "in_progress", 250)`, subscribing to `time.tick:250` once the hatch opens while `m.phase == "in_progress"`.
- **Living specifications:** conforms to the [`roc-world` ABI](../../examples/roc-world/ABI.md) and [WANTS protocol](../../crates/id-caps/WANTS_PROTOCOL.md) (`time.tick:250` subscription matching `purity = "impure"` and `permissions = ["time.tick"]`); `program/build.sh`, `web/build.sh`, and `stdio/build.sh` delegate to `pkgs/id/scripts/build-midway.sh`.
- **Inline tests:** `game/Game.roc` includes 49 inline `expect` tests.

From the repository root (remote CI is the supported verification path):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/lemming-rescue/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/lemming-rescue/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/lemming-rescue/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/lemming-rescue/stdio/build.sh
```

## Host ABI & Platform Contracts

`lemming-rescue` targets three Roc platform bindings (`program/main.roc`, `web/main.roc`, `stdio/main.roc`) declared in `app.toml` (`supported = ["roc-world", "roc-web-wasm", "roc-stdio"]`, `default_surface = "text"`, `line_mode = true`, `[interfaces.web] mode = "adapter"`, `route = "/lemming-rescue"`, `wasm_bundle = "web/lemming-rescue-web.wasm"`):

- **`roc-world`** (`program/main.roc` -> `Game.program`): Implements the [`roc-world` Host ABI](../../examples/roc-world/ABI.md) for wasm32 host execution (`program/lemming-rescue.wasm`).
- **`roc-web-wasm`** (`web/main.roc` -> `Game.program`): Implements the [`roc-web-wasm` Host ABI](../../examples/roc-web-wasm/ABI.md) for browser WASM adapter delivery at `/lemming-rescue`.
- [**`roc-stdio`**](../../examples/roc-stdio/README.md) (`stdio/main.roc` -> `Inspect.stdio(Game.program)` via `id-midway-kit`): Bridges the shared `Game.program` contract (`game/Game.roc:60`) to the native `x64musl` line-mode stdio CLI (`stdio/lemming-rescue-stdio`).

### Capabilities & Wants Contract

- **Manifest declaration (`app.toml`)**: `purity = "impure"`, `permissions = ["time.tick"]`.
- **Runtime `wants` (`game/Game.roc:598-599`)**: `wants = |m| RocCap.beat_subscription(m.started and m.phase == "in_progress", 250)` (verified by the inline `expect` at `game/Game.roc:882`) subscribes to `time.tick:250` only while active under the [WANTS protocol](../../crates/id-caps/WANTS_PROTOCOL.md).
- **Audit status**: Impure manifest declaration, `["time.tick"]` permission, and `beat_subscription` `wants` contract match across `app.toml` and Roc bindings with zero runtime ABI drift observed.
