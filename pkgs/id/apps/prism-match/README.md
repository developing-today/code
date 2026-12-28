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

`game/Game.roc` returns `"{}"` from `wants` (no host subscriptions or capability requests), `layout` delegates directly to `view`, and the module carries 64 inline `expect` checks.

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

| Command                         | Effect                                                                                                                                                                                                                                                                                                                                                                                |
| ------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `swap r1 c1 r2 c2` / `sw`       | Swap adjacent tiles (0-based coords `0..5`) via `Round.play`                                                                                                                                                                                                                                                                                                                          |
| `w` / `a` / `s` / `d` / `[W]`…  | Move cursor (`up`/`down`/`left`/`right`, `arrowup`…, `↑↓←→`, `north`…)                                                                                                                                                                                                                                                                                                                |
| `pick` / `p` / `[Pick]`         | Select tile at cursor; pick adjacent tile to swap                                                                                                                                                                                                                                                                                                                                     |
| `clear` / `unselect`            | Clear tile selection and close overlay views                                                                                                                                                                                                                                                                                                                                          |
| `hint` / `h` / `[Hint]`         | Highlight first legal swap (`Hint.first`) and park cursor on it. Costs 15pt debt, max 3 per stage; no payoff preview                                                                                                                                                                                                                                                                  |
| `hints` / `moves`               | Toggle full list of legal swaps (`Hint.all`). Opening costs the same 15pt debt + cap as `hint`; closing is free                                                                                                                                                                                                                                                                       |
| `shuffle` / `[Shuffle]`         | Recover a deadlocked board via `Shuffle.recover`                                                                                                                                                                                                                                                                                                                                      |
| `resolve` / `[Resolve]`         | Resume pending waves via `Round.resolve`                                                                                                                                                                                                                                                                                                                                              |
| `cascade r1 c1 r2 c2`           | Run a no-refill cascade (`Cascade.swap`) then `Refill.fill`                                                                                                                                                                                                                                                                                                                           |
| `settle`                        | Clear pending runs (`Cascade.settle`) then `Refill.fill`                                                                                                                                                                                                                                                                                                                              |
| `undo` / `u` / `[Undo]`         | Undo the most recent move (incl. `next`). Costs 20pt debt, max 3 per stage                                                                                                                                                                                                                                                                                                            |
| `next` / `n` / `[Next]`         | After a stage clear: fresh board, harder next stage (score kept). After out-of-moves: retry same stage on a fresh board, stage points rolled back. Locked mid-stage                                                                                                                                                                                                                   |
| `reset` / `restart` / `[Reset]` | Reset the current seed cleanly                                                                                                                                                                                                                                                                                                                                                        |
| `seed <n>`                      | Start a fresh deterministic run for seed `n % 1000000`                                                                                                                                                                                                                                                                                                                                |
| `checkpoint` / `cp`             | Toggle board `Checkpoint` and `PM1:` replay snapshot view                                                                                                                                                                                                                                                                                                                             |
| `load <token>`                  | Load a full, settled `id-prism-match` `Checkpoint` practice board (`PM1:start:seed:cleared:flag:36`; dotted tape spelling also accepted). Pending/run/empty boards are rejected, and loading resets to Stage 1, score 0 as an ungraded PRACTICE run (grade `P`, `"practice":true` in records; practice survives `next`/undo/snapshot-restore, only `reset`/`seed` start a graded run) |
| `legend` / `help`               | Toggle tile legend & stage table or command help                                                                                                                                                                                                                                                                                                                                      |
| `records`                       | Toggle raw JSON export (`stdio_program` and `view`)                                                                                                                                                                                                                                                                                                                                   |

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

Reaching `stage_score >= stage_target` awards a remaining-move bonus (`moves_left * 25`) and sets `phase = "stage_clear"` (the win state; swaps/pick/hint/shuffle/settle/resolve are blocked there with feedback). `next` then deals a fresh board for the harder next stage, keeping the total score and seed, and refilling hint/undo allowances. Running out of moves below the target sets `phase = "out_of_moves"` (the lose state; `next` retries the same stage with that stage's points rolled back, or `undo`/`reset`/`seed <n>`).

Grade feedback: every header carries a `Grade:` line — a live pace grade while playing (`S` pace = ahead of the target curve), the final letter at a terminal phase (`S` clear with at least half the move budget unspent, then `A`/`B`/`C` by moves left, `CHAMPION` from Stage 5; `D` for a near miss at >=90% of target, `F` otherwise out of moves), and `PRACTICE` for loaded boards. `records` exports the same letter as `grade`. Junk input never executes: extra arguments to a zero-argument verb (`reset junk`, `hint junk`) are usage errors, and unknown/malformed/rejected commands preserve the open overlay, so a typo cannot close a paid `hints` list (reopening would charge again).

Hint/undo economy: `hint` and opening `hints` cost 15 points each, `undo` costs 20, each capped at 3 per stage. The cost is point _debt_ deducted from future wave and stage-clear bonus points (shown in the header and `records` as `hints_left`/`undos_left`/`debt`). Undo never restores spent allowances or erases debt, and debt survives `next`/retry, so hint/undo/next loops cannot farm free information or retries; `next` -> `undo` -> `next` re-deals the identical board without refilling the spent hint/undo allowances; only a fresh run (`reset`/`seed`/`load`, back to Stage 1 score 0) clears it. Deadlock `shuffle` recovery stays free, since it only fires when no legal swap exists.

Every view (main, help, legend, hints, checkpoint) shows a declared, state-aware arcade button row, e.g. `Buttons: [W] [A] [S] [D] [Pick] [Hint] [Undo] [Reset]` while playing (locked buttons such as `[Next]` mid-stage, `[Hint]` at the cap, or `[Undo]` with an empty stack are omitted), `Buttons: [Resolve] [Settle] …` while waves are pending, `Buttons: [Shuffle] …` on a deadlock, and `Buttons: [Next] [Undo] [Reset] [Help]` at stage clear / out of moves. The row always ends with `[Help]`, or with the open overlay's own verbatim close button (`[Hints]`/`[Legend]`/`[Checkpoint]`, closing is free) while an overlay is showing. Every label works verbatim as a typed command in any case, so default-controls, text-box, and Quake-terminal hosts share one vocabulary. The header shows live score, goal progress with points remaining, moves left, and an explicit goal line with the pace needed to clear (`Goal: 150 pts in 12 moves; … need 13/move.`). That line turns into feedback as the stage tightens: `DANGER: N move(s) left, … (need P/move)` at 3 or fewer moves, `DANGER: no legal swaps! Type 'shuffle'…` on a deadlock, a pending-waves prompt, and `Goal met! [Next] Stage …` / `Goal missed by … pts. [Next] retries …` at the terminal phases.

## Export & Save Schemas

### `records` JSON

Single JSON object containing `app_id`, `seed`, `score`, `live_score`, `last_points`, `stage_remaining`, `hints_left`, `undos_left`, `debt`, `grade`, `practice`, `stage`, `stage_score`, `stage_target`, `moves_left`, `best_combo`, `last_combo`, `total_cleared`, `total_waves`, `shuffles`, `undos`, `legal_moves`, `pending`, `phase`, `board_checkpoint` (from `Checkpoint.encode`), and `app_result` (`result_kind: "score"`, `players: ["p1"]`, `score`, `outcome`, `summary`).

### Canonical Snapshot / Restore

`snapshot` produces `PM1:<seed>:<count>:<semicolon_separated_commands>`.
Commands are recorded on the tape in canonical spelling only (aliases, arrow/word forms, and `[Button]` forms canonicalise via `canonical_verb`/`canonical_cmd`, e.g. `down`/`arrowdown`/`↓` → `s`, `[Next]` → `next`). `restore` validates the `PM1` tag, canonical decimal `seed` (`< 1000000`) and `count` (`<= 1200`; legacy tapes within the old 240 cap restore unchanged). At the tape cap, state-changing commands are refused with a `Tape full` notice instead of being silently dropped from the tape, so a snapshot can never diverge from the live game; overlays, `reset`, and `seed <n>` still work. `restore` replays commands from `init(seed)`, and verifies the replayed snapshot against the canonicalised tape — so legacy tapes that stored raw aliases or extra spaces still restore. A `load` is recorded on the tape with its checkpoint token dotted and lowercased (`load pm1.<start>.<seed>.<cleared>.<flag>.<36>`, since tape entries are colon-free), so snapshot/restore also round-trips a checkpoint-loaded board. Any malformed or tampered input falls back to `init(0)`.

## Verification

From the repository root (remote CI is the supported verification path; `roc test` runs the 64 inline `expect` checks in `game/Game.roc`):

```bash
nix develop ./pkgs/id --command roc test pkgs/id/apps/prism-match/game/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/prism-match/program/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/prism-match/web/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/prism-match/stdio/main.roc
python3 -I pkgs/id/scripts/roc_app_census.py --check --app prism-match
```

## Host ABI & Platform Contracts

- **Canonical ABI specs:** [`roc-world` ABI](../../examples/roc-world/ABI.md), [`roc-web-wasm` ABI](../../examples/roc-web-wasm/ABI.md), [`roc-stdio` README](../../examples/roc-stdio/README.md), and [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)
- **Manifest (`app.toml`):** `id = "prism-match"`, `version = "0.1.0"`, `[program] kind = "roc-world"` (`source = "program/"`), `[interfaces.web] mode = "adapter"` (`route = "/prism-match"`), `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/prism-match-web.wasm"`
- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Target bindings:** `program/main.roc` (`Game.program` on `roc-world`), `web/main.roc` (`Game.program` on `roc-web-wasm`), and `stdio/main.roc` (`Game.stdio_program` on `roc-stdio`)
- **Purity & host wants:** `purity = "pure"`, `permissions = []`; `game/Game.roc:1297-1298` declares `wants = |_m| "{}"` per [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) and [`roc-world/ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol) (no host capability requests or runtime ABI drift)
