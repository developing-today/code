# Citadel Race

March a pawn from its home edge to the opposite edge. A moves up, B right, C down and D left. The pawn in parentheses will move to the bracketed square. Step straight into a free square or take a rival pawn diagonally forward. Blocked armies pass. A complete round with no possible move ends the match on points: the unique score leader wins, a tied lead is a draw.

Reach the opposite edge first or capture the last rival to win. Each surviving pawn scores its rank from one to seven and the winner earns 50 extra points. Easy varies moves with the seed and turn. Normal prioritizes captures and advanced runners. Hard checks every rival's next move for danger and spots a final capture. Master, reached by winning a solo match on Hard, also prizes capturing an advanced runner over a pawn near its home edge. The seed breaks computer ties at every level, so a new seed is a new match even at the same level.

Each pawn advances at most five times before a winning step. Twelve pawns therefore need at most 61 moves.

The view states the goal, the score formula and each army's steps to its gate, and escalates through HEAT 1/4 OPENING, 2/4 CLASH, 3/4 GATE RUSH and 4/4 SUDDEN GATE as moves pile up. A loud alert line reports the last capture or advance, warns `DANGER` when a rival is one step from its gate, the selected move can be captured (or lets a rival finish), or your army is eliminated, and calls `GATE OPEN` when the side to move can win this turn. A finished match shows a grade from S to F: a clean, fast win earns S, and assistance debt (below) drags the grade down; a close loss still earns D. A solo win raises the computer level on the next match (Easy, Normal, Hard, then Master); a solo loss eases it one step so the retry is winnable; a draw or hot-seat match keeps it.

## Assistance and debt

Help is never free. A hint costs 5 debt and is capped at three per match; asking again in the same position re-selects the move already paid for at no extra charge. Undo (back to the last human decision) costs 5 debt, is capped at three per match, never refunds a hint or auto, and cannot resurrect a finished match. Auto, letting the computer play a human turn, costs 8 debt every time, so auto-playing a whole match still finishes it but grades F. Abandoning a live run with `reset` is recorded and costs 10 more debt. Debt lowers only the final grade, never the board score that decides a points pass. Debt and the hint/undo caps survive `reset` and undo, so a hinted or abandoned run cannot be replayed clean; `next` after a finished match starts debt-free at the adjusted level. The view never reveals what a hint would pick before it is bought.

## Controls

Four seats share a board. Before the first move, U cycles the number of humans from one through four. Humans take A first, then B, C and D. V cycles the computer level through Easy, Normal, Hard and Master. A/D (or arrows, or `<`/`>`) cycle legal moves, X/Enter plays the selection, B lets the computer play this human turn, H selects the hinted move (a winning move or capture if one exists, else the safest advance), Z undoes to the last human decision, and C advances one computer turn (F plays every CPU seat) on hosts without automatic play. After a match, `next` starts a new seed at the adjusted level and `reset` rematches with the original seed and setup, carrying any debt owed; mid-match, `reset` abandons the live run at the cost above.

The declared `Buttons:` row in the view follows the state and lists only live controls — `Buttons: [<] [>] [Play] [Auto] [Hint] [Humans] [Level]` at setup, `[CPU] [CPU-All] [Undo] [Reset]` on a computer turn, `[Next] [Reset]` when finished, with Hint/Undo dropped once their caps are spent. Every button label is also a text command typed verbatim (`Play`, `Auto`, `Hint`, `Humans`, `Level`, `CPU`, `CPU-All`, `Undo`, `Next`, `Reset`): input is canonicalised for case, brackets, spaces, hyphens and underscores, and aliases (`enter`, `arrowleft`, `rematch`, …) drive the same commands from the text box or terminal. Unknown commands, extra words and controls that are not live in the current state are rejected with an explanatory `NOTICE:` line and spend no turn, debt or counter.

The pure Roc world drives the browser, program and stdio hosts. Snapshots store settings, the cursor and an ordered list of legal move indices; restore replays those moves and checks that the snapshot is canonical. A match with no assistance used and no notice snapshots byte-identically to the original format. Otherwise an additive fixed-width suffix records hints, undos, autos, debt, abandons, the notice and the paid-hint position; forged suffixes (debt that is not the sum of its costs, over-cap counters, a paid-hint position with no hint on record) are rejected. Invalid data starts a fresh game.

## Platforms and build

`app.toml` declares `[app]` (`id = "citadel-race"`, `name = "Citadel Race"`, `version = "0.1.0"`, `primary_genre = "board"`, `genres = ["board", "strategy"]`), `[program]` (`kind = "roc-world"`, `source = "program/"`), `[interfaces.web]` (`mode = "adapter"`, `route = "/citadel-race"`), and `[platforms]` (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh` with `default_surface = "text"`, `line_mode = true`, `purity = "pure"`, `permissions = []`, and `wasm_bundle = "web/citadel-race-web.wasm"`). In `game/Game.roc:580`, `wants = |_m| "{}"` and 16 inline `expect` checks verify rules and replay, including a solo win and a solo loss played to completion through `update` alone using only verbatim button labels. All three build scripts (`program/build.sh`, `web/build.sh`, and `stdio/build.sh`) delegate to [`../../scripts/build-midway.sh`](../../scripts/build-midway.sh).

From the repository root inside the pinned `pkgs/id` Nix development shell:

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/citadel-race/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/citadel-race/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/citadel-race/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/citadel-race/stdio/build.sh
```

## Host ABI & Platform Contracts

- **World (`program/main.roc`)**: binds
  [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc)
  (`Game.program`, `game/Game.roc:16-26`) targeting the Wasm32 8-callback Plaza ABI v1 (`plaza_*`, v1)
  specified in [`../../examples/roc-world/ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol).
- **Web (`web/main.roc`)**: binds
  [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc)
  (`Game.program`, `game/Game.roc:16-26`) targeting the Web Wasm ABI v1 (`web_*`, v1) specified in
  [`../../examples/roc-web-wasm/ABI.md#capability-protocol`](../../examples/roc-web-wasm/ABI.md#capability-protocol).
- **Stdio (`stdio/main.roc`)**: binds
  [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc)
  and [`../../packages/id-midway-kit/package.roc`](../../packages/id-midway-kit/package.roc)
  (`Inspect.stdio(Game.program)`) targeting the native `x64musl` 3-callback
  stdio platform (`roc_init`, `roc_update`, `roc_view`), driven by
  [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)
  (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- **Wants & capability parity**: `game/Game.roc:579-580` returns `wants = |_m| "{}"`
  (zero runtime host subscriptions or capability requests per
  [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)),
  matching `app.toml:22-23` (`purity = "pure"`, `permissions = []`; `Game.program` at
  `game/Game.roc:16-26`, 16 inline `expect` checks).
