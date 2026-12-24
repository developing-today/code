# Ice Crown

Slide across the lake in one of eight directions. Parentheses mark your skater, and brackets show the last open square before the shore, a hole or another skater. A slide continues all the way to that square. Every tile you leave collapses into water (`#`), so you cannot return along the same route.

A trapped player is skipped. When none of the other three can move, the last player to slide wins even if the landing traps everyone. Every tile crossed earns one point and the winner earns another 50.

Easy follows a seeded route. Normal looks for landing squares with plenty of exits. Hard also weighs how many replies it leaves each rival and recognizes a winning slide into a dead end.

## Controls

Inputs are matched as exact lowercase strings (calls with `pid == 0` are ignored):

- Before the first move (`turns == 0`), `u` cycles the number of humans from `1` through `4` (humans take A first, then B, C, and D) and `v` cycles the computer level (`1` Easy, `2` Normal, `3` Hard).
- On a human turn: `a`/`d` cycle legal moves, `x` plays the selected move, and `b` lets the computer play this human turn.
- On a computer turn: `c` advances the computer move (all other gameplay keys are ignored).
- `reset` starts over with the original seed (`seed % 100`). Once the match ends, all other inputs are ignored until `reset`.
- `records` (`roc-stdio` wrapper only, `stdio/main.roc`) displays `Game.program.records` JSON instead of the board view.

## Records, Wants, and Snapshots

- **`wants`**: Returns `{"v":1,"subscribe":[],"requests":[]}` (pure; no host clock or capability requests).
- **`records`**: Emits JSON with `p1`, `p2`, `p3`, `p4`, `score` (P1 score), `turns`, `humans`, `difficulty` (`1..3`), `seat` (`1..4`), `cpu` (`true`/`false`), and `app_result` (`app_id: "ice-crown"`, `result_kind: "match"`, `players: ["p1", "p2", "p3", "p4"]`, `score`, `outcome` in `"in_progress" | "draw" | "p1" | "p2" | "p3" | "p4"`, `summary`).
- **`snapshot` / `restore`**: Encodes `I1<seed:2><humans:2><difficulty:2><cursor:2><move_idx:2>*` (`10..=100` bytes, even length, `seed` `00..=99`, `humans` `01..=04`, `difficulty` `01..=03`). `restore` replays the ordered legal move indices, enforces cursor bounds (`0` on CPU or finished turns), and checks canonical equality with `snapshot`; invalid data restarts at `init(0)`.

## Platforms, Build, and Tests

Declared in `app.toml`:

- **App ID / Route**: `ice-crown` (`version = "0.1.0"`, web adapter route `/ice-crown`, `wasm_bundle = "web/ice-crown-web.wasm"`).
- **Platforms**: `["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]` (`default_surface = "text"`, `line_mode = true`, `layout` delegates directly to `view`).
- **Purity & Permissions**: `purity = "pure"`, `permissions = []`.

Build and verification commands (from `pkgs/id/`):

- `roc test apps/ice-crown/game/main.roc` — runs the 7 inline `expect` tests in `game/Game.roc`.
- `apps/ice-crown/program/build.sh` — builds the `roc-world` target.
- `apps/ice-crown/web/build.sh` — builds `web/ice-crown-web.wasm`.
- `apps/ice-crown/stdio/build.sh` — builds the `roc-stdio` binary.
