# Citadel Race

March a pawn from its home edge to the opposite edge. A moves up, B right, C down and D left. The pawn in parentheses will move to the bracketed square. Step straight into a free square or take a rival pawn diagonally forward. Blocked armies pass. A complete round with no possible move is a draw.

Reach the opposite edge first or capture the last rival to win. Each surviving pawn scores its rank from one to seven and the winner earns 50 extra points. Easy varies moves with the seed and turn. Normal prioritizes captures and advanced runners. Hard checks every rival's next move for danger and spots a final capture.

Each pawn advances at most five times before a winning step. Twelve pawns therefore need at most 61 moves.

## Controls

Four seats share a board. Before the first move, U cycles the number of humans from one through four. Humans take A first, then B, C and D. V cycles the computer level. A/D cycle legal moves, X plays the selection, B lets the computer play this human turn, and C advances a computer turn on hosts without automatic play. Enter `reset` to start over with the original seed.

The pure Roc world drives the browser, program and stdio hosts. Snapshots store settings, the cursor and an ordered list of legal move indices. Restore replays those moves and checks that the snapshot is canonical. Invalid data starts a fresh game.

## Platforms and build

`app.toml` declares `[app]` (`id = "citadel-race"`, `version = "0.1.0"`, `primary_genre = "board"`, `genres = ["board", "strategy"]`), `[program]` (`kind = "roc-world"`, `source = "program/"`), `[interfaces.web]` (`mode = "adapter"`, `route = "/citadel-race"`), and `[platforms]` (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh` with `default_surface = "text"`, `line_mode = true`, `purity = "pure"`, `permissions = []`, and `wasm_bundle = "web/citadel-race-web.wasm"`). In `game/Game.roc`, `wants` returns `{"v":1,"subscribe":[],"requests":[]}` and 10 inline `expect` checks verify rules and replay.

From this app's directory inside the `pkgs/id` Nix development shell:

```sh
roc test game/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```
