# Harbor Hex

A pure route model for an original two-seat hex-channel connection game on a radius-two axial hex board (19 cells). `X` links the west and east docks; `O` links the north and south docks. See `RULES.md` for the full rules and test oracle specification.

Matching channel ends never turn a corner, so a route is one straight channel line: only the `r=0` row reaches both `X` docks and only the `q=0` column reaches both `O` docks (they share the center cell, 10). The view's "Route needs" count is therefore exact — empty cells left on that line, or `blocked` once an opponent cell (or an own cell on the wrong axis) sits on it.

## Manifest Summary (`app.toml`)

- **App ID / Metadata**: `harbor-hex` (`name = "Harbor Hex"`, `version = "0.1.0"`, `primary_genre = "board"`, `genres = ["board", "strategy"]`)
- **Program**: `kind = "roc-world"`, `source = "program/"`
- **Web Interface**: `mode = "adapter"`, `route = "/harbor-hex"`
- **Supported Platforms (8)**: `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & Input**: `default_surface = "text"`, `line_mode = true`
- **Wasm Bundle**: `web/harbor-hex-web.wasm`
- **Purity & Permissions**: `purity = "pure"`, `permissions = []` (`game/Game.roc` returns `wants = |_model| "{}"`)

## Layout

- `game/Game.roc` / `game/main.roc`: Pure connection-game model implementing `init`, `update`, `view`, `layout`, `records`, `wants`, `snapshot`, and `restore` (19 inline `expect` tests in `game/Game.roc`).
- `program/main.roc`: Thin `roc-world` entry point exporting `Game.program` (no standalone `program/build.sh` is checked in yet).
- `stdio/main.roc`: Thin `roc-stdio` entry point supporting `records` / `state` inspection and `reset` (no standalone `stdio/build.sh` is checked in yet).
- `web/main.roc` (`web/build.sh`, delegating to `pkgs/id/scripts/build-midway.sh`): Thin `roc-web-wasm` entry point.

## Commands & Persistence

- **Move input**: `<cell> <axis>` where `<cell>` is `1`..`19` and `<axis>` is `q` (`─`), `r` (`╲`), or `s` (`╱`) (for example, `10 q`). Hotseat two-player is the default.
- **Solo / CPU**: `solo` (aliases `cpu`, `cpu on`, `[Solo]`) makes the CPU play `O`: after each successful `X` move it replies inside the same update, and toggling solo on `O`'s turn moves at once. The CPU is greedy — win now, else block `X`'s winning move, else best route progress (own route needs down, opponent's up). `hotseat` (aliases `cpu off`, `[Hotseat]`) hands `O` back to a human.
- **Hint**: `hint` (aliases `h`, `[Hint]`) names a best move for the side to move using the same greedy scoring. It is free — no score cost, and it changes only the note line, never the board, turn, or series tally.
- **Undo**: `undo` (aliases `u`, `takeback`, `[Undo]`) takes back the last ply in hotseat, or both plies against the CPU (one ply if `X` just ended the game), reopening a finished game. Mode and banked series are kept.
- **Next / rematch**: `next` (aliases `rematch`, `n`, `[Next]`) after a result banks it into the series tally and deals a fresh board in the same mode, so a finished game is never a dead end. Mid-game it is refused with a note.
- **Reset**: `reset` (`[Reset]`) deals a fresh board keeping the mode and the banked series tally; an unbanked result is discarded (use `next` to bank it).
- **View**: status and mode, board, live `Route needs: X <n|blocked> • O <n|blocked>` plus series tally, a message line (`DANGER: <side> wins next move unless blocked!` when the opponent is one move from completing its route, otherwise the last hint/CPU note), and the declared button row `[Solo] [Hint] [Undo] [Next] [Reset]` (`[Hotseat]` replaces `[Solo]` in solo mode) so the host default-controls deck, text box, and terminal drive the same word aliases. Text move input is unchanged.
- **Records JSON**: `{"app_id":"harbor-hex","moves":<ply_count>,"turn":"<turn>","result":"<result>","mode":"<solo|hotseat>","cpu":<bool>,"wins_x":<live series>,"wins_o":<live series>,"draws":<live series>,"route_x":<needs or -1 blocked>,"route_o":<needs or -1 blocked>,"danger":<bool>}` — original fields first, the rest additive. Live series counts include the current game's result; it is banked permanently by `next`.
- **Snapshot format**: `HH2;<cpu 0|1>;<wins_x>;<wins_o>;<draws>;<note or ->;<move1>;<move2>;...` (max 192 UTF-8 bytes; verified on `restore` by replaying moves and comparing canonical `snapshot` output). Legacy `HH1;<move1>;...` snapshots still restore as a hotseat game with no series tally.
