# Harbor Hex

A pure route model for an original two-seat hex-channel connection game on a radius-two axial hex board (19 cells). `X` links the west and east docks; `O` links the north and south docks. See `RULES.md` for the full rules and test oracle specification.

Each tile is a fork channel: a `q` tile joins its `q` and `r` faces, an `r` tile joins `r` and `s`, and an `s` tile joins `s` and `q`. Adjacent tiles connect only where both open the shared face, and a dock counts only through a face opening on the matching shore (`q` faces west/east for `X`, `r` faces north/south for `O`), so routes can turn corners and detour around blocks. The view's "Route needs" count is exact — the fewest empty cells on any shore-to-shore path, or `blocked` when no path exists.

## Manifest Summary (`app.toml`)

- **App ID / Metadata**: `harbor-hex` (`name = "Harbor Hex"`, `version = "0.1.0"`, `primary_genre = "board"`, `genres = ["board", "strategy"]`)
- **Program**: `kind = "roc-world"`, `source = "program/"`
- **Web Interface**: `mode = "adapter"`, `route = "/harbor-hex"`
- **Supported Platforms (8)**: `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & Input**: `default_surface = "text"`, `line_mode = true`
- **Wasm Bundle**: `web/harbor-hex-web.wasm`
- **Purity & Permissions**: `purity = "pure"`, `permissions = []` (`game/Game.roc` returns `wants = |_model| "{}"`)

## Layout

- `game/Game.roc` / `game/main.roc`: Pure connection-game model implementing `init`, `update`, `view`, `layout`, `records`, `wants`, `snapshot`, and `restore` (24 inline `expect` tests in `game/Game.roc`).
- `program/main.roc`: Thin `roc-world` entry point exporting `Game.program` (no standalone `program/build.sh` is checked in yet).
- `stdio/main.roc`: Thin `roc-stdio` entry point supporting `records` / `state` inspection and `reset` (no standalone `stdio/build.sh` is checked in yet).
- `web/main.roc` (`web/build.sh`, delegating to `pkgs/id/scripts/build-midway.sh`): Thin `roc-web-wasm` entry point.

## Commands & Persistence

- **Move input**: `<cell> <axis>` where `<cell>` is `1`..`19` and `<axis>` is `q`, `r`, or `s` (for example, `10 q`). Commands are case-insensitive and extra spacing is collapsed (`10 Q`, `[sOlO]`, `CPU   OFF` all work); the recorded move canonicalises to lowercase. Invalid input is free and explained in the note line — unknown words, extra words (`10 q extra`), a bad cell/axis, an occupied cell, or a move after the result never touch the board, turn, or counters. Hotseat two-player is the default.
- **Solo / CPU**: `solo` (aliases `cpu`, `cpu on`, `[Solo]`) makes the CPU play `O`: after each successful `X` move it replies inside the same update, and toggling solo on `O`'s turn moves at once. The CPU is greedy — win now, else block `X`'s winning move, else best route progress (own route needs down, opponent's up), then the most central cell. `hotseat` (aliases `cpu off`, `[Hotseat]`) hands `O` back to a human.
- **Hint**: `hint` (aliases `h`, `[Hint]`) names a best move for the side to move using the same greedy scoring. It is capped per game — 3 hints in round 1, 2 in round 2, 1 from round 3 on — and each use lowers the winner's grade, so it cannot be farmed to play the game for you. It changes only the note and the hint counter, never the board or turn.
- **Undo**: `undo` (aliases `u`, `takeback`, `[Undo]`) takes back the last ply in hotseat, or both plies against the CPU (one ply if `X` just ended the game), reopening a finished game. Mode, banked series, round, starter, and spent hints are kept; each undo lowers the grade.
- **Next / rematch**: `next` (aliases `rematch`, `n`, `[Next]`) after a result banks it into the series tally and deals the next round in the same mode with the other side starting (in solo with `O` starting, the CPU opens inside the same update), so a finished game is never a dead end and rounds escalate. Mid-game it is refused with a note.
- **Reset**: `reset` (`[Reset]`) deals a fresh board keeping the mode, banked series tally, round, and starter; an unbanked result is discarded (use `next` to bank it).
- **Grade**: at a result the winner is graded `S`/`A`/`B`/`C` from hints used, undos, and game length (a draw grades `C`); it shows in the status line and records.
- **View**: status (with grade at a result) and mode, a `GOAL:` line, board, live `Route needs: X <n|blocked> • O <n|blocked>` plus series tally, round/starter, and hints left, a `DANGER:` line (`O wins next move unless blocked!` when the opponent is one move from completing its route, otherwise `none` with their route needs), the last note, and the declared state-aware button row `Buttons: [...]` — `[Next]` only at a result, `[Undo]` only once a move exists, `[Hint]` only while hints remain, `[Solo]`/`[Hotseat]` by mode — so the host default-controls deck, text box, and terminal drive the same commands, each label working exactly as typed.
- **Records JSON**: `{"app_id":"harbor-hex","moves":<ply_count>,"turn":"<turn>","result":"<result>","mode":"<solo|hotseat>","cpu":<bool>,"wins_x":<live series>,"wins_o":<live series>,"draws":<live series>,"route_x":<needs or -1 blocked>,"route_o":<needs or -1 blocked>,"danger":<bool>,"round":<n>,"starter":"<X|O>","hints_used":<n>,"hints_left":<n>,"undos":<n>,"grade":"<S|A|B|C or empty>"}` — original fields first, the rest additive. Live series counts include the current game's result; it is banked permanently by `next`.
- **Snapshot format**: `HH3;<cpu 0|1>;<wins_x>;<wins_o>;<draws>;<round>;<starter>;<hints_used>;<undos>;<note or ->;<move1>;<move2>;...` (max 256 UTF-8 bytes; verified on `restore` by replaying moves and comparing canonical `snapshot` output; header tallies/round are capped, counters range-checked, and the note must be one the game itself generates, so forged snapshots restart instead of minting a series). Legacy `HH2;<cpu>;<wins_x>;<wins_o>;<draws>;<note>;<move>;...` and `HH1;<move1>;...` snapshots still restore as round 1 with `X` starting.
