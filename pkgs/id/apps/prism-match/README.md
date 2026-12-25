# Prism Match

A deterministic 6x6 match-3 cascade puzzle game written in pure Roc and built on all eight modules of `pkgs/id/packages/id-prism-match/`:

- `Runs` — 1-8x1-8 horizontal and vertical run detection (`matched`) and gravity drop (`clear_and_drop`).
- `Turn` — strict orthogonal swap validation (`swap`) returning exact rejection reasons (`Outside`, `NotAdjacent`, `EmptyTile`, `NoMatch`, `PendingMatches`, `InvalidBoard`).
- `Cascade` — no-refill wave settlement (`settle`) and cascading swap resolution (`swap`).
- `Refill` — replayable six-colour (`R`, `A`, `E`, `C`, `V`, `P`) row-major refill (`fill`).
- `Round` — bounded seeded clear-and-refill wave resolution (`play`, `resolve`, up to 16 waves per step).
- `Hint` — non-mutating deterministic move suggestions (`first`, `all`).
- `Shuffle` — count-preserving deadlock recovery (`recover`, up to 16 seeded permutations).
- `Checkpoint` — portable 6x6 practice-board encoder/decoder (`encode`, `decode`).

## Multi-Host Fit

Pure, zero-I/O, escape-free (`0x1B`-free, <= 78-column) line-mode design supporting all 8 platforms:

`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`

- `program/main.roc` — `roc-world` platform entrypoint (`Game.program`).
- `web/main.roc` + `web/build.sh` — `roc-web-wasm` browser bundle entrypoint (`Game.program`).
- `stdio/main.roc` — `roc-stdio` line-oriented native host entrypoint (`Game.stdio_program`, with `"records"` toggle for raw JSON export).

## Manifest & Capabilities

`app.toml` declares app ID `prism-match` (`name = "Prism Match"`, `version = "0.1.0"`, `primary_genre = "puzzle"`, `genres = ["puzzle", "match-3", "casual"]`), program `kind = "roc-world"` (`source = "program/"`), web adapter route `/prism-match` (`mode = "adapter"`, `wasm_bundle = "web/prism-match-web.wasm"`), `default_surface = "text"`, `line_mode = true`, `purity = "pure"`, and `permissions = []` across all 8 declared platforms.

`game/Game.roc` emits the empty `wants` envelope `{"v":1,"subscribe":[],"requests":[]}` and carries 44 inline `expect` checks.

## Tile Palette

| ID  | Glyph | Prism   |
| --- | :---: | ------- |
| `1` |  `R`  | Ruby    |
| `2` |  `A`  | Amber   |
| `3` |  `E`  | Emerald |
| `4` |  `C`  | Cyan    |
| `5` |  `V`  | Violet  |
| `6` |  `P`  | Pearl   |
| `0` |  `.`  | Empty   |

Board cell markers: `[X]` cursor, `(X)` selected, `{X}` cursor+selected, `<X>` hint.

## Controls

| Command                   | Effect                                                                        |
| ------------------------- | ----------------------------------------------------------------------------- |
| `swap r1 c1 r2 c2` / `sw` | Swap adjacent tiles (0-based coords `0..5`) via `Round.play`                  |
| `w` / `a` / `s` / `d`     | Move cursor (`up`/`down`/`left`/`right`, `arrowup`…, `↑↓←→`, `north`…)        |
| `pick` / `p` / `select`   | Select tile at cursor; pick adjacent tile to swap                             |
| `clear` / `unselect`      | Clear tile selection and close overlay views                                  |
| `hint` / `h` / `[Hint]`   | Highlight first legal swap (`Hint.first`), park cursor on it, show count      |
| `hints` / `moves`         | Toggle full list of legal swaps (`Hint.all`)                                  |
| `shuffle`                 | Recover a deadlocked board via `Shuffle.recover`                              |
| `resolve`                 | Resume pending waves via `Round.resolve`                                      |
| `cascade r1 c1 r2 c2`     | Run a no-refill cascade (`Cascade.swap`) then `Refill.fill`                   |
| `settle`                  | Clear pending runs (`Cascade.settle`) then `Refill.fill`                      |
| `undo` / `u` / `[Undo]`   | Undo the most recent move (up to 32 steps, incl. `next`)                      |
| `next` / `n` / `[Next]`   | After a stage clear: fresh board, harder next stage (score kept). After out-of-moves: retry same stage on a fresh board, stage points rolled back. Locked mid-stage |
| `reset` / `restart` / `[Reset]` | Reset the current seed cleanly                                          |
| `seed <n>`                | Start a fresh deterministic run for seed `n % 1000000`                        |
| `checkpoint` / `cp`       | Toggle board `Checkpoint` and `PM1:` replay snapshot view                     |
| `load <token>`            | Load a `id-prism-match` `Checkpoint` token (`PM1:start:seed:cleared:flag:36`) |
| `legend` / `help`         | Toggle tile legend & stage table or command help                              |
| `records`                 | Toggle raw JSON export (`stdio_program` and `view`)                           |

## Scoring & Stages

Each cleared wave `w` (1-indexed) awards:

`wave_points = (cleared * 10 + length_bonus) * w`

where `length_bonus = (cleared - 3) * 15` for waves of 4 or more tiles.

| Stage |       Target Score        |          Move Budget          |
| :---: | :-----------------------: | :---------------------------: |
|   1   |            150            |              12               |
|   2   |            260            |              11               |
|   3   |            400            |              10               |
|   4   |            560            |               9               |
|   5   |            750            |               8               |
|  6+   | `750 + (stage - 5) * 220` | `max(6, 8 - (stage - 5) / 2)` |

Reaching `stage_score >= stage_target` awards a remaining-move bonus (`moves_left * 25`) and sets `phase = "stage_clear"` (the win state; swaps/pick/hint/shuffle/settle are blocked there). `next` then deals a fresh board for the harder next stage, keeping the total score. Running out of moves below the target sets `phase = "out_of_moves"` (recoverable via `next` retry, `undo`, `reset`, or `seed <n>`). The main view footer shows the arcade button row `[Hint] [Undo] [Next] [Reset]` — each button also works as a typed command — and the header shows live score, goal progress with points remaining, and moves left.

## Export & Save Schemas

### `records` JSON

Single JSON object containing `app_id`, `seed`, `score`, `live_score`, `last_points`, `stage_remaining`, `stage`, `stage_score`, `stage_target`, `moves_left`, `best_combo`, `last_combo`, `total_cleared`, `total_waves`, `shuffles`, `undos`, `legal_moves`, `pending`, `phase`, `board_checkpoint` (from `Checkpoint.encode`), and `app_result` (`result_kind: "score"`, `players: ["p1"]`, `score`, `outcome`, `summary`).

### Canonical Snapshot / Restore

`snapshot` produces `PM1:<seed>:<count>:<semicolon_separated_commands>`.
Commands are recorded on the tape in canonical spelling only (aliases, arrow/word forms, and `[Button]` forms canonicalise via `canonical_verb`/`canonical_cmd`, e.g. `down`/`arrowdown`/`↓` → `s`, `[Next]` → `next`). `restore` validates the `PM1` tag, canonical decimal `seed` (`< 1000000`) and `count` (`<= 240`), replays commands from `init(seed)`, and verifies the replayed snapshot against the canonicalised tape — so legacy tapes that stored raw aliases or extra spaces still restore. Any malformed or tampered input falls back to `init(0)`.

## Verification

```bash
export PATH="/home/antigravity/.local/bin:$PATH"
roc test pkgs/id/apps/prism-match/game/main.roc
roc check pkgs/id/apps/prism-match/program/main.roc
roc check pkgs/id/apps/prism-match/web/main.roc
roc check pkgs/id/apps/prism-match/stdio/main.roc
python3 -I pkgs/id/scripts/roc_app_census.py --check --app prism-match
```
