# Ice Crown

Slide across the lake in one of eight directions. Parentheses mark your skater, and brackets show the last open square before the shore, a hole or another skater. A slide continues all the way to that square. Every tile you leave collapses into water (`#`), so you cannot return along the same route.

A trapped player is skipped. When none of the other three can move, the last player to slide wins even if the landing traps everyone. Every tile crossed earns one point and the winner earns another 50.

Easy follows a seeded route. Normal looks for landing squares with plenty of exits. Hard also weighs how many replies it leaves each rival and recognizes a winning slide into a dead end.

## Controls

The view declares its buttons (`Buttons: [Left] [Right] [Play] [Hint] …`, varying by phase); button labels, typed words and single keys all drive the same commands. Input is case-insensitive and ignores brackets/spaces, so `[PLAY]`, `Play` and `play` match (calls with `pid == 0` are ignored). Unknown or out-of-phase commands answer with a notice line instead of failing silently. The selected slide is previewed with its tile gain and exits after, a `DANGER:` line when it strands you, and a `CROWN SLIDE:` line when it traps every rival.

- Before the first move, `Humans`/`u` cycles humans `1`–`4` (humans take A first, then B, C, D) and `Level`/`v` cycles the computer level (`1` Easy, `2` Normal, `3` Hard). Both lock once play starts.
- On a human turn: `Left`/`Right` (`a`/`d`) choose a slide, `Play` (`x`/Enter/Space) slides it, `Hint` (`h`/`?`) selects the strongest slide and explains it, `Auto` (`b`) plays that slide, and a compass word (`east`, `NW`, `south-west`, …) slides that way at once — a blocked direction replies with the open ones.
- On a computer turn: `CPU` (`c`/`f`/Enter) runs every CPU seat until a human is to play or the match ends.
- `Undo` (`z`) rewinds to the last human decision (dropping one CPU turn would just replay it identically), including taking back a finish.
- `Reset` restarts the same seed keeping the humans/level setup. After a finish, `Next` starts a rematch on the next seed with the level stepped up toward Hard.
- `records` (`roc-stdio` wrapper only, `stdio/main.roc`) displays `Game.program.records` JSON instead of the board view.

## Records, Wants, and Snapshots

- **`wants`**: Returns `{"v":1,"subscribe":[],"requests":[]}` (pure; no host clock or capability requests).
- **`records`**: Emits JSON with `p1`, `p2`, `p3`, `p4`, `score` (P1 score), `turns`, `humans`, `difficulty` (`1..3`), `seat` (`1..4`), `cpu` (`true`/`false`), and `app_result` (`app_id: "ice-crown"`, `result_kind: "match"`, `players: ["p1", "p2", "p3", "p4"]`, `score`, `outcome` in `"in_progress" | "draw" | "p1" | "p2" | "p3" | "p4"`, `summary`).
- **`snapshot` / `restore`**: Encodes `I1<seed:2><humans:2><difficulty:2><cursor:2><move_idx:2>*` (`10..=100` bytes, even length, `seed` `00..=99`, `humans` `01..=04`, `difficulty` `01..=03`). `restore` replays the ordered legal move indices, enforces cursor bounds (`0` on CPU or finished turns), and checks canonical equality with `snapshot`; invalid data restarts at `init(0)`. The transient `notice` feedback line is not encoded; restoring a match drops it.

## Platforms, Build, and Tests

Declared in `app.toml`:

- **App ID / Route**: `ice-crown` (`version = "0.1.0"`, web adapter route `/ice-crown`, `wasm_bundle = "web/ice-crown-web.wasm"`).
- **Platforms**: `["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]` (`default_surface = "text"`, `line_mode = true`, `layout` delegates directly to `view`).
- **Purity & Permissions**: `purity = "pure"`, `permissions = []`.

Build and verification commands (from `pkgs/id/`):

- `roc test apps/ice-crown/game/main.roc` — runs the 11 inline `expect` tests in `game/Game.roc`.
- `apps/ice-crown/program/build.sh` — builds the `roc-world` target.
- `apps/ice-crown/web/build.sh` — builds `web/ice-crown-web.wasm`.
- `apps/ice-crown/stdio/build.sh` — builds the `roc-stdio` binary.
