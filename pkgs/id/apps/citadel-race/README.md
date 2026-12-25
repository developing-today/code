# Citadel Race

March a pawn from its home edge to the opposite edge. A moves up, B right, C down and D left. The pawn in parentheses will move to the bracketed square. Step straight into a free square or take a rival pawn diagonally forward. Blocked armies pass. A complete round with no possible move ends the match on points: the unique score leader wins, a tied lead is a draw.

Reach the opposite edge first or capture the last rival to win. Each surviving pawn scores its rank from one to seven and the winner earns 50 extra points. Easy varies moves with the seed and turn. Normal prioritizes captures and advanced runners. Hard checks every rival's next move for danger and spots a final capture.

Each pawn advances at most five times before a winning step. Twelve pawns therefore need at most 61 moves.

The view states the goal, the score formula and each army's steps to its gate, and escalates through HEAT 1/4 OPENING, 2/4 CLASH, 3/4 GATE RUSH and 4/4 SUDDEN GATE as moves pile up. A loud alert line reports the last capture or advance, warns `DANGER` when a rival is one step from its gate or the selected move can be captured (or lets a rival finish), and calls `GATE OPEN` when the side to move can win this turn. A solo win raises the computer level (capped at Hard) on the next match; a loss or draw keeps it.

## Controls

Four seats share a board. Before the first move, U cycles the number of humans from one through four. Humans take A first, then B, C and D. V cycles the computer level. A/D (or arrows, or `<`/`>`) cycle legal moves, X/Enter plays the selection, B lets the computer play this human turn, H selects the hinted move (a winning move or capture if one exists, else the safest advance), Z undoes to the last human decision, and C advances one computer turn (F plays every CPU seat) on hosts without automatic play. After a match, `next` starts a new seed (level up after a solo win) and `reset` rematches with the original seed. The declared button row in the view follows the state — `[<] [>] [Play] [Auto] [Hint] [Humans] [Level] [Undo]` at setup, `[CPU] [CPU-All] [Undo]` on a computer turn, `[Next] [Reset] [Undo]` when finished — and every button label is also a text command (`play`, `auto`, `hint`, `humans`, `level`, `cpu`, `cpu-all`, `undo`, `next`, `reset`) for the terminal.

The pure Roc world drives the browser, program and stdio hosts. Snapshots store settings, the cursor and an ordered list of legal move indices. Restore replays those moves and checks that the snapshot is canonical. Invalid data starts a fresh game.

## Platforms and build

`app.toml` declares `[app]` (`id = "citadel-race"`, `version = "0.1.0"`, `primary_genre = "board"`, `genres = ["board", "strategy"]`), `[program]` (`kind = "roc-world"`, `source = "program/"`), `[interfaces.web]` (`mode = "adapter"`, `route = "/citadel-race"`), and `[platforms]` (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh` with `default_surface = "text"`, `line_mode = true`, `purity = "pure"`, `permissions = []`, and `wasm_bundle = "web/citadel-race-web.wasm"`). In `game/Game.roc`, `wants` returns `{"v":1,"subscribe":[],"requests":[]}` and 13 inline `expect` checks verify rules and replay, including a solo win and a solo loss played to completion through `update` alone.

From this app's directory inside the `pkgs/id` Nix development shell:

```sh
roc test game/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```
