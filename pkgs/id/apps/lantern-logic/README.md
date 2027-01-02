# Lantern Logic

Some squares of the grid hide a lantern switch. Light a lantern on every switch and nowhere else.

- The number beside each row and under each column says how many switches it holds.
- No two switches touch, not even corner to corner.
- Windows, shown in brackets, never hold a switch. Each shows how many of its eight neighbours do.

W, A, S and D move the cursor. X lights or clears a lantern, and Z puts or clears a dot to note that a square is dark. A row, a column or a window with too many lanterns is marked with `!`, and two touching lanterns are called out at once.

V before play picks the level. The Tutorial is one fixed 5 by 5 grid with four switches and two windows, and it has exactly one solution. Normal is 6 by 6 with six switches, and Hard is 7 by 7 with seven. Those two are dealt from the seed: the switches go down first, then windows open one at a time on random dark squares until a solver finds exactly one solution.

You have three lantern presses per switch (12 on the Tutorial, 18 on Normal, 21 on Hard); spending them all without a solve loses the puzzle, and the view warns when three or fewer remain. A solve scores 500, plus 25 for every lantern press under twice the switch count, minus 100 per hint. The live score is 50 per lantern standing, capped at the switch count. Saves hold the seed, the level and every input, at most 900, and restore replays them; a save whose hint/press/undo debt outruns its tape carries an additive `;hints,presses,undos` suffix, clamped to reachable counts on restore, and an unrecognised save starts a fresh puzzle with a notice.

## Manifest and platforms

`app.toml` declares `id = "lantern-logic"`, `version = "0.1.0"`, `primary_genre = "puzzle"`, `genres = ["puzzle", "logic"]`, `[program] kind = "roc-world"` (`source = "program/"`), and `[interfaces.web]` `mode = "adapter"`, `route = "/lantern-logic"`.

- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface and input:** `default_surface = "text"`, `line_mode = true`
- **Web bundle:** `web/lantern-logic-web.wasm`
- **Purity and permissions:** `purity = "pure"`, `permissions = []` (`game/Game.roc:419-420` returns `wants = |_m| "{}"`; see [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md))

## Build and test

From the repository root (inside `nix develop ./pkgs/id` on a Fleet runner):

```sh
roc test pkgs/id/apps/lantern-logic/game/main.roc
bash pkgs/id/apps/lantern-logic/program/build.sh
bash pkgs/id/apps/lantern-logic/web/build.sh
bash pkgs/id/apps/lantern-logic/stdio/build.sh
```

All three `build.sh` scripts delegate to `pkgs/id/scripts/build-midway.sh`. `game/Game.roc` contains 34 `expect` checks.

The view declares a state-aware `Buttons:` row (for example `Buttons: [^] [<] [down] [>] [lantern] [dot] [level] [hint] [help]` before play, `[next] [undo] [reset] [help]` after a solve, `[reset] [next] [help]` after a loss) listing only commands that work right now; every label works typed exactly as shown, in any case, bracketed or not, with aliases (`up`/`north`, `light`/`toggle`/`enter`, `clue`, `back`, `restart`, `continue`, a leading `/`). Extra words and unknown commands are refused with a `NOTICE:` and change nothing, as are moves off the edge, marking a window, changing level after play starts, and `next` before the puzzle ends. `help` restates the rules in game.

`hint` jumps the cursor to the first switch still dark (or to a lantern that should not stand), at most 3 per puzzle at 100 points each; the count survives `undo` and `reset`, so neither refunds a hint. `undo` replays the tape minus its last input (at most 10, and it reopens a won game but never a lost one), and it never refunds presses or hints, so the score always reflects every press ever made on the seed. `reset` retries the same seed and level with that debt kept. `next` after a solve deals the following seed one level harder (Hard stays Hard); after a loss it deals the following seed one level easier. The header shows a `GOAL:` line, a `DANGER:` line near the press limit, and a grade (S/A/B/C, or F on a loss) when the puzzle ends.

## Host ABI & Platform Contracts

- **World (`program/main.roc`)**: binds
  [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc)
  (`Game.program`) targeting the Wasm32 8-callback Plaza ABI v1 (`plaza_*`, v1)
  specified in [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md).
- **Web (`web/main.roc`)**: binds
  [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc)
  (`Game.program`) targeting the Web Wasm ABI v1 (`web_*`, v1) specified in
  [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md).
- **Stdio (`stdio/main.roc`)**: binds
  [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc)
  (`Inspect.stdio(Game.program)` via `id-midway-kit`) targeting the native `x64musl` / `arm64musl` 3-callback stdio platform
  (`roc_init`, `roc_update`, `roc_view`), driven by
  [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)
  (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).

## Manifest Drift Audit

- **Audit timestamp:** `2027-01-01T16:54:45Z` (`2027-01-01T10:54:45-06:00`)
- **Base commit:** `0926a7254c4cee3b539667636d8691be7a474d4f`
- **Executor model:** `Gemini` (runtime exposes only the generic model name `Gemini`)
- **Selection seed:** `Gemini|2027-01-01T16:54:45Z|2027-01-01T10:54:45-06:00`
- **Manifest status:** 0 code/manifest drift across `app.toml`, `game/Game.roc`, and this `README.md`.
- **Verified manifest fields:** `id = "lantern-logic"`, `version = "0.1.0"`, `primary_genre = "puzzle"`, `genres = ["puzzle", "logic"]`, `[program]` `kind = "roc-world"` (`source = "program/"`), `[interfaces.web]` `mode = "adapter"` (`route = "/lantern-logic"`), `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/lantern-logic-web.wasm"`, `purity = "pure"`, `permissions = []`.
- **Static source verification:** 34 inline `expect` declarations in `game/Game.roc`; `wants` at lines `420` matches `wants = |_m| "{}"`. Not compiled by producer (`compiled_by_producer: false`).
